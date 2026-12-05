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
