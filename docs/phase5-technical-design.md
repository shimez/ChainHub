# ChainHub Phase 5 技術設計・調査結果

v0.2.5 Approved｜正式承認日：2026年12月19日｜5-G+ 第5段階正式受け入れ・第6段階正式検証着手承認

改訂履歴：v0.2.4 Approved → v0.2.5 Approved。Advisor総合技術評価PASS（必須修正0件）と人間のA案承認に基づき、審査原本 `ChainHub-Phase5-G-Plus-Stage5-UI-Review-Advisor.zip`（SHA-256 `C1711C77D6E938377ACD89CE091D58D66C014B19CDF0E6392D49C4A94287FAC6`）の `proposal/technical-design.patch` を採用。UI-05-01（直接登録の文字・アイコン色）、UI-06-01（Wait時間換算）、UI-03-01（仮想MIDIポートの配置・説明・図解）を反映した。機能仕様・要求ID・検証ID・受け入れ条件は維持。基本仕様書・開発計画・検証計画はv0.2.4 Approved。新RC生成・Git操作・正式公開は別承認。

以下は前版の承認記録。

v0.2.4 Approved｜正式承認日：2026年12月19日｜5-G+ 第3段階正式完了・第4段階実装着手承認

Advisor最終差分レビューPASS。人間が14要求・最終設計、共通アイコンv1.1、共通選択表示A案、Keyboard簡素化、トレイ最終デザインと本版を正式承認。審査原本 `ChainHub-Phase5-G-Plus-Draft-v0.2.4-Stage3-Keyboard-Selection-Advisor.zip`（SHA-256 `26513EA3EB839137B9C6CB36C96837D8479BD7782830C28921A80EB1714CF4B8`）。第4段階は4-A～4-Eの製品実装・実装中検証まで。第5～7段階、新RC、5-H、公開は別承認。

改訂元は `952ef92f3386fab6accb8dc80021c446fba5a6e0` のv0.2.3 Approved（2026年12月19日正式承認、5-D+ 第3段階）。5-G条件付き正式完了。既往節の時点は当時の記録。D09・D12は5-G+のQ1最終変更を反映。Q2～6はA案とAdvisor指摘を維持。

追加設計D09の調査基準は `11666689029d04e1cb61d8053a9f770d6b506d6d`。S09のKB-J1～8はA確定。製品の入力方式はWH_KEYBOARD_LLに決定。実装着手は別承認。既往の調査・判断は当時の記録。

**5-A承認時の記録**（レビュー基準HEAD `233b70c8de7dd33d724453e796feb89c0a5b7ab9`）：

人間がv0.1.2 DraftのAdvisor独立レビュー（条件付きPASS、重大指摘0件）を受け入れ、軽微な補完指摘M-03の文書対応完了をもって正式承認。C++案を正式採用し、L1a～L4の技術調査を終了。追加PoC・追加技術調査・追加Windows再起動試験は不要。製品の検証は後続工程で行い、5-B着手には別途人間の承認を要する。

[基本仕様](phase5-specification.md)のJ1・J4～7はA、J2・J3はL4後のA案。工程は[開発計画](phase5-development-plan.md)、判定は[検証計画](phase5-verification-plan.md)。外部資料の参照日は上記。[4.1設計D1～D8](phase4.1-technical-design.md)の通信・原本保護・期限を継承する。

**M-02**：4.1-E改訂記録 `target/41e/revision1/report.md` 01～04と `src/midi/winrt/managed/queue.rs` の `prepare_head`、`prepared`、最寄り期限を継承。MIDI Action受付確定＋1秒、Buffer準備開始＋1秒、SendBuffer開始確定＋1秒を独立監視。準備中はFIFO待機枠内・未開始。Pass Throughも準備監視対象。取消・Action期限切れ後も準備監視を残し、停滞時は隔離。復帰時に要求番号・先頭・世代・転送元・取消・期限を再検査し失効票の遅延送信と同内容の別票への振替を防ぐ。

## D01／P5-01 外部起点と時間（J1）

**現行経路**（基準HEADの行番号）：

|入力|受付まで|変更しない処理|
|---|---|---|
|OSC|`src/core.rs:813–840` の `Dispatch::step` が照合・同一起点集約後、1件ずつ `engine.request`|受信・照合・重複除去・既存順序|
|MIDI|`src/midi/winrt/managed/v6/runtime.rs:415–451` でRouter照合→抑止または即時転送→候補dispatch。`src/core.rs:977–986` の `Step::Request` から同じ入口へ|抑止はmatchedで決定済み。FIFO・送信・起動候補枠・欠落計数を時間判定のために変えない|
|既存実行|`src/engine.rs:379–429` で外部要求を実行票に変換。Callは同ファイル694付近で現実行のFrameを切替|Wait再開、Loop次周、Call/return、OBS・MIDI完了、Stopは外部受付を通さない|

**提案**：`main` の初期処理でプロセス共通の起点を採り、設定世代を越えて同じ期限を使う。Trialのみ `Engine::request` の終了中判定直後、`runs` 参照・Ignore・旧票除去・取消・採番の**前**で `elapsed >= 3600s` なら返る。この1回の読取を受付確定点とし、判定後に時刻が進んでも再判定しない。拒否は既存の失敗・欠落ではない。必要なら飽和する累計と状態表示のみ、入力ごとの追加ログなし。新しい外部入口も必ずここを通す。Fullは条件コンパイルで判定・時計・タイマーを除外する。

