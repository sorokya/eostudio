//! Embedded font strikes for the fallback face and bevel's XP/Vista themes, with
//! the license texts the Help dialog shows.
//!
//! The free faces and their license texts come from `bevel-fonts`; the Wine fallback
//! stays in bevel's `assets/fonts/`. See `bevel/assets/fonts/README.md`.

use bevel::{Font, Ui};

use crate::msg::Msg;

pub const FALLBACK: &[u8] = include_bytes!("../../../../bevel/assets/fonts/wine-ms-sans-serif.bvf");
const XP_SANS: &[u8] = bevel_fonts::XP_SANS;
const VISTA_SANS: &[u8] = bevel_fonts::VISTA_SANS;
pub(crate) const UI_SANS: &[u8] = bevel_fonts::UI_SANS;
const CAPTION_SANS: &[u8] = bevel_fonts::CAPTION_SANS;
const ARIAL_METRIC: &[u8] = bevel_fonts::ARIAL_METRIC;

const LICENSE_WINE: &str = include_str!("../../../../bevel/assets/fonts/LICENSE-Wine-fonts.txt");
const LICENSE_APACHE: &str = bevel_fonts::LICENSE_APACHE_2_0_DROID_SANS;
const LICENSE_SELAWIK: &str = bevel_fonts::LICENSE_OFL_1_1_SELAWIK;
const LICENSE_FIRA: &str = bevel_fonts::LICENSE_OFL_1_1_FIRA_SANS;
const LICENSE_LIBERATION: &str = bevel_fonts::LICENSE_OFL_1_1_LIBERATION;

/// The theme font families and their strikes, in registration order.
pub fn register(ui: &mut Ui<Msg>) {
    for (family, bytes) in [
        ("bevel XP Sans", XP_SANS),
        ("bevel Vista UI Sans", VISTA_SANS),
        ("bevel UI Sans", UI_SANS),
        ("bevel Caption Sans", CAPTION_SANS),
        ("bevel Metric Sans", ARIAL_METRIC),
    ] {
        let font = Font::from_bytes(bytes).expect("the embedded theme font is valid");
        ui.set_theme_font(family, font);
    }
}

/// Heading and full license text for each embedded font.
pub const LICENSES: &[(&str, &str)] = &[
    (
        "MS Sans Serif (Wine sserife.fon) — GNU LGPL 2.1 or later; source offer: Wine fonts/ms_sans_serif.sfd and bevel tools/fontgen",
        LICENSE_WINE,
    ),
    (
        "bevel XP Sans (Droid Sans, modified) — Apache License 2.0",
        LICENSE_APACHE,
    ),
    (
        "bevel Vista UI Sans (Droid Sans, modified) — Apache License 2.0",
        LICENSE_APACHE,
    ),
    (
        "bevel UI Sans (Selawik, modified) — SIL Open Font License 1.1",
        LICENSE_SELAWIK,
    ),
    (
        "bevel Caption Sans (Fira Sans Bold, modified) — SIL Open Font License 1.1",
        LICENSE_FIRA,
    ),
    (
        "bevel Metric Sans (Liberation Sans, modified) — SIL Open Font License 1.1",
        LICENSE_LIBERATION,
    ),
];
