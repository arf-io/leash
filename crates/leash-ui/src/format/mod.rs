//! Formatters: the pure functions that turn a store value into what an element shows.
//!
//! This is the one place, with the design tokens, where Rust knows a colour, a glyph or a
//! width (rule 1 of the binding design). Each screen has a module here; a binding map names
//! a formatter after a `|`.

use leash_model::{Kind, Timestamp};

use crate::bind::engine::Formatters;
use crate::bind::rich::Colour;
use crate::store::Value;
use crate::tokens::{
    agent_identity, AgentIdentity, AgentStateToken, GradeToken, KindToken, Rgba, CHIEF_IDENTITY,
    LEASH_PALETTE,
};

pub mod agent;
pub mod chrome;
pub mod lens;
pub mod pack;

/// Every formatter Leash's screens name: the stock ones and each screen's.
pub fn all() -> Formatters {
    let mut formatters = Formatters::stock();
    chrome::add_to(&mut formatters);
    pack::add_to(&mut formatters);
    lens::add_to(&mut formatters);
    agent::add_to(&mut formatters);
    formatters
}

/// The mark of a kind of record. Shape is what: the model has some forty kinds and the design
/// has seventeen shapes, the same in every feed, list and lane (SPEC 5.4), so several kinds
/// share a shape. The match has no wildcard: a kind added to the model does not compile
/// here until someone has said what it looks like.
pub fn mark_of(kind: Kind) -> KindToken {
    use Kind::*;
    match kind {
        Prompt => KindToken::Prompt,
        // What players say to each other and to agents, and what they stake at the table.
        Message | Mandate | Delegation | Comment | Claim | Con | Vote | Presence => KindToken::Msg,
        Prose => KindToken::Prose,
        Thinking => KindToken::Think,
        ToolCall => KindToken::Tool,
        ToolResult => KindToken::Result,
        Shell | Terminal => KindToken::Shell,
        FsObservation => KindToken::Edit,
        ExchangeRequest | ExchangeResponse | ExchangeRewrite => KindToken::Wire,
        Net => KindToken::Net,
        // A process, and an agent's own beginning and end.
        Process | Launch | Life => KindToken::Os,
        // Everything that stops an agent to ask.
        PermissionRequest | HoldOpened | HoldAnswered | Breaker => KindToken::Hold,
        Plan => KindToken::Plan,
        Usage => KindToken::Usage,
        // What is known and what is carried forward.
        MemoryItem | MemoryPromotion | MemoryDecay | ContextPack | Relay => KindToken::Memory,
        // What the proof plane holds.
        Decision | Receipt | Witness | Verification | Gap => KindToken::Record,
        Git => KindToken::Git,
    }
}

/// A token colour as a segment's ink or ground.
pub fn ink(colour: Rgba) -> Colour {
    (u32::from(colour.r) << 16) | (u32::from(colour.g) << 8) | u32::from(colour.b)
}

/// Text cut or padded to exactly `width` cells: longer text ends in an ellipsis. Cells are
/// the SDK's own measure ([`crate::host::text_cells`]): a wide ideograph is two, a cluster
/// of many scalars one glyph, so a column of these never drifts under real text.
pub fn fit(text: &str, width: usize) -> String {
    let clusters = crate::host::text_clusters(text);
    let total: usize = clusters.iter().map(|(_, cells)| cells).sum();
    if total <= width {
        return format!("{text}{}", " ".repeat(width - total));
    }
    let mut out = String::new();
    let mut used = 0;
    for (glyph, cells) in &clusters {
        if used + cells > width.saturating_sub(1) {
            break;
        }
        out.push_str(glyph);
        used += cells;
    }
    out.push('…');
    used += 1;
    // A wide glyph stopped short of the edge leaves a cell; it is padded, never split.
    out.push_str(&" ".repeat(width.saturating_sub(used)));
    out
}

/// A count as an operator reads it at a glance: 950, 8k, 182k, 1M, 1.2M.
pub fn short_count(count: i64) -> String {
    match count {
        ..=999 => count.to_string(),
        1_000..=999_499 => format!("{}k", (count + 500) / 1000),
        _ => {
            let tenths = (count + 50_000) / 100_000;
            if tenths % 10 == 0 {
                format!("{}M", tenths / 10)
            } else {
                format!("{}.{}M", tenths / 10, tenths % 10)
            }
        }
    }
}

/// The role whose agent carries the bright neutral in place of a hue: it speaks for the
/// operator and is not one of the pack.
const CHIEF: &str = "chief of staff";

/// Who an agent is on screen: its sigil and hues, for life, from its ordinal. `of` is any
/// record with `ordinal` and `role`: a lane, or an agent's identity.
pub fn identity(of: &Value) -> Result<AgentIdentity, String> {
    if matches!(of.at(&["role"]), Some(Value::Text(role)) if &**role == CHIEF) {
        return Ok(CHIEF_IDENTITY);
    }
    let ordinal = int(of, "ordinal")?;
    usize::try_from(ordinal)
        .map(agent_identity)
        .map_err(|_| format!("an agent's ordinal is not negative, and this is {ordinal}"))
}

