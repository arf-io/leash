//! Read Gemini's line journal and the earlier single-document chat format.
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use leash_model::{Draft, HostId, Kind, Record, Ref, RefKind, SessionId, Timestamp};
use leash_store::{Archive, Store};
use serde::Deserialize;
use serde_json::{json, value::RawValue, Value};

use crate::native::{session_draft, tool_kind, ImportError, ImportReport};
use crate::native_parts::{commit, Message};

struct Chat<'a> {
    host: &'a HostId,
    seen: Timestamp,
    path: &'a str,
    parent: Option<&'a str>,
    archive: &'a Archive,
    base: Option<Draft>,
    pending: Vec<Record>,
}

fn has_text(value: &Value) -> bool {
    value.as_str().is_some_and(|s| !s.trim().is_empty())
        || value.as_array().is_some_and(|parts| {
            parts.iter().any(|p| {
                p.as_str()
                    .or_else(|| p["text"].as_str())
                    .is_some_and(|s| !s.trim().is_empty())
            })
        })
}

impl Chat<'_> {
    fn read(&mut self, raw: &str) -> Result<(), ImportError> {
        let value: Value = serde_json::from_str(raw)
            .map_err(|_| ImportError::Format("invalid Gemini journal entry"))?;
        if value.get("$rewindTo").is_some() {
            return Ok(());
        }
        if let Some(update) = value.get("$set") {
            if let (Some(base), Some(title)) = (self.base.as_mut(), update["summary"].as_str()) {
                base.body["title"] = json!(title);
            }
            return Ok(());
        }
        if let Some(id) = value["sessionId"]
            .as_str()
            .filter(|_| value["type"].is_null())
        {
            let at = value["startTime"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .ok_or(ImportError::Format("missing Gemini session start"))?;
            let name = self
                .parent
                .map_or_else(|| id.to_owned(), |p| format!("{p}/{id}"));
            let mut base = session_draft("gemini", self.host, self.seen, at, &name);
            base.body["title"] = value["summary"].clone();
            if let Some(parent) = self.parent {
                base.body["parent"] = json!(parent);
                base.refs.push(Ref {
                    kind: RefKind::PartOf,
                    to: SessionId::of("gemini", parent, self.host).into(),
                });
            }
            self.base = Some(base);
            return Ok(());
        }
        let base = self.base.as_mut().ok_or(ImportError::Format(
            "Gemini message precedes session metadata",
        ))?;
        let Some(mid) = value["id"].as_str() else {
            return Ok(());
        };
        let at = value["timestamp"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(base.at);
        if let Some(model) = value["model"].as_str() {
            base.body["model"] = json!(model);
        }
        let session = base.subject.session.as_ref().expect("session draft");
        let mut msg = Message {
            base,
            session,
            archive: self.archive,
            path: self.path,
            pending: &mut self.pending,
        };
        match value["type"].as_str() {
            Some("error") => msg.emit(
                (mid, "error"),
                Kind::Life,
                at,
                raw,
                None,
                json!({"event":"error"}),
            )?,
            Some("user") if has_text(&value["content"]) => {
                msg.emit((mid, "input"), Kind::Prompt, at, raw, None, Value::Null)?
            }
            Some("gemini") => {
                if has_text(&value["content"]) {
                    msg.emit((mid, "text"), Kind::Prose, at, raw, None, Value::Null)?;
                }
                if let Some(t) = value["tokens"].as_object() {
                    let n = |field: &str| match t.get(field).filter(|v| !v.is_null()) {
                        None => Ok(0i64),
                        Some(v) => v.as_i64().filter(|n| *n >= 0).ok_or(ImportError::Usage),
                    };
                    let cache = n("cached")?;
                    let input = (n("input")? - cache)
                        .max(0)
                        .checked_add(n("tool")?)
                        .ok_or(ImportError::Usage)?;
                    let output = n("output")?
                        .checked_add(n("thoughts")?)
                        .ok_or(ImportError::Usage)?;
                    if [input, output, cache].iter().any(|n| *n != 0) {
                        msg.emit(
                            (mid, "usage"),
                            Kind::Usage,
                            at,
                            raw,
                            None,
                            json!({"tin":input,"tout":output,"tcr":cache}),
                        )?;
                    }
                }
                for (i, call) in value["toolCalls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    let name = call["name"].as_str().unwrap_or("tool");
                    let cid = call["id"].as_str();
                    let key = serde_json::to_string(&(
                        mid,
                        cid,
                        if cid.is_none() { Some(i) } else { None },
                    ))
                    .expect("tool key serializes");
                    msg.emit(
                        (&key, "call"),
                        tool_kind(name),
                        at,
                        raw,
                        cid.map(|id| (id, RefKind::About)),
                        Value::Null,
                    )?;
                    let status = call["status"].as_str();
                    let shown = &call["resultDisplay"];
                    let (kind, event, body) = match status {
                        Some("awaiting_approval") => (
                            Kind::PermissionRequest,
                            "approval",
                            json!({"status":"requested"}),
                        ),
                        Some("cancelled") => (
                            Kind::PermissionRequest,
                            "outcome",
                            json!({"status":"cancelled"}),
                        ),
                        Some("success")
                            if shown["fileDiff"].as_str().is_some_and(|s| !s.is_empty()) =>
                        {
                            let target = shown["filePath"]
                                .as_str()
                                .or_else(|| call["args"]["file_path"].as_str())
                                .or_else(|| call["args"]["path"].as_str());
                            (
                                Kind::FsObservation,
                                "outcome",
                                json!({"source":"tool_result","op":"write","path":target}),
                            )
                        }
                        Some("success" | "error") => (
                            Kind::ToolResult,
                            "outcome",
                            json!({"failed":status==Some("error")}),
                        ),
                        _ => continue,
                    };
                    msg.emit(
                        (&key, event),
                        kind,
                        at,
                        raw,
                        cid.map(|id| (id, RefKind::EffectOf)),
                        body,
                    )?;
                }
            }
            _ => (),
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct Document<'a> {
    #[serde(borrow, default)]
    messages: Vec<&'a RawValue>,
    #[serde(rename = "sessionId")]
    id: String,
    #[serde(rename = "startTime")]
    start: String,
    summary: Option<String>,
}

pub fn import(
    path: &Path,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    let folder = path.parent();
    let parent = folder
        .filter(|dir| {
            dir.parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name == "chats")
        })
        .and_then(Path::file_name)
        .and_then(|n| n.to_str());
    let source = path.to_string_lossy();
    let mut state = Chat {
        host,
        seen,
        path: &source,
        parent,
        archive,
        base: None,
        pending: vec![],
    };
    let input = File::open(path)?;
    let mut report = ImportReport::default();
    if path.extension().is_some_and(|ext| ext == "json") {
        const MAX: u64 = 256 << 20;
        let mut bytes = Vec::new();
        input.take(MAX + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX {
            return Err(ImportError::Format("Gemini document exceeds 256 MiB"));
        }
        let doc: Document<'_> = serde_json::from_slice(&bytes)
            .map_err(|_| ImportError::Format("invalid Gemini chat document"))?;
        state.read(
            &json!({"sessionId":doc.id,"startTime":doc.start,"summary":doc.summary}).to_string(),
        )?;
        for message in doc.messages {
            state.read(message.get())?;
            if state.pending.len() >= 128 {
                report.new_records += commit("gemini", store, &mut state.pending)?;
            }
        }
    } else {
        const MAX: u64 = 16 << 20;
        let mut input = BufReader::new(input);
        let mut bytes = Vec::new();
        let mut offset = 0;
        loop {
            bytes.clear();
            let len = (&mut input).take(MAX + 1).read_until(b'\n', &mut bytes)? as u64;
            if len == 0 {
                break;
            }
            if len > MAX {
                return Err(ImportError::Oversized(offset));
            }
            offset += len;
            state.read(
                std::str::from_utf8(&bytes)
                    .map_err(|_| ImportError::Format("Gemini journal is not UTF-8"))?,
            )?;
            if state.pending.len() >= 128 {
                report.new_records += commit("gemini", store, &mut state.pending)?;
            }
        }
    }
    let mut base = state
        .base
        .ok_or(ImportError::Format("no Gemini session metadata"))?;
    let chats = if parent.is_some() {
        folder.and_then(Path::parent)
    } else {
        folder
    };
    if let Some(project) = chats
        .filter(|dir| dir.file_name().is_some_and(|n| n == "chats"))
        .and_then(Path::parent)
    {
        match File::open(project.join(".project_root")) {
            Ok(file) => {
                let mut text = String::new();
                file.take(4096).read_to_string(&mut text)?;
                base.body["cwd"] = json!(text.trim());
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
            Err(err) => return Err(err.into()),
        }
    }
    state.pending.push(base.seal()?);
    report.new_records += commit("gemini", store, &mut state.pending)?;
    Ok(report)
}
