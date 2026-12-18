//! Symbolic references and the project lookup trait.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::catalog::Catalog;

/// The table kinds a symbolic reference can point at (DESIGN.md §4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefKind {
    Item,
    /// An NPC record id (`npcs` table, `@npc:key`). Used by rules such as KilledNpcs
    /// that compare against the NPC record's own id (etheos src/npc.cpp:946).
    Npc,
    /// A quest NPC's behaviour/vendor id (`npcs` table key, `@npc_behavior:key`).
    /// Used by dialogue actions and TalkedToNpc (etheos src/quest.cpp:421,1057).
    NpcBehavior,
    Map,
    Class,
    Spell,
}

impl RefKind {
    pub const ALL: [RefKind; 6] = [
        RefKind::Item,
        RefKind::Npc,
        RefKind::NpcBehavior,
        RefKind::Map,
        RefKind::Class,
        RefKind::Spell,
    ];

    /// The sigil word used after `@` (`item`, `npc`, ...).
    pub fn name(self) -> &'static str {
        match self {
            Self::Item => "item",
            Self::Npc => "npc",
            Self::NpcBehavior => "npc_behavior",
            Self::Map => "map",
            Self::Class => "class",
            Self::Spell => "spell",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "item" => Some(Self::Item),
            "npc" => Some(Self::Npc),
            "npc_behavior" => Some(Self::NpcBehavior),
            "map" => Some(Self::Map),
            "class" => Some(Self::Class),
            "spell" => Some(Self::Spell),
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
    /// Resolves a symbolic reference to its numeric id in the project, if known.
    fn resolve_ref(&self, reference: &SymbolicRef) -> Option<i64>;

    /// Formats a numeric id as a symbolic reference (the reverse of [`Self::resolve_ref`]).
    fn format_ref(&self, kind: RefKind, id: i64) -> Option<SymbolicRef>;

    /// Lists the keys of the table behind a reference kind, sorted deterministically.
    fn list_keys(&self, kind: RefKind) -> Vec<RefCandidate>;

    /// Returns a display name for a symbolic reference, if known.
    fn display_name(&self, reference: &SymbolicRef) -> Option<String>;

    /// The merged signature catalogue used by the project (D37).
    fn catalog(&self) -> &Catalog;
}
