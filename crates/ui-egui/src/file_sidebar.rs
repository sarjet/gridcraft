//! The left file list: open workbooks above, file history below.
//!
//! The list is part of the sheet window (not the File tab): a workbook that has a file gets a row
//! at the top, and closing it puts it in the history. History is kept in `memory.yaml` beside the
//! executable; the row formats are read from `setting.yaml` in the same folder. Both files are
//! owned by the desktop shell: [`SheetApp::attach_file_memory`] is called only by a normal desktop
//! start (never by tests, embedded hosts or the web), so an unattached app draws no sidebar and
//! leaves no files behind.
//!
//! Each item is two lines of one control: the file name, and in gray below it the bracketed
//! directory (`abc.xlsx` / `[c:\abc\def]`). Items whose files share a directory are adjacent.
//! Clicking an item opens it in the window it was clicked in (an already-open workbook comes
//! forward instead); the small window-with-plus button left of the close icon opens the file in a
//! new window. Closing a dirty workbook asks to save, as File › Close does.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use egui::{Align, Align2, Color32, CursorIcon, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::{Value as Json, json};

use crate::SheetApp;
use crate::file_memory::{self, Dock, Formats, Memory};
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens};

/// Default width of the sidebar. Dragging its edge has no upper limit: the panel may grow up to
/// the whole window, as any other resizable panel.
const WIDTH: f32 = 280.0;
const ROW_H: f32 = 46.0;
const BTN: f32 = 26.0;
const BTN_GAP: f32 = 2.0;
const PAD_X: f32 = 8.0;
const DIR_INDENT: f32 = 10.0;
/// Width of one vertical tab button in the right-hand tab rail.
const TAB_W: f32 = 30.0;
/// Gap between the two tab buttons.
const TAB_GAP: f32 = 6.0;
/// Gap between the shown tab's content and the tab rail.
const TAB_RAIL_GAP: f32 = 4.0;
/// Width of the collapsed sidebar, which shows only the two tab buttons.
const RAIL_W: f32 = TAB_W + 12.0;
/// At most this many steps are remembered per file in `memory.yaml` (`operations`); older steps
/// are dropped when a new one would go past the cap.
const MAX_RECORDED_STEPS: usize = 100;
/// How long the operation records must stay unchanged before `memory.yaml` is written.
const OPERATIONS_SAVE_DELAY_MS: f64 = 500.0;
/// How often nonexistent files are pruned from the operation records (monotonic ms).
const OPERATIONS_PRUNE_INTERVAL_MS: f64 = 1000.0;
/// Folder beside `memory.yaml` holding the canonical document snapshots recorded for operation
/// steps, one `<md5>.json` per recorded state, so an earlier record can be rolled back to when
/// the current document's MD5 matches a recorded one.
const SNAPSHOT_DIR: &str = "history-snapshots";

/// One open workbook, in the order it is listed: grouped by directory. A workbook that has no
/// file yet is listed by its title and has no `path` or directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenEntry {
    pub doc: u64,
    pub path: Option<String>,
    /// The row's full one-line text from `local.opened` (also its accessible name and tooltip).
    pub label: String,
    /// First line: the file name.
    pub name: String,
    /// Second line in gray: the bracketed directory, when the format shows one.
    pub dir: Option<String>,
    pub active: bool,
    pub dirty: bool,
}

/// One history item. History rows whose path is currently open are left out so a workbook never
/// appears in both lists ("same path stays one").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    pub path: String,
    pub label: String,
    pub name: String,
    pub dir: Option<String>,
}

/// One pinned favourite file, formatted with `setting.yaml`'s `local.favourite` name/dir
/// templates. Favourites are pinned below the history section, in the order they were added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FavouriteEntry {
    pub path: String,
    pub label: String,
    pub name: String,
    pub dir: Option<String>,
    /// `fontcolor` from `setting.yaml`'s `favourite.list` (`#rrggbb` as RGB), when configured.
    pub font_color: Option<[u8; 3]>,
    /// `backcolor` from `setting.yaml`'s `favourite.list`, when configured.
    pub back_color: Option<[u8; 3]>,
    /// Pinned by `setting.yaml`'s `favourite.list` (rather than starred in `memory.yaml`).
    pub from_config: bool,
}

/// The status bar preview: the item's formatted name, its directory (when it has one) and the
/// full path for the tooltip (none for a workbook without a file yet).
type Preview = (String, Option<String>, Option<String>);

/// The file list's persistent and transient state. Shared by all workbook windows.
#[derive(Default)]
pub struct FileList {
    /// The executable folder holding `memory.yaml` and `setting.yaml`; `None` leaves the pane off.
    dir: Option<PathBuf>,
    /// Closed files, most recent first. Stored in `memory.yaml`; open paths are kept out so a
    /// workbook is in one list only. At exit the open files join it for the next launch.
    history: Vec<String>,
    formats: Formats,
    /// The pinned favourite files (memory.yaml's `favourite` list), in the order they were added;
    /// a newly starred file goes at the end. Shown below History.
    favourite: Vec<String>,
    /// The documents the last sync saw, so change of path (Save As) and closes are noticed.
    seen: HashMap<u64, Option<String>>,
    /// What the status bar shows: the file name left of Ready and the bracketed directory right of
    /// it, for the hovered row or the active workbook. Set each time the panel is drawn.
    pub(crate) hint_name: Option<String>,
    pub(crate) hint_dir: Option<String>,
    pub(crate) hint_path: Option<String>,
    /// A settings/memory read or write failure worth telling the person about.
    error: Option<String>,
    /// The pane is tucked away into its small expander strip.
    collapsed: bool,
    /// Each row's rectangle in the pane's last draw and what it shows in the status bar, so the
    /// status bar (which runs across the window and is drawn before the pane) can preview the row
    /// under the pointer.
    row_previews: Vec<(Rect, Preview)>,
    /// The pane's rectangle in its last draw (the list or the collapsed strip): where
    /// `local.display.filespace.hidetime` watches for the pointer, and where a hover opens a
    /// collapsed pane again.
    pane_rect: Option<Rect>,
    /// The last monotonic time (ms) the pointer was inside the pane, or the time the auto-hide
    /// countdown started; `None` while no countdown runs.
    pointer_inside_at: Option<f64>,
    /// The file list's width: loaded from `memory.yaml`'s `filespace.width` and kept up to date
    /// while the pane is dragged. `width_changed_at` is when it last changed and a save is due.
    width: f32,
    width_changed_at: Option<f64>,
    /// The text of `setting.yaml` / `memory.yaml` the formats and memory were last read from, so
    /// the reload poll can tell an edit from what is already in effect.
    settings_seen: Option<String>,
    memory_seen: Option<String>,
    /// When the two files were last looked at (monotonic ms), for the reload poll.
    config_checked_at: f64,
    /// `path_key` memo for the paths the pane formats every frame. Canonicalising a path touches
    /// the filesystem; the pane shows the same few paths frame after frame, so each is resolved
    /// once. Entries are only added (paths do not change their identity while the app runs).
    path_keys: std::cell::RefCell<HashMap<String, String>>,
    /// An edit to memory.yaml brought a history in from disk that may name an open workbook: the
    /// next history sync must look even if the open documents did not change.
    history_external: bool,
    /// True after a manual collapse: the compact pane stays folded while the pointer rests in
    /// it, and opens when the pointer leaves and comes back. Automatic collapse leaves it false.
    collapse_hold: bool,
    /// The operation-history records remembered in memory.yaml (`operations`), most recently
    /// active file first. Only the active file's records are shown. Earlier-session records
    /// (everything up to `OperationSeen::archived_len`) can be rolled back to when they carry a
    /// recorded document MD5 and the current document still matches a recorded state; old records
    /// without an MD5 remain view-only.
    operations: Vec<file_memory::FileOperations>,
    /// Per-document recording state for the operation history.
    operation_seen: HashMap<u64, OperationSeen>,
    /// When the operation records last changed (monotonic ms): a memory.yaml write is due.
    operations_changed_at: Option<f64>,
    /// When nonexistent recorded files were last pruned (monotonic ms); `None` prunes on the
    /// next poll (startup, a new setting or a memory.yaml edit from outside).
    operations_checked_at: Option<f64>,
}

/// What the operation-history recorder last saw for one open document.
#[derive(Clone, Debug)]
struct OperationSeen {
    /// The document's file path (keys the record in [`FileList::operations`]).
    path: String,
    /// `revision` of the document when it was last looked at.
    revision: u64,
    /// The live steps last seen, as compact comparison keys `{"label": "...", "ops": [...]}`
    /// (chronological, without the initial-state row and without the `md5`/`initial_md5` fields
    /// that written records carry). A step that is new compared to this list is appended to the
    /// file's record; undo/redo leave the list identical.
    steps: Vec<String>,
    /// How many records at the front of the file's record were there when this document was first
    /// seen (earlier sessions). New steps are appended after them and are also shown as live,
    /// clickable steps.
    archived_len: usize,
}

impl FileList {
    pub fn attached(&self) -> bool {
        self.dir.is_some()
    }

    pub fn formats(&self) -> &Formats {
        &self.formats
    }

    pub fn history(&self) -> &[String] {
        &self.history
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn collapsed(&self) -> bool {
        self.collapsed
    }

    /// The file name shown left of Ready during the last frame.
    pub fn hint_name(&self) -> Option<&str> {
        self.hint_name.as_deref()
    }

    /// The bracketed directory shown right of Ready during the last frame.
    pub fn hint_dir(&self) -> Option<&str> {
        self.hint_dir.as_deref()
    }

    /// The full path behind the status bar preview.
    pub fn hint_path(&self) -> Option<&str> {
        self.hint_path.as_deref()
    }
}

impl SheetApp {
    /// Starts showing the left file list and loads `setting.yaml` and `memory.yaml` from `dir`.
    /// Missing files are created with the defaults, so the desktop run has a usable settings file
    /// to edit. Call only from a normal desktop start (`GRIDCRAFT_NO_PREFS` leaves it detached).
    pub fn attach_file_memory(&mut self, dir: PathBuf) {
        let mut error = None;
        if let Err(e) = std::fs::create_dir_all(&dir) {
            error = Some(format!("Could not create the file-list folder {}: {e}", dir.display()));
        }
        let settings_path = dir.join("setting.yaml");
        let (formats, settings_seen) = match std::fs::read_to_string(&settings_path) {
            Ok(text) => (file_memory::parse_settings(&text), Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let text = file_memory::default_settings_yaml();
                if let Err(e) = std::fs::write(&settings_path, &text) {
                    error = Some(format!("Could not create {}: {e}", settings_path.display()));
                }
                (Formats::default(), Some(text))
            }
            Err(e) => {
                error = Some(format!("Could not read {}: {e}", settings_path.display()));
                (Formats::default(), None)
            }
        };
        let memory_path = dir.join("memory.yaml");
        let (memory, memory_seen) = match std::fs::read_to_string(&memory_path) {
            Ok(text) => {
                let parsed = file_memory::parse_memory(&text);
                // memory.yaml is the app's own file: write it back canonically when the text on
                // disk differs (an older file with more than MAX_HISTORY entries is cut to five
                // here, right at startup).
                let canonical = file_memory::render_memory(&parsed);
                let on_disk = if canonical != text {
                    if let Err(e) = std::fs::write(&memory_path, &canonical) {
                        error = Some(format!("Could not save {}: {e}", memory_path.display()));
                    }
                    canonical
                } else {
                    text
                };
                (parsed, Some(on_disk))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let text = file_memory::render_memory(&Memory::default());
                if let Err(e) = std::fs::write(&memory_path, &text) {
                    error = Some(format!("Could not create {}: {e}", memory_path.display()));
                }
                (Memory::default(), Some(text))
            }
            Err(e) => {
                error = Some(format!("Could not read {}: {e}", memory_path.display()));
                (Memory::default(), None)
            }
        };
        // Favourites are remembered in memory.yaml (`favourite`); the list's width in
        // `filespace.width`; the formats and display settings stay in setting.yaml.
        let width = memory.filespace_width.map(|w| w as f32).unwrap_or(WIDTH);
        self.file_list = FileList {
            dir: Some(dir),
            history: memory.history,
            formats,
            favourite: memory.favourite,
            operations: memory.operations,
            width,
            seen: HashMap::new(),
            error,
            settings_seen,
            memory_seen,
            config_checked_at: crate::monotonic_ms(),
            ..FileList::default()
        };
        self.sync_file_memory();
    }

