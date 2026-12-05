#[path = "../../leash-store/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use leash_model::{HostId, Kind, Timestamp};
use leash_store::{Archive, Cursor, Store};
use serde_json::json;

#[test]
fn a_streaming_tool_call_keeps_one_invocation_and_a_separate_outcome() {
    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let archive = Archive::open(root.path().join("archive")).unwrap();
    let path = root.path().join("test.db");
    let sqlite = rusqlite::Connection::open(&path).unwrap();
    sqlite.execute_batch("
        CREATE TABLE session(id TEXT,parent_id TEXT,directory TEXT,title TEXT,model TEXT,time_created INTEGER,time_updated INTEGER);
        CREATE TABLE message(id TEXT,session_id TEXT,time_created INTEGER,data TEXT);
        CREATE TABLE part(id TEXT,message_id TEXT,session_id TEXT,time_created INTEGER,data TEXT);
        INSERT INTO session VALUES('meadow',NULL,'plot','garden',NULL,10,11);
        INSERT INTO message VALUES('u','meadow',10,'{\"role\":\"user\"}');
        INSERT INTO part VALUES('q','u','meadow',10,'{\"type\":\"text\",\"text\":\"Water the plants\"}');
        INSERT INTO message VALUES('a','meadow',11,'{\"role\":\"assistant\"}');
    ").unwrap();
    let time = Timestamp::from_unix_micros(5000).unwrap();
    let host = HostId::assign(time, [4; 10]).unwrap();
    let running = json!({"type":"tool","tool":"edit","callID":"water","state":{"status":"running","input":{"filePath":"bud","newString":"petal"}}});
    sqlite
        .execute(
            "INSERT INTO part VALUES('edit','a','meadow',11,?1)",
            [running.to_string()],
        )
        .unwrap();
    let mut run = |n| {
        assert_eq!(
            leash_capture::opencode::import(&path, &host, time, &archive, &mut store)
                .unwrap()
                .new_records,
            n
        )
    };
    run(3);
    let mut done = running;
    done["state"]["status"] = json!("completed");
    done["state"]["output"] = json!("applied");
    sqlite
        .execute(
            "UPDATE part SET data=?1 WHERE id='edit'",
            [done.to_string()],
        )
        .unwrap();
    run(1);
    let failed = json!({"type":"tool","tool":"check","callID":"inspect","state":{"status":"error","error":"sensor disconnected"}});
    sqlite
        .execute(
            "INSERT INTO part VALUES('verify','a','meadow',12,?1)",
            [failed.to_string()],
        )
        .unwrap();
    run(2);
    run(0);
    let rows = store
        .snapshot()
        .unwrap()
        .records_after(Cursor(0), 20)
        .unwrap();
    let edits: Vec<_> = rows
        .iter()
        .filter(|r| r.record.kind == Kind::FsObservation)
        .collect();
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].record.body["path"], "bud");
    assert!(edits[0].record.body["post"].is_null());
    assert_eq!(
        archive.read(edits[0].record.raw.as_ref().unwrap()).unwrap(),
        done.to_string().as_bytes()
    );
    assert_eq!(
        rows.iter()
            .filter(|r| r.record.kind == Kind::ToolCall)
            .count(),
        2
    );
    let failure = &rows
        .iter()
        .find(|r| r.record.kind == Kind::ToolResult)
        .unwrap()
        .record;
    assert_eq!(failure.body["failed"], true);
    assert_ne!(failure.refs[0].to, edits[0].record.refs[0].to);
}
