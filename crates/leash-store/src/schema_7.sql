-- Relate held bytes to a writer only across an observed scan interval. A path
-- alone does not establish identity, and multiple possible writers stay visible.
create or replace function leash.file_owner(observation text, until_cursor bigint)
returns table(call_id text, session_id text, basis text, evidence text[])
language sql stable as $$
    with direct as materialized (
        select * from leash.observation_owner(observation,until_cursor)
    ), scans as (
        select s.*, file.dst as file_id, prior.at as previous_at
        from leash.record s
        join leash.ref file on file.src=s.id and file.kind='about' and left(file.dst,3)='fi_'
        left join lateral (
            select p.at from leash.record p
            where p.host=s.host and p.kind='fs.observation' and p.body->>'source'='scan'
              and p.body->>'path'=s.body->>'path' and p.at<s.at and p.cursor<=until_cursor
            order by p.at desc limit 1
        ) prior on true
        where s.id=observation and s.cursor<=until_cursor and s.body->>'source'='scan'
          and s.body->>'op' in ('write','create')
    ), inputs as materialized (
        select a.id,a.at,a.body->>'op' as op,
               (a.body->>'pid' ~ '^[1-9][0-9]*$' and a.body->>'agent_pid' ~ '^[1-9][0-9]*$') is true as has_actor,
               exists(select from leash.ref f where f.src=a.id and f.kind='about' and f.dst=s.file_id) as same_file,
               s.previous_at, (a.at=s.at or a.at=s.previous_at) is true as at_boundary
        from scans s join leash.record a on a.host=s.host and a.kind='fs.observation'
             and a.surface='audit' and a.cursor<=until_cursor and a.at<=s.at
             and (s.previous_at is null or a.at>=s.previous_at)
        where (a.body->>'path'=s.body->>'path' or a.body->>'path2'=s.body->>'path'
               or exists(select from leash.ref f where f.src=a.id and f.kind='about' and f.dst=s.file_id))
          and (a.body->>'op' in ('write','create','unlink','rename','link')
               or (a.body->>'op'='open' and coalesce(a.body->>'mode','') not in ('r','read')))
          and coalesce(a.body->>'result','ok')='ok'
    ), writers as materialized (
        select i.*,o.call_id,o.session_id,o.basis,o.evidence
        from inputs i cross join lateral leash.observation_owner(i.id,until_cursor) o
    ), tally as (
        select count(*) as n, count(distinct w.call_id) as calls, min(w.call_id) as call_id,
               min(w.session_id) as session_id,
               count(distinct w.session_id)=1 and bool_and(w.session_id is not null
                   and w.has_actor and w.same_file and w.op in ('create','write')
                   and w.basis in ('reported','process_session','session')) as one_session,
               bool_or(w.at_boundary) as tied_to_scan,
               count(distinct w.session_id)<=1 and
                   bool_and(w.same_file and w.op in ('create','write') and w.basis in ('reported','process_session')) as supported,
               bool_or(w.previous_at is not null) or
               (count(*) filter(where w.op='create')=1 and min(w.at)=min(w.at) filter(where w.op='create')) as bounded
        from writers w
    ), decision as (
        select case when d.basis='reported' or t.n=0 or not t.bounded then d.basis
                    when t.tied_to_scan then 'ambiguous'
                    when t.supported and t.calls=1 then 'corroborated_audit'
                    when t.one_session then 'corroborated_session'
                    else 'ambiguous' end as basis
        from direct d cross join tally t
    )
    select case when x.basis='corroborated_audit' then t.call_id
                when x.basis not in ('ambiguous','corroborated_session') then d.call_id end,
           case when x.basis in ('corroborated_audit','corroborated_session') then t.session_id when x.basis<>'ambiguous' then d.session_id end,
           x.basis, case when x.basis in ('corroborated_audit','corroborated_session') or (t.n>0 and x.basis='ambiguous')
                    then array(select distinct unnest(array[observation] || coalesce(
                         (select array_agg(event) from writers w cross join lateral unnest(w.evidence) event),'{}')) order by 1)
                    else d.evidence end
    from direct d cross join decision x cross join tally t
$$;
