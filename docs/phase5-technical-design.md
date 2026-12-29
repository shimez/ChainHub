# ChainHub Phase 5 技術設計・調査結果

## 1.5.1 技術設計・追補

v0.2.21 Approved（2026年12月30日）。v0.2.20 Approvedの操作入口を拡張する。以下の行番号は調査時のmain `378f2d1`。

### UI-01

|箇所|現行経路と変更案|
|---|---|
|`src/main.rs:35,137,209–213,392–398`|単一アイコンID 1、NIF_MESSAGE・TRAY_EVENT（WM_APP+1）。NIM_SETVERSION指定なし。右解放はlParamをWM_RBUTTONUPと比較してshow_menuへ。隣に同じコールバックのWM_LBUTTONDBLCLK分岐を設け、処理後0を返す。|
|`src/main.rs:239–301,347–379`|OPEN_WEBの処理本体を小さな共通関数へ抽出。右メニューと左ダブルクリックから各1回呼ぶ。APP未初期化・exit中のガード、web_errorのクリア、Server::open引数、失敗時WEB_ERROR通知を保持。外側でAPP借用を保持したまま再借用しない。|
|`src/menu.rs:192付近`、`src/webui.rs:45–89,138–170`|変更不要。既存メニューの選択処理、初回サーバー起動、既存サーバーへの容量1のtry_send（満杯時は集約・閉鎖時は再生成）、認証とブラウザー起動を共用。終了時shutdownも従来どおり。|

Shellが通知するイベントを使う。隠しウィンドウへの通常のマウスイベントを直接処理せず、ウィンドウクラスや通知バージョンを変えない。押下・解放・クリック間隔の独自判定、タイマー、既存メニューの疑似操作は不要。現状に左操作の割当なし。右操作やExplorer再登録、DPI変更、Trial通知は変更しない。実Shell操作は工程Cの人間評価で確認した。

### UI-02

|箇所|変更案と注意点|
|---|---|
|`src/webui/app.js:32–55,107,167–170,339–355`|chainEditorの末尾で既存の件数に続き専用actionのbuttonを描画。plus、mini、sidebar.addTriggerを再利用。refボタン群のみ次行へ。refsはdraft.triggersの直接target一致（無効を含む）。callers・refの処理は維持。|
|`src/webui/style.css:12–14,36–48,182–185`|既存pillsの折り返し・標準ボタン・フォーカスを利用。参照一覧だけに局所クラスを与え、上余白10px、長いラベルの最大幅・折り返しを指定。共通pills、Monitorや他画面のCSSに波及させない。|
|`src/webui/app.js:1251–1259,1286,1330–1346,2143–2156`|既存newはChainsタブでChainを生成するため流用不可。新規入口から対象を確認しinputs.addTriggerへ。手動追加の作成先コレクションとnavigate先を明示引数化し、ダイアログの手動コールバックは必ずtriggersを指定。従来のChain新規はchainsを指定。既定名フォーカスを維持。Learnは既存insertと重複通知を利用し二重追加しない。|
|`src/webui/inputs.js:33–64,146–180,206–221,258–280,371–424`|既存dialogとnewTrigger・learnedを共用。Chain経由のみ、開いたときのID・draft参照・baseをダイアログ単位で保持。手動確定前、検出開始時、非同期選択の最終挿入直前に選択ID・存在・draft・baseを確認。不一致なら既存の取消・stale通知へ。手動はleave前に対象を確定する。終了時に情報を破棄し次回へ持ち越さない。通常のTriggers追加には新たな前提を課さない。|
|`src/webui/app.js:113–150,407–417,993–1005,1093–1135,1890以降`|既存入力はdraftへ反映。busy／unsupportedはinert、保存結果未解決時は保存を禁止、検出開始は既存blockedに従う。手動下書きは既存どおり。ダイアログを開く前のnavigateは避ける（inputs.leave・再描画・展開解除・先頭スクロールを伴う）。挿入成功時だけ既存navigateで遷移、dirtyは既存比較。保存・再取得・適用・破棄を呼ばない。|
|`src/webui/{ja,en}.json`、`config.js:88–91`|変更不要。既存対訳、既定の有効OSC条件、UUID、同名時の識別と実行先selectを利用。Learnで得る初期条件のみ既存の種別規則に従う。|

非表示時やキャンセル後は既存owner照合で遅延応答を無視。既存chooseのsession・subscription・generation・OSC ready・MIDI機器・期限チェックを弱めない。新規入口を含めて開く時点でのセッション開始は行わない。

### 性能・資源の影響

通常のOSC・MIDI・Keyboard受付、Trigger照合、実行エンジン、転送、設定形式、APIに変更を要しない。WebUI初回起動前は既存トレイ通知への分岐だけ。使用時の既存サーバーWorkerと既存の監視・検出用タイマー等は再利用し、新しい常駐Worker、タイマー、ポーリング、外部依存は追加しない。画面側の増分は編集中のボタン・配置とダイアログ中の対象情報。埋込資産サイズの微増はあり得る。Learn利用中の既存抑止は通常受付と区別する。

以上は設計上の見通し。Bで実差分を照合しCで限定回帰を確認する条件で定量測定を省略する。通常経路の変更や想定外の資源増加が必要なら該当作業を止め、原因・影響・最小の追加検証案を示して人間判断を求める。

### 1.5.1 工程D時点の確認

実装は `tray_event` と `open_webui`、Chain編集画面の `addTrigger`、`addManually` の作成先明示、`validTriggerSource` のID・draft・base照合と局所CSS。工程B・Cで確認した差分に通常入力・実行・転送・依存の変更はなく、定量測定省略を維持。1.5.0の性能資料は同版の記録として保持する。 [工程C正式受け入れ](1.5.1-c-acceptance.md)

### 1.5.1 工程E完了（2026年12月30日）

[工程D正式受け入れ](1.5.1-d-acceptance.md)と固定物の最終照合を経て、[Full／Trialの技術的正式採用と工程A～Eの完了](1.5.1-e-adoption.md)を記録した。公開日は同日。外部配布は人間が別途実施する。

## 以下は1.5.0以前の承認記録・継承本文（当時の範囲）

v0.2.20｜製品1.5.0｜2026年12月29日｜Approved

DR1 Draftを基にDR2～Eの確定事項を反映。対象は入出力統合Monitorと関連改善。Action Chainテスト実行は延期（B2・C3対象外）。1.5.0本文を優先し、末尾の過去記録は各承認時の範囲に限定する。

## 1.5.0 Monitor 技術設計

1.4.0のIM-D01～08を土台とする。C1・C2の統合状態を対象にする。検証用環境変数、試験用UI起動、暫定の内部型を製品の契約にしない。

### MN-D01 構成と制御の分離（MN-S01）

```text
Windows tray / WebUI → local_only → authenticate → inputs::Port → Core Control
                                    Start/Update/Read │ 所有・期限・設定世代
                                                     ▼
                                            History::open/change/clear
 OSC recv → decode ────────── IN ──────────┐          │
 MIDI callback → slot → 所有確認 ─ IN ─────┼→ try_push → 単一Store → page → 差分 → DOM
 Key hook → 自製除外・参加確認 ─── IN ────┤                       └→ copy投影
                                         │
 OSC Dispatch / MIDI Router / Key Ticket │
    ↓ 既存の受付・世代・Trial判定          │
 Engine Run → Frame → Wait/Loop/Call     │
    ├ OSC send/retry ─────────── OUT ─────┤
    ├ MIDI Action ─────┐                  │
 MIDI照合→転送判定 ───→ 共有FIFO→SendBuffer ── OUT（Causeごとに1件）
    ├ Key Owner→Worker→Receipt/解除 ─ OUT ┤
    ├ OBS submit→応答照合/取消 ─── OUT ───┤
    └ HTTP Pool→完了/取消 ──────── OUT ───┘
```

矢印はデータの流れ。三入力の通常経路は観測の成否を待たない。Controlの外部起動epochはLearnだけが変更。Monitorは購読世代だけを操作。新スレッド・配信サーバー・実行指示・記録再生を追加しない。

### MN-D02 API境界（MN-S02）

既存 `POST /api/inputs/session` を拡張。loopback・Host・Origin・Bearer・no-store・要求サイズ・同時読取上限を継承。Startはmode、generation、base、request_id、keysとMonitorのみ `direction: in|out|both`。旧要求の省略は安全側のin。Learnの出力指定は400。使用中/基準競合409、期限・所有・購読不一致410、頻度超過429。認証不正401/403。成功時だけ所有token、session、subscription、limit_ms、ttl_ms、keys_ms、確定収集方向を返す。scope確定前の収集なし。表示フィルターはブラウザー内。契約識別は `monitor_v2`。コピーはサーバーが所有・期限・Keyboard明示参加（該当行）を再照合した結果と画面の期限内表示seqの積集合に限る。

### MN-D03 イベント表現と順序（MN-S03）

`Row`＝受付seq、単調記録時刻、表示用壁時計、残り時間、方向、種別、型付き安全要約、任意の相関情報。INは既存入口時刻、OUTは結果確定時刻を表示。詳細では操作受付・実送信開始・確定を区別し、取れない時刻は空欄。単調seq降順を正とし時計補正で並べ替えない。非同期は終端1行とし、待機中行を増やさない。開始だけで終端未確定の操作は履歴に現れない制約を示す。開始＋終端2行案は履歴消費、更新方式は差分契約が複雑になる。

### MN-D04 収集点（MN-S04）

|経路|取得と照合|要約|
|---|---|---|
|OSC|core.rs listenで受信直後刻印、decode後に確定。engine.rs sendはWouldBlockを持越し最後だけ記録|受信peer、解決済み宛先、Address・引数の制限付きコピー|
|MIDI|winrt.rs callback→managed/owner.rs所有確認後。router.rs Eventとqueue.rs Jobに観測票を渡し、Cause::ActionとForwardを区別。prepare破棄・送信返却・失効時の確定箇所を一つに限定|登録ID、接続世代、短文、入出力別名。送信後の継続不可はAPI失敗と区別|
|Keyboard|keyboard/worker.rs観測とoutput/driver.rs・Receipt。Ownerのgeneration/serial、保持stampを照合し解除契機を明示|入力は既存許可キー、出力はTap/Down/Up/保持解除/緊急解除等の定型値のみ。アプリ制御の解除はsystem由来|
|OBS|engine.rs submit/finish_obs/cancel_obsでregistration・接続世代・キー・要求段階を照合|読取失敗をSet成功にしない。操作ラベル、応答コードのみ|
|HTTP|engine/request.rsでPool受付前の拒否、poll_http/cancel_httpの一回限りの終端。waitと許可世代を照合|method定数、内部Profile番号、status、経過、開始済み区分のみ|

### MN-D05 結果判定（MN-S05）

結果コードと送信段階 `unsent / started / api_returned / responded / unknown` を直交させる。Busy、Permission、保護拒否、送信前取消ならunsent。応答後の取消で確定結果を上書きしない。部分キー送信の回復は別結果。OBSのRejected、ReadFailed、Unknown、UnsentとHTTPのFailureを数値・定型列挙値だけへ写す。エラー時のChain継続判断は既存処理に委ねる。相関が壊れた応答は当該操作の成功行に使わない。結果の二重挿入を防ぐため各操作の終端を所有する既存チケットを利用。

### MN-D06 相関（MN-S06）

購読内で入力番号を入口採番し、Dispatch、RouterのEvent、Key Ticketから受理したRunへ任意の小さな参照を渡す。入力の収集が無効でもOUTのみのRunは観測できる。1入力→複数rootは入力番号を共有する。実行識別はプロセスsession＋設定世代＋serial。root IDとFrameの現在ID、呼出位置・ループ反復を制限長で保持し、適用世代の名前で表示。Action開始時に操作番号を採番し、非同期チケットとともに保持。転送は入力番号＋FIFO要求番号・接続世代で識別。入力・操作・実行の番号空間を分ける。保持解除でOwnerを特定できなければシステム操作と明示する。由来は通常実行／転送／システム。未使用の起動機構は作らない。

### MN-D07 利用権と遅延完了（MN-S07）

