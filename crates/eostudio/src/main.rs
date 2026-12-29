//! The bevel application (DESIGN.md §3.1).

mod app;
mod app_colors;
mod appearance;
mod art;
mod bitmap_source;
mod client_drawing;
mod client_drawing_export;
mod client_view;
mod compare_doc;
mod dialogs;
mod display;
mod documents;
mod editor;
mod external_open;
mod fonts;
mod formula_doc;
mod gfx_doc;
mod gfx_paint_doc;
mod gfx_preview;
mod gfx_sheet_doc;
mod git_diff_doc;
mod gui_doc;
mod gui_export_dialog;
mod help_doc;
mod import_report;
mod iso_stage;
mod list_style;
mod loss_doc;
mod map_doc;
mod map_edit;
mod msg;
mod outfit;
mod preview_view;
mod quest_doc;
mod recovery;
mod sample_place;
mod schema_doc;
mod settings;
mod shell;
mod strings_doc;
#[cfg(test)]
mod tests;
mod text_undo;
mod tooltips;
mod watch;

fn main() -> Result<(), bevel::Error> {
    let mut args = std::env::args().skip(1);
    if let Some(arg) = args.next()
        && matches!(arg.as_str(), "-V" | "--version")
    {
        println!(
            "eostudio {} ({})",
            env!("CARGO_PKG_VERSION"),
            env!("CARGO_PKG_LICENSE")
        );
        return Ok(());
    }
    bevel::run::<app::App>()
}
