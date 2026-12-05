#[path = "../../leash-store/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;
use leash_model::{HostId, Kind, Timestamp};
use leash_store::{Archive, Cursor, Store};
use std::io::Write;

#[test]
fn aider_seals_complete_markdown_blocks_and_keeps_source_bytes() {
    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let archive = Archive::open(root.path().join("archive")).unwrap();
    let path = root.path().join("garden.md");
    let first = "#### Name a blossom  \r\n#### in the greenhouse  \r\n";
    std::fs::write(&path,format!("# aider chat started at 2025-05-01 12:00:00\r\n{first}\r\nRose.\r\n#### Heading in reply\r\n> Tokens: 1.2k sent, 10 cache write, 25 cache hit, 6 received. Cost: $0.02 message, $0.02 session.\r\n> Applied edit to roses\r\n\r\n#### one last question  \r\n")).unwrap();
    let time = Timestamp::from_unix_micros(1000).unwrap();
    let host = HostId::assign(time, [7; 10]).unwrap();
    for fresh in [6, 0] {
        assert_eq!(
            leash_capture::aider::import(&path, &host, time, &archive, &mut store)
                .unwrap()
                .new_records,
            fresh
        );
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
        first.as_bytes()
    );
    assert_eq!(
        rows.iter()
            .filter(|r| r.record.kind == Kind::FsObservation)
            .count(),
        1
    );
    let stats = db
        .client()
        .query_one("SELECT turns,tokens,cost FROM leash_view.session", &[])
        .unwrap();
    assert_eq!(stats.get::<_, i32>(0), 1);
    assert_eq!(stats.get::<_, i64>(1), 1241);
    assert_eq!(stats.get::<_, i64>(2), 20_000);
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"\r\n")
        .unwrap();
    assert_eq!(
        leash_capture::aider::import(&path, &host, time, &archive, &mut store)
            .unwrap()
            .new_records,
        1
    );
}
