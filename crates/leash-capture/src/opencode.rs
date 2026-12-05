//! Import session, message and part rows from an OpenCode SQLite snapshot.
use std::collections::HashSet;
use std::path::Path;

use leash_model::{
    Draft, Grade, HostId, Kind, Plane, Record, Ref, RefKind, SessionId, Timestamp, ToolCallId,
};
use leash_store::{Archive, Store};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};

use crate::native::{session_draft, tool_kind, ImportError, ImportReport};

fn millis(value: i64) -> Result<Timestamp, ImportError> {
    value
        .checked_mul(1000)
        .and_then(|n| Timestamp::from_unix_micros(n).ok())
        .ok_or(ImportError::Format("invalid OpenCode timestamp"))
}

struct Message<'a> {
    base: &'a Draft,
    session: &'a SessionId,
    archive: &'a Archive,
    path: &'a str,
    pending: &'a mut Vec<Record>,
}

impl Message<'_> {
    fn emit(
        &mut self,
        key: (&str, &str),
        kind: Kind,
        at: Timestamp,
        original: &str,
        call: Option<(&str, RefKind)>,
        extra: Value,
    ) -> Result<(), ImportError> {
        let mut body = json!({"harness":"opencode","secret":true,"uid":serde_json::to_string(&(self.session,key)).expect("identifiers serialize")});
        if let Some(fields) = extra.as_object() {
            for (name, value) in fields {
                body[name] = value.clone();
            }
        }
        let refs = call
            .map(|(id, kind)| Ref {
                kind,
                to: ToolCallId::of(self.session, id).into(),
            })
            .into_iter()
            .collect();
        self.pending.push(
            Draft {
                kind,
                plane: kind.plane().unwrap_or(Plane::World),
                at,
                body,
                refs,
                raw: Some(
                    self.archive
                        .keep(&self.base.host, self.path, original.as_bytes())?
                        .whole(),
                ),
                grade: if kind == Kind::Gap {
                    Grade::Gap
                } else {
                    Grade::Held
                },
                ..self.base.clone()
            }
            .seal()?,
        );
        Ok(())
    }

    fn tool(
        &mut self,
        id: &str,
        original: &str,
        part: &Value,
        created: Timestamp,
    ) -> Result<(), ImportError> {
        let state = &part["state"];
        let status = state["status"].as_str();
        let terminal = matches!(status, Some("completed" | "error"));
        if !terminal
            && state["input"]
                .as_object()
                .is_none_or(|args| args.is_empty())
        {
            return Ok(());
        }
        let name = part["tool"].as_str().unwrap_or("");
        let call = part["callID"].as_str();
        let start = state["time"]["start"]
            .as_i64()
            .map(millis)
            .transpose()?
            .unwrap_or(created);
        self.emit(
            (id, "call"),
            tool_kind(name),
            start,
            original,
            call.map(|c| (c, RefKind::About)),
            Value::Null,
        )?;
        if !terminal {
            return Ok(());
        }
        let end = state["time"]["end"]
            .as_i64()
            .map(millis)
            .transpose()?
            .unwrap_or(created);
        let args = &state["input"];
        let path = args["filePath"].as_str().or_else(|| args["path"].as_str());
        let patch = state["metadata"]["diff"]
            .as_str()
            .or_else(|| state["metadata"]["filediff"]["patch"].as_str())
            .is_some_and(|s| !s.is_empty());
        let edit = matches!(
            name.to_ascii_lowercase().as_str(),
            "edit" | "write" | "apply_patch" | "patch" | "replace" | "write_file" | "edit_file"
        );
        let error = state["error"]
            .as_str()
            .or_else(|| state["output"].as_str())
            .unwrap_or("");
        let denied = status == Some("error")
            && ["rejected", "denied", "permission"].iter().any(|word| {
                error
                    .chars()
                    .take(200)
                    .collect::<String>()
                    .to_lowercase()
                    .contains(word)
            });
        let (kind, body) = if status == Some("completed")
            && edit
            && (patch || args["newString"].is_string() || args["content"].is_string())
        {
            (
                Kind::FsObservation,
                json!({"source":"tool_result","path":path,"op":"write"}),
            )
        } else if denied {
            (Kind::PermissionRequest, json!({"decision":"denied"}))
        } else {
            (Kind::ToolResult, json!({"failed":status==Some("error")}))
        };
        self.emit(
            (id, "result"),
            kind,
            end,
            original,
            call.map(|c| (c, RefKind::EffectOf)),
            body,
        )
    }
}

// A part's JSON changes while a tool runs. Its stable event key distinguishes
// the first call from its eventual result across snapshots and concurrent imports.
fn commit(store: &mut Store, pending: &mut Vec<Record>) -> Result<usize, ImportError> {
    if pending.is_empty() {
        return Ok(0);
    }
    let mut batch = store.batch()?;
    let keys: Vec<_> = pending
        .iter()
        .filter_map(|r| r.body["uid"].as_str())
        .collect();
    let known = batch
        .transaction()
        .query(
            "SELECT k FROM unnest($1::text[]) AS k JOIN leash_view.owner o
         ON o.uid=sha256(convert_to('opencode' || chr(31) || k,'UTF8'))",
            &[&keys],
        )
        .map_err(leash_store::StoreError::from)?;
    let mut known: HashSet<String> = known.into_iter().map(|row| row.get(0)).collect();
    pending.retain(|r| {
        r.body["uid"]
            .as_str()
            .is_none_or(|key| known.insert(key.into()))
    });
    batch.append(pending)?;
    pending.clear();
    Ok(batch.commit()?.new)
}

