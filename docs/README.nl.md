[English](../README.md) · [Français](README.fr.md) · [Español](README.es.md) · [Português](README.pt.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [العربية](README.ar.md) · [简体中文](README.zh-Hans.md) · [हिन्दी](README.hi.md) · [Русский](README.ru.md) · [Türkçe](README.tr.md) · **Nederlands** · [日本語](README.ja.md)

# Needle

**Een gps-snelheidsmeter voor Android die alles voor zich houdt: geen advertenties, geen trackers, geen telemetrie, geen account. Alles gebeurt op je telefoon.**

Needle is geschreven in Rust met [Slint](https://slint.dev) en uitgebracht onder de MIT-licentie.

<p align="center">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/1.png" width="240" alt="Hoofdscherm">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/2.png" width="240" alt="Instellingen">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/3.png" width="240" alt="Offline gegevens">
</p>

## Wat het doet

- Toont je snelheid op een wijzerplaat en in cijfers, in km/u, mph, m/s of knopen, met een tweede snelheid in een andere eenheid.
- Houdt de maximumsnelheid, de afgelegde afstand (als je de teller aanzet) en de gps-nauwkeurigheid in beeld.
- Noemt de straat waar je bent, uit gegevens die op de telefoon zijn opgeslagen. Er wordt nooit een kaart getekend.
- Waarschuwt je boven een snelheidslimiet, zelf ingevoerd of die van de straat, met kleur, geluid en trilling, naar keuze.
- HUD-modus: alleen de snelheid, gespiegeld, om af te lezen in de weerspiegeling op de voorruit.
- Licht en donker thema, puur zwarte achtergrond voor OLED-schermen, zes accentkleuren, staand en liggend.
- Spreekt 13 talen en volgt de taal en de tekstgrootte van de telefoon.

## Privacy

- Je positie wordt gelezen van de gps van de telefoon, gebruikt om te berekenen wat op het scherm staat, en vergeten. Ze wordt nooit opgeslagen en nergens naartoe gestuurd.
- Het enige wat de app over je ritten kan bewaren is de afstandsteller, en alleen als je die aanzet.
- Er wordt niets gelogd, er draait niets op de achtergrond en de cloudback-up van Android staat uit voor de app.
- Machtigingen: locatie, en internettoegang voor één doel: de offline straatgegevens downloaden waar je om vraagt, uit de releases van dit project op GitHub. Zoals elke website ziet GitHub dan je IP-adres; er wordt niets over jou of je positie verstuurd.
- Een tweede variant van de app, `offline`, heeft geen internetmachtiging en helemaal geen netwerkcode.

## Offline straatnamen

Straatnamen en snelheidslimieten komen van [OpenStreetMap](https://www.openstreetmap.org/copyright). In de app kies je de gebieden die je wilt (een continent, een land, een regio of een district) en de app downloadt ze één keer; gebieden die elkaar overlappen delen hun bestanden. De gegevens zijn © OpenStreetMap-bijdragers, onder de Open Database License. [tools/README.md](../tools/README.md) beschrijft hoe ze worden gemaakt en gepubliceerd.

## Hoe je het krijgt

Download de APK van de nieuwste release van deze repository, of bouw hem zelf. Dit commando draait de app op een computer, met een gesimuleerde rit in plaats van gps:

```sh
cargo run -p needle-app
```

Om de Android-APK's te bouwen, met de Android SDK, de NDK, JDK 21, Gradle en `cargo-ndk` geïnstalleerd:

```sh
gradle -p app/android :app:assembleFullRelease :app:assembleOfflineRelease
```

[CONTRIBUTING.md](../CONTRIBUTING.md) geeft de exacte versies, legt het ondertekenen uit en zegt hoe je een taal toevoegt.

## Hoe het is opgebouwd

- `core/`: de logica, onafhankelijk van Android en getest op elke computer (eenheden, filtering, afstand, straat opzoeken, offline gegevens).
- `app/`: de Slint-interface, de vertalingen, de kleine brug naar Android en de desktopsimulator.
- `tools/`: de generator van de offline gegevens.

Elke afhankelijkheid heeft een reden om er te zijn:

| Crate | Waarom |
|---|---|
| `slint`, `slint-build` | De gebruikersinterface en de compiler ervan. |
| `jni` | Roept de Android-diensten aan die Slint niet dekt: locatie, machtiging, geluid, trilling, taal. |
| `serde`, `serde_json` | De instellingen en de lijst met te downloaden gebieden zijn JSON. |
| `memmap2` | Leest straatgegevens van schijf zonder hele bestanden te laden. |
| `ruzstd` | Pakt de straatgegevens uit, in pure Rust. |
| `sha2` | Controleert of een gedownload bestand het gepubliceerde bestand is. |
| `ureq`, `rustls` | HTTPS-downloads van GitHub; niet aanwezig in de variant `offline`. |
| `i-slint-backend-testing`, `png` | Zetten schermen om in afbeeldingen, voor de simulator en de tests; nooit in de app. |
| `osmpbf`, `rayon`, `zstd` | Lezen OpenStreetMap-extracten en comprimeren de gegevens, alleen in de generator. |

## Licentie

De code valt onder de [MIT-licentie](../LICENSE). De componenten waarmee de app is gebouwd, Slint voorop, staan in [THIRD_PARTY_LICENSES.md](../THIRD_PARTY_LICENSES.md). De straatgegevens vallen onder de Open Database License.

---

Ontwikkeld met het model Claude Fable 5.2 (maximale inspanning, ultracode).
