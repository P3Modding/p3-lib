//! Keeps older autosaves instead of overwriting the only one.
//!
//! * [`config`] reads the settings.
//! * [`history`] moves, copies and removes savegames, without access to the game's memory.
//! * `ffi` hooks the autosave of the game.
//!
//! The README describes the original behaviour and the patches.

pub mod config;
pub(crate) mod ffi;
pub mod history;
