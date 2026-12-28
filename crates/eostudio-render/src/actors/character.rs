//! Player paperdoll/actor scene builder (`docs/rendering/actors.md` §2).
//!
//! The client composites each state into a 68x84 frame slot of a front sheet
//! (Down-facing pixels) or back sheet (Left-facing pixels) and then blits that
//! finished cell to the map with the black colour key, an optional horizontal
//! mirror and the finished cell's blend mode
//! (`K/Gfx_player.cpp:25-30,78-83,216-224`;
//! `K/Gfx_global_sprites.cpp:417-445,871-1134`;
//! `docs/rendering/actors.md` §2.2, §2.4). This module makes the same layer
//! calls as composition layers; the source composes them on the CPU into one
//! cached 68x84 cell bitmap, and the returned [`Sprite`] is that finished cell
//! at the final blit rectangle with mirror and blend.

use eostudio_core::gfx_lib::SheetKind;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{Role, Schema};

use crate::types::{BitmapRef, BitmapSource, Blend, ComposeLayer, IRect, Sprite};

use super::{CharacterAction, Direction, Gender};

/// Player frame slot width (`PLAYER_FRAME_WIDTH = 68`, `K/Gfx_player.h:25`;
/// `docs/rendering/actors.md` §2.2).
pub const PLAYER_FRAME_WIDTH: i32 = 68;
/// Player frame slot height (`docs/rendering/actors.md` §2.2).
pub const PLAYER_FRAME_HEIGHT: i32 = 84;

/// Equipment slot selected by the EIF item type (`K/Ctrl_paperdoll.cpp:103-231`;
/// `docs/rendering/actors.md` §0.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EquipSlot {
    Weapon,
    Shield,
    Armor,
    Hat,
    Boots,
}

impl EquipSlot {
    /// Maps a schema paperdoll library kind to the actor layer the renderer
    /// draws. Callers resolve the item type's `paperdoll` attribute first.
    pub fn from_sheet_kind(kind: SheetKind) -> Option<Self> {
        match kind {
            SheetKind::Weapon => Some(Self::Weapon),
            SheetKind::Shield => Some(Self::Shield),
            SheetKind::Armor => Some(Self::Armor),
            SheetKind::Hat => Some(Self::Hat),
            SheetKind::Boots => Some(Self::Boots),
            _ => None,
        }
    }
}

/// An item's equipment doll graphic: the raw EIF `spec_value` (EO Studio
/// `spec1`), not the record's gfx023 icon/ground graphic (`graphic_id`)
/// (`K/Itemvalues.cpp:157,181`; `S/Packets.cpp:8486,8564,8642,8668,8694`;
/// `docs/rendering/actors.md` §0.2).
///
/// The per-graphic state sets (`hair_over_hat`, `hair_hidden`, `back_shield`,
/// `IsRangedWeapon`) are derived from this raw value, not from the item id or
/// item type (`K/Sys_players.cpp:568-586`, `K/Sys_weaponmap.cpp:57-65`;
/// `docs/rendering/actors.md` §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DollGraphic {
    /// Raw doll graphic value (EIF `spec_value` / `spec1`).
    pub value: i64,
    /// Equipment slot from the item's type when built from a record.
    pub slot: Option<EquipSlot>,
}

impl DollGraphic {
    /// A doll graphic value without a known slot.
    pub const fn new(value: i64) -> Self {
        Self { value, slot: None }
    }

    /// A doll graphic with its equipment slot.
    pub const fn with_slot(value: i64, slot: EquipSlot) -> Self {
        Self {
            value,
            slot: Some(slot),
        }
    }

    /// Hats that draw hair after the hat: `7..=15` and `{32, 33, 48, 50}`
    /// (`K/Sys_players.cpp:568-572`; `docs/rendering/actors.md` §2.1).
    pub const fn hair_over_hat(self) -> bool {
        matches!(self.value, 7..=15 | 32 | 33 | 48 | 50)
    }

    /// Hats that hide both hair layers: `16..=21` and
    /// `{25,26,28,30,31,34,35,36,37,38,40,41,44,46,47}`
    /// (`K/Sys_players.cpp:573-581`; `docs/rendering/actors.md` §2.1).
    pub const fn hair_hidden(self) -> bool {
        matches!(
            self.value,
            16..=21 | 25 | 26 | 28 | 30 | 31 | 34 | 35 | 36 | 37 | 38 | 40 | 41 | 44 | 46 | 47
        )
    }

    /// Shields/back items worn on the back: `{10, 11, 14, 15, 16, 18, 19}`
    /// (`K/Sys_players.cpp:582-586`; `docs/rendering/actors.md` §2.1).
    pub const fn back_shield(self) -> bool {
        matches!(self.value, 10 | 11 | 14 | 15 | 16 | 18 | 19)
    }

    /// `IsRangedWeapon` weapon doll graphics: `{42, 43, 49, 50, 58, 73}`
    /// (`K/Sys_weaponmap.h:8-19`, `K/Sys_weaponmap.cpp:57-65`;
    /// `docs/rendering/actors.md` §0.2).
    pub const fn is_ranged_weapon(self) -> bool {
        matches!(self.value, 42 | 43 | 49 | 50 | 58 | 73)
    }
}

/// Reads an equipment item's doll graphic through the schema's item type
/// attributes. The caller passes the actor slot resolved from the type's
/// `paperdoll` attribute, and `doll_field` names the field holding the worn
/// graphic id (vanilla `spec1`). Returns `None` when the record lacks that
/// field or the schema does not name one.
pub fn doll_from_item(record: &Record, schema: &Schema, slot: EquipSlot) -> Option<DollGraphic> {
    let type_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::ItemType))?;
    let graphic_field = schema
        .field_enum_attr(type_field, record, "doll_field")?
        .as_str()?;
    let value = match record.get(graphic_field) {
        Some(Value::Int(value)) => *value,
        _ => return None,
    };
    Some(DollGraphic {
        value,
        slot: Some(slot),
    })
}

/// Character appearance fields (`K/Sys_player.h:159-181`,
/// `K/Sys_players.cpp:542-549`; `docs/rendering/actors.md` §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Appearance {
    pub gender: Gender,
    /// Skin row; the stand crop clamps values above 11 to 11.
    pub skin: i64,
    /// Hair style; `0` is bald/blond disabled by the resource range test.
    pub hair_style: i64,
    /// Hair colour (EIF `spec1` colour index).
    pub hair_color: i64,
}

impl Appearance {
    /// Default appearance for `gender`: skin 0, no hair style/colour.
    pub const fn new(gender: Gender) -> Self {
        Self {
            gender,
            skin: 0,
            hair_style: 0,
            hair_color: 0,
        }
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self::new(Gender::Female)
    }
}

/// Equipped item doll graphics by slot (`docs/rendering/actors.md` §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Equipment {
    pub armor: Option<DollGraphic>,
    pub boots: Option<DollGraphic>,
    pub hat: Option<DollGraphic>,
    pub weapon: Option<DollGraphic>,
    pub shield: Option<DollGraphic>,
}

