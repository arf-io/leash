//! The golden-frame harness.
//!
//! A golden is one accepted frame of one screen: `(screen, sample-world state, size, scene
//! time, motion setting)`. It is kept beside the screen it belongs to, in the golden form of
//! [`crate::cells`]:
//!
//! ```text
//! screens/<place>/<name>.golden/<world>.<columns>x<rows>.t<milliseconds>.<motion>.frame
//! ```
//!
//! [`Goldens::check`] holds a rendered frame against its golden, cell for cell. When they
//! differ, or no golden has been accepted, the check fails and leaves evidence for a person:
//! both frames, a picture of each, and a picture of the new frame with the changed cells
//! boxed. [`Goldens::accept`] is the only thing that writes a golden, and accepting one is a
//! reviewed change.
//!
//! Nothing here prints or returns an absolute path. Every path in an error or a failure is
//! relative to the folder it was given, so a test log says nothing about the machine.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::cells::{compare, Difference, Frame, FrameError, MAX_SIDE};
use crate::picture;

/// The window sizes every delivered screen has goldens at.
pub const SIZES: [(u16, u16); 4] = [(84, 26), (124, 38), (160, 48), (200, 56)];

const GOLDEN_FOLDER: &str = ".golden";
const FRAME: &str = "frame";
const LONGEST_NAME: usize = 40;

/// The motion setting a frame was rendered under (SPEC 5.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Motion {
    Full,
    Reduced,
    Still,
}

impl Motion {
    pub const ALL: [Motion; 3] = [Motion::Full, Motion::Reduced, Motion::Still];

    pub fn name(self) -> &'static str {
        match self {
            Motion::Full => "full",
            Motion::Reduced => "reduced",
            Motion::Still => "still",
        }
    }

    pub fn from_name(name: &str) -> Option<Motion> {
        Motion::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// Which frame a golden is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GoldenKey {
    place: String,
    name: String,
    world: String,
    columns: u16,
    rows: u16,
    time_ms: u64,
    motion: Motion,
}

impl GoldenKey {
    /// A key. `place`, `name` and `world` are lowercase names of letters, digits and hyphens,
    /// because they become file names; the size must be one a frame can have.
    pub fn new(
        place: &str,
        name: &str,
        world: &str,
        size: (u16, u16),
        time_ms: u64,
        motion: Motion,
    ) -> Result<GoldenKey, GoldenError> {
        for (what, value) in [("place", place), ("screen name", name), ("world", world)] {
            if !is_name(value) {
                return Err(GoldenError::Name {
                    what,
                    value: value.chars().take(LONGEST_NAME + 1).collect(),
                });
            }
        }
        let fits = |side: u16| (1..=MAX_SIDE).contains(&side);
        if !fits(size.0) || !fits(size.1) {
            return Err(GoldenError::Size {
                columns: size.0.into(),
                rows: size.1.into(),
            });
        }
        Ok(GoldenKey {
            place: place.into(),
            name: name.into(),
            world: world.into(),
            columns: size.0,
            rows: size.1,
            time_ms,
            motion,
        })
    }

    pub fn place(&self) -> &str {
        &self.place
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn world(&self) -> &str {
        &self.world
    }

    pub fn size(&self) -> (u16, u16) {
        (self.columns, self.rows)
    }

    pub fn time_ms(&self) -> u64 {
        self.time_ms
    }

    pub fn motion(&self) -> Motion {
        self.motion
    }

    /// `<world>.<columns>x<rows>.t<milliseconds>.<motion>`: the file name without `.frame`.
    pub fn stem(&self) -> String {
        format!(
            "{}.{}x{}.t{}.{}",
            self.world,
            self.columns,
            self.rows,
            self.time_ms,
            self.motion.name()
        )
    }

    /// Where the golden is kept, relative to the screens folder.
    pub fn relative_path(&self) -> PathBuf {
        self.folder().join(format!("{}.{FRAME}", self.stem()))
    }

    /// The key a path under the screens folder stands for. Refuses anything
    /// [`GoldenKey::relative_path`] would not have written.
    pub fn from_relative_path(path: &Path) -> Result<GoldenKey, GoldenError> {
        let stray = || GoldenError::Stray {
            at: path.to_path_buf(),
        };
        let parts: Vec<&str> = path
            .iter()
            .map(|part| part.to_str().ok_or_else(stray))
            .collect::<Result<_, _>>()?;
        let [place, folder, file] = parts.as_slice() else {
            return Err(stray());
        };
        let name = folder.strip_suffix(GOLDEN_FOLDER).ok_or_else(stray)?;
        let fields: Vec<&str> = file.split('.').collect();
        let [world, size, time, motion, FRAME] = fields.as_slice() else {
            return Err(stray());
        };
        let (columns, rows) = size.split_once('x').ok_or_else(stray)?;
        let key = GoldenKey::new(
            place,
            name,
            world,
            (
                plain_number(columns).ok_or_else(stray)?,
                plain_number(rows).ok_or_else(stray)?,
            ),
            time.strip_prefix('t')
                .and_then(plain_number)
                .ok_or_else(stray)?,
            Motion::from_name(motion).ok_or_else(stray)?,
        )
        .map_err(|_| stray())?;
        Ok(key)
    }

    fn folder(&self) -> PathBuf {
        Path::new(&self.place).join(format!("{}{GOLDEN_FOLDER}", self.name))
    }
}

impl fmt::Display for GoldenKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{} {}", self.place, self.name, self.stem())
    }
}

