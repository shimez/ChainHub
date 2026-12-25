# ChainHub 1.3.0候補　HTTP Request工程D正式受け入れ（MP-F）

2026-12-25、人間のMP-F指示に基づき、HTTP工程A～Dと複数ポートMIDI対応MP-A～Eの要求・設計・検証・承認を総合照合し、**HTTP工程D全体の正式受け入れ**を記録する。基準HEAD `17f816bf2752e2930870f5178f16d3eb7e3cd37b`。工程D初回審査ZIP SHA-256 `F797E7306C349EE759D7470738D512545B0825677216EBA5A659B6740BCFE05F`。技術評価は実施範囲でPASS。

## 承認の経緯

- 工程Aで汎用通信とVLCを調査。工程B審査資料の `ACCEPTANCE-A.md` にA受け入れを記録。[B受け入れ・C1](http-request-c1.md)で非同期WinHTTPを採用し、B-S01～06・B-D01～05・B-P01～02・B-V01～13を開発基準とした。
- [C1受け入れ・C2](http-request-c2.md)、[C2受け入れ・C3](http-request-c3.md)、[C3追加改善を含む受け入れ](http-request-c3-acceptance.md)を経て、工程Dで両版の通信・実行・交換・実VLC・実OBS代表操作・性能を評価。C2-R01は正常HTTPS、C2-R02は測定範囲で確認完了。D-R01は期限遅延を限定受容した。
- 初回DでDMK25Proの2入力が共通UMPにより選択不能となりD-R02を保留。[MP-A受け入れ・MP-B設計承認](midi-multiport-mp-b.md)、[MP-C1](midi-multiport-mp-c1-acceptance.md)、[MP-C2](midi-multiport-mp-c2-acceptance.md)、[MP-D](midi-multiport-mp-d-acceptance.md)、[MP-E](midi-multiport-mp-e-acceptance.md)の受け入れを順に照合。MP-S01～09・MP-D01～09・MP-V01～09を追跡し、実製品両版から実VLCへの制御成立と人間評価によりD-R02を解除した。

## 受け入れ範囲

|対象|成立した範囲|
|---|---|
|HTTP Request・VLC|5メソッド、値変換・動的入力、非同期4枠、VLC 9操作と音量支援。通信成功と外部状態を区別する。|
|接続先・認証・許可|明示ポート付き127.0.0.1、4認証方式、ユーザー単位DPAPI、明示許可・変更時の再確認、自己宛防止、送信前の起点照合。|
|HTTP／OBS|Actionごとに失敗時停止を選択。既定ON、OFFでも保護停止は維持。Loop・Call、停止・再適用、既存経路と共存。|
|MIDI|厳格なUSB複数ポート識別、排他、監視・再接続、登録単位のTrigger・Action・Pass Through。Manualとusb_groupの同方向併用制限を維持。|
|保存・交換・WebUI|Schema Version 1の拡張と原本退避、交換v1～3の選択、両Edition間の再割当。日英の検索・認証・送信許可・カタログ編集を確認。|
|既存機能|OSC・Keyboard・OBS・MIDI、Trial満了時の既存処理・新規起動制御、Full／Trialの回帰を実施範囲で受容。|

MP-E記載の未達・資源・保守・未確認事項を継承する。実OBS全操作、OS異常、非搭載環境、長時間・高負荷等は従来の確認範囲を超えて判定しない。今回明示したもの以外の既存HOLD・限定受容・未確認は変更しない。

正式採用版は1.2.1 Full／Trial。製品修正、Approved管理4文書改訂、版更新、配布候補生成、タグ、公開は行っていない。MP-F審査資料を提出して停止し、Advisor独立レビューと人間のMP-G着手承認を待つ。
