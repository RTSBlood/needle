package org.needle.speedometer;

import android.Manifest;
import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.location.Location;
import android.location.LocationListener;
import android.location.LocationManager;
import android.media.AudioAttributes;
import android.media.AudioFormat;
import android.media.AudioTrack;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Looper;
import android.provider.Settings;
import android.view.HapticFeedbackConstants;
import android.view.View;
import android.view.WindowInsetsController;
import android.view.WindowManager;

/**
 * The only Java code of the app: it gives the Rust library access to the location permission,
 * the GPS receiver, the alert sound and a few window settings. Nothing here logs or stores a position.
 *
 * <p>Methods called from Rust may run on any thread and hop to the UI thread. The native
 * callbacks are bound by the Rust library at start-up (see app/src/android.rs).
 */
public final class MainActivity extends NativeActivity implements LocationListener {
    // Status codes shared with app/src/android.rs.
    private static final int STATUS_SEARCHING = 0;
    private static final int STATUS_PERMISSION_MISSING = 1;
    private static final int STATUS_PERMISSION_BLOCKED = 2;
    private static final int STATUS_PRECISE_REQUIRED = 3;
    private static final int STATUS_PROVIDER_DISABLED = 4;

    private static final int PERMISSION_REQUEST = 1;
    private static final long UPDATE_INTERVAL_MS = 1000L;

    /** Rust asked for location updates. */
    private boolean wanted;
    /** The activity is in the foreground. */
    private boolean resumed;
    /** The GPS listener is registered. */
    private boolean listening;
    /** The system no longer shows its permission prompt; only the settings page can grant it. */
    private boolean promptBlocked;
    /** The locale list last reported to Rust. */
    private String locales = "";
    private float textScale = 1f;
    /** The alert sound, created on first use. */
    private AudioTrack alertSound;

    private static native void nativeOnLocation(
            double latitude, double longitude, float speed, float bearing, float accuracy);

    private static native void nativeOnStatus(int status);

    private static native void nativeOnConfigurationChanged();

    /** Called from Rust: start delivering GPS fixes and report the status. */
    public void startLocation() {
        runOnUiThread(() -> {
            wanted = true;
            refresh();
        });
    }

    /**
     * Called from Rust: show the system permission prompt, or the app's page in the system
     * settings when the prompt is no longer offered.
     */
    public void requestLocationPermission() {
        runOnUiThread(() -> {
            if (promptBlocked) {
                startActivity(new Intent(
                        Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                        Uri.fromParts("package", getPackageName(), null)));
            } else {
                // Android 12 and later only show the prompt when both are requested together.
                requestPermissions(
                        new String[] {
                            Manifest.permission.ACCESS_FINE_LOCATION,
                            Manifest.permission.ACCESS_COARSE_LOCATION
                        },
                        PERMISSION_REQUEST);
            }
        });
    }

    /** Called from Rust: the device's preferred locales as BCP-47 tags separated by commas. */
    public String localeTags() {
        locales = getResources().getConfiguration().getLocales().toLanguageTags();
        return locales;
    }

    /** Called from Rust: keep the screen on while the app is visible. */
    public void setKeepScreenOn(boolean on) {
        runOnUiThread(() -> {
            if (on) {
                getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            } else {
                getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            }
        });
    }

