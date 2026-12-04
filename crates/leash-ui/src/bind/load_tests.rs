//! Tests of the screen loader: the real Pack screen loads, and planted faults are refused,
//! each by the entry it is in.

use super::engine::{Follow, Formatted, Formatters};
use super::load::{Fault, Screen};
use serde_json::Value as Json;

const PACK_SCENE: &str = include_str!("../../../../screens/pack/pack.scene.json");
const PACK_PACK: &str = include_str!("../../../../screens/pack/pack.pack.json");
const PACK_MAP: &str = include_str!("../../../../screens/pack/pack.bind.toml");
const AGENT_SCENE: &str = include_str!("../../../../screens/agent/agent.scene.json");
const AGENT_PACK: &str = include_str!("../../../../screens/agent/agent.pack.json");
const AGENT_MAP: &str = include_str!("../../../../screens/agent/agent.bind.toml");

/// Formatters by the names the maps in these tests use. What they give does not matter here.
fn formatters() -> Formatters {
    let mut formatters = Formatters::stock();
    for name in [
        "trail",
        "clock_now",
        "address",
        "draft",
        "mast_pack",
        "spend_today",
        "ledger_rest",
        "score_title",
        "axis_times",
        "moment_title",
        "moment_lines",
        "lens_title",
        "lens_head",
        "lens_files",
        "lens_procs",
        "lens_cause",
        "lens_proof",
        "sessions_head",
        "feed_tabs",
        "sess_cell",
        "lane_bar",
        "lane_ident",
        "lane_runs",
        "lane_marks",
        "spark_points",
        "lane_dim_ink",
        "lane_tokens",
        "agent_ident",
        "agent_where",
        "context_line",
        "spend_line",
        "grade_counts",
        "mind_filter",
        "hands_filter",
        "world_filter",
    ] {
        formatters.add(name, |_, _| Ok(Formatted::Field(Json::Null)));
    }
    for name in [
        "feed_row",
        "mind_row",
        "hands_row",
        "world_row",
        "terminal_line",
        "plan_row",
        "link_row",
        "hold_row",
        "hold_row_two",
    ] {
        formatters.add_row(name, |_, _, _| Ok(Vec::new()));
    }
    formatters
}

/// A small screen: a column, a text effect and a label; a pack with one template.
const SCENE: &str = r#"{"size":[40,10],"steps":[
{"op":"define","path":"/view/columns","value":40},
{"op":"paint","id":"haze","kind":"palette"},
{"op":"box","id":"lanes","kind":"column"},
{"op":"text-effect","id":"feed","parent":"lanes","text":"sample"},
{"op":"label","id":"title","parent":"lanes","text":"sample"},
{"op":"style-rule","id":1,"selector":{"op":"box","id":"lanes"},"style":{},"whenExpression":true}
]}"#;
const PACK: &str = r#"{"format":"nocturne.pack.v1","name":"p","title":"P","version":"1","description":"d","components":[
{"name":"lane","title":"Lane","description":"d","size":[40,2],"params":{"slot":{"default":0,"help":"position"}},
 "commands":[{"op":"box","id":"$id"},{"op":"text-effect","id":"$id-who","parent":"$id"},{"op":"plot","id":"$id-spark","parent":"$id"}]}]}"#;
const MAP: &str = r#"
[query.overview]
ask = "PackOverview"
[query.lanes]
ask = "PackLanes"
window = "$lanes_window"
[query.hands]
ask = "Feed"

[[bind]]
element = "title"
field = "text"
from = "overview.name"

[[repeat]]
template = "lane"
into = "lanes"
over = "lanes"
  [[repeat.bind]]
  part = "who"
  field = "text"
  from = ". | lane_ident"
  [[repeat.bind]]
  field = "role"
  from = ".role"
  empty = "lane"

[[text]]
element = "feed"
over = "hands"
format = "feed_row"
"#;

fn faults(scene: &str, pack: Option<&str>, map: &str) -> Vec<String> {
    match Screen::load(scene, pack, map, &formatters()) {
        Ok(_) => panic!("the screen loaded, and it should not have"),
        Err(faults) => faults.iter().map(Fault::to_string).collect(),
    }
}

