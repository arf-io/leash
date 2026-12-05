//! Live store driver over the `leash-api` transport.
//!
//! Translates typed [`leash_api::QueryResult`] and [`leash_api::QueryDelta`] messages into
//! atomic [`crate::store::Change`] batches for [`crate::store::Store`], owns per-subscription
//! replay [`leash_api::Cursor`]s, and handles cursor-based reconnect and snapshot resync
//! (INV-06).

use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU32;
use std::sync::Arc;

use leash_api::{
    ClientMessage, Cursor, FrameError, Query, QueryDelta, QueryResult, Refusal, RequestId,
    RowChange, ScoreBounds, ServerMessage, SubscriptionId, Surface,
};
use leash_model::Timestamp;
use serde::Serialize;

use crate::store::{Change, SortKey, Store, StoreError, Value};

/// View variable name updated with server display time (never enters replay cursors).
pub const NOW_VAR: &str = "$now";

/// Synchronous Live API message transport. Implemented directly for [`leash_api::LocalClient`].
pub trait LiveTransport {
    fn send(&mut self, message: &ClientMessage) -> Result<(), FrameError>;
    fn receive(&mut self) -> Result<Option<ServerMessage>, FrameError>;
}

#[cfg(unix)]
impl LiveTransport for leash_api::LocalClient {
    fn send(&mut self, message: &ClientMessage) -> Result<(), FrameError> {
        leash_api::LocalClient::send(self, message)
    }

    fn receive(&mut self) -> Result<Option<ServerMessage>, FrameError> {
        leash_api::LocalClient::receive(self)
    }
}

/// A subscription managed by [`LiveSession`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubscriptionSpec {
    pub name: Arc<str>,
    pub query: Query,
    pub clock_period_ms: Option<NonZeroU32>,
}

impl SubscriptionSpec {
    pub fn new(name: impl Into<Arc<str>>, query: Query) -> Self {
        Self {
            name: name.into(),
            query,
            clock_period_ms: None,
        }
    }

    pub fn with_clock_period(mut self, period_ms: NonZeroU32) -> Self {
        self.clock_period_ms = Some(period_ms);
        self
    }
}

/// Outcome of processing one inbound [`ServerMessage`] (or EOF) in [`LiveSession::step`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepOutcome {
    /// A snapshot or delta was applied atomically and its cursor retained.
    Applied { name: Arc<str>, cursor: Cursor },
    /// The server acknowledged a cursor resume; the existing snapshot remains valid.
    Resumed { name: Arc<str>, after: Cursor },
    /// Server rejected a cursor or a delta disagreed with the local window; a fresh snapshot
    /// subscription (`after: None`) was sent automatically.
    ResyncRequested { name: Arc<str> },
    /// The daemon does not record this surface yet; stored as [`crate::store::Entry::NotRecorded`].
    NotRecorded { name: Arc<str>, surface: Surface },
    /// A non-recoverable query refusal (e.g. `NotFound`, `InvalidWindow`, `Unavailable`).
    Refused { name: Arc<str>, error: Refusal },
    /// An active subscription ended; the last applied cursor is retained for reconnect.
    SubscriptionEnded { name: Arc<str>, error: Refusal },
    /// One-shot query result arrived (not tied to a managed subscription).
    QueryResult {
        request_id: RequestId,
        cursor: Cursor,
        now: Timestamp,
        result: Box<QueryResult>,
    },
    /// Server display time updated `$now` without advancing any cursor.
    Clock { now: Timestamp },
    /// A message for a subscription this session retired on this connection: the server
    /// pipelined it before honouring the unsubscribe. Dropped without effect.
    Stale { subscription_id: SubscriptionId },
    /// Clean EOF from the server; cursors remain retained for [`LiveSession::reconnect`].
    Disconnected,
}

#[derive(Debug)]
pub enum LiveError {
    Transport(FrameError),
    Store(StoreError),
    Encode(String),
    NonFiniteNumber,
    UnknownRequest(RequestId),
    UnknownSubscription(SubscriptionId),
    CursorMismatch {
        name: Arc<str>,
        expected: Option<Cursor>,
        received: Cursor,
    },
}

