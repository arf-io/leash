use std::io;
use std::num::NonZeroUsize;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, ExitStatus, Stdio};

use leash_capture::collector::{
    ingest_child, ingest_run, legacy_host_id, BridgeTransaction, Entry, Event, EventError,
    EventKind, IngestError, ReadError, Run, RunOutcome, Update,
};
use leash_model::{
    AnyId, Grade, HostId, Kind, Plane, RefKind, SessionId, Surface, Timestamp, ToolCallId,
};
use serde_json::json;

const SYNTHETIC_RUN: &str = concat!(
    r#"{"t":"session","harness":"codex","id":"fixture-session","live":true}"#,
    "\n",
    r#"{"t":"event","uid":"fixture-usage","harness":"codex","session":"fixture-session","ts":1768478400.123456,"kind":"usage","tin":7}"#,
    "\n",
    r#"{"t":"event","uid":"fixture-usage","harness":"codex","session":"fixture-session","ts":1768478400.123456,"kind":"usage","tin":9}"#,
    "\n",
    r#"{"t":"backup","uid":"fixture-backup","harness":"codex","session":"fixture-session","path":"notes.md","existed":false}"#,
    "\n",
    r#"{"t":"cursor","source":"fixture/transcript.jsonl","inode":4,"offset":61,"size":120,"state":{"sample":true}}"#,
    "\n",
    r#"{"t":"error","source":"fixture/unreadable.jsonl"}"#,
    "\n",
    r#"{"t":"done","complete":false,"events":2}"#,
    "\n",
);

fn run(input: &[u8]) -> Run<&[u8]> {
    Run::new(input, NonZeroUsize::new(4096).unwrap())
}

#[test]
fn preserves_full_frames_and_partial_page_cursors() {
    let mut stream = run(SYNTHETIC_RUN.as_bytes());
    let mut frames = Vec::new();
    while let Some(frame) = stream.read_frame().unwrap() {
        frames.push(frame);
    }
    assert!(stream.read_frame().unwrap().is_none());
    assert_eq!(frames.len(), 7);
    let bytes: Vec<_> = frames
        .iter()
        .flat_map(|frame| frame.bytes.iter().copied())
        .collect();
    assert_eq!(bytes, SYNTHETIC_RUN.as_bytes());
    assert!(!format!("{:?}", frames[1]).contains("fixture-session"));
    assert!(matches!(&frames[0].entry, Entry::Session(session) if session.id == "fixture-session"));
    for (index, count) in [(1, 7), (2, 9)] {
        let Entry::Event(event) = &frames[index].entry else {
            panic!("expected a usage event");
        };
        assert_eq!(event.kind, EventKind::Usage);
        assert_eq!(event.uid, "fixture-usage");
        assert_eq!(event.details["tin"], count);
    }
    assert!(matches!(&frames[3].entry, Entry::Backup(backup) if backup.path == "notes.md"));
    let Entry::Cursor(cursor) = &frames[4].entry else {
        panic!("expected a source cursor");
    };
    assert_eq!(cursor.offset, 61);
    assert_eq!(cursor.details["state"], json!({ "sample": true }));
    assert!(matches!(&frames[5].entry, Entry::Error { .. }));
    assert!(matches!(
        &frames[6].entry,
        Entry::Done {
            complete: false,
            ..
        }
    ));
}

#[test]
fn a_stream_cut_off_after_a_cursor_is_refused() {
    let mut stream = run(b"{\"t\":\"cursor\",\"source\":\"input\",\"offset\":3}\n");
    assert!(matches!(
        stream.read_frame().unwrap().unwrap().entry,
        Entry::Cursor(_)
    ));
    assert!(matches!(stream.read_frame(), Err(ReadError::MissingDone)));
    assert!(matches!(stream.read_frame(), Err(ReadError::Refused)));
}

#[test]
fn a_done_marker_without_its_newline_is_incomplete() {
    let mut stream = run(b"{\"t\":\"done\"}");
    assert!(matches!(
        stream.read_frame(),
        Err(ReadError::Unterminated { line: 1 })
    ));
}

