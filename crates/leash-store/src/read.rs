//! What the Live API asks of a snapshot: pages of a session, state as it stood at a cursor, and the Score.

use leash_model::{AgentId, Grade, HostId, Kind, Plane, RecordId, SessionId, Timestamp};
use postgres::types::ToSql;
use serde::de::DeserializeOwned;
use serde::Deserialize;

use crate::store::{stored, Cursor, Snapshot, StoreError, Stored, SELECT};

/// Where a page of a session begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Start,
    /// The row with this time and cursor, or the first one after that place.
    At(Timestamp, Cursor),
    End,
}

/// Rows of a session in order of (time, cursor), and where they sit among all that match.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub rows: Vec<Stored>,
    pub total: u64,
    pub before: u64,
}

/// One session, as its records describe it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SessionRow {
    pub id: SessionId,
    pub agent: Option<AgentId>,
    pub host: HostId,
    pub harness: String,
    pub own_id: Option<String>,
    pub parent: Option<String>,
    pub workspace: Option<String>,
    pub branch: Option<String>,
    pub title: Option<String>,
    pub model: Option<String>,
    /// `working`, `waiting`, `idle` or `done`.
    pub state: String,
    pub started: Timestamp,
    pub latest: Timestamp,
    pub turns: u32,
    pub tokens: u64,
    /// Millionths of a dollar.
    pub cost: u64,
    pub cost_kind: Option<String>,
}

/// One agent. Its ordinal is the order it appeared in, and never changes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AgentRow {
    pub id: AgentId,
    pub ordinal: u32,
    pub host: HostId,
    pub harness: String,
    pub workspace: String,
}

/// What one UTC day cost.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DayRow {
    /// `2026-12-03`
    pub day: String,
    pub tokens: u64,
    pub cost: u64,
}

/// What one agent did in one stretch of time, and the record that stands for it, when one does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreCell {
    pub agent: AgentId,
    pub bucket: i64,
    pub count: u64,
    pub mark: Option<ScoreMark>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreMark {
    pub record: RecordId,
    pub kind: Kind,
    /// As captured.
    pub grade: Grade,
}

/// A record, and the agent it is about.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentRecord {
    pub agent: AgentId,
    pub stored: Stored,
}

/// One stretch of time across agents, with the record before it and the one after.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Moment {
    pub previous: Option<AgentRecord>,
    pub rows: Vec<AgentRecord>,
    pub next: Option<AgentRecord>,
}