fn is_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= LONGEST_NAME
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !value.starts_with('-')
}

/// A decimal number spelled the one way `Display` spells it: digits only, no sign, no
/// leading zero. So one golden has one file name.
fn plain_number<T: std::str::FromStr + ToString>(text: &str) -> Option<T> {
    text.parse::<T>().ok().filter(|n| n.to_string() == text)
}

/// Why the harness itself could not do what was asked. Paths are relative.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoldenError {
    /// A name that cannot be a file name here.
    Name { what: &'static str, value: String },
    /// A size no frame can have.
    Size { columns: u32, rows: u32 },
    /// The frame offered is not the size its key says.
    WrongSize { key: (u16, u16), frame: (u16, u16) },
    /// The filesystem refused.
    Io {
        doing: &'static str,
        at: PathBuf,
        kind: io::ErrorKind,
    },
    /// A file in a golden folder that is not a golden.
    Stray { at: PathBuf },
}

impl fmt::Display for GoldenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GoldenError::Name { what, value } => write!(
                f,
                "the {what} `{value}` is refused: use 1 to {LONGEST_NAME} lowercase letters, digits and hyphens, not starting with a hyphen"
            ),
            GoldenError::Size { columns, rows } => write!(f, "no frame is {columns} x {rows} cells"),
            GoldenError::WrongSize { key, frame } => {
                write!(f, "the frame is {} x {} cells but its key says {} x {}", frame.0, frame.1, key.0, key.1)
            }
            GoldenError::Io { doing, at, kind } => write!(f, "{doing} {} failed: {kind}", at.display()),
            GoldenError::Stray { at } => write!(f, "{} is in a golden folder and is not a golden", at.display()),
        }
    }
}

impl std::error::Error for GoldenError {}

/// What accepting a frame did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accepted {
    /// There was no golden for this key; now there is.
    New,
    /// The golden was replaced.
    Changed,
    /// The frame equals the golden already accepted; nothing was written.
    Unchanged,
}

/// Why a check did not pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// No golden has been accepted for this key.
    NotAccepted,
    /// The golden on disk is not a frame.
    Unreadable(FrameError),
    /// The frame is not the golden.
    Differs(Difference),
    /// The harness could not do its work.
    Harness(GoldenError),
}

/// A check that did not pass, with the evidence it left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoldenFailure {
    pub key: GoldenKey,
    pub reason: Reason,
    /// The evidence files written, relative to the evidence folder.
    pub evidence: Vec<PathBuf>,
    /// Set when the evidence could not be written. The check has failed either way.
    pub evidence_lost: Option<GoldenError>,
}

impl fmt::Display for GoldenFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "golden {}: ", self.key)?;
        match &self.reason {
            Reason::NotAccepted => write!(f, "no golden has been accepted for this frame")?,
            Reason::Unreadable(error) => write!(f, "the accepted golden is not a frame ({error})")?,
            Reason::Differs(difference) => write!(f, "{difference}")?,
            Reason::Harness(error) => write!(f, "{error}")?,
        }
        if !self.evidence.is_empty() {
            write!(f, "\n  evidence, in the evidence folder:")?;
            for path in &self.evidence {
                write!(f, "\n    {}", path.display())?;
            }
        }
        if let Some(error) = &self.evidence_lost {
            write!(f, "\n  the evidence could not be written: {error}")?;
        }
        Ok(())
    }
}

