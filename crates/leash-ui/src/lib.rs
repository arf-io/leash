//! The Leash front end.
//!
//! - [`tokens`]: the design language as values: palette, identities, marks, grades, sizes.
//! - [`host`]: the Nocturne host: one scene kept alive, an injected clock, the view's size.
//! - [`store`]: the reactive store, what the front end knows and what changed.
//! - [`bind`]: the binding engine, between the store and a scene document.

pub mod bind;
pub mod host;
pub mod store;
pub mod tokens;
