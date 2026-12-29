//! Client drawing values (hard-coded offsets, tables and fixed places in the
//! original Endless Online client) as editable project data.
//!
//! Values are transcribed from `eo-verity/client/game-0.3.29k` unless noted.
//! Units are pixels. All directional offsets use the player's screen axes:
//! **x grows to the right and y grows downward**, as the user sees them.
//! Direction numbers are `Down=0, Left=1, Up=2, Right=3`
//! (`K/Sys_player.h:18-25`). Graphic ids count from 1 in exported data.
//! Where the client stores a positive y that lifts a sprite (the NPC
//! `frame_offsets`/`attack_frame_offsets` tables and effect offsets), the value
//! here is stored with the opposite sign so positive y always moves down.

use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};

use thiserror::Error;

use crate::client_tables_data::NPC_DEFAULTS_03X;

/// Project-relative file holding every client drawing value.
pub const CLIENT_TABLES_FILE: &str = "gfx/client_tables.toml";
/// Current `gfx/client_tables.toml` format version.
pub const CLIENT_TABLES_FORMAT_VERSION: u32 = 1;
/// Number of NPC, spell-effect, weapon, hat and shield graphic slots.
pub const CLIENT_GRAPHIC_COUNT: usize = 240;
/// Number of skin rows (`gfx008` `StandSheet`; docs/rendering/actors.md §2.2).
pub const CLIENT_SKIN_COUNT: usize = 12;

/// A signed pixel position in the user's screen axes (right+, down+).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const ZERO: Self = Self { x: 0, y: 0 };
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// Per-graphic NPC drawing data (`K/Sys_npcs.cpp:17-319`; `K/Gfx_global_npcs.cpp:23-200`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct NpcGraphic {
    /// Graphic id (`1..=240`).
    pub id: u16,
    /// Base frame offset from the bottom-centre anchor; x right+, y down+
    /// (client `frame_offsets`, with client y negated because it lifts).
    pub x: i32,
    pub y: i32,
    /// Attack-frame offset from the bottom-centre anchor; x right+, y down+
    /// on Down/Right facings and mirrored vertically on Left/Up
    /// (client `attack_frame_offsets`, with client y negated).
    pub attack_x: i32,
    pub attack_y: i32,
    /// Pixels a label/balloon/health bar sits above the anchor
    /// (client `head_heights`).
    pub name_height: i32,
    /// Whether the standing sheet alternates to frame 1
    /// (client `has_idle_animation`).
    pub idle_animation: bool,
    /// Wraith graphics drawn translucent (`K/Tmainform.h:67-71`): 85, 99, 171.
    pub see_through: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct NpcDefault {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) attack_x: i32,
    pub(crate) attack_y: i32,
    pub(crate) name_height: i32,
    pub(crate) idle: bool,
}

/// One spell effect (`K/Sys_magicmap.cpp:10-228`; `K/TMainForm.cpp:1768-2232`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EffectEntry {
    /// One-based graphic id (`ESF graphic`); client effect id is `id - 1`.
    pub id: u16,
    /// Base layer drawn behind the actor (client `base_layer`).
    pub behind: bool,
    /// 50/50 blended layer drawn in front (client `blend_layer`).
    pub blend: bool,
    /// Solid layer drawn in front (client `solid_layer`).
    pub front: bool,
    /// Frames per loop (client `GetFrameCount`, default 4).
    pub frames: u32,
    /// Loops (client `GetLoopCount`, default 2).
    pub loops: u32,
    /// Per-frame position offset on a character (index = frame, right+/down+).
    pub character_offsets: Vec<Point>,
    /// Per-frame position offset on an NPC (index = frame, right+/down+).
    /// Effects 21 (Heaven) and 23 (DarkBeam) differ from characters:
    /// the client's -114 px lift is player-only.
    pub npc_offsets: Vec<Point>,
    /// Player-only random frame flicker (client effects 19 Aura, 21 Heaven,
    /// 23 DarkBeam; `K/TMainForm.cpp:1825-1836,1947-1964`).
    pub flicker: bool,
}

impl EffectEntry {
    /// Client zero-based effect id (`graphic - 1`).
    pub const fn effect_id(&self) -> u8 {
        self.id.saturating_sub(1) as u8
    }
}

/// Per-weapon-graphic drawing data
/// (`K/Sys_weaponmap.cpp:11-65`; `K/TMainForm.cpp:1850-1879`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct WeaponGraphic {
    /// Graphic id (`1..=240`).
    pub id: u16,
    /// Swing effect row drawn from `gfx002` resource 140 (`0..=8`).
    pub swing_effect: u8,
    /// Uses the ranged attack pose and weapon frames +17/+18.
    pub ranged: bool,
    /// Harp and Guitar trigger emote 15 when attacking
    /// (`K/Sys_players.cpp:264-271`).
    pub instrument: bool,
}

/// How a hat treats the character's hair (`K/Sys_players.cpp:568-581`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum HatHair {
    #[default]
    Normal,
    /// Hair is drawn after the hat (`hair_over_hat`).
    OverHat,
    /// Both hair layers are hidden (`hair_hidden`).
    Hidden,
}

impl HatHair {
    pub const fn code(self) -> i64 {
        match self {
            Self::Normal => 0,
            Self::OverHat => 1,
            Self::Hidden => 2,
        }
    }

    pub fn from_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Self::Normal),
            1 => Some(Self::OverHat),
            2 => Some(Self::Hidden),
            _ => None,
        }
    }
}

/// Per-hat-graphic hair drawing (`K/Sys_players.cpp:568-581`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct HatGraphic {
    pub id: u16,
    pub hair: HatHair,
}

/// Per-shield-graphic carry position (`K/Sys_players.cpp:582-586`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct ShieldGraphic {
    pub id: u16,
    /// Worn on the back instead of held in the hand.
    pub on_back: bool,
}

/// Per-skin extra body part (`K/Sys_players.cpp:587-588`;
/// `docs/rendering/actors.md` §2.3.6). Skins are the client's zero-based
/// `skin` values 0..=11.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct SkinGraphic {
    /// Client skin value (`0..=11`).
    pub skin: u16,
    /// Draws the `gfx008` resource 109 kind-sheet body part (skins 8, 9, 11).
    pub extra_body_part: bool,
}

/// The eight character pose rows of docs/rendering/actors.md §2.3 (D3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PoseAction {
    #[default]
    Stand,
    Walk,
    Attack1,
    Attack2,
    Ranged,
    Cast,
    Chair,
    Floor,
}

impl PoseAction {
    pub const ALL: [Self; 8] = [
        Self::Stand,
        Self::Walk,
        Self::Attack1,
        Self::Attack2,
        Self::Ranged,
        Self::Cast,
        Self::Chair,
        Self::Floor,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Stand => "stand",
            Self::Walk => "walk",
            Self::Attack1 => "attack_1",
            Self::Attack2 => "attack_2",
            Self::Ranged => "ranged",
            Self::Cast => "cast",
            Self::Chair => "chair",
            Self::Floor => "floor",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Stand => "Stand",
            Self::Walk => "Walk",
            Self::Attack1 => "Attack 1",
            Self::Attack2 => "Attack 2",
            Self::Ranged => "Ranged",
            Self::Cast => "Cast",
            Self::Chair => "Chair",
            Self::Floor => "Floor",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.key() == key)
    }
}

/// Sheet side for pose offsets: front (Down/Right) or back (Left/Up).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PoseSide {
    #[default]
    Front,
    Back,
}

impl PoseSide {
    pub const ALL: [Self; 2] = [Self::Front, Self::Back];
    pub const fn key(self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::Back => "back",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "front" => Some(Self::Front),
            "back" => Some(Self::Back),
            _ => None,
        }
    }
}

/// Character gender (`0` female, `1` male; `K/Sys_player.h:159-181`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PoseGender {
    #[default]
    Female,
    Male,
}

impl PoseGender {
    pub const ALL: [Self; 2] = [Self::Female, Self::Male];
    pub const fn key(self) -> &'static str {
        match self {
            Self::Female => "female",
            Self::Male => "male",
        }
    }
    pub const fn index(self) -> usize {
        match self {
            Self::Female => 0,
            Self::Male => 1,
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "female" => Some(Self::Female),
            "male" => Some(Self::Male),
            _ => None,
        }
    }
}

/// One layer position inside the 68x84 player cell (right+/down+ pixels).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct PoseOffsets {
    pub hair: Point,
    pub body: Point,
    pub boots: Point,
    pub armor: Point,
    pub hat: Point,
    /// Held shield; not drawn in Ranged/Chair/Floor poses.
    pub hand_shield: Point,
    /// Shield or back item worn on the back.
    pub back_item: Point,
    /// Extra body part (`kind` sheet) on walk steps 0-1 and other poses.
    pub kind: Point,
    /// Extra body part on walk steps 2-3 (same as `kind` elsewhere).
    pub kind_late: Point,
}

/// One pose row: action, side and gender with its layer positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct CharacterPoseRow {
    pub action: PoseAction,
    pub side: PoseSide,
    pub gender: PoseGender,
    pub offsets: PoseOffsets,
}

/// Character screen positions (D4) per action and direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ScreenAction {
    #[default]
    /// Standing, melee attack step 0 and spell cast.
    Stand,
    /// Melee attack steps 1-3 (`K/Gfx_global_sprites.cpp:542-595`).
    MeleeAttack,
    /// Ranged attack steps 1-2 (`K/Gfx_global_sprites.cpp:484-541`).
    RangedAttack,
    /// First walk step offset; add `WalkStep` per step
    /// (`K/Gfx_global_sprites.cpp:871-900`).
    WalkBase,
    /// Per-step walk delta.
    WalkStep,
    /// Sitting on the floor (`K/Gfx_global_sprites.cpp:988-1005`).
    SitFloor,
    /// Sitting on a chair (`K/Gfx_global_sprites.cpp:1055-1072`).
    SitChair,
}

impl ScreenAction {
    pub const ALL: [Self; 7] = [
        Self::Stand,
        Self::MeleeAttack,
        Self::RangedAttack,
        Self::WalkBase,
        Self::WalkStep,
        Self::SitFloor,
        Self::SitChair,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Stand => "stand",
            Self::MeleeAttack => "melee_attack",
            Self::RangedAttack => "ranged_attack",
            Self::WalkBase => "walk_base",
            Self::WalkStep => "walk_step",
            Self::SitFloor => "sit_floor",
            Self::SitChair => "sit_chair",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Stand => "Stand / Attack 0 / Cast",
            Self::MeleeAttack => "Melee Attack 1-3",
            Self::RangedAttack => "Ranged Attack 1-2",
            Self::WalkBase => "Walk Start",
            Self::WalkStep => "Walk Step",
            Self::SitFloor => "Sit on Floor",
            Self::SitChair => "Sit on Chair",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.key() == key)
    }
}

/// The four facing directions in client numeric order.
pub const DIRECTION_KEYS: [&str; 4] = ["down", "left", "up", "right"];

/// One screen-position row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct CharacterScreenRow {
    pub action: ScreenAction,
    pub direction: u8,
    pub x: i32,
    pub y: i32,
}

/// Fixed places in the client's drawing code (right+/down+ pixels relative to
/// the named origin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PlaceId {
    #[default]
    NpcAnchor,
    CharacterAnchor,
    EffectAnchor,
    ItemAnchor,
    SwingAnchor,
    SwingDown,
    SwingLeft,
    SwingUp,
    SwingRight,
    EmoteAnchor,
    NpcName,
    ItemName,
    PlayerName,
    PlayerText,
    NpcBalloon,
    PlayerBalloon,
    NpcHealth,
    NpcHealthFill,
    PlayerHealth,
    PlayerHealthFloor,
    PlayerHealthChair,
    PlayerHealthFill,
    NpcDamageMiss,
    NpcDamageDigits,
    PlayerDamageMiss,
    PlayerDamageDigits,
    PlayerDamageFloorMiss,
    PlayerDamageFloorDigits,
    PlayerDamageChairMiss,
    PlayerDamageChairDigits,
}

