//! Mapping project paths to record/map/quest/client identities (DESIGN.md §4.1).
//!
//! The path rules use the layout constants from `eostudio-core::project` so the
//! git panel and semantic diff follow the same layout as project loading.

use eostudio_core::keys::Key;
use eostudio_core::project::{
    CLIENT_DIR, GFX_DIR, LOCK_FILE, MANIFEST_FILE, MAPS_DIR, PASSTHROUGH_DIR, Project, QUESTS_DIR,
    SCHEMA_DIR,
};
use eostudio_core::record::Value;
use eostudio_core::schema::Role;

use crate::error::{GitError, Result};

/// The kind of project item a repository path belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PathKind {
    /// A schema-driven record file, `[table]/[key].toml`.
    Record,
    /// A project map, `maps/[key].toml`.
    Map,
    /// A quest source file, `quests/[key].oqf|.eqf`.
    Quest,
    /// Optional quest metadata, `quests/[key].toml`.
    QuestMeta,
    /// A canonical client text/data file under `client/`.
    Client,
    /// A schema file under `schema/`.
    Schema,
    /// A graphics file under `gfx/`.
    Graphics,
    /// A verbatim passthrough file under `passthrough/`.
    Passthrough,
    /// `eostudio.toml`.
    Manifest,
    /// `ids.lock.toml`.
    Lock,
    /// `formulas.toml`.
    Formulas,
    /// `gfx/client_tables.toml`.
    ClientTables,
    /// A GUI overlay file under `gui/`.
    Gui,
    /// Anything else in the repository.
    Other,
}

/// A repository path mapped to its project item identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPath {
    /// The repository-relative path, using `/` separators.
    pub path: String,
    pub kind: PathKind,
    /// The table/directory name when the path belongs to one.
    pub table: Option<String>,
    /// The record key, map/quest key or relative file identifier.
    pub key: Option<String>,
}

impl ProjectPath {
    /// The record key for a record path, when it is a valid key.
    pub fn record_key(&self) -> Option<Key> {
        let key = self.key.as_deref()?;
        Key::new(key).ok()
    }
}

