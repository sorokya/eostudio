//! GUI format model, reader, writer, evaluation and checks (docs/gui/format.md).

pub mod model;
pub mod parse;
pub mod write;

pub use model::*;
pub use parse::GuiError;

#[cfg(test)]
mod tests;
