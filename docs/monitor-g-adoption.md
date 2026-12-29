# ChainHub 1.5.0 技術的正式採用・技術開発完了記録

2026年12月29日、人間が[工程F](monitor-f-acceptance.md)のAdvisor最終レビューを受けてA案を採用した。指定された固定値との最終照合が成立したため、**ChainHub 1.5.0 Full／Trialを同日付で技術的正式採用**した。[承認範囲](monitor-150-scope.md)の工程A～Gおよび技術開発を完了した。

1.4.0は人間の申告に基づき2026年12月27日公開済み。1.5.0は2026年12月29日を公開日として人間が決定した。**1.5.0の実配布は未確認**。BOOTHでの配布実績とGitHubのタグ・Releaseは別に管理する。工程Gでは外部配布、BOOTH操作、正式タグ・Release作成を実施していない。

## 正式採用成果物

Windows x64 MSVC・動的CRT・未署名。各ZIPは `chainhub.exe`、日英Quick Start、LICENSE、第三者通知、licenses配下を含む18件。各版でCRC、独立展開後の全件SHA-256と原本、版、Edition、埋込HEAD、権利文書、個人環境情報・秘密情報パターン、固定物の読み取り専用属性を照合した。

|ファイル|bytes|SHA-256|
|---|---:|---|
|Full / `chainhub.exe`|6,994,944|`B9E513B7C80D28D874D44EC87EF2A797832C7229001392F13885700011EF34EC`|
|`ChainHub-1.5.0-Full-win-x64.zip`|2,702,375|`0D3B20C473B1E48887329A3F7DF3CDF322FB4B3F43C0A8AB8A61FEDCB5E01CAD`|
|Trial / `chainhub.exe`|7,019,008|`8AAE85F0F644637B59789F7A874FCD40831DF2B7DE1068144757A8AA05A3F3B3`|
|`ChainHub-1.5.0-Trial-win-x64.zip`|2,714,354|`17D9C600DCE3F8391D6B19E6C3C9EA0BF1E2CA62072665947F58DA3946BFB4FB`|

- DR3検証済み実装：`6d97f96fd415ab8cc42278337ad6342b461fb120`。
- 正式生成元・exe埋込HEAD：`82c5cee8a780a173cc0215df1c3c558b7755c90b`。
- 本記録の反映コミット：正式採用台帳 `target/mt-g/acceptance/adopted.json` の `approvalRecordHead` に完全値を記録。生成元と区別する。F固定物の再ビルド・再梱包・加工・差し替えなし。

## 工程完了と管理文書

|工程|正式な到達点|
|---|---|
|A、[B1・B1R](monitor-b1-b1r-acceptance.md)|調査、PoC、仕様・設計、日英画面案を受け入れ。|
|[C1](monitor-c1-acceptance.md)・[C2](monitor-c2-acceptance.md)|入出力統合Monitorの実装・操作性を受け入れ。B2・C3は承認済み範囲から除外。|
|[D・DR1～DR3-R](monitor-d-acceptance.md)、[E](monitor-e-acceptance.md)|正式PASS・総合性能資源HOLD解除を維持。実施範囲と個別判定を継承。|
|[F](monitor-f-acceptance.md)|全12項目正式受け入れ。必須製品修正・追加必須試験なし。|
|G|固定物照合、両版採用、管理4文書承認、公開日反映、台帳・保守引き継ぎ。|

[基本仕様](phase5-specification.md)・[技術設計](phase5-technical-design.md)・[開発計画](phase5-development-plan.md)・[検証計画](phase5-verification-plan.md)はすべて2026年12月29日付 v0.2.20 Approved。旧承認履歴・要求・設計・検証基準・判定を維持した。

## 保守と性能比較

`target/performance-baselines/1.5.0-D5/` に歴代9版864条件、`1.5.0-E/` にDR3通常96条件とDR3-R限定追加12測定を保管する。合計972測定。各 `manifest.json` とEの `reuse.md`・`series.json` を起点に、原本ZIP、CSV、比較グラフ、試験器、条件、構成とSHAを照合する。DR3比較表の既存960行やDR3-Rの初回列を重複加算しない。

**`cargo clean` や `target` 一括削除で保護資産を失うおそれがある。** 歴代の正式採用物・台帳、生成・梱包台帳、工程別審査原本、性能基準、F固定物・未採用台帳、G採用記録を削除対象から除外し、事前に承認を得て別媒体への退避と復元照合を行う。今回外部転送は行っていない。延期したAction Chainテスト実行のA-R01～03・調査・PoC・モックは工程A原本で保護し、再開は別承認とする。

将来の比較では通常利用時のCPU、Private Memory・Working Set、通常頻度・高頻度の通信性能、Monitor未使用時への非干渉、終了後の資源回復、通信完全性を重点評価する。監視表示中の負荷は通常時と分け、表示履歴の欠落と独立受信結果も別に判定する。

- 旧入力監視B-L01・Keyboard資源残差の原HOLD・限定受容、D4-03-R01の原超過・限定受容、D6-R01～04の資源・局所遅延・履歴競合・有限時間観測の制約を維持する。
- DR3-R01は初回超過を保持して正式PASS。DR3-R02の表示中5件は原超過を維持して限定受容。MIDI初期疎通不成立・局所的通信遅延の原因は未確定。MIDIはready後の疎通と区別する。
- 長期資源安定性・リーク不存在は未証明。過去の実機未網羅、制御・模擬条件、欠測、その他の個別HOLD・限定受容・未確認事項も元の判定を維持する。

### 正式採用後の改善候補（2026年12月29日追記）

- タスクトレイアイコンのダブルクリックによるWebUI起動。将来の実装候補として記録し、着手は未承認、対象バージョンは未定とする。
