//! Records, custody and projections in PostgreSQL.
//!
//! [`Store`] appends records and never changes one. A record keeps the cursor it was given when it
//! was first stored, and cursors follow commit order: once a reader has seen a cursor, no smaller
//! one can appear (INV-06).

#![forbid(unsafe_code)]

pub mod census;
mod custody;
mod embedding;
mod graph;
pub use embedding::EmbeddingModel;
pub use graph::StrataRow;
mod read;
mod restore;
mod store;
mod views;

pub use custody::{Archive, CustodyError, Kept};
pub use postgres;
pub use read::{
    AgentRecord, AgentRow, Anchor, DayRow, Moment, Page, ScoreCell, ScoreMark, SessionRow,
};
pub use restore::RestoreError;
pub use store::{Appended, Batch, Cursor, Detail, Snapshot, Store, StoreError, Stored};
