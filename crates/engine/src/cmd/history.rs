//! `history.steps`: the active document's undo/redo steps in chronological order with what each
//! step changed, in a template-ready shape. Every op names its display template `item`, the `sheet`
//! it happened on, the display references `src`/`dst` (sheet-qualified when the sheet is not the
//! active one), the displayed cell text preview `cellText` and the values `A`/`B` a template shows.
//! A step's command hint (what the command was asked to do and returned) describes range edits
//! directly (a paste's source and destination, a clear's range, the lines a row/column edit
//! touched, sheet adds/deletes/renames); anything else is read from the two workbook snapshots the
//! step sits between, itemising content changes (`modify`) and style changes (`format`,
//! `forecolor`, `backcolor`). A clipboard paste is one `copy`/`cut` op carrying both its source and
//! its destination; clearing cells is item `delete` with op `clear`.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef, Value, split_areas, split_sheet};
use gridcraft_model::{BorderLine, BorderStyle, Cell, HAlign, PatternType, Sheet, SheetUid, Style, Theme, Underline, VAlign, VertAlign, Workbook};
use serde_json::{Value as Json, json};

use super::{bad, parse_lines, str_param, u32_param};
use crate::{DocState, EngineError, HistoryHint, Session};

/// Longest cell text kept in an op's before/after and display strings; longer text ends in an ellipsis.
const MAX_TEXT: usize = 200;
/// Longest cell preview kept in an op's `cellText`; longer text is cut without an ellipsis.
const MAX_CELL_TEXT: usize = 256;

/// Builds the `history.steps` result for the active document `d`.
pub(crate) fn steps(s: &Session, d: &DocState) -> Json {
    let position = d.undo.len();
    let total = position + d.redo.len();
    // S_i is the workbook after step i, S_0 the state before step 1. Undo entries hold the state
    // before their step; redo entries hold the undone step's state after it, newest undo first
    // (see `cmd::edit::undo` / `redo`).
    let snapshot = |i: usize| -> &Workbook {
        if i == 0 {
            if position == 0 { d.wb.as_ref() } else { d.undo[0].wb.as_ref() }
        } else if i <= position {
            if i == position { d.wb.as_ref() } else { d.undo[i].wb.as_ref() }
        } else {
            d.redo[total - i].wb.as_ref()
        }
    };
    let base_state = if position == 0 { "current" } else { "done" };
    // References are qualified against the active sheet now, also for older steps whose snapshots
    // were taken while another sheet was active.
    let active = d.wb.active().map(|sh| sh.name.clone()).unwrap_or_default();
    let mut steps = Vec::with_capacity(total + 1);
    steps.push(json!({"index": 0, "label": "Initial state", "state": base_state, "ops": []}));
    for i in 1..=total {
        let entry = if i <= position { &d.undo[i - 1] } else { &d.redo[total - i] };
        let ops = step_ops(snapshot(i - 1), snapshot(i), &entry.label, entry.hint.as_ref(), &active);
        let state = if i == position {
            "current"
        } else if i < position {
            "done"
        } else {
            "redo"
        };
        steps.push(json!({"index": i, "label": entry.label.clone(), "state": state, "ops": ops}));
    }
    json!({
        "position": position,
        "total": total,
        "grouping": s.in_group(d.uid),
        "activeSheet": active,
        "steps": steps,
    })
}

fn step_ops(before: &Workbook, after: &Workbook, label: &str, hint: Option<&HistoryHint>, active: &str) -> Vec<Json> {
    if let Some(hint) = hint
        && let Some(ops) = hinted_ops(before, after, hint, active)
    {
        return ops;
    }
    let ops = diff_ops(before, after, active);
    // Group steps carry no hint: recognise a group's own label for the edits it describes.
    if hint.is_none() { labeled_ops(label, ops, before, active) } else { ops }
}

// ---------------------------------------------------------------- display references

/// A cell or range reference as a history template shows it: prefixed with its sheet when that
/// sheet is not `active`. A sheet name with whitespace or `!`, `'`, `[`, `]` is quoted, its own
/// quotes doubled; every area of a comma-separated range gets the prefix.
fn sheet_ref(active: &str, sheet: &str, text: &str) -> String {
    if sheet.is_empty() || sheet == active {
        return text.to_string();
    }
    let prefix = if sheet.chars().any(|c| c.is_whitespace() || matches!(c, '!' | '\'' | '[' | ']')) {
        format!("'{}'!", sheet.replace('\'', "''"))
    } else {
        format!("{sheet}!")
    };
    text.split(',').map(|part| format!("{prefix}{}", part.trim())).collect::<Vec<_>>().join(",")
}

// ---------------------------------------------------------------- cell previews

/// A single cell's `cellText`: its displayed text, tabs and line breaks turned into spaces, capped.
fn cell_preview(wb: &Workbook, sh: &Sheet, at: CellRef) -> String {
    truncate_chars(preview_text(&crate::display::cell_text(wb, sh, at)), MAX_CELL_TEXT)
}

/// Displayed text prepared for a preview: tabs and line breaks become spaces.
fn preview_text(text: &str) -> String {
    text.chars().map(|c| if matches!(c, '\t' | '\r' | '\n') { ' ' } else { c }).collect()
}

fn truncate_chars(mut s: String, max: usize) -> String {
    if let Some((at, _)) = s.char_indices().nth(max) {
        s.truncate(at);
    }
    s
}

/// A whole-row or whole-column range clipped to the sheet's used range first, so previews of
/// e.g. rows `10:10` or a copied column look only at cells that can hold anything.
fn clip_to_used(sh: &Sheet, range: RangeRef) -> RangeRef {
    if (range.is_full_rows() || range.is_full_cols())
        && let Some(used) = sh.used_range()
    {
        return range.intersection(&used).unwrap_or(range);
    }
    range
}

/// A preview of the displayed text of `ranges`' cells on `sh`: non-empty cells only, row-major,
/// joined with single spaces, tabs and line breaks as spaces, capped at `MAX_CELL_TEXT` chars.
fn ranges_preview(wb: &Workbook, sh: &Sheet, ranges: &[RangeRef]) -> String {
    let mut out = String::new();
    if let [range] = ranges {
        append_range_preview(wb, sh, clip_to_used(sh, *range), &mut out);
        return truncate_chars(out, MAX_CELL_TEXT);
    }
    // Several areas (a multi-area line delete): merge their cells so the preview stays row-major
    // across the areas, e.g. columns A and C read A1, C1, A2, C2…
    let mut cells: Vec<CellRef> = Vec::new();
    for &range in ranges {
        let range = clip_to_used(sh, range);
        cells.extend(sh.cells.iter_range(range).map(|(c, _)| c));
        cells.extend(sh.spill.range(range.start..=range.end).map(|(c, _)| *c).filter(|c| range.contains(*c)));
    }
    cells.sort_unstable();
    cells.dedup();
    for c in cells {
        if out.chars().count() >= MAX_CELL_TEXT {
            break;
        }
        push_preview_cell(wb, sh, c, &mut out);
    }
    truncate_chars(out, MAX_CELL_TEXT)
}

/// Appends one range's non-empty displayed text to `out` in row-major order: stored cells and
/// spilled cells (which are displayed without being stored) until the preview cap is reached.
fn append_range_preview(wb: &Workbook, sh: &Sheet, range: RangeRef, out: &mut String) {
    let mut stored = sh.cells.iter_range(range).map(|(c, _)| c).peekable();
    let mut spilled = sh.spill.range(range.start..=range.end).map(|(c, _)| *c).filter(|c| range.contains(*c)).peekable();
    let mut last = None;
    while out.chars().count() < MAX_CELL_TEXT {
        let next = match (stored.peek().copied(), spilled.peek().copied()) {
            (None, None) => break,
            (Some(a), Some(b)) if a <= b => stored.next(),
            (Some(_), Some(_)) => spilled.next(),
            (Some(_), None) => stored.next(),
            (None, Some(_)) => spilled.next(),
        };
        let Some(c) = next else { break };
        if last == Some(c) {
            continue;
        }
        last = Some(c);
        push_preview_cell(wb, sh, c, out);
    }
}

/// Adds one cell's displayed text to `out`, space-separated from what is already there; a cell
/// whose text is empty or all whitespace adds nothing.
fn push_preview_cell(wb: &Workbook, sh: &Sheet, c: CellRef, out: &mut String) {
    let text = preview_text(&crate::display::cell_text(wb, sh, c));
    if text.trim().is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push(' ');
    }
    out.push_str(&text);
}

/// The preview of `range` on the sheet named `sheet` in `wb`, or `""` when there is no such sheet.
fn preview_named(wb: &Workbook, sheet: &str, range: RangeRef) -> String {
    wb.sheet_index(sheet).and_then(|i| wb.sheet(i)).map(|sh| ranges_preview(wb, sh, &[range])).unwrap_or_default()
}

// ---------------------------------------------------------------- hint-driven ops

fn hinted_ops(before: &Workbook, after: &Workbook, h: &HistoryHint, active: &str) -> Option<Vec<Json>> {
    match h.command.as_str() {
        "home.deleteRows" => line_op(before, h, true, false, active).map(|op| vec![op]),
        "home.deleteColumns" => line_op(before, h, false, false, active).map(|op| vec![op]),
        "home.insertRows" => line_op(before, h, true, true, active).map(|op| vec![op]),
        "home.insertColumns" => line_op(before, h, false, true, active).map(|op| vec![op]),
        "edit.clearContents" | "edit.clearAll" | "edit.clearFormats" | "edit.clearComments" | "edit.clearHyperlinks" => {
            clear_op(before, h, active).map(|op| vec![op])
        }
        "edit.paste" => paste_ops(before, after, h, active),
        "range.move" => move_ops(before, h, active),
        _ => None,
    }
}

/// The sheet a command's params name, as `cmd::target_sheet` resolves it against `wb`: the `sheet`
/// param, a `Sheet!` prefix on `range`/`cell`, else the active sheet.
fn sheet_index(wb: &Workbook, p: &Json) -> Option<usize> {
    if let Some(v) = p.get("sheet") {
        if let Some(i) = v.as_u64() {
            let i = usize::try_from(i).ok()?;
            return (i < wb.sheets.len()).then_some(i);
        }
        if let Some(n) = v.as_str() {
            return wb.sheet_index(n);
        }
    }
    if let Some(r) = p.get("range").and_then(Json::as_str).or_else(|| p.get("cell").and_then(Json::as_str))
        && let Some(name) = split_sheet(r).0
    {
        return wb.sheet_index(&name);
    }
    Some(wb.active_sheet())
}

/// One area of a selection's `A1` text: the first, or the last (the selection's current area).
fn area(selection: &str, last: bool) -> Option<RangeRef> {
    let areas = split_areas(selection);
    let pick = if last { areas.last()? } else { areas.first()? };
    RangeRef::parse(pick.trim())
}

