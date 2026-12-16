//! `formulas.toml`: project formulas and class stat groups (M4.5 F6).
//!
//! The project file is canonical TOML at the project root. Named formulas
//! hold infix expressions ([`crate::formula`]) and a designer-facing doc
//! comment; class stat groups hold the four class-derived expressions for
//! each `stat_group` byte. The defaults reproduce the original server
//! (`docs/combat.md` §1-§5), including its documented quirks.

use std::fmt;

use indexmap::IndexMap;
use thiserror::Error;

use crate::formula::{BorlandRng, Expr, Value, Vars};

/// The project file name for the formula set.
pub const FORMULAS_FILE: &str = "formulas.toml";
/// Current formulas.toml format version.
pub const FORMULAS_FORMAT_VERSION: u32 = 1;
/// Default character level cap (`max_level` in `formulas.toml`).
pub const DEFAULT_MAX_LEVEL: i32 = 253;

/// The canonical order of the built-in named formulas.
pub const DEFAULT_FORMULA_ORDER: &[&str] = &[
    "hp",
    "tp",
    "sp",
    "max_weight",
    "weight_limit",
    "level_up_hp",
    "level_up_tp",
    "level_up_sp",
    "exp_to_level",
    "hp_regen",
    "tp_regen",
    "npc_regen",
    "hp_drain",
    "tp_drain",
    "spike_damage",
    "equip_min_damage",
    "hit_rate",
    "armor_pen",
    "damage",
    "back_bonus",
    "element_score",
    "element_mult",
    "element_target_index",
    "npc_attack_hit_rate",
    "spell_heal",
    "cast_timestamp",
    "npc_exp_share",
];

/// One named formula with its doc comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaDef {
    pub expr: String,
    pub doc: String,
}

/// One stat group's four class-derived expressions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatGroup {
    pub doc: String,
    pub damage: String,
    pub accuracy: String,
    pub evade: String,
    pub armor: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StatField {
    Damage,
    Accuracy,
    Evade,
    Armor,
}

impl StatField {
    pub const ALL: [Self; 4] = [Self::Damage, Self::Accuracy, Self::Evade, Self::Armor];

    pub fn key(self) -> &'static str {
        match self {
            Self::Damage => "damage",
            Self::Accuracy => "accuracy",
            Self::Evade => "evade",
            Self::Armor => "armor",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Damage => "Damage",
            Self::Accuracy => "Accuracy",
            Self::Evade => "Evade",
            Self::Armor => "Armor",
        }
    }
}

/// Identifies one editable expression in `formulas.toml`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FormulaField {
    Named(String),
    StatGroup { id: u32, stat: StatField },
}

impl FormulaField {
    pub fn named(name: impl Into<String>) -> Self {
        Self::Named(name.into())
    }

    pub fn group(id: u32, stat: StatField) -> Self {
        Self::StatGroup { id, stat }
    }
}

impl fmt::Display for FormulaField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => f.write_str(name),
            Self::StatGroup { id, stat } => write!(f, "class.{id}.{}", stat.key()),
        }
    }
}

/// Errors loading or saving `formulas.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FormulasError {
    #[error("invalid formulas.toml: {0}")]
    Toml(String),
    #[error("invalid formulas.toml: {0}")]
    Invalid(String),
    #[error("unsupported formulas.toml format_version {version} (expected {expected})")]
    UnsupportedVersion { version: u32, expected: u32 },
}

/// The project formula set.
#[derive(Debug, Clone, PartialEq)]
pub struct Formulas {
    pub format_version: u32,
    /// Character level cap; the experience table stops here and the
    /// simulator clamps levels to `1..=max_level`.
    pub max_level: i32,
    pub formulas: IndexMap<String, FormulaDef>,
    pub stat_groups: std::collections::BTreeMap<u32, StatGroup>,
}

impl Default for Formulas {
    fn default() -> Self {
        Self::defaults()
    }
}

