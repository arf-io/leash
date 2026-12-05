//! Integration tests for UI-13 (`leash_ui::live::LiveSession`) over real Unix sockets
//! using `leash_api::LocalClient`.

use std::io::BufReader;
use std::num::{NonZeroU16, NonZeroU32, NonZeroUsize};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use leash_api::{
    read_request, write_reply, AgentIdentity, AgentState, AgentSummary, Anchor, BoundedText,
    ClientMessage, ControlGrade, Cost, CostKind, Cursor, CursorProblem, Feed, FeedEntry, HostLabel,
    LocalClient, PackLane, PackLanesChanges, PackLanesRows, PackOverview, Query, QueryDelta,
    QueryResult, Refusal, Row, RowChange, ScoreBounds, ScoreCell, ScoreRange, ServerMessage,
    SortKey, SubscriptionId, Surface, Window, WindowChanges, WindowPosition, WindowRows,
};
use leash_model::{AgentId, Grade, HostId, Kind, PackId, Plane, RecordId, SessionId, Timestamp};
use leash_ui::live::{
    score_bounds_var, LiveError, LiveSession, StepOutcome, SubscriptionSpec, NOW_VAR,
};
use leash_ui::store::{Entry, Store, Value};

fn temp_socket_path(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock after epoch")
        .as_nanos();
    let pid = std::process::id();
    std::env::temp_dir().join(format!("leash-ui-{tag}-{pid}-{nanos}.sock"))
}

fn ts(us: i64) -> Timestamp {
    Timestamp::from_unix_micros(us).expect("valid timestamp")
}

fn rec(tag: u8) -> RecordId {
    format!("rc_{}", format!("{tag:02x}").repeat(32))
        .parse()
        .expect("valid record id")
}

fn sample_ids() -> (PackId, AgentId, SessionId, HostId) {
    let now = ts(1_700_000_000_000_000);
    let host = HostId::assign(now, [4; 10]).unwrap();
    let session = SessionId::of("claude", "s1", &host);
    (
        PackId::assign(now, [1; 10]).unwrap(),
        AgentId::assign(now, [2; 10]).unwrap(),
        session,
        host,
    )
}

fn sample_lane(
    session: SessionId,
    host: HostId,
    name: &str,
    tokens: u64,
    bucket_index: i64,
) -> PackLane {
    PackLane {
        summary: AgentSummary {
            identity: AgentIdentity {
                ordinal: 0,
                name: name.to_owned(),
                role: Some("builder".to_owned()),
            },
            session,
            state: AgentState::Working,
            control: ControlGrade::Wrapped,
            harness: "claude".to_owned(),
            model: Some("opus".to_owned()),
            host: HostLabel {
                id: host,
                name: Some("dev".to_owned()),
            },
            tokens: Some(tokens),
        },
        score: vec![ScoreCell {
            bucket_index,
            count: 3,
            kind: Some(Kind::ToolCall),
        }],
    }
}

fn sample_feed_entry(at: i64, text: &str) -> FeedEntry {
    FeedEntry {
        at: ts(at),
        kind: Kind::Prose,
        title: None,
        target: None,
        summary: BoundedText {
            text: text.to_owned(),
            more: false,
        },
        grade: Grade::Observed,
        turn: None,
        call: None,
        tool_result: None,
    }
}

fn limit() -> NonZeroUsize {
    NonZeroUsize::new(64 * 1024).unwrap()
}

