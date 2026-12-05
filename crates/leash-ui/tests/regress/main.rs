//! Regression tests: one for every bug found in this crate, named for it, each the
//! reproduction as it was reported.

use std::sync::Arc;
use std::time::Instant;

use leash_ui::store::{Change, Entry, SortKey, Store, StoreError, Value};

fn name(text: &str) -> Arc<str> {
    Arc::from(text)
}

fn upsert(key: &str, value: i64) -> Change {
    Change::Upsert {
        name: name("rows"),
        key: name(key),
        sort: SortKey::new(&[1]),
        value: Value::Int(value),
    }
}

/// A store holding one row, `k` = 1, at version 1.
fn holding_k() -> Store {
    let mut store = Store::new();
    store
        .apply(&[Change::Snapshot {
            name: name("rows"),
            rows: vec![(name("k"), SortKey::new(&[1]), Value::Int(1))],
            total: 1,
            before: 0,
        }])
        .unwrap();
    assert_eq!(store.version(), 1);
    store
}

fn row_version(store: &Store, key: &str) -> u64 {
    let Some(Entry::Rows(rows)) = store.entry("rows") else {
        panic!("`rows` holds no rows")
    };
    rows.get(key).expect("the row is there").version
}

/// Review r4, finding 1: a delta that left a collection as it was still moved the version,
/// because a change was recorded step by step and never compared with where the delta ends.
#[test]
fn r4_1_a_delta_that_ends_where_it_began_changes_no_version() {
    let mut store = holding_k();
    assert_eq!(
        store.apply(&[upsert("k", 2), upsert("k", 1)]),
        Ok(1),
        "changed and changed back"
    );
    // The remove-and-replace form the Live API uses when a row moves in a window.
    assert_eq!(
        store.apply(&[
            Change::Remove {
                name: name("rows"),
                key: name("k")
            },
            upsert("k", 1)
        ]),
        Ok(1)
    );
    assert!(!store.changed_since("rows", 1));
    assert_eq!(
        row_version(&store, "k"),
        1,
        "and the row keeps the version of the delta that last changed it"
    );

    // A delta that changes one row and puts another back stamps only the first.
    store.apply(&[upsert("j", 5)]).unwrap();
    assert_eq!(
        store.apply(&[upsert("k", 9), upsert("j", 6), upsert("j", 5)]),
        Ok(3)
    );
    assert_eq!((row_version(&store, "k"), row_version(&store, "j")), (3, 2));
}

/// Review r4, finding 2: a name made and dropped in one delta counted as changed, though a
/// name that never held anything has not changed.
#[test]
fn r4_2_a_name_made_and_dropped_in_one_delta_has_not_changed() {
    let mut store = Store::new();
    assert_eq!(
        store.apply(&[
            Change::Single {
                name: name("x"),
                value: Value::Int(1)
            },
            Change::Drop { name: name("x") }
        ]),
        Ok(0)
    );
    assert!(!store.changed_since("x", 0));
    assert_eq!(store.entry("x"), None);
}

/// Review r4, finding 3: the same NaN applied twice moved the version, because NaN is not
/// equal to itself. No number that is not finite is let in.
#[test]
fn r4_3_a_number_that_is_not_finite_is_refused() {
    let mut store = holding_k();
    let before = store.clone();
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let nested = Value::record([(
            "cost",
            Value::List(vec![Value::Float(1.5), Value::Float(bad)]),
        )]);
        assert_eq!(
            store.apply(&[Change::Single {
                name: name("overview"),
                value: nested.clone()
            }]),
            Err(StoreError::NotFinite {
                step: 1,
                name: "overview".into()
            })
        );
        let row = Change::Upsert {
            name: name("rows"),
            key: name("n"),
            sort: SortKey::new(&[2]),
            value: nested.clone(),
        };
        assert_eq!(
            store.apply(&[upsert("k", 2), row]),
            Err(StoreError::NotFinite {
                step: 2,
                name: "rows".into()
            })
        );
        let snapshot = Change::Snapshot {
            name: name("rows"),
            rows: vec![(name("n"), SortKey::new(&[2]), nested)],
            total: 1,
            before: 0,
        };
        assert_eq!(
            store.apply(&[snapshot]),
            Err(StoreError::NotFinite {
                step: 1,
                name: "rows".into()
            })
        );
    }
    assert_eq!(store, before, "and a refused delta changes nothing");
    assert_eq!(
        StoreError::NotFinite {
            step: 2,
            name: "rows".into()
        }
        .to_string(),
        "step 2 of the delta gives `rows` a number that is not finite"
    );
}

