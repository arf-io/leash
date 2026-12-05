#[path = "../../leash-store/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use leash_model::{HostId, Timestamp};
use leash_store::{Archive, Store};

/// Only the reference program and a closed session snapshot supplied by the operator are read.
#[test]
#[ignore = "local: compares an operator-supplied Hermes snapshot with the installed reference"]
fn local_hermes_session_and_event_totals_match_reference() {
    compare("hermes", "LEASH_HERMES_SNAPSHOT");
}

#[test]
#[ignore = "local: compares an operator-supplied FX snapshot with the installed reference"]
fn local_fx_session_and_event_totals_match_reference() {
    compare("fx", "LEASH_FX_SNAPSHOT");
}

#[test]
#[ignore = "local: compares an operator-supplied Cline manifest with the installed reference"]
fn local_cline_session_and_event_totals_match_reference() {
    compare("cline", "LEASH_CLINE_MANIFEST");
}

#[test]
#[ignore = "local: compares an operator-supplied OpenCode snapshot with the installed reference"]
fn local_opencode_session_and_event_totals_match_reference() {
    compare("opencode", "LEASH_OPENCODE_SNAPSHOT");
}

#[test]
#[ignore = "local: compares an operator-supplied Gemini chat with the installed reference"]
fn local_gemini_session_and_event_totals_match_reference() {
    compare("gemini", "LEASH_GEMINI_CHAT");
}

#[test]
#[ignore = "local: compares an operator-supplied Aider journal with the installed reference"]
fn local_aider_session_and_event_totals_match_reference() {
    compare("aider", "LEASH_AIDER_HISTORY");
}

#[test]
#[ignore = "local: compares operator-supplied Antigravity databases with the installed reference"]
fn local_agy_session_and_event_totals_match_reference() {
    compare("agy", "LEASH_AGY_SNAPSHOT");
}

#[test]
#[ignore = "local: compares an operator-supplied Codex rollout with the installed reference"]
fn local_codex_session_and_event_totals_match_reference() {
    compare("codex", "LEASH_CODEX_ROLLOUT");
}

#[test]
#[ignore = "local: compares an operator-supplied Claude transcript with the installed reference"]
fn local_claude_session_and_event_totals_match_reference() {
    compare("claude", "LEASH_CLAUDE_TRANSCRIPT");
}

fn compare(harness: &str, variable: &str) {
    use std::collections::BTreeMap;
    use std::process::Command;

    type Counts = BTreeMap<String, BTreeMap<String, i64>>;
    let reference =
        std::env::var_os("LEASH_REFERENCE_COLLECTOR").expect("set LEASH_REFERENCE_COLLECTOR");
    let path = std::path::PathBuf::from(
        std::env::var_os(variable).expect("set the harness snapshot path"),
    );
    let reference = Command::new("python3")
        .arg("-B")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/local/reference.py"
        ))
        .arg(harness)
        .arg(reference)
        .arg(&path)
        .output()
        .unwrap();
    assert!(reference.status.success(), "reference reader failed");
    let expected: Counts = serde_json::from_slice(&reference.stdout).expect("reference summary");
    assert!(
        !expected.is_empty(),
        "snapshot contains no reference sessions"
    );

    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let archive = Archive::open(dir.path()).unwrap();
    let at = Timestamp::from_unix_micros(0).unwrap();
    let host = HostId::assign(at, [8; 10]).unwrap();
    for repeat in [false, true] {
        let report = match harness {
            "hermes" => {
                leash_capture::hermes::import_messages(&path, &host, at, &archive, &mut store)
            }
            "cline" => leash_capture::cline::import(&path, &host, at, &archive, &mut store),
            "opencode" => leash_capture::opencode::import(&path, &host, at, &archive, &mut store),
            "gemini" => leash_capture::gemini::import(&path, &host, at, &archive, &mut store),
            "aider" => leash_capture::aider::import(&path, &host, at, &archive, &mut store),
            "agy" => leash_capture::agy::import(&path, &host, at, &archive, &mut store),
            "codex" | "claude" => {
                use leash_capture::native::{import, Format};
                let format = if harness == "codex" {
                    Format::Codex
                } else {
                    Format::ClaudeCode
                };
                let file = std::io::BufReader::new(std::fs::File::open(&path).unwrap());
                import(
                    file,
                    format,
                    path.to_str().unwrap(),
                    &host,
                    at,
                    &archive,
                    &mut store,
                )
            }
            "fx" => leash_capture::fx::import(&path, &host, at, &archive, &mut store),
            _ => unreachable!(),
        }
        .unwrap();
        if harness != "fx" {
            assert_eq!(report.gaps, 0, "snapshot contained an unrecognized frame");
        }
        assert_eq!(report.new_records == 0, repeat);
    }

    let mut db = db.client();
    let mut actual = Counts::new();
    for row in db
        .query("SELECT id, own_id FROM leash_view.session", &[])
        .unwrap()
    {
        let id: String = row.get(0);
        let native_id: String = row.get(1);
        let mut counts = BTreeMap::from([("session".into(), 1)]);
        for row in db.query("SELECT kind, count(DISTINCT coalesce(body->>'uid', id)) FROM leash.record WHERE subject->>'session' = $1 AND (kind <> 'life' OR body->>'event' NOT IN ('seen','ended')) GROUP BY kind", &[&id]).unwrap() {
            let kind: String = row.get(0);
            let name = match kind.as_str() {
                // The native reader also holds Codex provider instructions and
                // injected environment context. The first collector has no event
                // for those records. They are checked separately in native.rs.
                "mandate" if harness == "codex" => continue,
                "gap" if harness == "fx" => continue,
                "prompt" => "input",
                "fs.observation" => "edit",
                "prose" => "text",
                "tool.call" => "tool",
                "tool.result" => "result",
                "permission.request" => "policy",
                key => key,
            };
            counts.insert(name.into(), row.get(1));
        }
        let tokens = db.query_one("SELECT coalesce(sum(tokens_in),0)::bigint, coalesce(sum(tokens_out),0)::bigint, coalesce(sum(cached_in),0)::bigint, coalesce(sum(cached_out),0)::bigint FROM leash_view.usage WHERE session=$1", &[&id]).unwrap();
        for (i, key) in ["tin", "tout", "tcr", "tcw"].iter().enumerate() {
            let count: i64 = tokens.get(i);
            if count > 0 {
                counts.insert((*key).into(), count);
            }
        }
        let cost: i64 = db
            .query_one("SELECT cost FROM leash_view.session WHERE id=$1", &[&id])
            .unwrap()
            .get(0);
        if cost > 0 {
            counts.insert("cost_micros".into(), cost);
        }
        actual.insert(native_id, counts);
    }
    // Keep private session identifiers out of assertion output.
    assert!(
        actual.keys().eq(expected.keys()),
        "native session identifiers differ"
    );
    for (key, reference) in &expected {
        let imported = &actual[key];
        for field in reference.keys().chain(imported.keys()) {
            assert_eq!(
                imported.get(field),
                reference.get(field),
                "local {field} total differs"
            );
        }
    }
}
