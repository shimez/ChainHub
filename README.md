# ChainHub

ChainHubは、OSC受信をきっかけにAction Chainを実行するWindows常駐アプリです。\
2026年12月13日、Phase 1-A（コア機能）の実装・検証が完了し、正式に受け入れられました。OSC送信、Wait、Stop All Chainsに対応しています。

WindowsのRust開発環境（stable MSVC、Visual C++ビルドツールとWindows SDK）で、
プロジェクト直下から `cargo build --release --locked` を実行します。
`target\release\chainhub.exe` を起動すると、ウィンドウを開かず通知領域に常駐します。
アイコンが見えない場合は、通知領域の隠れているアイコンを表示してください。
通知領域のChainHubアイコンを右クリックすると、バージョンと動作状態を確認できます。`Status Details` で詳細を表示し、`Reload Configuration` で設定を再読み込みできます。`Stop All Chains` は実行中のChainを停止し、`Exit` はアプリを終了します。
