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
