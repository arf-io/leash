//! The Pack screen's formatters: a lane's row and the pack's overview, as the fields the
//! Pack document's elements take.
//!
//! Each is a pure function of a store value and the view. What they draw, glyph for glyph and
//! ink for ink, is the mock Pack screen's (design/mock/s01_pack.py); the golden frames hold
//! them to it.

use serde_json::{json, Value as Json};

use super::{fit, ink, int, list, text};
use crate::bind::engine::{Formatted, Formatters, View};
use crate::bind::rich::{Line, Segment};
use crate::store::Value;
use crate::tokens::{
    agent_identity, AgentIdentity, AgentStateToken, KindToken, CHIEF_IDENTITY, LEASH_PALETTE as P,
};

/// The role whose agent carries the bright neutral in place of a hue: it speaks for the
/// operator and is not one of the pack.
const CHIEF: &str = "chief of staff";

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

/// Who a lane is: its sigil and hues. For life, from the agent's ordinal.
fn identity(lane: &Value) -> Result<AgentIdentity, String> {
    if matches!(lane.at(&["role"]), Some(Value::Text(role)) if &**role == CHIEF) {
        return Ok(CHIEF_IDENTITY);
    }
    let ordinal = int(lane, "ordinal")?;
    usize::try_from(ordinal)
        .map(agent_identity)
        .map_err(|_| format!("an agent's ordinal is not negative, and this is {ordinal}"))
}

fn selected(lane: &Value, view: &View<'_>) -> Result<bool, String> {
    Ok(view.is("selected", text(lane, "agent")?))
}

fn lines(lines: Vec<Line>) -> Result<Formatted, String> {
    Ok(Formatted::Lines(lines))
}

/// `7 agents  5 live  ⚑ 1`: how many, how many live, how many holds wait on the operator.
fn mast_pack(overview: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let holds = int(overview, "holds_open")?;
    lines(vec![vec![
        Segment::ink(&int(overview, "agents")?.to_string(), ink(P.bright)),
        Segment::ink(" agents  ", ink(P.dim)),
        Segment::ink(&int(overview, "live")?.to_string(), ink(P.mint)),
        Segment::ink(" live  ", ink(P.dim)),
        Segment::ink(
            &format!("{} {holds}", KindToken::Hold.mark()),
            ink(if holds > 0 { P.rose } else { P.dim }),
        ),
    ]])
}

/// `$35.07 today`, from cents.
fn spend_today(cents: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let Value::Int(cents) = cents else {
        return Err(format!(
            "spend is a whole number of cents, not {}",
            cents.kind()
        ));
    };
    lines(vec![vec![
        Segment::ink("$", ink(P.dim)),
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
    let bar = if selected(lane, view)? { "▎" } else { " " };
    lines(vec![
        vec![Segment::ink(bar, hue)],
        vec![Segment::ink(bar, hue)],
    ])
}

/// Sigil, name, state and control grade.
fn lane_ident(lane: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let who = identity(lane)?;
    let state = text(lane, "state")?;
    let state_ink = [
        AgentStateToken::Working,
        AgentStateToken::Waiting,
        AgentStateToken::Held,
        AgentStateToken::Idle,
        AgentStateToken::Listening,
        AgentStateToken::Done,
    ]
    .into_iter()
    .find(|token| token.key() == state)
    .ok_or_else(|| format!("`{state}` is not a state an agent can be in"))?
    .ink(&P);
    let name_ink = if selected(lane, view)? {
        P.bright
    } else {
        P.text
    };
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
                let key = text(mark, "kind")?;
                let kind = KindToken::ALL
                    .into_iter()
                    .find(|kind| kind.key() == key)
                    .ok_or_else(|| format!("`{key}` is not a kind of record"))?;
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
