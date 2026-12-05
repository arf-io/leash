//! Nocturne scene host and POSIX terminal runner (UI-1, UI-2).
//!
//! Keeps one retained [`nocturne::Scene`] alive per screen, drives it strictly
//! from an injected [`Clock`] (never reading wall-clock time internally), writes
//! `/view/columns`, `/view/rows`, and `/view/motion` on resize or motion change,
//! exposes laid-out element geometry after render, routes normalized input into
//! the scene, and extracts typed [`SceneIntent`]s and deterministic [`FrameDump`]s
//! (INV-23).

use crate::tokens::{MotionSetting, Rgba, SizeClass};
use nocturne::{
    raw, DispatchPolicy, Frame, Input, NativeError, Point, Scene, SceneDispatch, SceneError,
    SceneField, SceneOp, SceneOptions, Size,
};
use serde::Deserialize;
use serde_json::Value;
use std::cell::RefCell;
use std::fmt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::rc::Rc;

const OP_QUERY_GEOMETRY: &str = "leash-query-geometry";
const OP_QUERY_ALL_GEOMETRIES: &str = "leash-query-all-geometries";
const OP_GRAB_TREE: &str = "leash-grab-tree";

/// Errors returned by the Nocturne scene host or SDK verification.
#[derive(Debug)]
pub enum HostError {
    /// The installed Nocturne SDK prefix failed Release-build or component verification.
    InvalidSdk(String),
    /// A scene document or command payload was not valid JSON or lacked `"steps"`.
    InvalidDocument(String),
    /// A Nocturne scene operation failed.
    Scene(SceneError),
    /// A Nocturne native call failed.
    Native(NativeError),
    /// The scene clock moved backward (monotonic time is required).
    NonMonotonicTime { previous_us: u64, requested_us: u64 },
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSdk(msg) => write!(f, "invalid Nocturne SDK: {msg}"),
            Self::InvalidDocument(msg) => write!(f, "invalid scene document: {msg}"),
            Self::Scene(err) => write!(f, "Nocturne scene error: {err}"),
            Self::Native(err) => write!(f, "Nocturne native error: {err}"),
            Self::NonMonotonicTime {
                previous_us,
                requested_us,
            } => write!(
                f,
                "scene clock moved backward: requested {requested_us} us after {previous_us} us"
            ),
        }
    }
}

impl std::error::Error for HostError {}

impl From<SceneError> for HostError {
    fn from(err: SceneError) -> Self {
        Self::Scene(err)
    }
}

impl From<NativeError> for HostError {
    fn from(err: NativeError) -> Self {
        Self::Native(err)
    }
}

/// The width policy Leash measures text with: ambiguous glyphs narrow, emoji wide. A test
/// holds this against the scene's own layout, so a formatter and the scene never disagree
/// about where a glyph lands.
fn width_policy() -> raw::NtWidthPolicy {
    raw::NtWidthPolicy {
        ambiguous: raw::NT_WIDTH_ONE,
        emoji: raw::NT_WIDTH_TWO,
    }
}

/// Each grapheme cluster of `text`, with the cells it occupies on a row: the SDK's own
/// segmentation and measure, so the front end counts what the scene draws. A character is
/// not a cell: a wide ideograph takes two, a combining mark none of its own, and a cluster
/// of many scalars can be one glyph.
pub fn text_clusters(text: &str) -> Vec<(String, usize)> {
    if text.is_empty() {
        return Vec::new();
    }
    let parsed = nocturne::Text::new(text).expect("valid UTF-8 segments");
    let mut out = Vec::with_capacity(parsed.cluster_count());
    for index in 0..parsed.cluster_count() {
        let cluster = parsed
            .cluster(index)
            .expect("a counted cluster can be read");
        let glyph = &text[cluster.bytes.clone()];
        let mut metrics = raw::NtGlyphMetrics {
            presentation: raw::NT_GLYPH_PRESENTATION_TEXT,
            columns: 1,
        };
        let measured = unsafe {
            raw::nt_glyph_measure(
                raw::NtByteView {
                    data: glyph.as_ptr().cast(),
                    count: glyph.len(),
                },
                width_policy(),
                &mut metrics,
            )
        };
        assert_eq!(
            measured,
            raw::NT_RESULT_OK,
            "the SDK measures every cluster it segmented: {glyph:?}"
        );
        out.push((glyph.to_string(), usize::from(metrics.columns)));
    }
    out
}

/// The cells `text` occupies on one row, by the SDK's measure.
pub fn text_cells(text: &str) -> usize {
    text_clusters(text).iter().map(|(_, cells)| cells).sum()
}

