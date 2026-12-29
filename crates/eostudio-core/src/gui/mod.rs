//! GUI format model, reader, writer, evaluation and checks (docs/gui/format.md).

pub mod builtin;
pub mod eval;
pub mod model;
pub mod parse;
pub mod template;
pub mod write;

pub use builtin::{builtin, builtin_result};
pub use eval::*;
pub use model::*;
pub use parse::GuiError;

#[cfg(test)]
mod tests;
