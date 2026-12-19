<img src="assets/brand/chainhub-1024.png" width="88" alt="Ch">

# ChainHub

[English](README.md) · [はじめに](distribution/Quick-Start.ja.md) · [利用ガイド](docs/user-guide.ja.md) · [変更履歴](CHANGELOG.md)

**ひとつの入力で、一連の操作を実行。** ChainHubはWindowsの通知領域に常駐します。MIDIパッド、OSCメッセージ、ホットキーから同じAction Chainを呼び出せるので、処理の変更は一か所で済みます。

![OSC, MIDI and Keyboard → Triggers → Action Chain → OSC, OBS and MIDI; independent MIDI Pass Through](docs/assets/flow.svg)

## こんな使い方ができます

- MIDIフェーダーでOBSの音量を調整。CC 7の0～127を−60～0 dBに変換します。
- ホットキーから複数のOSCを送信。Waitを挟むことでタイミングの調整も可能です。
- OSCの合図でMIDIのプログラムを変更。VRChat用OSCとOBSのシーン切替も組み合わせられます。
- 特定の操作だけをChainで処理し、残りは別アプリへ。MIDI Pass ThroughはChainの実行とは独立して動きます。

同じPCのWebUIで手順を並べ、**Loop** で反復し、**Call Chain** で共通処理を呼び出します。実行中の再入力で続行するか、最初からやり直すかも選べます。

![Action Chains · Wait · 1.0.0-dev.1](docs/assets/chains.png)

開発版の実画面です。[利用ガイド](docs/user-guide.ja.md) にはTriggers、Settings、MIDI Devices、Loopbackの画面も掲載しています。

## 導入と設定

**Windows 11 x64**。両版とも動的CRTを使います。起動前に、採用MSVCビルドツール（現時点の基準は14.51.36231）と同等以上の [Microsoft Visual C++ Redistributable v14 X64](https://learn.microsoft.com/ja-jp/cpp/windows/latest-supported-vc-redist) が必要です。対応版があれば追加導入は不要です。未導入・旧版ならMicrosoft公式の最新サポート版X64を導入・更新してください。不足時はトレイが出る前に起動できないことがあります。導入時は管理者権限を求められることがありますが、通常利用に昇格や開発環境は不要です。同梱・自動導入はしません。

[Windows MIDI Services Tools](https://github.com/microsoft/MIDI/releases) は標準Loopbackペアの管理にだけ使う任意ツールです。

基本機能はサポート期間内の24H2以降、ペア管理は25H2以降が候補で、最低対応版は未確定です。MIDIはWindows.Devices.Midiで利用可能な端点が必要です。管理にはサービスとツールの機能確認も必要です。

初回正式版は準備中です。GitHubはソース用で、配布バイナリは掲載しません。入手した版のZIPを展開し、`chainhub.exe` を起動してトレイの **Open WebUI** を選びます。Chainを作り、Triggersで実行先に指定し、**保存・適用** で全タブを反映します。外部機器なしで[15秒のタイマー](distribution/Quick-Start.ja.md)を試せます。

### Trial / Full

**Trial** は起動から60分間、全機能を使えます。ちょうど60分からOSC・MIDI・Keyboardによる新規起動だけを拒否します。Restart要求でも受付済みの実行は止まりません。MIDI転送・設定編集・保存は継続し、Filteredの一致抑止も有効です。残り時間はWebUIで確認できます。スリープも時間に含み、プロセス再起動でリセットします。受信時ではなく各起点の受付時に判定します。**Full** は無期限です。設定は共通でオンライン認証はありません。

### 手動更新

更新前に **Open Configuration Folder** で場所を開き、**Exit** で終了します。旧exeと `%LOCALAPPDATA%\ChainHub` の控えを一組で安全に保管します。新ZIPは別フォルダーに展開し、一方の版だけを起動して設定と自動起動登録を確認します。戻すときは終了後に対応する旧設定と旧exeを復元します。現行のLoopback管理記録を古い控えで上書きしないでください。

## 自己ビルド

Git、Rust stable（x64 MSVC）、Visual Studio C++ツール、Windows SDK、PowerShell 7.2以上を用意し、変更のないチェックアウトのルートで実行します。

```powershell
./scripts/build-editions.ps1
```

`target/editions/` 以下の実行別フォルダーに `builds.json` と両版の出力があります。標準のFullは時間制限なし、Trialは `trial` feature付きです。両方とも上記ランタイムが必要です。

## ライセンスと測定

自作部分は[MIT](LICENSE)です。依存ライブラリとCC BY-SA 4.0の翻案データは[第三者表示](THIRD-PARTY-NOTICES.md)を参照してください。正式版のサイズ・メモリ・CPU・遅延の実測値は未確定です。

### Phase 4の測定結果

以下は旧開発版の記録です。正式版の測定結果ではありません。

<details>
<summary>Phase 4 · MIDI / CPU / Memory</summary>

**MIDI転送（4-G）**：隔離した計測版とWindows標準Loopbackで、代表的なControl Changeを各1,000件測定しました。送信前追加負担は機器間の総遅延ではありません。

| 指標（ms）         |   Full | Filtered不一致 |
| ------------------ | -----: | -------------: |
| 送信前追加負担 P95 | 0.0929 |         0.0747 |
| 送信前追加負担 P99 | 0.1364 |         0.1143 |
| 絶対間隔誤差 P99   | 0.1390 |         0.1768 |

送信前追加負担のP99差は0.0221 msです。意図しない欠落・重複・順序逆転・誤転送・誤抑止・予期しない飽和は各0件で、承認済み性能基準を満たしました。上流のタイミング変動は残り、SysEx途中のReal-Time通知は実機未確認です。通常版の全条件や他のWindows環境での性能を保証する値ではありません。

**常駐資源（4-I）**：通常Release版（3,701,248 bytes）をWindows 11 Home 26H2、Core i7-11370H（4コア／8論理CPU）で測定しました。疑似OBSと専用Loopbackを使い、ChainHubプロセスのみを各約5秒、約1秒間隔で観測した区間末の値です。

| 状態                | Private Bytes（MiB） | Working Set（MiB） |
| ------------------- | -------------------: | -----------------: |
| 基本常駐            |                2.004 |             14.402 |
| OBS接続アイドル     |                2.035 |             12.559 |
| MIDI接続アイドル    |                3.098 |             16.340 |
| OBS・MIDI・OSC共存  |                3.145 |             16.813 |
| WebUI閉鎖・適用後   |                9.438 |             49.148 |
| 代表Chain・転送動作 |                9.348 |             49.121 |
| 負荷終了後          |                9.348 |             49.121 |

代表動作時のCPU使用率は全論理CPUに対する区間平均で0.273%でした。アイドル時にCPU時間の増加は検出されませんでしたが、消費が厳密にゼロという意味ではありません。初回WebUI起動後はタブを閉じても資源使用量が増えた状態が続きました。短時間の観測では継続的な増加は見られず、長時間の安定性は未確認です。

終了指示からプロセス終了までは基本常駐で約18.3 ms、OBS接続で約39.8 ms、MIDI接続で約38.1 ms、WebUI・OBS・MIDI・OSC共存で約48.3 msでした。4条件とも終了コード0で、プロセスの残存はありませんでした。これらは測定条件下の実績で、終了時間の上限ではありません。

</details>
