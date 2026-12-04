# #97 (M6-14): quick copy of citations

Status: accepted (2026-12-04).

Related: [desktop-commands-keymap #97](desktop-commands-keymap.md#97-quick-copy-of-citations) (command IDs,
keys, availability), [application-shell §25](application-shell.md#25-m6-1497引用のクイックコピー) (the desktop
entry points), [bibliography-exchange](bibliography-exchange.md#public-form-for-the-clipboard-97) (the BibTeX /
RIS clipboard form), [DEPENDENCIES #97](../validation/DEPENDENCIES.md#97-引用のクイックコピー2026-12-04) and
the evidence in [ISSUE_97](../validation/ISSUE_97.md).

## Decision: an in-house formatter, not a CSL processor

The five styles (ACS, RSC, Nature, IEEE, APA) are formatted by a small, pure formatter in
`cm_core::citation`. No CSL processor and no CSL style file is added.

Options considered (checked on crates.io on 2026-12-04):

| Option | What it would bring | Why not now |
|---|---|---|
| `hayagriva` 0.10.1 (MIT OR Apache-2.0) with its bundled styles | A CSL processor (`citationberg` 0.7.0 parses CSL). Its default features `biblatex` + `archive` bundle 91 CSL styles and the CSL locales, including `american-chemical-society`, `royal-society-of-chemistry`, `nature`, `ieee` and `apa`. | The bundled styles and locales are **CC BY-SA 3.0** (hayagriva's `NOTICE`: "The CSL styles and locales found in `archive/`"). Shipping them inside the app binary makes the binary carry share-alike material that has to be attributed and kept under BY-SA, which the release licence notices (`docs/LICENSES.md`) do not cover today. A probe crate that depends only on `hayagriva = "=0.10.1"` resolves 82 crates, among them ICU collation and normalization, `quick-xml`, `serde_yaml` 0.9.34 (marked deprecated by its author), `biblatex` 0.12 and `ciborium`. |
| `hayagriva` without `archive`, styles loaded from files | The processor without the bundled styles. | The five `.csl` files would still be CC BY-SA 3.0 and need the same notices; most of the dependency closure stays. |
| `citeproc` (the citeproc-rs engine) | A complete CSL 1.0.1 processor. | Not published on crates.io (git only), which `docs/validation/DEPENDENCIES.md` does not allow for release dependencies. |
| Other CSL engines on crates.io: `weavon-citeproc` 0.2.0 (a port of the Haskell citeproc), `citum` 0.84.1 (a citation-style CLI and its libraries) | Also MIT OR Apache-2.0. | They still need the CSL styles (CC BY-SA 3.0) or conversions of them, and `weavon-citeproc` is an early 0.2 release. Nothing they would add is needed for five fixed plain-text styles. |
| In-house, five fixed styles | ~900 lines of pure Rust in `cm-core`, which may only depend on serde, serde_json and uuid (`scripts/check_architecture.py`). | Chosen. |

Reasons for the in-house formatter:

- **Licence.** No CC BY-SA material is shipped. The rules below are written from the publishers' own
  guides (ACS Guide to Scholarly Communication, RSC author guidelines, the Nature formatting guide, the IEEE
  Reference Guide, the APA Publication Manual 7th edition), not copied from CSL files.
- **Dependencies.** No crate is added (`Cargo.lock` is unchanged). The formatter sits in `cm-core`, which
  cannot take external dependencies.
- **What a quick copy needs.** The clipboard is plain text (see below), so most of what CSL adds (italics,
  bold, small caps, locale terms, disambiguation, collation for sorted bibliographies) would be lost anyway.
- **Testability.** Every style rule is a hand-checked string in `cm_core::citation::tests`.

Revisit this when the P1 item "CSL による文献表生成" (DESIGN.md) is taken up. That needs user-supplied styles,
and then a CSL processor with styles loaded at run time (and their BY-SA notices) is the right tool. The
`CitationFormat` set and the `Cite` request can stay as they are.

## Plain text only

GPUI at the pinned revision has `ClipboardEntry::String` (text plus metadata), `Image` and `ExternalPaths`. It has
no HTML or rich-text entry. A copy therefore writes plain UTF-8 text with `ClipboardItem::new_string`:

- no italics (journal names, book titles, volume numbers) and no bold;
- one reference per line, `\n` between them, no trailing newline;
- BibTeX entries are separated by a blank line, RIS records end with `ER  - `.

## Which papers, in which order

- A copy acts on the papers its invocation captured (#107 `Target::Papers`): the selection, or the open paper
  when nothing is ticked.
- The order is **list order**: the rows as the list shows them, top to bottom (`Library::selected_in_order`).
  The click order does not matter. A list sorted the other way gives the other order.
- IEEE numbers `[1]`, `[2]`… follow this order. APA is **not** re-sorted alphabetically. The person chose
  the rows; the copy keeps their order. This is a deviation from APA's alphabetical reference list.
- A copy of more than one paper puts the style's list marker in front of each line: ACS `(1) `, RSC `1 `,
  Nature `1. `, IEEE `[1] `. APA has none. A single paper gets no marker.
- The papers are read by the daemon (`LibraryRequest::Cite`, authorized as `PaperGet`, read-only). They are
  read in the requested order and the reply says how many it cites.
- Bounds: at most 5,000 papers (`MAX_CITE_PAPERS`; above it the commands are disabled with "Copy at most 5000
  papers at a time; export larger sets to a file") and at most 16 MiB of text (`MAX_CITE_BYTES`). The IDs
  must be unique and non-nil.
- Papers in the Trash are not cited. The daemon's `Get` treats them as not found, so the commands are
  disabled in the Trash ("Restore the papers from Trash first").

## Where the fields come from

The domain has title, contributors (with roles), year, journal, volume, issue, pages, DOI, URL and type. Fields
that it does not have are read from what the import kept in `extra_json`:

| Field | Source |
|---|---|
| Book / proceedings title (the container of a chapter) | `journal`, else BibTeX `booktitle` |
| Publisher | BibTeX `publisher`, else RIS `PB` |
| Edition (books) | BibTeX `edition`, else RIS `ET`. A first edition is not cited. |
| University (theses) | BibTeX `school` or `institution` |
| Editors | contributors with role `editor` |

The BibTeX importer keeps these four fields raw, as they were written: TeX escapes (`Wiley \& Sons`,
`{\"o}`) and protection braces (`{Protected} Handbook`) included, so that a re-export stays exact. A style
prints plain text, so they are decoded when a citation is made, never in storage:

- `cm_metadata::citation::citation_extras` reads them and decodes the BibTeX values with the importer's own
  decoder (`Wiley & Sons`, `ö`, no braces; an unknown TeX command stays as written). RIS values are plain text
  and are used as stored. The importer's `raw:`, `protection:` and `expression:` entries are not read.
- `cm_core::citation` never reads `extra_json`. It takes these fields as `CitationExtras`, already plain text,
  because core may depend only on serde, serde_json and uuid and the BibTeX decoder belongs to the metadata
  layer that owns the format. The daemon joins the two.
- The public BibTeX keeps re-emitting the raw value decoded and then escaped once
  (`publisher = {Wiley \& Sons}`, never `\\&`), and the public RIS writes no BibTeX field (see below).

Libraries imported before this change hold the same raw values, so the decoding on read covers them too.

Kind of work (from `type`; the names of BibTeX, RIS, CSL and Crossref are all recognized):

- **Article:** `article`, `journal-article`, `JOUR`, …. An empty type with a journal is also an article.
- **Book:** `book`, `monograph`, `edited-book`, `reference-book`.
- **Chapter:** `incollection`, `inbook`, `book-chapter`, `CHAP`, ….
- **Conference paper:** `inproceedings`, `proceedings-article`, `paper-conference`, `CONF`, …. It is a chapter
  whose container is the proceedings.
- **Thesis:** `phdthesis`, `mastersthesis`, `thesis`, `THES`.
- **Other:** anything else, cited like an article without its missing parts.

Common rules:

- Whitespace inside a field is collapsed. Fields that are missing are left out together with their
  punctuation. A paper with only a title gives `Title.`
- Pages `12-15`, `12--15` and `12 - 15` become `12–15` (en dash). A single page is kept.
- A DOI stored as `https://doi.org/…`, `doi:…` and so on is cited without the prefix.
- A sentence that ends with a URL gets no final period.
- A sentence that already ends with `.`, `?` or `!` gets no second period.
- **Names:**
  - Latin, Greek and Cyrillic names are inverted or initialized per style. Hyphenated given names keep the
    hyphen (`J.-P.`). Several given names give `J. R. R.`
  - Names in other scripts (CJK, …) are written family name first without a space (`山田太郎`) and never
    abbreviated.
  - Corporate or literal names (`literal_name`) are never inverted or abbreviated.
  - A mononym stored as a given name is used as is.
- Only contributors with role `author` (or no role) are authors; `editor`s are listed as editors.

## The five styles

`(n)` below is the marker with several papers. The examples are the test strings (some shortened with `…`).

### ACS (ACS Guide to Scholarly Communication)

- **Authors:** all of them, `Family, I. I.` separated by `; `.
- **Article:** `Authors. Title. Journal Year, Volume (Issue), Pages. DOI: doi.`
  `Foster, J. C.; Varlas, S.; …; O'Reilly, R. K. Getting into Shape: … Building Blocks. J. Am. Chem. Soc. 2019, 141 (7), 2742–2753. DOI: 10.1021/jacs.8b08648.`
- **Book:** `Authors. Title, 5th ed.; Publisher, Year.`
- **Chapter:** `Authors. Title. In Book; Editor, I., Ed.; Publisher, Year; pp 45–67.`
- **Thesis:** `Author. Title. Ph.D. Dissertation, University, Year.`
- A URL is added when there is no DOI.

### RSC (Royal Society of Chemistry)

- **Authors:** all of them, `I. I. Family`, `, ` and ` and ` before the last.
- **Article:** cited without its title, as RSC journals do: `Authors, Journal, Year, Volume, Pages.`
- **Book:** `Authors, Title, Publisher, 5th edn, Year.`
- **Chapter:** `Authors, in Book, ed. I. Editor, Publisher, Year, pp. 45–67.`
- **Thesis:** `Author, PhD thesis, University, Year.`
- **Other kinds:** keep their title.
- A DOI (`DOI: …`), or the URL, is given only when there are no pages: the RSC form for advance articles.

### Nature

- **Authors:** `Family, I. I.`, `, ` and ` & ` before the last, up to five. With six or more, the first author
  and `et al.`
- **Article:** `Authors. Title. Journal Volume, Pages (Year).`
- **Book:** `Authors. Title 5th edn (Publisher, Year).`
- **Book chapter:** named by its book only, as in the Nature guide:
  `Authors. in Book (ed. Editor, I.) 45–67 (Publisher, Year).`
- **Conference paper:** keeps its title: `Authors. Title. In Proceedings 101–110 (Year).`
- **Thesis:** `Author. Title. PhD thesis, University (Year).`
- The DOI link (or URL) is given only when there are no pages, before the year.

### IEEE (IEEE Reference Guide)

- **Authors:** `I. I. Family`. One or two authors are joined by ` and `. Three to six get `, ` with `, and`
  before the last. Seven or more give the first author and `et al.`
- **Article:** `Authors, “Title,” Journal, vol. V, no. N, pp. P, Year, doi: x.`
- **Book:** `Authors, Title, 5th ed. Publisher, Year.`
- **Chapter / conference paper:** `Authors, “Title,” in Book, I. Editor, Ed. Publisher, Year, pp. P.`
  The volume of a proceedings is not cited.
- **Thesis:** `Author, “Title,” Ph.D. dissertation, University, Year.`
- A URL without a DOI ends `. [Online]. Available: url`.
- The comma or period after a title goes inside the quotes. A title that ends with `?` or `!` keeps its own mark.

### APA (Publication Manual, 7th edition)

- **Authors:** `Family, I. I.`. Up to 20 authors are listed with `, ` and `, &` before the last. With 21 or
  more: the first 19, `. . .` and the last.
- **Year:** `(Year).`, or `(n.d.).` without a year.
- **No author:** the title moves to the author position.
- **Article:** `Authors (Year). Title. Journal, Volume(Issue), Pages. https://doi.org/x`
- **Book:** `Authors (Year). Title (5th ed.). Publisher.`
- **Chapter:** `Authors (Year). Title. In I. Editor (Ed.), Book (pp. 45–67). Publisher.`
- **Thesis:** `Author (Year). Title [Doctoral dissertation, University].`
- A DOI is given as a `https://doi.org/` link, else the URL.

### Deviations from the full published styles

- No italics, bold or other formatting (plain-text clipboard).
- Titles are copied as stored: no sentence-case or title-case conversion.
- Journal names are copied as stored: no ISO 4 / CASSI abbreviation.
- No month or day, no article numbers apart from pages, no "Retrieved from", no access dates.
- No place of publication (it is not stored).
- APA: the list is in list order, not alphabetical. No "&" disambiguation of identical author-year pairs
  (`2019a`).
- ACS and RSC list every author (their guides allow "et al." beyond a limit only in some journals).
- RSC and Nature give a DOI only when there are no pages.
- Names that the import stored in the wrong fields (for example a CJK name written "given family" in BibTeX)
  are cited as stored.

## BibTeX and RIS

"Copy as BibTeX" and "Copy as RIS" use the #13 serializers of `cm-metadata` in their new **public** form
(`encode_public`):

- standard entry and record types (`journal-article` → `@article` / `TY  - JOUR`);
- no `cm_data` / `cm-v1` extension, because a pasted entry should be one any tool reads;
- the stored citation key (empty when there is none, as in the file export);
- entries in list order.

A paper that BibTeX cannot represent (for example a citation key with a space) makes the whole copy fail with
its title named. File export is unchanged and keeps the extension.

## The desktop side

- Commands, keys and availability: see [desktop-commands-keymap #97](desktop-commands-keymap.md#97-quick-copy-of-citations).
- Entry points and labels: see [application-shell §25](application-shell.md#25-m6-1497引用のクイックコピー).
- **One copy in flight.** Each copy has a serial number (`citation::CopyState`).
  - A reply for an older serial is dropped without a word.
  - A reply that arrives after the selection changed is not copied ("The selection changed before the
    citations were ready; nothing was copied").
  - A reply that does not match the request (format or count) is not used.
  - The clipboard is written only on the UI thread, after these checks.
- **The format chosen last** (by a per-format command or a row of the "Copy Citation As" menu) is what "Copy
  Citation", ⌘⇧C and `y` use. It is kept in `ui-session.json` (`"citation": "ieee"`, omitted while it is ACS).
  It is part of the session fingerprint, so a change is saved like the rest of the window state and flushed
  on quit.

## Out of scope

CLI, REST and MCP routes for citing; user-supplied CSL styles; in-text citations; rich-text (HTML / RTF)
clipboard entries; sorting the copy by author or year.
