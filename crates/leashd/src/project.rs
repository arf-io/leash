use leash_api::{
    FileObservation, FileVersion, GraphPage, Query, QueryResult, RecordDetail, RecordLink,
    RecordLinks, RecordSummary, RecordText, Refusal, Surface,
};
use leash_model::{FileId, Grade, Kind, Record, RecordId, RefKind};
use leash_store::{Archive, Cursor, Snapshot};
use serde_json::Value;

use crate::agent::{read_agent, read_sessions};
use crate::feed::{display_text, read_feed};
use crate::pack::read_pack;

pub fn project_view(
    snapshot: &mut Snapshot<'_>,
    archive: &Archive,
    query: &Query,
    through: Cursor,
    pack_name: &str,
) -> Result<QueryResult, Refusal> {
    match query {
        Query::PackOverview { pack }
        | Query::PackLanes { pack, .. }
        | Query::Score { pack, .. }
        | Query::Moment { pack, .. } => read_pack(snapshot, query, pack, pack_name, through),
        Query::AgentOverview { agent, session } => read_agent(snapshot, agent, session, through),
        Query::AgentSessions { agent, window } => read_sessions(snapshot, agent, window, through),
        Query::Feed {
            session,
            feed,
            window,
        } => read_feed(snapshot, archive, session, feed, window, through),
        Query::RecordDetail { record } => record_detail(snapshot, archive, record, through),
        Query::OpenHolds { .. } => not_recorded(Surface::OpenHolds),
        Query::LedgerHead { .. } => not_recorded(Surface::LedgerHead),
        Query::FileEffects { call } => {
            let rows = snapshot
                .effects_for_call(call, through, 101)
                .map_err(|_| Refusal::Unavailable)?;
            let mut effects = Vec::new();
            for row in rows {
                let record = row.record;
                let owner = snapshot
                    .file_owner(record.id(), through)
                    .map_err(|_| Refusal::Unavailable)?;
                let observation = summarize(archive, &record);
                let text = |name| {
                    (observation.grade != Grade::Failed)
                        .then(|| display_text(&record, &[name]))
                        .flatten()
                        .map(str::to_owned)
                };
                effects.push(FileObservation {
                    file: (observation.grade != Grade::Failed && record.body["secret"] != true)
                        .then(|| file_identity(&record))
                        .flatten(),
                    operation: text("op"),
                    path: text("path"),
                    source: text("source"),
                    observation,
                    attribution: Some(owner),
                });
            }
            Ok(QueryResult::FileEffects(page(effects.into_iter(), 100)))
        }
        Query::Terminal { session } => read_feed(
            snapshot,
            archive,
            session,
            &leash_api::Feed::Terminal,
            &leash_api::Window {
                anchor: leash_api::Anchor::End,
                before: 80,
                after: 0,
            },
            through,
        ),
        Query::Linked { record } => {
            let id = record.clone().into();
            let anchor = snapshot
                .get(record)
                .map_err(|_| Refusal::Unavailable)?
                .filter(|row| row.cursor <= through)
                .ok_or(Refusal::NotFound)?;
            archive
                .check(&anchor.record)
                .map_err(|_| Refusal::Unavailable)?;
            let rows = snapshot
                .references_to(&id, None, None, through, 101)
                .map_err(|_| Refusal::Unavailable)?;
            let mut incoming = Vec::new();
            for row in rows {
                let from = summarize(archive, &row.record);
                incoming.extend(
                    row.record
                        .refs
                        .iter()
                        .filter(|edge| edge.to == id)
                        .map(|edge| RecordLink {
                            from: from.clone(),
                            kind: edge.kind,
                        }),
                );
                if incoming.len() > 100 {
                    break;
                }
            }
            Ok(QueryResult::Linked(RecordLinks {
                record: record.clone(),
                outgoing: anchor.record.refs.clone(),
                incoming: page(incoming.into_iter(), 100),
            }))
        }
        Query::Proof { record } => {
            let row = snapshot
                .get(record)
                .map_err(|_| Refusal::Unavailable)?
                .filter(|r| r.cursor <= through)
                .ok_or(Refusal::NotFound)?;
            let record = &row.record;
            let summary = summarize(archive, record);
            let digest = record
                .raw
                .as_ref()
                .filter(|_| summary.grade == Grade::Held && record.body["secret"] != true)
                .map(|r| r.slice.clone());
            Ok(QueryResult::Proof(leash_api::RecordProof {
                record: summary,
                source: record.producer.surface,
                bytes: record.raw.as_ref().map(|r| r.length),
                digest,
                sequence: record.receipt.as_ref().map(|r| r.sequence),
            }))
        }
        Query::Browse { limit, .. } | Query::Files { limit } => {
            if limit.get() > 100 {
                return Err(Refusal::InvalidWindow);
            }
            let rows = if let Query::Browse { kind, .. } = query {
                snapshot.browse(*kind, through, limit.get() + 1)
            } else {
                snapshot.browse_files(through, limit.get() + 1)
            }
            .map_err(|_| Refusal::Unavailable)?;
            Ok(QueryResult::Browse(page(
                rows.iter().map(|r| {
                    let record = &r.record;
                    let summary = summarize(archive, record);
                    let label = if summary.grade == Grade::Failed {
                        None
                    } else {
                        display_text(
                            record,
                            &["path", "branch", "commit", "title", "what", "text"],
                        )
                        .map(crate::feed::bounded)
                    };
                    let file = file_identity(record);
                    leash_api::BrowseEntry {
                        record: summary,
                        label,
                        file,
                    }
                }),
                usize::from(limit.get()),
            )))
        }
        Query::Strata { pack, limit } => {
            if *pack != leash_model::PackId::history() {
                return Err(Refusal::NotFound);
            }
            if limit.get() > 256 {
                return Err(Refusal::InvalidWindow);
            }
            let rows = snapshot
                .strata(through, limit.get() + 1)
                .map_err(|_| Refusal::Unavailable)?;
            Ok(QueryResult::Strata(page(
                rows.into_iter().map(|(row, agent, ordinal)| {
                    let r = row.record;
                    leash_api::StrataPoint {
                        record: r.id().clone(),
                        at: r.at,
                        kind: r.kind,
                        plane: r.plane,
                        captured_grade: r.grade,
                        grade: Some(checked_grade(archive, &r)),
                        agent: r.subject.agent.clone().or(agent),
                        ordinal,
                        session: r.subject.session.clone(),
                        refs: r.refs.iter().take(64).cloned().collect(),
                    }
                }),
                usize::from(limit.get()),
            )))
        }
        Query::SearchVector {
            model,
            vector,
            limit,
        } => {
            if limit.get() > 100
                || !(1..=2000).contains(&vector.len())
                || vector.iter().all(|n| *n == 0)
            {
                return Err(Refusal::InvalidSearch);
            }
            let rows = snapshot
                .search_vectors(model, vector, through, limit.get() + 1)
                .map_err(|_| Refusal::Unavailable)?;
            Ok(QueryResult::SearchVector(page(
                rows.into_iter().map(|row| search_hit(archive, &row.record)),
                usize::from(limit.get()),
            )))
        }
        Query::SearchText { term, limit } | Query::SearchMeaning { term, limit } => {
            if term.trim().is_empty()
                || term.len() > 1024
                || term.contains('\0')
                || limit.get() > 100
            {
                return Err(Refusal::InvalidSearch);
            }
            if matches!(query, Query::SearchMeaning { .. }) {
                let model = meaning_model()?;
                let vector = model.embed(term).ok_or(Refusal::InvalidSearch)?;
                let rows = snapshot
                    .search_vectors(&model.id, &vector, through, limit.get() + 1)
                    .map_err(|_| Refusal::Unavailable)?;
                return Ok(QueryResult::SearchVector(page(
                    rows.into_iter().map(|row| search_hit(archive, &row.record)),
                    usize::from(limit.get()),
                )));
            }
            let rows = snapshot
                .search_text(term, through, limit.get() + 1)
                .map_err(|_| Refusal::Unavailable)?;
            Ok(QueryResult::SearchText(page(
                rows.into_iter().map(|row| search_hit(archive, &row.record)),
                usize::from(limit.get()),
            )))
        }
        Query::FileStory { file, limit } => {
            if limit.get() > 100 {
                return Err(Refusal::InvalidWindow);
            }
            let rows = snapshot
                .file_history(file, through, limit.get() + 1)
                .map_err(|_| Refusal::Unavailable)?;
            let mut versions = Vec::new();
            for row in rows {
                let owner = snapshot
                    .file_owner(row.record.id(), through)
                    .map_err(|_| Refusal::Unavailable)?;
                versions.push(file_version(
                    snapshot,
                    archive,
                    file.clone(),
                    &row.record,
                    owner,
                    through,
                )?);
            }
            Ok(QueryResult::FileStory(page(
                versions.into_iter(),
                usize::from(limit.get()),
            )))
        }
        Query::FileVersion { observation } => Ok(QueryResult::FileVersion(version_at(
            snapshot,
            archive,
            observation,
            through,
        )?)),
        Query::FileDiff { before, after } => {
            let old = version_at(snapshot, archive, before, through)?;
            let new = version_at(snapshot, archive, after, through)?;
            if old.file != new.file {
                return Err(Refusal::NotFound);
            }
            let missing = || Refusal::NotRecordedYet {
                surface: Surface::FileVersion,
            };
            let diff = crate::diff::compare(
                archive,
                old.bytes.as_ref().ok_or_else(missing)?,
                new.bytes.as_ref().ok_or_else(missing)?,
            )?;
            Ok(QueryResult::FileDiff(diff))
        }
    }
}

