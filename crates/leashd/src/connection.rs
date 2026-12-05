use std::collections::BTreeMap;
use std::io;
use std::num::{NonZeroU32, NonZeroUsize};
use std::time::Duration;

use leash_api::{
    ClientMessage, Cursor, CursorProblem, Query, QueryResult, Refusal, RequestId, ServerMessage,
    SubscriptionId,
};
use leash_model::Timestamp;

use crate::{CursorError, CursorScope, Subscription};

pub struct ViewAt {
    pub position: u64,
    pub result: QueryResult,
}

/// Supplies consistent snapshots and one result per complete cursor group.
/// The transport registers for wake-up hints before accepting a subscription.
pub trait ViewSource {
    fn generation(&self) -> &[u8];
    fn snapshot(&mut self, query: &Query) -> Result<ViewAt, Refusal>;
    fn at(&mut self, query: &Query, position: u64) -> Result<QueryResult, Refusal>;
    /// Return groups in order. A short page means the read reached its watermark.
    fn after(
        &mut self,
        query: &Query,
        position: u64,
        limit: NonZeroUsize,
    ) -> Result<Vec<ViewAt>, Refusal>;
}

struct Active {
    query: Query,
    subscription: Subscription,
    clock_period_ms: Option<NonZeroU32>,
}

pub struct Connection<S> {
    source: S,
    active: BTreeMap<u64, Active>,
    next_subscription_id: u64,
    page_size: NonZeroUsize,
}

impl<S: ViewSource> Connection<S> {
    pub fn new(source: S, page_size: NonZeroUsize) -> Self {
        Self {
            source,
            active: BTreeMap::new(),
            next_subscription_id: 1,
            page_size,
        }
    }

    pub fn request(&mut self, message: ClientMessage, now: Timestamp) -> Option<ServerMessage> {
        let (request_id, reply) = match message {
            ClientMessage::Query { request_id, query } => {
                (request_id, self.query(request_id, query, now))
            }
            ClientMessage::Subscribe {
                request_id,
                query,
                after,
                clock_period_ms,
            } => (
                request_id,
                self.subscribe(request_id, query, after, clock_period_ms, now),
            ),
            ClientMessage::Unsubscribe { subscription_id } => {
                self.active.remove(&subscription_id.0);
                return None;
            }
        };
        Some(reply.unwrap_or_else(|error| ServerMessage::Refused { request_id, error }))
    }

    /// The transport sends clock notifications independently of store changes.
    pub fn clock_interval(&self) -> Option<Duration> {
        self.active
            .values()
            .filter_map(|active| active.clock_period_ms)
            .min()
            .map(|interval| Duration::from_millis(u64::from(interval.get())))
    }

    /// Read one page per subscription after opening it or receiving a wake-up
    /// hint. A full page means the caller should check again without waiting.
    pub fn drain_page(
        &mut self,
        now: Timestamp,
        mut emit: impl FnMut(ServerMessage) -> io::Result<()>,
    ) -> io::Result<bool> {
        let mut more = false;
        let mut ended = Vec::new();
        for (&id, active) in &mut self.active {
            match drain_view(&mut self.source, active, self.page_size, now, &mut emit)? {
                Ok(has_full_page) => more |= has_full_page,
                Err(error) => {
                    emit(ServerMessage::SubscriptionEnded {
                        subscription_id: SubscriptionId(id),
                        error,
                    })?;
                    ended.push(id);
                }
            }
        }
        for id in ended {
            self.active.remove(&id);
        }
        Ok(more)
    }

    fn scope(&self, query: &Query) -> Result<CursorScope, Refusal> {
        let encoded = serde_json::to_vec(query).map_err(|_| Refusal::Unavailable)?;
        Ok(CursorScope::new(self.source.generation(), &encoded))
    }

    fn query(
        &mut self,
        request_id: RequestId,
        query: Query,
        now: Timestamp,
    ) -> Result<ServerMessage, Refusal> {
        let scope = self.scope(&query)?;
        let snapshot = self.source.snapshot(&query)?;
        Ok(ServerMessage::QueryResult {
            request_id,
            cursor: Cursor(scope.encode(snapshot.position)),
            now,
            result: snapshot.result,
        })
    }