Coreが排他所有。設定適用・Reload・登録・Captureの既存競合を維持。owner tokenと単調要求番号、再使用不可base、session、subscription、設定世代を別々に検証する。操作開始時点の購読票が存在し、確定時にも同じ有効な購読・設定であることを投入条件とする。Pause→世代更新・収集閉鎖、Resume→新世代、Clear→新世代・履歴/統計破棄、終了→無効化・Store解放。失効の処理はブラウザーに委ねない。旧Runの新規操作は受付時の新世代で採取可能、過去購読へのリンクは付けない。設定境界では旧Runの完了は不採用。

ReadはControl承認→有界複製→ロック外投影→世代・期限再照合。UIでも画面epoch、購読、seq、期限を確認し、遅い応答を捨てる。別タブは公開状態のactive/mode/baseだけを参照、奪取不可。離脱・不可視・通信異常で即座に画面と保留コピーを消去し、終了通知失敗はサーバー期限で回収。過去に受信済みのHTTPバイトや明示コピー済みのOS領域の回収は保証しない。

### MN-D08 機密（MN-S08）

入力・出力に共通のKeyboard機密属性を持たせ、同意なし・失効後は作らない。保持終了時に入出力とも除去し、非同期完了、Read、コピー、詳細・展開中DOMも再検査。入力キーは既存許可範囲、出力キー名は保存しない。キー由来の別プロトコル出力にはキー情報を引き写さない。HTTPのRequest、任意ヘッダー、資格、URL、Body、DPAPI、応答本文、OBS生応答や自由記述エラーをRowやログへ渡さない。テキストはtextContent、制御文字・改行を可視化し、コピーは式として解釈されない形式とする。OSC内容等の利用者定義値の秘密性は自動識別不能。B1-J05・B1-R03：OSCの実通信値は由来や秘密性の推定で伏字にしない。内部の保護情報は観測型に渡さない。

### MN-D09 履歴・更新（MN-S09）

`inputs/history.rs` の単一Storeを利用。active=0で早期return、購読時のみ固定長レコードを作りtry_lock。競合時は待たずlostを増やす。対象外excluded、上書きoverwritten、競合lost、画面非表示hiddenを別々に算出。cursorはClear後も巻き戻さない。最初の全件取得後は100ms以上空け1本ずつ取得し、差分の通番増分から返却行数を引いた値は取得不能区間として表示。期限経過もあり得るので通信欠落と断定しない。100件・102400 bytesは合算したペイロード、管理費・応答一時領域・DOM分は別に測る。先頭から期限・件数・サイズを処理し、期限順が逆転し得る行は全件検査する。表示はseqをキーに一括差分更新し、非表示分のDOMは生成しない。無変更時は本文再構築なし。 更新後150ms・無変更時200msを基本に直列取得する。旧世代の統計加算は境界ロックと世代再確認で防ぐ。

### MN-D10 回帰境界（MN-S10）

LearnのStoreは同時に存在せず、出力を候補比較・選択・再検出に渡さない。外部受付epoch、OSC復帰、MIDI Forward、Keyboard安全処理は継承。APIだけを拡張し設定、交換、Edition判定、概念図を維持する。製品版番号はFで1.5.0に更新する。検証で必要な観測は隔離専用とし、テスト用経路は製品へ残さない。

### 実装確定事項（UI-01～06）

基準6d97f96f。src/inputs.rsのCore受付でLease.hardを一度だけ決定。Monitorは600秒、Learnは60秒。Heartbeat通知2秒、画面送出目標約1.6秒、until=min(now+6秒,hard)。inputs/history.rsでは明示参加時のみSome(hard)。行寿命60秒と所有期限を分離。終了ACKとUnhook・Worker退出・非同期回収を区別し、共有時はMonitor購読だけ解除する。

webui/inputs.jsは押下時の表示seqと再読した有効行の積集合を使い、世代・購読・期限を再確認する。monitor.jsで日英CPU注意と機密警告を提示し、読み取り専用欄で7セルJSON行を選択する。style.cssは共通scrollbar-gutter:stable、monitor.cssは履歴内のスクロールを管理。LearnのkeyEnd・Retry、通常実行と転送の経路は維持する。

実装照合位置：src/inputs.rs:111–112,577–614、src/inputs/history.rs:175,666–696、src/webui/inputs.js:311–338、src/webui/monitor.js:117–126,179–205,230–245。

## 判断と継承範囲

[工程D](monitor-d-acceptance.md)はDR3-Rを含む実施範囲で正式PASS、総合性能・資源HOLD解除。[工程E](monitor-e-acceptance.md)は全項目正式PASS。DR3-R01は初回＋13.3788%を保持し追加＋0.4917%で正式PASS（併合参考＋6.4684%）。R02の表示中5件とD4-03-R01は原超過・限定受容。R03はMIDI準備時の疎通を継続観察、R04は対応完了・証跡管理継続。B-L01の原HOLD、Keyboard資源残差、D6-R01～04、旧実機・局所遅延・模擬条件等の未確認・限定受容を維持。測定変動の原因、長期安定性とリーク不存在は未確定。

[工程F](monitor-f-acceptance.md)は全12項目正式受け入れ。[工程G](monitor-g-adoption.md)で固定物の最終照合が成立し、2026年12月29日付で1.5.0 Full／Trialを技術的正式採用、管理4文書をApprovedとした。工程A～Gの技術開発は完了。実配布は未確認。

## 以下は1.4.0以前の承認記録・継承本文（当時の範囲）

v0.2.16｜製品1.4.0｜2026年12月27日｜Approved

1.3.0 Approvedを継承。BのD案、C3R、H04、H05、H05-R01・R02と追加リンク撤去を反映。[工程C](input-monitor-c-acceptance.md)・[工程D](input-monitor-d-acceptance.md)は正式受け入れ済み。[工程Eの正式受け入れと最終要求追跡](input-monitor-e-acceptance.md)に基づき、IM-S01～08・IM-D01～08・IM-V01～08の照合結果と工程Dの個別判定を維持する。残存必須製品修正・追加必須試験は各0件。資源の連続増加は原HOLDを保守へ移管。長期安定性、OSC復帰の初回未応答、Trialの測定時間・実機範囲等は同記録の限定受容・未確認範囲を継承する。

[工程F正式受け入れ](input-monitor-f-acceptance.md)と人間のA案承認に基づき、[工程G](input-monitor-g-acceptance.md)で1.4.0 Full／Trialを技術的正式採用し、技術開発を完了した。F-R01はMIDI接続確認後の代表動作成立。受付開始時間は保証しない。F-R02は日英概念図を1.3.0原本に復元。工程Fまでの個別判定・残存制約を維持する。外部公開・配布は別途承認を要する。

## 1.4.0Input Monitor／Learn Trigger 設計追補

以下は受け入れ対象の設計。従来の実行・安全処理は変更点を明記した場合を除き維持する。工程B PoCの限定条件は審査報告に分離する。

### IM-D01 Coreと受付境界（IM-S01）

Core単一所有。観測用session世代と外部起動epochを分離。外部起動epochは偶数で受付、奇数でLearn中。切替命令はCoreの処理境界で直列化し、停止・終了を優先。開始時に設定世代を照合し、準備が成立したらepochを1進めて開始確定。失敗時はその場で巻き戻さず終了手順で新しい世代へ進める。終了時は観測を閉じ、残存イベントの処理方針を確定してからepochを進め復帰。実行中のRun、処理中のAction、出力所有、Wait期限、MIDI接続世代を変更しない。Monitor開始・終了で外部起動epochを進めない。

```text
OSC: recv_from → 読取世代 → decode → 観測 → Dispatch → 受付検査 ┐
MIDI: callback世代 → Slot → 接続検証 → 観測 → 照合 → Router票 ─┤
                                        └ matched → 既存転送 → 共有出力FIFO
Key: hook世代 → 自製除外 → 競合監視・観測 → 押下追跡 → Ticket ─┤
                                              Core直列化 → request_from → Trial → Ignore/Restart
実行中Run → Wait/Loop/Call、OSC/OBS/HTTP/MIDI/Keyboardは独立継続
```

Core内で「取得epoch＝現在epoch、偶数、既存設定世代・発信元・入力固有の票が有効」を最終検査。`Engine::request_from`で再度閉門を確認。Ignoreログ・Restart取消・実行番号発行より前に拒否。全停止、既存Capture、MIDI.pause、出力一括破棄を流用しない。Coreを待たせるロック下でAPI応答・Worker退出を待たない。

OSCの取得時に受付世代を刻印する。Learn終了では処理中のDispatchを破棄し、MIDI・Keyboardの通常判定を再開。OSCはCoreの1ターン最大8回の非ブロッキング受信で破棄を続け、実ソケットのWouldBlockでready。異常時はerrorとして100 ms後に再試行する。経過時間で強制復帰せず、連続飽和時はOSCだけ再同期が続き得る。送信元の時刻で完全分離する保証はない。IM-V08の100 msは復帰確定ACK後の即時応答基準。

### IM-D02 転送の独立（IM-S02）

`midi/winrt.rs Sink.capture`入口でepochを採取、予約順Slotに既存config世代と併記。`managed/owner.rs`でLearnによるSlot破棄をしない。`v6/runtime.rs receive`で接続確認後、常に`Router.begin/advance`で一致を求め、stats・循環判定・Full/Filtered・route・Forwardを現行順序で処理。その後`Router.dispatch`で起動対象外のscratch bitsとcountだけを消去。旧票はcurrent/待機リングから取り出す度にepochを再検査。入力serialのlive検査、USB Groupの不確定時保護を維持。入力の観測は登録ID・接続世代で識別し、Learn切替とは別の観測世代が不一致の古い通知を新候補にしない。ActionとForwardにLearn用の送信抑止を置かない。追加の高速経路・発音台帳なし。

### IM-D03 観測（IM-S03）

既存入口で購読フラグを一度検査。購読時のみ受信時刻、単調通番、種別、設定・接続・購読世代、固定上限の型付き内容を取得。OSCは有効なUTF-8境界で省略を表示し、完全な条件が作れない候補は使用不可。MIDIはShortから既存正規化を再利用。入力スレッドは待たずに有界領域へ投入し、満杯・競合時は観測だけを落として欠落を通知。表示リングと候補は排他的。利用時に単一の有界VecDequeを用い、履歴ペイロードの上限は1件1,024 bytes・合計102,400 bytes、通番等の管理費は別途計測する。最新100件、60秒超は不可。休止時も失効期限を守る。全消去・再開・対象変更の境界では購読世代を更新、遅着応答と途中の予約を捨てる。

差分fetchを最大10 Hz、同時1本。最新cursor・最古通番・欠落数・サーバー時刻・失効期限を返し、取りこぼしと上書きを区別。画面側も同じ件数・保持期限。コールバック内でJSON化・HTTP待ち・描画をしない。長時間接続・追加のSocket常駐は不要。

### IM-D04 候補と編集（IM-S04）

C3-H05：creationButtonsで単一入口を描画し、inputTools.addTriggerで同一ダイアログを開く。開いた段階ではセッションなし。手動は閉じてaddManuallyを呼び、Learn専用の競合制限を適用しない。検出のみstartで既存のPreparingへ進み、応答待ちから手動を隠す。確定は既存の所有・復帰照合を維持。

C3-H05-R01・R02：im-title直後に既存の注意を配置する。手動とLearnはnewTriggerで現在のdraft.chainsにselected.chainsがあることを検査し、既存triggerでID・既定名・有効状態・実行先を初期化する。Learnは復帰・世代確認後に現行の選択を取得し、種別固有の条件を設定。MIDI・KeyboardにはOSC用項目を渡さない。実行先不成立なら挿入しない。明示保存時の参照・重複検証と適用経路を維持。

候補は最大16種類。OSCはAddress＋順序付き型・値列（Int32、有限Float32、String、Bool、引数なし可）、MIDIは登録ID＋接続世代＋Voice＋Ch＋該当番号、Keyboardは正規化キーで集約。OSCは完全な復号を必須とし、正規の同一バイト列は即一致。Float32の符号付きゼロなどは同じAddress・型列でMatch::Exactの判定を使う。Bool値の区別を維持。選択IDは固定。上限時は既存の選択を保持し再受信・絞り込みを案内。`config/mod.rs` の有効条件重複、既存WebUIの入力検証・値範囲・許可表を再利用。編集前の削除や未保存機器変更、設定世代差、切断・再接続を再確認。確定要求は候補IDと版を照合し応答成功時だけドラフト生成。確定時にIDでサーバー保持行を再取得し、全引数を既存readValueで変換する。通常保存時に選択済みOSC条件だけを既存exact形式で保存。観測履歴・利用権を永続化しない。Monitorはpruneでキー期限に内部種別と選択欄を同期し、行数不変でも再描画。Learnはdraft.chainsを表示・開始・反映前に検査し、開始ACK後は対象要約と注意を表示する。

