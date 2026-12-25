# ChainHub — はじめに

[English](Quick-Start.md) · [利用ガイド（オンライン）](https://github.com/shimez/ChainHub/blob/main/docs/user-guide.ja.md)

手順1～7ではホットキーで15秒間待機するAction Chainを起動します。外部機器やキーボード出力の許可は不要です。更新する場合は先に手順11を確認してください。

まだ `chainhub.exe` がない場合は、[GitHubの製品概要](https://github.com/shimez/ChainHub/blob/main/README.ja.md)で自己ビルドとビルド済み製品の入手方法を確認できます。

## 1. 動作環境・事前準備

- Windows 11（64ビット・x64）
- Microsoft Visual C++ 再頒布可能パッケージ v14（最新版・x64）

ChainHubを起動する前に、以下のファイルをダウンロードしてインストールしてください。

**[vc_redist.x64.exe（Microsoft公式ダウンロード）](https://aka.ms/vc14/vc_redist.x64.exe)**

ChainHubにはx64版が必要です。x86版・ARM64版を追加でインストールする必要はありません。

すでに対応するバージョンがインストールされている場合は、この手順を省略できます。

インストール時に管理者権限を求められる場合がありますが、ChainHub自体は通常のユーザー権限で使用できます。

ランタイムが不足しているか古い場合、ChainHubが起動できないことがあります。

Windows MIDI Services Toolsは仮想MIDIポートの管理にのみ必要で、通常の使用には不要です。

配布版1.3.0の `chainhub.exe` は未署名です。入手元を確認してから起動してください。

## 2. ChainHubを起動する

1. 自分でビルドした場合は使用するEditionの出力フォルダーを開きます。配布ZIPを使う場合は全体を展開し、そのフォルダーを開きます。
2. `chainhub.exe` をダブルクリックします。
3. Windowsの通知領域にChainHubのアイコンが表示されます。
4. ChainHubアイコンを右クリックし、**Open WebUI** を選択します。

ブラウザーでChainHubの設定画面が開きます。

通知領域にアイコンが見当たらない場合は、隠れているアイコンも確認してください。

## 3. 表示言語を選択する

WebUI右上の地球儀アイコンから、日本語と英語を切り替えられます。

表示言語と手動で選んだキーの表示配列は再起動後も維持され、同じWindowsユーザーの両Editionと各ブラウザーで共有されます。

以下の操作手順は日本語表示を前提としています。

## 4. 最初のAction Chainを作成する

まずは、外部機器や他のアプリケーションを使用せず、15秒間待機するAction Chainを作成してみましょう。

1. **Action Chains** タブを開きます。
2. **Action Chainを追加** を押します。
3. Chain名を `Pause` にします。
4. **Actionを追加** を押し、**Wait** を選択します。
5. 待機時間に `15000` を入力します。
6. 15秒と表示されることを確認し、**編集完了** を押します。

これで15秒間待機するAction Chainが作成されました。

Action Chainには、複数のActionを組み合わせることもできます。

## 5. Keyboard Triggerを登録する

作成したAction Chainをキーボードから起動できるようにします。

1. **Triggers** タブを開きます。
2. **Triggerを追加** を押します。
3. Trigger名を `Test` にします。
4. Trigger種別で **Keyboard** を選択します。
5. 主キーを `F8` に設定し、`Ctrl` と `Shift` にチェックを入れます。
6. 実行先のAction Chainに `Pause` を選択します。
7. **このTriggerを有効にする** にチェックを入れます。

この例では、Ctrl + Shift + F8でAction Chainを起動します。他のアプリにも入力が届きます。競合する場合は別の組み合わせを選んでください。

## 6. 設定を保存・適用する

1. 画面下部の **保存・適用** を押します。
2. 確認画面の内容を確認し、**保存・適用** を実行します。
3. **保存済み・適用済み** と表示されることを確認します。

保存・適用は、すべてのタブの変更内容を反映します。

設定を適用すると、実行中のAction Chainは停止します。

## 7. Action Chainを実行する

他のAction Chainが実行されていない状態で、以下を試してください。

1. Ctrl + Shift + F8を押して離します。
2. 通知領域のChainHubアイコンを右クリックします。
3. **Status Details** を開きます。
4. `active: 1` と表示されていることを確認します。
5. 15秒後にStatus Detailsを開き直し、`active: 0` に戻ったことを確認します。

これで、キーボード入力によってAction Chainが実行されることを確認できました。

このサンプルは待機するだけなので、OSCやMIDIの送信、他のアプリケーションの制御は行いません。

確認が終わったら、テスト用Triggerを無効にして、保存・適用してください。

## 8. 目的に合わせて試す（任意）

以下の3例は個別に試せます。共有やキー送信にVRChatは不要です。

### VRChatにOSCを送る

VRChatを使用している場合は、複数のActionを組み合わせてジャンプ操作を実行してみましょう。

#### 事前準備

- VRChatを起動し、OSCを有効にします。
- ジャンプ可能なワールドに入ります。
- ChainHubのOSC送信先を `127.0.0.1:9000` に設定します（同じPCでVRChatが標準設定の場合）。

#### Action Chainを作成する

1. `VRChat Jump` という名前のAction Chainを作成します。
2. OSC Actionを追加します。
3. OSC Address欄の **一覧から選択** を押します。
4. `Jump` を検索し、`/input/Jump` を選択して反映します。
5. 引数の型をInt32、値を `1` に設定します。
6. Wait Actionを追加し、待機時間を `500` msに設定します。
7. もうひとつOSC Actionを追加し、同じ方法で `/input/Jump` を選択します。
8. 引数の型をInt32、値を `0` に設定します。

最終的に、以下の構成になります。

| 順番 | Action | 設定 |
|---|---|---|
| 1 | OSC | `/input/Jump`・Int32・1 |
| 2 | Wait | 500 ms（0.5秒） |
| 3 | OSC | `/input/Jump`・Int32・0 |

ジャンプボタンを押し、0.5秒待ってから離す操作を再現します。

ChainHubにはVRChat向けのOSC Addressカタログが内蔵されています。「一覧から選択」を使用することで、OSC Addressを覚えていなくても、操作名から検索して設定できます。

#### Triggerを登録する

Keyboard Triggerを追加し、任意のホットキーと `VRChat Jump` を関連付けます。Chainの再実行設定はIgnore（現在の実行を継続）を使用します。

Triggerを有効にして、保存・適用します。

VRChatでホットキーを押し、ジャンプすることを確認してください。

このように、ChainHubでは複数のActionを組み合わせ、ひとつの入力から一連の操作を実行できます。

*補足：実行途中でAction Chainを停止すると、最後の0が送信されない場合があります。その場合は、`/input/Jump` に0を送信して入力状態を解除してください。*

### Action Chainを共有する

作った手順をファイルに保管して、別のPCで再利用したり、他の人に渡したりできます。受け取ったファイルを取り込む場合は手順2から始めます。

1. **Action Chains** でChainを選び、ごみ箱の左の **エクスポート** を押します。名前、OSC送信先、引数を確認してダウンロードします。未保存の編集とLoop内を含むCall Chainの呼び出し先もすべて入ります。
2. **Action Chains** の一覧下で **インポート** を押し、`.chainhub.json` を開きます。MIDI個別出力を割り当て直し、OSCの個別送信先、OBS操作、入力引数を確認します。キー操作がある場合は、内容と現在の出力許可を確認してチェックを入れます。
3. **追加** を押すと、独立したコピーが未保存の状態で追加されます。同名の場合は `(2)` などの連番が付きます。必要に応じてTriggerを設定し、**保存・適用** を押します。

共有ファイルにはTrigger、機器登録、接続設定、認証情報、出力許可は含まれません。HTTP Requestまたは失敗時停止をオフにしたOBSがあればv3（1.3.0以降）、それ以外はKeyboard Actionがあればv2（1.2.0以降）、なければv1です。呼び出し先も対象です。

### アクティブなアプリにキーを送る

1. **Action Chains** で新しいChainを作り、**Actionを追加** から **Keyboard** を選びます。「キーを押して離す」を選び、安全に試せるキーと保持時間（例：50 ms）を指定します。JIS／ASCIIは表示だけを切り替えます。
2. [手順5](#5-keyboard-triggerを登録する)に沿ってTriggerを作成し、実行先に手順1のKeyboard Actionを含むAction Chainを選び、**このTriggerを有効にする** にチェックを入れます。他の起動元も確認してください。OSCの **All Interfaces** ではネットワーク経由でキー操作が実行され得ます。必要がなければ **Local Only** を使います。
3. **Settings → Keyboard** で「キーボード出力を許可する」を選び、**保存・適用** を押します。確認画面でも許可にチェックを入れ、**保存・適用** を押します。初期状態は無効です。許可は再起動後も続くので、以後の編集内容も保存前に確認してください。
4. 入力したいアプリを前面にしてから、設定したTriggerでChainを起動します。「キーを押す」はChain終了後も保持するため、「キーを離す」と組み合わせてください。緊急時はトレイの **Release All Keys** で解除できます。Chainは続行し、再び押すことがあります。

### USB MIDIとHTTP Request

同じPCのVLCを操作する場合や、USB MIDI機器の複数ポートを使う場合は、[利用ガイド](https://github.com/shimez/ChainHub/blob/main/docs/user-guide.ja.md)の6章・11章を参照してください。HTTPは初期状態で無効です。取り込み後は接続先を割り当て、操作内容を確認してから送信を許可します。

## 9. 停止・終了する

ChainHubの通知領域アイコンを右クリックすると、以下の操作ができます。

| メニュー | 機能 |
|---|---|
| Open WebUI | 設定画面を開く |
| Status Details | 動作状態を確認する |
| Release All Keys | ChainHubが保持しているキーを解除する。Chainは続行する |
| Stop All Chains | 実行中のすべてのAction Chainを停止し、保持キーを解除する |
| Exit | ChainHubを終了する |

Actionの **Stop Other Chains** は、他の実行を止めてすべての保持キーを解除し、再同期に成功すると実行元が続行します。実行元も止める場合はトレイの **Stop All Chains** を選びます。

ブラウザーを閉じてもChainHubは動作を続けます。

ChainHubを終了する場合は、必ず通知領域のメニューから **Exit** を選択してください。

## 10. Trial Editionについて

Trial Editionでは、起動から60分間、すべての機能を使用できます。

60分経過すると、Triggerによる新たなAction Chainの起動が制限されます。完了済みのChainが保持していたキーはここで解除されます。実行中のChainに残る保持は、その実行が終わると解除されます。共有・緊急解除も引き続き利用できます。

以下の機能は引き続き利用できます。

- すでに実行中のAction Chain
- MIDI Pass Through
- 設定の編集・保存

スリープ中も経過時間に含まれます。ChainHubを終了して再起動すると、利用時間がリセットされます。

Full Editionには時間制限がありません。

両Editionは同じWindowsユーザーの設定を共有します。切り替えるときは使用中の版を終了してください。設定のインポートやオンライン認証は不要です。

## 11. ChainHubを更新する

HTTP設定、OBSの失敗時停止オフ、USB MIDIの新しいポート識別を使う設定は1.2.1以前で読めません。Keyboard Actionを含む設定や出力を許可した設定は1.1.1以前では読めません。旧版に戻すときはChainHubを終了し、更新前の設定を復元してください。仮想MIDIポートの管理記録は古い控えで上書きしないでください。

1. 通知領域のメニューから **Open Configuration Folder** を選択します。
2. **Exit** を選択してChainHubを終了します。
3. 現在の実行ファイルと設定フォルダーをバックアップします。
4. 別のフォルダーに新しくビルドした `chainhub.exe` を用意するか、新しい配布ZIP全体を展開します。
5. 新しい `chainhub.exe` を起動し、設定や接続状態を確認します。

設定は以下のフォルダーに保存されています。

`%LOCALAPPDATA%\ChainHub`

Windowsのサインイン時に自動起動する設定を使用している場合は、更新後に登録先も確認してください。

旧版への切り戻しや仮想MIDIポートの管理情報の復元については、[利用ガイド](https://github.com/shimez/ChainHub/blob/main/docs/user-guide.ja.md)を参照してください。

---

ライセンス情報は、ソースコードまたは配布ZIP内の `LICENSE`、`THIRD-PARTY-NOTICES.md`、`licenses/` を参照してください。
