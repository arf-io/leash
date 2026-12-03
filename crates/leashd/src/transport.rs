use std::io::{self, BufReader};
use std::net::Shutdown;
use std::num::NonZeroUsize;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

use leash_api::{read_request, write_reply, ClientMessage, FrameError, ServerMessage};
use leash_model::Timestamp;

use crate::{Connection, ViewSource};

enum Event {
    Request(ClientMessage),
    Wake,
    Closed,
    FrameFailed(FrameError),
}

#[derive(Clone)]
pub struct Wake {
    pending: Arc<AtomicBool>,
    sender: SyncSender<Event>,
}

impl Wake {
    /// Signal that the connection should look for committed changes.
    /// A full queue already has an event that will wake the connection.
    pub fn notify(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            let _ = self.sender.try_send(Event::Wake);
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error(transparent)]
    Frame(#[from] FrameError),
    #[error("could not serve the Live API connection")]
    Io(#[from] io::Error),
}

/// Serve one authenticated local socket. Register the source's wake-up hint
/// before reading requests. The returned registration is kept until shutdown.
pub fn serve_peer<S, Registration>(
    stream: UnixStream,
    mut connection: Connection<S>,
    frame_limit: NonZeroUsize,
    register: impl FnOnce(Wake) -> io::Result<Registration>,
    now: impl Fn() -> Timestamp,
) -> Result<(), ServeError>
where
    S: ViewSource,
{
    let reader = BufReader::new(stream.try_clone()?);
    let pending = Arc::new(AtomicBool::new(false));
    let (sender, receiver) = mpsc::sync_channel(32);
    let _registration = register(Wake {
        pending: pending.clone(),
        sender: sender.clone(),
    })?;

    std::thread::scope(|threads| {
        threads.spawn(move || read_events(reader, frame_limit, sender));
        let mut stream = CloseOnDrop(stream);
        serve_events(&mut stream.0, &mut connection, &pending, receiver, now)
    })
}

struct CloseOnDrop(UnixStream);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

fn read_events(mut reader: BufReader<UnixStream>, limit: NonZeroUsize, sender: SyncSender<Event>) {
    loop {
        let event = match read_request(&mut reader, limit) {
            Ok(Some(request)) => Event::Request(request),
            Ok(None) => {
                let _ = sender.send(Event::Closed);
                return;
            }
            Err(error) => {
                let _ = sender.send(Event::FrameFailed(error));
                return;
            }
        };
        if sender.send(event).is_err() {
            return;
        }
    }
}

fn serve_events(
    stream: &mut UnixStream,
    connection: &mut Connection<impl ViewSource>,
    pending: &AtomicBool,
    receiver: Receiver<Event>,
    now: impl Fn() -> Timestamp,
) -> Result<(), ServeError> {
    let mut heartbeat = None;
    let mut replay_pending = false;
    loop {
        let interval = connection.clock_interval();
        if heartbeat.map(|(previous, _)| previous) != interval {
            heartbeat = interval.map(|interval| (interval, Instant::now() + interval));
        }
        if let Some((interval, deadline)) = heartbeat {
            if Instant::now() >= deadline {
                write_reply(stream, &ServerMessage::Clock { now: now() })?;
                heartbeat = Some((interval, Instant::now() + interval));
            }
        }
        let woke = pending.swap(false, Ordering::AcqRel);
        if replay_pending || woke {
            replay_pending = connection.drain_page(now(), |message| {
                write_reply(stream, &message).map_err(io::Error::other)
            })?;
        }
        let event = if replay_pending {
            match receiver.try_recv() {
                Ok(event) => event,
                Err(TryRecvError::Empty) => continue,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        } else {
            match heartbeat {
                Some((_, deadline)) => match receiver
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                {
                    Ok(event) => event,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => return Ok(()),
                },
                None => match receiver.recv() {
                    Ok(event) => event,
                    Err(_) => return Ok(()),
                },
            }
        };
        match event {
            Event::Request(request) => {
                if let Some(reply) = connection.request(request, now()) {
                    write_reply(stream, &reply)?;
                    replay_pending |= matches!(
                        reply,
                        ServerMessage::Snapshot { .. } | ServerMessage::Subscribed { .. }
                    );
                }
            }
            Event::Wake => {}
            Event::Closed => return Ok(()),
            Event::FrameFailed(error) => return Err(error.into()),
        }
    }
}
