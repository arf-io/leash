//! Read Antigravity's summary index and per-conversation trajectory databases.
mod wire;
use crate::native::{session_draft, tool_kind, ImportError, ImportReport};
use crate::native_parts::{commit, Message};
use leash_model::{Grade, HostId, Kind, Record, Ref, RefKind, SessionId, Timestamp};
use leash_store::{Archive, Store};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use wire::Fields;

#[derive(Default)]
struct Info {
    title: Option<String>,
    cwd: Option<String>,
    parent: Option<String>,
    updated: Option<Timestamp>,
    started: Option<Timestamp>,
    model: Option<String>,
    db: Option<PathBuf>,
}

fn open(path: &Path) -> Result<Connection, ImportError> {
    Ok(Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?)
}
fn table(db: &Connection, name: &str) -> Result<bool, ImportError> {
    Ok(db.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name=?1)",
        [name],
        |row| row.get(0),
    )?)
}

fn summaries(db: &Connection) -> Result<BTreeMap<String, Info>, ImportError> {
    let mut result = BTreeMap::new();
    let mut columns = db.prepare("SELECT name FROM pragma_table_info('conversation_summaries')")?;
    let have = columns
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let fields = [
        "conversation_id",
        "title",
        "workspace_uris",
        "parent_conversation_id",
        "last_modified_time",
    ]
    .map(|name| {
        if have.iter().any(|n| n == name) {
            name
        } else {
            "NULL"
        }
    });
    let mut query = db.prepare(&format!(
        "SELECT {} FROM conversation_summaries ORDER BY conversation_id",
        fields.join(",")
    ))?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let uri = row.get::<_, Option<String>>(2)?.and_then(|s| {
            serde_json::from_str::<Vec<String>>(&s)
                .ok()
                .and_then(|v| v.into_iter().next())
                .or(Some(s))
        });
        result.insert(
            row.get(0)?,
            Info {
                title: row.get(1)?,
                cwd: uri.map(|s| s.strip_prefix("file://").unwrap_or(&s).to_owned()),
                parent: row.get(3)?,
                updated: row
                    .get::<_, Option<String>>(4)?
                    .and_then(|s| s.parse().ok()),
                ..Default::default()
            },
        );
    }
    Ok(result)
}

fn prompt_times(root: &Path) -> Result<HashMap<String, Timestamp>, ImportError> {
    let mut times = HashMap::new();
    let file = match File::open(root.join("history.jsonl")) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(times),
        Err(e) => return Err(e.into()),
    };
    let mut reader = BufReader::new(file);
    let mut line = String::new();
    loop {
        line.clear();
        let n = (&mut reader).take((16 << 20) + 1).read_line(&mut line)?;
        if n > 16 << 20 {
            return Err(ImportError::Format(
                "Antigravity history line exceeds 16 MiB",
            ));
        }
        if n == 0 {
            break;
        }
        if let Ok(value) = serde_json::from_str::<Value>(&line) {
            let time = value["timestamp"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .or_else(|| {
                    value["timestamp"].as_f64().and_then(|v| {
                        let scale = if v > 1e11 { 1000.0 } else { 1e6 };
                        Timestamp::from_unix_micros((v * scale).round() as i64).ok()
                    })
                });
            if let (Some(text), Some(at)) = (value["display"].as_str(), time) {
                times.insert(text.trim().to_owned(), at);
            }
        }
    }
    Ok(times)
}

