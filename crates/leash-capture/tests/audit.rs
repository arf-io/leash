#[path = "../../leash-store/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use leash_capture::audit::import;
use leash_model::{FileId, HostId, Kind, SessionId, Timestamp};
use leash_store::{Archive, Cursor, Store};

#[test]
fn audit_replays_original_events_and_preserves_missing_identity() {
    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let archive = Archive::open(dir.path()).unwrap();
    let at = Timestamp::from_unix_micros(100_000).unwrap();
    let host = HostId::assign(at, [1; 10]).unwrap();
    let lines = br#"{"ts":1,"op":"write","path":"/demo/a","agent":"sample","session":"turn","device":7,"inode":22,"pid":19,"agent_pid":11}
{"ts":2,"op":"unlink","path":"/demo/a"}
{"ts":3,"op":"exec","argv":["private fixture argument"]}
{"ts":4,"op":"unrecognized"}
"#;
    for expected in [4, 0] {
        let report = import(&lines[..], "journal", &host, at, &archive, &mut store).unwrap();
        assert_eq!((report.new_records, report.gaps), (expected, 1));
    }
    let rows = store
        .snapshot()
        .unwrap()
        .records_after(Cursor(0), 10)
        .unwrap();
    assert_eq!(
        rows[0].record.subject.session,
        Some(SessionId::of("sample", "turn", &host))
    );
    assert_eq!(
        rows[0].record.refs[0].to.as_str(),
        FileId::inode(&host, 7, 22).as_str()
    );
    assert!(rows[1].record.refs.is_empty());
    assert_eq!(rows[2].record.kind, Kind::Process);
    assert!(rows[2].record.body.get("argv").is_none());
    assert_eq!(rows[3].record.kind, Kind::Gap);
    for (row, line) in rows.iter().zip(lines.split_inclusive(|b| *b == b'\n')) {
        assert_eq!(
            archive.read(row.record.raw.as_ref().unwrap()).unwrap(),
            line
        );
    }
    assert!(import(&b"{\"ts\":"[..], "journal", &host, at, &archive, &mut store).is_err());
}
