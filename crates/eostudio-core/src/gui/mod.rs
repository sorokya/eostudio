//! GUI format model, reader, writer, evaluation and checks (docs/gui/format.md).

pub mod builtin;
pub mod checks;
pub mod edit;
pub mod eval;
pub mod model;
pub mod parse;
pub mod project;
pub mod run;
pub mod template;
pub mod write;

pub use builtin::{
    builtin, builtin_for_preset, builtin_result, builtin_result_for, builtin_sources,
    builtin_sources_for_preset,
};
pub use checks::{Finding, check, check_effects};
pub use edit::{EditError, ElementField, GuiEdit, GuiFileKind, RenameKind, apply_edit};
pub use eval::*;
pub use model::*;
pub use parse::GuiError;
pub use project::{GUI_DIR, GuiProject};

#[cfg(test)]
mod tests;
