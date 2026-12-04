//! What the old stores hold, counted before anything is imported.
//!
//! The first attempt kept sessions and events in SQLite, and the archive's catalogue in PostgreSQL.
//! Both must be accounted for: an import that quietly loses a session is worse than one that fails. So
//! the counts are taken first, per host and harness, and set against each other (and, after an import,
//! against what was imported).
//!
//! Counts are read in short steps of the event table's own key. One long read would hold the old
//! store's write-ahead log open for as long as it took.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension};

/// Rows of the event table read in one step.
const STEP: i64 = 50_000;

/// The kinds of event the first attempt wrote, and what they become (design/DATA-MODEL.md, section 8).
/// Anything else is reported: an importer that dropped it would lose history.
pub const KNOWN_KINDS: [&str; 11] = [
    "input", "text", "thinking", "tool", "result", "edit", "usage", "policy", "plan", "life", "os",
];

/// One session, by the host that read it. A subagent's session belongs to its parent.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Session {
    pub host: String,
    pub harness: String,
    pub id: String,
}

/// What a store holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Census {
    pub sessions: BTreeSet<Session>,
    /// Events by (host, harness, kind).
    pub events: BTreeMap<(String, String, String), u64>,
    /// Sessions that events name and the session table does not.
    pub orphans: BTreeSet<Session>,
    /// Kinds that no rule turns into a record, with how many there are.
    pub unknown_kinds: BTreeMap<String, u64>,
}

