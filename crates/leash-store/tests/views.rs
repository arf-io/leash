//! Projections: worked out from records, whole again after they are dropped, and never in the way of one.

mod support;

use std::collections::BTreeMap;

use leash_model::*;
use leash_store::{Anchor, Cursor, Store};
use leash_testkit::sample::{tidewatch_records, TIDEWATCH_JOURNAL};
use postgres::Client;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;
use serde_json::{json, Value};
use support::Database;

fn host() -> HostId {
    HostId::assign("2026-12-03T14:00:00Z".parse().unwrap(), [7; 10]).unwrap()
}

/// A record the collector bridge would write: `second` places it in time and in its transcript.
fn event(session: &str, kind: Kind, second: u32, body: Value) -> Record {
    let at = format!("2026-12-03T14:{:02}:{:02}Z", second / 60, second % 60);
    Draft {
        kind,
        plane: kind.plane().unwrap_or(Plane::World),
        at: at.parse().unwrap(),
        seen: at.parse().unwrap(),
        host: host(),
        producer: Producer {
            surface: Surface::Transcript,
            key: None,
        },
        subject: Subject {
            session: Some(SessionId::of("claude", session, &host())),
            ..Subject::default()
        },
        refs: vec![],
        body,
        raw: None,
        source: Some(SourcePointer {
            path: format!("{session}.jsonl"),
            inode: None,
            offset: second.into(),
        }),
        grade: Grade::Observed,
        receipt: None,
    }
    .seal()
    .unwrap()
}

fn about(session: &str, second: u32, cwd: &str, live: bool) -> Record {
    event(
        session,
        Kind::Life,
        second,
        json!({
            "event": if live { "seen" } else { "ended" },
            "harness": "claude", "id": session, "cwd": cwd, "live": live,
        }),
    )
}

fn prompt(session: &str, second: u32, uid: &str) -> Record {
    event(
        session,
        Kind::Prompt,
        second,
        json!({ "harness": "claude", "uid": uid, "detail": "go" }),
    )
}

fn usage(session: &str, second: u32, uid: &str, tokens: u32, cost: f64) -> Record {
    event(
        session,
        Kind::Usage,
        second,
        json!({ "harness": "claude", "uid": uid, "tin": tokens, "cost": cost, "cost_kind": "reported" }),
    )
}

/// Every row of every view, in order.
fn dump(client: &mut Client) -> BTreeMap<String, Vec<String>> {
    client.batch_execute("set time zone 'UTC'").unwrap();
    let tables = client
        .query("select table_name::text from information_schema.tables where table_schema = 'leash_view'", &[])
        .unwrap();
    tables
        .iter()
        .map(|t| {
            let table: String = t.get(0);
            let sql =
                format!("select to_jsonb(t)::text as row from leash_view.{table} t order by row");
            let rows = client
                .query(&sql, &[])
                .unwrap()
                .iter()
                .map(|r| r.get(0))
                .collect();
            (table, rows)
        })
        .collect()
}

fn session(client: &mut Client, own_id: &str) -> Value {
    let id = SessionId::of("claude", own_id, &host());
    let row = client
        .query_one(
            "select to_jsonb(s)::text from leash_view.session s where id = $1",
            &[&id.as_str()],
        )
        .unwrap();
    serde_json::from_str(row.get(0)).unwrap()
}

