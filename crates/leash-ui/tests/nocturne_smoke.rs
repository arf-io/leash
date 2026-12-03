//! Integration tests for UI-1 (Nocturne SDK Release pin + smoke test)
//! and UI-2 (retained SceneHost, injected clock, reactive resize, /view/motion,
//! laid-out element geometry, input -> intents, INV-23).

use leash_ui::host::{verify_release_sdk, ManualClock, SceneHost};
use leash_ui::tokens::{GradeToken, KindToken, MotionSetting, CHIEF_SIGIL, HUMAN_SIGIL, SIGILS};
use nocturne::{raw, Glyph, Input, Point};
use std::path::PathBuf;

#[test]
fn ui1_installed_sdk_is_release_and_matches_abi_v2() {
    let prefix = std::env::var_os("NOCTURNE_SDK_PREFIX")
        .expect("NOCTURNE_SDK_PREFIX must be set when running leash-ui tests");
    verify_release_sdk(&PathBuf::from(prefix))
        .expect("installed Nocturne SDK must be a Release build");
    assert_eq!(nocturne::abi_version(), nocturne::ABI_VERSION);
    assert_eq!(nocturne::ABI_VERSION, 2);
}

#[test]
fn ui1_smoke_scene_renders_80x25_and_reads_known_cells() {
    let mut host = SceneHost::new().expect("create SceneHost");
    host.load_document(
        r##"{
            "size": [80, 25],
            "steps": [
                {"op": "panel", "id": "root", "fill": "#0a0d14"},
                {"op": "label", "id": "banner", "parent": "root", "text": "LEASH", "foreground": "#eef2fb"}
            ]
        }"##,
    )
    .expect("load smoke document");

    let clock = ManualClock::new(0);
    let dump = host.step_render(&clock, (80, 25)).expect("render 80x25");
    assert_eq!(dump.columns, 80);
    assert_eq!(dump.rows, 25);
    assert!(dump.row_text(0).starts_with("LEASH"));
    assert_eq!(dump.cell(0, 0).unwrap().glyph, "L");
    assert_eq!(dump.cell(4, 0).unwrap().glyph, "H");
    assert_eq!(dump.cell(0, 0).unwrap().fg.to_hex(), "#eef2fb");
    assert_eq!(dump.cell(0, 0).unwrap().bg.to_hex(), "#0a0d14");
}

#[test]
fn ui4_all_design_token_marks_validate_as_single_cell_nocturne_glyphs() {
    for kind in KindToken::ALL {
        Glyph::new(kind.mark())
            .unwrap_or_else(|| panic!("kind mark {:?} rejected by Nocturne", kind.mark()));
    }
    for sigil in SIGILS {
        Glyph::new(sigil).unwrap_or_else(|| panic!("sigil {sigil:?} rejected by Nocturne"));
    }
    Glyph::new(CHIEF_SIGIL).expect("chief sigil valid");
    Glyph::new(HUMAN_SIGIL).expect("human sigil valid");

    for grade in GradeToken::ALL {
        for ch in grade.mark().chars() {
            let s = ch.to_string();
            Glyph::new(&s).unwrap_or_else(|| panic!("grade scalar {s:?} rejected by Nocturne"));
        }
    }
}

