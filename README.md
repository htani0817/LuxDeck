---
title: BrightDeck
date: 2026-12-01
tags:
  - コーディング/csharp
  - コーディング/windows
  - プロジェクト/開発中
status: active
related:
  - "[[sound-deck/README|SoundDeck]]"
---

# BrightDeck

Windows 11 向けのモニター明るさ調整アプリです。通知領域（タスクバー右下）に常駐し、アイコンをクリックすると Windows 11 のクイック設定に近い見た目のパネルが開きます。つながっているモニターごとに明るさを変えられるほか、全モニターをまとめて動かすスライダー、コントラスト、プリセット、ホットキー、トレイアイコン上のホイール操作に対応しています。

外付けモニターは DDC/CI（PC からモニター本体の設定を変える仕組み）で、ノート PC の画面は Windows の機能（WMI）で明るさを変えます。画面に黒い膜をかぶせる方式ではないため、モニターのバックライトそのものが変わります。

[English summary](#english)

## ダウンロードと起動

1. [Releases](https://github.com/htani0817/BrightDeck/releases) から `BrightDeck-v<バージョン>.exe` をダウンロードします（ARM64 の PC は `BrightDeck-v<バージョン>-arm64.exe`）
2. 好きな場所に置きます（例: `C:\Users\<ユーザー名>\AppData\Local\Programs\BrightDeck`）
3. その exe を起動します

インストーラーはありません。.NET や Windows App SDK を別に入れる必要もありません（exe に同梱しています）。初めて起動したときは、同梱している部品を `%TEMP%\.net\BrightDeck-v<バージョン>` に展開するため、少し時間がかかります。

> [!WARNING]
> 実行ファイルにはコード署名をしていないため、初回起動時に「Windows によって PC が保護されました」と表示されることがあります。「詳細情報」→「実行」を押すと起動できます。

> [!TIP]
> 起動すると通知領域に太陽のアイコンが出ます。見当たらないときはタスクバー右端の「^」の中を確認してください。

## 使い方

| 操作 | 動作 |
| --- | --- |
| アイコンを左クリック | 明るさのパネル（フライアウト）を開く・閉じる |
| アイコンの上でホイール | 明るさを 1 段（既定 5%）ずつ上げ下げする |
| アイコンを右クリック | メニュー（すべてのモニターを 0〜100% にする、プリセット、モニターを探し直す、Windows のディスプレイ設定、BrightDeck の設定、終了） |
| アイコンにマウスを乗せる | 各モニターの今の明るさを表示 |

### 明るさのパネル

- 上の「すべてのモニター」のスライダーを動かすと、全モニターが同じ明るさになります（明るさを変えられるモニターが 2 台以上のときだけ出ます。設定で隠せます）
- 各モニターのスライダーで、そのモニターだけを変えます。スライダーの上でホイールを回すと 1 段ずつ変わります
- コントラストを変えられるモニターには半円のボタンが出て、押すとコントラストのスライダーが開きます
- 「…」メニューで 0/25/50/75/100% への切り替え、パネルから隠す、名前の変更ができます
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

設定画面の「一般」→「Windows の起動時に BrightDeck を開始する」をオンにします。最初はオフです。

## アンインストール

1. 設定画面の「一般」で「Windows の起動時に BrightDeck を開始する」をオフにします（オンにしていた場合）
2. 右クリックメニューの「終了」で BrightDeck を終了します。モニターの明るさは終了した時点のまま残ります
3. `BrightDeck-v<バージョン>.exe` と、展開先の `%TEMP%\.net\BrightDeck-v<バージョン>` フォルダーを削除します
4. 設定も消す場合は `%LOCALAPPDATA%\BrightDeck` フォルダーを削除します

## プライバシー

BrightDeck はインターネットに接続しません。設定とログはこの PC の `%LOCALAPPDATA%\BrightDeck` にだけ保存します。

| 場所 | 中身 |
| --- | --- |
| `%LOCALAPPDATA%\BrightDeck\settings.json` | 設定一式。壊れていたら `settings.json.broken-日時` に退避して既定値で起動する |
| `%LOCALAPPDATA%\BrightDeck\logs\brightdeck.log` | 見つけたモニターとエラー。1 MB を超えたら `.old` に回す |
| レジストリ `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` の `BrightDeck` | 自動起動をオンにしたときだけ書く |

## 動作環境と制限

- Windows 11 の x64。ARM64 向けのビルドも通りますが、実機では確認していません
- 画面の表示は日本語だけです
- 外付けモニターは、モニター本体のメニューで DDC/CI がオンになっている必要があります。USB ドック・変換アダプター・KVM スイッチ・一部の USB-C/Thunderbolt 経由では、DDC/CI が届かず変えられないことがあります（パネルに「明るさを変えられません」と出ます）
- DDC/CI はモニターとの通信が遅いため、スライダーを速く動かしたときは途中の値を飛ばして最後の値だけを書き込みます
- ノート PC の内蔵画面（WMI）は、作者の環境に内蔵画面が無いため実機で確認していません
- HDR をオンにしているときの SDR コンテンツの明るさ（Windows の「HDR/SDR の明るさのバランス」）は変えません

## 不具合の報告

[Issues](https://github.com/htani0817/BrightDeck/issues) にお願いします。Windows のバージョン（`winver` で表示されるもの）、モニターの機種とつなぎ方（HDMI・DisplayPort・USB-C・ドック経由など）、`%LOCALAPPDATA%\BrightDeck\logs\brightdeck.log` の該当部分があると調べやすくなります。

## 開発者向け

### ビルドと起動

.NET 10 SDK（10.0.400 以降）が必要です。

```powershell
dotnet build BrightDeck.slnx -c Debug -p:Platform=x64
./src/BrightDeck.App/bin/x64/Debug/net10.0-windows10.0.22621.0/BrightDeck.exe
```

| 起動オプション | 動作 |
| --- | --- |
| `--show` | 起動してすぐパネルを開く |
| `--settings` | 起動してすぐ設定を開く |
| `--preview-flyout=x,y` | 見た目の確認用。座標 x,y のあるモニターに、フォーカスを奪わずにパネルを出す |
| `--preview-settings=x,y,ページ名` | 同じく設定画面を出す（`general` `hotkeys` `monitors` `presets` `about`） |
| `--preview-osd=x,y` | 同じく OSD を出す |
| `--preview-theme=system\|light\|dark` | 確認用の表示のテーマを変える（`--preview-*` と組み合わせる） |

二重に起動した場合は、先に動いている方のパネルが開きます。確認用（`--preview-*`）の起動だけは、動いている BrightDeck とは別に立ち上がり、トレイ・ホットキー・設定の保存を使いません（確認が済んだらタスクマネージャーなどで終了します）。

### テスト

```powershell
dotnet test tests/BrightDeck.Core.Tests
```

テストの対象は OS に依存しない判断部分（明るさの % と生の値の変換、1 段ずつの上げ下げ、平均、プリセットの保存と適用先の決め方、設定の保存と壊れたファイルの退避、ホットキーの表示）です。

### 配布用に発行する

```powershell
./scripts/publish-win-x64.ps1                    # x64
./scripts/publish-win-x64.ps1 -Runtime win-arm64 # ARM64
```

`artifacts/publish/BrightDeck-v<バージョン>.exe`（ARM64 は `BrightDeck-v<バージョン>-arm64.exe`）に配布用の exe が 1 つできます。バージョンは `src/BrightDeck.App/BrightDeck.App.csproj` の `Version` から取ります。

アイコンは `scripts/make-icon.py` で作っています（`py -3.13 scripts/make-icon.py`。Pillow と Windows の Segoe Fluent Icons が必要）。

### 構成

```text
bright-deck/
├─ src/
│  ├─ BrightDeck.Core/   OS に依存しない設定・プリセット・明るさの計算・ホットキー
│  └─ BrightDeck.App/    WinUI 3 本体（トレイ、パネル、設定、OSD、ホットキー、DDC/CI と WMI）
├─ tests/BrightDeck.Core.Tests/
└─ scripts/              発行スクリプトとアイコン作成
```

明るさまわりの主なファイル:

| ファイル | 役割 |
| --- | --- |
| `Services/Brightness/DisplayEnumerator.cs` | モニターの一覧。DisplayConfig API で機種名・機器パス（名前を覚えるための ID）・内蔵かどうかを取る |
| `Services/Brightness/BrightnessBackends.cs` | DDC/CI（dxva2、VCP 0x10 明るさ・0x12 コントラスト）と WMI の読み書き。書き込みは最新値だけにまとめて裏のスレッドで行う |
| `Services/BrightnessService.cs` | 探し直し、値の読み直し、ホイール・ホットキー・プリセットの適用 |

## ライセンス

[MIT License](LICENSE) です。配布物に同梱している Windows App SDK などのライセンスは [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) にあります。

## English

BrightDeck is a monitor brightness control for Windows 11 that lives in the notification area. It changes the real backlight of external monitors over DDC/CI and of laptop panels through WMI (no dimming overlay). It offers per-monitor brightness, an "all monitors" slider, contrast (when the monitor exposes it), saved presets, hotkeys with an on-screen indicator, mouse-wheel control over the tray icon, custom monitor names and hiding monitors. The UI is Japanese only for now.

Download `BrightDeck-v<version>.exe` (or `-arm64.exe` for ARM64) from [Releases](https://github.com/htani0817/BrightDeck/releases), put it anywhere and run it. No installer or runtime is needed; on first launch it unpacks its bundled components to `%TEMP%\.net`. The executable is not code-signed, so SmartScreen may warn you on first launch ("More info" → "Run anyway"). External monitors need DDC/CI enabled in their on-screen menu; docks, adapters and KVM switches may block it. Licensed under the [MIT License](LICENSE).