/// Verify that `prefix` holds a Release build of Nocturne SDK 2 with every
/// component Leash requires (`nocturne`, `posix_host`, `graph`, `spatial`, `simulation`).
///
/// Error messages never include the absolute path of `prefix`.
pub fn verify_release_sdk(prefix: &Path) -> Result<(), HostError> {
    if !prefix.is_dir() {
        return Err(HostError::InvalidSdk(
            "SDK prefix directory does not exist".to_owned(),
        ));
    }
    let cmake_dir = find_cmake_dir(prefix).ok_or_else(|| {
        HostError::InvalidSdk("missing lib/cmake/Nocturne package directory".to_owned())
    })?;
    if cmake_dir.join("NocturneTargets-debug.cmake").is_file() {
        return Err(HostError::InvalidSdk(
            "found NocturneTargets-debug.cmake; Release build is required".to_owned(),
        ));
    }
    if !cmake_dir.join("NocturneTargets-release.cmake").is_file() {
        return Err(HostError::InvalidSdk(
            "missing NocturneTargets-release.cmake; Release build is required".to_owned(),
        ));
    }
    let lib_dir = cmake_dir
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| HostError::InvalidSdk("malformed CMake directory layout".to_owned()))?;
    for lib in [
        "libnocturne.a",
        "libnocturne_posix_host.a",
        "libnocturne_graph.a",
        "libnocturne_spatial.a",
        "libnocturne_simulation.a",
    ] {
        if !lib_dir.join(lib).is_file() {
            return Err(HostError::InvalidSdk(format!(
                "missing required static archive {lib}"
            )));
        }
    }
    for header in [
        "nocturne/scene.h",
        "nocturne/posix_host.h",
        "nocturne/scene_graph.h",
        "nocturne/scene_spatial.h",
        "nocturne/scene_simulation.h",
    ] {
        if !prefix.join("include").join(header).is_file() {
            return Err(HostError::InvalidSdk(format!(
                "missing required header {header}"
            )));
        }
    }
    Ok(())
}

fn find_cmake_dir(prefix: &Path) -> Option<PathBuf> {
    let lib = prefix.join("lib").join("cmake").join("Nocturne");
    if lib.is_dir() {
        return Some(lib);
    }
    let lib64 = prefix.join("lib64").join("cmake").join("Nocturne");
    if lib64.is_dir() {
        return Some(lib64);
    }
    None
}

/// Injected monotonic clock in microseconds. The scene host never reads wall-clock time.
pub trait Clock {
    fn now_us(&self) -> u64;
}

/// Deterministic manual clock for headless rendering, golden tests, and replays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManualClock {
    now_us: u64,
}

impl ManualClock {
    pub const fn new(now_us: u64) -> Self {
        Self { now_us }
    }

    pub fn set(&mut self, now_us: u64) {
        self.now_us = now_us;
    }

    pub fn advance_by(&mut self, delta_us: u64) {
        self.now_us = self.now_us.saturating_add(delta_us);
    }
}

impl Clock for ManualClock {
    fn now_us(&self) -> u64 {
        self.now_us
    }
}

/// A cell-space rectangle in committed frame coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CellRect {
    pub x: i32,
    pub y: i32,
    pub columns: u32,
    pub rows: u32,
}

impl CellRect {
    fn from_raw(rect: raw::NtCellRect) -> Self {
        Self {
            x: rect.origin.x,
            y: rect.origin.y,
            columns: rect.size.columns,
            rows: rect.size.rows,
        }
    }

    /// True if both dimensions are non-zero.
    pub const fn is_non_empty(self) -> bool {
        self.columns > 0 && self.rows > 0
    }

    /// True if this rectangle overlaps `other` on at least one cell.
    pub const fn overlaps(self, other: Self) -> bool {
        if !self.is_non_empty() || !other.is_non_empty() {
            return false;
        }
        let ax2 = self.x as i64 + self.columns as i64;
        let ay2 = self.y as i64 + self.rows as i64;
        let bx2 = other.x as i64 + other.columns as i64;
        let by2 = other.y as i64 + other.rows as i64;
        (self.x as i64) < bx2
            && ax2 > (other.x as i64)
            && (self.y as i64) < by2
            && ay2 > (other.y as i64)
    }
}

/// Laid-out geometry of a realized scene element from the last rendered frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElementGeometry {
    pub id: String,
    pub op: String,
    pub bounds: CellRect,
    pub clip: CellRect,
    pub placed: bool,
    pub enabled: bool,
}

/// One rendered terminal cell captured from a Nocturne [`Frame`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameCell {
    pub x: u16,
    pub y: u16,
    pub glyph: String,
    pub fg: Rgba,
    pub bg: Rgba,
}

impl FrameCell {
    /// Unicode scalar of the cell's glyph matching Nocturne's `scene_json --dump`:
    /// `32` (ASCII space) when empty, the scalar when single-scalar, or `65533`
    /// (`U+FFFD`) for a multi-scalar grapheme cluster.
    pub fn scalar(&self) -> u32 {
        let mut chars = self.glyph.chars();
        match (chars.next(), chars.next()) {
            (None, _) => 32,
            (Some(ch), None) => ch as u32,
            (Some(_), Some(_)) => 0xFFFD,
        }
    }

