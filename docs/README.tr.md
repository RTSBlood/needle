[English](../README.md) · [Français](README.fr.md) · [Español](README.es.md) · [Português](README.pt.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [العربية](README.ar.md) · [简体中文](README.zh-Hans.md) · [हिन्दी](README.hi.md) · [Русский](README.ru.md) · **Türkçe** · [Nederlands](README.nl.md) · [日本語](README.ja.md)

# Needle

**Android için her şeyi kendine saklayan bir GPS hız göstergesi: reklam yok, izleyici yok, telemetri yok, hesap yok. Her şey telefonunuzda olur.**

Needle, Rust ve [Slint](https://slint.dev) ile yazılmıştır ve MIT lisansı altında yayımlanır.

<p align="center">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/1.png" width="240" alt="Ana ekran">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/2.png" width="240" alt="Ayarlar">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/3.png" width="240" alt="Çevrimdışı veriler">
</p>

## Neler yapar

- Hızınızı bir kadranda ve rakamlarla, km/sa, mph, m/sn veya knot olarak, başka bir birimde ikinci bir hızla birlikte gösterir.
- En yüksek hızı, kat edilen mesafeyi (sayacı açarsanız) ve GPS doğruluğunu göz önünde tutar.
- Bulunduğunuz sokağın adını telefonda saklanan verilerden söyler. Hiçbir zaman harita çizilmez.
- Elle girdiğiniz ya da sokağa ait hız sınırının üzerine çıktığınızda sizi renk, ses ve titreşimle, seçiminize göre uyarır.
- HUD modu: yalnızca hız, aynalanmış olarak, ön camdaki yansımasından okunmak üzere.
- Açık ve koyu temalar, OLED ekranlar için saf siyah arka plan, altı vurgu rengi, dikey ve yatay kullanım.
- 13 dil konuşur; telefonun dilini ve yazı boyutunu izler.

## Gizlilik

- Konumunuz telefonun GPS'inden okunur, ekrandakileri hesaplamak için kullanılır ve unutulur. Hiçbir zaman saklanmaz ve hiçbir yere gönderilmez.
- Uygulamanın yolculuklarınız hakkında saklayabileceği tek şey mesafe sayacıdır, o da yalnızca siz açarsanız.
- Hiçbir şey günlüğe yazılmaz, arka planda hiçbir şey çalışmaz ve Android'in bulut yedeklemesi uygulama için kapalıdır.
- İzinler: konum ve tek bir amaç için İnternet erişimi: istediğiniz çevrimdışı sokak verilerini bu projenin GitHub'daki sürümlerinden indirmek. Her web sitesi gibi GitHub da o sırada IP adresinizi görür; sizinle veya konumunuzla ilgili hiçbir şey gönderilmez.
- Uygulamanın ikinci bir çeşidi olan `offline`, ne İnternet iznine ne de herhangi bir ağ koduna sahiptir.

## Çevrimdışı sokak adları

Sokak adları ve hız sınırları [OpenStreetMap](https://www.openstreetmap.org/copyright) verilerinden gelir. Uygulamada istediğiniz bölgeleri seçersiniz (bir kıta, bir ülke, bir bölge veya bir il) ve uygulama onları bir kez indirir; örtüşen bölgeler dosyalarını paylaşır. Veriler © OpenStreetMap katkıda bulunanları, Open Database License altındadır. [tools/README.md](../tools/README.md) bunların nasıl üretilip yayımlandığını anlatır.

## Nasıl edinilir

APK'yı bu deponun son sürümünden indirin veya kendiniz derleyin. Bu komut uygulamayı bir bilgisayarda, GPS yerine benzetilmiş bir sürüşle çalıştırır:

```sh
cargo run -p needle-app
```

Android APK'larını derlemek için, Android SDK, NDK, JDK 21, Gradle ve `cargo-ndk` kuruluyken:

```sh
gradle -p app/android :app:assembleFullRelease :app:assembleOfflineRelease
```

[CONTRIBUTING.md](../CONTRIBUTING.md) tam sürümleri verir, imzalamayı açıklar ve bir dilin nasıl ekleneceğini anlatır.

## Nasıl yapılandırıldı

- `core/`: mantık; Android'den bağımsızdır ve her bilgisayarda test edilir (birimler, filtreleme, mesafe, sokak arama, çevrimdışı veriler).
- `app/`: Slint arayüzü, çevirileri, Android'e uzanan küçük köprü ve masaüstü simülatörü.
- `tools/`: çevrimdışı verilerin üreticisi.

Her bağımlılığın orada olmasının bir nedeni var:

| Crate | Neden |
|---|---|
| `slint`, `slint-build` | Kullanıcı arayüzü ve derleyicisi. |
| `jni` | Slint'in kapsamadığı Android hizmetlerini çağırır: konum, izin, ses, titreşim, dil. |
| `serde`, `serde_json` | Ayarlar ve indirilebilir bölgelerin listesi JSON biçimindedir. |
| `memmap2` | Sokak verilerini dosyaların tamamını yüklemeden diskten okur. |
| `ruzstd` | Sokak verilerini saf Rust ile açar. |
| `sha2` | İndirilen dosyanın yayımlanan dosya olduğunu doğrular. |
| `ureq`, `rustls` | GitHub'dan HTTPS indirmeleri; `offline` çeşidinde yoktur. |
| `i-slint-backend-testing`, `png` | Simülatör ve testler için ekranları görüntüye dönüştürür; uygulamada asla yer almaz. |
| `osmpbf`, `rayon`, `zstd` | OpenStreetMap dökümlerini okur ve verileri sıkıştırır, yalnızca üreticide. |

## Lisans

Kod [MIT lisansı](../LICENSE) altındadır. Uygulamanın yapıldığı bileşenler, başta Slint olmak üzere, [THIRD_PARTY_LICENSES.md](../THIRD_PARTY_LICENSES.md) dosyasında listelenir. Sokak verileri Open Database License altındadır.

---

Claude Fable 5.2 modeliyle geliştirildi (en yüksek çaba, ultracode).
