//! Combat engine and deterministic simulator (M4.5 F6).
//!
//! Builds character/NPC/spell combat state from project records and evaluates
//! the project's `formulas.toml` formulas. Every formula is an infix
//! expression from [`crate::formula`]; defaults reproduce the original server
//! exactly (`docs/combat.md` §1-§5) and the simulator uses the original
//! Borland RNG and draw order.

use std::collections::BTreeMap;

use thiserror::Error;

use crate::formula::{
    BorlandRng, EvalError, Expr, FormulaError, ParseError, Value as FormulaValue, Vars,
};
use crate::formulas::{FormulaField, Formulas, StatField};
use crate::keys::Key;
use crate::project::Project;
use crate::record::{Record, Value};
use crate::schema::{Role, Schema, Stat};

/// Character base/adjusted stats in the six stats.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub strength: i32,
    pub intelligence: i32,
    pub wisdom: i32,
    pub agility: i32,
    pub constitution: i32,
    pub charisma: i32,
}

impl Stats {
    pub const fn new(
        strength: i32,
        intelligence: i32,
        wisdom: i32,
        agility: i32,
        constitution: i32,
        charisma: i32,
    ) -> Self {
        Self {
            strength,
            intelligence,
            wisdom,
            agility,
            constitution,
            charisma,
        }
    }

    pub fn plus(self, other: Self) -> Self {
        Self {
            strength: self.strength + other.strength,
            intelligence: self.intelligence + other.intelligence,
            wisdom: self.wisdom + other.wisdom,
            agility: self.agility + other.agility,
            constitution: self.constitution + other.constitution,
            charisma: self.charisma + other.charisma,
        }
    }
}

/// The 15 equipment slots in the original server's item-type order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EquipSlot {
    Boots,
    Accessory,
    Gloves,
    Armor,
    Belt,
    Necklace,
    Hat,
    Shield,
    Weapon,
    Ring1,
    Ring2,
    Armlet1,
    Armlet2,
    Bracer1,
    Bracer2,
}

impl EquipSlot {
    pub const ALL: [Self; 15] = [
        Self::Boots,
        Self::Accessory,
        Self::Gloves,
        Self::Armor,
        Self::Belt,
        Self::Necklace,
        Self::Hat,
        Self::Shield,
        Self::Weapon,
        Self::Ring1,
        Self::Ring2,
        Self::Armlet1,
        Self::Armlet2,
        Self::Bracer1,
        Self::Bracer2,
    ];

    pub fn kind(self) -> EquipSlotKind {
        match self {
            Self::Boots => EquipSlotKind::Boots,
            Self::Accessory => EquipSlotKind::Accessory,
            Self::Gloves => EquipSlotKind::Gloves,
            Self::Armor => EquipSlotKind::Armor,
            Self::Belt => EquipSlotKind::Belt,
            Self::Necklace => EquipSlotKind::Necklace,
            Self::Hat => EquipSlotKind::Hat,
            Self::Shield => EquipSlotKind::Shield,
            Self::Weapon => EquipSlotKind::Weapon,
            Self::Ring1 | Self::Ring2 => EquipSlotKind::Ring,
            Self::Armlet1 | Self::Armlet2 => EquipSlotKind::Armlet,
            Self::Bracer1 | Self::Bracer2 => EquipSlotKind::Bracer,
        }
    }

    pub fn prefix(self) -> &'static str {
        match self {
            Self::Boots => "boots",
            Self::Accessory => "accessory",
            Self::Gloves => "gloves",
            Self::Armor => "armor",
            Self::Belt => "belt",
            Self::Necklace => "necklace",
            Self::Hat => "hat",
            Self::Shield => "shield",
            Self::Weapon => "weapon",
            Self::Ring1 => "ring1",
            Self::Ring2 => "ring2",
            Self::Armlet1 => "armlet1",
            Self::Armlet2 => "armlet2",
            Self::Bracer1 => "bracer1",
            Self::Bracer2 => "bracer2",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Boots => "Boots",
            Self::Accessory => "Accessory",
            Self::Gloves => "Gloves",
            Self::Armor => "Armor",
            Self::Belt => "Belt",
            Self::Necklace => "Necklace",
            Self::Hat => "Hat",
            Self::Shield => "Shield",
            Self::Weapon => "Weapon",
            Self::Ring1 => "Ring 1",
            Self::Ring2 => "Ring 2",
            Self::Armlet1 => "Armlet 1",
            Self::Armlet2 => "Armlet 2",
            Self::Bracer1 => "Bracer 1",
            Self::Bracer2 => "Bracer 2",
        }
    }
}

/// One equipment slot family from the schema's `equip_slot` attribute
/// (`weapon`, `shield`, ..., `ring`, `armlet`, `bracer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EquipSlotKind {
    Boots,
    Accessory,
    Gloves,
    Armor,
    Belt,
    Necklace,
    Hat,
    Shield,
    Weapon,
    Ring,
    Armlet,
    Bracer,
}

impl EquipSlotKind {
    /// Parses an `equip_slot` enum attribute value.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "weapon" => Some(Self::Weapon),
            "shield" => Some(Self::Shield),
            "armor" => Some(Self::Armor),
            "hat" => Some(Self::Hat),
            "boots" => Some(Self::Boots),
            "gloves" => Some(Self::Gloves),
            "accessory" => Some(Self::Accessory),
            "belt" => Some(Self::Belt),
            "necklace" => Some(Self::Necklace),
            "ring" => Some(Self::Ring),
            "armlet" => Some(Self::Armlet),
            "bracer" => Some(Self::Bracer),
            _ => None,
        }
    }

    /// The canonical `equip_slot` attribute spelling.
    pub fn name(self) -> &'static str {
        match self {
            Self::Weapon => "weapon",
            Self::Shield => "shield",
            Self::Armor => "armor",
            Self::Hat => "hat",
            Self::Boots => "boots",
            Self::Gloves => "gloves",
            Self::Accessory => "accessory",
            Self::Belt => "belt",
            Self::Necklace => "necklace",
            Self::Ring => "ring",
            Self::Armlet => "armlet",
            Self::Bracer => "bracer",
        }
    }

    /// The concrete equipment slots this kind can occupy (two for ring,
    /// armlet and bracer).
    pub fn candidates(self) -> &'static [EquipSlot] {
        match self {
            Self::Weapon => &[EquipSlot::Weapon],
            Self::Shield => &[EquipSlot::Shield],
            Self::Armor => &[EquipSlot::Armor],
            Self::Hat => &[EquipSlot::Hat],
            Self::Boots => &[EquipSlot::Boots],
            Self::Gloves => &[EquipSlot::Gloves],
            Self::Accessory => &[EquipSlot::Accessory],
            Self::Belt => &[EquipSlot::Belt],
            Self::Necklace => &[EquipSlot::Necklace],
            Self::Ring => &[EquipSlot::Ring1, EquipSlot::Ring2],
            Self::Armlet => &[EquipSlot::Armlet1, EquipSlot::Armlet2],
            Self::Bracer => &[EquipSlot::Bracer1, EquipSlot::Bracer2],
        }
    }
}

fn next_free_slot(kind: EquipSlotKind, used: &[EquipSlot]) -> Option<EquipSlot> {
    kind.candidates()
        .iter()
        .copied()
        .find(|slot| !used.contains(slot))
}

/// Equips a list of items into the first matching free slots. The slot comes
/// from each item's schema `equip_slot` attribute.
pub fn assign_slots(items: &[ItemStats]) -> Vec<(EquipSlot, ItemStats)> {
    let mut used = Vec::new();
    let mut out = Vec::new();
    for item in items {
        if let Some(kind) = item.equip_slot
            && let Some(slot) = next_free_slot(kind, &used)
        {
            used.push(slot);
            out.push((slot, item.clone()));
        }
    }
    out
}

/// Combat fields of an item record (`items.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemStats {
    pub key: Option<Key>,
    pub name: String,
    pub item_type: i32,
    /// Equipment slot from the item type's schema `equip_slot` attribute.
    pub equip_slot: Option<EquipSlotKind>,
    pub subtype: i32,
    pub hp: i32,
    pub tp: i32,
    pub min_damage: i32,
    pub max_damage: i32,
    pub accuracy: i32,
    pub evade: i32,
    pub armor: i32,
    pub stats: Stats,
    pub element: i32,
    pub element_damage: i32,
    pub weight: i32,
    pub spec1: i32,
    pub level_requirement: i32,
}

impl ItemStats {
    pub fn from_record(project: &Project, key: Option<Key>, record: &Record) -> Self {
        let enum_int = |field: &str, enum_name: &str| {
            enum_field_int(project, "items", record, field, enum_name)
        };
        Self {
            key,
            name: record_string(record, "name"),
            item_type: enum_int("type", "ItemType"),
            equip_slot: project.item_equip_slot_kind(record),
            subtype: enum_int("subtype", "ItemSubtype"),
            hp: record_int(record, "hp"),
            tp: record_int(record, "tp"),
            min_damage: record_int(record, "min_damage"),
            max_damage: record_int(record, "max_damage"),
            accuracy: record_int(record, "accuracy"),
            evade: record_int(record, "evade"),
            armor: record_int(record, "armor"),
            stats: Stats::new(
                record_stat(project, "items", record, Stat::Str),
                record_stat(project, "items", record, Stat::Intl),
                record_stat(project, "items", record, Stat::Wis),
                record_stat(project, "items", record, Stat::Agi),
                record_stat(project, "items", record, Stat::Con),
                record_stat(project, "items", record, Stat::Cha),
            ),
            element: enum_int("element", "Element"),
            element_damage: record_int(record, "element_damage"),
            weight: record_int(record, "weight"),
            spec1: record_int(record, "spec1"),
            level_requirement: record_int(record, "level_requirement"),
        }
    }

