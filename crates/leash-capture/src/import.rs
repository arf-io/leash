//! The first attempt's history, made into records.
//!
//! A row of the old store is turned back into the collector line it was made from, and goes through the
//! conversion the live bridge uses ([`crate::collector`]). So a session watched live and imported later
//! is the same records, and importing twice adds nothing (INV-04). A row that cannot be converted
//! becomes a gap that names it: nothing is dropped without a word.
//!
//! The old store is read in short steps, each its own statement, so its write-ahead log is never held
//! open for the length of an import.

use std::collections::BTreeMap;

use leash_model::{
    Draft, Grade, HostId, Kind, Plane, Producer, Record, SealError, SessionId, SourcePointer,
    Subject, Surface, Timestamp,
};
use leash_store::{Archive, CustodyError, Store, StoreError};
use rusqlite::{params, Connection, Row};
use serde_json::{json, Map, Value};

use crate::collector::{legacy_host_id, Event};

/// Events read and stored in one step.
const STEP: i64 = 2_000;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("the old store: {0}")]
    Old(#[from] rusqlite::Error),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Custody(#[from] CustodyError),
    #[error("a record could not be made: {0}")]
    Seal(#[from] SealError),
    #[error("the host {0:?} has no name an id can be made from")]
    Host(String),
}

/// What an import did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Rows read from the old store: sessions and events.
    pub read: u64,
    /// Records that were not stored before.
    pub new: u64,
    /// Rows that became a gap, by what was wrong with them.
    pub gaps: BTreeMap<String, u64>,
    /// The last event row read. An import can go on from here.
    pub last: i64,
}

/// Import every session and every event after row `after`. `seen` is when the import ran.
pub fn import(
    old: &Connection,
    store: &mut Store,
    archive: &Archive,
    after: i64,
    seen: Timestamp,
) -> Result<Report, ImportError> {
    let mut report = Report::default();

    // Sessions, paged by rowid like the events below: each page is read, its SQLite statement's rows
    // dropped, and only then appended, so no read snapshot is pinned across a destination write even
    // when the old store holds far more sessions than one page.
    let mut after_session = 0i64;
    loop {
        let mut step = old.prepare_cached(
            "select coalesce(read_host, host), harness, id, parent, title, cwd, branch, model, origin,
                    live, started, updated, rowid
             from sessions where rowid > ?1 order by rowid limit ?2",
        )?;
        let mut rows = step.query(params![after_session, STEP])?;
        let mut batch = Vec::new();
        let mut read = 0;
        while let Some(row) = rows.next()? {
            read += 1;
            after_session = row.get(12)?;
            batch.extend(session(row, seen)?);
        }
        drop(rows);
        if read == 0 {
            break;
        }
        report.read += read;
        report.new += append(store, &mut batch)?;
    }

    report.last = after;
    loop {
        let mut step = old.prepare_cached(
            "select n, coalesce(read_host, host), uid, coalesce(harness, ''), coalesce(session, ''), ts,
                    kind, title, detail, tool_id, path, patch, model, tin, tout, tcr, tcw, cost, cost_kind,
                    ms, snapshot, source, offset, extra
             from events where n > ?1 order by n limit ?2",
        )?;
        let mut rows = step.query(params![report.last, STEP])?;
        let mut batch = Vec::new();
        let mut read = 0;
        while let Some(row) = rows.next()? {
            read += 1;
            report.last = row.get(0)?;
            match event(row, archive, seen)? {
                Ok(records) => batch.extend(records),
                Err(why) => {
                    *report.gaps.entry(why.clone()).or_default() += 1;
                    batch.push(gap(row, &why, seen)?);
                }
            }
        }
        drop(rows);
        if read == 0 {
            return Ok(report);
        }
        report.read += read;
        report.new += append(store, &mut batch)?;
    }
}

fn append(store: &mut Store, batch: &mut Vec<Record>) -> Result<u64, ImportError> {
    let new = store.append(batch)?.new as u64;
    batch.clear();
    Ok(new)
}

fn host(name: &str) -> Result<HostId, ImportError> {
    legacy_host_id(name).map_err(|_| ImportError::Host(name.to_owned()))
}

/// A value the collector would have left out of its line: nothing, blank or zero.
fn blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::Number(n) => n.as_f64() == Some(0.0),
        _ => false,
    }
}

