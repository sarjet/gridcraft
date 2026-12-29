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
use gridcraft_engine::core::{CellRef, RangeRef};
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
const MAX_LINES: usize = 12;

/// The painted colour of a palette square. White and black are adjusted a little so they stay
/// visible on the light and dark themes; the accessible name still says white/black.
fn square_colour(palette: crate::history_format::Palette, dark: bool) -> Color32 {
    use crate::history_format::Palette;
    match palette {
        Palette::White if dark => Color32::from_rgb(245, 245, 245),
        Palette::White => Color32::from_rgb(205, 205, 205),
        Palette::Black if dark => Color32::from_rgb(160, 160, 160),
        Palette::Black => Color32::from_rgb(45, 45, 45),
        other => {
            let [r, g, b] = other.rgb();
            Color32::from_rgb(r, g, b)
        }
    }
}

/// The history panel's state. Shared by all workbook windows, like the file list.
#[derive(Default)]
pub struct HistoryPanel {
    /// The panel is showing beside the file list.
    pub open: bool,
    /// The operation-history search box's text: steps whose text does not contain every word are
    /// hidden while it is not empty.
    pub search: String,
    /// The next draw scrolls the history list to the current step (after a jump restored one).
    pub(crate) reveal_current: bool,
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
        let archived = self.operation_archive_for_active().len();
        serde_json::json!({
            "open": open,
            "search": self.history_panel.search.clone(),
            "doc": doc,
            "title": title,
            "position": position,
            "total": total,
            "activeSheet": active_sheet,
            "grouping": grouping,
            "steps": steps,
            "archived": archived,
        })
    }

    /// `ui.history.toggle`: opens, closes or (with no `open`) flips the panel.
    pub fn history_toggle(&mut self, open: Option<bool>) -> Json {
        self.history_panel.open = open.unwrap_or(!self.history_panel.open);
        if !self.history_panel.open {
            self.history_panel.search.clear();
        }
        self.history_json()
    }

    /// `ui.history.search`: the text the history panel's search box holds (an empty query shows
    /// every step). Matching is case-insensitive; every whitespace-separated word must appear in
    /// a step's label, description or operation data.
    pub fn history_search(&mut self, query: &str) -> Json {
        self.history_panel.search = query.trim().to_string();
        self.history_json()
    }

    /// `ui.history.go`: restores the active workbook to the state after step `step` (0 is the
    /// initial state), undoing or redoing as many steps as needed. The restored step's cells are
    /// selected and scrolled into view (the "visible focus"), and the history list scrolls to the
    /// current row.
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
        if step != position {
            let (command, params) = if step < position {
                ("edit.undo", serde_json::json!({"steps": (position - step) as u32}))
            } else {
                ("edit.redo", serde_json::json!({"steps": (step - position) as u32}))
            };
            self.run(command, params)?;
        }
        // Clicking the step that is already current still brings its cells into view.
        self.history_panel.reveal_current = true;
        let mut focus: Option<Json> = None;
        if step > 0
            && let Some(ops) = steps(self)
                .and_then(|data| data.get("steps").and_then(Json::as_array).and_then(|rows| rows.get(step)).cloned())
                .and_then(|row| row.get("ops").and_then(Json::as_array).cloned())
            && let Some((sheet, range)) = focus_target(&ops)
        {
            let active_sheet = self.session.active().and_then(|d| d.wb.active().map(|sh| sh.name.clone())).unwrap_or_default();
            if sheet != active_sheet {
                self.run("sheet.activate", serde_json::json!({"sheet": sheet}))?;
            }
            if !range.is_empty() {
                self.run("selection.set", serde_json::json!({"range": range}))?;
            }
            self.grid.ensure_visible = true;
            self.grid.reveal_moving_end = false;
            self.grid.reveal_from = None;
            focus = Some(serde_json::json!({"sheet": sheet, "range": if range.is_empty() { Json::Null } else { Json::String(range) }}));
        } else {
            // The initial state has no step of its own: bring the restored selection into view.
            self.grid.ensure_visible = true;
            self.grid.reveal_moving_end = false;
            self.grid.reveal_from = None;
        }
        let mut out = self.history_json();
        if let Some(obj) = out.as_object_mut() {
            obj.insert("focus".into(), focus.unwrap_or(Json::Null));
        }
        Ok(out)
    }
}