    /// Packed 24-bit RGB integer matching Nocturne's `scene_json --dump` format.
    pub const fn pack_rgb(color: Rgba) -> u32 {
        ((color.r as u32) << 16) | ((color.g as u32) << 8) | (color.b as u32)
    }
}

/// Complete, owned snapshot of a rendered Nocturne frame for deterministic comparison (INV-23).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameDump {
    pub columns: u16,
    pub rows: u16,
    pub cells: Vec<FrameCell>,
}

impl FrameDump {
    /// Capture every cell of a committed Nocturne [`Frame`].
    pub fn from_nocturne(frame: &Frame<'_>) -> Result<Self, HostError> {
        let size = frame.size();
        let columns = u16::try_from(size.columns).map_err(|_| {
            HostError::InvalidDocument(format!("frame columns exceed u16: {}", size.columns))
        })?;
        let rows = u16::try_from(size.rows).map_err(|_| {
            HostError::InvalidDocument(format!("frame rows exceed u16: {}", size.rows))
        })?;
        let mut cells = Vec::with_capacity(usize::from(columns) * usize::from(rows));
        for y in 0..rows {
            for x in 0..columns {
                let cell = frame.cell(Point {
                    x: i32::from(x),
                    y: i32::from(y),
                })?;
                let fg = Rgba::new(
                    cell.style.foreground.red,
                    cell.style.foreground.green,
                    cell.style.foreground.blue,
                    cell.style.foreground.alpha,
                );
                let bg = Rgba::new(
                    cell.style.background.red,
                    cell.style.background.green,
                    cell.style.background.blue,
                    cell.style.background.alpha,
                );
                cells.push(FrameCell {
                    x,
                    y,
                    glyph: cell.glyph.to_owned(),
                    fg,
                    bg,
                });
            }
        }
        Ok(Self {
            columns,
            rows,
            cells,
        })
    }

    /// Look up the cell at `(x, y)`.
    pub fn cell(&self, x: u16, y: u16) -> Option<&FrameCell> {
        if x >= self.columns || y >= self.rows {
            return None;
        }
        let idx = usize::from(y) * usize::from(self.columns) + usize::from(x);
        self.cells.get(idx)
    }

    /// Plain text of row `y` (empty cells rendered as ASCII space).
    pub fn row_text(&self, y: u16) -> String {
        if y >= self.rows {
            return String::new();
        }
        let mut out = String::with_capacity(usize::from(self.columns));
        for x in 0..self.columns {
            if let Some(cell) = self.cell(x, y) {
                if cell.glyph.is_empty() {
                    out.push(' ');
                } else {
                    out.push_str(&cell.glyph);
                }
            }
        }
        out
    }

    /// Serialize in Nocturne's exact tab-separated cell-dump format:
    /// `x\ty\tscalar\tfg\tbg\n` per cell.
    pub fn to_dump_text(&self) -> String {
        let mut out = String::with_capacity(self.cells.len() * 24);
        for cell in &self.cells {
            use std::fmt::Write;
            let _ = writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}",
                cell.x,
                cell.y,
                cell.scalar(),
                FrameCell::pack_rgb(cell.fg),
                FrameCell::pack_rgb(cell.bg),
            );
        }
        out
    }
}

/// One semantic intent emitted by the Nocturne scene in response to input.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneIntent {
    pub id: u64,
    pub event: String,
    pub value: f64,
    pub at_us: u64,
    pub payload: Option<Value>,
}

#[derive(Deserialize)]
struct RawSceneInfo {
    #[serde(default)]
    intents: Vec<RawIntent>,
}

#[derive(Deserialize)]
struct RawIntent {
    id: u64,
    event: String,
    value: f64,
    #[serde(rename = "atUs")]
    at_us: u64,
    #[serde(default)]
    payload: Option<Value>,
}

/// Result of dispatching one input event into a [`SceneHost`].
#[derive(Clone, Debug, PartialEq)]
pub struct DispatchOutcome {
    pub dispatch: SceneDispatch,
    pub intents: Vec<SceneIntent>,
}

struct GeometryProbe {
    single: Rc<RefCell<Option<ElementGeometry>>>,
    all: Rc<RefCell<Vec<ElementGeometry>>>,
    tree: Rc<RefCell<*mut raw::NtTree>>,
    paint_node: Rc<RefCell<Option<raw::NtNodeId>>>,
}

/// Retained Nocturne scene host for one active screen.
///
/// One `Scene` stays alive across frames. Incremental commands, resizes, motion
/// updates, input, and advances all mutate the same retained scene.
pub struct SceneHost {
    scene: Scene,
    probe: GeometryProbe,
    born_us: Option<u64>,
    last_elapsed_us: u64,
    last_view_size: Option<(u16, u16)>,
    last_view_motion: Option<MotionSetting>,
    has_view_columns: bool,
    has_view_rows: bool,
    has_view_motion: bool,
    motion: MotionSetting,
    document_loaded: bool,
}

