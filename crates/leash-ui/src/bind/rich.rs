//! Coloured lines, and the text and spans a Nocturne text effect takes.
//!
//! A formatter turns a row into lines of segments. The engine turns those into one string
//! and a list of spans over it, which is what a `text-effect` element's `text` and `spans`
//! fields hold. Spans count bytes of the UTF-8 text, as the SDK does.
//!
//! This is also where text from the world is made safe to draw: a control character in a
//! segment (a newline in a prompt, an escape in tool output) would break the lines or drive
//! the terminal, so each is drawn as U+FFFD. The original stays in the record.

/// A colour as `0xRRGGBB`.
pub type Colour = u32;

/// A run of text in one ink on one ground. `None` leaves the element's own colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub ink: Option<Colour>,
    pub ground: Option<Colour>,
}

impl Segment {
    /// Text in the element's own colours.
    pub fn plain(text: &str) -> Segment {
        Segment {
            text: text.into(),
            ink: None,
            ground: None,
        }
    }

    /// Text in an ink.
    pub fn ink(text: &str, ink: Colour) -> Segment {
        Segment {
            text: text.into(),
            ink: Some(ink),
            ground: None,
        }
    }

    /// Text in an ink on a ground.
    pub fn on(text: &str, ink: Colour, ground: Colour) -> Segment {
        Segment {
            text: text.into(),
            ink: Some(ink),
            ground: Some(ground),
        }
    }
}

/// One line: segments left to right.
pub type Line = Vec<Segment>;

/// A span of the text: bytes `begin..end`, in an ink, on a ground.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub begin: usize,
    pub end: usize,
    pub ink: Option<Colour>,
    pub ground: Option<Colour>,
}

/// What a text effect takes.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Rich {
    pub text: String,
    pub spans: Vec<Span>,
}

/// Lines to text and spans. Lines are joined by a newline; a segment that is empty, or has
/// neither ink nor ground, makes no span.
pub fn rich(lines: &[Line]) -> Rich {
    let mut out = Rich::default();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.text.push('\n');
        }
        for segment in line {
            let begin = out.text.len();
            out.text.extend(
                segment
                    .text
                    .chars()
                    .map(|c| if c.is_control() { '\u{fffd}' } else { c }),
            );
            let end = out.text.len();
            if end > begin && (segment.ink.is_some() || segment.ground.is_some()) {
                out.spans.push(Span {
                    begin,
                    end,
                    ink: segment.ink,
                    ground: segment.ground,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_become_one_text_with_spans_counted_in_bytes() {
        // The first line of the mock's lane identity: a sigil in the agent's hue, then text.
        let lines = vec![
            vec![
                Segment::ink("◆ ", 0x7fe0c0),
                Segment::ink("rook     ", 0xeef2fb),
                Segment::plain("working"),
            ],
            vec![
                Segment::on("±", 0x7fe0c0, 0x1b2233),
                Segment::ink("", 0xffffff),
            ],
        ];
        let out = rich(&lines);
        assert_eq!(out.text, "◆ rook     working\n±");
        assert_eq!(
            out.spans,
            [
                Span {
                    begin: 0,
                    end: 4,
                    ink: Some(0x7fe0c0),
                    ground: None
                },
                Span {
                    begin: 4,
                    end: 13,
                    ink: Some(0xeef2fb),
                    ground: None
                },
                Span {
                    begin: 21,
                    end: 23,
                    ink: Some(0x7fe0c0),
                    ground: Some(0x1b2233)
                },
            ],
            "the sigil is three bytes, the plain text and the empty segment make no span"
        );
        for span in &out.spans {
            assert!(out.text.is_char_boundary(span.begin) && out.text.is_char_boundary(span.end));
        }
    }

    #[test]
    fn nothing_is_an_empty_text_and_an_empty_line_is_a_newline() {
        assert_eq!(rich(&[]), Rich::default());
        assert_eq!(
            rich(&[vec![], vec![Segment::plain("x")], vec![]]).text,
            "\nx\n"
        );
    }

    #[test]
    fn a_control_character_from_the_world_is_drawn_as_a_mark_and_never_sent() {
        let out = rich(&[vec![Segment::ink(
            "rm -rf\n\u{1b}[31m x\t\u{0}\u{7f}\u{85}",
            0xffffff,
        )]]);
        assert_eq!(
            out.text,
            "rm -rf\u{fffd}\u{fffd}[31m x\u{fffd}\u{fffd}\u{fffd}\u{fffd}"
        );
        assert!(!out.text.chars().any(char::is_control));
        assert_eq!(
            out.spans,
            [Span {
                begin: 0,
                end: out.text.len(),
                ink: Some(0xffffff),
                ground: None
            }]
        );
    }
}