/// Maps a repository-relative path to its project layout identity.
pub fn map_path(path: &str) -> ProjectPath {
    let path = path.replace('\\', "/");
    let path = path.trim_start_matches("./");
    let base = |kind| ProjectPath {
        path: path.to_owned(),
        kind,
        table: None,
        key: None,
    };
    if path == MANIFEST_FILE {
        return base(PathKind::Manifest);
    }
    if path == LOCK_FILE {
        return base(PathKind::Lock);
    }
    if path == "formulas.toml" {
        return base(PathKind::Formulas);
    }
    if path == eostudio_core::client_tables::CLIENT_TABLES_FILE {
        return base(PathKind::ClientTables);
    }
    if let Some(rest) = path.strip_prefix("gui/") {
        return ProjectPath {
            path: path.to_owned(),
            kind: PathKind::Gui,
            table: Some("gui".to_owned()),
            key: Some(rest.to_owned()),
        };
    }
    let Some((dir, rest)) = path.split_once('/') else {
        return base(PathKind::Other);
    };
    match dir {
        SCHEMA_DIR => {
            if let Some(table) = rest.strip_suffix(".toml")
                && !table.contains('/')
            {
                return ProjectPath {
                    path: path.to_owned(),
                    kind: PathKind::Schema,
                    table: Some(table.to_owned()),
                    key: None,
                };
            }
            base(PathKind::Other)
        }
        MAPS_DIR => {
            if let Some(key) = rest.strip_suffix(".toml")
                && !key.contains('/')
                && Key::new(key).is_ok()
            {
                return ProjectPath {
                    path: path.to_owned(),
                    kind: PathKind::Map,
                    table: Some("maps".to_owned()),
                    key: Some(key.to_owned()),
                };
            }
            base(PathKind::Other)
        }
        QUESTS_DIR => {
            if rest.contains('/') {
                return base(PathKind::Other);
            }
            if let Some(key) = rest.strip_suffix(".toml")
                && Key::new(key).is_ok()
            {
                return ProjectPath {
                    path: path.to_owned(),
                    kind: PathKind::QuestMeta,
                    table: Some("quests".to_owned()),
                    key: Some(key.to_owned()),
                };
            }
            for extension in ["oqf", "eqf"] {
                if let Some(key) = rest.strip_suffix(&format!(".{extension}"))
                    && Key::new(key).is_ok()
                {
                    return ProjectPath {
                        path: path.to_owned(),
                        kind: PathKind::Quest,
                        table: Some("quests".to_owned()),
                        key: Some(key.to_owned()),
                    };
                }
            }
            base(PathKind::Other)
        }
        CLIENT_DIR => ProjectPath {
            path: path.to_owned(),
            kind: PathKind::Client,
            table: Some(CLIENT_DIR.to_owned()),
            key: Some(rest.to_owned()),
        },
        GFX_DIR => {
            let mut parts = rest.split('/');
            if let (Some(file), Some(leaf)) = (parts.next(), parts.next())
                && !file.is_empty()
                && !leaf.is_empty()
            {
                if leaf == "layers" {
                    let rest: Vec<&str> = parts.collect();
                    if !rest.is_empty() && rest.iter().all(|part| !part.is_empty()) {
                        return ProjectPath {
                            path: path.to_owned(),
                            kind: PathKind::Graphics,
                            table: Some(GFX_DIR.to_owned()),
                            key: Some(format!("{file}/{leaf}/{}", rest.join("/"))),
                        };
                    }
                    return base(PathKind::Other);
                }
                if parts.next().is_none() {
                    let key = leaf
                        .strip_suffix(".png")
                        .or_else(|| leaf.strip_suffix("_meta.toml"))
                        .unwrap_or(leaf);
                    return ProjectPath {
                        path: path.to_owned(),
                        kind: PathKind::Graphics,
                        table: Some(GFX_DIR.to_owned()),
                        key: Some(format!("{file}/{key}")),
                    };
                }
            }
            base(PathKind::Other)
        }
        PASSTHROUGH_DIR => {
            if rest.is_empty() {
                return base(PathKind::Other);
            }
            ProjectPath {
                path: path.to_owned(),
                kind: PathKind::Passthrough,
                table: Some(PASSTHROUGH_DIR.to_owned()),
                key: Some(rest.to_owned()),
            }
        }
        "" => base(PathKind::Other),
        table => {
            if let Some(key) = rest.strip_suffix(".toml")
                && !key.contains('/')
                && Key::new(key).is_ok()
            {
                return ProjectPath {
                    path: path.to_owned(),
                    kind: PathKind::Record,
                    table: Some(table.to_owned()),
                    key: Some(key.to_owned()),
                };
            }
            base(PathKind::Other)
        }
    }
}

