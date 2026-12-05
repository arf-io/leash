//! Read a Cline session manifest and its adjacent mutable message document.
use std::collections::HashMap;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;

use leash_model::{
    Draft, Grade, HostId, Kind, Plane, Ref, RefKind, SessionId, Timestamp, ToolCallId,
};
use leash_store::{Archive, Store};
use serde::Deserialize;
use serde_json::{json, value::RawValue, Value};

use crate::native::{session_draft, tool_kind, ImportError, ImportReport};

#[derive(Deserialize)]
struct History<'a> {
    #[serde(borrow)]
    messages: Vec<&'a RawValue>,
}

fn document(file: File) -> Result<Vec<u8>, ImportError> {
    const MAX: u64 = 256 << 20;
    let mut bytes = Vec::new();
    file.take(MAX + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX {
        return Err(ImportError::Format("Cline document exceeds 256 MiB"));
    }
    Ok(bytes)
}

fn timestamp(value: &Value) -> Option<Timestamp> {
    if let Some(s) = value.as_str() {
        return s.parse().ok();
    }
    let number = value.as_f64()?;
    let factor = if number.abs() >= 100_000_000_000.0 {
        1000.0
    } else {
        1_000_000.0
    };
    Timestamp::from_unix_micros((number * factor).round() as i64).ok()
}

pub fn import(
    path: &Path,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    let stem = path
        .file_stem()
        .and_then(|n| n.to_str())
        .filter(|s| !s.ends_with(".messages") && path.extension().is_some_and(|ext| ext == "json"))
        .ok_or(ImportError::Format("expected a Cline session manifest"))?;
    let manifest_bytes = document(File::open(path)?)?;
    let info: Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| ImportError::Format("invalid Cline session manifest"))?;
    let id = info["session_id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(ImportError::Format("missing Cline session ID"))?;
    let start =
        timestamp(&info["started_at"]).ok_or(ImportError::Format("invalid Cline session start"))?;
    let mut base = session_draft("cline", host, seen, start, id);
    for (key, value) in [
        ("cwd", &info["cwd"]),
        ("model", &info["model"]),
        ("title", &info["metadata"]["title"]),
        ("parent", &info["parent_session_id"]),
    ] {
        if let Some(text) = value.as_str().filter(|s| !s.is_empty()) {
            base.body[key] = json!(text);
        }
    }
    if let Some(parent) = base.body["parent"].as_str() {
        base.refs.push(Ref {
            kind: RefKind::PartOf,
            to: SessionId::of("cline", parent, host).into(),
        });
    }
    let file = path.with_file_name(format!("{stem}.messages.json"));
    let doc = match File::open(&file) {
        Ok(f) => document(f)?,
        Err(err) if err.kind() == ErrorKind::NotFound => br#"{"messages":[]}"#.to_vec(),
        Err(err) => return Err(err.into()),
    };
    let history: History<'_> = serde_json::from_slice(&doc)
        .map_err(|_| ImportError::Format("invalid Cline message document"))?;
    let session = SessionId::of("cline", id, host);
    let mut report = ImportReport::default();
    let mut pending = vec![base.clone().seal()?];
    let mut calls = HashMap::<String, String>::new();
    let mut updated = start;
    for (index, raw) in history.messages.into_iter().enumerate() {
        let msg: Value = serde_json::from_str(raw.get())
            .map_err(|_| ImportError::Format("invalid Cline message"))?;
        let at = timestamp(&msg["ts"]).unwrap_or(start);
        updated = updated.max(at);
        let role = msg["role"].as_str();
        let identifier = msg["id"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| index.to_string());
        let mut record = Draft {
            at,
            body: json!({"harness":"cline","secret":true,"message":identifier}),
            refs: vec![],
            raw: Some(
                archive
                    .keep(host, &file.to_string_lossy(), raw.get().as_bytes())?
                    .whole(),
            ),
            grade: Grade::Held,
            ..base.clone()
        };
        let mut emit = |kind: Kind,
                        part: usize,
                        link: Option<&str>,
                        fields: Value|
         -> Result<(), ImportError> {
            let mut event = record.clone();
            event.kind = kind;
            event.plane = kind.plane().unwrap_or(Plane::World);
            event.body["part"] = json!(part);
            if let Some(values) = fields.as_object() {
                for (key, value) in values {
                    event.body[key] = value.clone();
                }
            }
            if let Some(call) = link.filter(|s| !s.is_empty()) {
                event.refs.push(Ref {
                    kind: if matches!(kind, Kind::FsObservation | Kind::ToolResult) {
                        RefKind::EffectOf
                    } else {
                        RefKind::About
                    },
                    to: ToolCallId::of(&session, call).into(),
                });
            }
            if kind == Kind::Gap {
                event.grade = Grade::Gap;
                report.gaps += 1;
            }
            pending.push(event.seal()?);
            Ok(())
        };
        let text_kind = if role == Some("assistant") {
            Kind::Prose
        } else {
            Kind::Prompt
        };
        if !matches!(role, Some("user" | "assistant")) {
            emit(
                Kind::Gap,
                0,
                None,
                json!({"reason":"unknown Cline message role"}),
            )?;
        } else if let Some(text) = msg["content"].as_str() {
            if !text.trim().is_empty() {
                emit(text_kind, 0, None, Value::Null)?;
            }
        } else if let Some(parts) = msg["content"].as_array() {
            for (n, part) in parts.iter().enumerate() {
                match part["type"].as_str() {
                    Some("text") if part["text"].as_str().is_some_and(|s| !s.trim().is_empty()) => {
                        emit(text_kind, n, None, Value::Null)?
                    }
                    Some("tool_use") => {
                        let call = part["id"].as_str();
                        let name = part["name"].as_str().unwrap_or("");
                        if let (Some(call), Some(path)) = (
                            call,
                            part["input"]["path"].as_str().filter(|_| name == "editor"),
                        ) {
                            calls.insert(call.into(), path.into());
                        }
                        emit(
                            if name == "ask_question" {
                                Kind::PermissionRequest
                            } else {
                                tool_kind(name)
                            },
                            n,
                            call,
                            Value::Null,
                        )?;
                    }
                    Some("tool_result") => {
                        let call = part["tool_use_id"].as_str();
                        let failed = part["is_error"] == true
                            || part["content"]
                                .as_array()
                                .is_some_and(|a| a.iter().any(|v| v["success"] == false));
                        if let Some(path) = call.and_then(|c| calls.get(c)).filter(|_| !failed) {
                            emit(
                                Kind::FsObservation,
                                n,
                                call,
                                json!({"source":"tool_result","path":path,"op":"write"}),
                            )?;
                        } else {
                            emit(Kind::ToolResult, n, call, json!({"failed":failed}))?;
                        }
                    }
                    Some("text" | "image" | "thinking" | "redacted_thinking") => (),
                    _ => emit(
                        Kind::Gap,
                        n,
                        None,
                        json!({"reason":"unknown Cline content block"}),
                    )?,
                }
            }
        }
        if let Some(metrics) = msg["metrics"]
            .as_object()
            .filter(|_| role == Some("assistant"))
        {
            let count = |key: &str| -> Result<i64, ImportError> {
                match metrics.get(key).filter(|v| !v.is_null()) {
                    Some(n) => n.as_i64().filter(|n| *n >= 0).ok_or(ImportError::Usage),
                    None => Ok(0),
                }
            };
            let cached = count("cacheReadTokens")?;
            let counts = [
                (count("inputTokens")? - cached).max(0),
                count("outputTokens")?,
                cached,
                count("cacheWriteTokens")?,
            ];
            if counts.iter().any(|n| *n != 0) {
                record.kind = Kind::Usage;
                record.plane = Plane::Mind;
                record.body["uid"] = json!(format!("{session}:usage:{identifier}"));
                for (field, count) in ["tin", "tout", "tcr", "tcw"].into_iter().zip(counts) {
                    record.body[field] = json!(count);
                }
                pending.push(record.seal()?);
            }
        }
        if pending.len() >= 128 {
            report.new_records += store.append(&pending)?.new;
            pending.clear();
        }
    }
    let mut batch = store.batch()?;
    if let Some(cost) = info["metadata"]["totalCost"].as_f64().filter(|v| *v != 0.0) {
        base.at = updated;
        base.raw = Some(
            archive
                .keep(host, &path.to_string_lossy(), manifest_bytes.as_slice())?
                .whole(),
        );
        base.grade = Grade::Held;
        crate::usage::append_usage(&mut batch, &mut pending, base, [0; 4], Some(cost))?;
    }
    batch.append(&pending)?;
    report.new_records += batch.commit()?.new;
    Ok(report)
}
