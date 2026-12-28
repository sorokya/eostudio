//! Graphics library names and sheet structure (M4.5 F4).
//!
//! The client has 26 EGF graphics libraries, named by `enum GfxLibrary`
//! (`eo-verity/client/game-0.3.29k/Fileprotection.h:21-56`). This module is
//! the single, wasm-clean description of those names and of how resource ids
//! in a library group into *sheets* (the unit shown in the project tree and
//! graphics document).
//!
//! Sheet formulas are from `docs/rendering/actors.md` and
//! `docs/rendering/effects.md`, derived from the 0.3.29K client:
//!
//! | Library | Sheet formula | Resources per sheet |
//! |---|---|---:|
//! | NPCs (`gfx021`) | `40*g + 61` (`Gfx_mapnpcs.cpp:68,243`) | 40 |
//! | Hair (`gfx009`/`gfx010`) | `40*style + 4*color + 61` (`Sys_players.cpp:544`) | 40 (10 colors x 4 frames) |
//! | Boots (`gfx011`/`gfx012`) | `40*g + 61` (`Sys_players.cpp:545`) | 40 |
//! | Armour (`gfx013`/`gfx014`) | `50*g + 51` (`Sys_players.cpp:546`) | 50 |
//! | Hats (`gfx015`/`gfx016`) | `10*g + 91` (`Sys_players.cpp:547`) | 10 |
//! | Weapons (`gfx017`/`gfx018`) | `100*g + 1` (`Sys_players.cpp:548`) | 100 |
//! | Shields (`gfx019`/`gfx020`) | `50*g + 51` (`Sys_players.cpp:549`) | 50 |
//! | Map items (`gfx023`) | ground `2*g + 99`, icon `2*g + 100` (`Gfx_mapitems.cpp:83,123`) | 2 |
//! | Effects (`gfx024`) | three layers at `3*g + 98` (`Gfx_mapeffects.cpp:60`; `Gfx_effect.cpp:72`) | 3 |
//! | Spell icons (`gfx025`) | icon `g + 100` (`Gfx_mapicons.cpp:60`) | 1 |
//!
//! Every formula has resource `101` for graphic value `1`, so a resource `r >=
//! 101` belongs to sheet `(r - 101) / stride + 1`. Resources below `101`
//! (for example the standalone resource `1` present in many client EGFs) are
//! not part of any sheet.
//!
//! Tiles (`gfx003`), objects (`gfx004`), masks (`gfx005`), walls (`gfx006`),
//! tops (`gfx007`), shadows (`gfx022`), the interface libraries and visual
//! documents are resource-based: each bitmap is one entry and is counted
//! individually.
//!
//! Character bodies (`gfx008`) are different again: resources 101–109 are
//! action sheets (`StandSheet` 101 through `KindSheet` 109) whose rows are
//! skins 0–11 (`docs/rendering/actors.md` §2.2, `Gfx_global_sprites.cpp:115-274`,
//! `Gfx_player.cpp:227-235`). The editor presents one entry per skin
//! (`12 skins`); a Resources toggle exposes the raw bitmaps for add, replace,
//! export and remove.

/// The shape a library's entries take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LibraryLayout {
    /// Each resource is its own entry (its id is the resource id).
    Resources,
    /// Each resource maps 1:1 to a graphic value `resource - offset`
    /// (`gfx025`: `g + 100`).
    OffsetResources { offset: u32 },
    /// Resources group into sheets of `stride` resources starting at 101.
    Sheets(SheetKind),
    /// `gfx008`: resources 101–109 are action sheets whose rows are the 12
    /// character-body skins (`docs/rendering/actors.md` §2.2). Entries are
    /// skins 0–11; raw bitmaps are available through the Resources view.
    CharacterBodies,
}

/// The per-sheet formula/kind, used to preview and render an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SheetKind {
    Npc,
    Hair,
    Boots,
    Armor,
    Hat,
    Weapon,
    Shield,
    MapItem,
    Effect,
}

impl SheetKind {
    /// Resources belonging to one sheet (`stride`).
    pub const fn stride(self) -> u32 {
        match self {
            Self::Npc => 40,
            Self::Hair => 40,
            Self::Boots => 40,
            Self::Armor => 50,
            Self::Hat => 10,
            Self::Weapon => 100,
            Self::Shield => 50,
            Self::MapItem => 2,
            Self::Effect => 3,
        }
    }

    /// The library number that owns this sheet kind (for previews).
    pub const fn gender(self, male: bool) -> bool {
        // Kept as a named helper so callers read clearly; hair/boots/etc. have
        // distinct male and female files.
        male
    }

    /// Parses a schema `paperdoll` attribute value (`armor`, `weapon`, ...).
    /// Only the five actor equipment layers draw a worn graphic.
    pub fn from_paperdoll_name(name: &str) -> Option<Self> {
        match name {
            "armor" => Some(Self::Armor),
            "weapon" => Some(Self::Weapon),
            "shield" => Some(Self::Shield),
            "hat" => Some(Self::Hat),
            "boots" => Some(Self::Boots),
            _ => None,
        }
    }

