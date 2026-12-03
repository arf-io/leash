//! What the Live API asks of a snapshot: pages of a session, state as it stood at a cursor, and the Score.

use leash_model::{AgentId, HostId, Kind, Plane, SessionId, Timestamp};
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

/// What one agent did in one stretch of time. `kind` is the record that stands for it, when one does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScoreCell {
    pub agent: AgentId,
    pub bucket: i64,
    pub count: u64,
    pub kind: Option<Kind>,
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
            "select s.agent, floor(extract(epoch from r.at) * 1000 / $4)::bigint as bucket, count(*),
                    (array_agg(r.kind order by rank, r.at desc, r.cursor desc)
                         filter (where rank < 10))[1]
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
             where s.agent = any($1) and r.cursor <= $5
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
                let kind: Option<&str> = row.get(3);
                Ok(ScoreCell {
                    agent: row
                        .get::<_, &str>(0)
                        .parse()
                        .map_err(|e| damaged(format!("{e}")))?,
                    bucket: row.get(1),
                    count: row.get::<_, i64>(2) as u64,
                    kind: kind
                        .map(str::parse)
                        .transpose()
                        .map_err(|e| damaged(format!("{e}")))?,
                })
            })
            .collect()
    }
}