fn file_identity(record: &Record) -> Option<FileId> {
    record
        .refs
        .iter()
        .filter(|edge| edge.kind == RefKind::About)
        .find_map(|edge| edge.to.as_str().parse().ok())
}

fn version_at(
    snapshot: &mut Snapshot<'_>,
    archive: &Archive,
    observation: &RecordId,
    through: Cursor,
) -> Result<FileVersion, Refusal> {
    let row = snapshot
        .get(observation)
        .map_err(|_| Refusal::Unavailable)?
        .filter(|row| row.cursor <= through && row.record.kind == Kind::FsObservation)
        .ok_or(Refusal::NotFound)?;
    let file = file_identity(&row.record).ok_or(Refusal::NotRecordedYet {
        surface: Surface::FileVersion,
    })?;
    let owner = snapshot
        .file_owner(observation, through)
        .map_err(|_| Refusal::Unavailable)?;
    file_version(snapshot, archive, file, &row.record, owner, through)
}

fn file_version(
    snapshot: &mut Snapshot<'_>,
    archive: &Archive,
    file: FileId,
    record: &Record,
    owner: leash_model::FileOwner,
    through: Cursor,
) -> Result<FileVersion, Refusal> {
    let observation = summarize(archive, record);
    let visible = observation.grade != Grade::Failed
        && record.body.get("secret").and_then(Value::as_bool) != Some(true);
    let bytes = record
        .raw
        .as_ref()
        .filter(|raw| {
            visible && raw.offset == 0 && raw.blob == raw.slice && {
                let field = if record.body["source"] == "harness_backup"
                    && record.body["op"] == "preimage"
                {
                    "pre"
                } else {
                    "post"
                };
                record.body.get(field).and_then(Value::as_str) == Some(raw.blob.as_str())
            }
        })
        .cloned();
    let harness = match &owner.session {
        Some(id) => snapshot
            .session_harness(id, through)
            .map_err(|_| Refusal::Unavailable)?,
        None => None,
    };
    Ok(FileVersion {
        file,
        harness,
        observation,
        host: record.host.clone(),
        path: visible
            .then(|| display_text(record, &["path"]))
            .flatten()
            .map(str::to_owned),
        session: owner.session.clone(),
        call: owner.call.clone(),
        attribution: Some(Box::new(owner)),
        before: visible
            .then(|| {
                record
                    .body
                    .get("pre")
                    .and_then(Value::as_str)
                    .and_then(|blob| blob.parse().ok())
            })
            .flatten(),
        bytes,
    })
}

