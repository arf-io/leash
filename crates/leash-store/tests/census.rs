//! The old stores counted and set against each other, on stores made by hand.

use leash_store::census::{catalogue, legacy, reconcile, Catalogue, CensusError, Match, Session};
use rusqlite::Connection;

mod support;

fn session(host: &str, harness: &str, id: &str) -> Session {
    Session {
        host: host.into(),
        harness: harness.into(),
        id: id.into(),
    }
}

/// The tables the first attempt made, with the columns the census reads, and no others.
fn old_store(sessions: &str, events: &str) -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(&format!(
        "create table sessions (host text, read_host text, harness text, id text);
         create table events (n integer primary key, host text, read_host text, harness text,
                              session text, kind text);
         insert into sessions values {sessions};
         insert into events (host, read_host, harness, session, kind) values {events};"
    ))
    .unwrap();
    db
}

#[test]
fn every_session_and_event_is_counted_where_it_was_read() {
    let db = old_store(
        // Assigned to another host later: the one that read it is the one that counts.
        "('moved', 'studio', 'claude', 'a'), ('studio', 'studio', 'codex', 'b'),
         ('studio', null, 'claude', 'a/agent1')",
        "('moved', 'studio', 'claude', 'a', 'input'), ('moved', 'studio', 'claude', 'a', 'text'),
         ('moved', 'studio', 'claude', 'a', 'text'),  ('studio', 'studio', 'codex', 'b', 'usage'),
         ('studio', 'studio', 'codex', 'gone', 'input'), ('studio', 'studio', 'codex', null, 'os'),
         ('studio', 'studio', 'codex', 'b', 'telepathy')",
    );
    let census = legacy(&db).unwrap();
    assert_eq!(census.sessions.len(), 3);
    assert!(census.sessions.contains(&session("studio", "claude", "a")));
    let texts = census.events[&("studio".into(), "claude".into(), "text".into())];
    assert_eq!(texts, 2);
    assert_eq!(
        census.events[&("studio".into(), "codex".into(), "os".into())],
        1
    );
    // Named by events and by nothing else, and a kind no rule knows: both are reported, not dropped.
    assert_eq!(
        census.orphans.into_iter().collect::<Vec<_>>(),
        [session("studio", "codex", "gone")]
    );
    assert_eq!(census.unknown_kinds["telepathy"], 1);
}

/// The table is read in steps, so a store larger than one is counted whole and once.
#[test]
fn a_store_larger_than_one_step_is_counted_once() {
    let db = old_store(
        "('h', 'h', 'claude', 'a')",
        "('h', 'h', 'claude', 'a', 'input')",
    );
    db.execute_batch(
        "with recursive n(i) as (select 1 union all select i + 1 from n where i < 120000)
         insert into events (host, read_host, harness, session, kind)
         select 'h', 'h', 'claude', 'a', 'text' from n;
         -- Rows removed long ago leave holes in the key.
         delete from events where n between 60000 and 70000;",
    )
    .unwrap();
    let census = legacy(&db).unwrap();
    let all: u64 = census.events.values().sum();
    let left: i64 = db
        .query_row("select count(*) from events", [], |r| r.get(0))
        .unwrap();
    assert_eq!(all as i64, left);
}

#[test]
fn a_database_that_is_not_the_old_store_is_refused() {
    let db = Connection::open_in_memory().unwrap();
    assert!(matches!(legacy(&db), Err(CensusError::NoTable("sessions"))));
}

