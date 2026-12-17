//! Project lookups for the quest editor's `QuestEnv` (M8 C).
//!
//! This is the small adapter over the loaded `Project` that the language core's `QuestEnv`
//! trait expects: symbolic references resolve through the id lock, display names come from
//! the schema's `name` role or a map header, and candidates include one icon per record
//! (decoded thumbnail when ready, the generic table icon otherwise). Task B's full
//! project-backed environment can replace [`build_snapshot`] later.

use std::collections::BTreeMap;

use bevel::Image;
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbService, record_icon};
use eostudio_core::keys::Key;
use eostudio_core::project::{Project, QuestDialect as CoreQuestDialect, QuestSource};
use eostudio_core::record::Value;
use eostudio_core::schema::Role;
use eostudio_quest::{Catalog, Dialect, QuestEnv, RefCandidate, RefKind, SymbolicRef};

/// Maps a project quest source dialect to the language core's dialect.
pub fn dialect_of(source: &QuestSource) -> Dialect {
    match source.dialect {
        CoreQuestDialect::Original => Dialect::Original,
        CoreQuestDialect::EoPlus => Dialect::EoPlus,
    }
}

/// The project table behind a symbolic reference kind (`RefKind::Map` is `maps`).
pub fn table_for_kind(kind: RefKind) -> &'static str {
    match kind {
        RefKind::Item => "items",
        RefKind::Npc => "npcs",
        RefKind::Map => "maps",
        RefKind::Class => "classes",
        RefKind::Spell => "spells",
    }
}

fn map_display_name(project: &Project, key: &Key) -> Option<String> {
    let map = project.map_documents.get(key)?;
    let schema = project.map_schema()?;
    let name = eostudio_core::map_model::map_name(map, schema).trim();
    Some(if name.is_empty() {
        key.as_str().to_owned()
    } else {
        name.to_owned()
    })
}

fn record_display_name(project: &Project, table: &str, key: &Key) -> Option<String> {
    let record = project.tables.get(table)?.get(key)?;
    if let Some(schema) = project.schema(table)
        && let Some(field) = schema.fields.iter().find(|field| field.role(&Role::Name))
        && let Some(Value::Str(name)) = record.get(&field.name)
        && !name.trim().is_empty()
    {
        return Some(name.clone());
    }
    Some(key.as_str().to_owned())
}

/// A display name for one key of a reference table, or `None` when the key is missing.
pub fn display_name_for_key(project: &Project, kind: RefKind, key: &Key) -> Option<String> {
    match kind {
        RefKind::Map => map_display_name(project, key),
        other => record_display_name(project, table_for_kind(other), key),
    }
}

/// A self-contained snapshot of the project lookups the quest editor needs while the
/// document is open. Rebuilt when the project model changes.
#[derive(Debug, Clone)]
pub struct QuestSnapshot {
    pub catalog: Catalog,
    candidates: BTreeMap<RefKind, Vec<RefCandidate>>,
    displays: BTreeMap<(RefKind, String), String>,
    ids: BTreeMap<(RefKind, String), u32>,
    keys_by_id: BTreeMap<(RefKind, u32), String>,
    icons: BTreeMap<(RefKind, String), Image>,
    thumb_by_ref: BTreeMap<(RefKind, String), eostudio::thumbs::ThumbKey>,
    generic: BTreeMap<RefKind, Image>,
}

impl QuestSnapshot {
    /// The icon for a reference: the decoded record icon when available, otherwise the
    /// generic table icon for its kind.
    pub fn icon(&self, kind: RefKind, key: &str) -> Image {
        self.icons
            .get(&(kind, key.to_owned()))
            .cloned()
            .unwrap_or_else(|| {
                self.generic
                    .get(&kind)
                    .cloned()
                    .unwrap_or_else(|| table_icon(table_for_kind(kind)))
            })
    }

    /// Records a decoded thumbnail when it belongs to one of this snapshot's references.
    /// Returns whether an icon was added.
    pub fn apply_thumb(&mut self, thumb: &eostudio::thumbs::ThumbKey, image: Image) -> bool {
        let Some((kind, key)) = self
            .thumb_by_ref
            .iter()
            .find(|(_, candidate)| *candidate == thumb)
            .map(|(reference, _)| reference.clone())
        else {
            return false;
        };
        self.icons.insert((kind, key), image);
        true
    }

