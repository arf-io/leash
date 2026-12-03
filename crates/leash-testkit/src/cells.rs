//! A rendered frame as a grid of cells, and how two frames are compared.
//!
//! Golden-frame tests compare cells, never pictures: a cell is one glyph, its ink and its
//! ground. A frame has two text forms.
//!
//! **The dump** is what the Nocturne scene runner writes with `--dump`: one cell a line,
//! `x y scalar fg bg`, every number in decimal, colours as `0xRRGGBB`. Leash reads it so a
//! frame of its own can be held against a reference frame, and writes it for SDK tools.
//! The runner writes a grapheme of more than one scalar as U+FFFD; so does Leash, so that the
//! two stay comparable.
//!
//! **The golden form** is what is kept in the repository. It holds the same cells and nothing
//! else, laid out so that a change reads well in review: the text of the screen as rows of
//! glyphs, then the ink and the ground of each row as runs.
//!
//! ```text
//! leash-frame 1
//! size 12 2
//! text
//! |◆ rook      |
//! |  working   |
//! ink
//! 0: 2x7fe0c0 10xeef2fb
//! 1: 12x68748f
//! ground
//! 0: 12x0a0d14
//! 1: 12x0a0d14
//! ```

use std::fmt;

/// The widest and tallest frame this crate will hold. Far above any window (INV-22 ends at
/// 240 × 70), and low enough that a corrupt size cannot ask for gigabytes.
pub const MAX_SIDE: u16 = 1000;

const HEADER: &str = "leash-frame 1";

/// A colour as `0xRRGGBB`. A frame has no transparency left in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Rgb(u32);

impl Rgb {
    /// A colour from `0xRRGGBB`. Refuses a value with anything above the low 24 bits.
    pub fn new(value: u32) -> Option<Rgb> {
        (value <= 0x00ff_ffff).then_some(Rgb(value))
    }

    /// The colour as `0xRRGGBB`.
    pub fn value(self) -> u32 {
        self.0
    }

    /// The colour as six lowercase hex digits, without a `#`.
    pub fn hex(self) -> String {
        format!("{:06x}", self.0)
    }
}

/// One cell: a glyph, the colour it is drawn in and the colour behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    glyph: char,
    ink: Rgb,
    ground: Rgb,
}

impl Cell {
    /// A cell. Refuses a control character as the glyph: a frame holds what is drawn, and an
    /// empty cell is a space. This is the only way to make a cell, so no frame holds one
    /// that its golden form could not carry.
    pub fn new(glyph: char, ink: Rgb, ground: Rgb) -> Option<Cell> {
        (!glyph.is_control()).then_some(Cell { glyph, ink, ground })
    }

    pub fn glyph(&self) -> char {
        self.glyph
    }

    pub fn ink(&self) -> Rgb {
        self.ink
    }

    pub fn ground(&self) -> Rgb {
        self.ground
    }

    /// This cell with another glyph, or `None` for a control character.
    pub fn with_glyph(self, glyph: char) -> Option<Cell> {
        Cell::new(glyph, self.ink, self.ground)
    }

    /// This cell in another ink.
    pub fn with_ink(self, ink: Rgb) -> Cell {
        Cell { ink, ..self }
    }

    /// This cell on another ground.
    pub fn with_ground(self, ground: Rgb) -> Cell {
        Cell { ground, ..self }
    }
}

/// Why a frame could not be made or read. Every variant that comes from text names the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// A side is zero or greater than [`MAX_SIDE`].
    Size { columns: u32, rows: u32 },
    /// A point outside the frame.
    Outside {
        x: u32,
        y: u32,
        columns: u16,
        rows: u16,
    },
    /// A line that is not what its place in the text requires.
    Line { line: usize, why: String },
    /// A dump that names one cell twice.
    Twice { line: usize, x: u32, y: u32 },
    /// A dump that leaves cells out.
    Missing {
        count: usize,
        first_x: u16,
        first_y: u16,
    },
    /// The text ended before the frame was complete.
    Short { expected: &'static str },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FrameError::Size { columns, rows } => {
                write!(
                    f,
                    "a frame of {columns} x {rows} cells is refused: each side is 1 to {MAX_SIDE}"
                )
            }
            FrameError::Outside {
                x,
                y,
                columns,
                rows,
            } => {
                write!(f, "cell {x},{y} is outside a frame of {columns} x {rows}")
            }
            FrameError::Line { line, why } => write!(f, "line {line}: {why}"),
            FrameError::Twice { line, x, y } => {
                write!(f, "line {line}: cell {x},{y} is given twice")
            }
            FrameError::Missing {
                count,
                first_x,
                first_y,
            } => {
                write!(
                    f,
                    "{count} cells are missing; the first is {first_x},{first_y}"
                )
            }
            FrameError::Short { expected } => write!(f, "the text ends where {expected} should be"),
        }
    }
}

impl std::error::Error for FrameError {}

