use leash_api::*;
use leash_model::{AgentId, Grade, HostId, Kind, PackId, Plane, RecordId, SessionId, Timestamp};
use serde_json::{json, Value};

fn now() -> Timestamp {
    "2026-01-15T12:00:00Z".parse().unwrap()
}

fn pack() -> PackId {
    PackId::assign(now(), [1; 10]).unwrap()
}

fn session() -> SessionId {
    SessionId::of("codex", "sample", &HostId::assign(now(), [2; 10]).unwrap())
}

fn agent() -> AgentId {
    AgentId::assign(now(), [3; 10]).unwrap()
}

fn record(digit: char) -> RecordId {
    format!("rc_{}", digit.to_string().repeat(64))
        .parse()
        .unwrap()
}

fn server_round_trip(message: ServerMessage) -> Value {
    let line = serde_json::to_string(&message).unwrap();
    assert!(!line.contains('\n'));
    assert_eq!(
        serde_json::from_str::<ServerMessage>(&line).unwrap(),
        message
    );
    serde_json::from_str(&line).unwrap()
}

#[test]
fn initial_and_resumed_subscriptions_are_distinct() {
    let request_id = RequestId(4);
    let subscription_id = SubscriptionId(9);
    let query = Query::PackOverview { pack: pack() };
    let cursor = Cursor("sample-resume-token".into());
    let start = ClientMessage::Subscribe {
        request_id,
        query: query.clone(),
        after: None,
        clock_period_ms: None,
    };
    let wire = json!({
        "type": "subscribe",
        "request_id": 4,
        "query": { "view": "pack_overview", "pack": pack() },
    });
    assert_eq!(serde_json::to_value(&start).unwrap(), wire);
    assert_eq!(
        serde_json::from_value::<ClientMessage>(wire).unwrap(),
        start
    );

    let resume = ClientMessage::Subscribe {
        request_id,
        query,
        after: Some(cursor.clone()),
        clock_period_ms: std::num::NonZeroU32::new(5000),
    };
    let wire = serde_json::to_value(&resume).unwrap();
    assert_eq!(wire["after"], "sample-resume-token");
    assert_eq!(wire["clock_period_ms"], 5000);
    assert_eq!(
        serde_json::from_value::<ClientMessage>(wire).unwrap(),
        resume
    );

    let snapshot = server_round_trip(ServerMessage::Snapshot {
        request_id,
        subscription_id,
        cursor: cursor.clone(),
        now: now(),
        result: QueryResult::PackOverview(PackOverview {
            name: "tidewatch".into(),
            agents: 2,
            live_agents: 1,
            spend_today: None,
        }),
    });
    assert_eq!(snapshot["type"], "snapshot");
    assert_eq!(snapshot["cursor"], "sample-resume-token");
    assert_eq!(snapshot["result"]["data"]["live_agents"], 1);
    let resumed = server_round_trip(ServerMessage::Subscribed {
        request_id,
        subscription_id,
        after: cursor,
    });
    assert_eq!(
        resumed,
        json!({
            "type": "subscribed",
            "request_id": 4,
            "subscription_id": 9,
            "after": "sample-resume-token",
        })
    );
}

#[test]
fn a_window_replacement_and_its_counts_share_one_delta() {
    let wire = server_round_trip(ServerMessage::Delta {
        subscription_id: SubscriptionId(9),
        cursor: Cursor("sample-next-token".into()),
        now: now(),
        change: QueryDelta::Feed(WindowChanges {
            position: WindowPosition {
                total: 20,
                before: 19,
            },
            changes: vec![
                RowChange::Remove { key: record('a') },
                RowChange::Upsert {
                    key: record('b'),
                    sort_key: SortKey("020".into()),
                    item: FeedEntry {
                        at: now(),
                        kind: Kind::Prose,
                        title: None,
                        target: None,
                        summary: BoundedText {
                            text: "The next message".into(),
                            more: true,
                        },
                        grade: Grade::Held,
                        turn: None,
                        call: None,
                        tool_result: None,
                    },
                },
            ],
        }),
    });
    let data = &wire["change"]["data"];
    assert_eq!(wire["cursor"], "sample-next-token");
    assert_eq!(data["position"], json!({ "total": 20, "before": 19 }));
    assert_eq!(
        data["changes"][0],
        json!({ "change": "remove", "key": record('a') })
    );
    assert_eq!(data["changes"][1]["change"], "upsert");
    assert_eq!(data["changes"][1]["key"], json!(record('b')));
    assert_eq!(data["changes"][1]["sort_key"], "020");
    assert_eq!(data["changes"][1]["item"]["summary"]["more"], true);
    assert!(data["changes"][1]["item"]["title"].is_null());
}

