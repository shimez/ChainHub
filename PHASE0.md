# Phase 0 実装・検証報告

**総合判定：PASS（動作検証12項目すべて合格）。** Release exeでの検証とリソース測定を実施し、通知領域の実表示・操作4項目はユーザーが確認した。

## A. 開発環境

Windows 11 Home x64、26H2、ビルド 26300.10075。rustc / Cargo はともに 1.97.1、
Git は 2.49.0.windows.1。インストール済み・使用中のツールチェーンは
`stable-x86_64-pc-windows-msvc`、ターゲットは `x86_64-pc-windows-msvc`。
既存環境を使い、追加ツールのインストールやWindows設定変更は行っていない。
Cargoによるプロジェクト依存の解決とビルドは実施した。

## B. 実装

- `src/main.rs`：Windows GUIサブシステムの実行ファイル。非表示のトップレベルウィンドウで
  通知を受け、`Shell_NotifyIconW` でOS標準アイコンとツールチップを登録する。
  Explorerの `TaskbarCreated` 通知時は再登録を試みる。
- `GetMessageW` でメッセージ到着まで待機する。アプリ独自のスレッド、タイマー、
  ポーリング、非同期ランタイム、外部通信は使用しない。
- 右クリック通知ごとにネイティブメニューを作成・破棄する。名称と
  `env!("CARGO_PKG_VERSION")` に基づくバージョンを表示する。
  Exit選択時はウィンドウを破棄し、`WM_DESTROY` でアイコンの削除と
  `PostQuitMessage` を行い、イベントループを終了する。
- `Local\ChainHub.Instance` というセッションローカルの名前付きミューテックスを
  起動時に作成する。既存なら後発プロセスはそのまま正常終了する。
  先発プロセスは常駐終了までハンドルを保持する。
- `Cargo.toml`：パッケージと機能指定。直接依存は `windows-sys` 0.61.2のみ。
  Windows APIの型・関数定義を再利用し、GUIフレームワークや手書きのABI定義を避けた。
  `Cargo.lock` は間接依存 `windows-link` 0.2.1を含む。独自アイコンファイルは不要。
- `README.md`：ビルド・起動・終了方法。`.gitignore`：`/target/` を除外。
  `PHASE0.md`：本報告。

## C. 検証

| コマンド | 結果 |
|---|---|
| `cargo fmt --check` | PASS |
| `cargo clippy --all-targets -- -D warnings` | PASS |
| `cargo test` | 正常終了、実行0件 |
| `cargo build --release` | PASS |

Windowsの対話セッションでRelease exeを起動し、プロセスとWin32 APIで確認した。

| ID | 判定 | 根拠・未確認点 |
|---|---|---|
| P0-01 起動 | PASS | exeから起動し、プロセスとその所有ウィンドウを確認。 |
| P0-02 トレイ | PASS | `Shell_NotifyIconGetRect` 成功。通知領域のアイコン表示をユーザーが確認。 |
| P0-03 コンソール | PASS | exeのPE Subsystemは2（Windows GUI）。コンソールを確保する処理はない。 |
| P0-04 メインウィンドウ | PASS | 常駐中の `MainWindowHandle` は0、所有する通知用ウィンドウの `IsWindowVisible` は偽。 |
| P0-05 ツールチップ | PASS | ホバー時に `ChainHub` と表示されることをユーザーが確認。 |
| P0-06 右クリック | PASS | アイコンを直接右クリックしてメニューが開くことをユーザーが確認。 |
| P0-07 バージョン | PASS | 実メニューから `ChainHub`、`Version 0.1.0`、`Exit` を読み取り、Cargoの値と照合。 |
| P0-08 多重起動 | PASS | 先発の常駐中に起動した後発は3秒の待機期限内に終了、コード0。 |
| P0-09 先発の継続 | PASS | 先発PIDは維持され、その後もメニュー通知に応答した。 |
| P0-10 Exit | PASS | 別試行で実ポップアップのExit項目をクリックし、プロセス終了コード0、所有ウィンドウの消滅を確認。 |
| P0-11 終了後 | PASS | プロセスの終了を確認。Exit選択後にアイコンが残らないことをユーザーが確認。 |
| P0-12 再起動 | PASS | 正常終了後、別PIDで同じexeを起動。新しい所有ウィンドウとアイコン座標照会の成功を確認。 |

## D. Releaseベースライン

`target\release\chainhub.exe` は **133,120 bytes（130 KiB）**。
同一Windowsセッション（論理プロセッサ8）で起動後5秒待ち、後発プロセスの終了後、
メニューを開かず約30.10秒間観測した。PowerShellから `System.Diagnostics.Process`
を約5秒ごとにRefreshして6回採取。WSは `WorkingSet64`、Privateは
`PrivateMemorySize64`、スレッドはプロセス全体の `Threads.Count`。

| 観測開始から | Working Set (bytes) | Private Bytes | スレッド |
|---|---:|---:|---:|
| 約5、10、15、20秒（各回） | 11,227,136 | 1,572,864 | 4 |
| 約25、30秒（各回） | 11,177,984 | 1,478,656 | 1 |

`TotalProcessorTime` の観測開始・終了間の差は **0 ms**。
平均CPU使用率（CPU時間差÷壁時計時間×100、1コアを100%）は計測精度内で **0.00%**。
継続的なCPU負荷は観測されなかった。単一環境・1回の測定であり、合否閾値ではない。

## E–G. 残存事項・成果物・レビュー

レビューで4件のHOLDが解消され、Phase 0のローカルcommitが承認された。
受け入れ項目外のExplorer再起動後の再登録は実環境で未検証。

既存Gitリポジトリの `main` を使用し、既存の `AGENTS.md` は原文のまま初回commitに含める。
Release成果物 `target\release\chainhub.exe` はGit管理対象外。