    /// The schema `paperdoll` attribute value for an actor equipment layer.
    pub fn paperdoll_name(self) -> Option<&'static str> {
        match self {
            Self::Armor => Some("armor"),
            Self::Weapon => Some("weapon"),
            Self::Shield => Some("shield"),
            Self::Hat => Some("hat"),
            Self::Boots => Some("boots"),
            _ => None,
        }
    }
}

/// One graphics library's static description.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibraryInfo {
    pub number: u32,
    pub default_name: &'static str,
    pub layout: LibraryLayout,
}

impl LibraryInfo {
    /// Whether this library's entries are sheets rather than resources.
    pub const fn is_sheet_based(&self) -> bool {
        matches!(self.layout, LibraryLayout::Sheets(_))
    }

    /// The sheet kind when sheet-based.
    pub const fn sheet_kind(&self) -> Option<SheetKind> {
        match self.layout {
            LibraryLayout::Sheets(kind) => Some(kind),
            _ => None,
        }
    }
}

/// Maximum number of character-body skins in `gfx008` (`docs/rendering/actors.md`
/// §2.2: 12 skins x 58 px stand-sheet rows in 0.3.29K).
pub const BODY_SKIN_COUNT: u32 = 12;

/// Height of one skin row in `gfx008`'s `StandSheet` (`docs/rendering/actors.md`
/// §2.2, `Gfx_global_sprites.cpp:115-132`).
pub const BODY_SKIN_HEIGHT: u32 = 58;

/// Number of skins actually present in a `StandSheet` bitmap:
/// `rows = height / 58` (`docs/rendering/actors.md` §2.2). Older client art
/// has 7 rows (406 px), 0.3.29K has 12 (696 px).
pub fn body_skin_count(stand_sheet_height: u32) -> u32 {
    if stand_sheet_height == 0 {
        return BODY_SKIN_COUNT;
    }
    (stand_sheet_height / BODY_SKIN_HEIGHT).clamp(1, BODY_SKIN_COUNT)
}

/// The raw action-sheet resources of `gfx008`: `StandSheet` 101 through
/// `FaceSheet` 108 and `KindSheet` 109 (`Gfxprotection.h:87-98`,
/// `Gfxprotection.cpp:923-938`; `docs/rendering/actors.md` §2.2).
pub const BODY_SHEETS: &[u32] = &[101, 102, 103, 104, 105, 106, 107, 108, 109];

/// The client clears the game view to near-black RGB(8, 8, 8) before drawing
/// the ground layer (`Gfx_game.cpp:82`, `TMainForm.cpp:1543`;
/// `docs/rendering/map.md` §5.1). Ground tiles and unkeyed interface
/// backgrounds stand on this colour.
pub const CLIENT_BACKGROUND: [u8; 3] = [8, 8, 8];

/// What the client draws behind one graphic when it is shown on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GraphicBackdrop {
    /// Transparent / checkerboard: black is the sprite colour key and shows
    /// whatever is behind it (other art, the map, or the editor checker).
    SeeThrough,
    /// Opaque near-black, [`CLIENT_BACKGROUND`]: the client's cleared view.
    NearBlack,
}

impl GraphicBackdrop {
    /// The opaque background RGB, or `None` when see-through.
    pub const fn rgb(self) -> Option<[u8; 3]> {
        match self {
            Self::SeeThrough => None,
            Self::NearBlack => Some(CLIENT_BACKGROUND),
        }
    }

    /// The background as RGBA, with alpha 0 when see-through and 255 when
    /// near-black.
    pub const fn rgba(self) -> [u8; 4] {
        match self {
            Self::SeeThrough => [0, 0, 0, 0],
            Self::NearBlack => [
                CLIENT_BACKGROUND[0],
                CLIENT_BACKGROUND[1],
                CLIENT_BACKGROUND[2],
                255,
            ],
        }
    }
}

/// Answers what stands behind one bitmap in `file`: the client's near-black
/// or see-through. `layer` is the map graphic layer showing the bitmap when
/// one is known; `None` means the standalone library/Paint view, where the
/// shared `gfx003` tile library is shown as ground.
pub fn graphic_backdrop(
    file: &str,
    resource: u32,
    layer: Option<&crate::schema::GraphicLayerDef>,
) -> GraphicBackdrop {
    graphic_backdrop_for_gfx(library_number(file).unwrap_or(0), resource, layer)
}

