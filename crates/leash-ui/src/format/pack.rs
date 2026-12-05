//! The Pack screen's formatters: a lane's row and the pack's overview, as the fields the
//! Pack document's elements take.
//!
//! Each is a pure function of a store value and the view. What they draw, glyph for glyph and
//! ink for ink, is the mock Pack screen's (design/mock/s01_pack.py); the golden frames hold
//! them to it.

use serde_json::{json, Value as Json};

use leash_model::Kind;

use super::{
    clock_minute, clock_s, fit, grade, identity, ink, int, list, mark_of, state_ink, text,
};
use crate::bind::engine::{Count, Formatted, Formatters, View};
use crate::bind::rich::{Colour, Line, Segment};
use crate::store::Value;
use crate::tokens::{GradeToken, KindToken, LEASH_PALETTE as P};

/// Add the Pack screen's formatters.
pub fn add_to(formatters: &mut Formatters) {
    formatters.add("mast_pack", mast_pack);
    formatters.add("spend_today", spend_today);
    formatters.add("ledger_rest", ledger_rest);
    formatters.add("score_title", score_title);
    formatters.add("axis_times", axis_times);
    formatters.add("lane_bar", lane_bar);
    formatters.add("lane_ident", lane_ident);
    formatters.add("lane_runs", lane_runs);
    formatters.add("lane_marks", lane_marks);
    formatters.add("spark_points", spark_points);
    formatters.add("lane_dim_ink", lane_dim_ink);
    formatters.add("lane_tokens", lane_tokens);
    formatters.add("moment_title", moment_title);
    formatters.add("moment_lines", moment_lines);
    formatters.add_row("hold_row", hold_row);
    formatters.add_row("hold_row_two", hold_row_two);
}

/// Whether the lane being formatted is the selected one. A lane's key is its agent's id.
fn selected(view: &View<'_>) -> bool {
    view.row_is("selected")
}

/// A lane's identity, as the wire nests it (`PackLane.summary.identity`, flattened).
fn lane_identity(lane: &Value) -> Result<crate::tokens::AgentIdentity, String> {
    identity(
        lane.at(&["identity"])
            .ok_or("a lane carries its identity")?,
    )
}

/// A lane's agent name, from the nested identity.
fn lane_name(lane: &Value) -> Result<&str, String> {
    match lane.at(&["identity", "name"]) {
        Some(Value::Text(name)) => Ok(name),
        _ => Err("a lane's identity has a name".into()),
    }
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
    let hue = ink(lane_identity(lane)?.hue);
    let bar = if selected(view) { "▎" } else { " " };
    lines(vec![
        vec![Segment::ink(bar, hue)],
        vec![Segment::ink(bar, hue)],
    ])
}

/// Sigil, name, state and control grade.
fn lane_ident(lane: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let who = lane_identity(lane)?;
    let state = text(lane, "state")?;
    let state_ink = state_ink(state)?;
    let name_ink = if selected(view) { P.bright } else { P.text };
    lines(vec![vec![
        Segment::ink(&format!("{} ", who.sigil), ink(who.hue)),
        Segment::ink(&fit(lane_name(lane)?, 9), ink(name_ink)),
        Segment::ink(&fit(state, 10), ink(state_ink)),
        Segment::ink(&fit(text(lane, "control")?, 8), ink(P.faint)),
    ]])
}

/// Harness and model, under the identity. Its own element, so the document can fold it away
/// when the window is compact instead of cutting it mid-word.
fn lane_runs(lane: &Value, _: &View<'_>) -> Result<Formatted, String> {
    // A model the daemon has not resolved yet is absent, and the harness stands alone.
    let runs_on = match lane.at(&["model"]) {
        Some(Value::Text(model)) => format!("{}·{model}", text(lane, "harness")?),
        _ => text(lane, "harness")?.to_string(),
    };
    lines(vec![vec![Segment::ink(
        &format!("  {}", fit(&runs_on, 25)),
        ink(P.dim),
    )]])
}

