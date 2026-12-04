//! The Agent screen, drawn by leash-ui from the sample world through the binding engine and
//! the Nocturne host, held against its golden frames.
//!
//! The store is filled from the sample world as the Agent screen's queries return it
//! (leash-testkit's `sample/tidewatch/agent.json`), with rows in the shape of the Live API's
//! types. Everything on the screen below the masthead's trail is drawn from the store: the
//! header, the three feeds and the second shelf.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use leash_testkit::cells::Frame;
use leash_testkit::golden::{Accepted, GoldenKey, Goldens, Motion};
use leash_ui::bind::load::Screen;
use leash_ui::format;
use leash_ui::host::ManualClock;
use leash_ui::runtime::Runtime;
use leash_ui::store::{Change, SortKey, Store, Value};
use serde_json::Value as Json;

const SCENE: &str = include_str!("../../../screens/agent/agent.scene.json");
const PACK: &str = include_str!("../../../screens/agent/agent.pack.json");
const MAP: &str = include_str!("../../../screens/agent/agent.bind.toml");
const SAMPLE: &str = include_str!("../../leash-testkit/sample/tidewatch/agent.json");
const PACK_SAMPLE: &str = include_str!("../../leash-testkit/sample/tidewatch/pack.json");

fn name(text: &str) -> Arc<str> {
    Arc::from(text)
}

/// The sample world in a store: every query of the Agent screen and the view it is drawn in.
fn sample_world() -> Store {
    let sample: Json = serde_json::from_str(SAMPLE).expect("the sample is JSON");
    let pack: Json = serde_json::from_str(PACK_SAMPLE).expect("the pack sample is JSON");
    let holds = &pack["queries"]["holds"];
    let mut delta = vec![
        Change::Single {
            name: name("overview"),
            value: Value::from_json(&pack["queries"]["overview"]["single"]),
        },
        Change::Single {
            name: name("ledger"),
            value: Value::from_json(&pack["queries"]["ledger"]["single"]),
        },
        Change::Snapshot {
            name: name("holds"),
            rows: holds["rows"]
                .as_array()
                .expect("the holds are rows")
                .iter()
                .map(|row| {
                    (
                        name(row["key"].as_str().unwrap()),
                        SortKey::new(row["sort"].as_str().unwrap().as_bytes()),
                        Value::from_json(&row["row"]),
                    )
                })
                .collect(),
            total: holds["total"].as_u64().unwrap(),
            before: 0,
        },
    ];
    for (query, result) in sample["queries"]
        .as_object()
        .expect("the sample has queries")
    {
        if let Some(single) = result.get("single") {
            delta.push(Change::Single {
                name: name(query),
                value: Value::from_json(single),
            });
            continue;
        }
        // Rows are in the order the server sorts them; their position is their sort key.
        let rows = result["rows"]
            .as_array()
            .expect("a query's result is one value or rows")
            .iter()
            .enumerate()
            .map(|(position, row)| {
                (
                    name(row["key"].as_str().expect("a row has a key")),
                    SortKey::new(&(position as u32).to_be_bytes()),
                    Value::from_json(&row["row"]),
                )
            })
            .collect();
        delta.push(Change::Snapshot {
            name: name(query),
            rows,
            total: result["total"].as_u64().unwrap(),
            before: result["before"].as_u64().unwrap(),
        });
    }
    for (variable, value) in sample["view"].as_object().expect("the sample has a view") {
        delta.push(Change::Single {
            name: name(&format!("${variable}")),
            value: Value::from_json(value),
        });
    }
    let mut store = Store::new();
    store
        .apply(&delta)
        .expect("the sample world is a sound delta");
    store
}

fn goldens() -> Goldens {
    let screens = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../screens");
    Goldens::new(
        screens,
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("golden-evidence"),
    )
}