#[test]
fn snapshot_delta_not_recorded_and_clock_over_real_unix_socket() {
    let sock = temp_socket_path("snap");
    let listener = UnixListener::bind(&sock).expect("bind unix listener");
    let (pack, agent, session_id, host) = sample_ids();

    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept client");
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let mut reader = BufReader::new(stream);

        // 1. PackOverview subscribe -> Snapshot
        let req1 = read_request(&mut reader, limit()).unwrap().unwrap();
        let ClientMessage::Subscribe {
            request_id: r1,
            after: None,
            ..
        } = req1
        else {
            panic!("expected initial PackOverview subscribe");
        };
        write_reply(
            reader.get_mut(),
            &ServerMessage::Snapshot {
                request_id: r1,
                subscription_id: SubscriptionId(10),
                cursor: Cursor("c1".into()),
                now: ts(1000),
                result: QueryResult::PackOverview(PackOverview {
                    name: "tidewatch".into(),
                    agents: 2,
                    live_agents: 1,
                    spend_today: Some(Cost {
                        usd_micros: 12_500_000,
                        kind: CostKind::Reported,
                    }),
                }),
            },
        )
        .unwrap();

        // 2. PackLanes subscribe -> Snapshot with lanes + score_bounds
        let req2 = read_request(&mut reader, limit()).unwrap().unwrap();
        let ClientMessage::Subscribe {
            request_id: r2,
            after: None,
            ..
        } = req2
        else {
            panic!("expected initial PackLanes subscribe");
        };
        write_reply(
            reader.get_mut(),
            &ServerMessage::Snapshot {
                request_id: r2,
                subscription_id: SubscriptionId(11),
                cursor: Cursor("lanes-1".into()),
                now: ts(2000),
                result: QueryResult::PackLanes(PackLanesRows {
                    lanes: WindowRows {
                        position: WindowPosition {
                            total: 1,
                            before: 0,
                        },
                        rows: vec![Row {
                            key: agent.clone(),
                            sort_key: SortKey("0001".into()),
                            item: sample_lane(session_id.clone(), host.clone(), "rook", 1200, 50),
                        }],
                    },
                    score_bounds: Some(ScoreBounds {
                        first_bucket: 1,
                        last_bucket: 50,
                    }),
                }),
            },
        )
        .unwrap();

        // 3. OpenHolds subscribe -> NotRecordedYet (never empty!)
        let req3 = read_request(&mut reader, limit()).unwrap().unwrap();
        let ClientMessage::Subscribe { request_id: r3, .. } = req3 else {
            panic!("expected OpenHolds subscribe");
        };
        write_reply(
            reader.get_mut(),
            &ServerMessage::Refused {
                request_id: r3,
                error: Refusal::NotRecordedYet {
                    surface: Surface::OpenHolds,
                },
            },
        )
        .unwrap();

        // 4. Clock update (must NOT advance cursors)
        write_reply(reader.get_mut(), &ServerMessage::Clock { now: ts(3000) }).unwrap();

        // 5. PackLanes delta updates lane + score_bounds atomically
        write_reply(
            reader.get_mut(),
            &ServerMessage::Delta {
                subscription_id: SubscriptionId(11),
                cursor: Cursor("lanes-2".into()),
                now: ts(4000),
                change: QueryDelta::PackLanes(PackLanesChanges {
                    lanes: WindowChanges {
                        position: WindowPosition {
                            total: 1,
                            before: 0,
                        },
                        changes: vec![RowChange::Upsert {
                            key: agent,
                            sort_key: SortKey("0001".into()),
                            item: sample_lane(session_id, host, "rook", 2400, 51),
                        }],
                    },
                    score_bounds: Some(ScoreBounds {
                        first_bucket: 2,
                        last_bucket: 51,
                    }),
                }),
            },
        )
        .unwrap();
    });

    let mut client = LocalClient::connect(&sock).expect("connect local client");
    let mut store = Store::new();
    let mut session = LiveSession::new();

    session
        .subscribe(
            &mut client,
            SubscriptionSpec::new("overview", Query::PackOverview { pack: pack.clone() }),
        )
        .unwrap();
    assert_eq!(
        session.step(&mut client, &mut store).unwrap(),
        StepOutcome::Applied {
            name: "overview".into(),
            cursor: Cursor("c1".into()),
        }
    );

    session
        .subscribe(
            &mut client,
            SubscriptionSpec::new(
                "lanes",
                Query::PackLanes {
                    pack: pack.clone(),
                    window: Window {
                        anchor: Anchor::Start,
                        before: 0,
                        after: 20,
                    },
                    score: ScoreRange::Live {
                        buckets: NonZeroU16::new(50).unwrap(),
                    },
                    bucket_width_ms: NonZeroU32::new(4000).unwrap(),
                },
            ),
        )
        .unwrap();
    assert_eq!(
        session.step(&mut client, &mut store).unwrap(),
        StepOutcome::Applied {
            name: "lanes".into(),
            cursor: Cursor("lanes-1".into()),
        }
    );

    session
        .subscribe(
            &mut client,
            SubscriptionSpec::new("holds", Query::OpenHolds { pack }),
        )
        .unwrap();
    assert_eq!(
        session.step(&mut client, &mut store).unwrap(),
        StepOutcome::NotRecorded {
            name: "holds".into(),
            surface: Surface::OpenHolds,
        }
    );
    assert!(matches!(
        store.entry("holds"),
        Some(Entry::NotRecorded { surface }) if surface.as_ref() == "open_holds"
    ));

    // Clock advances $now without changing cursors.
    assert_eq!(
        session.step(&mut client, &mut store).unwrap(),
        StepOutcome::Clock { now: ts(3000) }
    );
    assert_eq!(store.entry(NOW_VAR), Some(&Entry::Single(Value::Int(3000))));
    assert_eq!(session.cursor("lanes"), Some(&Cursor("lanes-1".into())));

    // Delta updates lane tokens and score bounds atomically.
    assert_eq!(
        session.step(&mut client, &mut store).unwrap(),
        StepOutcome::Applied {
            name: "lanes".into(),
            cursor: Cursor("lanes-2".into()),
        }
    );
    assert_eq!(session.cursor("lanes"), Some(&Cursor("lanes-2".into())));
    let Some(Entry::Rows(rows)) = store.entry("lanes") else {
        panic!("expected lanes rows");
    };
    assert_eq!(rows.rows().len(), 1);
    assert_eq!(
        rows.rows()[0].value.at(&["tokens"]),
        Some(&Value::Int(2400))
    );
    let bounds_name = score_bounds_var("lanes");
    let Some(Entry::Single(bounds_val)) = store.entry(&bounds_name) else {
        panic!("expected score bounds variable");
    };
    assert_eq!(bounds_val.at(&["last_bucket"]), Some(&Value::Int(51)));

    // Clean EOF retains cursors.
    assert_eq!(
        session.step(&mut client, &mut store).unwrap(),
        StepOutcome::Disconnected
    );
    assert_eq!(session.active_count(), 0);
    assert_eq!(session.cursor("lanes"), Some(&Cursor("lanes-2".into())));

    server.join().unwrap();
    let _ = std::fs::remove_file(&sock);
}