### IM-D05 一時フック（IM-S05）

既存D09/D12の通常監視、出力専用Worker、直接登録を維持。需要は `通常入力 || 一時購読` でフック、これに出力需要を加えてWorkerを最大1本所有。明示利用開始時は既存Workerへ購読変更を通知、なければ既存Workerを起動しフック成功ACKを待つ。出力専用時も別Workerを作らず、出力の休止・再取得を伴わない購読専用メッセージでフックだけを切り替える。準備失敗はKeyboard非取得を明示。解放不明は所有を留保し二重生成しない。通常0件で一時解除後に出力需要が残ればフックだけ解除。全需要0なら解除・退出双方を確認。出力専用分岐の共有・保持はC2で代表確認済み。

`worker.rs`のInjectedかつ自己tagを最初に除外。外部競合watch・通常State.stepは観測と独立。修飾の左右を追跡し、scan対応・held・waitingを維持。開始時の既押下は候補外。終了時には押下中の主キーと修飾を解放待ちへ。Learn前後でフック連続性があれば状態を引き継ぐ。通知断・セッション変更・不明時は既存安全処理に従い、フック外で既存許可対象だけ再同期し、自己所有を物理入力に混ぜない。出力所有と区別できない場合は新規Keyboard受付だけを保留し解放・再同期を案内。保持を強制解除しない。低レベルフックからは必ず通常配送を継続。

### IM-D06 認証・利用権・競合（IM-S06）

IPv4 localhost、Host・Origin・Bearer・no-storeを継承。`GET /api/inputs/status` はbase・active・mode・starts_paused・oscだけを返す。`POST /api/inputs/session` は最大4096 bytes。startは設定世代、状態版、要求ID、対象・同意等を照合。状態版と直近IDで再送を拒否。セッション資格はタブ内メモリのみ。read・update・chooseは所有と要求番号を照合。updateのconfirmは終了のみ。chooseは購読・候補ID・設定世代等を検証。終了後はreadyで状態版・設定世代と該当MIDI接続を照合し、最新状態の再確認後にだけ編集案を挿入する。認証不正401、Host／Origin不正403、競合409、失効410、無効対象422、一時不可503。応答喪失時に所有を推測せず、古い資格では新しい利用を解除できない。

`Idle → Preparing → Monitor(Active/Paused) または Learn(Waiting/Review) → Closing → Idle`。設定変更中は開始拒否。命令を有界にし、処理前に要求破棄・期限を確認。絶対期限はLearn 60秒、Keyboard参加60秒（MonitorはKeyboardだけ解除）、Monitor単独10分で再同意。通常2秒以内に更新、6秒途絶でCoreが自動終了。サーバー単調時計による期限は入力継続中も毎バッチ検査。pagehide・不可視・タブ離脱は即座に表示を消し終了要求。終了要求欠落は期限処理で回収。強制終了時にブラウザー通知を前提としない。

|競合|直列化・結果|
|---|---|
|保存・適用・再適用・Capture|開始と同じ排他権をファイル更新前に確保。先着優先、後着409。候補検証と状態読取は可能。自動再試行なし|
|設定再取得・再読込、機器再選択|所有画面は終了ACK後に再取得。別タブの単純GETは許可。変更を伴う操作は排他。トレイ再読込は終了を先行し、通常の世代切替を実施。既存再読込がRunを停止する場合もLearn起因の停止と区別|
|Trial満了|時刻・既存キー安全処理は独立。期限を延長せず、復帰後も通常のTrial判定。MIDI転送継続|
|緊急停止・Release All Keys|既存即時処理が優先。Learnは継続し勝手に再開させない。停止前の票を復活させない。Stop Other Chainsは発行元継続の既存契約|
|正常終了・ロック・休止|終了では受付を閉じたまま権限・履歴を破棄、共通終了期限を延長しない。セッション喪失時は観測を失効させ通常の安全バリアを優先|

### IM-D07 秘匿（IM-S07）

ログには状態コード・件数だけ。入力一覧・候補・資格・例外本文を診断やアクセスログに展開しない。既存通常デバッグ出力と新観測を分離。モニターのためにDebugを有効化しない。Keyboardは許可キーの識別子だけ、文字変換API・ウィンドウ名取得なし。表示はtextContent相当、制御文字・改行を可視エスケープ。コピーはKeyboard除外後の可視行をJSON文字列としてエスケープ、表計算式注入を避ける。明示コピー後のOS履歴はアプリから消せない。ブラウザー・サーバーとも失効した応答は描画せず参照を解放する。OSスワップやGC後の物理消去は保証外。

### IM-D08 資源・互換性（IM-S08）

未使用時は購読フラグ・epoch等の固定領域のみ。既存Core待機に必要時の期限を追加。起動時からWebUIを開かず、使用後は既存HTTPサーバーの再利用だけ許容。履歴・候補をRawConfig、交換ファイル、移行、バックアップの対象に含めない。依存追加・配布形式変更なし。性能比較はIM-V08に従う。

### 工程Dの判定範囲（2026年12月27日）

Advisor最終評価PASS、人間がA案を正式採用。残存必須製品修正・追加必須試験各0件。B-L01と5区間連続増加の原HOLDを維持して資源残差を限定受容・保守移管。長期安定性は未証明。Trial BLE実機再接続、S0単独、入力デスクトップ切替の網羅は未確認。Trial正味3598.10秒は実満了通過に基づく限定受容。個別の原判定は[正式記録](input-monitor-d-acceptance.md)参照。以下の旧版の同名番号とは区別する。

## 継承元 1.3.0（以下は既存記録。相対リンクは原本のdocs基準）

v0.2.11｜製品1.3.0 HTTP Request・OBS失敗時制御・USB MIDI複数ポート｜2026年12月25日｜Approved

[MP-F受け入れ・MP-G着手承認](midi-multiport-mp-f-acceptance.md)に基づく改訂。[HTTP工程D](http-request-d-acceptance.md)とMP-A～Fの実施範囲は受け入れ済み。[MP-E](midi-multiport-mp-e-acceptance.md)でD-R02を解除した。D-R01の限定受容、その他のHOLD・制約を継承する。[MP-G正式受け入れ](midi-multiport-mp-g-acceptance.md)で本版を承認し、1.3.0 Full／Trialを技術的に正式採用した。公開は別判断。

本節は1.3.0の変更点を示す。変更のない要件には従来の承認内容を適用し、末尾に旧版と承認履歴を保存する。

## 1.3.0 技術設計差分

### B-D01 通信所有者（B-H01／HTTP-R01）

1. `Engine` は検証済み設定世代の現在のActionを渡す。`Pool` は同じ不変設定内のBoxに属する要求、起点、HTTP有効・許可、明示ポートを検査する。設定検証時に到達経路を含む改訂を照合済み。受付時刻から100～10000 ms（既定3000）の単調時計期限を設定する。管理待受と全世代・全Poolの要求枠を一つの台帳で排他予約。4枠使用中はBusy、待ち行列なし。管理側はbind後listen前に予約し競合時最大16候補を試す。

2. 枠ごとに所有スレッドと非同期WinHTTPセッションを作る。未使用時の常駐所有者・周期監視なし。入力のコピーとスレッド生成は受付側、動的解決・DPAPI・全WinHTTP呼出・回収待ちは所有者側。再検査済みプロファイルと要求は専有コピー。管理ポートは解放まで競合不能。世代・許可は設定適用単位で不変であり、旧票を失効させてから新設定へ移る。

3. 送信直前に同じ登録のロック内で期限・失効・重複開始を確認しStartedへ遷移。取消先行なら送信しない。Started以降は相手側の操作を取り消せず、送信API呼出前の競合も結果不明となり得る。ロックを保持してOS通信を行わない。コールバックには非再利用の数値IDのみ渡す。要求ごとに同時1 I/O、通知は8件の有界チャネルに必要なスカラーだけをコピー。満杯は異常として扱う。取消はチャネルと独立に終端を確定し、待機解除も通知する。

4. Send→Receive→Headers→Read→EOF。進捗で期限を延ばさない。所有者とコアの最短期限待受の双方で判定し、最初の論理終端だけを保持。期限後の成功は採用しない。スケジューラによる判定遅れはあり得る。相手側の処理成立は判定しない。

5. コアは登録ID、session、設定世代、root、run通番、wait通番、現在のプロファイルID・許可改訂を照合する。Restart、他Chain停止、トレイ全停止、適用、終了時は未消費の結果も破棄する。旧票は新runを変更しない。Trial満了時は既存の新規起点制限をRestart前に適用する。

6. 要求close後の最終HANDLE_CLOSINGまで送受バッファと枠を保持し、親ハンドルのclose成功後に枠を返す。最終通知欠落・close失敗は安全側に隔離し再利用しない。期限から2秒を超えて未回収の枠があれば新規受付を抑止。終了時はキー・MIDI等と並行して最大2秒回収を待ち、未確認時はログとコアのエラーを終了側へ返す。DLL内の永久停滞やプロセス終了時間の上限は実証していない。

MIDI起点は有効なAuto入力の全識別情報を許可に結合し、Wait・Loop・Call後もHTTP受付直前に所有serialと設定世代を再照合する。

### B-D02 B-F01 判定規則とOBS現状

[C1の保存・停止契約](http-request-c1.md)と[C2の実行規則](http-request-c2.md)を適用する。OBSは接続世代、操作種別、登録と段階を照合する。Get失敗後はSetを送らず、再接続時に旧操作を再投入しない。

判定優先順：①破棄済み票→無視 ②停止・失効・安全拒否→中断 ③現行票不整合→強制失敗 ④正当な成功→次へ ⑤下表で明示した通常失敗のみチェックボックス参照 ⑥その他は強制失敗。未送信でrequestなし、Get失敗でGetの種別が返る場合を含め、実際の段階と発行記録の組合せを照合する。

|分類|OFFで継続可|OFFでも中断・保護|
|---|---|---|
|HTTP|Busy、通常接続失敗、通信断、総期限、正常な非2xx（3xxは追従なし、401/403、429、5xxを含む）|無効、未許可、宛先不正、TLS証明書／保護ポリシー違反、不正framing、応答過大、秘密欠落・復号失敗、内部資源障害|
|OBS送信前|有効かつ同世代のDisconnected／Connecting／Identifying、通常の接続失敗によるRetrying、Full、通常の認証拒否4009|Disabled、Stopped、世代違い、原因不明NotReady、InvalidEndpoint、Protect、InvalidBlob、Unprotect、PasswordRequired、Unsupported、Malformed、TooLarge。Suspendedは明示した4009以外不可|
|OBS実行|整合するRejected(code)（600等）、通常のTransport、Timeout、通常切断Close 1000/1001、認証拒否4009。Unsent／ReadFailed／Unknownは原因と段階も確認|Cancelled、Lost、その他Close、対応矛盾、異常なStatus単独、制御不能なプロトコル異常。Unknownというだけで許可しない|
|共通|上記だけ|変換・型・引数不足、Loop範囲、サイズ、秘密、出力拒否、内部矛盾、未知エラー、ユーザー停止、Stop Other Chains対象、Stop All Chains、再適用、終了、Restart旧run|

異なるIDの遅延通知は現在の完了として採用しない。相関異常を認識した場合に通常Timeoutへ埋没させないよう、既知の廃棄済みIDと未説明の不一致を区別する。影響のある未説明不一致は保護終了。旧ONでも正常に対応する応答や既知遅延の扱いは維持し、旧版との差の有無を検証する。既存のTimeout終端前に相関違反を観測したかの伝達が必要。

ログ例：`ERROR action=OBS root=R run=7 position=2.1 stage=Awaiting outcome=Unknown reason=Timeout decision=continued`。失敗と判断を同じイベントで記録し、停止はstopped、失効はinvalidated、通常完了のDEBUGを兼用しない。診断は世代・位置・分類・数値status・経過のみ。接続先文字列、要求、応答、入力値、認証、相手由来の説明は残さない。高頻度時も有界ログの既存欠落表示を維持。