impl PlaceId {
    pub const ALL: [Self; 30] = [
        Self::NpcAnchor,
        Self::CharacterAnchor,
        Self::EffectAnchor,
        Self::ItemAnchor,
        Self::SwingAnchor,
        Self::SwingDown,
        Self::SwingLeft,
        Self::SwingUp,
        Self::SwingRight,
        Self::EmoteAnchor,
        Self::NpcName,
        Self::ItemName,
        Self::PlayerName,
        Self::PlayerText,
        Self::NpcBalloon,
        Self::PlayerBalloon,
        Self::NpcHealth,
        Self::NpcHealthFill,
        Self::PlayerHealth,
        Self::PlayerHealthFloor,
        Self::PlayerHealthChair,
        Self::PlayerHealthFill,
        Self::NpcDamageMiss,
        Self::NpcDamageDigits,
        Self::PlayerDamageMiss,
        Self::PlayerDamageDigits,
        Self::PlayerDamageFloorMiss,
        Self::PlayerDamageFloorDigits,
        Self::PlayerDamageChairMiss,
        Self::PlayerDamageChairDigits,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::NpcAnchor => "npc_anchor",
            Self::CharacterAnchor => "character_anchor",
            Self::EffectAnchor => "effect_anchor",
            Self::ItemAnchor => "item_anchor",
            Self::SwingAnchor => "swing_anchor",
            Self::SwingDown => "swing_down",
            Self::SwingLeft => "swing_left",
            Self::SwingUp => "swing_up",
            Self::SwingRight => "swing_right",
            Self::EmoteAnchor => "emote_anchor",
            Self::NpcName => "npc_name",
            Self::ItemName => "item_name",
            Self::PlayerName => "player_name",
            Self::PlayerText => "player_text",
            Self::NpcBalloon => "npc_balloon",
            Self::PlayerBalloon => "player_balloon",
            Self::NpcHealth => "npc_health",
            Self::NpcHealthFill => "npc_health_fill",
            Self::PlayerHealth => "player_health",
            Self::PlayerHealthFloor => "player_health_floor",
            Self::PlayerHealthChair => "player_health_chair",
            Self::PlayerHealthFill => "player_health_fill",
            Self::NpcDamageMiss => "npc_damage_miss",
            Self::NpcDamageDigits => "npc_damage_digits",
            Self::PlayerDamageMiss => "player_damage_miss",
            Self::PlayerDamageDigits => "player_damage_digits",
            Self::PlayerDamageFloorMiss => "player_damage_floor_miss",
            Self::PlayerDamageFloorDigits => "player_damage_floor_digits",
            Self::PlayerDamageChairMiss => "player_damage_chair_miss",
            Self::PlayerDamageChairDigits => "player_damage_chair_digits",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::NpcAnchor => "NPC Anchor",
            Self::CharacterAnchor => "Character Anchor",
            Self::EffectAnchor => "Effect Anchor",
            Self::ItemAnchor => "Item Anchor",
            Self::SwingAnchor => "Swing Effect Anchor",
            Self::SwingDown => "Swing Down",
            Self::SwingLeft => "Swing Left",
            Self::SwingUp => "Swing Up",
            Self::SwingRight => "Swing Right",
            Self::EmoteAnchor => "Emote Anchor",
            Self::NpcName => "NPC Name Tag",
            Self::ItemName => "Item Name Tag",
            Self::PlayerName => "Player Name Tag",
            Self::PlayerText => "Player Text",
            Self::NpcBalloon => "NPC Speech Balloon",
            Self::PlayerBalloon => "Player Speech Balloon",
            Self::NpcHealth => "NPC Health Bar",
            Self::NpcHealthFill => "NPC Health Bar Fill",
            Self::PlayerHealth => "Player Health Bar",
            Self::PlayerHealthFloor => "Player Health Bar (Floor)",
            Self::PlayerHealthChair => "Player Health Bar (Chair)",
            Self::PlayerHealthFill => "Player Health Bar Fill",
            Self::NpcDamageMiss => "NPC Miss Number",
            Self::NpcDamageDigits => "NPC Damage Digits",
            Self::PlayerDamageMiss => "Player Miss Number",
            Self::PlayerDamageDigits => "Player Damage Digits",
            Self::PlayerDamageFloorMiss => "Player Miss Number (Floor)",
            Self::PlayerDamageFloorDigits => "Player Damage Digits (Floor)",
            Self::PlayerDamageChairMiss => "Player Miss Number (Chair)",
            Self::PlayerDamageChairDigits => "Player Damage Digits (Chair)",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|place| place.key() == key)
    }
}

/// One fixed place value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct PlaceEntry {
    pub id: PlaceId,
    pub x: i32,
    pub y: i32,
}

/// Scalar drawing constants used by labels, swing effects and bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ClientConstant {
    #[default]
    /// `(width - name_width_bias) / 2` centres name tags (`K/Sys_player.cpp:338-347`).
    NameWidthBias,
    /// Player labels sit `2 * gender` pixels higher (`K/Sys_player.cpp:340-344`).
    GenderLabelOffset,
    /// Pixels between damage digits (`K/Gfx_global_npcs.cpp:269-274`).
    DamageDigitStep,
    /// Health bar fill scale: `width = percent * value / 100`
    /// (`HEALTH_BAR_SCALE 0.36`, `K/Sys_players.h:20`).
    HealthBarScalePercent,
    /// Swing effect cell edge in `gfx002` resource 140
    /// (`K/Gfx_interface.cpp:581-588`).
    SwingCellSize,
    /// Swept frame-sheet split threshold (`K/Gfx_effect.cpp:39-62`).
    EffectFrameSplitWidth,
    /// Actor face/emote bubble cell edge (`K/Gfx_interface.cpp:1056-1065`).
    EmoteFrameSize,
    /// Jump lift on frames 0 and 2 (`K/Gfx_global_sprites.cpp:758-760`).
    JumpLiftLow,
    /// Jump lift on frame 1 (`K/Gfx_global_sprites.cpp:762-765`).
    JumpLiftHigh,
}

impl ClientConstant {
    pub const ALL: [Self; 9] = [
        Self::NameWidthBias,
        Self::GenderLabelOffset,
        Self::DamageDigitStep,
        Self::HealthBarScalePercent,
        Self::SwingCellSize,
        Self::EffectFrameSplitWidth,
        Self::EmoteFrameSize,
        Self::JumpLiftLow,
        Self::JumpLiftHigh,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::NameWidthBias => "name_width_bias",
            Self::GenderLabelOffset => "gender_label_offset",
            Self::DamageDigitStep => "damage_digit_step",
            Self::HealthBarScalePercent => "health_bar_scale_percent",
            Self::SwingCellSize => "swing_cell_size",
            Self::EffectFrameSplitWidth => "effect_frame_split_width",
            Self::EmoteFrameSize => "emote_frame_size",
            Self::JumpLiftLow => "jump_lift_low",
            Self::JumpLiftHigh => "jump_lift_high",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::NameWidthBias => "Name Tag Width Bias",
            Self::GenderLabelOffset => "Label Height per Gender",
            Self::DamageDigitStep => "Damage Digit Step",
            Self::HealthBarScalePercent => "Health Bar Scale (Percent)",
            Self::SwingCellSize => "Swing Effect Cell Size",
            Self::EffectFrameSplitWidth => "Effect Frame Split Width",
            Self::EmoteFrameSize => "Emote Frame Size",
            Self::JumpLiftLow => "Jump Lift (Frames 0, 2)",
            Self::JumpLiftHigh => "Jump Lift (Frame 1)",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|constant| constant.key() == key)
    }
}

/// One scalar drawing constant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct ConstantEntry {
    pub id: ClientConstant,
    pub value: i64,
}

/// One ground-gold picture rule (`K/TMainForm.cpp:1663-1674`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct GoldPile {
    /// Smallest stack amount using `graphic` (`0, 2, 100, 10000, 100000`).
    pub min_amount: i64,
    /// Zero-based `gfx023` item graphic id (`134..138`).
    pub graphic: i32,
}

/// Shared default tables for the 0.3.x preset, cheap to clone.
pub fn defaults_03x_shared() -> Arc<ClientTables> {
    static DEFAULT: OnceLock<Arc<ClientTables>> = OnceLock::new();
    DEFAULT
        .get_or_init(|| Arc::new(ClientTables::defaults_03x()))
        .clone()
}

/// Shared default tables for the 0.0.28 preset, cheap to clone.
pub fn defaults_0028_shared() -> Arc<ClientTables> {
    static DEFAULT: OnceLock<Arc<ClientTables>> = OnceLock::new();
    DEFAULT
        .get_or_init(|| Arc::new(ClientTables::defaults_0028()))
        .clone()
}

/// All client drawing values for a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientTables {
    /// Underlying client preset (`0.3.x` or `0.0.28`) for defaults and export.
    pub preset: String,
    pub npc: Vec<NpcGraphic>,
    pub effects: Vec<EffectEntry>,
    pub weapons: Vec<WeaponGraphic>,
    pub hats: Vec<HatGraphic>,
    pub shields: Vec<ShieldGraphic>,
    pub skins: Vec<SkinGraphic>,
    pub poses: Vec<CharacterPoseRow>,
    pub screen: Vec<CharacterScreenRow>,
    pub places: Vec<PlaceEntry>,
    pub constants: Vec<ConstantEntry>,
    pub gold: Vec<GoldPile>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ClientTablesError {
    #[error("unknown client drawing preset `{0}`")]
    UnknownPreset(String),
    #[error("invalid client drawing TOML: {0}")]
    Toml(String),
    #[error("{0}")]
    Value(String),
}

impl ClientTables {
    /// Creates the full default table for a built-in preset.
    pub fn for_preset(preset: &str) -> Result<Self, ClientTablesError> {
        match preset {
            "0.3.x" | "0.3.29K" => Ok(Self::defaults_03x()),
            "0.0.28" => Ok(Self::defaults_0028()),
            other => Err(ClientTablesError::UnknownPreset(other.to_owned())),
        }
    }

    /// Defaults for the 0.3.x preset (the 0.3.29K client).
    pub fn defaults_03x() -> Self {
        let mut tables = Self::empty("0.3.x");
        let see_through = [85u16, 99, 171];
        tables.npc = NPC_DEFAULTS_03X
            .iter()
            .enumerate()
            .map(|(index, entry)| NpcGraphic {
                id: (index + 1) as u16,
                x: entry.x,
                y: entry.y,
                attack_x: entry.attack_x,
                attack_y: entry.attack_y,
                name_height: entry.name_height,
                idle_animation: entry.idle,
                see_through: see_through.contains(&((index + 1) as u16)),
            })
            .collect();
        tables.effects = default_effects();
        tables.weapons = default_weapons();
        tables.hats = default_hats();
        tables.shields = default_shields();
        tables.skins = (0..CLIENT_SKIN_COUNT as u16)
            .map(|skin| SkinGraphic {
                skin,
                extra_body_part: matches!(skin, 8 | 9 | 11),
            })
            .collect();
        tables.poses = default_poses(false);
        tables.screen = default_screen();
        tables.places = default_places(false);
        tables.constants = default_constants();
        tables.gold = default_gold();
        tables
    }

    /// Defaults for the 0.0.28 preset. Drawing tables are identical to 0.3.x
    /// except where 0.0.28 differs (docs/rendering/actors.md §5): NPC graphic
    /// 11 frame offset, the straight-blitted NPC anchor `(32, 40)` and its
    /// BlitClipped health/damage places `(-17,-52)`, `(-12,-79)`, `(-4,-79)`,
    /// floor-sit back shield offset, ranged back shield offsets, and no
    /// kind-skin layers.
    pub fn defaults_0028() -> Self {
        let mut tables = Self::defaults_03x();
        tables.preset = "0.0.28".to_owned();
        if let Some(npc) = tables.npc.get_mut(10) {
            // K/Sys_npcs.cpp:36-44 vs V/Sys_npcs.cpp:42: (0,5) lifts 5 -> y=-5.
            npc.x = 0;
            npc.y = -5;
        }
        for skin in &mut tables.skins {
            skin.extra_body_part = false;
        }
        tables.poses = default_poses(true);
        tables.places = default_places(true);
        tables
    }

