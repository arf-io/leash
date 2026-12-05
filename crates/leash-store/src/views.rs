//! Projections: what the screens show, worked out from records.
//!
//! [`project`] takes the records of one committed batch, in cursor order, and brings every view up to
//! date. It depends on nothing but the records and the views as the batches before left them: no clock
//! and no randomness. So dropping the views and projecting every batch again gives the same rows
//! (INV-03), and no valid record can make it fail.

use std::collections::BTreeMap;

use leash_model::{AgentId, Timestamp};
use postgres::Transaction;
use sha2::{Digest, Sha256};

use crate::store::StoreError;

const SCHEMA: &str = include_str!("views.sql");
/// Raised when a view changes, so a store that holds older ones rebuilds them. 2 added
/// `leash_view.held` and the saturating totals that use it.
pub(crate) const VERSION: i32 = 2;

/// The views' version, or `None` where there are none.
pub(crate) fn version(tx: &mut Transaction) -> Result<Option<i32>, StoreError> {
    let there: bool = tx
        .query_one("select to_regclass('leash_view.version') is not null", &[])?
        .get(0);
    if !there {
        return Ok(None);
    }
    Ok(tx
        .query_opt("select version from leash_view.version", &[])?
        .map(|row| row.get(0)))
}

/// Drop every view and work them out again from the records, batch by batch.
pub(crate) fn rebuild(tx: &mut Transaction) -> Result<(), StoreError> {
    tx.batch_execute("drop schema if exists leash_view cascade")?;
    tx.batch_execute(SCHEMA)?;
    tx.execute(
        "insert into leash_view.version (version) values ($1)",
        &[&VERSION],
    )?;
    let ends: Vec<i64> = tx
        .query("select cursor from leash.commit order by cursor", &[])?
        .iter()
        .map(|row| row.get(0))
        .collect();
    let mut from = 0;
    for to in ends {
        project(tx, from, to)?;
        from = to;
    }
    Ok(())
}

/// A record with what the views ask of it. `about` marks one that describes its session.
const BATCH: &str = "
    select r.*, r.subject->>'session' as session,
           leash_view.txt(r.body, 'harness') as harness,
           leash_view.txt(r.body, 'uid') is not null as named,
           sha256(convert_to(coalesce(leash_view.txt(r.body, 'harness'), '') || chr(31) ||
                             coalesce(leash_view.txt(r.body, 'uid'), r.id), 'UTF8')) as uid,
           r.kind = 'life' and coalesce(leash_view.txt(r.body, 'event'), '') in ('seen', 'ended') as about
    from leash.record r";

/// Bring the views up to date with one batch: the records after `from`, up to and including `to`.
pub(crate) fn project(tx: &mut Transaction, from: i64, to: i64) -> Result<(), StoreError> {
    // Rows are journaled as JSON, and a time in JSON is written in the connection's own zone.
    tx.batch_execute("set local time zone 'UTC'")?;
    // Made once a connection and emptied at each commit. A new table at every append would be slow.
    tx.batch_execute(&format!(
        "create temp table if not exists batch on commit delete rows as {BATCH} where false;
         delete from batch;
         insert into batch {BATCH}
         where r.cursor > {from} and r.cursor <= {to} and r.subject->>'session' is not null"
    ))?;
    let before = states(tx)?;
    tx.batch_execute(STATEMENTS)?;
    let made = agents(tx)?;
    journal(tx, to, before, made)
}

