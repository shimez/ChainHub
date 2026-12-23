<img src="assets/brand/chainhub-1024.png" width="88" alt="Ch">

# ChainHub

[English](README.md) · [はじめに](distribution/Quick-Start.ja.md) · [利用ガイド](docs/user-guide.ja.md) · [変更履歴](CHANGELOG.md)

**ひとつの入力で、一連の操作を実行。**

ChainHubは、Windowsの通知領域に常駐する軽量なマクロツールです。OSC、MIDI、キーボードの入力をきっかけに、OSC送信、MIDI送信、キーボード操作、OBS制御を組み合わせて実行できます。同じPCのブラウザーで設定し、作ったAction ChainをJSONで共有できます。

**[BOOTHでChainHubを入手する](https://shimez.booth.pm/items/9451683)** · ビルド済みのTrial Editionは無料、Full Editionは有料です。[公開ソースからFull Editionを自分でビルド](#ソースコードからのビルド)することもできます。

## どんなことができる？

| きっかけ | 操作の例 |
|---|---|
| MIDIパッドを押す | OBSのシーンを切り替え、MIDIで音色を変更。別のパッドには別のマクロを割り当てられます。 |
| OSCデバイスのボタンを押す | 前面のアプリにショートカットを送信。アプリを切り替えると送信先も変わります。 |
| ホットキーを押す | VRChatにOSCでアバターのパラメーターを送り、少し待ってOBSのシーンを切り替えます。 |

各例では、使用する機器やアプリの設定が必要です。OSCアドレスや合成キー入力への対応は、アバターやアプリによって異なります。

## 主な特徴

![OSC・Keyboard・MIDI入力からTriggerを経てAction Chainを起動。出力はOSC・OBS・Keyboard・MIDI。MIDI転送は別経路](docs/assets/flow.svg)

- **TriggersとAction Chain** — 「いつ起動するか」と「何をするか」を分けて設定します。複数のボタンから同じ手順を使えます。
- **順序と繰り返し** — Waitで待ち、Loopで繰り返し、Call Chainで共通の処理を呼び出します。入力値の変換にも対応します。
- **OSC・MIDI・OBS** — OSCの送信、MIDI機器の操作、OBS WebSocketによるシーン切替や音量調整を組み合わせられます。
- **[VRChat用OSC Addressカタログ](docs/user-guide.ja.md#54-vrchat用osc-addressカタログ)** — アドレスを覚えていなくても、11カテゴリ・112件の候補から目的の操作を検索・選択してOSC Actionを設定できます。
- **[キーボード出力](docs/user-guide.ja.md#45-キーボード出力)** — キーの押下・保持・解除、音量や再生の操作に対応します。初期状態は無効です。起動元と入力先を確認してから許可してください。
- **[Action Chainの共有](docs/user-guide.ja.md#37-action-chainを共有する)** — 呼び出し先もまとめて書き出し、別のPCや別のEditionで再利用できます。
- **MIDI Pass Through** — Chainの実行とは独立に、対応メッセージをすべて転送するFullと、有効なMIDI Triggerに一致するものを除くFilteredを選べます。

## はじめに

1. Windows 11（x64）で、[Microsoft Visual C++ 再頒布可能パッケージ v14（最新版・x64）](https://aka.ms/vc14/vc_redist.x64.exe)を用意します。対応版が導入済みなら再インストールは不要です。
2. [BOOTH](https://shimez.booth.pm/items/9451683)から選んだEditionのZIP全体を展開し、`chainhub.exe` を起動します。1.2.0の実行ファイルは未署名です。
3. Windowsの通知領域でChainHubを右クリックし、**Open WebUI** を選びます。表示言語は日本語と英語から選べます。
4. [はじめに（Quick Start）](distribution/Quick-Start.ja.md)の15秒タイマーで動作を確認します。機器やキーボード出力の許可は不要です。

仮想MIDIポートの作成・削除には、対応するWindows MIDI Servicesと[Windows MIDI Services Tools](https://github.com/microsoft/MIDI/releases)が必要です。通常の入出力にToolsは不要です。

**TrialとFullの違い**：Trialは起動から60分後にTriggerからの新規起動を制限します。実行中のChain、MIDI転送、編集・保存・共有は継続でき、再起動で時間がリセットされます。Fullに時間制限はありません。どちらもオンライン認証不要です。同じWindowsユーザーで設定を共有するため、切替時は使用中の版を終了してください。

## ブラウザーでキー操作を設定する

![Keyboard ActionでF13を50 ms押して離す例](docs/assets/1.2.0/keyboard-ja.png)

「キーを押して離す」なら、指定した時間が経ってキーを離してから次の操作に進みます。JIS／ASCIIは表示だけを切り替えます。例のF13に対応するかはアプリによって異なります。[出力の許可と緊急解除](docs/user-guide.ja.md#45-キーボード出力)

## 作った手順を共有する

![Fadeの編集画面。左下にインポート、右上にエクスポート](docs/assets/1.1.0/buttons-ja.png)

例えば、配信開始の手順と、そこから呼び出す照明の手順を仲間に渡せます。**エクスポート** は未保存の編集も含めて `.chainhub.json` にまとめます。共有前に名前や送信先を確認してください。

受け手は **インポート** でMIDI出力を割り当て直し、OSCの宛先、OBS操作、送信キーを確認します。追加されるのは独立した未保存のコピーです。Triggerやキーボード出力の許可は引き継ぎません。[図解付きの手順](docs/user-guide.ja.md#37-action-chainを共有する)

## 実行ファイルのサイズと待機時のメモリ使用量

1.2.0の実行ファイル `chainhub.exe` は、Full Edition・Trial Editionともに約5.7 MiBです。

1.2.0開発中のFull Editionで、キーボード出力を有効にした待機時のPrivate Bytesは約2.43 MiB、Working Setは約16.05 MiBでした。単一PCでWebUIを開かず、ローカルOSCのみ、OBS・MIDI無効、Triggerなしで約30秒観測した区間末の値です。配布版の性能や長期安定性を保証する値ではありません。[測定条件と過去の記録](docs/measurements.ja.md)


## ドキュメント

- [はじめに（Quick Start）](distribution/Quick-Start.ja.md)
- [利用ガイド](docs/user-guide.ja.md)
- [キーボード出力の対応キー](docs/keyboard-keys.ja.md)
- [Action ChainのJSON交換形式 v1・v2](docs/chain-file-v1.md)
- [変更履歴](CHANGELOG.md)

## ソースコードからのビルド

必要な環境：

- Git
- Rust stable（x64 MSVC）
- Visual Studio C++ Build Tools
- Windows SDK
- PowerShell 7.2以降

作業ツリーに未追跡ファイルを含む変更がない状態で、リポジトリのルートから実行します。

```powershell
./scripts/build-editions.ps1
```

`target/editions/` 以下にFull EditionとTrial Editionのビルド結果が生成されます。

## ライセンス

ChainHubの自作部分は[MIT License](LICENSE)です。GitHubで公開しているソースコードから、Full Editionを購入せずに自分でビルドできます。

使用している外部ライブラリ、アイコン、カタログデータなどのライセンスについては、[第三者ライセンス表示](THIRD-PARTY-NOTICES.md)を参照してください。

### Phase 4の測定結果

[Phase 4の旧測定記録](docs/measurements.ja.md#phase-4の測定結果)
