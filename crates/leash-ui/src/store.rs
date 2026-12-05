//! The reactive store: what the front end knows, and what changed since a binding last looked.
//!
//! A screen declares the Live API queries it depends on and gives each a name. The store holds
//! one **entry** a name: a single value, a keyed and ordered collection of rows, or the stated
//! fact that the daemon does not record that surface yet. Entries change only by
//! [`Store::apply`], which takes one delta and applies it whole or not at all, so a frame never
//! sees half of a change.
//!
//! The store holds windows, not collections: a collection's rows here are the ones a screen
//! asked for, a few hundred at most, however many the query matches. A delta costs time in
//! proportion to the windows it touches.
//!
//! Nothing here blocks, reads a clock or talks to anything. Deltas are handed in by whoever
//! received them, between two frames. Every change is stamped with a version that only grows;
//! a binding remembers the version it last drew and asks [`Store::changed_since`]. That is all
//! "re-evaluate only the bindings that read it" needs, and it makes the store a pure function
//! of the deltas applied to it (INV-23).

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

/// A value in the store. Rows arrive from the Live API as records of these.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(Arc<str>),
    List(Vec<Value>),
    Record(BTreeMap<Arc<str>, Value>),
}

impl Value {
    /// A text value.
    pub fn text(text: &str) -> Value {
        Value::Text(text.into())
    }

    /// A record from its fields.
    pub fn record<'a>(fields: impl IntoIterator<Item = (&'a str, Value)>) -> Value {
        Value::Record(
            fields
                .into_iter()
                .map(|(name, value)| (Arc::from(name), value))
                .collect(),
        )
    }

    /// A value from JSON, as rows arrive from the Live API. A whole number is an integer and
    /// any other number a float; a number JSON can carry but an `f64` cannot is null.
    pub fn from_json(json: &serde_json::Value) -> Value {
        match json {
            serde_json::Value::Null => Value::Null,
            serde_json::Value::Bool(flag) => Value::Bool(*flag),
            serde_json::Value::Number(number) => match (number.as_i64(), number.as_f64()) {
                (Some(whole), _) => Value::Int(whole),
                (None, Some(float)) if float.is_finite() => Value::Float(float),
                _ => Value::Null,
            },
            serde_json::Value::String(text) => Value::text(text),
            serde_json::Value::Array(items) => {
                Value::List(items.iter().map(Value::from_json).collect())
            }
            serde_json::Value::Object(fields) => Value::Record(
                fields
                    .iter()
                    .map(|(name, value)| (Arc::from(name.as_str()), Value::from_json(value)))
                    .collect(),
            ),
        }
    }

    /// The value at a path of field names and list positions below this one.
    pub fn at(&self, path: &[&str]) -> Option<&Value> {
        path.iter().try_fold(self, |value, step| match value {
            Value::Record(fields) => fields.get(*step),
            Value::List(items) => step
                .parse::<usize>()
                .ok()
                .and_then(|index| items.get(index)),
            _ => None,
        })
    }

    /// The value at a path, where a null on the way is the answer. An optional record that is
    /// absent makes everything under it absent: `context.used_tokens` of an agent whose
    /// context is not known is null, not a mistake. `None` only where a record that is there
    /// has no such field, or a list no such position.
    pub fn through(&self, path: &[&str]) -> Option<&Value> {
        let mut value = self;
        for step in path {
            value = match value {
                Value::Null => return Some(value),
                Value::Record(fields) => fields.get(*step)?,
                Value::List(items) => step
                    .parse::<usize>()
                    .ok()
                    .and_then(|index| items.get(index))?,
                _ => return None,
            };
        }
        Some(value)
    }

    /// Whether every number in the value is finite. A NaN is not equal to itself, so a store
    /// holding one could not tell that nothing changed; none is let in.
    pub fn is_finite(&self) -> bool {
        match self {
            Value::Float(number) => number.is_finite(),
            Value::List(items) => items.iter().all(Value::is_finite),
            Value::Record(fields) => fields.values().all(Value::is_finite),
            _ => true,
        }
    }

    /// What kind of value this is, for messages.
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "a boolean",
            Value::Int(_) => "an integer",
            Value::Float(_) => "a number",
            Value::Text(_) => "text",
            Value::List(_) => "a list",
            Value::Record(_) => "a record",
        }
    }
}