#[test]
fn tidewatch_records_seed_the_pack_and_agent_feeds() {
    let records = tidewatch_records();
    assert_eq!(records, tidewatch_records());
    assert!(records.windows(2).all(|pair| pair[0].at <= pair[1].at));

    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let first = store.append(&records).unwrap();
    assert_eq!(first.new, records.len());
    let repeated = store.append(&tidewatch_records()).unwrap();
    assert_eq!(repeated.new, 0);
    assert_eq!(repeated.high_water, first.high_water);

    let mut snapshot = store.snapshot().unwrap();
    let sessions = snapshot.sessions(first.high_water).unwrap();
    assert_eq!(sessions.len(), 7);
    let hosts: std::collections::BTreeSet<_> = sessions.iter().map(|row| &row.host).collect();
    assert_eq!(hosts.len(), 3);
    let agents = snapshot.agents(first.high_water).unwrap();
    assert_eq!(agents.len(), 7);
    let days = snapshot.days(first.high_water).unwrap();
    assert_eq!(days.len(), 1);
    assert_eq!(days[0].tokens, 459_000);
    assert_eq!(days[0].cost, 35_070_000);

    let rook = sessions
        .iter()
        .find(|session| session.own_id.as_deref() == Some("rook"))
        .unwrap();
    assert_eq!(rook.turns, 1);
    let grades = snapshot.grades(&rook.id, first.high_water).unwrap();
    assert!(grades.contains(&(Grade::Held, 1)));
    assert!(grades.contains(&(Grade::Gap, 1)));
    let held = records.iter().find(|r| r.grade == Grade::Held).unwrap();
    let gap = records.iter().find(|r| r.grade == Grade::Gap).unwrap();
    assert_eq!(gap.kind, Kind::Gap);
    assert!(gap.raw.is_none());
    let dir = tempfile::tempdir().unwrap();
    let archive = leash_store::Archive::open(dir.path()).unwrap();
    assert!(snapshot.detail(&archive, held.id()).is_err());
    let source = held.source.as_ref().unwrap();
    let kept = archive
        .keep(&held.host, &source.path, TIDEWATCH_JOURNAL.as_bytes())
        .unwrap();
    assert_eq!(kept.blob, held.raw.as_ref().unwrap().blob);
    let detail = snapshot.detail(&archive, held.id()).unwrap().unwrap();
    assert_eq!(detail.raw.as_deref(), Some("append.rs +18 −4".as_bytes()));
    let digest = kept.blob.as_str().strip_prefix(BlobId::PREFIX).unwrap();
    let chunk = dir
        .path()
        .join("objects")
        .join(&digest[..2])
        .join(format!("{digest}.zst"));
    std::fs::write(chunk, b"damaged fixture").unwrap();
    assert!(snapshot.detail(&archive, held.id()).is_err());
    assert!(snapshot
        .detail(&archive, gap.id())
        .unwrap()
        .unwrap()
        .raw
        .is_none());
    let mind = snapshot
        .session_page(
            &rook.id,
            &[Plane::Mind],
            &[],
            first.high_water,
            Anchor::Start,
            0,
            8,
        )
        .unwrap();
    let kinds: Vec<_> = mind.rows.iter().map(|row| row.record.kind).collect();
    assert_eq!(kinds, [Kind::Thinking, Kind::ExchangeResponse, Kind::Usage]);

    let moment = snapshot
        .moment(
            &agents.into_iter().map(|agent| agent.id).collect::<Vec<_>>(),
            "2026-12-01T14:31:07Z".parse().unwrap(),
            "2026-12-01T14:31:08Z".parse().unwrap(),
            first.high_water,
        )
        .unwrap();
    let kinds: Vec<_> = moment
        .rows
        .iter()
        .map(|row| row.stored.record.kind)
        .collect();
    assert_eq!(kinds, [Kind::FsObservation, Kind::FsObservation]);
}

/// INV-03, on a history with everything awkward in it: sessions interleaved, events before their session
/// is described, a resumed copy, usage reported twice, and batches of every size.
#[test]
fn dropping_every_view_and_replaying_gives_the_same_rows() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let mut seed = 11u32;
    let mut dice = |below: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) % below
    };
    let mut second = 0;
    for _ in 0..40 {
        let batch: Vec<Record> = (0..=dice(6))
            .map(|_| {
                second += 1;
                let s = format!("s{}", dice(5));
                match dice(5) {
                    0 => about(&s, second, &format!("/work/{}", dice(3)), dice(2) == 0),
                    1 => usage(
                        &s,
                        second,
                        &format!("u{}", dice(20)),
                        dice(1000),
                        f64::from(dice(100)) / 7.0,
                    ),
                    2 => event(
                        &s,
                        Kind::ToolCall,
                        second,
                        json!({ "harness": "claude", "uid": second.to_string(), "tool_id": "t1" }),
                    ),
                    _ => prompt(&s, second, &format!("p{}", dice(60))),
                }
            })
            .collect();
        store.append(&batch).unwrap();
    }
    let mut client = db.client();
    let built = dump(&mut client);
    assert!(
        built["session"].len() == 5 && built["change"].len() > 20 && built["agent"].len() > 1,
        "a poor history"
    );
    assert!(
        built["event"]
            .iter()
            .any(|e| e.contains("\"carried\": true")),
        "nothing was carried over"
    );
    store.rebuild().unwrap();
    let again = dump(&mut client);
    for (table, rows) in &built {
        assert_eq!(rows, &again[table], "{table}");
    }
}

