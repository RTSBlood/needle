//! Connects the dashboard model and the settings to the Slint user interface.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use needle_core::alert::{BEEP_SAMPLE_RATE, synth_beep};
use needle_core::dashboard::{Dashboard, Effects, PLACEHOLDER, StreetSource};
use needle_core::fix::GpsStatus;
use needle_core::locale::{self, LANGUAGES};
use needle_core::settings::{
    self, Accent, LimitSource, SPEED_LIMIT_RANGE, Settings, Theme as ThemeSetting, dial_major_step,
    dial_presets,
};
use needle_core::source;
use needle_core::streets::{StreetIndex, StreetMatcher};
use needle_core::units::{AccuracyUnit, DistanceUnit, SpeedUnit, UnitSymbol};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};

use crate::data::{self, Accepted, DataManager, Report, Reported};
use crate::platform::{Platform, PlatformEvent};
use crate::{AppWindow, Choice, Dash, Data, Prefs, Status, Theme, Toggle, Unit};

/// The recorded distance is written at most this often, in ticks (seconds).
const DISTANCE_SAVE_INTERVAL: u32 = 10;

/// Owns the dashboard model and keeps the user interface in sync with it.
pub struct Controller {
    window: Weak<AppWindow>,
    dashboard: RefCell<Dashboard>,
    platform: Rc<dyn Platform>,
    /// Directory of the settings and distance files; `None` keeps everything in memory.
    directory: Option<PathBuf>,
    ticks: Cell<u32>,
    saved_distance_m: Cell<f64>,
    /// The alert sound, synthesised once.
    beep: Vec<i16>,
    /// The street names come from a source given by the caller, not from the data files.
    fixed_streets: Cell<bool>,
    /// The offline data screens.
    data: DataManager,
}

impl Controller {
    /// Creates a controller that loads and saves the settings in the platform's private storage.
    pub fn persistent(window: &AppWindow, platform: &Rc<dyn Platform>) -> Rc<Self> {
        let directory = platform.data_dir();
        // Without a writable directory the app still works; it just forgets its settings.
        let directory = fs::create_dir_all(&directory).is_ok().then_some(directory);
        let settings = directory
            .as_ref()
            .map_or_else(Settings::default, |directory| {
                Settings::load(&directory.join("settings.json"))
            });
        Self::new(window, platform, settings, directory)
    }

    /// Creates a controller with the given settings. Its files go to `directory`; without one,
    /// nothing touches the disk.
    pub fn with_settings(
        window: &AppWindow,
        platform: &Rc<dyn Platform>,
        settings: Settings,
        directory: Option<PathBuf>,
    ) -> Rc<Self> {
        Self::new(window, platform, settings, directory)
    }

    fn new(
        window: &AppWindow,
        platform: &Rc<dyn Platform>,
        settings: Settings,
        directory: Option<PathBuf>,
    ) -> Rc<Self> {
        let distance_m = match &directory {
            Some(directory) if settings.record_distance => {
                settings::load_distance(&directory.join("trip.json"))
            }
            _ => 0.0,
        };
        let data_directory = directory.as_ref().map(|directory| directory.join("data"));
        let controller = Rc::new(Self {
            data: DataManager::new(window, platform, data_directory.as_deref()),
            window: window.as_weak(),
            dashboard: RefCell::new(Dashboard::new(settings, distance_m)),
            platform: Rc::clone(platform),
            directory,
            ticks: Cell::new(0),
            saved_distance_m: Cell::new(distance_m),
            beep: synth_beep(BEEP_SAMPLE_RATE),
            fixed_streets: Cell::new(false),
        });
        controller.wire(window);
        controller.reload_streets();
        controller.sync_settings();
        controller.refresh();
        controller
    }

