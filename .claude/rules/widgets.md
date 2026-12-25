---
paths:
  - "noctalia/**"
  - "waybar/**"
  - "quickshell/**"
  - "dms/**"
  - "kde/**"
  - "gnome/**"
  - "src/main.rs"
  - "src/waybar.rs"
  - "src/configure.rs"
---

# Panel widgets

Each widget is a thin frontend over `rogctl`'s JSON status line. Each shows the mouse and the
keyboard, or one of them: its Show setting (`device`: `all`, the default, `mouse` or
`keyboard`) is passed as `--device`. Waybar instead has a module per device (Per widget,
below).

## The JSON contract

- The status line is the contract between Rust and every widget. `None` fields are omitted
  (not `null`); widgets treat a missing field as `nil`/`undefined`. If you add, rename or
  remove a field, update every widget in the same change (grep for it under
  `noctalia/ quickshell/ dms/ kde/ gnome/`), `src/waybar.rs` and the field table in
  `docs/cli.md`.
- With `--device all` the line is `{ devices: [status, …], pid }`; with `mouse` or `keyboard`
  one status, as before. Every widget turns the latter into the former (a disconnected
  status is an empty list) and renders a list: an icon (by `kind`) and level per device, a
  tooltip or menu line per device, a notification per `notify_low`. Its own errors (rogctl
  missing or exiting) are `{ devices: [], error }`.
- Shared logic lives in `rogctl`, not the frontends. `watch` keeps each device's last level while
  it sleeps (across restarts too, in rogctl's state directory), reads each
  device on its own schedule, notices a device plugged in or out within 10 s, sets `low` (and `notify_low` on the one
  line a notification is due: once per drop, re-armed by charging or rising 5% above the
  level it's low at (the threshold, or 25% for a mouse that reports quarters), and with `--json` remembered across restarts in rogctl's state directory),
  reports its `pid`, re-reads every device on SIGUSR1, and exits once its stdout's reader
  goes away.
- Widgets pass `--device` and `--low-threshold`, restart `rogctl` when the binary, device,
  interval or threshold setting changes, and refresh with `rogctl refresh PID`, through the binary the watch
  started with. Never `kill` a `pid` from the status line: under a wrapper it can name
  another process, and `refresh`/`stop` check it's a `rogctl watch`. Noctalia (seen on
  5.3.0) restarts a plugin's service when one of its settings changes, which ends the
  stream. A plugin can't stop a stream itself, so for a Noctalia that doesn't, the service
  also polls the settings in `update()` and stops `rogctl` with `rogctl stop PID`; the exit
  marker restarts it. A failed stop is logged once and not retried until the settings
  change again. The Plasma widget polls one-shot `rogctl battery --json`, which shares
  `watch`'s state files: the sleeping level and `notify_low` come from rogctl there too.
  Between reads it lists `/sys/class/hidraw` every 10 s and reads again when that changes or
  the wall clock shows a resume, as `watch` notices both within 10 s.

## Keep them alike

- Each widget's setup, settings and removal are in the readme next to it (`waybar/README.md`
  and so on, outside the package directory so it isn't packaged). The main README.md only
  links to them.
- The same settings (binary, device, interval, low threshold, show percent, hide when
  disconnected; Quickshell's example widget has only the first four, and Waybar takes them as
  `exec` flags) with the same defaults, the same wording ("Battery: 79% (discharging)", then "charging"
  or "full"; Solaar's layout, but the kernel's "charging", not its "recharging"), red when
  `low`, dimmed while asleep, and restarting `rogctl` 10 s after it exits.
- Luau files start with `--!nonstrict`. User-visible strings go through `noctalia.tr()` with
  keys in `translations/en.json`; settings need `label_key` entries there too.
- The plugin declares `plugin_api = 43` (24 for `runAsync` with an argv array, 43 for the
  `outline_variant` colour role, which replaced `outline`), so it needs Noctalia 5.4 or
  newer (each release's highest level is `kCurrentPluginApiVersion` in its
  `src/scripting/plugin_api.h`: 5.3.0 has 34, 5.4.0 has 43). Don't raise it without checking
  the user's installed Noctalia supports the new level, and update the readme's minimum.

## Installing them

`rogctl configure` installs each widget from copies built into the binary (`src/configure.rs`),
doing what the widget's readme says to do by hand. A file added to or removed from a widget
directory must change its bundle there too; `bundles_hold_every_widget_file()` checks. Keep
that readme's Install and Remove sections in step with `configure.rs`.