#[test]
fn a_session_is_described_by_its_records_whatever_order_they_come_in() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let mut client = db.client();

    // Events first: the session exists and has no agent yet.
    store
        .append(&[prompt("a", 1, "p1"), usage("a", 2, "u1", 10, 0.5)])
        .unwrap();
    let early = session(&mut client, "a");
    assert_eq!(
        (&early["agent"], &early["state"]),
        (&Value::Null, &json!("idle"))
    );
    // Its workspace becomes known: it gets an agent, and keeps it when it moves.
    store.append(&[about("a", 3, "/work/one", true)]).unwrap();
    let known = session(&mut client, "a");
    store.append(&[about("a", 4, "/work/two", true)]).unwrap();
    let moved = session(&mut client, "a");
    assert!(known["agent"].is_string());
    assert_eq!(
        (&moved["agent"], &moved["workspace"]),
        (&known["agent"], &json!("/work/one"))
    );
    // Another session in the same folder is the same agent; one elsewhere is the next.
    store
        .append(&[
            about("b", 5, "/work/one", true),
            about("c", 6, "/work/three", false),
        ])
        .unwrap();
    assert_eq!(session(&mut client, "b")["agent"], known["agent"]);
    assert_eq!(session(&mut client, "c")["state"], "done");
    let ordinals = client
        .query("select ordinal from leash_view.agent order by ordinal", &[])
        .unwrap();
    assert_eq!(
        ordinals
            .iter()
            .map(|r| r.get::<_, i32>(0))
            .collect::<Vec<_>>(),
        [0, 1]
    );

    // A partial run reports a session without calling it live. That is not an end.
    let archived = json!({ "event": "seen", "harness": "claude", "id": "a", "live": false });
    store
        .append(&[event("a", Kind::Life, 7, archived)])
        .unwrap();
    assert_eq!(session(&mut client, "a")["state"], "working");

    // Usage reported again with more: the largest counts, once. A fraction of a cent is kept.
    store.append(&[usage("a", 7, "u1", 25, 0.5000015)]).unwrap();
    let spent = session(&mut client, "a");
    assert_eq!(
        (&spent["tokens"], &spent["cost"], &spent["turns"]),
        (&json!(25), &json!(500_002), &json!(1))
    );

    // A resumed copy repeats a's prompt and usage, and adds one prompt of its own.
    store
        .append(&[
            prompt("d", 8, "p1"),
            usage("d", 9, "u1", 25, 0.5),
            prompt("d", 10, "p2"),
        ])
        .unwrap();
    let resumed = session(&mut client, "d");
    assert_eq!(
        (&resumed["tokens"], &resumed["turns"]),
        (&json!(0), &json!(1))
    );
    assert_eq!(session(&mut client, "a")["tokens"], 25);
}

/// A subscriber brought forward by the journal ends with exactly the rows that are there.
#[test]
fn the_journal_carries_a_reader_from_any_commit_to_the_present() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    for n in 0..12 {
        let s = format!("s{}", n % 3);
        store
            .append(&[
                about(&s, n, "/w", n % 2 == 0),
                prompt(&s, n + 100, &format!("p{n}")),
            ])
            .unwrap();
    }
    let mut client = db.client();
    let changes = client
        .query("select collection, key, before::text, after::text from leash_view.change order by cursor, seq", &[])
        .unwrap();
    let mut rows: BTreeMap<(String, String), Option<String>> = BTreeMap::new();
    for change in &changes {
        let key = (change.get(0), change.get(1));
        let held = rows.get(&key).cloned().flatten();
        assert_eq!(
            held,
            change.get(2),
            "each change starts where the last one ended"
        );
        rows.insert(key, change.get(3));
    }
    for table in ["session", "agent"] {
        let sql = format!("select id, to_jsonb(t)::text from leash_view.{table} t");
        for row in client.query(&sql, &[]).unwrap() {
            let key = (table.to_owned(), row.get(0));
            assert_eq!(
                rows[&key].as_deref(),
                Some(row.get::<_, &str>(1)),
                "{table}"
            );
        }
    }
    assert!(
        store
            .snapshot()
            .unwrap()
            .records_after(Cursor(0), 100)
            .unwrap()
            .len()
            == 24
    );
}

