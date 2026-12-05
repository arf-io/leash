#![cfg(unix)]

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::num::{NonZeroU16, NonZeroU32, NonZeroUsize};
use std::os::unix::{
    fs::{MetadataExt, PermissionsExt},
    net::UnixStream,
};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use leash_api::{
    AgentState, Anchor, Bucket, ClientMessage, Cursor, Feed, GradeCount, Query, QueryDelta,
    QueryResult, RequestId, RowChange, ScoreRange, ServerMessage, Window,
};
use leash_capture::{
    bridge::collect_page,
    checkpoint::CollectorStore,
    collector::{legacy_host_id, RunOutcome},
};
use leash_model::{FileId, Grade, HostId, Kind, PackId, Plane, SessionId, Timestamp};
use leash_store::{
    postgres::{Client, NoTls},
    Archive, Store,
};
use serde_json::{json, Map, Value};

struct Database {
    admin: Client,
    name: String,
    url: String,
}

impl Database {
    fn new() -> Self {
        let server = env::var("LEASH_TEST_DATABASE_URL").expect("start the test PostgreSQL first");
        let mut admin = Client::connect(&server, NoTls).unwrap();
        static NEXT_DATABASE: AtomicU32 = AtomicU32::new(0);
        let instance = NEXT_DATABASE.fetch_add(1, Ordering::Relaxed);
        let name = format!("leash_test_daemon_{}_{instance}", std::process::id());
        admin
            .batch_execute(&format!("create database {name}"))
            .unwrap();
        let url = format!("{server} dbname={name}");
        Self { admin, name, url }
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        let _ = self
            .admin
            .batch_execute(&format!("drop database {} with (force)", self.name));
    }
}

struct Daemon {
    process: Child,
    socket: BufReader<UnixStream>,
}

impl Daemon {
    fn send(&mut self, message: &ClientMessage) {
        serde_json::to_writer(self.socket.get_mut(), message).unwrap();
        self.socket.get_mut().write_all(b"\n").unwrap();
    }

    fn receive(&mut self) -> ServerMessage {
        let mut line = String::new();
        let bytes = self
            .socket
            .read_line(&mut line)
            .expect("read a Live API reply");
        assert_ne!(bytes, 0, "daemon closed the Live API stream");
        serde_json::from_str(&line).unwrap()
    }