/// A row's place in its collection. Rows are ordered by sort key, then by key, so the order
/// is total whatever the server sends.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SortKey(pub Box<[u8]>);

impl SortKey {
    pub fn new(bytes: &[u8]) -> SortKey {
        SortKey(bytes.into())
    }
}

/// One row of a collection.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: Arc<str>,
    pub sort: SortKey,
    pub value: Value,
    /// The store version at which this row last changed.
    pub version: u64,
}

/// A keyed, ordered collection: the rows of a window, and where the window sits.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rows {
    rows: Vec<Row>,
    /// Rows the query matches in all, inside the window or not.
    pub total: u64,
    /// Rows the query matches before the first row of the window.
    pub before: u64,
}

impl Rows {
    /// The rows of the window, in order.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn get(&self, key: &str) -> Option<&Row> {
        self.rows.iter().find(|row| &*row.key == key)
    }

    /// Rows from a snapshot, in order. `None` names a key that is given twice.
    fn from_snapshot(
        given: &[(Arc<str>, SortKey, Value)],
        total: u64,
        before: u64,
        version: u64,
    ) -> Result<Rows, Arc<str>> {
        let mut keys: Vec<&Arc<str>> = given.iter().map(|(key, _, _)| key).collect();
        keys.sort();
        if let Some(pair) = keys.windows(2).find(|pair| pair[0] == pair[1]) {
            return Err(pair[0].clone());
        }
        let mut rows: Vec<Row> = given
            .iter()
            .map(|(key, sort, value)| Row {
                key: key.clone(),
                sort: sort.clone(),
                value: value.clone(),
                version,
            })
            .collect();
        rows.sort_by(|a, b| (&a.sort, &a.key).cmp(&(&b.sort, &b.key)));
        Ok(Rows {
            rows,
            total,
            before,
        })
    }

    /// Give every row that is as it was in `old` the version it had there, so a row is
    /// stamped only by a delta that really changed it.
    fn keep_versions_of(&mut self, old: &Rows) {
        let was: BTreeMap<&str, &Row> = old.rows.iter().map(|row| (&*row.key, row)).collect();
        for row in &mut self.rows {
            if let Some(old) = was
                .get(&*row.key)
                .filter(|old| old.sort == row.sort && old.value == row.value)
            {
                row.version = old.version;
            }
        }
    }

    fn position(&self, key: &str) -> Option<usize> {
        self.rows.iter().position(|row| &*row.key == key)
    }

    /// Add a row, or replace the row with that key.
    fn upsert(&mut self, key: Arc<str>, sort: SortKey, value: Value, version: u64) {
        if let Some(at) = self.position(&key) {
            self.rows.remove(at);
        }
        let at = self
            .rows
            .partition_point(|row| (&row.sort, &row.key) < (&sort, &key));
        self.rows.insert(
            at,
            Row {
                key,
                sort,
                value,
                version,
            },
        );
    }
}

/// What a name holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// One value, replaced whole.
    Single(Value),
    /// A window of a keyed, ordered collection.
    Rows(Rows),
    /// The daemon does not record this yet. Shown as such; never as empty (SPEC P3).
    NotRecorded { surface: Arc<str> },
}

/// One step of a delta.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// Set a name to a single value.
    Single { name: Arc<str>, value: Value },
    /// Set a name to a collection: a snapshot. Rows may come in any order.
    Snapshot {
        name: Arc<str>,
        rows: Vec<(Arc<str>, SortKey, Value)>,
        total: u64,
        before: u64,
    },
    /// Add a row to a collection, or replace the row with that key.
    Upsert {
        name: Arc<str>,
        key: Arc<str>,
        sort: SortKey,
        value: Value,
    },
    /// Take a row out of a collection.
    Remove { name: Arc<str>, key: Arc<str> },
    /// Move a collection's window counts.
    Counts {
        name: Arc<str>,
        total: u64,
        before: u64,
    },
    /// Mark a name as not recorded by this daemon.
    NotRecorded { name: Arc<str>, surface: Arc<str> },
    /// Forget a name: its query is no longer subscribed.
    Drop { name: Arc<str> },
}

