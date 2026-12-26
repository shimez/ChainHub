# ChainHub 1.4.0 工程E 正式受け入れ記録

2026年12月27日、Advisor総合技術評価PASSに基づき、人間がA案を正式採用し、工程Eを正式に受け入れた。基準HEAD `d0c505582aecbdf71c0f471aa2cd79c84438bc80`。審査資料 `ChainHub-1.4.0-E-Advisor.zip` SHA-256 `884252A2D1F6F0DC4837CA6FD5677E471B28B6788FB2E1F6275620B4E3BD4690`。IM-S01～08、IM-D01～08、IM-V01～08の総合照合成立。残存必須製品修正0件、追加必須試験0件。

## 工程と判断

- A：入力経路と隔離PoCを受け入れた。転送停止案のNote Off欠落を記録し、B-DEC-01で人間がMIDI転送継続（D案）を選択。
- B：A-R01～06の補完、仕様設計、検証数値と分割を承認。B-R01のOSCキュー確認、B-R03のWorker共有、B-R04の監視注意を実装・確認。B-R02は追加調査完了、B-L01は限定受容。
- [C](input-monitor-c-acceptance.md)：C1-R01・02の境界無効化と他タブ状態、C2-R01～05の選択・遅着防止・同意・上限・日英UIに対応。C3-R01の期限同期、H01～03のChain件数・対象要約・Exact Match、H04配置統一、H05単一入口と重複リンク撤去、H05-R01・02の主タイトル・初期値共通化を受け入れた。人間の最終操作性評価PASS。
- [D](input-monitor-d-acceptance.md)：中間、追加、最終限定の原本を保持。D-R01対応完了、02原HOLD維持・限定受容・保守移管、03実施範囲成立・一部限定受容、04測定PASS、05実施範囲PASS、06代表実環境PASS。全体HOLD解除。初回不成立・超過を再試験で上書きしない。
- E：上記審査12本の照合と全指摘の処置を採用。実装変更なし。以下の最終追跡はFull／Trial共通。個別の実施範囲と保守事項はD正式記録とE資料のTRACE・DECISIONS・HANDOFFを継承する。

|要求／設計／検証|実装と判定根拠|受け入れ範囲|
|---|---|---|
|IM-S01／IM-D01／IM-V01|inputs・core・engineの受付世代。D admission・continuity|Learn新規起動抑止、先行Run継続、遅延起動なし|
|IM-S02／IM-D02／IM-V02|WinRT・Routerの照合と転送、独立受信と混在列|Full／Filteredと出力FIFO維持|
|IM-S03／IM-D03／IM-V03|inputs/historyとWebUI。observe・実入力|100件・100 KiB・60秒、未一致・無効を含む観測|
|IM-S04／IM-D04／IM-V04|inputs.js、app.jsの共通初期化。exact・persist|16候補、選択中Chain、ON、明示保存前の非実行|
|IM-S05／IM-D05／IM-V05|keyboard/monitor・worker。emergency・D-R06|一時参加と共有、代表ロック・S4解除|
|IM-S06／IM-D06／IM-V06|inputs・webui/api。競合・期限・D-R05|排他と復帰確認。旧ping未応答の原因未確定|
|IM-S07／IM-D07／IM-V07|履歴破棄・コピー除外、旧資格拒否|観測履歴を永続化しない。保存した条件は別|
|IM-S08／IM-D08／IM-V08|回帰・交換・反復・D-R04|性能成立、連続増加とTrial正味時間不足を限定受容|

## 工程F着手承認と残存事項

管理4文書を最終承認候補に改訂し、日英文書・図・画像、1.4.0版更新、正式候補生成・検証・固定と対象変更のmain反映を承認。実行仕様・WebUIは維持。現行正式採用は[1.3.0 Full／Trial](midi-multiport-mp-g-acceptance.md)。管理文書のApproved確定と1.4.0技術採用は工程Gの人間判断待ち。公開は別承認。

一時監視の5区間連続増加、長期上限・収束性・リーク不存在の未証明を保守へ継承。OSC再同期中は入力を破棄し得る。Trial BLE復帰、S0単独、Win32入力デスクトップ切替の網羅は未確認。Trial正味3598.10秒の不足は実満了確認に基づく限定受容。旧HTTP工程の同名ID、MP-D-R06～08ほか1.3.0以前のHOLD・限定受容・未確認事項を維持する。
