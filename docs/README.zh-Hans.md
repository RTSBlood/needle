[English](../README.md) · [Français](README.fr.md) · [Español](README.es.md) · [Português](README.pt.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [العربية](README.ar.md) · **简体中文** · [हिन्दी](README.hi.md) · [Русский](README.ru.md) · [Türkçe](README.tr.md) · [Nederlands](README.nl.md) · [日本語](README.ja.md)

# Needle

**一款只为你自己服务的 Android GPS 速度表：没有广告，没有跟踪器，没有遥测，无需账号。一切都在你的手机上完成。**

Needle 使用 Rust 和 [Slint](https://slint.dev) 编写，以 MIT 许可证发布。

<p align="center">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/1.png" width="240" alt="主屏幕">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/2.png" width="240" alt="设置">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/3.png" width="240" alt="离线数据">
</p>

## 功能

- 在表盘上并以数字显示速度，单位可选 km/h、mph、m/s 或节，并可用另一种单位显示第二速度。
- 随时显示最高速度、行驶距离（需开启计数器）和 GPS 精度。
- 根据存储在手机上的数据显示你所在街道的名称。从不绘制任何地图。
- 超过限速时提醒你，限速可以手动输入，也可以取自街道数据；提醒方式可选颜色、声音和振动。
- HUD 模式：只显示镜像的速度，供你在挡风玻璃的反射中读取。
- 浅色和深色主题、适合 OLED 屏幕的纯黑背景、六种强调色，支持竖屏和横屏。
- 支持 13 种语言，并跟随手机的语言和文字大小。

## 隐私

- 你的位置从手机 GPS 读取，用来计算屏幕上显示的内容，随后即被丢弃。它从不被保存，也从不发送到任何地方。
- 应用唯一能保留的行程信息是距离计数器，而且只有在你开启它时才会保留。
- 不写任何日志，不在后台运行任何东西，并且已为本应用关闭 Android 的云备份。
- 权限：位置，以及仅用于一个目的的互联网访问：从本项目在 GitHub 上的发布中下载你要求的离线街道数据。与任何网站一样，GitHub 此时会看到你的 IP 地址；不会发送任何关于你或你位置的信息。
- 应用的第二个版本 `offline` 没有互联网权限，也不含任何网络代码。

## 离线街道名称

街道名称和限速来自 [OpenStreetMap](https://www.openstreetmap.org/copyright)。你在应用中选择想要的区域（大洲、国家、地区或更小的行政区），应用只下载一次；相互重叠的区域共用文件。数据 © OpenStreetMap 贡献者，采用 Open Database License。[tools/README.md](../tools/README.md) 说明了数据如何生成和发布。

## 获取方式

从本仓库的最新发布中下载 APK，或自行构建。下面的命令在电脑上运行应用，用模拟行程代替 GPS：

```sh
cargo run -p needle-app
```

安装好 Android SDK、NDK、JDK 21、Gradle 和 `cargo-ndk` 后，用下面的命令构建 Android APK：

```sh
gradle -p app/android :app:assembleFullRelease :app:assembleOfflineRelease
```

[CONTRIBUTING.md](../CONTRIBUTING.md) 列出了确切的版本，说明了签名方法以及如何添加语言。

## 项目结构

- `core/`：核心逻辑，不依赖 Android，可在任何电脑上测试（单位、滤波、距离、街道查找、离线数据）。
- `app/`：Slint 界面及其翻译、通往 Android 的小型桥接层，以及桌面模拟器。
- `tools/`：离线数据生成器。

每个依赖都有存在的理由：

| Crate | 用途 |
|---|---|
| `slint`, `slint-build` | 用户界面及其编译器。 |
| `jni` | 调用 Slint 未覆盖的 Android 服务：位置、权限、声音、振动、语言。 |
| `serde`, `serde_json` | 设置和可下载区域列表采用 JSON。 |
| `memmap2` | 从磁盘读取街道数据，无需加载整个文件。 |
| `ruzstd` | 用纯 Rust 解压街道数据。 |
| `sha2` | 校验下载的文件就是所发布的文件。 |
| `ureq`, `rustls` | 从 GitHub 进行 HTTPS 下载；`offline` 版本中不包含。 |
| `i-slint-backend-testing`, `png` | 把屏幕渲染成图片，用于模拟器和测试；从不进入应用。 |
| `osmpbf`, `rayon`, `zstd` | 读取 OpenStreetMap 数据提取文件并压缩数据，仅用于生成器。 |

## 许可证

代码采用 [MIT 许可证](../LICENSE)。构建应用所用的组件（首先是 Slint）列在 [THIRD_PARTY_LICENSES.md](../THIRD_PARTY_LICENSES.md) 中。街道数据采用 Open Database License。

---

使用 Claude Fable 5.2 模型开发（最高强度，ultracode）。
