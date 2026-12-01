---
title: LuxDeck
date: 2026-12-01
updated: 2026-12-02
tags:
  - コーディング/rust
  - コーディング/csharp
  - コーディング/windows
  - プロジェクト/開発中
status: active
related:
  - "[[bright-deck/rust/BENCHMARK|LuxDeck Rust 版 メモリ比較]]"
---

# LuxDeck

Windows 11 向けのモニター明るさ調整アプリです。通知領域（タスクバー右下）に常駐し、アイコンをクリックすると Windows 11 のクイック設定に近い見た目のパネルが開きます。つながっているモニターごとに明るさを変えられるほか、全モニターをまとめて動かすスライダー、コントラスト、プリセット、ホットキー、トレイアイコン上のホイール操作に対応しています。

外付けモニターは DDC/CI（PC からモニター本体の設定を変える仕組み）で、ノート PC の画面は Windows の機能（WMI）で明るさを変えます。画面に黒い膜をかぶせる方式ではないため、モニターのバックライトそのものが変わります。

2.0.0 から Rust で作り直し、.NET と Windows App SDK を使わなくなりました。常駐中のメモリは 38.60 MB から 1.47 MB に、exe は 66.87 MB から 0.45 MB に減っています（測り方と詳しい値は [rust/BENCHMARK.md](rust/BENCHMARK.md)）。