#[test]
fn an_empty_result_and_an_unavailable_surface_are_distinct() {
    let empty = server_round_trip(ServerMessage::QueryResult {
        request_id: RequestId(1),
        cursor: Cursor("sample-empty-token".into()),
        now: now(),
        result: QueryResult::Feed(WindowRows {
            position: WindowPosition {
                total: 0,
                before: 0,
            },
            rows: Vec::new(),
        }),
    });
    assert_eq!(empty["result"]["data"]["rows"], json!([]));

    let refused = server_round_trip(ServerMessage::Refused {
        request_id: RequestId(2),
        error: Refusal::NotRecordedYet {
            surface: Surface::Terminal,
        },
    });
    assert_eq!(
        refused["error"],
        json!({ "reason": "not_recorded_yet", "surface": "terminal" })
    );
}

#[test]
fn clock_updates_are_outside_the_cursor_stream() {
    assert_eq!(
        server_round_trip(ServerMessage::Clock { now: now() }),
        json!({ "type": "clock", "now": now() })
    );
}

#[test]
fn feed_queries_select_an_explicit_plane_and_ordering_anchor() {
    let query = ClientMessage::Query {
        request_id: RequestId(7),
        query: Query::Feed {
            session: session(),
            feed: Feed::Plane { plane: Plane::Mind },
            window: Window {
                anchor: Anchor::At {
                    sort_key: SortKey("013".into()),
                },
                before: 5,
                after: 4,
            },
        },
    };
    let wire = serde_json::to_value(&query).unwrap();
    assert_eq!(
        wire["query"]["feed"],
        json!({ "feed": "plane", "plane": "mind" })
    );
    assert_eq!(wire["query"]["window"]["anchor"]["sort_key"], "013");
    assert_eq!(
        serde_json::from_value::<ClientMessage>(wire).unwrap(),
        query
    );
}

#[test]
fn lane_replacements_include_their_score_cells_and_shared_bounds() {
    let wire = server_round_trip(ServerMessage::Delta {
        subscription_id: SubscriptionId(7),
        cursor: Cursor("sample-lane-token".into()),
        now: now(),
        change: QueryDelta::PackLanes(PackLanesChanges {
            score_bounds: Some(ScoreBounds {
                first_bucket: 4,
                last_bucket: 7,
            }),
            lanes: WindowChanges {
                position: WindowPosition {
                    total: 2,
                    before: 0,
                },
                changes: vec![RowChange::Upsert {
                    key: agent(),
                    sort_key: SortKey("active-01".into()),
                    item: PackLane {
                        summary: AgentSummary {
                            identity: AgentIdentity {
                                ordinal: 1,
                                name: "rook".into(),
                                role: None,
                            },
                            session: session(),
                            state: AgentState::Working,
                            control: ControlGrade::Observed,
                            harness: "codex".into(),
                            model: None,
                            host: HostLabel {
                                id: HostId::assign(now(), [2; 10]).unwrap(),
                                name: None,
                            },
                            tokens: None,
                        },
                        score: vec![
                            ScoreCell {
                                bucket_index: 6,
                                count: 3,
                                kind: Some(Kind::ToolCall),
                            },
                            ScoreCell {
                                bucket_index: 7,
                                count: 2,
                                kind: None,
                            },
                        ],
                    },
                }],
            },
        }),
    });
    let data = &wire["change"]["data"];
    let item = &data["changes"][0]["item"];
    assert_eq!(
        data["score_bounds"],
        json!({ "first_bucket": 4, "last_bucket": 7 })
    );
    assert_eq!(item["session"], json!(session()));
    assert_eq!(
        item["score"],
        json!([
            { "bucket_index": 6, "count": 3, "kind": "tool.call" },
            { "bucket_index": 7, "count": 2, "kind": null },
        ])
    );
}

