//! The TUI's state and key handling. Nothing here talks to the mouse: a key
//! that should change a setting returns an [`Action`], which
//! `tui::apply_action` carries out.

use std::fmt;

use ratatui::crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEventKind};

use crate::device::Model;
use crate::models::MODELS;
use crate::protocol::{
    self, BRIGHTNESS_MAX, Change, Debounce, DpiStage, Effect, Features, LiftOff, Lighting,
    MouseSettings, PollingRate, PowerOff, PowerSaving, Reading, Warning,
};

/// GearLink's standard colours, offered for the lighting.
const COLORS: [(&str, [u8; 3]); 7] = [
    ("Red", [0xff, 0x00, 0x00]),
    ("Orange", [0xff, 0x80, 0x00]),
    ("Yellow", [0xff, 0xff, 0x00]),
    ("Green", [0x00, 0xff, 0x00]),
    ("Cyan", [0x00, 0xff, 0xff]),
    ("Blue", [0x00, 0x00, 0xff]),
    ("Magenta", [0xff, 0x00, 0xff]),
];

/// GearLink's brightness slider moves in 10% steps.
const BRIGHTNESS_STEP: u8 = 10;

/// A row of the settings screen, in focus order. Models leave out the rows
/// they don't have, and never reorder them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// Index into the DPI stages.
    Stage(usize),
    PollingRate,
    Debounce,
    AngleSnapping,
    AngleTuning,
    MotionSync,
    LiftOff,
    PowerOff,
    LowBatteryWarning,
    PowerSaving,
    PowerSavingRate,
    LightingEffect,
    LightingColor,
    Brightness,
}

/// The panels rows are grouped in, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Performance,
    Battery,
    Lighting,
}

impl Panel {
    pub const ALL: [Self; 3] = [Self::Performance, Self::Battery, Self::Lighting];

    pub fn title(self) -> &'static str {
        match self {
            Self::Performance => "Performance",
            Self::Battery => "Battery",
            Self::Lighting => "Lighting",
        }
    }
}

impl Control {
    /// Every control but the DPI stages, in row order.
    pub const FIXED: [Self; 13] = [
        Self::PollingRate,
        Self::Debounce,
        Self::AngleSnapping,
        Self::AngleTuning,
        Self::MotionSync,
        Self::LiftOff,
        Self::PowerOff,
        Self::LowBatteryWarning,
        Self::PowerSaving,
        Self::PowerSavingRate,
        Self::LightingEffect,
        Self::LightingColor,
        Self::Brightness,
    ];

    /// Its name in `rogctl settings get`, `set` and exported files. Part of
    /// the documented CLI (docs/cli.md): never rename one.
    pub fn key(self) -> String {
        match self {
            Self::Stage(i) => format!("dpi-{}", i + 1),
            Self::PollingRate => "polling-rate".into(),
            Self::Debounce => "debounce".into(),
            Self::AngleSnapping => "angle-snapping".into(),
            Self::AngleTuning => "angle-tuning".into(),
            Self::MotionSync => "motion-sync".into(),
            Self::LiftOff => "lift-off".into(),
            Self::PowerOff => "power-off".into(),
            Self::LowBatteryWarning => "low-battery-warning".into(),
            Self::PowerSaving => "power-saving".into(),
            Self::PowerSavingRate => "power-saving-rate".into(),
            Self::LightingEffect => "effect".into(),
            Self::LightingColor => "colour".into(),
            Self::Brightness => "brightness".into(),
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Stage(i) => format!("DPI stage {}", i + 1),
            Self::PollingRate => "Polling rate".into(),
            Self::Debounce => "Button debounce".into(),
            Self::AngleSnapping => "Angle snapping".into(),
            Self::AngleTuning => "Angle tuning".into(),
            Self::MotionSync => "Motion sync".into(),
            Self::LiftOff => "Lift-off distance".into(),
            Self::PowerOff => "Auto power-off".into(),
            Self::LowBatteryWarning => "Low-battery warning".into(),
            Self::PowerSaving => "Advanced power saving".into(),
            Self::PowerSavingRate => "Power-saving rate".into(),
            Self::LightingEffect => "Effect".into(),
            Self::LightingColor => "Colour".into(),
            Self::Brightness => "Brightness".into(),
        }
    }

    pub fn panel(self) -> Panel {
        match self {
            Self::Stage(_)
            | Self::PollingRate
            | Self::Debounce
            | Self::AngleSnapping
            | Self::AngleTuning
            | Self::MotionSync
            | Self::LiftOff => Panel::Performance,
            Self::PowerOff
            | Self::LowBatteryWarning
            | Self::PowerSaving
            | Self::PowerSavingRate => Panel::Battery,
            Self::LightingEffect | Self::LightingColor | Self::Brightness => Panel::Lighting,
        }
    }
}

/// A setting's value, as shown and edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Dpi(u32),
    PollingRate(PollingRate),
    Debounce(Debounce),
    Switch(bool),
    Degrees(i16),
    LiftOff(LiftOff),
    PowerOff(PowerOff),
    Percent(u8),
    /// A percentage's byte rogctl can't decode: a low-battery warning past
    /// 100% (`protocol::Warning::percent()`), a brightness past 100%.
    UnknownPercent(u8),
    Effect(Effect),
    Color([u8; 3]),
    Brightness(u8),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Dpi(dpi) => write!(f, "{dpi}"),
            Self::PollingRate(rate) if rate.is_known() => write!(f, "{} Hz", rate.hz()),
            Self::PollingRate(rate) => write!(f, "Unknown ({:#04x})", rate.code()),
            Self::Debounce(d) if d.is_known() => write!(f, "{} ms", d.ms()),
            Self::Debounce(d) => write!(f, "Unknown ({:#04x})", d.code()),
            Self::Switch(true) => write!(f, "On"),
            Self::Switch(false) => write!(f, "Off"),
            Self::Degrees(0) => write!(f, "0°"),
            Self::Degrees(d) => write!(f, "{d:+}°"),
            Self::LiftOff(LiftOff::Low) => write!(f, "Low"),
            Self::LiftOff(LiftOff::High) => write!(f, "High"),
            Self::LiftOff(LiftOff::Unknown(code)) => write!(f, "Unknown ({code:#04x})"),
            Self::PowerOff(p) => write!(f, "{p}"),
            Self::Percent(0) | Self::Brightness(0) => write!(f, "Off"),
            Self::Percent(pct) | Self::Brightness(pct) => write!(f, "{pct}%"),
            Self::UnknownPercent(code) => write!(f, "Unknown ({code:#04x})"),
            Self::Effect(effect) => match effect {
                Effect::Static => write!(f, "Static"),
                Effect::Breathing => write!(f, "Breathing"),
                Effect::ColorCycle => write!(f, "Colour cycle"),
                Effect::Reactive => write!(f, "Reactive"),
                Effect::Battery => write!(f, "Battery level"),
                Effect::Rainbow => write!(f, "Rainbow"),
                Effect::Comet => write!(f, "Comet"),
                Effect::Off => write!(f, "Off"),
                Effect::Unknown(code) => write!(f, "Unknown ({code:#04x})"),
            },
            Self::Color(rgb @ [r, g, b]) => match COLORS.iter().find(|&&(_, c)| c == rgb) {
                Some((name, _)) => write!(f, "{name}"),
                None => write!(f, "#{r:02x}{g:02x}{b:02x}"),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    Connected,
    Asleep,
    Disconnected,
    Error(String),
}

/// A value changed with the keys but not yet sent to the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edit {
    pub control: Control,
    pub value: Value,
    /// The value is DPI digits being typed.
    pub typed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub text: String,
    pub error: bool,
}

/// A checked change, and the message for once it's made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    pub change: Change,
    pub done: String,
}

/// Why [`App::change`] made no change, with a message saying so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The mouse has that value already.
    Unchanged(String),
    /// The setting can't take it now: it's locked, or the value is one rogctl
    /// shows but doesn't send.
    NotNow(String),
    /// Not a value the setting takes, or a setting the mouse doesn't have.
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// `done` is the message to show once it has worked.
    Apply {
        change: Change,
        done: String,
    },
    Refresh,
    NextDevice,
}

/// What the mouse pointer is over, from the last frame `ui::draw` drew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Row(Control),
    /// One value on a row's scale.
    Choice(Control, Value),
}

/// One row as drawn: `locked` explains why a supported setting can't be
/// changed right now. Locked rows are shown but not focusable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub control: Control,
    pub locked: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct App {
    pub model: Option<&'static Model>,
    pub link: Link,
    pub reading: Option<Reading>,
    pub settings: MouseSettings,
    focus: Option<Control>,
    pub edit: Option<Edit>,
    pub message: Option<Message>,
    pub help: bool,
    pub quit: bool,
    pub demo: bool,
    /// Mice found, for offering Tab.
    pub devices: usize,
    /// Which installed widget is out of date and how to update it, shown on
    /// the message row while there's no message; checked once at startup.
    pub widget_notice: Option<String>,
}

impl App {
    pub fn new(demo: bool) -> Self {
        Self {
            model: None,
            link: Link::Disconnected,
            reading: None,
            settings: MouseSettings::default(),
            focus: None,
            edit: None,
            message: None,
            help: false,
            quit: false,
            demo,
            devices: 0,
            widget_notice: None,
        }
    }

    /// Shows what was just read. Keeps the focus, drops any unsent edit, and
    /// drops the message if the mouse came, went or is another model: it was
    /// about the old screen. Callers set a message after this.
    pub fn show(
        &mut self,
        model: Option<&'static Model>,
        link: Link,
        reading: Option<Reading>,
        settings: MouseSettings,
    ) {
        // Another model too: one plugged in (Tab drops it itself).
        let other_mouse = self.model.map(|m| m.name) != model.map(|m| m.name);
        if self.link != link || other_mouse {
            self.message = None;
        }
        self.model = model;
        self.link = link;
        self.reading = reading;
        self.settings = settings;
        self.edit = None;
    }

    /// Shows what a poll of a connected mouse read: the battery, the
    /// power-off and warning that come with it, and the active `stage`
    /// (None if it wasn't read). Keeps any pending edit. Another program
    /// (GearLink) can change power-off or the warning, and changing one here
    /// sends the other back as last read (`51 37`), so it must be this one.
    pub fn polled(&mut self, reading: Reading, stage: Option<usize>) {
        let s = &mut self.settings;
        s.power_off = reading.power_off.or(s.power_off);
        s.low_battery_warning = reading.low_battery_warning.or(s.low_battery_warning);
        if let Some(stage) = stage.filter(|&i| i < s.stages.len()) {
            s.active_stage = Some(stage);
        }
        self.reading = Some(reading);
    }

    pub fn ok(&mut self, text: impl Into<String>) {
        self.message = Some(Message {
            text: text.into(),
            error: false,
        });
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.message = Some(Message {
            text: text.into(),
            error: true,
        });
    }

