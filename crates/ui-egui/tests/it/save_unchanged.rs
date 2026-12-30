//! Saving a workbook that is still exactly as it was opened or last saved: the user's Save does
//! not rewrite the file and the status bar's Ready slot says "Same" for a moment.

use std::path::{Path, PathBuf};

use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::kittest::Queryable as _;
use gridcraft_engine::Session;
use gridcraft_engine::core::{CellRef, Value};
use gridcraft_ui_egui::{Services, SheetApp};

use crate::common::{builder, harness_with, prepare};

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gridcraft-save-unchanged-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A workbook saved to `dir/Book.xlsx` with A1="x", opened clean in a harness.
fn saved_harness(dir: &Path) -> (Harness, PathBuf) {
    let path = dir.join("Book.xlsx");
    let mut session = Session::new();
    session.new_workbook();
    session.run("cell.set", serde_json::json!({"cell": "A1", "input": "x"})).unwrap();
    session.run("file.save", serde_json::json!({"path": path.to_str().unwrap()})).unwrap();
    let app = prepare(SheetApp::new(session, Services::default()));
    let h = harness_with(builder().with_size(vec2(1280.0, 820.0)), app, 4);
    (h, path)
}

fn a1_text(path: &Path) -> String {
    let (wb, _) = gridcraft_engine::io::open_bytes("Book.xlsx", &std::fs::read(path).unwrap()).unwrap();
    match wb.active().unwrap().value(CellRef::parse("A1").unwrap()) {
        Value::Text(t) => t.to_string(),
        other => panic!("A1 is not text: {other:?}"),
    }
}

fn set_readonly(path: &Path, readonly: bool) {
    let mut perms = std::fs::metadata(path).unwrap().permissions();
    perms.set_readonly(readonly);
    std::fs::set_permissions(path, perms).unwrap();
}

/// Presses Ctrl+S like the ribbon shortcut (the user-facing save path).
fn ctrl_s(h: &mut Harness) {
    h.input_mut().events.push(Event::Key { key: Key::S, physical_key: Some(Key::S), pressed: true, repeat: false, modifiers: Modifiers::COMMAND });
    h.input_mut().events.push(Event::Key { key: Key::S, physical_key: Some(Key::S), pressed: false, repeat: false, modifiers: Modifiers::COMMAND });
    h.run_steps(4);
}

#[test]
fn saving_an_unchanged_workbook_shows_same_at_ready_and_does_not_write() {
    let dir = temp_dir("same");
    let (mut h, path) = saved_harness(&dir);
    assert!(!h.state().session.active().unwrap().is_dirty(), "the workbook starts clean");
    let ready_rect = h.get_by_label("Ready").rect();
    let before = std::fs::read(&path).unwrap();
    // A clean Save must not write at all: make the file read-only, so an attempted write would
    // fail loudly with an alert, and check the bytes stay identical.
    set_readonly(&path, true);

    h.state_mut().run_or_alert("file.save", serde_json::json!({}));
    h.run_steps(3);
    let same_rect = h.get_by_label("Same").rect();
    assert!((same_rect.center().y - ready_rect.center().y).abs() <= 1.0, "the Same note sits in the Ready slot: {same_rect:?} vs {ready_rect:?}");
    assert!(h.query_by_label("Ready").is_none(), "Ready is replaced by Same while the note shows");
    assert!(h.state().message.is_none(), "a skipped Save raises no error: {:?}", h.state().message);
    assert!(h.state().dialog.is_none(), "a skipped Save opens no dialog");
    assert_eq!(std::fs::read(&path).unwrap(), before, "the existing file is left untouched");
    assert!(!h.state().session.active().unwrap().is_dirty());

    // Any other command clears the note and Ready comes back.
    h.state_mut().run("selection.set", serde_json::json!({"range": "A1"})).unwrap();
    h.run_steps(2);
    assert!(h.query_by_label("Same").is_none(), "another command clears the Same note");
    h.get_by_label("Ready");

    // Restore write permission: an actual change saves normally, without the Same note.
    set_readonly(&path, false);
    h.state_mut().run("cell.set", serde_json::json!({"cell": "A1", "input": "y"})).unwrap();
    h.run_steps(2);
    assert!(h.state().session.active().unwrap().is_dirty());
    ctrl_s(&mut h);
    assert!(h.query_by_label("Same").is_none(), "a real Save does not show Same");
    assert!(!h.state().session.active().unwrap().is_dirty());
    assert_eq!(a1_text(&path), "y", "Ctrl+S wrote the changed workbook");

    // Editing and then undoing back to the saved state counts as unchanged: Save is a no-op and
    // shows Same again, leaving the file bytes alone.
    h.state_mut().run("cell.set", serde_json::json!({"cell": "A1", "input": "z"})).unwrap();
    h.run_steps(2);
    h.state_mut().run("edit.undo", serde_json::json!({})).unwrap();
    h.run_steps(2);
    assert!(!h.state().session.active().unwrap().is_dirty(), "undoing back to the saved state is clean again");
    let before_undo_save = std::fs::read(&path).unwrap();
    ctrl_s(&mut h);
    h.get_by_label("Same");
    assert_eq!(std::fs::read(&path).unwrap(), before_undo_save, "the undoed-back-to-saved workbook is not rewritten");

    // Programmatic `run("file.save")` remains an explicit save: it writes a dirty workbook even
    // though the UI path would only do so when there are changes.
    h.state_mut().run("cell.set", serde_json::json!({"cell": "A1", "input": "w"})).unwrap();
    h.run_steps(2);
    h.state_mut().run("file.save", serde_json::json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(a1_text(&path), "w", "an explicit script Save still writes");

    let _ = std::fs::remove_dir_all(&dir);
}