fn indexed(
    db: &Connection,
    name: &str,
    history: &HashMap<String, Timestamp>,
    msg: &mut Message<'_>,
) -> Result<(), ImportError> {
    if !table(db, "conversations_fts_content")? {
        return Ok(());
    }
    let mut stmt = db.prepare(
        "SELECT c2,c8,c9,c13,c14 FROM conversations_fts_content WHERE c0=? AND c1>=0 ORDER BY c1",
    )?;
    let mut rows = stmt.query([name])?;
    while let Some(row) = rows.next()? {
        let first = row.get::<_, Option<i64>>(0)?.unwrap_or(0);
        for (i, kind, part) in [(0, Kind::Prompt, "prompt"), (1, Kind::Prose, "prose")] {
            let body = row.get::<_, Option<String>>(3 + i)?.unwrap_or_default();
            if body.is_empty() {
                continue;
            }
            let marks = row
                .get_ref(1 + i)?
                .as_bytes()
                .ok()
                .and_then(|v| serde_json::from_slice::<Vec<(i64, usize)>>(v).ok())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| vec![(first, 0)]);
            for (index, (step, begin)) in marks.iter().enumerate() {
                let end = marks.get(index + 1).map_or(body.len(), |(_, n)| *n);
                let Some(slice) = body.get(*begin..end) else {
                    return Err(ImportError::Format(
                        "invalid UTF-8 byte offset in Antigravity search index",
                    ));
                };
                if !slice.trim().is_empty() {
                    let at = if kind == Kind::Prompt {
                        history.get(slice.trim()).copied()
                    } else {
                        None
                    };
                    msg.emit(
                        (&step.to_string(), part),
                        kind,
                        at.unwrap_or(msg.base.at),
                        slice,
                        None,
                        json!({"time_basis":if at.is_some(){"history"}else{"session"}}),
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn usage(fields: &Fields<'_>) -> Option<Value> {
    let totals = [2, 3, 5, 4].map(|n| fields.number(n).unwrap_or(0));
    totals
        .iter()
        .any(|n| *n > 0)
        .then(|| json!({"tin":totals[0],"tout":totals[1],"tcr":totals[2],"tcw":totals[3]}))
}

fn step(
    msg: &mut Message<'_>,
    index: i64,
    kind: i64,
    status: i64,
    bytes: &[u8],
) -> Result<(), ImportError> {
    let key = index.to_string();
    let Some(f) = Fields::parse(bytes) else {
        return msg.emit(
            (&key, "invalid"),
            Kind::Gap,
            msg.base.at,
            bytes,
            None,
            json!({"reason":"invalid trajectory step encoding"}),
        );
    };
    let md = f.nested(5);
    let start = md.time(32).or_else(|| md.time(1)).unwrap_or(msg.base.at);
    let end = md.time(8).or_else(|| md.time(7)).unwrap_or(start);
    let state = f
        .number(4)
        .and_then(|n| i64::try_from(n).ok())
        .unwrap_or(status);
    let done = matches!(state, 3 | 4 | 5 | 6 | 7 | 12);
    let own = f.member().unwrap_or(0);
    let payload = f.nested(own);
    let call = md.nested(4);
    let name = call.text(2);
    let id = call.text(1);
    if own == 19 {
        if payload.text(2).is_some_and(|s| !s.trim().is_empty())
            || payload
                .all(3)
                .filter_map(Fields::parse)
                .any(|p| p.text(1).is_some())
        {
            msg.emit(
                (&key, "prompt"),
                Kind::Prompt,
                start,
                bytes,
                None,
                Value::Null,
            )?;
        }
        return Ok(());
    }
    if own == 20 {
        if done {
            if [3, 14, 16]
                .iter()
                .any(|n| payload.bytes(*n).is_some_and(|b| !b.is_empty()))
            {
                msg.emit(
                    (&key, "thinking"),
                    Kind::Thinking,
                    start,
                    bytes,
                    None,
                    Value::Null,
                )?;
            }
            if payload
                .text(8)
                .or_else(|| payload.text(1))
                .is_some_and(|s| !s.trim().is_empty())
            {
                msg.emit((&key, "prose"), Kind::Prose, end, bytes, None, Value::Null)?;
            }
        }
        return Ok(());
    }
    if let Some(t) = usage(&md.nested(9)).filter(|_| kind != 15) {
        msg.emit((&key, "usage"), Kind::Usage, end, bytes, None, t)?;
    }
    let mut policies = 0;
    for (i, _) in f.all(147).enumerate() {
        msg.emit(
            (&key, &format!("decision{i}")),
            Kind::PermissionRequest,
            end,
            bytes,
            None,
            json!({"event":"answered"}),
        )?;
        policies += 1;
    }
    if policies == 0 && state == 9 && f.bytes(56).is_some() {
        msg.emit(
            (&key, "approval"),
            Kind::PermissionRequest,
            end,
            bytes,
            None,
            json!({"event":"waiting"}),
        )?;
    }
    if matches!(own, 30 | 114) || own == 24 && name.is_none() {
        return msg.emit(
            (&key, "life"),
            Kind::Life,
            end,
            bytes,
            None,
            json!({"event":match own{30=>"checkpoint",114=>"system",_=>"error"}}),
        );
    }
    let Some(name) = name else {
        if own != 0 && (done || matches!(state, 2 | 9)) {
            msg.emit(
                (&key, "step"),
                Kind::ToolResult,
                end,
                bytes,
                None,
                json!({"step_type":kind}),
            )?;
        }
        return Ok(());
    };
    if !done && !matches!(state, 2 | 9) {
        return Ok(());
    }
    let verb = if matches!(name, "ask_question" | "ask_permission") {
        Kind::PermissionRequest
    } else {
        tool_kind(name)
    };
    msg.emit(
        (&key, "call"),
        verb,
        start,
        bytes,
        id.map(|c| (c, RefKind::About)),
        Value::Null,
    )?;
    if !done {
        return Ok(());
    }
    if own == 28 && payload.number(14).unwrap_or(0) != 0 {
        msg.emit(
            (&key, "denied"),
            Kind::PermissionRequest,
            end,
            bytes,
            id.map(|c| (c, RefKind::EffectOf)),
            json!({"status":"denied"}),
        )?;
    }
    let args = call
        .text(3)
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .unwrap_or(Value::Null);
    let target = ["TargetFile", "AbsolutePath", "Path"]
        .iter()
        .find_map(|k| args[k].as_str());
    let result = payload.nested(2);
    let typed = result.nested(6);
    let typed_edit = typed.text(1).is_some_and(|name| name.ends_with("FileEdit"));
    let edited = state == 3
        && (typed_edit
            || matches!(own, 10 | 98)
            || matches!(
                name,
                "write_to_file"
                    | "replace_file_content"
                    | "multi_replace_file_content"
                    | "edit_file"
                    | "write_file"
            ) && ["CodeContent", "ReplacementContent", "ReplacementChunks"]
                .iter()
                .any(|k| !args[k].is_null()));
    if edited {
        msg.emit(
            (&key, "edit"),
            Kind::FsObservation,
            end,
            bytes,
            id.map(|c| (c, RefKind::EffectOf)),
            json!({"source":"tool_result","op":"write","path":target}),
        )?;
    }
    if !edited || result.text(1).is_some() || f.bytes(31).is_some() {
        msg.emit(
            (&key, "result"),
            Kind::ToolResult,
            end,
            bytes,
            id.map(|c| (c, RefKind::EffectOf)),
            json!({"failed":state!=3}),
        )?;
    }
    Ok(())
}

fn trajectory(
    db: &Connection,
    msg: &mut Message<'_>,
    store: &mut Store,
    report: &mut ImportReport,
) -> Result<(), ImportError> {
    if table(db, "gen_metadata")? {
        let mut query = db.prepare("SELECT idx,data FROM gen_metadata ORDER BY idx")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let i: i64 = row.get(0)?;
            let raw: Vec<u8> = row.get(1)?;
            let key = format!("gen{i}");
            if let Some(f) = Fields::parse(&raw) {
                if let Some(t) = usage(&f.nested(1).nested(4)) {
                    msg.emit((&key, "usage"), Kind::Usage, msg.base.at, &raw, None, t)?;
                }
            } else {
                msg.emit(
                    (&key, "invalid"),
                    Kind::Gap,
                    msg.base.at,
                    &raw,
                    None,
                    json!({"reason":"invalid generation metadata"}),
                )?;
            }
            if msg.pending.len() >= 128 {
                report.new_records += commit("agy", store, msg.pending)?;
            }
        }
    }
    if table(db, "steps")? {
        let mut query =
            db.prepare("SELECT idx, step_type, status, step_payload FROM steps ORDER BY idx")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            step(
                msg,
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                &row.get::<_, Vec<u8>>(3)?,
            )?;
            if msg.pending.len() >= 128 {
                report.gaps += msg.pending.iter().filter(|r| r.grade == Grade::Gap).count();
                report.new_records += commit("agy", store, msg.pending)?;
            }
        }
    }
    if table(db, "executor_metadata")? {
        let mut stmt = db.prepare("SELECT idx,data FROM executor_metadata ORDER BY idx")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let i: i64 = row.get(0)?;
            let raw: Vec<u8> = row.get(1)?;
            if let Some(reason) = Fields::parse(&raw)
                .and_then(|f| f.number(1))
                .filter(|r| *r != 0)
            {
                msg.emit(
                    (&format!("run{i}"), "ended"),
                    Kind::Life,
                    msg.base.at,
                    &raw,
                    None,
                    json!({"event":"turn_finished","reason":reason}),
                )?;
            }
        }
    }
    Ok(())
}

pub fn import(
    root: &Path,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    let summaries_path = root.join("conversation_summaries.db");
    let mut summary = if summaries_path.try_exists()? {
        Some(open(&summaries_path)?)
    } else {
        None
    };
    let summary = summary.as_mut().map(Connection::transaction).transpose()?;
    let mut sessions = if let Some(db) = &summary {
        summaries(db)?
    } else {
        BTreeMap::new()
    };
    let folder = root.join("conversations");
    if folder.try_exists()? {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "db") && entry.file_type()?.is_file() {
                if let Some(id) = path.file_stem().and_then(|s| s.to_str()) {
                    let id = id.to_owned();
                    sessions.entry(id).or_default().db = Some(path);
                }
            }
        }
    }
    if summary.is_none() && sessions.is_empty() {
        return Err(ImportError::Format(
            "no Antigravity summary or conversation databases",
        ));
    }
    let history = prompt_times(root)?;
    let mut report = ImportReport::default();
    for (name, mut info) in sessions {
        let mut db = info.db.as_deref().map(open).transpose()?;
        let tx = db.as_mut().map(Connection::transaction).transpose()?;
        if let Some(db) = &tx {
            if table(db, "trajectory_metadata_blob")? {
                let row: Option<Vec<u8>> = db
                    .query_row(
                        "SELECT data FROM trajectory_metadata_blob LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(f) = row.as_deref().and_then(Fields::parse) {
                    info.started = f.time(2);
                    info.parent = info.parent.or_else(|| f.text(5).map(str::to_owned));
                    info.cwd = info.cwd.or_else(|| {
                        f.text(7)
                            .or_else(|| f.nested(1).text(1))
                            .map(|s| s.strip_prefix("file://").unwrap_or(s).into())
                    });
                }
            }
            if table(db, "gen_metadata")? {
                let row: Option<Vec<u8>> = db
                    .query_row(
                        "SELECT data FROM gen_metadata ORDER BY idx DESC LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .optional()?;
                info.model = row.as_deref().and_then(Fields::parse).and_then(|f| {
                    let chat = f.nested(1);
                    chat.text(19).or_else(|| chat.text(22)).map(str::to_owned)
                });
            }
        }
        let at = info
            .started
            .or(info.updated)
            .unwrap_or(Timestamp::from_unix_micros(0).expect("epoch"));
        let mut base = session_draft("agy", host, seen, at, &name);
        base.body["title"] = json!(info.title);
        base.body["cwd"] = json!(info.cwd);
        base.body["model"] = json!(info.model);
        if let Some(parent) = info.parent.filter(|p| !p.is_empty()) {
            base.body["parent"] = json!(parent);
            base.refs.push(Ref {
                kind: RefKind::PartOf,
                to: SessionId::of("agy", &parent, host).into(),
            });
        }
        let session = SessionId::of("agy", &name, host);
        let mut pending: Vec<Record> = vec![base.clone().seal()?];
        let path = info
            .db
            .as_deref()
            .unwrap_or(&summaries_path)
            .to_string_lossy();
        let mut msg = Message {
            base: &base,
            session: &session,
            archive,
            path: &path,
            pending: &mut pending,
        };
        if let Some(tx) = &tx {
            trajectory(tx, &mut msg, store, &mut report)?;
        } else if let Some(db) = &summary {
            indexed(db, &name, &history, &mut msg)?;
        }
        report.gaps += pending.iter().filter(|r| r.grade == Grade::Gap).count();
        report.new_records += commit("agy", store, &mut pending)?;
    }
    Ok(report)
}