/// One glyph a bucket of the Score: the kind of the record that stands for the bucket, or a
/// dot. The bucket under the cursor is lit across every lane.
fn lane_marks(lane: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let hue = ink(lane_identity(lane)?.hue);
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
    let cells = list(lane, "score")?;
    let mut line: Line = Vec::new();
    for bucket in first..first + count {
        let ground = (cursor == Some(bucket)).then_some(ink(P.sel_bg));
        // A bucket with no cell, or a cell without a representative kind, is quiet time.
        let mark = cells
            .iter()
            .find(
                |cell| matches!(cell.at(&["bucket_index"]), Some(Value::Int(at)) if *at == bucket),
            )
            .filter(|cell| matches!(cell.at(&["kind"]), Some(Value::Text(_))));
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

/// The activity ribbon's points: the count of each score bucket, so the ribbon and the
/// marks above it tell one story from one list. A bucket with no cell is zero.
fn spark_points(lane: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let window = |name: &str| match view.get(name) {
        Some(Value::Int(number)) => Ok(*number),
        _ => Err(format!(
            "the view has no `{name}`; the Score's window is not known"
        )),
    };
    let (first, buckets) = (window("score_first_bucket")?, window("score_buckets")?);
    let cells = list(lane, "score")?;
    let mut points = Vec::with_capacity(buckets.max(0) as usize);
    for (x, bucket) in (first..first + buckets).enumerate() {
        let count = cells
            .iter()
            .find(
                |cell| matches!(cell.at(&["bucket_index"]), Some(Value::Int(at)) if *at == bucket),
            )
            .map(|cell| cell.at(&["count"]).cloned());
        let y = match count {
            Some(Some(Value::Int(count))) => count,
            _ => 0,
        };
        points.push(json!({ "x": x, "y": y }));
    }
    Ok(Formatted::Field(Json::Array(points)))
}

/// The ink of the activity ribbon: the agent's dimmed hue.
fn lane_dim_ink(lane: &Value, _: &View<'_>) -> Result<Formatted, String> {
    Ok(Formatted::Field(Json::String(format!(
        "#{:06x}",
        ink(lane_identity(lane)?.dim)
    ))))
}

/// Two lines: tokens, then host.
fn lane_tokens(lane: &Value, _: &View<'_>) -> Result<Formatted, String> {
    // Tokens the daemon has not counted, or a host it has not named, are blank: absence
    // drawn as absence, never a zero or an id dressed as a name.
    let tokens = match lane.at(&["tokens"]) {
        Some(Value::Int(tokens)) => format!(" {:>5}", super::short_count(*tokens)),
        _ => "      ".into(),
    };
    let host = match lane.at(&["host", "name"]) {
        Some(Value::Text(name)) => format!(" {}", fit(name, 7)),
        _ => String::new(),
    };
    lines(vec![
        vec![Segment::ink(&tokens, ink(P.text))],
        vec![Segment::ink(&host, ink(P.faint))],
    ])
}

/// ` signed ✓✓ forge`: the ledger head's standing, its grade's mark, and the witness that
/// co-signed, after the sequence the masthead counts.
fn ledger_rest(head: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let grade = grade(text(head, "grade")?)?;
    let mut line = vec![
        Segment::ink(&format!(" {} ", text(head, "state")?), ink(P.dim)),
        Segment::ink(grade.mark(), ink(grade.ink(&P))),
    ];
    if let Some(Value::Text(witness)) = head.at(&["witness"]) {
        line.push(Segment::ink(&format!(" {witness}"), ink(P.dim)));
    }
    lines(vec![line])
}

/// A view variable that is a whole number, for the Score's window.
fn window_var(view: &View<'_>, name: &str) -> Result<i64, String> {
    match view.get(name) {
        Some(Value::Int(number)) => Ok(*number),
        _ => Err(format!(
            "the view has no `{name}`; the Score's window is not known"
        )),
    }
}

/// One glyph of the axis, placed by its bucket.
type AxisCell = (char, Colour);

/// Whether a label of `len` cells fits at `at`: the run itself is free, and there is a
/// clear cell on each side that asks for one.
fn axis_fits(cells: &[Option<AxisCell>], at: usize, len: usize, before: bool, after: bool) -> bool {
    if at + len > cells.len() {
        return false;
    }
    let begin = if before { at.saturating_sub(1) } else { at };
    let end = if after {
        (at + len + 1).min(cells.len())
    } else {
        at + len
    };
    cells[begin..end].iter().all(Option::is_none)
}

fn axis_put(cells: &mut [Option<AxisCell>], at: usize, label: &str, colour: Colour) {
    for (index, glyph) in label.chars().enumerate() {
        cells[at + index] = Some((glyph, colour));
    }
}

/// The Score's time axis: one column a bucket, as the marks below it. The window's first
/// moment stands at the left in full, each minute at its own bucket's column, the cursor's
/// bucket wears `▾` (its minute label ends against the mark), and the right edge says `now`
/// when the clock confirms the window ends there. The mock placed these by hand, with the
/// cursor's mark thirteen columns from its bucket; here everything stands where its bucket
/// is, so the golden differs from the mock and is right to.
fn axis_times(first: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let Value::Int(first) = first else {
        return Err(format!(
            "the first bucket is a whole number, not {}",
            first.kind()
        ));
    };
    let buckets = window_var(view, "score_buckets")?;
    let width_s = window_var(view, "score_bucket_s")?;
    if !(1..=1000).contains(&buckets) || width_s < 1 {
        return Err(format!(
            "a Score window of {buckets} buckets of {width_s} s cannot be drawn"
        ));
    }
    let buckets = buckets as usize;
    let offset = match view.get("utc_offset_s") {
        Some(Value::Int(offset)) => *offset,
        _ => 0,
    };
    let cursor = match view.get("cursor_bucket") {
        Some(Value::Int(bucket)) => usize::try_from(bucket - first)
            .ok()
            .filter(|at| *at < buckets),
        _ => None,
    };
    let mut cells: Vec<Option<AxisCell>> = vec![None; buckets];

    // In rank: the cursor's mark, the right edge, the window's start, then each minute.
    if let Some(at) = cursor {
        cells[at] = Some(('▾', ink(P.mint)));
    }
    if let Some(Value::Int(now_us)) = view.get("now") {
        let end_s = (first + buckets as i64) * width_s;
        // A live window follows the last durable bucket, which trails the clock by up to
        // two buckets of capture; a window further from now than that has been scrolled.
        let lag = now_us / 1_000_000 - end_s;
        if buckets >= 3
            && (-width_s..=2 * width_s).contains(&lag)
            && axis_fits(&cells, buckets - 3, 3, true, false)
        {
            axis_put(&mut cells, buckets - 3, "now", ink(P.faint));
        }
    }
    let start = clock_s(first * width_s, offset);
    if axis_fits(&cells, 0, start.chars().count(), false, true) {
        axis_put(&mut cells, 0, &start, ink(P.faint));
    }
    for position in 0..buckets {
        let t = (first + position as i64) * width_s;
        // The first minute that begins inside this bucket, if one does.
        let minute = match t.rem_euclid(60) {
            0 => t,
            into => t - into + 60,
        };
        if minute >= t + width_s {
            continue;
        }
        let label = clock_minute(minute, offset);
        let len = label.chars().count();
        // The cursor's minute ends against the cursor's own mark: `14:31▾`.
        match cursor {
            Some(at) if at == position && at >= len => {
                if axis_fits(&cells, at - len, len, true, false) {
                    axis_put(&mut cells, at - len, &label, ink(P.dim));
                }
            }
            _ => {
                if axis_fits(&cells, position, len, true, true) {
                    axis_put(&mut cells, position, &label, ink(P.faint));
                }
            }
        }
    }

    let mut line: Line = Vec::new();
    for cell in cells {
        let (glyph, colour) = match cell {
            Some((glyph, colour)) => (glyph, Some(colour)),
            None => (' ', None),
        };
        match line.last_mut() {
            Some(segment) if segment.ink == colour => segment.text.push(glyph),
            _ => line.push(Segment {
                text: glyph.to_string(),
                ink: colour,
                ground: None,
            }),
        }
    }
    lines(vec![line])
}

/// Who acted, from the lanes: sigil, hue and name for an agent id carried by another
/// query's record. A binding whose formatter asks this names `lanes` in `reads`. An agent
/// whose lane is not held is shown by its id, with no sigil to wear.
fn who(entry: &Value, view: &View<'_>, dimmed: bool) -> Result<(String, Colour, String), String> {
    let id = text(entry, "agent")?;
    match view.row("lanes", id) {
        Some(lane) => {
            let identity = lane_identity(lane)?;
            let colour = ink(if dimmed { identity.dim } else { identity.hue });
            Ok((
                format!("{} ", identity.sigil),
                colour,
                lane_name(lane)?.to_string(),
            ))
        }
        None => Ok((String::new(), ink(P.dim), id.to_string())),
    }
}

/// A bounded text the Live API cut to fit, by its field's name.
fn bounded<'a>(entry: &'a Value, field: &str) -> Result<&'a str, String> {
    match entry.at(&[field, "text"]) {
        Some(Value::Text(text)) => Ok(text),
        _ => Err(format!("there is no bounded `{field}`")),
    }
}