    fn empty(preset: &str) -> Self {
        Self {
            preset: preset.to_owned(),
            npc: Vec::new(),
            effects: Vec::new(),
            weapons: Vec::new(),
            hats: Vec::new(),
            shields: Vec::new(),
            skins: Vec::new(),
            poses: Vec::new(),
            screen: Vec::new(),
            places: Vec::new(),
            constants: Vec::new(),
            gold: Vec::new(),
        }
    }

    /// The NPC row for graphic id `1..=240`.
    pub fn npc(&self, id: i64) -> Option<&NpcGraphic> {
        let id = u16::try_from(id).ok()?;
        self.npc.iter().find(|row| row.id == id)
    }

    /// The effect row for a zero-based client effect id (`0..=239`).
    pub fn effect(&self, effect_id: u8) -> Option<&EffectEntry> {
        let id = u16::from(effect_id) + 1;
        self.effects.iter().find(|row| row.id == id)
    }

    /// The weapon row for a dood graphic id `1..=240`.
    pub fn weapon(&self, id: i64) -> Option<&WeaponGraphic> {
        let id = u16::try_from(id).ok()?;
        self.weapons.iter().find(|row| row.id == id)
    }

    /// The hat row for a hat graphic id `1..=240`.
    pub fn hat(&self, id: i64) -> Option<&HatGraphic> {
        let id = u16::try_from(id).ok()?;
        self.hats.iter().find(|row| row.id == id)
    }

    /// The shield row for a shield graphic id `1..=240`.
    pub fn shield(&self, id: i64) -> Option<&ShieldGraphic> {
        let id = u16::try_from(id).ok()?;
        self.shields.iter().find(|row| row.id == id)
    }

    /// The skin row for a zero-based client skin value (`0..=11`).
    pub fn skin(&self, skin: i64) -> Option<&SkinGraphic> {
        let skin = u16::try_from(skin).ok()?;
        self.skins.iter().find(|row| row.skin == skin)
    }

    /// Pose layer offsets for one action, side and gender.
    pub fn pose(
        &self,
        action: PoseAction,
        side: PoseSide,
        gender: PoseGender,
    ) -> Option<&CharacterPoseRow> {
        self.poses
            .iter()
            .find(|row| row.action == action && row.side == side && row.gender == gender)
    }

    /// Screen offset for one action/direction (D4).
    pub fn screen_offset(&self, action: ScreenAction, direction: u8) -> Point {
        self.screen
            .iter()
            .find(|row| row.action == action && row.direction == direction)
            .map_or(Point::ZERO, |row| Point::new(row.x, row.y))
    }

    /// One fixed place value.
    pub fn place(&self, id: PlaceId) -> Point {
        self.places
            .iter()
            .find(|row| row.id == id)
            .map_or(Point::ZERO, |row| Point::new(row.x, row.y))
    }

    /// One scalar constant.
    pub fn constant(&self, id: ClientConstant) -> i64 {
        self.constants
            .iter()
            .find(|row| row.id == id)
            .map_or(0, |row| row.value)
    }

    /// The zero-based `gfx023` graphic id for gold `amount`.
    pub fn gold_graphic(&self, amount: i64) -> i32 {
        let mut selected = self.gold.first().map_or(134, |pile| pile.graphic);
        for pile in &self.gold {
            if amount >= pile.min_amount {
                selected = pile.graphic;
            }
        }
        selected
    }

    /// The `gfx023` resource id for a gold pile of `amount`
    /// (`2 * graphic + 101`; `K/Gfx_mapitems.cpp:83`).
    pub fn gold_ground_graphic(&self, amount: i64) -> u32 {
        let graphic = self.gold_graphic(amount);
        u32::try_from(2 * graphic + 101).unwrap_or(0)
    }
}

fn default_effects() -> Vec<EffectEntry> {
    // `K/Sys_magicmap.cpp:10-228`; ids 0..=33 are constructor-assigned.
    const KNOWN: [(u8, bool, bool, bool, u32, u32); 34] = [
        (0, true, true, true, 4, 2),
        (1, false, false, true, 4, 4),
        (2, false, true, true, 8, 1),
        (3, false, false, true, 8, 1),
        (4, false, false, true, 7, 2),
        (5, false, true, true, 5, 1),
        (6, true, false, false, 4, 4),
        (7, true, false, false, 4, 4),
        (8, true, false, false, 6, 1),
        (9, false, true, true, 5, 1),
        (10, false, false, true, 4, 2),
        (11, false, false, true, 4, 8),
        (12, true, true, false, 4, 3),
        (13, true, true, false, 6, 1),
        (14, false, true, true, 6, 1),
        (15, true, false, true, 4, 3),
        (16, false, true, true, 7, 1),
        (17, false, false, true, 7, 1),
        (18, true, true, true, 4, 2),
        (19, false, true, false, 5, 3),
        (20, false, false, true, 7, 1),
        (21, true, true, false, 5, 4),
        (22, true, true, false, 6, 1),
        (23, true, true, false, 5, 4),
        (24, false, false, true, 4, 2),
        (25, true, true, false, 5, 2),
        (26, true, true, false, 5, 2),
        (27, false, false, true, 4, 1),
        (28, false, false, true, 5, 2),
        (29, true, false, true, 6, 2),
        (30, true, false, true, 15, 1),
        (31, true, true, false, 6, 2),
        (32, true, true, false, 4, 4),
        (33, true, true, false, 5, 1),
    ];
    let known = |id: u8| KNOWN.iter().find(|row| row.0 == id).copied();
    (1..=CLIENT_GRAPHIC_COUNT as u16)
        .map(|id| {
            let effect_id = (id - 1) as u8;
            let (behind, blend, front, frames, loops) = known(effect_id)
                .map_or((false, false, false, 4, 2), |row| {
                    (row.1, row.2, row.3, row.4, row.5)
                });
            let mut character_offsets = Vec::with_capacity(frames as usize);
            let mut npc_offsets = Vec::with_capacity(frames as usize);
            for frame in 0..frames {
                let f = frame as i32;
                // `K/TMainForm.cpp:1797-2245`: byte the offsets are screen
                // deltas, so a client upward subtraction is a negative y.
                let mut offset = match effect_id {
                    13 | 20 | 22 => Point::new(0, -(160 - 30 * f)),
                    17 => Point::new(0, -10 * f),
                    19 => Point::new(0, -12),
                    21 | 23 => Point::new(0, -114),
                    33 => Point::new(0, -44),
                    18 => {
                        let mut point = Point::new(0, -10);
                        match frame {
                            0 => point.x -= 20,
                            1 => point.y += 14,
                            2 => point.x += 20,
                            3 => point.y -= 14,
                            _ => {}
                        }
                        point
                    }
                    _ => Point::ZERO,
                };
                character_offsets.push(offset);
                if matches!(effect_id, 21 | 23) {
                    offset.y = 0;
                }
                npc_offsets.push(offset);
            }
            EffectEntry {
                id,
                behind,
                blend,
                front,
                frames,
                loops,
                character_offsets,
                npc_offsets,
                flicker: matches!(effect_id, 19 | 21 | 23),
            }
        })
        .collect()
}

fn default_weapons() -> Vec<WeaponGraphic> {
    // `K/Sys_weaponmap.cpp:11-65`. Client array index is the raw doll graphic
    // (0..239); row 1 holds raw id 1 and so on; graphic 240 keeps defaults.
    let swing = |id: u16| -> u8 {
        match id {
            24 | 35 | 41 | 47 | 52 | 53 | 54 | 56 | 66 => 1,
            3 | 5 | 12 | 14 | 18 | 19 | 21 | 27 | 28 | 30 | 31 | 32 | 57 => 2,
            1 | 9 | 65 | 67 => 3,
            36 | 37 => 4,
            33 | 34 | 38 | 46 | 51 => 5,
            39 | 40 | 55 => 7,
            44 => 8,
            _ => 0,
        }
    };
    (1..=CLIENT_GRAPHIC_COUNT as u16)
        .map(|id| WeaponGraphic {
            id,
            swing_effect: swing(id),
            ranged: matches!(id, 42 | 43 | 49 | 50 | 58 | 73),
            instrument: matches!(id, 49 | 50),
        })
        .collect()
}

fn default_hats() -> Vec<HatGraphic> {
    (1..=CLIENT_GRAPHIC_COUNT as u16)
        .map(|id| {
            let hair = if matches!(id, 7..=15 | 32 | 33 | 48 | 50) {
                HatHair::OverHat
            } else if matches!(
                id,
                16..=21 | 25 | 26 | 28 | 30 | 31 | 34 | 35 | 36 | 37 | 38 | 40 | 41 | 44 | 46 | 47
            ) {
                HatHair::Hidden
            } else {
                HatHair::Normal
            };
            HatGraphic { id, hair }
        })
        .collect()
}

fn default_shields() -> Vec<ShieldGraphic> {
    (1..=CLIENT_GRAPHIC_COUNT as u16)
        .map(|id| ShieldGraphic {
            id,
            on_back: matches!(id, 10 | 11 | 14 | 15 | 16 | 18 | 19),
        })
        .collect()
}

