# ChainHub · はじめに

[English](Quick-Start.md)

**Windows 11 x64**。両版とも動的CRTを使います。起動前に、採用MSVCビルドツール（現時点の基準は14.51.36231）と同等以上の [Microsoft Visual C++ Redistributable v14 X64](https://learn.microsoft.com/ja-jp/cpp/windows/latest-supported-vc-redist) が必要です。対応版があれば追加導入は不要です。未導入・旧版ならMicrosoft公式の最新サポート版X64を導入・更新してください。不足時はトレイが出る前に起動できないことがあります。導入時は管理者権限を求められることがありますが、通常利用に昇格や開発環境は不要です。同梱・自動導入はしません。

[Windows MIDI Services Tools](https://github.com/microsoft/MIDI/releases) は標準Loopbackペアの管理にだけ使う任意ツールです。

基本機能はサポート期間内の24H2以降、ペア管理は25H2以降が候補で、最低対応版は未確定です。MIDIはWindows.Devices.Midiで利用可能な端点が必要です。管理にはサービスとツールの機能確認も必要です。

## 15秒のChainを試す

1. ZIP全体を継続して使うフォルダーに展開し、`chainhub.exe` を起動します。通知領域のChを右クリックし、**Open WebUI** を選びます。見当たらなければ隠れているアイコンも確認します。編集画面は同じPCのブラウザーで開きます。
2. **Action Chains → Chainを追加** で名前を `Pause` にします。**Actionを追加 → Wait** で待機時間に `15000` msを入れ、**編集完了** を押します。待つだけで何も送信しません。
3. **Triggers → Triggerを追加** で名前を `Test` にし、**有効** をオンにします。**Trigger種別 → Keyboard** で Ctrl + Shift + F8 を手動指定し、**実行先 → Action Chain** に `Pause` を選びます。前面アプリにも届くので、競合する場合は別の未使用キーに替えます。
4. **Settings → Keyboard → Keyboard Trigger を有効にする** をオンにし、**保存・適用** を押して確認します。全タブが一括で反映され、実行中のChainは停止します。エラーがないことを確認します。
5. 他のChainが動いていない状態で組み合わせを一度押して離し、すぐにトレイの **Status Details** を開きます。`active: 1` を確認し、15秒後に開き直すと `active: 0` に戻ります。途中で止めるには **Stop All Chains**。確認後はテスト用Triggerを無効にし、Keyboardも不要ならオフにして保存・適用します。タブを閉じても常駐します。終了には **Exit** を選びます。

**Trial** は起動から60分間、全機能を使えます。ちょうど60分からOSC・MIDI・Keyboardによる新規起動だけを拒否します。Restart要求でも受付済みの実行は止まりません。MIDI転送・設定編集・保存は継続し、Filteredの一致抑止も有効です。残り時間はWebUIで確認できます。スリープも時間に含み、プロセス再起動でリセットします。受信時ではなく各起点の受付時に判定します。**Full** は無期限です。設定は共通でオンライン認証はありません。

## 手動更新

更新前に **Open Configuration Folder** で場所を開き、**Exit** で終了します。旧exeと `%LOCALAPPDATA%\ChainHub` の控えを一組で安全に保管します。新ZIPは別フォルダーに展開し、一方の版だけを起動して設定と自動起動登録を確認します。戻すときは終了後に対応する旧設定と旧exeを復元します。現行のLoopback管理記録を古い控えで上書きしないでください。

`LICENSE` · `THIRD-PARTY-NOTICES.md` · `licenses/`
