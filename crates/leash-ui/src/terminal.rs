//! The interactive terminal shell: Leash's screens on the operator's own terminal,
//! through Nocturne's POSIX host (m0-33).
//!
//! The loop is the mock player's shape, in Rust, without the C app kit: pump what
//! arrived, evaluate the bindings, let the POSIX host present differentially and batch
//! input, read the intents and the reserved keys, sleep to the frame budget. Each place
//! keeps its store when the operator switches away. Its scene and POSIX adapter start a
//! new timeline when it arrives.
//!
//! The shell labels sample data and can discover a local daemon.

use std::os::raw::c_void;
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nocturne::raw;
use serde_json::Value as Json;

use crate::bind::load::Screen;
use crate::format;
use crate::host::{Clock, FrameDump, HostError, PosixHostHandle};
use crate::live::{LiveSession, StepOutcome, SubscriptionSpec};
use crate::navigator::{Navigator, Target};
use crate::runtime::{Runtime, RuntimeError};
use crate::store::{Change, Entry, SortKey, Store, Value};
use leash_api::{check_runtime_dir, Anchor, LocalClient, Query, ScoreRange, Window};
use leash_model::{AgentId, PackId, Plane, RecordId, SessionId};
use std::sync::Arc;

/// A screen's three documents, as text. The caller embeds them; the shell loads them.
pub struct ScreenFiles {
    /// The place's name on the rail: `pack`, `agent`.
    pub place: &'static str,
    pub scene: &'static str,
    pub pack: Option<&'static str>,
    pub map: &'static str,
}

/// Where the store's truth comes from.
pub enum Source {
    /// The sample world the goldens use, embedded; each screen's sample fills the store.
    Sample(SampleFiles),
    /// A running `leashd`, with an optional sample when discovery finds no daemon.
    Live {
        socket: PathBuf,
        pack: PackId,
        auto_socket: bool,
        fallback: Option<SampleFiles>,
    },
}

pub struct SampleFiles {
    pub pack_json: &'static str,
    pub agent_json: &'static str,
}

/// Why the shell could not run or stopped. Every case names itself.
#[derive(Debug)]
pub enum ShellError {
    NotATerminal,
    NoDaemon { socket: PathBuf, error: String },
    Host(HostError),
    Runtime(RuntimeError),
    Screen(String),
    Live(String),
}

impl std::fmt::Display for ShellError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ShellError::NotATerminal => {
                write!(f, "stdin and stdout must be the terminal Leash draws on")
            }
            ShellError::NoDaemon { socket, error } => write!(
                f,
                "no leashd answers at {}: {error}. Start one, or run with --sample to see the sample world",
                socket.display()
            ),
            ShellError::Host(error) => write!(f, "the terminal host refused: {error}"),
            ShellError::Runtime(error) => write!(f, "the screen could not run: {error}"),
            ShellError::Screen(why) => write!(f, "the screens do not load: {why}"),
            ShellError::Live(why) => write!(f, "the live session failed: {why}"),
        }
    }
}

impl std::error::Error for ShellError {}

impl From<HostError> for ShellError {
    fn from(error: HostError) -> Self {
        ShellError::Host(error)
    }
}

impl From<RuntimeError> for ShellError {
    fn from(error: RuntimeError) -> Self {
        ShellError::Runtime(error)
    }
}

/// Wall-clock microseconds, nondecreasing, starting at zero on the first frame: what the
/// POSIX host and the scene's effects both want.
struct SystemClock {
    start: Instant,
}

impl SystemClock {
    fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    fn now_us(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_micros()).unwrap_or(u64::MAX)
    }
}

/// What the reserved-key callback saw, read by the loop each tick. The callback writes
/// atomics only: it runs inside the host's input batch.
struct AppKeys {
    quit: AtomicBool,
    jump: AtomicU8,
    graph_key: AtomicU8,
    browsing: AtomicBool,
    editing: AtomicBool,
    input: std::sync::Mutex<Vec<u32>>,
}

