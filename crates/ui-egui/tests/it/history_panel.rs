//! The operation history panel: the tall button beside the open files opens the active
//! workbook's undo/redo steps (with what each step changed), and clicking a step undoes or
//! redoes to it.

use std::path::{Path, PathBuf};

use egui::accesskit::Role;
use egui::vec2;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use gridcraft_engine::Session;
use gridcraft_engine::core::{CellRef, Value};
use gridcraft_engine::model::Workbook;
use gridcraft_ui_egui::{Services, SheetApp};

use crate::common::{builder, harness_with, prepare};

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gridcraft-history-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_book(path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, gridcraft_xlsx::write_xlsx(&Workbook::new()).unwrap()).unwrap();
}

fn attached_harness(dir: &Path) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    let mut app = prepare(SheetApp::new(session, Services::default()));
    app.attach_file_memory(dir.to_path_buf());
    harness_with(builder().with_size(vec2(1500.0, 900.0)), app, 4)
}

fn a1_text(h: &Harness) -> String {
    let d = h.state().session.active().unwrap();
    match d.wb.sheet(0).unwrap().value(CellRef::parse("A1").unwrap()) {
        Value::Text(t) => t.to_string(),
        other => panic!("A1 is not text: {other:?}"),
    }
}

/// The accessible name of the one history row (a button) whose name mentions `needle`.
fn row_label(h: &Harness, needle: &str) -> String {
    let needle = needle.to_string();
    let wanted = needle.clone();
    let nodes: Vec<_> = h
        .query_all_by(move |node| node.role() == Role::Button && node.label().is_some_and(|label| label.contains(&wanted)))
        .collect();
    assert_eq!(nodes.len(), 1, "expected exactly one history row mentioning {needle:?}");
    nodes[0].accesskit_node().label().unwrap_or_default()
}

/// Clicks the one history row whose accessible name mentions `needle`.
fn click_history_row(h: &Harness, needle: &str) {
    let needle = needle.to_string();
    let wanted = needle.clone();
    let node = h
        .query_all_by(move |node| node.role() == Role::Button && node.label().is_some_and(|label| label.contains(&wanted)))
        .next()
        .unwrap_or_else(|| panic!("no history row mentions {needle:?}"));
    node.click();
}

/// How many history rows (buttons) have an accessible name containing `needle`.
fn history_rows_matching(h: &Harness, needle: &str) -> usize {
    let wanted = needle.to_string();
    h.query_all_by(move |node| node.role() == Role::Button && node.label().is_some_and(|label| label.contains(&wanted)))
        .count()
}

/// Records the edits the panel test lists: two value edits of A1, a range set, a copy/paste, a
/// clear, a row delete and a column delete.
fn record_panel_steps(h: &mut Harness) {
    for (id, params) in [
        ("cell.set", serde_json::json!({"cell": "A1", "input": "abc"})),
        ("cell.set", serde_json::json!({"cell": "A1", "input": "dddddasdf"})),
        ("range.setValues", serde_json::json!({"range": "A1", "values": [["a", "b"], ["c", "d"], ["e", "f"]]})),
        ("edit.copy", serde_json::json!({"range": "A1:B3"})),
        ("edit.paste", serde_json::json!({"at": "D1"})),
        ("edit.clearContents", serde_json::json!({"range": "A1:B3"})),
        ("home.deleteRows", serde_json::json!({"rows": "1:1"})),
        ("home.deleteColumns", serde_json::json!({"cols": "A:B"})),
    ] {
        h.state_mut().run(id, params).unwrap();
    }
    h.run_steps(3);
}

