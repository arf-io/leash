//! The record store against a real PostgreSQL.

mod support;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use leash_model::*;
use leash_store::{Archive, Cursor, Store, StoreError};
use serde_json::{json, Value};
use support::Database;

fn host() -> HostId {
    HostId::assign("2026-12-03T14:00:00Z".parse().unwrap(), [7; 10]).unwrap()
}

fn draft(body: Value) -> Draft {
    let session = SessionId::of("claude", "s-1", &host());
    Draft {
        kind: Kind::Prose,
        plane: Plane::Mind,
        at: "2026-12-03T14:31:07.000412Z".parse().unwrap(),
        seen: "2026-12-03T14:31:08Z".parse().unwrap(),
        host: host(),
        producer: Producer {
            surface: Surface::Transcript,
            key: Some("k1".into()),
        },
        subject: Subject {
            session: Some(session.clone()),
            ..Subject::default()
        },
        refs: vec![Ref {
            kind: RefKind::PartOf,
            to: session.into(),
        }],
        body,
        raw: Some(Custody {
            blob: BlobId::of(b"file"),
            offset: 40,
            length: 4,
            slice: BlobId::of(b"line"),
        }),
        source: Some(SourcePointer {
            path: "a.jsonl".into(),
            inode: Some(u64::MAX),
            offset: 40,
        }),
        grade: Grade::Held,
        receipt: None,
    }
}

fn record(n: i64) -> Record {
    draft(json!({ "n": n })).seal().unwrap()
}

#[test]
fn graph_and_search_follow_the_commit_cursor_and_hide_withheld_text() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let root = draft(json!({"text": "garden"})).seal().unwrap();
    let before = store
        .append(std::slice::from_ref(&root))
        .unwrap()
        .high_water;
    let target = root.id().clone().into();
    let mut linked = draft(json!({"text": "garden ledger"}));
    linked.kind = Kind::FsObservation;
    linked.plane = Plane::World;
    linked.refs.push(Ref {
        kind: RefKind::EffectOf,
        to: target,
    });
    let linked = linked.seal().unwrap();
    let withheld = draft(json!({"text": "garden confidentialfixture", "secret": true}))
        .seal()
        .unwrap();
    let after = store
        .append(&[linked.clone(), withheld])
        .unwrap()
        .high_water;
    let target = root.id().clone().into();
    let check = |store: &mut Store| {
        let mut snapshot = store.snapshot().unwrap();
        assert!(snapshot
            .references_to(&target, None, None, before, 10)
            .unwrap()
            .is_empty());
        let backlinks = snapshot
            .references_to(
                &target,
                Some(RefKind::EffectOf),
                Some(Kind::FsObservation),
                after,
                10,
            )
            .unwrap();
        assert_eq!(backlinks.len(), 1);
        assert_eq!(backlinks[0].record.id(), linked.id());
        let hits = snapshot.search_text("garden", before, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].record.id(), root.id());
        assert_eq!(snapshot.search_text("garden", after, 10).unwrap().len(), 2);
        assert!(snapshot
            .search_text("confidentialfixture", after, 10)
            .unwrap()
            .is_empty());
    };
    check(&mut store);
    store.rebuild().unwrap();
    check(&mut store);
}

#[test]
fn a_record_reads_back_exactly() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let mut signed = draft(json!({ "text": "é \u{1F43A} \"q\" \\ \n\t\u{1}" }));
    signed.grade = Grade::Signed;
    signed.receipt = Some(Receipt {
        ledger: "home".into(),
        sequence: 9,
        leaf: "00".into(),
        signers: vec!["k1".into()],
        signed_at: "2026-12-03T15:00:00.000001Z".parse().unwrap(),
    });
    let records = [record(1), signed.seal().unwrap()];
    store.append(&records).unwrap();
    let mut snapshot = store.snapshot().unwrap();
    for r in &records {
        assert_eq!(&snapshot.get(r.id()).unwrap().unwrap().record, r);
    }
}