impl Formulas {
    /// The original server defaults from `docs/combat.md`.
    pub fn defaults() -> Self {
        let mut formulas = IndexMap::new();
        let mut add = |name: &str, expr: &str, doc: &str| {
            formulas.insert(
                name.to_owned(),
                FormulaDef {
                    expr: expr.to_owned(),
                    doc: doc.to_owned(),
                },
            );
        };

        add(
            "hp",
            "min(64000, trunc(base_hp + floor((level + 10) / 10) * (adj_con * 1.25)) + equip_bonus_hp)",
            "Maximum HP (combat.md §1.4): base_hp plus level_mult=floor((level+10)/10) times adj_con*1.25, truncated into max_hp, then equip_bonus_hp, capped at 64000.",
        );
        add(
            "tp",
            "min(64000, trunc(trunc(base_tp + floor((level + 10) / 10) * (adj_int * 1.25)) + floor((level + 10) / 10) * (adj_wis * 0.75)) + equip_bonus_tp)",
            "Maximum TP (combat.md §1.4): base_tp plus level_mult*adj_int*1.25 and level_mult*adj_wis*0.75, each assignment truncated into max_tp, then equip_bonus_tp, capped at 64000.",
        );
        add(
            "sp",
            "min(64000, trunc(trunc(base_sp + floor((level + 10) / 10) * floor((adj_con + 1) / 3)) + floor((level + 10) / 10) * floor((adj_con + 1) / 3)))",
            "Maximum SP (combat.md §1.4): base_sp plus the same floor((adj_con+1)/3) bonus twice scaled by level_mult; capped at 64000.",
        );
        add(
            "max_weight",
            "min(250, adj_str + 70)",
            "Maximum carried weight (combat.md §1.4): effective STR plus 70, capped at WEIGHT_DISPLAY_MAX 250.",
        );
        add(
            "weight_limit",
            "max_weight + 2",
            "Encumbrance threshold (combat.md §1.4, §2.3): attacks and spells are refused only when weight_limit < weight_current, allowing two extra weight units. original-server quirk; see combat.md §9.6",
        );
        add(
            "level_up_hp",
            "min(64000, base_hp + 2 + random(2) + floor(level / 10))",
            "New base_hp on level-up (combat.md §1.4), with level = the new level; consumes one random(2) draw, then TP consumes the next.",
        );
        add(
            "level_up_tp",
            "min(64000, base_tp + 2 + random(2))",
            "New base_tp on level-up (combat.md §1.4); consumes the second random(2) draw of the level-up.",
        );
        add(
            "level_up_sp",
            "min(64000, base_sp + 1 + floor(level / 20))",
            "New base_sp on level-up (combat.md §1.4), with level = the new level.",
        );
        add(
            "exp_to_level",
            "level > 0 ? trunc(((level * 1.1) * (level * 1.1)) * (level * 1.1) * 100.0) : 0",
            "Experience required to reach a level (combat.md §1.6): Game::Exp_RequiredForLevel truncates level*1.1*(level*1.1)*(level*1.1)*100.0; level <= 0 gives 0. The exp table stops at max_level (253); original-server quirk; see combat.md §9.2.",
        );
        add(
            "hp_regen",
            "sitting ? floor(max_hp / 5) + 1 : floor(max_hp / 10) + 1",
            "Player HP regenerated per game minute (combat.md §1.4): max_hp/5 + 1 while sitting, max_hp/10 + 1 standing, clamped to max_hp by the caller.",
        );
        add(
            "tp_regen",
            "sitting ? floor(max_tp / 5) + 1 : floor(max_tp / 10) + 1",
            "Player TP regenerated per game minute (combat.md §1.4): max_tp/5 + 1 while sitting, max_tp/10 + 1 standing, clamped to max_tp by the caller.",
        );
        add(
            "npc_regen",
            "floor(npc_max_hp / 10) + 1",
            "NPC HP regenerated every 451 NPC ticks (combat.md §1.4): npc_max_hp/10 + 1 capped at npc_max_hp.",
        );
        add(
            "hp_drain",
            "max(1, floor(max_hp / 10))",
            "Map HP-drain effect per second (combat.md §4.4): a tenth of max_hp, at least 1 and never the last point.",
        );
        add(
            "tp_drain",
            "max(1, floor(max_tp / 10))",
            "Map TP-drain effect per second (combat.md §4.4): a tenth of max_tp, at least 1 and never the last point.",
        );
        add(
            "spike_damage",
            "max(1, floor(max_hp / 5))",
            "Spike tile damage per second (combat.md §4.4): a fifth of max_hp, at least 1.",
        );
        add(
            "equip_min_damage",
            "weapon_min_damage + shield_min_damage + armor_min_damage + hat_min_damage + boots_min_damage + gloves_min_damage + accessory_min_damage + belt_min_damage + necklace_min_damage + ring1_min_damage + ring2_min_damage + armlet1_min_damage + armlet2_min_damage + bracer1_min_damage + bracer2_min_damage",
            "Sum of equipped items' min_damage (combat.md §1.5). Each slot, including bracer1, is counted once; the original server's double bracer1 count at V/Packets.cpp:8826-8827 is a bug and is not inherited (combat.md §9.5).",
        );
        add(
            "hit_rate",
            "accuracy < target_evade ? (accuracy < max(0, target_evade - target_evade * factor) ? 20 : trunc(50 - ((target_evade - accuracy) / (target_evade - max(0, target_evade - target_evade * factor))) * 30)) : (accuracy > target_evade ? (accuracy > target_evade * factor + target_evade + 1 ? 80 : trunc(50 + ((accuracy - target_evade) / ((target_evade * factor + target_evade + 1) - target_evade)) * 30)) : 50)",
            "Combat_CalcHitRate (combat.md §2.1): 20..80, 50 when equal, factor sets the span (player melee uses factor 0.9).",
        );
        add(
            "armor_pen",
            "avg_damage < target_armor ? (avg_damage < max(0, target_armor - target_armor * factor) ? 10 : trunc(50 - ((target_armor - avg_damage) / (target_armor - max(0, target_armor - target_armor * factor))) * 40)) : (avg_damage > target_armor ? (avg_damage > target_armor * factor + target_armor + 1 ? 90 : trunc(50 + ((avg_damage - target_armor) / ((target_armor * factor + target_armor + 1) - target_armor)) * 40)) : 50)",
            "Combat_CalcArmorPen (combat.md §2.1): 10..90, 50 when equal, factor sets the span (damage uses 0.8). Spell and NPC hit checks reuse it with factor 0.9. original-server quirk; see combat.md §9.8",
        );
        add(
            "damage",
            "hit ? max(1, trunc(armor_pen * 0.01 * max(min_damage, 1) + random(max_damage - min_damage + 2))) : 0",
            "Common damage roll (combat.md §2.2): on a hit, armor_pen% of min_damage plus random(max_damage-min_damage+2), truncated and at least 1; miss is 0 without consuming the damage RNG draw.",
        );
        add(
            "back_bonus",
            "damage + floor(damage / 2)",
            "Facing/back or full-HP/first-hit bonus (combat.md §2.6): damage += damage/2. The original has no random critical roll.",
        );
        add(
            "element_score",
            "floor(floor((min(element_power + atk_power, 100) + min(element_power + atk_power, 100) + min(target_value, 100)) / 3) / 3) + 15",
            "Combat_ElementScore (combat.md §5.1): each input capped at 100, score=(2*a+t)/3 then score/3+15; every division is integer division.",
        );
        add(
            "element_mult",
            "element == 0 ? 1.0 : (element == 2 ? (atk_power + floor(element_power / 10) + 8) / 100.0 + 1.0 : (target_value > 0 ? element_score / 100.0 + 1.0 : 1.0))",
            "Combat_CalcElementMult (combat.md §5.1): Dark (2) uses atk_power + element_power/10 + 8 ignoring target_value; other elements with target_value > 0 use element_score/100+1; otherwise 1.0. original-server quirk; see combat.md §9.3 (mapping oddities) and §9.14 (short narrowing).",
        );
        add(
            "element_target_index",
            "element == 1 ? 2 : (element == 2 ? 1 : (element == 3 ? 6 : (element == 4 ? 3 : (element == 5 ? 4 : (element == 6 ? 5 : 0)))))",
            "Defender element table index for an attack element (combat.md §5.2): Light->2, Dark->1, Earth->6, Wind->3, Water->4, Fire->5, None->0. original-server quirk; see combat.md §9.3",
        );
        add(
            "npc_attack_hit_rate",
            "player_sitting || player_on_chair ? 100 : armor_pen",
            "NPC -> player hit percentage (combat.md §2.4): 100 when the player is sitting or on a chair, otherwise armor_pen(npc.accuracy, player.evasion, 0.9).",
        );
        add(
            "spell_heal",
            "min(target_max_hp, target_hp + spell_hp_heal)",
            "Heal spell HP restored (combat.md §3.4): the spell's flat hp_heal, clamped to the target's max HP; no stat scaling or dice roll.",
        );
        add(
            "cast_timestamp",
            "30 * spell_cast_time + request_client_tick - 1",
            "Spell cast timestamp check (combat.md §3.2): 30 hundredths of a second per cast_time unit plus the request client tick minus 1.",
        );
        add(
            "npc_exp_share",
            "members < 2 ? experience : max(1, floor((experience + (experience > 3 && members > 2 ? floor(experience / members) : 0)) / members))",
            "Party experience share per member (combat.md §4.1): with 3+ same-map members and experience > 3, adds floor(experience/members) before dividing; result is at least 1. Pass members=1 for a solo kill.",
        );

        let mut stat_groups = std::collections::BTreeMap::new();
        stat_groups.insert(
            0,
            StatGroup {
                doc: "Stat group 0 (Melee in EOSERV's formulas.ini): class derived damage/accuracy/evade/armor (combat.md §1.3, V/Packets.cpp:8431-8435). Uses adjusted stats including the class's own ECF stats.".to_owned(),
                damage: "floor(adj_str / 3)".to_owned(),
                accuracy: "floor(adj_agi / 3)".to_owned(),
                evade: "floor(adj_agi / 5)".to_owned(),
                armor: "floor(adj_con / 4)".to_owned(),
            },
        );
        stat_groups.insert(
            1,
            StatGroup {
                doc: "Stat group 1 (Rogue): class derived damage/accuracy/evade/armor (combat.md §1.3, V/Packets.cpp:8436-8445).".to_owned(),
                damage: "floor(adj_str / 5)".to_owned(),
                accuracy: "floor(adj_agi / 3)".to_owned(),
                evade: "floor(adj_agi / 3)".to_owned(),
                armor: "floor(adj_con / 4)".to_owned(),
            },
        );
        stat_groups.insert(
            2,
            StatGroup {
                doc: "Stat group 2 (Magic): class derived damage/accuracy/evade/armor (combat.md §1.3, V/Packets.cpp:8446-8455).".to_owned(),
                damage: "floor(adj_int / 3)".to_owned(),
                accuracy: "floor(adj_wis / 3)".to_owned(),
                evade: "floor(adj_agi / 4)".to_owned(),
                armor: "floor(adj_con / 5)".to_owned(),
            },
        );
        stat_groups.insert(
            3,
            StatGroup {
                doc: "Stat group 3 (Archer): class derived damage/accuracy/evade/armor (combat.md §1.3, V/Packets.cpp:8456-8465).".to_owned(),
                damage: "floor(adj_str / 6)".to_owned(),
                accuracy: "floor(adj_agi / 5)".to_owned(),
                evade: "floor(adj_agi / 4)".to_owned(),
                armor: "floor(adj_con / 5)".to_owned(),
            },
        );
        stat_groups.insert(
            4,
            StatGroup {
                doc: "Stat group 4 (Peasant in EOSERV's formulas.ini): all zero; any other stat_group value also matches none of the original if-blocks and gives zero class-derived stats (combat.md §1.3, V/Packets.cpp:8430-8462; original-server quirk beyond the four groups, see combat.md §9.15).".to_owned(),
                damage: "0".to_owned(),
                accuracy: "0".to_owned(),
                evade: "0".to_owned(),
                armor: "0".to_owned(),
            },
        );

        // Preserve the canonical order even if a closure call was missed.
        let mut ordered = IndexMap::new();
        for name in DEFAULT_FORMULA_ORDER {
            if let Some(def) = formulas.shift_remove(*name) {
                ordered.insert((*name).to_owned(), def);
            }
        }
        for (name, def) in formulas {
            ordered.insert(name, def);
        }

        Self {
            format_version: FORMULAS_FORMAT_VERSION,
            max_level: DEFAULT_MAX_LEVEL,
            formulas: ordered,
            stat_groups,
        }
    }

