//! The presentation model: turns GPS fixes and settings into what the main screen shows.

use crate::alert::LimitMonitor;
use crate::filter::SpeedFilter;
use crate::fix::{GpsFix, GpsStatus};
use crate::maxspeed::SpeedLimit;
use crate::settings::{LimitSource, Settings};
use crate::trip::Trip;
use crate::units::{Quantity, SpeedUnit, accuracy_quantity, distance_quantity, speed_text};

/// Shown in place of a value that is not available.
pub const PLACEHOLDER: &str = "—";
/// Without an accepted fix for this long, the signal is considered lost.
pub const FIX_TIMEOUT_MS: u64 = 5_000;

/// Result of matching a position against street data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreetMatch {
    /// Name of the street.
    pub name: String,
    /// Speed limit of the street, when the data has one.
    pub limit: Option<SpeedLimit>,
}

/// Anything able to name the street at a position.
pub trait StreetSource {
    /// Returns the street the fix is on, if one is close enough.
    fn locate(&mut self, fix: &GpsFix) -> Option<StreetMatch>;
}

/// Side effects the platform must perform now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Effects {
    /// Play the alert sound.
    pub beep: bool,
    /// Give a haptic pulse.
    pub haptic: bool,
}

/// The speed limit as shown on the main screen.
#[derive(Debug, Clone, PartialEq)]
pub struct LimitReadout {
    /// The limit as a whole number of the first speed unit.
    pub text: String,
    /// Where the limit sits on the dial: 0 at zero, 1 at the dial maximum; `None` beyond it.
    pub needle: Option<f32>,
    /// The limit comes from the street data rather than from the manual value.
    pub from_street: bool,
}

/// Everything the main screen shows, already converted and formatted.
#[derive(Debug, Clone, PartialEq)]
pub struct Readout {
    /// State of the location source.
    pub status: GpsStatus,
    /// The first speed, or the placeholder without a usable fix.
    pub speed_text: String,
    /// Unit of `speed_text`.
    pub speed_unit: SpeedUnit,
    /// Needle position: 0 at zero, 1 at the dial maximum.
    pub needle: f32,
    /// The second speed and its unit; `None` when it is turned off.
    pub secondary: Option<(String, SpeedUnit)>,
    /// Maximum speed of the session; `None` when it is hidden.
    pub max_text: Option<String>,
    /// Travelled distance; `None` when it is not recorded.
    pub distance: Option<Quantity>,
    /// GPS accuracy; `None` without a fix.
    pub accuracy: Option<Quantity>,
    /// Current street; `None` when unknown.
    pub street: Option<String>,
    /// The speed limit; `None` when its display is turned off.
    pub limit: Option<LimitReadout>,
    /// The speed is over the limit and the visual alert is enabled.
    pub over_limit: bool,
}

/// Holds the state behind the main screen.
pub struct Dashboard {
    settings: Settings,
    filter: SpeedFilter,
    trip: Trip,
    monitor: LimitMonitor,
    status: GpsStatus,
    speed_mps: Option<f64>,
    accuracy_m: Option<f32>,
    street: Option<StreetMatch>,
    over_limit: bool,
    last_accepted_ms: Option<u64>,
    street_source: Option<Box<dyn StreetSource>>,
}

impl Dashboard {
    /// Creates the model; `initial_distance_m` is the distance recorded so far.
    pub fn new(settings: Settings, initial_distance_m: f64) -> Self {
        Self {
            filter: SpeedFilter::new(settings.enhance_accuracy),
            trip: Trip::new(initial_distance_m),
            monitor: LimitMonitor::new(),
            status: GpsStatus::default(),
            speed_mps: None,
            accuracy_m: None,
            street: None,
            over_limit: false,
            last_accepted_ms: None,
            street_source: None,
            settings,
        }
    }

    /// The settings in use.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Applies changed settings. Turning the distance counter off also clears it.
    pub fn set_settings(&mut self, settings: Settings) {
        self.filter.set_enhance(settings.enhance_accuracy);
        if settings.record_distance != self.settings.record_distance {
            self.trip.reset_distance();
        }
        if !settings.show_street_name {
            self.street = None;
        }
        self.settings = settings;
    }

    /// Attaches or removes the source of street names.
    pub fn set_street_source(&mut self, source: Option<Box<dyn StreetSource>>) {
        self.street_source = source;
        self.street = None;
    }

