use std::time::Duration;

use leash_model::{Grade, Plane, Record, RecordId};
use postgres::fallible_iterator::FallibleIterator;
use postgres::{Client, IsolationLevel, NoTls, Row, Transaction};
use serde_json::{json, Value};

use crate::custody::{Archive, CustodyError};
use crate::views;

const SCHEMA: &str = include_str!("schema.sql");
/// What takes a store from each version to the next. A new store takes the same steps.
const UPGRADES: [(i32, &str); 6] = [
    (1, include_str!("schema_2.sql")),
    (2, include_str!("schema_3.sql")),
    (3, include_str!("schema_4.sql")),
    (4, include_str!("schema_5.sql")),
    (5, include_str!("schema_6.sql")),
    (6, include_str!("schema_7.sql")),
];
const VERSION: i32 = 7;
/// Held by whoever appends, until it commits. An identity column is numbered at insert, so without
/// this a slow transaction could commit a cursor below one a subscriber has already passed.
const APPEND_LOCK: i64 = 0x6c65_6173_685f_6170;
const MIGRATE_LOCK: i64 = 0x6c65_6173_685f_6d69;
const CHANNEL: &str = "leash_record";

/// A place in the order records were committed in. Zero is before the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Cursor(pub i64);

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database: {0}")]
    Database(#[from] postgres::Error),
    #[error("the store is version {found}; this program knows version {known}")]
    Version { found: i32, known: i32 },
    #[error("record {id} is damaged in the store and is not served: {why}")]
    Damaged { id: String, why: String },
    #[error(transparent)]
    Custody(#[from] CustodyError),
    #[error("a row of the {collection} view cannot be read: {why}")]
    View { collection: String, why: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    pub cursor: Cursor,
    pub record: Record,
}

/// A record and the original bytes it names. `raw` is `None` for a record that claims none.
#[derive(Debug, Clone, PartialEq)]
pub struct Detail {
    pub stored: Stored,
    pub raw: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Appended {
    /// How many records were new. The others were stored already and stay as they were.
    pub new: usize,
    /// Every record committed so far is at or before this cursor.
    pub high_water: Cursor,
}

pub struct Store {
    pub(crate) client: Client,
}

impl Store {
    /// Connect, and make or check the schema.
    pub fn open(url: &str) -> Result<Self, StoreError> {
        let mut client = Client::connect(url, NoTls)?;
        let mut tx = client.transaction()?;
        tx.execute("select pg_advisory_xact_lock($1)", &[&MIGRATE_LOCK])?;
        let exists: bool = tx
            .query_one("select to_regclass('leash.store') is not null", &[])?
            .get(0);
        if !exists {
            tx.batch_execute(SCHEMA)?;
        }
        let mut found: i32 = tx.query_one("select version from leash.store", &[])?.get(0);
        for (from, upgrade) in UPGRADES {
            if found == from {
                tx.batch_execute(upgrade)?;
                found = from + 1;
                tx.execute("update leash.store set version = $1", &[&found])?;
            }
        }
        if found != VERSION {
            return Err(StoreError::Version {
                found,
                known: VERSION,
            });
        }
        if views::version(&mut tx)? != Some(views::VERSION) {
            // Nobody may append while the views are behind.
            tx.execute("select pg_advisory_xact_lock($1)", &[&APPEND_LOCK])?;
            views::rebuild(&mut tx)?;
        }
        tx.commit()?;
        Ok(Self { client })
    }

    /// Drop every projection and work them out again from the records.
    pub fn rebuild(&mut self) -> Result<(), StoreError> {
        let mut tx = self.client.transaction()?;
        tx.execute("select pg_advisory_xact_lock($1)", &[&APPEND_LOCK])?;
        views::rebuild(&mut tx)?;
        tx.commit()?;
        Ok(())
    }

    /// Store records that are not stored yet, all or none. One that is there already is left
    /// exactly as it is, whatever this copy says in the fields its id does not cover.
    pub fn append(&mut self, records: &[Record]) -> Result<Appended, StoreError> {
        let mut batch = self.batch()?;
        batch.append(records)?;
        batch.commit()
    }

    /// Start a transaction that can append records together with other changes. It holds the
    /// append lock until it ends, so what it reads cannot be overtaken, and others wait for it.
    pub fn batch(&mut self) -> Result<Batch<'_>, StoreError> {
        let mut tx = self.client.transaction()?;
        tx.execute("select pg_advisory_xact_lock($1)", &[&APPEND_LOCK])?;
        Ok(Batch { tx, new: 0 })
    }

    /// One moment of the store: everything read from it agrees.
    pub fn snapshot(&mut self) -> Result<Snapshot<'_>, StoreError> {
        let tx = self
            .client
            .build_transaction()
            .isolation_level(IsolationLevel::RepeatableRead)
            .read_only(true)
            .start()?;
        Ok(Snapshot { tx })
    }

    /// Start hearing about appends. Call it before the first read, so that nothing committed
    /// between the read and the first [`Store::wait`] goes unheard.
    pub fn listen(&mut self) -> Result<(), StoreError> {
        self.client.batch_execute(&format!("listen {CHANNEL}"))?;
        Ok(())
    }

    /// Wait until something was appended, or the time is up. True means "look again": what was
    /// appended is read from the last cursor, never from the notice. An append is never missed, and
    /// one look may find nothing new.
    pub fn wait(&mut self, at_most: Duration) -> Result<bool, StoreError> {
        let mut notices = self.client.notifications();
        let in_time = notices.timeout_iter(at_most).next()?.is_some();
        heard(in_time, || Ok(notices.iter().next()?.is_some()))
    }
}

/// An append that is not committed yet. Dropped without [`Batch::commit`], it leaves nothing.
pub struct Batch<'a> {
    tx: Transaction<'a>,
    new: usize,
}