fn line_op(before: &Workbook, h: &HistoryHint, rows: bool, insert: bool, active: &str) -> Option<Json> {
    let p = &h.params;
    let sheet = sheet_index(before, p)?;
    let sh = before.sheet(sheet)?;
    let name = &sh.name;
    let key = if rows { "rows" } else { "cols" };
    let lines = p.get(key).and_then(Json::as_str).or_else(|| p.get("range").and_then(Json::as_str));
    let count = u32_param(p, "count");
    let (item, op, range) = if insert {
        // `cmd::sheet::lines`: the lines named, else the selection's current area; `count` rows
        // or columns go in from the first line.
        let r = match lines {
            Some(t) => parse_lines(t)?,
            None => area(&h.selection, true)?,
        };
        let (at, end) = if rows { (r.start.row, r.end.row) } else { (r.start.col, r.end.col) };
        let count = count.unwrap_or(end.saturating_sub(at).saturating_add(1)).max(1);
        let last = at.saturating_add(count.saturating_sub(1));
        let op = if rows { "insertRows" } else { "insertColumns" };
        ("insert", op, if rows { RangeRef::rows(at, last) } else { RangeRef::cols(at, last) }.a1())
    } else {
        let op = if rows { "deleteRows" } else { "deleteColumns" };
        ("delete", op, deleted_lines(lines, &h.selection, rows, count)?)
    };
    let display = sheet_ref(active, name, &range);
    // Inserted lines hold no cells yet; a delete previews the cells it removed.
    let preview = if insert {
        String::new()
    } else {
        let areas: Vec<RangeRef> = range.split(',').filter_map(|part| RangeRef::parse(part.trim())).collect();
        ranges_preview(before, sh, &areas)
    };
    Some(json!({
        "item": item, "op": op, "sheet": name, "range": range,
        "src": display, "dst": display, "cellText": preview,
    }))
}

