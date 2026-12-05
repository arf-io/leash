//! The lens panel's formatters: what the selected record is, did and rests on.
//!
//! In M0 the lens is a read-only preview on the Pack screen, bound to the detail, effects
//! and linked queries. The daemon does not record those surfaces yet, so the head says so
//! once and the other sections stay quiet (rule 10); the sample world fills them for the
//! golden frames. The shapes here are the architect's sketch of the M1 projections and are
//! retyped against `leash-api` when those land.

use serde_json::json;

use leash_model::Kind;

use super::{clock_s, duration, fit, grade, identity, ink, int, list, mark_of, text};
use crate::bind::engine::{Formatted, Formatters, View};
use crate::bind::rich::{Line, Segment};
use crate::store::Value;
use crate::tokens::{KindToken, LEASH_PALETTE as P};

/// Add the lens panel's formatters.
pub fn add_to(formatters: &mut Formatters) {
    formatters.add("lens_title", lens_title);
    formatters.add("lens_head", lens_head);
    formatters.add("lens_files", lens_files);
    formatters.add("lens_procs", lens_procs);
    formatters.add("lens_cause", lens_cause);
    formatters.add("lens_proof", lens_proof);
}

fn lines(lines: Vec<Line>) -> Result<Formatted, String> {
    Ok(Formatted::Lines(lines))
}

/// ` LENS · tool call `: what kind of record stands in the lens, in the selected agent's
/// dimmed hue when the lanes hold that agent.
fn lens_title(kind: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let Value::Text(kind) = kind else {
        return Err(format!("a record's kind is text, not {}", kind.kind()));
    };
    kind.parse::<Kind>().map_err(|error| error.to_string())?;
    let hue = match view.get("selected") {
        Some(Value::Text(selected)) => view
            .row("lanes", selected)
            .and_then(|lane| lane.at(&["identity"]))
            .and_then(|who| identity(who).ok())
            .map(|identity| identity.dim),
        _ => None,
    };
    Ok(Formatted::Field(json!({
        "text": format!(" LENS · {} ", kind.replace('.', " ")),
        "style": { "foreground": format!("#{:06x}", ink(hue.unwrap_or(P.dim))) },
    })))
}

/// The head: what the record is and when, from the typed RecordDetail; and who made it,
/// how it went and what it touched, where a richer source carries those. M0's detail has
/// only the record's own fields; the rest arrive with the M1 projections, and a head
/// without them says less rather than refusing.
fn lens_head(detail: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let kind: Kind = text(detail, "kind")?
        .parse::<Kind>()
        .map_err(|error| error.to_string())?;
    let mark = mark_of(kind);
    let offset = match view.get("utc_offset_s") {
        Some(Value::Int(offset)) => *offset,
        _ => 0,
    };
    let when = clock_s(super::when_s(text(detail, "at")?)?, offset);
    let what = match detail.at(&["tool"]) {
        Some(Value::Text(tool)) => tool.to_string(),
        _ => text(detail, "kind")?.replace('.', " "),
    };
    let mut first = vec![Segment::ink(
        &format!("{} {}", mark.mark(), what),
        ink(mark.ink(&P)),
    )];
    if let Some(agent) = detail
        .at(&["agent"])
        .filter(|value| !matches!(value, Value::Null))
    {
        let who = identity(agent)?;
        first.push(Segment::ink("  by ", ink(P.dim)));
        first.push(Segment::ink(
            &format!("{} {}", who.sigil, text(agent, "name")?),
            ink(who.hue),
        ));
    }
    let mut second = when;
    if let Some(Value::Int(ms)) = detail.at(&["duration_ms"]) {
        second.push_str(&format!(" · {}", duration(*ms)));
    }
    if let Some(Value::Text(exit)) = detail.at(&["exit"]) {
        second.push_str(&format!(" · exit {exit}"));
    }
    let mut out = vec![first, vec![Segment::ink(&second, ink(P.dim))]];
    if let Some(Value::Text(target)) = detail.at(&["target"]) {
        out.push(vec![Segment::ink(&fit(target, 40), ink(P.bright))]);
    }
    if let Some(Value::Int(added)) = detail.at(&["added"]) {
        let mut counts = format!("+{added} −{}", int(detail, "removed")?);
        if let (Some(Value::Int(before)), Some(Value::Int(after))) = (
            detail.at(&["version_before"]),
            detail.at(&["version_after"]),
        ) {
            counts.push_str(&format!("   v{before} → v{after}"));
        }
        out.push(vec![Segment::ink(&counts, ink(P.mint))]);
    }
    Ok(Formatted::Lines(out))
}

