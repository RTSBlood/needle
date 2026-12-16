//! Android services, through JNI and the small Java bridge (`MainActivity.java`).
//!
//! Nothing in this module logs: a log line could carry a position.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Instant;

use jni::objects::{JClass, JObject, JString};
use jni::refs::Global;
use jni::strings::JNIStr;
use jni::sys::{jdouble, jfloat, jint, jobject};
use jni::{Env, JValue, JavaVM, NativeMethod, jni_sig, jni_str, native_method};
use needle_core::fix::{GpsFix, GpsStatus};
use needle_core::packages::Transport;
use slint::android::AndroidApp;

use crate::platform::{EventHandler, Platform, PlatformEvent};

thread_local! {
    /// The receiver of platform events; it lives on the UI thread.
    static HANDLER: RefCell<Option<EventHandler>> = const { RefCell::new(None) };
}

/// Why a call into the Java bridge cannot fail: its methods ship in the same APK.
const BRIDGE: &str = "the Java bridge methods are part of the APK";

/// Start of the monotonic clock that stamps the fixes.
static CLOCK_START: OnceLock<Instant> = OnceLock::new();

fn now_ms() -> u64 {
    let elapsed = CLOCK_START.get_or_init(Instant::now).elapsed();
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}

/// Hands an event over from a Java thread to the UI thread.
fn post(event: PlatformEvent) {
    // Posting only fails while the event loop shuts down, when the event no longer matters.
    let _ = slint::invoke_from_event_loop(move || {
        HANDLER.with_borrow(|handler| {
            if let Some(handler) = handler {
                handler(event);
            }
        });
    });
}

/// `MainActivity.nativeOnLocation`, called on the Java main thread for every GPS fix.
#[allow(
    deprecated,
    reason = "jni's native_method! expands to a deprecated atomic call"
)]
const ON_LOCATION: NativeMethod = native_method! {
    static fn native_on_location(
        latitude: jdouble,
        longitude: jdouble,
        speed: jfloat,
        bearing: jfloat,
        accuracy: jfloat,
    ),
};

/// `MainActivity.nativeOnStatus`, called on the Java main thread when the location state changes.
#[allow(
    deprecated,
    reason = "jni's native_method! expands to a deprecated atomic call"
)]
const ON_STATUS: NativeMethod = native_method! {
    static fn native_on_status(status: jint),
};

/// `MainActivity.nativeOnConfigurationChanged`, called on the Java main thread when the
/// device's language list or text size changes.
#[allow(
    deprecated,
    reason = "jni's native_method! expands to a deprecated atomic call"
)]
const ON_CONFIGURATION_CHANGED: NativeMethod = native_method! {
    static fn native_on_configuration_changed(),
};

fn native_on_configuration_changed<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
) -> jni::errors::Result<()> {
    post(PlatformEvent::ConfigurationChanged);
    Ok(())
}

/// Values the receiver did not provide arrive as NaN.
fn native_on_location<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    latitude: jdouble,
    longitude: jdouble,
    speed: jfloat,
    bearing: jfloat,
    accuracy: jfloat,
) -> jni::errors::Result<()> {
    let present = |value: f32| (!value.is_nan()).then_some(value);
    post(PlatformEvent::Fix(GpsFix {
        monotonic_ms: now_ms(),
        latitude,
        longitude,
        speed_mps: present(speed),
        bearing_deg: present(bearing),
        accuracy_m: present(accuracy),
    }));
    Ok(())
}

/// The codes are defined in `MainActivity.java`.
fn native_on_status<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    status: jint,
) -> jni::errors::Result<()> {
    let (status, settings_needed) = match status {
        1 => (GpsStatus::PermissionMissing, false),
        2 => (GpsStatus::PermissionMissing, true),
        3 => (GpsStatus::PreciseLocationRequired, false),
        4 => (GpsStatus::ProviderDisabled, false),
        _ => (GpsStatus::Searching, false),
    };
    post(PlatformEvent::Status {
        status,
        settings_needed,
    });
    Ok(())
}

/// Android implementation of [`Platform`].
pub struct AndroidPlatform {
    app: AndroidApp,
}

impl AndroidPlatform {
    /// Binds the native callbacks of the Java bridge.
    pub fn new(app: AndroidApp) -> jni::errors::Result<Self> {
        CLOCK_START.get_or_init(Instant::now);
        let platform = Self { app };
        platform.with_activity(|env, activity| {
            // The class comes from the instance: a lookup by name would fail on this thread,
            // which only knows the system class loader. The library is loaded by NativeActivity,
            // so the JVM cannot find the native methods by symbol name either.
            let class = env.get_object_class(activity)?;
            // SAFETY: these methods are declared `private static native` with exactly these
            // signatures in MainActivity.java.
            unsafe {
                env.register_native_methods(
                    &class,
                    &[ON_LOCATION, ON_STATUS, ON_CONFIGURATION_CHANGED],
                )
            }
        })?;
        Ok(platform)
    }