fn open() -> Runtime {
    let screen = Screen::load(SCENE, Some(PACK), MAP, &format::all()).unwrap_or_else(|faults| {
        panic!(
            "screens/agent does not load:\n{}",
            faults
                .iter()
                .map(|fault| fault.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        )
    });
    Runtime::open(screen, format::all()).expect("the Agent screen opens in a scene")
}

/// Whether this run accepts the frames it draws as the goldens, in place of checking them.
/// Accepting is a person's act (LEASH_GOLDEN=accept); CI never sets it.
fn accepting() -> bool {
    std::env::var_os("LEASH_GOLDEN").is_some_and(|value| value == "accept")
}

fn check_at(size: (u16, u16)) {
    check_at_motion(size, Motion::Full);
    check_at_motion(size, Motion::Still);
}

/// At still motion one moment is enough: t0 equals settled (held by the INV-24 test).
fn check_at_motion(size: (u16, u16), motion: Motion) {
    let mut runtime = open();
    if motion == Motion::Still {
        runtime
            .host()
            .set_motion(leash_ui::tokens::MotionSetting::Still);
    }
    let store = sample_world();
    let mut clock = ManualClock::new(0);
    let mut failures = Vec::new();
    let times: &[u64] = if motion == Motion::Still {
        &[0]
    } else {
        &[0, 900, 4500]
    };
    for &time_ms in times {
        clock.set(time_ms * 1000);
        let drawn = runtime
            .frame(&store, &clock, size)
            .expect("the frame is drawn");
        assert!(
            runtime.faults().is_empty(),
            "the sample world is drawn without a fault: {:?}",
            runtime.faults()
        );
        let frame = Frame::from_dump(&drawn.to_dump_text()).expect("the host's dump is a frame");
        let key = GoldenKey::new("agent", "agent", "tidewatch", size, time_ms, motion)
            .expect("a golden's key");
        if accepting() {
            match goldens().accept(&key, &frame) {
                Ok(Accepted::Unchanged) => {}
                Ok(outcome) => println!("golden {key}: accepted ({outcome:?})"),
                Err(error) => failures.push(error.to_string()),
            }
        } else if let Err(failure) = goldens().check(&key, &frame) {
            failures.push(failure.to_string());
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn the_agent_screen_at_160x48_matches_its_goldens() {
    check_at((160, 48));
}

#[test]
fn the_agent_screen_at_200x56_matches_its_golden() {
    check_at((200, 56));
}

#[test]
fn the_agent_screen_at_124x38_matches_its_golden() {
    check_at((124, 38));
}

#[test]
fn the_agent_screen_at_84x26_matches_its_golden() {
    check_at((84, 26));
}

#[test]
fn the_agent_screen_is_drawn_from_an_empty_store_without_a_refusal() {
    // Nothing has arrived: every bound field takes what is empty for it, and the scene has to
    // accept every one of those values. None of the document's sample rows may be left showing.
    let mut runtime = open();
    let drawn = runtime
        .frame(&Store::new(), &ManualClock::new(4_500_000), (160, 48))
        .expect("an empty store is drawn, not refused");
    assert!(runtime.faults().is_empty(), "{:?}", runtime.faults());
    let rows = Frame::from_dump(&drawn.to_dump_text())
        .expect("the host's dump is a frame")
        .text();
    for sample in [
        "witness retention first",
        "cargo check",
        "append.rs.orig",
        "implementer",
        "Updated with 6 additions",
        "tidewatch",
        "14:32:11",
        "@rook",
        "line 212",
    ] {
        assert!(
            !rows.iter().any(|row| row.contains(sample)),
            "`{sample}` is the document's sample content and is still drawn"
        );
    }
    // The gate condition, in full: none of the sample world's own words anywhere. The
    // allowance is for words that are also furniture: the ten places stand on every rail,
    // `plan` names a feed's tab and `held` a grade in the key line.
    let sample: Json = serde_json::from_str(SAMPLE).expect("the sample is JSON");
    let pack: Json = serde_json::from_str(PACK_SAMPLE).expect("the pack sample is JSON");
    let mut words = leash_testkit::sample::string_leaves(&sample["queries"]);
    words.extend(leash_testkit::sample::string_leaves(&sample["view"]));
    words.extend(leash_testkit::sample::string_leaves(
        &pack["queries"]["overview"],
    ));
    words.extend(leash_testkit::sample::string_leaves(
        &pack["queries"]["holds"],
    ));
    words.sort();
    words.dedup();
    let furniture = [
        "pack", "agent", "files", "git", "wire", "proof", "rules", "chief", "memory", "strata",
        "plan", "held",
    ];
    for word in words
        .iter()
        .filter(|word| word.chars().count() >= 4 && !furniture.contains(&word.as_str()))
    {
        assert!(
            !rows.iter().any(|row| row.contains(word.as_str())),
            "`{word}` is the sample world's and is drawn from an empty store"
        );
    }
}

#[test]
fn prose_in_a_feed_is_wrapped_to_its_panel_and_never_cut_mid_word() {
    let mut runtime = open();
    let drawn = runtime
        .frame(&sample_world(), &ManualClock::new(4_500_000), (160, 48))
        .expect("the frame is drawn");
    let rows = Frame::from_dump(&drawn.to_dump_text())
        .expect("the host's dump is a frame")
        .text();
    // The mock cut this sentence at the panel's edge ("…across the retr"). It is wrapped at a
    // space now: the line ends on a whole word and the next line begins with the next word.
    let at = rows
        .iter()
        .position(|row| row.contains("Agreed. Keeping the proof across the"))
        .expect("the sentence is drawn");
    let (first, second) = (&rows[at], &rows[at + 1]);
    assert!(
        first.contains("across the   ") || first.contains("across the │"),
        "the first line ends on a whole word: {first}"
    );
    assert!(
        second.contains("  retry  "),
        "the next line carries the next word, whole: {second}"
    );
    assert!(
        !rows
            .iter()
            .any(|row| row.contains("the retr ") || row.contains("the retr│")),
        "a word is cut at the panel's edge"
    );
}