    /// Connects the callbacks of the user interface.
    fn wire(self: &Rc<Self>, window: &AppWindow) {
        let dash = window.global::<Dash>();
        let weak = Rc::downgrade(self);
        dash.on_reset_max(move || {
            if let Some(controller) = weak.upgrade() {
                controller.dashboard.borrow_mut().reset_max();
                controller.refresh();
            }
        });
        let weak = Rc::downgrade(self);
        dash.on_reset_distance(move || {
            if let Some(controller) = weak.upgrade() {
                controller.dashboard.borrow_mut().reset_distance();
                controller.save_distance();
                controller.refresh();
            }
        });
        let platform = Rc::clone(&self.platform);
        dash.on_request_permission(move || platform.request_location_permission());

        let prefs = window.global::<Prefs>();
        let weak = Rc::downgrade(self);
        prefs.on_set_toggle(move |toggle, on| {
            if let Some(controller) = weak.upgrade() {
                controller.change(|settings| set_toggle(settings, toggle, on));
            }
        });
        let weak = Rc::downgrade(self);
        prefs.on_set_choice(move |choice, index| {
            if let Some(controller) = weak.upgrade() {
                let index = usize::try_from(index).unwrap_or(0);
                controller.change(|settings| set_choice(settings, choice, index));
            }
        });
        let weak = Rc::downgrade(self);
        prefs.on_set_speed_limit(move |limit| {
            if let Some(controller) = weak.upgrade() {
                let limit = limit.clamp(
                    i32::from(*SPEED_LIMIT_RANGE.start()),
                    i32::from(*SPEED_LIMIT_RANGE.end()),
                );
                controller.change(|settings| {
                    settings.speed_limit = u16::try_from(limit).unwrap_or(settings.speed_limit);
                });
            }
        });
        let platform = Rc::clone(&self.platform);
        prefs.on_open_repository(move || platform.open_url(&source::repository_url()));

        let platform = Rc::clone(&self.platform);
        window.on_dark_changed(move |dark| platform.set_light_background(!dark));
        self.platform.set_light_background(!window.get_dark());

        // The offline data screens.
        let weak = Rc::downgrade(self);
        data::set_receiver(Rc::new(move |report| {
            if let Some(controller) = weak.upgrade() {
                controller.on_data_report(report);
            }
        }));
        let plain = |action: fn(&Self)| {
            let weak = Rc::downgrade(self);
            move || {
                if let Some(controller) = weak.upgrade() {
                    action(&controller);
                }
            }
        };
        let with_text = |action: fn(&Self, &str)| {
            let weak = Rc::downgrade(self);
            move |text: SharedString| {
                if let Some(controller) = weak.upgrade() {
                    action(&controller, &text);
                }
            }
        };
        let data = window.global::<Data>();
        data.on_refresh(plain(|controller| controller.data.refresh_list()));
        data.on_open(with_text(|controller, id| controller.data.open(id)));
        data.on_up(plain(|controller| controller.data.up()));
        data.on_search(with_text(|controller, query| controller.data.search(query)));
        data.on_download(with_text(|controller, id| controller.data.ask_install(id)));
        data.on_remove(with_text(|controller, id| controller.data.ask_remove(id)));
        data.on_remove_all(plain(|controller| controller.data.ask_remove_all()));
        data.on_update(plain(|controller| controller.data.ask_update()));
        data.on_accept(plain(Self::accept_data_question));
        data.on_dismiss(plain(|controller| controller.data.dismiss()));
        data.on_cancel(plain(|controller| controller.data.cancel()));
        data.on_clear_problem(plain(|controller| controller.data.clear_problem()));
        let weak = Rc::downgrade(self);
        data.on_set_limits(move |on| {
            if let Some(controller) = weak.upgrade() {
                controller.set_limits_module(on);
            }
        });
    }

    /// Stops what would outlive the window: nothing keeps downloading once the app is closed.
    pub fn shutdown(&self) {
        self.data.shutdown();
        self.save_distance();
    }

