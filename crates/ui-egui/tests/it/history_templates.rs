//! `display.history` templates: the user's `setting.yaml` layout (top-level `display:`), two-line
//! `modify` entries, `format` properties (font size, font, bold, ...), foreground/background
//! colours as nearest palette squares, and reloading the templates while the app runs.
//!
//! The test environment's pinned fonts carry no CJK faces, so this integration test uses ASCII
//! templates and values; the Chinese templates and translations are checked by the
//! `history_format` unit tests and by the real-app run (`verify-v15.py`).

use std::path::{Path, PathBuf};

use egui::accesskit::Role;
use egui::{Color32, Shape, vec2};
use egui_kittest::kittest::Queryable as _;
use gridcraft_engine::Session;
use gridcraft_ui_egui::{Services, SheetApp};

use crate::common::{builder, harness_with, prepare};

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gridcraft-history-templates-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn attached_harness(dir: &Path) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    let mut app = prepare(SheetApp::new(session, Services::default()));
    app.attach_file_memory(dir.to_path_buf());
    harness_with(builder().with_size(vec2(1500.0, 900.0)), app, 4)
}

fn row<'a>(h: &'a Harness, needle: &str) -> egui_kittest::Node<'a> {
    let wanted = needle.to_string();
    let mut nodes = h.query_all_by(move |node| node.role() == Role::Button && node.label().is_some_and(|label| label.contains(&wanted)));
    let first = nodes.next().unwrap_or_else(|| panic!("no history row mentions {needle:?}"));
    assert!(nodes.next().is_none(), "more than one history row mentions {needle:?}");
    first
}

fn row_label(h: &Harness, needle: &str) -> String {
    use egui_kittest::kittest::NodeT as _;
    row(h, needle).accesskit_node().label().unwrap_or_default()
}

fn squares(h: &Harness) -> Vec<Color32> {
    // Each description line is one laid-out galley; its colour squares are the runs of "■" in
    // the job's sections, each with the square colour as its text colour.
    let mut out = Vec::new();
    for s in &h.output().shapes {
        if let Shape::Text(t) = &s.shape {
            let text = t.galley.text();
            for section in &t.galley.job.sections {
                if text
                    .get(section.byte_range.start.0..section.byte_range.end.0)
                    .is_some_and(|run| run.contains('■'))
                {
                    out.push(section.format.color);
                }
            }
        }
    }
    out
}

const USER_SETTINGS: &str = "display:\n  filespace:\n    dock: left\n    hidetime: 0\n    margin: [2, 0, 3, 0]\n  warning-mdi: false\n  reload-hint: [1200, 400, 2]\n  history:\n    - {item: format, fmt: \"Format [{style}]: {A:^5} -> {B:<3}\"}\n    - {item: modify, fmt: \"{src}: {A:^5}\\n{dst}: {B:<3}\"}\n    - {item: forecolor, fmt: \"{src}: Fore Color {A} -> {B}\"}\n    - {item: backcolor, fmt: \"{src}: Back Color {A} -> {B}\"}\n";

/// Records the edits the templates describe: two value edits, a foreground and a background
/// colour, a font size, a font name and bold.
fn make_edits(h: &mut Harness) {
    for (id, params) in [
        ("cell.set", serde_json::json!({"cell": "A29", "input": "Old"})),
        ("cell.set", serde_json::json!({"cell": "A29", "input": "New"})),
        ("home.fontColor", serde_json::json!({"range": "A29", "color": "#FFC000"})),
        ("home.fillColor", serde_json::json!({"range": "A29", "color": "#FFFF00"})),
        ("home.fontSize", serde_json::json!({"range": "A29", "size": 18})),
        ("home.fontSize", serde_json::json!({"range": "A29", "size": 19})),
        ("home.fontName", serde_json::json!({"range": "A29", "name": "Arial"})),
        ("home.fontName", serde_json::json!({"range": "A29", "name": "Courier"})),
        ("home.bold", serde_json::json!({"range": "A29", "on": true})),
    ] {
        h.state_mut().run(id, params).unwrap();
    }
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    h.run_steps(4);
}