    /// Writes the history to `memory.yaml` beside the executable. Safe to call when unattached.
    pub fn save_file_memory(&self) {
        // On the way out, open workbooks become history for the next launch. They stay out of
        // the in-memory list while the app runs, so the pane and memory.yaml agree.
        let mut history = self.file_list.history.clone();
        let mut open = self.file_open_entries();
        // Keep the active file first, then the others in opening order.
        open.sort_by_key(|e| !e.active);
        for e in open.iter().rev() {
            if let Some(path) = &e.path {
                file_memory::remember(&mut history, path);
            }
        }
        let memory = Memory {
            history,
            favourite: self.file_list.favourite.clone(),
            filespace_width: self.memory_width(),
            operations: self.file_list.operations.clone(),
        };
        if let Err(e) = self.store_memory(&memory) {
            log::warn!("file list: {e}");
        }
    }

    /// Reads `setting.yaml` beside the executable again, so an edit (a row template, or
    /// `local.display.warning-mdi`) takes effect the next time a file is opened, without a
    /// restart. Safe to call when unattached; a read failure keeps the current formats.
    pub fn reload_file_memory_settings(&mut self) {
        let Some(dir) = &self.file_list.dir else { return };
        let path = dir.join("setting.yaml");
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                self.file_list.settings_seen = Some(text.clone());
                self.apply_settings_text(&text);
            }
            Err(e) => self.file_list.error = Some(format!("Could not read {}: {e}", path.display())),
        }
    }

    /// Applies settings parsed from `text`: the row templates, the warning box flag and the file
    /// list's dock / auto-hide. A dock change makes the old pane rectangle stale — the strip now
    /// lives on the other edge — so the pointer tracking starts afresh.
    fn apply_settings_text(&mut self, text: &str) {
        let formats = file_memory::parse_settings(text);
        if formats.filespace.dock != self.file_list.formats.filespace.dock {
            self.file_list.pane_rect = None;
            self.file_list.pointer_inside_at = None;
            self.file_list.width_changed_at = None;
        }
        if formats.memory != self.file_list.formats.memory {
            // Turning recording on or changing `maxfile` starts from a clean observation: the
            // next poll prunes missing files, trims to the new count and records the live steps.
            self.file_list.operation_seen.clear();
            self.file_list.operations_checked_at = None;
        }
        self.file_list.formats = formats;
    }

    /// Looks at `setting.yaml` and `memory.yaml` and applies edits made since the last look, so a
    /// changed template, display flag, dock/hidetime, history, favourite list or remembered width
    /// takes effect without opening a file or restarting. Called from the file list's draw a few
    /// times a second (`ui` is the ui the pane is drawn in, used to reset the size egui saved for
    /// the pane when a width edited into memory.yaml has to move it). Our own memory.yaml writes
    /// equal the state in memory and change nothing here.
    pub(crate) fn poll_file_config(&mut self, ui: &egui::Ui) {
        let Some(dir) = self.file_list.dir.clone() else { return };
        let settings_path = dir.join("setting.yaml");
        if let Ok(text) = std::fs::read_to_string(&settings_path)
            && self.file_list.settings_seen.as_deref() != Some(text.as_str())
        {
            self.file_list.settings_seen = Some(text.clone());
            let old_dock = self.file_list.formats.filespace.dock;
            self.apply_settings_text(&text);
            if self.file_list.formats.filespace.dock != old_dock {
                // The pane moved to the other side: let its size come from the remembered width
                // instead of the old side's saved panel size.
                self.forget_panel_sizes(ui);
            }
        }
        let memory_path = dir.join("memory.yaml");
        if let Ok(text) = std::fs::read_to_string(&memory_path)
            && self.file_list.memory_seen.as_deref() != Some(text.as_str())
        {
            self.file_list.memory_seen = Some(text.clone());
            let memory = file_memory::parse_memory(&text);
            self.file_list.history = memory.history;
            self.file_list.favourite = memory.favourite;
            if memory.operations != self.file_list.operations {
                // An edit from outside replaces the records and starts the per-document
                // observation afresh; our own writes have identical operations and change nothing.
                self.file_list.operations = memory.operations;
                self.file_list.operation_seen.clear();
                self.file_list.operations_checked_at = None;
                self.file_list.operations_changed_at = None;
            }
            // The history just came from disk and may name an open workbook: the next sync has to
            // look even though the open documents themselves did not change.
            self.file_list.history_external = true;
            // A width edited in the file resizes the pane; our own writes always store the rounded
            // width that is in effect, so they never move it.
            if let Some(width) = memory.filespace_width
                && self.memory_width() != Some(width)
            {
                self.apply_filespace_width(width as f32, ui);
            }
        }
    }

    /// Sets the config poll due on the next frame (tests and `ui.fileList.reloadConfig`): an edit
    /// written to `setting.yaml` is then read at the next draw instead of at the next 400 ms tick.
    pub fn force_config_poll(&mut self) {
        self.file_list.config_checked_at = f64::NEG_INFINITY;
    }

    /// Forgets the panel sizes egui remembers for the file list (both dock sides, the expanded
    /// list and the folded strip), so the next draw starts from `file_list.width`.
    fn forget_panel_sizes(&self, ui: &egui::Ui) {
        let ctx = ui.ctx();
        for dock_right in [false, true] {
            for salt in ["gridcraft_file_list", "gridcraft_file_list_collapsed"] {
                let id = ui.make_persistent_id((salt, dock_right));
                ctx.data_mut(|data| data.remove::<egui::PanelState>(id));
            }
        }
    }

    /// Sets the pane to `width` (a width edited into memory.yaml): forgets the size egui saved for
    /// the pane so the next draw lays it out at `width`, and cancels any pending width save that
    /// would put the old width back.
    fn apply_filespace_width(&mut self, width: f32, ui: &egui::Ui) {
        self.forget_panel_sizes(ui);
        self.file_list.width = width;
        self.file_list.width_changed_at = None;
        ui.ctx().request_repaint();
    }

    /// Rebuilds the history from the session: files that closed or were renamed away join the
    /// front of history, while open files (including a Save As destination) leave it. Persists
    /// only on change; open files join history when [`SheetApp::save_file_memory`] runs on exit.
    pub(crate) fn sync_file_memory(&mut self) {
        if !self.file_list.attached() {
            return;
        }
        let current: Vec<(u64, Option<String>)> = self.session.documents().iter().map(|d| (d.uid, d.path.clone())).collect();
        // Fast path: the open documents are exactly the ones the last pass saw, and no history was
        // read from memory.yaml since — so no document closed, appeared or changed its path and
        // the open paths are already out of the history. Nothing to do (this runs every frame).
        if !self.file_list.history_external
            && current.len() == self.file_list.seen.len()
            && current.iter().all(|(uid, path)| self.file_list.seen.get(uid) == Some(path))
        {
            return;
        }
        self.file_list.history_external = false;
        let old = std::mem::take(&mut self.file_list.seen);
        let before = self.file_list.history.clone();
        // A document that closed or was Save As'd away leaves its old path in history.
        for (uid, old_path) in &old {
            let Some(old_path) = old_path else { continue };
            let still_there = current.iter().any(|(id, p)| id == uid && p.as_deref() == Some(old_path.as_str()));
            if !still_there {
                file_memory::remember(&mut self.file_list.history, old_path);
            }
        }
        // An open workbook (or the destination of a Save As) is not history: the open list owns
        // it. Forgetting every open path also repairs a memory.yaml that listed one.
        for (_, path) in &current {
            if let Some(path) = path {
                file_memory::forget(&mut self.file_list.history, path);
            }
        }
        self.file_list.seen = current.into_iter().collect();
        if self.file_list.history != before
            && let Err(e) = self.persist_file_memory()
        {
            self.file_list.error = Some(e);
        }
    }

    /// The file list's width as memory.yaml stores it (whole points).
    fn memory_width(&self) -> Option<u32> {
        Some(self.file_list.width.round().clamp(80.0, 8000.0) as u32)
    }

    /// Writes the whole remembered state (history, favourites, width) to memory.yaml. Safe to
    /// call when unattached.
    fn store_memory(&self, memory: &Memory) -> Result<(), String> {
        let Some(dir) = &self.file_list.dir else { return Ok(()) };
        std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
        std::fs::write(dir.join("memory.yaml"), file_memory::render_memory(memory))
            .map_err(|e| format!("could not save {}: {e}", dir.join("memory.yaml").display()))
    }

    /// Writes the remembered state as it is now. Safe to call when unattached.
    fn persist_file_memory(&self) -> Result<(), String> {
        let memory = Memory {
            history: self.file_list.history.clone(),
            favourite: self.file_list.favourite.clone(),
            filespace_width: self.memory_width(),
            operations: self.file_list.operations.clone(),
        };
        self.store_memory(&memory)
    }

    /// Where `path`'s operation record sits in `memory.yaml`'s `operations` list (by the same
    /// canonical key the file list uses for its rows).
    fn operation_record_index(&self, path: &str) -> Option<usize> {
        let key = self.key_of(path);
        self.file_list.operations.iter().position(|r| self.key_of(&r.path) == key)
    }

    /// How many steps `path`'s record holds.
    fn operation_record_len(&self, path: &str) -> usize {
        self.operation_record_index(path).map_or(0, |i| self.file_list.operations[i].steps.len())
    }

    /// Whether `path`'s record holds at least one step with a recorded document MD5 (records
    /// written by an older version have none until a new step is appended).
    fn operation_record_has_md5(&self, path: &str) -> bool {
        self.operation_record_index(path)
            .is_some_and(|i| self.file_list.operations[i].steps.iter().any(|s| step_md5(s).is_some()))
    }

    /// Moves `path`'s record to the front (most recently used); true when the order changed.
    fn touch_operation_record(&mut self, path: &str) -> bool {
        let Some(i) = self.operation_record_index(path) else { return false };
        if i == 0 {
            return false;
        }
        let record = self.file_list.operations.remove(i);
        self.file_list.operations.insert(0, record);
        true
    }

    /// The active workbook's live steps as the compact comparison keys `memory.yaml` records
    /// carry, `{"label": "...", "ops": [...]}` (without the recorded `md5` fields), oldest first,
    /// without the initial-state row.
    fn live_step_records(&mut self) -> Vec<String> {
        let steps = self
            .session
            .run("history.steps", json!({}))
            .ok()
            .and_then(|data| data.get("steps").and_then(Json::as_array).cloned())
            .unwrap_or_default();
        steps
            .iter()
            .filter_map(|step| {
                if step.get("index").and_then(Json::as_u64).unwrap_or(0) == 0 {
                    return None;
                }
                let label = step.get("label").and_then(Json::as_str).unwrap_or("");
                let ops = step.get("ops").cloned().unwrap_or_else(|| json!([]));
                Some(json!({"label": label, "ops": ops}).to_string())
            })
            .collect()
    }

    /// Appends `new` (record JSON strings, possibly carrying `md5`/`initial_md5`) to `path`'s
    /// record (creating it at the front, or moving it there), keeping at most
    /// [`MAX_RECORDED_STEPS`] steps and `maxfile` files. `archived_len` is how many leading steps
    /// came from earlier sessions; it shrinks when old steps are dropped so the panel never shows
    /// a live step as an archived one.
    fn append_operation_records(&mut self, path: &str, new: &[String], archived_len: &mut usize) {
        let index = match self.operation_record_index(path) {
            Some(i) => {
                if i > 0 {
                    let record = self.file_list.operations.remove(i);
                    self.file_list.operations.insert(0, record);
                }
                0
            }
            None => {
                self.file_list
                    .operations
                    .insert(0, file_memory::FileOperations { path: path.to_string(), steps: Vec::new() });
                0
            }
        };
        let record = &mut self.file_list.operations[index];
        record.steps.extend(new.iter().cloned());
        if record.steps.len() > MAX_RECORDED_STEPS {
            let drop = record.steps.len() - MAX_RECORDED_STEPS;
            record.steps.drain(..drop);
            *archived_len = archived_len.saturating_sub(drop);
        }
        let maxfile = self.file_list.formats.memory.maxfile.max(1);
        self.file_list.operations.truncate(maxfile);
    }

    /// Removes records of files that no longer exist and trims to `maxfile`; true when changed.
    fn prune_operation_records(&mut self, maxfile: usize) -> bool {
        let before = self.file_list.operations.clone();
        self.file_list.operations.retain(|r| recorded_file_exists(&r.path));
        self.file_list.operations.truncate(maxfile.max(1));
        self.file_list.operations != before
    }

    /// Writes `memory.yaml` once the operation records have stopped changing for
    /// [`OPERATIONS_SAVE_DELAY_MS`], waking the app at the deadline.
    pub(crate) fn flush_operation_memory(&mut self, ctx: &egui::Context) {
        let Some(changed_at) = self.file_list.operations_changed_at else { return };
        let now = crate::monotonic_ms();
        if now - changed_at >= OPERATIONS_SAVE_DELAY_MS {
            self.file_list.operations_changed_at = None;
            if let Err(e) = self.persist_file_memory() {
                self.file_list.error = Some(e);
            }
        } else {
            let left = (OPERATIONS_SAVE_DELAY_MS - (now - changed_at)).max(1.0);
            ctx.request_repaint_after(std::time::Duration::from_millis(left.ceil() as u64));
        }
    }

    /// Records the active workbook's new operation-history steps in `memory.yaml` when
    /// `local.memory.valid` is true: prunes records whose files no longer exist, keeps at most
    /// `maxfile` files and appends every new step of the active file (at most
    /// [`MAX_RECORDED_STEPS`] kept per file, newest kept), each with the MD5 of the state it
    /// produced and a snapshot under `history-snapshots/`. Only the active file is observed; its
    /// record moves to the front when it is used. Called from `logic` every frame.
    pub(crate) fn poll_operation_memory(&mut self, ctx: &egui::Context) {
        if !self.file_list.attached() {
            self.file_list.operation_seen.clear();
            self.file_list.operations_changed_at = None;
            return;
        }
        if !self.file_list.formats.memory.valid {
            // Recording is off: keep the records as loaded, write nothing new and show no archive.
            self.file_list.operation_seen.clear();
            self.flush_operation_memory(ctx);
            return;
        }
        let now = crate::monotonic_ms();
        if self.sync_operation_memory(now) {
            self.file_list.operations_changed_at = Some(now);
        }
        self.flush_operation_memory(ctx);
    }

    /// Observes the active workbook's operation history and prunes old records and snapshots;
    /// returns whether `memory.yaml` content changed. `now` is the monotonic timestamp. Does
    /// nothing when detached or when recording is off.
    pub(crate) fn sync_operation_memory(&mut self, now: f64) -> bool {
        if !self.file_list.attached() || !self.file_list.formats.memory.valid {
            return false;
        }
        let cfg = self.file_list.formats.memory;
        let prune_due = match self.file_list.operations_checked_at {
            None => true,
            Some(at) => now - at >= OPERATIONS_PRUNE_INTERVAL_MS,
        };
        let mut changed = false;
        let active = self.session.active().map(|d| (d.uid, d.path.clone(), d.revision));
        if let Some((_, Some(path), _)) = &active {
            // The active file is the most recently used one: keep it in front before trimming.
            changed |= self.touch_operation_record(path);
        }
        if prune_due {
            self.file_list.operations_checked_at = Some(now);
            changed |= self.prune_operation_records(cfg.maxfile);
        } else if self.file_list.operations.len() > cfg.maxfile.max(1) {
            self.file_list.operations.truncate(cfg.maxfile.max(1));
            changed = true;
        }
        // Forget recording state of closed documents and clamp archived counts of pruned records.
        let open: HashSet<u64> = self.session.documents().iter().map(|d| d.uid).collect();
        let lengths: HashMap<String, usize> =
            self.file_list.operations.iter().map(|r| (self.key_of(&r.path), r.steps.len())).collect();
        let seen_paths: Vec<(u64, String)> =
            self.file_list.operation_seen.iter().map(|(uid, seen)| (*uid, self.key_of(&seen.path))).collect();
        for (uid, key) in seen_paths {
            if !open.contains(&uid) {
                self.file_list.operation_seen.remove(&uid);
                continue;
            }
            if let Some(seen) = self.file_list.operation_seen.get_mut(&uid) {
                seen.archived_len = seen.archived_len.min(lengths.get(&key).copied().unwrap_or(0));
            }
        }
        let changed = self.observe_active_operations(active, changed);
        if changed || prune_due {
            self.cleanup_operation_snapshots();
        }
        changed
    }

    /// The per-document part of [`Self::sync_operation_memory`]: when the active document's
    /// revision changed, compares its live steps with the last seen list and appends the new
    /// ones, each with the MD5 and snapshot of the state it produced.
    fn observe_active_operations(&mut self, active: Option<(u64, Option<String>, u64)>, mut changed: bool) -> bool {
        let Some((uid, path, revision)) = active else { return changed };
        let Some(path) = path else {
            self.file_list.operation_seen.remove(&uid);
            return changed;
        };
        let seen = self.file_list.operation_seen.get(&uid).cloned();
        let same_path = seen.as_ref().is_some_and(|s| s.path == path);
        let query = match &seen {
            Some(s) if s.path == path => s.revision != revision,
            _ => true,
        };
        if !query {
            return changed;
        }
        let live = self.live_step_records();
        let record_len = self.operation_record_len(&path);
        let (new_records, next_steps, archived_len, first_step) = match &seen {
            Some(prev) if same_path => {
                let cp = prev.steps.iter().zip(live.iter()).take_while(|(a, b)| a == b).count();
                // Undoing only shortens the live list to a prefix of what was already seen.
                let pure_undo = live.len() < prev.steps.len() && prev.steps.starts_with(&live);
                let from = if cp == live.len() {
                    live.len()
                } else if cp > 0 {
                    cp
                } else {
                    // The undo stack dropped its oldest entries: the tail of the last seen list
                    // reappears at the head of the live list, so only what follows is new.
                    (1..=prev.steps.len().min(live.len()))
                        .rev()
                        .find(|&k| prev.steps[prev.steps.len() - k..] == live[..k])
                        .unwrap_or(0)
                };
                let new_records = live[from..].to_vec();
                let next_steps = if pure_undo { prev.steps.clone() } else { live.clone() };
                (new_records, next_steps, prev.archived_len, from + 1)
            }
            _ => {
                // First look at this document (or after Save As): whatever the new path's record
                // already holds is from earlier sessions; every live step is new.
                (live.clone(), live.clone(), record_len, 1)
            }
        };
        let mut archived_len = archived_len;
        if !new_records.is_empty() {
            // The record has no state MD5 yet when it is new, or when it holds only old records
            // (written before MD5s were kept). The first step recorded for it then also remembers
            // the MD5 of the state before the live timeline started (the reopened document's
            // state), so a document still at its starting state is recognised as matching.
            let fresh_record = record_len == 0 || !self.operation_record_has_md5(&path);
            let recorded = self.name_operation_records(&new_records, first_step, fresh_record);
            self.append_operation_records(&path, &recorded, &mut archived_len);
            changed = true;
        }
        self.file_list.operation_seen.insert(uid, OperationSeen { path, revision, steps: next_steps, archived_len });
        changed
    }

    /// Adds the recorded state's MD5 and saves its canonical snapshot for each new step of the
    /// active workbook: `new` are the comparison keys of chronological steps `first_step..`. The
    /// first step of a fresh record also gets `initial_md5` (the state before step 1). A step
    /// whose snapshot cannot be written is left without `md5`, so it stays view-only.
    fn name_operation_records(&self, new: &[String], first_step: usize, fresh_record: bool) -> Vec<String> {
        let Some(d) = self.session.active() else { return new.to_vec() };
        let initial_md5 = fresh_record
            .then(|| {
                let wb = d.undo.first().map(|e| &e.wb).unwrap_or(&d.wb);
                gridcraft_engine::io::snapshot_md5(wb).ok()
            })
            .flatten();
        new.iter()
            .enumerate()
            .map(|(i, base)| {
                let step = first_step + i;
                let md5 = gridcraft_engine::io::snapshot_bytes(history_step_wb(d, step)).ok().and_then(|bytes| {
                    let md5 = gridcraft_engine::io::md5_hex(&bytes);
                    self.write_operation_snapshot(&md5, &bytes).then_some(md5)
                });
                let initial = if i == 0 { initial_md5.as_deref() } else { None };
                augment_operation_record(base, md5.as_deref(), initial)
            })
            .collect()
    }

    /// Stores `bytes` as `<memory folder>/history-snapshots/<md5>.json`; an existing file is
    /// reused. Returns whether the snapshot is on disk.
    fn write_operation_snapshot(&self, md5: &str, bytes: &[u8]) -> bool {
        let Some(dir) = &self.file_list.dir else { return false };
        let folder = dir.join(SNAPSHOT_DIR);
        let path = folder.join(format!("{md5}.json"));
        if path.is_file() {
            return true;
        }
        std::fs::create_dir_all(&folder).is_ok() && std::fs::write(&path, bytes).is_ok()
    }

    /// Removes snapshots under `history-snapshots/` that no recorded step refers to any more
    /// (dropped by the step or file caps, pruning, or a file record going away) and any stray
    /// `.json` left by an interrupted write. Only files of that folder are touched.
    fn cleanup_operation_snapshots(&self) {
        let Some(dir) = &self.file_list.dir else { return };
        let folder = dir.join(SNAPSHOT_DIR);
        let Ok(entries) = std::fs::read_dir(&folder) else { return };
        let mut keep: HashSet<String> = HashSet::new();
        for record in &self.file_list.operations {
            for step in &record.steps {
                if let Some(md5) = step_md5(step) {
                    keep.insert(md5);
                }
            }
        }
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if let Some(stem) = name.strip_suffix(".json")
                && !keep.contains(stem)
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    /// The active workbook's operation records from earlier sessions (everything recorded before
    /// this open), newest first, as parsed `{label, ops, md5?, initial_md5?}` objects. Empty
    /// unless `local.memory.valid` is true; only the active file's records are returned. The
    /// panel shows them below the live steps; a row with a recorded `md5` and snapshot can be
    /// clicked to roll back to that state, while records from older versions (no `md5`) stay
    /// view-only.
    pub fn operation_archive_for_active(&self) -> Vec<Json> {
        if !self.file_list.formats.memory.valid {
            return Vec::new();
        }
        let Some(doc) = self.session.active() else { return Vec::new() };
        let Some(path) = doc.path.as_deref() else { return Vec::new() };
        let Some(index) = self.operation_record_index(path) else { return Vec::new() };
        let record = &self.file_list.operations[index];
        let archived = match self.file_list.operation_seen.get(&doc.uid) {
            Some(seen) if seen.path == path => seen.archived_len.min(record.steps.len()),
            _ => record.steps.len(),
        };
        record.steps[..archived]
            .iter()
            .rev()
            .filter_map(|s| serde_json::from_str::<Json>(s).ok())
            .collect()
    }

    /// `ui.history.restore`: rolls the active workbook back to an earlier-session recorded state
    /// named by its document `md5` (a step's `md5` in the active file's operation record). The
    /// rollback is refused unless the current document's MD5 matches a state recorded for this
    /// file: any recorded step's `md5` or the record's `initial_md5` (a draft is settled and its
    /// new step recorded first, so what the person is looking at is checked). A file changed
    /// outside the recorded history therefore cannot be rolled back. The snapshot is read from
    /// `<memory folder>/history-snapshots/<md5>.json`, verified against `md5`, and applied
    /// through the undoable `history.restore` command. Returns the `ui.history` answer plus
    /// `restored` (the MD5) and `dirty`.
    pub fn history_restore(&mut self, md5: &str) -> Result<Json, String> {
        if !is_md5_hex(md5) {
            return Err(format!("invalid recorded document md5: {md5}"));
        }
        if !self.file_list.attached() || !self.file_list.formats.memory.valid {
            return Err("operation history recording is off".to_string());
        }
        // A half-typed cell becomes a step of its own; record it before checking the current
        // document's MD5, so this rollback sees the state the person is actually looking at.
        self.settle_drafts()?;
        let now = crate::monotonic_ms();
        if self.sync_operation_memory(now) {
            self.file_list.operations_changed_at = Some(now);
        }
        let (current, allowed) = {
            let d = self.session.active().ok_or_else(|| "no workbook open".to_string())?;
            let path = d.path.clone().ok_or_else(|| "no file to restore: the active workbook has no save path".to_string())?;
            let index = self.operation_record_index(&path).ok_or_else(|| format!("no operation record for {path}"))?;
            let record = &self.file_list.operations[index];
            if !record.steps.iter().any(|s| step_md5(s).as_deref() == Some(md5)) {
                return Err(format!("no recorded step has document md5 {md5}"));
            }
            let mut allowed: HashSet<String> = record.steps.iter().filter_map(|s| step_md5(s)).collect();
            for step in &record.steps {
                if let Ok(data) = serde_json::from_str::<Json>(step)
                    && let Some(initial) = data.get("initial_md5").and_then(Json::as_str)
                    && is_md5_hex(initial)
                {
                    allowed.insert(initial.to_string());
                }
            }
            let current =
                gridcraft_engine::io::snapshot_md5(&d.wb).map_err(|e| format!("could not hash the current document: {e}"))?;
            (current, allowed)
        };
        if !allowed.contains(&current) {
            return Err(format!(
                "cannot roll back: the document md5 {current} does not match any recorded state; the file was changed outside the recorded history"
            ));
        }
        let path = self
            .file_list
            .dir
            .as_ref()
            .ok_or_else(|| "operation history recording is off".to_string())?
            .join(SNAPSHOT_DIR)
            .join(format!("{md5}.json"));
        let bytes = std::fs::read(&path).map_err(|e| format!("the recorded snapshot for md5 {md5} is missing: {e}"))?;
        let actual = gridcraft_engine::io::md5_hex(&bytes);
        if actual != md5 {
            return Err(format!("the recorded snapshot is damaged: its md5 is {actual}, expected {md5}"));
        }
        let result = self.run("history.restore", json!({"snapshot": gridcraft_engine::io::base64_encode(&bytes)}))?;
        self.history_panel.reveal_current = true;
        let mut out = self.history_json();
        if let Some(obj) = out.as_object_mut() {
            obj.insert("restored".into(), Json::String(md5.to_string()));
            obj.insert("dirty".into(), result.get("dirty").cloned().unwrap_or(Json::Bool(false)));
        }
        Ok(out)
    }

    /// The open workbooks, one row per workbook, grouped by directory so files in the same folder
    /// are adjacent (groups in the order of their first entry, files in document order). A
    /// workbook without a file yet is listed by its title, in its own group and without a
    /// directory line. The active workbook wins when two documents somehow share a path.
    pub fn file_open_entries(&self) -> Vec<OpenEntry> {
        let active = self.session.active().map(|d| d.uid);
        let mut out: Vec<OpenEntry> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        let format = &self.file_list.formats.opened;
        for doc in self.session.documents() {
            let (key, path, name, dir, label) = match &doc.path {
                Some(path) => {
                    let (name, dir) = format.lines(path);
                    (self.key_of(path), Some(path.clone()), name, dir, format.label(path))
                }
                None => {
                    let name = doc.display_title();
                    (format!("\u{0}untitled-{}", doc.uid), None, name.clone(), None, name)
                }
            };
            let entry = OpenEntry { doc: doc.uid, path, label, name, dir, active: active == Some(doc.uid), dirty: doc.is_dirty() };
            if let Some(&i) = at.get(&key) {
                if entry.active {
                    out[i] = entry;
                }
            } else {
                at.insert(key, out.len());
                out.push(entry);
            }
        }
        group_by_directory(out, |e| match &e.path {
            Some(path) => self.dir_key_of(path),
            None => format!("\u{0}untitled-{}", e.doc),
        })
    }

    /// The history rows shown in the pane: most recent first, one per path, leaving out paths
    /// that are open now (they are in the open list above), grouped by directory.
    pub fn file_history_entries(&self) -> Vec<HistoryEntry> {
        let open: HashSet<String> = self.session.documents().iter().filter_map(|d| d.path.as_deref()).map(|p| self.key_of(p)).collect();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        let format = &self.file_list.formats.history;
        for path in &self.file_list.history {
            let key = self.key_of(path);
            if open.contains(&key) || !seen.insert(key) {
                continue;
            }
            let (name, dir) = format.lines(path);
            out.push(HistoryEntry { path: path.clone(), label: format.label(path), name, dir });
        }
        group_by_directory(out, |e| self.dir_key_of(&e.path))
    }

    /// The pinned favourite rows at the bottom of the pane: first the files `setting.yaml`'s
    /// `local.favourite.list` matches (with their configured `fontcolor`/`backcolor`), then
    /// memory.yaml's `favourite` list in the order the files were starred (a newly starred file
    /// goes at the end), formatted with setting.yaml's `local.favourite` name/dir templates.
    /// Favourites stay listed even when the same file is open or in the history above.
    pub fn file_favourite_entries(&self) -> Vec<FavouriteEntry> {
        let format = &self.file_list.formats.favourite;
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        if let Some(dir) = &self.file_list.dir {
            for file in file_memory::favourite_files(&self.file_list.formats, dir) {
                if !seen.insert(self.key_of(&file.path)) {
                    continue;
                }
                let (name, dir) = format.lines(&file.path);
                out.push(FavouriteEntry {
                    label: format.label(&file.path),
                    path: file.path,
                    name,
                    dir,
                    font_color: file.font_color,
                    back_color: file.back_color,
                    from_config: true,
                });
            }
        }
        for path in &self.file_list.favourite {
            if !seen.insert(self.key_of(path)) {
                continue;
            }
            let (name, dir) = format.lines(path);
            out.push(FavouriteEntry {
                label: format.label(path),
                path: path.clone(),
                name,
                dir,
                font_color: None,
                back_color: None,
                from_config: false,
            });
        }
        out
    }

    /// Whether `path` (under any spelling) is a favourite: listed by `setting.yaml`'s
    /// `favourite.list` or starred in memory.yaml.
    pub fn file_list_is_favourite(&self, path: &str) -> bool {
        let key = self.key_of(path);
        if self.file_list.favourite.iter().any(|entry| self.key_of(entry) == key) {
            return true;
        }
        self.file_list.dir.as_ref().is_some_and(|dir| {
            file_memory::favourite_files(&self.file_list.formats, dir).iter().any(|file| self.key_of(&file.path) == key)
        })
    }

    /// `path_key(path)`, memoised for the paths the pane formats every frame (the filesystem
    /// lookup behind a canonical key is only done the first time a spelling is seen).
    fn key_of(&self, path: &str) -> String {
        if let Some(key) = self.file_list.path_keys.borrow().get(path) {
            return key.clone();
        }
        let key = file_memory::path_key(path);
        self.file_list.path_keys.borrow_mut().insert(path.to_string(), key.clone());
        key
    }

    /// The directory grouping key of `path` (`directory_key`), memoised the same way.
    fn dir_key_of(&self, path: &str) -> String {
        self.key_of(&file_memory::format_entry("{dir}", path))
    }

    /// Stars `path`: appends it to the end of the favourite list and writes memory.yaml. A path
    /// already there (any spelling) or an empty path changes nothing.
    pub fn file_list_add_favourite(&mut self, path: &str) -> Json {
        if file_memory::remember_favourite(&mut self.file_list.favourite, path)
            && let Err(e) = self.persist_file_memory()
        {
            self.file_list.error = Some(e);
        }
        self.file_list_json()
    }

    /// Takes `path` (under any spelling) out of the favourite list and writes memory.yaml.
    pub fn file_list_remove_favourite(&mut self, path: &str) -> Json {
        if file_memory::forget_favourite(&mut self.file_list.favourite, path)
            && let Err(e) = self.persist_file_memory()
        {
            self.file_list.error = Some(e);
        }
        self.file_list_json()
    }

    /// The active open workbook's formatted name and directory for the status bar, plus its path
    /// for the tooltip. `None` with nothing open.
    fn file_list_preview(&self) -> Option<Preview> {
        let entry = self.file_open_entries().into_iter().find(|e| e.active)?;
        Some(preview_of_entry(&entry.name, entry.dir.as_deref(), entry.path.as_deref()))
    }

    /// What the status bar previews this frame: the row under the pointer (from the pane's last
    /// draw, since the status bar is drawn before the pane), else the active workbook.
    pub(crate) fn file_list_status_preview(&self, ctx: &egui::Context) -> Option<Preview> {
        if self.file_list.attached()
            && !self.file_list.collapsed
            && let Some(pos) = ctx.pointer_hover_pos()
            && let Some((_, preview)) = self.file_list.row_previews.iter().find(|(rect, _)| rect.contains(pos))
        {
            return Some(preview.clone());
        }
        self.file_list_preview()
    }

    /// Switches to an open row's workbook (its existing window comes forward).
    pub fn file_list_activate(&mut self, doc: u64) -> Result<(), String> {
        self.run("window.activate", json!({"doc": doc}))?;
        self.sync_file_memory();
        Ok(())
    }

    /// A history row's default action: open the file in the window it was clicked in. An
    /// already-open workbook comes forward; otherwise the file opens there and the window shows
    /// it. The workbook that window showed stays open — listed under Open files, with its edits,
    /// sheet, selection and scroll position as they were — and is not moved to History.
    pub fn file_list_open_in_current(&mut self, path: &str) -> Result<(), String> {
        let key = file_memory::path_key(path);
        if let Some(doc) = self.session.documents().iter().find(|d| d.path.as_deref().is_some_and(|p| file_memory::path_key(p) == key)) {
            return self.file_list_activate(doc.uid);
        }
        match self.open_path_result(path) {
            Ok(_) => {
                self.after_engine();
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// The new-window button of an item: the file gets a window of its own, while the window in
    /// use keeps showing what it showed. An open workbook gets another window on itself; a
    /// history file opens in a new window (it becomes an open workbook too, so the two are listed
    /// under Open files and the window in use keeps its workbook, edits included).
    pub fn file_list_open_in_new_window(&mut self, path: &str) -> Result<(), String> {
        let key = file_memory::path_key(path);
        if let Some(doc) = self.session.documents().iter().find(|d| d.path.as_deref().is_some_and(|p| file_memory::path_key(p) == key)) {
            let uid = doc.uid;
            // View › New Window works on the active window's workbook. A parked workbook is made
            // active first; the window in use is only remapped after the commands have run, so it
            // keeps its workbook.
            let showing =
                self.ui_window().or_else(|| self.session.active_window()).and_then(|w| self.session.window(w)).is_some_and(|w| w.doc_uid == uid);
            if !showing {
                self.run("window.activate", json!({"doc": uid}))?;
            }
            self.run("view.newWindow", json!({}))?;
            self.after_engine();
            return Ok(());
        }
        let before: HashSet<u64> = self.session.windows().iter().map(|w| w.id).collect();
        match self.open_path_result(path) {
            Ok(_) => {
                // A file opened in a window of its own: the new engine window is marked for a
                // native window of its own instead of taking over the window in use.
                if let Some(new) = self.session.windows().iter().map(|w| w.id).find(|id| !before.contains(id)) {
                    self.detach_native_window(new);
                }
                self.after_engine();
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// The close icon of an open row: closes the whole workbook through File › Close's own path
    /// (so a dirty workbook asks before losing changes). Returns the engine result.
    pub fn file_list_close_document(&mut self, doc: u64) -> Result<Json, String> {
        let is_active = self.session.active().is_some_and(|d| d.uid == doc);
        if !is_active {
            self.run("window.activate", json!({"doc": doc}))?;
        }
        let r = self.run("file.close", json!({"document": true}))?;
        self.sync_file_memory();
        Ok(r)
    }

    /// The close icon of a history row: forgets that path. Returns whether anything changed.
    pub fn file_list_forget(&mut self, path: &str) -> bool {
        let key = file_memory::path_key(path);
        let before = self.file_list.history.len();
        self.file_list.history.retain(|p| file_memory::path_key(p) != key);
        let changed = self.file_list.history.len() != before;
        if changed && let Err(e) = self.persist_file_memory() {
            self.file_list.error = Some(e);
        }
        changed
    }

    /// Clears every history row.
    pub fn file_list_clear_history(&mut self) {
        if !self.file_list.history.is_empty() {
            self.file_list.history.clear();
            if let Err(e) = self.persist_file_memory() {
                self.file_list.error = Some(e);
            }
        }
    }

    /// Hides the whole sidebar to its tab rail (both tabs' content hidden; only the two tab
    /// buttons remain at the far right), or shows the active tab again; `None` toggles.
    pub fn file_list_toggle(&mut self, collapsed: Option<bool>) -> Json {
        let next = collapsed.unwrap_or(!self.file_list.collapsed);
        self.file_list.collapsed = next;
        // A manual hide stays while the pointer rests in the tab rail and opens when the pointer
        // leaves and comes back; a manual show starts the active tab's auto-hide countdown afresh.
        self.file_list.pointer_inside_at = if next { None } else { Some(crate::monotonic_ms()) };
        self.file_list.collapse_hold = next;
        self.file_list_json()
    }

    /// Makes the right-hand tab rail show the operation history area (`history: true`, tab2) or
    /// the file area (`history: false`, tab1), expanding the sidebar if it was hidden to the rail.
    /// `ui.history.toggle` uses this; switching away from the operation history clears its search.
    pub fn show_sidebar_tab(&mut self, history: bool) {
        self.history_panel.open = history;
        if !history {
            self.history_panel.search.clear();
        }
        self.file_list.collapsed = false;
        self.file_list.collapse_hold = false;
        self.file_list.pointer_inside_at = Some(crate::monotonic_ms());
    }

    /// `ui.fileList.locate`: show `path`'s folder in the system file manager and select the file
    /// (File Explorer `/select,` on Windows, Finder `open -R` on macOS, the parent folder with
    /// `xdg-open` elsewhere). Without `path` (or an empty one), locates the active workbook's
    /// file. Returns `{path, dir}`; the workbook, selection and saved state are untouched.
    pub fn file_list_locate(&mut self, path: Option<&str>) -> Result<Json, String> {
        let path = match path.filter(|p| !p.is_empty()) {
            Some(p) => p.to_string(),
            None => self
                .session
                .active()
                .and_then(|d| d.path.clone())
                .ok_or_else(|| "no file to locate: the active workbook has no save path".to_string())?,
        };
        let file = Path::new(&path);
        if !file.is_file() {
            return Err(format!("file does not exist: {path}"));
        }
        let target = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
        let target = target.to_string_lossy().into_owned();
        let dir = file.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(reveal) = &self.services.reveal_file {
            reveal(&target)?;
        } else {
            reveal_in_file_manager(&target)?;
        }
        Ok(json!({"path": target, "dir": dir}))
    }

    /// `ui.fileList`: open rows, history rows, the formats in effect and connection state.
    pub fn file_list_json(&self) -> Json {
        let hint = self.file_list_preview();
        let now = crate::monotonic_ms();
        let hex = |rgb: Option<[u8; 3]>| rgb.map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"));
        json!({
            "attached": self.file_list.attached(),
            "opened": self.file_open_entries().iter().map(|e| json!({
                "doc": e.doc, "path": e.path, "label": e.label, "name": e.name, "dir": e.dir,
                "active": e.active, "dirty": e.dirty,
            })).collect::<Vec<_>>(),
            "history": self.file_history_entries().iter().map(|e| json!({
                "path": e.path, "label": e.label, "name": e.name, "dir": e.dir,
            })).collect::<Vec<_>>(),
            "favourite": self.file_favourite_entries().iter().map(|e| json!({
                "path": e.path, "label": e.label, "name": e.name, "dir": e.dir,
                "fontColor": hex(e.font_color), "backColor": hex(e.back_color), "fromConfig": e.from_config,
            })).collect::<Vec<_>>(),
            "settings": {
                "opened": row_format_json(&self.file_list.formats.opened),
                "history": row_format_json(&self.file_list.formats.history),
                "warningMdi": self.file_list.formats.warning_mdi,
                "favourite": row_format_json(&self.file_list.formats.favourite),
                "favouriteList": self.file_list.formats.favourite_list.iter().map(|f| json!({
                    "file": f.file, "fontColor": f.font_color, "backColor": f.back_color,
                })).collect::<Vec<_>>(),
                "historyFormats": self.file_list.formats.history_formats.iter().map(|f| json!({
                    "item": f.item, "fmt": f.fmt,
                })).collect::<Vec<_>>(),
                "paths": self.file_list.formats.paths.iter().map(|(k, v)| (k.clone(), Json::from(v.clone()))).collect::<serde_json::Map<String, Json>>(),
                "reloadHint": {
                    "on": self.file_list.formats.reload_hint.on_ms,
                    "off": self.file_list.formats.reload_hint.off_ms,
                    "count": self.file_list.formats.reload_hint.count,
                },
                "filespace": {
                    "dock": self.file_list.formats.filespace.dock.id(),
                    "hidetime": self.file_list.formats.filespace.hide_after_ms as f64 / 1000.0,
                    "openedfileHidetime": self.file_list.formats.filespace.openedfile_hide_ms as f64 / 1000.0,
                    "historyHidetime": self.file_list.formats.filespace.history_hide_ms as f64 / 1000.0,
                    "openedfileHeight": self.file_list.formats.filespace.openedfile_height,
                    "historyHeight": self.file_list.formats.filespace.history_height,
                    "width": self.file_list.width,
                    "margin": [self.file_list.formats.filespace.margin.top, self.file_list.formats.filespace.margin.right,
                               self.file_list.formats.filespace.margin.bottom, self.file_list.formats.filespace.margin.left],
                    "openedfile": row_margin_json(self.file_list.formats.filespace.openedfile),
                    "history": row_margin_json(self.file_list.formats.filespace.history),
                    "favourite": row_margin_json(self.file_list.formats.filespace.favourite),
                },
                "memory": {
                    "valid": self.file_list.formats.memory.valid,
                    "maxfile": self.file_list.formats.memory.maxfile,
                },
            },
            "error": self.file_list.error,
            "collapsed": self.file_list.collapsed,
            "activeTab": if self.history_panel.open { "history" } else { "files" },
            "operationRecords": self.file_list.operations.iter().map(|r| json!({
                "path": r.path, "steps": r.steps.len(),
            })).collect::<Vec<_>>(),
            "historyPanel": { "open": self.history_panel.open },
            "reloadHint": self.reload_watch.hint_json(now),
            // The status bar preview for the active workbook (hover only changes the live bar).
            "hint": hint.as_ref().map(|(name, dir, _)| json!({"name": name, "dir": dir})),
            "hintPath": hint.as_ref().and_then(|(_, _, path)| path.clone()),
        })
    }
}

/// `setting.yaml`'s row formats in `ui.fileList.settings`: the two templates, or the earlier
/// one-line template under `format`.
fn row_format_json(format: &file_memory::RowFormat) -> Json {
    match format {
        file_memory::RowFormat::Lines { name, dir } => json!({"name": name, "dir": dir}),
        file_memory::RowFormat::OneLine(template) => json!({"format": template}),
    }
}

/// `[top, right, bottom, left]` of a list row's margin.
fn row_margin_json(margin: file_memory::RowMargin) -> Json {
    json!([margin.top, margin.right, margin.bottom, margin.left])
}

/// Whether `s` is a lowercase 32-character hex MD5.
pub(crate) fn is_md5_hex(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The `md5` recorded inside a step JSON string, when it is a well-formed lowercase hex MD5.
fn step_md5(step: &str) -> Option<String> {
    let data = serde_json::from_str::<Json>(step).ok()?;
    let md5 = data.get("md5").and_then(Json::as_str)?;
    is_md5_hex(md5).then(|| md5.to_string())
}

/// The workbook state after chronological history step `step` (1-based). Undo entries keep the
/// state before their step, the current workbook is the state after `undo.len()` steps, and redo
/// entries hold the undone states newest first.
fn history_step_wb(d: &gridcraft_engine::DocState, step: usize) -> &gridcraft_engine::model::Workbook {
    let total = d.undo.len() + d.redo.len();
    if step < d.undo.len() {
        &d.undo[step].wb
    } else if step == d.undo.len() {
        &d.wb
    } else {
        &d.redo[total - step].wb
    }
}

/// Adds `md5` and, for the first step of a fresh record, `initial_md5` to a compact
/// `{"label": "...", "ops": [...]}` step key. A key that is not a JSON object is returned as is.
fn augment_operation_record(base: &str, md5: Option<&str>, initial_md5: Option<&str>) -> String {
    if md5.is_none() && initial_md5.is_none() {
        return base.to_string();
    }
    let Ok(mut data) = serde_json::from_str::<Json>(base) else { return base.to_string() };
    let Some(obj) = data.as_object_mut() else { return base.to_string() };
    if let Some(md5) = md5 {
        obj.insert("md5".into(), Json::String(md5.to_string()));
    }
    if let Some(initial) = initial_md5 {
        obj.insert("initial_md5".into(), Json::String(initial.to_string()));
    }
    data.to_string()
}

/// Opens the system file manager at `path`'s folder, selecting the file where the platform
/// supports it. Windows uses File Explorer's `/select,"path"` switch, macOS `open -R`, and other
/// Unix systems open the parent folder with `xdg-open`; the browser has no file manager.
fn reveal_in_file_manager(path: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt as _;
        // The /select, switch expects the quoted path, so pass the raw command line; explorer.exe
        // is a GUI program (no console appears) and can report a non-zero exit status on success,
        // so only a spawn failure counts as an error.
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{path}\""))
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("could not open File Explorer: {e}"))
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("could not open Finder: {e}"))
    }
    #[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
    {
        let dir = Path::new(path).parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("could not open the file manager: {e}"))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = path;
        Err("locating a file in the system file manager is not available in the browser".to_string())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", unix, target_arch = "wasm32")))]
    {
        let _ = path;
        Err("locating a file in the system file manager is not supported on this platform".to_string())
    }
}

/// Whether a file named in the operation records still exists. A path that cannot be checked
/// for a reason other than being absent (a disconnected network share, a permission problem) is
/// kept rather than silently losing its recorded history.
fn recorded_file_exists(path: &str) -> bool {
    match std::fs::metadata(Path::new(path)) {
        Ok(meta) => meta.is_file(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

/// The status bar's two pieces for a listed item: its formatted name and directory, trimmed of
/// the row's padding, plus the full path for the tooltip (none for an untitled workbook). Absent
/// when the row has no directory.
fn preview_of_entry(name: &str, dir: Option<&str>, path: Option<&str>) -> Preview {
    let name = name.trim().to_string();
    // The `dir` template's leading spaces are the configured indentation: keep them.
    let dir = dir.map(str::trim_end).filter(|dir| !dir.is_empty()).map(str::to_string);
    (name, dir, path.map(str::to_string))
}

/// A `#rrggbb` colour from `setting.yaml`'s favourite list as a painted colour.
fn configured_colour(rgb: Option<[u8; 3]>) -> Option<Color32> {
    rgb.map(|[r, g, b]| Color32::from_rgb(r, g, b))
}

/// Stable grouping: groups appear in the order of their first entry, and the entries of a group
/// keep their original relative order. This is what makes files of one directory adjacent without
/// losing the recent-first order the history (or document order the open list) arrived in.
fn group_by_directory<T>(entries: Vec<T>, key_of: impl Fn(&T) -> String) -> Vec<T> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<T>> = HashMap::new();
    for entry in entries {
        let key = key_of(&entry);
        if let Some(group) = groups.get_mut(&key) {
            group.push(entry);
        } else {
            order.push(key.clone());
            groups.insert(key, vec![entry]);
        }
    }
    order.into_iter().filter_map(|key| groups.remove(&key)).flatten().collect()
}

/// What a click in the pane asked for; applied after drawing so a command can re-layout safely.
enum Action {
    /// A history item's name: open it in the window it was clicked in.
    OpenInCurrent { path: String },
    /// A window-with-plus button: another window for this file.
    OpenInNewWindow { path: String },
    /// An open item's name: bring its existing window forward.
    ActivateOpen { doc: u64 },
    /// The close icon of an open item.
    CloseOpen { doc: u64 },
    /// The close icon of a history item.
    Forget { path: String },
    /// The star button of an item: star a file (append it to the favourites) or unstar it.
    ToggleFavourite { path: String },
    /// The Locate button: show the file's folder in the system file manager, selecting the file.
    Locate { path: String },
    /// A tab button in the right-hand rail: select the file area (tab1) or the operation
    /// history area (tab2); clicking the already active tab hides or shows the sidebar.
    Tab { history: bool },
    /// The collapse control in the file area header: hide the sidebar to its tab rail.
    Collapse,
}

/// What one row's pointer interaction reported.
struct RowClicks {
    label: bool,
    new_window: bool,
    close: bool,
    favourite: bool,
    locate: bool,
    hovered: bool,
    /// The whole item's rectangle, for the status bar's hover preview.
    rect: Rect,
}

/// Reads `setting.yaml` and `memory.yaml` again a few times a second while the file list is
/// attached, so an edited template, margin, favourite list, reload hint, display flag,
/// dock/hidetime, history or remembered width takes effect without a restart — also while the
/// pane is folded or the File tab is showing. The app wakes itself for the next look.
pub(crate) fn poll_config(app: &mut SheetApp, ui: &egui::Ui) {
    const CONFIG_POLL_MS: f64 = 400.0;
    let poll_now = crate::monotonic_ms();
    let elapsed = poll_now - app.file_list.config_checked_at;
    if elapsed >= CONFIG_POLL_MS {
        app.file_list.config_checked_at = poll_now;
        app.poll_file_config(ui);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(CONFIG_POLL_MS as u64));
    } else {
        let left = (CONFIG_POLL_MS - elapsed).ceil().max(1.0) as u64;
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(left));
    }
}

/// Draws the left pane. Does nothing when file memory is not attached (tests, embedding, web).
pub fn show(app: &mut SheetApp, ui: &mut Ui) {
    if !app.file_list.attached() {
        app.file_list.hint_name = None;
        app.file_list.hint_dir = None;
        app.file_list.hint_path = None;
        app.file_list.row_previews.clear();
        app.file_list.pane_rect = None;
        app.file_list.pointer_inside_at = None;
        app.file_list.collapse_hold = false;
        return;
    }
    // One tabbed sidebar on the side `dock` names: the file area (tab1: open files, favourites
    // and file history) or the operation history area (tab2). Both tabs have their own auto-hide
    // delay (`space.openedfile.hidetime` / `space.history.hidetime`); when it expires the whole
    // content hides and only the two tab buttons remain at the far right. Moving the pointer into
    // the tab rail (or clicking a tab button) shows the active tab again. A manual hide (collapse
    // button, active tab button or command) stays while the pointer rests in the rail and opens
    // when the pointer leaves and comes back.
    let space = app.file_list.formats.filespace;
    let history_active = app.history_panel.open;
    let hide_after_ms = if history_active { space.history_hide_ms } else { space.openedfile_hide_ms };
    let now = crate::monotonic_ms();
    let pointer_inside = ui.ctx().pointer_latest_pos().is_some_and(|pos| app.file_list.pane_rect.is_some_and(|rect| rect.contains(pos)));
    if !pointer_inside {
        app.file_list.collapse_hold = false;
    }
    if app.file_list.collapsed {
        if pointer_inside && !app.file_list.collapse_hold {
            app.file_list.collapsed = false;
            app.file_list.pointer_inside_at = Some(now);
        }
    } else if hide_after_ms == 0 {
        app.file_list.pointer_inside_at = None;
    } else if pointer_inside {
        app.file_list.pointer_inside_at = Some(now);
    } else {
        match app.file_list.pointer_inside_at {
            None => app.file_list.pointer_inside_at = Some(now),
            Some(since) if now - since >= hide_after_ms as f64 => {
                app.file_list.collapsed = true;
                app.file_list.collapse_hold = false;
                app.file_list.pointer_inside_at = None;
            }
            Some(since) => {
                // Wake the app at the deadline even when nothing else asks for a repaint.
                let left = (hide_after_ms as f64 - (now - since)).max(1.0);
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(left.ceil() as u64));
            }
        }
    }
    let collapsed = app.file_list.collapsed;
    let dock_right = space.dock == Dock::Right;
    let t = Tokens::get(ui.ctx());
    let mut actions: Vec<Action> = Vec::new();
    let mut rows: Vec<(Rect, Preview)> = Vec::new();
    let mut hovered: Option<Preview> = None;

    if collapsed {
        let panel = if dock_right {
            egui::Panel::right(("gridcraft_file_list_collapsed", true))
        } else {
            egui::Panel::left(("gridcraft_file_list_collapsed", false))
        };
        let response = panel
            .exact_size(RAIL_W)
            .frame(egui::Frame::NONE.fill(t.ribbon).inner_margin(egui::Margin::symmetric(6, 8)))
            .show(ui, |ui| {
                let rail = ui.available_rect_before_wrap();
                // Register the rail's area so the panel keeps its full height and width.
                ui.allocate_rect(rail, Sense::hover());
                tab_rail_at(app, ui, rail, history_active, true, &mut actions);
            });
        app.file_list.pane_rect = Some(response.response.rect);
    } else {
        let panel = if dock_right {
            egui::Panel::right(("gridcraft_file_list", true))
        } else {
            egui::Panel::left(("gridcraft_file_list", false))
        };
        let response = panel
            .resizable(true)
            .default_size(app.file_list.width)
            .frame(egui::Frame::NONE.fill(t.ribbon).inner_margin(egui::Margin::symmetric(10, 8)))
            .show(ui, |ui| {
                let inner = ui.available_rect_before_wrap();
                // Register the full inner area so the resizable panel keeps its remembered width
                // instead of shrinking to the widgets' minimum size.
                ui.allocate_rect(inner, Sense::hover());
                let rail = Rect::from_min_max(pos2(inner.right() - TAB_W, inner.top()), inner.max);
                let content = Rect::from_min_max(inner.min, pos2(rail.left() - TAB_RAIL_GAP, inner.bottom()));
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(content).layout(egui::Layout::top_down(Align::Min)),
                    |ui| {
                        if history_active {
                            crate::history_panel::show_content(app, ui);
                        } else {
                            file_area_content(app, ui, &mut actions, &mut rows, &mut hovered);
                        }
                    },
                );
                tab_rail_at(app, ui, rail, history_active, false, &mut actions);
            });
        app.file_list.pane_rect = Some(response.response.rect);
        // Remember the pane's width when it changes: a drag settles it, and the debounce below
        // writes it to memory.yaml (save_file_memory does too on exit). The collapsed rail does
        // not touch the remembered width.
        let drawn_width = response.response.rect.width();
        if (drawn_width - app.file_list.width).abs() > 0.5 {
            app.file_list.width = drawn_width;
            app.file_list.width_changed_at = Some(crate::monotonic_ms());
        }
    }
    app.file_list.row_previews = rows;

    let now = crate::monotonic_ms();
    for action in actions {
        match action {
            Action::Tab { history } => {
                let was_collapsed = app.file_list.collapsed;
                let same = history == app.history_panel.open;
                if same {
                    if was_collapsed {
                        // Clicking the active tab while hidden shows it again.
                        app.file_list.collapsed = false;
                        app.file_list.collapse_hold = false;
                        app.file_list.pointer_inside_at = Some(now);
                    } else {
                        // Clicking the active tab hides the content, leaving the two tab buttons.
                        app.file_list.collapsed = true;
                        app.file_list.collapse_hold = true;
                        app.file_list.pointer_inside_at = None;
                    }
                } else {
                    app.history_panel.open = history;
                    if !history {
                        app.history_panel.search.clear();
                    }
                    app.file_list.collapsed = false;
                    app.file_list.collapse_hold = false;
                    app.file_list.pointer_inside_at = Some(now);
                }
            }
            Action::Collapse => {
                app.file_list.collapsed = true;
                app.file_list.collapse_hold = true;
                app.file_list.pointer_inside_at = None;
            }
            Action::OpenInCurrent { path } => {
                if let Err(e) = app.file_list_open_in_current(&path) {
                    app.alert(e);
                }
            }
            Action::ActivateOpen { doc } => {
                if let Err(e) = app.file_list_activate(doc) {
                    app.alert(e);
                }
            }
            Action::OpenInNewWindow { path } => {
                if let Err(e) = app.file_list_open_in_new_window(&path) {
                    app.alert(e);
                }
            }
            Action::CloseOpen { doc } => {
                if let Err(e) = app.file_list_close_document(doc) {
                    app.alert(e);
                }
            }
            Action::Forget { path } => {
                app.file_list_forget(&path);
            }
            Action::ToggleFavourite { path } => {
                let command = if app.file_list_is_favourite(&path) { "ui.fileList.unfavourite" } else { "ui.fileList.favourite" };
                if let Err(e) = app.run(command, json!({"path": path})) {
                    app.alert(e);
                }
            }
            Action::Locate { path } => {
                if let Err(e) = app.file_list_locate(Some(&path)) {
                    app.alert(e);
                }
            }
        }
    }
    app.sync_file_memory();
    // Write the remembered width once it has stopped changing (mid-drag frames do not each write
    // the file), waking the app at the deadline.
    if let Some(changed_at) = app.file_list.width_changed_at {
        const WIDTH_SAVE_DELAY_MS: f64 = 400.0;
        let now = crate::monotonic_ms();
        if now - changed_at >= WIDTH_SAVE_DELAY_MS {
            app.file_list.width_changed_at = None;
            if let Err(e) = app.persist_file_memory() {
                app.file_list.error = Some(e);
            }
        } else {
            let left = (WIDTH_SAVE_DELAY_MS - (now - changed_at)).max(1.0);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(left.ceil() as u64));
        }
    }
    // The active file is the fallback preview of the status bar; a hovered file row overrides it.
    let preview = hovered.or_else(|| {
        app.file_open_entries().iter().find(|e| e.active).map(|e| preview_of_entry(&e.name, e.dir.as_deref(), e.path.as_deref()))
    });
    app.file_list.hint_name = preview.as_ref().map(|(name, _, _)| name.clone());
    app.file_list.hint_dir = preview.as_ref().and_then(|(_, dir, _)| dir.clone());
    app.file_list.hint_path = preview.and_then(|(_, _, path)| path);
}

