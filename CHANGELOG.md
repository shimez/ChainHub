# Changelog

## 1.6.1 — 2027-01-02 ([BOOTH](https://shimez.booth.pm/items/9451683))

- Empty lists now point to the buttons for creating a chain or trigger and importing chains. / 一覧が空のとき、ChainやTriggerの作成、Chainのインポートに使うボタンを案内します。
- Search by chain or folder name when choosing a target for a trigger or Call Chain, including inside loops. / Triggerの実行先とCall Chainの呼び出し先を、Chain名やフォルダ名で検索できます。Loop内でも使えます。
- The creation and folder buttons above Action Chains and Triggers now line up when you switch tabs. / Action ChainsとTriggersで一覧上部の作成ボタンとフォルダボタンの位置を揃えました。
- MIDI actions list Note On → Off immediately after Note Off and explain the hold time and what happens if you stop the chain. / MIDI ActionでNote Offの次にNote On → Offを配置し、保持時間とChain停止時の動作の説明を整理しました。
- ChainHub checks GitHub for updates when you open the WebUI or select Check now in About. A dot on About signals an update. Open About for release notes and the BOOTH download page. / WebUIを開いたときとAboutの「今すぐ確認」でGitHubに接続します。更新があるとAboutに丸印が付き、変更内容とBOOTHの配布ページを開けます。

## 1.6.0 — 2027-01-02 ([BOOTH](https://shimez.booth.pm/items/9451683))

- Organize Action Chains and Triggers in separate folders. Use the ⋯ menu or drag items to change their display order without changing execution order. / Action ChainsとTriggersをそれぞれフォルダで整理できます。⋯メニューやドラッグで表示順を変えても、実行順は変わりません。
- Choose Note On → Off in a MIDI action to send both messages and set the hold time in milliseconds. Sharing a chain that uses this action requires JSON v4. / MIDI ActionのNote On → Offで両メッセージを送り、保持時間をミリ秒で指定できます。このActionを含むChainの共有にはJSON v4を使います。
- The Action Chains list now shows the action count without the Ignore/Restart label. Check or change that setting in the editor. / Action Chains一覧ではAction数を表示し、Ignore／Restartの表示を省きました。設定の確認・変更は編集画面で行えます。

## 1.5.1 — 2026-12-30

- Added the ability to open the WebUI by double-clicking the system tray icon. / タスクトレイアイコンのダブルクリックでWebUIを開けるようにしました。
- Added the ability to create a Trigger targeting an Action Chain directly from its editor. / Action Chain編集画面から、そのAction Chainを実行するTriggerを追加できるようにしました。

## 1.5.0 — 2026-12-29

- Follow an input through its Action Chain outputs and MIDI Pass Through in Monitor. / Monitorで、入力からAction Chainの出力やMIDI Pass Throughまでを時系列でたどれます。
- Choose which directions to capture, filter the timeline and copy displayed events, including keyboard events when enabled. / 収集方向を選び、表示を絞り込んでコピーできます。明示的に参加したKeyboardの入出力も対象です。
- Keyboard monitoring now shares the 10-minute Monitor limit. Trigger detection still lasts up to 60 seconds. / Keyboardの監視もMonitorと共通の最大10分になりました。Trigger自動検出は引き続き最大60秒です。

## 1.4.0 — 2026-12-27

- Check incoming OSC, MIDI and optional keyboard events in Input Monitor, even when no trigger matches. / Input Monitorで、Triggerに一致しない入力も含め、OSC・MIDIと任意で有効にしたKeyboardの入力を確認できます。
- Detect an input to fill in trigger conditions, including OSC argument types and values. / 機器の操作からTrigger条件を自動検出できます。OSCでは引数の型と値も反映します。
- Choose detection or manual setup in Add Trigger. Review the selected chain before saving. / 「Triggerを追加」から自動検出と手動設定を選べます。選択中のChainが実行先になり、保存前に確認・変更できます。

## 1.3.0 — Unreleased / 公開日未定

- Send HTTP requests to apps on this PC. Save credentials and allow requests per profile. / HTTP Requestで同じPCのアプリを操作できます。接続先ごとに認証情報と送信許可を設定できます。
- Choose from nine VLC controls and map a MIDI fader to volume. / VLCの9操作を一覧から選び、MIDIフェーダーで音量を調整できます。
- Choose whether an HTTP Request or OBS action stops the chain on failure. Safety checks still apply. / HTTP RequestとOBSで、失敗時にChainを停止するかをActionごとに選べます。安全上必要な停止は維持されます。
- Register separate ports on supported USB MIDI devices and reconnect to the original port when identified. / 対応するUSB MIDI機器の複数ポートを個別に登録し、元のポートを識別できたときに自動で再接続できます。
- Share chains using JSON v3 and assign local HTTP profiles on import. Versions 1 and 2 remain supported. / 交換JSON v3に対応し、取り込み時にHTTP接続先を割り当てられます。v1・v2も引き続き使用できます。

## 1.2.1 — Unreleased / 公開日未定

- The Japanese WebUI now calls the action **Stop Other Chains**, matching the English name, and clarifies which keys it releases. / 日本語WebUIのAction名を英語と同じ **Stop Other Chains** に統一し、解除するキーの説明を明確にしました。
- Updated the README, Quick Start and User Guide to explain how to get started and share chains. / README、Quick Start、利用ガイドで、製品の紹介や使い始め方、Chainの共有手順を整理しました。
- Execution behavior and the configuration and exchange formats are unchanged. / 実行動作と設定・交換形式の仕様に変更はありません。

