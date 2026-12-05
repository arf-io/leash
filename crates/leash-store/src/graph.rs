use leash_model::{AnyId, HostId, Kind, RefKind};
use postgres::Transaction;

use crate::store::{stored, Batch, Cursor, Snapshot, StoreError, Stored, SELECT};

impl Snapshot<'_> {
    pub fn latest_file_scan(
        &mut self,
        host: &HostId,
        path: &str,
    ) -> Result<Option<Stored>, StoreError> {
        latest_file_scan(&mut self.tx, host, path)
    }

    /// Records that refer to an entity or record, bounded by a committed cursor.
    pub fn references_to(
        &mut self,
        target: &AnyId,
        relation: Option<RefKind>,
        kind: Option<Kind>,
        through: Cursor,
        limit: u16,
    ) -> Result<Vec<Stored>, StoreError> {
        let sql = format!(
            "{SELECT} where id in (
                select src from leash.ref where dst = $1 and ($2::text is null or kind = $2)
            ) and cursor <= $3 and ($4::text is null or kind = $4)
            order by cursor desc limit $5"
        );
        self.tx
            .query(
                &sql,
                &[
                    &target.as_str(),
                    &relation.map(RefKind::name),
                    &through.0,
                    &kind.map(Kind::name),
                    &i64::from(limit),
                ],
            )?
            .into_iter()
            .map(stored)
            .collect()
    }

    /// Ranked text matches from every recorded kind at this committed cursor.
    pub fn search_text(
        &mut self,
        term: &str,
        through: Cursor,
        limit: u16,
    ) -> Result<Vec<Stored>, StoreError> {
        let sql = format!(
            "{SELECT} where body->'secret' is distinct from 'true'::jsonb
            and cursor <= $2
            and leash.search_document(kind, body) @@ websearch_to_tsquery('simple', $1)
            order by ts_rank(leash.search_document(kind, body), websearch_to_tsquery('simple', $1)) desc,
                     cursor desc limit $3"
        );
        self.tx
            .query(&sql, &[&term, &through.0, &i64::from(limit)])?
            .into_iter()
            .map(stored)
            .collect()
    }
}

impl Batch<'_> {
    /// Look up the scan again under the append lock before submitting a new version.
    pub fn latest_file_scan(
        &mut self,
        host: &HostId,
        path: &str,
    ) -> Result<Option<Stored>, StoreError> {
        latest_file_scan(self.transaction(), host, path)
    }
}

fn latest_file_scan(
    tx: &mut Transaction<'_>,
    host: &HostId,
    path: &str,
) -> Result<Option<Stored>, StoreError> {
    let sql = format!(
        "{SELECT} where host = $1 and body->>'path' = $2
        and kind = 'fs.observation' and body->>'source' = 'scan' order by cursor desc limit 1"
    );
    tx.query_opt(&sql, &[&host.as_str(), &path])?
        .map(stored)
        .transpose()
}