fn default_poses(v28: bool) -> Vec<CharacterPoseRow> {
    let mut rows = Vec::with_capacity(32);
    for action in PoseAction::ALL {
        for side in PoseSide::ALL {
            for gender in PoseGender::ALL {
                let g = gender.index() as i32;
                let (hair, body, boots, armor, hat, hand_shield, back_item, kind, kind_late) =
                    match (action, side) {
                        (PoseAction::Stand, _) | (PoseAction::Cast, _) => {
                            let body_x = 34;
                            let body_y = if action == PoseAction::Stand {
                                19 + g
                            } else {
                                15 + g
                            };
                            (
                                Point::new(28, 7),
                                Point::new(body_x, body_y),
                                Point::new(26, 56),
                                Point::new(26, 7),
                                Point::new(28, 4),
                                Point::new(19, 34),
                                Point::new(18, 0),
                                Point::new(39, 17 - g),
                                Point::new(39, 17 - g),
                            )
                        }
                        (PoseAction::Walk, side) => {
                            let body_x = if side == PoseSide::Front { 30 - g } else { 30 };
                            (
                                Point::new(28, 8),
                                Point::new(body_x, 19 + g),
                                Point::new(26, 56),
                                Point::new(26, 7),
                                Point::new(28, 5),
                                Point::new(19, 34),
                                Point::new(18, 1),
                                Point::new(39, 17 - g),
                                Point::new(39, 18 - g),
                            )
                        }
                        (PoseAction::Attack1, side) => {
                            let kind_x = 40;
                            let kind_y = if side == PoseSide::Front {
                                18 - g
                            } else {
                                17 - g
                            };
                            (
                                Point::new(28, 7),
                                Point::new(30 - g, 19 + g),
                                Point::new(26, 56),
                                Point::new(26, 7),
                                Point::new(28, 4),
                                Point::new(19, 34),
                                Point::new(18, 0),
                                Point::new(kind_x, kind_y),
                                Point::new(kind_x, kind_y),
                            )
                        }
                        (PoseAction::Attack2, side) => {
                            let hair = if side == PoseSide::Front {
                                Point::new(26, 12 - g)
                            } else {
                                Point::new(26 + 2 * g, 8)
                            };
                            let hat = if side == PoseSide::Front {
                                Point::new(26, 9 - g)
                            } else {
                                Point::new(26 + 2 * g, 5)
                            };
                            let kind_y = if side == PoseSide::Front {
                                18 - g
                            } else {
                                17 - g
                            };
                            (
                                hair,
                                Point::new(32 + g, 19 + g),
                                Point::new(26, 56),
                                Point::new(26, 7),
                                hat,
                                Point::new(19, 34),
                                Point::new(18, 0),
                                Point::new(41, kind_y),
                                Point::new(41, kind_y),
                            )
                        }
                        (PoseAction::Ranged, side) => {
                            let front = side == PoseSide::Front;
                            let hair = if front {
                                Point::new(33 - 2 * g, 6 + g)
                            } else {
                                Point::new(31 - 2 * g, 7)
                            };
                            let boots = if front {
                                Point::new(27 - g, 56)
                            } else {
                                Point::new(27 - 4 * g, 56)
                            };
                            let hat = if front {
                                Point::new(33 - 2 * g, g + 3)
                            } else {
                                Point::new(31 - 2 * g, 4)
                            };
                            let kind = if front {
                                Point::new(43, 16 - g)
                            } else {
                                Point::new(42 - 2 * g, 17 - g)
                            };
                            let back_item = if v28 {
                                Point::new(18, 0)
                            } else if front {
                                Point::new(21, 0)
                            } else {
                                Point::new(21 - 2 * g, 1)
                            };
                            (
                                hair,
                                Point::new(30 - g, 19 + g),
                                boots,
                                Point::new(26, 7),
                                hat,
                                Point::ZERO,
                                back_item,
                                kind,
                                kind,
                            )
                        }
                        (PoseAction::Chair, side) => {
                            let body = if side == PoseSide::Front {
                                Point::new(29 - g, 27 - g)
                            } else {
                                Point::new(28, 27 - g)
                            };
                            let boots = if side == PoseSide::Front {
                                Point::new(26, 55)
                            } else {
                                Point::new(26, 48)
                            };
                            (
                                Point::new(28, 13),
                                body,
                                boots,
                                Point::new(26, 7),
                                Point::new(28, 10),
                                Point::ZERO,
                                Point::new(18, 6),
                                Point::new(39, 23 - g),
                                Point::new(39, 23 - g),
                            )
                        }
                        (PoseAction::Floor, side) => {
                            let front = side == PoseSide::Front;
                            let hair = if front {
                                Point::new(28, 13)
                            } else {
                                Point::new(30 + g, 13)
                            };
                            let body = if front {
                                Point::new(29 - g, 27 - g)
                            } else {
                                Point::new(29, 27 - g)
                            };
                            let boots = if front {
                                Point::new(25 + g, 48 + g)
                            } else {
                                Point::new(27, 41)
                            };
                            let armor = if front {
                                Point::new(25 + g, 7)
                            } else {
                                Point::new(27, 7)
                            };
                            let hat = if front {
                                Point::new(28, 10)
                            } else {
                                Point::new(30 + g, 10)
                            };
                            let back_item = if front || v28 {
                                Point::new(18, 6)
                            } else {
                                Point::new(21, 6)
                            };
                            (
                                hair,
                                body,
                                boots,
                                armor,
                                hat,
                                Point::ZERO,
                                back_item,
                                Point::new(39, 24 - g),
                                Point::new(39, 24 - g),
                            )
                        }
                    };
                rows.push(CharacterPoseRow {
                    action,
                    side,
                    gender,
                    offsets: PoseOffsets {
                        hair,
                        body,
                        boots,
                        armor,
                        hat,
                        hand_shield,
                        back_item,
                        kind,
                        kind_late,
                    },
                });
            }
        }
    }
    rows
}

fn default_screen() -> Vec<CharacterScreenRow> {
    // Directions: Down=0, Left=1, Up=2, Right=3.
    // `K/Gfx_global_sprites.cpp:464-1175`, docs/rendering/actors.md §2.4.
    let rows: [(ScreenAction, [(i32, i32); 4]); 7] = [
        (
            ScreenAction::Stand,
            [(-34, -18), (-34, -18), (-16, -18), (-16, -18)],
        ),
        (
            ScreenAction::MeleeAttack,
            [(-40, -17), (-40, -19), (-10, -19), (-10, -17)],
        ),
        (
            ScreenAction::RangedAttack,
            [(-40, -17), (-38, -18), (-12, -18), (-10, -17)],
        ),
        (
            ScreenAction::WalkBase,
            [(-10, -31), (-10, -7), (-40, -7), (-40, -31)],
        ),
        (ScreenAction::WalkStep, [(-8, 4), (-8, -4), (8, -4), (8, 4)]),
        (
            ScreenAction::SitFloor,
            [(-34, -5), (-34, -2), (-16, -2), (-16, -5)],
        ),
        (
            ScreenAction::SitChair,
            [(-34, -10), (-34, -8), (-16, -8), (-16, -10)],
        ),
    ];
    let mut out = Vec::with_capacity(28);
    for (action, directions) in rows {
        for (direction, (x, y)) in directions.into_iter().enumerate() {
            out.push(CharacterScreenRow {
                action,
                direction: direction as u8,
                x,
                y,
            });
        }
    }
    out
}

fn default_places(v28: bool) -> Vec<PlaceEntry> {
    // Every place is relative to the ground tile's top-left formula
    // `(32x - 32y + scroll_x + 278, 16x + 16y + scroll_y + 134)`. The original
    // clients draw the ground and other clipped pictures through `BlitClipped`,
    // which adds the game view corner `(9, 8)` (`K/Gfx_game.cpp:132-133,410-424`);
    // actors are blitted straight to the offscreen surface. Their relative
    // offsets therefore subtract that corner, while clipped overlays keep the
    // formula value. Player-relative overlays are relative to the character
    // anchor after the same correction. See docs/rendering/actors.md §3.6.
    let mut places = Vec::with_capacity(PlaceId::ALL.len());
    for id in PlaceId::ALL {
        let (x, y) = match id {
            PlaceId::NpcAnchor => {
                // K: TMainForm.cpp:2084-2085 +309,+174, both NPC and ground
                // clipped -> (31,40). V: Gfx_npcs.cpp:66-67 +319,+182 straight,
                // minus the ground's clip corner -> (319-9-278,182-8-134).
                if v28 { (32, 40) } else { (31, 40) }
            }
            // Player screen formula +310,+102 straight (Gfx_global_sprites.cpp:464-465)
            // minus the ground clip corner (278+9, 134+8).
            PlaceId::CharacterAnchor => (23, -40),
            PlaceId::EffectAnchor => (31, -14),
            PlaceId::ItemAnchor => (32, 16),
            PlaceId::SwingAnchor => (-11, -34),
            PlaceId::SwingDown => (0, 0),
            PlaceId::SwingLeft => (-4, -15),
            PlaceId::SwingUp => (32, -15),
            PlaceId::SwingRight => (28, 0),
            PlaceId::EmoteAnchor => (6, -92),
            // Labels are drawn with BlitClipped, so their formula constants are
            // relative to the ground formula (subtract 278,134).
            PlaceId::NpcName => (28, 1),
            PlaceId::ItemName => (28, 1),
            PlaceId::PlayerName => (28, -44),
            PlaceId::PlayerText => (30, -50),
            PlaceId::NpcBalloon => (24, -22),
            PlaceId::PlayerBalloon => (24, -58),
            // Relative to the NPC label point (anchor minus head height). V
            // adds the view clip to the bar but not the NPC, so the old
            // -26,-60 moves by (9,8) to the same place as 0.3.x.
            PlaceId::NpcHealth => (-17, -52),
            PlaceId::NpcHealthFill => (2, 2),
            // Player bars and damage use BlitClipped from screen_x/screen_y,
            // while the character sprite is straight: add the clip corner.
            PlaceId::PlayerHealth => (-9, -17),
            PlaceId::PlayerHealthFloor => (-9, 1),
            PlaceId::PlayerHealthChair => (-9, -4),
            PlaceId::PlayerHealthFill => (2, 2),
            PlaceId::NpcDamageMiss => {
                if v28 {
                    (-12, -79)
                } else {
                    (-13, -81)
                }
            }
            PlaceId::NpcDamageDigits => {
                if v28 {
                    (-4, -79)
                } else {
                    (-4, -82)
                }
            }
            PlaceId::PlayerDamageMiss => (-4, -44),
            PlaceId::PlayerDamageDigits => (4, -44),
            PlaceId::PlayerDamageFloorMiss => (-4, -27),
            PlaceId::PlayerDamageFloorDigits => (4, -27),
            PlaceId::PlayerDamageChairMiss => (-4, -31),
            PlaceId::PlayerDamageChairDigits => (4, -31),
        };
        places.push(PlaceEntry { id, x, y });
    }
    places
}

fn default_constants() -> Vec<ConstantEntry> {
    ClientConstant::ALL
        .into_iter()
        .map(|id| ConstantEntry {
            value: match id {
                ClientConstant::NameWidthBias => 4,
                ClientConstant::GenderLabelOffset => 2,
                ClientConstant::DamageDigitStep => 8,
                ClientConstant::HealthBarScalePercent => 36,
                ClientConstant::SwingCellSize => 58,
                ClientConstant::EffectFrameSplitWidth => 80,
                ClientConstant::EmoteFrameSize => 50,
                ClientConstant::JumpLiftLow => 14,
                ClientConstant::JumpLiftHigh => 22,
            },
            id,
        })
        .collect()
}

fn default_gold() -> Vec<GoldPile> {
    [(0, 134), (2, 135), (100, 136), (10000, 137), (100000, 138)]
        .into_iter()
        .map(|(min_amount, graphic)| GoldPile {
            min_amount,
            graphic,
        })
        .collect()
}

/// The eight groups offered by the export dialog and editor tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ClientCategory {
    Npcs,
    Effects,
    Weapons,
    HatsAndShields,
    Skins,
    CharacterPoses,
    Labels,
    Gold,
}

impl ClientCategory {
    pub const ALL: [Self; 8] = [
        Self::Npcs,
        Self::Effects,
        Self::Weapons,
        Self::HatsAndShields,
        Self::Skins,
        Self::CharacterPoses,
        Self::Labels,
        Self::Gold,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Npcs => "npcs",
            Self::Effects => "effects",
            Self::Weapons => "weapons",
            Self::HatsAndShields => "hats_shields",
            Self::Skins => "skins",
            Self::CharacterPoses => "poses",
            Self::Labels => "labels",
            Self::Gold => "gold",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Npcs => "NPCs",
            Self::Effects => "Effects",
            Self::Weapons => "Weapons",
            Self::HatsAndShields => "Hats and Shields",
            Self::Skins => "Skins",
            Self::CharacterPoses => "Character Poses",
            Self::Labels => "Labels",
            Self::Gold => "Gold",
        }
    }
}

/// The table a walk entry comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ClientGroup {
    Npc,
    Effect,
    Weapon,
    Hat,
    Shield,
    Skin,
    Pose,
    Screen,
    Place,
    Constant,
    Gold,
}

impl ClientGroup {
    pub const ALL: [Self; 11] = [
        Self::Npc,
        Self::Effect,
        Self::Weapon,
        Self::Hat,
        Self::Shield,
        Self::Skin,
        Self::Pose,
        Self::Screen,
        Self::Place,
        Self::Constant,
        Self::Gold,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Npc => "npc",
            Self::Effect => "effect",
            Self::Weapon => "weapon",
            Self::Hat => "hat",
            Self::Shield => "shield",
            Self::Skin => "skin",
            Self::Pose => "character_pose",
            Self::Screen => "character_screen",
            Self::Place => "place",
            Self::Constant => "constant",
            Self::Gold => "gold",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Npc => "NPC Graphics",
            Self::Effect => "Spell Effects",
            Self::Weapon => "Weapon Graphics",
            Self::Hat => "Hat Graphics",
            Self::Shield => "Shield Graphics",
            Self::Skin => "Skins",
            Self::Pose => "Character Poses",
            Self::Screen => "Character Positions",
            Self::Place => "Fixed Places",
            Self::Constant => "Drawing Constants",
            Self::Gold => "Gold Piles",
        }
    }

    /// Whether rows are indexed by a one-based graphic id.
    pub const fn is_graphic(self) -> bool {
        matches!(
            self,
            Self::Npc | Self::Effect | Self::Weapon | Self::Hat | Self::Shield
        )
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|group| group.key() == key)
    }
}

/// A scalar value in a walk entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldValue {
    Int(i64),
    Bool(bool),
}

