//! The GPS measurement model shared by every platform.

/// One GPS measurement as delivered by the platform. Never logged or stored.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpsFix {
    /// Reception time on the app's monotonic clock, in milliseconds.
    pub monotonic_ms: u64,
    /// Latitude in degrees.
    pub latitude: f64,
    /// Longitude in degrees.
    pub longitude: f64,
    /// Doppler-derived speed reported by the receiver, if any.
    pub speed_mps: Option<f32>,
    /// Direction of travel in degrees clockwise from north, if any.
    pub bearing_deg: Option<f32>,
    /// Estimated horizontal accuracy radius in metres, if any.
    pub accuracy_m: Option<f32>,
}

/// Coarse state of the location source, shown to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GpsStatus {
    /// The location permission has not been granted.
    PermissionMissing,
    /// Only approximate location was granted; speed needs precise location.
    PreciseLocationRequired,
    /// Location is turned off on the device.
    ProviderDisabled,
    /// Waiting for a usable fix.
    #[default]
    Searching,
    /// Usable fixes are arriving.
    Fix,
}