unsafe extern "C" fn reserved_key(
    context: *mut c_void,
    event: *const raw::NtEvent,
    _text: raw::NtByteView,
) -> raw::NtResult {
    if context.is_null() || event.is_null() {
        return raw::NT_RESULT_OK;
    }
    let keys = &*(context as *const AppKeys);
    let event = &*event;
    if event.kind != raw::NT_EVENT_KEY {
        return raw::NT_RESULT_OK;
    }
    let key = event.data.key;
    if key.state == raw::NT_KEY_RELEASE {
        return raw::NT_RESULT_OK;
    }
    let value = key.key;
    let edit = keys.editing.load(Ordering::Relaxed);
    let browse = keys.browsing.load(Ordering::Relaxed);
    if key.modifiers == raw::NT_MOD_CONTROL && value == u32::from(b'c') {
        keys.quit.store(true, Ordering::Relaxed);
    } else if key.modifiers == 0 || key.modifiers == raw::NT_MOD_SHIFT {
        let ch = u8::try_from(value).ok();
        if edit || (browse && !ch.is_some_and(|k| b"01234q".contains(&k))) {
            if let Ok(mut input) = keys.input.lock() {
                input.push(value);
            }
        } else if ch == Some(b'q') {
            keys.quit.store(true, Ordering::Relaxed);
        } else if let Some(k) = ch.filter(|k| b"0123456789/f ".contains(k)) {
            keys.jump.store(k, Ordering::Relaxed);
        } else if let Some(k) = ch.filter(|k| b"jk[]".contains(k)) {
            keys.graph_key.store(k, Ordering::Relaxed);
        }
    }
    raw::NT_RESULT_OK
}

/// A place keeps its data even when its scene is off screen.
struct Place {
    name: &'static str,
    screen: Screen,
    store: Store,
}

impl Place {
    fn arrive(&self) -> Result<Runtime, RuntimeError> {
        let mut runtime = Runtime::open(self.screen.clone(), format::all())?;
        runtime.seed_born(0);
        Ok(runtime)
    }
}

fn name(text: &str) -> Arc<str> {
    Arc::from(text)
}

fn single(variable: &str, value: Value) -> Change {
    Change::Single {
        name: name(variable),
        value,
    }
}

/// Load one sample file into a fresh store: every query, the view, and the Score window
/// variables the Pack sample keeps beside its lanes (the same reading the tests use).
fn sample_store(sample: &str) -> Result<Store, ShellError> {
    let sample: Json =
        serde_json::from_str(sample).map_err(|error| ShellError::Screen(error.to_string()))?;
    let mut delta = Vec::new();
    let queries = sample["queries"]
        .as_object()
        .ok_or_else(|| ShellError::Screen("the sample has no queries".into()))?;
    for (query, result) in queries {
        if let Some(value) = result.get("single") {
            delta.push(single(query, Value::from_json(value)));
            continue;
        }
        let rows = result["rows"]
            .as_array()
            .ok_or_else(|| ShellError::Screen(format!("sample query `{query}` has no rows")))?
            .iter()
            .enumerate()
            .map(|(position, row)| {
                let key = row["key"].as_str().unwrap_or_default();
                let sort = match row["sort"].as_str() {
                    Some(sort) => SortKey::new(sort.as_bytes()),
                    None => SortKey::new(&(position as u32).to_be_bytes()),
                };
                (name(key), sort, Value::from_json(&row["row"]))
            })
            .collect();
        delta.push(Change::Snapshot {
            name: name(query),
            rows,
            total: result["total"].as_u64().unwrap_or_default(),
            before: result["before"].as_u64().unwrap_or_default(),
        });
    }
    if let Some(view) = sample["view"].as_object() {
        for (variable, value) in view {
            let mut value = Value::from_json(value);
            if variable == "trail" {
                if let Value::List(trail) = &mut value {
                    trail.insert(0, Value::text("sample"));
                }
            }
            delta.push(single(&format!("${variable}"), value));
        }
    }
    if let Some(score) = sample["queries"]["lanes"].get("score") {
        delta.push(single(
            "$score_first_bucket",
            Value::from_json(&score["first_bucket"]),
        ));
        delta.push(single(
            "$score_buckets",
            Value::from_json(&score["buckets"]),
        ));
        delta.push(single(
            "$score_bucket_s",
            Value::from_json(&score["bucket_s"]),
        ));
    }
    let mut store = Store::new();
    store
        .apply(&delta)
        .map_err(|error| ShellError::Screen(format!("the sample does not apply: {error}")))?;
    Ok(store)
}

/// The live connection: one client, one session, feeding the Pack screen's store.
struct LiveFeed {
    client: LocalClient,
    session: LiveSession,
    linked_target: Option<RecordId>,
    linked_version: u64,
}

