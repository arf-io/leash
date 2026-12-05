//! Local daemon transport.

mod agent;
mod connection;
mod cursor;
mod delta;
mod diff;
mod feed;
mod pack;
mod project;
mod replay;
#[cfg(unix)]
mod server;
#[cfg(unix)]
mod socket;
mod store_view;
#[cfg(unix)]
mod transport;
mod window;

pub use connection::{Connection, ViewAt, ViewSource};
pub use cursor::{CursorError, CursorScope};
pub use delta::{view_delta, ViewMismatch};
pub use project::project_view;
pub use replay::{ReplayError, Subscription};
#[cfg(unix)]
pub use server::{clock, serve_store, ServerError};
#[cfg(unix)]
pub use socket::LocalListener;
pub use store_view::{ProjectView, StoreViews};
#[cfg(unix)]
pub use transport::{serve_peer, ServeError, Wake};
