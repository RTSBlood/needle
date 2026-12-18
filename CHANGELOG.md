# Changelog

All notable changes to this project are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.4] - 2026-12-18

### Changed

- Offline data: in Japanese, the names that start with a Chinese character are in the order of
  the Japanese standard for these characters, which follows their usual reading.

## [0.1.3] - 2026-12-18

### Changed

- Offline data: in Chinese, the lists of areas are in the order of the readings of the
  characters in Latin letters (pinyin), which is the order of Chinese dictionaries.

## [0.1.2] - 2026-12-18

### Fixed

- Offline data: the lists of areas follow the alphabet of the language of the app. Accents and
  capital letters no longer send a name after the others ("Éthiopie" stands with the names in
  E), Turkish and Spanish keep the letters of their alphabets at their place, and the names in
  the script of the language come before those left in Latin letters. Chinese characters are
  still in the order of their codes.
- Offline data: the search finds more names typed without their accents, such as "İstanbul"
  typed "istanbul".

## [0.1.1] - 2026-12-17

### Changed

- Offline data: an area that came with a larger one can be deleted on its own. The larger area
  is then replaced, in the list of what is on the device, by its other parts, which stay
  there. An area downloaded piece by piece can be deleted in one go, and an area downloaded
  both on its own and as part of a larger one is listed once.

## [0.1.0] - 2026-12-16

### Added

- Main screen: a dial with an animated needle, the speed in figures, a second speed, the
  maximum speed of the session, the travelled distance and the GPS accuracy, in portrait and
  in landscape.
- Units: km/h, mph, m/s and knots for speeds; metres and kilometres or feet and miles for
  distances.
- Speed limit: a limit typed by hand or the limit of the current street, with a visual alert,
  a sound and a vibration that can each be turned off.
- Offline street names and speed limits from OpenStreetMap, downloaded area by area and only
  when the user asks, with a screen to choose, update and delete areas.
- A variant of the app without network access.
- Head-up display mode: the speed alone, mirrored, on a black background.
- Light, dark and system themes, a pure black background for OLED screens and six accent
  colours.
- Thirteen languages, following the language of the device or chosen in the settings.
- Text that follows the size set for the whole device.
- A desktop simulator with a scripted drive, to run and capture the app without a phone.
- `needle-data`, the generator of the offline data, and the workflow that publishes it.
