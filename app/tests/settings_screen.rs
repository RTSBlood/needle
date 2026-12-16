//! The settings reach the screens and the screens change the settings. One test only, because
//! the user interface belongs to one thread.

#![cfg(not(target_os = "android"))]

use std::rc::Rc;

use i_slint_backend_testing::{TestingBackend, TestingBackendOptions};
use needle::controller::Controller;
use needle::platform::Platform;
use needle::simulator::{self, SimulatedPlatform};
use needle::{AppWindow, Prefs, Theme, Toggle};
use needle_core::settings::Settings;
use slint::ComponentHandle;

#[test]
fn the_head_up_display_and_the_text_size_follow_their_settings() {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: None,
    })))
    .unwrap();
    let scratch = std::env::temp_dir().join(format!("needle-app-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);

    let window = AppWindow::new().unwrap();
    // A device that asks for text far larger than the screens can take.
    let device = SimulatedPlatform::new().with_text_scale(3.5);
    let platform: Rc<dyn Platform> = Rc::new(device);
    let settings = simulator::settings();
    let controller = Controller::with_settings(&window, &platform, settings, Some(scratch.clone()));
    assert_eq!(window.global::<Theme>().get_text_scale(), 2.0);

    // The head-up display is off until its switch is used, and the choice is remembered.
    let prefs = window.global::<Prefs>();
    assert!(!prefs.get_hud());
    prefs.invoke_set_toggle(Toggle::Hud, true);
    assert!(prefs.get_hud());
    assert!(Settings::load(&scratch.join("settings.json")).hud_mode);
    prefs.invoke_set_toggle(Toggle::Hud, false);
    assert!(!Settings::load(&scratch.join("settings.json")).hud_mode);

    controller.shutdown();
    drop(controller);
    std::fs::remove_dir_all(&scratch).unwrap();
}