impl fmt::Display for LiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LiveError::Transport(err) => write!(f, "live transport error: {err}"),
            LiveError::Store(err) => write!(f, "reactive store error: {err}"),
            LiveError::Encode(msg) => write!(f, "failed to encode projection value: {msg}"),
            LiveError::NonFiniteNumber => write!(f, "projection contains a non-finite number"),
            LiveError::UnknownRequest(id) => {
                write!(f, "server replied to unknown request {}", id.0)
            }
            LiveError::UnknownSubscription(id) => {
                write!(f, "server sent message for unknown subscription {}", id.0)
            }
            LiveError::CursorMismatch {
                name,
                expected,
                received,
            } => write!(
                f,
                "server resumed `{name}` at cursor `{}` instead of `{}`",
                received.0,
                expected.as_ref().map_or("<none>", |c| c.0.as_str())
            ),
        }
    }
}

impl std::error::Error for LiveError {}

impl From<FrameError> for LiveError {
    fn from(value: FrameError) -> Self {
        LiveError::Transport(value)
    }
}

impl From<StoreError> for LiveError {
    fn from(value: StoreError) -> Self {
        LiveError::Store(value)
    }
}

/// Convert a `serde_json::Value` into a reactive store [`Value`], refusing non-finite numbers.
pub fn json_to_value(json: &serde_json::Value) -> Result<Value, LiveError> {
    match json {
        serde_json::Value::Null => Ok(Value::Null),
        serde_json::Value::Bool(b) => Ok(Value::Bool(*b)),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(Value::Int(i))
            } else if let Some(u) = n.as_u64() {
                if let Ok(i) = i64::try_from(u) {
                    Ok(Value::Int(i))
                } else {
                    Ok(Value::Float(u as f64))
                }
            } else if let Some(f) = n.as_f64() {
                if f.is_finite() {
                    Ok(Value::Float(f))
                } else {
                    Err(LiveError::NonFiniteNumber)
                }
            } else {
                Err(LiveError::NonFiniteNumber)
            }
        }
        serde_json::Value::String(s) => Ok(Value::Text(Arc::from(s.as_str()))),
        serde_json::Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(json_to_value(item)?);
            }
            Ok(Value::List(out))
        }
        serde_json::Value::Object(map) => {
            let mut out = BTreeMap::new();
            for (k, v) in map {
                out.insert(Arc::from(k.as_str()), json_to_value(v)?);
            }
            Ok(Value::Record(out))
        }
    }
}

fn serialize_to_value<T: Serialize>(value: &T) -> Result<Value, LiveError> {
    let json = serde_json::to_value(value).map_err(|err| LiveError::Encode(err.to_string()))?;
    json_to_value(&json)
}

/// Canonical snake_case label for an unrecorded [`Surface`].
pub fn surface_name(surface: Surface) -> &'static str {
    match surface {
        Surface::MeaningSearch => "meaning_search",
        Surface::OpenHolds => "open_holds",
        Surface::LedgerHead => "ledger_head",
        Surface::FileEffects => "file_effects",
        Surface::Terminal => "terminal",
        Surface::Linked => "linked",
        Surface::Plan => "plan",
        Surface::RecordDetail => "record_detail",
        Surface::FileVersion => "file_version",
    }
}

/// View variable name holding optional score bounds alongside a `PackLanes` or `Score` query.
pub fn score_bounds_var(name: &str) -> Arc<str> {
    Arc::from(format!("${name}_score_bounds"))
}

fn score_bounds_change(name: &str, bounds: Option<ScoreBounds>) -> Result<Change, LiveError> {
    let value = match bounds {
        Some(b) => serialize_to_value(&b)?,
        None => Value::Null,
    };
    Ok(Change::Single {
        name: score_bounds_var(name),
        value,
    })
}

fn now_change(now: Timestamp) -> Change {
    Change::Single {
        name: Arc::from(NOW_VAR),
        value: Value::Int(now.unix_micros()),
    }
}

fn key_string<K: Serialize>(key: &K) -> Result<Arc<str>, LiveError> {
    match serde_json::to_value(key).map_err(|err| LiveError::Encode(err.to_string()))? {
        serde_json::Value::String(s) => Ok(Arc::from(s)),
        other => Ok(Arc::from(other.to_string())),
    }
}

fn score_key_string(key: &leash_api::ScoreKey) -> Arc<str> {
    Arc::from(format!("{}:{}", key.agent, key.bucket_index))
}