/// The store keeps numbers as decimals and re-spells them. A record must come back with its id,
/// up to both limits of what its body may hold.
#[test]
fn numbers_and_times_survive_the_database() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let numbers = [
        json!(-0.0),
        json!(1.0),
        json!(0.1),
        json!(1e-7),
        json!(5e-324),
        json!(1.5e15),
        json!(9007199254740991.0),
        json!(-9007199254740991.0),
        json!(0.1 + 0.2),
        json!(9007199254740993_i64),
        json!(i64::MIN),
        json!(i64::MAX),
        json!(u64::MAX),
    ];
    let mut records: Vec<Record> = numbers
        .iter()
        .map(|n| draft(json!({ "n": n })).seal().unwrap())
        .collect();
    for at in [
        "0001-01-01T00:00:00Z",
        "1969-12-31T23:59:59.999999Z",
        "9999-12-31T23:59:59.999999Z",
    ] {
        let mut d = draft(json!({}));
        d.at = at.parse().unwrap();
        records.push(d.seal().unwrap());
    }
    store.append(&records).unwrap();
    let back = store
        .snapshot()
        .unwrap()
        .records_after(Cursor(0), 100)
        .unwrap();
    let ids = |r: &[Record]| r.iter().map(|r| r.id().clone()).collect::<Vec<_>>();
    let back: Vec<Record> = back.into_iter().map(|s| s.record).collect();
    assert_eq!(ids(&back), ids(&records));
    assert!(back.iter().zip(&records).all(|(b, r)| b.at == r.at));

    for over in [json!(9007199254740992.0), json!(1e300)] {
        assert!(
            draft(json!({ "n": over })).seal().is_err(),
            "past the limit"
        );
    }
}

/// INV-04, and the rule that the first copy stays as it was.
#[test]
fn storing_a_record_again_changes_nothing() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let first = store.append(&[record(1), record(2), record(1)]).unwrap();
    assert_eq!(first.new, 2);
    let mut again = draft(json!({ "n": 1 }));
    again.seen = "2027-01-01T00:00:00Z".parse().unwrap();
    again.producer.key = Some("k2".into());
    let second = store.append(&[again.seal().unwrap()]).unwrap();
    assert_eq!((second.new, second.high_water), (0, first.high_water));
    let kept = store
        .snapshot()
        .unwrap()
        .get(record(1).id())
        .unwrap()
        .unwrap()
        .record;
    assert_eq!(kept, record(1));
}

/// INV-02: the database refuses, whoever asks.
#[test]
fn a_record_cannot_be_changed_or_removed() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    store.append(&[record(1)]).unwrap();
    let mut client = db.client();
    for sql in [
        "update leash.record set body = '{}'",
        "delete from leash.record",
        "truncate leash.record cascade",
        "update leash.ref set kind = 1",
        "delete from leash.ref",
        "truncate leash.ref",
        "insert into leash.ref (src, kind, dst) select id, 'about', id from leash.record",
        // The same, from inside another trigger.
        "create function other() returns trigger language plpgsql as $$ begin
             insert into leash.ref (src, kind, dst) select id, 'about', id from leash.record;
             return null; end $$;
         create table other (n int);
         create trigger t after insert on other for each row execute function other();
         insert into other values (1)",
    ] {
        let refused = client.batch_execute(sql).unwrap_err();
        let said = refused.as_db_error().expect(sql).message();
        assert!(
            said.contains("immutable") || said.contains("only the edges its record names"),
            "{sql}: {said}"
        );
    }
    assert!(store
        .snapshot()
        .unwrap()
        .get(record(1).id())
        .unwrap()
        .is_some());
}

#[test]
fn a_record_changed_behind_the_store_is_reported_and_not_served() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    store.append(&[record(1)]).unwrap();
    db.client()
        .batch_execute(
            "alter table leash.record disable trigger immutable;
             update leash.record set body = '{\"n\": 2}'",
        )
        .unwrap();
    let read = store.snapshot().unwrap().get(record(1).id());
    assert!(matches!(read, Err(StoreError::Damaged { .. })), "{read:?}");
}

