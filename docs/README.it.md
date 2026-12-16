[English](../README.md) · [Français](README.fr.md) · [Español](README.es.md) · [Português](README.pt.md) · [Deutsch](README.de.md) · **Italiano** · [العربية](README.ar.md) · [简体中文](README.zh-Hans.md) · [हिन्दी](README.hi.md) · [Русский](README.ru.md) · [Türkçe](README.tr.md) · [Nederlands](README.nl.md) · [日本語](README.ja.md)

# Needle

**Un tachimetro GPS per Android che tiene tutto per sé: niente pubblicità, niente tracker, niente telemetria, niente account. Tutto avviene sul tuo telefono.**

Needle è scritto in Rust con [Slint](https://slint.dev) e rilasciato con licenza MIT.

<p align="center">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/1.png" width="240" alt="Schermata principale">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/2.png" width="240" alt="Impostazioni">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/3.png" width="240" alt="Dati offline">
</p>

## Che cosa fa

- Mostra la tua velocità su un quadrante e in cifre, in km/h, mph, m/s o nodi, con una seconda velocità in un'altra unità.
- Tiene sott'occhio la velocità massima, la distanza percorsa (se attivi il contatore) e la precisione del GPS.
- Indica il nome della via in cui ti trovi, da dati salvati sul telefono. Nessuna mappa viene mai disegnata.
- Ti avvisa oltre un limite di velocità, inserito a mano o proprio della via, con colore, suono e vibrazione, a tua scelta.
- Modalità HUD: la sola velocità, specchiata, da leggere nel riflesso sul parabrezza.
- Temi chiaro e scuro, sfondo nero puro per schermi OLED, sei colori d'accento, verticale e orizzontale.
- Parla 13 lingue e segue la lingua e la dimensione del testo del telefono.

## Privacy

- La tua posizione viene letta dal GPS del telefono, usata per calcolare ciò che appare sullo schermo e dimenticata. Non viene mai salvata né inviata da nessuna parte.
- L'unica cosa che l'app può conservare dei tuoi viaggi è il contatore della distanza, e solo se lo attivi.
- Niente viene registrato nei log, niente gira in background e il backup nel cloud di Android è disattivato per l'app.
- Autorizzazioni: posizione, e accesso a Internet per un solo scopo: scaricare i dati stradali offline che richiedi, dalle release di questo progetto su GitHub. Come ogni sito web, GitHub vede allora il tuo indirizzo IP; nulla su di te o sulla tua posizione viene inviato.
- Una seconda variante dell'app, `offline`, non ha l'autorizzazione Internet né alcun codice di rete.

## Nomi delle vie offline

I nomi delle vie e i limiti di velocità provengono da [OpenStreetMap](https://www.openstreetmap.org/copyright). Nell'app scegli le aree che vuoi (un continente, un paese, una regione o una provincia) e le scarica una volta sola; le aree che si sovrappongono condividono i file. I dati sono © i contributori di OpenStreetMap, con licenza Open Database License. [tools/README.md](../tools/README.md) descrive come vengono prodotti e pubblicati.

## Come ottenerlo

Scarica l'APK dell'ultima release di questo repository, oppure compilalo da te. Questo comando esegue l'app su un computer, con un viaggio simulato al posto del GPS:

```sh
cargo run -p needle-app
```

Per compilare gli APK Android, con l'SDK Android, l'NDK, il JDK 21, Gradle e `cargo-ndk` installati:

```sh
gradle -p app/android :app:assembleFullRelease :app:assembleOfflineRelease
```

[CONTRIBUTING.md](../CONTRIBUTING.md) indica le versioni esatte, spiega la firma e dice come aggiungere una lingua.

## Com'è costruito

- `core/`: la logica, indipendente da Android e testata su qualsiasi computer (unità, filtraggio, distanza, ricerca della via, dati offline).
- `app/`: l'interfaccia Slint, le sue traduzioni, il piccolo ponte verso Android e il simulatore desktop.
- `tools/`: il generatore dei dati offline.

Ogni dipendenza ha un motivo per esserci:

| Crate | Perché |
|---|---|
| `slint`, `slint-build` | L'interfaccia utente e il suo compilatore. |
| `jni` | Chiama i servizi Android che Slint non copre: posizione, autorizzazione, suono, vibrazione, lingua. |
| `serde`, `serde_json` | Le impostazioni e l'elenco delle aree scaricabili sono in JSON. |
| `memmap2` | Legge i dati stradali dal disco senza caricare file interi. |
| `ruzstd` | Decomprime i dati stradali, in puro Rust. |
| `sha2` | Verifica che un file scaricato sia quello pubblicato. |
| `ureq`, `rustls` | Download HTTPS da GitHub; assenti dalla variante `offline`. |
| `i-slint-backend-testing`, `png` | Trasformano le schermate in immagini, per il simulatore e i test; mai nell'app. |
| `osmpbf`, `rayon`, `zstd` | Leggono gli estratti di OpenStreetMap e comprimono i dati, solo nel generatore. |

## Licenza

Il codice è sotto [licenza MIT](../LICENSE). I componenti con cui l'app è costruita, Slint per primo, sono elencati in [THIRD_PARTY_LICENSES.md](../THIRD_PARTY_LICENSES.md). I dati stradali sono sotto Open Database License.

---

Sviluppata con il modello Claude Fable 5.2 (impegno massimo, ultracode).
