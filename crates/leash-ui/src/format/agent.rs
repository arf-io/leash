//! The Agent screen's formatters: who the agent is, and its records as rows of feeds.
//!
//! A feed row is formatted for the width of its block: prose is wrapped to it and a call's
//! line is fitted to it, so nothing is cut mid-word at a panel's edge. Every row begins with
//! the time, then the mark of its kind (SPEC 5.4), so the three feeds read alike and line up
//! by time.

use leash_model::Kind;

use super::{
    clock, duration, fit, grade, identity, ink, int, mark_of, short_count, state_ink, text, wrap,
};
use crate::bind::engine::{thousands, Formatted, Formatters, View};
use crate::bind::rich::{Colour, Line, Segment};
use crate::store::Value;
use crate::tokens::{GradeToken, KindToken, LEASH_PALETTE as P};

/// The width of a row's time column: `14:31:07 `.
const TIME: usize = 9;

/// Add the Agent screen's formatters.
pub fn add_to(formatters: &mut Formatters) {
    formatters.add("agent_ident", agent_ident);
    formatters.add("agent_where", agent_where);
    formatters.add("context_line", context_line);
    formatters.add("spend_line", spend_line);
    formatters.add("grade_counts", grade_counts);
    formatters.add("sessions_head", sessions_head);
    formatters.add("feed_tabs", feed_tabs);
    formatters.add("sess_cell", sess_cell);
    formatters.add("mind_filter", mind_filter);
    formatters.add("hands_filter", hands_filter);
    formatters.add("world_filter", world_filter);
    formatters.add_row("mind_row", mind_row);
    formatters.add_row("hands_row", feed_row);
    formatters.add_row("world_row", feed_row);
    formatters.add_row("terminal_line", terminal_line);
    formatters.add_row("plan_row", plan_row);
    formatters.add_row("link_row", link_row);
}

fn lines(lines: Vec<Line>) -> Result<Formatted, String> {
    Ok(Formatted::Lines(lines))
}

/// The text of a bounded text field, or `None` when the field is null.
fn bounded<'a>(row: &'a Value, field: &str) -> Option<&'a str> {
    match row.at(&[field, "text"]) {
        Some(Value::Text(text)) => Some(text),
        _ => None,
    }
}

/// Whether a bounded text field was cut by the daemon.
fn cut(row: &Value, field: &str) -> bool {
    matches!(row.at(&[field, "more"]), Some(Value::Bool(true)))
}

// ---- the header ------------------------------------------------------------------------------

/// Three lines: sigil, name, role and state; what it runs on; which session this is.
fn agent_ident(overview: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let summary = overview
        .at(&["summary"])
        .ok_or("an agent's overview has its summary")?;
    let who = summary
        .at(&["identity"])
        .ok_or("a summary has an identity")?;
    let sign = identity(who)?;
    let state = text(summary, "state")?;
    let mut runs_on = text(summary, "harness")?.to_string();
    if let Some(Value::Text(model)) = summary.at(&["model"]) {
        runs_on.push_str(&format!(" · {model}"));
    }
    if let Some(Value::Text(effort)) = overview.at(&["effort"]) {
        runs_on.push_str(&format!(" · effort {effort}"));
    }
    let mut first = vec![Segment::ink(
        &format!("{} {}", sign.sigil, text(who, "name")?),
        ink(sign.hue),
    )];
    if let Some(Value::Text(role)) = who.at(&["role"]) {
        first.push(Segment::ink(&format!("   {role}"), ink(P.dim)));
    }
    first.push(Segment::ink(&format!("   {state}"), ink(state_ink(state)?)));
    lines(vec![
        first,
        vec![Segment::ink(&runs_on, ink(P.text))],
        vec![Segment::ink(
            &format!("session {}", text(summary, "session")?),
            ink(P.dim),
        )],
    ])
}

/// Three lines: host, cell, control grade.
fn agent_where(overview: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let summary = overview
        .at(&["summary"])
        .ok_or("an agent's overview has its summary")?;
    let host = match summary.at(&["host", "name"]) {
        Some(Value::Text(name)) => name.to_string(),
        _ => summary
            .at(&["host", "id"])
            .and_then(|id| {
                if let Value::Text(id) = id {
                    Some(id.to_string())
                } else {
                    None
                }
            })
            .ok_or("a host has an id")?,
    };
    // An agent with no cell of its own runs on the host itself.
    let cell = match overview.at(&["cell"]) {
        Some(Value::Text(cell)) => cell.to_string(),
        _ => "host".to_string(),
    };
    let control = text(summary, "control")?;
    let line = |label: &str, value: &str, colour| {
        vec![
            Segment::ink(label, ink(P.faint)),
            Segment::ink(value, ink(colour)),
        ]
    };
    lines(vec![
        line("host    ", &host, P.text),
        line("cell    ", &cell, P.text),
        line(
            "control ",
            control,
            if control == "owned" { P.mint } else { P.text },
        ),
    ])
}