    /// Reports the permission or provider state seen by the platform.
    pub fn set_status(&mut self, status: GpsStatus) {
        if status != GpsStatus::Fix {
            self.lose_signal();
        }
        self.status = status;
    }

    /// Feeds one GPS fix and returns the alerts to perform.
    pub fn on_fix(&mut self, fix: &GpsFix) -> Effects {
        self.expire(fix.monotonic_ms);
        self.accuracy_m = fix.accuracy_m;
        let Some(speed_mps) = self.filter.update(fix) else {
            return Effects::default();
        };
        self.status = GpsStatus::Fix;
        self.speed_mps = Some(speed_mps);
        self.last_accepted_ms = Some(fix.monotonic_ms);
        self.trip.record_speed(speed_mps);
        if self.settings.record_distance {
            self.trip.record_position(fix, speed_mps);
        }
        if self.settings.show_street_name
            && let Some(source) = &mut self.street_source
        {
            self.street = source.locate(fix);
        }
        self.watch_limit(fix.monotonic_ms)
    }

    /// Call about once per second: notices a lost signal and repeats a lasting alert.
    pub fn on_tick(&mut self, now_ms: u64) -> Effects {
        self.expire(now_ms);
        self.watch_limit(now_ms)
    }

    /// Sets the travelled distance back to zero.
    pub fn reset_distance(&mut self) {
        self.trip.reset_distance();
    }

    /// Sets the maximum speed back to zero.
    pub fn reset_max(&mut self) {
        self.trip.reset_max();
    }

    /// Travelled distance in metres.
    pub fn distance_m(&self) -> f64 {
        self.trip.distance_m()
    }

    /// What the main screen shows now.
    pub fn readout(&self) -> Readout {
        let settings = &self.settings;
        let unit = settings.primary_speed;
        let text = |unit| {
            self.speed_mps
                .map_or_else(|| PLACEHOLDER.to_owned(), |speed| speed_text(speed, unit))
        };
        let on_dial = |value: f64| value / f64::from(settings.dial_max);
        Readout {
            status: self.status,
            speed_text: text(unit),
            speed_unit: unit,
            needle: self.speed_mps.map_or(0.0, |speed| {
                on_dial(unit.from_mps(speed)).clamp(0.0, 1.0) as f32
            }),
            secondary: settings.secondary_speed.map(|unit| (text(unit), unit)),
            max_text: settings
                .show_max_speed
                .then(|| speed_text(self.trip.max_speed_mps(), unit)),
            distance: settings
                .record_distance
                .then(|| distance_quantity(self.trip.distance_m(), settings.distance_unit)),
            accuracy: self
                .accuracy_m
                .map(|accuracy| accuracy_quantity(f64::from(accuracy), settings.accuracy_unit)),
            street: self.street.as_ref().map(|street| street.name.clone()),
            limit: self.limit().map(|(value, from_street)| LimitReadout {
                text: value.to_string(),
                needle: Some(on_dial(f64::from(value)) as f32).filter(|position| *position <= 1.0),
                from_street,
            }),
            over_limit: self.over_limit && settings.alert_visual,
        }
    }

    /// The limit in force as a whole number of the first speed unit, and whether it comes from
    /// the street data. The manual value is the fallback when the street has no known limit.
    fn limit(&self) -> Option<(u16, bool)> {
        let settings = &self.settings;
        if !settings.show_speed_limit {
            return None;
        }
        let from_street = self
            .street
            .as_ref()
            .and_then(|street| street.limit)
            .filter(|_| settings.limit_source == LimitSource::Street);
        Some(match from_street {
            Some(limit) => (limit.in_unit(settings.primary_speed), true),
            None => (settings.speed_limit, false),
        })
    }

    /// Compares the speed with the limit and says which alerts are due.
    fn watch_limit(&mut self, now_ms: u64) -> Effects {
        let unit = self.settings.primary_speed;
        let limit_mps = self.limit().map(|(value, _)| unit.to_mps(f64::from(value)));
        let update = self.monitor.update(self.speed_mps, limit_mps, now_ms);
        self.over_limit = update.over_limit;
        Effects {
            beep: update.alert && self.settings.alert_sound,
            haptic: update.alert && self.settings.alert_vibration,
        }
    }

    /// Declares the signal lost when the last accepted fix is too old.
    fn expire(&mut self, now_ms: u64) {
        if self
            .last_accepted_ms
            .is_some_and(|last| now_ms.saturating_sub(last) > FIX_TIMEOUT_MS)
        {
            self.lose_signal();
        }
    }

