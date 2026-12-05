//! Tests of the engine against a scene that only keeps what it is told.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value as Json};

use super::engine::*;
use super::path::From;
use super::rich::Segment;
use crate::store::{Change, SortKey, Store, Value};

/// A scene as far as the engine can tell: elements with fields, in creation order, each
/// with a parent. It applies commands the way the SDK was measured to: a command for an
/// existing element changes only the fields it names, a new element goes last, and a
/// remove takes an element and everything inside it.
#[derive(Default, Debug)]
struct Scene {
    elements: Vec<(String, BTreeMap<String, Json>)>,
    made: BTreeMap<String, usize>,
    removed: BTreeMap<String, usize>,
}

impl Scene {
    fn apply(&mut self, commands: &[Json]) {
        for command in commands {
            let id = command["id"]
                .as_str()
                .expect("every command names an id")
                .to_string();
            if command["op"] == "remove" {
                let mut gone = vec![id.clone()];
                loop {
                    let inside: Vec<String> = self
                        .elements
                        .iter()
                        .filter(|(element, fields)| {
                            !gone.contains(element)
                                && fields
                                    .get("parent")
                                    .and_then(Json::as_str)
                                    .is_some_and(|p| gone.iter().any(|g| g == p))
                        })
                        .map(|(element, _)| element.clone())
                        .collect();
                    if inside.is_empty() {
                        break;
                    }
                    gone.extend(inside);
                }
                assert!(
                    self.elements.iter().any(|(element, _)| *element == id),
                    "removed `{id}`, which is not there"
                );
                self.elements.retain(|(element, _)| !gone.contains(element));
                *self.removed.entry(id).or_default() += 1;
                continue;
            }
            let fields = command
                .as_object()
                .unwrap()
                .iter()
                .filter(|(name, _)| *name != "id")
                .map(|(n, v)| (n.clone(), v.clone()));
            match self.elements.iter_mut().find(|(element, _)| *element == id) {
                Some((_, held)) => held.extend(fields),
                None => {
                    *self.made.entry(id.clone()).or_default() += 1;
                    self.elements.push((id, fields.collect()));
                }
            }
        }
    }

    fn field(&self, element: &str, field: &str) -> Option<&Json> {
        self.elements
            .iter()
            .find(|(id, _)| id == element)
            .and_then(|(_, fields)| fields.get(field))
    }

    /// The ids of the elements directly inside `parent`, in order.
    fn children(&self, parent: &str) -> Vec<&str> {
        self.elements
            .iter()
            .filter(|(_, fields)| fields.get("parent").and_then(Json::as_str) == Some(parent))
            .map(|(id, _)| id.as_str())
            .collect()
    }
}

/// A pack with one template: a row box holding a text effect and a label.
struct Pack;

impl Templates for Pack {
    fn expand(
        &self,
        template: &str,
        id: &str,
        parent: &str,
        slot: usize,
    ) -> Result<Vec<Json>, String> {
        if template != "lane" {
            return Err(format!("the pack has no component `{template}`"));
        }
        Ok(vec![
            json!({"op": "box", "id": id, "parent": parent, "role": "lane", "slot": slot}),
            json!({"op": "text-effect", "id": format!("{id}-who"), "parent": id, "text": "◆ sample", "spans": []}),
            json!({"op": "label", "id": format!("{id}-toks"), "parent": id, "text": "0k"}),
        ])
    }
}

/// How many slots fit, how many lines a block has, and how many columns.
struct Fits(Cell<usize>, Cell<usize>, Cell<usize>);

impl Layout for Fits {
    fn capacity(&self, _: &Repeat) -> usize {
        self.0.get()
    }

    fn area(&self, _: &str) -> (usize, usize) {
        (self.2.get(), self.1.get())
    }
}

fn name(text: &str) -> Arc<str> {
    Arc::from(text)
}

fn lane(who: &str, hue: i64, tokens: i64) -> Value {
    Value::record([
        ("name", Value::text(who)),
        ("hue", Value::Int(hue)),
        ("tokens", Value::Int(tokens)),
    ])
}

fn upsert(key: &str, sort: u8, value: Value) -> Change {
    Change::Upsert {
        name: name("lanes"),
        key: name(key),
        sort: SortKey::new(&[sort]),
        value,
    }
}

fn formatters() -> Formatters {
    let mut formatters = Formatters::stock();
    formatters.add("lane_ident", |row, _| {
        let (Some(Value::Text(who)), Some(Value::Int(hue))) = (row.at(&["name"]), row.at(&["hue"]))
        else {
            return Err("a lane has a name and a hue".into());
        };
        Ok(Formatted::Lines(vec![vec![
            Segment::ink("◆ ", *hue as u32),
            Segment::plain(who),
        ]]))
    });
    formatters
}

fn bind(element: &str, op: &str, field: &str, from: &str) -> Bind {
    Bind {
        element: element.into(),
        op: op.into(),
        field: field.into(),
        from: From::parse(from).unwrap(),
        empty: None,
        reads: vec![],
        quiet_gap: false,
    }
}

/// A binding to a field that is not text, which has to say what is empty there.
fn bind_or(element: &str, op: &str, field: &str, from: &str, empty: Json) -> Bind {
    Bind {
        empty: Some(empty),
        ..bind(element, op, field, from)
    }
}

fn lanes() -> Repeat {
    let part = |part: &str, op: &str, from: &str| PartBind {
        part: part.into(),
        op: op.into(),
        field: "text".into(),
        from: From::parse(from).unwrap(),
        empty: None,
    };
    Repeat {
        template: "lane".into(),
        into: "lanes".into(),
        over: "lanes".into(),
        binds: vec![
            part("who", "text-effect", ". | lane_ident"),
            part("toks", "label", ".tokens | thousands"),
        ],
        across: false,
    }
}

/// An engine, a scene and a store, stepped a frame at a time.
struct Desk {
    map: BindMap,
    /// The faults of the frame last drawn, as text.
    faults: Vec<String>,
    engine: Engine,
    scene: Scene,
    store: Store,
    fits: Fits,
}

