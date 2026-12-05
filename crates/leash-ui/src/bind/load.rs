//! Loading a screen: its document, its pack of templates and its binding map, checked
//! against each other before anything is drawn.
//!
//! A screen that loads cannot name an element its document lacks, a template its pack
//! lacks, a query it did not declare or a formatter that does not exist. Every fault is
//! reported, each with the entry it is in, so a map is fixed in one pass.
//!
//! What is checked here needs only the three files. Two further checks need more and are
//! made where that is at hand: that a bound field exists on its element's op (the scene's
//! own vocabulary, through the host), and that a path exists in its query's rows (the Live
//! API's types).

use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;
use serde_json::Value as Json;

use super::engine::{Bind, BindMap, Follow, Formatters, PartBind, Repeat, TextBlock};
use super::path::{From, Origin};

/// A query a screen depends on, as its map declares it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryDecl {
    /// The Live API query's name.
    pub ask: String,
    /// The view variable that holds this query's window, for a windowed query.
    pub window: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MapFile {
    #[serde(default)]
    query: BTreeMap<String, QueryDecl>,
    #[serde(default)]
    bind: Vec<BindEntry>,
    #[serde(default)]
    repeat: Vec<RepeatEntry>,
    #[serde(default)]
    text: Vec<TextEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BindEntry {
    element: String,
    field: String,
    from: String,
    #[serde(default)]
    empty: Option<toml::Value>,
    #[serde(default)]
    reads: Vec<String>,
    /// `gap = "quiet"`: stay blank where the surface is not recorded, instead of saying so.
    /// For a panel's secondary bindings; one binding a panel still says it (rule 10).
    #[serde(default)]
    gap: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepeatEntry {
    template: String,
    into: String,
    over: String,
    #[serde(default)]
    bind: Vec<PartEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartEntry {
    #[serde(default)]
    part: String,
    field: String,
    from: String,
    #[serde(default)]
    empty: Option<toml::Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TextEntry {
    element: String,
    over: String,
    format: String,
    #[serde(default)]
    follow: Option<String>,
    #[serde(default)]
    reads: Vec<String>,
}

/// One thing wrong with a screen's files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// Where: `the document`, `the pack`, `the map`, or an entry such as `bind 3 (mast-seq.text)`.
    pub at: String,
    pub why: String,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.at, self.why)
    }
}

/// A screen, loaded and checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// The design size of the document.
    pub size: (u32, u32),
    /// The document's commands, in order.
    pub steps: Vec<Json>,
    /// The pack of templates, as it is registered with the scene. `None` when there is none.
    pub pack: Option<String>,
    /// The queries the screen depends on, by the name its bindings use.
    pub queries: BTreeMap<String, QueryDecl>,
    pub map: BindMap,
}

/// The ops whose ids are not elements: resources and the value layer.
const NOT_ELEMENTS: [&str; 12] = [
    "define",
    "set",
    "bind",
    "style-rule",
    "trigger",
    "schedule",
    "paint",
    "material",
    "palette",
    "art",
    "font",
    "place",
];

