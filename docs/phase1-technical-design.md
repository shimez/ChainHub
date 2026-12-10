# ChainHub Phase 1 技術設計書

- Version: 0.1.0
- Updated: 2026-12-10
- Status: 承認済み（実装・依存追加は未承認）
- 対象: Phase 1-A、1-Bとの接続境界
- 基準: [基本仕様書 v0.2.0](phase1-specification.md)（99dcf60）。製品動作は同書を優先する。
- 関連: [開発計画](phase1-development-plan.md)・[検証計画と仕様対応表](phase1-verification-plan.md)・[開発ルール](../AGENTS.md)・[Phase 0報告](../PHASE0.md)

## D1. 構成と所有権

**確認済みの出発点：** `src/main.rs` はGUIサブシステム、非表示トップレベルウィンドウ、`GetMessageW`、通知アイコン、Explorerの再登録通知、セッション内mutexを実装する。現在のExitはメニューから直接 `DestroyWindow` する。以下は変更後の設計であり、性能・動作の実測ではない。

```text
Win32 GUI ──管理要求──┐                 ┌─設定I/O（要求時、同時1件）
将来のWebUI ────────┼→ コア専用スレッド ←┘ 検証済み候補／失敗
IPv4 UDP・期限・送信可 ─┘   Tokio current_thread
                         ├→ UDP送信
                         ├→ 有界キュー → ログライター → logs/
                         └→ 最新状態 → GUIに変更通知（WebUIも取得可）
```

| モジュール案 | 所有するもの・操作 | 境界 |
|---|---|---|
| `main` / `tray` | mutex、HWND、メニュー、アイコン。GUIが生成・破棄 | コアへStop/Reload/Exit。スナップショットだけを表示し、ウィンドウ手続内でコアをjoinしない |
| `core` / `engine` | コアが設定世代、受信・送信ソケット、実行表、準備済み・待機中の実行を単独更新 | `step(event, now)` が状態を進める。状態の借用中に外部I/Oをawaitしない |
| `config` | JSON表現→構造・参照検証→不変の設定と索引。ファイル操作と純粋な検証を分ける | ワーカーは候補と要求番号を返すだけで実行表に触れない |
| `osc` | データグラムと型付きMessageの相互変換 | OSCライブラリ型を設定・エンジンのAPIに露出させない |
| `logging` | ライターだけがログファイルとローテーションを所有 | コアは容量予約付きの非ブロッキング投入。障害と欠落の要約だけ戻す |

コアの専用OSスレッドで `new_current_thread`、I/Oと時間ドライバを有効にし `Runtime::block_on`。GUIと異なりUDPとタイマーを同時に待てる。標準ライブラリ＋WinSockイベントでも可能だが、通知の多重化・Windows固有の解除処理を自作する費用がある。マルチスレッドランタイムやChain別タスクは停止確認・joinが増え、現Actionには不要。ディスク・Shell起動はコア外。設定I/Oはランタイム終了が無期限に待つ `spawn_blocking` に依存しない。

起動順はmutex取得→GUI登録→コア・ログ開始→設定読込→受信開始。既存mutexならI/O前に終了。正常、設定エラー常駐、終了中の遷移はD6。GUIは `ChainHub / Version / Status / Reload Configuration / Open Configuration Folder / Open Log Folder / Stop All Chains / Exit` を持つ。フォルダは実際の保存先をExplorerで開き、Shell処理を多重起動しない。Open WebUIは1-Bで追加。状態に変更があれば最新スナップショットを差し替え、未処理通知がなければ `PostMessageW`。GUIの通知解除とスナップショット取得を同期し取りこぼしを防ぐ。OSC一件ごとには通知しない。Explorer再起動時も現在の状態で再登録する。

## D2. 型と設定契約

`RawConfig` は永続化用、`ValidatedConfig` は検証関数だけが生成できる実行用。検証で失敗すれば `Err { field_path, reason, related_ids }`（例 `chains[0].actions[1].duration_ms.index: 1以上の整数が必要`）。構文は行・列、参照エラーは参照元を示す。エラーを際限なく蓄積せず最初の具体的な原因でもよい。