OFFではフレームを保ったまま一度だけPCを進め、末尾は既存の親復帰処理へ渡す。後続Waitやキー操作も通常順。ON・保護失敗は親も含めrunを戻さず所有分回収。Stop Other Chainsは発行元以外を失効、全自製保持解除・再同期成功後に発行元継続。トレイStop All Chainsは全停止・全回収、Release All Keysは解除のみ。Restartは旧所有回収後に開始。

### B-D03 通信境界・秘密（HTTP-R03）

URLは構造化して再構成。初期は静的な127.0.0.1十進表記、明示ポート1～65535のみ。userinfo、別名、特殊数値IP、fragment、二重authority、逆斜線、dot segment、符号化された区切り・二重解釈、制御文字、不正percentやUTF-8を拒否。パスは絶対パス、値はUTF-8成分単位で一回符号化。APIキーはヘッダー専用。名前はASCII token、値は可視ASCIIと空白に制限、大小無視で重複禁止。Host、Connection、Content-Length、Transfer-Encoding、TE、Upgrade、Trailer、Expect、Content-Type、Cookie、Authorization、Proxy-*、認証用キー名等は予約。型からContent-Typeを生成。プロキシ・自動ログオン・自動認証・Cookie・redirect・自動展開・接続再試行を抑止。システムTLSのチェーン、期限、IP SAN、失効検査を維持し例外なし。TLSの詳細は[C2](http-request-c2.md)を参照。

WebUIの待受 はloopback動的ポート。待受生成と送信開始を同じ宛先管理で直列化。管理ポートを公開前に予約し、同一宛先のHTTP票と競合すれば別ポートで再bind、確保不能なら安全側失敗。送信中は宛先予約を解放完了まで維持。照合はスキーム・パスを問わずIP＋port、テストにも適用。外部アプリ自身による再転送やファイル参照は防げないため操作単位で確認する。

上限：最大16プロファイル、各32クエリ／追加ヘッダー、符号化後request-target 4096 bytes、認証込みアプリ生成ヘッダー8 KiB、応答ヘッダー16 KiB、送受Body各64 KiB、JSON深さ16・1024ノード。宣言長・実読取・展開前生成サイズを制限。不正長・重複キー・非有限値は拒否。応答は逐次破棄。通信量は同時枠と1要求上限で制約、時間当たりの総量保証なし。連続Busyの無制限タスク生成を防ぎ既存の公平なstep処理へ戻す。

OBS `secret.rs` と `startup.rs` を参考にユーザーDPAPIとUI禁止、用途・ID・正規化origin・認証方式・ユーザー名／ヘッダー名を結合。秘密は短寿命の消去対象、Keep／Replace／Deleteをプロファイルごとに明示。結合条件変更時Keep禁止。保存済み平文・暗号文をWebUIへ返さず設定有無のみ、入力欄再表示なし。秘密欠落では有効化不可。同一ユーザー侵害や平文HTTPの盗聴耐性はない。接続確認は明示クリックでTCP／TLS接続まで、認証・HTTP操作・状態取得なし。未許可でもこの限定確認だけ別途同意し実行可。結果は接続可否で認証成功を示さない。

### B-D04 設定・API・交換（B-X01）

Schema 1の任意 `http:{enabled,profiles,approvals}`。profileは `id,name,origin,auth`、authは `kind:none|basic|bearer|api_key` と該当時 `username` または `header`、保存時のみ `secret_dpapi`。IDはUUID。許可は対象プロファイル改訂と到達元・操作・Triggerの確認済み集合に結合。初期・Import時は空。保存側で旧版と正規化比較し、変更分は明示再確認がない限り許可を無効化。全体OFFで全許可解除。設定更新APIは `midi_v6` から別の `http_v1` へ（MIDI機器ツール契約とは別）。旧タブ・競合・秘密処理失敗は部分適用せず、従来の一括保存・適用、再取得、再適用を維持。初回非互換保存の直前に原本を上書き不可で退避、再読取照合・競合再確認。失敗時は保存中止。復帰は停止後に旧原本を戻す。Schema 1でも旧版からの読取可否を区別する。

HTTP Actionは `kind:http_request,profile_id,method,path,query,headers,body,timeout_ms,stop_on_failure`。queryは順序付き `{name,value:ValueSource}`、headersは `{name,value:string}`、bodyはnull、`{kind:text,value:ValueSource}` または `{kind:json,root:Node}`。Nodeは `null`、`{value:ValueSource}`、`{array:[Node]}`、`{object:[{name,node}]}` のいずれか。JSONは型付き木から一度シリアライズ。Textは文字列、数値の十進表現、true/false。既存の固定・input_argument＋convert・loop_indexを再利用。OBSはoperationと同じ階層に任意bool `stop_on_failure` を追加し、既存の全19保存operationに一括適用。両種とも欠落はtrue、null・他型拒否、trueは正規出力で省略しfalseは必ず保存。その他Actionに当該欄は禁止。

交換の根は従来の6欄 `format,format_version,product_version,root_chain_id,chains,midi_outputs`。全到達DAGを一度ずつ走査し、HTTPまたはOBS falseならv3（Keyboard併存含む）、他はKeyboard有無で2/1。v3だけ `http_profiles:[{id,name,auth_kind}]` を追加しOBS単独OFFなら空。nameはファイル内表示用の中立名。認証種別はヒントのみ。HTTPのprofile_idはファイル内UUIDへ置換。同一参照は同じスロットへ。未知版、版と内容矛盾、余剰・未参照・重複・欠落スロット、循環、旧版への新欄混入は全拒否。旧版向けにOFFを削除する変換は禁止。旧版はv3を明示拒否。既存512 KiB・文字列16 KiB等の交換制限を維持し超過時は切捨てず拒否。

共有は通常の公開可能な操作名、数値、変換、パス、非秘密のヘッダー・Bodyを確認後に保持。origin、認証（暗号文含む）、許可、Trigger、実機登録、利用者固有パスは含めない。認証はプロファイル専用。任意文字列の秘密判別は完全にはできないため、手動の自由文字列は既定除外、非秘密と明示した欄だけを送出。疑わしい秘密はExport拒否。ローカルパス等は交換専用の値 `{rebind:"local_file"}` にし、Import後に固定値へ置換するまで適用不可。他の必須除外値は `{rebind:"text"}`。構文上置換不能なら共有拒否。秘密用欄に転用しない。割当は名前・IDの自動一致を禁止。全ID再生成、到達操作・両種のOFF・Keyboard・Stop警告を確認して未許可で下書き追加。既存Trigger接続やHTTP・Keyboard許可の付与を伴わない。Rust側で同じ検査を行う。

### B-D05 カタログ（HTTP-R04／05）

日英ラベル、検索語、対応版、出典、利用条件、既定Method・origin参照・path・認証ヒント・headers・body、操作別query、型・範囲・単位・既定値・変換規則を静的データ化。コード実行・外部取得なし。プリセットはCC #3 0～127、割合 #1 0～1、百分率 #1 0～100。入力範囲と引数は変更可。端点を汎用Linearへ展開しInt32へ最後に一度だけ丸める。CC 64→129。固定50%→128。カタログ名・IDを実行条件にしない。通常データから一意に再構成できない場合は手動表示を優先し、再選択で置換確認。VLCのファイル指定はローカル固定URIのみを案内し、共有時は再指定。状態取得は初期操作に含めない。

## 日英WebUI・カタログ・共有の確定事項

一覧の判定には同梱のVLC定義を使用。再選択はメソッド、パス、追加ヘッダー・本文の有無、クエリの件数・順序・名前と固定コマンドで照合する。パラメーターを独自に編集していても同じ操作なら初期化しない。追加行などがある場合は置換確認へ進む。初期値は GET `/`、クエリ・追加ヘッダー・本文なし。履歴やカタログIDは保存しない。

共有時はさらに可変項目が簡易編集で認識できる形式か検査する。合致しても自動で含める固定文字列は正式定義のリテラルだけ。例えば `command=volume` は対象、`input=file:///…` は対象外。手入力でも定義と同一なら同じ公開値として扱う。構造の不一致時は通常の文字列確認に戻す。Rust側の秘密・禁止項目検査と確認後の再検査、v1／v2／v3選択条件は維持。JSONモジュールをWebUIと単体試験で共用する。

WinHTTPの結果分類に従う。12152は保護停止、本文長不足はInvalid。実行中再入力とBusyは別に集計する。USB入力の同一性が曖昧な場合は候補を強制表示しない。

## USB MIDI複数ポートと統合

MP-R01：同方向の端点・UMP・USB親・Containerから関連し得る欠落と矛盾を検査。親のみ、Containerのみ、UMPのみ残る場合、未確定列挙、部分取得失敗を含む。独立機器の局所障害は分離。

MP-R02：HTTP先行、MIDI先行、同時導入で退避を独立検証。直前の退避を無条件に使わず、復元先で読める世代を明示選択。原本・現設定を保全。

MP-R03／MP-V07：日英で既存名が異なれば追加表示なし。同名等で必要な場合のみ補足。Group＋1をWindows正式番号としない。C2で日英表示に反映。

MP-C2-R01：Manual所有は同方向の新形式との独立性を証明できず併用保留。反対方向は独立。

MP-C2-R02：正常列挙で一部不在なら不在のみ再接続待ち。残存登録は厳格一致・登録表示を維持。未確定・属性不足・変更を区別し代用しない。

MP-C2-R03：Watcher更新・開通前後照合・所有・世代・各経路・許可・WebUIを隔離統合試験後に有効化。MP-V03/06/07は制御、日英両ブラウザー、DMK25Pro代表条件まで。

MP-D追補：UI-R01は日英ともHTTP接続先の見出し直下、表示名・URLより前に既存の送信許可欄を置く。初期OFF・確認・失効条件は維持。

|要求|設計|担当工程|検証|対象|
|---|---|---|---|---|
|MP-S01|MP-D01|MP-C1|MP-V01|物理と論理|
|MP-S02|MP-D02|MP-C1|MP-V02|排他|
|MP-S03|MP-D03|MP-C2|MP-V03|復帰|
|MP-S04|MP-D04|MP-C1|MP-V04|保存|
|MP-S05|MP-D05|MP-C1|MP-V05|HTTP|
|MP-S06|MP-D06|MP-C2|MP-V06|既存機能|
|MP-S07|MP-D07|MP-C2|MP-V07|画面|
|MP-S08|MP-D08|MP-D|MP-V08|軽量性|
|MP-S09|MP-D09|MP-E|MP-V09|実機完了|

- MP-D01 物理と論理：既存の物理根拠に方向・端点・Instance・UMP・Transport・Groupを結合。機種・名前・順序に依存しない。
- MP-D02 排他：旧排他は維持し、全行を証明できる別Groupの新形式同士だけを分離。照合・排他・表示を分ける。
- MP-D03 復帰：検索・保存・open前後・Ready・監視更新ごとに再検査。所有serial、接続・設定・列挙世代を維持。
- MP-D04 保存：Schema 1のusb_groupを追加。初回非互換保存前にrevision・ACL付き原本を別退避。
- MP-D05 HTTP：全識別を既存入力経路の許可照合に含める。Call祖先を含む関連許可のみ失効。
- MP-D06 既存機能：WinRT MIDI 1.0、既存の出力FIFOと転送、Loopback例外、交換先出力の明示再割当を維持。
- MP-D07 画面：必要時だけ補助表記。判別不能、待機、再選択、許可再確認を日英表示。
- MP-D08 軽量性：既存CMを列挙・検証時だけ利用。サービス非対応時は新形式の推測照合禁止。
- MP-D09 実機完了：第3引数Int32を0..127から0..256へLinear変換。HTTP許可・4枠・Ignore/Busy契約を維持。

## 従来版と承認履歴

# ChainHub Phase 5 技術設計・調査結果

v0.2.10｜製品1.2.1 用語追補｜2026年12月23日｜Approved

承認履歴（1.2.1）：Advisor最終評価PASS、人間のA案採用により、用語追補を含む本版を正式承認。製品ビルド元 `bff802c2d47a5de172532b1ac347602b74b05781` のFull／Trialを技術的に正式採用。外部公開は別判断。

