//! A screen running: its document in a scene, kept up to date with the store.
//!
//! [`Runtime`] is the join of the three parts of the front end: the host holds the scene, the
//! engine works out what the store's state means for it, and each frame the engine's commands
//! are sent as one transaction before the frame is drawn.
//!
//! A frame can take more than one pass. How many slots a list has depends on the layout, and
//! the layout depends on what the list holds: the first pass lays out the document, the next
//! fills the lists, and a list that only then learns how tall a slot really is gets one more.
//! The passes happen at one moment of scene time, and only the last is the frame. A screen
//! that has not settled within its allowance of passes is drawn as far as it got and marked
//! unsettled: a live screen that says so is better than none.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;

use serde_json::{json, Value as Json};

use crate::bind::engine::{Engine, EngineError, Formatters, Layout, Repeat, Templates};
use crate::bind::load::Screen;
use crate::host::{Clock, FrameDump, HostError, SceneHost};
use crate::store::Store;

/// How many passes a frame may take before the layout is declared unstable.
const PASSES: usize = 6;

/// Why a screen could not be opened or a frame drawn.
#[derive(Debug)]
pub enum RuntimeError {
    /// The host or the scene refused.
    Host(HostError),
    /// The engine could not work out the frame.
    Engine(EngineError),
    /// The pack is not what a screen's pack must be.
    Pack(String),
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RuntimeError::Host(error) => write!(f, "{error}"),
            RuntimeError::Engine(error) => write!(f, "{error}"),
            RuntimeError::Pack(why) => write!(f, "the screen's pack: {why}"),
        }
    }
}

impl std::error::Error for RuntimeError {}

impl From<HostError> for RuntimeError {
    fn from(error: HostError) -> RuntimeError {
        RuntimeError::Host(error)
    }
}

impl From<EngineError> for RuntimeError {
    fn from(error: EngineError) -> RuntimeError {
        RuntimeError::Engine(error)
    }
}

/// One screen, running.
pub struct Runtime {
    host: SceneHost,
    engine: Engine,
    /// The pack's name, as `expand` is asked for it.
    pack: Option<String>,
    /// The size each template says an instance has, used until a real slot can be measured.
    declared_rows: BTreeMap<String, usize>,
    declared_columns: BTreeMap<String, usize>,
    /// What could not be shown in the frame last drawn.
    faults: Vec<EngineError>,
    /// The commands sent, when recording.
    recorded: Option<Vec<Recorded>>,
    /// Whether the frame last drawn was drawn unsettled.
    unsettled: bool,
}

/// One transaction the runtime sent to the scene, and the clock's time when it did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    pub at_us: u64,
    /// The commands, as the JSON array that was sent.
    pub commands: String,
}

impl Runtime {
    /// Open a loaded screen in a fresh scene.
    pub fn open(screen: Screen, formatters: Formatters) -> Result<Runtime, RuntimeError> {
        let (mut pack, mut declared_rows) = (None, BTreeMap::new());
        let mut declared_columns = BTreeMap::new();
        if let Some(text) = &screen.pack {
            let json: Json = serde_json::from_str(text)
                .map_err(|error| RuntimeError::Pack(error.to_string()))?;
            pack = Some(
                json["name"]
                    .as_str()
                    .ok_or_else(|| RuntimeError::Pack("has no name".into()))?
                    .to_string(),
            );
            for component in json["components"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[])
            {
                if let (Some(name), Some(rows)) =
                    (component["name"].as_str(), component["size"][1].as_u64())
                {
                    declared_rows.insert(name.to_string(), rows.max(1) as usize);
                }
                if let (Some(name), Some(columns)) =
                    (component["name"].as_str(), component["size"][0].as_u64())
                {
                    declared_columns.insert(name.to_string(), columns.max(1) as usize);
                }
            }
        }
        let document =
            json!({ "size": [screen.size.0, screen.size.1], "steps": screen.steps }).to_string();
        let mut host = SceneHost::new()?;
        let packs: Vec<&str> = screen.pack.as_deref().into_iter().collect();
        host.load_document_with_packs(&document, &packs)?;
        Ok(Runtime {
            host,
            engine: Engine::new(screen.map, formatters),
            pack,
            declared_rows,
            declared_columns,
            faults: Vec::new(),
            recorded: None,
            unsettled: false,
        })
    }

    /// Keep every transaction sent to the scene from now on. Everything the engine sends is a
    /// plain scene command (rule 7), so the document, its pack and this record are a session:
    /// replayed into a fresh scene at the recorded times they give the same frames. A bug
    /// report can carry one.
    pub fn record(&mut self) {
        self.recorded.get_or_insert_with(Vec::new);
    }

    /// The transactions recorded since [`Runtime::record`], in order.
    pub fn recorded(&self) -> &[Recorded] {
        self.recorded.as_deref().unwrap_or(&[])
    }

    /// What could not be shown in the frame last drawn. Each fault failed its own cell, which
    /// is drawn as failed; the rest of the frame is as it should be.
    pub fn faults(&self) -> &[EngineError] {
        &self.faults
    }

    /// The host, for input and for what only the scene knows.
    /// Put this screen's scene on a shared timeline (see `SceneHost::seed_born`).
    pub fn seed_born(&mut self, born_us: u64) {
        self.host.seed_born(born_us);
    }