#[test]
fn another_frame_after_done_prevents_a_successful_end() {
    let mut stream = run(b"{\"t\":\"done\"}\n{\"t\":\"done\"}\n");
    assert!(matches!(
        stream.read_frame().unwrap().unwrap().entry,
        Entry::Done { complete: true, .. }
    ));
    assert!(matches!(
        stream.read_frame(),
        Err(ReadError::TrailingData { line: 2 })
    ));
}

#[test]
fn refuses_oversized_frames_without_consuming_the_whole_line() {
    let input = [b'x'; 64];
    let mut stream = Run::new(input.as_slice(), NonZeroUsize::new(8).unwrap());
    assert!(matches!(
        stream.read_frame(),
        Err(ReadError::FrameTooLong { line: 1 })
    ));
    assert!(matches!(stream.read_frame(), Err(ReadError::Refused)));
}

#[test]
fn an_invalid_entry_does_not_print_the_input() {
    let mut stream = run(b"{\"t\":\"unrecognized_fixture\"}\n");
    let error = stream.read_frame().unwrap_err();
    assert!(matches!(error, ReadError::InvalidEntry { line: 1, .. }));
    assert!(!error.to_string().contains("unrecognized_fixture"));
}

fn timestamp(micros: i64) -> Timestamp {
    Timestamp::from_unix_micros(micros).unwrap()
}

fn read_host() -> HostId {
    legacy_host_id("tidewatch-home").unwrap()
}

#[test]
fn legacy_host_identity_is_pinned_and_requires_a_name() {
    assert_eq!(read_host().as_str(), "ho_00000000000P8GR7EE9BTYX149");
    assert_ne!(read_host(), legacy_host_id("tidewatch-build").unwrap());
    assert_eq!(legacy_host_id(""), Err(EventError::Host));
}

#[test]
fn a_collector_line_and_its_legacy_row_have_one_record_id() {
    let original = r#"{"t":"event","uid":"fixture-usage","harness":"claude","session":"fixture-session","ts":1768478400.123456,"kind":"usage","tin":7,"source":"fixture/current.jsonl","offset":11,"bytes":83}"#;
    let line = format!("{original}\n");
    let mut stream = run(line.as_bytes());
    let Entry::Event(event) = stream.read_frame().unwrap().unwrap().entry else {
        panic!("expected an event from the collector");
    };
    let reconstructed: Event = serde_json::from_value(json!({
        "harness": "claude",
        "session": "fixture-session",
        "kind": "usage",
        "uid": "fixture-usage",
        "ts": 1768478400.123456,
        "tin": 7,
        "source": "fixture/archived.jsonl",
        "offset": 11,
    }))
    .unwrap();

    let bridge = event
        .into_records(read_host(), timestamp(1))
        .unwrap()
        .primary
        .seal()
        .unwrap();
    let importer = reconstructed
        .into_records(read_host(), timestamp(2))
        .unwrap()
        .primary
        .seal()
        .unwrap();
    assert_eq!(bridge.id(), importer.id());
    assert_eq!(bridge.at, timestamp(1_768_478_400_123_456));
    assert_eq!(bridge.kind, Kind::Usage);
    assert_eq!(bridge.grade, Grade::Observed);
    assert_eq!(bridge.producer.surface, Surface::Transcript);
    assert_eq!(
        bridge.subject.session,
        Some(SessionId::of("claude", "fixture-session", &read_host()))
    );
    assert_eq!(bridge.body["uid"], "fixture-usage");
    assert_eq!(bridge.body["tin"], 7);
    assert!(bridge.body.get("bytes").is_none());
    assert!(bridge.body.get("source").is_none());
    assert!(bridge.raw.is_none());
}

#[test]
fn source_offsets_and_nonfinite_times_are_checked() {
    let invalid_source: Event = serde_json::from_value(json!({
        "uid": "sample",
        "harness": "codex",
        "session": "sample",
        "ts": 0.0,
        "kind": "input",
        "source": "fixture/line.jsonl",
        "offset": -1,
    }))
    .unwrap();
    assert!(matches!(
        invalid_source.into_records(read_host(), timestamp(1)),
        Err(EventError::Source)
    ));
    let invalid_timestamp = Event {
        uid: "sample".into(),
        harness: "codex".into(),
        session: "sample".into(),
        ts: f64::NAN,
        kind: EventKind::Input,
        details: Default::default(),
    };
    assert!(matches!(
        invalid_timestamp.into_records(read_host(), timestamp(1)),
        Err(EventError::Timestamp)
    ));
}

