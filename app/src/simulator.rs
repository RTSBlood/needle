//! A simulated GPS: the scripted demo drive stands in for the receiver, so the app runs on a
//! desktop computer without a phone.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use needle_core::packages::{NetError, Piece, Transport};
use needle_core::settings::Settings;
use needle_core::sim::{Simulation, demo_downloads};

use crate::controller::Controller;
use crate::platform::{EventHandler, Platform, PlatformEvent};

/// Settings used by the simulation: the defaults, plus the distance counter so every part of
/// the main screen is alive.
pub fn settings() -> Settings {
    Settings {
        record_distance: true,
        ..Settings::default()
    }
}

/// A [`Platform`] whose location source is the demo drive, played in real time.
pub struct SimulatedPlatform {
    /// The text size a device would ask for.
    text_scale: f32,
    started: Instant,
    handler: Rc<RefCell<Option<EventHandler>>>,
    timer: slint::Timer,
}

impl SimulatedPlatform {
    /// Creates the platform; the drive begins with [`Platform::start_location`].
    pub fn new() -> Self {
        Self {
            text_scale: 1.0,
            started: Instant::now(),
            handler: Rc::default(),
            timer: slint::Timer::default(),
        }
    }
}

impl SimulatedPlatform {
    /// Pretends that the device asks for larger or smaller text.
    pub fn with_text_scale(mut self, scale: f32) -> Self {
        self.text_scale = scale;
        self
    }
}

impl Default for SimulatedPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl Platform for SimulatedPlatform {
    fn set_event_handler(&self, handler: EventHandler) {
        *self.handler.borrow_mut() = Some(handler);
    }

    fn start_location(&self) {
        let simulation = Simulation::demo();
        let (started, handler) = (self.started, Rc::clone(&self.handler));
        let feed = move || {
            if let Some(handler) = &*handler.borrow() {
                let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                handler(PlatformEvent::Fix(simulation.fix_at(elapsed_ms)));
            }
        };
        feed();
        self.timer
            .start(slint::TimerMode::Repeated, Duration::from_secs(1), feed);
    }

    /// The simulation is always allowed to know where it is.
    fn request_location_permission(&self) {}

    fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// The simulator keeps its settings in the system's temporary directory.
    fn data_dir(&self) -> PathBuf {
        std::env::temp_dir().join("needle-sim")
    }

    /// The POSIX locale variables when set; otherwise nothing, which means English.
    fn system_locales(&self) -> Vec<String> {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|name| std::env::var(name).ok())
            .collect()
    }

    /// A desktop screen is not kept awake.
    fn set_keep_screen_on(&self, _on: bool) {}

    /// A desktop window has no system bars to recolour.
    fn set_light_background(&self, _light: bool) {}

    /// The simulator does not open a browser.
    fn open_url(&self, _url: &str) {}

    /// The simulator is silent.
    fn play_alert_sound(&self, _samples: &[i16], _sample_rate_hz: u32) {}

    /// A desktop computer has nothing to vibrate.
    fn haptic_pulse(&self) {}

    fn text_scale(&self) -> f32 {
        self.text_scale
    }

    /// The simulator does not measure the disk.
    fn free_bytes(&self) -> Option<u64> {
        None
    }

    /// The simulator never uses the network: its downloads come from memory.
    fn transport(&self) -> Option<Box<dyn Transport + Send>> {
        Some(Box::new(DemoTransport {
            files: demo_downloads(),
        }))
    }
}

/// Serves the fictional demo data set from memory, slowly enough to watch a download.
struct DemoTransport {
    /// Address and content of every file.
    files: Vec<(String, Vec<u8>)>,
}

impl Transport for DemoTransport {
    fn get(
        &self,
        url: &str,
        offset: u64,
        sink: &mut dyn FnMut(Piece<'_>) -> bool,
    ) -> Result<(), NetError> {
        let file = self.files.iter().find(|(address, _)| address == url);
        let (_, body) = file.ok_or(NetError::NotFound)?;
        let rest = usize::try_from(offset)
            .ok()
            .and_then(|offset| body.get(offset..))
            .ok_or(NetError::Status(416))?;
        if !sink(Piece::Start { resumed: true }) {
            return Ok(());
        }
        for chunk in rest.chunks(48) {
            thread::sleep(Duration::from_millis(12));
            if !sink(Piece::Data(chunk)) {
                break;
            }
        }
        Ok(())
    }
}

/// Feeds the first `seconds` of the drive at once (one fix per simulated second), leaving the
/// screen as it would look at that moment.
pub fn replay(controller: &Controller, seconds: u64) {
    let simulation = Simulation::demo();
    for second in 0..=seconds {
        controller.on_event(PlatformEvent::Fix(simulation.fix_at(second * 1000)));
    }
}
