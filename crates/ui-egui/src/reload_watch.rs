//! Watches open workbooks whose file was saved by another program (typically Excel).
//!
//! When an open workbook has no unsaved changes and its file on disk changed, the workbook is
//! reloaded from disk (`file.reload`) and the status bar shows a green "Reloaded <file>" hint that
//! blinks `reload-hint: [on, off, count]` times. A workbook with unsaved changes is never
//! reloaded: its edits stay, and the external change waits until the workbook is clean again (or
//! the person saves, which replaces the file and is recognized as this app's own save).
//!
//! A changed file is reloaded only after the same new stamp (size + modified time) was seen on
//! two consecutive polls, so a file still being written by Excel is not read half-way; a failed
//! reload (for example the file is locked for a moment) is retried after a short delay.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{Value as Json, json};

use crate::SheetApp;

/// How often the open files are looked at, in milliseconds. A repaint is requested at this pace
/// while any workbook has a file, so the watch also works while the window is idle.
pub const POLL_MS: f64 = 250.0;
/// Wait this long before retrying a reload that failed (file busy or locked).
const RETRY_MS: f64 = 1000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

fn stamp_of(path: &str) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some(Stamp { len: meta.len(), modified: meta.modified().ok() })
}

#[derive(Clone, Debug)]
struct Watched {
    path: String,
    stamp: Stamp,
    /// `Arc::as_ptr` of the document's saved snapshot: when it changes (our own save, reload,
    /// undo back to the saved state), the file stamp is taken as current instead of external.
    saved: usize,
}

#[derive(Clone, Debug)]
struct Pending {
    stamp: Stamp,
}

/// One blinking "Reloaded <file>" hint.
#[derive(Clone, Debug)]
struct HintState {
    file: String,
    started: f64,
    on_ms: u64,
    off_ms: u64,
    count: u32,
}

impl HintState {
    fn cycle(&self) -> f64 {
        (self.on_ms + self.off_ms).max(1) as f64
    }
    fn total(&self) -> f64 {
        self.cycle() * f64::from(self.count)
    }
    fn active(&self, now: f64) -> bool {
        self.count > 0 && now - self.started < self.total()
    }
    fn visible(&self, now: f64) -> bool {
        let elapsed = now - self.started;
        elapsed >= 0.0 && self.active(now) && (elapsed % self.cycle()) < self.on_ms as f64
    }
    /// Milliseconds until the hint's next on/off phase, while it runs.
    fn next_change_ms(&self, now: f64) -> Option<u64> {
        if !self.active(now) {
            return None;
        }
        let elapsed = (now - self.started).max(0.0);
        let phase = elapsed % self.cycle();
        let remain = if phase < self.on_ms as f64 { self.on_ms as f64 - phase } else { self.cycle() - phase };
        Some(remain.ceil().max(1.0) as u64)
    }
}

/// The external-change watch and the reload hint's blink state.
#[derive(Default)]
pub struct ReloadWatch {
    last_check: f64,
    watched: HashMap<u64, Watched>,
    pending: HashMap<u64, Pending>,
    failed: HashMap<u64, (Stamp, f64)>,
    hint: Option<HintState>,
}

impl ReloadWatch {
    /// The file whose reload hint is in its visible phase right now, if any.
    pub fn hint_visible(&self, now: f64) -> Option<&str> {
        self.hint.as_ref().filter(|h| h.visible(now)).map(|h| h.file.as_str())
    }

    /// `ui.fileList`'s `reloadHint` object: the file and whether the hint is active/visible now.
    pub fn hint_json(&self, now: f64) -> Option<Json> {
        let h = self.hint.as_ref()?;
        Some(json!({"file": h.file, "active": h.active(now), "visible": h.visible(now)}))
    }

    /// Whether a reload hint is running (visible or in its off phase).
    pub fn hint_running(&self, now: f64) -> bool {
        self.hint.as_ref().is_some_and(|h| h.active(now))
    }

    /// Asks egui to repaint at the hint's next blink boundary, so the blink does not depend on
    /// other activity in the window.
    pub fn schedule_repaint(&self, ctx: &egui::Context, now: f64) {
        if let Some(ms) = self.hint.as_ref().and_then(|h| h.next_change_ms(now)) {
            ctx.request_repaint_after(Duration::from_millis(ms));
        }
    }

    /// Pretends the poll interval elapsed (tests, and a manual "check now").
    pub fn force_check(&mut self) {
        self.last_check = 0.0;
    }