#[test]
fn cursor_reconnect_after_server_restart_loses_and_duplicates_nothing() {
    let sock = temp_socket_path("reconnect");
    let (_, _, session_id, _) = sample_ids();
    let r1 = rec(10);
    let r2 = rec(11);
    let r3 = rec(12);
    let r4 = rec(13);

    // Server generation 1: sends snapshot (r1) + delta (r2), then disconnects abruptly.
    let listener1 = UnixListener::bind(&sock).unwrap();
    let srv1 = thread::spawn(move || {
        let (stream, _) = listener1.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let ClientMessage::Subscribe {
            request_id,
            after: None,
            ..
        } = read_request(&mut reader, limit()).unwrap().unwrap()
        else {
            panic!("expected initial feed subscribe");
        };
        write_reply(
            reader.get_mut(),
            &ServerMessage::Snapshot {
                request_id,
                subscription_id: SubscriptionId(1),
                cursor: Cursor("cur-1".into()),
                now: ts(100),
                result: QueryResult::Feed(WindowRows {
                    position: WindowPosition {
                        total: 1,
                        before: 0,
                    },
                    rows: vec![Row {
                        key: r1,
                        sort_key: SortKey("0001".into()),
                        item: sample_feed_entry(100, "first"),
                    }],
                }),
            },
        )
        .unwrap();
        write_reply(
            reader.get_mut(),
            &ServerMessage::Delta {
                subscription_id: SubscriptionId(1),
                cursor: Cursor("cur-2".into()),
                now: ts(200),
                change: QueryDelta::Feed(WindowChanges {
                    position: WindowPosition {
                        total: 2,
                        before: 0,
                    },
                    changes: vec![RowChange::Upsert {
                        key: r2,
                        sort_key: SortKey("0002".into()),
                        item: sample_feed_entry(200, "second"),
                    }],
                }),
            },
        )
        .unwrap();
        // Drop connection simulating daemon restart mid-stream.
    });

    let mut client1 = LocalClient::connect(&sock).unwrap();
    let mut store = Store::new();
    let mut session = LiveSession::new();
    session
        .subscribe(
            &mut client1,
            SubscriptionSpec::new(
                "mind",
                Query::Feed {
                    session: session_id,
                    feed: Feed::Plane { plane: Plane::Mind },
                    window: Window {
                        anchor: Anchor::End,
                        before: 50,
                        after: 0,
                    },
                },
            ),
        )
        .unwrap();

    assert!(matches!(
        session.step(&mut client1, &mut store).unwrap(),
        StepOutcome::Applied { .. }
    ));
    assert!(matches!(
        session.step(&mut client1, &mut store).unwrap(),
        StepOutcome::Applied { .. }
    ));
    assert_eq!(
        session.step(&mut client1, &mut store).unwrap(),
        StepOutcome::Disconnected
    );
    assert_eq!(session.cursor("mind"), Some(&Cursor("cur-2".into())));
    srv1.join().unwrap();

    // Server generation 2 restarts on the same socket path, replays after cur-2.
    let _ = std::fs::remove_file(&sock);
    let listener2 = UnixListener::bind(&sock).unwrap();
    let srv2 = thread::spawn(move || {
        let (stream, _) = listener2.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let ClientMessage::Subscribe {
            request_id,
            after: Some(after),
            ..
        } = read_request(&mut reader, limit()).unwrap().unwrap()
        else {
            panic!("expected cursor-resumed subscribe");
        };
        assert_eq!(after, Cursor("cur-2".into()));
        write_reply(
            reader.get_mut(),
            &ServerMessage::Subscribed {
                request_id,
                subscription_id: SubscriptionId(99),
                after: Cursor("cur-2".into()),
            },
        )
        .unwrap();
        write_reply(
            reader.get_mut(),
            &ServerMessage::Delta {
                subscription_id: SubscriptionId(99),
                cursor: Cursor("cur-3".into()),
                now: ts(300),
                change: QueryDelta::Feed(WindowChanges {
                    position: WindowPosition {
                        total: 3,
                        before: 0,
                    },
                    changes: vec![RowChange::Upsert {
                        key: r3,
                        sort_key: SortKey("0003".into()),
                        item: sample_feed_entry(300, "third"),
                    }],
                }),
            },
        )
        .unwrap();
        write_reply(
            reader.get_mut(),
            &ServerMessage::Delta {
                subscription_id: SubscriptionId(99),
                cursor: Cursor("cur-4".into()),
                now: ts(400),
                change: QueryDelta::Feed(WindowChanges {
                    position: WindowPosition {
                        total: 4,
                        before: 0,
                    },
                    changes: vec![RowChange::Upsert {
                        key: r4,
                        sort_key: SortKey("0004".into()),
                        item: sample_feed_entry(400, "fourth"),
                    }],
                }),
            },
        )
        .unwrap();
    });

    let mut client2 = LocalClient::connect(&sock).unwrap();
    assert_eq!(session.reconnect(&mut client2).unwrap(), 1);
    assert_eq!(
        session.step(&mut client2, &mut store).unwrap(),
        StepOutcome::Resumed {
            name: "mind".into(),
            after: Cursor("cur-2".into()),
        }
    );
    assert!(matches!(
        session.step(&mut client2, &mut store).unwrap(),
        StepOutcome::Applied { .. }
    ));
    assert!(matches!(
        session.step(&mut client2, &mut store).unwrap(),
        StepOutcome::Applied { .. }
    ));
    assert_eq!(session.cursor("mind"), Some(&Cursor("cur-4".into())));

    // INV-06: all four rows present once, in exact order.
    let Some(Entry::Rows(rows)) = store.entry("mind") else {
        panic!("expected feed rows");
    };
    let texts: Vec<&str> = rows
        .rows()
        .iter()
        .map(|row| match row.value.at(&["summary", "text"]) {
            Some(Value::Text(s)) => &**s,
            other => panic!("unexpected summary text: {other:?}"),
        })
        .collect();
    assert_eq!(texts, vec!["first", "second", "third", "fourth"]);
    assert_eq!(rows.total, 4);

    srv2.join().unwrap();
    let _ = std::fs::remove_file(&sock);
}

