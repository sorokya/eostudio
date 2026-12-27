//! Signature catalogue (D37): actions and rules with dialects, parameters and docs.
//!
//! The built-in catalogue is `catalog.toml` in this crate. A project may override or extend it
//! with a file of the same shape (for example `schema/quests.toml`); see [`Catalog::merged`].
//! Every entry cites the source it was taken from.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ast::Dialect;
use crate::env::RefKind;

/// The built-in catalogue text.
pub const DEFAULT_CATALOG_TOML: &str = include_str!("../catalog.toml");

/// Whether a catalogue entry is an action or a rule (condition).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CallKind {
    Action,
    Rule,
}

impl CallKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Action => "action",
            Self::Rule => "rule",
        }
    }
}

/// Parameter types from DESIGN.md §6.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamType {
    Int,
    String,
    State,
    /// An NPC record id; symbolic form `@npc:key`.
    Npc,
    /// A quest NPC behaviour/vendor id; also symbolic form `@npc:key`, resolved through
    /// the NPC schema's `behavior_id` role.
    NpcBehavior,
    /// An item id; symbolic form `@item:key`.
    Item,
    /// A map id; symbolic form `@map:key`.
    Map,
    /// A class id; symbolic form `@class:key`.
    Class,
    /// A spell id; symbolic form `@spell:key`.
    Spell,
    /// A quest id; symbolic form `@quest:key`.
    Quest,
    CoordX,
    CoordY,
}

impl ParamType {
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "int" | "integer" | "number" => Some(Self::Int),
            "string" | "text" => Some(Self::String),
            "state" => Some(Self::State),
            "npc" | "npc_record" | "npc_record_id" => Some(Self::Npc),
            "npc_behavior" | "npc_behavior_id" | "behavior" => Some(Self::NpcBehavior),
            "item" => Some(Self::Item),
            "map" => Some(Self::Map),
            "class" => Some(Self::Class),
            "spell" => Some(Self::Spell),
            "quest" => Some(Self::Quest),
            "coord_x" | "x" => Some(Self::CoordX),
            "coord_y" | "y" => Some(Self::CoordY),
            _ => None,
        }
    }

    /// The spelling used in `catalog.toml`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Int => "int",
            Self::String => "string",
            Self::State => "state",
            Self::Npc => "npc",
            Self::NpcBehavior => "npc_behavior",
            Self::Item => "item",
            Self::Map => "map",
            Self::Class => "class",
            Self::Spell => "spell",
            Self::Quest => "quest",
            Self::CoordX => "coord_x",
            Self::CoordY => "coord_y",
        }
    }

    /// The default parameter type for a reference kind (used when no catalogue call
    /// parameter is available). NPC references default to the record id.
    pub fn from_ref_kind(kind: RefKind) -> Self {
        match kind {
            RefKind::Item => Self::Item,
            RefKind::Npc => Self::Npc,
            RefKind::Map => Self::Map,
            RefKind::Class => Self::Class,
            RefKind::Spell => Self::Spell,
            RefKind::Quest => Self::Quest,
        }
    }

    /// The symbolic-reference kind accepted by this type, if it is a typed reference.
    pub fn ref_kind(self) -> Option<RefKind> {
        match self {
            Self::Npc | Self::NpcBehavior => Some(RefKind::Npc),
            Self::Item => Some(RefKind::Item),
            Self::Map => Some(RefKind::Map),
            Self::Class => Some(RefKind::Class),
            Self::Spell => Some(RefKind::Spell),
            Self::Quest => Some(RefKind::Quest),
            Self::Int | Self::String | Self::State | Self::CoordX | Self::CoordY => None,
        }
    }

    /// Whether the argument is written as a symbolic reference in project sources.
    pub fn is_reference(self) -> bool {
        self.ref_kind().is_some()
    }

    /// Whether this is a coordinate component (completion offers the map picker in the UI).
    pub fn is_coordinate(self) -> bool {
        matches!(self, Self::CoordX | Self::CoordY)
    }
}

/// One catalogue parameter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub ty: ParamType,
    pub optional: bool,
    pub default: Option<String>,
}

impl Param {
    /// Signature-hint text, for example `npc: npc` or `npc: npc_behavior`.
    pub fn label(&self) -> String {
        let mut label = self.name.clone();
        if self.optional {
            label.push('?');
        }
        label.push_str(": ");
        label.push_str(self.ty.name());
        if let Some(default) = &self.default {
            label.push_str(" = ");
            label.push_str(default);
        }
        label
    }
}

/// One action or rule in the catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogEntry {
    /// Canonical display spelling (for example `AddNpcText`).
    pub name: String,
    pub kind: CallKind,
    pub dialects: Vec<Dialect>,
    pub params: Vec<Param>,
    /// One-line documentation.
    pub doc: String,
    /// Source citation for the entry.
    pub source: String,
}

impl CatalogEntry {
    pub fn supports(&self, dialect: Dialect) -> bool {
        self.dialects.contains(&dialect)
    }

