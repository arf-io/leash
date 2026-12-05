use leash_model::{
    AgentId, BlobId, CellId, Custody, FileId, Grade, HostId, Kind, RecordId, Ref, RefKind,
    SessionId, Timestamp, ToolCallId, TurnId,
};
use serde::{Deserialize, Serialize};

use crate::{Bucket, SortKey};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row<K, V> {
    pub key: K,
    pub sort_key: SortKey,
    pub item: V,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum RowChange<K, V> {
    Upsert { key: K, sort_key: SortKey, item: V },
    Remove { key: K },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPosition {
    /// Rows matching the query before restricting it to the window.
    pub total: u64,
    /// Matching rows ordered before the first row of the window.
    pub before: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowRows<K, V> {
    pub position: WindowPosition,
    pub rows: Vec<Row<K, V>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowChanges<K, V> {
    pub position: WindowPosition,
    pub changes: Vec<RowChange<K, V>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "view", content = "data", rename_all = "snake_case")]
pub enum QueryResult {
    PackOverview(PackOverview),
    PackLanes(PackLanesRows),
    Score(ScoreRows),
    Moment(Box<Moment>),
    AgentOverview(Box<AgentOverview>),
    AgentSessions(WindowRows<SessionId, SessionOverview>),
    Feed(WindowRows<RecordId, FeedEntry>),
    RecordDetail(RecordDetail),
    Linked(RecordLinks),
    FileEffects(GraphPage<FileObservation>),
    SearchText(GraphPage<RecordSummary>),
    SearchVector(GraphPage<RecordSummary>),
    Strata(GraphPage<StrataPoint>),
    FileStory(GraphPage<FileVersion>),
    FileVersion(FileVersion),
    FileDiff(FileDiff),
    Proof(RecordProof),
    Browse(GraphPage<BrowseEntry>),
}

/// Collection deltas carry their updated counts. Single values are replaced whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "view", content = "data", rename_all = "snake_case")]
pub enum QueryDelta {
    PackOverview(PackOverview),
    PackLanes(PackLanesChanges),
    Score(ScoreChanges),
    Moment(Box<Moment>),
    AgentOverview(Box<AgentOverview>),
    AgentSessions(WindowChanges<SessionId, SessionOverview>),
    Feed(WindowChanges<RecordId, FeedEntry>),
    RecordDetail(RecordDetail),
    Linked(RecordLinks),
    FileEffects(GraphPage<FileObservation>),
    SearchText(GraphPage<RecordSummary>),
    SearchVector(GraphPage<RecordSummary>),
    Strata(GraphPage<StrataPoint>),
    FileStory(GraphPage<FileVersion>),
    FileVersion(FileVersion),
    FileDiff(FileDiff),
    Proof(RecordProof),
    Browse(GraphPage<BrowseEntry>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackOverview {
    pub name: String,
    pub agents: u64,
    pub live_agents: u64,
    pub spend_today: Option<Cost>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentIdentity {
    pub ordinal: u64,
    pub name: String,
    pub role: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    Working,
    Waiting,
    Idle,
    Done,
    /// Held at a rule while awaiting an operator decision.
    Held,
    /// A chief of staff available to take a request.
    Listening,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlGrade {
    Observed,
    Wrapped,
    Owned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostLabel {
    pub id: HostId,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackLane {
    #[serde(flatten)]
    pub summary: AgentSummary,
    pub score: Vec<ScoreCell>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSummary {
    pub identity: AgentIdentity,
    pub session: SessionId,
    pub state: AgentState,
    pub control: ControlGrade,
    pub harness: String,
    pub model: Option<String>,
    pub host: HostLabel,
    pub tokens: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackLanesRows {
    #[serde(flatten)]
    pub lanes: WindowRows<AgentId, PackLane>,
    pub score_bounds: Option<ScoreBounds>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackLanesChanges {
    #[serde(flatten)]
    pub lanes: WindowChanges<AgentId, PackLane>,
    pub score_bounds: Option<ScoreBounds>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreBounds {
    /// The first and last buckets in the range, both inclusive.
    pub first_bucket: i64,
    pub last_bucket: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreCell {
    pub bucket_index: i64,
    /// All records in this bucket.
    pub count: u64,
    /// The representative record's kind, when the bucket has a mark.
    pub kind: Option<Kind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreRows {
    pub bounds: Option<ScoreBounds>,
    pub rows: Vec<Row<ScoreKey, ScoreActivity>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreChanges {
    pub bounds: Option<ScoreBounds>,
    pub changes: Vec<RowChange<ScoreKey, ScoreActivity>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ScoreKey {
    pub agent: AgentId,
    pub bucket_index: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreActivity {
    pub count: u64,
    pub dominant: Option<ScoreMark>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreMark {
    pub record: RecordId,
    pub kind: Kind,
    pub grade: Grade,
    pub summary: BoundedText,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moment {
    pub bucket: Bucket,
    pub previous: Option<MomentEntry>,
    pub rows: Vec<MomentEntry>,
    pub next: Option<MomentEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MomentEntry {
    pub agent: AgentId,
    pub record: RecordId,
    pub at: Timestamp,
    pub kind: Kind,
    pub grade: Grade,
    pub summary: BoundedText,
    pub target: Option<BoundedText>,
    pub lines: Option<LineCounts>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineCounts {
    pub added: u64,
    pub removed: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentOverview {
    pub agent: AgentId,
    pub summary: AgentSummary,
    pub effort: Option<String>,
    pub cell: Option<CellId>,
    pub context: Option<ContextUsage>,
    pub spend: Option<Cost>,
    pub records_by_grade: Vec<GradeCount>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionOverview {
    pub started: Timestamp,
    pub ended: Option<Timestamp>,
    pub turns: u64,
    pub state: AgentState,
    pub model: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextUsage {
    pub used_tokens: u64,
    pub limit_tokens: u64,
    pub relay_at_tokens: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GradeCount {
    pub grade: Grade,
    pub count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cost {
    pub usd_micros: u64,
    pub kind: CostKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CostKind {
    Reported,
    Estimated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedEntry {
    pub at: Timestamp,
    pub kind: Kind,
    pub title: Option<BoundedText>,
    pub target: Option<BoundedText>,
    pub summary: BoundedText,
    pub grade: Grade,
    pub turn: Option<TurnId>,
    pub call: Option<ToolCallId>,
    pub tool_result: Option<ToolResult>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolResult {
    pub duration_ms: Option<u64>,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundedText {
    pub text: String,
    /// The server cut the text to fit the row.
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordDetail {
    pub record: RecordId,
    pub at: Timestamp,
    pub kind: Kind,
    pub grade: Grade,
    pub text: RecordText,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphPage<T> {
    pub items: Vec<T>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordSummary {
    pub record: RecordId,
    pub at: Timestamp,
    pub kind: Kind,
    pub grade: Grade,
    /// Public text for a search result, withheld when custody verification fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<BoundedText>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordLink {
    pub from: RecordSummary,
    pub kind: RefKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordLinks {
    pub record: RecordId,
    pub outgoing: Vec<Ref>,
    pub incoming: GraphPage<RecordLink>,
}

/// A file observation whose producer names the call as its owner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileObservation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<FileId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<leash_model::FileOwner>,
    pub observation: RecordSummary,
    pub path: Option<String>,
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileVersion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<Box<leash_model::FileOwner>>,
    pub file: FileId,
    pub observation: RecordSummary,
    pub host: HostId,
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    pub session: Option<SessionId>,
    pub call: Option<ToolCallId>,
    pub before: Option<BlobId>,
    /// Only complete file bytes that were verified against this observation are restorable.
    pub bytes: Option<Custody>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "availability", rename_all = "snake_case")]
pub enum RecordText {
    Available { text: String },
    Withheld { bytes: u64 },
}

/// A record in the pack's time, agent and plane coordinates, with the producer's
/// capture grade and the grade supported by the current custody check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrataPoint {
    pub record: RecordId,
    pub at: Timestamp,
    pub kind: Kind,
    pub plane: leash_model::Plane,
    pub captured_grade: Grade,
    /// Grade supported by the local custody check on this read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<Grade>,
    pub agent: Option<AgentId>,
    pub ordinal: Option<u32>,
    pub session: Option<SessionId>,
    pub refs: Vec<Ref>,
}

/// A local, bounded comparison of two held versions of the same file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "comparison", rename_all = "snake_case")]
pub enum FileDiff {
    Identical,
    Binary {
        before_bytes: u64,
        after_bytes: u64,
    },
    TooLarge {
        before_bytes: u64,
        after_bytes: u64,
    },
    Text {
        lines: Vec<DiffLine>,
        omitted: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    pub before: Option<u32>,
    pub after: Option<u32>,
    pub text: String,
    pub clipped: bool,
    pub newline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordProof {
    pub record: RecordSummary,
    pub source: leash_model::Surface,
    pub bytes: Option<u64>,
    pub digest: Option<BlobId>,
    pub sequence: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowseEntry {
    pub record: RecordSummary,
    pub label: Option<BoundedText>,
    pub file: Option<FileId>,
}