    /// Carries out what the offline data screens asked to confirm.
    fn accept_data_question(&self) {
        if self.data.replaces_files() {
            // Not every system lets files be replaced or deleted while they are open.
            self.close_streets();
        }
        match self.data.accept() {
            // The transfer reports when it ends.
            Accepted::Started => {}
            Accepted::Nothing | Accepted::FilesChanged => self.reload_streets(),
            Accepted::LimitsOff => self.change(|settings| settings.offline_limits = false),
        }
        self.refresh();
    }

    /// Turns the speed-limit module on or off; either way the user confirms what it costs.
    fn set_limits_module(&self, on: bool) {
        if on {
            self.change(|settings| settings.offline_limits = true);
            // The areas already on the device lack their speed limits: offer to fetch them.
            self.data.ask_update();
        } else if !self.data.ask_limits_off() {
            // Nothing to delete: the module is simply turned off.
            self.change(|settings| settings.offline_limits = false);
        }
    }

    /// Takes the report of a transfer into account; new data is put to use at once.
    fn on_data_report(&self, report: Report) {
        let reported = self.data.on_report(report);
        let streets_off = !self.dashboard.borrow().settings().offline_streets;
        match reported {
            Reported::Nothing => {}
            // Downloading an area is asking for it to be used.
            Reported::AreaAdded if streets_off => {
                self.change(|settings| settings.offline_streets = true);
            }
            Reported::AreaAdded | Reported::FilesChanged => {
                self.reload_streets();
                self.refresh();
            }
        }
    }

    /// Lets go of the offline street files.
    fn close_streets(&self) {
        if !self.fixed_streets.get() {
            self.dashboard.borrow_mut().set_street_source(None);
        }
    }

    /// Uses the given source of street names instead of the data files (the simulator does).
    pub fn set_street_source(&self, source: Box<dyn StreetSource>) {
        self.fixed_streets.set(true);
        self.dashboard.borrow_mut().set_street_source(Some(source));
        self.refresh();
    }

    /// Opens the offline street data when the user enabled it and some is present.
    fn reload_streets(&self) {
        if self.fixed_streets.get() {
            return;
        }
        let mut dashboard = self.dashboard.borrow_mut();
        let settings = dashboard.settings();
        let index = self
            .directory
            .as_ref()
            .filter(|_| settings.offline_streets)
            .and_then(|directory| {
                let blocks = directory.join("data").join("blocks");
                StreetIndex::open(&blocks, settings.offline_limits).ok()
            })
            .filter(|index| !index.is_empty());
        let source =
            index.map(|index| Box::new(StreetMatcher::new(index)) as Box<dyn StreetSource>);
        dashboard.set_street_source(source);
    }

    /// Handles a fix or a change of the location state, then updates the screen.
    pub fn on_event(&self, event: PlatformEvent) {
        match event {
            PlatformEvent::Fix(fix) => {
                let effects = self.dashboard.borrow_mut().on_fix(&fix);
                self.perform(effects);
            }
            PlatformEvent::ConfigurationChanged => {
                self.apply_language();
                self.apply_text_scale();
            }
            PlatformEvent::Status {
                status,
                settings_needed,
            } => {
                self.dashboard.borrow_mut().set_status(status);
                if let Some(window) = self.window.upgrade() {
                    window
                        .global::<Dash>()
                        .set_permission_via_settings(settings_needed);
                }
                // A status arrives whenever the app is hidden or shown again: time to save.
                self.save_distance();
            }
        }
        self.refresh();
    }

    /// Periodic tick on the same clock as the fixes; notices a lost signal.
    pub fn on_tick(&self, now_ms: u64) {
        let effects = self.dashboard.borrow_mut().on_tick(now_ms);
        self.perform(effects);
        self.ticks.set(self.ticks.get().wrapping_add(1));
        if self.ticks.get().is_multiple_of(DISTANCE_SAVE_INTERVAL) {
            self.save_distance();
        }
        self.refresh();
    }

    /// Carries out the alerts the dashboard asked for.
    fn perform(&self, effects: Effects) {
        if effects.beep {
            self.platform.play_alert_sound(&self.beep, BEEP_SAMPLE_RATE);
        }
        if effects.haptic {
            self.platform.haptic_pulse();
        }
    }

