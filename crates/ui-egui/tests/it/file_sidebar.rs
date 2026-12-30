//! The left file list: open workbooks above, file history below.
//!
//! These tests attach a temporary folder as the executable's folder (the desktop shell does this
//! beside the real executable), so they can inspect the YAML files and drive the real controls.

use std::path::{Path, PathBuf};

use egui::accesskit::Role;
use egui::{Color32, Event, Modifiers, PointerButton, Pos2, Rect, Shape, pos2, vec2};
use egui_kittest::kittest::Queryable as _;
use gridcraft_engine::Session;
use gridcraft_engine::model::Workbook;
use gridcraft_ui_egui::file_memory::{self, Formats, Memory};
use gridcraft_ui_egui::theme::Tokens;
use gridcraft_ui_egui::{Services, SheetApp};

use crate::common::{builder, harness_with, prepare};

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gridcraft-file-list-{name}-{}", std::process::id()));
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

fn attached_harness_with(builder: egui_kittest::HarnessBuilder<SheetApp>, dir: &Path) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    let mut app = prepare(SheetApp::new(session, Services::default()));
    app.attach_file_memory(dir.to_path_buf());
    harness_with(builder, app, 4)
}

fn attached_harness(dir: &Path) -> Harness {
    attached_harness_with(builder().with_size(vec2(1280.0, 820.0)), dir)
}

/// The accessible name of an item under the default `setting.yaml` row formats.
fn label(path: &Path) -> String {
    file_memory::RowFormat::default().label(path.to_str().unwrap())
}

/// A painted text shape wholly inside `row`, with its colour and rectangle.
fn text_in_row(h: &Harness, row: Rect, text: &str) -> Option<(Color32, Rect)> {
    h.output().shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == text => {
            let rect = t.visual_bounding_rect();
            (row.expand(2.0).contains(rect.center()) && rect.left() >= row.left() - 2.0).then_some((t.fallback_color, rect))
        }
        _ => None,
    })
}

/// Painted line paths (icon strokes) lying inside `rect`.
fn paths_in(h: &Harness, rect: Rect) -> usize {
    h.output()
        .shapes
        .iter()
        .filter(|s| match &s.shape {
            Shape::Path(p) => !p.points.is_empty() && p.points.iter().all(|pt| rect.contains(*pt)),
            Shape::LineSegment { points, .. } => points.iter().all(|pt| rect.contains(*pt)),
            _ => false,
        })
        .count()
}