    fn features(&self) -> Option<&'static Features> {
        self.model.map(|m| &m.features)
    }

    /// Why motion sync can't be changed right now, if it can't.
    fn motion_sync_lock(&self) -> Option<&'static str> {
        (self.settings.polling_rate == Some(PollingRate::HZ_8000)).then_some("not at 8000 Hz")
    }

    /// Why the lighting's colour or brightness can't be changed right now:
    /// an effect rogctl doesn't send, or one that picks its own colours
    /// (GearLink hides the colour then).
    fn lighting_lock(&self, control: Control) -> Option<&'static str> {
        let effect = self.settings.lighting?.effect;
        if !Effect::OFFERED.contains(&effect) {
            Some("pick an effect first")
        } else {
            (control == Control::LightingColor && !effect.uses_color())
                .then_some("the effect sets its own")
        }
    }

    pub fn rows(&self) -> Vec<Row> {
        if self.link != Link::Connected {
            return Vec::new();
        }
        let s = &self.settings;
        let row = |control| Row {
            control,
            locked: None,
        };
        let mut rows: Vec<Row> = (0..s.stages.len())
            .map(|i| row(Control::Stage(i)))
            .collect();
        for control in Control::FIXED {
            if self.value(control).is_some() {
                rows.push(Row {
                    control,
                    locked: match control {
                        Control::MotionSync => self.motion_sync_lock(),
                        // As in ASUS's own software.
                        Control::PowerSavingRate => s
                            .power_saving
                            .is_some_and(|p| !p.on)
                            .then_some("only while power saving is on"),
                        Control::LightingColor | Control::Brightness => self.lighting_lock(control),
                        Control::Stage(_)
                        | Control::PollingRate
                        | Control::Debounce
                        | Control::AngleSnapping
                        | Control::AngleTuning
                        | Control::LiftOff
                        | Control::PowerOff
                        | Control::LowBatteryWarning
                        | Control::PowerSaving
                        | Control::LightingEffect => None,
                    },
                });
            }
        }
        rows
    }

    fn controls(&self) -> Vec<Control> {
        self.rows()
            .into_iter()
            .filter(|r| r.locked.is_none())
            .map(|r| r.control)
            .collect()
    }

    /// The focused control: the last one focused if it can still be, else
    /// the nearest row that can, the next one first (a locked row stays
    /// shown, and focus goes back to it once it unlocks), else the first.
    pub fn focused(&self) -> Option<Control> {
        let rows = self.rows();
        let free = |r: &&Row| r.locked.is_none();
        let at = self
            .focus
            .and_then(|c| rows.iter().position(|r| r.control == c));
        let nearest = at.and_then(|i| {
            let (before, after) = rows.split_at(i);
            after
                .iter()
                .find(free)
                .or_else(|| before.iter().rev().find(free))
        });
        nearest
            .or_else(|| rows.iter().find(free))
            .map(|r| r.control)
    }

    /// Every value a setting with a short fixed list can take, in ←/→
    /// order, for drawing it as a scale. None for the others.
    pub fn choices(&self, control: Control) -> Option<Vec<Value>> {
        let f = self.features()?;
        let rates = |rates: &[PollingRate]| rates.iter().map(|&r| Value::PollingRate(r)).collect();
        let choices: Vec<Value> = match control {
            Control::PollingRate => rates(f.polling_rates),
            Control::PowerSavingRate => rates(f.power_saving_rates),
            Control::Debounce => (Debounce::MIN.code()..=Debounce::MAX.code())
                .map(|c| Value::Debounce(Debounce::from_code(c)))
                .collect(),
            Control::PowerOff => PowerOff::CHOICES.map(Value::PowerOff).to_vec(),
            Control::LowBatteryWarning => {
                let w = f.low_battery_warning?;
                (0..=w.max)
                    .step_by(usize::from(w.step.max(1)))
                    .map(Value::Percent)
                    .collect()
            }
            Control::Brightness => (0..=BRIGHTNESS_MAX)
                .step_by(usize::from(BRIGHTNESS_STEP))
                .map(Value::Brightness)
                .collect(),
            Control::Stage(_)
            | Control::AngleSnapping
            | Control::AngleTuning
            | Control::MotionSync
            | Control::LiftOff
            | Control::PowerSaving
            | Control::LightingEffect
            | Control::LightingColor => return None,
        };
        (!choices.is_empty()).then_some(choices)
    }

    /// The value on the mouse.
    pub fn value(&self, control: Control) -> Option<Value> {
        let s = &self.settings;
        match control {
            Control::Stage(i) => s.stages.get(i).map(|st| Value::Dpi(st.dpi)),
            Control::PollingRate => s.polling_rate.map(Value::PollingRate),
            Control::Debounce => s.debounce.map(Value::Debounce),
            Control::AngleSnapping => s.angle_snapping.map(Value::Switch),
            Control::AngleTuning => s.angle_tuning.map(Value::Degrees),
            Control::MotionSync => s.motion_sync.map(Value::Switch),
            Control::LiftOff => s.lift_off.map(Value::LiftOff),
            Control::PowerOff => s.power_off.map(Value::PowerOff),
            Control::LowBatteryWarning => s.low_battery_warning.map(|w| {
                w.percent()
                    .map_or(Value::UnknownPercent(w.code()), Value::Percent)
            }),
            Control::PowerSaving => s.power_saving.map(|p| Value::Switch(p.on)),
            Control::PowerSavingRate => s.power_saving.map(|p| Value::PollingRate(p.rate)),
            Control::LightingEffect => s.lighting.map(|l| Value::Effect(l.effect)),
            Control::LightingColor => s.lighting.map(|l| Value::Color(l.color)),
            Control::Brightness => s.lighting.map(|l| match l.brightness {
                pct @ 0..=BRIGHTNESS_MAX => Value::Brightness(pct),
                code => Value::UnknownPercent(code),
            }),
        }
    }

    /// The value being edited, if any, else the one on the mouse.
    fn shown(&self, control: Control) -> Option<Value> {
        match self.edit {
            Some(edit) if edit.control == control => Some(edit.value),
            Some(_) | None => self.value(control),
        }
    }

    pub fn handle_key(&mut self, code: KeyCode, mods: KeyModifiers) -> Option<Action> {
        if is_ctrl_c(code, mods) {
            self.quit = true;
            return None;
        }
        let code = if is_esc(code, mods) {
            KeyCode::Esc
        } else {
            code
        };
        // Ctrl+letter arrives as the letter with Ctrl held. It isn't that
        // letter's key: Ctrl+L, to redraw, would step a value. Ctrl+H is what
        // some terminals send for Backspace.
        let code = match code {
            KeyCode::Char('h') if mods.contains(KeyModifiers::CONTROL) => KeyCode::Backspace,
            KeyCode::Char(_) if mods.contains(KeyModifiers::CONTROL) => return None,
            other => other,
        };
        if self.help {
            // Help stays keyboard-only and swallows keys until closed.
            if matches!(code, KeyCode::Char('?' | 'q') | KeyCode::Esc) {
                self.help = false;
            }
            return None;
        }
        let big = mods.contains(KeyModifiers::SHIFT);
        // KeyCode has many keys rogctl doesn't use; they do nothing.
        match code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Char('r') => {
                self.edit = None;
                return Some(Action::Refresh);
            }
            KeyCode::Tab => {
                self.edit = None;
                return (self.devices > 1).then_some(Action::NextDevice);
            }
            KeyCode::Esc => {
                // The message is often about the edit, e.g. a DPI out of range.
                self.edit = None;
                self.message = None;
            }
            KeyCode::Up | KeyCode::Char('k') => self.move_focus(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_focus(1),
            KeyCode::Left | KeyCode::Char('h') => self.adjust(-1, big),
            KeyCode::Right | KeyCode::Char('l') => self.adjust(1, big),
            // Shift+h and Shift+l arrive as capitals.
            KeyCode::Char('H') => self.adjust(-1, true),
            KeyCode::Char('L') => self.adjust(1, true),
            KeyCode::PageDown => self.adjust(-1, true),
            KeyCode::PageUp => self.adjust(1, true),
            KeyCode::Char(c @ '0'..='9') => self.type_digit(c),
            KeyCode::Backspace => self.backspace(),
            KeyCode::Enter | KeyCode::Char(' ') => return self.confirm(),
            _ => {}
        }
        None
    }

    /// While the terminal is too small to show the settings, keys only quit
    /// (q, Ctrl+C): nothing may change what can't be seen, so a pending edit
    /// waits, unapplied, for the terminal to grow.
    pub fn handle_key_too_small(&mut self, code: KeyCode, mods: KeyModifiers) {
        let q = code == KeyCode::Char('q') && !mods.contains(KeyModifiers::CONTROL);
        self.quit |= q || is_ctrl_c(code, mods);
    }

    /// Only Enter's path writes. A click selects a row, then applies like
    /// Enter; a click on a scale's value or the wheel (up is higher) only
    /// changes the pending edit. A click while help is open closes it.
    pub fn handle_mouse(&mut self, kind: MouseEventKind, target: Option<Target>) -> Option<Action> {
        let dir = match kind {
            MouseEventKind::Down(MouseButton::Left) => 0,
            MouseEventKind::ScrollUp => 1,
            MouseEventKind::ScrollDown => -1,
            // Other buttons, releases, drags and sideways scrolling do nothing.
            _ => return None,
        };
        let click = dir == 0;
        if self.help {
            self.help = !click;
            return None;
        }
        let (control, choice) = match target? {
            Target::Row(control) => (control, None),
            Target::Choice(control, value) => (control, Some(value)),
        };
        // Locked rows can't be focused, so they don't take clicks either.
        if !self.controls().contains(&control) {
            return None;
        }
        if self.focused() != Some(control) {
            self.focus = Some(control);
            self.edit = None;
            if click && choice.is_none() {
                return None;
            }
        }
        if !click {
            self.adjust(dir, false);
            return None;
        }
        match choice {
            Some(value) if self.shown(control) != Some(value) => {
                self.set_edit(control, value, false);
                None
            }
            Some(_) | None => self.confirm(),
        }
    }

    fn move_focus(&mut self, by: isize) {
        self.edit = None;
        let controls = self.controls();
        let Some(current) = self.focused() else {
            return;
        };
        let at = controls.iter().position(|&c| c == current).unwrap_or(0);
        let next = at
            .saturating_add_signed(by)
            .min(controls.len().saturating_sub(1));
        self.focus = controls.get(next).copied();
    }

    /// Stores an edit, or drops it if it's back to the mouse's value.
    fn set_edit(&mut self, control: Control, value: Value, typed: bool) {
        self.edit = (typed || self.value(control) != Some(value)).then_some(Edit {
            control,
            value,
            typed,
        });
    }

    fn adjust(&mut self, dir: i8, big: bool) {
        let (Some(control), Some(f)) = (self.focused(), self.features()) else {
            return;
        };
        let Some(current) = self.shown(control) else {
            return;
        };
        self.set_edit(control, step(f, control, current, dir, big), false);
    }

    /// Whether ← and → would change what `control` shows, for drawing only
    /// the arrows that do something.
    pub fn can_step(&self, control: Control) -> (bool, bool) {
        let (Some(f), Some(current)) = (self.features(), self.shown(control)) else {
            return (false, false);
        };
        let moves = |dir| step(f, control, current, dir, false) != current;
        (moves(-1), moves(1))
    }

    fn type_digit(&mut self, c: char) {
        let Some(control @ Control::Stage(_)) = self.focused() else {
            return;
        };
        let digit = c.to_digit(10).unwrap_or(0);
        let dpi = match self.edit {
            Some(Edit {
                control: edited,
                value: Value::Dpi(dpi),
                typed: true,
            }) if edited == control => dpi.saturating_mul(10).saturating_add(digit).min(999_999),
            Some(_) | None => digit,
        };
        self.set_edit(control, Value::Dpi(dpi), true);
    }

    fn backspace(&mut self) {
        if let Some(Edit {
            control,
            value: Value::Dpi(dpi),
            typed: true,
        }) = self.edit
        {
            self.edit = (dpi >= 10).then_some(Edit {
                control,
                value: Value::Dpi(dpi / 10),
                typed: true,
            });
        }
    }

    /// Enter: sends the edit; without one, turns a switch on or off, or makes
    /// a DPI stage the active one.
    fn confirm(&mut self) -> Option<Action> {
        let control = self.focused()?;
        self.features()?;
        let edit = self.edit.take().filter(|e| e.control == control);
        let value = match edit {
            Some(edit) => edit.value,
            None => match (control, self.value(control)?) {
                // `activate()` says why where only the mouse's DPI button
                // picks the stage.
                (Control::Stage(i), _) => return self.applying(self.activate(i), None),
                (_, Value::Switch(on)) => Value::Switch(!on),
                // Other values change with ←/→ first.
                (
                    _,
                    Value::Dpi(_)
                    | Value::PollingRate(_)
                    | Value::Debounce(_)
                    | Value::Degrees(_)
                    | Value::LiftOff(_)
                    | Value::PowerOff(_)
                    | Value::Percent(_)
                    | Value::UnknownPercent(_)
                    | Value::Effect(_)
                    | Value::Color(_)
                    | Value::Brightness(_),
                ) => return None,
            },
        };
        self.applying(self.change(control, value), edit)
    }

    /// The action for a planned change. A refused one shows why, keeping
    /// `edit` to fix (a typed DPI out of range); one that changes nothing
    /// does nothing.
    fn applying(
        &mut self,
        planned: Result<Planned, Refusal>,
        edit: Option<Edit>,
    ) -> Option<Action> {
        match planned {
            Ok(Planned { change, done }) => Some(Action::Apply { change, done }),
            Err(Refusal::Unchanged(_)) => None,
            Err(Refusal::NotNow(why) | Refusal::Invalid(why)) => {
                self.error(why);
                self.edit = edit;
                None
            }
        }
    }

    /// The change that sets `control` to `value`, checked against what the
    /// mouse takes and has now. The one check for every way of changing a
    /// setting: Enter and clicks here, `rogctl settings set` and `import`.
    pub fn change(&self, control: Control, value: Value) -> Result<Planned, Refusal> {
        let label = control.label();
        let (Some(f), Some(row)) = (
            self.features(),
            self.rows().into_iter().find(|r| r.control == control),
        ) else {
            return Err(Refusal::Invalid(format!(
                "{label}: this mouse doesn't have it"
            )));
        };
        // Before the range check too: a value another program set outside
        // rogctl's choices (brightness 35%) is no error while it stays.
        let unchanged = |value| {
            (self.value(control) == Some(value))
                .then(|| Refusal::Unchanged(format!("{label} is already {value}")))
        };
        if let Some(refusal) = unchanged(value) {
            return Err(refusal);
        }
        let value = self.checked(f, control, value)?;
        if let Some(refusal) = unchanged(value) {
            return Err(refusal);
        }
        if let Some(why) = row.locked {
            return Err(Refusal::NotNow(format!(
                "{label} can't be changed now: {why}"
            )));
        }
        if let Value::Effect(effect) = value
            && !Effect::OFFERED.contains(&effect)
        {
            return Err(Refusal::NotNow(format!(
                "rogctl doesn't set the {value} effect"
            )));
        }
        let change = self
            .change_for(control, value)
            .ok_or_else(|| Refusal::Invalid(format!("{label} can't be {value}")))?;
        Ok(Planned {
            change,
            done: format!("{label} set to {value}"),
        })
    }

    /// The change that makes DPI stage `stage` (from 0) the active one.
    /// The active stage may be unknown (a reply naming no stage): any can
    /// be picked then.
    pub fn activate(&self, stage: usize) -> Result<Planned, Refusal> {
        let stages = self.settings.stages.len();
        let Some(f) = self.features().filter(|_| stages > 1) else {
            return Err(Refusal::Invalid(
                "Active DPI stage: this mouse doesn't have it".into(),
            ));
        };
        if stage >= stages {
            return Err(Refusal::Invalid(format!("DPI stage must be 1 to {stages}")));
        }
        let done = format!("DPI stage {} is active", stage + 1);
        if self.settings.active_stage == Some(stage) {
            return Err(Refusal::Unchanged(format!(
                "DPI stage {} is already active",
                stage + 1
            )));
        }
        if !f.dpi.switchable {
            return Err(Refusal::NotNow(
                "Active DPI stage: only the mouse's DPI button changes it".into(),
            ));
        }
        Ok(Planned {
            change: Change::ActiveStage(stage),
            done,
        })
    }

    /// `value` as the mouse takes it (a DPI snapped to its step), or why it
    /// can't: out of range, or not one of the setting's choices.
    fn checked(&self, f: &Features, control: Control, value: Value) -> Result<Value, Refusal> {
        let label = control.label();
        if let Some(choices) = self.choices(control)
            && !choices.contains(&value)
        {
            let list: Vec<String> = choices.iter().map(ToString::to_string).collect();
            return Err(Refusal::Invalid(format!(
                "{label} must be one of: {}",
                list.join(", ")
            )));
        }
        match value {
            Value::Dpi(dpi) if !(f.dpi.min..=f.dpi.max).contains(&dpi) => Err(Refusal::Invalid(
                format!("DPI must be {} to {}", f.dpi.min, f.dpi.max),
            )),
            Value::Dpi(dpi) => Ok(Value::Dpi(protocol::snap_dpi(&f.dpi, dpi))),
            Value::Degrees(d) => match f.angle_tuning {
                Some(t) if (t.min..=t.max).contains(&d) && d % t.step.max(1) == 0 => Ok(value),
                Some(t) => Err(Refusal::Invalid(format!(
                    "{label} must be {} to {} degrees, in steps of {}",
                    t.min, t.max, t.step
                ))),
                None => Err(Refusal::Invalid(format!(
                    "{label}: this mouse doesn't have it"
                ))),
            },
            Value::LiftOff(LiftOff::Unknown(_)) => {
                Err(Refusal::Invalid(format!("{label} must be Low or High")))
            }
            Value::Effect(Effect::Unknown(_)) => {
                Err(Refusal::Invalid(format!("{label}: unknown effect")))
            }
            Value::UnknownPercent(_) => Err(Refusal::Invalid(format!("{label}: unknown value"))),
            Value::PollingRate(_)
            | Value::Debounce(_)
            | Value::Switch(_)
            | Value::LiftOff(_)
            | Value::PowerOff(_)
            | Value::Percent(_)
            | Value::Effect(_)
            | Value::Color(_)
            | Value::Brightness(_) => Ok(value),
        }
    }

    /// The values a setting can be named as, for `rogctl settings set`: its
    /// choices, both ways of a switch, the effects rogctl knows and the
    /// standard colours. Empty for DPI and angle tuning, which take numbers.
    pub fn named_values(&self, control: Control) -> Vec<Value> {
        if let Some(choices) = self.choices(control) {
            return choices;
        }
        match control {
            Control::AngleSnapping | Control::MotionSync | Control::PowerSaving => {
                vec![Value::Switch(false), Value::Switch(true)]
            }
            Control::LiftOff => vec![Value::LiftOff(LiftOff::Low), Value::LiftOff(LiftOff::High)],
            Control::LightingEffect => Effect::KNOWN.map(Value::Effect).to_vec(),
            Control::LightingColor => COLORS.map(|(_, c)| Value::Color(c)).to_vec(),
            Control::Stage(_)
            | Control::PollingRate
            | Control::Debounce
            | Control::AngleTuning
            | Control::PowerOff
            | Control::LowBatteryWarning
            | Control::PowerSavingRate
            | Control::Brightness => Vec::new(),
        }
    }

    fn change_for(&self, control: Control, value: Value) -> Option<Change> {
        let s = &self.settings;
        // A value only ever belongs to its own control; other pairs don't occur.
        Some(match (control, value) {
            (Control::Stage(stage), Value::Dpi(dpi)) => Change::StageDpi {
                stage,
                dpi,
                color: s.stages.get(stage)?.color,
            },
            (Control::PollingRate, Value::PollingRate(rate)) => Change::PollingRate(rate),
            (Control::Debounce, Value::Debounce(d)) => Change::Debounce(d),
            (Control::AngleSnapping, Value::Switch(on)) => Change::AngleSnapping(on),
            (Control::AngleTuning, Value::Degrees(d)) => Change::AngleTuning(d),
            (Control::MotionSync, Value::Switch(on)) => Change::MotionSync(on),
            (Control::LiftOff, Value::LiftOff(l)) => Change::LiftOff(l),
            // The other half goes back as read, even a code rogctl doesn't
            // offer, so it stays as the mouse had it (tui.md, "Unknown
            // values show").
            (Control::PowerOff, Value::PowerOff(power_off)) => Change::Energy {
                power_off,
                low_battery_warning: s.low_battery_warning,
            },
            (Control::LowBatteryWarning, Value::Percent(percent)) => Change::Energy {
                power_off: s.power_off.unwrap_or(PowerOff::NEVER),
                low_battery_warning: Some(Warning::from_percent(
                    self.features()?.low_battery_warning?,
                    percent,
                )),
            },
            (Control::PowerSaving, Value::Switch(on)) => Change::PowerSaving(PowerSaving {
                on,
                ..s.power_saving?
            }),
            (Control::PowerSavingRate, Value::PollingRate(rate)) => {
                Change::PowerSaving(PowerSaving {
                    rate,
                    ..s.power_saving?
                })
            }
            (Control::LightingEffect, Value::Effect(effect)) => Change::Lighting(Lighting {
                effect,
                ..s.lighting?
            }),
            (Control::LightingColor, Value::Color(color)) => Change::Lighting(Lighting {
                color,
                ..s.lighting?
            }),
            (Control::Brightness, Value::Brightness(brightness)) => Change::Lighting(Lighting {
                brightness,
                ..s.lighting?
            }),
            // A control paired with another control's value. Listed by
            // control, so a new one doesn't compile until it has a change.
            (
                Control::Stage(_)
                | Control::PollingRate
                | Control::Debounce
                | Control::AngleSnapping
                | Control::AngleTuning
                | Control::MotionSync
                | Control::LiftOff
                | Control::PowerOff
                | Control::LowBatteryWarning
                | Control::PowerSaving
                | Control::PowerSavingRate
                | Control::LightingEffect
                | Control::LightingColor
                | Control::Brightness,
                _,
            ) => return None,
        })
    }

    /// In demo mode: what reading the mouse back after `change` would show.
    pub fn simulate(&mut self, change: &Change) {
        let Some(f) = self.features() else {
            return;
        };
        let s = &mut self.settings;
        match *change {
            Change::ActiveStage(i) => s.active_stage = Some(i),
            Change::StageDpi { stage, dpi, .. } => {
                if let Some(st) = s.stages.get_mut(stage) {
                    st.dpi = protocol::snap_dpi(&f.dpi, dpi);
                }
            }
            Change::PollingRate(rate) => s.polling_rate = Some(rate),
            Change::Debounce(d) => s.debounce = Some(d),
            Change::AngleSnapping(on) => s.angle_snapping = Some(on),
            Change::AngleTuning(d) => s.angle_tuning = Some(d),
            Change::MotionSync(on) => s.motion_sync = Some(on),
            Change::LiftOff(l) => s.lift_off = Some(l),
            Change::Energy {
                power_off,
                low_battery_warning,
            } => {
                s.power_off = s.power_off.map(|_| power_off);
                s.low_battery_warning = s.low_battery_warning.and(low_battery_warning);
            }
            Change::PowerSaving(p) => s.power_saving = Some(p),
            Change::Lighting(l) => s.lighting = Some(l),
        }
    }
}