/// The column the Moment's clocks align to: the width of its main rows.
const MOMENT_ROW: usize = 69;

/// When the Moment's bucket starts, in epoch seconds.
fn moment_start_s(moment: &Value) -> Result<i64, String> {
    let bucket = moment
        .at(&["bucket"])
        .ok_or_else(|| "the moment has no `bucket`".to_string())?;
    Ok(int(bucket, "index")? * int(bucket, "width_ms")? / 1000)
}

/// The Moment's title: the cursor bucket's clock, and how many agents acted in it. The mock
/// added a hand-written reading of the bucket; a title only carries what the records say.
fn moment_title(moment: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let offset = match view.get("utc_offset_s") {
        Some(Value::Int(offset)) => *offset,
        _ => 0,
    };
    let at = clock_s(moment_start_s(moment)?, offset);
    let mut agents: Vec<&str> = list(moment, "rows")?
        .iter()
        .filter_map(|row| match row.at(&["agent"]) {
            Some(Value::Text(id)) => Some(&**id),
            _ => None,
        })
        .collect();
    agents.sort_unstable();
    agents.dedup();
    let acted = match agents.len() {
        0 => "nothing recorded".to_string(),
        1 => "1 agent acted".to_string(),
        n => format!("{n} agents acted"),
    };
    Ok(Formatted::Field(json!({
        "text": format!(" MOMENT {at} · {acted} "),
        "style": { "foreground": format!("#{:06x}", ink(P.dim)) },
    })))
}

