//! The engine: from what the store holds to the scene commands that show it.
//!
//! [`Engine::evaluate`] reads the store and returns a [`Batch`]: the commands that bring the
//! scene up to date, and the engine's state once they are in. The host sends the commands as
//! one transaction and, if the scene took them, calls [`Engine::commit`]. Nothing is
//! remembered about commands the scene refused.
//!
//! The engine holds what each bound field last showed, so a command names only the fields
//! that changed, and a frame in which nothing changed sends nothing (rule 2 of the design).
//! It never reads the scene, a clock or the terminal: the same store and the same state give
//! the same commands.

use std::collections::BTreeMap;
use std::fmt;

use serde_json::{json, Map, Value as Json};

use super::path::{From, Origin};
use super::rich::{rich, Line};
use crate::store::{Entry, Store, Value};

/// What is drawn where the daemon does not record a surface yet (rule 10).
pub const NOT_RECORDED: &str = "not recorded yet";

/// What is drawn in a cell whose value could not be shown. The fault itself goes to the host;
/// the cell says, in plain sight, that what belongs here is not here (SPEC P3).
pub const FAILED: &str = "✗";

/// The field a text effect's coloured lines go to, and the field their spans go to.
const TEXT: &str = "text";
const SPANS: &str = "spans";
const TEXT_EFFECT: &str = "text-effect";

/// What a binding has to show.
enum Shown {
    /// A value, formatted.
    Value(Formatted),
    /// Nothing has arrived, or the value is null.
    Nothing,
    /// The daemon does not record the surface this reads.
    NotRecorded,
    /// The value could not be shown: its formatter refused it, or its path leads nowhere.
    Failed,
}

/// What a formatter gives back.
#[derive(Clone, Debug, PartialEq)]
pub enum Formatted {
    /// A value for the field, as the scene takes it.
    Field(Json),
    /// Coloured lines, for a text effect's `text`. The engine writes `text` and `spans`.
    Lines(Vec<Line>),
}

/// A formatter: pure, a store value in and a field's value out (rule 4).
pub type Formatter = fn(&Value, &View<'_>) -> Result<Formatted, String>;

/// The view state a formatter may read: what is selected, where the cursor stands, the window
/// a list was asked for. View variables are single values the front end itself keeps in the
/// store, under names that begin with `$`.
///
/// A formatter stays pure: its result depends on its value and on the view, and on nothing
/// else. Whatever is formatted is formatted again when a view variable changes.
#[derive(Clone, Copy)]
pub struct View<'a> {
    store: &'a Store,
    /// How many rows each list shows, by the name of its collection.
    shown: Option<&'a BTreeMap<String, usize>>,
    /// The key of the row being formatted, inside a list or a text block.
    key: Option<&'a str>,
}

impl<'a> View<'a> {
    pub fn of(store: &'a Store) -> View<'a> {
        View {
            store,
            shown: None,
            key: None,
        }
    }

    /// The view over a store with what the lists show, for the linear text form: the same
    /// view a frame's formatters get, built outside a frame.
    pub(crate) fn with_shown(
        store: &'a Store,
        shown: &'a BTreeMap<String, usize>,
        key: Option<&'a str>,
    ) -> View<'a> {
        View {
            store,
            shown: Some(shown),
            key,
        }
    }

    /// How many rows a collection has in all, when a formatter has to speak of a query that
    /// is not its own: the masthead's hold flag reads the pack's overview and counts the
    /// holds. A binding whose formatter does this names the collection in `reads`, so it is
    /// formatted again when that collection changes.
    pub fn count(&self, collection: &str) -> Count {
        match self.store.entry(collection) {
            Some(Entry::Rows(rows)) => Count::Rows(rows.total),
            Some(Entry::NotRecorded { .. }) => Count::NotRecorded,
            Some(Entry::Single(_)) | None => Count::Nothing,
        }
    }