#[test]
fn ui2_resize_writes_view_values_folds_box_and_exposes_element_geometry() {
    let doc = r##"{
        "size": [160, 48],
        "steps": [
            {"op": "define", "path": "/view/columns", "value": 160},
            {"op": "define", "path": "/view/rows", "value": 48},
            {"op": "panel", "id": "screen", "fill": "#0a0d14"},
            {
                "op": "box",
                "id": "main",
                "parent": "screen",
                "kind": "row",
                "items": [
                    {"growColumns": true, "growRows": true},
                    {"columns": {"min": 40, "max": 40, "bounded": true}, "growRows": true}
                ]
            },
            {"op": "label", "id": "primary", "parent": "main", "text": "PRIMARY", "foreground": "#eef2fb"},
            {"op": "label", "id": "secondary", "parent": "main", "text": "FOLDABLE_LENS", "foreground": "#7fe0c0"},
            {
                "op": "style-rule",
                "id": 1,
                "selector": {"op": "box", "id": "main"},
                "style": {
                    "items": [
                        {"growColumns": true, "growRows": true},
                        {"columns": {"min": 0, "max": 0, "bounded": true}, "growRows": true}
                    ]
                },
                "whenExpression": {"lessThan": [{"path": "/view/columns"}, 120]}
            }
        ]
    }"##;

    let mut host = SceneHost::new().expect("create host");
    host.load_document(doc).expect("load reactive document");

    let mut clock = ManualClock::new(100_000);
    // Wide viewport: secondary box is visible and has 40 columns.
    let wide = host.step_render(&clock, (160, 48)).expect("render wide");
    assert_eq!(host.last_view_size(), Some((160, 48)));
    assert!(wide.row_text(0).contains("PRIMARY"));
    assert!(wide.row_text(0).contains("FOLDABLE_LENS"));

    let primary_wide = host
        .element_geometry("primary")
        .expect("query primary")
        .expect("primary geometry present");
    let secondary_wide = host
        .element_geometry("secondary")
        .expect("query secondary")
        .expect("secondary geometry present");
    assert_eq!(primary_wide.bounds.columns, 120);
    assert_eq!(secondary_wide.bounds.columns, 40);
    assert!(!primary_wide.bounds.overlaps(secondary_wide.bounds));

    let all = host.all_element_geometries().expect("query all geometries");
    assert!(all.iter().any(|g| g.id == "primary" && g.op == "label"));
    assert!(all.iter().any(|g| g.id == "secondary" && g.op == "label"));
    assert!(host
        .element_geometry("does-not-exist")
        .expect("missing id")
        .is_none());

    // Compact viewport: resize writes /view/columns=84 and folds the secondary box away.
    clock.advance_by(16_000);
    let compact = host.step_render(&clock, (84, 26)).expect("render compact");
    assert_eq!(host.last_view_size(), Some((84, 26)));
    assert!(compact.row_text(0).contains("PRIMARY"));
    assert!(!compact.row_text(0).contains("FOLDABLE_LENS"));

    let secondary_compact = host
        .element_geometry("secondary")
        .expect("query compact secondary")
        .expect("secondary geometry present");
    assert_eq!(secondary_compact.bounds.columns, 0);

    // Expanding back restores the secondary box on the same live scene.
    clock.advance_by(16_000);
    let wide_again = host
        .step_render(&clock, (160, 48))
        .expect("render wide again");
    assert!(wide_again.row_text(0).contains("FOLDABLE_LENS"));
}

