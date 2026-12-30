# GridCraft roadmap

**Stage: alpha** · next: beta, ~25 points of "ready for real work" and ~160–240 h away

> **Last reviewed:** 2026-11-15 · **Last updated:** 2026-12-31 · **Change:** minor (file area rows read name → Close/Remove → favourite star → New window → Locate, with Locate opening the file's folder in the system file manager; earlier recorded operation rows with a document MD5 roll back to that state when the current MD5 matches a recorded state, and old records without an MD5 stay view-only. Earlier: tab button heights configurable per tab in setting.yaml (`space.openedfile.height` / `space.history.height`, default 120 px, 64..800) and the rotated 文件区/操作历史 labels are centred inside their buttons instead of overflowing to the right; a user Save of a workbook still identical to its opened/last-saved state no longer writes the file and shows `Same` / `相同` in the status bar's Ready slot for about two seconds (Save As and programmatic `file.save` keep writing); earlier: file area row controls reordered: the Close/Remove button moves to the left of the file name/path area, followed by the favourite star and New window at the right edge; favourite rows have no Close button and read path, Unfavourite, New window; earlier: tabbed sidebar: file area tab1 (Open files + Favourite + file History) and operation history tab2 are selected by two equal-height vertical tab buttons in a rail at the far right; only one tab's content shows at the sidebar's width; auto-hide now hides ALL content of the active tab (`display.space.openedfile.hidetime` for tab1, `display.space.history.hidetime` for tab2), leaving only those two buttons; moving into the rail or clicking a tab restores it, and a manual collapse holds while the pointer rests on the right-hand rail; `space.openedfile.margin` applies to every file area row (favourite follows it unless overridden) and `space.history.margin` to operation history rows; legacy `space.hidetime`/`display.filespace` remain fallbacks; earlier: file-bar compact fold, per-list space margins and recorded operation history: the history search box is in the panel header row level with `收起文件栏`; folding the file bar (button or `hidetime`) keeps Open files, the vertical history button and the operation history panel, hiding the file History and Favourite lists while keeping the pane's width, and a manual fold stays until the pointer leaves and returns; `display.space` gives `openedfile`/`history`/`favourite` their own `[top, right, bottom, left]` margins with the earlier `display.filespace` still read; `local.memory.valid`/`maxfile` (and the scalar `local.memory: true` shorthand) record each active file's operation-history steps to `memory.yaml` `operations` (at most 100 per file and `maxfile` files, missing files pruned, about half a second debounce and on exit), shown as view-only `Earlier records` rows only for the active file, searchable, never clickable; Ctrl+F while Find and Replace is already open puts the caret at the end of Find what (first open still selects all); earlier: operation history search box under the panel header and `{CellText}` previews: `{CellText}` is the source/destination cell text (non-empty cells joined with spaces, tabs/newlines as spaces, capped), sliceable as `{CellText[0:7]}` — inclusive ends, so the first 8 characters, also `[:7]`, `[2:]`, `[-3:]`, `[2:6]` — with padding specs; copy/cut-paste is one `copy`/`cut` item carrying source and destination (so `{src:^8}: 📄复制 {CellText[0:7]}...\n{dst:^8}: 📋粘贴` shows both lines), clearing cells is a `delete` item with `{CellText}` of what was cleared, row/column deletes preview the deleted cells, and padding works on `{src:^8}`/`{dst:^8}`; earlier: operation history templates: `display.history` — the user's `{item, fmt}` list — formats every row: a value edit is two lines `A29: 文本A` / `A29: 修改B` (`{src}: {A}\n{dst}: {B}`), formatting is itemised (`格式[字号]: 18pt -> 19pt`, `格式[字体]: 等线 -> 宋体`, bold/italic/underline/alignment/number format/borders/…), foreground and background colours show the nearest of nine palette squares (`A29: 前景颜色⬜ -> 🟧`, `A29: 背景颜色⬜ -> 🟨`; `{A}`/`{B}` in the colour templates are the squares), copy/cut/paste, clear, delete/insert and sheet ops use their templates; clicking a history step now selects and scrolls the sheet to the cells it changed and scrolls the panel to the current row; display settings moved to a top-level `display:` block (the earlier `local.display:` is still read and merges field by field); earlier: operation history panel beside the open files: the tall vertical button opens the active workbook's undo/redo steps, each with the cells, values and ranges it changed (`A1: ■ "abc" → ■ "dddddasdf"`, range copy/cut/paste/clear, row and column delete, format and sheet ops), newest first; clicking a step undoes or redoes to it, the current step carries Latest/Current, later steps are dimmed Redo; a clean workbook whose file was saved by another program (Excel) reloads from disk (view and selection kept, undo cleared) and the status bar right of Ready shows `Reloaded <file>` on green, blinking `reload-hint: [100, 400, 3]`; a dirty workbook is never replaced; `filespace.margin`, `favourite.list` with `fontcolor`/`backcolor` and `{path.*}`/`{pwd}` patterns, `local.path`, `reload-hint`, leading spaces in `dir` templates respected, config reloaded while the file pane is folded; earlier: saving to a mapped network drive — the Windows atomic save falls back to the absolute target path for the rename; earlier: Ctrl+F refocuses the Find box, shows and starts from the current cell, trims a pasted search; the file list does far less per frame; earlier: edits to `setting.yaml` / `memory.yaml` reload automatically — templates, flags, dock/hidetime, history, favourites, width; earlier: favourites starred into `memory.yaml`, history capped at five, the file-list width remembered, a later launch handing its workbook to the running window; earlier: `local.display.filespace`: the file list docks left or right and auto-hides after `hidetime` seconds without the pointer, reopening as the pointer enters the file area; earlier: one native window switches between open workbooks, restoring each one's edits, sheet, selection and scroll position; the status bar spans the window and gives the file name left of Ready and the directory right of it the room left of the zoom controls; earlier: file list settings: `local.opened`/`local.history` are now `name`/`dir` template pairs — the earlier one-line form is still read — and `local.display.warning-mdi: false` turns off the open-time warning message box; the rows and the Ready preview follow the templates; earlier: file list: two-line items with the directory in gray under the name, same-directory items adjacent, icon buttons for a new window and closing, clicking opens in the current window with a Save Changes question when dirty, no upper width limit, status bar name left of Ready and directory right; earlier: left open-file/history list beside the sheet, with `memory.yaml`/`setting.yaml` beside the executable; earlier: performance: formulas using most defined names no longer recalculate on every edit; earlier: Polish formula language; earlier: File › Print › Settings: Print Selection; earlier: XLSX password to modify is kept and enforced; earlier: IRR's Newton solver checks its scaled residual before accepting a small step; earlier: XLSX keeps PivotTables on a data connection, the Data Model or another workbook on save; earlier: a selected chart outlines its names, categories and values in Excel's colours, and dragging the values outline's corner changes the chart's data, #4389, #4390; earlier: performance: formula entry and XLSX save win back time lost since 23829d8c (#2654), 465 → 420 ms and 540 → 488 ms on the 100k-row benchmark; Sandbox refuses fcntl's asynchronous notification and the socket ioctls that notify another process on Linux (#3846); CI provisions pinned fonts for coverage tests; the oversized pivot-cache warning's test names the part limit; readiness estimates unchanged) · **Target:** Microsoft Excel (Microsoft 365)
> **Last reviewed:** 2026-11-01 · **Last updated:** 2026-11-05 · **Change:** minor (CJK fallback text shares the Latin baseline; earlier: form controls: buttons, sliders and spin buttons; earlier: RefEdit reference boxes in dialogs: Goal Seek, Solver and Data Analysis take ranges by selection on the grid; earlier: Python mode in the formula bar; earlier: Python cells stored and kept in files; earlier: equations: Insert › Equation, editor, gridcraft-math; earlier: What-if and analysis: Solver Sensitivity report for Simplex LP and GRG Nonlinear; earlier: floating objects: one selection, eight resize handles, keyboard delete; earlier: Chart data tables: live source values beneath column, bar, line, area and compatible combo charts; legend keys and borders; XLSX round-trip and print/PDF; earlier: Formulas › Function Library as labelled buttons with category menus; Recently Used and Insert Function categories; XLSX workbook-view selection, bounded tab ratios and sheet-edit regressions; readiness estimates unchanged; earlier: CSV and text open detects each column's date order, so day-first dates are not silently swapped; earlier: searchable data validation dropdown) · **Target:** Microsoft Excel (Microsoft 365)


GridCraft aims at full Microsoft Excel parity, and at being better in places: faster, open (XLSX
is the native format), fully scriptable by agents (MCP, control channel, CLI), and on the web.
This page is the summary. The detail is in:

- [`docs/target-app-parity.md`](docs/target-app-parity.md): the authoritative assessment, method and weights
- [`docs/gaps.md`](docs/gaps.md): every known shortfall, ranked; the work list
- [`docs/roadmap.md`](docs/roadmap.md): milestones, current focus, what's next
- [`docs/parity-checklist.md`](docs/parity-checklist.md): generated by `cargo xtask parity` (ribbon commands)
- Area checklists: [functions](docs/function-parity.md) · [charts](docs/chart-parity.md) ·
  [file formats](docs/file-format-parity.md) · [UI](docs/ui-parity.md) ·
  [hardware](docs/hardware-parity.md) · [localization](docs/localization-parity.md)
- [`docs/architecture.md`](docs/architecture.md): how it is built

## Headline numbers

| Number | Value | Kind |
|---|---|---|
| 2026-10-14 | Editing a cell with text that would read back as a number, boolean, date or formula (entered with a leading apostrophe) shows the apostrophe in the editor and formula bar, so Enter unchanged keeps it text (#1362) |
| **Feature breadth** (weighted) | **~75%** | estimated, anchored on two measurements: ribbon catalog 281 / 296 (94.9%), worksheet functions 514 / 523 (98.3%; 505 working, 96.6%) |
| **Ready for real work** | **~50%** | estimated from written weights (51.6); [target-app-parity.md](docs/target-app-parity.md) |
| **Mainstream practitioner** | **~50%** | estimated: typical analyst/finance user, weekly features, × 0.90 interaction × 0.92 stability × 0.88 file exchange; [method](docs/target-app-parity.md#mainstream-practitioner) |
| **Essentials user** | **~63%** | estimated: core features only, × 0.92 launch/stability × 0.95 clarity × 0.90 opening sent files; [method](docs/target-app-parity.md#essentials-user) |
| Remaining to **beta** | **~160–240 Opus 5.5 agent-hours** | estimated; itemized in [roadmap.md](docs/roadmap.md#beta-gates) |
| Remaining to **full parity** | **~700–1,100 Opus 5.5 agent-hours** | estimated; sum of the dimension rows below |

| Audience | Ready % | Opus 5.5 agent wall-clock hours to ~95% | Work that dominates |
|---|---|---|---|
| Full target (ready for real work) | ~50% | ~650–1,050 | Get & Transform and the data model, localization (twelve languages), charts depth, file fidelity (`.xls`, corpus, pass-through), PivotTables, collaboration, mobile |
| Mainstream practitioner | ~50% | ~200–310 | File exchange with Excel users (corpus and Excel verification, pass-through, large files, `.xls`, encryption: 63–97 h), common-chart depth (30–45 h), PivotTables (20–30 h), keyboard and interaction (18–28 h), calc correctness and functions (20–33 h) |
| Essentials user | ~63% | ~60–100 | Opening files people send (`.xls` import and saving with a password 24–36 h; macOS Finder open 2–4 h), launch stability (6–10 h), basic chart resize and polish (6–10 h), print and Page Layout (8–12 h), small editing and UI fixes (10–16 h) |

Each tier is a subset of the one above, so its hours are too. Calibrated as in [Effort and
calibration](docs/target-app-parity.md#effort-and-calibration) (~6–10 h per readiness point for the remaining, verification-heavy
work; single features measured from PRs #66, #100, #101). Parallelism: the full and mainstream
work splits ~65–70% across 4–6 agents by area; the essentials work is mostly small fixes plus one
long `.xls` track, so about half parallelizes (≈30–50 wall-clock hours with three agents).

Why alpha: all six core workflows in the [alpha gate](docs/roadmap.md#alpha-gate) pass end to end on macOS with save and reopen, and the core workflow works end to end (open an XLSX, enter formulas and data, format, sort
and filter, chart, pivot, print to PDF, save XLSX), but users still hit blocking gaps on real
files: 100 MB workbooks don't open (#175), there's no `.xls` (#121), Devanagari text needs shaping verification (Chinese text still reported in #142), charts lose their type and options on round trip, and
nobody has yet confirmed that Excel opens our output without a repair prompt across a real
corpus. Beta needs those closed (see [beta gates](docs/roadmap.md#beta-gates)).

The 2026-10-07 numbers (catalog 89%, "feature depth ~65%", "~215 h to full parity") were
re-measured. Catalog and function counts held or rose; the depth and hours moved because of new
evidence: 82 issues filed by users and contributors in the repo's first five days, and scope the
old estimate left out (localization, legacy `.xls`, Power Query and the data model,
collaboration, mobile, AI).

## By dimension

| Dimension | Ready for real work | Hours to parity | Doc |
|---|---|---|---|
| Features (13 areas, table below) | ~59% (breadth ~75%) | 300–485 | [target-app-parity.md](docs/target-app-parity.md#feature-areas) |
| UI/UX fidelity | ~55% | 50–80 | [ui-parity.md](docs/ui-parity.md) |
| File formats | ~50% | 80–120 | [file-format-parity.md](docs/file-format-parity.md) |
| Performance | ~35% | 35–55 | [target-app-parity.md](docs/target-app-parity.md#performance) |
| Stability | ~60% | 15–25 | [gaps.md](docs/gaps.md) |
| Localization | ~10% (ribbon in 6 languages) | 100–165 | [localization-parity.md](docs/localization-parity.md) |
| Hardware (multi-core calc, GPU, pen, multi-window) | ~40% | 25–40 | [hardware-parity.md](docs/hardware-parity.md) |
| Platforms | ~80% (no iOS/Android; ahead on Linux, BSD, RISC-V) | 30–60 | [target-app-parity.md](docs/target-app-parity.md#platforms) |
| Ecosystem / add-ins | ~10% (VBA out of scope; own scripts, MCP, CLI) | 25–40 | [target-app-parity.md](docs/target-app-parity.md#ecosystem-and-ai) |
| AI features | ~15% (agent control strong; no in-app assistant) | 30–50 | [target-app-parity.md](docs/target-app-parity.md#ecosystem-and-ai) |
| **Total** | **~50%** | **~700–1,100** | |

## Features

| Area | Breadth | Ready | Hours | Doc |
|---|---|---|---|---|
| Formula language and calculation | ~92% | ~72% | 20–30 | [target-app-parity.md](docs/target-app-parity.md#feature-areas) |
| Worksheet functions | 96.6% measured | ~82% | 15–25 | [function-parity.md](docs/function-parity.md) |
| Editing, navigation, clipboard, fill | ~90% | ~70% | 15–25 | [ui-parity.md](docs/ui-parity.md) |
| Cell formatting, styles, conditional formatting | ~95% | ~80% | 8–14 | [target-app-parity.md](docs/target-app-parity.md#feature-areas) |
| Sort, filter, tables, validation, outline | ~82% | ~70% | 10–16 | [target-app-parity.md](docs/target-app-parity.md#feature-areas) |
| PivotTables | ~65% | ~45% | 25–40 | [target-app-parity.md](docs/target-app-parity.md#feature-areas) |
| Charts and sparklines | ~50% | ~30% | 40–60 | [chart-parity.md](docs/chart-parity.md) |
| Page layout, print, PDF | ~80% | ~55% | 12–20 | [target-app-parity.md](docs/target-app-parity.md#feature-areas) |
| What-if and analysis (Goal Seek, Solver, ToolPak, Forecast) | ~50% | ~40% | 22–35 | [target-app-parity.md](docs/target-app-parity.md#feature-areas) |
| Get & Transform, external data, data model | ~15% | ~10% | 60–100 | [target-app-parity.md](docs/target-app-parity.md#feature-areas) |
| Insert objects (pictures, shapes, ink, SmartArt, equations) | ~55% | ~45% | 25–40 | [target-app-parity.md](docs/target-app-parity.md#feature-areas) |
| Review, comments, protection, collaboration | ~55% | ~40% | 35–55 | [target-app-parity.md](docs/target-app-parity.md#feature-areas) |
| Automation (recorded scripts; typed macros with a recorder, a Macros dialog and a step editor; no VBA) | ~30% | ~20% | 12–20 | [target-app-parity.md](docs/target-app-parity.md#feature-areas) |

## Languages

The ribbon is translated into Japanese, Simplified Chinese, Korean, Brazilian Portuguese, Russian
and German (266–268 labels each, ~12% of ~2,200 strings; merged 10-10 in #31, #104, #82, German
added 10-11), the
interface follows the system language, and CJK, Thai and Hebrew text falls back to system fonts
(#38). Japanese (10-17) and Brazilian Portuguese also translate the dialog titles and labels,
message boxes, Backstage/File-view items, template names and native menus: 943 strings each, ~43%.
The remaining dialogs, menus and messages are English; formulas and number formats are en-US only.
Localized German formulas and numbers are in PR #163. Detail: [localization-parity.md](docs/localization-parity.md).

| Language | Code | Status | UI strings |
|---|---|---|---|
| English | en | full (source language) | 100% |
| Simplified Chinese | zh-Hans | menus only | ~12% |
| Spanish | es | none | 0% |
| Hindi | hi | none | 0% |
| Arabic | ar | catalog pending; shared shaping/bidi works | 0% |
| French | fr | none | 0% |
| Portuguese | pt-BR | menus, File view, dialogs | ~43% |
| Indonesian | id | none | 0% |
| Japanese | ja | menus, File view, dialogs, messages | ~43% |
| German | de | menus only | ~12% |
| Korean | ko | menus only | ~12% |
| Vietnamese | vi | none | 0% |

Other shipped languages: 3 (Russian and German, menus only, ~12%; Dutch, menus, File view and dialog titles, ~24%).

## Upcoming

Ranked; estimates in Opus 5.5 agent-hours. Detail and the full beta-gate list in
[docs/roadmap.md](docs/roadmap.md).

1. **Land the open PR queue** (50 open PRs on 2026-10-10, many fixing listed gaps: recalc and spill
   correctness, chart kind round-trip, CJK font fallback, macOS Finder open, German and Chinese
   UI). Review and merge: 8–15 h.
2. **XLSX fidelity on a real-world corpus**, with Excel opening our output without repair: 25–35 h.
3. **Large workbooks and recalc speed**: 100 MB XLSX, 1M rows, multi-threaded recalc: 40–60 h.
4. **Charts depth**: kinds and options round-trip, axes, trendlines, error bars: 25–35 h.
5. **Text in every script** (CJK, Thai, Arabic, Devanagari) in cells and PDF: 12–20 h.
6. **Legacy `.xls` import and password-protected workbooks**: 20–30 h.
7. **Localization**: extend the catalog past the ribbon, then the twelve languages: 100–165 h.

## Progress log

| Date | What landed |
|---|---|
| 2026-12-31 | File area row controls now read name/path → Close/Remove → favourite star → New window → Locate (favourite rows read path → Unfavourite → New window → Locate); Locate opens the file's folder in the system file manager with the file selected (File Explorer `/select,` on Windows), and `ui.fileList.locate` does the same for automation |
| 2026-12-31 | Recorded operation histories (`memory.yaml` `operations`) now store a document `md5` per step (plus `initial_md5` for the first step of a new or pre-MD5 record) and canonical snapshots in `history-snapshots/<md5>.json`; earlier-session rows with an MD5 roll back to that state when the current document's MD5 matches a recorded state (panel click or `ui.history.restore`), adding one undoable `Restore Recorded State` step and refusing (naming the current MD5) when the file was changed outside the recorded history; old records without MD5 stay view-only; snapshots of dropped steps/files are cleaned up |
| 2026-12-30 | Per-tab button heights in `setting.yaml` (`space.openedfile.height` / `space.history.height`, default 120, 64..800) with icon+rotated label centred so 文件区/操作历史 text is fully visible; unchanged user Save skips writing and shows `Same`/`相同` at the Ready slot for ~2 s (Save As and programmatic `file.save`/`app.save` still write; a new unsaved workbook still opens Save As) |
| 2026-12-30 | File area row controls reordered: Close/Remove at the left of the name/path area, then the favourite star, then New window at the right edge; favourite rows have no Close button and read path (opens the file), Unfavourite, New window |
| 2026-12-30 | Tabbed sidebar with two equal-height buttons at the far right: tab1 file area (Open files + Favourite + file History together), tab2 operation history; only one tab's content shows and switching keeps the sidebar width; auto-hide hides the whole active tab (`openedfile.hidetime` for tab1, `history.hidetime` for tab2) leaving only the two buttons, restored by moving into the rail or clicking a tab; manual collapse to the rail; `space.openedfile.margin` for all file area rows (favourite follows it), `space.history.margin` for operation history rows; legacy space.hidetime/filespace fallbacks; default setting.yaml and desktop config updated |
| 2026-12-29 | File bar compact fold, `display.space` margins and recorded operation history: folding (button or `hidetime`) keeps Open files, the vertical history button and the operation history panel while hiding file History and Favourite, keeps the pane width, and a manual fold holds while the pointer rests in the pane; the history search box sits in the panel header row level with Collapse file list; `display.space.openedfile`/`history`/`favourite` margins (`display.filespace` still a fallback); `local.memory.valid`/`maxfile` record per-file operation steps to `memory.yaml` `operations` (100 steps/file, `maxfile` files, missing files pruned, debounced + on exit) as view-only archived rows for the active file only; Ctrl+F in Find and Replace already open moves the caret to the end of Find what (first open selects all) |
| 2026-12-29 | Operation-history search and cell-text previews: the history panel has a search box directly under its header row (level with the file list's Collapse button): typing filters the steps to those containing every whitespace-separated word (command label, visible description or raw operation data; case-insensitive), shows `Matched N of M steps`, has a clear × and Escape, clears on closing the panel, and is driven by `ui.history.search {query}`. `display.history` templates gain `{CellText}` (cell text of the step's cells: non-empty cells joined with spaces, row-major, tabs/newlines as spaces, capped at 256) with inclusive slices `{CellText[0:7]}` = first 8 characters (`[:7]`, `[2:]`, `[-3:]`, `[2:6]`, `[3]`; padded via `{CellText[0:7]:<10}`), and padding on `{src:^8}`/`{dst:^8}`. Engine `history.steps` v3 adds `cellText` to ops; clipboard copy/cut + paste is ONE `copy`/`cut` op carrying `src` (source) and `dst`/`range` (destination) so `{src:^8}: 📄复制 {CellText[0:7]}...\n{dst:^8}: 📋粘贴` renders both lines; clearing cells is a `delete` item (`op: "clear"`) with the cleared text, row/column delete previews the deleted cells; text paste stays a `paste` op with destination text; built-in copy/cut defaults show both lines. |
| 2026-12-29 | Operation history templates and visible focus: `setting.yaml`'s top-level `display:` is read (filespace dock/hidetime/margin, warning-mdi, reload-hint, history templates; `local.display:` still accepted and merges over it). `display.history` is a list of `{item, fmt}` entries that format the history rows: `modify` shows `{src}: {A}` and `{dst}: {B}` on two lines (old value under the source cell, new value under the destination cell) with padding specs (`{A:^5}`, `{B:<3}`); `format` emits one op per changed style property (font size `18pt -> 19pt`, font name `等线 -> 宋体`, bold/italic/underline/strikethrough/font position/number format/alignments/wrap/shrink/indent/rotation/borders/fill pattern) as `Format [{style}]: {A} -> {B}` (zh `格式[字号]: …`); `forecolor`/`backcolor` emit the old/new colours as `#RRGGBB` or null and the row shows the nearest of the nine palette squares (red, orange, yellow, green, blue, purple, black, white, brown; automatic/no colour = white) with the palette name and actual hex in the accessible name; copy/cut/paste, clear, row/column delete and insert, add/rename sheet use their own templates; items without an override keep built-in (translated) defaults. Clicking a history row (or `ui.history.go`) selects the changed cells — paste destination, or the bounding range of the step's cells/ranges, or activates a new/renamed sheet — and scrolls the sheet to that visible focus, and scrolls the history list to the current row; `ui.history.go` reports `focus`. Engine `history.steps` v2 adds `item`, `src`, `dst`, `A`, `B`, `style` to each op. |
| 2026-12-29 | Operation history panel and external-save reload: a tall vertical button on the right of the open files opens `ui.history.toggle`'s panel next to the file list, listing the active workbook's undo/redo steps newest first (the current step is `Latest`, or `Current` after undoing; steps ahead are dimmed `Redo`). Each row shows what changed from the engine's `history.steps` query (built from the undo snapshots and per-step command hints): `A1: ■ "abc" → ■ "dddddasdf"` for value edits, `A1:B3: ■ copy`, `A1:B3: ■ cut`, `D1:E3: ■ paste`, `A1:B3: ■ clear`, `1:1: ■ delete`, `A:B: ■ delete`, plus insert/format/sheet ops, with clickable rows (Enter/Space too) that undo or redo as many steps as needed (`ui.history.go`). Open files are watched every 250 ms: when a clean workbook's file was saved by another program it reloads from disk with `file.reload` (selection and sheet kept, sheet identities and scroll preserved, undo/redo cleared, clean again) and the status bar right of Ready shows `Reloaded <file>` on green, blinking `reload-hint: [on_ms, off_ms, count]` (default `[100, 400, 3]`) via `ui.fileList.reloadConfig`'s live settings; a workbook with unsaved edits is never replaced and this app's own saves never blink. `setting.yaml`: `local.display.filespace.margin: [top, right, bottom, left]`, `local.favourite.list` entries `{fontcolor, backcolor, file}` with `{path.<name>}`/`{pwd}` placeholders and `*`/`?` globs (pinned before starred favourites), `local.path`, top-level/local `reload-hint`; `dir` templates keep their leading spaces; config reloads every 400 ms even while the pane is folded. |
| 2026-12-28 | Saving to mapped network drives: saving a workbook on a mapped drive (reported for `Z:\DiagnosticConfig参考.xlsx`: 系统找不到指定的路径, os error 3) wrote the temporary file and then failed at the rename, leaving `.gridcraft-*.sctmp` behind — cap-std's Windows rename builds its paths from the drive handle's `\\?\UNC\...` final name and strips the prefix into a relative `UNC\...` path. On Windows `atomic_write` now falls back to `std::fs::rename` on the save's absolute target path (mapped drives and UNC shares alike) when the handle-relative rename fails, and removes the temporary file by that path. Verified open → edit → save and Save As on `Z:` (and a normal `D:\WorkSync` save) |
| 2026-12-26 | Find and Replace, after the report that Ctrl+F did not focus the box: Ctrl+F (Cmd+F) and Ctrl+H (Cmd+H) put the caret back in "Find what" while the dialog is already open too — after a click on the sheet or after Enter (which now keeps the caret in the field). The box starts with the text of the cell under the cursor, whole text selected so typing replaces it; the dialog shows the current cell (live as the selection moves, like the Name Box); and a pasted search text is trimmed before it is searched (the box keeps what was typed, `with` is untouched) |
| 2026-12-26 | File list performance: the paths the pane formats every frame are canonicalised once and memoised; the history sync returns at once when the open documents did not change and no history was read from memory.yaml; the active preview reuses the open rows built for the draw instead of building them again; the config poll only schedules the next look when it ran |
| 2026-12-26 | Auto-reloading config: the file list looks at `setting.yaml` and `memory.yaml` about twice a second (and `setting.yaml` again before each file open) — an edited row template, `warning-mdi`, `dock`/`hidetime`, history, favourite list or remembered width applies in place without a restart; the dock side moves the pane and a width edited into memory.yaml resizes it. A half-written save is ignored and retried, and the app's own memory writes change nothing |
| 2026-12-25 | File-list memory: `memory.yaml` now remembers the history (at most **five** files), the favourite files and the file list's dragged width (`filespace.width`); the user's templates and display flags stay in `setting.yaml`. Open files and History rows have a star button that appends the file at the end of the Favourite section (below History), and favourite rows have an unstar button; new `ui.fileList.favourite` / `ui.fileList.unfavourite` commands |
| 2026-12-25 | One GridCraft window from outside the app: a later launch (double-clicking a workbook in Explorer, Open With) hands its files to the running instance and exits, so the workbook opens in the window in use and the previous one stays under Open files instead of a separate window that knows only that file. Runs with `--control`, `--sample` or without preferences stay independent; `GRIDCRAFT_SINGLE_INSTANCE=1|0` overrides |
| 2026-12-25 | Filespace settings: `local.display.filespace.dock` puts the file list on the left (the default) or the right of the sheet, and `local.display.filespace.hidetime` (seconds; 0, the default, never) folds it into its small strip that long after the pointer leaves it — moving the pointer into the file area opens it again, and a manual fold stays folded until the pointer comes back; `dock`/`hidetime` are reported in `ui.fileList.settings.filespace` and shown in the default `setting.yaml` |
| 2026-12-24 | One window, many open workbooks: opening a file (file list, File › Open, a drop, the command line) now switches the native window in use to it, while the workbook it showed stays open — listed under Open files with its unsaved edits, active sheet, selection (multiple areas too) and scroll position — and is not moved to History; clicking an open file brings it back into the same window exactly as it was, and a history file opens beside the open ones. Only View › New Window, the file list's new-window button and File › New get a native window of their own (`doc_windows` keeps a parked engine window per open workbook; `window.list` still lists them all). Untitled workbooks are listed under Open files by title. The status bar now spans the whole window (under the file list) and gives the file name left of Ready and the directory right of it all the room left of the zoom controls, cutting only what still does not fit |
| 2026-12-24 | Favourite files: the `local.favourite` section in `setting.yaml` (row templates `name`/`dir` plus a `list` of file paths or final-part `*`/`?` wildcards; `{pwd}` is the folder holding grid.exe and `{path.NAME}` reads a value from `local.path`) is shown in its own Favourite section at the bottom of the file list, below the whole History list (not mixed into history rows). Rows use the favourite templates, open on click, get the new-window button, and have no remove icon; `ui.fileList` adds `favourite` rows and `settings.favourite` / `favouriteList` / `paths`; the default `setting.yaml` includes the section. Superseded 2026-12-25: favourites are now starred from the file list and remembered in `memory.yaml`; `favourite.list` and the `path`/`{pwd}` patterns are no longer read (the name/dir templates stay in `setting.yaml`). |
| 2026-12-24 | File list settings: `setting.yaml`'s `local.opened` / `local.history` are now mappings with a `name` template for the first line and a `dir` template for the gray directory line (`dir: ""` leaves the line out; the earlier one-line form is still read and split at `{dir}`, and flow mappings work); rows, accessible labels and the Ready name/directory preview follow those templates (a missing folder leaves the directory line out); `local.display.warning-mdi: false` makes `file.open` skip the engine's warning message box (the non-blocking notice bar still carries the warnings; `true` is the default); `setting.yaml` is read again before each file open, so an edited template or flag takes effect on the next open without a restart; the default `setting.yaml` shows the new shape |
| 2026-12-23 | File list refinements: each item is one control drawn as two lines — the file name above the directory in gray — with the directory shown from `local.opened`/`local.history`; files of one directory are adjacent in both lists; the close control is a small cross icon and a window-with-plus icon left of it opens a new window (another window on an open workbook, a new-window open for a history file); clicking an item opens it in the current window (an already-open workbook comes forward; a dirty one asks Save Changes first, Cancel keeps it, the same native window keeps its place via a `doc_windows` remap); the status bar shows the file name left of Ready and the bracketed directory right of it; the pane's resize width has no upper limit; `ui.fileList.open {path, in?: current\|new}` and `ui.fileList`'s `name`/`dir`/`hint` fields document the new behaviour |
| 2026-12-22 | Left file list beside the sheet: open workbooks (one row per path; click switches, `[x]` closes through File › Close and asks before dropping changes) above closed-file history (click selects, Move to this file opens or switches; `[x]` forgets); rows use `setting.yaml`'s `local.opened` / `local.history` formats (`{fn}`, `{e}`, `{fne}`, `{dir}`, Python-style widths); Ready previews the hovered/selected path; a small chevron folds the pane into a 30-point expander; `memory.yaml` and `setting.yaml` live beside the executable and are driven through `ui.fileList*`; opening the same file by another spelling now switches to the open workbook; when the settings-folder log is refused the desktop logs to `logs/` beside the executable for a portable run |
| 2026-12-10 | Recalc: defined names are static precedents (a range name contributes its range, a LAMBDA name the references in its body; parameters and LET variables are bound names), so a column of LAMBDA calls is no longer re-evaluated on every edit, and neither is a formula using LET variables or LAMBDA parameters, which also made a formula dynamic before, unless the formula falls under the cases that stay dynamic, listed on the precedent walk (`precedents` in `crates/calc/src/eval/special.rs`); with iterative calculation on, a formula holding a name, a LET variable, a LAMBDA parameter or a call to a function not built in stays dynamic, as before, so loops through or fed by one move at every calculation as before, and a formula calling a database function or reading a spill inside a range operand (`B2:(B1#)`) is dynamic now without any name, so a loop through or fed by one moves at each unrelated edit, where it previously stayed still and Excel moves it at every calculation; a name's definition is parsed when it is written, as a cell's formula is, and the evaluator and the precedent walk read that tree, so neither parses it again. The auditing commands (Trace Precedents, Trace Dependents, Select Precedents, Trace Error) follow defined names through these static areas, closer to Excel: `F1 =Spot*2` with `Spot` naming `Sheet1!$B$3` traces B3, where previously nothing was traced. About 8× faster on a LAMBDA-heavy workbook of 51,014 formulas (release build, 2011 four-core i5-2500S iMac, Linux): open, three edits and save ~1,292 s → ~165 s, open alone about 2×, ~312 s → ~164 s (one run each; the other figures are medians of three runs); on a lookup-heavy workbook of 41,232 formulas about 7×: open, three edits and save ~145 s → ~21 s, open alone about 2×, ~36 s → ~17 s (measured 2026-12-09 and 10 on this change against main as of `eef35f26`). The saved values are hash-equal to main's on both edit runs |
| 2026-12-02 | Agents in the open window: while the ArtCraft Launcher's AI agents switch names GridCraft, plain `gridcraft-cli mcp` reaches the open window by itself (no port or token in the client's configuration; the window proves it holds the token first), confined to the agent folders; File › Options › Agents shows the link and the folders, the `agent_folders` tool names them, and `--headless` / `--when-closed` choose a session without a window; `--connect` is deprecated (#5012) |
| 2026-11-16 | A selected chart outlines its data as Excel does (series names red, category labels purple, values one blue block), and dragging a corner of the values outline changes the cells the chart plots: series keep their formatting, a wider block adds series, aligned names and labels follow, one undo step, Esc cancels; `chart.setValuesRange` does the same for scripts, the CLI and MCP (#4389, #4390) |
| 2026-11-06 | A sheet keeps its own scroll position when sheets are inserted, deleted or moved before it: a new PivotTable or inserted sheet opens at the top instead of where its neighbour was scrolled; a closed window's positions are let go (#3485) |
| 2026-11-02 | Form controls: Insert › Controls places buttons, sliders (scroll bars) and spin buttons on the sheet. A slider or spin button holds a whole number from 0 to 30000 in a linked cell (a drag or a held arrow is one undo step, and editing the cell moves the control); a button runs a macro or one command through the macro policy, asking first in a workbook opened from a file; Assign Action and Format Control edit them, and XLSX files read and write them (control properties, `<controls>` and VML), alongside the form controls GridCraft keeps unchanged |
| 2026-11-02 | Dialogs take ranges by selection on the grid: reference boxes (RefEdit) with a collapse button that shrinks the dialog while the person selects, in Goal Seek, Solver (including the Model Range of Load/Save) and Data Analysis; while collapsed, the arrow keys move the selection and Shift+arrow extends it, and F4 cycles a reference's anchors |
| 2026-11-02 | Python mode in the formula bar: Ctrl+Alt+Shift+P, `=PY` then Tab, or editing a Python cell edits its code in the formula bar, with Enter for a new line, Tab to indent and Ctrl+Enter to commit through `python.set`. The code still doesn't run |
| 2026-11-02 | Python cells as data: `python.set` stores code in a cell, Python cells copy, move, fill and undo like formulas, and `.xlsx` reads and writes Python cells as [MS-XLSX] specifies (`_xlfn._xlws.PY(index,0 or 1)`, the code in the workbook's Python part) with cached values and spills, so such workbooks open with their results; nothing runs Python (new code shows `#BLOCKED!`), and opening a file limits code size, result size and spill ranges |
| 2026-11-02 | Equations: Insert › Equation (a split button with a gallery of examples) and an editor with quick-insert buttons, the error underlined at its position and a live preview; `insert.equation` and `equation.edit`; LaTeX laid out by RaTeX inside the new `gridcraft-math` crate, capped and panic-guarded, and cached on the shape so that painting never runs the layout engine; xlsx writes Office Math with a plain-text fallback and the source in `descr`, and reads Office Math back into LaTeX; PDF prints equations with the standard Symbol font and `[?]` for anything else |
| 2026-11-02 | Solver writes a Sensitivity report: Simplex LP shadow prices, reduced costs and allowable ranges from the final tableau; GRG Nonlinear reduced gradients and Lagrange multipliers from difference gradients, at a Karush-Kuhn-Tucker point only; Solver Results offers it where it applies (no score change) |
| 2026-11-02 | Floating objects: charts, pictures, shapes and slicers share one selection with a frame of eight resize handles (each moves only its own edges, also on right-to-left sheets); Delete or Backspace deletes the selected object and Escape drops the selection; slicers follow row and column edits and sorts like the other objects; chart series follow cut-moves and sheet renames and deletes; a copied sheet gives its objects fresh ids; `ui.inspect` reports `selectedObject` and `ui.object.select` selects any object (#190, #213) |
| 2026-11-01 | Chart data tables are available from Chart Design › Add Chart Element and Format Chart Area. Tables follow live source values and number formats, keep blank cells blank, offer legend keys and border settings, and survive XLSX save/reopen; the shared renderer includes them in print and PDF. Readiness estimates unchanged. |
| 2026-11-01 | XLSX keeps the first visible workbook window's active sheet and display settings together, falling back to the first view when all are hidden. Tab ratios are normalized to 0–1000 on import and export; invalid numeric text uses 600. Synthetic round trips cover isolated attributes, missing views, and active tabs after sheet deletion/reordering; firstSheet remains separate #2264 work (#3057). |
| 2026-10-31 | Esc in File › Info, Print or Options first leaves the text field; the next Esc returns to the sheet (#3035) |
| 2026-10-31 | CSV and text open detects each column's date order: a value that reads only day first (`31/05/2026`) makes the column day first, a value that reads only month first (`12/31/2026`) makes it month first, an all-ambiguous column keeps month first with a warning, and a column with both kinds stays text with a warning (#2765) |
| 2026-10-31 | Recently Used lists the functions most recently entered in a formula from any source (ribbon, control channel, MCP, scripts), kept with the preferences and returned by `formulas.recentlyUsed`; the Insert Function dialog takes Excel's title and a working category list (Most Recently Used, All, each category) |
| 2026-10-31 | Formulas › Function Library as a big Insert Function button, the AutoSum split button and three columns of labelled small buttons, each category book in its own colour; category menus end with Insert Function… on that category; More Functions cascades into the remaining categories; Home › Editing shares the AutoSum menu; the MR key tip opens Recently Used |
| 2026-10-31 | System and embedded CJK fallback text shares the Latin baseline in cells, editors and window titles (#1265, #2621). Symbol and emoji alignment, manual row heights and clipping are unchanged |
| 2026-10-26 | Excel open check (`packaging/windows/excel-open-check`): saves workbooks with `gridcraft-cli`, opens each in real Excel through COM so a repair counts as a failure, and records pass or the failure per file; 0.12.1 over 18 public fixtures and 7 feature scenarios: 24 of 25 open cleanly, the other is the legacy-formula slowness of #410 |
| 2026-10-26 | Paste Special ▸ Transpose turns a formula's references with the cell that carries it, as Excel does: the row offset becomes the column offset and the other way round, so `=A3+1` copied from A3:A4 and pasted at C3 reads the cell to its left (`=C3+1`) instead of keeping the offset it had in the column; a reference pinned with `$` is left standing, a whole row or column comes back as a cell range open to the sheet's edge, and one off the grid is `#REF!` (#2450) |
| 2026-10-25 | Charts: 100% Stacked Line and 100% Stacked Line with Markers (`insert.chart` `{type: "line", subtype: "stacked100"}` and `"stacked100Markers"`), drawn as each value's share of its category's total; XLSX `percentStacked` line charts open as 100% stacked instead of stacked |
| 2026-10-26 | PDF preserves Context/LTR/RTL reading direction through wrapping and drawing; RTL sheet cells, borders, headings, objects and sparklines mirror consistently |
| 2026-10-26 | Arabic PDF export shapes licensed glyph outlines and preserves searchable logical text; characters the font lacks, or a missing Arabic font, fall back to the standard fonts instead of failing the export |
| 2026-10-26 | Arabic bidi display/editing preserve logical source text; per-cell reading direction is editable and survives undo, XLSX and conditional-format priority |
| 2026-10-26 | Arabic text shows in cells and the interface through a system, fontconfig or craft-fonts Arabic face; workbook fonts keep their script fallbacks |
| 2026-10-26 | `cargo xtask bench`: ten fixed in-code workbooks (100k rows) time edits, formula entry, Calculate Now, sort and XLSX save/open, check their results and compare with a saved baseline. On an M2 Pro a 100k-dependent edit recalculates in 90–106 ms and 300k formulas in 395–455 ms |
| 2026-10-25 | Fill handle: from numbers, the right-drag menu offers Linear Trend and Growth Trend, which continue the best-fit line or exponential curve of the source (1, 2 gives 3, 4, 5 or 4, 8, 16) |
| 2026-10-25 | AutoSum over a selection does what Excel does: a selected row gets one total to its right (in its last cell if that is empty), not a one-cell total under each cell; a block whose last column is empty gets each row's total there, one whose last row is empty each column's, and with both the corner gets the total of the block; otherwise totals go under each column as before |
| 2026-10-24 | Macro interface ([macros.md](docs/macros.md#in-the-window)): an Automate › Macros group (Record Macro, which turns into Stop Recording, Use Relative References, Run Macro with recent macros); "Recording · N steps" with Stop in the status bar; a Record Macro dialog (checked name, free Ctrl+Shift shortcut, description); the Macros dialog lists macros beside Automate scripts and a VBA project, with Run, Step Into, Edit, Create, Delete and Options; Ctrl+Shift+letter macro shortcuts; questions that offer Run, Overwrite, Shift Down or Shift Right; a step editor with a breakpoint gutter, drag to reorder, a command picker, reference boxes that switch between relative tokens and absolute references, Inputs and Output tabs, a debug bar (Check, Run, Step, Continue, Run to Here, Stop with keep or undo) and grid overlays for inputs, writes, conflicts and the current step |
| 2026-10-24 | Go To lists the named ranges of every sheet (`Sheet2!Name` for a name scoped to another sheet; hidden names, constants and formulas left out) and the references entered before, a double-click goes to an entry, and the Reference box takes several names or references separated by commas (`Price, Type`, `B14:C22,F19:G30`) |
| 2026-10-24 | Status bar: a right-click opens a menu that sets which selection statistics show (Average, Count and Sum by default; Numerical Count, Minimum and Maximum are new), kept with the preferences (`view.statusBar`) |
| 2026-10-24 | Ctrl+Shift+U (Control+Shift+U on a Mac) expands and collapses the formula bar, on the grid and while editing (`view.expandFormulaBar`); on Windows and Linux it used to underline |
| 2026-10-24 | Fill handle: from a date, the right-drag menu and the Auto Fill Options button offer Fill Days, Fill Weekdays (Saturday and Sunday skipped), Fill Months and Fill Years |
| 2026-10-24 | PivotTables: Enable show details (`pivot.options` `enableShowDetails`); turned off, Show Details and double-clicking a value cell list no records, and XLSX files keep the setting (`enableDrill`) |
| 2026-10-24 | PivotTables: right-clicking a value, subtotal or grand total cell offers Show Details in the cell menu, which lists the cell's source records on a new sheet as double-clicking does |
| 2026-10-24 | Sheet tabs: dragging the handle between the tabs and the horizontal scrollbar gives the tabs more or less of the bar, as in Excel; each open workbook keeps its own share |
| 2026-10-24 | Charts: 100% Stacked Area (`insert.chart` `{type: "area", subtype: "stacked100"}`), drawn as each value's share of its category's total; XLSX `percentStacked` area charts open as 100% stacked instead of stacked |
| 2026-10-24 | XLSX charts keep what GridCraft doesn't model on save: an embedded chart that was not edited (moving or resizing aside) is written back from its original chart part, with its style, colour and user-shape parts, while every sheet its formulas name still exists; an edited chart is written from the model as before (#1668) |
| 2026-10-24 | XLSX: a password to modify (`fileSharing`) is kept on save, and opening such a file asks for the password or opens it read-only (never checked against Excel) (#921) |
| 2026-10-23 | File › Print › Settings offers Print Selection next to Print Active Sheets and Print Entire Workbook; several selected areas print one after the other, as in Excel |
| 2026-10-23 | Accounting negatives in text: `$(1,234)`, `$ (5)` and `(5)%` read as negative numbers when typed, coerced by arithmetic or passed to VALUE, like Excel 365; `(-5)`, `((5))`, `$5%` and dates or times in parentheses stay text |
| 2026-10-23 | Calc: `INDEX(A1:C3,2)` (one index on a reference of several rows and columns) is `#REF!` as in Excel, instead of the whole row; `INDEX(A1:C3,2,)` still gives the row |
| 2026-10-22 | Formula hardening: digits too many for a finite number are text, so `"1 <400 digits>/<400 digits>"` no longer coerces to NaN; a NaN column index in VLOOKUP, HLOOKUP and the D-functions is `#VALUE!` instead of an index underflow; REGEXREPLACE stops building a result as soon as it can only be too long (a worst case went from 1 GB to 7 MB) (#2163, #2162) |
| 2026-10-22 | View › New Window and Arrange All on the ribbon. Arrange All tiles, stacks side by side or top to bottom, or cascades the native windows over the main window's monitor, the active one first. Two windows on one workbook show different sheets without copying the workbook or marking it changed; Save records the sheet of the window used last. A dialog stays in the window it was opened in |
| 2026-10-22 | On the desktop every workbook window is a native window of its own: New, Open and New Window open one, each keeps its own cell draft, dialog and ribbon, and the macOS menu bar acts on the window focused last. Closing one of several windows on a workbook doesn't ask; closing a workbook's last window, or quitting, asks about unsaved changes in that window. The last window closed quits on Windows and Linux; macOS keeps running with the menu bar. First craft-libs `craft-window` use (window list and viewport driver) |
| 2026-10-22 | View › New Window opens a second window on the same workbook (it used to open a copy whose Save overwrote the original): each window has its own selection, active sheet and scroll, titles read "Book1:1" / "Book1:2", and Switch Windows, Hide, Unhide and Close act per window. The control channel, CLI `send` and MCP tools take an optional `window` or `doc` id and default to the active window; `window.list` (MCP `list_windows`) lists the windows |
| 2026-10-22 | Typing in a cell and then choosing File › New no longer strands the first workbook: the entry is committed into its own workbook before any File or window command (a refused entry stays open and stops the command), View › Switch Windows and the macOS Window menu list the open workbooks with unsaved markers, `view.switchWindows {doc}` switches by a stable workbook id, and the macOS Quit item asks about unsaved workbooks |
| 2026-10-21 | Data validation lists are searchable: typing into the cell filters the dropdown to entries with a word starting with the typed text (case ignored, and the accents of Latin letters such as é, ç, ß, ł, ș, ǎ and Vietnamese ộ: Latin-1, Latin Extended-A and -B, Latin Extended Additional; other scripts keep their marks), and Enter or Tab takes the highlighted entry; `data.validationList` exposes the same search to the CLI, MCP and agents |
| 2026-10-21 | Page Setup paper sizes match Japanese Excel: `B4`/`B5`/`B6` are the JIS sizes (ISO B4/B5/B6 stay reachable by name), so a Japanese B5 worksheet prints at 182×257 mm; Japanese Postcard (100×148 mm), Double Postcard (148×200 mm), Envelope #3/#4 (120×235/90×205 mm), Kaku #2/#3 (240×332/216×277 mm) and A6 are added, both sizes reach the PDF page (`file.exportPdf`/`file.print` MediaBox) and the size survives an XLSX round-trip; the Page Layout Size menu lists them. `B4`/`B5` used to be the ISO sizes, which is changed here |
| 2026-10-20 | Japanese interface catalog covers every key the Brazilian Portuguese catalog translates: the 398-label shared core plus 545 dialog, message, Backstage and menu strings (943 total, ~43% of ~2,200). A test parses `pt.rs`'s source, so the two catalogs stay in step |
| 2026-10-20 | Interface translated into Dutch (518 labels: ribbon, context menus, File view, dialog titles, Options); `nl`, `nl-NL`, `nl-BE` locale tags resolve to Dutch |
| 2026-10-19 | Long flat operator chains (`=A1+A2+…`) up to Excel's 8,192-character limit (4,096 operands): entering, filling, inserting rows, undo, Evaluate Formula and XLSX save no longer overflow the stack; chains past 64 operands are saved as plain formulas, not dynamic arrays; Spanish formula entry accepts chains past 256 operands (#916) |
| 2026-10-19 | Linux: "Use system setting" for the theme keeps following the desktop when the XDG Desktop Portal stops answering: each read gives up after 2 s and the next poll reconnects, where one unanswered call stalled the watcher for the rest of the session |
| 2026-10-18 | DATEVALUE/TIMEVALUE use the shared Region parser; native/CLI `--region` applies before opening, and `app.region` recalculates dependents while preserving dirty/undo state ([repro](docs/date-order-repro.md)) |
| 2026-10-16 | Memory: undo steps share a sheet's picture bytes and the workbook's VBA project instead of copying them: 50 edits on a sheet with a 20 MB picture keep 22 MB instead of 992 MB |
| 2026-10-16 | Custom Sort dialog: header-named column dropdowns, smart Order labels, add/delete/copy/move levels, resizable window, selection follows the headers checkbox and returns on close; a selected block (such as a table's totals row) is sorted as selected |
| 2026-10-16 | Memory: floating pictures are decoded at about the size they are drawn, with limits, into a cache bounded by bytes and dropped with their workbook, instead of at full size into one that never let go; two open workbooks no longer show each other's picture. 12 large pictures scrolled through keep 40 MB of textures instead of 258 MB, and none once the workbook closes |
| 2026-10-16 | The web app keeps its preferences between visits (#1562): theme (dark mode), interface size, language, editing options and the rest of what the desktop app saves in `ui.json` and `prefs.json` are kept in the browser's `localStorage`, written as soon as they change |
| 2026-10-16 | Memory: the interface and script fallback fonts are read once per run and shared with egui instead of copied into it: an empty workbook settles at 158 MB instead of 258 MB on macOS |
| 2026-10-15 | Function help in Brazilian Portuguese: every description and argument name (479 and 283) |
| 2026-10-15 | XIRR matches Excel's solver bit for bit on ordinary flows (its bisection answer, about 1e-8 from the exact root, instead of the exact root), with known differences in some `#NUM!` cases; IRR uses Newton on the discount factor like Excel (`#NUM!` where Excel gives up) |
| 2026-10-15 | File › Options › Formulas: Maximum Iterations and Maximum Change fields for iterative calculation, disabled while it is off, with Excel's limits (1 to 32767, 0 or more) |
| 2026-10-15 | Function help follows the interface language: argument hints, autocomplete, Insert Function (search and readable categories) and the Formulas-tab menus read per-language tables of descriptions and argument names; Spanish keeps its 10 functions in the new format |
| 2026-10-15 | Row auto-fit counts a cell's line breaks only when the cell wraps, as Excel does: a file whose unwrapped cells hold multi-line text no longer opens with tall rows (typing a break still turns wrap on and grows the row) |
| 2026-10-15 | XLSX PivotTables on a data connection or the Data Model are kept on save (they were dropped), with the Data Model (`xl/model/item.data`) byte for byte; Excel opens the result without repair and refreshes it |
| 2026-10-15 | Keyboard: F8 Extend Selection and Shift+F8 Add or Remove Selection: arrows and clicks extend from the anchor or build multi-area selections without holding Shift or Ctrl, the status bar names the mode, and Esc, the key again or editing a cell ends it |
| 2026-10-14 | XLSX PivotTables whose source is a range or name in another workbook are kept on save (they were dropped): table, cache and records parts unchanged, style references renumbered; Excel opens the result without repair and refreshes it |
| 2026-10-14 | SORT, SORTBY and Data > Sort order numbers exactly like Excel, so 0.3 sorts before `=0.1+0.2` whatever the input order; `=` and COUNTIF keep their 15-digit comparison |
| 2026-10-14 | Set precision as displayed is applied: with the option on, formula results, spills and numbers typed or reformatted are stored as their number format shows them and formulas calculate from those values; `formulas.calculationOptions` gains `precisionAsDisplayed` (turning it on rounds existing constants; locked constants on a protected sheet keep their value; numbers written to a new sheet are rounded too) (#1343) |
| 2026-10-14 | Lookups (MATCH, XMATCH, VLOOKUP, HLOOKUP, XLOOKUP, LOOKUP) compare numbers exactly like Excel, so a computed key such as `=0.1+0.2` no longer finds 0.3; `=` and COUNTIF/SUMIF keep their 15-digit comparison |
| 2026-10-14 | RATE matches Excel's solver: the same last iterate for slowly converging cases (about -100% when the future value is 0, instead of `#NUM!`) and `#NUM!` where Excel's iteration can't reach a very large rate |
| 2026-10-14 | Functions: EOMONTH, EDATE, WORKDAY, NETWORKDAYS, YEARFRAC, WEEKNUM, the bond and coupon functions, DISC, BIN2DEC, IM* and the other Analysis ToolPak functions give `#VALUE!` for a reference to more than one cell in a value argument, as Excel 365 does, instead of spilling; array constants and computed arrays still lift |
| 2026-10-14 | Protect Sheet on a protected sheet: Home › Format, its keytips (HOP, RPS) and the tab menu now read Unprotect Sheet… and unprotect (straight away without a password); a protected sheet that forbids selecting locked (or unlocked) cells is enforced for clicks, arrows and Go To, and the Protect Sheet dialog has the select options (#1346) |
| 2026-10-14 | XLSX self-contained `extLst` entries are kept on save: x15 and x14 workbook properties, the workbook compatibility version and Excel for Mac entries, alongside calcFeatures; extensions that point at other content (slicers, timelines, data model, Google Sheets data) stay dropped and are named in an open warning |
| 2026-10-14 | `.xls` (Excel 97-2003) files open with their formatting: fonts, solid and pattern fills, borders (with diagonals), alignment (rotation, indent, wrap, shrink), locked and hidden cells, the workbook's custom colour palette, its Normal font and its user-defined cell styles |
| 2026-10-14 | XLSX: formulas opened with dynamic-array metadata (`cm`) keep it on save, with `xl/metadata.xml`. Before, a formula returning one value lost it (11 of 40 corpus files that have the part lost it entirely), and Excel recalculated some of them with implicit intersection (`SUMPRODUCT(IFERROR(...))` changed value) |
| 2026-10-14 | Recalculation: a dynamic array's anchor given a new formula that reads its old spill area (`A1` was `=SEQUENCE(3)`, becomes `=SUM(A2:A3)+1` or `=SEQUENCE(1,A2+1)`) sees that area empty instead of the old values |
| 2026-10-14 | Recalculation: when two arrays of one recalculation want the same empty cells, the formulas that read the one laid out second (at its anchor or over the cells it would have spilled into) read `#SPILL!` and empty cells instead of its values |
| 2026-10-14 | Border keytips: each Alt, H, B letter applies the preset Excel's Borders menu gives it (H,B,O bottom, H,B,B bottom double, H,B,N no border, H,B,A all borders and the rest); they all drew a bottom border before. H,B,M opens Format Cells on the Border tab |
| 2026-10-13 | Charts: label shortening needs about nine text measurements instead of up to 400, side legends stop measuring once the column is at its cap and treemap layout avoids per-item allocation (#1149) |
| 2026-10-13 | Formula-entry Command/Ctrl-click inserts another reference with the locale's argument separator; Shift-click extends from a stable, sheet-aware anchor. Pointer tests cover repeated clicks, reversed ranges, ordinary replacement, typed separators, Spanish syntax, sheet switches and keyboard continuation. Readiness estimates unchanged. |
| 2026-10-13 | `formulas.evaluate` (`gridcraft-cli eval`, MCP `evaluate_formula`) refuses what entering the formula in a cell refuses, with the reason (`=SUM(1;2)`: "expected `,` or `)`"), instead of `#NAME?` for any formula that doesn't parse |
| 2026-10-13 | Colour menus: Fill Color, Font Color and the Format Cells pickers end with Recent Colors (the last ten custom colours) and More Colors… (hue/saturation area, RGB, hex box, preview, OK/Cancel) (#928) |
| 2026-10-13 | Multi-level category axes: a category range two or more columns wide beside a column of values (year beside month, Excel's `multiLvlStrRef`) draws its innermost labels across the plot and the outer levels in rows under them with group separators (columns beside the labels in bar charts), instead of flattening the two columns into twice as many categories; saving writes the reference back as `multiLvlStrRef` with Excel's level caches, so the axis survives a round trip |
| 2026-10-13 | Charts: a huge trendline forecast no longer collapses the chart: on a category axis it adds at most four times the data in empty slots (at least 32), the line is sampled over the plot only, and forecasts read from XLSX or set by command are clamped, NaN and infinity becoming 0 (#1148)
| 2026-10-13 | XLSX export writes a picture used on several sheets once, as one `xl/media` part every drawing points to (it wrote a copy per drawing: a 16-sheet workbook with one 112 KB logo grew from 0.4 to 1.9 MB) (#985) |
| 2026-10-13 | XLSX: `[Content_Types].xml`, `_rels/.rels`, the workbook rels and `xl/workbook.xml` are the first zip entries (document properties last), so libmagic and PHP `finfo` detect the file type even with large properties (#1090) |
| 2026-10-13 | Conditional formatting: a rule gathers range statistics only when it reads them (top/bottom, above average, duplicates, scales, bars, icons) and borrows them instead of copying them per cell, so the per-frame lookup of an expression or cell-value rule no longer visits its whole range (#1098, part 1) |
| 2026-10-13 | Spills: an array that grows into cells another array's spill already holds is `#SPILL!`, in automatic calculation and after Calculate Now, as in Excel; a workbook reopened from XLSX keeps the spill layout it was saved with (#964, found by the command-sequence fuzz) |
| 2026-10-13 | Grid: resizing several selected columns or rows previews on the dragged one and applies the size to all on release; Esc cancels (#1082) |
| 2026-10-12 | Next/previous sheet navigation stops at the first/last visible worksheet instead of activating a hidden boundary sheet; the current selection is retained |
| 2026-10-12 | Quick Analysis (Ctrl+Q): a corner button and popup on multi-cell selections run conditional formats, charts, totals (`analysis.addTotal`), tables, PivotTables and sparklines (`analysis.addSparklines`) in one click (#791) |
| 2026-10-12 | GETPIVOTDATA reads PivotTable values by field and items (#284) |
| 2026-10-12 | PDF writer: objects are written straight to the output, identical pictures are stored once, style operators are emitted only when they change, `q` nesting is limited to 28 and polyline joins no longer leak into later strokes (#816) |
| 2026-10-12 | Insert › Text › WordArt (`insert.wordArt`, `wordArt.set`): floating decorative text with 10 original styles, outline and shadow, in-place editing, XLSX and print (#784) |
| 2026-10-12 | Number formatting: one table of built-in formats (xlsx); numbers, dates and General render with one scratch buffer instead of per-token strings; output unchanged, checked against digests recorded from the old code (#817) |
| 2026-10-21 | Macro engine ([macros.md](docs/macros.md)): typed, declarative macros saved in the workbook (a JSON field; hidden names in xlsx); declared inputs checked with messages that name the cells; tokens (`Input.col(2)`, `Row`, `Output`, `Name:Total`, `{{…}}` in formulas); one undo step with full rollback; a footprint dry run with ask, fail, overwrite, shift down or shift right; a policy that keeps macros away from files and the app, with approval for macros in opened files; Repeat, If and Stop steps; a debugger; a relative recorder; `macro.*` commands beside the unchanged Automate scripts |
| 2026-10-13 | Performance: a chart is resolved and rendered once per change of its workbook, zoom or fonts instead of on every frame; idle frames, hovering and scrolling reuse it (#1139, part of #1098) |
| 2026-10-13 | Charts: work and memory are bounded by series x points (2,000,000 per chart: every series keeps its first points; 16 trendlines per chart), hairline columns and bars are merged per pixel column, series ranges are clipped before they are evaluated, the moving average is linear and rendering clean data no longer copies it (#1147) |
| 2026-10-13 | Charts: one combo plot-kind rule for resolving and drawing; ticks of a scale off the step grid keep their own values (#1146) |
| 2026-10-12 | Security: the `--control` server requires an auth token (random, kept in a 0600 file or chosen with `GRIDCRAFT_CONTROL_TOKEN`) on each connection's first line and closes bad connections (#777) |
| 2026-10-12 | Rows auto-fit oversized fonts: opening a file and whole-row/column formatting grow non-custom rows to their tallest font (#833) |
| 2026-10-12 | Number formats: parsing a format code is linear in its length (long runs of `[`, `,` or `/` no longer take quadratic time), and an unclosed `[` is a literal when splitting sections as well as when tokenizing (#810) |
| 2026-10-12 | Number formats: a fraction denominator with 65,536 zeros no longer crashes; format codes are capped at 255 characters like Excel (longer codes display as General, `TEXT` gives `#VALUE!`) (#807) |
| 2026-10-12 | Security: cell hyperlinks open only http, https and mailto, after a confirmation; other schemes (file:, smb:, UNC, custom handlers) are refused (#777, part 1) |
| 2026-10-12 | Deleting several Ctrl-selected rows or columns removes them all in one undo step (#758) |
| 2026-10-12 | XLSX chart sheets are kept on open and save: the sheet, its drawing and chart (with style and colours) are written back unchanged in their place among the worksheets, and left out when the sheet they plot is deleted or renamed or a worksheet took their name (#727) |
| 2026-10-12 | CSV and tab-separated export is capped at 512 MiB: a sheet whose used range would expand to more (two cells far apart, such as A1 and XFD1048576, are 16 GiB of commas) is refused with the rows, columns and limit, before anything is allocated or written (#528) |
| 2026-10-12 | PDF writer hardening: text width cannot overflow, all-zero dash arrays and negative or NaN stroke widths are sanitised, non-finite sizes and positions draw nothing (#812) |
| 2026-10-12 | PDF export writes the document title and author as UTF-16BE when they are not ASCII, so viewers show accents, currency signs and non-Latin text correctly (#813) |
| 2026-10-12 | `TEXT()` over a range and chart labels parse each number format code once instead of once per value (#806) |
| 2026-10-12 | SUBTOTAL(109) over hidden rows recalculates after Row Height, AutoFit Row Height and Ungroup reveal rows (found by the command-sequence fuzz) |
| 2026-10-12 | Page Layout view: drag the margin edges on the rulers to set the page margins (resize cursor, live preview, value tooltip, one undo step, Esc cancels) (#792) |
| 2026-10-12 | Forecast Sheet gets Forecast Start: begin the forecast inside the history to compare it with the actuals (#785) |
| 2026-10-12 | Ink strokes save as unfilled DrawingML paths and reopen as editable ink with their points, colour and width; icons in #551 remain a follow-up |
| 2026-10-12 | The selection outline stays visible when extended to the last row (Ctrl+Shift+Down): its sides are cut to the viewport instead of stroking a 20-million-point rectangle (#687) |
| 2026-10-12 | File › Print selects a system printer, copies, duplex and grayscale, submits PDF jobs through craft-print on a worker and shows spooler errors; browser printing and PDF export remain available |
| 2026-10-11 | UI building blocks: theme tokens with a WCAG contrast test over both themes (icons and reference colours follow dark mode); ribbon scroll arrows and a large split button (Formulas › AutoSum opens its menu); the formula bar grows from one to five lines, then scrolls; a code editor widget with Python and LaTeX colouring |
| 2026-10-11 | Command-sequence fuzzing: random command sequences checked against undo/redo, XLSX round-trip and full recalculation; fixes for the table, legacy-array, spill, AutoSum, Watch Window and sheet-copy bugs it found |
| 2026-10-11 | Password-protected workbooks open: GridCraft asks for the password and decrypts Agile and Standard encryption (#11) |
| 2026-10-11 | Text boxes keep their formatting: run size, bold, italic, typeface, text colour and outline, alignment, vertical anchor and "no outline" (#377) |
| 2026-10-11 | Desktop printing opens the print PDF in the system viewer; Save As offers CSV, web page and PDF; macOS File › Properties opens File › Info (#370, #343) |
| 2026-10-11 | Windows: DirectX 12 shaders compile with FXC, so a missing or stray `dxcompiler.dll` no longer stops the app at start (#339, #354) |
| 2026-10-11 | Merged cells draw their whole outline: right and bottom edges come from the last column's and last row's cells (#376) |
| 2026-10-11 | Shrink to fit draws too-wide text and numbers in a smaller font inside the cell or merged area (#375) |
| 2026-10-11 | Shift+Space and Ctrl+Space select the row / column without starting an edit; Control+Space on Mac (#338) |
| 2026-10-11 | Workbooks reopen at their saved scroll position (`topLeftCell`, also with frozen panes) and save the current one back (#378) |
| 2026-10-11 | Protect Sheet passwords use Excel-compatible hashes and round-trip in XLSX `sheetProtection` (imported passwords verify instead of being dropped) |
| 2026-10-11 | Review › Protect Workbook opens a dialog with an optional password (Excel-compatible hash, kept in XLSX `workbookProtection`); unprotecting verifies it (#345) |
| 2026-10-11 | Formula bar, name box and dialogs fall back to the cell font: Hebrew (and any script cells can show) no longer turns into boxes there (#349) |
| 2026-10-11 | Headers and footers: first-page and odd/even variants are read, kept, printed and edited in Page Layout view; Insert › Header & Footer edits the header in place (#344) |
| 2026-10-11 | Legacy Excel 97-2003 `.xls` (BIFF8) import with formulas, number formats, merges, sizes and names (#121) |
| 2026-10-11 | XLSX pass-through: custom XML, external links, connections, query tables, printer settings, form/ActiveX controls and OLE objects are kept on save (#330, #324) |
| 2026-10-11 | Data › Forecast › Forecast Sheet: a new sheet with the history, FORECAST.ETS forecast, confidence bounds, statistics and a chart (#322) |
| 2026-10-11 | Startup no longer panics on a system font egui can't parse: fonts are validated and skipped (#226) |
| 2026-10-11 | Ctrl+drag on the fill handle swaps copying and extending a series (#264) |
| 2026-10-11 | Odd-period bond functions ODDFPRICE, ODDFYIELD, ODDLPRICE, ODDLYIELD: Financial 55 / 55 (#275) |
| 2026-10-11 | PERCENTOF and EUROCONVERT worksheet functions (#279) |
| 2026-10-11 | BAHTTEXT: amounts in Thai words with Baht and Satang (#291) |
| 2026-10-11 | TRIMRANGE: ranges and arrays without blank outer rows and columns (#296) |
| 2026-10-11 | Selected charts, pictures and shapes can be deleted from the keyboard (#213) |
| 2026-10-11 | Ribbon translated into German (266 labels; `de`, `de-DE`, `de-AT`, `de-CH` locale tags resolve to German) |
| 2026-10-11 | View › Interface size: a saved 75–200 % scale for the whole window (#230) |
| 2026-10-11 | View › Formula Bar and Zoom 100% reachable from the CLI and MCP (#289) |
| 2026-10-11 | Freeze panes by dragging the freeze handles on the header edges (#195) |
| 2026-10-11 | XLSX: threaded comments (replies, resolved, timestamps) and note visibility survive a save (#300) |
| 2026-10-11 | Cell checkboxes: Insert › Checkbox on the ribbon, Excel's Delete and value rules, XLSX round trip as Excel cell controls (#196) |
| 2026-10-11 | Review › Allow Edit Ranges with Excel-compatible password hashes, kept in XLSX (#307) |
| 2026-10-11 | PivotTable calculated fields (`pivot.calculatedField`), evaluated on sums like Excel, with XLSX round-trip (#304) |
| 2026-10-11 | PivotCharts (`insert.pivotChart`): charts bound to a PivotTable's report, following refreshes and layout changes (#311) |
| 2026-10-11 | FORECAST.ETS, FORECAST.ETS.CONFINT, FORECAST.ETS.SEASONALITY, FORECAST.ETS.STAT: AAA exponential smoothing forecasts (#314) |
| 2026-10-11 | File tab Backstage view (Home, New, Open, Info, Save As, Print preview, Export, Options) and `file.options` (#174) |
| 2026-10-10 | Ribbon translated into Japanese, Chinese, Korean, Brazilian Portuguese and Russian with system-language default (#31, #104, #82); CJK/Thai/Hebrew font fallback (#38); clear messages for encrypted and `.xls` files (#17); smooth line charts (#62). Progress docs restructured; full re-measure (this page). Initial ribbon key tips (#43), in-place text box editing (#84), copy as HTML table (#36). ODS and XLSB data import (#100, #101); recalc linear in the number of range formulas (#66); RISC-V Linux build; Flatpak repository on Pages; web cell-commit trap fixed |
| 2026-10-09 | Community fixes: spill range operator `A1#`, sheet-scoped names, protection refuses locked-cell edits, Insert/Delete Cells adjust references, `DATE(1900,2,29)`, SUMIF sizing, `ROUND` at 15 digits, `_xlpm.` LAMBDA parameters in XLSX, vertical scrollbar, system appearance, border previews; v0.4.0 |
| 2026-10-08 | v0.2.0 and v0.3.0 releases; Flatpak, AppImage zsync, branded DMG; desktop log file; DirectX 12 default on Windows |
| 2026-10-07 | About window with contributor and model credits; macOS release runner |
| 2026-10-06 | M0–M13 first pass: engine, 478 functions, XLSX/CSV, egui UI, charts, PivotTables with XLSX round-trip, PDF and printing, what-if, spelling, Draw, task panes, MCP, CLI, web build, release packaging |
| 2026-10-05 | Repository created |

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-12-31 | minor | Progress log: file area Locate button at the right edge (name → Close → star → New window → Locate; favourite rows path → Unfavourite → New window → Locate) with `ui.fileList.locate` |
| 2026-12-31 | minor | Progress log: MD5-checked rollback of earlier operation records (memory.yaml step `md5`/`initial_md5`, snapshots under `history-snapshots/`, clickable archived rows, `ui.history.restore` and engine `history.restore`) |
| 2026-12-30 | minor | Progress log: configurable per-tab button heights and centred rotated tab labels; Save with no changes shows Same/相同 at Ready and does not write |
| 2026-12-30 | minor | Progress log: file area row button order (Close/Remove left of the path, favourite, New window right; favourite rows path/Unfavourite/New window) |
| 2026-12-30 | minor | Progress log: tabbed sidebar (file area tab1 / operation history tab2) with equal-height right-rail tab buttons, per-tab auto-hide hiding all content, per-tab margins and updated display.space layout |
| 2026-12-29 | minor | Progress log: compact file-bar fold keeping Open files and operation history, `display.space` per-list margins, `local.memory` recording of operation history to `memory.yaml` with view-only archived rows and missing-file cleanup, history search box in the panel header row, Ctrl+F caret-at-end on an already-open Find and Replace |
| 2026-12-29 | minor | Progress log: history search box under the panel header, `{CellText}` slice previews, combined copy/cut-paste entries, clear/delete previews and padded source/destination refs |
| 2026-12-29 | minor | Progress log: configurable operation-history templates (`display.history`: two-line value edits, itemised formatting, colour squares), top-level `display:` settings, and history jumps that scroll to the changed cells |
| 2026-12-29 | minor | Progress log: operation history panel (clickable undo/redo steps with per-cell and per-range descriptions), automatic reload of clean workbooks saved externally with a blinking green status hint, `filespace.margin`, `favourite.list` colours/globs/paths, `reload-hint`, and live `setting.yaml` reload |
| 2026-12-28 | minor | Progress log: saving to a mapped network drive (Z:) works — the Windows atomic save falls back to renaming the absolute target path when the handle-relative rename cannot be built |
| 2026-12-26 | minor | Progress log: Ctrl+F refocuses "Find what" (also with the dialog already open), shows the current cell and starts with its text; pasted search text is trimmed; the shown file list does far less work per frame |
| 2026-12-26 | minor | Progress log: `setting.yaml` / `memory.yaml` edits reload automatically while the app runs (templates, flags, dock/hidetime, history, favourites, width) |
| 2026-12-25 | minor | Progress log: favourites are starred into `memory.yaml` (with unstar buttons and `ui.fileList.favourite`/`unfavourite`), history is capped at five files, the file list width is remembered, and a later launch hands its workbook to the running window |
| 2026-12-25 | minor | Progress log: `local.display.filespace` docks the file list left/right and auto-hides it (`hidetime`), reopening as the pointer enters the file area |
| 2026-12-24 | minor | Progress log: one native window switching between open workbooks with state restored, status bar across the window with the file name and directory using the free room |
| 2026-12-24 | minor | Progress log: `setting.yaml` name/dir row templates, `local.display.warning-mdi` to skip the open warning message box |
| 2026-12-23 | minor | Progress log: two-line file-list items grouped by directory, new-window and close icons, open in current window, status-bar name/directory, width limit removed |
| 2026-12-22 | minor | Progress log: left open-file/history list; `memory.yaml`/`setting.yaml` beside the executable |
| 2026-12-10 | minor | Progress log: defined names as static precedents, names parsed when written |
| 2026-11-16 | minor | Progress log: chart data outline in three colours, dragged from its corners (#4389, #4390) |
| 2026-11-03 | minor | IRR's Newton solver checks its scaled polynomial residual before accepting a small step; the roadmap qualifies XIRR's known `#NUM!` differences |
| 2026-11-06 | trivial | Progress log: scroll positions follow their sheet through sheet inserts, deletes and moves (#3485) |
| 2026-11-05 | minor | Reconcile upstream form-control progress with the CJK baseline update |
| 2026-11-03 | trivial | Align regional input/formula support with current main; retain upstream sheet identities and regional rollback regressions |
| 2026-11-02 | minor | Form controls; catalog 277 / 292 → 281 / 296 (Developer › Controls); progress log row |
| 2026-11-02 | minor | Polish formula language (`FormulaLocale::Pl`: 434 function names, PRAWDA/FAŁSZ, error values, table specifiers, `;` arguments, decimal comma) |
| 2026-11-02 | minor | Progress log: RefEdit reference boxes in dialogs |
| 2026-11-02 | minor | Progress log: Python mode in the formula bar |
| 2026-11-02 | minor | Progress log: Python cells as data |
| 2026-11-02 | minor | Progress log: equations (Insert › Equation, the editor, gridcraft-math) |
| 2026-11-02 | minor | What-if and analysis: Solver Sensitivity report for Simplex LP and GRG Nonlinear (no score change) |
| 2026-11-02 | minor | Progress log: one selection and eight resize handles for every floating object |
| 2026-11-01 | minor | Chart data tables are available from Chart Design › Add Chart Element and Format Chart Area. Tables follow live source values and number formats, keep blank cells blank, offer legend keys and border settings, and survive XLSX save/reopen; the shared renderer includes them in print and PDF. Readiness estimates unchanged. |
| 2026-11-01 | trivial | Workbook views: selected window settings stay together, tab ratios are bounded, and regressions cover isolated settings and sheet edits; readiness estimates unchanged (#3057) |
| 2026-10-31 | minor | File-page text fields keep the view open when Esc cancels an edit (#3035) |
| 2026-10-31 | minor | Progress log: Recently Used and Insert Function categories |
| 2026-10-31 | minor | Progress log: Function Library |
| 2026-10-31 | minor | Progress log: shared CJK/Latin baselines in cells, editors and window titles |
| 2026-10-26 | minor | Progress log: Excel open check |
| 2026-10-26 | minor | Progress log: PDF reading direction and RTL sheets |
| 2026-10-26 | minor | Progress log: Arabic PDF text |
| 2026-10-26 | minor | Progress log: Arabic bidi display and editing |
| 2026-10-26 | minor | Progress log: Arabic font fallback |
| 2026-10-26 | minor | Progress log: `cargo xtask bench` |
| 2026-10-25 | minor | Progress log: AutoSum over a selected row, and a selection's empty last row and column |
| 2026-10-24 | minor | Macro interface on the Automate tab; progress log row |
| 2026-10-24 | minor | Macro engine and `macro.*` commands; catalog 275 / 291 → 276 / 292 (View › Macros › Record Macro); progress log row |
| 2026-10-24 | trivial | Progress log: unedited embedded charts keep their XML on save (#1668) |
| 2026-10-24 | minor | Progress log: password to modify (#921) |
| 2026-10-23 | minor | Progress log: accounting negatives in number text |
| 2026-10-23 | minor | Progress log: INDEX with one index on a 2-D reference is #REF! |
| 2026-10-22 | trivial | Progress log: formula hardening (#2163, #2162) |
| 2026-10-22 | minor | Progress log: Arrange All; two windows on one workbook without copying it |
| 2026-10-22 | minor | Progress log: a native window per workbook window |
| 2026-10-22 | minor | Progress log: New Window shares the workbook; window ids for scripts and MCP |
| 2026-10-22 | minor | Progress log: drafts stay in their workbook, Switch Windows, macOS Quit asks to save |
| 2026-10-21 | minor | Progress log: searchable data validation lists |
| 2026-10-21 | minor | Page Setup paper sizes: JIS B4/B5/B6 (ISO by name), Japanese postcards and envelopes, A6; PDF page size follows, XLSX round-trips |
| 2026-10-20 | minor | Dutch (nl) listed under other shipped languages; progress log row |
| 2026-10-19 | minor | Progress log: long flat operator chains (#916) |
| 2026-10-19 | trivial | Progress log: desktop theme portal read timeout |
| 2026-10-18 | minor | Regional date-text formulas use Region from #1524 / region-typed-input, with pre-open configuration and runtime invalidation; generated January pivot regression |
| 2026-10-17 | minor | Conditional formatting: 2-/3-colour scale editor with per-stop type/value/colour, and in-place rule editing (part of #1165) |
| 2026-10-16 | minor | Progress log: undo steps share picture and macro bytes |
| 2026-10-16 | minor | Progress log: floating pictures' textures bounded and kept per workbook |
| 2026-10-16 | trivial | Progress log: web preferences kept between visits (#1562) |
| 2026-10-16 | minor | Progress log: interface fonts held once instead of twice |
| 2026-10-15 | trivial | Progress log: XIRR and IRR follow Excel's solvers |
| 2026-10-15 | trivial | Progress log: XLSX PivotTables on a data connection or the Data Model kept on save |
| 2026-10-15 | minor | Progress log: F8 and Shift+F8 selection modes |
| 2026-10-14 | minor | Progress log: sorts order numbers exactly |
| 2026-10-14 | minor | Progress log: Set precision as displayed applied in calculation (#1343) |
| 2026-10-14 | minor | Progress log: `.xls` import reads cell formatting |
| 2026-10-14 | trivial | Progress log: XLSX PivotTables on another workbook kept on save |
| 2026-10-14 | minor | Progress log: lookups compare numbers exactly |
| 2026-10-14 | minor | Progress log: Analysis ToolPak value arguments reject multi-cell references |
| 2026-10-14 | trivial | Progress log: XLSX self-contained extLst entries kept on save |
| 2026-10-14 | minor | XLSX dynamic-array `cm` metadata kept on save; progress log row |
| 2026-10-14 | minor | Progress log: spill anchor reading its old spill area |
| 2026-10-14 | minor | Progress log: formulas reading an array that loses a spill conflict |
| 2026-10-14 | trivial | Progress log: RATE follows Excel's iteration |
| 2026-10-13 | trivial | Progress log: More Colors… and Recent Colors in the colour menus (#928) |
| 2026-10-13 | minor | Multi-level category axes (read, drawn, written); progress log row |
| 2026-10-13 | trivial | Progress log: shared pictures written once on XLSX export (#985) |
| 2026-10-13 | minor | Progress log: conditional-format lookups no longer scan the range for rules without statistics (#1098) |
| 2026-10-12 | minor | Progress log: hidden-sheet navigation at workbook boundaries |
| 2026-10-12 | minor | Worksheet functions 514 / 523 (GETPIVOTDATA); progress log row |
| 2026-10-13 | trivial | Progress log: charts cached between frames (#1139) |
| 2026-10-12 | minor | Progress log: PDF writer cleanup (#816) |
| 2026-10-12 | minor | Catalog 276 → 277 / 292: Insert › WordArt (#784) |
| 2026-10-12 | minor | Numfmt cleanup: one built-in format table (gridcraft-xlsx), fewer allocations rendering numbers, dates and General, equality test against the previous output (#817); progress log row |
| 2026-10-12 | minor | The control server requires an auth token and closes bad connections (#777); progress log row |
| 2026-10-12 | minor | Rows auto-fit oversized fonts on open and whole-row/column formatting (#833); progress log row |
| 2026-10-12 | minor | Progress log: multi-area row/column delete (#758) |
| 2026-10-12 | trivial | Progress log: XLSX chart sheets kept on save (#727) |
| 2026-10-12 | trivial | Progress log: CSV export size cap (#528) |
| 2026-10-12 | minor | Progress log: margins dragged on the Page Layout rulers (#792) |
| 2026-10-12 | minor | Ink preservation across XLSX save/reopen (ink portion of #551) |
| 2026-10-12 | minor | Desktop File > Print now discovers printers and submits PDF jobs through pinned craft-print with printer choice, copies, duplex and grayscale; browser printing and PDF export remain available. Remaining print parity includes page ranges and driver-specific tray/options UI; physical printer fidelity needs hardware validation. |
| 2026-10-11 | minor | UI building blocks; progress log row |
| 2026-10-11 | minor | Password-encrypted workbooks open (#11); progress log row |
| 2026-10-11 | minor | Forecast Sheet (#322); progress log row |
| 2026-10-11 | minor | Worksheet functions 505 / 523 (ODD* bond functions); progress log row |
| 2026-10-11 | minor | Worksheet functions 503 / 523 (PERCENTOF, EUROCONVERT); progress log row |
| 2026-10-11 | minor | Worksheet functions 502 / 523 (BAHTTEXT); progress log row |
| 2026-10-11 | minor | Worksheet functions 502 / 523 (TRIMRANGE); progress log row |
| 2026-10-11 | minor | Selected objects can be deleted from the keyboard (#213) |
| 2026-10-11 | minor | Catalog 258 → 260 / 290: View › Formula Bar and Zoom 100% (#289) |
| 2026-10-11 | minor | Progress log: XLSX threaded comments round trip (#300) |
| 2026-10-11 | minor | Catalog 258 → 259 / 290: Allow Edit Ranges (#307) |
| 2026-10-11 | minor | Worksheet functions 505 / 523 (FORECAST.ETS family); progress log row |
| 2026-10-11 | minor | Czech (cs) listed under other shipped languages: ribbon only, ~12% |
| 2026-10-10 | minor | Readiness-by-audience table with hours to ~95% per audience; full number unchanged (additive weighted sum) |
| 2026-10-10 | minor | Added Mainstream practitioner (~50%) and Essentials user (~63%); languages updated for the 10-10 merges (ribbon in ja, zh, ko, pt-BR, ru); localization 5%→10%; full number re-checked (51.6, unchanged) |
| 2026-10-10 | minor | Checked against the alpha gate (six core workflows pass): stays alpha |
| 2026-10-10 | major | Re-measured against Excel for Mac 16.113.4: stage alpha, breadth ~75%, ready ~50%, ~160–240 h to beta, ~700–1,100 h to full parity; progress docs restructured; detail moved to `docs/` |
| 2026-10-07 | major | First estimates: catalog 89%, functions ~93%, depth ~65%, ~35 h to alpha, ~215 h to full parity |

- 2026-11-02 — PR #1886 retains Region-aware DATEVALUE/TIMEVALUE, per-launch overrides and grouped rollback while incorporating the #3048 regional data updates.


## Contribution #2739 — scoped notes

> **Last updated:** 2026-11-15 · These notes describe this contribution. The mainline assessment and progress tables above are retained verbatim from `1d0b311b4a94`. The contribution does not revise the mainline readiness estimates.

The behavior described in these scoped notes applies to this branch and supersedes corresponding older baseline statements above. Dated rows below record the contribution history, rather than adding a new claim of general parity.

### Contribution progress

| Date | What changed |
|---|---|
| 2026-11-05 | Native file-I/O confinement: a new save requests mode 0644 and the process umask applies, rather than forcing owner-only access; over an existing file whose group can't be kept, the replacement keeps its owner-only temporary mode; the directory-handle confinement policy is unchanged. |
| 2026-10-27 | MCP can confine file I/O to operator-selected read/write folders; initial `--in`, generic commands and atomic-save paths are covered (#445, #2172) |

### Contribution revision history

| Date | Change | Summary |
|---|---|---|
| 2026-11-05 | trivial | new native saves request mode 0644 before the umask; when an existing file's group can't be kept, the replacement keeps its owner-only temporary mode instead of restoring the old owner and other bits; synthetic regression, no readiness change |