impl LiveFeed {
    fn attach(
        mut client: LocalClient,
        pack: &PackId,
        store: &mut Store,
    ) -> Result<Self, ShellError> {
        // The peek keeps an idle socket from ever blocking a frame; this timeout only
        // guards a daemon that stalls mid-message, so it is generous rather than tight -
        // a tight one would cut a large message in half and read as a dead session.
        client
            .stream()
            .set_read_timeout(Some(Duration::from_secs(1)))
            .map_err(|error| ShellError::Live(error.to_string()))?;
        let mut session = LiveSession::new();
        let window = |after: u16| Window {
            anchor: Anchor::Start,
            before: 0,
            after,
        };
        let subscriptions = [
            SubscriptionSpec::new("overview", Query::PackOverview { pack: pack.clone() }),
            SubscriptionSpec::new("holds", Query::OpenHolds { pack: pack.clone() }),
            SubscriptionSpec::new(
                "lanes",
                Query::PackLanes {
                    pack: pack.clone(),
                    window: window(16),
                    score: ScoreRange::Live {
                        buckets: std::num::NonZeroU16::new(50).expect("fifty is not zero"),
                    },
                    bucket_width_ms: std::num::NonZeroU32::new(4000).expect("four seconds"),
                },
            ),
        ];
        for spec in subscriptions {
            session
                .subscribe(&mut client, spec)
                .map_err(|error| ShellError::Live(format!("{error:?}")))?;
        }
        // The front end owns the view: where the operator stands, and the clock's offset.
        store
            .apply(&[
                single(
                    "$trail",
                    Value::List(vec![Value::text("live"), Value::text("pack")]),
                ),
                single("$utc_offset_s", Value::Int(utc_offset_s())),
                single(
                    "$now",
                    Value::Int(
                        SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|at| at.as_micros() as i64)
                            .unwrap_or_default(),
                    ),
                ),
            ])
            .map_err(|error| ShellError::Live(error.to_string()))?;
        Ok(Self {
            client,
            session,
            linked_target: None,
            linked_version: 0,
        })
    }

    fn agent(
        socket: &std::path::Path,
        pack: &PackId,
        agent: &AgentId,
        session: &SessionId,
    ) -> Result<Self, ShellError> {
        let client = LocalClient::connect(socket).map_err(|e| ShellError::Live(e.to_string()))?;
        client
            .stream()
            .set_read_timeout(Some(Duration::from_secs(1)))
            .map_err(|e| ShellError::Live(e.to_string()))?;
        let mut feed = Self {
            client,
            session: LiveSession::new(),
            linked_target: None,
            linked_version: 0,
        };
        let tail = Window {
            anchor: Anchor::End,
            before: 80,
            after: 0,
        };
        let mut queries = vec![
            ("overview", Query::PackOverview { pack: pack.clone() }),
            ("holds", Query::OpenHolds { pack: pack.clone() }),
            ("ledger", Query::LedgerHead { pack: pack.clone() }),
            (
                "agent",
                Query::AgentOverview {
                    agent: agent.clone(),
                    session: session.clone(),
                },
            ),
            (
                "sessions",
                Query::AgentSessions {
                    agent: agent.clone(),
                    window: tail.clone(),
                },
            ),
            (
                "terminal",
                Query::Terminal {
                    session: session.clone(),
                },
            ),
            (
                "plan",
                Query::Feed {
                    session: session.clone(),
                    feed: leash_api::Feed::Plan,
                    window: tail.clone(),
                },
            ),
        ];
        for (name, plane) in [
            ("mind", Plane::Mind),
            ("hands", Plane::Hands),
            ("world", Plane::World),
        ] {
            queries.push((
                name,
                Query::Feed {
                    session: session.clone(),
                    feed: leash_api::Feed::Plane { plane },
                    window: tail.clone(),
                },
            ));
        }
        for (name, query) in queries {
            feed.session
                .subscribe(&mut feed.client, SubscriptionSpec::new(name, query))
                .map_err(|e| ShellError::Live(e.to_string()))?;
        }
        Ok(feed)
    }

    fn links(&mut self, store: &mut Store, selected: Option<RecordId>) -> Result<(), ShellError> {
        if self.linked_target != selected && !self.session.pending("record_links") {
            if let Some(record) = &selected {
                self.session
                    .subscribe(
                        &mut self.client,
                        SubscriptionSpec::new(
                            "record_links",
                            Query::Linked {
                                record: record.clone(),
                            },
                        ),
                    )
                    .map_err(|e| ShellError::Live(e.to_string()))?;
            } else {
                self.session
                    .unsubscribe(Some(&mut self.client), store, "record_links")
                    .map_err(|e| ShellError::Live(e.to_string()))?;
            }
            self.linked_target = selected.clone();
        }
        if store.changed_since("record_links", self.linked_version)
            || store.changed_since("$selected_record", self.linked_version)
        {
            let changes = linked_rows(store, selected.as_ref());
            store
                .apply(&[changes])
                .map_err(|e| ShellError::Live(e.to_string()))?;
        }
        self.linked_version = store.version();
        Ok(())
    }

    /// Apply what has arrived, without blocking the frame (engine rule 6). One frame
    /// applies at most a bounded burst; the rest waits a tick, which keeps a flooding
    /// daemon from stretching a frame unboundedly.
    fn pump(&mut self, store: &mut Store) -> Result<(), ShellError> {
        for _ in 0..256 {
            match ready(self.client.stream()) {
                Readiness::Nothing => return Ok(()),
                Readiness::Closed => {
                    // EOF: let the session see it once, then stop pumping.
                    self.session
                        .step(&mut self.client, store)
                        .map_err(|error| ShellError::Live(format!("{error:?}")))?;
                    return Ok(());
                }
                Readiness::Data => match self.session.step(&mut self.client, store) {
                    Ok(StepOutcome::Disconnected) => return Ok(()),
                    Ok(_) => continue,
                    Err(error) => return Err(ShellError::Live(format!("{error:?}"))),
                },
                Readiness::Broken(error) => return Err(ShellError::Live(error)),
            }
        }
        Ok(())
    }
}

