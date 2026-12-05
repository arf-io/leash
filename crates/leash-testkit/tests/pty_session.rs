//! A program in a pseudo-terminal, driven as an operator would drive it: its output decoded to
//! a frame, keys sent, the window resized, and every way a wait can end.
//!
//! The programs are the system's shell and its small tools, so these tests need nothing of
//! Leash to exist.

use std::time::Duration;

use leash_testkit::cells::Rgb;
use leash_testkit::pty::{indexed, PtyError, PtySession, DEFAULT_GROUND, DEFAULT_INK};

const SOON: Duration = Duration::from_secs(20);
const NO_ENV: [(&str, &str); 0] = [];

fn shell(script: &str, size: (u16, u16)) -> PtySession {
    PtySession::start("/bin/sh", &["-c", script], &NO_ENV, size)
        .expect("the shell starts in a pseudo-terminal")
}

#[test]
fn what_a_program_draws_is_read_as_cells_with_their_colours() {
    // True colour on a ground, then a colour from the 256 palette, then the terminal's own.
    let script = r#"printf '\033[38;2;127;224;192;48;2;10;13;20m◆ rook\033[0m \033[38;5;196mheld\033[0m plain\n'; read line"#;
    let mut session = shell(script, (40, 5));
    let frame = session
        .wait_for_text(SOON, "plain")
        .expect("the line is drawn");
    assert_eq!((frame.columns(), frame.rows()), (40, 5));
    assert_eq!(frame.text()[0].trim_end(), "◆ rook held plain");

    let sigil = frame.cell(0, 0).unwrap();
    assert_eq!(
        (sigil.glyph(), sigil.ink().value(), sigil.ground().value()),
        ('◆', 0x7fe0c0, 0x0a0d14)
    );
    let held = frame.cell(7, 0).unwrap();
    assert_eq!(
        (held.glyph(), held.ink().value(), held.ground().value()),
        ('h', 0xff0000, DEFAULT_GROUND)
    );
    let plain = frame.cell(12, 0).unwrap();
    assert_eq!(
        (plain.glyph(), plain.ink(), plain.ground()),
        (
            'p',
            Rgb::new(DEFAULT_INK).unwrap(),
            Rgb::new(DEFAULT_GROUND).unwrap()
        )
    );
    let empty = frame.cell(39, 4).unwrap();
    assert_eq!(empty.glyph(), ' ');
}

#[test]
fn keys_reach_the_program_and_it_ends_with_its_own_status() {
    let mut session = shell(
        r#"printf 'name? '; read name; printf 'hello %s\n' "$name"; exit 7"#,
        (40, 5),
    );
    session.wait_for_text(SOON, "name?").unwrap();
    session.send(b"rook\n").unwrap();
    session.wait_for_text(SOON, "hello rook").unwrap();
    let (status, last) = session.finish(SOON).expect("the program ends");
    assert_eq!(status.code(), Some(7));
    assert!(
        last.text().iter().any(|row| row.contains("hello rook")),
        "the last screen is kept"
    );
}

#[test]
fn the_program_sees_the_size_it_was_given_and_every_resize() {
    let mut session = shell("stty size; read line; stty size; read line", (84, 26));
    session
        .wait_for_text(SOON, "26 84")
        .expect("the terminal is 84 columns by 26 rows");
    session.resize((124, 38)).unwrap();
    session.send(b"\n").unwrap();
    let frame = session
        .wait_for_text(SOON, "38 124")
        .expect("the program sees the new size");
    assert_eq!(
        (frame.columns(), frame.rows()),
        (124, 38),
        "and so does the frame"
    );
}