impl Equipment {
    /// No equipment.
    pub const fn none() -> Self {
        Self {
            armor: None,
            boots: None,
            hat: None,
            weapon: None,
            shield: None,
        }
    }
}

/// The client composites front and back sheets; only the chosen side is
/// emitted for a given direction (`docs/rendering/actors.md` §2.2-2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SheetSide {
    Front,
    Back,
}

/// One client `DrawFrontLayer` / `DrawBackLayer` / `DrawFrontLayerFrom` call
/// into a sheet frame slot (`docs/rendering/actors.md` §2.3).
/// One layer of the client's character composition plan, in draw order.
///
/// The fields are the exact sheet call the client makes: source bitmap and
/// crop, destination offset inside the 68x84 composed cell, and the sheet's
/// pixel-key rule. Paint uses this plan to place the reference body relative
/// to the worn piece without keeping a second copy of the client's layer order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterLayer {
    pub gfx: u16,
    pub resource: u32,
    pub crop: Option<IRect>,
    pub offset: (i32, i32),
    pub pixel_keyed: bool,
}

impl CharacterLayer {
    /// The bitmap this layer copies from.
    pub const fn bitmap(&self) -> BitmapRef {
        BitmapRef::new(self.gfx, self.resource)
    }

    /// The cell composition call for this layer.
    pub const fn compose(&self) -> ComposeLayer {
        ComposeLayer::new(self.bitmap(), self.crop, self.offset, self.pixel_keyed)
    }

    /// Whether this is one of the character body's own `gfx008` layers.
    pub const fn is_body(&self) -> bool {
        self.gfx == 8
    }
}