    pub fn from_project(project: &Project, key: &Key) -> Option<Self> {
        let record = project.tables.get("items")?.get(key)?;
        Some(Self::from_record(project, Some(key.clone()), record))
    }
}

/// Combat fields of an NPC record (`npcs.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NpcStats {
    pub key: Option<Key>,
    pub name: String,
    pub npc_type: i32,
    /// Maximum HP (the ENF `hp` field with the server's minimum-1 clamp).
    pub hp: i32,
    pub min_damage: i32,
    pub max_damage: i32,
    pub accuracy: i32,
    pub evade: i32,
    pub armor: i32,
    pub element_weakness: i32,
    pub element_weakness_damage: i32,
    pub experience: i32,
    pub boss: i32,
    pub child: i32,
    pub behavior_id: i32,
    pub level: i32,
    /// Runtime facing direction; a spawn starts facing 0.
    pub facing: i32,
    /// Map spawn type (0/1 = 400 ms action period ... 6 = 9600 ms, >=7 never).
    pub spawn_type: i32,
}

impl NpcStats {
    pub fn from_record(project: &Project, key: Option<Key>, record: &Record) -> Self {
        let enum_int = |field: &str, enum_name: &str| {
            enum_field_int(project, "npcs", record, field, enum_name)
        };
        Self {
            key,
            name: record_string(record, "name"),
            npc_type: enum_int("type", "NpcType"),
            hp: record_int(record, "hp").max(1),
            min_damage: record_int(record, "min_damage"),
            max_damage: record_int(record, "max_damage"),
            accuracy: record_int(record, "accuracy"),
            evade: record_int(record, "evade"),
            armor: record_int(record, "armor"),
            element_weakness: enum_int("element_weakness", "Element"),
            element_weakness_damage: record_int(record, "element_weakness_damage"),
            experience: record_int(record, "experience"),
            boss: record_int(record, "boss"),
            child: record_int(record, "child"),
            behavior_id: record_int(record, "behavior_id"),
            level: record_int(record, "level"),
            facing: 0,
            spawn_type: 0,
        }
    }

    pub fn from_project(project: &Project, key: &Key) -> Option<Self> {
        let record = project.tables.get("npcs")?.get(key)?;
        Some(Self::from_record(project, Some(key.clone()), record))
    }

    /// The NPC's runtime weakness damage table: only the entry at
    /// `element_weakness` is nonzero (`V/Mapcontrol.cpp:939-943`).
    pub fn weakness_table_value(&self, index: i32) -> i32 {
        if self.element_weakness > 0 && self.element_weakness == index {
            self.element_weakness_damage
        } else {
            0
        }
    }

    pub fn formula_vars(&self) -> Vars {
        let mut vars = Vars::new();
        put_num(&mut vars, "npc_hp", f64::from(self.hp));
        put_num(&mut vars, "npc_max_hp", f64::from(self.hp));
        put_num(&mut vars, "npc_min_damage", f64::from(self.min_damage));
        put_num(&mut vars, "npc_max_damage", f64::from(self.max_damage));
        put_num(&mut vars, "npc_accuracy", f64::from(self.accuracy));
        put_num(&mut vars, "npc_evade", f64::from(self.evade));
        put_num(&mut vars, "npc_armor", f64::from(self.armor));
        put_num(&mut vars, "npc_type", f64::from(self.npc_type));
        put_num(&mut vars, "npc_behavior_id", f64::from(self.behavior_id));
        put_num(&mut vars, "npc_boss", f64::from(self.boss));
        put_num(&mut vars, "npc_child", f64::from(self.child));
        put_num(
            &mut vars,
            "npc_element_weakness",
            f64::from(self.element_weakness),
        );
        put_num(
            &mut vars,
            "npc_element_weakness_damage",
            f64::from(self.element_weakness_damage),
        );
        put_num(&mut vars, "npc_experience", f64::from(self.experience));
        put_num(&mut vars, "npc_facing", f64::from(self.facing));
        vars
    }
}

/// Combat fields of a spell/skill record (`spells.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpellStats {
    pub key: Option<Key>,
    pub name: String,
    /// SkillType: 0 Heal, 1 Attack, 2 Bard, 3 Discover.
    pub skill_type: i32,
    /// SkillTargetType: 0 Normal, 1 Self, 2 Reserved, 3 Group.
    pub target_type: i32,
    pub tp_cost: i32,
    pub sp_cost: i32,
    pub cast_time: i32,
    pub element: i32,
    pub element_power: i32,
    pub min_damage: i32,
    pub max_damage: i32,
    pub hp_heal: i32,
}

impl SpellStats {
    pub fn from_record(project: &Project, key: Option<Key>, record: &Record) -> Self {
        let enum_int = |field: &str, enum_name: &str| {
            enum_field_int(project, "spells", record, field, enum_name)
        };
        Self {
            key,
            name: record_string(record, "name"),
            skill_type: enum_int("type", "SkillType"),
            target_type: enum_int("target_type", "SkillTargetType"),
            tp_cost: record_int(record, "tp_cost"),
            sp_cost: record_int(record, "sp_cost"),
            cast_time: record_int(record, "cast_time"),
            element: enum_int("element", "Element"),
            element_power: record_int(record, "element_power"),
            min_damage: record_int(record, "min_damage"),
            max_damage: record_int(record, "max_damage"),
            hp_heal: record_int(record, "hp_heal"),
        }
    }

    pub fn from_project(project: &Project, key: &Key) -> Option<Self> {
        let record = project.tables.get("spells")?.get(key)?;
        Some(Self::from_record(project, Some(key.clone()), record))
    }
}

/// Class record fields used by combat.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClassInfo {
    pub key: Option<Key>,
    pub name: String,
    pub parent_type: i32,
    pub stat_group: i32,
    pub stats: Stats,
}

impl ClassInfo {
    pub fn from_record(project: &Project, key: Option<Key>, record: &Record) -> Self {
        Self {
            key,
            name: record_string(record, "name"),
            parent_type: record_int(record, "parent_type"),
            stat_group: record_int(record, "stat_group"),
            // Stats are read through the schema's `stats.*` roles so renamed
            // or extended schemas keep working; extra schema fields are ignored.
            stats: Stats::new(
                record_stat(project, "classes", record, Stat::Str),
                record_stat(project, "classes", record, Stat::Intl),
                record_stat(project, "classes", record, Stat::Wis),
                record_stat(project, "classes", record, Stat::Agi),
                record_stat(project, "classes", record, Stat::Con),
                record_stat(project, "classes", record, Stat::Cha),
            ),
        }
    }

    pub fn from_project(project: &Project, key: &Key) -> Option<Self> {
        let record = project.tables.get("classes")?.get(key)?;
        Some(Self::from_record(project, Some(key.clone()), record))
    }
}

/// Inputs for building a derived character state.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterInput {
    pub class: ClassInfo,
    pub level: i32,
    pub base_stats: Stats,
    pub base_hp: i32,
    pub base_tp: i32,
    pub base_sp: i32,
    pub hp: Option<i32>,
    pub tp: Option<i32>,
    pub sp: Option<i32>,
    pub experience: i32,
    pub equipment: Vec<ItemStats>,
    pub weight_current: i32,
    pub sitting: bool,
    pub on_chair: bool,
    pub direction: i32,
}

impl Default for CharacterInput {
    fn default() -> Self {
        Self {
            class: ClassInfo::default(),
            level: 1,
            base_stats: Stats::default(),
            base_hp: 10,
            base_tp: 10,
            base_sp: 20,
            hp: None,
            tp: None,
            sp: None,
            experience: 0,
            equipment: Vec::new(),
            weight_current: 0,
            sitting: false,
            on_chair: false,
            direction: 0,
        }
    }
}

/// Derived character combat state (base + equipment + class + formulas).
#[derive(Debug, Clone, PartialEq)]
pub struct Character {
    pub name: String,
    pub class: ClassInfo,
    pub level: i32,
    pub base_stats: Stats,
    pub equip_stats: Stats,
    pub class_stats: Stats,
    pub adj_stats: Stats,
    pub base_hp: i32,
    pub base_tp: i32,
    pub base_sp: i32,
    pub equip_bonus_hp: i32,
    pub equip_bonus_tp: i32,
    pub max_hp: i32,
    pub max_tp: i32,
    pub max_sp: i32,
    pub hp: i32,
    pub tp: i32,
    pub sp: i32,
    pub max_weight: i32,
    pub weight_limit: i32,
    pub weight_current: i32,
    pub equip_min_damage: i32,
    pub equip_max_damage: i32,
    pub equip_accuracy: i32,
    pub equip_evasion: i32,
    pub equip_armor: i32,
    pub class_damage: i32,
    pub class_accuracy: i32,
    pub class_evasion: i32,
    pub class_armor: i32,
    pub min_damage: i32,
    pub max_damage: i32,
    pub accuracy: i32,
    pub evasion: i32,
    pub armor: i32,
    pub element_resistances: [i32; 7],
    pub equipped: Vec<(EquipSlot, ItemStats)>,
    pub weapon: Option<ItemStats>,
    pub experience: i32,
    pub sitting: bool,
    pub on_chair: bool,
    pub direction: i32,
}

