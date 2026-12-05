//! Read native transcript formats without passing their text or tool arguments into projections.

use std::io::{self, BufRead, Read};

use leash_model::{
    Draft, Grade, HostId, Kind, Plane, Producer, Ref, RefKind, SessionId, SourcePointer, Subject,
    Surface, Timestamp, ToolCallId,
};
use leash_store::{Archive, CustodyError, Store, StoreError};
use serde_json::{json, Value};

const LINE_LIMIT: u64 = 16 * 1024 * 1024;

#[derive(Clone, Copy)]
pub enum Format {
    Codex,
    ClaudeCode,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub new_records: usize,
    pub gaps: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("invalid Hermes session timestamp")]
    SessionTime,
    #[error("invalid native session usage counters")]
    Usage,
    #[error("invalid timestamp in transcript row {0}")]
    Timestamp(i64),
    #[error("invalid native transcript: {0}")]
    Format(&'static str),
    #[error("reading transcript database: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("reading transcript: {0}")]
    Io(#[from] io::Error),
    #[error("transcript line at byte {0} exceeds the reader's 16 MiB limit")]
    Oversized(u64),
    #[error(transparent)]
    Custody(#[from] CustodyError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Seal(#[from] leash_model::SealError),
}

/// Append a transcript in bounded batches. Re-reading the same source yields the same IDs.
pub fn import(
    mut input: impl BufRead,
    format: Format,
    source: &str,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    let harness = match format {
        Format::Codex => "codex",
        Format::ClaudeCode => "claude",
    };
    let mut session = None;
    let mut offset = 0u64;
    let mut line = Vec::new();
    let mut pending = Vec::new();
    let mut report = ImportReport::default();
    loop {
        line.clear();
        let size = (&mut input)
            .take(LINE_LIMIT + 1)
            .read_until(b'\n', &mut line)? as u64;
        if size == 0 {
            break;
        }
        if size > LINE_LIMIT {
            return Err(ImportError::Oversized(offset));
        }
        let parsed: Value = serde_json::from_slice(&line).unwrap_or(Value::Null);
        let native_id = match format {
            Format::Codex if parsed["type"] == "session_meta" => parsed["payload"]["id"]
                .as_str()
                .or_else(|| parsed["payload"]["session_id"].as_str()),
            Format::ClaudeCode => parsed["sessionId"].as_str(),
            Format::Codex => None,
        };
        if let Some(id) = native_id.filter(|id| !id.is_empty()) {
            session = Some(SessionId::of(harness, id, host));
        }
        let timestamp = parsed["timestamp"]
            .as_str()
            .and_then(|timestamp| timestamp.parse().ok());
        let events = match (timestamp, &session) {
            (Some(_), Some(_)) => match format {
                Format::Codex => codex(&parsed),
                Format::ClaudeCode => claude(&parsed),
            },
            _ => vec![Event::gap("line lacks a recognized session or timestamp")],
        };
        if !events.is_empty() {
            let raw = archive.keep(host, source, line.as_slice())?.whole();
            for (part, event) in events.into_iter().enumerate() {
                let mut body = event.body;
                body["harness"] = json!(harness);
                body["part"] = json!(part);
                body["secret"] = json!(true);
                let refs = event
                    .call
                    .and_then(|call| {
                        session.as_ref().map(|session| Ref {
                            kind: if event.kind == Kind::ToolCall {
                                RefKind::About
                            } else {
                                RefKind::EffectOf
                            },
                            to: ToolCallId::of(session, call).into(),
                        })
                    })
                    .into_iter()
                    .collect();
                if event.kind == Kind::Gap {
                    report.gaps += 1;
                }
                pending.push(
                    Draft {
                        kind: event.kind,
                        plane: event.kind.plane().unwrap_or(Plane::World),
                        at: timestamp
                            .unwrap_or_else(|| Timestamp::from_unix_micros(0).expect("epoch")),
                        seen,
                        host: host.clone(),
                        producer: Producer {
                            surface: Surface::Transcript,
                            key: None,
                        },
                        subject: Subject {
                            session: session.clone(),
                            ..Subject::default()
                        },
                        refs,
                        body,
                        raw: Some(raw.clone()),
                        source: Some(SourcePointer {
                            path: source.to_owned(),
                            inode: None,
                            offset,
                        }),
                        grade: if event.kind == Kind::Gap {
                            Grade::Gap
                        } else {
                            Grade::Held
                        },
                        receipt: None,
                    }
                    .seal()?,
                );
            }
        }
        offset += size;
        if pending.len() >= 128 {
            report.new_records += store.append(&pending)?.new;
            pending.clear();
        }
    }
    if !pending.is_empty() {
        report.new_records += store.append(&pending)?.new;
    }
    Ok(report)
}

struct Event<'a> {
    kind: Kind,
    body: Value,
    call: Option<&'a str>,
}

impl<'a> Event<'a> {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            body: json!({}),
            call: None,
        }
    }

    fn gap(reason: &str) -> Self {
        Self {
            kind: Kind::Gap,
            body: json!({"reason":reason}),
            call: None,
        }
    }

    fn tool(kind: Kind, call: Option<&'a str>) -> Self {
        Self {
            kind,
            call,
            ..Self::new(kind)
        }
    }

    fn session() -> Self {
        Self {
            body: json!({"event": "seen"}),
            ..Self::new(Kind::Life)
        }
    }
}

