#[path = "../../leash-store/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use leash_capture::native::{import, Format};
use leash_model::{HostId, Kind, RefKind, Timestamp};
use leash_store::{Archive, Cursor, Store};

#[test]
fn native_lines_are_held_idempotently_and_unknown_shapes_are_named() {
    let database = support::Database::new();
    let mut store = Store::open(&database.url()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let archive = Archive::open(root.path()).unwrap();
    let at = "2026-01-10T12:00:00Z".parse::<Timestamp>().unwrap();
    let host = HostId::assign(at, [3; 10]).unwrap();
    let codex = br#"{"timestamp":"2026-01-10T12:00:00Z","type":"session_meta","payload":{"id":"sample-rollout"}}
{"timestamp":"2026-01-10T12:00:01Z","type":"response_item","payload":{"type":"function_call","call_id":"sample-call","arguments":"text held in custody"}}
{"timestamp":"2026-01-10T12:00:02Z","type":"unexpected_sample_frame","payload":{}}
"#;
    let claude = br#"{"timestamp":"2026-01-10T12:00:01Z","type":"assistant","sessionId":"sample-thread","message":{"content":[{"type":"text","text":"an invented response"},{"type":"tool_use","id":"sample-tool","name":"demo","input":{}},{"type":"thinking","thinking":"invented hidden text"}]}}
"#;

    for (format, content, expected, gaps) in [
        (Format::Codex, codex.as_slice(), 3, 1),
        (Format::ClaudeCode, claude.as_slice(), 3, 0),
    ] {
        let report = import(
            content,
            format,
            "demo.jsonl",
            &host,
            at,
            &archive,
            &mut store,
        )
        .unwrap();
        assert_eq!((report.new_records, report.gaps), (expected, gaps));
        let repeated = import(
            content,
            format,
            "demo.jsonl",
            &host,
            at,
            &archive,
            &mut store,
        )
        .unwrap();
        assert_eq!(repeated.new_records, 0);
    }
    let records = store
        .snapshot()
        .unwrap()
        .records_after(Cursor(0), 20)
        .unwrap();
    assert_eq!(records.len(), 6);
    assert!(records.iter().all(|row| row.record.body["secret"] == true));
    assert!(records.iter().all(|row| archive.check(&row.record).is_ok()));
    assert!(records.iter().any(|row| row.record.kind == Kind::Gap));
    assert_eq!(
        records
            .iter()
            .filter(|row| row.record.kind == Kind::ToolCall
                && row
                    .record
                    .refs
                    .iter()
                    .any(|edge| edge.kind == RefKind::About))
            .count(),
        2
    );
    assert!(records
        .iter()
        .all(|row| !row.record.body.to_string().contains("sample-call")));
}

#[test]
fn hermes_keeps_original_sqlite_cells_and_skips_compaction() {
    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let archive = Archive::open(dir.path().join("archive")).unwrap();
    let source = dir.path().join("state.db");
    let sqlite = rusqlite::Connection::open(&source).unwrap();
    sqlite.execute_batch("CREATE TABLE messages(id INTEGER, session_id TEXT, timestamp REAL, role TEXT, content TEXT, tool_calls TEXT, tool_call_id TEXT, _compressed_summary INTEGER)").unwrap();
    let content = "\0json:[{\"type\":\"text\",\"text\":\"invented π\"}]";
    let calls = r#"[{"id":"example-one","function":{"name":"paint","arguments":"{}"}}]"#;
    for (id, role, text, tools, call, compressed) in [
        (1, "user", content, None, None, 0),
        (2, "assistant", "", Some(calls), None, 0),
        (3, "tool", "invented result", None, Some("example-one"), 0),
        (4, "assistant", "rewritten summary", None, None, 1),
        (5, "assistant", "", Some("malformed"), None, 0),
    ] {
        sqlite
            .execute(
                "INSERT INTO messages VALUES (?1,'garden',10,?2,?3,?4,?5,?6)",
                rusqlite::params![id, role, text, tools, call, compressed],
            )
            .unwrap();
    }
    let seen = Timestamp::from_unix_micros(1_000_000).unwrap();
    let host = HostId::assign(seen, [4; 10]).unwrap();
    for fresh in [4, 0] {
        let report =
            leash_capture::hermes::import_messages(&source, &host, seen, &archive, &mut store)
                .unwrap();
        assert_eq!((report.new_records, report.gaps), (fresh, 1));
    }
    let records = store
        .snapshot()
        .unwrap()
        .records_after(Cursor(0), 10)
        .unwrap();
    let kinds: Vec<_> = records.iter().map(|r| r.record.kind).collect();
    assert_eq!(
        kinds,
        [Kind::Prompt, Kind::ToolCall, Kind::ToolResult, Kind::Gap]
    );
    assert_eq!(records[1].record.refs[0].to, records[2].record.refs[0].to);
    for (row, expected) in records
        .iter()
        .zip([content, calls, "invented result", "malformed"])
    {
        assert_eq!(
            archive.read(row.record.raw.as_ref().unwrap()).unwrap(),
            expected.as_bytes()
        );
        assert_eq!(row.record.body["secret"], true);
    }
}

/// Only the reference program and a closed session snapshot supplied by the operator are read.
#[test]
#[ignore = "local: compares an operator-supplied Hermes snapshot with the installed reference"]
fn local_hermes_session_and_event_totals_match_reference() {
    use std::collections::BTreeMap;
    use std::process::Command;

    type Counts = BTreeMap<String, BTreeMap<String, i64>>;
    let reference =
        std::env::var_os("LEASH_REFERENCE_COLLECTOR").expect("set LEASH_REFERENCE_COLLECTOR");
    let path = std::path::PathBuf::from(
        std::env::var_os("LEASH_HERMES_SNAPSHOT").expect("set LEASH_HERMES_SNAPSHOT"),
    );
    let reference = Command::new("python3")
        .arg("-B")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/local/hermes_reference.py"
        ))
        .arg(reference)
        .arg(&path)
        .output()
        .unwrap();
    assert!(reference.status.success(), "reference reader failed");
    let expected: Counts = serde_json::from_slice(&reference.stdout).expect("reference summary");
    assert!(
        !expected.is_empty(),
        "snapshot contains no reference sessions"
    );

    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let archive = Archive::open(dir.path()).unwrap();
    let at = Timestamp::from_unix_micros(0).unwrap();
    let host = HostId::assign(at, [8; 10]).unwrap();
    for repeat in [false, true] {
        let report =
            leash_capture::hermes::import_messages(&path, &host, at, &archive, &mut store).unwrap();
        assert_eq!(report.gaps, 0, "snapshot contained an unrecognized frame");
        assert_eq!(report.new_records == 0, repeat);
    }

    let mut db = db.client();
    let mut actual = Counts::new();
    for row in db
        .query("SELECT id, own_id FROM leash_view.session", &[])
        .unwrap()
    {
        let id: String = row.get(0);
        let native_id: String = row.get(1);
        let mut counts = BTreeMap::from([("session".into(), 1)]);
        for row in db.query("SELECT kind, count(*) FROM leash.record WHERE subject->>'session' = $1 AND kind <> 'life' GROUP BY kind", &[&id]).unwrap() {
            let kind: String = row.get(0);
            let name = match kind.as_str() {
                "prompt" => "input",
                "prose" => "text",
                "tool.call" => "tool",
                "tool.result" => "result",
                "permission.request" => "policy",
                key => key,
            };
            counts.insert(name.into(), row.get(1));
        }
        let tokens = db.query_one("SELECT coalesce(sum(tokens_in),0)::bigint, coalesce(sum(tokens_out),0)::bigint, coalesce(sum(cached_in),0)::bigint, coalesce(sum(cached_out),0)::bigint FROM leash_view.usage WHERE session=$1", &[&id]).unwrap();
        for (i, key) in ["tin", "tout", "tcr", "tcw"].iter().enumerate() {
            let count: i64 = tokens.get(i);
            if count > 0 {
                counts.insert((*key).into(), count);
            }
        }
        actual.insert(native_id, counts);
    }
    // Keep private session identifiers out of assertion output.
    assert!(actual == expected, "session, event, or usage totals differ");
}