/// The polling rates `control` offers, if it's a rate.
fn rates(f: &Features, control: Control) -> &'static [PollingRate] {
    match control {
        Control::PowerSavingRate => f.power_saving_rates,
        Control::Stage(_)
        | Control::PollingRate
        | Control::Debounce
        | Control::AngleSnapping
        | Control::AngleTuning
        | Control::MotionSync
        | Control::LiftOff
        | Control::PowerOff
        | Control::LowBatteryWarning
        | Control::PowerSaving
        | Control::LightingEffect
        | Control::LightingColor
        | Control::Brightness => f.polling_rates,
    }
}

/// The next value ←/→ gives `control`. `big` (Shift, PgUp/PgDn) jumps
/// further.
fn step(f: &Features, control: Control, current: Value, dir: i8, big: bool) -> Value {
    let up = dir > 0;
    let rates = rates(f, control);
    match current {
        Value::Dpi(dpi) => {
            let by = f.dpi.step.max(50) * if big { 10 } else { 1 };
            let next = if up {
                dpi.saturating_add(by)
            } else {
                dpi.saturating_sub(by)
            };
            Value::Dpi(protocol::snap_dpi(&f.dpi, next))
        }
        Value::PollingRate(rate) => {
            let rates = rates.iter().copied();
            let next = match (up, big) {
                (true, true) => rates.last(),
                (false, true) => rates.min(),
                (true, false) => rates.filter(|&r| r > rate).min(),
                (false, false) => rates.filter(|&r| r < rate).max(),
            };
            Value::PollingRate(next.unwrap_or(rate))
        }
        Value::Debounce(d) => Value::Debounce(match (up, big) {
            (true, true) => Debounce::MAX,
            (false, true) => Debounce::MIN,
            (true, false) => Debounce::from_code(d.code().saturating_add(1)).clamped(),
            (false, false) => Debounce::from_code(d.code().saturating_sub(1)).clamped(),
        }),
        Value::Switch(on) => Value::Switch(!on),
        Value::Degrees(d) => {
            let Some(t) = f.angle_tuning else {
                return current;
            };
            let by = t.step * if big { 5 } else { 1 };
            let next = if up {
                d.saturating_add(by)
            } else {
                d.saturating_sub(by)
            };
            // To a multiple of the step, which `App::change()` asks for,
            // should another program have set one between: the nearest on the
            // way, so none is skipped.
            let next = next.clamp(t.min, t.max);
            let past = next.rem_euclid(t.step.max(1));
            Value::Degrees(if up || past == 0 {
                next - past
            } else {
                next - past + t.step
            })
        }
        Value::LiftOff(LiftOff::Low) => Value::LiftOff(LiftOff::High),
        Value::LiftOff(LiftOff::High) => Value::LiftOff(LiftOff::Low),
        Value::LiftOff(LiftOff::Unknown(_)) => {
            Value::LiftOff(if up { LiftOff::High } else { LiftOff::Low })
        }
        Value::PowerOff(p) => Value::PowerOff(walk(&PowerOff::CHOICES, p, up, big)),
        // As `walk()` steps from a value not among the choices.
        Value::UnknownPercent(_) if control == Control::Brightness => {
            Value::Brightness(if up { BRIGHTNESS_MAX } else { 0 })
        }
        Value::UnknownPercent(_) => match f.low_battery_warning {
            Some(w) if up => Value::Percent(w.max),
            Some(_) => Value::Percent(0),
            None => current,
        },
        Value::Percent(pct) => {
            let Some(w) = f.low_battery_warning else {
                return current;
            };
            // Above the max (other software set it): → can't raise it, ←
            // brings it within.
            if pct > w.max {
                return if up { current } else { Value::Percent(w.max) };
            }
            Value::Percent(step_percent(pct, w.step, w.max, up, big))
        }
        Value::Effect(effect) => Value::Effect(walk(&Effect::OFFERED, effect, up, big)),
        Value::Color(color) => Value::Color(walk(&COLORS.map(|(_, c)| c), color, up, big)),
        Value::Brightness(pct) => {
            Value::Brightness(step_percent(pct, BRIGHTNESS_STEP, BRIGHTNESS_MAX, up, big))
        }
    }
}

