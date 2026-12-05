//! UI-12: Motion settings (Full, Reduced, Still) and INV-24 on the linear text form.
//!
//! Verifies:
//! 1. The linear text form is built purely from `(BindMap, Store, Formatters)` (not from
//!    rendered cells), is identical across motion settings, and represents `NotRecorded`
//!    surfaces explicitly.
//! 2. On both Pack and Agent screens, `MotionSetting::Still` settles from `t = 0` (`t = 0`
//!    equals `t = 4.5s`) and conveys the same information as `MotionSetting::Full` settled
//!    and `MotionSetting::Reduced` (INV-24).
//! 3. Falsifiable INV-24 meta-test: a screen that hides information under `/view/motion ==
//!    "still"` fails the INV-24 check and names the missing text.

use std::sync::Arc;

use leash_ui::bind::engine::NOT_RECORDED;
use leash_ui::bind::load::Screen;
use leash_ui::format;
use leash_ui::host::{FrameDump, ManualClock};
use leash_ui::linear::LinearScreen;
use leash_ui::runtime::Runtime;
use leash_ui::store::{Change, SortKey, Store, Value};
use leash_ui::tokens::MotionSetting;
use serde_json::Value as Json;

const PACK_SCENE: &str = include_str!("../../../screens/pack/pack.scene.json");
const PACK_PACK: &str = include_str!("../../../screens/pack/pack.pack.json");
const PACK_MAP: &str = include_str!("../../../screens/pack/pack.bind.toml");
const PACK_SAMPLE: &str = include_str!("../../leash-testkit/sample/tidewatch/pack.json");

const AGENT_SCENE: &str = include_str!("../../../screens/agent/agent.scene.json");
const AGENT_PACK: &str = include_str!("../../../screens/agent/agent.pack.json");
const AGENT_MAP: &str = include_str!("../../../screens/agent/agent.bind.toml");
const AGENT_SAMPLE: &str = include_str!("../../leash-testkit/sample/tidewatch/agent.json");

fn name(text: &str) -> Arc<str> {
    Arc::from(text)
}

fn pack_sample_world() -> Store {
    let sample: Json = serde_json::from_str(PACK_SAMPLE).expect("pack sample is JSON");
    let queries = &sample["queries"];
    let lanes = &queries["lanes"];
    let rows = lanes["rows"]
        .as_array()
        .expect("lanes rows")
        .iter()
        .map(|row| {
            (
                name(row["key"].as_str().unwrap()),
                SortKey::new(row["sort"].as_str().unwrap().as_bytes()),
                Value::from_json(&row["row"]),
            )
        })
        .collect();
    let single = |variable: &str, value: &Json| Change::Single {
        name: name(variable),
        value: Value::from_json(value),
    };
    let mut store = Store::new();
    store
        .apply(&[
            single("overview", &queries["overview"]["single"]),
            Change::Snapshot {
                name: name("lanes"),
                rows,
                total: lanes["total"].as_u64().unwrap(),
                before: lanes["before"].as_u64().unwrap(),
            },
            single("$selected", &sample["view"]["selected"]),
            single("$cursor_bucket", &sample["view"]["cursor_bucket"]),
            single("$score_first_bucket", &lanes["score"]["first_bucket"]),
            single("$score_buckets", &lanes["score"]["buckets"]),
            single("$score_bucket_s", &lanes["score"]["bucket_s"]),
        ])
        .expect("pack sample delta");
    store
}