impl Character {
    /// Builds derived stats from base values, equipment and the project formulas.
    pub fn build(formulas: &Formulas, input: CharacterInput) -> Result<Self, CombatError> {
        let equipped = assign_slots(&input.equipment);
        let mut equip_stats = Stats::default();
        let mut equip_bonus_hp = 0;
        let mut equip_bonus_tp = 0;
        let mut equip_max_damage = 0;
        let mut equip_accuracy = 0;
        let mut equip_evasion = 0;
        let mut equip_armor = 0;
        let mut element_resistances = [0i32; 7];
        let mut slot_min_vars = Vars::new();
        for slot in EquipSlot::ALL {
            slot_min_vars.insert(
                format!("{}_min_damage", slot.prefix()),
                FormulaValue::Number(0.0),
            );
        }
        for (slot, item) in &equipped {
            if (0..7).contains(&item.element) {
                element_resistances[item.element as usize] += item.element_damage;
            }
            equip_max_damage += item.max_damage;
            equip_accuracy += item.accuracy;
            equip_evasion += item.evade;
            equip_armor += item.armor;
            equip_bonus_hp += item.hp;
            equip_bonus_tp += item.tp;
            equip_stats = equip_stats.plus(item.stats);
            slot_min_vars.insert(
                format!("{}_min_damage", slot.prefix()),
                FormulaValue::Number(f64::from(item.min_damage)),
            );
        }
        let equip_min_damage_expr = compile_named(formulas, "equip_min_damage")?;
        let mut rng = BorlandRng::seeded(1);
        let equip_min_damage = eval_i32(&equip_min_damage_expr, &slot_min_vars, &mut rng)?;

        let adj_stats = input.base_stats.plus(equip_stats).plus(input.class.stats);
        let level = formulas.clamp_level(input.level);
        let mut vars = character_vars(
            &input.base_stats,
            &equip_stats,
            &input.class.stats,
            adj_stats,
            level,
            input.experience,
            input.base_hp,
            input.base_tp,
            input.base_sp,
            equip_bonus_hp,
            equip_bonus_tp,
        );
        vars.insert(
            "weight_current".to_owned(),
            FormulaValue::Number(f64::from(input.weight_current)),
        );
        vars.insert("sitting".to_owned(), FormulaValue::Bool(input.sitting));
        vars.insert("on_chair".to_owned(), FormulaValue::Bool(input.on_chair));

        let max_hp = eval_named_i32(formulas, "hp", &vars, &mut rng)?;
        let max_tp = eval_named_i32(formulas, "tp", &vars, &mut rng)?;
        let max_sp = eval_named_i32(formulas, "sp", &vars, &mut rng)?;
        let max_weight = eval_named_i32(formulas, "max_weight", &vars, &mut rng)?;
        vars.insert("max_hp".to_owned(), FormulaValue::Number(f64::from(max_hp)));
        vars.insert("max_tp".to_owned(), FormulaValue::Number(f64::from(max_tp)));
        vars.insert("max_sp".to_owned(), FormulaValue::Number(f64::from(max_sp)));
        vars.insert(
            "max_weight".to_owned(),
            FormulaValue::Number(f64::from(max_weight)),
        );
        let weight_limit = eval_named_i32(formulas, "weight_limit", &vars, &mut rng)?;

        let group_id = u32::try_from(input.class.stat_group)
            .ok()
            .and_then(|id| formulas.stat_groups.get(&id).map(|_| id));
        let (class_damage, class_accuracy, class_evasion, class_armor) = match group_id {
            Some(id) => (
                eval_group_i32(formulas, id, StatField::Damage, &vars, &mut rng)?,
                eval_group_i32(formulas, id, StatField::Accuracy, &vars, &mut rng)?,
                eval_group_i32(formulas, id, StatField::Evade, &vars, &mut rng)?,
                eval_group_i32(formulas, id, StatField::Armor, &vars, &mut rng)?,
            ),
            None => (0, 0, 0, 0),
        };

        let min_damage = equip_min_damage + class_damage;
        let max_damage = equip_max_damage + class_damage;
        let accuracy = equip_accuracy + class_accuracy;
        let evasion = equip_evasion + class_evasion;
        let armor = equip_armor + class_armor;

        let hp = input.hp.unwrap_or(max_hp);
        let tp = input.tp.unwrap_or(max_tp);
        let sp = input.sp.unwrap_or(max_sp);
        let weapon = equipped
            .iter()
            .find(|(slot, _)| *slot == EquipSlot::Weapon)
            .map(|(_, item)| item.clone());

        let class_stats = input.class.stats;
        Ok(Self {
            name: input.class.name.clone(),
            class: input.class,
            level,
            base_stats: input.base_stats,
            equip_stats,
            class_stats,
            adj_stats,
            base_hp: input.base_hp,
            base_tp: input.base_tp,
            base_sp: input.base_sp,
            equip_bonus_hp,
            equip_bonus_tp,
            max_hp,
            max_tp,
            max_sp,
            hp,
            tp,
            sp,
            max_weight,
            weight_limit,
            weight_current: input.weight_current,
            equip_min_damage,
            equip_max_damage,
            equip_accuracy,
            equip_evasion,
            equip_armor,
            class_damage,
            class_accuracy,
            class_evasion,
            class_armor,
            min_damage,
            max_damage,
            accuracy,
            evasion,
            armor,
            element_resistances,
            equipped,
            weapon,
            experience: input.experience,
            sitting: input.sitting,
            on_chair: input.on_chair,
            direction: input.direction,
        })
    }

    /// Builds a character directly from project records and keys.
    pub fn from_project(
        formulas: &Formulas,
        project: &Project,
        class_key: &Key,
        level: i32,
        base_stats: Stats,
        equipment_keys: &[Key],
    ) -> Result<Self, CombatError> {
        let class = ClassInfo::from_project(project, class_key)
            .ok_or_else(|| CombatError::MissingRecord("classes".into(), class_key.clone()))?;
        let equipment: Vec<ItemStats> = equipment_keys
            .iter()
            .filter_map(|key| ItemStats::from_project(project, key))
            .collect();
        Self::build(
            formulas,
            CharacterInput {
                class,
                level,
                base_stats,
                equipment,
                ..CharacterInput::default()
            },
        )
    }

    pub fn formula_vars(&self) -> Vars {
        let mut vars = character_vars(
            &self.base_stats,
            &self.equip_stats,
            &self.class_stats,
            self.adj_stats,
            self.level,
            self.experience,
            self.base_hp,
            self.base_tp,
            self.base_sp,
            self.equip_bonus_hp,
            self.equip_bonus_tp,
        );
        put_num(&mut vars, "max_hp", f64::from(self.max_hp));
        put_num(&mut vars, "max_tp", f64::from(self.max_tp));
        put_num(&mut vars, "max_sp", f64::from(self.max_sp));
        put_num(&mut vars, "hp", f64::from(self.hp));
        put_num(&mut vars, "tp", f64::from(self.tp));
        put_num(&mut vars, "sp", f64::from(self.sp));
        put_num(&mut vars, "max_weight", f64::from(self.max_weight));
        put_num(&mut vars, "weight_limit", f64::from(self.weight_limit));
        put_num(&mut vars, "weight_current", f64::from(self.weight_current));
        put_num(&mut vars, "min_damage", f64::from(self.min_damage));
        put_num(&mut vars, "max_damage", f64::from(self.max_damage));
        put_num(&mut vars, "accuracy", f64::from(self.accuracy));
        put_num(&mut vars, "evasion", f64::from(self.evasion));
        put_num(&mut vars, "armor", f64::from(self.armor));
        for (index, value) in self.element_resistances.iter().enumerate() {
            put_num(
                &mut vars,
                &format!("element_resistance_{index}"),
                f64::from(*value),
            );
        }
        vars.insert("sitting".to_owned(), FormulaValue::Bool(self.sitting));
        vars.insert("on_chair".to_owned(), FormulaValue::Bool(self.on_chair));
        vars.insert(
            "player_sitting".to_owned(),
            FormulaValue::Bool(self.sitting),
        );
        vars.insert(
            "player_on_chair".to_owned(),
            FormulaValue::Bool(self.on_chair),
        );
        put_num(&mut vars, "player_direction", f64::from(self.direction));
        if let Some(weapon) = &self.weapon {
            put_num(&mut vars, "weapon_element", f64::from(weapon.element));
            put_num(
                &mut vars,
                "weapon_element_damage",
                f64::from(weapon.element_damage),
            );
            put_num(&mut vars, "weapon_subtype", f64::from(weapon.subtype));
        }
        vars
    }
}

/// Errors from building combat state or running the simulator.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CombatError {
    #[error(transparent)]
    Formula(#[from] FormulaError),
    #[error("missing formula `{0}`")]
    MissingFormula(String),
    #[error("formula `{0}` did not evaluate to a number")]
    NonNumeric(String),
    #[error("missing {0} record `{1}`")]
    MissingRecord(String, Key),
    #[error("attacker is sitting and cannot attack")]
    AttackerSitting,
    #[error("attacker is over the weight limit ({weight_current} > {weight_limit})")]
    Encumbered {
        weight_current: i32,
        weight_limit: i32,
    },
    #[error("spell `{0}` is not an attack spell")]
    NotAttackSpell(String),
    #[error("spell `{spell}` costs {cost} TP, caster has {available}")]
    InsufficientTp {
        spell: String,
        cost: i32,
        available: i32,
    },
}

impl From<ParseError> for CombatError {
    fn from(error: ParseError) -> Self {
        Self::Formula(FormulaError::Parse(error))
    }
}

impl From<EvalError> for CombatError {
    fn from(error: EvalError) -> Self {
        Self::Formula(FormulaError::Eval(error))
    }
}

/// Settings for a simulation run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SimOptions {
    /// Party size for `npc_exp_share`; 1 means solo (no sharing).
    pub party_members: u32,
}

impl Default for SimOptions {
    fn default() -> Self {
        Self { party_members: 1 }
    }
}

