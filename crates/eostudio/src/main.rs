//! The bevel application (DESIGN.md §3.1).

use bevel::{Application, Font, Theme, Ui};

const FONT: &[u8] = include_bytes!("../../../../bevel/assets/fonts/wine-ms-sans-serif.bvf");

struct App;

impl Application for App {
    type Message = ();

    fn init(ui: &mut Ui<()>) -> Self {
        ui.set_font(Font::from_bytes(FONT).expect("the bundled font is valid"));
        ui.set_theme(Theme::classic());
        ui.form().caption("EO Studio").size(800, 600);
        App
    }

    fn update(&mut self, _message: (), _ui: &mut Ui<()>) {}
}

fn main() -> Result<(), bevel::Error> {
    bevel::run::<App>()
}
