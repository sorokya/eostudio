//! Player-data id migrations (DESIGN.md §4.3, §11 M11).
//!
//! Whenever an export changes the numeric id of a key used by an earlier
//! export, one guarded SQL script is generated for each configured server
//! schema and database engine. The mapping is the previous committed id lock
//! and the new lock (`IdMapping::between`).
//!
//! Server schemas and column citations:
//! - eo-verity: `../eo-verity/server/sql/schema.sqlite.sql`,
//!   `../eo-verity/server/sql/schema.mysql.sql`;
//!   packed player blobs: `../eo-verity/server/src/game/Players.cpp:200-285,
//!   351-365`, decoded in `../eo-verity/server/src/game/Packets.cpp:1935-2090`.
//! - EOSERV/etheos: `../etheos/install.sql`;
//!   packed player fields: `../etheos/src/character.cpp:62-188, 388-525,
//!   2267-2276` (`id,amount;`, `a,b,...`, `id,level;`, `id,state,progress;`).
//! - REOSERV: `../reoserv/data/migrations/0001-bootstrap.sqlite.sql` and
//!   `0001-bootstrap.mysql.sql`; `npc_kills` JSON:
//!   `../reoserv/src/character/load.rs:81-103`,
//!   `../reoserv/src/character/update.rs:283-297`.

use std::collections::BTreeMap;
use std::fmt;

use eostudio_core::idlock::IdMapping;
use eostudio_core::project::{ServerSchema, SqlEngine, content_hash};

pub mod rewrite;
pub mod sql;

pub use rewrite::{
    apply_int_mapping, rewrite_blob_pair, rewrite_npc_kills, rewrite_packed, split_255,
};

/// One generated migration script and its metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationScript {
    pub schema: ServerSchema,
    pub engine: SqlEngine,
    /// Canonical migration id stored in `eostudio_migrations` (the same id is
    /// shared by the SQL scripts and the `migrate-db` Rust fallback, because
    /// it is derived from the id mapping alone).
    pub migration_id: String,
    /// Relative path inside the target output folder:
    /// `migrations/<schema>-<engine>.sql`.
    pub path: String,
    pub sql: String,
    /// Human-readable notes (parts not rewritten by SQL on this engine, etc.).
    pub notes: Vec<String>,
}

/// How a packed string token maps to an id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transform {
    /// The whole token is an id (paperdoll comma list).
    Whole,
    /// The token is `id,rest`; rewrite the prefix before the first comma
    /// (EOSERV inventory/bank/spells/quest lists).
    FirstComma,
    /// Tokens alternate `id,value,id,value,...`; rewrite 1-based odd tokens
    /// (eo-verity `id:amount:` and `id:level:` blobs).
    ColonPairs,
    /// A quest-cache record is eight colon-separated tokens and only its first
    /// token is a quest id (eo-verity `questcache`).
    QuestCache,
}

impl Transform {
    /// Position condition for 1-based token index `n`, or `None` when the
    /// token itself is inspected (`Whole`/`FirstComma`).
    pub fn position_matches(self, n: i64) -> bool {
        match self {
            Self::Whole | Self::FirstComma => true,
            Self::ColonPairs => n % 2 == 1,
            Self::QuestCache => (n - 1) % 8 == 0,
        }
    }
}

/// One integer column rewritten through a temp mapping table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScalarColumn {
    pub table: &'static str,
    pub column: &'static str,
    /// Logical id table (`items`, `classes`, `maps`, ...).
    pub map_table: &'static str,
    /// Schema citation included in the generated SQL comment.
    pub source: &'static str,
}

/// One packed text column rewritten through temp mapping tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackedColumn {
    pub table: &'static str,
    pub pk: &'static [&'static str],
    /// Source columns, concatenated in order when there is more than one.
    pub source_cols: &'static [&'static str],
    /// Target columns; two target columns split the rewritten string at 255
    /// characters, matching the original two 255-byte blob columns.
    pub target_cols: &'static [&'static str],
    pub delimiter: char,
    pub transform: Transform,
    pub map_table: &'static str,
    pub source: &'static str,
}

