# GridCraft control protocol

Start the desktop app with a control port:

```sh
gridcraft --control 7979            # or GRIDCRAFT_CONTROL_PORT=7979
```

## One server for scripts and agents

GridCraft serves its control channel with the framework's control server
(`craft_automation::server`), the same one every Craft app uses. It runs in two ways:

- `--control PORT` (or `GRIDCRAFT_CONTROL_PORT`) starts it for the whole run, on `127.0.0.1:PORT`.
- While the ArtCraft Launcher's AI agents switch names GridCraft, the window starts and stops it
  by itself and publishes the port in `agent-connection.json` in the settings folder
  ([`mcp.md`](mcp.md#agents-in-the-open-window)). `--control` takes precedence for the run.

Both take the same requests and methods (below), and both confine file commands: to the agent
folders (File › Options › Agents, or `Documents/ArtCraft/Agents/GridCraft`), or for `--control` to
`--automation-read-root DIR` / `--automation-write-root DIR` when the launch names them. A
screenshot's `path` must lie in the write folder, and requests can't change the agent settings
(`options.agents`). A request line is at most 1 MiB and a reply at most 8 MiB.

## Authentication

The port is reachable by every program on the machine, so every connection must prove it knows
the app's token. **There is no way to turn this off.**

- The token (64 hex characters) is in `agent-control.token` in the settings folder (`%APPDATA%\GridCraft`,
  `~/Library/Application Support/GridCraft`, `~/.config/gridcraft`), created on first use and readable
  by its owner only. Or choose it: `GRIDCRAFT_CONTROL_TOKEN=…` (preferred) or `--control-token …`
  (visible in the process list), 64 hex characters.
- The challenge handshake: `{"id":1,"method":"auth.challenge","params":{"clientNonce":"<64 hex>"}}`
  is answered with `{"serverNonce","serverProof"}`. The client checks the proof (HMAC-SHA256 keyed
  by the token), then sends `{"id":2,"method":"auth","params":{"proof":"…"}}`. The token never
  crosses the wire, and a client learns that the server holds it before revealing anything derived
  from it. The one-line `{"method":"auth","params":{"token":"…"}}` is accepted too.
- No method is answered before authentication; a refused connection gets
  `{"ok":false,"error":"authentication required"}` and is closed.
- `gridcraft-cli send` and `gridcraft-cli mcp` always use the challenge, with
  `GRIDCRAFT_CONTROL_TOKEN` if set, else the token file. A connection lost during a request is never
  sent again: the request may already have run.

## Requests

Then send newline-delimited JSON (after authenticating). Every request line gets one reply line:

```json
{"id": 1, "method": "engine.execute", "params": {"command": "cell.set", "params": {"cell": "B2", "input": "=SUM(A1:A9)"}}}
{"id": 1, "ok": true, "result": {"cell": "B2", "value": "45"}}
```

Errors come back as `{"id": …, "ok": false, "error": "…"}`. Asynchronous work that
finishes later than the reply (a `ui.screenshot` capture) adds its own `request` token to
the reply so the client can match it; a capture that completes after its 8 s deadline returns
the timeout error and writes no file.

A line that is not a JSON object with a string `method` (an HTTP request, text that isn't JSON,
bytes that aren't UTF-8, a line over 64 MiB) gets one error reply and the server closes the
connection; nothing sent after it runs. Blank lines are skipped.

## Methods

| Method | Params | What it does |
|---|---|---|
| `engine.execute` | `{command, params, window?, doc?}` | Runs any engine command (see `engine.commands` or `gridcraft-cli commands`) in the active window, or in the window named by `window` (a window id) or `doc` (a workbook id: its most recent window). The active window stays in front afterwards unless the command itself switches windows. `edit.goTo`, `edit.goToSpecial`, `selection.set` and `selection.move` scroll the active cell into view, as Go To does in the window |
| `window.list` | | The open windows: `[{window, doc, index, title, dirty, active, hidden}]`. `title` is the workbook name, or "Book1:1", "Book1:2"… when a workbook has several windows; `index` is the workbook's position among the open workbooks. On the desktop every open workbook keeps a window here, but one native window shows the active one; the others stay open behind it (see Windows below) |
| `engine.commands` | `{search?}` | Every command: id, label, ribbon path, shortcut, params doc, enabled; `search` keeps those whose id, label or ribbon path contains it (case-insensitive) |
| `engine.journal` | | Commands run so far (replayable; a command that runs other commands, like Subtotal, is one entry; a Run Script entry carries its steps inline as `commands`). Passwords (`password`, `…Password` params) are left out, so a replayed Protect Sheet has no password. Capped at 10,000 entries and 64 MB (serialized); past either cap the oldest entries go |
| `document.inspect` | | Workbook summary: sheets, used ranges, tables, charts, names, selection, undo labels |
| `sheet.read` | `{range?, sheet?, formulas?, formatted?}` | Values (or formulas / displayed text) of a range |
| `cell.get` | `{cell?}` | One cell: value, formula, displayed text, style, merge, comment, link |
| `ui.inspect` | | UI state: ribbon tab, editor (`python` is true in Python mode; a draft in Python mode or of a Python cell's code has `text` null (a draft typed over a Python cell holds only what was typed and is shown) and `hidden` true while that cell's code is hidden on a protected sheet, or once the draft's sheet is gone; the sheet is found by its identity, whatever was inserted, deleted or moved before it), open dialog, Backstage page, message, `fileList` (as `ui.fileList`), selected object, grid rect, scroll, perf, `windows` (as `window.list`) and `activeWindow` |
| `view.scrollTo` | `{x?, y?}` | Set one or both finite absolute scroll offsets in the active sheet of the active window without changing its selection or draft. Omitted axes keep their offsets. Uses the unzoomed coordinates reported by `ui.inspect.scroll`. The origin is the start of the scrollable grid in sheet views and the start of the page desk in Page Layout, where offsets include margins and gaps. Negative offsets clamp to zero, and the grid clamps the upper extent when it renders. Returns `null`. Read `ui.inspect` after a rendered frame for the effective offsets. |
| `ui.object.select` | `{id?, kind?}` | Selects a floating object on the active sheet and replies `{selected, rect}`, the rect in window points; with no `id` it clears the selection and replies `null` |
| `ui.click` / `ui.drag` / `ui.move` | `{x, y, toX?, toY?, button?, count?, shift?, cmd?, alt?}` | Real pointer input in window points; refused with an error if it would leave more than 10,000 synthetic events or 8 MiB of synthetic input queued (pointer, key, text and move events share this budget) |
| `ui.cell.click` / `ui.cell.drag` | `{cell}` / `{from, to}` | Pointer input at a cell's centre (works in point mode while editing); same shared queue limits |
| `ui.key` / `ui.text` | `{key, shift?, cmd?, alt?, ctrl?}` / `{text}` | Keyboard input (typing in the grid starts editing); same shared queue limits, and one `ui.text` string may be at most 1 MiB |
| `ui.edit.begin` / `ui.edit.text` / `ui.edit.commit` / `ui.edit.cancel` | `{text?}` / `{move?: down\|right\|up\|left\|none}` | Drive the cell editor |
| `ui.ribbon` | `{tab}` | Switch ribbon tab |
| `ui.dialog` / `ui.dialog.set` / `ui.dialog.confirm` / `ui.dialog.cancel` | `{name}` / `{field, value}` | Open, fill in and confirm dialogs; `confirm` runs the dialog's command with the same parameters as its OK button. `confirm` applies to a dialog whose OK runs a command (Solver, Data Analysis, the form dialogs); a dialog that presses its own OK, such as Goal Seek, answers `this dialog has no OK command; drive it with its own commands` and is driven with that command (`data.goalSeek`). That command does not go back to the dialog's sheet: after another sheet was shown, read the fields (`ui.inspect` reports the dialog's `values`), `cancel` the dialog (which shows its sheet again), then run `data.goalSeek` with those values, so references without a sheet name mean the dialog's sheet. Once the dialog's own sheet is deleted, `cancel` leaves the sheet shown as it is and replies `{"sheetDeleted": true}` (the sheet is found by identity, so a new sheet given its name does not count); the script then stops instead of running `data.goalSeek`, whose references without a sheet name would mean the sheet shown. A dialog with reference boxes (RefEdit) goes back to its own sheet, the one shown when it was opened (a sheet shown later, before any pick, does not take its place): `cancel` puts the selection from before picking back; `confirm` puts it back before the command runs (so references without a sheet name mean the dialog's sheet). Both fail, with the dialog left open, when a text-box draft on the picked sheet cannot be saved (its worksheet is no longer the active one), and `confirm` also once the dialog's sheet was deleted; the window's own Cancel closes the dialog in that case and shows the reason. |
| `ui.pythonMode` (via `engine.execute`) | `{on?}` | Python mode on the active cell, in the formula bar (an edit in progress keeps its text); `on: false` turns it off; without `on` it switches. A start that is refused (a locked cell on a protected sheet, a cell or draft inside another cell's spill, code hidden on a protected sheet) is an error with the reason. Opens no dialog |
| `ui.backstage` (via `engine.execute`) | `{page?: home\|new\|open\|info\|saveAs\|print\|export\|options\|account\|close}` | Open the File tab's Backstage view on a page, or close it (`ui.inspect` reports the open page as `backstage`) |
| `ui.fileList` (via `engine.execute`) | `{}` | The file list: `{attached, opened: [{doc, path, label, name, dir, active, dirty}], history: [{path, label, name, dir}], favourite: [{path, label, name, dir}], settings: {opened, history, warningMdi, favourite, historyFormats, reloadHint, paths, filespace: {dock, hidetime, openedfileHidetime, historyHidetime, openedfileHeight, historyHeight, width, margin, openedfile, history, favourite}, memory: {valid, maxfile}}, operationRecords: [{path, steps}], activeTab: files\|history, error, collapsed, hint: {name, dir}\|null, hintPath}`. `opened` lists every open workbook: a file-backed one has its `path`; a workbook that has no file yet is listed by its title (`name`/`label`), with `path: null` and `dir: null`. Each item is shown as two lines: `name` (the file name first, from the row's name template) above `dir` (the directory, in gray; `null` when the format has no directory line). Rows are grouped by directory so files of one folder are adjacent, and `label` is the whole row formatted by `setting.yaml`'s `local.opened` / `local.history` (its accessible name). `settings.opened` / `settings.history` / `settings.favourite` are what those templates are now: `{name: "...", dir: "..."}` for the two-line form, or `{format: "..."}` for the earlier one-line form (split at `{dir}` as before). `settings.warningMdi` is `local.display.warning-mdi`: when `false`, opening a file does not show the warning message box (the non-blocking notice bar still carries the warnings); the default is `true`. `settings.filespace` is the effective `display.space` (the earlier `display.filespace` spelling is still read as a lower-precedence fallback): `dock` is `left` (the default) or `right` for the side of the sheet the sidebar sits on. The sidebar is tabbed: the two equal-height vertical tab buttons in a rail at its far right are tab1 `files` (the file area: Open files, file History and Favourite together) above tab2 `history` (the operation history area); `activeTab` is the selected one and only its content is shown. `openedfile` is tab1's row margin as `[top, right, bottom, left]` and `openedfileHidetime` its auto-hide delay in seconds; `history` is tab2's row margin and `historyHidetime` its auto-hide delay (0, the default, never hides). `openedfileHeight` / `historyHeight` are the two tab buttons' heights in logical pixels (`space.openedfile.height` / `space.history.height`; default 120, clamped 64..=800); each button centers its icon and rotated label, so the label stays inside the button and fully visible. When a tab's delay expires without the pointer in the pane, ALL of that tab's content hides and only the two tab buttons remain at the far right; moving the pointer into the rail or clicking a tab shows it again. Clicking the active tab button, the file area's Collapse control or `ui.fileList.toggle {collapsed: true}` hides all content to the rail; the remembered width is not changed while hidden and comes back when the tab is shown again. `width` is the pane's current width in points, remembered in `memory.yaml`'s `filespace.width` when the pane edge is dragged; `margin` is the legacy base row margin and `hidetime` the legacy base delay used when a tab does not name its own. `favourite` follows `openedfile` unless `space.favourite.margin` is written. `settings.memory` is `local.memory`: `valid` (default `false`) turns recording of operation history into `memory.yaml` on, and `maxfile` (default `5`, clamped 1..=100) is how many files' records are kept. `operationRecords` lists the recorded files in `memory.yaml`'s `operations`, most recently used first, with their step counts. `setting.yaml` and `memory.yaml` are looked at about twice a second (and `setting.yaml` again before every file open): an edited template, display flag, `dock`/`hidetime`, history, favourite list or remembered width is applied within a moment without a restart. A read during an editor's half-written save is ignored and retried; the app's own memory writes change nothing. Open paths are kept out of the history rows, and `history` holds at most five files, newest first (an older `memory.yaml` with more is cut to five at startup). `hint` is the active workbook's status-bar preview, formatted with the same templates and trimmed: its file name is shown left of Ready and its directory right of it (`hintPath` is the full path, `null` for an untitled workbook). `attached` is false when no executable-folder memory is in use (web, embedded hosts, tests). Everything the app remembers is in `memory.yaml` beside the executable: `history` (at most five, newest first), `favourite` (file paths in the order they were starred; a new star goes at the end), `filespace.width` and — when `local.memory.valid` is true — the per-file `operations` records (see below); the user's templates and display flags stay in `setting.yaml`. `favourite` lists the files starred from an Open files or History row (or through `ui.fileList.favourite`), formatted by `local.favourite.name`/`dir`. A favourite is an extra pin: the file stays in its Open files / History row too. Favourite rows are drawn in a separate Favourite section after the whole History section (at the bottom of the pane, not mixed into the history rows); they open files like history rows and have a new-window button and an unstar button (`ui.fileList.unfavourite`). Each file row reads left to right: the file name/path area (clicking it opens the file; its tooltip is the full path), the Close/Remove button (open and history rows), the favourite star when available, the New window button, and the Locate button at the right edge. Favourite rows have no Close button: the path opens the file, followed by Unfavourite, New window and Locate; an untitled workbook has no star or Locate. Locate shows the file's folder in the system file manager with the file selected (File Explorer `/select,` on Windows, Finder `open -R` on macOS, the parent folder with `xdg-open` elsewhere) |
| `ui.fileList.open` (via `engine.execute`) | `{doc}` or `{path, in?: current\|new}` | Open a listed file. `doc` activates an open workbook. `path`: `"in": "current"` (the default, like clicking the item) brings the workbook forward if it is already open, else opens the file in the window in use; the workbook that window showed stays open — listed under Open files with its edits, sheet, selection and scroll position — and is not moved to History. `"in": "new"` (the window-with-plus button) opens the file in a window of its own, or another window on the same workbook when it is already open; the window in use keeps its workbook → `ui.fileList` |
| `ui.fileList.close` (via `engine.execute`) | `{doc}` or `{path}` | Close a file listed as open through File › Close: closes all its windows, and asks Save Changes when it is dirty → `ui.fileList` plus `{closed, dirty}` |
| `ui.fileList.forget` (via `engine.execute`) | `{path}` | Remove every history row for that path and save `memory.yaml` → `ui.fileList` |
| `ui.fileList.clearHistory` (via `engine.execute`) | `{}` | Empty `memory.yaml`'s history and save it → `ui.fileList` |
| `ui.fileList.favourite` (via `engine.execute`) | `{path}` | Star a file: append it to the end of `memory.yaml`'s `favourite` list (nothing is added when the path is already there under any spelling) and save → `ui.fileList` |
| `ui.fileList.unfavourite` (via `engine.execute`) | `{path}` | Unstar a file: remove every favourite entry for that path and save `memory.yaml` → `ui.fileList` |
| `ui.fileList.locate` (via `engine.execute`) | `{path?}` | Show the file's folder in the system file manager and select the file where supported (File Explorer `/select,` on Windows, Finder `open -R` on macOS, the parent folder via `xdg-open` elsewhere). Without `path` (or an empty one), uses the active workbook's file → `{path, dir}`; errors when there is no path or the file does not exist. The workbook, selection and saved state are untouched. The Locate button on open, history and favourite rows runs this for that row's path |
| `ui.fileList.toggle` (via `engine.execute`) | `{collapsed?: bool}` | Hide ALL sidebar content to its vertical tab rail (only the two vertical tab buttons — file area tab1 above operation history tab2 — remain at the far right (their heights come from `space.openedfile.height` / `space.history.height`, equal by default)), or show the active tab again (toggles without `collapsed`) → `ui.fileList`. Switching tabs with the buttons keeps the sidebar's width; clicking the active tab or the file area's Collapse control hides to the rail; moving the pointer into the rail or clicking a tab shows it again |
| `ui.fileList.reloadConfig` (via `engine.execute`) | `{}` | Read `setting.yaml` again now (templates, `display.space` dock and the `openedfile`/`history` tab hidetime+height+margin, `local.memory` valid/maxfile, `favourite.list`/`fontcolor`/`backcolor`, `local.path`, `reload-hint`, `display.history` templates) and make the next frame read `memory.yaml` too (history, favourite, width, `operations`) → `ui.fileList`. Without it the same poll runs every 400 ms while the file list is attached, folded or not. |
| `ui.history` (via `engine.execute`) | `{}` | The active workbook's operation history: `{open, search, doc, title, position, total, activeSheet, grouping, archived, steps: [{index, label, state: done\|current\|redo, ops: [...]}]}`. `open` is whether the operation history tab (tab2) is selected (false means the file area tab1). `archived` is how many earlier-session records of the active file are shown below the live steps (0 unless `local.memory.valid` is true and the active file has records in `memory.yaml`); records carrying a document `md5` and snapshot are clickable rollback rows (`ui.history.restore`), while records from older versions without an `md5` stay view-only. `steps` is chronological, newest last; `index: 0` is the initial state and `index: i` is the state after step `i`; `state` is `current` for the step at `position`, `done` before it and `redo` after it. `ops` describes what the step changed, in the shape the `display.history` templates read: `item` names the template (`modify`, `format`, `forecolor`, `backcolor`, `copy`, `cut`, `paste`, `delete`, `insert`, `add`, `rename`; older `clear` results may still be seen); `op` is the detail kind (`cell`, `format`, `forecolor`, `backcolor`, `copy`, `cut`, `paste`, `clear` for clearing, `deleteRows`/`deleteColumns`, `insertRows`/`insertColumns`, `addSheet`/`deleteSheet`, `renameSheet`); `src`/`dst` are cell or range references (sheet-qualified when not the active sheet: `Sheet2!A1`, `'My Sheet'!A1:B2`; whole rows `1:1`, whole columns `A:B`); `A`/`B` are the old/new display (values for `modify`, style values for `format`, `#RRGGBB` or `null` for `forecolor`/`backcolor`); `cellText` is the cell-text preview (the source text for a copy/cut/clear/delete, the destination text for a text paste, the new text for modify/format/colour ops; non-empty cells joined with spaces, capped); `format` ops add `style` (`Font Size`, `Font`, `Bold`, `Italic`, `Underline`, `Strikethrough`, `Font Position`, `Number Format`, `Horizontal Alignment`, `Vertical Alignment`, `Wrap Text`, `Shrink to Fit`, `Indent`, `Text Rotation`, `Fill Pattern`, `Border Left`…`Diagonal Up`, `Border … Color`); `modify` keeps `cell`, `before`/`after` (`{kind, text[, result]}`); a paste from the clipboard is ONE `copy` or `cut` op carrying the source (`src`, `fromSheet`, `fromRange`, `count`, `cut`) and the destination (`dst`, `range`, `sheet`); a text paste is a `paste` op with `src: ""`; clearing cells is a `delete` op with `op: "clear"`; `delete`/`insert` keep `range`, `count`; `rename` keeps `from`/`to`. `forecolor`/`backcolor`/`format` group the changed cells with the same old/new into their bounding range with `count`. The engine query of the same data is `history.steps` (`{}` → `{position, total, grouping, activeSheet, steps}`). |
| `ui.history.toggle` (via `engine.execute`) | `{open?: bool}` | Select the operation history tab (tab2, `open: true`) or the file area tab (tab1, `open: false`; switching away clears the history search) and expand the sidebar if it was hidden to its tab rail; without `open` it switches tabs → `ui.history`. The two tab buttons are the equal-height vertical buttons in the rail at the sidebar's far right, file area above operation history |
| `ui.history.go` (via `engine.execute`) | `{step: 0..total}` | Restore the active workbook to the state after step `step` (`0` is the initial state), undoing or redoing as many steps as needed, like clicking that row in the panel; a dirty cell draft is committed first. The step's cells are then selected and scrolled into view — the paste destination, or the bounding range of the changed cells/ranges (a new or renamed sheet is activated); the initial state brings the restored selection into view — and the history panel scrolls to the current row → `ui.history` plus `focus: {sheet, range}\|null`. The engine-level commands `edit.undo`/`edit.redo` take `{steps}`. |
| `ui.history.restore` (via `engine.execute`) | `{md5}` | Roll the active workbook back to an earlier-session recorded state named by its document MD5, like clicking an archived row under `Earlier records`. The rollback is refused (→ error naming the current MD5, leaving the document untouched) unless the current document's MD5 equals a recorded state of the active file: any step's `md5` in its `memory.yaml` record or the record's `initial_md5` (a dirty cell draft is committed and its new step recorded first, so the state the person is looking at is the one checked). A file changed outside the recorded history therefore cannot be rolled back. The snapshot is read from `<memory folder>/history-snapshots/<md5>.json`, verified against `md5`, and applied through the engine's undoable `history.restore` as one new live step (`Restore Recorded State`), so Undo returns to the state before the rollback; the path, saved baseline, sheet identities, active sheet and selection stay → `ui.history` plus `restored` (the MD5) and `dirty`. |
| `ui.history.search` (via `engine.execute`) | `{query: string}` | Fill the operation history's search box (empty shows every step) → `ui.history` with `search`. Every whitespace-separated word must appear in a step's command label, its visible description or its operation data (so values hidden by a `{CellText[0:7]}` slice can still be searched); matching is case-insensitive. In tab2 the box sits in its header row, level with the file area's Collapse button on tab1, with a clear × and Escape to empty it; switching back to the file area clears the query. Matching includes the earlier-session (archived) rows shown below the live steps. |
| `view.setTabStripRatio` | `{ratio: number}` | Set the share of the active workbook's bottom bar reserved for worksheet tabs and New sheet. A finite ratio is clamped like the splitter drag. The setter requires a rendered splitter. It clamps once after layout of the same window and workbook, then repaints. The selection and editor stay in place. After repaint, read `ui.inspect.tabStripRatio` for the actual share, including the default layout, or `null` when there is no rendered splitter. |
| `ui.screenshot` | `{path?}` | PNG of the window (base64 when no path). Animations are settled first: the picture shows the final state. On the native app it works while hidden or occluded when the platform still reports the current content size (the request asks for a hidden paint); a minimized window has no capturable size, so its request stays queued until the window is restored and otherwise reports the 8 s timeout. In a **hidden browser tab** the web runner does not implement that paint request, so the capture waits until the tab is shown again or reports the 8 s timeout. Up to 4 outstanding requests; retained images are limited to 128 MiB each and 256 MiB in total (each request reserves the largest image the ±1-pixel rounding rule can retain), one capture's transient encoding working set to 256 MiB, a base64 reply to 64 MiB, and retained images plus one capture's encoding working set to 512 MiB; a request that would exceed a budget is refused without evicting earlier ones. See [Screenshot budgets](#screenshot-budgets). A resize/DPI/zoom/visibility/occlusion change during capture is retried within the bounded retry budget or reported instead of saving stale pixels; the identity intentionally includes zoom and occlusion even though the expected physical size may be unchanged, so a capture never crosses layout generations. Every reply — success, refusal or timeout — carries the request `token` as `request` |
| `ui.set` | `{dark?, formulaBar?, ribbonCollapsed?, animations?}` | UI preferences (`formulaBar` runs `view.formulaBar`) |
| `ui.resize` / `ui.focus` | `{width, height}` | Window control |
| `app.open` / `app.save` / `app.quit` | `{path, password?}` / `{path?}` | Files and lifetime. `password` opens a password-protected workbook; without it, such a workbook returns an error (never a dialog) |

### Screenshot budgets

`ui.screenshot` keeps up to four requests outstanding. Each admitted request reserves the largest
image the ±1-pixel rounding rule can retain: 128 MiB per image and 256 MiB in total across
requests, and a request that would exceed a budget is refused without evicting earlier ones.
Encoding is bounded separately: one capture's transient working set may be 256 MiB (the larger of
the retained image plus its RGBA copy, or, for a base64 reply, the image plus the PNG stream plus
the encoded text), the base64 reply itself may be 64 MiB, and retained images plus one capture's
encoding working set may be 512 MiB. Base64 text counts toward the encoding working set, so a
large pathless capture can be refused there or by its base64 length even when its retained image
fits. `path` writes the PNG to a file instead of returning base64 text and so avoids those two
base64 costs, but it does not bypass the per-image, aggregate, encoding-working-set or peak
limits.

Any other method name that is a command id (e.g. `home.bold`) runs that command. Its params may
include `window` or `doc` to run it in that window, as with `engine.execute`; the window commands
(`window.*`, `view.newWindow`, `view.hideWindow`, `view.unhideWindow`, `view.switchWindows`) read
them as their own parameters.

`ui.inspect` reports the selected floating object as `selectedObject: {kind, id}` (or `null`),
where `kind` is `chart`, `image`, `shape`, `equation`, `slicer` or `control` (a form button, slider or spin
button); the same names go in the `kind` parameter
of `object.delete`, `object.move`, `object.setAnchorMode` and the `arrange.*` commands. An
equation is a shape too, so its id works under `shape`; a plain shape's id given as `equation`,
a `kind` that is present but not one of these names (`null` included), or an id of no object of
the kind, is an error. `arrange.align` and `arrange.group` check every id in `ids` the same way;
with fewer than two ids they change nothing.
Form controls are worked with `control.setValue` and `control.press`, and listed by `control.list`.
`object.move` and `chart.set` cap `width` and `height` at 10,000 points, or at the object's
current size when a file made it larger: such an object keeps its size when it is moved and
shrinks by what a resize asks, but does not grow further.
`selectedChart` remains for existing clients: the id when the selection is a chart, otherwise
`null`. With an object selected, `ui.key {key: "Delete"}` (or Backspace) deletes the object
instead of clearing cells, and Escape clears the selection.

### Windows

Every open workbook has one or more windows; View › New Window (`view.newWindow`) adds another
on the same workbook, and saving from any of them saves that workbook. Each window has its own
selection, active sheet and scroll position; switching windows never marks the workbook as
changed. `window.activate {window}`, `view.switchWindows {window}` and `view.unhideWindow
{window}` bring a window forward; `window.close {window?, force?}` closes one (the workbook
closes with its last window, asking about unsaved changes unless `force`); `file.close` closes
the active window, or with `{document: true}` the workbook and all its windows.

On the desktop one native window shows the active workbook and the others stay open behind it:
opening a file from the file list, File › Open, a drop or the command line switches that window
to the new workbook (the one it showed is listed under Open files, with its edits, sheet,
selection and scroll position, and coming back to it from the list restores them in the same
window). Only View › New Window, the file list's new-window button, and File › New give a
workbook a native window of its own. `window.list` and `ui.inspect.windows` always list every
open workbook's window, active or not; `window.activate`/`window.close` act on them the same way.

Opening a workbook from outside the app (a double-click in Explorer, Open With) joins the
window already running instead of starting a second one: the first normal launch listens on
a loopback endpoint recorded in the settings folder, and a later launch hands it its files
(or, with no files, just asks it to come forward) and exits. The handed-over workbook opens
in the window in use exactly as File › Open does. A launch with `--control`, `--sample`, or
without preferences (agents' runs) is its own instance; `GRIDCRAFT_SINGLE_INSTANCE=1` / `0`
forces or disables the handoff. `memory.yaml` beside the executable holds the remembered
state (history of at most five files, the favourite files, the file list's width and, when
`local.memory.valid` is true, each file's recorded operation history) and `setting.yaml` holds
the user's templates and display settings.

Edits to `setting.yaml` or `memory.yaml` made while the app is open are picked up automatically: the file
list looks at both about twice a second. Changing the dock side moves the sidebar, a changed
`openedfile.hidetime` / `history.hidetime` starts or stops that tab's auto-hide, and a
`filespace.width` edited into `memory.yaml` resizes the pane.
Editing `operations` from outside replaces the background records and starts observation afresh;
the app's own writes leave them in place.

`setting.yaml`'s row templates keep the directory line's leading whitespace: `dir: "  [{dir}]"`
shows two spaces before the bracket in the row and in the status bar preview (the row also
indents it under the name); `dir: "[{dir}]"` shows none. Running config edits are applied also
while the sidebar is hidden to its tab rail or the File tab is showing (`ui.fileList.reloadConfig` applies them
immediately). Display settings live in a top-level `display:` block (the earlier
`local.display:` block is still read; both merge field by field, `local.display` winning).
The file-list keys:

- `display.space` places the tabbed sidebar and spaces its rows. `dock` is `left`/`right`.
  `openedfile` is the file area tab1 (all open files, favourites and file history rows):
  `hidetime` is its auto-hide delay in seconds, `height` its vertical tab button's height in
  logical pixels (default 120, clamped 64..=800; `tabheight` is accepted as an alias), and
  `margin: [top, right, bottom, left]` its row margin in points (one value applies to all four
  sides, two are `[vertical, horizontal]`; each 0..200, default all zero). `history` is the
  operation history tab2 with its own `hidetime`, `height` and `margin`. When a tab's `hidetime` expires without the pointer in the pane, all of that tab's
  content hides and only the two tab buttons remain at the far right; `0` keeps it open. Moving
  the pointer into the rail or clicking a tab shows the active tab again; clicking the active
  tab hides it. `favourite.margin` may override the favourite rows' margin alone; it otherwise
  follows `openedfile`. A `margin` or `hidetime` written directly under `space` is a legacy
  base for both tabs, and the earlier `display.filespace` spelling (under
  `local.display.filespace` in that layout) is still read as a lower-precedence fallback, field
  by field. Example:
  ```yaml
  display:
    space:
      dock: right
      openedfile:
        hidetime: 5
        height: 120
        margin: [1, 0, 1, 0]
      history:
        hidetime: 5
        height: 120
        margin: [1, 0, 1, 0]
  ```
- `local.memory.valid` (default `false`) records every active file's operation-history steps
  into `memory.yaml`'s `operations`; `local.memory.maxfile` (default `5`, clamped 1..=100) keeps
  the records of at most that many most recently used files. A record is dropped when its file
  no longer exists (checked at startup and about once a second while recording is on); a
  per-file record keeps at most 100 steps, newest kept. `valid: false` records nothing, leaves
  existing records untouched and hides archived rows. A record is
  `{"path": "<file>", "steps": ["{\"label\": \"...\", \"ops\": [...]}", ...]}` in YAML:
  ```yaml
  operations:
    - path: D:\a.xlsx
      steps:
        - '{"label":"Enter Cell","ops":[...]}'
  ```
  Each step is one compact JSON object with the command `label` and the same `ops` as
  `ui.history`/`history.steps`, plus `"md5"`: the MD5 (32 lowercase hex characters) of the
  canonical GridCraft JSON snapshot of the document state after that step. The first step
  recorded for a file that has no MD5 yet also carries `"initial_md5"`: the MD5 of the state
  before the live timeline started (the reopened document's state), so a document still at its
  starting state is recognised as matching the record. The canonical snapshot is the workbook
  as GridCraft JSON with the active sheet normalised to the first sheet (the same document
  content hashes identically before saving, after saving and reopening as `.xlsx`, and after a
  rollback). The snapshot bytes are stored as `history-snapshots/<md5>.json` in the memory
  folder, one file per recorded state; snapshots no recorded step refers to any more (steps or
  files dropped by the caps, pruned files, or a record edited away from outside) are deleted at
  the next poll. Steps are stored oldest first and appended when the active file's live history
  grows (undo/redo do not add records; abandoned redo steps stay in the log but are not shown).
  Records are written after about half a second without changes and on exit.
  Earlier-session rows with an `md5` and snapshot can be rolled back to from the panel or with
  `ui.history.restore` when the current document's MD5 equals a recorded state; records written
  by older versions have no `md5`, so they remain view-only. The engine-level command
  `history.restore {snapshot: base64 GridCraft JSON}` applies a snapshot as one undoable step
  without the MD5 check (automation and tests use it through `ui.history.restore`).
  Writing only `local.memory: true` or `local.memory: false` (without a nested mapping) is
  accepted as shorthand for `valid`, leaving `maxfile` at its current/default value.
- `local.favourite.list` pins files in the Favourite section, above the starred
  (`memory.yaml`) ones: entries are `{ file: "<pattern>", fontcolor?, backcolor? }`; the pattern
  may use `{path.<name>}` (from `local.path`) and `{pwd}` (the executable's folder), and `*`/`?`
  wildcards in the file name (`e*.xlsx`). Matches are existing files, sorted by name, first rule
  wins, duplicates dropped. `fontcolor`/`backcolor` are `#rrggbb` (or `#rgb`) and colour the row's
  text and background; configured favourites have no unstar button (edit `favourite.list` to
  remove one).
- `display.space.{dock, hidetime}` (or the earlier `display.filespace`) and `display.warning-mdi` are read there too.
- `reload-hint: [on_ms, off_ms, count]` (in `display:`, or top-level / `local.reload-hint` /
  `local.display.reload-hint`; default `[100, 400, 3]`) sets the status bar blink when an open
  workbook was reloaded after another program saved its file.
- `display.history` formats the operation history rows (see below).

### Operation history templates (`display.history`)

`display.history` is a list of `{item, fmt}` entries; an item without an entry keeps its built-in
default (translated with the interface language). `item` is one of `modify`, `format`,
`forecolor`, `backcolor`, `clear`, `copy`, `cut`, `paste`, `delete`, `insert`, `add`, `rename`.
`fmt` may use `{src}` (source cell/range), `{dst}` (destination cell/range), `{A}`/`{B}` (old/new
value; for `forecolor`/`backcolor` these are colour squares), `{CellText}` (the source cell text
preview, or the destination text for a text paste) with optional slicing — `{CellText[0:7]}` takes
the first 8 characters (zero-based, both ends of `[start:end]` included; also `[:7]`, `[2:]`,
`[-3:]`, `[3]`), `{style}` (the formatting property:
字号 `Font Size`, 字体 `Font`, 加粗 `Bold`, 倾斜 `Italic`, 下划线 `Underline`, 删除线
`Strikethrough`, 数字格式 `Number Format`, 对齐, 自动换行, 缩进, 文本旋转, 边框 …), `{count}` and
`{item}`; padding specs work like the row formats (`{A:^5}`, `{B:<3}`); `{{`/`}}` are literal
braces and a newline in `fmt` (`\n` in the YAML string) starts a new display line. An unknown
placeholder stays visible so a typo is easy to spot. Built-in defaults (English; Chinese shown
by the zh interface):

| item | default `fmt` |
|---|---|
| `modify` | `{src}: {A}\n{dst}: {B}` — two lines: old value under `{src}`, new value under `{dst}` (the same cell for a cell edit) |
| `format` | `Format [{style}]: {A} -> {B}` → `格式[字号]: 18pt -> 19pt`, `格式[字体]: 等线 -> 宋体` |
| `forecolor` | `{src}: ✔️Foreground Color {A} -> {B}` → `A29: 前景颜色⬜ -> 🟧` |
| `backcolor` | `{src}: ☑️Background Color {A} -> {B}` → `A29: 背景颜色⬜ -> 🟨` |
| `clear` | `{src}: Clear` (kept for older results; clearing cells is emitted as `delete`) |
| `copy` / `cut` | `{src}: Copy\n{dst}: Paste` / `{src}: Cut\n{dst}: Paste` — one op carries both the source and the paste destination, with `{CellText}` as the copied/cut text |
| `paste` | `{dst}: Paste` |
| `delete` / `insert` | `{src}: Delete` / `{src}: Insert` — `delete` covers clearing cells (`op: "clear"`, with `{CellText}` of what was cleared), whole rows `1:1`, whole columns `A:B`, and sheets |
| `add` / `rename` | `{src}: Add` / `{src} -> {dst}: Rename` |

`forecolor`/`backcolor` cells are shown as the nearest of nine colour squares — red, orange,
yellow, green, blue, purple, black, white, brown — with automatic/no colour as the white square;
the actual colour (`#RRGGBB`) and the square's name are in the row's accessible name. A range of
cells sharing the same change is one op over their bounding range. `format` and the colour items
are emitted for every cell whose style changed, including cells whose value changed in the same
step. `ui.fileList.settings.historyFormats` reports the effective `{item, fmt}` list, and
`settings.filespace`, `settings.reloadHint` and `settings.warningMdi` report the top-level
`display:` values in effect.

## Reloading files saved by another program

While the file list is attached, the open workbooks' files are watched every 250 ms. When a
workbook has no unsaved changes (`dirty` is false) and its file's size or modified time changed,
the new stamp is confirmed on the next poll and the workbook is reloaded from disk (`file.reload`):
its content, formulas and view state come from the file, its selection and sheet survive, the
undo/redo history restarts empty, and it is clean again. Right of `Ready` in the status bar the
path preview is replaced by `Reloaded <file>` on a green background, blinking
`reload-hint: [on_ms, off_ms, count]` times (100 ms on, 400 ms off, three times by default;
between flashes the ordinary path preview shows). A workbook with unsaved changes is never
replaced; its edits stay and the external change waits until the workbook is clean again. This
app's own saves and reloads update the watched stamp and never blink the hint.

### Saving an unchanged workbook

A user Save (File › Save, the Save ribbon/title-bar button, or Ctrl+S) of a workbook whose content
is still exactly as it was opened or last saved — `dirty` is false, including after undoing back
to the saved state — does not rewrite the file. Instead the status bar's `Ready` slot shows
`Same` (zh `相同`), in the accent colour, for about two seconds; the next command clears it and
`Ready` returns. No file write, warning dialog or format-loss question runs for that Save. Save As
(with a chosen path) always writes, and programmatic `file.save` through `engine.execute` or `app.save`
(with or without a path) keeps writing explicitly; the user-facing check only applies to the
no-path Save path (ribbon/File tab/title bar/Ctrl+S). A workbook that has never been saved still opens Save As as before.

`{command: "file.reload", params: {doc?: uid, force?: bool}}` reloads the active workbook (or the
open workbook with that `doc` uid) from its own path: `{path, bytes, sheets, dirty: false}`. It
refuses a dirty workbook unless `force: true`; a read failure or an encrypted file without its
`password` leaves the workbook and its history as they were. A reload is a fresh baseline: undo
and redo are cleared.

The sidebar has two tabs selected by two vertical buttons in a rail at its far right (each
height comes from `space.openedfile.height` / `space.history.height`, default 120): tab1 `文件区` / File area (Open files, file History and Favourite together) above tab2
`操作历史` / Operation history. Only the selected tab's content shows, at the sidebar's
remembered width, so switching tabs does not move the sheet. `space.openedfile.hidetime` hides
all of tab1's content after that long without the pointer in the pane; `space.history.hidetime`
does the same for tab2; `0` never hides. When hidden, only the two tab buttons remain at the far
right; clicking a tab button or moving the pointer into the rail shows the active tab again.
Clicking the active tab button, the file area's Collapse control, or `ui.fileList.toggle
{collapsed: true}` hides the content manually. File area rows use `space.openedfile.margin`
(favourites may override with `space.favourite.margin`); operation history rows use
`space.history.margin`.

The operation history tab (`ui.history*`) lists the active workbook's undo steps newest first,
each formatted from `display.history` (see above): a value edit is two lines `A29: 文本A` /
`A29: 修改B` by default; a foreground/background colour change shows the nearest palette squares
`A29: 前景颜色⬜ -> 🟧` / `A29: 背景颜色⬜ -> 🟨`; font size and font name show as
`格式[字号]: 18pt -> 19pt` / `格式[字体]: 等线 -> 宋体`; a copy/cut-paste is one entry
`A1:B3: 📄复制 文本...` / `D1:E3: 📋粘贴` (`{CellText[0:7]}` = the first 8 characters of the
copied/cut text); clearing cells is a `delete` entry `G1:H3: 🗑️清除 文本...`; row/column
delete/insert and sheet operations use their templates. The row of the current state carries a
   `Latest` badge when nothing is undone (or `Current` after undoing); steps after it are dimmed and
   carry `Redo`. Clicking a row (or pressing Enter/Space on it) restores that step and selects and
   scrolls the sheet to the cells it changed; `ui.history.go` does the same from automation.
   In tab2's header row, level with the file area's Collapse button on tab1, is the history search
   box: typing filters the steps to those containing every word (command label, visible
   description or underlying operation data, case-insensitive); a counter shows
   `Matched N of M steps`, a × or Escape clears it, and `ui.history.search` sets it from
   automation.

   When `local.memory.valid` is true, the active file's records from earlier sessions (all
   steps recorded before this open) are listed below the live steps under `Earlier records`,
   newest first. They use the same `display.history` templates. A row recorded with a document
   `md5` and snapshot is a button: clicking it (or Enter/Space) rolls the workbook back to the
   state after that step when the current document's MD5 equals a recorded state (any recorded
   step's `md5` or the record's `initial_md5`); the rollback adds one live `Restore Recorded
   State` step (Undo returns to the state before it), marks the document dirty relative to its
   saved baseline, and keeps the path, active sheet and selection. If the document no longer
   matches any recorded MD5 (for example it was changed outside the recorded history), the
   click is refused and the reason (with the current MD5) is shown in the message bar; the
   cells are left untouched. Records written by older versions carry no `md5` and remain
   view-only labels. Only the active file's records are shown; switching workbooks switches
   the archived rows. When the file no longer exists its record and snapshots are cleared at
   the next prune. `space.history.margin` applies to every row of this tab, live and archived.

### Find and Replace focus

The first Ctrl+F / Ctrl+H that opens Find and Replace prefills "Find what" with the active
cell's text and selects all of it, so typing or pasting replaces the text. While the dialog
is already open, Ctrl+F / Ctrl+H focuses "Find what" and puts the caret at the end without
selecting anything, so typing extends the existing search text. Find Next / Enter / Replace
leave the whole "Find what" text selected for the next search.

Use `engine.execute` with `{command: "view.theme", params: {mode: "system"}}`
to choose the display theme; `mode` accepts `"system"`, `"light"`, or `"dark"`.
System follows live OS appearance changes and falls back to Light when the platform supplies no preference.
The saved choice remains System; new users still start in Light. The legacy
`view.darkMode` command and `ui.set {dark}` select a fixed Light or Dark theme.

`{command: "view.animations", params: {on: false}}` turns motion in the UI off (the selection
outline then jumps to a new selection instead of gliding there); without `on` it toggles. It is
the View ▸ Animations checkbox, saved with the other UI preferences and on by default.

`{command: "app.language.set", params: {language: "ja"}}` switches the interface language
(`code` is accepted as an alias for `language`); `app.language.english` and
`app.language.japanese` are shortcuts. `engine.commands` lists every code it takes (`en`, `es`,
`zh`, `ja`, `ko`, `ru`, `pt`, `de`, `cs`, `fr`, `sr`), as does the error for an unknown one. Only
interface chrome is translated, never command ids or document text. The choice is saved in `ui.json`; with nothing saved the desktop app follows the
system language.

`{command: "file.open", params: {path: "Secret.xlsx", password: "…"}}` opens a password-protected
workbook (Agile or Standard encryption). Without `password` it returns an error containing
"is password-protected. Enter its password to open it." and never opens a dialog; a wrong
password returns "The password is incorrect." The password is left out of the journal and never
quoted in an error. The opened workbook has no save path, so Save asks where to save it, without
the password, and never replaces the encrypted original.

For a headless equivalent (no window), use `gridcraft-cli mcp` or `gridcraft-cli run`;
see [`mcp.md`](mcp.md) and [`cli.md`](cli.md).

### Region and date-text recalculation

Start with `gridcraft --region it-IT --control 7979 book.xlsx` to select the region
before the first recalculation for this launch, without overwriting the saved preference.
`app.region` queries the effective region or deliberately replaces it and updates the saved choice:

```json
{"id": 2, "method": "engine.execute", "params": {"command": "app.region", "params": {"region": "it-IT"}}}
```

Empty params or `{"region":null}` query it. The result contains `region`, `name`,
`decimal`, `group`, `dateOrder` (`MDY`, `DMY`, `YMD`), `shortDate`, `longDate` and
`available` tags. Unknown tags or non-string values return an error without changing it.

Changing it recalculates `DATEVALUE`, `TIMEVALUE` and their dependents in every open
document. It preserves each document's clean/dirty state and is not an undoable edit;
undo/redo and undo-group rollback retain the current session region. Region-only changes
inside a group create no undo step. Rollback restores the original clean/dirty state unless
a workbook save inside the group established a different save point. It does not refresh PivotTables: execute
`data.refreshAll` separately to rebuild reports from the recalculated source formulas.

This bridge uses the shared Region/parser from #1524 and `region-typed-input`. It does
not enable regional display or change programmatic `cell.set`/`range.setValues` input,
which remains canonical en-US. The default region is en-US, independent of UI language.

### Native printing

Desktop `engine.commands {"search":"print"}` (and connected MCP `list_commands`)
lists `ui.printSettings` and `ui.printSubmit` with their parameter and result fields.

`engine.execute` can call `ui.printSettings` with `{}` to inspect the printer list, selected
printer, copies, duplex, grayscale, discovery/submission status and backend receipt/error.
`{"refresh":true}` starts background discovery; poll the same command until `discovering` is
false. Set `printer` to a discovered name, integer `copies` from 1 to 999, `duplex` to
`printerDefault`, `off`, `longEdge` or `shortEdge`, and boolean `grayscale`. `from` and `to`
are the Print view's page range (Pages … to …) of the active window, or of the window named by
`window` or `doc`, as each window keeps its own: whole page numbers from 1, counted over the
whole print job in sheet order, or `null` to clear a bound; the result reports both. Invalid updates are rejected without changing earlier
settings. `ui.printSubmit` explicitly submits the current print-ready PDF without opening a
dialog; inspect `ui.printSettings` until `busy` becomes false and check `status`/`detail`. The
browser keeps its own print hook. PDF export remains
separate. GridCraft accepts the existing `file.print` sheet/pagination params on
`ui.printSubmit`, and the page range of `ui.printSettings` when the call names neither `from` nor
`to`; the engine `file.print` command returns the PDF without spooling.

`file.print`, `file.exportPdf` and `file.printPreview` take the same `from` and `to`. Only those
pages print, and their headers and footers keep the whole job's `&P` and `&N`. A range that
starts after the last page is an error, `to` past the last page stops there, and `from` greater
than `to` prints the pages between them. `file.printPreview` then lists only the pages that
print, each under its number in the job, with the job's page count as `total`.