/// The sheet and range a step's ops point at, for making its changes visible: the destination
/// of a paste, otherwise the bounding range of the changed cells/ranges (whole-row and
/// whole-column references are used as they are); a new or renamed sheet is activated.
fn focus_target(ops: &[Json]) -> Option<(String, String)> {
    // A paste (or the combined copy/cut + paste op) makes its destination the place to look at.
    for op in ops.iter().rev() {
        let item = item_of(op);
        if matches!(item.as_str(), "paste" | "copy" | "cut") {
            let sheet = op.get("sheet").and_then(Json::as_str).unwrap_or("").to_string();
            let range = op
                .get("range")
                .and_then(Json::as_str)
                .or_else(|| op.get("dst").and_then(Json::as_str))
                .unwrap_or("")
                .to_string();
            if !sheet.is_empty() && !range.is_empty() {
                return Some((sheet, range));
            }
        }
    }
    let mut sheet = String::new();
    let mut refs: Vec<String> = Vec::new();
    for op in ops {
        let item = item_of(op);
        if matches!(item.as_str(), "copy" | "cut") {
            continue;
        }
        if matches!(item.as_str(), "add" | "rename") {
            let name = op.get("dst").or_else(|| op.get("to")).or_else(|| op.get("sheet")).and_then(Json::as_str).unwrap_or("");
            if !name.is_empty() {
                return Some((name.to_string(), String::new()));
            }
        }
        if item == "delete" && op.get("op").and_then(Json::as_str) == Some("deleteSheet") {
            continue;
        }
        let s = op.get("sheet").and_then(Json::as_str).unwrap_or("");
        let r = op.get("range").and_then(Json::as_str).or_else(|| op.get("cell").and_then(Json::as_str)).unwrap_or("");
        if s.is_empty() || r.is_empty() {
            continue;
        }
        if sheet.is_empty() {
            sheet = s.to_string();
        }
        if s == sheet {
            refs.push(r.to_string());
        }
    }
    let first = refs.first()?.clone();
    if refs.len() == 1 {
        return Some((sheet, first));
    }
    // Several cells/ranges (a range edit lists each cell): select their bounding range.
    let mut bounds: Option<(u32, u32, u32, u32)> = None;
    for r in &refs {
        for part in r.split(',') {
            let part = part.rsplit_once('!').map_or(part, |(_, body)| body);
            let Some(rr) = RangeRef::parse(part.trim()) else { return Some((sheet, first)) };
            if rr.is_full_rows() || rr.is_full_cols() {
                return Some((sheet, first));
            }
            bounds = Some(match bounds {
                None => (rr.start.row, rr.start.col, rr.end.row, rr.end.col),
                Some((r1, c1, r2, c2)) => (
                    r1.min(rr.start.row),
                    c1.min(rr.start.col),
                    r2.max(rr.end.row),
                    c2.max(rr.end.col),
                ),
            });
        }
    }
    bounds.map(|(r1, c1, r2, c2)| (sheet, RangeRef::new(CellRef::new(r1, c1), CellRef::new(r2, c2)).a1()))
}

/// A piece of one description line.
#[derive(Clone)]
struct Seg {
    text: String,
    color: Color32,
    size: f32,
    bold: bool,
    /// What a screen reader says instead of `text` (colour squares: the colour's name, not "■").
    label: Option<String>,
}

fn seg(text: impl Into<String>, color: Color32, size: f32, bold: bool) -> Seg {
    Seg { text: text.into(), color, size, bold, label: None }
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
    segs.iter().map(|s| s.label.as_deref().unwrap_or(s.text.as_str())).collect()
}

/// Cuts `text` to at most `max` characters, adding an ellipsis when cut.
fn clip(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        out.push('…');
    }
    out
}

/// The `display.history` item name for an op; ops from older results without `item` are mapped
/// from their detail `op`.
fn item_of(op: &Json) -> String {
    if let Some(item) = op.get("item").and_then(Json::as_str) {
        return item.to_string();
    }
    let kind = op.get("op").and_then(Json::as_str).unwrap_or("");
    match kind {
        "cell" | "modify" => "modify",
        "format" => "format",
        "forecolor" => "forecolor",
        "backcolor" => "backcolor",
        "clear" => "clear",
        "copy" => "copy",
        "cut" => "cut",
        "paste" => "paste",
        "deleteRows" | "deleteColumns" | "deleteSheet" => "delete",
        "insertRows" | "insertColumns" => "insert",
        "addSheet" => "add",
        "renameSheet" => "rename",
        _ => "",
    }
    .to_string()
}

