//! Read FX session manifests, cumulative usage snapshots and the shared prompt journal.
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use leash_model::{Grade, HostId, Kind, Plane, SourcePointer, Timestamp};
use leash_store::{Archive, Store};
use serde::Deserialize;
use serde_json::json;

use crate::native::{session_draft, ImportError, ImportReport};

const LIMIT: u64 = 16 << 20;

#[derive(Deserialize)]
struct Manifest {
    id: String,
    #[serde(default)]
    workspace_root: String,
    created_at_ms: i64,
    updated_at_ms: Option<i64>,
    model: Option<String>,
    #[serde(default)]
    subagent_child: bool,
}

#[derive(Deserialize)]
struct Prompt {
    workspace_root: Option<String>,
    timestamp_ms: i64,
    text: String,
}

pub(crate) fn millis(value: i64) -> Result<Timestamp, ImportError> {
    value
        .checked_mul(1000)
        .and_then(|v| Timestamp::from_unix_micros(v).ok())
        .ok_or(ImportError::Format("invalid FX millisecond timestamp"))
}

fn bounded(file: File) -> Result<Vec<u8>, ImportError> {
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(ImportError::Oversized(0));
    }
    Ok(bytes)
}

pub fn import(
    root: &Path,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    import_root::<false>(root, host, seen, archive, store)
}

pub(crate) fn import_root<const FOLLOW: bool>(
    root: &Path,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    let mut report = ImportReport::default();
    let mut workspaces: BTreeMap<String, Vec<(i64, String)>> = BTreeMap::new();
    let sessions = root.join("sessions");
    let entries = match fs::read_dir(sessions) {
        Ok(entries) => Some(entries),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err.into()),
    };
    for entry in entries.into_iter().flatten() {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let folder = entry.path();
        if entry.file_name() == "v2" {
            for session in fs::read_dir(&folder)? {
                let session = session?;
                if !session.file_type()?.is_dir()
                    || session.file_name().to_string_lossy().starts_with('.')
                {
                    continue;
                }
                let journal = session.path().join("log.jsonl");
                if journal.try_exists()? {
                    let added =
                        crate::fx_journal::import::<FOLLOW>(&journal, host, seen, archive, store)?;
                    report.new_records += added.new_records;
                    report.gaps += added.gaps;
                }
            }
            continue;
        }
        let file = match File::open(folder.join("session.json")) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err.into()),
        };
        let info: Manifest = serde_json::from_slice(&bounded(file)?)
            .map_err(|_| ImportError::Format("invalid FX session manifest"))?;
        if info.id.is_empty() {
            return Err(ImportError::Format("FX session has no ID"));
        }
        let mut session = session_draft("fx", host, seen, millis(info.created_at_ms)?, &info.id);
        session.body["cwd"] = json!(info.workspace_root);
        session.body["model"] = json!(info.model);
        let mut records = vec![session.clone().seal()?];
        let usage_path = folder.join("usage-v2.json");
        let usage = match File::open(&usage_path) {
            Ok(file) => Some(bounded(file)?),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
            Err(err) => return Err(err.into()),
        };
        if let Some(bytes) = usage {
            let value: serde_json::Value = serde_json::from_slice(&bytes)
                .map_err(|_| ImportError::Format("invalid FX usage snapshot"))?;
            if let Some(snapshot) = value["snapshot"].as_object() {
                let mut counters = [0; 4];
                for (i, key) in [
                    "input_tokens",
                    "output_tokens",
                    "cache_read_tokens",
                    "cache_write_tokens",
                ]
                .iter()
                .enumerate()
                {
                    if let Some(value) = snapshot.get(*key).filter(|v| !v.is_null()) {
                        counters[i] = value.as_i64().ok_or(ImportError::Usage)?;
                    }
                }
                session.at = millis(info.updated_at_ms.unwrap_or(info.created_at_ms))?;
                session.raw = Some(
                    archive
                        .keep(host, &usage_path.to_string_lossy(), bytes.as_slice())?
                        .whole(),
                );
                session.grade = Grade::Held;
                let mut batch = store.batch()?;
                crate::usage::append_usage(&mut batch, &mut records, session, counters, None)?;
                batch.append(&records)?;
                report.new_records += batch.commit()?.new;
            } else {
                return Err(ImportError::Format("missing FX usage snapshot"));
            }
        } else {
            report.new_records += store.append(&records)?.new;
        }
        if !info.subagent_child {
            workspaces
                .entry(info.workspace_root)
                .or_default()
                .push((info.created_at_ms, info.id));
        }
    }
    for sessions in workspaces.values_mut() {
        sessions.sort();
    }
    let path = root.join("history.jsonl");
    let file = match File::open(&path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && root.is_dir() => {
            return Ok(report)
        }
        Err(err) => return Err(err.into()),
    };
    let mut input = BufReader::new(file);
    let mut offset = 0;
    let mut line = Vec::new();
    let mut pending = Vec::new();
    loop {
        line.clear();
        let len = (&mut input).take(LIMIT + 1).read_until(b'\n', &mut line)? as u64;
        if len == 0 {
            break;
        }
        if len > LIMIT {
            return Err(ImportError::Oversized(offset));
        }
        let start = offset;
        offset += len;
        let prompt: Prompt = serde_json::from_slice(&line)
            .map_err(|_| ImportError::Format("invalid FX history line"))?;
        if prompt.text.trim().is_empty() {
            continue;
        }
        let cwd = prompt.workspace_root.unwrap_or_default();
        let matching = workspaces.get(&cwd).map(Vec::as_slice).unwrap_or_default();
        let end = matching.partition_point(|(t, _)| *t <= prompt.timestamp_ms);
        let (name, certain) = match &matching[..end] {
            [.., (t1, _), (t2, _)] if t1 == t2 => (format!("history:{cwd}"), false),
            [.., (_, id)] => (id.clone(), true),
            [] => (format!("history:{cwd}"), false),
        };
        let mut event = session_draft("fx", host, seen, millis(prompt.timestamp_ms)?, &name);
        if !certain {
            event.body["cwd"] = json!(cwd);
            pending.push(event.clone().seal()?);
        }
        event.kind = Kind::Prompt;
        event.plane = Plane::Intent;
        event.body = json!({"harness":"fx","secret":true});
        event.raw = Some(
            archive
                .keep(host, &path.to_string_lossy(), line.as_slice())?
                .whole(),
        );
        event.grade = Grade::Held;
        event.source = Some(SourcePointer {
            path: path.to_string_lossy().into_owned(),
            offset: start,
            inode: None,
        });
        let prompt = event.clone().seal()?;
        if !certain {
            event.kind = Kind::Gap;
            event.plane = Plane::Proof;
            event.grade = Grade::Gap;
            event.raw = None;
            event.body =
                json!({"reason":"no unique FX session for this workspace at the prompt time"});
            event.refs.push(leash_model::Ref {
                kind: leash_model::RefKind::About,
                to: prompt.id().clone().into(),
            });
            pending.push(event.seal()?);
            report.gaps += 1;
        }
        pending.push(prompt);
        if pending.len() >= 128 {
            report.new_records += store.append(&pending)?.new;
            pending.clear();
        }
    }
    report.new_records += store.append(&pending)?.new;
    Ok(report)
}