/// INV-06. Writers race while a reader follows with its cursor. If a smaller cursor could be
/// committed after a larger one was seen, the reader would miss that record.
#[test]
fn a_reader_that_follows_its_cursor_misses_nothing() {
    const WRITERS: i64 = 6;
    const EACH: i64 = 40;
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let done = Arc::new(AtomicBool::new(false));
    let writers: Vec<_> = (0..WRITERS)
        .map(|w| {
            let url = db.url();
            std::thread::spawn(move || {
                let mut store = Store::open(&url).unwrap();
                for n in 0..EACH {
                    // Batches of different sizes, so transactions last for different times.
                    let batch: Vec<Record> = (0..=(w * n) % 7)
                        .map(|k| record(w * 1_000_000 + n * 1000 + k))
                        .collect();
                    store.append(&batch).unwrap();
                }
            })
        })
        .collect();
    let watcher = {
        let done = done.clone();
        std::thread::spawn(move || {
            for w in writers {
                w.join().unwrap();
            }
            done.store(true, Ordering::SeqCst);
        })
    };
    let (mut at, mut seen) = (Cursor(0), Vec::new());
    loop {
        let finished = done.load(Ordering::SeqCst);
        let batch = store.snapshot().unwrap().records_after(at, 50).unwrap();
        if let Some(last) = batch.last() {
            at = last.cursor;
        } else if finished {
            break;
        }
        seen.extend(batch.into_iter().map(|s| s.record.id().clone()));
    }
    watcher.join().unwrap();
    let wanted: i64 = (0..WRITERS)
        .flat_map(|w| (0..EACH).map(move |n| (w * n) % 7 + 1))
        .sum();
    assert_eq!(seen.len() as i64, wanted);
    assert_eq!(
        seen.iter().collect::<HashSet<_>>().len(),
        seen.len(),
        "a record came twice"
    );
}

#[test]
fn a_snapshot_does_not_move() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let mut other = Store::open(&db.url()).unwrap();
    store.append(&[record(1)]).unwrap();
    let mut snapshot = store.snapshot().unwrap();
    let before = snapshot.high_water().unwrap();
    other.append(&[record(2)]).unwrap();
    assert_eq!(snapshot.high_water().unwrap(), before);
    assert_eq!(snapshot.records_after(Cursor(0), 10).unwrap().len(), 1);
}

#[test]
fn an_append_is_heard_and_storing_nothing_new_is_not() {
    let db = Database::new();
    let mut writer = Store::open(&db.url()).unwrap();
    writer.append(&[record(1)]).unwrap();
    // Listening begins after that commit, so no older notice can be on its way.
    let mut reader = Store::open(&db.url()).unwrap();
    reader.listen().unwrap();
    writer.append(&[record(1)]).unwrap();
    assert!(
        !reader.wait(Duration::from_millis(300)).unwrap(),
        "nothing new was stored"
    );
    // Committed before anyone waits: still heard.
    writer.append(&[record(2)]).unwrap();
    assert!(reader.wait(Duration::from_secs(20)).unwrap());
}

#[test]
fn every_edge_of_a_record_can_be_walked_from_the_other_end() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let mut d = draft(json!({}));
    d.refs.push(d.refs[0].clone());
    d.refs.push(Ref {
        kind: RefKind::CausedBy,
        to: record(1).id().clone().into(),
    });
    let caused = d.seal().unwrap();
    store.append(&[record(1), caused.clone()]).unwrap();
    let row = db
        .client()
        .query_one(
            "select src from leash.ref where dst = $1 and kind = 'caused_by'",
            &[&record(1).id().as_str()],
        )
        .unwrap();
    assert_eq!(row.get::<_, String>(0), caused.id().as_str());
}

