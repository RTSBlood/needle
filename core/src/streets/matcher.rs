//! Chooses the current street from the nearby ones, without flickering between two streets.

use super::index::{Candidate, StreetIndex};
use crate::dashboard::{StreetMatch, StreetSource};
use crate::fix::GpsFix;

/// Accuracy assumed when the receiver gives none.
const DEFAULT_ACCURACY_M: f64 = 15.0;
/// The search radius grows with the GPS accuracy, between these bounds.
const MIN_RADIUS_M: f64 = 30.0;
const MAX_RADIUS_M: f64 = 80.0;
/// Below this speed the direction of travel is too noisy to help.
const MIN_HEADING_SPEED_MPS: f32 = 2.0;
/// A street at right angles to the direction of travel counts as this much further away.
const HEADING_PENALTY_M: f64 = 25.0;
/// A new street must beat the current one by this much...
const SWITCH_MARGIN_M: f64 = 8.0;
/// ...and be the best for this many fixes in a row.
const SWITCH_STREAK: u8 = 2;
/// After this many fixes without any street nearby, the name is cleared.
const MAX_MISSES: u8 = 3;

/// Names the street the device is on, from the street data.
pub struct StreetMatcher {
    index: StreetIndex,
    current: Option<StreetMatch>,
    /// The street that currently looks better than `current`, and for how many fixes.
    challenger: Option<(String, u8)>,
    misses: u8,
}

impl StreetMatcher {
    /// Creates a matcher over the given data.
    pub fn new(index: StreetIndex) -> Self {
        Self {
            index,
            current: None,
            challenger: None,
            misses: 0,
        }
    }

    /// The data behind the matcher.
    pub fn index_mut(&mut self) -> &mut StreetIndex {
        &mut self.index
    }
}

impl StreetSource for StreetMatcher {
    fn locate(&mut self, fix: &GpsFix) -> Option<StreetMatch> {
        let accuracy = fix.accuracy_m.map_or(DEFAULT_ACCURACY_M, f64::from);
        let radius = (1.5 * accuracy + 20.0).clamp(MIN_RADIUS_M, MAX_RADIUS_M);
        let heading = fix
            .bearing_deg
            .filter(|_| {
                fix.speed_mps
                    .is_some_and(|speed| speed >= MIN_HEADING_SPEED_MPS)
            })
            .map(f64::from);
        // Streets running along the direction of travel are preferred to those crossing it.
        let score = |candidate: &Candidate| {
            let across = heading.map_or(0.0, |heading| {
                (heading - candidate.direction_deg).to_radians().sin().abs()
            });
            candidate.distance_m + HEADING_PENALTY_M * across
        };
        let candidates = self.index.nearby(fix.latitude, fix.longitude, radius);
        let best = candidates
            .iter()
            .min_by(|left, right| score(left).total_cmp(&score(right)));

        let Some(best) = best else {
            self.challenger = None;
            self.misses = self.misses.saturating_add(1);
            if self.misses >= MAX_MISSES {
                self.current = None;
            }
            return self.current.clone();
        };
        self.misses = 0;

        let adopt = match &self.current {
            None => true,
            Some(current) if current.name == best.name => true,
            Some(current) => {
                let streak = match &self.challenger {
                    Some((name, streak)) if *name == best.name => streak.saturating_add(1),
                    _ => 1,
                };
                self.challenger = Some((best.name.clone(), streak));
                let current_score = candidates
                    .iter()
                    .find(|candidate| candidate.name == current.name)
                    .map(score);
                streak >= SWITCH_STREAK
                    && current_score.is_none_or(|current| score(best) + SWITCH_MARGIN_M <= current)
            }
        };
        if adopt {
            self.challenger = None;
            self.current = Some(StreetMatch {
                name: best.name.clone(),
                limit: best.limit,
            });
        }
        self.current.clone()
    }
}
