//! Recording operation history to `memory.yaml` (`local.memory.valid` / `maxfile`), the
//! view-only earlier-session rows in the history panel, and pruning records of missing files.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::accesskit::Role;
use egui::{Event, Modifiers, PointerButton, Pos2, vec2};
use egui_kittest::kittest::Queryable as _;
use gridcraft_engine::Session;
use gridcraft_engine::core::{CellRef, Value};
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

/// How many "Recorded" earlier-session rows the history panel draws: records with a document MD5
/// are buttons (rollback), old records without one are plain labels (view-only).
fn recorded_rows(h: &Harness) -> usize {
    // egui gives a plain Label its text as the accessible value (not the name); buttons carry it
    // as their name.
    h.query_all_by(|node| {
        (node.role() == Role::Label && node.value().is_some_and(|value| value.starts_with("Recorded")))
            || (node.role() == Role::Button && node.label().is_some_and(|label| label.starts_with("Recorded")))
    })
        .count()
}

/// How many live, clickable history rows mention "Enter Cell".
fn live_enter_rows(h: &Harness) -> usize {
    h.query_all_by(|node| {
        node.role() == Role::Button
            && node.label().is_some_and(|label| label.contains("Enter Cell") && !label.starts_with("Recorded"))
    })
        .count()
}

/// The text in A1 of the active workbook (empty text when the cell is empty).
fn a1_text(h: &Harness) -> String {
    let d = h.state().session.active().unwrap();
    match d.wb.sheet(0).unwrap().value(CellRef::parse("A1").unwrap()) {
        Value::Text(t) => t.to_string(),
        Value::Empty => String::new(),
        other => panic!("A1 is not text: {other:?}"),
    }
}

/// Clicks the centre of `pos` with the primary mouse button.
fn click_at(h: &mut Harness, pos: Pos2) {
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
}

/// The rectangle of the newest archived row that carries a recorded document MD5 (a button).
fn archived_button(h: &Harness) -> egui::Rect {
    h.query_all_by(|node| {
        node.role() == Role::Button && node.label().is_some_and(|label| label.starts_with("Recorded"))
    })
    .next()
    .expect("an archived row with a recorded MD5")
    .rect()
}

/// The `md5` recorded in a saved step JSON string.
fn step_md5(step: &str) -> String {
    let data: serde_json::Value = serde_json::from_str(step).unwrap_or_else(|e| panic!("bad step {step}: {e}"));
    data["md5"].as_str().unwrap_or_else(|| panic!("step has no md5: {step}")).to_string()
}

/// The `<md5>.json` snapshot file names under `history-snapshots/` (empty when the folder is
/// missing).
fn snapshot_files(dir: &Path) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    let Ok(entries) = std::fs::read_dir(dir.join("history-snapshots")) else { return out };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let Some(stem) = name.to_string_lossy().strip_suffix(".json") {
            out.insert(stem.to_string());
        }
    }
    out
}

/// The document MD5 of the active workbook.
fn current_md5(h: &Harness) -> String {
    gridcraft_engine::io::snapshot_md5(&h.state().session.active().unwrap().wb).unwrap()
}

#[test]
fn operations_are_recorded_when_enabled_and_reopen_as_clickable_records() {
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
    let md5_v3 = step_md5(&ops[0].steps[2]);
    assert_eq!(md5_v3.len(), 32, "each recorded step carries a 32-character document MD5");
    assert_eq!(current_md5(&h), md5_v3, "the last recorded step's MD5 is the state the document was left in");
    drop(h);

    // Reopening the file shows the recorded steps as clickable archived rows below the live
    // history (they carry a document MD5 and a snapshot).
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    assert_eq!(h.state_mut().history_json()["archived"], 3);
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    h.run_steps(2);
    assert_eq!(recorded_rows(&h), 3, "the three earlier-session steps are shown");
    assert_eq!(live_enter_rows(&h), 0, "earlier-session steps are archived rows, not live ones");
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

    search_archived_and_live_rows(&mut h);
    click_newest_archived_row_and_undo(&mut h, &md5_v3);

    let _ = std::fs::remove_dir_all(&dir);
}

