//! `setting.yaml`: `filespace.margin`, `favourite.list` with `fontcolor`/`backcolor` and
//! `{path.*}` patterns, `reload-hint`, the configured directory indentation, and reloading the
//! configuration while the app runs.

use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::accesskit::Role;
use egui::{Color32, Shape, vec2};
use egui_kittest::kittest::Queryable as _;
use gridcraft_engine::Session;
use gridcraft_engine::model::Workbook;
use gridcraft_ui_egui::{Services, SheetApp};

use crate::common::{builder, harness_with, prepare};

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gridcraft-config-ui-{name}-{}", std::process::id()));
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
    harness_with(builder().with_size(vec2(1400.0, 860.0)), app, 4)
}

/// A painted text shape wholly inside `row`, with its colour and rectangle.
fn text_in_row(h: &Harness, row: egui::Rect, text: &str) -> Option<(Color32, egui::Rect)> {
    h.output().shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == text => {
            let rect = t.visual_bounding_rect();
            (row.expand(2.0).contains(rect.center()) && rect.left() >= row.left() - 2.0).then_some((t.fallback_color, rect))
        }
        _ => None,
    })
}

fn filled_rects_in(h: &Harness, row: egui::Rect, colour: Color32) -> usize {
    h.output()
        .shapes
        .iter()
        .filter(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == colour && row.contains(r.rect.center())))
        .count()
}

fn settings_yaml(lib: &Path, margin: &str, dir_template: &str, reload_hint: &str, colours: (&str, &str), list: bool) -> String {
    let fav_list = if list {
        format!(
            "    list:\n      - {{ fontcolor: \"{}\", backcolor: \"{}\", file: \"{{path.drive1}}/e*.xlsx\" }}\n      - {{ backcolor: \"#112233\", file: \"{{path.drive1}}/e2.xlsx\" }}\n      - {{ file: \"{{pwd}}/e3.xlsx\" }}\n      - {{ file: \"{{path.drive1}}/other.xlsx\" }}\n",
            colours.0, colours.1
        )
    } else {
        String::new()
    };
    // Forward slashes avoid YAML double-quote escapes (\t, \n, ...) in temp paths; the expansion
    // turns them into the OS separator.
    format!(
        "local:\n  display:\n    filespace:\n      dock: left\n      hidetime: 0\n      margin: {margin}\n  opened:\n    name: \"{{fne}}\"\n    dir:  \"{dir_template}\"\n  history:\n    name: \"{{fne}}\"\n    dir:  \"{dir_template}\"\n  favourite:\n    name: \"{{fne}}\"\n    dir:  \"{dir_template}\"\n{fav_list}  path:\n    drive1: \"{}\"\nreload-hint: {reload_hint}\n",
        lib.display().to_string().replace('\\', "/")
    )
}

fn open_other(h: &mut Harness, lib: &Path) {
    h.state_mut().open_path(lib.join("other.xlsx").to_str().unwrap());
    h.run_steps(4);
}

fn check_settings(h: &Harness, lib: &Path) -> String {
    let info = h.state().file_list_json();
    assert_eq!(info["settings"]["filespace"]["margin"], serde_json::json!([3, 2, 5, 4]));
    assert_eq!(info["settings"]["reloadHint"], serde_json::json!({"on": 150, "off": 450, "count": 3}));
    assert_eq!(
        info["settings"]["paths"]["drive1"],
        serde_json::json!(lib.display().to_string().replace('\\', "/")),
        "local.path keeps the value as written"
    );
    assert_eq!(info["settings"]["favouriteList"].as_array().unwrap().len(), 4);
    assert_eq!(info["settings"]["favouriteList"][0]["fontColor"], "#000000");
    assert_eq!(info["settings"]["favouriteList"][0]["backColor"], "#009933");

    // The configured directory template's leading spaces are kept in the rows and in the status
    // bar's path preview right of Ready.
    let dir_text = format!("  [{}]", lib.display());
    let opened = h.state().file_open_entries();
    assert_eq!(opened[0].name, "other.xlsx");
    assert_eq!(opened[0].dir.as_deref(), Some(dir_text.as_str()));
    assert_eq!(opened[0].label, format!("other.xlsx {dir_text}"));
    assert_eq!(h.state().file_list.hint_dir(), Some(dir_text.as_str()));
    h.get_by_label(&dir_text);
    dir_text
}

