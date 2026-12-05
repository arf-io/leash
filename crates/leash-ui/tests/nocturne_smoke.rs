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

#[test]
fn ui2_frame_dump_matches_scene_json_reference_byte_for_byte() {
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
    let dump = host
        .step_render(&clock, (160, 48))
        .expect("render mock pack settled")
        .to_dump_text();

    assert_eq!(dump.lines().count(), 160 * 48);
    // Expected SHA-256 produced by Nocturne-v2.0.0 `scene_json design/mock/scenes/01-pack.json --time 4500 --dump`.
    const EXPECTED_SHA256: &str =
        "1f3995e5abfaaefc9182dcc518cec64c850d235fd1c677fcb156802b5c2c7637";
    assert_eq!(
        sha256_hex(dump.as_bytes()),
        EXPECTED_SHA256,
        "FrameDump::to_dump_text() must equal Nocturne scene_json --dump byte for byte"
    );
}

#[test]
fn ui2_combining_grapheme_dumps_replacement_scalar_matching_scene_json() {
    let mut host = SceneHost::new().expect("create host");
    host.load_document(
        r##"[
            {"op": "panel", "id": "root", "fill": "#0a0d14"},
            {"op": "label", "id": "accent", "parent": "root", "text": "e\u0301", "foreground": "#eef2fb"}
        ]"##,
    )
    .expect("load combining grapheme document");
    let dump = host
        .step_render(&ManualClock::new(0), (80, 25))
        .expect("render");
    let first_line = dump.to_dump_text().lines().next().unwrap().to_owned();
    assert!(
        first_line.starts_with("0\t0\t65533\t"),
        "expected scalar 65533 for combining grapheme e+U+0301, got {first_line}"
    );
}

#[test]
fn ui2_apply_commands_tracks_later_view_value_definitions() {
    let mut host = SceneHost::new().expect("create host");
    host.load_document(r##"[{"op": "panel", "id": "root", "fill": "#0a0d14"}]"##)
        .expect("load minimal doc");
    let mut clock = ManualClock::new(0);
    let _ = host.step_render(&clock, (80, 25)).expect("first render");

    host.apply_commands(
        r##"[
            {"op": "define", "path": "/view/columns", "value": 160},
            {"op": "define", "path": "/view/rows", "value": 48},
            {"op": "define", "path": "/view/motion", "value": "full"}
        ]"##,
    )
    .expect("define view values via apply_commands");
    host.set_motion(MotionSetting::Reduced);
    clock.advance_by(16_000);
    let _ = host.step_render(&clock, (96, 30)).expect("second render");

    let info = host.info().expect("scene info");
    assert_eq!(info["values"]["/view/columns"], 96);
    assert_eq!(info["values"]["/view/rows"], 30);
    assert_eq!(info["values"]["/view/motion"], "reduced");
}

