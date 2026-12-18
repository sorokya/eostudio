//! Character combat state derived from project records and formulas (M4.5 F6).
//!
//! Builds character stats and equipment/class bonuses from project records and
//! evaluates the project's `formulas.toml` formulas. Every formula is an infix
//! expression from [`crate::formula`]; defaults reproduce the original server
//! exactly (`docs/combat.md` §1-§5).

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
}

/// Errors from building character combat state or evaluating its formulas.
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

        let class = ClassInfo::from_project(&project, &class_key).unwrap();
        assert_eq!(class.stat_group, 0);
        assert_eq!(class.stats, Stats::new(5, 2, 2, 4, 3, 0));
        let item = ItemStats::from_project(&project, &weapon_key).unwrap();
        assert_eq!(item.item_type, 10);
        assert_eq!(item.min_damage, 5);
        let bracer_stats = ItemStats::from_project(&project, &bracer_key).unwrap();
        assert_eq!(bracer_stats.item_type, 21);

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

        // Unused reference helper import check.
        let _ = RefValue::None;
    }
}