/// One record of the moment:
/// `◆ rook     ± Edit          crates/ledger/src/append.rs         +18 −4   ✓`.
/// The selected agent's target is bright. The mock drew a ledger sequence after the grade;
/// a Moment entry carries its grade, and the sequence is the ledger's to say.
fn moment_row(entry: &Value, view: &View<'_>) -> Result<Line, String> {
    let (sigil, hue, name) = who(entry, view, false)?;
    let kind: Kind = text(entry, "kind")?
        .parse::<Kind>()
        .map_err(|error| error.to_string())?;
    let mark = mark_of(kind);
    let grade = grade(text(entry, "grade")?)?;
    let selected = matches!(entry.at(&["agent"]), Some(Value::Text(id)) if view.is("selected", id));
    let target = match entry.at(&["target", "text"]) {
        Some(Value::Text(path)) => fit(path, 34),
        _ => " ".repeat(34),
    };
    let counts = match entry.at(&["lines"]).filter(|v| !matches!(v, Value::Null)) {
        Some(lines) => fit(
            &format!("+{} −{}", int(lines, "added")?, int(lines, "removed")?),
            9,
        ),
        None => " ".repeat(9),
    };
    Ok(vec![
        Segment::ink(&sigil, hue),
        Segment::ink(&fit(&name, 8), hue),
        Segment::ink(&format!("{} ", mark.mark()), ink(mark.ink(&P))),
        Segment::ink(&fit(bounded(entry, "summary")?, 13), ink(mark.ink(&P))),
        Segment::ink(&target, ink(if selected { P.bright } else { P.text })),
        Segment::ink(&counts, ink(P.text)),
        Segment::ink(grade.mark(), ink(grade.ink(&P))),
    ])
}