| 概念 | Rust表現・不変条件 |
|---|---|
| ID・値 | `ChainId(Uuid)` と `TriggerId(Uuid)` は別型。`Value = Int32(i32) / Float32(FiniteF32) / String(String) / Bool(bool)`。有限性を生成時に検査し、生のfloatに全順序やビット一致を仮定しない |
| 参照 | `Fixed(Value) / InputArgument(NonZeroUsize)`。1始まり、解決時だけ1を引き `args.get()`。受信値の借用を返す。変換・演算・欠落引数の代替なし |
| 設定 | Trigger＝ID・名称・有効・ExactまたはAddressOnly・ChainId。Chain＝ID・名称・再起動モード・順序付きAction列。Action＝Osc（固定Address・参照列・任意送信先）/ Wait（参照）/ StopAllChains |
| 実行 | `ExecutionContext { run_id, chain_id, generation, args: Arc<[Value]> }` は不変。PC・待機状態は別。設定と入力は不変共有、他Chainや新しい受信で上書きしない |
| 障害 | 設定・受信準備の障害はアプリ状態、Action失敗は実行結果、ログ障害は診断状態。実行失敗は実行ID・Action位置・原因を保持。参照不存在なら参照番号と実引数数も記録 |

### 初回生成する完全なJSON

```json
{
  "schema_version": 1,
  "osc": {"receive": {"interface": "local_only", "port": 19000}, "default_destination": {"ip": "127.0.0.1", "port": 9000}},
  "log_mode": "normal",
  "triggers": [],
  "chains": []
}
```

### 編集例（同一Messageの2一致から同一Chainを1回起動）

```json
{
  "schema_version": 1,
  "osc": {"receive": {"interface": "local_only", "port": 19000}, "default_destination": {"ip": "127.0.0.1", "port": 9000}},
  "log_mode": "debug",
  "triggers": [
    {"id":"36e54fa3-91ec-4187-b0bf-810f8c355025","name":"演出","enabled":true,"match":{"mode":"exact","address":"/start","arguments":[{"type":"int32","value":500}]},"chain_id":"0ae9c954-8767-46b0-bce0-f59e9f0bd182"},
    {"id":"af6488ee-f73a-439a-9c76-895691bce815","name":"演出","enabled":true,"match":{"mode":"address_only","address":"/start"},"chain_id":"0ae9c954-8767-46b0-bce0-f59e9f0bd182"}
  ],
  "chains": [
    {"id":"0ae9c954-8767-46b0-bce0-f59e9f0bd182","name":"開始","retrigger":"restart","actions":[
      {"kind":"osc","address":"/enable","arguments":[{"source":"fixed","value":{"type":"bool","value":true}},{"source":"input_argument","index":1}]},
      {"kind":"wait","duration_ms":{"source":"input_argument","index":1}},
      {"kind":"stop_all_chains"},
      {"kind":"osc","address":"/done","arguments":[],"destination_override":{"ip":"127.0.0.1","port":9010}}
    ]}
  ]
}
```

**フィールド辞書。** 上記オブジェクトで以下に明記した任意項目以外はすべて必須。全階層・各variantで未知キー、重複キー、欠落、異型、`null`、未定義の列挙文字列を拒否。重複キーを消す汎用JSONマップへ先に変換しない。Schema Versionは整数1のみ。未対応版の移行はしない。