fn page<T>(items: impl Iterator<Item = T>, limit: usize) -> GraphPage<T> {
    let mut items: Vec<_> = items.take(limit + 1).collect();
    let truncated = items.len() > limit;
    items.truncate(limit);
    GraphPage { items, truncated }
}

// M1's graph can attest to held bytes. Signature and witness verification come later.
pub(crate) fn checked_grade(archive: &Archive, record: &Record) -> Grade {
    if archive.check(record).is_err() {
        Grade::Failed
    } else {
        supported_grade(record)
    }
}

fn supported_grade(record: &Record) -> Grade {
    match record.grade {
        Grade::Signed | Grade::Witnessed | Grade::Held if record.raw.is_some() => Grade::Held,
        Grade::Signed | Grade::Witnessed | Grade::Held => Grade::Observed,
        captured => captured,
    }
}

fn summarize(archive: &Archive, record: &Record) -> RecordSummary {
    RecordSummary {
        record: record.id().clone(),
        at: record.at,
        kind: record.kind,
        grade: checked_grade(archive, record),
        preview: None,
    }
}

fn search_hit(archive: &Archive, record: &Record) -> RecordSummary {
    let mut hit = summarize(archive, record);
    if hit.grade != Grade::Failed {
        hit.preview = display_text(
            record,
            &[
                "title", "summary", "text", "detail", "what", "path", "tool", "branch", "commit",
            ],
        )
        .map(crate::feed::bounded);
    }
    hit
}

