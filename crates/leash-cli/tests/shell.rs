//! m0-33, end to end: the `leash` binary on a real pseudo-terminal, drawing the sample
//! world, switching places on the digit keys, and quitting on q.

use std::fs::Permissions;
use std::io::BufReader;
use std::num::NonZeroUsize;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::process::Command;
use std::time::{Duration, Instant};

use leash_api::{read_request, ClientMessage, Query};
use leash_testkit::pty::PtySession;

#[test]
fn typing_a_search_repaints_without_resizing_the_terminal() {
    let mut session = PtySession::start(
        env!("CARGO_BIN_EXE_leash"),
        &["--sample"],
        &[] as &[(&str, &str)],
        (120, 38),
    )
    .unwrap();
    let timeout = Duration::from_secs(10);
    session.wait_for_text(timeout, "tidewatch").unwrap();
    session.send(b"/").unwrap();
    session.wait_for_text(timeout, "Find").unwrap();
    session.send(b"tide").unwrap();
    session.wait_for_text(timeout, "Find  tide").unwrap();
    session.send(b"\r").unwrap();
    session.wait_for_text(timeout, "Enter  pivot").unwrap();
    session.send(b"q").unwrap();
    assert!(session.finish(timeout).unwrap().0.success());
}

#[test]
fn the_agent_feed_preserves_the_selected_record_across_filter_and_depth_changes() {
    let mut terminal = PtySession::start(
        env!("CARGO_BIN_EXE_leash"),
        &["--sample"],
        &[] as &[(&str, &str)],
        (160, 48),
    )
    .unwrap();
    let timeout = Duration::from_secs(10);
    terminal.wait_for_text(timeout, "tidewatch").unwrap();
    terminal.send(b"2").unwrap();
    terminal.wait_for_text(timeout, "SESSIONS").unwrap();
    terminal.send(b"f").unwrap();
    terminal.wait_for_text(timeout, "1 of 6").unwrap();
    terminal.send(b"f").unwrap();
    terminal.wait_for_text(timeout, "1 of 2").unwrap();
    terminal
        .wait_for_text(timeout, "prose  ·  summary")
        .unwrap();
    terminal.send(b"d").unwrap();
    terminal
        .wait_for_text(timeout, "prose  ·  one line")
        .unwrap();
    terminal.send(b"x").unwrap();
    terminal
        .wait_for_text(timeout, "Agreed. Keeping the proof")
        .unwrap();
    terminal.send(b"b").unwrap();
    terminal
        .wait_for_text(timeout, "prose  ·  one line")
        .unwrap();
    terminal.send(b"q").unwrap();
    assert!(terminal.finish(timeout).unwrap().0.success());
}

#[test]
fn the_sample_world_draws_switches_places_and_quits() {
    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    let mut session = PtySession::start(
        env!("CARGO_BIN_EXE_leash"),
        &[] as &[&str],
        &[("XDG_RUNTIME_DIR", runtime.path())],
        (160, 48),
    )
    .expect("leash starts in a terminal");

    // The Pack screen arrives: the pack's name, the selected lane, the hold's rule.
    session
        .wait_for_text(Duration::from_secs(20), "tidewatch")
        .expect("the masthead names the pack");
    session
        .wait_for_text(Duration::from_secs(5), "rook")
        .expect("the lanes hold the selected agent");
    session
        .wait_for_text(Duration::from_secs(5), "git.no-force-push")
        .expect("the hold strip names its rule");
    session
        .wait_for_text(Duration::from_secs(5), "sample")
        .expect("fallback identifies the sample data");
    session
        .wait_for_text(Duration::from_secs(5), "L E A S H")
        .expect("the starting animation settles");

    // Place key 2: the Agent screen, with its session strip.
    session.send(b"2").expect("the place key is typed");
    session
        .wait_for(Duration::from_secs(5), |frame| {
            let rows = frame.text();
            rows.iter().any(|row| row.contains("SESSIONS"))
                && !rows.iter().any(|row| row.contains("L E A S H"))
        })
        .expect("the Agent screen first draws during its entrance");
    session
        .wait_for_text(Duration::from_secs(5), "L E A S H")
        .expect("the Agent animation settles");

    // Place key 1: back to the Pack.
    session.send(b"1").expect("the place key is typed");
    session
        .wait_for(Duration::from_secs(5), |frame| {
            let rows = frame.text();
            rows.iter().any(|row| row.contains("SCORE"))
                && !rows.iter().any(|row| row.contains("L E A S H"))
        })
        .expect("the Pack entrance plays again on return");
    session
        .wait_for_text(Duration::from_secs(5), "L E A S H")
        .expect("the Pack animation settles again");

    session.send(b"q").expect("q is typed");
    let (status, _last) = session
        .finish(Duration::from_secs(10))
        .expect("leash exits");
    assert!(status.success(), "leash leaves with success: {status:?}");
}

#[test]
fn without_a_terminal_and_for_unknown_verbs_the_refusals_are_named() {
    // No TTY: the shell refuses by name instead of drawing into a pipe.
    let out = Command::new(env!("CARGO_BIN_EXE_leash"))
        .arg("--sample")
        .output()
        .expect("leash runs");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("must be the terminal"),
        "the refusal names the terminal: {err}"
    );

    // An unknown verb is not available yet, and says so (INV-26's spirit).
    let out = Command::new(env!("CARGO_BIN_EXE_leash"))
        .arg("wire")
        .output()
        .expect("leash runs");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("not available yet"),
        "the refusal is honest: {err}"
    );
}

#[test]
fn no_arguments_connects_to_the_local_daemon() {
    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    let private = runtime.path().join("leash");
    std::fs::create_dir(&private).unwrap();
    std::fs::set_permissions(&private, Permissions::from_mode(0o700)).unwrap();
    let listener = UnixListener::bind(private.join("live.sock")).unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut session = PtySession::start(
        env!("CARGO_BIN_EXE_leash"),
        &[] as &[&str],
        &[("XDG_RUNTIME_DIR", runtime.path())],
        (120, 30),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(
                    Instant::now() < deadline,
                    "leash did not discover the daemon"
                );
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(error) => panic!("accept: {error}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let request = read_request(
        &mut BufReader::new(&stream),
        NonZeroUsize::new(4096).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        request,
        Some(ClientMessage::Subscribe {
            query: Query::PackOverview { .. },
            ..
        })
    ));
    session.send(b"q").unwrap();
    let (status, _) = session.finish(Duration::from_secs(5)).unwrap();
    assert!(status.success());
}

#[test]
fn a_dead_socket_refuses_with_the_path_and_the_alternative() {
    // In a real terminal (the TTY check passes first), live mode with a dead socket
    // refuses by name and points at --sample. The refusal lands on the PTY's screen.
    let session = PtySession::start(
        env!("CARGO_BIN_EXE_leash"),
        &[
            "--socket",
            "/tmp/leash-shell-test-nowhere.sock",
            "--pack",
            "pk_01HQ3V7J8N9P2R4T6W8Y0A1C2E",
        ],
        &[(
            "LEASH_BUILD_ROOT",
            std::env::var("LEASH_BUILD_ROOT").unwrap_or_default(),
        )],
        (120, 30),
    )
    .expect("leash starts in a terminal");
    let (status, last) = session
        .finish(Duration::from_secs(10))
        .expect("leash exits on its own");
    assert!(!status.success(), "a dead socket is a failure, named");
    let text = last.text().join("\n");
    assert!(
        text.contains("no leashd answers") && text.contains("--sample"),
        "the refusal names the socket and the way to see something anyway: {text}"
    );
}
