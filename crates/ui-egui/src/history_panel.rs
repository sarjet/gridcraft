//! The operation history panel: the active workbook's undo/redo steps, newest first, with the
//! cells and ranges each step changed. Clicking a step restores the workbook to that step (undo
//! or redo, however many steps away it is). The panel opens from the tall, narrow history button
//! on the right of the open-files list ([`crate::file_sidebar`]) and sits next to the file list,
//! on the sheet side.
//!
//! The step descriptions come from the engine's `history.steps` query; this module only lays them
//! out. The step list is cached per (document, revision, undo length, redo length), because
//! comparing the undo snapshots is work the engine should do only when the history changed.

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Align2, Color32, CornerRadius, CursorIcon, Key, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::Value as Json;

use crate::file_memory::Dock;
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens};
use crate::SheetApp;

/// Width of the vertical history button inside the file list.
pub const TOGGLE_W: f32 = 26.0;
/// Gap between the open-file rows and the vertical history button.
pub const TOGGLE_GAP: f32 = 4.0;
/// Default width of the history panel.
const PANEL_W: f32 = 330.0;
const PAD_X: f32 = 7.0;
const PAD_Y: f32 = 4.0;
const LINE_GAP: f32 = 1.0;
/// At most this many description lines are shown for one step; the rest are counted in a
/// "+ N more" line.
const MAX_LINES: usize = 7;

/// Operation colours, the palette the user asked for: orange, yellow, green, blue, purple, black,
/// white/grey, brown and red. A coloured square is painted (as a coloured "■") in front of each
/// operation; the operation word and the cell or range are always there too, so colour is never
/// the only signal.
fn colour_old() -> Color32 {
    Color32::from_rgb(255, 152, 0) // orange: the value before the change
}
fn colour_new() -> Color32 {
    Color32::from_rgb(229, 57, 53) // red: the value after the change
}
fn colour_copy() -> Color32 {
    Color32::from_rgb(33, 150, 243) // blue
}
fn colour_cut() -> Color32 {
    Color32::from_rgb(156, 39, 176) // purple
}
fn colour_paste() -> Color32 {
    Color32::from_rgb(67, 160, 71) // green
}
fn colour_clear() -> Color32 {
    Color32::from_rgb(251, 192, 45) // yellow
}
fn colour_delete(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(200, 200, 200) // black on a light theme, light grey on a dark one
    } else {
        Color32::from_rgb(55, 55, 55)
    }
}
fn colour_insert() -> Color32 {
    Color32::from_rgb(141, 110, 99) // brown
}
fn colour_format() -> Color32 {
    Color32::from_rgb(158, 158, 158) // grey (the "white" square of the palette)
}

/// The history panel's state. Shared by all workbook windows, like the file list.
#[derive(Default)]
pub struct HistoryPanel {
    /// The panel is showing beside the file list.
    pub open: bool,
    cached: Option<Cached>,
}

struct Cached {
    key: (u64, u64, usize, usize),
    data: Json,
}

impl HistoryPanel {
}

/// The engine's `history.steps` answer for the active workbook, recomputed only when the
/// document's history changed (the cache is keyed by document, revision, undo and redo lengths).
fn steps(app: &mut SheetApp) -> Option<Json> {
    let (uid, revision, undo, redo) = {
        let d = app.session.active()?;
        (d.uid, d.revision, d.undo.len(), d.redo.len())
    };
    let key = (uid, revision, undo, redo);
    if let Some(cached) = &app.history_panel.cached
        && cached.key == key
    {
        return Some(cached.data.clone());
    }
    let data = app.session.run("history.steps", serde_json::json!({})).ok()?;
    app.history_panel.cached = Some(Cached { key, data: data.clone() });
    Some(data)
}

impl SheetApp {
    /// `history.steps` for the active workbook (used by `ui.history` and the panel).
    fn history_steps_data(&mut self) -> Option<Json> {
        steps(self)
    }