/// Searching matches archived rows too; values are searched in the operation data as well.
fn search_archived_and_live_rows(h: &mut Harness) {
    h.state_mut().run("ui.history.search", serde_json::json!({"query": "\"B\":\"v1\""})).unwrap();
    h.run_steps(2);
    assert_eq!(recorded_rows(h), 1, "only the first archived step's new value matches");
    assert_eq!(live_enter_rows(h), 0);
    h.state_mut().run("ui.history.search", serde_json::json!({"query": "v4"})).unwrap();
    h.run_steps(2);
    assert_eq!(recorded_rows(h), 0, "the new value only matches the live step");
    assert_eq!(live_enter_rows(h), 1);
    h.state_mut().run("ui.history.search", serde_json::json!({"query": "enter cell"})).unwrap();
    h.run_steps(2);
    assert_eq!(recorded_rows(h), 3);
    assert_eq!(live_enter_rows(h), 1);
    h.state_mut().run("ui.history.search", serde_json::json!({"query": ""})).unwrap();
    h.run_steps(2);
}

/// Archived rows with a recorded MD5 are clickable: clicking the newest one rolls back to the
/// state after the step it records (v3), as one undoable live step.
fn click_newest_archived_row_and_undo(h: &mut Harness, md5_v3: &str) {
    let before = h.state_mut().history_json();
    let active_before = h.state().session.active().unwrap().selection.active;
    let row = archived_button(h);
    click_at(h, row.center());
    h.run_steps(3);
    let after = h.state_mut().history_json();
    assert_eq!(after["total"], before["total"].as_u64().unwrap() + 1, "the rollback adds one live step");
    assert_eq!(after["position"], after["total"], "the rollback step is current");
    assert_eq!(after["archived"], 3);
    assert_eq!(a1_text(h), "v3", "the newest archived row restores the value recorded after it");
    assert_eq!(current_md5(h), md5_v3, "the rolled-back document matches the archived state's MD5");
    assert!(h.state().session.active().unwrap().is_dirty(), "rolling back to an earlier state is an unsaved change");
    assert_eq!(h.state().session.active().unwrap().selection.active, active_before, "the selection is unchanged");
    assert!(h.state().dialog.is_none(), "a matching rollback opens no dialog");
    h.state_mut().run("edit.undo", serde_json::json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(a1_text(h), "v4", "Undo returns to the state before the rollback");
}

#[test]
fn recorded_steps_store_unique_md5s_snapshots_and_the_initial_state_md5() {
    let dir = temp_dir("snapshots");
    let alpha = dir.join("alpha.xlsx");
    write_book(&alpha);
    write_memory_setting(&dir, true, 5);
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(3);
    let initial = current_md5(&h);
    edit(&mut h, "A1", "v1");
    let after_v1 = current_md5(&h);
    edit(&mut h, "A1", "v2");
    let after_v2 = current_md5(&h);
    h.state().save_file_memory();

    let ops = saved_operations(&dir);
    assert_eq!(ops[0].steps.len(), 2);
    let first: serde_json::Value = serde_json::from_str(&ops[0].steps[0]).unwrap();
    let second: serde_json::Value = serde_json::from_str(&ops[0].steps[1]).unwrap();
    assert_eq!(first["md5"], after_v1.as_str(), "the first step records the state after it");
    assert_eq!(second["md5"], after_v2.as_str(), "the second step records the state after it");
    assert_eq!(first["initial_md5"], initial.as_str(), "the first step remembers the state before it");
    assert!(second.get("initial_md5").is_none(), "only the first step of a new record carries initial_md5");
    assert_ne!(after_v1, after_v2);
    let md5s: BTreeSet<String> = [after_v1, after_v2].into_iter().collect();
    assert_eq!(snapshot_files(&dir), md5s, "one snapshot file per recorded state");
    for md5 in &md5s {
        let bytes = std::fs::read(dir.join("history-snapshots").join(format!("{md5}.json"))).unwrap();
        assert_eq!(gridcraft_engine::io::md5_hex(&bytes), *md5, "snapshot {md5} hashes to its file name");
    }
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Records A1 = v1, v2, v3 in a first session, saves `memory.yaml`, and returns the MD5s of the
/// three recorded states and the file path.
fn recorded_three_steps(name: &str) -> (PathBuf, PathBuf, [String; 3]) {
    let dir = temp_dir(name);
    let alpha = dir.join("alpha.xlsx");
    write_book(&alpha);
    write_memory_setting(&dir, true, 5);
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(3);
    let mut md5s = Vec::new();
    for value in ["v1", "v2", "v3"] {
        edit(&mut h, "A1", value);
        md5s.push(current_md5(&h));
    }
    h.state().save_file_memory();
    let ops = saved_operations(&dir);
    let saved: Vec<String> = ops[0].steps.iter().map(|step| step_md5(step)).collect();
    assert_eq!(saved, md5s, "saved MD5s match the live states");
    drop(h);
    let md5s: [String; 3] = match md5s.try_into() {
        Ok(values) => values,
        Err(_) => panic!("three recorded md5s"),
    };
    (dir, alpha, md5s)
}

#[test]
fn recorded_states_roll_back_through_the_command_and_refuse_an_edited_document() {
    let (dir, alpha, [md5_v1, md5_v2, _md5_v3]) = recorded_three_steps("restore-command");
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(3);
    h.state_mut().run("selection.set", serde_json::json!({"range": "C3"})).unwrap();
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    h.run_steps(2);

    // Roll back to the oldest recorded state (v1) through the automation command.
    let out = h.state_mut().run("ui.history.restore", serde_json::json!({"md5": md5_v1})).unwrap();
    assert_eq!(out["restored"], md5_v1.as_str());
    assert_eq!(out["dirty"], true, "the restored state differs from the saved file");
    assert_eq!(out["archived"], 3, "the earlier-session records stay archived");
    assert_eq!(out["position"], 1, "the rollback is one new live step");
    assert_eq!(out["total"], 1);
    assert_eq!(out["steps"][1]["index"], 1);
    assert_eq!(out["steps"][1]["label"], "Restore Recorded State");
    assert_eq!(a1_text(&h), "v1");
    assert_eq!(current_md5(&h), md5_v1);
    assert_eq!(h.state().session.active().unwrap().selection.active, CellRef::parse("C3").unwrap(), "the selection is kept");
    assert_eq!(h.state().session.active().unwrap().path.as_deref(), alpha.to_str(), "the file path is kept");

    // Undo returns to the state before the rollback (the reopened blank file); Redo returns to v1.
    h.state_mut().run("edit.undo", serde_json::json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(a1_text(&h), "", "Undo returns to the state before the rollback");
    h.state_mut().run("edit.redo", serde_json::json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(a1_text(&h), "v1", "Redo restores the recorded state again");

    // Any recorded state can be rolled back to, not only the latest one.
    let out = h.state_mut().run("ui.history.restore", serde_json::json!({"md5": md5_v2})).unwrap();
    assert_eq!(out["restored"], md5_v2.as_str());
    assert_eq!(a1_text(&h), "v2");
    h.run_steps(2);
    assert_eq!(current_md5(&h), md5_v2, "the record has caught up with the restored state");

    // A document changed outside the recorded history no longer matches any recorded MD5:
    // the command refuses and the panel click reports the refusal without changing the cells.
    let doc = h.state_mut().session.active_mut().unwrap();
    std::sync::Arc::make_mut(&mut doc.wb)
        .sheet_mut(0)
        .unwrap()
        .set_value(CellRef::parse("A1").unwrap(), Value::Text("outside".into()));
    let outside = current_md5(&h);
    let err = h.state_mut().run("ui.history.restore", serde_json::json!({"md5": md5_v1})).unwrap_err();
    assert!(err.contains("cannot roll back"), "{err}");
    assert!(err.contains(&outside), "the refusal names the current document MD5: {err}");
    assert_eq!(a1_text(&h), "outside", "a refused rollback leaves the document alone");
    let row = archived_button(&h);
    click_at(&mut h, row.center());
    h.run_steps(3);
    let message = h.state().message.as_ref().map(|(_, text)| text.clone()).unwrap_or_default();
    assert!(message.contains("cannot roll back"), "the panel click alerts why the rollback was refused: {message}");
    assert_eq!(a1_text(&h), "outside", "the refused click leaves the document alone");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rollback_refuses_invalid_md5s_and_missing_or_damaged_snapshots() {
    let (dir, alpha, [md5_v1, md5_v2, _md5_v3]) = recorded_three_steps("restore-checks");
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(3);
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    h.run_steps(2);

    let invalid = h.state_mut().run("ui.history.restore", serde_json::json!({"md5": "not-an-md5"})).unwrap_err();
    assert!(invalid.contains("invalid recorded document md5"), "{invalid}");
    let unknown = "0".repeat(32);
    let unknown = h.state_mut().run("ui.history.restore", serde_json::json!({"md5": unknown})).unwrap_err();
    assert!(unknown.contains("no recorded step"), "{unknown}");
    assert_eq!(a1_text(&h), "", "refused rollbacks leave the document alone");

    // A recorded step whose snapshot file was removed cannot be rolled back to.
    let snapshot = dir.join("history-snapshots").join(format!("{md5_v1}.json"));
    let saved = std::fs::read(&snapshot).unwrap();
    std::fs::remove_file(&snapshot).unwrap();
    let missing = h.state_mut().run("ui.history.restore", serde_json::json!({"md5": md5_v1})).unwrap_err();
    assert!(missing.contains("missing"), "{missing}");
    assert_eq!(a1_text(&h), "", "a missing snapshot changes nothing");

    // A snapshot whose content no longer matches its MD5 is refused as damaged (and v2, whose
    // snapshot is intact, still rolls back).
    std::fs::write(&snapshot, b"{}").unwrap();
    let damaged = h.state_mut().run("ui.history.restore", serde_json::json!({"md5": md5_v1})).unwrap_err();
    assert!(damaged.contains("damaged"), "{damaged}");
    assert_eq!(a1_text(&h), "", "a damaged snapshot changes nothing");
    std::fs::write(&snapshot, saved).unwrap();
    let out = h.state_mut().run("ui.history.restore", serde_json::json!({"md5": md5_v2})).unwrap();
    assert_eq!(out["restored"], md5_v2.as_str());
    assert_eq!(a1_text(&h), "v2", "other intact snapshots still roll back");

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
    let initial = current_md5(&h);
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
    let appended: serde_json::Value = serde_json::from_str(&ops[0].steps[1]).unwrap();
    assert_eq!(
        appended["initial_md5"], initial.as_str(),
        "the first step with an MD5 in an old record also remembers the state before it"
    );
    assert_eq!(h.state_mut().history_json()["archived"], 1);
    assert_eq!(recorded_rows(&h), 1, "the earlier record is shown now");
    assert_eq!(live_enter_rows(&h), 1);

    // The earlier step has no recorded MD5 (it comes from an older version): it stays a
    // view-only label and clicking it changes nothing.
    let old_row = h
        .query_all_by(|node| node.role() == Role::Label && node.value().is_some_and(|value| value.starts_with("Recorded")))
        .next()
        .expect("the old archived row is a view-only label")
        .rect();
    click_at(&mut h, old_row.center());
    h.run_steps(2);
    assert_eq!(h.state_mut().history_json()["position"], 1, "clicking a view-only old record does not roll back");
    assert_eq!(a1_text(&h), "new", "the document is unchanged by a view-only old record");
    assert!(h.state().message.is_none(), "a view-only old record raises no error");
    assert!(h.state().dialog.is_none());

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
    let beta_md5 = step_md5(&ops[1].steps[0]);
    let kept_md5s: BTreeSet<String> =
        ops.iter().flat_map(|r| r.steps.iter().map(|s| step_md5(s))).collect();
    assert_eq!(snapshot_files(&dir), kept_md5s, "only snapshots of kept records remain (alpha's were cleaned up)");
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
    let remaining_md5s: BTreeSet<String> =
        ops.iter().flat_map(|r| r.steps.iter().map(|s| step_md5(s))).collect();
    assert!(!remaining_md5s.contains(&beta_md5), "the pruned record's MD5 is gone");
    assert_eq!(snapshot_files(&dir), remaining_md5s, "the pruned file's snapshots are cleaned up");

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
    let md5s: BTreeSet<String> = ops[0].steps.iter().map(|s| step_md5(s)).collect();
    assert_eq!(md5s.len(), 100, "each kept step has its own recorded state MD5");
    assert_eq!(snapshot_files(&dir), md5s, "snapshots of the dropped steps are cleaned up");

    let _ = std::fs::remove_dir_all(&dir);
}
