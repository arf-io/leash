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