#[test]
fn invalid_cursor_and_missing_row_delta_trigger_automatic_fresh_snapshot() {
    let sock = temp_socket_path("resync");
    let (_, _, session_id, _) = sample_ids();
    let r1 = rec(21);
    let r_ghost = rec(22);
    let r_fresh = rec(23);

    let listener = UnixListener::bind(&sock).unwrap();
    let srv = thread::spawn(move || {
        // Connection 1: initial snapshot -> bogus Remove(r_ghost) -> client unsubscribes & resyncs.
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let ClientMessage::Subscribe {
            request_id: r_init, ..
        } = read_request(&mut reader, limit()).unwrap().unwrap()
        else {
            panic!("expected initial subscribe");
        };
        write_reply(
            reader.get_mut(),
            &ServerMessage::Snapshot {
                request_id: r_init,
                subscription_id: SubscriptionId(1),
                cursor: Cursor("c1".into()),
                now: ts(100),
                result: QueryResult::Feed(WindowRows {
                    position: WindowPosition {
                        total: 1,
                        before: 0,
                    },
                    rows: vec![Row {
                        key: r1.clone(),
                        sort_key: SortKey("0001".into()),
                        item: sample_feed_entry(100, "initial"),
                    }],
                }),
            },
        )
        .unwrap();
        // Send a bad delta removing a row not in the store.
        write_reply(
            reader.get_mut(),
            &ServerMessage::Delta {
                subscription_id: SubscriptionId(1),
                cursor: Cursor("c-bad".into()),
                now: ts(150),
                change: QueryDelta::Feed(WindowChanges {
                    position: WindowPosition {
                        total: 0,
                        before: 0,
                    },
                    changes: vec![RowChange::Remove { key: r_ghost }],
                }),
            },
        )
        .unwrap();
        // Client must send Unsubscribe(1) followed by Subscribe(after: None).
        let unsub = read_request(&mut reader, limit()).unwrap().unwrap();
        assert_eq!(
            unsub,
            ClientMessage::Unsubscribe {
                subscription_id: SubscriptionId(1)
            }
        );
        let ClientMessage::Subscribe {
            request_id: r_resync,
            after: None,
            ..
        } = read_request(&mut reader, limit()).unwrap().unwrap()
        else {
            panic!("expected fresh subscribe after NoSuchRow");
        };
        write_reply(
            reader.get_mut(),
            &ServerMessage::Snapshot {
                request_id: r_resync,
                subscription_id: SubscriptionId(2),
                cursor: Cursor("c-resync".into()),
                now: ts(160),
                result: QueryResult::Feed(WindowRows {
                    position: WindowPosition {
                        total: 1,
                        before: 0,
                    },
                    rows: vec![Row {
                        key: r1,
                        sort_key: SortKey("0001".into()),
                        item: sample_feed_entry(160, "resynced"),
                    }],
                }),
            },
        )
        .unwrap();
        drop(reader);

        // Connection 2: server refuses stale cursor with DifferentStore -> client takes fresh snapshot.
        let (stream2, _) = listener.accept().unwrap();
        let mut reader2 = BufReader::new(stream2);
        let ClientMessage::Subscribe {
            request_id: r_stale,
            after: Some(after),
            ..
        } = read_request(&mut reader2, limit()).unwrap().unwrap()
        else {
            panic!("expected resumed subscribe");
        };
        assert_eq!(after, Cursor("c-resync".into()));
        write_reply(
            reader2.get_mut(),
            &ServerMessage::Refused {
                request_id: r_stale,
                error: Refusal::InvalidCursor {
                    problem: CursorProblem::DifferentStore,
                },
            },
        )
        .unwrap();
        let ClientMessage::Subscribe {
            request_id: r_gen2,
            after: None,
            ..
        } = read_request(&mut reader2, limit()).unwrap().unwrap()
        else {
            panic!("expected fresh subscribe after InvalidCursor");
        };
        write_reply(
            reader2.get_mut(),
            &ServerMessage::Snapshot {
                request_id: r_gen2,
                subscription_id: SubscriptionId(3),
                cursor: Cursor("gen2-c1".into()),
                now: ts(200),
                result: QueryResult::Feed(WindowRows {
                    position: WindowPosition {
                        total: 1,
                        before: 0,
                    },
                    rows: vec![Row {
                        key: r_fresh,
                        sort_key: SortKey("0001".into()),
                        item: sample_feed_entry(200, "fresh-store"),
                    }],
                }),
            },
        )
        .unwrap();
    });

    let mut client1 = LocalClient::connect(&sock).unwrap();
    let mut store = Store::new();
    let mut session = LiveSession::new();
    session
        .subscribe(
            &mut client1,
            SubscriptionSpec::new(
                "hands",
                Query::Feed {
                    session: session_id,
                    feed: Feed::Plane {
                        plane: Plane::Hands,
                    },
                    window: Window {
                        anchor: Anchor::End,
                        before: 10,
                        after: 0,
                    },
                },
            ),
        )
        .unwrap();

    assert!(matches!(
        session.step(&mut client1, &mut store).unwrap(),
        StepOutcome::Applied { .. }
    ));
    assert_eq!(
        session.step(&mut client1, &mut store).unwrap(),
        StepOutcome::ResyncRequested {
            name: "hands".into()
        }
    );
    // Bad delta must NOT have advanced cursor.
    assert_eq!(session.cursor("hands"), None);
    assert_eq!(
        session.step(&mut client1, &mut store).unwrap(),
        StepOutcome::Applied {
            name: "hands".into(),
            cursor: Cursor("c-resync".into()),
        }
    );
    assert_eq!(
        session.step(&mut client1, &mut store).unwrap(),
        StepOutcome::Disconnected
    );

    // Reconnect against new store generation -> InvalidCursor -> fresh Snapshot.
    let mut client2 = LocalClient::connect(&sock).unwrap();
    session.reconnect(&mut client2).unwrap();
    assert_eq!(
        session.step(&mut client2, &mut store).unwrap(),
        StepOutcome::ResyncRequested {
            name: "hands".into()
        }
    );
    assert_eq!(
        session.step(&mut client2, &mut store).unwrap(),
        StepOutcome::Applied {
            name: "hands".into(),
            cursor: Cursor("gen2-c1".into()),
        }
    );
    let Some(Entry::Rows(rows)) = store.entry("hands") else {
        panic!("expected hands rows");
    };
    assert_eq!(
        rows.rows()[0].value.at(&["summary", "text"]),
        Some(&Value::text("fresh-store"))
    );

    srv.join().unwrap();
    let _ = std::fs::remove_file(&sock);
}

