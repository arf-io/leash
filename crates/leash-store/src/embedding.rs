//! A local word-vector model. Its file digest scopes both stored and query vectors.
use leash_model::{BlobId, Record};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{self, BufRead};

pub struct EmbeddingModel {
    pub id: BlobId,
    dimensions: usize,
    words: HashMap<String, Vec<f32>>,
}

impl EmbeddingModel {
    /// Read the text word2vec format: a vocabulary size and dimension, then one word and vector per line.
    pub fn read(mut input: impl BufRead) -> io::Result<Self> {
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "invalid word-vector model");
        let mut hash = Sha256::new();
        let mut line = String::new();
        input.read_line(&mut line)?;
        hash.update(line.as_bytes());
        let mut header = line.split_whitespace();
        let count: usize = header.next().and_then(|s| s.parse().ok()).ok_or_else(bad)?;
        let dim: usize = header.next().and_then(|s| s.parse().ok()).ok_or_else(bad)?;
        if header.next().is_some() || count == 0 || !(1..=2000).contains(&dim) {
            return Err(bad());
        }
        let mut words = HashMap::new();
        loop {
            line.clear();
            if input.read_line(&mut line)? == 0 {
                break;
            }
            hash.update(line.as_bytes());
            let mut fields = line.split_whitespace();
            let Some(word) = fields.next() else { continue };
            let vector: Vec<_> = fields
                .map(|s| {
                    s.parse::<f32>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .ok_or_else(bad)
                })
                .collect::<Result<_, _>>()?;
            if vector.len() != dim || words.insert(word.to_owned(), vector).is_some() {
                return Err(bad());
            }
        }
        if words.len() != count {
            return Err(bad());
        }
        Ok(Self {
            id: BlobId::from_digest(hash.finalize().into()),
            dimensions: dim,
            words,
        })
    }

    pub fn embed(&self, text: &str) -> Option<Vec<i16>> {
        let mut sum = vec![0f64; self.dimensions];
        for word in text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
        {
            if let Some(v) = self
                .words
                .get(word)
                .or_else(|| self.words.get(&word.to_lowercase()))
            {
                for (total, x) in sum.iter_mut().zip(v) {
                    *total += f64::from(*x);
                }
            }
        }
        let max = sum.iter().fold(0f64, |max, x| max.max(x.abs()));
        (max > 0.).then(|| {
            sum.into_iter()
                .map(|x| (x / max * 32767.).round() as i16)
                .collect()
        })
    }

    fn record(&self, r: &Record) -> Option<Vec<i16>> {
        if r.body["secret"] == true {
            return None;
        }
        let mut text = r.kind.name().to_owned();
        fn add(text: &mut String, v: &serde_json::Value) {
            if text.len() >= 65_536 {
                return;
            }
            match v {
                serde_json::Value::String(s) => {
                    text.push(' ');
                    let end = s
                        .floor_char_boundary((65_536usize.saturating_sub(text.len())).min(s.len()));
                    text.push_str(&s[..end]);
                }
                serde_json::Value::Array(a) => {
                    for item in a {
                        add(text, item);
                    }
                }
                serde_json::Value::Object(o) => {
                    for item in o.values() {
                        add(text, item);
                    }
                }
                _ => (),
            }
        }
        add(&mut text, &r.body);
        self.embed(&text)
    }
}

use crate::store::{stored, SELECT};
use crate::{Cursor, Snapshot, Store, StoreError, Stored};

fn literal(v: &[i16]) -> String {
    format!(
        "[{}]",
        v.iter().map(i16::to_string).collect::<Vec<_>>().join(",")
    )
}

impl Store {
    /// Index the committed prefix once per model. The per-model checkpoint also advances
    /// past withheld and out-of-vocabulary records, without storing vectors for them.
    pub fn index_vectors(&mut self, model: &EmbeddingModel) -> Result<usize, StoreError> {
        let mut tx = self.client.transaction()?;
        tx.execute(
            "select pg_advisory_xact_lock($1)",
            &[&0x6c65_6173_685f_7665i64],
        )?;
        tx.batch_execute("create extension if not exists vector;
            create table if not exists leash.embedding(model text not null, record text not null references leash.record, value vector not null, primary key(model,record));
            create table if not exists leash.embedding_cursor(model text primary key, through bigint not null, dimensions integer not null)")?;
        // The identifier and literal contain only a validated SHA-256 and a checked numeric dimension.
        let digest = model
            .id
            .as_str()
            .strip_prefix(BlobId::PREFIX)
            .expect("typed blob");
        // PostgreSQL truncates identifiers at 63 bytes. Scope a collision to slower retrieval only.
        tx.batch_execute(&format!("create index if not exists embed_{} on leash.embedding using hnsw ((value::vector({})) vector_cosine_ops) where model='{}'", &digest[..50],model.dimensions,model.id))?;
        tx.execute(
            "insert into leash.embedding_cursor values ($1,0,$2) on conflict do nothing",
            &[&model.id.as_str(), &(model.dimensions as i32)],
        )?;
        tx.commit()?;
        let ceiling = self.snapshot()?.high_water()?;
        let mut total = 0;
        loop {
            let mut tx = self.client.transaction()?;
            let after: i64 = tx
                .query_one(
                    "select through from leash.embedding_cursor where model=$1 for update",
                    &[&model.id.as_str()],
                )?
                .get(0);
            let rows = tx.query(
                &format!("{SELECT} where cursor>$1 and cursor<=$2 order by cursor limit 256"),
                &[&after, &ceiling.0],
            )?;
            if rows.is_empty() {
                tx.commit()?;
                break;
            }
            let mut last = after;
            for row in rows {
                let row = stored(row)?;
                if let Some(v) = model.record(&row.record) {
                    total+=tx.execute("insert into leash.embedding values($1,$2,$3::text::vector) on conflict do nothing",&[&model.id.as_str(),&row.record.id().as_str(),&literal(&v)])? as usize;
                }
                last = row.cursor.0;
            }
            tx.execute(
                "update leash.embedding_cursor set through=$2 where model=$1",
                &[&model.id.as_str(), &last],
            )?;
            tx.commit()?;
        }
        Ok(total)
    }
}

impl Snapshot<'_> {
    pub fn search_vectors(
        &mut self,
        model: &BlobId,
        query: &[i16],
        through: Cursor,
        limit: u16,
    ) -> Result<Vec<Stored>, StoreError> {
        let dim = query.len();
        if !(1..=2000).contains(&dim) || query.iter().all(|n| *n == 0) {
            return Err(StoreError::View {
                collection: "embeddings".into(),
                why: "invalid query vector".into(),
            });
        }
        let expected = self.tx.query_opt(
            "select dimensions from leash.embedding_cursor where model=$1",
            &[&model.as_str()],
        )?;
        if expected.map(|r| r.get::<_, i32>(0)) != Some(dim as i32) {
            return Err(StoreError::View {
                collection: "embeddings".into(),
                why: "model has not been indexed at this dimension".into(),
            });
        }
        let sql=format!("with hits as (select e.record, e.value::vector({dim}) <=> $1::text::vector({dim}) as distance from leash.embedding e
            join leash.record r on r.id=e.record where e.model='{model}' and r.cursor<=$2 and r.body->'secret' is distinct from 'true'::jsonb
            order by distance,e.record limit $3) {SELECT} where id in(select record from hits) order by (select distance from hits where hits.record=id),id");
        self.tx
            .query(&sql, &[&literal(query), &through.0, &i64::from(limit)])?
            .into_iter()
            .map(stored)
            .collect()
    }
}
