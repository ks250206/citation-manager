# #7: crate と依存境界

状態: 採用（最小契約）。機能 API は担当 Issue で互換的に拡張する。

`A → B` は A が B に依存できることを示す。表の辺は許可集合であり、全辺の利用義務ではない。

| crate | 許可する workspace 依存 | 責務 / 後続 |
|---|---|---|
| domain | なし | Paper/Attachment、typed UUID、ページ、provenance |
| core | domain | 最小 Repository / AttachmentStore / ImportService port、引用スタイルの整形 (#97) |
| storage | core, domain | SQLite/migration (#8)、ファイル (#9) |
| search | core, domain | FTS (#18) |
| pdf | core, domain | PDFium、座標 (#11) |
| metadata | core, domain | 共通 import (#33)、書誌/DOI adapter (#13/#14)、引用用に BibTeX 由来の値を平文へ復号 (#97) |
| protocol | core, domain | 機能別 wire DTO。IPC envelope/JobStatus は #25 |
| desktop | protocol | GPUI (#10)、command/keymap (#16) |
| daemon | protocol, core, storage, search, pdf, metadata | composition root、唯一の永続化操作主体、認可 (#25) |
| cli | protocol, mcp | `papers` executable、daemon IPC client (#28, [cli ADR](cli.md)) |
| mcp | protocol | stdio 入口のみ、サーバー/tools は #29 |
| native-host | protocol | browser capture 境界 |

`domain/core/protocol` は GPUI、SQLite、PDFium、HTTP、MCP SDK に依存しない。
外部 adapter は core の port を実装し、core が具象 adapter を呼ぶ方向を禁止する。
GUI/CLI/MCP/native-host は storage を直接開かない。protocol は core の中立 Import DTO を
再公開するだけで、#7 では全操作 enum、IPC envelope、JobStatus、command ID を生成しない。
`cm-` は package prefix。12 crate はすべて library として始め、動かない daemon/CLI を
成功する executable として公開しない。

port は worker 側の小さな同期契約。UI のイベントスレッドで blocking I/O をしない。
接続プール、transaction、非同期実行、ページングは #8/#25/各機能 Issue で決める。
Import の preview は Paper/Attachment を永続化せず、正規化済み候補と警告、opaque handle を返す。
commit は handle と明示的 decisions を受け取り、保存された preview の所有 grant・期限・
変更有無・候補の範囲/重複を再検証してから atomic に書き込む。これらは port の要求であり、
#7 では service 実装も認可も存在しない。merge/attachment import などは担当 Issue で追加する。

`python3 scripts/check_architecture.py` は Cargo metadata の通常/dev/target 依存を検査する。
循環を作れない許可集合、12 member、純契約層への framework 混入、driver 所有、GPUI 固定 rev と
optional macOS/Linux feature を検査する。意味が変わる境界変更は先行契約 PR でレビューする。

## #10 narrow bootstrap exception

The only additional edge is optional macOS/Linux `daemon → desktop`, behind the explicit,
off-by-default `desktop-bootstrap` feature. See [desktop bootstrap ADR](desktop-bootstrap.md).
The validator rejects unconditional/dev/build/other-platform and default-enabled forms.
Desktop still depends only on protocol; daemon remains the storage composition root.
#25 replaced the in-process client transport and owns actual IPC/lifecycle/auth; see
[daemon-ipc](daemon-ipc.md). The GUI binary now uses `IpcLibraryClient`; the edge itself is unchanged.

## #25 additions

No new crate edge. `protocol` gains `ipc` (envelope/handshake/framing), `jobs` (JobStatus) and
`client` (std-only IPC client and local connector), using only serde/serde_json/uuid.
`core::policy` holds the transport-neutral authorizer. `storage::daemon` owns the grant/job
SQL. `daemon` gains `papersd` (unconditional bin, works without GUI deps) and `rustix`'s
`fs`/`net` features for the lock and peer credentials.

## #18 additions

No new crate edge. `core::search` gains transport-neutral search/extraction DTOs, the
`SearchIndex`/`FulltextStore`/`PageTextExtractor` ports and the pure orchestration
(`search::search`, `extraction::run`). `storage::fts` owns every FTS/projection SQL statement.
`pdf::extract` adds the text-only `Operation::Text` (runtime feature). `protocol::search`
re-exports the DTOs; `daemon::fulltext` composes job handlers and the PDFium extractor
(`pdf-metadata` feature). `cm-search` stays an empty placeholder: SQL must stay in storage
and the orchestration is pure core. See [fulltext-search](fulltext-search.md).

## #22 additions

No new crate edge and no new external dependency. `core::capture` holds the shared
Browser/MCP capture DTO and the pure resolution policy (serde/serde_json only).
`metadata` gains `html` (inert scanner/extractor), `capture` (composition with #14) and
`fetch_policy` (SSRF-safe PDF fetcher on the existing reqwest/tokio pins). Its
`loopback-test-server` feature (fixture HTTP server + loopback-only policy) is enabled only by
`daemon`'s dev-dependency. `protocol::capture` adds `Command::Capture`; `daemon` composes it
and registers the `capture.pdf_fetch` job. See [browser capture](browser-capture.md).

## #29 additions

No new crate edge: `mcp` still depends only on `protocol` (normal and dev). The MCP SDK
(rmcp, exact pin) and its tokio stack stay inside `mcp`; `mcp` gains the working
`papers-mcp` executable. See [mcp-server](mcp-server.md).