impl Desk {
    fn new(map: BindMap) -> Desk {
        Desk {
            map: map.clone(),
            faults: Vec::new(),
            engine: Engine::new(map, formatters()),
            scene: Scene::default(),
            store: Store::new(),
            fits: Fits(Cell::new(4), Cell::new(3), Cell::new(40)),
        }
    }

    /// One frame: evaluate, send, commit. Returns the commands sent.
    fn frame(&mut self) -> Vec<Json> {
        let batch = self
            .engine
            .evaluate(&self.store, &Pack, &self.fits)
            .expect("the frame evaluates");
        let commands = batch.commands.clone();
        self.faults = batch.faults.iter().map(|fault| fault.to_string()).collect();
        self.scene.apply(&commands);
        self.engine.commit(batch);
        commands
    }

    /// The map the desk's engine was made with.
    fn engine_map(&self) -> BindMap {
        self.map.clone()
    }

    fn refused(&self) -> EngineError {
        self.engine
            .evaluate(&self.store, &Pack, &self.fits)
            .expect_err("the frame is refused")
    }
}

fn scalars() -> BindMap {
    BindMap {
        texts: vec![],
        binds: vec![
            bind(
                "mast-seq",
                "label",
                "text",
                "overview.ledger.seq | thousands",
            ),
            bind("mast-name", "label", "text", "overview.name"),
            bind("mast-holds", "label", "text", "holds.open"),
            bind_or("mast-bar", "progress", "value", "overview.spend", json!(0)),
            bind("rail-place", "label", "text", "$place"),
        ],
        repeats: vec![],
    }
}

fn overview(seq: i64, spend: f64) -> Change {
    Change::Single {
        name: name("overview"),
        value: Value::record([
            ("name", Value::text("tidewatch")),
            ("spend", Value::Float(spend)),
            ("ledger", Value::record([("seq", Value::Int(seq))])),
        ]),
    }
}

#[test]
fn before_anything_arrives_a_bound_field_is_blank_and_never_the_documents_sample() {
    let mut desk = Desk::new(scalars());
    let commands = desk.frame();
    assert_eq!(
        commands.len(),
        5,
        "every bound field is written on the first frame"
    );
    for element in ["mast-seq", "mast-name", "mast-holds", "rail-place"] {
        assert_eq!(
            desk.scene.field(element, "text"),
            Some(&json!("")),
            "{element}"
        );
    }
    assert_eq!(
        desk.scene.field("mast-bar", "value"),
        Some(&json!(0)),
        "a field that is not text takes what its binding says is empty"
    );
    assert_eq!(
        desk.frame(),
        Vec::<Json>::new(),
        "and nothing more until something changes"
    );
}

#[test]
fn a_scalar_is_formatted_and_only_what_changed_is_sent() {
    let mut desk = Desk::new(scalars());
    desk.frame();
    desk.store
        .apply(&[
            overview(48211, 35.07),
            Change::Single {
                name: name("$place"),
                value: Value::text("pack"),
            },
        ])
        .unwrap();
    let commands = desk.frame();
    assert_eq!(
        commands,
        [
            json!({"op": "label", "id": "mast-seq", "text": "48,211"}),
            json!({"op": "label", "id": "mast-name", "text": "tidewatch"}),
            json!({"op": "progress", "id": "mast-bar", "value": 35.07}),
            json!({"op": "label", "id": "rail-place", "text": "pack"}),
        ]
    );
    // The sequence moves; the name and the spend do not.
    desk.store.apply(&[overview(48212, 35.07)]).unwrap();
    assert_eq!(
        desk.frame(),
        [json!({"op": "label", "id": "mast-seq", "text": "48,212"})]
    );
    // Another name changes; nothing bound to `overview` is even looked at, and nothing is sent.
    desk.store
        .apply(&[Change::Single {
            name: name("other"),
            value: Value::Int(1),
        }])
        .unwrap();
    assert_eq!(desk.frame(), Vec::<Json>::new());
}

#[test]
fn a_surface_that_is_not_recorded_says_so_where_its_value_would_be() {
    let mut desk = Desk::new(scalars());
    desk.store
        .apply(&[Change::NotRecorded {
            name: name("holds"),
            surface: name("holds"),
        }])
        .unwrap();
    desk.frame();
    assert_eq!(
        desk.scene.field("mast-holds", "text"),
        Some(&json!("not recorded yet"))
    );
    assert_eq!(NOT_RECORDED, "not recorded yet");
}

#[test]
fn nothing_is_remembered_about_a_batch_that_was_not_committed() {
    let mut desk = Desk::new(scalars());
    desk.store.apply(&[overview(1, 1.0)]).unwrap();
    let first = desk
        .engine
        .evaluate(&desk.store, &Pack, &desk.fits)
        .unwrap();
    let again = desk
        .engine
        .evaluate(&desk.store, &Pack, &desk.fits)
        .unwrap();
    assert_eq!(
        first, again,
        "the scene refused the first batch, so the same commands are due"
    );
    assert!(!first.commands.is_empty());
    desk.engine.commit(first);
    assert!(desk
        .engine
        .evaluate(&desk.store, &Pack, &desk.fits)
        .unwrap()
        .commands
        .is_empty());
    // After the scene is rebuilt from its document, everything is sent again.
    desk.engine.forget();
    assert_eq!(
        desk.engine
            .evaluate(&desk.store, &Pack, &desk.fits)
            .unwrap()
            .commands,
        again.commands
    );
}

#[test]
fn coloured_lines_are_sent_as_text_and_spans_in_one_command() {
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![bind("who", "text-effect", "text", "selected | lane_ident")],
        repeats: vec![],
    });
    desk.store
        .apply(&[Change::Single {
            name: name("selected"),
            value: lane("rook", 0x7fe0c0, 182000),
        }])
        .unwrap();
    assert_eq!(
        desk.frame(),
        [
            json!({"op": "text-effect", "id": "who", "text": "◆ rook", "spans": [{"begin": 0, "end": 4, "foreground": "#7fe0c0"}]})
        ]
    );
    // The hue changes and the text does not: only the spans are sent.
    desk.store
        .apply(&[Change::Single {
            name: name("selected"),
            value: lane("rook", 0xeef2fb, 182000),
        }])
        .unwrap();
    assert_eq!(
        desk.frame(),
        [
            json!({"op": "text-effect", "id": "who", "spans": [{"begin": 0, "end": 4, "foreground": "#eef2fb"}]})
        ]
    );
}

