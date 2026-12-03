//! The Leash front end.
//!
//! - [`tokens`]: the design language as values: palette, identities, marks, grades, sizes.
//! - [`host`]: the Nocturne host: one scene kept alive, an injected clock, the view's size.
//! - [`store`]: the reactive store, what the front end knows and what changed.
//! - [`bind`]: the binding engine, between the store and a scene document.
//! - [`live`]: the Live API store driver with cursor ownership and reconnect.

pub mod bind;
pub mod host;
pub mod live;
pub mod store;
pub mod tokens;
