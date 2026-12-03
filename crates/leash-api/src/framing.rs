use std::io::{self, BufRead, Read, Write};
use std::num::NonZeroUsize;

use serde::{de::DeserializeOwned, Serialize};

use crate::{ClientMessage, ServerMessage};

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("could not read or write a Live API frame")]
    Io(#[from] io::Error),
    #[error("the Live API frame exceeds the configured size")]
    TooLong,
    #[error("the Live API frame ended without a newline")]
    Unterminated,
    #[error("the Live API frame is invalid at column {column}")]
    Decode { column: usize },
    #[error("the Live API frame could not be encoded")]
    Encode,
}

/// Read one request. The frame limit includes the newline.
/// A framing error ends the connection.
pub fn read_request(
    reader: &mut impl BufRead,
    limit: NonZeroUsize,
) -> Result<Option<ClientMessage>, FrameError> {
    read(reader, limit)
}

pub(crate) fn read<T: DeserializeOwned>(
    reader: &mut impl BufRead,
    limit: NonZeroUsize,
) -> Result<Option<T>, FrameError> {
    let mut bytes = Vec::new();
    reader
        .take(limit.get() as u64)
        .read_until(b'\n', &mut bytes)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes.last() != Some(&b'\n') {
        return Err(if bytes.len() == limit.get() {
            FrameError::TooLong
        } else {
            FrameError::Unterminated
        });
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| FrameError::Decode {
            column: error.column(),
        })
}

/// Write and flush one JSON object followed by a newline.
pub fn write_reply(writer: &mut impl Write, reply: &ServerMessage) -> Result<(), FrameError> {
    write(writer, reply)
}

pub(crate) fn write(writer: &mut impl Write, message: &impl Serialize) -> Result<(), FrameError> {
    let bytes = serde_json::to_vec(message).map_err(|_| FrameError::Encode)?;
    writer.write_all(&bytes)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use leash_model::{PackId, Timestamp};
    use serde_json::json;

    use super::*;
    use crate::{RequestId, SubscriptionId};

    fn limit(bytes: usize) -> NonZeroUsize {
        NonZeroUsize::new(bytes).unwrap()
    }

    #[test]
    fn reads_consecutive_requests_and_then_eof() {
        let now = Timestamp::from_unix_micros(1).unwrap();
        let pack = PackId::assign(now, [1; 10]).unwrap();
        let input = format!(
            "{}\n{}\n",
            json!({"type": "query", "request_id": 3, "query": {"view": "pack_overview", "pack": pack}}),
            json!({"type": "unsubscribe", "subscription_id": 7}),
        );
        let mut reader = input.as_bytes();
        assert!(matches!(
            read_request(&mut reader, limit(512)).unwrap(),
            Some(ClientMessage::Query {
                request_id: RequestId(3),
                ..
            })
        ));
        assert_eq!(
            read_request(&mut reader, limit(512)).unwrap(),
            Some(ClientMessage::Unsubscribe {
                subscription_id: SubscriptionId(7),
            })
        );
        assert_eq!(read_request(&mut reader, limit(512)).unwrap(), None);
    }

    #[test]
    fn rejects_incomplete_and_oversized_frames() {
        let input = b"{\"type\":\"unsubscribe\",\"subscription_id\":7}".as_slice();
        let mut incomplete = input;
        let mut oversized = input;
        assert!(matches!(
            read_request(&mut incomplete, limit(512)),
            Err(FrameError::Unterminated)
        ));
        assert!(matches!(
            read_request(&mut oversized, limit(8)),
            Err(FrameError::TooLong)
        ));
    }

    #[test]
    fn malformed_messages_are_reported_without_their_text() {
        let mut input = b"{\"type\":\"sample-secret\"}\n".as_slice();
        let error = read_request(&mut input, limit(512)).unwrap_err();
        assert!(matches!(error, FrameError::Decode { .. }));
        assert!(!error.to_string().contains("sample-secret"));
    }

    #[test]
    fn reply_is_exactly_one_line() {
        let reply = ServerMessage::Clock {
            now: Timestamp::from_unix_micros(1).unwrap(),
        };
        let mut output = Vec::new();
        write_reply(&mut output, &reply).unwrap();
        assert_eq!(output.iter().filter(|b| **b == b'\n').count(), 1);
        assert_eq!(output.last(), Some(&b'\n'));
        assert_eq!(
            serde_json::from_slice::<ServerMessage>(&output).unwrap(),
            reply
        );
    }
}
