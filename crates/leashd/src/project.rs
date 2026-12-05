use leash_api::{Query, QueryResult, RecordDetail, RecordText, Refusal, Surface};
use leash_model::RecordId;
use leash_store::{Archive, Cursor, Snapshot};
use serde_json::Value;

use crate::agent::{read_agent, read_sessions};
use crate::feed::{display_text, read_feed};
use crate::pack::read_pack;

pub fn project_view(
    snapshot: &mut Snapshot<'_>,
    archive: &Archive,
    query: &Query,
    through: Cursor,
    pack_name: &str,
) -> Result<QueryResult, Refusal> {
    match query {
        Query::PackOverview { pack }
        | Query::PackLanes { pack, .. }
        | Query::Score { pack, .. }
        | Query::Moment { pack, .. } => read_pack(snapshot, query, pack, pack_name, through),
        Query::AgentOverview { agent, session } => read_agent(snapshot, agent, session, through),
        Query::AgentSessions { agent, window } => read_sessions(snapshot, agent, window, through),
        Query::Feed {
            session,
            feed,
            window,
        } => read_feed(snapshot, session, feed, window, through),
        Query::RecordDetail { record } => record_detail(snapshot, archive, record, through),
        Query::OpenHolds { .. } => not_recorded(Surface::OpenHolds),
        Query::LedgerHead { .. } => not_recorded(Surface::LedgerHead),
        Query::FileEffects { .. } => not_recorded(Surface::FileEffects),
        Query::Terminal { .. } => not_recorded(Surface::Terminal),
        Query::Linked { .. } => not_recorded(Surface::Linked),
    }
}

fn record_detail(
    snapshot: &mut Snapshot<'_>,
    archive: &Archive,
    id: &RecordId,
    through: Cursor,
) -> Result<QueryResult, Refusal> {
    let detail = snapshot
        .detail(archive, id)
        .map_err(|_| Refusal::Unavailable)?
        .filter(|detail| detail.stored.cursor <= through)
        .ok_or(Refusal::NotFound)?;
    let record = detail.stored.record;
    let text = if record.body.get("secret").and_then(Value::as_bool) == Some(true) {
        let bytes = record
            .raw
            .as_ref()
            .map(|raw| raw.length)
            .or_else(|| record.body.get("bytes").and_then(Value::as_u64))
            .unwrap_or_default();
        RecordText::Withheld { bytes }
    } else if let Some(text) = display_text(&record, &["text", "detail", "title", "what"]) {
        RecordText::Available { text: text.into() }
    } else if let Some(raw) = record.raw.as_ref() {
        RecordText::Withheld { bytes: raw.length }
    } else {
        return not_recorded(Surface::RecordDetail);
    };
    Ok(QueryResult::RecordDetail(RecordDetail {
        record: id.clone(),
        at: record.at,
        kind: record.kind,
        grade: record.grade,
        text,
    }))
}

fn not_recorded(surface: Surface) -> Result<QueryResult, Refusal> {
    Err(Refusal::NotRecordedYet { surface })
}