    pub fn host(&mut self) -> &mut SceneHost {
        &mut self.host
    }

    /// Draw the frame for the store as it stands, at the clock's time and the window's size.
    pub fn frame(
        &mut self,
        store: &Store,
        clock: &dyn Clock,
        size: (u16, u16),
    ) -> Result<FrameDump, RuntimeError> {
        self.frame_within(store, clock, size, PASSES)
    }

    /// Whether the frame last drawn was drawn before its lists and its layout had settled.
    /// It is then the best frame there was: every command sent was taken, but one more pass
    /// would have sent more. The host reports it; the operator still has a live screen.
    pub fn unsettled(&self) -> bool {
        self.unsettled
    }

    /// [`Runtime::frame`] with a given allowance of passes, for tests that need to see what a
    /// screen does when it is given too few.
    #[doc(hidden)]
    pub fn frame_within(
        &mut self,
        store: &Store,
        clock: &dyn Clock,
        size: (u16, u16),
        passes: usize,
    ) -> Result<FrameDump, RuntimeError> {
        self.faults.clear();
        self.unsettled = false;
        for _ in 0..passes.max(1) {
            let frame = self.host.step_render(clock, size)?;
            let batch = {
                let scene = Hosted {
                    host: RefCell::new(&mut self.host),
                    pack: self.pack.as_deref(),
                    declared_rows: &self.declared_rows,
                    declared_columns: &self.declared_columns,
                };
                self.engine.evaluate(store, &scene, &scene)?
            };
            self.faults.extend(batch.faults.iter().cloned());
            if batch.commands.is_empty() {
                self.engine.commit(batch);
                return Ok(frame);
            }
            let commands = Json::Array(batch.commands.clone()).to_string();
            self.host.apply_commands(&commands)?;
            if let Some(recorded) = &mut self.recorded {
                recorded.push(Recorded {
                    at_us: clock.now_us(),
                    commands,
                });
            }
            self.engine.commit(batch);
        }
        // The lists and the layout are still chasing each other. No frame at all would leave
        // the operator looking at a stale screen, so what has been sent is drawn, and the
        // screen is marked as unsettled for the host to report.
        self.unsettled = true;
        Ok(self.host.step_render(clock, size)?)
    }
}

/// The scene as the engine sees it: where templates come from, and how much room there is.
struct Hosted<'a> {
    host: RefCell<&'a mut SceneHost>,
    pack: Option<&'a str>,
    declared_rows: &'a BTreeMap<String, usize>,
    declared_columns: &'a BTreeMap<String, usize>,
}

impl Hosted<'_> {
    /// The laid-out size of an element in the last render: columns and rows. Nothing for an
    /// element that is not there or has not been placed.
    fn size_of(&self, element: &str) -> Option<(usize, usize)> {
        let geometry = self
            .host
            .borrow_mut()
            .element_geometry(element)
            .ok()
            .flatten()?;
        geometry.placed.then_some((
            geometry.bounds.columns as usize,
            geometry.bounds.rows as usize,
        ))
    }
}

impl Templates for Hosted<'_> {
    fn expand(
        &self,
        template: &str,
        id: &str,
        parent: &str,
        slot: usize,
    ) -> Result<Vec<Json>, String> {
        let pack = self.pack.ok_or("the screen has no pack")?;
        let request = json!({ "pack": pack, "component": template, "id": id, "parent": parent, "params": { "slot": slot } });
        let expanded = self
            .host
            .borrow_mut()
            .expand_pack(&request.to_string())
            .map_err(|error| error.to_string())?;
        let expanded: Json = serde_json::from_str(&expanded).map_err(|error| error.to_string())?;
        // A template with interaction rules or hidden parts needs `place`, which would put a
        // command the engine did not write into the scene. None of Leash's templates has them.
        for (member, what) in [("rules", "interaction rules"), ("hidden", "hidden parts")] {
            if expanded[member]
                .as_array()
                .is_some_and(|items| !items.is_empty())
            {
                return Err(format!(
                    "the template has {what}, which a repeat cannot expand"
                ));
            }
        }
        expanded["commands"]
            .as_array()
            .cloned()
            .ok_or_else(|| "the expansion has no commands".to_string())
    }
}

impl Layout for Hosted<'_> {
    fn capacity(&self, repeat: &Repeat) -> usize {
        let Some((width, room)) = self.size_of(&repeat.into) else {
            return 0;
        };
        // A slot that is laid out says how big a slot is under the rules in force now.
        // Before there is one, the template's declared size is the guess. Slots in a row
        // box stand side by side, so there the slot's width is what counts.
        if repeat.across {
            let columns = self
                .size_of(&repeat.slot(0))
                .map(|(columns, _)| columns)
                .filter(|columns| *columns > 0)
                .or_else(|| self.declared_columns.get(&repeat.template).copied())
                .unwrap_or(1);
            return width / columns;
        }
        let rows = self
            .size_of(&repeat.slot(0))
            .map(|(_, rows)| rows)
            .filter(|rows| *rows > 0)
            .or_else(|| self.declared_rows.get(&repeat.template).copied())
            .unwrap_or(1);
        room / rows
    }

    fn area(&self, element: &str) -> (usize, usize) {
        self.size_of(element).unwrap_or((0, 0))
    }
}
