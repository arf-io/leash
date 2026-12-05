//! Import the recorder's normalized OS audit journal, retaining the original lines.
use crate::native::{ImportError, ImportReport};
use leash_model::{
    Draft, FileId, Grade, HostId, Kind, Plane, Producer, Ref, RefKind, SessionId, SourcePointer,
    Subject, Surface, Timestamp,
};
use leash_store::{Archive, Store};
use serde_json::{json, Value};
use std::io::{BufRead, Read};

pub fn import(
    mut reader: impl BufRead,
    source: &str,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    let mut report = ImportReport::default();
    let mut pending = Vec::new();
    let mut buffer = Vec::new();
    let mut offset = 0;
    loop {
        buffer.clear();
        let n = (&mut reader)
            .take((16 << 20) + 1)
            .read_until(b'\n', &mut buffer)?;
        if n == 0 {
            break;
        }
        if n > 16 << 20 {
            return Err(ImportError::Oversized(offset));
        }
        let data: Value = serde_json::from_slice(&buffer)
            .map_err(|_| ImportError::Format("invalid audit journal line"))?;
        let at = data["ts"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .or_else(|| {
                data["ts"]
                    .as_f64()
                    .and_then(crate::collector::collector_time)
            })
            .ok_or(ImportError::Format("audit record has no valid time"))?;
        let op = data["op"].as_str().unwrap_or("");
        let kind = match op {
            "write" | "open" | "create" | "link" | "unlink" | "rename" => Kind::FsObservation,
            "fork" | "exec" | "exit" => Kind::Process,
            "connect" => Kind::Net,
            _ => Kind::Gap,
        };
        let session = data["agent"]
            .as_str()
            .zip(data["session"].as_str())
            .filter(|(h, s)| !h.is_empty() && !s.is_empty())
            .map(|(h, s)| SessionId::of(h, s, host));
        let file = data["device"]
            .as_u64()
            .zip(data["inode"].as_u64())
            .map(|(dev, ino)| FileId::inode(host, dev, ino));
        let mut body = json!({"source":"audit","op":op});
        for key in [
            "via",
            "pid",
            "ppid",
            "child",
            "agent_pid",
            "agent_start",
            "path",
            "path2",
            "mode",
            "result",
            "kernel_sequence",
        ] {
            if let Some(v) = data.get(key).filter(|v| v.is_string() || v.is_number()) {
                body[key] = v.clone();
            }
        }
        if let Some(h) = data["agent"].as_str() {
            body["harness"] = json!(h)
        }
        if kind == Kind::Gap {
            body["reason"] = json!("unrecognized audit operation");
            report.gaps += 1;
        }
        let raw = archive.keep(host, source, &buffer[..])?.whole();
        pending.push(
            Draft {
                kind,
                plane: kind.plane().unwrap_or(Plane::World),
                at,
                seen,
                host: host.clone(),
                producer: Producer {
                    surface: Surface::Audit,
                    key: None,
                },
                subject: Subject {
                    session,
                    ..Subject::default()
                },
                refs: file
                    .filter(|_| kind == Kind::FsObservation)
                    .map(|id| Ref {
                        kind: RefKind::About,
                        to: id.into(),
                    })
                    .into_iter()
                    .collect(),
                body,
                raw: Some(raw),
                source: Some(SourcePointer {
                    path: source.into(),
                    offset,
                    inode: None,
                }),
                grade: if kind == Kind::Gap {
                    Grade::Gap
                } else {
                    Grade::Held
                },
                receipt: None,
            }
            .seal()?,
        );
        offset += n as u64;
        if pending.len() >= 256 {
            report.new_records += store.append(&pending)?.new;
            pending.clear();
        }
    }
    if !pending.is_empty() {
        report.new_records += store.append(&pending)?.new;
    }
    Ok(report)
}