基本仕様の用語追補に従い、Action・Trigger種別名は原則日英共通、設定項目・動作説明・状態表示は翻訳する。C-J01のAction表示は両言語とも `Stop Other Chains`（`chain.stopOthers`、共有警告 `file.stop`）。トレイの `Stop All Chains`、`Release All Keys` と区別する。内部識別子 `stop_all_chains`、実行・解除・再同期、設定・交換形式および他の設計は維持する。以下の旧表記は当時の記録。

v0.2.9｜製品1.2.0向け改訂｜2026年12月23日｜Approved

末尾のKeyboard出力追補は1.2.0の変更範囲で継承元に優先する。Phase 5完了、ゲートA、MS関連判定、権利条件・既存HOLDと受容済み制約を維持。

承認履歴（1.2.0）：人間が工程Fを正式に受け入れ、本改訂を承認。工程GでF-R01と最終照合が成立し、承認どおりFull／Trialを技術的に正式採用。製品ビルド元は `5c4f89f0445a1fe271eb934661e8ed76ac3dc710`。本記録は文書のみの変更。外部公開は未承認、公開日未定。

v0.2.8 Approved｜製品1.1.0向け｜正式承認日 2026年12月22日

承認履歴：工程EのAdvisor独立審査は総合技術評価PASS、製品コード修正要求0件。人間がA案を採用し、E-R01・E-R02の文書補正と「Action Chain共有」追補を含む管理4文書を正式承認。工程Fはローカル反映・正式配布候補生成・最終検証まで承認。正式採用・外部公開は別判断。次のApproved表記・日付は継承元の記録である。Phase 5技術開発完了、ゲートA PASS、既存の判定・権利条件・受容済み制約を維持する。

## 継承元の記録

v0.2.7 Approved｜正式承認日 2026年12月20日｜Phase 5-H／H6-D

承認履歴：H6-CのAdvisor独立審査PASS、人間のA案（C1～C4）一括承認により正式改訂。技術的完成と外部配布・販売承認を分離し、管理文書だけを反映する場合の構成管理を明記する。製品仕様・実装方式・既存ID・権利義務・既往の判定は維持する。以下の旧版承認は当時の範囲に限る。

旧版：v0.2.6 Approved｜正式承認日 2026年12月20日｜Phase 5-G++

改訂履歴：従前の承認版にP5-24～33、S24～33、D24～33、V13-24～33を追加。既存ID・受け入れ条件を維持。
Advisor PASS、人間のA案採用により第2段階、Q1～Q6、辞書・用語、保持API、限定応答追加、language、管理4文書と第3段階の実装・実装中検証を承認。
審査原本：`ChainHub-Phase5-G-Plus-Plus-Stage2-i18n-Final-Draft-Advisor.zip`（SHA-256 `A33B87DF887B34D0963EC5A5FC4D5EDD2C3595A756F14929532E3017F0D24145`）。本文中のCSV・補足資料は同ZIP内。第4段階正式検証、新RC、Git反映、公開には別途承認を要する。

## Phase 5-G++ WebUI国際化

5-G+条件付き正式受け入れ後、5-Hの前に挿入する。基準は1.0.0-rc.2 Full／Trial、6b79d223f5a8e8128ce03651520d8e4920e5102a。従前の5-G+の承認記述は当時の範囲に限定。従来の5-H以降の条件に本工程の受け入れと別途進行承認を追加する。既存IDは維持。V12-15・V08・41I-D01 HOLD、MS-01・MS-02未確定、Trial疑似MIDI初期接続3秒の過去2件と従前の制約を継承。

1. 現行調査、要求・設計、辞書、限定モック、管理4文書案と審査資料まで（Advisor PASS・人間受け入れ済み）。
2. Q1～Q6・英語表記・V13方針を反映（正式受け入れ済み）。
3. 着手承認済み。承認範囲の共通WebUI・辞書・必要最小限のバックエンド実装と実装中検査。
4. 共同確認、正式V13、変更影響回帰。修正時は影響部分を再確認。
5. 別承認後に新RC両版（1.0.0-rc.3候補）生成・照合、最終レビュー、人間の正式受け入れ。旧RCを保護。公開は別承認。

### D24　初期言語

地域・スクリプト付きタグを正規化。entryでは認証前用の最小辞書、認証後に保存値を解決しhtml.langとtitleも更新。

### D25　言語選択

通常幅はAbout右、狭幅はタイトル右。aria-expanded、選択印、フォーカス復帰、langを更新。Lucide globe.svgをWeb用languageに再利用。原本49、意味ID51、トレイPNG56、既存ID・ISC・Feather由来MIT維持。

### D26　保持

%LOCALAPPDATA%\ChainHub\ui-preferences.json と認証済みGET /api/ui/language・POST /api/ui/language。Host、Origin、Bearerの検査を継承。etag比較と排他置換、結果不明時のGET照合。常駐監視・汎用基盤なし。

### D27　編集保護

同一DOMのテキスト・属性のみ更新。処理中、モーダル、Keyboard直接登録、IME、ドラッグ、即時操作中は切替を抑止。非同期の既存処理を再発行しない。

### D28　辞書

平文辞書と列挙マップ、名前付き引数、one/other、欠落表示。DOM文脈に合うエスケープ。

### D29　表示範囲

HTML・JS・動的生成・Rustの発生点を台帳化。OSCカタログ11カテゴリ112Addressの内部カテゴリID、日英のラベル・説明と共通Addressの横断検索。型・初期値・順序・省略・注意・出典・未確認注記・ライセンス境界を維持。

### D30　診断

MIDIはstate_code、保存は既存saved/error等、OBS・検証・Loopbackは不足理由のみ追加。Keyboardは既知状態を使用。操作の許可条件は維持し、既存の日本語判定と表示依存セレクタを解消。response-codes.csvに変数・配置を列挙。

### D31　非翻訳

表示ラベルと制御値を分離し、列挙・URL・JSON・UUID・権利原文を保持。 name.chain、name.trigger、name.copyを既存の生成処理で選択する。新しい複製機能なし。

### D32　レイアウトと時間

ゼロ成分を省き時分秒をjaは連結、enは空白で区切る。最大3桁の小数。実高に応じて固定バー余白を確保。

### D33　検査・回帰

静的抽出・列挙展開・実画面と対象外台帳を突合し、影響境界に沿い既存証跡を再利用。

## 技術設計｜5-G++ v0.2.6 Approved

### Q1 初期表示・明示設定の永続化（P5-24～26）

1. `entry.html` は英語の接続案内を最低限表示できる形にし、同梱entry.jsに共通辞書からビルド時に抽出した接続中・接続失敗・titleの2言語分だけを含める。`navigator.languages` の先頭タグ、空なら `navigator.language` を `Intl.getCanonicalLocales` で正規化し主言語がjaならja、それ以外はen。無効・取得例外はenへ。例 `JA-jp`→ja、`ja-Jpan-JP`→ja、`[fr,ja]`→en、`[en-US,ja]`→en。後順位の日本語を優先しない。ブラウザ自体が生成する接続不能画面は制御できない。
2. 現行どおり断片を即時除去し `/session` で認証。未認証では保存値取得不可。認証後、共通辞書モジュール取得と並行して保存言語を1回取得してから初回本文を表示。初期待機上限1秒（設計値）。保存済みja/enを優先し、未選択は毎回ブラウザから決定して自動保存しない。遅延応答で操作後の画面を上書きしない。読み込み失敗時の案内はUI専用領域。title、html.lang、aria、静的HTML初期値を一緒に更新。初回失敗文は認証済み本文に依存させない。

|候補|再起動・共有|制約・評価|
|---|---|---|
|メモリ／sessionStorage|タブ限定|閉じると消える。既存sessionとは分離。書込失敗時のメモリ退避のみ採用候補|
|localStorage／IndexedDB|同じoriginのみ|`webui.rs:127–148` のポート0割当で再起動後に引き継げない。別アプリの同一origin再利用にも注意|
|Cookie|ホスト単位|ポート間で混在し無関係なローカルサービスにも送信され得る。採用しない|
|URL・断片|リンク単位|履歴・再起動・認証断片との干渉。モックの画面指定に限定|
|config.json|同一ユーザー|設定保存・revision・再適用・バックアップに波及するため除外|
|HKCU専用値|同一ユーザー|認証APIが必要。自動起動登録とは別の管理・削除が必要|
|独立ファイル＋認証API（採用）|Windowsユーザーごと、Full／Trial共通、ブラウザ・ポート非依存|小規模I/Oと新規APIが必要。ポータブルな製品設定とは分離|

#### 専用APIとファイル契約

`startup.rs:98–105` と同じユーザーの `%LOCALAPPDATA%\ChainHub\ui-preferences.json`、隔離版は必ず隔離先。内容例 `{"version":1,"language":"ja","etag":"<uuid>"}`。未作成はlanguage=null、etag=null。ファイル上限1 KiB、UTF-8、既知版・キー・型・重複・値を厳格検査。アクセス拒否・壊れた値・未知版は原本を保持、上書きしない。実行機能やバックアップ・設定移行・世代・revisionの入力から除外。自動戻しの第3選択肢は設けない。

- 新規 `GET /api/ui/language` → `{language,etag}`。`POST /api/ui/language` は同一originのJSON `{language:"ja"|"en",etag:旧値またはnull}` のみ（256 bytes、長さ不明時も実読込上限）。成功200は新状態、400/413/415は入力、409は競合、503は一時失敗。
- 既存privateルート配下。HostとOriginの完全一致検査、POST必須Origin、単一Bearer、ローカル限定、no-store・nosniff・no-referrer・CSPを継承。`webui/api.rs:66–135` のbody許可・上限を専用経路に限定して追加し既存上限を緩和しない。CORSなし、URLに秘密なし、任意パス・任意言語ファイルの指定不可。秘密・ファイル内容をログに出さない。
- 同一ユーザー別プロセスを含め専用の排他ファイルを共有不可で短時間取得し、再読込→etag照合→同じディレクトリの新規一時ファイルに書込・flush→置換。未作成時は上書きなし作成。失敗時は自分の一時ファイルだけを片付ける。非協調外部編集は完全排他保証外。専用の有界処理枠・待機上限、blocking I/Oを分離し設定更新枠・実行系ロックを使わない。常駐監視・定期通信なし。
- 選択直後にタブへ反映。保存中は再選択を抑止。409ではそのタブの表示を保持し最新etagを再取得、明示再選択まで再送なし。別タブは次回起動まで自動切替なし。失敗時はタブ限定と再試行を表示。タイムアウト・応答消失は結果不明としてGET照合、無条件再送なし。製品の未保存通知とは別枠。

|条件|応答とUIの扱い|
|---|---|
|初回・通常|GETはbodyなし。未作成は200 `{"language":null,"etag":null}`。POSTは例 `{"language":"en","etag":null}`。明示選択に限り保存し、初回は自動判定と同じ選択も受理。既存ファイルには直近GETのetagを要求。書込成功時のみ新規UUIDを持つ200を返す。etagはJSON内の比較用値で、製品revisionとは別|
|衝突・遅延|比較不一致409 `conflict`。409後はGETで最新値を取得し、無条件に再送しない。書込の結果不明時は直列化したGETで照合。一致すれば「現在の保存値が一致」までを確認し、自分の要求成功とは断定しない。不一致、旧etag、取得不能では結果不明を保持、明示操作で再確認。遅延・別タブ応答は操作通番で破棄。取得失敗時にetag=nullで上書きしない|
|拒否・破損|ホスト・Origin・認証不成立は既存403/401。POSTの不正キー・型・重複・ja/en以外・etag欠落は400、サイズ超過413、非JSON415。破損・未知版は422 `storage_invalid` で書込を拒否。読取・ロック・書込失敗は503 `unavailable`。置換後の結果が確認できないときは503 `outcome_unknown`。UIは失敗か不明かを区別し、修復目的の削除や初期化を行わない|

エラーのJSONは `{"error":"conflict"}` 等。共通ミドルウェアの本文なし拒否にも対応。専用ルートは既存の認証配下でKeyboard capability要求から独立。`takes_body` はパス判定のため同じパスのGETで本文が通らないようメソッド別に制限。GETはTransfer-Encodingと非ゼロContent-Lengthを拒否、POSTも実際の受信量を検査。上限超過時は既存の設定用2 MiB案内を流用しない。外部リダイレクト・Cookieなし。専用枠は同時1処理、HTTP切断後も実I/O終了まで保持。UI設定の書込・照合以外に新規通信を起こさない。汎用設定基盤、常駐監視、ファイル監視、言語別の常駐タスクを設けない。

