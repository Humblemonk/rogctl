// Panel widget: reads `rogctl battery --json --device ...` every refresh
// interval. The executable data engine only returns output once a command
// exits, so this polls instead of streaming `rogctl watch`. `battery` shares
// `watch`'s state: it keeps a sleeping device's last level and sets
// `notify_low` once per drop, however many widgets read it.

import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.notification
import org.kde.plasma.components as PlasmaComponents
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.extras as PlasmaExtras
import org.kde.plasma.plasma5support as P5Support
import org.kde.plasma.plasmoid

PlasmoidItem {
    id: root

    readonly property string binary: Plasmoid.configuration.binary || "rogctl"
    // Passed to `--device`: all, mouse or keyboard.
    readonly property string device: ["mouse", "keyboard"].includes(Plasmoid.configuration.device) ? Plasmoid.configuration.device : "all"
    readonly property int interval: Plasmoid.configuration.interval
    readonly property int lowThreshold: Plasmoid.configuration.lowThreshold

    // The last read as `{ devices }` (or `error`): one status per device to
    // show (state, device, kind, battery, charging, low, error, ...), empty
    // while nothing is connected.
    property var report: null
    readonly property var devices: report?.devices ?? []
    readonly property string errorText: report?.error ?? ""
    readonly property bool failed: errorText !== "" || devices.some(s => s.state === "error")
    // At or below the threshold and not charging; rogctl decides.
    readonly property bool low: devices.some(s => s.low)
    readonly property bool hidden: Plasmoid.configuration.hideWhenDisconnected && report !== null && errorText === "" && devices.length === 0

    // The shared wording, as in the other rogctl widgets.
    function statusWord(s) {
        if (s.charging && s.battery === 100)
            return i18n("full");
        return s.charging ? i18n("charging") : i18n("discharging");
    }

    function batteryValue(s) {
        if (s.battery === undefined)
            return s.state === "disconnected" ? i18n("unknown") : i18n("offline");
        return i18n("%1% (%2)", s.battery, s.state === "connected" ? statusWord(s) : i18n("offline"));
    }

    function deviceName(s) {
        return s.device || (s.kind === "keyboard" ? i18n("Keyboard") : i18n("Mouse"));
    }

    function detail(s) {
        if (s.state === "error")
            return i18n("Error: %1", s.error || "");
        return i18n("Battery: %1", batteryValue(s));
    }

    // One device: its battery line. Several: a name and line for each.
    readonly property string detailText: {
        if (!report)
            return i18n("Waiting for rogctl…");
        if (errorText !== "")
            return i18n("Error: %1", errorText);
        if (devices.length === 0)
            return i18n("Battery: %1", i18n("unknown"));
        if (devices.length === 1)
            return detail(devices[0]);
        return devices.map(s => deviceName(s) + "\n" + detail(s)).join("\n\n");
    }

    readonly property string headingText: {
        // Waiting, or rogctl failed: "Not connected" would be wrong then.
        if (!report || errorText !== "")
            return i18n("ASUS Peripheral Battery");
        if (devices.length === 1)
            return deviceName(devices[0]);
        return devices.length === 0 ? i18n("Not connected") : i18n("ASUS devices");
    }

    function iconFor(s) {
        if (s.state === "error")
            return "dialog-warning";
        if (s.charging && s.battery !== undefined)
            return "battery-" + String(Math.round(s.battery / 10) * 10).padStart(3, "0") + "-charging";
        return s.kind === "keyboard" ? "input-keyboard" : "input-mouse";
    }

    Plasmoid.icon: devices.length > 0 ? iconFor(devices[0]) : "dialog-warning"
    Plasmoid.status: {
        if (hidden)
            return PlasmaCore.Types.HiddenStatus;
        if (low || failed)
            return PlasmaCore.Types.NeedsAttentionStatus;
        return PlasmaCore.Types.ActiveStatus;
    }

    toolTipMainText: devices.length === 1 ? deviceName(devices[0]) : i18n("ASUS Peripheral Battery")
    toolTipSubText: detailText

    function shellQuote(value) {
        return "'" + String(value).replace(/'/g, "'\\''") + "'";
    }

    // The last read started, built from the settings when it starts; one
    // started before they changed is ignored when it finishes.
    property string command: ""
    // Ends the command as a shell comment, so each widget's differs. Every
    // widget in plasmashell shares one executable engine, which runs a command
    // two of them ask for at once only once and gives both its output: each
    // would then notify the same `notify_low`.
    readonly property string instance: String(Math.random()).slice(2)
    // When the last read started (wall clock), to notice a resume.
    property real lastRead: 0
    // When a plug or resume was last noticed: for a minute after, read every
    // 10 s, as `rogctl watch` does, since an Omni receiver may not say yet
    // what's paired with it.
    property real lastWake: 0

    function wake() {
        lastWake = Date.now();
        refresh();
    }

    function refresh() {
        lastRead = Date.now();
        command = shellQuote(binary) + " battery --json --device " + device + " --low-threshold " + lowThreshold + " # " + instance;
        executable.connectSource(command);
    }

    function handleOutput(exitCode, stdout) {
        let r;
        try {
            r = JSON.parse(stdout.trim());
        } catch (e) {
            // No JSON: rogctl is missing or crashed.
            r = {
                devices: [],
                // 127 is the shell's "not found": on PATH for a bare name.
                // 126: found but not executable.
                error: exitCode === 127 && !binary.includes("/") ? i18n("%1 not found on PATH", binary) : exitCode === 127 || exitCode === 126 ? i18n("Could not start %1", binary) : i18n("%1 exited with status %2", binary, exitCode)
            };
        }
        // `--device mouse` or `keyboard` print one status, left out while
        // disconnected.
        if (r.devices === undefined)
            r = {
                devices: r.state === "disconnected" ? [] : [r]
            };
        for (const s of r.devices.filter(s => s.notify_low))
            notifyLow(s);
        // A device gone since the last read, most likely an Omni receiver
        // that didn't say what's paired: look again soon, as `rogctl watch`
        // does.
        const key = s => (s.kind || "") + "\n" + (s.device || "");
        const keys = r.devices.map(key);
        if ((report?.devices ?? []).some(s => !keys.includes(key(s))))
            lastWake = Date.now();
        report = r;
        // Retry an error sooner, since it's often brief. Read a sleeping device
        // every 10 s, as `rogctl watch` does, so one that wakes shows up within
        // 10 s, and every device for a minute after a plug or resume.
        const urgent = r.error !== undefined || r.devices.some(s => s.state === "asleep" || s.state === "error") || Date.now() - lastWake < 60000;
        pollTimer.interval = Math.min(urgent ? 10 : interval, interval) * 1000;
        pollTimer.restart();
    }

    // A notification each: a mouse and a keyboard can go low on the same
    // read, and reusing one object would replace the first. `?.`: a throw
    // here would stop the panel updating.
    function notifyLow(s) {
        lowNotification.createObject(root, {
            title: deviceName(s),
            text: i18n("Battery: %1% (%2)", s.battery, statusWord(s)),
            iconName: s.kind === "keyboard" ? "input-keyboard" : "input-mouse"
        })?.sendEvent();
    }

    // Read now; handleOutput then sets the timer, keeping the 10 s cadence
    // for a sleeping or failed device.
    onIntervalChanged: refresh()
    onBinaryChanged: refresh()
    onDeviceChanged: refresh()
    onLowThresholdChanged: refresh()
    Component.onCompleted: refresh()

    // Set in handleOutput, not bound: errors shorten it.
    Timer {
        id: pollTimer
        interval: 60000
        repeat: true
        running: true
        onTriggered: root.refresh()
    }

    // `rogctl watch` notices a device plugged in or out, and a resume, within
    // 10 s; this does too, between reads. The hidraw nodes (sysfs only, no
    // device traffic) changing means something was plugged in or out. A
    // timer stops while suspended, so a read overdue by the wall clock means
    // a resume.
    readonly property string nodesCommand: "ls /sys/class/hidraw"
    // When this timer last fired (wall clock): a gap well past 10 s is a
    // resume, whichever timer reads first after it.
    property real lastTick: 0
    // null until first listed: an empty list is a real answer.
    property var nodes: null

    Timer {
        interval: 10000
        repeat: true
        running: true
        onTriggered: {
            const now = Date.now();
            const resumed = root.lastTick > 0 && now - root.lastTick > 20000;
            root.lastTick = now;
            if (resumed || now - root.lastRead > (root.interval + 10) * 1000)
                root.wake();
            else
                executable.connectSource(root.nodesCommand);
        }
    }

    P5Support.DataSource {
        id: executable
        engine: "executable"
        connectedSources: []
        onNewData: (source, data) => {
            disconnectSource(source);
            if (source === root.command) {
                root.handleOutput(data["exit code"], data["stdout"] || "");
            } else if (source === root.nodesCommand) {
                const nodes = data["stdout"] || "";
                if (root.nodes !== null && nodes !== root.nodes)
                    root.wake();
                root.nodes = nodes;
            }
        }
    }

    // Deleted once closed (QML notifications aren't by default).
    Component {
        id: lowNotification
        Notification {
            componentName: "plasma_workspace"
            eventId: "notification"
            autoDelete: true
        }
    }

    compactRepresentation: MouseArea {
        id: compact

        readonly property bool vertical: Plasmoid.formFactor === PlasmaCore.Types.Vertical

        visible: !root.hidden
        Layout.minimumWidth: root.hidden ? 0 : (vertical ? -1 : row.implicitWidth)
        Layout.minimumHeight: root.hidden ? 0 : (vertical ? row.implicitHeight : -1)
        acceptedButtons: Qt.LeftButton | Qt.MiddleButton
        onClicked: mouse => {
            if (mouse.button === Qt.MiddleButton)
                root.refresh();
            else
                root.expanded = !root.expanded;
        }

        GridLayout {
            id: row
            anchors.centerIn: parent
            flow: compact.vertical ? GridLayout.TopToBottom : GridLayout.LeftToRight
            columnSpacing: Kirigami.Units.largeSpacing
            rowSpacing: Kirigami.Units.smallSpacing

            // Waiting, rogctl failing, or nothing connected.
            Kirigami.Icon {
                visible: root.devices.length === 0
                source: "dialog-warning"
                color: root.errorText !== "" ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
                opacity: root.errorText !== "" ? 1 : 0.6
                Layout.preferredWidth: Kirigami.Units.iconSizes.smallMedium
                Layout.preferredHeight: Kirigami.Units.iconSizes.smallMedium
                Layout.alignment: Qt.AlignCenter
            }

            Repeater {
                model: root.devices

                GridLayout {
                    id: entry

                    required property var modelData
                    readonly property bool hasLevel: modelData.battery !== undefined
                    readonly property color color: modelData.low || modelData.state === "error" ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor

                    flow: compact.vertical ? GridLayout.TopToBottom : GridLayout.LeftToRight
                    columnSpacing: Kirigami.Units.smallSpacing
                    rowSpacing: 0
                    // Asleep: the level shown is the last one read.
                    opacity: modelData.state === "connected" || modelData.state === "error" ? 1 : 0.6
                    Layout.alignment: Qt.AlignCenter

                    Kirigami.Icon {
                        source: root.iconFor(entry.modelData)
                        color: entry.color
                        Layout.preferredWidth: Kirigami.Units.iconSizes.smallMedium
                        Layout.preferredHeight: Kirigami.Units.iconSizes.smallMedium
                        Layout.alignment: Qt.AlignCenter
                    }

                    PlasmaComponents.Label {
                        visible: Plasmoid.configuration.showPercent && entry.hasLevel
                        text: entry.hasLevel ? (compact.vertical ? String(entry.modelData.battery) : entry.modelData.battery + "%") : ""
                        color: entry.color
                        Layout.alignment: Qt.AlignCenter
                    }
                }
            }
        }
    }

    fullRepresentation: PlasmaExtras.Representation {
        Layout.minimumWidth: Kirigami.Units.gridUnit * 14
        Layout.minimumHeight: Kirigami.Units.gridUnit * 6

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: Kirigami.Units.largeSpacing

            Kirigami.Heading {
                level: 3
                text: root.headingText
                Layout.fillWidth: true
                elide: Text.ElideRight
            }

            PlasmaComponents.Label {
                text: root.detailText
                wrapMode: Text.Wrap
                Layout.fillWidth: true
            }

            Item {
                Layout.fillHeight: true
            }

            PlasmaComponents.Button {
                text: i18n("Refresh")
                icon.name: "view-refresh"
                onClicked: root.refresh()
            }
        }
    }
}