/// Review r4, finding 4: building a snapshot looked each row up by a scan, so 16,000 rows
/// took two thirds of a second. It is one sort now. The store holds windows of a few hundred
/// rows; this is far past that, and the bound is fifty times what a sort needs, so the test
/// fails only if the work is quadratic again.
#[test]
fn r4_4_a_large_snapshot_is_not_quadratic() {
    let rows: Vec<(Arc<str>, SortKey, Value)> = (0..40_000u32)
        .rev()
        .map(|n| {
            (
                name(&format!("k{n:05}")),
                SortKey::new(&n.to_be_bytes()),
                Value::Int(i64::from(n)),
            )
        })
        .collect();
    let mut store = Store::new();
    let started = Instant::now();
    store
        .apply(&[Change::Snapshot {
            name: name("rows"),
            rows: rows.clone(),
            total: 40_000,
            before: 0,
        }])
        .unwrap();
    store
        .apply(&[Change::Snapshot {
            name: name("rows"),
            rows,
            total: 40_000,
            before: 0,
        }])
        .unwrap();
    let took = started.elapsed();
    let Some(Entry::Rows(held)) = store.entry("rows") else {
        panic!("`rows` holds no rows")
    };
    assert_eq!(held.rows().len(), 40_000);
    assert!(
        held.rows()
            .windows(2)
            .all(|pair| pair[0].sort < pair[1].sort),
        "the rows are in order"
    );
    assert_eq!(
        store.version(),
        1,
        "the same snapshot again changed nothing"
    );
    assert!(
        took.as_secs() < 5,
        "two snapshots of 40,000 rows took {took:?}"
    );
}

/// Review r4, finding 5: the memory of dropped names was never emptied, so a screen that
/// subscribes by selected agent kept one entry for every agent ever selected.
#[test]
fn r4_5_dropped_names_are_forgotten_once_every_binding_has_seen_them_go() {
    let mut store = Store::new();
    for (at, agent) in ["rook", "vesper", "juno"].iter().enumerate() {
        store
            .apply(&[Change::Single {
                name: name(agent),
                value: Value::Int(1),
            }])
            .unwrap();
        store.apply(&[Change::Drop { name: name(agent) }]).unwrap();
        assert_eq!(store.version(), 2 * (at as u64 + 1));
    }
    assert!(store.changed_since("rook", 1) && store.changed_since("juno", 5));
    // Every binding has looked at version 4: what was dropped at or before it is forgotten.
    store.forget_dropped(4);
    assert!(!store.changed_since("rook", 1) && !store.changed_since("vesper", 3));
    assert!(
        store.changed_since("juno", 5),
        "a name dropped after that is still known to have gone"
    );
    store.forget_dropped(6);
    assert!(!store.changed_since("juno", 5));
    assert_eq!(store.version(), 6, "forgetting is not a change");
}

/// Review r7 of the binding engine and the loader. Each test is the finding's reproduction,
/// made through the crate's public interface.
mod r7 {
    use std::sync::Arc;

    use leash_ui::bind::engine::{
        Bind, BindMap, Engine, Formatted, Formatters, Layout, Repeat, Templates, FAILED,
    };
    use leash_ui::bind::load::Screen;
    use leash_ui::bind::path::From;
    use leash_ui::store::{Change, Store, Value};
    use serde_json::{json, Value as Json};

