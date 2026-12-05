//! FX's checksummed, sequence-numbered session journal.
use crate::native::{session_draft, tool_kind, ImportError, ImportReport};
use leash_model::{Grade, HostId, Kind, Plane, Ref, RefKind, SourcePointer, Timestamp, ToolCallId};
use leash_store::{Archive, Store};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

const MAX_LINE: u64 = 4 << 20;

const CRC32C_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc >> 1) ^ if crc & 1 == 1 { 0x82f63b78 } else { 0 };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

fn crc32c(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, byte| {
        CRC32C_TABLE[((crc as u8) ^ byte) as usize] ^ (crc >> 8)
    })
}

fn checked(line: &[u8], seq: u64) -> Result<Value, ImportError> {
    let tail = line
        .len()
        .checked_sub(br#","crc":"00000000"}"#.len() + 1)
        .ok_or(ImportError::Format("short FX journal frame"))?;
    let (payload, footer) = line.split_at(tail);
    let hash = footer
        .strip_prefix(b",\"crc\":\"")
        .and_then(|s| s.strip_suffix(b"\"}\n"))
        .and_then(|s| std::str::from_utf8(s).ok())
        .and_then(|s| u32::from_str_radix(s, 16).ok());
    if hash != Some(crc32c(payload)) {
        return Err(ImportError::Format("invalid FX journal checksum"));
    }
    let frame: Value =
        serde_json::from_slice(line).map_err(|_| ImportError::Format("invalid FX journal JSON"))?;
    if frame["v"] != 1 || frame["seq"].as_u64() != Some(seq) {
        return Err(ImportError::Format(
            "invalid FX journal sequence or version",
        ));
    }
    Ok(frame)
}

pub(crate) fn import<const FOLLOW: bool>(
    path: &Path,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    let mut input = BufReader::new(fs::File::open(path)?);
    let source = path.to_string_lossy();
    let mut report = ImportReport::default();
    let mut expected = 1;
    let mut offset = 0;
    let mut records = Vec::new();
    let mut buffer = Vec::new();
    let mut session = None;
    loop {
        buffer.clear();
        let len = (&mut input)
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut buffer)? as u64;
        if len == 0 {
            break;
        }
        if len > MAX_LINE {
            return Err(ImportError::Format("oversized FX journal frame"));
        }
        if FOLLOW && !buffer.ends_with(b"\n") {
            break;
        }
        let frame = checked(&buffer, expected)?;
        let at = frame["ts"]
            .as_i64()
            .ok_or(ImportError::Format("missing FX journal timestamp"))
            .and_then(super::fx::millis)?;
        let kind = frame["kind"].as_str().unwrap_or("");
        if expected == 1 {
            let id = frame["id"].as_str().filter(|s| {
                !s.is_empty()
                    && Some(*s)
                        == path
                            .parent()
                            .and_then(Path::file_name)
                            .and_then(|s| s.to_str())
            });
            if kind != "session_created" || id.is_none() {
                return Err(ImportError::Format("FX journal session identity mismatch"));
            }
            session = id.map(str::to_owned);
        } else if kind == "session_created" {
            return Err(ImportError::Format("duplicate FX journal session header"));
        }
        let mut record = session_draft("fx", host, seen, at, session.as_deref().unwrap());
        let item = frame["type"].as_str().unwrap_or("");
        let data = &frame["data"];
        record.kind = match (kind, item) {
            (
                "session_created" | "closed" | "set" | "turn_started" | "turn_committed"
                | "turn_interrupted" | "snapshot" | "compacted",
                _,
            ) => Kind::Life,
            ("child_spawned" | "child_finished", _) => Kind::Delegation,
            ("item", "user" | "steering") => Kind::Prompt,
            ("item", "assistant") => Kind::Prose,
            ("item", "thinking" | "reasoning") => Kind::Thinking,
            ("item", "tool_call") => tool_kind(data["tool_name"].as_str().unwrap_or("")),
            ("item", "tool_result") => Kind::ToolResult,
            ("item", "runtime_context") => Kind::ContextPack,
            ("item", "model_call")
                if data["input_tokens"].is_i64() || data["output_tokens"].is_i64() =>
            {
                Kind::Usage
            }
            ("item", "model_call" | "model_recovery" | "recovery" | "interruption") => Kind::Life,
            _ => Kind::Gap,
        };
        if kind != "session_created" {
            record.body = json!({"harness":"fx","secret":true,"sequence":expected});
            if record.kind == Kind::Life {
                record.body["event"] = json!(match kind {
                    "closed" => "ended",
                    "item" => item,
                    other => other,
                });
            }
        }
        if record.kind == Kind::Usage {
            for (field, key) in [("tin", "input_tokens"), ("tout", "output_tokens")] {
                if let Some(value) = data[key].as_i64().filter(|v| *v >= 0) {
                    record.body[field] = json!(value);
                }
            }
        }
        if kind == "item" && matches!(item, "tool_call" | "tool_result") {
            if let Some(native) = data["call_id"]
                .as_str()
                .or_else(|| data["tool_call_id"].as_str())
            {
                record.refs.push(Ref {
                    kind: if item == "tool_call" {
                        RefKind::About
                    } else {
                        RefKind::EffectOf
                    },
                    to: ToolCallId::of(record.subject.session.as_ref().unwrap(), native).into(),
                });
            }
        }
        record.grade = if record.kind == Kind::Gap {
            report.gaps += 1;
            record.body["reason"] = json!("unrecognized FX journal event");
            Grade::Gap
        } else {
            Grade::Held
        };
        record.plane = record.kind.plane().unwrap_or(Plane::World);
        record.raw = Some(archive.keep(host, &source, &buffer[..])?.whole());
        record.source = Some(SourcePointer {
            path: source.to_string(),
            offset,
            inode: None,
        });
        records.push(record.seal()?);
        if records.len() == 128 {
            report.new_records += store.append(&records)?.new;
            records.clear();
        }
        expected += 1;
        offset += len;
    }
    if !records.is_empty() {
        report.new_records += store.append(&records)?.new;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_checksum_covers_the_original_bytes_and_sequence() {
        assert_eq!(crc32c(b"123456789"), 0xe3069283);
        let data = r#"{"v":1,"seq":1,"ts":10,"kind":"session_created","id":"invented""#;
        let line = format!("{data},\"crc\":\"{:08x}\"}}\n", crc32c(data.as_bytes()));
        assert_eq!(checked(line.as_bytes(), 1).unwrap()["id"], "invented");
        assert!(checked(line.as_bytes(), 2).is_err());
        assert!(checked(line.replace("invented", "expanded").as_bytes(), 1).is_err());
    }
}