    pub fn min_args(&self) -> usize {
        self.params.iter().filter(|param| !param.optional).count()
    }

    pub fn max_args(&self) -> usize {
        self.params.len()
    }

    pub fn param(&self, index: usize) -> Option<&Param> {
        self.params.get(index)
    }

    /// Renders `Name(param: type, ...)` for signature help and completion details.
    pub fn signature(&self) -> String {
        let params: Vec<String> = self.params.iter().map(Param::label).collect();
        format!("{}({})", self.name, params.join(", "))
    }

    pub fn dialect_note(&self) -> String {
        let names: Vec<&str> = self.dialects.iter().map(|dialect| dialect.name()).collect();
        format!("{} ({})", self.name, names.join(", "))
    }
}

/// Error loading or merging a catalogue TOML file.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CatalogError {
    #[error("invalid quest catalogue TOML: {0}")]
    Toml(String),
    #[error("invalid quest catalogue entry `{entry}`: {message}")]
    Entry { entry: String, message: String },
}

#[derive(Debug, Deserialize)]
struct CatalogFile {
    #[allow(dead_code)]
    schema: Option<i64>,
    #[serde(default)]
    actions: Vec<EntryDef>,
    #[serde(default)]
    rules: Vec<EntryDef>,
}

#[derive(Debug, Deserialize)]
struct EntryDef {
    name: String,
    dialects: Vec<String>,
    #[serde(default)]
    params: Vec<ParamDef>,
    doc: String,
    source: String,
}

#[derive(Debug, Deserialize)]
struct ParamDef {
    name: String,
    #[serde(rename = "type")]
    ty: String,
    #[serde(default)]
    optional: bool,
    #[serde(default)]
    default: Option<String>,
}

/// A merged signature catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Catalog {
    actions: BTreeMap<String, CatalogEntry>,
    rules: BTreeMap<String, CatalogEntry>,
}

impl Catalog {
    /// Parses the built-in `catalog.toml`.
    pub fn default_catalog() -> Self {
        Self::try_default_catalog().unwrap_or_else(|_| Self::empty())
    }

    /// Parses the built-in `catalog.toml`, returning an error instead of an empty catalogue.
    pub fn try_default_catalog() -> Result<Self, CatalogError> {
        Self::from_toml(DEFAULT_CATALOG_TOML)
    }

    pub fn empty() -> Self {
        Self::default()
    }

    /// Parses a catalogue TOML document.
    pub fn from_toml(text: &str) -> Result<Self, CatalogError> {
        let mut catalog = Self::empty();
        catalog.merge_toml(text)?;
        Ok(catalog)
    }

    /// Merges an override/extend catalogue (same shape as `catalog.toml`) into this one.
    /// Entries with the same kind and name (case-insensitively) replace the existing entry;
    /// other entries are added.
    pub fn merge_toml(&mut self, text: &str) -> Result<(), CatalogError> {
        let file: CatalogFile =
            toml::from_str(text).map_err(|error| CatalogError::Toml(error.to_string()))?;
        for (kind, defs) in [
            (CallKind::Action, file.actions),
            (CallKind::Rule, file.rules),
        ] {
            for def in defs {
                let entry = convert_entry(kind, def)?;
                let key = entry.name.to_ascii_lowercase();
                match kind {
                    CallKind::Action => {
                        self.actions.insert(key, entry);
                    }
                    CallKind::Rule => {
                        self.rules.insert(key, entry);
                    }
                }
            }
        }
        Ok(())
    }

    /// Returns a copy with an override TOML merged in.
    pub fn merged(&self, override_toml: &str) -> Result<Self, CatalogError> {
        let mut out = self.clone();
        out.merge_toml(override_toml)?;
        Ok(out)
    }

    /// Parses the built-in catalogue and merges a project override such as
    /// `schema/quests.toml` (pass `None` for the default catalogue alone).
    pub fn with_override(override_toml: Option<&str>) -> Result<Self, CatalogError> {
        let mut catalog = Self::try_default_catalog()?;
        if let Some(override_toml) = override_toml {
            catalog.merge_toml(override_toml)?;
        }
        Ok(catalog)
    }

    /// Merges another catalogue into this one (entries from `other` replace same-named ones).
    pub fn merge_catalog(&mut self, other: &Catalog) {
        for entry in other.entries() {
            let key = entry.name.to_ascii_lowercase();
            match entry.kind {
                CallKind::Action => {
                    self.actions.insert(key, entry.clone());
                }
                CallKind::Rule => {
                    self.rules.insert(key, entry.clone());
                }
            }
        }
    }

    /// Looks up an entry by kind and name, ignoring case.
    pub fn entry(&self, kind: CallKind, name: &str) -> Option<&CatalogEntry> {
        let key = name.to_ascii_lowercase();
        match kind {
            CallKind::Action => self.actions.get(&key),
            CallKind::Rule => self.rules.get(&key),
        }
    }

    /// Looks up an entry that supports `dialect`.
    pub fn entry_for(&self, kind: CallKind, name: &str, dialect: Dialect) -> Option<&CatalogEntry> {
        self.entry(kind, name)
            .filter(|entry| entry.supports(dialect))
    }