impl FieldValue {
    pub fn as_i64(self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(value),
            Self::Bool(_) => None,
        }
    }

    pub fn as_bool(self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(value),
            Self::Int(_) => None,
        }
    }
}

/// One named scalar field in a walk entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalkField {
    pub key: String,
    pub value: FieldValue,
}

/// One row emitted by the common walk over [`ClientTables`]. Every exporter
/// consumes these entries so no format can miss a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalkEntry {
    pub group: ClientGroup,
    pub category: ClientCategory,
    /// Section key for INI/JSON/TOML, for example `11` or `stand.front.female`.
    pub key: String,
    /// One-based graphic id (or gold row number) when the row has one.
    pub id: Option<i64>,
    /// String key components written as fields in project TOML.
    pub tags: Vec<(&'static str, String)>,
    pub fields: Vec<WalkField>,
}

impl WalkEntry {
    pub fn field(&self, key: &str) -> Option<FieldValue> {
        self.fields
            .iter()
            .find(|field| field.key == key)
            .map(|field| field.value)
    }

    pub fn field_i64(&self, key: &str) -> Option<i64> {
        self.field(key).and_then(FieldValue::as_i64)
    }

    pub fn field_bool(&self, key: &str) -> Option<bool> {
        self.field(key).and_then(FieldValue::as_bool)
    }

    pub fn int_field(key: &str, value: i64) -> WalkField {
        WalkField {
            key: key.to_owned(),
            value: FieldValue::Int(value),
        }
    }

    pub fn bool_field(key: &str, value: bool) -> WalkField {
        WalkField {
            key: key.to_owned(),
            value: FieldValue::Bool(value),
        }
    }

    pub fn same_values(&self, other: &WalkEntry) -> bool {
        self.fields == other.fields
    }
}

fn place_category(id: PlaceId) -> ClientCategory {
    match id {
        PlaceId::NpcAnchor => ClientCategory::Npcs,
        PlaceId::EffectAnchor => ClientCategory::Effects,
        PlaceId::SwingAnchor
        | PlaceId::SwingDown
        | PlaceId::SwingLeft
        | PlaceId::SwingUp
        | PlaceId::SwingRight => ClientCategory::Weapons,
        PlaceId::CharacterAnchor => ClientCategory::CharacterPoses,
        PlaceId::ItemAnchor => ClientCategory::Gold,
        PlaceId::EmoteAnchor
        | PlaceId::NpcName
        | PlaceId::ItemName
        | PlaceId::PlayerName
        | PlaceId::PlayerText
        | PlaceId::NpcBalloon
        | PlaceId::PlayerBalloon
        | PlaceId::NpcHealth
        | PlaceId::NpcHealthFill
        | PlaceId::PlayerHealth
        | PlaceId::PlayerHealthFloor
        | PlaceId::PlayerHealthChair
        | PlaceId::PlayerHealthFill
        | PlaceId::NpcDamageMiss
        | PlaceId::NpcDamageDigits
        | PlaceId::PlayerDamageMiss
        | PlaceId::PlayerDamageDigits
        | PlaceId::PlayerDamageFloorMiss
        | PlaceId::PlayerDamageFloorDigits
        | PlaceId::PlayerDamageChairMiss
        | PlaceId::PlayerDamageChairDigits => ClientCategory::Labels,
    }
}

fn constant_category(id: ClientConstant) -> ClientCategory {
    match id {
        ClientConstant::SwingCellSize => ClientCategory::Weapons,
        ClientConstant::EffectFrameSplitWidth => ClientCategory::Effects,
        ClientConstant::JumpLiftLow | ClientConstant::JumpLiftHigh => {
            ClientCategory::CharacterPoses
        }
        ClientConstant::NameWidthBias
        | ClientConstant::GenderLabelOffset
        | ClientConstant::DamageDigitStep
        | ClientConstant::HealthBarScalePercent
        | ClientConstant::EmoteFrameSize => ClientCategory::Labels,
    }
}

impl ClientTables {
    /// One common walk over every value in the table, in stable canonical
    /// order. All five export formats and the project TOML writer use this.
    pub fn walk_entries(&self) -> Vec<WalkEntry> {
        let mut entries = Vec::new();
        for npc in &self.npc {
            entries.push(WalkEntry {
                group: ClientGroup::Npc,
                category: ClientCategory::Npcs,
                key: npc.id.to_string(),
                id: Some(i64::from(npc.id)),
                tags: Vec::new(),
                fields: vec![
                    WalkEntry::int_field("x", i64::from(npc.x)),
                    WalkEntry::int_field("y", i64::from(npc.y)),
                    WalkEntry::int_field("attack_x", i64::from(npc.attack_x)),
                    WalkEntry::int_field("attack_y", i64::from(npc.attack_y)),
                    WalkEntry::int_field("name_height", i64::from(npc.name_height)),
                    WalkEntry::bool_field("idle_animation", npc.idle_animation),
                    WalkEntry::bool_field("see_through", npc.see_through),
                ],
            });
        }
        for effect in &self.effects {
            let mut fields = vec![
                WalkEntry::bool_field("behind", effect.behind),
                WalkEntry::bool_field("blend", effect.blend),
                WalkEntry::bool_field("front", effect.front),
                WalkEntry::int_field("frames", i64::from(effect.frames)),
                WalkEntry::int_field("loops", i64::from(effect.loops)),
                WalkEntry::bool_field("flicker", effect.flicker),
            ];
            for index in 0..effect.frames as usize {
                let character = effect
                    .character_offsets
                    .get(index)
                    .copied()
                    .unwrap_or_default();
                let npc = effect.npc_offsets.get(index).copied().unwrap_or_default();
                fields.push(WalkEntry::int_field(
                    &format!("character_{index}_x"),
                    i64::from(character.x),
                ));
                fields.push(WalkEntry::int_field(
                    &format!("character_{index}_y"),
                    i64::from(character.y),
                ));
                fields.push(WalkEntry::int_field(
                    &format!("npc_{index}_x"),
                    i64::from(npc.x),
                ));
                fields.push(WalkEntry::int_field(
                    &format!("npc_{index}_y"),
                    i64::from(npc.y),
                ));
            }
            entries.push(WalkEntry {
                group: ClientGroup::Effect,
                category: ClientCategory::Effects,
                key: effect.id.to_string(),
                id: Some(i64::from(effect.id)),
                tags: Vec::new(),
                fields,
            });
        }
        for weapon in &self.weapons {
            entries.push(WalkEntry {
                group: ClientGroup::Weapon,
                category: ClientCategory::Weapons,
                key: weapon.id.to_string(),
                id: Some(i64::from(weapon.id)),
                tags: Vec::new(),
                fields: vec![
                    WalkEntry::int_field("swing_effect", i64::from(weapon.swing_effect)),
                    WalkEntry::bool_field("ranged", weapon.ranged),
                    WalkEntry::bool_field("instrument", weapon.instrument),
                ],
            });
        }
        for hat in &self.hats {
            entries.push(WalkEntry {
                group: ClientGroup::Hat,
                category: ClientCategory::HatsAndShields,
                key: hat.id.to_string(),
                id: Some(i64::from(hat.id)),
                tags: Vec::new(),
                fields: vec![WalkEntry::int_field("hair", hat.hair.code())],
            });
        }
        for shield in &self.shields {
            entries.push(WalkEntry {
                group: ClientGroup::Shield,
                category: ClientCategory::HatsAndShields,
                key: shield.id.to_string(),
                id: Some(i64::from(shield.id)),
                tags: Vec::new(),
                fields: vec![WalkEntry::bool_field("on_back", shield.on_back)],
            });
        }
        for skin in &self.skins {
            entries.push(WalkEntry {
                group: ClientGroup::Skin,
                category: ClientCategory::Skins,
                key: skin.skin.to_string(),
                id: Some(i64::from(skin.skin)),
                tags: Vec::new(),
                fields: vec![WalkEntry::bool_field(
                    "extra_body_part",
                    skin.extra_body_part,
                )],
            });
        }
        for pose in &self.poses {
            entries.push(WalkEntry {
                group: ClientGroup::Pose,
                category: ClientCategory::CharacterPoses,
                key: format!(
                    "{}.{}.{}",
                    pose.action.key(),
                    pose.side.key(),
                    pose.gender.key()
                ),
                id: None,
                tags: vec![
                    ("action", pose.action.key().to_owned()),
                    ("side", pose.side.key().to_owned()),
                    ("gender", pose.gender.key().to_owned()),
                ],
                fields: pose_fields(&pose.offsets),
            });
        }
        for row in &self.screen {
            let direction = DIRECTION_KEYS
                .get(row.direction as usize)
                .copied()
                .unwrap_or("down");
            entries.push(WalkEntry {
                group: ClientGroup::Screen,
                category: ClientCategory::CharacterPoses,
                key: format!("{}.{}", row.action.key(), direction),
                id: None,
                tags: vec![
                    ("action", row.action.key().to_owned()),
                    ("direction", direction.to_owned()),
                ],
                fields: vec![
                    WalkEntry::int_field("x", i64::from(row.x)),
                    WalkEntry::int_field("y", i64::from(row.y)),
                ],
            });
        }
        for place in &self.places {
            entries.push(WalkEntry {
                group: ClientGroup::Place,
                category: place_category(place.id),
                key: place.id.key().to_owned(),
                id: None,
                tags: vec![("name", place.id.key().to_owned())],
                fields: vec![
                    WalkEntry::int_field("x", i64::from(place.x)),
                    WalkEntry::int_field("y", i64::from(place.y)),
                ],
            });
        }
        for constant in &self.constants {
            entries.push(WalkEntry {
                group: ClientGroup::Constant,
                category: constant_category(constant.id),
                key: constant.id.key().to_owned(),
                id: None,
                tags: vec![("name", constant.id.key().to_owned())],
                fields: vec![WalkEntry::int_field("value", constant.value)],
            });
        }
        for (index, pile) in self.gold.iter().enumerate() {
            entries.push(WalkEntry {
                group: ClientGroup::Gold,
                category: ClientCategory::Gold,
                key: (index + 1).to_string(),
                id: Some((index + 1) as i64),
                tags: Vec::new(),
                fields: vec![
                    WalkEntry::int_field("min_amount", pile.min_amount),
                    WalkEntry::int_field("graphic", i64::from(pile.graphic)),
                ],
            });
        }
        entries
    }

    /// Whether a field is a directional position in the validation range.
    pub fn position_field_key(key: &str) -> bool {
        key == "x"
            || key == "y"
            || key == "name_height"
            || key == "attack_x"
            || key == "attack_y"
            || key.ends_with("_x")
            || key.ends_with("_y")
    }
}

fn pose_fields(offsets: &PoseOffsets) -> Vec<WalkField> {
    let point = |name: &str, point: Point| {
        vec![
            WalkEntry::int_field(&format!("{name}_x"), i64::from(point.x)),
            WalkEntry::int_field(&format!("{name}_y"), i64::from(point.y)),
        ]
    };
    let mut fields = Vec::new();
    for (name, value) in [
        ("hair", offsets.hair),
        ("body", offsets.body),
        ("boots", offsets.boots),
        ("armor", offsets.armor),
        ("hat", offsets.hat),
        ("hand_shield", offsets.hand_shield),
        ("back_item", offsets.back_item),
        ("kind", offsets.kind),
        ("kind_late", offsets.kind_late),
    ] {
        fields.extend(point(name, value));
    }
    fields
}