/// The next multiple of `step` above `pct` (below it, `up` false), at most
/// `max`, or the last (0) with `big`. From between two, the nearer one that
/// way, so none is skipped.
fn step_percent(pct: u8, step: u8, max: u8, up: bool, big: bool) -> u8 {
    let step = step.max(1);
    match (up, big) {
        (true, true) => max,
        (false, true) => 0,
        (true, false) => (pct / step).saturating_add(1).saturating_mul(step).min(max),
        (false, false) => pct.div_ceil(step).saturating_sub(1).saturating_mul(step),
    }
}

/// The next of `choices` after `current` (before it, `up` false), or the
/// last (first) with `big`. A value not among them steps to an end.
fn walk<T: Copy + PartialEq>(choices: &[T], current: T, up: bool, big: bool) -> T {
    let at = choices.iter().position(|&c| c == current);
    let last = choices.len().saturating_sub(1);
    let next = match (at, up, big) {
        (_, true, true) | (None, true, false) => last,
        (_, false, true) | (None, false, false) => 0,
        (Some(i), true, false) => (i + 1).min(last),
        (Some(i), false, false) => i.saturating_sub(1),
    };
    choices.get(next).copied().unwrap_or(current)
}

/// Ctrl+C quits from every screen, help and the too-small notice included.
pub fn is_ctrl_c(code: KeyCode, mods: KeyModifiers) -> bool {
    mods.contains(KeyModifiers::CONTROL) && code == KeyCode::Char('c')
}

/// Esc, or a key read together with one (typed fast in tmux, batched by SSH),
/// which arrives as Alt+key: it counts as the Esc, or Esc then Enter would
/// apply the edit it cancels. Arrows with Alt held are their own sequences, so
/// they stay arrows.
pub fn is_esc(code: KeyCode, mods: KeyModifiers) -> bool {
    match code {
        KeyCode::Esc => true,
        KeyCode::Char(_) | KeyCode::Enter | KeyCode::Backspace | KeyCode::Tab => {
            mods.contains(KeyModifiers::ALT)
        }
        // KeyCode has many keys rogctl doesn't use.
        _ => false,
    }
}

/// Finds a model by name for `--demo`, ignoring case; the wireless entry if
/// there are both.
pub fn find_model(name: &str) -> Option<&'static Model> {
    let named = || MODELS.iter().filter(|m| m.name.eq_ignore_ascii_case(name));
    named().find(|m| m.wireless).or_else(|| named().next())
}

pub const DEMO_MODEL: &str = "ROG Harpe II Ace";

/// The model `--demo` shows: `name`, or the default. An unknown name's error
/// lists the names it takes, one per line.
pub fn demo_model(name: Option<&str>) -> Result<&'static Model, String> {
    let name = name.unwrap_or(DEMO_MODEL);
    find_model(name).ok_or_else(|| {
        let mut names: Vec<&str> = Vec::new();
        for m in MODELS {
            if !names.contains(&m.name) {
                names.push(m.name);
            }
        }
        let mut text = format!("Unknown model {name:?}. --demo takes one of:\n");
        for name in names {
            text.push_str(&format!("  {name}\n"));
        }
        text
    })
}