/// Result of simulating a series of attacks or casts.
#[derive(Debug, Clone, PartialEq)]
pub struct SimResult {
    pub rounds: u32,
    pub seed: u32,
    pub attacker_name: String,
    pub defender_name: String,
    pub hits: u32,
    pub misses: u32,
    /// Analytic hit percentage from the hit formula (or the original helper).
    pub hit_chance_analytic: f64,
    /// Observed hit percentage over `rounds` attacks.
    pub hit_chance_observed: f64,
    /// Minimum landed-hit damage (0 when there were no hits).
    pub damage_min: i32,
    /// Average landed-hit damage.
    pub damage_avg: f64,
    pub damage_max: i32,
    /// Average damage per attack including misses.
    pub attack_avg: f64,
    /// Damage -> count for every attack, including 0 for misses.
    pub histogram: BTreeMap<i32, u32>,
    /// Landed hits that received the facing/full-HP bonus.
    pub crits: u32,
    /// Share of landed hits that received the bonus (the original has no
    /// random critical roll, so this is the bonus condition rate).
    pub crit_rate: f64,
    /// Expected landed hits to kill the defender from full HP.
    pub expected_hits: f64,
    /// Expected attack attempts to kill, including misses.
    pub expected_attacks: f64,
    /// Attack interval in milliseconds, `None` for an NPC spawn that never acts.
    pub interval_ms: Option<f64>,
    /// Expected wall-clock time to kill in milliseconds.
    pub time_to_kill_ms: Option<f64>,
    /// Target kills actually observed while resetting the target after death.
    pub kills_observed: u32,
    pub exp_per_kill: i32,
    pub party_members: u32,
    /// Experience each party member receives after `npc_exp_share`.
    pub exp_per_member: i32,
}

/// Result of a heal spell simulation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealResult {
    pub hp_before: i32,
    pub hp_after: i32,
    pub healed: i32,
    pub over_heal: i32,
    pub tp_cost: i32,
}

/// The original client attack/spell tick gate: 44 hundredths of a second.
pub const PLAYER_ACTION_INTERVAL_MS: f64 = 440.0;

/// Nominal NPC action period for a map spawn type (`docs/combat.md` §2.5).
pub fn npc_attack_interval_ms(spawn_type: i32) -> Option<u32> {
    let act_ticks = match spawn_type {
        0 | 1 => 1,
        2 => 2,
        3 => 3,
        4 => 6,
        5 => 12,
        6 => 24,
        _ => return None,
    };
    Some(2 * act_ticks * 200)
}

/// Spell cast interval: the 44-tick client gate or the cast time, whichever
/// finishes later (`expected_cast_timestamp = 30 * cast_time` hundredths).
pub fn spell_interval_ms(cast_time: i32) -> f64 {
    PLAYER_ACTION_INTERVAL_MS.max(300.0 * f64::from(cast_time.max(0)))
}

/// Simulates player melee against an NPC with the default simulation options.
///
/// This is the `simulate(attacker, defender, rounds, seed)` convenience entry
/// point; use [`simulate_player_melee`] to pass [`SimOptions`].
pub fn simulate(
    formulas: &Formulas,
    attacker: &Character,
    defender: &NpcStats,
    rounds: u32,
    seed: u32,
) -> Result<SimResult, CombatError> {
    simulate_player_melee(
        formulas,
        attacker,
        defender,
        rounds,
        seed,
        &SimOptions::default(),
    )
}

/// Simulates player melee against an NPC.
pub fn simulate_player_melee(
    formulas: &Formulas,
    attacker: &Character,
    defender: &NpcStats,
    rounds: u32,
    seed: u32,
    options: &SimOptions,
) -> Result<SimResult, CombatError> {
    simulate_melee_player(formulas, attacker, defender, rounds, seed, options)
}

/// Simulates NPC melee against a player.
pub fn simulate_npc_melee(
    formulas: &Formulas,
    attacker: &NpcStats,
    defender: &Character,
    rounds: u32,
    seed: u32,
    options: &SimOptions,
) -> Result<SimResult, CombatError> {
    simulate_melee_npc(formulas, attacker, defender, rounds, seed, options)
}

/// Simulates player attack spells against an NPC.
pub fn simulate_player_spell(
    formulas: &Formulas,
    caster: &Character,
    spell: &SpellStats,
    defender: &NpcStats,
    rounds: u32,
    seed: u32,
    options: &SimOptions,
) -> Result<SimResult, CombatError> {
    if caster.sitting || caster.on_chair {
        return Err(CombatError::AttackerSitting);
    }
    if caster.weight_current > caster.weight_limit {
        return Err(CombatError::Encumbered {
            weight_current: caster.weight_current,
            weight_limit: caster.weight_limit,
        });
    }
    if spell.skill_type != 1 {
        return Err(CombatError::NotAttackSpell(spell.name.clone()));
    }
    if caster.tp < spell.tp_cost {
        return Err(CombatError::InsufficientTp {
            spell: spell.name.clone(),
            cost: spell.tp_cost,
            available: caster.tp,
        });
    }
    let hit_expr = compile_named(formulas, "armor_pen")?;
    let damage_expr = compile_named(formulas, "damage")?;
    let element_score_expr = compile_named(formulas, "element_score")?;
    let element_mult_expr = compile_named(formulas, "element_mult")?;
    let element_index_expr = compile_named(formulas, "element_target_index")?;
    let exp_share_expr = compile_named(formulas, "npc_exp_share")?;

    let analytic_hit = {
        let mut rng = BorlandRng::seeded(seed);
        let vars = armor_pen_vars(f64::from(caster.accuracy), f64::from(defender.evade), 0.9);
        eval_number(&hit_expr, &vars, &mut rng, "armor_pen")?
    };
    let mut rng = BorlandRng::seeded(seed);
    let mut target_hp = defender.hp;
    let mut stats = SimAccumulator::new(
        rounds,
        seed,
        caster.name.clone(),
        defender.name.clone(),
        analytic_hit,
        Some(spell_interval_ms(spell.cast_time)),
        defender.hp,
        defender.experience,
        options.party_members,
    );
    for _ in 0..rounds {
        let hit = (rng.random(100) as f64) < analytic_hit;
        let mut damage = 0;
        if hit {
            let min_total = caster.min_damage + spell.min_damage;
            let max_total = caster.max_damage + spell.max_damage;
            let pen_vars = armor_pen_vars(
                f64::from((min_total + max_total) / 2),
                f64::from(defender.armor),
                0.8,
            );
            let pen = eval_number(&hit_expr, &pen_vars, &mut rng, "armor_pen")?;
            let mut vars = Vars::new();
            vars.insert("hit".to_owned(), FormulaValue::Bool(true));
            vars.insert(
                "min_damage".to_owned(),
                FormulaValue::Number(f64::from(min_total)),
            );
            vars.insert(
                "max_damage".to_owned(),
                FormulaValue::Number(f64::from(max_total)),
            );
            vars.insert("armor_pen".to_owned(), FormulaValue::Number(pen));
            damage = eval_number(&damage_expr, &vars, &mut rng, "damage")?.trunc() as i32;
            if spell.element > 0 && spell.element < 7 {
                let attack_index = spell.element.min(6) as usize;
                let atk_power = caster.element_resistances[attack_index];
                let target_index = eval_number(
                    &element_index_expr,
                    &manual_vars(&[("element", f64::from(spell.element))]),
                    &mut rng,
                    "element_target_index",
                )?
                .trunc() as i32;
                let target_value = defender.weakness_table_value(target_index);
                let score = eval_element_score(
                    &element_score_expr,
                    &mut rng,
                    f64::from(spell.element_power),
                    f64::from(atk_power),
                    f64::from(target_value),
                )?;
                let mult = eval_element_mult(
                    &element_mult_expr,
                    &mut rng,
                    spell.element,
                    f64::from(spell.element_power),
                    f64::from(atk_power),
                    f64::from(target_value),
                    score,
                )?;
                damage = (f64::from(damage) * mult).trunc() as i32;
            }
        }
        let bonus = false;
        stats.record(damage, hit, bonus);
        if hit {
            target_hp -= damage;
            if target_hp <= 0 {
                stats.kills_observed += 1;
                target_hp = defender.hp;
            }
        }
    }
    let exp_share = eval_exp_share(
        &exp_share_expr,
        defender.experience,
        options.party_members,
        &mut rng,
    )?;
    Ok(stats.finish(exp_share))
}