Plugin directories are always rogctl's copies. They used to be symlinked to a checkout; no
one does that any more, so rogctl deliberately doesn't support a link there. It only refuses
one (`Copied::refuse_links()`): a link at the plugin directory or at a widget file makes it
change nothing and exit with 1, `--force` included, so it never writes or deletes through a
link. Don't add link support back or flag its absence in reviews.

For the widgets it copies itself (Noctalia, DMS, Quickshell), rogctl deletes only files it
recorded writing (`~/.local/state/rogctl/DESKTOP.files`) and still unchanged, and a directory
only once empty. Never delete a whole directory or anything the user may have changed.

To try it without changing the system, run it with `HOME` and `TMPDIR` pointing at a scratch
directory, `XDG_CONFIG_HOME` and `XDG_DATA_HOME` unset, and stub scripts named `noctalia`,
`dms`, `kpackagetool6` and `gnome-extensions` that echo their arguments first on `PATH`.

## Checking without the desktops

`/usr/lib/qt6/bin/qmllint` for QML syntax (import warnings are expected without Quickshell,
DMS or Plasma; `/usr/bin/qmllint` is Qt 5 and can't parse `?.` or `??`),
`node --check --input-type=module < file.js` for the GNOME JS, and
`glib-compile-schemas --strict --dry-run gnome/*/schemas`.

Hardware-verified end-to-end: Noctalia only. The Waybar output is unit-tested and was run
against a real mouse; Quickshell, DMS, Plasma and GNOME are checked for syntax only. Say so
when a change depends on their runtime behaviour.

## Per widget

- **Noctalia**: several devices are drawn with `barWidget.render()` (a `ui.row` of glyph and
  label pairs), and so is everything else once that's available, since a rendered tree hides
  `setGlyph`/`setText`. Without it the widget falls back to the first device's glyph and every
  level as text. Its tooltip for several devices keys each row by kind ("Mouse 23%
  (discharging)", numbered when two share one: "Mouse 1", "Mouse 2"), not by
  name: Noctalia caps tooltips at 280 px, cuts key-value rows short,
  and loses the coloured keys in plain text. `rogctl configure noctalia` copies the plugin to
  `~/.local/share/noctalia/plugins/rog-mouse-battery`; it's never a symlink, so edits only
  take effect after installing again (with the user's permission). Logs:
  `~/.cache/noctalia/noctalia.log`. Docs: <https://docs.noctalia.dev/noctalia/plugins/development/>.
- **Waybar**: `waybar/config.json` has a module per device, `rogctl watch --format waybar
  --device mouse` and `--device keyboard`; a Waybar module shows one device, so `--format
  waybar` refuses `--device all`. Waybar hides a custom
  module only when its formatted output is empty, and `"{icon} {text}"` never is, so
  `config.json` sets `hide-empty-text`: rogctl's empty `text` for "disconnected" then hides it.
- **Quickshell**: no plugin system; `configure` copies the three `.qml` files into the user's
  config. `RogMouseSettings.qml` holds the settings (`Bundle::users`): updated and removed
  only while unchanged, and once edited never overwritten, even with `--force`.
  Reference: <https://quickshell.org/docs/>.
- **DankMaterialShell**: plugin docs are in the DMS repository under
  `.agents/skills/dms-plugin-dev/` and `quickshell/PLUGINS/`
  (<https://github.com/AvengeMedia/DankMaterialShell>). The daemon is the only surface that
  runs `rogctl`; widgets read the `status` global var and ask for a re-read by setting
  `refresh`. Test with `dms ipc plugin-scan reload rogMouseBattery`.
- **KDE Plasma 6**: `plasmoidviewer -a kde/rog-mouse-battery` (from `plasma-sdk`) runs it
  without a panel. Notifications use the generic `plasma_workspace`/`notification` event,
  since a QML-only package can't install a `.notifyrc`. Every widget in plasmashell shares one
  `executable` engine, which runs a command two of them ask for at once only once and gives
  both the output, `notify_low` included, so each widget's command ends in a comment of its
  own (read in KDE's source, not run).
- **GNOME**: every main-loop source and subprocess must be removed in `disable()`, or they
  leak each time the screen locks. The review guidelines
  (<https://gjs.guide/extensions/review-guidelines/review-guidelines.html>) are a good
  checklist. Test nested: `dbus-run-session gnome-shell --devkit` (GNOME 49+) or
  `--nested --wayland` (older).
