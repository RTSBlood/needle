//! The operating-system services the app relies on, behind a trait so that the same app runs on
//! Android and, with a simulated GPS, on a desktop computer.

use std::path::PathBuf;

use needle_core::fix::{GpsFix, GpsStatus};
use needle_core::packages::Transport;

/// What the operating system reports to the app. Always delivered on the UI thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlatformEvent {
    /// A GPS fix arrived.
    Fix(GpsFix),
    /// The state of the location source changed.
    Status {
        /// The new state.
        status: GpsStatus,
        /// The permission can only be granted from the system settings, because the system no
        /// longer shows its prompt.
        settings_needed: bool,
    },
    /// The device's preferred languages or text size changed.
    ConfigurationChanged,
}

/// Receives platform events.
pub type EventHandler = Box<dyn Fn(PlatformEvent)>;

/// Services provided by the operating system.
pub trait Platform {
    /// Sets the receiver of platform events.
    fn set_event_handler(&self, handler: EventHandler);
    /// Starts location updates; fixes and status changes then arrive as events.
    fn start_location(&self);
    /// Asks the user for the location permission.
    fn request_location_permission(&self);
    /// Milliseconds on the monotonic clock that stamps the fixes.
    fn now_ms(&self) -> u64;
    /// Directory for the app's private files.
    fn data_dir(&self) -> PathBuf;
    /// The user's preferred locales as BCP-47 tags, most preferred first.
    fn system_locales(&self) -> Vec<String>;
    /// Keeps the screen on while the app is visible.
    fn set_keep_screen_on(&self, on: bool);
    /// Tells the system whether the app's background is light, so its bars stay readable.
    fn set_light_background(&self, light: bool);
    /// Opens a web page in the user's browser.
    fn open_url(&self, url: &str);
    /// Plays the alert sound, given as 16-bit mono samples. Every call passes the same sound.
    fn play_alert_sound(&self, samples: &[i16], sample_rate_hz: u32);
    /// Gives a short haptic pulse.
    fn haptic_pulse(&self);
    /// How much larger (above 1) or smaller the user wants text on the whole device.
    fn text_scale(&self) -> f32;
    /// Free space in the app's private storage, when the system can tell.
    fn free_bytes(&self) -> Option<u64>;
    /// What offline data is downloaded with; `None` when this build has no network access.
    fn transport(&self) -> Option<Box<dyn Transport + Send>>;
}