/// A readable display name for a project path using the loaded project model.
///
/// Records use their `name`-role field, maps their header name, and other
/// project items their key or relative path. Returns `None` for paths that are
/// not project items.
pub fn readable_name(project: &Project, path: &str) -> Option<String> {
    let mapping = map_path(path);
    match mapping.kind {
        PathKind::Record => {
            let table = mapping.table.as_deref()?;
            let key = mapping.record_key()?;
            let schema = project.schema(table)?;
            let record = project.tables.get(table)?.get(&key)?;
            let field = schema.fields.iter().find(|field| field.role(&Role::Name))?;
            match record.get(&field.name) {
                Some(Value::Str(name)) if !name.trim().is_empty() => Some(name.clone()),
                _ => Some(eostudio_core::keys::plain_record_name(table, &key)),
            }
        }
        PathKind::Map => {
            let key = mapping.record_key()?;
            let map = project.map_documents.get(&key)?;
            let schema = project.map_schema()?;
            Some(eostudio_core::map_model::map_display_name(
                &key, map, schema,
            ))
        }
        PathKind::Quest | PathKind::QuestMeta => {
            let key = mapping.record_key()?;
            if let Some(meta) = project.quest_meta.get(&key)
                && !meta.title.trim().is_empty()
            {
                return Some(meta.title.trim().to_owned());
            }
            if let Some(source) = project.quests.get(&key)
                && let Some(name) = quest_name_from_source(&source.text)
            {
                return Some(name);
            }
            Some(eostudio_core::keys::plain_record_name("quests", &key))
        }
        PathKind::Client => mapping.key.map(|relative| {
            if let Some(rest) = relative.strip_prefix("strings/")
                && let Some(stem) = rest.strip_suffix(".toml")
            {
                if let Some((group, _)) = project.string_schema.group_for_file(stem) {
                    return group.title.clone();
                }
                return match project.string_schema.table(stem) {
                    Some(table) => table.title.clone(),
                    None => humanize_slug(stem),
                };
            }
            if let Some(rest) = relative.strip_prefix("help/")
                && let Some(stem) = rest.strip_suffix(".txt")
            {
                return humanize_slug(stem);
            }
            relative
                .rsplit('/')
                .next()
                .unwrap_or(relative.as_str())
                .to_owned()
        }),
        PathKind::Schema => mapping
            .table
            .map(|table| format!("{} schema", table_title(project, &table))),
        PathKind::Manifest => Some(project.manifest.name.clone()),
        PathKind::Lock | PathKind::Formulas => Some(mapping.path),
        PathKind::ClientTables => Some("Client Drawing".to_owned()),
        PathKind::Gui => Some("Interface".to_owned()),
        PathKind::Graphics | PathKind::Passthrough => mapping.key,
        PathKind::Other => None,
    }
}

fn humanize_slug(text: &str) -> String {
    let words = text.replace(['_', '-'], " ");
    let trimmed = words.trim();
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().collect::<String>();
            out.push_str(chars.as_str());
            out
        }
        None => text.to_owned(),
    }
}

fn quest_name_from_source(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.len() < "questname".len()
            || !trimmed[.."questname".len()].eq_ignore_ascii_case("questname")
        {
            continue;
        }
        let rest = trimmed["questname".len()..].trim_start();
        let Some(quote) = rest.chars().next().filter(|ch| *ch == '"' || *ch == '\'') else {
            continue;
        };
        let rest = &rest[quote.len_utf8()..];
        if let Some(end) = rest.find(quote) {
            let name = rest[..end].trim();
            if !name.is_empty() {
                return Some(name.to_owned());
            }
        }
    }
    None
}

fn table_title(project: &Project, table: &str) -> String {
    if let Some(label) = project
        .schema(table)
        .and_then(|schema| schema.label.as_deref())
        .map(str::trim)
        .filter(|label| !label.is_empty())
    {
        return label.to_owned();
    }
    match table {
        "items" => "Items".to_owned(),
        "npcs" => "NPCs".to_owned(),
        "spells" => "Spells".to_owned(),
        "classes" => "Classes".to_owned(),
        "shops" => "Shops".to_owned(),
        "inns" => "Inns".to_owned(),
        "skill_masters" => "Skill Masters".to_owned(),
        "drops" => "Drops".to_owned(),
        "talk" => "Talk".to_owned(),
        other => humanize_slug(other),
    }
}

/// Convenience: like [`readable_name`], falling back to the key or path.
pub fn display_name(project: &Project, path: &str) -> String {
    let mapping = map_path(path);
    readable_name(project, path)
        .or_else(|| mapping.key.clone())
        .unwrap_or(mapping.path)
}

impl std::str::FromStr for ProjectPath {
    type Err = GitError;

    fn from_str(value: &str) -> Result<Self> {
        let path = map_path(value);
        if path.path.is_empty() {
            return Err(GitError::InvalidInput("empty project path".to_owned()));
        }
        Ok(path)
    }
}