/// A REOSERV `character_quest_progress.npc_kills` JSON object rewrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NpcKillsColumn {
    pub table: &'static str,
    pub pk: &'static [&'static str],
    pub column: &'static str,
    pub source: &'static str,
}

const EO_VERITY_PK: &[&str] = &["ident", "ident_account"];
const EOSERV_PK: &[&str] = &["name"];

/// Integer columns rewritten for a server schema.
///
/// Citations are column line ranges from the server's own schema files.
pub fn scalar_columns(schema: ServerSchema) -> Vec<ScalarColumn> {
    match schema {
        // eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88 (eq_*),
        // :47 / :37 (ident_class), :62 / :52 (nav_map), :49 / :39 (citizenship).
        // `skincolor`/`race` is a skin enum, not an id into a record table.
        ServerSchema::EoVerity => {
            const EQ: [&str; 15] = [
                "eq_boots",
                "eq_gloves",
                "eq_pants",
                "eq_armor",
                "eq_belt",
                "eq_necklage",
                "eq_hat",
                "eq_shield",
                "eq_weapon",
                "eq_ring_l",
                "eq_ring_r",
                "eq_armlet_l",
                "eq_armlet_r",
                "eq_bracer_l",
                "eq_bracer_r",
            ];
            let mut out = Vec::new();
            for column in EQ {
                out.push(ScalarColumn {
                    table: "endl_characters",
                    column,
                    map_table: "items",
                    source: "eo-verity schema.sqlite.sql:84-98 / schema.mysql.sql:74-88",
                });
            }
            out.push(ScalarColumn {
                table: "endl_characters",
                column: "ident_class",
                map_table: "classes",
                source: "eo-verity schema.sqlite.sql:47 / schema.mysql.sql:37",
            });
            out.push(ScalarColumn {
                table: "endl_characters",
                column: "nav_map",
                map_table: "maps",
                source: "eo-verity schema.sqlite.sql:62 / schema.mysql.sql:52",
            });
            out.push(ScalarColumn {
                table: "endl_characters",
                column: "citizenship",
                map_table: "inns",
                source: "eo-verity schema.sqlite.sql:49 / schema.mysql.sql:39",
            });
            out
        }
        // etheos install.sql:29 (`class`) and :34 (`map`). `race` is a skin
        // id and `home` is an inn name string, not numeric record ids.
        ServerSchema::Eoserv => vec![
            ScalarColumn {
                table: "characters",
                column: "class",
                map_table: "classes",
                source: "etheos install.sql:29",
            },
            ScalarColumn {
                table: "characters",
                column: "map",
                map_table: "maps",
                source: "etheos install.sql:34",
            },
        ],
        // REOSERV 0001-bootstrap.sqlite.sql / .mysql.sql:
        // characters:97-111 / :101-115 (equipment), :73 / :77 (class),
        // :62 / :66 (map); relational tables below.
        ServerSchema::Reoserv => {
            const EQUIPMENT: [&str; 15] = [
                "boots",
                "accessory",
                "gloves",
                "belt",
                "armor",
                "necklace",
                "hat",
                "shield",
                "weapon",
                "ring",
                "ring2",
                "armlet",
                "armlet2",
                "bracer",
                "bracer2",
            ];
            let mut out = Vec::new();
            for column in EQUIPMENT {
                out.push(ScalarColumn {
                    table: "characters",
                    column,
                    map_table: "items",
                    source: "reoserv 0001-bootstrap.sqlite.sql:97-111 / .mysql.sql:101-115",
                });
            }
            out.push(ScalarColumn {
                table: "characters",
                column: "class",
                map_table: "classes",
                source: "reoserv 0001-bootstrap.sqlite.sql:73 / .mysql.sql:77",
            });
            out.push(ScalarColumn {
                table: "characters",
                column: "map",
                map_table: "maps",
                source: "reoserv 0001-bootstrap.sqlite.sql:62 / .mysql.sql:66",
            });
            out.push(ScalarColumn {
                table: "character_inventory",
                column: "item_id",
                map_table: "items",
                source: "reoserv 0001-bootstrap.sqlite.sql:127-133 / .mysql.sql:132-138",
            });
            out.push(ScalarColumn {
                table: "character_bank",
                column: "item_id",
                map_table: "items",
                source: "reoserv 0001-bootstrap.sqlite.sql:118-124 / .mysql.sql:123-129",
            });
            out.push(ScalarColumn {
                table: "character_auto_pickup",
                column: "item_id",
                map_table: "items",
                source: "reoserv 0001-bootstrap.sqlite.sql:169-174 / .mysql.sql:175-180",
            });
            out.push(ScalarColumn {
                table: "character_spells",
                column: "spell_id",
                map_table: "spells",
                source: "reoserv 0001-bootstrap.sqlite.sql:149-155 / .mysql.sql:154-160",
            });
            out.push(ScalarColumn {
                table: "character_quest_progress",
                column: "quest_id",
                map_table: "quests",
                source: "reoserv 0001-bootstrap.sqlite.sql:136-146 / .mysql.sql:141-151",
            });
            out
        }
    }
}

