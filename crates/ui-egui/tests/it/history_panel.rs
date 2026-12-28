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

#[test]
fn the_history_button_opens_the_steps_and_clicking_a_step_undoes_and_redoes() {
    let dir = temp_dir("panel");
    let mut h = attached_harness(&dir);

    // Two value edits of A1, a range paste, a clear, a row delete and a column delete.
    h.state_mut().run("cell.set", serde_json::json!({"cell": "A1", "input": "abc"})).unwrap();
    h.state_mut().run("cell.set", serde_json::json!({"cell": "A1", "input": "dddddasdf"})).unwrap();
    h.state_mut()
        .run(
            "range.setValues",
            serde_json::json!({"range": "A1", "values": [["a", "b"], ["c", "d"], ["e", "f"]]}),
        )
        .unwrap();
    h.state_mut().run("edit.copy", serde_json::json!({"range": "A1:B3"})).unwrap();
    h.state_mut().run("edit.paste", serde_json::json!({"at": "D1"})).unwrap();
    h.state_mut().run("edit.clearContents", serde_json::json!({"range": "A1:B3"})).unwrap();
    h.state_mut().run("home.deleteRows", serde_json::json!({"rows": "1:1"})).unwrap();
    h.state_mut().run("home.deleteColumns", serde_json::json!({"cols": "A:B"})).unwrap();
    h.run_steps(3);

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
    assert_eq!(first["op"], "cell");
    assert_eq!(first["cell"], "A1");
    assert_eq!(first["before"]["kind"], "empty");
    assert_eq!(first["after"]["kind"], "text");
    assert_eq!(first["after"]["text"], "abc");
    let second = &steps[2]["ops"][0];
    assert_eq!(second["before"]["text"], "abc");
    assert_eq!(second["after"]["text"], "dddddasdf");
    // Paste: A1:B3 -> D1:E3 (a copy, not a cut).
    let paste_ops = steps[4]["ops"].as_array().unwrap();
    assert_eq!(paste_ops[0]["op"], "paste");
    assert_eq!(paste_ops[0]["range"], "D1:E3");
    assert_eq!(paste_ops[0]["fromRange"], "A1:B3");
    assert_eq!(paste_ops[0]["cut"], false);
    // Clear A1:B3, delete row 1:1, delete columns A:B.
    assert_eq!(steps[5]["ops"][0]["op"], "clear");
    assert_eq!(steps[5]["ops"][0]["range"], "A1:B3");
    assert_eq!(steps[6]["ops"][0]["op"], "deleteRows");
    assert_eq!(steps[6]["ops"][0]["range"], "1:1");
    assert_eq!(steps[7]["ops"][0]["op"], "deleteColumns");
    assert_eq!(steps[7]["ops"][0]["range"], "A:B");

    // The tall history button beside the open files opens the panel next to the file list.
    let button = h.get_by_role_and_label(Role::Button, "Operation history");
    let button_rect = button.rect();
    let files = h.get_by_label("Files").rect();
    assert!(button_rect.height() > button_rect.width(), "the history control is a vertical button: {button_rect:?}");
    assert!(button_rect.top() >= files.bottom() - 1.0, "it sits beside the open files, not in the header: {button_rect:?} vs {files:?}");
    let grid_before = h.state().grid.cells_rect.expect("the sheet is drawn");
    button.click();
    h.run_steps(3);
    assert!(h.state().history_panel.open, "the button opened the panel");
    assert_eq!(h.state_mut().history_json()["open"], true);
    let grid_after = h.state().grid.cells_rect.expect("the sheet is drawn");
    assert!(
        grid_after.width() < grid_before.width() - 100.0,
        "the history panel takes room beside the file list: {grid_before:?} -> {grid_after:?}"
    );
    h.get_by_label_contains("Latest");
    // The value-change rows name the cell and both values, with the coloured squares.
    h.get_by_label_contains("A1: ■ \"abc\"  →  ■ \"dddddasdf\"");
    h.get_by_label_contains("D1:E3: ■ paste");
    h.get_by_label_contains("A1:B3: ■ copy");
    h.get_by_label_contains("A1:B3: ■ clear");
    h.get_by_label_contains("1:1: ■ delete");
    h.get_by_label_contains("A:B: ■ delete");

    // Click the step that set A1 to "dddddasdf": undo five steps in one go.
    let target = row_label(&h, "\"abc\"  →");
    assert!(target.contains("#2"), "the row is step 2: {target}");
    click_history_row(&h, "\"abc\"  →");
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().undo.len(), 2);
    assert_eq!(h.state_mut().history_json()["position"], 2);
    assert_eq!(a1_text(&h), "dddddasdf");
    let after = h.state_mut().history_json();
    for step in &after["steps"].as_array().unwrap()[3..] {
        assert_eq!(step["state"], "redo", "steps after the current one are redoable: {step}");
    }
    h.get_by_label_contains("· Current");

    // Click the last step (delete columns A:B): redo five steps in one go.
    let target = row_label(&h, "A:B");
    assert!(target.contains("· Redo"), "the row ahead of the current step is dimmed as Redo: {target}");
    click_history_row(&h, "A:B");
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().undo.len(), 7);
    assert_eq!(h.state_mut().history_json()["position"], 7);
    h.get_by_label_contains("· Latest");

    // Clicking the initial-state row undoes everything; clicking the newest redoes it all.
    click_history_row(&h, "Initial state");
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().undo.len(), 0);
    assert_eq!(h.state_mut().history_json()["position"], 0);
    click_history_row(&h, "A:B");
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().undo.len(), 7);

    // The close button hides the panel and gives the room back to the sheet.
    h.get_by_role_and_label(Role::Button, "Close operation history").click();
    h.run_steps(3);
    assert!(!h.state().history_panel.open);
    let grid_closed = h.state().grid.cells_rect.expect("the sheet is drawn");
    assert!(grid_closed.width() > grid_after.width() + 100.0);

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
    let b2 = h.state().session.active().unwrap().wb.sheet(0).unwrap().value(CellRef::parse("B2").unwrap());
    assert_eq!(b2, Value::Number(42.0));
    let forward = h.state_mut().run("ui.history.go", serde_json::json!({"step": 2})).unwrap();
    assert_eq!(forward["position"], 2);
    let b2 = h.state().session.active().unwrap().wb.sheet(0).unwrap().value(CellRef::parse("B2").unwrap());
    assert_eq!(b2, Value::Number(43.0));
    let err = h.state_mut().run("ui.history.go", serde_json::json!({"step": 99})).unwrap_err();
    assert!(err.contains("outside"), "{err}");
    let hid = h.state_mut().run("ui.history.toggle", serde_json::json!({"open": false})).unwrap();
    assert_eq!(hid["open"], false);

    let _ = std::fs::remove_dir_all(&dir);
}
