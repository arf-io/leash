//! A frame as a picture, for people.
//!
//! A golden-frame test compares cells ([`crate::cells::compare`]). When it fails, a person has
//! to see what changed, and a change request that accepts a new golden shows the frame. This
//! module draws a frame as an SVG document: text, so it needs no font or image library, the
//! same frame always gives the same bytes, and any browser or forge shows it.
//!
//! Block elements and braille are drawn as shapes so that bars, sparklines and curves meet
//! edge to edge whatever font the viewer has. Every other glyph is text in the viewer's
//! monospace font, pinned to its cell.

use crate::cells::{Frame, Rgb};

/// A cell in drawing units. Eight by sixteen, so eighths of a cell are whole units.
const W: u32 = 8;
const H: u32 = 16;
/// The picture is shown at this many pixels a unit.
const SCALE: f32 = 1.25;
const MARK: &str = "ff2d6f";

/// The frame as an SVG document.
pub fn svg(frame: &Frame) -> String {
    svg_marked(frame, &[])
}

/// The frame as an SVG document, with a box drawn round each of the given cells. A failed
/// golden check marks the cells that differ. Points outside the frame are ignored.
pub fn svg_marked(frame: &Frame, marked: &[(u16, u16)]) -> String {
    let (columns, rows) = (u32::from(frame.columns()), u32::from(frame.rows()));
    let (width, height) = (columns * W, rows * H);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {width} {height}\" \
         font-family=\"ui-monospace, 'SF Mono', Menlo, 'DejaVu Sans Mono', monospace\" font-size=\"13\">\n",
        width as f32 * SCALE,
        height as f32 * SCALE
    );

    // The ground: the commonest colour once, then only the runs that differ from it.
    let base = commonest_ground(frame);
    out.push_str(&format!(
        "<rect width=\"{width}\" height=\"{height}\" fill=\"#{}\"/>\n",
        base.hex()
    ));
    for y in 0..frame.rows() {
        let row = frame.row(y).unwrap_or(&[]);
        let mut x = 0;
        while x < row.len() {
            let ground = row[x].ground();
            let run = row[x..].iter().take_while(|c| c.ground() == ground).count();
            if ground != base {
                rect(
                    &mut out,
                    x as u32 * W,
                    u32::from(y) * H,
                    run as u32 * W,
                    H,
                    ground,
                    None,
                );
            }
            x += run;
        }
    }

    // The glyphs: shapes for blocks and braille, text for the rest, one element an ink a row.
    for y in 0..frame.rows() {
        let row = frame.row(y).unwrap_or(&[]);
        let top = u32::from(y) * H;
        let mut inks: Vec<(Rgb, String, String)> = Vec::new();
        for (x, cell) in row.iter().enumerate() {
            let left = x as u32 * W;
            if cell.glyph() == ' ' || shape(&mut out, cell.glyph(), left, top, cell.ink()) {
                continue;
            }
            let index = match inks.iter().position(|(ink, _, _)| *ink == cell.ink()) {
                Some(index) => index,
                None => {
                    inks.push((cell.ink(), String::new(), String::new()));
                    inks.len() - 1
                }
            };
            let (_, places, text) = &mut inks[index];
            if !places.is_empty() {
                places.push(' ');
            }
            places.push_str(&left.to_string());
            escape(text, cell.glyph());
        }
        for (ink, places, text) in inks {
            out.push_str(&format!(
                "<text x=\"{places}\" y=\"{}\" fill=\"#{}\">{text}</text>\n",
                top + 12,
                ink.hex()
            ));
        }
    }

    for &(x, y) in marked {
        if x < frame.columns() && y < frame.rows() {
            out.push_str(&format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{W}\" height=\"{H}\" fill=\"none\" stroke=\"#{MARK}\"/>\n",
                u32::from(x) * W,
                u32::from(y) * H
            ));
        }
    }
    out.push_str("</svg>\n");
    out
}

fn commonest_ground(frame: &Frame) -> Rgb {
    let mut counts: Vec<(Rgb, usize)> = Vec::new();
    for y in 0..frame.rows() {
        for cell in frame.row(y).unwrap_or(&[]) {
            match counts
                .iter_mut()
                .find(|(ground, _)| *ground == cell.ground())
            {
                Some((_, count)) => *count += 1,
                None => counts.push((cell.ground(), 1)),
            }
        }
    }
    // The first seen wins a tie, so the choice does not depend on anything but the frame.
    let mut best = counts[0];
    for &entry in &counts[1..] {
        if entry.1 > best.1 {
            best = entry;
        }
    }
    best.0
}