    fn subscribe(
        &mut self,
        request_id: RequestId,
        query: Query,
        after: Option<Cursor>,
        clock_period_ms: Option<NonZeroU32>,
        now: Timestamp,
    ) -> Result<ServerMessage, Refusal> {
        let scope = self.scope(&query)?;
        let snapshot = self.source.snapshot(&query)?;
        let (start, resumed) = match after {
            Some(cursor) => {
                let position = scope
                    .decode(&cursor.0, snapshot.position)
                    .map_err(cursor_refusal)?;
                let result = if position == snapshot.position {
                    snapshot.result
                } else {
                    self.source.at(&query, position)?
                };
                (ViewAt { position, result }, true)
            }
            None => (snapshot, false),
        };
        let id = self.next_subscription_id;
        self.next_subscription_id = id.checked_add(1).ok_or(Refusal::Unavailable)?;
        let subscription =
            Subscription::new(SubscriptionId(id), scope, start.position, start.result);
        let reply = if resumed {
            subscription.resumed(request_id)
        } else {
            subscription.snapshot(request_id, now)
        };
        self.active.insert(
            id,
            Active {
                query,
                subscription,
                clock_period_ms,
            },
        );
        Ok(reply)
    }
}

fn cursor_refusal(error: CursorError) -> Refusal {
    let problem = match error {
        CursorError::Malformed => CursorProblem::InvalidToken,
        CursorError::DifferentStore => CursorProblem::DifferentStore,
        CursorError::DifferentQuery => CursorProblem::DifferentQuery,
        CursorError::BeyondHead => CursorProblem::BeyondHead,
    };
    Refusal::InvalidCursor { problem }
}

fn drain_view(
    source: &mut impl ViewSource,
    active: &mut Active,
    page_size: NonZeroUsize,
    now: Timestamp,
    emit: &mut impl FnMut(ServerMessage) -> io::Result<()>,
) -> io::Result<Result<bool, Refusal>> {
    let page = match source.after(&active.query, active.subscription.position(), page_size) {
        Ok(page) => page,
        Err(error) => return Ok(Err(error)),
    };
    let has_full_page = page.len() >= page_size.get();
    for item in page {
        match active.subscription.advance(item.position, item.result, now) {
            Ok(Some(delta)) => emit(delta)?,
            Ok(None) => {}
            Err(_) => return Ok(Err(Refusal::Unavailable)),
        }
    }
    Ok(Ok(has_full_page))
}

#[cfg(test)]
mod tests {
    use std::ops::Bound::{Excluded, Unbounded};
    use std::sync::{Arc, Mutex};

    use leash_api::{PackOverview, QueryDelta, Surface};
    use leash_model::{HostId, PackId, SessionId};

    use super::*;

    #[derive(Clone)]
    struct History(Arc<Mutex<BTreeMap<u64, u64>>>);

    impl History {
        fn new() -> Self {
            Self(Arc::new(Mutex::new(BTreeMap::from([(1, 1)]))))
        }

        fn append(&self, position: u64, live_agents: u64) {
            self.0.lock().unwrap().insert(position, live_agents);
        }
    }

    fn pack_overview(live_agents: u64) -> QueryResult {
        QueryResult::PackOverview(PackOverview {
            name: "tidewatch".into(),
            agents: 3,
            live_agents,
            spend_today: None,
        })
    }

    impl ViewSource for History {
        fn generation(&self) -> &[u8] {
            b"sample generation"
        }

        fn snapshot(&mut self, query: &Query) -> Result<ViewAt, Refusal> {
            if !matches!(query, Query::PackOverview { .. }) {
                return Err(Refusal::NotRecordedYet {
                    surface: Surface::Terminal,
                });
            }
            let rows = self.0.lock().unwrap();
            let (&position, &agents) = rows.last_key_value().unwrap();
            Ok(ViewAt {
                position,
                result: pack_overview(agents),
            })
        }

        fn at(&mut self, _: &Query, position: u64) -> Result<QueryResult, Refusal> {
            self.0
                .lock()
                .unwrap()
                .get(&position)
                .copied()
                .map(pack_overview)
                .ok_or(Refusal::NotFound)
        }

        fn after(
            &mut self,
            _: &Query,
            position: u64,
            limit: NonZeroUsize,
        ) -> Result<Vec<ViewAt>, Refusal> {
            Ok(self
                .0
                .lock()
                .unwrap()
                .range((Excluded(position), Unbounded))
                .take(limit.get())
                .map(|(&position, &agents)| ViewAt {
                    position,
                    result: pack_overview(agents),
                })
                .collect())
        }
    }

    fn now() -> Timestamp {
        Timestamp::from_unix_micros(15).unwrap()
    }

    fn query() -> Query {
        Query::PackOverview {
            pack: PackId::assign(now(), [1; 10]).unwrap(),
        }
    }

    fn connection(history: History) -> Connection<History> {
        Connection::new(history, NonZeroUsize::new(1).unwrap())
    }

    fn subscribe(after: Option<Cursor>) -> ClientMessage {
        ClientMessage::Subscribe {
            request_id: RequestId(1),
            query: query(),
            after,
            clock_period_ms: NonZeroU32::new(5000),
        }
    }

