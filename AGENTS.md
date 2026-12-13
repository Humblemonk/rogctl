# AGENTS.md

Guidance for AI coding agents working in this repository. Human-facing docs are in
[README.md](README.md).

Topic detail lives in `.claude/rules/`. Read the matching file before editing (Claude Code
loads them automatically): `protocol.md` for `protocol.rs`/`device.rs`/`models.rs` and the
udev rule (packets, per-model differences, capturing unknown commands), `tui.md` for
`app.rs`/`ui.rs`/`tui.rs`/`settings.rs` (behaviour, same UI for every mouse, adding a
setting), `widgets.md` for the panel widgets, `main.rs`, `waybar.rs` and `configure.rs` (the
JSON contract, keeping widgets alike).

## Project

`rogctl` reads the battery level of ASUS mice (every battery-powered mouse G-Helper supports)
and keyboards (G-Helper's battery-powered ones whose interface is known) on Linux over
`/dev/hidraw`, and ships panel widgets that display it. `rogctl settings` reads and changes
the mouse's settings, on its screen or with `get`/`set`/`export`/`import`; keyboards are only
ever read (`12 01`). Treat all supported mice alike, and all keyboards: don't special-case
one model in docs, UI text or defaults. The CLI is the only thing that talks to the devices;
each widget is a thin frontend over its JSON output. Prefer the simple, obvious solution.

| Path | What |
|------|------|
| `src/device.rs` | Discovery (sysfs, Omni pairing) and hidraw I/O: `Connection` sends a request, waits for its reply |
| `src/protocol.rs` | Every byte sent or parsed: requests, reply parsers, `Features` (what a model has) |
| `src/models.rs` | `MODELS`: supported mice and their `Features`, and `KEYBOARDS`, transcribed from G-Helper |
| `src/main.rs` | CLI (`battery`, `watch`, `list`, `refresh`, `stop`, `settings`, `configure`), JSON status output |
| `src/waybar.rs` | `--format waybar`: the status as Waybar custom-module JSON |
| `src/configure.rs` | `rogctl configure`: installs or removes a widget from copies built into the binary |
| `src/app.rs` | TUI state and key handling (`Control`, `Value`, `Action`); no I/O |
| `src/ui.rs` | TUI rendering with ratatui |
| `src/tui.rs` | TUI terminal setup, event loop, and `apply_action()`, which sends a change on Enter, Space or a click |
| `src/settings.rs` | `rogctl settings get`, `set`, `export`, `import`; `describe()`, how a change went, for both |
| `noctalia/`, `waybar/`, `quickshell/`, `dms/`, `kde/`, `gnome/` | Panel widgets over `rogctl watch --json --device …` (Waybar `--format waybar`; Plasma polls `rogctl battery`) |
| `udev/70-rogctl.rules` | Grants the logged-in user hidraw access to the one interface rogctl uses per device |
| `README.md`, `docs/cli.md`, `docs/CHANGELOG.md` | User docs; `docs/cli.md` has the commands, exit codes and JSON fields |

## Commands

Run all of these before calling a change done; each must pass cleanly:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
noctalia plugins lint noctalia/rog-mouse-battery
```

Where `noctalia` isn't installed, say its lint wasn't run; don't install it. CI also runs
super-linter on changed files. jscpd allows 3% duplication, SonarQube's default quality gate
(`.github/linters/.jscpd.json`): fix a clone with a shared helper rather than raising it.
textlint checks Markdown wording: its terminology rule wants a lowercase "readme" outside
filenames.

Try it without installing: `cargo run -- --json`, `cargo run -- list`,
`cargo run -- watch --interval 2 --json`, and without a mouse
`cargo run -- settings --demo` (or `--demo "ROG Chakram"`, any name in `MODELS`).
`battery` and `watch` write `~/.local/state/rogctl/notified` and may send a desktop
notification about out-of-date widgets, checked against the installed ones; run them with
`HOME` and `XDG_STATE_HOME` pointing at scratch directories and `XDG_CONFIG_HOME` and
`XDG_DATA_HOME` unset to avoid it (a scratch `XDG_STATE_HOME` alone still notifies).

## Conventions

- Rust edition 2024, MSRV 1.88 (ratatui's). Keep dependencies minimal (`libc`, `ratatui`,
  `serde`, `serde_json`): no async runtime, HID crate, CLI-parsing crate or `anyhow`. Ask
  before adding one. crossterm comes through `ratatui::crossterm`; don't depend on it directly.
- hidraw I/O is raw `libc::poll` + non-blocking reads with a deadline. Nothing may block
  indefinitely: `watch` runs as a long-lived child of the shell and must keep emitting lines.
- `rogctl battery` exit codes are documented (0 connected, 1 error, 2 no device, 3 asleep);
  keep them stable.
- The widget versions equal `Cargo.toml`'s: `version` in `plugin.toml` and the DMS
  `plugin.json`, `KPlugin.Version` in the plasmoid's `metadata.json`, `version-name` in the
  GNOME `metadata.json`. `cargo test` checks all four. Whenever `Cargo.toml`'s version
  changes, bump all four in the same change, without asking.
- A change users can see or feel gets a line in `docs/CHANGELOG.md` under the next release,
  in its words and sections (Added, Changed, Fixed, Upgrading); refactors, tests and CI
  don't. Name the mice when it's model-specific, and give the date when the release is
  tagged.

## Layering

Control flow for a change: key → `App::handle_key()` → `App::change()` → `Action` →
`tui::apply_action()` → `Device::apply()` → `protocol::change_request()` + `save_request()`.
`rogctl settings set`/`import` go `settings::apply_all()` → `App::change()` →
`Device::apply()`.

- `Device::apply()` is the only code that sends a change (`Connection::apply()` is private to
  it). Its only callers are `tui::apply_action()` and `settings::apply_all()`.
- `App::change()` (and `App::activate()` for the active stage) is the one check of a value
  for both: range, choices, locks. Don't check a value elsewhere or send one it refused.
  `app.rs` and `ui.rs` take only the `Model` type from `device`: no discovery or I/O.
- Raw protocol bytes live only in `protocol.rs`, as named constants. `device.rs` moves bytes
  without knowing what they mean.
- What a mouse supports lives in its `Features`. Code asks the features (or the settings read
  back); never match on a model's name.
- Whether a device is a mouse or a keyboard is its model's `kind`. Only mice reach
  `rogctl settings` (`device::discover_mice()`), and `Connection::apply()` refuses a keyboard.

## Rust rules

- No `unwrap()`/`expect()` outside tests; no `panic!()`, `todo!()` or `unimplemented!()`.
  Read replies with bounds-checked access (`protocol::byte()`).
- Exhaustive matches on rogctl's own enums: no `_` arm that would swallow a new variant. `_`
  is fine for foreign enums (`KeyCode`, crossterm `Event`) with a comment.
- Validate packet arguments before encoding: clamp or refuse (`None`), don't panic.
- crossterm: act on `KeyEventKind::Press` only. ratatui: draw with `Frame::render_widget()`,
  not direct buffer writes. The one exception is `ui.rs`'s `Downsample`, which converts the
  drawn colours for the terminal (`tui.md`).
- Meaningful names; delete code you replace rather than keeping versioned copies.

## Testing

| Situation | Approach |
| --- | --- |
| New request or reply field | `protocol.rs` test: exact request bytes, and a reply parsed |
| Captured reply from real hardware | Add it as a test, with a comment saying where it came from |
| New model or `Features` change | `features_are_consistent()`; the demo tests cover every model |
| Key handling, focus, edits | `app.rs` tests on a demo `App` |
| Rendering | `ui.rs` tests with ratatui's `TestBackend` |
| Terminal setup, `main()` argument parsing | No tests; try `cargo run -- settings --demo` |

Tests that need a mouse can't run in CI; keep protocol parsing in pure functions.

## Review

The commands above and CI already cover fmt, clippy, tests and jscpd; don't report what they
catch.

**Severity.** Label each finding and lead with P0 and P1. When there are none, say so
rather than promoting a lower one.

- **P0**: changes the mouse or the user's system unasked, or leaves a widget stuck: a `51`
  or `50` packet sent without Enter, Space, a click or a `settings set`/`import` (an
  `import` sending a setting the mouse already has counts), to the wrong model or to a
  keyboard, or with a value that wasn't validated; a write outside rogctl's own state that
  `configure` wasn't asked for; `watch` hanging or multiplying, so a widget shows a stale
  level for good (c5d7939, 42a9472)
- **P1**: a battery level, charging or asleep state shown wrong on some mouse or keyboard
  (4f0f059, cb82df5), a setting read back or shown wrong, a change reported as not made or
  not saved when it was (2fb1e13), a widget that stops reacting (2fb1e13), a supported mouse
  or keyboard reported missing, a panic, a changed exit code or JSON field
- **P2**: users notice, but nothing is shown wrong: a misleading message, help or readme
  wording, a widget that behaves unlike the others, a slow update. Also a broken Rust or
  Layering rule that makes a P0/P1 likely later (`_` over rogctl's own enum, a raw byte
  outside `protocol.rs`, a model name matched, `unwrap()` in production)
- **P3**: no effect on users yet: naming, comments, duplication within the jscpd budget,
  refactor preferences. List them in one line at the end, or leave them out

Don't fix a P2 or P3 without asking.

## Workflow

- For non-trivial features, read the relevant code and G-Helper's, and confirm a plan with
  the user before implementing.
- If a byte offset or command value is uncertain, say so and capture it rather than guess
  (`protocol.md` explains how, read-only, with ASUS GearLink).
- Say in the commit or PR body which mice a change depends on, and whether and how it was
  tested on hardware. Only one mouse and one keyboard have been: see `protocol.md`.
  CONTRIBUTING.md has the commit and pull request conventions, and the release steps.
- Have a session that didn't write it review any change that could cause a P0 or P1 (see
  Review), and every release. Give it the diff, the intent and the hardware results,
  including which mice weren't tested, not the author's conclusions about whether the code
  is right. Docs- or test-only changes can skip this.
- Set the reviewer's reasoning effort by the worst finding the change could cause (Review's
  P0 and P1 lists), not by its size or its files: a one-line change to `change_request()`
  is a P0 risk. When unsure, take the higher. Never go above `high`.
  - `high`: a P0 risk, and every release. A P0 risk is anything that decides whether a
    `51`/`50` packet is sent, with what value, or to which model: key and mouse handling
    and `App::change()` in `app.rs`, `tui.rs`, `settings.rs`'s parsing and `apply_all()`,
    the write path to `save_request()`, `Features` in `models.rs`, discovery and Omni
    pairing in `device.rs`. So are `configure`'s file writes and anything that starts,
    restarts or stops `rogctl watch` or waits in its loop, widgets included. A release is
    reviewed over the diff since the last release: its tag, or the `Release x.y.z` commit
    if it wasn't tagged.
  - `medium`: a P1 risk (reply parsing, battery or settings display, JSON fields, exit
    codes, the rest of a widget).
  - `low`: anything else someone asks to have reviewed.

## Boundaries

- **Never change the user's mouse without being asked for that exact change.** Settings
  changes (`51 …` and `50 …` packets) persist on the device. Reads (`12 …`, `01 A0`) are
  fine. `rogctl settings` against the real mouse only reads until Enter or Space is pressed
  or a selected row is clicked, so an agent driving it may send navigation keys and `q` but
  never Enter, Space or mouse clicks. Agents may run `rogctl settings get`, `export` and
  `set`/`import` with `--dry-run` against the real mouse, but never `set` or `import`
  without it. Test changes with `--demo` and unit tests.
- **Don't change the user's system without asking first.** This includes `cargo install`,
  anything that downloads a Rust toolchain (`rustup`, `cargo +1.88 …`), `rogctl configure`
  (except against a scratch `HOME`, as `widgets.md` explains),
  `noctalia msg plugins enable|disable`, editing anything under `~/.config/noctalia` or
  `~/.local/state/noctalia`, installing udev rules, installing or enabling any of the other
  widgets (`kpackagetool6`, `gnome-extensions`, DMS plugin links, Waybar or Quickshell config
  edits), installing a desktop or shell to test with, and anything needing `sudo`. Building
  and running from `target/` inside the repository is fine.
- Don't commit, push or publish a release or package unless asked. Public repository:
  <https://github.com/humblemonk/rogctl>, branch `main`.
