//! The old store imported, on a store made by hand, against a real PostgreSQL.

// Borrowed whole from leash-store; this test uses only part of it, so unused items are expected.
#[path = "../../leash-store/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use std::path::PathBuf;

use leash_capture::collector::{legacy_host_id, Event};
use leash_capture::import::import;
use leash_model::{Kind, Record, Timestamp};
use leash_store::{Archive, Cursor, Store};
use rusqlite::Connection;
use serde_json::json;
use support::Database;

const NOW: &str = "2026-12-03T16:00:00Z";

fn old_store() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "create table sessions (host text, read_host text, harness text, id text, parent text, title text,
             cwd text, branch text, model text, origin text, live integer, started real, updated real);
         create table events (n integer primary key, host text, read_host text, uid text, harness text,
             session text, ts real, kind text, title text, detail text, tool_id text, path text, patch text,
             model text, tin integer, tout integer, tcr integer, tcw integer, cost real, cost_kind text,
             ms integer, snapshot integer, source text, offset integer, extra text);
         insert into sessions values
             ('studio', 'studio', 'claude', 'a', '', 'Fix the witness', '/work/ledger', 'main', 'opus', '', 0, 100.5, 200.25),
             ('studio', 'studio', 'codex', 'b', null, null, '/work/ledger', null, null, null, 1, null, null);",
    )
    .unwrap();
    db
}

fn add(db: &Connection, values: &str) {
    db.execute_batch(&format!("insert into events (host, read_host, uid, harness, session, ts, kind, title, detail, tool_id, path, patch, model, tin, tout, tcr, tcw, cost, cost_kind, ms, snapshot, source, offset, extra) values {values}")).unwrap();
}

fn archive() -> (tempfile::TempDir, Archive) {
    let root = std::env::var_os("LEASH_BUILD_ROOT").map_or_else(std::env::temp_dir, PathBuf::from);
    let dir = tempfile::Builder::new()
        .prefix("leash-import-")
        .tempdir_in(root)
        .unwrap();
    let archive = Archive::open(dir.path()).unwrap();
    (dir, archive)
}

fn all(store: &mut Store) -> Vec<Record> {
    store
        .snapshot()
        .unwrap()
        .records_after(Cursor(0), 1000)
        .unwrap()
        .into_iter()
        .map(|s| s.record)
        .collect()
}

/// INV-04, and the counts an operator would check.
#[test]
fn importing_twice_adds_nothing_and_every_row_is_accounted_for() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let (_dir, archive) = archive();
    let old = old_store();
    add(&old, "
        ('studio', 'studio', 'u1', 'claude', 'a', 101.5, 'input', 'Prompt', 'go', null, null, null, null, 0, 0, 0, 0, null, null, 0, 0, 'a.jsonl', 0, null),
        ('studio', 'studio', 'u2', 'claude', 'a', 102.25, 'usage', 'opus', '', null, null, null, 'opus', 10, 20, 0, 0, 0.25, 'reported', 0, 0, 'a.jsonl', 90, null),
        ('studio', 'studio', 'u3', 'claude', 'a', 103, 'edit', 'Edit', 'x.rs', 't1', 'x.rs', '--- a' || char(10) || '+++ b', null, 0, 0, 0, 0, null, null, 0, 0, 'a.jsonl', 180, null),
        ('studio', 'studio', 'os1', '', '', 104, 'os', 'exec', 'cargo test', null, '/bin/cargo', null, null, 0, 0, 0, 0, null, null, 0, 0, 'spool-1', 5, '{\"pid\": 7}'),
        ('studio', 'studio', 'u4', 'claude', 'a', null, 'text', 'Claude', 'hi', null, null, null, null, 0, 0, 0, 0, null, null, 0, 0, 'a.jsonl', 200, null),
        ('studio', 'studio', 'u5', 'claude', 'a', 106, 'telepathy', 'x', '', null, null, null, null, 0, 0, 0, 0, null, null, 0, 0, 'a.jsonl', 300, null)");
    let seen: Timestamp = NOW.parse().unwrap();
    let first = import(&old, &mut store, &archive, 0, seen).unwrap();
    // Two sessions (one ended, so two records), six events: a patch makes a second record.
    assert_eq!((first.read, first.new, first.last), (8, 10, 6));
    assert_eq!(first.gaps.values().sum::<u64>(), 2, "{:?}", first.gaps);

    // Later, and by another run's clock: nothing is added, whatever `seen` says.
    let second = import(
        &old,
        &mut store,
        &archive,
        0,
        "2027-01-01T00:00:00Z".parse().unwrap(),
    )
    .unwrap();
    assert_eq!((second.read, second.new), (8, 0));
    // Going on from where it stopped reads nothing but what is new.
    add(&old, "('studio', 'studio', 'u6', 'claude', 'a', 107, 'text', 'Claude', 'done', null, null, null, null, 0, 0, 0, 0, null, null, 0, 0, 'a.jsonl', 400, null)");
    let third = import(&old, &mut store, &archive, first.last, seen).unwrap();
    assert_eq!((third.new, third.last), (1, 7));

    let mut kinds = |kind: Kind| all(&mut store).iter().filter(|r| r.kind == kind).count();
    assert_eq!(kinds(Kind::Gap), 2);
    assert_eq!(
        (
            kinds(Kind::Process),
            kinds(Kind::ToolCall),
            kinds(Kind::FsObservation)
        ),
        (1, 1, 1)
    );
}