#[test]
fn ui2_motion_value_is_written_and_still_renders_settled_at_t0() {
    let doc = r##"{
        "size": [120, 36],
        "steps": [
            {"op": "define", "path": "/view/columns", "value": 120},
            {"op": "define", "path": "/view/rows", "value": 36},
            {"op": "define", "path": "/view/motion", "value": "full"},
            {"op": "panel", "id": "screen", "fill": "#0a0d14"},
            {
                "op": "text-effect",
                "id": "title",
                "parent": "screen",
                "text": "L E A S H",
                "foreground": "#eef2fb",
                "layout": {"wrap": "none"},
                "effect": {
                    "visibility": "reveal",
                    "durationUs": 600000,
                    "schedule": {"staggerUs": 30000},
                    "opacityEasing": "smooth",
                    "glyphs": {"kind": "scramble", "alphabet": ["░", "▒", "·", "•"], "intervalUs": 55000},
                    "seed": 7
                },
                "startUs": 0,
                "frameUs": 33000,
                "doneUs": 2400000,
                "preferred": {"columns": 9, "rows": 1}
            }
        ]
    }"##;

    let render_at = |motion: MotionSetting, t_us: u64| -> (String, serde_json::Value) {
        let mut host = SceneHost::new().expect("create host");
        host.set_motion(motion);
        host.load_document(doc).expect("load doc");
        let mut clock = ManualClock::new(0);
        if t_us > 0 {
            let _ = host.step_render(&clock, (120, 36)).expect("frame 0");
            clock.advance_by(t_us);
        }
        let dump = host
            .step_render(&clock, (120, 36))
            .expect("frame t")
            .to_dump_text();
        let info = host.info().expect("scene info");
        (dump, info)
    };

    // INV-23: identical state and time produce identical cell dumps, mid-arrival and settled.
    let (mid_a, _) = render_at(MotionSetting::Full, 350_000);
    let (mid_b, _) = render_at(MotionSetting::Full, 350_000);
    assert_eq!(mid_a, mid_b);

    let (settled_a, _) = render_at(MotionSetting::Full, 3_000_000);
    let (settled_b, _) = render_at(MotionSetting::Full, 3_000_000);
    assert_eq!(settled_a, settled_b);

    // Reduced writes /view/motion="reduced" while keeping arrivals active (NT_MOTION_FULL).
    let (_, reduced_info) = render_at(MotionSetting::Reduced, 350_000);
    assert_eq!(reduced_info["values"]["/view/motion"], "reduced");

    // Still uses NT_MOTION_REDUCED and draws the arriving text settled immediately at t=0.
    let (still_t0, still_info) = render_at(MotionSetting::Still, 0);
    assert_eq!(still_info["values"]["/view/motion"], "still");
    assert_eq!(still_t0, settled_a);
}

#[test]
fn ui2_input_dispatch_raises_and_drains_scene_intents() {
    let doc = r##"{
        "size": [80, 25],
        "steps": [
            {"op": "panel", "id": "screen", "fill": "#0a0d14"},
            {
                "op": "box",
                "id": "layout",
                "parent": "screen",
                "kind": "column",
                "items": [{"rows": {"min": 1, "max": 1, "bounded": true}, "growColumns": true}]
            },
            {"op": "button", "id": "approve-btn", "parent": "layout", "label": "Approve"}
        ]
    }"##;

    let mut host = SceneHost::new().expect("create host");
    host.load_document(doc).expect("load button document");

    let mut clock = ManualClock::new(0);
    let first = host.step_render(&clock, (80, 25)).expect("initial render");
    assert!(first.row_text(0).contains("Approve"));

    // Click inside the button at (1, 0): press then release triggers an activation intent.
    clock.advance_by(10_000);
    let down = Input::PointerDown(raw::NtPointerInput {
        id: 1,
        position: Point { x: 1, y: 0 },
        button: raw::NT_BUTTON_PRIMARY,
        pressed: raw::NT_BUTTON_PRIMARY,
        has_position: true,
        modifiers: 0,
    });
    let _ = host.dispatch(&clock, down, true).expect("pointer down");

    clock.advance_by(10_000);
    let up = Input::PointerUp(raw::NtPointerInput {
        id: 1,
        position: Point { x: 1, y: 0 },
        button: raw::NT_BUTTON_PRIMARY,
        pressed: 0,
        has_position: true,
        modifiers: 0,
    });
    let outcome = host.dispatch(&clock, up, true).expect("pointer up");
    assert!(
        outcome
            .intents
            .iter()
            .any(|intent| intent.event == "/element/approve-btn/activated"),
        "expected /element/approve-btn/activated intent, got {:?}",
        outcome.intents
    );

    // Drained intents are acknowledged and must not appear again.
    let after = host.drain_intents().expect("drain after ack");
    assert!(after.is_empty());
}