    fn lose_signal(&mut self) {
        if self.status == GpsStatus::Fix {
            self.status = GpsStatus::Searching;
        }
        self.speed_mps = None;
        self.accuracy_m = None;
        self.street = None;
        self.over_limit = false;
        self.last_accepted_ms = None;
        self.filter.reset();
        self.trip.break_track();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{Simulation, demo_street_source};
    use crate::units::UnitSymbol;

    /// Feeds the demo drive second by second and collects the alerts raised.
    fn drive(dashboard: &mut Dashboard, seconds: std::ops::RangeInclusive<u64>) -> Vec<Effects> {
        let simulation = Simulation::demo();
        seconds
            .map(|second| dashboard.on_fix(&simulation.fix_at(second * 1000)))
            .collect()
    }

    fn with_demo_streets(settings: Settings) -> Dashboard {
        let mut dashboard = Dashboard::new(settings, 0.0);
        dashboard.set_street_source(Some(Box::new(demo_street_source())));
        dashboard
    }

    #[test]
    fn nothing_is_shown_before_the_first_fix() {
        let readout = Dashboard::new(Settings::default(), 0.0).readout();
        assert_eq!(readout.status, GpsStatus::Searching);
        assert_eq!(readout.speed_text, PLACEHOLDER);
        assert_eq!(readout.needle, 0.0);
        assert_eq!(
            readout.secondary,
            Some((PLACEHOLDER.to_owned(), SpeedUnit::Ms))
        );
        assert_eq!(
            (readout.accuracy, readout.street, readout.distance),
            (None, None, None)
        );
        assert_eq!(readout.max_text.as_deref(), Some("0"));
        assert_eq!((readout.limit, readout.over_limit), (None, false));
    }

    #[test]
    fn a_drive_fills_the_readout() {
        let settings = Settings {
            record_distance: true,
            ..Settings::default()
        };
        let mut dashboard = with_demo_streets(settings);
        drive(&mut dashboard, 0..=150);
        let readout = dashboard.readout();
        assert_eq!(readout.status, GpsStatus::Fix);
        assert_eq!(readout.speed_text, "136");
        assert!((readout.needle - 136.0 / 220.0).abs() < 0.001);
        assert_eq!(readout.secondary, Some(("37.8".to_owned(), SpeedUnit::Ms)));
        assert_eq!(readout.max_text.as_deref(), Some("136"));
        assert_eq!(readout.street.as_deref(), Some("Ring Road"));
        let distance = readout.distance.unwrap();
        assert_eq!(
            (distance.text.as_str(), distance.unit),
            ("3.2", UnitSymbol::Kilometers)
        );
        assert_eq!(readout.accuracy.unwrap().unit, UnitSymbol::Meters);
    }

    #[test]
    fn settings_hide_what_they_should() {
        let settings = Settings {
            show_max_speed: false,
            show_street_name: false,
            secondary_speed: None,
            primary_speed: SpeedUnit::Mph,
            ..Settings::default()
        };
        let mut dashboard = with_demo_streets(settings);
        drive(&mut dashboard, 0..=150);
        let readout = dashboard.readout();
        assert_eq!(readout.speed_text, "85");
        assert_eq!(
            (
                readout.max_text,
                readout.secondary,
                readout.street,
                readout.distance
            ),
            (None, None, None, None)
        );
    }

    #[test]
    fn a_silent_receiver_means_searching_again() {
        let mut dashboard = Dashboard::new(Settings::default(), 0.0);
        drive(&mut dashboard, 0..=20);
        dashboard.on_tick(24_000);
        assert_eq!(dashboard.readout().status, GpsStatus::Fix);
        dashboard.on_tick(26_000);
        let readout = dashboard.readout();
        assert_eq!(readout.status, GpsStatus::Searching);
        assert_eq!(
            (readout.speed_text.as_str(), readout.accuracy),
            (PLACEHOLDER, None)
        );
    }

    #[test]
    fn the_platform_status_overrides_the_fix() {
        let mut dashboard = Dashboard::new(Settings::default(), 0.0);
        drive(&mut dashboard, 0..=20);
        dashboard.set_status(GpsStatus::ProviderDisabled);
        let readout = dashboard.readout();
        assert_eq!(readout.status, GpsStatus::ProviderDisabled);
        assert_eq!(readout.speed_text, PLACEHOLDER);
    }

    #[test]
    fn changed_settings_apply_at_once() {
        let recording = Settings {
            record_distance: true,
            ..Settings::default()
        };
        let mut dashboard = Dashboard::new(recording.clone(), 0.0);
        drive(&mut dashboard, 0..=30);
        assert!(dashboard.distance_m() > 0.0);
        dashboard.set_settings(Settings {
            primary_speed: SpeedUnit::Mph,
            ..recording
        });
        assert_eq!(dashboard.readout().speed_unit, SpeedUnit::Mph);
        assert!(dashboard.distance_m() > 0.0);
        dashboard.set_settings(Settings::default());
        assert_eq!(dashboard.distance_m(), 0.0);
        assert_eq!(dashboard.readout().distance, None);
    }

    #[test]
    fn counters_can_be_reset() {
        let settings = Settings {
            record_distance: true,
            ..Settings::default()
        };
        let mut dashboard = Dashboard::new(settings, 1200.0);
        drive(&mut dashboard, 0..=30);
        assert!(dashboard.distance_m() > 1200.0);
        dashboard.reset_distance();
        dashboard.reset_max();
        let readout = dashboard.readout();
        assert_eq!(readout.distance.unwrap().text, "0");
        assert_eq!(readout.max_text.as_deref(), Some("0"));
    }

    #[test]
    fn the_manual_limit_raises_the_enabled_alerts() {
        let settings = Settings {
            show_speed_limit: true,
            alert_sound: true,
            ..Settings::default()
        };
        let mut dashboard = Dashboard::new(settings, 0.0);
        // The drive stays at or below 88 km/h until 118 s: nothing to report.
        let quiet = drive(&mut dashboard, 0..=118);
        assert!(quiet.iter().all(|effects| *effects == Effects::default()));
        assert!(!dashboard.readout().over_limit);
        // It then climbs to 136 km/h, passing the limit near 131 s: one beep on entry, then
        // one every 10 s while it stays above.
        let alerts = drive(&mut dashboard, 119..=160);
        assert_eq!(alerts.iter().filter(|effects| effects.beep).count(), 3);
        assert!(alerts.iter().all(|effects| !effects.haptic));
        let readout = dashboard.readout();
        assert!(readout.over_limit);
        let limit = readout.limit.unwrap();
        assert_eq!((limit.text.as_str(), limit.from_street), ("130", false));
        assert!((limit.needle.unwrap() - 130.0 / 220.0).abs() < 0.001);
    }

    #[test]
    fn alerts_follow_their_own_switches() {
        let settings = Settings {
            show_speed_limit: true,
            alert_visual: false,
            alert_vibration: true,
            ..Settings::default()
        };
        let mut dashboard = Dashboard::new(settings, 0.0);
        let alerts = drive(&mut dashboard, 0..=150);
        assert!(alerts.iter().any(|effects| effects.haptic));
        assert!(alerts.iter().all(|effects| !effects.beep));
        assert!(!dashboard.readout().over_limit);
    }

    #[test]
    fn the_street_limit_is_used_when_asked_and_known() {
        let settings = Settings {
            show_speed_limit: true,
            limit_source: LimitSource::Street,
            primary_speed: SpeedUnit::Mph,
            dial_max: 140,
            speed_limit: 80,
            ..Settings::default()
        };
        let mut dashboard = with_demo_streets(settings.clone());
        // 100 s into the drive: 88 km/h on a street limited to 90 km/h, shown as 56 mph.
        drive(&mut dashboard, 0..=100);
        let limit = dashboard.readout().limit.unwrap();
        assert_eq!((limit.text.as_str(), limit.from_street), ("56", true));
        assert!(!dashboard.readout().over_limit);
        // Without street data the manual value takes over.
        let mut dashboard = Dashboard::new(settings, 0.0);
        drive(&mut dashboard, 0..=100);
        let limit = dashboard.readout().limit.unwrap();
        assert_eq!((limit.text.as_str(), limit.from_street), ("80", false));
    }

    #[test]
    fn a_limit_beyond_the_dial_has_no_mark() {
        let settings = Settings {
            show_speed_limit: true,
            speed_limit: 300,
            ..Settings::default()
        };
        let limit = Dashboard::new(settings, 0.0).readout().limit.unwrap();
        assert_eq!((limit.text.as_str(), limit.needle), ("300", None));
    }
}