/// [`graphic_backdrop`] keyed by the EGF library number (`BitmapRef::gfx`).
pub fn graphic_backdrop_for_gfx(
    gfx: u32,
    resource: u32,
    layer: Option<&crate::schema::GraphicLayerDef>,
) -> GraphicBackdrop {
    if matches!(gfx, 1 | 2) {
        // Interface pictures: only the resources the client loads with a
        // colour key (or blends with black skipped) are see-through.
        return if interface_resource_keyed(gfx, resource) {
            GraphicBackdrop::SeeThrough
        } else {
            GraphicBackdrop::NearBlack
        };
    }
    if let Some(layer) = layer {
        if library_number(&layer.gfx) == Some(gfx) && layer.pass == crate::schema::DrawPass::Ground
        {
            // The client draws the ground pass first, straight onto its
            // cleared RGB(8,8,8) view (`TMainForm.cpp:1543,1562-1574`).
            return GraphicBackdrop::NearBlack;
        }
        return GraphicBackdrop::SeeThrough;
    }
    // `gfx003` is shared by the Ground and Top layers; with no layer known
    // (library document, Paint) show it as ground.
    if gfx == 3 {
        GraphicBackdrop::NearBlack
    } else {
        GraphicBackdrop::SeeThrough
    }
}

/// Whether one bitmap in an interface library is drawn see-through by the
/// client. The table comes from the client's per-resource load sites (the
/// interface files are not uniformly keyed):
///
/// `gfx001` (Menu Interface), keyed surfaces:
/// - 104 Form Sheet (`Gfx_menu.cpp:396-400`, loaded at `Gfxprotection.cpp:584`)
/// - 112 Label Sheet (`Gfx_menu.cpp:366-371`, `Gfxprotection.cpp:593`)
/// - 113/114/115 Main Menu/Wide/Small Buttons (`Gfx_menu.cpp:417-436`,
///   `Gfxprotection.cpp:594-596`)
/// - 122 Slot Icons (`Gfx_menu.cpp:469-474`, `Gfxprotection.cpp:600`)
/// - 124 Corner Button (`Gfx_menu.cpp:438-443`, `Gfxprotection.cpp:601`)
/// - 141-144 menu artwork, `random(4)+141` (`Gfxprotection.cpp:810-813`)
///   and 161-168 side artwork, `random(8)+161` (`Gfxprotection.cpp:824-829,
///   842-851,864-873,913-917`), both loaded keyed by `Gfx_menu.cpp:408-415`
/// - The menu backgrounds (130-136, `Gfxprotection.cpp:786,795-798`), panels,
///   sheets and buttons loaded by `LoadBackground`, `LoadLowerPanel`,
///   `LoadUpperPanel`, `LoadKeySheet`, `LoadCheckboxSheet`, `LoadSlotFrame`,
///   `LoadListBoxBackground`, `LoadMessageBoxBackground`,
///   `LoadProgressBar`, `LoadCreateCharacterBackground`, `LoadAnimationSheet`
///   (`Gfx_menu.cpp:354-480`) are unkeyed.
///
/// `gfx002` (Game Interface), keyed or black-skipped surfaces:
/// - 124 Tile Cursor (`Gfx_interface.cpp:994-998`)
/// - 132 Small Icons (`Gfx_interface.cpp:920-924`)
/// - 139 Corner Button (`Gfx_interface.cpp:953-957`)
/// - 140 Weapon Effects (`Gfx_interface.cpp:877-881`; blended with black
///   skipped)
/// - 141 Popup Menu (`Gfx_game.cpp:2940-2944`)
/// - 155 HUD Icons (`Gfx_interface.cpp:1050-1054`)
/// - 158 HUD Sheet (`Gfx_interface.cpp:927-931`)
/// - 168 List Icons (`Gfx_interface.cpp:946-950`)
/// - 170 Element Icons (`Gfx_interface.cpp:1039-1042`)
/// - 171 Popup Icons (`Gfx_interface.cpp:1044-1048`)
/// - 173 Resource Bitmap edit surface (`Gfx_edits.cpp:92-106`)
/// - 174 Crafter Window (`Gfx_crafter.cpp:94-111`)
/// - 138 Emote Sheet (`Gfx_interface.cpp:871-874`; drawn through
///   `BlitClippedAlpha`, whose blend skips black, `Gfx_alpha.cpp:2904`,
///   `Sys_player.cpp:281-292`)
/// - 145 Minimap Tiles (`Gfx_interface.cpp:970-973`; drawn through
///   `BlitClippedAlpha`/`BlitClippedHalfBlend`, which skip black,
///   `Gfx_interface.cpp:2771-3348`, `Gfx_alpha.cpp:2904,3174`)
/// - 146 Status Icons (`Gfx_interface.cpp:934-937`; drawn through `AlphaBlt`,
///   `TMainForm.cpp:2397-2439`, `Gfx_alpha.cpp:2904`)
/// - The window backgrounds (149-154, 156,157,159-161,164-167,169), panel
///   backgrounds 128,134,136,142,144,147,148,162,163, HUD 101, clock 120,
///   tooltip 126, chat input 130/tabs 135/mode icons 131, small/inventory
///   buttons 122/123, scroll icons 129, control sheet 127, map loading box
///   137, group icons 143, spare/book/captcha/visual-doc surfaces 172,176,177
///   are loaded unkeyed (`Gfx_interface.cpp:892-1036`,
///   `Gfx_game.cpp:2947-2994`) and stay on black. Resource 127 (Control
///   Sheet) is alpha-blended in some places but also blitted opaque, so it is
///   left unkeyed.
fn interface_resource_keyed(gfx: u32, resource: u32) -> bool {
    match gfx {
        1 => matches!(
            resource,
            104 | 112..=115 | 122 | 124 | 141..=144 | 161..=168
        ),
        2 => matches!(
            resource,
            124 | 132 | 138..=141 | 145 | 146 | 155 | 158 | 168 | 170 | 171 | 173 | 174
        ),
        _ => false,
    }
}

