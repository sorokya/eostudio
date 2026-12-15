//! The bevel application (DESIGN.md §3.1).

mod app;
mod art;
mod dialogs;
mod documents;
mod editor;
mod msg;
mod settings;
mod shell;
#[cfg(test)]
mod tests;

fn main() -> Result<(), bevel::Error> {
    bevel::run::<app::App>()
}