#[test]
fn a_frame_that_cannot_be_worked_out_is_refused_and_says_which_binding() {
    let refused = |binds: Vec<Bind>, change: Change| {
        let mut desk = Desk::new(BindMap {
            texts: vec![],
            binds,
            repeats: vec![],
        });
        desk.store.apply(&[change]).unwrap();
        desk.refused().to_string()
    };
    let value = |value: Value| Change::Single {
        name: name("overview"),
        value,
    };
    assert_eq!(
        refused(
            vec![bind("a", "label", "text", "overview | nonesuch")],
            value(Value::Int(1))
        ),
        "`a.text` from `overview | nonesuch`: there is no formatter `nonesuch`"
    );
    assert_eq!(
        refused(
            vec![bind_or(
                "a",
                "progress",
                "value",
                "overview | lane_ident",
                json!(0)
            )],
            value(lane("rook", 1, 1))
        ),
        "`a.value` from `overview | lane_ident`: coloured lines go only to a `text` field"
    );
    assert_eq!(
        refused(
            vec![bind("a", "label", "text", ".name")],
            value(Value::Int(1))
        ),
        "`a.text` from `.name`: `.` is the row of a repeat, and this is not in one"
    );
}

#[test]
fn thousands_groups_digits_by_three() {
    for (number, text) in [
        (0, "0"),
        (7, "7"),
        (999, "999"),
        (1000, "1,000"),
        (48211, "48,211"),
        (1234567, "1,234,567"),
        (-1000, "-1,000"),
    ] {
        assert_eq!(thousands(number), text);
    }
    assert_eq!(thousands(i64::MIN), "-9,223,372,036,854,775,808");
}

#[test]
fn a_repeat_makes_one_slot_a_row_in_order_and_fills_each_from_its_row() {
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![],
        repeats: vec![lanes()],
    });
    assert_eq!(desk.frame(), Vec::<Json>::new(), "no rows, no slots");
    desk.store
        .apply(&[
            Change::Snapshot {
                name: name("lanes"),
                rows: vec![],
                total: 0,
                before: 0,
            },
            upsert("rook", 2, lane("rook", 0x7fe0c0, 182000)),
            upsert("marlowe", 1, lane("marlowe", 0xeef2fb, 41000)),
        ])
        .unwrap();
    desk.frame();
    assert_eq!(desk.scene.children("lanes"), ["lane-0", "lane-1"]);
    assert_eq!(
        desk.scene.field("lane-0-who", "text"),
        Some(&json!("◆ marlowe"))
    );
    assert_eq!(
        desk.scene.field("lane-1-who", "text"),
        Some(&json!("◆ rook"))
    );
    assert_eq!(
        desk.scene.field("lane-1-who", "spans"),
        Some(&json!([{"begin": 0, "end": 4, "foreground": "#7fe0c0"}]))
    );
    assert_eq!(
        desk.scene.field("lane-1-toks", "text"),
        Some(&json!("182,000"))
    );
    assert_eq!(
        desk.scene.field("lane-0", "role"),
        Some(&json!("lane")),
        "what the template set and no binding touches stays"
    );

    // One row's tokens move: one command, for one part of one slot, with one field.
    desk.store
        .apply(&[upsert("rook", 2, lane("rook", 0x7fe0c0, 183500))])
        .unwrap();
    assert_eq!(
        desk.frame(),
        [json!({"op": "label", "id": "lane-1-toks", "text": "183,500"})]
    );
}

#[test]
fn rows_move_between_slots_without_any_slot_being_made_again() {
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![],
        repeats: vec![lanes()],
    });
    let rows = |names: &[(&str, u8)]| Change::Snapshot {
        name: name("lanes"),
        rows: names
            .iter()
            .map(|&(who, sort)| (name(who), SortKey::new(&[sort]), lane(who, 1, 1)))
            .collect(),
        total: names.len() as u64,
        before: 0,
    };
    desk.store
        .apply(&[rows(&[("a", 1), ("b", 2), ("c", 3)])])
        .unwrap();
    desk.frame();
    // A row enters above the others: every slot shows the next row, one slot is added last.
    desk.store
        .apply(&[upsert("z", 0, lane("z", 1, 1))])
        .unwrap();
    let commands = desk.frame();
    assert_eq!(
        desk.scene.children("lanes"),
        ["lane-0", "lane-1", "lane-2", "lane-3"]
    );
    let shown: Vec<&Json> = (0..4)
        .map(|slot| {
            desk.scene
                .field(&format!("lane-{slot}-who"), "text")
                .unwrap()
        })
        .collect();
    assert_eq!(shown, ["◆ z", "◆ a", "◆ b", "◆ c"]);
    assert!(!commands.iter().any(|command| command["op"] == "remove"));
    assert_eq!(
        desk.scene.made["lane-0"], 1,
        "the first slot was made once and only its text changed"
    );

    // The top row leaves: the slots shift back and the last one is removed.
    desk.store
        .apply(&[Change::Remove {
            name: name("lanes"),
            key: name("z"),
        }])
        .unwrap();
    let commands = desk.frame();
    assert_eq!(desk.scene.children("lanes"), ["lane-0", "lane-1", "lane-2"]);
    assert_eq!(commands[0], json!({"op": "remove", "id": "lane-3"}));
    assert_eq!(
        desk.scene.field("lane-3-who", "text"),
        None,
        "a removed slot takes its parts with it"
    );

    // The window shrinks to two rows that fit, then grows back: slots follow the layout.
    desk.fits.0.set(2);
    desk.frame();
    assert_eq!(desk.scene.children("lanes"), ["lane-0", "lane-1"]);
    desk.fits.0.set(9);
    desk.frame();
    assert_eq!(desk.scene.children("lanes"), ["lane-0", "lane-1", "lane-2"]);
    assert_eq!(
        desk.scene.field("lane-2-who", "text"),
        Some(&json!("◆ c")),
        "a slot made again is filled, not left as the sample"
    );
}

