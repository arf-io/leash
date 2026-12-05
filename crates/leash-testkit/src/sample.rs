//! Synthetic data for the sample world.
//!
//! The gate condition on the screens is that no element shows its document's sample
//! content: a bound element whose query has not arrived is blank, and a frame drawn from
//! an empty store carries only furniture. The test for it walks the sample world's JSON,
//! takes every string it holds, and requires each to be absent from that frame.

mod tidewatch;

pub use tidewatch::{tidewatch_records, TIDEWATCH_JOURNAL};

/// Every string value in `json`, depth first, deduplicated. Keys are not values: a query
/// named `holds` may share a word with a key line; its rows' contents may not.
pub fn string_leaves(json: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    collect(json, &mut out);
    out.sort();
    out.dedup();
    out
}

fn collect(json: &serde_json::Value, out: &mut Vec<String>) {
    match json {
        serde_json::Value::String(text) => out.push(text.clone()),
        serde_json::Value::Array(items) => items.iter().for_each(|item| collect(item, out)),
        serde_json::Value::Object(fields) => fields.values().for_each(|value| collect(value, out)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_string_is_found_once_and_nothing_else_is() {
        let json = serde_json::json!({
            "name": "tidewatch",
            "rows": [
                { "who": "rook", "count": 7, "live": true },
                { "who": "rook", "note": null }
            ]
        });
        assert_eq!(string_leaves(&json), ["rook", "tidewatch"]);
    }
}
