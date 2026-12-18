# ChainHub Phase 4.1 技術設計書

v0.2.0 Approved（正式承認済み）｜正式承認日 2026-12-18｜4.1-C｜基準 `1b93d7eef08ca4c964fad4b19f648910b2a0cfa8`

Advisorレビュー：本書PASS、4文書総合PASS（重大指摘0件、軽微2件、新規仕様判断・追加PoC要求なし）。人間がA案を選択し、検証計画のM-01（V6：D6の実OS循環判定）・M-02（V3：D7の旧登録全削除時の退避）を反映した4文書を正式承認した。製品仕様の追加変更なし。

[移行仕様書](phase4.1-specification.md)のS・Qに対する実装案。[開発計画](phase4.1-development-plan.md)・[検証計画](phase4.1-verification-plan.md)と併読する。[Phase 4技術設計](phase4-technical-design.md)のD1～D5のOS境界、D7・D8の保存・表示差分を扱う。旧D6の値解決、旧D4の索引、旧D5の確定点・上限は継承。具体的な型名・DTO・構成は確定仕様と区別する技術設計案であり、実装着手には別途承認を要する。

## D1 通信境界・Rust（S1・S8）

**確定条件**：Q1はWinRT可視機器とD2のBLE自動識別範囲、Q2～Q4はD7の移行・保存契約、Q5はD3・D8の評価に対するV6・V7の必須確認と観測不能時の個別判断。再接続は制御試験10周期・代表実機3周期で評価する。以下の構成図は切替後の設計案。

**C-L03**：4.1-D～Fの新Driver、監視、保存・APIはテスト用の組立と専用設定領域からだけ利用する。通常起動の配線、利用中の設定パス、既存のMIDI通信経路から到達させない。試験用端点を限定し、現行製品が所有する端点を開かない。4.1-Gで保存保護と通信の統合後に製品の配線を切り替える。

```text
OS通知 → 列挙・照合 → Manager / Ledger（世代、予約、期限）
                         ↓                   ↑ 完了・状態
MessageReceived → 入力256 → Router → 出力FIFO → 出力Worker → SendBuffer
                              ↓                   ↑
                        起動候補256 → Engine → MIDI Action
```

現 `src/midi.rs` の `Driver: Send + Sync` と所有Worker内の `Handle` は偽ドライバとの境界として有用。一方 `list() -> Vec<Port>` は失敗と空を区別できず、`open(..., key)` の同期戻り値、操作ごとの `u32`、番号ベース `overlaps` は非同期所有と診断を表せない。以下に整理する。

|境界|案|
|---|---|
|Driver|共有できるのはファクトリと値のみ。列挙は `Result<Snapshot, Fault>`＋方向・種別別部分失敗。open開始は `Reservation` と通知先を受け、Workerが `Opening` を保持。偽実装も完了時刻を制御可能にする|
|Port|方向、Endpoint ID、照合根拠、表示名、循環情報、列挙世代。indexは識別・所有に使わない|
|Handle|所有スレッド限定の入力／出力セッション。verify、入力subscribe／revoke、出力send(Short)、明示close。WinMMのstart/stopをダミーで実装せず入力配送の有効化／停止に対応付ける|
|上位|`Short`、起点要求、待機票、転送、既存状態スナップショット。COMオブジェクト・生ポインタ・HRESULT分岐を渡さない|

列挙担当と各所有Workerは専用スレッドで `RoInitialize(RO_INIT_MULTITHREADED)`、成功（S_FALSE含む）ごとに同じスレッドで最後の参照解放後 `RoUninitialize`。モード不一致は初期化失敗。トレイ・Tokio実行スレッド上で同期wait、COM呼出し、joinをしない。非Send型をスレッド間で移送せず `unsafe impl Send/Sync` で回避しない。イベントは投影のスレッド要件を満たす小さな共有状態・弱参照・通番のみを捕捉し、例外やpanicをABI境界へ返さない。

## D2 列挙・同一性（S2・S3、Q1）

`MidiInPort`／`MidiOutPort` の各 `GetDeviceSelector()` で方向別に `DeviceInformation` を取得。無効・消失・空IDはopenしない。IDは不透明値としてOSの同一性規則に従い、名前から構築しない。CMの型・長さ・終端・空値・UTF-16・GUIDを検査。論理UUIDと、方向＋実端点、所有serial、接続世代、適用設定世代、列挙世代を分離する。