#[test]
fn a_repeat_over_something_that_is_not_rows_or_with_no_template_is_refused() {
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![],
        repeats: vec![lanes()],
    });
    desk.store
        .apply(&[Change::Single {
            name: name("lanes"),
            value: Value::Int(1),
        }])
        .unwrap();
    assert_eq!(
        desk.refused().to_string(),
        "repeat `lane` is over `lanes`, which holds a single value, not rows"
    );

    let mut other = lanes();
    other.template = "row".into();
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![],
        repeats: vec![other],
    });
    desk.store
        .apply(&[Change::Snapshot {
            name: name("lanes"),
            rows: vec![(name("a"), SortKey::new(&[1]), lane("a", 1, 1))],
            total: 1,
            before: 0,
        }])
        .unwrap();
    assert_eq!(
        desk.refused().to_string(),
        "template `row`: the pack has no component `row`"
    );

    // A surface that is not recorded has no rows; the list is empty and a scalar says why.
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![],
        repeats: vec![lanes()],
    });
    desk.store
        .apply(&[Change::NotRecorded {
            name: name("lanes"),
            surface: name("lanes"),
        }])
        .unwrap();
    assert_eq!(desk.frame(), Vec::<Json>::new());
}

/// The reconcile property (UI-7): through any run of row changes and resizes, the scene
/// shows exactly the rows that fit, in order; a frame in which nothing changed sends
/// nothing; no command carries a field the scene already shows; and a slot that stays is
/// never removed or made again.
#[test]
fn through_any_changes_the_scene_shows_the_window_and_only_differences_are_sent() {
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self, below: u32) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            ((self.0 >> 32) as u32) % below
        }
    }
    let mut dice = Dice(0x1ea5_4b1d_2026);
    for _ in 0..60 {
        let mut desk = Desk::new(BindMap {
            texts: vec![],
            binds: vec![],
            repeats: vec![lanes()],
        });
        desk.store
            .apply(&[Change::Snapshot {
                name: name("lanes"),
                rows: vec![],
                total: 0,
                before: 0,
            }])
            .unwrap();
        let mut held: BTreeMap<String, (u8, i64)> = BTreeMap::new();
        for _ in 0..25 {
            match dice.roll(6) {
                0 => desk.fits.0.set(dice.roll(7) as usize),
                1 | 2 if !held.is_empty() => {
                    let key = held
                        .keys()
                        .nth(dice.roll(held.len() as u32) as usize)
                        .unwrap()
                        .clone();
                    held.remove(&key);
                    desk.store
                        .apply(&[Change::Remove {
                            name: name("lanes"),
                            key: name(&key),
                        }])
                        .unwrap();
                }
                _ => {
                    let (key, sort, tokens) = (
                        format!("k{}", dice.roll(9)),
                        dice.roll(5) as u8,
                        i64::from(dice.roll(3)) * 1000,
                    );
                    held.insert(key.clone(), (sort, tokens));
                    desk.store
                        .apply(&[upsert(&key, sort, lane(&key, 7, tokens))])
                        .unwrap();
                }
            }
            let before: BTreeMap<String, BTreeMap<String, Json>> =
                desk.scene.elements.iter().cloned().collect();
            let (made, removed) = (desk.scene.made.clone(), desk.scene.removed.clone());
            let commands = desk.frame();

            // The window: rows in (sort, key) order, as many as fit.
            let mut window: Vec<(&String, &(u8, i64))> = held.iter().collect();
            window.sort_by_key(|(key, (sort, _))| (*sort, (*key).clone()));
            window.truncate(desk.fits.0.get());
            let slots: Vec<String> = (0..window.len())
                .map(|slot| format!("lane-{slot}"))
                .collect();
            assert_eq!(
                desk.scene.children("lanes"),
                slots,
                "the slots are exactly the rows that fit, in order"
            );
            for (slot, (key, (_, tokens))) in window.iter().enumerate() {
                assert_eq!(
                    desk.scene.field(&format!("lane-{slot}-who"), "text"),
                    Some(&json!(format!("◆ {key}")))
                );
                assert_eq!(
                    desk.scene.field(&format!("lane-{slot}-toks"), "text"),
                    Some(&json!(thousands(*tokens)))
                );
            }
            // Only differences were sent.
            for command in &commands {
                let id = command["id"].as_str().unwrap();
                let Some(was) = before.get(id).filter(|_| command["op"] != "remove") else {
                    continue;
                };
                for (field, value) in command
                    .as_object()
                    .unwrap()
                    .iter()
                    .filter(|(field, _)| !["op", "id"].contains(&field.as_str()))
                {
                    assert_ne!(
                        was.get(field),
                        Some(value),
                        "`{id}.{field}` was sent though the scene already shows it"
                    );
                }
            }
            // A slot that was there and still is was neither removed nor made again.
            for slot in slots.iter().filter(|slot| before.contains_key(*slot)) {
                assert_eq!(
                    (made.get(slot), removed.get(slot)),
                    (desk.scene.made.get(slot), desk.scene.removed.get(slot)),
                    "{slot} stayed"
                );
            }
            assert_eq!(
                desk.frame(),
                Vec::<Json>::new(),
                "a frame in which nothing changed sends nothing"
            );
        }
    }
}

#[test]
fn a_template_is_told_the_position_of_each_slot_it_makes() {
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![],
        repeats: vec![lanes()],
    });
    let rows = ["a", "b", "c"]
        .iter()
        .enumerate()
        .map(|(at, who)| (name(who), SortKey::new(&[at as u8]), lane(who, 1, 1)))
        .collect();
    desk.store
        .apply(&[Change::Snapshot {
            name: name("lanes"),
            rows,
            total: 3,
            before: 0,
        }])
        .unwrap();
    desk.frame();
    let slots: Vec<&Json> = (0..3)
        .map(|slot| desk.scene.field(&format!("lane-{slot}"), "slot").unwrap())
        .collect();
    assert_eq!(slots, [&json!(0), &json!(1), &json!(2)]);
}

