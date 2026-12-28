//! `history.steps`: the active document's undo/redo steps in chronological order with what each
//! step changed. A step's command hint (what the command was asked to do and returned) describes
//! range edits directly (a paste's source, a clear's range, the lines a row/column edit touched);
//! anything else is read from the two workbook snapshots the step sits between.

use gridcraft_core::{CellRef, MAX_COLS, MAX_ROWS, RangeRef, Value, split_areas, split_sheet};
use gridcraft_model::{Cell, Workbook};
use serde_json::{Value as Json, json};

use super::{parse_lines, u32_param};
use crate::{DocState, HistoryHint, Session};

/// Longest cell text kept in an op's before/after; longer text ends in an ellipsis.
const MAX_TEXT: usize = 200;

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
    let mut steps = Vec::with_capacity(total + 1);
    steps.push(json!({"index": 0, "label": "Initial state", "state": base_state, "ops": []}));
    for i in 1..=total {
        let entry = if i <= position { &d.undo[i - 1] } else { &d.redo[total - i] };
        let ops = step_ops(snapshot(i - 1), snapshot(i), &entry.label, entry.hint.as_ref());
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
        "activeSheet": d.wb.active().map(|sh| sh.name.clone()).unwrap_or_default(),
        "steps": steps,
    })
}

fn step_ops(before: &Workbook, after: &Workbook, label: &str, hint: Option<&HistoryHint>) -> Vec<Json> {
    if let Some(hint) = hint
        && let Some(ops) = hinted_ops(before, hint)
    {
        return ops;
    }
    let ops = diff_ops(before, after);
    // Group steps carry no hint: recognise a group's own label for the edits it describes.
    if hint.is_none() { labeled_ops(label, ops) } else { ops }
}

// ---------------------------------------------------------------- hint-driven ops

