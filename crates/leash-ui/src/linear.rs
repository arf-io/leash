//! Linear, ordered text form of a screen (SPEC §5.10, INV-24).
//!
//! Built purely from the screen's [`BindMap`], the reactive [`Store`], and the screen's
//! [`Formatters`] — never from rendered terminal cells and never dependent on motion settings.
//! Screen readers and INV-24 tests read the same ordered information tree.

use std::collections::BTreeMap;
use std::fmt;

use serde_json::Value as Json;

use crate::bind::engine::{BindMap, Formatted, Formatters, View, NOT_RECORDED};
use crate::bind::path::{From, Origin};
use crate::bind::rich::rich;
use crate::store::{Entry, Rows, Store, Value};

/// Why a linear screen could not be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinearError {
    UnknownFormatter { at: String, formatter: String },
    Format { at: String, why: String },
    NotRows { at: String, over: String },
}

impl fmt::Display for LinearError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinearError::UnknownFormatter { at, formatter } => {
                write!(f, "{at}: unknown formatter `{formatter}`")
            }
            LinearError::Format { at, why } => write!(f, "{at}: {why}"),
            LinearError::NotRows { at, over } => {
                write!(f, "{at}: `{over}` does not hold a collection of rows")
            }
        }
    }
}

impl std::error::Error for LinearError {}

/// One formatted field value in the linear tree.
#[derive(Clone, Debug, PartialEq)]
pub enum LinearValue {
    Text(String),
    Data(Json),
    Empty,
    NotRecorded { surface: String },
}

/// One bound field of a repeated row.
#[derive(Clone, Debug, PartialEq)]
pub struct LinearField {
    pub part: String,
    pub field: String,
    pub value: LinearValue,
}

/// One row of a repeated section.
#[derive(Clone, Debug, PartialEq)]
pub struct LinearRow {
    pub key: String,
    pub fields: Vec<LinearField>,
}

/// One ordered item in a linearized screen.
#[derive(Clone, Debug, PartialEq)]
pub enum LinearItem {
    Scalar {
        element: String,
        field: String,
        value: LinearValue,
    },
    Repeat {
        into: String,
        template: String,
        total: u64,
        rows: Vec<LinearRow>,
        not_recorded: Option<String>,
    },
    TextBlock {
        element: String,
        over: String,
        total: u64,
        lines: Vec<String>,
        not_recorded: Option<String>,
    },
}

/// Ordered, motion-independent text form of a screen derived from its store and binding map.
#[derive(Clone, Debug, PartialEq)]
pub struct LinearScreen {
    pub items: Vec<LinearItem>,
}

/// A count as the store's integer, saturating: a collection beyond i64 is no less shown.
fn clamped(count: u64) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}
fn collection_counts(rows: &Rows) -> Value {
    Value::record([
        ("total", Value::Int(clamped(rows.total))),
        ("before", Value::Int(clamped(rows.before))),
        ("shown", Value::Int(clamped(rows.rows().len() as u64))),
    ])
}

fn format_value(
    at: &str,
    from: &From,
    value: &Value,
    view: &View<'_>,
    formatters: &Formatters,
) -> Result<LinearValue, LinearError> {
    if matches!(value, Value::Null) {
        return Ok(LinearValue::Empty);
    }
    match &from.formatter {
        None => Ok(match value {
            Value::Text(s) => LinearValue::Text(s.to_string()),
            Value::Int(n) => LinearValue::Data(Json::from(*n)),
            Value::Float(n) => LinearValue::Data(Json::from(*n)),
            Value::Bool(b) => LinearValue::Data(Json::from(*b)),
            Value::Null => LinearValue::Empty,
            other => LinearValue::Text(format!("{other:?}")),
        }),
        Some(name) => {
            let formatter = formatters
                .get(name)
                .ok_or_else(|| LinearError::UnknownFormatter {
                    at: at.to_owned(),
                    formatter: name.clone(),
                })?;
            let formatted = formatter(value, view).map_err(|why| LinearError::Format {
                at: at.to_owned(),
                why,
            })?;
            Ok(match formatted {
                Formatted::Field(Json::String(s)) => LinearValue::Text(s),
                Formatted::Field(other) => LinearValue::Data(other),
                Formatted::Lines(lines) => LinearValue::Text(rich(&lines).text),
            })
        }
    }
}