/// Draws the two vertical tab buttons at `rail`: file area (tab1) above operation history
/// (tab2). Each button's height comes from `display.space.openedfile.height` /
/// `display.space.history.height`; clicking a tab selects it and clicking the active tab toggles
/// the sidebar.
fn tab_rail_at(app: &mut SheetApp, ui: &mut Ui, rail: Rect, history_active: bool, collapsed: bool, actions: &mut Vec<Action>) {
    let lang = app.ui.language;
    let dark = ui.visuals().dark_mode;
    let space = app.file_list.formats.filespace;
    let files_tip = lang.tr(if !history_active && !collapsed { "Hide file area" } else { "Show file area" });
    let history_tip = lang.tr(if history_active && !collapsed { "Hide operation history" } else { "Show operation history" });
    let files_rect = Rect::from_min_size(rail.min, vec2(TAB_W, space.openedfile_height as f32));
    let history_rect = Rect::from_min_size(pos2(rail.left(), files_rect.bottom() + TAB_GAP), vec2(TAB_W, space.history_height as f32));
    let name = lang.tr("File area");
    if tab_button(ui, files_rect, ui.make_persistent_id("gridcraft_tab_files"), !history_active, name, files_tip, Icon::Folder, dark) {
        actions.push(Action::Tab { history: false });
    }
    let name = lang.tr("Operation history");
    if tab_button(ui, history_rect, ui.make_persistent_id("gridcraft_tab_history"), history_active, name, history_tip, Icon::Clock, dark) {
        actions.push(Action::Tab { history: true });
    }
}