/// Translate a typed [`QueryResult`] snapshot into an atomic [`Change`] batch for [`Store`].
pub fn result_to_changes(
    name: &str,
    now: Timestamp,
    result: &QueryResult,
) -> Result<Vec<Change>, LiveError> {
    let entry_name: Arc<str> = Arc::from(name);
    let mut changes = Vec::new();
    match result {
        QueryResult::PackOverview(overview) => {
            changes.push(Change::Single {
                name: entry_name,
                value: serialize_to_value(overview)?,
            });
        }
        QueryResult::PackLanes(pack_lanes) => {
            let mut rows = Vec::with_capacity(pack_lanes.lanes.rows.len());
            for row in &pack_lanes.lanes.rows {
                rows.push((
                    key_string(&row.key)?,
                    SortKey::new(row.sort_key.0.as_bytes()),
                    serialize_to_value(&row.item)?,
                ));
            }
            changes.push(Change::Snapshot {
                name: entry_name,
                rows,
                total: pack_lanes.lanes.position.total,
                before: pack_lanes.lanes.position.before,
            });
            changes.push(score_bounds_change(name, pack_lanes.score_bounds)?);
        }
        QueryResult::Score(score) => {
            let mut rows = Vec::with_capacity(score.rows.len());
            for row in &score.rows {
                rows.push((
                    score_key_string(&row.key),
                    SortKey::new(row.sort_key.0.as_bytes()),
                    serialize_to_value(&row.item)?,
                ));
            }
            let total = rows.len() as u64;
            changes.push(Change::Snapshot {
                name: entry_name,
                rows,
                total,
                before: 0,
            });
            changes.push(score_bounds_change(name, score.bounds)?);
        }
        QueryResult::Moment(moment) => {
            changes.push(Change::Single {
                name: entry_name,
                value: serialize_to_value(moment.as_ref())?,
            });
        }
        QueryResult::AgentOverview(overview) => {
            changes.push(Change::Single {
                name: entry_name,
                value: serialize_to_value(overview.as_ref())?,
            });
        }
        QueryResult::AgentSessions(sessions) => {
            let mut rows = Vec::with_capacity(sessions.rows.len());
            for row in &sessions.rows {
                rows.push((
                    key_string(&row.key)?,
                    SortKey::new(row.sort_key.0.as_bytes()),
                    serialize_to_value(&row.item)?,
                ));
            }
            changes.push(Change::Snapshot {
                name: entry_name,
                rows,
                total: sessions.position.total,
                before: sessions.position.before,
            });
        }
        QueryResult::Feed(feed) => {
            let mut rows = Vec::with_capacity(feed.rows.len());
            for row in &feed.rows {
                rows.push((
                    key_string(&row.key)?,
                    SortKey::new(row.sort_key.0.as_bytes()),
                    serialize_to_value(&row.item)?,
                ));
            }
            changes.push(Change::Snapshot {
                name: entry_name,
                rows,
                total: feed.position.total,
                before: feed.position.before,
            });
        }
        QueryResult::RecordDetail(detail) => {
            changes.push(Change::Single {
                name: entry_name,
                value: serialize_to_value(detail)?,
            });
        }
        QueryResult::Linked(links) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(links)?,
        }),
        QueryResult::FileEffects(effects) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(effects)?,
        }),
        QueryResult::Strata(points) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(points)?,
        }),
        QueryResult::SearchText(matches) | QueryResult::SearchVector(matches) => {
            changes.push(Change::Single {
                name: entry_name,
                value: serialize_to_value(matches)?,
            })
        }
        QueryResult::FileStory(story) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(story)?,
        }),
        QueryResult::Browse(v) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(v)?,
        }),
        QueryResult::Proof(v) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(v)?,
        }),
        QueryResult::FileDiff(diff) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(diff)?,
        }),
        QueryResult::FileVersion(version) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(version)?,
        }),
    }
    changes.push(now_change(now));
    Ok(changes)
}