    /// Applies a change to the settings, saves them and updates everything that depends on them.
    fn change(&self, edit: impl FnOnce(&mut Settings)) {
        let mut settings = self.dashboard.borrow().settings().clone();
        let data_before = (settings.offline_streets, settings.offline_limits);
        edit(&mut settings);
        settings.sanitize();
        let data_changed = data_before != (settings.offline_streets, settings.offline_limits);
        if let Some(directory) = &self.directory {
            // A failed write only means the change is forgotten at the next start.
            let _ = settings.save(&directory.join("settings.json"));
        }
        self.dashboard.borrow_mut().set_settings(settings);
        if data_changed {
            self.reload_streets();
        }
        self.save_distance();
        self.sync_settings();
        self.refresh();
    }

    /// Writes the recorded distance when it changed, or removes it when recording is off.
    fn save_distance(&self) {
        let Some(directory) = &self.directory else {
            return;
        };
        let path = directory.join("trip.json");
        let dashboard = self.dashboard.borrow();
        if !dashboard.settings().record_distance {
            // Nothing about past trips stays on disk once the counter is turned off.
            let _ = fs::remove_file(path);
            self.saved_distance_m.set(0.0);
        } else if (dashboard.distance_m() - self.saved_distance_m.get()).abs() >= 1.0
            && settings::save_distance(&path, dashboard.distance_m()).is_ok()
        {
            self.saved_distance_m.set(dashboard.distance_m());
        }
    }

    /// Selects the translation: the forced language, else the device's, else English.
    fn apply_language(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let locales = self.platform.system_locales();
        let choice = self.dashboard.borrow().settings().language.clone();
        let language = locale::resolve(choice.as_deref(), locales.iter().map(String::as_str));
        // English is the source language of the interface: its bundle name is empty.
        let bundle = if language.tag == LANGUAGES[0].tag {
            ""
        } else {
            language.tag
        };
        let rtl = match slint::select_bundled_translation(bundle) {
            Ok(()) => language.rtl,
            Err(_) => {
                // The translation is missing from this build: stay with the source texts.
                let _ = slint::select_bundled_translation("");
                false
            }
        };
        window.global::<Prefs>().set_rtl(rtl);
        let limits = self.dashboard.borrow().settings().offline_limits;
        self.data.configure(limits, language.tag, rtl);
    }

    /// Follows the text size the user chose for the whole device.
    fn apply_text_scale(&self) {
        let scale = self.platform.text_scale();
        if let Some(window) = self.window.upgrade()
            && scale.is_finite()
        {
            // Beyond these bounds the screens stop being usable.
            window
                .global::<Theme>()
                .set_text_scale(scale.clamp(0.85, 2.0));
        }
    }