    /// The key of the row being formatted: an agent's id in the lanes, a record's id in a
    /// feed. `None` for a scalar. The row itself need not carry its key.
    pub fn row_key(&self) -> Option<&'a str> {
        self.key
    }

    /// One row of another collection, by its key: the lane of an agent id, when a formatter
    /// has to name who acted in a record that carries only the agent's id. A binding whose
    /// formatter does this names the collection in `reads`, so it is formatted again when
    /// that collection changes.
    pub fn row(&self, collection: &str, key: &str) -> Option<&'a Value> {
        match self.store.entry(collection) {
            Some(Entry::Rows(rows)) => rows.get(key).map(|row| &row.value),
            _ => None,
        }
    }

    /// Whether the row being formatted is the one a view variable names: "is this the
    /// selected lane".
    pub fn row_is(&self, name: &str) -> bool {
        self.key.is_some_and(|key| self.is(name, key))
    }

    /// How many rows of a collection its list shows now: as many as fit, which the layout
    /// decides. `None` when no list is over it. With the collection's `total` this is what a
    /// title needs to say "5 of 7".
    pub fn shown(&self, collection: &str) -> Option<usize> {
        self.shown.and_then(|shown| shown.get(collection).copied())
    }

    /// The value of a view variable, by its name without the `$`.
    pub fn get(&self, name: &str) -> Option<&'a Value> {
        match self.store.entry(&format!("${name}")) {
            Some(Entry::Single(value)) => Some(value),
            _ => None,
        }
    }

    /// Whether a view variable holds exactly this text. Used for "is this row the selected one".
    pub fn is(&self, name: &str, text: &str) -> bool {
        matches!(self.get(name), Some(Value::Text(held)) if &**held == text)
    }
}

/// What [`View::count`] finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    /// The collection matches this many rows.
    Rows(u64),
    /// The daemon does not record this surface yet.
    NotRecorded,
    /// Nothing has arrived for it.
    Nothing,
}