fn push_row_changes<K: Serialize, V: Serialize>(
    entry_name: &Arc<str>,
    row_changes: &[RowChange<K, V>],
    out: &mut Vec<Change>,
) -> Result<(), LiveError> {
    for row_change in row_changes {
        match row_change {
            RowChange::Upsert {
                key,
                sort_key,
                item,
            } => out.push(Change::Upsert {
                name: entry_name.clone(),
                key: key_string(key)?,
                sort: SortKey::new(sort_key.0.as_bytes()),
                value: serialize_to_value(item)?,
            }),
            RowChange::Remove { key } => out.push(Change::Remove {
                name: entry_name.clone(),
                key: key_string(key)?,
            }),
        }
    }
    Ok(())
}

/// Translate a typed [`QueryDelta`] into an atomic [`Change`] batch for [`Store`].
pub fn delta_to_changes(
    name: &str,
    now: Timestamp,
    delta: &QueryDelta,
) -> Result<Vec<Change>, LiveError> {
    let entry_name: Arc<str> = Arc::from(name);
    let mut changes = Vec::new();
    match delta {
        QueryDelta::PackOverview(overview) => {
            changes.push(Change::Single {
                name: entry_name,
                value: serialize_to_value(overview)?,
            });
        }
        QueryDelta::PackLanes(pack_lanes) => {
            push_row_changes(&entry_name, &pack_lanes.lanes.changes, &mut changes)?;
            changes.push(Change::Counts {
                name: entry_name,
                total: pack_lanes.lanes.position.total,
                before: pack_lanes.lanes.position.before,
            });
            changes.push(score_bounds_change(name, pack_lanes.score_bounds)?);
        }
        QueryDelta::Score(score) => {
            for row_change in &score.changes {
                match row_change {
                    RowChange::Upsert {
                        key,
                        sort_key,
                        item,
                    } => changes.push(Change::Upsert {
                        name: entry_name.clone(),
                        key: score_key_string(key),
                        sort: SortKey::new(sort_key.0.as_bytes()),
                        value: serialize_to_value(item)?,
                    }),
                    RowChange::Remove { key } => changes.push(Change::Remove {
                        name: entry_name.clone(),
                        key: score_key_string(key),
                    }),
                }
            }
            changes.push(score_bounds_change(name, score.bounds)?);
        }
        QueryDelta::Moment(moment) => {
            changes.push(Change::Single {
                name: entry_name,
                value: serialize_to_value(moment.as_ref())?,
            });
        }
        QueryDelta::AgentOverview(overview) => {
            changes.push(Change::Single {
                name: entry_name,
                value: serialize_to_value(overview.as_ref())?,
            });
        }
        QueryDelta::AgentSessions(sessions) => {
            push_row_changes(&entry_name, &sessions.changes, &mut changes)?;
            changes.push(Change::Counts {
                name: entry_name,
                total: sessions.position.total,
                before: sessions.position.before,
            });
        }
        QueryDelta::Feed(feed) => {
            push_row_changes(&entry_name, &feed.changes, &mut changes)?;
            changes.push(Change::Counts {
                name: entry_name,
                total: feed.position.total,
                before: feed.position.before,
            });
        }
        QueryDelta::RecordDetail(detail) => {
            changes.push(Change::Single {
                name: entry_name,
                value: serialize_to_value(detail)?,
            });
        }
        QueryDelta::Linked(links) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(links)?,
        }),
        QueryDelta::FileEffects(effects) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(effects)?,
        }),
        QueryDelta::Strata(points) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(points)?,
        }),
        QueryDelta::SearchText(matches) | QueryDelta::SearchVector(matches) => {
            changes.push(Change::Single {
                name: entry_name,
                value: serialize_to_value(matches)?,
            })
        }
        QueryDelta::FileStory(story) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(story)?,
        }),
        QueryDelta::Browse(v) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(v)?,
        }),
        QueryDelta::Proof(v) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(v)?,
        }),
        QueryDelta::FileDiff(diff) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(diff)?,
        }),
        QueryDelta::FileVersion(version) => changes.push(Change::Single {
            name: entry_name,
            value: serialize_to_value(version)?,
        }),
    }
    changes.push(now_change(now));
    Ok(changes)
}

#[derive(Clone, Debug)]
struct ManagedSubscription {
    spec: SubscriptionSpec,
    last_cursor: Option<Cursor>,
    active_sub: Option<SubscriptionId>,
    pending_request: Option<RequestId>,
}

