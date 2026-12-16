[English](../README.md) · [Français](README.fr.md) · [Español](README.es.md) · [Português](README.pt.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [العربية](README.ar.md) · [简体中文](README.zh-Hans.md) · [हिन्दी](README.hi.md) · [Русский](README.ru.md) · [Türkçe](README.tr.md) · [Nederlands](README.nl.md) · **日本語**

# Needle

**すべてを端末の中だけで完結させる、Android 用 GPS スピードメーター。広告なし、トラッカーなし、テレメトリーなし、アカウント不要。すべてがあなたのスマートフォン上で行われます。**

Needle は Rust と [Slint](https://slint.dev) で書かれ、MIT ライセンスで公開されています。

<p align="center">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/1.png" width="240" alt="メイン画面">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/2.png" width="240" alt="設定">
  <img src="../app/android/app/src/main/fastlane/metadata/android/en-US/images/phoneScreenshots/3.png" width="240" alt="オフラインデータ">
</p>

## できること

- 速度をメーターと数字で表示します。単位は km/h、mph、m/s、ノットから選べ、別の単位で第 2 の速度も表示できます。
- 最高速度、走行距離（カウンターをオンにした場合）、GPS の精度を常に表示します。
- 端末に保存されたデータから、現在いる道路の名前を表示します。地図は一切描画しません。
- 手入力した制限速度、またはその道路の制限速度を超えると、色・音・振動のうち選んだ方法で知らせます。
- HUD モード：速度だけを左右反転して表示し、フロントガラスへの映り込みで読めるようにします。
- ライトテーマとダークテーマ、OLED 画面向けの真っ黒な背景、6 色のアクセントカラー、縦向き・横向きに対応。
- 13 の言語に対応し、端末の言語と文字サイズに従います。

## プライバシー

- 位置情報は端末の GPS から読み取り、画面に表示する内容の計算に使ったあとは破棄します。保存することも、どこかへ送信することもありません。
- 移動についてアプリが保持できるのは距離カウンターだけで、それもオンにした場合に限ります。
- ログは一切記録せず、バックグラウンドでは何も動作せず、Android のクラウドバックアップもこのアプリでは無効にしています。
- 権限：位置情報と、ただ一つの目的のためのインターネットアクセス。その目的とは、あなたが指定したオフライン道路データを、GitHub 上のこのプロジェクトのリリースからダウンロードすることです。他のウェブサイトと同様に、そのとき GitHub には IP アドレスが伝わりますが、あなたや位置に関する情報は何も送信されません。
- もう一つのバリアント `offline` には、インターネット権限もネットワーク関連のコードも一切ありません。

## オフラインの道路名

道路名と制限速度は [OpenStreetMap](https://www.openstreetmap.org/copyright) のデータです。アプリで必要なエリア（大陸、国、地方、県など）を選ぶと、一度だけダウンロードされます。重なり合うエリアはファイルを共有します。データは © OpenStreetMap コントリビューターで、Open Database License のもとで提供されています。生成と公開の方法は [tools/README.md](../tools/README.md) に書かれています。

## 入手方法

このリポジトリの最新リリースから APK をダウンロードするか、自分でビルドします。次のコマンドは、GPS の代わりに模擬走行を使ってアプリをパソコン上で実行します。

```sh
cargo run -p needle-app
```

Android SDK、NDK、JDK 21、Gradle、`cargo-ndk` をインストールした状態で、Android 用 APK をビルドするには：

```sh
gradle -p app/android :app:assembleFullRelease :app:assembleOfflineRelease
```

正確なバージョン、署名の方法、言語の追加方法は [CONTRIBUTING.md](../CONTRIBUTING.md) にあります。

## 構成

- `core/`：ロジック。Android に依存せず、どのパソコンでもテストできます（単位、フィルタリング、距離、道路の検索、オフラインデータ）。
- `app/`：Slint のインターフェース、その翻訳、Android への小さなブリッジ、デスクトップ用シミュレーター。
- `tools/`：オフラインデータのジェネレーター。

どの依存クレートにも、そこにある理由があります。

| クレート | 理由 |
|---|---|
| `slint`, `slint-build` | ユーザーインターフェースとそのコンパイラー。 |
| `jni` | Slint が扱わない Android のサービス（位置情報、権限、音、振動、言語）を呼び出します。 |
| `serde`, `serde_json` | 設定とダウンロード可能なエリアの一覧は JSON です。 |
| `memmap2` | ファイル全体を読み込まずに、ディスクから道路データを読みます。 |
| `ruzstd` | 道路データを純粋な Rust で展開します。 |
| `sha2` | ダウンロードしたファイルが公開されたものと同じであることを確認します。 |
| `ureq`, `rustls` | GitHub からの HTTPS ダウンロード。`offline` バリアントには含まれません。 |
| `i-slint-backend-testing`, `png` | シミュレーターとテストのために画面を画像として描画します。アプリには含まれません。 |
| `osmpbf`, `rayon`, `zstd` | OpenStreetMap の抽出データを読み込み、データを圧縮します。ジェネレーターでのみ使用します。 |

## ライセンス

コードは [MIT ライセンス](../LICENSE) です。アプリを構成するコンポーネント（まず Slint）は [THIRD_PARTY_LICENSES.md](../THIRD_PARTY_LICENSES.md) に一覧があります。道路データは Open Database License です。

---

Claude Fable 5.2 モデル（最大エフォート、ultracode）で開発されました。
