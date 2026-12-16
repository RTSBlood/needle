//! User settings and their persistence.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::locale::LANGUAGES;
use crate::units::{AccuracyUnit, DistanceUnit, SpeedUnit};

/// Lowest and highest manual speed limit, in the primary unit.
pub const SPEED_LIMIT_RANGE: std::ops::RangeInclusive<u16> = 5..=400;

/// Colour theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum Theme {
    Light,
    #[default]
    Dark,
    /// Follow the device.
    System,
}

impl Theme {
    /// Every theme, in menu order.
    pub const ALL: [Theme; 3] = [Theme::Light, Theme::Dark, Theme::System];
}

/// Accent colour family: it tints the background and colours the highlights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum Accent {
    #[default]
    Anthracite,
    Midnight,
    Forest,
    Plum,
    Mocha,
    Slate,
}

impl Accent {
    /// Every accent, in menu order.
    pub const ALL: [Accent; 6] = [
        Accent::Anthracite,
        Accent::Midnight,
        Accent::Forest,
        Accent::Plum,
        Accent::Mocha,
        Accent::Slate,
    ];
}

/// Where the speed limit comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitSource {
    /// The value typed by the user.
    #[default]
    Manual,
    /// The limit of the current street when known, otherwise the manual value.
    Street,
}

impl LimitSource {
    /// Every source, in menu order.
    pub const ALL: [LimitSource; 2] = [LimitSource::Manual, LimitSource::Street];
}

/// Everything the user can configure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Show the current street name on the main screen.
    pub show_street_name: bool,
    /// Show the maximum speed bubble.
    pub show_max_speed: bool,
    /// Smooth GPS readings and ignore imprecise fixes.
    pub enhance_accuracy: bool,
    /// Count the travelled distance (it is the only measurement ever written to disk).
    pub record_distance: bool,
    /// Unit of the first speed and of the dial.
    pub primary_speed: SpeedUnit,
    /// Unit of the second speed; `None` hides it.
    pub secondary_speed: Option<SpeedUnit>,
    /// Unit system of the travelled distance.
    pub distance_unit: DistanceUnit,
    /// Unit of the GPS accuracy.
    pub accuracy_unit: AccuracyUnit,
    /// Colour theme.
    pub theme: Theme,
    /// Pure black background in the dark theme.
    pub oled_black: bool,
    /// Accent colour family.
    pub accent: Accent,
    /// Highest value on the dial, in the primary unit.
    pub dial_max: u16,
    /// Draw intermediate graduations when there is enough room.
    pub minor_ticks: bool,
    /// Keep the screen on while the app is visible.
    pub keep_screen_on: bool,
    /// Show only the speed, mirrored, to be read in its reflection on the windscreen.
    pub hud_mode: bool,
    /// Show the speed limit and watch for it.
    pub show_speed_limit: bool,
    /// Manual speed limit, in the primary unit.
    pub speed_limit: u16,
    /// Turn the speed red when over the limit.
    pub alert_visual: bool,
    /// Beep when over the limit.
    pub alert_sound: bool,
    /// Vibrate when over the limit.
    pub alert_vibration: bool,
    /// Where the speed limit comes from.
    pub limit_source: LimitSource,
    /// Use offline street data (off by default: nothing is downloaded unless asked).
    pub offline_streets: bool,
    /// Use the optional speed-limit data.
    pub offline_limits: bool,
    /// Forced language tag; `None` follows the device.
    pub language: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            show_street_name: true,
            show_max_speed: true,
            enhance_accuracy: true,
            record_distance: false,
            primary_speed: SpeedUnit::Kmh,
            secondary_speed: Some(SpeedUnit::Ms),
            distance_unit: DistanceUnit::Metric,
            accuracy_unit: AccuracyUnit::Meters,
            theme: Theme::Dark,
            oled_black: false,
            accent: Accent::Anthracite,
            dial_max: default_dial_max(SpeedUnit::Kmh),
            minor_ticks: true,
            keep_screen_on: true,
            hud_mode: false,
            show_speed_limit: false,
            speed_limit: 130,
            alert_visual: true,
            alert_sound: false,
            alert_vibration: false,
            limit_source: LimitSource::Manual,
            offline_streets: false,
            offline_limits: false,
            language: None,
        }
    }
}

