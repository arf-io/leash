//! The Pack screen's formatters: a lane's row and the pack's overview, as the fields the
//! Pack document's elements take.
//!
//! Each is a pure function of a store value and the view. What they draw, glyph for glyph and
//! ink for ink, is the mock Pack screen's (design/mock/s01_pack.py); the golden frames hold
//! them to it.

use serde_json::{json, Value as Json};

use leash_model::Kind;

use super::{fit, identity, ink, int, list, mark_of, state_ink, text};
use crate::bind::engine::{Count, Formatted, Formatters, View};
use crate::bind::rich::{Line, Segment};
use crate::store::Value;
use crate::tokens::{GradeToken, KindToken, LEASH_PALETTE as P};

/// Add the Pack screen's formatters.
pub fn add_to(formatters: &mut Formatters) {
    formatters.add("mast_pack", mast_pack);
    formatters.add("spend_today", spend_today);
    formatters.add("score_title", score_title);
    formatters.add("lane_bar", lane_bar);
    formatters.add("lane_ident", lane_ident);
    formatters.add("lane_runs", lane_runs);
    formatters.add("lane_marks", lane_marks);
    formatters.add("spark_points", spark_points);
    formatters.add("lane_dim_ink", lane_dim_ink);
    formatters.add("lane_tokens", lane_tokens);
}

/// Whether the lane being formatted is the selected one. A lane's key is its agent's id.
fn selected(view: &View<'_>) -> bool {
    view.row_is("selected")
}

fn lines(lines: Vec<Line>) -> Result<Formatted, String> {
    Ok(Formatted::Lines(lines))
}

/// `7 agents  5 live  ⚑ 1`: how many, how many live, how many holds wait on the operator.
/// Holds are a query of their own; while the daemon does not record them the flag is a gap,
/// not a zero.
fn mast_pack(overview: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let flag = KindToken::Hold.mark();
    let holds = match view.count("holds") {
        Count::Rows(0) => Segment::ink(&format!("{flag} 0"), ink(P.dim)),
        Count::Rows(open) => Segment::ink(&format!("{flag} {open}"), ink(P.rose)),
        Count::NotRecorded | Count::Nothing => Segment::ink(
            &format!("{flag} {}", GradeToken::Gap.mark()),
            ink(GradeToken::Gap.ink(&P)),
        ),
    };
    lines(vec![vec![
        Segment::ink(&int(overview, "agents")?.to_string(), ink(P.bright)),
        Segment::ink(" agents  ", ink(P.dim)),
        Segment::ink(&int(overview, "live_agents")?.to_string(), ink(P.mint)),
        Segment::ink(" live  ", ink(P.dim)),
        holds,
    ]])
}

/// `$35.07 today`, from a cost. One the daemon estimated, where the harness reported none,
/// is marked as an estimate.
fn spend_today(cost: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let cents = int(cost, "usd_micros")? / 10_000;
    let sign = match text(cost, "kind")? {
        "reported" => "$",
        "estimated" => "≈$",
        other => return Err(format!("`{other}` is not a kind of cost")),
    };
    lines(vec![vec![
        Segment::ink(sign, ink(P.dim)),
        Segment::ink(
            &format!("{}.{:02}", cents / 100, cents % 100),
            ink(P.bright),
        ),
        Segment::ink(" today", ink(P.dim)),
    ]])
}

/// The Score's title: how many lanes, and how long a mark stands for. When the window shows
/// fewer lanes than there are it says how many of how many, so a list that is cut is never
/// read as the whole pack.
fn score_title(lanes: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let total = int(lanes, "total")?;
    let shown = view
        .shown("lanes")
        .and_then(|shown| i64::try_from(shown).ok())
        .unwrap_or(total);
    let how_many = if shown < total {
        format!("{shown} of {total} lanes")
    } else {
        format!("{total} lanes")
    };
    let Some(Value::Int(seconds)) = view.get("score_bucket_s") else {
        return Err("the view has no `score_bucket_s`; the Score's window is not known".into());
    };
    Ok(Formatted::Field(json!({
        "text": format!(" SCORE · {how_many} · {seconds} s a mark "),
        "style": { "foreground": format!("#{:06x}", ink(P.dim)) },
    })))
}