impl std::error::Error for GoldenFailure {}

/// The goldens under one screens folder, and the folder failed checks leave evidence in.
#[derive(Clone, Debug)]
pub struct Goldens {
    screens: PathBuf,
    evidence: PathBuf,
}

impl Goldens {
    /// `screens` is the repository's `screens/` folder. `evidence` is a build folder, never
    /// inside the repository: it is written on every failed check.
    pub fn new(screens: impl Into<PathBuf>, evidence: impl Into<PathBuf>) -> Goldens {
        Goldens {
            screens: screens.into(),
            evidence: evidence.into(),
        }
    }

    /// Hold a rendered frame against its golden. Passing leaves no evidence behind, and
    /// clears what an earlier failure of the same key left.
    pub fn check(&self, key: &GoldenKey, actual: &Frame) -> Result<(), Box<GoldenFailure>> {
        let fail = |reason: Reason, expected: Option<&Frame>| {
            let (evidence, evidence_lost) = match self.write_evidence(key, expected, actual) {
                Ok(written) => (written, None),
                Err(error) => (Vec::new(), Some(error)),
            };
            Box::new(GoldenFailure {
                key: key.clone(),
                reason,
                evidence,
                evidence_lost,
            })
        };
        if (actual.columns(), actual.rows()) != key.size() {
            let error = GoldenError::WrongSize {
                key: key.size(),
                frame: (actual.columns(), actual.rows()),
            };
            return Err(fail(Reason::Harness(error), None));
        }
        let relative = key.relative_path();
        let text = match fs::read_to_string(self.screens.join(&relative)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(fail(Reason::NotAccepted, None))
            }
            Err(error) => {
                let error = GoldenError::Io {
                    doing: "reading",
                    at: relative,
                    kind: error.kind(),
                };
                return Err(fail(Reason::Harness(error), None));
            }
        };
        let expected = match Frame::from_golden(&text) {
            Ok(frame) => frame,
            Err(error) => return Err(fail(Reason::Unreadable(error), None)),
        };
        match compare(&expected, actual) {
            Some(difference) => Err(fail(Reason::Differs(difference), Some(&expected))),
            None => match self.clear_evidence(key) {
                Ok(()) => Ok(()),
                Err(error) => Err(Box::new(GoldenFailure {
                    key: key.clone(),
                    reason: Reason::Harness(error),
                    evidence: Vec::new(),
                    evidence_lost: None,
                })),
            },
        }
    }

    /// Make this frame the golden for its key. The only writer of goldens.
    pub fn accept(&self, key: &GoldenKey, actual: &Frame) -> Result<Accepted, GoldenError> {
        if (actual.columns(), actual.rows()) != key.size() {
            return Err(GoldenError::WrongSize {
                key: key.size(),
                frame: (actual.columns(), actual.rows()),
            });
        }
        let relative = key.relative_path();
        let path = self.screens.join(&relative);
        let golden = actual.to_golden();
        let outcome = match fs::read_to_string(&path) {
            Ok(existing) if existing == golden => return Ok(Accepted::Unchanged),
            Ok(_) => Accepted::Changed,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Accepted::New,
            // A golden that is not text is replaced like any other wrong golden.
            Err(error) if error.kind() == io::ErrorKind::InvalidData => Accepted::Changed,
            Err(error) => {
                return Err(GoldenError::Io {
                    doing: "reading",
                    at: relative,
                    kind: error.kind(),
                })
            }
        };
        write_whole(&self.screens, &relative, &golden)?;
        Ok(outcome)
    }

    /// Every golden accepted under the screens folder, in order. A file in a golden folder
    /// that is not a golden is refused, so nothing sits there unchecked.
    pub fn accepted(&self) -> Result<Vec<GoldenKey>, GoldenError> {
        let mut keys = Vec::new();
        for place in list(&self.screens, Path::new(""))? {
            if !self.screens.join(&place).is_dir() {
                continue;
            }
            for folder in list(&self.screens, &place)? {
                let is_golden_folder = folder.to_str().is_some_and(|f| f.ends_with(GOLDEN_FOLDER));
                if !is_golden_folder || !self.screens.join(&folder).is_dir() {
                    continue;
                }
                for file in list(&self.screens, &folder)? {
                    keys.push(GoldenKey::from_relative_path(&file)?);
                }
            }
        }
        keys.sort();
        Ok(keys)
    }

    /// The accepted goldens that a run did not check. A golden nothing checks is a claim
    /// nobody tests: a run of every screen should end with this empty.
    pub fn unchecked(&self, checked: &[GoldenKey]) -> Result<Vec<GoldenKey>, GoldenError> {
        Ok(self
            .accepted()?
            .into_iter()
            .filter(|key| !checked.contains(key))
            .collect())
    }

    fn evidence_files(key: &GoldenKey) -> [PathBuf; 5] {
        [
            "expected.frame",
            "expected.svg",
            "actual.frame",
            "actual.svg",
            "changed.svg",
        ]
        .map(|suffix| key.folder().join(format!("{}.{suffix}", key.stem())))
    }

    fn clear_evidence(&self, key: &GoldenKey) -> Result<(), GoldenError> {
        for relative in Self::evidence_files(key) {
            match fs::remove_file(self.evidence.join(&relative)) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(GoldenError::Io {
                        doing: "removing",
                        at: relative,
                        kind: error.kind(),
                    })
                }
            }
        }
        Ok(())
    }

    fn write_evidence(
        &self,
        key: &GoldenKey,
        expected: Option<&Frame>,
        actual: &Frame,
    ) -> Result<Vec<PathBuf>, GoldenError> {
        self.clear_evidence(key)?;
        let [expected_frame, expected_picture, actual_frame, actual_picture, changed_picture] =
            Self::evidence_files(key);
        let mut written = Vec::new();
        let mut write = |relative: PathBuf, text: String| -> Result<(), GoldenError> {
            write_whole(&self.evidence, &relative, &text)?;
            written.push(relative);
            Ok(())
        };
        if let Some(expected) = expected {
            write(expected_frame, expected.to_golden())?;
            write(expected_picture, picture::svg(expected))?;
        }
        write(actual_frame, actual.to_golden())?;
        write(actual_picture, picture::svg(actual))?;
        if let Some(Difference::Cells(cells)) =
            expected.and_then(|expected| compare(expected, actual))
        {
            let marked: Vec<(u16, u16)> = cells.iter().map(|d| (d.x, d.y)).collect();
            write(changed_picture, picture::svg_marked(actual, &marked))?;
        }
        Ok(written)
    }
}