fn linked_rows(store: &Store, selected: Option<&RecordId>) -> Change {
    let mut rows = Vec::new();
    let mut add = |target: &Value, kind: Option<&Value>, relation: &Value, direction: &str| {
        let (Value::Text(target), Value::Text(relation)) = (target, relation) else {
            return;
        };
        let mut fields = std::collections::BTreeMap::from([
            (name("text"), Value::Text(target.clone())),
            (
                name("relation"),
                Value::text(&format!("{direction} {relation}")),
            ),
        ]);
        if let Some(kind) = kind {
            fields.insert(name("kind"), kind.clone());
        }
        let key = name(&format!("{direction} {relation} {target}"));
        rows.push((
            key,
            SortKey::new(&(rows.len() as u32).to_be_bytes()),
            Value::Record(fields),
        ));
    };
    if let Some(Entry::Single(links)) = store.entry("record_links") {
        if matches!(links.at(&["record"]),Some(Value::Text(r)) if selected.is_some_and(|s|s.as_str()==r.as_ref()))
        {
            if let Some(Value::List(out)) = links.at(&["outgoing"]) {
                for edge in out {
                    if let (Some(to), Some(relation)) = (edge.at(&["to"]), edge.at(&["kind"])) {
                        add(to, None, relation, "→");
                    }
                }
            }
            if let Some(Value::List(incoming)) = links.at(&["incoming", "items"]) {
                for edge in incoming {
                    if let (Some(from), Some(relation)) =
                        (edge.at(&["from", "record"]), edge.at(&["kind"]))
                    {
                        add(from, edge.at(&["from", "kind"]), relation, "←");
                    }
                }
            }
        }
    }
    Change::Snapshot {
        name: name("linked"),
        total: rows.len() as u64,
        before: 0,
        rows,
    }
}

/// Keep a row by its stable key when the window changes.
fn select_row(
    store: &mut Store,
    rows: &str,
    variable: &str,
    key: u8,
    newest: bool,
) -> Result<Option<Arc<str>>, ShellError> {
    let Some(Entry::Rows(window)) = store.entry(rows) else {
        return Ok(None);
    };
    let current = match store.entry(variable) {
        Some(Entry::Single(Value::Text(s))) => Some(s),
        _ => None,
    };
    let at = current
        .and_then(|id| window.rows().iter().position(|r| r.key == *id))
        .unwrap_or_else(|| {
            if newest {
                window.rows().len().saturating_sub(1)
            } else {
                0
            }
        });
    let at = match key {
        b'j' => at
            .saturating_add(1)
            .min(window.rows().len().saturating_sub(1)),
        b'k' => at.saturating_sub(1),
        _ => at,
    };
    let chosen = window.rows().get(at).map(|r| r.key.clone());
    if chosen.as_ref() != current {
        let value = chosen.clone().map(Value::Text).unwrap_or(Value::Null);
        store
            .apply(&[single(variable, value)])
            .map_err(|e| ShellError::Live(e.to_string()))?;
    }
    Ok(chosen)
}

