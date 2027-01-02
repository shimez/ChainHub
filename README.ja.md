<img src="assets/brand/chainhub-1024.png" width="88" alt="Ch">

# ChainHub

![Version: 1.6.1](https://img.shields.io/badge/Version-1.6.1-0969da)
![Platform: Windows 11 x64](https://img.shields.io/badge/Platform-Windows%2011%20x64-0969da)
[![License: MIT](https://img.shields.io/badge/License-MIT-1a7f37)](LICENSE)
![Language: Rust](https://img.shields.io/badge/Language-Rust-a44200)

**ひとつの入力で、一連の操作を実行。**

ChainHubはWindowsの通知領域に常駐する軽量なオープンソースのマクロツールです。OSCメッセージ、MIDI入力、キーボードショートカットをきっかけに、OSC・MIDI送信、キー操作、OBS WebSocketによる制御、同じPCのアプリへのHTTPリクエストを組み合わせて実行できます。

**[BOOTHで入手](https://shimez.booth.pm/items/9451683)** — Full Editionは有料、Trial Editionは無料です。どちらも[ソースコードから無償でビルド](#ソースコードからのビルド)できます。

[English](README.md) · [はじめに](distribution/Quick-Start.ja.md) · [利用ガイド](docs/user-guide.ja.md) · [性能評価（1.5.0）](docs/performance/1.5.0/report.ja.md) · [変更履歴](CHANGELOG.md)

「何をするか」を **Action Chain** にまとめ、「いつ実行するか」を **Trigger** で決めます。同じ手順をMIDIパッドとキーボードのどちらからでも呼び出せます。

![OSC・Keyboard・MIDI入力からTriggerを経てAction Chainを起動。出力はOSC・OBS・Keyboard・HTTP・MIDI。MIDI転送は別経路](docs/assets/flow-ja.svg)

## 1.6.1の変更点

- 一覧が空のときは上部の **＋ Chain** で作成するか、**インポート** で既存のChainを追加します。Action ChainsとTriggersで作成ボタンとフォルダボタンの位置を揃えました。
- Triggerの実行先とCall Chainの呼び出し先を、Chain名やフォルダ名で検索できます。
- MIDI Actionでは **Note Off** のすぐ下に **Note On → Off** があります。保持時間と停止時の動作を編集画面で確認できます。
- WebUIを開いたときと、Aboutで **今すぐ確認** を押したときに、GitHubに接続して更新を確認します。更新があるとAboutに丸印が付きます。Aboutから変更内容を確認し、BOOTHで新しい版を入手できます。定期確認や自動ダウンロード、自動インストールは行いません。

## 1.6.0の変更点

- Action ChainsとTriggersを別々のフォルダで整理できます。移動には **⋯** メニューかドラッグを使います。表示順を変えてもTriggerの判定順や実行順は変わりません。分類だけの変更でも、適用時に実行中のChainが停止する場合があります。
- MIDI Actionで **Note On → Off** を選び、保持時間をミリ秒で指定できます。停止時にはノートの解除を試みますが、機器の消音は保証できません。
- 一覧でAction数を、編集画面でIgnore／Restartを確認できます。

**保存前に設定をバックアップしてください。** フォルダ、独自の表示順、Note On → Offを含む設定は1.5.1で読み込めません。[一覧の整理と復元手順](docs/user-guide.ja.md#folders)

## 主な特徴

- **実行の流れ** — Waitによる待機、Loopによる繰り返し、Call Chainによる別のAction Chainの呼び出し、Stop Other Chainsによる他のChainの停止に対応しています。
- **入力値の活用** — MIDIフェーダーの値をOBSの音量に変換するなど、受け取った値を操作に使えます。
- **[同じPCのアプリを操作](docs/user-guide.ja.md#11-http-requestとvlc)** — VLCの9操作から選ぶほか、HTTP Requestを手動で設定できます。接続先ごとに起動元と操作を確認して送信を許可します。
- **[VRChat用OSC Addressカタログ](docs/user-guide.ja.md#54-vrchat用osc-addressカタログ)** — アドレスを覚えていなくても、11カテゴリ・112件の候補から目的の操作を検索・選択できます。
- **MIDI連携** — 対応USB機器では複数のポートを個別に登録できます。仮想MIDIポートで同じPCのアプリと接続できます。MIDI Pass ThroughはChainとは独立して、対応メッセージのすべて（Full）または有効なTriggerに一致しないもの（Filtered）を転送します。
- **[共有と再利用](docs/user-guide.ja.md#37-action-chainを共有する)** — Import／Exportで呼び出し先もまとめてJSONに保存し、別のPCで使ったり、他の人に渡したりできます。

## 活用事例

| きっかけ | 操作の例 |
|---|---|
| MIDIパッドを押す | OBSのシーンを切り替え、MIDIでシンセの音色を変更する |
| OSCデバイスのボタンを押す | 前面のアプリにショートカットを送る |
| ホットキーを押す | VRChatにOSCでアバターのパラメーターを送り、少し待ってOBSのシーンを切り替える |
| MIDIフェーダーを動かす | HTTP RequestのVLCカタログで再生音量を調整する |

利用できる操作はアプリや機器の設定によって異なります。[キーボード出力](docs/user-guide.ja.md#45-キーボード出力)は初期状態で無効です。許可する前に、起動元と入力先を確認してください。

## WebUI

同じPCのブラウザーで、日本語または英語を選んで設定できます。以下は旧版の画面例です。現在の操作ボタンは各一覧の上部にあります。

**Action Chains** — 操作を追加して順番を調整します。例では250 ms待ってからOSCを送ります。画面下部の **Triggerを追加** で、このChainを実行するTriggerを作成できます。

![FadeのWaitとOSC、Triggerを追加](docs/assets/1.5.1/chains-ja.png)

**Triggers** — 入力を自動検出するか、手動で条件を指定します。例では `/studio/fade` に整数の1が届くとFadeを起動します。

![OSCの条件と実行先](docs/assets/1.5.0/trigger-ja.png)

**Monitor** — たとえば `/studio/fade` の受信行から「関連する入出力を表示」を選ぶと、その入力でFadeが送ったOSCを追えます。MIDIの転送はPass Throughと表示されます。

![Fadeの入力と関連するOSC出力](docs/assets/1.5.0/related-ja.png)

**Settings** — OSC、MIDI、Keyboard、OBS、HTTPの設定や動作状態を確認します。画面はOSCの受信ポートを初期値の19000から9001に変更した例です。

![OSC受信設定](docs/assets/1.5.0/settings-osc-ja.png)

## 動作環境・入手方法

Windows 11（x64）と対応する[Microsoft Visual C++ 再頒布可能パッケージ v14（x64）](https://aka.ms/vc14/vc_redist.x64.exe)が必要です。仮想MIDIポートの作成・削除には、対応するWindows MIDI Servicesと[Windows MIDI Services Tools](https://github.com/microsoft/MIDI/releases)も必要です。

- **自分でビルドする** — このGitHubリポジトリではソースコード、利用ガイド、技術資料を公開しています。[ビルド手順](#ソースコードからのビルド)に従って無償で両Editionを作成できます。
- **ビルド済みの製品を使う** — [BOOTH](https://shimez.booth.pm/items/9451683)でFull Editionを購入するか、Trial Editionを無料でダウンロードできます。

どちらの方法でも、`chainhub.exe` を起動し、通知領域のChアイコンをダブルクリックします。右クリックして **Open WebUI** を選んでも開けます。[はじめに](distribution/Quick-Start.ja.md)では外部機器を使わずに15秒の待機を試せます。

## Full EditionとTrial Edition

Fullは時間制限なし。Trialは起動から60分後、Triggerによる新規起動を制限します。実行中のChain、MIDI転送、編集・保存・共有は継続でき、アプリの再起動で時間がリセットされます。両版ともオンライン認証は不要です。同じWindowsユーザーでは設定を共有するので、切替時は使用中の版を終了してください。

<a name="phase-4の測定結果"></a>

## パフォーマンス

ChainHubは通常利用時の軽量性を重視しています。[1.5.0 性能評価レポート](docs/performance/1.5.0/report.ja.md)では、歴代バージョンのCPU使用率・メモリ・通信遅延を比較し、Monitor使用時の負荷も紹介します。

ChainHub 1.5.0の開発版（Full）で、WebUIを開かずにローカルOSCだけを使った待機時のPrivate Bytesは2.35 MiB、Working Setは15.21 MiBでした。MIDI入出力を接続すると、それぞれ10.25 MiB、33.31 MiBでした。

単一PCで各30秒間、6回測った区間末の中央値です。CPU時間の増分は中央値で検出されませんでしたが、負荷がゼロという意味ではありません。監視中は本体のCPU負荷が増し、ブラウザーも資源を使います。確認後は監視を終了してください。配布版の性能や長期安定性を保証する値ではありません。[測定条件と過去の記録](docs/measurements.ja.md)

## ドキュメント

- [はじめに（Quick Start）](distribution/Quick-Start.ja.md) · [利用ガイド](docs/user-guide.ja.md)
- [キーボード出力の対応キー](docs/keyboard-keys.ja.md) · [Action ChainのJSON交換形式 v1～v4](docs/chain-file-v1.md)
- [変更履歴](CHANGELOG.md)

## ソースコードからのビルド

Git、Rust stable（x64 MSVC）、Visual Studio C++ Build Tools、Windows SDK、PowerShell 7.2以降を用意します。変更や未追跡ファイルのないリポジトリのルートで実行します。

```powershell
./scripts/build-editions.ps1
```

`target/editions/` 以下にFull EditionとTrial Editionのビルド結果が生成されます。

## ライセンス

ChainHubの自作部分は[MIT License](LICENSE)です。外部ライブラリ、アイコン、カタログデータなどについては[第三者ライセンス表示](THIRD-PARTY-NOTICES.md)を参照してください。