fn agent_sample_world() -> Store {
    let sample: Json = serde_json::from_str(AGENT_SAMPLE).expect("agent sample is JSON");
    let pack: Json = serde_json::from_str(PACK_SAMPLE).expect("pack sample is JSON");
    let mut delta = vec![Change::Single {
        name: name("overview"),
        value: Value::from_json(&pack["queries"]["overview"]["single"]),
    }];
    for (query, result) in sample["queries"].as_object().unwrap() {
        if let Some(single) = result.get("single") {
            delta.push(Change::Single {
                name: name(query),
                value: Value::from_json(single),
            });
            continue;
        }
        let rows = result["rows"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(position, row)| {
                (
                    name(row["key"].as_str().unwrap()),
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
    for (variable, value) in sample["view"].as_object().unwrap() {
        delta.push(Change::Single {
            name: name(&format!("${variable}")),
            value: Value::from_json(value),
        });
    }
    let mut store = Store::new();
    store.apply(&delta).expect("agent sample delta");
    store
}

/// Extract rendered plain text (row by row) from a `FrameDump` for INV-24 verification.
fn frame_plain_text(frame: &FrameDump) -> String {
    let mut out = String::new();
    let cols = frame.columns as usize;
    for row in 0..frame.rows as usize {
        for col in 0..cols {
            let cell = &frame.cells[row * cols + col];
            if cell.glyph.is_empty() {
                out.push(' ');
            } else {
                out.push_str(&cell.glyph);
            }
        }
        out.push('\n');
    }
    out
}

/// Check INV-24: every required text line present in the Full settled frame (and produced by
/// the linear screen) must also be present in the Still frame at `t = 0`.
fn check_inv24(
    linear: &LinearScreen,
    full_settled: &FrameDump,
    still_t0: &FrameDump,
) -> Result<(), Vec<String>> {
    let full_text = frame_plain_text(full_settled);
    let still_text = frame_plain_text(still_t0);
    let mut missing = Vec::new();
    for line in linear.scalar_text_lines() {
        // Check every informative scalar line that is visible in the settled Full frame.
        if full_text.contains(&line) && !still_text.contains(&line) {
            missing.push(line);
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(missing)
    }
}

fn render_screen(
    scene: &str,
    pack: Option<&str>,
    map: &str,
    store: &Store,
    size: (u16, u16),
    motion: MotionSetting,
    time_us: u64,
) -> FrameDump {
    let screen = Screen::load(scene, pack, map, &format::all()).expect("screen loads");
    let mut runtime = Runtime::open(screen, format::all()).expect("runtime opens");
    runtime.host().set_motion(motion);
    let clock = ManualClock::new(time_us);
    let frame = runtime.frame(store, &clock, size).expect("frame draws");
    assert!(
        runtime.faults().is_empty(),
        "unexpected faults: {:?}",
        runtime.faults()
    );
    frame
}

#[test]
fn pack_linear_form_comes_from_store_and_conveys_summary_and_agents() {
    let screen = Screen::load(PACK_SCENE, Some(PACK_PACK), PACK_MAP, &format::all()).unwrap();
    let store = pack_sample_world();
    let linear = LinearScreen::from_store(&screen.map, &store, &format::all(), 80).unwrap();
    let text = linear.to_text();

    assert!(text.contains("7 agents"), "missing agent count:\n{text}");
    assert!(text.contains("$35.07"), "missing spend:\n{text}");
    for agent in [
        "marlowe", "rook", "vesper", "kepler", "juno", "moss", "wren",
    ] {
        assert!(text.contains(agent), "missing agent {agent} in:\n{text}");
    }
}

#[test]
fn agent_linear_form_conveys_header_feeds_and_explicit_not_recorded_surfaces() {
    let screen = Screen::load(AGENT_SCENE, Some(AGENT_PACK), AGENT_MAP, &format::all()).unwrap();
    let mut store = agent_sample_world();
    let linear = LinearScreen::from_store(&screen.map, &store, &format::all(), 60).unwrap();
    let text = linear.to_text();

    assert!(text.contains("rook"), "missing agent name:\n{text}");
    assert!(text.contains("mind-list"), "missing mind feed:\n{text}");
    assert!(text.contains("hands-list"), "missing hands feed:\n{text}");
    assert!(text.contains("world-list"), "missing world feed:\n{text}");

    // Mark terminal and linked as NotRecorded (as M0 daemon reports) -> explicit in linear form.
    store
        .apply(&[
            Change::NotRecorded {
                name: name("terminal"),
                surface: name("terminal"),
            },
            Change::NotRecorded {
                name: name("linked"),
                surface: name("linked"),
            },
        ])
        .unwrap();
    let linear_m0 = LinearScreen::from_store(&screen.map, &store, &format::all(), 60).unwrap();
    let text_m0 = linear_m0.to_text();
    assert!(
        text_m0.contains(&format!("term-lines: {NOT_RECORDED} (terminal)")),
        "expected explicit not recorded for terminal:\n{text_m0}"
    );
    assert!(
        text_m0.contains(&format!("links-lines: {NOT_RECORDED} (linked)")),
        "expected explicit not recorded for linked:\n{text_m0}"
    );
}

#[test]
fn inv24_pack_still_at_t0_conveys_same_information_as_full_and_reduced() {
    let screen = Screen::load(PACK_SCENE, Some(PACK_PACK), PACK_MAP, &format::all()).unwrap();
    let store = pack_sample_world();
    let linear = LinearScreen::from_store(&screen.map, &store, &format::all(), 80).unwrap();

    let full_settled = render_screen(
        PACK_SCENE,
        Some(PACK_PACK),
        PACK_MAP,
        &store,
        (160, 48),
        MotionSetting::Full,
        4_500_000,
    );
    let reduced_settled = render_screen(
        PACK_SCENE,
        Some(PACK_PACK),
        PACK_MAP,
        &store,
        (160, 48),
        MotionSetting::Reduced,
        4_500_000,
    );
    let still_t0 = render_screen(
        PACK_SCENE,
        Some(PACK_PACK),
        PACK_MAP,
        &store,
        (160, 48),
        MotionSetting::Still,
        0,
    );
    let still_later = render_screen(
        PACK_SCENE,
        Some(PACK_PACK),
        PACK_MAP,
        &store,
        (160, 48),
        MotionSetting::Still,
        4_500_000,
    );

    // Still renders settled from t = 0: text cells do not wait for reveal animations.
    assert_eq!(
        frame_plain_text(&still_t0),
        frame_plain_text(&still_later),
        "Pack Still text changed between t=0 and t=4.5s"
    );
    assert_eq!(
        check_inv24(&linear, &full_settled, &still_t0),
        Ok(()),
        "Pack Still @ t=0 missed information shown in Full settled"
    );
    assert_eq!(
        check_inv24(&linear, &full_settled, &reduced_settled),
        Ok(()),
        "Pack Reduced missed information shown in Full settled"
    );

    // Every visible agent name in Full settled is also visible in Still @ t=0.
    let full_text = frame_plain_text(&full_settled);
    let still_text = frame_plain_text(&still_t0);
    for agent in [
        "marlowe", "rook", "vesper", "kepler", "juno", "moss", "wren",
    ] {
        if full_text.contains(agent) {
            assert!(
                still_text.contains(agent),
                "agent `{agent}` shown in Full settled but missing in Still @ t=0"
            );
        }
    }
}

#[test]
fn inv24_agent_still_at_t0_conveys_same_information_as_full_and_reduced() {
    let screen = Screen::load(AGENT_SCENE, Some(AGENT_PACK), AGENT_MAP, &format::all()).unwrap();
    let store = agent_sample_world();
    let linear = LinearScreen::from_store(&screen.map, &store, &format::all(), 60).unwrap();

    let full_settled = render_screen(
        AGENT_SCENE,
        Some(AGENT_PACK),
        AGENT_MAP,
        &store,
        (160, 48),
        MotionSetting::Full,
        4_500_000,
    );
    let reduced_settled = render_screen(
        AGENT_SCENE,
        Some(AGENT_PACK),
        AGENT_MAP,
        &store,
        (160, 48),
        MotionSetting::Reduced,
        4_500_000,
    );
    let still_t0 = render_screen(
        AGENT_SCENE,
        Some(AGENT_PACK),
        AGENT_MAP,
        &store,
        (160, 48),
        MotionSetting::Still,
        0,
    );
    let still_later = render_screen(
        AGENT_SCENE,
        Some(AGENT_PACK),
        AGENT_MAP,
        &store,
        (160, 48),
        MotionSetting::Still,
        4_500_000,
    );

    assert_eq!(
        frame_plain_text(&still_t0),
        frame_plain_text(&still_later),
        "Agent Still text changed between t=0 and t=4.5s"
    );
    assert_eq!(
        check_inv24(&linear, &full_settled, &still_t0),
        Ok(()),
        "Agent Still @ t=0 missed information shown in Full settled"
    );
    assert_eq!(
        check_inv24(&linear, &full_settled, &reduced_settled),
        Ok(()),
        "Agent Reduced missed information shown in Full settled"
    );
}

#[test]
fn inv24_meta_test_catches_information_hidden_under_still_motion() {
    let broken_scene = r##"{
        "size": [80, 10],
        "steps": [
            {"op": "define", "path": "/view/columns", "value": 80},
            {"op": "define", "path": "/view/rows", "value": 10},
            {"op": "define", "path": "/view/motion", "value": "full"},
            {"op": "panel", "id": "screen", "fill": "#0a0d14"},
            {"op": "box", "id": "page", "parent": "screen", "kind": "column", "items": [
                {"rows": {"min": 1, "max": 1, "bounded": true}, "growColumns": true},
                {"rows": {"min": 1, "max": 1, "bounded": true}, "growColumns": true}
            ]},
            {"op": "text-effect", "id": "title", "parent": "page", "text": "SAMPLE", "foreground": "#eef2fb"},
            {"op": "text-effect", "id": "status", "parent": "page", "text": "SAMPLE", "foreground": "#7fe0c0"},
            {"op": "style-rule", "id": 1, "selector": {"op": "box", "id": "page"},
             "whenExpression": {"equal": [{"path": "/view/motion"}, "still"]},
             "style": {"items": [
                {"rows": {"min": 1, "max": 1, "bounded": true}, "growColumns": true},
                {"rows": {"min": 0, "max": 0, "bounded": true}, "growColumns": true}
             ]}}
        ]
    }"##;
    let map = r#"
[query.info]
ask = "PackOverview"

[[bind]]
element = "title"
field = "text"
from = "info.title | text"

[[bind]]
element = "status"
field = "text"
from = "info.status | text"
"#;
    let mut store = Store::new();
    store
        .apply(&[Change::Single {
            name: name("info"),
            value: Value::record([
                ("title", Value::text("TIDEWATCH")),
                ("status", Value::text("HOLD ACTIVE")),
            ]),
        }])
        .unwrap();

    let screen = Screen::load(broken_scene, None, map, &format::all()).unwrap();
    let linear = LinearScreen::from_store(&screen.map, &store, &format::all(), 80).unwrap();
    let full = render_screen(
        broken_scene,
        None,
        map,
        &store,
        (80, 10),
        MotionSetting::Full,
        1_000_000,
    );
    let still = render_screen(
        broken_scene,
        None,
        map,
        &store,
        (80, 10),
        MotionSetting::Still,
        0,
    );

    let err = check_inv24(&linear, &full, &still)
        .expect_err("broken Still rule hiding status must fail INV-24");
    assert_eq!(err, vec!["HOLD ACTIVE".to_owned()]);
}