#[test]
fn ui1_install_script_refuses_non_empty_unrelated_directory_without_deleting_it() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let script = manifest_dir
        .join("..")
        .join("..")
        .join("scripts")
        .join("nocturne-sdk.sh");
    let base = std::env::var_os("LEASH_BUILD_ROOT")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = base.join(format!("leash-sdk-guard-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sentinel = dir.join("unrelated.txt");
    std::fs::write(&sentinel, b"do not delete\n").unwrap();

    let out = std::process::Command::new(&script)
        .arg("install")
        .arg(&dir)
        .output()
        .expect("run nocturne-sdk.sh");
    assert!(
        !out.status.success(),
        "install must refuse non-empty unrelated directory"
    );
    assert_eq!(
        std::fs::read(&sentinel).expect("sentinel file must remain intact"),
        b"do not delete\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ui1_install_script_preserves_unrelated_files_in_shared_sdk_prefix() {
    use std::os::unix::fs::PermissionsExt;

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let script = manifest_dir
        .join("..")
        .join("..")
        .join("scripts")
        .join("nocturne-sdk.sh");
    let base = std::env::var_os("LEASH_BUILD_ROOT")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = base.join(format!("leash-sdk-shared-{}-{nanos}", std::process::id()));
    let prefix = root.join("prefix");
    let work = root.join("work");
    let stub_bin = root.join("bin");
    std::fs::create_dir_all(prefix.join("share").join("nocturne")).unwrap();
    std::fs::create_dir_all(prefix.join("bin")).unwrap();
    std::fs::create_dir_all(&stub_bin).unwrap();

    // Seed a prior SDK stamp with an older commit plus unrelated files in the same prefix.
    std::fs::write(
        prefix.join("share").join("nocturne").join("pinned-commit"),
        b"0000000000000000000000000000000000000000\n",
    )
    .unwrap();
    let other_share = prefix.join("share").join("someone-elses-file.txt");
    let other_bin = prefix.join("bin").join("other-program");
    std::fs::write(&other_share, b"keep share\n").unwrap();
    std::fs::write(&other_bin, b"keep bin\n").unwrap();

    // Stub git and cmake so the test runs offline and populates the stage prefix.
    let fake_git = stub_bin.join("git");
    std::fs::write(&fake_git, "#!/usr/bin/env bash\nexit 0\n").unwrap();
    std::fs::set_permissions(&fake_git, std::fs::Permissions::from_mode(0o755)).unwrap();

    let fake_cmake = stub_bin.join("cmake");
    std::fs::write(
        &fake_cmake,
        r#"#!/usr/bin/env bash
set -euo pipefail
prefix=""
for arg in "$@"; do
    case "$arg" in
        -DCMAKE_INSTALL_PREFIX=*) prefix="${arg#-DCMAKE_INSTALL_PREFIX=}" ;;
    esac
done
if [[ -n "$prefix" ]]; then
    mkdir -p "$prefix/lib/cmake/Nocturne" "$prefix/include/nocturne"
    : > "$prefix/lib/cmake/Nocturne/NocturneTargets-release.cmake"
    for lib in libnocturne.a libnocturne_posix_host.a libnocturne_graph.a libnocturne_spatial.a libnocturne_simulation.a; do
        : > "$prefix/lib/$lib"
    done
    for hdr in scene.h posix_host.h scene_graph.h scene_spatial.h scene_simulation.h; do
        : > "$prefix/include/nocturne/$hdr"
    done
fi
"#,
    )
    .unwrap();
    std::fs::set_permissions(&fake_cmake, std::fs::Permissions::from_mode(0o755)).unwrap();

    let current_path = std::env::var("PATH").unwrap_or_default();
    let out = std::process::Command::new(&script)
        .arg("install")
        .arg(&prefix)
        .arg(&work)
        .env("PATH", format!("{}:{current_path}", stub_bin.display()))
        .output()
        .expect("run nocturne-sdk.sh with stubbed tools");
    assert!(
        out.status.success(),
        "expected shared-prefix upgrade to succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        std::fs::read(&other_share).expect("unrelated share file must survive"),
        b"keep share\n"
    );
    assert_eq!(
        std::fs::read(&other_bin).expect("unrelated bin file must survive"),
        b"keep bin\n"
    );

    let _ = std::fs::remove_dir_all(&root);
}

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(out, "{word:08x}");
    }
    out
}

#[test]
fn ui2_text_cells_agree_with_the_scenes_own_layout() {
    // The formatters measure text as the scene lays it out: a glyph placed after three
    // wide ones lands exactly where the measure says it will. If the two ever disagree,
    // a fitted column drifts at the first wide glyph in real data.
    let mut host = SceneHost::new().expect("create SceneHost");
    host.load_document(
        r##"{
            "size": [80, 25],
            "steps": [
                {"op": "panel", "id": "root", "fill": "#0a0d14"},
                {"op": "label", "id": "wide", "parent": "root", "text": "日本語x", "foreground": "#eef2fb"}
            ]
        }"##,
    )
    .expect("load wide-glyph document");
    let clock = ManualClock::new(0);
    let dump = host.step_render(&clock, (80, 25)).expect("render 80x25");
    let x_at = (0..20u16)
        .find(|x| dump.cell(*x, 0).map(|cell| cell.glyph.as_str()) == Some("x"))
        .expect("the trailing glyph is drawn");
    assert_eq!(
        usize::from(x_at),
        leash_ui::host::text_cells("日本語"),
        "the scene and the measure disagree about three ideographs"
    );
}