/// In order: each statement reads what the ones before it wrote.
const STATEMENTS: &str = "
    insert into leash_view.owner (uid, session)
    select distinct on (uid) uid, session from batch where named order by uid, cursor
    on conflict do nothing;

    -- A prompt that is not a repeat starts a turn.
    insert into leash_view.event (record, cursor, session, turn, call, carried)
    select id, cursor, session,
           (known + count(*) filter (where kind = 'prompt' and not carried)
                    over (partition by session order by cursor))::integer,
           call, carried
    from (select b.*, leash_view.txt(b.body, 'tool_id') as call, coalesce(s.turns, 0) as known,
                 b.named and o.session <> b.session as carried
          from batch b
          left join leash_view.session s on s.id = b.session
          left join leash_view.owner o on o.uid = b.uid) e;

    insert into leash_view.usage
        (uid, session, day, tokens_in, tokens_out, cached_in, cached_out, cost, cost_kind)
    select b.uid, (array_agg(b.session order by b.cursor))[1],
           (array_agg((b.at at time zone 'UTC')::date order by b.cursor))[1],
           max(leash_view.num(b.body, 'tin')), max(leash_view.num(b.body, 'tout')),
           max(leash_view.num(b.body, 'tcr')), max(leash_view.num(b.body, 'tcw')),
           max(leash_view.num(b.body, 'cost', 1000000)),
           (array_agg(leash_view.txt(b.body, 'cost_kind') order by b.cursor))[1]
    from batch b join leash_view.event e on e.record = b.id
    where b.kind = 'usage' and not e.carried
    group by b.uid
    on conflict (uid) do update set
        tokens_in  = greatest(usage.tokens_in,  excluded.tokens_in),
        tokens_out = greatest(usage.tokens_out, excluded.tokens_out),
        cached_in  = greatest(usage.cached_in,  excluded.cached_in),
        cached_out = greatest(usage.cached_out, excluded.cached_out),
        cost       = greatest(usage.cost,       excluded.cost),
        cost_kind  = coalesce(usage.cost_kind,  excluded.cost_kind);

    -- A field keeps its last value that says something. The workspace and the harness keep their first.
    insert into leash_view.session as s
        (id, host, harness, own_id, parent, workspace, branch, title, model, state,
         started, latest, turns, tokens, cost, known_at)
    select session, (array_agg(host order by cursor))[1],
           coalesce((array_agg(harness order by cursor) filter (where harness is not null))[1], ''),
           (array_agg(own_id    order by cursor desc) filter (where own_id    is not null))[1],
           (array_agg(parent    order by cursor desc) filter (where parent    is not null))[1],
           (array_agg(workspace order by cursor)      filter (where workspace is not null))[1],
           (array_agg(branch    order by cursor desc) filter (where branch    is not null))[1],
           (array_agg(title     order by cursor desc) filter (where title     is not null))[1],
           (array_agg(model     order by cursor desc) filter (where model     is not null))[1],
           'idle',
           min(at), max(at), 0, 0, 0, min(cursor) filter (where workspace is not null)
    from (select session, cursor, at, host, harness, leash_view.txt(body, 'model') as model,
                 case when about then leash_view.txt(body, 'id')     end as own_id,
                 case when about then leash_view.txt(body, 'parent') end as parent,
                 case when about then leash_view.txt(body, 'cwd')    end as workspace,
                 case when about then leash_view.txt(body, 'branch') end as branch,
                 case when about then leash_view.txt(body, 'title')  end as title
          from batch) f
    group by session
    on conflict (id) do update set
        harness   = case when s.harness = '' then excluded.harness else s.harness end,
        own_id    = coalesce(excluded.own_id, s.own_id),
        parent    = coalesce(excluded.parent, s.parent),
        workspace = coalesce(s.workspace, excluded.workspace),
        branch    = coalesce(excluded.branch, s.branch),
        title     = coalesce(excluded.title, s.title),
        model     = coalesce(excluded.model, s.model),
        started   = least(s.started, excluded.started),
        latest    = greatest(s.latest, excluded.latest),
        known_at  = coalesce(s.known_at, excluded.known_at);

    -- A session is done when a record says it ended. One that was merely not reported live, by a
    -- partial run or an archive, is as it was.
    update leash_view.session s set state = t.state
    from (select session, (array_agg(state order by cursor desc) filter (where state is not null))[1] as state
          from (select session, cursor,
                       case when leash_view.txt(body, 'event') = 'ended'         then 'done'
                            when body->'live' is distinct from 'true'            then null
                            when leash_view.txt(body, 'waiting') is not null     then 'waiting'
                            when leash_view.txt(body, 'status') = 'idle'         then 'idle'
                            else 'working' end as state
                from batch where about) b
          group by session) t
    where s.id = t.session and t.state is not null;

    update leash_view.session s set
        turns     = (select coalesce(max(turn), 0) from leash_view.event where session = s.id),
        tokens    = u.tokens, cost = u.cost, cost_kind = u.cost_kind
    from (select i.id,
                 leash_view.held(sum(tokens_in + tokens_out + cached_in + cached_out)) as tokens,
                 leash_view.held(sum(cost)) as cost,
                 -- One estimate in a sum makes the sum an estimate.
                 min(cost_kind) as cost_kind
          from (select distinct session as id from batch) i
          left join leash_view.usage on usage.session = i.id group by i.id) u
    where s.id = u.id;

    insert into leash_view.day (day, tokens, cost)
    select day, leash_view.held(sum(tokens_in + tokens_out + cached_in + cached_out)), leash_view.held(sum(cost))
    from leash_view.usage
    where day in (select day from leash_view.usage where uid in (select uid from batch))
    group by day
    on conflict (day) do update set tokens = excluded.tokens, cost = excluded.cost;";