/// Why a delta was refused. The store is unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// A row change for a name that holds no collection.
    NotRows {
        step: usize,
        name: String,
        holds: &'static str,
    },
    /// A remove of a row that is not there. The server and the store disagree; the
    /// subscription must be taken again from a snapshot rather than patched over.
    NoSuchRow {
        step: usize,
        name: String,
        key: String,
    },
    /// A snapshot that gives one key twice.
    KeyTwice {
        step: usize,
        name: String,
        key: String,
    },
    /// A value holding a number that is not finite.
    NotFinite { step: usize, name: String },
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::NotRows { step, name, holds } => {
                write!(
                    f,
                    "step {step} of the delta changes a row of `{name}`, which holds {holds}"
                )
            }
            StoreError::NoSuchRow { step, name, key } => {
                write!(f, "step {step} of the delta removes row `{key}` of `{name}`, which has no such row")
            }
            StoreError::KeyTwice { step, name, key } => {
                write!(
                    f,
                    "step {step} of the delta gives row `{key}` of `{name}` twice"
                )
            }
            StoreError::NotFinite { step, name } => {
                write!(
                    f,
                    "step {step} of the delta gives `{name}` a number that is not finite"
                )
            }
        }
    }
}

impl std::error::Error for StoreError {}

impl Change {
    /// The name this step changes.
    pub fn name(&self) -> &Arc<str> {
        match self {
            Change::Single { name, .. }
            | Change::Snapshot { name, .. }
            | Change::Upsert { name, .. }
            | Change::Remove { name, .. }
            | Change::Counts { name, .. }
            | Change::NotRecorded { name, .. }
            | Change::Drop { name } => name,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Held {
    entry: Entry,
    /// The store version at which anything under this name last changed.
    version: u64,
}

/// The store.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Store {
    version: u64,
    held: BTreeMap<Arc<str>, Held>,
    /// Names that were dropped, and when, so a binding that drew one learns it has gone.
    dropped: BTreeMap<Arc<str>, u64>,
}

impl Store {
    pub fn new() -> Store {
        Store::default()
    }

    /// The version of the last delta that changed anything. Zero for a new store.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// What a name holds, or `None` when nothing has arrived for it.
    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.held.get(name).map(|held| &held.entry)
    }

    /// The names that hold something, in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.held.keys().map(|name| &**name)
    }

    /// Whether anything under a name changed after version `seen`. A name that never held
    /// anything has not changed; a name dropped after `seen` has.
    pub fn changed_since(&self, name: &str, seen: u64) -> bool {
        match self.held.get(name) {
            Some(held) => held.version > seen,
            None => self.dropped.get(name).is_some_and(|&at| at > seen),
        }
    }

    /// Whether a view variable (a name beginning with `$`) was dropped after version `seen`.
    pub fn dropped_view_since(&self, seen: u64) -> bool {
        self.dropped
            .iter()
            .any(|(name, &at)| name.starts_with('$') && at > seen)
    }

    /// Apply one delta, whole or not at all, and return the store's version after it.
    ///
    /// What counts is where the delta ends, not the steps it took: a delta that leaves a name
    /// as it was (the same rows again, a row removed and given back, a name made and dropped)
    /// changes no version, so nothing is drawn again for it.
    pub fn apply(&mut self, delta: &[Change]) -> Result<u64, StoreError> {
        let version = self.version + 1;
        // Work on copies of the names the delta touches; commit only when every step is in.
        let mut work: BTreeMap<Arc<str>, Option<Entry>> = BTreeMap::new();
        for (index, change) in delta.iter().enumerate() {
            let name = change.name();
            let slot = work
                .entry(name.clone())
                .or_insert_with(|| self.held.get(name).map(|held| held.entry.clone()));
            step(slot, index + 1, change, version)?;
        }
        let mut changed = Vec::new();
        for (name, mut slot) in work {
            let old = self.held.get(&name).map(|held| &held.entry);
            if let (Some(Entry::Rows(old)), Some(Entry::Rows(new))) = (old, slot.as_mut()) {
                new.keep_versions_of(old);
            }
            if old != slot.as_ref() {
                changed.push((name, slot));
            }
        }
        if changed.is_empty() {
            return Ok(self.version);
        }
        self.version = version;
        for (name, slot) in changed {
            match slot {
                Some(entry) => {
                    self.dropped.remove(&name);
                    self.held.insert(name, Held { entry, version });
                }
                None => {
                    self.held.remove(&name);
                    self.dropped.insert(name, version);
                }
            }
        }
        Ok(version)
    }