/// Whether pure black in this one resource is a transparent colour key.
/// Interface art is mostly unkeyed paint; every other library keys black.
pub fn resource_uses_black_key(file: &str, resource: u32) -> bool {
    resource_uses_black_key_for_gfx(library_number(file).unwrap_or(0), resource)
}

/// [`resource_uses_black_key`] keyed by the EGF library number.
pub fn resource_uses_black_key_for_gfx(gfx: u32, resource: u32) -> bool {
    match gfx {
        1 | 2 => interface_resource_keyed(gfx, resource),
        _ => true,
    }
}

/// Whether `file`'s bitmaps use pure black as a transparent colour key.
///
/// Every graphics library does except `gfx001` (Menu Interface) and `gfx002`
/// (Game Interface), whose interface art mostly uses black as paint
/// (`docs/rendering/actors.md` §0.1); standalone previews of those files draw
/// them unkeyed on an opaque black background.
pub fn uses_black_color_key(file: &str) -> bool {
    !matches!(library_number(file), Some(1 | 2))
}

/// Whether `file` is one of the interface libraries drawn unkeyed on black.
pub fn is_interface_library(file: &str) -> bool {
    matches!(library_number(file), Some(1 | 2))
}

/// The count unit shown for a library in the project tree:
/// `sheets` for sheet libraries, `skins` for `gfx008`, `resources` otherwise.
pub fn count_unit(file: &str) -> &'static str {
    match library_info(file).map(|info| info.layout) {
        Some(LibraryLayout::Sheets(_)) => "sheets",
        Some(LibraryLayout::CharacterBodies) => "skins",
        _ => "resources",
    }
}

/// The client's `GfxLibrary` names (`Fileprotection.h:21-53`). The enum's
/// alias values (`First`, `FirstPaperdoll`, `LastPaperdoll`, `LastChecked`)
/// are not separate libraries.
const LIBRARIES: &[(u32, &str, LibraryLayout)] = &[
    (1, "Menu Interface", LibraryLayout::Resources),
    (2, "Game Interface", LibraryLayout::Resources),
    (3, "Map Tiles", LibraryLayout::Resources),
    (4, "Map Objects", LibraryLayout::Resources),
    (5, "Map Masks", LibraryLayout::Resources),
    (6, "Map Walls", LibraryLayout::Resources),
    (7, "Map Tops", LibraryLayout::Resources),
    (8, "Character Bodies", LibraryLayout::CharacterBodies),
    (9, "Male Hair", LibraryLayout::Sheets(SheetKind::Hair)),
    (10, "Female Hair", LibraryLayout::Sheets(SheetKind::Hair)),
    (11, "Male Boots", LibraryLayout::Sheets(SheetKind::Boots)),
    (12, "Female Boots", LibraryLayout::Sheets(SheetKind::Boots)),
    (13, "Male Armor", LibraryLayout::Sheets(SheetKind::Armor)),
    (14, "Female Armor", LibraryLayout::Sheets(SheetKind::Armor)),
    (15, "Male Hats", LibraryLayout::Sheets(SheetKind::Hat)),
    (16, "Female Hats", LibraryLayout::Sheets(SheetKind::Hat)),
    (17, "Male Weapons", LibraryLayout::Sheets(SheetKind::Weapon)),
    (
        18,
        "Female Weapons",
        LibraryLayout::Sheets(SheetKind::Weapon),
    ),
    (19, "Male Shields", LibraryLayout::Sheets(SheetKind::Shield)),
    (
        20,
        "Female Shields",
        LibraryLayout::Sheets(SheetKind::Shield),
    ),
    (21, "NPCs", LibraryLayout::Sheets(SheetKind::Npc)),
    (22, "Shadows", LibraryLayout::Resources),
    (23, "Map Items", LibraryLayout::Sheets(SheetKind::MapItem)),
    (24, "Effects", LibraryLayout::Sheets(SheetKind::Effect)),
    (
        25,
        "Spell Icons",
        LibraryLayout::OffsetResources { offset: 100 },
    ),
    (26, "Visual Documents", LibraryLayout::Resources),
];

/// Parses the library number from a gfx file stem (`gfx015` -> 15).
pub fn library_number(file: &str) -> Option<u32> {
    let digits = file.strip_prefix("gfx")?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u32>().ok()
}

/// The static description of a library, if its number is one of the client's
/// named libraries.
pub fn library_info(file: &str) -> Option<LibraryInfo> {
    let number = library_number(file)?;
    let (number, default_name, layout) = LIBRARIES
        .iter()
        .find(|(candidate, _, _)| *candidate == number)?;
    Some(LibraryInfo {
        number: *number,
        default_name,
        layout: *layout,
    })
}