/// `context 182k of 1M · relay 70%`.
fn context_line(context: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let (used, limit) = (int(context, "used_tokens")?, int(context, "limit_tokens")?);
    let mut line = vec![
        Segment::ink("context ", ink(P.faint)),
        Segment::ink(&short_count(used), ink(P.bright)),
        Segment::ink(&format!(" of {}", short_count(limit)), ink(P.dim)),
    ];
    if let (Some(Value::Int(relay)), true) = (context.at(&["relay_at_tokens"]), limit > 0) {
        line.push(Segment::ink(
            &format!(" · relay {}%", relay * 100 / limit),
            ink(P.faint),
        ));
    }
    lines(vec![line])
}

/// `spent   $14.90  reported`, and whether the harness reported the cost or Leash estimated it.
fn spend_line(cost: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let cents = int(cost, "usd_micros")? / 10_000;
    lines(vec![vec![
        Segment::ink("spent   ", ink(P.faint)),
        Segment::ink(
            &format!("${}.{:02}", cents / 100, cents % 100),
            ink(P.bright),
        ),
        Segment::ink(&format!("  {}", text(cost, "kind")?), ink(P.dim)),
    ]])
}

/// How many of the agent's records stand at each grade: what is proven first, what is
/// missing or failed on a line of its own, where it cannot be overlooked.
fn grade_counts(counts: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let Value::List(counts) = counts else {
        return Err(format!(
            "the counts by grade are a list, not {}",
            counts.kind()
        ));
    };
    let of = |token: GradeToken| -> Result<Option<Segment>, String> {
        for entry in counts {
            if text(entry, "grade")? == token.key() {
                let count = int(entry, "count")?;
                return Ok((count > 0).then(|| {
                    Segment::ink(
                        &format!("{} {} {}  ", token.mark(), thousands(count), token.key()),
                        ink(token.ink(&P)),
                    )
                }));
            }
        }
        Ok(None)
    };
    let mut sure = vec![Segment::ink("records ", ink(P.faint))];
    for token in [
        GradeToken::Witnessed,
        GradeToken::Signed,
        GradeToken::Held,
        GradeToken::Observed,
    ] {
        sure.extend(of(token)?);
    }
    let mut unsure = vec![Segment::ink("        ", ink(P.faint))];
    for token in [GradeToken::Gap, GradeToken::Failed] {
        unsure.extend(of(token)?);
    }
    lines(if unsure.len() > 1 {
        vec![sure, unsure]
    } else {
        vec![sure]
    })
}

// ---- the line over each feed ------------------------------------------------------------------

/// The line over a feed: how many records it has, then the kinds it shows. Filters are fixed
/// in this milestone; the kinds named are the ones the feed holds.
/// The compact tab line: what the folds hid, each feed with its count, the shown panels
/// lit. `MIND 12   HANDS 31   WORLD 9   ·   TERMINAL   PLAN 5   LINKED 5`. A count the
/// daemon does not record is a gap mark, never a zero.
fn feed_tabs(mind: &Value, view: &View<'_>) -> Result<Formatted, String> {
    use crate::bind::engine::Count;
    let count_text = |count: Count| match count {
        Count::Rows(n) => n.to_string(),
        Count::NotRecorded | Count::Nothing => GradeToken::Gap.mark().to_string(),
    };
    // The bound query's own rows arrive here as its counts.
    let mind_total = int(mind, "total")?.to_string();
    let mut line: Line = Vec::new();
    let tab = |line: &mut Line, name: &str, count: Option<String>, lit: bool| {
        if !line.is_empty() {
            line.push(Segment::ink("   ", ink(P.faint)));
        }
        line.push(Segment::ink(name, ink(if lit { P.bright } else { P.dim })));
        if let Some(count) = count {
            line.push(Segment::ink(&format!(" {count}"), ink(P.faint)));
        }
    };
    tab(&mut line, "MIND", Some(mind_total), true);
    tab(
        &mut line,
        "HANDS",
        Some(count_text(view.count("hands"))),
        false,
    );
    tab(
        &mut line,
        "WORLD",
        Some(count_text(view.count("world"))),
        false,
    );
    line.push(Segment::ink("   ·", ink(P.faint)));
    tab(&mut line, "TERMINAL", None, true);
    tab(
        &mut line,
        "PLAN",
        Some(count_text(view.count("plan"))),
        false,
    );
    tab(
        &mut line,
        "LINKED",
        Some(count_text(view.count("linked"))),
        false,
    );
    lines(vec![line])
}

