//! Import message cells from a Hermes SQLite snapshot. The row ID identifies the
//! source row; the archived bytes are the original SQLite TEXT value for the field.

use crate::native::{ImportError, ImportReport};
use leash_model::{
    Draft, Grade, HostId, Kind, Plane, Producer, Ref, RefKind, SessionId, Subject, Surface,
    Timestamp, ToolCallId,
};
use leash_store::{Archive, Store};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::path::Path;

pub fn import_messages(
    path: &Path,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let tx = db.transaction()?;
    let columns = tx
        .prepare("SELECT name FROM pragma_table_info('messages')")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let optional = |name| {
        if columns.iter().any(|c| c == name) {
            name
        } else {
            "NULL"
        }
    };
    let sql = format!(
        "SELECT id, session_id, timestamp, role, content, {}, {}
         FROM messages WHERE coalesce({}, 0) = 0 ORDER BY id",
        optional("tool_calls"),
        optional("tool_call_id"),
        optional("_compressed_summary")
    );
    let mut query = tx.prepare(&sql)?;
    let mut rows = query.query([])?;
    let mut pending = Vec::new();
    let mut report = ImportReport::default();
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let session: String = row.get(1)?;
        let seconds: f64 = row.get(2)?;
        let micros = seconds * 1_000_000.0;
        let at = Timestamp::from_unix_micros(micros.round() as i64)
            .ok()
            .filter(|_| micros.is_finite() && micros.abs() < i64::MAX as f64)
            .ok_or_else(|| ImportError::Timestamp(id))?;
        let role: String = row.get(3)?;
        let content: Option<String> = row.get(4)?;
        let calls: Option<String> = row.get(5)?;
        let result_id: Option<String> = row.get(6)?;
        let session = SessionId::of("hermes", &session, host);
        let mut emit = |kind: Kind,
                        field: &str,
                        bytes: &str,
                        part: usize,
                        call: Option<&str>,
                        reason: Option<&str>|
         -> Result<(), ImportError> {
            let kept = archive.keep(host, &path.to_string_lossy(), bytes.as_bytes())?;
            let mut body = json!({"harness":"hermes","table":"messages","row":id,"field":field,"part":part,"secret":true});
            if let Some(reason) = reason {
                body["reason"] = json!(reason);
                report.gaps += 1;
            }
            let refs = call
                .filter(|id| !id.is_empty())
                .map(|id| Ref {
                    kind: if kind == Kind::ToolResult {
                        RefKind::EffectOf
                    } else {
                        RefKind::About
                    },
                    to: ToolCallId::of(&session, id).into(),
                })
                .into_iter()
                .collect();
            pending.push(
                Draft {
                    kind,
                    plane: kind.plane().unwrap_or(Plane::World),
                    at,
                    seen,
                    host: host.clone(),
                    producer: Producer {
                        surface: Surface::Transcript,
                        key: None,
                    },
                    subject: Subject {
                        session: Some(session.clone()),
                        ..Default::default()
                    },
                    refs,
                    body,
                    raw: Some(kept.whole()),
                    source: None,
                    grade: if reason.is_some() {
                        Grade::Gap
                    } else {
                        Grade::Held
                    },
                    receipt: None,
                }
                .seal()?,
            );
            Ok(())
        };
        if let Some(value) = content.as_deref() {
            match role.as_str() {
                "user" | "assistant" if has_text(value) => emit(
                    if role == "user" {
                        Kind::Prompt
                    } else {
                        Kind::Prose
                    },
                    "content",
                    value,
                    0,
                    None,
                    None,
                )?,
                "tool" => emit(
                    Kind::ToolResult,
                    "content",
                    value,
                    0,
                    result_id.as_deref(),
                    None,
                )?,
                "user" | "assistant" | "system" => (),
                _ => emit(
                    Kind::Gap,
                    "content",
                    value,
                    0,
                    None,
                    Some("unrecognized Hermes message role"),
                )?,
            }
        }
        if let Some(value) = calls
            .as_deref()
            .filter(|v| role == "assistant" && !v.trim().is_empty())
        {
            match serde_json::from_str::<Value>(value) {
                Ok(Value::Array(items)) => {
                    for (part, item) in items.iter().enumerate() {
                        let function = item
                            .get("function")
                            .filter(|v| v.is_object())
                            .unwrap_or(item);
                        if let Some(name) = function["name"].as_str() {
                            emit(
                                tool_kind(name),
                                "tool_calls",
                                value,
                                part,
                                item["id"].as_str(),
                                None,
                            )?;
                        } else {
                            emit(
                                Kind::Gap,
                                "tool_calls",
                                value,
                                part,
                                None,
                                Some("unrecognized Hermes tool call"),
                            )?;
                        }
                    }
                }
                Ok(Value::Null) => (),
                _ => emit(
                    Kind::Gap,
                    "tool_calls",
                    value,
                    0,
                    None,
                    Some("invalid Hermes tool call list"),
                )?,
            }
        }
        if pending.len() >= 128 {
            report.new_records += store.append(&pending)?.new;
            pending.clear();
        }
    }
    report.new_records += store.append(&pending)?.new;
    report.new_records += import_sessions(&tx, host, seen, store)?;
    Ok(report)
}