/// One vertical tab button of the right rail: a folder (file area) or clock (operation history)
/// icon and the rotated label, centred as a group vertically and horizontally inside the button,
/// highlighted while its tab is active. The button's height is configured per tab in setting.yaml.
#[allow(clippy::too_many_arguments)]
fn tab_button(ui: &mut Ui, rect: Rect, id: egui::Id, selected: bool, name: &str, tip: &str, icon: Icon, dark: bool) -> bool {
    let t = Tokens::get(ui.ctx());
    let resp = ui.interact(rect, id, Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    let bg = if selected {
        t.accent.gamma_multiply(if dark { 0.30 } else { 0.16 })
    } else if hot {
        t.hover
    } else {
        t.ribbon_border.gamma_multiply(0.35)
    };
    let corner = egui::CornerRadius::same(5);
    ui.painter().rect_filled(rect, corner, bg);
    if selected {
        ui.painter().rect_stroke(rect.shrink(0.5), corner, Stroke::new(1.0, t.accent), StrokeKind::Inside);
    } else if resp.has_focus() {
        ui.painter().rect_stroke(rect.shrink(0.5), corner, Stroke::new(1.5, t.accent), StrokeKind::Inside);
    }
    let color = if selected { t.accent } else if hot { t.text } else { t.text_dim };
    let galley = ui.painter().layout_no_wrap(name.to_string(), theme::ui_bold(11.0), color);
    // Icon and rotated label are centred as one group vertically; the label's unrotated width
    // becomes its vertical extent once rotated. `with_angle_and_anchor` keeps the chosen anchor
    // of the unrotated text at `pos + anchor`, so `pos` is the anchor's desired visual point
    // minus the anchor offset in the galley: this puts the rotated label exactly at the button's
    // horizontal centre instead of overflowing to its right.
    let icon_size = 14.0;
    let gap = 4.0;
    let text_len = galley.size().x;
    let total = icon_size + gap + text_len;
    let start_y = rect.top() + ((rect.height() - total) * 0.5).max(3.0);
    icons::paint(
        ui.painter(),
        Rect::from_center_size(pos2(rect.center().x, start_y + icon_size * 0.5), vec2(icon_size, icon_size)),
        icon,
        color,
    );
    let text_center = pos2(rect.center().x, start_y + icon_size + gap + text_len * 0.5);
    let anchor = Align2::CENTER_CENTER.pos_in_rect(&galley.rect);
    let shape = egui::epaint::TextShape::new(text_center - anchor.to_vec2(), galley, color)
        .with_angle_and_anchor(-std::f32::consts::FRAC_PI_2, Align2::CENTER_CENTER);
    ui.painter().add(shape);
    if hot {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name));
    resp.on_hover_text(tip).clicked()
}

