//! Recording operation history to `memory.yaml` (`local.memory.valid` / `maxfile`), the
//! view-only earlier-session rows in the history panel, and pruning records of missing files.

use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::accesskit::Role;
use egui::{Event, Modifiers, PointerButton, vec2};
use egui_kittest::kittest::Queryable as _;
use gridcraft_engine::Session;
use gridcraft_engine::model::Workbook;
use gridcraft_ui_egui::file_memory::{self, FileOperations, Memory};
use gridcraft_ui_egui::{Services, SheetApp};

use crate::common::{builder, harness_with, prepare};

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gridcraft-operation-memory-{name}-{}", std::process::id()));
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

fn write_memory_setting(dir: &Path, valid: bool, maxfile: usize) {
    std::fs::write(
        dir.join("setting.yaml"),
        format!("local:\n  memory:\n    valid: {valid}\n    maxfile: {maxfile}\n"),
    )
    .unwrap();
}

fn attached_harness(dir: &Path) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    let mut app = prepare(SheetApp::new(session, Services::default()));
    app.attach_file_memory(dir.to_path_buf());
    harness_with(builder().with_size(vec2(1500.0, 900.0)), app, 4)
}

/// Types `value` into `cell` and lets the app's logic record the step.
fn edit(h: &mut Harness, cell: &str, value: &str) {
    h.state_mut().run("cell.set", serde_json::json!({"cell": cell, "input": value})).unwrap();
    h.run_steps(2);
}

/// Waits past the write debounce and lets the app save `memory.yaml`.
fn debounce_write(h: &mut Harness) {
    std::thread::sleep(Duration::from_millis(650));
    h.run_steps(3);
}

fn saved_operations(dir: &Path) -> Vec<FileOperations> {
    let text = std::fs::read_to_string(dir.join("memory.yaml")).unwrap();
    file_memory::parse_memory(&text).operations
}

/// The new values of the recorded `cell.set` steps of one file, in order.
fn step_values(record: &FileOperations) -> Vec<String> {
    record
        .steps
        .iter()
        .map(|step| {
            let data: serde_json::Value = serde_json::from_str(step).unwrap_or_else(|e| panic!("bad step {step}: {e}"));
            data["ops"][0]["B"].as_str().unwrap_or("").to_string()
        })
        .collect()
}

/// How many view-only "Recorded" rows the history panel draws.
fn recorded_rows(h: &Harness) -> usize {
    // egui gives a plain Label its text as the accessible value (not the name).
    h.query_all_by(|node| node.role() == Role::Label && node.value().is_some_and(|value| value.starts_with("Recorded")))
        .count()
}

/// How many live, clickable history rows mention "Enter Cell".
fn live_enter_rows(h: &Harness) -> usize {
    h.query_all_by(|node| node.role() == Role::Button && node.label().is_some_and(|label| label.contains("Enter Cell")))
        .count()
}

