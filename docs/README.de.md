[English](../README.md) · [Français](README.fr.md) · [Español](README.es.md) · [Português](README.pt.md) · **Deutsch** · [Italiano](README.it.md) · [العربية](README.ar.md) · [简体中文](README.zh-Hans.md) · [हिन्दी](README.hi.md) · [Русский](README.ru.md) · [Türkçe](README.tr.md) · [Nederlands](README.nl.md) · [日本語](README.ja.md)

# Needle

**Ein GPS-Tacho für Android, der alles für sich behält: keine Werbung, keine Tracker, keine Telemetrie, kein Konto. Alles geschieht auf Ihrem Telefon.**

Needle ist in Rust mit [Slint](https://slint.dev) geschrieben und steht unter der MIT-Lizenz.

<p align="center">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/1.png" width="240" alt="Hauptbildschirm">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/2.png" width="240" alt="Einstellungen">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/3.png" width="240" alt="Offline-Daten">
</p>

## Was es kann

- Zeigt Ihre Geschwindigkeit auf einer Skala und in Ziffern, in km/h, mph, m/s oder Knoten, mit einer zweiten Geschwindigkeit in einer anderen Einheit.
- Behält die Höchstgeschwindigkeit, die zurückgelegte Strecke (wenn Sie den Zähler einschalten) und die GPS-Genauigkeit im Blick.
- Nennt die Straße, auf der Sie sich befinden, aus Daten, die auf dem Telefon gespeichert sind. Eine Karte wird nie gezeichnet.
- Warnt oberhalb eines Tempolimits, das Sie eingeben oder das für die Straße gilt, durch Farbe, Ton und Vibration, ganz nach Wahl.
- HUD-Modus: nur die Geschwindigkeit, gespiegelt, zum Ablesen in der Spiegelung der Windschutzscheibe.
- Helles und dunkles Design, rein schwarzer Hintergrund für OLED-Bildschirme, sechs Akzentfarben, Hoch- und Querformat.
- Spricht 13 Sprachen und folgt der Sprache und der Textgröße des Telefons.

## Datenschutz

- Ihre Position wird vom GPS des Telefons gelesen, zur Berechnung der Anzeige verwendet und vergessen. Sie wird nie gespeichert und nirgendwohin gesendet.
- Das Einzige, was die App über Ihre Fahrten behalten kann, ist der Streckenzähler, und nur, wenn Sie ihn einschalten.
- Es wird nichts protokolliert, nichts läuft im Hintergrund, und die Cloud-Sicherung von Android ist für die App abgeschaltet.
- Berechtigungen: Standort sowie Internetzugriff zu einem einzigen Zweck: die Offline-Straßendaten herunterzuladen, die Sie anfordern, aus den Veröffentlichungen dieses Projekts auf GitHub. Wie jede Website sieht GitHub dabei Ihre IP-Adresse; nichts über Sie oder Ihre Position wird gesendet.
- Eine zweite Variante der App, `offline`, hat weder die Internetberechtigung noch irgendeinen Netzwerkcode.

## Offline-Straßennamen

Straßennamen und Tempolimits stammen von [OpenStreetMap](https://www.openstreetmap.org/copyright). In der App wählen Sie die gewünschten Gebiete (einen Kontinent, ein Land, eine Region oder einen Bezirk), und sie lädt sie einmal herunter; Gebiete, die sich überschneiden, teilen sich ihre Dateien. Die Daten sind © OpenStreetMap-Mitwirkende und stehen unter der Open Database License. [tools/README.md](../tools/README.md) beschreibt, wie sie erzeugt und veröffentlicht werden.

## So bekommen Sie es

Laden Sie die APK der neuesten Veröffentlichung dieses Repositorys herunter oder bauen Sie sie selbst. Dieser Befehl startet die App auf einem Computer, mit einer simulierten Fahrt anstelle des GPS:

```sh
cargo run -p needle-app
```

Um die Android-APKs zu bauen, wenn das Android-SDK, das NDK, JDK 21, Gradle und `cargo-ndk` installiert sind:

```sh
gradle -p app/android :app:assembleFullRelease :app:assembleOfflineRelease
```

[CONTRIBUTING.md](../CONTRIBUTING.md) nennt die genauen Versionen, erklärt das Signieren und beschreibt, wie man eine Sprache hinzufügt.

## Wie es aufgebaut ist

- `core/`: die Logik, unabhängig von Android und auf jedem Computer getestet (Einheiten, Filterung, Strecke, Straßensuche, Offline-Daten).
- `app/`: die Slint-Oberfläche, ihre Übersetzungen, die kleine Brücke zu Android und der Desktop-Simulator.
- `tools/`: der Generator der Offline-Daten.

Jede Abhängigkeit hat einen Grund, da zu sein:

| Crate | Wozu |
|---|---|
| `slint`, `slint-build` | Die Benutzeroberfläche und ihr Compiler. |
| `jni` | Ruft die Android-Dienste auf, die Slint nicht abdeckt: Standort, Berechtigung, Ton, Vibration, Sprache. |
| `serde`, `serde_json` | Die Einstellungen und die Liste der herunterladbaren Gebiete sind JSON. |
| `memmap2` | Liest Straßendaten von der Festplatte, ohne ganze Dateien zu laden. |
| `ruzstd` | Entpackt die Straßendaten, in reinem Rust. |
| `sha2` | Prüft, ob eine heruntergeladene Datei die veröffentlichte ist. |
| `ureq`, `rustls` | HTTPS-Downloads von GitHub; in der Variante `offline` nicht enthalten. |
| `i-slint-backend-testing`, `png` | Rendern Bildschirme als Bilder, für den Simulator und die Tests; nie in der App. |
| `osmpbf`, `rayon`, `zstd` | Lesen OpenStreetMap-Auszüge und komprimieren die Daten, nur im Generator. |

## Lizenz

Der Code steht unter der [MIT-Lizenz](../LICENSE). Die Komponenten, mit denen die App gebaut ist, allen voran Slint, sind in [THIRD_PARTY_LICENSES.md](../THIRD_PARTY_LICENSES.md) aufgeführt. Die Straßendaten stehen unter der Open Database License.

---

Entwickelt mit dem Modell Claude Fable 5.2 (maximaler Aufwand, Ultracode).