    /** Called from Rust: dark system bar icons over a light background, light ones otherwise. */
    @SuppressWarnings("deprecation")
    public void setLightBackground(boolean light) {
        runOnUiThread(() -> {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                WindowInsetsController controller = getWindow().getInsetsController();
                if (controller != null) {
                    int bars = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                            | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                    controller.setSystemBarsAppearance(light ? bars : 0, bars);
                }
            } else {
                int bars = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    bars |= View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
                }
                View decor = getWindow().getDecorView();
                int flags = decor.getSystemUiVisibility();
                decor.setSystemUiVisibility(light ? flags | bars : flags & ~bars);
            }
        });
    }

    /**
     * Called from Rust: play the alert sound, given as 16-bit mono samples. The samples are the
     * same on every call, so they are loaded once into a static audio track.
     */
    public void playAlertSound(short[] samples, int sampleRate) {
        runOnUiThread(() -> {
            try {
                if (alertSound == null) {
                    alertSound = new AudioTrack.Builder()
                            .setAudioAttributes(new AudioAttributes.Builder()
                                    .setUsage(AudioAttributes.USAGE_ASSISTANCE_NAVIGATION_GUIDANCE)
                                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                                    .build())
                            .setAudioFormat(new AudioFormat.Builder()
                                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                                    .setSampleRate(sampleRate)
                                    .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                                    .build())
                            .setTransferMode(AudioTrack.MODE_STATIC)
                            .setBufferSizeInBytes(samples.length * 2)
                            .build();
                    alertSound.write(samples, 0, samples.length);
                } else {
                    alertSound.stop();
                    alertSound.reloadStaticData();
                }
                alertSound.play();
            } catch (RuntimeException e) {
                // No usable audio output: the alert stays silent.
            }
        });
    }

    /**
     * Called from Rust: a short double pulse. Haptic feedback needs no permission, unlike the
     * vibrator service; in exchange it follows the system's touch-feedback setting.
     */
    public void hapticPulse() {
        runOnUiThread(() -> {
            View decor = getWindow().getDecorView();
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                decor.performHapticFeedback(HapticFeedbackConstants.REJECT);
            } else {
                decor.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS);
                decor.postDelayed(
                        () -> decor.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS), 250L);
            }
        });
    }

    /** Called from Rust: the text size chosen for the whole device, 1 being the usual size. */
    public float textScale() {
        textScale = getResources().getConfiguration().fontScale;
        return textScale;
    }

    /** Called from Rust: free space in the app's private storage, in bytes. */
    public long freeBytes() {
        return getFilesDir().getUsableSpace();
    }

    /** Called from Rust: open a web page in the browser. */
    public void openUrl(String url) {
        runOnUiThread(() -> {
            try {
                startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
            } catch (ActivityNotFoundException e) {
                // No browser is installed: there is nothing to open the page with.
            }
        });
    }

    @Override
    public void onConfigurationChanged(Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        // Rotations and theme changes arrive here too; only a new language list or text size
        // concerns Rust.
        String current = newConfig.getLocales().toLanguageTags();
        if (wanted && (!current.equals(locales) || newConfig.fontScale != textScale)) {
            locales = current;
            textScale = newConfig.fontScale;
            nativeOnConfigurationChanged();
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        resumed = true;
        refresh();
    }

    @Override
    protected void onDestroy() {
        if (alertSound != null) {
            alertSound.release();
            alertSound = null;
        }
        super.onDestroy();
    }

    @Override
    protected void onPause() {
        // No background tracking: the receiver is released as soon as the app is hidden.
        resumed = false;
        refresh();
        if (wanted) {
            nativeOnStatus(STATUS_SEARCHING);
        }
        super.onPause();
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] results) {
        if (requestCode == PERMISSION_REQUEST) {
            promptBlocked = !granted(Manifest.permission.ACCESS_FINE_LOCATION)
                    && !shouldShowRequestPermissionRationale(
                            Manifest.permission.ACCESS_FINE_LOCATION);
            refresh();
        }
    }

    @Override
    public void onLocationChanged(Location location) {
        nativeOnLocation(
                location.getLatitude(),
                location.getLongitude(),
                location.hasSpeed() ? location.getSpeed() : Float.NaN,
                location.hasBearing() ? location.getBearing() : Float.NaN,
                location.hasAccuracy() ? location.getAccuracy() : Float.NaN);
    }

    @Override
    public void onProviderEnabled(String provider) {
        refresh();
    }

    @Override
    public void onProviderDisabled(String provider) {
        refresh();
    }

    // Abstract before API 29, so it must exist while minSdk is 24.
    @Override
    public void onStatusChanged(String provider, int status, Bundle extras) {}

    private boolean granted(String permission) {
        return checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED;
    }

    /** Registers or removes the GPS listener as needed, then reports the status to Rust. */
    private void refresh() {
        LocationManager manager = (LocationManager) getSystemService(Context.LOCATION_SERVICE);
        boolean precise = granted(Manifest.permission.ACCESS_FINE_LOCATION);
        boolean shouldListen = wanted && resumed && precise;
        if (shouldListen && !listening) {
            // The platform GPS provider only: no Google Play Services, no network location.
            manager.requestLocationUpdates(
                    LocationManager.GPS_PROVIDER, UPDATE_INTERVAL_MS, 0f, this, Looper.getMainLooper());
        } else if (!shouldListen && listening) {
            manager.removeUpdates(this);
        }
        listening = shouldListen;
        if (!wanted || !resumed) {
            return;
        }
        if (precise) {
            promptBlocked = false;
            nativeOnStatus(manager.isProviderEnabled(LocationManager.GPS_PROVIDER)
                    ? STATUS_SEARCHING
                    : STATUS_PROVIDER_DISABLED);
        } else if (granted(Manifest.permission.ACCESS_COARSE_LOCATION)) {
            nativeOnStatus(STATUS_PRECISE_REQUIRED);
        } else {
            nativeOnStatus(promptBlocked ? STATUS_PERMISSION_BLOCKED : STATUS_PERMISSION_MISSING);
        }
    }
}