/// Every file the call changed, each with what happened and how sure Leash is of it.
fn lens_files(effects: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let files = list(effects, "files")?;
    let mut out: Vec<Line> = vec![vec![
        Segment::ink("FILES THIS CALL CHANGED", ink(P.faint)),
        Segment::ink(&format!("   {}", int(effects, "count")?), ink(P.text)),
    ]];
    for file in files {
        let ignored = matches!(file.at(&["ignored"]), Some(Value::Bool(true)));
        let named = matches!(file.at(&["named"]), Some(Value::Bool(true)));
        let counts = match file.at(&["added"]) {
            Some(Value::Int(added)) => {
                format!("  +{added} −{}", int(file, "removed")?)
            }
            _ => String::new(),
        };
        let (path_ink, did_ink) = match (ignored, counts.is_empty()) {
            (true, _) => (P.dim, P.faint),
            (false, false) => (P.bright, P.text),
            (false, true) => (P.text, P.dim),
        };
        let did = format!(
            "{}{}{}",
            text(file, "did")?,
            counts,
            if ignored { " · ignored" } else { "" }
        );
        let path_ink = if named { P.bright } else { path_ink };
        out.push(vec![
            Segment::ink(
                &format!(
                    "{} {}",
                    KindToken::Edit.mark(),
                    fit(text(file, "path")?, 18)
                ),
                ink(path_ink),
            ),
            Segment::ink(&did, ink(did_ink)),
        ]);
        if let Some(Value::Text(note)) = file.at(&["note"]) {
            let mut line = vec![Segment::ink(&format!("    {note} "), ink(P.dim))];
            if let Some(Value::Text(of)) = file.at(&["grade"]) {
                let grade = grade(of)?;
                line.push(Segment::ink(grade.mark(), ink(grade.ink(&P))));
            }
            out.push(line);
        }
    }
    lines(out)
}

/// The processes the call started, and whether anything reached the network.
fn lens_procs(effects: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let procs = list(effects, "procs")?;
    let mut out: Vec<Line> = vec![vec![
        Segment::ink("PROCESSES IT STARTED", ink(P.faint)),
        Segment::ink(&format!("      {}", procs.len()), ink(P.text)),
    ]];
    for proc in procs {
        out.push(vec![
            Segment::ink(
                &format!("{} {} ", KindToken::Os.mark(), text(proc, "cmd")?),
                ink(P.text),
            ),
            Segment::ink(text(proc, "args")?, ink(P.dim)),
        ]);
    }
    out.push(match int(effects, "connections")? {
        0 => vec![Segment::ink(
            &format!("{} no connections", KindToken::Net.mark()),
            ink(P.faint),
        )],
        n => vec![Segment::ink(
            &format!("{} {n} connections", KindToken::Net.mark()),
            ink(KindToken::Net.ink(&P)),
        )],
    });
    lines(out)
}

/// The chain behind the call, one record a step, falling to this call.
fn lens_cause(chain: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let Value::List(steps) = chain else {
        return Err(format!(
            "the cause is a list of steps, not {}",
            chain.kind()
        ));
    };
    let mut out: Vec<Line> = vec![vec![Segment::ink("WHY IT HAPPENED", ink(P.faint))]];
    for (position, step) in steps.iter().enumerate() {
        let last = position + 1 == steps.len();
        // The thread falls step to step; the last step hangs from its elbow directly.
        if position > 0 && !last {
            out.push(vec![Segment::ink(" │", ink(P.line))]);
        }
        let kind: Kind = text(step, "kind")?
            .parse::<Kind>()
            .map_err(|error| error.to_string())?;
        let mark = mark_of(kind);
        let mut line: Line = Vec::new();
        if last {
            line.push(Segment::ink(" └ ", ink(P.line)));
        }
        line.push(Segment::ink(
            &format!("{} ", mark.mark()),
            ink(mark.ink(&P)),
        ));
        match step.at(&["who"]) {
            Some(Value::Text(who)) => {
                line.push(Segment::ink(who, ink(P.text)));
                line.push(Segment::ink(
                    &format!("  {}", text(step, "text")?),
                    ink(P.dim),
                ));
            }
            _ => line.push(Segment::ink(text(step, "text")?, ink(P.text))),
        }
        out.push(line);
    }
    lines(out)
}