fn toml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 || ch == '\u{7f}' => {
                let _ = write!(out, "\\u{:04X}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn toml_scalar(value: FieldValue) -> String {
    match value {
        FieldValue::Int(value) => value.to_string(),
        FieldValue::Bool(value) => value.to_string(),
    }
}

/// Canonical header comment shared by the project file and export TOML.
pub fn client_tables_header(preset: &str) -> String {
    let mut out = String::new();
    out.push_str("# EO Studio client drawing tables.\n");
    let _ = writeln!(out, "# Preset: {preset}");
    out.push_str("# Units: pixels; x grows right and y grows down as the player sees them.\n");
    out.push_str("# Directions: down=0, left=1, up=2, right=3.\n");
    out.push_str("# Graphic ids count from 1; character skin values count from 0.\n");
    out
}

impl ClientTables {
    /// Canonical `gfx/client_tables.toml` text. Every value is written out in
    /// stable group and field order, one line per graphic or row.
    pub fn to_toml(&self) -> String {
        let entries = self.walk_entries();
        let mut out = client_tables_header(&self.preset);
        let _ = writeln!(out, "version = {CLIENT_TABLES_FORMAT_VERSION}");
        let _ = writeln!(out, "preset = {}", toml_escape(&self.preset));
        for group in ClientGroup::ALL {
            let rows: Vec<&WalkEntry> = entries
                .iter()
                .filter(|entry| entry.group == group)
                .collect();
            let _ = writeln!(out);
            let _ = writeln!(out, "{} = [", group.key());
            for entry in rows {
                let mut parts = Vec::new();
                if let Some(id) = entry.id {
                    parts.push(format!("id = {id}"));
                }
                for (tag, value) in &entry.tags {
                    parts.push(format!("{tag} = {}", toml_escape(value)));
                }
                for field in &entry.fields {
                    parts.push(format!("{} = {}", field.key, toml_scalar(field.value)));
                }
                let _ = writeln!(out, "  {{ {} }},", parts.join(", "));
            }
            out.push_str("]\n");
        }
        out
    }

    /// Parses canonical `gfx/client_tables.toml` text.
    pub fn from_toml(text: &str) -> Result<Self, ClientTablesError> {
        let value: toml::Value =
            toml::from_str(text).map_err(|error| ClientTablesError::Toml(error.to_string()))?;
        let table = value
            .as_table()
            .ok_or_else(|| ClientTablesError::Toml("expected a TOML table".to_owned()))?;
        let version = table
            .get("version")
            .and_then(toml::Value::as_integer)
            .ok_or_else(|| ClientTablesError::Value("missing integer `version`".to_owned()))?;
        if version != i64::from(CLIENT_TABLES_FORMAT_VERSION) {
            return Err(ClientTablesError::Value(format!(
                "unsupported client drawing format version {version}"
            )));
        }
        let preset = table
            .get("preset")
            .and_then(toml::Value::as_str)
            .unwrap_or("0.3.x")
            .to_owned();
        if !matches!(preset.as_str(), "0.3.x" | "0.0.28") {
            return Err(ClientTablesError::Value(format!(
                "unknown client drawing preset `{preset}`"
            )));
        }
        let rows = |group: ClientGroup| -> Result<Vec<&toml::value::Table>, ClientTablesError> {
            let key = group.key();
            let array = table
                .get(key)
                .and_then(toml::Value::as_array)
                .ok_or_else(|| ClientTablesError::Value(format!("missing array `{key}`")))?;
            let mut out = Vec::with_capacity(array.len());
            for (index, value) in array.iter().enumerate() {
                let row = value.as_table().ok_or_else(|| {
                    ClientTablesError::Value(format!("{key}[{index}] is not a table"))
                })?;
                out.push(row);
            }
            Ok(out)
        };
        let row_ctx = |group: ClientGroup, index: usize| -> String {
            let key = group.key();
            format!("{key}[{index}]")
        };
        let get_int =
            |row: &toml::value::Table, key: &str, ctx: &str| -> Result<i64, ClientTablesError> {
                let value = row
                    .get(key)
                    .ok_or_else(|| ClientTablesError::Value(format!("{ctx}: missing `{key}`")))?;
                if let Some(value) = value.as_integer() {
                    return Ok(value);
                }
                if let Some(value) = value.as_bool() {
                    return Ok(i64::from(value));
                }
                Err(ClientTablesError::Value(format!(
                    "{ctx}: `{key}` must be an integer"
                )))
            };
        let get_bool =
            |row: &toml::value::Table, key: &str, ctx: &str| -> Result<bool, ClientTablesError> {
                let value = row
                    .get(key)
                    .ok_or_else(|| ClientTablesError::Value(format!("{ctx}: missing `{key}`")))?;
                value.as_bool().ok_or_else(|| {
                    ClientTablesError::Value(format!("{ctx}: `{key}` must be true or false"))
                })
            };
        let get_i32 =
            |row: &toml::value::Table, key: &str, ctx: &str| -> Result<i32, ClientTablesError> {
                let value = get_int(row, key, ctx)?;
                i32::try_from(value).map_err(|_| {
                    ClientTablesError::Value(format!("{ctx}: `{key}` is out of range"))
                })
            };
        let check_known = |row: &toml::value::Table,
                           allowed: &[&str],
                           ctx: &str|
         -> Result<(), ClientTablesError> {
            for key in row.keys() {
                if !allowed.contains(&key.as_str()) {
                    return Err(ClientTablesError::Value(format!(
                        "{ctx}: unknown field `{key}`"
                    )));
                }
            }
            Ok(())
        };
        let mut out = ClientTables::empty(&preset);
        for (index, row) in rows(ClientGroup::Npc)?.into_iter().enumerate() {
            let ctx = row_ctx(ClientGroup::Npc, index);
            check_known(
                row,
                &[
                    "id",
                    "x",
                    "y",
                    "attack_x",
                    "attack_y",
                    "name_height",
                    "idle_animation",
                    "see_through",
                ],
                &ctx,
            )?;
            let id = get_int(row, "id", &ctx)?;
            out.npc.push(NpcGraphic {
                id: u16::try_from(id)
                    .map_err(|_| ClientTablesError::Value(format!("{ctx}: bad id")))?,
                x: get_i32(row, "x", &ctx)?,
                y: get_i32(row, "y", &ctx)?,
                attack_x: get_i32(row, "attack_x", &ctx)?,
                attack_y: get_i32(row, "attack_y", &ctx)?,
                name_height: get_i32(row, "name_height", &ctx)?,
                idle_animation: get_bool(row, "idle_animation", &ctx)?,
                see_through: get_bool(row, "see_through", &ctx)?,
            });
        }
        for (index, row) in rows(ClientGroup::Effect)?.into_iter().enumerate() {
            let ctx = row_ctx(ClientGroup::Effect, index);
            let id = get_int(row, "id", &ctx)?;
            let frames = get_int(row, "frames", &ctx)?;
            if !(1..=240).contains(&frames) {
                return Err(ClientTablesError::Value(format!(
                    "{ctx}: frames must be between 1 and 240"
                )));
            }
            let loops = get_int(row, "loops", &ctx)?;
            let mut allowed = vec![
                "id".to_owned(),
                "behind".to_owned(),
                "blend".to_owned(),
                "front".to_owned(),
                "frames".to_owned(),
                "loops".to_owned(),
                "flicker".to_owned(),
            ];
            let mut character_offsets = Vec::with_capacity(frames as usize);
            let mut npc_offsets = Vec::with_capacity(frames as usize);
            for frame in 0..frames as usize {
                for prefix in ["character", "npc"] {
                    for axis in ["x", "y"] {
                        let key = format!("{prefix}_{frame}_{axis}");
                        allowed.push(key);
                    }
                }
                character_offsets.push(Point::new(
                    get_i32(row, &format!("character_{frame}_x"), &ctx)?,
                    get_i32(row, &format!("character_{frame}_y"), &ctx)?,
                ));
                npc_offsets.push(Point::new(
                    get_i32(row, &format!("npc_{frame}_x"), &ctx)?,
                    get_i32(row, &format!("npc_{frame}_y"), &ctx)?,
                ));
            }
            let allowed_refs: Vec<&str> = allowed.iter().map(String::as_str).collect();
            check_known(row, &allowed_refs, &ctx)?;
            out.effects.push(EffectEntry {
                id: u16::try_from(id)
                    .map_err(|_| ClientTablesError::Value(format!("{ctx}: bad id")))?,
                behind: get_bool(row, "behind", &ctx)?,
                blend: get_bool(row, "blend", &ctx)?,
                front: get_bool(row, "front", &ctx)?,
                frames: frames as u32,
                loops: u32::try_from(loops)
                    .map_err(|_| ClientTablesError::Value(format!("{ctx}: bad loops")))?,
                character_offsets,
                npc_offsets,
                flicker: get_bool(row, "flicker", &ctx)?,
            });
        }
        for (index, row) in rows(ClientGroup::Weapon)?.into_iter().enumerate() {
            let ctx = row_ctx(ClientGroup::Weapon, index);
            check_known(row, &["id", "swing_effect", "ranged", "instrument"], &ctx)?;
            let id = get_int(row, "id", &ctx)?;
            out.weapons.push(WeaponGraphic {
                id: u16::try_from(id)
                    .map_err(|_| ClientTablesError::Value(format!("{ctx}: bad id")))?,
                swing_effect: u8::try_from(get_int(row, "swing_effect", &ctx)?)
                    .map_err(|_| ClientTablesError::Value(format!("{ctx}: bad swing_effect")))?,
                ranged: get_bool(row, "ranged", &ctx)?,
                instrument: get_bool(row, "instrument", &ctx)?,
            });
        }
        for (index, row) in rows(ClientGroup::Hat)?.into_iter().enumerate() {
            let ctx = row_ctx(ClientGroup::Hat, index);
            check_known(row, &["id", "hair"], &ctx)?;
            let id = get_int(row, "id", &ctx)?;
            out.hats.push(HatGraphic {
                id: u16::try_from(id)
                    .map_err(|_| ClientTablesError::Value(format!("{ctx}: bad id")))?,
                hair: HatHair::from_code(get_int(row, "hair", &ctx)?).ok_or_else(|| {
                    ClientTablesError::Value(format!("{ctx}: `hair` must be 0, 1 or 2"))
                })?,
            });
        }
        for (index, row) in rows(ClientGroup::Shield)?.into_iter().enumerate() {
            let ctx = row_ctx(ClientGroup::Shield, index);
            check_known(row, &["id", "on_back"], &ctx)?;
            let id = get_int(row, "id", &ctx)?;
            out.shields.push(ShieldGraphic {
                id: u16::try_from(id)
                    .map_err(|_| ClientTablesError::Value(format!("{ctx}: bad id")))?,
                on_back: get_bool(row, "on_back", &ctx)?,
            });
        }
        for (index, row) in rows(ClientGroup::Skin)?.into_iter().enumerate() {
            let ctx = row_ctx(ClientGroup::Skin, index);
            check_known(row, &["id", "extra_body_part"], &ctx)?;
            let skin = get_int(row, "id", &ctx)?;
            out.skins.push(SkinGraphic {
                skin: u16::try_from(skin)
                    .map_err(|_| ClientTablesError::Value(format!("{ctx}: bad skin id")))?,
                extra_body_part: get_bool(row, "extra_body_part", &ctx)?,
            });
        }
        let mut pose_fields_allowed: Vec<String> =
            vec!["action".to_owned(), "side".to_owned(), "gender".to_owned()];
        for name in [
            "hair",
            "body",
            "boots",
            "armor",
            "hat",
            "hand_shield",
            "back_item",
            "kind",
            "kind_late",
        ] {
            for axis in ["x", "y"] {
                pose_fields_allowed.push(format!("{name}_{axis}"));
            }
        }
        let pose_allowed_refs: Vec<&str> = pose_fields_allowed.iter().map(String::as_str).collect();
        for (index, row) in rows(ClientGroup::Pose)?.into_iter().enumerate() {
            let ctx = row_ctx(ClientGroup::Pose, index);
            check_known(row, &pose_allowed_refs, &ctx)?;
            let action = row
                .get("action")
                .and_then(toml::Value::as_str)
                .and_then(PoseAction::from_key)
                .ok_or_else(|| ClientTablesError::Value(format!("{ctx}: bad action")))?;
            let side = row
                .get("side")
                .and_then(toml::Value::as_str)
                .and_then(PoseSide::from_key)
                .ok_or_else(|| ClientTablesError::Value(format!("{ctx}: bad side")))?;
            let gender = row
                .get("gender")
                .and_then(toml::Value::as_str)
                .and_then(PoseGender::from_key)
                .ok_or_else(|| ClientTablesError::Value(format!("{ctx}: bad gender")))?;
            let point = |name: &str| -> Result<Point, ClientTablesError> {
                Ok(Point::new(
                    get_i32(row, &format!("{name}_x"), &ctx)?,
                    get_i32(row, &format!("{name}_y"), &ctx)?,
                ))
            };
            out.poses.push(CharacterPoseRow {
                action,
                side,
                gender,
                offsets: PoseOffsets {
                    hair: point("hair")?,
                    body: point("body")?,
                    boots: point("boots")?,
                    armor: point("armor")?,
                    hat: point("hat")?,
                    hand_shield: point("hand_shield")?,
                    back_item: point("back_item")?,
                    kind: point("kind")?,
                    kind_late: point("kind_late")?,
                },
            });
        }
        for (index, row) in rows(ClientGroup::Screen)?.into_iter().enumerate() {
            let ctx = row_ctx(ClientGroup::Screen, index);
            check_known(row, &["action", "direction", "x", "y"], &ctx)?;
            let action = row
                .get("action")
                .and_then(toml::Value::as_str)
                .and_then(ScreenAction::from_key)
                .ok_or_else(|| ClientTablesError::Value(format!("{ctx}: bad action")))?;
            let direction_key = row
                .get("direction")
                .and_then(toml::Value::as_str)
                .ok_or_else(|| ClientTablesError::Value(format!("{ctx}: missing `direction`")))?;
            let direction = DIRECTION_KEYS
                .iter()
                .position(|key| *key == direction_key)
                .ok_or_else(|| ClientTablesError::Value(format!("{ctx}: bad direction")))?;
            out.screen.push(CharacterScreenRow {
                action,
                direction: direction as u8,
                x: get_i32(row, "x", &ctx)?,
                y: get_i32(row, "y", &ctx)?,
            });
        }
        for (index, row) in rows(ClientGroup::Place)?.into_iter().enumerate() {
            let ctx = row_ctx(ClientGroup::Place, index);
            check_known(row, &["name", "x", "y"], &ctx)?;
            let name = row
                .get("name")
                .and_then(toml::Value::as_str)
                .ok_or_else(|| ClientTablesError::Value(format!("{ctx}: missing `name`")))?;
            let id = PlaceId::from_key(name).ok_or_else(|| {
                ClientTablesError::Value(format!("{ctx}: unknown place `{name}`"))
            })?;
            out.places.push(PlaceEntry {
                id,
                x: get_i32(row, "x", &ctx)?,
                y: get_i32(row, "y", &ctx)?,
            });
        }
        for (index, row) in rows(ClientGroup::Constant)?.into_iter().enumerate() {
            let ctx = row_ctx(ClientGroup::Constant, index);
            check_known(row, &["name", "value"], &ctx)?;
            let name = row
                .get("name")
                .and_then(toml::Value::as_str)
                .ok_or_else(|| ClientTablesError::Value(format!("{ctx}: missing `name`")))?;
            let id = ClientConstant::from_key(name).ok_or_else(|| {
                ClientTablesError::Value(format!("{ctx}: unknown constant `{name}`"))
            })?;
            out.constants.push(ConstantEntry {
                id,
                value: get_int(row, "value", &ctx)?,
            });
        }
        for (index, row) in rows(ClientGroup::Gold)?.into_iter().enumerate() {
            let ctx = row_ctx(ClientGroup::Gold, index);
            check_known(row, &["id", "min_amount", "graphic"], &ctx)?;
            out.gold.push(GoldPile {
                min_amount: get_int(row, "min_amount", &ctx)?,
                graphic: get_i32(row, "graphic", &ctx)?,
            });
        }
        Ok(out)
    }
}

impl ClientTables {
    /// Finds a walked entry by group and key (for example `npc`/`11`).
    pub fn entry(&self, group: ClientGroup, key: &str) -> Option<WalkEntry> {
        self.walk_entries()
            .into_iter()
            .find(|entry| entry.group == group && entry.key == key)
    }

    /// One field value in a walked entry.
    pub fn field_value(&self, group: ClientGroup, key: &str, field: &str) -> Option<FieldValue> {
        match group {
            ClientGroup::Npc => {
                let id = key.parse::<u16>().ok()?;
                let row = self.npc.iter().find(|row| row.id == id)?;
                Some(match field {
                    "x" => FieldValue::Int(i64::from(row.x)),
                    "y" => FieldValue::Int(i64::from(row.y)),
                    "attack_x" => FieldValue::Int(i64::from(row.attack_x)),
                    "attack_y" => FieldValue::Int(i64::from(row.attack_y)),
                    "name_height" => FieldValue::Int(i64::from(row.name_height)),
                    "idle_animation" => FieldValue::Bool(row.idle_animation),
                    "see_through" => FieldValue::Bool(row.see_through),
                    _ => return None,
                })
            }
            ClientGroup::Effect => {
                let id = key.parse::<u16>().ok()?;
                let row = self.effects.iter().find(|row| row.id == id)?;
                if let Some(value) = match field {
                    "behind" => Some(FieldValue::Bool(row.behind)),
                    "blend" => Some(FieldValue::Bool(row.blend)),
                    "front" => Some(FieldValue::Bool(row.front)),
                    "frames" => Some(FieldValue::Int(i64::from(row.frames))),
                    "loops" => Some(FieldValue::Int(i64::from(row.loops))),
                    "flicker" => Some(FieldValue::Bool(row.flicker)),
                    _ => None,
                } {
                    return Some(value);
                }
                if let Some(index) = field
                    .strip_prefix("character_")
                    .and_then(|rest| rest.strip_suffix("_x"))
                    .and_then(|index| index.parse::<usize>().ok())
                {
                    return Some(FieldValue::Int(i64::from(
                        row.character_offsets
                            .get(index)
                            .copied()
                            .unwrap_or_default()
                            .x,
                    )));
                }
                if let Some(index) = field
                    .strip_prefix("character_")
                    .and_then(|rest| rest.strip_suffix("_y"))
                    .and_then(|index| index.parse::<usize>().ok())
                {
                    return Some(FieldValue::Int(i64::from(
                        row.character_offsets
                            .get(index)
                            .copied()
                            .unwrap_or_default()
                            .y,
                    )));
                }
                if let Some(index) = field
                    .strip_prefix("npc_")
                    .and_then(|rest| rest.strip_suffix("_x"))
                    .and_then(|index| index.parse::<usize>().ok())
                {
                    return Some(FieldValue::Int(i64::from(
                        row.npc_offsets.get(index).copied().unwrap_or_default().x,
                    )));
                }
                if let Some(index) = field
                    .strip_prefix("npc_")
                    .and_then(|rest| rest.strip_suffix("_y"))
                    .and_then(|index| index.parse::<usize>().ok())
                {
                    return Some(FieldValue::Int(i64::from(
                        row.npc_offsets.get(index).copied().unwrap_or_default().y,
                    )));
                }
                None
            }
            ClientGroup::Weapon => {
                let id = key.parse::<u16>().ok()?;
                let row = self.weapons.iter().find(|row| row.id == id)?;
                Some(match field {
                    "swing_effect" => FieldValue::Int(i64::from(row.swing_effect)),
                    "ranged" => FieldValue::Bool(row.ranged),
                    "instrument" => FieldValue::Bool(row.instrument),
                    _ => return None,
                })
            }
            ClientGroup::Hat => {
                let id = key.parse::<u16>().ok()?;
                let row = self.hats.iter().find(|row| row.id == id)?;
                (field == "hair").then(|| FieldValue::Int(row.hair.code()))
            }
            ClientGroup::Shield => {
                let id = key.parse::<u16>().ok()?;
                let row = self.shields.iter().find(|row| row.id == id)?;
                (field == "on_back").then_some(FieldValue::Bool(row.on_back))
            }
            ClientGroup::Skin => {
                let skin = key.parse::<u16>().ok()?;
                let row = self.skins.iter().find(|row| row.skin == skin)?;
                (field == "extra_body_part").then_some(FieldValue::Bool(row.extra_body_part))
            }
            ClientGroup::Pose => {
                let mut parts = key.split('.');
                let action = parts.next().and_then(PoseAction::from_key)?;
                let side = parts.next().and_then(PoseSide::from_key)?;
                let gender = parts.next().and_then(PoseGender::from_key)?;
                let row = self
                    .poses
                    .iter()
                    .find(|row| row.action == action && row.side == side && row.gender == gender)?;
                let (layer, axis) = field.rsplit_once('_')?;
                let point = match layer {
                    "hair" => row.offsets.hair,
                    "body" => row.offsets.body,
                    "boots" => row.offsets.boots,
                    "armor" => row.offsets.armor,
                    "hat" => row.offsets.hat,
                    "hand_shield" => row.offsets.hand_shield,
                    "back_item" => row.offsets.back_item,
                    "kind" => row.offsets.kind,
                    "kind_late" => row.offsets.kind_late,
                    _ => return None,
                };
                match axis {
                    "x" => Some(FieldValue::Int(i64::from(point.x))),
                    "y" => Some(FieldValue::Int(i64::from(point.y))),
                    _ => None,
                }
            }
            ClientGroup::Screen => {
                let mut parts = key.split('.');
                let action = parts.next().and_then(ScreenAction::from_key)?;
                let direction = parts
                    .next()
                    .and_then(|dir| DIRECTION_KEYS.iter().position(|key| *key == dir))?;
                let row = self
                    .screen
                    .iter()
                    .find(|row| row.action == action && row.direction as usize == direction)?;
                match field {
                    "x" => Some(FieldValue::Int(i64::from(row.x))),
                    "y" => Some(FieldValue::Int(i64::from(row.y))),
                    _ => None,
                }
            }
            ClientGroup::Place => {
                let id = PlaceId::from_key(key)?;
                let row = self.places.iter().find(|row| row.id == id)?;
                match field {
                    "x" => Some(FieldValue::Int(i64::from(row.x))),
                    "y" => Some(FieldValue::Int(i64::from(row.y))),
                    _ => None,
                }
            }
            ClientGroup::Constant => {
                let id = ClientConstant::from_key(key)?;
                let row = self.constants.iter().find(|row| row.id == id)?;
                (field == "value").then_some(FieldValue::Int(row.value))
            }
            ClientGroup::Gold => {
                let index = key.parse::<usize>().ok()?.checked_sub(1)?;
                let row = self.gold.get(index)?;
                match field {
                    "min_amount" => Some(FieldValue::Int(row.min_amount)),
                    "graphic" => Some(FieldValue::Int(i64::from(row.graphic))),
                    _ => None,
                }
            }
        }
    }

    /// Replaces one field value. Returns whether the table changed.
    pub fn set_field(
        &mut self,
        group: ClientGroup,
        key: &str,
        field: &str,
        value: FieldValue,
    ) -> bool {
        let before = self.field_value(group, key, field);
        if before == Some(value) {
            return false;
        }
        let int = |value: FieldValue| match value {
            FieldValue::Int(v) => Some(v),
            FieldValue::Bool(_) => None,
        };
        let flag = |value: FieldValue| match value {
            FieldValue::Bool(v) => Some(v),
            FieldValue::Int(0) => Some(false),
            FieldValue::Int(_) => Some(true),
        };
        match group {
            ClientGroup::Npc => {
                let Ok(id) = key.parse::<u16>() else {
                    return false;
                };
                let Some(row) = self.npc.iter_mut().find(|row| row.id == id) else {
                    return false;
                };
                match field {
                    "x" => int(value).is_some_and(|v| {
                        let ok = i32::try_from(v).is_ok();
                        if ok {
                            row.x = v as i32;
                        }
                        ok && before != Some(value)
                    }),
                    "y" => int(value).is_some_and(|v| {
                        let ok = i32::try_from(v).is_ok();
                        if ok {
                            row.y = v as i32;
                        }
                        ok && before != Some(value)
                    }),
                    "attack_x" => int(value).is_some_and(|v| {
                        let ok = i32::try_from(v).is_ok();
                        if ok {
                            row.attack_x = v as i32;
                        }
                        ok && before != Some(value)
                    }),
                    "attack_y" => int(value).is_some_and(|v| {
                        let ok = i32::try_from(v).is_ok();
                        if ok {
                            row.attack_y = v as i32;
                        }
                        ok && before != Some(value)
                    }),
                    "name_height" => int(value).is_some_and(|v| {
                        let ok = i32::try_from(v).is_ok();
                        if ok {
                            row.name_height = v as i32;
                        }
                        ok && before != Some(value)
                    }),
                    "idle_animation" => flag(value).is_some_and(|v| {
                        row.idle_animation = v;
                        before != Some(value)
                    }),
                    "see_through" => flag(value).is_some_and(|v| {
                        row.see_through = v;
                        before != Some(value)
                    }),
                    _ => false,
                }
            }
            ClientGroup::Effect => {
                let Ok(id) = key.parse::<u16>() else {
                    return false;
                };
                let Some(row) = self.effects.iter_mut().find(|row| row.id == id) else {
                    return false;
                };
                match field {
                    "behind" => flag(value).is_some_and(|v| {
                        row.behind = v;
                        before != Some(value)
                    }),
                    "blend" => flag(value).is_some_and(|v| {
                        row.blend = v;
                        before != Some(value)
                    }),
                    "front" => flag(value).is_some_and(|v| {
                        row.front = v;
                        before != Some(value)
                    }),
                    "flicker" => flag(value).is_some_and(|v| {
                        row.flicker = v;
                        before != Some(value)
                    }),
                    "frames" => int(value).is_some_and(|v| {
                        if !(1..=240).contains(&v) {
                            return false;
                        }
                        row.frames = v as u32;
                        row.character_offsets.resize(v as usize, Point::ZERO);
                        row.npc_offsets.resize(v as usize, Point::ZERO);
                        before != Some(value)
                    }),
                    "loops" => int(value).is_some_and(|v| {
                        if !(1..=240).contains(&v) {
                            return false;
                        }
                        row.loops = v as u32;
                        before != Some(value)
                    }),
                    _ => {
                        if let Some(index) = field
                            .strip_prefix("character_")
                            .and_then(|rest| rest.strip_suffix("_x"))
                            .and_then(|index| index.parse::<usize>().ok())
                        {
                            let Some(v) = int(value).filter(|v| i32::try_from(*v).is_ok()) else {
                                return false;
                            };
                            if row.character_offsets.len() <= index {
                                row.character_offsets.resize(index + 1, Point::ZERO);
                            }
                            row.character_offsets[index].x = v as i32;
                            before != Some(value)
                        } else if let Some(index) = field
                            .strip_prefix("character_")
                            .and_then(|rest| rest.strip_suffix("_y"))
                            .and_then(|index| index.parse::<usize>().ok())
                        {
                            let Some(v) = int(value).filter(|v| i32::try_from(*v).is_ok()) else {
                                return false;
                            };
                            if row.character_offsets.len() <= index {
                                row.character_offsets.resize(index + 1, Point::ZERO);
                            }
                            row.character_offsets[index].y = v as i32;
                            before != Some(value)
                        } else if let Some(index) = field
                            .strip_prefix("npc_")
                            .and_then(|rest| rest.strip_suffix("_x"))
                            .and_then(|index| index.parse::<usize>().ok())
                        {
                            let Some(v) = int(value).filter(|v| i32::try_from(*v).is_ok()) else {
                                return false;
                            };
                            if row.npc_offsets.len() <= index {
                                row.npc_offsets.resize(index + 1, Point::ZERO);
                            }
                            row.npc_offsets[index].x = v as i32;
                            before != Some(value)
                        } else if let Some(index) = field
                            .strip_prefix("npc_")
                            .and_then(|rest| rest.strip_suffix("_y"))
                            .and_then(|index| index.parse::<usize>().ok())
                        {
                            let Some(v) = int(value).filter(|v| i32::try_from(*v).is_ok()) else {
                                return false;
                            };
                            if row.npc_offsets.len() <= index {
                                row.npc_offsets.resize(index + 1, Point::ZERO);
                            }
                            row.npc_offsets[index].y = v as i32;
                            before != Some(value)
                        } else {
                            false
                        }
                    }
                }
            }
            ClientGroup::Weapon => {
                let Ok(id) = key.parse::<u16>() else {
                    return false;
                };
                let Some(row) = self.weapons.iter_mut().find(|row| row.id == id) else {
                    return false;
                };
                match field {
                    "swing_effect" => int(value).is_some_and(|v| {
                        if !(0..=8).contains(&v) {
                            return false;
                        }
                        row.swing_effect = v as u8;
                        before != Some(value)
                    }),
                    "ranged" => flag(value).is_some_and(|v| {
                        row.ranged = v;
                        before != Some(value)
                    }),
                    "instrument" => flag(value).is_some_and(|v| {
                        row.instrument = v;
                        before != Some(value)
                    }),
                    _ => false,
                }
            }
            ClientGroup::Hat => {
                let Ok(id) = key.parse::<u16>() else {
                    return false;
                };
                let Some(row) = self.hats.iter_mut().find(|row| row.id == id) else {
                    return false;
                };
                if field == "hair" {
                    int(value).and_then(HatHair::from_code).is_some_and(|hair| {
                        row.hair = hair;
                        before != Some(value)
                    })
                } else {
                    false
                }
            }
            ClientGroup::Shield => {
                let Ok(id) = key.parse::<u16>() else {
                    return false;
                };
                let Some(row) = self.shields.iter_mut().find(|row| row.id == id) else {
                    return false;
                };
                if field == "on_back" {
                    flag(value).is_some_and(|v| {
                        row.on_back = v;
                        before != Some(value)
                    })
                } else {
                    false
                }
            }
            ClientGroup::Skin => {
                let Ok(skin) = key.parse::<u16>() else {
                    return false;
                };
                let Some(row) = self.skins.iter_mut().find(|row| row.skin == skin) else {
                    return false;
                };
                if field == "extra_body_part" {
                    flag(value).is_some_and(|v| {
                        row.extra_body_part = v;
                        before != Some(value)
                    })
                } else {
                    false
                }
            }
            ClientGroup::Pose => {
                let mut parts = key.split('.');
                let Some(action) = parts.next().and_then(PoseAction::from_key) else {
                    return false;
                };
                let Some(side) = parts.next().and_then(PoseSide::from_key) else {
                    return false;
                };
                let Some(gender) = parts.next().and_then(PoseGender::from_key) else {
                    return false;
                };
                let Some(row) = self
                    .poses
                    .iter_mut()
                    .find(|row| row.action == action && row.side == side && row.gender == gender)
                else {
                    return false;
                };
                let Some((layer, axis)) = field.rsplit_once('_') else {
                    return false;
                };
                let Some(v) = int(value).filter(|v| i32::try_from(*v).is_ok()) else {
                    return false;
                };
                let point = match layer {
                    "hair" => &mut row.offsets.hair,
                    "body" => &mut row.offsets.body,
                    "boots" => &mut row.offsets.boots,
                    "armor" => &mut row.offsets.armor,
                    "hat" => &mut row.offsets.hat,
                    "hand_shield" => &mut row.offsets.hand_shield,
                    "back_item" => &mut row.offsets.back_item,
                    "kind" => &mut row.offsets.kind,
                    "kind_late" => &mut row.offsets.kind_late,
                    _ => return false,
                };
                match axis {
                    "x" => point.x = v as i32,
                    "y" => point.y = v as i32,
                    _ => return false,
                }
                before != Some(value)
            }
            ClientGroup::Screen => {
                let mut parts = key.split('.');
                let Some(action) = parts.next().and_then(ScreenAction::from_key) else {
                    return false;
                };
                let Some(direction) = parts
                    .next()
                    .and_then(|dir| DIRECTION_KEYS.iter().position(|key| *key == dir))
                else {
                    return false;
                };
                let Some(row) = self
                    .screen
                    .iter_mut()
                    .find(|row| row.action == action && row.direction as usize == direction)
                else {
                    return false;
                };
                let Some(v) = int(value).filter(|v| i32::try_from(*v).is_ok()) else {
                    return false;
                };
                match field {
                    "x" => row.x = v as i32,
                    "y" => row.y = v as i32,
                    _ => return false,
                }
                before != Some(value)
            }
            ClientGroup::Place => {
                let Some(id) = PlaceId::from_key(key) else {
                    return false;
                };
                let Some(row) = self.places.iter_mut().find(|row| row.id == id) else {
                    return false;
                };
                let Some(v) = int(value).filter(|v| i32::try_from(*v).is_ok()) else {
                    return false;
                };
                match field {
                    "x" => row.x = v as i32,
                    "y" => row.y = v as i32,
                    _ => return false,
                }
                before != Some(value)
            }
            ClientGroup::Constant => {
                let Some(id) = ClientConstant::from_key(key) else {
                    return false;
                };
                let Some(row) = self.constants.iter_mut().find(|row| row.id == id) else {
                    return false;
                };
                if field != "value" {
                    return false;
                }
                let Some(v) = int(value) else {
                    return false;
                };
                row.value = v;
                before != Some(value)
            }
            ClientGroup::Gold => {
                let Ok(index) = key.parse::<usize>() else {
                    return false;
                };
                let Some(row) = self.gold.get_mut(index.saturating_sub(1)) else {
                    return false;
                };
                let Some(v) = int(value) else {
                    return false;
                };
                match field {
                    "min_amount" => row.min_amount = v,
                    "graphic" => match i32::try_from(v) {
                        Ok(v) => row.graphic = v,
                        Err(_) => return false,
                    },
                    _ => return false,
                }
                before != Some(value)
            }
        }
    }

    fn shared_defaults(preset: &str) -> Arc<ClientTables> {
        match preset {
            "0.0.28" => defaults_0028_shared(),
            _ => defaults_03x_shared(),
        }
    }

    /// Resets one field to the client default of the table's preset.
    pub fn reset_field(&mut self, group: ClientGroup, key: &str, field: &str) -> bool {
        let defaults = Self::shared_defaults(&self.preset);
        let Some(value) = defaults.field_value(group, key, field) else {
            return false;
        };
        self.set_field(group, key, field, value)
    }

    /// Resets every field of one walked entry to the client default.
    pub fn reset_entry(&mut self, group: ClientGroup, key: &str) -> bool {
        let defaults = Self::shared_defaults(&self.preset);
        let Some(entry) = defaults.entry(group, key) else {
            return false;
        };
        let mut changed = false;
        for field in entry.fields {
            changed |= self.set_field(group, key, &field.key, field.value);
        }
        if group == ClientGroup::Effect
            && let Ok(id) = key.parse::<u16>()
            && let (Some(current), Some(default)) = (
                self.effects.iter().find(|row| row.id == id).cloned(),
                defaults.effects.iter().find(|row| row.id == id).cloned(),
            )
        {
            if current != default
                && self.set_field(
                    group,
                    key,
                    "frames",
                    FieldValue::Int(i64::from(default.frames)),
                )
            {
                changed = true;
            }
            if let Some(row) = self.effects.iter_mut().find(|row| row.id == id)
                && (row.character_offsets != default.character_offsets
                    || row.npc_offsets != default.npc_offsets)
            {
                row.character_offsets = default.character_offsets.clone();
                row.npc_offsets = default.npc_offsets.clone();
                changed = true;
            }
        }
        changed
    }

    /// Whether a field differs from the client default of the table's preset.
    pub fn field_changed(&self, group: ClientGroup, key: &str, field: &str) -> bool {
        let defaults = Self::shared_defaults(&self.preset);
        self.field_value(group, key, field) != defaults.field_value(group, key, field)
    }

    /// The current client default for a field.
    pub fn default_field_value(
        &self,
        group: ClientGroup,
        key: &str,
        field: &str,
    ) -> Option<FieldValue> {
        Self::shared_defaults(&self.preset).field_value(group, key, field)
    }
}