#[test]
fn cursor_mismatch_and_unknown_ids_are_refused() {
    let sock = temp_socket_path("errors");
    let (pack, _, _, _) = sample_ids();
    let listener = UnixListener::bind(&sock).unwrap();
    let srv = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let ClientMessage::Subscribe { request_id, .. } =
            read_request(&mut reader, limit()).unwrap().unwrap()
        else {
            panic!("expected subscribe");
        };
        // Server acknowledges a cursor the client never sent.
        write_reply(
            reader.get_mut(),
            &ServerMessage::Subscribed {
                request_id,
                subscription_id: SubscriptionId(7),
                after: Cursor("wrong".into()),
            },
        )
        .unwrap();
        // Server sends delta for unknown subscription id.
        write_reply(
            reader.get_mut(),
            &ServerMessage::Delta {
                subscription_id: SubscriptionId(999),
                cursor: Cursor("x".into()),
                now: ts(10),
                change: QueryDelta::PackOverview(PackOverview {
                    name: "x".into(),
                    agents: 0,
                    live_agents: 0,
                    spend_today: None,
                }),
            },
        )
        .unwrap();
    });

    let mut client = LocalClient::connect(&sock).unwrap();
    let mut store = Store::new();
    let mut session = LiveSession::new();
    session
        .subscribe(
            &mut client,
            SubscriptionSpec::new("overview", Query::PackOverview { pack }),
        )
        .unwrap();

    assert!(matches!(
        session.step(&mut client, &mut store),
        Err(LiveError::CursorMismatch { .. })
    ));
    assert!(matches!(
        session.step(&mut client, &mut store),
        Err(LiveError::UnknownSubscription(SubscriptionId(999)))
    ));

    srv.join().unwrap();
    let _ = std::fs::remove_file(&sock);
}