/// What vouches for the call, check by check, each with its grade; a gap is a gap.
fn lens_proof(checks: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let Value::List(checks) = checks else {
        return Err(format!(
            "the proof is a list of checks, not {}",
            checks.kind()
        ));
    };
    let mut out: Vec<Line> = vec![vec![Segment::ink("HOW SURE", ink(P.faint))]];
    for check in checks {
        let grade = grade(text(check, "grade")?)?;
        let worry = matches!(
            grade,
            crate::tokens::GradeToken::Gap | crate::tokens::GradeToken::Failed
        );
        let of_ink = if worry { grade.ink(&P) } else { P.text };
        let note_ink = if worry { grade.ink(&P) } else { P.dim };
        // The lens stands 40 columns wide in the document; the widest note (20) and the
        // two-cell witnessed mark leave 17 for what the check is of.
        out.push(vec![
            Segment::ink(&format!("{} ", grade.mark()), ink(grade.ink(&P))),
            Segment::ink(&format!("{} ", fit(text(check, "of")?, 17)), ink(of_ink)),
            Segment::ink(text(check, "note")?, ink(note_ink)),
        ]);
    }
    lines(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bind::rich::rich;
    use crate::store::Store;

    fn text_of(formatted: Result<Formatted, String>) -> String {
        match formatted.expect("the value is formatted") {
            Formatted::Lines(lines) => rich(&lines).text,
            Formatted::Field(value) => value["text"].as_str().expect("a titled field").into(),
        }
    }

    #[test]
    fn the_title_names_the_kind_in_words() {
        let store = Store::new();
        let view = View::of(&store);
        assert_eq!(
            text_of(lens_title(&Value::text("tool.call"), &view)),
            " LENS · tool call "
        );
        assert!(
            lens_title(&Value::text("sorcery"), &view).is_err(),
            "a kind the model lacks is refused, not drawn"
        );
    }

    #[test]
    fn a_lean_record_detail_still_heads_the_lens() {
        // M0's daemon serves RecordDetail with only the record's own fields; the head
        // says less rather than refusing, and shows nothing it was not given.
        let store = Store::new();
        let detail = Value::record([
            ("record", Value::text("rc_084415")),
            ("at", Value::text("2026-12-01T14:31:07.000000Z")),
            ("kind", Value::text("tool.call")),
            ("grade", Value::text("signed")),
        ]);
        let text = text_of(lens_head(&detail, &View::of(&store)));
        assert_eq!(
            text.lines().collect::<Vec<_>>(),
            ["ƒ tool call", "14:31:07"]
        );
    }

    #[test]
    fn a_files_row_tells_ignored_from_named_and_counts_its_changes() {
        let store = Store::new();
        let view = View::of(&store);
        let effects = Value::record([
            ("count", Value::Int(2)),
            (
                "files",
                Value::List(vec![
                    Value::record([
                        ("path", Value::text("append.rs")),
                        ("did", Value::text("modify")),
                        ("added", Value::Int(18)),
                        ("removed", Value::Int(4)),
                        ("note", Value::text("v41 → v42 · tool · fs")),
                        ("grade", Value::text("signed")),
                        ("named", Value::Bool(true)),
                    ]),
                    Value::record([
                        ("path", Value::text("target/…/dep")),
                        ("did", Value::text("rebuilt")),
                        ("ignored", Value::Bool(true)),
                    ]),
                ]),
            ),
        ]);
        let text = text_of(lens_files(&effects, &view));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "FILES THIS CALL CHANGED   2");
        assert!(lines[1].contains("append.rs") && lines[1].ends_with("modify  +18 −4"));
        assert!(lines[2].contains("v41 → v42 · tool · fs ✓"));
        assert!(lines[3].ends_with("rebuilt · ignored"), "{}", lines[3]);
    }

    #[test]
    fn the_cause_is_a_thread_with_its_last_step_on_the_elbow() {
        let store = Store::new();
        let view = View::of(&store);
        let step = |kind: &str, text: &str| {
            Value::record([("kind", Value::text(kind)), ("text", Value::text(text))])
        };
        let chain = Value::List(vec![
            step("prompt", "make it retain"),
            step("exchange.request", "x_1"),
            step("tool.call", "this call"),
        ]);
        let text = text_of(lens_cause(&chain, &view));
        assert_eq!(
            text.lines().collect::<Vec<_>>(),
            [
                "WHY IT HAPPENED",
                "❯ make it retain",
                " │",
                "⇄ x_1",
                " └ ƒ this call"
            ]
        );
    }

    #[test]
    fn every_proof_row_fits_the_lens_and_a_gap_wears_the_gaps_ink() {
        let store = Store::new();
        let view = View::of(&store);
        let checks = Value::List(vec![
            Value::record([
                ("of", Value::text("ledger §48,207")),
                ("grade", Value::text("witnessed")),
                ("note", Value::text("forge co-signed")),
            ]),
            Value::record([
                ("of", Value::text("append.rs.orig")),
                ("grade", Value::text("gap")),
                ("note", Value::text("no tool call owns it")),
            ]),
        ]);
        let Ok(Formatted::Lines(lines)) = lens_proof(&checks, &view) else {
            panic!("the proof is lines")
        };
        for line in &lines {
            let width: usize = line
                .iter()
                .map(|segment| segment.text.chars().count())
                .sum();
            assert!(width <= 40, "a proof row fits the lens: {width}");
        }
        let gap = &lines[2];
        let gap_ink = Some(ink(crate::tokens::GradeToken::Gap.ink(&P)));
        assert!(
            gap.iter().all(|segment| segment.ink == gap_ink),
            "a gap wears the gap's ink whole"
        );
    }
}
