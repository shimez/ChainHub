# Windows 配布用ビルドとパス検査

Windows x64、PowerShell 7.2以降、Git、承認済みRust MSVC・Visual Studio Community・Windows SDKを使う。開発用の通常ビルドと配布用の生成先は分ける。実際の生成、成果物採用、タグ・公開はそれぞれプロジェクトの承認に従う。

## 生成と承認

1. リポジトリ直下で `git status --porcelain=v1 -uall` が空で、`git rev-parse HEAD` が承認された完全HEADと一致することを確認する。`pwsh -NoProfile -File scripts/build-editions.ps1` を実行する。
2. 出力された新規 `target/editions/distribution-dynamic-<GUID>/` で両版の `builds.json` を確認する。片方だけの生成、実行失敗、台帳欠落では次へ進まない。`Full` と `Trial` の各 `x86_64-pc-windows-msvc/release/chainhub.exe` のSHA-256を `Get-FileHash` で再取得し、`sha256` と `privacy.scan.sha256` の両方に照合する。版、HEAD、PE、動的CRT、feature（Fullは空、Trialのみtrial）、ツール・入力のハッシュも確認する。
3. 版別の許可一覧は `scripts/package.ps1` の `$files`。新規入力フォルダーの `Full/` と `Trial/` それぞれに該当exe、`distribution/` のQuick Start日英を直下に、LICENSE・THIRD-PARTY-NOTICES.md・licenses/を原本のまま配置する。計18件ずつ。承認CSVは `Edition,Path,SHA256` 形式で版ごとに18行、Pathは版別ルートからの相対パス（`/` 区切り）。今回の照合済みexe台帳と承認済み文書原本から作る。入力コピーだけを正解にしない。
4. 入力とは別に承認された台帳・CSVのSHA-256、HEAD、版を指定する。出力先は未使用のディレクトリ名。下記の変数は実行前に対象ごとに確定する。

```powershell
./scripts/package.ps1 -InputDirectory $inputRoot -BuildLedger $buildLedger `
  -ApprovalCsv $approvalCsv -LedgerSHA256 $approvedLedgerHash `
  -ApprovalSHA256 $approvedCsvHash -Head $approvedHead -Version $version `
  -OutputDirectory $newOutput
```

5. `packages.json` の `verificationOnly` と `checkedExisting` が両方falseで、各ZIPの `privacy.verified` がtrue、`inspected` が18、`hits` が0であることを確認する。ファイル別の検査対象は `files` のSHA-256で識別する。別領域へ独立展開し、構成、全件の原本一致、実行確認を行う。`-VerificationOnly` は隔離試験専用で、検査を免除しない。`H3-TEST-` 付きZIPを配布しない。

## `chainhub-paths-v1`

`scripts/build-privacy.ps1` を両工程で共用する。ビルド時は `USERPROFILE`、`CARGO_HOME`・`RUSTUP_HOME`（未設定時はプロファイル下の `.cargo`・`.rustup`）、リポジトリ、`target/editions` を絶対パスにし、順に `/chainhub-build/{profile,cargo,rustup,source,output}` へ対応させる。相対指定はリポジトリ基準。ドライブ直下や空のルートは使用しない。Rustの後勝ち規則に従い長いルートを後に置く。

子Cargoの `CARGO_ENCODED_RUSTFLAGS` は既存の `-Ctarget-feature=-crt-static` と `--remap-path-prefix` を文字コード31で連結して設定する。外部から任意のフラグは継承しない。製品ターゲットのCargo fingerprintで実際のフラグを照合する。永続設定、配布バイナリの事後編集は不要。

生成exeと、ZIPから新規展開してハッシュ照合した全ファイルで、同じバイト列のSHA-256と既知パスを検査する。ASCIIを含むUTF-8と開始位置が偶数・奇数のUTF-16LEを読み、区切り文字と大小文字の差を吸収する。既知ルートと別アカウントを含むWindowsのドライブ付き `Users` 配下のパスが対象。ユーザー名単体、一般の著者名、URL、クレジットを削除せず、ライセンスも検査する。未知の秘密、別名・短縮名、任意の符号化や圧縮データ内の文字列は網羅しない。

`builds.json` の `privacy` は方式、ポリシー、検査スクリプトのSHA-256、実フラグ照合済みの真偽、検査対象SHA-256、検出数0とUTC検査時刻を記録する。検査に成功した場合だけ成立する。`arguments` の出力先は `<edition-output>`、ツール識別は `path` から `name`・版・SHA-256に変更。旧台帳は履歴として保管し、項目の追記で再利用しない。手動の一時置換で検査した過去候補にも新契約は遡及しない。

## 失敗時・CI移行時

不一致、検査例外、既知パス検出時は配布を停止する。対象ファイル名と検査段階を記録し、元パスやログの詳細は隔離して確認する。検査を外したりライセンスを改変したりせず、原因と必要な対策を審査に戻す。再生成は新規領域で両版を行う。過去の出力先を使い回さない。

CIではビルド・梱包を同一の信頼できる作業環境で行い、環境依存ルートを確定する。異なるマシンでの再検査では元の独自ルートは復元できない。承認ハッシュは入力と別経路で管理する。検査記録は署名の代替ではない。`cargo.log`、link.rsp、map、fingerprint等には置換前のパスが含まれ得る。生ログや出力ディレクトリ全体を公開せず、外部提示する記録は内容を再確認する。
