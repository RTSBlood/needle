//! Turns raw GPS fixes into a stable speed to display.

use crate::fix::GpsFix;
use crate::geo::haversine_m;

/// Speeds below this (about 1 km/h) are shown as zero: GPS noise at standstill.
pub const STANDSTILL_MPS: f64 = 0.28;
/// Nothing faster than this is believed.
const MAX_SPEED_MPS: f64 = 400.0;
/// A change faster than this between two related samples is an outlier.
const MAX_ACCELERATION_MPS2: f64 = 20.0;
/// After this many outliers in a row the new level is accepted.
const MAX_CONSECUTIVE_OUTLIERS: u8 = 3;
/// Samples further apart than this are unrelated.
const MAX_SAMPLE_GAP_MS: u64 = 3_000;
/// Two positions closer in time than this cannot give a speed.
const MIN_DERIVATION_GAP_MS: u64 = 200;
/// With "increase accuracy", fixes less accurate than this are ignored.
const MAX_ACCURACY_M: f32 = 30.0;
/// Smoothing time constant for Doppler speeds with "increase accuracy".
const DOPPLER_SMOOTHING_S: f64 = 0.8;
/// Smoothing time constant for position-derived speeds with "increase accuracy".
const DERIVED_SMOOTHING_S: f64 = 2.0;

#[derive(Debug, Clone, Copy)]
struct Sample {
    time_ms: u64,
    raw_mps: f64,
    shown_mps: f64,
}

#[derive(Debug, Clone, Copy)]
struct Position {
    time_ms: u64,
    latitude: f64,
    longitude: f64,
}

/// Filters GPS speeds: rejects outliers, hides standstill noise and optionally smooths.
#[derive(Debug, Clone)]
pub struct SpeedFilter {
    enhance: bool,
    last: Option<Sample>,
    reference: Option<Position>,
    outliers: u8,
}

impl SpeedFilter {
    /// Creates a filter; `enhance` enables smoothing and the rejection of imprecise fixes.
    pub fn new(enhance: bool) -> Self {
        Self {
            enhance,
            last: None,
            reference: None,
            outliers: 0,
        }
    }

    /// Switches the "increase accuracy" mode.
    pub fn set_enhance(&mut self, enhance: bool) {
        if self.enhance != enhance {
            *self = Self::new(enhance);
        }
    }

    /// Forgets all history (after a pause or a loss of signal).
    pub fn reset(&mut self) {
        *self = Self::new(self.enhance);
    }

    /// Feeds one fix. Returns the speed to display in metres per second, or `None` when the fix
    /// is rejected (the caller keeps showing the previous value).
    pub fn update(&mut self, fix: &GpsFix) -> Option<f64> {
        if self.enhance
            && fix
                .accuracy_m
                .is_some_and(|accuracy| accuracy > MAX_ACCURACY_M)
        {
            return None;
        }
        let previous = self.reference.replace(Position {
            time_ms: fix.monotonic_ms,
            latitude: fix.latitude,
            longitude: fix.longitude,
        });
        // The receiver's Doppler speed is far better than a difference of positions.
        let (raw, time_constant) = match fix.speed_mps {
            Some(speed) => (f64::from(speed), DOPPLER_SMOOTHING_S),
            None => (derive_speed(previous?, fix)?, DERIVED_SMOOTHING_S),
        };
        if !(0.0..=MAX_SPEED_MPS).contains(&raw) {
            return None;
        }
        let related = self.last.and_then(|last| {
            let elapsed_ms = fix.monotonic_ms.saturating_sub(last.time_ms);
            (1..=MAX_SAMPLE_GAP_MS)
                .contains(&elapsed_ms)
                .then_some((last, elapsed_ms as f64 / 1000.0))
        });
        if let Some((last, elapsed_s)) = related
            && (raw - last.raw_mps).abs() / elapsed_s > MAX_ACCELERATION_MPS2
            && self.outliers < MAX_CONSECUTIVE_OUTLIERS
        {
            self.outliers += 1;
            return None;
        }
        self.outliers = 0;
        let shown = match related {
            Some((last, elapsed_s)) if self.enhance => {
                last.shown_mps + (raw - last.shown_mps) * (1.0 - (-elapsed_s / time_constant).exp())
            }
            _ => raw,
        };
        self.last = Some(Sample {
            time_ms: fix.monotonic_ms,
            raw_mps: raw,
            shown_mps: shown,
        });
        Some(if shown < STANDSTILL_MPS { 0.0 } else { shown })
    }
}

