//! T0.5: the Pack screen, drawn by leash-ui from the sample world through the binding engine
//! and the Nocturne host, held against its golden frames.
//!
//! The goldens at 124 x 38 and 160 x 48 are the mock's own frames, so passing here means the
//! product draws the mock cell for cell. The store is filled from the sample world as the
//! Pack screen's queries return it (leash-testkit's `sample/tidewatch/pack.json`).
//!
//! What is drawn from the store today: the lanes of the Score and two fields of the
//! masthead. The rest of the screen (the Moment, the Hold strip, the lens, the composer) is
//! still the document's own content, and is bound as its queries arrive.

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

const SCENE: &str = include_str!("../../../screens/pack/pack.scene.json");
const PACK: &str = include_str!("../../../screens/pack/pack.pack.json");
const MAP: &str = include_str!("../../../screens/pack/pack.bind.toml");
const SAMPLE: &str = include_str!("../../leash-testkit/sample/tidewatch/pack.json");

fn name(text: &str) -> Arc<str> {
    Arc::from(text)
}

/// The sample world in a store: the two queries' results and the view the mock was drawn in.
fn sample_world() -> Store {
    let sample: Json = serde_json::from_str(SAMPLE).expect("the sample is JSON");
    let queries = &sample["queries"];
    let lanes = &queries["lanes"];
    let rows = lanes["rows"]
        .as_array()
        .expect("the lanes are rows")
        .iter()
        .map(|row| {
            let key = row["key"].as_str().expect("a row has a key");
            let sort = row["sort"].as_str().expect("a row has a sort key");
            (
                name(key),
                SortKey::new(sort.as_bytes()),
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
            single("moment", &queries["moment"]["single"]),
            single("ledger", &queries["ledger"]["single"]),
            single("detail", &queries["detail"]["single"]),
            single("effects", &queries["effects"]["single"]),
            single("linked", &queries["linked"]["single"]),
            Change::Snapshot {
                name: name("holds"),
                rows: queries["holds"]["rows"]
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
                total: queries["holds"]["total"].as_u64().unwrap(),
                before: 0,
            },
            Change::Snapshot {
                name: name("lanes"),
                rows,
                total: lanes["total"].as_u64().unwrap(),
                before: lanes["before"].as_u64().unwrap(),
            },
            single("$score_first_bucket", &lanes["score"]["first_bucket"]),
            single("$score_buckets", &lanes["score"]["buckets"]),
            single("$score_bucket_s", &lanes["score"]["bucket_s"]),
        ])
        .expect("the sample world is a sound delta");
    // The view the mock was drawn in: what is selected, where the cursor stands, the trail,
    // the clock, the composer.
    let view: Vec<Change> = sample["view"]
        .as_object()
        .expect("the sample has a view")
        .iter()
        .map(|(variable, value)| single(&format!("${variable}"), value))
        .collect();
    store.apply(&view).expect("the view is a sound delta");
    store
}

fn goldens() -> Goldens {
    let screens = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../screens");
    Goldens::new(
        screens,
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("golden-evidence"),
    )
}

/// Open the Pack screen, draw it at each golden moment, and check each frame. At still
/// motion one moment is enough: t0 equals settled, which the INV-24 test holds, so the
/// matrix keeps one frame instead of three copies of it.
fn check_at(size: (u16, u16)) {
    check_at_motion(size, Motion::Full);
    check_at_motion(size, Motion::Still);
}

fn check_at_motion(size: (u16, u16), motion: Motion) {
    let screen = Screen::load(SCENE, Some(PACK), MAP, &format::all()).unwrap_or_else(|faults| {
        panic!(
            "screens/pack does not load:\n{}",
            faults
                .iter()
                .map(|fault| fault.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        )
    });
    let mut runtime =
        Runtime::open(screen, format::all()).expect("the Pack screen opens in a scene");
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
        let frame = Frame::from_dump(&drawn.to_dump_text()).expect("the host's dump is a frame");
        assert!(
            runtime.faults().is_empty(),
            "the sample world is drawn without a fault: {:?}",
            runtime.faults()
        );
        let key = GoldenKey::new("pack", "pack", "tidewatch", size, time_ms, motion)
            .expect("a golden's key");
        if accepting() {
            // Accepting a frame is a person's act: run with LEASH_GOLDEN=accept, look at what
            // changed, and put the changed goldens up for review. CI never sets it.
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

/// Whether this run accepts the frames it draws as the goldens, in place of checking them.
fn accepting() -> bool {
    std::env::var_os("LEASH_GOLDEN").is_some_and(|value| value == "accept")
}

#[test]
fn the_pack_screen_at_160x48_is_the_mock_cell_for_cell() {
    check_at((160, 48));
}

#[test]
fn the_pack_screen_at_124x38_is_the_mock_cell_for_cell() {
    check_at((124, 38));
}

#[test]
fn the_pack_screen_at_84x26_matches_its_golden() {
    check_at((84, 26));
}

#[test]
fn the_pack_screen_at_200x56_matches_its_golden() {
    check_at((200, 56));
}

#[test]
fn a_frame_drawn_twice_from_the_same_store_and_time_is_the_same_frame() {
    // INV-23, through the whole front end: two runtimes, the same store, the same moments.
    let draw = || {
        let screen =
            Screen::load(SCENE, Some(PACK), MAP, &format::all()).expect("screens/pack loads");
        let mut runtime = Runtime::open(screen, format::all()).expect("the Pack screen opens");
        let store = sample_world();
        let mut clock = ManualClock::new(0);
        [0u64, 900_000, 4_500_000].map(|time_us| {
            clock.set(time_us);
            runtime
                .frame(&store, &clock, (160, 48))
                .expect("the frame is drawn")
                .to_dump_text()
        })
    };
    assert_eq!(draw(), draw());
}

#[test]
fn moving_the_selection_changes_the_frame_only_where_the_selection_shows() {
    let screen = Screen::load(SCENE, Some(PACK), MAP, &format::all()).expect("screens/pack loads");
    let mut runtime = Runtime::open(screen, format::all()).expect("the Pack screen opens");
    let mut store = sample_world();
    let clock = ManualClock::new(4_500_000);
    let before = Frame::from_dump(
        &runtime
            .frame(&store, &clock, (160, 48))
            .unwrap()
            .to_dump_text(),
    )
    .unwrap();
    store
        .apply(&[Change::Single {
            name: name("$selected"),
            value: Value::text("ag_vesper"),
        }])
        .unwrap();
    let after = Frame::from_dump(
        &runtime
            .frame(&store, &clock, (160, 48))
            .unwrap()
            .to_dump_text(),
    )
    .unwrap();

    let Some(leash_testkit::cells::Difference::Cells(changed)) =
        leash_testkit::cells::compare(&before, &after)
    else {
        panic!("moving the selection must change the frame, and not its size")
    };
    // The selection shows in three places: the lane's bar and name, the selected agent's
    // row in the Moment, and the lens title's hue. Every changed row is one of those; a
    // changed row anywhere else is a leak.
    let rows: Vec<u16> = {
        let mut rows: Vec<u16> = changed.iter().map(|cell| cell.y).collect();
        rows.dedup();
        rows
    };
    let text = after.text();
    // A lane is two lines and its name is on the first, so its second line passes by the
    // line above it (the bar runs the lane's full height).
    let shows = |row: usize| {
        let line = &text[row];
        line.contains("rook") || line.contains("vesper") || line.contains("LENS")
    };
    for row in &rows {
        let row = *row as usize;
        assert!(
            shows(row) || (row > 0 && shows(row - 1)),
            "row {row} changed and the selection does not show there: {}",
            text[row]
        );
    }
    assert!(
        rows.len() >= 4,
        "the bar moves in both lanes, two lines each: rows {rows:?}"
    );
    assert!(
        changed.len() <= 2 * (2 + 9) + 2 * 34 + 20,
        "{} cells changed",
        changed.len()
    );
}

#[test]
fn the_pack_screen_is_drawn_from_an_empty_store_without_a_refusal() {
    // Review r7, finding 1, on the real host. Nothing has arrived, so every bound field takes
    // what is empty for it, and the scene has to accept every one of those values: a value it
    // refuses would refuse the whole frame, and the screen would never draw.
    let screen = Screen::load(SCENE, Some(PACK), MAP, &format::all()).expect("screens/pack loads");
    let mut runtime = Runtime::open(screen, format::all()).expect("the Pack screen opens");
    let drawn = runtime
        .frame(&Store::new(), &ManualClock::new(4_500_000), (160, 48))
        .expect("an empty store is drawn, not refused");
    assert!(runtime.faults().is_empty(), "{:?}", runtime.faults());
    let rows = Frame::from_dump(&drawn.to_dump_text())
        .expect("the host's dump is a frame")
        .text();

    // What is bound shows nothing of the document's sample content: no counts in the
    // masthead, no spend, no lanes, and no title that counts lanes it has not got.
    let masthead = &rows[1];
    assert!(
        !masthead.contains("agents") && !masthead.contains("35.07"),
        "{masthead}"
    );
    // Nor of the view: no trail, no clock, nobody addressed and nothing drafted.
    for sample in ["tidewatch", "14:32:11", "@rook", "line 212"] {
        assert!(
            !rows.iter().any(|row| row.contains(sample)),
            "`{sample}` is the document's sample content and is still drawn"
        );
    }
    // The gate condition, in full: none of the sample world's own words anywhere. What an
    // empty store leaves on screen is furniture, and furniture shares no word of four or
    // more letters with the sample — except the ten places, which stand on every rail.
    // Numbers the sample carries are checked by their formatted forms above and below.
    let sample: Json = serde_json::from_str(SAMPLE).expect("the sample is JSON");
    let mut words = leash_testkit::sample::string_leaves(&sample["queries"]);
    words.extend(leash_testkit::sample::string_leaves(&sample["view"]));
    words.sort();
    words.dedup();
    let furniture = [
        "pack", "agent", "files", "git", "wire", "proof", "rules", "chief", "memory", "strata",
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
    for formatted in ["48,211", "48,207", "4:44", "14:31", "14:28", "+18", "182k"] {
        assert!(
            !rows.iter().any(|row| row.contains(formatted)),
            "`{formatted}` reads as the sample world's numbers and is drawn from an empty store"
        );
    }
    assert!(
        !rows
            .iter()
            .any(|row| row.contains("SCORE") || row.contains("lanes ·")),
        "the Score's panel has no title until its lanes arrive: {:?}",
        rows.get(3)
    );
    assert!(
        !rows
            .iter()
            .any(|row| row.contains("marlowe") && row.contains("listening")),
        "no lane is drawn"
    );
}

#[test]
fn a_recorded_session_replays_into_a_fresh_scene_as_the_same_frames() {
    // Rule 7 of the binding design: everything the engine sends is a plain scene command, so
    // the document, its pack and the record of what was sent are the whole session.
    let screen = Screen::load(SCENE, Some(PACK), MAP, &format::all()).expect("screens/pack loads");
    let mut runtime = Runtime::open(screen, format::all()).expect("the Pack screen opens");
    runtime.record();
    let mut store = sample_world();
    let mut clock = ManualClock::new(0);
    let mut drawn = Vec::new();
    // A session: the screen arrives, the operator moves the selection, a lane's tokens move.
    for (time_us, change) in [
        (0u64, None),
        (900_000, None),
        (
            2_000_000,
            Some(Change::Single {
                name: name("$selected"),
                value: Value::text("ag_vesper"),
            }),
        ),
        (
            4_500_000,
            Some(Change::Single {
                name: name("$cursor_bucket"),
                value: Value::Int(449_033_860),
            }),
        ),
    ] {
        if let Some(change) = change {
            store.apply(&[change]).unwrap();
        }
        clock.set(time_us);
        drawn.push((
            time_us,
            runtime
                .frame(&store, &clock, (160, 48))
                .expect("the frame is drawn")
                .to_dump_text(),
        ));
    }
    let record = runtime.recorded().to_vec();
    assert!(
        record.len() >= 3,
        "the lanes, then two changes of view: {} transactions",
        record.len()
    );

    // Replay: a fresh scene, the same document and pack, no store, no engine, no formatters.
    let mut host = leash_ui::host::SceneHost::new().expect("a scene host");
    host.load_document_with_packs(SCENE, &[PACK])
        .expect("the document loads");
    let mut clock = ManualClock::new(0);
    let mut sent = record.iter().peekable();
    for (time_us, expected) in &drawn {
        while let Some(transaction) = sent.next_if(|transaction| transaction.at_us <= *time_us) {
            clock.set(transaction.at_us);
            host.step_render(&clock, (160, 48))
                .expect("the scene is laid out");
            host.apply_commands(&transaction.commands)
                .expect("a recorded transaction is taken");
        }
        clock.set(*time_us);
        let replayed = host
            .step_render(&clock, (160, 48))
            .expect("the replayed frame is drawn")
            .to_dump_text();
        assert!(
            replayed == *expected,
            "the replayed frame at {time_us} us is not the frame that was drawn"
        );
    }
    assert!(
        sent.next().is_none(),
        "every recorded transaction was replayed"
    );
}

#[test]
fn a_screen_given_too_few_passes_draws_what_it_has_and_says_it_has_not_settled() {
    // Review r12, a note: a screen whose lists and layout did not settle returned an error
    // and no frame, so the operator saw nothing new. The Pack screen needs more than one
    // pass; given one, it must still draw, and say so.
    let screen = Screen::load(SCENE, Some(PACK), MAP, &format::all()).expect("screens/pack loads");
    let mut runtime = Runtime::open(screen, format::all()).expect("the Pack screen opens");
    let store = sample_world();
    // The scene's time starts at its first frame, so this is the screen at its arrival.
    let clock = ManualClock::new(0);
    let hurried = runtime
        .frame_within(&store, &clock, (160, 48), 1)
        .expect("a frame is drawn all the same");
    assert!(
        runtime.unsettled(),
        "one pass is not enough for a screen with a list"
    );
    let rows = Frame::from_dump(&hurried.to_dump_text())
        .expect("the host's dump is a frame")
        .text();
    assert!(
        rows.iter().any(|row| row.contains("marlowe")),
        "what was sent in that one pass is on the screen"
    );

    // The next frame, with the usual allowance, settles and is the golden frame.
    let settled = runtime
        .frame(&store, &clock, (160, 48))
        .expect("the frame is drawn");
    assert!(!runtime.unsettled());
    let frame = Frame::from_dump(&settled.to_dump_text()).expect("the host's dump is a frame");
    let key = GoldenKey::new("pack", "pack", "tidewatch", (160, 48), 0, Motion::Full)
        .expect("a golden's key");
    if let Err(failure) = goldens().check(&key, &frame) {
        panic!("{failure}");
    }
}

#[test]
fn a_notice_landing_after_the_documents_reveal_window_draws_at_once() {
    // Seen live by codex on b42aa93: the lens's not-recorded notices seemed to take
    // seconds to appear. The document's lens texts carry authored reveals (start about
    // 1.5 s of scene time); a delta that lands after that window must draw settled on
    // the very next frame, because an effect's reveal is a function of its fields and
    // scene time, never of when the fields arrived (rule 3). If this holds, a late
    // notice is the transport's timing, not the renderer's.
    let screen = Screen::load(SCENE, Some(PACK), MAP, &format::all()).expect("screens/pack loads");
    let mut runtime = Runtime::open(screen, format::all()).expect("the Pack screen opens");
    let mut store = Store::new();
    let mut clock = ManualClock::new(0);
    for time_us in [0u64, 2_000_000, 5_500_000] {
        clock.set(time_us);
        runtime
            .frame(&store, &clock, (160, 48))
            .expect("the frame is drawn");
    }
    store
        .apply(&[
            Change::NotRecorded {
                name: name("effects"),
                surface: name("FileEffects"),
            },
            Change::NotRecorded {
                name: name("linked"),
                surface: name("Linked"),
            },
        ])
        .unwrap();
    clock.set(5_600_000);
    let drawn = runtime
        .frame(&store, &clock, (160, 48))
        .expect("the frame is drawn");
    assert!(runtime.faults().is_empty(), "{:?}", runtime.faults());
    let rows = Frame::from_dump(&drawn.to_dump_text())
        .expect("the host's dump is a frame")
        .text();
    let notices = rows
        .iter()
        .filter(|row| row.contains("not recorded yet"))
        .count();
    assert_eq!(
        notices, 2,
        "one voice each for effects and linked, whole, on the first frame after they land"
    );
}

#[test]
fn a_notice_landing_before_the_reveal_window_arrives_with_the_choreography() {
    // The twin of the test above, after codex anchored his clocks. Measured on the real
    // host: content landing before an element's reveal has begun replays the authored
    // entrance from its landing - the start and the reveal run relative to the frame the
    // text was set in, however early that is, and independent of the stagger's length.
    // So lens-cause (no authored reveal) speaks on the first frame, and lens-files
    // (entrance 1.5 s, reveal about 0.25 s) is whole about 1.75 s after its first frame.
    // Content landing after the window draws at once (the test above); between them the
    // two pin the entrance semantics the live client will see.
    let screen = Screen::load(SCENE, Some(PACK), MAP, &format::all()).expect("screens/pack loads");
    let mut runtime = Runtime::open(screen, format::all()).expect("the Pack screen opens");
    let mut store = Store::new();
    store
        .apply(&[
            Change::NotRecorded {
                name: name("effects"),
                surface: name("FileEffects"),
            },
            Change::NotRecorded {
                name: name("linked"),
                surface: name("Linked"),
            },
        ])
        .unwrap();
    let mut clock = ManualClock::new(0);
    let notices_at = |runtime: &mut Runtime, clock: &mut ManualClock, time_us: u64| {
        clock.set(time_us);
        let drawn = runtime
            .frame(&store, clock, (160, 48))
            .expect("the frame is drawn");
        Frame::from_dump(&drawn.to_dump_text())
            .expect("the host's dump is a frame")
            .text()
            .iter()
            .filter(|row| row.contains("not recorded yet"))
            .count()
    };
    assert_eq!(
        notices_at(&mut runtime, &mut clock, 1_000_000),
        1,
        "on the first frame only the cause speaks; the files notice awaits its entrance"
    );
    assert_eq!(
        notices_at(&mut runtime, &mut clock, 2_400_000),
        1,
        "the entrance replays from the landing, not from the scene's own start"
    );
    assert_eq!(
        notices_at(&mut runtime, &mut clock, 3_000_000),
        2,
        "once the entrance has run, both notices stand whole"
    );
}