/// A row formatter: pure, one row of a text block in and its lines out. It is told how many
/// columns the block has, so prose is wrapped or fitted by the formatter and never cut
/// mid-word at the panel's edge. A row gives at least one line.
pub type RowFormatter = fn(&Value, &View<'_>, usize) -> Result<Vec<Line>, String>;

/// The formatters a binding map may name: those of a field, and those of a text block's row.
#[derive(Clone, Default)]
pub struct Formatters {
    fields: BTreeMap<&'static str, Formatter>,
    rows: BTreeMap<&'static str, RowFormatter>,
}

impl Formatters {
    /// The formatters every screen has: `text` and `thousands`.
    pub fn stock() -> Formatters {
        let mut formatters = Formatters::default();
        formatters.add("text", |value, _| match value {
            Value::Text(text) => Ok(Formatted::Field(Json::String(text.to_string()))),
            Value::Int(number) => Ok(Formatted::Field(Json::String(number.to_string()))),
            other => Err(format!(
                "`text` takes text or an integer, not {}",
                other.kind()
            )),
        });
        formatters.add("thousands", |value, _| match value {
            Value::Int(number) => Ok(Formatted::Field(Json::String(thousands(*number)))),
            other => Err(format!(
                "`thousands` takes an integer, not {}",
                other.kind()
            )),
        });
        formatters
    }

    /// Add a field formatter, or replace the one of that name.
    pub fn add(&mut self, name: &'static str, formatter: Formatter) {
        self.fields.insert(name, formatter);
    }

    pub fn get(&self, name: &str) -> Option<Formatter> {
        self.fields.get(name).copied()
    }

    /// Add a row formatter, or replace the one of that name.
    pub fn add_row(&mut self, name: &'static str, formatter: RowFormatter) {
        self.rows.insert(name, formatter);
    }

    pub fn get_row(&self, name: &str) -> Option<RowFormatter> {
        self.rows.get(name).copied()
    }
}

/// An integer with a comma between each three digits: 48211 is `48,211`.
pub fn thousands(number: i64) -> String {
    let digits = number.unsigned_abs().to_string();
    let mut out = String::from(if number < 0 { "-" } else { "" });
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// A scalar binding: one element field from one place in the store.
#[derive(Clone, Debug, PartialEq)]
pub struct Bind {
    pub element: String,
    /// The element's op in the document; a command to an element names it.
    pub op: String,
    pub field: String,
    pub from: From,
    /// What the field takes when there is no value. Required for a field that is not `text`:
    /// the scene has no one value that is empty for every kind of field.
    pub empty: Option<Json>,
    /// Other collections the binding's formatter reads through the view. The binding is
    /// formatted again when any of them changes.
    pub reads: Vec<String>,
    /// Stay blank where the surface is not recorded, instead of saying so. A panel with
    /// several bindings on one unrecorded query says the phrase once (rule 10); the others
    /// set this and keep quiet.
    pub quiet_gap: bool,
}

/// One bound field of a repeat's template.
#[derive(Clone, Debug, PartialEq)]
pub struct PartBind {
    /// The part of the template: the element `<slot>-<part>`. Empty for the template's root.
    pub part: String,
    pub op: String,
    pub field: String,
    pub from: From,
    /// What the field takes when there is no value; see [`Bind::empty`].
    pub empty: Option<Json>,
}

/// A repeat: one template a slot, each slot showing the row at its position (rule 2).
#[derive(Clone, Debug, PartialEq)]
pub struct Repeat {
    pub template: String,
    /// The box whose children are the slots.
    pub into: String,
    /// The name of the collection in the store.
    pub over: String,
    pub binds: Vec<PartBind>,
    /// Whether the slots stand side by side: the document made `into` a row box, so
    /// capacity is how many slot widths fit, not how many slot heights. The document owns
    /// layout (rule 1); the map never says a direction.
    pub across: bool,
}

impl Repeat {
    /// The id of a slot's root element: the template's name and the slot's position.
    pub fn slot(&self, position: usize) -> String {
        format!("{}-{position}", self.template)
    }
}

/// A screen's bindings, resolved against its document.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct BindMap {
    pub binds: Vec<Bind>,
    pub repeats: Vec<Repeat>,
    pub texts: Vec<TextBlock>,
}

/// Which rows a text block shows when more are held than fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    /// The newest: a feed that is being followed.
    End,
    /// The oldest of the window: a list read from its top.
    Start,
}

/// A block of coloured lines, virtualized: one text effect showing the rows that fit
/// (rule 5). Each row is formatted to one or more lines; the block is cut to what fits.
#[derive(Clone, Debug, PartialEq)]
pub struct TextBlock {
    pub element: String,
    /// The name of the collection in the store.
    pub over: String,
    /// The row formatter of one row.
    pub formatter: String,
    pub follow: Follow,
    /// Other collections the block's row formatter reads through the view. The block is
    /// formatted again when any of them changes.
    pub reads: Vec<String>,
}

/// Where templates come from: the screen's component pack, expanded by the scene.
pub trait Templates {
    /// The plain commands that make one instance of `template` with the root id `id` inside
    /// `parent` (rule 7: a template is expanded, not placed).
    ///
    /// `slot` is the instance's position in its list, from zero. It is given to the
    /// template as its `slot` parameter, so a document can stagger an arrival by position.
    fn expand(
        &self,
        template: &str,
        id: &str,
        parent: &str,
        slot: usize,
    ) -> Result<Vec<Json>, String>;
}

/// How many slots of a repeat fit, from the layout of the last frame.
pub trait Layout {
    fn capacity(&self, repeat: &Repeat) -> usize;

    /// The room an element has for text: its columns and its lines.
    fn area(&self, element: &str) -> (usize, usize);
}

