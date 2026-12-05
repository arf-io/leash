-- Projections: everything here is worked out from leash.record and can be dropped and made again
-- (INV-03). `project` in views.rs fills these tables, one committed batch at a time, in commit order.

create schema leash_view;

create table leash_view.version (one boolean primary key default true check (one), version integer not null);

-- A field of a record's body as text or as a whole number, whatever a producer put there. A view must
-- never refuse a record, so a field of the wrong type is absent and a number is held to what a bigint
-- can count.
create function leash_view.txt(body jsonb, field text) returns text language sql immutable as $$
    select case when jsonb_typeof(body->field) = 'string' then nullif(btrim(body->>field), '') end
$$;
create function leash_view.num(body jsonb, field text, scale integer default 1) returns bigint
    language sql immutable as $$
    select case when jsonb_typeof(body->field) = 'number'
                then least(greatest(round((body->>field)::numeric * scale), 0), 1000000000000000)::bigint
                else 0 end
$$;

-- A total of fields each already held to a bigint, held to a bigint in turn. sum() works in numeric,
-- so it never overflows; this keeps the result inside what the bigint columns can hold, so a sum over
-- very many records saturates instead of raising 22003 and rolling back the valid append that made it.
create function leash_view.held(total numeric) returns bigint language sql immutable as $$
    select least(greatest(coalesce(total, 0), 0), 9223372036854775807)::bigint
$$;

-- Which session first recorded an event. A harness that resumes a session copies its earlier lines into
-- the new one, and those must not count as new activity.
create table leash_view.owner (
    uid     bytea primary key,             -- sha256 of the harness and the event's own id
    session text  not null
);

create table leash_view.event (
    record  text    primary key,
    cursor  bigint  not null unique,
    session text    not null,
    turn    integer not null,              -- prompts so far in the session, this one included
    call    text,                          -- the harness's own id of the tool call
    carried boolean not null               -- repeats an event another session recorded first
);
create index on leash_view.event (session, turn);

create table leash_view.agent (
    id        text    primary key,
    ordinal   integer not null unique,     -- the order agents appeared in: hue and sigil rest on it
    host      text    not null,
    harness   text    not null,
    workspace text    not null
);

create table leash_view.session (
    id        text        primary key,
    agent     text        references leash_view.agent,   -- null until the workspace is known, then fixed
    host      text        not null,
    harness   text        not null,
    own_id    text,                                       -- what the harness calls the session
    parent    text,
    workspace text,                                       -- the first folder it was seen in
    branch    text,
    title     text,
    model     text,
    state     text        not null,                       -- working | waiting | idle | done
    started   timestamptz not null,
    latest    timestamptz not null,
    turns     integer     not null,
    tokens    bigint      not null,
    cost      bigint      not null,                       -- millionths of a dollar
    cost_kind text,                                       -- reported | estimated; null when none
    known_at  bigint                                      -- cursor of the record that gave the workspace
);
create index on leash_view.session (agent, latest);

-- The largest counts seen for one usage report. A harness repeats a report as a reply streams.
create table leash_view.usage (
    uid       bytea   primary key,
    session   text    not null,
    day       date    not null,                           -- UTC
    tokens_in bigint  not null, tokens_out bigint not null,
    cached_in bigint  not null, cached_out bigint not null,
    cost      bigint  not null,
    cost_kind text
);
create index on leash_view.usage (session);
create index on leash_view.usage (day);

-- What each UTC day cost.
create table leash_view.day (
    day    date   primary key,
    tokens bigint not null,
    cost   bigint not null                                -- millionths of a dollar
);

-- Every change to a row that holds a state, so a subscriber can be brought forward from any cursor.
create table leash_view.change (
    cursor     bigint  not null,                          -- the commit that made it
    seq        integer not null,
    collection text    not null,                          -- session | agent | day
    key        text    not null,
    before     jsonb,
    after      jsonb   not null,
    primary key (cursor, seq)
);
create index on leash_view.change (collection, key, cursor);
