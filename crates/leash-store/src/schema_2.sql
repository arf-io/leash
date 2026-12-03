-- Version 2: where each committed batch ended. Views are worked out batch by batch, so a rebuild needs
-- to know them.
create table leash.commit (cursor bigint primary key);
-- What was stored before batches were kept is one batch.
insert into leash.commit (cursor) select max(cursor) from leash.record having count(*) > 0;
create trigger immutable before update or delete or truncate on leash.commit
    for each statement execute function leash.refuse_change();