fn any_body() -> impl Strategy<Value = Value> {
    let name = prop::sample::select(vec![
        "harness",
        "uid",
        "what",
        "cwd",
        "model",
        "title",
        "branch",
        "live",
        "status",
        "waiting",
        "own_id",
        "parent",
        "tool_id",
        "tin",
        "tout",
        "tcr",
        "tcw",
        "cost",
        "cost_kind",
    ]);
    let value = prop_oneof![
        Just(Value::Null),
        Just(json!("seen")),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<u64>().prop_map(Value::from),
        (-9e15f64..9e15).prop_map(Value::from),
        "[^\\x00]{0,40}".prop_map(Value::from),
        // Longer than an index entry may be.
        Just(json!("x".repeat(9000))),
        Just(json!([1, { "a": "b" }])),
    ];
    prop::collection::btree_map(name, value, 0..12)
        .prop_map(|m| Value::Object(m.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()))
}

/// An error in a view would roll the append back, and the same records would fail again, for ever.
#[test]
fn no_valid_record_can_make_a_view_fail() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let mut runner = TestRunner::deterministic();
    let (bodies, kinds) = (any_body(), prop::sample::select(Kind::ALL));
    let records: Vec<Record> = (0..600u32)
        .map(|n| {
            let body = bodies.new_tree(&mut runner).unwrap().current();
            let kind = kinds.new_tree(&mut runner).unwrap().current();
            event(&format!("s{}", n % 4), kind, n, body)
        })
        .collect();
    for batch in records.chunks(50) {
        store
            .append(batch)
            .unwrap_or_else(|e| panic!("{e}\nin {batch:#?}"));
    }
    let mut client = db.client();
    let built = dump(&mut client);
    store.rebuild().unwrap();
    assert_eq!(built, dump(&mut client), "INV-03, on anything at all");
}

/// Every state as it stood: what a snapshot showed right after each commit is what it shows for that
/// commit's cursor ever after.
#[test]
fn the_past_is_read_back_as_it_was() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let mut then = Vec::new();
    for n in 0..14u32 {
        let s = format!("s{}", n % 3);
        let batch = [
            about(&s, n, &format!("/w/{}", n % 2), n % 4 != 0),
            prompt(&s, n + 100, &format!("p{n}")),
            usage(&s, n + 200, &format!("u{}", n % 5), 10 * n, 0.25),
        ];
        let at = store.append(&batch).unwrap().high_water;
        let mut now = store.snapshot().unwrap();
        then.push((
            at,
            now.sessions(at).unwrap(),
            now.agents(at).unwrap(),
            now.days(at).unwrap(),
        ));
    }
    let mut now = store.snapshot().unwrap();
    assert_eq!(
        now.commits_after(Cursor(0), 100).unwrap(),
        then.iter().map(|t| t.0).collect::<Vec<_>>()
    );
    for (at, sessions, agents, days) in &then {
        assert_eq!(&now.sessions(*at).unwrap(), sessions, "sessions at {at:?}");
        assert_eq!(&now.agents(*at).unwrap(), agents, "agents at {at:?}");
        assert_eq!(&now.days(*at).unwrap(), days, "days at {at:?}");
    }
    assert!(now.sessions(Cursor(0)).unwrap().is_empty());
}

