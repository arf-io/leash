//! Commit a collector page and its source positions in the same database transaction.

use std::collections::{BTreeMap, BTreeSet};

use leash_model::{HostId, Record, RecordId};
use leash_store::{Appended, Store, StoreError};

use crate::collector::SourceCursor;

const SCHEMA: &str = "
    create table if not exists leash.collector_checkpoint (
        host text primary key,
        revision bigint not null check (revision > 0),
        cursors jsonb not null,
        live_sessions jsonb not null
    );
    create table if not exists leash.collector_gap (
        host text not null,
        identity text not null,
        primary key (host, identity)
    )";

pub(crate) type LiveSessions = BTreeMap<String, BTreeSet<String>>;

#[derive(Debug, thiserror::Error)]
pub enum CheckpointError {
    #[error("could not append the collector page")]
    Append(#[from] StoreError),
    #[error("could not read or save collector positions")]
    Database(#[from] leash_store::postgres::Error),
    #[error("collector positions could not be decoded or encoded")]
    Encoding(#[from] serde_json::Error),
    #[error("collector positions changed while the page was being read")]
    Stale,
}

/// The positions supplied to one collector invocation.
pub struct Checkpoint {
    host: HostId,
    revision: i64,
    positions: BTreeMap<String, SourceCursor>,
    pub(crate) live_sessions: LiveSessions,
}

impl Checkpoint {
    pub fn positions(&self) -> impl Iterator<Item = &SourceCursor> {
        self.positions.values()
    }
}

/// Store-side collector state for the host from which the collector reads.
pub struct CollectorStore {
    store: Store,
    host: HostId,
    next: Option<Checkpoint>,
}

impl CollectorStore {
    pub fn new(mut store: Store, host: HostId) -> Result<Self, CheckpointError> {
        let mut batch = store.batch()?;
        batch.transaction().batch_execute(SCHEMA)?;
        batch.commit()?;
        Ok(Self {
            store,
            host,
            next: None,
        })
    }

    pub fn checkpoint(&mut self) -> Result<Checkpoint, CheckpointError> {
        let mut batch = self.store.batch()?;
        let row = batch.transaction().query_opt(
            "select revision, cursors::text, live_sessions::text
             from leash.collector_checkpoint where host = $1",
            &[&self.host.as_str()],
        )?;
        batch.commit()?;
        let (revision, positions, live_sessions) = match row {
            Some(row) => (
                row.get(0),
                serde_json::from_str(row.get(1))?,
                serde_json::from_str(row.get(2))?,
            ),
            None => (0, BTreeMap::new(), LiveSessions::new()),
        };
        Ok(Checkpoint {
            host: self.host.clone(),
            revision,
            positions,
            live_sessions,
        })
    }

    pub(crate) fn host(&self) -> &HostId {
        &self.host
    }

    /// Reuse the last committed positions. The append checks their revision
    /// again in case another collector committed between runs.
    pub(crate) fn begin_page(&mut self) -> Result<Checkpoint, CheckpointError> {
        match self.next.take() {
            Some(checkpoint) => Ok(checkpoint),
            None => self.checkpoint(),
        }
    }

    /// Commit only after the collector finishes successfully. A stale page is
    /// refused in full so reaching an older offset cannot rewind another run.
    pub fn append_page(
        &mut self,
        checkpoint: Checkpoint,
        records: &[Record],
        cursors: Vec<SourceCursor>,
    ) -> Result<Appended, CheckpointError> {
        self.commit_run(checkpoint, records.to_vec(), cursors, None, BTreeMap::new())
    }

    pub(crate) fn commit_run(
        &mut self,
        checkpoint: Checkpoint,
        mut records: Vec<Record>,
        cursors: Vec<SourceCursor>,
        live_sessions: Option<LiveSessions>,
        mut gap_keys: BTreeMap<RecordId, RecordId>,
    ) -> Result<Appended, CheckpointError> {
        self.next = None;
        if checkpoint.host != self.host {
            return Err(CheckpointError::Stale);
        }
        let mut positions = checkpoint.positions;
        let updates: BTreeMap<_, _> = cursors
            .into_iter()
            .map(|cursor| (cursor.source.clone(), cursor))
            .collect();
        let positions_changed = updates
            .iter()
            .any(|(source, cursor)| positions.get(source) != Some(cursor));
        let live_changed = live_sessions
            .as_ref()
            .is_some_and(|sessions| *sessions != checkpoint.live_sessions);
        let changed = positions_changed || live_changed;
        let live_sessions = live_sessions.unwrap_or(checkpoint.live_sessions);
        let state = if changed {
            positions.extend(updates);
            Some((
                serde_json::to_string(&positions)?,
                serde_json::to_string(&live_sessions)?,
            ))
        } else {
            None
        };

        let mut batch = self.store.batch()?;
        let tx = batch.transaction();
        let current = tx.query_opt(
            "select revision from leash.collector_checkpoint where host = $1",
            &[&self.host.as_str()],
        )?;
        if current.map_or(0, |row| row.get::<_, i64>(0)) != checkpoint.revision {
            return Err(CheckpointError::Stale);
        }
        if let Some((positions, sessions)) = state {
            tx.execute(
                "insert into leash.collector_checkpoint (host, revision, cursors, live_sessions)
                 values ($1, 1, $2::text::jsonb, $3::text::jsonb)
                 on conflict (host) do update set
                     revision = collector_checkpoint.revision + 1,
                     cursors = excluded.cursors,
                     live_sessions = excluded.live_sessions",
                &[&self.host.as_str(), &positions, &sessions],
            )?;
        }
        if !gap_keys.is_empty() {
            let mut new = Vec::with_capacity(records.len());
            for record in records {
                if let Some(key) = gap_keys.remove(record.id()) {
                    let inserted = tx.execute(
                        "insert into leash.collector_gap (host, identity) values ($1, $2)
                         on conflict do nothing",
                        &[&self.host.as_str(), &key.as_str()],
                    )?;
                    if inserted == 0 {
                        continue;
                    }
                }
                new.push(record);
            }
            records = new;
        }
        batch.append(&records)?;
        let appended = batch.commit()?;
        self.next = Some(Checkpoint {
            host: checkpoint.host,
            revision: checkpoint.revision + i64::from(changed),
            positions,
            live_sessions,
        });
        Ok(appended)
    }
}
