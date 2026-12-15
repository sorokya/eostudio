//! Hardened, read-only PE resource reader for Endless Online EGF graphics
//! libraries, plus a minimal PE writer (and later BMP/PNG codecs).
//! wasm-clean.
//!
//! The PE code lives in [`pe`]; its public items are re-exported here so
//! existing users of [`inspect`] and its types keep working.

pub mod pe;

pub use pe::*;