    /// The `ui.history` answer: the panel state plus the active workbook's steps.
    pub fn history_json(&mut self) -> Json {
        let open = self.history_panel.open;
        let (doc, title) = match self.session.active() {
            Some(d) => (Some(d.uid), Some(d.display_title())),
            None => (None, None),
        };
        let data = self.history_steps_data().unwrap_or_else(|| serde_json::json!({}));
        let position = data.get("position").cloned().unwrap_or(Json::from(0));
        let total = data.get("total").cloned().unwrap_or(Json::from(0));
        let active_sheet = data.get("activeSheet").cloned().unwrap_or(Json::Null);
        let grouping = data.get("grouping").cloned().unwrap_or(Json::Bool(false));
        let steps = data.get("steps").cloned().unwrap_or_else(|| Json::Array(Vec::new()));
        serde_json::json!({
            "open": open,
            "doc": doc,
            "title": title,
            "position": position,
            "total": total,
            "activeSheet": active_sheet,
            "grouping": grouping,
            "steps": steps,
        })
    }

    /// `ui.history.toggle`: opens, closes or (with no `open`) flips the panel.
    pub fn history_toggle(&mut self, open: Option<bool>) -> Json {
        self.history_panel.open = open.unwrap_or(!self.history_panel.open);
        self.history_json()
    }

    /// `ui.history.go`: restores the active workbook to the state after step `step` (0 is the
    /// initial state), undoing or redoing as many steps as needed.
    pub fn history_go(&mut self, step: u64) -> Result<Json, String> {
        // A half-typed cell is a step of its own once committed; commit it first so the step
        // numbers the caller clicked stay the same timeline.
        self.settle_drafts()?;
        let (position, total) = {
            let d = self.session.active().ok_or_else(|| "no workbook open".to_string())?;
            (d.undo.len(), d.undo.len() + d.redo.len())
        };
        let step = step as usize;
        if step > total {
            return Err(format!("step {step} is outside 0..={total}"));
        }
        if step == position {
            return Ok(self.history_json());
        }
        let (command, params) = if step < position {
            ("edit.undo", serde_json::json!({"steps": (position - step) as u32}))
        } else {
            ("edit.redo", serde_json::json!({"steps": (step - position) as u32}))
        };
        self.run(command, params)?;
        Ok(self.history_json())
    }
}

/// A piece of one description line.
#[derive(Clone)]
struct Seg {
    text: String,
    color: Color32,
    size: f32,
    bold: bool,
}

fn seg(text: impl Into<String>, color: Color32, size: f32, bold: bool) -> Seg {
    Seg { text: text.into(), color, size, bold }
}

/// A description line: a list of coloured pieces laid out with wrapping.
type Line = Vec<Seg>;

/// Builds a laid-out job for one line at `width`, with every piece's opacity multiplied by
/// `fade` (redo rows are faded).
fn line_job(segs: &[Seg], width: f32, fade: f32) -> LayoutJob {
    let mut job = LayoutJob { wrap: TextWrapping::wrap_at_width(width.max(16.0)), ..Default::default() };
    for s in segs {
        let font = if s.bold { theme::ui_bold(s.size) } else { theme::ui_font(s.size) };
        let color = if fade >= 1.0 {
            s.color
        } else {
            Color32::from_rgba_unmultiplied(s.color.r(), s.color.g(), s.color.b(), (f32::from(s.color.a()) * fade) as u8)
        };
        job.append(&s.text, 0.0, TextFormat { font_id: font, color, ..Default::default() });
    }
    job
}

/// The plain text of a line, for the accessible name.
fn line_text(segs: &[Seg]) -> String {
    segs.iter().map(|s| s.text.as_str()).collect()
}

/// Cuts `text` to at most `max` characters, adding an ellipsis when cut.
fn clip(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        out.push('…');
    }
    out
}