/// `SESSIONS  3`, or `SESSIONS  2 of 7` when the strip shows fewer than there are
/// (rule 15): a strip that is cut is never read as the whole history.
fn sessions_head(sessions: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let total = int(sessions, "total")?;
    let shown = view
        .shown("sessions")
        .and_then(|shown| i64::try_from(shown).ok())
        .unwrap_or(total);
    let text = if shown < total {
        format!("SESSIONS  {shown} of {total}")
    } else {
        format!("SESSIONS  {total}")
    };
    lines(vec![vec![Segment::ink(&text, ink(P.faint))]])
}

/// One session of the strip: its state's mark in that state's ink, when it started on the
/// operator's clock, how many turns it ran. A session still running wears the full mark.
fn sess_cell(session: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let state = text(session, "state")?;
    let state_ink = state_ink(state)?;
    let live = matches!(session.at(&["ended"]), None | Some(Value::Null));
    let offset = match view.get("utc_offset_s") {
        Some(Value::Int(offset)) => *offset,
        _ => 0,
    };
    let of_day = super::clock_s(super::when_s(text(session, "started")?)?, offset);
    Ok(Formatted::Lines(vec![vec![
        Segment::ink(if live { "● " } else { "▪ " }, ink(state_ink)),
        Segment::ink(&of_day[..5], ink(if live { P.text } else { P.dim })),
        Segment::ink(&format!(" · {} turns", int(session, "turns")?), ink(P.dim)),
    ]]))
}

fn filter_line(counts: &Value, shows: &str) -> Result<Formatted, String> {
    let total = int(counts, "total")?;
    let records = if total == 1 { "record" } else { "records" };
    lines(vec![vec![
        Segment::ink(&format!("{} {records}", thousands(total)), ink(P.dim)),
        Segment::ink("   show ", ink(P.faint)),
        Segment::ink(shows, ink(P.text)),
    ]])
}

fn mind_filter(counts: &Value, _: &View<'_>) -> Result<Formatted, String> {
    filter_line(counts, "❯ ¶ ∴ »")
}

fn hands_filter(counts: &Value, _: &View<'_>) -> Result<Formatted, String> {
    filter_line(counts, "ƒ $ ↳")
}

fn world_filter(counts: &Value, _: &View<'_>) -> Result<Formatted, String> {
    filter_line(counts, "± ⚙ ⌁ ⎇")
}

// ---- feed rows -------------------------------------------------------------------------------

/// The parts every feed row begins with: its kind, its time as the operator's clock shows
/// it, and the ground of the selected row.
fn opening(row: &Value, view: &View<'_>) -> Result<(Kind, String, Option<Colour>), String> {
    let kind = text(row, "kind")?
        .parse::<Kind>()
        .map_err(|error| error.to_string())?;
    let offset = match view.get("utc_offset_s") {
        Some(Value::Int(seconds)) => *seconds,
        _ => 0,
    };
    let ground = view.row_is("selected_record").then_some(ink(P.sel_bg));
    Ok((kind, clock(text(row, "at")?, offset)?, ground))
}

/// A line of segments cut to `columns` cells, ending in an ellipsis when it was cut.
fn fitted(segments: Vec<(String, Colour)>, ground: Option<Colour>, columns: usize) -> Line {
    let mut line = Vec::new();
    let mut room = columns;
    let total: usize = segments.iter().map(|(text, _)| text.chars().count()).sum();
    for (text, colour) in segments {
        if room == 0 {
            break;
        }
        let length = text.chars().count();
        let shown = if length > room || (total > columns && length == room) {
            fit(&text, room)
        } else {
            text
        };
        room -= shown.chars().count().min(room);
        line.push(Segment {
            text: shown,
            ink: Some(colour),
            ground,
        });
    }
    line
}

/// The grade's mark, when the grade says more than "read somewhere".
fn grade_mark(row: &Value) -> Result<Option<(String, Colour)>, String> {
    let token = grade(text(row, "grade")?)?;
    Ok(
        (token != GradeToken::Observed)
            .then(|| (format!("  {}", token.mark()), ink(token.ink(&P)))),
    )
}