/// Returns the client's layer plan for one composed character frame
/// (`K/Sys_players.cpp:542-673`; `docs/rendering/actors.md` §2.1-2.3).
///
/// The returned layers are in draw order from the back layer to the front;
/// each layer carries the exact 68x84 cell offset and crop the client uses.
pub fn character_layer_plan(
    appearance: Appearance,
    equipment: Equipment,
    direction: Direction,
    action: CharacterAction,
    frame: u8,
) -> Vec<CharacterLayer> {
    let weapon_ranged = equipment
        .weapon
        .is_some_and(|weapon| weapon.is_ranged_weapon());
    let destination = resolve_destination(direction, action, frame, 0, 0, weapon_ranged);
    let side = side_for(direction);
    build_layers(appearance, equipment, side, destination.slot)
        .into_iter()
        .map(|layer| CharacterLayer {
            gfx: layer.gfx,
            resource: layer.resource,
            crop: layer.crop,
            offset: layer.offset,
            pixel_keyed: layer.pixel_keyed,
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SheetLayer {
    pub(super) slot: u8,
    pub(super) gfx: u16,
    pub(super) resource: u32,
    pub(super) crop: Option<IRect>,
    pub(super) offset: (i32, i32),
    pub(super) pixel_keyed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Bases {
    hair: Option<u32>,
    boots: Option<u32>,
    armor: Option<u32>,
    hat: Option<u32>,
    weapon: Option<u32>,
    shield: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
struct Flags {
    hair_over_hat: bool,
    hair_hidden: bool,
    back_shield: bool,
    kind_skin: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Destination {
    pub(super) slot: u8,
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) mirror: bool,
}

/// Builds the sprites for one player character (`docs/rendering/actors.md`
/// §2).
///
/// `anchor` is the tile's top-left origin in view space (`docs/rendering/map.md`
/// §2.2). The player blit anchor is `(+32, -32)` from the ground tile origin:
/// `screen_x = 32*x - 32*y + scroll_x + 310`, `screen_y = 16*x + 16*y +
/// scroll_y + 102` (`K/Gfx_global_sprites.cpp:464-477`,
/// `K/TMainForm.cpp:1589-1594`, `docs/rendering/actors.md` §2.4).
///
/// `action` and `frame` are the state and step from
/// [`super::character_frame_for`] / [`crate::Clock`]. Direction drives the
/// sheet choice and mirror flag as in the normal client state machines
/// (directions are kept equal; `docs/rendering/actors.md` Open Question 7).
pub fn character_sprites(
    appearance: Appearance,
    equipment: Equipment,
    direction: Direction,
    action: CharacterAction,
    frame: u8,
    anchor: (i32, i32),
    source: &dyn BitmapSource,
) -> Vec<Sprite> {
    character_sprites_with_blend(
        appearance,
        equipment,
        direction,
        action,
        frame,
        anchor,
        source,
        Blend::Keyed,
    )
}

/// Builds the finished 68x84 character cell and blits it with `blend`.
///
/// The client blits the composed sheet cell with black as the source colour
/// key (`K/Gfx_global_sprites.cpp:1226-1300`); translucent/dying players use
/// [`Blend::Alpha`] (`K/Gfx_global_sprites.cpp:1260-1292,1304-1339`) and
/// effects/fades can use [`Blend::Half`]. Every mode skips pure black in the
/// finished cell, so black hat pixels cut through what is underneath.
#[allow(clippy::too_many_arguments)]
pub fn character_sprites_with_blend(
    appearance: Appearance,
    equipment: Equipment,
    direction: Direction,
    action: CharacterAction,
    frame: u8,
    anchor: (i32, i32),
    source: &dyn BitmapSource,
    blend: Blend,
) -> Vec<Sprite> {
    let screen_x = anchor.0.saturating_add(32);
    let screen_y = anchor.1.saturating_sub(32);
    let weapon_ranged = equipment
        .weapon
        .is_some_and(|weapon| weapon.is_ranged_weapon());
    let destination =
        resolve_destination(direction, action, frame, screen_x, screen_y, weapon_ranged);
    let side = side_for(direction);
    let layers = build_layers(appearance, equipment, side, destination.slot);
    let compose_layers: Vec<ComposeLayer> = layers
        .into_iter()
        .map(|layer| {
            ComposeLayer::new(
                BitmapRef::new(layer.gfx, layer.resource),
                layer.crop,
                layer.offset,
                layer.pixel_keyed,
            )
        })
        .collect();
    let Some(cell) = source.compose_cell(
        PLAYER_FRAME_WIDTH as u32,
        PLAYER_FRAME_HEIGHT as u32,
        &compose_layers,
    ) else {
        return Vec::new();
    };
    vec![Sprite {
        src: cell,
        src_rect: None,
        dst: (destination.left, destination.top),
        flip_x: destination.mirror,
        blend,
    }]
}

/// Internal observation point for the worked example in
/// `docs/rendering/actors.md` §6: returns the chosen sheet side, frame slot and
/// layer draw calls before the final blit converts them to view-space sprites.
#[cfg(test)]
pub(super) fn character_sheet_layers(
    appearance: &Appearance,
    equipment: &Equipment,
    direction: Direction,
    action: CharacterAction,
    frame: u8,
) -> (SheetSide, u8, Vec<SheetLayer>) {
    let weapon_ranged = equipment
        .weapon
        .is_some_and(|weapon| weapon.is_ranged_weapon());
    let destination = resolve_destination(direction, action, frame, 0, 0, weapon_ranged);
    let side = side_for(direction);
    let layers = build_layers(*appearance, *equipment, side, destination.slot);
    (side, destination.slot, layers)
}

fn side_for(direction: Direction) -> SheetSide {
    if direction.uses_front_sheet() {
        SheetSide::Front
    } else {
        SheetSide::Back
    }
}

pub(super) fn resolve_destination(
    direction: Direction,
    action: CharacterAction,
    frame: u8,
    screen_x: i32,
    screen_y: i32,
    weapon_ranged: bool,
) -> Destination {
    let mirror = direction.is_mirrored();
    let mut resolved = Destination {
        slot: 0,
        left: 0,
        top: 0,
        mirror,
    };
    match action {
        CharacterAction::Stand => {
            resolved.slot = 0;
            let (left, top) = stand_rect(direction, screen_x, screen_y);
            resolved.left = left;
            resolved.top = top;
        }
        CharacterAction::Walk => {
            let step = frame.min(3);
            resolved.slot = step + 1;
            let (left, top) = walk_rect(direction, i32::from(step), screen_x, screen_y);
            resolved.left = left;
            resolved.top = top;
        }
        CharacterAction::Attack => {
            if weapon_ranged {
                apply_ranged_attack(&mut resolved, direction, frame, screen_x, screen_y);
            } else {
                apply_melee_attack(&mut resolved, direction, frame, screen_x, screen_y);
            }
        }
        CharacterAction::Cast => {
            if frame <= 2 {
                resolved.slot = 7;
                let (left, top) = stand_rect(direction, screen_x, screen_y);
                resolved.left = left;
                resolved.top = top;
            } else {
                // Cast step 3 draws standing (`K/Gfx_global_sprites.cpp:704`).
                resolved.slot = 0;
                let (left, top) = stand_rect(direction, screen_x, screen_y);
                resolved.left = left;
                resolved.top = top;
            }
        }
        CharacterAction::SitFloor => {
            resolved.slot = 9;
            let mut left = screen_x.saturating_sub(34);
            if direction.is_mirrored() {
                left = left.saturating_add(18);
            }
            let top = if direction.is_front_side() {
                screen_y.saturating_sub(5)
            } else {
                screen_y.saturating_sub(2)
            };
            resolved.left = left;
            resolved.top = top;
        }
        CharacterAction::SitChair => {
            resolved.slot = 8;
            let mut left = screen_x.saturating_sub(34);
            if direction.is_mirrored() {
                left = left.saturating_add(18);
            }
            let top = if direction.is_front_side() {
                screen_y.saturating_sub(10)
            } else {
                screen_y.saturating_sub(8)
            };
            resolved.left = left;
            resolved.top = top;
        }
        CharacterAction::Ranged => {
            apply_ranged_attack(&mut resolved, direction, frame, screen_x, screen_y);
        }
    }
    resolved
}

fn stand_rect(direction: Direction, screen_x: i32, screen_y: i32) -> (i32, i32) {
    let mut left = screen_x.saturating_sub(34);
    if direction.is_mirrored() {
        left = left.saturating_add(18);
    }
    (left, screen_y.saturating_sub(18))
}

fn walk_rect(direction: Direction, step: i32, screen_x: i32, screen_y: i32) -> (i32, i32) {
    let (mut left, top) = match direction {
        Direction::Down => (screen_x - 2 - (8 * step + 8), 4 * step + screen_y - 31),
        Direction::Left => (screen_x - 2 - (8 * step + 8), screen_y - 3 - (4 * step + 4)),
        Direction::Up => (8 * step + screen_x - 58, screen_y - 3 - (4 * step + 4)),
        Direction::Right => (8 * step + screen_x - 58, 4 * step + screen_y - 31),
    };
    if direction.is_mirrored() {
        left += 18;
    }
    (left, top)
}

fn apply_melee_attack(
    resolved: &mut Destination,
    direction: Direction,
    frame: u8,
    screen_x: i32,
    screen_y: i32,
) {
    if frame <= 3 {
        if frame == 0 {
            resolved.slot = 5;
            let (left, top) = stand_rect(direction, screen_x, screen_y);
            resolved.left = left;
            resolved.top = top;
        } else {
            resolved.slot = 6;
            let mut left = if !direction.is_mirrored() {
                screen_x - 40
            } else {
                screen_x - 28
            };
            if direction.is_mirrored() {
                left += 18;
            }
            let top = if direction.is_front_side() {
                screen_y - 17
            } else {
                screen_y - 19
            };
            resolved.left = left;
            resolved.top = top;
        }
    } else {
        // Past the four-frame attack window the client draws standing.
        resolved.slot = 0;
        let (left, top) = stand_rect(direction, screen_x, screen_y);
        resolved.left = left;
        resolved.top = top;
    }
}

fn apply_ranged_attack(
    resolved: &mut Destination,
    direction: Direction,
    frame: u8,
    screen_x: i32,
    screen_y: i32,
) {
    if frame == 1 || frame == 2 {
        resolved.slot = 10;
        let (mut left, mut top) = if !direction.is_mirrored() {
            (screen_x - 40, screen_y - 17)
        } else {
            (screen_x - 28, screen_y - 17)
        };
        if !direction.is_front_side() {
            top = screen_y - 19;
        }
        if matches!(direction, Direction::Left | Direction::Up) {
            top += 1;
            if direction == Direction::Left {
                left += 2;
            } else {
                left -= 2;
            }
        }
        if direction.is_mirrored() {
            left += 18;
        }
        resolved.left = left;
        resolved.top = top;
    } else {
        // Ranged steps 0 and 3 draw standing (`K/Gfx_global_sprites.cpp:540-541`).
        resolved.slot = 0;
        let (left, top) = stand_rect(direction, screen_x, screen_y);
        resolved.left = left;
        resolved.top = top;
    }
}

fn clamp_skin(skin: i64) -> i64 {
    if skin > 11 { 11 } else { skin }
}

fn sat_i32(value: i64) -> i32 {
    i32::try_from(value).unwrap_or(if value < 0 { i32::MIN } else { i32::MAX })
}

fn stand_crop(gender: i32, facing: i32, skin: i64) -> IRect {
    // `GetStandFrameRect` (`K/Gfx_global_sprites.cpp:115-132`;
    // `docs/rendering/actors.md` §2.2).
    let skin = clamp_skin(skin);
    IRect::new(
        sat_i32(i64::from(36 * gender + 18 * facing)),
        sat_i32(58i64.saturating_mul(skin)),
        18,
        58,
    )
}

fn walk_crop(gender: i32, facing: i32, skin: i64, step: u8) -> IRect {
    // `GetWalkFrameRect` (`K/Gfx_global_sprites.cpp:135-154`;
    // `docs/rendering/actors.md` §2.2).
    let step = i64::from(step.min(3));
    let left = 26 * step + 208 * i64::from(gender) + 104 * i64::from(facing);
    IRect::new(sat_i32(left), sat_i32(61i64.saturating_mul(skin)), 26, 61)
}

fn attack_crop(gender: i32, facing: i32, skin: i64, frame: u8) -> IRect {
    // `GetAttackFrameRect` (`K/Gfx_global_sprites.cpp:157-176`;
    // `docs/rendering/actors.md` §2.2).
    let frame = i64::from(frame.min(1));
    let left = 24 * frame + 96 * i64::from(gender) + 48 * i64::from(facing);
    IRect::new(sat_i32(left), sat_i32(58i64.saturating_mul(skin)), 24, 58)
}

fn spell_cast_crop(gender: i32, facing: i32, skin: i64) -> IRect {
    // `GetSpellCastCellRect` (`K/Gfx_global_sprites.cpp:179-194`;
    // `docs/rendering/actors.md` §2.2).
    IRect::new(
        sat_i32(i64::from(36 * gender + 18 * facing)),
        sat_i32(62i64.saturating_mul(skin)),
        18,
        62,
    )
}

fn chair_sit_crop(gender: i32, facing: i32, skin: i64) -> IRect {
    // `GetChairSitFrameRect` (`K/Gfx_global_sprites.cpp:197-212`;
    // `docs/rendering/actors.md` §2.2).
    IRect::new(
        sat_i32(i64::from(48 * gender + 24 * facing)),
        sat_i32(52i64.saturating_mul(skin)),
        24,
        52,
    )
}

fn floor_sit_crop(gender: i32, facing: i32, skin: i64) -> IRect {
    // `GetFloorSitFrameRect` (`K/Gfx_global_sprites.cpp:215-230`;
    // `docs/rendering/actors.md` §2.2).
    IRect::new(
        sat_i32(i64::from(48 * gender + 24 * facing)),
        sat_i32(43i64.saturating_mul(skin)),
        24,
        43,
    )
}

fn ranged_attack_crop(gender: i32, facing: i32, skin: i64) -> IRect {
    // `GetRangedAttackFrameRect` (`K/Gfx_global_sprites.cpp:233-248`;
    // `docs/rendering/actors.md` §2.2).
    IRect::new(
        sat_i32(i64::from(50 * gender + 25 * facing)),
        sat_i32(58i64.saturating_mul(skin)),
        25,
        58,
    )
}

fn kind_crop(column: i32, skin: i64) -> IRect {
    // `GetKindFrameRect` (`K/Gfx_global_sprites.cpp:260-274`;
    // `docs/rendering/actors.md` §2.2, §2.3.6).
    let row = if skin == 9 {
        1
    } else if skin >= 11 {
        2
    } else {
        0
    };
    IRect::new(24 * column, 43 * row, 24, 43)
}

fn paperdoll_base(value: i64, scale: i64, offset: i64) -> Option<u32> {
    // Range test `101 <= base <= 10000` (`K/Sys_players.cpp:554-566`;
    // `docs/rendering/actors.md` §2.1).
    let resource = value.checked_mul(scale)?.checked_add(offset)?;
    if (101..=10_000).contains(&resource) {
        u32::try_from(resource).ok()
    } else {
        None
    }
}

fn hair_base(appearance: Appearance) -> Option<u32> {
    // `h = 40 * hair_style + 4 * hair_color + 61` (`K/Sys_players.cpp:544`;
    // `docs/rendering/actors.md` §2.1).
    let resource = appearance
        .hair_style
        .checked_mul(40)?
        .checked_add(appearance.hair_color.checked_mul(4)?)?
        .checked_add(61)?;
    if (101..=10_000).contains(&resource) {
        u32::try_from(resource).ok()
    } else {
        None
    }
}

fn bases(appearance: Appearance, equipment: Equipment) -> Bases {
    Bases {
        hair: hair_base(appearance),
        boots: equipment
            .boots
            .and_then(|doll| paperdoll_base(doll.value, 40, 61)),
        armor: equipment
            .armor
            .and_then(|doll| paperdoll_base(doll.value, 50, 51)),
        hat: equipment
            .hat
            .and_then(|doll| paperdoll_base(doll.value, 10, 91)),
        weapon: equipment
            .weapon
            .and_then(|doll| paperdoll_base(doll.value, 100, 1)),
        shield: equipment
            .shield
            .and_then(|doll| paperdoll_base(doll.value, 50, 51)),
    }
}

fn flags(appearance: Appearance, equipment: Equipment) -> Flags {
    Flags {
        hair_over_hat: equipment.hat.is_some_and(|doll| doll.hair_over_hat()),
        hair_hidden: equipment.hat.is_some_and(|doll| doll.hair_hidden()),
        back_shield: equipment.shield.is_some_and(|doll| doll.back_shield()),
        kind_skin: matches!(appearance.skin, 8 | 9 | 11),
    }
}

fn gfx_for(gender: Gender, male: u16, female: u16) -> u16 {
    match gender {
        Gender::Male => male,
        Gender::Female => female,
    }
}

struct Builder {
    side: SheetSide,
    slot: u8,
    appearance: Appearance,
    gender: i32,
    skin: i64,
    bases: Bases,
    flags: Flags,
    layers: Vec<SheetLayer>,
}

impl Builder {
    fn new(side: SheetSide, slot: u8, appearance: Appearance, equipment: Equipment) -> Self {
        Self {
            side,
            slot,
            appearance,
            gender: appearance.gender.as_i32(),
            skin: appearance.skin,
            bases: bases(appearance, equipment),
            flags: flags(appearance, equipment),
            layers: Vec::new(),
        }
    }

    fn push(
        &mut self,
        side: SheetSide,
        gfx: u16,
        resource: u32,
        crop: Option<IRect>,
        offset: (i32, i32),
        pixel_keyed: bool,
    ) {
        if self.side == side {
            self.layers.push(SheetLayer {
                slot: self.slot,
                gfx,
                resource,
                crop,
                offset,
                pixel_keyed,
            });
        }
    }

    fn hair_gfx(&self) -> u16 {
        // `K/Sys_players.cpp:472-489`; `docs/rendering/actors.md` §2.1.
        gfx_for(self.appearance.gender, 9, 10)
    }

    fn boots_gfx(&self) -> u16 {
        gfx_for(self.appearance.gender, 11, 12)
    }

    fn armor_gfx(&self) -> u16 {
        gfx_for(self.appearance.gender, 13, 14)
    }

    fn hat_gfx(&self) -> u16 {
        gfx_for(self.appearance.gender, 15, 16)
    }

    fn weapon_gfx(&self) -> u16 {
        gfx_for(self.appearance.gender, 17, 18)
    }

    fn shield_gfx(&self) -> u16 {
        gfx_for(self.appearance.gender, 19, 20)
    }

    fn push_hair_pair(&mut self, base: u32, front_res: u32, back_res: u32, offset: (i32, i32)) {
        let gfx = self.hair_gfx();
        self.push(
            SheetSide::Front,
            gfx,
            base.saturating_add(front_res),
            None,
            offset,
            false,
        );
        self.push(
            SheetSide::Back,
            gfx,
            base.saturating_add(back_res),
            None,
            offset,
            false,
        );
    }

    fn push_gender_pair(
        &mut self,
        gfx: u16,
        base: u32,
        front_add: u32,
        back_add: u32,
        offset_front: (i32, i32),
        offset_back: (i32, i32),
    ) {
        self.push(
            SheetSide::Front,
            gfx,
            base.saturating_add(front_add),
            None,
            offset_front,
            false,
        );
        self.push(
            SheetSide::Back,
            gfx,
            base.saturating_add(back_add),
            None,
            offset_back,
            false,
        );
    }

    fn push_gender_pair_keyed(
        &mut self,
        gfx: u16,
        base: u32,
        front_add: u32,
        back_add: u32,
        offset_front: (i32, i32),
        offset_back: (i32, i32),
    ) {
        self.push(
            SheetSide::Front,
            gfx,
            base.saturating_add(front_add),
            None,
            offset_front,
            true,
        );
        self.push(
            SheetSide::Back,
            gfx,
            base.saturating_add(back_add),
            None,
            offset_back,
            true,
        );
    }

    fn build_stand(&mut self) {
        // `K/Sys_players.cpp:589-673`; `docs/rendering/actors.md` §2.3.1.
        let g = self.gender;
        if self.flags.kind_skin {
            self.push(
                SheetSide::Front,
                8,
                109,
                Some(kind_crop(0, self.skin)),
                (39, 17 - g),
                false,
            );
        }
        if self.flags.back_shield
            && let Some(shield) = self.bases.shield
        {
            self.push(
                SheetSide::Front,
                self.shield_gfx(),
                shield,
                None,
                (18, 0),
                false,
            );
        }
        if let Some(weapon) = self.bases.weapon {
            let gfx = self.weapon_gfx();
            self.push(SheetSide::Front, gfx, weapon, None, (0, 0), false);
            self.push(
                SheetSide::Back,
                gfx,
                weapon.saturating_add(1),
                None,
                (0, 0),
                false,
            );
        }
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
        {
            self.push_hair_pair(hair, 0, 2, (28, 7));
        }
        // Body: gfx008 res101, stand crop.
        let body_off = (34, g + 19);
        self.push(
            SheetSide::Front,
            8,
            101,
            Some(stand_crop(g, 0, self.skin)),
            body_off,
            false,
        );
        self.push(
            SheetSide::Back,
            8,
            101,
            Some(stand_crop(g, 1, self.skin)),
            body_off,
            false,
        );
        if let Some(boots) = self.bases.boots {
            self.push_gender_pair(self.boots_gfx(), boots, 0, 1, (26, 56), (26, 56));
        }
        if let Some(armor) = self.bases.armor {
            self.push_gender_pair(self.armor_gfx(), armor, 0, 1, (26, 7), (26, 7));
        }
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
            && !self.flags.hair_over_hat
        {
            self.push_hair_pair(hair, 1, 3, (28, 7));
        }
        if let Some(hat) = self.bases.hat {
            self.push_gender_pair_keyed(self.hat_gfx(), hat, 0, 2, (28, 4), (28, 4));
        }
        if let Some(hair) = self.bases.hair
            && self.flags.hair_over_hat
        {
            self.push_hair_pair(hair, 1, 3, (28, 7));
        }
        if self.flags.kind_skin && !self.flags.back_shield {
            self.push(
                SheetSide::Back,
                8,
                109,
                Some(kind_crop(1, self.skin)),
                (39, 17 - g),
                false,
            );
        }
        if let Some(shield) = self.bases.shield
            && !self.flags.back_shield
        {
            self.push_gender_pair(self.shield_gfx(), shield, 0, 1, (19, 34), (19, 34));
        }
        if let Some(shield) = self.bases.shield
            && self.flags.back_shield
        {
            self.push(
                SheetSide::Back,
                self.shield_gfx(),
                shield.saturating_add(1),
                None,
                (18, 0),
                false,
            );
        }
        if self.flags.kind_skin && self.flags.back_shield {
            self.push(
                SheetSide::Back,
                8,
                109,
                Some(kind_crop(1, self.skin)),
                (39, 17 - g),
                false,
            );
        }
    }

    fn build_walk(&mut self) {
        // Slots 1..4, step = slot - 1. `K/Sys_players.cpp:822-1164`;
        // `docs/rendering/actors.md` §2.3.2.
        let g = self.gender;
        let step = self.slot.saturating_sub(1).min(3);
        let k = i32::from(step) + 1;
        let block_y = if step <= 1 { 17 - g } else { 18 - g };
        if self.flags.kind_skin {
            self.push(
                SheetSide::Front,
                8,
                109,
                Some(kind_crop(0, self.skin)),
                (39, block_y),
                false,
            );
        }
        if self.flags.back_shield
            && let Some(shield) = self.bases.shield
        {
            self.push(
                SheetSide::Front,
                self.shield_gfx(),
                shield,
                None,
                (18, 1),
                false,
            );
        }
        if let Some(weapon) = self.bases.weapon {
            let gfx = self.weapon_gfx();
            let front = weapon.saturating_add(u32::try_from(k + 1).unwrap_or(0));
            let back = weapon.saturating_add(u32::try_from(k + 5).unwrap_or(0));
            self.push(SheetSide::Front, gfx, front, None, (0, 0), false);
            self.push(SheetSide::Back, gfx, back, None, (0, 0), false);
        }
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
        {
            self.push_hair_pair(hair, 0, 2, (28, 8));
        }
        let body_off_front = (30 - g, g + 19);
        let body_off_back = (30, g + 19);
        self.push(
            SheetSide::Front,
            8,
            102,
            Some(walk_crop(g, 0, self.skin, step)),
            body_off_front,
            false,
        );
        self.push(
            SheetSide::Back,
            8,
            102,
            Some(walk_crop(g, 1, self.skin, step)),
            body_off_back,
            false,
        );
        if let Some(boots) = self.bases.boots {
            let add_front = u32::try_from(k + 1).unwrap_or(0);
            let add_back = u32::try_from(k + 5).unwrap_or(0);
            self.push_gender_pair(
                self.boots_gfx(),
                boots,
                add_front,
                add_back,
                (26, 56),
                (26, 56),
            );
        }
        if let Some(armor) = self.bases.armor {
            let add_front = u32::try_from(k + 1).unwrap_or(0);
            let add_back = u32::try_from(k + 5).unwrap_or(0);
            self.push_gender_pair(
                self.armor_gfx(),
                armor,
                add_front,
                add_back,
                (26, 7),
                (26, 7),
            );
        }
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
            && !self.flags.hair_over_hat
        {
            self.push_hair_pair(hair, 1, 3, (28, 8));
        }
        if let Some(hat) = self.bases.hat {
            self.push_gender_pair_keyed(self.hat_gfx(), hat, 0, 2, (28, 5), (28, 5));
        }
        if let Some(hair) = self.bases.hair
            && self.flags.hair_over_hat
        {
            self.push_hair_pair(hair, 1, 3, (28, 8));
        }
        if self.flags.kind_skin && !self.flags.back_shield {
            self.push(
                SheetSide::Back,
                8,
                109,
                Some(kind_crop(1, self.skin)),
                (39, block_y),
                false,
            );
        }
        if let Some(shield) = self.bases.shield
            && !self.flags.back_shield
        {
            let add_front = u32::try_from(k + 1).unwrap_or(0);
            let add_back = u32::try_from(k + 5).unwrap_or(0);
            self.push_gender_pair(
                self.shield_gfx(),
                shield,
                add_front,
                add_back,
                (19, 34),
                (19, 34),
            );
        }
        if let Some(shield) = self.bases.shield
            && self.flags.back_shield
        {
            self.push(
                SheetSide::Back,
                self.shield_gfx(),
                shield.saturating_add(1),
                None,
                (18, 1),
                false,
            );
        }
        if self.flags.kind_skin && self.flags.back_shield {
            self.push(
                SheetSide::Back,
                8,
                109,
                Some(kind_crop(1, self.skin)),
                (39, block_y),
                false,
            );
        }
    }

    fn build_attack_full(&mut self, attack2: bool) {
        // `K/Sys_players.cpp:1165-1439`; `docs/rendering/actors.md` §2.3.3.
        let g = self.gender;
        let kind_col = if attack2 { 0 } else { 2 };
        let kind_x = if attack2 { 41 } else { 40 };
        if self.flags.kind_skin {
            self.push(
                SheetSide::Front,
                8,
                109,
                Some(kind_crop(kind_col, self.skin)),
                (kind_x, 18 - g),
                false,
            );
        }
        if self.flags.back_shield
            && let Some(shield) = self.bases.shield
        {
            self.push(
                SheetSide::Front,
                self.shield_gfx(),
                shield.saturating_add(2),
                None,
                (18, 0),
                false,
            );
        }
        if let Some(weapon) = self.bases.weapon {
            let gfx = self.weapon_gfx();
            let (front_add, back_add) = if attack2 { (13, 15) } else { (12, 14) };
            self.push(
                SheetSide::Front,
                gfx,
                weapon.saturating_add(front_add),
                None,
                (0, 0),
                false,
            );
            self.push(
                SheetSide::Back,
                gfx,
                weapon.saturating_add(back_add),
                None,
                (0, 0),
                false,
            );
        }
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
        {
            if attack2 {
                let gfx = self.hair_gfx();
                self.push(SheetSide::Front, gfx, hair, None, (26, 12 - g), false);
                self.push(
                    SheetSide::Back,
                    gfx,
                    hair.saturating_add(2),
                    None,
                    (2 * g + 26, 8),
                    false,
                );
            } else {
                self.push_hair_pair(hair, 0, 2, (28, 7));
            }
        }
        // Body: gfx008 res103, attack crop frame 0 (Attack1) or 1 (Attack2).
        let body_frame = u8::from(attack2);
        if attack2 {
            let off = (g + 32, g + 19);
            self.push(
                SheetSide::Front,
                8,
                103,
                Some(attack_crop(g, 0, self.skin, body_frame)),
                off,
                false,
            );
            self.push(
                SheetSide::Back,
                8,
                103,
                Some(attack_crop(g, 1, self.skin, body_frame)),
                off,
                false,
            );
        } else {
            let off = (30 - g, g + 19);
            self.push(
                SheetSide::Front,
                8,
                103,
                Some(attack_crop(g, 0, self.skin, body_frame)),
                off,
                false,
            );
            self.push(
                SheetSide::Back,
                8,
                103,
                Some(attack_crop(g, 1, self.skin, body_frame)),
                off,
                false,
            );
        }
        if let Some(boots) = self.bases.boots {
            let (front_add, back_add) = if attack2 { (10, 11) } else { (0, 1) };
            self.push_gender_pair(
                self.boots_gfx(),
                boots,
                front_add,
                back_add,
                (26, 56),
                (26, 56),
            );
        }
        if let Some(armor) = self.bases.armor {
            let (front_add, back_add) = if attack2 { (13, 15) } else { (12, 14) };
            self.push_gender_pair(
                self.armor_gfx(),
                armor,
                front_add,
                back_add,
                (26, 7),
                (26, 7),
            );
        }
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
            && !self.flags.hair_over_hat
        {
            if attack2 {
                let gfx = self.hair_gfx();
                self.push(
                    SheetSide::Front,
                    gfx,
                    hair.saturating_add(1),
                    None,
                    (26, 12 - g),
                    false,
                );
                self.push(
                    SheetSide::Back,
                    gfx,
                    hair.saturating_add(3),
                    None,
                    (2 * g + 26, 8),
                    false,
                );
            } else {
                self.push_hair_pair(hair, 1, 3, (28, 7));
            }
        }
        if let Some(hat) = self.bases.hat {
            let gfx = self.hat_gfx();
            if attack2 {
                self.push(SheetSide::Front, gfx, hat, None, (26, 9 - g), true);
                self.push(
                    SheetSide::Back,
                    gfx,
                    hat.saturating_add(2),
                    None,
                    (2 * g + 26, 5),
                    true,
                );
            } else {
                self.push(SheetSide::Front, gfx, hat, None, (28, 4), true);
                self.push(
                    SheetSide::Back,
                    gfx,
                    hat.saturating_add(2),
                    None,
                    (28, 4),
                    true,
                );
            }
        }
        if let Some(hair) = self.bases.hair
            && self.flags.hair_over_hat
        {
            if attack2 {
                let gfx = self.hair_gfx();
                self.push(
                    SheetSide::Front,
                    gfx,
                    hair.saturating_add(1),
                    None,
                    (26, 12 - g),
                    false,
                );
                self.push(
                    SheetSide::Back,
                    gfx,
                    hair.saturating_add(3),
                    None,
                    (2 * g + 26, 8),
                    false,
                );
            } else {
                self.push_hair_pair(hair, 1, 3, (28, 7));
            }
        }
        let kind_back_col = if attack2 { 1 } else { 3 };
        let kind_back_x = if attack2 { 41 } else { 40 };
        if self.flags.kind_skin && !self.flags.back_shield {
            self.push(
                SheetSide::Back,
                8,
                109,
                Some(kind_crop(kind_back_col, self.skin)),
                (kind_back_x, 17 - g),
                false,
            );
        }
        if let Some(shield) = self.bases.shield
            && !self.flags.back_shield
        {
            let (front_add, back_add) = if attack2 { (13, 15) } else { (12, 14) };
            self.push_gender_pair(
                self.shield_gfx(),
                shield,
                front_add,
                back_add,
                (19, 34),
                (19, 34),
            );
        }
        if self.flags.back_shield
            && let Some(shield) = self.bases.shield
        {
            self.push(
                SheetSide::Back,
                self.shield_gfx(),
                shield.saturating_add(3),
                None,
                (18, 0),
                false,
            );
        }
        if self.flags.kind_skin && self.flags.back_shield {
            self.push(
                SheetSide::Back,
                8,
                109,
                Some(kind_crop(kind_back_col, self.skin)),
                (kind_back_x, 17 - g),
                false,
            );
        }
        if attack2 && let Some(weapon) = self.bases.weapon {
            // Extra top weapon layer on Attack2 (`K/Sys_players.cpp:1341-1347`).
            self.push(
                SheetSide::Front,
                self.weapon_gfx(),
                weapon.saturating_add(16),
                None,
                (0, 0),
                false,
            );
        }
    }

    fn build_ranged(&mut self) {
        // RangedAttack slot 10 (`K/Sys_players.cpp:1350-1436`;
        // `docs/rendering/actors.md` §2.3.3).
        let g = self.gender;
        if self.flags.kind_skin {
            self.push(
                SheetSide::Front,
                8,
                109,
                Some(kind_crop(2, self.skin)),
                (43, 16 - g),
                false,
            );
        }
        if self.flags.back_shield
            && let Some(shield) = self.bases.shield
        {
            self.push(
                SheetSide::Front,
                self.shield_gfx(),
                shield.saturating_add(2),
                None,
                (21, 0),
                false,
            );
        }
        let (hair_x_front, hair_y_front) = (33 - 2 * g, 6 + g);
        let hair_x_back = 31 - 2 * g;
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
        {
            let gfx = self.hair_gfx();
            self.push(
                SheetSide::Front,
                gfx,
                hair,
                None,
                (hair_x_front, hair_y_front),
                false,
            );
            self.push(
                SheetSide::Back,
                gfx,
                hair.saturating_add(2),
                None,
                (hair_x_back, 7),
                false,
            );
        }
        if let Some(weapon) = self.bases.weapon {
            let gfx = self.weapon_gfx();
            self.push(
                SheetSide::Front,
                gfx,
                weapon.saturating_add(17),
                None,
                (0, 0),
                false,
            );
            self.push(
                SheetSide::Back,
                gfx,
                weapon.saturating_add(18),
                None,
                (0, 0),
                false,
            );
        }
        let body_off = (30 - g, g + 19);
        self.push(
            SheetSide::Front,
            8,
            107,
            Some(ranged_attack_crop(g, 0, self.skin)),
            body_off,
            false,
        );
        self.push(
            SheetSide::Back,
            8,
            107,
            Some(ranged_attack_crop(g, 1, self.skin)),
            body_off,
            false,
        );
        if let Some(boots) = self.bases.boots {
            let gfx = self.boots_gfx();
            self.push(
                SheetSide::Front,
                gfx,
                boots.saturating_add(10),
                None,
                (27 - g, 56),
                false,
            );
            self.push(
                SheetSide::Back,
                gfx,
                boots.saturating_add(11),
                None,
                (27 - 4 * g, 56),
                false,
            );
        }
        if let Some(armor) = self.bases.armor {
            let gfx = self.armor_gfx();
            self.push(
                SheetSide::Front,
                gfx,
                armor.saturating_add(20),
                None,
                (26, 7),
                false,
            );
            self.push(
                SheetSide::Back,
                gfx,
                armor.saturating_add(21),
                None,
                (26, 7),
                false,
            );
        }
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
            && !self.flags.hair_over_hat
        {
            let gfx = self.hair_gfx();
            self.push(
                SheetSide::Front,
                gfx,
                hair.saturating_add(1),
                None,
                (hair_x_front, hair_y_front),
                false,
            );
            self.push(
                SheetSide::Back,
                gfx,
                hair.saturating_add(3),
                None,
                (hair_x_back, 7),
                false,
            );
        }
        if let Some(hat) = self.bases.hat {
            let gfx = self.hat_gfx();
            self.push(SheetSide::Front, gfx, hat, None, (33 - 2 * g, g + 3), true);
            self.push(
                SheetSide::Back,
                gfx,
                hat.saturating_add(2),
                None,
                (31 - 2 * g, 4),
                true,
            );
        }
        if let Some(hair) = self.bases.hair
            && self.flags.hair_over_hat
        {
            let gfx = self.hair_gfx();
            self.push(
                SheetSide::Front,
                gfx,
                hair.saturating_add(1),
                None,
                (hair_x_front, hair_y_front),
                false,
            );
            self.push(
                SheetSide::Back,
                gfx,
                hair.saturating_add(3),
                None,
                (hair_x_back, 7),
                false,
            );
        }
        if self.flags.back_shield
            && let Some(shield) = self.bases.shield
        {
            let item_shift = if g == 1 { 2 } else { 0 };
            self.push(
                SheetSide::Back,
                self.shield_gfx(),
                shield.saturating_add(3),
                None,
                (21 - item_shift, 1),
                false,
            );
        }
        if self.flags.kind_skin {
            let kind_shift = if g == 1 { 2 } else { 0 };
            self.push(
                SheetSide::Back,
                8,
                109,
                Some(kind_crop(3, self.skin)),
                (42 - kind_shift, 17 - g),
                false,
            );
        }
    }

    fn build_cast(&mut self) {
        // `K/Sys_players.cpp:1445-1538`; `docs/rendering/actors.md` §2.3.4.
        let g = self.gender;
        if self.flags.kind_skin {
            self.push(
                SheetSide::Front,
                8,
                109,
                Some(kind_crop(0, self.skin)),
                (39, 17 - g),
                false,
            );
        }
        if self.flags.back_shield
            && let Some(shield) = self.bases.shield
        {
            self.push(
                SheetSide::Front,
                self.shield_gfx(),
                shield,
                None,
                (18, 0),
                false,
            );
        }
        if let Some(weapon) = self.bases.weapon {
            let gfx = self.weapon_gfx();
            self.push(
                SheetSide::Front,
                gfx,
                weapon.saturating_add(10),
                None,
                (0, 0),
                false,
            );
            self.push(
                SheetSide::Back,
                gfx,
                weapon.saturating_add(11),
                None,
                (0, 0),
                false,
            );
        }
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
        {
            self.push_hair_pair(hair, 0, 2, (28, 7));
        }
        let body_off = (34, g + 15);
        self.push(
            SheetSide::Front,
            8,
            104,
            Some(spell_cast_crop(g, 0, self.skin)),
            body_off,
            false,
        );
        self.push(
            SheetSide::Back,
            8,
            104,
            Some(spell_cast_crop(g, 1, self.skin)),
            body_off,
            false,
        );
        if let Some(boots) = self.bases.boots {
            self.push_gender_pair(self.boots_gfx(), boots, 0, 1, (26, 56), (26, 56));
        }
        if let Some(armor) = self.bases.armor {
            self.push_gender_pair(self.armor_gfx(), armor, 10, 11, (26, 7), (26, 7));
        }
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
            && !self.flags.hair_over_hat
        {
            self.push_hair_pair(hair, 1, 3, (28, 7));
        }
        if let Some(hat) = self.bases.hat {
            self.push_gender_pair_keyed(self.hat_gfx(), hat, 0, 2, (28, 4), (28, 4));
        }
        if let Some(hair) = self.bases.hair
            && self.flags.hair_over_hat
        {
            self.push_hair_pair(hair, 1, 3, (28, 7));
        }
        if self.flags.kind_skin && !self.flags.back_shield {
            self.push(
                SheetSide::Back,
                8,
                109,
                Some(kind_crop(1, self.skin)),
                (39, 17 - g),
                false,
            );
        }
        if let Some(shield) = self.bases.shield
            && !self.flags.back_shield
        {
            self.push_gender_pair(self.shield_gfx(), shield, 10, 11, (19, 34), (19, 34));
        }
        if let Some(shield) = self.bases.shield
            && self.flags.back_shield
        {
            self.push(
                SheetSide::Back,
                self.shield_gfx(),
                shield.saturating_add(1),
                None,
                (18, 0),
                false,
            );
        }
        if self.flags.kind_skin && self.flags.back_shield {
            self.push(
                SheetSide::Back,
                8,
                109,
                Some(kind_crop(1, self.skin)),
                (39, 17 - g),
                false,
            );
        }
    }

    fn build_chair(&mut self) {
        // `K/Sys_players.cpp:695-751`; `docs/rendering/actors.md` §2.3.5.
        let g = self.gender;
        if self.flags.kind_skin {
            self.push(
                SheetSide::Front,
                8,
                109,
                Some(kind_crop(0, self.skin)),
                (39, 23 - g),
                false,
            );
        }
        if self.flags.back_shield
            && let Some(shield) = self.bases.shield
        {
            self.push(
                SheetSide::Front,
                self.shield_gfx(),
                shield,
                None,
                (18, 6),
                false,
            );
        }
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
        {
            self.push_hair_pair(hair, 0, 2, (28, 13));
        }
        self.push(
            SheetSide::Front,
            8,
            105,
            Some(chair_sit_crop(g, 0, self.skin)),
            (29 - g, 27 - g),
            false,
        );
        self.push(
            SheetSide::Back,
            8,
            105,
            Some(chair_sit_crop(g, 1, self.skin)),
            (28, 27 - g),
            false,
        );
        if let Some(boots) = self.bases.boots {
            self.push_gender_pair(self.boots_gfx(), boots, 12, 13, (26, 55), (26, 48));
        }
        if let Some(armor) = self.bases.armor {
            self.push_gender_pair(self.armor_gfx(), armor, 16, 17, (26, 7), (26, 7));
        }
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
            && !self.flags.hair_over_hat
        {
            self.push_hair_pair(hair, 1, 3, (28, 13));
        }
        if let Some(hat) = self.bases.hat {
            self.push_gender_pair_keyed(self.hat_gfx(), hat, 0, 2, (28, 10), (28, 10));
        }
        if let Some(hair) = self.bases.hair
            && self.flags.hair_over_hat
        {
            self.push_hair_pair(hair, 1, 3, (28, 13));
        }
        if let Some(shield) = self.bases.shield
            && self.flags.back_shield
        {
            self.push(
                SheetSide::Back,
                self.shield_gfx(),
                shield.saturating_add(1),
                None,
                (18, 6),
                false,
            );
        }
        if self.flags.kind_skin {
            self.push(
                SheetSide::Back,
                8,
                109,
                Some(kind_crop(1, self.skin)),
                (39, 23 - g),
                false,
            );
        }
    }

    fn build_floor(&mut self) {
        // `K/Sys_players.cpp:752-813`; `docs/rendering/actors.md` §2.3.5.
        let g = self.gender;
        if self.flags.kind_skin {
            self.push(
                SheetSide::Front,
                8,
                109,
                Some(kind_crop(0, self.skin)),
                (39, 24 - g),
                false,
            );
        }
        if self.flags.back_shield
            && let Some(shield) = self.bases.shield
        {
            self.push(
                SheetSide::Front,
                self.shield_gfx(),
                shield,
                None,
                (18, 6),
                false,
            );
        }
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
        {
            let gfx = self.hair_gfx();
            self.push(SheetSide::Front, gfx, hair, None, (28, 13), false);
            self.push(
                SheetSide::Back,
                gfx,
                hair.saturating_add(2),
                None,
                (g + 30, 13),
                false,
            );
        }
        self.push(
            SheetSide::Front,
            8,
            106,
            Some(floor_sit_crop(g, 0, self.skin)),
            (29 - g, 27 - g),
            false,
        );
        self.push(
            SheetSide::Back,
            8,
            106,
            Some(floor_sit_crop(g, 1, self.skin)),
            (29, 27 - g),
            false,
        );
        if let Some(boots) = self.bases.boots {
            self.push_gender_pair(self.boots_gfx(), boots, 14, 15, (g + 25, g + 48), (27, 41));
        }
        if let Some(armor) = self.bases.armor {
            self.push_gender_pair(self.armor_gfx(), armor, 18, 19, (g + 25, 7), (27, 7));
        }
        if let Some(hair) = self.bases.hair
            && !self.flags.hair_hidden
            && !self.flags.hair_over_hat
        {
            let gfx = self.hair_gfx();
            self.push(
                SheetSide::Front,
                gfx,
                hair.saturating_add(1),
                None,
                (28, 13),
                false,
            );
            self.push(
                SheetSide::Back,
                gfx,
                hair.saturating_add(3),
                None,
                (g + 30, 13),
                false,
            );
        }
        if let Some(hat) = self.bases.hat {
            let gfx = self.hat_gfx();
            self.push(SheetSide::Front, gfx, hat, None, (28, 10), true);
            self.push(
                SheetSide::Back,
                gfx,
                hat.saturating_add(2),
                None,
                (g + 30, 10),
                true,
            );
        }
        if let Some(hair) = self.bases.hair
            && self.flags.hair_over_hat
        {
            let gfx = self.hair_gfx();
            self.push(
                SheetSide::Front,
                gfx,
                hair.saturating_add(1),
                None,
                (28, 13),
                false,
            );
            self.push(
                SheetSide::Back,
                gfx,
                hair.saturating_add(3),
                None,
                (g + 30, 13),
                false,
            );
        }
        if let Some(shield) = self.bases.shield
            && self.flags.back_shield
        {
            self.push(
                SheetSide::Back,
                self.shield_gfx(),
                shield.saturating_add(1),
                None,
                (21, 6),
                false,
            );
        }
        if self.flags.kind_skin {
            self.push(
                SheetSide::Back,
                8,
                109,
                Some(kind_crop(1, self.skin)),
                (39, 24 - g),
                false,
            );
        }
    }
}

fn build_layers(
    appearance: Appearance,
    equipment: Equipment,
    side: SheetSide,
    slot: u8,
) -> Vec<SheetLayer> {
    let mut builder = Builder::new(side, slot, appearance, equipment);
    match slot {
        0 => builder.build_stand(),
        1..=4 => builder.build_walk(),
        5 => builder.build_attack_full(false),
        6 => builder.build_attack_full(true),
        7 => builder.build_cast(),
        8 => builder.build_chair(),
        9 => builder.build_floor(),
        10 => builder.build_ranged(),
        _ => {}
    }
    builder.layers
}