    /// No templates and no room: these tests bind scalars only.
    struct NoScene;

    impl Templates for NoScene {
        fn expand(&self, _: &str, _: &str, _: &str, _: usize) -> Result<Vec<Json>, String> {
            Err("there are no templates here".into())
        }
    }

    impl Layout for NoScene {
        fn capacity(&self, _: &Repeat) -> usize {
            0
        }

        fn area(&self, _: &str) -> (usize, usize) {
            (0, 0)
        }
    }

    fn bind(element: &str, op: &str, field: &str, from: &str, empty: Option<Json>) -> Bind {
        Bind {
            element: element.into(),
            op: op.into(),
            field: field.into(),
            from: From::parse(from).unwrap(),
            empty,
            reads: vec![],
            quiet_gap: false,
        }
    }

    fn engine(binds: Vec<Bind>, formatters: Formatters) -> Engine {
        Engine::new(
            BindMap {
                binds,
                repeats: vec![],
                texts: vec![],
            },
            formatters,
        )
    }

    /// One frame: the commands sent and the faults reported.
    fn frame(engine: &mut Engine, store: &Store) -> (Vec<Json>, Vec<String>) {
        let batch = engine
            .evaluate(store, &NoScene, &NoScene)
            .expect("the frame is worked out");
        let out = (
            batch.commands.clone(),
            batch.faults.iter().map(|fault| fault.to_string()).collect(),
        );
        engine.commit(batch);
        out
    }

    fn overview(fields: Vec<(&str, Value)>) -> Change {
        Change::Single {
            name: Arc::from("overview"),
            value: Value::record(fields),
        }
    }