/// The rows of state this batch can change, as JSON, by collection and key.
fn states(tx: &mut Transaction) -> Result<BTreeMap<(String, String), String>, StoreError> {
    let rows = tx.query(
        "select 'session', s.id, to_jsonb(s)::text from leash_view.session s
         where s.id in (select session from batch)
         union all
         select 'day', d.day::text, to_jsonb(d)::text from leash_view.day d
         where d.day in (select (at at time zone 'UTC')::date from batch where kind = 'usage'
                         union select day from leash_view.usage where uid in (select uid from batch))",
        &[],
    )?;
    Ok(rows
        .iter()
        .map(|row| ((row.get(0), row.get(1)), row.get(2)))
        .collect())
}

/// Give every session whose workspace has become known the agent it belongs to. Returns the new agents.
fn agents(tx: &mut Transaction) -> Result<Vec<(String, String)>, StoreError> {
    let waiting = tx.query(
        "select host, harness, workspace from leash_view.session
         where agent is null and workspace is not null and id in (select session from batch)
         group by host, harness, workspace order by min(known_at)",
        &[],
    )?;
    let mut made = Vec::new();
    for row in &waiting {
        let (host, harness, workspace): (&str, &str, &str) = (row.get(0), row.get(1), row.get(2));
        let id = agent_id(host, harness, workspace).to_string();
        let new = tx.query_opt(
            "insert into leash_view.agent as a (id, ordinal, host, harness, workspace)
             select $1, coalesce(max(ordinal) + 1, 0), $2, $3, $4 from leash_view.agent
             on conflict (id) do nothing returning to_jsonb(a)::text",
            &[&id, &host, &harness, &workspace],
        )?;
        tx.execute(
            "update leash_view.session set agent = $1
             where agent is null and host = $2 and harness = $3 and workspace = $4
               and id in (select session from batch)",
            &[&id, &host, &harness, &workspace],
        )?;
        made.extend(new.map(|row| (id, row.get(0))));
    }
    Ok(made)
}

/// Record what changed. All of it happened at one instant, the commit, so nobody could have seen a
/// state between.
fn journal(
    tx: &mut Transaction,
    commit: i64,
    before: BTreeMap<(String, String), String>,
    made: Vec<(String, String)>,
) -> Result<(), StoreError> {
    let agents = made
        .into_iter()
        .map(|(key, row)| ("agent".to_owned(), key, None, row));
    let changed = states(tx)?.into_iter().filter_map(|(key, after)| {
        let was = before.get(&key).cloned();
        (was.as_ref() != Some(&after)).then_some((key.0, key.1, was, after))
    });
    let (mut seqs, mut collections, mut keys, mut befores, mut afters) =
        (vec![], vec![], vec![], vec![], vec![]);
    for (seq, (collection, key, was, after)) in agents.chain(changed).enumerate() {
        seqs.push(seq as i32);
        collections.push(collection);
        keys.push(key);
        befores.push(was);
        afters.push(after);
    }
    tx.execute(
        "insert into leash_view.change (cursor, seq, collection, key, before, after)
         select $1, * from unnest($2::integer[], $3::text[], $4::text[], $5::text[]::jsonb[], $6::text[]::jsonb[])",
        &[&commit, &seqs, &collections, &keys, &befores, &afters],
    )?;
    Ok(())
}

/// The agent a session belongs to when nobody launched it as one: the same host, harness and folder are
/// the same agent, for life.
fn agent_id(host: &str, harness: &str, workspace: &str) -> AgentId {
    let mut hash = Sha256::new();
    hash.update(b"leash.imported-agent.v1\0");
    for part in [host, harness, workspace] {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part);
    }
    let mut random = [0; 10];
    random.copy_from_slice(&hash.finalize()[..10]);
    let epoch = Timestamp::from_unix_micros(0).expect("the epoch is a time");
    AgentId::assign(epoch, random).expect("the epoch is not before 1970")
}