|種類|自動接続の照合案（全行で方向＋Endpoint ID必須）|不一致・不足時|
|---|---|---|
|USB|MIDI Device Instance ID、非空Container ID、CMでたどったUSB親が登録値と一致。関連UMPが記録済みなら矛盾なしも確認。ポート単位で一意|別端子・識別子交換は推測追従せず再選択。親やVID/PIDだけでは不可|
|BLE|ペアリング済みBluetooth LE Association Endpoint（AEP）のDevice ID、Publicアドレスと型、Container IDを保存根拠とする。AEPとMIDI端点をContainerで結び、該当方向の保存端点まで一意、現在もペアリング済みかつConnected|未接続なら待機。休眠する同名登録があっても別登録を選ばない。再ペアリング・型不明・Random/RPA・関連不明は自動不可|
|標準Loopback|D6のTransport GUID、Association ID、端と方向が一致|再生成・情報不足で同名別ペアに移さない|
|その他|再列挙に安定したOSの機能別IDとInstance ID等が裏付けになり、一意なものだけ。根拠を保存できないドライバは手動|一律にUSB親・BLE情報・UMPを要求しない|

BLEはOSが公開するAEPのペアリング・接続状態とDeviceAddress、必要時に対象 `BluetoothLEDevice.FromIdAsync` のDeviceId・BluetoothAddress・BluetoothAddressType・ConnectionStatusを照合。接続状態は永続キーにしない。対象を絞る前の同名機器への試行open、GATT接続、アドレス推測はしない。別方向のポート存在は必須にしない。BLE関連付け失敗を「その他」へ格下げしない。USBでOSが同じIDを再利用する等、OS情報から区別不能な機器の物理的同一性は保証できない。曖昧と認識したら保留。

同じ方向で端点一致または同じ実ポートを示す別名なら競合。保存時の登録重複とopen時の所有重複を別に検査。手動も選択中は同じ扱い。識別材料のない未選択登録はポートを占有しない。隔離中の所有と区別不能なら予約しない。照合根拠はローカル設定に限定し、通常ログ・証跡にアドレス・個体IDを出さない。

## D3 通知・接続状態機械（S2・S3・S5）

1. 方向別 `DeviceWatcher` のAdded／Updated／Removed／EnumerationCompleted／Stoppedを開始前に購読。初期列挙中は候補を確定せず、完了時に世代付き一覧を公開。BLEはAEPの状態更新・対象のConnectionStatusChangedを併用。通知は再評価要求に集約するが、切断の失効フラグを後着Addedで消さない。古い一覧・監視世代は破棄。監視停止は診断し再構築、失敗継続時は明示更新可能にする。
2. `待機 → 照合 → 予約 → Opening → 検証 → Ready`。Managerが短い排他区間で所有・上限を再確認し一意のserialを発行。方向別16枠に各Worker最大1、対応ポート最大1。生成失敗も未取得を確認して返却。open直前に選択と現在の関係を再照合。`FromIdAsync` 成功後もnull・実DeviceId・最新の接続／設定／列挙と種別根拠を再検証。入力購読成功後にのみ公開し、Ready前は送受信に使わない。
3. `Ready/Opening → 失効 → 停止 → 解放待ち → 解放済み`。Removed、BLE切断、接続消失エラー、登録変更で世代を閉じる。入力由来の待機転送も全出力から無効化。通知受付を閉じ、購読tokenを解除、実行中通知の退出を確認し、両方向それぞれの所有者がCloseする。急速な再出現は最新の再照合要求1件へまとめ、解放後に新serial・新世代で開始する。BLEの切断後はMIDIポートを保持せず、OSの再接続を待つ。AEP監視はポート寿命から分離。
4. イベント解除だけを完了障壁とみなさない。通知入口で生存・受付世代確認とin-flight加算を一体化、退出ガードで減算。解除後の遅着は弱参照と失効serialで破棄。設定適用で同じUUID・方向・Binding・実端点の健全な接続は保持可能。入口世代を切り替え、旧世代で取得済みの入力・起動・送信・結果を取出し時にも破棄。物理受信時刻が不明な未配送通知は入口時点が境界。旧設定全体を隔離枠に保持しない。
5. 未出現は通知待ち。端点出現直後の準備遅れは限定再列挙、占有等の回復可能な自動登録のみ既存の秒単位バックオフ（1、2、4、8、16、上限30秒）を利用。成功・対象変更で解除。権限・曖昧・手動・隔離は自動再試行しない。再接続と送信再試行を混同しない。