fn resolve_scalar(
    at: &str,
    from: &From,
    store: &Store,
    view: &View<'_>,
    formatters: &Formatters,
) -> Result<LinearValue, LinearError> {
    let entry = match &from.origin {
        Origin::Query(name) => store.entry(name),
        Origin::View(name) => store.entry(&format!("${name}")),
        Origin::Row => return Ok(LinearValue::Empty),
    };
    let Some(entry) = entry else {
        return Ok(LinearValue::Empty);
    };
    let steps: Vec<&str> = from.fields.iter().map(String::as_str).collect();
    match entry {
        Entry::NotRecorded { surface } => Ok(LinearValue::NotRecorded {
            surface: surface.to_string(),
        }),
        Entry::Single(root) => {
            let Some(val) = root.at(&steps) else {
                return Ok(LinearValue::Empty);
            };
            format_value(at, from, val, view, formatters)
        }
        Entry::Rows(rows) => {
            let counts = collection_counts(rows);
            let Some(val) = counts.at(&steps) else {
                return Ok(LinearValue::Empty);
            };
            format_value(at, from, val, view, formatters)
        }
    }
}

fn resolve_row_part(
    at: &str,
    from: &From,
    row_value: &Value,
    store: &Store,
    view: &View<'_>,
    formatters: &Formatters,
) -> Result<LinearValue, LinearError> {
    match &from.origin {
        Origin::Query(_) | Origin::View(_) => resolve_scalar(at, from, store, view, formatters),
        Origin::Row => {
            let steps: Vec<&str> = from.fields.iter().map(String::as_str).collect();
            let Some(val) = row_value.at(&steps) else {
                return Ok(LinearValue::Empty);
            };
            format_value(at, from, val, view, formatters)
        }
    }
}

impl LinearScreen {
    /// Build the ordered linear text form purely from `map`, `store`, and `formatters`.
    ///
    /// `text_columns` gives the wrapping width passed to row formatters for [`TextBlock`]
    /// entries (e.g. `80`).
    pub fn from_store(
        map: &BindMap,
        store: &Store,
        formatters: &Formatters,
        text_columns: usize,
    ) -> Result<LinearScreen, LinearError> {
        // Compute shown counts for every repeat so title/summary formatters see full rows.
        let mut shown = BTreeMap::new();
        for repeat in &map.repeats {
            if let Some(Entry::Rows(rows)) = store.entry(&repeat.over) {
                shown.insert(repeat.over.clone(), rows.rows().len());
            }
        }
        let scalar_view = View::with_shown(store, &shown, None);
        let mut items = Vec::with_capacity(map.binds.len() + map.repeats.len() + map.texts.len());

        for bind in &map.binds {
            let at = format!("{}.{}", bind.element, bind.field);
            let value = resolve_scalar(&at, &bind.from, store, &scalar_view, formatters)?;
            items.push(LinearItem::Scalar {
                element: bind.element.clone(),
                field: bind.field.clone(),
                value,
            });
        }

        for repeat in &map.repeats {
            let at = format!("repeat {}", repeat.into);
            match store.entry(&repeat.over) {
                None => items.push(LinearItem::Repeat {
                    into: repeat.into.clone(),
                    template: repeat.template.clone(),
                    total: 0,
                    rows: Vec::new(),
                    not_recorded: None,
                }),
                Some(Entry::NotRecorded { surface }) => items.push(LinearItem::Repeat {
                    into: repeat.into.clone(),
                    template: repeat.template.clone(),
                    total: 0,
                    rows: Vec::new(),
                    not_recorded: Some(surface.to_string()),
                }),
                Some(Entry::Single(_)) => {
                    return Err(LinearError::NotRows {
                        at,
                        over: repeat.over.clone(),
                    });
                }
                Some(Entry::Rows(rows)) => {
                    let mut linear_rows = Vec::with_capacity(rows.rows().len());
                    for row in rows.rows() {
                        let row_view = View::with_shown(store, &shown, Some(&row.key));
                        let mut fields = Vec::with_capacity(repeat.binds.len());
                        for part in &repeat.binds {
                            let part_at = format!(
                                "{}.{}.{}",
                                repeat.template,
                                if part.part.is_empty() {
                                    "root"
                                } else {
                                    &part.part
                                },
                                part.field
                            );
                            let value = resolve_row_part(
                                &part_at, &part.from, &row.value, store, &row_view, formatters,
                            )?;
                            fields.push(LinearField {
                                part: part.part.clone(),
                                field: part.field.clone(),
                                value,
                            });
                        }
                        linear_rows.push(LinearRow {
                            key: row.key.to_string(),
                            fields,
                        });
                    }
                    items.push(LinearItem::Repeat {
                        into: repeat.into.clone(),
                        template: repeat.template.clone(),
                        total: rows.total,
                        rows: linear_rows,
                        not_recorded: None,
                    });
                }
            }
        }

        for block in &map.texts {
            let at = format!("text {}", block.element);
            let row_formatter = formatters.get_row(&block.formatter).ok_or_else(|| {
                LinearError::UnknownFormatter {
                    at: at.clone(),
                    formatter: block.formatter.clone(),
                }
            })?;
            match store.entry(&block.over) {
                None => items.push(LinearItem::TextBlock {
                    element: block.element.clone(),
                    over: block.over.clone(),
                    total: 0,
                    lines: Vec::new(),
                    not_recorded: None,
                }),
                Some(Entry::NotRecorded { surface }) => items.push(LinearItem::TextBlock {
                    element: block.element.clone(),
                    over: block.over.clone(),
                    total: 0,
                    lines: vec![NOT_RECORDED.to_owned()],
                    not_recorded: Some(surface.to_string()),
                }),
                Some(Entry::Single(_)) => {
                    return Err(LinearError::NotRows {
                        at,
                        over: block.over.clone(),
                    });
                }
                Some(Entry::Rows(rows)) => {
                    let mut lines = Vec::new();
                    for row in rows.rows() {
                        let row_view = View::with_shown(store, &shown, Some(&row.key));
                        let formatted = row_formatter(&row.value, &row_view, text_columns.max(1))
                            .map_err(|why| LinearError::Format {
                            at: at.clone(),
                            why,
                        })?;
                        let text = rich(&formatted).text;
                        for line in text.lines() {
                            lines.push(line.to_owned());
                        }
                    }
                    items.push(LinearItem::TextBlock {
                        element: block.element.clone(),
                        over: block.over.clone(),
                        total: rows.total,
                        lines,
                        not_recorded: None,
                    });
                }
            }
        }

        Ok(LinearScreen { items })
    }

