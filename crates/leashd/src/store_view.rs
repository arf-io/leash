use std::num::NonZeroUsize;
use std::sync::Arc;

use leash_api::{CursorProblem, Query, QueryResult, Refusal};
use leash_store::{Cursor, Snapshot, Store, StoreError};

use crate::{ViewAt, ViewSource};

pub type ProjectView =
    dyn Fn(&mut Snapshot<'_>, &Query, Cursor) -> Result<QueryResult, Refusal> + Send + Sync;

/// A peer's connection to the durable order and its historical views.
pub struct StoreViews {
    store: Store,
    generation: String,
    project: Arc<ProjectView>,
}

impl StoreViews {
    pub fn new(mut store: Store, project: Arc<ProjectView>) -> Result<Self, StoreError> {
        let generation = store.snapshot()?.generation()?;
        Ok(Self {
            store,
            generation,
            project,
        })
    }
}

impl ViewSource for StoreViews {
    fn generation(&self) -> &[u8] {
        self.generation.as_bytes()
    }

    fn snapshot(&mut self, query: &Query) -> Result<ViewAt, Refusal> {
        let mut snapshot = self.store.snapshot().map_err(unavailable)?;
        let through = snapshot.high_water().map_err(unavailable)?;
        let result = (self.project)(&mut snapshot, query, through)?;
        Ok(ViewAt {
            position: position(through)?,
            result,
        })
    }

    fn at(&mut self, query: &Query, after: u64) -> Result<QueryResult, Refusal> {
        let through = store_cursor(after)?;
        let mut snapshot = self.store.snapshot().map_err(unavailable)?;
        if through.0 > 0 {
            let boundary = snapshot
                .commits_after(Cursor(through.0 - 1), 1)
                .map_err(unavailable)?;
            if boundary.first() != Some(&through) {
                return Err(Refusal::InvalidCursor {
                    problem: CursorProblem::InvalidToken,
                });
            }
        }
        (self.project)(&mut snapshot, query, through)
    }

    fn after(
        &mut self,
        query: &Query,
        after: u64,
        limit: NonZeroUsize,
    ) -> Result<Vec<ViewAt>, Refusal> {
        let after = store_cursor(after)?;
        let limit = i64::try_from(limit.get()).map_err(|_| Refusal::Unavailable)?;
        let mut snapshot = self.store.snapshot().map_err(unavailable)?;
        let commits = snapshot.commits_after(after, limit).map_err(unavailable)?;
        let project = &self.project;
        commits
            .into_iter()
            .map(|through| {
                let position = position(through)?;
                let result = project(&mut snapshot, query, through)?;
                Ok(ViewAt { position, result })
            })
            .collect()
    }
}

fn position(cursor: Cursor) -> Result<u64, Refusal> {
    u64::try_from(cursor.0).map_err(|_| Refusal::Unavailable)
}

fn store_cursor(position: u64) -> Result<Cursor, Refusal> {
    i64::try_from(position)
        .map(Cursor)
        .map_err(|_| Refusal::Unavailable)
}

fn unavailable(_: StoreError) -> Refusal {
    Refusal::Unavailable
}
