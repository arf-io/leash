use sha2::{Digest, Sha256};

/// A stable scope for replay after reconnecting. The query encoding must retain
/// the same representation across restarts of this protocol version.
pub struct CursorScope {
    store: String,
    query: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorError {
    Malformed,
    DifferentStore,
    DifferentQuery,
    BeyondHead,
}

impl CursorScope {
    pub fn new(store_generation: &[u8], query_encoding: &[u8]) -> Self {
        Self {
            store: format!("{:x}", Sha256::digest(store_generation)),
            query: format!("{:x}", Sha256::digest(query_encoding)),
        }
    }

    pub fn encode(&self, position: u64) -> String {
        format!("v1.{}.{}.{position}", self.store, self.query)
    }

    pub fn decode(&self, token: &str, high_water: u64) -> Result<u64, CursorError> {
        let mut parts = token.split('.');
        let (Some("v1"), Some(store), Some(query), Some(position), None) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            return Err(CursorError::Malformed);
        };
        if !is_digest(store) || !is_digest(query) {
            return Err(CursorError::Malformed);
        }
        let parsed: u64 = position.parse().map_err(|_| CursorError::Malformed)?;
        if position != parsed.to_string() {
            return Err(CursorError::Malformed);
        }
        if store != self.store {
            return Err(CursorError::DifferentStore);
        }
        if query != self.query {
            return Err(CursorError::DifferentQuery);
        }
        if parsed > high_water {
            return Err(CursorError::BeyondHead);
        }
        Ok(parsed)
    }
}

fn is_digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matching_scope_reads_the_same_position_after_restart() {
        let original = CursorScope::new(b"sample-store", b"feed-mind");
        let restarted = CursorScope::new(b"sample-store", b"feed-mind");
        for position in [0, 41, u64::MAX] {
            assert_eq!(
                restarted.decode(&original.encode(position), position),
                Ok(position)
            );
        }
    }

    #[test]
    fn a_cursor_refuses_another_store_or_query() {
        let original = CursorScope::new(b"sample-store", b"feed-mind");
        let token = original.encode(13);
        assert_eq!(
            CursorScope::new(b"restored-store", b"feed-mind").decode(&token, 13),
            Err(CursorError::DifferentStore)
        );
        assert_eq!(
            CursorScope::new(b"sample-store", b"feed-world").decode(&token, 13),
            Err(CursorError::DifferentQuery)
        );
    }

    #[test]
    fn malformed_versions_segments_and_positions_are_refused() {
        let scope = CursorScope::new(b"sample-store", b"feed-mind");
        let token = scope.encode(1);
        let (prefix, _) = token.rsplit_once('.').unwrap();
        for invalid in [
            token.replacen("v1", "v2", 1),
            format!("{token}.extra"),
            format!("{prefix}.+1"),
            format!("{prefix}.01"),
            "v1.short.short.1".to_owned(),
        ] {
            assert_eq!(scope.decode(&invalid, 13), Err(CursorError::Malformed));
        }
    }

    #[test]
    fn a_position_ahead_of_the_committed_store_is_refused() {
        let scope = CursorScope::new(b"sample-store", b"feed-mind");
        assert_eq!(
            scope.decode(&scope.encode(2), 1),
            Err(CursorError::BeyondHead)
        );
    }
}
