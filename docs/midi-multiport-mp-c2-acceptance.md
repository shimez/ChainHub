# MP-C2正式受け入れ・MP-D着手承認

2026-12-25、Advisor独立レビューの総合技術評価PASSと人間による実機動作・操作性評価PASSに基づき、人間がA案を正式採用しMP-C2を受け入れた。対象HEAD `cae6abb5e925c1000833307b2b061dd7c13591bf`。審査ZIP SHA-256 `89AA6426FCBC615DB12EEB47C84F0F107313D57089D1D27A9C382755EF7ACCB8`。

複数ポートの監視・復帰、既存MIDI経路、HTTP許可と起点の照合、日英WebUIの実装・検証結果を受容。機能確認に問題なし。Manualとusb_groupの同方向併用制限を維持する。WebUIの改善要望はHTTP接続先の送信許可欄の配置（UI-R01）のみ。

MP-DではUI-R01と統合回帰・性能評価（MP-D-R01～05）を承認。現行正式採用版1.2.1 Full／Trial、既存のHOLD・限定受容を維持。HTTP工程DのD-R01は限定受容（83 msは保証上限ではない）。D-R02はDMK25Proの実入力から製品MIDI Trigger、HTTP Request Actionを経た実VLC音量制御の成立までHOLD。MP-Dの正式受け入れ、MP-E以降、工程D全体の受け入れ、正式版準備・公開は別途判断する。
