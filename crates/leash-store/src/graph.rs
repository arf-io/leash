use leash_model::{
    AnyId, AttributionBasis, FileId, FileOwner, HostId, Kind, RecordId, RefKind, ToolCallId,
};
use postgres::Transaction;

use crate::store::{stored, Batch, Cursor, Snapshot, StoreError, Stored, SELECT};

pub type StrataRow = (Stored, Option<leash_model::AgentId>, Option<u32>);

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

    pub fn file_owner(
        &mut self,
        observation: &RecordId,
        through: Cursor,
    ) -> Result<FileOwner, StoreError> {
        let row = self.tx.query_one(
            "select call_id, session_id, basis, evidence from leash.file_owner($1,$2)",
            &[&observation.as_str(), &through.0],
        )?;
        let damaged = |why: &str| StoreError::View {
            collection: "file attribution".into(),
            why: why.into(),
        };
        Ok(FileOwner {
            call: row
                .get::<_, Option<String>>(0)
                .map(|s| s.parse())
                .transpose()
                .map_err(|_| damaged("invalid tool ID"))?,
            session: row
                .get::<_, Option<String>>(1)
                .map(|s| s.parse())
                .transpose()
                .map_err(|_| damaged("invalid session ID"))?,
            basis: match row.get::<_, &str>(2) {
                "reported" => AttributionBasis::Reported,
                "process_session" => AttributionBasis::ProcessSession,
                "corroborated_audit" => AttributionBasis::CorroboratedAudit,
                "corroborated_session" => AttributionBasis::CorroboratedSession,
                "named_path" => AttributionBasis::NamedPath,
                "ambiguous" => AttributionBasis::Ambiguous,
                "session" => AttributionBasis::Session,
                "unowned" => AttributionBasis::Unowned,
                _ => return Err(damaged("unknown attribution basis")),
            },
            evidence: row
                .get::<_, Vec<String>>(3)
                .iter()
                .map(|id| id.parse())
                .collect::<Result<_, _>>()
                .map_err(|_| damaged("invalid evidence ID"))?,
        })
    }

    pub fn effects_for_call(
        &mut self,
        call: &ToolCallId,
        through: Cursor,
        limit: u16,
    ) -> Result<Vec<Stored>, StoreError> {
        // Only the next scan after an audited write can hold that interval's bytes.
        let sql = format!("with candidates as materialized (
            select f.id,f.host,f.at,f.surface,f.body from leash.ref e join leash.record t on t.id=e.src
            join leash.record f on f.host=t.host and f.kind='fs.observation' and f.at>=t.at
            where e.dst=$1 and e.kind='about' and t.kind in ('shell','tool.call') and t.cursor<=$2 and f.cursor<=$2
              and exists(select from leash.ref z join leash.record r on r.id=z.src
                         where z.dst=$1 and z.kind='effect_of' and r.at>=f.at and r.cursor<=$2
                         and (r.kind='tool.result' or (r.kind='fs.observation' and r.body->>'source'='tool_result')))
            union
            select f.id,f.host,f.at,f.surface,f.body from leash.ref e join leash.record f on f.id=e.src
            where e.dst=$1 and e.kind='effect_of' and f.kind='fs.observation' and f.cursor<=$2
        ) {SELECT} where id in (
            select c.id from candidates c
            union
            select scan.id from candidates c join leash.ref file on file.src=c.id and file.kind='about' and left(file.dst,3)='fi_'
            cross join lateral (
                select s.id from leash.ref f join leash.record s on s.id=f.src
                where f.dst=file.dst and f.kind='about' and s.host=c.host and s.kind='fs.observation'
                  and s.body->>'source'='scan' and s.at>=c.at and s.cursor<=$2
                order by s.at,s.id limit 1
            ) scan where c.surface='audit'
        ) and (select call_id from leash.file_owner(id,$2))=$1
        order by at desc,id limit $3");
        self.tx
            .query(&sql, &[&call.as_str(), &through.0, &i64::from(limit)])?
            .into_iter()
            .map(stored)
            .collect()
    }

    pub fn file_history(
        &mut self,
        file: &FileId,
        through: Cursor,
        limit: u16,
    ) -> Result<Vec<Stored>, StoreError> {
        let sql = format!("{SELECT} where id in (select src from leash.ref where dst=$1 and kind='about')
            and kind='fs.observation' and cursor<=$2 order by at desc,
            case when jsonb_typeof(body->'kernel_sequence')='number' then (body->>'kernel_sequence')::numeric end desc nulls last,id limit $3");
        self.tx
            .query(&sql, &[&file.as_str(), &through.0, &i64::from(limit)])?
            .into_iter()
            .map(stored)
            .collect()
    }

    pub fn browse_files(&mut self, through: Cursor, limit: u16) -> Result<Vec<Stored>, StoreError> {
        let sql = format!(
            "{SELECT} where id in (
                select distinct on (e.dst) r.id from leash.ref e
                join leash.record r on r.id=e.src
                where e.kind='about' and left(e.dst,3)='fi_' and r.kind='fs.observation'
                  and r.cursor <= $1
                order by e.dst, r.at desc, r.id
            ) order by at desc, id limit $2"
        );
        self.tx
            .query(&sql, &[&through.0, &i64::from(limit)])?
            .into_iter()
            .map(stored)
            .collect()
    }

    pub fn browse(
        &mut self,
        kind: Option<Kind>,
        through: Cursor,
        limit: u16,
    ) -> Result<Vec<Stored>, StoreError> {
        let sql=format!("{SELECT} where cursor<=$1 and ($2::text is null or kind=$2) order by at desc,id limit $3");
        self.tx
            .query(
                &sql,
                &[&through.0, &kind.map(Kind::name), &i64::from(limit)],
            )?
            .into_iter()
            .map(stored)
            .collect()
    }

    pub fn strata(&mut self, through: Cursor, limit: u16) -> Result<Vec<StrataRow>, StoreError> {
        let wrapped=format!("select points.*,s.agent,a.ordinal from ({SELECT} where cursor<=$1 order by at desc, id limit $2) points
            left join leash.record r on r.id=points.id
            left join leash_view.session s on s.id=r.subject->>'session' and s.known_at<=$1
            left join leash_view.agent a on a.id=s.agent order by r.at desc,points.id");
        self.tx
            .query(&wrapped, &[&through.0, &i64::from(limit)])?
            .into_iter()
            .map(|row| {
                let agent = row
                    .get::<_, Option<&str>>(16)
                    .map(str::parse)
                    .transpose()
                    .map_err(|_| StoreError::View {
                        collection: "strata".into(),
                        why: "invalid agent identity".into(),
                    })?;
                let ordinal = row
                    .get::<_, Option<i32>>(17)
                    .and_then(|v| v.try_into().ok());
                Ok((stored(row)?, agent, ordinal))
            })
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
    /// Last committed observation of the named local branch.
    pub fn git_tip(
        &mut self,
        host: &HostId,
        repo: &str,
        branch: &str,
    ) -> Result<Option<Stored>, StoreError> {
        let sql = format!("{SELECT} where host=$1 and kind='git' and body->>'repo'=$2 and body->>'branch'=$3 order by cursor desc limit 1");
        self.transaction()
            .query_opt(&sql, &[&host.as_str(), &repo, &branch])?
            .map(stored)
            .transpose()
    }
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
