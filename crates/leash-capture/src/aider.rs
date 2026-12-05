//! Read the Markdown blocks Aider appends to project history.
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use leash_model::{Draft, Grade, HostId, Kind, Plane, Record, SourcePointer, Timestamp};
use leash_store::{Archive, Store};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};

use crate::native::{session_draft, ImportError, ImportReport};

const LIMIT: u64 = 16 << 20;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Prompt,
    Prose,
    Output,
}

struct State<'a> {
    base: Draft,
    archive: &'a Archive,
    source: &'a str,
    mode: Option<Mode>,
    block: String,
    start: u64,
    last_cost: f64,
}

impl State<'_> {
    fn emit(
        &self,
        kind: Kind,
        part: usize,
        fields: Value,
        records: &mut Vec<Record>,
    ) -> Result<(), ImportError> {
        let mut body =
            json!({"harness":"aider","secret":true,"part":part,"time_basis":"session_start"});
        if let Some(extra) = fields.as_object() {
            for (key, value) in extra {
                body[key] = value.clone();
            }
        }
        records.push(
            Draft {
                kind,
                plane: kind.plane().unwrap_or(Plane::World),
                body,
                raw: Some(
                    self.archive
                        .keep(&self.base.host, self.source, self.block.as_bytes())?
                        .whole(),
                ),
                grade: Grade::Held,
                refs: vec![],
                source: Some(SourcePointer {
                    path: self.source.into(),
                    inode: None,
                    offset: self.start,
                }),
                ..self.base.clone()
            }
            .seal()?,
        );
        Ok(())
    }

    fn flush(&mut self, records: &mut Vec<Record>) -> Result<(), ImportError> {
        match self.mode.take() {
            Some(Mode::Prompt) => {
                if self
                    .block
                    .lines()
                    .any(|s| s.strip_prefix("####").is_some_and(|t| !t.trim().is_empty()))
                {
                    self.emit(Kind::Prompt, 0, Value::Null, records)?;
                }
            }
            Some(Mode::Prose) => {
                if !self.block.trim().is_empty() {
                    self.emit(Kind::Prose, 0, Value::Null, records)?;
                }
            }
            Some(Mode::Output) => {
                let mut rest = false;
                for (i, line) in self.block.lines().enumerate() {
                    let text = line.trim_start_matches('>').trim();
                    if let Some(rest) = text.strip_prefix("Tokens: ") {
                        let (tokens, cost) = rest.split_once(". Cost: ").unwrap_or((rest, ""));
                        let mut body = json!({});
                        for segment in [" sent", " cache write", " cache hit", " received"] {
                            let Some(pos) = tokens.find(segment) else {
                                continue;
                            };
                            let count = tokens[..pos]
                                .rsplit_once(' ')
                                .map_or(&tokens[..pos], |(_, n)| n);
                            let field = match segment {
                                " sent" => "tin",
                                " cache write" => "tcw",
                                " cache hit" => "tcr",
                                _ => "tout",
                            };
                            body[field] = json!(number(count)?);
                        }
                        self.emit(Kind::Usage, i, body, records)?;
                        if let Some((_, total)) = cost.split_once(" message, $") {
                            let total = total
                                .strip_suffix(" session.")
                                .unwrap_or(total)
                                .parse::<f64>()
                                .map_err(|_| ImportError::Usage)?;
                            if total < 0.0 || !total.is_finite() {
                                return Err(ImportError::Usage);
                            }
                            if total > 0.0 {
                                let delta = if total < self.last_cost {
                                    total
                                } else {
                                    total - self.last_cost
                                };
                                self.emit(Kind::Usage,i,json!({"cost":delta,"cost_kind":"reported","reported_cost":total}),records)?;
                                self.last_cost = total;
                            }
                        }
                    } else if let Some(path) = text
                        .strip_prefix("Applied edit to ")
                        .filter(|p| !p.is_empty())
                    {
                        self.emit(
                            Kind::FsObservation,
                            i,
                            json!({"source":"tool_result","path":path,"op":"write"}),
                            records,
                        )?;
                    } else if text
                        .strip_prefix("Commit ")
                        .and_then(|rest| rest.split_whitespace().next())
                        .is_some_and(|id| {
                            (6..=40).contains(&id.len())
                                && id.bytes().all(|b| b.is_ascii_hexdigit())
                        })
                    {
                        self.emit(Kind::ToolCall, i, json!({"op":"commit"}), records)?;
                    } else {
                        if let Some(model) = text
                            .strip_prefix("Main model: ")
                            .or_else(|| text.strip_prefix("Model: "))
                            .and_then(|m| m.split_once(" with "))
                            .map(|(model, _)| model)
                        {
                            self.base.body["model"] = json!(model);
                        }
                        rest |= !text.is_empty();
                    }
                }
                if rest {
                    self.emit(Kind::ToolResult, 0, Value::Null, records)?;
                }
            }
            None => (),
        }
        self.block.clear();
        Ok(())
    }
}

