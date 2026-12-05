//! The Leash front end.
//!
//! - [`tokens`]: the design language as values: palette, identities, marks, grades, sizes.
//! - [`host`]: the Nocturne host: one scene kept alive, an injected clock, the view's size.
//! - [`store`]: the reactive store, what the front end knows and what changed.
//! - [`bind`]: the binding engine, between the store and a scene document.
//! - [`format`]: the formatters a binding map names, screen by screen.
//! - [`runtime`]: a screen running: host, engine and store joined, a frame at a time.
//! - [`live`]: the Live API store driver with cursor ownership and reconnect.
//! - [`linear`]: the accessible, motion-independent linear text form of a screen.
//! - [`terminal`]: the interactive shell: the screens on the operator's own terminal.

pub mod bind;
pub mod format;
pub mod host;
pub mod linear;
pub mod live;
pub mod runtime;
pub mod store;
pub mod terminal;
pub mod tokens;

mod navigator;
mod strata;