    const SCENE: &str = r#"{"size":[40,10],"steps":[
{"op":"box","id":"lanes","kind":"column"},
{"op":"plot","id":"spark","parent":"lanes"},
{"op":"label","id":"title","parent":"lanes","text":"sample"}
]}"#;
    const PACK: &str = r#"{"format":"nocturne.pack.v1","name":"p","title":"P","version":"1","description":"d","components":[
{"name":"lane","title":"Lane","description":"d","size":[40,2],"params":{"slot":{"default":0,"help":"position"}},
 "commands":[{"op":"box","id":"$id"},{"op":"text-effect","id":"$id-who","parent":"$id"}]}]}"#;

    fn faults(map: &str) -> Vec<String> {
        match Screen::load(SCENE, Some(PACK), map, &Formatters::stock()) {
            Ok(_) => Vec::new(),
            Err(faults) => faults.iter().map(|fault| fault.to_string()).collect(),
        }
    }

    /// Finding 1: with no value, the engine sent null to a field that is not text. The scene
    /// refuses null for a plot's data or a colour, the frame is one transaction, and so the
    /// screen stopped for good. A binding to such a field now says what is empty there, the
    /// loader refuses one that does not, and that value is what is sent.
    #[test]
    fn r7_1_a_field_that_is_not_text_is_never_sent_null() {
        let mut engine = engine(
            vec![
                bind(
                    "spark",
                    "plot",
                    "data",
                    "overview.activity",
                    Some(json!([])),
                ),
                bind(
                    "spark",
                    "plot",
                    "foreground",
                    "overview.ink",
                    Some(json!("#00000000")),
                ),
            ],
            Formatters::stock(),
        );
        let mut store = Store::new();
        let (commands, _) = frame(&mut engine, &store);
        assert_eq!(
            commands,
            [json!({"op": "plot", "id": "spark", "data": [], "foreground": "#00000000"})],
            "before anything arrives"
        );
        store
            .apply(&[overview(vec![
                ("activity", Value::Null),
                ("ink", Value::Null),
            ])])
            .unwrap();
        let (commands, _) = frame(&mut engine, &store);
        assert!(
            commands.is_empty(),
            "a row without the value: still what the binding says is empty, so nothing to send"
        );
        assert!(!serde_json::to_string(&commands).unwrap().contains("null"));

        let map = "[query.overview]\nask = \"PackOverview\"\n[[bind]]\nelement = \"spark\"\nfield = \"data\"\nfrom = \"overview.activity\"\n";
        assert_eq!(
            faults(map),
            ["bind 1 (spark.data): binds `data`, which is not text, and does not say what it takes when there is no value: add `empty = …`"]
        );
        assert_eq!(faults(&format!("{map}empty = []\n")), Vec::<String>::new());
    }

    /// Finding 2: control characters reached the scene through a plain field. Coloured lines
    /// were cleaned; the stock `text` formatter and a binding with no formatter were not.
    #[test]
    fn r7_2_control_characters_do_not_reach_the_scene_through_a_plain_field() {
        let mut engine = engine(
            vec![
                bind("a", "label", "text", "overview.name | text", None),
                bind("b", "label", "text", "overview.name", None),
            ],
            Formatters::stock(),
        );
        let mut store = Store::new();
        store
            .apply(&[overview(vec![(
                "name",
                Value::text("a\u{1b}[2Jb\nc\u{9b}d"),
            )])])
            .unwrap();
        let (commands, faults) = frame(&mut engine, &store);
        let cleaned = "a\u{fffd}[2Jb\u{fffd}c\u{fffd}d";
        assert_eq!(
            commands,
            [
                json!({"op": "label", "id": "a", "text": cleaned}),
                json!({"op": "label", "id": "b", "text": cleaned})
            ]
        );
        assert!(faults.is_empty());
    }

    /// Finding 3: one value a formatter refused stopped the whole screen, so nothing else was
    /// drawn either. It now fails its own cell and is reported; the rest is drawn.
    #[test]
    fn r7_3_one_refused_value_fails_one_cell_and_the_rest_is_drawn() {
        let mut formatters = Formatters::stock();
        formatters.add("who", |value, _| match value {
            Value::Text(name) => Ok(Formatted::Field(Json::String(format!("@{name}")))),
            other => Err(format!("a name is text, not {}", other.kind())),
        });
        let mut engine = engine(
            vec![
                bind("who", "label", "text", "overview.who | who", None),
                bind("pack", "label", "text", "overview.pack", None),
            ],
            formatters,
        );
        let mut store = Store::new();
        store
            .apply(&[overview(vec![
                ("who", Value::Bool(true)),
                ("pack", Value::text("tidewatch")),
            ])])
            .unwrap();
        let (commands, faults) = frame(&mut engine, &store);
        assert_eq!(
            commands,
            [
                json!({"op": "label", "id": "who", "text": FAILED}),
                json!({"op": "label", "id": "pack", "text": "tidewatch"})
            ]
        );
        assert_eq!(
            faults,
            ["`who.text` from `overview.who | who`: a name is text, not a boolean"]
        );
        // The frame was taken, so the screen is not stuck on it.
        assert!(frame(&mut engine, &store).0.is_empty());
    }

    /// Finding 4: a field bound twice inside a repeat was accepted; the check covered scalar
    /// bindings and text blocks only.
    #[test]
    fn r7_4_a_field_bound_twice_inside_a_repeat_is_refused() {
        let map = "[query.lanes]\nask = \"PackLanes\"\n[[repeat]]\ntemplate = \"lane\"\ninto = \"lanes\"\nover = \"lanes\"\n\
                   [[repeat.bind]]\npart = \"who\"\nfield = \"text\"\nfrom = \".name\"\n\
                   [[repeat.bind]]\npart = \"who\"\nfield = \"text\"\nfrom = \".role\"\n";
        assert_eq!(
            faults(map),
            ["repeat 1 (lane): `who.text` is bound 2 times"]
        );
    }

    /// Finding 7: `window = "not a variable"` was accepted, and would have been looked up as
    /// a view variable that can never exist.
    #[test]
    fn r7_7_a_window_that_is_not_a_view_variable_is_refused() {
        let map = "[query.lanes]\nask = \"PackLanes\"\nwindow = \"not a variable\"\n";
        assert_eq!(faults(map), ["query `lanes`: `window` names a view variable, as `$name`, and `not a variable` is not one"]);
        assert_eq!(
            faults("[query.lanes]\nask = \"PackLanes\"\nwindow = \"$lanes_window\"\n"),
            Vec::<String>::new()
        );
    }
}