/// Draws the file area tab (tab1): the header with the collapse control, then Open files, file
/// History and Favourite. All three lists use the file area's margin
/// (`space.openedfile.margin`); favourite rows may override it with `space.favourite.margin`.
fn file_area_content(
    app: &mut SheetApp,
    ui: &mut Ui,
    actions: &mut Vec<Action>,
    rows: &mut Vec<(Rect, Preview)>,
    hovered: &mut Option<Preview>,
) {
    let t = Tokens::get(ui.ctx());
    let lang = app.ui.language;
    let error = app.file_list.error.clone();
    let open_entries = app.file_open_entries();
    let history_entries = app.file_history_entries();
    let favourite_entries = app.file_favourite_entries();
    let space = app.file_list.formats.filespace;
    let open_margin = space.openedfile;
    let fav_margin = space.favourite;
    let favourite_keys: HashSet<String> = favourite_entries.iter().map(|e| app.key_of(&e.path)).collect();

    ui.horizontal(|ui| {
        ui.label(RichText::new(lang.tr("Files")).font(theme::ui_bold(13.0)).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            let tip = lang.tr("Collapse file list");
            if chevron_button(ui, "«", tip, tip).clicked() {
                actions.push(Action::Collapse);
            }
        });
    });
    ui.add_space(2.0);
    egui::ScrollArea::vertical().id_salt("gridcraft_file_list_scroll").auto_shrink([false, false]).show(ui, |ui| {
        if let Some(error) = &error {
            ui.add(egui::Label::new(RichText::new(error).font(theme::ui_font(11.5)).color(t.danger)).wrap());
            ui.add_space(4.0);
        }
        section_heading(ui, lang.tr("Open files"));
        if open_entries.is_empty() {
            empty_note(ui, lang.tr("No open files"));
        }
        for e in &open_entries {
            let key = e.path.as_deref().map(|p| app.key_of(p)).unwrap_or_else(|| format!("\u{0}untitled-{}", e.doc));
            let path = e.path.as_deref().unwrap_or("");
            let new_tip = lang.tr_fill("Open {file} in a new window", &[("file", &e.name)]);
            let close_tip = lang.tr_fill("Close {file}", &[("file", &e.name)]);
            // A workbook without a file yet has nothing to pin.
            let favourited = e.path.as_deref().is_some_and(|p| favourite_keys.contains(&app.key_of(p)));
            let fav_tip = e.path.as_ref().map(|_| {
                if favourited {
                    lang.tr_fill("Remove {file} from favourites", &[("file", &e.name)])
                } else {
                    lang.tr_fill("Add {file} to favourites", &[("file", &e.name)])
                }
            });
            let locate_tip = (!path.is_empty()).then(|| lang.tr_fill("Show {file} in File Explorer", &[("file", &e.name)]));
            let preview = preview_of_entry(&e.name, e.dir.as_deref(), e.path.as_deref());
            let clicks = file_row(
                ui,
                "open",
                &key,
                &e.name,
                e.dir.as_deref(),
                path,
                &e.label,
                e.active,
                &new_tip,
                Some(&close_tip),
                fav_tip.as_deref(),
                locate_tip.as_deref(),
                favourited,
                ui.available_width(),
                open_margin,
                None,
                None,
            );
            rows.push((clicks.rect, preview.clone()));
            if clicks.hovered {
                *hovered = Some(preview);
            }
            if clicks.locate {
                if let Some(path) = &e.path {
                    actions.push(Action::Locate { path: path.clone() });
                }
            } else if clicks.close {
                actions.push(Action::CloseOpen { doc: e.doc });
            } else if clicks.new_window {
                if let Some(path) = &e.path {
                    actions.push(Action::OpenInNewWindow { path: path.clone() });
                }
            } else if clicks.favourite {
                if let Some(path) = &e.path {
                    actions.push(Action::ToggleFavourite { path: path.clone() });
                }
            } else if clicks.label {
                actions.push(Action::ActivateOpen { doc: e.doc });
            }
        }

        section_divider(ui, t.ribbon_border);
        section_heading(ui, lang.tr("History"));
        if history_entries.is_empty() {
            empty_note(ui, lang.tr("No file history yet."));
        }
        for e in &history_entries {
            let key = app.key_of(&e.path);
            let new_tip = lang.tr_fill("Open {file} in a new window", &[("file", &e.name)]);
            let close_tip = lang.tr_fill("Remove {file} from history", &[("file", &e.name)]);
            let favourited = favourite_keys.contains(&app.key_of(&e.path));
            let fav_tip = if favourited {
                lang.tr_fill("Remove {file} from favourites", &[("file", &e.name)])
            } else {
                lang.tr_fill("Add {file} to favourites", &[("file", &e.name)])
            };
            let locate_tip = lang.tr_fill("Show {file} in File Explorer", &[("file", &e.name)]);
            let preview = preview_of_entry(&e.name, e.dir.as_deref(), Some(&e.path));
            let clicks = file_row(
                ui,
                "history",
                &key,
                &e.name,
                e.dir.as_deref(),
                &e.path,
                &e.label,
                false,
                &new_tip,
                Some(&close_tip),
                Some(&fav_tip),
                Some(&locate_tip),
                favourited,
                ui.available_width(),
                open_margin,
                None,
                None,
            );
            rows.push((clicks.rect, preview.clone()));
            if clicks.hovered {
                *hovered = Some(preview);
            }
            if clicks.locate {
                actions.push(Action::Locate { path: e.path.clone() });
            } else if clicks.close {
                actions.push(Action::Forget { path: e.path.clone() });
            } else if clicks.new_window {
                actions.push(Action::OpenInNewWindow { path: e.path.clone() });
            } else if clicks.favourite {
                actions.push(Action::ToggleFavourite { path: e.path.clone() });
            } else if clicks.label {
                actions.push(Action::OpenInCurrent { path: e.path.clone() });
            }
        }

        // Favourites sit at the very bottom, after the whole history section (not mixed into it
        // or adjacent to the open rows).
        section_divider(ui, t.ribbon_border);
        section_heading(ui, lang.tr("Favourite"));
        if favourite_entries.is_empty() {
            empty_note(ui, lang.tr("No favourite files yet."));
        }
        for e in &favourite_entries {
            let key = app.key_of(&e.path);
            let new_tip = lang.tr_fill("Open {file} in a new window", &[("file", &e.name)]);
            // Files pinned by setting.yaml's favourite.list carry no unstar button: they are
            // removed by editing that list, not by memory.yaml.
            let fav_tip = (!e.from_config).then(|| lang.tr_fill("Remove {file} from favourites", &[("file", &e.name)]));
            let locate_tip = lang.tr_fill("Show {file} in File Explorer", &[("file", &e.name)]);
            let preview = preview_of_entry(&e.name, e.dir.as_deref(), Some(&e.path));
            let clicks = file_row(
                ui,
                "favourite",
                &key,
                &e.name,
                e.dir.as_deref(),
                &e.path,
                &e.label,
                false,
                &new_tip,
                None,
                fav_tip.as_deref(),
                Some(&locate_tip),
                true,
                ui.available_width(),
                fav_margin,
                configured_colour(e.font_color),
                configured_colour(e.back_color),
            );
            rows.push((clicks.rect, preview.clone()));
            if clicks.hovered {
                *hovered = Some(preview);
            }
            if clicks.locate {
                actions.push(Action::Locate { path: e.path.clone() });
            } else if clicks.new_window {
                actions.push(Action::OpenInNewWindow { path: e.path.clone() });
            } else if clicks.favourite {
                actions.push(Action::ToggleFavourite { path: e.path.clone() });
            } else if clicks.label {
                actions.push(Action::OpenInCurrent { path: e.path.clone() });
            }
        }
    });
}

