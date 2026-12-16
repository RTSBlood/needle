# Contributing

Thank you for helping. Everything in this repository is written in English: code, comments,
documentation, commit messages and the source texts of the interface. Other languages are
translations.

## What Needle will not do

Needle is a speedometer that keeps to itself. A change is not accepted if it:

- adds advertising, analytics, crash reporting, an account or any library of that kind;
- adds an Android permission, or uses Google Play Services;
- opens a network connection for anything else than downloading the offline data its user
  asked for, from the releases of this repository;
- writes a position, a street name or anything about the user to a log or to storage (the
  travelled distance, when its counter is on, is the only measurement kept);
- starts something in the background.

Nothing personal belongs in the repository either: no real names, e-mail addresses, local
paths, machine names, real positions or journeys, in code, tests, documentation or pictures.
Screenshots come from the simulator, whose streets are fictional.

## Layout

- `core/` holds the logic and knows nothing of Android: units, filtering, distance, street
  lookup, the offline data format and its downloads. It is tested on any computer.
- `app/` holds the Slint interface (`app/ui/`), its translations (`app/lang/`), the glue to
  Android (`app/src/android.rs` and `app/android/`) and the desktop simulator.
- `tools/` holds `needle-data`, the generator of the offline data; see its
  [README](tools/README.md).

## Running it on a computer

```sh
cargo run -p needle-app
```

opens the simulator: the real interface, fed by a scripted drive through fictional streets.
It can also render a screen to a picture without opening a window, which is how the
screenshots of the documentation are made:

```sh
cargo run -p needle-app -- --screenshot dashboard.png --lang fr --limit
```

`app/src/main.rs` lists the options. The three pictures of the README are also those of the
app's store listing and live in one place,
`app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/`.

## Before a commit

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p needle-app -p needle-core --no-default-features --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo audit
```

The second clippy line checks the variant without network access. `cargo deny` and
`cargo audit` are installed with `cargo install cargo-deny cargo-audit`; `deny.toml` holds
the licences this project accepts. A new dependency needs a reason, given in the table of
the [README](README.md), and a line in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md),
which says how its table is produced.

Keep commits small, with a message that says what changes and why.

## Building the Android app

You need:

- the Android SDK with platform 36 and build tools 36.0.0;
- the Android NDK 30.0.16248370 (the prebuilt Skia library does not link with older ones);
- JDK 21 and Gradle 9.9.3 (the repository carries no Gradle wrapper, to stay free of binaries);
- the Rust targets and `cargo-ndk`:

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk
```

Then, with `ANDROID_HOME` and `JAVA_HOME` set:

```sh
gradle -p app/android :app:assembleFullDebug -Pneedle.abis=x86_64
gradle -p app/android :app:assembleFullRelease :app:assembleOfflineRelease
```

The first line builds a debug APK for an emulator. The second builds the two variants for
publication: `full` can download offline data, `offline` has neither the networking code nor
the `INTERNET` permission. The APKs land in `app/android/app/build/outputs/apk/`;
`:app:bundleFullRelease` makes an Android App Bundle instead.

Release builds hold the `arm64-v8a` library only. `-Pneedle.abis=arm64-v8a,armeabi-v7a` adds
32-bit ARM, for which Skia has to be compiled from source: that needs a Linux host with
clang, ninja and python.

Always build what you publish through Gradle: its task removes the paths of the building
machine from the library, which would otherwise carry the name of its user.

### Signing

A release APK is signed when a keystore is configured, either with environment variables or
in an untracked `app/android/keystore.properties` file with the same names:

```properties
NEEDLE_KEYSTORE_FILE=/path/to/release.keystore
NEEDLE_KEYSTORE_PASSWORD=...
NEEDLE_KEY_ALIAS=...
NEEDLE_KEY_PASSWORD=...
```

Without one, the build produces an unsigned APK. Keystores and passwords never go into the
repository. The release workflow reads them from the secrets of the repository:
`NEEDLE_KEYSTORE_BASE64` (the keystore file, encoded with `base64`), `NEEDLE_KEYSTORE_PASSWORD`,
`NEEDLE_KEY_ALIAS` and `NEEDLE_KEY_PASSWORD`.

## Translations

The texts of the interface are written in English in the `.slint` files, inside `@tr("...")`.
Their translations are gettext catalogues, `app/lang/<language>/LC_MESSAGES/needle-app.po`,
compiled into the app.

After changing a text, refresh the template and the catalogues from the `app/` directory:

```sh
cargo install slint-tr-extractor
slint-tr-extractor -d needle-app --package-name needle-app --package-version "" -o lang/needle-app.pot ui/*.slint
msgmerge --update --no-fuzzy-matching lang/fr/LC_MESSAGES/needle-app.po lang/needle-app.pot
```

Run `msgmerge` for every language, then translate the entries it added. Keep the `{}`
placeholders, in the same order. The references in the catalogues (`#: ui/...`) use forward
slashes.

### Adding a language

1. Create `app/lang/<language>/LC_MESSAGES/needle-app.po` from the template and translate it.
2. Add the language to `LANGUAGES` in `core/src/locale.rs`, with its name in that language
   and whether it is written from right to left.
3. Translate the README to `docs/README.<language>.md` and add the language to the bar of
   links at the top of every README. The READMEs say the same thing in every language.
4. Look at the result: `cargo run -p needle-app -- --screenshot settings.png --settings --lang <language>`.

## Offline data

The street data and the way it is published are described in [tools/README.md](tools/README.md).

## Releases

1. Set the version in `Cargo.toml` and, in `app/android/app/build.gradle.kts`, `versionName`
   and a larger `versionCode`.
2. In [CHANGELOG.md](CHANGELOG.md), move what is under "Unreleased" to a heading for the
   version.
3. Add `app/android/app/src/main/fastlane/metadata/android/en-US/changelogs/<versionCode>.txt`,
   a few lines for the store listing.
4. Tag the commit `v<version>` and push the tag: the release workflow builds the signed APKs
   of both variants and attaches them to a release.

`docs/fdroid/` holds the draft of the build recipe for F-Droid.
