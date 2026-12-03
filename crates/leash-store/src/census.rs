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
    let last: i64 = db.query_row("select coalesce(max(n), 0) from events", [], |r| r.get(0))?;
    let mut named = BTreeSet::new();
    let mut after = 0;
    while after < last {
        // Each step is a statement of its own, so the write-ahead log can be folded in between.
        let mut step = db.prepare(
            "select coalesce(read_host, host), coalesce(harness, ''), coalesce(session, ''), kind, count(*)
             from events where n > ?1 and n <= ?2 group by 1, 2, 3, 4",
        )?;
        let counted = step
            .query_map([after, after + STEP], |row| {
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
        after += STEP;
    }
    census.orphans = named.difference(&census.sessions).cloned().collect();
    Ok(census)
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
    /// (host, harness) to how many sessions are in both stores, and in the old store only.
    pub rows: BTreeMap<(String, String), (u64, u64)>,
    /// Sessions the archive holds and the old store never read, by machine.
    pub archive_only: BTreeMap<String, u64>,
}

/// Set the old store against the archive. A subagent's lines carry its parent's session id in the
/// archive, so a session is matched by the part before the slash.
pub fn reconcile(legacy: &Census, archive: &Catalogue) -> Reconciled {
    let held_ids: BTreeSet<&str> = archive.keys().map(|(_, id)| id.as_str()).collect();
    let mut known: BTreeSet<&str> = BTreeSet::new();
    let mut out = Reconciled::default();
    for session in &legacy.sessions {
        let root = session.id.split('/').next().unwrap_or_default();
        let held = held_ids.contains(root);
        if held {
            known.insert(root);
        }
        let row = out
            .rows
            .entry((session.host.clone(), session.harness.clone()))
            .or_default();
        if held {
            row.0 += 1;
        } else {
            row.1 += 1;
        }
    }
    for (machine, id) in archive.keys() {
        if !known.contains(id.as_str()) {
            *out.archive_only.entry(machine.clone()).or_default() += 1;
        }
    }
    out
}