impl Settings {
    /// Reads settings from JSON. Unknown fields are ignored, missing ones take their default,
    /// out-of-range values are corrected; unreadable input yields the defaults.
    pub fn from_json(text: &str) -> Self {
        let mut settings: Self = serde_json::from_str(text).unwrap_or_default();
        settings.sanitize();
        settings
    }

    /// Writes the settings as JSON.
    pub fn to_json(&self) -> String {
        // Serialising plain data into a string cannot fail.
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Loads the settings file; a missing or unreadable file yields the defaults.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path).map_or_else(|_| Self::default(), |text| Self::from_json(&text))
    }

    /// Saves the settings file, replacing it atomically.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        write_atomically(path, self.to_json().as_bytes())
    }

    /// Brings every field back into its valid range.
    pub fn sanitize(&mut self) {
        self.speed_limit = self
            .speed_limit
            .clamp(*SPEED_LIMIT_RANGE.start(), *SPEED_LIMIT_RANGE.end());
        if !dial_presets(self.primary_speed).contains(&self.dial_max) {
            self.dial_max = default_dial_max(self.primary_speed);
        }
        let supported = |tag: &String| LANGUAGES.iter().any(|language| language.tag == tag);
        if !self.language.as_ref().is_some_and(supported) {
            self.language = None;
        }
    }

    /// Changes the primary unit, converting the manual speed limit (rounded to the nearest 5)
    /// and moving the dial maximum to the nearest preset of the new unit.
    pub fn set_primary_speed(&mut self, unit: SpeedUnit) {
        let previous = self.primary_speed;
        if unit == previous {
            return;
        }
        let convert = |value: u16| unit.from_mps(previous.to_mps(f64::from(value)));
        // A float-to-integer cast saturates, so odd values cannot wrap around.
        let limit = ((convert(self.speed_limit) / 5.0).round() * 5.0) as u16;
        let dial_target = convert(self.dial_max);
        let distance = |preset: &&u16| (f64::from(**preset) - dial_target).abs();
        self.dial_max = dial_presets(unit)
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .copied()
            .unwrap_or(default_dial_max(unit));
        self.speed_limit = limit;
        self.primary_speed = unit;
        self.sanitize();
    }
}

/// Dial maxima offered for a unit.
pub fn dial_presets(unit: SpeedUnit) -> &'static [u16] {
    match unit {
        SpeedUnit::Kmh => &[120, 180, 220, 260, 300],
        SpeedUnit::Mph => &[80, 120, 140, 160, 200],
        SpeedUnit::Ms => &[30, 50, 60, 80, 100],
        SpeedUnit::Knots => &[60, 100, 120, 140, 160],
    }
}

/// Dial maximum used for a unit until the user picks another one.
pub fn default_dial_max(unit: SpeedUnit) -> u16 {
    match unit {
        SpeedUnit::Kmh => 220,
        SpeedUnit::Mph => 140,
        SpeedUnit::Ms => 60,
        SpeedUnit::Knots => 120,
    }
}

/// Step between two numbered graduations: the smallest of 5, 10, 20 and 50 that gives at most
/// 16 intervals on the dial.
pub fn dial_major_step(dial_max: u16) -> u16 {
    [5, 10, 20]
        .into_iter()
        .find(|step| dial_max.div_ceil(*step) <= 16)
        .unwrap_or(50)
}

/// The cumulative distance as stored on disk.
#[derive(Serialize, Deserialize)]
struct SavedTrip {
    distance_m: f64,
}

/// Loads the recorded distance in metres; a missing or unreadable file means zero.
pub fn load_distance(path: &Path) -> f64 {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<SavedTrip>(&text).ok())
        .map(|saved| saved.distance_m)
        .filter(|distance| distance.is_finite() && *distance > 0.0)
        .unwrap_or(0.0)
}

/// Saves the recorded distance, replacing the file atomically.
pub fn save_distance(path: &Path, meters: f64) -> io::Result<()> {
    let saved = SavedTrip { distance_m: meters };
    write_atomically(
        path,
        serde_json::to_string(&saved).unwrap_or_default().as_bytes(),
    )
}