/// The line ranges a row/column delete names, as `cmd::sheet::delete_areas` merges them: `count`
/// over the first line, the `rows`/`cols` text (several comma-separated areas), else the
/// selection's areas. `A1` text, one area per comma; `None` when nothing usable is named.
fn deleted_lines(lines: Option<&str>, selection: &str, rows: bool, count: Option<u32>) -> Option<String> {
    let limit = if rows { MAX_ROWS } else { MAX_COLS };
    let spans: Vec<(u32, u32)> = if let Some(count) = count {
        let r = match lines {
            Some(t) => parse_lines(t)?,
            None => area(selection, true)?,
        };
        let at = if rows { r.start.row } else { r.start.col };
        // Deleting past the last line only removes up to the end of the worksheet.
        let count = count.min(limit.saturating_sub(at)).max(1);
        vec![(at, at.saturating_add(count - 1))]
    } else if let Some(t) = lines {
        t.split(',')
            .map(|part| {
                let r = parse_lines(part)?;
                Some(if rows { (r.start.row, r.end.row) } else { (r.start.col, r.end.col) })
            })
            .collect::<Option<Vec<_>>>()?
    } else {
        let parsed: Vec<RangeRef> = split_areas(selection).into_iter().filter_map(|a| RangeRef::parse(a.trim())).collect();
        if parsed.is_empty() {
            return None;
        }
        parsed.into_iter().map(|r| if rows { (r.start.row, r.end.row) } else { (r.start.col, r.end.col) }).collect()
    };
    let mut spans: Vec<(u32, u32)> = spans.into_iter().map(|(a, b)| (a.min(b), a.max(b))).collect();
    spans.sort_unstable();
    let mut merged: Vec<(u32, u32)> = Vec::new();
    for (a, b) in spans {
        match merged.last_mut() {
            Some(last) if a <= last.1.saturating_add(1) => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    if merged.is_empty() {
        return None;
    }
    Some(merged.into_iter().map(|(a, b)| if rows { RangeRef::rows(a, b) } else { RangeRef::cols(a, b) }.a1()).collect::<Vec<_>>().join(","))
}

fn clear_op(before: &Workbook, h: &HistoryHint, active: &str) -> Option<Json> {
    let p = &h.params;
    let sheet = sheet_index(before, p)?;
    let sh = before.sheet(sheet)?;
    let name = &sh.name;
    // `cmd::target_ranges` reads `range`/`cell` without the sheet prefix, else the selection; this
    // op names the first area.
    let body = match p.get("range").and_then(Json::as_str).or_else(|| p.get("cell").and_then(Json::as_str)) {
        Some(t) => split_sheet(t).1,
        None => h.selection.as_str(),
    };
    let first = split_areas(body).into_iter().next()?;
    let range = RangeRef::parse(first.trim())?;
    let preview = ranges_preview(before, sh, &[range]);
    Some(clear_json(active, name, range, &preview))
}

/// Clearing cells is item `delete` with op `clear` (used by the hint-driven clears and the
/// group-label fallback); `cellText` is the text that was in the range before.
fn clear_json(active: &str, sheet: &str, range: RangeRef, cell_text: &str) -> Json {
    let range = range.a1();
    let display = sheet_ref(active, sheet, &range);
    json!({
        "item": "delete", "op": "clear", "sheet": sheet, "range": range,
        "src": display, "dst": display, "cellText": cell_text,
    })
}

fn paste_ops(before: &Workbook, after: &Workbook, h: &HistoryHint, active: &str) -> Option<Vec<Json>> {
    let p = &h.params;
    let sheet = sheet_index(before, p)?;
    let sh = before.sheet(sheet)?;
    let name = &sh.name;
    let pasted = h.result.get("pasted").and_then(Json::as_str);
    let dest_text = match pasted {
        Some(t) => t.to_string(),
        // A text paste answers `{rows, cols}`.
        None => text_paste_dest(p, &h.selection, &h.result)?,
    };
    let dest = RangeRef::parse(split_areas(&dest_text).into_iter().next()?.trim())?;
    // Source fields: the clipboard when the command began, or the cut's own origin. A text paste
    // (which answers `{rows, cols}` and ignores the clipboard) has no source.
    let (mut from_sheet, mut from_range, mut cut) = match (pasted, &h.clipboard) {
        (Some(_), Some((s, r, c))) => (Some(s.clone()), Some(r.clone()), *c),
        _ => (None, None, false),
    };
    if pasted.is_some()
        && let Some((idx, range)) = &h.cut
        && let Some(cut_sh) = before.sheet(*idx)
    {
        from_sheet = Some(cut_sh.name.clone());
        from_range = Some(range.clone());
        cut = true;
    }
    let dest_a1 = dest.a1();
    let dest_ref = sheet_ref(active, name, &dest_a1);
    let after_sh = after.sheet(sheet);
    // Clipboard pastes preview the source range in `before`; a clipboard from another document
    // whose source sheet isn't in `before` previews the destination it wrote instead. A text
    // paste (no source) previews its destination too.
    let source_preview = match (&from_sheet, &from_range) {
        (Some(fs), Some(fr)) => match RangeRef::parse(fr) {
            Some(src) => match before.sheet_index(fs).and_then(|i| before.sheet(i)) {
                Some(src_sh) => ranges_preview(before, src_sh, &[src]),
                None => after_sh.map(|s| ranges_preview(after, s, &[dest])).unwrap_or_default(),
            },
            None => String::new(),
        },
        _ => after_sh.map(|s| ranges_preview(after, s, &[dest])).unwrap_or_default(),
    };
    let count = paste_count(dest, from_range.as_deref().and_then(RangeRef::parse));
    // A clipboard paste is one op: copy or cut, carrying both the source and the destination.
    if let (Some(fs), Some(fr)) = (&from_sheet, &from_range) {
        let src_ref = sheet_ref(active, fs, fr);
        let item = if cut { "cut" } else { "copy" };
        let mut op = json!({
            "item": item, "op": item, "sheet": name, "range": dest_a1,
            "src": src_ref, "dst": dest_ref, "fromSheet": fs, "fromRange": fr,
            "cut": cut, "cellText": source_preview,
        });
        if let Some(n) = count {
            op["count"] = json!(n);
        }
        return Some(vec![op]);
    }
    // A text paste has no source op; it names only its destination and previews what it wrote.
    let mut op = json!({
        "item": "paste", "op": "paste", "sheet": name, "range": dest_a1,
        "src": "", "dst": dest_ref, "cut": false, "cellText": source_preview,
    });
    if let Some(n) = count {
        op["count"] = json!(n);
    }
    Some(vec![op])
}

/// The destination range of a text paste (`edit.paste` with `text`): `at` (or the selection's
/// first cell) grown by the pasted rows and columns.
fn text_paste_dest(p: &Json, selection: &str, result: &Json) -> Option<String> {
    let rows = result.get("rows")?.as_u64()?;
    let cols = result.get("cols")?.as_u64()?;
    if rows == 0 || cols == 0 {
        return None;
    }
    let at = match p.get("at").and_then(Json::as_str) {
        Some(t) => CellRef::parse(split_sheet(t).1)?,
        // `cell_param_on(..).unwrap_or(selection.current().start)` in `paste_text`.
        None => area(selection, true)?.start,
    };
    let end = at.offset_clamped(rows.min(i64::MAX as u64) as i64 - 1, cols.min(i64::MAX as u64) as i64 - 1);
    Some(RangeRef::new(at, end).a1())
}

/// Cells a paste wrote: the destination range's cells, or the copied range's when the destination
/// is whole rows/columns (copying a whole column pastes a whole column, but only the used part
/// was copied). `None` when neither range bounds it.
fn paste_count(dest: RangeRef, source: Option<RangeRef>) -> Option<u64> {
    if dest.is_full_rows() || dest.is_full_cols() {
        source.filter(|s| !s.is_full_rows() && !s.is_full_cols()).map(|s| s.count())
    } else {
        Some(dest.count())
    }
}

fn move_ops(before: &Workbook, h: &HistoryHint, active: &str) -> Option<Vec<Json>> {
    let p = &h.params;
    let sheet = sheet_index(before, p)?;
    let sh = before.sheet(sheet)?;
    let name = &sh.name;
    let src = match p.get("range").and_then(Json::as_str) {
        Some(t) => RangeRef::parse(split_sheet(t).1)?,
        None => area(&h.selection, false)?,
    };
    let dest_text = h.result.get("pasted").and_then(Json::as_str)?;
    let dest = RangeRef::parse(split_areas(dest_text).into_iter().next()?.trim())?;
    let src_a1 = src.a1();
    let dest_a1 = dest.a1();
    let src_ref = sheet_ref(active, name, &src_a1);
    let dest_ref = sheet_ref(active, name, &dest_a1);
    let count = paste_count(dest, Some(src));
    let preview = ranges_preview(before, sh, &[src]);
    let mut op = json!({
        "item": "cut", "op": "cut", "sheet": name, "range": dest_a1,
        "src": src_ref, "dst": dest_ref, "fromSheet": name, "fromRange": src_a1,
        "cut": true, "cellText": preview,
    });
    if let Some(n) = count {
        op["count"] = json!(n);
    }
    Some(vec![op])
}

// ---------------------------------------------------------------- snapshot diff

/// The ops read from the snapshots: sheet renames/adds/removes and cell content and style changes.
fn diff_ops(before: &Workbook, after: &Workbook, active: &str) -> Vec<Json> {
    let (pairs, added, removed) = pair_sheets(before, after);
    let mut ops = Vec::new();
    for (bi, ai) in pairs {
        let (Some(b), Some(a)) = (before.sheet(bi), after.sheet(ai)) else { continue };
        if b.name != a.name {
            ops.push(json!({
                "item": "rename", "op": "renameSheet",
                "from": b.name, "to": a.name, "src": b.name, "dst": a.name, "cellText": "",
            }));
        }
        if std::ptr::eq(b, a) {
            continue;
        }
        diff_sheet(before, b, after, a, active, &mut ops);
    }
    for &ai in &added {
        if let Some(sh) = after.sheet(ai) {
            ops.push(json!({"item": "add", "op": "addSheet", "sheet": sh.name, "src": sh.name, "dst": sh.name, "cellText": ""}));
        }
    }
    for &bi in &removed {
        if let Some(sh) = before.sheet(bi) {
            ops.push(json!({
                "item": "delete", "op": "deleteSheet", "sheet": sh.name,
                "src": sh.name, "dst": sh.name, "cellText": "",
            }));
        }
    }
    ops
}

/// One paired sheet's diff: content changes per cell in row-major order, then grouped style
/// changes (`format`), font colours (`forecolor`) and fill colours (`backcolor`).
fn diff_sheet(before: &Workbook, b: &Sheet, after: &Workbook, a: &Sheet, active: &str, ops: &mut Vec<Json>) {
    let mut positions = b.cells.diff(&a.cells);
    positions.sort_unstable();
    let mut formats = FormatGroups::default();
    let mut fg = ColorGroups::default();
    let mut bg = ColorGroups::default();
    for c in positions {
        let (cb, ca) = (content(b.cell(c)), content(a.cell(c)));
        if !same_content(&cb, &ca) {
            ops.push(modify_op(&a.name, c, &cb, &ca, active, &cell_preview(after, a, c)));
        }
        let (old_sid, new_sid) = (style(b.cell(c)), style(a.cell(c)));
        if old_sid == new_sid {
            continue;
        }
        let old = before.styles.get(old_sid);
        let new = after.styles.get(new_sid);
        for change in style_changes(before, old, after, new) {
            formats.add(c, change);
        }
        let old_fg = old.font.color.hex(&before.theme);
        let new_fg = new.font.color.hex(&after.theme);
        if old_fg != new_fg {
            fg.add(c, old_fg, new_fg);
        }
        let old_bg = solid_fill(old, &before.theme);
        let new_bg = solid_fill(new, &after.theme);
        if old_bg != new_bg {
            bg.add(c, old_bg, new_bg);
        }
    }
    ops.extend(formats.ops(after, a, active));
    ops.extend(fg.ops("forecolor", after, a, active));
    ops.extend(bg.ops("backcolor", after, a, active));
}

/// A cell content change: the old and new display strings beside the automation content shape,
/// and `cellText` with the cell's new displayed text.
fn modify_op(sheet: &str, at: CellRef, before: &Content, after: &Content, active: &str, cell_text: &str) -> Json {
    let cell = at.a1();
    let display = sheet_ref(active, sheet, &cell);
    json!({
        "item": "modify", "op": "cell", "sheet": sheet, "cell": cell,
        "src": display, "dst": display, "A": display_text(before), "B": display_text(after),
        "before": content_json(before), "after": content_json(after), "cellText": cell_text,
    })
}

/// A fill's colour for the history: the solid foreground, or nothing when the fill isn't solid.
fn solid_fill(s: &Style, theme: &Theme) -> Option<String> {
    if s.fill.pattern == PatternType::Solid { s.fill.fg.hex(theme) } else { None }
}

/// Pairs the sheets of two snapshots: same identity (renames, moves), then same name, then the
/// same index (a replaced sheet reads as a rename). Unpaired sheets are added or removed.
fn pair_sheets(before: &Workbook, after: &Workbook) -> (Vec<(usize, usize)>, Vec<usize>, Vec<usize>) {
    let (nb, na) = (before.sheets.len(), after.sheets.len());
    let mut b_used = vec![false; nb];
    let mut a_used = vec![false; na];
    let mut pairs = Vec::new();
    // `SheetUid` compares equal to every uid, so compare the numbers (see `SheetUid::get`).
    for (ai, used) in a_used.iter_mut().enumerate() {
        if let Some(bi) = (0..nb).find(|&bi| !b_used[bi] && before.sheets[bi].uid.get() == after.sheets[ai].uid.get()) {
            b_used[bi] = true;
            *used = true;
            pairs.push((bi, ai));
        }
    }
    for (ai, used) in a_used.iter_mut().enumerate() {
        if *used {
            continue;
        }
        if let Some(bi) = (0..nb).find(|&bi| !b_used[bi] && before.sheets[bi].name == after.sheets[ai].name) {
            b_used[bi] = true;
            *used = true;
            pairs.push((bi, ai));
        }
    }
    for (ai, used) in a_used.iter_mut().enumerate() {
        if !*used && ai < nb && !b_used[ai] {
            b_used[ai] = true;
            *used = true;
            pairs.push((ai, ai));
        }
    }
    pairs.sort_unstable();
    let added = (0..na).filter(|&ai| !a_used[ai]).collect();
    let removed = (0..nb).filter(|&bi| !b_used[bi]).collect();
    (pairs, added, removed)
}

fn style(cell: Option<&Cell>) -> gridcraft_model::StyleId {
    cell.map(|c| c.style).unwrap_or_default()
}

/// A cell's content for describing a change. Cached formula and Python results are kept beside
/// the content, but take no part in deciding whether the content changed.
enum Content {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(&'static str),
    Formula { text: String, result: Option<String> },
    Python { code: String, result: Option<String> },
}

fn content(cell: Option<&Cell>) -> Content {
    let Some(c) = cell else { return Content::Empty };
    if let Some(f) = c.formula.as_deref() {
        return Content::Formula { text: f.text.clone(), result: cached(&c.value) };
    }
    if let Some(py) = c.py.as_deref() {
        return Content::Python { code: py.code.clone(), result: cached(&c.value) };
    }
    match &c.value {
        Value::Empty => Content::Empty,
        Value::Number(n) => Content::Number(*n),
        Value::Text(t) => Content::Text(t.to_string()),
        Value::Bool(b) => Content::Bool(*b),
        Value::Error(e) => Content::Error(e.as_str()),
        // A stored cell holds a scalar; an array value is shown as its top-left value.
        Value::Array(_) => Content::Text(c.value.display()),
    }
}

fn cached(v: &Value) -> Option<String> {
    (!v.is_empty()).then(|| v.display())
}

/// Whether two contents are the same edit-wise: formula text and Python code compare, not their
/// cached results (a recalculation is not an edit).
fn same_content(a: &Content, b: &Content) -> bool {
    match (a, b) {
        (Content::Empty, Content::Empty) => true,
        (Content::Number(x), Content::Number(y)) => x == y,
        (Content::Text(x), Content::Text(y)) => x == y,
        (Content::Bool(x), Content::Bool(y)) => x == y,
        (Content::Error(x), Content::Error(y)) => x == y,
        (Content::Formula { text: x, .. }, Content::Formula { text: y, .. }) => x == y,
        (Content::Python { code: x, .. }, Content::Python { code: y, .. }) => x == y,
        _ => false,
    }
}

/// The `A`/`B` display string of a content: `(empty)`, text as written (capped), numbers as
/// shown, TRUE/FALSE, the error code, `=` formulas and Python code.
fn display_text(c: &Content) -> String {
    match c {
        Content::Empty => "(empty)".to_string(),
        Content::Number(n) => capped(&Value::Number(*n).display()),
        Content::Text(t) => capped(t),
        Content::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        Content::Error(e) => (*e).to_string(),
        Content::Formula { text, .. } => capped(&format!("={text}")),
        Content::Python { code, .. } => capped(code),
    }
}

fn content_json(c: &Content) -> Json {
    match c {
        Content::Empty => json!({"kind": "empty", "text": ""}),
        Content::Number(n) => json!({"kind": "number", "text": capped(&Value::Number(*n).display())}),
        Content::Text(t) => json!({"kind": "text", "text": capped(t)}),
        Content::Bool(b) => json!({"kind": "bool", "text": if *b { "TRUE" } else { "FALSE" }}),
        Content::Error(e) => json!({"kind": "error", "text": e}),
        Content::Formula { text, result } => with_result(json!({"kind": "formula", "text": capped(&format!("={text}"))}), result),
        Content::Python { code, result } => with_result(json!({"kind": "python", "text": capped(code)}), result),
    }
}

fn with_result(mut j: Json, result: &Option<String>) -> Json {
    if let Some(r) = result {
        j["result"] = Json::String(capped(r));
    }
    j
}

fn capped(s: &str) -> String {
    if s.chars().count() <= MAX_TEXT {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(MAX_TEXT).collect();
        out.push('…');
        out
    }
}

// ---------------------------------------------------------------- style diffs

/// The fixed order of style keys in `format` ops.
const STYLE_ORDER: [&str; 27] = [
    "Font Size",
    "Font",
    "Bold",
    "Italic",
    "Strikethrough",
    "Wrap Text",
    "Shrink to Fit",
    "Underline",
    "Font Position",
    "Number Format",
    "Horizontal Alignment",
    "Vertical Alignment",
    "Indent",
    "Text Rotation",
    "Border Left",
    "Border Right",
    "Border Top",
    "Border Bottom",
    "Diagonal Down",
    "Diagonal Up",
    "Border Left Color",
    "Border Right Color",
    "Border Top Color",
    "Border Bottom Color",
    "Diagonal Down Color",
    "Diagonal Up Color",
    "Fill Pattern",
];

fn style_order(key: &str) -> usize {
    STYLE_ORDER.iter().position(|k| *k == key).unwrap_or(usize::MAX)
}

/// One changed style property of one cell: the style key and its old and new display values.
struct StyleChange {
    key: &'static str,
    a: String,
    b: String,
}

fn push_change(out: &mut Vec<StyleChange>, key: &'static str, a: impl Into<String>, b: impl Into<String>) {
    out.push(StyleChange { key, a: a.into(), b: b.into() });
}

fn on_off(v: bool) -> &'static str {
    if v { "On" } else { "Off" }
}

fn font_size_text(size: f32) -> String {
    if size.fract().abs() < 1e-6 { format!("{}pt", size.round() as i32) } else { format!("{size}pt") }
}

fn underline_name(u: Underline) -> &'static str {
    match u {
        Underline::None => "None",
        Underline::Single => "Single",
        Underline::Double => "Double",
        Underline::SingleAccounting => "Single Accounting",
        Underline::DoubleAccounting => "Double Accounting",
    }
}

fn vert_align_name(v: VertAlign) -> &'static str {
    match v {
        VertAlign::Baseline => "Baseline",
        VertAlign::Superscript => "Superscript",
        VertAlign::Subscript => "Subscript",
    }
}

fn h_align_name(h: HAlign) -> &'static str {
    match h {
        HAlign::General => "General",
        HAlign::Left => "Left",
        HAlign::Center => "Center",
        HAlign::Right => "Right",
        HAlign::Fill => "Fill",
        HAlign::Justify => "Justify",
        HAlign::CenterAcross => "Center Across",
        HAlign::Distributed => "Distributed",
    }
}