impl Screen {
    /// Load a screen from its files' text. Every fault is returned, not only the first.
    pub fn load(
        document: &str,
        pack: Option<&str>,
        map: &str,
        formatters: &Formatters,
    ) -> Result<Screen, Vec<Fault>> {
        let mut faults = Vec::new();
        let mut fault = |at: &str, why: String| {
            faults.push(Fault {
                at: at.to_string(),
                why,
            })
        };

        // The document: its size, its steps, the op of every element, and each box's kind.
        let mut size = (0, 0);
        let mut steps = Vec::new();
        let mut elements: BTreeMap<String, String> = BTreeMap::new();
        let mut box_kinds: BTreeMap<String, String> = BTreeMap::new();
        match serde_json::from_str::<Json>(document) {
            Err(error) => fault("the document", format!("is not JSON: {error}")),
            Ok(json) => {
                match json["size"].as_array().map(|s| {
                    (
                        s.first().and_then(Json::as_u64),
                        s.get(1).and_then(Json::as_u64),
                    )
                }) {
                    Some((Some(columns), Some(rows))) if columns > 0 && rows > 0 => {
                        size = (columns as u32, rows as u32)
                    }
                    _ => fault("the document", "has no `size` of [columns, rows]".into()),
                }
                match json["steps"].as_array() {
                    None => fault("the document", "has no `steps`".into()),
                    Some(found) => {
                        for (index, step) in found.iter().enumerate() {
                            let (Some(op), id) = (step["op"].as_str(), step["id"].as_str()) else {
                                fault("the document", format!("step {} has no `op`", index + 1));
                                continue;
                            };
                            if let (Some(id), false) = (id, NOT_ELEMENTS.contains(&op)) {
                                elements
                                    .entry(id.to_string())
                                    .or_insert_with(|| op.to_string());
                                if op == "box" {
                                    if let Some(kind) = step["kind"].as_str() {
                                        box_kinds
                                            .entry(id.to_string())
                                            .or_insert_with(|| kind.to_string());
                                    }
                                }
                            }
                        }
                        steps = found.clone();
                    }
                }
            }
        }

        // The pack: each template's parts and their ops. The root part is "".
        let mut templates: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        if let Some(pack) = pack {
            match serde_json::from_str::<Json>(pack) {
                Err(error) => fault("the pack", format!("is not JSON: {error}")),
                Ok(json) => {
                    for component in json["components"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or(&[])
                    {
                        let Some(name) = component["name"].as_str() else {
                            continue;
                        };
                        let mut parts = BTreeMap::new();
                        for command in component["commands"]
                            .as_array()
                            .map(Vec::as_slice)
                            .unwrap_or(&[])
                        {
                            if let (Some(op), Some(id)) =
                                (command["op"].as_str(), command["id"].as_str())
                            {
                                if let Some(part) = id.strip_prefix("$id") {
                                    parts.insert(
                                        part.trim_start_matches('-').to_string(),
                                        op.to_string(),
                                    );
                                }
                            }
                        }
                        if component["params"].get("slot").is_none() {
                            fault("the pack", format!("template `{name}` has no `slot` parameter; every template is told its position"));
                        }
                        templates.insert(name.to_string(), parts);
                    }
                    if templates.is_empty() {
                        fault("the pack", "has no components".into());
                    }
                }
            }
        }

        // The map.
        let file = match toml::from_str::<MapFile>(map) {
            Ok(file) => file,
            Err(error) => {
                fault("the map", error.message().to_string());
                return Err(faults);
            }
        };
        for (name, query) in &file.query {
            if !is_word(name) {
                fault(
                    &format!("query `{name}`"),
                    "a query's name is a lowercase letter, then letters, digits or `_`".into(),
                );
            }
            // A window is a view variable; anything else would be read as one and never found.
            if let Some(window) = query.window.as_deref() {
                if !window.strip_prefix('$').is_some_and(is_word) {
                    fault(
                        &format!("query `{name}`"),
                        format!(
                            "`window` names a view variable, as `$name`, and `{window}` is not one"
                        ),
                    );
                }
            }
            if query.ask.is_empty() {
                fault(
                    &format!("query `{name}`"),
                    "`ask` names the Live API query and is empty".into(),
                );
            }
        }
        // A `from`, parsed and checked against the declared queries and the formatters.
        let read =
            |at: &str, text: &str, in_repeat: bool, faults: &mut Vec<Fault>| -> Option<From> {
                let mut fault = |why: String| {
                    faults.push(Fault {
                        at: at.to_string(),
                        why,
                    })
                };
                let from = match From::parse(text) {
                    Ok(from) => from,
                    Err(error) => {
                        fault(format!("`from` is refused {error}"));
                        return None;
                    }
                };
                match &from.origin {
                    Origin::Query(name) if !file.query.contains_key(name) => fault(format!(
                        "reads `{name}`, which the map does not declare as a query"
                    )),
                    Origin::Row if !in_repeat => {
                        fault("`.` is the row of a repeat, and this entry is not in one".into())
                    }
                    _ => {}
                }
                if let Some(name) = from
                    .formatter
                    .as_ref()
                    .filter(|name| formatters.get(name).is_none())
                {
                    fault(format!("there is no formatter `{name}`"));
                }
                Some(from)
            };

        let mut out = BindMap::default();
        for (index, entry) in file.bind.iter().enumerate() {
            let at = format!("bind {} ({}.{})", index + 1, entry.element, entry.field);
            let from = read(&at, &entry.from, false, &mut faults);
            match elements.get(&entry.element) {
                None => faults.push(Fault {
                    at,
                    why: format!("the document has no element `{}`", entry.element),
                }),
                Some(op) => {
                    let quiet_gap = match entry.gap.as_deref() {
                        None => false,
                        Some("quiet") if entry.field == "text" => true,
                        Some("quiet") => {
                            faults.push(Fault {
                                at: at.clone(),
                                why: format!(
                                    "`gap` is for a `text` field; `{}` takes `empty` where the surface is not recorded",
                                    entry.field
                                ),
                            });
                            false
                        }
                        Some(other) => {
                            faults.push(Fault {
                                at: at.clone(),
                                why: format!("`gap` is `quiet` or absent, not `{other}`"),
                            });
                            false
                        }
                    };
                    if let Some(from) = from {
                        out.binds.push(Bind {
                            element: entry.element.clone(),
                            op: op.clone(),
                            field: entry.field.clone(),
                            from,
                            empty: empty_of(&at, &entry.field, &entry.empty, &mut faults),
                            reads: entry.reads.clone(),
                            quiet_gap,
                        });
                        for name in entry
                            .reads
                            .iter()
                            .filter(|name| !file.query.contains_key(*name))
                        {
                            faults.push(Fault { at: at.clone(), why: format!("also reads `{name}`, which the map does not declare as a query") });
                        }
                    }
                }
            }
        }
        for (index, entry) in file.repeat.iter().enumerate() {
            let at = format!("repeat {} ({})", index + 1, entry.template);
            let mut fault = |why: String| {
                faults.push(Fault {
                    at: at.clone(),
                    why,
                })
            };
            if !file.query.contains_key(&entry.over) {
                fault(format!(
                    "is over `{}`, which the map does not declare as a query",
                    entry.over
                ));
            }
            let mut across = false;
            match elements.get(&entry.into).map(String::as_str) {
                None => fault(format!(
                    "goes into `{}`, which the document does not have",
                    entry.into
                )),
                // The document owns layout: a row box stands its slots side by side.
                Some("box") => {
                    across = box_kinds.get(&entry.into).map(String::as_str) == Some("row")
                }
                Some(op) => fault(format!(
                    "goes into `{}`, which is a {op}; slots are the children of a box",
                    entry.into
                )),
            }
            let parts = templates.get(&entry.template);
            if parts.is_none() {
                fault(match pack {
                    Some(_) => format!("the pack has no template `{}`", entry.template),
                    None => "the screen has no pack, so it has no templates".into(),
                });
            }
            let mut binds = Vec::new();
            for (number, bind) in entry.bind.iter().enumerate() {
                let at = format!("{at}, bind {} ({}.{})", number + 1, bind.part, bind.field);
                let from = read(&at, &bind.from, true, &mut faults);
                match parts.map(|parts| parts.get(&bind.part)) {
                    Some(None) => faults.push(Fault {
                        at,
                        why: format!("the template has no part `{}`", bind.part),
                    }),
                    Some(Some(op)) => {
                        if let Some(from) = from {
                            binds.push(PartBind {
                                part: bind.part.clone(),
                                op: op.clone(),
                                field: bind.field.clone(),
                                from,
                                empty: empty_of(&at, &bind.field, &bind.empty, &mut faults),
                            });
                        }
                    }
                    None => {}
                }
            }
            // Two entries writing one field of one part would fight every frame.
            let mut written: BTreeMap<(&str, &str), usize> = BTreeMap::new();
            for bind in &entry.bind {
                *written
                    .entry((bind.part.as_str(), bind.field.as_str()))
                    .or_default() += 1;
            }
            for ((part, field), count) in written {
                if count > 1 {
                    faults.push(Fault {
                        at: at.clone(),
                        why: format!("`{part}.{field}` is bound {count} times"),
                    });
                }
            }
            out.repeats.push(Repeat {
                template: entry.template.clone(),
                into: entry.into.clone(),
                over: entry.over.clone(),
                binds,
                across,
            });
        }
        for (index, entry) in file.text.iter().enumerate() {
            let at = format!("text {} ({})", index + 1, entry.element);
            let mut fault = |why: String| {
                faults.push(Fault {
                    at: at.clone(),
                    why,
                })
            };
            if !file.query.contains_key(&entry.over) {
                fault(format!(
                    "is over `{}`, which the map does not declare as a query",
                    entry.over
                ));
            }
            match elements.get(&entry.element).map(String::as_str) {
                None => fault(format!("the document has no element `{}`", entry.element)),
                Some("text-effect") => {}
                Some(op) => fault(format!(
                    "`{}` is a {op}; a text block is a text-effect",
                    entry.element
                )),
            }
            if formatters.get_row(&entry.format).is_none() {
                fault(format!("there is no row formatter `{}`", entry.format));
            }
            let follow = match entry.follow.as_deref() {
                None | Some("end") => Follow::End,
                Some("start") => Follow::Start,
                Some(other) => {
                    fault(format!("`follow` is `end` or `start`, not `{other}`"));
                    Follow::End
                }
            };
            for name in entry
                .reads
                .iter()
                .filter(|name| !file.query.contains_key(*name))
            {
                fault(format!(
                    "also reads `{name}`, which the map does not declare as a query"
                ));
            }
            out.texts.push(TextBlock {
                element: entry.element.clone(),
                over: entry.over.clone(),
                formatter: entry.format.clone(),
                follow,
                reads: entry.reads.clone(),
            });
        }
        // Two entries writing one field would fight every frame.
        let mut written: BTreeMap<(String, String), usize> = BTreeMap::new();
        for bind in &out.binds {
            *written
                .entry((bind.element.clone(), bind.field.clone()))
                .or_default() += 1;
        }
        for block in &out.texts {
            *written
                .entry((block.element.clone(), "text".into()))
                .or_default() += 1;
        }
        for ((element, field), count) in written {
            if count > 1 {
                faults.push(Fault {
                    at: "the map".into(),
                    why: format!("`{element}.{field}` is bound {count} times"),
                });
            }
        }
        // Every query some text reads keeps one voice (rule 10): were every text binding
        // on a query quiet, an unrecorded surface would show nothing at all, silently. A
        // text block speaks for its collection and is never quiet.
        let mut voiced: BTreeMap<&str, bool> = BTreeMap::new();
        for bind in &out.binds {
            if bind.field == "text" {
                if let Origin::Query(name) = &bind.from.origin {
                    let voice = voiced.entry(name.as_str()).or_default();
                    *voice = *voice || !bind.quiet_gap;
                }
            }
        }
        for block in &out.texts {
            voiced.insert(block.over.as_str(), true);
        }
        for (name, voice) in voiced {
            if !voice {
                faults.push(Fault {
                    at: "the map".into(),
                    why: format!(
                        "every text binding on `{name}` is `gap = \"quiet\"`; were the surface not recorded, nothing would say so"
                    ),
                });
            }
        }

        if faults.is_empty() {
            Ok(Screen {
                size,
                steps,
                pack: pack.map(str::to_string),
                queries: file.query,
                map: out,
            })
        } else {
            Err(faults)
        }
    }
}

/// What a binding says its field takes when there is no value. A field that is not `text`
/// must say; a `text` field is blank and must not.
fn empty_of(
    at: &str,
    field: &str,
    empty: &Option<toml::Value>,
    faults: &mut Vec<Fault>,
) -> Option<Json> {
    let mut fault = |why: String| {
        faults.push(Fault {
            at: at.to_string(),
            why,
        })
    };
    match (field == "text", empty) {
        (true, None) => None,
        (true, Some(_)) => {
            fault(
                "a `text` field is blank when there is no value; `empty` is for other fields"
                    .into(),
            );
            None
        }
        (false, None) => {
            fault(format!(
                "binds `{field}`, which is not text, and does not say what it takes when there is no value: add `empty = …`"
            ));
            None
        }
        (false, Some(value)) => match serde_json::to_value(value) {
            Ok(json) => Some(json),
            Err(error) => {
                fault(format!("`empty` cannot be given to the scene: {error}"));
                None
            }
        },
    }
}

fn is_word(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}