/// The entries of a folder, as paths relative to `root`, in name order.
fn list(root: &Path, relative: &Path) -> Result<Vec<PathBuf>, GoldenError> {
    let failed = |error: io::Error| GoldenError::Io {
        doing: "listing",
        at: relative.to_path_buf(),
        kind: error.kind(),
    };
    let mut entries = Vec::new();
    for entry in fs::read_dir(root.join(relative)).map_err(failed)? {
        entries.push(relative.join(entry.map_err(failed)?.file_name()));
    }
    entries.sort();
    Ok(entries)
}

/// Write a whole file or none of it: to a neighbour first, then renamed into place.
fn write_whole(root: &Path, relative: &Path, text: &str) -> Result<(), GoldenError> {
    let failed = |doing: &'static str| {
        move |error: io::Error| GoldenError::Io {
            doing,
            at: relative.to_path_buf(),
            kind: error.kind(),
        }
    };
    let path = root.join(relative);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(failed("making the folder of"))?;
    }
    write_through(&path, |partial| fs::write(partial, text)).map_err(failed("writing"))
}

/// Write `path` by way of a neighbour: `write` fills the neighbour, which is then renamed
/// into place. Whatever fails, the neighbour is removed, and `path` is either what it was or
/// whole.
fn write_through(path: &Path, write: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    let mut partial = path.as_os_str().to_os_string();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    let done = write(&partial).and_then(|()| fs::rename(&partial, path));
    if done.is_err() {
        let _ = fs::remove_file(&partial);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> GoldenKey {
        GoldenKey::new("pack", "pack", "tidewatch", (160, 48), 4500, Motion::Full).unwrap()
    }

    /// A folder of this test's own under the system's temporary folder, removed when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let path =
                std::env::temp_dir().join(format!("leash-testkit-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Scratch(path)
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_str().unwrap().to_string())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_file_is_written_by_way_of_a_neighbour_and_only_then_put_in_place() {
        // Review r2, finding 6.
        let scratch = Scratch::new("through");
        let target = scratch.0.join("a.frame");
        fs::write(&target, "old").unwrap();
        let result = write_through(&target, |partial| {
            assert_eq!(partial, scratch.0.join("a.frame.partial"));
            fs::write(partial, "new")?;
            assert_eq!(
                fs::read_to_string(&target)?,
                "old",
                "the file itself is untouched while the new text is written"
            );
            Ok(())
        });
        assert!(result.is_ok());
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        assert_eq!(scratch.names(), ["a.frame"]);
    }

    #[test]
    fn a_write_that_fails_part_way_leaves_no_partial_file_and_the_old_file_whole() {
        // Review r2, finding 4: a full disk or a size limit stops the write after some bytes.
        let scratch = Scratch::new("partial");
        let target = scratch.0.join("a.frame");
        fs::write(&target, "old").unwrap();
        let result = write_through(&target, |partial| {
            fs::write(partial, "half of the new te")?;
            Err(io::Error::from(io::ErrorKind::StorageFull))
        });
        assert_eq!(
            result.map_err(|error| error.kind()),
            Err(io::ErrorKind::StorageFull)
        );
        assert_eq!(fs::read_to_string(&target).unwrap(), "old");
        assert_eq!(
            scratch.names(),
            ["a.frame"],
            "nothing is left for accepted() to trip over"
        );

        // The same when there was no file before, and when the neighbour cannot even be made.
        let fresh = scratch.0.join("b.frame");
        assert!(write_through(&fresh, |partial| fs::write(partial, "x")
            .and(Err(io::Error::from(io::ErrorKind::Other))))
        .is_err());
        assert!(write_through(&fresh, |_| Err(io::Error::from(
            io::ErrorKind::PermissionDenied
        )))
        .is_err());
        assert_eq!(scratch.names(), ["a.frame"]);
    }

    #[test]
    fn motion_names_round_trip_and_nothing_else_is_a_motion() {
        for motion in Motion::ALL {
            assert_eq!(Motion::from_name(motion.name()), Some(motion));
        }
        assert_eq!(Motion::ALL.map(Motion::name), ["full", "reduced", "still"]);
        assert_eq!(Motion::from_name("Full"), None);
        assert_eq!(Motion::from_name(""), None);
    }

    #[test]
    fn a_key_says_where_its_golden_is_kept() {
        let key = key();
        assert_eq!(key.stem(), "tidewatch.160x48.t4500.full");
        assert_eq!(
            key.relative_path(),
            Path::new("pack/pack.golden/tidewatch.160x48.t4500.full.frame")
        );
        assert_eq!(key.to_string(), "pack/pack tidewatch.160x48.t4500.full");
        assert_eq!(
            (key.place(), key.name(), key.world()),
            ("pack", "pack", "tidewatch")
        );
        assert_eq!(
            (key.size(), key.time_ms(), key.motion()),
            ((160, 48), 4500, Motion::Full)
        );
    }

    #[test]
    fn every_key_is_read_back_from_its_path() {
        for (place, name, world) in [
            ("pack", "pack", "tidewatch"),
            ("agent", "agent-2", "w0"),
            ("a", "b", "c-d"),
        ] {
            for size in SIZES.into_iter().chain([(1, 1), (1000, 1000)]) {
                for time_ms in [0, 900, 4500, u64::MAX] {
                    for motion in Motion::ALL {
                        let key =
                            GoldenKey::new(place, name, world, size, time_ms, motion).unwrap();
                        assert_eq!(GoldenKey::from_relative_path(&key.relative_path()), Ok(key));
                    }
                }
            }
        }
    }

    #[test]
    fn a_key_refuses_names_that_are_not_plain_and_sizes_no_frame_has() {
        let named = |place: &str, name: &str, world: &str| {
            GoldenKey::new(place, name, world, (80, 25), 0, Motion::Still)
        };
        for bad in [
            "",
            "Pack",
            "pa ck",
            "pa/ck",
            "..",
            "pack.golden",
            "-pack",
            "päck",
            &"a".repeat(41),
        ] {
            assert!(
                matches!(
                    named(bad, "pack", "w"),
                    Err(GoldenError::Name { what: "place", .. })
                ),
                "{bad:?}"
            );
            assert!(
                matches!(
                    named("pack", bad, "w"),
                    Err(GoldenError::Name {
                        what: "screen name",
                        ..
                    })
                ),
                "{bad:?}"
            );
            assert!(
                matches!(
                    named("pack", "pack", bad),
                    Err(GoldenError::Name { what: "world", .. })
                ),
                "{bad:?}"
            );
        }
        assert!(named(&"a".repeat(40), "pack", "w").is_ok());
        let sized = |size| GoldenKey::new("pack", "pack", "w", size, 0, Motion::Still);
        assert_eq!(
            sized((0, 25)),
            Err(GoldenError::Size {
                columns: 0,
                rows: 25
            })
        );
        assert_eq!(
            sized((80, 1001)),
            Err(GoldenError::Size {
                columns: 80,
                rows: 1001
            })
        );
    }

    #[test]
    fn a_path_that_relative_path_would_not_write_is_stray() {
        let good = "pack/pack.golden/tidewatch.160x48.t4500.full.frame";
        assert!(GoldenKey::from_relative_path(Path::new(good)).is_ok());
        for bad in [
            "pack.golden/tidewatch.160x48.t4500.full.frame",
            "screens/pack/pack.golden/tidewatch.160x48.t4500.full.frame",
            "pack/pack/tidewatch.160x48.t4500.full.frame",
            "pack/pack.golden/tidewatch-160x48.t4500.full.frame",
            "pack/pack.golden/160x48.t4500.full.frame",
            "pack/pack.golden/tidewatch.160x48.t4500.full",
            "pack/pack.golden/tidewatch.160x48.t4500.full.svg",
            "pack/pack.golden/tidewatch.160x48.t4500.full.frame.partial",
            "pack/pack.golden/tidewatch.160.t4500.full.frame",
            "pack/pack.golden/tidewatch.0160x48.t4500.full.frame",
            "pack/pack.golden/tidewatch.+160x48.t4500.full.frame",
            "pack/pack.golden/tidewatch.160x48.4500.full.frame",
            "pack/pack.golden/tidewatch.160x48.t04500.full.frame",
            "pack/pack.golden/tidewatch.160x48.t4500.fast.frame",
            "pack/pack.golden/tidewatch.0x48.t4500.full.frame",
            "pack/pack.golden/Tidewatch.160x48.t4500.full.frame",
            "pack/pack.golden/.DS_Store",
        ] {
            assert_eq!(
                GoldenKey::from_relative_path(Path::new(bad)),
                Err(GoldenError::Stray { at: bad.into() }),
                "{bad}"
            );
        }
    }

    #[test]
    fn errors_and_failures_read_plainly_and_name_no_absolute_path() {
        assert_eq!(
            GoldenError::Name { what: "place", value: "Pack".into() }.to_string(),
            "the place `Pack` is refused: use 1 to 40 lowercase letters, digits and hyphens, not starting with a hyphen"
        );
        assert_eq!(
            GoldenError::Size {
                columns: 0,
                rows: 25
            }
            .to_string(),
            "no frame is 0 x 25 cells"
        );
        assert_eq!(
            GoldenError::WrongSize {
                key: (160, 48),
                frame: (80, 25)
            }
            .to_string(),
            "the frame is 80 x 25 cells but its key says 160 x 48"
        );
        assert_eq!(
            GoldenError::Io {
                doing: "reading",
                at: "pack/x.frame".into(),
                kind: io::ErrorKind::PermissionDenied
            }
            .to_string(),
            "reading pack/x.frame failed: permission denied"
        );
        assert_eq!(
            GoldenError::Stray {
                at: "pack/pack.golden/notes".into()
            }
            .to_string(),
            "pack/pack.golden/notes is in a golden folder and is not a golden"
        );
        let failure = GoldenFailure {
            key: key(),
            reason: Reason::NotAccepted,
            evidence: vec!["pack/pack.golden/tidewatch.160x48.t4500.full.actual.frame".into()],
            evidence_lost: Some(GoldenError::Io {
                doing: "writing",
                at: "pack/x.svg".into(),
                kind: io::ErrorKind::StorageFull,
            }),
        };
        assert_eq!(
            failure.to_string(),
            "golden pack/pack tidewatch.160x48.t4500.full: no golden has been accepted for this frame\n  \
             evidence, in the evidence folder:\n    pack/pack.golden/tidewatch.160x48.t4500.full.actual.frame\n  \
             the evidence could not be written: writing pack/x.svg failed: no storage space"
        );
    }
}