impl SceneHost {
    /// Create a fresh scene host with all Leash Nocturne vocabularies registered
    /// (`stock`, `graph`, `spatial`, `simulation`) plus read-only layout geometry queries.
    pub fn new() -> Result<Self, HostError> {
        let (scene, probe) = create_registered_scene()?;
        Ok(Self {
            scene,
            probe,
            born_us: None,
            last_elapsed_us: 0,
            last_view_size: None,
            last_view_motion: None,
            has_view_columns: false,
            has_view_rows: false,
            has_view_motion: false,
            motion: MotionSetting::Full,
            document_loaded: false,
        })
    }

    /// Replace the active screen by loading a Nocturne scene document.
    ///
    /// Accepts either a document object `{"size": [c, r], "steps": [...]}` or a
    /// bare JSON array `[...]` of scene commands. Resets the scene clock origin
    /// and last reported view values.
    pub fn load_document(&mut self, document_json: &str) -> Result<(), HostError> {
        self.load_document_with_packs(document_json, &[])
    }

    /// Replace the active screen by registering `packs_json` (`nocturne.pack.v1`)
    /// on a fresh scene and then loading `document_json`.
    pub fn load_document_with_packs(
        &mut self,
        document_json: &str,
        packs_json: &[&str],
    ) -> Result<(), HostError> {
        let parsed: Value = serde_json::from_str(document_json)
            .map_err(|err| HostError::InvalidDocument(err.to_string()))?;
        let steps = match &parsed {
            Value::Array(items) => items,
            Value::Object(map) => map.get("steps").and_then(Value::as_array).ok_or_else(|| {
                HostError::InvalidDocument("document object missing array 'steps'".to_owned())
            })?,
            _ => {
                return Err(HostError::InvalidDocument(
                    "expected a scene document object or command array".to_owned(),
                ))
            }
        };

        let mut has_cols = false;
        let mut has_rows = false;
        let mut has_motion = false;
        for step in steps {
            scan_view_defines(step, &mut has_cols, &mut has_rows, &mut has_motion);
        }

        let steps_json = serde_json::to_string(steps)
            .map_err(|err| HostError::InvalidDocument(err.to_string()))?;

        let (mut next, probe) = create_registered_scene()?;
        for pack in packs_json {
            next.register_pack(pack)?;
        }
        if !steps.is_empty() {
            next.command(&steps_json)?;
        }

        self.scene = next;
        self.probe = probe;
        self.born_us = None;
        self.last_elapsed_us = 0;
        self.last_view_size = None;
        self.last_view_motion = None;
        self.has_view_columns = has_cols;
        self.has_view_rows = has_rows;
        self.has_view_motion = has_motion;
        self.document_loaded = true;
        Ok(())
    }

    /// Register a Nocturne component pack (`nocturne.pack.v1`) on the live scene.
    pub fn register_pack(&mut self, pack_json: &str) -> Result<(), HostError> {
        self.scene.register_pack(pack_json)?;
        Ok(())
    }

    /// Share a clock origin with an adapter that also ticks this tree. Both must
    /// use that origin before their first tick so the tree's time stays monotonic.
    pub fn seed_born(&mut self, born_us: u64) {
        if self.born_us.is_none() {
            self.born_us = Some(born_us);
        }
    }

    /// The scene's raw tree, for binding the process's one POSIX adapter. The caller
    /// keeps this host alive, and drops the adapter first. The pointer is the scene's
    /// own, lent through a scene op, and lives as long as the scene does.
    pub fn tree_ptr(&mut self) -> Result<*mut raw::NtTree, HostError> {
        let cmd = serde_json::json!({ "op": OP_GRAB_TREE }).to_string();
        self.scene.command(&cmd)?;
        Ok(*self.probe.tree.borrow())
    }

    /// The layout pass has already published the changed cells. Mark paint pending
    /// so the POSIX adapter also presents them on its next differential update.
    pub(crate) fn request_present(&self) -> Result<(), HostError> {
        let node = self.probe.paint_node.borrow().ok_or_else(|| {
            HostError::InvalidDocument("the terminal scene has no mounted element".into())
        })?;
        // The adapter and this handle borrow the same scene until the place closes.
        let code = unsafe {
            raw::nt_tree_invalidate(*self.probe.tree.borrow(), node, raw::NT_INVALIDATE_PAINT)
        };
        NativeError::from_code(code as u32).map_or(Ok(()), |e| Err(e.into()))
    }

    pub fn expand_pack(&mut self, request_json: &str) -> Result<String, HostError> {
        Ok(self.scene.expand(request_json)?)
    }

