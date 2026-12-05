-- Index the recorded kind and normalized text without indexing withheld records.
create function leash.search_document(kind text, body jsonb) returns tsvector
language sql immutable strict parallel safe as $$
    select setweight(to_tsvector('simple', kind), 'A')
        || setweight(jsonb_to_tsvector('simple', body, '["string"]'), 'B')
$$;

create index record_text_search on leash.record
    using gin (leash.search_document(kind, body))
    where body->'secret' is distinct from 'true'::jsonb;

create index file_scan_tail on leash.record(host, (body->>'path'), cursor desc)
    where kind = 'fs.observation' and body->>'source' = 'scan';