/// A row of HANDS or WORLD: one line. A call names its tool, what it was aimed at and what
/// came of it; a result sits under its call, indented, and is red when it failed.
fn feed_row(row: &Value, view: &View<'_>, columns: usize) -> Result<Vec<Line>, String> {
    let (kind, time, ground) = opening(row, view)?;
    let mark = mark_of(kind);
    let lit = ground.is_some();
    let mut segments: Vec<(String, Colour)> = Vec::new();
    if kind == Kind::ToolResult {
        let failed =
            matches!(row.at(&["tool_result", "exit_code"]), Some(Value::Int(code)) if *code != 0);
        let mut words = vec![match row.at(&["tool_result", "exit_code"]) {
            Some(Value::Int(0)) | None | Some(Value::Null) => "ok".to_string(),
            Some(Value::Int(code)) => format!("exit {code}"),
            Some(other) => {
                return Err(format!(
                    "an exit code is a whole number, not {}",
                    other.kind()
                ))
            }
        }];
        if let Some(Value::Int(ms)) = row.at(&["tool_result", "duration_ms"]) {
            words.push(duration(*ms));
        }
        words.extend(
            bounded(row, "summary")
                .filter(|summary| !summary.is_empty())
                .map(str::to_string),
        );
        let colour = if failed {
            P.bad
        } else if lit {
            P.text
        } else {
            P.dim
        };
        segments.push((" ".repeat(TIME), ink(P.dim)));
        segments.push((
            format!("{} {}", mark.mark(), words.join(" · ")),
            ink(colour),
        ));
    } else {
        segments.push((
            format!("{time} "),
            ink(if lit { P.bright } else { P.faint }),
        ));
        let title = bounded(row, "title").unwrap_or("");
        let target = bounded(row, "target");
        let summary = bounded(row, "summary").filter(|summary| !summary.is_empty());
        if let (KindToken::Edit, Some(target)) = (mark, target) {
            // A change to a file is about the file: its name comes first, then what was done.
            segments.push((
                format!("{} {target}", mark.mark()),
                ink(if lit { P.bright } else { P.text }),
            ));
            let done: Vec<&str> = [title, summary.unwrap_or("")]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect();
            if !done.is_empty() {
                segments.push((format!("  {}", done.join(" · ")), ink(P.dim)));
            }
        } else {
            // A tool's name is a column of its own, so the things calls were aimed at line up.
            let named = match (kind == Kind::ToolCall, title.is_empty()) {
                (true, _) => format!("{} {} ", mark.mark(), fit(title, 5)),
                (false, true) => format!("{} ", mark.mark()),
                (false, false) => format!("{} {title} ", mark.mark()),
            };
            segments.push((named, ink(mark.ink(&P))));
            if let Some(target) = target {
                segments.push((target.to_string(), ink(if lit { P.bright } else { P.text })));
            }
            match summary {
                // With neither a title nor a target the summary is the row: a command's own text.
                Some(summary) if title.is_empty() && target.is_none() => {
                    segments.push((summary.to_string(), ink(mark.ink(&P))))
                }
                Some(summary) => segments.push((format!("  {summary}"), ink(P.dim))),
                None => {}
            }
        }
    }
    segments.extend(grade_mark(row)?);
    Ok(vec![fitted(segments, ground, columns)])
}

/// A row of MIND: who said it, then what was said, wrapped to the block and kept to a few
/// lines; then an empty line, because prose needs air where calls do not.
fn mind_row(row: &Value, view: &View<'_>, columns: usize) -> Result<Vec<Line>, String> {
    let (kind, time, ground) = opening(row, view)?;
    let mark = mark_of(kind);
    let (who, who_ink, body_ink, most) = match mark {
        KindToken::Prompt => (
            bounded(row, "title").unwrap_or("operator"),
            P.bright,
            P.bright,
            4,
        ),
        KindToken::Think => ("thinking", P.dim, P.dim, 2),
        KindToken::Msg => (
            bounded(row, "title").unwrap_or("message"),
            P.bright,
            P.text,
            3,
        ),
        _ => (bounded(row, "title").unwrap_or(""), P.text, P.text, 3),
    };
    let mut head = vec![
        (format!("{time} "), ink(P.faint)),
        (format!("{} {who}", mark.mark()), ink(who_ink)),
    ];
    if let (KindToken::Msg, Some(to)) = (mark, bounded(row, "target")) {
        head.push((format!("  → {to}"), ink(P.dim)));
    }
    head.extend(grade_mark(row)?);
    let mut out = vec![fitted(head, ground, columns)];

    let room = columns.saturating_sub(TIME).max(1);
    let mut body = wrap(bounded(row, "summary").unwrap_or(""), room);
    let more = body.len() > most || cut(row, "summary");
    body.truncate(most);
    if let (true, Some(last)) = (more, body.last_mut()) {
        // There is more than is shown, here or in the record: say so on the last line.
        *last = fit(&format!("{last} …"), room).trim_end().to_string();
        if !last.ends_with('…') {
            last.push('…');
        }
    }
    for line in body {
        out.push(vec![Segment {
            text: format!("{}{line}", " ".repeat(TIME)),
            ink: Some(ink(body_ink)),
            ground,
        }]);
    }
    out.push(Vec::new());
    Ok(out)
}