/// What came just before or after the moment, in the lane's dimmed hue, its clock relative
/// to the bucket's start: `  before  ▲ kepler  ¶ retain() drops the proof on retry   −27 s`.
fn neighbour_row(
    label: &str,
    entry: &Value,
    bucket_start_s: i64,
    view: &View<'_>,
) -> Result<Line, String> {
    let (sigil, colour, name) = who(entry, view, true)?;
    let kind: Kind = text(entry, "kind")?
        .parse::<Kind>()
        .map_err(|error| error.to_string())?;
    let mark = mark_of(kind);
    let delta = super::when_s(text(entry, "at")?)? - bucket_start_s;
    let when = if delta < 0 {
        format!("−{} s", -delta)
    } else {
        format!("+{delta} s")
    };
    let summary = fit(bounded(entry, "summary")?, 42);
    let used = 10 + sigil.chars().count() + 7 + 2 + 42;
    let pad = MOMENT_ROW
        .saturating_sub(used + when.chars().count())
        .max(1);
    Ok(vec![
        Segment::ink(&format!("  {:<6}  ", label), ink(P.faint)),
        Segment::ink(&sigil, colour),
        Segment::ink(&fit(&name, 7), colour),
        Segment::ink(&format!("{} ", mark.mark()), ink(P.dim)),
        Segment::ink(&summary, ink(P.dim)),
        Segment::plain(&" ".repeat(pad)),
        Segment::ink(&when, ink(P.faint)),
    ])
}

/// The Moment panel: the cursor bucket's records in full, then a blank line and what came
/// just before and after, when the daemon holds either.
fn moment_lines(moment: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let start_s = moment_start_s(moment)?;
    let mut out: Vec<Line> = Vec::new();
    for row in list(moment, "rows")? {
        out.push(moment_row(row, view)?);
    }
    let near = [
        ("before", moment.at(&["previous"])),
        ("after", moment.at(&["next"])),
    ];
    let held = |entry: &Option<&Value>| {
        entry
            .filter(|value| !matches!(value, Value::Null))
            .is_some()
    };
    if near.iter().any(|(_, entry)| held(entry)) {
        if !out.is_empty() {
            out.push(Vec::new());
        }
        for (label, entry) in near {
            if let Some(entry) = entry.filter(|value| !matches!(value, Value::Null)) {
                out.push(neighbour_row(label, entry, start_s, view)?);
            }
        }
    }
    lines(out)
}

/// How long the operator has before a hold's deadline, from the clock the live client
/// keeps. Without a clock there is no countdown, and the hold still shows.
fn hold_left(hold: &Value, view: &View<'_>) -> Result<Option<String>, String> {
    match view.get("now") {
        Some(Value::Int(now_us)) => {
            let seconds = (int(hold, "expires_s")? - now_us / 1_000_000).max(0);
            Ok(Some(format!("{}:{:02} left", seconds / 60, seconds % 60)))
        }
        _ => Ok(None),
    }
}

/// One hold as one line: who wants what, the rule that stopped it, how long is left.
fn hold_row(hold: &Value, view: &View<'_>, columns: usize) -> Result<Vec<Line>, String> {
    let (sigil, hue, name) = who(hold, view, false)?;
    let rule = text(hold, "rule")?;
    let left = hold_left(hold, view)?;
    let fixed = sigil.chars().count()
        + name.chars().count()
        + 7
        + 8
        + rule.chars().count()
        + left.as_ref().map_or(0, |left| 3 + left.chars().count());
    let action = text(hold, "action")?;
    let room = columns.saturating_sub(fixed).max(8);
    let action = if action.chars().count() > room {
        fit(action, room)
    } else {
        action.to_string()
    };
    let mut line = vec![
        Segment::ink(&sigil, hue),
        Segment::ink(&format!("{name} "), hue),
        Segment::ink("wants ", ink(P.dim)),
        Segment::ink(&action, ink(P.bright)),
        Segment::ink("   rule ", ink(P.dim)),
        Segment::ink(rule, ink(P.rose)),
    ];
    if let Some(left) = left {
        line.push(Segment::ink(&format!("   {left}"), ink(P.amber)));
    }
    Ok(vec![line])
}

