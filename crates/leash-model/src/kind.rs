//! The closed vocabularies of a record. Each has a name (in JSON and in text columns) and those the
//! store keeps as a small number have a code that never changes once released.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} is not a known {1}")]
pub struct UnknownName(pub String, pub &'static str);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0} is not the code of a known {1}")]
pub struct UnknownCode(pub i16, pub &'static str);

macro_rules! names {
    ($(#[$doc:meta])* $type:ident, $what:literal { $($variant:ident = $name:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub enum $type { $($variant),+ }

        impl $type {
            pub const ALL: &'static [$type] = &[$($type::$variant),+];
            pub fn name(self) -> &'static str {
                match self { $($type::$variant => $name),+ }
            }
        }
        impl fmt::Display for $type {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(self.name()) }
        }
        impl FromStr for $type {
            type Err = UnknownName;
            fn from_str(s: &str) -> Result<Self, UnknownName> {
                match s { $($name => Ok($type::$variant),)+ _ => Err(UnknownName(s.to_owned(), $what)) }
            }
        }
        impl TryFrom<String> for $type {
            type Error = UnknownName;
            fn try_from(s: String) -> Result<Self, UnknownName> { s.parse() }
        }
        impl From<$type> for String {
            fn from(v: $type) -> String { v.name().to_owned() }
        }
    };
}

macro_rules! codes {
    ($type:ident, $what:literal { $($variant:ident = $code:literal),+ $(,)? }) => {
        impl $type {
            pub fn code(self) -> i16 {
                match self { $($type::$variant => $code),+ }
            }
            pub fn from_code(code: i16) -> Result<Self, UnknownCode> {
                match code { $($code => Ok($type::$variant),)+ _ => Err(UnknownCode(code, $what)) }
            }
        }
    };
}

names!(
    /// How far a record is from intent.
    Plane, "plane" { Intent = "intent", Mind = "mind", Hands = "hands", World = "world", Proof = "proof" }
);
codes!(Plane, "plane" { Intent = 0, Mind = 1, Hands = 2, World = 3, Proof = 4 });

names!(
    /// How sure Leash is of a record. There is no order: a gap is not a weak claim, it is no claim.
    Grade, "grade" {
        Observed = "observed", Held = "held", Signed = "signed", Witnessed = "witnessed", Gap = "gap", Failed = "failed",
    }
);
codes!(Grade, "grade" { Observed = 0, Held = 1, Signed = 2, Witnessed = 3, Gap = 4, Failed = 5 });

names!(
    /// What one record or entity is to another.
    RefKind, "reference kind" {
        CausedBy = "caused_by", PartOf = "part_of", EffectOf = "effect_of", About = "about",
        Supersedes = "supersedes", Corroborates = "corroborates", Answers = "answers", Witnesses = "witnesses",
    }
);
codes!(RefKind, "reference kind" {
    CausedBy = 0, PartOf = 1, EffectOf = 2, About = 3, Supersedes = 4, Corroborates = 5, Answers = 6, Witnesses = 7,
});

names!(
    /// The surface a producer watches (specification, section 4.2).
    Surface, "surface" {
        Transcript = "transcript", Wire = "wire", Terminal = "terminal", Files = "files", Audit = "audit",
        Mcp = "mcp", Git = "git", Hook = "hook", Decision = "decision", Table = "table",
    }
);

names!(
    /// What happened (data model, section 4).
    Kind, "kind" {
        Mandate = "mandate", Delegation = "delegation", Prompt = "prompt", Message = "message", Launch = "launch",
        ExchangeRequest = "exchange.request", ExchangeResponse = "exchange.response", ExchangeRewrite = "exchange.rewrite",
        Thinking = "thinking", Prose = "prose", Plan = "plan", Usage = "usage",
        ToolCall = "tool.call", ToolResult = "tool.result", Shell = "shell", PermissionRequest = "permission.request",
        FsObservation = "fs.observation", Process = "process", Net = "net", Git = "git", Terminal = "terminal",
        Decision = "decision", HoldOpened = "hold.opened", HoldAnswered = "hold.answered", Breaker = "breaker",
        Receipt = "receipt", Witness = "witness", Verification = "verification", Gap = "gap",
        Claim = "claim", Con = "con", Presence = "presence", Vote = "vote", Comment = "comment",
        MemoryItem = "memory.item", MemoryPromotion = "memory.promotion", MemoryDecay = "memory.decay",
        ContextPack = "context.pack", Relay = "relay", Life = "life",
    }
);

impl Kind {
    /// The plane this kind always sits on, or `None` for a kind that may sit on any.
    pub fn plane(self) -> Option<Plane> {
        use Kind::*;
        Some(match self {
            Mandate | Delegation | Prompt | Message | Launch => Plane::Intent,
            ExchangeRequest | ExchangeResponse | ExchangeRewrite | Thinking | Prose | Plan
            | Usage => Plane::Mind,
            ToolCall | ToolResult | Shell | PermissionRequest => Plane::Hands,
            FsObservation | Process | Net | Git | Terminal => Plane::World,
            Decision | HoldOpened | HoldAnswered | Breaker | Receipt | Witness | Verification
            | Gap => Plane::Proof,
            Claim | Con | Presence | Vote | Comment | MemoryItem | MemoryPromotion
            | MemoryDecay | ContextPack | Relay | Life => return None,
        })
    }
}