### Q3 言語変更の境界（P5-27）

`setLanguage` が更新するのは表示用locale、言語表示、翻訳対象テキスト・属性、UI専用保存だけ。既存 `load()`（app.js:1501）、設定のencode/decode、全体初期化、再読込、input/change発火、Chain起動停止・再接続を呼ばない。編集ロジックから保存結果の文字列比較とariaセレクタを除く。各メッセージをkey＋値で保持し、継続中のタイマーや非同期応答も描画時に現在語を参照する。

|状況|保持・競合方針|
|---|---|
|通常編集・入力不正・未保存・保存済み未適用・競合・結果不明|同一DOMのテキストノード、label内span、optionの表示、title、aria、placeholderを更新。value、checked、selected、raw入力、入力エラー位置、bindings、draft、saved、base、pending、dirty、outcome、unresolvedを不変。OBS.secretとパスワード実ノードを保持、再格納・記録禁止|
|Chain・Trigger・Settings|tab、カテゴリ、選択ID、Actionのパスと順序、Loop開閉・階層、details、候補検索語・選択、移動元、MIDI selections/picked・期限、OBS候補と取得世代を保持。変更時に選択期限を延長しない|
|フォーカス・スクロール|操作前の要素・選択範囲、可視先頭要素IDと相対位置、各スクロール容器を記録。次フレームで位置補正し範囲内へ制限。キーボードで言語を操作した場合は言語ボタンに戻す。IME変換中・ドラッグ中は切替を保留せず無効化し、終了後に再選択|
|適用・保存・破棄・再取得・直接登録・確認ダイアログ・値変換・候補モーダル|処理中やmodal中は操作不可。理由を説明。自動実行・解除・再送なし。Keyboardのlease・フォーカス喪失時の中止・約30秒の制限を維持。既存ブラウザconfirmは本文だけ翻訳|
|MIDI検索・接続・Loopback・サインイン変更・OBSテスト|開始から応答処理完了まで切替を抑止。古い応答の無効化・requestId・世代照合と実行回数を維持。言語保存の遅延応答で編集中のDOMを再構築しない|
|状態取得・Trial|statusNumber、editionRequest、残時間の基準時刻・再取得条件不変。切替で再問い合わせや時間リセットなし。期限切れ・時計異常時は制約と継続対象を併記|

### 辞書・描画（P5-28～32）

共通HTML/CSS/JSのまま、ja/en JSONを唯一の翻訳原本として同梱、ビルド生成した同一originの静的モジュールを利用。別言語用画面、外部API、CDN、フォント、追加ランタイム依存なし。ページ内のみキャッシュ。既存静的資源の生成時に辞書を取り込み、翻訳用の可変URLを導入しない。製品の常駐部で辞書解析しない。

キーは `領域.意味[.用途]` の固定識別子。例 `save.stopWarning`、`wait.minutes`。原文変更で採番し直さない。同じ表記でも操作・状態・名詞を分離。`{count}` `{device}` 等の名前付き変数を使う。旧番号・p位置は対応表のみ。英語は整数1でone、0・その他はother。助数詞と単位を含む全文を選び、入力数値、Float32綴り、JSON、時刻ゼロ埋めは保持する。

辞書値は平文。許可された変数のみ一回置換し再解釈しない。textContent・createTextNode・安全な属性への代入を優先。既存innerHTML境界は補間後の文字列全体を文脈別に一度だけエスケープ。URL、SVG、リンク、改行の描画、要素配置はコード所有。可変キーは列挙表で制限しObject.hasOwnで検索。未定義・変数不一致は検査失敗、実行時は明示マーカー＋安全な英語代替（両方欠落ならキー）、開発診断にキーのみ。未対応の診断は原文を保持。

ヘッダー右端に地球儀・日本語／English・展開印。通常幅でAboutの右、長い版情報は同じヘッダーの次行。狭幅はタイトル右、操作列を下へ。メニューのチェックマーク✓とaria-pressed、aria-expanded、aria-controls、各言語のlang、Tab/Enter/Space/Escape・外側クリック・フォーカス復帰に対応。国旗なし。長文折返し、ボタン群改行、固定フッター実高分の余白、ダイアログ内スクロール、ズームで操作不能にしない。

Waitはvalues.js:8–16の判定を維持。Fixed Valueかつ `^[1-9]\d{0,6}$`、最大3600000 ms。整数除算で時分、残りms/1000は小数最大3桁、ゼロ成分を省略。jaは連結、enは半角空白。元のms表示を残す。動的指定、0、先頭ゼロ、負数、小数、範囲外は換算なし。

|固定値 ms|ja|en|
|---:|---|---|
|1500|1.5秒|1.5 s|
|60000|1分|1 min|
|61005|1分1.005秒|1 min 1.005 s|
|3600000|1時間|1 h|

### Q5｜共通アイコンの差分設計

製品ファイルの変更・再生成は第3段階承認後。地球儀は選択ボタン内で装飾扱い（aria-hidden）。読み上げ名はlanguage.optionLabelと現在言語。新しい図案・国旗なし。

|対象|基準 → 実装後の期待値|更新・検査|
|---|---|---|
|assets/icons/svg、SOURCE-MANIFEST.csv|49原本 → 49原本|globe.svgを再利用。原本全ハッシュ・由来・ライセンス列維持。二重登録しない|
|icon-map.json|50 → 51意味ID|`"language": "globe"` のみ追加。`open-webui: globe` を含む既存50対応を同値比較|
|ICON-MAP.csv|意味IDを1行追加|`機能・ナビゲーション,language,globe,言語,WebUIヘッダーの言語選択,svg/globe.svg`。使用箇所台帳INVENTORY-CROSSWALK.csvにもヘッダー用途を記録。原本数と意味数を分離|
|web.js|45 → 46個のWeb用項目|scripts/prepare-icons.ps1:8–15の既存オフライン生成を利用。languageのみ差分、data-iconとaria-hidden、原本とパス一致、旧45件の不変を検査。生成JSの直接編集禁止|
|tray/|56 → 56 PNG|native-map.jsonに追加しない。同スクリプト後半はmenu.bgraも出力するため一時コピーで生成し、全PNG・native-map.json・menu.bgraのバイト一致を確認。トレイ変更を採用しない|

ISCおよびFeather由来MITの原文、帰属、配布条件を維持。`licenses/Lucide-LICENSE.txt` と台帳を照合。検査は意味IDの重複・未解決SVG・意図しない共用、未使用Web出力を検出し、globeの2用途を明示して許容する。選択印✓、展開印、アクティブ色、余白は第1段階の構成を使用。

### Q6｜VRChat OSC入力補助

`catalog-bilingual.json` は第1段階の組立済み112件の対訳そのもの。`catalog.json` は同じ順序で、Addressと共通の型・初期値・省略可否、カテゴリID、辞書キーを分離した参照表。両言語の実表示はja.json／en.jsonから引く。引数順は配列順、optionalは省略時説明の有無、omittedはその説明キー。nullは元の空欄、literalは共通の数値例。表示例の翻訳で実引数・送信順を変えない。共通文章は同じキーを参照し、キー中のAddressに由来する部分は固定し、実行時入力から構築しない。

カテゴリID（表示順）は `basic / movement / items / camera / cameraSettings / cameraAdjustments / dolly / avatar / chat / tracking / debug`。IDは表示、保存列挙、ユーザーのOSC Addressから独立。未指定は全分類。87件の単一引数と25件の複数引数を維持。新規Addressなし。

`osc-picker.js:9–20` の検索は選択IDで絞り、共通Address、jaとenの両方のラベル・説明（引数名、引数説明、任意時の扱い、例、注意事項を含む）の各文字列を検索対象とする。前後空白除去・小文字化・部分一致を維持し、同じAddressの二重表示なし。空検索は元の順。例：両言語の画面で「ジャンプ」「Jump」「/input/Jump」が同じ候補を含む。起動時に常駐索引を作らずピッカー内で扱う。モーダル中はQ3に従う。置換確認は入力値破棄とAddressのみ変更を区別し、省略引数は従来どおり初期生成しない。

