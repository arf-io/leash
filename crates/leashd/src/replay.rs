use leash_api::{Cursor, QueryResult, RequestId, ServerMessage, SubscriptionId};
use leash_model::Timestamp;

use crate::{view_delta, CursorScope};

/// A query result at a committed store position. When resuming, the source
/// supplies the result as of the decoded position before replaying later commits.
pub struct Subscription {
    id: SubscriptionId,
    scope: CursorScope,
    position: u64,
    current: QueryResult,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayError {
    UnorderedPosition { current: u64, received: u64 },
    ChangedView,
}

impl Subscription {
    pub fn new(id: SubscriptionId, scope: CursorScope, position: u64, result: QueryResult) -> Self {
        Self {
            id,
            scope,
            position,
            current: result,
        }
    }

    pub fn snapshot(&self, request_id: RequestId, now: Timestamp) -> ServerMessage {
        ServerMessage::Snapshot {
            request_id,
            subscription_id: self.id,
            cursor: Cursor(self.scope.encode(self.position)),
            now,
            result: self.current.clone(),
        }
    }

    pub fn resumed(&self, request_id: RequestId) -> ServerMessage {
        ServerMessage::Subscribed {
            request_id,
            subscription_id: self.id,
            after: Cursor(self.scope.encode(self.position)),
        }
    }

    pub fn position(&self) -> u64 {
        self.position
    }

    /// Advance across one complete cursor group from the journal.
    /// An unchanged view advances only the server's read position.
    pub fn advance(
        &mut self,
        position: u64,
        result: QueryResult,
        now: Timestamp,
    ) -> Result<Option<ServerMessage>, ReplayError> {
        if position <= self.position {
            return Err(ReplayError::UnorderedPosition {
                current: self.position,
                received: position,
            });
        }
        let change = view_delta(&self.current, &result).map_err(|_| ReplayError::ChangedView)?;
        self.current = result;
        self.position = position;
        Ok(change.map(|change| ServerMessage::Delta {
            subscription_id: self.id,
            cursor: Cursor(self.scope.encode(position)),
            now,
            change,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use leash_api::{PackOverview, QueryDelta, ScoreRows};

    fn scope() -> CursorScope {
        CursorScope::new(b"sample-store", b"pack-overview")
    }

    fn now() -> Timestamp {
        Timestamp::from_unix_micros(10).unwrap()
    }

    fn overview(live_agents: u64) -> QueryResult {
        QueryResult::PackOverview(PackOverview {
            name: "tidewatch".into(),
            agents: 3,
            live_agents,
            spend_today: None,
        })
    }

    #[test]
    fn initial_rows_and_their_position_share_one_snapshot() {
        let subscription = Subscription::new(SubscriptionId(1), scope(), 3, overview(1));
        assert_eq!(
            subscription.snapshot(RequestId(2), now()),
            ServerMessage::Snapshot {
                request_id: RequestId(2),
                subscription_id: SubscriptionId(1),
                cursor: Cursor(scope().encode(3)),
                now: now(),
                result: overview(1),
            }
        );
    }

    #[test]
    fn reconnecting_replays_only_changes_after_the_last_applied_cursor() {
        let mut first = Subscription::new(SubscriptionId(1), scope(), 3, overview(1));
        let first_change = first.advance(4, overview(2), now()).unwrap().unwrap();
        let ServerMessage::Delta { cursor, .. } = first_change else {
            panic!("expected a delta");
        };
        assert_eq!(scope().decode(&cursor.0, 6), Ok(4));
        assert_eq!(first.advance(5, overview(2), now()), Ok(None));
        let second_change = first.advance(6, overview(3), now()).unwrap().unwrap();

        let mut resumed = Subscription::new(SubscriptionId(1), scope(), 4, overview(2));
        assert_eq!(
            resumed.resumed(RequestId(3)),
            ServerMessage::Subscribed {
                request_id: RequestId(3),
                subscription_id: SubscriptionId(1),
                after: cursor,
            }
        );
        assert_eq!(resumed.advance(5, overview(2), now()), Ok(None));
        let replay = resumed.advance(6, overview(3), now()).unwrap().unwrap();
        assert_eq!(replay, second_change);
        assert!(matches!(
            replay,
            ServerMessage::Delta {
                change: QueryDelta::PackOverview(PackOverview { live_agents: 3, .. }),
                ..
            }
        ));
    }

    #[test]
    fn invalid_updates_do_not_advance_the_subscription() {
        let mut subscription = Subscription::new(SubscriptionId(1), scope(), 4, overview(1));
        assert_eq!(
            subscription.advance(4, overview(3), now()),
            Err(ReplayError::UnorderedPosition {
                current: 4,
                received: 4,
            })
        );
        assert_eq!(
            subscription.advance(
                5,
                QueryResult::Score(ScoreRows {
                    bounds: None,
                    rows: vec![]
                }),
                now()
            ),
            Err(ReplayError::ChangedView)
        );
        assert!(subscription
            .advance(5, overview(2), now())
            .unwrap()
            .is_some());
    }
}