    /// The display name for a reference in the snapshot, falling back to its key.
    pub fn display(&self, kind: RefKind, key: &str) -> String {
        self.displays
            .get(&(kind, key.to_owned()))
            .cloned()
            .unwrap_or_else(|| key.to_owned())
    }

    /// The catalogue used by this snapshot.
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }
}

/// Builds the project lookup snapshot. `catalog` is the merged catalogue to use.
pub fn build_snapshot(
    project: &Project,
    catalog: Catalog,
    service: Option<&ThumbService>,
) -> QuestSnapshot {
    let mut candidates = BTreeMap::new();
    let mut displays = BTreeMap::new();
    let mut ids = BTreeMap::new();
    let mut keys_by_id = BTreeMap::new();
    let mut icons = BTreeMap::new();
    let mut thumb_by_ref = BTreeMap::new();
    let mut generic = BTreeMap::new();
    for kind in RefKind::ALL {
        let table = table_for_kind(kind);
        generic.insert(kind, table_icon(table));
        let mut list: Vec<(Key, String)> = Vec::new();
        if kind == RefKind::Map {
            for key in project.map_documents.keys() {
                let display = display_name_for_key(project, kind, key)
                    .unwrap_or_else(|| key.as_str().to_owned());
                list.push((key.clone(), display));
            }
        } else if let Some(records) = project.tables.get(table) {
            for key in records.keys() {
                let display = display_name_for_key(project, kind, key)
                    .unwrap_or_else(|| key.as_str().to_owned());
                list.push((key.clone(), display));
            }
        }
        list.sort_by(|left, right| left.0.cmp(&right.0));
        let lock = project.lock.table(table);
        let mut ref_candidates = Vec::with_capacity(list.len());
        for (key, display) in list {
            if let Some(lock) = lock
                && let Some(id) = lock.id_of(&key)
            {
                ids.insert((kind, key.as_str().to_owned()), id);
                keys_by_id.insert((kind, id), key.as_str().to_owned());
            }
            displays.insert((kind, key.as_str().to_owned()), display.clone());
            if kind != RefKind::Map
                && let Some(record) = project
                    .tables
                    .get(table)
                    .and_then(|records| records.get(&key))
                && let Some(mut thumb) = record_icon(project, table, record)
            {
                thumb.size = eostudio::thumbs::ThumbSize::Small16;
                thumb_by_ref.insert((kind, key.as_str().to_owned()), thumb.clone());
                if let Some(service) = service
                    && let Some(image) = service.request(thumb)
                {
                    icons.insert((kind, key.as_str().to_owned()), image);
                }
            }
            ref_candidates.push(RefCandidate::new(key.as_str().to_owned(), Some(display)));
        }
        candidates.insert(kind, ref_candidates);
    }
    QuestSnapshot {
        catalog,
        candidates,
        displays,
        ids,
        keys_by_id,
        icons,
        thumb_by_ref,
        generic,
    }
}

/// The `QuestEnv` view over a [`QuestSnapshot`].
pub struct SnapshotEnv<'a> {
    pub snapshot: &'a QuestSnapshot,
}

impl QuestEnv for SnapshotEnv<'_> {
    fn resolve_ref(&self, reference: &SymbolicRef) -> Option<i64> {
        self.snapshot
            .ids
            .get(&(reference.kind, reference.key.clone()))
            .map(|id| i64::from(*id))
    }

    fn format_ref(&self, kind: RefKind, id: i64) -> Option<SymbolicRef> {
        let id = u32::try_from(id).ok()?;
        self.snapshot
            .keys_by_id
            .get(&(kind, id))
            .map(|key| SymbolicRef::new(kind, key.clone()))
    }

    fn list_keys(&self, kind: RefKind) -> Vec<RefCandidate> {
        self.snapshot
            .candidates
            .get(&kind)
            .cloned()
            .unwrap_or_default()
    }

    fn display_name(&self, reference: &SymbolicRef) -> Option<String> {
        self.snapshot
            .displays
            .get(&(reference.kind, reference.key.clone()))
            .cloned()
    }

    fn catalog(&self) -> &Catalog {
        &self.snapshot.catalog
    }
}

/// The small adapter Task C uses until Task B's Project-backed environment lands: one
/// function to replace with B's environment.
pub fn project_env_snapshot(project: &Project, service: Option<&ThumbService>) -> QuestSnapshot {
    build_snapshot(project, Catalog::default_catalog(), service)
}
