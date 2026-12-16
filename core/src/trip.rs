//! Trip counters: travelled distance and maximum speed.

use crate::fix::GpsFix;
use crate::geo::haversine_m;

/// Distance is added in steps of at least this length, so GPS jitter does not accumulate.
const MIN_STEP_M: f64 = 5.0;
/// After a silence longer than this the track restarts: nothing is tracked in the background.
const MAX_GAP_MS: u64 = 10_000;
/// Fixes less accurate than this do not count for distance.
const MAX_ACCURACY_M: f32 = 50.0;

#[derive(Debug, Clone, Copy)]
struct Anchor {
    time_ms: u64,
    latitude: f64,
    longitude: f64,
}

/// Accumulates the travelled distance and remembers the maximum speed of the session.
#[derive(Debug, Clone, Default)]
pub struct Trip {
    distance_m: f64,
    max_speed_mps: f64,
    anchor: Option<Anchor>,
    last_fix_ms: Option<u64>,
}

impl Trip {
    /// Creates a trip that continues from a previously recorded distance.
    pub fn new(initial_distance_m: f64) -> Self {
        Self {
            distance_m: initial_distance_m.max(0.0),
            ..Self::default()
        }
    }

    /// Travelled distance in metres.
    pub fn distance_m(&self) -> f64 {
        self.distance_m
    }

    /// Maximum speed of the session in metres per second.
    pub fn max_speed_mps(&self) -> f64 {
        self.max_speed_mps
    }

    /// Sets the distance back to zero.
    pub fn reset_distance(&mut self) {
        self.distance_m = 0.0;
        self.break_track();
    }

    /// Sets the maximum speed back to zero.
    pub fn reset_max(&mut self) {
        self.max_speed_mps = 0.0;
    }

    /// Updates the maximum with a displayed speed.
    pub fn record_speed(&mut self, speed_mps: f64) {
        self.max_speed_mps = self.max_speed_mps.max(speed_mps);
    }

    /// Accumulates distance (haversine) from an accepted fix whose displayed speed is `speed_mps`.
    pub fn record_position(&mut self, fix: &GpsFix, speed_mps: f64) {
        if fix
            .accuracy_m
            .is_some_and(|accuracy| accuracy > MAX_ACCURACY_M)
        {
            return;
        }
        let here = Anchor {
            time_ms: fix.monotonic_ms,
            latitude: fix.latitude,
            longitude: fix.longitude,
        };
        let continuous = self
            .last_fix_ms
            .replace(fix.monotonic_ms)
            .is_some_and(|last| fix.monotonic_ms.saturating_sub(last) <= MAX_GAP_MS);
        let Some(anchor) = self.anchor.filter(|_| continuous) else {
            self.anchor = Some(here);
            return;
        };
        if speed_mps <= 0.0 {
            return;
        }
        let step_m = haversine_m(
            anchor.latitude,
            anchor.longitude,
            here.latitude,
            here.longitude,
        );
        if step_m < MIN_STEP_M {
            return;
        }
        // A jump far beyond what the speed allows is a GPS glitch, not travel.
        let elapsed_s = fix.monotonic_ms.saturating_sub(anchor.time_ms) as f64 / 1000.0;
        if step_m <= (2.0 * speed_mps + 15.0) * elapsed_s {
            self.distance_m += step_m;
        }
        self.anchor = Some(here);
    }

    /// Forgets the reference position (pause, loss of signal, recording toggled).
    pub fn break_track(&mut self) {
        self.anchor = None;
        self.last_fix_ms = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fix `north_m` metres north of the fictional origin.
    fn fix(time_ms: u64, north_m: f64) -> GpsFix {
        GpsFix {
            monotonic_ms: time_ms,
            latitude: 0.5 + north_m / 111_195.08,
            longitude: 0.5,
            speed_mps: None,
            bearing_deg: None,
            accuracy_m: Some(5.0),
        }
    }

    #[test]
    fn distance_accumulates_along_a_drive() {
        let mut trip = Trip::new(0.0);
        for second in 0..=10 {
            trip.record_position(&fix(second * 1000, second as f64 * 10.0), 10.0);
        }
        assert!((trip.distance_m() - 100.0).abs() < 0.01);
    }

    #[test]
    fn standstill_jitter_adds_nothing() {
        let mut trip = Trip::new(0.0);
        for (second, north_m) in [0.0, 8.0, -6.0, 7.0, -8.0, 3.0].into_iter().enumerate() {
            trip.record_position(&fix(second as u64 * 1000, north_m), 0.0);
        }
        assert_eq!(trip.distance_m(), 0.0);
    }

    #[test]
    fn slow_movement_still_counts() {
        let mut trip = Trip::new(0.0);
        for second in 0..=40 {
            trip.record_position(&fix(second * 1000, second as f64 * 0.4), 0.4);
        }
        assert!((trip.distance_m() - 15.0).abs() < 1.5);
    }

    #[test]
    fn a_silence_restarts_the_track() {
        let mut trip = Trip::new(0.0);
        trip.record_position(&fix(0, 0.0), 10.0);
        trip.record_position(&fix(1000, 10.0), 10.0);
        trip.record_position(&fix(60_000, 5000.0), 10.0);
        trip.record_position(&fix(61_000, 5010.0), 10.0);
        assert!((trip.distance_m() - 20.0).abs() < 0.01);
    }

    #[test]
    fn a_teleport_is_not_travel() {
        let mut trip = Trip::new(0.0);
        trip.record_position(&fix(0, 0.0), 10.0);
        trip.record_position(&fix(1000, 1000.0), 10.0);
        trip.record_position(&fix(2000, 1010.0), 10.0);
        assert!((trip.distance_m() - 10.0).abs() < 0.01);
    }

    #[test]
    fn imprecise_fixes_do_not_count() {
        let mut trip = Trip::new(0.0);
        trip.record_position(&fix(0, 0.0), 10.0);
        trip.record_position(
            &GpsFix {
                accuracy_m: Some(80.0),
                ..fix(1000, 40.0)
            },
            10.0,
        );
        trip.record_position(&fix(2000, 20.0), 10.0);
        assert!((trip.distance_m() - 20.0).abs() < 0.01);
    }

    #[test]
    fn counters_reset_independently() {
        let mut trip = Trip::new(250.0);
        trip.record_speed(12.0);
        trip.record_speed(7.0);
        assert_eq!(trip.max_speed_mps(), 12.0);
        trip.reset_max();
        assert_eq!((trip.max_speed_mps(), trip.distance_m()), (0.0, 250.0));
        trip.reset_distance();
        assert_eq!(trip.distance_m(), 0.0);
    }
}