/// One session, as the record that describes it and the one that says it ended.
fn session(row: &Row, seen: Timestamp) -> Result<Vec<Record>, ImportError> {
    let read_host: String = row.get(0)?;
    let harness: String = row.get(1)?;
    let id: String = row.get(2)?;
    let host = host(&read_host)?;
    let times: (Option<f64>, Option<f64>) = (row.get(10)?, row.get(11)?);
    let at = times.1.or(times.0).and_then(time);
    let live = row.get::<_, Option<i64>>(9)?.unwrap_or(0) != 0;
    let mut body = Map::new();
    for (name, column) in [
        ("parent", 3),
        ("title", 4),
        ("cwd", 5),
        ("branch", 6),
        ("model", 7),
        ("origin", 8),
    ] {
        let value: Option<String> = row.get(column)?;
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            body.insert(name.into(), value.into());
        }
    }
    let about = |event: &str, live: bool| {
        let mut body = body.clone();
        body.insert("harness".into(), harness.clone().into());
        body.insert("id".into(), id.clone().into());
        body.insert("event".into(), event.into());
        body.insert("live".into(), live.into());
        Draft {
            kind: Kind::Life,
            plane: Plane::World,
            // A session with no time of its own is placed at the beginning, not at the time of import,
            // so that a second import makes the same record.
            at: at.unwrap_or_else(beginning),
            seen,
            host: host.clone(),
            producer: Producer {
                surface: Surface::Transcript,
                key: None,
            },
            subject: Subject {
                session: Some(SessionId::of(&harness, &id, &host)),
                ..Subject::default()
            },
            refs: Vec::new(),
            body: Value::Object(body),
            raw: None,
            source: None,
            grade: Grade::Observed,
            receipt: None,
        }
        .seal()
    };
    let mut records = vec![about("seen", live)?];
    if !live {
        records.push(about("ended", false)?);
    }
    Ok(records)
}

fn beginning() -> Timestamp {
    Timestamp::from_unix_micros(0).expect("the epoch is a time")
}

/// The same nearest-microsecond rounding the bridge uses, so both give one time.
fn time(seconds: f64) -> Option<Timestamp> {
    seconds
        .is_finite()
        .then(|| Timestamp::from_unix_micros((seconds * 1_000_000.0).round() as i64).ok())
        .flatten()
}

/// The row as the collector line it was made from.
fn line(row: &Row) -> Result<Map<String, Value>, rusqlite::Error> {
    let mut line = Map::new();
    for (name, column) in [("title", 7), ("detail", 8)] {
        let text: Option<String> = row.get(column)?;
        line.insert(name.into(), text.unwrap_or_default().into());
    }
    let text = |column: usize| row.get::<_, Option<String>>(column).map(Value::from);
    let number = |column: usize| row.get::<_, Option<i64>>(column).map(Value::from);
    let mut rest = vec![
        ("tool_id", text(9)?),
        ("path", text(10)?),
        ("patch", text(11)?),
        ("model", text(12)?),
        ("tin", number(13)?),
        ("tout", number(14)?),
        ("tcr", number(15)?),
        ("tcw", number(16)?),
        (
            "cost",
            row.get::<_, Option<f64>>(17)?
                .map_or(Value::Null, Value::from),
        ),
        ("cost_kind", text(18)?),
        ("ms", number(19)?),
        ("source", text(21)?),
        ("offset", number(22)?),
    ];
    if row.get::<_, Option<i64>>(20)?.unwrap_or(0) != 0 {
        rest.push(("snapshot", true.into()));
    }
    line.extend(
        rest.into_iter()
            .filter(|(_, v)| !blank(v))
            .map(|(k, v)| (k.to_owned(), v)),
    );
    if let Some(extra) = row.get::<_, Option<String>>(23)? {
        if let Ok(Value::Object(extra)) = serde_json::from_str(&extra) {
            line.extend(extra);
        }
    }
    Ok(line)
}

/// The records of one event row, or why it has none.
fn event(
    row: &Row,
    archive: &Archive,
    seen: Timestamp,
) -> Result<Result<Vec<Record>, String>, ImportError> {
    // The identity a gap is named by. A column error here is structural, not a payload gap: without a
    // host, read-host and harness there is nothing to name the gap with.
    let read_host: String = row.get(1)?;
    let host = host(&read_host)?;
    let (uid, harness): (String, String) = (row.get(2)?, row.get(3)?);
    // From here the columns are the event's own payload. A column that will not decode — a blob where
    // the collector wrote text, say — becomes a gap named by that identity rather than failing the
    // whole import; query and durable-store failures still propagate.
    match decoded(row, archive, &host, &uid, &harness, seen) {
        Err(ImportError::Old(error)) => Ok(Err(format!("a column could not be read: {error}"))),
        other => other,
    }
}