/// `Sheet!A1` (quoted when the sheet name needs it) unless the sheet is the active one.
fn sheet_prefix(sheet: &str, active: &str) -> String {
    if sheet.is_empty() || sheet == active {
        return String::new();
    }
    if sheet.contains(|c: char| c.is_whitespace() || c == '!' || c == '\'' || c == '[' || c == ']') {
        format!("'{}'!", sheet.replace('\'', "''"))
    } else {
        format!("{sheet}!")
    }
}

/// A cell or range reference for display.
fn cell_ref(sheet: &str, at: &str, active: &str) -> String {
    format!("{}{at}", sheet_prefix(sheet, active))
}

/// How a value reads in the history: text in quotes, numbers/bools/errors as written, formulas
/// with their `=`, the empty cell as the translated word.
fn value_text(lang: crate::i18n::Language, value: Option<&Json>) -> String {
    let Some(value) = value else { return lang.tr("(empty)").to_string() };
    let kind = value.get("kind").and_then(Json::as_str).unwrap_or("empty");
    let text = value.get("text").and_then(Json::as_str).unwrap_or("");
    match kind {
        "empty" => lang.tr("(empty)").to_string(),
        "text" => {
            let one_line = text.replace('\r', "").replace('\n', "↵").replace('\t', " ");
            format!("\"{}\"", clip(&one_line.replace('"', "\\\""), 40))
        }
        "python" => format!("Py: {}", clip(&text.replace(['\r', '\n'], " "), 40)),
        _ => clip(&text.replace(['\r', '\n'], " "), 48),
    }
}