    /// Pushes the settings to the settings screen, the theme and the platform.
    fn sync_settings(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let dashboard = self.dashboard.borrow();
        let settings = dashboard.settings();
        let prefs = window.global::<Prefs>();

        prefs.set_show_street(settings.show_street_name);
        prefs.set_show_max(settings.show_max_speed);
        prefs.set_enhance(settings.enhance_accuracy);
        prefs.set_record_distance(settings.record_distance);
        prefs.set_oled(settings.oled_black);
        prefs.set_minor_ticks(settings.minor_ticks);
        prefs.set_keep_screen_on(settings.keep_screen_on);
        prefs.set_hud(settings.hud_mode);
        prefs.set_show_limit(settings.show_speed_limit);
        prefs.set_alert_visual(settings.alert_visual);
        prefs.set_alert_sound(settings.alert_sound);
        prefs.set_alert_vibration(settings.alert_vibration);
        prefs.set_offline_streets(settings.offline_streets);

        let presets = dial_presets(settings.primary_speed);
        prefs.set_first_speed(position(&SpeedUnit::ALL, &settings.primary_speed));
        prefs.set_second_speed(
            settings
                .secondary_speed
                .map_or(SpeedUnit::ALL.len() as i32, |unit| {
                    position(&SpeedUnit::ALL, &unit)
                }),
        );
        prefs.set_distance(i32::from(settings.distance_unit == DistanceUnit::Imperial));
        prefs.set_accuracy(i32::from(settings.accuracy_unit == AccuracyUnit::Feet));
        prefs.set_theme(position(&ThemeSetting::ALL, &settings.theme));
        prefs.set_accent(position(&Accent::ALL, &settings.accent));
        prefs.set_dial_max(position(presets, &settings.dial_max));
        prefs.set_dial_max_options(string_model(
            presets.iter().map(|preset| preset.to_string()),
        ));
        prefs.set_limit_source(position(&LimitSource::ALL, &settings.limit_source));
        let language = settings.language.as_deref();
        prefs.set_language(language.map_or(0, |tag| {
            1 + LANGUAGES.iter().position(|l| l.tag == tag).unwrap_or(0) as i32
        }));
        // The empty first entry stands for "System default"; the interface translates it.
        prefs.set_language_names(string_model(
            std::iter::once(String::new())
                .chain(LANGUAGES.iter().map(|l| l.native_name.to_owned())),
        ));
        prefs.set_speed_limit(i32::from(settings.speed_limit));
        prefs.set_version(env!("CARGO_PKG_VERSION").into());

        let theme = window.global::<Theme>();
        theme.set_mode(position(&ThemeSetting::ALL, &settings.theme));
        theme.set_accent(position(&Accent::ALL, &settings.accent));
        theme.set_oled(settings.oled_black);

        self.platform.set_keep_screen_on(settings.keep_screen_on);
        drop(dashboard);
        self.apply_language();
        self.apply_text_scale();
    }

    /// Pushes the current readout and dial configuration to the main screen.
    fn refresh(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let dashboard = self.dashboard.borrow();
        let (readout, settings) = (dashboard.readout(), dashboard.settings());
        let dash = window.global::<Dash>();

        dash.set_status(status(readout.status));
        dash.set_speed_text(readout.speed_text.into());
        dash.set_speed_unit(unit(readout.speed_unit.symbol()));
        dash.set_needle(readout.needle);
        dash.set_dial_max(i32::from(settings.dial_max));
        dash.set_major_step(i32::from(dial_major_step(settings.dial_max)));
        dash.set_minor_ticks(settings.minor_ticks);

        dash.set_show_max(readout.max_text.is_some());
        dash.set_max_text(readout.max_text.unwrap_or_default().into());

        dash.set_show_secondary(readout.secondary.is_some());
        if let Some((text, speed_unit)) = readout.secondary {
            dash.set_secondary_text(text.into());
            dash.set_secondary_unit(unit(speed_unit.symbol()));
        }

        dash.set_has_distance(readout.distance.is_some());
        match readout.distance {
            Some(distance) => {
                dash.set_distance_text(distance.text.into());
                dash.set_distance_unit(unit(distance.unit));
            }
            None => dash.set_distance_text(PLACEHOLDER.into()),
        }

        match readout.accuracy {
            Some(accuracy) => {
                dash.set_accuracy_text(accuracy.text.into());
                dash.set_accuracy_unit(unit(accuracy.unit));
            }
            None => dash.set_accuracy_text(PLACEHOLDER.into()),
        }

        dash.set_show_limit(readout.limit.is_some());
        if let Some(limit) = readout.limit {
            dash.set_limit_text(limit.text.into());
            // A negative position hides the mark on the dial.
            dash.set_limit_needle(limit.needle.unwrap_or(-1.0));
        }
        dash.set_over_limit(readout.over_limit);

        dash.set_show_street(settings.show_street_name);
        dash.set_street(readout.street.as_deref().unwrap_or(PLACEHOLDER).into());
    }
}