#[test]
fn resubscribing_identical_active_query_retires_old_subscription_id_and_resumes_cursor() {
    let sock = temp_socket_path("resub");
    let (pack, _, _, _) = sample_ids();
    let listener = UnixListener::bind(&sock).unwrap();
    let srv = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let ClientMessage::Subscribe {
            request_id: r1,
            after: None,
            ..
        } = read_request(&mut reader, limit()).unwrap().unwrap()
        else {
            panic!("expected initial subscribe");
        };
        write_reply(
            reader.get_mut(),
            &ServerMessage::Snapshot {
                request_id: r1,
                subscription_id: SubscriptionId(41),
                cursor: Cursor("c-41".into()),
                now: ts(100),
                result: QueryResult::PackOverview(PackOverview {
                    name: "tidewatch".into(),
                    agents: 1,
                    live_agents: 1,
                    spend_today: None,
                }),
            },
        )
        .unwrap();

        // Re-subscribing an identical active query MUST retire SubscriptionId(41) first,
        // then send Subscribe with after: Some("c-41").
        let unsub = read_request(&mut reader, limit()).unwrap().unwrap();
        assert_eq!(
            unsub,
            ClientMessage::Unsubscribe {
                subscription_id: SubscriptionId(41)
            }
        );
        let ClientMessage::Subscribe {
            request_id: r2,
            after: Some(after),
            ..
        } = read_request(&mut reader, limit()).unwrap().unwrap()
        else {
            panic!("expected cursor-resumed replacement subscribe");
        };
        assert_eq!(after, Cursor("c-41".into()));
        write_reply(
            reader.get_mut(),
            &ServerMessage::Subscribed {
                request_id: r2,
                subscription_id: SubscriptionId(42),
                after: Cursor("c-41".into()),
            },
        )
        .unwrap();
    });

    let mut client = LocalClient::connect(&sock).unwrap();
    let mut store = Store::new();
    let mut session = LiveSession::new();
    let spec = SubscriptionSpec::new("overview", Query::PackOverview { pack });
    session.subscribe(&mut client, spec.clone()).unwrap();
    assert_eq!(
        session.step(&mut client, &mut store).unwrap(),
        StepOutcome::Applied {
            name: "overview".into(),
            cursor: Cursor("c-41".into()),
        }
    );

    // Re-subscribe identical query with an updated clock period.
    session
        .subscribe(
            &mut client,
            spec.with_clock_period(NonZeroU32::new(500).unwrap()),
        )
        .unwrap();
    assert_eq!(
        session.step(&mut client, &mut store).unwrap(),
        StepOutcome::Resumed {
            name: "overview".into(),
            after: Cursor("c-41".into()),
        }
    );
    assert_eq!(session.active_count(), 1);
    assert_eq!(session.cursor("overview"), Some(&Cursor("c-41".into())));

    srv.join().unwrap();
    let _ = std::fs::remove_file(&sock);
}

