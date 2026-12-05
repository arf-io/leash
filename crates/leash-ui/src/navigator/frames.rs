use super::{sample_page, Navigator, Position, Target};
use crate::host::{ManualClock, SceneHost};
use crate::store::{Change, Store};
use crate::strata::{self, Strata};
use crate::tokens::MotionSetting;
use leash_model::Plane;
use leash_testkit::cells::Frame;
use leash_testkit::golden::{GoldenKey, Goldens, Motion, SIZES};
use serde_json::Value;
use std::path::PathBuf;

const SAMPLE: &str = include_str!("../../../leash-testkit/sample/tidewatch/agent.json");
const GRAPH: &str = include_str!("../../../../screens/graph/graph.scene.json");
const STRATA: &str = include_str!("../../../../screens/strata/strata.scene.json");

fn check_host(
    place: &str,
    name: &str,
    scene: &str,
    expected: &str,
    commands: impl Fn((u16, u16)) -> Value,
) {
    let candidates = std::env::var_os("LEASH_GOLDEN_CANDIDATES").map(PathBuf::from);
    let screens = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../screens");
    let scratch = std::env::temp_dir().join("leash-graph-golden-evidence");
    let goldens = Goldens::new(candidates.as_ref().unwrap_or(&screens), scratch);
    for size in SIZES {
        for motion in [Motion::Full, Motion::Still] {
            let mut host = SceneHost::new().unwrap();
            host.load_document(scene).unwrap();
            if motion == Motion::Still {
                host.set_motion(MotionSetting::Still);
            }
            host.apply_commands(&commands(size).to_string()).unwrap();
            let drawn = host.step_render(&ManualClock::new(0), size).unwrap();
            let frame = Frame::from_dump(&drawn.to_dump_text()).unwrap();
            let key = GoldenKey::new(place, name, "tidewatch", size, 0, motion).unwrap();
            assert!(
                frame.text().iter().any(|line| line.contains(expected)),
                "{key} is missing {expected}"
            );
            if candidates.is_some() {
                goldens.accept(&key, &frame).unwrap();
            } else {
                goldens.check(&key, &frame).unwrap();
            }
        }
    }
}

#[test]
fn graph_pages_draw_the_selected_sample_at_every_gate_size() {
    let sample = serde_json::from_str(SAMPLE).unwrap();
    for (name, target, text) in [
        ("lens", Target::Lens("rc_h04".into()), "File effects"),
        ("proof", Target::Proof("rc_h04".into()), "rc_h04"),
        (
            "file-story",
            Target::File("append.rs".into()),
            "fs.observation",
        ),
        ("git", Target::Git, "git"),
        ("search", Target::Search("witness".into()), "witness"),
        (
            "feed",
            Target::Feed {
                session: None,
                plane: Plane::Hands,
                kind: None,
                summary: true,
            },
            "tool.call",
        ),
    ] {
        check_host("graph", name, GRAPH, text, |size| {
            let mut navigator = Navigator::new(None, None);
            navigator.trail.push(Position {
                target: target.clone(),
                selected: 0,
                anchor: None,
            });
            navigator.page = sample_page(Some(&sample), &target);
            navigator.commands(size, true).unwrap()
        });
    }
}

#[test]
fn strata_draws_the_sample_at_every_gate_size() {
    let doc: Value = serde_json::from_str(STRATA).unwrap();
    let template = doc["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["id"] == "strata")
        .unwrap();
    let mut store = Store::new();
    store
        .apply(&[Change::Single {
            name: "strata".into(),
            value: strata::sample(SAMPLE).unwrap(),
        }])
        .unwrap();
    check_host("strata", "strata", STRATA, "Strata", |size| {
        Strata::default()
            .commands(&store, template, size, 0, true)
            .unwrap()
    });
}
