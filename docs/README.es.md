[English](../README.md) · [Français](README.fr.md) · **Español** · [Português](README.pt.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [العربية](README.ar.md) · [简体中文](README.zh-Hans.md) · [हिन्दी](README.hi.md) · [Русский](README.ru.md) · [Türkçe](README.tr.md) · [Nederlands](README.nl.md) · [日本語](README.ja.md)

# Needle

**Un velocímetro GPS para Android que se guarda todo para sí: sin anuncios, sin rastreadores, sin telemetría, sin cuenta. Todo ocurre en tu teléfono.**

Needle está escrito en Rust con [Slint](https://slint.dev) y se publica bajo la licencia MIT.

<p align="center">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/1.png" width="240" alt="Pantalla principal">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/2.png" width="240" alt="Ajustes">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/3.png" width="240" alt="Datos sin conexión">
</p>

## Qué hace

- Muestra tu velocidad en un dial y en cifras, en km/h, mph, m/s o nudos, con una segunda velocidad en otra unidad.
- Mantiene a la vista la velocidad máxima, la distancia recorrida (si activas el contador) y la precisión del GPS.
- Nombra la calle en la que estás, a partir de datos guardados en el teléfono. Nunca se dibuja ningún mapa.
- Te avisa por encima de un límite de velocidad, escrito a mano o propio de la calle, con color, sonido y vibración, a tu elección.
- Modo HUD: solo la velocidad, en espejo, para leerla reflejada en el parabrisas.
- Temas claro y oscuro, fondo negro puro para pantallas OLED, seis colores de acento, vertical y horizontal.
- Habla 13 idiomas y sigue el idioma y el tamaño de texto del teléfono.

## Privacidad

- Tu posición se lee del GPS del teléfono, se usa para calcular lo que hay en pantalla y se olvida. Nunca se guarda ni se envía a ninguna parte.
- Lo único que la aplicación puede conservar de tus trayectos es el contador de distancia, y solo si lo activas.
- No se registra nada, nada se ejecuta en segundo plano y la copia de seguridad en la nube de Android está desactivada para la aplicación.
- Permisos: ubicación, y acceso a Internet con un único fin: descargar los datos de calles sin conexión que pidas, desde las publicaciones de este proyecto en GitHub. Como cualquier sitio web, GitHub ve entonces tu dirección IP; no se envía nada sobre ti ni sobre tu posición.
- Una segunda variante de la aplicación, `offline`, no tiene permiso de Internet ni código de red alguno.

## Nombres de calles sin conexión

Los nombres de las calles y los límites de velocidad proceden de [OpenStreetMap](https://www.openstreetmap.org/copyright). En la aplicación eliges las zonas que quieres (un continente, un país, una región o una provincia) y las descarga una sola vez; las zonas que se solapan comparten sus archivos. Los datos son © colaboradores de OpenStreetMap, bajo la Open Database License. [tools/README.md](../tools/README.md) describe cómo se producen y se publican.

## Cómo conseguirlo

Descarga el APK de la última publicación de este repositorio o compílalo tú mismo. Este comando ejecuta la aplicación en un ordenador, con un trayecto simulado en lugar del GPS:

```sh
cargo run -p needle-app
```

Para compilar los APK de Android, con el SDK de Android, el NDK, el JDK 21, Gradle y `cargo-ndk` instalados:

```sh
gradle -p app/android :app:assembleFullRelease :app:assembleOfflineRelease
```

[CONTRIBUTING.md](../CONTRIBUTING.md) indica las versiones exactas, explica la firma y cuenta cómo añadir un idioma.

## Cómo está hecho

- `core/`: la lógica, independiente de Android y probada en cualquier ordenador (unidades, filtrado, distancia, búsqueda de calle, datos sin conexión).
- `app/`: la interfaz Slint, sus traducciones, el pequeño puente hacia Android y el simulador de escritorio.
- `tools/`: el generador de los datos sin conexión.

Cada dependencia tiene una razón para estar ahí:

| Crate | Por qué |
|---|---|
| `slint`, `slint-build` | La interfaz de usuario y su compilador. |
| `jni` | Llama a los servicios de Android que Slint no cubre: ubicación, permiso, sonido, vibración, idioma. |
| `serde`, `serde_json` | Los ajustes y la lista de zonas descargables están en JSON. |
| `memmap2` | Lee los datos de calles del disco sin cargar archivos enteros. |
| `ruzstd` | Descomprime los datos de calles, en Rust puro. |
| `sha2` | Comprueba que un archivo descargado es el que se publicó. |
| `ureq`, `rustls` | Descargas HTTPS desde GitHub; ausentes de la variante `offline`. |
| `i-slint-backend-testing`, `png` | Convierten pantallas en imágenes, para el simulador y las pruebas; nunca en la aplicación. |
| `osmpbf`, `rayon`, `zstd` | Leen los extractos de OpenStreetMap y comprimen los datos, solo en el generador. |

## Licencia

El código está bajo la [licencia MIT](../LICENSE). Los componentes con los que se construye la aplicación, con Slint a la cabeza, figuran en [THIRD_PARTY_LICENSES.md](../THIRD_PARTY_LICENSES.md). Los datos de calles están bajo la Open Database License.

---

Desarrollada con el modelo Claude Fable 5.2 (esfuerzo máximo, ultracode).