/// Why a frame's commands could not be worked out. Nothing is sent and nothing is changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineError {
    /// A binding names a formatter that does not exist.
    NoFormatter { binding: String, formatter: String },
    /// A formatter refused its value.
    Formatter { binding: String, why: String },
    /// Coloured lines were bound to a field that is not a text effect's `text`.
    LinesElsewhere { binding: String },
    /// A row binding (`.`) outside a repeat.
    RowOutsideRepeat { binding: String },
    /// A path that leads nowhere in a value that has arrived.
    NoField { binding: String },
    /// A binding to a field that is not text, with nothing said about what is empty there.
    NoEmpty { binding: String },
    /// A repeat over something that is not a collection.
    NotRows {
        repeat: String,
        over: String,
        holds: &'static str,
    },
    /// The template could not be expanded.
    Template { template: String, why: String },
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::NoFormatter { binding, formatter } => {
                write!(f, "{binding}: there is no formatter `{formatter}`")
            }
            EngineError::Formatter { binding, why } => write!(f, "{binding}: {why}"),
            EngineError::LinesElsewhere { binding } => {
                write!(f, "{binding}: coloured lines go only to a `text` field")
            }
            EngineError::RowOutsideRepeat { binding } => write!(
                f,
                "{binding}: `.` is the row of a repeat, and this is not in one"
            ),
            EngineError::NoField { binding } => {
                write!(f, "{binding}: the value has no such field")
            }
            EngineError::NoEmpty { binding } => write!(
                f,
                "{binding}: the field is not text, and the binding does not say what is empty there"
            ),
            EngineError::NotRows {
                repeat,
                over,
                holds,
            } => {
                write!(
                    f,
                    "repeat `{repeat}` is over `{over}`, which holds {holds}, not rows"
                )
            }
            EngineError::Template { template, why } => write!(f, "template `{template}`: {why}"),
        }
    }
}

impl std::error::Error for EngineError {}

/// What the engine remembers between frames.
#[derive(Clone, Debug, PartialEq, Default)]
struct State {
    /// The store version every binding has been evaluated at. `None` before the first frame.
    seen: Option<u64>,
    /// What each element's fields last showed: element id, then field.
    shown: BTreeMap<String, BTreeMap<String, Json>>,
    /// How many slots each repeat has, in the order of the map's repeats.
    slots: Vec<usize>,
    /// The columns and lines each text block had room for, in the order of the map's blocks.
    room: Vec<Option<(usize, usize)>>,
}

impl State {
    /// The state before anything has been shown.
    fn fresh(map: &BindMap) -> State {
        State {
            seen: None,
            shown: BTreeMap::new(),
            slots: vec![0; map.repeats.len()],
            room: vec![None; map.texts.len()],
        }
    }
}

/// The commands of one frame, and the engine's state once the scene has taken them.
#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    /// The commands, in the order to send them. One transaction.
    pub commands: Vec<Json>,
    /// What could not be shown: each fault failed its own cell, which is drawn as failed, and
    /// the rest of the frame is as it should be. The host reports them.
    pub faults: Vec<EngineError>,
    next: State,
}

/// The binding engine for one screen.
#[derive(Clone)]
pub struct Engine {
    map: BindMap,
    formatters: Formatters,
    state: State,
}

impl Engine {
    pub fn new(map: BindMap, formatters: Formatters) -> Engine {
        let state = State::fresh(&map);
        Engine {
            map,
            formatters,
            state,
        }
    }

    /// Forget what the scene shows, after the scene was rebuilt from its document. The next
    /// frame sends everything again.
    pub fn forget(&mut self) {
        self.state = State::fresh(&self.map);
    }

    /// The scene took a batch's commands: remember what it now shows.
    pub fn commit(&mut self, batch: Batch) {
        self.state = batch.next;
    }

