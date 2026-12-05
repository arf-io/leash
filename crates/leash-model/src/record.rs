//! The record: one captured or decided thing. The only primary data in Leash.

use std::ops::Deref;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::canonical::{canonical_json, CanonicalError};
use crate::id::{AgentId, AnyId, BlobId, HostId, PackId, PlayerId, RecordId, SessionId};
use crate::kind::{Grade, Kind, Plane, RefKind, Surface};
use crate::timestamp::Timestamp;

/// Who saw it: the surface it watches and, once producers sign, the key it signs with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Producer {
    pub surface: Surface,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// What the record is about.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<PackId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerId>,
}

/// A typed edge to a record or an entity. A record's edges are a set: order and repeats mean nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ref {
    pub kind: RefKind,
    pub to: AnyId,
}

/// Where the original bytes are: a slice of a blob, and the hash of that slice alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Custody {
    pub blob: BlobId,
    pub offset: u64,
    pub length: u64,
    /// The id the slice would have as a blob of its own. A transcript grows, so the blob a line was
    /// captured in changes while the line does not.
    pub slice: BlobId,
}

/// Where the harness keeps its own copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcePointer {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inode: Option<u64>,
    pub offset: u64,
}

/// A ledger's word that it holds this record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub ledger: String,
    pub sequence: u64,
    pub leaf: String,
    pub signers: Vec<String>,
    pub signed_at: Timestamp,
}

/// Everything a producer says. Sealing it gives a [`Record`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub kind: Kind,
    pub plane: Plane,
    /// When it happened, by the producer's clock.
    pub at: Timestamp,
    /// When the producer recorded it.
    pub seen: Timestamp,
    pub host: HostId,
    pub producer: Producer,
    #[serde(default)]
    pub subject: Subject,
    #[serde(default)]
    pub refs: Vec<Ref>,
    pub body: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<Custody>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourcePointer>,
    /// The grade when it was captured. What it is worth now is derived from later records.
    pub grade: Grade,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt: Option<Receipt>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SealError {
    #[error("a {kind} record sits on the {expected} plane, not {found}")]
    Plane {
        kind: Kind,
        expected: Plane,
        found: Plane,
    },
    #[error("a record cannot be graded {0} without its original bytes")]
    NoBytes(Grade),
    #[error("a record cannot be graded {0} without a receipt")]
    NoReceipt(Grade),
    #[error(transparent)]
    Canonical(#[from] CanonicalError),
    #[error("the record says it is {claimed} but its content is {actual}")]
    WrongId { claimed: RecordId, actual: RecordId },
}

impl Draft {
    /// The bytes the id is the SHA-256 of.
    ///
    /// Left out, each because it can differ between two captures of one thing: `seen`, `grade`,
    /// `receipt`, the producer's key, the blob around the raw slice, and the path and inode of the
    /// source.
    pub fn canonical_form(&self) -> Result<String, CanonicalError> {
        let mut refs: Vec<(&str, &str)> = self
            .refs
            .iter()
            .map(|r| (r.kind.name(), r.to.as_str()))
            .collect();
        refs.sort_unstable();
        refs.dedup();
        let form = json!({
            "form": "leash.record.v1",
            "kind": self.kind,
            "plane": self.plane,
            "at": self.at,
            "host": self.host,
            "surface": self.producer.surface,
            "subject": self.subject,
            "refs": refs,
            "body": self.body,
            "raw": self.raw.as_ref().map(|c| &c.slice),
            "offset": self.source.as_ref().map(|s| s.offset),
        });
        canonical_json(&form)
    }

    /// Check the rules a record can be checked against alone, and give it its id.
    pub fn seal(self) -> Result<Record, SealError> {
        if let Some(expected) = self.kind.plane() {
            if expected != self.plane {
                return Err(SealError::Plane {
                    kind: self.kind,
                    expected,
                    found: self.plane,
                });
            }
        }
        match self.grade {
            Grade::Held if self.raw.is_none() => return Err(SealError::NoBytes(self.grade)),
            Grade::Signed | Grade::Witnessed if self.receipt.is_none() => {
                return Err(SealError::NoReceipt(self.grade))
            }
            _ => {}
        }
        let id = RecordId::of_canonical(self.canonical_form()?.as_bytes());
        Ok(Record { id, content: self })
    }
}

/// A sealed record. It can be read and not changed: a correction is a new record that refers to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Unchecked")]
pub struct Record {
    id: RecordId,
    #[serde(flatten)]
    content: Draft,
}

impl Record {
    pub fn id(&self) -> &RecordId {
        &self.id
    }
    /// The content, to build a different record from.
    pub fn into_draft(self) -> Draft {
        self.content
    }
}

impl Deref for Record {
    type Target = Draft;
    fn deref(&self) -> &Draft {
        &self.content
    }
}

#[derive(Deserialize)]
struct Unchecked {
    id: RecordId,
    #[serde(flatten)]
    content: Draft,
}

impl TryFrom<Unchecked> for Record {
    type Error = SealError;
    fn try_from(u: Unchecked) -> Result<Self, SealError> {
        let record = u.content.seal()?;
        if record.id == u.id {
            Ok(record)
        } else {
            Err(SealError::WrongId {
                claimed: u.id,
                actual: record.id,
            })
        }
    }
}

/// The evidence currently connecting a file observation to a tool call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileOwner {
    pub call: Option<crate::ToolCallId>,
    pub session: Option<crate::SessionId>,
    pub basis: AttributionBasis,
    pub evidence: Vec<crate::RecordId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttributionBasis {
    Reported,
    ProcessSession,
    CorroboratedAudit,
    /// Independent writes identify one harness session without singling out a call.
    CorroboratedSession,
    NamedPath,
    Ambiguous,
    Session,
    Unowned,
}