fn check_step_descriptions(h: &mut Harness) {
    let data = h.state_mut().history_json();
    assert_eq!(data["position"], 7);
    assert_eq!(data["total"], 7);
    let steps = data["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 8, "one initial-state row plus seven steps");
    assert_eq!(steps[0]["index"], 0);
    assert_eq!(steps[0]["state"], "done");
    assert_eq!(steps[7]["state"], "current");
    // A1: (empty) -> "abc" -> "dddddasdf".
    let first = &steps[1]["ops"][0];
    assert_eq!(first["item"], "modify");
    assert_eq!(first["op"], "cell");
    assert_eq!(first["cell"], "A1");
    assert_eq!(first["src"], "A1");
    assert_eq!(first["dst"], "A1");
    assert_eq!(first["A"], "(empty)");
    assert_eq!(first["B"], "abc");
    assert_eq!(first["before"]["kind"], "empty");
    assert_eq!(first["after"]["kind"], "text");
    assert_eq!(first["after"]["text"], "abc");
    let second = &steps[2]["ops"][0];
    assert_eq!(second["A"], "abc");
    assert_eq!(second["B"], "dddddasdf");
    assert_eq!(second["before"]["text"], "abc");
    assert_eq!(second["after"]["text"], "dddddasdf");
}

fn check_range_step_descriptions(h: &mut Harness) {
    let data = h.state_mut().history_json();
    let steps = data["steps"].as_array().unwrap();
    // Paste: one copy op carrying the source, its text preview and the destination D1:E3.
    let paste_ops = steps[4]["ops"].as_array().unwrap();
    assert_eq!(paste_ops.len(), 1, "a copy-paste is one history op showing source and destination");
    assert_eq!(paste_ops[0]["item"], "copy");
    assert_eq!(paste_ops[0]["op"], "copy");
    assert_eq!(paste_ops[0]["src"], "A1:B3");
    assert_eq!(paste_ops[0]["dst"], "D1:E3");
    assert_eq!(paste_ops[0]["range"], "D1:E3");
    assert_eq!(paste_ops[0]["fromRange"], "A1:B3");
    assert_eq!(paste_ops[0]["cut"], false);
    assert_eq!(paste_ops[0]["cellText"], "a b c d e f");
    // Clear A1:B3, delete row 1:1, delete columns A:B.
    assert_eq!(steps[5]["ops"][0]["op"], "clear");
    assert_eq!(steps[5]["ops"][0]["item"], "delete", "clearing cells uses the delete template");
    assert_eq!(steps[5]["ops"][0]["range"], "A1:B3");
    assert_eq!(steps[5]["ops"][0]["cellText"], "a b c d e f");
    assert_eq!(steps[6]["ops"][0]["op"], "deleteRows");
    assert_eq!(steps[6]["ops"][0]["item"], "delete");
    assert_eq!(steps[6]["ops"][0]["range"], "1:1");
    assert_eq!(steps[7]["ops"][0]["op"], "deleteColumns");
    assert_eq!(steps[7]["ops"][0]["item"], "delete");
    assert_eq!(steps[7]["ops"][0]["range"], "A:B");
}

/// Clicks the operation history tab button (tab2 in the right-hand tab rail), checks the tabbed
/// sidebar shows the history content and its rows, and returns the sheet's rectangle.
fn open_history_panel(h: &mut Harness) -> egui::Rect {
    let button = h.get_by_role_and_label(Role::Button, "Operation history");
    let button_rect = button.rect();
    let files_button = h.get_by_role_and_label(Role::Button, "File area").rect();
    assert!(button_rect.height() > button_rect.width(), "the history tab is a vertical button: {button_rect:?}");
    assert!(
        (button_rect.height() - files_button.height()).abs() < 0.01,
        "the two tab buttons have the same height: {button_rect:?} vs {files_button:?}"
    );
    assert!(button_rect.top() > files_button.top(), "operation history is tab2 below the file area tab1");
    let grid_before = h.state().grid.rect.expect("the sheet is drawn");
    button.click();
    h.run_steps(3);
    assert!(h.state().history_panel.open, "the button selected the operation history tab");
    assert_eq!(h.state_mut().history_json()["open"], true);
    assert_eq!(h.state().file_list_json()["activeTab"], "history");
    let grid_after = h.state().grid.rect.expect("the sheet is drawn");
    assert!(
        (grid_after.width() - grid_before.width()).abs() < 1.0,
        "switching tabs keeps the sidebar's width (only one tab shows): {grid_before:?} -> {grid_after:?}"
    );
    assert!(h.query_by_label("Open files").is_none(), "the file area is hidden while the operation history tab shows");
    h.get_by_label_contains("Latest");
    // A value change is two lines: the old value under the source cell, the new value under
    // the destination cell (default template "{src}: {A}\n{dst}: {B}").
    let two_lines = row_label(h, "A1: abc — A1: dddd");
    assert!(two_lines.contains("A1: abc"), "the old value line: {two_lines}");
    h.get_by_label_contains("D1:E3: Paste");
    h.get_by_label_contains("A1:B3: Copy");
    h.get_by_label_contains("A1:B3: Delete");
    h.get_by_label_contains("1:1: Delete");
    h.get_by_label_contains("A:B: Delete");
    grid_after
}

/// Clicks step 2 (undo five steps), checks Current/Redo, clicks the newest redo row, then the
/// initial-state row and the newest row again.
fn jump_by_clicking(h: &mut Harness) {
    let target = row_label(h, "A1: abc — A1: dddd");
    assert!(target.contains("#2"), "the row is step 2: {target}");
    click_history_row(h, "A1: abc — A1: dddd");
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().undo.len(), 2);
    assert_eq!(h.state_mut().history_json()["position"], 2);
    assert_eq!(a1_text(h), "dddddasdf");
    let after = h.state_mut().history_json();
    for step in &after["steps"].as_array().unwrap()[3..] {
        assert_eq!(step["state"], "redo", "steps after the current one are redoable: {step}");
    }
    h.get_by_label_contains("· Current");

    let target = row_label(h, "A:B");
    assert!(target.contains("· Redo"), "the row ahead of the current step is dimmed as Redo: {target}");
    click_history_row(h, "A:B");
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().undo.len(), 7);
    assert_eq!(h.state_mut().history_json()["position"], 7);
    h.get_by_label_contains("· Latest");

    click_history_row(h, "Initial state");
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().undo.len(), 0);
    assert_eq!(h.state_mut().history_json()["position"], 0);
    click_history_row(h, "A:B");
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().undo.len(), 7);
}

