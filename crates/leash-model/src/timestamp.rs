//! A moment, to the microsecond, in UTC. PostgreSQL keeps the same precision, so a stored time reads
//! back equal. Finer digits in a source are dropped here and remain in its original bytes.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Timestamp(i64);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TimestampError {
    #[error("not an RFC 3339 time: {0:?}")]
    Unreadable(String),
    #[error("{0} microseconds is outside the years 0001 to 9999")]
    OutOfRange(i64),
}

impl Timestamp {
    /// 0001-01-01T00:00:00Z, because PostgreSQL has no year 0, and 9999-12-31T23:59:59.999999Z.
    const MIN: i64 = -62_135_596_800_000_000;
    const MAX: i64 = 253_402_300_799_999_999;

    pub fn from_unix_micros(micros: i64) -> Result<Self, TimestampError> {
        if (Self::MIN..=Self::MAX).contains(&micros) {
            Ok(Self(micros))
        } else {
            Err(TimestampError::OutOfRange(micros))
        }
    }

    pub fn unix_micros(self) -> i64 {
        self.0
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let t = OffsetDateTime::from_unix_timestamp_nanos(i128::from(self.0) * 1000)
            .expect("a Timestamp is always within the years 0001 to 9999");
        write!(
            f,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:06}Z",
            t.year(),
            u8::from(t.month()),
            t.day(),
            t.hour(),
            t.minute(),
            t.second(),
            t.microsecond()
        )
    }
}

impl FromStr for Timestamp {
    type Err = TimestampError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let t = OffsetDateTime::parse(s, &Rfc3339)
            .map_err(|_| TimestampError::Unreadable(s.to_owned()))?
            .to_offset(UtcOffset::UTC);
        let micros = t.unix_timestamp_nanos().div_euclid(1000);
        Self::from_unix_micros(
            i64::try_from(micros).map_err(|_| TimestampError::Unreadable(s.to_owned()))?,
        )
    }
}

impl TryFrom<String> for Timestamp {
    type Error = TimestampError;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl From<Timestamp> for String {
    fn from(t: Timestamp) -> String {
        t.to_string()
    }
}
