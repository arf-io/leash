//! The golden-frame harness against a real filesystem, used as a test of a screen would use it.
//!
//! The first test is the harness's own meta-test: a frame that differs from its golden in one
//! cell must fail, and the failure must name the cell. A harness that passes a wrong frame
//! makes every golden worthless, so this is checked before any screen relies on it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use leash_testkit::cells::{Cell, CellDiff, Difference, Frame, FrameError, Rgb};
use leash_testkit::golden::{Accepted, GoldenError, GoldenKey, Goldens, Motion, Reason};

/// A fresh pair of folders under the build's own temporary folder, removed when dropped.
struct Desk {
    root: PathBuf,
    goldens: Goldens,
}

impl Desk {
    fn new() -> Desk {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "golden-harness-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("screens")).unwrap();
        let goldens = Goldens::new(root.join("screens"), root.join("evidence"));
        Desk { root, goldens }
    }

    fn golden_file(&self, key: &GoldenKey) -> PathBuf {
        self.root.join("screens").join(key.relative_path())
    }

    fn evidence(&self, relative: &Path) -> String {
        fs::read_to_string(self.root.join("evidence").join(relative)).unwrap()
    }

    /// Every file under the desk, relative to it, in order.
    fn files(&self) -> Vec<String> {
        fn walk(folder: &Path, root: &Path, found: &mut Vec<String>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, root, found);
                } else {
                    found.push(
                        path.strip_prefix(root)
                            .unwrap()
                            .to_str()
                            .unwrap()
                            .to_string(),
                    );
                }
            }
        }
        let mut found = Vec::new();
        walk(&self.root, &self.root, &mut found);
        found.sort();
        found
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn cell(glyph: char, ink: u32, ground: u32) -> Cell {
    Cell::new(glyph, Rgb::new(ink).unwrap(), Rgb::new(ground).unwrap()).unwrap()
}

/// A small screen: a frame of 20 × 4 with a line of text, a bar and a sparkline.
fn screen() -> Frame {
    let mut frame = Frame::filled(20, 4, cell(' ', 0xb4bfd6, 0x0a0d14)).unwrap();
    for (x, glyph) in "◆ rook  working".chars().enumerate() {
        frame
            .set(1 + x as u16, 1, cell(glyph, 0x7fe0c0, 0x0a0d14))
            .unwrap();
    }
    for (x, glyph) in "▁▂▄█⣀⣤⣶⣿".chars().enumerate() {
        frame
            .set(1 + x as u16, 2, cell(glyph, 0x68748f, 0x151a26))
            .unwrap();
    }
    frame
}

fn key() -> GoldenKey {
    GoldenKey::new("pack", "pack", "tidewatch", (20, 4), 4500, Motion::Full).unwrap()
}

const STEM: &str = "pack/pack.golden/tidewatch.20x4.t4500.full";

#[test]
fn a_frame_one_cell_from_its_golden_fails_and_the_failure_names_the_cell() {
    let desk = Desk::new();
    assert_eq!(desk.goldens.accept(&key(), &screen()), Ok(Accepted::New));
    assert_eq!(desk.goldens.check(&key(), &screen()), Ok(()));

    // One change at a time, each to one cell: its glyph, then its ink, then its ground.
    let was = screen().cell(3, 1).unwrap();
    for now in [
        Cell { glyph: 'R', ..was },
        Cell {
            ink: Rgb::new(0x7fe0c1).unwrap(),
            ..was
        },
        Cell {
            ground: Rgb::new(0x0a0d15).unwrap(),
            ..was
        },
    ] {
        let mut wrong = screen();
        wrong.set(3, 1, now).unwrap();
        let failure = desk
            .goldens
            .check(&key(), &wrong)
            .expect_err("a frame that is not its golden must not pass");
        assert_eq!(
            failure.reason,
            Reason::Differs(Difference::Cells(vec![CellDiff {
                x: 3,
                y: 1,
                expected: was,
                actual: now
            }]))
        );
        let report = failure.to_string();
        assert!(
            report.starts_with("golden pack/pack tidewatch.20x4.t4500.full: 1 cells differ"),
            "{report}"
        );
        assert!(
            report.contains("cell 3,1: expected 'r' 7fe0c0 on 0a0d14, got "),
            "{report}"
        );

        // The evidence: both frames, a picture of each, and the new frame with the cell boxed.
        let names: Vec<String> = failure
            .evidence
            .iter()
            .map(|p| p.to_str().unwrap().to_string())
            .collect();
        assert_eq!(
            names,
            [
                "expected.frame",
                "expected.svg",
                "actual.frame",
                "actual.svg",
                "changed.svg"
            ]
            .map(|suffix| format!("{STEM}.{suffix}"))
        );
        assert_eq!(failure.evidence_lost, None);
        assert_eq!(
            Frame::from_golden(&desk.evidence(&failure.evidence[0])),
            Ok(screen())
        );
        assert_eq!(
            Frame::from_golden(&desk.evidence(&failure.evidence[2])),
            Ok(wrong)
        );
        assert!(desk.evidence(&failure.evidence[1]).starts_with("<svg "));
        let changed = desk.evidence(&failure.evidence[4]);
        assert_eq!(changed.matches("stroke=").count(), 1);
        assert!(
            changed.contains("<rect x=\"24\" y=\"16\" width=\"8\" height=\"16\" fill=\"none\""),
            "the box is on cell 3,1"
        );
        assert!(
            !report.contains(desk.root.to_str().unwrap()),
            "a failure names no absolute path:\n{report}"
        );
    }

    // A check never changes a golden, and a pass clears the evidence of the failure before it.
    assert_eq!(
        Frame::from_golden(&fs::read_to_string(desk.golden_file(&key())).unwrap()),
        Ok(screen())
    );
    assert_eq!(desk.goldens.check(&key(), &screen()), Ok(()));
    assert_eq!(desk.files(), [format!("screens/{STEM}.frame")]);
}

