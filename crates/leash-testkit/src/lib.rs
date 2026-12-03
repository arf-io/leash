//! Test support for Leash.
//!
//! - [`cells`]: a rendered frame as a grid of cells, the two text forms it is stored in, and
//!   the cell-for-cell comparison every golden-frame test rests on.
//! - [`golden`]: the golden-frame harness. A golden is one accepted frame of one screen for
//!   one sample-world state, size, scene time and motion setting.
//! - [`picture`]: a frame as a picture, for people. Tests never compare pictures.
//!
//! Nothing here renders. A frame comes from whoever holds a scene (`leash-ui`, or a reference
//! dump written by the Nocturne scene runner), and this crate only reads, writes and compares.

pub mod cells;
pub mod golden;
pub mod picture;