#[test]
fn a_score_bucket_can_carry_activity_without_a_mark() {
    let wire = server_round_trip(ServerMessage::QueryResult {
        request_id: RequestId(3),
        cursor: Cursor("sample-activity-token".into()),
        now: now(),
        result: QueryResult::Score(ScoreRows {
            bounds: Some(ScoreBounds {
                first_bucket: 7,
                last_bucket: 7,
            }),
            rows: vec![Row {
                key: ScoreKey {
                    agent: agent(),
                    bucket_index: 7,
                },
                sort_key: SortKey("007".into()),
                item: ScoreActivity {
                    count: 2,
                    dominant: None,
                },
            }],
        }),
    });
    assert_eq!(
        wire["result"]["data"]["rows"][0]["item"],
        json!({ "count": 2, "dominant": null }),
    );
}

#[test]
fn an_empty_score_can_still_carry_its_fixed_bounds() {
    let wire = server_round_trip(ServerMessage::QueryResult {
        request_id: RequestId(3),
        cursor: Cursor("sample-score-token".into()),
        now: now(),
        result: QueryResult::Score(ScoreRows {
            bounds: Some(ScoreBounds {
                first_bucket: -4,
                last_bucket: 0,
            }),
            rows: Vec::new(),
        }),
    });
    assert_eq!(
        wire["result"]["data"],
        json!({ "bounds": { "first_bucket": -4, "last_bucket": 0 }, "rows": [] })
    );
}

#[test]
fn agent_sessions_are_addressable_by_agent_and_keyed_by_session() {
    let query = ClientMessage::Query {
        request_id: RequestId(5),
        query: Query::AgentSessions {
            agent: agent(),
            window: Window {
                anchor: Anchor::End,
                before: 1,
                after: 0,
            },
        },
    };
    let wire = serde_json::to_value(&query).unwrap();
    assert_eq!(wire["query"]["view"], "agent_sessions");
    assert_eq!(wire["query"]["agent"], json!(agent()));
    assert_eq!(
        serde_json::from_value::<ClientMessage>(wire).unwrap(),
        query
    );

    let wire = server_round_trip(ServerMessage::QueryResult {
        request_id: RequestId(5),
        cursor: Cursor("sample-session-token".into()),
        now: now(),
        result: QueryResult::AgentSessions(WindowRows {
            position: WindowPosition {
                total: 340,
                before: 339,
            },
            rows: vec![Row {
                key: session(),
                sort_key: SortKey("start-340".into()),
                item: SessionOverview {
                    started: now(),
                    ended: None,
                    turns: 5,
                    state: AgentState::Working,
                    model: None,
                },
            }],
        }),
    });
    let data = &wire["result"]["data"];
    assert_eq!(data["position"]["total"], 340);
    assert_eq!(data["rows"][0]["key"], json!(session()));
}

#[test]
fn unknown_views_and_invalid_typed_arguments_are_refused() {
    for invalid in [
        json!({ "view": "unknown_view" }),
        json!({ "view": "pack_overview", "pack": session() }),
        json!({
            "view": "score",
            "pack": pack(),
            "range": { "range": "live", "buckets": 2 },
            "bucket_width_ms": 0,
        }),
    ] {
        assert!(serde_json::from_value::<Query>(invalid).is_err());
    }
}

#[test]
fn the_sample_world_states_have_stable_wire_spellings() {
    for (state, spelling) in [
        (AgentState::Held, "held"),
        (AgentState::Listening, "listening"),
    ] {
        assert_eq!(serde_json::to_value(state).unwrap(), json!(spelling));
        assert_eq!(
            serde_json::from_value::<AgentState>(json!(spelling)).unwrap(),
            state
        );
    }
}