/// The ink of an agent's state.
pub fn state_ink(state: &str) -> Result<Rgba, String> {
    [
        AgentStateToken::Working,
        AgentStateToken::Waiting,
        AgentStateToken::Held,
        AgentStateToken::Idle,
        AgentStateToken::Listening,
        AgentStateToken::Done,
    ]
    .into_iter()
    .find(|token| token.key() == state)
    .map(|token| token.ink(&LEASH_PALETTE))
    .ok_or_else(|| format!("`{state}` is not a state an agent can be in"))
}

/// The grade a record's row names.
pub fn grade(name: &str) -> Result<GradeToken, String> {
    GradeToken::ALL
        .into_iter()
        .find(|token| token.key() == name)
        .ok_or_else(|| format!("`{name}` is not a grade"))
}

/// A record's time as the operator's clock shows it: `14:31:07`. `at` is the model's
/// timestamp, in UTC; `utc_offset_s` is where the operator is, which the view holds, so the
/// same store and view give the same text on any machine.
pub fn clock(at: &str, utc_offset_s: i64) -> Result<String, String> {
    let at: Timestamp = at.parse().map_err(|_| format!("`{at}` is not a time"))?;
    let seconds = (at.unix_micros().div_euclid(1_000_000) + utc_offset_s).rem_euclid(86_400);
    Ok(format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    ))
}

/// A moment in epoch seconds as the operator's clock shows it: `14:31:07`. The sample world
/// and the Score's buckets carry whole seconds; `utc_offset_s` is where the operator is.
pub fn clock_s(epoch_s: i64, utc_offset_s: i64) -> String {
    let of_day = (epoch_s + utc_offset_s).rem_euclid(86_400);
    format!(
        "{:02}:{:02}:{:02}",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60
    )
}

/// A timestamp's whole seconds since the epoch. The Live API carries times as the model's
/// timestamps; the screens compare them against buckets and the view's clock in seconds.
pub fn when_s(at: &str) -> Result<i64, String> {
    let at: Timestamp = at.parse().map_err(|_| format!("`{at}` is not a time"))?;
    Ok(at.unix_micros().div_euclid(1_000_000))
}

/// The clock to the minute: `14:31`, for an axis label.
pub fn clock_minute(epoch_s: i64, utc_offset_s: i64) -> String {
    let of_day = (epoch_s + utc_offset_s).rem_euclid(86_400);
    format!("{:02}:{:02}", of_day / 3600, of_day / 60 % 60)
}

/// How long something took, as it is read at a glance: 412 ms, 8.2 s, 2 min.
pub fn duration(ms: i64) -> String {
    match ms {
        ..=999 => format!("{ms} ms"),
        1_000..=59_999 => format!("{}.{} s", ms / 1000, ms % 1000 / 100),
        _ => format!("{} min", (ms + 30_000) / 60_000),
    }
}