fn simulate_melee_player(
    formulas: &Formulas,
    attacker: &Character,
    defender: &NpcStats,
    rounds: u32,
    seed: u32,
    options: &SimOptions,
) -> Result<SimResult, CombatError> {
    if attacker.sitting || attacker.on_chair {
        return Err(CombatError::AttackerSitting);
    }
    if attacker.weight_current > attacker.weight_limit {
        return Err(CombatError::Encumbered {
            weight_current: attacker.weight_current,
            weight_limit: attacker.weight_limit,
        });
    }
    let hit_expr = compile_named(formulas, "hit_rate")?;
    let pen_expr = compile_named(formulas, "armor_pen")?;
    let damage_expr = compile_named(formulas, "damage")?;
    let back_expr = compile_named(formulas, "back_bonus")?;
    let element_score_expr = compile_named(formulas, "element_score")?;
    let element_mult_expr = compile_named(formulas, "element_mult")?;
    let element_index_expr = compile_named(formulas, "element_target_index")?;
    let exp_share_expr = compile_named(formulas, "npc_exp_share")?;

    let analytic_hit = {
        let mut rng = BorlandRng::seeded(seed);
        let vars = hit_rate_vars(f64::from(attacker.accuracy), f64::from(defender.evade), 0.9);
        eval_number(&hit_expr, &vars, &mut rng, "hit_rate")?
    };
    let mut rng = BorlandRng::seeded(seed);
    let mut target_hp = defender.hp;
    let mut stats = SimAccumulator::new(
        rounds,
        seed,
        attacker.name.clone(),
        defender.name.clone(),
        analytic_hit,
        Some(PLAYER_ACTION_INTERVAL_MS),
        defender.hp,
        defender.experience,
        options.party_members,
    );
    let weapon = attacker.weapon.clone();
    for _ in 0..rounds {
        let full_hp = target_hp == defender.hp;
        let hit = (rng.random(100) as f64) < analytic_hit;
        let mut damage = 0;
        let mut bonus = false;
        if hit {
            let avg = (attacker.min_damage + attacker.max_damage) / 2;
            let pen_vars = armor_pen_vars(f64::from(avg), f64::from(defender.armor), 0.8);
            let pen = eval_number(&pen_expr, &pen_vars, &mut rng, "armor_pen")?;
            let mut vars = Vars::new();
            vars.insert("hit".to_owned(), FormulaValue::Bool(true));
            vars.insert(
                "min_damage".to_owned(),
                FormulaValue::Number(f64::from(attacker.min_damage)),
            );
            vars.insert(
                "max_damage".to_owned(),
                FormulaValue::Number(f64::from(attacker.max_damage)),
            );
            vars.insert("armor_pen".to_owned(), FormulaValue::Number(pen));
            damage = eval_number(&damage_expr, &vars, &mut rng, "damage")?.trunc() as i32;
            if let Some(weapon) = &weapon
                && weapon.element > 0
                && weapon.element < 7
            {
                let attack_index = weapon.element.min(6) as usize;
                let atk_power = attacker.element_resistances[attack_index];
                let target_index = eval_number(
                    &element_index_expr,
                    &manual_vars(&[("element", f64::from(weapon.element))]),
                    &mut rng,
                    "element_target_index",
                )?
                .trunc() as i32;
                let target_value = defender.weakness_table_value(target_index);
                let score = eval_element_score(
                    &element_score_expr,
                    &mut rng,
                    0.0,
                    f64::from(atk_power),
                    f64::from(target_value),
                )?;
                let mult = eval_element_mult(
                    &element_mult_expr,
                    &mut rng,
                    weapon.element,
                    0.0,
                    f64::from(atk_power),
                    f64::from(target_value),
                    score,
                )?;
                damage = (f64::from(damage) * mult).trunc() as i32;
            }
            if defender.facing == attacker.direction || full_hp {
                bonus = true;
                let mut vars = Vars::new();
                vars.insert("damage".to_owned(), FormulaValue::Number(f64::from(damage)));
                damage = eval_number(&back_expr, &vars, &mut rng, "back_bonus")?.trunc() as i32;
            }
        }
        stats.record(damage, hit, bonus);
        if hit {
            target_hp -= damage;
            if target_hp <= 0 {
                stats.kills_observed += 1;
                target_hp = defender.hp;
            }
        }
    }
    let exp_share = eval_exp_share(
        &exp_share_expr,
        defender.experience,
        options.party_members,
        &mut rng,
    )?;
    Ok(stats.finish(exp_share))
}

fn simulate_melee_npc(
    formulas: &Formulas,
    attacker: &NpcStats,
    defender: &Character,
    rounds: u32,
    seed: u32,
    options: &SimOptions,
) -> Result<SimResult, CombatError> {
    let hit_expr = compile_named(formulas, "npc_attack_hit_rate")?;
    let pen_expr = compile_named(formulas, "armor_pen")?;
    let damage_expr = compile_named(formulas, "damage")?;
    let back_expr = compile_named(formulas, "back_bonus")?;
    let element_score_expr = compile_named(formulas, "element_score")?;
    let element_mult_expr = compile_named(formulas, "element_mult")?;
    let element_index_expr = compile_named(formulas, "element_target_index")?;
    let analytic_hit = {
        let mut rng = BorlandRng::seeded(seed);
        let mut vars = armor_pen_vars(
            f64::from(attacker.accuracy),
            f64::from(defender.evasion),
            0.9,
        );
        let pen = eval_number(&pen_expr, &vars, &mut rng, "armor_pen")?;
        vars.insert("armor_pen".to_owned(), FormulaValue::Number(pen));
        vars.insert(
            "player_sitting".to_owned(),
            FormulaValue::Bool(defender.sitting),
        );
        vars.insert(
            "player_on_chair".to_owned(),
            FormulaValue::Bool(defender.on_chair),
        );
        eval_number(&hit_expr, &vars, &mut rng, "npc_attack_hit_rate")?
    };
    let interval = npc_attack_interval_ms(attacker.spawn_type).map(f64::from);
    let mut rng = BorlandRng::seeded(seed);
    let mut target_hp = defender.hp;
    let mut stats = SimAccumulator::new(
        rounds,
        seed,
        attacker.name.clone(),
        defender.name.clone(),
        analytic_hit,
        interval,
        defender.max_hp,
        0,
        options.party_members,
    );
    for _ in 0..rounds {
        let hit = (rng.random(100) as f64) < analytic_hit;
        let mut damage = 0;
        let mut bonus = false;
        if hit {
            let avg = (attacker.min_damage + attacker.max_damage) / 2;
            let pen_vars = armor_pen_vars(f64::from(avg), f64::from(defender.armor), 0.8);
            let pen = eval_number(&pen_expr, &pen_vars, &mut rng, "armor_pen")?;
            let mut vars = Vars::new();
            vars.insert("hit".to_owned(), FormulaValue::Bool(true));
            vars.insert(
                "min_damage".to_owned(),
                FormulaValue::Number(f64::from(attacker.min_damage)),
            );
            vars.insert(
                "max_damage".to_owned(),
                FormulaValue::Number(f64::from(attacker.max_damage)),
            );
            vars.insert("armor_pen".to_owned(), FormulaValue::Number(pen));
            damage = eval_number(&damage_expr, &vars, &mut rng, "damage")?.trunc() as i32;
            if attacker.element_weakness > 0 && attacker.element_weakness < 7 {
                let atk_power = attacker.weakness_table_value(attacker.element_weakness.max(0));
                let target_index = eval_number(
                    &element_index_expr,
                    &manual_vars(&[("element", f64::from(attacker.element_weakness))]),
                    &mut rng,
                    "element_target_index",
                )?
                .trunc() as i32;
                let target_value = defender
                    .element_resistances
                    .get(target_index.max(0) as usize)
                    .copied()
                    .unwrap_or(0);
                let score = eval_element_score(
                    &element_score_expr,
                    &mut rng,
                    0.0,
                    f64::from(atk_power),
                    f64::from(target_value),
                )?;
                let mult = eval_element_mult(
                    &element_mult_expr,
                    &mut rng,
                    attacker.element_weakness,
                    0.0,
                    f64::from(atk_power),
                    f64::from(target_value),
                    score,
                )?;
                damage = (f64::from(damage) * mult).trunc() as i32;
            }
            if attacker.facing == defender.direction {
                bonus = true;
                let mut vars = Vars::new();
                vars.insert("damage".to_owned(), FormulaValue::Number(f64::from(damage)));
                damage = eval_number(&back_expr, &vars, &mut rng, "back_bonus")?.trunc() as i32;
            }
        }
        stats.record(damage, hit, bonus);
        if hit {
            target_hp -= damage;
            if target_hp <= 0 {
                stats.kills_observed += 1;
                target_hp = defender.max_hp;
            }
        }
    }
    Ok(stats.finish(0))
}

/// Simulates one or more flat heal casts (the heal is constant per cast).
pub fn simulate_heal(
    formulas: &Formulas,
    spell: &SpellStats,
    target_hp: i32,
    target_max_hp: i32,
) -> Result<HealResult, CombatError> {
    let expr = compile_named(formulas, "spell_heal")?;
    let mut rng = BorlandRng::seeded(1);
    let mut vars = Vars::new();
    vars.insert(
        "target_max_hp".to_owned(),
        FormulaValue::Number(f64::from(target_max_hp)),
    );
    vars.insert(
        "target_hp".to_owned(),
        FormulaValue::Number(f64::from(target_hp)),
    );
    vars.insert(
        "spell_hp_heal".to_owned(),
        FormulaValue::Number(f64::from(spell.hp_heal)),
    );
    let after = eval_number(&expr, &vars, &mut rng, "spell_heal")?.trunc() as i32;
    let healed = (after - target_hp).max(0);
    let over_heal = (target_hp + spell.hp_heal - after).max(0);
    Ok(HealResult {
        hp_before: target_hp,
        hp_after: after,
        healed,
        over_heal,
        tp_cost: spell.tp_cost,
    })
}

struct SimAccumulator {
    rounds: u32,
    seed: u32,
    attacker_name: String,
    defender_name: String,
    analytic_hit: f64,
    hits: u32,
    histogram: BTreeMap<i32, u32>,
    sum_damage: i64,
    damage_min: i32,
    damage_max: i32,
    crits: u32,
    interval_ms: Option<f64>,
    target_max_hp: i32,
    exp_per_kill: i32,
    party_members: u32,
    kills_observed: u32,
}

impl SimAccumulator {
    #[allow(clippy::too_many_arguments)]
    fn new(
        rounds: u32,
        seed: u32,
        attacker_name: String,
        defender_name: String,
        analytic_hit: f64,
        interval_ms: Option<f64>,
        target_max_hp: i32,
        exp_per_kill: i32,
        party_members: u32,
    ) -> Self {
        Self {
            rounds,
            seed,
            attacker_name,
            defender_name,
            analytic_hit,
            hits: 0,
            histogram: BTreeMap::new(),
            sum_damage: 0,
            damage_min: i32::MAX,
            damage_max: 0,
            crits: 0,
            interval_ms,
            target_max_hp,
            exp_per_kill,
            party_members: party_members.max(1),
            kills_observed: 0,
        }
    }

    fn record(&mut self, damage: i32, hit: bool, bonus: bool) {
        *self.histogram.entry(damage).or_insert(0) += 1;
        if hit {
            self.hits += 1;
            self.sum_damage += i64::from(damage);
            self.damage_min = self.damage_min.min(damage);
            self.damage_max = self.damage_max.max(damage);
            if bonus {
                self.crits += 1;
            }
        }
    }

