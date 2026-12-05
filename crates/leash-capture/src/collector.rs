//! Read the legacy collector's newline-delimited output.
//!
//! The collector can stop at its byte budget and return a resumable page.
//! A caller must read through the final marker and EOF, check the subprocess
//! exit status, then commit the records and source cursors together.

use std::fmt;
use std::io::{self, BufRead, BufReader, Read};
use std::num::NonZeroUsize;
use std::process::{Child, ExitStatus};

use leash_model::{
    Draft, Grade, HostId, Kind, Plane, Producer, Ref, RefKind, SessionId, SourcePointer, Subject,
    Surface, Timestamp, ToolCallId,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// Imported history lacks enrolled host IDs. Both legacy inputs use the same
/// derivation from the original read-host name, even after a catalogue move.
pub fn legacy_host_id(read_host: &str) -> Result<HostId, EventError> {
    if read_host.is_empty() {
        return Err(EventError::Host);
    }
    let mut hash = Sha256::new();
    hash.update(b"leash.legacy-host.v1\0");
    hash.update(read_host.as_bytes());
    let mut randomness = [0; 10];
    randomness.copy_from_slice(&hash.finalize()[..10]);
    let epoch = Timestamp::from_unix_micros(0).expect("the Unix epoch fits Timestamp");
    HostId::assign(epoch, randomness).map_err(|_| EventError::Host)
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Entry {
    Session(Session),
    Event(Event),
    Backup(Backup),
    Cursor(SourceCursor),
    Error {
        #[serde(flatten)]
        details: Map<String, Value>,
    },
    Done {
        #[serde(default = "finished")]
        complete: bool,
        #[serde(default)]
        adapters: Vec<String>,
        #[serde(flatten)]
        totals: Map<String, Value>,
    },
}

fn finished() -> bool {
    true
}

#[derive(Deserialize)]
pub struct Session {
    pub harness: String,
    pub id: String,
    #[serde(flatten)]
    pub details: Map<String, Value>,
}

#[derive(Deserialize)]
pub struct Event {
    pub uid: String,
    pub harness: String,
    pub session: String,
    /// Seconds since the Unix epoch, as stored by the legacy collector.
    pub ts: f64,
    pub kind: EventKind,
    #[serde(flatten)]
    pub details: Map<String, Value>,
}

impl Event {
    /// Normalize a collector line or a reconstructed legacy row the same way.
    /// Its read host determines session identity, even if the catalogue later
    /// assigned the row to a different host.
    pub fn into_records(
        mut self,
        read_host: HostId,
        seen: Timestamp,
    ) -> Result<ObservedEvent, EventError> {
        let at = collector_time(self.ts).ok_or(EventError::Timestamp)?;
        let session = SessionId::of(&self.harness, &self.session, &read_host);
        // This length is present in collector output and absent from the legacy store.
        self.details.remove("bytes");
        let source_path = match self.details.remove("source") {
            Some(Value::String(path)) if !path.is_empty() => Some(path),
            None | Some(Value::Null) | Some(Value::String(_)) => None,
            Some(_) => return Err(EventError::Source),
        };
        let source_offset = match self.details.remove("offset") {
            Some(Value::Number(offset)) => Some(offset.as_u64().ok_or(EventError::Source)?),
            None | Some(Value::Null) => None,
            Some(_) => return Err(EventError::Source),
        };
        let source = source_path
            .zip(source_offset)
            .map(|(path, offset)| SourcePointer {
                path,
                inode: None,
                offset,
            });

        let mut edit = None;
        if self.kind == EventKind::Edit {
            let patch = match self.details.remove("patch") {
                Some(Value::String(patch)) => Some(patch),
                None | Some(Value::Null) => None,
                Some(_) => return Err(EventError::Patch),
            };
            let tool_id = self
                .details
                .entry("tool_id")
                .or_insert_with(|| Value::String(self.uid.clone()))
                .as_str()
                .ok_or(EventError::ToolId)?;
            edit = Some((ToolCallId::of(&session, tool_id), patch));
        }

        let (kind, plane) = self.kind.record_kind();
        self.details.insert("uid".into(), Value::String(self.uid));
        self.details
            .insert("harness".into(), Value::String(self.harness));
        let primary = Draft {
            kind,
            plane,
            at,
            seen,
            host: read_host,
            producer: Producer {
                surface: Surface::Transcript,
                key: None,
            },
            subject: Subject {
                session: Some(session),
                ..Subject::default()
            },
            refs: Vec::new(),
            body: Value::Object(self.details),
            // The collector supplies a summary and a location, without the referenced bytes.
            raw: None,
            source,
            grade: Grade::Observed,
            receipt: None,
        };
        let edit = edit.map(|(call, patch)| {
            let mut observation = Draft {
                kind: Kind::FsObservation,
                plane: Plane::World,
                refs: vec![Ref {
                    kind: RefKind::EffectOf,
                    to: call.into(),
                }],
                ..primary.clone()
            };
            if patch.is_some() {
                observation.body["source"] = Value::String("patch".into());
            }
            EditObservation { observation, patch }
        });
        Ok(ObservedEvent { primary, edit })
    }
}

pub(crate) fn collector_time(seconds: f64) -> Option<Timestamp> {
    if !seconds.is_finite() {
        return None;
    }
    let micros = (seconds * 1_000_000.0).round() as i64;
    Timestamp::from_unix_micros(micros).ok()
}

pub struct ObservedEvent {
    pub primary: Draft,
    pub edit: Option<EditObservation>,
}

pub struct EditObservation {
    pub observation: Draft,
    /// The collector's derived patch text, kept separate for custody.
    pub patch: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EventError {
    #[error("collector event requires a read-host name")]
    Host,
    #[error("collector event has an invalid timestamp")]
    Timestamp,
    #[error("collector event has an invalid source path or byte offset")]
    Source,
    #[error("collector edit has an invalid patch")]
    Patch,
    #[error("collector edit has an invalid tool id")]
    ToolId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Input,
    Text,
    Thinking,
    Tool,
    Result,
    Edit,
    Policy,
    Plan,
    Usage,
    Life,
}

impl EventKind {
    fn record_kind(self) -> (Kind, Plane) {
        match self {
            Self::Input => (Kind::Prompt, Plane::Intent),
            Self::Text => (Kind::Prose, Plane::Mind),
            Self::Thinking => (Kind::Thinking, Plane::Mind),
            Self::Tool => (Kind::ToolCall, Plane::Hands),
            Self::Result => (Kind::ToolResult, Plane::Hands),
            Self::Edit => (Kind::ToolCall, Plane::Hands),
            Self::Policy => (Kind::PermissionRequest, Plane::Hands),
            Self::Plan => (Kind::Plan, Plane::Mind),
            Self::Usage => (Kind::Usage, Plane::Mind),
            Self::Life => (Kind::Life, Plane::World),
        }
    }
}

#[derive(Deserialize)]
pub struct Backup {
    pub uid: String,
    pub harness: String,
    pub session: String,
    pub path: String,
    #[serde(flatten)]
    pub details: Map<String, Value>,
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub struct SourceCursor {
    pub source: String,
    pub offset: u64,
    #[serde(flatten)]
    pub details: Map<String, Value>,
}

pub struct Frame {
    pub entry: Entry,
    /// The collector's exact bytes, including the line ending.
    pub bytes: Vec<u8>,
}

impl fmt::Debug for Frame {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Frame")
            .field("byte_count", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("could not read collector output at line {line}")]
    Io { line: usize, source: io::Error },
    #[error("collector output ended before its done marker")]
    MissingDone,
    #[error("collector output continued after its done marker at line {line}")]
    TrailingData { line: usize },
    #[error("collector output line {line} exceeds the configured frame size")]
    FrameTooLong { line: usize },
    #[error("collector output line {line} ended without a newline")]
    Unterminated { line: usize },
    #[error("collector output has an invalid entry at line {line}, column {column}")]
    InvalidEntry { line: usize, column: usize },
    #[error("collector output was already refused")]
    Refused,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Reading,
    SawDone,
    Finished,
    Refused,
}

pub struct Run<R> {
    reader: R,
    line_limit: NonZeroUsize,
    line: usize,
    state: State,
}

impl<R: BufRead> Run<R> {
    /// The line limit includes the newline delimiter.
    pub fn new(reader: R, line_limit: NonZeroUsize) -> Self {
        Self {
            reader,
            line_limit,
            line: 0,
            state: State::Reading,
        }
    }

    /// Return EOF only after exactly one newline-terminated done marker.
    pub fn read_frame(&mut self) -> Result<Option<Frame>, ReadError> {
        let result = self.read_next();
        if result.is_err() {
            self.state = State::Refused;
        }
        result
    }

    fn read_next(&mut self) -> Result<Option<Frame>, ReadError> {
        match self.state {
            State::Finished => return Ok(None),
            State::Refused => return Err(ReadError::Refused),
            State::Reading | State::SawDone => {}
        }
        let mut bytes = Vec::new();
        let line = self.line + 1;
        self.reader
            .by_ref()
            .take(self.line_limit.get() as u64)
            .read_until(b'\n', &mut bytes)
            .map_err(|source| ReadError::Io { line, source })?;
        if bytes.is_empty() {
            if self.state == State::SawDone {
                self.state = State::Finished;
                return Ok(None);
            }
            return Err(ReadError::MissingDone);
        }
        if self.state == State::SawDone {
            return Err(ReadError::TrailingData { line });
        }
        if bytes.last() != Some(&b'\n') {
            return Err(if bytes.len() == self.line_limit.get() {
                ReadError::FrameTooLong { line }
            } else {
                ReadError::Unterminated { line }
            });
        }
        let entry = serde_json::from_slice(&bytes).map_err(|error| ReadError::InvalidEntry {
            line,
            column: error.column(),
        })?;
        self.line = line;
        if matches!(entry, Entry::Done { .. }) {
            self.state = State::SawDone;
        }
        Ok(Some(Frame { entry, bytes }))
    }
}

pub enum Update {
    Session(Session),
    Event(Box<ObservedEvent>),
    Backup(Backup),
    Cursor(SourceCursor),
    Gap(Box<Draft>),
    RunComplete { adapters: Vec<String> },
}

/// An open store transaction. Dropping it without committing must roll back
/// both records and collector cursors.
pub trait BridgeTransaction {
    type Error;

    fn stage(&mut self, update: Update) -> Result<(), Self::Error>;
    fn commit(self) -> Result<(), Self::Error>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    Complete,
    Partial,
}

#[derive(Debug, thiserror::Error)]
pub enum IngestError<E> {
    #[error(transparent)]
    Read(#[from] ReadError),
    #[error(transparent)]
    Event(#[from] EventError),
    #[error("could not wait for the collector process")]
    Wait(#[source] io::Error),
    #[error("the collector was started without an output pipe")]
    MissingOutput,
    #[error("collector process did not finish successfully")]
    Exit,
    #[error("collector transaction failed")]
    Transaction(#[source] E),
}

/// Read a collector child with piped stdout. The caller configures stderr
/// before transferring the child. Failed reads or writes still reap the child.
pub fn ingest_child<T: BridgeTransaction>(
    mut child: Child,
    line_limit: NonZeroUsize,
    transaction: T,
    host: &HostId,
    seen: Timestamp,
) -> Result<RunOutcome, IngestError<T::Error>> {
    let result = match child.stdout.take() {
        Some(stdout) => ingest_run(
            Run::new(BufReader::new(stdout), line_limit),
            transaction,
            host,
            seen,
            || child.wait(),
        ),
        None => Err(IngestError::MissingOutput),
    };
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

/// Stage a run, then commit after its marker, EOF, and successful process exit.
/// A partial page commits its own cursors so the next process can resume them.
/// The caller still owns the process if reading or staging fails before the wait.
pub fn ingest_run<R, T>(
    mut run: Run<R>,
    mut transaction: T,
    host: &HostId,
    seen: Timestamp,
    wait_for_exit: impl FnOnce() -> io::Result<ExitStatus>,
) -> Result<RunOutcome, IngestError<T::Error>>
where
    R: BufRead,
    T: BridgeTransaction,
{
    let mut outcome = RunOutcome::Complete;
    while let Some(frame) = run.read_frame()? {
        let update = match frame.entry {
            Entry::Session(session) => Update::Session(session),
            Entry::Event(event) => Update::Event(Box::new(event.into_records(host.clone(), seen)?)),
            Entry::Backup(backup) => Update::Backup(backup),
            Entry::Cursor(cursor) => Update::Cursor(cursor),
            Entry::Error { mut details } => {
                details
                    .entry("what")
                    .or_insert_with(|| Value::String("collector could not read a source".into()));
                Update::Gap(Box::new(Draft {
                    kind: Kind::Gap,
                    plane: Plane::Proof,
                    at: seen,
                    seen,
                    host: host.clone(),
                    producer: Producer {
                        surface: Surface::Transcript,
                        key: None,
                    },
                    subject: Subject::default(),
                    refs: Vec::new(),
                    body: Value::Object(details),
                    raw: None,
                    source: None,
                    grade: Grade::Gap,
                    receipt: None,
                }))
            }
            Entry::Done {
                complete, adapters, ..
            } => {
                if !complete {
                    outcome = RunOutcome::Partial;
                    continue;
                }
                Update::RunComplete { adapters }
            }
        };
        transaction
            .stage(update)
            .map_err(IngestError::Transaction)?;
    }
    if !wait_for_exit().map_err(IngestError::Wait)?.success() {
        return Err(IngestError::Exit);
    }
    transaction.commit().map_err(IngestError::Transaction)?;
    Ok(outcome)
}