/// The records of one event row from its payload columns. A column that will not decode surfaces as
/// `ImportError::Old`, which [`event`] turns into a gap; everything else keeps its own fatality.
fn decoded(
    row: &Row,
    archive: &Archive,
    host: &HostId,
    uid: &str,
    harness: &str,
    seen: Timestamp,
) -> Result<Result<Vec<Record>, String>, ImportError> {
    let session: String = row.get(4)?;
    let Some(ts) = row.get::<_, Option<f64>>(5)? else {
        return Ok(Err("no time".into()));
    };
    let kind = row.get::<_, Option<String>>(6)?.unwrap_or_default();
    let mut line = line(row)?;
    if kind == "os" {
        return Ok(audit(line, uid, harness, &session, ts, host, seen));
    }
    line.extend([
        ("uid".to_owned(), uid.into()),
        ("harness".into(), harness.into()),
        ("session".into(), session.into()),
        ("ts".into(), ts.into()),
        ("kind".into(), kind.clone().into()),
    ]);
    let event: Event = match serde_json::from_value(Value::Object(line)) {
        Ok(event) => event,
        Err(_) => return Ok(Err(format!("a kind that is not known: {kind}"))),
    };
    let observed = match event.into_records(host.clone(), seen) {
        Ok(observed) => observed,
        Err(why) => return Ok(Err(why.to_string())),
    };
    let mut records = vec![observed.primary.seal()?];
    if let Some(edit) = observed.edit {
        let mut draft = edit.observation;
        if let Some(patch) = edit.patch {
            // Exactly what the bridge does with the same patch, so the ids agree.
            draft.raw = Some(
                archive
                    .keep(host, "collector patch", patch.as_bytes())?
                    .whole(),
            );
            draft.grade = Grade::Held;
        }
        records.push(draft.seal()?);
    }
    Ok(Ok(records))
}

/// An event of the OS audit: a process, a connection or a change to a file.
fn audit(
    line: Map<String, Value>,
    uid: &str,
    harness: &str,
    session: &str,
    ts: f64,
    host: &HostId,
    seen: Timestamp,
) -> Result<Vec<Record>, String> {
    let at = time(ts).ok_or("no time")?;
    let op = line
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let kind = match op.as_str() {
        "exec" | "fork" | "exit" => Kind::Process,
        "connect" => Kind::Net,
        "open" | "write" | "create" | "rename" | "unlink" | "link" => Kind::FsObservation,
        other => return Err(format!("an audit operation that is not known: {other}")),
    };
    let source = line
        .get("source")
        .and_then(Value::as_str)
        .zip(line.get("offset").and_then(Value::as_u64))
        .map(|(path, offset)| SourcePointer {
            path: path.into(),
            inode: None,
            offset,
        });
    let mut body = line;
    body.insert("uid".into(), uid.into());
    body.insert("op".into(), op.into());
    if !harness.is_empty() {
        body.insert("harness".into(), harness.into());
    }
    for field in ["source", "offset", "snapshot"] {
        body.remove(field);
    }
    Draft {
        kind,
        plane: Plane::World,
        at,
        seen,
        host: host.clone(),
        producer: Producer {
            surface: Surface::Audit,
            key: None,
        },
        subject: Subject {
            session: (!session.is_empty()).then(|| SessionId::of(harness, session, host)),
            ..Subject::default()
        },
        refs: Vec::new(),
        body: Value::Object(body),
        raw: None,
        source,
        grade: Grade::Observed,
        receipt: None,
    }
    .seal()
    .map(|record| vec![record])
    .map_err(|e| e.to_string())
}

/// A row that became nothing else, named so that nothing is lost without a word.
fn gap(row: &Row, why: &str, seen: Timestamp) -> Result<Record, ImportError> {
    let host = host(&row.get::<_, String>(1)?)?;
    let (uid, harness): (String, String) = (row.get(2)?, row.get(3)?);
    Ok(Draft {
        kind: Kind::Gap,
        plane: Plane::Proof,
        at: beginning(),
        seen,
        host,
        producer: Producer {
            surface: Surface::Transcript,
            key: None,
        },
        subject: Subject::default(),
        refs: Vec::new(),
        body: json!({ "what": why, "uid": uid, "harness": harness }),
        raw: None,
        source: None,
        grade: Grade::Gap,
        receipt: None,
    }
    .seal()?)
}