#[derive(Debug, thiserror::Error)]
pub enum CensusError {
    #[error("the old store: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("the catalogue: {0}")]
    Catalogue(#[from] postgres::Error),
    #[error("the old store has no {0} table; this is not the database that was expected")]
    NoTable(&'static str),
}

/// Count the first attempt's store. It is opened by the caller, read-only.
pub fn legacy(db: &Connection) -> Result<Census, CensusError> {
    for table in ["sessions", "events"] {
        let found: Option<i64> = db
            .query_row(
                "select 1 from sqlite_master where type = 'table' and name = ?1",
                [table],
                |row| row.get(0),
            )
            .optional()?;
        if found.is_none() {
            return Err(CensusError::NoTable(table));
        }
    }
    let mut census = Census::default();
    let mut rows = db.prepare("select coalesce(read_host, host), harness, id from sessions")?;
    for session in rows.query_map([], |row| {
        Ok(Session {
            host: row.get(0)?,
            harness: row.get(1)?,
            id: row.get(2)?,
        })
    })? {
        census.sessions.insert(session?);
    }
    // The key to count up to, read before counting begins. A writer that commits after this is
    // left for the next census, so the counts match the sessions sampled just above.
    let watermark: i64 =
        db.query_row("select coalesce(max(n), 0) from events", [], |r| r.get(0))?;
    count_events(db, watermark, &mut census)?;
    Ok(census)
}

/// Count the event table up to `watermark`, in steps, so the write-ahead log can be folded in
/// between. The final page is bounded by the captured maximum, not by `after + STEP`, so a record
/// committed after the watermark was read is never counted against sessions sampled before it.
fn count_events(db: &Connection, watermark: i64, census: &mut Census) -> Result<(), CensusError> {
    let mut named = BTreeSet::new();
    let mut after = 0;
    while after < watermark {
        let upper = (after + STEP).min(watermark);
        let mut step = db.prepare(
            "select coalesce(read_host, host), coalesce(harness, ''), coalesce(session, ''), kind, count(*)
             from events where n > ?1 and n <= ?2 group by 1, 2, 3, 4",
        )?;
        let counted = step
            .query_map([after, upper], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    row.get::<_, i64>(4)? as u64,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (host, harness, session, kind, count) in counted {
            if !session.is_empty() {
                named.insert(Session {
                    host: host.clone(),
                    harness: harness.clone(),
                    id: session,
                });
            }
            if KNOWN_KINDS.contains(&kind.as_str()) {
                *census.events.entry((host, harness, kind)).or_default() += count;
            } else {
                *census.unknown_kinds.entry(kind).or_default() += count;
            }
        }
        after = upper;
    }
    census.orphans = named.difference(&census.sessions).cloned().collect();
    Ok(())
}

/// What one machine's archive says about sessions: how many documents it holds for each session id.
pub type Catalogue = BTreeMap<(String, String), u64>;

/// Count the archive's catalogue: documents by (machine, session id).
pub fn catalogue(db: &mut postgres::Client) -> Result<Catalogue, CensusError> {
    Ok(db
        .query(
            "select m.machine, d.session_id, count(distinct d.id)
             from leash.documents d
             join leash.records r on r.document = d.id
             join leash.files f on f.artifact = r.artifact
             join leash.manifests m on m.digest = f.manifest
             where d.session_id is not null
             group by 1, 2",
            &[],
        )?
        .iter()
        .map(|row| ((row.get(0), row.get(1)), row.get::<_, i64>(2) as u64))
        .collect())
}

/// Where each session's history is, per host and harness.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reconciled {
    /// (host, harness) to how its old-store sessions line up with the archive.
    pub rows: BTreeMap<(String, String), Match>,
    /// Sessions the archive holds and the old store never read, by machine.
    pub archive_only: BTreeMap<String, u64>,
}

/// How a host and harness's old-store sessions line up with the archive.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Match {
    /// The archive holds this session's id on this very machine.
    pub exact: u64,
    /// The archive holds this session's id, but only on another machine. The old store's host and
    /// the archive's machine are not yet known to be the same name, so this is a possible match,
    /// not a held one: the importer must not treat it as already kept.
    pub possible: u64,
    /// No machine's archive holds this session's id.
    pub old_only: u64,
}

/// Set the old store against the archive. A subagent's lines carry its parent's session id in the
/// archive, so a session is matched by the part before the slash. A bare id that appears only on a
/// different machine is a possible match, not a held one, until evidence says the real host and
/// machine names are the same thing.
pub fn reconcile(legacy: &Census, archive: &Catalogue) -> Reconciled {
    // Which machines' archives hold each session id.
    let mut machines: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (machine, id) in archive.keys() {
        machines
            .entry(id.as_str())
            .or_default()
            .insert(machine.as_str());
    }
    let mut matched: BTreeSet<&str> = BTreeSet::new();
    let mut out = Reconciled::default();
    for session in &legacy.sessions {
        let root = session.id.split('/').next().unwrap_or_default();
        let row = out
            .rows
            .entry((session.host.clone(), session.harness.clone()))
            .or_default();
        match machines.get(root) {
            Some(on) if on.contains(session.host.as_str()) => {
                row.exact += 1;
                matched.insert(root);
            }
            Some(_) => {
                row.possible += 1;
                matched.insert(root);
            }
            None => row.old_only += 1,
        }
    }
    for (machine, id) in archive.keys() {
        if !matched.contains(id.as_str()) {
            *out.archive_only.entry(machine.clone()).or_default() += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A writer that commits after the watermark is read must not be counted: the final page is
    /// bounded by the captured maximum, not by `after + STEP`. Reproduces the stale-watermark race
    /// by capturing the maximum and then appending a newer row before the count runs.
    #[test]
    fn a_record_past_the_watermark_is_not_counted() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "create table events (n integer primary key, host text, read_host text, harness text,
                                  session text, kind text);
             insert into events (n, host, harness, session, kind) values (1, 'h', 'claude', 'a', 'text');",
        )
        .unwrap();
        let watermark: i64 = db
            .query_row("select coalesce(max(n), 0) from events", [], |r| r.get(0))
            .unwrap();
        // The writer commits a new row after the watermark was captured.
        db.execute(
            "insert into events (n, host, harness, session, kind) values (2, 'h', 'claude', 'a', 'text')",
            [],
        )
        .unwrap();
        let mut census = Census::default();
        count_events(&db, watermark, &mut census).unwrap();
        assert_eq!(
            census.events.values().sum::<u64>(),
            1,
            "a row committed past the watermark was counted"
        );
    }
}