fn rect(
    out: &mut String,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    fill: Rgb,
    opacity: Option<&str>,
) {
    out.push_str(&format!(
        "<rect x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" fill=\"#{}\"",
        fill.hex()
    ));
    if let Some(opacity) = opacity {
        out.push_str(&format!(" fill-opacity=\"{opacity}\""));
    }
    out.push_str("/>\n");
}

/// Draw a block element or a braille pattern as shapes. False for any other glyph.
fn shape(out: &mut String, glyph: char, left: u32, top: u32, ink: Rgb) -> bool {
    let code = glyph as u32;
    // A part of the cell in eighths: from (x0, y0) to (x1, y1).
    let mut part = |x0: u32, y0: u32, x1: u32, y1: u32| {
        rect(
            out,
            left + x0,
            top + y0 * 2,
            x1 - x0,
            (y1 - y0) * 2,
            ink,
            None,
        )
    };
    match code {
        0x2580 => part(0, 0, 8, 4),
        0x2581..=0x2588 => part(0, 8 - (code - 0x2580), 8, 8),
        0x2589..=0x258f => part(0, 0, 8 - (code - 0x2588), 8),
        0x2590 => part(4, 0, 8, 8),
        0x2591..=0x2593 => {
            let opacity = ["0.25", "0.5", "0.75"][(code - 0x2591) as usize];
            rect(out, left, top, W, H, ink, Some(opacity));
        }
        0x2594 => part(0, 0, 8, 1),
        0x2595 => part(7, 0, 8, 8),
        0x2596..=0x259f => {
            // Quadrants as bits: upper left 1, upper right 2, lower left 4, lower right 8.
            let quadrants = [
                4u32,
                8,
                1,
                1 | 4 | 8,
                1 | 8,
                1 | 2 | 4,
                1 | 2 | 8,
                2,
                2 | 4,
                2 | 4 | 8,
            ][(code - 0x2596) as usize];
            for (bit, x0, y0) in [(1, 0, 0), (2, 4, 0), (4, 0, 4), (8, 4, 4)] {
                if quadrants & bit != 0 {
                    part(x0, y0, x0 + 4, y0 + 4);
                }
            }
        }
        0x2800..=0x28ff => {
            // Dots 1 to 3 run down the left, 4 to 6 down the right, 7 and 8 are the bottom row.
            let dots = code - 0x2800;
            for (bit, column, line) in [
                (0, 0, 0),
                (1, 0, 1),
                (2, 0, 2),
                (3, 1, 0),
                (4, 1, 1),
                (5, 1, 2),
                (6, 0, 3),
                (7, 1, 3),
            ] {
                if dots & (1 << bit) != 0 {
                    rect(
                        out,
                        left + 1 + column * 4,
                        top + 1 + line * 4,
                        2,
                        2,
                        ink,
                        None,
                    );
                }
            }
        }
        _ => return false,
    }
    true
}

