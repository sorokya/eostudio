//! Project lookups for the quest editor's `QuestEnv` (M8 C + B).
//!
//! The editor resolves references, lists candidates, displays names and uses the
//! merged signature catalogue through B's [`ProjectQuestEnv`], so completion and
//! validation share the same rules (`schema/quests.toml` override included). This
//! module only adds the editor's icon cache on top of it.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Weak};

use bevel::Image;
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbKey, ThumbService, ThumbSize, record_icon};
use eostudio_core::keys::Key;
use eostudio_core::project::{Project, QuestDialect as CoreQuestDialect, QuestSource};
use eostudio_quest::{Catalog, Dialect, ParamType, QuestEnv, RefCandidate, RefKind, SymbolicRef};

/// Maps a project quest source dialect to the language core's dialect.
pub fn dialect_of(source: &QuestSource) -> Dialect {
    match source.dialect {
        CoreQuestDialect::Original => Dialect::Original,
        CoreQuestDialect::EoPlus => Dialect::EoPlus,
    }
}

/// The project table behind a symbolic reference kind. The language core maps every kind it
/// knows, so a new kind added there (for example `@quest:`) works here without changes.
pub fn table_for_kind(kind: RefKind) -> &'static str {
    eostudio_core::quest::table_for_ref_kind(kind)
}

fn core_key(text: &str) -> Option<Key> {
    Key::new(text).ok()
}

/// Project lookups plus the quest editor's decoded reference icons. Rebuilt when
/// the project model changes; matching the project's revision keeps it in sync.
#[derive(Debug)]
pub struct QuestEnvData {
    project: Mutex<Weak<Project>>,
    icons: BTreeMap<(RefKind, String), Image>,
    thumb_by_ref: BTreeMap<(RefKind, String), ThumbKey>,
    generic: BTreeMap<RefKind, Image>,
    bitmaps: Option<crate::bitmap_source::AppBitmapSource>,
    record_images: Mutex<BTreeMap<(RefKind, String), Option<Image>>>,
}

impl Clone for QuestEnvData {
    fn clone(&self) -> Self {
        Self {
            project: Mutex::new(
                self.project
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .clone(),
            ),
            icons: self.icons.clone(),
            thumb_by_ref: self.thumb_by_ref.clone(),
            generic: self.generic.clone(),
            bitmaps: self.bitmaps.clone(),
            record_images: Mutex::new(
                self.record_images
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .clone(),
            ),
        }
    }
}

impl QuestEnvData {
    /// Builds the lookup data for `project`, requesting visible reference icons from
    /// `service` when one is available. `bitmaps` supplies the full-size hover card image.
    pub fn new(
        project: Arc<Project>,
        service: Option<&ThumbService>,
        bitmaps: Option<crate::bitmap_source::AppBitmapSource>,
    ) -> Self {
        let mut icons = BTreeMap::new();
        let mut thumb_by_ref = BTreeMap::new();
        let mut generic = BTreeMap::new();
        for kind in RefKind::ALL {
            let table = table_for_kind(kind);
            generic.insert(kind, table_icon(table));
            if matches!(kind, RefKind::Map | RefKind::Quest) {
                continue;
            }
            let Some(records) = project.tables.get(table) else {
                continue;
            };
            for (key, record) in records {
                let Some(mut thumb) = record_icon(&project, table, record) else {
                    continue;
                };
                thumb.size = ThumbSize::Small16;
                let name = key.as_str().to_owned();
                thumb_by_ref.insert((kind, name.clone()), thumb.clone());
                if let Some(service) = service
                    && let Some(image) = service.request(thumb)
                {
                    icons.insert((kind, name), image);
                }
            }
        }
        Self {
            project: Mutex::new(Arc::downgrade(&project)),
            icons,
            thumb_by_ref,
            generic,
            bitmaps,
            record_images: Mutex::new(BTreeMap::new()),
        }
    }

    /// The live project behind this lookup data, when it still exists. Holding
    /// a weak reference keeps open quest documents from forcing a full project
    /// copy on every edit.
    pub fn project_arc(&self) -> Option<Arc<Project>> {
        self.project
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .upgrade()
    }

    /// Drops the weak project handle before an in-place project mutation so
    /// `Arc::get_mut` does not have to clone the whole project.
    pub fn detach_project(&self) {
        let mut project = self
            .project
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        *project = Weak::new();
    }

    /// Points the environment at the current project allocation after an edit
    /// (which may have moved the value to a new `Arc` allocation).
    pub fn reattach_project(&self, project: &Arc<Project>) {
        let mut handle = self
            .project
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        *handle = Arc::downgrade(project);
    }