/// Manages Live API subscriptions, replay cursors, reconnect resumes, and snapshot resyncs
/// over any [`LiveTransport`] (such as [`leash_api::LocalClient`]).
#[derive(Debug, Default)]
pub struct LiveSession {
    next_request_id: u64,
    subscriptions: BTreeMap<Arc<str>, ManagedSubscription>,
    /// Subscription ids this session unsubscribed or saw end on the current connection.
    /// A Delta the server pipelined before honouring the unsubscribe routes here and is
    /// dropped as [`StepOutcome::Stale`], never an error; an id that was never issued is
    /// still refused. Ids are the connection's, so a disconnect clears the memory.
    retired_subs: Vec<SubscriptionId>,
}

impl LiveSession {
    pub fn new() -> Self {
        Self {
            next_request_id: 1,
            subscriptions: BTreeMap::new(),
            retired_subs: Vec::new(),
        }
    }

    /// Remember a subscription id retired on this connection. The memory is bounded: a
    /// session retires a handful of ids between reconnects, and the oldest are the least
    /// likely to straggle.
    fn retire(&mut self, subscription_id: SubscriptionId) {
        const KEPT: usize = 64;
        if !self.retired_subs.contains(&subscription_id) {
            self.retired_subs.push(subscription_id);
            if self.retired_subs.len() > KEPT {
                self.retired_subs.remove(0);
            }
        }
    }

    fn alloc_request_id(&mut self) -> RequestId {
        let id = RequestId(self.next_request_id);
        self.next_request_id = self.next_request_id.wrapping_add(1).max(1);
        id
    }

    /// Last durably applied cursor for a named subscription.
    pub fn cursor(&self, name: &str) -> Option<&Cursor> {
        self.subscriptions
            .get(name)
            .and_then(|sub| sub.last_cursor.as_ref())
    }

    pub fn pending(&self, name: &str) -> bool {
        self.subscriptions
            .get(name)
            .is_some_and(|s| s.pending_request.is_some())
    }

    /// Number of subscriptions currently confirmed active on the current connection.
    pub fn active_count(&self) -> usize {
        self.subscriptions
            .values()
            .filter(|sub| sub.active_sub.is_some())
            .count()
    }

    /// Number of tracked subscriptions (active, pending, or awaiting reconnect).
    pub fn subscription_count(&self) -> usize {
        self.subscriptions.len()
    }

    /// Subscribe (or re-subscribe) a named query on the current connection.
    ///
    /// If `spec.name` already exists with the same query, its retained cursor is sent as `after`.
    /// If the query changed, any previous active subscription is unsubscribed and its cursor is
    /// cleared before sending a fresh subscription.
    pub fn subscribe(
        &mut self,
        transport: &mut impl LiveTransport,
        spec: SubscriptionSpec,
    ) -> Result<RequestId, LiveError> {
        let mut retained_cursor = None;
        let mut old_sub = None;
        if let Some(existing) = self.subscriptions.get(&spec.name) {
            if let Some(active) = existing.active_sub {
                transport.send(&ClientMessage::Unsubscribe {
                    subscription_id: active,
                })?;
                old_sub = Some(active);
            }
            if existing.spec.query == spec.query {
                retained_cursor = existing.last_cursor.clone();
            }
        }
        if let Some(active) = old_sub {
            self.retire(active);
        }
        let request_id = self.alloc_request_id();
        transport.send(&ClientMessage::Subscribe {
            request_id,
            query: spec.query.clone(),
            after: retained_cursor.clone(),
            clock_period_ms: spec.clock_period_ms,
        })?;
        self.subscriptions.insert(
            spec.name.clone(),
            ManagedSubscription {
                spec,
                last_cursor: retained_cursor,
                active_sub: None,
                pending_request: Some(request_id),
            },
        );
        Ok(request_id)
    }

    /// Drop a named subscription, sending `Unsubscribe` if connected and removing its store entry.
    pub fn unsubscribe(
        &mut self,
        transport: Option<&mut impl LiveTransport>,
        store: &mut Store,
        name: &str,
    ) -> Result<(), LiveError> {
        if let Some(sub) = self.subscriptions.remove(name) {
            if let (Some(transport), Some(subscription_id)) = (transport, sub.active_sub) {
                transport.send(&ClientMessage::Unsubscribe { subscription_id })?;
            }
            store.apply(&[Change::Drop {
                name: Arc::from(name),
            }])?;
        }
        Ok(())
    }

