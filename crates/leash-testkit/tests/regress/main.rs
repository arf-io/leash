//! Regression tests: one for every bug found in this crate, named for it, each the
//! reproduction as it was reported.

use leash_testkit::cells::{Cell, Frame, FrameError, Rgb};

fn twelve_by_two() -> Frame {
    let ink = Rgb::new(0xabcdef).unwrap();
    let ground = Rgb::new(0x000001).unwrap();
    Frame::filled(12, 2, Cell::new('a', ink, ground).unwrap()).unwrap()
}

/// Review r2, finding 1: `from_golden` read text that `to_golden` never writes as a valid
/// frame, so a golden in the repository need not have been what accepting its frame writes.
#[test]
fn r2_1_a_golden_is_read_only_as_exactly_what_is_written() {
    let good = twelve_by_two().to_golden();
    for (what, text) in [
        ("every newline as CRLF", good.replace('\n', "\r\n")),
        (
            "a signed run count",
            good.replacen("12xabcdef", "+12xabcdef", 1),
        ),
        (
            "a padded run count",
            good.replacen("12xabcdef", "012xabcdef", 1),
        ),
        (
            "a signed and padded size",
            good.replacen("size 12 2", "size +12 02", 1),
        ),
    ] {
        assert!(
            matches!(Frame::from_golden(&text), Err(FrameError::Line { .. })),
            "{what} was read as a frame"
        );
    }
    assert_eq!(Frame::from_golden(&good), Ok(twelve_by_two()));
}

/// Review r2, finding 2: a run count near the top of `usize` overflowed the sum it was
/// checked with, and panicked instead of being refused.
#[test]
fn r2_2_a_run_count_near_the_top_of_its_range_is_refused() {
    let good = twelve_by_two().to_golden();
    let text = good.replacen("0: 12xabcdef", "0: 1xabcdef 18446744073709551615x000000", 1);
    assert!(matches!(
        Frame::from_golden(&text),
        Err(FrameError::Line { .. })
    ));
}

/// Review r2, finding 3: `from_dump` panicked on a coordinate of 4294967295 while building
/// the error that refuses it.
#[test]
fn r2_3_a_dump_coordinate_of_u32_max_is_refused() {
    assert!(matches!(
        Frame::from_dump("4294967295 0 97 1 1\n"),
        Err(FrameError::Size { .. })
    ));
}

/// Review r2, finding 5: a cell's fields were public, so a cell holding a control character
/// could be built around `Cell::new`, set into a frame and accepted as a golden that could
/// not be read back. The fields are private now; this holds the only other ways to a cell.
#[test]
fn r2_5_no_cell_holds_a_control_character() {
    let cell = twelve_by_two().cell(0, 0).unwrap();
    assert_eq!(cell.with_glyph('\n'), None);
    assert_eq!(Cell::new('\u{1b}', cell.ink(), cell.ground()), None);
    // Every frame that can be made is read back from its own golden.
    let mut frame = twelve_by_two();
    frame.set(3, 1, cell.with_glyph('|').unwrap()).unwrap();
    assert_eq!(Frame::from_golden(&frame.to_golden()), Ok(frame));
}

// Review r2, findings 4 and 6 (a failed write left a partial file in the golden folder, and
// no test noticed a write that bypassed the neighbour file) are held by the two
// `write_through` tests in src/golden.rs: the failure has to be injected below the public
// interface, since a full disk cannot be arranged from here.

mod pty {
    use std::process::Command;
    use std::time::{Duration, Instant};

    use leash_testkit::pty::{PtyError, PtySession};

    const NO_ENV: [(&str, &str); 0] = [];

    fn shell(script: &str) -> PtySession {
        PtySession::start("/bin/sh", &["-c", script], &NO_ENV, (60, 6)).expect("the shell starts")
    }

    /// Whether any process on this machine was started with this text in its command line.
    fn running(marker: &str) -> bool {
        let listed = Command::new("/bin/ps")
            .args(["-ax", "-o", "command"])
            .output()
            .expect("ps runs");
        String::from_utf8_lossy(&listed.stdout)
            .lines()
            .any(|line| line.contains(marker))
    }

    /// Review r7, finding 5: finish() did not end while a program kept printing. Its drain
    /// loop never looked at the clock, so `yes` with a one-second deadline was still running
    /// after fifteen, and the unbounded channel grew with every line.
    #[test]
    fn r7_5_a_program_that_prints_without_end_is_stopped_at_its_deadline() {
        let session = shell("yes leash");
        let started = Instant::now();
        let error = session
            .finish(Duration::from_secs(1))
            .expect_err("yes never ends by itself");
        assert!(matches!(error, PtyError::StillRunning { .. }), "{error}");
        assert!(
            started.elapsed() < Duration::from_secs(6),
            "finish took {:?} for a deadline of one second",
            started.elapsed()
        );
    }

    /// Review r7, finding 6: dropping a session killed only the program itself, so a shell
    /// that ignores its terminal's hang-up left what it had started running.
    #[test]
    fn r7_6_dropping_a_session_ends_everything_the_program_started() {
        // A sleep no other test or program would ask for, so it can be found by its length.
        let length = 90_000 + std::process::id() % 9_000;
        let marker = format!("sleep {length}");
        let mut session = shell(&format!("trap '' HUP; sleep {length} & echo started; wait"));
        session
            .wait_for_text(Duration::from_secs(20), "started")
            .expect("the shell has started its sleep");
        assert!(
            running(&marker),
            "the sleep is running while the session is"
        );
        drop(session);
        let gone_by = Instant::now() + Duration::from_secs(5);
        while running(&marker) && Instant::now() < gone_by {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!running(&marker), "`{marker}` outlived its session");
    }

    /// Review r7, finding 7: the program started in whatever folder the test runner was in,
    /// so a test could depend on it.
    #[test]
    fn r7_7_the_program_starts_in_the_root_folder() {
        let mut session = shell("pwd; echo that-is-all; read line");
        let frame = session
            .wait_for_text(Duration::from_secs(20), "that-is-all")
            .expect("the folder is printed");
        assert_eq!(frame.text()[0].trim_end(), "/");
    }
}
