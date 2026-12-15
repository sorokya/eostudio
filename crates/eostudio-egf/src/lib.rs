//! Hardened, read-only PE resource reader for Endless Online EGF graphics
//! libraries, a minimal PE writer, a DIB codec ([`bitmap`]) and a PNG store ([`png`]).
//! wasm-clean.
//!
//! The PE code lives in [`pe`]; its public items are re-exported here so
//! existing users of [`inspect`] and its types keep working.

pub mod bitmap;
pub mod pe;
pub mod png;

pub use pe::*;
