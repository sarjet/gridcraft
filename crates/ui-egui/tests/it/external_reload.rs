//! External saves (another program saved an open workbook): a clean workbook reloads from disk
//! and the status bar blinks a green "Reloaded <file>" hint right of Ready; a workbook with
//! unsaved edits is never replaced.

use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::{Color32, Shape, vec2};
use egui_kittest::kittest::Queryable as _;
use gridcraft_engine::Session;
use gridcraft_engine::core::{CellRef, Value};
use gridcraft_engine::model::Workbook;
use gridcraft_ui_egui::{Services, SheetApp};

use crate::common::{builder, harness_with, prepare};

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gridcraft-reload-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes a one-sheet workbook whose A1 holds `value` — as Excel would save it.
fn save_book(path: &Path, value: &str) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut wb = Workbook::new();
    wb.sheet_mut(0).unwrap().set_value(CellRef::parse("A1").unwrap(), Value::Text(value.into()));
    std::fs::write(path, gridcraft_xlsx::write_xlsx(&wb).unwrap()).unwrap();
}

fn attached_harness(dir: &Path) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    let mut app = prepare(SheetApp::new(session, Services::default()));
    app.attach_file_memory(dir.to_path_buf());
    harness_with(builder().with_size(vec2(1400.0, 860.0)), app, 4)
}

fn a1_text(h: &Harness) -> String {
    let d = h.state().session.active().unwrap();
    match d.wb.sheet(0).unwrap().value(CellRef::parse("A1").unwrap()) {
        Value::Text(t) => t.to_string(),
        other => panic!("A1 is not text: {other:?}"),
    }
}

/// Lets the 250 ms file watch poll (and, when needed, the confirmation poll) run.
fn poll_pause(h: &mut Harness) {
    std::thread::sleep(Duration::from_millis(320));
    h.run_steps(2);
}

fn green_hint_rects(h: &Harness) -> usize {
    let green = Color32::from_rgb(46, 125, 50);
    h.output()
        .shapes
        .iter()
        .filter(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == green))
        .count()
}