- [Interrupt time](https://learn.microsoft.com/en-us/windows/win32/sysinfo/interrupt-time) と [QueryInterruptTime](https://learn.microsoft.com/en-us/windows/win32/api/realtimeapiset/nf-realtimeapiset-queryinterrupttime) の100ns単位の差を使う案。UTC補正・タイムゾーン変更に依存せず、Unbiased版と異なりスリープ分を含める。単調性異常を検出した場合は期限を延ばさず診断。既存のAction期限用時計を変更しない。
- `src/main.rs` の [MsgWaitForMultipleObjectsEx](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-msgwaitformultipleobjectsex) はWindows 8以降、低電力中に待機時間を消費しない。既存待機に残時間の切上げを組み込み、メッセージ処理時・復帰通知でも実時計を再読取。復帰通知の到達性を確認し、必要なら電源通知登録を検討。専用常駐スレッドや周期タイマーなし。GUI側で通知済みを一方向に遷移し `Shell_NotifyIconW(NIM_MODIFY, NIF_INFO)` を最大1回要求。Explorer再生成で再通知しない。OSの表示抑制・復帰直後の遅れを受付判定に伝播させない。
- `src/webui/api.rs:191` の既存statusに版・Edition・残ミリ秒・到達状態を追加。Fullは残時間null。画面可視中のみブラウザ内で秒を切上げて表示。初期表示・既存更新・可視復帰時に同期し、到達見込みで1回だけ再確認。通信不能時は最終取得／未取得を区別。画面時計は表示用で権限なし。

## D02／P5-02 標準MIDI Loopback管理（C++案、J2～J4）

### 方式選定の履歴（管理DLL・OS永続化は不採用）

Microsoft MIDI公式リポジトリの調査時mainは `e02ed9976531c60f0e1179e7e658fde4356224e9`。開発PCのTools同梱 `Windows.Devices.Midi2.dll` は1.0.16.111、PowerShell用NetProjectionは0.99.111-preview.17+37b7b19e…。後者のコミットでIDLを照合した。インストール済みの個々のDLLの由来・一般PCのAPI提供を同一と断定しない。

|一次資料|確認と限界|
|---|---|
|[最低条件](https://github.com/microsoft/MIDI/blob/e02ed9976531c60f0e1179e7e658fde4356224e9/docs/kb/minimum-requirements.md)・[Windows版](https://learn.microsoft.com/en-us/windows/release-health/windows11-release-information)|MIDI Services API `Windows.Devices.Midi2` は25H2以降。24H2の旧サービスの存在はこのAPIの提供を意味しない。OS更新・機能展開・Transport・Runtimeの実在確認が必要。既存の `Windows.Devices.Midi` 通信条件とは別|
|[Manager](https://github.com/microsoft/MIDI/blob/e02ed9976531c60f0e1179e7e658fde4356224e9/docs/sdk-reference/Transports/Loopback/MidiLoopbackManager.md)・[IDL](https://github.com/microsoft/MIDI/blob/37b7b19e2ed53eeaafa214e17d0efcc22e36cce4/src/in-box/Client/WinRT/core/MidiLoopbackManager.idl)|標準のA/Bペアを扱うLoopback Transportが対象。Basic Loopback、仮想デバイス、独自ドライバではない。`IsTransportAvailable`、`GetActiveLoopbackEntries`、`GetSavedLoopbackEntries`、`CreateTransientLoopback`、`RemoveTransientLoopback` がある。一時作成は作成アプリの終了では消えず、削除またはサービス再起動まで|
|[保存API](https://github.com/microsoft/MIDI/blob/e02ed9976531c60f0e1179e7e658fde4356224e9/docs/sdk-reference/ServiceConfig/MidiServiceTransportPluginConfigManager.md)・[結果](https://github.com/microsoft/MIDI/blob/e02ed9976531c60f0e1179e7e658fde4356224e9/docs/sdk-reference/ServiceConfig/MidiServiceConfigSaveResultEnum.md)・[設定規則](https://github.com/microsoft/MIDI/blob/e02ed9976531c60f0e1179e7e658fde4356224e9/docs/kb/config-json.md)|稼働変更と永続化は別呼出し。`MidiServiceTransportPluginConfigManager.SaveUpdate` に同じ作成構成、削除は `MidiLoopbackRemovalConfig`。サービス起動時に保存内容から再生成。`ErrorAccessDenied` 等あり。サービス共有設定を直接解析・編集しない。構成ファイル未登録時の初期化・切替も自動で行わない|
|[作成クラス](https://github.com/microsoft/MIDI/blob/37b7b19e2ed53eeaafa214e17d0efcc22e36cce4/src/in-box/Client/WinRT/core/MidiLoopbackCreationConfig.h)・[端点定義](https://github.com/microsoft/MIDI/blob/e02ed9976531c60f0e1179e7e658fde4356224e9/docs/sdk-reference/Transports/Loopback/MidiLoopbackEndpointDefinition.md)|AssociationIdは構成生成時の新GUID、公開setterなし。UniqueIdは指定できるが正規化・長さ制限あり。同じ側の同一UniqueIdは競合。保存からの復元と新規作成は違う。UniqueIdだけでは方向付きWinRT IDとAssociationの連続性を保証しない|
|[列挙実装](https://github.com/microsoft/MIDI/blob/37b7b19e2ed53eeaafa214e17d0efcc22e36cce4/src/in-box/Client/WinRT/core/MidiLoopbackManager.cpp)・[保存項目](https://github.com/microsoft/MIDI/blob/e02ed9976531c60f0e1179e7e658fde4356224e9/docs/sdk-reference/Transports/Loopback/MidiLoopbackSavedEntry.md)|当該版の保存列挙は読取例外を捕捉して収集済みvectorを返す。空や部分列だけで「存在しない」とは証明できない。この経路の単独利用は見送り|

過去の4.1-Iは専用の一時2組をCLIで作成・削除し復旧。別の既存ペア削除時は `--save-to-config` 指定でも `Saved to Config: No`、稼働一覧のみ空を確認した。これは永続削除成功でも権限拒否の証明でもない。永続化は採用せず、CLIの結果は実端点と照合する。

### L1a 読取限定PoC（総合HOLD）

**実測**：通常権限、Windows 11 x64 26H2 26300.10253、midisrvは開始・終了時Running。Rust 1.97.1 MSVCで独立プロセスを各1回実行。`run.log` の `saved=false` は稼働列、`saved=true` は保存列を意味し、保存成否ではない。

|ケース|観測・評価|
|---|---|
|L1a-01 条件付きPASS|MTAで通常のRoGetActivationFactoryは管理クラス未登録（0x80040154）。既設ToolsのWindows.Devices.Midi2.dll 1.0.16.111を絶対パス・ハッシュ固定で読込み、DllGetActivationFactory→対象IIDで取得成功。両プロセスとも従来MidiInPortのfactoryを同時保持し、処理後も再取得成功。COM参照と文字列を解放、RoUninitialize、終了コード0。DLLはプロセス終了で解放。長時間の解放特性・ポート通信は未評価|
|L1a-02 HOLD|静的CRT指定の試験exe 236,544 bytes。dumpbinの直接依存にVC再頒布DLLなし。一方、別途ロードしたDLL 7,177,544 bytesはMSVCP140、VCRUNTIME140、VCRUNTIME140_1.dllを直接要求。隣接PRI 712 bytesの必要性は未確認。exeの静的化だけでは解消しない。製品サイズ増分は未測定|
|L1a-03 条件付きPASS|Tools経由でIsTransportAvailable=1、TransportIdは既存LOOPと一致。OS版・サービス稼働と管理クラスの起動可否は独立。通常起動失敗後も既存factory取得可。サービス停止・他OS・製品全体の障害分離は未実証|
|L1a-04 HOLD|通常権限で両VectorView取得・Size読取成功、各0件。実データのAssociationId、A/B、EndpointDeviceId、保存UniqueIdと方向別WinRT IDの対応は観測不能。非空時のGetAt以下は未実行。所有・不在とも認定しない|
|L1a-05 HOLD|空の返却値に完全性を示す情報なし。権限不足・読取失敗・部分取得を実環境で誘発していない。制御モデルで区別可能な入力と区別不能な投影を確認。安全な作成・削除判断は成立せず|

**公式仕様・投影**：[SDK概説](https://github.com/microsoft/MIDI/blob/e02ed9976531c60f0e1179e7e658fde4356224e9/docs/sdk-overview/index.md)はWindows SDK収録までWindows.Devices.Midi2のNuGetと各言語の投影を案内。今回の試験は既存SDKのruntimeobject/kernel32 import libとrustcのみ。Cargo・追加crate・WinMD・.NET・CLI起動不要。既設NetProjectionのILを静的に照合し、[IID定義](https://github.com/microsoft/MIDI/blob/37b7b19e2ed53eeaafa214e17d0efcc22e36cce4/src/in-box/Inc/midi_sdk_idl_defs.h)とIDLの読取専用スロットだけをRustで宣言した。手書きABIとToolsの内部ファイル参照は試験専用で、製品の安定した配布契約とはしない。

**ソース検査**：[設定読取](https://github.com/microsoft/MIDI/blob/37b7b19e2ed53eeaafa214e17d0efcc22e36cce4/src/in-box/Client/WinRT/core/MidiConfigFile.cpp)はパス未解決、openエラー等でnullを返し得る。上記列挙実装では稼働側もコマンド結果が成功しない経路や例外後に収集済み一覧を返し得る。保存側は[調査時main](https://github.com/microsoft/MIDI/blob/e02ed9976531c60f0e1179e7e658fde4356224e9/src/in-box/Client/WinRT/core/MidiLoopbackManager.cpp)にも例外後の一覧返却がある。対象DLLとソースの完全一致は未証明。二重取得、空の一致、Transport有効、ConfigFilePath取得だけでは完全性を保証しない。

### L2～L4からの判断（調査終了）

L1aの直接投影は配布依存と空・部分応答の識別限界でHOLD。L1b/cは見送り。L2で[公式CLI](https://github.com/microsoft/MIDI/blob/e02ed9976531c60f0e1179e7e658fde4356224e9/docs/tools/console/index.md#loopback-endpoints)の一時作成・削除と逐次重複拒否1件を確認。固定識別子で再作成するとAssociationが毎回変わり、未更新の厳格Bindingでは通信復旧0/3。L2追加評価の配置・署名・能力確認は試験版に限定。案内と通常登録だけの旧案から、Rustで一時ペアを管理するC++案に変更した。

L3は同一ペア再利用1/1、消失模擬で無介入2/3、管理記録置換のEPERM後の個別復旧込み3/3。L4は実Windows再起動1周期で一時ペアが自然消失し、削除票なし・作成1要求で復旧。両側4方向のWinRT IDは一致、設定差分は入出力のAssociationだけ。Trigger→MIDI ActionとFiltered転送が再選択なしで成立。管理処理は隔離試験器、通信は4.1受け入れ版。7中断境界は制御試験。製品への統合結果ではない。

[Issue #1208](https://github.com/microsoft/MIDI/issues/1208) と [構成管理実装](https://github.com/microsoft/MIDI/blob/e02ed9976531c60f0e1179e7e658fde4356224e9/src/in-box/Transport/LoopbackMidiTransport/Midi2.LoopbackMidiConfigurationManager.cpp#L710) では同じ側のID重複検査と、名前検査・変更全体の直列化を区別する。[初期化と保存キュー処理](https://github.com/microsoft/MIDI/blob/e02ed9976531c60f0e1179e7e658fde4356224e9/src/in-box/Transport/LoopbackMidiTransport/Midi2.LoopbackMidiEndpointManager.cpp#L63) の排他も機能フラグに依存。Windows 26300.10253、Transport 1.0.16.1、CLI 10.0.10011.16384との対応・フラグは未確認。人間はL4の条件付きPASSを採用し、外部同時管理非対応、原子的排他未保証、正常に見える不完全列挙、遅延復元の識別限界、版対応の不確実性を受容した。製品は完全排他の証明を一律に要求せず、観測できた競合は停止する。L4で参照したOS内部レジストリ・サービス構成ファイルは製品の判定に使わない。

### D02.1 一時作成とCLI境界（B01・B02・B14）

```powershell
midi loopback create `
  --name-a ChainHubInternal `
  --name-b ChainHubExternal `
  --unique-identifier ChainHub
```

`--save-to-config` は指定しない。上記は引数の説明。通常権限で、確認済みの絶対パスと固定の分離引数を使い、シェル・PATH検索・任意引数を介さない。公式Toolsは利用者が任意導入する。自動導入・昇格、CLIやMIDI2管理DLLの同梱・直接ロードなし。通常通信はWinRTのみ。管理対象なしの起動ではCLIを探索しない。

SettingsのMIDI Devices初回表示、明示再確認、管理操作直前（管理対象の起動時処理を含む）に確認する。公式配置（例：`Program Files\Windows MIDI Services\Tools\midi.exe`）、ファイル実体と差替えの有無、[公式配布元](https://github.com/microsoft/MIDI/releases)との対応・署名チェーンと署名者を検証してから実行。ファイル名・会社名・PATH・版・試験機のハッシュ単独では信用しない。対応する配布版・署名者の根拠を5-Bで記録し、未確認の実体は実行しない。

対応版のhelpでlist/create/remove・端点詳細の必要引数と出力形式を、読取要求でサービス・標準Transportと列挙を確認。終了値、標準出力・エラー、形式、欠落・重複行を検査する。非0だけで重複と断定しない。Stoppedの観測だけで不在とせず、通常の読取後も準備未完なら保留。サービスを強制操作しない。

GUI・通信・共通ロック外で必要時のみ1操作、待ち行列なし。CLIごとの期限と操作全体の期限、出力上限を設ける（L4の1呼出5秒・1 MiBは参考値）。超過時は自分の子だけ終了・回収し、変更結果不明として記録。待機中に通常通信を止めず、失効した結果は反映しない。既存の明示検索・選択期限、M-02・Exit全体2秒を延長しない。常駐Worker・定期探索なし。

### D02.2 起動判定と所有（J2、B03・B05・B06）

OS起動区間は公開APIによる起動情報を用い、時刻補正・休止復帰等で前回との差が曖昧なら不明扱いとする。起動区間が同じか不明でも、所有と両端が完全一致する既存ペアは作り直さない。

1. 設定と管理記録を読み、前回状態・起動区間・操作番号・登録・revisionを照合。Unmanagedは終了、途中状態はD02.4へ。Activeだけが通常起動時の復旧対象。自製品間でPC単位の管理排他を取得し、設定更新の排他と併用する。取得不能なら保留。5-Bでは管理操作間・設定変更間を直列化し、5-CでJ5の起動排他とも統合する。
2. `loopback list`、端点詳細、WinRT入出力を突合。標準Transport `942bf02d-93c0-4ea8-b03e-d51156ca75e1`、Association、A/B別UMP ID、関連する方向別Endpoint ID、固定識別子の読戻しと名称を比較。保存記録の作成証拠と現在の両端が一致すれば再利用。表示名・固定ID・空一覧は単独で所有・不在を示さない。
3. 消失判定には正常完了した複数の観測の整合、前回の一時作成と確定状態、OS起動区間の比較、サービス・Transportの準備、同名・同ID・旧端点等の残存なしを併用。起動区間変化だけでは作成しない。同一区間の予期しない消失で外部操作と区別できないとき、原因不明のGUID差、片側・複数候補、部分取得・復元待ち・競合の兆候、記録異常では変更保留。未取得と不在を区別する。
4. 直前に管理世代・設定revision・列挙を再検査し、D02.4の意図記録後に起動あたり最大1回だけ要求。通常条件で確認画面は不要。明示初回はUnmanagedから同じ競合防止・作成手順を使う。作成応答に唯一の新Associationと両端IDがあり、前後一覧差分・実端点と一致すること。列挙遅延は同じ応答に対する有限再照合のみ。不明なら再発行・所有付与・自動削除なし。表示・保存適用・トレイ再読込では再作成しない。

### D02.3 独立記録と限定更新（J3・M-01、B06・B11～13）

`%LOCALAPPDATA%\ChainHub\config.json` と同じフォルダに `loopback-management.json` を置く。独立した記録版1案。通常設定の保存・エクスポートや配布物から除く。ローカル導入・ユーザー・PCのスコープ、管理世代と状態、操作ID、OS起動区間、成功応答の識別証拠、Associationと両側・方向別端点識別、対象UUID、更新前後revision、復旧情報だけを必要な期間保持。設定本文やOBS資格情報を複製しない。スコープ違い、未知版、破損・巻戻し疑いは管理保留。設定コピー・記録の自己申告だけで管理権を移さない。同一権限の悪意ある改変への保証ではない。

両Edition共通のSchema Version 1・`midi_v6`・既存 `winrt` Bindingを維持。初回登録の保存や利用者による登録変更時に、自前ペアとの完全一致と保存結果に基づき対象UUID・方向を対応付ける。通常保存のrevision変更も照合し、対応更新が中断したら保留。登録ゼロでも管理記録は残す。旧版は独立記録を扱わず、旧画面の通常保存にも管理データを要求しない。旧製品等による未照合の変更は次回管理時に競合扱い。未知形式・古い票の拒否を維持し、互換性を保てない場合は停止して代案と移行・復元案を別審議する。

再作成時は今回の成功証拠と実端点、旧登録UUID・側・方向・Transport・旧Association・WinRT IDの完全一致を要求。対象登録の `binding.identity.association` 以外に差分があれば拒否。対象ゼロなら設定を書かない。登録名、全UUID・Trigger・Chain・MIDI Action・転送・既定参照を維持。一般Loopback・USB・BLEは従来の `identity.rs` のみ。重複・循環を含む全体検証、旧票失効・世代切替と既存接続保護を通し、未保存編集を適用しない。変更前に旧世代の所有・隔離を確認し、安全に切替不能なら保留する。

### D02.4 中断境界（B07・B09）

Unmanaged（管理なし）→Creating（要求準備・実行）→Verifying（応答・実端点確認）→Pending（設定・記録更新）→Active（確定）。再作成はActiveからCreatingへ。解除はActive→Retiring（削除・解除中）→Unmanaged。保留は状態を保持して理由を付す。ファイル間・OSとの一括原子性を前提にしない。

同一フォルダの一時ファイルを排他的に作成し、書込完了・置換・再読込を確認する。設定は `v6/store.rs` 等の既存保存経路の原本退避、所有者・グループ・DACL、DPAPI暗号文と直前revision照合を継承。管理記録も同等のアクセス保護。OS操作成功、記録確定、設定保存、適用を独立に判定し、旧適用世代と保存済みの双方を保護する。

|L4の境界|処理・再開規則|
|---|---|
|F1 意図保存失敗|変更要求前に操作IDと意図を確定できなければOS操作0|
|F2 作成成功後の記録失敗|応答と旧記録・未確定証跡を保全。再発行せず、操作IDと両端を再照合できる段階まで保留|
|F3 応答未記録・不明|Creatingだけで所有認定せず、再作成・削除・設定変更をしない|
|F4 設定置換失敗|Pendingに新旧revisionを先行記録。旧原本なら保護して保留。再照合せず上書きしない|
|F5 設定更新済み・管理未確定|新revision・今回の応答・実端点・対象差分が一致すれば記録だけ確定。適用失敗は別表示し再適用へ|
|F6 削除中断・結果不明|Retiringを保持。自動再作成・再削除を抑止し、明示再確認へ|
|F7 外部変更|旧新どちらとも違うrevision、管理世代差、対象差替えは競合。外部原本を保ち再取得を案内|

### D02.5 編集と削除（J4・M-03、B04・B07～09・B12）

管理確定後だけInternal出力を未保存案へ補完。既存同一登録優先、新規は16枠内、既定が空のときだけ補う。選択票は方向・列挙世代・120秒を維持。入力・有効化・他編集・転送・Chainは変更しない。画面変更・票失効・上限時は勝手に保存しない。既存の保存・適用で登録確定。破棄・未保存終了・保存失敗でも管理は維持し次回操作で必要な補完だけ再提示。起動時に初回補完を繰り返さない。

削除は編集を保存・適用または破棄した状態で、両側の登録、既定、Trigger、全Chain（Call先・Loop内含む）、転送、手動接続、保存・適用・保留・実行中の参照、所有・隔離・解放を確認。未送信の他タブ編集はサーバーから見えないため、別画面での編集終了を案内し、検知した並行編集・未保存案は拒否。対象票を失効し他画面の後続保存でも対象の現在性を再検証。外部利用検知時は拒否し、検出限界と他ユーザーへの通信中断を警告。登録・Chainの削除は利用者自身が行う。

明示確認後、管理世代・revisionと所有証拠を再検査しRetiringを先に記録。存在時はAssociationと両端を直前に再照合し `midi loopback remove --association-id <確認済みGUID>` だけを実行。成功応答と事後不在で解除確定。既に消失した場合はD02.2の不在条件と同じ参照・解放検査の下、「管理のみ解除」を別に明示確認し、直前にも不在を確認してOS要求なしで解除。Retiring中の結果不明も明示再照合で不在が成立すればこの経路を使い、元の削除成功とは記録しない。対象不明・端点再出現なら停止。解除後は旧操作票を無効化する。

**M-03 異常保留からの管理のみ解除**

1. Creating・Verifying・Pendingで中断して保留した場合も、Active・Retiringと同様に `GET /api/loopback?refresh=1` で記録・応答・設定・実端点を読取専用で再照合する。GETでは記録確定・設定更新・OS変更をしない。所有証拠や記録の整合を回復できないペアは削除・引継ぎ・Association ID更新を禁止する。必要なら公式管理ツールでの確認・対処を案内し、外部操作の終了後に再照合する。
2. 過去の作成成功を証明できなくても、解除対象のローカル記録とスコープを特定でき、D02.2の不在判定、上記の参照なし・所有なし・解放済み、処理終了・隔離なしを確認できる場合に限り、既存の `POST /api/loopback/remove` の `releaseAbsent` で準備・明示確認を行う。操作の完了が不明で遅れてOSに反映され得る場合、対象や設定の不整合で安全を確認できない場合は保留を維持する。
3. 排他下で対象、管理世代、設定revision、不在と保護条件を再検査する。原因となった管理記録・障害証跡を無断消去せず、原記録を保全できなければ進めない。Retiringを経て管理世代を更新しUnmanagedを確定する。OS削除要求は発行しない。解除後は自動再作成を停止し、旧管理状態・旧操作票を失効させる。遅延結果は操作ID・管理世代・現状態の不一致で破棄し、管理・設定・OSに反映しない。

### D02.6 独立管理操作API案（B01～09・B12・B14）

既存のローカル限定、Host・Origin・Bearer、本文制限、秘密非表示を継承。通常の `/api/status` はキャッシュだけを返す。管理専用JSONは設定DTOに混ぜず、対象・CLIパス・引数・GUIDはサーバーだけが決定する。

|HTTPと経路|要求と結果|
|---|---|
|GET `/api/loopback`|状態取得。初回表示と明示再確認は `?refresh=1` で読取検査のみ。処理中は `?operationId=…` で既存結果を照会。自動変更・周期照会なし|
|POST `/api/loopback/create`|明示初回作成。共通要求＋編集版番号。完了時に補完候補・選択票を返す。重複作成なし|
|POST `/api/loopback/remove`|共通要求＋ `mode`（`remove` / `releaseAbsent`）、`step`（`prepare` / `confirm`）、未保存有無。準備は検査と確認票発行のみ。確定時は対象指紋・mode・世代・revisionに束縛した短期一回票を再検証|

共通要求は `managementGeneration`、設定の `revision`・`generation`、一回の `requestId`。重複・旧世代は変更せず再取得。応答は `tools`、`phase`、`availability`、`owned`、`registration`、`reason`・`nextAction`、現在の各世代とrevision、操作ID・段階・結果、必要時のみ確認票や補完候補。未取得は `unknown` とし不存在や失敗と分ける。200完了・202受付中・409競合／処理中・422参照等の拒否・503管理利用不能を区別。確認待ちでロックを保持せず、実行時は保存・再適用・トレイ再読込との同時変更を拒否する。

例：削除準備の `200` は `operationId`、`confirmationToken`、対象両端・影響を返し、削除自体は未実行。`202` は `operationId` と処理段階を返す。応答喪失時はGETで当該操作の状態を確認し、POSTを再送しない。GETで取得する状態と変更要求の両方を認証し、ブラウザのキャッシュから古い確認票を復元しない。

## D03／P5-03 版・共通ビルド・起動（J5）

- `scripts/build-editions.ps1` はFull・Trialの動的CRT配布候補だけを生成。新規 `target/editions/distribution-dynamic-<GUID>` 以下に版別出力。前後のclean HEAD、版、実feature、PEとハッシュを照合したペアだけに `builds.json` を作成。用途・動的指定・必須DLL・非同梱を記録し、旧対照・静的出力は配布対象外とする。
- 現行 `Cargo.toml` は0.1.0、Rust edition 2024。`src/menu.rs:62` は `CARGO_PKG_VERSION`。後続でCargoを唯一の版入力とし、`build.rs` で共通定数とWindowsリソースを生成。例 `1.0.0-dev.1`、`1.0.0-beta.1`、`1.0.0-rc.1`、`1.0.0`。[SemVer](https://semver.org/) に従い、表示は `ChainHub 1.0.0 · Trial Edition · abcdef123456`。完全HEADは記録用。Gitのない自己ビルドは `unknown`、変更ありは `dirty` とし、配布用は両方拒否。HEAD更新、参照先、packed-refs、版・素材変更時の生成漏れを防ぎ、配布では毎回空の出力先を使う。
- [Cargo features](https://doc.rust-lang.org/cargo/reference/features.html) の `trial` 単一フラグ、既定なし。`--features trial` のみTrial、無指定はFull相当。`--all-features` はTrialになるので配布用には使わない。5-Cで最小限の切替を先行し5-Dで配布手順化。`--locked --release --target x86_64-pc-windows-msvc`、同じclean HEADから別targetへ。設定保存先は `src/startup.rs` の `%LOCALAPPDATA%\ChainHub` 共通。
- `src/main.rs:375` の `Local\ChainHub.Instance` を両版で維持。[Localの範囲](https://learn.microsoft.com/en-us/windows/win32/termserv/kernel-object-namespaces)は同一セッションのみ。[Phase 1](phase1-specification.md)の複数セッション非対応と区別し、同じ設定への二重書込防止に、フォルダ確定後・初回読込／ログ開始前に専用ファイルを共有モード0で開き終了まで保持する案。存在自体はロックとしない。設定原本をロックせず原子的置換を維持。権限エラーと使用中を区別、取得できなければ書込前に終了。新旧版間の別セッション利用は保証しない。

## D04／P5-04 環境・CRT・サインイン（J6）

Windows 11 x64基本機能と、OSに公開された[MIDI 1.0端点](https://learn.microsoft.com/en-us/uwp/api/windows.devices.midi)、BLEのペアリング・Public一致、D02の任意CLIによる管理を別の能力として扱う。基本機能の最低版は個別APIの導入版から断定しない。開発PCは4.1-I記録で11 Home 26H2 26300.10253。外部ブラウザはローカルWebUI用。インターネットは利用者が公開リンクを開く場合等に限る。

**41I-D01**：4.1のVCRUNTIME140.dll通常importに対し、5-Aの静的CRT第一候補は5-Dで技術成立。固有の再配布許諾は未確定のまま、人間が確認・保守負担を考慮して動的CRTを採用。旧証跡は保持する。

[Rust Reference](https://doc.rust-lang.org/reference/linkage.html#static-and-dynamic-c-runtimes) に従い配布子プロセスの対象targetだけに `-C target-feature=-crt-static` を指定。ホストproc macro・通常Cargo・グローバル環境に波及させない。VCRUNTIME140.dllを要求し、Windows提供UCRTの `api-ms-win-crt-*` と区別。その他の未承認必須依存は拒否。V04・V09で実リンク・実ロードを確認する。

必須のMicrosoft Visual C++ Redistributable（x64）は採用MSVCビルドツールと同等以上のサポート中のv14。[公式案内](https://learn.microsoft.com/ja-jp/cpp/windows/latest-supported-vc-redist)の最新x64を推奨。ZIPにDLL・導入プログラムを含めず、起動前のQuick Startで導入不足と任意のMIDI管理Tools不足を区別する。導入時の昇格の可能性と本体の通常権限を明示する。

保守時はMSRC・Rust・採用依存を確認。共有DLLの修正は利用者に公式パッケージの更新を案内し、必要版と回帰を確認。exe組込部分に影響すれば修正版で両版再生成・影響回帰し、新しい版とハッシュで再配布。アプリから自動通信・自動導入しない。

**自動起動**：[HKCU Run](https://learn.microsoft.com/en-us/windows/win32/setupapi/run-and-runonce-registry-keys) の `Software\Microsoft\Windows\CurrentVersion\Run` に専用値 `ChainHub`、引用符付き絶対exeパスのみ、REG_SZ案。コマンド長260文字制約を検査、シェル経由なし。既存値不在でOff。設定表示時に読取り、独立した登録／解除の直前に再照合して結果を読戻す。別パス・別Edition・未知の値は自動上書き／削除せず、移動時は旧パスを示して再登録を確認。競合・アクセス拒否・実行無効化は登録済みと起動保証を区別。Windowsが遅延する場合がある。StartupApprovedの直接編集なし。代案はスタートアップショートカット（COM・移動時解決の検証増）。未署名はSmartScreen等の警告可能性と配布元・ハッシュ確認を説明し、保護無効化を求めない。

## D05／P5-05 リソース

`assets/brand/` 案に承認SVG・1024px以上のPNG・透過余白確認済みICO（16/20/24/32/40/48/64/128/256px）、トレイ用小サイズとfaviconを分離。受領時に原本・作者・ライセンス・ハッシュを固定。自動縮小を最終承認に代用しない。

[Windows RC](https://learn.microsoft.com/en-us/windows/win32/menurc/resource-compiler) の `rc.exe` で `ICON` と [VERSIONINFO](https://learn.microsoft.com/en-us/windows/win32/menurc/versioninfo-resource) を `.res` 化し [Cargo build script](https://doc.rust-lang.org/cargo/reference/build-scripts.html) の対象binリンク引数で渡す案。Windows SDK既存ツール優先。数値版は各16bitの `major,minor,patch,0` を範囲検査、文字列に完全SemVer・Edition・短縮HEAD、プレリリースフラグを付ける。未確定の会社名等を捏造しない。`src/main.rs:138` のIDI_APPLICATIONをモジュール内アイコン読込へ変更。DPI変更・Explorer再生成時の再登録、所有ハンドルの破棄と共有ハンドルの区別を確認。`src/webui.rs` に同一originの埋込favicon・About用PNGを追加し、CSPを緩めない。Edition区別は文字のみ。

## D06／P5-06 限定モック（配置・文言案）

変更部分だけを示す。`src/webui/app.js` の `busy`、`status()`、`connectionView`、既存 `midi-diagnostics` のdetailsを利用する。固定値・`(x)`・`{f}`・Chainアイコン・既存編集と全体保存はそのまま。

```text
ChainHub 1.0.0   Trial Edition  残り 12:34      [動作状態を更新] [About]
Action Chains | Triggers | Settings            [保存・適用] [再取得]
期限後：体験時間に到達。新規Chain起動は停止中。実行中の処理と転送は継続。
Full版：Full Edition（残時間欄なし）

Settings / Windows
  サインイン時に起動：未登録  [このexeを登録]  ※Windowsに即時反映
Settings / MIDI Devices
  入力・出力の管理とMIDI既定出力の下に「仮想MIDIポート（Loopback）」を配置。物理機器のみなら作成不要。
  Ch：ChainHub（ChainHubInternal）⇄ 音符：外部アプリ（ChainHubExternal）  [再確認]
  Tools未導入 [公式配布先] ／ Tools利用不能（理由・対処）
  未作成 [仮想ポートを作成] ／ 外部管理（利用のみ）
  作成済み・利用可能（終了後も維持） [仮想ポートを削除…]
  Internalを出力に補完しました。登録は未保存です。 [保存・適用]
  再作成中 ／ 管理処理保留（理由・対処） ／ 削除・管理解除中
  削除確認：両端名・対象ID・他アプリへの影響 [キャンセル] [削除]
  消失確認済み：OS操作なし [管理のみ解除…]
  参照中：登録・参照を解除して保存・適用してください（削除不可）

  機器名              状態                    対処
  Pad BLE             Windowsの接続復帰待ち   電源とWindowsの接続を確認
  Output 1            隔離中                  送信結果を確認し、診断を参照
  設定処理中：状態未取得。完了後に更新してください。  [接続状態を更新]
  ▸ 詳細診断情報（世代・所有・隔離・最大枠・欠落・失敗・内部原因）

About：承認アイコン / ChainHub / 版・Edition・短縮HEAD / [プロジェクトページ]
トレイ：版・Edition / Status Details / Open WebUI / Reload Configuration /
        Open Configuration Folder / Open Log Folder / Stop All Chains / Exit
```

`src/menu.rs:75–76` と `src/main.rs:90,192` に **Open Log Folderは既に存在**。追加重複なし、維持と回帰のみ。WebUIでは未取得を0・切断と誤表示せず、異常の対処を展開前にも出す。管理・自動起動は固定操作の認証済みAPIのみ。既存loopback bind、Host/Origin・Bearer、本文上限、CSP、秘密非表示を継承。任意パス・コマンド・任意Associationの直接指定なし。外部リンクは固定HTTPS、利用者操作時のみ、referrer・opener遮断。テレメトリーなし。

## D07／P5-07 文書設計

|配置案|掲載順と根拠|
|---|---|
|`README.md`、`README.ja.md`|相互リンク、承認アイコン・製品概要、構成図（OSC/MIDI→Trigger→Chain→OSC/OBS/MIDI、別枝でPass Through）、機能・実画面、例、要件、導入・設定・更新、Edition、条件付き実測、自己ビルド、ライセンス・ガイド|
|`docs/user-guide.md`、`docs/user-guide.ja.md`|展開・起動・トレイ、ローカルWebUI、設定と退避、機器再選択、OBS接続、OSC入力でシーン変更、CC→Linear→音量、Filteredの一致抑止と期限後動作、循環防止、任意Tools導入・一時ペアの所有と条件付き再作成・外部同時管理非対応・削除と消失時の解除、診断、停止、自動起動解除、更新・復元・未確認事項|
|`CHANGELOG.md`、`LICENSE`、`THIRD-PARTY-NOTICES.md`、`licenses/`|初回1.0.0の完成機能を利用者視点で記す。内部試験・開発途中の修正履歴を羅列しない。MITと第三者原文・対象範囲を分離|
|`docs/assets/`、`distribution/` 案|図版・匿名化した正式版実画面、ZIP用日英導入説明の原稿。旧READMEから参照されるPhase 4測定アンカーを維持するか、移設とリンク修正を別承認。旧文書削除なし|

5-Fは構成・本文・例・取得条件、5-Gで最終画像と数値を照合、5-Hで日英差分確認。タグ前に文書だけを更新した場合もD08の最終HEADから両版を生成し直す。

## D08／P5-08 配布・権利

### 依存棚卸し（基準時点、配布許可判定ではない）

`Cargo.lock` は本体込み85件。`cargo metadata --frozen --format-version 1 --filter-platform x86_64-pc-windows-msvc` は本体を除く74件。ローカルCargoパッケージのmanifestとライセンス類134ファイルを特定・ハッシュ化（Git外 `target/5a/windows-inventory.json`）。これはビルド用・開発用を含み得る候補集合で、実際のリンク集合ではない。以下は原文確認用索引。`@` 後は採用版。

|宣言|対象|
|---|---|
|MIT（17）|axum@0.8.9、axum-core@0.5.6、bytes@1.12.2、data-encoding@2.11.1、http-body@1.1.0、http-body-util@0.1.5、hyper@1.13.1、hyper-util@0.1.22、mio@1.2.5、slab@0.4.12、tokio@1.54.1、tokio-macros@2.7.2、tokio-tungstenite@0.30.0、tower@0.5.3、tower-layer@0.3.3、tower-service@0.3.3、zmij@1.0.23|
|MIT OR Apache-2.0（順序逆含む53、MIT選択案）|atomic-waker@1.1.2、base64@0.23.1、block-buffer@0.12.2、cfg-if@1.0.5、chacha20@0.10.2、const-oid@0.10.3、cpufeatures@0.3.2、crypto-common@0.2.2、digest@0.11.3、futures-core@0.3.34、futures-sink@0.3.34、futures-task@0.3.34、futures-util@0.3.34、getrandom@0.4.4、http@1.6.0、httparse@1.10.1、httpdate@1.0.3、hybrid-array@0.4.16、itoa@1.0.19、log@0.4.35、mime@0.3.18、percent-encoding@2.3.2、pin-project-lite@0.2.19、proc-macro2@1.0.107、quote@1.0.47、rand@0.10.5、rand_core@0.10.1、serde@1.0.230、serde_core@1.0.230、serde_derive@1.0.230、serde_json@1.0.157、sha1@0.11.0、sha2@0.11.3、smallvec@1.16.6、socket2@0.6.5、syn@3.0.10、thiserror@2.0.21、thiserror-impl@2.0.21、tungstenite@0.30.0、typenum@1.20.1、uuid@1.29.3、windows@0.101.0、windows-collections@0.101.0、windows-core@0.101.0、windows-future@0.101.0、windows-link@0.2.1、windows-link@0.101.0、windows-numerics@0.101.0、windows-reference@0.101.0、windows-result@0.101.0、windows-strings@0.101.0、windows-sys@0.61.2、windows-time@0.101.0|
|その他4|memchr@2.8.4（Unlicense OR MIT→MIT案）、sync_wrapper@1.0.3（Apache-2.0）、matchit@0.8.4（MIT AND BSD-3-Clause、LICENSE.httprouter含む）、unicode-ident@1.0.27（MIT OR Apache-2.0に加えUnicode-3.0、LICENSE-UNICODE含む）|

対象外10件は[crates.io](https://crates.io/)の版別API `/api/v1/crates/{name}/{version}` の宣言とlockチェックサムを照合。bumpalo@3.20.4、js-sys@0.3.107、libc@0.2.191、rustversion@1.0.23、wasm-bindgen@0.2.130、wasm-bindgen-macro@0.2.130、wasm-bindgen-macro-support@0.2.130、wasm-bindgen-shared@0.2.130はMIT OR Apache-2.0。r-efi@7.2.0はさらにLGPL-2.1-or-laterも選択肢、wasi@0.11.1+wasi-snapshot-preview1はApache-2.0 WITH LLVM-exceptionまたはApache-2.0またはMIT。Windowsでの不採用は最終グラフで再確認する。

- これらの宣言には商用利用・バイナリ再配布可能な選択肢がある。[MIT](https://opensource.org/license/mit)は著作権・許諾表示、[Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0)は本文・該当NOTICE・改変明示等、[BSD-3-Clause](https://opensource.org/license/bsd-3-clause)は免責含む表示と推奨名義制限、[Unicode](https://www.unicode.org/license.txt)は該当原文を維持。最終的に各版の実ファイル、サブディレクトリの例外、[Rust標準ライブラリ等](https://github.com/rust-lang/rust/blob/8bab26f4f68e0e26f0bb7960be334d5b520ea452/COPYRIGHT)と生成物も点検する。依存名の列挙だけでは不十分。
- `src/webui/osc-catalog.js`・`osc-picker.js` はChainPad 8227229 MITと[VRChat Wiki版71908](https://wiki.vrchat.com/index.php?title=OSC&oldid=71908)由来の翻案表示あり。[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/legalcode)対象部分は帰属・原典・翻案・同一条件・ライセンスリンクを画面と配布物で維持し追加制約を課さない。対象データと自作コードの境界、他のUI素材、アイコン・図版・スクリーンショットの権利を5-Fで確認。MITのみの包括表示にしない。
- 開発PCにVS Community 2022 17.14.37710.0と2026 18.9.12112.369、VS18下MSVC 14.44.35207／14.51.36231あり。インストール済みというだけで実使用版を決めない。[Community 2026](https://visualstudio.microsoft.com/license-terms/vs2026-ga-community/) のIndividual Licenseは個人が自分の販売用アプリを開発・テストする場合を含む。組織・請負等は別確認。[Build Tools 2026](https://visualstudio.microsoft.com/license-terms/vs2026-ga-diagnostic-buildtools/) はVS製品ライセンスの補完条件等を確認。別版採用時は当該版で再調査する。
- VS18 `Licenses/1041/Redist.txt` が示す[再配布リスト](https://learn.microsoft.com/en-us/visualstudio/releases/2026/redistribution)とCommunityのDistributable Code条項を照合。対象リスト、主要機能追加、配布先・利用者への保護条件、補償・制限、未リリースコンポーネントの扱いを確認する。VCランタイムDLL等のリストを静的lib全般の許諾と読み替えない。
- ローカル `Windows Kits/10/Licenses/{10.0.22621.0,10.0.26100.0,10.0.28000.0}/sdk_license.rtf` のDistribution Requirementsには、対象 `.lib` はプログラムとのリンク結果のみ、主要機能追加、保護条件等がある。動的版のSDK/UCRT、msvcrt.libの起動コード、vcruntime.lib等を実入力・MAPで区別し、公式資料から適用文書・有償配布条件・不明点を記録。別途導入のVCランタイム自体は再配布しない。非採用の静的CRT固有条件を除き、適用許諾が未確定なら配布保留。MITソース公開とMicrosoft対象物の配布条件を分離する。

### 成果物と公開境界

後続でGit管理する `scripts/package.ps1` 案。clean HEADと版を固定し、終了時も一致確認。両版のPE・自己表示・Trial有無を照合してから別ディレクトリへ `ChainHub-1.0.0-{Trial|Full}-win-x64.zip` を新規作成。各ZIPは `chainhub.exe`、日英Quick Start、`LICENSE`、`THIRD-PARTY-NOTICES.md`、必要な原文 `licenses/` の許可リスト。設定・ログ・PDB・開発用資材・認証情報を含めない。全階層を別領域へ展開しパス・件数・SHA-256・起動を検査。ZIP外の版別台帳にHEAD、版、Edition、target、lock/素材ハッシュ、採用ツール実体・版、flags/features、日時、exe・全収録物・ZIPのサイズとSHA-256、適用条項・証跡を保持。秘密や個人パスを公開台帳に含めない。

公開URLは承認時に確定。MITと許諾済み部分のソース、ビルド手順・文書だけをGitHub対象とし、履歴を含め配布不可物を点検。タグ・Releaseと外部配布は別承認。公開後は対象コミット・版・URL・取得物のハッシュを照合し、不一致なら初回事実を保持して停止。既存タグ・配布物の差し替えはしない。

## D09／P5-09 Keyboard Trigger

**正式採用の根拠**：P-Aの代表実入力とP-Bの限定注入でホットキー判定・通常配送・自己入力識別は実施対象範囲でPASS。第2段階で方式評価を保留した理由は、隔離試験器のデスクトップ残留（5DP-L01）。限定調査とAdvisor追加レビューを経て、人間がこの制約を受容し、方式採用の阻害事項から分離した。製品に試験用デスクトップの作成・切替処理を導入しない。F12は非抑止検出での安全性未確認のため許可表に含めない。

**5DP-L01**：限定調査時にRun 2～6の5件が残留。フック未使用のRun 2・3でも発生したため、フック使用は残留の必要条件ではない。原因・参照元は未確定で、フックとの因果関係を完全に否定したわけではない。通常デスクトップへの復帰、最終試験のフック解除・正常終了の成立証跡を維持し、完全解放に関するPA-12・PB-10はHOLDのままとする。次回実環境試験前の確認は[検証計画](phase5-verification-plan.md)のV11に従う。

KB-J3の自己識別は、注入属性と起動ごとの自己印を両方確認できる場合に限り、修飾・主キーのdown/upを状態更新前に除外する。印なしは通常判定となる。将来のHID Action実装時に、印消失・再生成・出力中の再同期と、実出力から同一／別Chain・Loop・Callを介した再帰を必ず検証する。

### D09.1 入力方式と境界（Q1・4・5・7）

正式採用方式は [WH_KEYBOARD_LL](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc)。同じ対話デスクトップ内で通知された押下・解放、修飾、[注入フラグと追加情報](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-kbdllhookstruct)を扱い、全経路で後続フックの結果を返す。自前の抑止・再送はしない。他フックやOSの抑止まで解除できない。インストール元のメッセージ処理が必要。遅延するとOSによる無通知解除があり、登録成功だけで健全性を証明できない。

|対案|利点|主な不成立・未確認点|
|---|---|---|
|[RegisterHotKey](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey)|登録単位の通知、MOD_NOREPEAT、低負荷|予約・他登録と競合。前景への通常配送を保証する契約がなく、WM_HOTKEYだけでは解放・自己出力識別が不足|
|[Raw Input](https://learn.microsoft.com/en-us/windows/win32/inputdev/about-raw-input)|INPUTSINKによる非同期受信、make/break、通常入力と併存。Microsoftも低レベルフックの代替に推奨|デバイス情報とソフト入力の出所は異なる。外部注入の到達・自己印の保持を保証できず、Q5要確認|
|[GetAsyncKeyState](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getasynckeystate)等|限定的な状態照合|周期監視は短押し・順序・出所に弱い。低位ビットは信頼不可。通常のWM_KEYDOWNだけでは非前景不可|

ユーザー切替・セッション切断・ロック・サスペンドの通知時に受付を閉じ、未受付票と押下状態を失効。復帰通知だけで再開せず、同一セッション・通常デスクトップ・解除・状態再同期を確認する。既存トレイの電源通知と、必要時だけ自セッションのWTS通知を登録・解除する案。通知の欠落・順序逆転、昇格差・UAC、ロック開始時の競合は未実証。イベントを観測できない状態と「全キー解放」を混同しない。別ユーザー・セキュアデスクトップの入力取得、昇格やUIAccessは行わない。

`windows-sys` 0.61系の既存WindowsAndMessagingを利用し、同期・セッション通知には必要に応じ `Win32_UI_Input_KeyboardAndMouse`、`Win32_System_RemoteDesktop` 等のfeature追加を別申請する。新規crate・常駐サービス・配布DLL不要の見込み。User32、Wtsapi32等の実依存・SDK条件と両動的版のPEをV04/V08で再確認。今回は追加なし。

### D09.2 識別と状態機械（Q2～5・8）

- 文字ではなくS09の許可表にあるWindows仮想キーを基準とする。保存名案は `A`～`Z`、`Digit0`～`Digit9`、`F1`～`F11`・`F13`～`F24`、`Num0`～`Num9`・`NumAdd/Subtract/Multiply/Divide/Decimal`、`Space/Tab/Enter/Backspace/Escape/Left/Right/Up/Down/Home/End/PageUp/PageDown/Insert/Delete`（スラッシュは列挙）。主EnterとテンキーEnterは同一扱い案。NumLock Offで移動キーになる場合は通知VK側に合わせ、ラベルにも明示。物理位置固定は保証しない。押下中のVK変化は利用可能なscan＋extendedで解放を対応付け、不明なら再同期。文字変換・IME内容取得なし。
- 左右の修飾は別々の押下ビットから論理和を取る。両Ctrlの片方だけを離してもCtrlは維持。Ctrl・Alt・Shiftの正規化集合と主キーの組を完全一致。Win押下中は不一致。AltGrがCtrl+Altとして見える配列は衝突し得る。Ctrl+Alt+Delete、Alt+Tab、Ctrl+Esc、Alt+Esc等は除外。一般アプリのショートカット競合をOS予約違反とはしない。
- 対象主キーの状態は解放・押下済・解放待ち。解放→最初のdownだけ評価し、不一致でも押下済にする。通常/システムのdown反復は無視、upで解放。修飾変化だけで評価しない。解放順不問。複数の独立した主キーは別々に判定。機器横断で同一キーが重なる場合の完全な物理状態識別は対象外。
- 適用時は既知の押下を保持し、新規対象・起動・復帰には同期区間を設ける。コールバック外で対象キーと左右修飾だけを一度照合し、既押下は解放待ち、既押下の修飾も解放・再押下まで組合せに使わない。同期中に変化した対象は観測順と整合しなければ解放待ち。フック内の非同期状態照会はイベント反映前で使えない。アクセス不能でも0が返るため0だけを根拠に再開しない。信頼できない場合は受付停止・再同期案内。V11-Pの代表確認にとどめず、短押し取りこぼしと誤再発火の境界を製品V11で確認し、不成立なら判断を戻す。
- **HID出力は現行に存在しない**。Q5は将来の出力経路を含む必須契約。将来SendInput等を採る場合に限り、プロセス起動ごとの非公開識別値を全自己出力の押下・解放・修飾に付し、注入属性と識別値が共に一致するイベントを状態更新より前に除外する案。自分のupで利用者の押下を解除せず、自分の修飾で他の主キーを成立させない。時間窓による一括停止、注入全拒否、PIDとみなす処理は禁止。生の追加情報は保持・出力しない。他ソフトの通知は同じ判定へ。識別値は認証ではなく、欠落・変換・偽装、物理相当の仮想HID、別ソフトによる再生成には保証なし。自己出力中の再同期にもOSの合成状態が混じり得る。区別不能なら当該出力との同時使用を正式対応にせず人間判断。実HID合格に読み替えない。

### D09.3 設定とAPI（Q6～8）

```json
{
  "keyboard": {"enabled": false},
  "triggers": [{
    "id": "c2da354e-9d0c-4f80-a4b3-2a30daed4f02",
    "name": "切替", "enabled": true,
    "chain_id": "e667f6db-b8f6-4237-8882-a12a5a029a8a",
    "match": {"mode":"keyboard","key":"K","modifiers":["ctrl","shift"]}
  }]
}
```

設定抜粋。上例では `keyboard.enabled=false` でも行の `enabled=true` により監視対象となる（D12）。既存Triggerの論理UUID・名称・参照・有効フラグは共通。複製時だけ新UUID、編集・切替時は維持。`Match::Keyboard` はOSCアドレス取得前に分岐。表示のEsc/Escape、Control/Ctrl等は編集時に正規名へ。保存は正規名、修飾はctrl→alt→shift順。入力順を集合化し、同一修飾の二重指定、未知名・フィールド、型違い、未対応組を拒否。個別有効行同士は `(主キー, 修飾集合)` で重複検査し両UUIDを返す。無効行も形式・参照は検査。既存OSC/MIDIの索引・重複条件には混ぜない。

**Schema Version 1維持（KB-J5）**：keyboard欠落かつKeyboard行なしは未使用。行ありでブロック欠落は拒否。読込だけで書き換えない。形式はD12に従う。使用時は旧版が未知フィールド・modeで全体拒否し、原本を保持することを旧版試験で確認。Keyboard非対応版へ戻す場合の事前退避と全Keyboard行削除後の未使用形式を確認。保護できなければ変更を止め、Schema更新・移行・復旧案を別審議。

**API互換契約（KB-J5）**：`midi_v6` を維持しつつ、新画面の設定取得・検証・適用・再適用に `keyboard_v1` 対応を示す明示的な要求・応答ヘッダーを使う。新画面は取得時の応答で対応確認前に編集不可。公開設定と編集本文ではkeyboardを常に必須とし、混在した旧JSによる項目脱落も拒否。旧画面はディスク・適用中・候補の全てにKeyboard設定がない場合のみ従来の通常保存を許し、S02を維持する。一つでも使用中、読込不能、または併存が不明なら非対応画面には設定を渡さず、更新も保存前に拒否し再読込を案内。判定はサーバー側でrevision・generation再検査と同じ排他下に置く。接続・管理等の独立APIは既存のformat・世代・票を維持し、設定を書き戻す全経路で未知情報を落とさない。能力交渉も契約追加であり、代案は識別子更新と全利用箇所の一括移行。旧画面の誤変換・欠落を防止できない場合は停止し、代替案を人間に提示する。管理記録の形式・所有・保護は不変。

### D09.4 実行・切替・資源（Q1・3～5・7・9）

製品実装ではOSC・MIDI・OBS・Loopback管理の独立性を維持する。Trialは既存の60分制限に統合し、Fullは制限処理をコンパイル時に除外する。

1. 個別有効なKeyboard行がある時だけ専用メッセージスレッド最大1本。登録表は適用前に構築し、判定中の置換・解放を避ける。コールバックは必要な状態と定数時間の索引だけを扱う。待機、I/O、画面、ログ、文字列化、動的な全件検索、Chain実行を置かない。自己印除外後、登録主キーと必要修飾以外は直ちに通す。
2. 一致時だけ `(設定世代, 受付世代, Trigger UUID)` を専用有界FIFOへ非待機投入（容量32、既存MIDI枠を流用しない）。満杯は新着を破棄し飽和累計だけ通知、押下済状態を維持しリピートで再送しない。空→非空時の通知と受信側再確認で起床漏れを防止。終了・停止・設定処理を優先し、既存coreの各反復で最大1件、待機selectにも起床を追加。32反復／1msの譲渡条件を維持。
3. coreで世代・受付状態・UUID・有効性を再検査して現在のChainIdを解決し `Engine::request` へ空の受信引数で渡す。Trialはここでのみ判定、Ignore/Restartより先。期限前に押しても受付が期限以後なら拒否。Call・Loopは既存実行内。固定値・LoopIndexは従来どおり。受信引数参照は変換前のMissingArgumentとして既存エラー処理に従い、キー値・仮の0を作らない。共有Chain自体を禁止せず、参照に注意を表示。
4. 設定は現行revision・generation・一括保存・秘密保持を継承。保存前に純粋検証、保存後の切替前に必要な入力資源を閉門状態で準備。既存Workerは再利用。準備不成立ならOSC再bind・MIDI activate前に候補破棄、旧世代を維持し「保存済み／適用失敗」と再適用を提示。既存の切替失敗時も未公開候補を破棄。成功時は旧受付を閉じ旧票失効、既存Engineの終了処理後に新世代公開、同期後に受付開始。切替後の障害はKeyboardのみ利用不能として他系を止めない。初回起動で旧世代がない時も他系を利用可能とし、未稼働を明示する。
5. トレイStopとStop All Chains Actionの確定点でKeyboard受付世代を更新し待機中の旧票を破棄する。押下済は維持し、新しい押下のみ許可。Stop Action発行元の継続、既存OSC/MIDIの待機規則は変えない。有効行0件への切替・終了時は先に閉門し、通知解除・フック解除・処理中参照の消滅・スレッド退出まで所有を維持。解除API成功だけで解放としない。応答なしなら二重作成せず隔離・解放未確認を表示し、既存Exit全体2秒を延長しない。

### D09.5 画面・プライバシー（Q4・6～8）

Triggersの入力種別にKeyboard、主キー選択、修飾チェック、直接登録ボタン、組合せプレビューを追加。有効・無効は各Triggerで設定する。直接登録は認証済み同一PC画面から明示開始し、単一の一時停止権を取得。受付世代更新・旧票失効の確認応答までは入力案内を出さない。他タブはbusy。適用済みの有効行が0件なら直接登録のために監視を起動しない。

直接登録中だけフォーカスした専用欄のブラウザkeydownを使い、repeat・変換中・未知入力を採用しない。`code`（位置）・`key`（配列等に依存）と修飾から許可表で一意に対応する時だけ候補を表示し、JIS/USで曖昧なら手動選択へ。文字列や汎用キーストロークをサーバーに送らない。主キーの解放・確認後に編集案だけ更新。ブラウザ予約操作を強制解除しない。

完了・取消・フォーカス喪失・画面破棄・世代変更で終了。通信断は延長なしの短い一回限りの期限（最大30秒）で停止権を失効し、画面も期限前に受付を閉じる。期限切れ・古い応答は登録に使わず、入力側は再同期してから再開。登録のための一時停止は利用者に範囲を明示し、Q5の時間マスクには使わない。開始前の操作やブラウザ停止時に完全同期できないリスクが残る。通信断の検出時には終了し、検出できなくても期限で失効。OSC・MIDI・通常入力配送は維持する。

状態は有効登録なし／同期中／登録済み／登録操作中／利用不能／解放未確認を区別。最後に確認した登録結果と適用中件数、重複・適用失敗・飽和・再適用手順のみを表示。無通知解除の即時検出、他アプリとの競合検出は保証しない。画面に自己診断用の入力履歴を置かない。通常・Debug・障害時ともキー列、未一致情報、入力文字、対象アプリ名、追加情報を保存・送信しない。明示的な設定と既存Chain実行ログを分離する。

## 5-G+ 設計 D10～D23（各P5同番号、V12対象）

### D10・D11・D21　設定と実状態（Q3）

General＝自動起動・基本設定、OSC＝Receive／Destination、OBS＝WebSocket・接続状態、MIDI＝標準Loopback・入力・出力・既定出力、Diagnostics＝ログ・詳細診断。エラー移動や詳細からの復帰も同じ編集セッションで扱う。

- `webui/app.js` の既存3画面と一つのdraftを維持。Settings内の5分類は広幅で左、狭幅で上に折り返すボタン群（選択名・aria-currentあり）。画面内移動でload/resetDraftを呼ばない。分類変更だけならパネルのhiddenを切替え、未確定文字列、IME入力、OBS秘密の編集意図、検索選択、折り畳み、フォーカスを保つ。秘密をURL、永続ストレージや診断に出さない。検証は全分類、エラー時は該当分類を開き項目へ。即時のWindows自動起動、接続テスト、管理操作には個別の結果を表示する。
- 入力／出力を追加→既存midi/devicesを明示要求→方向で絞り、候補の競合理由を示す→編集案に追加。検索なし・0件・部分取得・失敗を区別し取消は登録を変更しない。既存の再検索による選択失効を予告し、古い応答・別draft・失効tokenで確定しない。UUIDで参照し、同名・方向違いを推定結合しない。再指定・手動接続・再接続・Pass Throughを保持。
- 標準ペアはC++案のまま。管理世代、要求ID、base、所有確認、既存の削除前条件・確認を維持。外部ペアは利用のみ。自動再作成条件は変えない。Association ID限定更新で論理UUIDと参照を維持。Internal補完は既存出力優先、未設定の場合のみ既定化。作成結果と未保存の出力補完を別表示する。標準ペア不在を現行世代で確認した場合のみ「未作成」とする。即時管理と保存が必要な登録・既定変更を分け、再作成条件・競合注意・診断を残す。狭幅では接続図を縦にする。
- 有効指定・適用中世代・最新取得状態を分離。未取得や世代不一致で接続済みを推測しない。占有・隔離・候補複数・接続失敗は理由と安全な次操作を通常面にも残す。既存詳細の管理情報、カウンタ、ログ参照をDiagnosticsへ集約し相互移動可能にする。APIに出ない証拠は内部照合のまま。手動更新、既存の操作中限定照会・Trial表示更新以外に周期処理を足さない。

### D12　Keyboard（5-G+ Q1最終判断：S09 Q7・S12共通）

**旧フィールドは形式維持専用。** Schema Version 1、`midi_v6`、`keyboard_v1` と既存の構造・型検証を保つため、`keyboard.enabled` は真偽値として受け取り、行がある場合は通常保存でも受領値を往復する。初回追加時は既存APIが未使用時に補うfalseを使う。最後の行を削除して明示保存する時は未使用表現（false・行なし、ディスク上のブロック省略）を使う。起動・読込・再適用だけで原本を書き換えない。未知項目・不正形式・能力不一致・競合の保護はD09.3どおり。旧全体値の動作互換性は求めず、専用の移行状態を持たない。

**判定は個別行だけ。** `keyboard/state.rs::Table::build` は `Match::Keyboard` かつ行の `enabled` がtrueのものだけを登録し、0件なら表なし。`keyboard.rs::accept` から全体値の検査を外し、行種別・個別有効・UUID・世代・epochを再確認する。`core.rs` の公開処理と診断は適用した有効行の有無を使い、障害・解放未確認は別に保持。旧全体Off・個別Onでも正常適用後に監視・受付し、逆なら監視しない。

`app.js` は全体スイッチとその誘導を外す。新規作成・複製・種別変更で新たにKeyboard行を作る時は無効。既存行の再表示や直接登録は個別値を変えない。Keyboard起因の再適用導線は適用済みの有効行・診断を参照し、他の再適用条件を保つ。通常の確認と一括保存・適用で確定し、未保存の編集は監視に反映しない。

`prepare`→`publish` とD09.4の障害処理を維持。0件から有効行ありで準備・公開・同期後に受付。有効行あり同士はWorkerを再利用し旧票を失効。0件になれば受付遮断・解除し、解放未確認なら再生成禁止。直接登録は単一停止権と30秒上限、通常配送を保持。自己注入はinjectedと自己印の積で除外。Trial期限はEngineで判定。監視方式・資源上限を維持し、キー履歴・ポーリング・依存関係を追加しない。

### D13～D15　素材とWindowsメニュー

Q4：正式採用 `ChainHub-Phase5-G-Plus-Icons-v1.1.zip`（SHA-256 `d344e4293a9bde892351632a2f07d3604323020560b4e0b4cf69e72f30db222a`）。Lucide 0.544.0、`ec567e59fc3be92f82bbb4724d6db4a7992a9f4d`。ICON-MAP.csv／icon-map.json、INVENTORY-CROSSWALK.csv、GAP-COVERAGE.md、DESIGN-AND-INTEGRATION.md、SOURCE-MANIFEST.csvを基準に、50意味ID・SVG原本49種と派生PNG 56点を用途・版・取得元・ハッシュで追跡する。Ch、favicon、通知ICO、(x)、変換図、標準部品は維持。

Q5のv1.1割当：reload-config＝refresh-cw、open-config-folder＝folder-cog、open-log-folder＝folder-open、exit＝power。WebUIの状態更新（refresh）とトレイの設定再読込（reload-config）は図形のみ共用し、意味ID・表示名・操作を区別する。

現行の単一path生成を、固定IDから静的SVG全体を選ぶ方式に変更する設計。複数のpath・circle・rect・lineと属性を保持。24×24、線幅2、round端・結合、currentColor、標準18 CSS px（用途別16/20/24）。寸法はCSS、装飾はaria-hidden、単独ボタンは操作名・フォーカス、状態・危険操作には文字。利用者入力を図形として解釈しない。CSP緩和、外部CDN・Webフォント・実行時ライブラリ、常時回転なし。

実装承認後にソースと両版の `licenses/Lucide-LICENSE.txt` に提供原文（ISC＋Feather由来MIT、著作権・許諾・免責全文）を保持し、各ルートの `THIRD-PARTY-NOTICES.md` へ版・固定取得元・権利区分・加工内容・原文参照を追記する。既存通知や素材の権利は維持。配置・追記本文は第3段階提出資料のLICENSE-POLICY.mdに固定。

Q5：`menu.rs` の標準HMENUは ChainHub、Version／Edition（短縮HEAD維持）、Status、Status Details、区切り、Open WebUI、Reload Configuration、Open Configuration Folder、Open Log Folder、区切り、Stop All Chains、Exit。英語名・標準描画・選択・キー操作・既存ID・busy無効化・詳細エスケープを保持。6操作に画像、Status Detailsは任意。文字項目にSetMenuItemInfoWのMIIM_BITMAPでDIBを追加する。独自描画に変更しない。

開く時に実際のメニュー背景の明暗と有効DPIを確認。native-map.jsonとPNG-MANIFEST.jsonの明暗16/20/24/32物理pxから選ぶ。既存環境で事前変換し、透過PNGのstraight RGBAを各色 `(成分×A+127)/255` の整数商で乗算済みBGRAに並べ、上から順に32bit DIBへ複写する設計。新規デコーダ依存は加えない。テーマ・DPI不明、高コントラスト、画像作成・設定失敗は文字で成立させる。常時監視なし。親子メニュー破棄後に所有HBITMAPだけDeleteObject。途中失敗も同じ順。`main.rs` の通知HICON、Explorer再登録、DPI変更時の寿命と分離する。

### D16・D17　操作結果の根拠と共通選択表示

**D17 共通選択表示（A案）**：Settingsのカテゴリ、Action Chain・Triggerの一覧および同等の選択リストに同じCSSを適用する。既存の選択状態（`aria-current` 等）を参照し、選択行の背景 `#27313D`、主文字 `#FFFFFF`、アイコンは既存アクセント色、角丸は基本2px。ミント背景・左端ライン・右端マークは設けない。広幅の左列と狭幅の上部で共通とし、画面別の上書きは作らない。

未選択行のホバーは暗いグレー、選択中のホバーは選択背景を保ち主文字に下線。キーボードフォーカスは既存の外周アウトラインで重ねて示す。上部メインナビの下線、状態・補助表示、編集差分、追加等の操作ボタン、無効状態、操作契約、アイコンv1.1は変更しない。

編集差分（秘密変更を含む）、処理中、ディスク結果、適用世代、直近エラーを独立保持。保存・再適用前に全実行中Chainの停止と該当手動接続の解除を確認し、破棄は全画面が対象と示す。下部の全体操作領域を維持し実高分の余白とフォーカス移動を確保。Primary＝主要確定、Secondary＝検索等、Destructive＝削除・停止、Disabled＝実行不可と理由。Successは確認済み、Warningは未反映等、Errorは失敗、Neutralは通常・未設定。「直接登録」は「保存・適用」と同じPrimaryの濃色文字・アイコンを使う。

Q2：未変更→編集中・未保存→検証中→「保存・適用中」。単一applyの内部境界を推測せず現行APIを維持。保存失敗は編集維持。saved=trueかつerror=applyなら保存済み・未適用＋適用失敗。再適用中は「適用中」、再適用は保存なし。成功応答の適用世代を確認して適用済み。pendingの読込は保存済み・未適用。取得不能・結果不明時は成功印を消し「現在の状態を確認」で既存configを読取専用照合。世代・revision差・pendingまたは取得失敗を表示し、元の要求の成否を断定しない。draft・baseを更新せず、自動再送・上書き・破棄なし。競合時も編集を保持し、置換を伴う再取得・破棄は別途確認。busyで重複要求を防ぐ。対話中止は「取消」、閲覧終了は「閉じる」。同じ効果の両方を並べず、効果が異なる操作には対象と結果を明記する。

### D18～D20・D22・D23　編集と案内

階層番号とLoop末尾に同番号を併記し、折り畳み時は回数と件数、Call先は同名を識別。動的値は参照元と単位を優先し、ドラッグとボタン移動、参照変更確認・循環拒否を残す。Trigger有効状態、選択位置と編集差分を区別。種別で項目を絞り、既存検証の範囲・単位、失効参照、関連エラーを該当欄と要約に結びつける。Waitは固定整数1～3600000 msだけ概要に換算値を併記し、入力直下も即時更新。時・分・秒はゼロ単位と小数末尾のゼロを省略し、ミリ秒精度を保つ。空・不正・範囲外・動的指定では換算しない。

Q3：既存の各機能内に空状態と次操作を表示。Chainなし→Chain追加、Triggerなし→既存Chain選択または先にChain追加。MIDIなし→方向別追加、標準ペアなし→管理条件確認、Tools不足→任意導入案内、OBS未設定→接続設定へ。初回専用画面、自動作成や外部起動なし。Chain・Action固有の有効フラグなし。Q6：V12-22の8条件で可変列はminmax(0,1fr)、長文は折返し、操作群は複数行、ダイアログは高さを制限し内部スクロール。D15の英語名を維持し既存混在表記を整理。日英文書の更新は5-H。
