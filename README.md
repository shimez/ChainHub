# ChainHub

ChainHubは、OSC受信をきっかけにAction Chainを実行するWindows常駐アプリです。\
2026年12月13日、コア機能（1-A）・設定用WebUI（1-B）・統合検証（1-C）が完了し、Phase 1全体が正式に受け入れられました。OSC送信、Wait、Stop All Chainsに対応しています。

2026年12月14日、統合検証（2-F）が完了し、Phase 2全体が正式に受け入れられました。WebUIで、別のChainを呼び出す「Call Chain」と、指定回数だけ処理を繰り返す「Loop」を組み合わせて設定できます。

WindowsのRust開発環境（stable MSVC、Visual C++ビルドツールとWindows SDK）で、
プロジェクト直下から `cargo build --release --locked` を実行します。
`target\release\chainhub.exe` を起動すると、ウィンドウを開かず通知領域に常駐します。
アイコンが見えない場合は、通知領域の隠れているアイコンを表示してください。
通知領域のChainHubアイコンを右クリックすると、バージョンと動作状態を確認できます。`Status Details` で詳細を表示し、`Reload Configuration` で設定を再読み込みできます。`Stop All Chains` は実行中のChainを停止し、`Exit` はアプリを終了します。

`Open WebUI` を選ぶと、このPCからのみアクセスできる設定画面が既定のブラウザで開きます。
`Action Chains`、`Triggers`、`Settings` の3タブで設定を編集し、画面右上で動作状態を確認できます。
「保存・適用」で全タブの変更を一括保存し、適用時に実行中のすべてのChainを停止します。保存に成功して適用に失敗した場合は、原因を解消してから保存済み設定を再適用できます。
