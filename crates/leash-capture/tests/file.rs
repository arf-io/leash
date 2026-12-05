use leash_model::{HostId, Kind, Timestamp};
use leash_store::Archive;

#[test]
fn a_reused_watched_name_keeps_the_two_file_histories_separate() {
    use leash_capture::file::observe_file;
    let dir = tempfile::tempdir().unwrap();
    let archive = Archive::open(dir.path().join("archive")).unwrap();
    let name = dir.path().join("petals");
    let renamed = dir.path().join("original");
    let time = Timestamp::from_unix_micros(1_000_000).unwrap();
    let host = HostId::assign(time, [6; 10]).unwrap();
    std::fs::write(&name, "same text").unwrap();
    let first = observe_file(&archive, &host, &name, None, time).unwrap();
    std::fs::rename(&name, &renamed).unwrap();
    std::fs::write(&name, "same text").unwrap();
    let changes = observe_file(&archive, &host, &name, Some(&first[0]), time).unwrap();
    assert_eq!(changes.len(), 4);
    let removed = &changes[0];
    let created = &changes[2];
    assert_eq!(removed.body["op"], "unlink");
    assert_eq!(removed.refs, first[0].refs);
    assert_eq!(created.body["op"], "create");
    assert!(created.body["pre"].is_null());
    assert_ne!(created.refs, first[0].refs);
    let original = observe_file(&archive, &host, &renamed, None, time).unwrap();
    assert_eq!(original[0].refs, first[0].refs);
    assert_eq!(created.raw, first[0].raw);
    assert_eq!(changes[1].kind, Kind::Gap);
    assert_eq!(changes[3].kind, Kind::Gap);
    assert!(observe_file(&archive, &host, &name, Some(created), time)
        .unwrap()
        .is_empty());
}
