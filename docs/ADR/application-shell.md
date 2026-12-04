# #105 (M6-15): Application Shell の設計と実装契約

状態: 採用（設計と実装契約）。GPUI での全面実装は M6-16（#106）が行う。この ADR は M6 の各 UI issue が
共通に従う画面仕様であり、個別 PR の統合時はここと整合しているかを確認する（#83）。

- 範囲: 画面領域の責務、ナビゲーション、状態の所有者、検索とタブの契約、既定寸法、ウィンドウの振る舞い、
  他 issue との分担、ワイヤーフレーム。
- 範囲外: GPUI の描画・イベント処理、daemon / IPC / ストレージ / マイグレーションの変更、M7 機能の実装。
- 実装契約: `cm_desktop::shell`（GPUI 非依存）。オブジェクト識別子・タブの重複/履歴/復元規則・
  狭いウィンドウの折りたたみをテストで固定した（[§12](#12-実装契約-cm_desktopshell)）。
- 色・余白・文字サイズは #87 のトークン（`crates/desktop/src/ui/theme/mod.rs`）を使う。この ADR は新しい色を
  定義しない。寸法の追加は [§8](#8-既定寸法) の 3 つのシェル寸法だけで、置き場所は `ui::theme` とする。

## 1. 方針

Zotero の高密度な一覧（行が多く見え、キーボードで素早く移動できる）と、Databricks のワークスペース型 UI
（左のグローバルナビゲーション、オブジェクト単位のタブ、パンくず、文脈に応じたツールバー）を組み合わせる。

1. **オブジェクト中心:** タブ・履歴・パンくず・Recents・Favorites は、すべて同じオブジェクト識別子
   （`ObjectRef`）で対象を指す。画面（Screen）ではなくオブジェクトを開く。
2. **閲覧中心の Inspector:** 右ペインは入力フォームではなく、選択中の対象を読むための領域とする。
   編集はインラインで始め、確定は従来どおり preview を経由する（M6-18 / M6-6）。
3. **一つの検索、一つのコマンド入口:** 内容を探す検索ボックスは 1 つで、スコープで切り替える。
   操作を探す Command Palette（⌘K）とは用途とキーを分ける。
4. **シェルは表示と導線だけを持つ:** 書き込み・取得・認可は従来どおり daemon と既存の preview / commit が持つ。
   シェルの状態（タブ・履歴・ペイン）は private な UI 設定であり、ライブラリのデータではない。

## 2. 画面構成と領域の責務

```text
┌─────────────────────────────────────────────────────────────────────────────────────┐
│ ① Global header 36: ◀ ▶ │      [ In: Reading list ▾ | Search …        ⌘F ]    │ ⌘K │ +Add │
├──────────────┬──────────────────────────────────────────────────────────────────────┤
│ ② Library    │ ④ Tab strip 32: [★][Reading list ×][Tanaka 2024.pdf ×][Search ×] + ⌄ │
│   Search     ├───────────────────────────────────────────────┬──────────────────────┤
│   Recents    │ ⑤ Library › Reading list   ⑥ 1 selected  Open Cite Edit ⋯ │ Table ▾ │ ⑧ Inspector 320 │
│   Favorites  ├───────────────────────────────────────────────┤  title / authors     │
│ ──────────── │ ⑦ Main pane (tab content)                     │  Open PDF  Cite  ⋯   │
│ ③ COLLECTIONS│   Author  Title                  Year  Journal │  ▾ Metadata          │
│   ▾ Reading  │   ……                                           │  ▸ Abstract          │
│   ▾ Thesis   │                                                │  ▾ Attachments (2)   │
│   ⚙ smart    │                                                │  ▸ Notes …           │
│   Trash      │                                                │                      │
│ ⚙ Settings   │                                                │                      │
├──────────────┴───────────────────────────────────────────────┴──────────────────────┤
│ ⑨ Status bar 34: Library ready · 24 papers · 1 selected            Local only · jobs │
└─────────────────────────────────────────────────────────────────────────────────────┘
   220 (160–360)                 main ≥ 480                                   320 (300–700)
```

| # | 領域 | 責務 | 持たないもの |
|---|---|---|---|
| ① | グローバルヘッダー | 戻る/進む（アプリ全体の履歴）、検索ボックス（M6-7 の部品を差し込む枠）、Command Palette の入口（⌘K）、＋ Add（M6-9 の入口）。macOS ではタイトルバーを兼ねる | 画面固有の操作、選択に依存する操作 |
| ② | グローバルナビゲーション | Library・Search・Recents・Favorites、最下部に Settings。どの画面からも同じ位置で開ける | コレクションの階層、件数の多い一覧 |
| ③ | コレクションツリー | コレクション階層（展開状態を保存）、スマートコレクション（M6-13、通常と区別するアイコン）、Trash、タグ。ドロップ先（M6-19） | 検索結果、最近開いたもの |
| ④ | タブストリップ | 開いているオブジェクトのタブ（固定タブは左端に寄せる）、新しいタブ、溢れたタブのメニュー | タブの中身の状態（下記 §4） |
| ⑤ | パンくず | アクティブなタブの対象の位置（例: Library › Reading list、Tanaka 2024 › main.pdf、Search › Reading list）。各要素は親階層への移動（`OpenMode::Navigate`） | 履歴（戻る/進むとは別） |
| ⑥ | コンテキストツールバー | 現在の画面・スコープ・選択数の表示と、選択とフォーカスに応じた操作（M6-17 の Command Registry から取得）。一覧では表示形式の切替（M6-10）、PDF ではページ/ズーム/検索/注釈/Split | 操作の定義そのもの（M6-17 が持つ） |
| ⑦ | メインペイン | アクティブなタブの内容（一覧、検索結果、Paper、PDF、Note、Split View、Settings、M7 拡張）。空/読込中/エラー状態はこの領域だけを置き換える | 他のタブの状態 |
| ⑧ | Inspector | アクティブなタブの選択対象の閲覧（M6-18）。PDF タブでは注釈サイドバー（M6-11）。未選択・複数選択は専用の表示 | 一覧の選択の所有（読むだけ） |
| ⑨ | ステータスバー | ライブラリ/daemon の状態、件数と選択数、ジョブの進行、ネットワーク使用の有無 | 操作ボタン（ジョブの取り消しなどは通知や Inspector から） |

Settings はグローバルナビゲーションの最下部から開き、メインペインの Settings タブ（1 ウィンドウに 1 つ）として
表示する。現在の「Organize & export」「API & integrations」は Settings タブ内の節になる（M6-16）。

## 3. ナビゲーション

### 3.1 グローバルナビゲーションとコレクション階層

- **グローバルナビゲーション（②）** は行き先の種類を選ぶ。項目は固定で、件数は増えない。
  - Library: Library タブ（`List(Scope::Library)`）を開く。
  - Search: 検索ボックスにフォーカスし、直近の Search タブがあればそれを表示する。
  - Recents: 実際に開いたオブジェクト（履歴とは別に重複を除いた最近の一覧、ローカルに保存・消去可、M6-16）。
  - Favorites: 明示的に追加した文献とコレクション（追加/解除は明示操作のみ）。
  - Settings: Settings タブ。
- **コレクション階層（③）** は Library の中の「どこ」を選ぶ。クリックはアクティブな閲覧タブ
  （一覧か検索結果）をそのコレクションへ移動する（`OpenMode::Navigate`）。⌘クリック / 中クリックは新しいタブ。
- 視覚的に区切る: ②の後に区切り線と「COLLECTIONS」の見出しを置き、②は `sidebar` 上のナビゲーション項目、
  ③は `tree_item`（M6-5）とする。折りたたみ時（レール）は②だけをアイコンで残し、③はオーバーレイで開く。

### 3.2 行き先への導線

| 行き先 | ObjectRef | マウス | キーボード / Palette | 開き方 |
|---|---|---|---|---|
| 一覧（Library / Trash / コレクション） | `List(Scope)` | ナビゲーション、ツリー、パンくず | ⌘1、ツリーで ↩、Palette「Go to Collection…」 | Navigate |
| 文献詳細 | `Paper(PaperId)` | Inspector の見出し、行のメニュー「Open Paper」 | ⌘↩（行選択中） | Reuse |
| 検索結果 | `Search(Scope)` | ヘッダーの検索ボックスで ↩ | ⌘F（現在のスコープ）、⇧⌘F（全ライブラリ） | Reuse（同じスコープの Search タブを再利用） |
| PDF | `Pdf(PdfRef)` | 行のダブルクリック、Inspector の Open PDF、検索ヒット | ↩（PDF があれば PDF、なければ Paper）、`paper://` リンク | Reuse |
| ノート | `Note { paper, annotation }` | 注釈サイドバー / Inspector の Notes | Palette「Open Note」 | Reuse |
| Split View | `Split { left, right }` | PDF ツールバーの Split、PDF タブのメニュー「Split View with Current PDF」、タブを左右へドロップ（M6-19） | ⌘\、Palette「Split View」「Split View: This PDF Twice」（M6-12、§23） | Reuse |
| 設定 | `Settings` | ナビゲーションの Settings | ⌘, | Reuse |

- 文献を 1 回クリックすると選択だけが変わり、Inspector が追従する。タブは開かない（Zotero と同じ）。
- PDF を開く操作は、PDF がない文献では Paper タブを開き、PDF 未添付を明示する（#94）。
- 検索ヒットから PDF を開くと、そのページへ移動し、アプリ全体の履歴にも PDF のページ履歴にも記録する。

## 4. 状態の所有者と境界

| 状態 | 所有者 | 粒度 | 保存 | 境界 |
|---|---|---|---|---|
| タブ（並び、固定、アクティブ） | シェル `Workspace`（M6-16） | ウィンドウ | `SessionSnapshot` を private に保存 | 内容の状態を持たない。識別は `ObjectRef` だけ |
| タブの表示状態（一覧のソート・フィルタ・スクロール位置・選択、検索の条件、PDF のページ・ズーム） | 各タブの内容（M6-10 / M6-7 / M6-11） | タブ（`TabId`） | M6-11 が `SavedTab` に追加フィールドとして保存 | 他のタブへ漏れない。同じ PDF の複製タブはそれぞれ別のページを持てる |
| 選択 | 一覧・検索結果のタブ | タブ | タブの表示状態と一緒 | Inspector とツールバーは「アクティブなタブの選択」を読むだけ。選択の変更は対象 ID の集合として渡し、行番号で渡さない |
| フォーカス | GPUI の `FocusHandle`。どの領域にあるかはシェルが `Region` で把握 | ウィンドウ | 保存しない（復元時はメインペイン） | §7 の優先順位で解決。ポップアップは閉じたら元のフォーカスへ戻す |
| アプリ全体の履歴（戻る/進む） | シェル `History` | ウィンドウ | スナップショットに含める（上限 100） | PDF 内のページ履歴（M6-11）とは別物 |
| PDF のページ履歴 | PDF タブ（M6-11） | タブ | タブの表示状態と一緒 | アプリ全体の履歴に入れない |
| 未保存の下書き | M6-6 の文献ごとの下書きストア | 文献（`PaperId`） | ui-settings と同じ private な場所（M6-6） | タブは下書きを持たない。Paper タブや Inspector は同じ下書きを参照する。タブを閉じても下書きは消えない |
| 検索履歴 | 検索部品（M6-7） | アプリ | ローカルのみ、消去可 | 検索タブの条件とは別 |
| Recents / Favorites | シェル（M6-16） | アプリ | private な UI 設定 | ライブラリには書き込まない（Favorites はライブラリのデータではない） |
| ペイン幅・開閉・表示密度・テーマ | `Settings`（既存）＋ `PanePrefs` | アプリ | `ui-settings.json` | 自動の折りたたみは保存値を書き換えない |
| ツリーの展開状態 | ツリー（M6-16） | アプリ | private な UI 設定 | 消えたコレクションの ID は読み込み時に捨てる |

- 下書きの正本は M6-6 だけが持つ（#94「タブごとの重複保存をしない」）。Paper タブと Note タブを
  `NewTab` で複製できないのは、同じ下書きを 2 つの編集画面に出さないためである（`ObjectRef::duplicable`）。
- 選択の誤適用防止（M6-17 / M6-18）: 操作は実行時の選択の ID 集合を受け取り、タブの切替や再読込のあとで
  古い選択を別の文献へ当てない。複数選択時は単一文献用の編集を出さない。

## 5. 検索

- **一つの部品:** ヘッダー①の検索ボックスがアプリで唯一の内容検索の入口で、M6-7 の部品（対象切替・
  フィルタチップ・インクリメンタル検索・DSL）をここへ差し込む。一覧の上にあった複数の入力欄は M6-7 で統合する。
- **スコープ:** `Scope::{Library, Trash, Collection(CollectionId)}`。ボックス左のチップに常に表示する
  （「In: Reading list ▾」「All library ▾」）。
  - ⌘F: アクティブなタブのスコープ（`ObjectRef::search_scope`。一覧・検索結果はそのスコープ、それ以外は全ライブラリ）。
  - ⇧⌘F: 全ライブラリ。検索ボックス内で再度押すと現在のコレクションへ戻る。チップのクリックでも切り替えられる。
  - コレクション内検索の結果には「Searching in Reading list (24 papers) · Search the whole library instead」を表示し、
    対象を見失わない。復元時にコレクションが消えていたら、勝手に全ライブラリへ広げずタブを閉じて通知する。
- **Search タブ:** 識別子は `Search(Scope)`。同じスコープの検索は同じタブを再利用し、条件・対象・フィルタ・
  スクロール位置はタブの表示状態として保持する（M6-7 / M6-11）。別の条件を並べたいときは「Duplicate tab」。
- **PDF 内検索との区別:** PDF タブにフォーカスがあるときの ⌘F は文書内検索（既存 `pdf.find`）。ライブラリ検索は
  ⇧⌘F かボックスのクリックで行う。どちらもボックスとは別の UI で、混同しない。
- **Command Palette との区別:**

| | 検索ボックス | Command Palette |
|---|---|---|
| 目的 | 文献・PDF 本文・ノートの内容を探す | アプリの操作（コマンド）を探して実行する |
| キー | ⌘F / ⇧⌘F、Vim Normal の `/` | ⌘K |
| 位置 | ヘッダー①（常に表示） | 画面中央のポップアップ（Floating） |
| 結果 | Search タブ（履歴・復元の対象） | コマンドの実行（履歴は recent_commands のみ） |
| 範囲 | スコープ（コレクション / 全体 / Trash） | 登録済みコマンド。内容は検索しない |

  Palette の「Go to…」系コマンドは行き先（コレクション名など）を選ぶだけで、全文検索はしない。

## 6. タブ

### 6.1 オブジェクト識別子とタブの拡張契約

| 種類 | ObjectRef | 同一判定（重複タブの基準） | 明示的な複製 | 復元できないとき |
|---|---|---|---|---|
| Library / Trash / Collection / Smart collection | `List(Scope)` | スコープ（Smart はスマートコレクション ID） | 不可 | 閉じる（全タブが消えたら Library。Library に広げない） |
| Paper | `Paper(PaperId)` | 文献 ID | 不可（下書きは 1 つ） | 閉じる |
| PDF | `Pdf(PdfRef { paper, attachment })` | 添付 ID（ページ・ズームは含めない） | 可（別ページの比較） | 同じ文献の Paper タブへ置き換え |
| Search | `Search(Scope)` | スコープ（条件は含めない） | 可 | 閉じる（スコープを広げない） |
| Note | `Note { paper, annotation }` | 注釈 ID | 不可 | 同じ文献の Paper タブ |
| Split View | `Split { left: PdfRef, right: PdfRef }` | 左右の組（順序あり、同じ添付も可） | 可 | 残った側の PDF タブ。両方なければ閉じる |
| Settings | `Settings` | 1 つだけ | 不可 | — |
| M7 拡張 | `Extension(ExtensionRef { kind, key })` | kind と key | 可 | 未登録の kind・不正な値は閉じる |

- 識別子は ID だけを持ち、タイトル・本文・ファイルパスを含まない。保存したセッションから内容が漏れず、
  名前の変更でも古くならない。表示名はタブを描くときに引く。
- 置き換えは同じ文献・同じ添付の範囲に限る。別の文献へ紐付け直すことはない（#95）。
- **拡張契約（M7）:** Literature Matrix / Figure Board / Citation Graph / AI 連携は `Extension` として追加する。
  `kind` は Command ID と同じ形の点区切り小文字（例 `m7.literature_matrix`、3–64 byte）、`key` はその機能の
  安定 ID（ASCII 英数と `-_.:`、1–128 byte）。機能はビルドで kind を登録し、復元時に登録されていない kind の
  タブは表示せず通知する。拡張は自分の表示状態とツールバー操作（M6-17 の Command Registry）を持ち込み、
  シェルのタブ・履歴・パンくず・Inspector の枠をそのまま使う。新しい組み込みの種類を足すときは
  `ObjectRef` に variant を追加する（`SNAPSHOT_VERSION` を変えずに済むよう、既存 variant の意味は変えない）。
  スマートコレクション（M6-13）は `Scope::Smart` の追加で接続した（§24）。

### 6.2 開き方と重複

- `OpenMode::Reuse`（既定）: 同じ対象のタブがあればそれをアクティブにする（アクティブなタブ自身が該当すればそれ）。
  なければアクティブなタブの右に開く（固定タブの群の中には入れない）。
- `OpenMode::Navigate`（ツリー・パンくず）: アクティブなタブが固定されていない閲覧タブ（一覧か検索結果）で、
  対象も閲覧タブなら、そのタブの対象を置き換える。対象が別のタブで開いていればそちらへ移る（重複させない）。
  それ以外は Reuse と同じ。
- `OpenMode::NewTab`（⌘クリック、「Open in New Tab」「Duplicate Tab」）: 複製可能な種類なら必ず新しいタブ、
  それ以外は Reuse と同じ。
- 上限 32 タブ。超えるときは開かずに「タブを閉じてください」と知らせる。古いタブを黙って閉じない。
- 固定タブは左端に並び、ツリーのクリックで置き換わらず、復元で先頭に来る。固定・解除・ドラッグでの並べ替えは
  固定群/非固定群の中だけで動く（ドラッグと ⌃⇧PageUp / PageDown は M6-19 で接続した。§26）。

### 6.3 閉じる・再度開く

- ⌘W で閉じると右隣（なければ左隣）がアクティブになる。最後のタブを閉じると Library タブを開き、シェルは
  空にならない。閉じたタブの下書きは M6-6 に残る。
- ⇧⌘T は直近に閉じたタブ（最大 16）を元の位置に戻す。その間に同じ対象が開かれていれば、複製せずそれへ移る。

### 6.4 履歴（戻る / 進む）

- ウィンドウに 1 本。アクティブなオブジェクトが変わるたびに記録する（タブの切替、Navigate、開く、閉じた結果の
  隣のタブ）。同じ対象の連続は 1 件にまとめ、上限 100 件で古いものから捨てる。新しい移動で「進む」側は消える。
- ⌘[ / ⌘] で辿る。辿る操作自体は記録しない。対象のタブが閉じていれば開き直す（ナビゲーションで置き換わった
  一覧も新しいタブで戻る）。タブが上限なら動かない。
- 文献やコレクションが削除されたら、その項目を履歴から除き、隣り合う同じ項目をまとめる。
- PDF 内の戻る/進む（引用箇所・検索ヒットへのジャンプ）は M6-11 のページ履歴で、別のキー（⌥← / ⌥→、PDF に
  フォーカスがあるとき）とする。⌘[ / ⌘] は常にアプリ全体の履歴。

### 6.5 保存と復元

- `Workspace::snapshot()` が `SessionSnapshot { version: 1, tabs: [SavedTab { object, pinned }], active, history,
  history_index }` を作る。JSON（`deny_unknown_fields`）で、ID だけを含む。
- 保存先の推奨: `ui-settings.json` と同じディレクトリの `ui-session.json`。既存の ui-settings と同じ規則
  （worker が書く、0700 ディレクトリ / 0600 ファイル、リンク拒否、一時ファイル→ atomic rename、読み込み上限）。
  ui-settings の 16 KiB 上限にタブと履歴を入れると溢れるため別ファイルにする。ライブラリのバックアップには
  含めない（UI 設定と同じ扱い）。具体的な I/O は M6-16。
- `Workspace::restore(snapshot, exists, extensions)`:
  - `exists` はホストが既に持っている、または daemon から読める範囲で答える。**復元はネットワーク取得・書き込み・
    PDF の描画を行わない。** PDF タブは状態だけを戻し、表示されたときに描画する（#94）。
  - Split は左右それぞれの PDF の有無で判定する。
  - 存在しない対象は `restore_fallbacks` の順に同じ文献・同じ添付の代替を試し、なければ閉じる。
    各結果を `RestoreNotice::{Replaced, Dropped}` で返し、シェルは一度だけ通知する。
  - 複製できない種類の重複は 1 つにまとめ、固定はどちらかが固定なら固定。32 を超えた分は閉じて通知。
  - 版が違う、または読めない場合は既定（Library タブ 1 つ）にして通知する。
  - 保存時のアクティブなタブが消えたら先頭のタブ。履歴は存在するものだけを残す。
- M6-11 がタブの表示状態を `SavedTab` に足すときは `#[serde(default)]` の追加フィールドにする。古いアプリが
  新しいファイルを読むと不明フィールドで既定に戻るが、UI 状態なので許容する（ライブラリのデータは失われない）。

## 7. キーボードとフォーカス

優先順位（上が先）。既存の `desktop-commands-keymap` の方針（入力中・IME 変換中はすべて通す）を変えない。

1. テキスト入力・IME 変換中: 入力欄がすべてのキーを受け取る（⌘K も含めて通す既存規則のまま）。
2. ポップアップ（Menu、Palette、オーバーレイの Inspector / ツリー）: Esc で閉じて元のフォーカスへ戻る。
3. フォーカスのある領域のコンテキスト（`PaperTable`、`PdfViewer` など）: ↑↓、↩、Vim の Normal キー、⌘F（PDF）。
4. シェル全体: 下表。

| キー（⌘ は Linux では Ctrl） | 操作 | 既存との関係 |
|---|---|---|
| ⌘K | Command Palette | 既存のまま |
| ⌘F / ⇧⌘F | 検索（現在のスコープ / 全ライブラリ） | ⌘F は既存の `search.focus`、⇧⌘F は新規 |
| ⌘[ / ⌘] | 戻る / 進む（アプリ全体） | 新規 |
| ⌘W / ⇧⌘T | タブを閉じる / 閉じたタブを再度開く | 新規 |
| ⌃Tab / ⌃⇧Tab | 次 / 前のタブ | 新規 |
| ⌘B / ⌥⌘B | ナビゲーション / Inspector の表示切替 | 新規 |
| F6 / ⇧F6 | 領域の間を移動（`Region::cycle`。ステータスバーは止まらない） | 新規 |
| ⌘1 / ⌘2 / ⌘3 / ⌘4 | Library / Search / Recents / Favorites（グローバルナビゲーション） | ⌘1 は既存のまま。⌘2 は Import review から Search へ変更、⌘3 / ⌘4 は新規（§14 で決定） |
| ⇧⌘I | Import review（M6-9 以降は Universal Add のレビュー） | 変更: 既存の ⌘2 から移す（§14 で決定） |
| ⇧⌘N | Add Papers（Universal Add のダイアログ） | 新規（M6-9、§19）。⌘N は New paper のまま |
| ⌘, | Settings | 既存のまま |
| Esc | ポップアップを閉じる、フォーカスをメインペインへ戻す（`focus.restore`）。タブも履歴も切り替えない | 変更: 現在は Settings / PDF 画面から Library 画面へ戻る。シェルではそれらがタブになるため、戻るのは ⌘[ |

- Tab / ⇧Tab は領域の中だけを移動する。F6 で領域をまたぐ。
- 検索結果や Palette から戻ったときは、元の一覧の選択とスクロール位置を保つ（M6-10）。
- キーの割り当ては M6-17 の Command Registry に登録し、ツールチップとメニューに自動表示する（M6-5）。

## 8. 既定寸法

GPUI の論理 px。色・文字サイズ・行高・余白は #87 の `ui::theme::metrics(density)` を正とする。
#105 の目安と #87 の値の関係を次に示す。**#87 の値は変更しない。**

| 項目 | #105 の目安 | #87 の現行値（Comfortable / Compact） | シェルの既定 | 理由 |
|---|---|---|---|---|
| 本文 | 13 | `font_body` 13 / 12 | #87 のまま | 一致 |
| 補助文字 | 11–12 | `font_small` 12 / 11、`font_caption` 11 / 10 | #87 のまま | 一致（Compact の caption 10 は見出しだけ） |
| 行高 | 28 | `row_height` **32 / 24** | **#87 のまま（32 / 24）** | 下記 |
| ツールバー | 36 | なし（`bar_height` 34 / 28 は状態バーと入力欄） | **36 / 32**（新トークン `toolbar_height`） | ヘッダーとコンテキストツールバー。Compact は余白単位 1 つ分小さく |
| タブ | 32 | なし | **32 / 28**（新トークン `tab_height`） | 同上 |
| ステータスバー | — | `bar_height` 34 / 28 | #87 のまま | 既存トークンの用途どおり |
| ツールバー内の操作部品 | — | — | ツールバー高 − 8（28 / 24） | 上下に余白単位 1 つ。フォームの入力欄は #87 の `field_height` |
| アイコン | 16 | `icon` 14 / 13 | **シェルの chrome（ナビゲーション・ツールバー・タブ）は 16**（新トークン `chrome_icon`）、行やボタン内の文字に並ぶアイコンは #87 の `icon` | 下記 |
| 角丸 | 4–6 | `RADIUS` sm 2 / md 6 / lg 8 | 部品は `md` 6、バッジは `sm` 2、ダイアログは `lg` 8 | 目安の範囲内の 6 を使う。4 のトークンは足さない |
| 余白単位 | 4 | `gap` 8 / 6、`control_px` 12 / 8、`item_py` 4 / 2 | 領域の外側の余白・区切りは 4 の倍数（8、12、16）。部品内の余白は #87 の Metrics | Compact の 6 / 2 は部品内だけで使う |
| 左ペイン | 220 | — | 220（160–360） | 既存 `Settings` の既定・範囲と一致 |
| 右ペイン | 320 | — | 320（300–700） | 下記 |

- **行高 28 と #87（32 / 24）の関係:** シェルは 28 の第 3 の密度を作らず、#87 の 2 段階を使う。
  理由: (1) #87 の Comfortable 32 は #87 以前の見た目と画素単位で同じ基準として検証済みで、変えると #87 の
  検証と M6-20 の基準画像をやり直すことになる。(2) 28 を足すと密度が 3 種類になり、M6-20 の
  Light/Dark × 密度 × 幅の組み合わせが 1.5 倍になる。(3) 24 と 32 は 28 を挟むので、#105 が求める
  「高密度だが詰まりすぎない」範囲は 2 段階で選べる。既定は #87 の既定どおり Comfortable。
  実機で 28 が必要と分かった場合は、#87 の `metrics()` の変更として別 issue で行い、理由をここに追記する
  オーナーは §14 で 32 / 24 のままにすると決めた。
- **アイコン 16 と #87 の 14:** #87 の 14 は本文 13 の行に並ぶグリフとして既存の絵文字と同じ大きさに合わせた値で、
  そのまま残す。ナビゲーションやツールバーの単独アイコンは押せる面積と視認性のため 16 にする。
  Lucide は 24 グリッドで描かれており、16 は標準的な縮小率。
- **右ペイン 320 と既存の 380:** 既存の `Settings::default().details_width` は 380（範囲 300–700）で、
  現在の詳細ペインが入力フォームを含むための値。Inspector（M6-18）は閲覧中心になり、320 で見出し・操作・
  セクションが収まる（`inspector.svg`）。既定値の変更は M6-18 で Inspector と同時に行う（§14）。
  既存の設定ファイルに保存された値はそのまま使う（範囲は変えないので移行は不要）。
- 新トークン `toolbar_height`、`tab_height`、`chrome_icon` は `ui::theme::Metrics` に追加する（M6-16）。
  画面ごとに定数を置かない（#88 の検査対象）。

## 9. ウィンドウの振る舞い

- **テーマ:** Light / Dark / System（#87）。ワイヤーフレームは #87 の LIGHT / DARK の値を直接使う。PDF の
  ページは文書の色のまま `pdf_canvas` の上に置き、Dark でも反転しない。
- **密度:** Compact / Comfortable（#87）。ペイン幅は密度で変えない。
- **折りたたみ（`shell::layout::layout`）:** メインペインが 480 未満になるときに、次の順で畳む。
  1. Inspector をオーバーレイ（ドロワー）にする。既定値では幅 1020 未満（220 + 320 + 480）。
     オーバーレイは ⌥⌘B か選択時の操作で開き、`scrim_rgba` と Floating の影、Esc で閉じる。
  2. ナビゲーションを 48 のレールにする。既定値では幅 700 未満（220 + 480）。レールはグローバル
     ナビゲーションのアイコンだけで、コレクションツリーは Collections アイコンからオーバーレイで開く。
  - ナビゲーションを Inspector より長く残すのは、ツリーが現在地の把握とドロップ先を兼ねるため。
  - 自動の折りたたみは保存値（`PanePrefs`）を書き換えない。ウィンドウを広げると保存された幅で戻る。
  - ユーザーが閉じたナビゲーションはレール、閉じた Inspector は非表示。
- **最小寸法:** ウィンドウ 640 × 400（GPUI のウィンドウ最小サイズとして設定）。メインペイン 480、
  ナビゲーション 160、Inspector 300、レール 48。
- **狭いときの中身:** 一覧は Journal 列から隠す（Title は隠さない、#84）。タブは 150 まで縮み、それ以上は
  溢れメニュー。パンくずは左から「…」に畳む。ツールバーは主要な操作 1 つを残して「⋯」へ。
  ヘッダーの検索ボックスが先に縮み、「Commands ⌘K」は ⌘K のアイコン、「＋ Add」は ＋ になる。
- **Focus mode（M6-11）:** PDF タブでナビゲーションと Inspector を一時的に隠す。保存値は変えない。

## 10. 維持する境界

- **preview してから保存:** シェル・Inspector のインライン編集・ドラッグ＆ドロップは、既存の preview / commit を
  経由する。タブやペインの切替で下書きを自動で確定しない（M6-6）。復元も確定しない。
- **ネットワークは明示的な操作のときだけ:** 起動・復元・タブの表示・Recents・検索は外部へ通信しない。
  DOI 取得や PDF 取得は従来どおり明示操作から。ステータスバーに「Local only」を常に示し、通信中はそれを表示する。
- **daemon が唯一の writer:** シェルはライブラリへ直接書かない。Favorites・Recents・タブ・履歴は UI 設定で、
  ライブラリ DB にもマイグレーションにも入らない。存在確認（`exists`）は読み取りだけ。
- **UI 設定は private:** `ui-settings.json` と `ui-session.json` は所有者だけが読める場所に置き、ID だけを保存し、
  ライブラリのバックアップに含めない（[library-workbench](library-workbench.md) の Settings の規則）。

## 11. 責任分担

| Issue | 担当 | この ADR との接点 |
|---|---|---|
| M6-4 #87 | トークン・テーマ・アイコン・密度 | 色・文字・行高の正本。シェルは新トークン 3 つだけを提案（§8） |
| M6-5 #88 | 共通部品と Gallery | `toolbar`、`breadcrumb`、`tree_item`、`section_header`、`empty_state`、`loading_state`、`tabs`、`splitter` をこの寸法で作る。色の直値を禁止する検査 |
| M6-6 #89 | 下書き | 文献ごとの下書きの正本。タブは参照するだけ |
| M6-7 #90 | 統一検索 | ヘッダーの検索部品、スコープチップ、フィルタ、検索履歴、Search タブの表示状態 |
| M6-9 #92 | Universal Add | ＋ Add の中身と取り込みレビュー |
| M6-10 #93 | 表示形式とペイン | 一覧の Table/Compact/Card、列、連続スクロール、ペインのリサイズと折りたたみの操作。`layout()` の規則を使う |
| M6-11 #94 | Universal Object Tabs・PDF ワークスペース | タブの表示状態の保存、PDF のページ履歴、Focus mode、注釈サイドバー、非アクティブタブの描画解放 |
| M6-12 #95 | Split View | `Split` の中身（同期スクロール、左右の独立した検索・ズーム） |
| M6-13 #96 | スマートコレクション | `Scope` への variant 追加とツリーでの区別 |
| M6-16 #106 | シェルの実装 | この ADR の GPUI 実装。`cm_desktop::shell` の接続、`ui-session.json` の I/O、新トークン、キー、Settings タブ、Recents / Favorites |
| M6-17 #107 | Contextual Actions | ツールバー・メニュー・ショートカットの操作定義と実行可否 |
| M6-18 #108 | Inspector | セクション、インライン編集、複数選択の表示 |
| M6-19 #109 | Direct Manipulation | ツリー・タグ・タブへのドラッグ＆ドロップ |
| M6-20 #110 | Visual Regression | `docs/design/shell/` のワイヤーフレームを画面仕様の基準として、完成画面の基準画像を作る |

## 12. 実装契約（`cm_desktop::shell`）

GPUI に依存しない小さなモジュールで、M6-16 がそのまま使う。テストは `crates/desktop/tests/shell_contract.rs`。

- `ObjectRef`、`Scope`、`PdfRef`、`ExtensionRef`（検証付きコンストラクタ）、`Kind`。
  `duplicable`、`navigable`、`paper`、`search_scope`、`restore_fallbacks`。
- `Workspace`: `open(object, OpenMode)`、`activate`、`close`、`reopen_closed`、`set_pinned`、`move_tab`、
  `back` / `forward`、`snapshot`、`restore`。上限 `MAX_TABS` 32、`MAX_CLOSED` 16、`MAX_HISTORY` 100。
- `History`: `visit`、`retain`、`can_go_back` / `can_go_forward`。
- `layout::layout(width, &PanePrefs) -> Layout` と寸法定数、`layout::Region::cycle`（F6）。
- テストが固定する規則: 重複タブの再利用と明示的な複製、Navigate の置き換えと固定タブ、上限、閉じる/再度開く、
  固定タブの順序、タブをまたぐ戻る/進む、履歴の上限と重複除去、JSON の往復（ID だけ）、同じ文献の範囲での代替、
  重複の統合、版違い・空の復元、未登録の拡張、削除済み対象の履歴、折りたたみの境界値、F6 の巡回。
- M6-11（§22）: `Tab::view` / `TabView`、`Workspace::set_view` / `duplicate`、`shell::pdf`（`PdfView`、
  `PageHistory`、`FocusMode`、`current_section`、`renders`）。テストは `crates/desktop/tests/object_tabs.rs`。

## 13. ワイヤーフレーム

`docs/design/shell/` の SVG。色は `wireframes.py` が `ui/theme/mod.rs` の LIGHT / DARK を読み込んで使う。
トークンや寸法を変えたら `python3 docs/design/shell/wireframes.py` で再生成して差分をコミットする。
番号付きの丸印は §2 の領域番号、外側の寸法線は GPUI の論理 px。

| ファイル | 内容 |
|---|---|
| [library-single-light.svg](../design/shell/library-single-light.svg) | Library、1 件選択、下書きバッジ、領域の寸法（Light） |
| [library-single-dark.svg](../design/shell/library-single-dark.svg) | 同じ画面（Dark） |
| [library-multi-light.svg](../design/shell/library-multi-light.svg) | Library、複数選択（ツールバーと Inspector が一括操作に切り替わる） |
| [search.svg](../design/shell/search.svg) | コレクション内検索（スコープチップ、対象切替、フィルタチップ、ページ別ヒットのグループ） |
| [pdf-dark.svg](../design/shell/pdf-dark.svg) | PDF タブ（目次、ページ、選択時のフローティングツールバー、注釈サイドバー、Dark） |
| [split-view.svg](../design/shell/split-view.svg) | Split View（左右の PDF、Inspector 非表示） |
| [inspector.svg](../design/shell/inspector.svg) | Inspector の 3 状態（1 件＋下書き、複数、未選択） |
| [states.svg](../design/shell/states.svg) | 空、読込中、エラー、消えた対象（復元時の通知と代替表示） |
| [narrow-collapsed.svg](../design/shell/narrow-collapsed.svg) | 680 × 800: レールのナビゲーションとオーバーレイの Inspector |
| [density.svg](../design/shell/density.svg) | Comfortable と Compact の比較と寸法 |

ワイヤーフレームは構成と寸法の仕様であり、完成画面の基準画像ではない（基準画像は M6-20）。

## 14. オーナーの決定（2026-11-30）

PR #111 の時点で残っていた 6 点を、オーナーが次のとおり決めた。M6-16 以降はこれに従う。

1. **行高:** #87 の 32（Comfortable）/ 24（Compact）のまま。28 は足さない（§8）。
2. **⌘1–⌘4:** グローバルナビゲーションに割り当てる。⌘1 Library、⌘2 Search、⌘3 Recents、⌘4 Favorites。
   既存の ⌘2（Import review）は ⇧⌘I に移す（§7）。キーの付け替えと Command Registry への登録は M6-16 / M6-17 で行う。
3. **新トークン 3 つ:** `toolbar_height`（36 / 32）、`tab_height`（32 / 28）、`chrome_icon`（16）を
   `ui::theme::Metrics` に足す。追加は M6-16 で、#87 の既存トークンの値は変えない。
4. **Inspector の既定幅 320:** M6-18（Inspector の再設計）と同時に変える。M6-16 までは既存の 380。
5. **履歴の保存:** 戻る / 進むの履歴を再起動後も残す。タブと一緒に `ui-session.json` のスナップショットへ含める（§6）。
6. **Note タブ:** 作る。注釈・ノートを独立したタブで開け、Split View で論文と並べられる（§6）。

## 15. M6-16（#106）の実装で決めたこと

GPUI 実装は `crates/desktop/src/native/shell_ui.rs`、保存形式は `cm_desktop::shell::session`
（テスト: `crates/desktop/tests/shell_session.rs`）。この ADR の規則のうち、実装で具体化した点を記録する。

- **`ui-session.json` の I/O:** worker が `ui-settings.json` と同じディレクトリに書く。規則も同じ
  （0700 ディレクトリ / 0600 ファイル、リンク拒否、一時ファイル→ rename、上限 256 KiB）。IPC は
  `LoadSession` / `SaveSession` を追加し、認可は設定と同じ `SettingsRead` / `SettingsWrite` を使う。
  内容（`UiSession`）はデスクトップが検証し、worker は private なテキストとして扱う（`keymap.json` と同じ分担）。
- **中身:** `SessionSnapshot`（タブ・戻る / 進む）、Recents、Favorites、折りたたんだコレクション、
  開いている一覧ごとの選択（文献 ID）、ナビゲーション / Inspector の開閉。すべて ID だけ。
  ペインの幅は従来どおり `ui-settings.json` に置き、開閉だけをここに置いた（`Settings` の形式を変えないため）。
  検索語は保存しない（検索タブの条件の保存は M6-7 / M6-11）。
- **復元:** ファイルを読み、参照されている文献・添付・注釈が存在するかを daemon から読み取りだけで確かめてから
  `session::restore` を呼ぶ。ネットワーク取得・書き込み・PDF 描画はしない。復元しただけではファイルを
  書き戻さず、次にユーザーが何かを変えたときに保存する。読めない・版が違うファイルは Library から始めて通知する。
  起動中にコレクションが消えた場合は `Workspace::forget` でタブと履歴から除く。
- **ルート:** Import review、Add PDFs、操作レポートはタブではなく、アクティブなタブの上に出す「ルート」とした
  （明示操作の途中経過でオブジェクトではないため）。パンくずの親をクリックするか Close で元のタブに戻る。
  Settings はタブで、Organize & export / API & integrations はその節。
- **一覧の状態:** List / Search タブのフィルタと選択はオブジェクトごとに保持し、タブの切替・戻る / 進むで
  戻す（M6-11 がタブの表示状態を `SavedTab` に移すまでの置き場）。契約どおり、Navigate で置き換わった
  一覧へ戻ると新しいタブで開くが、選択はそのまま戻る。
- **Recents に入るもの:** 文献・PDF・ノート・Split・コレクション・拡張。Library / Trash / 検索結果 / Settings は
  「場所」なので入れない。Favorites は文献とコレクションだけ（`Favorites::allowed`）。
- **折りたたみの境界:** Inspector の既定幅が 380 のまま（§14.4）なので、既定値で Inspector がドロワーになるのは
  幅 1080 未満（220 + 380 + 480）。M6-18 で 320 にすると §9 の 1020 になる。
- **PDF / Split / 拡張タブ:** M6-16 では開く導線を作らず、中身は M6-11 / M6-12 が差し込む（復元されたときは
  その旨と「文献を開く」を表示する）。Note タブは Notes 一覧の「Open in tab」から開ける。

## 16. M6-17（#107）Contextual Actions

ツールバー⑥・右クリックメニュー・Command Palette・ショートカットの操作定義を、既存の
`commands::CommandRegistry` に一本化した。純粋なロジックは `cm_desktop::commands::context`
（テスト: `crates/desktop/tests/contextual_actions.rs`）、GPUI 側は `native/actions_ui.rs`。

- **一つの定義:** コマンド ID・タイトル・説明・アイコン・要件（`Requirement`）はレジストリ、ショートカットは
  `ui::shortcuts::FIXED` とユーザーの keymap（`KeyHints`）、実行可否と理由は `Command::availability` と
  `DisabledReason::text`、実行処理はホストの `dispatch` 一つ。ツールバーのボタン、メニューの行
  （`ActionItem::menu_entry`）、Palette の行はすべて `commands::item` から作る。状態ごとの短いラベル
  （同じ `pdf.add_note` がページでは "Annotate"、テキスト選択では "Add note"）だけを
  `contextual_actions` の表が持つ。
- **Action Context:** フォーカスのある内容領域（一覧・コレクションツリー・PDF）、一覧の選択（なければ開いている
  文献）、表示中のコレクション、開いている PDF とテキスト選択、Trash 表示。ツールバー・メニュー・Palette・
  ヘッダーにフォーカスが移っても変わらない。F6 が領域の枠を通過しただけでは変わらない（一覧から F6 で
  ツールバーへ行ってもツリーの操作にならない）。
- **選択に応じた操作:** 未選択 Add / Import、1 件 Open / Cite / Edit、複数 Tag / Export、コレクション
  Rename / New subcollection、PDF Annotate / Split / Find、テキスト選択 Highlight / Add note / Copy。
  Split（M6-12 #95）は deferred として登録し、理由付きで無効表示する（実行経路はない）。M6-12 が `pdf.split`
  として接続した（§23）。
- **対象の取り込み:** `invoke` が実行時点の対象 ID（文献の集合・コレクション・PDF・テキスト範囲）を
  `Invocation` に取り込み、メニュー・ツールバーはそれを保持する。実行直前に `verify` で再確認し、対象を現在の
  選択で置き換えない。開いている文献のフォームや PDF・テキスト選択に作用する操作は、それが変わっていれば
  `TargetChanged`（"The selection changed; nothing was done"）で何もしない。タグ・コレクション追加・
  エクスポート・ゴミ箱・引用コピーは取り込んだ ID だけに作用する（§4「選択の誤適用防止」）。
- **キーボード:** ツールバーは ←/→ と Tab で移動、↩ / Space で実行、Esc でツールバーに入る前の要素
  （一覧の行・PDF・ツリーの行）へ戻る。Palette の Esc も開く前の要素へ戻す（以前はメインペイン）。
  無効な操作もフォーカスでき、↩ で理由をステータスバーに出す。PDF のページは Tab で到達できる。
  入力欄・IME 中は従来どおり keymap を通さない（`desktop-commands-keymap`）。
- **維持したもの:** 名前変更・サブコレクション作成は Settings のフォームを埋めてフォーカスするだけで、保存は
  ↩ または Save / Create（既存の organization 要求）。エクスポートはファイル選択で確定するまで書かない。
  ネットワークを使う操作は追加していない。Undo はゴミ箱移動と注釈（#88 の規則）だけで、タグ付けなどには
  出さない。

## 17. M6-6（#89）文献ごとの下書き

§4 の「未保存の下書き」の正本を実装した。純粋なロジックは `cm_desktop::drafts`
（テスト: `crates/desktop/tests/drafts.rs`）、GPUI 側は `native/drafts_ui.rs`、操作は
`commands::draft_ids`（テスト: `contextual_actions::draft_actions_follow_the_papers_draft_and_conflict`）。

- **保持:** 詳細フォームの編集は、そのたびに表示中の文献の下書きとしてストアに入る。選択の変更・タブの切替・
  戻る / 進む・検索ヒット・New で別の文献へ移っても下書きは残り、その文献を表示すると（Inspector でも Paper タブでも）
  フォームに戻る。移動で確定も破棄もしない（§10）。フォームを stored と同じ値に戻すと下書きは消える。
  下書きにできない編集（下書きが 100 件ある、1 件 64 KiB / 合計 1 MiB を超える、IME の変換中、DOI 取得で埋めた
  新規フォーム）だけは従来どおり移動を止める（`PaperLoads::block` はこのときだけ使う）。新規（未保存）の文献の
  フォームも 1 件だけ下書きにでき、New で戻る。
- **基準と競合:** 下書きは編集を始めたときの stored の値と `updated_at` を持つ。stored の `updated_at` がそれより
  新しければ（#84 と同じ固定幅 UTC 文字列の比較、`library::is_newer`）競合として扱う。一覧の行は「Conflict」
  バッジ、開いているフォームは赤い帯で示し、⌘S も Save (preview) も書き込まずに差分ダイアログを開く。
  差分はフィールドごとに stored / 下書きの値と「Changed here / Changed elsewhere / Changed in both / Same change」
  を示す。選択肢は次の 4 つで、どれも保存はしない（保存は改めて Save）。
  - Keep my draft: 新しい版を基準に付け替える（三者マージ）。片側だけが変えたフィールドはその値、両側が変えた
    フィールドは下書きの値。
  - Take stored: 同じく付け替えるが、両側が変えたフィールドは stored の値。下書きだけが変えたフィールドは残る。
  - Discard draft: 下書きを捨て、stored を表示する（トーストの Undo で戻せる）。
  - Later: 何もしない。
  フォームに出ない項目だけが変わった場合（ゴミ箱への移動など）も競合として示し、その旨を表示する。
- **保存:** 一覧のバッジ（クリックでメニュー）、行の右クリックメニュー、ツールバー（Draft / DraftConflict グループ）、
  Palette、ステータスバーの「N drafts」一覧から Save draft (preview)… / Discard draft / Resolve conflict… を実行できる。
  Save (preview) は stored を読み直し、変わるフィールドを表で示し、Save を押したときだけ既存の
  `LibraryRequest::Update` を送る（未編集の項目は stored のまま）。フォームの ⌘S は preview を出さずに同じ確認を
  してから保存する。送信後に編集された値はストアから消さない。
- **保存するのはフォームの値（PR #115 のレビュー）:** 開いている文献の Save / ⌘S は、ストアの下書きではなく
  フォームに表示中の値を送る。上限を超えて下書きに入らなかった編集でも同じで、古い下書きが代わりに保存される
  ことはない（判定は `drafts::save_step`、対象は `DraftStore::form_draft`）。ただしその文献が別の場所で
  変わっていた場合、差分ダイアログはストアの下書きを扱いフォームを置き換えるため、保存も差分表示もせずに
  理由を示す（フォームの値はそのまま）。Save (preview) の Save を押したときは stored を読み直し、プレビュー
  を開いた時点より新しい版なら書き込まずに差分ダイアログを開く。読み直しと Update は別のリクエストなので、
  その間（往復 1 回分）に他のクライアントが書いた変更はなお上書きされうる。`LibraryRequest::Update` は
  `Paper` をそのまま運ぶ newtype で任意項目を足す場所がなく、専用のエラーには `ServiceError` の新しい
  バリアント（REST / MCP / CLI / native-host が網羅的に扱う）が要るため、ストレージでの compare-and-set は
  追加だけの変更では入れられず、見送った。
- **保存先:** `ui-settings.json` と同じディレクトリの `ui-drafts.json`（worker が書く、0700 / 0600、リンク拒否、
  一時ファイル→ rename、上限 1 MiB）。IPC は `LoadDrafts` / `SaveDrafts` を追加（追加のみ、認可は
  `SettingsRead` / `SettingsWrite`）。`ui-session.json` は ID だけを持つ規則（§6.5）なので、本文を含む下書きは
  別ファイルにした。編集から 400 ms 後と終了時（GPUI の終了待ち 200 ms 以内）に書く。
- **復元:** 起動時に読むだけで、ライブラリにもファイルにも書かない。壊れたファイル・古い版は通知して空から始め、
  次の変更で置き換える。新しい版・上限超過・worker が拒否したファイル（private でない、リンク）は上書きせず、
  その起動中の下書きはメモリだけに置く。形の合わない項目・重複は捨てて件数を通知する。
- **範囲外:** 終了時の確認ダイアログ、複数ウィンドウ間での下書きの同期、ライブラリのバックアップへの同梱（UI 設定と
  同じく含めない）。

## 18. M6-7（#90）統一検索

純粋なロジックは `cm_desktop::search::unified`（テスト: `crates/desktop/tests/unified_search.rs`）、GPUI 側は
`native/unified_search_ui.rs`（ヘッダーの検索欄・チップ・結果）と `native/search_ui.rs`（要求の送受信・ヒットを
開く処理・PDF 内検索）。daemon / IPC / ストレージは変えていない（`cm_protocol::search` に #46 のパーサ
`query` の再エクスポートを足しただけ）。

- **一つの検索欄:** ヘッダー①の欄が唯一の入口。Search タブにあった Author / Year / Type 欄と「Full text」切替は
  なくなり、Search タブの上部は対象の切替（All / Papers / PDF text / Notes）、フィルタチップ、「+ Filter」、
  スコープの表示（「Searching in Reading list · Search the whole library instead」）になった。
- **何で検索するか:** 文字があれば #18 の全文検索 1 回（対象は `SearchRequest::sources`）。文字がなければ
  チップに合う範囲の文献一覧（従来の表、`LibraryQuery`）。チップのうち DSL で書けるもの（年・PDF あり・タグ・
  コレクション）は DSL の句として付け足し、書けないもの（Type・Author・PDF なし）は先に一覧の問い合わせで
  文献 ID を求め（上限 500、`SearchRequest::papers`）その中だけを検索する。0 件なら検索を送らず「該当なし」と
  表示し、全ライブラリに広げない。500 を超えたら最初の 500 件だけを検索したことを結果の上に明示する。
  コレクションのチップは全ライブラリでは ID、別のコレクションのスコープ内では名前（`collection:"…"`、
  曖昧な名前はサービスの診断を表示）で指定する。
- **DSL:** 入力はそのまま #46 の DSL として送る（上級者は `tag:` `year:` `doi:` `collection:` `has:pdf` を
  直接書ける）。チップは入力欄の文字を書き換えない。訂正候補は入力欄の文字の範囲だけに適用する。
- **インクリメンタル検索:** 入力のたびに世代（`Incremental`）を進め、最後の入力から 200 ms 静かになったら
  送る。表示中の結果は入力した時点で消し、返ってきた結果は現在の世代のものだけを表示する（入力・チップ・対象・
  スコープ・タブの切替で前の要求の返答は捨てる。daemon 側に取り消しの IPC はないので、要求自体は
  `timeout_ms` の範囲で終わる）。IME 変換中は数えない。1〜2 文字の語（`TRIGRAM_MIN_SCALARS` 未満、サービスが
  有界の走査をする語）を含む場合と DSL が未完成な場合は自動では送らず、↩（または「Search now」）で送る。
  ↩ で実行した検索は、チップや対象を変えても短い語を含めて再実行する。
- **結果:** 種類ごとの節（Papers・PDF text・Notes）に分け、PDF のページヒットは文献ごとに 1 件にまとめて
  最初の 2 ページと「N more pages」を表示する（展開でページ番号つきの全ページ）。キーボードは結果の中で
  ↑↓（検索欄から ↓ で入り、先頭で ↑ で欄へ戻る）、→ / ← で展開 / 折りたたみ、↩ で開く（メタデータは文献、
  ページはその PDF のそのページ（従来の #21 の挙動）、ノートはその注釈、まとめた行は最も順位の高いページ）。
  カーソルは行番号ではなく `RowKey`（文献・ページ・注釈の ID）で持つ。ワイヤーフレーム（search.svg）は
  文献ごとの束で描いたが、種類ごとに分ける方を採った（対象の切替と同じ区分で、ページの束は節の中で文献ごと）。
- **スコープ:** `ScopeChip { local, all }`。`local` はアクティブな一覧 / 検索タブのスコープ（それ以外は全
  ライブラリ）、⇧⌘F / チップのクリックで全ライブラリと行き来する。全ライブラリへ切り替えた Search タブは
  元のコレクションを覚えていて「Back to Reading list」で戻れる。切り替えると欄の検索をそのスコープの Search
  タブで実行し直し、別のスコープの結果は表示しない。
- **Search タブの表示状態（M6-11 との契約）:** `SearchViewState { spec, cursor, expanded, scroll }`
  （serde、`deny_unknown_fields`）。シェルは Search オブジェクトごとに持ち、タブの切替と戻る / 進むで条件・
  カーソル・展開・スクロール位置を戻す。結果そのものは保存せず、表示したときに検索し直す（同じ要求の結果が
  まだ表示中ならそのまま使う）。M6-11 はこれを `SavedTab` の追加フィールドとして保存する。
- **検索履歴:** ↩ で実行した検索と、ヒットを開いた検索だけを記録する（打鍵ごとには記録しない）。新しい順に
  最大 20 件、`ui-session.json` の `search_history`（空なら書かない）。この ADR の「ID だけ」の例外で、
  入力した文字とチップの名前を含む。ローカルだけに置き、ヘッダーの時計アイコンのメニューと
  「Clear Search History」（`search.clear_history`）で消せる。
- **コマンド:** `search.run`、`search.target_*`（4 つ）、`search.add_filter`、`search.history`、
  `search.clear_history`、`search.next_hit` / `previous_hit` / `open_hit` / `expand_hit` / `collapse_hit`。
  キーは `SearchResults` コンテキストの ↑↓←→↩ と、`SearchBox`（検索欄の外枠）の ↓ だけで、入力欄そのものの
  キーは奪わない。`search.focus` の説明を「検索欄（文献・PDF 本文・ノート）」に改め、`search.full_text` は
  欄にフォーカスして対象を All にする操作になった。
- **ネットワーク:** 検索はローカルの daemon だけに問い合わせる。外部への通信は追加していない。

## 19. M6-9（#92）Universal Add

文献を追加する入口（手入力・DOI・PDF・フォルダ・BibTeX・RIS）を一つのダイアログ「Add Papers」にまとめた。
純粋なロジックは `cm_desktop::universal_add`（テスト: `crates/desktop/tests/universal_add.rs`）、GPUI 側は
`native/add_ui.rs`。各経路の取り込みは既存の #33 preview / commit、DOI 解決、BibTeX / RIS パーサ、PDF 検査を
そのまま使い、新しいレビュー UI は作らない。

- **一つの入口:** ヘッダー①の「＋ Add」、選択なしのツールバーの Add、⇧⌘N、Palette の「Add Papers…」が
  ダイアログを開く。コマンド ID は #84 の `add.menu` を使い続ける（ユーザーの keymap.json を壊さないため）。
  ⌘N は従来どおり New paper（手入力のフォーム）で、ダイアログの「Enter details manually…」からも開ける。
  ＋ Add のメニュー（New paper / DOI / PDFs / BibTeX / RIS）は廃止した。
- **入力欄は一つ:** 貼り付け・入力された文字を `classify` が分類し、欄の下に何として扱うかを表示する。
  - DOI: `10.…/…`、`doi:`、doi.org / dx.doi.org の URL（正規化は既存の `normalize_doi` を
    `cm_protocol::exchange` から再エクスポートして共有）。出版社の URL のパスにある DOI（`/doi/10.…`、末尾の
    `/full`・`/pdf`・`.pdf` などは除く）。arXiv の ID・URL（`arXiv:1706.03762`、abs / pdf、版番号は除く）は
    arXiv が DataCite に登録している `10.48550/arXiv.<id>` として解決し、arXiv ID を外部 ID に残す。
    複数の DOI（改行・空白・カンマ区切り、重複除去、最大 20）は 1 回の Fetch で 1 件ずつ取得する。
  - DOI を読めない Web リンク: 取得しない（Web ページの取得は範囲外）。理由を示し、「Create with this
    link…」で URL を入れた New paper フォームを開く。http / https 以外（file: など）は拒否する。
  - BibTeX（`@type{` / `@type(` のエントリ、`@comment`・`@string`・`@preamble` は数えない）と RIS（`TY  -`）:
    件数を表示する。daemon が同じパーサで解析する。
  - それ以外の 1〜3 行・500 文字以内の文字列（文字を含むもの）はタイトル。記号・数字だけ、4 行以上の文章、
    制御文字は理由付きで拒否する。1 MiB を超える貼り付けは中身を調べずに拒否し、ファイルとしてのドロップを促す。
- **クリップボード:** 読むのは入力欄での貼り付け（⌘V）のときだけで、ダイアログを開いたときには読まない。
  改行を含む、または 300 バイトを超える貼り付けは 1 行の欄に入れずブロックとして保持し、先頭 6 行を表示する
  （`TextInput::block_paste` と `PastedBlock` イベント。他の欄の動作は変えない）。欄に入力するとブロックは消える。
- **ネットワーク:** 外部への通信は DOI の取得だけで、Fetch metadata（↩）を押したときにだけ行う。ステータスバーは
  取得中「Network: DOI lookup」、それ以外は「Local only」。取得できなければ理由を示す（全プロバイダが
  ネットワークエラー / タイムアウト → オフラインの可能性、Not found、Retry-After 付きのレート制限、HTTP コード、
  取得サービスが動いていない）。何も保存せず、再試行と「Enter details manually…」（DOI を入れた New paper）を
  残す。複数 DOI の一部が失敗した場合は、取得できたものを保存し、失敗した DOI だけを欄に残す。取得中は Stop で
  中止できる。タイトルからのメタデータ検索は行わない。
- **宛先:** ダイアログでコレクション（Combobox、「None (library only)」を含む）とタグ（チップと「+ Tag」の
  一覧、選ぶたびに付け外し）を選ぶ。初期値は表示中の一覧のコレクションとタグ（従来の `bind_destination` と
  同じ）。BibTeX / RIS のバッチと PDF の登録は、追加した時点の宛先に固定する（`Review::destination`、
  `pdf_destination`）。以前は各バッチを preview する時点の一覧の宛先を使っていた。
- **最短の保存:** タイトル・取得した DOI・BibTeX / RIS は preview を作り、`settle` が判定する。完全一致の重複
  （DOI・外部 ID）、重複の可能性（タイトル・著者・年、似たタイトル）、同じ入力内の重複、行のエラー、パーサが
  読めなかったレコード、1 バッチ（既定 100 行）を超える件数のどれもなければ、全行に Create を選んで既存の
  commit を送る。Add を押したことが明示的な決定で、重複がないことを daemon の preview で確かめてから書く。
  行の警告（DataCite で見つからない等）だけでは止めない（レポートに残る）。保存後はトースト「Added “…” to
  Reading list」と Undo（ゴミ箱へ移動。1 件で Inspector に表示中なら Inspector の Trash と同じ経路）。
- **レビュー:** 上のどれかに当たれば、ダイアログを閉じて既存の Import review（⇧⌘I）を開き、理由を帯
  「From Add Papers: 1 entry is already in the library. …」で示す。決定と Commit は従来の画面で行う。
- **ドラッグ＆ドロップ:** ダイアログ全体（とスクリム）がドロップ先で、ドラッグ中は枠を強調する。受け付けるのは
  PDF（複数）、フォルダ 1 つ（「Include subfolders」）、.bib / .ris 1 つ。種類の混在・2 つ以上のフォルダや
  bibliography・その他の拡張子は理由付きで拒否する。「Choose files…」「Choose folder…」はドロップと同じ扱い。
  PDF とフォルダは既存の PDF 検査（Add PDFs）に渡す。PDF の埋め込みメタデータは信頼できない提案なので、
  ファイルごとの確認と preview は従来どおりで、自動保存の対象にしない。Inspector の「Drop PDFs as new papers」は
  「Drop files to add papers」になり、ドロップした内容でダイアログを開く。
- **他の入口:** Palette の「Add Paper by DOI…」はダイアログを開く。「Import BibTeX…」「Import RIS…」（ツールバーの
  Import メニューを含む）はダイアログとファイル選択を開き、選んだファイルはドロップと同じ扱いになる。
  `view.pdfs` は「Go to Add PDFs」に改め、PDF の添付と報告の画面として残す。Inspector のフォームの
  DOI LOOKUP 欄（開いているフォームを埋める）は残す。
- **IPC（追加のみ）:** `ImportRequestUi::ParseText { text, format }`。貼り付けた BibTeX / RIS（上限 1 MiB、
  `MAX_PARSE_TEXT_BYTES`）を `Parse` と同じ retained parse に入れ、以後は `PreviewFile` でバッチを preview する。
  認可は `Parse` と同じ `ImportParseFile`（同じ retained parse を `PreviewFile` が読むため。ファイルは読まない）。
  ストレージ・マイグレーション・protocol version の変更はない。
- **実装で直したこと:** 全バッチを処理し終えた bibliography は、次の追加で「一時停止中」として残さず、
  置き換えるときに「Previous bibliography stopped at …」とも表示しない（`ReviewSessions::pause_file` /
  `replace_file`）。
- **範囲外:** タイトルや URL からのメタデータ検索・Web ページの取得、PDF の自動保存、複数の .bib / .ris の
  一括追加、タグ・コレクションの新規作成（Settings で作る）。

## 20. M6-10（#93）一覧の表示形式とペイン

純粋なロジックは `cm_desktop::list_layout`（表示形式・列の幅と順序・狭い幅・ペインのドラッグ・先読みの判定・
スクロール位置の復元）と `cm_desktop::library`（連続読み込み）、テストは `crates/desktop/tests/list_views.rs`。
GPUI 側は `native/list_view_ui.rs`。daemon / IPC / ストレージ / マイグレーションは変えていない
（`cm_protocol::settings` に `ListLayout` を足し、列順の検証を緩めただけ）。

- **表示形式:** Table（従来の表）/ Compact（2 行: タイトル、著者 · 年 · 誌名と PDF バッジ）/ Cards（グリッド。
  タイトル 2 行、著者 3 名まで、年 · 誌名、下書き・PDF バッジ）。切替は一覧フッターの切替、⌥⌘1 / ⌥⌘2 / ⌥⌘3
  （Linux は Ctrl+Alt+1–3。⌘1–⌘4 は §14.2 のグローバルナビゲーション）、View メニューの「List view」、Palette。
  `Settings::list_layout`（`ui-settings.json`、既定 Table）に保存する。切替は描画だけを変え、選択・検索・
  ソート・先頭に見えていた文献を保つ。行の高さは #87 の `Metrics` から決める（Table は §14.1 のとおり 32 / 24、
  Compact は `row_height × 2 − item_py × 4` = 48 / 40、Cards は `row_height × 4 + gap`）。Cards は幅 220 以上の
  カードを入るだけ並べ（最低 1 枚）、↑↓ は 1 段、←→ は 1 枚動く。
- **切替の置き場所:** §2 のワイヤーフレームは ⑥ に「Table ▾」を描いたが、既定のウィンドウ（1320、Inspector 380）
  で ⑥ はすでに満杯で、足すと右端が切れた。そのため切替は一覧のフッター（件数・ソート表示・Columns… の並び）に
  置き、⑥ からは View メニューで同じ操作をする。⑥ はメインペインが 720 未満のとき操作をアイコンだけにする
  （名前はツールチップとアクセシブルラベル）。以前はドロワー表示のときだけだった。
- **列:** ヘッダーをドラッグして別のヘッダーに落とすと移動、右端の取っ手をドラッグすると幅が変わる。
  幅は `column_widths` が計算した明示的な値で描く（flex にしない）。取っ手をつかんだ時点の描画幅を固定し、
  ドラッグした列がポインタにそのまま追従して、差分はその列より右にある列が受け持つ（右に Title があれば Title、
  なければすぐ右の列。最後の列だけは右がないので Title）。左の列で吸収すると、つかんだ端ではなく列全体が動いて
  しまうため。Title 自身には取っ手を置かない。順序と幅は `ui-settings.json` の `columns` に保存する。`Settings::valid` は既知の 8 列をちょうど
  1 回ずつ含む任意の順序を受け入れるようになった（以前は固定順）。Columns メニューに Move left / Move right
  （ドラッグのキーボード代替）と Reset order and widths（表示する列の選択は保つ）を足した。
- **狭い幅（§9）:** 列は文字列の最小幅まで縮み、それでも入らなければ Journal → Added → DOI → Type → Author →
  PDF → Year の順に丸ごと隠す（Title は隠さない）。隠した数をフッターに出す。保存値は変えない。
- **連続スクロール:** Previous / Next のページ送りを廃止した。keyset で 100 件ずつ読み、表示中の最後の文献が
  読み込み済みの末尾から max(60, 表示行数 × 2) 以内に来たら次のページを先読みする（同時に 1 要求）。
  キーボードで末尾へ動いても同じ判定で読み足す。同じ一覧の読み直し（保存後・Reload・他所での変更）は行を
  画面に残したまま読み、表示位置 + 60 件（最低 1 ページ）が揃った時点で一度に差し替える（位置が飛ばない）。
  フィルタ・ソート・スコープが変わったときは新しい一覧として先頭から読む。
- **ペイン:** ナビゲーションと Inspector の内側の縁に M6-5 の `splitter` を置いた（縁の線を兼ねる）。ドラッグで
  幅を変え（§8 の範囲に加え、メインペインが 480 を下回らない幅まで）、最小幅の半分より内側まで引くと
  折りたたむ（ナビゲーションはレール、Inspector は非表示）。ドラッグを続けて引き戻すと開く。ダブルクリックでも
  折りたたむ。キーボードは ⌘B / ⌥⌘B（既存）、フォーカスした splitter の ←/→（16 px）、Palette の
  Widen / Narrow Navigation・Inspector（20 px）と Reset Pane Widths。ドロワー表示の Inspector はドラッグしない。
- **保存（§4 の表）:** `ui-settings.json` に表示形式・列の順序と幅・ペイン幅・表示密度（既存）、`ui-session.json`
  にペインの開閉（既存）と、新しい `scroll`（開いている一覧ごとの先頭に見えている文献の index。0 は書かず、
  空なら項目ごと省く）。index は文献を特定しないので「ID だけ」の規則（§6.5）に反しない。ドラッグ中は書かず、
  最後の動きから 400 ms 後に 1 回書く。復元（タブの切替・戻る/進む・再起動）は最大 5,000 件まで読んでから
  その行へスクロールする。保存された位置があるときは選択行の中央寄せより優先する。
- **互換性:** `list_layout` のない古い `ui-settings.json` は Table、`scroll` のない古い `ui-session.json` は先頭から。
  逆に新しいファイルを M6-10 より前のアプリが読むと、`list_layout` や並べ替えた列は不明・不正として既定の
  レイアウトに戻る（#87 の `theme` / `density` を足したときと同じ。UI 設定でライブラリのデータは失われない）。
  `ui-session.json` は `scroll` があるときだけ同様に既定の窓になる。
- **Inspector の既定幅:** §14.4 のとおり 320 への変更は M6-18 のまま。Reset Pane Widths は現在の既定（380）に戻す。
- **計測:** 1 万件の連続スクロールを #86 と同じハーネス（`scripts/benchmarks/frame_timing.py`）で測り、
  `docs/validation/ISSUE_93.md` に記録した。ハーネスの `list_pages`（Next › のクリック）は `list_far_wheel`・
  `list_to_end`・`list_compact`・`list_cards` に置き換えた。結果（Linux / Xvfb / lavapipe）: スクロール中の
  フレーム（render → paint）は全フェーズで p95 3.2–14.7 ms と 60 Hz の予算内。末尾への `G` ジャンプは
  新しい 1 画面分の行と Inspector を描くため 1 回ごとに 16.7 ms を超える（p95 26–34 ms）。従来のページ送り
  （Next ›、23–27 ms）と同じ種類の超過で、この変更では最適化していない。

## 21. M6-18（#108）Inspector の再設計

右ペイン⑧を入力フォームから、選択中の文献を読むための Inspector に変えた。純粋なロジック（表示の種類、
セクションと開閉の保存、値の並びとインライン編集の対象、複数選択の要約）は `cm_desktop::inspector`
（テスト: `crates/desktop/tests/inspector.rs`）、GPUI 側は `native/inspector_ui.rs`、コマンドは
`commands::inspector`。daemon / IPC / ストレージ / マイグレーションは変えていない（`cm_protocol::settings`
は `details_width` の既定値だけを 380 から 320 にした）。

- **構成:** Inspector の上部は「Details | PDF」の 2 つのタブ。旧 Info / Notes / PDF のうち Notes は Details の
  「Notes & annotations」セクションになった。PDF ビューアは PDF タブ（M6-11 で PDF タブがオブジェクトタブに
  なるまでの置き場）に残る。`ui-settings.json` に `details_tab: "Notes"` が残っていれば読み込み時に Details と
  Notes セクションへの移動に読み替える（値の範囲は変えていないので古いアプリも読める）。
- **表示の種類（`inspector::mode`）:** 未選択は空状態（「No paper selected」と選び方）。以前は未選択でも
  New paper のフォームが出ていたが、New paper は ⌘N と DOI 取得の手入力フォームから明示的に開いたときだけに
  した。1 件はヘッダーとセクション、複数は要約と一括操作、選択した文献の読み込み中は「Loading paper…」
  （フォームにまだ残っている前の文献を表示しない）。Paper タブは常にその文献。
- **ヘッダー:** タイトル（`font_title`、省略せず折り返す）、著者（3 名まで、以降 et al.）、年 · 誌名。
  操作は Open PDF（主操作、新しい `paper.open_pdf`）、Copy citation（`citation.copy`。M6-14 で「Copy Citation (ACS)」と形式を表示し、隣に「Cite as…」を足した。§25）、Edit（`paper.open`）、
  More（一覧の行メニュー。一覧の選択がこの文献のときだけ出す）。ボタンは §16 と同じく Command Registry の
  `commands::item` から作り、取り込んだ対象を `run_invocation` で実行する（無効なら理由をツールチップと
  ステータスバーに出す）。Open PDF は添付が読み込み中・未添付なら理由付きで無効。下書きがあれば上に警告色の
  帯（Unsaved draft · Review & save… · Discard）、競合なら §17 の赤い帯。
- **セクション:** Metadata、Abstract、Attachments、Collections、Tags、Notes & annotations、Related papers の順に
  M6-5 の新しい部品 `disclosure`（見出し行 32 / 24、シェブロン、右に件数、↩ / Space / クリックで開閉、
  `aria_expanded`）で並べる。既定ではワイヤーフレームどおり Abstract と Notes を畳み、320 px で操作と Metadata・
  添付が最初に見えるようにした。件数は読み込み中は「…」。
  - 開閉は `ui-session.json` の `inspector: {"collapsed": [...]}`（セクション名。既定のままなら書かない）に保存
    する。§4 の表ではペイン幅などは `ui-settings.json` だが、そちらは `cm_protocol::settings::Settings`
    （`deny_unknown_fields`、daemon が検証）で、項目を足すとプロトコルの型を変えることになる。ツリーの展開状態
    （§15）と同じ種類の private な UI 状態なので、デスクトップが形式を持つ `ui-session.json` に置いた。知らない
    名前（新しいアプリが足したセクション）は読み込み時に捨て、ファイル全体を読めなくはしない。
  - **直接移動:** ツールバーの「Sections ▾」メニュー、Palette の `inspector.show_metadata` … `show_related`
    （7 つ）と Expand / Collapse all。移動は畳まれていれば開き、Details を表示し、そのセクションの先頭へ
    スクロールする（`ScrollHandle::scroll_to_top_of_item`。末尾に近いセクションは内容の終わりまでで、見出しが見える位置になる）。注釈の検索ヒット・Note タブの「Show in paper」・
    `pdf.show_annotations` も Notes セクションへの移動になった。既定のキーは付けていない。
  - **空状態（取得していないものを表示済みにしない）:** Metadata は値のない項目を「—」で示し、選ぶと入力できる。
    Abstract は「No abstract — select to add one」、Attachments は「No PDF attached.」と Attach PDF… / ドロップ先、
    Collections は「Not in any collection.」、Tags は「No tags.」。Related papers は「Not available yet.」と、引用
    データを持たないので何も取得も推測もしないことを示す（関連文献の機能は M7 の Citation Graph 以降）。
  - **Metadata:** 種類・DOI・日付・巻・号・ページ・URL・言語・引用キー（編集可）と追加日・更新日（読むだけ）。
    §19 で残した DOI LOOKUP（取得結果は import preview で開く）はこのセクションの末尾に置いた。
  - **Attachments:** 添付ごとにファイル名（長い名前も省略せず折り返す。PDF タブの一覧も同じ）、大きさ、
    Open。Open はその添付を PDF タブで開くので、本文 PDF と Supporting information を個別に開ける。ストレージ
    には添付の種類（本文 / SI）がないため、ファイル名だけを示し、種類を推測して表示しない。
  - **Collections / Tags:** 文献の所属をパス（「Thesis › Chapter 2」）とタグのバッジで示し、Collections… /
    Tag のメニューで付け外しする。どちらもメニューを開いた時点の文献 ID に作用し（`MenuAction::Member`、
    既存の Tags メニュー）、従来のチェックボックスと同じく選んだ時点で保存される（organization 要求、変更なし）。
    ゴミ箱の文献には出さない。
  - **Notes & annotations:** 従来の Notes タブの内容（一覧、AI 注釈の確認、未配置の注釈の配置、Undo / Redo、
    Open in tab）。行を選ぶとその PDF のそのページを PDF タブで開く（`ann_open`、従来どおり）。
- **インライン編集:** 値の行はタブストップで、クリック・↩・Space でその値だけが入力欄になる。↩ で確定、Esc で
  編集を始めたときの値に戻す、Tab / ⇧Tab で次 / 前の値（ヘッダー → Metadata → Abstract の順、畳まれた
  セクションは開く）、フォーカスが外れたら確定。Edit（`paper.open`、一覧での ↩）はタイトルの編集から始める。
  Details の中では ↑↓ で値・見出し・ボタンの間を移動する（M6-5 の Tree の ↑↓）。
  - 入力欄は従来の詳細フォームの欄そのもので、打鍵ごとにその文献の下書き（§17）に入る。「確定」は編集を
    終えるだけで保存しない。保存は帯の Review & save…（`draft.save` の preview）か ⌘S（§17 の競合確認つき）、
    破棄は Discard（Undo つき）。preview してから保存する原則（§10）は変わらない。
  - **誤適用の防止（§4 / §16）:** 値の行は描いた時点の文献 ID を持ち、`inspector::begin_edit` が表示中の文献と
    違えば `TargetChanged`（「The selection changed; nothing was edited」）で何もしない。複数選択中・処理中も
    始めない。別の文献を表示した時点で編集は終わり、描かれていない入力欄にフォーカスが残っていれば Inspector
    に移す（見えない欄への打鍵が別の文献の下書きにならない）。ゴミ箱の文献は従来どおり編集できる。
- **複数選択:** 「N papers selected」、一括操作 Copy N citations（`citation.copy`。M6-14 で「Copy 3 Citations (ACS)」と「Cite as…」。§25）、Export…、Tag、More（行メニュー:
  コレクションへの追加、Favorites、Trash）。共通情報は読み込み済みの行だけから計算する（年の範囲と年のない
  件数、種類・誌名が同じか何種類か、PDF のある件数、未保存の下書きの件数）。コレクションとタグは比較しない
  （行に含まれず、文献ごとに要求が要るため。その旨を表示する）。選択の一覧は 50 件まで。単一文献の編集は
  出さない。
- **幅（§14.4）:** `Settings::default().details_width` を 320 にした（範囲 300–700 は同じなので移行は不要。
  保存済みの 380 などはそのまま）。Reset Pane Widths は 320 に戻す。既定の幅で Inspector がドロワーになるのは
  ウィンドウ幅 1020 未満（§9。§15 の 1080 は終わり）。ヘッダーの操作は折り返し、タイトル・添付名は省略しない
  ので、ドロワー（680 幅）でも欠けない。
- **ツールバー（§20 の補足）:** 下書きのある文献ではツールバーの操作が 5 つになり、メインペイン 780（既定の
  1320 幅）でも右端が切れた。ラベルを消す幅を「720 + 120 × (操作数 − 3)」にした（`list_layout::compact_toolbar`）。
- **範囲外:** Related papers の中身（M7）、添付の種類（本文 / SI）の保存、複数選択でのコレクション・タグの比較と
  一括編集、PDF タブのオブジェクトタブ化（M6-11）。

## 22. M6-11（#94）Universal Object Tabs と PDF ワークスペース

PDF を Inspector の第 2 タブから、オブジェクトタブ（`ObjectRef::Pdf`）の中身に移した。純粋なロジック（タブごとの
表示状態、PDF のページ履歴、Focus mode、目次の現在の節、描画してよいタブ）は `cm_desktop::shell`（`TabView`、
`Workspace::set_view` / `duplicate`）と `cm_desktop::shell::pdf`（テスト: `crates/desktop/tests/object_tabs.rs`）、
GPUI 側は `native/pdf_tab_ui.rs`（PDF タブ・目次・注釈サイドバー）と `native/pdf_viewer_ui.rs`（ビューア）。
コマンドとキーは [desktop-commands-keymap の #94](desktop-commands-keymap.md#94-pdf-tabs-page-history-and-focus-mode)。

- **既に満たしていたもの:** 1 本のタブストリップ（Library / Collection / Paper / PDF / Search / Note / Settings）、
  `ObjectRef` による識別と再利用・明示的な複製（§6.1–6.2、M6-15 / M6-16）、閉じる・再度開く・固定・⌃Tab
  （§6.3、§7、M6-16）、順序・固定・アクティブ・履歴の保存と復元、消えた対象の代替（§6.5、§15）、一覧の選択と
  スクロール位置の保存（§15、§20）、M7 拡張の識別子と未登録 kind の扱い（§6.1 の `ExtensionRef`、`EXTENSIONS`）。
  M6-11 はこれらを変えず、足りなかった表示状態と PDF の中身を足した。
- **タブごとの表示状態（§4 の表）:** `Tab::view: TabView` を足した。今は PDF タブの `PdfView { page, zoom, turns,
  history }` だけを持つ（ページは 0 始まり、ズームは Fit width / Fit page / 整数 %、回転は 1/4 回転の数）。
  タブを閉じて再度開く・複製する・再起動で復元するとそのタブと一緒に戻り、タブが別の対象を表示したとき
  （Navigate、復元時の代替、起動中の削除）は捨てる。`SavedTab::view` は既定値なら書かない
  （`skip_serializing_if`）ので、PDF の状態を持たないセッションは M6-11 より前のアプリもそのまま読める。
  持つセッションを古いアプリが読むと `deny_unknown_fields` で既定の窓に戻る（§6.5 で許容した扱い）。
  数値だけなので「ID だけ」の規則（§6.5）に反しない。読み込み時はページ 100,000、ズーム 25–400 %、回転 0–3 に
  切り詰める。
- **一覧と検索の表示状態:** 一覧・検索結果は従来どおりホストが対象（`ObjectRef`）ごとに持つ（§15。一覧は複製
  できないので対象ごと＝タブごと）。M6-11 はそのソート（`LibrarySort`。新しい一覧は最後に選んだソート
  `Settings::sort` から始まり、以後はタブごと）と Search タブの `SearchViewState`（条件・カーソル・展開・
  スクロール、§18 の契約）と ↩ で実行したかどうかを `ui-session.json` の `views`（`SavedListView`、既定なら書かない）
  に保存する。選択とスクロール位置は §15 / §20 の `selections` / `scroll` のまま。§18 が予定した `SavedTab` ではなく
  `UiSession` に置いたのは、ホストの状態が対象ごとで、`SearchViewState` が `f32` を含み `Workspace` の `Eq` を
  崩すため。Search タブの検索語は検索履歴（§18）と同じく入力した文字を含む例外で、ローカルだけに置き、タブを
  閉じれば次の保存で消える（Clear Search History は開いているタブの条件を消さない）。同じスコープの Search タブを
  複製した場合は条件を共有する（既知の制約。複製してもタブごとに別の条件にはならない）。
- **下書き（§4、§17）:** タブは下書きを持たない。PDF タブもその文献を `show_paper` で表示し、下書きは M6-6 の
  ストアだけにある。PDF タブ・Paper タブ・Inspector が同じ下書きを示す。
- **PDF タブ（§2 の ⑦⑧）:** アクティブな PDF タブがあるときだけビューアを 1 つ作る。作るときはタブの `PdfView`
  から、離れるとき（タブの切替・閉じる・ルートの表示）はビューアの状態をタブへ書き戻してビューアを捨て、ページ画像は
  メッセージポンプで GPU から解放する（#85 の経路）。非アクティブな PDF タブは状態だけを持ち、復元しても
  アクティブなタブ以外は描画しない（`shell::pdf::renders`）。同じ PDF の 2 つのタブは、それぞれのページで
  切り替えるたびに描画し直す（キャッシュは共有しない。描画の上限は 1 本分のまま）。
  - **変更の保存（PR #121 のレビュー）:** 個々の操作が保存を予約するのに頼らず、メッセージポンプが 250 ms ごとに
    `ui-session.json` に書く内容のハッシュを最後に書いた（予約した）ものと比べ、違えば通常の 600 ms 遅延の保存を
    予約する（`SessionFingerprint`。PDF のページ・ズーム・回転、検索語・チップ・カーソル、一覧のスクロールなど
    保存するすべての値が対象）。終了時は遅延中の保存か未検出の変更を書き、下書きと同じく最大 180 ms 待つ。
    一覧のソートは既定値と同じでもそのまま書く（既定値が後で変わっても、その一覧のソートは変わらない）。
    表示されていない一覧の状態は空として書かない: アクティブな一覧・検索の状態を窓から読むのは、それが表示されて
    いる（ルートに覆われていない）ときだけで、ルートを出すときにその状態を保持し、それ以外は保持した状態を書く。
    保存したスクロール位置の復元中は、その位置を書く。
  - Inspector の「Details | PDF」は Details だけになった。`ui-settings.json` に `details_tab: "PDF"` があれば
    Details として読む（値の範囲は変えない）。Inspector の下にあった「Drop files to add papers」（§19）は
    Attachments セクションへ移した。
  - **PDF を開く導線は 1 つ:** Inspector の Open PDF と添付の Open、行のダブルクリック（§3.2）、検索ヒット、
    `paper://` リンク、注釈の選択、Note タブの Show in PDF、PDF コマンド（`pdf.find` など、開いている文献の PDF）は
    すべて `open_pdf` で、その添付の PDF タブを再利用し（§6.2）、ページ指定は PDF のページ履歴に記録する。
    PDF がない文献は Paper タブを開き、上部に「No PDF is attached to this paper.」と Attachments セクションを開く
    （#94）。添付の一覧がまだ届いていなければ文献を表示して、届いた時点で決める。
  - **起動中に添付が消えた:** その文献の添付一覧に PDF タブの添付がなければ「This PDF is no longer attached」と
    Open paper を出す。描画用のファイルが消えた・壊れた場合は従来どおりビューアの文書エラー（MissingOrCorrupt）。
    復元時に消えていれば §6.5 のとおり同じ文献の Paper タブに置き換えて通知する。
  - タブ名とパンくずはファイル名（「tanaka-main.pdf — 論文名」）。ファイル名はその起動中に読んだ添付一覧から
    引くだけで、保存しない。
- **操作の対象（§4 / §16）:** PDF タブの Action Context は、タブの文献がフォームに読み込まれてからだけ PDF を
  持つ（読み込み中は Find / Annotate / ページ履歴などが「PDF を開いて」の理由で無効）。注釈・ノートは常にタブの
  添付に作る（以前の `host.selected` ではない）。PDF タブの「選択」はその文献で、Cite / Open は一覧の選択に
  作用しない。
- **目次（outline）:** PDFium の bookmark を文書の最初の描画と一緒に読む。`RenderRequest::outline`（追加のみ、
  ワイヤでは `#[serde(default)]`）が真のとき daemon は同じ直列 worker に `cm_pdf` の `Operation::Outline` を
  続けて投入し、`RenderedPage::outline` に平坦化した `OutlineItem { title, depth, page }` を返す。深さ優先、
  2,000 項目・深さ 16・題名 300 文字・訪問 10,000 回まで（壊れた PDF のループで止まる）。行き先は直接の
  Dest か同じ文書への GoTo だけで、URI や別ファイルはページなしの項目として表示する（押せない）。読めなかった
  場合は空の目次（「This PDF has no outline.」）になる。目次は文書ごとにその起動中だけ覚え、ページの左（幅 200）に
  出し、現在の節（ページ以前で最後の項目）を強調する。項目のクリック・↩ はページ履歴に記録するジャンプ。
  IPC は Render の任意フィールドの追加だけで、認可は Render と同じ（`PdfRender`）。REST の描画は目次を求めない。
  ストレージ・マイグレーション・protocol version の変更はない。
- **PDF のページ履歴（§6.4）:** タブごとの `PageHistory`（戻る・進む各 50 件）。記録するのはジャンプ（目次、
  ページ欄、先頭 / 末尾ページ、vim の gg / G、検索ヒット、PDF 内検索の一致、注釈、リンク）で、‹ / › と J / K の
  ページ送り・スクロールは記録しない。新しいジャンプで進む側は消える。⌥← / ⌥→（ページにフォーカスがあるとき）と
  ツールバーの ← / → で辿り、⌘[ / ⌘] はアプリ全体の履歴のまま。ページ履歴はアプリ全体の履歴に入らない。
  保存した位置への復帰（復元・タブの切替）は記録しない。
- **Focus mode（§9）:** ⇧⌘↩ または PDF ツールバーの Focus で、そのタブのナビゲーション・目次・注釈サイドバーを
  隠す（ツールバーとタブストリップは残し、オンの間はボタンに「Exit focus」）。保存値（`SavedPanes`、幅）は
  変えず、保存もしない。別のタブへ移ると終わる（`FocusMode::follow`）。
- **注釈サイドバー（⑧）:** PDF タブでは Inspector の位置（幅・開閉・ドロワー・⌥⌘B は Inspector と共通）に
  「Annotations」を出す。中身は Inspector の Notes & annotations と同じ関数・同じ状態（`self.ann`）をこの添付に
  限ったもので、どちらで作成・選択・Undo しても両方が同じものを示す。「Page | All」でこのページだけに絞れる
  （未配置の注釈は常に出す）。カードを選ぶとそのページへジャンプする（ページ履歴に入る）。
- **選択時のフローティングツールバー:** ドラッグを終えたテキスト選択の最後の文字の下に、M6-17 の
  `contextual_actions(Group::PdfText)`（Highlight / Add note / Copy）と Cite（`citation.copy`。M6-14 で「Cite (ACS)」）を Command Registry
  から出す（`commands::item` で可否・理由・ショートカット・取り込んだ対象。実行は `run_invocation`）。ページの
  右端で切れないよう幅 400 を確保する。PDF ツールバーの Copy はこちらへ移した（⌘C と ⑥ の Copy は従来どおり）。
- **計測（M6-2 / M6-3）:** フレーム記録に `tab_switch` span（タブが変わる → その後に描いた最初のフレームの終わり）を
  足し、`scripts/benchmarks/frame_timing.py` を PDF タブに合わせた（Expand の代わりに Focus mode、ページ欄の座標、
  `--tabs` 本の PDF タブを開く `pdf_tabs_open` と ⌃Tab で全タブを巡る `tab_switch`、GUI と papersd の `ps` RSS）。
  結果は `docs/validation/ISSUE_94.md`。
- **M7 拡張の接続点:** 拡張は §6.1 の `ExtensionRef` と `EXTENSIONS` への kind の登録でタブになる。表示状態は
  `TabView` に拡張ごとの任意フィールド（`#[serde(default, skip_serializing_if)]`、数値と ID だけ、上限付き）を
  足して持たせ、`TabView::for_object` でその kind のタブにだけ残す。ツールバー操作は M6-17 の Command Registry に
  コマンドを登録し、`Group` を足して ⑥ とフローティングツールバーに出す。Literature Matrix / Figure Board /
  Citation Graph / AI 連携そのものは作っていない。
- **Split View（M6-12）との契約:** （M6-12 が §23 のとおり実装した。）`ObjectRef::Split` と復元規則（§6.1）は変えていない。Split は左右それぞれに
  `PdfView` を持つ想定で、M6-12 が `TabView` に追加する。今のビューアは 1 本だけ描くので、Split は 2 つ目の
  ビューアを持つ必要がある（`renders` の規則は「表示されている面だけ」に広げる）。
- **範囲外:** Split View の中身（M6-12）、タブのドラッグでの並べ替え（M6-19）、タブストリップがアクティブな
  タブまで自動でスクロールすること（溢れたタブは横スクロールで探す。M6-16 のまま）、M7 機能。

## 23. M6-12（#95）Split View

2 つの PDF（2 本の論文、または 1 本の論文の 2 か所）を 1 つのタブ（`ObjectRef::Split { left, right }`）に左右に
並べる。純粋なロジック（各側の表示状態、フォーカスされた側、スクロール同期、組む相手、開いた PDF が入る側、
M6-19 用のフック）は `cm_desktop::shell::split`（テスト: `crates/desktop/tests/split_view.rs`）、GPUI 側は
`native/split_ui.rs`（Split タブ・バー・各側の枠）と `native/pdf_viewer_ui.rs`（2 つのビューア、共有キャッシュ）。
コマンドとキーは [desktop-commands-keymap の #95](desktop-commands-keymap.md#95-split-view)。
ワイヤーフレームは [split-view.svg](../design/shell/split-view.svg)。

- **開き方:** PDF タブで ⌘\（`pdf.split`、PDF ツールバー⑥の Split、Palette「Split View」）。左はそのタブの PDF、
  右は直前に表示していた別の PDF タブの PDF（アプリ全体の履歴を新しい順にたどり、まだ開いているもの。履歴に
  なければ隣の PDF タブ。`split::partner`）。別の PDF タブがなければ同じ PDF を左右に出す。同じ PDF を 2 か所で
  比べたいときは Palette「Split View: This PDF Twice」（`pdf.split_same`）。相手を明示するには、別の PDF タブの
  タブメニュー「Split View with Current PDF」（アクティブな PDF が左、そのタブが右）。どの場合も各側はその元の
  タブのページ・ズーム・回転・ページ履歴から始まり（`Workspace::open_split`）、元のタブはそのまま残る。同じ組
  （左右の順序込み）の Split タブが開いていればそれを再利用し、その時点の表示を保つ（§6.2 の Reuse）。上限 32 タブ
  のときは開かずに知らせる。Split タブは複製できる（§6.1）。
- **表示状態（§4 の表の「タブの表示状態」）:** `TabView::split: SplitView { left: PdfView, right: PdfView, sync,
  focus }`。各側は PDF タブと同じ `PdfView`（ページ・ズーム・回転・ページ履歴、範囲の切り詰めも同じ）。
  数値と ID だけで、既定値（両側 1 ページ目・幅合わせ・同期オフ・左にフォーカス）なら書かない。複製・閉じる /
  再度開く・再起動で左右とも戻り、別の種類のタブへは付かない（`TabView::for_object`）。`SavedTab::view` の
  追加フィールドなので Split を持たないセッションは #95 より前のアプリでも読め、持つセッションを古いアプリが
  読むと `deny_unknown_fields` で既定の窓に戻る（§6.5 で許容した扱い）。
- **フォーカスされた側:** Split タブでは片側が「キーボードを持つ側」（`SplitView::focus`）。キーボード、
  PDF 内検索バー、注釈バー（色・Highlight・Note・Undo / Redo）、選択時のフローティングツールバー、注釈
  サイドバー⑧、Action Context（§16）と PDF コマンド（Find、Zoom、Rotate、Page Back など）はすべてこの側に
  作用する。フォームが読み込む文献もこの側の文献（`Tab::focus_object`、`loads::form_paper` に渡す）なので、
  注釈の作成・変更・削除と Undo / Redo は、この側の文献がフォームに読み込まれてからだけ、その文献にだけ入る
  （§22 の `pdf_action_paper` / `pdf_tab_writable` をそのまま使う）。もう片側をクリック（どこでも）すると、
  そのクリックの処理より前にその側へフォーカスが移る（capture フェーズ）。⌥⌘O（`pdf.split_other_pane`）、
  Split バーの Other side、Tab でもう片側のページ欄やページへ移ったときも同じ。左右で文献が違えば移った側の
  文献を読み込み、その間は書き込み系が無効になる（PDF タブで文献を読み込み中のときと同じ）。左右が同じ文献
  なら読み込みはない。フォーカスは保存する（再起動後も同じ側）。
- **各側で独立するもの:** ページ・ズーム・回転・ページ履歴（⌥← / ⌥→ とツールバーの ← / →）、テキスト選択、
  PDF 内検索。検索はその側（タブと側の組）に属し、もう片側へフォーカスが移るとその側のビューアに一時保管
  （`ParkedFind`: 検索語、バーの開閉、現在の一致のページ）される。保管中も一致箇所は自分の描画済みのページに
  印を付け、フォーカスが戻ると同じ検索語で検索し直して、カーソルはそのページから続ける（最初の一致へは
  飛ばない）。注釈はフォーカスされた側ではフォームの一覧（§22 と同じ状態）、もう片側では同じ文献なら同じ一覧、
  別の文献ならその文献の最後に読んだ一覧（フォーカスが離れるときに写し、なければ一度だけ読む）を描く。
  もう片側で注釈を選んだり書いたりすることはない（クリックすればまずその側へフォーカスが移る）。
- **2 つのビューアと共有キャッシュ（#85 / M6-2 の予算）:** フォーカスされた側のビューアは従来どおり
  `LibraryView::viewer`、もう片側は `split_peer`（それぞれのフォーカスハンドルとページ欄を持ち、フォーカスが
  移ると入れ替わる。作り直さない）。ページ画像はウィンドウに 1 つの `page_cache`（`RenderCache`、予算は
  PDF 1 本分の 64 MB / 48 枚のまま）に入り、両側で共有する。キーは添付・ページ・描画倍率に回転を加えた
  `RenderKey { turns }`（回転はクライアント側で行うため、回転の違う 2 側は別の画像）。同じ文書・倍率・回転の
  ページはもう片側の画像をそのまま描き、もう片側が要求中のページは二重に要求しない。描画の返事は窓全体で
  一意な serial で要求した側にだけ戻し、ページの寸法・文字・ラベル・ページ数・文書エラーは同じ文書を表示する
  両側に配る。キャッシュから外すのは、残ったどの側も表示していない文書（`RenderCache::retain`）と、回転を
  変えた側の古い回転のうちもう片側が使っていないもの。描画するのは表示中のタブの側だけ
  （`pdf::rendering_panes`。ルートで覆われている間や非アクティブな Split タブは状態だけ）。予算を 2 倍にしない
  理由: 各側は幅が半分なので同じページの画像は約 1/4 の画素で、2 側の表示ページと前後 1 ページずつが
  1 本分の予算に収まる。計測は [ISSUE_95](../validation/ISSUE_95.md)。
- **スクロール同期（`pdf.split_sync`、⌥⌘S、Split バーの Sync scrolling）:** 既定はオフで、Split タブごとに
  保存する。位置は「先頭に見えているページの番号 + そのページを過ぎた割合」（`pdf_viewer::page_position`）で、
  ズームやページの大きさが違っても 1 ページ動けば相手も 1 ページ動く。相対同期で、オンにした時点の左右の
  ずれ（例: 3 ページ目と 7 ページ目）を保つ。毎フレーム、片側だけが動いたときにもう片側を同じページ数だけ
  動かす（`ScrollSync::follow`。両側が同時に動いたとき、相手がまだレイアウトされていない・保存ページの適用待ち
  のとき、前のフレームでレイアウト前だった側は動かさない）。同期で動かした側の次のフレームの位置は「自分の
  移動」として扱わないので、文書の末尾で切り詰められても先導側を引き戻さない。ページ欄・目次以外のジャンプ
  （検索ヒットなど）でも相手は同じだけ動く。
- **非同期の返事と保留中の作業（PR #121 の教訓）:** ページジャンプ（`PendingJump`）と PDF 内検索はタブと側の
  組に属し、同じ添付を表示するもう片側は取らない。その側が描画前に離れたら、その側の保存表示へ入れる。
  描画の返事は要求した側の serial と一致したときだけ使う。開いた側でのマウス移動・ボタンを離す処理は、その
  要素の側がフォーカスされているときだけ働く（もう片側の「外で離した」処理がフォーカス側のドラッグを
  終わらせない）。フォーカスの切替は添付一覧待ちの「Open PDF」を捨て、読み込み中の別の文献の返事が新しい側の
  フォームを置き換えないよう `PaperLoads::navigated` を呼ぶ。
- **PDF を開く導線（§22）:** 検索ヒット・注釈カード・`paper://` リンク・サイドバーなどの `open_pdf` は、
  アクティブな Split タブのどちらかの側がその PDF（文献と添付の両方が一致）を表示していれば、その側（フォーカス
  側を優先）へフォーカスを移してそこでジャンプし、別の PDF タブを開かない（`SplitView::side_showing`）。
  そうでなければ従来どおりその添付の PDF タブ。
- **添付が消えた・文献の読み込み中:** 復元時に片側の添付がなければ、そのタブは残った側の PDF タブになり、
  その側のページ・ズーム・回転・ページ履歴を引き継ぐ（`TabView::for_replacement`、§6.5。両側ともなければ閉じる）。
  起動中に削除された場合（`Workspace::forget`）も同じで、`forget` も Split を左右の PDF の有無で判定するように
  した。置き換え先は常にその Split 自身の `PdfRef` で、別の文献へ付け替えることはない。起動中に片側の添付が
  文献の添付一覧から消えた場合は、その側だけ「This PDF is no longer attached to the paper.」と Open paper を出す
  （フォームの文献ならその一覧、そうでなければその起動中に最後に読んだその文献の一覧で判定。Split を開くとき
  に右側の文献の一覧を一度読む。読んでいなければ判定しない）。ファイルが壊れた・読めない場合はその側だけ
  ビューアの文書エラー。復元時の通知は「n Split View(s) lost a PDF that is no longer attached and show the other
  PDF」。
- **Split バーと各側の枠:** Split タブの上に「Split View」バー（Sync scrolling、Swap sides、Close split、
  Other side、Focus mode、注釈サイドバー）を出し、各側の上にファイル名と論文名、Left / Right を出す。
  フォーカスされた側は枠の上辺をアクセント色にして名前を強調する。各側のツールバーは半分の幅に 1 行で
  収まるよう、ページ送り・ページ欄・ズーム・幅合わせ・ページ履歴だけにした（Fit page と回転は Palette、
  目次は出さない — `pdf.toggle_outline` は Split では「The outline is not shown in Split View」で無効）。
  Swap sides（`pdf.split_swap`）は左右の PDF を各自の表示ごと入れ替え、キーボードは同じ PDF に残す。
  Close split（`pdf.split_close`）はそのタブをフォーカス側の PDF タブ（その表示のまま）にする。Back で Split に
  戻れる（アプリ全体の履歴に残る）。Focus mode（§22）は Split タブでも同じく働く。
- **各側の表示の付け替え（PR #122 のレビュー）:** Swap sides・Close split・側への PDF の差し込み（M6-19 の
  フック）・削除後の置き換え・Navigate は、タブの各側に属する保存表示そのものを付け替える。左右が同じ添付だと
  （タブ・側・添付）の組は変わらないので、`Tab::pane_epoch`（保存しない世代番号）をこれらの操作だけで進め、
  ビューアは作られたときの世代を持つ。世代の違うビューアはその枠に使い回さず、その表示をタブへ書き戻さず
  （`viewer_current`）、その側の保留ジャンプと検索も捨てて、新しい保存表示から作り直す。自分の表示の保存
  （`set_view` / `update_split`）とフォーカスの移動では世代は変わらない。フォーカスの移動は毎回、離れる側の
  ために要求した文献の読み込み（`PaperLoads::navigated`）と、添付一覧待ちのヒット・リンクの続き
  （`find_search.open`）を無効にしてから、新しい側に読み込みが要るかを決める。フォーカスされた側の変更は、
  側の切替（`focus_split_side`）でも、Split の識別子が変わらない操作（同じ PDF を「Show in Right Side」で
  入れ直す、Swap sides）でも、すべて一つの `reconcile_focused_paper` で終わる。`shell_go` はタブ・対象に加えて
  フォーカスされた側（`Tab::shown_key`）の変化でも `enter_active` を呼ぶ。
- **M6-19（#109）への接続点:** `Workspace::set_split_side(tab, side, pdf, view)`（純粋。指定した側をその PDF と
  表示に置き換え、もう片側は保ち、その側にフォーカス。Split 以外は `TabError::NotSplit`）と、それを呼ぶ
  `LibraryView::place_in_split(source_tab, side)`（`source_tab` が PDF タブのときだけ、その位置の表示で入れる）。
  M6-19 はタブを Split の左右の側へドロップしたときにこれを呼べばよい。今はタブメニューの「Show in Left / Right
  Side of Split View」（Split タブを表示中に別の PDF タブのメニュー）がこの経路を使う。M6-19 でタブを左右の
  ペインへドロップしたときもこの経路を通る（§26）。
- **ワイヤーフレームとの違い:** 注釈サイドバーは非表示から始めず、PDF タブ（§22）と同じく Inspector の開閉
  状態に従う（⌥⌘B で隠せる。種類ごとのペイン状態を増やさないため）。左右の幅は半分ずつで、境界のドラッグでの
  変更は作っていない。
- **範囲外:** タブのドラッグ & ドロップ（M6-19）、左右の幅の変更、3 つ以上の分割、Note や Paper を並べる Split
  （識別子は PDF の組だけ、§6.1）、Split ごとの目次、M7 機能。

## 24. M6-13（#96）スマートコレクション

スマートコレクションは、名前を付けて保存した Search タブの検索である。
- メンバーは保存せず、papersd が一覧のページごとに評価する。保存形式と評価は
  [library-organization-query の Smart collections](library-organization-query.md#smart-collections96--m6-13)
  を参照。
- 純粋なロジック（保存できるか、定義の作成、Search タブへの展開、ドロップの拒否、変化の分類、復元時の存在判定）は
  `cm_desktop::smart` にある。テストは `crates/desktop/tests/smart_collections.rs` とモジュール内のテスト。
- GPUI 側は `native/smart_ui.rs` にある。
- コマンドは [desktop-commands-keymap の #96](desktop-commands-keymap.md#96-smart-collections) を参照。

### 識別子と表示

- **識別子:** `Scope::Smart(SmartCollectionId)` で、タブは `ObjectRef::List(Scope::Smart(id))` になる。
  - 名前ではなく ID なので、名前の変更やクエリの編集をしても、タブ、Favorites、Recents、
    一覧の保存表示（並べ替え、スクロール、選択、§20 の表示形式）はそのまま残る。
  - Search タブのスコープには使わない。`Scope::searchable` は Smart を Library に変える。
    「このスマートコレクションの中を検索」はない。
  - `Search(Scope::Smart)` を含むセッション（手で編集したファイル）は、そのタブを閉じる。
  - `Scope::Smart` を持つセッションを #96 より前のアプリが読むと、セッション全体が不正になり既定の窓に戻る。
    これは §6.5 で許容した扱いで、#95 の Split と同じ。
- **ツリー:** ナビゲーションの COLLECTIONS と Trash の間に「SMART COLLECTIONS」節を置く。
  - アイコンは `folder-search`（Lucide）で、普通のコレクションと見分けられる。
    評価できない定義には警告アイコンを出す。
  - ツールチップには定義の要約（検索テキスト、対象、条件）かエラーの理由を出す。
  - クリックで開き、⌘クリックで新しいタブに開く。右クリックのメニューは Open、Open in New Tab、Favorite、
    Edit Query…、Rename…、Delete…。
- **一覧の見出し:** スマートコレクションの一覧の上に見出しを出す。
  - 見出しにはアイコン、定義の要約、Edit query / Rename / Delete のボタンを置く。
  - 「Papers appear here when they match the query; it cannot be added to by hand.」と書く。
  - 定義が評価できないときは、エラーの理由を表示する。一覧は空のままで、全件に広げない。

### 作成と変更

- **作成:** Search タブの「Save as Smart Collection…」（`search.save_smart`）で作る。
  - 定義は、今の検索テキスト（正準形にする）、対象、チップ、スコープのコレクションから作る。
  - 次の場合は無効になり、理由を出す。
    - Search タブではない。
    - 条件がない（全件になる）。
    - Trash の検索。スマートコレクションは active な論文を一覧するため。
    - 検索テキストが解析できない。
  - 名前の入力欄には、検索テキストから作った候補（60 文字まで）を入れておく。
- **Edit Query（`smart.edit_query`）:** 定義を Search タブに展開する。
  - Search タブを再利用し、テキスト、対象、チップ、スコープを入れ、「Editing the query of …」の帯で
    Cancel / Save query を出す。
  - Save query は、編集を始めたその Search タブが表示されているときだけ働き、名前と順序を保って定義を置き換える。
    返事が来たらそのスマートコレクションの一覧を開く。
  - Search タブに表せない定義では無効になり、理由を出す。該当するのは、版が違う、対象が Search タブにない組合せ、
    コレクションが 3 つ以上、チップに出せない条件、のいずれかである。
  - 削除済みのタグやコレクションは外して展開し、帯で知らせる。
- **Rename（`smart.rename`）と Delete（`smart.delete`）:** 確認ダイアログで行う。
  - Delete は保存した検索だけを消す。「no paper was deleted」と知らせ、タブを閉じる。

### 手で追加できないこと

文献をツリーのスマートコレクションへドラッグすると、禁止カーソルと警告色になる。ドロップすると、
理由（「Smart collections are saved searches: papers appear in them when they match the query」）を
ステータスと通知に出し、何も書き込まない。
- 判定は `dnd::resolve_papers`（§26）で、普通のコレクションへのドロップ（追加）と同じ経路を通る。
- 文献のメニューの「Add / Move to Collection」では、スマートコレクションを無効な項目として、同じ理由付きで並べる。

### 一つの調整経路（PR #121 / #122 の教訓）

ツリーの変更（名前の変更、定義の変更、削除）は、組織の返事を受けた `smart_reconcile` だけで処理する。
- 変化の種類は `smart::changes(before, after)` で分類する。
  - 名前だけが変わった場合は Renamed で、表示名を引き直すだけである。
  - Redefined は、`query` または `error` が変わった場合である。
    - そのスマートコレクションの保存表示のうち、スクロールと選択を捨てる（`ShellState::reset_list_view`）。
    - そのタブが表示中なら、`Library::invalidate` で世代を進め、古い定義の行、遅れて届く再読み込みと
      「More」の返事を捨てて読み直す。
  - Deleted の場合は、タブ、Favorites、Recents、保存表示を消し（`drop_list_view` と §6.5 の `forget`）、
    編集中の Edit Query も終える。
- 書き込みの返事は、送ったときの Organization レーンの ticket と一致したときだけ使う。
  別の変更が先に置き換えたら、その旨を知らせる。
- 一覧の読み込みが InvalidInput で失敗したら、行を消して見出しにエラーを出す。

### 計測

frame_timing の `list_first_page` span は、一覧の切り替えから、最初のページが届いた次のフレームまでを測る。
スマートコレクション間の切り替え（`--smart`）は [ISSUE_96](../validation/ISSUE_96.md) にある。

### 範囲外

- スマートコレクションの並べ替え（`sort_order` は保存するが UI はない）。
- ネスト。
- スマートコレクションの中の検索。
- REST / MCP / CLI からの書き込み。

## 25. M6-14（#97）引用のクイックコピー

選択した文献の引用を、ACS・RSC・Nature・IEEE・APA の書式、または BibTeX・RIS でクリップボードへ写す。
- 書式の規則、CSL 処理系を使わない判断、BibTeX / RIS の公開形式は [citation-copy](citation-copy.md) を参照。
- 純粋なロジック（コマンドと書式の対応、表示ラベル、返事と依頼の対応付け）は `cm_desktop::citation` にある。
  テストは `crates/desktop/tests/citation_copy.rs`。GPUI 側は `native/citation_ui.rs`。
- コマンドとキーは [desktop-commands-keymap の #97](desktop-commands-keymap.md#97-quick-copy-of-citations) を参照。

### 入口

すべて Command Registry の同じコマンドを `dispatch` で実行し、選んだ時点の文献（`Target::Papers`）に作用する。
- **コマンドパレット:** 「Copy Citation」（前回の書式）、「Copy Citation As…」、書式ごとの 7 コマンド。
  2 行目に今写すもの（「Copy 3 Citations (IEEE) in list order」）を出す。
- **行のメニュー:** 「Copy 3 Citations (ACS)」と「Copy Citation As」のサブメニュー（各行「IEEE — 3 citations,
  list order」、前回の書式にチェック）。
- **キー:** ⌘⇧C と Vim の `y` は前回の書式で写す。⌥⌘C は書式メニューを開く（前回の書式が選ばれた状態で開くので
  ↩ でそのまま写せる）。
- **Inspector:** 1 件でも複数でも「Copy Citation (ACS)」/「Copy 3 Citations (ACS)」と「Cite as…」。
- **コンテキストツールバー（M6-17）:** 1 件は Open / Cite / Cite as / Edit、複数は Cite / Cite as / Tag / Export。
  Cite は「Cite (ACS)」「Cite 3 (ACS)」と件数と書式を出す。PDF のテキスト選択ツールバーの Cite も同じ。

### 順序・件数・結果

- **順序は一覧の順（上から下）**で、クリックした順ではない。IEEE の [1], [2]… もこの順。APA も並べ替えない。
- **件数と書式は実行前に見える:** ラベル、メニュー、パレットのすべてが件数と書式を出す。
- **結果:** 写せたら通知とステータスに「Copied 3 citations (Nature)」。失敗したら理由（「“…” cannot be written as
  BibTeX」など）を出し、クリップボードは変えない。
- **無効の理由:** 選択なし、ゴミ箱の中（「Restore the papers from Trash first」）、5,000 件超（「Copy at most 5000
  papers at a time; export larger sets to a file」）。
- **テキストのみ:** GPUI のクリップボードはテキストだけなので、斜体などは付かない。

### 非同期の返事

本文は papersd が作る（`LibraryRequest::Cite`、読み取りのみ、UI スレッドの外）。
- 返事は依頼の番号（`CopyState` の serial）で対応付ける。新しいコピーが置き換えた古い返事は黙って捨てる。
- 返事が来る前に選択が変わったら写さず、その旨を出す（「The selection changed before the citations were ready;
  nothing was copied」）。
- 依頼と書式・件数が合わない返事は使わない。

### 前回の書式の保存

書式ごとのコマンドかメニューで選んだ書式を「前回の書式」として覚える。
- `ui-session.json` の `"citation"`（ACS のときは書かない）。§6 のセッション指紋に入るので、変更はほかの窓の状態と
  同じく保存され、終了時にも書き出される。
- #97 より前のアプリは知らないフィールドを持つセッションを読めず、既定の窓に戻る（§6.5 で許容した扱い。
  ACS のままなら書かないので影響しない）。

### 範囲外

- CLI / REST / MCP からの引用。
- ユーザーが追加する CSL スタイル。
- 本文中引用。
- リッチテキスト（HTML / RTF）のクリップボード。
- 著者や年での並べ替え。

## 26. M6-19（#109）Direct Manipulation（ドラッグ & ドロップ）

文献・タブ・OS のファイルを直接ドラッグして操作する。どのドロップも、同じことをするメニュー項目・キー・
Palette コマンドと同じ判定と同じ処理を通る（ドラッグ専用の操作はない）。純粋なロジック（運ぶもの、ドロップ先
ごとの判定、ドラッグの開始から終わりまで、追加の要約と Undo）は `cm_desktop::dnd`（テスト: モジュール内の
テストと `crates/desktop/tests/direct_manipulation.rs`）、GPUI 側は `native/dnd_ui.rs`（ドラッグ画像、ドロップ先の
強調、ドロップの実行）。コマンドとキーは
[desktop-commands-keymap の #109](desktop-commands-keymap.md#109-direct-manipulation)。

### 運ぶもの

- **文献:** 一覧の行（Table / Compact / Cards のどれでも）からドラッグする。運ぶのは、その行が選択に含まれていれば
  選択全体（一覧の順、重複なし）、含まれていなければその行だけ（`PaperPayload::snapshot`）。ドラッグを始めた
  瞬間に決め、トラッカーに持つので、ドラッグ中に選択が変わってもドロップされるものは変わらない。
- **タブ:** タブストリップのタブ（`TabId`）。
- **ファイル:** OS からウィンドウへのドラッグ（GPUI の `ExternalPaths`）。

ドラッグ画像は、運ぶもの（「1 paper: タイトル」「3 papers」、タブ名）と、ドロップ先の上では「✓ その操作」
または「⊘ 理由」を出す。ステータス行は開始（「Dragging 3 papers: drop on a collection or a tag to add it (Esc
cancels)」）、ドロップ・拒否・取り消しを区別して書く。

### 文献 → コレクション・タグ（追加だけ）

- 判定は一つの `dnd::resolve_papers(payload, target, organization, busy)`。ツリーのコレクション、タグ、
  スマートコレクション、Trash、Library の各行がドロップ先で、許可なら `FilingPlan`（追加する文献、すでに
  持っていると分かっている数）、不可なら理由（`Refusal`）を返す。ホバー中の表示とドロップ時の実行は同じ判定を
  使う。
- **追加だけ:** ドロップはコレクションへの所属・タグを**追加するだけ**で、元のコレクションから外すことも、
  文献を消すこともない。移動はメニューの「Move to collection」（コレクションの一覧を表示中だけ、従来どおり）
  で明示的に行う。
- **拒否:** Trash（「Dropping never deletes papers: use Move to Trash to delete them」）、Library（全件がすでに
  入っている）、スマートコレクション（§24 の理由）、Trash の一覧からのドラッグ、削除済みのコレクション・タグ、
  別の一括変更が実行中、運ぶ全件がすでに持っていると分かっている場合（「All 3 papers are already in Reading
  list」）。拒否のドロップは何も書き込まず、理由をステータスと通知に出す。
- **すでに持っている文献:** 一覧がそのコレクションの一覧である（直接の所属だけなので全行がメンバー）、
  「match all」または 1 つのタグで絞った一覧である（全行がそのタグを持つ）、Inspector に読み込んだ 1 本の所属、
  のどれかで分かる分を数えて表示する（「Add 2 papers to Reading list · 1 already in it」）。一覧から分かる事実
  （コレクション、タグ、Trash）は、その一覧に読み込まれた行（`Known::rows`、表示中の一覧の行だけ）に限って当てる。
  PDF タブを開いている間も裏の一覧の絞り込みは残るが、そのタブの文献（Inspector・Palette・Tags メニューの対象）が
  その一覧の行とは限らないため、その文献は自分の読み込んだ所属と削除日時だけで判断する（PR #126 のレビュー）。
  Trash も同様に、Trash の一覧の行か、削除日時を持つ行・Inspector の文献だけを「Trash の文献」とする
  （`Known::trashed`）。分からない分は
  実行時に分かる。各ステップは追加の前にその文献の所属を読み（`OrganizationRequest::ForPaper`）、持っていれば
  書き込まずに「すでにあった」と数える（`bulk::add_member_step`）。重複は作らない。読みと書きの間に他から
  同じ所属が追加された場合も、ストレージの追加は冪等で重複しない。
- **実行:** 既存の一括実行（`bulk::run`、Organization レーン、1 件ずつ、最初の失敗で止まる）で、既存の 1 本ずつの
  要求（`AddPaperToCollection` / `AddTagToPaper`）を送る。新しい IPC・ストレージ・マイグレーションはない。
- **結果:** 「Added 2 papers to Reading list (1 already in it)」。途中で失敗したら「Added 2 of 5 papers to
  Reading list (1 already in it); stopped at paper 4: 理由; 1 paper not tried」と、追加した数・すでにあった数・
  止まった位置と理由・試していない数を出す。何も変わらなければ「Nothing changed: …」。
- **Undo:** 通知の Undo は、その実行が**実際に追加した**文献だけから外す（すでに持っていた文献、失敗の後の
  文献には触れない。`dnd::filing_undo`）。Undo とその実行は `BulkRun` に一緒に持ち、返事はその実行の
  (lane, ticket) と一致したときだけ使う（古い返事は Undo を作らない）。
- **メニューとキー:** 文献のメニュー（右クリック、⇧F10、Inspector の More）の「Add to collection ▸」は
  どの一覧でも出し（従来はコレクションの一覧を表示中は「Move to collection」だけだった）、各コレクションを
  `resolve_papers` で有効 / 無効（理由付き）にして、選ぶと同じ `FilingPlan` を実行する。「Tags ▸ Add #tag」も
  同じ。コレクションを表示中は「Move to collection ▸」（従来の移動）も出す。

### タブ → 並べ替え・Split View の左右

- 判定は `dnd::resolve_tab_drop(workspace, dragged, target, shown_split)`。タブの左半分なら前、右半分なら後ろ
  （`TabTarget::Before / After`）で、ドロップ先のタブの左右の縁にアクセント色の線を出す。並べ替えは固定群 /
  非固定群の中だけ（§6.2）で、越えるドロップは理由付きで拒否する。
- 並べ替えは `Workspace::move_tab` を `shell_go` で実行する（一つの経路。セッションの指紋が変わるので
  250 ms 以内に `ui-session.json` へ保存され、終了時にも書き出され、再起動で同じ順に戻る）。
- 表示中の Split View の左右のペインもドロップ先で（`TabTarget::Side`）、PDF タブなら §23 の
  `place_in_split` でその側に入れる。もう片側と同じ PDF でもよい（1 本の論文の 2 か所。「This PDF Twice」の
  経路を保つ）。PDF 以外のタブ、Split タブ自身は拒否する。
- キー: ⌃⇧PageUp / ⌃⇧PageDown（`tab.move_left` / `tab.move_right`）がアクティブなタブを 1 つ動かす
  （`dnd::tab_step`。端と群の境では理由付きで無効）。タブメニューにも「Move Tab Left / Right」を足し、
  タブストリップにフォーカスがあるとき（F6）⇧F10 / Menu キーでアクティブなタブのメニューを開く。
- タブの並べ替えと Split への差し込みは表示の変更なので、通知の Undo は出さない（同じドラッグ、キー、戻るで
  戻せる）。

### OS のファイル → Add Papers の確認

- ウィンドウ（ワークベンチ）へのドロップは、M6-9（§19）の Add Papers を開いてその確認に入れる
  （`add_open_with_paths`、ルーティングは同じ `universal_add::route_files`）。確定するまで何もコピー・移動・
  送信しない。ドラッグ中はウィンドウ上部に「✓ Review 1 PDF in Add Papers (nothing is saved until you
  confirm)」の帯を出す。
- Add Papers が拒否するファイル（PDF・フォルダ・.bib / .ris 以外）はその理由で、Add Papers が処理中なら
  「Add Papers is busy」で拒否する（`dnd::resolve_files`）。
- Inspector の「Drop PDFs to attach」など、ファイルを自分で受け取る既存のドロップ先はそのまま先に受け取る。

### 取り消し

- Esc（ボタンを押したまま）でドラッグを止める。ライブラリでは Esc が Back に割り当てられているため、
  ルートで Back アクションを capture フェーズで受けてからも止める（素のキーも受ける）。
- ドロップ先でないところで離す、ウィンドウの外で離すのも取り消し。GPUI はドロップ先のないマウスアップで
  ドラッグを消すので、描画時に「ドラッグ中だったのに GPUI 側にもうない」ことで検出する
  （`DragTracker::settle`）。
- 取り消しは何も変えず、「Drag cancelled. Nothing changed」と書く。開始・ドロップ・拒否・取り消しは
  トラッカーで 1 回ずつしか終わらない。

### 範囲外

- タブを別ウィンドウへ出す、ウィンドウ間のドラッグ。
- 文献を OS（Finder など）へドラッグして書き出す。
- コレクションの階層をドラッグで変える、コレクションへのドラッグでの移動（移動はメニューだけ）。
- PDF タブを（Split でない）PDF タブへドロップして Split を作る（Split はコマンドで作る）。
- 部分失敗の後の再試行ボタン（失敗の位置と理由を出し、Undo で追加分を戻せる）。
