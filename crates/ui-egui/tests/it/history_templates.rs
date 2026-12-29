//! `display.history` templates: two-line edits, `{src:^8}`/`{dst:^8}` padding, `{CellText[0:7]}`
//! previews (first 8 characters), combined copy/cut entries, clear as the delete item, format
//! properties and colour squares, top-level `display:` settings, and reloading the templates.
//!
//! The test environment's pinned fonts carry no CJK faces, so this integration test uses ASCII
//! text and values; the Chinese templates and translations are checked by the `history_format`
//! unit tests and by the real-app run (`verify-v16.py`).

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

/// The user's template style: padded source/destination cell references, two-line value edits
/// and colour items, `{CellText[0:7]}` previews on copy/cut/clear, format properties. Foreground
/// colour uses "Fore Color" here because the pinned test fonts have no paintbrush glyph.
const USER_SETTINGS: &str = "display:\n  filespace:\n    dock: left\n    hidetime: 0\n    margin: [2, 0, 3, 0]\n  warning-mdi: false\n  reload-hint: [1200, 400, 2]\n  history:\n    - {item: format, fmt: \"Format [{style}]: {A:^5} -> {B:<3}\"}\n    - {item: modify, fmt: \"{src:^8}: {A:^5}\\n{dst:^8}: {B:<3}\"}\n    - {item: forecolor, fmt: \"{src}: Fore Color {A} -> {B}\"}\n    - {item: backcolor, fmt: \"{src}: Back Color {A} -> {B}\"}\n    - {item: copy, fmt: \"{src:^8}: 📄Copy {CellText[0:7]}...\\n{dst:^8}: 📋Paste\"}\n    - {item: cut, fmt: \"{src:^8}: ✂️Cut {CellText[0:7]}...\\n{dst:^8}: 📋Paste\"}\n    - {item: delete, fmt: \"{src:^8}: 🗑️Clear {CellText[0:7]}...\"}\n";

/// Records the edits the templates describe: a copied and a cut range, clearing it, two value
/// edits of A29, a foreground/background colour, a font size, a font name, bold and italic.
fn make_edits(h: &mut Harness) {
    for (id, params) in [
        (
            "range.setValues",
            serde_json::json!({"range": "A1", "values": [["Hello", "World"], ["foo", "bar"], ["baz", "qux"]]}),
        ),
        ("edit.copy", serde_json::json!({"range": "A1:B3"})),
        ("edit.paste", serde_json::json!({"at": "D1"})),
        ("edit.cut", serde_json::json!({"range": "A1:B3"})),
        ("edit.paste", serde_json::json!({"at": "G1"})),
        ("edit.clearContents", serde_json::json!({"range": "G1:H3"})),
        ("cell.set", serde_json::json!({"cell": "A29", "input": "Old"})),
        ("cell.set", serde_json::json!({"cell": "A29", "input": "New"})),
        ("home.fontColor", serde_json::json!({"range": "A29", "color": "#FFC000"})),
        ("home.fillColor", serde_json::json!({"range": "A29", "color": "#FFFF00"})),
        ("home.fontSize", serde_json::json!({"range": "A29", "size": 18})),
        ("home.fontSize", serde_json::json!({"range": "A29", "size": 19})),
        ("home.fontName", serde_json::json!({"range": "A29", "name": "Arial"})),
        ("home.fontName", serde_json::json!({"range": "A29", "name": "Courier"})),
        ("home.bold", serde_json::json!({"range": "A29", "on": true})),
        ("home.italic", serde_json::json!({"range": "A29", "on": true})),
    ] {
        h.state_mut().run(id, params).unwrap();
    }
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    h.run_steps(4);
}

fn check_copy_cut_clear_rows(h: &Harness) {
    // Copy: one entry, source line with the first 8 characters of the copied text and the
    // destination line, both references padded to 8 characters.
    let copy = row_label(h, "📄Copy Hello Wo...");
    assert!(copy.contains("#2"), "the copy-paste is step 2: {copy}");
    assert!(copy.contains(" A1:B3  : 📄Copy Hello Wo..."), "source and text preview: {copy}");
    assert!(copy.contains("D1:E3") && copy.contains("📋Paste"), "destination paste line: {copy}");
    // Cut: 剪切/剪切 source and destination too.
    let cut = row_label(h, "✂Cut Hello Wo...");
    assert!(cut.contains("#3"), "the cut-paste is step 3: {cut}");
    assert!(cut.contains("G1:H3") && cut.contains("📋Paste"), "cut destination: {cut}");
    // Clearing cells uses the delete item and previews what was cleared (the cut cells in G1:H3).
    let cleared = row_label(h, "🗑Clear Hello Wo...");
    assert!(cleared.contains("#4"), "the clear is step 4: {cleared}");
    assert!(cleared.contains(" G1:H3  : 🗑Clear Hello Wo..."), "cleared range and text preview: {cleared}");
}