    /// Forget the names dropped at or before version `seen`. The store remembers a dropped
    /// name so that a binding which drew it learns it has gone; once every binding has
    /// looked at version `seen`, the host calls this, and the memory does not grow with every
    /// name a screen ever subscribed to.
    pub fn forget_dropped(&mut self, seen: u64) {
        self.dropped.retain(|_, at| *at > seen);
    }
}

/// Apply one step to the working copy of its name.
fn step(
    slot: &mut Option<Entry>,
    index: usize,
    change: &Change,
    version: u64,
) -> Result<(), StoreError> {
    let holds = match slot {
        None => "nothing",
        Some(Entry::Single(_)) => "a single value",
        Some(Entry::Rows(_)) => "rows",
        Some(Entry::NotRecorded { .. }) => "a surface that is not recorded",
    };
    let name = || change.name().to_string();
    let not_rows = || StoreError::NotRows {
        step: index,
        name: name(),
        holds,
    };
    let finite = |value: &Value| {
        if value.is_finite() {
            Ok(())
        } else {
            Err(StoreError::NotFinite {
                step: index,
                name: name(),
            })
        }
    };
    match change {
        Change::Single { value, .. } => {
            finite(value)?;
            *slot = Some(Entry::Single(value.clone()));
        }
        Change::NotRecorded { surface, .. } => {
            *slot = Some(Entry::NotRecorded {
                surface: surface.clone(),
            })
        }
        Change::Drop { .. } => *slot = None,
        Change::Snapshot {
            rows,
            total,
            before,
            ..
        } => {
            rows.iter().try_for_each(|(_, _, value)| finite(value))?;
            let rows = Rows::from_snapshot(rows, *total, *before, version).map_err(|key| {
                StoreError::KeyTwice {
                    step: index,
                    name: name(),
                    key: key.to_string(),
                }
            })?;
            *slot = Some(Entry::Rows(rows));
        }
        Change::Upsert {
            key, sort, value, ..
        } => {
            finite(value)?;
            let Some(Entry::Rows(rows)) = slot else {
                return Err(not_rows());
            };
            rows.upsert(key.clone(), sort.clone(), value.clone(), version);
        }
        Change::Remove { key, .. } => {
            let Some(Entry::Rows(rows)) = slot else {
                return Err(not_rows());
            };
            let at = rows.position(key).ok_or_else(|| StoreError::NoSuchRow {
                step: index,
                name: name(),
                key: key.to_string(),
            })?;
            rows.rows.remove(at);
        }
        Change::Counts { total, before, .. } => {
            let Some(Entry::Rows(rows)) = slot else {
                return Err(not_rows());
            };
            (rows.total, rows.before) = (*total, *before);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str) -> Arc<str> {
        Arc::from(text)
    }

    fn upsert(collection: &str, key: &str, sort: u8, value: i64) -> Change {
        Change::Upsert {
            name: name(collection),
            key: name(key),
            sort: SortKey::new(&[sort]),
            value: Value::Int(value),
        }
    }

    fn remove(collection: &str, key: &str) -> Change {
        Change::Remove {
            name: name(collection),
            key: name(key),
        }
    }

    fn snapshot(collection: &str, rows: &[(&str, u8, i64)]) -> Change {
        Change::Snapshot {
            name: name(collection),
            rows: rows
                .iter()
                .map(|&(key, sort, value)| (name(key), SortKey::new(&[sort]), Value::Int(value)))
                .collect(),
            total: rows.len() as u64,
            before: 0,
        }
    }

    /// The rows of a collection as (key, sort, value, version).
    fn rows(store: &Store, collection: &str) -> Vec<(String, u8, i64, u64)> {
        let Some(Entry::Rows(rows)) = store.entry(collection) else {
            panic!("`{collection}` holds no rows")
        };
        rows.rows()
            .iter()
            .map(|row| {
                let Value::Int(value) = row.value else {
                    panic!("rows in these tests are integers")
                };
                (row.key.to_string(), row.sort.0[0], value, row.version)
            })
            .collect()
    }

    fn row(key: &str, sort: u8, value: i64, version: u64) -> (String, u8, i64, u64) {
        (key.to_string(), sort, value, version)
    }

    #[test]
    fn a_value_is_read_by_path_through_records_and_lists() {
        let lane = Value::record([
            ("name", Value::text("rook")),
            ("live", Value::Bool(true)),
            ("activity", Value::List(vec![Value::Int(2), Value::Int(4)])),
            (
                "model",
                Value::record([
                    ("id", Value::text("opus-5.5")),
                    ("cost", Value::Float(14.9)),
                    ("limit", Value::Null),
                ]),
            ),
        ]);
        assert_eq!(lane.at(&[]), Some(&lane));
        assert_eq!(lane.at(&["name"]), Some(&Value::text("rook")));
        assert_eq!(lane.at(&["model", "id"]), Some(&Value::text("opus-5.5")));
        assert_eq!(lane.at(&["activity", "1"]), Some(&Value::Int(4)));
        assert_eq!(lane.at(&["activity", "2"]), None);
        assert_eq!(lane.at(&["activity", "first"]), None);
        assert_eq!(
            lane.at(&["name", "length"]),
            None,
            "text has nothing below it"
        );
        assert_eq!(lane.at(&["nope"]), None);
        let kinds =
            ["name", "live", "activity", "model"].map(|field| lane.at(&[field]).unwrap().kind());
        assert_eq!(kinds, ["text", "a boolean", "a list", "a record"]);
        assert_eq!(lane.at(&["model", "cost"]).unwrap().kind(), "a number");
        assert_eq!(lane.at(&["model", "limit"]).unwrap().kind(), "null");
        assert_eq!(Value::Int(1).kind(), "an integer");
    }

    #[test]
    fn a_value_is_made_from_json_with_whole_numbers_as_integers() {
        let json: serde_json::Value =
            serde_json::from_str(r#"{"name":"rook","ordinal":0,"cost":14.9,"live":true,"cell":null,"activity":[2,4],"big":18446744073709551615}"#).unwrap();
        let value = Value::from_json(&json);
        assert_eq!(value.at(&["name"]), Some(&Value::text("rook")));
        assert_eq!(value.at(&["ordinal"]), Some(&Value::Int(0)));
        assert_eq!(value.at(&["cost"]), Some(&Value::Float(14.9)));
        assert_eq!(value.at(&["live"]), Some(&Value::Bool(true)));
        assert_eq!(value.at(&["cell"]), Some(&Value::Null));
        assert_eq!(value.at(&["activity", "1"]), Some(&Value::Int(4)));
        assert_eq!(
            value.at(&["big"]),
            Some(&Value::Float(18446744073709551615.0)),
            "past i64 it is a float"
        );
        assert!(value.is_finite());
    }

    #[test]
    fn a_path_through_a_null_is_null_and_a_field_that_is_not_there_is_nothing() {
        let agent = Value::record([
            ("context", Value::Null),
            (
                "spend",
                Value::record([("usd_micros", Value::Int(14_900_000))]),
            ),
            ("activity", Value::List(vec![Value::Int(2)])),
        ]);
        assert_eq!(
            agent.through(&["context", "used_tokens"]),
            Some(&Value::Null),
            "absent, with everything under it"
        );
        assert_eq!(
            agent.through(&["context", "limits", "relay"]),
            Some(&Value::Null)
        );
        assert_eq!(
            agent.through(&["spend", "usd_micros"]),
            Some(&Value::Int(14_900_000))
        );
        assert_eq!(
            agent.through(&["spend", "cents"]),
            None,
            "the record is there and has no such field"
        );
        assert_eq!(agent.through(&["activity", "3"]), None);
        assert_eq!(
            agent.through(&["spend", "usd_micros", "more"]),
            None,
            "a number has nothing under it"
        );
        assert_eq!(agent.through(&[]), Some(&agent));
        // `at` stays strict: it is the plain lookup.
        assert_eq!(agent.at(&["context", "used_tokens"]), None);
    }

    #[test]
    fn a_new_store_holds_nothing_at_version_zero() {
        let store = Store::new();
        assert_eq!(store.version(), 0);
        assert_eq!(store.entry("pack"), None);
        assert_eq!(store.names().count(), 0);
        assert!(!store.changed_since("pack", 0));
    }

    #[test]
    fn a_single_value_is_replaced_whole_and_the_same_value_again_changes_nothing() {
        let mut store = Store::new();
        let set = |value: i64| {
            [Change::Single {
                name: name("overview"),
                value: Value::Int(value),
            }]
        };
        assert_eq!(store.apply(&set(1)), Ok(1));
        assert_eq!(store.entry("overview"), Some(&Entry::Single(Value::Int(1))));
        assert_eq!(
            store.apply(&set(1)),
            Ok(1),
            "the same value again is not a change"
        );
        assert!(store.changed_since("overview", 0) && !store.changed_since("overview", 1));
        assert_eq!(store.apply(&set(2)), Ok(2));
        assert!(store.changed_since("overview", 1));
        assert_eq!(store.names().collect::<Vec<_>>(), ["overview"]);
    }

    #[test]
    fn rows_are_kept_in_sort_order_then_key_order_whatever_order_they_arrive_in() {
        let mut store = Store::new();
        store
            .apply(&[snapshot(
                "lanes",
                &[
                    ("rook", 2, 10),
                    ("moss", 9, 30),
                    ("juno", 2, 20),
                    ("wren", 1, 40),
                ],
            )])
            .unwrap();
        assert_eq!(
            rows(&store, "lanes"),
            [
                row("wren", 1, 40, 1),
                row("juno", 2, 20, 1),
                row("rook", 2, 10, 1),
                row("moss", 9, 30, 1)
            ]
        );
        let Some(Entry::Rows(lanes)) = store.entry("lanes") else {
            panic!()
        };
        assert_eq!((lanes.total, lanes.before), (4, 0));
        assert_eq!(
            lanes.get("juno").map(|row| &row.value),
            Some(&Value::Int(20))
        );
        assert_eq!(lanes.get("nobody"), None);
    }

    #[test]
    fn an_upsert_adds_replaces_or_moves_one_row_and_stamps_only_that_row() {
        let mut store = Store::new();
        store
            .apply(&[snapshot("lanes", &[("a", 1, 1), ("b", 2, 2), ("c", 3, 3)])])
            .unwrap();
        assert_eq!(store.apply(&[upsert("lanes", "d", 2, 4)]), Ok(2));
        assert_eq!(
            rows(&store, "lanes"),
            [
                row("a", 1, 1, 1),
                row("b", 2, 2, 1),
                row("d", 2, 4, 2),
                row("c", 3, 3, 1)
            ]
        );
        assert_eq!(
            store.apply(&[upsert("lanes", "b", 2, 20)]),
            Ok(3),
            "a new value in place"
        );
        assert_eq!(
            store.apply(&[upsert("lanes", "a", 9, 1)]),
            Ok(4),
            "the same value at a new place"
        );
        assert_eq!(
            rows(&store, "lanes"),
            [
                row("b", 2, 20, 3),
                row("d", 2, 4, 2),
                row("c", 3, 3, 1),
                row("a", 9, 1, 4)
            ]
        );
        assert_eq!(
            store.apply(&[upsert("lanes", "c", 3, 3)]),
            Ok(4),
            "the same row again is not a change"
        );
        assert!(!store.changed_since("lanes", 4));
    }

    #[test]
    fn a_remove_takes_one_row_and_window_counts_move_on_their_own() {
        let mut store = Store::new();
        store
            .apply(&[snapshot("feed", &[("a", 1, 1), ("b", 2, 2)])])
            .unwrap();
        // The window slides: the oldest row leaves as the newest arrives, in one delta.
        let slide = [
            remove("feed", "a"),
            upsert("feed", "c", 3, 3),
            Change::Counts {
                name: name("feed"),
                total: 3,
                before: 1,
            },
        ];
        assert_eq!(store.apply(&slide), Ok(2));
        assert_eq!(rows(&store, "feed"), [row("b", 2, 2, 1), row("c", 3, 3, 2)]);
        let Some(Entry::Rows(feed)) = store.entry("feed") else {
            panic!()
        };
        assert_eq!((feed.total, feed.before), (3, 1));
        assert_eq!(
            store.apply(&[Change::Counts {
                name: name("feed"),
                total: 3,
                before: 1
            }]),
            Ok(2),
            "the same counts again"
        );
    }

    #[test]
    fn a_snapshot_over_rows_keeps_the_version_of_every_row_it_repeats() {
        let mut store = Store::new();
        store
            .apply(&[snapshot("lanes", &[("a", 1, 1), ("b", 2, 2), ("c", 3, 3)])])
            .unwrap();
        // A reconnect: the same window again, with one row changed, one gone and one new.
        assert_eq!(
            store.apply(&[snapshot("lanes", &[("a", 1, 1), ("b", 2, 20), ("d", 4, 4)])]),
            Ok(2)
        );
        assert_eq!(
            rows(&store, "lanes"),
            [row("a", 1, 1, 1), row("b", 2, 20, 2), row("d", 4, 4, 2)]
        );
        assert_eq!(
            store.apply(&[snapshot("lanes", &[("d", 4, 4), ("b", 2, 20), ("a", 1, 1)])]),
            Ok(2),
            "the same snapshot is not a change"
        );
    }

    #[test]
    fn a_surface_that_is_not_recorded_is_held_as_that_and_never_as_empty() {
        let mut store = Store::new();
        let mark = [Change::NotRecorded {
            name: name("holds"),
            surface: name("holds"),
        }];
        assert_eq!(store.apply(&mark), Ok(1));
        assert_eq!(
            store.entry("holds"),
            Some(&Entry::NotRecorded {
                surface: name("holds")
            })
        );
        assert_eq!(store.apply(&mark), Ok(1));
        // When a later daemon does record it, a snapshot replaces the mark.
        assert_eq!(store.apply(&[snapshot("holds", &[])]), Ok(2));
        assert_eq!(rows(&store, "holds"), []);
    }

    #[test]
    fn a_dropped_name_holds_nothing_and_is_known_to_have_changed() {
        let mut store = Store::new();
        store.apply(&[snapshot("feed", &[("a", 1, 1)])]).unwrap();
        assert_eq!(store.apply(&[Change::Drop { name: name("feed") }]), Ok(2));
        assert_eq!(store.entry("feed"), None);
        assert!(
            store.changed_since("feed", 1),
            "a binding that drew it at version 1 must learn it has gone"
        );
        assert!(!store.changed_since("feed", 2));
        assert_eq!(
            store.apply(&[Change::Drop { name: name("feed") }]),
            Ok(2),
            "dropping nothing is not a change"
        );
        assert_eq!(
            store.apply(&[Change::Drop {
                name: name("never")
            }]),
            Ok(2)
        );
        store.apply(&[snapshot("feed", &[("a", 1, 1)])]).unwrap();
        assert!(store.changed_since("feed", 2) && store.entry("feed").is_some());
    }

    #[test]
    fn a_delta_that_cannot_be_applied_whole_changes_nothing() {
        let mut store = Store::new();
        store
            .apply(&[
                snapshot("feed", &[("a", 1, 1)]),
                Change::Single {
                    name: name("overview"),
                    value: Value::Int(7),
                },
            ])
            .unwrap();
        let before = store.clone();
        let refused = |store: &mut Store, delta: &[Change]| {
            let error = store.apply(delta).expect_err("the delta is wrong");
            assert_eq!(
                *store, before,
                "a refused delta leaves the store exactly as it was"
            );
            error
        };
        // Two good steps, then one that cannot be.
        let delta = [
            upsert("feed", "b", 2, 2),
            Change::Single {
                name: name("overview"),
                value: Value::Int(8),
            },
            remove("feed", "zz"),
        ];
        assert_eq!(
            refused(&mut store, &delta),
            StoreError::NoSuchRow {
                step: 3,
                name: "feed".into(),
                key: "zz".into()
            }
        );
        assert_eq!(
            refused(&mut store, &[upsert("overview", "a", 1, 1)]),
            StoreError::NotRows {
                step: 1,
                name: "overview".into(),
                holds: "a single value"
            }
        );
        assert_eq!(
            refused(&mut store, &[remove("nothing", "a")]),
            StoreError::NotRows {
                step: 1,
                name: "nothing".into(),
                holds: "nothing"
            }
        );
        assert_eq!(
            refused(
                &mut store,
                &[
                    Change::NotRecorded {
                        name: name("holds"),
                        surface: name("holds")
                    },
                    upsert("holds", "a", 1, 1)
                ]
            ),
            StoreError::NotRows {
                step: 2,
                name: "holds".into(),
                holds: "a surface that is not recorded"
            }
        );
        assert_eq!(
            refused(
                &mut store,
                &[Change::Counts {
                    name: name("overview"),
                    total: 1,
                    before: 0
                }]
            ),
            StoreError::NotRows {
                step: 1,
                name: "overview".into(),
                holds: "a single value"
            }
        );
        assert_eq!(
            refused(
                &mut store,
                &[snapshot("feed", &[("a", 1, 1), ("b", 2, 2), ("a", 3, 3)])]
            ),
            StoreError::KeyTwice {
                step: 1,
                name: "feed".into(),
                key: "a".into()
            }
        );
        // A row removed and given again inside one delta is fine: steps apply in order.
        assert_eq!(
            store.apply(&[remove("feed", "a"), upsert("feed", "a", 5, 5)]),
            Ok(2)
        );
    }

    #[test]
    fn errors_say_which_step_and_why() {
        assert_eq!(
            StoreError::NotRows {
                step: 2,
                name: "overview".into(),
                holds: "a single value"
            }
            .to_string(),
            "step 2 of the delta changes a row of `overview`, which holds a single value"
        );
        assert_eq!(
            StoreError::NoSuchRow {
                step: 3,
                name: "feed".into(),
                key: "zz".into()
            }
            .to_string(),
            "step 3 of the delta removes row `zz` of `feed`, which has no such row"
        );
        assert_eq!(
            StoreError::KeyTwice {
                step: 1,
                name: "feed".into(),
                key: "a".into()
            }
            .to_string(),
            "step 1 of the delta gives row `a` of `feed` twice"
        );
    }

    #[test]
    fn only_the_names_a_delta_changes_are_dirty() {
        let mut store = Store::new();
        store
            .apply(&[
                snapshot("lanes", &[("a", 1, 1)]),
                snapshot("feed", &[("x", 1, 1)]),
                Change::Single {
                    name: name("overview"),
                    value: Value::Int(1),
                },
            ])
            .unwrap();
        let seen = store.version();
        // One delta that changes the feed, and repeats what the lanes and the overview hold.
        store
            .apply(&[
                upsert("feed", "y", 2, 2),
                upsert("lanes", "a", 1, 1),
                Change::Single {
                    name: name("overview"),
                    value: Value::Int(1),
                },
            ])
            .unwrap();
        assert!(store.changed_since("feed", seen));
        assert!(
            !store.changed_since("lanes", seen),
            "a binding on the lanes is not evaluated again"
        );
        assert!(!store.changed_since("overview", seen));
    }

    /// The same small generator as leash-testkit's tests use: fixed seeds, no dependency.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, below: u32) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            ((self.0 >> 32) as u32) % below
        }
    }

    #[test]
    fn a_snapshot_and_any_deltas_in_order_equal_a_snapshot_of_where_they_end() {
        let mut dice = Dice(0x5eed_2026_1203);
        for _ in 0..200 {
            // The model: what a server would hold. key -> (sort, value).
            let mut model: BTreeMap<String, (u8, i64)> = BTreeMap::new();
            let mut store = Store::new();
            store.apply(&[snapshot("rows", &[])]).unwrap();
            for _ in 0..1 + dice.roll(12) {
                let mut delta = Vec::new();
                for _ in 0..1 + dice.roll(4) {
                    let key = format!("k{}", dice.roll(8));
                    if dice.roll(3) == 0 && model.contains_key(&key) {
                        model.remove(&key);
                        delta.push(remove("rows", &key));
                    } else {
                        let (sort, value) = (dice.roll(4) as u8, i64::from(dice.roll(3)));
                        model.insert(key.clone(), (sort, value));
                        delta.push(upsert("rows", &key, sort, value));
                    }
                }
                let before = store.clone();
                let version = store.apply(&delta).unwrap();
                assert_eq!(
                    version > before.version(),
                    store != before,
                    "the version moves exactly when something changed"
                );
            }
            let end: Vec<(&str, u8, i64)> = model
                .iter()
                .map(|(key, &(sort, value))| (key.as_str(), sort, value))
                .collect();
            let mut fresh = Store::new();
            fresh.apply(&[snapshot("rows", &end)]).unwrap();
            let unstamped = |store: &Store| {
                rows(store, "rows")
                    .into_iter()
                    .map(|(key, sort, value, _)| (key, sort, value))
                    .collect::<Vec<_>>()
            };
            assert_eq!(unstamped(&store), unstamped(&fresh));
            let in_order = unstamped(&store)
                .windows(2)
                .all(|pair| (pair[0].1, &pair[0].0) < (pair[1].1, &pair[1].0));
            assert!(in_order, "rows are in sort order, then key order");
        }
    }
}
