# Contributing to rogctl

Thanks for helping out. This covers setting up, making changes, and sending them in. For what
the project does and how to install it, see [README.md](README.md).

## Setup

You need a Rust toolchain, 1.88 or newer. For widget work you need the desktop the
widget is for: Noctalia 5.4 or newer, Waybar, Quickshell, DankMaterialShell 1.5 or newer,
KDE Plasma 6, or GNOME 45 or newer.

```sh
git clone https://github.com/humblemonk/rogctl.git
cd rogctl
cargo build
```

To talk to a mouse or keyboard without root, install the udev rule once (see
[Getting started](README.md#getting-started), step 3), then run from the checkout:

```sh
cargo run -- list             # which devices were found, and on which /dev/hidraw node
cargo run -- --json           # read the battery once
cargo run -- settings         # read the settings (nothing is changed until you press Enter)
cargo run -- settings --demo  # the settings screen without a mouse
```

## Before you open a pull request

All of these must pass:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
noctalia plugins lint noctalia/rog-mouse-battery
```

CI can't reach a mouse, so also say in the pull request which hardware you tested on and how
it was connected (receiver or cable). If you couldn't test on hardware, say so.

## Adding a mouse

`src/models.rs` already covers every battery-powered mouse in G-Helper. When G-Helper adds
one, add it to `MODELS` using the values from its file in
[`app/Peripherals/Mouse/Models/`](https://github.com/seerge/g-helper/tree/main/app/Peripherals/Mouse/Models).
A constructor such as

```csharp
base(0x0B05, 0x1A1A, "mi_00", true)
```

maps to `usb("Name", 0x1a1a, 0, true, FEATURES)`: product ID, interface (from `mi_00`) and
whether that product ID is a receiver. Use `usb64` if the class overrides `USBPacketSize()` to 64,
and `usb_quarters` if `ParseBattery` multiplies by 25. A mouse on the Omni receiver
(`0x1ACE`) goes in with `omni()` and the product IDs from `MouseFromOmniPid` in
`PeripheralsProvider.cs`. Add a line for the product ID to `udev/70-rogctl.rules`, with its
interface as the `inNN` at the end (copy a line next to it), and the mouse to the Supported
mice list in README.md too; `cargo test` fails until you do.

The last argument is the mouse's `Features`: which settings it has and their ranges. They
map one to one onto the class's overrides (`DPIProfileCount`, `MaxDPI`,
`SupportedPollingrates`, `HasDebounceSetting`, `HasAngleTuning`, `HasLowBatteryWarning` and
so on). Reuse the constant of the class it inherits from if it has one, or add a constant
named after the class. A class that overrides a `Parse…` or `Get…Packet` method stores that
setting somewhere else; check it matches a `Layout`, `LiftOffFormat` or `WarningRange` that
already exists, and open an issue if it doesn't.

Then check it: `cargo run -- list` should show the mouse, `cargo run -- --json` should
report `"state":"connected"` with the right percentage, and `cargo run -- settings` should
show the settings the mouse's own software shows. If the mouse overrides
`GetBatteryReportPacket`, or parses the battery some other way, it needs code changes; open
an issue first.

Changes you apply in `rogctl settings` are stored on the mouse. Test the screens with
`--demo`, and only press Enter against a real mouse when you mean to change it.

## Adding a keyboard

Keyboards are read only, for their battery. They go in `KEYBOARDS` in `src/models.rs`, from
G-Helper's
[`app/Peripherals/Keyboard/Models/`](https://github.com/seerge/g-helper/tree/main/app/Peripherals/Keyboard/Models),
for a class whose `HasBattery()` is true. A constructor such as `base(0x0B05, 0x193E, "mi_01",
0x00)` maps to `keyboard("ROG Falchion", 0x193e, true, FALCHION_PERCENT)`: product ID, whether
it's a receiver, and the battery byte: `PERCENT`, or `FALCHION_PERCENT` if the class (or one it
inherits from) overrides `ParseBattery` to byte 11, as the Falchion does. A keyboard on the Omni receiver goes in with `omni_keyboard()` and
its ID from `KeyboardFromOmniPid` in `PeripheralsProvider.cs`. A class with no `mi_01` path
(G-Helper finds its interface from the report descriptor) needs its interface number, which
`cargo run -- list` doesn't show for an unknown keyboard: report the output of
`grep . /sys/class/hidraw/*/device/../bInterfaceNumber` with it plugged in. Add the product ID
and interface to the udev rule and the keyboard to the Supported keyboards list too.

The protocol details are in [`.claude/rules/protocol.md`](.claude/rules/protocol.md).

## Working on the Noctalia plugin

Install the plugin from your checkout, which copies it into Noctalia's plugin folder and
enables it:

```sh
cargo run -- configure noctalia
```

- Run it again after each change: the plugin is a copy, so edits don't reach the running shell
  until then. It reloads Noctalia's config itself.
- Script errors appear in `~/.cache/noctalia/noctalia.log`.
- The service runs whichever `rogctl` is first on Noctalia's `PATH`. To test a local build, set
  the plugin's **rogctl command** setting to `/path/to/rogctl/target/debug/rogctl`.

New user-visible text goes in `translations/en.json`, and is read with `noctalia.tr()`.

See the [Noctalia plugin docs](https://docs.noctalia.dev/noctalia/plugins/development/) for the
Luau API.

## Working on the other widgets

Install the widget from your checkout with `cargo run -- configure DESKTOP` (`rogctl configure`
installs the copy built into the rogctl on your `PATH`, not your edits; its readme, linked from
[Panel widgets](README.md#panel-widgets), has the rest), and point its **rogctl command**
setting at `/path/to/rogctl/target/debug/rogctl` to test a local build. Then:

- **Waybar**: `pkill -SIGUSR2 waybar` reloads the config.
- **Quickshell**: Quickshell reloads `.qml` files when they change.
- **DankMaterialShell**: `dms ipc plugin-scan reload rogMouseBattery` after an edit.
- **KDE Plasma**: `kpackagetool6 --type Plasma/Applet --upgrade kde/rog-mouse-battery`, or run
  it on its own with `plasmoidviewer -a kde/rog-mouse-battery` (from `plasma-sdk`).
- **GNOME**: pack and install again, then test in a nested shell,
  `dbus-run-session gnome-shell --devkit` (GNOME 49+), so you don't have to log out. Follow the
  [review guidelines](https://gjs.guide/extensions/review-guidelines/review-guidelines.html).

Every widget reads the JSON line `rogctl watch --json` (or `rogctl battery --json`) prints. If
you add, rename or remove a field in `Status` (`src/main.rs`), update all of them in the same
change, and `src/waybar.rs`. Keep them behaving alike: the same settings and defaults, the same
wording, and the same low-battery notification rules.
[`.claude/rules/widgets.md`](.claude/rules/widgets.md) lists the details.

The widgets share `Cargo.toml`'s version; `cargo test` fails until every manifest matches.

## Commits and pull requests

- Branch from `main`, and keep each pull request to one change.
- Write commit subjects in the imperative, under about 72 characters ("Fix Omni pairing
  lookup", not "Fixed Omni pairing"). Use the body to explain why.
- Update the docs when behavior users can see changes: README.md for installing, settings and
  supported mice and keyboards, [docs/cli.md](docs/cli.md) for commands, flags, exit codes and JSON fields,
  and the widget's own readme for widget setup.

## Releasing

For maintainers:

1. Set the version in `Cargo.toml` and the four widget manifests (`cargo test` fails until
   they match), and change the changelog's **Unreleased** heading to the version and date.
2. Tag the release commit `vX.Y.Z`, the version in `Cargo.toml`, and push the tag.
3. Publish a GitHub release for the tag. Publishing is what builds the binaries: the
   *Release binaries* workflow (`.github/workflows/release.yml`) attaches the x86_64 and
   aarch64 archives and their checksums. Pushing a tag alone builds nothing. The workflow
   stops if the tag doesn't match `Cargo.toml`. To build for a release that has no archives,
   run the workflow by hand from the Actions tab with its tag.

## Reporting a problem

Include:

- the output of `rogctl list` and `rogctl --device all --json`
- for a settings problem, what `rogctl settings` shows next to what the mouse's own
  software shows
- `lsusb | grep -i asus`
- your mouse or keyboard model and whether it's on its receiver, the Omni receiver or a
  cable
- for widget problems, which desktop and its version; for Noctalia, `noctalia --version` and
  any lines mentioning `rog-mouse-battery` in `~/.cache/noctalia/noctalia.log`
