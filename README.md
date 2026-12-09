# ChainHub

OSC受信をきっかけにAction Chainを実行することを目指したWindows常駐アプリです。
Phase 0では通知領域での常駐、バージョン表示、終了のみを実装しています。

WindowsのRust開発環境（stable MSVC、Visual C++ビルドツールとWindows SDK）で、
プロジェクト直下から `cargo build --release --locked` を実行します。
`target\release\chainhub.exe` を起動すると、ウィンドウを開かず通知領域に常駐します。
アイコンが見えない場合は、通知領域の隠れているアイコンを表示してください。
アイコンにポインターを合わせると `ChainHub`、右クリックするとバージョンと
`Exit` が表示されます。`Exit` を選ぶと終了します。
