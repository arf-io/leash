//! Local daemon transport.

mod connection;
mod cursor;
mod delta;
mod replay;
#[cfg(unix)]
mod socket;
#[cfg(unix)]
mod transport;

pub use connection::{Connection, ViewAt, ViewSource};
pub use cursor::{CursorError, CursorScope};
pub use delta::{view_delta, ViewMismatch};
pub use replay::{ReplayError, Subscription};
#[cfg(unix)]
pub use socket::LocalListener;
#[cfg(unix)]
pub use transport::{serve_peer, ServeError, Wake};