    /// Apply one scene command or JSON array of commands to the live scene.
    pub fn apply_commands(&mut self, commands_json: &str) -> Result<(), HostError> {
        self.scene.command(commands_json)?;
        if let Ok(parsed) = serde_json::from_str::<Value>(commands_json) {
            let (mut cols, mut rows, mut motion) = (false, false, false);
            scan_view_defines(&parsed, &mut cols, &mut rows, &mut motion);
            if cols && !self.has_view_columns {
                self.has_view_columns = true;
                self.last_view_size = None;
            }
            if rows && !self.has_view_rows {
                self.has_view_rows = true;
                self.last_view_size = None;
            }
            if motion && !self.has_view_motion {
                self.has_view_motion = true;
                self.last_view_motion = None;
            }
        }
        Ok(())
    }

    /// Set the motion policy (`Full`, `Reduced`, or `Still`).
    ///
    /// Mapping to Nocturne SDK (per experience spike):
    /// - `Full` -> `NT_MOTION_FULL` + `/view/motion = "full"`
    /// - `Reduced` -> `NT_MOTION_FULL` + `/view/motion = "reduced"` (arrivals play; document rules stop ambient materials)
    /// - `Still` -> `NT_MOTION_REDUCED` + `/view/motion = "still"` (SDK draws arriving text settled immediately at any time)
    pub fn set_motion(&mut self, motion: MotionSetting) {
        self.motion = motion;
    }

    /// Current motion setting.
    pub fn motion(&self) -> MotionSetting {
        self.motion
    }

    /// True if a scene document has been loaded.
    pub fn is_loaded(&self) -> bool {
        self.document_loaded
    }

    /// Current elapsed scene time in microseconds.
    pub fn scene_time_us(&self) -> u64 {
        self.scene.time()
    }

    /// Last viewport size written to `/view/columns` and `/view/rows`.
    pub fn last_view_size(&self) -> Option<(u16, u16)> {
        self.last_view_size
    }

    /// Query the live scene's full JSON introspection (`elements`, `values`, `intents`, ...).
    pub fn info(&mut self) -> Result<Value, HostError> {
        let raw_info = self.scene.info()?;
        serde_json::from_str(&raw_info)
            .map_err(|err| HostError::InvalidDocument(format!("malformed scene info JSON: {err}")))
    }

    /// Query the committed laid-out geometry of one element by `id` from the last render.
    ///
    /// Returns `Ok(None)` if no element with `id` exists or it has not been laid out yet.
    pub fn element_geometry(&mut self, id: &str) -> Result<Option<ElementGeometry>, HostError> {
        *self.probe.single.borrow_mut() = None;
        let cmd = serde_json::json!({ "op": OP_QUERY_GEOMETRY, "id": id }).to_string();
        self.scene.command(&cmd)?;
        Ok(self.probe.single.borrow_mut().take())
    }

    /// Query the committed laid-out geometry of every realized element from the last render,
    /// in creation order. Useful for slot-capacity calculation and INV-22 overlap sweeps.
    pub fn all_element_geometries(&mut self) -> Result<Vec<ElementGeometry>, HostError> {
        self.probe.all.borrow_mut().clear();
        let cmd = serde_json::json!({ "op": OP_QUERY_ALL_GEOMETRIES }).to_string();
        self.scene.command(&cmd)?;
        Ok(std::mem::take(&mut *self.probe.all.borrow_mut()))
    }

    /// Write `/view/columns`, `/view/rows`, and `/view/motion` whenever they changed.
    fn sync_view_state(&mut self, size: (u16, u16)) -> Result<(), HostError> {
        let size_changed = self.last_view_size != Some(size);
        let motion_changed = self.last_view_motion != Some(self.motion);
        if !size_changed && !motion_changed {
            return Ok(());
        }
        let mut cmds = Vec::new();
        if size_changed {
            if self.has_view_columns {
                cmds.push(serde_json::json!({
                    "op": "set",
                    "path": "/view/columns",
                    "value": size.0,
                }));
            }
            if self.has_view_rows {
                cmds.push(serde_json::json!({
                    "op": "set",
                    "path": "/view/rows",
                    "value": size.1,
                }));
            }
        }
        if motion_changed && self.has_view_motion {
            cmds.push(serde_json::json!({
                "op": "set",
                "path": "/view/motion",
                "value": self.motion.as_str(),
            }));
        }
        if !cmds.is_empty() {
            let payload = serde_json::to_string(&cmds)
                .map_err(|err| HostError::InvalidDocument(err.to_string()))?;
            self.scene.command(&payload)?;
        }
        self.last_view_size = Some(size);
        self.last_view_motion = Some(self.motion);
        Ok(())
    }

    fn compute_elapsed_us(&mut self, clock: &dyn Clock) -> Result<u64, HostError> {
        let now = clock.now_us();
        let born = *self.born_us.get_or_insert(now);
        if now < born {
            return Err(HostError::NonMonotonicTime {
                previous_us: born,
                requested_us: now,
            });
        }
        let elapsed = now - born;
        if elapsed < self.last_elapsed_us {
            return Err(HostError::NonMonotonicTime {
                previous_us: self.last_elapsed_us,
                requested_us: elapsed,
            });
        }
        self.last_elapsed_us = elapsed;
        Ok(elapsed)
    }

