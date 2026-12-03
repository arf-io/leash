//! A program run in a pseudo-terminal, and its screen as a frame of cells.
//!
//! End-to-end tests drive the real `leash` the way an operator does: in a terminal of a given
//! size, by keys, reading what is on the screen. [`PtySession`] starts a program on a
//! pseudo-terminal, sends it bytes, and decodes what it writes with a terminal emulator into
//! the same [`Frame`] the golden-frame harness compares, so a screen seen through a real
//! terminal can be held against a golden.
//!
//! The child's environment is built from nothing: `PATH`, `HOME`, `LANG`, a `TERM` that
//! promises 256 colours and `COLORTERM=truecolor`, then whatever the test adds. Nothing of the
//! test runner's environment reaches the program, so a test cannot pass on one machine
//! because of what that machine happens to export.

use std::ffi::OsStr;
use std::fmt;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitStatus;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::cells::{Cell, Frame, Rgb};

/// What a cell shows when the program did not choose a colour: a terminal's own defaults.
/// A program under test should set every colour it relies on; these make an unset one
/// visible in a frame instead of arbitrary.
pub const DEFAULT_INK: u32 = 0xc0c0c0;
pub const DEFAULT_GROUND: u32 = 0x000000;

/// How many chunks of a program's output are held before the reader waits for them to be read.
const READ_AHEAD: usize = 64;

/// Why a session could not do what was asked.
#[derive(Debug)]
pub enum PtyError {
    /// The pseudo-terminal could not be made, sized or written to, or the program not started.
    Io {
        doing: &'static str,
        kind: io::ErrorKind,
    },
    /// A size no frame can have.
    Size { columns: u16, rows: u16 },
    /// The screen did not come to show what was waited for. `last` is the screen at the end.
    Timeout { waited: Duration, last: Box<Frame> },
    /// The program ended, or closed its terminal, before the screen showed what was waited for.
    Ended { last: Box<Frame> },
    /// The program was still running when it was expected to have ended.
    StillRunning { waited: Duration },
}

impl fmt::Display for PtyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PtyError::Io { doing, kind } => write!(f, "{doing} failed: {kind}"),
            PtyError::Size { columns, rows } => {
                write!(f, "no terminal is {columns} x {rows} cells here")
            }
            PtyError::Timeout { waited, last } => {
                write!(
                    f,
                    "after {} ms the screen still did not show what was waited for; it showed:",
                    waited.as_millis()
                )?;
                write_screen(f, last)
            }
            PtyError::Ended { last } => {
                write!(
                    f,
                    "the program ended before the screen showed what was waited for; it showed:"
                )?;
                write_screen(f, last)
            }
            PtyError::StillRunning { waited } => write!(
                f,
                "the program was still running after {} ms",
                waited.as_millis()
            ),
        }
    }
}

impl std::error::Error for PtyError {}

fn write_screen(f: &mut fmt::Formatter<'_>, frame: &Frame) -> fmt::Result {
    for row in frame.text() {
        write!(f, "\n  |{row}|")?;
    }
    Ok(())
}

fn io_error(doing: &'static str) -> impl Fn(pty_process::Error) -> PtyError {
    move |error| PtyError::Io {
        doing,
        kind: match error {
            pty_process::Error::Io(error) => error.kind(),
            _ => io::ErrorKind::Other,
        },
    }
}

/// A program running in a pseudo-terminal.
pub struct PtySession {
    pty: Arc<pty_process::blocking::Pty>,
    child: std::process::Child,
    output: Receiver<Vec<u8>>,
    screen: vt100::Parser,
    ended: bool,
    /// The program's process group: it is made a session leader, so the group's id is its own.
    group: rustix::process::Pid,
    /// Whether the group has been killed, and whether the program has been waited for.
    ended_group: bool,
    reaped: bool,
}

