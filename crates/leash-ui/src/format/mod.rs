//! Formatters: the pure functions that turn a store value into what an element shows.
//!
//! This is the one place, with the design tokens, where Rust knows a colour, a glyph or a
//! width (rule 1 of the binding design). Each screen has a module here; a binding map names
//! a formatter after a `|`.

use crate::bind::engine::Formatters;
use crate::bind::rich::Colour;
use crate::store::Value;
use crate::tokens::Rgba;

pub mod pack;

/// Every formatter Leash's screens name: the stock ones and each screen's.
pub fn all() -> Formatters {
    let mut formatters = Formatters::stock();
    pack::add_to(&mut formatters);
    formatters
}

/// A token colour as a segment's ink or ground.
pub fn ink(colour: Rgba) -> Colour {
    (u32::from(colour.r) << 16) | (u32::from(colour.g) << 8) | u32::from(colour.b)
}

/// Text cut or padded to exactly `width` cells: longer text ends in an ellipsis. Counts one
/// cell a character, which holds for the names, states and paths these columns carry.
pub fn fit(text: &str, width: usize) -> String {
    let length = text.chars().count();
    if length > width {
        text.chars()
            .take(width.saturating_sub(1))
            .chain(['…'])
            .collect()
    } else {
        format!("{text}{}", " ".repeat(width - length))
    }
}

/// A count as an operator reads it at a glance: 950, 8k, 182k, 1.2M.
pub fn short_count(count: i64) -> String {
    match count {
        ..=999 => count.to_string(),
        1_000..=999_499 => format!("{}k", (count + 500) / 1000),
        _ => format!("{:.1}M", count as f64 / 1_000_000.0),
    }
}

/// A record's text field.
pub fn text<'a>(record: &'a Value, field: &str) -> Result<&'a str, String> {
    match record.at(&[field]) {
        Some(Value::Text(text)) => Ok(text),
        Some(other) => Err(format!("`{field}` is text, not {}", other.kind())),
        None => Err(format!("there is no `{field}`")),
    }
}

/// A record's integer field.
pub fn int(record: &Value, field: &str) -> Result<i64, String> {
    match record.at(&[field]) {
        Some(Value::Int(number)) => Ok(*number),
        Some(other) => Err(format!("`{field}` is a whole number, not {}", other.kind())),
        None => Err(format!("there is no `{field}`")),
    }
}

/// A record's list field.
pub fn list<'a>(record: &'a Value, field: &str) -> Result<&'a [Value], String> {
    match record.at(&[field]) {
        Some(Value::List(items)) => Ok(items),
        Some(other) => Err(format!("`{field}` is a list, not {}", other.kind())),
        None => Err(format!("there is no `{field}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_fitted_to_exactly_its_width() {
        assert_eq!(fit("rook", 9), "rook     ");
        assert_eq!(fit("claude·opus-5.5", 25).chars().count(), 25);
        assert_eq!(
            fit("opencode·ollama/qwen3-coder", 25),
            "opencode·ollama/qwen3-co…"
        );
        assert_eq!(fit("exactly-9", 9), "exactly-9");
        assert_eq!(fit("anything", 0), "…", "no room is still marked as cut");
        assert_eq!(fit("", 3), "   ");
    }

    #[test]
    fn a_count_is_shortened_to_what_is_read_at_a_glance() {
        for (count, short) in [
            (0, "0"),
            (950, "950"),
            (1000, "1k"),
            (8000, "8k"),
            (182_000, "182k"),
            (182_600, "183k"),
            (999_499, "999k"),
        ] {
            assert_eq!(short_count(count), short);
        }
        assert_eq!(short_count(1_200_000), "1.2M");
        assert_eq!(short_count(999_500), "1.0M");
    }

    #[test]
    fn a_colour_is_its_three_bytes_and_a_field_of_the_wrong_kind_says_so() {
        assert_eq!(ink(Rgba::rgb(0x7f, 0xe0, 0xc0)), 0x7fe0c0);
        let lane = Value::record([
            ("name", Value::text("rook")),
            ("ordinal", Value::Int(0)),
            ("marks", Value::List(vec![])),
        ]);
        assert_eq!(
            (
                text(&lane, "name"),
                int(&lane, "ordinal"),
                list(&lane, "marks").map(<[Value]>::len)
            ),
            (Ok("rook"), Ok(0), Ok(0))
        );
        assert_eq!(
            text(&lane, "ordinal"),
            Err("`ordinal` is text, not an integer".into())
        );
        assert_eq!(
            int(&lane, "name"),
            Err("`name` is a whole number, not text".into())
        );
        assert_eq!(list(&lane, "host"), Err("there is no `host`".into()));
    }
}
