use std::collections::BTreeMap;
use std::num::NonZeroU32;

use leash_api::{
    Anchor, Bucket, LineCounts, Moment, MomentEntry, PackLane, PackLanesRows, PackOverview, Query,
    QueryResult, Refusal, Row, ScoreActivity, ScoreBounds, ScoreCell, ScoreKey, ScoreMark,
    ScoreRange, ScoreRows, SortKey, Window, WindowRows,
};
use leash_model::{AgentId, PackId, Timestamp};
use leash_store::{AgentRecord, AgentRow, Cursor, ScoreCell as StoredScore, SessionRow, Snapshot};
use serde_json::Value;

use crate::{
    agent::summary,
    feed::{bounded, display_text, record_summary},
    window::take_window,
};

pub fn read_pack(
    snapshot: &mut Snapshot<'_>,
    query: &Query,
    pack: &PackId,
    name: &str,
    through: Cursor,
) -> Result<QueryResult, Refusal> {
    if *pack != PackId::history() {
        return Err(Refusal::NotFound);
    }
    if let Query::Moment { bucket, .. } = query {
        return read_moment(snapshot, *bucket, through);
    }
    let pack = PackAt::read(snapshot, through)?;
    match query {
        Query::PackOverview { .. } => Ok(QueryResult::PackOverview(pack.overview(name))),
        Query::PackLanes {
            window,
            score,
            bucket_width_ms,
            ..
        } => {
            let span = ScoreSpan::new(score, *bucket_width_ms, pack.latest_at)?;
            pack.lanes(snapshot, window, span, *bucket_width_ms, through)
        }
        Query::Score {
            range,
            bucket_width_ms,
            ..
        } => {
            let span = ScoreSpan::new(range, *bucket_width_ms, pack.latest_at)?;
            let agents = pack
                .agents
                .into_iter()
                .map(|agent| agent.id)
                .collect::<Vec<_>>();
            score_rows(snapshot, &agents, span, *bucket_width_ms, through)
        }
        _ => Err(Refusal::Unavailable),
    }
}

fn read_moment(
    snapshot: &mut Snapshot<'_>,
    bucket: Bucket,
    through: Cursor,
) -> Result<QueryResult, Refusal> {
    let width_us = i64::from(bucket.width_ms.get()) * 1000;
    let end = bucket
        .index
        .checked_add(1)
        .ok_or(Refusal::InvalidBucketRange)?;
    let from = bucket_start(bucket.index, width_us)?;
    let to = bucket_start(end, width_us)?;
    let agents: Vec<_> = snapshot
        .agents(through)
        .map_err(|_| Refusal::Unavailable)?
        .into_iter()
        .map(|agent| agent.id)
        .collect();
    let result = snapshot
        .moment(&agents, from, to, through)
        .map_err(|_| Refusal::Unavailable)?;
    Ok(QueryResult::Moment(Box::new(Moment {
        bucket,
        previous: result.previous.map(moment_entry),
        rows: result.rows.into_iter().map(moment_entry).collect(),
        next: result.next.map(moment_entry),
    })))
}

fn moment_entry(row: AgentRecord) -> MomentEntry {
    let record = row.stored.record;
    let lines = record.body.get("lines").and_then(|lines| {
        Some(LineCounts {
            added: lines.get("added").and_then(Value::as_u64)?,
            removed: lines.get("removed").and_then(Value::as_u64)?,
        })
    });
    MomentEntry {
        agent: row.agent,
        record: record.id().clone(),
        at: record.at,
        kind: record.kind,
        grade: record.grade,
        summary: record_summary(&record),
        target: display_text(&record, &["target", "path"]).map(bounded),
        lines,
    }
}

struct PackAt {
    agents: Vec<AgentRow>,
    sessions: BTreeMap<AgentId, SessionRow>,
    latest_at: Option<Timestamp>,
}