/// Append a glyph as XML text. A scalar that XML 1.0 cannot carry is drawn as U+FFFD.
fn escape(text: &mut String, glyph: char) {
    match glyph {
        '&' => text.push_str("&amp;"),
        '<' => text.push_str("&lt;"),
        '>' => text.push_str("&gt;"),
        '\u{fffe}' | '\u{ffff}' => text.push('\u{fffd}'),
        other => text.push(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cells::testing::{any_frame, Dice};
    use crate::cells::Cell;

    fn cell(glyph: char, ink: u32, ground: u32) -> Cell {
        Cell::new(glyph, Rgb::new(ink).unwrap(), Rgb::new(ground).unwrap()).unwrap()
    }

    fn one_row(cells: Vec<Cell>) -> Frame {
        Frame::from_cells(cells.len() as u16, 1, cells).unwrap()
    }

    #[test]
    fn a_frame_is_a_ground_then_runs_that_differ_then_text_pinned_to_cells() {
        let picture = svg(&one_row(vec![
            cell('a', 0xffffff, 0x101010),
            cell(' ', 0xffffff, 0x101010),
            cell('b', 0xffffff, 0x202020),
        ]));
        assert_eq!(
            picture,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"30\" height=\"20\" viewBox=\"0 0 24 16\" \
             font-family=\"ui-monospace, 'SF Mono', Menlo, 'DejaVu Sans Mono', monospace\" font-size=\"13\">\n\
             <rect width=\"24\" height=\"16\" fill=\"#101010\"/>\n\
             <rect x=\"16\" y=\"0\" width=\"8\" height=\"16\" fill=\"#202020\"/>\n\
             <text x=\"0 16\" y=\"12\" fill=\"#ffffff\">ab</text>\n\
             </svg>\n"
        );
    }

    #[test]
    fn each_ink_in_a_row_is_its_own_text_and_markup_is_escaped() {
        let picture = svg(&one_row(vec![
            cell('<', 1, 0),
            cell('&', 2, 0),
            cell('>', 1, 0),
            cell('\u{ffff}', 2, 0),
        ]));
        assert!(
            picture.contains("<text x=\"0 16\" y=\"12\" fill=\"#000001\">&lt;&gt;</text>"),
            "{picture}"
        );
        assert!(
            picture.contains("<text x=\"8 24\" y=\"12\" fill=\"#000002\">&amp;\u{fffd}</text>"),
            "{picture}"
        );
    }

    #[test]
    fn blocks_are_drawn_as_parts_of_the_cell() {
        let drawn = |glyph: char| {
            let picture = svg(&one_row(vec![cell(glyph, 0xaaaaaa, 0)]));
            assert!(!picture.contains("<text"), "{glyph} is a shape, not text");
            picture
                .lines()
                .filter(|l| l.contains("aaaaaa"))
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let part = |x: u32, y: u32, w: u32, h: u32| {
            format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"#aaaaaa\"/>")
        };
        assert_eq!(drawn('▀'), [part(0, 0, 8, 8)]);
        assert_eq!(drawn('▄'), [part(0, 8, 8, 8)]);
        assert_eq!(drawn('▁'), [part(0, 14, 8, 2)]);
        assert_eq!(drawn('█'), [part(0, 0, 8, 16)]);
        assert_eq!(drawn('▎'), [part(0, 0, 2, 16)]);
        assert_eq!(drawn('▌'), [part(0, 0, 4, 16)]);
        assert_eq!(drawn('▐'), [part(4, 0, 4, 16)]);
        assert_eq!(drawn('▔'), [part(0, 0, 8, 2)]);
        assert_eq!(drawn('▕'), [part(7, 0, 1, 16)]);
        assert_eq!(drawn('▖'), [part(0, 8, 4, 8)]);
        assert_eq!(drawn('▚'), [part(0, 0, 4, 8), part(4, 8, 4, 8)]);
        assert_eq!(
            drawn('▟'),
            [part(4, 0, 4, 8), part(0, 8, 4, 8), part(4, 8, 4, 8)]
        );
        assert_eq!(drawn('▒'), ["<rect x=\"0\" y=\"0\" width=\"8\" height=\"16\" fill=\"#aaaaaa\" fill-opacity=\"0.5\"/>"]);
    }

    #[test]
    fn every_block_element_is_drawn_as_its_own_parts() {
        // Review r2, finding 7: people accept goldens by looking at these pictures, so each
        // glyph's shape is pinned. Parts are (x, y, width, height) in the cell's 8 x 16 units.
        let (ul, ur, ll, lr) = ((0, 0, 4, 8), (4, 0, 4, 8), (0, 8, 4, 8), (4, 8, 4, 8));
        type Part = (u32, u32, u32, u32);
        let expected: [(char, &[Part]); 29] = [
            ('▀', &[(0, 0, 8, 8)]),
            ('▁', &[(0, 14, 8, 2)]),
            ('▂', &[(0, 12, 8, 4)]),
            ('▃', &[(0, 10, 8, 6)]),
            ('▄', &[(0, 8, 8, 8)]),
            ('▅', &[(0, 6, 8, 10)]),
            ('▆', &[(0, 4, 8, 12)]),
            ('▇', &[(0, 2, 8, 14)]),
            ('█', &[(0, 0, 8, 16)]),
            ('▉', &[(0, 0, 7, 16)]),
            ('▊', &[(0, 0, 6, 16)]),
            ('▋', &[(0, 0, 5, 16)]),
            ('▌', &[(0, 0, 4, 16)]),
            ('▍', &[(0, 0, 3, 16)]),
            ('▎', &[(0, 0, 2, 16)]),
            ('▏', &[(0, 0, 1, 16)]),
            ('▐', &[(4, 0, 4, 16)]),
            ('▔', &[(0, 0, 8, 2)]),
            ('▕', &[(7, 0, 1, 16)]),
            ('▖', &[ll]),
            ('▗', &[lr]),
            ('▘', &[ul]),
            ('▙', &[ul, ll, lr]),
            ('▚', &[ul, lr]),
            ('▛', &[ul, ur, ll]),
            ('▜', &[ul, ur, lr]),
            ('▝', &[ur]),
            ('▞', &[ur, ll]),
            ('▟', &[ur, ll, lr]),
        ];
        for (glyph, parts) in expected {
            let picture = svg(&one_row(vec![cell(glyph, 0xaaaaaa, 0)]));
            let drawn: Vec<&str> = picture.lines().filter(|l| l.contains("aaaaaa")).collect();
            let wanted: Vec<String> = parts
                .iter()
                .map(|(x, y, w, h)| {
                    format!(
                        "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"#aaaaaa\"/>"
                    )
                })
                .collect();
            assert_eq!(drawn, wanted, "U+{:04X} {glyph}", glyph as u32);
        }
        // The codes run without a gap from U+2580 to U+259F; the three shades are the rest.
        for (glyph, opacity) in [('░', "0.25"), ('▒', "0.5"), ('▓', "0.75")] {
            let picture = svg(&one_row(vec![cell(glyph, 0xaaaaaa, 0)]));
            assert!(
                picture.contains(&format!("fill=\"#aaaaaa\" fill-opacity=\"{opacity}\"/>")),
                "{glyph}"
            );
        }
        assert_eq!(expected.len() + 3, 0x20);
    }

    #[test]
    fn braille_is_drawn_dot_by_dot() {
        let dots = |glyph: char| {
            svg(&one_row(vec![cell(glyph, 0xaaaaaa, 0)]))
                .matches("width=\"2\" height=\"2\"")
                .count()
        };
        assert_eq!(dots('⠀'), 0);
        assert_eq!(dots('⠁'), 1);
        assert_eq!(dots('⣿'), 8);
        // Dot 7 is the bottom left, dot 8 the bottom right.
        let picture = svg(&one_row(vec![
            cell('⡀', 0xaaaaaa, 0),
            cell('⢀', 0xaaaaaa, 0),
        ]));
        assert!(
            picture.contains("<rect x=\"1\" y=\"13\" width=\"2\" height=\"2\""),
            "{picture}"
        );
        assert!(
            picture.contains("<rect x=\"13\" y=\"13\" width=\"2\" height=\"2\""),
            "{picture}"
        );
    }

    #[test]
    fn marked_cells_are_boxed_and_points_outside_are_ignored() {
        let frame = one_row(vec![cell('a', 1, 0), cell('b', 1, 0)]);
        let picture = svg_marked(&frame, &[(1, 0), (2, 0), (0, 1)]);
        assert_eq!(picture.matches("stroke=").count(), 1);
        assert!(picture.contains("<rect x=\"8\" y=\"0\" width=\"8\" height=\"16\" fill=\"none\" stroke=\"#ff2d6f\"/>"), "{picture}");
        assert_eq!(svg_marked(&frame, &[]), svg(&frame));
    }

    #[test]
    fn the_same_frame_always_gives_the_same_well_formed_picture() {
        let mut dice = Dice::new(11);
        for _ in 0..100 {
            let frame = any_frame(&mut dice);
            let picture = svg(&frame);
            assert_eq!(picture, svg(&frame.clone()));
            assert!(picture.starts_with("<svg ") && picture.ends_with("</svg>\n"));
            assert_eq!(
                picture.matches('<').count(),
                picture.matches('>').count(),
                "every tag closes:\n{picture}"
            );
            assert_eq!(
                picture.matches("<text").count(),
                picture.matches("</text>").count()
            );
        }
    }
}