    /// Clear connection-scoped IDs (after EOF or transport error) while retaining every cursor.
    pub fn mark_disconnected(&mut self) {
        // Subscription ids are the connection's; nothing can straggle across one.
        self.retired_subs.clear();
        for sub in self.subscriptions.values_mut() {
            sub.active_sub = None;
            sub.pending_request = None;
        }
    }

    /// Re-subscribe every tracked query on a newly connected transport using each query's
    /// last applied cursor as `after`.
    pub fn reconnect(&mut self, transport: &mut impl LiveTransport) -> Result<usize, LiveError> {
        self.mark_disconnected();
        let names: Vec<Arc<str>> = self.subscriptions.keys().cloned().collect();
        for name in &names {
            let request_id = self.alloc_request_id();
            let sub = self
                .subscriptions
                .get_mut(name)
                .expect("key came from subscriptions map");
            transport.send(&ClientMessage::Subscribe {
                request_id,
                query: sub.spec.query.clone(),
                after: sub.last_cursor.clone(),
                clock_period_ms: sub.spec.clock_period_ms,
            })?;
            sub.pending_request = Some(request_id);
        }
        Ok(names.len())
    }

    /// Receive and apply one message from `transport`.
    pub fn step(
        &mut self,
        transport: &mut impl LiveTransport,
        store: &mut Store,
    ) -> Result<StepOutcome, LiveError> {
        match transport.receive() {
            Ok(None) => {
                self.mark_disconnected();
                Ok(StepOutcome::Disconnected)
            }
            Err(err) => {
                self.mark_disconnected();
                Err(LiveError::Transport(err))
            }
            Ok(Some(message)) => self.handle_message(transport, store, message),
        }
    }

    fn find_by_request(&self, request_id: RequestId) -> Option<Arc<str>> {
        self.subscriptions
            .iter()
            .find_map(|(name, sub)| (sub.pending_request == Some(request_id)).then(|| name.clone()))
    }

    fn find_by_subscription(&self, subscription_id: SubscriptionId) -> Option<Arc<str>> {
        self.subscriptions
            .iter()
            .find_map(|(name, sub)| (sub.active_sub == Some(subscription_id)).then(|| name.clone()))
    }

    fn request_fresh_snapshot(
        &mut self,
        transport: &mut impl LiveTransport,
        name: &Arc<str>,
    ) -> Result<(), LiveError> {
        let request_id = self.alloc_request_id();
        let sub = self
            .subscriptions
            .get_mut(name)
            .expect("subscription exists when requesting fresh snapshot");
        sub.last_cursor = None;
        let was_active = sub.active_sub.take();
        sub.pending_request = Some(request_id);
        let query = sub.spec.query.clone();
        let clock_period_ms = sub.spec.clock_period_ms;
        if let Some(active) = was_active {
            self.retire(active);
        }
        transport.send(&ClientMessage::Subscribe {
            request_id,
            query,
            after: None,
            clock_period_ms,
        })?;
        Ok(())
    }

