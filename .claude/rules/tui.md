---
paths:
  - "src/app.rs"
  - "src/ui.rs"
  - "src/tui.rs"
  - "src/settings.rs"
---

# TUI

## Behaviour

- Nothing is written until Enter, Space or a click on the focused row. ←/→ and typed digits
  only change a pending `Edit`; Esc, moving focus, `r` or Tab drop it (Esc the status
  message too). Every change is also saved to the mouse's flash, so never write on each key press.
- The mouse goes through the same paths: `ui::draw()` returns `Hits` (each selectable row,
  and each value on its scale; `None` when only the too-small notice was drawn),
  `App::handle_mouse()` maps a click on the focused row to
  `confirm()` (Enter) and everything else to focus or a pending `Edit`: a first click
  selects, the wheel steps like ←/→, a scale value sets the edit. Locked rows get no hit.
  Only clicks and the wheel are captured (`EnableClickCapture`), so pointer moves don't
  redraw.
- After every change `Device::apply()` reads the settings back, so the screen shows what the
  mouse has, not what was asked for.
- `App::change()` checks every value before it's sent, for Enter and clicks here and for
  `rogctl settings set`/`import` (`settings.rs`): the model has the setting, the value is in
  its range or `choices()`, the row isn't locked, the effect is one rogctl sends. A value
  ←/→ can reach must always pass (`every_step_is_a_change_the_mouse_takes`).
- `rogctl settings get`/`set`/`export`/`import` (`settings.rs`) are described in
  `docs/cli.md`: keys and values, `--dry-run`, the read-back check, what export leaves out
  and import skips, the file format and exit codes. A change to them updates it too.
- Mice only: `Session::load()` uses `device::discover_mice()`, so a keyboard is never shown
  or written to (and `Connection::apply()` refuses one). `--demo` takes only names in
  `MODELS`.
- `--demo` runs with no device: `App::simulate()` stands in for the write and read-back.
  Demo mode must stay fully navigable for every model in `MODELS`.
- `Session::tick()` notices a mouse plugged in or out every 2 s by rescanning sysfs
  (`device::candidate_nodes()`, no HID traffic) and reading the mice again only when that
  changes. It then shows what was just plugged in (the cable, so the header says wired) if
  it answers, else the mouse it was showing. It looks for a mouse every 2 s while none is
  found, and retries a sleeping one, or one that failed, every 10 s, and likewise the Omni
  receiver's stand-in (`OMNI_RECEIVER`, kept when its pairing query couldn't be sent:
  `Model::is_stand_in()`), so it's asked again which mouse
  it holds. While connected it reads the battery (`12 07`) for the header, with power-off
  and the warning, which another program can change and `51 37` sends back
  (`App::polled()`), and the active DPI stage (`12 00`), which the mouse's DPI button
  changes without telling rogctl, every 10 s, without dropping a pending edit; a mouse that
  went to sleep shows as asleep, and one whose poll fails twice in a row as failed, so the
  retry finds the node that answers now (a cable left plugged in when the mouse goes back
  to its receiver).
- Since `tick()` compares only paths, `Device::apply()` identifies the node again first
  (`Device::is_unchanged()`: sysfs, and `01 A0` on an Omni receiver). If it isn't the model
  shown (a receiver swapped for one with the same product ID, another mouse paired, the
  node gone or not answering), nothing is sent and the mice are read again.
- A save answered `FF AA` with no echo within 150 ms is asked for once more
  (`Connection::apply()`); rejected again, the message says the mouse didn't confirm saving
  it and that it may not last a power cycle, since the Harpe II Ace keeps such changes but
  other mice may not (`protocol.md`). If the read-back that follows finds the mouse asleep,
  the message says it went to sleep or out of range before confirming the save instead. A
  change whose echo doesn't come (late, or `FF AA` or an empty reply alone) isn't saved, and
  nothing more is sent; if the read-back shows the change anyway, the message says the mouse didn't confirm
  it and it wasn't saved, not that no change was made.
