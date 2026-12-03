//! Run one collector page and publish its records and checkpoint together.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::num::NonZeroUsize;
use std::process::Command;

use leash_model::{
    Draft, Grade, HostId, Kind, Plane, Producer, Record, RecordId, Ref, RefKind, SealError,
    SessionId, Subject, Surface, Timestamp,
};
use leash_store::{Archive, CustodyError};
use serde_json::{json, Map, Value};

use crate::checkpoint::{Checkpoint, CheckpointError, CollectorStore, LiveSessions};
use crate::collector::{
    collector_time, ingest_child, Backup, BridgeTransaction, IngestError, RunOutcome, Session,
    SourceCursor, Update,
};
use crate::process::{start_collector, StartError};

#[derive(Debug, thiserror::Error)]
pub enum CollectError {
    #[error(transparent)]
    Checkpoint(#[from] CheckpointError),
    #[error(transparent)]
    Start(#[from] StartError),
    #[error(transparent)]
    Ingest(#[from] IngestError<PageError>),
}

#[derive(Debug, thiserror::Error)]
pub enum PageError {
    #[error(transparent)]
    Checkpoint(#[from] CheckpointError),
    #[error(transparent)]
    Custody(#[from] CustodyError),
    #[error(transparent)]
    Record(#[from] SealError),
}

pub fn collect_page(
    store: &mut CollectorStore,
    archive: &Archive,
    command: Command,
    options: Map<String, Value>,
    frame_limit: NonZeroUsize,
    seen: Timestamp,
) -> Result<RunOutcome, CollectError> {
    let checkpoint = store.begin_page()?;
    let observe_live = options.get("archives_only").and_then(Value::as_bool) != Some(true);
    let child = start_collector(command, options, checkpoint.positions())?;
    let host = store.host().clone();
    let page = Page {
        store,
        archive,
        checkpoint,
        host: &host,
        seen,
        observe_live,
        records: Vec::new(),
        gap_keys: BTreeMap::new(),
        cursors: Vec::new(),
        reported_live: LiveSessions::new(),
        completed_adapters: BTreeSet::new(),
    };
    Ok(ingest_child(child, frame_limit, page, &host, seen)?)
}

struct Page<'a> {
    store: &'a mut CollectorStore,
    archive: &'a Archive,
    checkpoint: Checkpoint,
    host: &'a HostId,
    seen: Timestamp,
    observe_live: bool,
    records: Vec<Record>,
    gap_keys: BTreeMap<RecordId, RecordId>,
    cursors: Vec<SourceCursor>,
    reported_live: LiveSessions,
    completed_adapters: BTreeSet<String>,
}

impl BridgeTransaction for Page<'_> {
    type Error = PageError;

    fn stage(&mut self, update: Update) -> Result<(), Self::Error> {
        match update {
            Update::Session(session) => self.stage_session(session)?,
            Update::Event(event) => {
                self.records.push(event.primary.seal()?);
                if let Some(edit) = event.edit {
                    let mut draft = edit.observation;
                    if let Some(patch) = edit.patch {
                        let kept =
                            self.archive
                                .keep(self.host, "collector patch", patch.as_bytes())?;
                        draft.raw = Some(kept.whole());
                        draft.grade = Grade::Held;
                    }
                    self.records.push(draft.seal()?);
                }
            }
            Update::Backup(backup) => self.stage_backup(backup)?,
            Update::Cursor(cursor) => self.cursors.push(cursor),
            Update::Gap(draft) => self.stage_undated_gap(*draft)?,
            Update::RunComplete { adapters } => self.completed_adapters.extend(adapters),
        }
        Ok(())
    }

    fn commit(mut self) -> Result<(), Self::Error> {
        let live = if self.observe_live {
            Some(self.finish_sessions()?)
        } else {
            None
        };
        self.store.commit_run(
            self.checkpoint,
            self.records,
            self.cursors,
            live,
            self.gap_keys,
        )?;
        Ok(())
    }
}

impl Page<'_> {
    fn stage_session(&mut self, session: Session) -> Result<(), PageError> {
        let Session {
            harness,
            id,
            mut details,
        } = session;
        let updated = time(details.get("updated"));
        let started = time(details.get("started"));
        if self.observe_live && details.get("live").and_then(Value::as_bool) == Some(true) {
            self.reported_live
                .entry(harness.clone())
                .or_default()
                .insert(id.clone());
        }
        let parent = details
            .get("parent")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty());
        let mut draft = observation(
            self.host,
            self.seen,
            &harness,
            &id,
            updated.or(started),
            Kind::Life,
            Plane::World,
        );
        if let Some(parent) = parent {
            draft.refs.push(Ref {
                kind: RefKind::PartOf,
                to: SessionId::of(&harness, parent, self.host).into(),
            });
        }
        details.insert("harness".into(), Value::String(harness));
        details.insert("id".into(), Value::String(id));
        details.insert("event".into(), Value::String("seen".into()));
        draft.body = Value::Object(details);
        if updated.or(started).is_none() {
            mark_gap(&mut draft, "session timestamp missing");
            self.stage_undated_gap(draft)?;
        } else {
            self.records.push(draft.seal()?);
        }
        Ok(())
    }

    fn stage_backup(&mut self, backup: Backup) -> Result<(), PageError> {
        let Backup {
            uid,
            harness,
            session,
            path,
            mut details,
        } = backup;
        let at = time(details.get("ts"));
        let blob = details.remove("blob");
        let existed = details.get("existed").and_then(Value::as_bool);
        details.insert("uid".into(), Value::String(uid));
        details.insert("path".into(), Value::String(path));
        details.insert("harness".into(), Value::String(harness.clone()));
        details.entry("source").or_insert(json!("harness_backup"));
        let mut draft = observation(
            self.host,
            self.seen,
            &harness,
            &session,
            at,
            Kind::FsObservation,
            Plane::World,
        );
        draft.body = Value::Object(details);
        if let Some(path) = blob
            .as_ref()
            .and_then(Value::as_str)
            .filter(|path| !path.is_empty())
        {
            match open_backup(path) {
                Some(file) => {
                    draft.raw = Some(self.archive.keep(self.host, path, file)?.whole());
                    draft.grade = Grade::Held;
                }
                None => mark_gap(&mut draft, "harness backup could not be read"),
            }
        } else if existed != Some(false) {
            mark_gap(&mut draft, "harness backup has no location");
        }
        if at.is_none() && draft.grade != Grade::Gap {
            mark_gap(&mut draft, "backup timestamp missing");
        }
        if at.is_none() {
            self.stage_undated_gap(draft)?;
        } else {
            self.records.push(draft.seal()?);
        }
        Ok(())
    }

    fn stage_undated_gap(&mut self, mut draft: Draft) -> Result<(), SealError> {
        let seen = draft.at;
        // Use a fixed timestamp only for the deduplication key. The stored
        // gap keeps the time when the collector first observed it.
        draft.at = Timestamp::from_unix_micros(0).unwrap();
        let key = draft.clone().seal()?.id().clone();
        draft.at = seen;
        let record = draft.seal()?;
        if self.gap_keys.insert(record.id().clone(), key).is_none() {
            self.records.push(record);
        }
        Ok(())
    }

    fn finish_sessions(&mut self) -> Result<LiveSessions, PageError> {
        let mut live = self.checkpoint.live_sessions.clone();
        for harness in std::mem::take(&mut self.completed_adapters) {
            let seen = self.reported_live.remove(&harness).unwrap_or_default();
            let previously_live = live.remove(&harness).unwrap_or_default();
            for id in previously_live.difference(&seen) {
                let mut ended = observation(
                    self.host,
                    self.seen,
                    &harness,
                    id,
                    Some(self.seen),
                    Kind::Life,
                    Plane::World,
                );
                ended.body =
                    json!({ "harness": harness, "id": id, "event": "ended", "live": false });
                self.records.push(ended.seal()?);
            }
            if !seen.is_empty() {
                live.insert(harness, seen);
            }
        }
        for (harness, reported) in std::mem::take(&mut self.reported_live) {
            live.entry(harness).or_default().extend(reported);
        }
        Ok(live)
    }
}

fn open_backup(path: &str) -> Option<File> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    File::open(path).ok()
}

fn time(value: Option<&Value>) -> Option<Timestamp> {
    let value = value?;
    if let Some(seconds) = value.as_f64() {
        return collector_time(seconds);
    }
    let text = value.as_str()?;
    text.parse()
        .ok()
        .or_else(|| collector_time(text.parse().ok()?))
}

fn mark_gap(draft: &mut Draft, what: &str) {
    draft.kind = Kind::Gap;
    draft.plane = Plane::Proof;
    draft.grade = Grade::Gap;
    draft.body["what"] = Value::String(what.into());
}

fn observation(
    host: &HostId,
    seen: Timestamp,
    harness: &str,
    session: &str,
    at: Option<Timestamp>,
    kind: Kind,
    plane: Plane,
) -> Draft {
    Draft {
        kind,
        plane,
        at: at.unwrap_or(seen),
        seen,
        host: host.clone(),
        producer: Producer {
            surface: Surface::Transcript,
            key: None,
        },
        subject: Subject {
            session: Some(SessionId::of(harness, session, host)),
            ..Subject::default()
        },
        body: Value::Null,
        refs: Vec::new(),
        raw: None,
        source: None,
        grade: Grade::Observed,
        receipt: None,
    }
}