impl PackAt {
    fn read(snapshot: &mut Snapshot<'_>, through: Cursor) -> Result<Self, Refusal> {
        let agents = snapshot.agents(through).map_err(|_| Refusal::Unavailable)?;
        let sessions = snapshot
            .sessions(through)
            .map_err(|_| Refusal::Unavailable)?;
        let latest_at = sessions.iter().map(|session| session.latest).max();
        let mut latest = BTreeMap::<AgentId, SessionRow>::new();
        for session in sessions {
            let Some(agent) = session.agent.clone() else {
                continue;
            };
            if latest
                .get(&agent)
                .is_none_or(|prior| (session.latest, &session.id) > (prior.latest, &prior.id))
            {
                latest.insert(agent, session);
            }
        }
        Ok(Self {
            agents,
            sessions: latest,
            latest_at,
        })
    }

    fn overview(&self, name: &str) -> PackOverview {
        let live_agents = self
            .sessions
            .values()
            .filter(|session| {
                matches!(
                    session.state.as_str(),
                    "working" | "waiting" | "held" | "listening"
                )
            })
            .count();
        PackOverview {
            name: name.into(),
            agents: self.agents.len() as u64,
            live_agents: live_agents as u64,
            spend_today: None,
        }
    }

    fn lanes(
        self,
        snapshot: &mut Snapshot<'_>,
        window: &Window,
        span: Option<ScoreSpan>,
        width: NonZeroU32,
        through: Cursor,
    ) -> Result<QueryResult, Refusal> {
        if let Anchor::At { sort_key } = &window.anchor {
            let (ordinal, id) = sort_key.0.split_once('/').ok_or(Refusal::InvalidWindow)?;
            if ordinal.len() != 8
                || u32::from_str_radix(ordinal, 16).is_err()
                || id.parse::<AgentId>().is_err()
            {
                return Err(Refusal::InvalidWindow);
            }
        }
        let rows = self
            .agents
            .into_iter()
            .map(|agent| {
                let session = self.sessions.get(&agent.id).ok_or(Refusal::Unavailable)?;
                let item = summary(&agent, session)?;
                let sort_key = SortKey(format!("{:08x}/{}", agent.ordinal, agent.id));
                Ok(Row {
                    key: agent.id,
                    sort_key,
                    item,
                })
            })
            .collect::<Result<Vec<_>, Refusal>>()?;
        let WindowRows { position, rows } = take_window(rows, window);
        let agents: Vec<_> = rows.iter().map(|row| row.key.clone()).collect();
        let mut scores = BTreeMap::<AgentId, Vec<ScoreCell>>::new();
        for cell in read_score(snapshot, &agents, span, width, through)? {
            scores.entry(cell.agent).or_default().push(ScoreCell {
                bucket_index: cell.bucket,
                count: cell.count,
                kind: cell.mark.map(|mark| mark.kind),
            });
        }
        let rows = rows
            .into_iter()
            .map(|row| {
                let score = scores.remove(&row.key).unwrap_or_default();
                Row {
                    key: row.key,
                    sort_key: row.sort_key,
                    item: PackLane {
                        summary: row.item,
                        score,
                    },
                }
            })
            .collect();
        Ok(QueryResult::PackLanes(PackLanesRows {
            lanes: WindowRows { position, rows },
            score_bounds: span.map(|span| span.bounds),
        }))
    }
}

#[derive(Clone, Copy)]
struct ScoreSpan {
    from: Timestamp,
    to: Timestamp,
    bounds: ScoreBounds,
}

impl ScoreSpan {
    fn new(
        range: &ScoreRange,
        width: NonZeroU32,
        latest: Option<Timestamp>,
    ) -> Result<Option<Self>, Refusal> {
        let width_us = i64::from(width.get()) * 1000;
        let (from, to) = match *range {
            ScoreRange::Fixed { from, to } if from < to => (from, to),
            ScoreRange::Fixed { .. } => return Err(Refusal::InvalidBucketRange),
            ScoreRange::Live { buckets } => {
                let Some(latest) = latest else {
                    return Ok(None);
                };
                let last = latest.unix_micros().div_euclid(width_us);
                let first = last + 1 - i64::from(buckets.get());
                (
                    bucket_start(first, width_us)?,
                    bucket_start(last + 1, width_us)?,
                )
            }
        };
        Ok(Some(Self {
            from,
            to,
            bounds: ScoreBounds {
                first_bucket: from.unix_micros().div_euclid(width_us),
                last_bucket: (to.unix_micros() - 1).div_euclid(width_us),
            },
        }))
    }
}

