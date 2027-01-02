//! Gives the ships of the competitors a better choice of the town they trade with.
//!
//! * [`rules`] rates a town, without access to the game's memory.
//! * `ffi` reads the game state and replaces the choice of the game.
//!
//! The README describes the original behaviour and the patch.

pub(crate) mod ffi;
pub mod rules;
