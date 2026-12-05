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
    input: impl BufRead,
    format: Format,
    source: &str,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    import_lines::<false>(input, format, source, host, seen, archive, store)
}

/// A running writer may have flushed only part of its last JSON line.
pub(crate) fn import_lines<const FOLLOW: bool>(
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
    let mut state = LineState::default();
    let source_path = std::path::Path::new(source);
    let file_name = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("transcript");
    let parent = source_path
        .parent()
        .filter(|p| p.file_name().is_some_and(|s| s == "subagents"))
        .and_then(std::path::Path::parent)
        .and_then(std::path::Path::file_name)
        .and_then(|s| s.to_str());
    let child = parent.map(|p| format!("{p}/{file_name}"));
    let mut last_time = None;
    let mut undated: Vec<Draft> = Vec::new();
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
        if FOLLOW && !line.ends_with(b"\n") {
            break;
        }
        let parsed: Value = serde_json::from_slice(&line).unwrap_or(Value::Null);
        let native_id = match format {
            Format::Codex if parsed["type"] == "session_meta" => parsed["payload"]["id"]
                .as_str()
                .or_else(|| parsed["payload"]["session_id"].as_str())
                .or(Some(file_name)),
            Format::ClaudeCode => child
                .as_deref()
                .or_else(|| parsed["sessionId"].as_str())
                .or(Some(file_name)),
            _ => None,
        };
        let mut new_session = false;
        if let Some(id) = native_id.filter(|id| !id.is_empty()) {
            let next = SessionId::of(harness, id, host);
            if session.as_ref() != Some(&next) {
                session = Some(next);
                state = LineState::default();
                last_time = None;
                new_session = true;
            }
        }
        let time = parsed["timestamp"].as_str().and_then(|v| v.parse().ok());
        let timestamp = time.or(last_time);
        if let Some(at) = time {
            last_time = Some(at);
            for mut draft in undated.drain(..) {
                draft.at = at;
                draft.body["time_basis"] = json!("next_timestamp");
                pending.push(draft.seal()?);
            }
        }
        let leading_metadata = matches!(format, Format::ClaudeCode)
            && timestamp.is_none()
            && session.is_some()
            && parsed.is_object();
        let mut events = match (timestamp, &session) {
            (Some(_), Some(_)) => match format {
                Format::Codex => codex(&parsed, &mut state),
                Format::ClaudeCode => claude(&parsed, &mut state),
            },
            _ if leading_metadata => claude(&parsed, &mut state),
            _ => vec![Event::gap("line lacks a recognized session or timestamp")],
        };
        if new_session && matches!(format, Format::ClaudeCode) {
            let mut meta = Event::session();
            meta.body["id"] = json!(native_id);
            meta.body["parent"] = json!(parent);
            meta.body["cwd"] = parsed["cwd"].clone();
            meta.body["model"] = parsed["message"]["model"].clone();
            events.insert(0, meta);
        }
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
                            kind: if matches!(event.kind, Kind::ToolCall | Kind::Plan)
                                || event.kind == Kind::PermissionRequest
                                    && body["decision"].is_null()
                            {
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
                let draft = Draft {
                    kind: event.kind,
                    plane: event.kind.plane().unwrap_or(Plane::World),
                    at: timestamp.unwrap_or_else(|| Timestamp::from_unix_micros(0).expect("epoch")),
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
                };
                if leading_metadata {
                    if undated.len() >= 4096 {
                        return Err(ImportError::Format(
                            "too many leading records without a timestamp",
                        ));
                    }
                    undated.push(draft);
                } else {
                    pending.push(draft.seal()?);
                }
            }
        }
        offset += size;
        if pending.len() >= 128 {
            report.new_records += crate::native_parts::commit(harness, store, &mut pending)?;
        }
    }
    if !undated.is_empty() {
        return Err(ImportError::Format(
            "transcript has not supplied a timestamp for its leading records",
        ));
    }
    if !pending.is_empty() {
        report.new_records += crate::native_parts::commit(harness, store, &mut pending)?;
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

#[derive(Default)]
struct LineState {
    completed_items: bool,
    last_prompt: Option<(leash_model::BlobId, bool)>,
    exact_usage: bool,
    totals: [i64; 4],
    limits: Option<Value>,
    mode: Option<String>,
    cost: f64,
}

fn event_with(kind: Kind, body: Value) -> Event<'static> {
    Event {
        kind,
        body,
        call: None,
    }
}
fn content_text(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
        || v.as_array().is_some_and(|a| {
            a.iter().any(|p| {
                p["text"]
                    .as_str()
                    .or_else(|| p.as_str())
                    .is_some_and(|s| !s.trim().is_empty())
            })
        })
}
fn counters(v: &Value, keys: [&str; 4]) -> [i64; 4] {
    keys.map(|k| v[k].as_i64().unwrap_or(0).max(0))
}
fn usage(values: [i64; 4]) -> Event<'static> {
    event_with(
        Kind::Usage,
        json!({"tin":values[0],"tout":values[1],"tcr":values[2],"tcw":values[3]}),
    )
}

