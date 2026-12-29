//! GUI format model, reader, writer, evaluation and checks (docs/gui/format.md).

pub mod builtin;
pub mod checks;
pub mod edit;
pub mod eval;
pub mod model;
pub mod parse;
pub mod project;
pub mod template;
pub mod write;

pub use builtin::{builtin, builtin_result};
pub use checks::{check, Finding};
pub use edit::{apply_edit, EditError, ElementField, GuiEdit, GuiFileKind, RenameKind};
pub use eval::*;
pub use model::*;
pub use project::{GuiProject, GUI_DIR};
pub use parse::GuiError;

#[cfg(test)]
mod tests;