fn section_heading(ui: &mut Ui, text: &str) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(4.0);
    ui.label(RichText::new(text).font(theme::ui_bold(11.0)).color(t.text_dim));
    ui.add_space(2.0);
}

/// A small focusable chevron button for folding the file list, with its own translated name and
/// tooltip; the arrow is decorative, so it does not become the accessible name.
fn chevron_button(ui: &mut Ui, glyph: &str, name: &str, tip: &str) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, t.hover);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.0), 4.0, Stroke::new(2.0, t.accent), StrokeKind::Inside);
    }
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, theme::ui_font(15.0), t.text_dim);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    resp.on_hover_text(tip)
}

fn empty_note(ui: &mut Ui, text: &str) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(2.0);
    ui.add(egui::Label::new(RichText::new(text).font(theme::ui_font(11.5)).italics().color(t.text_dim)).wrap());
    ui.add_space(2.0);
}

fn section_divider(ui: &mut Ui, color: Color32) {
    ui.add_space(8.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, color);
    ui.add_space(4.0);
}

/// The small icon painted by one of a file row's buttons.
#[derive(Clone, Copy)]
enum RowGlyph {
    Close,
    Star { favourited: bool },
    NewWindow,
    Locate,
}

/// Hit rectangles of one file row, left to right: the file name/path area, then the optional
/// Close/Remove button, favourite star, New window button and Locate button at the right edge.
struct RowButtons {
    label: Rect,
    close: Option<Rect>,
    fav: Option<Rect>,
    new: Rect,
    locate: Option<Rect>,
}