impl<'a> Batch<'a> {
    /// Store records that are not stored yet, and say how many were new.
    pub fn append(&mut self, records: &[Record]) -> Result<usize, StoreError> {
        let new = insert(&mut self.tx, records)?;
        self.new += new;
        Ok(new)
    }

    /// For the caller's own tables, such as a collector's read positions.
    pub fn transaction(&mut self) -> &mut Transaction<'a> {
        &mut self.tx
    }

    pub fn commit(mut self) -> Result<Appended, StoreError> {
        let high_water = high_water(&mut self.tx)?;
        if self.new > 0 {
            let last: i64 = self
                .tx
                .query_one("select coalesce(max(cursor), 0) from leash.commit", &[])?
                .get(0);
            self.tx.execute(
                "insert into leash.commit (cursor) values ($1)",
                &[&high_water.0],
            )?;
            views::project(&mut self.tx, last, high_water.0)?;
            self.tx.execute("select pg_notify($1, '')", &[&CHANNEL])?;
        }
        self.tx.commit()?;
        Ok(Appended {
            new: self.new,
            high_water,
        })
    }
}

/// Whether there is a reason to look, taking in every notice that is already here: one look covers
/// them all. A notice that came just after the time was up counts too. It is read off the connection
/// here, so if it did not, nobody would ever hear of it.
fn heard(
    in_time: bool,
    mut another: impl FnMut() -> Result<bool, StoreError>,
) -> Result<bool, StoreError> {
    let mut heard = in_time;
    while another()? {
        heard = true;
    }
    Ok(heard)
}

/// A repeatable-read view of the store.
pub struct Snapshot<'a> {
    pub(crate) tx: Transaction<'a>,
}

impl Snapshot<'_> {
    pub fn high_water(&mut self) -> Result<Cursor, StoreError> {
        high_water(&mut self.tx)
    }

    /// Which store this is. A cursor means nothing in another one.
    pub fn generation(&mut self) -> Result<String, StoreError> {
        Ok(self
            .tx
            .query_one("select generation from leash.store", &[])?
            .get(0))
    }

    pub fn get(&mut self, id: &RecordId) -> Result<Option<Stored>, StoreError> {
        let sql = format!("{SELECT} where id = $1");
        self.tx
            .query_opt(&sql, &[&id.as_str()])?
            .map(stored)
            .transpose()
    }

    /// A record with its original bytes, checked. This is how a record's detail is served: when the
    /// bytes it names are missing or changed, the answer is that error and not the record (INV-01).
    pub fn detail(
        &mut self,
        archive: &Archive,
        id: &RecordId,
    ) -> Result<Option<Detail>, StoreError> {
        let Some(stored) = self.get(id)? else {
            return Ok(None);
        };
        let raw = match &stored.record.raw {
            Some(at) => Some(archive.read(at)?),
            None => None,
        };
        Ok(Some(Detail { stored, raw }))
    }

    /// Records after a cursor, in the order they were committed.
    pub fn records_after(&mut self, after: Cursor, limit: i64) -> Result<Vec<Stored>, StoreError> {
        let sql = format!("{SELECT} where cursor > $1 order by cursor limit $2");
        self.tx
            .query(&sql, &[&after.0, &limit])?
            .into_iter()
            .map(stored)
            .collect()
    }
}