fn selected_lane(store: &Store) -> Option<(AgentId, SessionId)> {
    let Entry::Single(Value::Text(key)) = store.entry("$selected")? else {
        return None;
    };
    let Entry::Rows(lanes) = store.entry("lanes")? else {
        return None;
    };
    let Value::Text(session) = lanes.get(key)?.value.at(&["session"])? else {
        return None;
    };
    Some((key.parse().ok()?, session.parse().ok()?))
}

/// The keys the shell keeps for itself: quit, and the places on the digits. Everything
/// else goes to the scene.
fn app_chords(browse: bool) -> Vec<raw::NtKeyChord> {
    let mut chords = vec![
        raw::NtKeyChord {
            key: u32::from(b'q'),
            modifiers: 0,
        },
        raw::NtKeyChord {
            key: u32::from(b'c'),
            modifiers: raw::NT_MOD_CONTROL,
        },
    ];
    let mut ascii: Vec<_> = if browse {
        (32..=126).collect()
    } else {
        b"0123456789/fjk[] ".to_vec()
    };
    ascii.retain(|k| *k != b'q');
    for key in ascii {
        chords.push(raw::NtKeyChord {
            key: u32::from(key),
            modifiers: 0,
        });
    }
    if browse {
        for key in [raw::NT_KEY_ENTER, raw::NT_KEY_BACKSPACE, raw::NT_KEY_ESCAPE] {
            chords.push(raw::NtKeyChord { key, modifiers: 0 });
        }
    }
    chords
}

/// What one nonblocking peek at the socket found.
enum Readiness {
    Data,
    Nothing,
    Closed,
    Broken(String),
}