#[test]
fn the_archive_is_set_against_the_old_store() {
    let test = support::Database::new();
    let mut client = test.client();
    client
        .batch_execute(
            "create schema leash;
             create table leash.manifests (digest text, machine text);
             create table leash.files (manifest text, artifact text);
             create table leash.documents (id text, session_id text);
             create table leash.records (artifact text, document text);
             insert into leash.manifests values ('m1', 'studio'), ('m2', 'forge');
             insert into leash.files values ('m1', 'a1'), ('m2', 'a2'), ('m2', 'a1');
             insert into leash.documents values ('d1', 'a'), ('d2', 'a'), ('d3', 'lost'), ('d4', null);
             insert into leash.records values ('a1', 'd1'), ('a1', 'd2'), ('a2', 'd3'), ('a2', 'd4');",
        )
        .unwrap();
    let archive = catalogue(&mut client).unwrap();
    assert_eq!(archive[&("studio".into(), "a".into())], 2);
    assert_eq!(archive[&("forge".into(), "lost".into())], 1);

    let census = legacy(&old_store(
        "('studio', 'studio', 'claude', 'a'), ('studio', 'studio', 'claude', 'a/agent1'),
         ('studio', 'studio', 'codex', 'never-archived')",
        "('studio', 'studio', 'claude', 'a', 'input')",
    ))
    .unwrap();
    let compared = reconcile(&census, &archive);
    // A subagent's session is found by its parent's id, and both are held on the very host that read
    // them, so both are exact matches.
    assert_eq!(
        compared.rows[&("studio".into(), "claude".into())],
        Match {
            exact: 2,
            possible: 0,
            old_only: 0,
        }
    );
    assert_eq!(
        compared.rows[&("studio".into(), "codex".into())],
        Match {
            exact: 0,
            possible: 0,
            old_only: 1,
        }
    );
    // forge holds `lost`, which the old store never read anywhere: archive-only. forge also holds a
    // copy of `a`, read only on studio: kept apart as a possible reverse match, not dropped.
    assert_eq!(compared.archive_only["forge"], 1);
    assert_eq!(compared.archive_elsewhere["forge"], 1);
}

/// A bare session id the archive holds only on another machine is a possible match, not a held one,
/// until the host and machine names are known to line up.
#[test]
fn a_bare_id_on_another_machine_is_only_a_possible_match() {
    let mut archive = Catalogue::new();
    // The archive keeps the `shared` session on studio alone.
    archive.insert(("studio".into(), "shared".into()), 3);
    let census = legacy(&old_store(
        // Two machines read a session with the same id.
        "('studio', 'studio', 'claude', 'shared'), ('forge', 'forge', 'claude', 'shared')",
        "('studio', 'studio', 'claude', 'shared', 'input')",
    ))
    .unwrap();
    let compared = reconcile(&census, &archive);
    // Studio's copy is held where it was read; forge's is only possibly the same session.
    assert_eq!(
        compared.rows[&("studio".into(), "claude".into())],
        Match {
            exact: 1,
            possible: 0,
            old_only: 0,
        }
    );
    assert_eq!(
        compared.rows[&("forge".into(), "claude".into())],
        Match {
            exact: 0,
            possible: 1,
            old_only: 0,
        }
    );
    // The old store read `shared`, so studio's archived copy is not archive-only, and there is no
    // copy on an unmatched machine.
    assert!(compared.archive_only.is_empty());
    assert!(compared.archive_elsewhere.is_empty());
}

/// An archive copy of a session on a machine the old store did not read it on must be kept as a
/// possible reverse match, not folded away because another machine's copy matched exactly.
#[test]
fn an_archive_copy_on_an_unmatched_machine_is_a_possible_reverse_match() {
    let mut archive = Catalogue::new();
    // Both machines' archives hold `shared`; the old store read it on studio only.
    archive.insert(("studio".into(), "shared".into()), 1);
    archive.insert(("forge".into(), "shared".into()), 1);
    let census = legacy(&old_store(
        "('studio', 'studio', 'claude', 'shared')",
        "('studio', 'studio', 'claude', 'shared', 'input')",
    ))
    .unwrap();
    let compared = reconcile(&census, &archive);
    // studio's is the exact match.
    assert_eq!(
        compared.rows[&("studio".into(), "claude".into())],
        Match {
            exact: 1,
            possible: 0,
            old_only: 0,
        }
    );
    // forge's copy of the same id is not archive-only, and not dropped: it is a possible reverse match.
    assert!(compared.archive_only.is_empty());
    assert_eq!(compared.archive_elsewhere["forge"], 1);
}