    /// Parses `formulas.toml` and normalises its order canonically.
    pub fn from_toml(text: &str) -> Result<Self, FormulasError> {
        let value: toml::Value = toml::from_str(text)
            .map_err(|error| FormulasError::Toml(error.message().to_owned()))?;
        let table = value
            .as_table()
            .ok_or_else(|| FormulasError::Invalid("top level must be a table".to_owned()))?;
        let version = table
            .get("format_version")
            .and_then(toml::Value::as_integer)
            .ok_or_else(|| FormulasError::Invalid("missing format_version".to_owned()))?;
        if version != i64::from(FORMULAS_FORMAT_VERSION) {
            return Err(FormulasError::UnsupportedVersion {
                version: version.clamp(0, i64::from(u32::MAX)) as u32,
                expected: FORMULAS_FORMAT_VERSION,
            });
        }
        let max_level = match table.get("max_level") {
            Some(value) => value
                .as_integer()
                .and_then(|number| i32::try_from(number).ok())
                .filter(|number| *number >= 1)
                .ok_or_else(|| {
                    FormulasError::Invalid("max_level must be a positive integer".to_owned())
                })?,
            None => DEFAULT_MAX_LEVEL,
        };
        let formulas_table = table
            .get("formulas")
            .and_then(toml::Value::as_table)
            .ok_or_else(|| FormulasError::Invalid("missing [formulas] table".to_owned()))?;
        let mut formulas = IndexMap::new();
        for (name, value) in formulas_table {
            let entry = value.as_table().ok_or_else(|| {
                FormulasError::Invalid(format!("formula `{name}` must be a table"))
            })?;
            let expr = entry
                .get("expr")
                .and_then(toml::Value::as_str)
                .ok_or_else(|| {
                    FormulasError::Invalid(format!("formula `{name}` needs a string `expr`"))
                })?
                .to_owned();
            let doc = entry
                .get("doc")
                .and_then(toml::Value::as_str)
                .unwrap_or("")
                .to_owned();
            formulas.insert(name.clone(), FormulaDef { expr, doc });
        }
        let mut stat_groups = std::collections::BTreeMap::new();
        if let Some(groups) = table.get("stat_groups") {
            let groups = groups.as_table().ok_or_else(|| {
                FormulasError::Invalid("`stat_groups` must be a table".to_owned())
            })?;
            for (id_text, value) in groups {
                let id = id_text.parse::<u32>().map_err(|_| {
                    FormulasError::Invalid(format!("invalid stat group id `{id_text}`"))
                })?;
                let group = value.as_table().ok_or_else(|| {
                    FormulasError::Invalid(format!("stat group {id} must be a table"))
                })?;
                let field = |name: &str| -> Result<String, FormulasError> {
                    group
                        .get(name)
                        .and_then(toml::Value::as_str)
                        .map(str::to_owned)
                        .ok_or_else(|| {
                            FormulasError::Invalid(format!(
                                "stat group {id} needs a string `{name}`"
                            ))
                        })
                };
                let doc = group
                    .get("doc")
                    .and_then(toml::Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                stat_groups.insert(
                    id,
                    StatGroup {
                        doc,
                        damage: field("damage")?,
                        accuracy: field("accuracy")?,
                        evade: field("evade")?,
                        armor: field("armor")?,
                    },
                );
            }
        }
        let mut parsed = Self {
            format_version: FORMULAS_FORMAT_VERSION,
            max_level,
            formulas,
            stat_groups,
        };
        parsed.normalize_order();
        Ok(parsed)
    }

    /// Serialises the formula set canonically (stable formula order and fields).
    pub fn to_toml(&self) -> String {
        use crate::record::toml::{emit_key, emit_string};

        let mut out = String::new();
        out.push_str("format_version = ");
        out.push_str(&self.format_version.to_string());
        out.push('\n');
        out.push_str("max_level = ");
        out.push_str(&self.max_level.to_string());
        out.push('\n');

        let ordered = self.ordered_names();
        for name in ordered {
            let Some(def) = self.formulas.get(&name) else {
                continue;
            };
            out.push('\n');
            out.push_str("[formulas.");
            out.push_str(&emit_key(&name));
            out.push_str("]\n");
            out.push_str("expr = ");
            emit_string(&mut out, &def.expr);
            out.push('\n');
            out.push_str("doc = ");
            emit_string(&mut out, &def.doc);
            out.push('\n');
        }
        for (id, group) in &self.stat_groups {
            out.push('\n');
            out.push_str(&format!("[stat_groups.{id}]\n"));
            out.push_str("doc = ");
            emit_string(&mut out, &group.doc);
            out.push('\n');
            for (key, value) in [
                ("damage", &group.damage),
                ("accuracy", &group.accuracy),
                ("evade", &group.evade),
                ("armor", &group.armor),
            ] {
                out.push_str(key);
                out.push_str(" = ");
                emit_string(&mut out, value);
                out.push('\n');
            }
        }
        out
    }

    fn ordered_names(&self) -> Vec<String> {
        let mut names = Vec::with_capacity(self.formulas.len());
        for name in DEFAULT_FORMULA_ORDER {
            if self.formulas.contains_key(*name) {
                names.push((*name).to_owned());
            }
        }
        let mut extras: Vec<String> = self
            .formulas
            .keys()
            .filter(|name| !DEFAULT_FORMULA_ORDER.contains(&name.as_str()))
            .cloned()
            .collect();
        extras.sort();
        names.extend(extras);
        names
    }

    fn normalize_order(&mut self) {
        let names = self.ordered_names();
        let old = std::mem::take(&mut self.formulas);
        for name in names {
            if let Some(def) = old.get(&name) {
                self.formulas.insert(name, def.clone());
            }
        }
    }

    /// Clamps a character level to the simulator's `1..=max_level` range.
    pub fn clamp_level(&self, level: i32) -> i32 {
        level.clamp(1, self.max_level.max(1))
    }

    /// Experience required for levels `0..=max_level`, from `exp_to_level`.
    ///
    /// The table stops at `max_level` (default 253); there are no entries
    /// above the cap.
    pub fn exp_table(&self) -> Result<Vec<i64>, FormulasError> {
        let def = self
            .formulas
            .get("exp_to_level")
            .ok_or_else(|| FormulasError::Invalid("missing formula `exp_to_level`".to_owned()))?;
        let expr = Expr::parse(&def.expr)
            .map_err(|error| FormulasError::Invalid(format!("exp_to_level: {error}")))?;
        let mut rng = BorlandRng::seeded(1);
        let mut table = Vec::with_capacity((self.max_level.max(0) as usize) + 1);
        for level in 0..=self.max_level {
            let mut vars = Vars::new();
            vars.insert("level".to_owned(), Value::Number(f64::from(level)));
            let value = expr
                .eval(&vars, &mut rng)
                .map_err(|error| FormulasError::Invalid(format!("exp_to_level: {error}")))?
                .as_number()
                .map_err(|error| FormulasError::Invalid(format!("exp_to_level: {error}")))?;
            table.push(value.trunc() as i64);
        }
        Ok(table)
    }

    pub fn get(&self, field: &FormulaField) -> Option<&str> {
        match field {
            FormulaField::Named(name) => self.formulas.get(name).map(|def| def.expr.as_str()),
            FormulaField::StatGroup { id, stat } => {
                let group = self.stat_groups.get(id)?;
                Some(match stat {
                    StatField::Damage => &group.damage,
                    StatField::Accuracy => &group.accuracy,
                    StatField::Evade => &group.evade,
                    StatField::Armor => &group.armor,
                })
            }
        }
    }

    /// Sets one expression and returns the previous value (or `None` if absent).
    pub fn set(&mut self, field: &FormulaField, expr: String) -> Option<String> {
        let slot = match field {
            FormulaField::Named(name) => self.formulas.get_mut(name).map(|def| &mut def.expr),
            FormulaField::StatGroup { id, stat } => {
                self.stat_groups.get_mut(id).map(|group| match stat {
                    StatField::Damage => &mut group.damage,
                    StatField::Accuracy => &mut group.accuracy,
                    StatField::Evade => &mut group.evade,
                    StatField::Armor => &mut group.armor,
                })
            }
        }?;
        Some(std::mem::replace(slot, expr))
    }

    pub fn doc(&self, field: &FormulaField) -> Option<&str> {
        match field {
            FormulaField::Named(name) => self.formulas.get(name).map(|def| def.doc.as_str()),
            FormulaField::StatGroup { id, .. } => {
                self.stat_groups.get(id).map(|group| group.doc.as_str())
            }
        }
    }

    pub fn default_expr(field: &FormulaField) -> Option<String> {
        let defaults = Self::defaults();
        defaults.get(field).map(str::to_owned)
    }

    /// Every editable item in canonical list order: named formulas then stat
    /// groups (damage, accuracy, evade, armor).
    pub fn items(&self) -> Vec<(FormulaField, String)> {
        let mut items: Vec<(FormulaField, String)> = self
            .ordered_names()
            .into_iter()
            .map(|name| {
                let caption = name.clone();
                (FormulaField::Named(name), caption)
            })
            .collect();
        for id in self.stat_groups.keys() {
            for stat in StatField::ALL {
                items.push((
                    FormulaField::group(*id, stat),
                    format!("class.{id}.{}", stat.key()),
                ));
            }
        }
        items
    }
}

/// Sensible sample values for the live preview in the Formulas document.
///
/// These mirror the worked example and common preset values; users can edit
/// them freely in the document.
pub fn sample_value(name: &str) -> Option<Value> {
    let number = |value: f64| Some(Value::Number(value));
    match name {
        "level" => number(10.0),
        "stat_points" => number(27.0),
        "skill_points" => number(36.0),
        "experience" => number(100.0),
        "base_str" => number(20.0),
        "base_int" => number(5.0),
        "base_wis" => number(5.0),
        "base_agi" => number(15.0),
        "base_con" => number(10.0),
        "base_cha" => number(0.0),
        "adj_str" => number(25.0),
        "adj_int" => number(7.0),
        "adj_wis" => number(7.0),
        "adj_agi" => number(19.0),
        "adj_con" => number(13.0),
        "adj_cha" => number(0.0),
        "class_str" => number(5.0),
        "class_int" => number(2.0),
        "class_wis" => number(2.0),
        "class_agi" => number(4.0),
        "class_con" => number(3.0),
        "class_cha" => number(0.0),
        "equip_bonus_hp" => number(0.0),
        "equip_bonus_tp" => number(0.0),
        "base_hp" => number(10.0),
        "base_tp" => number(10.0),
        "base_sp" => number(20.0),
        "max_hp" => number(100.0),
        "max_tp" => number(50.0),
        "max_sp" => number(40.0),
        "max_weight" => number(95.0),
        "weight_current" => number(20.0),
        "min_damage" => number(13.0),
        "max_damage" => number(18.0),
        "accuracy" => number(8.0),
        "evasion" => number(3.0),
        "armor" => number(3.0),
        "target_evade" => number(5.0),
        "target_armor" => number(4.0),
        "target_value" => number(20.0),
        "avg_damage" => number(15.0),
        "factor" => number(0.9),
        "hit" => Some(Value::Bool(true)),
        "damage" => number(15.0),
        "armor_pen" => number(90.0),
        "element" => number(0.0),
        "element_power" => number(0.0),
        "atk_power" => number(0.0),
        "element_score" => number(15.0),
        "npc_max_hp" => number(100.0),
        "npc_accuracy" => number(10.0),
        "player_sitting" => Some(Value::Bool(false)),
        "player_on_chair" => Some(Value::Bool(false)),
        "sitting" => Some(Value::Bool(false)),
        "spell_hp_heal" => number(100.0),
        "target_hp" => number(50.0),
        "target_max_hp" => number(100.0),
        "spell_cast_time" => number(2.0),
        "request_client_tick" => number(100.0),
        "members" => number(1.0),
        "weapon_min_damage" => number(5.0),
        "bracer1_min_damage" => number(0.0),
        _ if name.ends_with("_min_damage") => number(0.0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formula::{BorlandRng, Expr, Vars};

    fn vars(pairs: &[(&str, f64)]) -> Vars {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), Value::Number(*value)))
            .collect()
    }

