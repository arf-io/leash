//! The path language of a binding's `from`.
//!
//! Deliberately small: where a value comes from, and at most one formatter.
//!
//! ```text
//! overview.ledger.seq | thousands     a field of a query's result, formatted
//! lanes                               a query's rows, for a repeat or a text block
//! . | lane_ident                      the row a repeat is on, formatted
//! .model.id                           a field of that row
//! $selected.name                      a view variable
//! ```
//!
//! No expressions, no arithmetic, no conditions: anything more is a formatter, in Rust, with
//! a test.

use std::fmt;

/// Where a binding reads from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A query of the screen, by the name the binding map gives it.
    Query(String),
    /// The row a repeat is on. Only meaningful inside a repeat.
    Row,
    /// A view variable: selection, scroll, the window of a list.
    View(String),
}

/// A parsed `from`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct From {
    pub origin: Origin,
    /// Field names (or list positions) below the origin, outermost first.
    pub fields: Vec<String>,
    /// The formatter the value goes through, when one is named.
    pub formatter: Option<String>,
}

/// Why a `from` was refused. `at` is the character position, from zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathError {
    pub at: usize,
    pub why: &'static str,
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "at character {}: {}", self.at, self.why)
    }
}

impl std::error::Error for PathError {}

impl From {
    /// Parse a `from`. Blanks are allowed only around the `|`.
    pub fn parse(text: &str) -> Result<From, PathError> {
        let (source, formatter) = match text.split_once('|') {
            Some((source, formatter)) => {
                let offset = source.len() + 1 + (formatter.len() - formatter.trim_start().len());
                let formatter = formatter.trim();
                if !is_word(formatter) {
                    return Err(PathError { at: offset, why: "after `|` comes one formatter name: a lowercase letter, then letters, digits or `_`" });
                }
                (source, Some(formatter.to_string()))
            }
            None => (text, None),
        };
        let lead = source.len() - source.trim_start().len();
        let source = source.trim();
        if source.is_empty() {
            return Err(PathError { at: lead, why: "a `from` names where its value comes from: a query, `.` for the row, or `$name`" });
        }
        let (origin, rest, mut at) = if let Some(rest) = source.strip_prefix('$') {
            let end = rest.find('.').unwrap_or(rest.len());
            if !is_word(&rest[..end]) {
                return Err(PathError {
                    at: lead + 1,
                    why: "after `$` comes a view variable's name",
                });
            }
            (
                Origin::View(rest[..end].to_string()),
                &rest[end..],
                lead + 1 + end,
            )
        } else if source.starts_with('.') {
            (Origin::Row, if source == "." { "" } else { source }, lead)
        } else {
            let end = source.find('.').unwrap_or(source.len());
            if !is_word(&source[..end]) {
                return Err(PathError {
                    at: lead,
                    why: "a query's name is a lowercase letter, then letters, digits or `_`",
                });
            }
            (
                Origin::Query(source[..end].to_string()),
                &source[end..],
                lead + end,
            )
        };
        let mut fields = Vec::new();
        let mut rest = rest;
        while !rest.is_empty() {
            // `rest` starts with the dot that introduces the next field.
            let field = &rest[1..];
            let end = field.find('.').unwrap_or(field.len());
            let name = &field[..end];
            if !(is_word(name) || is_index(name)) {
                return Err(PathError {
                    at: at + 1,
                    why: "after `.` comes a field name or a list position",
                });
            }
            fields.push(name.to_string());
            at += 1 + end;
            rest = &field[end..];
        }
        Ok(From {
            origin,
            fields,
            formatter,
        })
    }
}

impl fmt::Display for From {
    /// The one spelling of a `from`: what `parse` reads back to the same value.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.origin {
            Origin::Query(name) => write!(f, "{name}")?,
            Origin::View(name) => write!(f, "${name}")?,
            Origin::Row if self.fields.is_empty() => write!(f, ".")?,
            Origin::Row => {}
        }
        for field in &self.fields {
            write!(f, ".{field}")?;
        }
        if let Some(formatter) = &self.formatter {
            write!(f, " | {formatter}")?;
        }
        Ok(())
    }
}