fn meaning_model() -> Result<std::sync::Arc<leash_store::EmbeddingModel>, Refusal> {
    use std::{
        fs::{File, Metadata},
        io::BufReader,
        os::unix::fs::MetadataExt,
        sync::{Arc, Mutex},
    };
    struct Cached {
        metadata: Metadata,
        model: Arc<leash_store::EmbeddingModel>,
    }
    fn revision(meta: &Metadata) -> (u64, u64, u64, i64, i64) {
        (
            meta.dev(),
            meta.ino(),
            meta.len(),
            meta.ctime(),
            meta.ctime_nsec(),
        )
    }
    static CACHE: Mutex<Option<Cached>> = Mutex::new(None);
    let path = std::env::var_os("LEASH_EMBEDDING_MODEL")
        .filter(|p| !p.is_empty())
        .ok_or(Refusal::NotRecordedYet {
            surface: Surface::MeaningSearch,
        })?;
    let mut cached = CACHE.lock().map_err(|_| Refusal::Unavailable)?;
    let file = File::open(&path).map_err(|_| Refusal::Unavailable)?;
    let metadata = file.metadata().map_err(|_| Refusal::Unavailable)?;
    if let Some(entry) = cached
        .as_ref()
        .filter(|c| revision(&c.metadata) == revision(&metadata))
    {
        return Ok(Arc::clone(&entry.model));
    }
    let model = Arc::new(
        leash_store::EmbeddingModel::read(BufReader::new(file))
            .map_err(|_| Refusal::Unavailable)?,
    );
    // A slow load can overlap an in-place update or an atomic replacement.
    // Cache the parsed bytes only while the configured name still denotes this revision.
    if revision(&std::fs::metadata(path).map_err(|_| Refusal::Unavailable)?) != revision(&metadata)
    {
        return Err(Refusal::Unavailable);
    }
    *cached = Some(Cached {
        metadata,
        model: Arc::clone(&model),
    });
    Ok(model)
}

fn record_detail(
    snapshot: &mut Snapshot<'_>,
    archive: &Archive,
    id: &RecordId,
    through: Cursor,
) -> Result<QueryResult, Refusal> {
    let detail = snapshot
        .detail(archive, id)
        .map_err(|_| Refusal::Unavailable)?
        .filter(|detail| detail.stored.cursor <= through)
        .ok_or(Refusal::NotFound)?;
    let record = detail.stored.record;
    let text = if record.body.get("secret").and_then(Value::as_bool) == Some(true) {
        let bytes = record
            .raw
            .as_ref()
            .map(|raw| raw.length)
            .or_else(|| record.body.get("bytes").and_then(Value::as_u64))
            .unwrap_or_default();
        RecordText::Withheld { bytes }
    } else if let Some(text) = display_text(&record, &["text", "detail", "title", "what"]) {
        RecordText::Available { text: text.into() }
    } else if let Some(raw) = record.raw.as_ref() {
        RecordText::Withheld { bytes: raw.length }
    } else {
        return not_recorded(Surface::RecordDetail);
    };
    Ok(QueryResult::RecordDetail(RecordDetail {
        record: id.clone(),
        at: record.at,
        kind: record.kind,
        grade: supported_grade(&record),
        text,
    }))
}

fn not_recorded(surface: Surface) -> Result<QueryResult, Refusal> {
    Err(Refusal::NotRecordedYet { surface })
}