// Codex can write a user message both as a provider item and as a UI event.
fn prompt_from(value: &Value, provider: bool, state: &mut LineState) -> Vec<Event<'static>> {
    let text = if let Some(s) = value.as_str() {
        s.to_owned()
    } else {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["text"].as_str().or_else(|| p.as_str()))
            .collect::<Vec<_>>()
            .join("\n")
    };
    // Codex injects its environment into the provider's user-role stream. A
    // matching event from the actual user still goes through the ordinary UI path.
    if provider
        && text.trim_start().starts_with("<environment_context>")
        && text.trim_end().ends_with("</environment_context>")
    {
        return vec![Event::new(Kind::Mandate)];
    }
    if text.trim().is_empty() {
        return vec![];
    }
    let fingerprint = leash_model::BlobId::of(text.trim().as_bytes());
    if state
        .last_prompt
        .as_ref()
        .is_some_and(|(last, source)| last == &fingerprint && *source != provider)
    {
        state.last_prompt = None;
        return vec![];
    }
    state.last_prompt = Some((fingerprint, provider));
    vec![Event::new(Kind::Prompt)]
}

fn codex<'a>(line: &'a Value, state: &mut LineState) -> Vec<Event<'a>> {
    let item = &line["payload"];
    let ty = item["type"].as_str();
    let one = match line["type"].as_str() {
        Some("session_meta") => event_with(
            Kind::Life,
            json!({"event":"seen","id":item["id"].as_str().or_else(||item["session_id"].as_str()),"cwd":item["cwd"],"parent":item["parent_thread_id"].as_str().or_else(||item["forked_from_id"].as_str())}),
        ),
        // These are harness environment snapshots rather than conversation events.
        Some("turn_context" | "world_state") => return vec![],
        Some("token_usage_record") => {
            state.exact_usage = true;
            let payload = if item.is_object() { item } else { line };
            let mut v = counters(
                &payload["usage"],
                [
                    "input_tokens",
                    "output_tokens",
                    "cached_input_tokens",
                    "cache_write_input_tokens",
                ],
            );
            v[0] = (v[0] - v[2]).max(0);
            let mut event = usage(v);
            if let Some(id) = payload["response_id"].as_str() {
                event.body["uid"] = json!(format!("codex-usage:{id}"));
            }
            event
        }
        Some("event_msg") => match ty {
            Some("item_completed") => {
                state.completed_items = true;
                let inner = &item["item"];
                match inner["type"].as_str() {
                    Some("UserMessage") if content_text(&inner["content"]) => {
                        return prompt_from(&inner["content"], false, state);
                    }
                    Some("FileChange") => return file_changes(&inner["changes"]),
                    _ => return vec![],
                }
            }
            Some("user_message")
                if !state.completed_items
                    && (content_text(&item["message"]) || content_text(&item["text_elements"])) =>
            {
                let input = if content_text(&item["message"]) {
                    &item["message"]
                } else {
                    &item["text_elements"]
                };
                return prompt_from(input, false, state);
            }
            Some("patch_apply_end") if !state.completed_items && item["success"] != false => {
                return file_changes(&item["changes"])
            }
            Some("task_started" | "task_complete" | "turn_aborted") => {
                event_with(Kind::Life, json!({"event":ty}))
            }
            Some("token_count") => {
                let mut result = vec![];
                let limits = &item["rate_limits"];
                if limits.as_object().is_some_and(|map| !map.is_empty())
                    && state.limits.as_ref() != Some(limits)
                {
                    result.push(event_with(Kind::Usage, json!({"limits":limits})));
                    state.limits = Some(limits.clone());
                }
                let total = &item["info"]["total_token_usage"];
                if !state.exact_usage && total.is_object() {
                    let now = counters(
                        total,
                        [
                            "input_tokens",
                            "output_tokens",
                            "cached_input_tokens",
                            "cache_write_input_tokens",
                        ],
                    );
                    let mut delta = std::array::from_fn(|i| (now[i] - state.totals[i]).max(0));
                    state.totals = now;
                    delta[0] = (delta[0] - delta[2]).max(0);
                    if delta.iter().any(|n| *n != 0) {
                        result.push(usage(delta));
                    }
                }
                return result;
            }
            Some(name) if name.ends_with("approval_request") => Event::new(Kind::PermissionRequest),
            _ => return vec![],
        },
        Some("response_item") => match ty {
            Some("message") => match item["role"].as_str() {
                Some("assistant") if content_text(&item["content"]) => Event::new(Kind::Prose),
                Some("developer" | "system") => Event::new(Kind::Mandate),
                Some("user") => return prompt_from(&item["content"], true, state),
                Some("assistant") => return vec![],
                _ => Event::gap("unrecognized Codex message role"),
            },
            Some("reasoning") => Event::new(Kind::Thinking),
            Some("function_call" | "custom_tool_call" | "local_shell_call") => Event::tool(
                tool_kind(item["name"].as_str().unwrap_or("")),
                item["call_id"].as_str(),
            ),
            Some(
                "function_call_output" | "custom_tool_call_output" | "local_shell_call_output",
            ) => Event::tool(Kind::ToolResult, item["call_id"].as_str()),
            _ => Event::gap("unrecognized Codex response item"),
        },
        _ => Event::gap("unrecognized Codex frame"),
    };
    vec![one]
}

