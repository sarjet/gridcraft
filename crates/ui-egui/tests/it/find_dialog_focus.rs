//! Opening Find and Replace puts the cursor in "Find what", so the user can type at once; Ctrl+F
//! brings it back after a click on the sheet, the box shows what the cell under the cursor holds
//! and where that is, and a pasted search is trimmed before it is looked for.

use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::Queryable as _;
use gridcraft_ui_egui::SheetApp;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// Ctrl on Windows and Linux sets both `ctrl` and `command`.
const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };

fn harness() -> Harness {
    crate::support::blank_harness(6)
}

fn type_after_shortcut(k: Key) -> Option<serde_json::Value> {
    let mut h = harness();
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: CTRL });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: CTRL });
    h.run_steps(6);
    h.input_mut().events.push(Event::Text("abc".into()));
    h.run_steps(6);
    let d = h.state().dialog.as_ref().expect("find dialog is open");
    assert_eq!(d.name, "find");
    d.values.get("what").cloned()
}

#[test]
fn typing_right_after_ctrl_f_fills_find_what() {
    assert_eq!(type_after_shortcut(Key::F), Some(json!("abc")));
}

#[test]
fn typing_right_after_ctrl_h_fills_find_what() {
    assert_eq!(type_after_shortcut(Key::H), Some(json!("abc")));
}

/// With a range selected, Find All in the dialog lists only the matches inside it, as in Excel
/// (#3224); with one cell selected it searches the whole sheet.
#[test]
fn find_all_with_a_range_selected_searches_only_the_range() {
    use egui_kittest::kittest::Queryable;
    for (range, expected) in [("B1:B3", 2), ("C5", 4)] {
        let mut h = harness();
        let app = h.state_mut();
        app.session.execute("range.setValues", json!({"range": "A1:B3", "values": [["pear", "pear"], ["fig", "fig"], ["pear", "pear"]]})).unwrap();
        app.session.execute("selection.set", json!({"range": range})).unwrap();
        h.run_steps(2);
        h.input_mut().events.push(Event::Key { key: Key::F, physical_key: Some(Key::F), pressed: true, repeat: false, modifiers: CTRL });
        h.input_mut().events.push(Event::Key { key: Key::F, physical_key: Some(Key::F), pressed: false, repeat: false, modifiers: CTRL });
        h.run_steps(6);
        h.input_mut().events.push(Event::Text("pear".into()));
        h.run_steps(4);
        h.get_by_label("Find All").click();
        h.run_steps(4);
        let d = h.state().dialog.as_ref().expect("find dialog is open");
        let count = d.result.as_ref().map(|r| r["count"].clone());
        assert_eq!(count, Some(json!(expected)), "{range} selected");
    }
}

fn press_ctrl(h: &mut Harness, k: Key) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: CTRL });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: CTRL });
    h.run_steps(6);
}

fn type_text(h: &mut Harness, text: &str) {
    h.input_mut().events.push(Event::Text(text.into()));
    h.run_steps(6);
}

fn click_enter(h: &mut Harness) {
    let enter = Event::Key { key: Key::Enter, physical_key: Some(Key::Enter), pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let release = Event::Key { key: Key::Enter, physical_key: Some(Key::Enter), pressed: false, repeat: false, modifiers: Modifiers::NONE };
    h.input_mut().events.extend([enter, release]);
    h.run_steps(6);
}

fn what(h: &Harness) -> Option<serde_json::Value> {
    h.state().dialog.as_ref().and_then(|d| d.values.get("what").cloned())
}

fn set_cells(h: &mut Harness, range: &str, values: serde_json::Value, selection: &str) {
    let app = h.state_mut();
    app.session.execute("range.setValues", json!({"range": range, "values": values})).unwrap();
    app.session.execute("selection.set", json!({"cell": selection})).unwrap();
    h.run_steps(3);
}

fn active_cell(h: &Harness) -> Option<String> {
    h.state().session.active().map(|d| d.selection.active.a1())
}

#[test]
fn ctrl_f_starts_with_the_current_cell_text_and_shows_where_the_cursor_is() {
    let mut h = harness();
    set_cells(&mut h, "B2:B3", json!([["alpha"], ["alpha"]]), "B2");
    press_ctrl(&mut h, Key::F);
    // The Find what box starts with the text of the cell the cursor is on ...
    assert_eq!(what(&h), Some(json!("alpha")), "Ctrl+F shows what the cell under the cursor holds");
    // ... the dialog says where that is (the reference from the Name Box) ...
    h.get_by_label("Current cell: B2");
    // ... and the text is selected: typing replaces it instead of appending to it.
    type_text(&mut h, "beta");
    assert_eq!(what(&h), Some(json!("beta")), "typing replaces the selected current-cell text");
}

#[test]
fn ctrl_f_refocuses_find_what_after_the_focus_moved_elsewhere() {
    let mut h = harness();
    set_cells(&mut h, "A1:A3", json!([["apple"], [""], ["apple"]]), "A1");
    press_ctrl(&mut h, Key::F);
    assert_eq!(what(&h), Some(json!("apple")));
    // Something else takes the keyboard focus (a click on the sheet does the same).
    h.ctx.memory_mut(|m| m.request_focus(egui::Id::unique("somewhere.else")));
    h.run_steps(2);
    assert!(!h.ctx.text_edit_focused(), "the Find box has lost the focus");
    // Ctrl+F again puts the caret back in "Find what"; the dialog is still the one Find dialog,
    // and because the search box was already open the caret goes to the end: typing extends the
    // search text instead of replacing it.
    press_ctrl(&mut h, Key::F);
    type_text(&mut h, "grape");
    assert_eq!(what(&h), Some(json!("applegrape")), "Ctrl+F on the already-open search box puts the caret at the end");
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name.as_str()), Some("find"));
}

