//! Record fixtures for the Tidewatch world in `design/mock/world.py`.

use leash_model::{
    BlobId, Custody, Draft, Grade, HostId, Kind, PackId, Plane, Producer, Record, SessionId,
    SourcePointer, Subject, Surface, Timestamp,
};
use serde_json::{json, Value};

struct Agent {
    name: &'static str,
    host: Host,
    harness: &'static str,
    model: &'static str,
    state: &'static str,
    tokens: u32,
    dollars: f64,
}

#[derive(Clone, Copy)]
struct Host {
    name: &'static str,
    seed: u8,
}

const STUDIO: Host = Host {
    name: "studio",
    seed: 0,
};
const FORGE: Host = Host {
    name: "forge",
    seed: 1,
};
const HARBOR: Host = Host {
    name: "harbor",
    seed: 2,
};

const AGENTS: &[Agent] = &[
    Agent {
        name: "marlowe",
        host: STUDIO,
        harness: "claude",
        model: "opus-5.5",
        state: "listening",
        tokens: 41_000,
        dollars: 3.22,
    },
    Agent {
        name: "rook",
        host: STUDIO,
        harness: "claude",
        model: "opus-5.5",
        state: "working",
        tokens: 182_000,
        dollars: 14.90,
    },
    Agent {
        name: "vesper",
        host: FORGE,
        harness: "codex",
        model: "gpt-6.2-sol",
        state: "held",
        tokens: 96_000,
        dollars: 9.44,
    },
    Agent {
        name: "kepler",
        host: STUDIO,
        harness: "agy",
        model: "gemini-4-neon",
        state: "working",
        tokens: 54_000,
        dollars: 6.02,
    },
    Agent {
        name: "juno",
        host: STUDIO,
        harness: "claude",
        model: "sonnet-5.5",
        state: "waiting",
        tokens: 23_000,
        dollars: 1.18,
    },
    Agent {
        name: "moss",
        host: FORGE,
        harness: "codex",
        model: "gpt-6-luna",
        state: "idle",
        tokens: 8_000,
        dollars: 0.31,
    },
    Agent {
        name: "wren",
        host: HARBOR,
        harness: "opencode",
        model: "ollama/qwen3-coder",
        state: "working",
        tokens: 55_000,
        dollars: 0.0,
    },
];

// The ordered marks on the mock's Score, one event per row here.
const SCORE: &[(&str, &str, Kind, &str)] = &[
    (
        "14:29:02",
        "marlowe",
        Kind::Message,
        "@rook witness retention first",
    ),
    (
        "14:29:10",
        "rook",
        Kind::Prompt,
        "make the witness retain exact",
    ),
    ("14:29:10", "wren", Kind::Shell, "hyperfine ./bench/append"),
    (
        "14:29:31",
        "rook",
        Kind::Thinking,
        "retention must precede co-sign",
    ),
    ("14:29:31", "kepler", Kind::ToolCall, "Read witness.rs"),
    ("14:30:04", "rook", Kind::ToolCall, "Read append.rs"),
    ("14:30:04", "vesper", Kind::Shell, "cargo test -p ledger"),
    (
        "14:30:19",
        "vesper",
        Kind::ToolResult,
        "41 passed · 2 failed",
    ),
    ("14:30:19", "juno", Kind::FsObservation, "append_e2e.rs +44"),
    (
        "14:30:40",
        "kepler",
        Kind::Prose,
        "retain() drops the proof on retry",
    ),
    ("14:30:40", "wren", Kind::ToolResult, "p50 1.84 ms ±0.06"),
    ("14:31:07", "rook", Kind::FsObservation, "append.rs +18 −4"),
    (
        "14:31:07",
        "vesper",
        Kind::FsObservation,
        "witness.rs +9 −2",
    ),
    ("14:31:33", "rook", Kind::Shell, "cargo check"),
    ("14:31:33", "juno", Kind::Shell, "cargo test append_e2e"),
    ("14:31:52", "rook", Kind::FsObservation, "append.rs +6 −1"),
    (
        "14:31:52",
        "kepler",
        Kind::Message,
        "@rook line 212 is the bug",
    ),
    (
        "14:32:05",
        "vesper",
        Kind::HoldOpened,
        "git push --force origin",
    ),
    (
        "14:32:05",
        "juno",
        Kind::ToolResult,
        "1 failed: retains_on_retry",
    ),
    (
        "14:32:11",
        "marlowe",
        Kind::Prose,
        "Hold is yours: force-push",
    ),
    (
        "14:32:11",
        "rook",
        Kind::ExchangeResponse,
        "opus-5.5 3.1k→412",
    ),
];

