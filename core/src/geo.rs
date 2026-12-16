//! Small geodesy helpers.

/// Mean Earth radius in metres.
pub const EARTH_RADIUS_M: f64 = 6_371_008.8;

/// Length of one degree of latitude in metres.
const METERS_PER_DEGREE: f64 = EARTH_RADIUS_M * std::f64::consts::PI / 180.0;

/// Great-circle distance in metres between two positions (haversine formula).
pub fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let half_d_lat = (lat2 - lat1).to_radians() / 2.0;
    let half_d_lon = (lon2 - lon1).to_radians() / 2.0;
    let a = half_d_lat.sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * half_d_lon.sin().powi(2);
    2.0 * EARTH_RADIUS_M * a.sqrt().min(1.0).asin()
}

/// Initial bearing from the first position to the second: degrees clockwise from north, `0..360`.
pub fn bearing_deg(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (phi1, phi2) = (lat1.to_radians(), lat2.to_radians());
    let d_lon = (lon2 - lon1).to_radians();
    let east = d_lon.sin() * phi2.cos();
    let north = phi1.cos() * phi2.sin() - phi1.sin() * phi2.cos() * d_lon.cos();
    east.atan2(north).to_degrees().rem_euclid(360.0)
}

/// Flat projection around a reference position, accurate to well under a metre within a few
/// hundred metres of it.
#[derive(Debug, Clone, Copy)]
pub struct LocalProjection {
    latitude: f64,
    longitude: f64,
    meters_per_degree_of_longitude: f64,
}

impl LocalProjection {
    /// Creates a projection centred on the given position.
    pub fn new(latitude: f64, longitude: f64) -> Self {
        Self {
            latitude,
            longitude,
            meters_per_degree_of_longitude: METERS_PER_DEGREE * latitude.to_radians().cos(),
        }
    }

    /// Returns the metres east and north of the reference position.
    pub fn project(&self, latitude: f64, longitude: f64) -> (f64, f64) {
        let mut d_lon = longitude - self.longitude;
        if d_lon > 180.0 {
            d_lon -= 360.0;
        } else if d_lon < -180.0 {
            d_lon += 360.0;
        }
        (
            d_lon * self.meters_per_degree_of_longitude,
            (latitude - self.latitude) * METERS_PER_DEGREE,
        )
    }
}

/// Distance from point `p` to the segment `a`–`b` in a plane, and the position (`0..=1`) of the
/// closest point along the segment.
pub fn point_segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length_squared = dx * dx + dy * dy;
    let along = if length_squared > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length_squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (
        (p.0 - (a.0 + along * dx)).hypot(p.1 - (a.1 + along * dy)),
        along,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haversine_matches_known_distances() {
        assert_eq!(haversine_m(0.5, 0.5, 0.5, 0.5), 0.0);
        assert!((haversine_m(0.0, 0.0, 1.0, 0.0) - 111_195.08).abs() < 0.01);
        assert!((haversine_m(0.0, 0.0, 0.0, 1.0) - 111_195.08).abs() < 0.01);
        // A quarter of the globe along the equator.
        assert!((haversine_m(0.0, 0.0, 0.0, 90.0) - 10_007_557.2).abs() < 0.1);
        // Longitude shrinks with latitude: half as long at 60 degrees.
        assert!((haversine_m(60.0, 0.0, 60.0, 0.001) - 55.5975).abs() < 0.001);
    }

    #[test]
    fn bearing_follows_the_compass() {
        assert!((bearing_deg(0.0, 0.0, 1.0, 0.0) - 0.0).abs() < 1e-9);
        assert!((bearing_deg(0.0, 0.0, 0.0, 1.0) - 90.0).abs() < 1e-9);
        assert!((bearing_deg(1.0, 0.0, 0.0, 0.0) - 180.0).abs() < 1e-9);
        assert!((bearing_deg(0.0, 1.0, 0.0, 0.0) - 270.0).abs() < 1e-9);
    }

    #[test]
    fn projection_agrees_with_haversine_nearby() {
        let projection = LocalProjection::new(0.5, 0.5);
        let (east, north) = projection.project(0.501, 0.502);
        let flat = east.hypot(north);
        assert!((flat - haversine_m(0.5, 0.5, 0.501, 0.502)).abs() < 0.01);
        assert!(east > 0.0 && north > 0.0);
    }

    #[test]
    fn point_segment_distance_clamps_to_the_ends() {
        let (a, b) = ((0.0, 0.0), (10.0, 0.0));
        assert_eq!(point_segment_distance((5.0, 3.0), a, b), (3.0, 0.5));
        assert_eq!(point_segment_distance((-4.0, 3.0), a, b), (5.0, 0.0));
        assert_eq!(point_segment_distance((13.0, 4.0), a, b), (5.0, 1.0));
        assert_eq!(point_segment_distance((3.0, 4.0), a, a), (5.0, 0.0));
    }
}