#[test]
fn operations_are_recorded_when_enabled_and_reopen_as_view_only_records() {
    let dir = temp_dir("record");
    let alpha = dir.join("alpha.xlsx");
    write_book(&alpha);
    write_memory_setting(&dir, true, 5);
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(3);
    edit(&mut h, "A1", "v1");
    edit(&mut h, "A1", "v2");
    edit(&mut h, "A1", "v3");

    // The live history is clickable buttons; nothing is archived yet.
    assert_eq!(h.state_mut().history_json()["archived"], 0);
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    h.run_steps(2);
    assert_eq!(live_enter_rows(&h), 3, "three live steps are shown");
    assert_eq!(recorded_rows(&h), 0, "no earlier-session rows while the session is recording");

    // Quitting writes the records that are still waiting for the debounce too.
    h.state().save_file_memory();
    let ops = saved_operations(&dir);
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].path, alpha.to_string_lossy(), "the active file's path keys its record");
    assert_eq!(step_values(&ops[0]), ["v1", "v2", "v3"], "every live step was recorded in order");
    let first: serde_json::Value = serde_json::from_str(&ops[0].steps[0]).unwrap();
    assert_eq!(first["label"], "Enter Cell");
    assert_eq!(first["ops"][0]["item"], "modify");
    assert_eq!(first["ops"][0]["cell"], "A1");
    drop(h);

    // Reopening the file shows the recorded steps as view-only rows below the live history.
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    assert_eq!(h.state_mut().history_json()["archived"], 3);
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    h.run_steps(2);
    assert_eq!(recorded_rows(&h), 3, "the three earlier-session steps are shown");
    assert_eq!(live_enter_rows(&h), 0, "earlier-session steps are not live/clickable rows");
    h.get_by_label("Earlier records");

    // A new edit is a live step; the earlier records stay as they were and are not duplicated.
    edit(&mut h, "A1", "v4");
    debounce_write(&mut h);
    assert_eq!(live_enter_rows(&h), 1, "the new step is live");
    assert_eq!(recorded_rows(&h), 3, "the archived rows did not change or duplicate");
    assert_eq!(h.state_mut().history_json()["archived"], 3);
    let ops = saved_operations(&dir);
    assert_eq!(step_values(&ops[0]), ["v1", "v2", "v3", "v4"], "the new step is appended to the record");
    assert_eq!(ops[0].steps.len(), 4, "the new step is not written twice");

    // Searching matches archived rows too; values are searched in the operation data as well.
    h.state_mut().run("ui.history.search", serde_json::json!({"query": "\"B\":\"v1\""})).unwrap();
    h.run_steps(2);
    assert_eq!(recorded_rows(&h), 1, "only the first archived step's new value matches");
    assert_eq!(live_enter_rows(&h), 0);
    h.state_mut().run("ui.history.search", serde_json::json!({"query": "v4"})).unwrap();
    h.run_steps(2);
    assert_eq!(recorded_rows(&h), 0, "the new value only matches the live step");
    assert_eq!(live_enter_rows(&h), 1);
    h.state_mut().run("ui.history.search", serde_json::json!({"query": "enter cell"})).unwrap();
    h.run_steps(2);
    assert_eq!(recorded_rows(&h), 3);
    assert_eq!(live_enter_rows(&h), 1);
    h.state_mut().run("ui.history.search", serde_json::json!({"query": ""})).unwrap();
    h.run_steps(2);

    // An archived row is view-only: clicking it neither jumps nor changes the live history.
    let before = h.state_mut().history_json();
    let active_before = h.state().session.active().unwrap().selection.active;
    let row = h
        .query_all_by(|node| node.role() == Role::Label && node.value().is_some_and(|value| value.starts_with("Recorded")))
        .next()
        .expect("an archived row")
        .rect();
    h.input_mut().events.push(Event::PointerMoved(row.center()));
    h.input_mut().events.push(Event::PointerButton { pos: row.center(), button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos: row.center(), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    let after = h.state_mut().history_json();
    assert_eq!(after["position"], before["position"], "clicking an archived row does not undo or redo");
    assert_eq!(after["total"], before["total"]);
    assert_eq!(after["archived"], 3);
    assert_eq!(h.state().session.active().unwrap().selection.active, active_before, "the selection is unchanged");
    assert!(h.state().dialog.is_none(), "no dialog opens");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn memory_valid_false_records_nothing_and_hides_existing_records_until_enabled() {
    let dir = temp_dir("disabled");
    let alpha = dir.join("alpha.xlsx");
    write_book(&alpha);
    write_memory_setting(&dir, false, 5);
    let old_step = serde_json::json!({
        "label": "Old Op",
        "ops": [{"item": "modify", "op": "cell", "sheet": "Sheet1", "src": "A1", "dst": "A1", "cell": "A1",
                 "A": "(empty)", "B": "old", "cellText": "old"}],
    })
    .to_string();
    std::fs::write(
        dir.join("memory.yaml"),
        file_memory::render_memory(&Memory {
            operations: vec![FileOperations { path: alpha.to_string_lossy().into_owned(), steps: vec![old_step] }],
            ..Memory::default()
        }),
    )
    .unwrap();
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(3);
    assert_eq!(h.state().file_list_json()["settings"]["memory"]["valid"], false);
    edit(&mut h, "A1", "new");
    debounce_write(&mut h);
    // Not recorded: the record still holds only what was there before.
    let ops = saved_operations(&dir);
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].steps.len(), 1);
    let kept: serde_json::Value = serde_json::from_str(&ops[0].steps[0]).unwrap();
    assert_eq!(kept["label"], "Old Op", "valid: false leaves existing records untouched");
    // Hidden in the panel while recording is off; the live step still shows.
    assert_eq!(h.state_mut().history_json()["archived"], 0);
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    h.run_steps(2);
    assert_eq!(recorded_rows(&h), 0, "earlier records are hidden while valid is false");
    assert_eq!(live_enter_rows(&h), 1);

    // Turning recording on in setting.yaml: existing records become archived and the live step
    // is appended (once).
    write_memory_setting(&dir, true, 5);
    std::thread::sleep(Duration::from_millis(500));
    h.run_steps(4);
    debounce_write(&mut h);
    let ops = saved_operations(&dir);
    assert_eq!(ops[0].steps.len(), 2, "the live step is recorded after enabling");
    assert_eq!(step_values(&ops[0]), ["old", "new"]);
    assert_eq!(h.state_mut().history_json()["archived"], 1);
    assert_eq!(recorded_rows(&h), 1, "the earlier record is shown now");
    assert_eq!(live_enter_rows(&h), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn records_keep_maxfile_files_and_missing_files_are_pruned() {
    let dir = temp_dir("maxfile");
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    let gamma = dir.join("gamma.xlsx");
    write_book(&alpha);
    write_book(&beta);
    write_book(&gamma);
    write_memory_setting(&dir, true, 2);
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(2);
    edit(&mut h, "A1", "a1");
    h.state_mut().open_path(beta.to_str().unwrap());
    h.run_steps(2);
    edit(&mut h, "A1", "b1");
    h.state_mut().open_path(gamma.to_str().unwrap());
    h.run_steps(2);
    edit(&mut h, "A1", "c1");
    debounce_write(&mut h);

    // maxfile: 2 keeps the two most recently used files (gamma active, beta before it).
    let ops = saved_operations(&dir);
    let paths: Vec<String> = ops.iter().map(|r| std::path::Path::new(&r.path).file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(paths, ["gamma.xlsx", "beta.xlsx"], "only the two most recent files are kept");
    assert_eq!(step_values(&ops[0]), ["c1"]);
    assert_eq!(step_values(&ops[1]), ["b1"]);
    let snap = h.state().file_list_json();
    let recorded: Vec<String> = snap["operationRecords"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| std::path::Path::new(r["path"].as_str().unwrap()).file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(recorded, ["gamma.xlsx", "beta.xlsx"], "ui.fileList reports the recorded files");

    // Deleting beta.xlsx clears its recorded operations, automatically, at the next prune.
    std::fs::remove_file(&beta).unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    h.run_steps(3);
    debounce_write(&mut h);
    let ops = saved_operations(&dir);
    assert_eq!(ops.len(), 1, "the record of the missing file is cleared: {ops:?}");
    assert_eq!(Path::new(&ops[0].path).file_name().unwrap(), "gamma.xlsx");
    let text = std::fs::read_to_string(dir.join("memory.yaml")).unwrap();
    assert!(!text.contains("beta.xlsx"), "memory.yaml no longer mentions the missing file:\n{text}");
    let snap = h.state().file_list_json();
    assert_eq!(snap["operationRecords"].as_array().unwrap().len(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_history_panel_shows_only_the_active_files_recorded_operations() {
    let dir = temp_dir("active");
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    write_book(&alpha);
    write_book(&beta);
    write_memory_setting(&dir, true, 5);
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(2);
    edit(&mut h, "A1", "alpha-v1");
    edit(&mut h, "A1", "alpha-v2");
    h.state_mut().open_path(beta.to_str().unwrap());
    h.run_steps(2);
    edit(&mut h, "A1", "beta-b1");
    h.state().save_file_memory();
    let ops = saved_operations(&dir);
    assert_eq!(ops.len(), 2);
    assert_eq!(step_values(&ops[0]), ["beta-b1"]);
    assert_eq!(step_values(&ops[1]), ["alpha-v1", "alpha-v2"]);
    drop(h);

    // A new session: the active file's earlier records are the only ones shown.
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    h.run_steps(2);
    assert_eq!(h.state_mut().history_json()["archived"], 2);
    assert_eq!(recorded_rows(&h), 2, "alpha's two earlier steps are shown while alpha is active");
    // Switch to beta (already open): only beta's record is shown.
    h.state_mut().run("ui.fileList.open", serde_json::json!({"path": beta.to_str().unwrap()})).unwrap();
    h.run_steps(4);
    assert_eq!(h.state_mut().history_json()["archived"], 1);
    assert_eq!(recorded_rows(&h), 1);
    assert!(h.query_by_label_contains("alpha-v1").is_none(), "alpha's records are hidden while beta is active");
    assert!(h.query_by_label_contains("beta-b1").is_some(), "beta's archived row shows its text");

    // Back to alpha: alpha's records come back, beta's disappear.
    h.state_mut().run("ui.fileList.open", serde_json::json!({"path": alpha.to_str().unwrap()})).unwrap();
    h.run_steps(4);
    assert_eq!(h.state_mut().history_json()["archived"], 2);
    assert_eq!(recorded_rows(&h), 2);
    assert!(h.query_by_label_contains("beta-b1").is_none(), "beta's records are hidden while alpha is active");
    h.state_mut().run("ui.history.search", serde_json::json!({"query": "alpha-v2"})).unwrap();
    h.run_steps(2);
    assert_eq!(recorded_rows(&h), 1, "searching finds the matching archived step of the active file");
    assert_eq!(live_enter_rows(&h), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_files_record_keeps_the_newest_hundred_steps() {
    let dir = temp_dir("hundred");
    let alpha = dir.join("alpha.xlsx");
    write_book(&alpha);
    write_memory_setting(&dir, true, 5);
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(2);
    // More edits than the engine's undo stack (100) and the per-file record cap (100): the
    // oldest steps fall out of the live history, and the record keeps the newest hundred.
    for batch in 0..21 {
        for i in 1..=5 {
            let n = batch * 5 + i;
            h.state_mut().run("cell.set", serde_json::json!({"cell": "A1", "input": format!("v{n}")})).unwrap();
        }
        h.run_steps(2);
    }
    debounce_write(&mut h);
    let ops = saved_operations(&dir);
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].steps.len(), 100, "at most 100 steps are kept for a file");
    let values = step_values(&ops[0]);
    assert_eq!(values.first().map(String::as_str), Some("v6"), "the oldest steps were dropped");
    assert_eq!(values.last().map(String::as_str), Some("v105"), "the newest step is kept");

    let _ = std::fs::remove_dir_all(&dir);
}