    /// Advance the live scene using `clock` and render at `size`, returning a borrowed [`Frame`].
    ///
    /// Dimensions smaller than `80 x 25` are clamped to `80 x 25`.
    pub fn render_frame(
        &mut self,
        clock: &dyn Clock,
        size: (u16, u16),
    ) -> Result<Frame<'_>, HostError> {
        let clamped = SizeClass::clamp_viewport(size.0, size.1);
        self.sync_view_state(clamped)?;

        let elapsed = self.compute_elapsed_us(clock)?;
        let policy = match self.motion {
            MotionSetting::Full | MotionSetting::Reduced => raw::NT_MOTION_FULL,
            MotionSetting::Still => raw::NT_MOTION_REDUCED,
        };
        self.scene.advance(elapsed, policy)?;

        let frame = self.scene.render(Size {
            columns: u32::from(clamped.0),
            rows: u32::from(clamped.1),
        })?;
        Ok(frame)
    }

    /// Advance the live scene using `clock`, render at `size`, and capture an owned [`FrameDump`].
    pub fn step_render(
        &mut self,
        clock: &dyn Clock,
        size: (u16, u16),
    ) -> Result<FrameDump, HostError> {
        let frame = self.render_frame(clock, size)?;
        FrameDump::from_nocturne(&frame)
    }

    /// Route one normalized input event into the live scene and drain all resulting [`SceneIntent`]s.
    pub fn dispatch(
        &mut self,
        clock: &dyn Clock,
        input: Input<'_>,
        traverse_focus: bool,
    ) -> Result<DispatchOutcome, HostError> {
        let elapsed = self.compute_elapsed_us(clock)?;
        let policy = DispatchPolicy {
            reserved: &[],
            traverse_focus,
        };
        let dispatch = self.scene.dispatch(elapsed, input, policy)?;
        let intents = self.drain_intents()?;
        Ok(DispatchOutcome { dispatch, intents })
    }

    /// Drain all unacknowledged intents currently queued in the scene.
    pub fn drain_intents(&mut self) -> Result<Vec<SceneIntent>, HostError> {
        let raw_info = self.scene.info()?;
        let parsed: RawSceneInfo = serde_json::from_str(&raw_info).map_err(|err| {
            HostError::InvalidDocument(format!("malformed scene info JSON: {err}"))
        })?;
        if parsed.intents.is_empty() {
            return Ok(Vec::new());
        }
        let acks: Vec<Value> = parsed
            .intents
            .iter()
            .map(|intent| serde_json::json!({ "op": "ack-intent", "id": intent.id }))
            .collect();
        let ack_json = serde_json::to_string(&acks)
            .map_err(|err| HostError::InvalidDocument(err.to_string()))?;
        self.scene.command(&ack_json)?;

        Ok(parsed
            .intents
            .into_iter()
            .map(|i| SceneIntent {
                id: i.id,
                event: i.event,
                value: i.value,
                at_us: i.at_us,
                payload: i.payload,
            })
            .collect())
    }
}

fn scan_view_defines(value: &Value, cols: &mut bool, rows: &mut bool, motion: &mut bool) {
    match value {
        Value::Array(items) => {
            for item in items {
                scan_view_defines(item, cols, rows, motion);
            }
        }
        Value::Object(map) => match map.get("op").and_then(Value::as_str) {
            Some("define") => match map.get("path").and_then(Value::as_str) {
                Some("/view/columns") => *cols = true,
                Some("/view/rows") => *rows = true,
                Some("/view/motion") => *motion = true,
                _ => {}
            },
            Some("batch") => {
                if let Some(commands) = map.get("commands") {
                    scan_view_defines(commands, cols, rows, motion);
                }
            }
            _ => {}
        },
        _ => {}
    }
}

