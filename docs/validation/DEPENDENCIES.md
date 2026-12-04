# #7 依存の確認（2026-11-06）

find-docs の Context7 flow を実行:

```sh
npx ctx7@latest library GPUI 'GPUI Rust macOS dependency setup toolchain git revision'
npx ctx7@latest docs /websites/rs_gpui 'GPUI macOS setup cargo git dependency Metal Xcode'
```

取得した [GPUI docs](https://docs.rs/gpui/latest/gpui/) は pre-1.0 と macOS Metal/Xcode 要件を確認するために使用。
公開版 docs だけでは現行 git の platform 分割を確認できないため、以下の公式一次ソースを追加確認した。

| 依存 | 固定値 / 判断 | 確認元 |
|---|---|---|
| Rust | 1.99.1, edition 2024 / resolver 3 | [公式リリース](https://blog.rust-lang.org/2026/10/15/Rust-1.99.1/)、`rustup toolchain install 1.99.1 --profile minimal --component rustfmt --component clippy` |
| GPUI / gpui_platform | `4a6121bb0f10c6e8037b741b7dc0a4cd639ae289` | [gpui manifest](https://github.com/zed-industries/zed/blob/4a6121bb0f10c6e8037b741b7dc0a4cd639ae289/crates/gpui/Cargo.toml)、[platform manifest](https://github.com/zed-industries/zed/blob/4a6121bb0f10c6e8037b741b7dc0a4cd639ae289/crates/gpui_platform/Cargo.toml)、[constructor](https://github.com/zed-industries/zed/blob/4a6121bb0f10c6e8037b741b7dc0a4cd639ae289/crates/gpui_platform/src/gpui_platform.rs) |
| SQLite driver | rusqlite 0.41.1, default-features=false, bundled+backup | [公式 release](https://github.com/rusqlite/rusqlite/releases/tag/v0.41.1)、[README](https://github.com/rusqlite/rusqlite/tree/v0.41.1)、`cargo info rusqlite@0.41.1` と取得した同版 Cargo.toml |
| PDF bindings | pdfium-render 0.9.5, pdfium_8125+thread_safe, default-features=false | [同版 docs](https://docs.rs/pdfium-render/0.9.5/pdfium_render/)、[公式 source](https://github.com/ajrcarey/pdfium-render)、`cargo info pdfium-render@0.9.5` |
| MCP SDK | rmcp 3.9.0, server+transport-io, default-features=false | [公式 SDK](https://github.com/modelcontextprotocol/rust-sdk)、`cargo info rmcp@3.9.0`、[同版 docs](https://docs.rs/rmcp/3.9.0/rmcp/) |

SQLite を rusqlite に一本化し、SQLx は併用しない。同期操作は daemon の worker が所有する。
bundled により OS SQLite の差を避ける。実際の DB/WAL/migration は #8、file store/バックアップ運用は #9。
0.41.1 の default に含まれる wasm 向け FFI は不要なので無効にし、native libsqlite3-sys を使う。
FTS5 と backup の capability probe は storage のテストで確認した。これは製品 DB 実装ではない。

GPUI は default-features=false、gpui_platform は同一 rev + font-kit。
optional `native-gpui` は macOS の `gpui_macos` / `gpui_apple` を含む constructor を型チェックする。
shader の compile を省略する runtime_shaders feature は有効化していない。
初回は Metal Toolchain 不足で失敗し、`xcodebuild -downloadComponent MetalToolchain` による
Metal Toolchain 17F109 の取得後、同じ rev の check を再実行して成功した。
上流の git 推移依存も Cargo.lock の commit/checksum で固定する。更新は意図的な PR で行う。

PDF bindings の `pdfium_8125` は将来の ABI 検証候補を明示するための compile-time pin。
対応する dylib はまだ選択/同梱/ロードしていない。thread_safe feature を有効にしただけでは
製品の worker 直列化・sandbox・安全な runtime 動作の証明にならない（#11）。

既知 workspace dependency は公式 Cargo registry の `cargo search NAME --limit 1` と各版の
`cargo info NAME@VERSION` で取得可否・repository・feature を確認し、完全一致指定で宣言した:

| 宣言 | version | 公式 docs |
|---|---|---|
| serde | 1.0.229 | https://docs.rs/serde/1.0.229/serde/ |
| serde_json | 1.0.154 | https://docs.rs/serde_json/1.0.154/serde_json/ |
| uuid | 1.29.0 | https://docs.rs/uuid/1.29.0/uuid/ |
| tokio | 1.54.1 | https://docs.rs/tokio/1.54.1/tokio/ |
| axum | 0.8.9 | https://docs.rs/axum/0.8.9/axum/ |
| clap | 4.6.7 | https://docs.rs/clap/4.6.7/clap/ |
| reqwest | 0.13.5 | https://docs.rs/reqwest/0.13.5/reqwest/ |
| tracing | 0.1.44 | https://docs.rs/tracing/0.1.44/tracing/ |

serde/serde_json/uuid は現在の契約・テストで利用する。他の既知依存（rmcp含む）は後続実装のための
workspace 宣言であり、まだ package が利用しないものを Cargo.lock が解決・コンパイルしたとは主張しない。
#29 等で利用を追加した時点で lock 再生成と該当機能の検証を行う。
この文書は「最新版」の継続保証ではなく、#7 着手時の確認記録である。

## #29 MCP server での利用開始（2026-11-25）

`cm-mcp` が rmcp 3.9.0（`server` + `transport-io`、default-features=false、macros 不使用）を
利用し、lock を再解決した。workspace の既存 pin は変更していない。`cm-mcp` だけが以下を新たに
解決・コンパイルする（`cargo tree -p cm-mcp` で確認、domain/core/protocol には入らない）:

| crate | version | 理由 |
|---|---|---|
| rmcp | 3.9.0 | 公式 MCP Rust SDK（DESIGN §14.1、exact pin 済み） |
| tokio-util | =0.7.20 | rmcp の `CancellationToken` を型名で扱うため（rmcp と同じ版に exact pin） |
| sha2 | 0.11.1 | rmcp の依存（既存の sha2 0.10.9 と併存） |
| digest / block-buffer / crypto-common | 0.11.3 / 0.12.1 / 0.2.2 | sha2 0.11 の依存 |
| hybrid-array / const-oid | 0.4.15 / 0.10.3 | 同上 |

schemars 1.2.3（chrono04）、futures、indexmap、pastey 0.2、thiserror 2 などは rmcp の依存だが
既に lock に存在していた（他 crate 経由）。cargo-deny 設定はこのリポジトリに無い。
判断と境界は [mcp-server ADR](../ADR/mcp-server.md)。

## #91 検索正規化（2026-11-30）

新しい crate は追加していない（`Cargo.lock` 変更なし）。rusqlite 0.41.1 の workspace 宣言に
`functions` feature を追加した（同版 Cargo.toml で `functions = []`、追加依存なし）。
`cm_search_normalize_v1` を SQL 関数として登録するために使う。
NFKC は `unicode-normalization` crate を使わず、cm-core 内の生成テーブル
（`scripts/unicode/generate_nfkc_tables.py`、Python `unicodedata` / Unicode 15.1.0）で実装した。
cm-core は serde/serde_json/uuid 以外の外部依存を持てない（`scripts/check_architecture.py`）ため。
cm-storage の `test-support` feature は dev-dependency 専用（TEST_ONLY_FEATURES）。
判断は [search-normalization ADR](../ADR/search-normalization.md)。

## #97 引用のクイックコピー（2026-12-04）

新しい crate は追加していない（`Cargo.lock` 変更なし）。ACS・RSC・Nature・IEEE・APA の整形は cm-core 内の
自前実装（`cm_core::citation`）で、CSL 処理系も CSL スタイルファイルも同梱しない。比較のため crates.io を
`cargo info` と、依存を 1 つだけ持つ検証用 crate の lock で確認した:

| crate | version | ライセンス | 確認したこと |
|---|---|---|---|
| hayagriva | 0.10.1 | MIT OR Apache-2.0 | 既定 feature `biblatex` + `archive`。`archive/` に CSL スタイル 91 本（`american-chemical-society`・`royal-society-of-chemistry`・`nature`・`ieee`・`apa` を含む）とロケールを同梱し、NOTICE によりそれらは CC BY-SA 3.0。`hayagriva = "=0.10.1"` だけに依存する crate の lock は 82 crate を解決する（ICU collator/normalizer、quick-xml、serde_yaml 0.9.34+deprecated、biblatex 0.12、ciborium など） |
| citationberg | 0.7.0 | MIT OR Apache-2.0 | hayagriva が使う CSL パーサ |
| citeproc（citeproc-rs） | — | — | crates.io に公開されていない（git のみ）ため、リリース依存の方針に合わない |
| weavon-citeproc / citum | 0.2.0 / 0.84.1 | MIT OR Apache-2.0 | crates.io にある別の CSL 処理系。いずれも CSL スタイル（CC BY-SA 3.0）またはその変換が必要で、採らない理由は hayagriva と同じ |

採らなかった理由（CC BY-SA の同梱物をバイナリに含めない、cm-core は serde/serde_json/uuid 以外に依存できない、
クリップボードがテキストのみで CSL の書式の多くが失われる）と規則の詳細は
[citation-copy ADR](../ADR/citation-copy.md)。

## #110 UI の基準画像比較（2026-12-04）

新しい crate は追加していない（`Cargo.lock` 変更なし）。画像の読み書きと比較は Python 標準ライブラリ
（`zlib`・`struct`）だけの自前実装（`scripts/visual/imagediff.py`）で、Pillow などは入れない。
場面用ライブラリの生成は cm-storage の example（`scripts/visual/fixture.rs`、既存の dev-dependency のみ）。

CI（`linux-native`、Ubuntu 24.04）でテスト時だけ apt で入れるもの。アプリにも配布物にも同梱しない。
フォントはファイルの SHA-256 を `scripts/visual/environment.json` に固定し、私用の fontconfig で
これらだけをアプリに見せる。

| パッケージ | 版（基準画像の作成時） | ライセンス | 用途 |
|---|---|---|---|
| xvfb | 2:21.1.12-1ubuntu1.9 | MIT/X11 系 | 場面ごとの仮想ディスプレイ（`-dpi 96`） |
| mesa-vulkan-drivers | 25.2.8-0ubuntu0.24.04.5 | MIT ほか | lavapipe（ソフトウェア Vulkan） |
| imagemagick | 8:6.9.12.98+dfsg1-5.2build2 | ImageMagick License | `import` で画面を PPM として取得 |
| fonts-ibm-plex | 6.1.1-1 | SIL OFL 1.1 | IBM Plex Sans（アプリの Linux UI フォント） |
| fonts-ipafont-gothic | 00303-21ubuntu1 | IPA Font License v1.0 | 日本語（IPAGothic `ipag.ttf`） |
| fonts-dejavu-core | 2.37-8 | Bitstream Vera License（DejaVu の変更は public domain） | IBM Plex にない記号（⁺ など） |

xvfb・imagemagick・mesa-vulkan-drivers・fonts-ibm-plex は #88 の Component Gallery の手順で既に入れている。
基準画像（PNG）はこれらのフォントで描いた画面の画像で、フォントファイル自体はリポジトリに含めない。
環境と手順は [VISUAL_REGRESSION](VISUAL_REGRESSION.md)。