#[test]
fn the_program_gets_a_small_fixed_environment_and_what_the_test_adds() {
    let mut session = PtySession::start(
        "/bin/sh",
        // The marker comes after everything `env` wrote, so the whole list is on the screen.
        &["-c", "env; echo that-is-all; read line"],
        &[("LEASH_TEST_WORLD", "tidewatch")],
        (100, 40),
    )
    .unwrap();
    let frame = session.wait_for_text(SOON, "that-is-all").unwrap();
    assert!(frame
        .text()
        .iter()
        .any(|row| row.trim_end() == "LEASH_TEST_WORLD=tidewatch"));
    let rows = frame.text();
    for wanted in [
        "TERM=xterm-256color",
        "COLORTERM=truecolor",
        "HOME=/",
        "PATH=/usr/bin:/bin",
    ] {
        assert!(
            rows.iter().any(|row| row.trim_end() == wanted),
            "the program's environment has {wanted}"
        );
    }
    // The test runner's own environment holds these; none reaches the program.
    for name in ["CARGO", "USER=", "LOGNAME=", "TMPDIR=", "SSH_"] {
        assert!(
            !rows.iter().any(|row| row.contains(name)),
            "{name} leaked into the program's environment"
        );
    }
}

#[test]
fn a_wait_that_is_not_met_fails_at_its_deadline_and_shows_the_screen() {
    let mut session = shell("printf 'still here'; read line", (20, 3));
    session.wait_for_text(SOON, "still here").unwrap();
    let error = session
        .wait_for_text(Duration::from_millis(150), "something else")
        .expect_err("it never comes");
    let PtyError::Timeout { waited, last } = &error else {
        panic!("expected a timeout, got {error}")
    };
    assert_eq!(*waited, Duration::from_millis(150));
    assert_eq!(last.text()[0].trim_end(), "still here");
    assert_eq!(
        error.to_string(),
        "after 150 ms the screen still did not show what was waited for; it showed:\n  |still here          |\n  |                    |\n  |                    |"
    );
}

#[test]
fn a_program_that_ends_before_the_wait_is_met_is_reported_as_ended_not_as_slow() {
    let mut session = shell("printf 'done'", (20, 2));
    let error = session
        .wait_for_text(SOON, "never drawn")
        .expect_err("the program is gone");
    let PtyError::Ended { last } = &error else {
        panic!("expected the program to have ended, got {error}")
    };
    assert_eq!(last.text()[0].trim_end(), "done");
    assert!(error
        .to_string()
        .starts_with("the program ended before the screen showed what was waited for"));
}

#[test]
fn a_program_that_outlives_its_deadline_is_killed_and_reported() {
    let session = shell("read line", (20, 2));
    let error = session
        .finish(Duration::from_millis(200))
        .expect_err("it is waiting for a key that never comes");
    assert!(
        matches!(error, PtyError::StillRunning { waited } if waited == Duration::from_millis(200)),
        "{error}"
    );
    assert_eq!(
        error.to_string(),
        "the program was still running after 200 ms"
    );
}

#[test]
fn a_program_that_cannot_be_started_or_a_size_no_terminal_has_is_refused() {
    let missing = PtySession::start("/nonexistent/leash", &["--version"], &NO_ENV, (80, 25));
    assert!(matches!(
        missing,
        Err(PtyError::Io {
            doing: "starting the program",
            ..
        })
    ));
    for size in [(0, 25), (80, 0), (1001, 25)] {
        let refused = PtySession::start("/bin/sh", &["-c", "true"], &NO_ENV, size);
        assert!(matches!(refused, Err(PtyError::Size { .. })), "{size:?}");
    }
    let mut session = shell("read line", (80, 25));
    assert!(matches!(
        session.resize((0, 0)),
        Err(PtyError::Size {
            columns: 0,
            rows: 0
        })
    ));
    assert_eq!(
        PtyError::Size {
            columns: 0,
            rows: 25
        }
        .to_string(),
        "no terminal is 0 x 25 cells here"
    );
}

#[test]
fn the_256_palette_is_xterms() {
    for (index, colour) in [
        (0, 0x000000),
        (1, 0x800000),
        (7, 0xc0c0c0),
        (9, 0xff0000),
        (15, 0xffffff),
        (16, 0x000000),
        (21, 0x0000ff),
        (46, 0x00ff00),
    ] {
        assert_eq!(indexed(index), colour, "colour {index}");
    }
    for (index, colour) in [
        (59, 0x5f5f5f),
        (196, 0xff0000),
        (231, 0xffffff),
        (232, 0x080808),
        (244, 0x808080),
        (255, 0xeeeeee),
    ] {
        assert_eq!(indexed(index), colour, "colour {index}");
    }
}