    #[test]
    fn replay_yields_between_pages_and_reconnects_from_an_applied_delta() {
        let history = History::new();
        let mut first = connection(history.clone());
        let snapshot = first.request(subscribe(None), now()).unwrap();
        assert!(
            matches!(snapshot, ServerMessage::Snapshot { result, .. } if result == pack_overview(1))
        );

        history.append(2, 2);
        history.append(3, 2);
        history.append(4, 3);
        let mut replies = Vec::new();
        for (expected_more, expected_replies) in [(true, 1), (true, 1), (true, 2), (false, 2)] {
            let more = first
                .drain_page(now(), |reply| {
                    replies.push(reply);
                    Ok(())
                })
                .unwrap();
            assert_eq!(more, expected_more);
            assert_eq!(replies.len(), expected_replies);
        }
        let ServerMessage::Delta { cursor: after, .. } = &replies[0] else {
            panic!("expected the first change");
        };
        assert!(matches!(
            replies[1],
            ServerMessage::Delta {
                change: QueryDelta::PackOverview(PackOverview { live_agents: 3, .. }),
                ..
            }
        ));

        let mut restarted = connection(history);
        assert!(matches!(
            restarted.request(subscribe(Some(after.clone())), now()),
            Some(ServerMessage::Subscribed { after: confirmed, .. }) if confirmed == *after
        ));
        let mut replayed = Vec::new();
        while restarted
            .drain_page(now(), |reply| {
                replayed.push(reply);
                Ok(())
            })
            .unwrap()
        {}
        assert_eq!(replayed, replies[1..]);
    }

    #[test]
    fn unsubscribe_releases_the_clock_and_discards_future_updates() {
        let history = History::new();
        let mut client = connection(history.clone());
        let ServerMessage::Snapshot {
            subscription_id, ..
        } = client.request(subscribe(None), now()).unwrap()
        else {
            panic!("expected a subscription");
        };
        assert_eq!(client.clock_interval(), Some(Duration::from_secs(5)));
        assert_eq!(
            client.request(ClientMessage::Unsubscribe { subscription_id }, now()),
            None
        );
        assert_eq!(client.clock_interval(), None);
        history.append(2, 2);
        assert!(!client
            .drain_page(now(), |_| panic!("unsubscribed client received a delta"))
            .unwrap());
    }

    #[test]
    fn query_returns_a_cursor_and_unavailable_queries_are_explicit() {
        let mut client = connection(History::new());
        let request_id = RequestId(5);
        assert!(matches!(
            client.request(ClientMessage::Query { request_id, query: query() }, now()),
            Some(ServerMessage::QueryResult { request_id: RequestId(5), result, .. })
                if result == pack_overview(1)
        ));
        let host = HostId::assign(now(), [2; 10]).unwrap();
        let unavailable = ClientMessage::Query {
            request_id,
            query: Query::Terminal {
                session: SessionId::of("codex", "sample", &host),
            },
        };
        assert_eq!(
            client.request(unavailable, now()),
            Some(ServerMessage::Refused {
                request_id,
                error: Refusal::NotRecordedYet {
                    surface: Surface::Terminal
                },
            })
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_real_unix_stream_carries_a_snapshot_and_a_live_delta() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::Shutdown;
        use std::os::unix::net::UnixStream;
        use std::sync::mpsc;

        use crate::serve_peer;

        let history = History::new();
        let source = history.clone();
        let (client, server) = UnixStream::pair().unwrap();
        let (registered, wake_receiver) = mpsc::channel();
        std::thread::scope(|threads| {
            let mut client = BufReader::new(client);
            client
                .get_ref()
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let server = threads.spawn(move || {
                serve_peer(
                    server,
                    connection(source),
                    NonZeroUsize::new(4096).unwrap(),
                    |wake| {
                        registered.send(wake).unwrap();
                        Ok(())
                    },
                    now,
                )
            });
            let wake = wake_receiver.recv_timeout(Duration::from_secs(5)).unwrap();
            serde_json::to_writer(client.get_mut(), &subscribe(None)).unwrap();
            client.get_mut().write_all(b"\n").unwrap();
            let mut line = String::new();
            client.read_line(&mut line).unwrap();
            assert!(matches!(
                serde_json::from_str::<ServerMessage>(&line).unwrap(),
                ServerMessage::Snapshot { result, .. } if result == pack_overview(1)
            ));

            history.append(2, 2);
            wake.notify();
            line.clear();
            client.read_line(&mut line).unwrap();
            assert!(matches!(
                serde_json::from_str::<ServerMessage>(&line).unwrap(),
                ServerMessage::Delta {
                    change: QueryDelta::PackOverview(PackOverview { live_agents: 2, .. }),
                    ..
                }
            ));
            client.get_ref().shutdown(Shutdown::Both).unwrap();
            server.join().unwrap().unwrap();
        });
    }
}