fn drag(h: &mut Harness, from: Pos2, to: Pos2) {
    h.input_mut().events.extend([
        Event::PointerMoved(from),
        Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
    ]);
    h.step();
    for i in 1..=8 {
        h.input_mut().events.push(Event::PointerMoved(from + (to - from) * (i as f32 / 8.0)));
        h.step();
    }
    h.input_mut().events.push(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(10);
}

/// A mouse-wheel scroll at `at`, with the pointer resting there.
fn wheel(h: &mut Harness, at: Pos2, delta: egui::Vec2) {
    h.input_mut().events.push(Event::PointerMoved(at));
    h.run_steps(2);
    h.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(30);
}

#[test]
fn default_setting_and_memory_are_created_beside_the_executable() {
    let dir = temp_dir("defaults");
    let h = attached_harness(&dir);
    assert!(h.state().file_list.attached());
    let setting = std::fs::read_to_string(dir.join("setting.yaml")).unwrap();
    assert!(setting.contains("local:"));
    assert!(setting.contains("warning-mdi"));
    assert!(setting.contains("name: \"{fne}\""));
    assert!(setting.contains("dir:  \"  [{dir}]\""));
    assert_eq!(file_memory::parse_settings(&setting), Formats::default());
    assert_eq!(std::fs::read_to_string(dir.join("memory.yaml")).unwrap(), "history: []\n");
    // The new blank workbook is listed under Open files by its title, without a path or directory.
    let opened = &h.state().file_list_json()["opened"];
    assert_eq!(opened.as_array().unwrap().len(), 1);
    assert_eq!(opened[0]["name"], "Book1");
    assert_eq!(opened[0]["label"], "Book1");
    assert!(opened[0]["path"].is_null());
    assert!(opened[0]["dir"].is_null());
    assert_eq!(opened[0]["active"], true);
    assert!(h.state().file_list.hint_name().is_some());
    assert_eq!(h.state().file_list.hint_dir(), None);
    h.get_by_label("Files");
    h.get_by_label("Open files");
    h.get_by_label("History");
    h.get_by_label("No file history yet.");
    h.get_by_role_and_label(Role::Button, "Book1");
    h.get_by_role_and_label(Role::Button, "Close Book1");
    h.get_by_role_and_label(Role::Button, "Open Book1 in a new window");
    assert!(h.query_by_role_and_label(Role::Button, "Move to this file").is_none(), "clicking an item opens it; there is no separate Move button");
    assert!(h.query_by_label("[x]").is_none(), "the close control is an icon, not the text [x]");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pre_existing_history_is_read_at_startup_and_clicking_it_opens_in_the_window() {
    let dir = temp_dir("history-startup");
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    write_book(&alpha);
    write_book(&beta);
    let custom = "local:\n  opened:\n    name: \"OPEN {fn}.{e} @\"\n    dir: \"{dir}\"\n  history:\n    name: \"HIST {fne} @\"\n    dir: \"{dir}\"\n";
    std::fs::write(dir.join("setting.yaml"), custom).unwrap();
    std::fs::write(
        dir.join("memory.yaml"),
        file_memory::render_memory(&Memory {
            history: vec![beta.to_string_lossy().into_owned(), alpha.to_string_lossy().into_owned()],
            ..Memory::default()
        }),
    )
    .unwrap();
    let mut h = attached_harness(&dir);
    let snapshot = h.state().file_list_json();
    assert_eq!(snapshot["settings"]["opened"]["name"], "OPEN {fn}.{e} @");
    assert_eq!(snapshot["settings"]["opened"]["dir"], "{dir}");
    assert_eq!(snapshot["settings"]["history"]["name"], "HIST {fne} @");
    assert_eq!(snapshot["settings"]["history"]["dir"], "{dir}");
    assert_eq!(snapshot["settings"]["warningMdi"], true);
    let rows: Vec<String> = snapshot["history"].as_array().unwrap().iter().map(|row| row["label"].as_str().unwrap().to_string()).collect();
    assert_eq!(rows, [format!("HIST beta.xlsx @ {}", dir.display()), format!("HIST alpha.xlsx @ {}", dir.display())]);
    assert_eq!(snapshot["history"][0]["name"], "HIST beta.xlsx @");
    assert_eq!(snapshot["history"][0]["dir"], dir.to_string_lossy().as_ref());
    h.get_by_role_and_label(Role::Button, &rows[0]);
    h.get_by_role_and_label(Role::Button, &rows[1]);

    // Clicking a history item opens it in the window it was clicked in: the single window's blank
    // Book1 is replaced, no extra window appears.
    let window_before = h.state().session.active_window().expect("a window is open");
    h.get_by_role_and_label(Role::Button, &rows[0]).click();
    h.run_steps(5);
    let snapshot = h.state().file_list_json();
    assert_eq!(snapshot["opened"].as_array().unwrap().len(), 1);
    assert_eq!(snapshot["opened"][0]["path"], beta.to_string_lossy().as_ref());
    assert_eq!(snapshot["opened"][0]["label"], format!("OPEN beta.xlsx @ {}", dir.display()));
    assert_eq!(snapshot["history"][0]["path"], alpha.to_string_lossy().as_ref());
    assert!(h.query_by_role_and_label(Role::Button, &rows[0]).is_none(), "it left the history list");
    h.get_by_role_and_label(Role::Button, &format!("OPEN beta.xlsx @ {}", dir.display()));
    assert_eq!(h.state().session.windows().len(), 1, "the file opened in the current window, not in another one");
    assert_ne!(h.state().session.active_window(), Some(window_before), "the current window shows the new workbook");
    let saved = file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap());
    assert_eq!(saved.history, vec![alpha.to_string_lossy().into_owned()], "open files leave memory.yaml; only history is kept there");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn items_put_the_directory_under_the_name_in_gray_and_group_same_directories() {
    let root = temp_dir("grouping");
    let def = root.join("abc").join("def");
    let gg = root.join("abc").join("gg");
    let other = root.join("other");
    let alpha = def.join("alpha.xlsx");
    let beta = def.join("beta.xlsx");
    let gamma = gg.join("gamma.xlsx");
    let delta = other.join("delta.xlsx");
    for path in [&alpha, &beta, &gamma, &delta] {
        write_book(path);
    }
    let app_dir = root.join("app");
    std::fs::create_dir_all(&app_dir).unwrap();
    // History was most recently delta, beta, alpha, gamma: grouped it is delta, beta, alpha, gamma.
    let history = [delta.clone(), beta.clone(), alpha.clone(), gamma.clone()];
    std::fs::write(
        app_dir.join("memory.yaml"),
        file_memory::render_memory(&Memory { history: history.iter().map(|p| p.to_string_lossy().into_owned()).collect(), ..Memory::default() }),
    )
    .unwrap();

    let mut h = attached_harness(&app_dir);
    assert_eq!(
        h.state().file_history_entries().iter().map(|e| e.path.clone()).collect::<Vec<_>>(),
        vec![
            delta.to_string_lossy().into_owned(),
            beta.to_string_lossy().into_owned(),
            alpha.to_string_lossy().into_owned(),
            gamma.to_string_lossy().into_owned()
        ],
        "same-directory history files are adjacent (beta, alpha under def)"
    );

    // Open in the order alpha (def), gamma (gg), beta (def), delta (other): the open list groups
    // the two def files together, in document order inside the group.
    for path in [&alpha, &gamma, &beta, &delta] {
        h.state_mut().open_path(path.to_str().unwrap());
        h.run_steps(2);
    }
    h.run_steps(3);
    let opened = h.state().file_open_entries();
    assert_eq!(
        opened.iter().map(|e| e.name.clone()).collect::<Vec<_>>(),
        ["alpha.xlsx", "beta.xlsx", "gamma.xlsx", "delta.xlsx"],
        "files of the same directory are adjacent; groups keep their first file's order"
    );

    let t = Tokens::get(&h.ctx);
    let edge = h.state().grid.rect.expect("the sheet is drawn").left();
    let mut prev_bottom = f32::MIN;
    for entry in &opened {
        let row = h.get_by_role_and_label(Role::Button, &entry.label).rect();
        assert!(row.right() < edge, "the row is left of the sheet");
        assert!(row.top() >= prev_bottom - 0.5, "items are stacked in the listed order: {} at {row:?} after {prev_bottom}", entry.name);
        prev_bottom = row.bottom();
        let dir = entry.dir.as_deref().expect("the default format shows the directory");
        let (name_color, name_rect) = text_in_row(&h, row, &entry.name).unwrap_or_else(|| panic!("{} paints its file name in its row", entry.name));
        let (dir_color, dir_rect) = text_in_row(&h, row, dir).unwrap_or_else(|| panic!("{dir} is painted in the same item as {}", entry.name));
        assert!(name_rect.bottom() <= dir_rect.top() + 0.5, "the directory is below the name: {name_rect:?} vs {dir_rect:?}");
        assert!(dir_rect.left() > name_rect.left() + 2.0, "the directory is indented under the name");
        assert_eq!(name_color, t.text, "the file name uses the normal text colour");
        assert_eq!(dir_color, t.text_dim, "the directory is gray");
        assert_ne!(name_color, dir_color);
    }
    // The same directory text is drawn for alpha and beta (same item each), with different rows.
    let row_alpha = h.get_by_role_and_label(Role::Button, &label(&alpha)).rect();
    let row_beta = h.get_by_role_and_label(Role::Button, &label(&beta)).rect();
    let dir_text = format!("  [{}]", def.display());
    assert!(h.query_by_label(&dir_text).is_none(), "the row's directory is painted inside its item, not a separate control");
    let (_, alpha_dir) = text_in_row(&h, row_alpha, &dir_text).expect("alpha's directory");
    let (_, beta_dir) = text_in_row(&h, row_beta, &dir_text).expect("beta's directory");
    assert!(alpha_dir.top() < beta_dir.top(), "each directory is under its own file name");
    assert!(row_alpha.bottom() <= row_beta.top() + 0.5, "the two def files are adjacent rows");
    let row_gamma = h.get_by_role_and_label(Role::Button, &label(&gamma)).rect();
    assert!(row_beta.bottom() <= row_gamma.top() + 0.5, "gamma (another directory) follows the def group");

    assert_open_row_control_order(&h, row_alpha, edge);
    let _ = std::fs::remove_dir_all(&root);
}

/// The controls of a file-backed open row read, left to right: the file name/path, Close, the
/// favourite star, New window, Locate; all icon buttons share the row's centre line and are small.
fn assert_open_row_control_order(h: &Harness, row_alpha: Rect, edge: f32) {
    let close_button = h.get_by_role_and_label(Role::Button, "Close alpha.xlsx").rect();
    let fav_button = h.get_by_role_and_label(Role::Button, "Add alpha.xlsx to favourites").rect();
    let new_button = h.get_by_role_and_label(Role::Button, "Open alpha.xlsx in a new window").rect();
    let locate_button = h.get_by_role_and_label(Role::Button, "Show alpha.xlsx in File Explorer").rect();
    let row_entire = row_alpha.union(close_button).union(fav_button).union(new_button).union(locate_button);
    assert!(row_alpha.left() < close_button.left(), "the close icon is right of the name area: {row_alpha:?} vs {close_button:?}");
    assert!(row_alpha.right() <= close_button.left() + 0.5, "the name area ends before the close icon");
    assert!(close_button.right() <= fav_button.left() + 0.5, "the favourite star is right of the close icon");
    assert!(fav_button.right() <= new_button.left() + 0.5, "the new-window button is right of the favourite star");
    assert!(new_button.right() <= locate_button.left() + 0.5, "Locate is right of the new-window button");
    assert!(locate_button.right() < edge, "Locate is at the item's right edge, before the sheet");
    for (name, rect) in [("close", close_button), ("favourite", fav_button), ("new window", new_button), ("locate", locate_button)] {
        assert!((rect.center().y - close_button.center().y).abs() <= 0.5, "the {name} icon shares the row's centre line: {rect:?}");
        assert!(rect.width() <= 28.0 && rect.height() <= 28.0, "the {name} button is small: {rect:?}");
        assert!(rect.right() <= row_entire.right());
    }
    assert!(row_entire.height() <= 50.0, "the buttons belong to the two-line item: {row_entire:?}");
    assert!(paths_in(h, new_button) >= 3, "the new-window button paints its window-and-plus icon: {}", paths_in(h, new_button));
    assert!(paths_in(h, close_button) >= 2, "the close button paints a cross icon: {}", paths_in(h, close_button));
    assert!(paths_in(h, locate_button) >= 2, "the locate button paints a folder icon: {}", paths_in(h, locate_button));
}

#[test]
fn status_bar_shows_the_file_name_left_of_ready_and_the_directory_right() {
    let root = temp_dir("status");
    let app_dir = root.join("app");
    let def = root.join("abc").join("def");
    let other = root.join("other");
    let alpha = def.join("alpha.xlsx");
    let delta = other.join("delta.xlsx");
    write_book(&alpha);
    write_book(&delta);
    let mut h = attached_harness(&app_dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(2);
    h.state_mut().open_path(delta.to_str().unwrap());
    h.run_steps(4);
    let def_dir = format!("  [{}]", def.display());
    let other_dir = format!("  [{}]", other.display());

    // The active file: name left of Ready, bracketed directory right of it.
    let ready = h.get_by_label("Ready").rect();
    let name_label = h.get_by_label("delta.xlsx").rect();
    let dir_label = h.get_by_label(&other_dir).rect();
    assert!(name_label.right() <= ready.left() + 0.5, "the file name is left of Ready: {name_label:?} vs {ready:?}");
    assert!(ready.right() <= dir_label.left() + 0.5, "the directory is right of Ready: {ready:?} vs {dir_label:?}");
    assert_eq!(h.state().file_list.hint_name(), Some("delta.xlsx"));
    assert_eq!(h.state().file_list.hint_dir(), Some(other_dir.as_str()));

    // Hovering another item previews that file: its name left of Ready, its directory right.
    let alpha_row = h.get_by_role_and_label(Role::Button, &label(&alpha)).rect();
    h.input_mut().events.push(Event::PointerMoved(alpha_row.center()));
    h.run_steps(2);
    assert_eq!(h.state().file_list.hint_name(), Some("alpha.xlsx"));
    assert_eq!(h.state().file_list.hint_dir(), Some(def_dir.as_str()));
    let ready = h.get_by_label("Ready").rect();
    let name_label = h.get_by_label("alpha.xlsx").rect();
    let dir_label = h.get_by_label(&def_dir).rect();
    assert!(name_label.right() <= ready.left() + 0.5, "the hovered file name is left of Ready: {name_label:?} vs {ready:?}");
    assert!(ready.right() <= dir_label.left() + 0.5, "the hovered directory is right of Ready: {ready:?} vs {dir_label:?}");

    // Moving off the list returns the preview to the active workbook.
    let cells = h.state().grid.cells_rect.expect("the sheet is drawn");
    h.input_mut().events.push(Event::PointerMoved(cells.center()));
    h.run_steps(2);
    assert_eq!(h.state().file_list.hint_name(), Some("delta.xlsx"));
    assert_eq!(h.state().file_list.hint_dir(), Some(other_dir.as_str()));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_long_file_name_and_its_directory_use_the_status_bar_across_the_window() {
    let root = temp_dir("longstatus");
    let app_dir = root.join("app");
    let deep = app_dir.join("dpu1_code").join("App").join("BasicSoftware").join("DBC").join("V211");
    let name = "DPU1_X3_Matrix_V211_202407018（K51）.xlsx";
    let file = deep.join(name);
    write_book(&file);
    std::fs::write(
        app_dir.join("setting.yaml"),
        "local:\n  display:\n    warning-mdi: false\n  opened:\n    name: \"{fne}\"\n    dir:  \"  [{dir}]\"\n  history:\n    name: \"{fne}\"\n    dir:  \"  [{dir}]\"\n",
    )
    .unwrap();
    let dir_text = format!("  [{}]", deep.display());
    let measure = |h: &Harness, text: &str| {
        h.ctx.fonts_mut(|f| f.layout_no_wrap(text.to_string(), gridcraft_ui_egui::theme::ui_font(12.5), Color32::BLACK).size().x)
    };

    // A wide window shows both whole: the status bar runs across the window, under the file list.
    let mut h = attached_harness_with(builder().with_size(vec2(1920.0, 1000.0)), &app_dir);
    h.state_mut().open_path(file.to_str().unwrap());
    h.run_steps(5);
    let ready = h.get_by_label("Ready").rect();
    let name_rect = h.get_by_label(name).rect();
    let dir_rect = h.get_by_label(&dir_text).rect();
    assert!(name_rect.left() < 40.0, "the status bar starts at the window's left edge, under the file list: {name_rect:?}");
    assert!(
        name_rect.right() <= ready.left() + 0.5 && ready.right() <= dir_rect.left() + 0.5,
        "name | Ready | directory: {name_rect:?} {ready:?} {dir_rect:?}"
    );
    assert!((name_rect.width() - measure(&h, name)).abs() <= 6.0, "the whole name is shown: {} vs {}", name_rect.width(), measure(&h, name));
    assert!(
        (dir_rect.width() - measure(&h, &dir_text)).abs() <= 6.0,
        "the whole directory is shown: {} vs {}",
        dir_rect.width(),
        measure(&h, &dir_text)
    );

    // At 1456 points too (the user's window) the name is whole and the directory gets all the room
    // left of the view controls — well past the old 280-point cap.
    let mut h = attached_harness_with(builder().with_size(vec2(1456.0, 900.0)), &app_dir);
    h.state_mut().open_path(file.to_str().unwrap());
    h.run_steps(5);
    let ready = h.get_by_label("Ready").rect();
    let name_rect = h.get_by_label(name).rect();
    let dir_rect = h.get_by_label(&dir_text).rect();
    assert!((name_rect.width() - measure(&h, name)).abs() <= 6.0, "the name is shown whole at 1456: {}", name_rect.width());
    assert!(dir_rect.width() > 500.0, "the directory uses the free room, well past the old 280: {}", dir_rect.width());
    assert!(name_rect.left() < 40.0);
    assert!(name_rect.right() <= ready.left() + 0.5 && ready.right() <= dir_rect.left() + 0.5);
    let zoom = h.get_by_label("100%").rect();
    assert!(zoom.left() > dir_rect.right(), "the zoom controls stay right of the directory: {zoom:?} vs {dir_rect:?}");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn dragging_the_pane_edge_has_no_upper_limit() {
    let dir = temp_dir("wide");
    write_book(&dir.join("alpha.xlsx"));
    let mut h = attached_harness_with(builder().with_step_dt(1.0 / 60.0).with_size(vec2(1280.0, 820.0)), &dir);
    let before = h.state().grid.rect.expect("the sheet is drawn");
    let edge = before.left();
    // Grab the resize edge of the pane and pull it well past the old 420-point maximum.
    drag(&mut h, pos2(edge - 1.0, 320.0), pos2(820.0, 320.0));
    let after = h.state().grid.rect.expect("the sheet is still drawn");
    assert!(after.left() > 700.0, "the pane grew past the old 420-point cap to about the drag position: {after:?}");
    assert!(after.left() > edge + 350.0, "the pane got wider: {before:?} -> {after:?}");
    h.get_by_label("Open files");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn open_rows_switch_and_keep_one_row_per_path() {
    let dir = temp_dir("open-close");
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    write_book(&alpha);
    write_book(&beta);
    let alpha_label = label(&alpha);
    let beta_label = label(&beta);
    let mut h = attached_harness(&dir);

    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    let opened = h.state().file_open_entries();
    assert_eq!(opened.len(), 1, "one file-backed workbook is open");
    assert_eq!(opened[0].label, alpha_label);
    assert_eq!(opened[0].name, "alpha.xlsx");
    let dir_text = format!("  [{}]", dir.display());
    assert_eq!(opened[0].dir.as_deref(), Some(dir_text.as_str()));
    h.get_by_role_and_label(Role::Button, &alpha_label);

    // Another spelling of the same path switches to the open workbook instead of adding a copy.
    let alternate = dir.join(".").join("alpha.xlsx");
    h.state_mut().open_path(alternate.to_str().unwrap());
    h.run_steps(3);
    assert_eq!(h.state().session.documents().iter().filter(|d| d.path.is_some()).count(), 1);
    assert_eq!(h.state().file_open_entries().len(), 1);
    assert_eq!(h.state().file_open_entries()[0].label, alpha_label);
    assert_eq!(h.get_all_by_role_and_label(Role::Button, &alpha_label).count(), 1);

    h.state_mut().open_path(beta.to_str().unwrap());
    h.run_steps(4);
    let opened = h.state().file_open_entries();
    assert_eq!(opened.len(), 2);
    assert!(opened.iter().any(|e| e.path.as_deref().is_some_and(|p| p.ends_with("beta.xlsx")) && e.active));
    assert_eq!(
        opened.iter().map(|e| e.label.clone()).collect::<Vec<_>>(),
        [alpha_label.clone(), beta_label.clone()],
        "open rows keep document order (same directory here) and use local.opened"
    );
    assert_eq!(h.state().file_list.hint_name(), Some("beta.xlsx"));
    assert_eq!(h.state().file_list.hint_dir(), Some(dir_text.as_str()));

    // Clicking an open row switches the active workbook.
    h.get_by_role_and_label(Role::Button, &alpha_label).click();
    h.run_steps(4);
    assert!(h.state().file_open_entries().iter().any(|e| e.path.as_deref().is_some_and(|p| p.ends_with("alpha.xlsx")) && e.active));
    assert_eq!(h.state().file_list.hint_name(), Some("alpha.xlsx"));
    h.get_by_role_and_label(Role::Button, &beta_label);

    // Keyboard activation: focus is real, Enter follows the focused row.
    h.get_by_role_and_label(Role::Button, &beta_label).focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert!(
        h.state().file_open_entries().iter().any(|e| e.path.as_deref().is_some_and(|p| p.ends_with("beta.xlsx")) && e.active),
        "Enter on a focused row switches to it"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn close_and_reopen_move_a_file_between_history_and_open_rows() {
    let dir = temp_dir("close-reopen");
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    write_book(&alpha);
    write_book(&beta);
    let alpha_label = label(&alpha);
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(3);
    h.state_mut().open_path(beta.to_str().unwrap());
    h.run_steps(4);
    assert!(h.state().file_open_entries().iter().any(|e| e.path.as_deref().is_some_and(|p| p.ends_with("beta.xlsx")) && e.active));

    // The close icon closes the workbook and leaves it in history, one row, formatted by local.history.
    h.get_by_role_and_label(Role::Button, "Close alpha.xlsx").click();
    h.run_steps(4);
    assert_eq!(h.state().session.documents().iter().filter(|d| d.path.is_some()).count(), 1);
    assert!(h.state().file_open_entries().iter().all(|e| e.path.as_deref().is_some_and(|p| p.ends_with("beta.xlsx"))));
    assert_eq!(h.get_all_by_role_and_label(Role::Button, &alpha_label).count(), 1, "alpha is now only a history row");
    let history = h.state().file_history_entries();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].label, alpha_label);
    assert_eq!(history[0].name, "alpha.xlsx");
    let saved = file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap());
    assert_eq!(saved.history, vec![alpha.to_string_lossy().into_owned()], "{saved:?}");
    h.get_by_role_and_label(Role::Button, &alpha_label);
    let windows_before = h.state().session.windows().len();

    // Keyboard: Enter on a focused history row opens it in the current window. The window's
    // previous workbook (beta) stays open: both are now under Open files, none is History.
    h.get_by_role_and_label(Role::Button, &alpha_label).focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(5);
    let opened = h.state().file_open_entries();
    assert_eq!(opened.len(), 2, "alpha rejoined the open list; beta stayed open beside it");
    assert!(opened.iter().any(|e| e.path.as_deref().is_some_and(|p| p.ends_with("alpha.xlsx")) && e.active));
    assert!(opened.iter().any(|e| e.path.as_deref().is_some_and(|p| p.ends_with("beta.xlsx")) && !e.active));
    assert!(h.state().file_history_entries().is_empty(), "both are open, so neither is a history row");
    assert_eq!(h.state().session.windows().len(), windows_before + 1, "alpha reopened as its own workbook window beside beta");
    assert_eq!(
        file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap()).history,
        Vec::<String>::new(),
        "open files are kept out of memory.yaml until they close or the app exits"
    );

    // On exit the open workbooks join history for the next launch.
    h.state().save_file_memory();
    let saved = file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap()).history;
    assert_eq!(saved.len(), 2, "{saved:?}");
    assert!(saved[0].ends_with("alpha.xlsx"), "{saved:?}");
    assert!(saved[1].ends_with("beta.xlsx"), "{saved:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_new_window_button_adds_a_window_for_the_workbook_and_opens_history_in_a_new_window() {
    let dir = temp_dir("new-window");
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    write_book(&alpha);
    write_book(&beta);
    std::fs::write(
        dir.join("memory.yaml"),
        file_memory::render_memory(&Memory { history: vec![beta.to_string_lossy().into_owned()], ..Memory::default() }),
    )
    .unwrap();
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    let doc = h.state().session.active().unwrap().uid;
    let windows_for = |h: &Harness, doc: u64| h.state().session.windows().iter().filter(|w| w.doc_uid == doc).count();
    assert_eq!(windows_for(&h, doc), 1);

    // Another window on an open workbook: the new-window button at the right of the row.
    h.get_by_role_and_label(Role::Button, "Open alpha.xlsx in a new window").click();
    h.run_steps(5);
    assert_eq!(windows_for(&h, doc), 2, "an open workbook gets another window on the same document");
    assert_eq!(h.state().file_open_entries().len(), 1, "still one open row for the workbook");
    assert_eq!(h.state().session.documents().len(), 1, "no second copy of the workbook");

    // A history item's new-window button opens it as a new window, not in the current one.
    let windows_before = h.state().session.windows().len();
    h.get_by_role_and_label(Role::Button, "Open beta.xlsx in a new window").click();
    h.run_steps(5);
    assert_eq!(h.state().session.windows().len(), windows_before + 1, "the history file opened in a new window");
    let opened = h.state().file_open_entries();
    assert_eq!(opened.len(), 2);
    assert!(opened.iter().any(|e| e.path.as_deref().is_some_and(|p| p.ends_with("beta.xlsx")) && e.active));
    assert_eq!(h.state().session.documents().len(), 2);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn history_close_icon_forgets_and_dirty_close_asks_before_removing_the_workbook() {
    let dir = temp_dir("history-close");
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    write_book(&alpha);
    write_book(&beta);
    let alpha_label = label(&alpha);
    let beta_label = label(&beta);
    std::fs::write(
        dir.join("memory.yaml"),
        file_memory::render_memory(&Memory {
            history: vec![beta.to_string_lossy().into_owned(), alpha.to_string_lossy().into_owned()],
            ..Memory::default()
        }),
    )
    .unwrap();
    let mut h = attached_harness(&dir);

    // The close icon on a history row forgets it and persists memory.yaml immediately.
    h.get_by_role_and_label(Role::Button, "Remove beta.xlsx from history").click();
    h.run_steps(4);
    assert_eq!(h.state().file_history_entries().len(), 1);
    assert!(h.query_by_role_and_label(Role::Button, &beta_label).is_none());
    assert_eq!(
        file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap()).history,
        vec![alpha.to_string_lossy().into_owned()]
    );

    // Clicking the remaining history item opens alpha in the current window, then an edit makes it dirty.
    h.get_by_role_and_label(Role::Button, &alpha_label).click();
    h.run_steps(5);
    h.state_mut().run("cell.set", serde_json::json!({"cell": "A1", "input": "changed"})).unwrap();
    h.run_steps(2);

    // The close icon on a dirty open workbook asks Save / Don't Save / Cancel first.
    h.get_by_role_and_label(Role::Button, "Close alpha.xlsx").click();
    h.run_steps(4);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("saveChanges"), "closing a dirty file asks");
    assert_eq!(h.state().file_open_entries().len(), 1, "the workbook stays open while the question waits");
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(3);
    assert!(h.state().dialog.is_none());
    assert_eq!(h.state().file_open_entries().len(), 1);

    // Don't Save closes it and moves it to history.
    h.get_by_role_and_label(Role::Button, "Close alpha.xlsx").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Don't Save").click();
    h.run_steps(5);
    assert!(h.state().dialog.is_none());
    assert!(
        h.state().file_open_entries().iter().all(|e| e.path.is_none()),
        "the closed file is gone; only a fresh untitled workbook is open: {:?}",
        h.state().file_open_entries().iter().map(|e| &e.name).collect::<Vec<_>>()
    );
    assert_eq!(h.state().file_history_entries().len(), 1);
    assert_eq!(h.state().file_history_entries()[0].label, alpha_label);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opening_from_history_keeps_the_previous_workbook_open_with_its_unsaved_edit() {
    let dir = temp_dir("keep-dirty");
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    write_book(&alpha);
    write_book(&beta);
    std::fs::write(
        dir.join("memory.yaml"),
        file_memory::render_memory(&Memory {
            history: vec![beta.to_string_lossy().into_owned(), alpha.to_string_lossy().into_owned()],
            ..Memory::default()
        }),
    )
    .unwrap();
    let mut h = attached_harness(&dir);
    let alpha_label = label(&alpha);
    let beta_label = label(&beta);

    // Open alpha in the current window, edit it, then open beta from history.
    h.get_by_role_and_label(Role::Button, &alpha_label).click();
    h.run_steps(5);
    h.state_mut().run("cell.set", serde_json::json!({"cell": "A1", "input": "changed"})).unwrap();
    h.run_steps(2);
    let alpha_window = h.state().session.active_window().unwrap();
    h.get_by_role_and_label(Role::Button, &beta_label).click();
    h.run_steps(5);
    assert!(
        h.state().dialog.is_none(),
        "switching files does not ask to save: the previous workbook stays open: {:?}",
        h.state().dialog.as_ref().map(|d| d.name())
    );
    let opened = h.state().file_open_entries();
    assert_eq!(opened.len(), 2, "alpha stayed open; beta opened beside it");
    assert!(
        opened.iter().any(|e| e.path.as_deref().is_some_and(|p| p.ends_with("alpha.xlsx")) && e.dirty && !e.active),
        "alpha is still an open, unsaved workbook: {opened:?}"
    );
    assert!(opened.iter().any(|e| e.path.as_deref().is_some_and(|p| p.ends_with("beta.xlsx")) && e.active), "{opened:?}");
    assert!(h.state().file_history_entries().is_empty(), "neither open workbook is a history row any more");
    assert_eq!(h.state().session.windows().len(), 2, "each open workbook keeps its engine window; the desktop shows the active one");
    let saved = file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap());
    assert!(saved.history.is_empty(), "both files are open, so memory.yaml lists neither: {saved:?}");

    // Back to the open alpha: the edit is still there, not reloaded from disk.
    h.get_by_role_and_label(Role::Button, &alpha_label).click();
    h.run_steps(4);
    assert_eq!(h.state().session.active_window(), Some(alpha_window), "the same workbook window came back");
    let value = h.state_mut().run("cell.get", serde_json::json!({"cell": "A1"})).unwrap();
    assert_eq!(value["value"], "changed", "the unsaved edit survived the switch");
    assert!(h.state().file_open_entries().iter().any(|e| e.path.as_deref().is_some_and(|p| p.ends_with("alpha.xlsx")) && e.active && e.dirty));

    // Switching to beta again works the same way.
    h.get_by_role_and_label(Role::Button, &beta_label).click();
    h.run_steps(4);
    assert!(h.state().file_open_entries().iter().any(|e| e.path.as_deref().is_some_and(|p| p.ends_with("beta.xlsx")) && e.active));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switching_between_open_files_restores_sheet_selection_and_scroll() {
    let dir = temp_dir("restore-state");
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    write_book(&alpha);
    write_book(&beta);
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);

    // Alpha gets a second sheet; go there, select several areas and scroll away from the top.
    h.state_mut().run("home.insertSheet", serde_json::json!({"name": "Data"})).unwrap();
    h.state_mut().run("sheet.activate", serde_json::json!({"sheet": 1})).unwrap();
    h.state_mut().run("selection.set", serde_json::json!({"range": "A1:B2,C5:C6"})).unwrap();
    h.run_steps(3);
    let cells = h.state().grid.cells_rect.expect("the sheet is drawn");
    wheel(&mut h, cells.center(), vec2(0.0, -240.0));
    let scrolled = h.state().view().scroll.y;
    assert!(scrolled > 20.0, "the wheel scrolled alpha's sheet: {scrolled}");
    let selected = h.state().session.active().unwrap().selection.clone();
    assert_eq!(selected.ranges.len(), 2, "two areas are selected: {}", selected.a1());
    let alpha_window = h.state().session.active_window().unwrap();

    // Open beta: the window shows beta at its own start (first sheet, top, A1).
    h.state_mut().open_path(beta.to_str().unwrap());
    h.run_steps(4);
    assert_eq!(h.state().session.active().unwrap().wb.active_sheet(), 0);
    assert!(h.state().view().scroll.y.abs() < 1.0, "beta starts at the top: {:?}", h.state().view().scroll);
    assert_eq!(h.state().session.active().unwrap().selection.a1(), "A1");

    // Back to alpha from Open files: the same window, sheet, scroll position and multi-area selection.
    h.get_by_role_and_label(Role::Button, &label(&alpha)).click();
    h.run_steps(4);
    assert_eq!(h.state().session.active_window(), Some(alpha_window));
    {
        let d = h.state().session.active().unwrap();
        assert_eq!(d.wb.active().unwrap().name, "Data", "the last sheet is shown again");
        assert_eq!(d.selection.ranges.len(), 2, "the multi-area selection is back: {}", d.selection.a1());
        assert_eq!(d.selection.a1(), selected.a1());
        assert_eq!(d.selection.active, selected.active);
    }
    assert!((h.state().view().scroll.y - scrolled).abs() < 1.0, "the scroll position is back: {} vs {scrolled}", h.state().view().scroll.y);

    // Away and back once more: still the same state.
    h.state_mut().open_path(beta.to_str().unwrap()); // already open: switches to it
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, &label(&alpha)).click();
    h.run_steps(4);
    assert_eq!(h.state().session.active().unwrap().wb.active().unwrap().name, "Data");
    assert_eq!(h.state().session.active().unwrap().selection.ranges.len(), 2);
    assert!((h.state().view().scroll.y - scrolled).abs() < 1.0);

    let _ = std::fs::remove_dir_all(&dir);
}

/// The rectangle of the first operation-history step row whose accessible name contains `needle`.
fn history_row_rect(h: &Harness, needle: &str) -> Rect {
    let wanted = needle.to_string();
    let nodes: Vec<_> = h
        .query_all_by(move |node| node.role() == Role::Button && node.label().is_some_and(|label| label.contains(&wanted)))
        .collect();
    assert!(!nodes.is_empty(), "no operation-history row mentions {needle:?}");
    nodes[0].rect()
}

/// The visual rectangle of the rotated vertical label `text` painted for a tab button.
fn rotated_tab_label(h: &Harness, text: &str) -> Rect {
    h.output()
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            Shape::Text(t) if t.angle.abs() > 0.1 && t.galley.text() == text => Some(t.visual_bounding_rect()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no rotated tab label {text:?} was painted"))
}

/// The rotated label must be wholly inside its tab button (it used to sit too far right and lose
/// half its text at the window edge).
fn assert_tab_label_inside(h: &Harness, label: &str, button: Rect) {
    let text = rotated_tab_label(h, label);
    assert!(
        button.expand(1.0).contains_rect(text),
        "the rotated {label:?} label lies inside its tab button: {text:?} vs {button:?}"
    );
    assert!((text.center().x - button.center().x).abs() <= 2.0, "the label is centred horizontally in its button: {text:?} vs {button:?}");
    assert!(text.width() > 4.0 && text.height() > 8.0, "the rotated label has visible size: {text:?}");
}

/// Checks the two vertical tab buttons sit one above the other at the sidebar's right edge, both
/// the same size by default, their labels are inside them, and returns their rectangles (file area
/// tab1 first, operation history tab2).
fn tab_buttons(h: &Harness) -> (Rect, Rect) {
    let files = h.get_by_role_and_label(Role::Button, "File area").rect();
    let history = h.get_by_role_and_label(Role::Button, "Operation history").rect();
    assert!(files.height() > files.width(), "the file area tab is a vertical button: {files:?}");
    assert!(history.height() > history.width(), "the operation history tab is a vertical button: {history:?}");
    assert!((files.height() - history.height()).abs() < 0.01, "both tab buttons have the same default height: {files:?} vs {history:?}");
    assert!((files.width() - history.width()).abs() < 0.01, "both tab buttons have the same width");
    assert!(files.top() < history.top(), "tab1 (file area) sits above tab2 (operation history)");
    assert!((files.left() - history.left()).abs() < 0.01, "both tab buttons sit in one vertical rail at the far right");
    assert_tab_label_inside(h, "File area", files);
    assert_tab_label_inside(h, "Operation history", history);
    (files, history)
}

#[test]
fn tab_button_heights_come_from_setting_and_their_labels_stay_inside() {
    let dir = temp_dir("tab-heights");
    let alpha = dir.join("alpha.xlsx");
    write_book(&alpha);
    std::fs::write(
        dir.join("setting.yaml"),
        "display:\n  space:\n    openedfile:\n      height: 150\n    history:\n      height: 136\n",
    )
    .unwrap();
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    let files = h.get_by_role_and_label(Role::Button, "File area").rect();
    let history = h.get_by_role_and_label(Role::Button, "Operation history").rect();
    assert!((files.height() - 150.0).abs() <= 0.6, "file area tab height from space.openedfile.height: {files:?}");
    assert!((history.height() - 136.0).abs() <= 0.6, "operation history tab height from space.history.height: {history:?}");
    assert!(files.top() < history.top() && files.left() == history.left(), "the two configured tabs stay stacked in the rail");
    assert_tab_label_inside(&h, "File area", files);
    assert_tab_label_inside(&h, "Operation history", history);
    let settings = h.state().file_list_json()["settings"]["filespace"].clone();
    assert_eq!(settings["openedfileHeight"], 150);
    assert_eq!(settings["historyHeight"], 136);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The whole file area tab1: Open files, file History, Favourite and their rows.
fn assert_file_area(h: &Harness, alpha: &str, beta: &str, gamma: &str) {
    h.get_by_label("Open files");
    h.get_by_label("History");
    h.get_by_label("Favourite");
    h.get_by_role_and_label(Role::Button, alpha);
    h.get_by_role_and_label(Role::Button, beta);
    h.get_by_role_and_label(Role::Button, gamma);
}

/// A temp folder with alpha open and beta in file History, gamma in Favourite.
fn file_area_harness(name: &str) -> (Harness, PathBuf, String, String, String) {
    let dir = temp_dir(name);
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    let gamma = dir.join("gamma.xlsx");
    write_book(&alpha);
    write_book(&beta);
    write_book(&gamma);
    let alpha_label = label(&alpha);
    let beta_label = label(&beta);
    let gamma_label = label(&gamma);
    std::fs::write(
        dir.join("memory.yaml"),
        file_memory::render_memory(&Memory {
            history: vec![beta.to_string_lossy().into_owned()],
            favourite: vec![gamma.to_string_lossy().into_owned()],
            ..Memory::default()
        }),
    )
    .unwrap();
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    (h, dir, alpha_label, beta_label, gamma_label)
}

#[test]
fn file_list_tabs_switch_between_the_file_area_and_operation_history() {
    let (mut h, dir, alpha_label, beta_label, gamma_label) = file_area_harness("collapse");
    assert_file_area(&h, &alpha_label, &beta_label, &gamma_label);
    let grid = h.state().grid.rect.expect("the sheet is drawn");
    let (files_rect, _) = tab_buttons(&h);
    assert!(files_rect.right() <= grid.left() + 1.0, "the tab rail is at the right edge of the left-docked sidebar: {files_rect:?} vs {grid:?}");

    // Clicking tab2 shows the operation history and hides the whole file area; only one tab at a
    // time, at the same sidebar width.
    h.get_by_role_and_label(Role::Button, "Operation history").click();
    h.run_steps(3);
    assert!(h.state().history_panel.open);
    assert_eq!(h.state().file_list_json()["activeTab"], "history");
    h.get_by_label("Search history");
    assert!(h.query_by_label("Open files").is_none(), "the file area is hidden while tab2 is shown");
    assert!(h.query_by_label("History").is_none());
    assert!(h.query_by_label("Favourite").is_none());
    let grid_tab2 = h.state().grid.rect.expect("the sheet is drawn");
    assert!((grid_tab2.width() - grid.width()).abs() < 1.0, "switching tabs keeps the sidebar width: {grid:?} -> {grid_tab2:?}");

    // Clicking tab1 shows the file area again and hides the operation history content.
    h.get_by_role_and_label(Role::Button, "File area").click();
    h.run_steps(3);
    assert!(!h.state().history_panel.open);
    assert_file_area(&h, &alpha_label, &beta_label, &gamma_label);
    assert!(h.query_by_label("Search history").is_none(), "the operation history content hides on tab1");

    // Clicking the active tab hides the content; clicking it again shows it.
    h.get_by_role_and_label(Role::Button, "File area").click();
    h.run_steps(3);
    assert!(h.state().file_list.collapsed(), "clicking the active tab hides the sidebar content");
    assert!(h.query_by_label("Open files").is_none());
    h.get_by_role_and_label(Role::Button, "File area").click();
    h.run_steps(3);
    assert!(!h.state().file_list.collapsed(), "clicking the tab again shows it again");
    assert_file_area(&h, &alpha_label, &beta_label, &gamma_label);
    tab_buttons(&h);

    // Commands: ui.history.toggle selects a tab and expands the sidebar; ui.fileList.toggle hides.
    let opened = h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    assert_eq!(opened["open"], true);
    h.run_steps(3);
    assert_eq!(h.state().file_list_json()["activeTab"], "history");
    h.get_by_label("Search history");
    let closed = h.state_mut().run("ui.history.toggle", serde_json::json!({"open": false})).unwrap();
    assert_eq!(closed["open"], false);
    h.run_steps(3);
    assert_file_area(&h, &alpha_label, &beta_label, &gamma_label);
    let hidden = h.state_mut().run("ui.fileList.toggle", serde_json::json!({"collapsed": true})).unwrap();
    assert_eq!(hidden["collapsed"], true);
    h.run_steps(2);
    assert!(h.query_by_label("Open files").is_none());
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    h.run_steps(3);
    assert!(!h.state().file_list.collapsed(), "ui.history.toggle open:true expands to the history tab");
    h.get_by_label("Search history");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_list_collapse_hides_all_content_to_the_tab_rail_and_keeps_the_status_preview() {
    let (mut h, dir, alpha_label, beta_label, gamma_label) = file_area_harness("collapse-rail");
    let grid = h.state().grid.rect.expect("the sheet is drawn");
    assert_file_area(&h, &alpha_label, &beta_label, &gamma_label);

    // The manual collapse control hides ALL of the sidebar content, leaving only the two tab
    // buttons at the right edge of the rail; the sheet gains the sidebar's room.
    let button_rect = h.get_by_role_and_label(Role::Button, "Collapse file list").rect();
    assert!(button_rect.width() <= 24.0 && button_rect.height() <= 24.0, "the collapse control is a small button: {button_rect:?}");
    h.get_by_role_and_label(Role::Button, "Collapse file list").click();
    h.run_steps(4);
    assert!(h.state().file_list.collapsed());
    assert!(h.query_by_label("Open files").is_none(), "Open files hides with the rest of the file area");
    assert!(h.query_by_label("History").is_none());
    assert!(h.query_by_label("Favourite").is_none());
    assert!(h.query_by_role_and_label(Role::Button, &alpha_label).is_none());
    assert!(h.query_by_role_and_label(Role::Button, &beta_label).is_none());
    assert!(h.query_by_label("Search history").is_none());
    let narrow = h.state().grid.rect.expect("sheet after hiding the content");
    assert!(narrow.width() > grid.width() + 150.0, "hiding the content gives its room to the sheet: {grid:?} -> {narrow:?}");
    let (collapsed_files, _) = tab_buttons(&h);
    assert_eq!(h.state().file_list.hint_name(), Some("alpha.xlsx"), "Ready keeps previewing the active file");
    let expected_dir = format!("  [{}]", dir.display());
    assert_eq!(h.state().file_list.hint_dir(), Some(expected_dir.as_str()), "the status preview keeps the directory");

    // Moving into the tab rail opens the active tab again.
    h.input_mut().events.push(Event::PointerMoved(collapsed_files.center()));
    h.run_steps(3);
    assert!(!h.state().file_list.collapsed(), "moving into the tab rail opens the active tab again");
    assert_file_area(&h, &alpha_label, &beta_label, &gamma_label);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_list_commands_cover_open_close_forget_and_inspect() {
    let dir = temp_dir("commands");
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    write_book(&alpha);
    write_book(&beta);
    let alpha_label = label(&alpha);
    let beta_label = label(&beta);
    let mut h = attached_harness(&dir);

    // Opening by path defaults to the current window.
    let opened = h.state_mut().run("ui.fileList.open", serde_json::json!({"path": alpha.to_str().unwrap()})).unwrap();
    assert_eq!(opened["opened"][0]["label"], alpha_label);
    assert_eq!(opened["opened"][0]["name"], "alpha.xlsx");
    assert_eq!(opened["opened"][0]["dir"], format!("  [{}]", dir.display()));
    assert_eq!(h.state().file_open_entries().len(), 1);
    assert_eq!(h.state().session.windows().len(), 1, "\"in\": \"current\" (the default) replaces the current window's workbook");
    assert_eq!(opened["hint"]["name"], "alpha.xlsx");
    assert_eq!(opened["hint"]["dir"], format!("  [{}]", dir.display()));
    assert_eq!(opened["hintPath"], alpha.to_string_lossy().as_ref());

    // "in": "new" opens another window.
    let again = h.state_mut().run("ui.fileList.open", serde_json::json!({"path": beta.to_str().unwrap(), "in": "new"})).unwrap();
    assert_eq!(again["opened"].as_array().unwrap().len(), 2);
    assert_eq!(again["history"].as_array().unwrap().len(), 0);
    assert_eq!(h.state().session.windows().len(), 2, "beta opened in a new window");

    let first_doc = h.state().file_open_entries()[0].doc;
    let active = h.state_mut().run("ui.fileList.open", serde_json::json!({"doc": first_doc})).unwrap();
    assert_eq!(active["opened"][0]["active"], true);
    h.run_steps(3);

    let closed = h.state_mut().run("ui.fileList.close", serde_json::json!({"path": alpha.to_str().unwrap()})).unwrap();
    assert_eq!(closed["closed"], true);
    assert_eq!(closed["opened"].as_array().unwrap().len(), 1);
    assert_eq!(closed["history"].as_array().unwrap().len(), 1);
    assert_eq!(closed["history"][0]["label"], alpha_label);
    assert_eq!(closed["history"][0]["name"], "alpha.xlsx");
    assert_eq!(closed["history"][0]["dir"], format!("  [{}]", dir.display()));

    let forgot = h.state_mut().run("ui.fileList.forget", serde_json::json!({"path": alpha.to_str().unwrap()})).unwrap();
    assert!(forgot["history"].as_array().unwrap().is_empty());
    assert!(file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap()).history.is_empty());

    let inspected = gridcraft_ui_egui::control::inspect(h.state(), &h.ctx);
    assert_eq!(inspected["fileList"]["opened"][0]["label"], beta_label);
    assert_eq!(inspected["fileList"]["opened"][0]["name"], "beta.xlsx");
    assert_eq!(inspected["fileList"]["attached"], true);
    assert_eq!(inspected["fileList"]["hint"]["name"], "beta.xlsx");

    // An unknown `in` value is refused without opening anything.
    assert!(h.state_mut().run("ui.fileList.open", serde_json::json!({"path": alpha.to_str().unwrap(), "in": "sideways"})).is_err());

    let cleared = h.state_mut().run("ui.fileList.clearHistory", serde_json::json!({})).unwrap();
    assert!(cleared["history"].as_array().unwrap().is_empty());
    // Clearing history writes memory.yaml again: the history is gone, favourites stay empty, and
    // the pane width is remembered alongside.
    let saved = file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap());
    assert!(saved.history.is_empty(), "{saved:?}");
    assert!(saved.favourite.is_empty(), "{saved:?}");
    assert!(saved.filespace_width.is_some(), "the pane width is remembered in memory.yaml: {saved:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn display_space_margins_space_the_file_area_and_operation_history() {
    let dir = temp_dir("space-margins");
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    let gamma = dir.join("gamma.xlsx");
    write_book(&alpha);
    write_book(&beta);
    write_book(&gamma);
    std::fs::write(
        dir.join("memory.yaml"),
        file_memory::render_memory(&Memory {
            history: vec![beta.to_string_lossy().into_owned()],
            favourite: vec![gamma.to_string_lossy().into_owned()],
            ..Memory::default()
        }),
    )
    .unwrap();
    // Baseline: the default space margins (all zero).
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    let open_label = h.state().file_open_entries()[0].label.clone();
    let history_label = h.state().file_history_entries()[0].label.clone();
    let fav_label = h.state().file_favourite_entries()[0].label.clone();
    let open0 = h.get_by_role_and_label(Role::Button, &open_label).rect();
    let history0 = h.get_by_role_and_label(Role::Button, &history_label).rect();
    let fav0 = h.get_by_role_and_label(Role::Button, &fav_label).rect();
    h.state_mut().run("cell.set", serde_json::json!({"cell": "A1", "input": "x"})).unwrap();
    h.run_steps(2);
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    h.run_steps(3);
    let step0 = history_row_rect(&h, "Enter Cell");
    let initial0 = history_row_rect(&h, "Initial state");
    drop(h);

    // `display.space`: openedfile governs the whole file area tab1 (open files + favourites +
    // file history) and history governs the operation history area tab2. [top, right, bottom, left].
    std::fs::write(
        dir.join("setting.yaml"),
        "display:\n  space:\n    dock: left\n    openedfile:\n      margin: [5, 2, 3, 6]\n    history:\n      margin: [7, 4, 9, 10]\n",
    )
    .unwrap();
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    let settings = h.state().file_list_json()["settings"]["filespace"].clone();
    assert_eq!(settings["openedfile"], serde_json::json!([5, 2, 3, 6]));
    assert_eq!(settings["history"], serde_json::json!([7, 4, 9, 10]));
    assert_eq!(settings["favourite"], serde_json::json!([5, 2, 3, 6]), "favourites follow the file area margin by default");
    let open1 = h.get_by_role_and_label(Role::Button, &open_label).rect();
    let history1 = h.get_by_role_and_label(Role::Button, &history_label).rect();
    let fav1 = h.get_by_role_and_label(Role::Button, &fav_label).rect();

    let near = |a: f32, b: f32, what: &str| assert!((a - b).abs() <= 1.5, "{what}: {a} vs {b}");
    // Tab1 rows are inset horizontally by the file area margin.
    near(open1.left() - open0.left(), 6.0, "open row left margin");
    near(open1.right() - open0.right(), -2.0, "open row right margin");
    near(history1.left() - history0.left(), 6.0, "file history row left margin (file area margin)");
    near(history1.right() - history0.right(), -2.0, "file history row right margin");
    near(fav1.left() - fav0.left(), 6.0, "favourite row left margin");
    near(fav1.right() - fav0.right(), -2.0, "favourite row right margin");
    // Vertical margins sit outside the painted row (its height is unchanged): the open row starts
    // 5 lower; the file history row after the taller open row + its 5; the favourite row after the
    // taller open and file-history rows + its 5.
    near(open1.height(), open0.height(), "open row height");
    near(history1.height(), history0.height(), "file history row height");
    near(fav1.height(), fav0.height(), "favourite row height");
    near(open1.top() - open0.top(), 5.0, "open row top margin");
    near(history1.top() - history0.top(), 5.0 + 3.0 + 5.0, "file history row top after the taller open row");
    near(fav1.top() - fav0.top(), 5.0 + 3.0 + 5.0 + 3.0 + 5.0, "favourite row top after the taller rows above it");

    // Tab2 rows use `space.history.margin`; the row's hit/painted rectangle shrinks by its
    // left/right margins and grows by its top/bottom margins.
    h.state_mut().run("cell.set", serde_json::json!({"cell": "A1", "input": "x"})).unwrap();
    h.run_steps(2);
    h.state_mut().run("ui.history.toggle", serde_json::json!({"open": true})).unwrap();
    h.run_steps(3);
    let step1 = history_row_rect(&h, "Enter Cell");
    let initial1 = history_row_rect(&h, "Initial state");
    near(step1.left() - step0.left(), 10.0, "operation history row left margin");
    near(step1.right() - step0.right(), -4.0, "operation history row right margin");
    near(step1.top() - step0.top(), 7.0, "operation history row top margin");
    near(step1.height(), step0.height(), "the painted row height is unchanged (margins sit outside it)");
    near(initial1.top() - initial0.top(), 7.0 + 9.0 + 7.0, "the next row shifts past the first row's top+bottom margins");

    let _ = std::fs::remove_dir_all(&dir);
}

/// A temp folder with the user's right-docked, per-tab auto-hiding `display.space` layout, alpha
/// open and beta in file History, gamma in Favourite.
fn docked_right_harness(name: &str) -> (Harness, PathBuf, PathBuf, PathBuf) {
    let dir = temp_dir(name);
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    let gamma = dir.join("gamma.xlsx");
    write_book(&alpha);
    write_book(&beta);
    write_book(&gamma);
    std::fs::write(
        dir.join("setting.yaml"),
        "display:\n  space:\n    dock: right\n    openedfile:\n      hidetime: 0.6\n      margin: [1, 0, 1, 0]\n    history:\n      hidetime: 0.6\n      margin: [1, 0, 1, 0]\n  opened:\n    name: \"{fne}\"\n    dir: \"[{dir}]\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("memory.yaml"),
        file_memory::render_memory(&Memory {
            history: vec![beta.to_string_lossy().into_owned()],
            favourite: vec![gamma.to_string_lossy().into_owned()],
            ..Memory::default()
        }),
    )
    .unwrap();
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    (h, dir, alpha, beta)
}

#[test]
fn filespace_docks_on_the_right_and_file_area_auto_hides_to_the_rail() {
    let (mut h, dir, _alpha, _beta) = docked_right_harness("filespace");
    let fs = h.state().file_list.formats().filespace;
    assert_eq!(fs.dock, file_memory::Dock::Right);
    assert_eq!(fs.openedfile_hide_ms, 600, "the file area tab's own hidetime");
    assert_eq!(fs.history_hide_ms, 600, "the operation history tab's own hidetime");
    let settings = h.state().file_list_json()["settings"]["filespace"].clone();
    assert_eq!(settings["dock"], "right");
    assert_eq!(settings["openedfileHidetime"], 0.6);
    assert_eq!(settings["historyHidetime"], 0.6);
    assert_eq!(settings["openedfile"], serde_json::json!([1, 0, 1, 0]));
    assert_eq!(settings["history"], serde_json::json!([1, 0, 1, 0]));

    // The file area is on the right of the sheet: its rows sit right of the grid, and the two tab
    // buttons are at the window's far right edge.
    let grid = h.state().grid.rect.expect("the sheet is drawn");
    let open_label = h.state().file_open_entries()[0].label.clone();
    let beta_label = h.state().file_history_entries()[0].label.clone();
    let gamma_label = h.state().file_favourite_entries()[0].label.clone();
    let row = h.get_by_role_and_label(Role::Button, &open_label).rect();
    assert!(row.left() >= grid.right() - 1.0, "the list is docked on the right: row {row:?}, grid {grid:?}");
    let (files_tab, _) = tab_buttons(&h);
    assert!(files_tab.left() > grid.right(), "the tab rail is at the far right of the docked sidebar: {files_tab:?} vs {grid:?}");
    assert!(!h.state().file_list.collapsed());

    // Tab1 auto-hides ALL of the file area after hidetime, leaving only the two tab buttons.
    std::thread::sleep(std::time::Duration::from_millis(700));
    h.run_steps(3);
    assert!(h.state().file_list.collapsed(), "the file area auto-hides after its hidetime without the pointer in it");
    let narrow = h.state().grid.rect.expect("the sheet after auto-hide");
    assert!(narrow.width() > grid.width() + 150.0, "hiding the content gives its room to the sheet: {grid:?} -> {narrow:?}");
    assert!(h.query_by_label("Open files").is_none(), "the open files hide with the whole file area");
    assert!(h.query_by_label("History").is_none(), "the file history hides with the whole file area");
    assert!(h.query_by_label("Favourite").is_none(), "the favourites hide with the whole file area");
    assert!(h.query_by_role_and_label(Role::Button, &open_label).is_none());
    assert!(h.query_by_role_and_label(Role::Button, &beta_label).is_none());
    let (collapsed_files, _) = tab_buttons(&h);
    assert!(collapsed_files.left() > grid.right(), "the two remaining buttons stay at the far right: {collapsed_files:?} vs {grid:?}");
    assert!(collapsed_files.right() <= 1280.0 && collapsed_files.right() > 1230.0, "the buttons sit at the window's right edge: {collapsed_files:?}");

    // Moving the pointer into the tab rail opens the active tab (tab1) again; staying in the
    // pane keeps it open past hidetime.
    h.input_mut().events.push(Event::PointerMoved(collapsed_files.center()));
    h.run_steps(3);
    assert!(!h.state().file_list.collapsed(), "moving the pointer into the rail opens the active tab");
    assert_file_area(&h, &open_label, &beta_label, &gamma_label);
    std::thread::sleep(std::time::Duration::from_millis(700));
    h.run_steps(3);
    assert!(!h.state().file_list.collapsed(), "the pointer in the pane keeps it open");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_tab_auto_hides_with_its_own_hidetime_and_manual_collapse_holds_on_the_rail() {
    let (mut h, dir, _alpha, _beta) = docked_right_harness("filespace-tab2");
    // Switch to tab2 (operation history): the file area hides.
    h.get_by_role_and_label(Role::Button, "Operation history").click();
    h.run_steps(3);
    assert!(h.state().history_panel.open);
    h.get_by_label("Search history");
    assert!(h.query_by_label("Open files").is_none(), "the file area is hidden while tab2 shows");

    // Leaving the pane lets tab2 auto-hide after ITS own hidetime, hiding the operation history
    // content too; only the two tab buttons remain.
    let cells = h.state().grid.cells_rect.expect("the sheet is drawn");
    h.input_mut().events.push(Event::PointerMoved(cells.center()));
    h.run_steps(2);
    std::thread::sleep(std::time::Duration::from_millis(700));
    h.run_steps(3);
    assert!(h.state().file_list.collapsed(), "the operation history tab auto-hides after its own hidetime");
    assert!(h.query_by_label("Search history").is_none(), "the operation history content hides completely");
    assert!(h.query_by_label("Open files").is_none());
    let (_, history_tab) = tab_buttons(&h);
    // Moving into the rail reopens the active tab (still tab2).
    h.input_mut().events.push(Event::PointerMoved(history_tab.center()));
    h.run_steps(3);
    assert!(!h.state().file_list.collapsed(), "moving into the rail reopens the active tab");
    h.get_by_label("Search history");
    assert!(h.state().history_panel.open, "reopening from the rail keeps the active tab (tab2)");
    assert!(h.query_by_label("Open files").is_none(), "tab1 stays hidden while tab2 is active");

    // With the right-docked sidebar the rail stays under the pointer: clicking the active tab
    // hides the content and the manual collapse holds while the pointer rests on the rail; leaving
    // and coming back opens the active tab again.
    let htab = h.get_by_role_and_label(Role::Button, "Operation history").rect();
    h.input_mut().events.push(Event::PointerMoved(htab.center()));
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Operation history").click();
    h.run_steps(3);
    assert!(h.state().file_list.collapsed(), "clicking the active tab hides the operation history");
    assert!(h.query_by_label("Search history").is_none());
    h.input_mut().events.push(Event::PointerMoved(htab.center()));
    h.run_steps(3);
    assert!(h.state().file_list.collapsed(), "the manual collapse holds while the pointer rests on the right-hand tab button");
    h.input_mut().events.push(Event::PointerMoved(cells.center()));
    h.run_steps(2);
    let htab = h.get_by_role_and_label(Role::Button, "Operation history").rect();
    h.input_mut().events.push(Event::PointerMoved(htab.center()));
    h.run_steps(3);
    assert!(!h.state().file_list.collapsed(), "leaving and coming back to the rail opens the active tab");
    h.get_by_label("Search history");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hidetime_zero_never_hides_and_dock_left_places_the_sidebar_left() {
    let dir = temp_dir("filespace-zero");
    let alpha = dir.join("alpha.xlsx");
    write_book(&alpha);
    std::fs::write(
        dir.join("setting.yaml"),
        "display:\n  space:\n    dock: left\n    openedfile:\n      hidetime: 0\n    history:\n      hidetime: 0\n",
    )
    .unwrap();
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    std::thread::sleep(std::time::Duration::from_millis(700));
    h.run_steps(3);
    assert!(!h.state().file_list.collapsed(), "hidetime: 0 never hides the file area");
    let grid = h.state().grid.rect.expect("the sheet is drawn");
    let row = h.get_by_role_and_label(Role::Button, &label(&alpha)).rect();
    assert!(row.right() < grid.left(), "dock: left puts the list left of the sheet again: {row:?} vs {grid:?}");
    let (tab, _) = tab_buttons(&h);
    assert!(tab.right() <= grid.left() + 1.0, "the tab rail is at the right edge of the left-docked sidebar: {tab:?} vs {grid:?}");
    // The operation history tab also never hides with hidetime 0.
    h.get_by_role_and_label(Role::Button, "Operation history").click();
    h.run_steps(3);
    std::thread::sleep(std::time::Duration::from_millis(700));
    h.run_steps(3);
    assert!(!h.state().file_list.collapsed(), "hidetime: 0 never hides the operation history");
    h.get_by_label("Search history");

    let _ = std::fs::remove_dir_all(&dir);
}

/// Visual check for the pane; set `GRIDCRAFT_FILE_SIDEBAR_SCREENSHOT` to a PNG path to render it.
#[test]
fn file_sidebar_preview() {
    let Ok(out) = std::env::var("GRIDCRAFT_FILE_SIDEBAR_SCREENSHOT") else { return };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-preview/demo");
    let root = root.as_path();
    let app_dir = root.join("app");
    let folder = root.join(r"abc\def");
    let other = root.join(r"abc\gg");
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(&app_dir).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    for name in ["diag.xlsx", "mem.xlsx"] {
        write_book(&root.join("abc").join(name));
    }
    for name in ["note.xlsx", "note2.xlsx"] {
        write_book(&folder.join(name));
    }
    write_book(&other.join("gg.xlsx"));
    let history = vec![
        other.join("gg.xlsx").to_string_lossy().into_owned(),
        folder.join("note.xlsx").to_string_lossy().into_owned(),
        folder.join("note2.xlsx").to_string_lossy().into_owned(),
    ];
    std::fs::write(app_dir.join("memory.yaml"), file_memory::render_memory(&Memory { history, ..Memory::default() })).unwrap();
    let mut h = attached_harness(&app_dir);
    h.state_mut().open_path(root.join(r"abc\diag.xlsx").to_str().unwrap());
    h.state_mut().open_path(root.join(r"abc\mem.xlsx").to_str().unwrap());
    h.run_steps(5);
    h.render().unwrap().save(&out).unwrap();
    let note = label(&folder.join("note.xlsx"));
    h.get_by_role_and_label(Role::Button, &note).click();
    h.run_steps(5);
    h.render().unwrap().save(out.replace(".png", "-opened.png")).unwrap();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_name_and_dir_templates_format_the_rows_and_the_status_preview() {
    let root = temp_dir("templates");
    let app_dir = root.join("app");
    std::fs::create_dir_all(&app_dir).unwrap();
    let alpha = root.join("alpha.xlsx");
    let beta = root.join("beta.xlsx");
    write_book(&alpha);
    write_book(&beta);
    // A two-line opened format of the user's own and a history format without a directory line.
    std::fs::write(
        app_dir.join("setting.yaml"),
        "local:\n  opened:\n    name: \"{fn} · {e}\"\n    dir: \"«{dir}»\"\n  history:\n    name: \"{fne}\"\n    dir: \"\"\n",
    )
    .unwrap();
    let mut h = attached_harness(&app_dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    let dir = format!("«{}»", root.display());
    let opened = h.state().file_open_entries();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].name, "alpha · xlsx");
    assert_eq!(opened[0].dir.as_deref(), Some(dir.as_str()));
    assert_eq!(opened[0].label, format!("alpha · xlsx {dir}"));
    // The row paints the two templates on its two lines; the buttons and tooltips use the name line.
    let row = h.get_by_role_and_label(Role::Button, &format!("alpha · xlsx {dir}")).rect();
    assert!(text_in_row(&h, row, "alpha · xlsx").is_some(), "the name template is the first line");
    assert!(text_in_row(&h, row, &dir).is_some(), "the dir template is the second line");
    h.get_by_role_and_label(Role::Button, "Close alpha · xlsx");
    // Ready's two sides follow the same templates (trimmed).
    let ready = h.get_by_label("Ready").rect();
    let name = h.get_by_label("alpha · xlsx").rect();
    let dir_label = h.get_by_label(&dir).rect();
    assert!(name.right() <= ready.left() + 0.5 && ready.right() <= dir_label.left() + 0.5);

    // Beta opens in another window (alpha is a file, not the untouched blank sheet); closing
    // alpha puts it into history, formatted by local.history: its name template only, with the
    // empty dir template leaving the gray line out.
    h.state_mut().open_path(beta.to_str().unwrap());
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Close alpha · xlsx").click();
    h.run_steps(4);
    let history = h.state().file_history_entries();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].name, "alpha.xlsx");
    assert_eq!(history[0].dir, None);
    assert_eq!(history[0].label, "alpha.xlsx");
    let row = h.get_by_role_and_label(Role::Button, "alpha.xlsx").rect();
    assert!(text_in_row(&h, row, "alpha.xlsx").is_some());
    assert!(text_in_row(&h, row, &dir).is_none(), "the history row has no directory line");
    assert_eq!(h.state().file_open_entries()[0].name, "beta · xlsx");
    assert_eq!(h.state().file_list.hint_name(), Some("beta · xlsx"));
    assert_eq!(h.state().file_list.hint_dir(), Some(dir.as_str()));

    // The earlier one-line format is still read and split into the same two lines.
    std::fs::write(app_dir.join("setting.yaml"), "local:\n  opened: \"{fne} @ {dir}\"\n  history: \"{fne}\"\n").unwrap();
    let mut h = attached_harness(&app_dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    let opened = h.state().file_open_entries();
    assert_eq!(opened[0].name, "alpha.xlsx @");
    assert_eq!(opened[0].dir.as_deref(), Some(root.to_string_lossy().as_ref()));
    let row = h.get_by_role_and_label(Role::Button, &opened[0].label).rect();
    assert!(text_in_row(&h, row, "alpha.xlsx @").is_some());
    assert!(text_in_row(&h, row, root.to_string_lossy().as_ref()).is_some());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn warning_mdi_false_skips_the_open_time_warning_box_but_keeps_the_notice() {
    let dir = temp_dir("warnings");
    // A CSV date column whose every date is ambiguous warns when it is opened.
    let csv = dir.join("dates.csv");
    std::fs::write(&csv, "date,amount\n01/02/2024,10\n03/04/2024,20\n").unwrap();

    // The default (warning-mdi true) shows the engine's warning message box as before.
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(csv.to_str().unwrap());
    h.run_steps(4);
    let message = h.state().message.clone().expect("the warning box is shown by default");
    assert!(message.1.contains("ambiguous"), "{message:?}");
    assert!(h.state().notice.as_ref().is_some_and(|n| n.text.contains("ambiguous")), "the notice bar names the warning too");
    h.get_by_label("  OK  ");

    // `local.display.warning-mdi: false`: no message box; the notice bar still carries the warning.
    std::fs::write(dir.join("setting.yaml"), "local:\n  display:\n    warning-mdi: false\n").unwrap();
    let mut h = attached_harness(&dir);
    assert!(!h.state().file_list.formats().warning_mdi);
    h.state_mut().open_path(csv.to_str().unwrap());
    h.run_steps(4);
    assert!(h.state().message.is_none(), "warning-mdi false means no warning message box: {:?}", h.state().message);
    assert!(h.query_by_label("  OK  ").is_none(), "no dialog box is drawn");
    assert!(
        h.state().notice.as_ref().is_some_and(|n| n.text.contains("ambiguous")),
        "the non-blocking notice bar still carries the warning: {:?}",
        h.state().notice.as_ref().map(|n| &n.text)
    );
    h.get_by_label("Ready");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn editing_setting_yaml_is_read_again_on_the_next_file_open() {
    let dir = temp_dir("reload");
    let a = dir.join("a.csv");
    let b = dir.join("b.csv");
    let content = "date,amount\n01/02/2024,10\n03/04/2024,20\n";
    std::fs::write(&a, content).unwrap();
    std::fs::write(&b, content).unwrap();
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(a.to_str().unwrap());
    h.run_steps(4);
    assert!(h.state().message.as_ref().is_some_and(|(_, m)| m.contains("ambiguous")), "the default shows the open-time warning box");
    h.state_mut().run("ui.message.dismiss", serde_json::json!({})).unwrap();
    h.state_mut().run("ui.notice.dismiss", serde_json::json!({})).unwrap();
    h.run_steps(2);

    // Turn the warning box off while the app is running: the next open reads setting.yaml again.
    std::fs::write(dir.join("setting.yaml"), "local:\n  display:\n    warning-mdi: false\n").unwrap();
    h.state_mut().open_path(b.to_str().unwrap());
    h.run_steps(4);
    assert!(h.state().message.is_none(), "the edited setting suppresses the box without a restart: {:?}", h.state().message);
    assert!(h.state().notice.as_ref().is_some_and(|n| n.text.contains("ambiguous")), "the notice still names the warning");

    // An edited row template shows on the rows from the next open too (here re-opening b, which
    // only switches to its workbook, still reads setting.yaml first).
    std::fs::write(
        dir.join("setting.yaml"),
        "local:\n  opened:\n    name: \"{fn} ({e})\"\n    dir: \"\"\n  history:\n    name: \"{fne}\"\n    dir: \"\"\n",
    )
    .unwrap();
    h.state_mut().open_path(b.to_str().unwrap());
    h.run_steps(4);
    let opened = h.state().file_open_entries();
    assert_eq!(opened.len(), 2);
    assert!(opened.iter().any(|e| e.path.as_deref().is_some_and(|p| p.ends_with("b.csv")) && e.name == "b (csv)" && e.dir.is_none()), "{opened:?}");
    assert!(opened.iter().any(|e| e.path.as_deref().is_some_and(|p| p.ends_with("a.csv")) && e.name == "a (csv)"), "{opened:?}");
    h.get_by_role_and_label(Role::Button, "b (csv)");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn favourite_rows_read_path_then_unfavourite_new_window_and_locate() {
    let (h, dir, alpha_label, _beta_label, gamma_label) = file_area_harness("favourite-order");
    // The favourite row (gamma) has no close/remove button: the path opens the file, then the
    // controls are Unfavourite, New window and Locate, left to right.
    let row = h.get_by_role_and_label(Role::Button, &gamma_label).rect();
    let unfav = h.get_by_role_and_label(Role::Button, "Remove gamma.xlsx from favourites").rect();
    let new_button = h.get_by_role_and_label(Role::Button, "Open gamma.xlsx in a new window").rect();
    let locate = h.get_by_role_and_label(Role::Button, "Show gamma.xlsx in File Explorer").rect();
    let edge = h.state().grid.rect.expect("the sheet is drawn").left();
    assert!(row.right() <= unfav.left() + 0.5, "the favourite path/name area is left of Unfavourite: {row:?} vs {unfav:?}");
    assert!(unfav.right() <= new_button.left() + 0.5, "Unfavourite is left of New window: {unfav:?} vs {new_button:?}");
    assert!(new_button.right() <= locate.left() + 0.5, "Locate is right of New window: {new_button:?} vs {locate:?}");
    assert!(locate.right() < edge, "Locate is the rightmost control, before the sheet");
    assert!((locate.center().y - new_button.center().y).abs() <= 0.5, "the Locate icon shares the row's centre line");
    assert!(h.query_by_role_and_label(Role::Button, "Close gamma.xlsx").is_none(), "a favourite row has no close button");
    assert!(h.query_by_role_and_label(Role::Button, "Remove gamma.xlsx from history").is_none(), "a favourite row has no history-remove button");
    // The open row above reads name, Close, star, New window, Locate.
    let open_close = h.get_by_role_and_label(Role::Button, "Close alpha.xlsx").rect();
    let open_label = h.get_by_role_and_label(Role::Button, &alpha_label).rect();
    let open_fav = h.get_by_role_and_label(Role::Button, "Add alpha.xlsx to favourites").rect();
    assert!(open_label.right() <= open_close.left() + 0.5, "open rows put Close right of the name");
    assert!(open_close.right() <= open_fav.left() + 0.5, "the star follows Close on open rows");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn locate_buttons_and_command_reveal_the_file_in_the_file_manager() {
    let dir = temp_dir("locate");
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    let gamma = dir.join("gamma.xlsx");
    write_book(&alpha);
    write_book(&beta);
    write_book(&gamma);
    std::fs::write(
        dir.join("memory.yaml"),
        file_memory::render_memory(&Memory {
            history: vec![beta.to_string_lossy().into_owned()],
            favourite: vec![gamma.to_string_lossy().into_owned()],
            ..Memory::default()
        }),
    )
    .unwrap();
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let log = calls.clone();
    let services = Services {
        reveal_file: Some(Box::new(move |path: &str| {
            log.lock().unwrap().push(path.to_string());
            Ok(())
        })),
        ..Default::default()
    };
    let mut session = Session::new();
    session.new_workbook();
    let mut app = prepare(SheetApp::new(session, services));
    app.attach_file_memory(dir.clone());
    let mut h = harness_with(builder().with_size(vec2(1280.0, 820.0)), app, 4);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    let key = |p: &Path| file_memory::path_key(p.to_str().unwrap());

    // Open, history and favourite rows each have a Locate button that asks the host to reveal
    // that row's file.
    for label in ["Show alpha.xlsx in File Explorer", "Show beta.xlsx in File Explorer", "Show gamma.xlsx in File Explorer"] {
        h.get_by_role_and_label(Role::Button, label).click();
        h.run_steps(2);
    }
    let keys: Vec<String> = calls.lock().unwrap().iter().map(|p| file_memory::path_key(p)).collect();
    assert_eq!(keys, [key(&alpha), key(&beta), key(&gamma)], "each row's Locate button reveals that row's file");

    // `ui.fileList.locate {path}` and the no-path form (active workbook's file).
    let r = h.state_mut().run("ui.fileList.locate", serde_json::json!({"path": gamma.to_str().unwrap()})).unwrap();
    assert_eq!(file_memory::path_key(r["path"].as_str().unwrap()), key(&gamma));
    assert_eq!(file_memory::path_key(r["dir"].as_str().unwrap()), key(&dir));
    h.state_mut().run("ui.fileList.locate", serde_json::json!({})).unwrap();
    let called = calls.lock().unwrap().clone();
    assert_eq!(called.len(), 5);
    assert_eq!(file_memory::path_key(called[4].as_str()), key(&alpha), "no path locates the active workbook's file");

    // A missing file is refused before reaching the host; an untitled workbook has no file.
    let missing = dir.join("missing.xlsx");
    let err = h.state_mut().run("ui.fileList.locate", serde_json::json!({"path": missing.to_str().unwrap()})).unwrap_err();
    assert!(err.contains("does not exist"), "{err}");
    h.state_mut().session.new_workbook();
    h.run_steps(2);
    let err = h.state_mut().run("ui.fileList.locate", serde_json::json!({})).unwrap_err();
    assert!(err.contains("no save path"), "{err}");
    assert_eq!(calls.lock().unwrap().len(), 5, "refused locates never reach the file manager");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn starring_open_and_history_rows_pins_them_below_history_in_memory_yaml() {
    let dir = temp_dir("favourite");
    let work = dir.join("work");
    let alpha = work.join("alpha.xlsx");
    let old = work.join("old.xlsx");
    write_book(&alpha);
    write_book(&old);
    std::fs::write(
        dir.join("memory.yaml"),
        file_memory::render_memory(&Memory { history: vec![old.to_string_lossy().into_owned()], ..Memory::default() }),
    )
    .unwrap();
    std::fs::write(
        dir.join("setting.yaml"),
        "local:\n  opened:\n    name: \"{fne}\"\n    dir: \"[{dir}]\"\n  history:\n    name: \"{fne}\"\n    dir: \"[{dir}]\"\n  favourite:\n    name: \"FAV {fne}\"\n    dir: \"[{dir}]\"\n",
    )
    .unwrap();
    let mut h = attached_harness(&dir);
    assert!(h.state().file_list_json()["favourite"].as_array().unwrap().is_empty(), "no favourites before any star");
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    assert!(h.state().file_open_entries().iter().any(|e| e.path.as_deref() == alpha.to_str()), "alpha is an open row");

    // The open row carries a star: clicking it pins alpha at the end of the favourite list, which
    // sits below the whole History section.
    h.get_by_role_and_label(Role::Button, "Add alpha.xlsx to favourites").click();
    h.run_steps(5);
    let fav = h.state().file_favourite_entries();
    assert_eq!(fav.len(), 1);
    assert_eq!(fav[0].name, "FAV alpha.xlsx", "favourite rows use setting.yaml's favourite templates");
    let history_label = h.state().file_history_entries()[0].label.clone();
    let history_top = h.get_by_role_and_label(Role::Button, &history_label).rect().top();
    let alpha_row = h.get_by_role_and_label(Role::Button, &fav[0].label).rect();
    assert!(alpha_row.top() > history_top, "favourite rows sit below history: {} vs {}", alpha_row.top(), history_top);
    h.get_by_label("Favourite");
    let memory = std::fs::read_to_string(dir.join("memory.yaml")).unwrap();
    assert!(memory.contains(&format!("favourite:\n  - {}\n", alpha.display())), "the star appends the path to memory.yaml: {memory}");

    // A history row has a star too, and its file goes after the earlier favourite.
    h.get_by_role_and_label(Role::Button, "Add old.xlsx to favourites").click();
    h.run_steps(5);
    let fav = h.state().file_favourite_entries();
    let names: Vec<&str> = fav.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["FAV alpha.xlsx", "FAV old.xlsx"], "a newly starred file is added at the end");
    let saved = file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap());
    assert_eq!(saved.favourite, vec![alpha.to_string_lossy().into_owned(), old.to_string_lossy().into_owned()]);
    assert_eq!(saved.history, vec![old.to_string_lossy().into_owned()], "starring does not move files between the lists");
    // A favourite is an extra pin, not a move: alpha is still an open row and old is still history.
    assert!(h.state().file_open_entries().iter().any(|e| e.path.as_deref() == alpha.to_str()));
    assert_eq!(h.state().file_history_entries().len(), 1);

    // A fresh run reads the favourites back from memory.yaml (the templates from setting.yaml).
    let mut h = attached_harness(&dir);
    let fav = h.state().file_favourite_entries();
    assert_eq!(fav.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["FAV alpha.xlsx", "FAV old.xlsx"]);
    h.get_by_role_and_label(Role::Button, &fav[0].label);

    // Favourite rows have their own unstar button: it takes the file out of the list and out of
    // memory.yaml at once, leaving the history and open rows alone.
    h.get_by_role_and_label(Role::Button, "Remove FAV old.xlsx from favourites").click();
    h.run_steps(5);
    let fav = h.state().file_favourite_entries();
    assert_eq!(fav.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["FAV alpha.xlsx"]);
    let saved = file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap());
    assert_eq!(saved.favourite, vec![alpha.to_string_lossy().into_owned()], "the unstarred file is gone from the favourite list");
    assert_eq!(saved.history, vec![old.to_string_lossy().into_owned()], "unstarring leaves history untouched");

    h.get_by_role_and_label(Role::Button, "Remove FAV alpha.xlsx from favourites").click();
    h.run_steps(5);
    assert!(h.state().file_favourite_entries().is_empty());
    h.get_by_label("No favourite files yet.");
    let memory = std::fs::read_to_string(dir.join("memory.yaml")).unwrap();
    assert!(!memory.contains("favourite:"), "an empty favourite list is left out of memory.yaml: {memory}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn history_is_kept_to_five_and_an_older_memory_is_trimmed_at_startup() {
    let dir = temp_dir("history-five");
    let paths: Vec<String> = (0..8).map(|i| dir.join(format!("old{i}.xlsx")).to_string_lossy().into_owned()).collect();
    for p in &paths {
        write_book(Path::new(p));
    }
    // An older memory.yaml (the previous build kept far more) with eight remembered files.
    std::fs::write(dir.join("memory.yaml"), file_memory::render_memory(&Memory { history: paths.clone(), ..Memory::default() })).unwrap();
    let mut h = attached_harness(&dir);
    let shown: Vec<String> = h.state().file_history_entries().iter().map(|e| e.path.clone()).collect();
    assert_eq!(shown, paths[..5].to_vec(), "only the newest five history rows are shown");
    let saved = file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap());
    assert_eq!(saved.history, paths[..5].to_vec(), "the startup trim is written back to memory.yaml");

    // Remembering a sixth file drops the oldest: the list stays at five.
    let newest = dir.join("newest.xlsx");
    write_book(&newest);
    h.state_mut().open_path(newest.to_str().unwrap());
    h.run_steps(4);
    h.state_mut().run("ui.fileList.close", serde_json::json!({"path": newest.to_str().unwrap()})).unwrap();
    h.run_steps(6);
    let hist = h.state().file_history_entries();
    assert_eq!(hist.len(), 5);
    assert_eq!(hist[0].path, newest.to_string_lossy());
    assert_eq!(hist[4].path, paths[3], "the oldest remembered file fell off the end");
    let saved = file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap());
    assert_eq!(saved.history.len(), 5);
    assert_eq!(saved.history[0], newest.to_string_lossy());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_dragged_file_list_width_is_remembered_in_memory_yaml() {
    let dir = temp_dir("width");
    let alpha = dir.join("alpha.xlsx");
    write_book(&alpha);
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    let before = h.state().grid.rect.expect("the sheet is drawn");
    let edge = before.left();
    let y = edge_y(&h);
    drag(&mut h, pos2(edge - 1.0, y), pos2(edge + 120.0, y));
    let after = h.state().grid.rect.expect("the sheet is drawn");
    assert!(after.left() > edge + 80.0, "the pane was dragged wider: {edge} -> {}", after.left());
    let drawn_width = h.state().file_list_json()["settings"]["filespace"]["width"].as_f64().unwrap();
    // The write is debounced: it lands once the width has stopped changing.
    std::thread::sleep(std::time::Duration::from_millis(500));
    h.run_steps(3);
    let memory = std::fs::read_to_string(dir.join("memory.yaml")).unwrap();
    let saved = file_memory::parse_memory(&memory);
    let stored = saved.filespace_width.expect("the width is written to memory.yaml");
    assert!((stored as f64 - drawn_width).abs() <= 1.0, "memory.yaml stores the drawn width: {stored} vs {drawn_width}\n{memory}");
    assert!(memory.contains("filespace:\n  width: "), "{memory}");

    // A fresh run restores the same pane width from memory.yaml.
    let h = attached_harness(&dir);
    let restored = h.state().grid.rect.expect("the sheet is drawn");
    assert!((restored.left() - after.left()).abs() <= 2.0, "the remembered width comes back: {} vs {}", restored.left(), after.left());
    assert_eq!(h.state().file_list_json()["settings"]["filespace"]["width"].as_f64().unwrap().round() as u32, stored);

    let _ = std::fs::remove_dir_all(&dir);
}

/// A y coordinate inside the file pane (its rows), clear of the title and the bottom.
fn edge_y(h: &Harness) -> f32 {
    h.state().grid.rect.expect("the sheet is drawn").center().y
}

#[test]
fn editing_setting_yaml_reloads_without_opening_a_file() {
    let dir = temp_dir("auto-reload-setting");
    let alpha = dir.join("alpha.xlsx");
    let old = dir.join("old.xlsx");
    write_book(&alpha);
    write_book(&old);
    std::fs::write(
        dir.join("memory.yaml"),
        file_memory::render_memory(&Memory { history: vec![old.to_string_lossy().into_owned()], ..Memory::default() }),
    )
    .unwrap();
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    let before = h.state().grid.rect.expect("the sheet is drawn");
    assert_eq!(h.state().file_history_entries()[0].name, "old.xlsx", "the default history template is in effect");

    // Edit setting.yaml while the app runs: row templates, the warning flag and the dock side all
    // change. Nothing is opened and no command runs: the poll picks the edit up by itself.
    std::fs::write(
        dir.join("setting.yaml"),
        "local:\n  display:\n    warning-mdi: false\n    filespace:\n      dock: right\n      hidetime: 0\n  opened:\n    name: \"NAME {fn}\"\n    dir: \"\"\n  history:\n    name: \"{fn} ({e})\"\n    dir: \"\"\n  favourite:\n    name: \"FAV {fn}\"\n    dir: \"[{dir}]\"\n",
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    h.run_steps(5);
    let snap = h.state().file_list_json();
    assert_eq!(snap["settings"]["opened"]["name"], "NAME {fn}", "the edited template is read without a file open");
    assert_eq!(snap["settings"]["history"]["name"], "{fn} ({e})");
    assert_eq!(snap["settings"]["warningMdi"], false, "the edited warning flag is read too");
    assert_eq!(snap["settings"]["filespace"]["dock"], "right", "the edited dock side is read");
    let opened = h.state().file_open_entries();
    assert!(
        opened.iter().any(|e| e.path.as_deref() == alpha.to_str() && e.name == "NAME alpha"),
        "the open row now uses the edited template: {opened:?}"
    );
    assert_eq!(h.state().file_history_entries()[0].label, "old (xlsx)", "the history row uses the edited template");
    // The pane moved to the right of the sheet (the old layout had it on the left).
    let after = h.state().grid.rect.expect("the sheet is drawn");
    assert!(after.right() < before.right() - 100.0, "the file list now docks right: {after:?} vs {before:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn editing_memory_yaml_reloads_history_favourites_and_the_remembered_width() {
    let dir = temp_dir("auto-reload-memory");
    let alpha = dir.join("alpha.xlsx");
    let beta = dir.join("beta.xlsx");
    let old = dir.join("old.xlsx");
    for p in [&alpha, &beta, &old] {
        write_book(p);
    }
    let mut h = attached_harness(&dir);
    h.state_mut().open_path(alpha.to_str().unwrap());
    h.run_steps(4);
    let before_width = h.state().grid.rect.expect("the sheet is drawn");
    assert!(h.state().file_history_entries().is_empty());
    assert!(h.state().file_favourite_entries().is_empty());

    // Edit memory.yaml while the app runs: a new history, a pinned favourite and a wider pane.
    let written = file_memory::render_memory(&Memory {
        history: vec![beta.to_string_lossy().into_owned(), old.to_string_lossy().into_owned()],
        favourite: vec![alpha.to_string_lossy().into_owned()],
        filespace_width: Some(460),
        ..Memory::default()
    });
    std::fs::write(dir.join("memory.yaml"), &written).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    h.run_steps(6);
    let snap = h.state().file_list_json();
    let history: Vec<&str> = snap["history"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(history, ["beta.xlsx", "old.xlsx"], "the history edited in memory.yaml is shown without a restart");
    let fav = h.state().file_favourite_entries();
    assert_eq!(fav.len(), 1);
    assert_eq!(fav[0].path, alpha.to_string_lossy(), "the favourite edited in memory.yaml is shown");
    h.get_by_label("Favourite");
    assert_eq!(snap["settings"]["filespace"]["width"], 460.0, "the width edited in memory.yaml is applied to the pane");
    let after_width = h.state().grid.rect.expect("the sheet is drawn");
    assert!(
        after_width.left() > before_width.left() + 120.0,
        "the pane is now as wide as the edited width says: {after_width:?} vs {before_width:?}"
    );
    assert_eq!(file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap()).filespace_width, Some(460));

    // The app's own writes still work after a reload, and the next poll does not undo them: star a
    // second file (the write appends to memory.yaml), wait for the poll, and the state stays.
    h.state_mut().run("ui.fileList.favourite", serde_json::json!({"path": beta.to_str().unwrap()})).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(600));
    h.run_steps(4);
    let names: Vec<String> = h.state().file_favourite_entries().iter().map(|e| e.name.clone()).collect();
    assert_eq!(names.len(), 2, "the star survives the reload poll: {names:?}");
    let saved = file_memory::parse_memory(&std::fs::read_to_string(dir.join("memory.yaml")).unwrap());
    assert_eq!(
        saved.favourite,
        vec![alpha.to_string_lossy().into_owned(), beta.to_string_lossy().into_owned()],
        "memory.yaml keeps the app's own write"
    );
    assert_eq!(saved.filespace_width, Some(460), "the remembered width stays");
    assert_eq!(h.state().file_history_entries().len(), 2, "the reloaded history stays");

    let _ = std::fs::remove_dir_all(&dir);
}
