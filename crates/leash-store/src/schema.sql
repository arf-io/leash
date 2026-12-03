-- Version 1 of the record store (design/DATA-MODEL.md, section 7.1).

create schema leash;

-- One row. The generation is made with the store and never changes, so a cursor can say which
-- store it came from.
create table leash.store (
    one         boolean primary key default true check (one),
    version     integer not null,
    generation  text    not null default gen_random_uuid()::text
);
insert into leash.store (version) values (1);

create table leash.record (
    id           text        primary key,
    cursor       bigint      generated always as identity unique,
    kind         text        not null,
    plane        smallint    not null,
    at           timestamptz not null,
    seen         timestamptz not null,
    host         text        not null,
    surface      text        not null,
    producer_key text,
    subject      jsonb       not null,
    refs         jsonb       not null,
    body         jsonb       not null,
    raw          jsonb,
    source       jsonb,
    grade        smallint    not null,
    receipt      jsonb
);
create index on leash.record ((subject->>'session'), at);
create index on leash.record (kind, at);

-- The edges of every record, to be walked from either end. Derived from leash.record.refs.
create table leash.ref (
    src  text     not null references leash.record,
    kind smallint not null,
    dst  text     not null,
    primary key (src, kind, dst)
);
create index on leash.ref (dst, kind);

-- INV-02: a record is immutable. The database itself refuses, whoever asks.
create function leash.refuse_change() returns trigger language plpgsql as $$
begin
    raise exception 'leash.% holds immutable records: % refused', tg_table_name, tg_op
        using errcode = 'integrity_constraint_violation';
end $$;
create trigger immutable before update or delete or truncate on leash.record
    for each statement execute function leash.refuse_change();
create trigger immutable before update or delete or truncate on leash.ref
    for each statement execute function leash.refuse_change();