/// Found by the first end-to-end render against the real daemon, whose strict check allows no
/// fault: the Agent screen's context bar reads `agent.context.used_tokens`, the daemon had no
/// context figure and sent `context: null`, and the engine called a path through that null a
/// path that leads nowhere.
mod end_to_end {
    use std::sync::Arc;

    use leash_ui::bind::engine::{Bind, BindMap, Engine, Formatters, Layout, Repeat, Templates};
    use leash_ui::bind::path::From;
    use leash_ui::store::{Change, Store, Value};
    use serde_json::{json, Value as Json};

    struct NoScene;

    impl Templates for NoScene {
        fn expand(&self, _: &str, _: &str, _: &str, _: usize) -> Result<Vec<Json>, String> {
            Err("there are no templates here".into())
        }
    }

    impl Layout for NoScene {
        fn capacity(&self, _: &Repeat) -> usize {
            0
        }

        fn area(&self, _: &str) -> (usize, usize) {
            (0, 0)
        }
    }

    #[test]
    fn e2e_1_a_path_through_an_absent_record_is_absent_not_a_fault() {
        let bind = |field: &str, from: &str, empty: i64| Bind {
            element: "who-ctx-bar".into(),
            op: "progress".into(),
            field: field.into(),
            from: From::parse(from).unwrap(),
            empty: Some(json!(empty)),
            reads: vec![],
            quiet_gap: false,
        };
        let map = BindMap {
            binds: vec![
                bind("value", "agent.context.used_tokens", 0),
                bind("maximum", "agent.context.limit_tokens", 1),
            ],
            repeats: vec![],
            texts: vec![],
        };
        let mut engine = Engine::new(map, Formatters::stock());
        let mut store = Store::new();
        let agent = |context: Value| Change::Single {
            name: Arc::from("agent"),
            value: Value::record([("context", context)]),
        };

        store.apply(&[agent(Value::Null)]).unwrap();
        let batch = engine
            .evaluate(&store, &NoScene, &NoScene)
            .expect("the frame is worked out");
        assert!(
            batch.faults.is_empty(),
            "an absent context is not a fault: {:?}",
            batch.faults
        );
        assert_eq!(
            batch.commands,
            [json!({"op": "progress", "id": "who-ctx-bar", "value": 0, "maximum": 1})]
        );
        engine.commit(batch);

        // When the daemon knows the context, the bar shows it.
        store
            .apply(&[agent(Value::record([
                ("used_tokens", Value::Int(182_000)),
                ("limit_tokens", Value::Int(1_000_000)),
            ]))])
            .unwrap();
        let batch = engine
            .evaluate(&store, &NoScene, &NoScene)
            .expect("the frame is worked out");
        assert_eq!(
            batch.commands,
            [
                json!({"op": "progress", "id": "who-ctx-bar", "value": 182_000, "maximum": 1_000_000})
            ]
        );
        engine.commit(batch);

        // A context that is there and lacks the field is still a mistake in the map.
        store
            .apply(&[agent(Value::record([("used", Value::Int(1))]))])
            .unwrap();
        let batch = engine
            .evaluate(&store, &NoScene, &NoScene)
            .expect("the frame is worked out");
        assert_eq!(batch.faults.len(), 2, "{:?}", batch.faults);
    }
}