#[test]
fn an_external_save_reloads_a_clean_workbook_and_blinks_the_green_hint_three_times() {
    let dir = temp_dir("clean");
    let book = dir.join("report.xlsx");
    save_book(&book, "old");
    // A longer "on" phase than the default keeps the blink sampling reliable in the test; the
    // default timing itself is the same code with [100, 400, 3].
    std::fs::write(dir.join("setting.yaml"), "reload-hint: [150, 450, 3]\n").unwrap();
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(book.to_str().unwrap());
    h.run_steps(4);
    h.state_mut().run("selection.set", serde_json::json!({"range": "B2"})).unwrap();
    h.run_steps(2);
    poll_pause(&mut h);
    assert_eq!(h.state().file_list_json()["settings"]["reloadHint"], serde_json::json!({"on": 150, "off": 450, "count": 3}));

    // Excel saves the file with a new value.
    save_book(&book, "from excel");
    poll_pause(&mut h);
    assert_eq!(a1_text(&h), "old", "the first sighting only confirms the file stopped changing");
    poll_pause(&mut h);
    assert_eq!(a1_text(&h), "from excel", "the clean workbook reloaded from disk");
    assert!(!h.state().session.active().unwrap().is_dirty(), "a reloaded workbook is clean");
    assert_eq!(h.state().session.active().unwrap().selection.active, CellRef::parse("B2").unwrap(), "the selection survives the reload");
    assert_eq!(h.state_mut().history_json()["position"], 0, "the reload is a fresh baseline: no undo steps");
    let info = h.state().file_list_json();
    assert_eq!(info["reloadHint"]["file"], "report.xlsx");
    assert_eq!(info["reloadHint"]["active"], true);
    assert_eq!(info["reloadHint"]["visible"], true);

    // The status bar shows the message right of Ready, on a green background.
    h.run_steps(1);
    let hint = h.get_by_label("Reloaded report.xlsx").rect();
    let ready = h.get_by_label("Ready").rect();
    assert!(hint.left() >= ready.right() - 0.5, "the reload hint sits right of Ready: {hint:?} vs {ready:?}");
    assert!(green_hint_rects(&h) >= 1, "the reload hint has a green background");
    // Blink: three visible phases of 150 ms, 450 ms off between them, then the hint ends and the
    // ordinary path preview is back.
    let mut phases = 0;
    let mut was_on = false;
    let start = gridcraft_ui_egui::monotonic_ms();
    let mut saw_off = false;
    while gridcraft_ui_egui::monotonic_ms() - start < 2300.0 {
        let on = h.query_by_label("Reloaded report.xlsx").is_some();
        if on && !was_on {
            phases += 1;
        }
        if !on && was_on {
            saw_off = true;
        }
        was_on = on;
        std::thread::sleep(Duration::from_millis(25));
        h.run_steps(1);
    }
    assert_eq!(phases, 3, "reload-hint [150, 450, 3] blinks three times");
    assert!(saw_off, "the hint alternates on and off");
    assert!(h.query_by_label("Reloaded report.xlsx").is_none(), "the hint is gone after three flashes");
    assert!(h.state().file_list_json()["reloadHint"].is_null());
    assert!(green_hint_rects(&h) == 0, "no green status fill remains");
    let dir_text = format!("  [{}]", dir.display());
    h.get_by_label(&dir_text);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dirty_workbook_is_never_replaced_but_a_later_external_save_reloads_it() {
    let dir = temp_dir("dirty");
    let book = dir.join("report.xlsx");
    save_book(&book, "base");
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(book.to_str().unwrap());
    h.run_steps(4);
    poll_pause(&mut h);

    // An unsaved edit in GridCraft.
    h.state_mut().run("cell.set", serde_json::json!({"cell": "A1", "input": "mine"})).unwrap();
    h.run_steps(2);
    assert!(h.state().session.active().unwrap().is_dirty());

    // Excel saves the file meanwhile: the edited workbook is NOT replaced and no hint shows.
    save_book(&book, "excel wins?");
    poll_pause(&mut h);
    poll_pause(&mut h);
    assert_eq!(a1_text(&h), "mine", "unsaved edits stay");
    assert!(h.state().session.active().unwrap().is_dirty());
    assert!(h.state().file_list_json()["reloadHint"].is_null());

    // Saving GridCraft's version is this app's own save: the changed stamp is not an external
    // change, so nothing reloads and no hint blinks.
    h.state_mut().run("file.save", serde_json::json!({})).unwrap();
    h.run_steps(2);
    assert!(!h.state().session.active().unwrap().is_dirty());
    poll_pause(&mut h);
    poll_pause(&mut h);
    assert_eq!(a1_text(&h), "mine");
    assert!(h.state().file_list_json()["reloadHint"].is_null(), "our own save never blinks the reload hint");

    // Now clean, a later external save reloads.
    save_book(&book, "later");
    poll_pause(&mut h);
    poll_pause(&mut h);
    assert_eq!(a1_text(&h), "later");
    assert_eq!(h.state().file_list_json()["reloadHint"]["file"], "report.xlsx");
    h.run_steps(1);
    h.get_by_label("Reloaded report.xlsx");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn zero_flashes_and_short_blinks_follow_the_reload_hint_config() {
    let dir = temp_dir("timing");
    let book = dir.join("a.xlsx");
    save_book(&book, "one");
    // Zero flashes: the workbook reloads silently, no hint is started.
    std::fs::write(dir.join("setting.yaml"), "local:\n  display:\n    reload-hint: [100, 400, 0]\n").unwrap();
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(book.to_str().unwrap());
    h.run_steps(4);
    poll_pause(&mut h);
    save_book(&book, "two");
    poll_pause(&mut h);
    poll_pause(&mut h);
    assert_eq!(a1_text(&h), "two");
    assert!(h.state().file_list_json()["reloadHint"].is_null());

    // A short blink: [120, 120, 2] finishes within ~500 ms.
    std::fs::write(dir.join("setting.yaml"), "reload-hint: [120, 120, 2]\n").unwrap();
    h.state_mut().run("ui.fileList.reloadConfig", serde_json::json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(h.state().file_list_json()["settings"]["reloadHint"], serde_json::json!({"on": 120, "off": 120, "count": 2}));
    save_book(&book, "three");
    poll_pause(&mut h);
    poll_pause(&mut h);
    assert_eq!(a1_text(&h), "three");
    h.get_by_label_contains("Reloaded");
    std::thread::sleep(Duration::from_millis(700));
    h.run_steps(2);
    assert!(h.query_by_label_contains("Reloaded").is_none(), "the short blink is over");

    let _ = std::fs::remove_dir_all(&dir);
}
