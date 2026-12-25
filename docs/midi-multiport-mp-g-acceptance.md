# ChainHub 1.3.0｜MP-G正式受け入れ・技術開発完了

2026年12月25日、AdvisorのMP-G最終評価PASSを受け、人間がA案を採用した。MP-Gを正式に受け入れ、HTTP Request、HTTP Request／OBSの失敗時停止設定、USB MIDI複数ポート対応の技術開発を完了した。新しい技術基準は1.3.0 Full／Trial。1.2.1以前の採用記録と成果物は保持する。

## 採用対象

製品ビルド元HEAD：`4dfdf4da43d434eb79c8020c6c578d90fe5ce385`。MP-Gで固定した次の成果物をそのまま正式採用した。再ビルド、再梱包、加工、差し替えは行っていない。本記録を追加する文書コミットのHEADは正式採用台帳の `approvalRecordHead` に記録し、製品の `productBuildHead` と区別する。

|対象|bytes|SHA-256|
|---|---:|---|
|Full `chainhub.exe`|6,612,992|`F9DB46088904F667D83FEB97122060D6CB51DCA21CC8CFB081C07AA3EB3FE4F7`|
|`ChainHub-1.3.0-Full-win-x64.zip`|2,570,214|`007E167ACA1E096F4EA75FBAF3BF3381EA4455D3271E0AA3984FC662FA7A1A7B`|
|Trial `chainhub.exe`|6,632,448|`46A90DC6E4A6CE8281EE277D69B289284ABE0EBD2A758B54921C6C034BB57965`|
|`ChainHub-1.3.0-Trial-win-x64.zip`|2,575,451|`B3C437CF9949157C31744E727D6FB2B7596A513FB80114B39E2A9A382E231057`|

生成・梱包・候補台帳と承認CSVを照合。両ZIPのCRCを検査し、新しい検査用フォルダーに独立展開して各18件の内容・サイズ・SHA-256を原本と照合した。実行ファイルのVersion、Edition、埋込HEADは両版とも一致した。MP-G審査ZIP（SHA-256 `6E76795BA11E9ACC141BCF8A77E1C0E20E6C75C1BE718AEB4640F9E052D3D05F`）の全189件も原本と一致した。

## 承認文書と引き継ぎ

[基本仕様書](phase5-specification.md) v0.2.10、[技術設計](phase5-technical-design.md)・[開発計画](phase5-development-plan.md)・[検証計画](phase5-verification-plan.md) 各v0.2.11をApprovedとして確定した。[MP-F受け入れ](midi-multiport-mp-f-acceptance.md)までの判定を継承する。

- D-R01は限定受容。期限超過の観測最大83 msは保証上限ではない。D-R02は[MP-E実機確認](midi-multiport-mp-e-acceptance.md)によりHOLD解除・対応完了。
- 高頻度入力で全要求の到達や最新値の反映は保証しない。Trial高速操作時の途中2件未達は原因未特定のまま受容する。
- MP-D-R06：長期資源安定性は継続観察。MP-D-R07：設定再適用時間の増加は保守事項。MP-D-R08：ChainPad USB・OVOは実機未確認。
- その他の既存HOLD・限定受容・未確認事項を維持する。今回の最終照合で実機試験や長時間試験の判定は変更していない。

正式タグ、GitHub Release、BOOTH更新、外部配布・公開は承認範囲外。公開日は確定していない。