pub fn import(
    path: &Path,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let tx = db.transaction()?;
    let path = path.to_string_lossy();
    let mut sessions=tx.prepare("SELECT id,parent_id,directory,title,model,time_created,time_updated FROM session ORDER BY time_created,id")?;
    let mut messages = tx.prepare(
        "SELECT id,time_created,data FROM message WHERE session_id=? ORDER BY time_created,id",
    )?;
    let mut parts = tx.prepare(
        "SELECT id,data FROM part WHERE session_id=? AND message_id=? ORDER BY time_created,id",
    )?;
    let mut sessions = sessions.query([])?;
    let mut report = ImportReport::default();
    let mut pending = Vec::new();
    while let Some(row) = sessions.next()? {
        let name: String = row.get(0)?;
        let session = SessionId::of("opencode", &name, host);
        let mut base = session_draft("opencode", host, seen, millis(row.get(5)?)?, &name);
        for (i, key) in [(1, "parent"), (2, "cwd"), (3, "title")] {
            if let Some(value) = row.get::<_, Option<String>>(i)? {
                base.body[key] = json!(value);
            }
        }
        if let Some(parent) = base.body["parent"].as_str().filter(|s| !s.is_empty()) {
            base.refs.push(Ref {
                kind: RefKind::PartOf,
                to: SessionId::of("opencode", parent, host).into(),
            });
        }
        if let Some(model) = row
            .get::<_, Option<String>>(4)?
            .and_then(|v| serde_json::from_str::<Value>(&v).ok())
        {
            base.body["model"] = model["id"].clone();
        }
        let updated = millis(row.get(6)?)?;
        pending.push(base.clone().seal()?);
        let mut messages = messages.query([&name])?;
        let mut cost = 0.0;
        while let Some(row) = messages.next()? {
            let mid: String = row.get(0)?;
            let original: String = row.get(2)?;
            let data: Value = serde_json::from_str(&original)
                .map_err(|_| ImportError::Format("invalid OpenCode message cell"))?;
            let created = millis(data["time"]["created"].as_i64().unwrap_or(row.get(1)?))?;
            let completed = data["time"]["completed"].as_i64().map(millis).transpose()?;
            let done =
                completed.is_some() || data["finish"].as_str().is_some_and(|s| !s.is_empty());
            let user = data["role"] == "user";
            let mut captured = Message {
                base: &base,
                session: &session,
                archive,
                path: &path,
                pending: &mut pending,
            };
            let mut rows = parts.query([&name, &mid])?;
            while let Some(part) = rows.next()? {
                let id: String = part.get(0)?;
                let original: String = part.get(1)?;
                let p: Value = serde_json::from_str(&original)
                    .map_err(|_| ImportError::Format("invalid OpenCode part cell"))?;
                let text = p["text"].as_str().is_some_and(|s| !s.trim().is_empty());
                match (user, p["type"].as_str()) {
                    (true, Some("file")) => captured.emit(
                        (&id, "attachment"),
                        Kind::Prompt,
                        created,
                        &original,
                        None,
                        Value::Null,
                    )?,
                    (true, Some("text"))
                        if text && p["synthetic"] != true && p["ignored"] != true =>
                    {
                        captured.emit(
                            (&id, "text"),
                            Kind::Prompt,
                            created,
                            &original,
                            None,
                            Value::Null,
                        )?
                    }
                    (false, Some("text")) if text && (done || p["time"]["end"].is_number()) => {
                        captured.emit(
                            (&id, "text"),
                            Kind::Prose,
                            created,
                            &original,
                            None,
                            Value::Null,
                        )?
                    }
                    (false, Some("tool")) => captured.tool(&id, &original, &p, created)?,
                    _ => (),
                }
            }
            if !user {
                cost += data["cost"].as_f64().unwrap_or(0.0);
                if done {
                    let end = completed.unwrap_or(created);
                    if !data["error"].is_null() {
                        captured.emit(
                            (&mid, "error"),
                            Kind::Life,
                            end,
                            &original,
                            None,
                            json!({"event":"error"}),
                        )?;
                    }
                    let t = &data["tokens"];
                    let n = |v: &Value| {
                        if v.is_null() {
                            Ok(0)
                        } else {
                            v.as_i64().filter(|n| *n >= 0).ok_or(ImportError::Usage)
                        }
                    };
                    let fields = json!({"tin":n(&t["input"])?,"tout":n(&t["output"])?.checked_add(n(&t["reasoning"])?).ok_or(ImportError::Usage)?,
                        "tcr":n(&t["cache"]["read"])?,"tcw":n(&t["cache"]["write"])?});
                    if fields
                        .as_object()
                        .unwrap()
                        .values()
                        .any(|v| v.as_i64().unwrap_or(0) > 0)
                    {
                        captured.emit(
                            (&mid, "usage"),
                            Kind::Usage,
                            end,
                            &original,
                            None,
                            fields,
                        )?;
                    }
                    if data["finish"] != "tool-calls" && end >= created {
                        captured.emit(
                            (&mid, "turn"),
                            Kind::Life,
                            end,
                            &original,
                            None,
                            json!({"event":"turn_finished"}),
                        )?;
                    }
                }
            }
            if pending.len() >= 128 {
                report.new_records += commit(store, &mut pending)?;
            }
        }
        report.new_records += commit(store, &mut pending)?;
        if cost > 0.0 {
            base.at = updated;
            let mut batch = store.batch()?;
            crate::usage::append_usage(&mut batch, &mut pending, base, [0; 4], Some(cost))?;
            batch.append(&pending)?;
            pending.clear();
            report.new_records += batch.commit()?.new;
        }
    }
    Ok(report)
}