#[test]
fn a_missing_offset_stays_distinct_from_an_explicit_zero() {
    let base = json!({
        "uid": "sample",
        "harness": "codex",
        "session": "sample",
        "ts": 0.0,
        "kind": "text",
        "source": "fixture/line.jsonl",
    });
    let seal = |value| {
        serde_json::from_value::<Event>(value)
            .unwrap()
            .into_records(read_host(), timestamp(1))
            .unwrap()
            .primary
            .seal()
            .unwrap()
    };
    let missing = seal(base.clone());
    let mut explicit = base;
    explicit["offset"] = json!(0);
    let explicit = seal(explicit);

    assert!(missing.source.is_none());
    assert_eq!(explicit.source.as_ref().unwrap().offset, 0);
    assert_ne!(missing.id(), explicit.id());
}

#[test]
fn a_legacy_policy_answer_keeps_its_title_and_source_grade() {
    let event: Event = serde_json::from_value(json!({
        "uid": "fixture-policy",
        "harness": "codex",
        "session": "fixture-session",
        "ts": 0.0,
        "kind": "policy",
        "title": "Denied",
        "offset": 10,
    }))
    .unwrap();
    let draft = event
        .into_records(read_host(), timestamp(1))
        .unwrap()
        .primary;
    assert_eq!(draft.kind, Kind::PermissionRequest);
    assert_eq!(draft.plane, Plane::Hands);
    assert_eq!(draft.body["title"], "Denied");
    assert_eq!(draft.grade, Grade::Observed);
    assert!(draft.source.is_none());
    assert!(draft.seal().is_ok());
}

#[test]
fn an_edit_yields_a_tool_call_and_a_linked_file_observation() {
    let event: Event = serde_json::from_value(json!({
        "uid": "fixture-edit",
        "harness": "codex",
        "session": "fixture-session",
        "ts": 0.0,
        "kind": "edit",
        "tool_id": "fixture-tool",
        "path": "notes.md",
        "patch": "+ an invented change\n",
    }))
    .unwrap();
    let mapped = event.into_records(read_host(), timestamp(1)).unwrap();
    let call = mapped.primary.seal().unwrap();
    let edit = mapped.edit.unwrap();
    let observation = edit.observation.seal().unwrap();
    let session = call.subject.session.as_ref().unwrap();

    assert_eq!(call.kind, Kind::ToolCall);
    assert_eq!(observation.kind, Kind::FsObservation);
    assert_ne!(call.id(), observation.id());
    assert_eq!(observation.refs[0].kind, RefKind::EffectOf);
    assert_eq!(
        observation.refs[0].to,
        AnyId::from(ToolCallId::of(session, "fixture-tool"))
    );
    assert_eq!(observation.body["source"], "patch");
    assert_eq!(observation.body["path"], "notes.md");
    assert_eq!(edit.patch.as_deref(), Some("+ an invented change\n"));
    assert!(call.body.get("patch").is_none());
    assert!(observation.body.get("patch").is_none());
    assert_eq!(observation.grade, Grade::Observed);
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum StoredUpdate {
    Session,
    Event,
    Backup,
    Cursor(u64),
    Gap,
    Complete(Vec<String>),
}

struct TestTransaction<'a> {
    durable: &'a mut Vec<StoredUpdate>,
    staged: Vec<StoredUpdate>,
    reject_cursor: bool,
}

impl BridgeTransaction for TestTransaction<'_> {
    type Error = io::Error;

    fn stage(&mut self, update: Update) -> io::Result<()> {
        let staged = match update {
            Update::Session(_) => StoredUpdate::Session,
            Update::Event(_) => StoredUpdate::Event,
            Update::Backup(_) => StoredUpdate::Backup,
            Update::Cursor(cursor) => {
                if self.reject_cursor {
                    return Err(io::Error::other("fixture cursor failure"));
                }
                StoredUpdate::Cursor(cursor.offset)
            }
            Update::Gap(draft) => {
                assert_eq!(draft.kind, Kind::Gap);
                assert_eq!(draft.grade, Grade::Gap);
                assert!(draft.seal().is_ok());
                StoredUpdate::Gap
            }
            Update::RunComplete { adapters } => StoredUpdate::Complete(adapters),
        };
        self.staged.push(staged);
        Ok(())
    }

    fn commit(self) -> io::Result<()> {
        self.durable.extend(self.staged);
        Ok(())
    }
}