    fn subscribe(&mut self, query: &Query, after: Option<Cursor>) {
        self.send(&ClientMessage::Subscribe {
            request_id: RequestId(1),
            query: query.clone(),
            after,
            clock_period_ms: None,
        });
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

struct CollectorFixture {
    executable: PathBuf,
    input: PathBuf,
    meaning_model: Option<PathBuf>,
}

impl CollectorFixture {
    fn new(dir: &Path) -> Self {
        let executable = dir.join("sample-collector");
        fs::write(
            &executable,
            "#!/bin/sh\nset -eu\ntest \"$1\" = --stdin-options\ncat >/dev/null\ncat \"$LEASH_FIXTURE_COLLECTOR_INPUT\"\n",
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        Self {
            executable,
            input: dir.join("page.ndjson"),
            meaning_model: None,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.executable);
        command.env("LEASH_FIXTURE_COLLECTOR_INPUT", &self.input);
        command
    }

    fn write(&self, entries: &[Value]) {
        let mut page = entries
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        page.push('\n');
        let staged = self.input.with_extension("next");
        fs::write(&staged, page).unwrap();
        fs::rename(staged, &self.input).unwrap();
    }

    fn start_daemon(
        &self,
        database: &Database,
        runtime: &Path,
        custody: &Path,
        watch: Option<(&HostId, &Path)>,
    ) -> Daemon {
        let mut command = Command::new(env!("CARGO_BIN_EXE_leashd"));
        command.env_remove("LEASH_EMBEDDING_MODEL");
        if let Some(model) = &self.meaning_model {
            command.env("LEASH_EMBEDDING_MODEL", model);
        }
        command
            .env("LEASH_DATABASE_URL", &database.url)
            .env_remove("LEASH_RUNTIME_DIR")
            .env("XDG_RUNTIME_DIR", runtime)
            .env("LEASH_CUSTODY_DIR", custody)
            .env("LEASH_COLLECTOR", &self.executable)
            .env("LEASH_COLLECTOR_READ_HOST", "fixture-read-host")
            .env("LEASH_COLLECTOR_OPTIONS", "{}")
            .env("LEASH_PACK_NAME", "tidewatch")
            .env("LEASH_FIXTURE_COLLECTOR_INPUT", &self.input)
            .env_remove("LEASH_WATCH_FILES")
            .env_remove("LEASH_HOST_ID");
        if let Some((host, path)) = watch {
            command.env("LEASH_HOST_ID", host.as_str());
            command.env("LEASH_WATCH_FILES", std::env::join_paths([path]).unwrap());
        }
        let mut process = command.spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        let socket = runtime.join("leash/live.sock");
        loop {
            if let Ok(stream) = UnixStream::connect(&socket) {
                stream
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                return Daemon {
                    process,
                    socket: BufReader::new(stream),
                };
            }
            assert!(
                process.try_wait().unwrap().is_none(),
                "daemon exited during setup"
            );
            if Instant::now() >= deadline {
                let _ = process.kill();
                let _ = process.wait();
                panic!("daemon did not open its socket");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

fn transcript_line(number: u64, text: &str) -> Value {
    json!({
        "t": "event", "harness": "claude", "session": "fixture", "kind": "text",
        "uid": format!("line-{number}"), "ts": number + 1, "text": text,
        "source": "fixture.ndjson", "offset": number,
    })
}

fn expect_delta(daemon: &mut Daemon, total: u64, expected: &[&str]) -> Cursor {
    let ServerMessage::Delta {
        cursor,
        change: QueryDelta::Feed(delta),
        ..
    } = daemon.receive()
    else {
        panic!("expected a Feed delta");
    };
    assert_eq!(delta.position.total, total);
    let text: Vec<_> = delta
        .changes
        .iter()
        .map(|change| {
            let RowChange::Upsert { item, .. } = change else {
                panic!("unexpected removal");
            };
            item.summary.text.as_str()
        })
        .collect();
    assert_eq!(text, expected);
    cursor
}

#[test]
fn collector_lines_reach_the_feed_and_replay_by_commit_after_restart() {
    let db = Database::new();
    let data = tempfile::tempdir().unwrap();
    let local = tempfile::Builder::new()
        .prefix("leash-feed-")
        .tempdir_in("/tmp")
        .unwrap();
    let runtime = local.path().join("runtime");
    let custody = data.path().join("custody");
    let fixture = CollectorFixture::new(data.path());
    let session_line = json!({
        "t": "session", "harness": "claude", "id": "fixture", "live": true,
        "started": 1, "cwd": "sample/workspace",
    });
    let done = json!({ "t": "done", "adapters": ["claude"] });
    fixture.write(&[session_line.clone(), done.clone()]);
    let mut daemon = fixture.start_daemon(&db, &runtime, &custody, None);

    let host = legacy_host_id("fixture-read-host").unwrap();
    let session = SessionId::of("claude", "fixture", &host);
    let mut observer = Store::open(&db.url).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let agent = loop {
        let mut read = observer.snapshot().unwrap();
        let through = read.high_water().unwrap();
        if let Some(agent) = read
            .sessions(through)
            .unwrap()
            .into_iter()
            .find(|row| row.id == session)
            .and_then(|row| row.agent)
        {
            break agent;
        }
        assert!(
            Instant::now() < deadline,
            "collector did not append the initial session"
        );
        std::thread::sleep(Duration::from_millis(50));
    };

    daemon.send(&ClientMessage::Query {
        request_id: RequestId(3),
        query: Query::AgentOverview {
            agent: agent.clone(),
            session: session.clone(),
        },
    });
    assert!(matches!(daemon.receive(), ServerMessage::QueryResult {
        request_id: RequestId(3), result: QueryResult::AgentOverview(overview), ..
    } if overview.summary.state == AgentState::Working && overview.records_by_grade == [
        GradeCount { grade: Grade::Observed, count: 1 },
    ]));

    daemon.send(&ClientMessage::Query {
        request_id: RequestId(4),
        query: Query::AgentSessions {
            agent,
            window: Window {
                anchor: Anchor::End,
                before: 8,
                after: 0,
            },
        },
    });
    assert!(matches!(daemon.receive(), ServerMessage::QueryResult {
        request_id: RequestId(4), result: QueryResult::AgentSessions(sessions), ..
    } if sessions.rows.len() == 1 && sessions.rows[0].key == session));

    let pack = PackId::history();
    let bucket_width_ms = NonZeroU32::new(1000).unwrap();
    daemon.send(&ClientMessage::Query {
        request_id: RequestId(5),
        query: Query::PackOverview { pack: pack.clone() },
    });
    assert!(matches!(daemon.receive(), ServerMessage::QueryResult {
        request_id: RequestId(5), result: QueryResult::PackOverview(overview), ..
    } if overview.name == "tidewatch" && overview.agents == 1 && overview.live_agents == 1));

    daemon.send(&ClientMessage::Query {
        request_id: RequestId(6),
        query: Query::PackLanes {
            pack: pack.clone(),
            window: Window {
                anchor: Anchor::End,
                before: 8,
                after: 0,
            },
            score: ScoreRange::Live {
                buckets: NonZeroU16::new(2).unwrap(),
            },
            bucket_width_ms,
        },
    });
    assert!(matches!(daemon.receive(), ServerMessage::QueryResult {
        request_id: RequestId(6), result: QueryResult::PackLanes(lanes), ..
    } if lanes.lanes.rows.len() == 1 && lanes.lanes.rows[0].item.score.iter().any(|cell|
        cell.bucket_index == 1 && cell.count == 1 && cell.kind.is_none()
    )));

    let query = Query::Feed {
        session,
        feed: Feed::Plane { plane: Plane::Mind },
        window: Window {
            anchor: Anchor::End,
            before: 8,
            after: 0,
        },
    };
    daemon.subscribe(&query, None);
    assert!(matches!(daemon.receive(), ServerMessage::Snapshot {
        result: QueryResult::Feed(feed), ..
    } if feed.rows.is_empty()));

    let first = transcript_line(1, "first synthetic line");
    let started = Instant::now();
    fixture.write(&[session_line.clone(), first.clone(), done.clone()]);
    let published = Instant::now();
    let applied = expect_delta(&mut daemon, 1, &["first synthetic line"]);
    let elapsed = started.elapsed();
    eprintln!("transcript line reached the Feed in {elapsed:?}");
    assert!(
        elapsed <= Duration::from_secs(2),
        "transcript feed took {elapsed:?}, including {:?} to write the fixture",
        published.duration_since(started)
    );
    daemon.send(&ClientMessage::Query {
        request_id: RequestId(7),
        query: Query::Score {
            pack: pack.clone(),
            range: ScoreRange::Fixed {
                from: Timestamp::from_unix_micros(2_000_000).unwrap(),
                to: Timestamp::from_unix_micros(3_000_000).unwrap(),
            },
            bucket_width_ms,
        },
    });
    assert!(matches!(daemon.receive(), ServerMessage::QueryResult {
        request_id: RequestId(7), result: QueryResult::Score(score), ..
    } if score.rows.len() == 1 && score.rows[0].item.dominant.as_ref().is_some_and(|mark|
        mark.kind == Kind::Prose && mark.summary.text == "first synthetic line"
    )));
    daemon.send(&ClientMessage::Query {
        request_id: RequestId(8),
        query: Query::Moment {
            pack: pack.clone(),
            bucket: Bucket {
                index: 2,
                width_ms: bucket_width_ms,
            },
        },
    });
    assert!(matches!(daemon.receive(), ServerMessage::QueryResult {
        request_id: RequestId(8), result: QueryResult::Moment(moment), ..
    } if moment.rows.len() == 1 && moment.rows[0].summary.text == "first synthetic line"
        && moment.previous.is_none()
        && moment.next.is_none()));
    drop(daemon);

    let mut collector = CollectorStore::new(Store::open(&db.url).unwrap(), host).unwrap();
    let archive = Archive::open(&custody).unwrap();
    for page in [
        vec![
            session_line.clone(),
            first,
            transcript_line(2, "second line"),
            transcript_line(3, "third line"),
            done.clone(),
        ],
        vec![session_line, transcript_line(4, "fourth line"), done],
    ] {
        fixture.write(&page);
        let outcome = collect_page(
            &mut collector,
            &archive,
            fixture.command(),
            Map::new(),
            NonZeroUsize::new(4096).unwrap(),
            Timestamp::from_unix_micros(9_000_000).unwrap(),
        )
        .unwrap();
        assert_eq!(outcome, RunOutcome::Complete);
    }

    let mut daemon = fixture.start_daemon(&db, &runtime, &custody, None);
    daemon.subscribe(&query, Some(applied.clone()));
    assert!(
        matches!(daemon.receive(), ServerMessage::Subscribed { after, .. } if after == applied)
    );
    expect_delta(&mut daemon, 3, &["second line", "third line"]);
    let replayed = expect_delta(&mut daemon, 4, &["fourth line"]);
    daemon.send(&ClientMessage::Query {
        request_id: RequestId(2),
        query,
    });
    assert!(matches!(daemon.receive(), ServerMessage::QueryResult {
        request_id: RequestId(2), cursor, result: QueryResult::Feed(feed), ..
    } if cursor == replayed && feed.rows.len() == 4));
    daemon.send(&ClientMessage::Query {
        request_id: RequestId(10),
        query: Query::SearchText {
            term: "fourth line".to_owned(),
            limit: NonZeroU16::new(10).unwrap(),
        },
    });
    assert!(matches!(daemon.receive(), ServerMessage::QueryResult {
        request_id: RequestId(10), result: QueryResult::SearchText(hits), ..
    } if hits.items.len() == 1 && hits.items[0].kind == Kind::Prose &&
        hits.items[0].preview.as_ref().is_some_and(|p| p.text.contains("fourth line"))));
    daemon.send(&ClientMessage::Query {
        request_id: RequestId(11),
        query: Query::SearchMeaning {
            term: "fourth line".into(),
            limit: NonZeroU16::new(10).unwrap(),
        },
    });
    assert!(matches!(
        daemon.receive(),
        ServerMessage::Refused {
            error: leash_api::Refusal::NotRecordedYet {
                surface: leash_api::Surface::MeaningSearch
            },
            ..
        }
    ));
    daemon.send(&ClientMessage::Query {
        request_id: RequestId(9),
        query: Query::Moment {
            pack,
            bucket: Bucket {
                index: 3,
                width_ms: bucket_width_ms,
            },
        },
    });
    assert!(matches!(daemon.receive(), ServerMessage::QueryResult {
        request_id: RequestId(9), result: QueryResult::Moment(moment), ..
    } if moment.rows.len() == 1 && moment.rows[0].summary.text == "second line"
        && moment.previous.as_ref().is_some_and(|entry| entry.summary.text == "first synthetic line")
        && moment.next.as_ref().is_some_and(|entry| entry.summary.text == "third line")));
}

#[test]
fn configured_meaning_search_returns_a_preview_for_a_word_absent_from_the_record() {
    use leash_model::{Draft, Producer, Subject, Surface};
    let db = Database::new();
    if !Client::connect(&db.url, NoTls)
        .unwrap()
        .query_one(
            "select exists(select from pg_available_extensions where name='vector')",
            &[],
        )
        .unwrap()
        .get::<_, bool>(0)
    {
        return;
    }
    let data = tempfile::tempdir().unwrap();
    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    let model_path = data.path().join("garden.vec");
    let vocabulary = b"2 2\nseed 1 0\nsprout 1 0\n";
    fs::write(&model_path, vocabulary).unwrap();
    let model = leash_store::EmbeddingModel::read(&vocabulary[..]).unwrap();
    let at = Timestamp::from_unix_micros(1).unwrap();
    let record = Draft {
        kind: Kind::Prose,
        plane: Plane::Mind,
        at,
        seen: at,
        host: legacy_host_id("search-fixture").unwrap(),
        subject: Subject::default(),
        producer: Producer {
            surface: Surface::Transcript,
            key: None,
        },
        refs: vec![],
        body: json!({"text":"seed"}),
        source: None,
        raw: None,
        grade: Grade::Observed,
        receipt: None,
    }
    .seal()
    .unwrap();
    let mut store = Store::open(&db.url).unwrap();
    store.append(&[record]).unwrap();
    assert_eq!(store.index_vectors(&model).unwrap(), 1);
    let mut fixture = CollectorFixture::new(data.path());
    fixture.meaning_model = Some(model_path.clone());
    fixture.write(&[json!({"t":"done","adapters":[]})]);
    let mut daemon = fixture.start_daemon(&db, runtime.path(), &data.path().join("custody"), None);
    let limit = NonZeroU16::new(8).unwrap();
    daemon.send(&ClientMessage::Query {
        request_id: RequestId(1),
        query: Query::SearchText {
            term: "sprout".into(),
            limit,
        },
    });
    assert!(
        matches!(daemon.receive(),ServerMessage::QueryResult {result:QueryResult::SearchText(p),..} if p.items.is_empty())
    );
    daemon.send(&ClientMessage::Query {
        request_id: RequestId(2),
        query: Query::SearchMeaning {
            term: "sprout".into(),
            limit,
        },
    });
    assert!(
        matches!(daemon.receive(),ServerMessage::QueryResult {result:QueryResult::SearchVector(p),..} if p.items.len()==1 && p.items[0].preview.as_ref().is_some_and(|v| v.text=="seed"))
    );
    // Rotate to another indexed model without restarting the daemon.
    let next = b"2 2\nseed 1 0\nbloom 1 0\n";
    let model = leash_store::EmbeddingModel::read(&next[..]).unwrap();
    assert_eq!(store.index_vectors(&model).unwrap(), 1);
    let staged = model_path.with_extension("new");
    fs::write(&staged, next).unwrap();
    fs::rename(staged, model_path).unwrap();
    daemon.send(&ClientMessage::Query {
        request_id: RequestId(3),
        query: Query::SearchMeaning {
            term: "bloom".into(),
            limit,
        },
    });
    assert!(
        matches!(daemon.receive(),ServerMessage::QueryResult {result:QueryResult::SearchVector(p),..} if p.items.len()==1),
        "the daemon retained the replaced model"
    );
}

#[test]
fn feed_detail_and_strata_show_the_grade_supported_on_this_read() {
    use leash_model::{Draft, Producer, Receipt, Subject, Surface};
    let db = Database::new();
    let data = tempfile::tempdir().unwrap();
    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    let custody = data.path().join("custody");
    let host = legacy_host_id("grade-fixture").unwrap();
    let session = SessionId::of("fixture", "grade", &host);
    let at = Timestamp::from_unix_micros(1).unwrap();
    let archive = Archive::open(&custody).unwrap();
    let raw = archive
        .keep(&host, "fixture", &b"seed"[..])
        .unwrap()
        .whole();
    let record = Draft {
        kind: Kind::Prose,
        plane: Plane::Mind,
        at,
        seen: at,
        host,
        subject: Subject {
            session: Some(session.clone()),
            ..Default::default()
        },
        producer: Producer {
            surface: Surface::Transcript,
            key: None,
        },
        refs: vec![],
        body: json!({"text":"seed"}),
        source: None,
        raw: Some(raw),
        grade: Grade::Signed,
        receipt: Some(Receipt {
            ledger: "fixture".into(),
            sequence: 1,
            leaf: "00".into(),
            signers: vec!["fixture".into()],
            signed_at: at,
        }),
    }
    .seal()
    .unwrap();
    Store::open(&db.url)
        .unwrap()
        .append(std::slice::from_ref(&record))
        .unwrap();
    let fixture = CollectorFixture::new(data.path());
    fixture.write(&[json!({"t":"done","adapters":[]})]);
    let mut daemon = fixture.start_daemon(&db, runtime.path(), &custody, None);
    let mut query = |query| {
        daemon.send(&ClientMessage::Query {
            request_id: RequestId(1),
            query,
        });
        daemon.receive()
    };
    for grade in [Grade::Held, Grade::Failed] {
        if grade == Grade::Failed {
            fs::rename(custody.join("objects"), custody.join("objects.displaced")).unwrap();
        }
        let feed = query(Query::Feed {
            session: session.clone(),
            feed: Feed::Plane { plane: Plane::Mind },
            window: Window {
                anchor: Anchor::End,
                before: 10,
                after: 0,
            },
        });
        assert!(
            matches!(feed, ServerMessage::QueryResult {result: QueryResult::Feed(f), ..} if f.rows[0].item.grade == grade)
        );
        let strata = query(Query::Strata {
            pack: PackId::history(),
            limit: NonZeroU16::new(20).unwrap(),
        });
        assert!(
            matches!(strata, ServerMessage::QueryResult {result: QueryResult::Strata(s), ..} if s.items.iter().any(|p| p.record == *record.id() && p.captured_grade == Grade::Signed && p.grade == Some(grade)))
        );
        let search = query(Query::SearchText {
            term: "seed".into(),
            limit: NonZeroU16::new(1).unwrap(),
        });
        assert!(
            matches!(search, ServerMessage::QueryResult {result: QueryResult::SearchText(p), ..}
            if p.items[0].grade == grade && p.items[0].preview.is_some() == (grade == Grade::Held))
        );
        let detail = query(Query::RecordDetail {
            record: record.id().clone(),
        });
        if grade == Grade::Held {
            assert!(
                matches!(detail, ServerMessage::QueryResult {result: QueryResult::RecordDetail(d), ..} if d.grade == grade)
            );
        } else {
            assert!(matches!(detail, ServerMessage::Refused { .. }));
        }
    }
}

#[test]
fn a_watched_file_has_a_story_and_can_restore_an_earlier_version() {
    let db = Database::new();
    let data = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir_in("/tmp").unwrap();
    let runtime = local.path().join("runtime");
    let watched = local.path().join("fixture.txt");
    let custody = data.path().join("custody");
    let fixture = CollectorFixture::new(data.path());
    fixture.write(&[json!({"t": "done", "adapters": []})]);
    let host = legacy_host_id("fixture-read-host").unwrap();
    fs::write(&watched, b"earlier fixture text").unwrap();
    let metadata = fs::metadata(&watched).unwrap();
    let file = FileId::inode(&host, metadata.dev(), metadata.ino());
    let mut daemon = fixture.start_daemon(&db, &runtime, &custody, Some((&host, &watched)));

    let mut story = |versions| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            daemon.send(&ClientMessage::Query {
                request_id: RequestId(1),
                query: Query::FileStory {
                    file: file.clone(),
                    limit: NonZeroU16::new(10).unwrap(),
                },
            });
            let ServerMessage::QueryResult {
                result: QueryResult::FileStory(story),
                ..
            } = daemon.receive()
            else {
                panic!("expected file story");
            };
            if story.items.len() >= versions {
                return story;
            }
            assert!(
                Instant::now() < deadline,
                "watcher did not capture the requested version"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let first = story(1).items.pop().unwrap();
    fs::write(&watched, b"later fixture text").unwrap();
    let mut versions = story(2).items.into_iter();
    let latest = versions.next().unwrap();
    assert_eq!(
        latest.before.as_ref(),
        first.bytes.as_ref().map(|bytes| &bytes.blob)
    );
    assert_eq!(latest.observation.grade, Grade::Held);
    assert_eq!(versions.next().unwrap(), first);
    drop(daemon);
    let archive = Archive::open(&custody).unwrap();
    let replaced = archive
        .restore(&host, first.bytes.as_ref().unwrap(), &watched)
        .unwrap();
    assert_eq!(fs::read(watched).unwrap(), b"earlier fixture text");
    assert_eq!(
        archive.read(&replaced.whole()).unwrap(),
        b"later fixture text"
    );
}

#[test]
fn native_capture_resumes_an_unfinished_line_once_after_restart() {
    let db = Database::new();
    let data = tempfile::tempdir().unwrap();
    let runtime = tempfile::Builder::new()
        .prefix("leash-native-")
        .tempdir_in("/tmp")
        .unwrap();
    let source = data.path().join("session.jsonl");
    let custody = data.path().join("custody");
    let host = legacy_host_id("native-example").unwrap();
    fs::write(&source, b"{\"timestamp\":\"2026-01-10T12:00:00Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"sample\"}}\n{\"timestamp\":").unwrap();
    let start = || {
        Command::new(env!("CARGO_BIN_EXE_leashd"))
            .env("LEASH_DATABASE_URL", &db.url)
            .env("LEASH_RUNTIME_DIR", runtime.path().join("socket"))
            .env("LEASH_CUSTODY_DIR", &custody)
            .env("LEASH_HOST_ID", host.as_str())
            .env(
                "LEASH_TRANSCRIPTS",
                json!([{"harness":"codex","path":source}]).to_string(),
            )
            .env_remove("LEASH_WATCH_FILES")
            .env_remove("LEASH_COLLECTOR")
            .spawn()
            .unwrap()
    };
    let mut store = Store::open(&db.url).unwrap();
    let mut wait_for = |expected| {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let rows = store
                .snapshot()
                .unwrap()
                .records_after(leash_store::Cursor(0), 100)
                .unwrap();
            assert!(
                rows.len() <= expected,
                "a partial or replayed line entered the graph"
            );
            if rows.len() == expected {
                break rows;
            }
            assert!(
                Instant::now() < deadline,
                "native worker did not publish a completed line"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    };
    let mut child = start();
    wait_for(1);
    child.kill().unwrap();
    child.wait().unwrap();
    let mut child = start();
    fs::OpenOptions::new().append(true).open(&source).unwrap().write_all(b"\"2026-01-10T12:00:01Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"function_call\",\"call_id\":\"demo\"}}\n").unwrap();
    let rows = wait_for(2);
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(rows.iter().any(|r| r.record.kind == Kind::ToolCall));
    let archive = Archive::open(custody).unwrap();
    for row in rows {
        archive.check(&row.record).unwrap();
    }
}
