//! Opening one file by another spelling switches to it instead of loading a second copy.

use gridcraft_engine::Session;
use gridcraft_model::Workbook;
use serde_json::json;

#[test]
fn alternate_spellings_of_an_open_file_switch_to_the_same_workbook() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.xlsx");
    std::fs::write(&path, gridcraft_xlsx::write_xlsx(&Workbook::new()).unwrap()).unwrap();

    let mut session = Session::new();
    session.execute("file.open", json!({"path": path.to_str().unwrap()})).unwrap();
    session.execute("cell.set", json!({"cell": "A1", "input": "kept"})).unwrap();
    let uid = session.active().unwrap().uid;

    let alternate = dir.path().join(".").join("book.xlsx");
    let again = session.execute("file.open", json!({"path": alternate.to_str().unwrap()})).unwrap();
    assert_eq!(again["alreadyOpen"], true, "the second spelling switches to the open workbook: {again}");
    assert_eq!(session.documents().len(), 1, "one workbook, not two copies");
    assert_eq!(session.active().unwrap().uid, uid);
    let value = session.execute("cell.get", json!({"cell": "A1"})).unwrap();
    assert_eq!(value["value"], "kept", "the open workbook, with its edits, stays active");
}