    /// Render the linear screen into deterministic plain text for screen readers and tests.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for item in &self.items {
            match item {
                LinearItem::Scalar {
                    element,
                    field,
                    value,
                } => match value {
                    LinearValue::Text(t) if !t.trim().is_empty() => {
                        out.push_str(&format!("{element}.{field}: {t}\n"));
                    }
                    LinearValue::Data(v) => {
                        if let Some(title) = v.get("text").and_then(|t| t.as_str()) {
                            let trimmed = title.trim();
                            if !trimmed.is_empty() {
                                out.push_str(&format!("{element}.{field}: {trimmed}\n"));
                            }
                        } else {
                            out.push_str(&format!("{element}.{field}: {v}\n"));
                        }
                    }
                    LinearValue::NotRecorded { surface } => {
                        out.push_str(&format!("{element}.{field}: {NOT_RECORDED} ({surface})\n"));
                    }
                    _ => {}
                },
                LinearItem::Repeat {
                    into,
                    total,
                    rows,
                    not_recorded,
                    ..
                } => {
                    if let Some(surface) = not_recorded {
                        out.push_str(&format!("{into}: {NOT_RECORDED} ({surface})\n"));
                    } else {
                        out.push_str(&format!("{into} ({} of {total}):\n", rows.len()));
                        for row in rows {
                            out.push_str(&format!("  [{}]\n", row.key));
                            for field in &row.fields {
                                if field.field != "text" {
                                    continue;
                                }
                                if let LinearValue::Text(t) = &field.value {
                                    if !t.trim().is_empty() {
                                        let label = if field.part.is_empty() {
                                            field.field.as_str()
                                        } else {
                                            field.part.as_str()
                                        };
                                        for line in t.lines() {
                                            if !line.trim().is_empty() {
                                                out.push_str(&format!(
                                                    "    {label}: {}\n",
                                                    line.trim()
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                LinearItem::TextBlock {
                    element,
                    total,
                    lines,
                    not_recorded,
                    ..
                } => {
                    if let Some(surface) = not_recorded {
                        out.push_str(&format!("{element}: {NOT_RECORDED} ({surface})\n"));
                    } else {
                        out.push_str(&format!("{element} ({total}):\n"));
                        for line in lines {
                            if !line.trim().is_empty() {
                                out.push_str(&format!("  {}\n", line.trim()));
                            }
                        }
                    }
                }
            }
        }
        out
    }

    /// Collect all non-empty textual tokens from scalar text bindings (`field == "text"`) for
    /// INV-24 verification that `Still` motion conveys the same information as `Full`.
    pub fn scalar_text_lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for item in &self.items {
            if let LinearItem::Scalar { field, value, .. } = item {
                if field == "text" {
                    match value {
                        LinearValue::Text(t) => {
                            for line in t.lines() {
                                let trimmed = line.trim();
                                if !trimmed.is_empty() {
                                    out.push(trimmed.to_owned());
                                }
                            }
                        }
                        LinearValue::NotRecorded { .. } => {
                            out.push(NOT_RECORDED.to_owned());
                        }
                        _ => {}
                    }
                }
            }
        }
        out
    }
}

impl fmt::Display for LinearScreen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_text())
    }
}