非同期処理は開始前から枠を占有。所有Workerが `IAsyncOperation` と完了ハンドラーを保持し、完了は一度だけ状態を記録してWorkerを起床。登録直後の同期完了も取りこぼさない。管理側は停止要求と期限監視を独立に実行し、Workerは完了と停止の双方を待てるようにする。失効時は `Cancel` を一度要求し、要求の戻りやFuture破棄を解放証明にしない。終端を確認し成功なら `GetResults` で回収、遅延成功・検証不一致では公開／購読／送信せずClose。失敗・取消も取得有無と参照解放を確認。開始API自体やCancelが戻らない場合もD5で隔離。追加の救済スレッドを増殖させない。

## D4 短文境界（S4）

`MessageReceived` 入口で世代・入力順を採番。`Message.RawData` のLengthとCapacityを確認し、投影で安全に読める有効領域だけを最大3バイトコピー。長文の全量確保なし。既存 `worker.rs::decode` のstatus→長さ表と7bit検査を共有するが、**実長一致をゼロ埋めより前に検査**。3バイト未満の欠損を有効な0と誤認しない。

|status（16進）|長さ|処理|
|---|---:|---|
|8n、9n、An、Bn（CC120～127含む）、En|3|Channel Voice、照合と転送|
|Cn、Dn|2|同上、第3引数なし|
|F1、F3／F2／F6|2／3／1|System Common、転送のみ|
|F8、FA、FB、FC、FE、FF|1|Real-Time、転送のみ|
|F0、F7、SysEx本文・長文|—|対象外、再構成なし。独立通知されたReal-Timeだけ通す（B-L02）|
|F4、F5、F9、FD、statusなし、実長違い、データ上位bit、取得異常|—|破棄。未定義・不正・取得失敗を区別。起動も転送もしない|

入力別256枠に入口順で予約し、並行通知でも先行枠を追い越さず公開。不正・例外も破棄確定で順番を進める。予約中も上限内、追加無界キューなし。満杯は新着を捨てる。通知中にI/O・照合・ログ出力をしない。OS配送前の順序は復元できないため外部連番で検証する。

`Short::packed` の下位からstatus、data1、data2。Channelは下位4bit＋1、Bendは `data1 + 128 × data2 − 8192`。9nのVelocity 0は解釈だけ8n相当。Routerで有効Trigger群を照合し、一致集合と抑止を確定。転送は起動候補の受付／Engine応答を待たない。出力WorkerでAction検証済み短文と転送原文を同じ送信処理へ渡す。`IBuffer.Length` を有効長に設定し1件1 `SendBuffer`、余分な0を送らない。呼出し中のバッファを変更しない。

## D5 期限・局所化（S5）

単調時計を使い、ポート処理と独立した監視側が最寄り期限で起床。API・イベント解除・参照破棄・join中に共通ロックを保持しない。

|対象|起算・期限|確定処理|
|---|---|---|
|Action|受付＋1秒（キュー・Buffer準備込み）|受付時に一度限りの完了票。未開始なら取り消して未送信失敗、開始済みなら結果不明で起点終了。停止済みを失敗へ変更しない|
|出力API（転送含む）|開始確定＋1秒|未復帰なら当該出力隔離。新規受付・自動再接続停止、待機Action失敗、転送欠落。起点停止後も監視|
|Open／Stop／Close|各操作開始＋2秒で停滞診断|Openは非同期完了・検証を含む。Stopは配送停止・解除・通知退出、Closeは所有参照解放を含む。失効・隔離し所有予約を保持|
|Exit|受付閉鎖から全体2秒|全所有者・監視・検索へ並行停止要求。期限をポート数で延長しない。未解放対象・未確定結果を記録しプロセス終了へ進む|

- 受付確定がFIFO順。出力待機256＋実行1。満杯時の転送は新着欠落、Actionは即時失敗。入力別256受信、全体256起動イベント。複数一致は既存の起点集合単位で全件受付または全件欠落とし、部分投入しない。発生源別カウンタと集約ログを維持。
- 送信直前、設定世代・出力serial・転送元serialまたは起点／実行／要求票・期限を同じ短い排他で再確認し `queued → started`。確定直後から取消不可。復帰登録時点で結果確定、未確定なら期限同時は期限優先。受付後800 msで開始ならAction残り200 ms、API監視は別に1秒。切断時に開始済みなら結果不明。成功確定後も無効票は続行不可。再送なし。
- `Fault` は段階、分類、方向・論理ID、元のHRESULT等を保持。アクセス拒否→権限確認、明示的な使用中→占有、切断・無効オブジェクト→当該世代失効、取消→要求元と期限で停止／失敗を判別。不明コードやnullを占有と断定せず接続失敗。送信エラーは当該件失敗、接続障害なら再評価。詳細診断にコードと復旧手段、通常ログに機器固有文字列や例外本文を出さない。
- 隔離後も同一serialの終端、購読解除、通知退出、Close成功または未取得確定、所有参照消滅、Worker終了を確認してのみ枠返却。旧完了で新枠を返さない。削除・再登録・再適用も台帳を共有する。Close失敗や停止中の結果不明は枠を保持。別スレッドからの強制Close、無期限join、強制スレッド終了なし。準備API停滞もWorker段階監視で局所化し、送信開始前を成功扱いしない。