fn row_button_rects(rect: Rect, close: bool, fav: bool, locate: bool) -> RowButtons {
    let locate_rect = locate.then(|| Rect::from_min_size(pos2(rect.right() - BTN - 2.0, rect.center().y - BTN / 2.0), vec2(BTN, BTN)));
    let new_rect = match locate_rect {
        Some(l) => Rect::from_min_size(pos2(l.left() - BTN - BTN_GAP, l.top()), vec2(BTN, BTN)),
        None => Rect::from_min_size(pos2(rect.right() - BTN - 2.0, rect.center().y - BTN / 2.0), vec2(BTN, BTN)),
    };
    let fav_rect = fav.then(|| Rect::from_min_size(pos2(new_rect.left() - BTN - BTN_GAP, new_rect.top()), vec2(BTN, BTN)));
    let close_rect = close.then(|| {
        let after = fav_rect.map(|r| r.left()).unwrap_or(new_rect.left());
        Rect::from_min_size(pos2(after - BTN - BTN_GAP, new_rect.top()), vec2(BTN, BTN))
    });
    let buttons_left = close_rect.map(|r| r.left()).or_else(|| fav_rect.map(|r| r.left())).unwrap_or(new_rect.left());
    let label = Rect::from_min_max(rect.min, pos2(buttons_left - 4.0, rect.bottom()));
    RowButtons { label, close: close_rect, fav: fav_rect, new: new_rect, locate: locate_rect }
}

