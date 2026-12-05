//! The types every part of Leash shares: ids, the record, kinds, planes and grades.
//!
//! Nothing here reads a clock, a disk or a network. The shapes are those of
//! `design/DATA-MODEL.md`; the rules that can be checked without a store are checked here, when
//! a record is sealed.

#![forbid(unsafe_code)]

mod canonical;
mod id;
mod kind;
mod record;
mod timestamp;

pub use canonical::{canonical_json, CanonicalError};
pub use id::*;
pub use kind::{Grade, Kind, Plane, RefKind, Surface, UnknownCode, UnknownName};
pub use record::{
    AttributionBasis, Custody, Draft, FileOwner, Producer, Receipt, Record, Ref, SealError,
    SourcePointer, Subject,
};
pub use timestamp::{Timestamp, TimestampError};
