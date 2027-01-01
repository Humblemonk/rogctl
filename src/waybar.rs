//! Waybar's custom-module JSON (`"return-type": "json"`): Waybar reads fixed
//! field names, so it can't take `Status` as is.

use serde::Serialize;

use super::{State, Status};

#[derive(Debug, PartialEq, Serialize)]
pub struct Line {
    /// The level, e.g. "80%". Empty while nothing is plugged in, which
    /// makes Waybar hide the module.
    pub text: String,
    /// Picks the icon when `format-icons` is keyed by name.
    pub alt: &'static str,
    pub tooltip: String,
    /// CSS classes on the module: the state, plus `charging` and `low`.
    pub class: Vec<&'static str>,
    /// Picks the icon when `format-icons` is a list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percentage: Option<u8>,
}

/// `nothing_found` is the tooltip while nothing is plugged in.
pub fn line(s: &Status, nothing_found: &str) -> Line {
    let state = state_name(s.state);
    let mut class = vec![state];
    if s.charging {
        class.push("charging");
    }
    if s.low {
        class.push("low");
    }

    let text = match (s.state, s.battery) {
        (State::Disconnected, _) => String::new(),
        (_, Some(pct)) => format!("{pct}%"),
        (_, None) => "?".to_owned(),
    };

    let alt = if s.state == State::Connected && s.charging {
        "charging"
    } else {
        state
    };

    Line {
        text,
        alt,
        tooltip: tooltip(s, nothing_found),
        class,
        percentage: s.battery,
    }
}

fn state_name(state: State) -> &'static str {
    match state {
        State::Connected => "connected",
        State::Asleep => "asleep",
        State::Disconnected => "disconnected",
        State::Error => "error",
    }
}

/// The widgets' wording: "Battery: 79% (discharging)", with "(offline)"
/// while the device sleeps.
fn tooltip(s: &Status, nothing_found: &str) -> String {
    let device = escape(s.device.unwrap_or("Device"));
    let detail = match s.state {
        State::Disconnected => return nothing_found.to_owned(),
        State::Error => format!("Error: {}", escape(s.error.as_deref().unwrap_or("unknown"))),
        State::Asleep => match s.battery {
            Some(pct) => format!("Battery: {pct}% (offline)"),
            None => "Battery: offline".to_owned(),
        },
        State::Connected => format!(
            "Battery: {}% ({})",
            s.battery.unwrap_or(0),
            super::charge_word(s.charging, s.battery)
        ),
    };
    format!("{device}\n{detail}")
}

/// Waybar renders tooltips as Pango markup.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: State, battery: Option<u8>, charging: bool) -> Status {
        let mut s = Status {
            device: Some("ROG Harpe II Ace"),
            battery,
            charging,
            ..Status::empty(state)
        };
        s.low = crate::is_low(&s, 20);
        s
    }

    fn line_of(s: &Status) -> Line {
        line(s, "No supported mouse found")
    }

    #[test]
    fn shows_the_level_and_state() {
        use State::{Asleep, Connected};
        // text, alt, classes: tooltip, below the device's name
        for (state, battery, charging, expected) in [
            (
                Connected,
                Some(80),
                false,
                "80%, connected, connected: 80% (discharging)",
            ),
            (
                Connected,
                Some(20),
                false,
                "20%, connected, connected low: 20% (discharging)",
            ),
            (
                Connected,
                Some(20),
                true,
                "20%, charging, connected charging: 20% (charging)",
            ),
            (
                Asleep,
                Some(55),
                false,
                "55%, asleep, asleep: 55% (offline)",
            ),
            (Asleep, None, false, "?, asleep, asleep: offline"),
        ] {
            let l = line_of(&status(state, battery, charging));
            let level = l.tooltip.strip_prefix("ROG Harpe II Ace\nBattery: ");
            let class = l.class.join(" ");
            let shown = format!("{}, {}, {class}: {}", l.text, l.alt, level.unwrap());
            assert_eq!(shown, expected);
            assert_eq!(l.percentage, battery);
        }
    }

    /// Waybar hides a module whose `text` is empty; `percentage` is left out
    /// rather than null.
    #[test]
    fn disconnected_hides_the_module() {
        let l = line(
            &Status::empty(State::Disconnected),
            "No supported keyboard found",
        );
        let json = serde_json::to_value(l).unwrap();
        assert_eq!(json["text"], "");
        assert_eq!(json["tooltip"], "No supported keyboard found");
        assert_eq!(json["class"], serde_json::json!(["disconnected"]));
        assert!(json.get("percentage").is_none());
    }

    #[test]
    fn error_is_escaped() {
        let s = Status {
            error: Some("<bad> & worse".to_owned()),
            ..status(State::Error, None, false)
        };
        let l = line_of(&s);
        assert_eq!(l.text, "?");
        assert_eq!(
            l.tooltip,
            "ROG Harpe II Ace\nError: &lt;bad&gt; &amp; worse"
        );
    }
}
