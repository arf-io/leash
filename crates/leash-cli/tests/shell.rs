//! m0-33, end to end: the `leash` binary on a real pseudo-terminal, drawing the sample
//! world, switching places on the digit keys, and quitting on ctrl-q; and its refusals,
//! which are named, never silent.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use leash_testkit::pty::PtySession;

fn leash_binary() -> PathBuf {
    // The test binary lives in target/<profile>/deps; the built binary beside it.
    let mut path = std::env::current_exe().expect("the test knows itself");
    path.pop();
    if path.ends_with("deps") {
        path.pop();
    }
    path.join("leash")
}

#[test]
fn the_sample_world_draws_switches_places_and_quits() {
    let mut session = PtySession::start(
        leash_binary(),
        &["--sample"],
        &[(
            "LEASH_BUILD_ROOT",
            std::env::var("LEASH_BUILD_ROOT").unwrap_or_default(),
        )],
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

    // Place key 2: the Agent screen, with its session strip.
    session.send(b"2").expect("the place key is typed");
    session
        .wait_for_text(Duration::from_secs(10), "SESSIONS")
        .expect("the agent screen's strip arrives");

    // Place key 1: back to the Pack.
    session.send(b"1").expect("the place key is typed");
    session
        .wait_for_text(Duration::from_secs(10), "SCORE")
        .expect("the pack screen returns");

    // Ctrl-q leaves cleanly and restores the terminal.
    session.send(&[0x11]).expect("ctrl-q is typed");
    let (status, _last) = session
        .finish(Duration::from_secs(10))
        .expect("leash exits");
    assert!(status.success(), "leash leaves with success: {status:?}");
}

#[test]
fn without_a_terminal_or_a_pack_the_refusals_are_named() {
    // No TTY: the shell refuses by name instead of drawing into a pipe.
    let out = Command::new(leash_binary())
        .arg("--sample")
        .output()
        .expect("leash runs");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("must be the terminal"),
        "the refusal names the terminal: {err}"
    );

    // Live mode with nothing configured: the pack defaults to the history pack, so
    // the socket is what is missing, and the refusal says every way to give one.
    let out = Command::new(leash_binary())
        .env_remove("LEASH_SOCKET")
        .env_remove("LEASH_RUNTIME_DIR")
        .output()
        .expect("leash runs");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("no daemon socket named") && err.contains("--sample"),
        "the refusal names the missing socket and the sample alternative: {err}"
    );

    // An unknown verb is not available yet, and says so (INV-26's spirit).
    let out = Command::new(leash_binary())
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
fn a_dead_socket_refuses_with_the_path_and_the_alternative() {
    // In a real terminal (the TTY check passes first), live mode with a dead socket
    // refuses by name and points at --sample. The refusal lands on the PTY's screen.
    let session = PtySession::start(
        leash_binary(),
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