- `ratatui::try_init()` installs a panic hook that restores the terminal (release builds
  abort on panic); always pair it with `ratatui::try_restore()` (`restore()` prints its error,
  which panics when stderr is a closed terminal), after `release_input()`, which
  turns off mouse capture and bracketed paste (the TUI's own hook does that too). Once the
  terminal is up, nothing prints: messages go to the status line through `App::ok()` and
  `App::error()`.
- Bracketed paste is on, so a paste arrives as one `Event::Paste`, which `action_for()`
  drops: typed as keys, `hello world` would step a value with h and l and apply it with the
  space, and a newline is Enter. A terminal without bracketed paste still sends it as keys.
- SIGTERM, SIGHUP and SIGINT are blocked (`block_exit_signals()`) and checked after each
  wait for input, before an event is acted on, so the loop ends, restores the terminal and
  exits with 128 + the signal, sending nothing on the way out.
- Wait for input only with `wait_for_input()`, never `event::poll()` with a timeout: on a
  closed terminal crossterm's wait never returns, and it leaves whatever is past the first
  1 KB of input unread. A closed terminal ends the loop as SIGHUP does. stdin is reopened
  non-blocking (`unblock_stdin()`), or half a sequence would hold crossterm in its read. If
  the terminal closes just as crossterm looks, SIGPROF ends rogctl after a second of CPU time
  (`crossterm_has_event()`).

## Same UI for every mouse

A user owns one mouse but reads one readme and one help screen, so a setting that exists on
several models looks and behaves the same on all of them.

- **One row order:** DPI stages → polling rate → button debounce → angle snapping → angle
  tuning → motion sync → lift-off distance → auto power-off → low-battery warning →
  advanced power saving → power-saving rate → lighting effect → colour → brightness, in
  three panels (Performance, Battery, Lighting; `Control::panel()`) that share the line
  between them. Models leave out rows; never reorder them.
- **Same labels, units, formatting and keys.** Labels come from `Control::label()`, values
  from `Value`'s `Display` (a scale's `ui::tick()` drops the unit, shown once at its end).
  No key that only one model responds to. The UI uses rogctl's names, not a vendor's.
- **Hide or lock:** a setting the mouse doesn't have is hidden. One it has but can't change
  now is shown dimmed with 🔒 and the reason (`Row::locked`: motion sync at 8000 Hz, the
  power-saving rate while power saving is off, the lighting colour while the effect sets its
  own, the colour and brightness while the effect is one rogctl doesn't send) and can't be
  focused; focus on a row that locks moves to the next row that can take it (else the one
  before) and goes back once it unlocks (`App::focused()`). Never leave a row visible and
  focusable but inert.
- **Ctrl:** Ctrl+letter is never the letter's key (`App::handle_key()`), but Ctrl+H is
  Backspace, as some terminals send it. Ctrl+C quits.
- **Alt:** a terminal sends Alt+key as Esc then the key, so Esc and a key that arrive together
  look the same. Both are Esc (`app::is_esc()`): Esc then a quick Enter must never apply the
  edit Esc cancels. Esc with a longer sequence (PgUp, a click, a paste) comes as Esc and the
  sequence's characters. So once something was read together with an Esc, or a sequence was cut
  right behind its own (`garbled_by_esc()`), the loop drops everything but Ctrl+C until the input has been quiet for half a second
  (`TYPING_PAUSE`); dropping only the garbled key, or for less than the gap between two typed
  digits, would turn a quick Esc `1600` Enter into 600. A key that comes after the Esc was
  read counts, however soon.
- **Arrows:** the focused row's text value has ◀ and ▶ only for the ways ←/→ can still go
  (`App::can_step()`), grey before an edit and red during one; none on scales or while DPI
  digits are typed. The ◀ sits in the label's last two columns and DPI values keep a slot
  for the ▶, so values and the stages' swatches stay in their columns.
- **Unknown values show:** a code rogctl can't decode reads "Unknown (0x..)" (`PowerOff`,
  `LiftOff::Unknown`, a `Debounce` outside 2-7, a `PollingRate` above 8000 Hz, a warning
  byte past 100%: `Value::UnknownPercent`), ←/→ still pick a valid value, and rogctl
  never sends it as a choice. One packet (`51 37`) holds both power-off and the warning, so
  changing one sends the other back as read, an unknown power-off code or a warning byte
  past the model's range included (`protocol::Warning` keeps the byte as read); `51 43`
  likewise sends the power-saving rate back as read with the switch, one outside
  `power_saving_rates` included, and `51 28` the brightness with a colour or effect, one
  past 100% (shown as `Value::UnknownPercent`) included. That leaves it as the mouse had it, where refusing would
  lock the other setting and a valid stand-in would change it unasked. Whether a row shows
  depends on the model, not the
  reply, with two exceptions:
  lighting, untested on most mice that have it, and advanced power saving, captured on the
  Harpe II Ace only, are left out if their read fails (`Connection::read_settings()`), so
  the other settings still show and the mouse isn't taken for asleep.
- **Scales:** settings with a short fixed list (`App::choices()`: polling rates, debounce,
  power-off, warning, brightness) draw as a GearLink-style slider, red up to a ● on the
  value. ←/→ step through exactly that list (`arrows_walk_exactly_the_choices`). Two-way
  settings, DPI, angle tuning, the lighting effect (too wide as a scale) and colour
  (GearLink's 7 standard colours, or the mouse's own as `#rrggbb`), locked rows and values
  outside the list stay text. No sidebar or pages: every model fits one screen.