fn create_registered_scene() -> Result<(Scene, GeometryProbe), HostError> {
    let mut scene = Scene::new(SceneOptions::default())?;
    scene.register_stock()?;
    scene.register_graph()?;
    scene.register_spatial()?;
    scene.register_simulation()?;

    let single = Rc::new(RefCell::new(None));
    let all = Rc::new(RefCell::new(Vec::new()));

    {
        let single_out = Rc::clone(&single);
        let op = SceneOp::new(
            OP_QUERY_GEOMETRY,
            raw::NT_SCENE_OP_COMMAND,
            vec![SceneField::new("id", raw::NT_SCENE_STRING).required()],
            move |ctx, args| {
                let id = args.get("id").text().to_owned();
                let result = match ctx.lookup(&id) {
                    Ok(node) => {
                        let mut geom = raw::NtNodeGeometry::default();
                        let status_code =
                            unsafe { raw::nt_tree_geometry(ctx.tree_ptr(), node, &mut geom) };
                        if status_code == raw::NT_RESULT_OK {
                            let op_name = ctx
                                .authored(&id)
                                .map(|(_, op_name)| op_name)
                                .unwrap_or_default();
                            Some(ElementGeometry {
                                id,
                                op: op_name,
                                bounds: CellRect::from_raw(geom.bounds),
                                clip: CellRect::from_raw(geom.clip),
                                placed: geom.placed,
                                enabled: geom.enabled,
                            })
                        } else {
                            None
                        }
                    }
                    Err(_) => None,
                };
                *single_out.borrow_mut() = result;
                Ok(())
            },
        )
        .help("Read the committed layout geometry of one element by id.");
        scene.register_op(op)?;
    }

    {
        let all_out = Rc::clone(&all);
        let op = SceneOp::new(
            OP_QUERY_ALL_GEOMETRIES,
            raw::NT_SCENE_OP_COMMAND,
            Vec::new(),
            move |ctx, _args| {
                let count = ctx.element_count();
                let mut out = Vec::with_capacity(count);
                let tree = ctx.tree_ptr();
                for index in 0..count {
                    if let Some((id, op_name)) = ctx.element_at(index) {
                        if let Ok(node) = ctx.lookup(&id) {
                            let mut geom = raw::NtNodeGeometry::default();
                            let status_code =
                                unsafe { raw::nt_tree_geometry(tree, node, &mut geom) };
                            if status_code == raw::NT_RESULT_OK {
                                out.push(ElementGeometry {
                                    id,
                                    op: op_name,
                                    bounds: CellRect::from_raw(geom.bounds),
                                    clip: CellRect::from_raw(geom.clip),
                                    placed: geom.placed,
                                    enabled: geom.enabled,
                                });
                            }
                        }
                    }
                }
                *all_out.borrow_mut() = out;
                Ok(())
            },
        )
        .help("Read the committed layout geometry of every realized element.");
        scene.register_op(op)?;
    }

    let tree = Rc::new(RefCell::new(ptr::null_mut()));
    let paint_node = Rc::new(RefCell::new(None));
    {
        let tree_out = Rc::clone(&tree);
        let node_out = Rc::clone(&paint_node);
        let op = SceneOp::new(
            OP_GRAB_TREE,
            raw::NT_SCENE_OP_COMMAND,
            Vec::new(),
            move |ctx, _| {
                *tree_out.borrow_mut() = ctx.tree_ptr();
                *node_out.borrow_mut() = (0..ctx.element_count())
                    .filter_map(|i| ctx.element_at(i))
                    .find_map(|(id, _)| ctx.lookup(&id).ok());
                Ok(())
            },
        )
        .help("Lend the scene's tree to the POSIX adapter the process holds.");
        scene.register_op(op)?;
    }

    Ok((
        scene,
        GeometryProbe {
            single,
            all,
            tree,
            paint_node,
        },
    ))
}

/// Probe report from Nocturne's POSIX terminal adapter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PosixTerminalReport {
    pub input_tty: bool,
    pub output_tty: bool,
    pub host_available: bool,
    pub capabilities: raw::NtTerminalCapabilities,
}

/// Inspect file descriptors without changing terminal settings or writing queries.
pub fn probe_posix_terminal(
    input_fd: i32,
    output_fd: i32,
) -> Result<PosixTerminalReport, HostError> {
    let mut report = raw::NtPosixTerminalReport::default();
    let code =
        unsafe { raw::nt_posix_terminal_probe(input_fd, output_fd, ptr::null(), &mut report) };
    if let Some(err) = NativeError::from_code(code as u32) {
        return Err(HostError::Native(err));
    }
    Ok(PosixTerminalReport {
        input_tty: report.input_tty,
        output_tty: report.output_tty,
        host_available: report.host_available,
        capabilities: report.capabilities,
    })
}

/// Safe RAII handle over Nocturne's `NtPosixHost` bound to a live `NtTree`.
///
/// The caller keeps the underlying [`nocturne::Tree`] alive for the lifetime of this handle
/// and drives each frame via [`PosixHostHandle::step`]. Dropping closes and restores the terminal.
pub struct PosixHostHandle {
    raw_host: *mut raw::NtPosixHost,
}

impl PosixHostHandle {
    /// Open Nocturne's POSIX terminal adapter on `(input_fd, output_fd)` for `tree`.
    ///
    /// # Safety
    /// `tree` must remain valid and unaliased until this handle is closed or dropped.
    pub unsafe fn open(
        tree: *mut raw::NtTree,
        now_us: u64,
        options: &raw::NtPosixHostOptions,
    ) -> Result<Self, HostError> {
        let mut handle = ptr::null_mut();
        let code = raw::nt_posix_host_open(tree, now_us, ptr::null(), options, &mut handle);
        if let Some(err) = NativeError::from_code(code as u32) {
            return Err(HostError::Native(err));
        }
        Ok(Self { raw_host: handle })
    }