fn high_water(tx: &mut Transaction) -> Result<Cursor, StoreError> {
    let row = tx.query_one("select coalesce(max(cursor), 0) from leash.record", &[])?;
    Ok(Cursor(row.get(0)))
}

fn insert(tx: &mut Transaction, records: &[Record]) -> Result<usize, StoreError> {
    if records.is_empty() {
        return Ok(0);
    }
    let rows: Vec<Value> = records
        .iter()
        .enumerate()
        .map(|(n, r)| {
            json!({
                "n": n, "id": r.id(), "kind": r.kind, "plane": r.plane.code(), "at": r.at, "seen": r.seen,
                "host": r.host, "surface": r.producer.surface, "producer_key": r.producer.key,
                "subject": r.subject, "refs": r.refs, "body": r.body, "raw": r.raw, "source": r.source,
                "grade": r.grade.code(), "receipt": r.receipt,
            })
        })
        .collect();
    // As text: the driver's own JSON type would go through another number format.
    let rows = Value::Array(rows).to_string();
    let inserted = tx.query(
        "insert into leash.record (id, kind, plane, at, seen, host, surface, producer_key,
                                   subject, refs, body, raw, source, grade, receipt)
         select id, kind, plane, at, seen, host, surface, producer_key,
                subject, refs, body, raw, source, grade, receipt
         from jsonb_to_recordset($1::text::jsonb) as r (
             n bigint, id text, kind text, plane smallint, at timestamptz, seen timestamptz,
             host text, surface text, producer_key text, subject jsonb, refs jsonb, body jsonb,
             raw jsonb, source jsonb, grade smallint, receipt jsonb)
         order by n
         on conflict (id) do nothing
         returning id",
        &[&rows],
    )?;
    Ok(inserted.len())
}

pub(crate) const SELECT: &str = r#"
    select cursor, id, kind, plane,
           to_char(at   at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
           to_char(seen at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
           host, surface, producer_key, subject::text, refs::text, body::text, raw::text,
           source::text, grade, receipt::text
    from leash.record"#;

/// Rebuild a record from its row. Its id is worked out again from what was read, so a row that was
/// changed behind the store's back is reported and not served.
pub(crate) fn stored(row: Row) -> Result<Stored, StoreError> {
    let id: String = row.get(1);
    let damaged = |why: String| StoreError::Damaged {
        id: id.clone(),
        why,
    };
    let parse = |column: usize| -> Result<Value, StoreError> {
        match row.get::<_, Option<String>>(column) {
            Some(text) => serde_json::from_str(&text).map_err(|e| damaged(e.to_string())),
            None => Ok(Value::Null),
        }
    };
    let plane = Plane::from_code(row.get(3)).map_err(|e| damaged(e.to_string()))?;
    let grade = Grade::from_code(row.get(14)).map_err(|e| damaged(e.to_string()))?;
    let record = json!({
        "id": id, "kind": row.get::<_, String>(2), "plane": plane,
        "at": row.get::<_, String>(4), "seen": row.get::<_, String>(5),
        "host": row.get::<_, String>(6),
        "producer": { "surface": row.get::<_, String>(7), "key": row.get::<_, Option<String>>(8) },
        "subject": parse(9)?, "refs": parse(10)?, "body": parse(11)?, "raw": parse(12)?,
        "source": parse(13)?, "grade": grade, "receipt": parse(15)?,
    });
    Ok(Stored {
        cursor: Cursor(row.get(0)),
        record: serde_json::from_value(record).map_err(|e| damaged(e.to_string()))?,
    })
}

#[cfg(test)]
mod tests {
    use super::heard;

    #[test]
    fn a_notice_that_comes_just_after_the_time_is_up_is_not_lost() {
        for (in_time, waiting, expected) in [
            (false, 0, false),
            (false, 1, true),
            (true, 0, true),
            (true, 3, true),
        ] {
            let mut left = waiting;
            let more = || {
                left -= 1;
                Ok(left >= 0)
            };
            assert_eq!(heard(in_time, more).unwrap(), expected);
        }
    }
}