/// A frame: `columns` × `rows` cells, row by row from the top left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    columns: u16,
    rows: u16,
    cells: Vec<Cell>,
}

impl Frame {
    /// A frame with every cell equal to `fill`.
    pub fn filled(columns: u16, rows: u16, fill: Cell) -> Result<Frame, FrameError> {
        check_size(u32::from(columns), u32::from(rows))?;
        Ok(Frame {
            columns,
            rows,
            cells: vec![fill; usize::from(columns) * usize::from(rows)],
        })
    }

    /// A frame from its cells in row order. Refuses a count that is not `columns * rows`.
    pub fn from_cells(columns: u16, rows: u16, cells: Vec<Cell>) -> Result<Frame, FrameError> {
        check_size(u32::from(columns), u32::from(rows))?;
        let wanted = usize::from(columns) * usize::from(rows);
        if cells.len() != wanted {
            return Err(FrameError::Line {
                line: 0,
                why: format!(
                    "{} cells were given for a frame of {columns} x {rows}, which has {wanted}",
                    cells.len()
                ),
            });
        }
        Ok(Frame {
            columns,
            rows,
            cells,
        })
    }

    pub fn columns(&self) -> u16 {
        self.columns
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    /// The cell at a point, or `None` outside the frame.
    pub fn cell(&self, x: u16, y: u16) -> Option<Cell> {
        (x < self.columns && y < self.rows).then(|| self.cells[self.index(x, y)])
    }

    /// Replace the cell at a point.
    pub fn set(&mut self, x: u16, y: u16, cell: Cell) -> Result<(), FrameError> {
        if x >= self.columns || y >= self.rows {
            return Err(FrameError::Outside {
                x: x.into(),
                y: y.into(),
                columns: self.columns,
                rows: self.rows,
            });
        }
        let index = self.index(x, y);
        self.cells[index] = cell;
        Ok(())
    }

    /// One row of cells, or `None` below the frame.
    pub fn row(&self, y: u16) -> Option<&[Cell]> {
        (y < self.rows).then(|| {
            let start = usize::from(y) * usize::from(self.columns);
            &self.cells[start..start + usize::from(self.columns)]
        })
    }

    /// The glyphs of the frame as one string a row, for assertions on what a screen says.
    pub fn text(&self) -> Vec<String> {
        (0..self.rows)
            .map(|y| self.row_cells(y).iter().map(|c| c.glyph).collect())
            .collect()
    }

    fn index(&self, x: u16, y: u16) -> usize {
        usize::from(y) * usize::from(self.columns) + usize::from(x)
    }

    fn row_cells(&self, y: u16) -> &[Cell] {
        let start = usize::from(y) * usize::from(self.columns);
        &self.cells[start..start + usize::from(self.columns)]
    }

    // ---- the dump: `x y scalar fg bg` -------------------------------------------------

    /// Read a dump. Its size is the extent of the cells it names; every cell inside that
    /// extent must be given exactly once.
    pub fn from_dump(text: &str) -> Result<Frame, FrameError> {
        let mut seen: Vec<(u32, u32, Cell, usize)> = Vec::new();
        let (mut columns, mut rows) = (0u32, 0u32);
        for (index, line) in text.lines().enumerate() {
            let line_no = index + 1;
            if line.trim().is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() != 5 {
                return Err(bad(
                    line_no,
                    format!(
                        "a dump line is `x y scalar fg bg`; this one has {} fields",
                        fields.len()
                    ),
                ));
            }
            let number = |i: usize, what: &str| -> Result<u32, FrameError> {
                fields[i].parse::<u32>().map_err(|_| {
                    bad(
                        line_no,
                        format!("{what} `{}` is not a decimal number", fields[i]),
                    )
                })
            };
            let (x, y) = (number(0, "x")?, number(1, "y")?);
            if x >= u32::from(MAX_SIDE) || y >= u32::from(MAX_SIDE) {
                return Err(FrameError::Size {
                    columns: x.saturating_add(1),
                    rows: y.saturating_add(1),
                });
            }
            let scalar = number(2, "scalar")?;
            let glyph = char::from_u32(scalar)
                .ok_or_else(|| bad(line_no, format!("{scalar} is not a Unicode scalar")))?;
            let colour = |i: usize, what: &str| -> Result<Rgb, FrameError> {
                let value = number(i, what)?;
                Rgb::new(value)
                    .ok_or_else(|| bad(line_no, format!("{what} {value} is not a 24-bit colour")))
            };
            let cell = Cell::new(glyph, colour(3, "fg")?, colour(4, "bg")?).ok_or_else(|| {
                bad(
                    line_no,
                    format!("scalar {scalar} is a control character, which no cell holds"),
                )
            })?;
            columns = columns.max(x + 1);
            rows = rows.max(y + 1);
            seen.push((x, y, cell, line_no));
        }
        if seen.is_empty() {
            return Err(FrameError::Short {
                expected: "the first cell",
            });
        }
        check_size(columns, rows)?;
        let (columns, rows) = (columns as u16, rows as u16);
        let mut cells: Vec<Option<Cell>> = vec![None; usize::from(columns) * usize::from(rows)];
        for (x, y, cell, line) in seen {
            let slot = &mut cells[y as usize * usize::from(columns) + x as usize];
            if slot.is_some() {
                return Err(FrameError::Twice { line, x, y });
            }
            *slot = Some(cell);
        }
        let missing = cells.iter().filter(|c| c.is_none()).count();
        if missing > 0 {
            let first = cells.iter().position(|c| c.is_none()).unwrap_or(0);
            return Err(FrameError::Missing {
                count: missing,
                first_x: (first % usize::from(columns)) as u16,
                first_y: (first / usize::from(columns)) as u16,
            });
        }
        Ok(Frame {
            columns,
            rows,
            cells: cells.into_iter().flatten().collect(),
        })
    }

    /// Write the dump, in the order and spelling the Nocturne scene runner uses.
    pub fn to_dump(&self) -> String {
        let mut out = String::with_capacity(self.cells.len() * 28);
        for y in 0..self.rows {
            for (x, cell) in self.row_cells(y).iter().enumerate() {
                out.push_str(&format!(
                    "{x}\t{y}\t{}\t{}\t{}\n",
                    cell.glyph as u32,
                    cell.ink.value(),
                    cell.ground.value()
                ));
            }
        }
        out
    }

    // ---- the golden form ----------------------------------------------------------------

    /// Write the golden form. The same frame always gives the same bytes.
    pub fn to_golden(&self) -> String {
        let mut out = format!("{HEADER}\nsize {} {}\ntext\n", self.columns, self.rows);
        for y in 0..self.rows {
            out.push('|');
            out.extend(self.row_cells(y).iter().map(|c| c.glyph));
            out.push_str("|\n");
        }
        for (title, pick) in [
            ("ink", (|c: &Cell| c.ink) as fn(&Cell) -> Rgb),
            ("ground", |c: &Cell| c.ground),
        ] {
            out.push_str(title);
            out.push('\n');
            for y in 0..self.rows {
                out.push_str(&format!("{y}:"));
                let row = self.row_cells(y);
                let mut start = 0;
                while start < row.len() {
                    let colour = pick(&row[start]);
                    let run = row[start..]
                        .iter()
                        .take_while(|c| pick(c) == colour)
                        .count();
                    out.push_str(&format!(" {run}x{}", colour.hex()));
                    start += run;
                }
                out.push('\n');
            }
        }
        out
    }

    /// Read the golden form. Strict: anything that [`Frame::to_golden`] would not write is
    /// refused with its line, so a golden edited by hand into nonsense cannot pass as a frame.
    pub fn from_golden(text: &str) -> Result<Frame, FrameError> {
        let mut lines = text.lines().enumerate().map(|(i, l)| (i + 1, l));
        let mut next = |expected: &'static str| lines.next().ok_or(FrameError::Short { expected });

        let (line_no, header) = next("the header")?;
        if header != HEADER {
            return Err(bad(line_no, format!("the first line must be `{HEADER}`")));
        }
        let (line_no, size) = next("the size")?;
        let parts: Vec<&str> = size.split(' ').collect();
        let (columns, rows) = match parts.as_slice() {
            ["size", c, r] => match (c.parse::<u32>(), r.parse::<u32>()) {
                (Ok(c), Ok(r)) => (c, r),
                _ => return Err(bad(line_no, "the size is `size COLUMNS ROWS`".into())),
            },
            _ => return Err(bad(line_no, "the size is `size COLUMNS ROWS`".into())),
        };
        check_size(columns, rows)?;
        let (columns, rows) = (columns as u16, rows as u16);

        let (line_no, title) = next("`text`")?;
        if title != "text" {
            return Err(bad(line_no, "expected `text`".into()));
        }
        let mut glyphs: Vec<char> = Vec::with_capacity(usize::from(columns) * usize::from(rows));
        for _ in 0..rows {
            let (line_no, row) = next("a row of text")?;
            let inner = row
                .strip_prefix('|')
                .and_then(|r| r.strip_suffix('|'))
                .ok_or_else(|| bad(line_no, "a row of text begins and ends with `|`".into()))?;
            let before = glyphs.len();
            glyphs.extend(inner.chars());
            let count = glyphs.len() - before;
            if count != usize::from(columns) {
                return Err(bad(
                    line_no,
                    format!("the row has {count} glyphs; the frame is {columns} wide"),
                ));
            }
            if let Some(control) = inner.chars().find(|c| c.is_control()) {
                return Err(bad(
                    line_no,
                    format!(
                        "U+{:04X} is a control character, which no cell holds",
                        control as u32
                    ),
                ));
            }
        }

        let mut read_colours = |title: &'static str| -> Result<Vec<Rgb>, FrameError> {
            let (line_no, found) = next(title)?;
            if found != title {
                return Err(bad(line_no, format!("expected `{title}`")));
            }
            let mut colours = Vec::with_capacity(usize::from(columns) * usize::from(rows));
            for y in 0..rows {
                let (line_no, row) = next("a row of runs")?;
                let runs = row.strip_prefix(&format!("{y}:")).ok_or_else(|| {
                    bad(
                        line_no,
                        format!("expected the runs of row {y}, beginning `{y}:`"),
                    )
                })?;
                let before = colours.len();
                let mut last: Option<Rgb> = None;
                for run in runs.split(' ').skip(1) {
                    let (count, hex) = run.split_once('x').ok_or_else(|| {
                        bad(line_no, format!("`{run}` is not a run, `COUNTxRRGGBB`"))
                    })?;
                    let count: usize =
                        count.parse().ok().filter(|&n| n > 0).ok_or_else(|| {
                            bad(line_no, format!("`{run}` has no count above zero"))
                        })?;
                    let well_formed = hex.len() == 6
                        && hex
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
                    let colour = u32::from_str_radix(hex, 16)
                        .ok()
                        .filter(|_| well_formed)
                        .and_then(Rgb::new)
                        .ok_or_else(|| {
                            bad(
                                line_no,
                                format!("`{hex}` is not a colour, six lowercase hex digits"),
                            )
                        })?;
                    if last == Some(colour) {
                        return Err(bad(
                            line_no,
                            format!("two runs of {hex} side by side should be one"),
                        ));
                    }
                    last = Some(colour);
                    if count > usize::from(columns) - (colours.len() - before) {
                        return Err(bad(
                            line_no,
                            format!("the runs cover more than the {columns} cells of the row"),
                        ));
                    }
                    colours.extend(std::iter::repeat_n(colour, count));
                }
                let covered = colours.len() - before;
                if covered != usize::from(columns) || !runs.starts_with(' ') {
                    return Err(bad(
                        line_no,
                        format!("the runs cover {covered} cells; the frame is {columns} wide"),
                    ));
                }
            }
            Ok(colours)
        };
        let ink = read_colours("ink")?;
        let ground = read_colours("ground")?;
        if let Some((line_no, _)) = lines.next() {
            return Err(bad(line_no, "nothing follows the ground".into()));
        }
        if !text.ends_with('\n') {
            return Err(FrameError::Short {
                expected: "the final newline",
            });
        }
        let cells = glyphs
            .into_iter()
            .zip(ink)
            .zip(ground)
            .map(|((glyph, ink), ground)| Cell { glyph, ink, ground })
            .collect();
        let frame = Frame {
            columns,
            rows,
            cells,
        };
        // One frame has one golden text. Whatever else reads as the same cells (other line
        // ends, a signed or padded number) is not what `to_golden` writes, and is refused,
        // so a golden in the repository is always exactly what accepting its frame writes.
        let written = frame.to_golden();
        if written != text {
            let line = written
                .split('\n')
                .zip(text.split('\n'))
                .position(|(ours, theirs)| ours != theirs)
                .map_or(0, |index| index + 1);
            return Err(bad(
                line,
                "this is not how the frame is written; a golden is exactly what accepting its frame writes".into(),
            ));
        }
        Ok(frame)
    }
}