fn v_align_name(v: VAlign) -> &'static str {
    match v {
        VAlign::Top => "Top",
        VAlign::Center => "Center",
        VAlign::Bottom => "Bottom",
        VAlign::Justify => "Justify",
        VAlign::Distributed => "Distributed",
    }
}

fn border_style_name(s: BorderStyle) -> &'static str {
    match s {
        BorderStyle::None => "None",
        BorderStyle::Thin => "Thin",
        BorderStyle::Medium => "Medium",
        BorderStyle::Thick => "Thick",
        BorderStyle::Dashed => "Dashed",
        BorderStyle::Dotted => "Dotted",
        BorderStyle::Double => "Double",
        BorderStyle::Hair => "Hair",
        BorderStyle::MediumDashed => "Medium Dashed",
        BorderStyle::DashDot => "Dash Dot",
        BorderStyle::MediumDashDot => "Medium Dash Dot",
        BorderStyle::DashDotDot => "Dash Dot Dot",
        BorderStyle::MediumDashDotDot => "Medium Dash Dot Dash Dot",
        BorderStyle::SlantDashDot => "Slant Dash Dot",
    }
}

fn rotation_text(rotation: i16) -> String {
    if rotation == 255 { "Vertical".to_string() } else { format!("{rotation}°") }
}

/// The style properties other than colours that changed between two styles, in `STYLE_ORDER`.
fn style_changes(before: &Workbook, old: &Style, after: &Workbook, new: &Style) -> Vec<StyleChange> {
    let mut out = Vec::new();
    push_font_changes(old, new, &mut out);
    push_alignment_changes(old, new, &mut out);
    push_border_changes(before, old, after, new, &mut out);
    push_fill_changes(old, new, &mut out);
    out
}

fn push_font_changes(old: &Style, new: &Style, out: &mut Vec<StyleChange>) {
    if old.font.size != new.font.size {
        push_change(out, "Font Size", font_size_text(old.font.size), font_size_text(new.font.size));
    }
    if old.font.name != new.font.name {
        push_change(out, "Font", old.font.name.clone(), new.font.name.clone());
    }
    if old.font.bold != new.font.bold {
        push_change(out, "Bold", on_off(old.font.bold), on_off(new.font.bold));
    }
    if old.font.italic != new.font.italic {
        push_change(out, "Italic", on_off(old.font.italic), on_off(new.font.italic));
    }
    if old.font.strike != new.font.strike {
        push_change(out, "Strikethrough", on_off(old.font.strike), on_off(new.font.strike));
    }
    if old.font.underline != new.font.underline {
        push_change(out, "Underline", underline_name(old.font.underline), underline_name(new.font.underline));
    }
    if old.font.vert != new.font.vert {
        push_change(out, "Font Position", vert_align_name(old.font.vert), vert_align_name(new.font.vert));
    }
}

fn push_alignment_changes(old: &Style, new: &Style, out: &mut Vec<StyleChange>) {
    if old.align.wrap != new.align.wrap {
        push_change(out, "Wrap Text", on_off(old.align.wrap), on_off(new.align.wrap));
    }
    if old.align.shrink != new.align.shrink {
        push_change(out, "Shrink to Fit", on_off(old.align.shrink), on_off(new.align.shrink));
    }
    if old.num_fmt.as_str() != new.num_fmt.as_str() {
        push_change(out, "Number Format", old.num_fmt.as_str(), new.num_fmt.as_str());
    }
    if old.align.h != new.align.h {
        push_change(out, "Horizontal Alignment", h_align_name(old.align.h), h_align_name(new.align.h));
    }
    if old.align.v != new.align.v {
        push_change(out, "Vertical Alignment", v_align_name(old.align.v), v_align_name(new.align.v));
    }
    if old.align.indent != new.align.indent {
        push_change(out, "Indent", old.align.indent.to_string(), new.align.indent.to_string());
    }
    if old.align.rotation != new.align.rotation {
        push_change(out, "Text Rotation", rotation_text(old.align.rotation), rotation_text(new.align.rotation));
    }
}

fn push_border_changes(before: &Workbook, old: &Style, after: &Workbook, new: &Style, out: &mut Vec<StyleChange>) {
    let sides: [(&str, &str, BorderLine, BorderLine); 6] = [
        ("Border Left", "Border Left Color", old.borders.left, new.borders.left),
        ("Border Right", "Border Right Color", old.borders.right, new.borders.right),
        ("Border Top", "Border Top Color", old.borders.top, new.borders.top),
        ("Border Bottom", "Border Bottom Color", old.borders.bottom, new.borders.bottom),
        ("Diagonal Down", "Diagonal Down Color", old.borders.diag_down, new.borders.diag_down),
        ("Diagonal Up", "Diagonal Up Color", old.borders.diag_up, new.borders.diag_up),
    ];
    for (style_key, color_key, o, n) in sides {
        if o.style != n.style {
            push_change(out, style_key, border_style_name(o.style), border_style_name(n.style));
        } else {
            let a = o.color.hex(&before.theme).unwrap_or_else(|| "Automatic".to_string());
            let b = n.color.hex(&after.theme).unwrap_or_else(|| "Automatic".to_string());
            if a != b {
                push_change(out, color_key, a, b);
            }
        }
    }
}

fn push_fill_changes(old: &Style, new: &Style, out: &mut Vec<StyleChange>) {
    let shown = |p: PatternType| !matches!(p, PatternType::None | PatternType::Solid);
    if old.fill.pattern != new.fill.pattern && shown(old.fill.pattern) && shown(new.fill.pattern) {
        push_change(out, "Fill Pattern", format!("{:?}", old.fill.pattern), format!("{:?}", new.fill.pattern));
    }
}

/// Changed cells with the same `(style key, A, B)` on one sheet: one `format` op over their
/// bounding range, counted by cells.
struct FormatGroup {
    order: usize,
    key: &'static str,
    a: String,
    b: String,
    first: CellRef,
    bounds: RangeRef,
    count: u64,
}

#[derive(Default)]
struct FormatGroups {
    groups: Vec<FormatGroup>,
    index: HashMap<(&'static str, String, String), usize>,
}

impl FormatGroups {
    fn add(&mut self, at: CellRef, change: StyleChange) {
        match self.index.entry((change.key, change.a.clone(), change.b.clone())) {
            Entry::Occupied(e) => {
                let g = &mut self.groups[*e.get()];
                g.bounds = g.bounds.union(&RangeRef::cell(at));
                g.count += 1;
            }
            Entry::Vacant(e) => {
                let i = self.groups.len();
                e.insert(i);
                self.groups.push(FormatGroup {
                    order: style_order(change.key),
                    key: change.key,
                    a: change.a,
                    b: change.b,
                    first: at,
                    bounds: RangeRef::cell(at),
                    count: 1,
                });
            }
        }
    }

    /// The `format` ops: fixed style order first, then each key's groups by first cell row-major.
    /// `cellText` is the group's range's displayed text in the after snapshot.
    fn ops(&mut self, after: &Workbook, sh: &Sheet, active: &str) -> Vec<Json> {
        self.groups.sort_by_key(|g| (g.order, g.first));
        let sheet = sh.name.as_str();
        self.groups
            .iter()
            .map(|g| {
                let range = g.bounds.a1();
                let display = sheet_ref(active, sheet, &range);
                json!({
                    "item": "format", "op": "format", "sheet": sheet, "range": range,
                    "src": display, "dst": display, "count": g.count, "style": g.key, "A": g.a, "B": g.b,
                    "cellText": ranges_preview(after, sh, &[g.bounds]),
                })
            })
            .collect()
    }
}

/// Changed cells with the same old and new colour on one sheet: one `forecolor` or `backcolor` op
/// over their bounding range, counted by cells.
struct ColorGroup {
    a: Option<String>,
    b: Option<String>,
    first: CellRef,
    bounds: RangeRef,
    count: u64,
}

#[derive(Default)]
struct ColorGroups {
    groups: Vec<ColorGroup>,
    index: HashMap<(Option<String>, Option<String>), usize>,
}

impl ColorGroups {
    fn add(&mut self, at: CellRef, a: Option<String>, b: Option<String>) {
        match self.index.entry((a.clone(), b.clone())) {
            Entry::Occupied(e) => {
                let g = &mut self.groups[*e.get()];
                g.bounds = g.bounds.union(&RangeRef::cell(at));
                g.count += 1;
            }
            Entry::Vacant(e) => {
                let i = self.groups.len();
                e.insert(i);
                self.groups.push(ColorGroup { a, b, first: at, bounds: RangeRef::cell(at), count: 1 });
            }
        }
    }

