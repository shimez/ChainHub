# Changelog

## Unreleased — 1.0.0

First release in preparation. / 初回正式版に向けた公開前の機能一覧です。

- Start reusable Action Chains from OSC, MIDI or global keyboard shortcuts. / OSC・MIDI・グローバルホットキーから共通のAction Chainを起動できます。
- Send OSC and MIDI, control OBS over WebSocket, and map input values to action parameters. / OSC・MIDI送信とOBS操作を組み合わせ、入力値を変換して利用できます。
- Sequence actions with waits, finite loops, calls, retrigger rules and stop controls. / 待機・有限ループ・呼び出し・再起動ルール・停止で実行を制御できます。
- Connect USB, Bluetooth LE and loopback MIDI ports, forward messages independently and manage a temporary standard pair. / USB・BLE・LoopbackのMIDI接続、独立した転送、一時標準ペアの管理に対応します。
- Edit chains and triggers, enable individual keyboard shortcuts, and review save and connection status in the local WebUI. / 同一PCのWebUIでChainやTriggerを編集し、キーボードショートカットを個別に有効化できます。保存状態や機器の接続状況も確認できます。
- Switch the WebUI between Japanese and English without losing unsaved edits. Full and Trial remember the same language choice. / 未保存の編集を保ったまま、WebUIを日本語と英語で切り替えられます。選択した言語はFullとTrialで共有されます。
- Use the tray menu to open the WebUI, check diagnostics or stop all chains. You can also opt into startup at Windows sign-in. / トレイメニューからWebUIを開き、診断情報の確認や全Chainの停止ができます。Windowsサインイン時の自動起動も設定できます。
- Use the same settings in Trial and Full. Trial limits new starts after 60 minutes. / 両版で設定を共有でき、Trialでは60分経過後に新規起動を制限します。
