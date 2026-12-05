#[path = "../../leash-store/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use leash_capture::fx;
use leash_model::{HostId, Kind, SessionId, Timestamp};
use leash_store::{Archive, Cursor, Store};
use serde_json::json;
use std::fs;

#[test]
fn fx_routes_history_by_workspace_and_time_and_accounts_for_usage_growth() {
    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let archive = Archive::open(root.join("custody")).unwrap();
    for (id, started, child) in [
        ("elm", 1000, false),
        ("oak", 2000, false),
        ("leaf", 2500, true),
    ] {
        let path = root.join("sessions").join(id);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("session.json"), json!({"id":id,"created_at_ms":started,"workspace_root":"orchard","subagent_child":child}).to_string()).unwrap();
    }
    let usage = root.join("sessions/oak/usage-v2.json");
    fs::write(
        &usage,
        br#"{"snapshot":{"input_tokens":3,"output_tokens":5,"total_cost":88}}"#,
    )
    .unwrap();
    let prompts = [(1500, "first"), (2750, "second"), (500, "unassigned")].map(|(ts, text)| {
        format!(
            "{}\n",
            json!({"workspace_root":"orchard","timestamp_ms":ts,"text":text})
        )
    });
    fs::write(root.join("history.jsonl"), prompts.concat()).unwrap();
    let seen = Timestamp::from_unix_micros(1000).unwrap();
    let host = HostId::assign(seen, [5; 10]).unwrap();
    for expected in [9, 0] {
        let report = fx::import(root, &host, seen, &archive, &mut store).unwrap();
        assert_eq!((report.new_records, report.gaps), (expected, 1));
    }
    let rows = store
        .snapshot()
        .unwrap()
        .records_after(Cursor(0), 30)
        .unwrap();
    let events: Vec<_> = rows
        .iter()
        .filter(|row| row.record.kind == Kind::Prompt)
        .collect();
    assert_eq!(events.len(), 3);
    for ((event, text), id) in events
        .iter()
        .zip(prompts)
        .zip(["elm", "oak", "history:orchard"])
    {
        let row = &event.record;
        assert_eq!(row.subject.session, Some(SessionId::of("fx", id, &host)));
        assert_eq!(
            archive.read(row.raw.as_ref().unwrap()).unwrap(),
            text.as_bytes()
        );
        assert_eq!(row.body["secret"], true);
    }
    fs::write(
        usage,
        br#"{"snapshot":{"input_tokens":8,"output_tokens":10}}"#,
    )
    .unwrap();
    assert_eq!(
        fx::import(root, &host, seen, &archive, &mut store)
            .unwrap()
            .new_records,
        1
    );
    let stats = db
        .client()
        .query_one(
            "SELECT tokens, cost FROM leash_view.session WHERE own_id='oak'",
            &[],
        )
        .unwrap();
    assert_eq!(stats.get::<_, i64>(0), 18);
    assert_eq!(stats.get::<_, i64>(1), 0);
}