/// Peek without consuming or blocking, so the frame never waits on the wire (rule 6).
fn ready(stream: &std::os::unix::net::UnixStream) -> Readiness {
    let mut probe = [0u8; 1];
    let took = unsafe {
        libc::recv(
            stream.as_raw_fd(),
            probe.as_mut_ptr().cast(),
            1,
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    match took {
        1.. => Readiness::Data,
        0 => Readiness::Closed,
        _ => {
            let error = std::io::Error::last_os_error();
            match error.kind() {
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted => {
                    Readiness::Nothing
                }
                _ => Readiness::Broken(error.to_string()),
            }
        }
    }
}

/// The operator's offset from UTC, in seconds, read once from the environment (`TZ` is
/// the system's own business; `LEASH_UTC_OFFSET_S` overrides for odd setups).
fn utc_offset_s() -> i64 {
    std::env::var("LEASH_UTC_OFFSET_S")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(0)
}

/// Run the shell until the operator quits. `screens` are the places on the digit keys, in
/// order; the first is where the shell opens.
pub fn run(screens: Vec<ScreenFiles>, source: Source) -> Result<(), ShellError> {
    let report = crate::host::probe_posix_terminal(0, 1)?;
    if !report.input_tty || !report.output_tty || !report.host_available {
        return Err(ShellError::NotATerminal);
    }
    let mut capabilities = report.capabilities;
    // A terminal that says COLORTERM=truecolor gets true colour even where the probe
    // undersold it (a multiplexer or ssh hop often strips what the probe reads).
    if capabilities.color < raw::NT_COLOR_TRUECOLOR {
        if let Ok(colorterm) = std::env::var("COLORTERM") {
            if colorterm == "truecolor" || colorterm == "24bit" {
                capabilities.color = raw::NT_COLOR_TRUECOLOR;
            }
        }
    }
    // A terminal that does not say its width policy gets the one Leash measures with
    // (ambiguous narrow, emoji wide), so the presenter and the formatters agree.
    if capabilities.width.ambiguous != raw::NT_WIDTH_ONE
        && capabilities.width.ambiguous != raw::NT_WIDTH_TWO
    {
        capabilities.width.ambiguous = raw::NT_WIDTH_ONE;
    }
    if capabilities.width.emoji != raw::NT_WIDTH_ONE
        && capabilities.width.emoji != raw::NT_WIDTH_TWO
    {
        capabilities.width.emoji = raw::NT_WIDTH_TWO;
    }

    // Validate each screen before taking over the terminal.
    let mut places = Vec::with_capacity(screens.len());
    for files in &screens {
        let screen =
            Screen::load(files.scene, files.pack, files.map, &format::all()).map_err(|faults| {
                ShellError::Screen(
                    faults
                        .iter()
                        .map(|fault| fault.to_string())
                        .collect::<Vec<_>>()
                        .join("; "),
                )
            })?;
        places.push(Place {
            name: files.place,
            screen,
            store: Store::new(),
        });
    }

    let mut live = None;
    let mut endpoint = None;
    let sample = match source {
        Source::Sample(sample) => Some(sample),
        Source::Live {
            socket,
            pack,
            auto_socket,
            fallback,
        } => {
            let client = if auto_socket {
                check_runtime_dir(socket.parent().expect("default socket has a parent"))
                    .and_then(|()| LocalClient::connect(&socket))
            } else {
                LocalClient::connect(&socket)
            };
            match client {
                Ok(client) => {
                    let place = places
                        .iter_mut()
                        .find(|place| place.name == "pack")
                        .ok_or_else(|| {
                            ShellError::Screen("the shell needs the pack place".into())
                        })?;
                    live = Some(LiveFeed::attach(client, &pack, &mut place.store)?);
                    endpoint = Some((socket, pack));
                    None
                }
                Err(error)
                    if fallback.is_some()
                        && matches!(
                            error.kind(),
                            std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                        ) =>
                {
                    fallback
                }
                Err(error) => {
                    return Err(ShellError::NoDaemon {
                        socket,
                        error: error.to_string(),
                    })
                }
            }
        }
    };
    let is_sample = sample.is_some();
    let mut navigator = Navigator::new(
        endpoint.as_ref().map(|(s, _)| s.clone()),
        sample.as_ref().map(|s| s.agent_json),
    );
    if let Some(sample) = sample {
        for place in &mut places {
            place.store = match place.name {
                "pack" => sample_store(sample.pack_json)?,
                "agent" => sample_store(sample.agent_json)?,
                "graph" => Store::new(),
                "strata" => {
                    let mut store = Store::new();
                    let points = crate::strata::sample(sample.agent_json)
                        .map_err(|e| ShellError::Screen(e.to_string()))?;
                    store
                        .apply(&[single("strata", points)])
                        .map_err(|e| ShellError::Screen(e.to_string()))?;
                    store
                }
                other => {
                    return Err(ShellError::Screen(format!(
                        "no sample is embedded for the place `{other}`"
                    )))
                }
            };
        }
    }

    let keys = Box::new(AppKeys {
        quit: AtomicBool::new(false),
        jump: AtomicU8::new(0),
        graph_key: AtomicU8::new(0),
        browsing: AtomicBool::new(false),
        editing: AtomicBool::new(false),
        input: Default::default(),
    });

    let mut strata = crate::strata::Strata::default();
    let mut graph_subscribed = false;
    let mut origin = 0usize;
    let mut agent_feed = None;
    let mut agent_target = None;
    let mut plane = 0usize;
    let mut active = 0usize;
    let mut runtime = places[active].arrive()?;
    let mut clock = SystemClock::new();
    let mut size = (report_size().0, report_size().1);
    let mut adapter = open_adapter(&mut runtime, &clock, &keys, capabilities)?;

    let budget = Duration::from_millis(33);
    loop {
        let began = Instant::now();

        if let Some(feed) = live.as_mut() {
            let place = &mut places[0];
            feed.pump(&mut place.store)?;
        }

        let graph = places[active].name == "strata";
        let navigation = keys.graph_key.swap(0, Ordering::Relaxed);
        if places[active].name == "pack" {
            select_row(
                &mut places[active].store,
                "lanes",
                "$selected",
                navigation,
                false,
            )?;
        }
        if places[active].name == "agent" {
            let target = selected_lane(&places[0].store);
            let place = &mut places[active];
            if let Some((socket, pack)) = endpoint.as_ref() {
                if agent_target != target {
                    agent_feed = match &target {
                        Some((agent, session)) => {
                            Some(LiveFeed::agent(socket, pack, agent, session)?)
                        }
                        None => None,
                    };
                    place.store = Store::new();
                    place
                        .store
                        .apply(&[
                            single(
                                "$trail",
                                Value::List(vec![
                                    Value::text("live"),
                                    Value::text("pack"),
                                    Value::text("agent"),
                                ]),
                            ),
                            single("$utc_offset_s", Value::Int(utc_offset_s())),
                        ])
                        .map_err(|e| ShellError::Live(e.to_string()))?;
                    agent_target = target;
                }
                if let Some(feed) = agent_feed.as_mut() {
                    feed.pump(&mut place.store)?;
                }
            }
            plane = match navigation {
                b'[' => (plane + 2) % 3,
                b']' => (plane + 1) % 3,
                _ => plane,
            };
            let row = select_row(
                &mut place.store,
                ["mind", "hands", "world"][plane],
                "$selected_record",
                navigation,
                true,
            )?;
            if let Some(feed) = agent_feed.as_mut() {
                feed.links(&mut place.store, row.and_then(|s| s.parse().ok()))?;
            }
        }
        if graph {
            if let Some(feed) = live.as_mut().filter(|_| !graph_subscribed) {
                feed.session
                    .subscribe(
                        &mut feed.client,
                        SubscriptionSpec::new(
                            "strata",
                            Query::Strata {
                                pack: PackId::history(),
                                limit: std::num::NonZeroU16::new(160).unwrap(),
                            },
                        ),
                    )
                    .map_err(|e| ShellError::Live(format!("{e:?}")))?;
                graph_subscribed = true;
            }
            let template = places[active]
                .screen
                .steps
                .iter()
                .find(|v| v["id"] == "strata")
                .ok_or_else(|| ShellError::Screen("Strata scene has no model view".into()))?;
            let store = if is_sample {
                &places[active].store
            } else {
                &places[0].store
            };
            if let Some(commands) = strata.commands(store, template, size, navigation, is_sample) {
                runtime.host().apply_commands(&commands.to_string())?;
            }
        }
        let browsing = places[active].name == "graph";
        keys.browsing.store(browsing, Ordering::Relaxed);
        keys.editing
            .store(browsing && navigator.editing, Ordering::Relaxed);
        if browsing {
            if let Some(commands) = navigator.commands(size, is_sample) {
                runtime.host().apply_commands(&commands.to_string())?;
            }
        }
        let frame = runtime.frame(&places[active].store, &clock, size)?;
        if adapter.last_frame.as_ref() != Some(&frame) {
            runtime.host().request_present()?;
            adapter.last_frame = Some(frame);
        }
        for fault in runtime.faults() {
            // A fault fails its own cell on screen; the shell reports it where the
            // operator can read it later without disturbing the frame.
            eprintln!("leash: {fault}");
        }

        let step = adapter
            .handle
            .step(clock.now_us(), true, &app_chords(browsing))?;
        if step.signal_number != 0 {
            break;
        }
        if step.size.columns > 0 && step.size.rows > 0 {
            size = (step.size.columns as u16, step.size.rows as u16);
        }

        runtime.host().drain_intents()?;

        if keys.quit.swap(false, Ordering::Relaxed) {
            break;
        }
        let mut back = false;
        if browsing {
            for key in std::mem::take(&mut *keys.input.lock().expect("input queue")) {
                if !navigator.key(key) {
                    back = true;
                    break;
                }
            }
        }
        let jump = keys.jump.swap(0, Ordering::Relaxed);
        if jump != 0 || back {
            let chosen = if graph {
                strata.selected().map(str::to_owned)
            } else {
                match places[active].store.entry("$selected_record") {
                    Some(Entry::Single(Value::Text(id))) => Some(id.to_string()),
                    _ => None,
                }
            };
            let want = if back {
                Some(origin)
            } else {
                match jump {
                    b'1' => Some(0),
                    b'2' => Some(1),
                    b'f' if places[active].name == "agent" => {
                        origin = active;
                        navigator.start(Target::Feed {
                            session: agent_target.as_ref().map(|(_, s)| s.clone()),
                            plane: [Plane::Mind, Plane::Hands, Plane::World][plane],
                            kind: None,
                            summary: true,
                        });
                        places.iter().position(|p| p.name == "graph")
                    }
                    b'0' => places.iter().position(|p| p.name == "strata"),
                    b'3' | b'4' | b'6' | b'/' | b' ' => {
                        if !browsing {
                            origin = active;
                        }
                        let view = match jump {
                            b'3' => Target::Files,
                            b'4' => Target::Git,
                            b'6' => chosen.map(Target::Proof).unwrap_or(Target::Recent),
                            b'/' => Target::Search(String::new()),
                            _ => chosen.map(Target::Lens).unwrap_or(Target::Recent),
                        };
                        navigator.start(view);
                        if jump == b'/' {
                            navigator.search();
                        }
                        places.iter().position(|p| p.name == "graph")
                    }
                    _ => None,
                }
            };
            if let Some(want) = want {
                if want != active && want < places.len() {
                    let next_runtime = places[want].arrive()?;
                    // Close the adapter before dropping its tree. The new tree and
                    // adapter start the authored entrance on the same clock.
                    adapter.handle.close()?;
                    drop(adapter);
                    active = want;
                    strata.enter();
                    runtime = next_runtime;
                    clock = SystemClock::new();
                    adapter = open_adapter(&mut runtime, &clock, &keys, capabilities)?;
                }
            }
        }

        let worked = began.elapsed();
        if worked < budget {
            std::thread::sleep(budget - worked);
        }
    }

    adapter.handle.close()?;
    Ok(())
}

/// The terminal's size right now, for the first frame; the host's steps keep it current.
fn report_size() -> (u16, u16) {
    // The POSIX host publishes the real size on its first step; until then the minimum
    // the specification promises (INV-22's floor) lays the screen out legibly.
    (80, 25)
}

/// The one POSIX adapter, with whatever its options must outlive: an indexed terminal
/// borrows the reference palette until close.
struct Adapter {
    handle: PosixHostHandle,
    last_frame: Option<FrameDump>,
    _palette: Option<Box<[raw::NtRgba; 256]>>,
}

fn open_adapter(
    runtime: &mut Runtime,
    clock: &SystemClock,
    keys: &AppKeys,
    capabilities: raw::NtTerminalCapabilities,
) -> Result<Adapter, ShellError> {
    let mut options: raw::NtPosixHostOptions = unsafe { std::mem::zeroed() };
    options.input_fd = 0;
    options.output_fd = 1;
    options.capabilities = capabilities;
    options.motion = raw::NT_MOTION_FULL;
    options.output_timeout_ms = 100;
    options.alternate_screen = true;
    options.hide_cursor = true;
    options.catch_signals = true;
    options.reserved_key = Some(reserved_key);
    options.reserved_context = keys as *const AppKeys as *mut c_void;
    // An indexed terminal reduces through a palette; the xterm reference is the SDK's own.
    let palette = if capabilities.color == raw::NT_COLOR_INDEXED {
        let mut colors = Box::new([raw::NtRgba::default(); 256]);
        let filled = unsafe { raw::nt_xterm256_palette(colors.as_mut_ptr(), colors.len()) };
        if filled != raw::NT_RESULT_OK {
            return Err(ShellError::Host(HostError::InvalidDocument(
                "the xterm palette could not be filled".into(),
            )));
        }
        options.palette = raw::NtPaletteView {
            colors: colors.as_ptr(),
            count: colors.len(),
        };
        Some(colors)
    } else {
        None
    };
    let tree = runtime.host().tree_ptr()?;
    let handle = unsafe { PosixHostHandle::open(tree, clock.now_us(), &options) }?;
    Ok(Adapter {
        handle,
        last_frame: None,
        _palette: palette,
    })
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn live_windows_preserve_identity_and_hide_previous_records_links() {
        let snapshot = |keys: &[&str]| Change::Snapshot {
            name: name("hands"),
            total: keys.len() as u64,
            before: 0,
            rows: keys
                .iter()
                .enumerate()
                .map(|(i, k)| (name(k), SortKey::new(&[i as u8]), Value::Null))
                .collect(),
        };
        let mut store = Store::new();
        store.apply(&[snapshot(&["a", "b"])]).unwrap();
        assert_eq!(
            select_row(&mut store, "hands", "$selected_record", 0, true)
                .unwrap()
                .as_deref(),
            Some("b")
        );
        store.apply(&[snapshot(&["a", "b", "c"])]).unwrap();
        assert_eq!(
            select_row(&mut store, "hands", "$selected_record", 0, true)
                .unwrap()
                .as_deref(),
            Some("b")
        );
        assert_eq!(
            select_row(&mut store, "hands", "$selected_record", b'j', true)
                .unwrap()
                .as_deref(),
            Some("c")
        );
        store.apply(&[snapshot(&[])]).unwrap();
        assert!(select_row(&mut store, "hands", "$selected_record", 0, true)
            .unwrap()
            .is_none());
        let first: RecordId = format!("rc_{}", "11".repeat(32)).parse().unwrap();
        let second: RecordId = format!("rc_{}", "22".repeat(32)).parse().unwrap();
        store
            .apply(&[single(
                "record_links",
                Value::from_json(&serde_json::json!({
                    "record":first,"outgoing":[{"kind":"about","to":second}],"incoming":{"items":[]}
                })),
            )])
            .unwrap();
        assert!(matches!(
            linked_rows(&store, Some(&first)),
            Change::Snapshot { total: 1, .. }
        ));
        assert!(matches!(
            linked_rows(&store, Some(&second)),
            Change::Snapshot { total: 0, .. }
        ));
    }
}
