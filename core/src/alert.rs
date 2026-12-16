//! Watching the speed limit, and the alert sound.

use std::f64::consts::{PI, TAU};

/// The speed must exceed the limit by this much (about 1 km/h) before the alert starts.
const ENTER_MARGIN_MPS: f64 = 0.28;
/// While the speed stays over the limit the alert repeats this often.
const REPEAT_MS: u64 = 10_000;

/// Sample rate of the alert sound.
pub const BEEP_SAMPLE_RATE: u32 = 44_100;

/// What the limit monitor concluded for one update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LimitUpdate {
    /// The speed is over the limit.
    pub over_limit: bool,
    /// An alert (sound, vibration) is due now.
    pub alert: bool,
}

/// Decides when the speed is over the limit and when to alert again.
#[derive(Debug, Clone, Default)]
pub struct LimitMonitor {
    over: bool,
    last_alert_ms: Option<u64>,
}

impl LimitMonitor {
    /// Creates a monitor in the "not over" state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds the current speed and limit. The alert starts just above the limit and stops as
    /// soon as the speed is back at the limit, so it does not flicker around it.
    pub fn update(
        &mut self,
        speed_mps: Option<f64>,
        limit_mps: Option<f64>,
        now_ms: u64,
    ) -> LimitUpdate {
        let (Some(speed), Some(limit)) = (speed_mps, limit_mps) else {
            *self = Self::default();
            return LimitUpdate::default();
        };
        self.over = if self.over {
            speed > limit
        } else {
            speed > limit + ENTER_MARGIN_MPS
        };
        if !self.over {
            self.last_alert_ms = None;
            return LimitUpdate::default();
        }
        let due = self
            .last_alert_ms
            .is_none_or(|last| now_ms.saturating_sub(last) >= REPEAT_MS);
        if due {
            self.last_alert_ms = Some(now_ms);
        }
        LimitUpdate {
            over_limit: true,
            alert: due,
        }
    }
}

/// The alert sound as 16-bit mono samples: two short 880 Hz pulses with smooth fades, generated
/// here so that the app ships no audio file.
pub fn synth_beep(sample_rate_hz: u32) -> Vec<i16> {
    const FREQUENCY_HZ: f64 = 880.0;
    const PEAK: f64 = 0.6;
    let samples = |milliseconds: u64| (u64::from(sample_rate_hz) * milliseconds / 1000) as usize;
    let (pulse, gap, fade) = (samples(110), samples(70), samples(8).max(1));

    let mut sound = Vec::with_capacity(2 * pulse + gap);
    for part in 0..2 {
        for index in 0..pulse {
            // Raised-cosine fade at both ends of the pulse: no click.
            let from_edge = index.min(pulse - 1 - index);
            let envelope = if from_edge < fade {
                0.5 - 0.5 * (PI * from_edge as f64 / fade as f64).cos()
            } else {
                1.0
            };
            let phase = TAU * FREQUENCY_HZ * index as f64 / f64::from(sample_rate_hz);
            sound.push((phase.sin() * envelope * PEAK * f64::from(i16::MAX)) as i16);
        }
        if part == 0 {
            sound.extend(std::iter::repeat_n(0, gap));
        }
    }
    sound
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Option<f64> = Some(36.0);

    #[test]
    fn the_alert_starts_just_above_the_limit_and_stops_at_it() {
        let mut monitor = LimitMonitor::new();
        assert!(!monitor.update(Some(36.2), LIMIT, 0).over_limit);
        assert!(monitor.update(Some(36.4), LIMIT, 1000).over_limit);
        // Still over while above the limit itself, even inside the entry margin.
        assert!(monitor.update(Some(36.1), LIMIT, 2000).over_limit);
        assert!(!monitor.update(Some(36.0), LIMIT, 3000).over_limit);
        assert!(!monitor.update(Some(36.2), LIMIT, 4000).over_limit);
    }

    #[test]
    fn the_alert_fires_on_entry_then_repeats() {
        let mut monitor = LimitMonitor::new();
        assert!(monitor.update(Some(40.0), LIMIT, 1_000).alert);
        assert!(!monitor.update(Some(40.0), LIMIT, 2_000).alert);
        assert!(!monitor.update(Some(40.0), LIMIT, 10_999).alert);
        assert!(monitor.update(Some(40.0), LIMIT, 11_000).alert);
        // Dropping below and exceeding again alerts at once.
        assert!(!monitor.update(Some(30.0), LIMIT, 12_000).over_limit);
        assert!(monitor.update(Some(40.0), LIMIT, 13_000).alert);
    }

    #[test]
    fn without_speed_or_limit_nothing_is_over() {
        let mut monitor = LimitMonitor::new();
        assert!(monitor.update(Some(40.0), LIMIT, 0).over_limit);
        assert_eq!(monitor.update(None, LIMIT, 1000), LimitUpdate::default());
        assert!(monitor.update(Some(40.0), LIMIT, 2000).alert);
        assert_eq!(
            monitor.update(Some(40.0), None, 3000),
            LimitUpdate::default()
        );
    }

    #[test]
    fn the_beep_is_two_clean_pulses() {
        let sound = synth_beep(BEEP_SAMPLE_RATE);
        let (pulse, gap) = (4851, 3087);
        assert_eq!(sound.len(), 2 * pulse + gap);
        // Silence at both ends and between the pulses: no click.
        assert!(sound[0].abs() < 50 && sound[sound.len() - 1].abs() < 50);
        assert!(sound[pulse..pulse + gap].iter().all(|sample| *sample == 0));
        let peak = sound
            .iter()
            .map(|sample| f64::from(sample.unsigned_abs()))
            .fold(0.0, f64::max)
            / f64::from(i16::MAX);
        assert!((0.55..=0.6).contains(&peak), "{peak}");
    }
}
