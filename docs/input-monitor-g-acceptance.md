# ChainHub 1.4.0 技術的正式採用・技術開発完了記録

2026年12月27日、[工程Fの正式受け入れ](input-monitor-f-acceptance.md)と人間によるA案の条件付き承認に基づき、工程GでF-R01・F-R02および固定成果物の一致を確認した。**1.4.0 Full／Trialを技術的正式採用版とし、技術開発を完了した。** 外部公開・配布は未承認。公開日は未確定。1.3.0以前の成果物・台帳は過去の正式採用記録として保持する。

## 固定した成果物

正式生成元 `dbb66a77b28c5a1422551c9cac22b28edbc969ab`、工程F完了時 `3496b2e91b4cfb56569a65c242a3fe5fe1640da0`、概念図復元時 `5eee4c35008b7e2dc00e1e08bd53b568e4e7d30f`。この完了記録を追加したコミットは管理文書と採用記録だけを変更した。製品埋込HEADは生成元を指す。

|Edition・対象|bytes|SHA-256|
|---|---:|---|
|Full exe|6,893,056|`34E343B9FDC99FB3F0FF3B15904A4E9627BA7D00E8DD73406EC3EB0DE1DF4D38`|
|ChainHub-1.4.0-Full-win-x64.zip|2,668,412|`0FB099890F7BCA5227487ECD62A44CEDB65DE3ECADA2C80CCB3C9E124483FC78`|
|Trial exe|6,896,128|`0C6EE11A9E43FB53BCA81F9C0B0F20B2EAC98E27B67902B55AAF0F2D7A58160B`|
|ChainHub-1.4.0-Trial-win-x64.zip|2,667,762|`0075DAFFF91D6C6D0B0B80AC74D0D93958EF0192802A545D057DA03133C67304`|

固定時台帳SHA-256 `EA194C925A80677977108FCEF55DCCC56FBC6192745C0DA01405A94D15986F8F`。両版の生成・梱包・固定台帳、読み取り専用属性、PEの版・Edition・HEAD、CRC・独立展開と各18件の原本、権利資料、個人環境パス・秘密情報パターンを照合。再ビルド・再梱包・差し替えなし。固定時の未採用台帳は履歴として維持し、正式採用台帳を別に作成した。

## F-R01 再起動直後のMIDI受付

**代表条件で成立。** 固定exeと一時Loopbackを使用。起動・再起動各1回、両版計4回。約0.25秒と約1秒のCC7は各回とも転送・Chain出力なし。続く初回診断でも全ポートの接続完了を確認できなかった。WebUIの「MIDI: Connected」を確認後、各回2件、計8件すべてで同値のMIDI転送とChainによるOSC出力を独立受信した。両版で同じ傾向。製品修正不要。

診断表示は全登録ポートの状態を表す。早期入力時点の個別ポート状態、内部の受付開始時刻は特定していない。工程Fの初回未応答は準備中の挙動と整合するが、当時の原因は未確定。起動からの時間保証を追加しない。再発時は診断状態と送信・転送・出力を分けて記録する。

## F-R02 概念図

人間の最終判断に従い、[日本語](assets/flow-ja.svg)・[英語](assets/flow.svg)の概念図を1.3.0正式採用時点の原本に復元した。両言語とも生成元と承認記録時点のバイト列に一致。GitHub実表示と通常幅・縮小幅、リンクを確認。Input Monitor・自動検出はREADME本文、WebUI画像と操作ガイドで紹介する。BOOTHの差し替えなし。

## 正式承認と保守移管

[基本仕様](phase5-specification.md) v0.2.15、[技術設計](phase5-technical-design.md)・[開発計画](phase5-development-plan.md)・[検証計画](phase5-verification-plan.md) v0.2.16をApprovedに確定した。[工程Eの要求追跡](input-monitor-e-acceptance.md)と[工程Dの原判定](input-monitor-d-acceptance.md)を維持し、要求、実行仕様、検証基準は変更していない。

B-L01とKeyboard資源残差の原HOLD・限定受容を維持する。長期の資源安定性・収束性・リーク不存在は未証明。OSCの初回ping未応答は原因未確定で、再同期中の入力破棄はあり得る。Trial BLE再接続、S0単独復帰、Win32入力デスクトップ切替の網羅は未確認。Trial正味3598.10秒の不足は実満了を根拠に限定受容した。[1.3.0以前のHOLD・制約](midi-multiport-mp-g-acceptance.md)も維持する。技術採用は外部公開の承認を含まない。