fn bucket_start(index: i64, width_us: i64) -> Result<Timestamp, Refusal> {
    let micros = index
        .checked_mul(width_us)
        .ok_or(Refusal::InvalidBucketRange)?;
    Timestamp::from_unix_micros(micros).map_err(|_| Refusal::InvalidBucketRange)
}

fn read_score(
    snapshot: &mut Snapshot<'_>,
    agents: &[AgentId],
    span: Option<ScoreSpan>,
    width: NonZeroU32,
    through: Cursor,
) -> Result<Vec<StoredScore>, Refusal> {
    match span {
        Some(span) if !agents.is_empty() => snapshot
            .score(agents, span.from, span.to, width.get(), through)
            .map_err(|_| Refusal::Unavailable),
        _ => Ok(Vec::new()),
    }
}

fn score_rows(
    snapshot: &mut Snapshot<'_>,
    agents: &[AgentId],
    span: Option<ScoreSpan>,
    width: NonZeroU32,
    through: Cursor,
) -> Result<QueryResult, Refusal> {
    let rows = read_score(snapshot, agents, span, width, through)?
        .into_iter()
        .map(|cell| {
            let dominant = cell
                .mark
                .map(|mark| -> Result<ScoreMark, Refusal> {
                    let stored = snapshot
                        .get(&mark.record)
                        .map_err(|_| Refusal::Unavailable)?
                        .ok_or(Refusal::Unavailable)?;
                    Ok(ScoreMark {
                        record: mark.record,
                        kind: mark.kind,
                        grade: mark.grade,
                        summary: record_summary(&stored.record),
                    })
                })
                .transpose()?;
            let index = (cell.bucket as u64) ^ (1 << 63);
            let sort_key = SortKey(format!("{}/{index:016x}", cell.agent));
            Ok(Row {
                key: ScoreKey {
                    agent: cell.agent,
                    bucket_index: cell.bucket,
                },
                sort_key,
                item: ScoreActivity {
                    count: cell.count,
                    dominant,
                },
            })
        })
        .collect::<Result<Vec<_>, Refusal>>()?;
    Ok(QueryResult::Score(ScoreRows {
        bounds: span.map(|span| span.bounds),
        rows,
    }))
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use super::*;

    fn time(micros: i64) -> Timestamp {
        Timestamp::from_unix_micros(micros).unwrap()
    }

    #[test]
    fn fixed_score_bounds_cover_a_half_open_absolute_range() {
        let width = NonZeroU32::new(1_000).unwrap();
        let range = ScoreRange::Fixed {
            from: time(-1),
            to: time(1_000_000),
        };
        let span = ScoreSpan::new(&range, width, None).unwrap().unwrap();
        assert_eq!(
            span.bounds,
            ScoreBounds {
                first_bucket: -1,
                last_bucket: 0
            }
        );
        assert_eq!((span.from, span.to), (time(-1), time(1_000_000)));
        assert!(matches!(
            ScoreSpan::new(
                &ScoreRange::Fixed {
                    from: time(1),
                    to: time(0)
                },
                width,
                None
            ),
            Err(Refusal::InvalidBucketRange)
        ));
    }

    #[test]
    fn live_score_follows_the_latest_durable_bucket() {
        let width = NonZeroU32::new(1_000).unwrap();
        let range = ScoreRange::Live {
            buckets: NonZeroU16::new(2).unwrap(),
        };
        assert!(ScoreSpan::new(&range, width, None).unwrap().is_none());
        let span = ScoreSpan::new(&range, width, Some(time(2_500_000)))
            .unwrap()
            .unwrap();
        assert_eq!(
            span.bounds,
            ScoreBounds {
                first_bucket: 1,
                last_bucket: 2
            }
        );
        assert_eq!((span.from, span.to), (time(1_000_000), time(3_000_000)));
    }
}
