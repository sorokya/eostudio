//! The bevel application (DESIGN.md §3.1).

#![cfg_attr(
    all(windows, not(debug_assertions), not(test)),
    windows_subsystem = "windows"
)]

mod app;
mod app_colors;
mod appearance;
mod arena_doc;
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
mod shortcuts;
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
        print_version(&version_line());
        return Ok(());
    }
    bevel::run::<app::App>()
}

fn version_line() -> String {
    format!(
        "eostudio {} ({})",
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_LICENSE")
    )
}

fn print_version(line: &str) {
    #[cfg(all(windows, not(debug_assertions), not(test)))]
    {
        // Release GUI builds have no console of their own; attach to the parent terminal so
        // `eostudio --version` still prints where it was started.
        use std::io::Write;
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows_sys::Win32::System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
        };
        // SAFETY: AttachConsole only attaches this process to its parent's console, and the
        // handle from GetStdHandle is checked before it is wrapped; the file is never dropped
        // (ManuallyDrop), so standard output is not closed.
        unsafe {
            if AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
                let handle = GetStdHandle(STD_OUTPUT_HANDLE);
                if handle != INVALID_HANDLE_VALUE && !handle.is_null() {
                    let mut out =
                        std::mem::ManuallyDrop::new(std::fs::File::from_raw_handle(handle as _));
                    let _ = writeln!(out, "{line}");
                    let _ = out.flush();
                }
            }
        }
    }
    #[cfg(not(all(windows, not(debug_assertions), not(test))))]
    {
        println!("{line}");
    }
}
