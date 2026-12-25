# 1.3.0候補　工程C3追加改善・改訂案（Draft）

2026-12-25。基準 `bc47ebe26186366512faf646959d503fcb8c5a8e`。次の追補を提案する。工程BのDraftと1.2.1 Approved原本は維持。審査・受け入れ前。

## 基本仕様 v0.2.10 への追補案

|対象|利用者から見た動作|
|---|---|
|H-R01 / B-S04|OBSとHTTPで「保存済みを維持」「設定・変更」「削除」を使用。英語は Keep saved password / Keep saved credentials、Set / Change、Remove。「入力した設定で接続テスト」(Test connection with these settings) は保存・適用とは独立。HTTPはTCP/TLSの成否だけを表示する。|
|H-R02 / B-S05|OSC、OBS、HTTP Requestの一覧を「一覧から選択」(Select from list) に統一。操作対象は各欄から判断できるようにする。|
|C3-R01 / B-S05|初期リクエストは直接反映。同一操作は現在の入力を残す。他の内容を置き換える場合、対象操作と失われる項目を示し、明示確認後に反映。取消時は編集内容を維持。接続先・タイムアウト・失敗時停止は常に引き継ぐ。|
|C3-R02 / B-S06|正式定義と一致する公開固定文字列を共有内容に含め、確認を必須とする。利用者入力の固定文字列は従来どおり既定で除外。ローカルファイルは受け手が再指定。プロファイルは明示再割当し送信許可を解除する。|

## 技術設計 v0.2.11 への追補案

一覧の判定には同梱のVLC定義を使用。再選択はメソッド、パス、追加ヘッダー・本文の有無、クエリの件数・順序・名前と固定コマンドで照合する。パラメーターを独自に編集していても同じ操作なら初期化しない。追加行などがある場合は置換確認へ進む。初期値は GET `/`、クエリ・追加ヘッダー・本文なし。履歴やカタログIDは保存しない。

共有時はさらに可変項目が簡易編集で認識できる形式か検査する。合致しても自動で含める固定文字列は正式定義のリテラルだけ。例えば `command=volume` は対象、`input=file:///…` は対象外。手入力でも定義と同一なら同じ公開値として扱う。構造の不一致時は通常の文字列確認に戻す。Rust側の秘密・禁止項目検査と確認後の再検査、v1／v2／v3選択条件は維持。JSONモジュールをWebUIと単体試験で共用する。

## 開発計画・検証計画 各v0.2.11 への追補案

C3再審査に日英の用語・操作対照と以下の回帰を追加。B-V10は9操作の往復、偽ID・変更値・追加項目、ローカルファイル再指定、秘密・許可の除外、両Edition間での再割当。B-V11は初回選択、同一操作の固定値・動的参照、別操作の確認・取消、認証情報とテスト結果、通常幅・狭幅の表示。既往の用語追補を継承し、Action名は両言語で **Stop Other Chains**、トレイの **Stop All Chains** と区別する。工程Dの実機・性能・統合判定は別途承認後。

## 利用者ガイド・画面例の更新案

**日本語**　Settings → HTTP で接続先を追加します。URLや認証条件を変更する場合は、認証情報を再設定または削除してください。「入力した設定で接続テスト」では認証や操作を行いません。HTTP Request の「一覧から選択」で操作を検索します。共有前にパスや値を確認してください。受け取った側は接続先を選び直し、必要なファイルを指定してから送信を許可してください。

**English**　Add a profile in Settings → HTTP. If you change the URL or authentication settings, enter the credentials again or select **Remove**. **Test connection with these settings** checks TCP/TLS only. It does not authenticate or run an operation. In HTTP Request, choose **Select from list** and search for an operation. Review paths and values before sharing. After importing, assign a local profile and specify any required files before granting permission.

OBSのパスワード操作・候補選択と英語版OSCの旧ボタン名も上記の表記に合わせ、該当画面例を正式更新時に差し替える。既存公開用画像はこの工程で変更しない。