fn feed() -> BindMap {
    BindMap {
        binds: vec![],
        repeats: vec![],
        texts: vec![TextBlock {
            element: "hands-list".into(),
            over: "hands".into(),
            formatter: "feed_row".into(),
            follow: Follow::End,
            reads: vec![],
        }],
    }
}

/// A feed row: one line for a call, two for a result. A row is fitted to the block's width:
/// text that would pass the edge is cut and ends in an ellipsis.
fn feed_formatters() -> Formatters {
    let mut formatters = formatters();
    formatters.add_row("feed_row", |row, _, columns| {
        let Some(Value::Text(text)) = row.at(&["text"]) else {
            return Err("a feed row has text".into());
        };
        let room = columns.saturating_sub(2);
        let fitted: String = if text.chars().count() > room {
            text.chars()
                .take(room.saturating_sub(1))
                .chain(['…'])
                .collect()
        } else {
            text.to_string()
        };
        let mut lines = vec![vec![Segment::ink("ƒ ", 0xb9a3f5), Segment::plain(&fitted)]];
        if row.at(&["result"]).is_some() {
            lines.push(vec![Segment::plain("  ↳ ok")]);
        }
        Ok(lines)
    });
    formatters
}

fn call(key: &str, sort: u8, result: bool) -> Change {
    let mut fields = vec![("text", Value::text(key))];
    if result {
        fields.push(("result", Value::Bool(true)));
    }
    Change::Upsert {
        name: name("hands"),
        key: name(key),
        sort: SortKey::new(&[sort]),
        value: Value::record(fields),
    }
}

fn feed_desk() -> Desk {
    let mut desk = Desk::new(feed());
    desk.engine = Engine::new(feed(), feed_formatters());
    desk
}

#[test]
fn a_text_block_shows_the_rows_that_fit_and_follows_the_newest() {
    let mut desk = feed_desk();
    assert_eq!(
        desk.frame(),
        [json!({"op": "text-effect", "id": "hands-list", "text": "", "spans": []})],
        "blank before anything arrives"
    );
    desk.store
        .apply(&[
            Change::Snapshot {
                name: name("hands"),
                rows: vec![],
                total: 0,
                before: 0,
            },
            call("read", 1, false),
            call("edit", 2, false),
        ])
        .unwrap();
    desk.frame();
    assert_eq!(
        desk.scene.field("hands-list", "text"),
        Some(&json!("ƒ read\nƒ edit"))
    );
    assert_eq!(
        desk.scene.field("hands-list", "spans"),
        Some(
            &json!([{"begin": 0, "end": 3, "foreground": "#b9a3f5"}, {"begin": 8, "end": 11, "foreground": "#b9a3f5"}])
        )
    );
    // Two more arrive; three lines fit; the newest three are shown.
    desk.store
        .apply(&[call("test", 3, false), call("push", 4, false)])
        .unwrap();
    desk.frame();
    assert_eq!(
        desk.scene.field("hands-list", "text"),
        Some(&json!("ƒ edit\nƒ test\nƒ push"))
    );
    assert_eq!(desk.frame(), Vec::<Json>::new());
    // The element grows by two lines: the block is sent again with what now fits.
    desk.fits.1.set(5);
    desk.frame();
    assert_eq!(
        desk.scene.field("hands-list", "text"),
        Some(&json!("ƒ read\nƒ edit\nƒ test\nƒ push"))
    );
}

#[test]
fn a_row_of_several_lines_is_cut_at_the_far_end_from_what_is_followed() {
    let mut desk = feed_desk();
    desk.store
        .apply(&[
            Change::Snapshot {
                name: name("hands"),
                rows: vec![],
                total: 0,
                before: 0,
            },
            call("a", 1, true),
            call("b", 2, true),
        ])
        .unwrap();
    desk.frame();
    // Four lines, room for three, following the end: the first line of the older row goes.
    assert_eq!(
        desk.scene.field("hands-list", "text"),
        Some(&json!("  ↳ ok\nƒ b\n  ↳ ok"))
    );

    let mut top = feed();
    top.texts[0].follow = Follow::Start;
    let mut desk = feed_desk();
    desk.engine = Engine::new(top, feed_formatters());
    desk.store
        .apply(&[
            Change::Snapshot {
                name: name("hands"),
                rows: vec![],
                total: 0,
                before: 0,
            },
            call("a", 1, true),
            call("b", 2, true),
        ])
        .unwrap();
    desk.frame();
    assert_eq!(
        desk.scene.field("hands-list", "text"),
        Some(&json!("ƒ a\n  ↳ ok\nƒ b"))
    );

    // No room at all: blank, and the formatter is not asked.
    desk.fits.1.set(0);
    desk.frame();
    assert_eq!(desk.scene.field("hands-list", "text"), Some(&json!("")));
}

#[test]
fn a_text_block_over_an_unrecorded_surface_says_so_and_a_wrong_block_is_refused() {
    let mut desk = feed_desk();
    desk.store
        .apply(&[Change::NotRecorded {
            name: name("hands"),
            surface: name("terminal"),
        }])
        .unwrap();
    desk.frame();
    assert_eq!(
        desk.scene.field("hands-list", "text"),
        Some(&json!("not recorded yet"))
    );
    assert_eq!(desk.scene.field("hands-list", "spans"), Some(&json!([])));

    let mut desk = feed_desk();
    desk.store
        .apply(&[Change::Single {
            name: name("hands"),
            value: Value::Int(1),
        }])
        .unwrap();
    assert_eq!(
        desk.refused().to_string(),
        "repeat `hands-list` is over `hands`, which holds a single value, not rows"
    );

    let rows = [
        Change::Snapshot {
            name: name("hands"),
            rows: vec![],
            total: 0,
            before: 0,
        },
        call("a", 1, false),
    ];
    // A field formatter is not a row formatter: the two are named apart.
    let mut wrong = feed();
    wrong.texts[0].formatter = "thousands".into();
    let mut desk = feed_desk();
    desk.engine = Engine::new(wrong, feed_formatters());
    desk.store.apply(&rows).unwrap();
    assert_eq!(
        desk.refused().to_string(),
        "text block `hands-list` over `hands`: there is no formatter `thousands`"
    );

    let mut wrong = feed();
    wrong.texts[0].formatter = "nonesuch".into();
    let mut desk = feed_desk();
    desk.engine = Engine::new(wrong, feed_formatters());
    desk.store.apply(&rows).unwrap();
    assert_eq!(
        desk.refused().to_string(),
        "text block `hands-list` over `hands`: there is no formatter `nonesuch`"
    );
}