#[test]
fn a_session_is_read_in_pages_by_time() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let id = SessionId::of("claude", "a", &host());
    // Stored out of order; read by time.
    let order = [5, 1, 4, 2, 3, 0];
    let records: Vec<Record> = order
        .iter()
        .map(|n| prompt("a", *n, &format!("p{n}")))
        .collect();
    store.append(&records).unwrap();
    let half = store
        .append(&[usage("a", 9, "u", 1, 0.0)])
        .unwrap()
        .high_water;
    store
        .append(&[prompt("a", 10, "late"), prompt("b", 1, "other")])
        .unwrap();
    let mut now = store.snapshot().unwrap();
    let mut page = |planes: &[Plane], through, anchor, before, after| {
        let page = now
            .session_page(&id, planes, &[], through, anchor, before, after)
            .unwrap();
        let seconds: Vec<u64> = page
            .rows
            .iter()
            .map(|r| r.record.source.as_ref().unwrap().offset)
            .collect();
        (seconds, page.before, page.total)
    };
    let all = Cursor(i64::MAX);
    assert_eq!(page(&[], all, Anchor::Start, 9, 3), (vec![0, 1, 2], 0, 8));
    assert_eq!(page(&[], all, Anchor::End, 3, 9), (vec![5, 9, 10], 5, 8));
    assert_eq!(
        page(&[], half, Anchor::End, 2, 0),
        (vec![5, 9], 5, 7),
        "as it stood"
    );
    assert_eq!(
        page(&[Plane::Mind], all, Anchor::Start, 0, 9),
        (vec![9], 0, 1)
    );
    let at = "2026-12-03T14:00:03Z".parse().unwrap();
    assert_eq!(
        page(&[], all, Anchor::At(at, Cursor(0)), 1, 2),
        (vec![2, 3, 4], 2, 8)
    );
}

#[test]
fn a_stretch_of_the_score_shows_its_most_telling_record() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let uid = |n: u32| json!({ "harness": "claude", "uid": n.to_string() });
    let call = event("a", Kind::ToolCall, 3, uid(3));
    store
        .append(&[
            about("a", 0, "/w", true),
            // 0 to 4 s: many usage reports, one tool call. 4 to 8 s: usage only.
            usage("a", 1, "u1", 1, 0.0),
            usage("a", 2, "u2", 1, 0.0),
            call.clone(),
            usage("a", 5, "u3", 1, 0.0),
            // A copy of that tool call in a resumed session is not more activity.
            about("b", 20, "/w", true),
            event("b", Kind::ToolCall, 21, uid(3)),
        ])
        .unwrap();
    let mut now = store.snapshot().unwrap();
    let all = Cursor(i64::MAX);
    let agent = now.agents(all).unwrap()[0].id.clone();
    let time = |t: &str| t.parse().unwrap();
    let cells = now
        .score(
            std::slice::from_ref(&agent),
            time("2026-12-03T14:00:00Z"),
            time("2026-12-03T14:01:00Z"),
            4000,
            all,
        )
        .unwrap();
    let first = cells[0].bucket;
    let seen: Vec<_> = cells
        .iter()
        .map(|c| (c.bucket - first, c.count, c.mark.as_ref().map(|m| m.kind)))
        .collect();
    // The session's own record counts as activity and marks nothing.
    assert_eq!(
        seen,
        [(0, 4, Some(Kind::ToolCall)), (1, 1, None), (5, 1, None)]
    );
    assert_eq!(cells[0].mark.as_ref().unwrap().record, *call.id());
    // Before its session said where it was working, nothing here belonged to an agent.
    let (from, to) = (time("2026-12-03T14:00:00Z"), time("2026-12-03T14:01:00Z"));
    assert!(now
        .score(&[agent], from, to, 4000, Cursor(0))
        .unwrap()
        .is_empty());
    let session = SessionId::of("claude", "a", &host());
    assert_eq!(now.grades(&session, all).unwrap(), [(Grade::Observed, 5)]);
}