/// A string field of an op, with `null`/absent -> `None` (a colour placeholder's "no colour").
fn op_field(op: &Json, key: &str) -> Option<String> {
    match op.get(key) {
        Some(Json::String(text)) => Some(text.clone()),
        Some(Json::Null) | None => None,
        Some(other) => Some(other.to_string()),
    }
}

/// The lines describing one step's `ops`, formatted from `display.history` (or the built-in
/// defaults). Each op may produce several lines (`\n` in the template).
fn op_lines(app: &SheetApp, t: &Tokens, steps: &[Json], dark: bool) -> Vec<Line> {
    use crate::history_format::{Piece, Placeholders, default_template, format_template, square_label};

    let lang = app.ui.language;
    let custom = &app.file_list.formats().history_formats;
    let mut lines: Vec<Line> = Vec::new();
    for op in steps {
        let item = item_of(op);
        let src = op_field(op, "src").or_else(|| op_field(op, "cell")).or_else(|| op_field(op, "range")).unwrap_or_default();
        let dst = op_field(op, "dst").unwrap_or_else(|| src.clone());
        let a = op_field(op, "A");
        let b = op_field(op, "B");
        let style = op_field(op, "style").unwrap_or_default();
        let count = op.get("count").and_then(Json::as_u64);
        let cell_text = op_field(op, "cellText").unwrap_or_default();
        let values = Placeholders {
            src: &src,
            dst: &dst,
            a: a.as_deref(),
            b: b.as_deref(),
            style: &style,
            count,
            cell_text: &cell_text,
        };
        let rendered = match custom.iter().rev().find(|f| f.item == item).map(|f| f.fmt.clone()) {
            Some(fmt) => format_template(&fmt, &item, &values, lang),
            None => match default_template(&item) {
                Some(default) => format_template(lang.tr(default), &item, &values, lang),
                None => {
                    // An op kind without a template (a future engine addition): show its JSON.
                    lines.push(vec![seg(op.to_string(), t.text_dim, 11.0, false)]);
                    continue;
                }
            },
        };
        for line in rendered {
            let mut segs = Vec::new();
            for piece in line {
                match piece {
                    Piece::Text(text) => segs.push(seg(text, t.text, 11.5, false)),
                    Piece::Square { palette, hex } => segs.push(Seg {
                        text: "■".into(),
                        color: square_colour(palette, dark),
                        size: 12.5,
                        bold: false,
                        label: Some(square_label(palette, hex.as_deref(), lang)),
                    }),
                }
            }
            if !segs.is_empty() {
                lines.push(segs);
            }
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
            // One header row: title, the history search box, its clear button and the panel close
            // button. It is level with the file list's "Collapse file list" button, so the search
            // box sits at the same height as that button.
            let search_hint = lang.tr("Search history");
            let mut clear_search = false;
            ui.horizontal(|ui| {
                icons::paint(ui.painter(), Rect::from_min_size(ui.cursor().min + vec2(0.0, 3.0), vec2(15.0, 15.0)), Icon::Clock, t.text_dim);
                ui.add_space(19.0);
                ui.label(RichText::new(lang.tr("Operation history")).font(theme::ui_bold(13.0)).color(t.text));
                ui.add_space(4.0);
                let has_text = !app.history_panel.search.is_empty();
                // Room kept on the right for the clear button (when there is text) and the panel
                // close button, including the horizontal item spacing between them; the row must
                // never overflow the panel or egui widens the panel a little every frame.
                let gap = ui.spacing().item_spacing.x;
                let trailing = 20.0 + gap + if has_text { 18.0 + gap } else { 0.0 };
                let edit_w = (ui.available_width() - trailing).max(20.0);
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut app.history_panel.search)
                        .id_salt("gridcraft_history_search")
                        .hint_text(RichText::new(search_hint).font(theme::ui_font(11.0)).color(t.text_dim))
                        .desired_width(edit_w)
                        .font(theme::ui_font(11.5)),
                );
                ui.ctx().accesskit_node_builder(edit.id, |node| node.set_label(search_hint));
                if edit.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    clear_search = true;
                }
                if has_text {
                    let tip = lang.tr("Clear search");
                    let resp = crate::widgets::icon_button(ui, Icon::Close, t.text_dim, tip, vec2(18.0, 18.0));
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
                    if resp.clicked() {
                        clear_search = true;
                    }
                }
                let tip = lang.tr("Close operation history");
                let resp = crate::widgets::icon_button(ui, Icon::Close, t.text_dim, tip, vec2(20.0, 20.0));
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
                if resp.clicked() {
                    close = true;
                }
            });
            if clear_search {
                app.history_panel.search.clear();
            }
            ui.add_space(2.0);
            let Some(data) = &data else {
                ui.add_space(8.0);
                ui.add(egui::Label::new(RichText::new(lang.tr("No open files")).font(theme::ui_font(11.5)).color(t.text_dim)).wrap());
                return;
            };
            let position = data.get("position").and_then(Json::as_u64).unwrap_or(0) as usize;
            let total = data.get("total").and_then(Json::as_u64).unwrap_or(0) as usize;
            let steps: Vec<Json> = data.get("steps").and_then(Json::as_array).cloned().unwrap_or_default();
            // Prepare each step once: its description lines, accessible name and search text
            // (the visible text, the command label and the raw op data, so values hidden by a
            // slice such as {CellText[0:7]} can be searched too).
            struct Prepared {
                index: u64,
                /// An earlier-session record from memory.yaml: view-only, drawn dimmed below the
                /// live steps.
                archived: bool,
                is_current: bool,
                is_redo: bool,
                badge: String,
                header: Line,
                lines: Vec<Line>,
                accessible: String,
                tooltip: String,
                haystack: String,
            }
            let mut prepared: Vec<Prepared> = Vec::new();
            for step in steps.iter().rev() {
                let Some(index) = step.get("index").and_then(Json::as_u64) else { continue };
                let is_current = index as usize == position;
                let is_redo = (index as usize) > position;
                let label = step.get("label").and_then(Json::as_str).unwrap_or("");
                let ops: Vec<Json> = step.get("ops").and_then(Json::as_array).cloned().unwrap_or_default();
                let all_lines = op_lines(app, &t, &ops, dark);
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
                let tooltip = if is_current {
                    lang.tr("Current state").to_string()
                } else if is_redo {
                    lang.tr_fill("Click to redo to step {step}", &[("step", &index.to_string())])
                } else if index == 0 {
                    lang.tr("Click to undo all steps").to_string()
                } else {
                    lang.tr_fill("Click to undo to step {step}", &[("step", &index.to_string())])
                };
                let data_text = serde_json::to_string(&ops).unwrap_or_default();
                let haystack = format!("{accessible} {label} {data_text}").to_lowercase();
                prepared.push(Prepared {
                    index,
                    archived: false,
                    is_current,
                    is_redo,
                    badge: badge.to_string(),
                    header: header_line,
                    lines,
                    accessible,
                    tooltip,
                    haystack,
                });
            }
            // The active file's earlier-session records (memory.yaml `operations`) follow the
            // live steps, newest first, as view-only rows.
            let archive = app.operation_archive_for_active();
            let archive_count = archive.len();
            for (i, step) in archive.iter().enumerate() {
                let label = step.get("label").and_then(Json::as_str).unwrap_or("");
                let ops: Vec<Json> = step.get("ops").and_then(Json::as_array).cloned().unwrap_or_default();
                let all_lines = op_lines(app, &t, &ops, dark);
                let mut lines: Vec<Line> = all_lines.iter().take(MAX_LINES).cloned().collect();
                let hidden = all_lines.len().saturating_sub(lines.len());
                if hidden > 0 {
                    let more = lang.tr_fill("+ {n} more", &[("n", &hidden.to_string())]);
                    lines.push(vec![seg(more, t.text_dim, 11.0, false)]);
                }
                let header_line: Line = vec![
                    seg(lang.tr("Recorded"), t.text_dim, 10.5, true),
                    seg("  ", t.text_dim, 10.5, false),
                    seg(lang.tr(label), t.text_dim, 10.5, false),
                ];
                let header_text = line_text(&header_line);
                let accessible = accessible_text(&header_text, &lines, "");
                let tooltip = lang.tr("Saved operation record (view only)").to_string();
                let data_text = serde_json::to_string(&ops).unwrap_or_default();
                let haystack = format!("{accessible} {label} {data_text}").to_lowercase();
                prepared.push(Prepared {
                    index: i as u64,
                    archived: true,
                    is_current: false,
                    is_redo: false,
                    badge: String::new(),
                    header: header_line,
                    lines,
                    accessible,
                    tooltip,
                    haystack,
                });
            }
            // Every whitespace-separated word of the query must appear in the step's text.
            let query = app.history_panel.search.trim().to_lowercase();
            let terms: Vec<&str> = query.split_whitespace().collect();
            let visible: Vec<&Prepared> = prepared.iter().filter(|p| terms.iter().all(|term| p.haystack.contains(term))).collect();
            let counter = if terms.is_empty() {
                lang.tr_fill("Step {step} of {total}", &[("step", &position.to_string()), ("total", &total.to_string())])
            } else {
                lang.tr_fill(
                    "Matched {matched} of {total} steps",
                    &[("matched", &visible.len().to_string()), ("total", &(steps.len() + archive_count).to_string())],
                )
            };
            ui.horizontal(|ui| {
                if !title.is_empty() {
                    ui.add(egui::Label::new(RichText::new(clip(&title, 34)).font(theme::ui_font(11.0)).color(t.text_dim)).truncate());
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(counter).font(theme::ui_font(11.0)).color(t.text_dim)).selectable(false));
                });
            });
            ui.add_space(4.0);
            if total == 0 && archive_count == 0 {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(RichText::new(lang.tr("No operations yet")).font(theme::ui_font(11.5)).color(t.text_dim)).wrap(),
                );
            }
            if !terms.is_empty() && visible.is_empty() {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(RichText::new(lang.tr("No matching operations")).font(theme::ui_font(11.5)).color(t.text_dim)).wrap(),
                );
            }
            // Newest first: the current state is at the top when nothing has been undone; after
            // undoing, the steps above the current one are the ones Redo can restore (shown dimmed).
            let mut row_ids: Vec<egui::Id> = Vec::new();
            let mut focused_at: Option<usize> = None;
            let reveal_current = app.history_panel.reveal_current;
            let mut archive_heading_drawn = false;
            egui::ScrollArea::vertical().id_salt("gridcraft_history_panel_scroll").auto_shrink([false, false]).show(ui, |ui| {
                let avail = ui.available_width().max(80.0);
                for p in &visible {
                    if p.archived && !archive_heading_drawn {
                        archive_heading_drawn = true;
                        ui.add_space(6.0);
                        ui.label(RichText::new(lang.tr("Earlier records")).font(theme::ui_bold(10.5)).color(t.text_dim));
                        ui.add_space(2.0);
                    }
                    let id = if p.archived {
                        ui.make_persistent_id(("gridcraft_history_archived_row", p.index))
                    } else {
                        ui.make_persistent_id(("gridcraft_history_row", p.index))
                    };
                    let clicked = history_row(
                        ui,
                        avail,
                        &p.header,
                        &p.lines,
                        p.is_current,
                        p.is_redo,
                        &p.badge,
                        &p.accessible,
                        &p.tooltip,
                        id,
                        dark,
                        reveal_current && p.is_current,
                        p.archived,
                    );
                    if !p.archived {
                        row_ids.push(id);
                        if ui.memory(|m| m.has_focus(id)) {
                            focused_at = Some(row_ids.len() - 1);
                        }
                        if clicked {
                            jump = Some(p.index);
                        }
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
    // The jump's reveal is done once the current row has been drawn.
    app.history_panel.reveal_current = false;
    if close {
        app.history_panel.open = false;
        app.history_panel.search.clear();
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
    reveal: bool,
    archived: bool,
) -> bool {
    let t = Tokens::get(ui.ctx());
    let text_w = (width - PAD_X * 2.0 - 4.0).max(24.0);
    let fade = if redo { 0.55 } else if archived { 0.74 } else { 1.0 };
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
    let resp = ui.interact(rect, id, if archived { Sense::hover() } else { Sense::click() });
    if reveal {
        // After a jump the history list scrolls the current row back into view ("visible focus").
        resp.scroll_to_me(None);
    }
    let hot = resp.hovered() || resp.has_focus();
    // Background: the current step is marked with the accent tint and a left accent bar; redo
    // steps are dimmed; hover/focus paints the hover tint.
    let bg = if current {
        t.accent.gamma_multiply(if dark { 0.30 } else { 0.16 })
    } else if hot && !archived {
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
    if resp.has_focus() && !archived {
        ui.painter().rect_stroke(rect.shrink(0.5), 4.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
    } else if resp.hovered() && !current && !archived {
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
    if archived {
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, accessible));
    } else {
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, accessible));
    }
    let resp = resp.on_hover_text(tooltip);
    if resp.hovered() && !archived {
        ui.ctx().set_cursor_icon(if current { CursorIcon::Default } else { CursorIcon::PointingHand });
    }
    !archived && (resp.clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space))))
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