    /// The colour ops (`item` is `forecolor` or `backcolor`), ordered by first cell row-major.
    /// `cellText` is the group's range's displayed text in the after snapshot.
    fn ops(&mut self, item: &'static str, after: &Workbook, sh: &Sheet, active: &str) -> Vec<Json> {
        self.groups.sort_by_key(|g| g.first);
        let sheet = sh.name.as_str();
        self.groups
            .iter()
            .map(|g| {
                let range = g.bounds.a1();
                let display = sheet_ref(active, sheet, &range);
                json!({
                    "item": item, "op": item, "sheet": sheet, "range": range,
                    "src": display, "dst": display, "count": g.count, "A": g.a, "B": g.b,
                    "cellText": ranges_preview(after, sh, &[g.bounds]),
                })
            })
            .collect()
    }
}

// ---------------------------------------------------------------- group label fallback

/// Recognises a group label whose step is a clear, mapping the diff's changed cells to one clear
/// op over their bounding range (an undo group's steps carry no hint).
fn labeled_ops(label: &str, ops: Vec<Json>, before: &Workbook, active: &str) -> Vec<Json> {
    match label {
        "Clear Contents" | "Delete" => clear_like(ops, false, before, active),
        "Clear All" => clear_like(ops, true, before, active),
        "Clear Formats" => clear_formats_like(ops, before, active),
        _ => ops,
    }
}

fn is_style_op(op: &Json) -> bool {
    matches!(op.get("op").and_then(Json::as_str), Some("format" | "forecolor" | "backcolor"))
}

/// Replaces the cleared cell ops (and, for Clear All, the style ops) of one sheet with a clear op
/// over their bounding range. Falls back to the diff ops when the step isn't a pure clear of one
/// sheet.
fn clear_like(ops: Vec<Json>, with_formats: bool, before: &Workbook, active: &str) -> Vec<Json> {
    let is_cell = |op: &Json| op.get("op").and_then(Json::as_str) == Some("cell");
    let covered = |op: &Json| is_cell(op) || (with_formats && is_style_op(op));
    let all_empty = ops.iter().filter(|op| is_cell(op)).all(|op| op["after"].get("kind").and_then(Json::as_str) == Some("empty"));
    if !all_empty || !ops.iter().any(is_cell) {
        return ops;
    }
    let Some(sheet) = ops.iter().find(|op| is_cell(op)).and_then(|op| op.get("sheet").and_then(Json::as_str)).map(str::to_string) else {
        return ops;
    };
    if !ops.iter().filter(|op| covered(op)).all(|op| op.get("sheet").and_then(Json::as_str) == Some(sheet.as_str())) {
        return ops;
    }
    let bounds = ops
        .iter()
        .filter(|op| covered(op))
        .map(|op| {
            if is_cell(op) {
                op.get("cell").and_then(Json::as_str).and_then(CellRef::parse).map(RangeRef::cell)
            } else {
                op.get("range").and_then(Json::as_str).and_then(RangeRef::parse)
            }
        })
        .collect::<Option<Vec<_>>>()
        .and_then(|ranges| ranges.into_iter().reduce(|a, b| a.union(&b)));
    let Some(bounds) = bounds else { return ops };
    let mut out = vec![clear_json(active, &sheet, bounds, &preview_named(before, &sheet, bounds))];
    out.extend(ops.into_iter().filter(|op| !covered(op)));
    out
}

/// Replaces a Clear Formats group's style ops with one clear op per sheet over their bounding
/// range; any other op is kept.
fn clear_formats_like(ops: Vec<Json>, before: &Workbook, active: &str) -> Vec<Json> {
    let mut bounds: Vec<(String, RangeRef)> = Vec::new();
    for op in ops.iter().filter(|op| is_style_op(op)) {
        let sheet = op.get("sheet").and_then(Json::as_str);
        let range = op.get("range").and_then(Json::as_str).and_then(RangeRef::parse);
        let (Some(sheet), Some(range)) = (sheet, range) else { return ops };
        match bounds.iter_mut().find(|(s, _)| s == sheet) {
            Some((_, r)) => *r = r.union(&range),
            None => bounds.push((sheet.to_string(), range)),
        }
    }
    let mut emitted: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for op in ops {
        if !is_style_op(&op) {
            out.push(op);
            continue;
        }
        let Some(sheet) = op.get("sheet").and_then(Json::as_str).map(str::to_string) else { continue };
        if emitted.contains(&sheet) {
            continue;
        }
        let Some((_, range)) = bounds.iter().find(|(s, _)| *s == sheet) else { continue };
        out.push(clear_json(active, &sheet, *range, &preview_named(before, &sheet, *range)));
        emitted.push(sheet);
    }
    out
}

/// `history.restore`: replace the active workbook with a recorded GridCraft JSON snapshot (from
/// `io::snapshot_bytes`), kept as one undoable history step. The window's path, saved baseline,
/// sheet identities, active sheet and selection stay where they are; the restored content becomes
/// dirty unless it equals the saved workbook. The UI checks the recorded document MD5 before
/// calling this; automation can pass any snapshot.
pub(crate) fn restore(s: &mut Session, p: &Json) -> crate::Result<Json> {
    let Some(encoded) = str_param(p, "snapshot") else {
        return Err(bad("history.restore", "missing `snapshot` (base64 of a recorded GridCraft JSON snapshot)"));
    };
    let Some(bytes) = crate::io::base64_decode(encoded) else {
        return Err(bad("history.restore", "`snapshot` is not valid base64"));
    };
    let (mut wb, warnings) = crate::io::open_bytes("Snapshot.json", &bytes)?;
    let index = s.active_index();
    let region = s.region();
    let (old_active, old_active_name, old_uids, mut selection, mut sheet_selections, source_dir, source_path) = {
        let old = s.docs.get(index).ok_or(EngineError::NoDocument)?;
        let active = old.wb.active_sheet();
        let active_name = old.wb.sheet(active).map(|sh| sh.name.clone());
        let uids: HashMap<String, SheetUid> = old.wb.sheets.iter().map(|sh| (sh.name.to_ascii_lowercase(), sh.uid)).collect();
        (
            active,
            active_name,
            uids,
            old.selection.clone(),
            old.sheet_selections.clone(),
            old.wb.source_dir.clone(),
            old.wb.source_path.clone(),
        )
    };
    let active = if old_active < wb.sheets.len() {
        old_active
    } else {
        old_active_name.as_deref().and_then(|name| wb.sheet_index(name)).unwrap_or_default()
    };
    for sh in &mut wb.sheets {
        if let Some(uid) = old_uids.get(&sh.name.to_ascii_lowercase()) {
            Arc::make_mut(sh).uid = *uid;
        }
    }
    wb.set_active_sheet(active);
    wb.region = region;
    wb.source_dir = source_dir;
    wb.source_path = source_path;
    if let Some(sh) = wb.sheet(active) {
        selection.expand_merges(sh);
    }
    sheet_selections.resize(wb.sheets.len(), crate::Selection::default());
    if let Some(slot) = sheet_selections.get_mut(active) {
        *slot = selection.clone();
    }
    let wb = Arc::new(wb);
    let d = s.doc_mut()?;
    d.wb = wb;
    d.selection = selection;
    d.sheet_selections = sheet_selections;
    d.touched = None;
    d.edits = None;
    d.calc.rebuild(&d.wb);
    Ok(json!({
        "sheets": d.wb.sheets.iter().map(|sh| sh.name.clone()).collect::<Vec<_>>(),
        "dirty": d.is_dirty(),
        "warnings": warnings,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gridcraft_model::{Color, Theme};

    fn session() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        s
    }

    fn history(s: &mut Session) -> Json {
        s.execute("history.steps", json!({})).unwrap()
    }

    fn step_ops(s: &mut Session, step: usize) -> Vec<Json> {
        history(s)["steps"][step]["ops"].as_array().cloned().unwrap_or_default()
    }

    /// A `format` op on the active sheet (no sheet prefix).
    fn format_op(sheet: &str, range: &str, style: &str, a: &str, b: &str, cell_text: &str) -> Json {
        json!({
            "item": "format", "op": "format", "sheet": sheet, "range": range,
            "src": range, "dst": range, "count": 1, "style": style, "A": a, "B": b, "cellText": cell_text,
        })
    }

    /// A `forecolor`/`backcolor` op on the active sheet (no sheet prefix).
    fn color_op(item: &str, sheet: &str, range: &str, count: u64, a: Option<&str>, b: Option<&str>, cell_text: &str) -> Json {
        json!({
            "item": item, "op": item, "sheet": sheet, "range": range,
            "src": range, "dst": range, "count": count, "A": a, "B": b, "cellText": cell_text,
        })
    }

    /// A `delete`/`clear` op on the active sheet (no sheet prefix).
    fn clear_op(sheet: &str, range: &str, cell_text: &str) -> Json {
        json!({
            "item": "delete", "op": "clear", "sheet": sheet, "range": range,
            "src": range, "dst": range, "cellText": cell_text,
        })
    }

    #[test]
    fn cell_edits_list_before_and_after_with_step_states() {
        let mut s = session();
        s.execute("cell.set", json!({"cell": "A1", "input": "abc"})).unwrap();
        s.execute("cell.set", json!({"cell": "A1", "input": "dddddasdf"})).unwrap();
        let h = history(&mut s);
        assert_eq!(h["position"], 2);
        assert_eq!(h["total"], 2);
        assert_eq!(h["grouping"], false);
        assert_eq!(h["activeSheet"], "Sheet1");
        let steps = h["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0], json!({"index": 0, "label": "Initial state", "state": "done", "ops": []}));
        assert_eq!(steps[1]["state"], "done");
        assert_eq!(
            steps[1]["ops"],
            json!([{
                "item": "modify", "op": "cell", "sheet": "Sheet1", "cell": "A1",
                "src": "A1", "dst": "A1", "A": "(empty)", "B": "abc", "cellText": "abc",
                "before": {"kind": "empty", "text": ""},
                "after": {"kind": "text", "text": "abc"}
            }])
        );
        assert_eq!(steps[2]["state"], "current");
        assert_eq!(
            steps[2]["ops"],
            json!([{
                "item": "modify", "op": "cell", "sheet": "Sheet1", "cell": "A1",
                "src": "A1", "dst": "A1", "A": "abc", "B": "dddddasdf", "cellText": "dddddasdf",
                "before": {"kind": "text", "text": "abc"},
                "after": {"kind": "text", "text": "dddddasdf"}
            }])
        );
        // Undoing moves the current marker back; the undone step is described the same way.
        s.execute("edit.undo", json!({})).unwrap();
        let h = history(&mut s);
        assert_eq!(h["position"], 1);
        assert_eq!(h["total"], 2);
        let steps = h["steps"].as_array().unwrap();
        assert_eq!(
            [steps[0]["state"].clone(), steps[1]["state"].clone(), steps[2]["state"].clone()],
            [json!("done"), json!("current"), json!("redo")]
        );
        assert_eq!(
            steps[2]["ops"],
            json!([{
                "item": "modify", "op": "cell", "sheet": "Sheet1", "cell": "A1",
                "src": "A1", "dst": "A1", "A": "abc", "B": "dddddasdf", "cellText": "dddddasdf",
                "before": {"kind": "text", "text": "abc"},
                "after": {"kind": "text", "text": "dddddasdf"}
            }])
        );
    }

    #[test]
    fn clear_contents_reports_the_cleared_range_once() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
        s.execute("edit.clearContents", json!({"range": "A1:B2"})).unwrap();
        assert_eq!(step_ops(&mut s, 1).len(), 4, "the four cells set");
        assert_eq!(step_ops(&mut s, 2), vec![clear_op("Sheet1", "A1:B2", "1 2 3 4")]);
    }

    #[test]
    fn paste_reports_its_source_and_whether_it_moved_the_cells() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:B3", "values": [[1, 2], [3, 4], [5, 6]]})).unwrap();
        s.execute("edit.copy", json!({"range": "A1:B3"})).unwrap();
        assert_eq!(s.execute("edit.paste", json!({"at": "D1"})).unwrap()["pasted"], "D1:E3");
        let ops = step_ops(&mut s, 2);
        assert_eq!(
            ops,
            vec![json!({
                "item": "copy", "op": "copy", "sheet": "Sheet1", "range": "D1:E3",
                "src": "A1:B3", "dst": "D1:E3",
                "fromSheet": "Sheet1", "fromRange": "A1:B3", "cut": false, "count": 6,
                "cellText": "1 2 3 4 5 6"
            })]
        );
        // A cut paste moves its source: still one op, now a cut with the source text preview.
        s.execute("edit.cut", json!({"range": "A1:B3"})).unwrap();
        assert_eq!(s.execute("edit.paste", json!({"at": "G1"})).unwrap()["pasted"], "G1:H3");
        let ops = step_ops(&mut s, 3);
        assert_eq!(
            ops,
            vec![json!({
                "item": "cut", "op": "cut", "sheet": "Sheet1", "range": "G1:H3",
                "src": "A1:B3", "dst": "G1:H3",
                "fromSheet": "Sheet1", "fromRange": "A1:B3", "cut": true, "count": 6,
                "cellText": "1 2 3 4 5 6"
            })]
        );
        assert!(ops.iter().all(|op| op["op"] != "cell"), "no per-cell ops for a cut paste: {ops:?}");
        assert!(s.execute("cell.get", json!({"cell": "A1"})).unwrap()["value"].is_null(), "the cut source is empty");
    }

    #[test]
    fn paste_reports_a_sheet_qualified_source_and_destination() {
        let mut s = session();
        s.execute("home.insertSheet", json!({"name": "Data"})).unwrap();
        s.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
        s.execute("edit.copy", json!({"range": "A1:B2"})).unwrap();
        // Paste from the other sheet while Sheet1 is active: the source is qualified, the
        // destination is not.
        s.execute("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
        s.execute("edit.paste", json!({"at": "D1"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 3),
            vec![json!({
                "item": "copy", "op": "copy", "sheet": "Sheet1", "range": "D1:E2",
                "src": "Data!A1:B2", "dst": "D1:E2",
                "fromSheet": "Data", "fromRange": "A1:B2", "cut": false, "count": 4,
                "cellText": "1 2 3 4"
            })]
        );
    }

    #[test]
    fn text_paste_reports_its_destination_without_a_source() {
        let mut s = session();
        s.execute("edit.paste", json!({"at": "C2", "text": "1\t2\n3\t4"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 1),
            vec![json!({
                "item": "paste", "op": "paste", "sheet": "Sheet1", "range": "C2:D3",
                "src": "", "dst": "C2:D3", "cut": false, "count": 4, "cellText": "1 2 3 4"
            })]
        );
    }

    #[test]
    fn text_paste_ignores_a_clipboard_it_did_not_use() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1", "values": [["keep"]]})).unwrap();
        s.execute("edit.copy", json!({"range": "A1"})).unwrap();
        // The text differs from the copied text, so Paste pastes the text, not the copied cell.
        s.execute("edit.paste", json!({"at": "C1", "text": "other"})).unwrap();
        let ops = step_ops(&mut s, 2);
        assert_eq!(
            ops,
            vec![json!({
                "item": "paste", "op": "paste", "sheet": "Sheet1", "range": "C1",
                "src": "", "dst": "C1", "cut": false, "count": 1, "cellText": "other"
            })]
        );
        assert!(ops[0].get("fromSheet").is_none() && ops[0].get("fromRange").is_none(), "{ops:?}");
    }

    #[test]
    fn moving_a_range_is_one_cut_op_with_source_and_destination() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
        s.execute("range.move", json!({"range": "A1:B2", "to": "D1", "overwrite": true})).unwrap();
        assert_eq!(
            step_ops(&mut s, 2),
            vec![json!({
                "item": "cut", "op": "cut", "sheet": "Sheet1", "range": "D1:E2",
                "src": "A1:B2", "dst": "D1:E2",
                "fromSheet": "Sheet1", "fromRange": "A1:B2", "cut": true, "count": 4,
                "cellText": "1 2 3 4"
            })]
        );
    }

    #[test]
    fn a_grouped_clear_falls_back_to_its_label_and_the_diff() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
        s.grouped("Clear Contents", |s| s.execute("edit.clearContents", json!({"range": "A1:B2"}))).unwrap();
        assert_eq!(step_ops(&mut s, 2), vec![clear_op("Sheet1", "A1:B2", "1 2 3 4")]);
    }

    #[test]
    fn grouped_clear_labels_become_clear_ops() {
        let mut s = session();
        s.execute("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
        s.execute("home.bold", json!({"range": "A1:B2"})).unwrap();
        s.grouped("Clear All", |s| s.execute("edit.clearAll", json!({"range": "A1:B2"}))).unwrap();
        assert_eq!(step_ops(&mut s, 3), vec![clear_op("Sheet1", "A1:B2", "x")]);
        s.execute("home.italic", json!({"range": "A1:B2"})).unwrap();
        s.grouped("Clear Formats", |s| s.execute("edit.clearFormats", json!({"range": "A1:B2"}))).unwrap();
        // A Clear Formats group changes no cell text, so its preview is empty.
        assert_eq!(step_ops(&mut s, 5), vec![clear_op("Sheet1", "A1:B2", "")]);
    }

    #[test]
    fn row_and_column_edits_report_the_lines_they_touched() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
        s.execute("home.deleteRows", json!({"rows": "1:1"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 2),
            vec![json!({
                "item": "delete", "op": "deleteRows", "sheet": "Sheet1", "range": "1:1",
                "src": "1:1", "dst": "1:1", "cellText": "1 2"
            })]
        );
        s.execute("home.deleteColumns", json!({"cols": "A:B"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 3),
            vec![json!({
                "item": "delete", "op": "deleteColumns", "sheet": "Sheet1", "range": "A:B",
                "src": "A:B", "dst": "A:B", "cellText": "3 4"
            })]
        );
        s.execute("home.insertRows", json!({"rows": "3:5"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 4),
            vec![json!({
                "item": "insert", "op": "insertRows", "sheet": "Sheet1", "range": "3:5",
                "src": "3:5", "dst": "3:5", "cellText": ""
            })]
        );
        s.execute("home.insertColumns", json!({"cols": "B:B", "count": 2})).unwrap();
        assert_eq!(
            step_ops(&mut s, 5),
            vec![json!({
                "item": "insert", "op": "insertColumns", "sheet": "Sheet1", "range": "B:C",
                "src": "B:C", "dst": "B:C", "cellText": ""
            })]
        );
    }

    #[test]
    fn references_are_sheet_qualified_outside_the_active_sheet() {
        let mut s = session();
        s.execute("home.insertSheet", json!({"name": "Data"})).unwrap();
        s.execute("home.insertSheet", json!({"name": "My Sheet"})).unwrap();
        s.execute("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
        s.execute("cell.set", json!({"sheet": "Data", "cell": "B1", "input": "x"})).unwrap();
        s.execute("cell.set", json!({"sheet": "My Sheet", "cell": "C1", "input": "y"})).unwrap();
        s.execute("home.deleteRows", json!({"sheet": "My Sheet", "rows": "2:3"})).unwrap();
        s.execute("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
        let h = history(&mut s);
        assert_eq!(h["activeSheet"], "Sheet1");
        let data = &h["steps"][3]["ops"][0];
        assert_eq!((data["sheet"].as_str(), data["src"].as_str(), data["dst"].as_str()), (Some("Data"), Some("Data!B1"), Some("Data!B1")));
        assert_eq!(data["cellText"], "x");
        let quoted = &h["steps"][4]["ops"][0];
        assert_eq!(
            (quoted["sheet"].as_str(), quoted["src"].as_str(), quoted["dst"].as_str()),
            (Some("My Sheet"), Some("'My Sheet'!C1"), Some("'My Sheet'!C1"))
        );
        assert_eq!(quoted["cellText"], "y");
        let deleted = &h["steps"][5]["ops"][0];
        assert_eq!((deleted["item"].as_str(), deleted["op"].as_str(), deleted["range"].as_str()), (Some("delete"), Some("deleteRows"), Some("2:3")));
        assert_eq!((deleted["src"].as_str(), deleted["dst"].as_str()), (Some("'My Sheet'!2:3"), Some("'My Sheet'!2:3")));
        assert_eq!(deleted["cellText"], "", "rows 2:3 held no cells");
        // The prefix follows the active sheet when the history is read: none for a sheet that is
        // active now, a prefix for the others.
        s.execute("sheet.activate", json!({"sheet": "Data"})).unwrap();
        let h = history(&mut s);
        assert_eq!(h["activeSheet"], "Data");
        assert_eq!(h["steps"][3]["ops"][0]["src"], "B1");
        assert_eq!(h["steps"][4]["ops"][0]["src"], "'My Sheet'!C1");
    }

    #[test]
    fn step_ops_and_hints_survive_undo_and_redo() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
        s.execute("edit.clearContents", json!({"range": "A1:B2"})).unwrap();
        let before = history(&mut s);
        let clear_ops = before["steps"][2]["ops"].clone();
        assert_eq!(clear_ops, json!([clear_op("Sheet1", "A1:B2", "1 2 3 4")]));
        s.execute("edit.undo", json!({})).unwrap();
        let undone = history(&mut s);
        assert_eq!(undone["position"], 1);
        assert_eq!(undone["steps"][2]["state"], "redo");
        assert_eq!(undone["steps"][2]["label"], before["steps"][2]["label"]);
        assert_eq!(undone["steps"][2]["ops"], clear_ops);
        s.execute("edit.redo", json!({})).unwrap();
        let redone = history(&mut s);
        assert_eq!(redone["position"], 2);
        assert_eq!(redone["steps"], before["steps"]);
        // Undo and redo several steps at once: each keeps its own hint and snapshot pair.
        s.execute("edit.undo", json!({"steps": 2})).unwrap();
        let all_undone = history(&mut s);
        assert_eq!(all_undone["position"], 0);
        assert_eq!(all_undone["steps"][0]["state"], "current");
        assert_eq!(all_undone["steps"][1]["state"], "redo");
        assert_eq!(all_undone["steps"][2]["state"], "redo");
        assert_eq!(all_undone["steps"][2]["ops"], clear_ops);
        assert_eq!(all_undone["steps"][1]["ops"].as_array().unwrap().len(), 4, "the setValues step still lists its cells");
        s.execute("edit.redo", json!({"steps": 2})).unwrap();
        assert_eq!(history(&mut s)["steps"], before["steps"]);
    }

    #[test]
    fn sheet_and_format_changes_are_described() {
        let mut s = session();
        s.execute("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
        s.execute("sheet.rename", json!({"name": "Data"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 2),
            vec![json!({
                "item": "rename", "op": "renameSheet", "from": "Sheet1", "to": "Data",
                "src": "Sheet1", "dst": "Data", "cellText": ""
            })]
        );
        s.execute("home.bold", json!({"range": "A1:B2"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 3),
            vec![json!({
                "item": "format", "op": "format", "sheet": "Data", "range": "A1:B2",
                "src": "A1:B2", "dst": "A1:B2", "count": 4, "style": "Bold", "A": "Off", "B": "On",
                "cellText": "x"
            })]
        );
        s.execute("home.insertSheet", json!({"name": "Notes"})).unwrap();
        let ops = step_ops(&mut s, 4);
        assert!(ops.contains(&json!({"item": "add", "op": "addSheet", "sheet": "Notes", "src": "Notes", "dst": "Notes", "cellText": ""})), "{ops:?}");
        s.execute("home.deleteSheet", json!({"sheet": "Notes"})).unwrap();
        let ops = step_ops(&mut s, 5);
        assert!(
            ops.contains(&json!({"item": "delete", "op": "deleteSheet", "sheet": "Notes", "src": "Notes", "dst": "Notes", "cellText": ""})),
            "{ops:?}"
        );
    }

    #[test]
    fn modify_ops_carry_display_text_and_content() {
        let mut s = session();
        s.execute("cell.set", json!({"cell": "A1", "input": "hello"})).unwrap();
        s.execute("cell.set", json!({"cell": "A1", "input": "42"})).unwrap();
        s.execute("cell.set", json!({"cell": "A2", "input": "TRUE"})).unwrap();
        s.execute("cell.set", json!({"cell": "A3", "input": "#N/A"})).unwrap();
        s.execute("cell.set", json!({"cell": "A4", "input": "=A1+1"})).unwrap();
        s.execute("python.set", json!({"cell": "A5", "code": "1+1"})).unwrap();
        // Text replaced by a number: the old and new values are the display strings.
        assert_eq!(
            step_ops(&mut s, 2),
            vec![json!({
                "item": "modify", "op": "cell", "sheet": "Sheet1", "cell": "A1",
                "src": "A1", "dst": "A1", "A": "hello", "B": "42", "cellText": "42",
                "before": {"kind": "text", "text": "hello"},
                "after": {"kind": "number", "text": "42"}
            })]
        );
        // Boolean, error, formula and Python display as the template shows them; `cellText` is the
        // cell's new displayed text (a formula's result, a Python cell's blocked marker).
        for (step, cell, shown, kind, preview) in [
            (3, "A2", "TRUE", "bool", "TRUE"),
            (4, "A3", "#N/A", "error", "#N/A"),
            (5, "A4", "=A1+1", "formula", "43"),
            (6, "A5", "1+1", "python", "#BLOCKED!"),
        ] {
            let ops = step_ops(&mut s, step);
            assert_eq!(ops.len(), 1, "{cell}: {ops:?}");
            let op = &ops[0];
            assert_eq!((op["item"].as_str(), op["op"].as_str()), (Some("modify"), Some("cell")), "{cell}");
            assert_eq!(op["cell"], cell);
            assert_eq!((op["src"].as_str(), op["dst"].as_str()), (Some(cell), Some(cell)), "{cell}");
            assert_eq!(op["A"], "(empty)", "{cell}");
            assert_eq!(op["B"], shown, "{cell}");
            assert_eq!(op["cellText"], preview, "{cell}");
            assert_eq!(op["after"]["kind"], kind, "{cell}");
            assert_eq!(op["before"], json!({"kind": "empty", "text": ""}), "{cell}");
        }
        // The formula keeps its cached result beside the display text.
        assert_eq!(step_ops(&mut s, 5)[0]["after"], json!({"kind": "formula", "text": "=A1+1", "result": "43"}));
    }

    #[test]
    fn recalculated_formula_results_are_not_content_changes() {
        let mut s = session();
        s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
        s.execute("cell.set", json!({"cell": "B1", "input": "=A1+1"})).unwrap();
        s.execute("cell.set", json!({"cell": "A1", "input": "5"})).unwrap();
        // B1's cached result changed from 2 to 6, but its formula did not: only A1 is listed.
        assert_eq!(
            step_ops(&mut s, 3),
            vec![json!({
                "item": "modify", "op": "cell", "sheet": "Sheet1", "cell": "A1",
                "src": "A1", "dst": "A1", "A": "1", "B": "5", "cellText": "5",
                "before": {"kind": "number", "text": "1"},
                "after": {"kind": "number", "text": "5"}
            })]
        );
        // A formula text change lists both texts and their cached results.
        s.execute("cell.set", json!({"cell": "B1", "input": "=A1+2"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 4),
            vec![json!({
                "item": "modify", "op": "cell", "sheet": "Sheet1", "cell": "B1",
                "src": "B1", "dst": "B1", "A": "=A1+1", "B": "=A1+2", "cellText": "7",
                "before": {"kind": "formula", "text": "=A1+1", "result": "6"},
                "after": {"kind": "formula", "text": "=A1+2", "result": "7"}
            })]
        );
    }

    #[test]
    fn long_cell_text_is_capped_with_an_ellipsis() {
        let mut s = session();
        let long = "x".repeat(500);
        s.execute("cell.set", json!({"cell": "A1", "input": long})).unwrap();
        let ops = step_ops(&mut s, 1);
        let op = &ops[0];
        let text = op["after"]["text"].as_str().unwrap();
        assert!(text.ends_with('…'), "{text}");
        assert_eq!(text.chars().count(), MAX_TEXT + 1);
        assert_eq!(op["A"], "(empty)");
        assert_eq!(op["B"], op["after"]["text"], "the display string is capped the same way");
        assert_eq!(op["B"].as_str().unwrap().chars().count(), MAX_TEXT + 1);
        // `cellText` is the displayed text, capped at its own limit without an ellipsis.
        let preview = op["cellText"].as_str().unwrap();
        assert_eq!(preview.chars().count(), MAX_CELL_TEXT);
        assert!(preview.chars().all(|c| c == 'x'), "{preview}");
    }

    #[test]
    fn format_ops_itemise_font_properties() {
        let mut s = session();
        s.execute("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
        s.execute("home.fontSize", json!({"range": "A1", "size": 10.5})).unwrap();
        s.execute("home.fontSize", json!({"range": "A1", "size": 19})).unwrap();
        s.execute("home.fontName", json!({"range": "A1", "name": "宋体"})).unwrap();
        s.execute("home.bold", json!({"range": "A1"})).unwrap();
        s.execute("home.italic", json!({"range": "A1"})).unwrap();
        s.execute("home.strikethrough", json!({"range": "A1"})).unwrap();
        s.execute("home.underline", json!({"range": "A1", "style": "double"})).unwrap();
        s.execute("home.superscript", json!({"range": "A1"})).unwrap();
        s.execute("home.wrapText", json!({"range": "A1"})).unwrap();
        s.execute("home.shrinkToFit", json!({"range": "A1"})).unwrap();
        assert_eq!(step_ops(&mut s, 2), vec![format_op("Sheet1", "A1", "Font Size", "11pt", "10.5pt", "x")]);
        assert_eq!(step_ops(&mut s, 3), vec![format_op("Sheet1", "A1", "Font Size", "10.5pt", "19pt", "x")]);
        assert_eq!(step_ops(&mut s, 4), vec![format_op("Sheet1", "A1", "Font", "Calibri", "宋体", "x")]);
        assert_eq!(step_ops(&mut s, 5), vec![format_op("Sheet1", "A1", "Bold", "Off", "On", "x")]);
        assert_eq!(step_ops(&mut s, 6), vec![format_op("Sheet1", "A1", "Italic", "Off", "On", "x")]);
        assert_eq!(step_ops(&mut s, 7), vec![format_op("Sheet1", "A1", "Strikethrough", "Off", "On", "x")]);
        assert_eq!(step_ops(&mut s, 8), vec![format_op("Sheet1", "A1", "Underline", "None", "Double", "x")]);
        assert_eq!(step_ops(&mut s, 9), vec![format_op("Sheet1", "A1", "Font Position", "Baseline", "Superscript", "x")]);
        assert_eq!(step_ops(&mut s, 10), vec![format_op("Sheet1", "A1", "Wrap Text", "Off", "On", "x")]);
        assert_eq!(step_ops(&mut s, 11), vec![format_op("Sheet1", "A1", "Shrink to Fit", "Off", "On", "x")]);
    }

    #[test]
    fn format_ops_itemise_alignment_and_number_format() {
        let mut s = session();
        s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
        s.execute("home.alignLeft", json!({"range": "A1"})).unwrap();
        s.execute("home.alignMiddle", json!({"range": "A1"})).unwrap();
        s.execute("home.increaseIndent", json!({"range": "A1"})).unwrap();
        s.execute("home.orientation", json!({"range": "A1", "angle": 90})).unwrap();
        s.execute("home.orientation", json!({"range": "A1", "angle": "vertical"})).unwrap();
        s.execute("home.numberFormat", json!({"range": "A1", "code": "0.00"})).unwrap();
        assert_eq!(step_ops(&mut s, 2), vec![format_op("Sheet1", "A1", "Horizontal Alignment", "General", "Left", "1")]);
        assert_eq!(step_ops(&mut s, 3), vec![format_op("Sheet1", "A1", "Vertical Alignment", "Bottom", "Center", "1")]);
        assert_eq!(step_ops(&mut s, 4), vec![format_op("Sheet1", "A1", "Indent", "0", "1", "1")]);
        assert_eq!(step_ops(&mut s, 5), vec![format_op("Sheet1", "A1", "Text Rotation", "0°", "90°", "1")]);
        assert_eq!(step_ops(&mut s, 6), vec![format_op("Sheet1", "A1", "Text Rotation", "90°", "Vertical", "1")]);
        // The number format is applied before reading the preview: 1 shows as 1.00.
        assert_eq!(step_ops(&mut s, 7), vec![format_op("Sheet1", "A1", "Number Format", "General", "0.00", "1.00")]);
    }

    #[test]
    fn format_ops_itemise_borders_and_fill_pattern() {
        let mut s = session();
        s.execute("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
        s.execute("home.borders", json!({"range": "A1", "preset": "bottom", "style": "thin"})).unwrap();
        s.execute("home.formatCells", json!({"range": "A1", "style": {"borders": {"bottom": {"style": "Thin", "color": {"Rgb": 0xFF0000}}}}}))
            .unwrap();
        s.execute("home.formatCells", json!({"range": "A1", "style": {"borders": {"bottom": {"style": "Medium"}}}})).unwrap();
        s.execute("home.borders", json!({"range": "A1", "preset": "diagonalUp", "style": "dotted"})).unwrap();
        s.execute(
            "home.formatCells",
            json!({"range": "A1", "style": {"fill": {"pattern": "Gray125", "fg": {"Rgb": 0x00FF00}, "bg": {"Rgb": 0x0000FF}}}}),
        )
        .unwrap();
        s.execute("home.formatCells", json!({"range": "A1", "style": {"fill": {"pattern": "Gray50"}}})).unwrap();
        assert_eq!(step_ops(&mut s, 2), vec![format_op("Sheet1", "A1", "Border Bottom", "None", "Thin", "x")]);
        // A changed border colour with the same style is its own item.
        assert_eq!(step_ops(&mut s, 3), vec![format_op("Sheet1", "A1", "Border Bottom Color", "Automatic", "#FF0000", "x")]);
        assert_eq!(step_ops(&mut s, 4), vec![format_op("Sheet1", "A1", "Border Bottom", "Thin", "Medium", "x")]);
        assert_eq!(step_ops(&mut s, 5), vec![format_op("Sheet1", "A1", "Diagonal Up", "None", "Dotted", "x")]);
        // A pattern from or to None/Solid is not itemised; the step still exists with no ops.
        assert_eq!(step_ops(&mut s, 6), Vec::<Json>::new());
        assert_eq!(step_ops(&mut s, 7), vec![format_op("Sheet1", "A1", "Fill Pattern", "Gray125", "Gray50", "x")]);
    }

    #[test]
    fn forecolor_ops_group_by_resolved_colour() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
        s.execute("home.fontColor", json!({"range": "A1:A2", "color": "#C00000"})).unwrap();
        assert_eq!(step_ops(&mut s, 2), vec![color_op("forecolor", "Sheet1", "A1:A2", 2, None, Some("#C00000"), "1 3")]);
        // Different old colours stay separate groups, ordered by their first cell.
        s.execute("home.fontColor", json!({"range": "A1:B1", "color": "#0000FF"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 3),
            vec![
                color_op("forecolor", "Sheet1", "A1", 1, Some("#C00000"), Some("#0000FF"), "1"),
                color_op("forecolor", "Sheet1", "B1", 1, None, Some("#0000FF"), "2"),
            ]
        );
        // A theme colour resolves against the workbook theme.
        s.execute("home.fontColor", json!({"range": "B2", "color": {"theme": 4, "tint": -0.25}})).unwrap();
        let expected = Color::Theme(4, -250).hex(&Theme::default()).unwrap();
        assert_eq!(step_ops(&mut s, 4), vec![color_op("forecolor", "Sheet1", "B2", 1, None, Some(expected.as_str()), "4")]);
    }

    #[test]
    fn backcolor_ops_group_solid_fills_and_clear_fills() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
        s.execute("home.fillColor", json!({"range": "A1:B2", "color": "#FFFF00"})).unwrap();
        assert_eq!(step_ops(&mut s, 2), vec![color_op("backcolor", "Sheet1", "A1:B2", 4, None, Some("#FFFF00"), "1 2 3 4")]);
        s.execute("home.fillColor", json!({"range": "A1", "color": "#00FF00"})).unwrap();
        assert_eq!(step_ops(&mut s, 3), vec![color_op("backcolor", "Sheet1", "A1", 1, Some("#FFFF00"), Some("#00FF00"), "1")]);
        // Clearing the fills keeps the two old colours apart; the three yellow cells bound to A1:B2.
        s.execute("home.fillColor", json!({"range": "A1:B2", "color": "none"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 4),
            vec![
                color_op("backcolor", "Sheet1", "A1", 1, Some("#00FF00"), None, "1"),
                color_op("backcolor", "Sheet1", "A1:B2", 3, Some("#FFFF00"), None, "1 2 3 4"),
            ]
        );
    }

    #[test]
    fn a_cell_entry_with_a_line_break_lists_its_content_and_style_changes() {
        let mut s = session();
        // Typing a line break also turns Wrap Text on: one cell, both a content and a style change.
        s.execute("cell.set", json!({"cell": "A1", "input": "a\nb"})).unwrap();
        let ops = step_ops(&mut s, 1);
        assert_eq!(ops.len(), 2, "{ops:?}");
        assert_eq!(ops[0]["item"], "modify");
        assert_eq!(ops[0]["A"], "(empty)");
        assert_eq!(ops[0]["B"], "a\nb");
        assert_eq!(ops[0]["cellText"], "a b", "the preview turns the line break into a space");
        assert_eq!(ops[0]["before"]["kind"], "empty");
        assert_eq!(ops[0]["after"]["kind"], "text");
        assert_eq!(ops[1], format_op("Sheet1", "A1", "Wrap Text", "Off", "On", "a b"));
    }

    #[test]
    fn a_grouped_step_lists_modify_and_format_ops_for_the_same_cell() {
        let mut s = session();
        s.grouped("Edit", |s| {
            s.execute("cell.set", json!({"cell": "A1", "input": "x"}))?;
            s.execute("home.bold", json!({"range": "A1"}))
        })
        .unwrap();
        assert_eq!(
            step_ops(&mut s, 1),
            vec![
                json!({
                    "item": "modify", "op": "cell", "sheet": "Sheet1", "cell": "A1",
                    "src": "A1", "dst": "A1", "A": "(empty)", "B": "x", "cellText": "x",
                    "before": {"kind": "empty", "text": ""},
                    "after": {"kind": "text", "text": "x"}
                }),
                format_op("Sheet1", "A1", "Bold", "Off", "On", "x"),
            ]
        );
    }

    #[test]
    fn copy_and_cut_preview_the_source_text() {
        let mut s = session();
        s.execute("cell.set", json!({"cell": "A1", "input": "alpha"})).unwrap();
        s.execute("cell.set", json!({"cell": "B2", "input": "beta"})).unwrap();
        s.execute("edit.copy", json!({"range": "A1:B2"})).unwrap();
        s.execute("edit.paste", json!({"at": "D4"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 3),
            vec![json!({
                "item": "copy", "op": "copy", "sheet": "Sheet1", "range": "D4:E5",
                "src": "A1:B2", "dst": "D4:E5",
                "fromSheet": "Sheet1", "fromRange": "A1:B2", "cut": false, "count": 4,
                "cellText": "alpha beta"
            })]
        );
        // A cut paste previews the source too: both ops are the one cut op.
        s.execute("edit.cut", json!({"range": "A1:B2"})).unwrap();
        s.execute("edit.paste", json!({"at": "F6"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 4),
            vec![json!({
                "item": "cut", "op": "cut", "sheet": "Sheet1", "range": "F6:G7",
                "src": "A1:B2", "dst": "F6:G7",
                "fromSheet": "Sheet1", "fromRange": "A1:B2", "cut": true, "count": 4,
                "cellText": "alpha beta"
            })]
        );
    }

    #[test]
    fn a_copy_from_another_document_previews_the_destination() {
        let mut s = session();
        s.execute("cell.set", json!({"cell": "A1", "input": "hello"})).unwrap();
        // The source sheet's name is not in the destination document, so the source range has no
        // snapshot to read there (a same-named sheet would be the destination's own).
        s.execute("sheet.rename", json!({"name": "SourceData"})).unwrap();
        s.execute("edit.copy", json!({"range": "A1"})).unwrap();
        s.new_workbook();
        s.execute("edit.paste", json!({"at": "D4"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 1),
            vec![json!({
                "item": "copy", "op": "copy", "sheet": "Sheet1", "range": "D4",
                "src": "SourceData!A1", "dst": "D4",
                "fromSheet": "SourceData", "fromRange": "A1", "cut": false, "count": 1,
                "cellText": "hello"
            })]
        );
    }

    #[test]
    fn delete_rows_previews_only_the_deleted_cells() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A10:B11", "values": [["ten", 10], ["eleven", 11]]})).unwrap();
        s.execute("home.deleteRows", json!({"rows": "10:10"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 2),
            vec![json!({
                "item": "delete", "op": "deleteRows", "sheet": "Sheet1", "range": "10:10",
                "src": "10:10", "dst": "10:10", "cellText": "ten 10"
            })]
        );
        // Only the deleted row is in the preview; the row below is still there, shifted up.
        assert_eq!(s.execute("cell.get", json!({"cell": "A10"})).unwrap()["value"], "eleven");
    }

    #[test]
    fn a_whole_column_move_previews_the_used_cells() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:B3", "values": [["a", 1], ["b", 2], ["c", 3]]})).unwrap();
        s.execute("range.move", json!({"range": "A:A", "to": "D1", "overwrite": true})).unwrap();
        assert_eq!(
            step_ops(&mut s, 2),
            vec![json!({
                "item": "cut", "op": "cut", "sheet": "Sheet1", "range": "D:D",
                "src": "A:A", "dst": "D:D",
                "fromSheet": "Sheet1", "fromRange": "A:A", "cut": true,
                "cellText": "a b c"
            })]
        );
    }

    #[test]
    fn cell_text_turns_tabs_and_line_breaks_into_spaces_and_caps() {
        let mut s = session();
        // Tabs and line breaks inside one cell read as single spaces beside the next cell's text.
        s.execute("cell.set", json!({"cell": "A1", "input": "one\ttwo\nthree"})).unwrap();
        s.execute("cell.set", json!({"cell": "B1", "input": "four"})).unwrap();
        s.execute("edit.copy", json!({"range": "A1:B1"})).unwrap();
        s.execute("edit.paste", json!({"at": "A3"})).unwrap();
        assert_eq!(step_ops(&mut s, 3)[0]["cellText"], "one two three four");
        // A long text is cut to the preview cap, without an ellipsis.
        let mut t = session();
        t.execute("cell.set", json!({"cell": "A1", "input": "y".repeat(300)})).unwrap();
        t.execute("edit.copy", json!({"range": "A1"})).unwrap();
        t.execute("edit.paste", json!({"at": "B1"})).unwrap();
        let copy = step_ops(&mut t, 2);
        let preview = copy[0]["cellText"].as_str().unwrap();
        assert_eq!(preview.chars().count(), MAX_CELL_TEXT);
        assert!(preview.chars().all(|c| c == 'y'), "{preview}");
    }

    #[test]
    fn a_multi_area_column_delete_previews_in_row_major_order() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:C2", "values": [["a1", "b1", "c1"], ["a2", "b2", "c2"]]})).unwrap();
        s.execute("home.deleteColumns", json!({"cols": "A:A,C:C"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 2),
            vec![json!({
                "item": "delete", "op": "deleteColumns", "sheet": "Sheet1", "range": "A:A,C:C",
                "src": "A:A,C:C", "dst": "A:A,C:C", "cellText": "a1 c1 a2 c2"
            })]
        );
    }

    #[test]
    fn history_steps_leaves_history_and_history_list_alone() {
        let mut s = session();
        s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
        let list = s.execute("history.list", json!({})).unwrap();
        let steps = history(&mut s);
        assert_eq!(steps["position"], 1);
        assert_eq!(s.execute("history.list", json!({})).unwrap(), list);
        assert!(s.execute("history.steps", json!([1, 2])).is_ok(), "a query accepts any params");
    }

    #[test]
    fn snapshot_md5_survives_save_and_restore_is_one_undoable_step() {
        let dir = std::env::temp_dir().join(format!("gridcraft-history-snapshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("book.xlsx");
        let mut s = Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "A1", "input": "v1"})).unwrap();
        s.execute("range.setValues", json!({"range": "B1", "values": [["x", 2.5, "=A1&\"!\""]]})).unwrap();
        s.execute("home.bold", json!({"range": "A1:B1", "on": true})).unwrap();
        let wb = s.doc().unwrap().wb.clone();
        let bytes = crate::io::snapshot_bytes(&wb).unwrap();
        let md5 = crate::io::md5_hex(&bytes);
        assert_eq!(md5.len(), 32, "MD5 is 32 lowercase hex characters");
        assert_eq!(md5, crate::io::snapshot_md5(&wb).unwrap());

        // Saving to xlsx and reopening the file gives the same recorded document MD5.
        s.execute("file.saveAs", json!({"path": path.to_str().unwrap()})).unwrap();
        let mut s2 = Session::new();
        s2.execute("file.open", json!({"path": path.to_str().unwrap()})).unwrap();
        let reopened = s2.doc().unwrap().wb.clone();
        assert_eq!(md5, crate::io::snapshot_md5(&reopened).unwrap(), "xlsx save + reopen keeps the canonical document MD5");

        // Restoring the snapshot is one undoable step and keeps the file/path/title.
        s2.execute("cell.set", json!({"cell": "A1", "input": "changed"})).unwrap();
        let b64 = crate::io::base64_encode(&bytes);
        let r = s2.execute("history.restore", json!({"snapshot": b64})).unwrap();
        assert_eq!(r["sheets"], json!(["Sheet1"]));
        assert_eq!(r["dirty"], true, "the restored state differs from the saved file");
        let a1 = |s: &Session| match s.doc().unwrap().wb.sheet(0).unwrap().value(CellRef::parse("A1").unwrap()) {
            Value::Text(t) => t.to_string(),
            other => panic!("A1 is {other:?}"),
        };
        assert_eq!(a1(&s2), "v1");
        assert_eq!(s2.doc().unwrap().path.as_deref(), Some(path.to_str().unwrap()));
        assert_eq!(s2.doc().unwrap().undo.len(), 2, "the restore is a history step after the edit");
        assert_eq!(s2.doc().unwrap().redo.len(), 0);
        s2.execute("edit.undo", json!({})).unwrap();
        assert_eq!(a1(&s2), "changed", "Undo returns to the state before the rollback");
        s2.execute("edit.redo", json!({})).unwrap();
        assert_eq!(a1(&s2), "v1", "Redo restores the recorded state again");

        // Malformed requests are refused without changing the workbook.
        assert!(s2.execute("history.restore", json!({})).is_err());
        assert!(s2.execute("history.restore", json!({"snapshot": "not base64!!"})).is_err());
        assert_eq!(a1(&s2), "v1");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