/// Writes a sibling temporary file, then renames it over the target.
pub(crate) fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, bytes)?;
    fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch directory for one test, removed when dropped.
    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let directory =
                std::env::temp_dir().join(format!("needle-test-{}-{name}", std::process::id()));
            fs::create_dir_all(&directory).unwrap();
            Self(directory)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn every_default_maximum_is_a_preset() {
        for unit in SpeedUnit::ALL {
            assert!(dial_presets(unit).contains(&default_dial_max(unit)));
        }
        assert_eq!(Settings::default().dial_max, 220);
    }

    #[test]
    fn major_step_keeps_the_dial_readable() {
        assert_eq!(dial_major_step(220), 20);
        assert_eq!(dial_major_step(300), 20);
        assert_eq!(dial_major_step(120), 10);
        assert_eq!(dial_major_step(160), 10);
        assert_eq!(dial_major_step(180), 20);
        assert_eq!(dial_major_step(60), 5);
        assert_eq!(dial_major_step(1000), 50);
    }

    #[test]
    fn privacy_sensitive_options_are_off_by_default() {
        let settings = Settings::default();
        assert!(!settings.record_distance);
        assert!(!settings.offline_streets);
        assert!(!settings.offline_limits);
        assert_eq!(settings.language, None);
    }

    #[test]
    fn json_round_trip_preserves_everything() {
        let settings = Settings {
            primary_speed: SpeedUnit::Mph,
            secondary_speed: None,
            dial_max: 160,
            theme: Theme::System,
            accent: Accent::Forest,
            language: Some("zh-Hans".to_owned()),
            speed_limit: 70,
            limit_source: LimitSource::Street,
            hud_mode: true,
            ..Settings::default()
        };
        assert_eq!(Settings::from_json(&settings.to_json()), settings);
    }

    #[test]
    fn partial_json_keeps_defaults_and_ignores_unknown_fields() {
        let settings =
            Settings::from_json(r#"{"record_distance": true, "theme": "light", "future": 1}"#);
        assert!(settings.record_distance);
        assert_eq!(settings.theme, Theme::Light);
        assert_eq!(settings.speed_limit, 130);
        assert!(!settings.hud_mode);
    }

    #[test]
    fn unreadable_json_yields_the_defaults() {
        assert_eq!(Settings::from_json("not json"), Settings::default());
        assert_eq!(
            Settings::from_json(r#"{"primary_speed": "warp"}"#),
            Settings::default()
        );
    }

    #[test]
    fn out_of_range_values_are_corrected() {
        let settings = Settings::from_json(
            r#"{"speed_limit": 9000, "dial_max": 7, "language": "tlh", "primary_speed": "mph"}"#,
        );
        assert_eq!(settings.speed_limit, 400);
        assert_eq!(settings.dial_max, 140);
        assert_eq!(settings.language, None);
    }

    #[test]
    fn changing_the_unit_converts_limit_and_dial() {
        let mut settings = Settings::default();
        settings.set_primary_speed(SpeedUnit::Mph);
        assert_eq!((settings.speed_limit, settings.dial_max), (80, 140));
        settings.set_primary_speed(SpeedUnit::Kmh);
        assert_eq!((settings.speed_limit, settings.dial_max), (130, 220));
        settings.set_primary_speed(SpeedUnit::Ms);
        assert_eq!((settings.speed_limit, settings.dial_max), (35, 60));
    }

    #[test]
    fn settings_file_round_trip() {
        let scratch = Scratch::new("settings");
        let path = scratch.0.join("settings.json");
        assert_eq!(Settings::load(&path), Settings::default());
        let settings = Settings {
            keep_screen_on: false,
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        assert!(!path.with_extension("tmp").exists());
    }

    #[test]
    fn distance_file_round_trip() {
        let scratch = Scratch::new("distance");
        let path = scratch.0.join("trip.json");
        assert_eq!(load_distance(&path), 0.0);
        save_distance(&path, 12_345.5).unwrap();
        assert_eq!(load_distance(&path), 12_345.5);
        fs::write(&path, "{\"distance_m\": -4}").unwrap();
        assert_eq!(load_distance(&path), 0.0);
    }
}
