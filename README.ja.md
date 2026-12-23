<img src="assets/brand/chainhub-1024.png" width="88" alt="Ch">

# ChainHub

[English](README.md) · [はじめに](distribution/Quick-Start.ja.md) · [利用ガイド](docs/user-guide.ja.md) · [変更履歴](CHANGELOG.md)

**ひとつの入力で、一連の操作を実行。**

ChainHubは、OSC・MIDI・キーボードを入力として、さまざまな操作を組み合わせて実行できるWindows常駐アプリケーションです。

OSC送信、MIDI送信、OBSの操作などを「Action Chain」として自由に組み立て、ひとつの入力から実行できます。

配信操作の自動化、VRChatとの連携、MIDIコントローラーの活用など、複数のアプリケーションやデバイスをつなぐハブとして利用できます。

## 主な特徴

- **Action Chain** — 複数の操作を自由に組み合わせて実行
- **Triggers** — OSC・MIDI・グローバルホットキーからAction Chainを起動
- **キーボード出力** — アクティブなアプリへのショートカット送信、キーの保持・解除、音量や再生の操作ができます。初期状態は無効です。起点を確認してから[設定で許可](docs/user-guide.ja.md#45-キーボード出力)してください。
- **OBS WebSocket** — シーン切替、音量調整、配信・録画などを制御
- **MIDI Pass Through** — Action Chainとは独立したMIDIメッセージの転送
- **柔軟な実行制御** — Wait、Loop、Call Chain、入力値の変換に対応
- **軽量な常駐動作** — Windowsの通知領域に常駐
- **WebUI** — ブラウザーから設定・編集が可能
- **日本語・英語対応** — WebUIの表示言語を切り替え可能
- **VRChat向けOSC Addressカタログ** — 11カテゴリ・112件の候補から検索して設定

## システム構成

![ChainHubのシステム構成](docs/assets/flow.svg)

複数のTriggerから同じAction Chainを呼び出せます。

操作方法を追加・変更しても、共通の処理を作り直す必要はありません。

## こんな使い方ができます

### MIDIコントローラーでOBSを操作

MIDIフェーダーの入力値をOBSの音量に変換したり、MIDIパッドからシーンを切り替えたりできます。

### ホットキーで複数の操作を実行

ひとつのホットキーから複数のOSCメッセージを送信できます。Waitを組み合わせることで、操作のタイミングも調整できます。

### VRChatと外部アプリケーションを連携

OSCをきっかけにMIDIを送信したり、VRChatへのOSC送信とOBSのシーン切替をひとつのAction Chainにまとめたりできます。

### MIDIコントローラーを複数の用途で活用

特定のMIDIメッセージをAction Chainの起動に使用し、それ以外のメッセージを別のアプリケーションへ転送できます。

## WebUI

ChainHubは専用の編集アプリを必要とせず、普段使用しているブラウザーから設定できます。

- **Action Chains** — 実行する操作の作成・編集
- **Triggers** — Action Chainを起動する条件の設定
- **Settings** — OSC、MIDI、OBSなどの設定・接続状態の確認

日本語と英語の表示を切り替えられます。

![250 ms待ってOSCを送信するFadeと、インポート・エクスポートの位置](docs/assets/1.1.0/buttons-ja.png)

*Action Chains：少し待ってからOSCを送信する例*

![Testを有効にし、Ctrl + Shift + F8でPauseを起動する設定](docs/assets/1.0.0/Q04-ja.png)

*Triggers：ホットキーと実行先の設定例（サンプルデータ）*

![MIDIの入力と出力、既定出力、仮想MIDIポートの管理欄](docs/assets/1.0.0/R03-ja.png)

*Settings：MIDI設定の例（機器名と接続状態はサンプルです）*

## Action Chainを共有する

**Action Chains** で共有したいChainを選び、ごみ箱の左の **エクスポート** を押します。`.chainhub.json` には未保存の編集と、Loop内を含む **Call Chain** の呼び出し先がすべて入ります。共有前に名前、OSC送信先、引数の値を確認してください。Trigger、機器登録、接続設定は含まれません。

Full EditionとTrial Editionの間でも、一覧下の **インポート** から読み込めます。MIDIの個別出力を割り当て直し、OSCの個別送信先、OBS操作、入力引数を確認します。**追加** すると、既存のChainから独立したコピーができ、同名の場合は `(2)` から連番が付きます。この時点では未保存です。内容を確認し、**保存・適用** を押してください。[図解付きの手順](docs/user-guide.ja.md#37-action-chainを共有する)

## 動作環境・事前準備

- Windows 11（64ビット・x64）
- Microsoft Visual C++ 再頒布可能パッケージ v14（最新版・x64）

必要なランタイムは、以下のMicrosoft公式リンクから入手できます。

**[vc_redist.x64.exe](https://aka.ms/vc14/vc_redist.x64.exe)**

すでに対応するバージョンがインストールされている場合は、追加インストールは不要です。

ChainHubで仮想MIDIポートを管理する場合のみ、対応するWindows MIDI Servicesと、別途導入するWindows MIDI Services Toolsが必要です。

## 使い始める

Full Edition（有償）とTrial Edition（無償）は、それぞれ日本語・英語のQuick Startを含む別々のZIPで配布する予定です。配布先の第一候補はBOOTHです。初回正式版の `chainhub.exe` にコード署名はありません。

1. ダウンロードしたZIPファイルを展開します。
2. `chainhub.exe` を起動します。
3. Windowsの通知領域に表示されたChainHubアイコンを右クリックします。
4. **Open WebUI** を選択します。

詳細な手順は[はじめに（Quick Start）](distribution/Quick-Start.ja.md)を参照してください。

## Full Edition / Trial Edition

| 項目 | Full | Trial |
|---|---|---|
| Action Chain | 対応 | 対応 |
| OSC・MIDI・Keyboard Trigger | 対応 | 対応 |
| キーボード出力・緊急キー解除 | 対応 | 対応 |
| OBS WebSocket | 対応 | 対応 |
| MIDI Pass Through | 対応 | 対応 |
| 日本語・英語WebUI | 対応 | 対応 |
| 新規Chain起動の時間制限 | なし | 起動から60分 |
| オンライン認証 | 不要 | 不要 |

Trial Editionでは、起動から60分経過するとTriggerによる新たなAction Chainの起動が制限されます。

実行中のAction Chain、MIDI Pass Through、設定の編集・保存は引き続き利用できます。再起動すると利用時間がリセットされます。

Full EditionとTrial Editionでは設定を共有できます。

## パフォーマンス

ChainHubは、他のアプリケーションと併用することを前提に、軽量な常駐動作を重視して設計されています。

**1.0.0 初回候補での参考値**（Windows 11 Home 26H2、Core i7-11370H、8論理CPU）

| Edition | Private Bytes | Working Set | Full転送 P95 / P99 | Filtered不一致 P95 / P99 |
|---|---:|---:|---:|---:|
| Full | 2.32 MiB | 18.41 MiB | 0.146 / 0.176 ms | 0.140 / 0.165 ms |
| Trial | 2.31 MiB | 14.37 MiB | 0.149 / 0.199 ms | 0.141 / 0.192 ms |

本体は両版とも約5.4 MiBです。通常版でWebUIを開かず、外部接続・有効なホットキーのない待機状態を約5秒間、約1秒間隔で6回観測しました。メモリは区間末の値です。両版ともこの間にCPU時間の増加を検出しませんでした。長時間の使用量は環境や設定によって変わります。

MIDIは別の計測用ビルドで、Keyboard監視を停止し、Windows標準Loopbackを使用しました。Full転送とFilteredでTriggerに一致しない場合について、それぞれ約5 ms間隔で1,000件のControl Changeを送りました。表は受信処理の入口から送信APIを呼ぶ直前までの時間です。機器間の総遅延は含みません。4条件とも欠落はありませんでした。

## ドキュメント

- [はじめに（Quick Start）](distribution/Quick-Start.ja.md)
- [利用ガイド](docs/user-guide.ja.md)
- [キーボード出力の対応キー](docs/keyboard-keys.ja.md)
- [Action ChainのJSON交換形式 v1・v2](docs/chain-file-v1.md)
- [変更履歴](CHANGELOG.md)

## ソースコードからのビルド

必要な環境：

- Git
- Rust stable（x64 MSVC）
- Visual Studio C++ Build Tools
- Windows SDK
- PowerShell 7.2以降

作業ツリーに未追跡ファイルを含む変更がない状態で、リポジトリのルートから実行します。

```powershell
./scripts/build-editions.ps1
```

`target/editions/` 以下にFull EditionとTrial Editionのビルド結果が生成されます。

## ライセンス

ChainHubの自作部分は[MIT License](LICENSE)です。GitHubで公開しているソースコードから、Full Editionを購入せずに自分でビルドできます。

使用している外部ライブラリ、アイコン、カタログデータなどのライセンスについては、[第三者ライセンス表示](THIRD-PARTY-NOTICES.md)を参照してください。

### Phase 4の測定結果

以下は旧開発版の記録です。正式版の測定結果ではありません。

<details>
<summary>Phase 4 · MIDI / CPU / Memory</summary>

**MIDI転送（4-G）**：隔離した計測版とWindows標準Loopbackで、代表的なControl Changeを各1,000件測定しました。送信前追加負担は機器間の総遅延ではありません。

| 指標（ms）         |   Full | Filtered不一致 |
| ------------------ | -----: | -------------: |
| 送信前追加負担 P95 | 0.0929 |         0.0747 |
| 送信前追加負担 P99 | 0.1364 |         0.1143 |
| 絶対間隔誤差 P99   | 0.1390 |         0.1768 |

送信前追加負担のP99差は0.0221 msです。意図しない欠落・重複・順序逆転・誤転送・誤抑止・予期しない飽和は各0件で、承認済み性能基準を満たしました。上流のタイミング変動は残り、SysEx途中のReal-Time通知は実機未確認です。通常版の全条件や他のWindows環境での性能を保証する値ではありません。

**常駐資源（4-I）**：通常Release版（3,701,248 bytes）をWindows 11 Home 26H2、Core i7-11370H（4コア／8論理CPU）で測定しました。疑似OBSと専用Loopbackを使い、ChainHubプロセスのみを各約5秒、約1秒間隔で観測した区間末の値です。

| 状態                | Private Bytes（MiB） | Working Set（MiB） |
| ------------------- | -------------------: | -----------------: |
| 基本常駐            |                2.004 |             14.402 |
| OBS接続アイドル     |                2.035 |             12.559 |
| MIDI接続アイドル    |                3.098 |             16.340 |
| OBS・MIDI・OSC共存  |                3.145 |             16.813 |
| WebUI閉鎖・適用後   |                9.438 |             49.148 |
| 代表Chain・転送動作 |                9.348 |             49.121 |
| 負荷終了後          |                9.348 |             49.121 |

代表動作時のCPU使用率は全論理CPUに対する区間平均で0.273%でした。アイドル時にCPU時間の増加は検出されませんでしたが、消費が厳密にゼロという意味ではありません。初回WebUI起動後はタブを閉じても資源使用量が増えた状態が続きました。短時間の観測では継続的な増加は見られず、長時間の安定性は未確認です。

終了指示からプロセス終了までは基本常駐で約18.3 ms、OBS接続で約39.8 ms、MIDI接続で約38.1 ms、WebUI・OBS・MIDI・OSC共存で約48.3 msでした。4条件とも終了コード0で、プロセスの残存はありませんでした。これらは測定条件下の実績で、終了時間の上限ではありません。

</details>