/// The lines describing one step's `ops`.
fn op_lines(app: &SheetApp, t: &Tokens, steps: &[Json], active: &str, dark: bool) -> Vec<Line> {
    let lang = app.ui.language;
    let mut lines: Vec<Line> = Vec::new();
    let marker = |c: Color32| seg("■", c, 12.5, false);
    for op in steps {
        let kind = op.get("op").and_then(Json::as_str).unwrap_or("");
        let sheet = op.get("sheet").and_then(Json::as_str).unwrap_or("");
        let range = op.get("range").and_then(Json::as_str).unwrap_or("");
        let mut line: Line = Vec::new();
        match kind {
            "cell" => {
                let cell = op.get("cell").and_then(Json::as_str).unwrap_or("");
                line.push(seg(cell_ref(sheet, cell, active), t.text, 11.5, true));
                line.push(seg(": ", t.text_dim, 11.5, false));
                line.push(marker(colour_old()));
                line.push(seg(" ", t.text_dim, 11.5, false));
                line.push(seg(value_text(lang, op.get("before")), t.text_dim, 11.5, false));
                line.push(seg("  →  ", t.text_dim, 11.5, false));
                line.push(marker(colour_new()));
                line.push(seg(" ", t.text_dim, 11.5, false));
                line.push(seg(value_text(lang, op.get("after")), t.text, 11.5, false));
            }
            "format" => {
                let r = if range.is_empty() { op.get("cell").and_then(Json::as_str).unwrap_or("") } else { range };
                line.push(seg(cell_ref(sheet, r, active), t.text, 11.5, true));
                line.push(seg(": ", t.text_dim, 11.5, false));
                line.push(marker(colour_format()));
                line.push(seg(" ", t.text_dim, 11.5, false));
                line.push(seg(lang.tr("format"), t.text, 11.5, false));
            }
            "clear" => {
                line.push(seg(cell_ref(sheet, range, active), t.text, 11.5, true));
                line.push(seg(": ", t.text_dim, 11.5, false));
                line.push(marker(colour_clear()));
                line.push(seg(" ", t.text_dim, 11.5, false));
                line.push(seg(lang.tr("clear"), t.text, 11.5, false));
            }
            "copy" | "cut" => {
                let color = if kind == "cut" { colour_cut() } else { colour_copy() };
                line.push(seg(cell_ref(sheet, range, active), t.text, 11.5, true));
                line.push(seg(": ", t.text_dim, 11.5, false));
                line.push(marker(color));
                line.push(seg(" ", t.text_dim, 11.5, false));
                line.push(seg(lang.tr(if kind == "cut" { "cut" } else { "copy" }), t.text, 11.5, false));
            }
            "paste" => {
                let from_sheet = op.get("fromSheet").and_then(Json::as_str);
                let from_range = op.get("fromRange").and_then(Json::as_str);
                if let (Some(fs), Some(fr)) = (from_sheet, from_range) {
                    let cut = op.get("cut").and_then(Json::as_bool).unwrap_or(false);
                    let mut from: Line = Vec::new();
                    from.push(seg(cell_ref(fs, fr, active), t.text_dim, 11.5, true));
                    from.push(seg(": ", t.text_dim, 11.5, false));
                    from.push(marker(if cut { colour_cut() } else { colour_copy() }));
                    from.push(seg(" ", t.text_dim, 11.5, false));
                    from.push(seg(lang.tr(if cut { "cut" } else { "copy" }), t.text_dim, 11.5, false));
                    lines.push(from);
                }
                line.push(seg(cell_ref(sheet, range, active), t.text, 11.5, true));
                line.push(seg(": ", t.text_dim, 11.5, false));
                line.push(marker(colour_paste()));
                line.push(seg(" ", t.text_dim, 11.5, false));
                line.push(seg(lang.tr("paste"), t.text, 11.5, false));
            }
            "deleteRows" | "deleteColumns" => {
                line.push(seg(cell_ref(sheet, range, active), t.text, 11.5, true));
                line.push(seg(": ", t.text_dim, 11.5, false));
                line.push(marker(colour_delete(dark)));
                line.push(seg(" ", t.text_dim, 11.5, false));
                line.push(seg(lang.tr("delete"), t.text, 11.5, false));
            }
            "insertRows" | "insertColumns" => {
                line.push(seg(cell_ref(sheet, range, active), t.text, 11.5, true));
                line.push(seg(": ", t.text_dim, 11.5, false));
                line.push(marker(colour_insert()));
                line.push(seg(" ", t.text_dim, 11.5, false));
                line.push(seg(lang.tr("insert"), t.text, 11.5, false));
            }
            "addSheet" | "deleteSheet" => {
                let name = op.get("sheet").and_then(Json::as_str).unwrap_or("");
                line.push(seg(name.to_string(), t.text, 11.5, true));
                line.push(seg(": ", t.text_dim, 11.5, false));
                if kind == "addSheet" {
                    line.push(marker(colour_insert()));
                    line.push(seg(" ", t.text_dim, 11.5, false));
                    line.push(seg(lang.tr("add"), t.text, 11.5, false));
                } else {
                    line.push(marker(colour_delete(dark)));
                    line.push(seg(" ", t.text_dim, 11.5, false));
                    line.push(seg(lang.tr("delete"), t.text, 11.5, false));
                }
            }
            "renameSheet" => {
                let from = op.get("from").and_then(Json::as_str).unwrap_or("");
                let to = op.get("to").and_then(Json::as_str).unwrap_or("");
                line.push(seg(format!("{from} → {to}"), t.text, 11.5, true));
                line.push(seg(": ", t.text_dim, 11.5, false));
                line.push(marker(colour_format()));
                line.push(seg(" ", t.text_dim, 11.5, false));
                line.push(seg(lang.tr("rename"), t.text, 11.5, false));
            }
            _ => {
                line.push(seg(op.to_string(), t.text_dim, 11.0, false));
            }
        }
        if kind == "paste" || !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

/// The accessible name of a step row: its number and label, the operation lines, then its state.
fn accessible_text(header: &str, lines: &[Line], tag: &str) -> String {
    let mut out = header.to_string();
    for line in lines {
        out.push_str(" — ");
        out.push_str(&line_text(line));
    }
    if !tag.is_empty() {
        out.push_str(" · ");
        out.push_str(tag);
    }
    out
}

/// Draws the history panel when it is open. Does nothing while the file list is not attached
/// (tests without memory, web, embedded hosts).
pub fn show(app: &mut SheetApp, ui: &mut Ui) {
    if !app.history_panel.open || !app.file_list.attached() {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let dark = ui.visuals().dark_mode;
    let lang = app.ui.language;
    let dock_right = app.file_list.formats().filespace.dock == Dock::Right;
    let data = steps(app);
    let title = app.session.active().map(|d| d.display_title()).unwrap_or_default();
    let panel = if dock_right {
        egui::Panel::right(("gridcraft_history_panel", true))
    } else {
        egui::Panel::left(("gridcraft_history_panel", false))
    };
    let mut close = false;
    let mut jump: Option<u64> = None;
    panel
        .resizable(true)
        .default_size(PANEL_W)
        .min_size(220.0)
        .max_size(620.0)
        .frame(egui::Frame::NONE.fill(t.ribbon).inner_margin(egui::Margin::symmetric(10, 8)))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                icons::paint(ui.painter(), Rect::from_min_size(ui.cursor().min + vec2(0.0, 3.0), vec2(15.0, 15.0)), Icon::Clock, t.text_dim);
                ui.add_space(20.0);
                ui.label(RichText::new(lang.tr("Operation history")).font(theme::ui_bold(13.0)).color(t.text));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let tip = lang.tr("Close operation history");
                    let resp = crate::widgets::icon_button(ui, Icon::Close, t.text_dim, tip, vec2(20.0, 20.0));
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
                    if resp.clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(2.0);
            let Some(data) = &data else {
                ui.add_space(8.0);
                ui.add(egui::Label::new(RichText::new(lang.tr("No open files")).font(theme::ui_font(11.5)).color(t.text_dim)).wrap());
                return;
            };
            let position = data.get("position").and_then(Json::as_u64).unwrap_or(0) as usize;
            let total = data.get("total").and_then(Json::as_u64).unwrap_or(0) as usize;
            let active_sheet = data.get("activeSheet").and_then(Json::as_str).unwrap_or("").to_string();
            let steps: Vec<Json> = data.get("steps").and_then(Json::as_array).cloned().unwrap_or_default();
            let counter = lang.tr_fill("Step {step} of {total}", &[("step", &position.to_string()), ("total", &total.to_string())]);
            ui.horizontal(|ui| {
                if !title.is_empty() {
                    ui.add(egui::Label::new(RichText::new(clip(&title, 34)).font(theme::ui_font(11.0)).color(t.text_dim)).truncate());
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(counter).font(theme::ui_font(11.0)).color(t.text_dim)).selectable(false));
                });
            });
            ui.add_space(4.0);
            if total == 0 {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(RichText::new(lang.tr("No operations yet")).font(theme::ui_font(11.5)).color(t.text_dim)).wrap(),
                );
            }
            // Newest first: the current state is at the top when nothing has been undone; after
            // undoing, the steps above the current one are the ones Redo can restore (shown dimmed).
            let mut row_ids: Vec<egui::Id> = Vec::new();
            let mut focused_at: Option<usize> = None;
            egui::ScrollArea::vertical().id_salt("gridcraft_history_panel_scroll").auto_shrink([false, false]).show(ui, |ui| {
                let avail = ui.available_width().max(80.0);
                for step in steps.iter().rev() {
                    let Some(index) = step.get("index").and_then(Json::as_u64) else { continue };
                    let is_current = index as usize == position;
                    let is_redo = (index as usize) > position;
                    let label = step.get("label").and_then(Json::as_str).unwrap_or("");
                    let ops: Vec<Json> = step.get("ops").and_then(Json::as_array).cloned().unwrap_or_default();
                    let all_lines = op_lines(app, &t, &ops, &active_sheet, dark);
                    let mut lines: Vec<Line> = all_lines.iter().take(MAX_LINES).cloned().collect();
                    let hidden = all_lines.len().saturating_sub(lines.len());
                    if hidden > 0 {
                        let more = lang.tr_fill("+ {n} more", &[("n", &hidden.to_string())]);
                        lines.push(vec![seg(more, t.text_dim, 11.0, false)]);
                    }
                    let badge = if is_current {
                        if index as usize == total { lang.tr("Latest") } else { lang.tr("Current") }
                    } else if is_redo {
                        lang.tr("Redo")
                    } else {
                        ""
                    };
                    let header_line: Line = if index == 0 {
                        vec![seg(lang.tr("Initial state"), t.text_dim, 10.5, true)]
                    } else {
                        vec![
                            seg(format!("#{index}"), t.text_dim, 10.5, true),
                            seg("  ", t.text_dim, 10.5, false),
                            seg(lang.tr(label), t.text_dim, 10.5, false),
                        ]
                    };
                    let header_text = line_text(&header_line);
                    let accessible = accessible_text(&header_text, &lines, badge);
                    let hover_tip = if is_current {
                        lang.tr("Current state").to_string()
                    } else if is_redo {
                        lang.tr_fill("Click to redo to step {step}", &[("step", &index.to_string())])
                    } else if index == 0 {
                        lang.tr("Click to undo all steps").to_string()
                    } else {
                        lang.tr_fill("Click to undo to step {step}", &[("step", &index.to_string())])
                    };
                    let id = ui.make_persistent_id(("gridcraft_history_row", index));
                    row_ids.push(id);
                    let clicked = history_row(ui, avail, &header_line, &lines, is_current, is_redo, badge, &accessible, &hover_tip, id, dark);
                    if ui.memory(|m| m.has_focus(id)) {
                        focused_at = Some(row_ids.len() - 1);
                    }
                    if clicked && !is_current {
                        jump = Some(index);
                    }
                }
            });
            // Up/Down move the keyboard focus from row to row (newest first).
            if let Some(at) = focused_at
                && !row_ids.is_empty()
            {
                let down = ui.input(|i| i.key_pressed(Key::ArrowDown));
                let up = ui.input(|i| i.key_pressed(Key::ArrowUp));
                let next = if down {
                    (at + 1).min(row_ids.len() - 1)
                } else if up {
                    at.saturating_sub(1)
                } else {
                    at
                };
                if next != at {
                    ui.memory_mut(|m| m.request_focus(row_ids[next]));
                }
            }
        });
    if close {
        app.history_panel.open = false;
    }
    if let Some(step) = jump
        && let Err(e) = app.run("ui.history.go", serde_json::json!({"step": step}))
    {
        app.alert(e);
    }
}