#[test]
fn a_row_formatter_is_told_the_width_of_its_block_and_a_new_width_is_drawn() {
    let mut desk = feed_desk();
    let long = "Bash(cargo test retains_on_retry --release)";
    desk.store
        .apply(&[
            Change::Snapshot {
                name: name("hands"),
                rows: vec![],
                total: 0,
                before: 0,
            },
            call(long, 1, false),
        ])
        .unwrap();
    desk.fits.2.set(20);
    desk.frame();
    assert_eq!(
        desk.scene.field("hands-list", "text"),
        Some(&json!("ƒ Bash(cargo test r…")),
        "fitted to 20 columns"
    );
    assert_eq!(desk.frame(), Vec::<Json>::new());
    // The panel widens: the same rows are formatted again for the new width.
    desk.fits.2.set(60);
    desk.frame();
    assert_eq!(
        desk.scene.field("hands-list", "text"),
        Some(&json!(format!("ƒ {long}")))
    );
}

#[test]
fn a_formatter_reads_the_view_and_what_it_formatted_is_drawn_again_when_the_view_changes() {
    // The selection bar of a lane: a bar when the lane is the selected one.
    let mut formatters = formatters();
    formatters.add("lane_bar", |row, view| {
        let Some(Value::Text(who)) = row.at(&["name"]) else {
            return Err("a lane has a name".into());
        };
        let bar = if view.is("selected", who) { "▎" } else { " " };
        Ok(Formatted::Field(Json::String(bar.into())))
    });
    let mut lanes = lanes();
    lanes.binds = vec![PartBind {
        part: "toks".into(),
        op: "label".into(),
        field: "text".into(),
        from: From::parse(". | lane_bar").unwrap(),
        empty: None,
    }];
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![],
        repeats: vec![lanes],
    });
    desk.engine = Engine::new(desk.engine_map(), formatters);
    desk.store
        .apply(&[
            Change::Snapshot {
                name: name("lanes"),
                rows: vec![],
                total: 0,
                before: 0,
            },
            upsert("rook", 1, lane("rook", 1, 1)),
            upsert("vesper", 2, lane("vesper", 1, 1)),
            Change::Single {
                name: name("$selected"),
                value: Value::text("rook"),
            },
        ])
        .unwrap();
    desk.frame();
    assert_eq!(
        (
            desk.scene.field("lane-0-toks", "text"),
            desk.scene.field("lane-1-toks", "text")
        ),
        (Some(&json!("▎")), Some(&json!(" ")))
    );
    // The operator moves to the next lane. No row changed; two fields do.
    desk.store
        .apply(&[Change::Single {
            name: name("$selected"),
            value: Value::text("vesper"),
        }])
        .unwrap();
    assert_eq!(
        desk.frame(),
        [
            json!({"op": "label", "id": "lane-0-toks", "text": " "}),
            json!({"op": "label", "id": "lane-1-toks", "text": "▎"})
        ]
    );
    assert_eq!(desk.frame(), Vec::<Json>::new());
    // The selection is dropped: nothing is selected.
    desk.store
        .apply(&[Change::Drop {
            name: name("$selected"),
        }])
        .unwrap();
    assert_eq!(
        desk.frame(),
        [json!({"op": "label", "id": "lane-1-toks", "text": " "})]
    );
}

#[test]
fn a_path_that_leads_nowhere_in_a_value_that_has_arrived_fails_its_cell_and_is_not_drawn_blank() {
    // Found by the first Pack golden: the map read `overview.spend_today`, the row has
    // `spend_today_cents`, and the masthead drew twelve blank cells where the spend belongs.
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![bind("cost", "label", "text", "overview.spend_today")],
        repeats: vec![],
    });
    assert_eq!(
        desk.frame().len(),
        1,
        "before the overview arrives the field is blank"
    );
    assert_eq!(desk.faults, Vec::<String>::new());
    desk.store
        .apply(&[Change::Single {
            name: name("overview"),
            value: Value::record([("spend_today_cents", Value::Int(3507))]),
        }])
        .unwrap();
    desk.frame();
    assert_eq!(
        desk.faults,
        ["`cost.text` from `overview.spend_today`: the value has no such field"]
    );
    assert_eq!(
        desk.scene.field("cost", "text"),
        Some(&json!(FAILED)),
        "the cell says it failed; it is not blank"
    );

    // A field that is there and null is absent, not a mistake: it is drawn blank.
    desk.store
        .apply(&[Change::Single {
            name: name("overview"),
            value: Value::record([("spend_today", Value::Null)]),
        }])
        .unwrap();
    desk.frame();
    assert_eq!(
        (desk.scene.field("cost", "text"), desk.faults.len()),
        (Some(&json!("")), 0)
    );

    // The same inside a repeat: the one part fails, in every lane, and the others are drawn.
    let mut lanes = lanes();
    lanes.binds[1].from = From::parse(".tokens_total | thousands").unwrap();
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![],
        repeats: vec![lanes],
    });
    desk.store
        .apply(&[
            Change::Snapshot {
                name: name("lanes"),
                rows: vec![],
                total: 0,
                before: 0,
            },
            upsert("rook", 1, lane("rook", 1, 1)),
        ])
        .unwrap();
    desk.frame();
    assert_eq!(
        desk.faults,
        ["`toks.text` of `lane` from `.tokens_total | thousands`: the value has no such field"]
    );
    assert_eq!(
        desk.scene.field("lane-0-toks", "text"),
        Some(&json!(FAILED))
    );
    assert_eq!(
        desk.scene.field("lane-0-who", "text"),
        Some(&json!("◆ rook"))
    );
}