/// Plausible settings for `--demo`, within what `f` allows.
pub fn demo_state(f: &Features) -> (Reading, MouseSettings) {
    const STAGE_COLORS: [[u8; 3]; 4] =
        [[0xff, 0, 0], [0, 0xff, 0], [0, 0x80, 0xff], [0xff, 0xff, 0]];
    let d = &f.dpi;
    let stages = [400, 800, 1600, 3200]
        .into_iter()
        .zip(STAGE_COLORS)
        .take(usize::from(d.stages))
        .map(|(dpi, color)| DpiStage {
            dpi: protocol::snap_dpi(d, dpi),
            color: d.colors.then_some(color),
        })
        .collect();
    let power_off = f.power_off.map(|_| PowerOff::from_code(4));
    let low_battery_warning = f
        .low_battery_warning
        .map(|w| Warning::from_percent(w, (20 / w.step).max(1) * w.step));
    let reading = Reading {
        battery: 80,
        charging: false,
        power_off,
        low_battery_warning,
    };
    let settings = MouseSettings {
        stages,
        active_stage: (d.stages > 1).then_some(1),
        polling_rate: f
            .polling_rates
            .iter()
            .copied()
            .filter(|r| r.hz() <= 1000)
            .max()
            .or_else(|| f.polling_rates.first().copied()),
        debounce: f.debounce.then_some(Debounce::MIN),
        angle_snapping: f.angle_snapping.then_some(false),
        angle_tuning: f.angle_tuning.map(|_| 0),
        motion_sync: f.motion_sync.then_some(true),
        lift_off: f.lift_off.map(|_| LiftOff::Low),
        power_off,
        low_battery_warning,
        power_saving: f
            .power_saving_rates
            .iter()
            .copied()
            .filter(|r| r.hz() <= 1000)
            .max()
            .map(|rate| PowerSaving { on: false, rate }),
        lighting: f.lighting.map(|_| Lighting {
            effect: Effect::Static,
            brightness: 50,
            color: COLORS[0].1,
        }),
    };
    (reading, settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo(name: &str) -> App {
        let model = find_model(name).unwrap();
        let (reading, settings) = demo_state(&model.features);
        let mut app = App::new(true);
        app.show(Some(model), Link::Connected, Some(reading), settings);
        app
    }

    fn press(app: &mut App, code: KeyCode) -> Option<Action> {
        app.handle_key(code, KeyModifiers::NONE)
    }

    fn focus(app: &mut App, control: Control) {
        for _ in 0..app.controls().len() {
            press(app, KeyCode::Up);
        }
        while app.focused() != Some(control) {
            assert!(
                app.controls().last() != app.focused().as_ref(),
                "{control:?} not reachable"
            );
            press(app, KeyCode::Down);
        }
    }

    fn applied(action: Option<Action>) -> Change {
        match action {
            Some(Action::Apply { change, .. }) => change,
            other => panic!("expected a change, got {other:?}"),
        }
    }

    /// The request bytes `change` sends on `app`'s mouse.
    fn request(app: &App, change: &Change) -> Vec<u8> {
        let model = app.model.unwrap();
        protocol::change_request(model.report_id, &model.features, change)
            .unwrap()
            .bytes()
            .to_vec()
    }

    /// Settings as read from a battery reply whose warning byte (7) is
    /// `code`, and whose power-off byte is `power_off`.
    fn read_energy(app: &mut App, power_off: u8, code: u8) {
        let model = app.model.unwrap();
        let mut reply = [0u8; 16];
        reply[..3].copy_from_slice(&[model.report_id, 0x12, 0x07]);
        reply[5] = 2;
        reply[model.features.power_off.unwrap()] = power_off;
        reply[7] = code;
        let r = protocol::parse_battery(model.battery, &model.features, &reply).unwrap();
        app.settings.power_off = r.power_off;
        app.settings.low_battery_warning = r.low_battery_warning;
    }

    #[test]
    fn rows_follow_one_order_and_skip_what_a_model_lacks() {
        let controls = |name| demo(name).controls();
        assert_eq!(
            controls("ROG Harpe II Ace"),
            [
                Control::Stage(0),
                Control::Stage(1),
                Control::Stage(2),
                Control::Stage(3),
                Control::PollingRate,
                Control::AngleSnapping,
                Control::AngleTuning,
                Control::MotionSync,
                Control::LiftOff,
                Control::PowerOff,
                Control::LowBatteryWarning,
                Control::PowerSaving,
                Control::LightingEffect,
                Control::LightingColor,
                Control::Brightness,
            ]
        );
        assert_eq!(
            controls("ASUS Mouse MD200"),
            [
                Control::Stage(0),
                Control::Stage(1),
                Control::PollingRate,
                Control::Debounce,
            ]
        );
    }

    /// `settings::model_has()` counts on this: every entry's demo shows
    /// every setting its `Features` have.
    #[test]
    fn demo_shows_every_setting_the_model_has() {
        for m in MODELS {
            let f = &m.features;
            let (_, s) = demo_state(f);
            let name = m.name;
            assert_eq!(s.stages.len(), usize::from(f.dpi.stages), "{name}");
            assert_eq!(s.active_stage.is_some(), f.dpi.stages > 1, "{name}");
            assert_eq!(
                s.polling_rate.is_some(),
                !f.polling_rates.is_empty(),
                "{name}"
            );
            assert_eq!(s.debounce.is_some(), f.debounce, "{name}");
            assert_eq!(s.angle_snapping.is_some(), f.angle_snapping, "{name}");
            assert_eq!(s.angle_tuning.is_some(), f.angle_tuning.is_some(), "{name}");
            assert_eq!(s.motion_sync.is_some(), f.motion_sync, "{name}");
            assert_eq!(s.lift_off.is_some(), f.lift_off.is_some(), "{name}");
            assert_eq!(s.power_off.is_some(), f.power_off.is_some(), "{name}");
            let warning = f.low_battery_warning.is_some();
            assert_eq!(s.low_battery_warning.is_some(), warning, "{name}");
            let saving = !f.power_saving_rates.is_empty();
            assert_eq!(s.power_saving.is_some(), saving, "{name}");
            assert_eq!(s.lighting.is_some(), f.lighting.is_some(), "{name}");
        }
    }

    #[test]
    fn every_model_has_a_usable_demo() {
        for m in MODELS {
            let mut app = demo(m.name);
            assert!(!app.controls().is_empty(), "{}", m.name);
            for control in app.controls() {
                assert!(app.value(control).is_some(), "{} {control:?}", m.name);
            }
            // Walking every row and nudging it must never panic or lose focus.
            for _ in 0..app.controls().len() {
                press(&mut app, KeyCode::Right);
                press(&mut app, KeyCode::Left);
                press(&mut app, KeyCode::Down);
                assert!(app.focused().is_some(), "{}", m.name);
            }
        }
    }

    #[test]
    fn nothing_is_sent_until_enter() {
        let mut app = demo("ROG Harpe II Ace");
        focus(&mut app, Control::PollingRate);
        assert_eq!(press(&mut app, KeyCode::Right), None);
        assert_eq!(press(&mut app, KeyCode::Right), None);
        assert_eq!(
            app.edit.map(|e| e.value),
            Some(Value::PollingRate(PollingRate::HZ_4000))
        );
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            Change::PollingRate(PollingRate::HZ_4000)
        );
        assert_eq!(app.edit, None);
    }

    /// Behind the too-small notice no key applies, moves or drops anything;
    /// q and Ctrl+C still quit, with help open too.
    #[test]
    fn too_small_terminal_keys_only_quit() {
        let mut app = demo("ROG Harpe II Ace");
        focus(&mut app, Control::PollingRate);
        press(&mut app, KeyCode::Right);
        let edit = app.edit;
        for code in [
            KeyCode::Enter,
            KeyCode::Char(' '),
            KeyCode::Esc,
            KeyCode::Down,
            KeyCode::Left,
            KeyCode::Char('r'),
            KeyCode::Char('?'),
        ] {
            app.handle_key_too_small(code, KeyModifiers::NONE);
            assert!(!app.quit, "{code:?}");
        }
        assert_eq!(app.edit, edit);
        assert_eq!(app.focused(), Some(Control::PollingRate));
        assert!(!app.help);
        app.handle_key_too_small(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert!(app.quit);

        let mut app = demo("ROG Harpe II Ace");
        app.help = true;
        app.handle_key_too_small(KeyCode::Char('q'), KeyModifiers::NONE);
        assert!(app.quit, "q quits rather than closing hidden help");
    }

    #[test]
    fn esc_and_moving_away_cancel_an_edit() {
        let mut app = demo("ROG Harpe II Ace");
        focus(&mut app, Control::PollingRate);
        press(&mut app, KeyCode::Left);
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.edit, None);
        press(&mut app, KeyCode::Left);
        press(&mut app, KeyCode::Down);
        assert_eq!(app.edit, None);
        assert_eq!(press(&mut app, KeyCode::Up), None);
        assert_eq!(press(&mut app, KeyCode::Enter), None, "no edit to send");
    }

    #[test]
    fn returning_to_the_mouse_value_is_no_edit() {
        let mut app = demo("ROG Harpe II Ace");
        focus(&mut app, Control::PollingRate);
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Left);
        assert_eq!(app.edit, None);
    }

    #[test]
    fn dpi_steps_clamp_and_accept_typed_values() {
        let mut app = demo("ROG Harpe II Ace");
        // Stage 1 is 400; 50 per step, 500 with Shift, never under 100.
        press(&mut app, KeyCode::Right);
        assert_eq!(app.edit.map(|e| e.value), Some(Value::Dpi(450)));
        app.handle_key(KeyCode::Left, KeyModifiers::SHIFT);
        assert_eq!(app.edit.map(|e| e.value), Some(Value::Dpi(100)));
        app.handle_key(KeyCode::Char('L'), KeyModifiers::SHIFT);
        assert_eq!(app.edit.map(|e| e.value), Some(Value::Dpi(600)), "Shift+l");
        app.handle_key(KeyCode::Char('H'), KeyModifiers::SHIFT);
        assert_eq!(app.edit.map(|e| e.value), Some(Value::Dpi(100)), "Shift+h");

        for c in "1625".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            Change::StageDpi {
                stage: 0,
                dpi: 1650,
                color: Some([0xff, 0, 0])
            },
            "rounded to the nearest 50, with the stage colour"
        );

        for c in "99".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert_eq!(press(&mut app, KeyCode::Enter), None, "under 100");
        assert!(app.message.as_ref().is_some_and(|m| m.error));
        press(&mut app, KeyCode::Esc);
        assert_eq!((app.edit, &app.message), (None, &None), "Esc drops both");
        for c in "99".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Backspace);
        press(&mut app, KeyCode::Backspace);
        assert_eq!(app.edit, None);

        // A reread of the same mouse keeps the message; one that went to
        // sleep drops it, as it was about the old screen.
        let (model, reading, settings) = (app.model, app.reading, app.settings.clone());
        app.show(model, Link::Connected, reading, settings);
        assert!(app.message.is_some());
        app.show(model, Link::Asleep, None, MouseSettings::default());
        assert_eq!(app.message, None);
    }

    #[test]
    fn enter_makes_a_stage_active_when_the_mouse_allows_it() {
        let mut app = demo("ROG Harpe II Ace");
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            Change::ActiveStage(0)
        );
        focus(&mut app, Control::Stage(1));
        assert_eq!(press(&mut app, KeyCode::Enter), None, "already active");

        let mut app = demo("ROG Chakram");
        assert_ne!(app.settings.active_stage, Some(0));
        assert_eq!(press(&mut app, KeyCode::Enter), None, "not switchable");
        assert!(app.message.is_some(), "says why");
    }

    #[test]
    fn switches_toggle_on_enter() {
        let mut app = demo("ROG Harpe II Ace");
        focus(&mut app, Control::AngleSnapping);
        assert_eq!(
            applied(press(&mut app, KeyCode::Char(' '))),
            Change::AngleSnapping(true)
        );
    }

    /// Focus on a row that locks moves to the nearest one, not the top, and
    /// back once it unlocks.
    #[test]
    fn focus_leaves_a_locked_row_for_the_next() {
        let mut app = demo("ROG Harpe II Ace");
        focus(&mut app, Control::MotionSync);
        app.simulate(&Change::PollingRate(PollingRate::HZ_8000));
        assert_eq!(app.focused(), Some(Control::LiftOff));
        app.simulate(&Change::PollingRate(PollingRate::HZ_1000));
        assert_eq!(app.focused(), Some(Control::MotionSync));
    }

    #[test]
    fn motion_sync_locks_at_8000_hz() {
        let mut app = demo("ROG Harpe II Ace");
        assert!(app.controls().contains(&Control::MotionSync));
        app.simulate(&Change::PollingRate(PollingRate::HZ_8000));
        assert!(!app.controls().contains(&Control::MotionSync));
        let row = app
            .rows()
            .into_iter()
            .find(|r| r.control == Control::MotionSync);
        assert!(row.unwrap().locked.is_some(), "still shown");
    }

    #[test]
    fn energy_changes_keep_the_other_value() {
        let mut app = demo("ROG Harpe II Ace");
        let w = app.model.unwrap().features.low_battery_warning.unwrap();
        focus(&mut app, Control::LowBatteryWarning);
        press(&mut app, KeyCode::Right);
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            Change::Energy {
                power_off: PowerOff::from_code(4),
                low_battery_warning: Some(Warning::from_percent(w, 30))
            }
        );

        focus(&mut app, Control::PowerOff);
        press(&mut app, KeyCode::Right);
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            Change::Energy {
                power_off: PowerOff::NEVER,
                low_battery_warning: Some(Warning::from_percent(w, 20))
            }
        );

        // A warning above the model's max (set by other software) goes back
        // as it was; stepping it brings it within the max.
        app.settings.low_battery_warning = Some(Warning::from_percent(w, 80));
        focus(&mut app, Control::PowerOff);
        press(&mut app, KeyCode::Left);
        let Change::Energy {
            low_battery_warning,
            ..
        } = applied(press(&mut app, KeyCode::Enter))
        else {
            panic!("not an energy change");
        };
        assert_eq!(low_battery_warning, Some(Warning::from_percent(w, 80)));
        focus(&mut app, Control::LowBatteryWarning);
        assert_eq!(app.can_step(Control::LowBatteryWarning), (true, false));
        press(&mut app, KeyCode::Right);
        assert_eq!(app.edit, None, "→ doesn't lower it");
        press(&mut app, KeyCode::Left);
        assert_eq!(app.edit.map(|e| e.value), Some(Value::Percent(50)));
    }

    /// A power-off change sends the warning byte back exactly as read, past
    /// the max or 100% (a quarters code of 5 or more) included, and a
    /// warning change sends power-off back as read, an unknown code too.
    #[test]
    fn energy_changes_send_the_other_byte_back_as_read() {
        for (name, code) in [
            ("ROG Chakram", 5),
            ("ROG Chakram", 0xff),
            ("ROG Keris Wireless", 0x0b),
            ("ROG Harpe II Ace", 150),
            ("ROG Harpe II Ace", 0xff),
        ] {
            let mut app = demo(name);
            read_energy(&mut app, 4, code);
            focus(&mut app, Control::PowerOff);
            press(&mut app, KeyCode::Right);
            let change = applied(press(&mut app, KeyCode::Enter));
            let report_id = app.model.unwrap().report_id;
            assert_eq!(
                request(&app, &change),
                [report_id, 0x51, 0x37, 0, 0, 0xff, 0, code],
                "{name} {code:#04x}"
            );
        }

        // Quarters: 50% is code 2; the unknown power-off code goes back.
        let mut app = demo("ROG Chakram");
        read_energy(&mut app, 0x09, 1);
        focus(&mut app, Control::LowBatteryWarning);
        press(&mut app, KeyCode::Right);
        let change = applied(press(&mut app, KeyCode::Enter));
        assert_eq!(request(&app, &change), [0, 0x51, 0x37, 0, 0, 0x09, 0, 2]);
    }

    /// A warning byte past 100% reads as unknown, as an unknown power-off
    /// code does, ←/→ pick a valid level from it, and it's never a choice.
    #[test]
    fn a_warning_past_100_percent_reads_unknown() {
        for (name, code, max) in [
            ("ROG Chakram", 5, 100),
            ("ROG Keris Wireless", 0x0b, 50),
            ("ROG Harpe II Ace", 150, 50),
            ("ROG Harpe II Ace", 0xff, 50),
        ] {
            let mut app = demo(name);
            read_energy(&mut app, 4, code);
            let unknown = Value::UnknownPercent(code);
            let what = format!("{name} {code:#04x}");
            assert_eq!(
                app.value(Control::LowBatteryWarning),
                Some(unknown),
                "{what}"
            );
            assert_eq!(unknown.to_string(), format!("Unknown ({code:#04x})"));
            assert!(
                matches!(
                    app.change(Control::LowBatteryWarning, Value::UnknownPercent(code ^ 1)),
                    Err(Refusal::Invalid(_))
                ),
                "{what}"
            );
            focus(&mut app, Control::LowBatteryWarning);
            assert_eq!(app.can_step(Control::LowBatteryWarning), (true, true));
            press(&mut app, KeyCode::Right);
            assert_eq!(
                app.edit.map(|e| e.value),
                Some(Value::Percent(max)),
                "{what}"
            );
            press(&mut app, KeyCode::Esc);
            press(&mut app, KeyCode::Left);
            assert_eq!(app.edit.map(|e| e.value), Some(Value::Percent(0)), "{what}");
            assert!(
                app.change(Control::LowBatteryWarning, Value::Percent(0))
                    .is_ok()
            );
        }
    }

    #[test]
    fn warning_steps_in_quarters_where_the_mouse_needs_it() {
        let mut app = demo("ROG Keris Wireless");
        focus(&mut app, Control::LowBatteryWarning);
        assert_eq!(
            app.value(Control::LowBatteryWarning),
            Some(Value::Percent(25))
        );
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Right);
        assert_eq!(
            app.edit.map(|e| e.value),
            Some(Value::Percent(50)),
            "max 50"
        );
    }

    #[test]
    fn simulated_changes_show_up() {
        let mut app = demo("ROG Harpe II Ace");
        focus(&mut app, Control::Stage(2));
        press(&mut app, KeyCode::Right);
        let change = applied(press(&mut app, KeyCode::Enter));
        app.simulate(&change);
        assert_eq!(app.value(Control::Stage(2)), Some(Value::Dpi(1650)));
        assert_eq!(app.focused(), Some(Control::Stage(2)), "focus kept");
    }

    #[test]
    fn help_swallows_keys_until_closed() {
        let mut app = demo("ROG Harpe II Ace");
        press(&mut app, KeyCode::Char('?'));
        assert_eq!(press(&mut app, KeyCode::Enter), None);
        assert_eq!(press(&mut app, KeyCode::Char('r')), None);
        press(&mut app, KeyCode::Esc);
        assert!(!app.help);
        assert_eq!(press(&mut app, KeyCode::Char('r')), Some(Action::Refresh));
    }

    /// The rate is locked while power saving is off, offers only its own
    /// rates, and every change sends the switch and the rate together.
    #[test]
    fn power_saving_sends_switch_and_rate_together() {
        let mut app = demo("ROG Harpe II Ace");
        let row = app
            .rows()
            .into_iter()
            .find(|r| r.control == Control::PowerSavingRate);
        assert!(row.unwrap().locked.is_some(), "off in the demo");

        focus(&mut app, Control::PowerSaving);
        let on = PowerSaving {
            on: true,
            rate: PollingRate::HZ_1000,
        };
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            Change::PowerSaving(on)
        );
        app.simulate(&Change::PowerSaving(on));

        focus(&mut app, Control::PowerSavingRate);
        app.handle_key(KeyCode::Right, KeyModifiers::SHIFT);
        assert_eq!(
            app.edit.map(|e| e.value),
            Some(Value::PollingRate(PollingRate::HZ_2000)),
            "tops out at 2000 Hz, unlike the polling rate"
        );
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            Change::PowerSaving(PowerSaving {
                on: true,
                rate: PollingRate::HZ_2000
            })
        );
    }

    /// The scale a row draws and the values ←/→ step through are the same
    /// list, for every model.
    #[test]
    fn arrows_walk_exactly_the_choices() {
        for m in MODELS {
            let app = demo(m.name);
            for control in app.controls() {
                let Some(choices) = app.choices(control) else {
                    continue;
                };
                let first = choices[0];
                let (Some(f), Some(current)) = (app.features(), app.value(control)) else {
                    panic!("{} {control:?}", m.name);
                };
                assert!(choices.contains(&current), "{} {control:?}", m.name);
                let mut walked = vec![first];
                while walked.len() <= choices.len() {
                    let next = step(f, control, *walked.last().unwrap(), 1, false);
                    if Some(&next) == walked.last() {
                        break;
                    }
                    walked.push(next);
                }
                assert_eq!(walked, choices, "{} {control:?}", m.name);
            }
        }
    }

    /// A brightness past 100% (another program's) shows as unknown, ←/→
    /// pick a valid one, and a colour or effect change sends it back as
    /// read rather than 100%.
    #[test]
    fn unknown_brightness_shows_and_goes_back_as_read() {
        let mut app = demo("ROG Harpe II Ace");
        if let Some(l) = app.settings.lighting.as_mut() {
            l.brightness = 0xc8;
        }
        let unknown = Value::UnknownPercent(0xc8);
        assert_eq!(app.value(Control::Brightness), Some(unknown));
        assert_eq!(unknown.to_string(), "Unknown (0xc8)");
        assert!(matches!(
            app.change(Control::Brightness, Value::UnknownPercent(0xc9)),
            Err(Refusal::Invalid(_))
        ));

        focus(&mut app, Control::LightingColor);
        press(&mut app, KeyCode::Right);
        let change = applied(press(&mut app, KeyCode::Enter));
        // 51 28, zone 00, effect static, brightness c8 as read, then orange.
        assert_eq!(
            request(&app, &change),
            [0x03, 0x51, 0x28, 0x00, 0x00, 0x00, 0xc8, 0xff, 0x80, 0x00]
        );

        focus(&mut app, Control::Brightness);
        assert_eq!(app.can_step(Control::Brightness), (true, true));
        press(&mut app, KeyCode::Right);
        assert_eq!(app.edit.map(|e| e.value), Some(Value::Brightness(100)));
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Left);
        assert_eq!(app.edit.map(|e| e.value), Some(Value::Brightness(0)));
        let change = applied(press(&mut app, KeyCode::Enter));
        assert_eq!(request(&app, &change)[6], 0x00);
    }

    /// A power-saving rate rogctl can't name shows as unknown, goes back as
    /// read when power saving is toggled, and is never sent as a choice
    /// (`an_unknown_rate_is_not_exported` covers export).
    #[test]
    fn unknown_power_saving_rate_shows_and_goes_back_as_read() {
        let mut app = demo("ROG Harpe II Ace");
        let rate = protocol::PollingRate::from_raw(0x0f);
        app.settings.power_saving = Some(protocol::PowerSaving { on: false, rate });
        let unknown = Value::PollingRate(rate);
        assert_eq!(app.value(Control::PowerSavingRate), Some(unknown));
        assert_eq!(unknown.to_string(), "Unknown (0x0f)");

        focus(&mut app, Control::PowerSaving);
        let change = applied(press(&mut app, KeyCode::Enter));
        assert_eq!(request(&app, &change), [0x03, 0x51, 0x43, 0, 0, 0x01, 0x0f]);
        // Never sent as a choice: the mouse has it, or it's refused.
        assert!(app.change(Control::PowerSavingRate, unknown).is_err());
    }

    /// A poll brings in power-off and the warning as another program
    /// (GearLink) left them, so changing one here sends the other back as
    /// the mouse has it now, not as first read. A pending edit stays.
    #[test]
    fn polls_keep_power_off_and_the_warning_current() {
        let mut app = demo("ROG Harpe II Ace");
        let w = app.features().unwrap().low_battery_warning.unwrap();
        focus(&mut app, Control::PowerOff);
        press(&mut app, KeyCode::Right);
        let edit = app.edit;
        assert!(edit.is_some());
        let mut reading = app.reading.unwrap();
        reading.battery = 70;
        reading.low_battery_warning = Some(Warning::from_percent(w, 50));
        app.polled(reading, Some(0));
        assert_eq!(app.edit, edit, "the edit stays");
        assert_eq!(app.settings.active_stage, Some(0));
        assert_eq!(app.reading.map(|r| r.battery), Some(70));
        assert_eq!(
            app.value(Control::LowBatteryWarning),
            Some(Value::Percent(50))
        );
        let Change::Energy {
            low_battery_warning,
            ..
        } = applied(press(&mut app, KeyCode::Enter))
        else {
            panic!("not an energy change");
        };
        assert_eq!(low_battery_warning, Some(Warning::from_percent(w, 50)));

        // And the other way round.
        let mut reading = app.reading.unwrap();
        reading.power_off = Some(PowerOff::from_code(2));
        app.polled(reading, None);
        focus(&mut app, Control::LowBatteryWarning);
        press(&mut app, KeyCode::Left);
        let Change::Energy { power_off, .. } = applied(press(&mut app, KeyCode::Enter)) else {
            panic!("not an energy change");
        };
        assert_eq!(power_off, PowerOff::from_code(2));
    }

    /// A value rogctl can't decode still shows, and ←/→ replace it.
    #[test]
    fn unknown_lift_off_stays_visible_and_settable() {
        let mut app = demo("ROG Harpe II Ace");
        app.settings.lift_off = Some(LiftOff::Unknown(1));
        focus(&mut app, Control::LiftOff);
        assert_eq!(
            app.value(Control::LiftOff)
                .map(|v| v.to_string())
                .as_deref(),
            Some("Unknown (0x01)")
        );
        assert_eq!(press(&mut app, KeyCode::Enter), None, "nothing to send yet");
        press(&mut app, KeyCode::Right);
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            Change::LiftOff(LiftOff::High)
        );
    }

    /// A debounce code outside G-Helper's range shows as unknown rather than
    /// as the nearest one, and ←/→ pick a valid one.
    #[test]
    fn unknown_debounce_shows_and_steps_to_a_valid_one() {
        let mut app = demo("ROG Harpe II Ace");
        app.settings.debounce = Some(Debounce::from_code(1));
        focus(&mut app, Control::Debounce);
        let shown = app.value(Control::Debounce).map(|v| v.to_string());
        assert_eq!(shown.as_deref(), Some("Unknown (0x01)"));
        assert_eq!(press(&mut app, KeyCode::Enter), None, "nothing to send yet");
        press(&mut app, KeyCode::Right);
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            Change::Debounce(Debounce::MIN)
        );
        app.settings.debounce = Some(Debounce::from_code(9));
        press(&mut app, KeyCode::Left);
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            Change::Debounce(Debounce::MAX)
        );
    }

    /// Effect, colour and brightness are one command: changing one sends the
    /// other two as read.
    #[test]
    fn lighting_changes_send_all_three() {
        let mut app = demo("ROG Harpe II Ace");
        let lighting = |effect, brightness, color| {
            Change::Lighting(Lighting {
                effect,
                brightness,
                color,
            })
        };
        let red = [0xff, 0, 0];
        focus(&mut app, Control::LightingEffect);
        press(&mut app, KeyCode::Right);
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            lighting(Effect::Breathing, 50, red)
        );
        app.handle_key(KeyCode::Right, KeyModifiers::SHIFT);
        assert_eq!(
            app.edit.map(|e| e.value),
            Some(Value::Effect(Effect::Battery)),
            "Shift jumps to the last"
        );

        press(&mut app, KeyCode::Esc);
        focus(&mut app, Control::LightingColor);
        press(&mut app, KeyCode::Right);
        assert_eq!(
            app.edit.map(|e| e.value.to_string()).as_deref(),
            Some("Orange")
        );
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            lighting(Effect::Static, 50, [0xff, 0x80, 0])
        );

        focus(&mut app, Control::Brightness);
        press(&mut app, KeyCode::Right);
        assert_eq!(app.edit.map(|e| e.value), Some(Value::Brightness(60)));
        app.handle_key(KeyCode::Left, KeyModifiers::SHIFT);
        assert_eq!(
            app.edit.map(|e| e.value.to_string()).as_deref(),
            Some("Off")
        );
        let change = applied(press(&mut app, KeyCode::Enter));
        assert_eq!(change, lighting(Effect::Static, 0, red));
        app.simulate(&change);
        assert_eq!(app.value(Control::Brightness), Some(Value::Brightness(0)));

        // A brightness other software set off the 10% steps snaps to them.
        app.settings.lighting = Some(Lighting {
            effect: Effect::Static,
            brightness: 45,
            color: red,
        });
        press(&mut app, KeyCode::Left);
        assert_eq!(app.edit.map(|e| e.value), Some(Value::Brightness(40)));
    }

    /// The colour is locked while the effect picks its own; an effect rogctl
    /// can't send back locks both, until ←/→ on the effect pick a known one.
    #[test]
    fn lighting_locks_what_the_effect_ignores() {
        let mut app = demo("ROG Harpe II Ace");
        let locked = |app: &App, control| {
            app.rows()
                .into_iter()
                .find(|r| r.control == control)
                .and_then(|r| r.locked)
        };
        for effect in [Effect::ColorCycle, Effect::Battery] {
            app.simulate(&Change::Lighting(Lighting {
                effect,
                brightness: 50,
                color: [0, 0, 0xff],
            }));
            assert!(locked(&app, Control::LightingColor).is_some(), "{effect:?}");
            assert_eq!(locked(&app, Control::Brightness), None, "{effect:?}");
        }

        app.settings.lighting = Some(Lighting {
            effect: Effect::Unknown(0x07),
            brightness: 50,
            color: [0x12, 0x34, 0x56],
        });
        assert_eq!(
            app.value(Control::LightingColor)
                .map(|v| v.to_string())
                .as_deref(),
            Some("#123456")
        );
        assert!(locked(&app, Control::LightingColor).is_some());
        assert!(locked(&app, Control::Brightness).is_some());
        focus(&mut app, Control::LightingEffect);
        assert_eq!(
            app.value(Control::LightingEffect)
                .map(|v| v.to_string())
                .as_deref(),
            Some("Unknown (0x07)")
        );
        assert_eq!(press(&mut app, KeyCode::Enter), None, "nothing to send yet");
        press(&mut app, KeyCode::Left);
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            Change::Lighting(Lighting {
                effect: Effect::Static,
                brightness: 50,
                color: [0x12, 0x34, 0x56],
            }),
            "a custom colour goes back as it was"
        );
    }

    const CLICK: MouseEventKind = MouseEventKind::Down(MouseButton::Left);

    fn click(app: &mut App, target: Target) -> Option<Action> {
        app.handle_mouse(CLICK, Some(target))
    }

    #[test]
    fn first_click_selects_and_second_applies_like_enter() {
        let mut app = demo("ROG Harpe II Ace");
        let snapping = Target::Row(Control::AngleSnapping);
        assert_eq!(click(&mut app, snapping), None);
        assert_eq!(app.focused(), Some(Control::AngleSnapping));
        assert_eq!(
            applied(click(&mut app, snapping)),
            Change::AngleSnapping(true)
        );

        // A pending edit is dropped by selecting another row, applied by a
        // click on its own.
        focus(&mut app, Control::Stage(0));
        press(&mut app, KeyCode::Right);
        assert_eq!(click(&mut app, Target::Row(Control::Stage(1))), None);
        assert_eq!(app.edit, None);
        press(&mut app, KeyCode::Right);
        assert_eq!(
            applied(click(&mut app, Target::Row(Control::Stage(1)))),
            Change::StageDpi {
                stage: 1,
                dpi: 850,
                color: Some([0, 0xff, 0])
            }
        );
    }

    #[test]
    fn scale_clicks_and_the_wheel_only_edit() {
        let mut app = demo("ROG Harpe II Ace");
        let rate = |rate| Target::Choice(Control::PollingRate, Value::PollingRate(rate));
        let pending = |app: &App| app.edit.map(|e| e.value);
        assert_eq!(click(&mut app, rate(PollingRate::HZ_4000)), None);
        assert_eq!(app.focused(), Some(Control::PollingRate), "selected");
        assert_eq!(
            pending(&app),
            Some(Value::PollingRate(PollingRate::HZ_4000))
        );
        assert_eq!(click(&mut app, rate(PollingRate::HZ_1000)), None);
        assert_eq!(app.edit, None, "back to the mouse's value");
        assert_eq!(click(&mut app, rate(PollingRate::HZ_1000)), None);
        assert_eq!(click(&mut app, rate(PollingRate::HZ_250)), None);
        assert_eq!(
            applied(click(&mut app, rate(PollingRate::HZ_250))),
            Change::PollingRate(PollingRate::HZ_250),
            "the pending value again applies it"
        );

        let warning = Some(Target::Row(Control::LowBatteryWarning));
        for (kind, pct) in [
            (MouseEventKind::ScrollUp, 30),
            (MouseEventKind::ScrollUp, 40),
            (MouseEventKind::ScrollDown, 30),
        ] {
            assert_eq!(app.handle_mouse(kind, warning), None);
            assert_eq!(pending(&app), Some(Value::Percent(pct)));
        }
    }

    #[test]
    fn locked_rows_help_and_other_buttons_ignore_the_mouse() {
        let mut app = demo("ROG Harpe II Ace");
        let locked = Target::Row(Control::PowerSavingRate);
        assert_eq!(click(&mut app, locked), None);
        assert_eq!(app.focused(), Some(Control::Stage(0)));

        let stage = Some(Target::Row(Control::Stage(0)));
        for kind in [
            MouseEventKind::Down(MouseButton::Right),
            MouseEventKind::Up(MouseButton::Left),
            MouseEventKind::Drag(MouseButton::Left),
            MouseEventKind::Moved,
        ] {
            assert_eq!(app.handle_mouse(kind, stage), None);
        }
        assert_eq!(app.handle_mouse(CLICK, None), None);
        assert_eq!(app.edit, None);

        press(&mut app, KeyCode::Char('?'));
        assert_eq!(app.handle_mouse(MouseEventKind::ScrollUp, stage), None);
        assert!(app.help, "only a click closes help");
        assert_eq!(app.handle_mouse(CLICK, stage), None);
        assert!(!app.help);
        assert_eq!(app.edit, None, "the click did nothing else");
    }

    #[test]
    fn values_read_like_the_widgets() {
        assert_eq!(
            Value::PollingRate(PollingRate::HZ_1000).to_string(),
            "1000 Hz"
        );
        assert_eq!(Value::Debounce(Debounce::MIN).to_string(), "12 ms");
        assert_eq!(Value::Degrees(-5).to_string(), "-5°");
        assert_eq!(Value::Degrees(5).to_string(), "+5°");
        assert_eq!(Value::Percent(0).to_string(), "Off");
    }

    fn refused(planned: Result<Planned, Refusal>) -> Refusal {
        match planned {
            Err(refusal) => refusal,
            Ok(p) => panic!("expected a refusal, got {p:?}"),
        }
    }

    #[test]
    fn change_checks_values_as_the_mouse_takes_them() {
        let app = demo(DEMO_MODEL);
        let stage = Control::Stage(0);
        assert!(matches!(
            refused(app.change(stage, Value::Dpi(10))),
            Refusal::Invalid(m) if m == "DPI must be 100 to 42000"
        ));
        let planned = app.change(stage, Value::Dpi(1234)).unwrap();
        assert!(
            matches!(planned.change, Change::StageDpi { dpi: 1250, .. }),
            "snapped to the step: {planned:?}"
        );
        assert_eq!(planned.done, "DPI stage 1 set to 1250");
        assert!(matches!(
            refused(app.change(stage, Value::Dpi(400))),
            Refusal::Unchanged(m) if m == "DPI stage 1 is already 400"
        ));
        let slow = MODELS
            .iter()
            .find(|m| !m.features.polling_rates.contains(&PollingRate::HZ_8000))
            .unwrap();
        assert!(matches!(
            refused(demo(slow.name).change(Control::PollingRate, Value::PollingRate(PollingRate::HZ_8000))),
            Refusal::Invalid(m) if m.starts_with("Polling rate must be one of: ")
        ));
        assert!(matches!(
            refused(app.change(Control::Brightness, Value::Brightness(35))),
            Refusal::Invalid(_)
        ));
        assert!(matches!(
            refused(app.change(Control::LiftOff, Value::LiftOff(LiftOff::Unknown(9)))),
            Refusal::Invalid(_)
        ));
        assert!(matches!(
            refused(app.change(Control::Debounce, Value::Debounce(Debounce::MIN))),
            Refusal::Invalid(m) if m.contains("doesn't have")
        ));
    }

    #[test]
    fn change_refuses_what_cant_change_now() {
        let mut app = demo(DEMO_MODEL);
        let locked = refused(app.change(
            Control::PowerSavingRate,
            Value::PollingRate(PollingRate::HZ_125),
        ));
        assert_eq!(
            locked,
            Refusal::NotNow(
                "Power-saving rate can't be changed now: only while power saving is on".into()
            )
        );
        assert!(matches!(
            refused(app.change(Control::LightingEffect, Value::Effect(Effect::Rainbow))),
            Refusal::NotNow(m) if m == "rogctl doesn't set the Rainbow effect"
        ));
        app.simulate(&Change::PollingRate(PollingRate::HZ_8000));
        assert!(matches!(
            refused(app.change(Control::MotionSync, Value::Switch(false))),
            Refusal::NotNow(_)
        ));
        assert!(
            matches!(
                refused(app.change(Control::MotionSync, Value::Switch(true))),
                Refusal::Unchanged(_)
            ),
            "a locked setting already right isn't an error"
        );
    }

    /// As before `App::change()`: Enter on a stage picks it on a switchable
    /// mouse even when the reply named no active stage.
    #[test]
    fn enter_picks_a_stage_when_none_is_known_active() {
        let mut app = demo(DEMO_MODEL);
        app.settings.active_stage = None;
        focus(&mut app, Control::Stage(2));
        assert_eq!(
            applied(press(&mut app, KeyCode::Enter)),
            Change::ActiveStage(2)
        );
    }

    #[test]
    fn activate_checks_the_stage() {
        let app = demo(DEMO_MODEL);
        assert_eq!(app.activate(0).unwrap().change, Change::ActiveStage(0));
        assert!(matches!(refused(app.activate(1)), Refusal::Unchanged(_)));
        assert!(matches!(refused(app.activate(4)), Refusal::Invalid(_)));
        let fixed = MODELS
            .iter()
            .find(|m| m.features.dpi.stages > 1 && !m.features.dpi.switchable)
            .unwrap();
        let app = demo(fixed.name);
        assert!(matches!(refused(app.activate(0)), Refusal::NotNow(_)));
    }

    /// Every value ←/→ reaches on every row of every model is one
    /// `change()` takes, so sharing it with the CLI left the screen as it was.
    #[test]
    fn every_step_is_a_change_the_mouse_takes() {
        for model in MODELS {
            let mut apps = vec![demo(model.name)];
            // Every advanced power-saving state the `12 15` reply can hold:
            // the switch either way, with any rate code, offered or not.
            for (on, code) in (0..=7).flat_map(|code| [(0, code), (1, code)]) {
                let mut app = demo(model.name);
                let reply = [model.report_id, 0x12, 0x15, 0, 0, on, code];
                let f = app.features().unwrap();
                protocol::parse_settings(
                    protocol::Query::PowerSaving,
                    f,
                    &reply,
                    &mut app.settings,
                );
                apps.push(app);
            }
            // A warning byte past 100%, which reads as unknown.
            if model.features.low_battery_warning.is_some() && model.features.power_off.is_some() {
                let mut app = demo(model.name);
                read_energy(&mut app, 4, 0xff);
                apps.push(app);
            }
            // A brightness byte past 100%, which reads as unknown.
            if model.features.lighting.is_some() {
                let mut app = demo(model.name);
                if let Some(l) = app.settings.lighting.as_mut() {
                    l.brightness = 0xc8;
                }
                apps.push(app);
            }
            for app in apps {
                // `demo()` shows the wireless entry of a model that has two.
                let f = app.features().unwrap();
                let report_id = app.model.unwrap().report_id;
                for control in app.controls() {
                    let Some(current) = app.value(control) else {
                        continue;
                    };
                    // ←/→ on a switch flips it, as Enter does.
                    for (dir, big) in [(-1, false), (1, false), (-1, true), (1, true)] {
                        let next = step(f, control, current, dir, big);
                        let what = format!(
                            "{} {control:?} {next:?} {:?}",
                            model.name, app.settings.power_saving
                        );
                        match app.change(control, next) {
                            Ok(planned) => assert!(
                                protocol::change_request(report_id, f, &planned.change).is_some(),
                                "{what}: not sent"
                            ),
                            Err(Refusal::Unchanged(_)) => {}
                            Err(e) => panic!("{what}: {e:?}"),
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn angle_tuning_steps_to_a_multiple_of_its_step() {
        let f = MODELS
            .iter()
            .map(|m| &m.features)
            .find(|f| f.angle_tuning.is_some_and(|t| t.step == 5))
            .unwrap();
        let control = Control::AngleTuning;
        assert_eq!(
            step(f, control, Value::Degrees(3), 1, false),
            Value::Degrees(5)
        );
        assert_eq!(
            step(f, control, Value::Degrees(3), -1, false),
            Value::Degrees(0)
        );
        assert_eq!(
            step(f, control, Value::Degrees(0), -1, true),
            Value::Degrees(-20)
        );
    }

    /// In raw mode a terminal sends Ctrl+letter as the letter with Ctrl held:
    /// Ctrl+L to redraw, or Ctrl+H from a Backspace key set to send it.
    #[test]
    fn ctrl_with_a_letter_is_not_the_letters_key() {
        let mut app = demo("ROG Harpe II Ace");
        focus(&mut app, Control::PollingRate);
        for c in ['l', 'j', 'k', 'q', 'r', '4', ' ', '?'] {
            assert_eq!(
                app.handle_key(KeyCode::Char(c), KeyModifiers::CONTROL),
                None,
                "Ctrl+{c}"
            );
        }
        assert_eq!(app.edit, None);
        assert_eq!(app.focused(), Some(Control::PollingRate));
        assert!(!app.quit && !app.help);

        focus(&mut app, Control::Stage(0));
        for c in "1600".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        app.handle_key(KeyCode::Char('h'), KeyModifiers::CONTROL);
        assert_eq!(app.edit.map(|e| e.value), Some(Value::Dpi(160)));
        assert!(app.edit.is_some_and(|e| e.typed));
    }

    /// Esc and the next key, read together, arrive as Alt+key. The edit is
    /// cancelled, never applied, and the key does nothing.
    #[test]
    fn esc_with_a_key_right_behind_it_only_cancels() {
        let mut app = demo("ROG Harpe II Ace");
        for code in [
            KeyCode::Enter,
            KeyCode::Char(' '),
            KeyCode::Char('l'),
            KeyCode::Char('q'),
            KeyCode::Char('r'),
            KeyCode::Backspace,
            KeyCode::Tab,
        ] {
            press(&mut app, KeyCode::Right);
            assert!(app.edit.is_some());
            assert_eq!(app.handle_key(code, KeyModifiers::ALT), None, "{code:?}");
            assert_eq!(app.edit, None, "{code:?}");
            assert!(!app.quit, "{code:?}");
        }
        press(&mut app, KeyCode::Char('?'));
        app.handle_key(KeyCode::Enter, KeyModifiers::ALT);
        assert!(!app.help);
    }

    /// Another program can set a value between rogctl's choices: ← and →
    /// go to the nearest one on that side, not past it.
    #[test]
    fn arrows_from_between_two_choices_skip_none() {
        let mut app = demo("ROG Harpe II Ace");
        let f = &app.model.unwrap().features;
        let steps = |control, value| [-1, 1].map(|dir| step(f, control, value, dir, false));
        assert_eq!(
            steps(Control::Brightness, Value::Brightness(35)),
            [Value::Brightness(30), Value::Brightness(40)]
        );
        assert_eq!(
            steps(Control::Brightness, Value::Brightness(5)),
            [Value::Brightness(0), Value::Brightness(10)]
        );
        assert_eq!(
            steps(Control::LowBatteryWarning, Value::Percent(15)),
            [Value::Percent(10), Value::Percent(20)]
        );
        app = demo("ROG Keris II Ace");
        let f = &app.model.unwrap().features;
        let steps =
            |d| [-1, 1].map(|dir| step(f, Control::AngleTuning, Value::Degrees(d), dir, false));
        assert_eq!(steps(3), [Value::Degrees(0), Value::Degrees(5)]);
        assert_eq!(steps(-3), [Value::Degrees(-5), Value::Degrees(0)]);
    }
}
