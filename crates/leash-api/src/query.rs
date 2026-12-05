use std::num::{NonZeroU16, NonZeroU32};

use leash_model::{AgentId, FileId, PackId, Plane, RecordId, SessionId, Timestamp, ToolCallId};
use serde::{Deserialize, Serialize};

/// An ordering key provided by the server, unique within the collection.
/// Keys are compared lexicographically. Clients do not parse their contents.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SortKey(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "position", rename_all = "snake_case")]
pub enum Anchor {
    /// Keep the window at the first row.
    Start,
    At {
        sort_key: SortKey,
    },
    /// Follow the last row as the collection changes.
    End,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Window {
    pub anchor: Anchor,
    pub before: u16,
    pub after: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "range", rename_all = "snake_case")]
pub enum ScoreRange {
    /// An absolute half-open interval.
    Fixed { from: Timestamp, to: Timestamp },
    /// Follow the latest durable bucket. The clock is independent of this range.
    Live { buckets: NonZeroU16 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "feed", rename_all = "snake_case")]
pub enum Feed {
    Plane {
        plane: Plane,
    },
    Filtered {
        plane: Plane,
        kind: leash_model::Kind,
    },
    Plan,
    Terminal,
}

/// A bucket identified by absolute index since the Unix epoch. Boundaries are
/// aligned to multiples of the bucket width, including for times before the epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Bucket {
    pub index: i64,
    pub width_ms: NonZeroU32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "view", rename_all = "snake_case")]
pub enum Query {
    PackOverview {
        pack: PackId,
    },
    PackLanes {
        pack: PackId,
        window: Window,
        score: ScoreRange,
        bucket_width_ms: NonZeroU32,
    },
    Score {
        pack: PackId,
        range: ScoreRange,
        bucket_width_ms: NonZeroU32,
    },
    Moment {
        pack: PackId,
        bucket: Bucket,
    },
    AgentOverview {
        agent: AgentId,
        session: SessionId,
    },
    AgentSessions {
        agent: AgentId,
        window: Window,
    },
    Feed {
        session: SessionId,
        feed: Feed,
        window: Window,
    },
    RecordDetail {
        record: RecordId,
    },
    OpenHolds {
        pack: PackId,
    },
    LedgerHead {
        pack: PackId,
    },
    FileEffects {
        call: ToolCallId,
    },
    Terminal {
        session: SessionId,
    },
    Linked {
        record: RecordId,
    },
    Strata {
        pack: PackId,
        limit: NonZeroU16,
    },
    SearchVector {
        model: leash_model::BlobId,
        vector: Vec<i16>,
        limit: NonZeroU16,
    },
    SearchText {
        term: String,
        limit: NonZeroU16,
    },
    /// Rank the text with the daemon's configured local word-vector model.
    SearchMeaning {
        term: String,
        limit: NonZeroU16,
    },
    FileStory {
        file: FileId,
        limit: NonZeroU16,
    },
    Proof {
        record: RecordId,
    },
    Browse {
        kind: Option<leash_model::Kind>,
        limit: NonZeroU16,
    },
    /// The latest observation per file, in descending event time.
    Files {
        limit: NonZeroU16,
    },
    FileDiff {
        before: RecordId,
        after: RecordId,
    },
    FileVersion {
        observation: RecordId,
    },
}

/// A surface that can be requested even when the daemon does not record it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    MeaningSearch,
    OpenHolds,
    LedgerHead,
    FileEffects,
    Terminal,
    Linked,
    Plan,
    RecordDetail,
    FileVersion,
}
