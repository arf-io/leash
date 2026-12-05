//! A private gate run uses the two captured harness sessions and a live daemon.
use leash_testkit::pty::PtySession;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(12);

fn select(terminal: &mut PtySession, label: &str) {
    let selected = |rows: Vec<String>| rows.into_iter().find(|r| r.trim_start().starts_with('▸'));
    let mut row = terminal
        .wait_for(TIMEOUT, |f| selected(f.text()).is_some())
        .map(|f| selected(f.text()).unwrap())
        .unwrap_or_else(|_| panic!("no selected row"));
    for _ in 0..80 {
        if row.contains(label) {
            return;
        }
        terminal.send(b"j").unwrap();
        let next = terminal
            .wait_for(TIMEOUT, |f| selected(f.text()).is_some_and(|s| s != row))
            .unwrap_or_else(|_| panic!("no further selectable row"));
        row = selected(next.text()).unwrap();
    }
    panic!("the requested row was outside the displayed window");
}

#[test]
#[ignore = "local: requires the bounded two-writer experiment and a running daemon"]
fn two_real_writers_and_the_unnamed_effect_are_visible_in_the_terminal() {
    let file =
        std::env::var("LEASH_LOCAL_GATE_FILENAME").expect("set the first synthetic filename");
    let sibling =
        std::env::var("LEASH_LOCAL_GATE_SIBLING").expect("set the second synthetic filename");
    let socket = std::env::var("LEASH_SOCKET").expect("set the experiment socket");
    let mut terminal = PtySession::start(
        env!("CARGO_BIN_EXE_leash"),
        &["--socket", &socket],
        &[] as &[(&str, &str)],
        (200, 56),
    )
    .unwrap();
    let seen = |term: &mut PtySession, label: &str, stage: &str| {
        term.wait_for_text(TIMEOUT, label)
            .unwrap_or_else(|_| panic!("missing gate field during {stage}"));
    };
    seen(&mut terminal, "live", "initial live connection");
    terminal.send(b"3").unwrap();
    seen(&mut terminal, &file, "file list");
    select(&mut terminal, &file);
    terminal.send(b"\r").unwrap();
    seen(&mut terminal, "aider ·", "newer attribution");
    seen(&mut terminal, "cline ·", "earlier attribution");
    select(&mut terminal, "Files changed by this tool call");
    terminal.send(b"\r").unwrap();
    seen(&mut terminal, "File effects", "tool call pivot");
    seen(&mut terminal, &sibling, "sibling effect");
    seen(&mut terminal, &file, "original effect");
    terminal.send(b"b").unwrap();
    seen(&mut terminal, "aider ·", "return to file story");
    let frame = terminal.wait_for(TIMEOUT, |f| {
        f.text().iter().any(|row| {
            row.trim_start().starts_with('▸') && row.contains("Files changed by this tool call")
        })
    });
    assert!(frame.is_ok(), "Back lost the selected call");
    terminal.send(b"q").unwrap();
    assert!(terminal.finish(TIMEOUT).unwrap().0.success());
}
