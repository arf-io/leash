//! The binding engine: the layer between the reactive store and a scene document.
//!
//! The design, its ten rules and what was measured of the SDK to arrive at them are in
//! `design/ARCHITECT-NOTES.md`, section 3.
//!
//! - [`path`]: the small language of a binding's `from`.
//! - [`rich`]: coloured lines, and the text and spans a text effect takes.

pub mod path;
pub mod rich;