/// Packed text columns rewritten through temp mapping tables.
pub fn packed_columns(schema: ServerSchema) -> Vec<PackedColumn> {
    match schema {
        // eo-verity schema.sqlite.sql:99-102 / schema.mysql.sql:89-92 (blobs),
        // :103-105 / :93-95 (skillblob), :106-108 / :96-98 (quest blobs).
        // Formats: Players.cpp:200-285, Packets.cpp:1935-2090.
        ServerSchema::EoVerity => vec![
            PackedColumn {
                table: "endl_characters",
                pk: EO_VERITY_PK,
                source_cols: &["invblob", "invblob2"],
                target_cols: &["invblob", "invblob2"],
                delimiter: ':',
                transform: Transform::ColonPairs,
                map_table: "items",
                source: "eo-verity schema.sqlite.sql:99-102 / schema.mysql.sql:89-92",
            },
            PackedColumn {
                table: "endl_characters",
                pk: EO_VERITY_PK,
                source_cols: &["invblob3", "invblob4"],
                target_cols: &["invblob3", "invblob4"],
                delimiter: ':',
                transform: Transform::ColonPairs,
                map_table: "items",
                source: "eo-verity schema.sqlite.sql:99-102 / schema.mysql.sql:89-92",
            },
            PackedColumn {
                table: "endl_characters",
                pk: EO_VERITY_PK,
                source_cols: &["skillblob", "skillblob2"],
                target_cols: &["skillblob", "skillblob2"],
                delimiter: ':',
                transform: Transform::ColonPairs,
                map_table: "spells",
                source: "eo-verity schema.sqlite.sql:103-105 / schema.mysql.sql:93-95",
            },
            PackedColumn {
                table: "endl_characters",
                pk: EO_VERITY_PK,
                source_cols: &["questcache"],
                target_cols: &["questcache"],
                delimiter: ':',
                transform: Transform::QuestCache,
                map_table: "quests",
                source: "eo-verity schema.sqlite.sql:108 / schema.mysql.sql:98",
            },
            PackedColumn {
                table: "endl_characters",
                pk: EO_VERITY_PK,
                source_cols: &["questblob", "questblob2"],
                target_cols: &["questblob", "questblob2"],
                delimiter: ':',
                transform: Transform::Whole,
                map_table: "quests",
                source: "eo-verity schema.sqlite.sql:106-108 / schema.mysql.sql:96-98",
            },
        ],
        // etheos install.sql:57-60 (inventory, bank, paperdoll, spells) and
        // :64 (quest). Formats: character.cpp:62-188, 2267-2276.
        ServerSchema::Eoserv => vec![
            PackedColumn {
                table: "characters",
                pk: EOSERV_PK,
                source_cols: &["inventory"],
                target_cols: &["inventory"],
                delimiter: ';',
                transform: Transform::FirstComma,
                map_table: "items",
                source: "etheos install.sql:57",
            },
            PackedColumn {
                table: "characters",
                pk: EOSERV_PK,
                source_cols: &["bank"],
                target_cols: &["bank"],
                delimiter: ';',
                transform: Transform::FirstComma,
                map_table: "items",
                source: "etheos install.sql:58",
            },
            PackedColumn {
                table: "characters",
                pk: EOSERV_PK,
                source_cols: &["paperdoll"],
                target_cols: &["paperdoll"],
                delimiter: ',',
                transform: Transform::Whole,
                map_table: "items",
                source: "etheos install.sql:59",
            },
            PackedColumn {
                table: "characters",
                pk: EOSERV_PK,
                source_cols: &["spells"],
                target_cols: &["spells"],
                delimiter: ';',
                transform: Transform::FirstComma,
                map_table: "spells",
                source: "etheos install.sql:60",
            },
            PackedColumn {
                table: "characters",
                pk: EOSERV_PK,
                source_cols: &["quest"],
                target_cols: &["quest"],
                delimiter: ';',
                transform: Transform::FirstComma,
                map_table: "quests",
                source: "etheos install.sql:64",
            },
        ],
        // REOSERV stores inventory/bank/spells/quests in relational tables;
        // only the npc_kills JSON object holds other ids (see `npc_kills_column`).
        ServerSchema::Reoserv => Vec::new(),
    }
}