impl Snapshot<'_> {
    /// Where each commit after a cursor ended. What one commit changed, nobody saw half of.
    pub fn commits_after(&mut self, after: Cursor, limit: i64) -> Result<Vec<Cursor>, StoreError> {
        let rows = self.tx.query(
            "select cursor from leash.commit where cursor > $1 order by cursor limit $2",
            &[&after.0, &limit],
        )?;
        Ok(rows.iter().map(|row| Cursor(row.get(0))).collect())
    }

    /// A page of the records of one session, as they stood at `through`. Empty `planes` or `kinds`
    /// means any. `Start` gives the first `after` rows, `End` the last `before`, and `At` the `before`
    /// rows ahead of that place with `after` from it on.
    #[allow(clippy::too_many_arguments)]
    pub fn session_page(
        &mut self,
        session: &SessionId,
        planes: &[Plane],
        kinds: &[Kind],
        through: Cursor,
        anchor: Anchor,
        before: u16,
        after: u16,
    ) -> Result<Page, StoreError> {
        let planes: Vec<i16> = planes.iter().map(|p| p.code()).collect();
        let kinds: Vec<&str> = kinds.iter().map(|k| k.name()).collect();
        const MATCH: &str = "subject->>'session' = $1 and cursor <= $2
             and (cardinality($3::smallint[]) = 0 or plane = any($3))
             and (cardinality($4::text[]) = 0 or kind = any($4))";
        let session = session.as_str();
        let base: [&(dyn ToSql + Sync); 4] = [&session, &through.0, &planes, &kinds];
        let total: i64 = self
            .tx
            .query_one(
                &format!("select count(*) from leash.record where {MATCH}"),
                &base,
            )?
            .get(0);
        let place: i64 = match anchor {
            Anchor::Start => 0,
            Anchor::End => total,
            Anchor::At(at, cursor) => {
                let at = at.to_string();
                let mut with = base.to_vec();
                with.extend([&at as &(dyn ToSql + Sync), &cursor.0]);
                self.tx
                    .query_one(
                        &format!(
                            "select count(*) from leash.record
                             where {MATCH} and (at, cursor) < ($5::text::timestamptz, $6)"
                        ),
                        &with,
                    )?
                    .get(0)
            }
        };
        let first = (place - i64::from(before)).max(0);
        let count = (place + i64::from(after)).min(total) - first;
        let mut with = base.to_vec();
        with.extend([&count as &(dyn ToSql + Sync), &first]);
        let rows = self
            .tx
            .query(
                &format!("{SELECT} where {MATCH} order by at, cursor limit $5 offset $6"),
                &with,
            )?
            .into_iter()
            .map(stored)
            .collect::<Result<_, _>>()?;
        Ok(Page {
            rows,
            total: total as u64,
            before: first as u64,
        })
    }

    /// Every session, as it stood after the last commit at or before `through`.
    pub fn sessions(&mut self, through: Cursor) -> Result<Vec<SessionRow>, StoreError> {
        self.as_of("session", "id", through)
    }

    /// Fetch one session's harness as known at the requested cursor.
    pub fn session_harness(
        &mut self,
        id: &SessionId,
        through: Cursor,
    ) -> Result<Option<String>, StoreError> {
        let row = self.tx.query_opt("select case when c.cursor is null then s.harness else c.before->>'harness' end
            from leash_view.session s left join lateral (
                select cursor, before from leash_view.change where collection='session' and key=s.id and cursor>$2
                order by cursor,seq limit 1
            ) c on true where s.id=$1", &[&id.as_str(), &through.0])?;
        Ok(row.and_then(|r| r.get(0)))
    }

    /// Every agent there was at `through`, in order of appearance.
    pub fn agents(&mut self, through: Cursor) -> Result<Vec<AgentRow>, StoreError> {
        let mut rows: Vec<AgentRow> = self.as_of("agent", "id", through)?;
        rows.sort_by_key(|a| a.ordinal);
        Ok(rows)
    }

    /// What each day cost, as known at `through`.
    pub fn days(&mut self, through: Cursor) -> Result<Vec<DayRow>, StoreError> {
        self.as_of("day", "day", through)
    }

    /// What agents did in `from..to`, in order of (time, cursor), with the nearest record on either
    /// side. Usage reports and session notes are left out, as they mark nothing in the Score.
    pub fn moment(
        &mut self,
        agents: &[AgentId],
        from: Timestamp,
        to: Timestamp,
        through: Cursor,
    ) -> Result<Moment, StoreError> {
        let agents: Vec<&str> = agents.iter().map(|a| a.as_str()).collect();
        let (from, to) = (from.to_string(), to.to_string());
        const AMONG: &str = "from leash.record r
             join leash_view.event e on e.record = r.id and not e.carried
             join leash_view.session s on s.id = e.session
             where s.agent = any($1) and r.cursor <= $4 and s.known_at <= $4
               -- Each query uses one or both bounds; PostgreSQL must still know their type.
               and $2::text is not null and $3::text is not null
               and r.kind not in ('usage', 'life')";
        let mut found: Vec<(i8, String, String)> = Vec::new();
        // Before, within, after: one query each, so that only the nearest of the outer two is read.
        for (place, within) in [
            (
                -1,
                "r.at < $2::text::timestamptz order by r.at desc, r.cursor desc limit 1",
            ),
            (
                0,
                "r.at >= $2::text::timestamptz and r.at < $3::text::timestamptz order by r.at, r.cursor",
            ),
            (
                1,
                "r.at >= $3::text::timestamptz order by r.at, r.cursor limit 1",
            ),
        ] {
            let sql = format!("select r.id, s.agent {AMONG} and {within}");
            for row in self.tx.query(&sql, &[&agents, &from, &to, &through.0])? {
                found.push((place, row.get(0), row.get(1)));
            }
        }
        let mut moment = Moment::default();
        for (place, id, agent) in found {
            let damaged = |why: String| StoreError::View {
                collection: "moment".to_owned(),
                why,
            };
            let row = self
                .tx
                .query_one(&format!("{SELECT} where id = $1"), &[&id])?;
            let record = AgentRecord {
                agent: agent.parse().map_err(|e| damaged(format!("{e}")))?,
                stored: stored(row)?,
            };
            match place {
                0 => moment.rows.push(record),
                ..=-1 => moment.previous = Some(record),
                _ => moment.next = Some(record),
            }
        }
        Ok(moment)
    }

    /// How many records of a session were captured at each grade, up to `through`.
    pub fn grades(
        &mut self,
        session: &SessionId,
        through: Cursor,
    ) -> Result<Vec<(Grade, u64)>, StoreError> {
        self.tx
            .query(
                "select grade, count(*) from leash.record
                 where subject->>'session' = $1 and cursor <= $2 group by grade order by grade",
                &[&session.as_str(), &through.0],
            )?
            .iter()
            .map(|row| {
                let grade = Grade::from_code(row.get(0)).map_err(|e| StoreError::View {
                    collection: "grades".to_owned(),
                    why: e.to_string(),
                })?;
                Ok((grade, row.get::<_, i64>(1) as u64))
            })
            .collect()
    }

    /// The rows of a collection with every later change undone: the first change after `through` says
    /// what a row was, and a row with none is as it is now.
    fn as_of<T: DeserializeOwned>(
        &mut self,
        collection: &str,
        key: &str,
        through: Cursor,
    ) -> Result<Vec<T>, StoreError> {
        let sql = format!(
            "with undone as (
                 select distinct on (key) key, before from leash_view.change
                 where collection = $1 and cursor > $2 order by key, cursor, seq)
             select coalesce(u.before, to_jsonb(t))::text
             from leash_view.{collection} t left join undone u on u.key = t.{key}::text
             where u.key is null or u.before is not null
             order by t.{key}"
        );
        self.tx
            .query(&sql, &[&collection, &through.0])?
            .iter()
            .map(|row| {
                serde_json::from_str(row.get(0)).map_err(|e| StoreError::View {
                    collection: collection.to_owned(),
                    why: e.to_string(),
                })
            })
            .collect()
    }

    /// What each agent did, in stretches of `width_ms` counted from 1970, for times in `from..to`.
    /// Lines a resumed session copied are not counted again.
    ///
    /// The kind that stands for a stretch is the most telling one, not the commonest: usage reports
    /// outnumber everything. Among equals the latest by (time, cursor) stands.
    pub fn score(
        &mut self,
        agents: &[AgentId],
        from: Timestamp,
        to: Timestamp,
        width_ms: u32,
        through: Cursor,
    ) -> Result<Vec<ScoreCell>, StoreError> {
        let agents: Vec<&str> = agents.iter().map(|a| a.as_str()).collect();
        let (from, to, width) = (from.to_string(), to.to_string(), i64::from(width_ms));
        let rows = self.tx.query(
            "select s.agent, floor(extract(epoch from r.at) * 1000 / $4::bigint)::bigint as bucket,
                    count(*),
                    (array_agg(r.id    order by rank, r.at desc, r.cursor desc) filter (where rank < 10))[1],
                    (array_agg(r.kind  order by rank, r.at desc, r.cursor desc) filter (where rank < 10))[1],
                    (array_agg(r.grade order by rank, r.at desc, r.cursor desc) filter (where rank < 10))[1]
             from leash.record r
             join leash_view.event e on e.record = r.id and not e.carried
             join leash_view.session s on s.id = e.session
             cross join lateral (select case
                 when r.kind in ('hold.opened', 'permission.request') then 0
                 when r.kind in ('prompt', 'message')                 then 1
                 when r.kind in ('tool.call', 'shell')                then 2
                 when r.kind = 'fs.observation'                       then 3
                 when r.kind = 'tool.result'                          then 4
                 when r.kind = 'prose'                                then 5
                 when r.kind = 'thinking'                             then 6
                 when r.kind like 'exchange.%'                        then 7
                 when r.kind in ('net', 'process', 'git')             then 8
                 when r.kind in ('usage', 'life')                     then 10
                 else 9 end as rank) k
             where s.agent = any($1) and r.cursor <= $5 and s.known_at <= $5
               and r.at >= $2::text::timestamptz and r.at < $3::text::timestamptz
             group by s.agent, bucket order by s.agent, bucket",
            &[&agents, &from, &to, &width, &through.0],
        )?;
        rows.iter()
            .map(|row| {
                let damaged = |why: String| StoreError::View {
                    collection: "score".to_owned(),
                    why,
                };
                let mark = row
                    .get::<_, Option<&str>>(3)
                    .map(|record| {
                        Ok::<_, String>(ScoreMark {
                            record: record.parse().map_err(|e| format!("{e}"))?,
                            kind: row.get::<_, &str>(4).parse().map_err(|e| format!("{e}"))?,
                            grade: Grade::from_code(row.get(5)).map_err(|e| e.to_string())?,
                        })
                    })
                    .transpose()
                    .map_err(&damaged)?;
                Ok(ScoreCell {
                    agent: row
                        .get::<_, &str>(0)
                        .parse()
                        .map_err(|e| damaged(format!("{e}")))?,
                    bucket: row.get(1),
                    count: row.get::<_, i64>(2) as u64,
                    mark,
                })
            })
            .collect()
    }
}
