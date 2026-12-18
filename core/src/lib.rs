//! Platform-independent logic of the Needle speedometer.
//!
//! Everything here runs and is tested on a desktop computer: no Android, no
//! user interface. Speeds are metres per second, distances metres and times
//! milliseconds on a monotonic clock unless a name says otherwise.

pub mod alert;
pub mod collate;
pub mod dashboard;
pub mod filter;
pub mod fix;
pub mod geo;
pub mod locale;
pub mod maxspeed;
pub mod packages;
pub mod settings;
pub mod sim;
pub mod source;
pub mod streets;
pub mod trip;
pub mod units;