#[test]
fn the_history_button_opens_the_steps_and_clicking_a_step_undoes_and_redoes() {
    let dir = temp_dir("panel");
    let mut h = attached_harness(&dir);
    record_panel_steps(&mut h);
    check_step_descriptions(&mut h);
    check_range_step_descriptions(&mut h);
    let grid_after = open_history_panel(&mut h);
    jump_by_clicking(&mut h);

    // The close button returns to the file area tab; the sidebar stays open.
    h.get_by_role_and_label(Role::Button, "Close operation history").click();
    h.run_steps(3);
    assert!(!h.state().history_panel.open);
    assert_eq!(h.state().file_list_json()["activeTab"], "files");
    let grid_closed = h.state().grid.rect.expect("the sheet is drawn");
    assert!(
        (grid_closed.width() - grid_after.width()).abs() < 1.0,
        "closing the operation history shows the file area at the same sidebar width: {grid_after:?} -> {grid_closed:?}"
    );
    h.get_by_label("Open files");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_history_commands_report_the_panel_and_jump_between_steps() {
    let dir = temp_dir("commands");
    let mut h = attached_harness(&dir);
    let book = dir.join("book.xlsx");
    write_book(&book);
    h.state_mut().open_path(book.to_str().unwrap());
    h.run_steps(3);
    h.state_mut().run("cell.set", serde_json::json!({"cell": "B2", "input": "42"})).unwrap();
    h.state_mut().run("cell.set", serde_json::json!({"cell": "B2", "input": "43"})).unwrap();
    h.run_steps(2);

    let closed = h.state_mut().run("ui.history", serde_json::json!({})).unwrap();
    assert_eq!(closed["open"], false);
    assert_eq!(closed["title"], "book.xlsx");
    assert_eq!(closed["position"], 2);
    assert_eq!(closed["total"], 2);
    let opened = h.state_mut().run("ui.history.toggle", serde_json::json!({})).unwrap();
    assert_eq!(opened["open"], true);
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Operation history");

    let back = h.state_mut().run("ui.history.go", serde_json::json!({"step": 1})).unwrap();
    assert_eq!(back["position"], 1);
    assert_eq!(back["steps"][2]["state"], "redo");
    assert_eq!(back["focus"], serde_json::json!({"sheet": "Sheet1", "range": "B2"}), "the jump reports its visible focus");
    assert_eq!(h.state().session.active().unwrap().selection.a1(), "B2", "the restored step's cell is selected");
    let b2 = h.state().session.active().unwrap().wb.sheet(0).unwrap().value(CellRef::parse("B2").unwrap());
    assert_eq!(b2, Value::Number(42.0));
    let forward = h.state_mut().run("ui.history.go", serde_json::json!({"step": 2})).unwrap();
    assert_eq!(forward["position"], 2);
    let b2 = h.state().session.active().unwrap().wb.sheet(0).unwrap().value(CellRef::parse("B2").unwrap());
    assert_eq!(b2, Value::Number(43.0));
    // Asking for the step that is already current still focuses its cells.
    h.state_mut().run("selection.set", serde_json::json!({"range": "A1"})).unwrap();
    let same = h.state_mut().run("ui.history.go", serde_json::json!({"step": 2})).unwrap();
    assert_eq!(same["position"], 2);
    assert_eq!(same["focus"], serde_json::json!({"sheet": "Sheet1", "range": "B2"}), "the current step's cells are still focused");
    let err = h.state_mut().run("ui.history.go", serde_json::json!({"step": 99})).unwrap_err();
    assert!(err.contains("outside"), "{err}");
    let hid = h.state_mut().run("ui.history.toggle", serde_json::json!({"open": false})).unwrap();
    assert_eq!(hid["open"], false);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn jumping_to_a_history_step_selects_and_scrolls_its_cells_into_view() {
    let dir = temp_dir("focus");
    let mut h = attached_harness(&dir);
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    // A range edit far down the sheet, then a single cell further down and to the right.
    h.state_mut()
        .run("range.setValues", serde_json::json!({"range": "A150", "values": [["x", "y"], ["z", "w"]]}))
        .unwrap();
    h.state_mut().run("cell.set", serde_json::json!({"cell": "C300", "input": "far"})).unwrap();
    h.run_steps(3);
    assert!(h.state().view().scroll.y.abs() < 1.0, "the sheet starts at the top");
    h.get_by_label_contains("A150: (empty)");

    // Going back to step 1 selects the whole changed range (bounding box of its cells) and
    // scrolls the sheet so its focus is visible.
    let back = h.state_mut().run("ui.history.go", serde_json::json!({"step": 1})).unwrap();
    assert_eq!(back["position"], 1);
    assert_eq!(back["focus"], serde_json::json!({"sheet": "Sheet1", "range": "A150:B151"}));
    h.run_steps(4);
    let d = h.state().session.active().unwrap();
    assert_eq!(d.selection.a1(), "A150:B151", "the step's changed cells are selected");
    let scrolled = h.state().view().scroll;
    assert!(scrolled.y > 1000.0, "the sheet scrolled rows 150+ into view: {scrolled:?}");

    // Redo to step 2: C300 is selected and scrolled into view.
    let fwd = h.state_mut().run("ui.history.go", serde_json::json!({"step": 2})).unwrap();
    assert_eq!(fwd["focus"], serde_json::json!({"sheet": "Sheet1", "range": "C300"}));
    h.run_steps(4);
    let d = h.state().session.active().unwrap();
    assert_eq!(d.selection.a1(), "C300");
    assert!(h.state().view().scroll.y > 1000.0, "C300's row is visible: {:?}", h.state().view().scroll);

    // Clicking the step's row in the panel does the same (undo five steps / one here).
    click_history_row(&h, "A150: (empty)");
    h.run_steps(4);
    let d = h.state().session.active().unwrap();
    assert_eq!(d.selection.a1(), "A150:B151", "clicking the row focuses its cells too");
    assert!(h.state().view().scroll.y > 1000.0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_history_search_box_sits_under_the_header_and_filters_steps() {
    let dir = temp_dir("search");
    let mut h = attached_harness(&dir);
    record_panel_steps(&mut h);
    // Remember where the file area's collapse control sits, then switch to the operation history
    // tab (only one tab's content is shown at a time).
    let collapse = h.get_by_role_and_label(Role::Button, "Collapse file list").rect();
    h.get_by_role_and_label(Role::Button, "Operation history").click();
    h.run_steps(3);
    assert!(h.state().history_panel.open);

    // The search box is labelled "Search history" and is in this tab's header row, level with the
    // file area's "Collapse file list" button that was at the same height on the other tab.
    let search = h.get_by_label("Search history").rect();
    assert!(
        (search.center().y - collapse.center().y).abs() <= 6.0,
        "the search box is on the same row as the Collapse file list button: {search:?} vs {collapse:?}"
    );
    let files_tab = h.get_by_role_and_label(Role::Button, "File area").rect();
    let history_tab = h.get_by_role_and_label(Role::Button, "Operation history").rect();
    assert!((files_tab.height() - history_tab.height()).abs() < 0.01, "both tab buttons have the same height");
    let grid = h.state().grid.rect.expect("the sheet is drawn");
    assert!(history_tab.right() <= grid.left() + 1.0, "the tab rail sits at the right edge of the sidebar, left of the sheet with dock: left");

    // Filtering hides steps whose text does not contain the query; the count says how many match.
    let r = h.state_mut().run("ui.history.search", serde_json::json!({"query": "A:B"})).unwrap();
    assert_eq!(r["search"], "A:B");
    h.run_steps(2);
    assert_eq!(history_rows_matching(&h, "A:B: Delete"), 1, "the matching step stays visible");
    assert_eq!(history_rows_matching(&h, "A1: abc"), 0, "other steps are hidden");
    h.get_by_label_contains("Matched 1 of 8 steps");

    // A filtered row still jumps to its step.
    click_history_row(&h, "A:B: Delete");
    h.run_steps(3);
    assert_eq!(h.state_mut().history_json()["position"], 7);

    // Every word must match, case-insensitively.
    h.state_mut().run("ui.history.search", serde_json::json!({"query": "enter DDDD"})).unwrap();
    h.run_steps(2);
    assert_eq!(history_rows_matching(&h, "dddddasdf"), 1, "the second edit matches both words");
    assert_eq!(history_rows_matching(&h, "A:B: Delete"), 0);
    assert_eq!(history_rows_matching(&h, "A1: (empty)"), 0, "the first edit has no dddd");

    // A query with no match says so.
    h.state_mut().run("ui.history.search", serde_json::json!({"query": "zzzz"})).unwrap();
    h.run_steps(2);
    h.get_by_label("No matching operations");
    h.get_by_label_contains("Matched 0 of 8 steps");

    // Clearing the query shows every step again.
    h.state_mut().run("ui.history.search", serde_json::json!({"query": ""})).unwrap();
    h.run_steps(2);
    assert_eq!(history_rows_matching(&h, "A:B: Delete"), 1);
    assert!(history_rows_matching(&h, "A1: abc") >= 1);

    // Closing the panel clears the search so reopening shows the whole history.
    h.state_mut().run("ui.history.search", serde_json::json!({"query": "A:B"})).unwrap();
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": false})).unwrap();
    assert_eq!(h.state_mut().history_json()["search"], "");

    let _ = std::fs::remove_dir_all(&dir);
}
