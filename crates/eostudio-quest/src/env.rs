//! Symbolic references and the project lookup trait.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::catalog::{Catalog, ParamType};

/// The table kinds a symbolic reference can point at (DESIGN.md §4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefKind {
    Item,
    /// An NPC (`npcs` table key, `@npc:key`). Whether the number is the NPC record id
    /// or the quest NPC behaviour id is chosen by the catalogue parameter type.
    Npc,
    Map,
    Class,
    Spell,
    Quest,
}

impl RefKind {
    pub const ALL: [RefKind; 6] = [
        RefKind::Item,
        RefKind::Npc,
        RefKind::Map,
        RefKind::Class,
        RefKind::Spell,
        RefKind::Quest,
    ];

    /// The sigil word used after `@` (`item`, `npc`, ...).
    pub fn name(self) -> &'static str {
        match self {
            Self::Item => "item",
            Self::Npc => "npc",
            Self::Map => "map",
            Self::Class => "class",
            Self::Spell => "spell",
            Self::Quest => "quest",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "item" => Some(Self::Item),
            "npc" => Some(Self::Npc),
            "map" => Some(Self::Map),
            "class" => Some(Self::Class),
            "spell" => Some(Self::Spell),
            "quest" => Some(Self::Quest),
            _ => None,
        }
    }
}

impl fmt::Display for RefKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A symbolic reference such as `@item:gold` (DESIGN.md §4.4).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SymbolicRef {
    pub kind: RefKind,
    pub key: String,
}

impl SymbolicRef {
    pub fn new(kind: RefKind, key: impl Into<String>) -> Self {
        Self {
            kind,
            key: key.into(),
        }
    }

    /// Parses `@kind:key` (without surrounding whitespace).
    pub fn parse(text: &str) -> Option<Self> {
        let rest = text.strip_prefix('@')?;
        let (kind, key) = rest.split_once(':')?;
        let kind = RefKind::parse(kind)?;
        if !is_valid_key(key) {
            return None;
        }
        Some(Self {
            kind,
            key: key.to_owned(),
        })
    }

    /// The canonical spelling `@kind:key`.
    pub fn text(&self) -> String {
        format!("@{}:{}", self.kind.name(), self.key)
    }
}

impl fmt::Display for SymbolicRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "@{}:{}", self.kind.name(), self.key)
    }
}

/// Key characters accepted in a symbolic reference.
pub fn is_valid_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b'/'))
}

/// One candidate key returned by [`QuestEnv::list_keys`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefCandidate {
    pub key: String,
    /// Human-readable display name (for example the item name).
    pub display: Option<String>,
}

impl RefCandidate {
    pub fn new(key: impl Into<String>, display: Option<String>) -> Self {
        Self {
            key: key.into(),
            display,
        }
    }
}

/// Project lookups needed by completion, quick fixes and validation.
///
/// Implementations live in the application/project layer so this crate stays wasm-clean and
/// free of filesystem access.
pub trait QuestEnv {
    /// Resolves a symbolic reference to its numeric id for a catalogue parameter type.
    /// An `npc` parameter uses the NPC record id; an `npc_behavior` parameter uses the
    /// NPC's quest behaviour id.
    fn resolve_ref(&self, reference: &SymbolicRef, param: ParamType) -> Option<i64>;

    /// Formats a numeric id as a symbolic reference (the reverse of [`Self::resolve_ref`]).
    fn format_ref(&self, param: ParamType, id: i64) -> Option<SymbolicRef>;

    /// Lists the keys behind a reference parameter type, sorted deterministically.
    fn list_keys(&self, param: ParamType) -> Vec<RefCandidate>;

    /// Returns a display name for a symbolic reference in a parameter type, if known.
    fn display_name(&self, reference: &SymbolicRef, param: ParamType) -> Option<String>;

    /// The merged signature catalogue used by the project (D37).
    fn catalog(&self) -> &Catalog;
}
