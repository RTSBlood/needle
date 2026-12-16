//! Renders the user interface to a PNG file without opening a window.

use std::error::Error;
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use i_slint_backend_testing::{TestingBackend, TestingBackendOptions};
use needle::controller::Controller;
use needle::platform::Platform;
use needle::simulator::{self, SimulatedPlatform};
use needle::{AppWindow, Data, DataActivity};
use needle_core::settings::{Settings, Theme};
use needle_core::sim::demo_street_source;
use slint::platform::WindowEvent;
use slint::{ComponentHandle, PhysicalSize};

/// What to render.
pub struct Request {
    output: PathBuf,
    width: u32,
    height: u32,
    scale: f32,
    at_seconds: u64,
    language: Option<String>,
    light: bool,
    settings_page: bool,
    about_page: bool,
    speed_limit: bool,
    hud: bool,
    text_scale: f32,
    /// What to do on the offline data screens before the picture is taken.
    actions: Vec<String>,
}

impl Request {
    /// Parses `<file.png> [--size <width>x<height>] [--scale <factor>] [--at <seconds>]
    /// [--lang <tag>] [--light] [--settings] [--about] [--limit] [--hud] [--text-scale <factor>]
    /// [--do <action>]...`.
    pub fn parse(arguments: &[String]) -> Result<Self, Box<dyn Error>> {
        let mut arguments = arguments.iter();
        let output = arguments.next().ok_or("missing output file")?;
        let mut request = Self {
            output: output.into(),
            width: 1080,
            height: 2340,
            scale: 3.0,
            at_seconds: 150,
            language: None,
            light: false,
            settings_page: false,
            about_page: false,
            speed_limit: false,
            hud: false,
            text_scale: 1.0,
            actions: Vec::new(),
        };
        while let Some(flag) = arguments.next() {
            let mut value = || {
                arguments
                    .next()
                    .ok_or_else(|| format!("missing value for {flag}"))
            };
            match flag.as_str() {
                "--size" => {
                    let (width, height) = value()?.split_once('x').ok_or("--size expects WxH")?;
                    (request.width, request.height) = (width.parse()?, height.parse()?);
                }
                "--scale" => request.scale = value()?.parse()?,
                "--at" => request.at_seconds = value()?.parse()?,
                "--lang" => request.language = Some(value()?.clone()),
                "--light" => request.light = true,
                "--settings" => request.settings_page = true,
                "--about" => request.about_page = true,
                "--limit" => request.speed_limit = true,
                "--hud" => request.hud = true,
                "--text-scale" => request.text_scale = value()?.parse()?,
                "--do" => request.actions.push(value()?.clone()),
                other => return Err(format!("unknown option: {other}").into()),
            }
        }
        Ok(request)
    }

    fn settings(&self) -> Settings {
        Settings {
            language: self.language.clone(),
            show_speed_limit: self.speed_limit,
            hud_mode: self.hud,
            theme: if self.light {
                Theme::Light
            } else {
                Theme::Dark
            },
            ..simulator::settings()
        }
    }
}

/// Renders the requested moment of the demo drive, or the settings screen.
pub fn render(request: &Request) -> Result<(), Box<dyn Error>> {
    // The testing backend never opens a window; with a renderer it still produces pixels.
    // Skia is the renderer used on Android, so the picture matches the phone.
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        // The offline data screens are fed by a worker thread.
        threading: true,
        renderer_name: Some("skia".into()),
    })))
    .map_err(|error| error.to_string())?;

    let window = AppWindow::new()?;
    window
        .window()
        .dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: request.scale,
        });
    window
        .window()
        .set_size(PhysicalSize::new(request.width, request.height));
    window.show()?;

    // Downloads of the simulated data set go to a directory of their own, removed afterwards.
    let scratch = std::env::temp_dir().join(format!("needle-shot-{}", std::process::id()));
    let simulated = SimulatedPlatform::new().with_text_scale(request.text_scale);
    let platform: Rc<dyn Platform> = Rc::new(simulated);
    let controller = Controller::with_settings(
        &window,
        &platform,
        request.settings(),
        Some(scratch.clone()),
    );
    controller.set_street_source(Box::new(demo_street_source()));
    simulator::replay(&controller, request.at_seconds);
    if request.settings_page {
        window.invoke_show_settings();
    }
    if request.about_page {
        window.invoke_show_about();
    }
    let acted = request
        .actions
        .iter()
        .try_for_each(|action| perform(&window, action));
    controller.shutdown();
    // Nothing of the simulated session stays on the disk, whatever happened.
    let _ = std::fs::remove_dir_all(&scratch);
    acted?;
    // Let the needle finish gliding to its position.
    for _ in 0..30 {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
    }

    let pixels = window.window().take_snapshot()?;
    let mut encoder = png::Encoder::new(
        BufWriter::new(File::create(&request.output)?),
        pixels.width(),
        pixels.height(),
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()?
        .write_image_data(pixels.as_bytes())?;
    Ok(())
}

/// Carries out one action on the offline data screens, the way a tap would.
///
/// `data` and `areas` open the two screens; `refresh`, `up`, `update`, `remove-all`, `accept`
/// and `cancel` press the matching control; `open:<area>`, `download:<area>`, `remove:<area>`
/// and `search:<text>` take a value, as does `limits:on|off`; `wait` lets the running operation
/// end and `pump:<milliseconds>` lets it run for a while.
fn perform(window: &AppWindow, action: &str) -> Result<(), Box<dyn Error>> {
    let data = window.global::<Data>();
    let (verb, value) = action.split_once(':').unwrap_or((action, ""));
    match verb {
        "data" => window.invoke_show_data(false),
        "areas" => window.invoke_show_data(true),
        "refresh" => data.invoke_refresh(),
        "open" => data.invoke_open(value.into()),
        "up" => data.invoke_up(),
        "search" => data.invoke_search(value.into()),
        "download" => data.invoke_download(value.into()),
        "remove" => data.invoke_remove(value.into()),
        "remove-all" => data.invoke_remove_all(),
        "update" => data.invoke_update(),
        "limits" => data.invoke_set_limits(value == "on"),
        "accept" => data.invoke_accept(),
        "cancel" => data.invoke_cancel(),
        "pump" => pump(Duration::from_millis(value.parse()?))?,
        "wait" => {
            // Half a minute is far more than the simulated downloads need.
            for _ in 0..600 {
                pump(Duration::from_millis(50))?;
                if data.get_activity() == DataActivity::Idle {
                    break;
                }
            }
        }
        other => return Err(format!("unknown action: {other}").into()),
    }
    Ok(())
}

/// Runs the event loop for a while, so that the reports of the worker thread arrive.
fn pump(duration: Duration) -> Result<(), Box<dyn Error>> {
    thread::spawn(move || {
        thread::sleep(duration);
        let _ = slint::quit_event_loop();
    });
    slint::run_event_loop()?;
    Ok(())
}
