use super::{Key, Modifiers, SheetApp, json};

/// Ctrl+Q (Control+Q in Excel for Mac): Quick Analysis. A single cell has nothing to analyse,
/// which is not worth an alert, but several areas deserve to be told why nothing opened.
pub(crate) fn quick_analysis(app: &mut SheetApp) {
    if let Err(e) = crate::quick_analysis::toggle(app, None)
        && app.session.active().is_some_and(|d| d.selection.ranges.len() > 1)
    {
        app.alert(e);
    }
}

/// Command-key shortcuts when the grid has focus.
pub fn shortcut(app: &mut SheetApp, key: Key, m: Modifiers) {
    let shift = m.shift;
    let id: Option<(&str, serde_json::Value)> = match key {
        Key::B => Some(("home.bold", json!({}))),
        Key::I => Some(("home.italic", json!({}))),
        Key::U => Some(("home.underline", json!({}))),
        Key::Z if shift => Some(("edit.redo", json!({}))),
        Key::Z => Some(("edit.undo", json!({}))),
        Key::Y => Some(("edit.redo", json!({}))),
        Key::A => Some(("edit.selectAll", json!({}))),
        Key::D => Some(("edit.fillDown", json!({}))),
        Key::R => Some(("edit.fillRight", json!({}))),
        Key::S if shift => Some(("file.saveAs", json!({}))),
        Key::S => Some(("file.save", json!({}))),
        Key::O => Some(("file.open", json!({}))),
        Key::N => Some(("file.new", json!({}))),
        Key::W => Some(("file.close", json!({}))),
        Key::P => {
            app.print_now(json!({}));
            None
        }
        Key::K => {
            app.open_dialog("insertLink", json!({}));
            None
        }
        Key::F if shift => Some(("data.filter", json!({}))),
        Key::F => {
            open_find(app, false);
            None
        }
        Key::H => {
            open_find(app, true);
            None
        }
        Key::G => {
            app.open_dialog("goTo", json!({}));
            None
        }
        Key::T if shift => Some(("formulas.autoSum", json!({}))),
        Key::T => Some(("insert.table", json!({}))),
        Key::E => Some(("edit.flashFill", json!({}))),
        // Plain Ctrl+Q only: Ctrl+Shift+Q and Ctrl+Alt+Q (AltGr+Q) are not Quick Analysis.
        // Command+Q on a Mac is the native Quit item; Control+Q there goes through the keymap.
        Key::Q if !shift && !m.alt && !m.mac_cmd => {
            quick_analysis(app);
            None
        }
        Key::Num1 => {
            app.open_dialog("formatCells", json!({}));
            None
        }
        Key::Num9 if shift => Some(("home.unhideRows", json!({}))),
        Key::Num9 => Some(("home.hideRows", json!({}))),
        Key::Num0 if shift => Some(("home.unhideColumns", json!({}))),
        Key::Num0 => Some(("home.hideColumns", json!({}))),
        // As in Excel: with whole rows or whole columns selected, Ctrl+Shift+= / Ctrl+- insert or
        // delete them at once; any other selection asks which way to shift.
        Key::Minus => match whole_lines(app) {
            Some(true) => Some(("home.deleteRows", json!({}))),
            Some(false) => Some(("home.deleteColumns", json!({}))),
            None => {
                app.open_dialog("deleteCells", json!({}));
                None
            }
        },
        // Insert works on one area at a time, so several areas still go through the dialog.
        // The numpad's + arrives as Plus without Shift; Excel takes Ctrl with it as well.
        Key::Plus | Key::Equals if shift || key == Key::Plus => match whole_lines(app).filter(|_| single_area(app)) {
            Some(true) => Some(("home.insertRows", json!({}))),
            Some(false) => Some(("home.insertColumns", json!({}))),
            None => {
                app.open_dialog("insertCells", json!({}));
                None
            }
        },
        // Ctrl+Shift+; (the time) is in `keymap::lookup`; Cmd+Shift+; on a Mac does nothing.
        Key::Semicolon if !shift => {
            // Insert today's date.
            let text = app
                .session
                .active()
                .map(|d| {
                    let today = gridcraft_engine::core::date::serial_in_system(d.wb.date_system, gridcraft_engine::calc::now_serial()).floor();
                    gridcraft_engine::display::format(&gridcraft_engine::core::Value::Number(today), "m/d/yyyy", &d.wb).text
                })
                .unwrap_or_default();
            app.begin_edit(Some(text), false);
            None
        }
        Key::Backtick => Some(("formulas.showFormulas", json!({}))),
        _ => None,
    };
    if let Some((id, p)) = id {
        app.run_or_alert(id, p);
        app.grid.ensure_visible = true;
    }
}

/// Ctrl+F / Ctrl+H: Find and Replace opens with the text of the cell the cursor is on already in
/// "Find what" (as Excel does) and the whole text selected, so typing replaces it. The text is
/// what Find reads there: a formula's text, otherwise the text shown in the cell. A cell holding
/// more than 255 characters (Excel's limit for the box) contributes its first 255.
fn open_find(app: &mut SheetApp, replace: bool) {
    use gridcraft_engine::display;
    let text = app
        .session
        .active()
        .and_then(|doc| {
            let sh = doc.wb.active()?;
            let c = doc.selection.active;
            let cell = sh.cell(c)?;
            Some(if cell.formula.is_some() && !display::formula_hidden(&doc.wb, sh, c) {
                cell.input_text()
            } else {
                display::cell_text(&doc.wb, sh, c)
            })
        })
        .unwrap_or_default();
    let text: String = text.chars().take(255).collect();
    app.open_dialog("find", json!({"replace": replace, "what": text}));
}

/// Whether the selection is a single area.
fn single_area(app: &SheetApp) -> bool {
    app.session.active().is_some_and(|d| d.selection.ranges.len() == 1)
}

/// `Some(true)` when every selected area is whole rows, `Some(false)` when every one is whole
/// columns, `None` otherwise (including the whole sheet).
fn whole_lines(app: &SheetApp) -> Option<bool> {
    let sel = &app.session.active()?.selection;
    let rows = sel.ranges.iter().all(|r| r.is_full_rows() && !r.is_full_cols());
    let cols = sel.ranges.iter().all(|r| r.is_full_cols() && !r.is_full_rows());
    if rows {
        Some(true)
    } else if cols {
        Some(false)
    } else {
        None
    }
}