// ---- the second shelf -------------------------------------------------------------------------

/// One line of the agent's own terminal, as it stands.
fn terminal_line(row: &Value, _: &View<'_>, columns: usize) -> Result<Vec<Line>, String> {
    let recorded = bounded(row, "summary");
    let line = recorded
        .map(|s| {
            if s.is_empty() {
                "Terminal text unavailable"
            } else {
                s
            }
        })
        .or_else(|| {
            row.at(&["text"]).and_then(|v| {
                if let Value::Text(s) = v {
                    Some(s.as_ref())
                } else {
                    None
                }
            })
        })
        .ok_or_else(|| "terminal row has no text".to_owned())?;
    Ok(vec![vec![Segment::ink(
        fit(line, columns).trim_end(),
        ink(P.text),
    )]])
}

/// One step of the agent's plan: done, in hand, or still to do.
fn plan_row(row: &Value, _: &View<'_>, columns: usize) -> Result<Vec<Line>, String> {
    if let Some(summary) = bounded(row, "summary") {
        let summary = if summary.is_empty() {
            "Plan text unavailable"
        } else {
            summary
        };
        return Ok(vec![vec![Segment::ink(
            fit(summary, columns).trim_end(),
            ink(P.text),
        )]]);
    }
    let (mark, colour) = match text(row, "state")? {
        "done" => ("✓", P.good),
        "doing" => ("▸", P.bright),
        "todo" => ("·", P.dim),
        other => return Err(format!("`{other}` is not a state a step can be in")),
    };
    let step = fit(text(row, "text")?, columns.saturating_sub(2));
    Ok(vec![vec![
        Segment::ink(&format!("{mark} "), ink(colour)),
        Segment::ink(
            step.trim_end(),
            ink(if mark == "·" { P.dim } else { P.text }),
        ),
    ]])
}

/// One record linked to the selected row, and how: a cause, an effect, the proof.
fn link_row(row: &Value, _: &View<'_>, columns: usize) -> Result<Vec<Line>, String> {
    let mark = match row.at(&["kind"]) {
        Some(Value::Text(kind)) => Some(mark_of(kind.parse::<Kind>().map_err(|e| e.to_string())?)),
        _ => None,
    };
    let relation = text(row, "relation")?;
    let what = fit(
        text(row, "text")?,
        columns.saturating_sub(2 + relation.chars().count() + 1),
    );
    Ok(vec![vec![
        mark.map_or_else(
            || Segment::ink("· ", ink(P.dim)),
            |m| Segment::ink(&format!("{} ", m.mark()), ink(m.ink(&P))),
        ),
        Segment::ink(&format!("{what} "), ink(P.text)),
        Segment::ink(relation, ink(P.dim)),
    ]])
}

#[cfg(test)]
mod tidewatch_tests {
    use super::*;
    use crate::bind::rich::rich;
    use crate::store::Store;
    use leash_testkit::sample::tidewatch_records;
    use std::collections::BTreeMap;

    #[test]
    fn tidewatch_evidence_counts_draw_the_held_and_gap_marks() {
        let mut counts = BTreeMap::new();
        for record in tidewatch_records() {
            if record.body["id"] == "rook" {
                *counts.entry(record.grade.name()).or_insert(0) += 1;
            }
        }
        let values = counts
            .into_iter()
            .map(|(grade, count)| {
                Value::record([("grade", Value::text(grade)), ("count", Value::Int(count))])
            })
            .collect();
        let store = Store::new();
        let Formatted::Lines(lines) =
            grade_counts(&Value::List(values), &View::of(&store)).unwrap()
        else {
            panic!("grade counts should render as lines");
        };
        let text = rich(&lines).text;
        assert!(text.lines().next().unwrap().contains("▪ 1 held"));
        assert!(text.lines().nth(1).unwrap().contains("? 1 gap"));
    }
}
