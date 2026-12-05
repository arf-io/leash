//! The read-only Live API for Pack and Agent.
//!
//! Each message is serialized as one JSON object per line. A new subscription
//! pairs its snapshot and cursor in a single store read. A resumed subscription
//! acknowledges the supplied cursor and emits each subsequent change in order.
//! An invalid cursor is refused, so taking a new snapshot is the client's choice.

#[cfg(unix)]
mod client;
mod framing;
#[cfg(unix)]
mod local;
mod projection;
mod query;

#[cfg(unix)]
pub use client::LocalClient;
pub use framing::{read_request, write_reply, FrameError};
#[cfg(unix)]
pub use local::{check_runtime_dir, runtime_dir, LIVE_SOCKET_NAME};
pub use projection::*;
pub use query::*;

use leash_model::Timestamp;
use serde::{Deserialize, Serialize};

/// A request identifier chosen by the client for this connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RequestId(pub u64);

/// A subscription identifier assigned by the server for this connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SubscriptionId(pub u64);

/// An opaque replay position bound to a query and a store generation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Cursor(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Query {
        request_id: RequestId,
        query: Query,
    },
    Subscribe {
        request_id: RequestId,
        query: Query,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<Cursor>,
        /// Request clock notifications at this interval. The server may throttle them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clock_period_ms: Option<std::num::NonZeroU32>,
    },
    Unsubscribe {
        subscription_id: SubscriptionId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    QueryResult {
        request_id: RequestId,
        cursor: Cursor,
        now: Timestamp,
        result: QueryResult,
    },
    Snapshot {
        request_id: RequestId,
        subscription_id: SubscriptionId,
        cursor: Cursor,
        now: Timestamp,
        result: QueryResult,
    },
    /// A resume starts from the client's existing snapshot and deltas.
    Subscribed {
        request_id: RequestId,
        subscription_id: SubscriptionId,
        after: Cursor,
    },
    /// Apply all changes in this message atomically before retaining its cursor.
    Delta {
        subscription_id: SubscriptionId,
        cursor: Cursor,
        now: Timestamp,
        change: QueryDelta,
    },
    Refused {
        request_id: RequestId,
        error: Refusal,
    },
    /// An active subscription can no longer continue. The last applied cursor is retained.
    SubscriptionEnded {
        subscription_id: SubscriptionId,
        error: Refusal,
    },
    /// Server time for display. It does not advance or enter the replay stream.
    Clock { now: Timestamp },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum Refusal {
    NotRecordedYet { surface: Surface },
    NotFound,
    InvalidWindow,
    InvalidBucketRange,
    InvalidSearch,
    InvalidCursor { problem: CursorProblem },
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorProblem {
    InvalidToken,
    DifferentQuery,
    DifferentStore,
    BeyondHead,
}