fn check_user_templates(h: &Harness) {
    // modify: two lines, old value under the source cell and new value under the destination.
    let edit = row_label(h, "A29:  Old");
    assert!(edit.contains("#2"), "the second edit is step 2: {edit}");
    assert!(edit.contains("— A29: New"), "the new value is its own line under dst: {edit}");
    assert!(!edit.contains("Old -> New"), "the old one-line form is gone: {edit}");
    let first = row_label(h, "A29: (empty)");
    assert!(first.contains("— A29: Old"), "the first edit's new value is its own line: {first}");

    // forecolor/backcolor: nearest palette squares (white for automatic -> orange / yellow).
    let fore = row_label(h, "Fore Color");
    assert!(fore.contains("A29: Fore Color white -> orange (#FFC000)"), "foreground colour line: {fore}");
    let back = row_label(h, "Back Color");
    assert!(back.contains("A29: Back Color white -> yellow (#FFFF00)"), "background colour line: {back}");

    // format: font size, font name and bold, with {style} and the values padded to width.
    let size = row_label(h, "19pt");
    assert!(size.contains("Format [Font Size]:"), "font size style: {size}");
    assert!(size.contains("18pt  -> 19pt"), "18pt padded to {{A:^5}} then -> 19pt: {size}");
    let font = row_label(h, "Courier");
    assert!(font.contains("Format [Font]: Arial -> Courier"), "font name change: {font}");
    let bold = row_label(h, "-> On");
    assert!(bold.contains("Format [Bold]:"), "bold style: {bold}");
    assert!(bold.contains("Off") && bold.contains("-> On"), "bold Off -> On: {bold}");

    // The colour squares are painted: orange and yellow squares, and the white square for the
    // automatic old colour (slightly grey on the light theme so it stays visible).
    let painted = squares(h);
    assert!(painted.contains(&Color32::from_rgb(255, 152, 0)), "orange foreground square: {painted:?}");
    assert!(painted.contains(&Color32::from_rgb(255, 235, 59)), "yellow background square: {painted:?}");
    assert!(painted.contains(&Color32::from_rgb(205, 205, 205)), "white (automatic) square: {painted:?}");
}

#[test]
fn the_user_history_templates_render_two_line_edits_styles_and_colour_squares() {
    let dir = temp_dir("render");
    std::fs::write(dir.join("setting.yaml"), USER_SETTINGS).unwrap();
    let mut h = attached_harness(&dir);

    // Top-level `display:` is read: filespace, reload-hint and the template list.
    let info = h.state().file_list_json();
    assert_eq!(info["settings"]["filespace"]["margin"], serde_json::json!([2, 0, 3, 0]), "top-level display.filespace.margin");
    assert_eq!(info["settings"]["reloadHint"], serde_json::json!({"on": 1200, "off": 400, "count": 2}), "top-level display.reload-hint");
    let formats = info["settings"]["historyFormats"].as_array().unwrap();
    assert_eq!(formats.len(), 4);
    assert_eq!(formats[0]["item"], "format");
    assert_eq!(formats[2]["fmt"], "{src}: Fore Color {A} -> {B}");

    make_edits(&mut h);
    check_user_templates(&h);

    // Templates reload from setting.yaml while the app runs, and items without an override keep
    // their built-in defaults (the two-line modify default and the ✔/☑ colour templates).
    std::fs::write(
        dir.join("setting.yaml"),
        "display:\n  history:\n    - {item: modify, fmt: \"{src} [{A}] => [{B}]\"}\n",
    )
    .unwrap();
    h.state_mut().force_config_poll();
    h.run_steps(3);
    let info = h.state().file_list_json();
    assert_eq!(info["settings"]["historyFormats"].as_array().unwrap().len(), 1);
    assert_eq!(info["settings"]["historyFormats"][0]["fmt"], "{src} [{A}] => [{B}]");
    let changed = row_label(&h, "A29 [Old] => [New]");
    assert!(changed.contains("#2"), "the reloaded modify template is in use: {changed}");
    assert!(h.query_by_label_contains("A29:  Old").is_none(), "the old template is gone");
    let fore = row_label(&h, "Foreground Color");
    assert!(fore.contains("A29: ✔Foreground Color white -> orange (#FFC000)"), "forecolor keeps its built-in default: {fore}");
    let size = row_label(&h, "19pt");
    assert!(size.contains("Format [Font Size]: 18pt -> 19pt"), "format keeps its built-in default: {size}");

    let _ = std::fs::remove_dir_all(&dir);
}