/// The client enum default name for a gfx file, or `None` for an unknown file.
pub fn default_library_name(file: &str) -> Option<&'static str> {
    library_info(file).map(|info| info.default_name)
}

/// The name shown for a library when the project has not renamed it.
/// Unknown gfx files fall back to their stem.
pub fn library_name_or_file(file: &str) -> &str {
    match default_library_name(file) {
        Some(name) => name,
        None => file,
    }
}

/// One entry in a graphics library: a sheet (for sheet libraries) or a
/// resource (for resource libraries).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxEntry {
    /// Graphic value for sheet libraries / `gfx025`, or the resource id for
    /// plain resource libraries.
    pub id: u32,
    /// The resource ids present in the store for this entry, ascending.
    pub resources: Vec<u32>,
}

impl GfxEntry {
    /// The primary resource used for a grid thumbnail, when one is known.
    pub fn primary_resource(&self, file: &str) -> Option<u32> {
        let layout = library_info(file).map(|info| info.layout);
        match layout {
            Some(LibraryLayout::Sheets(SheetKind::MapItem)) => {
                // Prefer the inventory icon (ground + 1); fall back to ground.
                let ground = self.id.checked_mul(2)?.checked_add(99)?;
                let icon = ground.checked_add(1)?;
                if self.resources.contains(&icon) {
                    Some(icon)
                } else if self.resources.contains(&ground) {
                    Some(ground)
                } else {
                    self.resources.first().copied()
                }
            }
            Some(LibraryLayout::Sheets(SheetKind::Effect)) => {
                // First enabled layer present in the store (the client only
                // loads enabled layers; `Gfx_effect.cpp:79-105`).
                let base = crate::gfx_ids::spell_effect_first_frame(i64::from(self.id))?;
                let effect_id = self.id.checked_sub(1)?;
                let flags = eostudio_effect_flags(effect_id);
                // Only mapper-enabled layers are loaded by the client
                // (`Gfx_effect.cpp:79-105`); pick the first present one.
                for (offset, enabled) in [(0u32, flags.0), (1, flags.1), (2, flags.2)] {
                    if !enabled {
                        continue;
                    }
                    let resource = base.checked_add(offset)?;
                    if self.resources.contains(&resource) {
                        return Some(resource);
                    }
                }
                self.resources.first().copied()
            }
            Some(LibraryLayout::CharacterBodies) => self
                .resources
                .first()
                .copied()
                .or(Some(crate::gfx_lib::BODY_SHEETS[0])),
            _ => self.resources.first().copied(),
        }
    }
}

/// Minimal effect-layer flags (base/blend/solid) duplicated here so the core
/// crate stays independent of the renderer. Mirrors `Sys_magicmap.cpp:10-111`
/// as recorded in `docs/rendering/effects.md` §3.2 for the enabled layers.
fn eostudio_effect_flags(effect_id: u32) -> (bool, bool, bool) {
    // (base, blend, solid)
    const FLAGS: [(bool, bool, bool); 34] = [
        (true, true, true),   // 0 None
        (false, false, true), // 1 Hearts
        (false, true, true),  // 2 WarpDepart
        (false, false, true), // 3 WarpArrive
        (false, false, true), // 4 Confetti
        (false, true, true),  // 5 Sparkles
        (true, false, false), // 6 Pentagram
        (true, false, false), // 7 LargePentagram
        (true, false, false), // 8 WaterSplash
        (false, true, true),  // 9 Heal
        (false, false, true), // 10 SmallThunder
        (false, false, true), // 11 Twinkle
        (true, true, false),  // 12 UltimaBlast
        (true, true, false),  // 13 FireBall
        (false, true, true),  // 14 MagicShield
        (true, false, true),  // 15 RingFire
        (false, true, true),  // 16 IceBlast
        (false, false, true), // 17 EnergyBall
        (true, true, true),   // 18 Whirl
        (false, true, false), // 19 Aura
        (false, false, true), // 20 Boulders
        (true, true, false),  // 21 Heaven
        (true, true, false),  // 22 IceBall
        (true, true, false),  // 23 DarkBeam
        (false, false, true), // 24 Vanish
        (true, true, false),  // 25 DarkHand
        (true, true, false),  // 26 DarkSkull
        (false, false, true), // 27 FireBlast
        (false, false, true), // 28 Tentacles
        (true, false, true),  // 29 PowerWind
        (true, false, true),  // 30 MagicWhirl
        (true, true, false),  // 31 DarkBite
        (true, true, false),  // 32 Shell
        (true, true, false),  // 33 GreenFlame
    ];
    FLAGS
        .get(effect_id as usize)
        .copied()
        .unwrap_or((false, false, false))
}