fn check_value_style_colour_rows(h: &Harness) {
    // modify: two lines with padded cell references; old value under {src}, new under {dst}.
    let edit = row_label(h, "  A29   :  Old");
    assert!(edit.contains("#6"), "the second edit is step 6: {edit}");
    assert!(edit.contains(": New"), "the new value is its own line under dst: {edit}");
    assert!(!edit.contains("Old -> New"), "the old one-line form is gone: {edit}");
    let first = row_label(h, "  A29   : (empty)");
    assert!(first.contains("—   A29   : Old"), "the first edit's new value is its own line: {first}");

    // forecolor/backcolor: nearest palette squares (white for automatic -> orange / yellow).
    let fore = row_label(h, "Fore Color");
    assert!(fore.contains("A29: Fore Color white -> orange (#FFC000)"), "foreground colour line: {fore}");
    let back = row_label(h, "Back Color");
    assert!(back.contains("A29: Back Color white -> yellow (#FFFF00)"), "background colour line: {back}");

    // format: font size, font name, bold and italic, with {style} and the values padded to width.
    let size = row_label(h, "19pt");
    assert!(size.contains("Format [Font Size]:"), "font size style: {size}");
    assert!(size.contains("18pt  -> 19pt"), "18pt padded to {{A:^5}} then -> 19pt: {size}");
    let font = row_label(h, "Courier");
    assert!(font.contains("Format [Font]: Arial -> Courier"), "font name change: {font}");
    let bold = row_label(h, "Bold");
    assert!(bold.contains("Format [Bold]:") && bold.contains("Off") && bold.contains("-> On"), "bold Off -> On: {bold}");
    let italic = row_label(h, "Italic");
    assert!(italic.contains("Format [Italic]:") && italic.contains("-> On"), "italic Off -> On: {italic}");
}

fn check_squares(h: &Harness) {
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
    assert_eq!(formats.len(), 7);
    assert_eq!(formats[0]["item"], "format");
    assert_eq!(formats[4]["item"], "copy");
    assert_eq!(formats[4]["fmt"], "{src:^8}: 📄Copy {CellText[0:7]}...\n{dst:^8}: 📋Paste");

    make_edits(&mut h);
    check_copy_cut_clear_rows(&h);
    check_value_style_colour_rows(&h);
    check_squares(&h);

    // Jumping to the copy-paste step focuses its destination (D1:E3).
    let total = h.state_mut().history_json()["total"].as_u64().unwrap();
    let back = h.state_mut().run("ui.history.go", serde_json::json!({"step": 2})).unwrap();
    assert_eq!(back["focus"], serde_json::json!({"sheet": "Sheet1", "range": "D1:E3"}), "a copy-paste step focuses its destination");
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().selection.a1(), "D1:E3");
    h.state_mut().run("ui.history.go", serde_json::json!({"step": total})).unwrap();
    h.run_steps(3);

    // Templates reload from setting.yaml while the app runs, and items without an override keep
    // their built-in defaults (two-line modify, two-line copy/cut, ✔ colour templates, delete).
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
    assert!(changed.contains("#6"), "the reloaded modify template is in use: {changed}");
    assert!(h.query_by_label_contains("  A29   :  Old").is_none(), "the old template is gone");
    let copy = row_label(&h, "A1:B3: Copy");
    assert!(copy.contains("D1:E3: Paste"), "the built-in copy default shows the destination too: {copy}");
    let fore = row_label(&h, "Foreground Color");
    assert!(fore.contains("A29: ✔Foreground Color white -> orange (#FFC000)"), "forecolor keeps its built-in default: {fore}");
    let size = row_label(&h, "19pt");
    assert!(size.contains("Format [Font Size]: 18pt -> 19pt"), "format keeps its built-in default: {size}");
    let cleared = row_label(&h, "G1:H3: Delete");
    assert!(cleared.contains("#4"), "clear keeps the built-in delete template: {cleared}");

    let _ = std::fs::remove_dir_all(&dir);
}