impl PtySession {
    /// Start `program` with `arguments` in a terminal of `size` (columns, rows). `environment`
    /// is added to the small fixed environment described at the top of this module.
    pub fn start<P, A, K, V>(
        program: P,
        arguments: &[A],
        environment: &[(K, V)],
        size: (u16, u16),
    ) -> Result<PtySession, PtyError>
    where
        P: AsRef<Path>,
        A: AsRef<OsStr>,
        K: AsRef<OsStr>,
        V: AsRef<OsStr>,
    {
        let (columns, rows) = size;
        if columns == 0
            || rows == 0
            || columns > crate::cells::MAX_SIDE
            || rows > crate::cells::MAX_SIDE
        {
            return Err(PtyError::Size { columns, rows });
        }
        let (pty, pts) =
            pty_process::blocking::open().map_err(io_error("opening a pseudo-terminal"))?;
        pty.resize(pty_process::Size::new(rows, columns))
            .map_err(io_error("sizing the pseudo-terminal"))?;
        let mut command = pty_process::blocking::Command::new(program.as_ref());
        // The program starts in the root folder, so no test passes because of where it was run.
        command = command.args(arguments).env_clear().current_dir("/");
        for (name, value) in [
            ("PATH", "/usr/bin:/bin"),
            ("HOME", "/"),
            ("LANG", "C.UTF-8"),
            ("TERM", "xterm-256color"),
            ("COLORTERM", "truecolor"),
        ] {
            command = command.env(name, value);
        }
        for (name, value) in environment {
            command = command.env(name, value);
        }
        let child = command
            .spawn(pts)
            .map_err(io_error("starting the program"))?;

        // The terminal is read on its own thread, so a wait can give up at its deadline.
        let pty = Arc::new(pty);
        let reader = Arc::clone(&pty);
        // The channel is bounded: a program that prints without end is held back by its own
        // terminal once this side stops reading, and memory does not grow with its output.
        let (send, output) = mpsc::sync_channel(READ_AHEAD);
        thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            // A read fails when the program has closed the terminal: that is the end.
            while let Ok(count) = (&*reader).read(&mut buffer) {
                if count == 0 || send.send(buffer[..count].to_vec()).is_err() {
                    break;
                }
            }
        });
        Ok(PtySession {
            pty,
            group: rustix::process::Pid::from_child(&child),
            child,
            output,
            screen: vt100::Parser::new(rows, columns, 0),
            ended: false,
            ended_group: false,
            reaped: false,
        })
    }

    /// Send bytes to the program as if typed: text, or a key's escape sequence.
    pub fn send(&mut self, bytes: &[u8]) -> Result<(), PtyError> {
        let mut writer = &*self.pty;
        writer
            .write_all(bytes)
            .and_then(|()| writer.flush())
            .map_err(|error| PtyError::Io {
                doing: "typing to the program",
                kind: error.kind(),
            })
    }

    /// Change the terminal's size. The program is told, as a window resize tells it.
    pub fn resize(&mut self, size: (u16, u16)) -> Result<(), PtyError> {
        let (columns, rows) = size;
        if columns == 0
            || rows == 0
            || columns > crate::cells::MAX_SIDE
            || rows > crate::cells::MAX_SIDE
        {
            return Err(PtyError::Size { columns, rows });
        }
        self.pty
            .resize(pty_process::Size::new(rows, columns))
            .map_err(io_error("sizing the pseudo-terminal"))?;
        self.screen.screen_mut().set_size(rows, columns);
        Ok(())
    }

    /// The screen as it stands, from what has been read so far.
    pub fn screen(&self) -> Frame {
        let screen = self.screen.screen();
        let (rows, columns) = screen.size();
        let mut cells = Vec::with_capacity(usize::from(rows) * usize::from(columns));
        for y in 0..rows {
            for x in 0..columns {
                let (mut glyph, mut ink, mut ground) = (' ', DEFAULT_INK, DEFAULT_GROUND);
                if let Some(cell) = screen.cell(y, x) {
                    let mut scalars = cell.contents().chars();
                    glyph = match (scalars.next(), scalars.next()) {
                        (None, _) => ' ',
                        (Some(only), None) if !only.is_control() => only,
                        // More than one scalar in a cell is written as U+FFFD, as in a dump.
                        _ => '\u{fffd}',
                    };
                    ink = colour(cell.fgcolor(), DEFAULT_INK);
                    ground = colour(cell.bgcolor(), DEFAULT_GROUND);
                    if cell.inverse() {
                        (ink, ground) = (ground, ink);
                    }
                }
                let (ink, ground) = (rgb(ink), rgb(ground));
                cells.push(Cell::new(glyph, ink, ground).unwrap_or_else(blank));
            }
        }
        Frame::from_cells(columns, rows, cells)
            .expect("a terminal's screen is a frame: its size was checked when it was set")
    }

    /// Read the program's output until the screen satisfies `shows`, and return that screen.
    /// Fails at the deadline, or when the program ends first, with the screen as it was.
    pub fn wait_for(
        &mut self,
        within: Duration,
        mut shows: impl FnMut(&Frame) -> bool,
    ) -> Result<Frame, PtyError> {
        let started = Instant::now();
        loop {
            let frame = self.screen();
            if shows(&frame) {
                return Ok(frame);
            }
            if self.ended {
                return Err(PtyError::Ended {
                    last: Box::new(frame),
                });
            }
            let left = within
                .checked_sub(started.elapsed())
                .ok_or_else(|| PtyError::Timeout {
                    waited: within,
                    last: Box::new(self.screen()),
                })?;
            match self.output.recv_timeout(left) {
                Ok(bytes) => self.screen.process(&bytes),
                Err(RecvTimeoutError::Timeout) => {
                    return Err(PtyError::Timeout {
                        waited: within,
                        last: Box::new(self.screen()),
                    })
                }
                Err(RecvTimeoutError::Disconnected) => self.ended = true,
            }
        }
    }

    /// Read until the screen has a row containing `text`.
    pub fn wait_for_text(&mut self, within: Duration, text: &str) -> Result<Frame, PtyError> {
        self.wait_for(within, |frame| {
            frame.text().iter().any(|row| row.contains(text))
        })
    }

    /// Wait for the program to end, reading what it still writes, and return how it ended
    /// with the last screen. A program that outlives the deadline is killed and reported,
    /// however much it is printing.
    pub fn finish(mut self, within: Duration) -> Result<(ExitStatus, Frame), PtyError> {
        let deadline = Instant::now() + within;
        loop {
            // Read what has arrived, but look at the clock while doing it: a program that
            // prints without end must not keep this loop from its deadline.
            while Instant::now() < deadline {
                match self.output.try_recv() {
                    Ok(bytes) => self.screen.process(&bytes),
                    Err(_) => break,
                }
            }
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    // The program has ended; take what its terminal still holds, for a moment
                    // and no longer, since something it started may still be writing.
                    let until = Instant::now() + Duration::from_millis(200);
                    while let Ok(bytes) = self
                        .output
                        .recv_timeout(until.saturating_duration_since(Instant::now()))
                    {
                        self.screen.process(&bytes);
                    }
                    self.reaped = true;
                    self.end_group();
                    return Ok((status, self.screen()));
                }
                Ok(None) if Instant::now() >= deadline => {
                    self.end_group();
                    return Err(PtyError::StillRunning { waited: within });
                }
                Ok(None) => thread::sleep(Duration::from_millis(5)),
                Err(error) => {
                    return Err(PtyError::Io {
                        doing: "waiting for the program",
                        kind: error.kind(),
                    })
                }
            }
        }
    }

    /// End everything the program started: it leads its own process group, and the whole
    /// group is killed, so a shell that ignores its terminal's hang-up and what it left in
    /// the background go with it.
    fn end_group(&mut self) {
        if !self.ended_group {
            self.ended_group = true;
            let _ = rustix::process::kill_process_group(self.group, rustix::process::Signal::KILL);
        }
        if !self.reaped {
            self.reaped = true;
            // A program that is ending waits for its terminal to take what it has written, and
            // the reader waits for room in the channel. So what it wrote is read, and thrown
            // away, until it has gone: waiting for it without reading would wait for ever.
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                while self.output.try_recv().is_ok() {}
                match self.child.try_wait() {
                    Ok(None) if Instant::now() < until => thread::sleep(Duration::from_millis(2)),
                    _ => break,
                }
            }
        }
    }
}

