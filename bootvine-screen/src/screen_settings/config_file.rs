use std::{str::FromStr, time::Duration};

use jiff::fmt::serde::unsigned_duration::friendly::compact::required as friendly_duration;
use serde::{Deserialize, Serialize};
use toml::de::Error as ParseError;

use crate::screen_settings::color_scheme::Colors;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct Config {
    pub colors: Colors,
    pub timing: Timing,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct Timing {
    #[serde(with = "friendly_duration")]
    pub keep_finished_units_for: Duration,
    #[serde(with = "friendly_duration")]
    pub hide_runs_shorter_than: Duration,
    #[serde(with = "friendly_duration")]
    pub keep_final_frame_for: Duration,
    #[serde(with = "friendly_duration")]
    pub wait_for_display_manager: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            keep_finished_units_for: Duration::from_secs(2),
            hide_runs_shorter_than: Duration::from_secs(1),
            keep_final_frame_for: Duration::from_secs(1),
            wait_for_display_manager: Duration::from_secs(10),
        }
    }
}

impl FromStr for Config {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, ParseError> {
        toml::from_str(text)
    }
}

#[cfg(test)]
mod tests {
    use ratatui_core::style::Color;

    use super::*;

    fn printed_defaults() -> String {
        toml::to_string_pretty(&Config::default()).expect("printable defaults")
    }

    fn parsed_config(text: &str) -> Config {
        text.parse().expect("valid config")
    }

    #[test]
    fn timing_reads_friendly_durations_and_keeps_unset_defaults() {
        let config = parsed_config(
            r#"[timing]
keep-finished-units-for = "500ms""#,
        );
        assert_eq!(
            config.timing.keep_finished_units_for,
            Duration::from_millis(500)
        );
        assert_eq!(
            config.timing.keep_final_frame_for,
            Timing::default().keep_final_frame_for
        );
    }

    #[test]
    fn nonsense_durations_are_rejected() {
        r#"[timing]
keep-final-frame-for = "soon""#
            .parse::<Config>()
            .expect_err("a duration that is not one");
    }

    #[test]
    fn unknown_keys_and_non_slots_are_rejected() {
        [
            r"[colors]
bogus = 3",
            r"[colors]
failed = 16",
            r#"[colors]
failed = "red""#,
            r##"[colors]
failed = "#ff0000""##,
            r"[colors.tree]
running-marker = 11",
            r#"[palette]
running = "base09""#,
            r#"[console-palette]
running = "yellow""#,
            r##"[theme]
base08 = "#ff0000""##,
        ]
        .iter()
        .for_each(|text| {
            text.parse::<Config>().expect_err(text);
        });
    }

    #[test]
    fn printed_defaults_read_back_unchanged() {
        let printed = printed_defaults();
        assert!(printed.contains("failed = 9"), "{printed}");
        assert!(printed.contains("muted = 8"), "{printed}");
        assert!(!printed.contains("[colors."), "{printed}");
        assert_eq!(parsed_config(&printed), Config::default());
    }

    #[test]
    fn role_keys_take_slot_numbers_and_keep_unset_defaults() {
        let config = parsed_config(
            r"[colors]
failed = 13
running = 0",
        );
        assert_eq!(config.colors.failed, Color::LightMagenta);
        assert_eq!(config.colors.running, Color::Black);
        assert_eq!(config.colors.target, Color::Cyan);
    }
}
