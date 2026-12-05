#[path = "../../leash-store/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use leash_model::{Grade, HostId, SessionId};
use leash_store::{Archive, Cursor, Store};
use serde_json::json;
use std::{fs, os::unix::fs::symlink};

#[test]
fn native_backup_preimages_share_blobs_and_stay_inside_the_session_directory() {
    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let archive = Archive::open(root.path().join("archive")).unwrap();
    let backups = root.path().join("file-history");
    let dir = backups.join("demo");
    fs::create_dir_all(&dir).unwrap();
    let bytes = b"file text before the edit\n";
    fs::write(dir.join("v1"), bytes).unwrap();
    fs::write(root.path().join("outside"), b"never in custody").unwrap();
    symlink(root.path().join("outside"), dir.join("symlink")).unwrap();
    let at = "2026-01-10T12:00:00Z".parse().unwrap();
    let host = HostId::assign(at, [7; 10]).unwrap();
    let known = archive.keep(&host, "parallel-archive", &bytes[..]).unwrap();
    let row = json!({"type":"file-history-snapshot","sessionId":"demo","cwd":"/example","snapshot":{"timestamp":"2026-01-10T12:00:00Z","trackedFileBackups":{
        "main.rs":{"version":1,"backupFileName":"v1"},
        "new.rs":{"version":0,"backupFileName":null},
        "other.rs":{"version":1,"backupFileName":"../../outside"},
        "link.rs":{"version":1,"backupFileName":"symlink"},
        "later.rs":{"version":1,"backupFileName":"pending"}
    }}});
    let path = root.path().join("demo.jsonl");
    fs::write(&path, format!("{row}\n")).unwrap();
    let import = |store: &mut Store| {
        leash_capture::backups::import::<false>(&path, &backups, &host, at, &archive, store)
            .unwrap()
    };
    let first = import(&mut store);
    assert_eq!((first.new_records, first.gaps), (5, 3));
    assert_eq!(import(&mut store).new_records, 0);
    fs::write(dir.join("pending"), bytes).unwrap();
    assert_eq!(import(&mut store).new_records, 1);
    let rows = store
        .snapshot()
        .unwrap()
        .records_after(Cursor(0), 20)
        .unwrap();
    assert!(rows
        .iter()
        .all(|r| r.record.subject.session == Some(SessionId::of("claude", "demo", &host))));
    let held: Vec<_> = rows
        .iter()
        .filter(|r| r.record.grade == Grade::Held)
        .collect();
    assert_eq!(held.len(), 2);
    assert!(held
        .iter()
        .all(|r| r.record.raw.as_ref() == Some(&known.whole())
            && r.record.body["pre"] == known.blob.as_str()
            && r.record.body["post"].is_null()));
    assert!(rows
        .iter()
        .any(|r| r.record.body["path"] == "/example/new.rs"
            && r.record.body["existed"] == false
            && r.record.grade == Grade::Observed));
}