/// Every resource that could belong to an entry (the full nominal block).
pub fn entry_resources(file: &str, id: u32) -> Vec<u32> {
    match library_info(file).map(|info| info.layout) {
        Some(LibraryLayout::Sheets(kind)) => {
            if id == 0 {
                return Vec::new();
            }
            let Some(base) = kind
                .stride()
                .checked_mul(id)
                .and_then(|value| value.checked_add(offset_for(kind)))
            else {
                return Vec::new();
            };
            if base < 101 {
                return Vec::new();
            }
            (0..kind.stride())
                .filter_map(|offset| base.checked_add(offset))
                .collect()
        }
        Some(LibraryLayout::OffsetResources { offset }) => match id.checked_add(offset) {
            Some(resource) => vec![resource],
            None => Vec::new(),
        },
        Some(LibraryLayout::CharacterBodies) => Vec::new(),
        Some(LibraryLayout::Resources) => vec![id],
        None => Vec::new(),
    }
}

const fn offset_for(kind: SheetKind) -> u32 {
    match kind {
        SheetKind::Npc => 61,
        SheetKind::Hair => 61,
        SheetKind::Boots => 61,
        SheetKind::Armor => 51,
        SheetKind::Hat => 91,
        SheetKind::Weapon => 1,
        SheetKind::Shield => 51,
        SheetKind::MapItem => 99,
        SheetKind::Effect => 98,
    }
}

/// The sheet/entry id a resource belongs to, or `None` when the library is
/// resource-based or the resource is outside any sheet block (`r < 101`).
pub fn entry_id_for_resource(file: &str, resource_id: u32) -> Option<u32> {
    match library_info(file)?.layout {
        LibraryLayout::Sheets(kind) => {
            if resource_id < 101 {
                return None;
            }
            Some((resource_id - 101) / kind.stride() + 1)
        }
        LibraryLayout::OffsetResources { offset } => resource_id.checked_sub(offset),
        LibraryLayout::CharacterBodies => None,
        LibraryLayout::Resources => Some(resource_id),
    }
}

/// Groups a library's stored resource ids into its entries (sheets or
/// resources), sorted by entry id.
///
/// For sheet libraries, resources below 101 are ignored and entries with no
/// stored bitmap are omitted. For resource libraries every stored resource is
/// one entry.
pub fn group_entries(file: &str, resource_ids: &[u32]) -> Vec<GfxEntry> {
    group_entries_with_body_skins(file, resource_ids, BODY_SKIN_COUNT)
}

/// Like [`group_entries`], but uses the actual `gfx008` `StandSheet` row count
/// (`body_skins`) for Character Bodies.
pub fn group_entries_with_body_skins(
    file: &str,
    resource_ids: &[u32],
    body_skins: u32,
) -> Vec<GfxEntry> {
    let layout = library_info(file).map(|info| info.layout);
    match layout {
        Some(LibraryLayout::Sheets(_)) => {
            let mut entries: std::collections::BTreeMap<u32, Vec<u32>> =
                std::collections::BTreeMap::new();
            for &resource in resource_ids {
                let Some(id) = entry_id_for_resource(file, resource) else {
                    continue;
                };
                if id == 0 {
                    continue;
                }
                entries.entry(id).or_default().push(resource);
            }
            entries
                .into_iter()
                .map(|(id, mut resources)| {
                    resources.sort_unstable();
                    resources.dedup();
                    GfxEntry { id, resources }
                })
                .collect()
        }
        Some(LibraryLayout::OffsetResources { offset }) => {
            let mut entries: std::collections::BTreeMap<u32, Vec<u32>> =
                std::collections::BTreeMap::new();
            for &resource in resource_ids {
                let Some(id) = resource.checked_sub(offset) else {
                    continue;
                };
                if id == 0 {
                    continue;
                }
                entries.entry(id).or_default().push(resource);
            }
            entries
                .into_iter()
                .map(|(id, resources)| GfxEntry { id, resources })
                .collect()
        }
        Some(LibraryLayout::CharacterBodies) => {
            if !resource_ids.iter().any(|id| BODY_SHEETS.contains(id)) {
                return Vec::new();
            }
            (0..body_skins.min(BODY_SKIN_COUNT))
                .map(|skin| GfxEntry {
                    id: skin,
                    resources: Vec::new(),
                })
                .collect()
        }
        _ => group_resources(resource_ids),
    }
}

/// Groups raw resource ids as one entry per bitmap (the Resources view of
/// `gfx008` and every resource-based library).
pub fn group_resources(resource_ids: &[u32]) -> Vec<GfxEntry> {
    let mut ids: Vec<u32> = resource_ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter()
        .map(|id| GfxEntry {
            id,
            resources: vec![id],
        })
        .collect()
}

/// A short label for one entry (`#12`).
pub fn entry_label(id: u32) -> String {
    format!("#{id}")
}

/// The default name for `number`, if it is a named library.
pub fn default_name_for_number(number: u32) -> Option<&'static str> {
    LIBRARIES
        .iter()
        .find(|(candidate, _, _)| *candidate == number)
        .map(|(_, name, _)| *name)
}

/// Maps a paperdoll library to its equipment slot, for previews and pickers.
pub fn paperdoll_slot(file: &str) -> Option<SheetKind> {
    match library_info(file)?.sheet_kind()? {
        kind @ (SheetKind::Hair
        | SheetKind::Boots
        | SheetKind::Armor
        | SheetKind::Hat
        | SheetKind::Weapon
        | SheetKind::Shield) => Some(kind),
        _ => None,
    }
}