**権利と根拠**：既存のChainPad 8227229由来コードのMIT表記と全文、[VRChat Wiki contributors（参照版71908）](https://wiki.vrchat.com/index.php?title=OSC&oldid=71908)、[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)、日本語要約・再構成・送信手順への変更と英訳の表示を維持。Wiki由来の改変データとその翻訳の適用範囲を製品コードや他の一般UI文言と区別する。公式Docs、トラッカー、視線、2026.1.2更新情報の固定URLはosc-picker.js:104–113に従う。`picker.research` の3つの変数は所定のリンク位置で、URLと要素はコード側の許可リストから安全に生成。未確認、ChainPadでの確認、実機未検証、ChainHubの初期値とVRChat既定値の差を残す。

### 用語・英文（承認済み）

|日本語|English|キー|
|---|---|---|
|保存・適用|Save and apply|save.commit|
|保存済み・適用済み|Saved and applied|save.success|
|保存済み・未適用|Saved, not applied|save.pending|
|再適用|Reapply|save.reapply|
|設定を再取得|Fetch configuration|save.fetch|
|変更を破棄|Discard changes|save.discard|
|ホットキー|Hotkey|keyboard.hotkey|
|直接登録|Capture hotkey|keyboard.capture|
|主キー|Main key|keyboard.mainKey|
|管理のみ解除|Remove management record|loopback.removeRecord|
|隔離中|Quarantined|midi.state.quarantined|
|結果不明|Outcome unknown|common.outcomeUnknown|
|仮想MIDIポート|Virtual MIDI ports|loopback.ports|
|取消|Cancel|dialog.cancel|
|閉じる|Close|dialog.close|

英語はsentence case。日本語の「管理のみ解除…」は確認が続く既存の省略記号を保持。ボタン文、進行状況、完了、失敗、結果不明は別キー。Action Chains、Action Chain、Action、Triggers、Trigger、Settings、Keyboard、OSC、MIDI、OBS、Loop、Call Chain、Stop All Chains、Wait、Input Argument、Fixed Value、Loop Index、Full Edition、Trial Edition、Aboutを維持する。保存操作の説明には実際のボタン名を使用。「設定を再取得」はWebUIのFetch configuration、トレイのReload Configurationは別操作。CloseとCancel、全タブのDiscard changesを区別。

##### 誤操作防止の重点差分

- Shortcut / Record shortcut → Hotkey / Capture hotkey。進行中はCapturing a hotkey、選択確定はFinish capture、終了処理はFinishing capture…、開始失敗はCould not start capture、監視停止はNo enabled hotkeys (monitoring stopped)。通常入力や他アプリのshortcutsと、OBSのRecordingは対象外。最大30秒のKeyboard Trigger受付停止、パスワード入力中の発火、左右修飾キーの扱い、重複制限を維持。Finish captureは編集案への反映に限定。
- `releaseAbsent` は管理記録を解除して自動再作成を終了し、Windows上のポートには操作しない。`remove` はポートを削除し他の利用者やアプリに影響し得る。両者の準備・確認・処理中を別キーにした。結果不明時は完了表示や再発行をしない。
- Trial：「Starting new Chain executions is disabled. Running Chains and MIDI forwarding continue.」作成や編集を制限する意味を含めない。
- 送信APIの成功は受信側処理や発音の確認を含まない。Note OnのVelocity 0は送信と照合で意味を区別。ActionのStop All Chainsは他の実行を停止し自身の後続は継続。保存・適用前は実行中の全Chain停止、対象の手動接続解除、破棄・再取得前は全タブの未保存変更への影響を明記。

##### Q4 自動命名

`name.chain` は新しいChain／New Chain、`name.trigger` は新しいTrigger／New Trigger、`name.copy` は `{name} のコピー`／`Copy of {name}`。日本語の空白は現行app.js:1152に合わせた。app.js:1159–1166の新規作成と既存のTrigger複製処理で一度だけ生成。UUID、現行の採番・重複判定、Trigger複製時の無効化、入力選択、参照を維持。Chainの複製操作を追加しない。既存の名称、複製の元名、機器名、OBS対象、入力済みテキストは再翻訳しない。

##### キーと合成

キーを平坦な固定IDとして扱う。原文変更による再採番、表示文からの逆引き、テンプレートへのHTML差し込みは禁止。`actions.one/other` と `loop.repetitions.one/other` は英語で1のみone。0を含む残りはother、一覧の0件はsidebar.noActions。日本語は助数詞を含める。数値の隣に名詞を置かないカウントは「Matches: {matches} / {total}」の形式。`wait.hours/minutes/seconds` と時間・音量などの単位は不変化。Loopの範囲単位は日英それぞれのフィールド表示で扱う。

複合表示は文単位で組む。MIDI送信はNote OnのときだけzeroVelocityをapiSuccessの前に付け、照合はrulesと該当時のzeroVelocity、Keyboardはreservedとmatching、ChainはmultipleSources・midiInputs・oscInputs、Pass Throughはfilterかforwardの後にevaluation、変換は該当する丸め方・範囲・型不一致を順に示す。空の節は区切りごと省く。OBSや状態表示はenumで各文を選択する。`sites.csv`に残るp番号と元式は旧抽出証跡に限る。

## Q2 状態と診断の生成経路（P5-30）

RC.2の静的調査。パスはsrc/基準。sites.csvは旧参照元と用途別キーの対応。既存の通信・保存値の意味を維持し、IDを付ける対象をresponse-codes.csvで限定する。

|生成・応答|受け手と現在の利用|採用する表示入力|
|---|---|---|
|core.rs:219–237,610,678–690,731–790 → status|app.js:1441–1497。receiving、busy、generation、received、invalid、log_dropsは独立。phaseはReceiving接頭辞を正規表現で除去。disk_resultは既知値を引き、例外で原文表示|カウンタ・既存disk値を再利用。phaseの準備・切替・旧世代維持・復旧・失敗は順序付き理由と世代、request、外部エラーに分離。log_errorは既存フラグと翻訳済み概要＋生の詳細|
|config/{json,検証・呼出グラフ関連}.rs、value.rs:109、value/conversion.rs → ConfigError、プレビュー → webui/api.rs:180–247、midi/winrt/managed/v6.rs:66–94|config.js:299、app.js:1501–1521,1568以降。path、related_triggers、errorとmessage。call cycle/depthの接頭辞とduplicate enabled triggerを照合。値変換は失敗理由もプレビュー|pathと編集対象で決まる案内を再利用。循環・深度・重複・型・範囲・未対応の区別にコード、min/max、index、参照経路。関連Trigger・フォーカスを保持|
|startup.rs、core.rs、v6/runtime.rs:229以降、webui/api.rs → config/validate/apply/reapply|disk_error、request/selection/busy/conflict/validation/save/read/apply/outcome_unknown、saved、revision、applied_generation。app.js:1702以降で保存成功と反映失敗を分離|粗い区分と既存成否を主判断にする。保存前失敗、読取、移行・退避、資格情報、再適用失敗の詳細だけ理由追加。結果不明は再照合のみ|
|midi/winrt/managed/v6/{runtime.rs:222,ports.rs:396以降} → devices[].state、error、action_error、thru、接続統計。midi/worker.rs等の送信失敗|app.js:250,345–346,485–556,590–621,1481。日本語の完全一致・前方一致・部分一致で有効操作、色、アイコン、補足を決定|既存の状態分岐にstate_codeを追加。接続済み、切断、占有、隔離、権限、再試行、BLE識別不足・複数、監視、再選択を区別。接続世代、WinRT値、欠落・抑止内訳、送信開始後結果不明を維持|
|v6/loopback/api.rs:84以降、同cli/ → loopback|app.js:700–800。tools、availability、owned、result、messageと世代・確認チケット。外部CLI照合は英語固定|既存状態IDで選択を維持。信頼性、列挙、未送信、使用中、管理解除、削除結果不明等をコード化。Tools照合値は変更禁止|
|obs/mod.rs:92以降、core.rs:55、webui/api/obs.rs:6–20 → status、probe、candidates|obs.js:4–19,100以降。state、credentialは既存ID。reason、Close、RequestStatus、obs_failure、obs_cancelに組立済み文やDebug表記が混在。Unknown/Unsent/ReadFailed/Rejectedをreplace|結果区分、失敗理由、Close/RequestStatus番号、retry_msを分離。候補名・外部詳細は原値。操作名のsplit依存もoperation＋paramsからの生成に変更|
|keyboard.rs:261、webui/api.rs:283–312 → keyboard/capture、status|keyboard.js:診断・51以降。監視停止、同期、登録、解放未確認、件数、欠落、受付停止、期限切れ|既存状態・数値を辞書化。captureの複合エラーは既知の粒度を維持し推測で細分化しない|
|webui/api/sign_in.rs:147–176、Trialのstatus|app.js:802–831,1400–1440。off/registered/moved、registry/path/unknown、expired/clock_fault/remaining_ms|既存値で表示可能。パスはそのまま。確認結果不明を成功扱いしない|
|webui.rs:247–258,285以降、entry.js:4–27、config.jsの通信例外|認証前は接続案内、401・サイズ超過・capability・通信不能はブラウザ側にも文言|既存HTTP判定＋entry用辞書。No session等の内部例外は公開しない|

未知・欠落時は既知の概要＋「原文」欄と既存の安全な詳細。自動翻訳・全文章辞書照合なし。未知状態から操作許可を推定しない。`config.js` は文字列化で捨てる前に構造を伝搬し、クライアントの例外も同じ表示境界で扱う。`app.js:116,140–143,1070–1071` の適用済み末尾、破壊的操作ラベル、aria-label検索は結果enum・操作ID・data属性で置換。制御分岐はlocale非依存。設定ファイル・midi_v6・keyboard_v1・OBS資格情報の契約は変更しない。

### Q2｜応答識別子・引数と契約影響（実装前提示）

Q2の方式は採用済み。`response-codes.csv` はコード名、配置、型、表示先の承認範囲。再利用行は既存の値・意味を表示に使う。任意追加行は許可する識別値の一覧で、各応答に一括追加する項目数を示していない。発生元で同じ理由を複数画面に渡すときは1つのコードを共用する。既存の経路＋HTTP＋区分＋pathで一意なら追加しない。内部診断を新たに外部公開しない。

#### 追加フィールドの閉じた一覧

|応答|任意追加項目|値と用途|
|---|---|---|
|status|`midi.devices[].state_code`|16種の既存分岐の状態ID。元のstateと同じロック下で決定|
|midi/devices|`[0].warning_code`|部分結果で先頭要素にwarningがあるときだけ既存のdiscoveryの5区分を付記。配列は維持|
|status|`phase_detail`|D。準備・切替・保存失敗等の基底と理由。generationとrequestを原表現の精度で表示|
|status|`midi.action_detail`|`{chain?,reason:D}`。chainは従来のaction_errorに含まれる場合の名称。隔離・解放時等は省略可|
|status|`obs.reason_detail`|D。接続理由。既存close_code、retry_msを再利用|
|status|`obs_failure_detail`、`obs_cancel_detail`|`{outcome?,reason:D}`。Unknown、Unsent、ReadFailed、Rejectedの既知区分を使用。相関不成立時はoutcomeを補わない。既存の世代・実行・Request・操作・位置の詳細を原文で残す|
|config|`disk_detail`|D。configがnullのときのdisk_error補足|
|preview|`failure_detail`|D。HTTP 200内のfailureを説明。入力検証失敗は下記detail|
|obs/probe|`info_detail`|D。RPC交渉成功後にinfo_errorがある場合。接続失敗と区別|
|config、config/{validate,apply,reapply}、preview、midi/{devices,connect}、obs/{probe,candidates}、keyboard/capture、loopbackとcreate/remove|`detail`|D。区別不能な既存message・reasonを補足。Loopbackの確認impactは要求modeと既存ticketに対応。追加フィールドで操作を許可しない|

Dは `{"code":"validation.depth","args":{"maxDepth":16,"path":"…"}}` 形式。引数なしはargsを省略可。`code` は固定列挙、翻訳キーの直接指定不可。例：`{"state":"隔離中","state_code":"quarantined"}`、`{"error":"obs","message":"RequestStatus 600：対象なし","detail":{"code":"obs.status","args":{"code":600}}}`（既存フィールドの抜粋）。`obs.close` は既存close_codeがなければu16、`obs.status` はu32。番号ごとの表示理由はCSV末尾で引く。

`integer` は表記された範囲内の安全な整数、`decimalString` はu64等の丸めを避ける十進文字列、`hex8` は大文字8桁で0xは辞書側。`text` は既存表示範囲の平文。`detail` は同じ辞書で解決する子Dまたは公開済みの外部エラー平文。理由の入れ子は基底→子→原因までとし、不明・不正・過深は元の安全な詳細に戻す。外部の制御文字列をコードとして解釈しない。argsにパスワード、DPAPI、Bearer、選択トークン、直接登録のキー入力、OBSからの未検査の自由文を出さない。既存のサイズ制限を守れない場合は補足を省き元応答を保持する。

#### 操作と表示の分離

1. MIDI：`ports.rs:405–424` の実分岐と同時に決定。readyのみを接続済みとし、quarantinedは再接続不可、connecting/stoppingは待機、occupied/access_denied/retry_wait/watch_failedは別理由。manual/reselect、Windows復帰待ち、曖昧・識別不足を区別。即時操作は現行のbinding、enabled、変更有無、pending、資格情報、retry、接続世代・候補期限をすべて再確認する。状態ID単独で許可しない。旧応答で区別不能なら原文を表示し当該操作を安全側に制限。`app.js:704` の列挙中の文章検索は経路と既存errorへ移し、列挙中と断定できなければ一般エラーにする。
2. 保存：`webui/api.rs:180–247` のHTTP、error、saved、revision、applied_generationと操作種別を優先。保存成功かつ反映成功、再適用成功、保存済み未適用、再適用失敗、未保存、競合、outcome_unknownを分離。再適用のsaved=falseは保存失敗を意味しない。null・応答断・矛盾は結果不明、再送せず既存の現在状態照合へ。バー、アイコン、破壊的ボタンは状態・操作IDから決定。
3. OBS：既存stateとcredentialで接続を判定。失敗型をengine.rs:194–280で文字列化する前に関連付ける。読取失敗、未送信、拒否、送信後の結果不明を維持。RequestStatusとClose番号を翻訳せず表示。`obs.js:73` は警告テキストの有無に依存せず検証結果で操作可否を決める。既存の試験結果・候補名称と表示時点を保持。
4. 検証：ConfigError生成時の型を保持し、path、related_triggers、フォーカス復帰を維持。call cycle/depth、重複、廃止設定の識別を文章検索から移す。入力検証とプレビューの値変換失敗を区別。入力側の未知フィールド拒否を緩めない。
5. Loopback：tools、availability、result、nextAction、owned、revision、管理世代と要求種別が既存条件を満たすときのみ操作可能。管理解除はheldでreleaseAbsentが許可された経路。prepare→利用者確認→同じmodeでconfirm、所有・利用中・期限・再照合の検査を維持。管理解除の結果が不確かな場合にrecordRemovedを表示しない。
6. Keyboard：監視状態・count・saturated、beginのgeneration、endのtoken・ended、既存lease期限、フォーカス・失効判定を維持。captureの競合・期限切れ・設定変更は現行の複合区分を使用。登録確定の翻訳と保存を分離する。

#### 互換性と検査

既存要求、HTTPステータス、成功判定、既存フィールドと値、保存形式、midi_v6、keyboard_v1を変更しない。追加項目は既存オブジェクトの兄弟フィールドだけ。保存対象config/applied内部、要求、ログ・トレイへ入れない。新旧組合せで、追加項目を除いたJSONの値・型・配列順・null、HTTP、操作結果を同じ入力で比較。旧WebUIの未知フィールド許容を確認。拒否が見つかれば必須互換未達として停止し契約の再判断を求める。任意追加の不足・未知値は診断の概要と既存原文を表示し、成功、許可、再送の根拠にしない。

## 従前の承認内容（以下の版・工程状況は改訂前の記録）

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

5-Fは構成・本文・例・取得条件、5-Gで最終画像と数値を照合、5-Hで日英差分確認。D08の最終HEADは両版を生成した製品ビルド元を指す。タグ前の文書更新も原則として新たな対象HEADから両版を生成し直す。

例外は1.0.0のH6-Dで人間が承認した管理文書反映だけとする。製品ビルド元 `fd3fe40312c631640fe72cb080be78fc54ba5804` を固定し、その直後の単一コミットで `docs/phase5-technical-design.md`、`docs/phase5-development-plan.md`、`docs/phase5-verification-plan.md` の承認済み本文だけを変更した場合、リポジトリの文書反映後HEADを別記できる。親、変更パス・モード・内容、全対象外ファイルとビルド・梱包入力の不変、両exe・ZIPと全収録物のハッシュ一致を確認する。証明できなければ例外を使わず停止する。

文書反映後HEADをビルド元として表示しない。既存台帳・埋込HEAD・配布物を変更しない。新規生成時のclean HEAD、梱包時のHEAD一致と安全検査は常に適用する。タグ対象・公開は別承認とする。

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

## Action Chain共有

### D1 ネイティブ形式

[全フィールド・上限・正規化条件](chain-file-v1.md)を参照。UTF-8の単一オブジェクトでformat、format_version、product_version、root_chain_id、chains、midi_outputsの6項目を要求する。形式版1、設定Schema 1、製品1.1.0は独立。例：[単独](examples/simple.chainhub.json)、[依存・出力・変換](examples/show.chainhub.json)。[異常例の期待値](phase5-verification-plan.md#異常例の期待値)も参照。

### D2 エクスポート

`chain-file.js` は選択中の定義を起点に、編集中のLoopを含むCallを発見順にMapで追跡する。反復展開せず定義を各1回だけ複製し、全Call位置を残す。ID重複や欠落参照は拒否する。出力登録から個別枠に移すのは表示名だけ。既定は記号のまま。`config.js` でChain単位に保存形へ変換し、検査後の同じ応答から確認画面とBlobを作る。ファイル名は制御・禁止文字を置換し、末尾の空白とドットを処理、サロゲート対を保って80 UTF-16単位に制限し、空・予約名を回避する。確定時だけ一時URLを発行し、引渡し後1秒またはpagehideで解放する。

### D3 認証付き検査

選択1件のサイズを確認し、1回だけバイト列を読む。入出力共通で同一PC・同一オリジン、Bearer認証、既存Host・CSP制御下の `POST /api/chain-file/inspect` へ送る。本文はファイル本体、Content-Typeはapplication/json、Content-Encoding不可。パス指定・外部取得・設定適用なし。

本文を読む前に専用2枠の一つを取得し、受信合計3秒、宣言長と実受信量は各524,288 bytesまで。切断しても検査中の枠はblocking worker退出まで保持する。クライアントの打切りは12秒。常駐の監視処理や依存追加なし。

RustでUTF-8と資源上限、展開後の重複キーを先に検査し、形式・版を識別する。元の数値トークンを使って既存Action型へ変換、全定義の到達性・枠の使用・参照種別を検査する。実機の代わりに検査専用の出力定義を構成して既存の設定検証を利用する。設定・端点・資格情報を取得しない。成功200は正規化したJSONのみ。400は構文・形式等、408受信期限、413入力または正規化後超過、415媒体、422項目・意味、503満枠、500内部失敗。検査エラーにはerror、code、pathを返し、未知キー・本文を反射しない。

### D4 受け手での追加

成功応答だけを編集形へ変換し、再符号化して型・値・順序・負ゼロ・大きなindexを比較する。未信頼文字列はエスケープし制御文字は可視化する。既存名・元名・決定済みの名前を予約し、前後空白を除き大小文字を区別して連番を決める。連番後も16,384 bytesまで。MIDIの枠は未選択から始め、登録済み出力か既定を明示選択する。出力解決と全OSC Overrideの確認を追加直前にも検査する。

既存ID、未解決参照、ファイル内IDを予約し `crypto.randomUUID()` で各16回まで試行。全新規IDを先に決めて群内のCallとMIDI割当を再構築する。結合後のvalidate本文相当は2 MiBまで。秘密は操作意図で計量し、実際の保存要求には別途通常の制限がかかる。操作・編集番号、編集中の内容、選択、基準世代・状態を再照合し、取消時は中断して古い応答を捨てる。配列と選択を同期更新し、描画失敗時は旧DOMと編集状態を復元。別タブとの競合保護は通常の保存処理に従う。

### D5 拡張境界

ファイル入出力、形式判定と解釈、共通検査、環境解決と追加を分離する。ChainPad変換の仕様・実装は含まない。

## ChainHub 1.2.0 Keyboard出力追補

### T1・T2 送信・所有


`config/key_output.rs` はDown/Up/Tap/Consumer/ReleaseAllと変換を定義。`keyboard/output.rs` のLedgerが主キー6枠と修飾の和集合を計算。Stampは設定世代、Engine全体で一意な起点serial（Chain IDはEngineのTicket側で保持）、出力epoch、要求番号、保持番号。Engineは最後に要求したDownの保持番号をUsage別に携帯する。明示UpはWorkerの直列順に解決し、過去に同じキーを取得した実行のUpは番号一致が条件。Tapの期限はDown受理後、解除後に一度だけ後続へ進む。Loop/Callのフレーム変更では所有を移さない。正常時は完了済みへ移し、途中エラーはKeyGuard破棄で所有分だけ回収。Restartは回収応答を待つ。

**C-J01（人間承認）**：Action `StopAllChains` は他の実行を止め、完了済みと発行元を含む全自製保持の回収・再同期成功後だけ発行元を続行。トレイStop All Chainsは全停止・全解除。B-R02のRelease Allと手動解除は実行を取り消さず、後続による再保持がある。Action表示だけ Stop Other Chains／他のChainを停止。`stop_all_chains`・設定・交換JSONは維持。

### T3・T4

`output/queue.rs` は単一Workerで通常待ち32件、制御要求を優先。完了は要求別1枠。通知・最短Tap期限で起床。`driver.rs` は前面・HKL・非同期状態・既存フックの重複通知・失効を検査。単件SendInputの成功分だけ記録、主キーを先に回収。Up失敗は最大3試行（初回、20ms後、さらに80ms後）。受理後は再送せず非押下を確認。利用不可、競合、停滞、残存時は閉鎖。500msは制御期限で、Windows APIの中断や厳密な実時間上限を保証しない。旧Workerを置き換えて再送しない。API確認とアプリ反応は別。

`coordination.rs` で受付を閉じ、出力世代を進め、回収結果を確認後に入力同期を依頼。旧UPDATEで出力稼働中の状態を再取得しない。既存Workerのセッション通知を共用し、出力だけならフックを付けない。入力時は注入フラグとプロセス共通タグの両方が一致するイベントだけ無視。認証ではない。通常キューと無関係に停止可能。切替は候補検証後・rebind前に回収。失敗時は送信待ちを失効、旧保持の再Downなし。保存済みと適用中の差をDで表示する。切替処理には同期的な応答待ちがあり、通常のTap待ちとは異なる。終了は共有の期限を使う。

### T5 直接登録・T6 Trial

保持・処理中・解除未確認・再同期中の直接登録を拒否。単一lease中は通常出力を閉じ、終了・取消・30秒期限で再同期。TrialはQueryInterruptTimeで外部受付を判定し、単発期限と終了時の再判定を併用。満了時は完了済みだけを回収し、実行中の共有修飾は残す。Fullに満了処理なし。

### T7 設定・復旧・UI・交換



Schema 1。keyboardは旧Trigger用、keyboard_output.enabledは出力専用。省略時Off。ディスクへfalseは書かない。RawValueから操作ごとの必須欄を一度だけ取り、余剰を拒否。KeyAction::validと既存の実行時検査を併用。07の102件、0Cの7件のみ。F12等8件保留、Power・KP=非対応。49/50の同じSCの制約を維持。無許可では出力Workerを起動せず通常送信エラーでそのルートを終了。保持のない全解除は送信不要。

編集APIはmidi_v6を維持。X-ChainHub-Keyboardは省略・keyboard_v1（従来入力）・keyboard_v2（入出力）を区別し、未知・多重は拒否。v2は両欄を明示、応答能力と形状を検査。旧能力では保存済み、適用中、更新候補の新要素を保護。専用の名前付きES module importで旧画面との混在を制限。旧サーバーの未知能力拒否は既存実装の静的確認。競合、OBS秘密、MIDI選択は既存経路。旧非適用保存も制限。内部Loopback再適用は一致済み設定を保持する既存経路。

`applyNotices` と `prepare_for` は候補Onかつ保存済み・適用中が両方Onと確定できないときだけ明示確認を要求。WebUIはbase・候補・秘密操作の意図を固定し、確定時に再照合。confirm_keyboard は認証済み要求の申告で、直接編集・トレイReloadは同意UIを通らない。Settingsは差異と解除未確認時にだけ補足表示。

旧互換→非互換保存前にconfig.pre-keyboard.&lt;revision&gt;.bakへ排他的作成・同期・内容と保護の照合。既存同名は同保護・同内容の場合のみ再利用。pre-4.1と併用。衝突・検査失敗時は原本更新なし。保存後の適用失敗は保存済みを明示、旧適用世代を区別する。旧保持を再生成しない。最終照合から置換までの外部競合窓は残る。

#### C-R02 / C-R03

単件SendInput。Driverを所有するPumpをunwind境界の外に置き、panic時は通常受付閉鎖・未処理要求失効、受理済みの送信表だけを対象とした限度付き回収。回収中のpanicも捕捉。自動回収だけでは再開せず、同じWorkerで解除・再同期を再試行。通常失敗、前面変更、timeout、worker_panic、release_unconfirmedを区別。Up受理後の盲目的な再送なし。強制終了、abort、OS異常、APIが戻らない場合に回収を保証しない。プロセスを跨ぐ推測復元なし。

SettingsとトレイのRelease All Keysは同一のKeyboard::release。認証されたPOST /api/keyboard/releaseは空オブジェクト限定、202は受付。通常ジョブ32件と別の解除枠を持ち、重複は進行中処理に合流。通常の手動解除は実行を停止しない。閉鎖時は再同期を伴う。状態はidle/releasing/released/unconfirmed。詳細に世代、直近の要求・実行番号、直近の失敗、Up試行累計、最後に確認した未解除数を表示。主キー保持数と修飾を含む送信表は異なる。状態は取得時点の値。外部入力履歴・ウィンドウタイトル・文字列の記録や任意入力APIはない。

直接登録はlease取得後の受付開始操作、対応Down/Upと明示確定を要求。repeat・開始前・信頼されないDOM入力を除外する。

表示言語と配列は認証済み `/api/ui/language` と `ui-preferences.json` で管理。etagと片方の選択だけを送り、他方を保持する。配列のみならlanguage:null。選択は設定適用不要で、別タブは再読込。Cookieなし。保存失敗・競合を表示し、自動上書きしない。



`chainhub.action-chains`、product_versionと形式版の分離、6キー、`.chainhub.json`、CIO-01～10を継承。`src/webui/chain-file.js`の起点から到達する全Loop/Callをたどる処理でフラグを集計。**非到達の別Chainや許可設定だけではv2にしない。** 1件でもKeyboard（全解除を含む）なら整数2、なければ整数1。取込時はv1＋Keyboard、v2＋Keyboardなし、未知版を非正規として全体拒否。`chain_file.rs`の読取・正規化応答とJS checkedModelの版・内容一致、往復精度を同時に変更。1.1.1はv2を拒否。v1の旧7種と値変換は不変。

[交換形式](chain-file-v1.md)の各上限をv2へ継承。入力・正規化各524288 bytes、深さ48、65536値、文字列16384 UTF-8 bytes、128 Chains、16 MIDI枠、全2048 Actions、Loop 8、Call 16辺、追加後検証要求2 MiB。認証付きinspectの専用2枠・受信合計3秒、形式確定前の有界検査を維持。重複・未知・孤立・循環・不足・精度喪失は追加0件。

確認画面は定義内のKeyboard件数（実行回数ではない）、操作、長時間・明示Down・Win・全解除、前面操作、現在の許可状態を表示。確認チェック、MIDI明示再割当、OSC Override確認をすべて満たすまで追加不可。共有内容にTrigger、許可、設定、認証情報を含めない。IDを全再採番し群内だけでCall再接続、同名連番、既存に上書きなし。世代・ドラフト変更・取消・遅延応答は全破棄。追加後も通常保存まで実行しない。
