use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use leash_api::{
    PackLanesChanges, QueryDelta, QueryResult, Row, RowChange, ScoreChanges, WindowChanges,
    WindowRows,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewMismatch;

/// Compose one atomic message for a committed change to the same query.
/// The two results can be live snapshots or historical results while replaying.
pub fn view_delta(
    before: &QueryResult,
    after: &QueryResult,
) -> Result<Option<QueryDelta>, ViewMismatch> {
    if before == after {
        return Ok(None);
    }
    let change = match (before, after) {
        (QueryResult::PackOverview(_), QueryResult::PackOverview(next)) => {
            QueryDelta::PackOverview(next.clone())
        }
        (QueryResult::PackLanes(previous), QueryResult::PackLanes(next)) => {
            QueryDelta::PackLanes(PackLanesChanges {
                lanes: window_delta(&previous.lanes, &next.lanes),
                score_bounds: next.score_bounds,
            })
        }
        (QueryResult::Score(previous), QueryResult::Score(next)) => {
            QueryDelta::Score(ScoreChanges {
                bounds: next.bounds,
                changes: row_delta(&previous.rows, &next.rows),
            })
        }
        (QueryResult::Moment(_), QueryResult::Moment(next)) => QueryDelta::Moment(next.clone()),
        (QueryResult::AgentOverview(_), QueryResult::AgentOverview(next)) => {
            QueryDelta::AgentOverview(next.clone())
        }
        (QueryResult::AgentSessions(previous), QueryResult::AgentSessions(next)) => {
            QueryDelta::AgentSessions(window_delta(previous, next))
        }
        (QueryResult::Feed(previous), QueryResult::Feed(next)) => {
            QueryDelta::Feed(window_delta(previous, next))
        }
        (QueryResult::RecordDetail(_), QueryResult::RecordDetail(next)) => {
            QueryDelta::RecordDetail(next.clone())
        }
        (QueryResult::Linked(_), QueryResult::Linked(next)) => QueryDelta::Linked(next.clone()),
        (QueryResult::FileEffects(_), QueryResult::FileEffects(next)) => {
            QueryDelta::FileEffects(next.clone())
        }
        (QueryResult::Strata(_), QueryResult::Strata(next)) => QueryDelta::Strata(next.clone()),
        (QueryResult::SearchVector(_), QueryResult::SearchVector(next)) => {
            QueryDelta::SearchVector(next.clone())
        }
        (QueryResult::SearchText(_), QueryResult::SearchText(next)) => {
            QueryDelta::SearchText(next.clone())
        }
        (QueryResult::FileStory(_), QueryResult::FileStory(next)) => {
            QueryDelta::FileStory(next.clone())
        }
        (QueryResult::FileVersion(_), QueryResult::FileVersion(next)) => {
            QueryDelta::FileVersion(next.clone())
        }
        (QueryResult::FileDiff(_), QueryResult::FileDiff(next)) => {
            QueryDelta::FileDiff(next.clone())
        }
        (QueryResult::Proof(_), QueryResult::Proof(v)) => QueryDelta::Proof(v.clone()),
        (QueryResult::Browse(_), QueryResult::Browse(v)) => QueryDelta::Browse(v.clone()),
        _ => return Err(ViewMismatch),
    };
    Ok(Some(change))
}

fn window_delta<K, V>(before: &WindowRows<K, V>, after: &WindowRows<K, V>) -> WindowChanges<K, V>
where
    K: Clone + Eq + Hash,
    V: Clone + Eq,
{
    WindowChanges {
        position: after.position,
        changes: row_delta(&before.rows, &after.rows),
    }
}

fn row_delta<K, V>(before: &[Row<K, V>], after: &[Row<K, V>]) -> Vec<RowChange<K, V>>
where
    K: Clone + Eq + Hash,
    V: Clone + Eq,
{
    let old_rows: HashMap<_, _> = before.iter().map(|row| (&row.key, row)).collect();
    let new_keys: HashSet<_> = after.iter().map(|row| &row.key).collect();
    let removals = before
        .iter()
        .filter(|row| !new_keys.contains(&row.key))
        .map(|row| RowChange::Remove {
            key: row.key.clone(),
        });
    let upserts = after
        .iter()
        .filter(|row| old_rows.get(&row.key).copied() != Some(*row))
        .map(|row| RowChange::Upsert {
            key: row.key.clone(),
            sort_key: row.sort_key.clone(),
            item: row.item.clone(),
        });
    removals.chain(upserts).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use leash_api::{PackOverview, ScoreBounds, ScoreRows, SortKey, WindowPosition};

    fn row(key: u32, sort_key: &str, item: u32) -> Row<u32, u32> {
        Row {
            key,
            sort_key: SortKey(sort_key.into()),
            item,
        }
    }

    #[test]
    fn a_window_delta_keeps_replacements_and_counts_together() {
        let before = WindowRows {
            position: WindowPosition {
                total: 7,
                before: 5,
            },
            rows: vec![row(5, "05", 3), row(6, "06", 3)],
        };
        let after = WindowRows {
            position: WindowPosition {
                total: 8,
                before: 6,
            },
            rows: vec![row(6, "06", 3), row(7, "07", 4)],
        };
        assert_eq!(
            window_delta(&before, &after),
            WindowChanges {
                position: after.position,
                changes: vec![
                    RowChange::Remove { key: 5 },
                    RowChange::Upsert {
                        key: 7,
                        sort_key: SortKey("07".into()),
                        item: 4,
                    },
                ],
            }
        );
    }

    #[test]
    fn a_changed_sort_key_and_changed_content_each_upsert() {
        let before = [row(1, "01", 10), row(2, "02", 20)];
        let after = [row(2, "02", 21), row(1, "03", 10)];
        let changes = row_delta(&before, &after);
        assert_eq!(
            changes,
            [
                RowChange::Upsert {
                    key: 2,
                    sort_key: SortKey("02".into()),
                    item: 21,
                },
                RowChange::Upsert {
                    key: 1,
                    sort_key: SortKey("03".into()),
                    item: 10,
                },
            ]
        );
    }

    #[test]
    fn sparse_score_bounds_can_advance_without_rows() {
        let before = QueryResult::Score(ScoreRows {
            bounds: None,
            rows: vec![],
        });
        let bounds = Some(ScoreBounds {
            first_bucket: 3,
            last_bucket: 9,
        });
        let after = QueryResult::Score(ScoreRows {
            bounds,
            rows: vec![],
        });
        assert_eq!(
            view_delta(&before, &after),
            Ok(Some(QueryDelta::Score(ScoreChanges {
                bounds,
                changes: vec![],
            })))
        );
        assert_eq!(view_delta(&after, &after), Ok(None));
    }

    #[test]
    fn changing_the_view_shape_is_refused() {
        let before = QueryResult::Score(ScoreRows {
            bounds: None,
            rows: vec![],
        });
        let after = QueryResult::PackOverview(PackOverview {
            name: "sample pack".into(),
            agents: 0,
            live_agents: 0,
            spend_today: None,
        });
        assert_eq!(view_delta(&before, &after), Err(ViewMismatch));
    }
}
