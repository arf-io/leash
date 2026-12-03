//! One byte string for one JSON value, whatever order or notation it arrived in.
//!
//! Keys are sorted by their UTF-8 bytes and there is no white space. A number is written in plain
//! decimal with the fewest digits that read back as the same number, so `1`, `1.0` and `1e0` agree.
//! PostgreSQL's `jsonb` rewrites numbers in exactly those ways, and a record must keep its id there.

use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CanonicalError {
    /// `jsonb` cannot hold U+0000. The original bytes belong in custody, where they can be kept.
    #[error("the text contains U+0000, which the store cannot hold; keep it in custody instead")]
    Nul,
}

/// The canonical bytes of `value`, as text.
pub fn canonical_json(value: &Value) -> Result<String, CanonicalError> {
    let mut out = String::new();
    write(value, &mut out)?;
    Ok(out)
}

fn write(value: &Value, out: &mut String) -> Result<(), CanonicalError> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(n) => out.push_str(&number(n)),
        Value::String(s) => text(s, out)?,
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(item, out)?;
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
            out.push('{');
            for (i, (key, item)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                text(key, out)?;
                out.push(':');
                write(item, out)?;
            }
            out.push('}');
        }
    }
    Ok(())
}

fn number(n: &serde_json::Number) -> String {
    if let Some(i) = n.as_i64() {
        return i.to_string();
    }
    if let Some(u) = n.as_u64() {
        return u.to_string();
    }
    match n.as_f64() {
        Some(0.0) => "0".to_owned(), // -0.0 as well: jsonb has no negative zero
        Some(f) => f.to_string(),    // shortest digits that read back, never an exponent
        None => n.to_string(),
    }
}

fn text(s: &str, out: &mut String) -> Result<(), CanonicalError> {
    out.push('"');
    for c in s.chars() {
        match c {
            '\0' => return Err(CanonicalError::Nul),
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    Ok(())
}
