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
mod iso_stage;
mod map_doc;
mod msg;
mod schema_doc;
mod settings;
mod shell;
mod sim_doc;
mod sim_panel;
#[cfg(test)]
mod tests;
mod tooltips;

fn main() -> Result<(), bevel::Error> {
    bevel::run::<app::App>()
}