## D6 循環判定（S4）

WinRTの方向付き `DeviceInformation.Id` を `CM_Get_Device_Interface_PropertyW` に渡す。MIDIプロパティ集合 `3f114a6a-11fa-4bd0-9d2c-6b7780cd80ad` の52（AssociatedUMP、文字列）をたどる。H-FIX-01どおり **`CR_NO_SUCH_VALUE` の場合だけ** 元IDから直接取得。他のエラー、型違い、空・不正値は直接経路に落とさない。

1（GUID）が `942bf02d-93c0-4ea8-b03e-d51156ca75e1`、905（文字列）が有効なAssociation ID、UMPの `#` 区切り第3要素が `MIDIU_LOOP_A_` または `MIDIU_LOOP_B_` で始まる場合に確定。非対象・情報不足・取得異常を区別し、名前から辺を作らない。

`thru.rs::cycles_for` の有向グラフを維持。入力→設定出力→同一ペア反対端の一意な入力を結び、自己帰還・複数ルートの閉路を検出。Full／Filteredとも対象。保存時にパス付き拒否。手動接続・列挙更新・復帰・設定切替時は転送可にする前に再計算。後から確定した閉路は該当転送を休止し待機転送も失効、Trigger照合は継続。単独経路のA→A等でも別ルートを含む閉路なら拒否。

## D7 移行・WebUI契約（S6・S7、Q2～Q4）

**確定契約**：全旧登録を初回再選択とし、照合可能に見えても自動移行しない（Q2）。Schema Version 1と新Binding形式、`midi_v6` を採用する（Q3）。未選択登録だけ休止し段階保存と初回原本退避を行う（Q4）。

**ディスク実装案**：`midi.inputs/outputs[].binding` に厳格なタグ付き型を追加。方向は所属配列、UUID・name・route・default_output_idは既存位置。以下はタグ・フィールドの候補で、旧形式の実行用ドライバは持たない。

|kind|内容|
|---|---|
|`interface`、`pnp`、`manual`|旧読取専用。path、instance_id／container_id／port_key等の既存検証を通してから未移行扱い。旧manualも新しい手動登録と混同しない|
|`reselect`|未移行のまま明示保存した登録。物理候補なし。旧情報は退避原本に残す|
|`winrt_manual`|永続的な物理キーなし。今回だけトークンで選択|
|`winrt`|`endpoint_id` と種別付き `identity`。USBはinstance・container・parent、BLEはaep_id・address・address_type・container、Loopbackはtransport・association・side、その他はD2の機能別根拠。必要値の欠落・矛盾は拒否|

**C-L02**：新旧混在読取でも旧Bindingを実行しない。新規保存は新形式だけ。旧Phase 4の `Binding` は未知kind拒否。新kindごとの旧製品の読込・更新拒否と、旧WebUIの不適合更新拒否を、原本不変と併せてV3で実証する。安全に成立しなければ移行を止め、影響・移行手順とともにSchema Version 2を別途仕様判断として提示する。自動昇格しない。新形式を含まない従来互換設定には不要な移行を課さない。

**C-L01 退避の保護契約と実装案**

1. 初めて旧登録を含むディスク版から明示保存する場合（全削除時含む）、直列保存処理内で全体検証・base照合後、編集前の元バイトを `config.pre-4.1.<revision>.bak`（内容ダイジェスト表記案）へ新規専用で退避する。元設定と同等のアクセス保護を確保し、OBS資格情報はユーザー単位のDPAPI暗号文のまま保持。退避のために復号・再暗号化せず、内容をWebUI・API・ログ・証跡へ出さない。
2. 書込み完了・flush・再読一致と保護状態を確認。再試行で既存退避を使えるのは同一原本・同等保護を確認できた場合のみ。退避失敗、保護不能、競合、内容不一致、検証不能なら本体の保存・適用を中止する。置換直前に元revisionを再確認し、既存の完全ファイル置換を利用。外部書込みとの最終競合窓は残る。
3. 初回退避は世代更新用のバックアップにしない。後続の段階保存、資格情報の交換・削除、再適用、終了・清掃でも上書き・無断削除しない。復旧時は停止中に現ファイルを別保全し、人間が対応する旧原本と版を選択。自動巻戻しなし。保存成功・適用失敗は新revisionとpendingを表示し、保存済みだけ再適用する。

