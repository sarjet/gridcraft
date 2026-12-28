//! `file.reload`: read a workbook again from the file it was opened from.
//!
//! The desktop app calls this when the file changed on disk while GridCraft has no unsaved
//! changes. It replaces the workbook inside the same [`DocState`], so the window, active sheet,
//! selection and sheet identities stay where the person left them, and makes the reloaded content
//! the new saved baseline: undo and redo start empty.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Value as Json, json};

use super::super::{bad, bool_param, str_param};
use crate::{DocState, EngineError, Result, Session};

/// The position in [`Session::documents`] of the workbook `doc` (a workbook uid) names, or of the
/// active one. Switching windows or the MRU order is not part of reloading.
fn target_index(s: &Session, p: &Json) -> Result<usize> {
    match p.get("doc") {
        None | Some(Json::Null) => s.active().map(|_| s.active_index()).ok_or(EngineError::NoDocument),
        Some(v) => {
            let uid = v.as_u64().ok_or_else(|| bad("file.reload", "`doc` must be a workbook id number"))?;
            s.document_index(uid).ok_or_else(|| bad("file.reload", format!("no open workbook has id {uid}")))
        }
    }
}

pub(super) fn reload(s: &mut Session, p: &Json) -> Result<Json> {
    let index = target_index(s, p)?;
    let path = {
        let d = s.docs.get(index).ok_or(EngineError::NoDocument)?;
        let Some(path) = d.path.clone() else {
            return Err(EngineError::Other(format!("'{}' has no file on disk; save it before reloading from disk", d.display_title())));
        };
        if d.is_dirty() && !bool_param(p, "force").unwrap_or(false) {
            return Err(EngineError::Other(format!(
                "'{}' has unsaved changes; save them before reloading from disk, or pass `force: true` to discard them",
                d.display_title()
            )));
        }
        path
    };
    // Nothing changes until the bytes are read and parsed: a missing, damaged or password-protected
    // file leaves the open workbook exactly as it was.
    let bytes = crate::io::read_file(&path)?;
    // An existing empty .xlsx is the placeholder for a new workbook, as `file.open` reads it.
    let empty_placeholder = bytes.is_empty()
        && std::path::Path::new(&path).extension().and_then(std::ffi::OsStr::to_str).is_some_and(|ext| ext.eq_ignore_ascii_case("xlsx"));
    let (mut wb, warnings) = if empty_placeholder {
        (gridcraft_model::Workbook::new(), Vec::new())
    } else {
        crate::io::open_bytes_with(&path, &bytes, str_param(p, "password"), false)?
    };
    wb.region = s.region();
    wb.source_dir = crate::io::source_dir(&path);
    wb.source_path = crate::io::source_path(&path);

    // View state and sheet identities of the document the reload replaces.
    let d = s.docs.get(index).ok_or(EngineError::NoDocument)?;
    let old_active = d.wb.active_sheet();
    let old_active_name = d.wb.sheet(old_active).map(|sh| sh.name.clone());
    let old_uids: HashMap<String, gridcraft_model::SheetUid> = d.wb.sheets.iter().map(|sh| (sh.name.to_ascii_lowercase(), sh.uid)).collect();
    let old_selection = d.selection.clone();
    let mut sheet_selections = d.sheet_selections.clone();
    let title = d.title.clone();

    // The same tab stays in front when the file still has it; otherwise the tab follows the
    // sheet's name, and failing that the first tab.
    let active =
        if old_active < wb.sheets.len() { old_active } else { old_active_name.as_deref().and_then(|name| wb.sheet_index(name)).unwrap_or_default() };
    // A sheet whose name the reloaded file still has keeps the identity the window knows it by, so
    // per-sheet state follows it even when tabs moved; a new or renamed sheet gets a fresh one.
    for sh in &mut wb.sheets {
        if let Some(uid) = old_uids.get(&sh.name.to_ascii_lowercase()) {
            Arc::make_mut(sh).uid = *uid;
        }
    }
    wb.set_active_sheet(active);
    // The selection stays on the same cells. A merged cell that now covers the active cell is
    // selected whole, as a click on it would select it.
    let mut selection = old_selection;
    if let Some(sh) = wb.sheet(active) {
        selection.expand_merges(sh);
    }
    // Each tab keeps its remembered selection; the active sheet's is the one on screen.
    sheet_selections.resize(wb.sheets.len(), crate::Selection::default());
    if let Some(slot) = sheet_selections.get_mut(active) {
        *slot = selection.clone();
    }

    // The reloaded content becomes the saved baseline of the same document identity. It comes
    // from a file now, so its trust and script consent are the ones a freshly opened file gets:
    // a workbook that gained scripts outside the app is untrusted until the person allows them.
    let fresh = DocState::new(wb, Some(path.clone()), title, crate::Trust::FromFile);
    let d = &mut s.docs[index];
    d.wb = fresh.wb;
    d.calc = fresh.calc;
    d.saved = fresh.saved;
    d.trust = fresh.trust;
    d.scripts_trusted = fresh.scripts_trusted;
    d.selection = selection;
    d.sheet_selections = sheet_selections;
    d.undo.clear();
    d.redo.clear();
    d.touched = None;
    d.edits = None;
    d.distinct_disclosed.clear();
    d.revision += 1;
    Ok(json!({
        "path": path,
        "bytes": bytes.len(),
        "sheets": d.wb.sheets.iter().map(|sh| sh.name.clone()).collect::<Vec<_>>(),
        "dirty": d.is_dirty(),
        "warnings": warnings,
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use gridcraft_core::{CellRef, Value};
    use serde_json::json;

    use crate::Session;

    fn nonce() -> u64 {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    /// A fresh scratch folder for one test, removed when it passes.
    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gridcraft-reload-{tag}-{}-{}", std::process::id(), nonce()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// An .xlsx holding the given sheets, each with a number in every cell it names.
    fn xlsx(sheets: &[(&str, &[(&str, f64)])]) -> Vec<u8> {
        let mut wb = gridcraft_model::Workbook::new();
        wb.sheets.clear();
        for (name, cells) in sheets {
            let mut sh = gridcraft_model::Sheet::new(*name);
            for (cell, value) in *cells {
                sh.set_value(CellRef::parse(cell).unwrap(), Value::Number(*value));
            }
            wb.sheets.push(Arc::new(sh));
        }
        gridcraft_xlsx::write_xlsx(&wb).unwrap()
    }

    fn open(path: &Path) -> Session {
        let mut s = Session::new();
        s.execute("file.open", json!({"path": path})).unwrap();
        s
    }

    fn number(s: &Session, sheet: &str, cell: &str) -> f64 {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(d.wb.sheet_index(sheet).unwrap()).unwrap();
        match sh.value(CellRef::parse(cell).unwrap()) {
            Value::Number(n) => n,
            other => panic!("{sheet}!{cell} is {other:?}, not a number"),
        }
    }

    /// Every sheet's identity by name; two sheets compare equal, so compare their ids.
    fn sheet_uids(s: &Session) -> BTreeMap<String, u64> {
        s.doc().unwrap().wb.sheets.iter().map(|sh| (sh.name.clone(), sh.uid.get())).collect()
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn reload_keeps_the_window_view_and_sheet_identity() {
        let dir = scratch("view");
        let path = dir.join("book.xlsx");
        let path_text = path.to_string_lossy().to_string();
        std::fs::write(&path, xlsx(&[("First", &[("A1", 1.0)]), ("Second", &[("B2", 10.0)])])).unwrap();
        let mut s = open(&path);

        // Use both tabs so the active tab and the per-sheet selections are not the defaults.
        s.execute("sheet.activate", json!({"sheet": "Second"})).unwrap();
        s.execute("selection.set", json!({"range": "C3:D4", "active": "C3"})).unwrap();
        s.execute("sheet.activate", json!({"sheet": "First"})).unwrap();
        s.execute("selection.set", json!({"range": "A2:A3", "active": "A2"})).unwrap();
        s.execute("sheet.activate", json!({"sheet": "Second"})).unwrap();

        let uid = s.doc().unwrap().uid;
        let revision = s.doc().unwrap().revision;
        let selection = s.doc().unwrap().selection.clone();
        let remembered = s.doc().unwrap().sheet_selections.clone();
        let uids = sheet_uids(&s);
        let requests = s.ui_requests.len();

        // Excel (or anything else) saves the file with new content.
        std::fs::write(&path, xlsx(&[("First", &[("A1", 99.0)]), ("Second", &[("B2", 20.0)])])).unwrap();
        let out = s.execute("file.reload", json!({})).unwrap();

        assert_eq!(out["path"], json!(path_text));
        assert_eq!(out["bytes"], json!(std::fs::metadata(&path).unwrap().len()));
        assert_eq!(out["sheets"], json!(["First", "Second"]));
        assert_eq!(out["dirty"], json!(false));

        let d = s.doc().unwrap();
        assert_eq!(d.uid, uid, "the workbook keeps its id");
        assert_eq!(d.path.as_deref(), Some(path_text.as_str()));
        assert!(!d.is_dirty());
        assert!(d.undo.is_empty() && d.redo.is_empty());
        assert_eq!(d.revision, revision + 1);
        assert_eq!(d.wb.active_sheet(), 1, "the same tab stays in front");
        assert_eq!(d.wb.active().unwrap().name, "Second");
        assert_eq!(d.selection, selection, "the selection stays on the same cells");
        assert_eq!(d.sheet_selections, remembered, "each tab remembers the same selection");
        assert_eq!(sheet_uids(&s), uids, "a sheet with the same name keeps its uid");
        assert_eq!(d.wb.source_dir, crate::io::source_dir(&path_text));
        assert_eq!(d.wb.source_path, crate::io::source_path(&path_text));
        assert_eq!(*d.wb.region, *s.region());
        assert_eq!(s.ui_requests.len(), requests, "reloading pushes no prompts");

        assert_eq!(number(&s, "First", "A1"), 99.0);
        assert_eq!(number(&s, "Second", "B2"), 20.0);
        // The other tab's remembered selection comes back when it is activated again.
        s.execute("sheet.activate", json!({"sheet": "First"})).unwrap();
        assert_eq!(s.doc().unwrap().selection.a1(), "A2:A3");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn reload_refuses_unsaved_changes_unless_forced() {
        let dir = scratch("dirty");
        let path = dir.join("book.xlsx");
        std::fs::write(&path, xlsx(&[("Sheet1", &[("A1", 1.0)])])).unwrap();
        let mut s = open(&path);
        s.execute("cell.set", json!({"cell": "A1", "input": "2"})).unwrap();
        std::fs::write(&path, xlsx(&[("Sheet1", &[("A1", 5.0)])])).unwrap();
        let before = s.doc().unwrap().wb.clone();
        let uid = s.doc().unwrap().uid;
        let undo = s.doc().unwrap().undo.len();

        let err = s.execute("file.reload", json!({})).unwrap_err().to_string();
        assert!(err.contains("unsaved changes"), "{err}");
        let d = s.doc().unwrap();
        assert!(Arc::ptr_eq(&d.wb, &before), "a refused reload leaves the workbook as it was");
        assert!(d.is_dirty());
        assert_eq!(d.uid, uid);
        assert_eq!(d.undo.len(), undo);
        assert!(s.ui_requests.is_empty());
        assert_eq!(number(&s, "Sheet1", "A1"), 2.0, "the unsaved edit is still there");

        // `force` discards the unsaved change and takes what the file holds.
        let out = s.execute("file.reload", json!({"force": true})).unwrap();
        assert_eq!(out["dirty"], json!(false));
        assert_eq!(number(&s, "Sheet1", "A1"), 5.0);
        let d = s.doc().unwrap();
        assert!(!d.is_dirty());
        assert!(d.undo.is_empty() && d.redo.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn reload_starts_a_fresh_undo_and_redo_history() {
        let dir = scratch("history");
        let path = dir.join("book.xlsx");
        std::fs::write(&path, xlsx(&[("Sheet1", &[("A1", 1.0)])])).unwrap();
        let mut s = open(&path);

        // An edit that was saved leaves an undo step behind.
        s.execute("cell.set", json!({"cell": "A1", "input": "2"})).unwrap();
        s.execute("file.save", json!({})).unwrap();
        assert!(!s.doc().unwrap().undo.is_empty(), "saving keeps the undo history");
        std::fs::write(&path, xlsx(&[("Sheet1", &[("A1", 7.0)])])).unwrap();
        s.execute("file.reload", json!({})).unwrap();
        let history = s.execute("history.list", json!({})).unwrap();
        assert!(history["undo"].as_array().is_some_and(Vec::is_empty), "{history}");
        assert!(history["redo"].as_array().is_some_and(Vec::is_empty), "{history}");
        assert_eq!(number(&s, "Sheet1", "A1"), 7.0);

        // Redo goes too: an undone edit is not offered as a redo of the reloaded content.
        s.execute("cell.set", json!({"cell": "A1", "input": "3"})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        let history = s.execute("history.list", json!({})).unwrap();
        assert!(history["redo"].as_array().is_some_and(|a| !a.is_empty()), "the undone edit is redoable before the reload: {history}");
        std::fs::write(&path, xlsx(&[("Sheet1", &[("A1", 8.0)])])).unwrap();
        s.execute("file.reload", json!({})).unwrap();
        let history = s.execute("history.list", json!({})).unwrap();
        assert!(history["undo"].as_array().is_some_and(Vec::is_empty), "{history}");
        assert!(history["redo"].as_array().is_some_and(Vec::is_empty), "{history}");
        assert_eq!(number(&s, "Sheet1", "A1"), 8.0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn reload_errors_leave_every_workbook_as_it_was() {
        let dir = scratch("errors");
        let path = dir.join("book.xlsx");
        std::fs::write(&path, xlsx(&[("Sheet1", &[("A1", 1.0)])])).unwrap();
        let mut s = open(&path);
        let before = s.doc().unwrap().wb.clone();
        let uid = s.doc().unwrap().uid;

        // A `doc` no open workbook has, and one that is not an id at all.
        let err = s.execute("file.reload", json!({"doc": uid + 1000})).unwrap_err().to_string();
        assert!(err.contains("no open workbook"), "{err}");
        assert!(s.execute("file.reload", json!({"doc": "book"})).is_err());
        // The file is gone.
        std::fs::remove_file(&path).unwrap();
        let err = s.execute("file.reload", json!({})).unwrap_err().to_string();
        assert!(err.contains("book.xlsx"), "{err}");
        // The file is a damaged package.
        std::fs::write(&path, b"PK\x03\x04 this is not a workbook").unwrap();
        assert!(s.execute("file.reload", json!({})).is_err());
        let d = s.doc().unwrap();
        assert!(Arc::ptr_eq(&d.wb, &before), "a failed reload leaves the workbook as it was");
        assert_eq!(d.uid, uid);
        assert!(!d.is_dirty());
        assert!(s.ui_requests.is_empty());
        assert_eq!(number(&s, "Sheet1", "A1"), 1.0);

        // A workbook that was never saved has no file to reload from.
        let mut blank = Session::new();
        blank.execute("file.new", json!({})).unwrap();
        let fresh = blank.doc().unwrap().wb.clone();
        let err = blank.execute("file.reload", json!({})).unwrap_err().to_string();
        assert!(err.contains("has no file on disk"), "{err}");
        assert!(Arc::ptr_eq(&blank.doc().unwrap().wb, &fresh));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn reload_can_name_another_open_workbook_without_switching_windows() {
        let dir = scratch("target");
        let a = dir.join("a.xlsx");
        let b = dir.join("b.xlsx");
        std::fs::write(&a, xlsx(&[("Sheet1", &[("A1", 1.0)])])).unwrap();
        std::fs::write(&b, xlsx(&[("Sheet1", &[("A1", 2.0)])])).unwrap();
        let mut s = open(&a);
        let uid_a = s.doc().unwrap().uid;
        s.execute("file.open", json!({"path": b})).unwrap();
        let uid_b = s.doc().unwrap().uid;
        let active = s.active_index();

        std::fs::write(&a, xlsx(&[("Sheet1", &[("A1", 11.0)])])).unwrap();
        let out = s.execute("file.reload", json!({"doc": uid_a})).unwrap();
        assert_eq!(out["path"], json!(a.to_string_lossy().to_string()));
        let a_now = s.documents().iter().find(|d| d.uid == uid_a).unwrap();
        assert_eq!(a_now.uid, uid_a);
        assert!(!a_now.is_dirty());
        assert_eq!(a_now.wb.active().unwrap().value(CellRef::parse("A1").unwrap()), Value::Number(11.0));
        assert_eq!(
            s.documents().iter().find(|d| d.uid == uid_b).unwrap().wb.active().unwrap().value(CellRef::parse("A1").unwrap()),
            Value::Number(2.0)
        );
        assert_eq!(s.doc().unwrap().uid, uid_b, "the active workbook did not change");
        assert_eq!(s.active_index(), active, "the active window did not change");

        // The active workbook can still be named explicitly, or reloaded with no `doc`.
        std::fs::write(&b, xlsx(&[("Sheet1", &[("A1", 22.0)])])).unwrap();
        s.execute("file.reload", json!({"doc": uid_b})).unwrap();
        assert_eq!(number(&s, "Sheet1", "A1"), 22.0);
        assert_eq!(
            s.documents().iter().find(|d| d.uid == uid_a).unwrap().wb.active().unwrap().value(CellRef::parse("A1").unwrap()),
            Value::Number(11.0)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn reload_follows_the_active_sheet_by_name_or_falls_back_to_the_first_tab() {
        let dir = scratch("tabs");
        let path = dir.join("book.xlsx");
        std::fs::write(&path, xlsx(&[("One", &[("A1", 1.0)]), ("Two", &[("A1", 2.0)]), ("Three", &[("A1", 3.0)])])).unwrap();
        let mut s = open(&path);
        s.execute("sheet.activate", json!({"sheet": "Three"})).unwrap();
        s.execute("selection.set", json!({"range": "B2", "active": "B2"})).unwrap();
        let three_uid = sheet_uids(&s)["Three"];
        let one_uid = sheet_uids(&s)["One"];
        let selection = s.doc().unwrap().selection.clone();

        // The tab at the old index is gone, but a sheet with the old active sheet's name remains.
        std::fs::write(&path, xlsx(&[("One", &[("A1", 10.0)]), ("Three", &[("A1", 30.0)])])).unwrap();
        s.execute("file.reload", json!({})).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.wb.active_sheet(), 1, "the active tab follows the sheet name");
        assert_eq!(d.wb.active().unwrap().name, "Three");
        assert_eq!(d.selection, selection, "the selection follows the active tab");
        assert_eq!(sheet_uids(&s)["Three"], three_uid);
        assert_eq!(sheet_uids(&s)["One"], one_uid);
        assert_eq!(number(&s, "Three", "A1"), 30.0);

        // Neither the index nor the name exists in the reloaded file: the first tab is shown.
        std::fs::write(&path, xlsx(&[("One", &[("A1", 100.0)])])).unwrap();
        s.execute("file.reload", json!({})).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.wb.active_sheet(), 0);
        assert_eq!(d.wb.active().unwrap().name, "One");
        assert_eq!(d.selection, selection);
        assert_eq!(d.sheet_selections.len(), 1);
        assert_eq!(d.sheet_selections[0], selection);
        assert_eq!(sheet_uids(&s)["One"], one_uid);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn save_after_reload_writes_the_reloaded_content() {
        let dir = scratch("save");
        let path = dir.join("book.xlsx");
        std::fs::write(&path, xlsx(&[("Sheet1", &[("A1", 1.0)])])).unwrap();
        let mut s = open(&path);
        std::fs::write(&path, xlsx(&[("Sheet1", &[("A1", 7.0)])])).unwrap();
        s.execute("file.reload", json!({})).unwrap();
        s.execute("file.save", json!({})).unwrap();
        assert!(!s.doc().unwrap().is_dirty());
        let (saved, _) = crate::io::open_bytes("book.xlsx", &std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved.active().unwrap().value(CellRef::parse("A1").unwrap()), Value::Number(7.0));
        assert_eq!(number(&s, "Sheet1", "A1"), 7.0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