#[test]
fn opening_twice_keeps_the_store_and_another_version_is_refused() {
    let db = Database::new();
    let generation = |s: &mut Store| s.snapshot().unwrap().generation().unwrap();
    let first = generation(&mut Store::open(&db.url()).unwrap());
    assert_eq!(generation(&mut Store::open(&db.url()).unwrap()), first);
    db.client()
        .batch_execute("update leash.store set version = 99")
        .unwrap();
    assert!(matches!(
        Store::open(&db.url()),
        Err(StoreError::Version { found: 99, .. })
    ));
}

/// What a collector does: its records and the place it read up to are stored together or not at all.
#[test]
fn a_batch_is_committed_whole_or_leaves_nothing() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    db.client()
        .batch_execute("create table place (at int); insert into place values (0)")
        .unwrap();
    let place = || -> i32 {
        db.client()
            .query_one("select at from place", &[])
            .unwrap()
            .get(0)
    };
    let mut step = |commit: bool| {
        let mut batch = store.batch().unwrap();
        assert_eq!(batch.append(&[record(1), record(2)]).unwrap(), 2);
        batch
            .transaction()
            .execute("update place set at = at + 1", &[])
            .unwrap();
        if commit {
            assert_eq!(batch.commit().unwrap().new, 2);
        }
    };
    step(false);
    assert_eq!(place(), 0);
    step(true);
    assert_eq!(place(), 1);
    assert_eq!(
        store
            .snapshot()
            .unwrap()
            .records_after(Cursor(0), 10)
            .unwrap()
            .len(),
        2
    );
}

/// INV-01, where it is served: the record is there, its bytes are not the ones it names.
#[test]
fn a_record_whose_bytes_changed_is_not_served_in_detail() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let root = std::env::var_os("LEASH_BUILD_ROOT").map_or_else(std::env::temp_dir, Into::into);
    let dir = tempfile::Builder::new()
        .prefix("leash-detail-")
        .tempdir_in(root)
        .unwrap();
    let archive = Archive::open(dir.path()).unwrap();
    let kept = archive
        .keep(&host(), "a.jsonl", &b"the original line"[..])
        .unwrap();
    let mut held = draft(json!({}));
    held.raw = Some(kept.whole());
    let held = held.seal().unwrap();
    store.append(std::slice::from_ref(&held)).unwrap();
    let detail = |store: &mut Store| store.snapshot().unwrap().detail(&archive, held.id());
    assert_eq!(
        detail(&mut store).unwrap().unwrap().raw.unwrap(),
        b"the original line"
    );

    let objects = dir.path().join("objects");
    let shard = std::fs::read_dir(&objects)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let chunk = std::fs::read_dir(shard)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::write(chunk, b"something else").unwrap();
    assert!(matches!(detail(&mut store), Err(StoreError::Custody(_))));
}

/// A store made before batches were kept: what it holds becomes one batch, and nothing is lost.
#[test]
fn a_store_of_the_first_version_is_brought_up_to_date() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    store.append(&[record(1)]).unwrap();
    let high = store.append(&[record(2)]).unwrap().high_water;
    let sessions = |s: &mut Store| s.snapshot().unwrap().sessions(high).unwrap();
    let before = sessions(&mut store);
    drop(store);
    db.client()
        .batch_execute(
            "drop schema leash_view cascade;
             drop function leash.file_owner(text, bigint);
             drop function leash.observation_owner(text, bigint);
             drop function leash.call_windows(text, bigint);
             drop index leash.file_change_time;
             drop index leash.record_text_search;
             drop index leash.file_scan_tail;
             drop function leash.search_document(text, jsonb);
             drop table leash.commit;
             update leash.store set version = 1",
        )
        .unwrap();
    let mut store = Store::open(&db.url()).unwrap();
    assert_eq!(
        store
            .snapshot()
            .unwrap()
            .commits_after(Cursor(0), 9)
            .unwrap(),
        [high]
    );
    assert_eq!(sessions(&mut store), before);
    assert_eq!(store.append(&[record(3)]).unwrap().new, 1);
}