/// A session watched live and imported later is the same records. The line is what the collector would
/// print for the stored row: blank and zero fields left out.
#[test]
fn an_imported_event_is_the_record_the_bridge_would_make() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let (_dir, archive) = archive();
    let old = old_store();
    add(&old, "('moved', 'studio', 'u2', 'claude', 'a', 1764772267.123456, 'usage', 'opus', '', null, null, null, 'opus', 10, 0, 5, 0, 0.1, 'reported', 12, 0, 'a.jsonl', 90, '{\"added\": 3}')");
    import(&old, &mut store, &archive, 0, NOW.parse().unwrap()).unwrap();
    let line = json!({
        "uid": "u2", "harness": "claude", "session": "a", "ts": 1764772267.123456, "kind": "usage",
        "title": "opus", "detail": "", "model": "opus", "tin": 10, "tcr": 5, "cost": 0.1,
        "cost_kind": "reported", "ms": 12, "source": "a.jsonl", "offset": 90, "added": 3,
    });
    let event: Event = serde_json::from_value(line).unwrap();
    let bridged = event
        .into_records(
            legacy_host_id("studio").unwrap(),
            "2026-12-03T15:00:00Z".parse().unwrap(),
        )
        .unwrap()
        .primary
        .seal()
        .unwrap();
    let imported = all(&mut store)
        .into_iter()
        .find(|r| r.kind == Kind::Usage)
        .unwrap();
    assert_eq!(imported.id(), bridged.id());
}

/// A row whose identity decodes but whose payload will not (a blob where the collector wrote text)
/// becomes a gap named by that identity, and the row after it is still read: a decode fault on one
/// event never aborts the import or swallows the next event (r33 finding 1).
#[test]
fn a_payload_that_will_not_decode_becomes_a_gap_and_the_next_row_is_read() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let (_dir, archive) = archive();
    let old = old_store();
    // First a valid-identity text event whose `detail` column is a blob, then an ordinary text event.
    old.execute_batch(
        "insert into events (read_host, host, uid, harness, session, ts, kind, title, detail, source, offset)
             values ('studio', 'studio', 'u1', 'claude', 'a', 101.0, 'text', 'Claude', X'FF', 'a.jsonl', 0);
         insert into events (read_host, host, uid, harness, session, ts, kind, title, detail, source, offset)
             values ('studio', 'studio', 'u2', 'claude', 'a', 102.0, 'text', 'Claude', 'hello', 'a.jsonl', 10);",
    )
    .unwrap();
    let report = import(&old, &mut store, &archive, 0, NOW.parse().unwrap()).unwrap();
    // Two sessions and both events were read: the blob row did not abort the import.
    assert_eq!(report.read, 4);
    assert_eq!(
        report.gaps.values().sum::<u64>(),
        1,
        "the blob row is one gap: {:?}",
        report.gaps
    );
    let records = all(&mut store);
    assert_eq!(
        records.iter().filter(|r| r.kind == Kind::Gap).count(),
        1,
        "the blob row became exactly one gap"
    );
    // Three session records (a: seen+ended, b: seen), one gap, and one record for the valid event.
    assert_eq!(
        records.len(),
        5,
        "the valid event after the blob row was read and stored"
    );
}

/// A session history larger than one page is imported whole: the session scan pages by rowid and
/// drops each statement before writing, so more sessions than one page still all arrive (r33
/// finding 2).
#[test]
fn a_session_history_larger_than_one_page_is_imported_whole() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let (_dir, archive) = archive();
    let old = Connection::open_in_memory().unwrap();
    old.execute_batch(
        "create table sessions (host text, read_host text, harness text, id text, parent text, title text,
             cwd text, branch text, model text, origin text, live integer, started real, updated real);
         create table events (n integer primary key, host text, read_host text, uid text, harness text,
             session text, ts real, kind text, title text, detail text, tool_id text, path text, patch text,
             model text, tin integer, tout integer, tcr integer, tcw integer, cost real, cost_kind text,
             ms integer, snapshot integer, source text, offset integer, extra text);
         with recursive n(i) as (select 1 union all select i + 1 from n where i < 2001)
         insert into sessions (read_host, host, harness, id, live)
             select 'h', 'h', 'claude', 'sess-' || i, 1 from n;",
    )
    .unwrap();
    let report = import(&old, &mut store, &archive, 0, NOW.parse().unwrap()).unwrap();
    // 2001 is more than one page (STEP = 2000); every session is read and stored across both pages.
    assert_eq!(report.read, 2001, "every session across both pages is read");
    assert_eq!(report.new, 2001, "every session's record is stored");
}