#[test]
fn a_successful_partial_page_commits_events_and_cursors_together() {
    let mut durable = Vec::new();
    let result = ingest_run(
        run(SYNTHETIC_RUN.as_bytes()),
        TestTransaction {
            durable: &mut durable,
            staged: Vec::new(),
            reject_cursor: false,
        },
        &read_host(),
        timestamp(1),
        || Ok(ExitStatus::from_raw(0)),
    );
    assert_eq!(result.unwrap(), RunOutcome::Partial);
    assert_eq!(
        durable,
        [
            StoredUpdate::Session,
            StoredUpdate::Event,
            StoredUpdate::Event,
            StoredUpdate::Backup,
            StoredUpdate::Cursor(61),
            StoredUpdate::Gap,
        ]
    );
}

#[test]
fn an_interrupted_run_and_an_unsuccessful_exit_keep_the_old_cursor() {
    let old = vec![StoredUpdate::Cursor(21)];
    let mut durable = old.clone();
    let truncated = SYNTHETIC_RUN.lines().take(5).collect::<Vec<_>>().join("\n") + "\n";
    let missing_done = ingest_run(
        run(truncated.as_bytes()),
        TestTransaction {
            durable: &mut durable,
            staged: Vec::new(),
            reject_cursor: false,
        },
        &read_host(),
        timestamp(1),
        || panic!("the reader refused the run before checking the exit status"),
    );
    assert!(matches!(
        missing_done,
        Err(IngestError::Read(ReadError::MissingDone))
    ));
    assert_eq!(durable, old);

    let failed_process = ingest_run(
        run(SYNTHETIC_RUN.as_bytes()),
        TestTransaction {
            durable: &mut durable,
            staged: Vec::new(),
            reject_cursor: false,
        },
        &read_host(),
        timestamp(1),
        || Ok(ExitStatus::from_raw(1 << 8)),
    );
    assert!(matches!(failed_process, Err(IngestError::Exit)));
    assert_eq!(durable, old);
}

#[test]
fn a_rejected_cursor_rolls_back_the_preceding_events() {
    let old = vec![StoredUpdate::Cursor(21)];
    let mut durable = old.clone();
    let rejected = ingest_run(
        run(SYNTHETIC_RUN.as_bytes()),
        TestTransaction {
            durable: &mut durable,
            staged: Vec::new(),
            reject_cursor: true,
        },
        &read_host(),
        timestamp(1),
        || panic!("the store refused the run before checking the exit status"),
    );
    assert!(matches!(rejected, Err(IngestError::Transaction(_))));
    assert_eq!(durable, old);
}

#[test]
fn a_real_process_must_succeed_even_after_printing_done() {
    for expected_exit in [0, 3] {
        let child = Command::new("sh")
            .args([
                "-c",
                r#"printf '%s\n' '{"t":"cursor","source":"fixture/line","offset":99}' '{"t":"done","adapters":["codex"]}'; exit "$1""#,
                "fixture",
                &expected_exit.to_string(),
            ])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut durable = Vec::new();
        let result = ingest_child(
            child,
            NonZeroUsize::new(4096).unwrap(),
            TestTransaction {
                durable: &mut durable,
                staged: Vec::new(),
                reject_cursor: false,
            },
            &read_host(),
            timestamp(1),
        );
        if expected_exit == 0 {
            assert_eq!(result.unwrap(), RunOutcome::Complete);
            assert_eq!(
                durable,
                [
                    StoredUpdate::Cursor(99),
                    StoredUpdate::Complete(vec!["codex".into()]),
                ]
            );
        } else {
            assert!(matches!(result, Err(IngestError::Exit)));
            assert!(durable.is_empty());
        }
    }
}