    /// The commands that bring the scene up to date with the store.
    pub fn evaluate(
        &self,
        store: &Store,
        templates: &dyn Templates,
        layout: &dyn Layout,
    ) -> Result<Batch, EngineError> {
        let mut frame = Frame {
            engine: self,
            store,
            next: self.state.clone(),
            commands: Vec::new(),
            touched: BTreeMap::new(),
            shown: BTreeMap::new(),
            slots_changed: false,
            faults: Vec::new(),
        };
        // Lists first: what a list shows is something a scalar may speak of ("5 of 7 lanes").
        for (index, repeat) in self.map.repeats.iter().enumerate() {
            frame.repeat(index, repeat, templates, layout)?;
        }
        frame.slots_changed = frame.next.slots != self.state.slots;
        for bind in &self.map.binds {
            let binding = || format!("`{}.{}` from `{}`", bind.element, bind.field, bind.from);
            if matches!(bind.from.origin, Origin::Row) {
                return Err(EngineError::RowOutsideRepeat { binding: binding() });
            }
            let others_unchanged = self.state.seen.is_some_and(|seen| {
                bind.reads
                    .iter()
                    .all(|name| !store.changed_since(name, seen))
            });
            if frame.unchanged(&bind.from) && others_unchanged {
                continue;
            }
            let formatted = frame.format(&bind.from, None, &binding);
            let mut shown = frame.soften(formatted)?;
            if bind.quiet_gap && matches!(shown, Shown::NotRecorded) {
                shown = Shown::Nothing;
            }
            frame.show(
                &bind.element,
                &bind.op,
                &bind.field,
                shown,
                bind.empty.as_ref(),
                &binding,
            )?;
        }
        for (index, block) in self.map.texts.iter().enumerate() {
            frame.text(index, block, layout)?;
        }
        frame.next.seen = Some(store.version());
        Ok(Batch {
            commands: frame.commands,
            faults: frame.faults,
            next: frame.next,
        })
    }
}

/// The working state of one evaluation.
struct Frame<'a> {
    engine: &'a Engine,
    store: &'a Store,
    next: State,
    commands: Vec<Json>,
    /// Where in `commands` the update of each element is, so one element gets one command.
    touched: BTreeMap<String, usize>,
    /// How many rows each list shows after this evaluation, by the name of its collection.
    shown: BTreeMap<String, usize>,
    /// Whether any list gained or lost a slot in this evaluation.
    slots_changed: bool,
    /// What could not be shown in this evaluation.
    faults: Vec<EngineError>,
}