/// Draws one step row and reports whether it was clicked (or activated by Enter/Space).
#[allow(clippy::too_many_arguments)]
fn history_row(
    ui: &mut Ui,
    width: f32,
    header: &Line,
    lines: &[Line],
    current: bool,
    redo: bool,
    badge: &str,
    accessible: &str,
    tooltip: &str,
    id: egui::Id,
    dark: bool,
) -> bool {
    let t = Tokens::get(ui.ctx());
    let text_w = (width - PAD_X * 2.0 - 4.0).max(24.0);
    let fade = if redo { 0.55 } else { 1.0 };
    // The state badge sits on the right of the header line; reserve room for it so wrapped
    // header text never runs under it.
    let badge_w = if badge.is_empty() {
        0.0
    } else {
        ui.painter().layout_no_wrap(badge.to_string(), theme::ui_bold(9.5), t.accent).size().x + 12.0
    };
    // Lay out every line first so the row's height is known before it is allocated.
    let mut jobs: Vec<std::sync::Arc<egui::Galley>> = Vec::new();
    let header_galley = ui.painter().layout_job(line_job(header, (text_w - badge_w).max(24.0), fade));
    let header_h = header_galley.size().y;
    jobs.push(header_galley);
    for line in lines {
        jobs.push(ui.painter().layout_job(line_job(line, text_w, fade)));
    }
    let height = PAD_Y * 2.0 + header_h + jobs.iter().skip(1).map(|g| LINE_GAP + g.size().y).sum::<f32>();
    let (rect, _) = ui.allocate_exact_size(vec2(width, height.max(24.0)), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    // Background: the current step is marked with the accent tint and a left accent bar; redo
    // steps are dimmed; hover/focus paints the hover tint.
    let bg = if current {
        t.accent.gamma_multiply(if dark { 0.30 } else { 0.16 })
    } else if hot {
        t.hover
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, 4.0, bg);
    }
    if current {
        ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(2.5, rect.height())), 0.0, t.accent);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.shrink(0.5), 4.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
    } else if resp.hovered() && !current {
        ui.painter().rect_stroke(rect.shrink(0.5), 4.0, Stroke::new(1.0, t.ribbon_border), StrokeKind::Inside);
    }
    // Draw the galleys. Redo rows were laid out faded so they read as "not applied (yet)".
    let mut y = rect.top() + PAD_Y;
    let clip_rect = ui.clip_rect().intersect(rect);
    let painter = ui.painter().with_clip_rect(clip_rect);
    for (i, galley) in jobs.iter().enumerate() {
        if i > 0 {
            y += LINE_GAP;
        }
        painter.galley(pos2(rect.left() + PAD_X, y), galley.clone(), t.text);
        y += galley.size().y;
    }
    // The state badge sits on the right of the header line.
    if !badge.is_empty() {
        let badge_color = if redo { t.text_dim } else { t.accent };
        let galley = ui.painter().layout_no_wrap(badge.to_string(), theme::ui_bold(9.5), badge_color);
        let w = galley.size().x + 8.0;
        let badge_rect = Rect::from_min_size(pos2(rect.right() - PAD_X - w, rect.top() + PAD_Y + 1.0), vec2(w, 14.0));
        ui.painter().rect_filled(badge_rect, 3.0, t.accent.gamma_multiply(if current { 0.18 } else { 0.10 }));
        ui.painter().galley(pos2(badge_rect.left() + 4.0, badge_rect.top() + 1.0), galley, badge_color);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, accessible));
    let resp = resp.on_hover_text(tooltip);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(if current { CursorIcon::Default } else { CursorIcon::PointingHand });
    }
    resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)))
}

