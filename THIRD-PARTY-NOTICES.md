# ChainHub — third-party notices / 第三者の権利表示

Copyright (c) 2026 shimez and contributors. The [MIT license](LICENSE) covers original ChainHub code, documentation, diagrams, the supplied Ch artwork and its derivatives. It does not relicense the components below. These notices apply to both Trial and Full; retain this document and the `licenses/` directory together.

本体の自作部分・文書・構成図・正式Ch原案と派生素材はMITです。外部由来の部分には以下の条件が適用されます。両Editionとも本文と `licenses/` を一緒に保管してください。英語の原文に対し、本書の要約は追加制限を課すものではありません。

## OSC address picker / OSC入力補助

- **ChainPad**, Copyright (c) 2026 shimez and contributors. [Source at 8227229](https://github.com/shimez/ChainPad/tree/8227229708d455db2f222efabcc7d11285ba97bf/web) · [MIT text](licenses/ChainPad.txt). Selection code and 87 single-argument entries were adapted for `src/webui/osc-picker.js` and `src/webui/osc-catalog.js`. The code license is distinct from the content license.
- **“OSC”, VRChat Wiki contributors**, [revision 71908](https://wiki.vrchat.com/index.php?title=OSC&oldid=71908) · [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) · [legal code](https://creativecommons.org/licenses/by-sa/4.0/legalcode). Wiki-derived descriptions and adapted catalog data, including those carried through ChainPad, remain under CC BY-SA 4.0. They were summarized, translated into Japanese and reorganized. Button explanations were rewritten as values and sequences. ChainHub added 25 multi-argument entries, including chat and tracking, with reference to the Wiki and [VRChat OSC documentation](https://docs.vrchat.com/docs/osc-as-input-controller).
- 再利用時はWiki由来の翻案データに原典・著作者・変更内容・ライセンスへのリンクを残し、変更を明示してください。翻案を共有する場合は同じ条件で提供し、追加の法的・技術的制限を課さないでください。これはWiki由来データに関する表示で、アプリ全体や独立したコードのライセンス変更ではありません。

The [CC BY-SA 4.0 legal text](licenses/CC-BY-SA-4.0.txt) accompanies the catalog attribution.

## Rust dependencies / Rust依存関係

[Version and license index / 版別索引](licenses/crates.md) · [Original texts / 原文集](licenses/crates.txt) · [Additional source credits / ソース中の表示](licenses/source-credits.txt)

The index includes build tools conservatively. No third-party crate source was patched for these builds. Where offered we select MIT, retaining the upstream choices and any additional terms. In particular:

| Component | Notices and conditions |
|---|---|
| `matchit` | MIT **and** BSD-3-Clause, including `LICENSE.httprouter`. Retain the disclaimer and non-endorsement clause. |
| `sync_wrapper` | Apache-2.0; Copyright 2020 Actyx AG. Keep attribution and applicable notices and identify changes to modified files. |
| `unicode-ident` | MIT plus Unicode-3.0 data notice. |
| `atomic-waker` | Retain `LICENSE-THIRD-PARTY` in addition to the package license. |
| `rand`, `rand_core`, `memchr` | Retain the additional COPYRIGHT or COPYING files in the collection. |
| `axum`, `uuid`, `tower` | Source credits include embedded MIT notices and the Finagle attribution (Copyright 2017, Twitter Inc., [Apache-2.0](licenses/rust/Apache-2.0.txt)). Some code is feature- or platform-specific. |

## Rust standard library / Rust標準ライブラリ

The Rust Project Developers and other contributors. Reference toolchain: [Rust 1.97.1](https://github.com/rust-lang/rust/tree/8bab26f4f68e0e26f0bb7960be334d5b520ea452). See the toolchain's [library copyright and dependency notices](licenses/rust/COPYRIGHT-library.html). The standard library generally offers [MIT](licenses/rust/MIT.txt) or [Apache-2.0](licenses/rust/Apache-2.0.txt). Retain the individual terms in that inventory, including [BSD-2-Clause](licenses/rust/BSD-2-Clause.txt), [Unicode-3.0](licenses/rust/Unicode-3.0.txt), [LLVM exception](licenses/rust/LLVM-exception.txt) and [NCSA](licenses/rust/NCSA.txt) where applicable. This library-wide inventory is not a claim that every listed platform or package is linked.

## Microsoft and external applications / 外部環境

The Microsoft toolchain and Windows SDK are not under ChainHub's MIT license. The executable uses dynamic CRT linkage; startup code linked into an executable is distinct from separately installed runtime files. See the [Visual Studio terms](https://visualstudio.microsoft.com/license-terms/vs2026-ga-community/), [redistribution list](https://learn.microsoft.com/en-us/visualstudio/releases/2026/redistribution) and [Windows SDK list](https://learn.microsoft.com/en-us/legal/windows-sdk/redist). These references are not a grant of executable redistribution rights.

利用者が別途導入する [Visual C++ Redistributable](https://learn.microsoft.com/ja-jp/cpp/windows/latest-supported-vc-redist) と、任意の [Windows MIDI Services Tools](https://github.com/microsoft/MIDI/releases) は各提供元の条件に従います。インストーラー、VCランタイムDLL、`midi.exe`、Tools付属の `Windows.Devices.Midi2.dll` は同梱しません。OBS Studio、VRChat等は接続先・利用例であり、同梱や各社による推奨を意味しません。

## Lucide Icons 0.544.0

Source: https://github.com/lucide-icons/lucide/tree/ec567e59fc3be92f82bbb4724d6db4a7992a9f4d

ISC License; MIT License for portions derived from Feather.
Copyright (c) for portions of Lucide are held by Cole Bemis 2013-2023 as part of Feather (MIT). All other copyright (c) for Lucide are held by Lucide Contributors 2025.
Copyright (c) 2013-2023 Cole Bemis

The WebUI uses inline SVG icons with display size and color styling.
Tray menu images are rasterized derivatives of the SVGs for light and dark backgrounds.
WebUIではSVGを埋め込み、表示寸法と色を指定しています。トレイメニューには明暗背景用に描画した派生画像を使用しています。

Full copyright, permission and warranty notices / 著作権表示・許諾文・免責条項の全文：
[licenses/Lucide-LICENSE.txt](licenses/Lucide-LICENSE.txt)