#[test]
fn a_frame_with_no_accepted_golden_fails_and_leaves_itself_to_be_looked_at() {
    let desk = Desk::new();
    let failure = desk.goldens.check(&key(), &screen()).unwrap_err();
    assert_eq!(failure.reason, Reason::NotAccepted);
    assert_eq!(
        desk.files(),
        [
            format!("evidence/{STEM}.actual.frame"),
            format!("evidence/{STEM}.actual.svg")
        ]
    );
    assert!(failure
        .to_string()
        .contains("no golden has been accepted for this frame"));
}

#[test]
fn accepting_says_whether_the_golden_is_new_changed_or_the_same() {
    let desk = Desk::new();
    assert_eq!(desk.goldens.accept(&key(), &screen()), Ok(Accepted::New));
    let written = fs::metadata(desk.golden_file(&key()))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(
        desk.goldens.accept(&key(), &screen()),
        Ok(Accepted::Unchanged)
    );
    assert_eq!(
        fs::metadata(desk.golden_file(&key()))
            .unwrap()
            .modified()
            .unwrap(),
        written,
        "an unchanged golden is not rewritten"
    );

    let mut other = screen();
    other.set(0, 0, cell('x', 1, 2)).unwrap();
    assert_eq!(desk.goldens.accept(&key(), &other), Ok(Accepted::Changed));
    assert_eq!(desk.goldens.check(&key(), &other), Ok(()));
    assert!(desk.goldens.check(&key(), &screen()).is_err());
    assert_eq!(
        desk.files()
            .iter()
            .filter(|f| f.starts_with("screens/"))
            .count(),
        1,
        "accepting leaves one file and no partial one"
    );
}

#[test]
fn a_frame_of_the_wrong_size_for_its_key_is_neither_checked_nor_accepted() {
    let desk = Desk::new();
    let small = Frame::filled(10, 4, cell(' ', 0, 0)).unwrap();
    assert_eq!(
        desk.goldens.accept(&key(), &small),
        Err(GoldenError::WrongSize {
            key: (20, 4),
            frame: (10, 4)
        })
    );
    assert!(desk.files().is_empty(), "nothing was accepted");
    desk.goldens.accept(&key(), &screen()).unwrap();
    let failure = desk.goldens.check(&key(), &small).unwrap_err();
    assert_eq!(
        failure.reason,
        Reason::Harness(GoldenError::WrongSize {
            key: (20, 4),
            frame: (10, 4)
        })
    );
}