fn has_text(content: &str) -> bool {
    if let Some(encoded) = content.strip_prefix("\0json:") {
        match serde_json::from_str::<Value>(encoded) {
            Ok(Value::String(s)) => return !s.trim().is_empty(),
            Ok(Value::Array(blocks)) => {
                return blocks.iter().any(|p| {
                    let text = match p {
                        Value::String(s) => Some(s.as_str()),
                        Value::Object(_)
                            if matches!(
                                p["type"].as_str(),
                                None | Some("text" | "input_text" | "output_text")
                            ) =>
                        {
                            p["text"].as_str()
                        }
                        _ => None,
                    };
                    text.is_some_and(|s| !s.trim().is_empty())
                })
            }
            _ => (),
        }
    }
    !content.trim().is_empty()
}

fn tool_kind(name: &str) -> Kind {
    match name
        .rsplit("__")
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase()
        .as_str()
    {
        "update_plan" | "write_todos" | "todowrite" | "taskcreate" | "taskupdate" => Kind::Plan,
        "request_permissions"
        | "permission_request"
        | "request_approval"
        | "askuserquestion"
        | "request_user_input"
        | "request_user_input_async" => Kind::PermissionRequest,
        _ => Kind::ToolCall,
    }
}

fn import_sessions(
    db: &Connection,
    host: &HostId,
    seen: Timestamp,
    store: &mut Store,
) -> Result<usize, ImportError> {
    let columns = db
        .prepare("SELECT name FROM pragma_table_info('sessions')")?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    if columns.is_empty() {
        return Ok(0);
    }
    let wanted = [
        "id",
        "started_at",
        "ended_at",
        "last_activity_at",
        "model",
        "cwd",
        "git_branch",
        "input_tokens",
        "output_tokens",
        "cache_read_tokens",
        "cache_write_tokens",
        "actual_cost_usd",
        "parent_session_id",
        "title",
        "display_name",
    ];
    let fields = wanted
        .iter()
        .map(|k| {
            if columns.iter().any(|c| c == k) {
                *k
            } else {
                "NULL"
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    let mut stmt = db.prepare(&format!("SELECT {fields} FROM sessions ORDER BY id"))?;
    let mut rows = stmt.query([])?;
    let mut total = 0;
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        let started: Option<f64> = row.get(1)?;
        let ended: Option<f64> = row.get(2)?;
        let updated: Option<f64> = row.get(3)?;
        let timestamp = |t: Option<f64>| -> Result<Timestamp, ImportError> {
            let micros = t.unwrap_or(0.0) * 1_000_000.0;
            if !micros.is_finite() || micros.abs() >= i64::MAX as f64 {
                return Err(ImportError::SessionTime);
            }
            Timestamp::from_unix_micros(micros.round() as i64).map_err(|_| ImportError::SessionTime)
        };
        let session = SessionId::of("hermes", &name, host);
        let at = timestamp(updated.or(ended).or(started))?;
        let mut meta = json!({"event":"seen","harness":"hermes","id":name,"secret":true});
        for (index, key) in [(4, "model"), (5, "cwd"), (6, "branch"), (12, "parent")] {
            if let Some(v) = row.get::<_, Option<String>>(index)? {
                meta[key] = json!(v);
            }
        }
        let title: Option<String> = row.get(13)?;
        if let Some(title) = title.filter(|s| !s.is_empty()).or(row.get(14)?) {
            meta["title"] = json!(title);
        }
        let refs = meta["parent"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(|id| Ref {
                kind: RefKind::PartOf,
                to: SessionId::of("hermes", id, host).into(),
            })
            .into_iter()
            .collect();
        let base = Draft {
            kind: Kind::Life,
            plane: Plane::World,
            at: timestamp(started)?,
            seen,
            host: host.clone(),
            producer: Producer {
                surface: Surface::Transcript,
                key: None,
            },
            subject: Subject {
                session: Some(session.clone()),
                ..Default::default()
            },
            refs,
            body: meta,
            raw: None,
            source: None,
            grade: Grade::Observed,
            receipt: None,
        };
        let mut records = vec![base.clone().seal()?];
        if ended.is_some() {
            let mut end = base.clone();
            end.at = timestamp(ended)?;
            end.body["event"] = json!("ended");
            records.push(end.seal()?);
        }
        let mut counters = [0i64; 4];
        for (i, count) in counters.iter_mut().enumerate() {
            *count = row.get::<_, Option<i64>>(7 + i)?.unwrap_or(0);
        }
        let cost: Option<f64> = row.get(11)?;
        let mut batch = store.batch()?;
        // Compare under the same append lock as the eventual commit. Two imports
        // observing the same advancing session must charge its growth once.
        let prev = batch
            .transaction()
            .query_opt(
                "SELECT body->>'totals', body->>'reported_cost', body->>'source_micros'
             FROM leash.record WHERE subject->>'session' = $1 AND kind = 'usage'
                 AND body ? 'totals' AND body->>'harness' = 'hermes'
             ORDER BY cursor DESC LIMIT 1",
                &[&session.as_str()],
            )
            .map_err(leash_store::StoreError::from)?;
        let mut old = [0i64; 4];
        let mut old_cost = 0.0;
        let mut latest = i64::MIN;
        if let Some(prev) = prev {
            let totals: String = prev.get(0);
            old = serde_json::from_str(&totals).map_err(|_| ImportError::Usage)?;
            old_cost = prev
                .get::<_, String>(1)
                .parse()
                .map_err(|_| ImportError::Usage)?;
            latest = prev
                .get::<_, String>(2)
                .parse()
                .map_err(|_| ImportError::Usage)?;
        }
        let cost = cost.unwrap_or(old_cost);
        if counters.iter().any(|n| *n < 0) || cost < 0.0 || !cost.is_finite() {
            return Err(ImportError::Usage);
        }
        if at.unix_micros() >= latest && (counters != old || cost != old_cost) {
            if counters.iter().zip(old).any(|(n, o)| *n < o) {
                old = [0; 4];
            }
            let mut body = json!({"harness":"hermes","totals":counters,"reported_cost":cost,"source_micros":at.unix_micros()});
            for (i, key) in ["tin", "tout", "tcr", "tcw"].iter().enumerate() {
                body[*key] = json!(counters[i] - old[i]);
            }
            let usage = Draft {
                kind: Kind::Usage,
                plane: Plane::Mind,
                at,
                body,
                refs: Vec::new(),
                ..base
            };
            if counters != old || cost == old_cost {
                records.push(usage.clone().seal()?);
            }
            if cost != old_cost {
                let mut charge = usage;
                for field in ["tin", "tout", "tcr", "tcw"] {
                    charge.body.as_object_mut().unwrap().remove(field);
                }
                charge.body["cost"] = json!(if cost < old_cost {
                    cost
                } else {
                    cost - old_cost
                });
                charge.body["cost_kind"] = json!("reported");
                records.push(charge.seal()?);
            }
        }
        batch.append(&records)?;
        total += batch.commit()?.new;
    }
    Ok(total)
}