#[test]
fn a_title_can_say_how_many_rows_a_list_shows_of_how_many_there_are() {
    let mut formatters = formatters();
    formatters.add("lanes_title", |counts, view| {
        let (Some(Value::Int(total)), shown) = (counts.at(&["total"]), view.shown("lanes")) else {
            return Err("a collection read as a scalar has a total".into());
        };
        let text = match shown {
            Some(shown) if (shown as i64) < *total => format!("{shown} of {total} lanes"),
            _ => format!("{total} lanes"),
        };
        Ok(Formatted::Field(Json::String(text)))
    });
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![bind("title", "label", "text", "lanes | lanes_title")],
        repeats: vec![lanes()],
    });
    desk.engine = Engine::new(desk.engine_map(), formatters);
    let rows = ["a", "b", "c"]
        .iter()
        .enumerate()
        .map(|(at, who)| (name(who), SortKey::new(&[at as u8]), lane(who, 1, 1)))
        .collect();
    desk.store
        .apply(&[Change::Snapshot {
            name: name("lanes"),
            rows,
            total: 7,
            before: 0,
        }])
        .unwrap();
    desk.frame();
    assert_eq!(
        desk.scene.field("title", "text"),
        Some(&json!("3 of 7 lanes")),
        "three rows are held, seven are matched"
    );

    // The window shrinks. Nothing in the store changed; the title is formatted again.
    desk.fits.0.set(2);
    let commands = desk.frame();
    assert_eq!(
        desk.scene.field("title", "text"),
        Some(&json!("2 of 7 lanes"))
    );
    assert!(commands.contains(&json!({"op": "label", "id": "title", "text": "2 of 7 lanes"})));
    assert_eq!(desk.frame(), Vec::<Json>::new());

    // Every row the query matches fits: the title needs no "of".
    desk.fits.0.set(9);
    desk.store
        .apply(&[Change::Counts {
            name: name("lanes"),
            total: 3,
            before: 0,
        }])
        .unwrap();
    desk.frame();
    assert_eq!(desk.scene.field("title", "text"), Some(&json!("3 lanes")));
}

#[test]
fn a_collection_read_as_a_scalar_is_its_counts() {
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![
            bind("total", "label", "text", "lanes.total | thousands"),
            bind("before", "label", "text", "lanes.before"),
            bind("held", "label", "text", "lanes.held"),
        ],
        repeats: vec![],
    });
    let rows = vec![(name("a"), SortKey::new(&[1]), lane("a", 1, 1))];
    desk.store
        .apply(&[Change::Snapshot {
            name: name("lanes"),
            rows,
            total: 1204,
            before: 40,
        }])
        .unwrap();
    desk.frame();
    assert_eq!(desk.scene.field("total", "text"), Some(&json!("1,204")));
    assert_eq!(
        (
            desk.scene.field("before", "text"),
            desk.scene.field("held", "text")
        ),
        (Some(&json!(40)), Some(&json!(1)))
    );

    let mut wrong = Desk::new(BindMap {
        texts: vec![],
        binds: vec![bind("x", "label", "text", "lanes.rows")],
        repeats: vec![],
    });
    wrong
        .store
        .apply(&[Change::Snapshot {
            name: name("lanes"),
            rows: vec![],
            total: 0,
            before: 0,
        }])
        .unwrap();
    wrong.frame();
    assert_eq!(
        wrong.faults,
        ["`x.text` from `lanes.rows`: the value has no such field"],
        "a collection's counts are total, before and held, and nothing else"
    );
    assert_eq!(wrong.scene.field("x", "text"), Some(&json!(FAILED)));
}

#[test]
fn a_formatter_is_told_the_key_of_its_row_and_a_scalar_has_none() {
    let mut formatters = formatters();
    formatters.add("key_and_pick", |_, view| {
        let key = view.row_key().unwrap_or("no row");
        Ok(Formatted::Field(Json::String(format!(
            "{key}{}",
            if view.row_is("selected") { " *" } else { "" }
        ))))
    });
    let mut lanes = lanes();
    lanes.binds = vec![PartBind {
        part: "toks".into(),
        op: "label".into(),
        field: "text".into(),
        from: From::parse(". | key_and_pick").unwrap(),
        empty: None,
    }];
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![bind("title", "label", "text", "overview | key_and_pick")],
        repeats: vec![lanes],
    });
    desk.engine = Engine::new(desk.engine_map(), formatters);
    desk.store
        .apply(&[
            Change::Snapshot {
                name: name("lanes"),
                rows: vec![],
                total: 0,
                before: 0,
            },
            upsert("ag_rook", 1, lane("rook", 1, 1)),
            upsert("ag_vesper", 2, lane("vesper", 1, 1)),
            Change::Single {
                name: name("$selected"),
                value: Value::text("ag_vesper"),
            },
            Change::Single {
                name: name("overview"),
                value: Value::Int(1),
            },
        ])
        .unwrap();
    desk.frame();
    assert_eq!(
        desk.scene.field("lane-0-toks", "text"),
        Some(&json!("ag_rook"))
    );
    assert_eq!(
        desk.scene.field("lane-1-toks", "text"),
        Some(&json!("ag_vesper *"))
    );
    assert_eq!(
        desk.scene.field("title", "text"),
        Some(&json!("no row")),
        "a scalar is no row, whatever is selected"
    );
}

#[test]
fn a_value_its_formatter_refuses_fails_its_own_cell_and_the_rest_of_the_frame_is_drawn() {
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![
            bind("count", "label", "text", "overview.count | thousands"),
            bind("name", "label", "text", "overview.name"),
        ],
        repeats: vec![lanes()],
    });
    let bad_lane = Value::record([
        ("name", Value::Bool(true)),
        ("hue", Value::Int(1)),
        ("tokens", Value::Int(96000)),
    ]);
    desk.store
        .apply(&[
            Change::Single {
                name: name("overview"),
                value: Value::record([
                    ("count", Value::text("many")),
                    ("name", Value::text("tidewatch")),
                ]),
            },
            Change::Snapshot {
                name: name("lanes"),
                rows: vec![],
                total: 0,
                before: 0,
            },
            upsert("rook", 1, lane("rook", 0x7fe0c0, 182000)),
            upsert("vesper", 2, bad_lane),
        ])
        .unwrap();
    desk.frame();
    assert_eq!(
        desk.faults,
        [
            "`who.text` of `lane` from `. | lane_ident`: a lane has a name and a hue",
            "`count.text` from `overview.count | thousands`: `thousands` takes an integer, not text"
        ]
    );
    // The two cells that failed say so; everything else is as it should be.
    assert_eq!(desk.scene.field("count", "text"), Some(&json!(FAILED)));
    assert_eq!(desk.scene.field("lane-1-who", "text"), Some(&json!(FAILED)));
    assert_eq!(desk.scene.field("lane-1-who", "spans"), Some(&json!([])));
    assert_eq!(desk.scene.field("name", "text"), Some(&json!("tidewatch")));
    assert_eq!(
        desk.scene.field("lane-0-who", "text"),
        Some(&json!("◆ rook"))
    );
    assert_eq!(
        desk.scene.field("lane-1-toks", "text"),
        Some(&json!("96,000"))
    );
    // The scene took the frame, so nothing is stuck: the next frame has nothing to send.
    assert_eq!(desk.frame(), Vec::<Json>::new());
}

