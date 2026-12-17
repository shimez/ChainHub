# ChainHub

ChainHubは、OSC受信をきっかけにAction Chainを実行するWindows常駐アプリです。\
2026年12月13日、コア機能（1-A）・設定用WebUI（1-B）・統合検証（1-C）が完了し、Phase 1全体が正式に受け入れられました。OSC送信、Wait、Stop All Chainsに対応しています。

2026年12月14日、統合検証（2-F）が完了し、Phase 2全体が正式に受け入れられました。WebUIで、別のChainを呼び出す「Call Chain」と、指定回数だけ処理を繰り返す「Loop」を組み合わせて設定できます。

2026年12月14日、WebUIの改善と統合確認（2.1-F）が完了し、Phase 2.1全体が正式に受け入れられました。

2026年12月16日、OBS WebSocket v5（RPC 1）に対応し、Phase 3全体（3-A～3-F）が正式に受け入れられました。OSC受信をきっかけに、シーン切り替えやミュート、音量調整などのOBS Action（保存形式は19種類の `operation`、画面では31の操作選択肢）をWait・Loop・Call Chainなどと組み合わせて実行できます。

WindowsのRust開発環境（stable MSVC、Visual C++ビルドツールとWindows SDK）で、
プロジェクト直下から `cargo build --release --locked` を実行します。
`target\release\chainhub.exe` を起動すると、ウィンドウを開かず通知領域に常駐します。
アイコンが見えない場合は、通知領域の隠れているアイコンを表示してください。
通知領域のChainHubアイコンを右クリックすると、バージョンと動作状態を確認できます。`Status Details` で詳細を表示し、`Reload Configuration` で設定を再読み込みできます。`Stop All Chains` は実行中のChainを停止し、`Exit` はアプリを終了します。

`Open WebUI` を選ぶと、このPCからのみアクセスできる設定画面が既定のブラウザで開きます。

### MIDI Pass Through（開発版）

Settings → MIDI Devices で入力と出力を登録し、入力ごとに Pass Through を選んで「保存・適用」します。どのモードでも有効な MIDI Trigger による Chain 起動判定は続きます。

- **Off**（初期値）：転送しません。
- **Full Pass Through**：対象の短文をそのまま転送します。
- **Filtered Pass Through**：有効な MIDI Trigger に一致した短文だけを転送から除きます。Chain が起動しなかった場合や失敗した場合も同じです。

転送先は各入力につき1出力です。複数入力と MIDI Action は同じ出力で受付順に合流します。例えば `ChainHubInternal` に転送し、ペアの `ChainHubExternal` を外部アプリで受信します。入力に戻る配線は避けてください。確認できた循環は拒否または休止しますが、外部アプリなど未知の経路は検出できません。

Channel Voice 全7種と定義済みの System Common・Real-Time 短文（System Reset を含む）を転送します。SysEx・単独 EOX は対象外です。Velocity 0 の Note On は判定時のみ Note Off として扱います。Note On／Off の片側だけの抑止、ペダル操作、切断などで発音が残ることがあります。警告は同じ Channel・Note の片側にだけ条件がある場合が対象で、Velocity の部分差は検出しません。自動補完・自動再送はありません。Stop All Chains でも転送は続きます。転送を止めるには Off を適用してください。

### 設定の編集

`Action Chains`、`Triggers`、`Settings` の3タブで設定を編集し、画面右上で動作状態を確認できます。
`Action Chains` では階層番号と挿入ガイドを見ながらActionやLoopをドラッグ＆ドロップで移動でき、Loopは中身ごと複製できます。Call Chainの候補には循環参照で選べない理由が表示され、入力エラー時には修正箇所を確認できます。
OSC ActionのAddressは自由入力のほか、VRChat用カタログ（11カテゴリ・112件）から選べます。複数引数にも対応し、推奨構成の生成や引数の上下移動ができます。

`Settings` ではOBSの接続先と認証情報を設定し、保存前に接続をテストできます。保存するパスワードはWindowsのDPAPIでユーザー単位に保護します。OBS連携を有効にすると接続を維持し、通信が途切れた場合は自動で再接続を試みます。`Action Chains` のOBS Actionでは、適用中の接続からシーンや入力などの候補を取得でき、手入力も可能です。

「保存・適用」で全タブの変更を一括保存し、適用時に実行中のすべてのChainを停止します。保存に成功して適用に失敗した場合は、原因を解消してから保存済み設定を再適用できます。

OBS Studio 33.0.3／obs-websocket 5.7.6で接続・認証、候補取得、代表的な制御と再接続を確認しました。実機でのメディア再生と、配信・録画・仮想カメラ・リプレイバッファの実出力は未確認です。

Phase 3のRelease版は3,100,160 bytes（約2.96 MiB）です。Windows 11の単一環境でWebUI起動前に測定したPrivate MemoryはOBS無効時1.949 MiB、実OBS接続時2.066 MiBでした。実OBSに接続した状態で操作せずに待機したときのWorking Setは12.504 MiBで、約6秒間にCPU時間の増加は検出されませんでした。短時間の参考値であり、長時間稼働時の安定性を保証するものではありません。