fn codex(line: &Value) -> Vec<Event<'_>> {
    let item = &line["payload"];
    let event = match (line["type"].as_str(), item["type"].as_str()) {
        (Some("session_meta"), _) => Event::session(),
        (Some("response_item"), Some("message")) => match item["role"].as_str() {
            Some("user") => Event::new(Kind::Prompt),
            Some("assistant") => Event::new(Kind::Prose),
            Some("developer" | "system") => Event::new(Kind::Mandate),
            _ => Event::gap("unrecognized Codex message role"),
        },
        (Some("response_item"), Some("reasoning")) => Event::new(Kind::Thinking),
        (Some("response_item"), Some("function_call" | "custom_tool_call")) => {
            Event::tool(Kind::ToolCall, item["call_id"].as_str())
        }
        (Some("response_item"), Some("function_call_output" | "custom_tool_call_output")) => {
            Event::tool(Kind::ToolResult, item["call_id"].as_str())
        }
        (Some("event_msg"), Some("user_message" | "agent_message")) => return Vec::new(),
        (Some("turn_context"), _) => return Vec::new(),
        _ => Event::gap("unrecognized Codex frame"),
    };
    vec![event]
}

fn claude(line: &Value) -> Vec<Event<'_>> {
    let role = match line["type"].as_str() {
        Some("user") => Kind::Prompt,
        Some("assistant") => Kind::Prose,
        Some("system") => return vec![Event::new(Kind::Life)],
        _ => return vec![Event::gap("unrecognized Claude Code frame")],
    };
    match &line["message"]["content"] {
        Value::String(_) => vec![Event::new(role)],
        Value::Array(blocks) => blocks
            .iter()
            .map(|block| match block["type"].as_str() {
                Some("text" | "image" | "document") => Event::new(role),
                Some("thinking" | "redacted_thinking") => Event::new(Kind::Thinking),
                Some("tool_use") => Event::tool(Kind::ToolCall, block["id"].as_str()),
                Some("tool_result") => Event::tool(Kind::ToolResult, block["tool_use_id"].as_str()),
                _ => Event::gap("unrecognized Claude Code content block"),
            })
            .collect(),
        _ => vec![Event::gap("Claude Code frame has no message content")],
    }
}

pub(crate) fn session_draft(
    harness: &str,
    host: &HostId,
    seen: Timestamp,
    at: Timestamp,
    name: &str,
) -> Draft {
    Draft {
        host: host.clone(),
        seen,
        at,
        kind: Kind::Life,
        plane: Plane::World,
        producer: Producer {
            surface: Surface::Transcript,
            key: None,
        },
        subject: Subject {
            session: Some(SessionId::of(harness, name, host)),
            ..Default::default()
        },
        body: json!({"harness":harness, "event":"seen", "id":name, "secret":true}),
        refs: Vec::new(),
        raw: None,
        source: None,
        grade: Grade::Observed,
        receipt: None,
    }
}

pub(crate) fn tool_kind(name: &str) -> Kind {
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