fn is_word(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn is_index(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 9
        && text.bytes().all(|b| b.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> From {
        From::parse(text).unwrap_or_else(|error| panic!("`{text}` was refused {error}"))
    }

    fn from(origin: Origin, fields: &[&str], formatter: Option<&str>) -> From {
        From {
            origin,
            fields: fields.iter().map(|f| f.to_string()).collect(),
            formatter: formatter.map(str::to_string),
        }
    }

    #[test]
    fn a_from_names_a_query_the_row_or_a_view_variable_then_fields_then_one_formatter() {
        assert_eq!(
            parsed("lanes"),
            from(Origin::Query("lanes".into()), &[], None)
        );
        assert_eq!(
            parsed("overview.ledger.seq | thousands"),
            from(
                Origin::Query("overview".into()),
                &["ledger", "seq"],
                Some("thousands")
            )
        );
        assert_eq!(parsed("."), from(Origin::Row, &[], None));
        assert_eq!(
            parsed(". | lane_ident"),
            from(Origin::Row, &[], Some("lane_ident"))
        );
        assert_eq!(
            parsed(".model.id"),
            from(Origin::Row, &["model", "id"], None)
        );
        assert_eq!(
            parsed(".activity.0|spark"),
            from(Origin::Row, &["activity", "0"], Some("spark"))
        );
        assert_eq!(
            parsed("$selected.name"),
            from(Origin::View("selected".into()), &["name"], None)
        );
        assert_eq!(
            parsed("  $now  |  clock  "),
            from(Origin::View("now".into()), &[], Some("clock"))
        );
        assert_eq!(
            parsed("feed_2.rows.12"),
            from(Origin::Query("feed_2".into()), &["rows", "12"], None)
        );
    }

    #[test]
    fn what_is_not_a_from_is_refused_with_where_and_why() {
        let refused = |text: &str| From::parse(text).expect_err(text).at;
        assert_eq!(refused(""), 0);
        assert_eq!(refused("   "), 3);
        assert_eq!(refused("| thousands"), 0);
        assert_eq!(refused("Overview"), 0);
        assert_eq!(refused("2lanes"), 0);
        assert_eq!(refused("overview..seq"), 9);
        assert_eq!(refused("overview."), 9);
        assert_eq!(refused("overview.Seq"), 9);
        assert_eq!(refused("overview.ledger.se q"), 16);
        assert_eq!(
            refused("overview.01"),
            9,
            "a list position is written one way"
        );
        assert_eq!(refused(".."), 1);
        assert_eq!(refused("$"), 1);
        assert_eq!(refused("$.name"), 1);
        assert_eq!(refused("$Selected"), 1);
        assert_eq!(refused("lanes |"), 7);
        assert_eq!(refused("lanes | a | b"), 8, "one formatter, not a chain");
        assert_eq!(refused("lanes | Thousands"), 8);
        assert_eq!(
            refused("lanes | money(2)"),
            8,
            "a formatter takes no arguments"
        );
        assert_eq!(refused("overview.seq + 1"), 9, "no arithmetic");
        assert_eq!(
            From::parse("lanes | a | b").unwrap_err().to_string(),
            "at character 8: after `|` comes one formatter name: a lowercase letter, then letters, digits or `_`"
        );
    }

    #[test]
    fn a_from_has_one_spelling_and_reads_back_from_it() {
        for (text, spelled) in [
            ("lanes", "lanes"),
            (
                "overview.ledger.seq|thousands",
                "overview.ledger.seq | thousands",
            ),
            (" . |  lane_ident", ". | lane_ident"),
            (".model.id", ".model.id"),
            ("$selected.name", "$selected.name"),
        ] {
            let from = parsed(text);
            assert_eq!(from.to_string(), spelled);
            assert_eq!(parsed(&from.to_string()), from);
        }
    }
}