## 1.2.0 — 2026-12-23

- Send keystrokes to the active app, hold and release keys, and control media or volume. Keyboard output starts off and requires confirmation. / アクティブなアプリへのキー送信、押し続け・解除、音量・メディア操作に対応しました。キーボード出力は初期状態で無効で、有効化時に確認が必要です。
- Release held keys from Settings or the tray. The **Stop All Chains** action is now **Stop Other Chains**. It releases all keys held by ChainHub and continues the issuing sequence after resynchronization. The tray command **Stop All Chains** stops every chain and releases held keys. / 設定画面とトレイから緊急キー解除ができます。従来のStop All Chains Actionは「他のChainを停止」に改称しました。全保持キーを解除し、再同期後に実行元が続行します。トレイのStop All Chainsは全実行を停止し、保持キーを解除します。
- JIS and ASCII key labels are remembered across restarts. Export uses JSON v2 if the chain or a dependency includes a Keyboard action; otherwise it uses v1. / JIS・ASCIIの表示配列は再起動後も維持されます。呼び出し先を含めてKeyboard ActionがあればJSON v2、それ以外はv1で共有します。
- Before enabling output or saving a Keyboard action, keep a backup. Versions through 1.1.1 cannot load those settings. / 出力を許可した設定やKeyboard Actionを含む設定は1.1.1以前で読めません。変更前に控えを保管してください。

## 1.1.1 — 2026-12-22

- Fixed an issue that prevented creating the first virtual MIDI port pair (Loopback) when no MIDI 1.0 ports were present. / MIDI 1.0ポートが存在しない環境で、最初の仮想MIDIポート（Loopback）を作成できない不具合を修正しました。

## 1.1.0 — 2026-12-22

- Export an Action Chain and all the chains it calls in one JSON file. Share it between Full and Trial editions. / 選択したAction Chainと、そこから呼び出すすべてのChainを1つのJSONファイルにエクスポートし、Full EditionとTrial Editionの間で共有できます。
- Import chains as independent copies, reassign MIDI outputs and review OSC destinations before adding them. / インポート時にMIDI出力先を割り当て直し、OSC送信先を確認して、既存のChainから独立したコピーを追加できます。

## 1.0.1 — 2026-12-21

- Clarified button labels for capturing hotkeys and adding MIDI devices in the Japanese and English WebUI. / 日英のWebUIで、ホットキー登録やMIDIデバイス追加のボタン名をわかりやすくしました。
- Clarified how Action Chains run, how to test OBS connections, and how to configure MIDI devices and apply settings. / Action Chainの実行、OBSの接続テスト、MIDIデバイスの設定、保存・適用に関する説明を見直しました。
- MIDI Pass Through conditions now use the same message and field names as the MIDI Trigger editor. / MIDI転送条件のメッセージ名と項目名をMIDI Trigger編集画面の表記に統一しました。
- The English WebUI now separates Trigger names and OBS request names with commas. / 英語表示で、複数のTrigger名やOBSリクエスト名を半角コンマとスペースで区切るようにしました。
- Updated the user guides and screenshots to match the WebUI. / WebUIの表記に合わせて利用者ガイドと掲載画像を更新しました。

## 1.0.0 — 2026-12-20

Initial release. / 初回正式版の機能一覧です。

- Start reusable Action Chains from OSC, MIDI or global keyboard shortcuts. / OSC・MIDI・グローバルホットキーから共通のAction Chainを起動できます。
- Send OSC and MIDI, control OBS over WebSocket, and map input values to action parameters. / OSC・MIDI送信とOBS操作を組み合わせ、入力値を変換して利用できます。
- Use Wait, Loop, Call Chain and Stop All Chains to control execution. Choose Ignore or Restart for repeated input. / Wait・Loop・Call Chain・Stop All Chainsで実行を制御し、再入力時の動作をIgnoreまたはRestartから選べます。
- Connect USB, Bluetooth LE and loopback MIDI ports, manage a temporary virtual MIDI port pair and forward messages independently with MIDI Pass Through. / USB・BLE・LoopbackのMIDI接続、仮想MIDIポートの一時ペアの管理、Chainの実行から独立したMIDI Pass Throughに対応します。
- Edit chains and triggers, enable individual keyboard shortcuts, and review save and connection status in the local WebUI. / 同一PCのWebUIでChainやTriggerを編集し、キーボードショートカットを個別に有効化できます。保存状態や機器の接続状況も確認できます。
- Switch the WebUI between Japanese and English without losing unsaved edits. Full and Trial remember the same language choice. / 未保存の編集を保ったまま、WebUIを日本語と英語で切り替えられます。選択した言語はFullとTrialで共有されます。
- ChainHub runs in the background on Windows. Open the WebUI, check diagnostics or stop all chains from the system tray. Startup at sign-in is optional. / Windowsに常駐し、タスクトレイからWebUIを開いたり、診断情報を確認したり、全Chainを停止したりできます。サインイン時の自動起動も設定できます。
- Full Edition and Trial Edition share settings. Full has no time limit. After 60 minutes, Trial restricts new starts from triggers while running chains and MIDI Pass Through continue. / Full EditionとTrial Editionで設定を共有できます。Fullは時間制限なし、Trialは起動から60分後にTriggerによる新規起動を制限します。実行中のChainとMIDI Pass Throughは継続します。
