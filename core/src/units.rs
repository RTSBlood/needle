//! Units of measure and display formatting.

use serde::{Deserialize, Serialize};

const METERS_PER_MILE: f64 = 1609.344;
const METERS_PER_NAUTICAL_MILE: f64 = 1852.0;
const METERS_PER_FOOT: f64 = 0.3048;

/// Speed unit for the first and the second speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeedUnit {
    /// Kilometres per hour.
    #[default]
    Kmh,
    /// Miles per hour.
    Mph,
    /// Metres per second.
    Ms,
    /// Knots (nautical miles per hour).
    Knots,
}

impl SpeedUnit {
    /// Every speed unit, in menu order.
    pub const ALL: [SpeedUnit; 4] = [
        SpeedUnit::Kmh,
        SpeedUnit::Mph,
        SpeedUnit::Ms,
        SpeedUnit::Knots,
    ];

    /// How many of this unit make one metre per second.
    const fn per_mps(self) -> f64 {
        match self {
            SpeedUnit::Kmh => 3.6,
            SpeedUnit::Mph => 3600.0 / METERS_PER_MILE,
            SpeedUnit::Ms => 1.0,
            SpeedUnit::Knots => 3600.0 / METERS_PER_NAUTICAL_MILE,
        }
    }

    /// Converts metres per second into this unit.
    pub fn from_mps(self, mps: f64) -> f64 {
        mps * self.per_mps()
    }

    /// Converts a value in this unit into metres per second.
    pub fn to_mps(self, value: f64) -> f64 {
        value / self.per_mps()
    }

    /// The symbol displayed next to a value in this unit.
    pub fn symbol(self) -> UnitSymbol {
        match self {
            SpeedUnit::Kmh => UnitSymbol::Kmh,
            SpeedUnit::Mph => UnitSymbol::Mph,
            SpeedUnit::Ms => UnitSymbol::Ms,
            SpeedUnit::Knots => UnitSymbol::Knots,
        }
    }
}

/// Unit system for the travelled distance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistanceUnit {
    /// Metres, then kilometres.
    #[default]
    Metric,
    /// Feet, then miles.
    Imperial,
}

/// Unit for the GPS accuracy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccuracyUnit {
    /// Metres.
    #[default]
    Meters,
    /// Feet.
    Feet,
}

/// Unit symbol to display; the user interface maps it to a translated string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum UnitSymbol {
    Kmh,
    Mph,
    Ms,
    Knots,
    Meters,
    Kilometers,
    Feet,
    Miles,
}

/// A number formatted for display, with the unit that goes with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quantity {
    /// The number, with `.` as decimal separator.
    pub text: String,
    /// The unit of `text`.
    pub unit: UnitSymbol,
}

/// Non-finite and negative measurements are displayed as zero.
fn sanitize(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// Formats a speed: whole numbers, except metres per second which keep one decimal.
pub fn speed_text(mps: f64, unit: SpeedUnit) -> String {
    let value = unit.from_mps(sanitize(mps));
    match unit {
        SpeedUnit::Ms => format!("{value:.1}"),
        _ => format!("{:.0}", value.round()),
    }
}

/// Formats a distance in the small unit (metres or feet) first, then in the large one
/// (kilometres or miles) with one decimal below 100 and none above.
pub fn distance_quantity(meters: f64, unit: DistanceUnit) -> Quantity {
    let meters = sanitize(meters);
    let (small, small_unit, large, large_unit, switch_at_m) = match unit {
        DistanceUnit::Metric => (
            meters,
            UnitSymbol::Meters,
            meters / 1000.0,
            UnitSymbol::Kilometers,
            999.5,
        ),
        DistanceUnit::Imperial => (
            meters / METERS_PER_FOOT,
            UnitSymbol::Feet,
            meters / METERS_PER_MILE,
            UnitSymbol::Miles,
            0.1 * METERS_PER_MILE,
        ),
    };
    if meters < switch_at_m {
        Quantity {
            text: format!("{:.0}", small.round()),
            unit: small_unit,
        }
    } else if large < 99.95 {
        Quantity {
            text: format!("{large:.1}"),
            unit: large_unit,
        }
    } else {
        Quantity {
            text: format!("{:.0}", large.round()),
            unit: large_unit,
        }
    }
}

/// Formats the GPS accuracy as a whole number of metres or feet.
pub fn accuracy_quantity(meters: f64, unit: AccuracyUnit) -> Quantity {
    let meters = sanitize(meters);
    match unit {
        AccuracyUnit::Meters => Quantity {
            text: format!("{:.0}", meters.round()),
            unit: UnitSymbol::Meters,
        },
        AccuracyUnit::Feet => Quantity {
            text: format!("{:.0}", (meters / METERS_PER_FOOT).round()),
            unit: UnitSymbol::Feet,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_conversions_use_exact_factors() {
        assert!((SpeedUnit::Kmh.from_mps(10.0) - 36.0).abs() < 1e-12);
        assert!((SpeedUnit::Mph.from_mps(0.44704) - 1.0).abs() < 1e-12);
        assert!((SpeedUnit::Knots.from_mps(1852.0 / 3600.0) - 1.0).abs() < 1e-12);
        assert_eq!(SpeedUnit::Ms.from_mps(7.5), 7.5);
    }

    #[test]
    fn speed_conversions_round_trip() {
        for unit in SpeedUnit::ALL {
            assert!((unit.to_mps(unit.from_mps(27.3)) - 27.3).abs() < 1e-12);
        }
    }

    #[test]
    fn speed_text_rounds_per_unit() {
        assert_eq!(speed_text(36.1, SpeedUnit::Kmh), "130");
        assert_eq!(speed_text(24.19, SpeedUnit::Ms), "24.2");
        assert_eq!(speed_text(0.0, SpeedUnit::Ms), "0.0");
        assert_eq!(speed_text(f64::NAN, SpeedUnit::Mph), "0");
        assert_eq!(speed_text(-3.0, SpeedUnit::Knots), "0");
    }

    #[test]
    fn metric_distance_switches_to_kilometres() {
        let text = |m| {
            let q = distance_quantity(m, DistanceUnit::Metric);
            (q.text, q.unit)
        };
        assert_eq!(text(0.0), ("0".to_owned(), UnitSymbol::Meters));
        assert_eq!(text(850.4), ("850".to_owned(), UnitSymbol::Meters));
        assert_eq!(text(999.6), ("1.0".to_owned(), UnitSymbol::Kilometers));
        assert_eq!(text(12_340.0), ("12.3".to_owned(), UnitSymbol::Kilometers));
        assert_eq!(text(99_960.0), ("100".to_owned(), UnitSymbol::Kilometers));
    }

    #[test]
    fn imperial_distance_switches_to_miles() {
        let near = distance_quantity(100.0, DistanceUnit::Imperial);
        assert_eq!((near.text.as_str(), near.unit), ("328", UnitSymbol::Feet));
        let far = distance_quantity(1609.344 * 2.5, DistanceUnit::Imperial);
        assert_eq!((far.text.as_str(), far.unit), ("2.5", UnitSymbol::Miles));
    }

    #[test]
    fn accuracy_is_a_whole_number() {
        assert_eq!(accuracy_quantity(4.6, AccuracyUnit::Meters).text, "5");
        let feet = accuracy_quantity(3.048, AccuracyUnit::Feet);
        assert_eq!((feet.text.as_str(), feet.unit), ("10", UnitSymbol::Feet));
    }
}
