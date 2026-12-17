//! The bevel application (DESIGN.md §3.1).

mod app;
mod art;
mod bitmap_source;
mod dialogs;
mod documents;
mod editor;
mod formula_doc;
mod gfx_doc;
mod gfx_preview;
mod git_diff_doc;
mod help_doc;
mod iso_stage;
mod loss_doc;
mod map_doc;
mod map_edit;
mod msg;
mod quest_doc;
mod schema_doc;
mod settings;
mod shell;
mod sim_doc;
mod sim_panel;
mod strings_doc;
#[cfg(test)]
mod tests;
mod tooltips;
mod watch;

fn main() -> Result<(), bevel::Error> {
    bevel::run::<app::App>()
}
