#[path = "../../leash-store/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use leash_model::{Grade, HostId, Kind, RefKind, Timestamp};
use leash_store::{Archive, Cursor, Store};
use serde_json::json;
use std::fs;

#[test]
fn cline_preserves_message_bytes_and_links_only_successful_edits() {
    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let archive = Archive::open(root.path().join("custody")).unwrap();
    let manifest = root.path().join("garden.json");
    fs::write(&manifest,json!({"session_id":"garden","started_at":"2025-05-01T13:00:00Z","metadata":{"totalCost":0.5}}).to_string()).unwrap();
    let messages = root.path().join("garden.messages.json");
    let question = r#"{  "id":"a","role":"user","ts":1746104400,"content":"petals π" }"#;
    let tools = json!({"id":"b","role":"assistant","ts":1746104401000i64,"content":[
        {"type":"tool_use","id":"paint","name":"editor","input":{"path":"petals"}},
        {"type":"tool_use","id":"wash","name":"editor","input":{"path":"sepal"}}
    ],"metrics":{"inputTokens":12,"cacheReadTokens":4,"outputTokens":3}});
    let results = json!({"id":"c","role":"user","ts":1746104402,"content":[
        {"type":"tool_result","tool_use_id":"paint","content":"applied"},
        {"type":"tool_result","tool_use_id":"wash","content":[{"success":false}]}]});
    fs::write(
        &messages,
        format!("{{\"messages\":[{question},{tools},{results}]}}"),
    )
    .unwrap();
    let time = Timestamp::from_unix_micros(100).unwrap();
    let host = HostId::assign(time, [2; 10]).unwrap();
    for n in [8, 0] {
        let report =
            leash_capture::cline::import(&manifest, &host, time, &archive, &mut store).unwrap();
        assert_eq!((report.new_records, report.gaps), (n, 0));
    }
    let rows = store
        .snapshot()
        .unwrap()
        .records_after(Cursor(0), 20)
        .unwrap();
    let prompt = &rows
        .iter()
        .find(|r| r.record.kind == Kind::Prompt)
        .unwrap()
        .record;
    assert_eq!(
        archive.read(prompt.raw.as_ref().unwrap()).unwrap(),
        question.as_bytes()
    );
    let edit = &rows
        .iter()
        .find(|r| r.record.kind == Kind::FsObservation)
        .unwrap()
        .record;
    assert_eq!(edit.refs[0].kind, RefKind::EffectOf);
    assert_eq!(edit.body["path"], "petals");
    assert_eq!(edit.grade, Grade::Held);
    assert!(edit.body["post"].is_null());
    let failed = &rows
        .iter()
        .find(|r| r.record.kind == Kind::ToolResult)
        .unwrap()
        .record;
    assert_eq!(failed.body["failed"], true);
    assert_ne!(failed.refs[0].to, edit.refs[0].to);
    let row = db
        .client()
        .query_one("SELECT turns,tokens,cost FROM leash_view.session", &[])
        .unwrap();
    assert_eq!(row.get::<_, i32>(0), 1);
    assert_eq!(row.get::<_, i64>(1), 15);
    assert_eq!(row.get::<_, i64>(2), 500_000);
}