- `osc.receive.interface` は `local_only / all_interfaces`、portは整数1..65535。送信先はIPv4リテラル文字列 `ip` と同範囲の `port`。`log_mode` は `normal / debug`。`triggers, chains, actions, arguments` は配列で空可。
- `id, chain_id` はUUID文字列。生成時v4、編集で名称と独立、表示名重複・Unicode可。空・Unicode空白のみ不可（格納名はtrimしない）。同種UUID重複・参照切れは無効Triggerも拒否。参照中Chainの削除操作では参照元一覧を返し暗黙変更しない。ファイル全体の直接編集は最終スナップショットの整合性を判定する。
- `enabled` はbool、`retrigger` は `ignore / restart`。新規作成の既定値は有効、Ignore、Exact。**新規作成時の既定値を欠損ファイルの自動修復に使わない。** `match.mode=exact` は `address, arguments` 必須、`address_only` は `address` のみで `arguments` は未知キー。Addressは `/` 始まり、NUL不可、大小文字を保持し自動補正しない。
- `kind=osc` はAddress、Value Source列、任意の `destination_override`。省略のみ無効、有効なら送信先を全検証し不正時の代送なし。`wait` は `duration_ms` だけ、`stop_all_chains` は追加フィールドなし。
- `source=fixed` はタグ付き `value`、`input_argument` は1以上の整数 `index`。`type=int32/float32/string/bool` に対応するJSON整数（i32範囲）/数値（f32表現にした結果が有限）/文字列/boolを要求。タグが意味型を決め、文字列数値・Bool等から変換しない。OSC文字列に埋め込みNULは表現できず、固定文字列を検証時に拒否。固定WaitはInt32の1..3,600,000 ms。動的Waitは同条件を**Action到達時**に検証する。
- 同一の有効Triggerのみ、モード・Address・Exactの引数・Chain UUIDの組で重複拒否。値比較は照合と共用し `+0.0 == -0.0`。無効→有効の編集も設定全体を再検証。検証後にChain索引と有効TriggerのAddress別候補列を作る。無効化だけで既存実行を個別停止しない（全設定の正常反映時は別）。

数値境界は変換前に検査する。Int32は −2,147,483,648～2,147,483,647、Float32はf32への丸め後に有限であること（飽和補正なし）。参照番号は対象ターゲットの `1..=usize::MAX` に収まる整数だけを受け付ける。表現可能でも実引数数を超える番号は設定エラーではなく、参照した実行でのエラー。文字列化した数値を受け入れない。

## D3. OSCと起動要求

コア所有のIPv4受信ソケットは指定1ポート、送信用は独立した一時ポートを再利用。受信は64 KiB固定バッファ1個、返された長さだけ読む。OS側切り詰めエラーは全体破棄。引数数の製品上限は設けない。送信は長さを検査し通常IPv4 UDPペイロード65,507 bytesを超えるものを際限なく構築しない。送信先は当該世代のOverrideまたは既定先。受信元によるフィルタなし。

