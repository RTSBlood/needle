//! Speed limits and the OpenStreetMap `maxspeed` tag.

use crate::units::SpeedUnit;

/// Largest limit that is believed, in any unit.
const MAX_LIMIT: f64 = 400.0;
/// Data files store limits in one byte: 1..=160 are km/h, the codes above are mph.
const LAST_KMH_CODE: u16 = 160;
const LAST_MPH: u16 = 255 - LAST_KMH_CODE;

/// A speed limit in the unit it is signposted in, so that it is shown without rounding drift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedLimit {
    /// Kilometres per hour.
    Kmh(u16),
    /// Miles per hour.
    Mph(u16),
}

impl SpeedLimit {
    /// The limit in metres per second.
    pub fn mps(self) -> f64 {
        match self {
            SpeedLimit::Kmh(value) => SpeedUnit::Kmh.to_mps(f64::from(value)),
            SpeedLimit::Mph(value) => SpeedUnit::Mph.to_mps(f64::from(value)),
        }
    }

    /// The limit as a whole number of `unit`: exact in its own unit, rounded in the others.
    pub fn in_unit(self, unit: SpeedUnit) -> u16 {
        match (self, unit) {
            (SpeedLimit::Kmh(value), SpeedUnit::Kmh) | (SpeedLimit::Mph(value), SpeedUnit::Mph) => {
                value
            }
            // A float-to-integer cast saturates; limits are far below the range anyway.
            _ => unit.from_mps(self.mps()).round() as u16,
        }
    }

    /// One-byte code used in data files: 0 means unknown, 1..=160 are km/h and 161..=255 are
    /// 1..=95 mph. Limits outside these ranges are stored as unknown.
    pub fn to_code(self) -> u8 {
        let code = match self {
            SpeedLimit::Kmh(value @ 1..=LAST_KMH_CODE) => value,
            SpeedLimit::Mph(value @ 1..=LAST_MPH) => LAST_KMH_CODE + value,
            _ => 0,
        };
        u8::try_from(code).unwrap_or(0)
    }

    /// Reads a one-byte code back; `None` for the "unknown" code.
    pub fn from_code(code: u8) -> Option<Self> {
        match u16::from(code) {
            0 => None,
            value @ 1..=LAST_KMH_CODE => Some(SpeedLimit::Kmh(value)),
            value => Some(SpeedLimit::Mph(value - LAST_KMH_CODE)),
        }
    }
}

/// Parses an OpenStreetMap `maxspeed` value.
///
/// A bare number is in km/h; `mph` is kept as mph; knots are converted to km/h. Everything that
/// is not a single number with a known unit is ignored: `none`, `signals`, `walk`, `variable`,
/// country defaults such as `FR:urban`, lists such as `50;70`.
pub fn parse_maxspeed(value: &str) -> Option<SpeedLimit> {
    let value = value.trim().to_ascii_lowercase();
    let number_end = value
        .find(|character: char| !(character.is_ascii_digit() || character == '.'))
        .unwrap_or(value.len());
    let (number, unit) = value.split_at(number_end);
    let number: f64 = number.parse().ok()?;
    let whole = |value: f64| {
        let value = value.round();
        (1.0..=MAX_LIMIT).contains(&value).then_some(value as u16)
    };
    match unit.trim() {
        "" | "km/h" | "kmh" | "kph" => whole(number).map(SpeedLimit::Kmh),
        "mph" => whole(number).map(SpeedLimit::Mph),
        "knots" | "kn" => {
            whole(SpeedUnit::Kmh.from_mps(SpeedUnit::Knots.to_mps(number))).map(SpeedLimit::Kmh)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_values_are_kilometres_per_hour() {
        assert_eq!(parse_maxspeed("50"), Some(SpeedLimit::Kmh(50)));
        assert_eq!(parse_maxspeed(" 130 "), Some(SpeedLimit::Kmh(130)));
        assert_eq!(parse_maxspeed("50 km/h"), Some(SpeedLimit::Kmh(50)));
        assert_eq!(parse_maxspeed("50kmh"), Some(SpeedLimit::Kmh(50)));
        assert_eq!(parse_maxspeed("30 KPH"), Some(SpeedLimit::Kmh(30)));
        assert_eq!(parse_maxspeed("7.5"), Some(SpeedLimit::Kmh(8)));
    }

    #[test]
    fn miles_per_hour_are_kept_and_converted_correctly() {
        assert_eq!(parse_maxspeed("30 mph"), Some(SpeedLimit::Mph(30)));
        assert_eq!(parse_maxspeed("70mph"), Some(SpeedLimit::Mph(70)));
        let limit = SpeedLimit::Mph(30);
        assert!((limit.mps() - 13.4112).abs() < 1e-9);
        assert_eq!(limit.in_unit(SpeedUnit::Mph), 30);
        assert_eq!(limit.in_unit(SpeedUnit::Kmh), 48);
        assert_eq!(SpeedLimit::Kmh(130).in_unit(SpeedUnit::Mph), 81);
    }

    #[test]
    fn knots_become_kilometres_per_hour() {
        assert_eq!(parse_maxspeed("5 knots"), Some(SpeedLimit::Kmh(9)));
    }

    #[test]
    fn non_numeric_and_odd_values_are_ignored() {
        for value in [
            "",
            "none",
            "signals",
            "walk",
            "variable",
            "implicit",
            "FR:urban",
            "DE:rural",
            "RU:living_street",
            "50;70",
            "50, 70",
            "fast",
            "-30",
            "0",
            "9000",
            "30 furlongs",
        ] {
            assert_eq!(parse_maxspeed(value), None, "{value:?}");
        }
    }

    #[test]
    fn codes_round_trip_within_their_range() {
        assert_eq!(SpeedLimit::from_code(0), None);
        for limit in [
            SpeedLimit::Kmh(1),
            SpeedLimit::Kmh(50),
            SpeedLimit::Kmh(160),
            SpeedLimit::Mph(1),
            SpeedLimit::Mph(70),
            SpeedLimit::Mph(95),
        ] {
            assert_eq!(SpeedLimit::from_code(limit.to_code()), Some(limit));
        }
        assert_eq!(SpeedLimit::Kmh(161).to_code(), 0);
        assert_eq!(SpeedLimit::Mph(96).to_code(), 0);
        assert_eq!(SpeedLimit::Kmh(0).to_code(), 0);
    }
}