/// The tall, narrow history button drawn to the right of the open files: a clock icon and the
/// rotated label, highlighted while the panel is open. Returns whether it was clicked.
pub fn toggle_button(ui: &mut Ui, rect: Rect, open: bool, name: &str, tip: &str) -> bool {
    let t = Tokens::get(ui.ctx());
    let resp = ui.interact(rect, ui.make_persistent_id("gridcraft_history_toggle"), Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    let bg = if open {
        t.accent.gamma_multiply(if ui.visuals().dark_mode { 0.30 } else { 0.16 })
    } else if hot {
        t.hover
    } else {
        t.ribbon_border.gamma_multiply(0.35)
    };
    let corner = CornerRadius::same(5);
    ui.painter().rect_filled(rect, corner, bg);
    if open {
        ui.painter().rect_stroke(rect.shrink(0.5), corner, Stroke::new(1.0, t.accent), StrokeKind::Inside);
    } else if resp.has_focus() {
        ui.painter().rect_stroke(rect.shrink(0.5), corner, Stroke::new(1.5, t.accent), StrokeKind::Inside);
    }
    let color = if open { t.accent } else if hot { t.text } else { t.text_dim };
    let icon_center = pos2(rect.center().x, rect.top() + 14.0);
    icons::paint(ui.painter(), Rect::from_center_size(icon_center, vec2(14.0, 14.0)), Icon::Clock, color);
    if rect.height() >= 62.0 {
        let galley = ui.painter().layout_no_wrap(name.to_string(), theme::ui_bold(11.0), color);
        let center = pos2(rect.center().x, rect.top() + 28.0 + (rect.height() - 34.0) / 2.0);
        let shape = egui::epaint::TextShape::new(center, galley, color)
            .with_angle_and_anchor(-std::f32::consts::FRAC_PI_2, Align2::CENTER_CENTER);
        ui.painter().add(shape);
    }
    if hot {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, name));
    resp.on_hover_text(tip).clicked()
}