/// The small map with one piece of text replaced, and the faults that gives.
fn planted(old: &str, new: &str) -> Vec<String> {
    assert!(MAP.contains(old), "the small map has no `{old}` to replace");
    faults(SCENE, Some(PACK), &MAP.replacen(old, new, 1))
}

#[test]
fn the_small_screen_loads_with_every_op_resolved_from_its_document_and_pack() {
    let screen =
        Screen::load(SCENE, Some(PACK), MAP, &formatters()).expect("the small screen is sound");
    assert_eq!(screen.size, (40, 10));
    assert_eq!(screen.steps.len(), 6);
    assert_eq!(
        screen.queries.keys().collect::<Vec<_>>(),
        ["hands", "lanes", "overview"]
    );
    assert_eq!(
        screen.queries["lanes"].window.as_deref(),
        Some("$lanes_window")
    );
    assert_eq!(
        (
            screen.map.binds[0].element.as_str(),
            screen.map.binds[0].op.as_str()
        ),
        ("title", "label")
    );
    let repeat = &screen.map.repeats[0];
    assert_eq!(
        (
            repeat.template.as_str(),
            repeat.into.as_str(),
            repeat.over.as_str()
        ),
        ("lane", "lanes", "lanes")
    );
    let parts: Vec<(&str, &str)> = repeat
        .binds
        .iter()
        .map(|bind| (bind.part.as_str(), bind.op.as_str()))
        .collect();
    assert_eq!(
        parts,
        [("who", "text-effect"), ("", "box")],
        "a bind with no part is on the template's root"
    );
    assert_eq!(
        (
            screen.map.texts[0].element.as_str(),
            screen.map.texts[0].follow
        ),
        ("feed", Follow::End)
    );
    assert_eq!(screen.pack.as_deref(), Some(PACK));
}