impl Frame<'_> {
    /// The store name a `from` reads, when it reads the store at all.
    fn name(from: &From) -> Option<String> {
        match &from.origin {
            Origin::Query(name) => Some(name.clone()),
            Origin::View(name) => Some(format!("${name}")),
            Origin::Row => None,
        }
    }

    /// The view a formatter is given: the store's view variables and what the lists show.
    fn view<'v>(&'v self, key: Option<&'v str>) -> View<'v> {
        View {
            store: self.store,
            shown: Some(&self.shown),
            key,
        }
    }

    /// Whether any view variable changed since the engine last looked. Formatters may read
    /// the view, so whatever is formatted is formatted again when this is true. View
    /// variables change when the operator does something, which is rare beside frames.
    fn view_changed(&self) -> bool {
        match self.engine.state.seen {
            None => true,
            Some(seen) => {
                self.store
                    .names()
                    .any(|name| name.starts_with('$') && self.store.changed_since(name, seen))
                    || self.store.dropped_view_since(seen)
            }
        }
    }

    /// Whether what a `from` reads is as it was when the engine last looked.
    fn unchanged(&self, from: &From) -> bool {
        if from.formatter.is_some() && (self.view_changed() || self.slots_changed) {
            return false;
        }
        match (self.engine.state.seen, Self::name(from)) {
            (Some(seen), Some(name)) => !self.store.changed_since(&name, seen),
            _ => false,
        }
    }

    /// Read and format the value of a `from`. `row` is the row of the repeat, inside one.
    fn format(
        &self,
        from: &From,
        row: Option<&crate::store::Row>,
        binding: &dyn Fn() -> String,
    ) -> Result<Shown, EngineError> {
        let fields: Vec<&str> = from.fields.iter().map(String::as_str).collect();
        // A value that has arrived has every field its row type has; one that is absent is
        // null, and an absent record makes everything under it absent. So a path that finds
        // no such field in a record that is there is a mistake in the map, and drawing it as
        // blank would hide the mistake.
        let nowhere = || EngineError::NoField { binding: binding() };
        let counts;
        let found: Option<&Value> = match (&from.origin, row) {
            (Origin::Row, Some(row)) => Some(row.value.through(&fields).ok_or_else(nowhere)?),
            (Origin::Row, None) => {
                return Err(EngineError::RowOutsideRepeat { binding: binding() })
            }
            _ => match Self::name(from).and_then(|name| self.store.entry(&name)) {
                Some(Entry::Single(value)) => Some(value.through(&fields).ok_or_else(nowhere)?),
                Some(Entry::NotRecorded { .. }) => return Ok(Shown::NotRecorded),
                // A collection read as a scalar is its counts: how many rows the query matches,
                // how many come before the window, how many the window holds.
                Some(Entry::Rows(rows)) => {
                    let count = |number: u64| Value::Int(i64::try_from(number).unwrap_or(i64::MAX));
                    counts = Value::record([
                        ("total", count(rows.total)),
                        ("before", count(rows.before)),
                        ("held", count(rows.rows().len() as u64)),
                    ]);
                    Some(counts.through(&fields).ok_or_else(nowhere)?)
                }
                // Nothing arrived yet: there is no value to show.
                None => None,
            },
        };
        let Some(value) = found.filter(|value| !matches!(value, Value::Null)) else {
            return Ok(Shown::Nothing);
        };
        match &from.formatter {
            Some(name) => {
                let formatter =
                    self.engine
                        .formatters
                        .get(name)
                        .ok_or_else(|| EngineError::NoFormatter {
                            binding: binding(),
                            formatter: name.clone(),
                        })?;
                formatter(value, &self.view(row.map(|row| &*row.key)))
                    .map(Shown::Value)
                    .map_err(|why| EngineError::Formatter {
                        binding: binding(),
                        why,
                    })
            }
            None => Ok(Shown::Value(Formatted::Field(plain(value)))),
        }
    }

    /// A value one formatter refused, or a path that leads nowhere, fails its own cell and no
    /// more: the fault is kept for the host, the cell is drawn as failed, the frame goes on.
    /// A fault in the map itself still stops the screen.
    fn soften(&mut self, result: Result<Shown, EngineError>) -> Result<Shown, EngineError> {
        match result {
            Err(fault @ (EngineError::Formatter { .. } | EngineError::NoField { .. })) => {
                self.faults.push(fault);
                Ok(Shown::Failed)
            }
            other => other,
        }
    }

    /// Show a formatted value in an element's field, if it is not what is shown already.
    ///
    /// A bound field never shows the document's own sample content. With no value, a `text`
    /// field is blank and any other field takes what its binding says is empty; where the
    /// surface is not recorded a `text` field says so (rule 10), and where the value could
    /// not be shown it is marked as failed.
    fn show(
        &mut self,
        element: &str,
        op: &str,
        field: &str,
        shown: Shown,
        empty: Option<&Json>,
        binding: &dyn Fn() -> String,
    ) -> Result<(), EngineError> {
        let word = |text: &str| Formatted::Lines(vec![vec![super::rich::Segment::plain(text)]]);
        let formatted = match shown {
            Shown::Value(formatted) => formatted,
            // No value for a field that is not text: what the binding says is empty there.
            // The scene has no one value that every field takes as "nothing".
            Shown::Nothing | Shown::NotRecorded | Shown::Failed if field != TEXT => {
                let empty = empty.ok_or_else(|| EngineError::NoEmpty { binding: binding() })?;
                self.set(element, op, field, empty.clone());
                return Ok(());
            }
            Shown::Nothing => Formatted::Lines(Vec::new()),
            Shown::NotRecorded => word(NOT_RECORDED),
            Shown::Failed => word(FAILED),
        };
        match formatted {
            Formatted::Field(mut value) => {
                // Whatever a formatter or the store hands over as a field's value is made safe
                // here, where every field is set, so no formatter can forget to.
                clean(&mut value);
                self.set(element, op, field, value)
            }
            // On an element that has no spans, lines are their text.
            Formatted::Lines(lines) if field == TEXT && op != TEXT_EFFECT => {
                self.set(element, op, TEXT, Json::String(rich(&lines).text))
            }
            Formatted::Lines(lines) => {
                if field != TEXT {
                    return Err(EngineError::LinesElsewhere { binding: binding() });
                }
                let rich = rich(&lines);
                let spans: Vec<Json> = rich
                    .spans
                    .iter()
                    .map(|span| {
                        let mut out = Map::new();
                        out.insert("begin".into(), json!(span.begin));
                        out.insert("end".into(), json!(span.end));
                        if let Some(ink) = span.ink {
                            out.insert("foreground".into(), json!(format!("#{ink:06x}")));
                        }
                        if let Some(ground) = span.ground {
                            out.insert("background".into(), json!(format!("#{ground:06x}")));
                        }
                        Json::Object(out)
                    })
                    .collect();
                self.set(element, op, TEXT, Json::String(rich.text));
                self.set(element, op, SPANS, Json::Array(spans));
            }
        }
        Ok(())
    }

    fn set(&mut self, element: &str, op: &str, field: &str, value: Json) {
        let shown = self.next.shown.entry(element.to_string()).or_default();
        if shown.get(field) == Some(&value) {
            return;
        }
        shown.insert(field.to_string(), value.clone());
        let at = *self.touched.entry(element.to_string()).or_insert_with(|| {
            self.commands.push(json!({ "op": op, "id": element }));
            self.commands.len() - 1
        });
        if let Some(command) = self.commands[at].as_object_mut() {
            command.insert(field.to_string(), value);
        }
    }

    fn repeat(
        &mut self,
        index: usize,
        repeat: &Repeat,
        templates: &dyn Templates,
        layout: &dyn Layout,
    ) -> Result<(), EngineError> {
        let had = self.next.slots[index];
        let capacity = layout.capacity(repeat);
        let rows: &[crate::store::Row] = match self.store.entry(&repeat.over) {
            Some(Entry::Rows(rows)) => rows.rows(),
            // Nothing arrived yet, or the surface is not recorded: no rows to show. What a
            // panel says about an unrecorded surface is a scalar binding beside the list.
            None | Some(Entry::NotRecorded { .. }) => &[],
            Some(Entry::Single(_)) => {
                return Err(EngineError::NotRows {
                    repeat: repeat.template.clone(),
                    over: repeat.over.clone(),
                    holds: "a single value",
                })
            }
        };
        let want = rows.len().min(capacity);
        self.shown.insert(repeat.over.clone(), want);
        let rows_unchanged = self
            .engine
            .state
            .seen
            .is_some_and(|seen| !self.store.changed_since(&repeat.over, seen));
        if rows_unchanged && want == had && !self.view_changed() {
            return Ok(());
        }
        // Slots leave from the end, and before any is made, so children stay in slot order.
        for position in (want..had).rev() {
            let slot = repeat.slot(position);
            self.commands.push(json!({ "op": "remove", "id": slot }));
            let prefix = format!("{slot}-");
            self.next
                .shown
                .retain(|element, _| element != &slot && !element.starts_with(&prefix));
        }
        for (position, row) in rows.iter().take(want).enumerate() {
            let slot = repeat.slot(position);
            if position >= had {
                let made = templates
                    .expand(&repeat.template, &slot, &repeat.into, position)
                    .map_err(|why| EngineError::Template {
                        template: repeat.template.clone(),
                        why,
                    })?;
                self.commands.extend(made);
            }
            for bind in &repeat.binds {
                let element = if bind.part.is_empty() {
                    slot.clone()
                } else {
                    format!("{slot}-{}", bind.part)
                };
                let binding = || {
                    format!(
                        "`{}.{}` of `{}` from `{}`",
                        bind.part, bind.field, repeat.template, bind.from
                    )
                };
                let formatted = self.format(&bind.from, Some(row), &binding);
                let shown = self.soften(formatted)?;
                self.show(
                    &element,
                    &bind.op,
                    &bind.field,
                    shown,
                    bind.empty.as_ref(),
                    &binding,
                )?;
            }
        }
        self.next.slots[index] = want;
        Ok(())
    }

    fn text(
        &mut self,
        index: usize,
        block: &TextBlock,
        layout: &dyn Layout,
    ) -> Result<(), EngineError> {
        let binding = || format!("text block `{}` over `{}`", block.element, block.over);
        let (columns, room) = layout.area(&block.element);
        let unchanged = self.engine.state.seen.is_some_and(|seen| {
            !self.store.changed_since(&block.over, seen)
                && block
                    .reads
                    .iter()
                    .all(|name| !self.store.changed_since(name, seen))
        });
        if unchanged && self.next.room[index] == Some((columns, room)) && !self.view_changed() {
            return Ok(());
        }
        self.next.room[index] = Some((columns, room));
        let rows = match self.store.entry(&block.over) {
            Some(Entry::Rows(rows)) => rows.rows(),
            None => {
                return self.show(
                    &block.element,
                    TEXT_EFFECT,
                    TEXT,
                    Shown::Nothing,
                    None,
                    &binding,
                )
            }
            Some(Entry::NotRecorded { .. }) => {
                return self.show(
                    &block.element,
                    TEXT_EFFECT,
                    TEXT,
                    Shown::NotRecorded,
                    None,
                    &binding,
                )
            }
            Some(Entry::Single(_)) => {
                return Err(EngineError::NotRows {
                    repeat: block.element.clone(),
                    over: block.over.clone(),
                    holds: "a single value",
                })
            }
        };
        let formatter = self
            .engine
            .formatters
            .get_row(&block.formatter)
            .ok_or_else(|| EngineError::NoFormatter {
                binding: binding(),
                formatter: block.formatter.clone(),
            })?;
        // Format only as many rows as could fit: a row is at least one line.
        let near: Vec<&crate::store::Row> = match block.follow {
            Follow::End => rows
                .iter()
                .rev()
                .take(room)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect(),
            Follow::Start => rows.iter().take(room).collect(),
        };
        let mut lines: Vec<Line> = Vec::new();
        for row in near {
            match formatter(&row.value, &self.view(Some(&row.key)), columns) {
                Ok(more) => lines.extend(more),
                Err(why) => {
                    self.faults.push(EngineError::Formatter {
                        binding: binding(),
                        why,
                    });
                    lines.push(vec![super::rich::Segment::plain(FAILED)]);
                }
            }
        }
        if lines.len() > room {
            match block.follow {
                Follow::End => drop(lines.drain(..lines.len() - room)),
                Follow::Start => lines.truncate(room),
            }
        }
        self.show(
            &block.element,
            TEXT_EFFECT,
            TEXT,
            Shown::Value(Formatted::Lines(lines)),
            None,
            &binding,
        )
    }
}

/// Make a field's value safe to draw: every control character in every string in it becomes
/// U+FFFD. A newline in a prompt would break a line and an escape sequence in tool output
/// would drive the terminal; the original stays in the record. Text built from lines is not
/// passed through here: its newlines are the engine's own.
fn clean(value: &mut Json) {
    match value {
        Json::String(text) if text.chars().any(char::is_control) => {
            *text = text
                .chars()
                .map(|c| if c.is_control() { '\u{fffd}' } else { c })
                .collect();
        }
        Json::Array(items) => items.iter_mut().for_each(clean),
        Json::Object(fields) => fields.values_mut().for_each(clean),
        _ => {}
    }
}

/// A store value as the scene takes it, when no formatter is named.
fn plain(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(flag) => Json::Bool(*flag),
        Value::Int(number) => json!(number),
        Value::Float(number) => json!(number),
        Value::Text(text) => Json::String(text.to_string()),
        Value::List(items) => Json::Array(items.iter().map(plain).collect()),
        Value::Record(fields) => Json::Object(
            fields
                .iter()
                .map(|(name, value)| (name.to_string(), plain(value)))
                .collect(),
        ),
    }
}