fn check_favourites(h: &Harness) {
    // Favourites from setting.yaml come first, in list order, glob-expanded and de-duplicated;
    // the second rule's e2 match, the {pwd} copy and the plain rule add nothing new.
    let favs = h.state().file_favourite_entries();
    let names: Vec<&str> = favs.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["e1.xlsx", "e2.xlsx", "e3.xlsx", "other.xlsx"], "the drive1 e*.xlsx glob, sorted by name, then the plain rule");
    assert!(favs.iter().all(|e| e.from_config));
    assert_eq!(favs[0].font_color, Some([0, 0, 0]));
    assert_eq!(favs[0].back_color, Some([0, 0x99, 0x33]));
    assert_eq!(favs[1].back_color, Some([0, 0x99, 0x33]), "the first matching rule wins");
    assert_eq!(favs[2].back_color, Some([0, 0x99, 0x33]), "e3 is in the glob, so the glob's colours apply");
    assert_eq!(favs[3].font_color, None, "no fontcolor: the theme's normal text colour");
    assert_eq!(favs[3].back_color, None);
    let fav_json = h.state().file_list_json();
    assert_eq!(fav_json["favourite"][0]["fontColor"], "#000000");
    assert_eq!(fav_json["favourite"][0]["backColor"], "#009933");
    assert_eq!(fav_json["favourite"][0]["fromConfig"], true);
}

/// The green background and the dark font colour are painted on the first favourite row; returns
/// the name's left edge for the margin comparison.
fn check_favourite_paint(h: &Harness) -> f32 {
    let favs = h.state().file_favourite_entries();
    let row = h.get_by_role_and_label(Role::Button, &favs[0].label).rect();
    let green = Color32::from_rgb(0, 0x99, 0x33);
    assert!(filled_rects_in(h, row, green) >= 1, "the backcolor fills the favourite row");
    let (name_colour, name_rect) = text_in_row(h, row, "e1.xlsx").expect("the favourite row paints its name");
    assert_eq!(name_colour, Color32::from_rgb(0, 0, 0), "the fontcolor is used for the name");
    name_rect.left()
}

/// Margin [top, right, bottom, left] = [3, 2, 5, 4]: the gap between two items grows by top+bottom
/// (8 px) and the content starts 4 px further right than with no margin.
fn check_margin(h: &Harness, plain: &Harness, name_left: f32) {
    let favs = h.state().file_favourite_entries();
    let row = h.get_by_role_and_label(Role::Button, &favs[0].label).rect();
    let next = h.get_by_role_and_label(Role::Button, &favs[1].label).rect();
    let plain_row = plain.get_by_role_and_label(Role::Button, &favs[0].label).rect();
    let next_plain = plain.get_by_role_and_label(Role::Button, &favs[1].label).rect();
    let (_, plain_name) = text_in_row(plain, plain_row, "e1.xlsx").expect("plain row paints its name");
    assert!((next.top() - row.bottom() - (next_plain.top() - plain_row.bottom()) - 8.0).abs() <= 0.6, "margin top+bottom adds 8 px of spacing");
    assert!((name_left - plain_name.left() - 4.0).abs() <= 0.6, "margin left shifts the content by 4 px");
}

fn check_reload_edit(h: &mut Harness, app_dir: &Path, lib: &Path) {
    // Editing setting.yaml takes effect while the app runs (no restart): the margin goes away,
    // the directory indentation and colours change, the favourite list empties.
    let before_label = h.state().file_open_entries()[0].label.clone();
    // The same file can also be pinned in Favourite with the same formatted label; the open row
    // is the topmost one.
    let wanted = before_label.clone();
    let before_row = h
        .query_all_by(move |node| node.role() == Role::Button && node.label().is_some_and(|label| label == wanted))
        .map(|node| node.rect())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("the open row");
    let (_, name_before) = text_in_row(h, before_row, "other.xlsx").expect("the open row paints its name before the reload");
    std::fs::write(app_dir.join("setting.yaml"), settings_yaml(lib, "[0, 0, 0, 0]", "[{dir}]", "[60, 120, 2]", ("#ff0000", "#0000ff"), false)).unwrap();
    // No explicit reload call: the 400 ms config poll reads the edit on its own.
    std::thread::sleep(Duration::from_millis(500));
    h.run_steps(3);
    let info = h.state().file_list_json();
    assert_eq!(info["settings"]["filespace"]["margin"], serde_json::json!([0, 0, 0, 0]));
    assert_eq!(info["settings"]["reloadHint"], serde_json::json!({"on": 60, "off": 120, "count": 2}));
    assert!(info["settings"]["favouriteList"].as_array().unwrap().is_empty(), "no list means no configured favourites");
    let bare_dir = format!("[{}]", lib.display());
    let opened = h.state().file_open_entries();
    assert_eq!(opened[0].dir.as_deref(), Some(bare_dir.as_str()), "dir: \"[{{dir}}]\" has no leading spaces");
    assert_eq!(opened[0].label, format!("other.xlsx {bare_dir}"));
    assert_eq!(h.state().file_list.hint_dir(), Some(bare_dir.as_str()));
    assert!(h.state().file_favourite_entries().is_empty());
    h.run_steps(2);
    let row = h.get_by_role_and_label(Role::Button, &format!("other.xlsx {bare_dir}")).rect();
    let (_, name_after) = text_in_row(h, row, "other.xlsx").expect("the open row paints its name");
    assert!((name_before.left() - name_after.left() - 4.0).abs() <= 0.6, "the 4 px left margin is gone after the reload");
}

