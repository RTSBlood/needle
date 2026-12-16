//! Needle speedometer application: Slint user interface and platform glue.

slint::include_modules!();

#[cfg(target_os = "android")]
mod android;
pub mod controller;
pub mod data;
pub mod platform;
#[cfg(not(target_os = "android"))]
pub mod simulator;

use std::rc::Rc;
use std::time::Duration;

use needle_core::dashboard::StreetSource;

use crate::controller::Controller;
use crate::platform::Platform;

/// Runs the app on the given platform until its window closes. Street names come from
/// `streets` when given, otherwise from the offline data files.
pub fn run(
    platform: Rc<dyn Platform>,
    streets: Option<Box<dyn StreetSource>>,
) -> Result<(), slint::PlatformError> {
    let window = AppWindow::new()?;
    let controller = Controller::persistent(&window, &platform);
    if let Some(streets) = streets {
        controller.set_street_source(streets);
    }

    let weak = Rc::downgrade(&controller);
    platform.set_event_handler(Box::new(move |event| {
        if let Some(controller) = weak.upgrade() {
            controller.on_event(event);
        }
    }));
    platform.start_location();

    // Once per second: notices when the receiver falls silent.
    let ticker = slint::Timer::default();
    ticker.start(slint::TimerMode::Repeated, Duration::from_secs(1), {
        let (platform, controller) = (Rc::clone(&platform), Rc::clone(&controller));
        move || controller.on_tick(platform.now_ms())
    });

    let outcome = window.run();
    controller.shutdown();
    outcome
}

/// Entry point called by Android's `NativeActivity` on a dedicated thread.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    slint::android::init(app.clone()).expect("the Android backend is initialised exactly once");
    let platform = android::AndroidPlatform::new(app).expect("the Java bridge is part of the APK");
    run(Rc::new(platform), None).expect("the user interface starts");
}