**API実装案**：`src/webui/api.rs` の `midi_v5` → `midi_v6`。設定取得のsaved/appliedと編集DTOのMIDI直列化を専用化し、生の永続キーを画面で再構築させない。既存 `PublicConfig.midi` の直接出力と `RawConfig::from_editor` への直渡しを見直す。更新はディスク上のbaseを照合し、保存側の登録からBindingを解決した後、既存の全体検証へ渡す。適用中の古い値で未適用の変更を置き換えない。

- 編集DTOは既存Binding保持（base＋UUID＋方向に対応する不透明参照）、未選択維持、最新候補tokenによる新規／変更を明示。保持時は元Bindingをサーバー側で復元。登録配列や必須項目欠落を空・削除としない。検証／保存・適用／再適用で版必須。未知版・構造不正400、世代・revision・候補競合409、意味不正422を基本に既存検証結果形式を維持。OBSのkeep／replace／delete相当の明示操作、宛先制限・DPAPIを継承。
- `/api/midi/devices` は明示検索時のみ。同時1要求・最新1組、現行3秒の応答期限と120秒の選択期限を利用。`/api/midi/connect` はformat、generation、id、選択token（既存自動の再試行では選択なし）を検証。旧版の即時接続も拒否。候補は方向・列挙世代と結合し、変更・再起動・切断で失効。新規・変更分だけ保存直前と適用時に再照合し、open前後も確認。保存後に失効した場合は接続せず再選択を案内。保存後の手動選択は同一操作内で有効なら一度だけ使用し、再適用に持ち越さない。保持・再適用はオンライン証明不要。
- `/api/status` は検索を起動せず、種別・自動／手動・要再選択・待機理由・隔離・診断コードを既存集計に追加。表示文で制御せず状態コードで操作可否を決定。旧画面には再読込を促す。応答喪失時は保存状態を再取得し秘密や操作を再送しない。

## D8 ライフサイクル・依存（S8）

|状態|生成・解放案|
|---|---|
|OSC／OBSのみ、MIDI無効・対象なし|設定解析・状態参照は値だけ。MTA、Watcher、MIDI Worker、定期探索なし|
|明示検索|一時列挙。画面を開くだけで自動探索しない。結果は値のみ、終了後担当を解放|
|登録有効|接続・復帰監視の必要な方向だけ継続。未接続ごとの専用待機スレッドなし|
|BLE利用時|BLE候補の識別／登録監視時だけBluetooth APIを利用。非搭載・無効・拒否・取得失敗を別に表示|
|無効化・最終解放後|通知解除・Watcher停止・所有解放。隔離を除き不要Worker終了。OSランタイムやヒープの強制解放なし|

管理時計はOS列挙を待たない。方向別の列挙担当とBLE補足担当を各最大1、再要求は最新だけに集約。監視・検索で共有し、停滞した担当を重ねて起動しない。BLE補足待ちでも確定済みUSB・標準ペアを先に利用可能にする。列挙失敗を全端点消失とみなさない。初期化失敗時は当該機能に診断を返し、利用者操作で再試行。全体の設定読込・OSC・OBSは継続。

候補は既存 `windows-sys`（CM・Win32用）＋Microsoft `windows` の `Devices_Midi`、`Devices_Enumeration`、`Devices_Bluetooth`、`Storage_Streams`、必要なFoundation・WinRT初期化機能。B2参照の0.101.0はRust 1.85以上、通常直接依存は `windows-{collections,core,future,numerics,reference,time}` の6系統。採用版・推移依存・機能重複・不要になるWinMM用features・exe差は実装承認後に確認。別の非同期ランタイムは前提にしない。

Windows 10 build 10240の基本API、10586以降のBluetoothAddressTypeは個別APIの目安で製品最低要件ではない。Windows 11 Home 26H2でB2成立。既存Windows方針を維持し、対象OSでAPI・プロパティの利用可否を確認。標準ペア提供環境は別条件。関連資料：[MIDI](https://learn.microsoft.com/en-us/uwp/api/windows.devices.midi)・[DeviceWatcher](https://learn.microsoft.com/en-us/uwp/api/windows.devices.enumeration.devicewatcher)・[BluetoothLEDevice](https://learn.microsoft.com/en-us/uwp/api/windows.devices.bluetooth.bluetoothledevice)・[Rust投影](https://crates.io/crates/windows/0.101.0)。