/// REOSERV `character_quest_progress.npc_kills` holds a JSON object keyed by
/// NPC id (`{"5":3,"6":1}`; load.rs:81-103, update.rs:283-297). SQLite/MySQL
/// scripts rewrite the quest_id column; the JSON keys are rewritten by the
/// `migrate-db` Rust fallback and noted in the script.
pub fn npc_kills_column(schema: ServerSchema) -> Option<NpcKillsColumn> {
    match schema {
        ServerSchema::Reoserv => Some(NpcKillsColumn {
            table: "character_quest_progress",
            pk: &["character_id", "quest_id"],
            column: "npc_kills",
            source: "reoserv 0001-bootstrap.sqlite.sql:140 / .mysql.sql:145",
        }),
        _ => None,
    }
}

fn quote_sql_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for ch in text.chars() {
        if ch == '\'' {
            out.push_str("''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

fn safe_ident(name: &str) -> String {
    name.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

impl MigrationScript {
    /// Write the SQL script's canonical text with a trailing newline.
    pub fn text(&self) -> &str {
        &self.sql
    }
}

impl fmt::Display for MigrationScript {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.sql)
    }
}

/// The canonical JSON text of an id mapping (stable map order, no time).
pub fn mapping_json(mapping: &IdMapping) -> String {
    serde_json::to_string_pretty(mapping).unwrap_or_else(|_| "{}".to_owned())
}

/// A stable migration id derived only from the mapping, shared between the
/// generated SQL scripts and `migrate-db` so applying either twice is a no-op.
pub fn migration_id(mapping: &IdMapping) -> String {
    let canonical = serde_json::to_string(mapping).unwrap_or_else(|_| "{}".to_owned());
    let hash = content_hash(&[canonical.as_bytes()]);
    format!("eostudio-{hash}")
}

/// Generate one migration script for `schema` × `engine` from `mapping`.
///
/// Returns `None` when the mapping has no changes.
pub fn generate(
    schema: ServerSchema,
    engine: SqlEngine,
    mapping: &IdMapping,
) -> Option<MigrationScript> {
    if mapping.is_empty() {
        return None;
    }
    let migration_id = migration_id(mapping);
    let (sql, notes) = sql::generate(schema, engine, mapping, &migration_id);
    Some(MigrationScript {
        schema,
        engine,
        migration_id,
        path: format!("migrations/{}-{}.sql", schema.as_str(), engine.as_str()),
        sql,
        notes,
    })
}

/// Mapping rows for one logical table, or an empty slice when unchanged.
pub(crate) fn table_map<'a>(mapping: &'a IdMapping, table: &str) -> Option<&'a BTreeMap<u32, u32>> {
    mapping
        .tables
        .get(table)
        .filter(|changes| !changes.is_empty())
}

pub(crate) fn map_temp_name(table: &str) -> String {
    format!("eostudio_map_{}", safe_ident(table))
}

pub(crate) fn quote_literal(text: &str) -> String {
    quote_sql_string(text)
}
