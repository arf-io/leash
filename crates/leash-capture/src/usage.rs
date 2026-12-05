//! Account for cumulative provider counters under the store append lock.

use crate::native::ImportError;
use leash_model::{Draft, Kind, Plane, Record};
use leash_store::Batch;
use serde_json::json;

pub(crate) fn append_usage(
    batch: &mut Batch<'_>,
    records: &mut Vec<Record>,
    base: Draft,
    counters: [i64; 4],
    cost: Option<f64>,
) -> Result<(), ImportError> {
    let at = base.at;
    let harness = base.body["harness"].as_str().ok_or(ImportError::Usage)?;
    let session = base.subject.session.as_ref().ok_or(ImportError::Usage)?;
    // Compare under the same append lock as the eventual commit. Two imports
    // observing the same advancing session must charge its growth once.
    let prev = batch
        .transaction()
        .query_opt(
            "SELECT body->>'totals', body->>'reported_cost', body->>'source_micros'
         FROM leash.record WHERE subject->>'session' = $1 AND kind = 'usage'
             AND body ? 'totals' AND body->>'harness' = $2
         ORDER BY cursor DESC LIMIT 1",
            &[&session.as_str(), &harness],
        )
        .map_err(leash_store::StoreError::from)?;
    let mut old = [0i64; 4];
    let mut old_cost = 0.0;
    let mut latest = i64::MIN;
    if let Some(prev) = prev {
        let totals: String = prev.get(0);
        old = serde_json::from_str(&totals).map_err(|_| ImportError::Usage)?;
        old_cost = prev
            .get::<_, String>(1)
            .parse()
            .map_err(|_| ImportError::Usage)?;
        latest = prev
            .get::<_, String>(2)
            .parse()
            .map_err(|_| ImportError::Usage)?;
    }
    let cost = cost.unwrap_or(old_cost);
    if counters.iter().any(|n| *n < 0) || cost < 0.0 || !cost.is_finite() {
        return Err(ImportError::Usage);
    }
    if at.unix_micros() >= latest && (counters != old || cost != old_cost) {
        if counters.iter().zip(old).any(|(n, o)| *n < o) {
            old = [0; 4];
        }
        let mut body = json!({"harness":harness,"totals":counters,"reported_cost":cost,"source_micros":at.unix_micros()});
        for (i, key) in ["tin", "tout", "tcr", "tcw"].iter().enumerate() {
            body[*key] = json!(counters[i] - old[i]);
        }
        let usage = Draft {
            kind: Kind::Usage,
            plane: Plane::Mind,
            at,
            body,
            refs: Vec::new(),
            ..base
        };
        if counters != old || cost == old_cost {
            records.push(usage.clone().seal()?);
        }
        if cost != old_cost {
            let mut charge = usage;
            for field in ["tin", "tout", "tcr", "tcw"] {
                charge.body.as_object_mut().unwrap().remove(field);
            }
            charge.body["cost"] = json!(if cost < old_cost {
                cost
            } else {
                cost - old_cost
            });
            charge.body["cost_kind"] = json!("reported");
            records.push(charge.seal()?);
        }
    }
    Ok(())
}