[English summary](#english)

## ダウンロードと起動

1. [Releases](https://github.com/htani0817/LuxDeck/releases) から `LuxDeck-v<バージョン>.exe` をダウンロードします（2.0.0 は x64 だけです。ARM64 の PC は 1.0.1 の `LuxDeck-v1.0.1-arm64.exe` を使ってください）
2. 好きな場所に置きます（例: `C:\Users\<ユーザー名>\AppData\Local\Programs\LuxDeck`）
3. その exe を起動します

インストーラーはありません。ほかに入れるもの（.NET や Windows App SDK など）もありません。

> [!WARNING]
> 実行ファイルにはコード署名をしていないため、初回起動時に「Windows によって PC が保護されました」と表示されることがあります。「詳細情報」→「実行」を押すと起動できます。

> [!TIP]
> 起動すると通知領域に太陽のアイコンが出ます。見当たらないときはタスクバー右端の「^」の中を確認してください。

### 1.x から更新するとき

1. 右クリックメニューの「終了」で 1.x を終了します
2. `LuxDeck-v2.0.0.exe` を置いて起動します

設定（モニターの名前・プリセット・ホットキーなど）は同じファイルを読むので、そのまま引き継ぎます。「Windows の起動時に LuxDeck を開始する」をオンにしていた場合は、2.0.0 を一度起動すれば、登録先が新しい exe に切り替わります。1.x の exe と、1.x が展開に使っていた `%TEMP%\.net\LuxDeck-v<バージョン>` フォルダーは削除してかまいません。

## 使い方

| 操作 | 動作 |
| --- | --- |
| アイコンを左クリック | 明るさのパネル（フライアウト）を開く・閉じる |
| アイコンの上でホイール | 明るさを 1 段（既定 5%）ずつ上げ下げする |
| アイコンを右クリック | メニュー（すべてのモニターを 0〜100% にする、プリセット、モニターを探し直す、Windows のディスプレイ設定、LuxDeck の設定、終了） |
| アイコンにマウスを乗せる | 各モニターの今の明るさを表示 |

### 明るさのパネル

- 上の「すべてのモニター」のスライダーを動かすと、全モニターが同じ明るさになります（明るさを変えられるモニターが 2 台以上のときだけ出ます。設定で隠せます）
- 各モニターのスライダーで、そのモニターだけを変えます。スライダーの上でホイールを回すと 1 段ずつ変わります
- コントラストを変えられるモニターには半円のボタンが出て、押すとコントラストのスライダーが開きます
- 「…」メニューで 0/25/50/75/100% への切り替え、パネルから隠す、名前の変更（設定画面が開きます）ができます
- 下の「プリセット」で保存したプリセットを呼び出したり、今の明るさを新しいプリセットとして保存したりできます
- 「夜間モード」は Windows の夜間モードの設定を開きます
- パネルを開くたびに、モニター本体の今の値を読み直します（モニターのボタンで変えた分も反映されます）

## 機能

| 機能 | 内容 |
| --- | --- |
| モニターごとの明るさ | DDC/CI に対応した外付けモニターと、ノート PC の内蔵画面 |
| コントラスト | DDC/CI でコントラストを公開しているモニターだけ |
| プリセット | モニターごとの明るさに名前を付けて保存する。保存したときにつながっていなかったモニターと、隠したモニターは変えない |
| ホットキー | パネルの開閉、明るさを上げる・下げる、プリセットの適用、設定を開く。既定は `Ctrl+Alt+B`（パネル）、`Ctrl+Alt+PageUp` / `Ctrl+Alt+PageDown`（明るさ） |
| OSD | ホットキーで変えたとき、画面下に今の明るさを表示する（設定でオフにできる） |
| 変える対象 | ホイールとホットキーで変えるのを「すべてのモニター」か「マウスのあるモニター」から選べる |
| モニターの名前 | 機種名の代わりに好きな名前を付けられる。モニターの機器パスで覚えるので、つなぐ端子を変えなければ名前は残る |
| 抜き差し | モニターをつないだり外したりすると、1.5 秒待ってから自動で探し直す |
| テーマ | システムに合わせる・ライト・ダーク |

## Windows の起動時に自動で起動する

設定画面の「一般」→「Windows の起動時に LuxDeck を開始する」をオンにします。最初はオフです。

## アンインストール

1. 設定画面の「一般」で「Windows の起動時に LuxDeck を開始する」をオフにします（オンにしていた場合）
2. 右クリックメニューの「終了」で LuxDeck を終了します。モニターの明るさは終了した時点のまま残ります
3. `LuxDeck-v<バージョン>.exe` を削除します（1.x を使っていたなら `%TEMP%\.net\LuxDeck-v<バージョン>` フォルダーも）
4. 設定も消す場合は `%LOCALAPPDATA%\LuxDeck` フォルダーを削除します

## プライバシー

LuxDeck はインターネットに接続しません。設定とログはこの PC の `%LOCALAPPDATA%\LuxDeck` にだけ保存します。

| 場所 | 中身 |
| --- | --- |
| `%LOCALAPPDATA%\LuxDeck\settings.json` | 設定一式。壊れていたら `settings.json.broken-日時` に退避して既定値で起動する |
| `%LOCALAPPDATA%\LuxDeck\logs\luxdeck.log` | 見つけたモニターとエラー。1 MB を超えたら `.old` に回す |
| レジストリ `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` の `LuxDeck` | 自動起動をオンにしたときだけ書く |

## 動作環境と制限

- Windows 11 の x64。2.0.0 には ARM64 版がありません（1.0.1 の ARM64 版はビルドが通るだけで、実機では確認していません）
- 画面の表示は日本語だけです
- 外付けモニターは、モニター本体のメニューで DDC/CI がオンになっている必要があります。USB ドック・変換アダプター・KVM スイッチ・一部の USB-C/Thunderbolt 経由では、DDC/CI が届かず変えられないことがあります（パネルに「明るさを変えられません」と出ます）
- DDC/CI はモニターとの通信が遅いため、スライダーを速く動かしたときは途中の値を飛ばして最後の値だけを書き込みます
- ノート PC の内蔵画面（WMI）は、作者の環境に内蔵画面が無いため実機で確認していません
- HDR をオンにしているときの SDR コンテンツの明るさ（Windows の「HDR/SDR の明るさのバランス」）は変えません

## 不具合の報告

[Issues](https://github.com/htani0817/LuxDeck/issues) にお願いします。Windows のバージョン（`winver` で表示されるもの）、モニターの機種とつなぎ方（HDMI・DisplayPort・USB-C・ドック経由など）、`%LOCALAPPDATA%\LuxDeck\logs\luxdeck.log` の該当部分があると調べやすくなります。

## 開発者向け

2.0.0 のソースは `rust/` にあります。`src/` と `tests/` は 1.x（C# 版）のソースで、2.0.0 のビルドには使いません。

### ビルドと起動

Rust（stable、1.88 以降）と、Visual Studio Build Tools の C++（Windows SDK を含む。アイコンなどを exe に埋め込む `rc.exe` を使います）が必要です。

```powershell
cd rust
cargo build --release
```

| 起動オプション | 動作 |
| --- | --- |
| `--show` | 起動してすぐパネルを開く |
| `--settings` | 起動してすぐ設定を開く |
| `--preview-flyout=x,y` | 見た目の確認用。座標 x,y のあるモニターに、フォーカスを奪わずにパネルを出す |
| `--preview-settings=x,y,ページ名` | 同じく設定画面を出す（`general` `hotkeys` `monitors` `presets` `about`） |
| `--preview-osd=x,y` | 同じく OSD を出す |
| `--preview-theme=system\|light\|dark` | 確認用の表示のテーマを変える（`--preview-*` と組み合わせる） |

二重に起動した場合は、先に動いている方のパネルが開きます。確認用（`--preview-*`）の起動だけは、動いている LuxDeck とは別に立ち上がり、トレイ・ホットキー・設定の保存を使いません（確認が済んだらタスクマネージャーなどで終了します）。

### テスト

```powershell
cd rust
cargo test
```

テストの対象は OS に依存しない判断部分（明るさの % と生の値の変換、1 段ずつの上げ下げ、平均、プリセットの適用先の決め方、設定の保存と C# 版の設定の読み込みと壊れたファイルの退避、ホットキーの表示）です。

### 配布用に発行する

```powershell
./scripts/publish-win-x64.ps1
```

`artifacts/publish/LuxDeck-v<バージョン>.exe` に配布用の exe ができます。バージョンは `rust/Cargo.toml` の `version` から取ります。ビルドの中間ファイルは `%LOCALAPPDATA%\cargo-target\luxdeck-rust` に置きます。

アイコンは `scripts/make-icon.py` で作っています（`py -3.13 scripts/make-icon.py`。Pillow と Windows の Segoe Fluent Icons が必要）。

### 構成

```text
LuxDeck/
├─ rust/                2.0.0（Rust）
│  ├─ src/core/         設定・明るさの計算・ホットキー（OS に依存しない部分）
│  ├─ src/service.rs    モニターの一覧と明るさ。遅いモニターとのやり取りは裏のスレッドで行う
│  ├─ src/win/          DDC/CI と WMI・モニターの一覧・トレイ・メニュー・ホットキー・自動起動
│  ├─ src/ui/           パネル・設定画面・OSD の描画（Direct2D・DirectWrite）
│  └─ res/              アイコン・マニフェスト・バージョン情報
├─ src/  tests/         1.x（C# と WinUI 3）
└─ scripts/             発行スクリプトとアイコン作成
```

明るさまわりの主なファイル:

| ファイル | 役割 |
| --- | --- |
| `rust/src/win/display.rs` | モニターの一覧。DisplayConfig API で機種名・機器パス（名前を覚えるための ID）・内蔵かどうかを取る |
| `rust/src/win/backend.rs` | DDC/CI（dxva2、VCP 0x10 明るさ・0x12 コントラスト）と WMI の読み書き |
| `rust/src/service.rs` | 探し直し、値の読み直し、ホイール・ホットキー・プリセットの適用。書き込みは最新値だけにまとめて裏のスレッドで行う |

## ライセンス

[MIT License](LICENSE) です。使っている部品のライセンスは [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) にあります。

## English

LuxDeck is a monitor brightness control for Windows 11 that lives in the notification area. It changes the real backlight of external monitors over DDC/CI and of laptop panels through WMI (no dimming overlay). It offers per-monitor brightness, an "all monitors" slider, contrast (when the monitor exposes it), saved presets, hotkeys with an on-screen indicator, mouse-wheel control over the tray icon, custom monitor names and hiding monitors. The UI is Japanese only for now.

Version 2.0.0 is rewritten in Rust (Win32 and Direct2D) and no longer uses .NET or the Windows App SDK. Memory use while idle in the tray dropped from 38.60 MB to 1.47 MB, and the executable from 66.87 MB to 0.45 MB. Settings from 1.x carry over as they are.

Download `LuxDeck-v<version>.exe` from [Releases](https://github.com/htani0817/LuxDeck/releases), put it anywhere and run it. No installer or runtime is needed. Version 2.0.0 is x64 only; on ARM64 use the 1.0.1 `-arm64.exe`. The executable is not code-signed, so SmartScreen may warn you on first launch ("More info" → "Run anyway"). External monitors need DDC/CI enabled in their on-screen menu; docks, adapters and KVM switches may block it. Licensed under the [MIT License](LICENSE).