fn file_changes(changes: &Value) -> Vec<Event<'static>> {
    changes
        .as_object()
        .into_iter()
        .flatten()
        .map(|(p, change)| {
            event_with(
                Kind::FsObservation,
                json!({"path":p,"op":change["type"],"source":"tool_result"}),
            )
        })
        .collect()
}

fn claude<'a>(line: &'a Value, state: &mut LineState) -> Vec<Event<'a>> {
    let message = &line["message"];
    match line["type"].as_str() {
        Some("user" | "assistant") => {
            let assistant = line["type"] == "assistant";
            let content = &message["content"];
            let mut result = vec![];
            if assistant && content.as_str().is_some_and(|v| !v.is_empty()) {
                result.push(Event::new(Kind::Prose));
            }
            for block in content.as_array().into_iter().flatten() {
                let event = match block["type"].as_str() {
                    Some("text")
                        if assistant && block["text"].as_str().is_some_and(|s| !s.is_empty()) =>
                    {
                        Event::new(Kind::Prose)
                    }
                    Some("thinking" | "redacted_thinking") => Event::new(Kind::Thinking),
                    Some("tool_use") => Event::tool(
                        tool_kind(block["name"].as_str().unwrap_or("")),
                        block["id"].as_str(),
                    ),
                    Some("tool_result") => {
                        let res = &line["toolUseResult"];
                        let call = block["tool_use_id"].as_str();
                        if res["structuredPatch"]
                            .as_array()
                            .is_some_and(|v| !v.is_empty())
                            || res["type"] == "create"
                        {
                            let mut event = Event::tool(Kind::FsObservation, call);
                            event.body = json!({"source":"tool_result","path":res["filePath"],"op":if res["type"]=="create"{"create"}else{"write"}});
                            event
                        } else {
                            let hint = block["content"]
                                .as_str()
                                .unwrap_or("")
                                .chars()
                                .take(200)
                                .collect::<String>()
                                .to_lowercase();
                            let denied = line["toolDenialKind"].is_string()
                                || matches!(
                                    line["permissionDecision"]["decision"].as_str(),
                                    Some("deny" | "reject")
                                )
                                || block["is_error"] == true
                                    && (hint.contains("permission")
                                        || hint.contains("rejected")
                                        || hint.contains("doesn't want to proceed"));
                            let mut event = Event::tool(
                                if denied {
                                    Kind::PermissionRequest
                                } else {
                                    Kind::ToolResult
                                },
                                call,
                            );
                            if denied {
                                event.body["decision"] = json!("denied");
                            }
                            event
                        }
                    }
                    Some("text" | "image" | "document") => continue,
                    _ => Event::gap("unrecognized Claude Code content block"),
                };
                result.push(event);
            }
            if !assistant
                && line["isMeta"] != true
                && line["toolUseResult"].is_null()
                && content_text(content)
            {
                let label = content.as_str().unwrap_or("");
                if !label.starts_with("<local-command")
                    && (!label.starts_with("<command-") || label.contains("<command-name>"))
                {
                    result.push(Event::new(Kind::Prompt));
                }
            }
            if assistant && message["usage"].is_object() && message["model"] != "<synthetic>" {
                if let Some(id) = message["id"]
                    .as_str()
                    .or_else(|| line["requestId"].as_str())
                {
                    let mut event = usage(counters(
                        &message["usage"],
                        [
                            "input_tokens",
                            "output_tokens",
                            "cache_read_input_tokens",
                            "cache_creation_input_tokens",
                        ],
                    ));
                    event.body["uid"] = json!(format!("claude-usage:{id}"));
                    result.push(event);
                }
            }
            result
        }
        Some("cost-state") => {
            if let Some(cost) = line["totalCostUSD"]
                .as_f64()
                .filter(|v| v.is_finite() && *v >= 0.0)
            {
                let delta = if cost < state.cost {
                    cost
                } else {
                    cost - state.cost
                };
                state.cost = cost;
                vec![event_with(
                    Kind::Usage,
                    json!({"reported_cost":cost,"cost":delta,"cost_kind":"reported"}),
                )]
            } else {
                vec![]
            }
        }
        Some("permission-mode") => {
            let mode = line["permissionMode"].as_str().map(str::to_owned);
            if mode == state.mode {
                return vec![];
            }
            state.mode = mode;
            vec![Event::new(Kind::PermissionRequest)]
        }
        Some("system")
            if matches!(
                line["subtype"].as_str(),
                Some("turn_duration" | "api_error" | "error")
            ) || line["level"] == "error" =>
        {
            vec![event_with(Kind::Life, json!({"event":line["subtype"]}))]
        }
        Some(
            "system"
            | "ai-title"
            | "summary"
            | "attachment"
            | "progress"
            | "queue-operation"
            | "last-prompt"
            | "file-history-snapshot"
            | "file-history-delta",
        ) => vec![],
        _ => vec![Event::gap("unrecognized Claude Code frame")],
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