    /// Looks at the open files, reloads clean ones whose file changed, and runs the hint's
    /// blink. Called from [`poll`], which runs once per frame from `SheetApp::logic`.
    fn poll_inner(&mut self, app: &mut SheetApp, ctx: &egui::Context) {
        let now = crate::monotonic_ms();
        if self.hint.as_ref().is_some_and(|h| !h.active(now)) {
            self.hint = None;
        }
        self.schedule_repaint(ctx, now);
        if !app.file_list.attached() {
            return;
        }
        let has_paths = app.session.documents().iter().any(|d| d.path.is_some());
        if !has_paths {
            self.watched.clear();
            self.pending.clear();
            self.failed.clear();
            return;
        }
        if now - self.last_check < POLL_MS {
            ctx.request_repaint_after(Duration::from_millis((POLL_MS - (now - self.last_check)).ceil().max(1.0) as u64));
            return;
        }
        self.last_check = now;
        // Snapshot what the documents look like now, then work without borrowing the session.
        let docs: Vec<(u64, String, usize, bool)> = app
            .session
            .documents()
            .iter()
            .filter_map(|d| {
                d.path
                    .clone()
                    .map(|path| (d.uid, path, Arc::as_ptr(&d.saved) as usize, d.is_dirty()))
            })
            .collect();
        let live = |uid: u64| docs.iter().any(|(id, ..)| *id == uid);
        self.watched.retain(|uid, _| live(*uid));
        self.pending.retain(|uid, _| live(*uid));
        self.failed.retain(|uid, _| live(*uid));

        let mut start_hint: Option<String> = None;
        for (uid, path, saved, dirty) in docs {
            let Some(stamp) = stamp_of(&path) else { continue };
            let entry = self.watched.get(&uid).cloned();
            match entry {
                None => {
                    self.watched.insert(uid, Watched { path, stamp, saved });
                    self.pending.remove(&uid);
                    self.failed.remove(&uid);
                }
                Some(w) if w.path != path => {
                    self.watched.insert(uid, Watched { path, stamp, saved });
                    self.pending.remove(&uid);
                    self.failed.remove(&uid);
                }
                Some(w) if w.saved != saved => {
                    // This app saved, reloaded or returned to the saved state: the stamp on disk
                    // is what the document now reflects, not an external change.
                    self.watched.insert(uid, Watched { path, stamp, saved });
                    self.pending.remove(&uid);
                    self.failed.remove(&uid);
                }
                Some(_) if dirty => {
                    // Unsaved edits here: never replace them. The changed stamp stays recorded,
                    // so the reload happens if and when the document is clean again.
                    self.pending.remove(&uid);
                }
                Some(w) if w.stamp == stamp => {
                    self.pending.remove(&uid);
                    self.failed.remove(&uid);
                }
                Some(_) => {
                    // The file changed on disk while the document is clean.
                    if let Some((bad, at)) = self.failed.get(&uid)
                        && *bad == stamp
                        && now - at < RETRY_MS
                    {
                        continue;
                    }
                    let stable = self.pending.get(&uid).is_some_and(|p| p.stamp == stamp);
                    if !stable {
                        // First sighting of this stamp: wait for the next poll to confirm the
                        // writer finished before reading the file.
                        self.pending.insert(uid, Pending { stamp });
                        continue;
                    }
                    self.pending.remove(&uid);
                    match app.session.run("file.reload", json!({"doc": uid})) {
                        Ok(_) => {
                            app.after_engine();
                            let file = app
                                .session
                                .documents()
                                .iter()
                                .find(|d| d.uid == uid)
                                .map_or_else(|| path.clone(), |d| d.display_title());
                            let new_stamp = stamp_of(&path).unwrap_or(stamp);
                            let new_saved = app
                                .session
                                .documents()
                                .iter()
                                .find(|d| d.uid == uid)
                                .map_or(saved, |d| Arc::as_ptr(&d.saved) as usize);
                            self.watched.insert(uid, Watched { path: path.clone(), stamp: new_stamp, saved: new_saved });
                            self.failed.remove(&uid);
                            let hint = app.file_list.formats().reload_hint;
                            if hint.count > 0 {
                                start_hint = Some(file);
                            }
                        }
                        Err(e) => {
                            log::warn!("reload {path}: {e}");
                            self.failed.insert(uid, (stamp, now));
                        }
                    }
                }
            }
        }
        if let Some(file) = start_hint {
            let hint = app.file_list.formats().reload_hint;
            self.hint = Some(HintState {
                file,
                started: crate::monotonic_ms(),
                on_ms: hint.on_ms,
                off_ms: hint.off_ms,
                count: hint.count,
            });
            ctx.request_repaint();
            self.schedule_repaint(ctx, crate::monotonic_ms());
        }
        // Keep waking up while any workbook has a file to watch.
        let due = (POLL_MS - (crate::monotonic_ms() - self.last_check)).ceil().max(1.0) as u64;
        ctx.request_repaint_after(Duration::from_millis(due.min(POLL_MS as u64)));
    }
}

/// Polls the open files for external changes (and runs the reload hint's blink). Called once per
/// frame from `SheetApp::logic`, so it also runs on frames where no cell is repainted.
pub fn poll(app: &mut SheetApp, ctx: &egui::Context) {
    let mut watch = std::mem::take(&mut app.reload_watch);
    watch.poll_inner(app, ctx);
    app.reload_watch = watch;
}