    fn eval_formula(formulas: &Formulas, name: &str, pairs: &[(&str, f64)]) -> f64 {
        let expr = Expr::parse(formulas.formulas[name].expr.as_str()).expect("formula parses");
        let mut rng = BorlandRng::seeded(1);
        expr.eval(&vars(pairs), &mut rng)
            .expect("formula evaluates")
            .as_number()
            .unwrap()
    }

    #[test]
    fn defaults_cover_documented_formulas_and_parse() {
        let formulas = Formulas::defaults();
        for name in DEFAULT_FORMULA_ORDER {
            let def = formulas
                .formulas
                .get(*name)
                .unwrap_or_else(|| panic!("missing default formula `{name}`"));
            Expr::parse(&def.expr).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert!(!def.doc.trim().is_empty(), "{name} needs a doc comment");
        }
        for (id, group) in &formulas.stat_groups {
            assert!(!group.doc.trim().is_empty(), "group {id} doc");
            for stat in StatField::ALL {
                let expr = formulas
                    .get(&FormulaField::group(*id, stat))
                    .expect("group field");
                Expr::parse(expr).unwrap_or_else(|error| panic!("class.{id}.{:?}: {error}", stat));
            }
        }
        assert_eq!(formulas.stat_groups.len(), 5);
        assert_eq!(formulas.max_level, DEFAULT_MAX_LEVEL);
        assert_eq!(formulas.max_level, 253);
    }