#[test]
fn a_feed_row_its_formatter_refuses_is_one_failed_line_among_the_others() {
    let mut desk = feed_desk();
    let bad = Change::Upsert {
        name: name("hands"),
        key: name("b"),
        sort: SortKey::new(&[2]),
        value: Value::record([("text", Value::Int(7))]),
    };
    desk.store
        .apply(&[
            Change::Snapshot {
                name: name("hands"),
                rows: vec![],
                total: 0,
                before: 0,
            },
            call("read", 1, false),
            bad,
            call("push", 3, false),
        ])
        .unwrap();
    desk.frame();
    assert_eq!(
        desk.scene.field("hands-list", "text"),
        Some(&json!(format!("ƒ read\n{FAILED}\nƒ push")))
    );
    assert_eq!(
        desk.faults,
        ["text block `hands-list` over `hands`: a feed row has text"]
    );
}

#[test]
fn where_a_surface_is_not_recorded_one_binding_says_so_and_the_quiet_stay_blank() {
    // Rule 10: the phrase stands once; a secondary binding marked quiet is blank, not an
    // echo. The loader keeps at least one voice a query.
    let map = BindMap {
        binds: vec![
            Bind {
                quiet_gap: true,
                ..bind("seq", "text-effect", "text", "ledger.seq")
            },
            bind("rest", "text-effect", "text", "ledger"),
        ],
        repeats: vec![],
        texts: vec![],
    };
    let mut desk = Desk::new(map);
    desk.store
        .apply(&[Change::NotRecorded {
            name: name("ledger"),
            surface: name("ledger"),
        }])
        .unwrap();
    assert_eq!(
        desk.frame(),
        [
            json!({"op": "text-effect", "id": "seq", "text": "", "spans": []}),
            json!({"op": "text-effect", "id": "rest", "text": "not recorded yet", "spans": []}),
        ]
    );
}

#[test]
fn a_field_that_is_not_text_takes_its_bindings_empty_and_one_without_is_refused() {
    let map = |empty: Option<Json>| BindMap {
        texts: vec![],
        binds: vec![Bind {
            empty,
            ..bind("bar", "progress", "value", "overview.used")
        }],
        repeats: vec![],
    };
    // Nothing has arrived, then the surface is not recorded, then the value is null.
    let mut desk = Desk::new(map(Some(json!(0))));
    assert_eq!(
        desk.frame(),
        [json!({"op": "progress", "id": "bar", "value": 0})]
    );
    desk.store
        .apply(&[Change::NotRecorded {
            name: name("overview"),
            surface: name("usage"),
        }])
        .unwrap();
    assert_eq!(
        desk.frame(),
        Vec::<Json>::new(),
        "still empty, so nothing is sent"
    );
    desk.store
        .apply(&[Change::Single {
            name: name("overview"),
            value: Value::record([("used", Value::Int(182))]),
        }])
        .unwrap();
    assert_eq!(
        desk.frame(),
        [json!({"op": "progress", "id": "bar", "value": 182})]
    );
    desk.store
        .apply(&[Change::Single {
            name: name("overview"),
            value: Value::record([("used", Value::Null)]),
        }])
        .unwrap();
    assert_eq!(
        desk.frame(),
        [json!({"op": "progress", "id": "bar", "value": 0})]
    );

    let desk = Desk::new(map(None));
    assert_eq!(desk.refused().to_string(), "`bar.value` from `overview.used`: the field is not text, and the binding does not say what is empty there");
}

#[test]
fn no_control_character_reaches_the_scene_through_any_kind_of_binding() {
    let hostile = "a\u{1b}[2Jb\nc\u{9b}d\u{0}";
    let mut formatters = formatters();
    formatters.add("as_object", |value, _| {
        let Value::Text(text) = value else {
            return Err("text".into());
        };
        Ok(Formatted::Field(
            json!({ "text": &**text, "parts": [&**text] }),
        ))
    });
    let mut desk = Desk::new(BindMap {
        texts: vec![],
        binds: vec![
            bind("plain", "label", "text", "overview.name"),
            bind("stock", "label", "text", "overview.name | text"),
            bind_or(
                "nested",
                "panel",
                "title",
                "overview.name | as_object",
                json!({}),
            ),
        ],
        repeats: vec![],
    });
    desk.engine = Engine::new(desk.engine_map(), formatters);
    desk.store
        .apply(&[Change::Single {
            name: name("overview"),
            value: Value::record([("name", Value::text(hostile))]),
        }])
        .unwrap();
    let sent = serde_json::to_string(&desk.frame()).unwrap();
    let cleaned = "a\u{fffd}[2Jb\u{fffd}c\u{fffd}d\u{fffd}";
    assert_eq!(desk.scene.field("plain", "text"), Some(&json!(cleaned)));
    assert_eq!(desk.scene.field("stock", "text"), Some(&json!(cleaned)));
    assert_eq!(
        desk.scene.field("nested", "title"),
        Some(&json!({ "text": cleaned, "parts": [cleaned] }))
    );
    // serde writes a control character as an escape beginning `\u00`; none is in what was sent.
    assert!(!sent.contains("\\u00") && !sent.contains("\\n"), "{sent}");
}