/// One item, two lines of the same control: the file name on top and the directory in gray below
/// it. After the name come small icon buttons: Close/Remove (when the kind has one), the star
/// (favourite), the window-with-plus (new window) and Locate at the right edge. Returns what the
/// pointer did.
#[allow(clippy::too_many_arguments)]
fn file_row(
    ui: &mut Ui,
    kind: &'static str,
    key: &str,
    name: &str,
    dir: Option<&str>,
    path: &str,
    accessible: &str,
    active: bool,
    new_tip: &str,
    close_tip: Option<&str>,
    fav_tip: Option<&str>,
    locate_tip: Option<&str>,
    favourited: bool,
    width: f32,
    margin: file_memory::RowMargin,
    font_color: Option<Color32>,
    back_color: Option<Color32>,
) -> RowClicks {
    let t = Tokens::get(ui.ctx());
    // The configured per-item margin is the gap around the item's painted/hit area: the row
    // grows by its vertical part and the item is inset by its horizontal part.
    let (outer, _) = ui.allocate_exact_size(vec2(width, ROW_H + margin.top as f32 + margin.bottom as f32), Sense::hover());
    let rect = Rect::from_min_max(
        pos2(outer.left() + margin.left as f32, outer.top() + margin.top as f32),
        pos2(outer.right() - margin.right as f32, outer.bottom() - margin.bottom as f32),
    );
    let RowButtons { label: label_rect, close: close_rect, fav: fav_rect, new: new_rect, locate: locate_rect } =
        row_button_rects(rect, close_tip.is_some(), fav_tip.is_some(), locate_tip.is_some());

    let label_resp = ui.interact(label_rect, ui.make_persistent_id(("gridcraft_file_list_row", kind, key)), Sense::click());
    // An untitled workbook has no path: no tooltip rather than an empty one.
    let label_resp = if path.is_empty() { label_resp } else { label_resp.on_hover_text(path) };
    let close_resp = close_tip
        .zip(close_rect)
        .map(|(tip, r)| ui.interact(r, ui.make_persistent_id(("gridcraft_file_list_close", kind, key)), Sense::click()).on_hover_text(tip));
    let fav_resp = fav_tip
        .zip(fav_rect)
        .map(|(tip, r)| ui.interact(r, ui.make_persistent_id(("gridcraft_file_list_fav", kind, key)), Sense::click()).on_hover_text(tip));
    let new_resp = ui.interact(new_rect, ui.make_persistent_id(("gridcraft_file_list_new", kind, key)), Sense::click()).on_hover_text(new_tip);
    let locate_resp = locate_tip
        .zip(locate_rect)
        .map(|(tip, r)| ui.interact(r, ui.make_persistent_id(("gridcraft_file_list_locate", kind, key)), Sense::click()).on_hover_text(tip));
    let hovered = label_resp.hovered()
        || new_resp.hovered()
        || close_resp.as_ref().is_some_and(|r| r.hovered())
        || fav_resp.as_ref().is_some_and(|r| r.hovered())
        || locate_resp.as_ref().is_some_and(|r| r.hovered());

    let p = ui.painter();
    let name_color = font_color.unwrap_or(t.text);
    let dim_color = font_color.unwrap_or(t.text_dim);
    let hot_color = if back_color.is_some() { font_color.unwrap_or(t.accent) } else { t.accent };
    if let Some(bg) = back_color {
        // A favourite row styled by setting.yaml: its configured background and font colour, with
        // the active marker (left accent bar) or a hover/focus outline on top.
        p.rect_filled(rect, 4.0, bg);
        if active {
            p.rect_filled(Rect::from_min_size(rect.min, vec2(2.0, rect.height())), 0.0, t.accent);
        } else if hovered {
            p.rect_stroke(rect.shrink(0.5), 4.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
        }
    } else if active {
        p.rect_filled(rect, 4.0, t.pressed);
        p.rect_filled(Rect::from_min_size(rect.min, vec2(2.0, rect.height())), 0.0, t.accent);
    } else if hovered {
        p.rect_filled(rect, 4.0, t.hover);
    }

    // Two lines of one item: the file name, then the directory indented under it in gray.
    let label_left = label_rect.left() + PAD_X;
    let label_w = (label_rect.width() - PAD_X * 2.0).max(0.0);
    let name_font = if active { theme::ui_bold(12.5) } else { theme::ui_font(12.5) };
    let mut name_job = egui::text::LayoutJob::simple_singleline(name.to_string(), name_font, name_color);
    name_job.wrap = egui::text::TextWrapping::truncate_at_width(label_w);
    let name_galley = p.layout_job(name_job);
    let dir_font = theme::ui_font(11.5);
    let dir_galley = dir.map(|dir| {
        let mut job = egui::text::LayoutJob::simple_singleline(dir.to_string(), dir_font, dim_color);
        job.wrap = egui::text::TextWrapping::truncate_at_width((label_w - DIR_INDENT).max(0.0));
        p.layout_job(job)
    });
    let name_h = name_galley.size().y;
    let gap = 1.0;
    let total = match &dir_galley {
        Some(d) => name_h + gap + d.size().y,
        None => name_h,
    };
    let top = rect.center().y - total / 2.0;
    let clip = p.with_clip_rect(label_rect);
    clip.galley(pos2(label_left, top), name_galley, name_color);
    if let Some(d) = dir_galley {
        clip.galley(pos2(label_left + DIR_INDENT, top + name_h + gap), d, dim_color);
    }

    // Icon buttons after the name, left to right: optional Close/Remove, optional favourite star,
    // New window, optional Locate. They share the row's centre line, hover/pressed painting, focus
    // ring and accessible name.
    let icons = [
        close_rect
            .zip(close_resp.as_ref())
            .map(|(rect, resp)| (rect, resp, close_tip.unwrap_or(""), RowGlyph::Close)),
        fav_rect
            .zip(fav_resp.as_ref())
            .map(|(rect, resp)| (rect, resp, fav_tip.unwrap_or(""), RowGlyph::Star { favourited })),
        Some((new_rect, &new_resp, new_tip, RowGlyph::NewWindow)),
        locate_rect
            .zip(locate_resp.as_ref())
            .map(|(rect, resp)| (rect, resp, locate_tip.unwrap_or(""), RowGlyph::Locate)),
    ];
    for (rect, resp, tip, glyph) in icons.into_iter().flatten() {
        if resp.is_pointer_button_down_on() {
            p.rect_filled(rect, 4.0, t.pressed);
        } else if resp.hovered() {
            let hover = if matches!(glyph, RowGlyph::Close) { t.danger.gamma_multiply(0.18) } else { t.hover };
            p.rect_filled(rect, 4.0, hover);
        }
        let color = if resp.hovered() || resp.has_focus() {
            if matches!(glyph, RowGlyph::Close) { t.danger } else { hot_color }
        } else if active {
            name_color
        } else {
            dim_color
        };
        match glyph {
            RowGlyph::Close => icons::paint(p, Rect::from_center_size(rect.center(), vec2(13.0, 13.0)), Icon::Close, color),
            RowGlyph::Star { favourited } => {
                icons::paint_star(p, Rect::from_center_size(rect.center(), vec2(14.0, 14.0)), color, favourited)
            }
            RowGlyph::NewWindow => icons::paint(p, Rect::from_center_size(rect.center(), vec2(15.0, 15.0)), Icon::NewWindow, color),
            RowGlyph::Locate => icons::paint(p, Rect::from_center_size(rect.center(), vec2(15.0, 15.0)), Icon::OpenFolder, color),
        }
        if resp.has_focus() {
            p.rect_stroke(rect.shrink(1.0), 4.0, Stroke::new(2.0, t.accent), StrokeKind::Inside);
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
    }

    if label_resp.has_focus() {
        ui.painter().rect_stroke(label_rect.shrink(1.0), 4.0, Stroke::new(2.0, t.accent), StrokeKind::Inside);
    }
    label_resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, accessible));
    if label_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    RowClicks {
        label: label_resp.clicked(),
        new_window: new_resp.clicked(),
        close: close_resp.as_ref().is_some_and(|r| r.clicked()),
        favourite: fav_resp.as_ref().is_some_and(|r| r.clicked()),
        locate: locate_resp.as_ref().is_some_and(|r| r.clicked()),
        hovered,
        rect: outer,
    }
}
