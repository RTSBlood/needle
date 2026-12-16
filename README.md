**English** · [Français](docs/README.fr.md) · [Español](docs/README.es.md) · [Português](docs/README.pt.md) · [Deutsch](docs/README.de.md) · [Italiano](docs/README.it.md) · [العربية](docs/README.ar.md) · [简体中文](docs/README.zh-Hans.md) · [हिन्दी](docs/README.hi.md) · [Русский](docs/README.ru.md) · [Türkçe](docs/README.tr.md) · [Nederlands](docs/README.nl.md) · [日本語](docs/README.ja.md)

# Needle

**A GPS speedometer for Android that keeps to itself: no ads, no trackers, no telemetry, no account. Everything happens on your phone.**

Needle is written in Rust with [Slint](https://slint.dev) and released under the MIT license.

<p align="center">
  <img src="app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/1.png" width="240" alt="Main screen">
  <img src="app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/2.png" width="240" alt="Settings">
  <img src="app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/3.png" width="240" alt="Offline data">
</p>

## What it does

- Shows your speed on a dial and in figures, in km/h, mph, m/s or knots, with a second speed in another unit.
- Keeps the maximum speed, the distance travelled (if you turn the counter on) and the accuracy of the GPS in view.
- Names the street you are on, from data stored on the phone. No map is ever drawn.
- Warns you above a speed limit, either one you type or the limit of the street, by colour, sound and vibration, as you choose.
- Head-up display mode: the speed alone, mirrored, to be read in its reflection on the windscreen.
- Light and dark themes, a pure black background for OLED screens, six accent colours, portrait and landscape.
- Speaks 13 languages and follows the language and the text size of the phone.

## Privacy

- Your position is read from the phone's GPS, used to compute what is on screen, and forgotten. It is never stored and never sent anywhere.
- The only thing the app can keep about your journeys is the distance counter, and only if you turn it on.
- Nothing is logged, nothing runs in the background, and Android's cloud backup is switched off for the app.
- Permissions: location, and Internet access for a single purpose: downloading the offline street data you ask for, from the releases of this project on GitHub. Like any website, GitHub then sees your IP address; nothing about you or your position is sent.
- A second variant of the app, `offline`, has no Internet permission and no networking code at all.

## Offline street names

Street names and speed limits come from [OpenStreetMap](https://www.openstreetmap.org/copyright). In the app you choose the areas you want (a continent, a country, a region or a district) and it downloads them once; areas that overlap share their files. The data is © OpenStreetMap contributors, under the Open Database License. [tools/README.md](tools/README.md) describes how it is produced and published.

## Getting it

Download the APK from the latest release of this repository, or build it yourself. This command runs the app on a computer, with a simulated drive instead of a GPS:

```sh
cargo run -p needle-app
```

To build the Android APKs, with the Android SDK, the NDK, JDK 21, Gradle and `cargo-ndk` installed:

```sh
gradle -p app/android :app:assembleFullRelease :app:assembleOfflineRelease
```

[CONTRIBUTING.md](CONTRIBUTING.md) gives the exact versions, explains signing and says how to add a language.

## How it is built

- `core/`: the logic, independent of Android and tested on any computer (units, filtering, distance, street lookup, offline data).
- `app/`: the Slint interface, its translations, the small bridge to Android and the desktop simulator.
- `tools/`: the generator of the offline data.

Every dependency has a reason to be there:

| Crate | Why |
|---|---|
| `slint`, `slint-build` | The user interface and its compiler. |
| `jni` | Calls the Android services Slint does not cover: location, permission, sound, vibration, language. |
| `serde`, `serde_json` | Settings and the list of downloadable areas are JSON. |
| `memmap2` | Reads street data from disk without loading whole files. |
| `ruzstd` | Decompresses street data, in pure Rust. |
| `sha2` | Checks that a downloaded file is the published one. |
| `ureq`, `rustls` | HTTPS downloads from GitHub; left out of the `offline` variant. |
| `i-slint-backend-testing`, `png` | Render screens to pictures, for the simulator and the tests; never in the app. |
| `osmpbf`, `rayon`, `zstd` | Read OpenStreetMap extracts and compress the data, in the generator only. |

## License

The code is under the [MIT license](LICENSE). The components the app is built with, Slint first among them, are listed in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md). The street data is under the Open Database License.

---

Developed with the Claude Fable 5.2 model (max effort, ultracode).