/// The selection bar: two lines, a bar in the agent's hue when its lane is the selected one.
fn lane_bar(lane: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let hue = ink(identity(lane)?.hue);
    let bar = if selected(view) { "▎" } else { " " };
    lines(vec![
        vec![Segment::ink(bar, hue)],
        vec![Segment::ink(bar, hue)],
    ])
}

/// Sigil, name, state and control grade.
fn lane_ident(lane: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let who = identity(lane)?;
    let state = text(lane, "state")?;
    let state_ink = state_ink(state)?;
    let name_ink = if selected(view) { P.bright } else { P.text };
    lines(vec![vec![
        Segment::ink(&format!("{} ", who.sigil), ink(who.hue)),
        Segment::ink(&fit(text(lane, "name")?, 9), ink(name_ink)),
        Segment::ink(&fit(state, 10), ink(state_ink)),
        Segment::ink(&fit(text(lane, "control")?, 8), ink(P.faint)),
    ]])
}

/// Harness and model, under the identity. Its own element, so the document can fold it away
/// when the window is compact instead of cutting it mid-word.
fn lane_runs(lane: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let runs_on = format!("{}·{}", text(lane, "harness")?, text(lane, "model")?);
    lines(vec![vec![Segment::ink(
        &format!("  {}", fit(&runs_on, 25)),
        ink(P.dim),
    )]])
}

/// One glyph a bucket of the Score: the kind of the record that stands for the bucket, or a
/// dot. The bucket under the cursor is lit across every lane.
fn lane_marks(lane: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let hue = ink(identity(lane)?.hue);
    let window = |name: &str| match view.get(name) {
        Some(Value::Int(number)) => Ok(*number),
        _ => Err(format!(
            "the view has no `{name}`; the Score's window is not known"
        )),
    };
    let (first, count) = (window("score_first_bucket")?, window("score_buckets")?);
    let cursor = match view.get("cursor_bucket") {
        Some(Value::Int(bucket)) => Some(*bucket),
        _ => None,
    };
    let marks = list(lane, "marks")?;
    let mut line: Line = Vec::new();
    for bucket in first..first + count {
        let ground = (cursor == Some(bucket)).then_some(ink(P.sel_bg));
        let mark = marks
            .iter()
            .find(|mark| matches!(mark.at(&["bucket"]), Some(Value::Int(at)) if *at == bucket));
        let (glyph, colour) = match mark {
            None => ("·", ink(P.line)),
            Some(mark) => {
                let name = text(mark, "kind")?;
                let kind = mark_of(name.parse::<Kind>().map_err(|error| error.to_string())?);
                // A hold is rose wherever it stands; under the cursor a mark is bright;
                // anywhere else it is in its lane's hue.
                let colour = match kind {
                    KindToken::Hold => ink(P.rose),
                    _ if ground.is_some() => ink(P.bright),
                    _ => hue,
                };
                (kind.mark(), colour)
            }
        };
        line.push(Segment {
            text: glyph.into(),
            ink: Some(colour),
            ground,
        });
    }
    lines(vec![line])
}

/// The activity ribbon's points: one a bucket, as the plot takes them.
fn spark_points(activity: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let Value::List(counts) = activity else {
        return Err(format!(
            "activity is a list of counts, not {}",
            activity.kind()
        ));
    };
    let mut points = Vec::with_capacity(counts.len());
    for (x, count) in counts.iter().enumerate() {
        let Value::Int(y) = count else {
            return Err(format!(
                "a count of activity is a whole number, not {}",
                count.kind()
            ));
        };
        points.push(json!({ "x": x, "y": y }));
    }
    Ok(Formatted::Field(Json::Array(points)))
}

/// The ink of the activity ribbon: the agent's dimmed hue.
fn lane_dim_ink(lane: &Value, _: &View<'_>) -> Result<Formatted, String> {
    Ok(Formatted::Field(Json::String(format!(
        "#{:06x}",
        ink(identity(lane)?.dim)
    ))))
}

/// Two lines: tokens, then host.
fn lane_tokens(lane: &Value, _: &View<'_>) -> Result<Formatted, String> {
    lines(vec![
        vec![Segment::ink(
            &format!(" {:>5}", super::short_count(int(lane, "tokens_total")?)),
            ink(P.text),
        )],
        vec![Segment::ink(
            &format!(" {}", fit(text(lane, "host")?, 7)),
            ink(P.faint),
        )],
    ])
}