/// Original synthetic journal bytes for the held file observation.
pub const TIDEWATCH_JOURNAL: &str = "café\nappend.rs +18 −4\nend\n";
const HELD_LINE: &str = "append.rs +18 −4";

/// Generate a fixed, time-ordered set of sealed records for Tidewatch's sessions, Score, and usage.
/// The held row names an exact slice of the journal. A separate gap records missing attribution.
pub fn tidewatch_records() -> Vec<Record> {
    let started = timestamp("14:28:44");
    let mut records = Vec::with_capacity(2 * AGENTS.len() + SCORE.len());
    for agent in AGENTS {
        records.push(record(
            agent,
            started,
            Kind::Life,
            json!({
                "event": "seen",
                "title": agent.name,
                "cwd": format!("sample/ledger-core/{}", agent.name),
                "branch": "milestone/m3-witness",
                "model": agent.model,
                "live": agent.state != "idle",
                "status": agent.state,
                "waiting": (agent.state == "waiting").then_some("test result"),
            }),
        ));
    }
    for &(time, name, kind, text) in SCORE {
        let agent = AGENTS
            .iter()
            .find(|agent| agent.name == name)
            .expect("the fixture event has an agent");
        records.push(record(
            agent,
            timestamp(time),
            kind,
            json!({ "text": text }),
        ));
    }
    let rook = AGENTS.iter().find(|a| a.name == "rook").unwrap();
    records.push(record(
        rook, timestamp("14:32:11"), Kind::Gap,
        json!({"reason": "the file scan did not identify a writer", "text": "writer unknown for append.rs"}),
    ));
    for agent in AGENTS {
        records.push(record(
            agent,
            timestamp("14:32:11"),
            Kind::Usage,
            json!({ "tin": agent.tokens, "cost": agent.dollars, "cost_kind": "reported" }),
        ));
    }
    records
}

fn timestamp(time: &str) -> Timestamp {
    format!("2026-12-01T{time}Z")
        .parse()
        .expect("the fixture time is valid")
}

fn record(agent: &Agent, at: Timestamp, kind: Kind, mut body: Value) -> Record {
    let host = HostId::assign(timestamp("14:28:44"), [agent.host.seed; 10])
        .expect("the fixture host has a valid timestamp");
    let session = SessionId::of(agent.harness, agent.name, &host);
    let surface = match kind {
        Kind::Message => Surface::Table,
        Kind::ExchangeResponse => Surface::Wire,
        Kind::FsObservation => Surface::Files,
        Kind::HoldOpened => Surface::Decision,
        _ => Surface::Transcript,
    };
    body["harness"] = json!(agent.harness);
    body["id"] = json!(agent.name);
    body["read_host"] = json!(agent.host.name);
    let held = kind == Kind::FsObservation && body["text"] == HELD_LINE;
    let offset = TIDEWATCH_JOURNAL
        .find(HELD_LINE)
        .expect("fixture contains the held line") as u64;
    Draft {
        kind,
        plane: kind.plane().unwrap_or(Plane::World),
        at,
        seen: at,
        host,
        producer: Producer { surface, key: None },
        subject: Subject {
            pack: Some(PackId::history()),
            session: Some(session),
            ..Subject::default()
        },
        refs: Vec::new(),
        body,
        raw: held.then(|| Custody {
            blob: BlobId::of(TIDEWATCH_JOURNAL.as_bytes()),
            offset,
            length: HELD_LINE.len() as u64,
            slice: BlobId::of(HELD_LINE.as_bytes()),
        }),
        source: held.then(|| SourcePointer {
            path: "tidewatch-scan.log".into(),
            inode: None,
            offset,
        }),
        grade: if held {
            Grade::Held
        } else if kind == Kind::Gap {
            Grade::Gap
        } else {
            Grade::Observed
        },
        receipt: None,
    }
    .seal()
    .expect("the fixture record is valid")
}
