-- A call's time window closes at its first recorded result. The query cursor
-- limits both ends so that later evidence cannot alter a historical answer.
create function leash.call_windows(observed_host text, until_cursor bigint)
returns table(call_id text, session_id text, named_path text, started timestamptz,
              finished timestamptz, opening text, closing text)
language sql stable as $$
    select e.dst, t.subject->>'session', t.body->>'path', t.at, finish.at, t.id, finish.id
    from leash.record t
    join leash.ref e on e.src=t.id and e.kind='about' and left(e.dst,3)='tc_'
    cross join lateral (
        select r.at, r.id from leash.ref link join leash.record r on r.id=link.src
        where link.dst=e.dst and link.kind='effect_of' and r.host=t.host
          and r.subject->>'session'=t.subject->>'session'
          and (r.kind='tool.result' or (r.kind='fs.observation' and r.body->>'source'='tool_result'))
          and r.cursor<=until_cursor and r.at>=t.at
        order by r.at,r.id limit 1
    ) finish
    where t.kind in ('tool.call','shell') and t.host=observed_host and t.cursor<=until_cursor
$$;

create function leash.file_owner(observation text, until_cursor bigint)
returns table(call_id text, session_id text, basis text, evidence text[])
language sql stable as $$
    with obs as (
        select * from leash.record where id=observation and kind='fs.observation' and cursor<=until_cursor
    ), direct as (
        select e.dst as call_id from leash.ref e join obs on e.src=obs.id
        where e.kind='effect_of' and left(e.dst,3)='tc_'
    ), matches as (
        select w.*, case when obs.surface='audit' and obs.body->>'pid' ~ '^[1-9][0-9]*$'
              and obs.body->>'agent_pid' ~ '^[1-9][0-9]*$'
              and w.session_id=obs.subject->>'session' then 'process_session'
              when coalesce(obs.body->>'pid','') !~ '^[1-9][0-9]*$' and left(w.named_path,1)='/' and w.named_path=obs.body->>'path' then 'named_path'
              end as reason
        from obs cross join lateral leash.call_windows(obs.host,until_cursor) w
        where obs.at between w.started and w.finished and not exists(select from direct)
          and obs.body->>'op' in ('write','create','unlink','rename','link')
          and coalesce(obs.body->>'result','ok')='ok'
          and (obs.subject->>'session' is null or obs.subject->>'session'=w.session_id)
    ), candidates as (
        select * from matches where reason is not null
          and (reason='process_session' or not exists(select from matches where reason='process_session'))
    ), chosen as (
        select * from candidates where (select count(distinct c.call_id) from candidates c)=1
        order by started,opening limit 1
    )
    select case when (select count(*) from direct)=1 then (select min(d.call_id) from direct d)
                when not exists(select from direct) then chosen.call_id end,
           coalesce(obs.subject->>'session',chosen.session_id),
           case when (select count(*) from direct)=1 then 'reported'
                when (select count(*) from direct)>1 then 'ambiguous'
                when chosen.reason is not null then chosen.reason
                when exists(select from candidates) then 'ambiguous'
                when obs.subject->>'session' is not null then 'session'
                else 'unowned' end,
           array_remove(array[obs.id,chosen.opening,chosen.closing],null)
    from obs left join chosen on true
$$;

create index file_change_time on leash.record(host, at) where kind='fs.observation';
