# ChainHub Action Chain JSON 交換形式 v1～v4

[English](chain-file.md) · [利用ガイド](user-guide.ja.md#37-action-chainを共有する) · [対応キー](keyboard-keys.ja.md)

起点からLoop内とすべてのCall Chainの呼び出し先を調べ、次の順で形式を決めます。無関係なChainや許可設定は対象外です。

1. MIDI Note On → Offがあればv4（1.6.0以降。1.5.1は非対応）。
2. それ以外でHTTP Request、または失敗時停止がオフのOBSを含む場合はv3（1.3.0以降）。
3. それ以外で `keyboard` を含む場合は全解除だけでもv2（1.2.0以降）。
4. 残りはv1。未対応版や内容と版の不一致は全体を拒否します。

フォルダ、表示順、開閉状態は共有対象外で、形式版に影響しません。取り込む起点と呼び出し先には新しいIDを発行し、未所属の末尾に追加します。出力先とHTTP接続先を割り当て直し、許可を確認してください。保存・適用まで実行設定は変わりません。

## MIDI Note On → Off（v4）

v3の7キーと既存の出力・プロファイル再割当規則を継承し、HTTPなしでも `http_profiles: []` が必要です。分類情報は含めません。`kind: midi`、`message: note_on_off`、`output`、既存の値源による `channel`（1～16）、`note`（0～127）、`velocity`（1～127）、固定整数 `hold_ms`（0～86,400,000）が必須です。Off Velocityは0固定で保存しません。取り込み後も1つのActionです。

検証対象は依存先だけにある場合、Loop・Keyboard・HTTP・OBSとの混在、不要な上位版・過小版、欠落・余剰・重複、出力とCall参照の再割当です。保存元の `product_version` は形式判定に使用しません。

## HTTP Requestと失敗時停止（v3）

[VLC音量の例](examples/volume.chainhub.json)は第3引数を0～127から0～256に変換します。[OBS単独の例](examples/obs-continue.chainhub.json)はシーン切替の通常失敗後も次のWaitへ進みます。実行前に対象と起動元を確認してください。

`http_profiles` はv3・v4で必須で、HTTPのないOBS単独例では空配列です。各枠はファイル内の `id`、中立名 `name`（A～P）、認証方式のヒント `auth_kind`（`none`、`basic`、`bearer`、`api_key`）の3項目。同じ接続先を参照するActionは1枠を共有します。URL、認証情報、許可は移送しません。取り込み先で明示的に割り当て、送信を再許可してください。

`kind: http_request` の必須項目：

|項目|内容|
|---|---|
|`profile_id`|上記の枠のID|
|`method`, `path`|GET／POST／PUT／PATCH／DELETE、固定の絶対パス|
|`query`, `headers`|順序付きの `{name,value}` 配列、各32件まで。クエリ値はV、追加ヘッダー値は固定文字列|
|`body`|なしは `null`（GETはこれのみ）。または `{kind:"text",value:V}`、`{kind:"json",root:Node}`。Nodeは `null`、`{value:V}`、`{array:[Node]}`、`{object:[{name,node}]}`|
|`timeout_ms`|整数100～10000|

HTTPとOBSの `stop_on_failure` は省略時true、出力時はオフの場合だけ `false` を記録します。保護上の停止は解除できません。パスやヘッダー、値は共有前に確認してください。カタログの公開固定値（例 `command=volume`）を除き、共有を選ばない固定文字列は `{"rebind":"text"}`、ローカルファイルは `{"rebind":"local_file"}` として受け手が指定し直します。秘密を含む疑いのある内容は拒否されます。

## Keyboard Action（v2～v4）

`kind` は `keyboard`。以下の各行のキーだけを追加します。数値は固定整数です。

|`message`|追加フィールド|
|---|---|
|`key_down`|`usage`, `modifiers`|
|`key_up`|`usage`|
|`key_down_up`|`usage`, `modifiers`, `hold_ms`（0～86,400,000）|
|`consumer`|`usage`（Consumerページ0C）|
|`release_all`|なし|

キー操作の `usage` はページ07の対応番号です。`modifiers` は0～255、下位ビットから左Ctrl・Shift・Alt・Win、右Ctrl・Shift・Alt・Winです。禁止組み合わせは不可。例：`{"kind":"keyboard","message":"key_down_up","usage":104,"modifiers":0,"hold_ms":50}`。表示配列は含めません。以下の共通構造・上限は全形式に適用します。

`.chainhub.json` は、1件の起点から呼び出す処理をまとめて移すためのファイルです。通常の `config.json`（設定Schema Version 1）とは別の形式です。Trigger、Settings、MIDI登録・端点識別情報・転送、OBS接続・認証情報は収録しません。Chain名、出力の表示名、送信先、対象名、引数の文字列が共有される場合があります。操作は[利用ガイド](user-guide.ja.md#37-action-chainを共有する)を参照してください。

## 外側のオブジェクト

UTF-8のJSONオブジェクトを1件だけ格納します。出力はBOMなし、入力は先頭のUTF-8 BOMを1個だけ許容します。拡張子によらず内容で識別します。キーと列挙値は大文字・小文字を区別します。以下の6キーは共通で必須です。v3・v4は `http_profiles` を加えた7キーです。

|キー|型・意味|
|---|---|
|`format`|文字列 `chainhub.action-chains`|
|`format_version`|整数トークン `1`、`2`、`3` または `4`。`1.0` や文字列は不可|
|`product_version`|作成製品の版を表す文字列。ピリオドで区切ったASCII数字3組、各1～10桁、単独の0を除き先頭ゼロ不可。形式の互換判定には使わない|
|`root_chain_id`|起点のChain ID。配列の先頭かどうかで判定しない|
|`chains`|1～128件。各要素は `id`、`name`、`retrigger`（`ignore` または `restart`）、`actions`（実行順の配列、空も可）|
|`midi_outputs`|0～16件。各要素は `id` と `name` のみ。個別出力を割り当てるための枠|

IDはファイル内だけで有効な小文字ハイフン付きUUID（8-4-4-4-12、全ゼロ不可）。Chainと枠を通じて定義IDは一意です。名前は空・空白だけを不可とし、同名は許します。出力時は到達した定義を各1回だけ格納します。同じ定義への呼び出しはすべて残します。取込時に全ChainのIDを再発行し、新しい定義同士を接続します。既存の同名Chainに接続しません。

## Action

以下は各オブジェクトの `kind` と追加キーです。Vは次節の値指定です。任意と記した項目以外は該当する種類・モードで必須です。

|`kind`|追加キー|
|---|---|
|`wait`|`duration_ms`: V、Int32で1～3,600,000 ms|
|`stop_all_chains`|なし。画面上は **Stop Other Chains**。他の実行を停止し、発行元の分も含めてChainHubが保持する全キーを解除。再同期に成功すると発行元が続行|
|`loop`|`count`: V、Int32で1～10,000。`actions`: 空でないAction配列。反復回数分の複製はしない|
|`call_chain`|`chain_id`: 同じファイルのChain ID。Loop内も同じ|
|`osc`|`address`: `/` で始まる文字列。`arguments`: Vの配列。任意の `destination_override` は `ip`（IPv4文字列）と `port`（整数1～65535）。省略時は受け手の既定。Addressと固定文字列引数にNUL不可|
|`midi`|`output`、`message`、`channel` とメッセージ固有の値。下記参照|
|`obs`|`operation` と操作固有の項目。下記参照。任意の `stop_on_failure` は上記参照|
|`http_request`|v3の必須項目と任意の `stop_on_failure`。上記参照|

## 値と変換

- `{"source":"fixed","value":{"type":"int32","value":250}}`：`type` は `int32`（符号付き32ビット整数）、`float32`（有限の単精度数）、`string`、`bool`。値は対応するJSON型。Float32は元の数値トークンから読み、負のゼロも保持します。
- `{"source":"input_argument","index":1}`：1始まりの整数。Windows x64では最大18,446,744,073,709,551,615。大きな番号を浮動小数点で丸めないでください。任意の `convert` を省略すると入力をそのまま使います。実行時の引数不足・型違いはファイルだけでは判定できません。
- `{"source":"loop_index"}`：同じChain内の最内Loopの1始まりInt32。Wait、OSC引数、MIDI送信値で使用可能。Loop回数やOBSには使用できません。

`convert` は `from`、`to`、`kind` を持ちます。型名は `int32`、`float32`、`bool`。変換先はAction側の型に合わせます。Int32への丸めは最も近い整数、ちょうど中間はゼロから遠い側です。

|`kind`|規則|
|---|---|
|`cast`|異なる型への数値変換。出力は数値。Bool入力はfalseが0、trueが1|
|`linear`|数値間。入力型の `in_min` < `in_max`、出力型の `out_start`、`out_end` を数値で指定。出力端点は対象範囲内。任意の `out_of_range` は `error`（省略時も範囲外で失敗）または `clamp`（端点に制限）|
|`bool`|数値からBoolへ。`test` が `nonzero` なら非ゼロ、`at_least` なら入力型の `threshold` 以上|

## MIDI

`output` が `{"mode":"default"}` のときは受け手の既定に従います。`{"mode":"device","output_id":"00000000-0000-4000-8000-000000000003"}` は枠を参照します。同じ元登録は1枠にまとめます。受け手が枠ごとに登録済み出力か既定を選びます。名前での自動照合はありません。既定が必要なら受け手に既定登録が必要です。

全メッセージの `channel` はVでInt32の1～16。表のキーはAction直下に置きます。`hold_ms` を除いてVで、通常はInt32の0～127です。`bend` は−8192～8191、`note_on_off` の `velocity` は1～127です。通常の `note_on` はvelocity 0も許容します。

|`message`|キー|
|---|---|
|`note_on`|`note`, `velocity`|
|`note_on_off`（v4）|`note`, `velocity`, `hold_ms`（固定整数、0～86,400,000）|
|`note_off`|`note`, `release_velocity`|
|`control_change`|`controller`, `value`|
|`program_change`|`program`|
|`poly_pressure`|`note`, `pressure`|
|`channel_pressure`|`pressure`|
|`pitch_bend`|`bend`|

## OBS

対象名は空でないNULなしの文字列です。「固定名」は `source` が `fixed`、`type` が `string` のVです。対象の存在や接続は保証されません。

|`operation`|追加キー|
|---|---|
|`set_current_program_scene`|`scene_name`（固定名）|
|`set_scene_item_visibility`|`container_type`（`scene` / `group`）、`scene_name`（直接文字列）、`scene_item_id`（整数0～9,007,199,254,740,991）、`mode`（`set` の場合だけ `enabled` にBoolのV、`toggle` では省略）|
|`set_input_mute`|`input_name`（固定名）、`muted`（BoolのV）|
|`toggle_input_mute`|`input_name`（固定名）|
|`set_input_volume`|`input_name`（固定名）、`mode` と `volume_db`（Float32のV、`absolute` は−100～26、`relative` は−126～126 dB）|
|`trigger_media_input_action`|`input_name`（固定名）、`media_action`（`restart` / `stop` / `pause` / `play` / `next` / `previous`）|

追加キーなしの操作：`start_stream`、`stop_stream`、`start_record`、`stop_record`、`pause_record`、`resume_record`、`start_virtual_cam`、`stop_virtual_cam`、`toggle_virtual_cam`、`start_replay_buffer`、`stop_replay_buffer`、`toggle_replay_buffer`、`save_replay_buffer`。

## 上限と拒否条件

- 入力（BOM・空白込み）と正規化出力はそれぞれ524,288 bytesまで。JSONの深さは最外オブジェクトを1として配列を含め48まで。値はコンテナを含みキーを除いて65,536個まで。各文字列とキーはエスケープ展開後のUTF-8で16,384 bytesまで。
- Actionはファイル全体で2,048件まで。Loop自身、本体の各Action、各Callを数えます。Loopは各Chainで8階層、Callは最長経路16辺まで。起点不明、循環、欠落参照、起点から到達不能なChain、未使用の枠を拒否します。
- 未対応の形式・版、不正UTF-8、コメント、末尾カンマ、余分なデータ、重複キー（エスケープ展開後）、未知キー、必須キー欠落、許可されていない `null`、不正な型・範囲は全件拒否します。順序が意味を持つ配列と、省略可能な項目の有無を保持してください。
- 取込側では連番後の名前も同じ文字列上限で検査します。割当不足、OSC個別宛先の未確認、追加後の設定検証要求相当が2 MiBを超える場合も追加できません。追加だけでは保存・実行しません。

## 正常例

```json
{
  "format": "chainhub.action-chains",
  "format_version": 1,
  "product_version": "1.1.0",
  "root_chain_id": "00000000-0000-4000-8000-000000000001",
  "chains": [{
    "id": "00000000-0000-4000-8000-000000000001",
    "name": "Pause",
    "retrigger": "ignore",
    "actions": [{"kind":"wait","duration_ms":{"source":"fixed","value":{"type":"int32","value":250}}}]
  }],
  "midi_outputs": []
}
```

[単独の例](examples/simple.chainhub.json)と[Loop・Call・MIDI・OSC・OBSを含む例](examples/show.chainhub.json)も参照してください。後者のIPは説明用です。実行前に送信先と操作内容を確認してください。

[v2の例](examples/keyboard.chainhub.json)はF13を50 ms押して離す定義です。取込時にキー操作の確認が必要です。出力許可やTriggerは含まれません。すでに許可済みなら実行時に前面のアプリへ送信されます。

ChainPad固有のJSONは対象外で、変換仕様は未定です。