#[test]
fn ctrl_f_while_the_dialog_is_open_extends_the_search_text_without_reselecting() {
    let mut h = harness();
    set_cells(&mut h, "A1:A3", json!([["apple"], [""], ["apple"]]), "A1");
    // The first Ctrl+F opens the dialog with the current cell text selected: typing replaces it.
    press_ctrl(&mut h, Key::F);
    assert_eq!(what(&h), Some(json!("apple")));
    type_text(&mut h, "z");
    assert_eq!(what(&h), Some(json!("z")), "the first Ctrl+F selects the whole prefilled text");
    // The search box is now open: Ctrl+F moves the caret to the end, so typing appends.
    press_ctrl(&mut h, Key::F);
    type_text(&mut h, "zz");
    assert_eq!(what(&h), Some(json!("zzz")), "Ctrl+F while the search box is already open appends at the end");
    // A second Ctrl+F straight afterwards also appends at the end of the longer text.
    press_ctrl(&mut h, Key::F);
    type_text(&mut h, "a");
    assert_eq!(what(&h), Some(json!("zzza")));
}

#[test]
fn enter_finds_the_next_match_keeps_the_caret_in_the_box_and_shows_the_new_position() {
    let mut h = harness();
    set_cells(&mut h, "A1:A3", json!([["apple"], [""], ["apple"]]), "A1");
    press_ctrl(&mut h, Key::F);
    assert_eq!(what(&h), Some(json!("apple")));
    click_enter(&mut h);
    assert_eq!(active_cell(&h).as_deref(), Some("A3"), "Enter runs Find Next and moves the cursor to the next match");
    h.get_by_label("Current cell: A3");
    // The caret is still in the box: editing the search text goes on without another Ctrl+F.
    type_text(&mut h, "grape");
    assert_eq!(what(&h), Some(json!("grape")), "typing after Enter still goes into the Find box");
}

#[test]
fn pasted_search_text_is_searched_without_its_surrounding_whitespace() {
    let mut h = harness();
    set_cells(&mut h, "A1:B3", json!([["pear", "fig"], ["fig", "pear"], ["pear", "fig"]]), "A1");
    press_ctrl(&mut h, Key::F);
    assert_eq!(what(&h), Some(json!("pear")));
    type_text(&mut h, "  pear  ");
    assert_eq!(what(&h), Some(json!("  pear  ")), "the box keeps what was pasted");
    h.get_by_label("Find All").click();
    h.run_steps(4);
    let d = h.state().dialog.as_ref().expect("find dialog is open");
    assert_eq!(d.result.as_ref().map(|r| r["count"].clone()), Some(json!(3)), "the pasted spaces around the text are ignored when searching");
    // Find Next uses the trimmed text too: it moves to the next match instead of failing.
    h.get_by_label("Find Next").click();
    h.run_steps(4);
    assert_eq!(active_cell(&h).as_deref(), Some("B2"), "the trimmed text finds the next match");
}

#[test]
fn a_search_that_finds_nothing_shows_its_message_and_the_caret_returns_to_find_what() {
    let mut h = harness();
    set_cells(&mut h, "A1:A3", json!([["apple"], [""], ["apple"]]), "A1");
    press_ctrl(&mut h, Key::F);
    type_text(&mut h, "zzzz");
    click_enter(&mut h);
    let msg = h.state().message.clone().expect("a search that finds nothing says so");
    assert!(msg.1.contains("zzzz"), "{msg:?}");
    assert_eq!(what(&h), Some(json!("zzzz")), "the search text stays in the box");
    // Enter closes the message; the caret is back in "Find what" so the search can be corrected.
    click_enter(&mut h);
    assert!(h.state().message.is_none(), "the next Enter closes the message");
    type_text(&mut h, "app");
    assert_eq!(what(&h), Some(json!("app")), "after the message the typing goes to Find what again");
}

#[test]
fn a_trimmed_search_that_finds_nothing_still_reports_not_found() {
    let mut h = harness();
    set_cells(&mut h, "A1:A3", json!([["apple"], [""], ["apple"]]), "A1");
    press_ctrl(&mut h, Key::F);
    type_text(&mut h, "  zzzz  ");
    click_enter(&mut h);
    let msg = h.state().message.clone().expect("not found is reported after trimming too");
    assert!(msg.1.contains("zzzz"), "{msg:?}");
    assert!(h.state().dialog.is_some(), "the Find dialog stays open under the message");
}