- **Size:** every screen of every model fits 80x24 (`ui::MIN_SIZE`, btop's minimum): all
  rows, a pending edit's hint, the header and a message, which wraps at spaces across the
  terminal (breaking a word wider than it) onto up to three rows, fewer if the panels need
  them, ending in "…" if it's longer (`wrap_words()`). The tallest model (Harpe II Ace) uses
  22 of the 24 rows, 23 with rogctl's longest (two-row) message, and the widest rows with
  their hint (polling rate, brightness) 77 of a panel's 78 columns. Below 80x24, or if the
  panels don't fit beside a one-row message, `draw()` shows only btop's "Terminal size too
  small" notice with the size needed and returns `None`: keys only quit
  (`App::handle_key_too_small()`: q, Ctrl+C) and clicks are ignored, so nothing changes out
  of sight. Each event acts on the screen as last drawn, the one the user saw; a click that
  comes with a resize is dropped, and so is all input that came in while the loop waited
  on the mouse and the screen was replaced (a change, `r`, Tab, a reload, the first read, a
  poll that found the mouse asleep or failed): `discard_input()` before the next draw. If a
  key was among it, or a reload dropped an edit, the rest of what's being typed is dropped
  too, until a `TYPING_PAUSE`: `1600` typed as the wait ends would otherwise set 600. So is
  what follows a key pressed on the too-small notice. A
  reload drops a pending edit but keeps the focus, so a queued Enter would otherwise apply
  something else (make a stage active rather than set its DPI). A poll that keeps the
  screen keeps the keys typed during it, or a digit typed then would be lost from the DPI
  being entered. Only the footer may drop keys at 80 columns; a demo header
  too long for 80 drops "Battery:". `every_screen_fits_the_min_size` checks every model,
  focus, edit, message and notice.
- **Footer keys** are only the ones that do something on the screen shown: with no mouse
  connected, just `r`, `?`, `q` (and Tab with several mice); with help open, just Esc. When
  they don't fit, the version goes first, then the least needed keys (`footer_line()`); at
  80 columns that's only Esc, when Tab shows. Outside help, `?` and `q` are never dropped.
- **Out-of-date widget:** while there's no message, the message row above the footer names an
  installed widget that's out of date and its `rogctl configure` command, in white bold
  (`App::widget_notice`, from `configure::outdated_notice()` once at startup, demo
  included). A message takes the row; Esc clearing it brings the notice back.
- **Colours** follow GearLink's ROG theme: near-black, white text, grey detail, one red
  accent (the header's `///`, focus band, active stage, pending edit, switches that are on,
  errors, the header's battery at or below the mouse's low-battery warning). Nothing else is
  red: the ✓ of a success and `[demo]` are white. They're named once in the palette at the
  top of `ui.rs`; use its styles (`BASE`, `MUTED`, `BOLD`, `ACCENT`, `FOCUSED`). Text needs
  4.5:1 contrast on the background and the focus band (`text_has_enough_contrast` checks
  every model and state), which is why `RED` is GearLink's #e60012 lightened. The DPI and
  lighting swatches, read from the mouse, are the only other colours. The footer ends with
  the version when it fits.
- **Colour modes** (`ColorMode::detect()`): everything is drawn in 24-bit colour, then
  `Downsample`, drawn last, converts it. `COLORTERM` of `truecolor` or `24bit` keeps 24-bit;
  otherwise each palette colour becomes its stand-in in `INDEXED` (picked to keep 4.5:1, which
  `text_has_enough_contrast` checks too) and a swatch the nearest of the 256. `NO_COLOR`
  drops every colour and shows the focus band in reverse video, so no state may be told by
  colour alone: bold, underline and the marks (▌, ◀ ▶, ●, ✓ ✗, 🔒) carry it.

## Adding a setting

1. `protocol.rs`: named constants, a `Features` field, a `Query` (or a field in an existing
   reply) and `parse_settings()` branch, a `Change` variant and its `change_request()` arm.
   Clamp to the model's range; never panic on a bad value.
2. `protocol.rs` tests: parse a hand-made or captured reply; check the exact request bytes.
3. `models.rs`: fill the field for every G-Helper class that has it; extend
   `features_are_consistent()` if it has a range.
4. `app.rs`: a `Control` (in its place in the row order and in `Control::FIXED`) and `Value`
   variant, then `label()`, `key()` (its name in `rogctl settings get`/`set` and exported
   files; never rename one), `value()`, `rows()`, `step()`, `change_for()`, `checked()` if
   its range isn't a `choices()` list, `choices()` if it's a short list or `named_values()`
   if it takes names, plus `simulate()` and `demo_state()`. The compiler lists the matches
   to update. `json_value()` in `settings.rs` too.
5. `ui.rs`: usually nothing; rows draw through `row_line()`. If applying it does more than
   the value shows (lift-off also resets the sensor calibration), say so in the pending
   edit's hint there.
6. README.md: the settings list, and the key table if a main key changes (the full list is
   the `?` help). Say which mice have it. `docs/cli.md`: its key and values in the table
   under "Settings from the command line".