1. 4バイト境界、Addressと型タグ文字列のNUL終端・ゼロパディング、`/` と `,` を確認。Bundleは再帰展開せず拒否。`i/f` はbig endianの4バイト、`s` は文字列とパディング、`T/F` はペイロードなし。文字列は有効UTF-8として読み、壊れた値を置換しない。全引数・有限性・余剰バイトなしを確認してから**一つのMessage**として渡す。空・不正・未対応は理由をログへ、ポップアップ不要。
2. 現設定世代で有効な同じAddressの候補だけ比較。Exactは個数・順・型・値、Address Onlyは引数を比較しないが保存する。全一致を個別記録し、Message内だけChain ID集合で重複排除。登録順やモードに優先権を与えない。後続Messageは別の要求。極端な候補数では照合カーソルを分割し、一度に1入力まで保有、世代交換で旧カーソルを破棄する。
3. [`rosc 0.11.4` 公開デコーダ](https://docs.rs/rosc/0.11.4/src/rosc/decoder.rs.html) は残余を返し、型タグの先頭を飛ばし、パディングを長さで消費する。単なる成功判定では足りない。候補①ライブラリ＋厳密な構造検証＋型変換（エンコーダ再利用）、②4型に限定した境界検査付きカーソルと対称な生成器。②は依存と二重走査が減るが、長さ・整数境界・相互運用の保守責任を負う。A2で同じ既知バイト列・異常系で比較し、妥当性、検証コードの重複、MSVC依存・サイズを記録して選択する。両方式を出荷しない。

**分割照合と起動の境界。** 走査途中の一致は候補であり、起動要求の受理ではない。走査完了時にそのMessageの起動先集合を確定し、各Chain IDを一度だけコアが取り出す時点で個別に受理する。集合の消費も分割可能とし、消費完了まで次のMessageの照合は開始しない。途中のトレイStop／Stop Actionは受理時点の実行だけを止め、同一世代の未受理の候補・起動先は消さない。したがってStopより前に受信したMessageでもStop後に起動し得る。設定世代交換・Exitでは逆に、走査中と確定済み未受理の双方を破棄する。

## D4. 実行管理・競合の線形化

受理時点は**コアがイベントを取り出し、状態変更を決定する時点**。OS受信時刻・クリック時刻ではない。管理者だけが次のActionを開始する。実行IDは起動毎のUUID＋増加番号。`Ready(pc) → Waiting(deadline) / Sending(bytes,dest) → Ready(pc+1)`、末尾は正常終了、失敗はその実行のみ中断。空Chainも開始・終了を記録。待機時計は単調時計。送信成功はOSへのデータグラム全体の受理まで。`WouldBlock` のみ書込可を待ち、他エラーは失敗、ロールバック・自動再試行なし。

状態はChainごとに最大1スロット。ready順、期限順集合、送信待ち順にはスロット当たり各状態に応じて最大1登録。期限は `(deadline,run_id)` で明示削除、ready/送信待ちも除去可能にする。古い通知を照合するだけで古いキュー要素を無期限に残してはいけない。最早期限のタイマー1本、送信待ちがあるときだけ共有ソケットの書込可通知。停止完了＝表・順序集合・タイマー登録・未送信データから対象を除去し、今後Actionを開始し得る別タスクがないこと。終端結果はログ・集計へ送り履歴表に全件蓄積しない。

| 競合（受理順を入れ替えて試験） | 有効な状態、破棄対象、観測する不変条件 |
|---|---|
| 連続Restart／終了直前の入力 | 処理時に空なら通常起動、占有中ならIgnoreまたは旧実行の停止完了→新IDで先頭。古いIDの通知は無効。最大同時数1、最後の入力だけが新Contextに残る |
| Wait満了／停止、送信可／停止 | 停止先行なら後からの通知で送信しない。通知先行なら確定済みの1ステップのみ有効。可通知は成功を意味せず、送信直前にも実行IDを確認。受理済みUDPの遅着は後続Action開始と別に記録 |
| Stop Action同士 | 先に処理された発行元以外の現在の実行を解除。解除完了を確認して発行元をreadyへ。対象のStop Actionは走らず相互awaitなし。Chain間の勝者は固定しない |
| 全停止／分割中のTrigger | D3の個別受理より前にStopを処理すれば、未受理の起動先はその後に通常判定。受理済みなら停止時にまだ有効な実行が対象（Stop Action自身を除く）。処理済みの起動先を巻き戻して二重起動しない |
| Stop／Reload | 候補検証中でもStopは旧世代の現在の全実行に適用。候補失敗で停止した実行を復活させない。反映後のStopは新世代だけを対象とする |
| Stop／Exit | Exit受理時に終端状態へ。残る全実行を停止し、その後は起動・Restart・反映不可。Stop先行でもExitを阻まない |
| Reload／入力、Exit／設定結果 | D5の確定までは旧世代で処理、切替中の未受付入力は欠落可。旧世代で受理したイベントは新世代に流用しない。要求番号・世代不一致または終了中の候補は破棄 |

実行可能Chainをラウンドロビンで1 Actionずつ進める。Exit、次に停止要求を各バッチ境界で点検し、受信・期限・送信・ready・管理を循環させる。初期実験値は1種類につき最大32ステップまたは約1 msで制御を戻す（単一システムコールの上限保証ではない）。全停止は対象処理中に新Actionを割り込ませない。大きな表の解除中にもExitフラグを観察し発行元の再開を抑止。仕事がなければ通知または実在する最早期限を待ち、周期ポーリングしない。

**通知の粒度。** ソケットのreadiness自体には実行IDがない。通知は「現在の送信待ち集合を再点検する」合図に限る。再試行対象を取り出すときの `(generation, run_id, pc)` を現スロットと照合してから `try_send_to` する。新実行も送信待ちなら自分のデータを試行してよいが、旧実行のバッファを送ることはない。Waitも「OSタイマー通知を受けた」だけでは進めず、現登録の期限と単調時刻を比較する。

## D5. 設定とソケットの切り替え

`%LOCALAPPDATA%\ChainHub\config.json`。初回のみファイル不在を区別し、同じディレクトリに一意な一時ファイルを作成→全量書込・同期・閉鎖→上書き禁止で公開。途中で別ファイルが現れたら読んで検証。アクセス拒否・壊れたJSONは上書きしない。編集保存は検証後、同一ボリューム内で既存ファイルを置換し、先に旧ファイルを削除しない。失敗時は残存ファイルの状態を確認し、自分の一時ファイルのみ清掃。電源断時のディスク永続性までは保証しない。

1. Reloadは手動のみ。要求番号・基準世代を付け、読取・解析・検証・索引構築をコア外で実行。旧設定はこの間稼働。不正なら旧世代・生存実行を維持。
2. 候補有効なら新ソケットを準備。同じendpointなら再利用、別ポートなら旧保持のまま新bind。**同一ポートで重なるアドレス**は排他bind（bind前 `SO_EXCLUSIVEADDRUSE`、強制共有しない）。Local→Allでは旧loopbackを除外したwildcardへの部分的bindを成功と扱わず、All→Localでは旧wildcardがloopbackを占有する。重複を避け旧解放が必要な場合のみ、入力を閉じて旧解放→新bind。両方向をA2で実受信する。[Microsoftのbind条件表](https://learn.microsoft.com/en-us/windows/win32/winsock/using-so-reuseaddr-and-so-exclusiveaddruse)参照。
3. 新bind失敗なら旧を維持／同条件で再bind。成功なら世代を上げず旧実行を維持。旧bindにも失敗なら全停止、旧検証済み設定を保持してエラー常駐。ディスクを書き戻さない。後のReloadで復帰。中断中のUDPを再現しない。
4. **確定境界**：すべての失敗可能な準備を終え、要求番号・世代・終了状態を再確認。新規受付を閉じ、全旧実行を停止→旧入力カーソル解除→設定・索引・ソケットを一組として交換→世代加算→受付再開。ここにディスク書込や別スレッドへの応答待ちは入れない。ソケット再利用時、OS内の未読データはアプリが読み取った世代に属する。起動時失敗は適用世代なしのエラー常駐。
5. **WebUI境界**：適用中設定と世代、ディスク読取結果、状態取得、候補検証、保存、適用、Stopを分ける。古い世代からの編集を検知可能にする。保存成功後にbind失敗またはExitなら、ディスクは新・実行は旧／停止になり得る。結果は `saved` と `applied_generation/error` を分けて伝える。外部編集・ディスク置換とネットワークを跨ぐ完全なトランザクションは保証しない。UI操作の組み合わせとアクセス制御は1-B。

## D6. 状態、有限リソース、終了

`Starting → Running / ConfigError → Exiting`。ConfigErrorからReload成功でRunningへ。Runningに `preparing / switching` を重ね、別軸 `log_health = ok / dropping / write_failed` と欠落期間・件数・最新原因を持つ。表示例「稼働中｜ログ保存失敗」「受信停止｜ポート使用中」。後者のみOSC・実行を止める。トレイはエラー時にもReload・Exit可能。状態はメニュー・ツールチップに反映。

| 資源 | 上限・飽和時（内部値はA2/A5実測で調整） |
|---|---|
| UDP入力 | OSの有限バッファ＋処理中1データグラム。満杯でのOS損失とアプリ観測済み破棄を別計数 |
| 実行・待機・保留送信 | 登録Chain数以下、各実行で入力1組・未完了送信最大1データグラム。再Trigger待ち列なし。入力共有、直列化前に長さ検査 |
| 管理・設定 | Exit専用の起床フラグ、Stop専用通知（未処理の同種操作のみ集約）。Reload・検証・保存は同時1件、操作中はbusyを返し無限再投入しない。将来の読み取りは最新状態を共有 |
| GUI | スナップショット1件、未処理の状態更新通知1件。終了通知は別経路。HWND破棄後にワーカーから触れない |
| ログ | 下記の件数・バイト双方。回復通知も最新状態だけ保持。警告の集約キーは理由コード等の有限集合とし、任意Address・送信元ごとに辞書を増やさない |

Exitはトレイ・通常の `WM_CLOSE` とも同じ入口。コアがExitingを受理後、入力閉鎖・全停止・候補無効化・ソケット解放。ログと設定I/Oには終了通知し、完了を**総待機期限**まで待つ（初期案1秒、A4で正常flushと障害時を比較）。通常は完了確認後join、期限切れの同期ディスクI/Oは強制スレッド終了や無期限joinをしない。I/OスレッドはOSスレッドとして切り離し可能にし、所有する一時ファイル・バッファだけで完結、遅い結果に状態変更権なし。GUIに終了可を通知しアイコン削除→メッセージループ終了→プロセス終了。mutexは最後まで保持。破棄がブロックし得るファイルライターをGUI・コアに移さない。異常終了・期限切れで最終ログは失われ得る。

**I/O終了の境界。** 切り離し可能な設定ワーカーが持てるのは候補や自分の一時ファイルであり、コアの設定ポインタ・HWNDではない。既にOSに発行したファイル置換はExitで取り消せるとは限らない。置換後に終了しても読める完全なファイルを残し、遅延完了による実行中設定の適用は禁止する。Shellのフォルダ起動も同時1件・完了待ちなしとし、ログ以外のI/OでGUI終了期限を無効にしない。

## D7. ログ

A2で最初のログを接続する時点から、件数・bytesを予約できる場合だけ投入し、満杯時は待たずに欠落を数える。コア・GUIでの同期書込、満杯時のブロッキング送信、終了時の無期限joinを暫定実装にも使わない。D6の総待機期限と専用ライターはA2で導入し、A4でローテーション・優先枠・集約・診断表示・復旧を完成する。

`logs/chainhub.log` に1イベント1行のUTF-8。例 `time_ms=1796860800123 level=INFO component=engine exec=<起動UUID>:17 message="completed"`。時刻はUnix epoch UTCミリ秒。外部文字列は改行・制御文字をエスケープ。Normalは不正受信、全一致、開始・完了・Restart・停止理由・失敗。Debugはさらに受信元IP/port・Address・型付き値、不一致、Ignore、Action開始/完了、値解決・送信先・Wait開始終了。無効な詳細イベントは整形前に除外する。

キュー初期案は1,024件かつ1 MiB（重要枠128件・128 KiBを内数で予約）。小イベントの突発と大量の長文の両方を制限する値であり性能目標ではない。参照共有で隠れた保持量を除外せず、サイズ予約後に有界バッファへ直列化。巨大な詳細イベントは値を分割して関連付け、予算枯渇は欠落として数える。低優先の詳細を先に落とし、反復警告を集約。重要枠も尽きれば失われ得る。理由・期間・件数を復旧時に要約し、要約自身で再帰的にエラーログを生成しない。

書込主体は1つ。追記前に既存長と改行込みの次行サイズを確認し5 MiBを超える前に閉じる。過去4→削除、3→4、2→3、1→2、現行→1、次の現行を生成。存在しない世代は飛ばし、リネーム失敗時にまとめて削除したり満杯の現行へ追記しない。再起動時に既存長から再開。書込・flush・rename失敗は状態へ通知し、失敗中の入力で待ち列を増やさない。障害中だけ間隔を空けて再オープン（初期1秒から最大30秒）、回復成功後要約。平常時は入力を待機し、書込済みの残りは有限時間でflush。上限値と終了期限はV12/V15で再評価する。

## D8. 依存、リスク、未確定事項

現在の実績はRust 2024・Windows x64 MSVC、`windows-sys 0.61.2` と間接 `windows-link 0.2.1` のPhase 0のみ。以下のfeatureは候補。採用時は当該ターゲットでlock、重複依存・MSRV・ライセンス・更新履歴・公開advisory・Release差分を調べ、正確な解決版を記録する。最新パッチの安全性や下記組合せの動作は未確認。

| 工程・候補 | 用途、feature、依存・保守上の判断 |
|---|---|
| A1 `serde 1` / `serde_json 1` | deriveと標準JSON。deriveはproc-macro依存、手書きマッピングより検証漏れを減らす。MIT OR Apache-2.0。タグ付きvariant内部の未知項目も試験。[Serde](https://serde.rs/) |
| A1 `uuid 1` | `v4, serde`。OS乱数・Serde連携、Win32 GUID変換の自作不要。MIT OR Apache-2.0。[公開feature](https://docs.rs/uuid/latest/uuid/) |
| A2 `tokio 1.x` | `rt, net, time, sync, macros`、full/multi-thread不要。MIT。mio/socket2等のターゲット依存、マクロのビルドコストを確認。[runtime](https://docs.rs/tokio/1.54.1/tokio/runtime/) |
| A2 `rosc 0.11.4` 候補 | MIT/Apache-2.0。nom 7・byteorder 1、既定stdでtime追加。既定featureなしのAPI・MSVC適合を確認。公開ソースの許容範囲がD3の懸念。[manifest](https://docs.rs/crate/rosc/0.11.4/source/Cargo.toml) |
| A2/A4 `windows-sys 0.61` | MIT OR Apache-2.0。既存lockを維持しWinSock、必要なファイル置換・Shell APIだけ追加。socket生成直後からRAIIで所有しnonblocking化してTokioへ移譲。代替 `socket2 0.6`（同ライセンス、Win対応）は排他指定API・必要featureとTokio側の版が揃い、unsafeを減らせる場合に比較。二重close禁止 |
| A2最小→A4運用ログ | Rust標準I/O・時刻・同期、追加ライブラリなし。汎用ログ購読や日時整形用の依存は不要。自前ローテーションのWindows共有違反・復旧はV12で試験 |

保守状況の手掛かりとして2026-12-10にcrates.ioの各crateメタデータを照合した（`max_stable_version` / `updated_at`）。serde 1.0.230・serde_json 1.0.157は同年12月、uuid 1.29.3・socket2 0.6.5は11月、Tokio 1.54.1は10月更新。windows-sysは0.101.0が11月更新だが、その事実だけでPhase 0の動作実績がある0.61系を変更しない。rosc 0.11.4は2025年3月更新であり、公開間隔だけで保守終了とも修正予定ありとも判断しない。これらの日付は候補の選定情報で、脆弱性の有無を示すものではない。

**リスク台帳（未測定）。** A1開始前に技術的PoCを必須とはしない。

| 発生条件→影響 | 対応・判定時期 |
|---|---|
| 厳密なwire検査の重複→保守負担・不正入力受理 | D3の二方式を同じV05で判定、A2。採用後に型・挙動を緩めない |
| 同一ポート再bind→片方向のみ到達・復旧不能 | D5の例外境界、A2に小規模な実機両方向試験、A4に失敗注入。外部端末なしならHOLD |
| Restart・送信待ち・通知の残存→旧実行が進む | 単一所有・明示解除・世代照合。A3でV08/V09。負荷で再現しにくい順序は決定的に投入 |
| 巨大設定・入力集中→単一コア占有 | 検証を分離、分割走査・公平な予算。A5で処理量と管理遅延を同時計測。登録Chain数への製品上限は追加しない |
| ディスク停滞→ログ欠落・終了遅延 | D6/D7の分離と期限。A4/A5で障害・飽和試験。完全な永続化は保証しない |
| 外部編集とWebUI保存の競合 | 結果と世代を分離。利用者に提示する保存・適用操作は1-Bで決定。OSC公開範囲をHTTPに流用しない |

将来のAction/Value Sourceはenumの追加、入力は型付きMessageから起動要求への境界で分離できる。Loop、Call Chain、Loop Index、OBS、HID/MIDI/Gamepadの型・フック・キューは導入しない。同一ユーザーの複数セッション同時利用は非対応、mutexの範囲・保存先を変更しない。製品仕様の追加判断を要する阻害事項は現時点でない。実装不能な挙動が判明した場合は人間に報告する。

## 改版履歴

| Version | 日付 | 内容 |
|---|---|---|
| 0.1.0 | 2026-12-10 | 基本仕様v0.2.0に基づく初案。 |