fn check_size(columns: u32, rows: u32) -> Result<(), FrameError> {
    let fits = |side: u32| (1..=u32::from(MAX_SIDE)).contains(&side);
    if fits(columns) && fits(rows) {
        Ok(())
    } else {
        Err(FrameError::Size { columns, rows })
    }
}

fn bad(line: usize, why: String) -> FrameError {
    FrameError::Line { line, why }
}

// ---- comparison -------------------------------------------------------------------------

/// One cell that is not what was expected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellDiff {
    pub x: u16,
    pub y: u16,
    pub expected: Cell,
    pub actual: Cell,
}

/// How two frames differ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Difference {
    /// The frames are not the same size, so no cell can be compared.
    Size {
        expected: (u16, u16),
        actual: (u16, u16),
    },
    /// The cells that differ, in row order. Never empty.
    Cells(Vec<CellDiff>),
}

/// Compare two frames cell for cell. `None` means they are equal.
pub fn compare(expected: &Frame, actual: &Frame) -> Option<Difference> {
    if (expected.columns, expected.rows) != (actual.columns, actual.rows) {
        return Some(Difference::Size {
            expected: (expected.columns, expected.rows),
            actual: (actual.columns, actual.rows),
        });
    }
    let columns = usize::from(expected.columns);
    let cells: Vec<CellDiff> = expected
        .cells
        .iter()
        .zip(&actual.cells)
        .enumerate()
        .filter(|(_, (e, a))| e != a)
        .map(|(i, (e, a))| CellDiff {
            x: (i % columns) as u16,
            y: (i / columns) as u16,
            expected: *e,
            actual: *a,
        })
        .collect();
    (!cells.is_empty()).then_some(Difference::Cells(cells))
}