/// Speed from the displacement since the previous position, when the two are usefully spaced.
fn derive_speed(previous: Position, fix: &GpsFix) -> Option<f64> {
    let elapsed_ms = fix.monotonic_ms.saturating_sub(previous.time_ms);
    (MIN_DERIVATION_GAP_MS..=MAX_SAMPLE_GAP_MS)
        .contains(&elapsed_ms)
        .then(|| {
            haversine_m(
                previous.latitude,
                previous.longitude,
                fix.latitude,
                fix.longitude,
            ) / (elapsed_ms as f64 / 1000.0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doppler(time_ms: u64, speed_mps: f32) -> GpsFix {
        GpsFix {
            monotonic_ms: time_ms,
            latitude: 0.5,
            longitude: 0.5,
            speed_mps: Some(speed_mps),
            bearing_deg: None,
            accuracy_m: Some(5.0),
        }
    }

    #[test]
    fn standstill_noise_reads_zero() {
        let mut filter = SpeedFilter::new(false);
        assert_eq!(filter.update(&doppler(0, 0.2)), Some(0.0));
        assert_eq!(filter.update(&doppler(1000, 10.0)), Some(10.0));
    }

    #[test]
    fn impossible_values_are_rejected() {
        let mut filter = SpeedFilter::new(false);
        assert_eq!(filter.update(&doppler(0, f32::NAN)), None);
        assert_eq!(filter.update(&doppler(1000, -1.0)), None);
        assert_eq!(filter.update(&doppler(2000, 500.0)), None);
    }

    #[test]
    fn a_single_outlier_is_skipped() {
        let mut filter = SpeedFilter::new(false);
        assert_eq!(filter.update(&doppler(0, 10.0)), Some(10.0));
        assert_eq!(filter.update(&doppler(1000, 80.0)), None);
        assert_eq!(filter.update(&doppler(2000, 10.5)), Some(10.5));
    }

    #[test]
    fn a_persistent_new_level_is_accepted() {
        let mut filter = SpeedFilter::new(false);
        filter.update(&doppler(0, 10.0));
        for second in 1..=3 {
            assert_eq!(filter.update(&doppler(second * 1000, 90.0)), None);
        }
        assert_eq!(filter.update(&doppler(4000, 90.0)), Some(90.0));
    }

    #[test]
    fn imprecise_fixes_are_ignored_only_when_enhancing() {
        let imprecise = GpsFix {
            accuracy_m: Some(50.0),
            ..doppler(0, 10.0)
        };
        assert_eq!(SpeedFilter::new(true).update(&imprecise), None);
        assert_eq!(SpeedFilter::new(false).update(&imprecise), Some(10.0));
    }

    #[test]
    fn smoothing_lags_then_converges() {
        let mut filter = SpeedFilter::new(true);
        assert_eq!(filter.update(&doppler(0, 0.0)), Some(0.0));
        let first = filter.update(&doppler(1000, 20.0)).unwrap();
        assert!((first - 20.0 * (1.0 - (-1.25f64).exp())).abs() < 1e-9);
        let mut last = first;
        for second in 2..=8 {
            last = filter.update(&doppler(second * 1000, 20.0)).unwrap();
        }
        assert!((last - 20.0).abs() < 0.01);
    }

    #[test]
    fn speed_is_derived_from_positions_without_doppler() {
        let position = |time_ms, latitude| GpsFix {
            monotonic_ms: time_ms,
            latitude,
            longitude: 0.5,
            speed_mps: None,
            bearing_deg: None,
            accuracy_m: Some(5.0),
        };
        let mut filter = SpeedFilter::new(false);
        assert_eq!(filter.update(&position(0, 0.5)), None);
        // 0.0001 degree of latitude is about 11.12 m, covered in one second.
        let speed = filter.update(&position(1000, 0.5001)).unwrap();
        assert!((speed - 11.12).abs() < 0.01);
    }
}