/// Whether a paperdoll library is the male or female variant.
pub fn paperdoll_is_male(file: &str) -> bool {
    matches!(library_number(file), Some(9 | 11 | 13 | 15 | 17 | 19))
}

/// The gfx file for a paperdoll slot and gender.
pub fn paperdoll_file(kind: SheetKind, male: bool) -> Option<&'static str> {
    Some(match (kind, male) {
        (SheetKind::Hair, true) => "gfx009",
        (SheetKind::Hair, false) => "gfx010",
        (SheetKind::Boots, true) => "gfx011",
        (SheetKind::Boots, false) => "gfx012",
        (SheetKind::Armor, true) => "gfx013",
        (SheetKind::Armor, false) => "gfx014",
        (SheetKind::Hat, true) => "gfx015",
        (SheetKind::Hat, false) => "gfx016",
        (SheetKind::Weapon, true) => "gfx017",
        (SheetKind::Weapon, false) => "gfx018",
        (SheetKind::Shield, true) => "gfx019",
        (SheetKind::Shield, false) => "gfx020",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_names_follow_the_client_enum() {
        assert_eq!(default_library_name("gfx001"), Some("Menu Interface"));
        assert_eq!(default_library_name("gfx015"), Some("Male Hats"));
        assert_eq!(default_library_name("gfx021"), Some("NPCs"));
        assert_eq!(default_library_name("gfx008"), Some("Character Bodies"));
        assert_eq!(default_library_name("gfx025"), Some("Spell Icons"));
        assert_eq!(default_library_name("gfx025"), Some("Spell Icons"));
        assert_eq!(default_library_name("gfx026"), Some("Visual Documents"));
        assert_eq!(default_library_name("gfx999"), None);
        assert_eq!(library_number("gfx023"), Some(23));
        assert_eq!(library_number("gfx"), None);
        assert_eq!(library_name_or_file("gfx999"), "gfx999");
    }

    #[test]
    fn sheet_grouping_matches_the_store_formulas() {
        // NPC sheet 1 owns 101..140; sheet 3 owns 40*3+61 = 181..220.
        assert_eq!(entry_id_for_resource("gfx021", 101), Some(1));
        assert_eq!(entry_id_for_resource("gfx021", 140), Some(1));
        assert_eq!(entry_id_for_resource("gfx021", 141), Some(2));
        // Resources below the first sheet base (101) are not in any sheet.
        assert_eq!(entry_id_for_resource("gfx021", 61), None);
        // Resource 1 is not in any sheet.
        assert_eq!(entry_id_for_resource("gfx021", 1), None);
        // Hats stride 10; effects stride 3; items stride 2.
        assert_eq!(entry_id_for_resource("gfx015", 101), Some(1));
        assert_eq!(entry_id_for_resource("gfx015", 111), Some(2));
        assert_eq!(entry_id_for_resource("gfx024", 101), Some(1));
        assert_eq!(entry_id_for_resource("gfx024", 104), Some(2));
        assert_eq!(entry_id_for_resource("gfx023", 101), Some(1));
        assert_eq!(entry_id_for_resource("gfx023", 102), Some(1));
        assert_eq!(entry_id_for_resource("gfx023", 103), Some(2));
        // spells icons offset 100.
        assert_eq!(entry_id_for_resource("gfx025", 101), Some(1));
        assert_eq!(entry_id_for_resource("gfx025", 100), Some(0));
        // Resource libraries keep resource ids.
        assert_eq!(entry_id_for_resource("gfx003", 100), Some(100));
        assert_eq!(entry_resources("gfx021", 3)[0], 181);
        assert_eq!(entry_resources("gfx024", 1), vec![101, 102, 103]);
        assert_eq!(entry_resources("gfx023", 2), vec![103, 104]);
        assert_eq!(count_unit("gfx021"), "sheets");
        assert_eq!(count_unit("gfx008"), "skins");
        assert_eq!(count_unit("gfx003"), "resources");
    }

    #[test]
    fn character_bodies_split_into_twelve_skins_with_raw_view() {
        let raw = [1, 101, 102, 103, 104, 105, 106, 107, 108];
        let skins = group_entries("gfx008", &raw);
        assert_eq!(skins.len(), 12);
        for (index, entry) in skins.iter().enumerate() {
            assert_eq!(entry.id, index as u32);
            assert!(entry.resources.is_empty());
        }
        let resources = group_resources(&raw);
        assert_eq!(
            resources.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            raw
        );
        assert_eq!(resources[1].resources, vec![101]);
        assert_eq!(skins[0].primary_resource("gfx008"), Some(101));
        assert_eq!(resources[1].primary_resource("gfx008"), Some(101));
        assert_eq!(entry_id_for_resource("gfx008", 101), None);
        assert!(group_entries("gfx008", &[1]).is_empty());
        assert_eq!(body_skin_count(406), 7);
        assert_eq!(body_skin_count(696), 12);
        let seven = group_entries_with_body_skins("gfx008", &raw, body_skin_count(406));
        assert_eq!(seven.len(), 7);
        assert_eq!(seven.last().unwrap().id, 6);
    }

    #[test]
    fn r7_ground_tile_backdrop_is_the_client_near_black() {
        // `gfx003` is shared by the Ground and Top layers; with no layer known
        // (library, Paint) it is shown as ground on the client's RGB(8,8,8).
        assert_eq!(
            graphic_backdrop("gfx003", 101, None),
            GraphicBackdrop::NearBlack
        );
        assert_eq!(GraphicBackdrop::NearBlack.rgb(), Some([8, 8, 8]));
        assert_eq!(
            graphic_backdrop("gfx004", 101, None),
            GraphicBackdrop::SeeThrough
        );
    }

    #[test]
    fn r7_other_libraries_are_see_through_on_keyed_black() {
        for number in 1..=26u32 {
            let file = format!("gfx{number:03}");
            for resource in [
                1u32, 101, 104, 112, 124, 125, 127, 132, 138, 140, 145, 155, 158, 168, 170, 171,
                173, 174, 202,
            ] {
                let expected = match number {
                    1 => matches!(resource, 104 | 112..=115 | 122 | 124 | 141..=144 | 161..=168),
                    2 => matches!(
                        resource,
                        124 | 132 | 138..=141 | 145 | 146 | 155 | 158 | 168 | 170 | 171 | 173 | 174
                    ),
                    _ => true,
                };
                assert_eq!(
                    resource_uses_black_key(&file, resource),
                    expected,
                    "{file} #{resource} colour key"
                );
                let backdrop = graphic_backdrop(&file, resource, None);
                if matches!(number, 1 | 2) {
                    assert_eq!(
                        backdrop,
                        if expected {
                            GraphicBackdrop::SeeThrough
                        } else {
                            GraphicBackdrop::NearBlack
                        },
                        "{file} #{resource} backdrop"
                    );
                } else if number == 3 {
                    assert_eq!(
                        backdrop,
                        GraphicBackdrop::NearBlack,
                        "gfx003 is ground when no layer is known"
                    );
                } else {
                    assert_eq!(
                        backdrop,
                        GraphicBackdrop::SeeThrough,
                        "{file} #{resource} is see-through in the client"
                    );
                }
            }
        }
    }

    #[test]
    fn r7_interface_keyed_resources_follow_the_client_load_sites() {
        assert_eq!(
            graphic_backdrop("gfx002", 124, None),
            GraphicBackdrop::SeeThrough
        );
        assert_eq!(
            graphic_backdrop("gfx002", 125, None),
            GraphicBackdrop::NearBlack
        );
        assert_eq!(
            graphic_backdrop("gfx001", 104, None),
            GraphicBackdrop::SeeThrough
        );
        assert_eq!(
            graphic_backdrop("gfx001", 101, None),
            GraphicBackdrop::NearBlack
        );
        assert!(resource_uses_black_key("gfx002", 124));
        assert!(!resource_uses_black_key("gfx002", 125));
    }

    #[test]
    fn interface_libraries_draw_unkeyed_and_spell_icons_are_renamed() {
        assert!(!uses_black_color_key("gfx001"));
        assert!(!uses_black_color_key("gfx002"));
        assert!(uses_black_color_key("gfx003"));
        assert!(uses_black_color_key("gfx025"));
        assert!(is_interface_library("gfx001"));
        assert!(is_interface_library("gfx002"));
        assert!(!is_interface_library("gfx023"));
        assert_eq!(default_library_name("gfx025"), Some("Spell Icons"));
    }

    #[test]
    fn groups_entries_and_ignores_stray_resource_one() {
        let entries = group_entries("gfx021", &[1, 101, 102, 141, 142]);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, 1);
        assert_eq!(entries[0].resources, vec![101, 102]);
        assert_eq!(entries[1].id, 2);
        assert_eq!(entries[1].resources, vec![141, 142]);

        let resources = group_entries("gfx003", &[100, 101, 102]);
        assert_eq!(resources.len(), 3);
        assert_eq!(resources[0].id, 100);

        let icons = group_entries("gfx025", &[1, 101, 103]);
        assert_eq!(icons.len(), 2);
        assert_eq!(icons[0].id, 1);
        assert_eq!(icons[1].id, 3);
    }

    #[test]
    fn paperdoll_libraries_map_to_slots_and_genders() {
        assert_eq!(paperdoll_slot("gfx015"), Some(SheetKind::Hat));
        assert_eq!(paperdoll_slot("gfx016"), Some(SheetKind::Hat));
        assert_eq!(paperdoll_slot("gfx021"), None);
        assert!(paperdoll_is_male("gfx015"));
        assert!(!paperdoll_is_male("gfx016"));
        assert_eq!(paperdoll_file(SheetKind::Hat, true), Some("gfx015"));
        assert_eq!(paperdoll_file(SheetKind::Hat, false), Some("gfx016"));
    }
}