#[test]
fn a_straggler_delta_on_a_retired_subscription_is_stale_not_an_error() {
    // r27, finding 1: a server may pipeline a Delta before it honours an Unsubscribe. A
    // message for a subscription this session retired is dropped as Stale; one for an id
    // the server never issued is still refused; and the session keeps working after both.
    let sock = temp_socket_path("stale");
    let listener = UnixListener::bind(&sock).expect("bind unix listener");
    let (pack, ..) = sample_ids();

    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept client");
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let mut reader = BufReader::new(stream);

        // Subscribe -> Snapshot on subscription 10.
        let ClientMessage::Subscribe { request_id: r1, .. } =
            read_request(&mut reader, limit()).unwrap().unwrap()
        else {
            panic!("expected the first subscribe");
        };
        write_reply(
            reader.get_mut(),
            &ServerMessage::Snapshot {
                request_id: r1,
                subscription_id: SubscriptionId(10),
                cursor: Cursor("c1".into()),
                now: ts(1000),
                result: QueryResult::PackOverview(PackOverview {
                    name: "tidewatch".into(),
                    agents: 2,
                    live_agents: 1,
                    spend_today: None,
                }),
            },
        )
        .unwrap();

        // The client re-subscribes the same name: Unsubscribe(10), then Subscribe.
        let ClientMessage::Unsubscribe {
            subscription_id: SubscriptionId(10),
        } = read_request(&mut reader, limit()).unwrap().unwrap()
        else {
            panic!("expected the unsubscribe of 10");
        };
        let ClientMessage::Subscribe { request_id: r2, .. } =
            read_request(&mut reader, limit()).unwrap().unwrap()
        else {
            panic!("expected the re-subscribe");
        };

        // Pipelined before the unsubscribe was honoured: a straggler Delta on 10. Then a
        // Delta on an id never issued. Then the new snapshot on 20, and a live Delta on it.
        let overview = |agents: u64| {
            QueryResult::PackOverview(PackOverview {
                name: "tidewatch".into(),
                agents,
                live_agents: 1,
                spend_today: None,
            })
        };
        write_reply(
            reader.get_mut(),
            &ServerMessage::Delta {
                subscription_id: SubscriptionId(10),
                cursor: Cursor("c2".into()),
                now: ts(1500),
                change: QueryDelta::PackOverview(PackOverview {
                    name: "tidewatch".into(),
                    agents: 9,
                    live_agents: 9,
                    spend_today: None,
                }),
            },
        )
        .unwrap();
        write_reply(
            reader.get_mut(),
            &ServerMessage::Delta {
                subscription_id: SubscriptionId(99),
                cursor: Cursor("x".into()),
                now: ts(1600),
                change: QueryDelta::PackOverview(PackOverview {
                    name: "tidewatch".into(),
                    agents: 1,
                    live_agents: 0,
                    spend_today: None,
                }),
            },
        )
        .unwrap();
        write_reply(
            reader.get_mut(),
            &ServerMessage::Snapshot {
                request_id: r2,
                subscription_id: SubscriptionId(20),
                cursor: Cursor("c3".into()),
                now: ts(2000),
                result: overview(3),
            },
        )
        .unwrap();
        write_reply(
            reader.get_mut(),
            &ServerMessage::Delta {
                subscription_id: SubscriptionId(20),
                cursor: Cursor("c4".into()),
                now: ts(2500),
                change: QueryDelta::PackOverview(PackOverview {
                    name: "tidewatch".into(),
                    agents: 4,
                    live_agents: 2,
                    spend_today: None,
                }),
            },
        )
        .unwrap();
    });

    let mut client = LocalClient::connect(&sock).expect("connect local client");
    let mut store = Store::new();
    let mut session = LiveSession::new();
    let spec = || SubscriptionSpec::new("overview", Query::PackOverview { pack: pack.clone() });

    session.subscribe(&mut client, spec()).unwrap();
    assert!(matches!(
        session.step(&mut client, &mut store).unwrap(),
        StepOutcome::Applied { .. }
    ));

    // Retire 10 by re-subscribing the same name.
    session.subscribe(&mut client, spec()).unwrap();

    // The straggler on 10 is stale, applies nothing, and does not kill the session.
    assert_eq!(
        session.step(&mut client, &mut store).unwrap(),
        StepOutcome::Stale {
            subscription_id: SubscriptionId(10)
        }
    );
    let Some(Entry::Single(overview)) = store.entry("overview") else {
        panic!("the overview stands");
    };
    assert_eq!(
        overview.at(&["agents"]),
        Some(&Value::Int(2)),
        "a stale delta changes nothing"
    );

    // An id the server never issued is a protocol violation, still refused.
    assert!(matches!(
        session.step(&mut client, &mut store),
        Err(LiveError::UnknownSubscription(SubscriptionId(99)))
    ));

    // The session is not poisoned: the new snapshot and its delta apply.
    assert!(matches!(
        session.step(&mut client, &mut store).unwrap(),
        StepOutcome::Applied { .. }
    ));
    assert!(matches!(
        session.step(&mut client, &mut store).unwrap(),
        StepOutcome::Applied { .. }
    ));
    let Some(Entry::Single(overview)) = store.entry("overview") else {
        panic!("the overview stands");
    };
    assert_eq!(overview.at(&["agents"]), Some(&Value::Int(4)));

    server.join().unwrap();
}