#[test]
fn a_golden_that_is_not_a_frame_fails_the_check_and_can_be_accepted_over() {
    let desk = Desk::new();
    desk.goldens.accept(&key(), &screen()).unwrap();
    let path = desk.golden_file(&key());

    // Edited by hand into something of another size: the text still parses, the frame differs.
    let narrower = Frame::filled(19, 4, cell(' ', 0, 0)).unwrap();
    fs::write(&path, narrower.to_golden()).unwrap();
    let failure = desk.goldens.check(&key(), &screen()).unwrap_err();
    assert_eq!(
        failure.reason,
        Reason::Differs(Difference::Size {
            expected: (19, 4),
            actual: (20, 4)
        })
    );
    assert_eq!(
        failure.evidence.len(),
        4,
        "frames of two sizes have no picture of changed cells"
    );

    // Cut short: not a frame at all.
    let whole = screen().to_golden();
    fs::write(&path, &whole[..whole.len() / 2]).unwrap();
    let failure = desk.goldens.check(&key(), &screen()).unwrap_err();
    assert!(
        matches!(
            failure.reason,
            Reason::Unreadable(FrameError::Short { .. } | FrameError::Line { .. })
        ),
        "{:?}",
        failure.reason
    );
    assert!(failure
        .to_string()
        .contains("the accepted golden is not a frame"));

    // Not even text.
    fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
    let failure = desk.goldens.check(&key(), &screen()).unwrap_err();
    assert!(
        matches!(
            failure.reason,
            Reason::Harness(GoldenError::Io {
                doing: "reading",
                ..
            })
        ),
        "{:?}",
        failure.reason
    );

    assert_eq!(
        desk.goldens.accept(&key(), &screen()),
        Ok(Accepted::Changed)
    );
    assert_eq!(desk.goldens.check(&key(), &screen()), Ok(()));
}

#[test]
fn accepted_lists_every_golden_in_order_and_unchecked_finds_the_ones_a_run_missed() {
    let desk = Desk::new();
    assert_eq!(desk.goldens.accepted(), Ok(vec![]));
    let pack_full = key();
    let pack_still =
        GoldenKey::new("pack", "pack", "tidewatch", (20, 4), 4500, Motion::Still).unwrap();
    let agent = GoldenKey::new("agent", "agent", "tidewatch", (20, 4), 0, Motion::Full).unwrap();
    for key in [&pack_still, &agent, &pack_full] {
        desk.goldens.accept(key, &screen()).unwrap();
    }
    // The scene document and the binding map sit beside the golden folder and are not goldens.
    fs::write(desk.root.join("screens/pack/pack.scene.json"), "{}").unwrap();
    fs::write(desk.root.join("screens/README.md"), "screens").unwrap();

    assert_eq!(
        desk.goldens.accepted(),
        Ok(vec![agent.clone(), pack_full.clone(), pack_still.clone()])
    );
    assert_eq!(
        desk.goldens.unchecked(&[pack_full.clone(), agent.clone()]),
        Ok(vec![pack_still.clone()])
    );
    assert_eq!(
        desk.goldens.unchecked(&[pack_full, agent, pack_still]),
        Ok(vec![])
    );
}

#[test]
fn a_file_in_a_golden_folder_that_is_not_a_golden_is_refused() {
    let desk = Desk::new();
    desk.goldens.accept(&key(), &screen()).unwrap();
    fs::write(
        desk.root.join("screens/pack/pack.golden/notes.txt"),
        "remember to look",
    )
    .unwrap();
    assert_eq!(
        desk.goldens.accepted(),
        Err(GoldenError::Stray {
            at: "pack/pack.golden/notes.txt".into()
        })
    );
    assert_eq!(
        desk.goldens.unchecked(&[]),
        Err(GoldenError::Stray {
            at: "pack/pack.golden/notes.txt".into()
        })
    );
}

#[test]
fn a_screens_folder_that_is_not_there_is_an_error_not_an_empty_list() {
    let desk = Desk::new();
    let nowhere = Goldens::new(desk.root.join("no-such-folder"), desk.root.join("evidence"));
    assert_eq!(
        nowhere.accepted(),
        Err(GoldenError::Io {
            doing: "listing",
            at: "".into(),
            kind: std::io::ErrorKind::NotFound
        })
    );
}

#[test]
fn evidence_that_cannot_be_written_does_not_hide_the_failure() {
    let desk = Desk::new();
    desk.goldens.accept(&key(), &screen()).unwrap();
    // The evidence folder's place is taken by a file, so nothing can be written under it.
    fs::write(desk.root.join("evidence"), "in the way").unwrap();
    let mut wrong = screen();
    wrong.set(0, 0, cell('x', 1, 2)).unwrap();
    let failure = desk.goldens.check(&key(), &wrong).unwrap_err();
    assert!(matches!(
        failure.reason,
        Reason::Differs(Difference::Cells(_))
    ));
    assert!(failure.evidence.is_empty());
    assert!(failure.evidence_lost.is_some());
    assert!(
        failure
            .to_string()
            .contains("the evidence could not be written"),
        "{failure}"
    );
}