#[test]
fn a_moment_is_one_stretch_of_time_with_what_came_before_and_after() {
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    store
        .append(&[
            about("a", 0, "/w", true),
            about("b", 0, "/w2", true),
            prompt("a", 5, "p1"),
            prompt("b", 12, "p2"),
            usage("b", 13, "u1", 1, 0.0),
            prompt("a", 14, "p3"),
            prompt("b", 30, "p4"),
            prompt("a", 31, "p5"),
        ])
        .unwrap();
    let mut now = store.snapshot().unwrap();
    let all = Cursor(i64::MAX);
    let agents: Vec<AgentId> = now.agents(all).unwrap().into_iter().map(|a| a.id).collect();
    let time = |t: &str| t.parse().unwrap();
    let moment = now
        .moment(
            &agents,
            time("2026-12-03T14:00:10Z"),
            time("2026-12-03T14:00:20Z"),
            all,
        )
        .unwrap();
    let offset = |r: &leash_store::AgentRecord| r.stored.record.source.as_ref().unwrap().offset;
    assert_eq!(moment.previous.as_ref().map(offset), Some(5));
    assert_eq!(moment.rows.iter().map(offset).collect::<Vec<_>>(), [12, 14]);
    assert_eq!(moment.next.as_ref().map(offset), Some(30));
    // Each row says whose it is.
    assert_ne!(moment.rows[0].agent, moment.rows[1].agent);
    // One agent alone, and a stretch nobody was in.
    let one = now
        .moment(
            &agents[..1],
            time("2026-12-03T14:00:10Z"),
            time("2026-12-03T14:00:20Z"),
            all,
        )
        .unwrap();
    assert_eq!(one.rows.len(), 1);
    let empty = now
        .moment(
            &agents,
            time("2026-12-03T15:00:00Z"),
            time("2026-12-03T15:00:10Z"),
            all,
        )
        .unwrap();
    assert!(empty.rows.is_empty() && empty.next.is_none() && empty.previous.is_some());
}

/// No valid record can roll back another's append. A session can report counts whose sum is larger
/// than a signed bigint, and the session and the UTC day that total them must saturate, not raise
/// 22003. 2,306 usage records, each with all four counters at leash_view.num's per-field ceiling,
/// sum to more than a bigint holds; on the unfixed projection this append was rolled back whole.
#[test]
fn a_sum_of_many_large_usage_reports_saturates_and_never_rolls_back() {
    const CAP: u64 = 1_000_000_000_000_000; // leash_view.num's per-field ceiling.
    let db = Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let batch: Vec<Record> = (0..2306u32)
        .map(|i| {
            event(
                "big",
                Kind::Usage,
                i + 1,
                json!({
                    "harness": "claude", "uid": format!("u{i}"),
                    "tin": CAP, "tout": CAP, "tcr": CAP, "tcw": CAP, "cost_kind": "reported",
                }),
            )
        })
        .collect();
    // 2306 * 4 * 1e15 = 9_224e15 > i64::MAX; the aggregate must be held to the bigint range.
    store.append(&batch).unwrap();

    let mut client = db.client();
    let session_tokens: i64 = client
        .query_one(
            "select tokens from leash_view.session where id = $1",
            &[&SessionId::of("claude", "big", &host()).as_str()],
        )
        .unwrap()
        .get(0);
    let day_tokens: i64 = client
        .query_one("select tokens from leash_view.day", &[])
        .unwrap()
        .get(0);
    assert_eq!(
        session_tokens,
        i64::MAX,
        "the session's tokens must saturate"
    );
    assert_eq!(day_tokens, i64::MAX, "the UTC day's tokens must saturate");
}

/// A store whose projections were built before this schema must rebuild them when it is opened, not
/// leave the next valid append to fail against a function the old schema lacked (SQLSTATE 42883).
#[test]
fn a_store_with_older_views_is_brought_up_to_date_before_an_append() {
    let db = Database::new();
    // Open once so the views exist at the current schema.
    Store::open(&db.url()).unwrap();
    // Make the views look as they did before leash_view.held existed: an older version, no function.
    let mut client = db.client();
    client
        .batch_execute(
            "update leash_view.version set version = 1; drop function leash_view.held(numeric);",
        )
        .unwrap();
    // Opening again must notice the older version and rebuild the views to the current schema,
    let mut store = Store::open(&db.url()).unwrap();
    // so a valid append whose projection totals usage no longer meets a missing function.
    store.append(&[usage("a", 1, "u1", 10, 0.5)]).unwrap();
    let version: i32 = client
        .query_one("select version from leash_view.version", &[])
        .unwrap()
        .get(0);
    assert_eq!(version, 2, "the views were not brought up to date");
}