fn check_reload_command(h: &mut Harness, app_dir: &Path, lib: &Path, dir_text: &str) {
    // `ui.fileList.reloadConfig` reads an edit immediately (agents and the menu use it).
    let second = settings_yaml(lib, "[1, 0, 1, 0]", "  [{dir}]", "[100, 400, 3]", ("#000000", "#009933"), true);
    std::fs::write(app_dir.join("setting.yaml"), &second).unwrap();
    let reloaded = h.state_mut().run("ui.fileList.reloadConfig", serde_json::json!({})).unwrap();
    assert_eq!(reloaded["settings"]["filespace"]["margin"], serde_json::json!([1, 0, 1, 0]));
    assert_eq!(reloaded["settings"]["reloadHint"], serde_json::json!({"on": 100, "off": 400, "count": 3}));
    assert_eq!(reloaded["settings"]["favouriteList"].as_array().unwrap().len(), 4);
    h.run_steps(2);
    assert_eq!(h.state().file_open_entries()[0].dir.as_deref(), Some(dir_text));
    assert_eq!(h.state().file_favourite_entries().len(), 4);
}

#[test]
fn margin_favourite_colours_and_dir_spaces_render_and_reload_from_setting_yaml() {
    let root = temp_dir("render");
    let app_dir = root.join("app");
    let lib = root.join("lib");
    std::fs::create_dir_all(&app_dir).unwrap();
    for name in ["e1.xlsx", "e2.xlsx", "e3.xlsx", "other.xlsx"] {
        write_book(&lib.join(name));
    }
    let settings = settings_yaml(&lib, "[3, 2, 5, 4]", "  [{dir}]", "[150, 450, 3]", ("#000000", "#009933"), true);
    std::fs::write(app_dir.join("setting.yaml"), &settings).unwrap();

    // The same files with the default (zero) margin, to compare item geometry against.
    let plain_dir = root.join("plain");
    std::fs::create_dir_all(&plain_dir).unwrap();
    std::fs::write(plain_dir.join("setting.yaml"), settings_yaml(&lib, "[0, 0, 0, 0]", "  [{dir}]", "[150, 450, 3]", ("#000000", "#009933"), true)).unwrap();

    let mut h = attached_harness(&app_dir);
    open_other(&mut h, &lib);
    let dir_text = check_settings(&h, &lib);
    check_favourites(&h);
    h.run_steps(2);
    let name_left = check_favourite_paint(&h);

    let mut plain = attached_harness(&plain_dir);
    open_other(&mut plain, &lib);
    plain.run_steps(2);
    check_margin(&h, &plain, name_left);

    check_reload_edit(&mut h, &app_dir, &lib);
    check_reload_command(&mut h, &app_dir, &lib, &dir_text);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_starred_favourite_still_sits_after_the_configured_ones() {
    let root = temp_dir("star");
    let app_dir = root.join("app");
    let lib = root.join("lib");
    std::fs::create_dir_all(&app_dir).unwrap();
    for name in ["e1.xlsx", "e2.xlsx", "e3.xlsx", "pinned.xlsx"] {
        write_book(&lib.join(name));
    }
    std::fs::write(app_dir.join("setting.yaml"), settings_yaml(&lib, "[0, 0, 0, 0]", "[{dir}]", "[100, 400, 3]", ("#000000", "#009933"), true)).unwrap();
    let mut h = attached_harness(&app_dir);
    h.state_mut().open_path(lib.join("pinned.xlsx").to_str().unwrap());
    h.run_steps(4);
    // Star the open file: it joins the favourite list after the configured e1..e3 rows.
    let pinned_label = h.state().file_open_entries()[0].label.clone();
    h.get_by_role_and_label(Role::Button, "Add pinned.xlsx to favourites").click();
    h.run_steps(3);
    let favs = h.state().file_favourite_entries();
    let names: Vec<&str> = favs.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["e1.xlsx", "e2.xlsx", "e3.xlsx", "pinned.xlsx"]);
    assert!(!favs[3].from_config);
    assert!(h.state().file_list_is_favourite(lib.join("e1.xlsx").to_str().unwrap()));
    assert!(h.state().file_list_is_favourite(lib.join("pinned.xlsx").to_str().unwrap()));
    // The configured row has no unstar button; the starred row does.
    assert!(h.query_by_role_and_label(Role::Button, "Remove e1.xlsx from favourites").is_none());
    assert_eq!(
        h.get_all_by_role_and_label(Role::Button, "Remove pinned.xlsx from favourites").count(),
        2,
        "the open row's star and the favourite row's unstar button"
    );
    let _ = pinned_label;
    let _ = std::fs::remove_dir_all(&root);
}