    /// Drive one POSIX host step (resize check, bounded input batch, and differential
    /// present). `reserved` are the application's own key chords: the host marks them in
    /// its dispatch and hands each to the reserved-key callback instead of the tree.
    pub fn step(
        &mut self,
        now_us: u64,
        traverse_focus: bool,
        reserved: &[raw::NtKeyChord],
    ) -> Result<raw::NtPosixStep, HostError> {
        let policy = raw::NtDispatchPolicy {
            reserved: if reserved.is_empty() {
                ptr::null()
            } else {
                reserved.as_ptr()
            },
            reserved_count: reserved.len(),
            traverse_focus,
        };
        let mut step_out = raw::NtPosixStep::default();
        let code =
            unsafe { raw::nt_posix_host_step(self.raw_host, now_us, &policy, &mut step_out) };
        if let Some(err) = NativeError::from_code(code as u32) {
            return Err(HostError::Native(err));
        }
        Ok(step_out)
    }

    /// Close the POSIX terminal adapter and restore terminal settings. Safe to call
    /// again: the native close is itself idempotent, and the pointer stays for the
    /// destroy that `Drop` owes.
    pub fn close(&mut self) -> Result<(), HostError> {
        if self.raw_host.is_null() {
            return Ok(());
        }
        let code = unsafe { raw::nt_posix_host_close(self.raw_host) };
        if let Some(err) = NativeError::from_code(code as u32) {
            return Err(HostError::Native(err));
        }
        Ok(())
    }
}

impl Drop for PosixHostHandle {
    fn drop(&mut self) {
        if !self.raw_host.is_null() {
            unsafe {
                raw::nt_posix_host_destroy(self.raw_host);
            }
            self.raw_host = ptr::null_mut();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::var_os("LEASH_BUILD_ROOT")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "leash-ui-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn verify_release_sdk_rejects_debug_build_and_accepts_release() {
        let dir = unique_temp_dir("sdk-check");
        let cmake_dir = dir.join("lib").join("cmake").join("Nocturne");
        let inc_dir = dir.join("include").join("nocturne");
        fs::create_dir_all(&cmake_dir).unwrap();
        fs::create_dir_all(&inc_dir).unwrap();
        for lib in [
            "libnocturne.a",
            "libnocturne_posix_host.a",
            "libnocturne_graph.a",
            "libnocturne_spatial.a",
            "libnocturne_simulation.a",
        ] {
            fs::write(dir.join("lib").join(lib), b"stub").unwrap();
        }
        for hdr in [
            "scene.h",
            "posix_host.h",
            "scene_graph.h",
            "scene_spatial.h",
            "scene_simulation.h",
        ] {
            fs::write(inc_dir.join(hdr), b"// stub").unwrap();
        }

        // Debug build must be refused.
        fs::write(cmake_dir.join("NocturneTargets-debug.cmake"), b"").unwrap();
        let err = verify_release_sdk(&dir).unwrap_err();
        assert!(err.to_string().contains("Release build is required"));

        // Replacing Debug marker with Release marker must succeed.
        fs::remove_file(cmake_dir.join("NocturneTargets-debug.cmake")).unwrap();
        fs::write(cmake_dir.join("NocturneTargets-release.cmake"), b"").unwrap();
        verify_release_sdk(&dir).unwrap();

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cell_rect_overlap_checks_boundaries() {
        let a = CellRect {
            x: 0,
            y: 0,
            columns: 10,
            rows: 5,
        };
        let adjacent = CellRect {
            x: 10,
            y: 0,
            columns: 10,
            rows: 5,
        };
        let overlapping = CellRect {
            x: 9,
            y: 4,
            columns: 3,
            rows: 3,
        };
        let empty = CellRect {
            x: 2,
            y: 2,
            columns: 0,
            rows: 5,
        };
        assert!(!a.overlaps(adjacent));
        assert!(a.overlaps(overlapping));
        assert!(!a.overlaps(empty));
    }

    #[test]
    fn frame_cell_scalar_matches_scene_json_for_empty_single_and_combining_graphemes() {
        let make = |glyph: &str| FrameCell {
            x: 0,
            y: 0,
            glyph: glyph.to_owned(),
            fg: Rgba::rgb(255, 255, 255),
            bg: Rgba::rgb(0, 0, 0),
        };
        assert_eq!(make("").scalar(), 32);
        assert_eq!(make("A").scalar(), 65);
        assert_eq!(make("◆").scalar(), 0x25C6);
        assert_eq!(make("e\u{0301}").scalar(), 65533);
    }

    #[test]
    fn manual_clock_rejects_non_monotonic_advance() {
        let mut host = SceneHost::new().unwrap();
        host.load_document(r#"[{"op":"label","id":"root","text":"OK"}]"#)
            .unwrap();
        let mut clock = ManualClock::new(1_000_000);
        let _ = host.step_render(&clock, (80, 25)).unwrap();
        clock.advance_by(500_000);
        let _ = host.step_render(&clock, (80, 25)).unwrap();
        clock.set(1_100_000);
        let err = host.step_render(&clock, (80, 25)).unwrap_err();
        assert!(matches!(err, HostError::NonMonotonicTime { .. }));
    }
}
