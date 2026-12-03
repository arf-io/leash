//! Records, custody and projections in PostgreSQL.
//!
//! [`Store`] appends records and never changes one. A record keeps the cursor it was given when it
//! was first stored, and cursors follow commit order: once a reader has seen a cursor, no smaller
//! one can appear (INV-06).

#![forbid(unsafe_code)]

mod store;

pub use postgres;
pub use store::{Appended, Batch, Cursor, Snapshot, Store, StoreError, Stored};
