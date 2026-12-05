use leash_api::{
    Anchor, BoundedText, Feed, FeedEntry, QueryResult, Refusal, Row, SortKey, ToolResult, Window,
    WindowPosition, WindowRows,
};
use leash_model::{
    Kind, Plane, Record, RecordId, RefKind, SessionId, Timestamp, ToolCallId, TurnId,
};
use leash_store::{Anchor as PageAnchor, Archive, Cursor, Snapshot, Stored};
use serde_json::Value;

const PREVIEW_BYTES: usize = 512;

pub fn read_feed(
    snapshot: &mut Snapshot<'_>,
    archive: &Archive,
    session: &SessionId,
    feed: &Feed,
    window: &Window,
    through: Cursor,
) -> Result<QueryResult, Refusal> {
    let (planes, kinds): (&[Plane], &[Kind]) = match feed {
        Feed::Plane { plane } => (std::slice::from_ref(plane), &[]),
        Feed::Filtered { plane, kind } => (std::slice::from_ref(plane), std::slice::from_ref(kind)),
        Feed::Plan => (&[], &[Kind::Plan]),
        Feed::Terminal => (&[], &[Kind::Terminal]),
    };
    let anchor = match &window.anchor {
        Anchor::Start => PageAnchor::Start,
        Anchor::End => PageAnchor::End,
        Anchor::At { sort_key } => {
            let (at, cursor) = sort_position(sort_key)?;
            PageAnchor::At(at, cursor)
        }
    };
    let page = snapshot
        .session_page(
            session,
            planes,
            kinds,
            through,
            anchor,
            window.before,
            window.after,
        )
        .map_err(|_| Refusal::Unavailable)?;
    Ok(QueryResult::Feed(WindowRows {
        position: WindowPosition {
            total: page.total,
            before: page.before,
        },
        rows: page
            .rows
            .into_iter()
            .map(|row| feed_row(row, archive))
            .collect(),
    }))
}

fn sort_position(key: &SortKey) -> Result<(Timestamp, Cursor), Refusal> {
    let (at, cursor) = key.0.split_once('/').ok_or(Refusal::InvalidWindow)?;
    if cursor.len() != 16 {
        return Err(Refusal::InvalidWindow);
    }
    let at = at.parse().map_err(|_| Refusal::InvalidWindow)?;
    let cursor = i64::from_str_radix(cursor, 16).map_err(|_| Refusal::InvalidWindow)?;
    if cursor <= 0 {
        return Err(Refusal::InvalidWindow);
    }
    Ok((at, Cursor(cursor)))
}

fn feed_row(stored: Stored, archive: &Archive) -> Row<RecordId, FeedEntry> {
    let record = stored.record;
    let summary = record_summary(&record);
    let title = display_text(&record, &["title", "tool"]).map(bounded);
    let target = display_text(&record, &["target", "path"]).map(bounded);
    let turn = record
        .refs
        .iter()
        .filter(|edge| edge.kind == RefKind::PartOf)
        .find_map(|edge| edge.to.as_str().parse::<TurnId>().ok());
    let call = record
        .refs
        .iter()
        .filter(|edge| edge.kind == RefKind::EffectOf || edge.kind == RefKind::PartOf)
        .find_map(|edge| edge.to.as_str().parse::<ToolCallId>().ok())
        .or_else(|| {
            let session = record.subject.session.as_ref()?;
            let tool_id = record.body.get("tool_id")?.as_str()?;
            Some(ToolCallId::of(session, tool_id))
        });
    let tool_result = (record.kind == Kind::ToolResult).then(|| ToolResult {
        duration_ms: record.body.get("duration_ms").and_then(Value::as_u64),
        exit_code: record
            .body
            .get("exit_code")
            .and_then(Value::as_i64)
            .and_then(|code| i32::try_from(code).ok()),
    });
    Row {
        key: record.id().clone(),
        sort_key: sort_key(record.at, stored.cursor),
        item: FeedEntry {
            at: record.at,
            kind: record.kind,
            title,
            target,
            summary,
            grade: crate::project::checked_grade(archive, &record),
            turn,
            call,
            tool_result,
        },
    }
}

pub fn display_text<'a>(record: &'a Record, fields: &[&str]) -> Option<&'a str> {
    if record.body.get("secret").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    fields
        .iter()
        .filter_map(|field| record.body.get(field).and_then(Value::as_str))
        .find(|text| !text.is_empty())
}

pub fn record_summary(record: &Record) -> BoundedText {
    bounded(
        display_text(record, &["text", "detail", "summary", "title", "what"]).unwrap_or_default(),
    )
}

fn sort_key(at: Timestamp, cursor: Cursor) -> SortKey {
    SortKey(format!("{at}/{:016x}", cursor.0))
}

pub fn bounded(text: &str) -> BoundedText {
    let end = text.floor_char_boundary(PREVIEW_BYTES);
    BoundedText {
        text: text[..end].into(),
        more: end < text.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feed_sort_keys_follow_source_time_and_then_the_durable_cursor() {
        let past = Timestamp::from_unix_micros(-1).unwrap();
        let epoch = Timestamp::from_unix_micros(0).unwrap();
        let early = sort_key(past, Cursor(255));
        let a = sort_key(epoch, Cursor(15));
        let b = sort_key(epoch, Cursor(16));
        assert!(early < a);
        assert!(a < b);
        assert_eq!(sort_position(&b), Ok((epoch, Cursor(16))));
        assert_eq!(
            sort_position(&SortKey("unrecognised".into())),
            Err(Refusal::InvalidWindow)
        );
    }

    #[test]
    fn clipped_previews_keep_complete_utf8_characters() {
        let text = format!("{}é", "x".repeat(PREVIEW_BYTES - 1));
        let preview = bounded(&text);
        assert_eq!(preview.text.len(), PREVIEW_BYTES - 1);
        assert!(preview.more);
        assert!(!bounded("complete").more);
    }
}
