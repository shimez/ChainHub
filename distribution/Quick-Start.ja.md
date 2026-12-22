# ChainHub — はじめに

[English](Quick-Start.md)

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

初回正式版の `chainhub.exe` にコード署名はありません。

## 2. ChainHubを起動する

1. ダウンロードしたZIPファイルを任意のフォルダーに展開します。
2. `chainhub.exe` をダブルクリックします。
3. Windowsの通知領域にChainHubのアイコンが表示されます。
4. ChainHubアイコンを右クリックし、**Open WebUI** を選択します。

ブラウザーでChainHubの設定画面が開きます。

通知領域にアイコンが見当たらない場合は、隠れているアイコンも確認してください。

## 3. 表示言語を選択する

WebUI右上の地球儀アイコンから、日本語と英語を切り替えられます。

選択した言語は次回起動時にも使用されます。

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

この例では、Ctrl + Shift + F8でAction Chainを起動します。

ホットキーは他のアプリケーションにも送られます。普段の操作と重複しないキーの組み合わせを使用してください。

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

## 8. VRChatとの連携を試す

VRChatを使用している場合は、複数のActionを組み合わせてジャンプ操作を実行してみましょう。

### 事前準備

- VRChatを起動し、OSCを有効にします。
- ジャンプ可能なワールドに入ります。
- ChainHubのOSC送信先を `127.0.0.1:9000` に設定します（同じPCでVRChatが標準設定の場合）。

### Action Chainを作成する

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

### Triggerを登録する

Keyboard Triggerを追加し、任意のホットキーと `VRChat Jump` を関連付けます。Chainの再実行設定はIgnore（現在の実行を継続）を使用します。

Triggerを有効にして、保存・適用します。

VRChatでホットキーを押し、ジャンプすることを確認してください。

このように、ChainHubでは複数のActionを組み合わせ、ひとつの入力から一連の操作を実行できます。

*補足：実行途中でAction Chainを停止すると、最後の0が送信されない場合があります。その場合は、`/input/Jump` に0を送信して入力状態を解除してください。*

### Full EditionとTrial EditionでChainを共有する

1. **Action Chains** でChainを選び、ごみ箱の左の **エクスポート** を押します。名前、OSC送信先、引数を確認してダウンロードします。未保存の編集とCall Chainの呼び出し先もすべて入ります。
2. 受け手の一覧下で **インポート** を押し、`.chainhub.json` を開きます。MIDI個別出力を割り当て直し、OSCの個別送信先、OBS操作、入力引数を確認します。
3. **追加** を押すと、独立したコピーが未保存の状態で追加されます。同名の場合は `(2)` などの連番が付きます。Trigger、機器登録、接続設定は含まれません。必要に応じてTriggerを設定し、**保存・適用** を押します。

## 9. 停止・終了する

ChainHubの通知領域アイコンを右クリックすると、以下の操作ができます。

| メニュー | 機能 |
|---|---|
| Open WebUI | 設定画面を開く |
| Status Details | 動作状態を確認する |
| Stop All Chains | 実行中のすべてのAction Chainを停止する |
| Exit | ChainHubを終了する |

ブラウザーを閉じてもChainHubは動作を続けます。

ChainHubを終了する場合は、必ず通知領域のメニューから **Exit** を選択してください。

## 10. Trial Editionについて

Trial Editionでは、起動から60分間、すべての機能を使用できます。

60分経過すると、Triggerによる新たなAction Chainの起動が制限されます。

以下の機能は引き続き利用できます。

- すでに実行中のAction Chain
- MIDI Pass Through
- 設定の編集・保存

スリープ中も経過時間に含まれます。ChainHubを終了して再起動すると、利用時間がリセットされます。

Full Editionには時間制限がありません。

Full EditionとTrial Editionは設定を共有できます。オンライン認証は不要です。

## 11. ChainHubを更新する

1. 通知領域のメニューから **Open Configuration Folder** を選択します。
2. **Exit** を選択してChainHubを終了します。
3. 現在の実行ファイルと設定フォルダーをバックアップします。
4. 新しいZIPファイルを別のフォルダーに展開します。
5. 新しい `chainhub.exe` を起動し、設定や接続状態を確認します。

設定は以下のフォルダーに保存されています。

`%LOCALAPPDATA%\ChainHub`

Windowsのサインイン時に自動起動する設定を使用している場合は、更新後に登録先も確認してください。

旧版への切り戻しや仮想MIDIポートの管理情報の復元については、利用ガイドを参照してください。

---

ライセンス情報は、同梱の `LICENSE`、`THIRD-PARTY-NOTICES.md` および `licenses/` フォルダーを参照してください。
