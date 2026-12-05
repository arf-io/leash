//! Capture keyed events from harnesses that rewrite parts as a reply streams.
use crate::native::ImportError;
use leash_model::{
    Draft, Grade, Kind, Plane, Record, Ref, RefKind, SessionId, Timestamp, ToolCallId,
};
use leash_store::{Archive, Store};
use serde_json::{json, Value};
use std::collections::HashSet;
pub(crate) struct Message<'a> {
    pub base: &'a Draft,
    pub session: &'a SessionId,
    pub archive: &'a Archive,
    pub path: &'a str,
    pub pending: &'a mut Vec<Record>,
}

impl Message<'_> {
    pub fn emit(
        &mut self,
        key: (&str, &str),
        kind: Kind,
        at: Timestamp,
        original: &str,
        call: Option<(&str, RefKind)>,
        extra: Value,
    ) -> Result<(), ImportError> {
        let mut body = json!({"harness":self.base.body["harness"],"secret":true,"uid":serde_json::to_string(&(self.session,key)).expect("identifiers serialize")});
        if let Some(fields) = extra.as_object() {
            for (name, value) in fields {
                body[name] = value.clone();
            }
        }
        let refs = call
            .map(|(id, kind)| Ref {
                kind,
                to: ToolCallId::of(self.session, id).into(),
            })
            .into_iter()
            .collect();
        self.pending.push(
            Draft {
                kind,
                plane: kind.plane().unwrap_or(Plane::World),
                at,
                body,
                refs,
                raw: Some(
                    self.archive
                        .keep(&self.base.host, self.path, original.as_bytes())?
                        .whole(),
                ),
                grade: if kind == Kind::Gap {
                    Grade::Gap
                } else {
                    Grade::Held
                },
                ..self.base.clone()
            }
            .seal()?,
        );
        Ok(())
    }
}
// A part's JSON changes while a tool runs. Its stable event key distinguishes
// the first call from its eventual result across snapshots and concurrent imports.
pub(crate) fn commit(
    harness: &str,
    store: &mut Store,
    pending: &mut Vec<Record>,
) -> Result<usize, ImportError> {
    if pending.is_empty() {
        return Ok(0);
    }
    let mut batch = store.batch()?;
    let keys: Vec<_> = pending
        .iter()
        .filter_map(|r| r.body["uid"].as_str())
        .collect();
    let known = batch
        .transaction()
        .query(
            "SELECT k FROM unnest($1::text[]) AS k JOIN leash_view.owner o
         ON o.uid=sha256(convert_to($2::text || chr(31) || k,'UTF8'))",
            &[&keys, &harness],
        )
        .map_err(leash_store::StoreError::from)?;
    let mut known: HashSet<String> = known.into_iter().map(|row| row.get(0)).collect();
    pending.retain(|r| {
        r.body["uid"]
            .as_str()
            .is_none_or(|key| known.insert(key.into()))
    });
    batch.append(pending)?;
    pending.clear();
    Ok(batch.commit()?.new)
}