fn set_toggle(settings: &mut Settings, toggle: Toggle, on: bool) {
    let field = match toggle {
        Toggle::ShowStreet => &mut settings.show_street_name,
        Toggle::ShowMax => &mut settings.show_max_speed,
        Toggle::Enhance => &mut settings.enhance_accuracy,
        Toggle::RecordDistance => &mut settings.record_distance,
        Toggle::Oled => &mut settings.oled_black,
        Toggle::MinorTicks => &mut settings.minor_ticks,
        Toggle::KeepScreenOn => &mut settings.keep_screen_on,
        Toggle::Hud => &mut settings.hud_mode,
        Toggle::ShowLimit => &mut settings.show_speed_limit,
        Toggle::AlertVisual => &mut settings.alert_visual,
        Toggle::AlertSound => &mut settings.alert_sound,
        Toggle::AlertVibration => &mut settings.alert_vibration,
        Toggle::OfflineStreets => &mut settings.offline_streets,
    };
    *field = on;
}

/// Applies the option at position `index` of a list setting; positions follow the menus.
fn set_choice(settings: &mut Settings, choice: Choice, index: usize) {
    match choice {
        Choice::FirstSpeed => {
            if let Some(unit) = SpeedUnit::ALL.get(index) {
                settings.set_primary_speed(*unit);
            }
        }
        // The position after the last unit means "none".
        Choice::SecondSpeed => settings.secondary_speed = SpeedUnit::ALL.get(index).copied(),
        Choice::Distance => {
            settings.distance_unit = if index == 1 {
                DistanceUnit::Imperial
            } else {
                DistanceUnit::Metric
            };
        }
        Choice::Accuracy => {
            settings.accuracy_unit = if index == 1 {
                AccuracyUnit::Feet
            } else {
                AccuracyUnit::Meters
            };
        }
        Choice::Theme => {
            if let Some(theme) = ThemeSetting::ALL.get(index) {
                settings.theme = *theme;
            }
        }
        Choice::Accent => {
            if let Some(accent) = Accent::ALL.get(index) {
                settings.accent = *accent;
            }
        }
        Choice::DialMax => {
            if let Some(maximum) = dial_presets(settings.primary_speed).get(index) {
                settings.dial_max = *maximum;
            }
        }
        Choice::LimitSource => {
            if let Some(source) = LimitSource::ALL.get(index) {
                settings.limit_source = *source;
            }
        }
        // Position 0 follows the device; the others follow the list of languages.
        Choice::Language => {
            settings.language = index
                .checked_sub(1)
                .and_then(|index| LANGUAGES.get(index))
                .map(|language| language.tag.to_owned());
        }
    }
}

/// Position of `value` in a menu, as the interface wants it.
fn position<T: PartialEq>(options: &[T], value: &T) -> i32 {
    options
        .iter()
        .position(|option| option == value)
        .and_then(|index| i32::try_from(index).ok())
        .unwrap_or(0)
}

fn string_model(texts: impl Iterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        texts.map(SharedString::from).collect::<Vec<_>>(),
    ))
}

fn unit(symbol: UnitSymbol) -> Unit {
    match symbol {
        UnitSymbol::Kmh => Unit::Kmh,
        UnitSymbol::Mph => Unit::Mph,
        UnitSymbol::Ms => Unit::Ms,
        UnitSymbol::Knots => Unit::Knots,
        UnitSymbol::Meters => Unit::Meters,
        UnitSymbol::Kilometers => Unit::Kilometers,
        UnitSymbol::Feet => Unit::Feet,
        UnitSymbol::Miles => Unit::Miles,
    }
}

fn status(status: GpsStatus) -> Status {
    match status {
        GpsStatus::PermissionMissing => Status::PermissionMissing,
        GpsStatus::PreciseLocationRequired => Status::PreciseRequired,
        GpsStatus::ProviderDisabled => Status::ProviderDisabled,
        GpsStatus::Searching => Status::Searching,
        GpsStatus::Fix => Status::Fix,
    }
}