fn number(text: &str) -> Result<i64, ImportError> {
    let text = text.replace(',', "");
    let (num, mult) = if let Some(n) = text.strip_suffix('k') {
        (n, 1e3)
    } else if let Some(n) = text.strip_suffix('M') {
        (n, 1e6)
    } else {
        (text.as_str(), 1.0)
    };
    let n = num.parse::<f64>().map_err(|_| ImportError::Usage)? * mult;
    if !n.is_finite() || n < 0.0 || n >= i64::MAX as f64 {
        return Err(ImportError::Usage);
    }
    Ok(n as i64)
}

fn zone() -> Option<String> {
    std::env::var("LEASH_TRANSCRIPT_TIMEZONE")
        .ok()
        .or_else(|| std::env::var("TZ").ok())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::fs::read_link("/etc/localtime")
                .ok()?
                .to_str()?
                .split_once("zoneinfo/")
                .map(|(_, zone)| zone.to_owned())
        })
        .or_else(|| {
            std::fs::read_to_string("/etc/timezone")
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        })
}

pub fn import(
    path: &Path,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    let mut input = BufReader::new(File::open(path)?);
    let source = path
        .to_str()
        .ok_or(ImportError::Format("Aider history path must be UTF-8"))?;
    // The previous collector exposed this truncated path digest as Aider's native
    // session name. Custody always uses the full SHA-256 of the captured bytes.
    let tag = format!("{:x}", Sha1::digest(source.as_bytes()));
    let tag = &tag[..8];
    let zone = zone();
    let mut state: Option<State<'_>> = None;
    let mut buffer = Vec::new();
    let mut offset = 0;
    let mut pending = Vec::new();
    let mut report = ImportReport::default();
    loop {
        buffer.clear();
        let len = (&mut input)
            .take(LIMIT + 1)
            .read_until(b'\n', &mut buffer)? as u64;
        if len == 0 {
            break;
        }
        if len > LIMIT {
            return Err(ImportError::Oversized(offset));
        }
        let start = offset;
        offset += len;
        let line = std::str::from_utf8(&buffer)
            .map_err(|_| ImportError::Format("Aider history must be UTF-8"))?;
        let text = line.trim_end_matches(['\n', '\r']);
        if let Some(local) = text
            .strip_prefix("# aider chat started at ")
            .map(str::trim)
            .filter(|t| {
                t.len() == 19
                    && format!("{}Z", t.replace(' ', "T"))
                        .parse::<Timestamp>()
                        .is_ok()
            })
        {
            if let Some(mut old) = state.take() {
                old.flush(&mut pending)?;
                pending.push(old.base.seal()?);
            }
            let micros:i64=store.batch()?.transaction().query_one("SELECT (extract(epoch FROM ($1::text::timestamp AT TIME ZONE coalesce($2,current_setting('TimeZone'))))*1000000)::bigint",&[&local,&zone]).map_err(leash_store::StoreError::from)?.get(0);
            let at = Timestamp::from_unix_micros(micros)
                .map_err(|_| ImportError::Format("invalid Aider session start"))?;
            let name = format!("{tag}:{}", local.replace(' ', "T"));
            let mut base = session_draft("aider", host, seen, at, &name);
            base.body["cwd"] = json!(path.parent().and_then(Path::to_str));
            state = Some(State {
                base,
                archive,
                source,
                mode: None,
                block: String::new(),
                start: offset,
                last_cost: 0.0,
            });
            continue;
        }
        let Some(s) = state.as_mut() else {
            continue;
        };
        let next =
            if text.starts_with("####") && (text.ends_with("  ") || s.mode == Some(Mode::Prompt)) {
                Some(Mode::Prompt)
            } else if text == ">" || text.starts_with("> ") {
                Some(Mode::Output)
            } else if text.trim().is_empty() {
                s.mode.filter(|m| *m == Mode::Prose)
            } else {
                Some(Mode::Prose)
            };
        if s.mode != next {
            s.flush(&mut pending)?;
            s.mode = next;
            s.start = start;
        }
        if next.is_some() {
            if s.block.len() as u64 + len > LIMIT {
                return Err(ImportError::Oversized(s.start));
            }
            s.block.push_str(line);
        }
        if pending.len() >= 128 {
            report.new_records += store.append(&pending)?.new;
            pending.clear();
        }
    }
    // A trailing block can still grow on the next append. Only a boundary seals it.
    let current = state.ok_or(ImportError::Format("Aider history has no session heading"))?;
    pending.push(current.base.seal()?);
    report.new_records += store.append(&pending)?.new;
    Ok(report)
}