/// How many differing cells a report spells out before it only counts the rest.
const SPELLED_OUT: usize = 12;

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Difference::Size { expected, actual } => {
                write!(
                    f,
                    "the frame is {} x {} cells; {} x {} was expected",
                    actual.0, actual.1, expected.0, expected.1
                )
            }
            Difference::Cells(cells) => {
                let count = |pick: fn(&CellDiff) -> bool| cells.iter().filter(|d| pick(d)).count();
                let (x0, x1) = (
                    cells.iter().map(|d| d.x).min().unwrap_or(0),
                    cells.iter().map(|d| d.x).max().unwrap_or(0),
                );
                let (y0, y1) = (
                    cells.iter().map(|d| d.y).min().unwrap_or(0),
                    cells.iter().map(|d| d.y).max().unwrap_or(0),
                );
                write!(
                    f,
                    "{} cells differ (glyph {}, ink {}, ground {}), in columns {x0} to {x1}, rows {y0} to {y1}",
                    cells.len(),
                    count(|d| d.expected.glyph != d.actual.glyph),
                    count(|d| d.expected.ink != d.actual.ink),
                    count(|d| d.expected.ground != d.actual.ground),
                )?;
                for d in cells.iter().take(SPELLED_OUT) {
                    write!(
                        f,
                        "\n  cell {},{}: expected {:?} {} on {}, got {:?} {} on {}",
                        d.x,
                        d.y,
                        d.expected.glyph,
                        d.expected.ink.hex(),
                        d.expected.ground.hex(),
                        d.actual.glyph,
                        d.actual.ink.hex(),
                        d.actual.ground.hex()
                    )?;
                }
                if cells.len() > SPELLED_OUT {
                    write!(f, "\n  and {} more", cells.len() - SPELLED_OUT)?;
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// A small deterministic generator, so tests over many frames need no dependency and give
    /// the same frames on every machine.
    pub struct Dice(u64);

    impl Dice {
        pub fn new(seed: u64) -> Dice {
            Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
        }

        pub fn roll(&mut self, below: u32) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            ((self.0 >> 32) as u32) % below
        }
    }

    /// Glyphs a Leash screen really uses, including ones outside the basic plane's first
    /// block, a space, and the bar that delimits a row in the golden form.
    pub const GLYPHS: [char; 16] = [
        ' ', ' ', 'a', 'Z', '|', '·', '◆', '±', '❯', '⇄', '⣿', '▄', '─', '╭', '✓', '\u{fffd}',
    ];
    const COLOURS: [u32; 5] = [0x0a0d14, 0xb4bfd6, 0x7fe0c0, 0xeef2fb, 0x000000];

    pub fn any_cell(dice: &mut Dice) -> Cell {
        Cell {
            glyph: GLYPHS[dice.roll(GLYPHS.len() as u32) as usize],
            ink: Rgb(COLOURS[dice.roll(5) as usize]),
            ground: Rgb(COLOURS[dice.roll(5) as usize]),
        }
    }

    /// A frame of 1 to 40 columns and 1 to 12 rows whose colours come in runs of uneven length.
    pub fn any_frame(dice: &mut Dice) -> Frame {
        let (columns, rows) = (1 + dice.roll(40) as u16, 1 + dice.roll(12) as u16);
        let mut cells = Vec::new();
        let mut current = any_cell(dice);
        for _ in 0..usize::from(columns) * usize::from(rows) {
            if dice.roll(4) == 0 {
                current = any_cell(dice);
            }
            cells.push(Cell {
                glyph: GLYPHS[dice.roll(GLYPHS.len() as u32) as usize],
                ..current
            });
        }
        Frame::from_cells(columns, rows, cells).expect("a frame within the limits")
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    fn cell(glyph: char, ink: u32, ground: u32) -> Cell {
        Cell::new(glyph, Rgb::new(ink).unwrap(), Rgb::new(ground).unwrap()).unwrap()
    }

    fn two_by_two() -> Frame {
        Frame::from_cells(
            2,
            2,
            vec![
                cell('a', 1, 2),
                cell('◆', 3, 2),
                cell(' ', 3, 2),
                cell('|', 3, 4),
            ],
        )
        .unwrap()
    }

    #[test]
    fn rgb_refuses_more_than_24_bits_and_prints_six_digits() {
        assert_eq!(Rgb::new(0x0100_0000), None);
        assert_eq!(Rgb::new(0x00ff_ffff).map(Rgb::value), Some(0x00ff_ffff));
        assert_eq!(Rgb::new(0x0a0d14).unwrap().hex(), "0a0d14");
    }

    #[test]
    fn a_cell_refuses_a_control_character() {
        let ink = Rgb::new(0).unwrap();
        assert_eq!(Cell::new('\n', ink, ink), None);
        assert_eq!(Cell::new('\u{7f}', ink, ink), None);
        assert!(Cell::new(' ', ink, ink).is_some());
    }

    #[test]
    fn a_cell_is_changed_only_into_another_cell() {
        let was = cell('a', 1, 2);
        assert_eq!(
            (was.glyph(), was.ink().value(), was.ground().value()),
            ('a', 1, 2)
        );
        assert_eq!(was.with_glyph('b'), Some(cell('b', 1, 2)));
        assert_eq!(was.with_glyph('\n'), None, "no way round Cell::new");
        assert_eq!(was.with_ink(Rgb::new(9).unwrap()), cell('a', 9, 2));
        assert_eq!(was.with_ground(Rgb::new(9).unwrap()), cell('a', 1, 9));
    }

    #[test]
    fn one_frame_has_one_golden_text() {
        // Review r2, finding 1: each of these reads as the same cells and is not what
        // to_golden writes.
        let frame = Frame::filled(12, 2, cell('a', 0xabcdef, 0x000001)).unwrap();
        let good = frame.to_golden();
        assert!(good.contains("0: 12xabcdef\n") && good.contains("size 12 2\n"));
        let line = |text: String| match Frame::from_golden(&text) {
            Err(FrameError::Line { line, .. }) => line,
            other => panic!("expected a refusal with its line, got {other:?}"),
        };
        assert_eq!(line(good.replace('\n', "\r\n")), 1, "CRLF line ends");
        assert_eq!(
            line(good.replacen("0: 12xabcdef", "0: +12xabcdef", 1)),
            7,
            "a signed count"
        );
        assert_eq!(
            line(good.replacen("0: 12xabcdef", "0: 012xabcdef", 1)),
            7,
            "a padded count"
        );
        assert_eq!(
            line(good.replacen("size 12 2", "size +12 02", 1)),
            2,
            "a signed and a padded size"
        );
        assert_eq!(
            line(good.replacen("1: 12xabcdef", "01: 12xabcdef", 1)),
            8,
            "a padded row number"
        );
        assert_eq!(Frame::from_golden(&good), Ok(frame));
    }

    #[test]
    fn a_run_longer_than_any_row_is_refused_without_arithmetic_on_it() {
        // Review r2, finding 2: this count once overflowed the sum it was checked with.
        let good = Frame::filled(12, 2, cell('a', 0xabcdef, 0x000001))
            .unwrap()
            .to_golden();
        let huge = good.replacen(
            "0: 12xabcdef",
            &format!("0: 1xabcdef {}x000000", usize::MAX),
            1,
        );
        assert!(matches!(
            Frame::from_golden(&huge),
            Err(FrameError::Line { line: 7, .. })
        ));
        let one_over = good.replacen("0: 12xabcdef", "0: 1xabcdef 12x000000", 1);
        assert!(matches!(
            Frame::from_golden(&one_over),
            Err(FrameError::Line { line: 7, .. })
        ));
    }

    #[test]
    fn a_dump_coordinate_at_the_top_of_its_range_is_refused_not_added_to() {
        // Review r2, finding 3.
        assert_eq!(
            Frame::from_dump("4294967295 0 97 1 1\n"),
            Err(FrameError::Size {
                columns: u32::MAX,
                rows: 1
            })
        );
        assert_eq!(
            Frame::from_dump("0 4294967295 97 1 1\n"),
            Err(FrameError::Size {
                columns: 1,
                rows: u32::MAX
            })
        );
    }

    #[test]
    fn a_frame_refuses_a_side_of_zero_or_beyond_the_limit() {
        let fill = cell(' ', 0, 0);
        assert_eq!(
            Frame::filled(0, 4, fill),
            Err(FrameError::Size {
                columns: 0,
                rows: 4
            })
        );
        assert_eq!(
            Frame::filled(4, MAX_SIDE + 1, fill),
            Err(FrameError::Size {
                columns: 4,
                rows: u32::from(MAX_SIDE) + 1
            })
        );
        assert!(Frame::filled(MAX_SIDE, 1, fill).is_ok());
        assert!(matches!(
            Frame::from_cells(2, 2, vec![fill; 3]),
            Err(FrameError::Line { .. })
        ));
    }

    #[test]
    fn cells_are_read_and_set_by_point_and_refused_outside() {
        let mut frame = two_by_two();
        assert_eq!((frame.columns(), frame.rows()), (2, 2));
        assert_eq!(frame.cell(1, 0), Some(cell('◆', 3, 2)));
        assert_eq!(frame.cell(2, 0), None);
        assert_eq!(frame.cell(0, 2), None);
        frame.set(0, 1, cell('x', 9, 9)).unwrap();
        assert_eq!(frame.cell(0, 1), Some(cell('x', 9, 9)));
        assert_eq!(
            frame.set(2, 1, cell('x', 9, 9)),
            Err(FrameError::Outside {
                x: 2,
                y: 1,
                columns: 2,
                rows: 2
            })
        );
        assert_eq!(frame.row(1).map(<[Cell]>::len), Some(2));
        assert_eq!(frame.row(2), None);
        assert_eq!(frame.text(), vec!["a◆".to_string(), "x|".to_string()]);
    }

    #[test]
    fn the_dump_is_the_scene_runners_format() {
        assert_eq!(
            two_by_two().to_dump(),
            "0\t0\t97\t1\t2\n1\t0\t9670\t3\t2\n0\t1\t32\t3\t2\n1\t1\t124\t3\t4\n"
        );
        // The runner separates with tabs; any run of blanks reads the same, in any cell order.
        let shuffled = "1 1 124 3 4\n0\t0\t97\t1\t2\n\n1  0  9670  3  2\n0 1 32 3 2\n";
        assert_eq!(Frame::from_dump(shuffled), Ok(two_by_two()));
    }

    #[test]
    fn a_dump_that_is_not_a_whole_frame_is_refused_with_its_line() {
        let refused = |text: &str| Frame::from_dump(text).unwrap_err();
        assert_eq!(
            refused(""),
            FrameError::Short {
                expected: "the first cell"
            }
        );
        assert!(matches!(
            refused("0 0 97 1\n"),
            FrameError::Line { line: 1, .. }
        ));
        assert!(matches!(
            refused("0 0 97 1 2 0\n"),
            FrameError::Line { line: 1, .. }
        ));
        assert!(matches!(
            refused("0 0 97 1 2\n0 x 97 1 2\n"),
            FrameError::Line { line: 2, .. }
        ));
        assert!(
            matches!(refused("0 0 55296 1 2\n"), FrameError::Line { line: 1, .. }),
            "a surrogate is no scalar"
        );
        assert!(
            matches!(refused("0 0 10 1 2\n"), FrameError::Line { line: 1, .. }),
            "a newline is no glyph"
        );
        assert!(
            matches!(
                refused("0 0 97 16777216 2\n"),
                FrameError::Line { line: 1, .. }
            ),
            "25 bits is no colour"
        );
        assert_eq!(
            refused("0 0 97 1 2\n0 0 98 1 2\n"),
            FrameError::Twice {
                line: 2,
                x: 0,
                y: 0
            }
        );
        assert_eq!(
            refused("0 0 97 1 2\n1 1 98 1 2\n"),
            FrameError::Missing {
                count: 2,
                first_x: 1,
                first_y: 0
            }
        );
        assert_eq!(
            refused("1000 0 97 1 2\n"),
            FrameError::Size {
                columns: 1001,
                rows: 1
            }
        );
    }

    #[test]
    fn the_golden_form_reads_as_the_screen() {
        let golden = two_by_two().to_golden();
        assert_eq!(golden, "leash-frame 1\nsize 2 2\ntext\n|a◆|\n| ||\nink\n0: 1x000001 1x000003\n1: 2x000003\nground\n0: 2x000002\n1: 1x000002 1x000004\n");
        assert_eq!(Frame::from_golden(&golden), Ok(two_by_two()));
    }

    #[test]
    fn every_frame_survives_both_forms() {
        let mut dice = Dice::new(20261203);
        for _ in 0..500 {
            let frame = any_frame(&mut dice);
            let golden = frame.to_golden();
            assert_eq!(
                Frame::from_golden(&golden).as_ref(),
                Ok(&frame),
                "golden form:\n{golden}"
            );
            assert_eq!(Frame::from_dump(&frame.to_dump()).as_ref(), Ok(&frame));
            assert_eq!(compare(&frame, &frame), None);
        }
    }

    #[test]
    fn a_golden_that_to_golden_would_not_write_is_refused_with_its_line() {
        let good = two_by_two().to_golden();
        let refused = |text: String| Frame::from_golden(&text).unwrap_err();
        let line = |text: String| match refused(text) {
            FrameError::Line { line, .. } => line,
            other => panic!("expected a line, got {other:?}"),
        };
        assert_eq!(line(good.replacen("leash-frame 1", "leash-frame 2", 1)), 1);
        assert_eq!(line(good.replacen("size 2 2", "size 2", 1)), 2);
        assert_eq!(line(good.replacen("size 2 2", "size 2 two", 1)), 2);
        assert_eq!(
            refused(good.replacen("size 2 2", "size 0 2", 1)),
            FrameError::Size {
                columns: 0,
                rows: 2
            }
        );
        assert_eq!(line(good.replacen("text", "words", 1)), 3);
        assert_eq!(
            line(good.replacen("|a◆|", "|a◆", 1)),
            4,
            "a row must be closed"
        );
        assert_eq!(
            line(good.replacen("|a◆|", "|a◆◆|", 1)),
            4,
            "a row of three glyphs in a frame of two"
        );
        assert_eq!(
            line(good.replacen("|a◆|", "|a\t|", 1)),
            4,
            "a tab is a control character"
        );
        assert_eq!(line(good.replacen("ink", "inks", 1)), 6);
        assert_eq!(
            line(good.replacen("0: 1x000001 1x000003", "1: 1x000001 1x000003", 1)),
            7,
            "rows are numbered in order"
        );
        assert_eq!(
            line(good.replacen("1x000001 1x000003", "1x000001", 1)),
            7,
            "the runs stop short"
        );
        assert_eq!(
            line(good.replacen("1x000001 1x000003", "1x000001 2x000003", 1)),
            7,
            "the runs go too far"
        );
        assert_eq!(
            line(good.replacen("1: 2x000003", "1: 1x000003 1x000003", 1)),
            8,
            "one colour in two runs"
        );
        assert_eq!(line(good.replacen("1: 2x000003", "1: 2x00000G", 1)), 8);
        assert_eq!(
            line(good.replacen("1: 2x000003", "1: 2x00000A", 1)),
            8,
            "hex is lowercase"
        );
        assert_eq!(line(good.replacen("1: 2x000003", "1: 0x000003", 1)), 8);
        assert_eq!(line(good.replacen("1: 2x000003", "1:2x000003", 1)), 8);
        assert_eq!(
            line(good.replacen("1: 2x000003", "1: 2x000003 ", 1)),
            8,
            "a trailing blank is not a run"
        );
        assert_eq!(line(format!("{good}more\n")), 12);
        assert_eq!(
            refused(good.trim_end().to_string()),
            FrameError::Short {
                expected: "the final newline"
            }
        );
        assert_eq!(
            refused(good[..good.find("ground").unwrap()].to_string()),
            FrameError::Short { expected: "ground" }
        );
    }

    #[test]
    fn frames_of_different_sizes_are_not_compared_cell_by_cell() {
        let small = Frame::filled(2, 2, cell(' ', 0, 0)).unwrap();
        let wide = Frame::filled(3, 2, cell(' ', 0, 0)).unwrap();
        let difference = compare(&small, &wide).unwrap();
        assert_eq!(
            difference,
            Difference::Size {
                expected: (2, 2),
                actual: (3, 2)
            }
        );
        assert_eq!(
            difference.to_string(),
            "the frame is 3 x 2 cells; 2 x 2 was expected"
        );
    }

    #[test]
    fn one_changed_cell_is_found_and_named_whatever_changed_in_it() {
        let mut dice = Dice::new(7);
        for round in 0..300 {
            let expected = any_frame(&mut dice);
            let (x, y) = (
                dice.roll(expected.columns().into()) as u16,
                dice.roll(expected.rows().into()) as u16,
            );
            let was = expected.cell(x, y).unwrap();
            let now = match round % 3 {
                0 => Cell {
                    glyph: if was.glyph == '#' { '%' } else { '#' },
                    ..was
                },
                1 => Cell {
                    ink: Rgb(was.ink.value() ^ 1),
                    ..was
                },
                _ => Cell {
                    ground: Rgb(was.ground.value() ^ 0x80_0000),
                    ..was
                },
            };
            let mut actual = expected.clone();
            actual.set(x, y, now).unwrap();
            let difference = compare(&expected, &actual).expect("a changed cell is a difference");
            assert_eq!(
                difference,
                Difference::Cells(vec![CellDiff {
                    x,
                    y,
                    expected: was,
                    actual: now
                }])
            );
            let report = difference.to_string();
            assert!(report.starts_with("1 cells differ"), "{report}");
            assert!(
                report.contains(&format!("cell {x},{y}: expected")),
                "{report}"
            );
        }
    }

    #[test]
    fn a_long_report_spells_out_the_first_cells_and_counts_the_rest() {
        let expected = Frame::filled(10, 4, cell('a', 1, 2)).unwrap();
        let actual = Frame::filled(10, 4, cell('b', 1, 3)).unwrap();
        let report = compare(&expected, &actual).unwrap().to_string();
        assert!(
            report.starts_with(
                "40 cells differ (glyph 40, ink 0, ground 40), in columns 0 to 9, rows 0 to 3"
            ),
            "{report}"
        );
        assert_eq!(report.matches("\n  cell ").count(), SPELLED_OUT);
        assert!(report.ends_with("\n  and 28 more"), "{report}");
    }

    #[test]
    fn errors_say_what_and_where() {
        assert_eq!(
            FrameError::Size {
                columns: 0,
                rows: 2
            }
            .to_string(),
            "a frame of 0 x 2 cells is refused: each side is 1 to 1000"
        );
        assert_eq!(
            FrameError::Outside {
                x: 2,
                y: 1,
                columns: 2,
                rows: 2
            }
            .to_string(),
            "cell 2,1 is outside a frame of 2 x 2"
        );
        assert_eq!(
            FrameError::Twice {
                line: 2,
                x: 0,
                y: 0
            }
            .to_string(),
            "line 2: cell 0,0 is given twice"
        );
        assert_eq!(
            FrameError::Missing {
                count: 2,
                first_x: 1,
                first_y: 0
            }
            .to_string(),
            "2 cells are missing; the first is 1,0"
        );
        assert_eq!(
            FrameError::Short { expected: "ground" }.to_string(),
            "the text ends where ground should be"
        );
        assert_eq!(
            bad(3, "expected `text`".into()).to_string(),
            "line 3: expected `text`"
        );
    }
}