#[test]
fn ui2_pack_registration_expand_and_place_render_correctly() {
    let pack = r##"{
        "format": "nocturne.pack.v1",
        "name": "leash-smoke",
        "title": "Leash smoke pack",
        "version": "1.0.0",
        "description": "Minimal component pack for repeat-by-slot verification.",
        "components": [
            {
                "name": "lane-slot",
                "title": "Lane slot",
                "description": "One lane label.",
                "size": [40, 1],
                "params": {
                    "who": {"default": "rook", "help": "Agent name."}
                },
                "commands": [
                    {
                        "op": "label",
                        "id": "$id",
                        "text": "$(who)",
                        "foreground": "#6ed5ab"
                    }
                ]
            }
        ]
    }"##;

    let doc = r##"{
        "size": [80, 25],
        "steps": [
            {"op": "panel", "id": "screen", "fill": "#0a0d14"},
            {
                "op": "box",
                "id": "lanes",
                "parent": "screen",
                "kind": "column",
                "item": {"rows": {"min": 1, "max": 1, "bounded": true}, "growColumns": true}
            },
            {
                "op": "place",
                "pack": "leash-smoke",
                "component": "lane-slot",
                "id": "lane-0",
                "parent": "lanes",
                "params": {"who": "vesper"}
            }
        ]
    }"##;

    let mut host = SceneHost::new().expect("create host");
    host.load_document_with_packs(doc, &[pack])
        .expect("load document with pack");

    let expanded = host
        .expand_pack(
            r##"{"pack":"leash-smoke","component":"lane-slot","id":"lane-1","parent":"lanes","params":{"who":"kepler"}}"##,
        )
        .expect("expand pack");
    let expanded_json: serde_json::Value =
        serde_json::from_str(&expanded).expect("valid expanded JSON");
    assert_eq!(expanded_json["root"], "lane-1");
    assert_eq!(expanded_json["commands"][0]["text"], "kepler");

    let dump = host
        .step_render(&ManualClock::new(0), (80, 25))
        .expect("render pack document");
    assert!(dump.row_text(0).starts_with("vesper"));
    let lane_geom = host
        .element_geometry("lane-0")
        .expect("query lane-0")
        .expect("lane-0 geometry present");
    assert_eq!(lane_geom.bounds.rows, 1);
    assert!(lane_geom.bounds.columns >= 6);
}

#[test]
fn ui2_mock_pack_scene_renders_and_folds_on_resize() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let pack_scene_path = manifest_dir
        .join("..")
        .join("..")
        .join("design")
        .join("mock")
        .join("scenes")
        .join("01-pack.json");
    let doc = std::fs::read_to_string(&pack_scene_path).expect("read mock 01-pack.json");

    let mut host = SceneHost::new().expect("create host");
    host.load_document(&doc).expect("load mock 01-pack.json");

    let mut clock = ManualClock::new(0);
    let _ = host.step_render(&clock, (160, 48)).expect("render t=0");
    clock.advance_by(4_500_000);
    let wide = host
        .step_render(&clock, (160, 48))
        .expect("render mock pack at 160x48");
    let all_text: String = (0..wide.rows)
        .map(|y| wide.row_text(y))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all_text.contains("L E A S H"));
    assert!(all_text.contains("tidewatch"));
    assert!(all_text.contains("rook"));
    assert!(all_text.contains("vesper"));
    assert!(all_text.contains("LENS"));

    let lens_wide = host
        .element_geometry("lens")
        .expect("query lens wide")
        .expect("lens exists");
    assert!(lens_wide.bounds.columns > 0);

    // Resize the same live scene down to 84x26: lens folds away, hold strip stays visible.
    clock.advance_by(16_000);
    let _compact = host
        .step_render(&clock, (84, 26))
        .expect("render mock pack at 84x26");
    let lens_compact = host
        .element_geometry("lens")
        .expect("query lens compact")
        .expect("lens exists");
    let hold_compact = host
        .element_geometry("hold")
        .expect("query hold compact")
        .expect("hold exists");
    assert_eq!(lens_compact.bounds.columns, 0);
    assert!(hold_compact.bounds.rows > 0);
}