    fn handle_message(
        &mut self,
        transport: &mut impl LiveTransport,
        store: &mut Store,
        message: ServerMessage,
    ) -> Result<StepOutcome, LiveError> {
        match message {
            ServerMessage::QueryResult {
                request_id,
                cursor,
                now,
                result,
            } => Ok(StepOutcome::QueryResult {
                request_id,
                cursor,
                now,
                result: Box::new(result),
            }),
            ServerMessage::Snapshot {
                request_id,
                subscription_id,
                cursor,
                now,
                result,
            } => {
                let Some(name) = self.find_by_request(request_id) else {
                    return Err(LiveError::UnknownRequest(request_id));
                };
                let changes = result_to_changes(&name, now, &result)?;
                store.apply(&changes)?;
                let sub = self
                    .subscriptions
                    .get_mut(&name)
                    .expect("subscription exists");
                sub.pending_request = None;
                sub.active_sub = Some(subscription_id);
                sub.last_cursor = Some(cursor.clone());
                Ok(StepOutcome::Applied { name, cursor })
            }
            ServerMessage::Subscribed {
                request_id,
                subscription_id,
                after,
            } => {
                let Some(name) = self.find_by_request(request_id) else {
                    return Err(LiveError::UnknownRequest(request_id));
                };
                let sub = self
                    .subscriptions
                    .get_mut(&name)
                    .expect("subscription exists");
                // Strict on purpose (r27 note 2): a resume ack naming a cursor this
                // session does not hold means the two sides disagree about history, and
                // refusing beats drawing from a desynced window. A server acking a fresh
                // subscribe answers with Snapshot, never Subscribed.
                if sub.last_cursor.as_ref() != Some(&after) {
                    return Err(LiveError::CursorMismatch {
                        name,
                        expected: sub.last_cursor.clone(),
                        received: after,
                    });
                }
                sub.pending_request = None;
                sub.active_sub = Some(subscription_id);
                Ok(StepOutcome::Resumed { name, after })
            }
            ServerMessage::Delta {
                subscription_id,
                cursor,
                now,
                change,
            } => {
                let Some(name) = self.find_by_subscription(subscription_id) else {
                    if self.retired_subs.contains(&subscription_id) {
                        return Ok(StepOutcome::Stale { subscription_id });
                    }
                    return Err(LiveError::UnknownSubscription(subscription_id));
                };
                let changes = delta_to_changes(&name, now, &change)?;
                match store.apply(&changes) {
                    Ok(_) => {
                        let sub = self
                            .subscriptions
                            .get_mut(&name)
                            .expect("subscription exists");
                        sub.last_cursor = Some(cursor.clone());
                        Ok(StepOutcome::Applied { name, cursor })
                    }
                    Err(StoreError::NoSuchRow { .. } | StoreError::NotRows { .. }) => {
                        // Store and server disagreed on window state: never patch over.
                        // Unsubscribe and take a fresh snapshot instead.
                        transport.send(&ClientMessage::Unsubscribe { subscription_id })?;
                        self.retire(subscription_id);
                        self.request_fresh_snapshot(transport, &name)?;
                        Ok(StepOutcome::ResyncRequested { name })
                    }
                    Err(err) => Err(LiveError::Store(err)),
                }
            }
            ServerMessage::Refused { request_id, error } => {
                let Some(name) = self.find_by_request(request_id) else {
                    return Err(LiveError::UnknownRequest(request_id));
                };
                match error {
                    Refusal::InvalidCursor { .. } => {
                        self.request_fresh_snapshot(transport, &name)?;
                        Ok(StepOutcome::ResyncRequested { name })
                    }
                    Refusal::NotRecordedYet { surface } => {
                        let sub = self
                            .subscriptions
                            .get_mut(&name)
                            .expect("subscription exists");
                        sub.pending_request = None;
                        store.apply(&[Change::NotRecorded {
                            name: name.clone(),
                            surface: Arc::from(surface_name(surface)),
                        }])?;
                        Ok(StepOutcome::NotRecorded { name, surface })
                    }
                    other => {
                        let sub = self
                            .subscriptions
                            .get_mut(&name)
                            .expect("subscription exists");
                        sub.pending_request = None;
                        Ok(StepOutcome::Refused { name, error: other })
                    }
                }
            }
            ServerMessage::SubscriptionEnded {
                subscription_id,
                error,
            } => {
                let Some(name) = self.find_by_subscription(subscription_id) else {
                    if self.retired_subs.contains(&subscription_id) {
                        return Ok(StepOutcome::Stale { subscription_id });
                    }
                    return Err(LiveError::UnknownSubscription(subscription_id));
                };
                self.retire(subscription_id);
                let sub = self
                    .subscriptions
                    .get_mut(&name)
                    .expect("subscription exists");
                // The ended subscription keeps its pending request, if a resubscribe is in
                // flight: its answer still arrives and routes by request id.
                sub.active_sub = None;
                if let Refusal::NotRecordedYet { surface } = error {
                    store.apply(&[Change::NotRecorded {
                        name: name.clone(),
                        surface: Arc::from(surface_name(surface)),
                    }])?;
                    return Ok(StepOutcome::NotRecorded { name, surface });
                }
                Ok(StepOutcome::SubscriptionEnded { name, error })
            }
            ServerMessage::Clock { now } => {
                store.apply(&[now_change(now)])?;
                Ok(StepOutcome::Clock { now })
            }
        }
    }
}