fn hinted_ops(before: &Workbook, h: &HistoryHint) -> Option<Vec<Json>> {
    match h.command.as_str() {
        "home.deleteRows" => line_op(before, h, true, false).map(|op| vec![op]),
        "home.deleteColumns" => line_op(before, h, false, false).map(|op| vec![op]),
        "home.insertRows" => line_op(before, h, true, true).map(|op| vec![op]),
        "home.insertColumns" => line_op(before, h, false, true).map(|op| vec![op]),
        "edit.clearContents" | "edit.clearAll" | "edit.clearFormats" | "edit.clearComments" | "edit.clearHyperlinks" => {
            clear_op(before, h).map(|op| vec![op])
        }
        "edit.paste" => paste_ops(before, h),
        "range.move" => move_ops(before, h),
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

fn line_op(before: &Workbook, h: &HistoryHint, rows: bool, insert: bool) -> Option<Json> {
    let p = &h.params;
    let sheet = sheet_index(before, p)?;
    let name = &before.sheet(sheet)?.name;
    let key = if rows { "rows" } else { "cols" };
    let lines = p.get(key).and_then(Json::as_str).or_else(|| p.get("range").and_then(Json::as_str));
    let count = u32_param(p, "count");
    let (op, range) = if insert {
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
        (op, if rows { RangeRef::rows(at, last) } else { RangeRef::cols(at, last) }.a1())
    } else {
        let op = if rows { "deleteRows" } else { "deleteColumns" };
        (op, deleted_lines(lines, &h.selection, rows, count)?)
    };
    Some(json!({"op": op, "sheet": name, "range": range}))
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

fn clear_op(before: &Workbook, h: &HistoryHint) -> Option<Json> {
    let p = &h.params;
    let sheet = sheet_index(before, p)?;
    let name = &before.sheet(sheet)?.name;
    // `cmd::target_ranges` reads `range`/`cell` without the sheet prefix, else the selection; this
    // op names the first area.
    let body = match p.get("range").and_then(Json::as_str).or_else(|| p.get("cell").and_then(Json::as_str)) {
        Some(t) => split_sheet(t).1,
        None => h.selection.as_str(),
    };
    let first = split_areas(body).into_iter().next()?;
    let range = RangeRef::parse(first.trim())?;
    Some(json!({"op": "clear", "sheet": name, "range": range.a1()}))
}

fn paste_ops(before: &Workbook, h: &HistoryHint) -> Option<Vec<Json>> {
    let p = &h.params;
    let sheet = sheet_index(before, p)?;
    let name = &before.sheet(sheet)?.name;
    let pasted = h.result.get("pasted").and_then(Json::as_str);
    let dest_text = match pasted {
        Some(t) => t.to_string(),
        // A text paste answers `{rows, cols}`.
        None => text_paste_dest(p, &h.selection, &h.result)?,
    };
    let dest = RangeRef::parse(split_areas(&dest_text).into_iter().next()?.trim())?;
    // Source fields: the clipboard when the command began, or the cut's own origin. A text paste
    // (which answers `{rows, cols}` and ignores the clipboard) omits them.
    let (mut from_sheet, mut from_range, mut cut) = match (pasted, &h.clipboard) {
        (Some(_), Some((s, r, c))) => (Some(s.clone()), Some(r.clone()), *c),
        _ => (None, None, false),
    };
    if pasted.is_some()
        && let Some((idx, range)) = &h.cut
        && let Some(sh) = before.sheet(*idx)
    {
        from_sheet = Some(sh.name.clone());
        from_range = Some(range.clone());
        cut = true;
    }
    let count = paste_count(dest, from_range.as_deref().and_then(RangeRef::parse));
    let mut op = json!({"op": "paste", "sheet": name, "range": dest.a1(), "cut": cut});
    if let Some(s) = from_sheet {
        op["fromSheet"] = Json::String(s);
    }
    if let Some(r) = from_range {
        op["fromRange"] = Json::String(r);
    }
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

fn move_ops(before: &Workbook, h: &HistoryHint) -> Option<Vec<Json>> {
    let p = &h.params;
    let sheet = sheet_index(before, p)?;
    let name = &before.sheet(sheet)?.name;
    let src = match p.get("range").and_then(Json::as_str) {
        Some(t) => RangeRef::parse(split_sheet(t).1)?,
        None => area(&h.selection, false)?,
    };
    let dest_text = h.result.get("pasted").and_then(Json::as_str)?;
    let dest = RangeRef::parse(split_areas(dest_text).into_iter().next()?.trim())?;
    let count = paste_count(dest, Some(src));
    let mut paste = json!({"op": "paste", "sheet": name, "range": dest.a1(), "fromSheet": name, "fromRange": src.a1(), "cut": true});
    if let Some(n) = count {
        paste["count"] = json!(n);
    }
    Some(vec![json!({"op": "cut", "sheet": name, "range": src.a1()}), paste])
}

// ---------------------------------------------------------------- snapshot diff

/// The ops read from the snapshots: sheet renames/adds/removes and cell content and format changes.
fn diff_ops(before: &Workbook, after: &Workbook) -> Vec<Json> {
    let (pairs, added, removed) = pair_sheets(before, after);
    let mut ops = Vec::new();
    for (bi, ai) in pairs {
        let (Some(b), Some(a)) = (before.sheet(bi), after.sheet(ai)) else { continue };
        if b.name != a.name {
            ops.push(json!({"op": "renameSheet", "from": b.name, "to": a.name}));
        }
        if std::ptr::eq(b, a) {
            continue;
        }
        let mut positions = b.cells.diff(&a.cells);
        positions.sort_unstable();
        let mut cells = Vec::new();
        let mut formats = Vec::new();
        for c in positions {
            let (cb, ca) = (content(b.cell(c)), content(a.cell(c)));
            if !same_content(&cb, &ca) {
                cells.push(json!({
                    "op": "cell",
                    "sheet": a.name,
                    "cell": c.a1(),
                    "before": content_json(&cb),
                    "after": content_json(&ca),
                }));
            } else if style(b.cell(c)) != style(a.cell(c)) {
                formats.push(c);
            }
        }
        ops.append(&mut cells);
        if !formats.is_empty()
            && let Some(range) = bounding(&formats)
        {
            ops.push(json!({"op": "format", "sheet": a.name, "range": range.a1(), "count": formats.len()}));
        }
    }
    for &ai in &added {
        if let Some(sh) = after.sheet(ai) {
            ops.push(json!({"op": "addSheet", "sheet": sh.name}));
        }
    }
    for &bi in &removed {
        if let Some(sh) = before.sheet(bi) {
            ops.push(json!({"op": "deleteSheet", "sheet": sh.name}));
        }
    }
    ops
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

fn bounding(cells: &[CellRef]) -> Option<RangeRef> {
    cells.iter().copied().map(RangeRef::cell).reduce(|a, b| a.union(&b))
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

// ---------------------------------------------------------------- group label fallback

/// Recognises a group label whose step is a clear, mapping the diff's changed cells to one clear
/// op over their bounding range (an undo group's steps carry no hint).
fn labeled_ops(label: &str, ops: Vec<Json>) -> Vec<Json> {
    match label {
        "Clear Contents" | "Delete" => clear_like(ops, false),
        "Clear All" => clear_like(ops, true),
        "Clear Formats" => ops
            .into_iter()
            .map(|op| {
                if op.get("op").and_then(Json::as_str) == Some("format") {
                    json!({
                        "op": "clear",
                        "sheet": op.get("sheet").cloned().unwrap_or(Json::Null),
                        "range": op.get("range").cloned().unwrap_or(Json::Null),
                    })
                } else {
                    op
                }
            })
            .collect(),
        _ => ops,
    }
}

/// Replaces the cleared cell ops (and, for Clear All, the format ops) of one sheet with a clear op
/// over their bounding range. Falls back to the diff ops when the step isn't a pure clear of one
/// sheet.
fn clear_like(ops: Vec<Json>, with_formats: bool) -> Vec<Json> {
    let is_cell = |op: &Json| op.get("op").and_then(Json::as_str) == Some("cell");
    let is_format = |op: &Json| op.get("op").and_then(Json::as_str) == Some("format");
    let all_empty = ops.iter().filter(|op| is_cell(op)).all(|op| op["after"].get("kind").and_then(Json::as_str) == Some("empty"));
    if !all_empty || !ops.iter().any(is_cell) {
        return ops;
    }
    let Some(sheet) = ops.iter().find(|op| is_cell(op)).and_then(|op| op.get("sheet").and_then(Json::as_str)).map(str::to_string) else {
        return ops;
    };
    let covered = |op: &Json| is_cell(op) || (with_formats && is_format(op));
    if !ops.iter().filter(|op| covered(op)).all(|op| op.get("sheet").and_then(Json::as_str) == Some(sheet.as_str())) {
        return ops;
    }
    let bounds = ops
        .iter()
        .filter(|op| covered(op))
        .filter_map(|op| {
            if is_cell(op) {
                op.get("cell").and_then(Json::as_str).and_then(CellRef::parse).map(RangeRef::cell)
            } else {
                op.get("range").and_then(Json::as_str).and_then(RangeRef::parse)
            }
        })
        .reduce(|a, b| a.union(&b));
    let Some(bounds) = bounds else { return ops };
    let mut out = vec![json!({"op": "clear", "sheet": sheet, "range": bounds.a1()})];
    out.extend(ops.into_iter().filter(|op| !covered(op)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
                "op": "cell", "sheet": "Sheet1", "cell": "A1",
                "before": {"kind": "empty", "text": ""},
                "after": {"kind": "text", "text": "abc"}
            }])
        );
        assert_eq!(steps[2]["state"], "current");
        assert_eq!(
            steps[2]["ops"],
            json!([{
                "op": "cell", "sheet": "Sheet1", "cell": "A1",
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
                "op": "cell", "sheet": "Sheet1", "cell": "A1",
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
        assert_eq!(step_ops(&mut s, 2), vec![json!({"op": "clear", "sheet": "Sheet1", "range": "A1:B2"})]);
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
                "op": "paste", "sheet": "Sheet1", "range": "D1:E3",
                "fromSheet": "Sheet1", "fromRange": "A1:B3", "cut": false, "count": 6
            })]
        );
        // A cut paste moves its source: the source cells are emptied, and the paste op says so
        // without listing every emptied cell.
        s.execute("edit.cut", json!({"range": "A1:B3"})).unwrap();
        assert_eq!(s.execute("edit.paste", json!({"at": "G1"})).unwrap()["pasted"], "G1:H3");
        let ops = step_ops(&mut s, 3);
        assert_eq!(
            ops,
            vec![json!({
                "op": "paste", "sheet": "Sheet1", "range": "G1:H3",
                "fromSheet": "Sheet1", "fromRange": "A1:B3", "cut": true, "count": 6
            })]
        );
        assert!(ops.iter().all(|op| op["op"] != "cell"), "no per-cell ops for a cut paste: {ops:?}");
        assert!(s.execute("cell.get", json!({"cell": "A1"})).unwrap()["value"].is_null(), "the cut source is empty");
    }

    #[test]
    fn text_paste_reports_its_destination_without_a_source() {
        let mut s = session();
        s.execute("edit.paste", json!({"at": "C2", "text": "1\t2\n3\t4"})).unwrap();
        assert_eq!(step_ops(&mut s, 1), vec![json!({"op": "paste", "sheet": "Sheet1", "range": "C2:D3", "cut": false, "count": 4})]);
    }

    #[test]
    fn text_paste_ignores_a_clipboard_it_did_not_use() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1", "values": [["keep"]]})).unwrap();
        s.execute("edit.copy", json!({"range": "A1"})).unwrap();
        // The text differs from the copied text, so Paste pastes the text, not the copied cell.
        s.execute("edit.paste", json!({"at": "C1", "text": "other"})).unwrap();
        let ops = step_ops(&mut s, 2);
        assert_eq!(ops, vec![json!({"op": "paste", "sheet": "Sheet1", "range": "C1", "cut": false, "count": 1})]);
        assert!(ops[0].get("fromSheet").is_none() && ops[0].get("fromRange").is_none(), "{ops:?}");
    }

    #[test]
    fn moving_a_range_reports_the_cut_and_the_paste() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
        s.execute("range.move", json!({"range": "A1:B2", "to": "D1", "overwrite": true})).unwrap();
        assert_eq!(
            step_ops(&mut s, 2),
            vec![
                json!({"op": "cut", "sheet": "Sheet1", "range": "A1:B2"}),
                json!({
                    "op": "paste", "sheet": "Sheet1", "range": "D1:E2",
                    "fromSheet": "Sheet1", "fromRange": "A1:B2", "cut": true, "count": 4
                }),
            ]
        );
    }

    #[test]
    fn a_grouped_clear_falls_back_to_its_label_and_the_diff() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
        s.grouped("Clear Contents", |s| s.execute("edit.clearContents", json!({"range": "A1:B2"}))).unwrap();
        assert_eq!(step_ops(&mut s, 2), vec![json!({"op": "clear", "sheet": "Sheet1", "range": "A1:B2"})]);
    }

    #[test]
    fn row_and_column_edits_report_the_lines_they_touched() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
        s.execute("home.deleteRows", json!({"rows": "1:1"})).unwrap();
        assert_eq!(step_ops(&mut s, 2), vec![json!({"op": "deleteRows", "sheet": "Sheet1", "range": "1:1"})]);
        s.execute("home.deleteColumns", json!({"cols": "A:B"})).unwrap();
        assert_eq!(step_ops(&mut s, 3), vec![json!({"op": "deleteColumns", "sheet": "Sheet1", "range": "A:B"})]);
        s.execute("home.insertRows", json!({"rows": "3:5"})).unwrap();
        assert_eq!(step_ops(&mut s, 4), vec![json!({"op": "insertRows", "sheet": "Sheet1", "range": "3:5"})]);
        s.execute("home.insertColumns", json!({"cols": "B:B", "count": 2})).unwrap();
        assert_eq!(step_ops(&mut s, 5), vec![json!({"op": "insertColumns", "sheet": "Sheet1", "range": "B:C"})]);
    }

    #[test]
    fn step_ops_and_hints_survive_undo_and_redo() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, 2], [3, 4]]})).unwrap();
        s.execute("edit.clearContents", json!({"range": "A1:B2"})).unwrap();
        let before = history(&mut s);
        let clear_ops = before["steps"][2]["ops"].clone();
        assert_eq!(clear_ops, json!([{"op": "clear", "sheet": "Sheet1", "range": "A1:B2"}]));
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
        assert_eq!(step_ops(&mut s, 2), vec![json!({"op": "renameSheet", "from": "Sheet1", "to": "Data"})]);
        s.execute("home.bold", json!({"range": "A1:B2"})).unwrap();
        assert_eq!(step_ops(&mut s, 3), vec![json!({"op": "format", "sheet": "Data", "range": "A1:B2", "count": 4})]);
        s.execute("home.insertSheet", json!({"name": "Notes"})).unwrap();
        let ops = step_ops(&mut s, 4);
        assert!(ops.contains(&json!({"op": "addSheet", "sheet": "Notes"})), "{ops:?}");
        s.execute("home.deleteSheet", json!({"sheet": "Notes"})).unwrap();
        let ops = step_ops(&mut s, 5);
        assert!(ops.contains(&json!({"op": "deleteSheet", "sheet": "Notes"})), "{ops:?}");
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
                "op": "cell", "sheet": "Sheet1", "cell": "A1",
                "before": {"kind": "number", "text": "1"},
                "after": {"kind": "number", "text": "5"}
            })]
        );
        // A formula text change lists both texts and their cached results.
        s.execute("cell.set", json!({"cell": "B1", "input": "=A1+2"})).unwrap();
        assert_eq!(
            step_ops(&mut s, 4),
            vec![json!({
                "op": "cell", "sheet": "Sheet1", "cell": "B1",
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
        let text = ops[0]["after"]["text"].as_str().unwrap();
        assert!(text.ends_with('…'), "{text}");
        assert_eq!(text.chars().count(), MAX_TEXT + 1);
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
}
