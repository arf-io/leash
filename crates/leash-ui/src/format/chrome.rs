//! The formatters of the frame every screen shares: the trail, the clock, and whom the
//! composer addresses and what it holds. All four read the view alone.

use super::{identity, ink, text};
use crate::bind::engine::{Formatted, Formatters, View};
use crate::bind::rich::Segment;
use crate::store::Value;
use crate::tokens::LEASH_PALETTE as P;

/// Add the shared frame's formatters.
pub fn add_to(formatters: &mut Formatters) {
    formatters.add("trail", trail);
    formatters.add("clock_now", clock_now);
    formatters.add("address", address);
    formatters.add("draft", draft);
}

/// The trail of pivots: the pack, then each place or object on the way, the last one lit.
/// `tidewatch  ›  pack  ›  rook`.
fn trail(crumbs: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let Value::List(crumbs) = crumbs else {
        return Err(format!(
            "the trail is a list of names, not {}",
            crumbs.kind()
        ));
    };
    let mut line = Vec::new();
    for (position, crumb) in crumbs.iter().enumerate() {
        let Value::Text(crumb) = crumb else {
            return Err(format!(
                "a step of the trail is a name, not {}",
                crumb.kind()
            ));
        };
        if position > 0 {
            line.push(Segment::ink("  ›  ", ink(P.faint)));
        }
        // The pack stands first and is never the lit one; the last step is where the operator is.
        let lit = position > 0 && position + 1 == crumbs.len();
        line.push(Segment::ink(
            crumb,
            ink(if lit { P.bright } else { P.text }),
        ));
    }
    Ok(Formatted::Lines(vec![line]))
}

/// The time now, on the operator's clock: `14:32:11`. `now` is microseconds since the epoch,
/// the wire's own unit, kept in the view by the live client from the daemon's heartbeat and
/// the host's injected clock.
fn clock_now(now: &Value, view: &View<'_>) -> Result<Formatted, String> {
    let Value::Int(micros) = now else {
        return Err(format!(
            "now is a whole number of microseconds, not {}",
            now.kind()
        ));
    };
    let offset = match view.get("utc_offset_s") {
        Some(Value::Int(offset)) => *offset,
        _ => 0,
    };
    let of_day = (micros.div_euclid(1_000_000) + offset).rem_euclid(86_400);
    Ok(Formatted::Field(serde_json::Value::String(format!(
        "{:02}:{:02}:{:02}",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60
    ))))
}

/// Whom the composer addresses, in that player's hue: `❯ @rook`.
fn address(to: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let hue = identity(to)?.hue;
    Ok(Formatted::Lines(vec![vec![
        Segment::ink("❯ ", ink(P.dim)),
        Segment::ink(&format!("@{}", text(to, "name")?), ink(hue)),
    ]]))
}

/// What the composer holds, not yet sent.
fn draft(draft: &Value, _: &View<'_>) -> Result<Formatted, String> {
    let Value::Text(draft) = draft else {
        return Err(format!("a draft is text, not {}", draft.kind()));
    };
    Ok(Formatted::Lines(vec![vec![Segment::ink(
        draft,
        ink(P.bright),
    )]]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bind::rich::rich;
    use crate::store::Store;

    fn shown(formatted: Result<Formatted, String>) -> String {
        match formatted.expect("the value is formatted") {
            Formatted::Lines(lines) => rich(&lines).text,
            Formatted::Field(value) => value.as_str().expect("a text field").to_string(),
        }
    }

    #[test]
    fn the_trail_names_the_pack_then_the_way_and_lights_the_last_step() {
        let store = Store::new();
        let view = View::of(&store);
        let crumbs =
            |names: &[&str]| Value::List(names.iter().map(|name| Value::text(name)).collect());
        assert_eq!(
            shown(trail(&crumbs(&["tidewatch", "pack", "rook"]), &view)),
            "tidewatch  ›  pack  ›  rook"
        );
        let Ok(Formatted::Lines(lines)) = trail(&crumbs(&["tidewatch", "pack", "rook"]), &view)
        else {
            panic!("the trail is a line")
        };
        let inks: Vec<Option<u32>> = lines[0].iter().map(|segment| segment.ink).collect();
        assert_eq!(
            inks,
            [
                Some(ink(P.text)),
                Some(ink(P.faint)),
                Some(ink(P.text)),
                Some(ink(P.faint)),
                Some(ink(P.bright))
            ]
        );
        let Ok(Formatted::Lines(alone)) = trail(&crumbs(&["tidewatch"]), &view) else {
            panic!("the trail is a line")
        };
        assert_eq!(
            alone[0][0].ink,
            Some(ink(P.text)),
            "the pack alone is not lit"
        );
        assert!(trail(&Value::text("tidewatch"), &view).is_err());
    }

    #[test]
    fn the_clock_and_the_composer_read_the_view() {
        let mut store = Store::new();
        assert_eq!(
            shown(clock_now(
                &Value::Int(1_796_135_531_999_999),
                &View::of(&store)
            )),
            "14:32:11"
        );
        store
            .apply(&[crate::store::Change::Single {
                name: "$utc_offset_s".into(),
                value: Value::Int(-18_000),
            }])
            .unwrap();
        assert_eq!(
            shown(clock_now(
                &Value::Int(1_796_135_531_999_999),
                &View::of(&store)
            )),
            "09:32:11"
        );
        let view = View::of(&store);
        let rook = Value::record([
            ("name", Value::text("rook")),
            ("ordinal", Value::Int(0)),
            ("role", Value::text("implementer")),
        ]);
        assert_eq!(shown(address(&rook, &view)), "❯ @rook");
        assert_eq!(
            shown(draft(&Value::text("line 212: keep the proof"), &view)),
            "line 212: keep the proof"
        );
        assert!(
            clock_now(&Value::text("noon"), &view).is_err()
                && draft(&Value::Int(1), &view).is_err()
        );
    }
}