    #[test]
    fn formulas_toml_round_trips_canonically() {
        let formulas = Formulas::defaults();
        let text = formulas.to_toml();
        assert!(
            text.starts_with("format_version = 1\nmax_level = 253\n"),
            "{text}"
        );
        let parsed = Formulas::from_toml(&text).expect("parse formulas.toml");
        assert_eq!(parsed, formulas);
        assert_eq!(parsed.to_toml(), text, "canonical bytes are stable");
        // Older files without max_level load the 253 cap and canonicalise it.
        let legacy = text.replace("max_level = 253\n", "");
        let legacy_parsed = Formulas::from_toml(&legacy).expect("legacy formulas.toml");
        assert_eq!(legacy_parsed.max_level, 253);
        assert_eq!(legacy_parsed.to_toml(), text);
        // Reordering whole formula sections in the input still serialises canonically.
        let hp_start = text.find("[formulas.hp]").unwrap();
        let tp_start = text.find("[formulas.tp]").unwrap();
        let sp_start = text.find("[formulas.sp]").unwrap();
        let swapped = format!(
            "{}{}{}{}",
            &text[..hp_start],
            &text[tp_start..sp_start],
            &text[hp_start..tp_start],
            &text[sp_start..]
        );
        let reparsed = Formulas::from_toml(&swapped).expect("parse reordered");
        assert_eq!(reparsed.to_toml(), text);
    }

