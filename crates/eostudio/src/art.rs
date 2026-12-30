//! Original 16×16 toolbar, menu and application art.
//!
//! The icon set lives in [`eostudio::icons`]; this module keeps the stable
//! image-list indices used by the menu bar and the `drop_arrow` helper, plus
//! the application icon sizes from `assets/eostudio-*.png` (generated with
//! `tools/app-icon.py`).

use bevel::{Image, ImageList};

pub use eostudio::icons::{self, Icon};

/// Indices into the shared image list ([`images`]) for menus and toolbars.
#[allow(dead_code)]
pub mod icon {
    use eostudio::icons::Icon;

    pub const NEW: usize = Icon::New.index();
    pub const OPEN: usize = Icon::Open.index();
    pub const SAVE: usize = Icon::Save.index();
    pub const SAVE_ALL: usize = Icon::SaveAll.index();
    pub const UNDO: usize = Icon::Undo.index();
    pub const REDO: usize = Icon::Redo.index();
    pub const CUT: usize = Icon::Cut.index();
    pub const COPY: usize = Icon::Copy.index();
    pub const PASTE: usize = Icon::Paste.index();
    pub const DELETE: usize = Icon::Delete.index();
    pub const FIND: usize = Icon::Find.index();
    pub const BUILD: usize = Icon::Build.index();
    pub const OPTIONS: usize = Icon::Options.index();
    pub const IMPORT: usize = Icon::Import.index();
    pub const EXPORT: usize = Icon::Export.index();
    pub const GIT_COMMIT: usize = Icon::GitCommit.index();
    pub const GIT_PULL: usize = Icon::GitPull.index();
    pub const GIT_PUSH: usize = Icon::GitPush.index();
    pub const GIT_FETCH: usize = Icon::GitFetch.index();
    pub const GIT_BRANCH: usize = Icon::GitBranch.index();
    pub const GIT_SWITCH: usize = Icon::GitSwitch.index();
    pub const GIT_HISTORY: usize = Icon::GitHistory.index();
    pub const GIT_INIT: usize = Icon::GitInit.index();
    pub const HELP: usize = Icon::Help.index();
    pub const ABOUT: usize = Icon::About.index();
    pub const BRUSH: usize = Icon::Brush.index();
    pub const ERASER: usize = Icon::Eraser.index();
    pub const FILL: usize = Icon::Fill.index();
    pub const EYEDROPPER: usize = Icon::EyeDropper.index();
    pub const SELECT: usize = Icon::Select.index();
    pub const BRUSH_SHAPE: usize = Icon::BrushShape.index();
    pub const GRID: usize = Icon::Grid.index();
    pub const SPECS: usize = Icon::Specs.index();
    pub const ANIMATE: usize = Icon::Animate.index();
    pub const OVERLAYS: usize = Icon::Overlays.index();
    pub const ZOOM_IN: usize = Icon::ZoomIn.index();
    pub const ZOOM_OUT: usize = Icon::ZoomOut.index();
    pub const ZOOM_ACTUAL: usize = Icon::ZoomActual.index();
    pub const BACK: usize = Icon::Back.index();
    pub const FORWARD: usize = Icon::Forward.index();
    pub const EYE: usize = Icon::Eye.index();
    pub const EYE_HIDDEN: usize = Icon::EyeHidden.index();
    pub const ERROR: usize = Icon::Error.index();
    pub const WARNING: usize = Icon::Warning.index();
    pub const INFO: usize = Icon::Info.index();
    pub const ITEMS: usize = Icon::Items.index();
    pub const NPCS: usize = Icon::Npcs.index();
    pub const SPELLS: usize = Icon::Spells.index();
    pub const CLASSES: usize = Icon::Classes.index();
    pub const SHOPS: usize = Icon::Shops.index();
    pub const INNS: usize = Icon::Inns.index();
    pub const SKILL_MASTERS: usize = Icon::SkillMasters.index();
    pub const DROPS: usize = Icon::Drops.index();
    pub const TALK: usize = Icon::Talk.index();
    pub const MAPS: usize = Icon::Maps.index();
    pub const WALKABILITY: usize = Icon::Walkability.index();
    pub const QUESTS: usize = Icon::Quests.index();
    pub const GRAPHICS: usize = Icon::Graphics.index();
    pub const STRINGS: usize = Icon::Strings.index();
    pub const HELP_PAGES: usize = Icon::HelpPages.index();
    pub const SCHEMAS: usize = Icon::Schemas.index();
    pub const INTERFACE: usize = Icon::Interface.index();
    pub const FORMULAS: usize = Icon::Formulas.index();
    pub const DEFAULT: usize = Icon::Default.index();
    pub const DROP_ARROW: usize = Icon::DropArrow.index();
    pub const ARENA: usize = Icon::Arena.index();
}

/// The shared image list for the toolbar, menus, trees and buttons. Every
/// icon in [`eostudio::icons::Icon::ALL`] is at its [`Icon::index`] slot.
pub fn images() -> ImageList {
    icons::image_list()
}

/// The classic down-pointing drop-button arrow.
pub fn drop_arrow() -> Image {
    icons::image(Icon::DropArrow)
}

const APP_ICON_16_PNG: &[u8] = include_bytes!("../assets/eostudio-16.png");
#[cfg(test)]
const APP_ICON_32_PNG: &[u8] = include_bytes!("../assets/eostudio-32.png");
const APP_ICON_64_PNG: &[u8] = include_bytes!("../assets/eostudio-64.png");
const APP_ICON_256_PNG: &[u8] = include_bytes!("../assets/eostudio-256.png");

fn app_icon_image(png: &[u8]) -> Image {
    Image::from_png(png).expect("the embedded application icon is a valid PNG")
}

/// The 16×16 application icon: the main window's caption cell and system-menu glyph.
pub fn app_icon_16() -> Image {
    app_icon_image(APP_ICON_16_PNG)
}

/// The 32×32 application icon: the website favicon (used by the website capture test).
#[cfg(test)]
pub fn app_icon_32() -> Image {
    app_icon_image(APP_ICON_32_PNG)
}

/// The 64×64 application icon: the Help > About picture and website banner icon.
pub fn app_icon_64() -> Image {
    app_icon_image(APP_ICON_64_PNG)
}

/// The 256×256 application icon: the Linux/Windows OS window icon for taskbars and
/// Alt+Tab. Windows' large (ICON_BIG) icons go up to 256 pixels, and Wayland's
/// xdg-toplevel-icon and X11's _NET_WM_ICON are given this one picture and scale it;
/// `assets/eostudio.ico` carries the smaller sizes for the Windows executable.
pub fn app_icon_256() -> Image {
    app_icon_image(APP_ICON_256_PNG)
}