#[test]
fn hermes_reports_only_new_usage_across_replays_growth_and_reset() {
    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let archive = Archive::open(dir.path().join("archive")).unwrap();
    let source = dir.path().join("state.db");
    let sqlite = rusqlite::Connection::open(&source).unwrap();
    sqlite
        .execute_batch(
            "
        CREATE TABLE messages(id INTEGER, session_id TEXT, timestamp REAL, role TEXT, content TEXT);
        CREATE TABLE sessions(id TEXT, started_at REAL, last_activity_at REAL, input_tokens INTEGER,
                              output_tokens INTEGER, actual_cost_usd REAL);
        INSERT INTO sessions VALUES('orchard', 10, 10, 40, 10, 0.25);
    ",
        )
        .unwrap();
    let seen = Timestamp::from_unix_micros(1_000_000).unwrap();
    let host = HostId::assign(seen, [9; 10]).unwrap();
    for (updated, input, output, cost, fresh) in [
        (10, 40, 10, 0.25, 3),
        (10, 40, 10, 0.25, 0),
        (12, 50, 11, 0.5, 2),
        (11, 45, 10, 0.25, 0),
        (13, 5, 2, 0.5, 1),
        (13, 5, 2, 0.5, 0),
    ] {
        sqlite.execute("UPDATE sessions SET last_activity_at=?1, input_tokens=?2, output_tokens=?3, actual_cost_usd=?4",
            rusqlite::params![updated, input, output, cost]).unwrap();
        let report =
            leash_capture::hermes::import_messages(&source, &host, seen, &archive, &mut store)
                .unwrap();
        assert_eq!(report.new_records, fresh);
    }
    let row = db
        .client()
        .query_one("SELECT tokens, cost FROM leash_view.session", &[])
        .unwrap();
    assert_eq!(row.get::<_, i64>(0), 68);
    assert_eq!(row.get::<_, i64>(1), 500_000);
}