    #[test]
    fn defaults_match_worked_example_and_hand_cases() {
        let f = Formulas::defaults();
        // §1.4 HP/TP/SP/max weight.
        assert_eq!(
            eval_formula(
                &f,
                "hp",
                &[
                    ("base_hp", 10.0),
                    ("level", 10.0),
                    ("adj_con", 13.0),
                    ("equip_bonus_hp", 0.0),
                ]
            ),
            42.0
        );
        assert_eq!(
            eval_formula(
                &f,
                "tp",
                &[
                    ("base_tp", 10.0),
                    ("level", 10.0),
                    ("adj_int", 7.0),
                    ("adj_wis", 7.0),
                    ("equip_bonus_tp", 0.0),
                ]
            ),
            37.0
        );
        assert_eq!(
            eval_formula(
                &f,
                "sp",
                &[("base_sp", 20.0), ("level", 10.0), ("adj_con", 13.0),]
            ),
            20.0 + 2.0 * 4.0 + 2.0 * 4.0
        );
        assert_eq!(eval_formula(&f, "max_weight", &[("adj_str", 25.0)]), 95.0);
        assert_eq!(
            eval_formula(&f, "weight_limit", &[("max_weight", 250.0)]),
            252.0
        );
        assert_eq!(eval_formula(&f, "exp_to_level", &[("level", 1.0)]), 133.0);
        assert_eq!(eval_formula(&f, "exp_to_level", &[("level", 2.0)]), 1064.0);
        assert_eq!(eval_formula(&f, "exp_to_level", &[("level", 3.0)]), 3593.0);
        // The exp table stops at max_level = 253 (levels 0..=253).
        let table = f.exp_table().expect("exp table");
        assert_eq!(table.len(), 254);
        assert_eq!(table[0], 0);
        assert_eq!(table[1], 133);
        assert_eq!(table[2], 1064);
        assert_eq!(table[3], 3593);
        assert_eq!(
            table[253],
            eval_formula(&f, "exp_to_level", &[("level", 253.0)]) as i64
        );
        let short = Formulas::from_toml(&f.to_toml().replace("max_level = 253", "max_level = 10"))
            .expect("custom cap");
        assert_eq!(short.exp_table().expect("short table").len(), 11);
        // Simulator levels clamp to 1..=max_level.
        assert_eq!(f.clamp_level(0), 1);
        assert_eq!(f.clamp_level(-5), 1);
        assert_eq!(f.clamp_level(252), 252);
        assert_eq!(f.clamp_level(253), 253);
        assert_eq!(f.clamp_level(999), 253);
        // Bracer slot 1 is counted once, not twice (M4.7 Q1).
        let slots = [
            "weapon",
            "shield",
            "armor",
            "hat",
            "boots",
            "gloves",
            "accessory",
            "belt",
            "necklace",
            "ring1",
            "ring2",
            "armlet1",
            "armlet2",
            "bracer1",
            "bracer2",
        ];
        let mut pairs: Vec<(String, f64)> = slots
            .iter()
            .map(|slot| (format!("{slot}_min_damage"), 0.0))
            .collect();
        pairs.push(("weapon_min_damage".to_owned(), 5.0));
        pairs.push(("bracer1_min_damage".to_owned(), 4.0));
        let pairs_ref: Vec<(&str, f64)> = pairs
            .iter()
            .map(|(name, value)| (name.as_str(), *value))
            .collect();
        assert_eq!(eval_formula(&f, "equip_min_damage", &pairs_ref), 9.0);
        // §2.1 helpers.
        assert_eq!(
            eval_formula(
                &f,
                "hit_rate",
                &[("accuracy", 8.0), ("target_evade", 5.0), ("factor", 0.9)]
            ),
            66.0
        );
        assert_eq!(
            eval_formula(
                &f,
                "armor_pen",
                &[("avg_damage", 15.0), ("target_armor", 4.0), ("factor", 0.8)]
            ),
            90.0
        );
        // §5 element multiplier.
        assert_eq!(
            eval_formula(
                &f,
                "element_score",
                &[
                    ("element_power", 0.0),
                    ("atk_power", 20.0),
                    ("target_value", 20.0)
                ]
            ),
            21.0
        );
        assert_eq!(
            eval_formula(
                &f,
                "element_mult",
                &[
                    ("element", 2.0),
                    ("element_power", 10.0),
                    ("atk_power", 0.0),
                    ("target_value", 0.0),
                    ("element_score", 15.0),
                ]
            ),
            1.09
        );
        // §4.1 party share: solo, pair and bonus with three members.
        assert_eq!(
            eval_formula(
                &f,
                "npc_exp_share",
                &[("experience", 10.0), ("members", 1.0)]
            ),
            10.0
        );
        assert_eq!(
            eval_formula(
                &f,
                "npc_exp_share",
                &[("experience", 10.0), ("members", 2.0)]
            ),
            5.0
        );
        assert_eq!(
            eval_formula(
                &f,
                "npc_exp_share",
                &[("experience", 10.0), ("members", 3.0)]
            ),
            ((10 + 3) / 3) as f64
        );
        // §1.3 class groups.
        let group_eval = |id: u32, stat: StatField, adj: &[(&str, f64)]| -> f64 {
            let field = FormulaField::group(id, stat);
            let expr = Expr::parse(f.get(&field).unwrap()).unwrap();
            let mut rng = BorlandRng::seeded(1);
            expr.eval(&vars(adj), &mut rng)
                .unwrap()
                .as_number()
                .unwrap()
        };
        assert_eq!(group_eval(0, StatField::Damage, &[("adj_str", 25.0)]), 8.0);
        assert_eq!(
            group_eval(0, StatField::Accuracy, &[("adj_agi", 19.0)]),
            6.0
        );
        assert_eq!(group_eval(0, StatField::Evade, &[("adj_agi", 19.0)]), 3.0);
        assert_eq!(group_eval(0, StatField::Armor, &[("adj_con", 13.0)]), 3.0);
        assert_eq!(group_eval(2, StatField::Damage, &[("adj_int", 7.0)]), 2.0);
        assert_eq!(group_eval(4, StatField::Damage, &[("adj_str", 99.0)]), 0.0);
    }

    #[test]
    fn quirks_are_marked_in_default_docs() {
        let formulas = Formulas::defaults();
        let checks = [
            ("exp_to_level", "original-server quirk; see combat.md §9.2"),
            ("element_mult", "original-server quirk; see combat.md §9.3"),
            (
                "element_target_index",
                "original-server quirk; see combat.md §9.3",
            ),
            ("weight_limit", "original-server quirk; see combat.md §9.6"),
        ];
        for (name, marker) in checks {
            let doc = &formulas.formulas[name].doc;
            assert!(doc.contains(marker), "{name}: {doc}");
        }
        let equip = &formulas.formulas["equip_min_damage"].doc;
        assert!(equip.contains("counted once"), "{equip}");
        assert!(!equip.contains("original-server quirk"), "{equip}");
    }
}
