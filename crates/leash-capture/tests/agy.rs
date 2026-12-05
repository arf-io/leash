#[path = "../../leash-store/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;
use leash_model::{HostId, Kind, Timestamp};
use leash_store::{Archive, Cursor, Store};
use std::fs;

#[test]
fn agy_keeps_broken_steps_and_seals_only_completed_replies() {
    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let archive = Archive::open(dir.path().join("archive")).unwrap();
    let folder = dir.path().join("conversations");
    fs::create_dir(&folder).unwrap();
    let sqlite = rusqlite::Connection::open(folder.join("garden.db")).unwrap();
    sqlite.execute_batch("CREATE TABLE steps(idx INTEGER,step_type INTEGER,status INTEGER,step_payload BLOB);CREATE TABLE gen_metadata(idx INTEGER,data BLOB);").unwrap();
    let input = [0x9a, 0x01, 0x05, 0x12, 0x03, b'b', b'u', b'd'];
    let reply = [0xa2, 0x01, 0x06, 0x0a, 0x04, b'r', b'o', b's', b'e'];
    for (idx, ty, status, raw) in [
        (1, 14, 3, &input[..]),
        (2, 15, 2, &reply[..]),
        (3, 15, 3, &[0xff][..]),
    ] {
        sqlite
            .execute(
                "INSERT INTO steps VALUES(?1,?2,?3,?4)",
                rusqlite::params![idx, ty, status, raw],
            )
            .unwrap();
    }
    let usage = [0x0a, 0x06, 0x22, 0x04, 0x10, 0x09, 0x18, 0x05];
    sqlite
        .execute("INSERT INTO gen_metadata VALUES(0,?1)", [usage.as_slice()])
        .unwrap();
    let at = Timestamp::from_unix_micros(0).unwrap();
    let host = HostId::assign(at, [3; 10]).unwrap();
    let mut import = |n| {
        let report =
            leash_capture::agy::import(dir.path(), &host, at, &archive, &mut store).unwrap();
        assert_eq!(report.new_records, n);
        assert_eq!(report.gaps, 1);
    };
    import(4);
    sqlite
        .execute("UPDATE steps SET status=3 WHERE idx=2", [])
        .unwrap();
    let mut updated = usage;
    updated[7] = 7;
    sqlite
        .execute("UPDATE gen_metadata SET data=?1", [updated.as_slice()])
        .unwrap();
    import(2);
    import(0);
    let rows = store
        .snapshot()
        .unwrap()
        .records_after(Cursor(0), 20)
        .unwrap();
    let p = &rows
        .iter()
        .find(|r| r.record.kind == Kind::Prompt)
        .unwrap()
        .record;
    assert_eq!(archive.read(p.raw.as_ref().unwrap()).unwrap(), input);
    let gap = &rows
        .iter()
        .find(|r| r.record.kind == Kind::Gap)
        .unwrap()
        .record;
    assert_eq!(archive.read(gap.raw.as_ref().unwrap()).unwrap(), [0xff]);
    let tokens: i64 = db
        .client()
        .query_one("SELECT tokens FROM leash_view.session", &[])
        .unwrap()
        .get(0);
    assert_eq!(tokens, 16);
}
