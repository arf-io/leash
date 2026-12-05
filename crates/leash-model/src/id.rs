//! Typed ids. The prefix says what a thing is; the rest is either the SHA-256 of what the thing is
//! made from, or a ULID where an id is assigned. Both have exactly one spelling.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ulid::Ulid;

use crate::timestamp::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    #[error("{text:?} is not {what}: it should start with {prefix:?}")]
    Prefix {
        text: String,
        what: &'static str,
        prefix: &'static str,
    },
    #[error("{0:?} is not a well-formed id")]
    Malformed(String),
    #[error("{0:?} has no prefix Leash knows")]
    Unknown(String),
    #[error("an id cannot be assigned at {0}, before 1970")]
    BeforeEpoch(Timestamp),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// 64 lower-case hexadecimal digits.
    Sha256,
    /// 26 upper-case Crockford base-32 digits.
    Ulid,
    /// A Git object id: 40 or 64 lower-case hexadecimal digits.
    Git,
}

impl Form {
    fn accepts(self, s: &str) -> bool {
        let hex = || s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        match self {
            Form::Sha256 => s.len() == 64 && hex(),
            Form::Git => (s.len() == 40 || s.len() == 64) && hex(),
            Form::Ulid => Ulid::from_string(s).is_ok_and(|u| u.to_string() == s),
        }
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Each part is preceded by its length, so ("ab", "c") and ("a", "bc") differ.
fn derive(prefix: &str, parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    h.update(b"leash.id.v1\0");
    h.update(prefix.as_bytes());
    for part in parts {
        h.update((part.len() as u64).to_be_bytes());
        h.update(part);
    }
    format!("{prefix}{}", hex(&h.finalize()))
}

macro_rules! ids {
    ($($type:ident $prefix:literal $form:ident $what:literal;)+) => {
        $(
            #[doc = concat!("The id of ", $what, " (`", $prefix, "`).")]
            #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
            #[serde(try_from = "String", into = "String")]
            pub struct $type(String);

            impl $type {
                pub const PREFIX: &'static str = $prefix;
                pub fn as_str(&self) -> &str { &self.0 }
            }
            impl fmt::Display for $type {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
            }
            impl FromStr for $type {
                type Err = IdError;
                fn from_str(s: &str) -> Result<Self, IdError> {
                    let rest = s.strip_prefix($prefix).ok_or_else(|| IdError::Prefix {
                        text: s.to_owned(), what: $what, prefix: $prefix,
                    })?;
                    if Form::$form.accepts(rest) { Ok(Self(s.to_owned())) } else { Err(IdError::Malformed(s.to_owned())) }
                }
            }
            impl TryFrom<String> for $type {
                type Error = IdError;
                fn try_from(s: String) -> Result<Self, IdError> { s.parse() }
            }
            impl From<$type> for String {
                fn from(id: $type) -> String { id.0 }
            }
            impl From<$type> for AnyId {
                fn from(id: $type) -> AnyId { AnyId(id.0) }
            }
            ids!(@assigned $form $type $prefix);
        )+

        impl AnyId {
            /// Every prefix, with what it names.
            pub const PREFIXES: &'static [(&'static str, &'static str)] = &[$(($prefix, $what)),+];
        }
        impl FromStr for AnyId {
            type Err = IdError;
            fn from_str(s: &str) -> Result<Self, IdError> {
                $(if s.starts_with($prefix) { return s.parse::<$type>().map(AnyId::from); })+
                Err(IdError::Unknown(s.to_owned()))
            }
        }
    };
    (@assigned Ulid $type:ident $prefix:literal) => {
        impl $type {
            /// An assigned id. The caller brings the moment and the randomness, all 80 bits a ULID has.
            pub fn assign(at: Timestamp, random: [u8; 10]) -> Result<Self, IdError> {
                // Every Timestamp from 1970 on fits a ULID's 48 bits of milliseconds.
                let millis = u64::try_from(at.unix_micros()).map_err(|_| IdError::BeforeEpoch(at))? / 1000;
                let random = random.iter().fold(0u128, |n, b| n << 8 | u128::from(*b));
                Ok(Self(format!("{}{}", $prefix, Ulid::from_parts(millis, random))))
            }
        }
    };
    (@assigned $form:ident $type:ident $prefix:literal) => {};
}

/// The id of anything: what a reference points at.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AnyId(String);

impl AnyId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl fmt::Display for AnyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl TryFrom<String> for AnyId {
    type Error = IdError;
    fn try_from(s: String) -> Result<Self, IdError> {
        s.parse()
    }
}
impl From<AnyId> for String {
    fn from(id: AnyId) -> String {
        id.0
    }
}

ids! {
    RecordId "rc_" Sha256 "a record";
    BlobId "bl_" Sha256 "a blob";
    HostId "ho_" Ulid "a host";
    WorkspaceId "ws_" Sha256 "a workspace";
    RepositoryId "rp_" Sha256 "a repository";
    PackId "pk_" Ulid "a pack";
    PlayerId "pl_" Ulid "a player";
    AgentId "ag_" Ulid "an agent";
    SessionId "se_" Sha256 "a session";
    TurnId "tn_" Sha256 "a turn";
    EventId "ev_" Sha256 "an event";
    ToolCallId "tc_" Sha256 "a tool call";
    ExchangeId "xw_" Sha256 "a wire exchange";
    FileId "fi_" Sha256 "a file";
    FileVersionId "fv_" Sha256 "a file version";
    FileEffectId "fx_" Sha256 "a file effect";
    ProcessId "px_" Sha256 "a process";
    ConnectionId "cn_" Sha256 "a connection";
    CommitId "cm_" Git "a commit";
    RuleId "rl_" Sha256 "a rule";
    DecisionId "dc_" Sha256 "a decision";
    HoldId "hd_" Sha256 "a hold";
    MessageId "ms_" Ulid "a message";
    ClaimId "cl_" Ulid "a claim";
    MemoryId "me_" Ulid "a memory item";
    ContextPackId "cp_" Ulid "a context pack";
    CellId "ce_" Ulid "a cell";
    LeaseId "ls_" Sha256 "a lease";
}

impl RecordId {
    pub(crate) fn of_canonical(bytes: &[u8]) -> Self {
        Self(format!("{}{}", Self::PREFIX, hex(&Sha256::digest(bytes))))
    }
}

impl BlobId {
    /// The blob that holds exactly these bytes.
    pub fn of(bytes: &[u8]) -> Self {
        Self::from_digest(Sha256::digest(bytes).into())
    }

    /// The blob whose bytes have this SHA-256, when they were too many to hold at once.
    pub fn from_digest(sha256: [u8; 32]) -> Self {
        Self(format!("{}{}", Self::PREFIX, hex(&sha256)))
    }
}

impl PackId {
    /// The one pack there is until packs are declared. Every agent is in it.
    pub fn history() -> Self {
        Self(format!("{}{}", Self::PREFIX, Ulid::from_parts(0, 1)))
    }
}

impl WorkspaceId {
    /// `path` is already canonical: this crate cannot ask a filesystem.
    pub fn of(host: &HostId, path: &str) -> Self {
        Self(derive(
            Self::PREFIX,
            &[host.as_str().as_bytes(), path.as_bytes()],
        ))
    }
}

impl FileId {
    /// An archive without a device number can attest only to its own file lineage.
    pub fn historical(host: &HostId, producer: &str, path: &str, generation: &str) -> Self {
        Self(derive(
            Self::PREFIX,
            &[
                b"historical",
                host.as_str().as_bytes(),
                producer.as_bytes(),
                path.as_bytes(),
                generation.as_bytes(),
            ],
        ))
    }

    /// The same inode on the same host retains its identity when renamed.
    pub fn inode(host: &HostId, device: u64, inode: u64) -> Self {
        Self(derive(
            Self::PREFIX,
            &[
                b"inode",
                host.as_str().as_bytes(),
                &device.to_be_bytes(),
                &inode.to_be_bytes(),
            ],
        ))
    }
}

impl SessionId {
    /// `own_id` is what the harness calls the session.
    pub fn of(harness: &str, own_id: &str, host: &HostId) -> Self {
        Self(derive(
            Self::PREFIX,
            &[
                harness.as_bytes(),
                own_id.as_bytes(),
                host.as_str().as_bytes(),
            ],
        ))
    }
}

impl TurnId {
    pub fn of(session: &SessionId, ordinal: u64) -> Self {
        Self(derive(
            Self::PREFIX,
            &[session.as_str().as_bytes(), &ordinal.to_be_bytes()],
        ))
    }
}

impl EventId {
    pub fn of(record: &RecordId) -> Self {
        Self(derive(Self::PREFIX, &[record.as_str().as_bytes()]))
    }
}

impl ToolCallId {
    /// `call_id` is what the harness calls the call.
    pub fn of(session: &SessionId, call_id: &str) -> Self {
        Self(derive(
            Self::PREFIX,
            &[session.as_str().as_bytes(), call_id.as_bytes()],
        ))
    }
}