    /// Runs `action` with a JNI environment and the Java activity.
    fn with_activity<T>(
        &self,
        action: impl FnOnce(&mut Env<'_>, &JObject<'_>) -> jni::errors::Result<T>,
    ) -> jni::errors::Result<T> {
        // SAFETY: android-activity hands out the process-wide JavaVM pointer.
        let vm = unsafe { JavaVM::from_raw(self.app.vm_as_ptr().cast()) };
        let activity = self.app.activity_as_ptr() as jobject;
        vm.attach_current_thread(|env| {
            // SAFETY: this is a global reference that android-activity keeps for the whole
            // lifetime of the app.
            let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&activity)? };
            action(env, &activity)
        })
    }

    /// Calls a `void` method without arguments on the Java activity.
    fn call(&self, method: &JNIStr) {
        self.with_activity(|env, activity| {
            env.call_method(activity, method, jni_sig!(() -> void), &[])?;
            Ok(())
        })
        .expect(BRIDGE);
    }

    /// Calls a `void` method taking one boolean on the Java activity.
    fn call_with_flag(&self, method: &JNIStr, flag: bool) {
        self.with_activity(|env, activity| {
            let arguments = [JValue::Bool(flag)];
            env.call_method(
                activity,
                method,
                jni_sig!((flag: jboolean) -> void),
                &arguments,
            )?;
            Ok(())
        })
        .expect(BRIDGE);
    }
}

impl Platform for AndroidPlatform {
    fn set_event_handler(&self, handler: EventHandler) {
        HANDLER.set(Some(handler));
    }

    fn start_location(&self) {
        self.call(jni_str!("startLocation"));
    }

    fn request_location_permission(&self) {
        self.call(jni_str!("requestLocationPermission"));
    }

    fn now_ms(&self) -> u64 {
        now_ms()
    }

    fn data_dir(&self) -> PathBuf {
        self.app
            .internal_data_path()
            .expect("Android gives every app a private files directory")
    }

    fn system_locales(&self) -> Vec<String> {
        let tags = self.with_activity(|env, activity| {
            let signature = jni_sig!(() -> java.lang.String);
            let tags = env
                .call_method(activity, jni_str!("localeTags"), signature, &[])?
                .l()?;
            Ok(env.cast_local::<JString>(tags)?.to_string())
        });
        tags.expect(BRIDGE).split(',').map(str::to_owned).collect()
    }

    fn set_keep_screen_on(&self, on: bool) {
        self.call_with_flag(jni_str!("setKeepScreenOn"), on);
    }

    fn set_light_background(&self, light: bool) {
        self.call_with_flag(jni_str!("setLightBackground"), light);
    }

    fn play_alert_sound(&self, samples: &[i16], sample_rate_hz: u32) {
        self.with_activity(|env, activity| {
            let array = env.new_short_array(samples.len())?;
            array.set_region(env, 0, samples)?;
            let rate = i32::try_from(sample_rate_hz).unwrap_or(i32::MAX);
            let arguments = [JValue::Object(&array), JValue::Int(rate)];
            let signature = jni_sig!("([SI)V");
            env.call_method(activity, jni_str!("playAlertSound"), signature, &arguments)?;
            Ok(())
        })
        .expect(BRIDGE);
    }

    fn haptic_pulse(&self) {
        self.call(jni_str!("hapticPulse"));
    }

    fn text_scale(&self) -> f32 {
        let scale = self.with_activity(|env, activity| {
            env.call_method(activity, jni_str!("textScale"), jni_sig!(() -> jfloat), &[])?
                .f()
        });
        scale.expect(BRIDGE)
    }

    fn free_bytes(&self) -> Option<u64> {
        let free = self.with_activity(|env, activity| {
            env.call_method(activity, jni_str!("freeBytes"), jni_sig!(() -> jlong), &[])?
                .j()
        });
        u64::try_from(free.expect(BRIDGE)).ok()
    }

    #[cfg(feature = "net")]
    fn transport(&self) -> Option<Box<dyn Transport + Send>> {
        Some(Box::new(needle_core::packages::HttpTransport::new()))
    }

    /// The offline variant has no networking code and no network permission.
    #[cfg(not(feature = "net"))]
    fn transport(&self) -> Option<Box<dyn Transport + Send>> {
        None
    }

    fn open_url(&self, url: &str) {
        self.with_activity(|env, activity| {
            let url = env.new_string(url)?;
            let arguments = [JValue::Object(&url)];
            let signature = jni_sig!((url: java.lang.String) -> void);
            env.call_method(activity, jni_str!("openUrl"), signature, &arguments)?;
            Ok(())
        })
        .expect(BRIDGE);
    }
}