/// One hold as two lines, for a compact strip: who wants what, then the rule and the clock.
fn hold_row_two(hold: &Value, view: &View<'_>, columns: usize) -> Result<Vec<Line>, String> {
    let (sigil, hue, name) = who(hold, view, false)?;
    let action = text(hold, "action")?;
    let used = sigil.chars().count() + name.chars().count() + 7;
    let room = columns.saturating_sub(used).max(8);
    let action = if action.chars().count() > room {
        fit(action, room)
    } else {
        action.to_string()
    };
    let mut second = vec![
        Segment::ink("rule ", ink(P.dim)),
        Segment::ink(text(hold, "rule")?, ink(P.rose)),
    ];
    if let Some(left) = hold_left(hold, view)? {
        second.push(Segment::ink(&format!("   {left}"), ink(P.amber)));
    }
    Ok(vec![
        vec![
            Segment::ink(&sigil, hue),
            Segment::ink(&format!("{name} "), hue),
            Segment::ink("wants ", ink(P.dim)),
            Segment::ink(&action, ink(P.bright)),
        ],
        second,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bind::rich::rich;
    use crate::store::{Change, SortKey, Store};
    use std::sync::Arc;

    fn shown(formatted: Result<Formatted, String>) -> String {
        match formatted.expect("the value is formatted") {
            Formatted::Lines(lines) => rich(&lines).text,
            Formatted::Field(value) => value
                .get("text")
                .and_then(Json::as_str)
                .expect("a titled field")
                .to_string(),
        }
    }

    /// A store holding the lanes rook and vesper and the Score window the sample world uses.
    fn store() -> Store {
        let lane = |ordinal: i64, name: &str| {
            Value::record([(
                "identity",
                Value::record([
                    ("ordinal", Value::Int(ordinal)),
                    ("role", Value::text("implementer")),
                    ("name", Value::text(name)),
                ]),
            )])
        };
        let single = |name: &str, value: Value| Change::Single {
            name: Arc::from(name),
            value,
        };
        let mut store = Store::new();
        store
            .apply(&[
                Change::Snapshot {
                    name: Arc::from("lanes"),
                    rows: vec![
                        (Arc::from("ag_rook"), SortKey::new(b"0"), lane(0, "rook")),
                        (
                            Arc::from("ag_vesper"),
                            SortKey::new(b"1"),
                            lane(1, "vesper"),
                        ),
                    ],
                    total: 2,
                    before: 0,
                },
                single("$score_first_bucket", Value::Int(449_033_831)),
                single("$score_buckets", Value::Int(50)),
                single("$score_bucket_s", Value::Int(4)),
                single("$cursor_bucket", Value::Int(449_033_865)),
                single("$now", Value::Int(1_796_135_531_000_000)),
                single("$selected", Value::text("ag_rook")),
            ])
            .expect("a sound delta");
        store
    }

    #[test]
    fn the_axis_stands_every_label_on_its_own_bucket() {
        let store = store();
        let view = View::of(&store);
        let text = shown(axis_times(&Value::Int(449_033_831), &view));
        // The window starts at 14:28:44. 14:29 would overlap it and is dropped; 14:30 is
        // bucket 19; the cursor stands on 14:31:00 exactly, so its label ends against the
        // mark; the clock stands within two buckets of the window's end, so it reads now.
        assert_eq!(
            text,
            format!(
                "14:28:44{}14:30{}14:31▾{}now",
                " ".repeat(11),
                " ".repeat(5),
                " ".repeat(12)
            )
        );
        assert_eq!(text.chars().count(), 50, "one cell a bucket");
    }

    #[test]
    fn the_axis_reads_now_only_when_the_clock_stands_at_the_windows_end() {
        let mut store = store();
        store
            .apply(&[Change::Single {
                name: Arc::from("$now"),
                value: Value::Int(1_796_200_000_000_000),
            }])
            .unwrap();
        let view = View::of(&store);
        let text = shown(axis_times(&Value::Int(449_033_831), &view));
        assert!(
            !text.contains("now"),
            "a window far from the clock has been scrolled: {text}"
        );
    }

    #[test]
    fn the_axis_refuses_a_window_it_does_not_know() {
        let store = Store::new();
        let view = View::of(&store);
        let refused = axis_times(&Value::Int(449_033_831), &view);
        assert_eq!(
            refused.err(),
            Some("the view has no `score_buckets`; the Score's window is not known".into())
        );
    }

    fn sample_moment() -> Value {
        let entry = |agent: &str, kind: &str, summary: &str, at: &str| {
            Value::record([
                ("agent", Value::text(agent)),
                ("record", Value::text("rc_1")),
                ("at", Value::text(at)),
                ("kind", Value::text(kind)),
                ("grade", Value::text("signed")),
                (
                    "summary",
                    Value::record([("text", Value::text(summary)), ("more", Value::Bool(false))]),
                ),
                ("target", Value::Null),
                ("lines", Value::Null),
            ])
        };
        Value::record([
            (
                "bucket",
                Value::record([
                    ("index", Value::Int(449_033_865)),
                    ("width_ms", Value::Int(4000)),
                ]),
            ),
            (
                "previous",
                entry(
                    "ag_vesper",
                    "prose",
                    "before this",
                    "2026-12-01T14:30:33.000000Z",
                ),
            ),
            (
                "rows",
                Value::List(vec![entry(
                    "ag_rook",
                    "fs.observation",
                    "Edit",
                    "2026-12-01T14:31:01.000000Z",
                )]),
            ),
            ("next", Value::Null),
        ])
    }

    #[test]
    fn the_moment_says_when_it_is_and_who_acted() {
        let store = store();
        let view = View::of(&store);
        assert_eq!(
            shown(moment_title(&sample_moment(), &view)),
            " MOMENT 14:31:00 · 1 agent acted "
        );
        let text = shown(moment_lines(&sample_moment(), &view));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "one row, a blank, one neighbour: {text}");
        assert!(lines[0].starts_with("◆ rook    ± Edit"), "{}", lines[0]);
        assert!(lines[0].trim_end().ends_with('✓'), "{}", lines[0]);
        assert_eq!(lines[1], "");
        assert!(
            lines[2].starts_with("  before  ● vesper ¶ before this"),
            "{}",
            lines[2]
        );
        assert!(
            lines[2].trim_end().ends_with("−27 s"),
            "the neighbour reads relative to the bucket: {}",
            lines[2]
        );
    }

    #[test]
    fn an_agent_whose_lane_is_not_held_is_its_id() {
        let store = Store::new();
        let view = View::of(&store);
        let (sigil, _, name) = who(
            &Value::record([("agent", Value::text("ag_gone"))]),
            &view,
            false,
        )
        .expect("who still answers");
        assert_eq!((sigil.as_str(), name.as_str()), ("", "ag_gone"));
    }

    fn sample_hold() -> Value {
        Value::record([
            ("agent", Value::text("ag_vesper")),
            (
                "action",
                Value::text("git push --force origin feat/witness-mirror"),
            ),
            ("rule", Value::text("git.no-force-push")),
            ("expires_s", Value::Int(1_796_135_815)),
        ])
    }

    #[test]
    fn a_hold_keeps_its_rule_and_its_clock_whatever_the_width() {
        let store = store();
        let view = View::of(&store);
        let wide = rich(&hold_row(&sample_hold(), &view, 96).expect("a hold is a line")).text;
        assert_eq!(
            wide,
            "● vesper wants git push --force origin feat/witness-mirror   \
             rule git.no-force-push   4:44 left"
        );
        let narrow = rich(&hold_row(&sample_hold(), &view, 80).expect("a hold is a line")).text;
        assert!(
            narrow.contains("…") && narrow.ends_with("rule git.no-force-push   4:44 left"),
            "the action gives way, never the rule or the clock: {narrow}"
        );
        let two = rich(&hold_row_two(&sample_hold(), &view, 60).expect("a hold is two lines"));
        let lines: Vec<&str> = two.text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].starts_with("● vesper wants git push"),
            "{}",
            lines[0]
        );
        assert_eq!(lines[1], "rule git.no-force-push   4:44 left");
    }

    #[test]
    fn a_hold_without_a_clock_still_shows() {
        let mut plain = Store::new();
        plain
            .apply(&[Change::Snapshot {
                name: Arc::from("lanes"),
                rows: vec![],
                total: 0,
                before: 0,
            }])
            .unwrap();
        let view = View::of(&plain);
        let text = rich(&hold_row(&sample_hold(), &view, 96).expect("a hold is a line")).text;
        assert!(
            text.contains("rule git.no-force-push") && !text.contains("left"),
            "{text}"
        );
    }

    #[test]
    fn the_ledger_head_reads_state_grade_and_witness() {
        let store = Store::new();
        let view = View::of(&store);
        let head = Value::record([
            ("seq", Value::Int(48_211)),
            ("state", Value::text("signed")),
            ("grade", Value::text("witnessed")),
            ("witness", Value::text("forge")),
        ]);
        assert_eq!(shown(ledger_rest(&head, &view)), " signed ✓✓ forge");
        let unwitnessed = Value::record([
            ("seq", Value::Int(12)),
            ("state", Value::text("signed")),
            ("grade", Value::text("signed")),
            ("witness", Value::Null),
        ]);
        assert_eq!(shown(ledger_rest(&unwitnessed, &view)), " signed ✓");
    }
}
