//! INV-22: every screen lays out without overlap or loss of the selected object from
//! 80 x 25 to 240 x 70 (m0-17). The sweep walks both screens across the size classes and
//! their boundaries, drawing each from the sample world, and holds four things at every
//! size: the frame settles without a fault; no text-bearing element's visible area leaves
//! the screen; no two text-bearing elements fight for the same cells; and the selected
//! object and the Hold strip (which never folds) are on screen.

use std::sync::Arc;

use leash_ui::bind::load::Screen;
use leash_ui::format;
use leash_ui::host::{ElementGeometry, ManualClock};
use leash_ui::runtime::Runtime;
use leash_ui::store::{Change, SortKey, Store, Value};
use serde_json::Value as Json;

const PACK_SCENE: &str = include_str!("../../../screens/pack/pack.scene.json");
const PACK_PACK: &str = include_str!("../../../screens/pack/pack.pack.json");
const PACK_MAP: &str = include_str!("../../../screens/pack/pack.bind.toml");
const PACK_SAMPLE: &str = include_str!("../../leash-testkit/sample/tidewatch/pack.json");
const AGENT_SCENE: &str = include_str!("../../../screens/agent/agent.scene.json");
const AGENT_PACK: &str = include_str!("../../../screens/agent/agent.pack.json");
const AGENT_MAP: &str = include_str!("../../../screens/agent/agent.bind.toml");
const AGENT_SAMPLE: &str = include_str!("../../leash-testkit/sample/tidewatch/agent.json");

/// The corners of the range, every class boundary on both axes, and the golden sizes.
const SIZES: [(u16, u16); 12] = [
    (80, 25),
    (84, 26),
    (100, 30),
    (119, 35),
    (120, 36),
    (124, 38),
    (149, 45),
    (150, 46),
    (160, 48),
    (200, 56),
    (239, 69),
    (240, 70),
];

fn name(text: &str) -> Arc<str> {
    Arc::from(text)
}

/// A store from a sample file: every query, then the view.
fn world(sample: &str, extra: &[(&str, &Json)]) -> Store {
    let sample: Json = serde_json::from_str(sample).expect("the sample is JSON");
    let single = |variable: &str, value: &Json| Change::Single {
        name: name(variable),
        value: Value::from_json(value),
    };
    let mut delta = Vec::new();
    for (query, result) in sample["queries"]
        .as_object()
        .expect("the sample has queries")
    {
        if let Some(value) = result.get("single") {
            delta.push(single(query, value));
            continue;
        }
        let rows = result["rows"]
            .as_array()
            .expect("a query is one value or rows")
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
        delta.push(single(&format!("${variable}"), value));
    }
    for (variable, value) in extra {
        delta.push(single(variable, value));
    }
    // The Pack sample keeps its Score window beside the lanes; lift it into the view.
    if let Some(score) = sample["queries"]["lanes"].get("score") {
        delta.push(single("$score_first_bucket", &score["first_bucket"]));
        delta.push(single("$score_buckets", &score["buckets"]));
        delta.push(single("$score_bucket_s", &score["bucket_s"]));
    }
    let mut store = Store::new();
    store.apply(&delta).expect("the sample is a sound delta");
    store
}

/// The elements that draw text, placed and visible: the ones that can fight for cells.
fn drawn(geometries: &[ElementGeometry]) -> Vec<&ElementGeometry> {
    geometries
        .iter()
        .filter(|g| {
            matches!(g.op.as_str(), "text-effect" | "label" | "cursor")
                && g.placed
                && g.enabled
                && g.clip.is_non_empty()
        })
        .collect()
}

fn sweep(scene: &str, pack: Option<&str>, map: &str, store: &Store, must_show: &[&str]) {
    let clock = ManualClock::new(4_500_000);
    for (columns, rows) in SIZES {
        let screen = Screen::load(scene, pack, map, &format::all()).expect("the screen loads");
        let mut runtime = Runtime::open(screen, format::all()).expect("the screen opens");
        let drawn_frame = runtime
            .frame(store, &clock, (columns, rows))
            .unwrap_or_else(|error| panic!("{columns}x{rows}: the frame refused: {error}"));
        assert!(
            !runtime.unsettled(),
            "{columns}x{rows}: the screen did not settle"
        );
        assert!(
            runtime.faults().is_empty(),
            "{columns}x{rows}: faults: {:?}",
            runtime.faults()
        );

        // Nothing the operator must see is lost (INV-22's second half).
        let rows_text = leash_testkit::cells::Frame::from_dump(&drawn_frame.to_dump_text())
            .expect("the host's dump is a frame")
            .text();
        for needle in must_show {
            assert!(
                rows_text.iter().any(|row| row.contains(needle)),
                "{columns}x{rows}: `{needle}` is lost from the frame"
            );
        }

        // No visible text leaves the screen, and no two visible texts share a cell.
        let geometries = runtime
            .host()
            .all_element_geometries()
            .unwrap_or_else(|error| panic!("{columns}x{rows}: no geometry: {error}"));
        let texts = drawn(&geometries);
        for element in &texts {
            let clip = element.clip;
            assert!(
                i64::from(clip.x) + i64::from(clip.columns) <= i64::from(columns)
                    && i64::from(clip.y) + i64::from(clip.rows) <= i64::from(rows)
                    && clip.x >= 0
                    && clip.y >= 0,
                "{columns}x{rows}: `{}` is drawn past the screen's edge: {clip:?}",
                element.id
            );
        }
        for (position, a) in texts.iter().enumerate() {
            for b in &texts[position + 1..] {
                assert!(
                    !a.clip.overlaps(b.clip),
                    "{columns}x{rows}: `{}` and `{}` fight for cells: {:?} against {:?}",
                    a.id,
                    b.id,
                    a.clip,
                    b.clip
                );
            }
        }
    }
}

#[test]
fn inv22_the_pack_screen_lays_out_from_80x25_to_240x70() {
    let store = world(PACK_SAMPLE, &[]);
    // The selected lane, and the hold that never folds (m0-27).
    sweep(
        PACK_SCENE,
        Some(PACK_PACK),
        PACK_MAP,
        &store,
        &["rook", "git.no-force-push"],
    );
}

#[test]
fn inv22_the_agent_screen_lays_out_from_80x25_to_240x70() {
    let store = world(AGENT_SAMPLE, &[]);
    // The agent the screen is about; its live session in the strip.
    sweep(AGENT_SCENE, Some(AGENT_PACK), AGENT_MAP, &store, &["rook"]);
}
