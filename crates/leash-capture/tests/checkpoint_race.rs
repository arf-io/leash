//! A collector page held across another collector's commit is refused in full.

#[path = "../../leash-store/tests/support/mod.rs"]
mod database;

use leash_capture::checkpoint::{CheckpointError, CollectorStore};
use leash_capture::collector::SourceCursor;
use leash_model::{Draft, Grade, HostId, Kind, Plane, Producer, Record, Subject, Surface};
use leash_store::Store;
use serde_json::{json, Map};

fn record(tag: &str) -> Record {
    let at = "2026-12-03T14:00:00Z".parse().unwrap();
    Draft {
        kind: Kind::Prose,
        plane: Plane::Mind,
        at,
        seen: at,
        host: host(),
        producer: Producer {
            surface: Surface::Transcript,
            key: None,
        },
        subject: Subject::default(),
        refs: vec![],
        body: json!({ "harness": "claude", "text": tag }),
        raw: None,
        source: None,
        grade: Grade::Observed,
        receipt: None,
    }
    .seal()
    .unwrap()
}

fn host() -> HostId {
    HostId::assign("2026-12-03T14:00:00Z".parse().unwrap(), [9; 10]).unwrap()
}

fn cursor(source: &str, offset: u64) -> SourceCursor {
    SourceCursor {
        source: source.into(),
        offset,
        details: Map::new(),
    }
}

#[test]
fn a_page_committed_elsewhere_makes_the_held_page_stale_and_appends_nothing() {
    let db = database::Database::new();
    let url = db.url();
    let mut first = CollectorStore::new(Store::open(&url).unwrap(), host()).unwrap();
    let mut second = CollectorStore::new(Store::open(&url).unwrap(), host()).unwrap();

    let page_a = first.checkpoint().unwrap();
    let page_b = second.checkpoint().unwrap();

    // The second collector lands its page first.
    second
        .append_page(page_b, &[record("theirs")], vec![cursor("t.jsonl", 10)])
        .unwrap();

    // The held page is now a rewind; it must be refused in full.
    let refused = first.append_page(page_a, &[record("ours")], vec![cursor("t.jsonl", 5)]);
    assert!(matches!(refused, Err(CheckpointError::Stale)));

    let rows = db
        .client()
        .query("select id from leash.record", &[])
        .unwrap();
    let ids: Vec<&str> = rows.iter().map(|row| row.get(0)).collect();
    assert_eq!(ids, [record("theirs").id().as_str()]);

    // A fresh checkpoint sees the winner's positions and can go on.
    let fresh = first.checkpoint().unwrap();
    assert_eq!(fresh.positions().next().unwrap().offset, 10);
    let resumed = first
        .append_page(fresh, &[record("after")], vec![cursor("t.jsonl", 12)])
        .unwrap();
    assert_eq!(resumed.new, 1);
}