    /// The `QuestEnv` view over this project data, including icon helpers.
    pub fn env(&self) -> Option<QuestEnvView<'_>> {
        let project = self.project_arc()?;
        Some(QuestEnvView {
            project,
            data: self,
        })
    }

    /// Whether a record with this reference kind and key exists in the project.
    pub fn record_exists(&self, kind: RefKind, key: &str) -> bool {
        let Some(project) = self.project_arc() else {
            return false;
        };
        let Some(key) = core_key(key) else {
            return false;
        };
        let table = table_for_kind(kind);
        if table == "maps" {
            project.map_documents.contains_key(&key)
        } else if table == "quests" {
            project.quests.contains_key(&key)
        } else {
            project
                .tables
                .get(table)
                .is_some_and(|records| records.contains_key(&key))
        }
    }

    /// The small record card the project tree shows for a record: its full-size picture
    /// and facts. Built lazily only when a chip is hovered; the image is cached.
    pub fn record_card(&self, kind: RefKind, key: &str) -> Option<bevel::Tooltip> {
        let project = self.project_arc()?;
        let key = core_key(key)?;
        let table = table_for_kind(kind);
        let mut text = if kind.name() == "map" {
            crate::tooltips::map_tooltip(&project, &key)
        } else {
            crate::tooltips::record_tooltip(&project, None, table, &key)
        };
        if let Some(detail) = crate::display::duplicate_detail_for(&project, table, &key) {
            text = match text.split_once('\n') {
                Some((first, rest)) => format!("{first} \u{2014} {detail}\n{rest}"),
                None => format!("{text} \u{2014} {detail}"),
            };
        }
        let tooltip = bevel::Tooltip::new(text);
        let Some(source) = self.bitmaps.as_ref() else {
            return Some(tooltip);
        };
        let cache_key = (kind, key.as_str().to_owned());
        if let Some(cached) = self
            .record_images
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&cache_key)
        {
            return Some(match cached {
                Some(image) => tooltip.with_image(image.clone()),
                None => tooltip,
            });
        }
        let image = crate::tooltips::record_image_spec(&project, source, table, &key)
            .and_then(|spec| crate::gfx_preview::full_image(&spec, source));
        let result = image.clone();
        self.record_images
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(cache_key, image);
        Some(match result {
            Some(image) => tooltip.with_image(image),
            None => tooltip,
        })
    }

    /// Records a decoded thumbnail when it belongs to one of this environment's
    /// references. Returns whether an icon was added.
    pub fn apply_thumb(&mut self, thumb: &ThumbKey, image: Image) -> bool {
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

    fn icon(&self, kind: RefKind, key: &str) -> Image {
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
}

/// The editor's view over B's [`ProjectQuestEnv`] plus the icon cache.
pub struct QuestEnvView<'a> {
    project: Arc<Project>,
    data: &'a QuestEnvData,
}

impl QuestEnvView<'_> {
    /// The live project behind this lookup data, for display details.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The icon for a reference: the decoded record icon when available, otherwise
    /// the generic table icon for its kind.
    pub fn icon(&self, kind: RefKind, key: &str) -> Image {
        self.data.icon(kind, key)
    }

    /// Whether a record with this kind and key exists.
    pub fn record_exists(&self, kind: RefKind, key: &str) -> bool {
        self.data.record_exists(kind, key)
    }

    /// The hover record card for a reference, built lazily.
    pub fn record_card(&self, kind: RefKind, key: &str) -> Option<bevel::Tooltip> {
        self.data.record_card(kind, key)
    }

    /// The display name when the reference resolves for a parameter type.
    pub fn resolved_display(&self, param: ParamType, key: &str) -> Option<String> {
        let kind = param.ref_kind()?;
        self.display_name(&SymbolicRef::new(kind, key), param)
    }

    /// The merged catalogue used by this project.
    pub fn catalog(&self) -> &Catalog {
        &self.project.quest_catalog
    }
}

impl QuestEnv for QuestEnvView<'_> {
    fn resolve_ref(&self, reference: &SymbolicRef, param: ParamType) -> Option<i64> {
        self.project.quest_env().resolve_ref(reference, param)
    }

    fn format_ref(&self, param: ParamType, id: i64) -> Option<SymbolicRef> {
        self.project.quest_env().format_ref(param, id)
    }

    fn list_keys(&self, param: ParamType) -> Vec<RefCandidate> {
        self.project.quest_env().list_keys(param)
    }

    fn display_name(&self, reference: &SymbolicRef, param: ParamType) -> Option<String> {
        self.project.quest_env().display_name(reference, param)
    }

    fn catalog(&self) -> &Catalog {
        &self.project.quest_catalog
    }
}
