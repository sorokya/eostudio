//! Embedded font strikes for the fallback face and bevel's XP/Vista themes, with
//! the license texts the Help dialog shows.
//!
//! bevel ships no fonts. Which strike carries which license is documented in
//! `bevel/assets/fonts/README.md`.

use bevel::{Font, Ui};

use crate::msg::Msg;

pub const FALLBACK: &[u8] = include_bytes!("../../../../bevel/assets/fonts/wine-ms-sans-serif.bvf");
const XP_SANS: &[u8] = include_bytes!("../../../../bevel/assets/fonts/bevel-xp-sans.bvf");
const VISTA_SANS: &[u8] = include_bytes!("../../../../bevel/assets/fonts/bevel-vista-sans.bvf");
pub(crate) const UI_SANS: &[u8] =
    include_bytes!("../../../../bevel/assets/fonts/bevel-ui-sans.bvf");
const CAPTION_SANS: &[u8] = include_bytes!("../../../../bevel/assets/fonts/bevel-caption-sans.bvf");
const ARIAL_METRIC: &[u8] = include_bytes!("../../../../bevel/assets/fonts/bevel-arial-metric.bvf");

const LICENSE_WINE: &str = include_str!("../../../../bevel/assets/fonts/LICENSE-Wine-fonts.txt");
const LICENSE_APACHE: &str =
    include_str!("../../../../bevel/assets/fonts/LICENSE-Apache-2.0-DroidSans.txt");
const LICENSE_SELAWIK: &str =
    include_str!("../../../../bevel/assets/fonts/LICENSE-OFL-1.1-Selawik.txt");
const LICENSE_FIRA: &str =
    include_str!("../../../../bevel/assets/fonts/LICENSE-OFL-1.1-FiraSans.txt");
const LICENSE_LIBERATION: &str =
    include_str!("../../../../bevel/assets/fonts/LICENSE-OFL-1.1-Liberation.txt");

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