    fn finish(self, exp_per_member: i32) -> SimResult {
        let misses = self.rounds.saturating_sub(self.hits);
        let hit_chance_observed = if self.rounds == 0 {
            0.0
        } else {
            f64::from(self.hits) / f64::from(self.rounds) * 100.0
        };
        let damage_avg = if self.hits == 0 {
            0.0
        } else {
            self.sum_damage as f64 / f64::from(self.hits)
        };
        let attack_avg = if self.rounds == 0 {
            0.0
        } else {
            self.sum_damage as f64 / f64::from(self.rounds)
        };
        let damage_min = if self.hits == 0 { 0 } else { self.damage_min };
        let crit_rate = if self.hits == 0 {
            0.0
        } else {
            f64::from(self.crits) / f64::from(self.hits)
        };
        let expected_hits = if damage_avg > 0.0 {
            f64::from(self.target_max_hp) / damage_avg
        } else {
            f64::INFINITY
        };
        let hit_probability = (self.analytic_hit / 100.0).clamp(0.0, 1.0);
        let expected_attacks = if hit_probability > 0.0 {
            expected_hits / hit_probability
        } else {
            f64::INFINITY
        };
        let time_to_kill_ms = self.interval_ms.map(|interval| expected_attacks * interval);
        SimResult {
            rounds: self.rounds,
            seed: self.seed,
            attacker_name: self.attacker_name,
            defender_name: self.defender_name,
            hits: self.hits,
            misses,
            hit_chance_analytic: self.analytic_hit,
            hit_chance_observed,
            damage_min,
            damage_avg,
            damage_max: self.damage_max,
            attack_avg,
            histogram: self.histogram,
            crits: self.crits,
            crit_rate,
            expected_hits,
            expected_attacks,
            interval_ms: self.interval_ms,
            time_to_kill_ms,
            kills_observed: self.kills_observed,
            exp_per_kill: self.exp_per_kill,
            party_members: self.party_members,
            exp_per_member,
        }
    }
}

fn compile_named(formulas: &Formulas, name: &str) -> Result<Expr, CombatError> {
    let field = FormulaField::Named(name.to_owned());
    let expr = formulas
        .get(&field)
        .ok_or_else(|| CombatError::MissingFormula(name.to_owned()))?;
    Ok(Expr::parse(expr)?)
}

fn eval_number(
    expr: &Expr,
    vars: &Vars,
    rng: &mut BorlandRng,
    name: &str,
) -> Result<f64, CombatError> {
    match expr.eval(vars, rng)? {
        FormulaValue::Number(value) => Ok(value),
        FormulaValue::Bool(_) => Err(CombatError::NonNumeric(name.to_owned())),
    }
}

fn eval_i32(expr: &Expr, vars: &Vars, rng: &mut BorlandRng) -> Result<i32, CombatError> {
    Ok(eval_number(expr, vars, rng, "formula")?.trunc() as i32)
}

fn eval_named_i32(
    formulas: &Formulas,
    name: &str,
    vars: &Vars,
    rng: &mut BorlandRng,
) -> Result<i32, CombatError> {
    let expr = compile_named(formulas, name)?;
    Ok(eval_number(&expr, vars, rng, name)?.trunc() as i32)
}

fn eval_group_i32(
    formulas: &Formulas,
    id: u32,
    stat: StatField,
    vars: &Vars,
    rng: &mut BorlandRng,
) -> Result<i32, CombatError> {
    let field = FormulaField::group(id, stat);
    let expr = formulas
        .get(&field)
        .ok_or_else(|| CombatError::MissingFormula(field.to_string()))?;
    let parsed = Expr::parse(expr)?;
    Ok(eval_number(&parsed, vars, rng, &field.to_string())?.trunc() as i32)
}

fn put_num(vars: &mut Vars, name: &str, value: f64) {
    vars.insert(name.to_owned(), FormulaValue::Number(value));
}

#[allow(clippy::too_many_arguments)]
fn character_vars(
    base_stats: &Stats,
    equip_stats: &Stats,
    class_stats: &Stats,
    adj_stats: Stats,
    level: i32,
    experience: i32,
    base_hp: i32,
    base_tp: i32,
    base_sp: i32,
    equip_bonus_hp: i32,
    equip_bonus_tp: i32,
) -> Vars {
    let mut vars = Vars::new();
    put_num(&mut vars, "base_str", f64::from(base_stats.strength));
    put_num(&mut vars, "base_int", f64::from(base_stats.intelligence));
    put_num(&mut vars, "base_wis", f64::from(base_stats.wisdom));
    put_num(&mut vars, "base_agi", f64::from(base_stats.agility));
    put_num(&mut vars, "base_con", f64::from(base_stats.constitution));
    put_num(&mut vars, "base_cha", f64::from(base_stats.charisma));
    put_num(&mut vars, "equip_str", f64::from(equip_stats.strength));
    put_num(&mut vars, "equip_int", f64::from(equip_stats.intelligence));
    put_num(&mut vars, "equip_wis", f64::from(equip_stats.wisdom));
    put_num(&mut vars, "equip_agi", f64::from(equip_stats.agility));
    put_num(&mut vars, "equip_con", f64::from(equip_stats.constitution));
    put_num(&mut vars, "equip_cha", f64::from(equip_stats.charisma));
    put_num(&mut vars, "class_str", f64::from(class_stats.strength));
    put_num(&mut vars, "class_int", f64::from(class_stats.intelligence));
    put_num(&mut vars, "class_wis", f64::from(class_stats.wisdom));
    put_num(&mut vars, "class_agi", f64::from(class_stats.agility));
    put_num(&mut vars, "class_con", f64::from(class_stats.constitution));
    put_num(&mut vars, "class_cha", f64::from(class_stats.charisma));
    put_num(&mut vars, "adj_str", f64::from(adj_stats.strength));
    put_num(&mut vars, "adj_int", f64::from(adj_stats.intelligence));
    put_num(&mut vars, "adj_wis", f64::from(adj_stats.wisdom));
    put_num(&mut vars, "adj_agi", f64::from(adj_stats.agility));
    put_num(&mut vars, "adj_con", f64::from(adj_stats.constitution));
    put_num(&mut vars, "adj_cha", f64::from(adj_stats.charisma));
    put_num(&mut vars, "level", f64::from(level));
    put_num(&mut vars, "experience", f64::from(experience));
    put_num(&mut vars, "base_hp", f64::from(base_hp));
    put_num(&mut vars, "base_tp", f64::from(base_tp));
    put_num(&mut vars, "base_sp", f64::from(base_sp));
    put_num(&mut vars, "equip_bonus_hp", f64::from(equip_bonus_hp));
    put_num(&mut vars, "equip_bonus_tp", f64::from(equip_bonus_tp));
    vars
}

fn manual_vars(pairs: &[(&str, f64)]) -> Vars {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), FormulaValue::Number(*value)))
        .collect()
}

fn hit_rate_vars(accuracy: f64, evade: f64, factor: f64) -> Vars {
    let mut vars = Vars::new();
    vars.insert("accuracy".to_owned(), FormulaValue::Number(accuracy));
    vars.insert("target_evade".to_owned(), FormulaValue::Number(evade));
    vars.insert("factor".to_owned(), FormulaValue::Number(factor));
    vars
}

fn armor_pen_vars(avg_damage: f64, armor: f64, factor: f64) -> Vars {
    let mut vars = Vars::new();
    vars.insert("avg_damage".to_owned(), FormulaValue::Number(avg_damage));
    vars.insert("target_armor".to_owned(), FormulaValue::Number(armor));
    vars.insert("factor".to_owned(), FormulaValue::Number(factor));
    vars
}

fn eval_element_score(
    expr: &Expr,
    rng: &mut BorlandRng,
    element_power: f64,
    atk_power: f64,
    target_value: f64,
) -> Result<f64, CombatError> {
    let mut vars = Vars::new();
    vars.insert(
        "element_power".to_owned(),
        FormulaValue::Number(element_power),
    );
    vars.insert("atk_power".to_owned(), FormulaValue::Number(atk_power));
    vars.insert(
        "target_value".to_owned(),
        FormulaValue::Number(target_value),
    );
    eval_number(expr, &vars, rng, "element_score")
}

#[allow(clippy::too_many_arguments)]
fn eval_element_mult(
    expr: &Expr,
    rng: &mut BorlandRng,
    element: i32,
    element_power: f64,
    atk_power: f64,
    target_value: f64,
    element_score: f64,
) -> Result<f64, CombatError> {
    let mut vars = Vars::new();
    vars.insert(
        "element".to_owned(),
        FormulaValue::Number(f64::from(element)),
    );
    vars.insert(
        "element_power".to_owned(),
        FormulaValue::Number(element_power),
    );
    vars.insert("atk_power".to_owned(), FormulaValue::Number(atk_power));
    vars.insert(
        "target_value".to_owned(),
        FormulaValue::Number(target_value),
    );
    vars.insert(
        "element_score".to_owned(),
        FormulaValue::Number(element_score),
    );
    eval_number(expr, &vars, rng, "element_mult")
}

fn eval_exp_share(
    expr: &Expr,
    experience: i32,
    party_members: u32,
    rng: &mut BorlandRng,
) -> Result<i32, CombatError> {
    if experience <= 0 {
        return Ok(0);
    }
    let mut vars = Vars::new();
    vars.insert(
        "experience".to_owned(),
        FormulaValue::Number(f64::from(experience)),
    );
    vars.insert(
        "members".to_owned(),
        FormulaValue::Number(f64::from(party_members.max(1))),
    );
    Ok(eval_number(expr, &vars, rng, "npc_exp_share")?.trunc() as i32)
}