#[test]
fn the_pack_screen_as_committed_loads() {
    let screen = Screen::load(PACK_SCENE, Some(PACK_PACK), PACK_MAP, &formatters()).unwrap_or_else(
        |faults| {
            panic!(
                "screens/pack does not load:\n{}",
                faults
                    .iter()
                    .map(Fault::to_string)
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        },
    );
    assert_eq!(screen.size, (160, 48));
    let lanes = &screen.map.repeats[0];
    let ops: Vec<(&str, &str, &str)> = lanes
        .binds
        .iter()
        .map(|bind| (bind.part.as_str(), bind.field.as_str(), bind.op.as_str()))
        .collect();
    assert_eq!(
        ops,
        [
            ("bar", "text", "text-effect"),
            ("who", "text", "text-effect"),
            ("runs", "text", "text-effect"),
            ("marks", "text", "text-effect"),
            ("spark", "data", "plot"),
            ("spark", "foreground", "plot"),
            ("toks", "text", "text-effect")
        ]
    );
    let scalars: Vec<(&str, &str, &str)> = screen
        .map
        .binds
        .iter()
        .map(|bind| (bind.element.as_str(), bind.field.as_str(), bind.op.as_str()))
        .collect();
    assert_eq!(
        scalars,
        [
            ("mast-trail", "text", "text-effect"),
            ("mast-clock", "text", "label"),
            ("composer-to", "text", "text-effect"),
            ("composer-draft", "text", "text-effect"),
            ("mast-pack", "text", "text-effect"),
            ("mast-cost", "text", "text-effect"),
            ("mast-ledger-seq", "text", "text-effect"),
            ("mast-ledger-rest", "text", "text-effect"),
            ("axis-times", "text", "text-effect"),
            ("score", "title", "panel"),
            ("moment", "title", "panel"),
            ("moment-lines", "text", "text-effect"),
            ("lens", "title", "panel"),
            ("lens-head", "text", "text-effect"),
            ("lens-files", "text", "text-effect"),
            ("lens-procs", "text", "text-effect"),
            ("lens-cause", "text", "text-effect"),
            ("lens-proof", "text", "text-effect")
        ],
        "each scalar's op is read from the document"
    );
    let quiet: Vec<&str> = screen
        .map
        .binds
        .iter()
        .filter(|bind| bind.quiet_gap)
        .map(|bind| bind.element.as_str())
        .collect();
    assert_eq!(
        quiet,
        ["mast-ledger-seq", "lens-procs", "lens-proof"],
        "every query keeps one voice to say `not recorded yet`; these are the second readers"
    );
    let holds: Vec<(&str, &str)> = screen
        .map
        .texts
        .iter()
        .map(|block| (block.element.as_str(), block.over.as_str()))
        .collect();
    assert_eq!(holds, [("hold-line", "holds"), ("hold-two", "holds")]);
}

#[test]
fn a_query_whose_every_voice_is_quiet_is_refused() {
    // r24, note N1: were every text binding on a query `gap = "quiet"`, an unrecorded
    // surface would show nothing at all, silently. The loader keeps one voice a query.
    let map = r#"
[query.overview]
ask = "PackOverview"
[[bind]]
element = "title"
field = "text"
from = "overview.name"
gap = "quiet"
[[bind]]
element = "feed"
field = "text"
from = "overview.summary"
gap = "quiet"
"#;
    assert_eq!(
        faults(SCENE, Some(PACK), map),
        ["the map: every text binding on `overview` is `gap = \"quiet\"`; were the surface not recorded, nothing would say so"]
    );
    // One voice is enough, and a text block speaks for its own collection.
    let voiced = map.replacen("gap = \"quiet\"\n[[bind]]", "[[bind]]", 1);
    Screen::load(SCENE, Some(PACK), &voiced, &formatters()).expect("a query with one voice loads");
}

#[test]
fn the_agent_screen_as_committed_loads() {
    let screen = Screen::load(AGENT_SCENE, Some(AGENT_PACK), AGENT_MAP, &formatters())
        .unwrap_or_else(|faults| {
            panic!(
                "screens/agent does not load:\n{}",
                faults
                    .iter()
                    .map(Fault::to_string)
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        });
    assert_eq!(screen.size, (160, 48));
    // The session strip is the screen's one list: a horizontal repeat, because the
    // document made its box a row.
    let strip = &screen.map.repeats[0];
    assert_eq!(
        (
            strip.template.as_str(),
            strip.into.as_str(),
            strip.over.as_str(),
            strip.across
        ),
        ("sess", "sessions-row", "sessions", true)
    );
    let blocks: Vec<(&str, &str, Follow)> = screen
        .map
        .texts
        .iter()
        .map(|block| (block.element.as_str(), block.over.as_str(), block.follow))
        .collect();
    assert_eq!(
        blocks,
        [
            ("mind-list", "mind", Follow::End),
            ("hands-list", "hands", Follow::End),
            ("world-list", "world", Follow::End),
            ("term-lines", "terminal", Follow::End),
            ("plan-lines", "plan", Follow::Start),
            ("links-lines", "linked", Follow::Start)
        ]
    );
    let bar: Vec<(&str, &str)> = screen
        .map
        .binds
        .iter()
        .filter(|bind| bind.element == "who-ctx-bar")
        .map(|bind| (bind.field.as_str(), bind.op.as_str()))
        .collect();
    assert_eq!(bar, [("value", "progress"), ("maximum", "progress")]);
}

#[test]
fn a_binding_to_what_the_document_or_the_map_does_not_have_is_refused_by_its_entry() {
    assert_eq!(
        planted("element = \"title\"", "element = \"heading\""),
        ["bind 1 (heading.text): the document has no element `heading`"]
    );
    assert_eq!(
        planted("element = \"title\"", "element = \"haze\""),
        ["bind 1 (haze.text): the document has no element `haze`"],
        "a resource is not an element"
    );
    assert_eq!(
        planted("from = \"overview.name\"", "from = \"summary.name\""),
        ["bind 1 (title.text): reads `summary`, which the map does not declare as a query"]
    );
    assert_eq!(
        planted(
            "from = \"overview.name\"",
            "from = \"overview.name | shout\""
        ),
        ["bind 1 (title.text): there is no formatter `shout`"]
    );
    assert_eq!(
        planted("from = \"overview.name\"", "from = \"overview.name + 1\""),
        ["bind 1 (title.text): `from` is refused at character 9: after `.` comes a field name or a list position"]
    );
    assert_eq!(
        planted("from = \"overview.name\"", "from = \".name\""),
        ["bind 1 (title.text): `.` is the row of a repeat, and this entry is not in one"]
    );
}

#[test]
fn a_repeat_that_does_not_fit_its_document_or_pack_is_refused_by_its_entry() {
    assert_eq!(
        planted("template = \"lane\"", "template = \"row\""),
        ["repeat 1 (row): the pack has no template `row`"]
    );
    assert_eq!(
        planted("into = \"lanes\"", "into = \"list\""),
        ["repeat 1 (lane): goes into `list`, which the document does not have"]
    );
    assert_eq!(
        planted("into = \"lanes\"", "into = \"title\""),
        ["repeat 1 (lane): goes into `title`, which is a label; slots are the children of a box"]
    );
    assert_eq!(
        planted("over = \"lanes\"", "over = \"agents\""),
        ["repeat 1 (lane): is over `agents`, which the map does not declare as a query"]
    );
    assert_eq!(
        planted("part = \"who\"", "part = \"name\""),
        ["repeat 1 (lane), bind 1 (name.text): the template has no part `name`"]
    );
    assert_eq!(
        planted("from = \". | lane_ident\"", "from = \". | nonesuch\""),
        ["repeat 1 (lane), bind 1 (who.text): there is no formatter `nonesuch`"]
    );
    assert_eq!(
        faults(SCENE, None, MAP),
        ["repeat 1 (lane): the screen has no pack, so it has no templates"]
    );
    assert_eq!(
        faults(SCENE, Some(&PACK.replace("\"params\":{\"slot\":{\"default\":0,\"help\":\"position\"}},", "")), MAP),
        ["the pack: template `lane` has no `slot` parameter; every template is told its position"]
    );
}

#[test]
fn a_text_block_that_is_not_on_a_text_effect_or_has_no_formatter_is_refused_by_its_entry() {
    assert_eq!(
        planted("element = \"feed\"", "element = \"title\""),
        [
            "text 1 (title): `title` is a label; a text block is a text-effect",
            "the map: `title.text` is bound 2 times"
        ]
    );
    assert_eq!(
        planted("element = \"feed\"", "element = \"gone\""),
        ["text 1 (gone): the document has no element `gone`"]
    );
    assert_eq!(
        planted("format = \"feed_row\"", "format = \"rows\""),
        ["text 1 (feed): there is no row formatter `rows`"]
    );
    assert_eq!(
        planted("over = \"hands\"", "over = \"world\""),
        ["text 1 (feed): is over `world`, which the map does not declare as a query"]
    );
    assert_eq!(
        planted(
            "format = \"feed_row\"",
            "format = \"feed_row\"\nfollow = \"middle\""
        ),
        ["text 1 (feed): `follow` is `end` or `start`, not `middle`"]
    );
    let top = Screen::load(
        SCENE,
        Some(PACK),
        &MAP.replace(
            "format = \"feed_row\"",
            "format = \"feed_row\"\nfollow = \"start\"",
        ),
        &formatters(),
    )
    .unwrap();
    assert_eq!(top.map.texts[0].follow, Follow::Start);
}

#[test]
fn every_fault_is_reported_not_only_the_first() {
    let map = MAP
        .replace("element = \"title\"", "element = \"heading\"")
        .replace("part = \"who\"", "part = \"name\"")
        .replace("format = \"feed_row\"", "format = \"rows\"");
    assert_eq!(
        faults(SCENE, Some(PACK), &map),
        [
            "bind 1 (heading.text): the document has no element `heading`",
            "repeat 1 (lane), bind 1 (name.text): the template has no part `name`",
            "text 1 (feed): there is no row formatter `rows`"
        ]
    );
}

#[test]
fn a_map_with_a_key_the_loader_does_not_know_or_no_query_name_is_refused() {
    let unknown = planted(
        "field = \"text\"\nfrom = \"overview.name\"",
        "field = \"text\"\nfrom = \"overview.name\"\narrive = \"departure-board\"",
    );
    assert_eq!(unknown.len(), 1);
    assert!(
        unknown[0].starts_with("the map: unknown field `arrive`"),
        "{unknown:?}"
    );
    assert!(faults(SCENE, Some(PACK), "this is not a map")[0].starts_with("the map: "));
    assert_eq!(
        planted("[query.hands]\nask = \"Feed\"", "[query.Hands]\nask = \"\""),
        [
            "query `Hands`: a query's name is a lowercase letter, then letters, digits or `_`",
            "query `Hands`: `ask` names the Live API query and is empty",
            "text 1 (feed): is over `hands`, which the map does not declare as a query"
        ]
    );
}

#[test]
fn a_document_or_pack_that_is_not_what_it_should_be_is_refused() {
    assert!(faults("{", Some(PACK), "")[0].starts_with("the document: is not JSON"));
    assert_eq!(
        faults("{}", None, ""),
        [
            "the document: has no `size` of [columns, rows]",
            "the document: has no `steps`"
        ]
    );
    assert_eq!(
        faults(r#"{"size":[40,10],"steps":[{"id":"x"}]}"#, None, ""),
        ["the document: step 1 has no `op`"]
    );
    assert!(faults(SCENE, Some("["), "")[0].starts_with("the pack: is not JSON"));
    assert_eq!(
        faults(SCENE, Some("{}"), ""),
        ["the pack: has no components"]
    );
    // A screen with nothing bound is a screen: a document alone loads.
    assert!(Screen::load(SCENE, None, "", &formatters()).is_ok());
}

#[test]
fn a_binding_to_a_field_that_is_not_text_must_say_what_is_empty_and_a_text_binding_must_not() {
    // Review r7, finding 1.
    assert_eq!(
        planted("field = \"text\"\nfrom = \"overview.name\"", "field = \"value\"\nfrom = \"overview.name\""),
        ["bind 1 (title.value): binds `value`, which is not text, and does not say what it takes when there is no value: add `empty = …`"]
    );
    assert_eq!(
        planted("  empty = \"lane\"\n", ""),
        ["repeat 1 (lane), bind 2 (.role): binds `role`, which is not text, and does not say what it takes when there is no value: add `empty = …`"]
    );
    assert_eq!(
        planted("from = \"overview.name\"", "from = \"overview.name\"\nempty = \"\""),
        ["bind 1 (title.text): a `text` field is blank when there is no value; `empty` is for other fields"]
    );
    let screen =
        Screen::load(SCENE, Some(PACK), MAP, &formatters()).expect("the small screen is sound");
    assert_eq!(
        screen.map.repeats[0].binds[1].empty,
        Some(Json::String("lane".into()))
    );
    assert_eq!(screen.map.binds[0].empty, None);
}

#[test]
fn a_field_bound_twice_in_one_part_of_a_repeat_is_refused() {
    // Review r7, finding 4.
    let twice = "  [[repeat.bind]]\n  part = \"who\"\n  field = \"text\"\n  from = \".name\"\n  [[repeat.bind]]\n  field = \"role\"";
    assert_eq!(
        planted("  [[repeat.bind]]\n  field = \"role\"", twice),
        ["repeat 1 (lane): `who.text` is bound 2 times"]
    );
}

#[test]
fn a_window_that_is_not_a_view_variable_is_refused() {
    // Review r7, finding 7.
    for wrong in ["lanes window", "lanes_window", "$", "$Lanes"] {
        assert_eq!(
            planted("window = \"$lanes_window\"", &format!("window = \"{wrong}\"")),
            [format!("query `lanes`: `window` names a view variable, as `$name`, and `{wrong}` is not one")]
        );
    }
}