impl Drop for PtySession {
    /// A session that is dropped takes its program, and everything the program started, with
    /// it, so a failed test leaves nothing running.
    fn drop(&mut self) {
        self.end_group();
    }
}

/// A colour from 24 bits; anything above them is dropped.
fn rgb(value: u32) -> Rgb {
    Rgb::new(value & 0x00ff_ffff).expect("24 bits are a colour")
}

/// An empty cell.
fn blank() -> Cell {
    Cell::new(' ', rgb(DEFAULT_INK), rgb(DEFAULT_GROUND)).expect("a space is a glyph")
}

/// A terminal colour as `0xRRGGBB`: true colour as it is, an indexed colour from the xterm
/// palette of 256, the terminal's default as `default`.
fn colour(colour: vt100::Color, default: u32) -> u32 {
    match colour {
        vt100::Color::Default => default,
        vt100::Color::Rgb(red, green, blue) => {
            (u32::from(red) << 16) | (u32::from(green) << 8) | u32::from(blue)
        }
        vt100::Color::Idx(index) => indexed(index),
    }
}

/// The xterm palette: sixteen named colours, a 6 x 6 x 6 cube, then a ramp of greys.
pub fn indexed(index: u8) -> u32 {
    const NAMED: [u32; 16] = [
        0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xc0c0c0, 0x808080,
        0xff0000, 0x00ff00, 0xffff00, 0x0000ff, 0xff00ff, 0x00ffff, 0xffffff,
    ];
    let index = u32::from(index);
    match index {
        0..=15 => NAMED[index as usize],
        16..=231 => {
            let level = |step: u32| if step == 0 { 0 } else { 55 + 40 * step };
            let cube = index - 16;
            (level(cube / 36) << 16) | (level(cube / 6 % 6) << 8) | level(cube % 6)
        }
        _ => {
            let grey = 8 + 10 * (index - 232);
            (grey << 16) | (grey << 8) | grey
        }
    }
}