    /// Iterates actions sorted by name.
    pub fn actions(&self) -> impl Iterator<Item = &CatalogEntry> {
        self.actions.values()
    }

    /// Iterates rules sorted by name.
    pub fn rules(&self) -> impl Iterator<Item = &CatalogEntry> {
        self.rules.values()
    }

    /// Iterates all entries: actions first, then rules, each sorted by name.
    pub fn entries(&self) -> impl Iterator<Item = &CatalogEntry> {
        self.actions.values().chain(self.rules.values())
    }

    /// Iterates actions valid for `dialect`.
    pub fn actions_for(&self, dialect: Dialect) -> impl Iterator<Item = &CatalogEntry> {
        self.actions
            .values()
            .filter(move |entry| entry.supports(dialect))
    }

    /// Iterates rules valid for `dialect`.
    pub fn rules_for(&self, dialect: Dialect) -> impl Iterator<Item = &CatalogEntry> {
        self.rules
            .values()
            .filter(move |entry| entry.supports(dialect))
    }

    pub fn action_count(&self) -> usize {
        self.actions.len()
    }

    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    pub fn len(&self) -> usize {
        self.actions.len() + self.rules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.actions.is_empty() && self.rules.is_empty()
    }

    /// Finds the entry matching a call name and the role it was used in. Rules fall back to
    /// actions for rule/if actions.
    pub fn classify_call(
        &self,
        name: &str,
        role: CallKind,
        dialect: Dialect,
    ) -> CallClassification<'_> {
        if let Some(entry) = self.entry(role, name) {
            if entry.supports(dialect) {
                return CallClassification::Valid(entry);
            }
            return CallClassification::DialectUnsupported(entry);
        }
        // A rule action is an action; checking the opposite table helps distinguish unknown
        // action/rule from a role mix-up.
        let other_kind = match role {
            CallKind::Action => CallKind::Rule,
            CallKind::Rule => CallKind::Action,
        };
        if let Some(entry) = self.entry(other_kind, name) {
            if entry.supports(dialect) {
                return CallClassification::WrongRole(entry);
            }
            return CallClassification::DialectUnsupported(entry);
        }
        CallClassification::Unknown
    }
}

/// Result of classifying a call against the catalogue.
#[derive(Debug, Clone, Copy)]
pub enum CallClassification<'a> {
    Valid(&'a CatalogEntry),
    /// The name exists but not in this dialect.
    DialectUnsupported(&'a CatalogEntry),
    /// The name exists as the other kind (action used as rule or vice versa).
    WrongRole(&'a CatalogEntry),
    Unknown,
}

fn convert_entry(kind: CallKind, def: EntryDef) -> Result<CatalogEntry, CatalogError> {
    let name = def.name.trim().to_owned();
    if name.is_empty() {
        return Err(CatalogError::Entry {
            entry: String::new(),
            message: "entry has an empty name".to_owned(),
        });
    }
    if def.dialects.is_empty() {
        return Err(CatalogError::Entry {
            entry: name,
            message: "dialects must list at least one dialect".to_owned(),
        });
    }
    let mut dialects = Vec::new();
    for dialect_name in &def.dialects {
        let Some(dialect) = Dialect::parse_name(dialect_name) else {
            return Err(CatalogError::Entry {
                entry: name,
                message: format!("unknown dialect `{dialect_name}`"),
            });
        };
        if !dialects.contains(&dialect) {
            dialects.push(dialect);
        }
    }
    dialects.sort();
    let mut params = Vec::with_capacity(def.params.len());
    let mut seen_optional = false;
    for param_def in def.params {
        let param_name = param_def.name.trim().to_owned();
        if param_name.is_empty() {
            return Err(CatalogError::Entry {
                entry: name,
                message: "parameter has an empty name".to_owned(),
            });
        }
        let Some(ty) = ParamType::parse(&param_def.ty) else {
            return Err(CatalogError::Entry {
                entry: name,
                message: format!(
                    "parameter `{param_name}` has unknown type `{}`",
                    param_def.ty
                ),
            });
        };
        let optional = param_def.optional || param_def.default.is_some();
        if optional {
            seen_optional = true;
        } else if seen_optional {
            return Err(CatalogError::Entry {
                entry: name,
                message: format!(
                    "required parameter `{param_name}` cannot follow an optional parameter"
                ),
            });
        }
        params.push(Param {
            name: param_name,
            ty,
            optional,
            default: param_def.default,
        });
    }
    if def.doc.trim().is_empty() {
        return Err(CatalogError::Entry {
            entry: name,
            message: "entry has no documentation".to_owned(),
        });
    }
    if def.source.trim().is_empty() {
        return Err(CatalogError::Entry {
            entry: name,
            message: "entry has no source citation".to_owned(),
        });
    }
    Ok(CatalogEntry {
        name,
        kind,
        dialects,
        params,
        doc: def.doc.trim().to_owned(),
        source: def.source.trim().to_owned(),
    })
}