fn record_int(record: &Record, field: &str) -> i32 {
    match record.get(field) {
        Some(Value::Int(number)) => *number as i32,
        Some(Value::Bool(flag)) => i32::from(*flag),
        _ => 0,
    }
}

/// Reads one of the six character stats from the schema field carrying the
/// matching `stats.*` role. Fields without that role (including schema extras)
/// are ignored, and a custom schema may rename the field while keeping its role.
fn record_stat(project: &Project, table: &str, record: &Record, stat: Stat) -> i32 {
    let Some(schema) = project.schema(table) else {
        return 0;
    };
    let Some(field) = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Stat(stat)))
    else {
        return 0;
    };
    record_int(record, &field.name)
}

fn record_string(record: &Record, field: &str) -> String {
    match record.get(field) {
        Some(Value::Str(text)) => text.clone(),
        _ => String::new(),
    }
}

fn enum_field_int(
    project: &Project,
    table: &str,
    record: &Record,
    field: &str,
    enum_name: &str,
) -> i32 {
    match record.get(field) {
        Some(Value::Int(number)) => *number as i32,
        Some(Value::Enum(variant)) => project
            .schema(table)
            .and_then(|schema: &Schema| schema.enum_def(enum_name))
            .and_then(|definition| definition.value(variant))
            .unwrap_or(0) as i32,
        Some(Value::Bool(flag)) => i32::from(*flag),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formulas::Formulas;
    use crate::project::{Project, blank_record};
    use crate::record::RefValue;

    fn worked_example_character(formulas: &Formulas) -> Character {
        let class = ClassInfo {
            key: None,
            name: "Warrior".to_owned(),
            parent_type: 0,
            stat_group: 0,
            stats: Stats::new(5, 2, 2, 4, 3, 0),
        };
        let weapon = ItemStats {
            key: None,
            name: "Short Sword".to_owned(),
            item_type: 10,
            equip_slot: Some(EquipSlotKind::Weapon),
            subtype: 0,
            min_damage: 5,
            max_damage: 10,
            accuracy: 2,
            weight: 1,
            ..ItemStats::default()
        };
        Character::build(
            formulas,
            CharacterInput {
                class,
                level: 10,
                base_stats: Stats::new(20, 5, 5, 15, 10, 0),
                base_hp: 10,
                base_tp: 10,
                base_sp: 20,
                equipment: vec![weapon],
                direction: 0,
                ..CharacterInput::default()
            },
        )
        .expect("worked example character")
    }

    fn worked_example_rat() -> NpcStats {
        NpcStats {
            key: None,
            name: "Rat".to_owned(),
            npc_type: 1,
            hp: 100,
            min_damage: 3,
            max_damage: 6,
            accuracy: 10,
            evade: 5,
            armor: 4,
            element_weakness: 0,
            element_weakness_damage: 0,
            experience: 10,
            boss: 0,
            child: 0,
            behavior_id: 0,
            level: 1,
            facing: 1,
            spawn_type: 0,
        }
    }

    #[test]
    fn worked_example_effective_stats_match_combat_md_section_8() {
        let formulas = Formulas::defaults();
        let character = worked_example_character(&formulas);
        assert_eq!(character.adj_stats, Stats::new(25, 7, 7, 19, 13, 0));
        assert_eq!(character.class_damage, 8);
        assert_eq!(character.class_accuracy, 6);
        assert_eq!(character.class_evasion, 3);
        assert_eq!(character.class_armor, 3);
        assert_eq!(character.min_damage, 13);
        assert_eq!(character.max_damage, 18);
        assert_eq!(character.accuracy, 8);
        assert_eq!(character.evasion, 3);
        assert_eq!(character.armor, 3);
        // max_weight = min(250, adj_str + 70), and the +2 threshold quirk.
        assert_eq!(character.max_weight, 95);
        assert_eq!(character.weight_limit, 97);
    }

    #[test]
    fn character_level_clamps_to_the_formula_cap() {
        let formulas = Formulas::defaults();
        let high = Character::build(
            &formulas,
            CharacterInput {
                level: 300,
                ..CharacterInput::default()
            },
        )
        .expect("clamped character");
        assert_eq!(high.level, 253);
        let low = Character::build(
            &formulas,
            CharacterInput {
                level: 0,
                ..CharacterInput::default()
            },
        )
        .expect("clamped low character");
        assert_eq!(low.level, 1);
        let mut lowered = formulas.clone();
        lowered.max_level = 100;
        let custom = Character::build(
            &lowered,
            CharacterInput {
                level: 300,
                ..CharacterInput::default()
            },
        )
        .expect("custom cap character");
        assert_eq!(custom.level, 100);
    }

    #[test]
    fn worked_example_hit_rate_damage_table_and_bonus() {
        let formulas = Formulas::defaults();
        let character = worked_example_character(&formulas);
        let rat = worked_example_rat();
        let mut rng = BorlandRng::seeded(1);
        let hit_expr = compile_named(&formulas, "hit_rate").unwrap();
        let hit = eval_number(
            &hit_expr,
            &hit_rate_vars(f64::from(character.accuracy), f64::from(rat.evade), 0.9),
            &mut rng,
            "hit_rate",
        )
        .unwrap();
        assert_eq!(hit, 66.0);

        let pen_expr = compile_named(&formulas, "armor_pen").unwrap();
        let avg = (character.min_damage + character.max_damage) / 2;
        let pen = eval_number(
            &pen_expr,
            &armor_pen_vars(f64::from(avg), f64::from(rat.armor), 0.8),
            &mut rng,
            "armor_pen",
        )
        .unwrap();
        assert_eq!(pen, 90.0);

        let damage_expr = compile_named(&formulas, "damage").unwrap();
        let back_expr = compile_named(&formulas, "back_bonus").unwrap();
        let expected_damage = [11, 12, 13, 14, 15, 16, 17];
        let expected_bonus = [16, 18, 19, 21, 22, 24, 25];
        for r in 0..7 {
            let base = ((90.0f64 * 0.01 * 13.0 + r as f64).trunc()) as i32;
            assert_eq!(base, expected_damage[r as usize]);
            let mut vars = Vars::new();
            vars.insert("damage".to_owned(), FormulaValue::Number(f64::from(base)));
            let bonus = eval_number(&back_expr, &vars, &mut rng, "back_bonus").unwrap() as i32;
            assert_eq!(bonus, expected_bonus[r as usize]);
        }
        // The damage formula with seeded draws matches the manual algorithm.
        let mut rng = BorlandRng::seeded(4242);
        for _ in 0..7 {
            let mut check_rng = rng.clone();
            let expected_r = check_rng.random(7);
            let expected = ((90.0f64 * 0.01 * 13.0 + expected_r as f64).trunc()) as i32;
            let mut vars = Vars::new();
            vars.insert("hit".to_owned(), FormulaValue::Bool(true));
            vars.insert("min_damage".to_owned(), FormulaValue::Number(13.0));
            vars.insert("max_damage".to_owned(), FormulaValue::Number(18.0));
            vars.insert("armor_pen".to_owned(), FormulaValue::Number(90.0));
            let got = eval_number(&damage_expr, &vars, &mut rng, "damage").unwrap() as i32;
            assert_eq!(got, expected);
        }
    }

    #[test]
    fn worked_example_simulation_hit_chance_and_histogram() {
        let formulas = Formulas::defaults();
        let character = worked_example_character(&formulas);
        let rat = worked_example_rat();
        let options = SimOptions::default();
        let result =
            simulate_player_melee(&formulas, &character, &rat, 20_000, 7, &options).unwrap();
        assert_eq!(result.hit_chance_analytic, 66.0);
        assert!(
            (result.hit_chance_observed - 66.0).abs() < 1.0,
            "observed {}%",
            result.hit_chance_observed
        );
        assert_eq!(result.histogram.get(&0).copied(), Some(result.misses));
        for &damage in result.histogram.keys() {
            assert!(
                damage == 0 || (11..=17).contains(&damage) || (16..=25).contains(&damage),
                "unexpected damage {damage}"
            );
        }
        assert!(result.damage_min >= 11);
        assert!(result.damage_max <= 25);
        assert!(result.damage_avg > 11.0 && result.damage_avg < 25.0);
        assert!(result.crits > 0);
        assert!(result.kills_observed > 0);
        assert_eq!(result.exp_per_kill, 10);
        assert_eq!(result.exp_per_member, 10);
        // 100 HP, ~18 average per hit at 66% hit chance, 440 ms per attack.
        assert!(result.expected_hits > 4.0 && result.expected_hits < 9.0);
        assert!(result.time_to_kill_ms.unwrap() > 2000.0);
        assert_eq!(result.interval_ms, Some(440.0));
    }

    #[test]
    fn first_hit_full_hp_bonus_and_undamaged_not_facing() {
        let formulas = Formulas::defaults();
        let character = worked_example_character(&formulas);
        let rat = worked_example_rat();
        let mut seed = 0u32;
        while {
            let mut rng = BorlandRng::seeded(seed);
            rng.random(100) >= 66
        } {
            seed += 1;
        }
        let result =
            simulate_player_melee(&formulas, &character, &rat, 1, seed, &SimOptions::default())
                .unwrap();
        assert_eq!(result.hits, 1);
        let damage = *result.histogram.keys().find(|d| **d != 0).unwrap();
        assert!(
            [16, 18, 19, 21, 22, 24, 25].contains(&damage),
            "first hit at full HP is {damage}"
        );
        assert_eq!(result.crits, 1);
        assert_eq!(result.crit_rate, 1.0);
    }

    #[test]
    fn simulation_is_deterministic_for_a_seed() {
        let formulas = Formulas::defaults();
        let character = worked_example_character(&formulas);
        let rat = worked_example_rat();
        let options = SimOptions::default();
        let first = simulate_player_melee(&formulas, &character, &rat, 500, 123, &options).unwrap();
        let second =
            simulate_player_melee(&formulas, &character, &rat, 500, 123, &options).unwrap();
        assert_eq!(first, second);
        let other = simulate_player_melee(&formulas, &character, &rat, 500, 124, &options).unwrap();
        assert_ne!(first.histogram, other.histogram);
    }

    #[test]
    fn party_share_applies_to_exp_per_kill() {
        let formulas = Formulas::defaults();
        let character = worked_example_character(&formulas);
        let rat = worked_example_rat();
        let solo = simulate_player_melee(&formulas, &character, &rat, 1, 1, &SimOptions::default())
            .unwrap();
        assert_eq!(solo.exp_per_member, 10);
        let party = simulate_player_melee(
            &formulas,
            &character,
            &rat,
            1,
            1,
            &SimOptions { party_members: 3 },
        )
        .unwrap();
        assert_eq!(party.exp_per_member, (10 + 10 / 3) / 3);
        assert_eq!(party.party_members, 3);
    }

    #[test]
    fn npc_melee_and_sitting_rule() {
        let formulas = Formulas::defaults();
        let character = worked_example_character(&formulas);
        let rat = worked_example_rat();
        let result = simulate_npc_melee(
            &formulas,
            &rat,
            &character,
            1000,
            99,
            &SimOptions::default(),
        )
        .unwrap();
        // Combat_CalcArmorPen(10, 3, 0.9): 10 > 3*0.9+3+1=6.7 -> 90.
        assert_eq!(result.hit_chance_analytic, 90.0);
        assert_eq!(result.interval_ms, Some(400.0));
        assert_eq!(
            result.crits, 0,
            "rat facing 1 differs from player direction 0"
        );
        assert_eq!(result.exp_per_kill, 0);
        let mut sitting = character.clone();
        sitting.sitting = true;
        let result =
            simulate_npc_melee(&formulas, &rat, &sitting, 100, 99, &SimOptions::default()).unwrap();
        assert_eq!(result.hit_chance_analytic, 100.0);
    }

    #[test]
    fn player_spell_and_heal_use_the_formulas() {
        let formulas = Formulas::defaults();
        let mut caster = worked_example_character(&formulas);
        caster.element_resistances[6] = 20;
        let rat = worked_example_rat();
        let spell = SpellStats {
            key: None,
            name: "Fireball".to_owned(),
            skill_type: 1,
            target_type: 0,
            tp_cost: 10,
            sp_cost: 0,
            cast_time: 2,
            element: 6,
            element_power: 10,
            min_damage: 10,
            max_damage: 20,
            hp_heal: 0,
        };
        let result = simulate_player_spell(
            &formulas,
            &caster,
            &spell,
            &rat,
            2000,
            5,
            &SimOptions::default(),
        )
        .unwrap();
        assert_eq!(result.hit_chance_analytic, 71.0);
        assert_eq!(result.interval_ms, Some(600.0));
        assert_eq!(result.crits, 0);
        assert!(result.damage_avg > 15.0);
        assert_eq!(result.exp_per_kill, 10);

        let mut heal = spell.clone();
        heal.skill_type = 0;
        heal.target_type = 1;
        heal.hp_heal = 100;
        let healed = simulate_heal(&formulas, &heal, 30, 100).unwrap();
        assert_eq!(healed.hp_after, 100);
        assert_eq!(healed.healed, 70);
        assert_eq!(healed.over_heal, 30);
        let healed = simulate_heal(&formulas, &heal, 80, 200).unwrap();
        assert_eq!(healed.hp_after, 180);
        assert_eq!(healed.healed, 100);
        assert_eq!(healed.over_heal, 0);

        let not_attack = SpellStats {
            skill_type: 0,
            ..spell
        };
        assert!(matches!(
            simulate_player_spell(
                &formulas,
                &caster,
                &not_attack,
                &rat,
                10,
                1,
                &SimOptions::default()
            ),
            Err(CombatError::NotAttackSpell(_))
        ));
    }

    #[test]
    fn bracer_quirk_and_record_bindings() {
        let formulas = Formulas::defaults();
        let mut project = Project::from_preset("0.3.x", "Combat Bindings", "0.3.x").unwrap();

        let class_schema = project.schema("classes").unwrap().clone();
        let mut class_record = blank_record(&class_schema);
        class_record.insert("name".into(), Value::Str("Warrior".into()));
        class_record.insert("stat_group".into(), Value::Int(0));
        class_record.insert("str".into(), Value::Int(5));
        class_record.insert("intl".into(), Value::Int(2));
        class_record.insert("wis".into(), Value::Int(2));
        class_record.insert("agi".into(), Value::Int(4));
        class_record.insert("con".into(), Value::Int(3));
        let class_key = Key::new("warrior").unwrap();
        project.insert_record("classes", class_key.clone(), class_record);

        let item_schema = project.schema("items").unwrap().clone();
        let mut weapon = blank_record(&item_schema);
        weapon.insert("name".into(), Value::Str("Short Sword".into()));
        weapon.insert("type".into(), Value::Enum("Weapon".into()));
        weapon.insert("min_damage".into(), Value::Int(5));
        weapon.insert("max_damage".into(), Value::Int(10));
        weapon.insert("accuracy".into(), Value::Int(2));
        let weapon_key = Key::new("short_sword").unwrap();
        project.insert_record("items", weapon_key.clone(), weapon);

        let mut bracer = blank_record(&item_schema);
        bracer.insert("name".into(), Value::Str("Copper Bracer".into()));
        bracer.insert("type".into(), Value::Enum("Bracer".into()));
        bracer.insert("min_damage".into(), Value::Int(4));
        let bracer_key = Key::new("copper_bracer").unwrap();
        project.insert_record("items", bracer_key.clone(), bracer);

        let npc_schema = project.schema("npcs").unwrap().clone();
        let mut npc_record = blank_record(&npc_schema);
        npc_record.insert("name".into(), Value::Str("Rat".into()));
        npc_record.insert("type".into(), Value::Enum("Passive".into()));
        npc_record.insert("hp".into(), Value::Int(100));
        npc_record.insert("min_damage".into(), Value::Int(3));
        npc_record.insert("max_damage".into(), Value::Int(6));
        npc_record.insert("accuracy".into(), Value::Int(10));
        npc_record.insert("evade".into(), Value::Int(5));
        npc_record.insert("armor".into(), Value::Int(4));
        npc_record.insert("experience".into(), Value::Int(10));
        let npc_key = Key::new("rat").unwrap();
        project.insert_record("npcs", npc_key.clone(), npc_record);

        let spell_schema = project.schema("spells").unwrap().clone();
        let mut spell_record = blank_record(&spell_schema);
        spell_record.insert("name".into(), Value::Str("Heal".into()));
        spell_record.insert("type".into(), Value::Enum("Heal".into()));
        spell_record.insert("target_type".into(), Value::Enum("Self".into()));
        spell_record.insert("tp_cost".into(), Value::Int(5));
        spell_record.insert("cast_time".into(), Value::Int(2));
        spell_record.insert("hp_heal".into(), Value::Int(100));
        let spell_key = Key::new("heal").unwrap();
        project.insert_record("spells", spell_key.clone(), spell_record);

        let class = ClassInfo::from_project(&project, &class_key).unwrap();
        assert_eq!(class.stat_group, 0);
        assert_eq!(class.stats, Stats::new(5, 2, 2, 4, 3, 0));
        let item = ItemStats::from_project(&project, &weapon_key).unwrap();
        assert_eq!(item.item_type, 10);
        assert_eq!(item.min_damage, 5);
        let bracer_stats = ItemStats::from_project(&project, &bracer_key).unwrap();
        assert_eq!(bracer_stats.item_type, 21);
        let npc = NpcStats::from_project(&project, &npc_key).unwrap();
        assert_eq!(npc.npc_type, 1);
        assert_eq!(npc.hp, 100);
        assert_eq!(npc.experience, 10);
        let spell = SpellStats::from_project(&project, &spell_key).unwrap();
        assert_eq!(spell.skill_type, 0);
        assert_eq!(spell.target_type, 1);
        assert_eq!(spell.hp_heal, 100);

        let character = Character::from_project(
            &formulas,
            &project,
            &class_key,
            10,
            Stats::new(20, 5, 5, 15, 10, 0),
            &[weapon_key, bracer_key],
        )
        .unwrap();
        // Weapon 5 + bracer 4 counted once + class 8: the original server's
        // double bracer1 count is not inherited (M4.7 Q1).
        assert_eq!(character.equip_min_damage, 9);
        assert_eq!(character.min_damage, 17);

        // The simulator uses the same single-count equipment sum. Face the
        // target away so most hits do not add the facing bonus; the minimum
        // landed damage is 15 (90% * 17), not 19 from a doubled bracer.
        let mut npc = npc;
        npc.facing = 1;
        let result =
            simulate_player_melee(&formulas, &character, &npc, 2000, 7, &SimOptions::default())
                .unwrap();
        assert!(result.hits > 0 && result.misses > 0, "{result:?}");
        assert!(
            result
                .histogram
                .keys()
                .any(|damage| (15..=17).contains(damage)),
            "single-counted bracer damage range missing: {:?}",
            result.histogram.keys().collect::<Vec<_>>()
        );
        assert!(
            result.histogram.keys().all(|damage| *damage != 19),
            "doubled bracer min damage should not appear: {:?}",
            result.histogram.keys().collect::<Vec<_>>()
        );
        // Kit out sanity: NPC vars and character vars evaluate formulas.
        assert!(character.formula_vars().contains_key("adj_str"));
        assert!(npc.formula_vars().contains_key("npc_max_hp"));
        // Unused reference helper import check.
        let _ = RefValue::None;
    }
}
