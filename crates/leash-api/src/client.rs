use std::io::{self, BufReader};
use std::num::NonZeroUsize;
use std::os::unix::net::UnixStream;
use std::path::Path;

use crate::framing::{read, write};
use crate::{ClientMessage, FrameError, ServerMessage};

const MAX_REPLY_BYTES: NonZeroUsize = NonZeroUsize::new(16 * 1024 * 1024).unwrap();

/// A blocking Live API connection over a local Unix socket.
pub struct LocalClient {
    socket: BufReader<UnixStream>,
}

impl LocalClient {
    pub fn connect(path: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self {
            socket: BufReader::new(UnixStream::connect(path)?),
        })
    }

    pub fn send(&mut self, message: &ClientMessage) -> Result<(), FrameError> {
        write(self.socket.get_mut(), message)
    }

    /// The connection itself, for a caller that must poll readiness before a blocking
    /// read: an interactive front end peeks here and only then lets the session receive.
    pub fn stream(&self) -> &UnixStream {
        self.socket.get_ref()
    }

    /// Read one reply, up to 16 MiB including its newline. EOF returns `None`.
    /// A framing error ends the message stream.
    pub fn receive(&mut self) -> Result<Option<ServerMessage>, FrameError> {
        read(&mut self.socket, MAX_REPLY_BYTES)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use leash_model::Timestamp;

    use super::*;
    use crate::{read_request, write_reply, SubscriptionId};

    #[test]
    fn exchanges_typed_messages_over_a_unix_stream() {
        let (client, peer) = UnixStream::pair().unwrap();
        for stream in [&client, &peer] {
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
        }
        let mut client = LocalClient {
            socket: BufReader::new(client),
        };
        let mut peer = BufReader::new(peer);
        let request = ClientMessage::Unsubscribe {
            subscription_id: SubscriptionId(3),
        };
        client.send(&request).unwrap();
        assert_eq!(
            read_request(&mut peer, NonZeroUsize::new(512).unwrap()).unwrap(),
            Some(request)
        );

        let reply = ServerMessage::Clock {
            now: Timestamp::from_unix_micros(1).unwrap(),
        };
        write_reply(peer.get_mut(), &reply).unwrap();
        drop(peer);
        assert_eq!(client.receive().unwrap(), Some(reply));
        assert_eq!(client.receive().unwrap(), None);
    }
}