/// Text broken into lines of at most `width` cells, at spaces. A word longer than a line is
/// cut across lines at glyph boundaries; nothing is dropped. Cells are the SDK's own
/// measure, as in [`fit`].
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut line_cells = 0;
    for word in text.split_whitespace() {
        let mut word: std::collections::VecDeque<(String, usize)> =
            crate::host::text_clusters(word).into();
        loop {
            let word_cells: usize = word.iter().map(|(_, cells)| cells).sum();
            let gap = usize::from(line_cells > 0);
            if line_cells + gap + word_cells <= width {
                if gap == 1 {
                    line.push(' ');
                    line_cells += 1;
                }
                for (glyph, _) in &word {
                    line.push_str(glyph);
                }
                line_cells += word_cells;
                break;
            }
            if line_cells > 0 {
                lines.push(std::mem::take(&mut line));
                line_cells = 0;
                continue;
            }
            // The word alone is longer than a line: fill this line and go on with the rest.
            let mut used = 0;
            while let Some((_, cells)) = word.front() {
                if used + cells > width {
                    break;
                }
                let (glyph, cells) = word.pop_front().expect("the front was just seen");
                line.push_str(&glyph);
                used += cells;
            }
            // A glyph wider than the whole line stands alone rather than vanishing.
            if used == 0 {
                if let Some((glyph, _)) = word.pop_front() {
                    line.push_str(&glyph);
                }
            }
            lines.push(std::mem::take(&mut line));
            if word.is_empty() {
                break;
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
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
    fn every_kind_has_a_mark_and_every_mark_has_a_kind() {
        let marks: Vec<KindToken> = Kind::ALL.iter().map(|kind| mark_of(*kind)).collect();
        for mark in KindToken::ALL {
            assert!(
                marks.contains(&mark),
                "no kind of record is drawn as {}",
                mark.key()
            );
        }
        // The ones a mistake would be easiest to make in.
        assert_eq!(mark_of(Kind::FsObservation), KindToken::Edit);
        assert_eq!(mark_of(Kind::ToolResult), KindToken::Result);
        assert_eq!(mark_of(Kind::HoldOpened), KindToken::Hold);
        assert_eq!(mark_of(Kind::PermissionRequest), KindToken::Hold);
        assert_eq!(mark_of(Kind::Receipt), KindToken::Record);
        assert_eq!(mark_of(Kind::Message), KindToken::Msg);
    }

    #[test]
    fn a_time_is_shown_on_the_operators_clock() {
        assert_eq!(
            clock("2026-12-01T14:31:07.000000Z", 0),
            Ok("14:31:07".into())
        );
        assert_eq!(
            clock("2026-12-01T14:31:07.999999Z", 3600),
            Ok("15:31:07".into())
        );
        assert_eq!(
            clock("2026-12-01T00:10:00.000000Z", -3600),
            Ok("23:10:00".into()),
            "the day before, by the clock"
        );
        assert_eq!(
            clock("half past two", 0),
            Err("`half past two` is not a time".into())
        );
    }

    #[test]
    fn a_duration_is_read_at_a_glance() {
        for (ms, text) in [
            (0, "0 ms"),
            (412, "412 ms"),
            (999, "999 ms"),
            (1000, "1.0 s"),
            (8200, "8.2 s"),
            (59_999, "59.9 s"),
            (60_000, "1 min"),
            (150_000, "3 min"),
        ] {
            assert_eq!(duration(ms), text);
        }
    }

    #[test]
    fn text_is_wrapped_at_spaces_and_nothing_is_dropped() {
        assert_eq!(
            wrap("make the witness retain exact records", 16),
            ["make the witness", "retain exact", "records"]
        );
        assert_eq!(wrap("  spaces   collapse  ", 40), ["spaces collapse"]);
        assert_eq!(wrap("", 10), Vec::<String>::new());
        assert_eq!(
            wrap("a verylongwordindeed b", 6),
            ["a", "verylo", "ngword", "indeed", "b"]
        );
        assert_eq!(wrap("exactly ten", 11), ["exactly ten"]);
        for width in 1..30 {
            let lines = wrap(
                "Retention has to come before the co-sign, or a crash leaves a signed head.",
                width,
            );
            assert!(
                lines.iter().all(|line| line.chars().count() <= width),
                "width {width}: {lines:?}"
            );
            assert_eq!(
                lines.join("").replace(' ', ""),
                "Retentionhastocomebeforetheco-sign,oracrashleavesasignedhead."
            );
        }
    }

    #[test]
    fn an_agent_is_its_ordinal_for_life_and_the_chief_is_the_bright_neutral() {
        let lane = |ordinal: Value, role: &str| {
            Value::record([("ordinal", ordinal), ("role", Value::text(role))])
        };
        assert_eq!(
            identity(&lane(Value::Int(0), "implementer")),
            Ok(agent_identity(0))
        );
        assert_eq!(
            identity(&lane(Value::Int(5), "bench")),
            Ok(agent_identity(5))
        );
        assert_eq!(
            identity(&lane(Value::Null, "chief of staff")),
            Ok(CHIEF_IDENTITY)
        );
        assert_eq!(
            identity(&lane(Value::Int(3), "chief of staff")),
            Ok(CHIEF_IDENTITY),
            "the role decides, whatever the ordinal"
        );
        assert!(identity(&lane(Value::Int(-1), "bench")).is_err());
        assert!(state_ink("held").is_ok() && state_ink("asleep").is_err());
        assert_eq!(grade("witnessed"), Ok(GradeToken::Witnessed));
        assert!(grade("certain").is_err());
    }

    #[test]
    fn width_is_the_sdks_measure_not_a_count_of_characters() {
        use crate::host::text_cells;
        assert_eq!(text_cells("rook"), 4);
        assert_eq!(text_cells("日本語"), 6, "an ideograph is two cells");
        assert_eq!(text_cells("e\u{301}"), 1, "a combining mark rides its base");
        assert_eq!(text_cells(""), 0);
        assert_eq!(fit("日本語", 5), "日本…");
        assert_eq!(
            fit("日本語", 4),
            "日… ",
            "a wide glyph short of the edge is padded, never split"
        );
        assert_eq!(fit("日本語", 6), "日本語");
        assert_eq!(wrap("緑の 証明 ledger", 6), ["緑の", "証明", "ledger"]);
        assert_eq!(
            wrap("日本語の証明", 4),
            ["日本", "語の", "証明"],
            "a long word is cut at glyph boundaries"
        );
    }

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
        assert_eq!(short_count(1_000_000), "1M");
        assert_eq!(short_count(999_500), "1M");
        assert_eq!(short_count(1_950_000), "2M");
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
