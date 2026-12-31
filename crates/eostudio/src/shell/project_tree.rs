//! The Project dock panel: a lazy per-table tree with a filter box, record icons and
//! opening documents (M3 A3).
//!
//! bevel's `TreeView` has no visibility filter or external row model, so filtering
//! rebuilds the nodes from the app-side model. Arrived thumbnails update the existing
//! tree in place through `ImageList::push` and `TreeView::set_node_image`, keeping
//! expansion and selection. All tree logic stays in this module so the rest of the
//! shell only forwards messages.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Instant;

use bevel::{
    Align, Edit, FormId, Handle, Image, ImageList, KeyEvent, Label, Menu, MenuItem, NodeId, Point,
    Shortcut, Tooltip, TreeNode, TreeView, Ui,
};
use bevel::{BorderStyle, Button, ModalResult};
use eostudio::icons::{self, Icon};
use eostudio::table_icons::table_icon_kind_in;
use eostudio::thumbs::{GfxFsSource, ThumbConfig, ThumbKey, ThumbService, record_icon};
use eostudio_core::edit::{self, Command, FieldPath};
use eostudio_core::gfx_lib;
use eostudio_core::index::RefIndex;
use eostudio_core::keys::Key;
use eostudio_core::project::QuestMeta;
use eostudio_core::project::{Fs, NativeFs, Project};
use eostudio_core::record::Value;
use eostudio_core::schema::Role;

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::dialogs::{self, DeleteTarget, RenameTarget};
use crate::documents::DocKey;
use crate::msg::{Msg, TreeAction, TreeMsg, ViewMsg};
use crate::shell::status;

/// One fixed-order top-level section of the project tree.
#[derive(Debug, Clone)]
struct Section {
    id: String,
    title: String,
    /// Icon for the section and its generic row fallbacks.
    icon: Icon,
    rows: Vec<Row>,
}

#[derive(Debug, Clone)]
struct Row {
    /// Stable key for `TreeView::find`, e.g. `record:items:gold`, `map:aeven`.
    node_key: String,
    caption: String,
    lower_name: String,
    lower_key: String,
    id_text: Option<String>,
    /// Dimmed detail shown after the caption when display names collide.
    detail: String,
    thumb: Option<ThumbKey>,
    /// Nested documents shown beneath this row (for example the generated
    /// Credits Check under Credits).
    children: Vec<Row>,
}

impl Row {
    fn matches(&self, query: &str) -> bool {
        self.lower_name.contains(query)
            || self.lower_key.contains(query)
            || self.id_text.as_deref().is_some_and(|id| id.contains(query))
            || self.children.iter().any(|child| child.matches(query))
    }
}

fn find_row_mut<'a>(rows: &'a mut [Row], node_key: &str) -> Option<&'a mut Row> {
    for row in rows {
        if row.node_key == node_key {
            return Some(row);
        }
        if let Some(found) = find_row_mut(&mut row.children, node_key) {
            return Some(found);
        }
    }
    None
}

/// Whether a tree thumbnail key shows the changed resource. Record icons for
/// sheet libraries (such as NPCs) use a frame resource, so any resource of the
/// same entry affects the icon.
fn thumbnail_affected_by(key: &ThumbKey, file: &str, resource_id: u32) -> bool {
    if key.gfx_file != file {
        return false;
    }
    if key.resource_id == resource_id {
        return true;
    }
    if key.is_entry() {
        return match gfx_lib::library_info(file).map(|info| info.layout) {
            Some(gfx_lib::LibraryLayout::CharacterBodies) => true,
            Some(gfx_lib::LibraryLayout::Resources) => key.entry_id() == Some(resource_id),
            _ => gfx_lib::entry_id_for_resource(file, resource_id) == key.entry_id(),
        };
    }
    let Some(entry) = gfx_lib::entry_id_for_resource(file, resource_id) else {
        return false;
    };
    gfx_lib::entry_id_for_resource(file, key.resource_id) == Some(entry)
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Model {
    sections: Vec<Section>,
    /// Standalone top-level nodes that open a document directly (Formulas).
    extra_roots: Vec<Row>,
}

/// The base image list holds every application icon in `Icon::ALL` order.
#[derive(Clone, Copy)]
struct GenericIcons {
    broken: usize,
}

impl GenericIcons {
    fn index(self, icon: Icon) -> usize {
        let _ = self;
        icon as usize
    }
}

fn base_images() -> (ImageList, GenericIcons) {
    let mut images = ImageList::new(16, 16);
    for icon in Icon::ALL {
        images.add(&icons::image(*icon));
    }
    let broken = Icon::Error as usize;
    (images, GenericIcons { broken })
}

/// What a tree node shows in its lazy tooltip.
#[derive(Debug, Clone)]
enum NodeTooltipSource {
    Record { table: String, key: Key },
    Map { key: Key },
    Quest { key: Key },
    Gfx { file: String },
}

/// Shared state for `TreeView::tooltip_for`: node sources are updated when the
/// tree is rebuilt and full-size images are decoded and cached on first hover.
#[derive(Debug, Default)]
pub(crate) struct TreeTooltipContext {
    project: Option<Weak<Project>>,
    refs: Option<Weak<RefIndex>>,
    source: Option<AppBitmapSource>,
    nodes: HashMap<NodeId, NodeTooltipSource>,
    images: HashMap<crate::gfx_preview::ImageSpec, Option<Image>>,
}

impl TreeTooltipContext {
    pub(crate) fn set_project(
        &mut self,
        project: &Arc<Project>,
        refs: &Arc<RefIndex>,
        source: Option<AppBitmapSource>,
    ) {
        self.attach_project(project, refs, source);
        self.nodes.clear();
        self.images.clear();
    }

    /// Replaces the weak project/ref handles without dropping the tree's node
    /// map or the full-size image cache (which is keyed by image resource, not
    /// by node, so graphic edits cannot return a stale frame).
    pub(crate) fn attach_project(
        &mut self,
        project: &Arc<Project>,
        refs: &Arc<RefIndex>,
        source: Option<AppBitmapSource>,
    ) {
        self.project = Some(Arc::downgrade(project));
        self.refs = Some(Arc::downgrade(refs));
        if source.is_some() {
            self.source = source;
        }
    }

    /// Clears the weak handles while `Arc::make_mut` may replace an allocation;
    /// `App::edit_project` reattaches fresh weak pointers afterwards.
    pub(crate) fn detach_project(&mut self) {
        self.project = None;
        self.refs = None;
    }

    fn clear(&mut self) {
        self.project = None;
        self.refs = None;
        self.source = None;
        self.nodes.clear();
        self.images.clear();
    }

    fn tooltip(&mut self, node: NodeId) -> Option<Tooltip> {
        let source_kind = self.nodes.get(&node)?.clone();
        match source_kind {
            NodeTooltipSource::Record { table, key } => {
                let project = self.project.as_ref()?.upgrade()?;
                let refs = self.refs.as_ref().and_then(Weak::upgrade);
                let text = crate::tooltips::record_tooltip(&project, refs.as_deref(), &table, &key);
                let image = if let Some(source) = self.source.as_ref() {
                    if let Some(spec) =
                        crate::tooltips::record_image_spec(&project, source, &table, &key)
                    {
                        if let Some(cached) = self.images.get(&spec) {
                            cached.clone()
                        } else {
                            let image = crate::gfx_preview::full_image(&spec, source);
                            self.images.insert(spec, image.clone());
                            image
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };
                let tooltip = Tooltip::new(text);
                Some(match image {
                    Some(image) => tooltip.with_image(image),
                    None => tooltip,
                })
            }
            NodeTooltipSource::Map { key } => {
                let project = self.project.as_ref()?.upgrade()?;
                Some(Tooltip::new(crate::tooltips::map_tooltip(&project, &key)))
            }
            NodeTooltipSource::Quest { key } => {
                let project = self.project.as_ref()?.upgrade()?;
                let lines = [
                    crate::display::quest_name(&project, &key),
                    crate::tooltips::identity_line(&project, "quests", &key),
                ];
                Some(Tooltip::new(lines.join("\n")))
            }
            NodeTooltipSource::Gfx { file } => {
                let project = self.project.as_ref()?.upgrade()?;
                Some(Tooltip::new(format!(
                    "{}\n{} \u{00b7} {} resources",
                    project.gfx_display_name(&file),
                    file,
                    project.gfx_ids(&file).len()
                )))
            }
        }
    }
}

fn node_tooltip_source(node_key: &str) -> Option<NodeTooltipSource> {
    if let Some(rest) = node_key.strip_prefix("record:") {
        let (table, key) = rest.split_once(':')?;
        Some(NodeTooltipSource::Record {
            table: table.to_owned(),
            key: Key::new(key).ok()?,
        })
    } else if let Some(key) = node_key.strip_prefix("map:") {
        Some(NodeTooltipSource::Map {
            key: Key::new(key).ok()?,
        })
    } else if let Some(key) = node_key.strip_prefix("quest:") {
        Some(NodeTooltipSource::Quest {
            key: Key::new(key).ok()?,
        })
    } else {
        node_key
            .strip_prefix("gfx:")
            .map(|file| NodeTooltipSource::Gfx {
                file: file.to_owned(),
            })
    }
}

/// Builds the initial Project `TreeView` (the shell places it inside the dock panel).
pub(crate) fn initial_tree(tooltip_context: Arc<Mutex<TreeTooltipContext>>) -> TreeView<Msg> {
    let (images, _) = base_images();
    tree_widget(images, tooltip_context)
}

fn tree_widget(
    images: ImageList,
    tooltip_context: Arc<Mutex<TreeTooltipContext>>,
) -> TreeView<Msg> {
    TreeView::new()
        .with_accessible_name("Project tree")
        .with_images(images)
        .show_lines(true)
        .show_buttons(true)
        .align(Align::Client)
        .on_expand(|node| Msg::Tree(TreeMsg::Expand(node)))
        .on_collapse(|node| Msg::Tree(TreeMsg::Collapse(node)))
        .on_change(|node| Msg::Tree(TreeMsg::Selected(node)))
        .on_click(|node| Msg::Tree(TreeMsg::Preview(node)))
        .on_activate(|node| Msg::Tree(TreeMsg::Activate(node)))
        .editable_labels(true)
        .on_label_edit(|node, text| Msg::Tree(TreeMsg::LabelEdit { node, text }))
        .tooltip_for(move |node| {
            let mut context = tooltip_context
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            context.tooltip(node)
        })
}

/// Shows the empty-project placeholder in the tree.
pub(crate) fn show_no_project(ui: &mut Ui<Msg>, tree: Handle<TreeView<Msg>>) {
    let tree = &mut ui[tree];
    tree.clear();
    tree.add_root(TreeNode::new("No project open").dimmed(true));
}

/// Form-level key handler: Esc clears the filter box, F12 follows the
/// reference in the focused grid cell ("Go to definition"), and Delete / F2 /
/// Ctrl+N act on tree rows while the project tree has focus.
pub(crate) fn form_key(
    tree_focused: Arc<AtomicBool>,
    quest_focused: Arc<AtomicBool>,
) -> impl Fn(&KeyEvent) -> Option<Msg> + 'static {
    move |event| {
        if !event.pressed {
            return None;
        }
        let tree_focused = tree_focused.load(Ordering::Relaxed);
        let quest_focused = quest_focused.load(Ordering::Relaxed);
        if event.modifiers.command() && !event.modifiers.alt {
            match event.key {
                bevel::Key::Char('=' | '+') => return Some(Msg::View(ViewMsg::MapZoomIn)),
                bevel::Key::Char('-') => return Some(Msg::View(ViewMsg::MapZoomOut)),
                bevel::Key::Char('0') => return Some(Msg::View(ViewMsg::MapZoomActual)),
                bevel::Key::Char('n') => {
                    return Some(Msg::Tree(TreeMsg::KeyNew));
                }
                _ => {}
            }
        }
        if event.modifiers.alt && !event.modifiers.ctrl && !event.modifiers.logo {
            match event.key {
                bevel::Key::Left => return Some(Msg::View(ViewMsg::MapBack)),
                bevel::Key::Right => return Some(Msg::View(ViewMsg::MapForward)),
                _ => {}
            }
        }
        if !event.modifiers.ctrl && !event.modifiers.alt && !event.modifiers.logo {
            match event.key {
                bevel::Key::Delete if tree_focused => {
                    return Some(Msg::Tree(TreeMsg::KeyDelete));
                }
                // F2 and F12 are local editor shortcuts while a quest Memo has focus.
                bevel::Key::F(2) if tree_focused && !quest_focused => {
                    return Some(Msg::Tree(TreeMsg::KeyRename));
                }
                _ => {}
            }
        }
        match event.key {
            bevel::Key::Escape => Some(Msg::Tree(TreeMsg::Escape)),
            bevel::Key::F(12)
                if !quest_focused
                    && !event.modifiers.ctrl
                    && !event.modifiers.alt
                    && !event.modifiers.logo =>
            {
                Some(Msg::Ref(crate::msg::RefMsg::FollowFocused))
            }
            _ => None,
        }
    }
}

/// Form context-menu hook.
pub(crate) fn form_context_menu(point: Point) -> Msg {
    Msg::Tree(TreeMsg::ContextMenu(point))
}

/// The Project tree's app-side state: model, filter, icon list and worker service.
pub(crate) struct ProjectTreeState {
    filter_edit: Handle<Edit<Msg>>,
    tooltip_context: Arc<Mutex<TreeTooltipContext>>,
    model: Model,
    filter: String,
    images: ImageList,
    generics: GenericIcons,
    thumb_indices: HashMap<ThumbKey, usize>,
    pending: HashSet<ThumbKey>,
    service: Option<ThumbService>,
    /// Section ids the user expanded while no filter is active.
    expanded: HashSet<String>,
    images_version: u64,
    widget_images_version: u64,
    /// Time spent rebuilding the tree for the most recent filter edit, in microseconds.
    last_filter_us: u128,
    /// Documents waiting for the Open Many confirmation dialog.
    pending_open_many: Option<Vec<DocKey>>,
    /// Number of times the tree widget was rebuilt (test instrumentation).
    #[cfg(test)]
    pub(crate) refresh_count: u64,
}

impl ProjectTreeState {
    pub(crate) fn new(
        filter_edit: Handle<Edit<Msg>>,
        tooltip_context: Arc<Mutex<TreeTooltipContext>>,
    ) -> Self {
        let (images, generics) = base_images();
        Self {
            filter_edit,
            tooltip_context,
            model: Model::default(),
            filter: String::new(),
            images,
            generics,
            thumb_indices: HashMap::new(),
            pending: HashSet::new(),
            service: None,
            expanded: HashSet::new(),
            images_version: 0,
            widget_images_version: 0,
            last_filter_us: 0,
            pending_open_many: None,
            #[cfg(test)]
            refresh_count: 0,
        }
    }

    /// Rebuilds the generic icon slots for a new light/dark face while keeping
    /// the thumbnail indices stable, and swaps the image list into the tree.
    pub(crate) fn refresh_theme(&mut self, ui: &mut Ui<Msg>, tree_handle: Handle<TreeView<Msg>>) {
        let (mut images, generics) = base_images();
        let mut old: Vec<(usize, ThumbKey)> = self
            .thumb_indices
            .iter()
            .map(|(key, index)| (*index, key.clone()))
            .collect();
        old.sort_by_key(|(index, _)| *index);
        let mut new_indices = HashMap::new();
        for (old_index, key) in old {
            if let Some(image) = self.images.get(old_index) {
                let index = images.push(image.clone());
                new_indices.insert(key, index);
            }
        }
        self.images = images;
        self.generics = generics;
        self.thumb_indices = new_indices;
        self.images_version = self.images_version.wrapping_add(1);
        ui[tree_handle].set_images(self.images.clone());
        self.widget_images_version = self.images_version;
    }

    /// Updates the thumbnail service with new project client drawing tables.
    pub(crate) fn set_client_tables(
        &mut self,
        tables: Arc<eostudio_core::client_tables::ClientTables>,
    ) {
        if let Some(service) = self.service.as_ref() {
            service.set_client_tables(tables);
        }
        self.thumb_indices.clear();
        self.pending.clear();
    }

    /// Returns a cached thumbnail without scheduling a decode.
    pub(crate) fn cached_thumbnail(&self, key: &ThumbKey) -> Option<Image> {
        self.service.as_ref().and_then(|service| service.get(key))
    }

    /// Returns a cached thumbnail, or schedules a background decode and returns `None`.
    pub(crate) fn request_thumbnail(&self, key: ThumbKey) -> Option<Image> {
        self.service
            .as_ref()
            .and_then(|service| service.request(key))
    }

    /// Updates the tree's thumbnail service after a graphics edit, dropping the
    /// cached icons that the changed resource affects so rows refresh.
    pub(crate) fn set_gfx_bitmap(&mut self, file: &str, resource_id: u32, png: Option<Vec<u8>>) {
        if let Some(service) = self.service.as_ref() {
            service.set_bitmap(file, resource_id, png);
        }
        let affected = |key: &ThumbKey| thumbnail_affected_by(key, file, resource_id);
        self.thumb_indices.retain(|key, _| !affected(key));
        self.pending.retain(|key| !affected(key));
    }

    /// Re-requests and refreshes the tree rows whose icon shows the changed
    /// bitmap, in place, without rebuilding the tree.
    pub(crate) fn refresh_gfx_bitmap(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: Handle<TreeView<Msg>>,
        file: &str,
        resource_id: u32,
    ) {
        if self.service.is_none() {
            return;
        }
        let mut keys = Vec::new();
        for section in &self.model.sections {
            for row in &section.rows {
                if let Some(key) = &row.thumb
                    && thumbnail_affected_by(key, file, resource_id)
                    && !keys.contains(key)
                {
                    keys.push(key.clone());
                }
            }
        }
        for row in &self.model.extra_roots {
            if let Some(key) = &row.thumb
                && thumbnail_affected_by(key, file, resource_id)
                && !keys.contains(key)
            {
                keys.push(key.clone());
            }
        }
        let mut ready = Vec::new();
        let mut pending = Vec::new();
        if let Some(service) = self.service.as_ref() {
            for key in keys {
                if let Some(image) = service.request(key.clone()) {
                    ready.push((key, image));
                } else {
                    pending.push(key);
                }
            }
        }
        for key in pending {
            self.pending.insert(key);
        }
        for (key, image) in ready {
            self.apply_thumbnail(ui, tree_handle, key, image);
        }
    }

    /// Drops the tree's overrides/cached icons for one externally reloaded
    /// graphics bitmap without replacing it with unsaved edit bytes.
    pub(crate) fn clear_gfx_bitmap(&mut self, file: &str, resource_id: u32) {
        if let Some(service) = self.service.as_ref() {
            service.clear_bitmap(file, resource_id);
        }
        let affected = |key: &ThumbKey| thumbnail_affected_by(key, file, resource_id);
        self.thumb_indices.retain(|key, _| !affected(key));
        self.pending.retain(|key| !affected(key));
    }

    /// Updates the shared lazy-tooltip context with the open project and
    /// graphics source after a project load or tree rebuild.
    pub(crate) fn set_tooltip_context(
        &self,
        project: &Arc<Project>,
        refs: &Arc<RefIndex>,
        source: Option<AppBitmapSource>,
    ) {
        let mut context = self
            .tooltip_context
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        context.set_project(project, refs, source);
    }

    /// Reattaches fresh weak project/ref handles after an edit mutated the
    /// project through `App::edit_project`. Weak pointers must be recreated
    /// after every edit because `Arc::make_mut` can move the value to a new
    /// allocation and disassociate older weak pointers.
    pub(crate) fn attach_tooltip_project(
        &self,
        project: &Arc<Project>,
        refs: &Arc<RefIndex>,
        source: Option<AppBitmapSource>,
    ) {
        let mut context = self
            .tooltip_context
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        context.attach_project(project, refs, source);
    }

    /// Drops the weak project/ref handles before an `Arc::make_mut` edit so
    /// the mutation stays in place and tooltips cannot observe a stale value.
    pub(crate) fn detach_tooltip_project(&self) {
        let mut context = self
            .tooltip_context
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        context.detach_project();
    }

    #[cfg(test)]
    pub(crate) fn tooltip_for_node(&self, node: NodeId) -> Option<Tooltip> {
        let mut context = self
            .tooltip_context
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        context.tooltip(node)
    }

    pub(crate) fn filter_edit(&self) -> Handle<Edit<Msg>> {
        self.filter_edit
    }

    #[cfg(test)]
    pub(crate) fn pending_count(&self) -> usize {
        self.pending.len()
    }

    #[cfg(test)]
    pub(crate) fn loaded_icon_count(&self) -> usize {
        self.thumb_indices.len()
    }

    #[cfg(test)]
    pub(crate) fn last_filter_us(&self) -> u128 {
        self.last_filter_us
    }

    pub(crate) fn filter_text(&self) -> &str {
        &self.filter
    }

    /// The widget id of the tree filter box (for focus routing).
    pub(crate) fn filter_edit_id(&self) -> bevel::WidgetId {
        self.filter_edit.id()
    }

    /// Whether the tree filter box currently has keyboard focus.
    pub(crate) fn filter_has_focus(&self, ui: &Ui<Msg>) -> bool {
        ui.has_focus(self.filter_edit)
    }

    /// Selects a tree node by key, expanding its section first.
    pub(crate) fn select_node(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: &mut Handle<TreeView<Msg>>,
        node_key: &str,
    ) {
        if let Some(section) = section_for_node_key(node_key) {
            self.expanded.insert(section.to_owned());
        }
        self.refresh_tree(ui, tree_handle);
        if let Some(node) = ui[*tree_handle].find(node_key) {
            ui[*tree_handle].set_selected(Some(node));
        }
    }

    /// The expanded Project tree section ids, sorted for canonical settings.
    pub(crate) fn expanded_sections(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.expanded.iter().cloned().collect();
        ids.sort();
        ids
    }

    /// Restores the expanded sections after `load` (which clears expansion).
    pub(crate) fn restore_expanded(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: &mut Handle<TreeView<Msg>>,
        sections: &[String],
    ) {
        let known: HashSet<&str> = self
            .model
            .sections
            .iter()
            .map(|section| section.id.as_str())
            .collect();
        self.expanded = sections
            .iter()
            .filter(|id| known.contains(id.as_str()))
            .cloned()
            .collect();
        if !self.expanded.is_empty() {
            self.refresh_tree(ui, tree_handle);
        }
    }

    /// Replaces the app-side model (for example after a library rename)
    /// without dropping expansion or filter state.
    pub(crate) fn update_model(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: &mut Handle<TreeView<Msg>>,
        model: Model,
    ) {
        self.model = model;
        self.refresh_tree(ui, tree_handle);
    }

    fn load(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: &mut Handle<TreeView<Msg>>,
        model: Model,
        service: Option<ThumbService>,
    ) {
        self.service = service;
        self.model = model;
        self.filter.clear();
        self.expanded.clear();
        self.pending.clear();
        self.thumb_indices.clear();
        self.tooltip_context
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .nodes
            .clear();
        let (images, generics) = base_images();
        self.images = images;
        self.generics = generics;
        self.images_version = self.images_version.wrapping_add(1);
        self.widget_images_version = self.images_version.wrapping_sub(1);
        ui[self.filter_edit].set_text("");
        self.refresh_tree(ui, tree_handle);
    }

    fn clear_project(&mut self, ui: &mut Ui<Msg>, tree_handle: &mut Handle<TreeView<Msg>>) {
        self.service = None;
        self.model = Model::default();
        self.filter.clear();
        self.expanded.clear();
        self.pending.clear();
        self.thumb_indices.clear();
        self.tooltip_context
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        ui[self.filter_edit].set_text("");
        show_no_project(ui, *tree_handle);
    }

    fn add_thumbnail(&mut self, key: ThumbKey, image: Image) -> Option<usize> {
        if let Some(&index) = self.thumb_indices.get(&key) {
            return Some(index);
        }
        let index = self.images.push(image);
        self.thumb_indices.insert(key, index);
        self.images_version = self.images_version.wrapping_add(1);
        Some(index)
    }

    /// Pushes a thumbnail into the shared image list and swaps the icons of all
    /// materialised rows that use it, without rebuilding the tree.
    fn apply_thumbnail(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: Handle<TreeView<Msg>>,
        key: ThumbKey,
        image: Image,
    ) {
        let Some(index) = self.add_thumbnail(key.clone(), image) else {
            return;
        };
        ui[tree_handle].set_images(self.images.clone());
        self.widget_images_version = self.images_version;
        let mut nodes = Vec::new();
        for section in &self.model.sections {
            for row in &section.rows {
                if row.thumb.as_ref() == Some(&key) {
                    nodes.push(row.node_key.clone());
                }
            }
        }
        for row in &self.model.extra_roots {
            if row.thumb.as_ref() == Some(&key) {
                nodes.push(row.node_key.clone());
            }
        }
        for node_key in nodes {
            if let Some(node) = ui[tree_handle].find(&node_key) {
                ui[tree_handle].set_node_image(node, index);
            }
        }
    }

    fn row_icon(&self, section: &Section, row: &Row) -> usize {
        if row.node_key.starts_with("broken:") {
            return self.generics.broken;
        }
        row.thumb
            .as_ref()
            .and_then(|key| self.thumb_indices.get(key).copied())
            .unwrap_or_else(|| self.generics.index(section.icon))
    }

    /// Adds any missing thumbnails to the image list and pushes the updated
    /// list to the tree. Arrived thumbnails trigger a redraw; pending keys wait
    /// for `ThumbReady`.
    fn prepare_thumbnails(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: Handle<TreeView<Msg>>,
        needed: Vec<ThumbKey>,
    ) {
        if needed.is_empty() {
            return;
        }
        let mut seen = HashSet::new();
        let mut adds: Vec<(ThumbKey, Image)> = Vec::new();
        let mut pending: Vec<ThumbKey> = Vec::new();
        for key in needed {
            if self.thumb_indices.contains_key(&key) || !seen.insert(key.clone()) {
                continue;
            }
            if let Some(service) = self.service.as_ref() {
                if let Some(image) = service.get(&key) {
                    adds.push((key, image));
                } else if let Some(image) = service.request(key.clone()) {
                    adds.push((key, image));
                } else {
                    pending.push(key);
                }
            }
        }
        for key in pending {
            self.pending.insert(key);
        }
        for (key, image) in adds {
            let _ = self.add_thumbnail(key, image);
        }
        if self.images_version != self.widget_images_version {
            ui[tree_handle].set_images(self.images.clone());
            self.widget_images_version = self.images_version;
        }
    }

    fn row_node(&self, section: &Section, row: &Row) -> TreeNode {
        let mut node = TreeNode::new(&row.caption)
            .key(&row.node_key)
            .image(self.row_icon(section, row))
            .has_children(!row.children.is_empty())
            .renameable(inline_renameable(&row.node_key));
        if !row.detail.is_empty() {
            node = node.detail(row.detail.clone());
        }
        node
    }

    /// Attaches nested rows (such as a generated table under its source) and
    /// expands their parent when a filter is showing matching children.
    fn attach_row_children(
        &self,
        tree: &mut TreeView<Msg>,
        section: &Section,
        parent: NodeId,
        row: &Row,
        expand: bool,
        registrations: &mut Vec<(NodeId, NodeTooltipSource)>,
    ) {
        if row.children.is_empty() {
            return;
        }
        let children: Vec<TreeNode> = row
            .children
            .iter()
            .map(|child| self.row_node(section, child))
            .collect();
        let ids = tree.set_children(parent, children);
        for (id, child) in ids.iter().zip(row.children.iter()) {
            if let Some(source) = node_tooltip_source(&child.node_key) {
                registrations.push((*id, source));
            }
            self.attach_row_children(tree, section, *id, child, expand, registrations);
        }
        if expand {
            tree.expand(parent);
        }
    }

    /// Rebuilds the TreeView roots/children from the model and current filter.
    fn refresh_tree(&mut self, ui: &mut Ui<Msg>, tree_handle: &mut Handle<TreeView<Msg>>) {
        #[cfg(test)]
        {
            self.refresh_count += 1;
        }
        if self.model.sections.is_empty() && self.model.extra_roots.is_empty() {
            self.tooltip_context
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .nodes
                .clear();
            show_no_project(ui, *tree_handle);
            return;
        }
        let selected_key = {
            let tree = &ui[*tree_handle];
            tree.selected()
                .and_then(|node| tree.key(node).map(str::to_owned))
        };

        let filtering = !self.filter.is_empty();
        let query = self.filter.to_lowercase();
        let mut plan: Vec<(usize, Vec<usize>, bool)> = Vec::new();
        for (section_index, section) in self.model.sections.iter().enumerate() {
            let rows: Vec<usize> = if filtering {
                section
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| row.matches(&query))
                    .map(|(index, _)| index)
                    .collect()
            } else {
                (0..section.rows.len()).collect()
            };
            if filtering && rows.is_empty() {
                continue;
            }
            let expanded = if filtering {
                true
            } else {
                self.expanded.contains(section.id.as_str())
            };
            plan.push((section_index, rows, expanded));
        }
        let extra_roots: Vec<Row> = self
            .model
            .extra_roots
            .iter()
            .filter(|row| !filtering || row.matches(&query))
            .cloned()
            .collect();

        // Collect the thumbnails needed by the rows that will be materialised now.
        let mut needed: Vec<ThumbKey> = Vec::new();
        for (section_index, rows, expanded) in &plan {
            if !expanded {
                continue;
            }
            let section = &self.model.sections[*section_index];
            for &row_index in rows {
                if let Some(thumb) = &section.rows[row_index].thumb {
                    needed.push(thumb.clone());
                }
            }
        }
        for row in &extra_roots {
            if let Some(thumb) = &row.thumb {
                needed.push(thumb.clone());
            }
        }
        self.prepare_thumbnails(ui, *tree_handle, needed);

        let mut registrations: Vec<(NodeId, NodeTooltipSource)> = Vec::new();
        {
            let tree = &mut ui[*tree_handle];
            tree.clear();
            for (section_index, rows, expanded) in &plan {
                let section = &self.model.sections[*section_index];
                let caption = format!("{} ({})", section.title, format_count(section.rows.len()));
                let root = tree.add_root(
                    TreeNode::new(caption)
                        .key(format!("table:{}", section.id))
                        .image(self.generics.index(section.icon))
                        .has_children(!section.rows.is_empty())
                        .renameable(false),
                );
                if *expanded && !rows.is_empty() {
                    let children: Vec<TreeNode> = rows
                        .iter()
                        .map(|&row_index| self.row_node(section, &section.rows[row_index]))
                        .collect();
                    let ids = tree.set_children(root, children);
                    for (id, &row_index) in ids.iter().zip(rows.iter()) {
                        let row = &section.rows[row_index];
                        if let Some(source) = node_tooltip_source(&row.node_key) {
                            registrations.push((*id, source));
                        }
                        self.attach_row_children(
                            tree,
                            section,
                            *id,
                            row,
                            filtering,
                            &mut registrations,
                        );
                    }
                    tree.expand(root);
                }
            }
            for row in &extra_roots {
                let icon = match row.node_key.as_str() {
                    "formulas" => Icon::Formulas,
                    key if key.starts_with("broken:") => Icon::Error,
                    _ => Icon::Default,
                };
                let icon = self.generics.index(icon);
                let id = tree.add_root(
                    TreeNode::new(&row.caption)
                        .key(&row.node_key)
                        .image(icon)
                        .detail(row.detail.clone())
                        .renameable(false),
                );
                if let Some(source) = node_tooltip_source(&row.node_key) {
                    registrations.push((id, source));
                }
            }
            if let Some(key) = selected_key
                && let Some(node) = tree.find(&key)
            {
                tree.set_selected(Some(node));
            }
        }
        let mut context = self
            .tooltip_context
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        context.nodes.clear();
        for (id, source) in registrations {
            context.nodes.insert(id, source);
        }
    }

    /// Materialises one section's children in place and expands it, keeping
    /// the tree's scroll position and selection untouched. Used for keyboard
    /// and mouse expansion of large tables such as Items.
    fn expand_section(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: &mut Handle<TreeView<Msg>>,
        section_id: &str,
    ) {
        let Some(section_index) = self
            .model
            .sections
            .iter()
            .position(|section| section.id == section_id)
        else {
            return;
        };
        if self.model.sections[section_index].rows.is_empty() {
            return;
        }
        let filtering = !self.filter.is_empty();
        let query = self.filter.to_lowercase();
        let rows: Vec<usize> = if filtering {
            self.model.sections[section_index]
                .rows
                .iter()
                .enumerate()
                .filter(|(_, row)| row.matches(&query))
                .map(|(index, _)| index)
                .collect()
        } else {
            (0..self.model.sections[section_index].rows.len()).collect()
        };
        if rows.is_empty() {
            return;
        }
        let root_key = format!("table:{section_id}");
        let Some(root) = ui[*tree_handle].find(&root_key) else {
            return;
        };
        if ui[*tree_handle].children(root).is_none() {
            let needed: Vec<ThumbKey> = {
                let section = &self.model.sections[section_index];
                rows.iter()
                    .filter_map(|&row_index| section.rows[row_index].thumb.clone())
                    .filter(|thumb| !self.thumb_indices.contains_key(thumb))
                    .collect()
            };
            self.prepare_thumbnails(ui, *tree_handle, needed);
            let children = {
                let section = &self.model.sections[section_index];
                rows.iter()
                    .map(|&row_index| self.row_node(section, &section.rows[row_index]))
                    .collect::<Vec<_>>()
            };
            let ids = ui[*tree_handle].set_children(root, children);
            let mut registrations: Vec<(NodeId, NodeTooltipSource)> = Vec::new();
            for (id, &row_index) in ids.iter().zip(rows.iter()) {
                let section = &self.model.sections[section_index];
                let row = &section.rows[row_index];
                if let Some(source) = node_tooltip_source(&row.node_key) {
                    registrations.push((*id, source));
                }
                self.attach_row_children(
                    &mut ui[*tree_handle],
                    section,
                    *id,
                    row,
                    filtering,
                    &mut registrations,
                );
            }
            let mut context = self
                .tooltip_context
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for (id, source) in registrations {
                context.nodes.insert(id, source);
            }
        }
        ui[*tree_handle].expand(root);
    }

    /// Updates one existing row's caption in place (preserving selection,
    /// expansion and scroll), falling back to a rebuild while filtering.
    pub(crate) fn update_row_caption(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: &mut Handle<TreeView<Msg>>,
        project: &Project,
        node_key: &str,
        caption: &str,
    ) {
        let mut changed = false;
        let mut old_lower: Option<String> = None;
        let mut still_matches = self.filter.is_empty();
        let query = self.filter.to_lowercase();
        for section in &mut self.model.sections {
            if let Some(row) = section.rows.iter_mut().find(|row| row.node_key == node_key) {
                if row.caption != caption {
                    old_lower = Some(row.lower_name.clone());
                    row.caption = caption.to_owned();
                    row.lower_name = caption.to_lowercase();
                    changed = true;
                }
                still_matches |= self.filter.is_empty() || row.matches(&query);
                break;
            }
        }
        for row in &mut self.model.extra_roots {
            if row.node_key == node_key {
                if row.caption != caption {
                    old_lower = Some(row.lower_name.clone());
                    row.caption = caption.to_owned();
                    row.lower_name = caption.to_lowercase();
                    changed = true;
                }
                still_matches |= self.filter.is_empty() || row.matches(&query);
            }
        }
        if !changed {
            return;
        }
        self.recompute_duplicate_details(ui, tree_handle, project, node_key, old_lower.as_deref());
        if still_matches {
            if let Some(node) = ui[*tree_handle].find(node_key) {
                ui[*tree_handle].set_caption(node, caption);
            }
        } else {
            self.refresh_tree(ui, tree_handle);
        }
    }

    /// Refreshes one record row's display name and thumbnail after an editor
    /// edit or undo, without rebuilding the tree or moving the scroll position.
    pub(crate) fn refresh_record_row(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: &mut Handle<TreeView<Msg>>,
        project: &Project,
        table: &str,
        key: &Key,
    ) {
        let node_key = format!("record:{table}:{}", key.as_str());
        let caption = crate::display::record_name(project, table, key);
        let thumb = project
            .tables
            .get(table)
            .and_then(|records| records.get(key))
            .and_then(|record| record_icon(project, table, record))
            .filter(|thumb| {
                project
                    .graphics
                    .files
                    .get(&thumb.gfx_file)
                    .is_some_and(|gfx| gfx.bitmaps.contains_key(&thumb.resource_id))
            });
        let generic = self
            .generics
            .index(table_icon_kind_in(Some(project), table));
        let mut caption_changed = false;
        let mut old_lower: Option<String> = None;
        let mut thumb_changed = false;
        let mut still_matches = self.filter.is_empty();
        let query = self.filter.to_lowercase();
        for section in &mut self.model.sections {
            if let Some(row) = section.rows.iter_mut().find(|row| row.node_key == node_key) {
                if row.caption != caption {
                    old_lower = Some(row.lower_name.clone());
                    row.caption = caption.clone();
                    row.lower_name = caption.to_lowercase();
                    caption_changed = true;
                }
                if row.thumb != thumb {
                    row.thumb = thumb.clone();
                    thumb_changed = true;
                }
                still_matches |= self.filter.is_empty() || row.matches(&query);
                break;
            }
        }
        if !caption_changed && !thumb_changed {
            return;
        }
        if caption_changed {
            self.recompute_duplicate_details(
                ui,
                tree_handle,
                project,
                &node_key,
                old_lower.as_deref(),
            );
        }
        if !still_matches {
            self.refresh_tree(ui, tree_handle);
            return;
        }
        let Some(node) = ui[*tree_handle].find(&node_key) else {
            return;
        };
        if caption_changed {
            ui[*tree_handle].set_caption(node, &caption);
        }
        if thumb_changed {
            let mut image = None;
            let mut pending = None;
            if let Some(thumb) = &thumb {
                if let Some(&index) = self.thumb_indices.get(thumb) {
                    let _ = index;
                    image = None;
                } else if let Some(service) = self.service.as_ref() {
                    if let Some(ready) = service.get(thumb) {
                        image = Some(ready);
                    } else if let Some(ready) = service.request(thumb.clone()) {
                        image = Some(ready);
                    } else {
                        pending = Some(thumb.clone());
                    }
                }
            }
            if let Some(thumb) = pending {
                self.pending.insert(thumb);
            }
            if let Some(image) = image
                && let Some(thumb) = &thumb
            {
                let _ = self.add_thumbnail(thumb.clone(), image);
            }
            if self.images_version != self.widget_images_version {
                ui[*tree_handle].set_images(self.images.clone());
                self.widget_images_version = self.images_version;
            }
            let icon = thumb
                .as_ref()
                .and_then(|thumb| self.thumb_indices.get(thumb).copied())
                .unwrap_or(generic);
            ui[*tree_handle].set_node_image(node, icon);
        }
    }

    /// Updates one GUI screen row's "Changed" detail after a screen-content
    /// edit without rebuilding the whole project tree.
    pub(crate) fn refresh_gui_screen_row(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: &mut Handle<TreeView<Msg>>,
        project: &Project,
        screen_key: &str,
    ) {
        let node_key = format!("gui-screen:{screen_key}");
        let detail = if project.gui.screens.contains_key(screen_key) {
            "Changed"
        } else {
            ""
        };
        let row = self
            .model
            .sections
            .iter_mut()
            .find_map(|section| find_row_mut(&mut section.rows, &node_key))
            .or_else(|| find_row_mut(&mut self.model.extra_roots, &node_key));
        let Some(row) = row else {
            return;
        };
        if row.detail == detail {
            return;
        }
        row.detail = detail.to_owned();
        if let Some(node) = ui[*tree_handle].find(&node_key) {
            ui[*tree_handle].set_detail(node, detail);
        }
    }

    /// Refreshes one map row's display name after a header edit or undo.
    pub(crate) fn refresh_map_row(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: &mut Handle<TreeView<Msg>>,
        project: &Project,
        key: &Key,
    ) {
        let node_key = format!("map:{}", key.as_str());
        let caption = crate::display::map_name(project, key);
        self.update_row_caption(ui, tree_handle, project, &node_key, &caption);
    }

    /// Refreshes one quest row's display name after its metadata title edit.
    pub(crate) fn refresh_quest_row(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: &mut Handle<TreeView<Msg>>,
        project: &Project,
        key: &Key,
    ) {
        let node_key = format!("quest:{}", key.as_str());
        let caption = crate::display::quest_name(project, key);
        self.update_row_caption(ui, tree_handle, project, &node_key, &caption);
    }

    /// Recomputes duplicate-name dimmed details after a live caption change and
    /// updates only the tree rows whose detail changed. Only groups named by the
    /// old or new caption can change, so typing a name skips every other group.
    fn recompute_duplicate_details(
        &mut self,
        ui: &mut Ui<Msg>,
        tree_handle: &mut Handle<TreeView<Msg>>,
        project: &Project,
        node_key: &str,
        old_lower: Option<&str>,
    ) {
        let mut updates = Vec::new();
        if let Some(section) = self
            .model
            .sections
            .iter_mut()
            .find(|section| section.rows.iter().any(|row| row.node_key == node_key))
        {
            updates = recompute_row_group_details(project, &mut section.rows, node_key, old_lower);
        } else if self
            .model
            .extra_roots
            .iter()
            .any(|row| row.node_key == node_key)
        {
            updates = recompute_row_group_details(
                project,
                &mut self.model.extra_roots,
                node_key,
                old_lower,
            );
        }
        for (node_key, detail) in updates {
            if let Some(node) = ui[*tree_handle].find(&node_key) {
                ui[*tree_handle].set_detail(node, detail);
            }
        }
    }

    fn key_of(&self, ui: &Ui<Msg>, tree: Handle<TreeView<Msg>>, node: NodeId) -> Option<String> {
        ui[tree].key(node).map(str::to_owned)
    }
}

fn format_count(count: usize) -> String {
    let digits = count.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// A plain label for a human-entered page/file name (`getting_started` ->
/// `Getting started`); unknown names keep their characters, never raw keys.
fn humanize_stem(text: &str) -> String {
    crate::display::humanize_slug(text)
}

/// Title-case singular label for a record table, used in "New Item" style
/// commands and status messages.
/// Order of the fixed table sections in the Project tree, used when a
/// Start page tie-breaks equal record counts.
pub(crate) fn table_order_rank(table: &str) -> usize {
    const ORDER: [&str; 7] = [
        "items",
        "npcs",
        "spells",
        "classes",
        "shops",
        "inns",
        "skill_masters",
    ];
    ORDER
        .iter()
        .position(|candidate| *candidate == table)
        .unwrap_or(ORDER.len())
}

fn client_drawing_row() -> Row {
    Row {
        node_key: "client-drawing".to_owned(),
        caption: "Client Drawing".to_owned(),
        lower_name: "client drawing".to_owned(),
        lower_key: "client drawing gfx/client_tables.toml".to_owned(),
        id_text: None,
        detail: "gfx/client_tables.toml".to_owned(),
        thumb: None,
        children: Vec::new(),
    }
}

fn row_from(
    node_key: String,
    name: &str,
    search_key: &str,
    id: Option<u32>,
    thumb: Option<ThumbKey>,
) -> Row {
    Row {
        node_key,
        caption: name.to_owned(),
        lower_name: name.to_lowercase(),
        lower_key: search_key.to_lowercase(),
        id_text: id.map(|value| format!("#{value}")),
        detail: String::new(),
        thumb,
        children: Vec::new(),
    }
}

fn inline_renameable(node_key: &str) -> bool {
    node_key.starts_with("record:")
        || node_key.starts_with("map:")
        || node_key.starts_with("quest:")
        || node_key.starts_with("help:")
}

fn duplicate_item(node_key: &str) -> crate::display::DuplicateItem {
    if let Some(rest) = node_key.strip_prefix("record:")
        && let Some((table, key)) = rest.split_once(':')
        && let Ok(key) = Key::new(key)
    {
        return crate::display::DuplicateItem::Record {
            table: table.to_owned(),
            key,
        };
    }
    if let Some(key) = node_key.strip_prefix("map:")
        && let Ok(key) = Key::new(key)
    {
        return crate::display::DuplicateItem::Map(key);
    }
    if let Some(key) = node_key.strip_prefix("quest:")
        && let Ok(key) = Key::new(key)
    {
        return crate::display::DuplicateItem::Quest(key);
    }
    crate::display::DuplicateItem::Other
}

/// Recomputes duplicate details for the changed row and the old name's group
/// in `rows`, returning the rows whose detail text actually changed.
fn recompute_row_group_details(
    project: &Project,
    rows: &mut [Row],
    node_key: &str,
    old_lower: Option<&str>,
) -> Vec<(String, String)> {
    let Some(changed) = rows.iter().position(|row| row.node_key == node_key) else {
        return Vec::new();
    };
    let new_lower = rows[changed].lower_name.clone();
    let mut names = vec![new_lower];
    if let Some(old) = old_lower
        && !names.iter().any(|name| name == old)
    {
        names.push(old.to_owned());
    }
    let affected: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| names.iter().any(|name| name == &row.lower_name))
        .map(|(index, _)| index)
        .collect();
    let old_details: Vec<(usize, String)> = affected
        .iter()
        .map(|&index| (index, rows[index].detail.clone()))
        .collect();
    for &index in &affected {
        rows[index].detail.clear();
    }
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for &index in &affected {
        groups
            .entry(rows[index].lower_name.clone())
            .or_default()
            .push(index);
    }
    for indices in groups.into_values() {
        if indices.len() < 2 {
            continue;
        }
        let items: Vec<_> = indices
            .iter()
            .map(|&index| duplicate_item(&rows[index].node_key))
            .collect();
        for (index, detail) in indices
            .into_iter()
            .zip(crate::display::duplicate_details(project, &items))
        {
            rows[index].detail = detail;
        }
    }
    old_details
        .into_iter()
        .filter_map(|(index, old)| {
            let new = rows[index].detail.clone();
            (new != old).then(|| (rows[index].node_key.clone(), new))
        })
        .collect()
}

fn assign_duplicate_details_rows(project: &Project, rows: &mut [Row]) {
    for row in rows.iter_mut() {
        row.detail.clear();
    }
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, row) in rows.iter().enumerate() {
        groups
            .entry(row.lower_name.clone())
            .or_default()
            .push(index);
    }
    for indices in groups.into_values() {
        if indices.len() < 2 {
            continue;
        }
        let items: Vec<_> = indices
            .iter()
            .map(|&index| duplicate_item(&rows[index].node_key))
            .collect();
        for (index, detail) in indices
            .into_iter()
            .zip(crate::display::duplicate_details(project, &items))
        {
            rows[index].detail = detail;
        }
    }
}

fn assign_duplicate_details(project: &Project, model: &mut Model) {
    for section in &mut model.sections {
        assign_duplicate_details_rows(project, &mut section.rows);
    }
    assign_duplicate_details_rows(project, &mut model.extra_roots);
}

/// Builds the app-side model for a project (used after a manifest rename).
pub(crate) fn build_model_for_app(project: &Project, source: Option<&AppBitmapSource>) -> Model {
    build_model(project, source)
}

fn build_model(project: &Project, source: Option<&AppBitmapSource>) -> Model {
    let body_skins = if project.graphics.files.contains_key("gfx008") {
        source.map_or(gfx_lib::BODY_SKIN_COUNT, crate::gfx_preview::body_skins)
    } else {
        gfx_lib::BODY_SKIN_COUNT
    };
    let table_section = |table: &str| -> Section {
        let mut entries: Vec<(Option<u32>, String, Row)> = Vec::new();
        if let Some(records) = project.tables.get(table) {
            for (key, record) in records {
                let lock_id = project.lock.table(table).and_then(|lock| lock.id_of(key));
                let name = crate::display::record_name(project, table, key);
                let thumb = record_icon(project, table, record).filter(|thumb| {
                    project
                        .graphics
                        .files
                        .get(&thumb.gfx_file)
                        .is_some_and(|gfx| gfx.bitmaps.contains_key(&thumb.resource_id))
                });
                let row = row_from(
                    format!("record:{table}:{}", key.as_str()),
                    &name,
                    key.as_str(),
                    lock_id,
                    thumb,
                );
                entries.push((lock_id, key.as_str().to_owned(), row));
            }
        }
        entries.sort_by(|left, right| {
            left.0
                .unwrap_or(u32::MAX)
                .cmp(&right.0.unwrap_or(u32::MAX))
                .then_with(|| left.1.cmp(&right.1))
        });
        Section {
            id: table.to_owned(),
            title: crate::display::table_title_in(Some(project), table),
            icon: table_icon_kind_in(Some(project), table),
            rows: entries.into_iter().map(|(_, _, row)| row).collect(),
        }
    };

    let mut maps_entries: Vec<(Option<u32>, String, Row)> = Vec::new();
    for (key, map) in &project.map_documents {
        let id = project.lock.table("maps").and_then(|lock| lock.id_of(key));
        let _ = map;
        let display = crate::display::map_name(project, key);
        let name = display.as_str();
        let row = row_from(
            format!("map:{}", key.as_str()),
            name,
            key.as_str(),
            id,
            None,
        );
        maps_entries.push((id, key.as_str().to_owned(), row));
    }
    maps_entries.sort_by(|left, right| {
        left.0
            .unwrap_or(u32::MAX)
            .cmp(&right.0.unwrap_or(u32::MAX))
            .then_with(|| left.1.cmp(&right.1))
    });

    let mut quest_entries: Vec<(Option<u32>, String, Row)> = Vec::new();
    for key in project.quests.keys() {
        let id = project
            .lock
            .table("quests")
            .and_then(|lock| lock.id_of(key));
        let caption = crate::display::quest_name(project, key);
        let row = row_from(
            format!("quest:{}", key.as_str()),
            &caption,
            key.as_str(),
            id,
            None,
        );
        quest_entries.push((id, key.as_str().to_owned(), row));
    }
    quest_entries.sort_by(|left, right| {
        left.0
            .unwrap_or(u32::MAX)
            .cmp(&right.0.unwrap_or(u32::MAX))
            .then_with(|| left.1.cmp(&right.1))
    });

    let mut gfx_rows: Vec<(String, Row)> = Vec::new();
    for (file, gfx) in &project.graphics.files {
        let ids: Vec<u32> = gfx.bitmaps.keys().copied().collect();
        let is_sheet = gfx_lib::library_info(file).is_some_and(|info| info.is_sheet_based());
        let is_bodies = gfx_lib::library_info(file)
            .is_some_and(|info| info.layout == gfx_lib::LibraryLayout::CharacterBodies);
        let count = if is_sheet || is_bodies {
            gfx_lib::group_entries_with_body_skins(file, &ids, body_skins).len()
        } else {
            gfx.bitmaps.len()
        };
        let name = project.gfx_display_name(file);
        let caption = if is_sheet {
            format!("{name} ({} sheets)", format_count(count))
        } else if is_bodies {
            format!("{name} ({} skins)", format_count(count))
        } else {
            format!("{name} ({})", format_count(count))
        };
        let row = Row {
            node_key: format!("gfx:{file}"),
            caption,
            lower_name: format!("{name} {file}").to_lowercase(),
            lower_key: file.to_lowercase(),
            id_text: None,
            detail: String::new(),
            thumb: None,
            children: Vec::new(),
        };
        gfx_rows.push((file.clone(), row));
    }
    gfx_rows.sort_by(|left, right| left.0.cmp(&right.0));

    let mut string_rows: Vec<(String, Row)> = Vec::new();
    let mut help_rows: Vec<(String, Row)> = Vec::new();
    // Client string documents come from the project's schema: one row per
    // multilingual group (e.g. Dialog Texts, UI Texts) and one per standalone
    // table. Generated tables (Credits Check) appear as children of the table
    // they are built from instead of cluttering the main list.
    if !project.string_schema.tables.is_empty() || !project.string_schema.groups.is_empty() {
        let mut derived_rows: Vec<(String, Row)> = Vec::new();
        let mut parent_rows: HashMap<String, usize> = HashMap::new();
        for table in &project.string_schema.tables {
            if project.string_schema.group_for_file(&table.file).is_some() {
                continue;
            }
            let relative = format!("strings/{}.toml", table.file);
            let caption = crate::display::client_file_title_in(Some(project), &relative);
            let row = Row {
                node_key: format!("string:{relative}"),
                caption: caption.clone(),
                lower_name: format!("{caption} {}", table.file).to_lowercase(),
                lower_key: relative.to_lowercase(),
                id_text: None,
                detail: String::new(),
                thumb: None,
                children: Vec::new(),
            };
            if table.is_derived()
                && let Some(source) = project.string_schema.derived_source(&table.file)
            {
                derived_rows.push((source.to_owned(), row));
                continue;
            }
            parent_rows.insert(table.file.clone(), string_rows.len());
            string_rows.push((format!("{}:{}", table.file, relative), row));
        }
        for group in &project.string_schema.groups {
            let Some(first) = group.columns.first() else {
                continue;
            };
            let relative = format!("strings/{}.toml", first.file);
            let caption = crate::display::client_file_title_in(Some(project), &relative);
            let languages = group
                .columns
                .iter()
                .map(|column| column.language.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let row = Row {
                node_key: format!("string:{relative}"),
                caption: caption.clone(),
                lower_name: format!("{caption} {languages}").to_lowercase(),
                lower_key: format!("{} {relative}", group.id).to_lowercase(),
                id_text: None,
                detail: String::new(),
                thumb: None,
                children: Vec::new(),
            };
            let index = string_rows.len();
            for column in &group.columns {
                parent_rows.insert(column.file.clone(), index);
            }
            string_rows.push((format!("group:{}", group.id), row));
        }
        for (source, row) in derived_rows {
            if let Some(&index) = parent_rows.get(&source) {
                string_rows[index].1.children.push(row);
            } else {
                string_rows.push((row.node_key.clone(), row));
            }
        }
    } else {
        // Schema-less fallback: show stored string files by plain titles.
        for relative in project.client_files.keys() {
            if let Some(rest) = relative.strip_prefix("strings/")
                && let Some(stem) = rest.strip_suffix(".toml")
            {
                let caption = crate::display::edf_title_in(Some(project), stem);
                let row = Row {
                    node_key: format!("string:{relative}"),
                    caption: caption.clone(),
                    lower_name: format!("{caption} {stem}").to_lowercase(),
                    lower_key: relative.to_lowercase(),
                    id_text: None,
                    detail: String::new(),
                    thumb: None,
                    children: Vec::new(),
                };
                string_rows.push((relative.clone(), row));
            }
        }
    }
    for relative in project.client_files.keys() {
        if let Some(rest) = relative.strip_prefix("help/")
            && let Some(stem) = rest.strip_suffix(".txt")
        {
            let caption = crate::display::help_page_title(stem);
            let row = row_from(format!("help:{relative}"), &caption, relative, None, None);
            help_rows.push((relative.clone(), row));
        }
    }
    help_rows.sort_by(|left, right| left.0.cmp(&right.0));

    let mut schema_rows: Vec<(String, Row)> = project
        .schemas
        .keys()
        .map(|table| {
            let caption = format!(
                "{} schema",
                crate::display::table_title_in(Some(project), table)
            );
            let row = Row {
                node_key: format!("schema:{table}"),
                lower_name: caption.to_lowercase(),
                lower_key: format!("{table} schema"),
                caption,
                id_text: None,
                detail: String::new(),
                thumb: None,
                children: Vec::new(),
            };
            (table.clone(), row)
        })
        .collect();
    schema_rows.sort_by(|left, right| left.0.cmp(&right.0));

    // Interface screens grouped the way the owner reads them: menu screens,
    // the main screen, panels, windows and boxes/tips. Changed screens carry a
    // quiet "Changed" detail.
    let gui_data = project.gui_data();
    let changed_screen = |key: &str| project.gui.screens.contains_key(key);
    let mut gui_screens: Vec<&eostudio_core::gui::Screen> = gui_data.screens.values().collect();
    gui_screens.sort_by_key(|screen| screen.name.to_lowercase());
    type ScreenGroup<'a> = (&'a str, &'a str, Vec<(String, Row)>);
    let mut groups: Vec<ScreenGroup> = vec![
        ("menu", "Menu Screens", Vec::new()),
        ("main", "Main Screen", Vec::new()),
        ("panels", "Panels", Vec::new()),
        ("windows", "Windows", Vec::new()),
        ("boxes", "Boxes and Tips", Vec::new()),
    ];
    for screen in gui_screens {
        let group_index = if screen.key == "main-menu" {
            1
        } else {
            match screen.kind {
                eostudio_core::gui::ScreenKind::Screen => 0,
                eostudio_core::gui::ScreenKind::Panel | eostudio_core::gui::ScreenKind::Overlay => {
                    2
                }
                eostudio_core::gui::ScreenKind::Window => 3,
                eostudio_core::gui::ScreenKind::Box | eostudio_core::gui::ScreenKind::Popup => 4,
            }
        };
        let mut row = row_from(
            format!("gui-screen:{}", screen.key),
            &screen.name,
            &screen.key,
            None,
            None,
        );
        if changed_screen(&screen.key) {
            row.detail = "Changed".to_owned();
        }
        groups[group_index].2.push((screen.key.clone(), row));
    }
    let mut interface_rows = vec![
        Row {
            node_key: "gui-theme".to_owned(),
            caption: "Colors and Text Styles".to_owned(),
            lower_name: "colors and text styles theme".to_owned(),
            lower_key: "gui/theme.toml".to_owned(),
            id_text: None,
            detail: if project.gui.theme.is_some() {
                "Changed".to_owned()
            } else {
                String::new()
            },
            thumb: None,
            children: Vec::new(),
        },
        Row {
            node_key: "gui-messages".to_owned(),
            caption: "Messages".to_owned(),
            lower_name: "messages status bar".to_owned(),
            lower_key: "gui/messages.toml".to_owned(),
            id_text: None,
            detail: if project.gui.messages.is_some() {
                "Changed".to_owned()
            } else {
                String::new()
            },
            thumb: None,
            children: Vec::new(),
        },
    ];
    for (id, title, mut rows) in groups {
        rows.sort_by_key(|row| row.1.caption.to_lowercase());
        let children: Vec<Row> = rows.into_iter().map(|(_, row)| row).collect();
        interface_rows.push(Row {
            node_key: format!("gui-group:{id}"),
            caption: title.to_owned(),
            lower_name: title.to_lowercase(),
            lower_key: format!("interface {title}"),
            id_text: None,
            detail: String::new(),
            thumb: None,
            children,
        });
    }
    let interface_section = Section {
        id: "interface".to_owned(),
        title: "Interface".to_owned(),
        icon: Icon::Interface,
        rows: interface_rows,
    };

    let mut sections = vec![interface_section];
    for table in [
        "items",
        "npcs",
        "spells",
        "classes",
        "shops",
        "inns",
        "skill_masters",
    ] {
        if project.schemas.contains_key(table) {
            sections.push(table_section(table));
        }
    }
    for (table, schema) in &project.schemas {
        let built_in = matches!(
            table.as_str(),
            "items" | "npcs" | "spells" | "classes" | "shops" | "inns" | "skill_masters" | "maps"
        );
        if !built_in && schema.attach_to.is_none() && schema.strings.is_none() {
            sections.push(table_section(table));
        }
    }
    sections.extend([
        Section {
            id: "maps".to_owned(),
            title: "Maps".to_owned(),
            icon: Icon::Maps,
            rows: maps_entries.into_iter().map(|(_, _, row)| row).collect(),
        },
        Section {
            id: "quests".to_owned(),
            title: "Quests".to_owned(),
            icon: Icon::Quests,
            rows: quest_entries.into_iter().map(|(_, _, row)| row).collect(),
        },
        Section {
            id: "graphics".to_owned(),
            title: "Graphics".to_owned(),
            icon: Icon::Graphics,
            rows: std::iter::once(client_drawing_row())
                .chain(gfx_rows.into_iter().map(|(_, row)| row))
                .collect(),
        },
        Section {
            id: "strings".to_owned(),
            title: "Client Strings".to_owned(),
            icon: Icon::Strings,
            rows: string_rows.into_iter().map(|(_, row)| row).collect(),
        },
        Section {
            id: "help".to_owned(),
            title: "Help Pages".to_owned(),
            icon: Icon::HelpPages,
            rows: help_rows.into_iter().map(|(_, row)| row).collect(),
        },
        Section {
            id: "schemas".to_owned(),
            title: "Schemas".to_owned(),
            icon: Icon::Schemas,
            rows: schema_rows.into_iter().map(|(_, row)| row).collect(),
        },
    ]);
    let mut model = Model {
        sections,
        extra_roots: vec![Row {
            node_key: "formulas".to_owned(),
            caption: "Formulas".to_owned(),
            lower_name: "formulas".to_owned(),
            lower_key: "formulas".to_owned(),
            id_text: None,
            detail: String::new(),
            thumb: None,
            children: Vec::new(),
        }],
    };
    for broken in project.broken_files.values() {
        let name = crate::display::changed_path_title(Some(project), &broken.path);
        let caption = if broken.merge_conflict {
            format!("{name} (has a merge conflict)")
        } else {
            format!("{name} (can't be read)")
        };
        let row = row_from(
            format!("broken:{}", broken.path),
            &caption,
            &broken.path,
            None,
            None,
        );
        let section_id: Option<String> = if broken.path.starts_with("client/strings/") {
            Some("strings".to_owned())
        } else if broken.path.starts_with("client/help/") {
            Some("help".to_owned())
        } else if broken.path.starts_with("gfx/") {
            Some("graphics".to_owned())
        } else if broken.path.starts_with("schema/") {
            Some("schemas".to_owned())
        } else if let Some((table, _)) = broken.path.split_once('/') {
            match table {
                "maps" => Some("maps".to_owned()),
                "quests" => Some("quests".to_owned()),
                other => model
                    .sections
                    .iter()
                    .find(|section| section.id == other)
                    .map(|section| section.id.to_owned()),
            }
        } else {
            None
        };
        if let Some(section_id) = section_id
            && let Some(section) = model
                .sections
                .iter_mut()
                .find(|section| section.id == section_id)
        {
            section.rows.push(row);
        } else {
            model.extra_roots.push(row);
        }
    }
    assign_duplicate_details(project, &mut model);
    model
}

fn section_for_node_key(node_key: &str) -> Option<&str> {
    if let Some(rest) = node_key.strip_prefix("table:") {
        return Some(rest);
    }
    if let Some(rest) = node_key.strip_prefix("record:") {
        return rest.split_once(':').map(|(table, _)| table);
    }
    if node_key.starts_with("map:") {
        return Some("maps");
    }
    if node_key.starts_with("quest:") {
        return Some("quests");
    }
    if node_key.starts_with("gfx:") || node_key == "client-drawing" {
        return Some("graphics");
    }
    if node_key.starts_with("string:") {
        return Some("strings");
    }
    if node_key.starts_with("help:") {
        return Some("help");
    }
    if node_key.starts_with("schema:") {
        return Some("schemas");
    }
    if node_key.starts_with("gui-screen:")
        || node_key.starts_with("gui-group:")
        || node_key == "gui-theme"
        || node_key == "gui-messages"
    {
        return Some("interface");
    }
    None
}

fn doc_key_for_node(node_key: &str) -> Option<DocKey> {
    if let Some(rest) = node_key.strip_prefix("record:") {
        let (table, key) = rest.split_once(':')?;
        let key = Key::new(key).ok()?;
        Some(DocKey::Record {
            table: table.to_owned(),
            key,
        })
    } else if let Some(key) = node_key.strip_prefix("map:") {
        Some(DocKey::Map(Key::new(key).ok()?))
    } else if let Some(key) = node_key.strip_prefix("quest:") {
        Some(DocKey::Quest(Key::new(key).ok()?))
    } else if node_key == "formulas" {
        Some(DocKey::Formulas)
    } else if node_key == "client-drawing" {
        Some(DocKey::ClientDrawing)
    } else if node_key == "gui-theme" {
        Some(DocKey::GuiTheme)
    } else if node_key == "gui-messages" {
        Some(DocKey::GuiMessages)
    } else if let Some(screen) = node_key.strip_prefix("gui-screen:") {
        Some(DocKey::GuiScreen(screen.to_owned()))
    } else if let Some(table) = node_key.strip_prefix("schema:") {
        Some(DocKey::Schema(table.to_owned()))
    } else if let Some(rest) = node_key
        .strip_prefix("string:")
        .or_else(|| node_key.strip_prefix("help:"))
    {
        Some(DocKey::Text(rest.to_owned()))
    } else {
        node_key
            .strip_prefix("gfx:")
            .map(|file| DocKey::Gfx(file.to_owned()))
    }
}

fn copy_text_for_node(node_key: &str) -> Option<&str> {
    if let Some(rest) = node_key.strip_prefix("record:") {
        rest.split_once(':').map(|(_, key)| key)
    } else if let Some(key) = node_key.strip_prefix("map:") {
        Some(key)
    } else if let Some(key) = node_key.strip_prefix("quest:") {
        Some(key)
    } else if let Some(file) = node_key.strip_prefix("gfx:") {
        Some(file)
    } else if let Some(relative) = node_key.strip_prefix("string:") {
        Some(relative)
    } else if let Some(table) = node_key.strip_prefix("schema:") {
        Some(table)
    } else if let Some(screen) = node_key.strip_prefix("gui-screen:") {
        Some(screen)
    } else {
        node_key.strip_prefix("help:")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum NodeTarget {
    Record { table: String, key: Key },
    Map { key: Key },
    Quest { key: Key },
    HelpPage { file: String },
}

impl NodeTarget {
    fn parse(node_key: &str) -> Option<Self> {
        if let Some(rest) = node_key.strip_prefix("record:") {
            let (table, key) = rest.split_once(':')?;
            return Some(Self::Record {
                table: table.to_owned(),
                key: Key::new(key).ok()?,
            });
        }
        if let Some(key) = node_key.strip_prefix("map:") {
            return Some(Self::Map {
                key: Key::new(key).ok()?,
            });
        }
        if let Some(key) = node_key.strip_prefix("quest:") {
            return Some(Self::Quest {
                key: Key::new(key).ok()?,
            });
        }
        if let Some(file) = node_key.strip_prefix("help:") {
            return Some(Self::HelpPage {
                file: file.to_owned(),
            });
        }
        None
    }

    fn delete_target(&self) -> DeleteTarget {
        match self {
            Self::Record { table, key } => DeleteTarget::Record {
                table: table.clone(),
                key: key.clone(),
            },
            Self::Map { key } => DeleteTarget::Map { key: key.clone() },
            Self::Quest { key } => DeleteTarget::Quest { key: key.clone() },
            Self::HelpPage { file } => DeleteTarget::HelpPage { file: file.clone() },
        }
    }

    fn rename_target(&self) -> RenameTarget {
        match self {
            Self::Record { table, key } => RenameTarget::Record {
                table: table.clone(),
                key: key.clone(),
            },
            Self::Map { key } => RenameTarget::Map { key: key.clone() },
            Self::Quest { key } => RenameTarget::Quest { key: key.clone() },
            Self::HelpPage { file } => RenameTarget::HelpPage { file: file.clone() },
        }
    }
}

impl App {
    pub(crate) fn tree_project_loaded(&mut self, ui: &mut Ui<Msg>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let model = build_model(&open.project, self.bitmaps.as_ref());
        let root = open.path.to_string_lossy().into_owned();
        let project = open.project.clone();
        let refs = open.refs.clone();
        let bitmaps = self.bitmaps.clone();
        let tracker = project.seen_content_tracker();
        let fs: Arc<dyn Fs> = Arc::new(NativeFs);
        let source = Arc::new(
            GfxFsSource::new(fs, root)
                .with_content_tracker(tracker)
                .with_client_tables(Arc::new(open.project.client_tables.clone())),
        );
        let service = ThumbService::new(
            source,
            ui.sender(),
            |ready| Msg::Tree(TreeMsg::ThumbReady(ready)),
            ThumbConfig::default(),
        )
        .ok();
        self.tree.set_tooltip_context(&project, &refs, bitmaps);
        self.tree.load(ui, &mut self.project_tree, model, service);
    }

    pub(crate) fn tree_project_closed(&mut self, ui: &mut Ui<Msg>) {
        self.tree.clear_project(ui, &mut self.project_tree);
    }

    pub(crate) fn handle_tree_message(&mut self, ui: &mut Ui<Msg>, message: TreeMsg) {
        match message {
            TreeMsg::FilterChanged(text) => {
                let start = Instant::now();
                self.tree.filter = text;
                self.tree.refresh_tree(ui, &mut self.project_tree);
                self.tree.last_filter_us = start.elapsed().as_micros();
            }
            TreeMsg::Escape => {
                if !self.tree.filter.is_empty() {
                    self.tree.filter.clear();
                    ui[self.tree.filter_edit].set_text("");
                    self.tree.refresh_tree(ui, &mut self.project_tree);
                }
            }
            TreeMsg::Expand(node) => {
                let Some(key) = self.tree.key_of(ui, self.project_tree, node) else {
                    return;
                };
                if let Some(section) = key.strip_prefix("table:") {
                    self.tree.expanded.insert(section.to_owned());
                    self.tree
                        .expand_section(ui, &mut self.project_tree, section);
                } else if let Some(node) = ui[self.project_tree].find(&key) {
                    ui[self.project_tree].expand(node);
                }
            }
            TreeMsg::Collapse(node) => {
                let Some(key) = self.tree.key_of(ui, self.project_tree, node) else {
                    return;
                };
                if let Some(section) = key.strip_prefix("table:") {
                    if self.tree.filter.is_empty() {
                        self.tree.expanded.remove(section);
                    }
                } else if let Some(node) = ui[self.project_tree].find(&key) {
                    ui[self.project_tree].collapse(node);
                }
            }
            TreeMsg::Preview(node) => {
                let Some(key) = self.tree.key_of(ui, self.project_tree, node) else {
                    return;
                };
                if !key.starts_with("table:")
                    && let Some(doc) = doc_key_for_node(&key)
                {
                    self.open_document_preview(doc, ui);
                    // A single click browses in the tree; keep the keyboard focus there.
                    ui.focus(self.project_tree);
                    self.tree_focused.store(true, Ordering::Relaxed);
                    self.refresh_commands(ui);
                }
            }
            TreeMsg::Activate(node) => {
                let Some(key) = self.tree.key_of(ui, self.project_tree, node) else {
                    return;
                };
                if key.starts_with("gui-group:") {
                    if let Some(node) = ui[self.project_tree].find(&key) {
                        let expanded = ui[self.project_tree].is_expanded(node);
                        if expanded {
                            ui[self.project_tree].collapse(node);
                        } else {
                            ui[self.project_tree].expand(node);
                        }
                    }
                    return;
                }
                if let Some(section) = key.strip_prefix("table:") {
                    if !self.tree.filter.is_empty() {
                        return;
                    }
                    if self.tree.expanded.remove(section) {
                        if let Some(node) = ui[self.project_tree].find(&key) {
                            ui[self.project_tree].collapse(node);
                        }
                    } else {
                        self.tree.expanded.insert(section.to_owned());
                        self.tree
                            .expand_section(ui, &mut self.project_tree, section);
                    }
                } else if let Some(path) = key.strip_prefix("broken:") {
                    let project = self.open.as_ref().map(|open| open.project.as_ref());
                    let name = crate::display::changed_path_title(project, path);
                    let reason = project
                        .and_then(|project| project.broken_file(path))
                        .map(|file| file.reason())
                        .unwrap_or_else(|| "it can't be read".to_owned());
                    status::set_message(
                        ui,
                        self.status,
                        format!("{name}: {reason}. Fix it on disk and it reloads by itself."),
                    );
                } else if let Some(doc) = doc_key_for_node(&key) {
                    self.open_document(doc, ui);
                }
            }
            TreeMsg::ContextMenu(point) => self.tree_context_menu(ui, point),
            TreeMsg::ContextAction { action, node_key } => {
                self.tree_context_action(ui, action, &node_key);
            }
            TreeMsg::Selected(node) => {
                let _ = node;
            }
            TreeMsg::LabelEdit { node, text } => self.tree_label_edit(ui, node, text),
            TreeMsg::RenameGfxText(text) => {
                self.rename_gfx_text = text;
            }
            TreeMsg::RenameGfxResult(result) => {
                self.finish_rename_gfx(ui, result);
            }
            TreeMsg::KeyDelete => {
                if ui.has_focus(self.project_tree)
                    && let Some(node_key) = self.selected_tree_key(ui)
                {
                    self.tree_context_action(ui, TreeAction::Delete, &node_key);
                }
            }
            TreeMsg::KeyRename => {
                if ui.has_focus(self.project_tree)
                    && let Some(node_key) = self.selected_tree_key(ui)
                    && node_key.starts_with("gfx:")
                {
                    self.tree_context_action(ui, TreeAction::RenameGfx, &node_key);
                }
            }
            TreeMsg::KeyNew => {
                if ui.has_focus(self.project_tree)
                    && let Some(node_key) = self.selected_tree_key(ui)
                {
                    self.tree_context_action(ui, TreeAction::New, &node_key);
                }
            }
            TreeMsg::OpenManyResult(result) => self.finish_open_many(ui, result),
            TreeMsg::DeleteResult(result) => self.finish_delete_dialog(ui, result),
            TreeMsg::DeleteOpenHelp { file, line } => {
                if let Some(dialog) = self.delete_dialog.take() {
                    ui.close(dialog.form);
                }
                self.open_text_at(ui, &file, line);
            }
            TreeMsg::DeleteOpenSource {
                source,
                tile,
                state,
            } => {
                if let Some(dialog) = self.delete_dialog.take() {
                    ui.close(dialog.form);
                }
                match source {
                    eostudio_core::index::Source::Record { table, key } => {
                        self.open_record_ref(ui, &table, &key);
                    }
                    eostudio_core::index::Source::Attached {
                        owner_table,
                        owner_key,
                        ..
                    } => {
                        self.open_record_ref(ui, &owner_table, &owner_key);
                    }
                    eostudio_core::index::Source::Map { key, .. } => {
                        self.open_map_at_preview(ui, &key, tile);
                    }
                    eostudio_core::index::Source::Quest { key } => {
                        self.open_quest_at_preview(ui, &key, None, state.as_deref());
                    }
                }
            }
            TreeMsg::RenameKeyText(text) => self.rename_key_text(ui, text),
            TreeMsg::RenameKeyResult(result) => self.finish_rename_key_dialog(ui, result),
            TreeMsg::NewHelpText(text) => self.new_help_text(ui, text),
            TreeMsg::NewHelpResult(result) => self.finish_new_help_dialog(ui, result),
            TreeMsg::NewMapName(text) => {
                if let Some(dialog) = self.new_map_dialog.as_mut() {
                    dialog.name = text;
                    let width = dialog.width.clone();
                    let height = dialog.height.clone();
                    let _ = dialogs::update_new_map_dialog(ui, dialog, &width, &height);
                }
            }
            TreeMsg::NewMapWidth(text) => self.new_map_size_text(ui, Some(text), None),
            TreeMsg::NewMapHeight(text) => self.new_map_size_text(ui, None, Some(text)),
            TreeMsg::NewMapResult(result) => self.finish_new_map_dialog(ui, result),
            TreeMsg::NewQuestDialect(row) => {
                if let Some(dialog) = self.new_quest_dialog.as_mut() {
                    let dialect = if row == 0 {
                        eostudio_core::project::QuestDialect::Original
                    } else {
                        eostudio_core::project::QuestDialect::EoPlus
                    };
                    dialog.dialect = dialect;
                    let combo = dialog.dialect_combo;
                    ui[combo].set_selected(Some(row.min(1)));
                    dialogs::update_new_quest_dialog(ui, dialog);
                }
            }
            TreeMsg::NewQuestTitle(text) => {
                if let Some(dialog) = self.new_quest_dialog.as_mut() {
                    dialog.title = text;
                    dialogs::update_new_quest_dialog(ui, dialog);
                }
            }
            TreeMsg::NewQuestTemplate(row) => {
                if let Some(dialog) = self.new_quest_dialog.as_mut() {
                    dialog.template =
                        crate::quest_doc::new_quest::QuestStartingPoint::from_index(row);
                    dialog.npc = None;
                    dialog.npc_name.clear();
                    dialog.item = None;
                    dialog.item_name.clear();
                    let combo = dialog.template_combo;
                    ui[combo].set_selected(Some(dialog.template.index()));
                    dialogs::update_new_quest_dialog(ui, dialog);
                    ui.relayout(dialog.form);
                }
            }
            TreeMsg::NewQuestPick(field) => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let project = open.project.clone();
                let service = self.ref_ui.service();
                if let Some(dialog) = self.new_quest_dialog.as_mut() {
                    dialogs::open_new_quest_picker(ui, dialog, &project, service, field);
                }
            }
            TreeMsg::NewQuestPicked(row) => {
                if let Some(dialog) = self.new_quest_dialog.as_mut() {
                    dialogs::apply_new_quest_pick(ui, dialog, row);
                }
            }
            TreeMsg::NewQuestPickCancelled => {
                if let Some(dialog) = self.new_quest_dialog.as_mut() {
                    dialog.pick_field = None;
                    ui.close_pick_list(dialog.picker);
                }
            }
            TreeMsg::NewQuestAmount(text) => {
                if let Some(dialog) = self.new_quest_dialog.as_mut() {
                    dialog.amount = text;
                    dialogs::update_new_quest_dialog(ui, dialog);
                }
            }
            TreeMsg::NewQuestResult(result) => self.finish_new_quest_dialog(ui, result),
            TreeMsg::NewRecordTypeName(text) => {
                if let Some(dialog) = self.new_record_type_dialog.as_mut() {
                    dialog.set_name(ui, text);
                    dialog.set_error(ui, "");
                }
            }
            TreeMsg::NewRecordTypeSingular(text) => {
                if let Some(dialog) = self.new_record_type_dialog.as_mut() {
                    dialog.singular = text;
                    dialog.singular_touched = true;
                }
            }
            TreeMsg::NewRecordTypeIcon(row) => {
                if let Some(dialog) = self.new_record_type_dialog.as_mut()
                    && let Some(name) = dialog.icon_names.get(row).copied()
                {
                    dialog.icon_value = name.to_owned();
                }
            }
            TreeMsg::NewRecordTypeStart(row) => {
                if let Some(dialog) = self.new_record_type_dialog.as_mut() {
                    dialog.start_from = dialog.start_tables.get(row).cloned().flatten();
                }
            }
            TreeMsg::NewRecordTypeFile(text) => {
                if let Some(dialog) = self.new_record_type_dialog.as_mut() {
                    dialog.file = text;
                    dialog.file_touched = true;
                    dialog.set_error(ui, "");
                }
            }
            TreeMsg::NewRecordTypeBuild(index, on) => {
                if let Some(dialog) = self.new_record_type_dialog.as_mut()
                    && let Some(slot) = dialog.builds.get_mut(index)
                {
                    *slot = on;
                }
            }
            TreeMsg::NewRecordTypeNumbering(row) => {
                if let Some(dialog) = self.new_record_type_dialog.as_mut() {
                    dialog.numbering = if row == 0 {
                        crate::dialogs::record_type::Numbering::Positional
                    } else {
                        crate::dialogs::record_type::Numbering::Stored
                    };
                }
            }
            TreeMsg::NewRecordTypeResult(result) => {
                if result != ModalResult::Ok {
                    if let Some(dialog) = self.new_record_type_dialog.take() {
                        ui.close(dialog.form);
                    }
                    return;
                }
                let Some(data) =
                    self.new_record_type_dialog
                        .as_ref()
                        .and_then(|dialog| match dialog.data() {
                            Ok(data) => Some(data),
                            Err(error) => {
                                dialog.set_error(ui, &error);
                                status::set_message(ui, self.status, error);
                                None
                            }
                        })
                else {
                    return;
                };
                let built = {
                    let Some(open) = self.open.as_ref() else {
                        return;
                    };
                    crate::dialogs::record_type::build_record_type_schema(&open.project, &data)
                };
                let (schema, source) = match built {
                    Ok(built) => built,
                    Err(error) => {
                        if let Some(dialog) = self.new_record_type_dialog.as_ref() {
                            dialog.set_error(ui, &error);
                        }
                        status::set_message(ui, self.status, error);
                        return;
                    }
                };
                let table = data.table.clone();
                let command = {
                    let Some(open) = self.open.as_ref() else {
                        return;
                    };
                    match edit::create_schema_command(
                        &open.project,
                        &table,
                        schema,
                        source.into_bytes(),
                    ) {
                        Ok(command) => command,
                        Err(error) => {
                            if let Some(dialog) = self.new_record_type_dialog.as_ref() {
                                dialog.set_error(ui, &error);
                            }
                            status::set_message(ui, self.status, error);
                            return;
                        }
                    }
                };
                if let Some(dialog) = self.new_record_type_dialog.take() {
                    ui.close(dialog.form);
                }
                match self.execute_project_command(ui, command) {
                    Ok(notice) => {
                        let node_key = format!("schema:{table}");
                        self.tree.select_node(ui, &mut self.project_tree, &node_key);
                        self.open_document(DocKey::Schema(table.clone()), ui);
                        let message =
                            notice.unwrap_or_else(|| format!("Created record type {}", data.label));
                        status::set_message(ui, self.status, message.clone());
                        self.log_output(ui, message);
                    }
                    Err(error) => status::set_message(ui, self.status, error),
                }
            }
            TreeMsg::RemoveRecordTypeResult { table, result } => {
                if let Some(dialog) = self.remove_record_type_dialog.take() {
                    ui.close(dialog.form);
                }
                if result != ModalResult::Ok {
                    return;
                }
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let label = crate::display::table_title_in(Some(&project), &table);
                let command = match edit::delete_schema_command(&project, &table) {
                    Ok(command) => command,
                    Err(error) => {
                        status::set_message(ui, self.status, error);
                        return;
                    }
                };
                match self.execute_project_command(ui, command) {
                    Ok(notice) => {
                        let message =
                            notice.unwrap_or_else(|| format!("Removed record type {label}"));
                        status::set_message(ui, self.status, message.clone());
                        self.log_output(ui, message);
                    }
                    Err(error) => status::set_message(ui, self.status, error),
                }
            }
            TreeMsg::ThumbReady(ready) => {
                let key = ready.into_key();
                if self.tree.pending.remove(&key) {
                    let image = self
                        .tree
                        .service
                        .as_ref()
                        .and_then(|service| service.get(&key));
                    if let Some(image) = image {
                        self.tree
                            .apply_thumbnail(ui, self.project_tree, key.clone(), image);
                    }
                }
                self.search_thumb_ready(ui, &key);
            }
        }
    }

    fn tree_context_menu(&mut self, ui: &mut Ui<Msg>, point: Point) {
        let tree_handle = self.project_tree;
        let Some(rect) = ui.widget_rect(tree_handle) else {
            return;
        };
        let Some(origin) = ui.form_client_origin(self.form) else {
            return;
        };
        let rect = rect.translate(Point::new(-origin.x, -origin.y));
        if !rect.contains(point) {
            return;
        }
        let local = Point::new(point.x - rect.x, point.y - rect.y);
        let font = ui.font().cloned();
        let metrics = ui.theme_metrics();
        let Some(node) = ui[tree_handle].hit_test(local, font.as_ref(), &metrics) else {
            return;
        };
        let Some(node_key) = ui[tree_handle].key(node).map(str::to_owned) else {
            return;
        };
        if !ui[tree_handle].is_selected(node) {
            ui[tree_handle].set_selected(Some(node));
        }

        let action_item =
            |caption: &str, action: TreeAction, enabled: bool, shortcut: Option<Shortcut>| {
                let mut item = MenuItem::new(caption).enabled(enabled).on_click(Msg::Tree(
                    TreeMsg::ContextAction {
                        action,
                        node_key: node_key.clone(),
                    },
                ));
                if let Some(shortcut) = shortcut {
                    item = item.with_shortcut(shortcut);
                }
                item
            };

        if let Some(section) = node_key.strip_prefix("table:") {
            let can_new = self.open.as_ref().is_some_and(|open| {
                section == "interface"
                    || section == "maps"
                    || section == "quests"
                    || section == "help"
                    || open
                        .project
                        .schema(section)
                        .is_some_and(|schema| schema.attach_to.is_none())
            });
            let mut menu = Menu::new();
            if can_new {
                let caption = match section {
                    "interface" => "New &Screen\u{2026}".to_owned(),
                    "maps" => "&New Map\u{2026}".to_owned(),
                    "quests" => "&New Quest\u{2026}".to_owned(),
                    "help" => "&New Help Page\u{2026}".to_owned(),
                    other => format!(
                        "&New {}",
                        crate::display::table_singular_title_in(
                            self.open.as_ref().map(|open| open.project.as_ref()),
                            other,
                        )
                    ),
                };
                menu = menu
                    .item(action_item(
                        &caption,
                        TreeAction::New,
                        true,
                        Some(Shortcut::command('n')),
                    ))
                    .separator();
            }
            let can_bulk = self
                .open
                .as_ref()
                .is_some_and(|open| open.project.tables.contains_key(section));
            let menu = if can_bulk {
                let caption = format!(
                    "&Edit Multiple {}\u{2026}",
                    crate::display::table_title_in(
                        self.open.as_ref().map(|open| open.project.as_ref()),
                        section,
                    )
                );
                menu.item(action_item(&caption, TreeAction::BulkEdit, true, None))
                    .separator()
            } else {
                menu
            };
            let mut menu = menu;
            if section == "schemas" {
                menu = menu
                    .item(action_item(
                        "&New Record Type\u{2026}",
                        TreeAction::NewRecordType,
                        true,
                        None,
                    ))
                    .separator();
            }
            let menu = menu
                .item(action_item(
                    "&Expand All",
                    TreeAction::ExpandAll,
                    true,
                    None,
                ))
                .item(action_item(
                    "&Collapse All",
                    TreeAction::CollapseAll,
                    true,
                    None,
                ));
            ui.popup_menu(self.form, menu, point);
            return;
        }

        let project = self.open.as_ref().map(|open| open.project.as_ref());
        let is_record = node_key.starts_with("record:");
        let is_gfx = node_key.starts_with("gfx:");
        let target = NodeTarget::parse(&node_key);
        let is_entry = target.is_some();
        let is_openable = doc_key_for_node(&node_key).is_some();
        if !is_record && !is_openable && !is_entry {
            return;
        }
        let enter = Some(Shortcut::key(bevel::Key::Enter));
        let del = Some(Shortcut::key(bevel::Key::Delete));
        let ctrl_n = Some(Shortcut::command('n'));
        let mut menu = Menu::new();
        if is_openable {
            menu = menu.item(action_item("&Open", TreeAction::Open, true, enter));
        }
        if let Some(screen) = node_key.strip_prefix("gui-screen:") {
            menu = menu
                .item(action_item(
                    "Try &It",
                    TreeAction::TryIt,
                    true,
                    Some(Shortcut::key(bevel::Key::F(5))),
                ))
                .item(
                    MenuItem::new("Compare with Client &Default").on_click(Msg::Menu(
                        crate::msg::MenuMsg::OpenDocument(DocKey::GuiCompare {
                            screen: screen.to_owned(),
                        }),
                    )),
                );
            menu = menu.separator().item(action_item(
                "&Duplicate Screen",
                TreeAction::Duplicate,
                true,
                None,
            ));
            if project.is_some_and(|project| project.gui.screens.contains_key(screen)) {
                menu = menu
                    .item(action_item(
                        "&Rename Screen\u{2026}",
                        TreeAction::RenameKey,
                        true,
                        Some(Shortcut::key(bevel::Key::F(2))),
                    ))
                    .item(action_item(
                        "&Delete Screen\u{2026}",
                        TreeAction::Delete,
                        true,
                        Some(Shortcut::key(bevel::Key::Delete)),
                    ));
            }
        }
        if node_key.starts_with("schema:") {
            menu = menu.separator().item(action_item(
                "Remove Record &Type\u{2026}",
                TreeAction::RemoveRecordType,
                true,
                None,
            ));
        }
        if project.is_some_and(|project| {
            crate::git_diff_doc::history_path_for_node(project, &node_key).is_some()
        }) {
            menu = menu.item(action_item("Git &History", TreeAction::History, true, None));
        }
        if matches!(
            target,
            Some(NodeTarget::Record { .. }) | Some(NodeTarget::Map { .. })
        ) {
            menu = menu.item(action_item(
                "Compare &With\u{2026}",
                TreeAction::Compare,
                true,
                None,
            ));
        }
        if is_entry {
            menu = menu.separator();
            match &target {
                Some(NodeTarget::Record { table, .. }) => {
                    menu = menu
                        .item(action_item(
                            &format!(
                                "&New {}",
                                crate::display::table_singular_title_in(
                                    self.open.as_ref().map(|open| open.project.as_ref()),
                                    table,
                                )
                            ),
                            TreeAction::New,
                            true,
                            ctrl_n,
                        ))
                        .item(action_item("&Duplicate", TreeAction::Duplicate, true, None))
                        .item(action_item(
                            "Rename File &Key\u{2026}",
                            TreeAction::RenameKey,
                            true,
                            None,
                        ))
                        .item(action_item(
                            "&Delete\u{2026}",
                            TreeAction::Delete,
                            true,
                            del,
                        ));
                }
                Some(NodeTarget::Map { .. }) => {
                    menu = menu
                        .item(action_item(
                            "&New Map\u{2026}",
                            TreeAction::New,
                            true,
                            ctrl_n,
                        ))
                        .item(action_item("&Duplicate", TreeAction::Duplicate, true, None))
                        .item(action_item(
                            "Rename File &Key\u{2026}",
                            TreeAction::RenameKey,
                            true,
                            None,
                        ))
                        .item(action_item(
                            "&Delete\u{2026}",
                            TreeAction::Delete,
                            true,
                            del,
                        ));
                }
                Some(NodeTarget::Quest { .. }) => {
                    menu = menu
                        .item(action_item(
                            "&New Quest\u{2026}",
                            TreeAction::New,
                            true,
                            ctrl_n,
                        ))
                        .item(action_item("&Duplicate", TreeAction::Duplicate, true, None))
                        .item(action_item(
                            "Rename File &Key\u{2026}",
                            TreeAction::RenameKey,
                            true,
                            None,
                        ))
                        .item(action_item(
                            "&Delete\u{2026}",
                            TreeAction::Delete,
                            true,
                            del,
                        ));
                }
                Some(NodeTarget::HelpPage { .. }) => {
                    menu = menu
                        .item(action_item(
                            "&New Help Page\u{2026}",
                            TreeAction::New,
                            true,
                            ctrl_n,
                        ))
                        .item(action_item(
                            "Rename File &Key\u{2026}",
                            TreeAction::RenameKey,
                            true,
                            None,
                        ))
                        .item(action_item(
                            "&Delete\u{2026}",
                            TreeAction::Delete,
                            true,
                            del,
                        ));
                }
                None => {}
            }
        }
        if is_gfx {
            menu = menu.separator().item(action_item(
                "Rename &Library\u{2026}",
                TreeAction::RenameGfx,
                true,
                Some(Shortcut::key(bevel::Key::F(2))),
            ));
        }
        if let Some(NodeTarget::Quest { key }) = NodeTarget::parse(&node_key)
            && let Some(open) = self.open.as_ref()
            && let Some(source) = open.project.quests.get(&key)
        {
            let caption = match source.dialect {
                eostudio_core::project::QuestDialect::Original => "&Translate to EO+\u{2026}",
                eostudio_core::project::QuestDialect::EoPlus => "&Translate to Original\u{2026}",
            };
            menu =
                menu.separator()
                    .item(action_item(caption, TreeAction::TranslateQuest, true, None));
        }
        if copy_text_for_node(&node_key).is_some() {
            menu = menu
                .separator()
                .item(action_item("Copy &Key", TreeAction::CopyKey, true, None));
        }
        ui.popup_menu(self.form, menu, point);
    }

    fn tree_action_keys(&self, ui: &Ui<Msg>, node_key: &str) -> Vec<String> {
        let selected = self.selected_tree_keys(ui);
        if selected.iter().any(|key| key == node_key) {
            selected
        } else {
            vec![node_key.to_owned()]
        }
    }

    fn selected_tree_keys(&self, ui: &Ui<Msg>) -> Vec<String> {
        let tree = &ui[self.project_tree];
        tree.selected_rows()
            .into_iter()
            .filter_map(|node| tree.key(node).map(str::to_owned))
            .collect()
    }

    /// The selected Project tree record rows as record references, for bulk edit.
    #[allow(dead_code)] // used by r2-records to start bulk edit
    pub(crate) fn selected_tree_records(
        &self,
        ui: &Ui<Msg>,
    ) -> Vec<eostudio_core::edit::RecordRef> {
        self.selected_tree_keys(ui)
            .into_iter()
            .filter_map(|node_key| match NodeTarget::parse(&node_key)? {
                NodeTarget::Record { table, key } => {
                    Some(eostudio_core::edit::RecordRef::new(table, key))
                }
                _ => None,
            })
            .collect()
    }

    fn find_model_key_for_doc(&self, doc_key: &DocKey) -> Option<String> {
        fn find_in(rows: &[Row], doc_key: &DocKey) -> Option<String> {
            for row in rows {
                if doc_key_for_node(&row.node_key).as_ref() == Some(doc_key) {
                    return Some(row.node_key.clone());
                }
                if let Some(found) = find_in(&row.children, doc_key) {
                    return Some(found);
                }
            }
            None
        }
        for section in &self.tree.model.sections {
            if let Some(found) = find_in(&section.rows, doc_key) {
                return Some(found);
            }
        }
        find_in(&self.tree.model.extra_roots, doc_key)
    }

    /// Selects the Project tree row for `doc_key`, expanding its section.
    pub(crate) fn show_document_in_project_tree(
        &mut self,
        ui: &mut Ui<Msg>,
        doc_key: &DocKey,
    ) -> bool {
        let direct = match doc_key {
            DocKey::Record { table, key } => Some(format!("record:{table}:{}", key.as_str())),
            DocKey::Map(key) => Some(format!("map:{}", key.as_str())),
            DocKey::Quest(key) => Some(format!("quest:{}", key.as_str())),
            DocKey::Gfx(file) => Some(format!("gfx:{file}")),
            DocKey::GfxSheet { file, .. } | DocKey::GfxPaint { file, .. } => {
                Some(format!("gfx:{file}"))
            }
            DocKey::Schema(table) => Some(format!("schema:{table}")),
            DocKey::Formulas => Some("formulas".to_owned()),
            DocKey::ClientDrawing => Some("client-drawing".to_owned()),
            DocKey::Text(_) => None,
            DocKey::GitDiff { .. } | DocKey::GitHistory { .. } | DocKey::LossReport => None,
            DocKey::Compare { .. } => None,
            DocKey::GuiScreen(key) => Some(format!("gui-screen:{key}")),
            DocKey::GuiTheme => Some("gui-theme".to_owned()),
            DocKey::GuiMessages => Some("gui-messages".to_owned()),
            DocKey::GuiCompare { .. } => None,
            DocKey::GuiTryIt(screen) => Some(format!("gui-screen:{screen}")),
        };
        let node_key = direct.or_else(|| self.find_model_key_for_doc(doc_key));
        let Some(node_key) = node_key else {
            status::set_message(ui, self.status, "This document is not in the Project tree");
            return false;
        };
        self.tree.select_node(ui, &mut self.project_tree, &node_key);
        ui.focus(self.project_tree);
        self.tree_focused.store(true, Ordering::Relaxed);
        true
    }

    pub(crate) fn show_active_in_project_tree(&mut self, ui: &mut Ui<Msg>) {
        let Some(key) = self.active_document_key(ui) else {
            status::set_message(ui, self.status, "No active document");
            return;
        };
        let _ = self.show_document_in_project_tree(ui, &key);
    }

    fn tree_context_action(&mut self, ui: &mut Ui<Msg>, action: TreeAction, node_key: &str) {
        let keys = self.tree_action_keys(ui, node_key);
        match action {
            TreeAction::Open => {
                let docs: Vec<DocKey> = keys
                    .iter()
                    .filter_map(|key| doc_key_for_node(key))
                    .collect();
                if docs.len() > 10 {
                    let count = docs.len();
                    self.tree.pending_open_many = Some(docs);
                    show_open_many_dialog(ui, self.form, count);
                    return;
                }
                for doc in docs {
                    self.open_document(doc, ui);
                }
            }
            TreeAction::BulkEdit => {
                if let Some(table) = node_key.strip_prefix("table:") {
                    self.open_bulk_edit_dialog(ui, table);
                }
            }
            TreeAction::ExpandAll | TreeAction::CollapseAll => {
                let expand = matches!(action, TreeAction::ExpandAll);
                let section = node_key.strip_prefix("table:").map(str::to_owned);
                if !self.tree.filter.is_empty() {
                    self.tree.filter.clear();
                    ui[self.tree.filter_edit].set_text("");
                    if let Some(section) = &section {
                        if expand {
                            self.tree.expanded.insert(section.clone());
                        } else {
                            self.tree.expanded.remove(section);
                        }
                    }
                    self.tree.refresh_tree(ui, &mut self.project_tree);
                    return;
                }
                if let Some(section) = section {
                    if expand {
                        self.tree.expanded.insert(section.clone());
                        self.tree
                            .expand_section(ui, &mut self.project_tree, &section);
                    } else {
                        self.tree.expanded.remove(&section);
                        if let Some(node) = ui[self.project_tree].find(node_key) {
                            ui[self.project_tree].collapse(node);
                        }
                    }
                }
            }
            TreeAction::Compare => self.handle_compare_message(
                ui,
                crate::msg::CompareMsg::PickFromTree(node_key.to_owned()),
            ),
            TreeAction::CopyKey => {
                let copied: Vec<&str> = keys
                    .iter()
                    .filter_map(|key| copy_text_for_node(key))
                    .collect();
                if !copied.is_empty() {
                    ui.set_clipboard_text(copied.join("\n"));
                    let message = if copied.len() == 1 {
                        "Copied file key".to_owned()
                    } else {
                        format!("Copied {} file keys", copied.len())
                    };
                    status::set_message(ui, self.status, message);
                }
            }
            TreeAction::History => {
                crate::shell::git_panel::open_history_for_node(self, ui, node_key);
            }
            TreeAction::New => {
                if node_key == "table:interface" || node_key.starts_with("gui-") {
                    let source = self.bitmaps.clone();
                    crate::gui_doc::create::open_new_screen(self, ui, source.as_ref());
                } else if node_key == "table:schemas" {
                    self.show_new_record_type_dialog(ui);
                } else {
                    self.tree_new(ui, node_key)
                }
            }
            TreeAction::NewRecordType => self.show_new_record_type_dialog(ui),
            TreeAction::RemoveRecordType => {
                if let Some(table) = node_key.strip_prefix("schema:") {
                    self.show_remove_record_type_dialog(ui, table);
                }
            }
            TreeAction::Duplicate => {
                if let Some(screen) = node_key.strip_prefix("gui-screen:") {
                    crate::gui_doc::create::duplicate_screen(self, ui, screen);
                } else {
                    self.tree_duplicate_keys(ui, &keys);
                }
            }
            TreeAction::Delete => {
                if let Some(screen) = node_key.strip_prefix("gui-screen:") {
                    crate::gui_doc::create::request_delete_screen(self, ui, screen);
                } else {
                    self.tree_delete_request(ui, &keys);
                }
            }
            TreeAction::RenameKey => {
                if let Some(screen) = node_key.strip_prefix("gui-screen:") {
                    crate::gui_doc::create::open_rename_screen(self, ui, screen);
                } else {
                    self.tree_rename_request(ui, node_key);
                }
            }
            TreeAction::RenameGfx => {
                if let Some(file) = node_key.strip_prefix("gfx:") {
                    self.show_rename_gfx_dialog(ui, file);
                }
            }
            TreeAction::TranslateQuest => {
                if let Some(NodeTarget::Quest { key }) = NodeTarget::parse(node_key) {
                    crate::quest_doc::open_translation_report(self, ui, &key);
                }
            }
            TreeAction::TryIt => {
                if let Some(screen) = node_key.strip_prefix("gui-screen:") {
                    self.open_document(DocKey::GuiTryIt(screen.to_owned()), ui);
                }
            }
        }
    }

    fn tree_label_edit(&mut self, ui: &mut Ui<Msg>, node: NodeId, text: String) {
        let Some(node_key) = self.tree.key_of(ui, self.project_tree, node) else {
            return;
        };
        let Some(target) = NodeTarget::parse(&node_key) else {
            self.tree.refresh_tree(ui, &mut self.project_tree);
            return;
        };
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let old_label = match &target {
            NodeTarget::Record { table, key } => crate::display::record_name(&project, table, key),
            NodeTarget::Map { key } => crate::display::map_name(&project, key),
            NodeTarget::Quest { key } => crate::display::quest_name(&project, key),
            NodeTarget::HelpPage { file } => {
                crate::display::help_page_title(crate::help_doc::help_stem(file).unwrap_or(file))
            }
        };
        let mut new_node_key: Option<String> = None;
        let mut new_label = text.trim().to_owned();
        let built: Result<Option<Command>, String> = (|| match &target {
            NodeTarget::Record { table, key } => {
                let schema = project
                    .schema(table)
                    .ok_or_else(|| "The table schema is missing.".to_owned())?;
                let field = schema
                    .fields
                    .iter()
                    .find(|field| field.role(&Role::Name))
                    .ok_or_else(|| "This record has no display name field.".to_owned())?;
                let path = FieldPath::new(&field.name);
                let record_target = eostudio_core::edit::RecordRef::new(table.clone(), key.clone());
                let old = edit::value_at(&project, &record_target, &path)
                    .map_err(|error| error.to_string())?;
                let new = Value::Str(text.trim().to_owned());
                if old == new {
                    return Ok(None);
                }
                Ok(Some(Command::SetValue {
                    target: record_target,
                    path,
                    old,
                    new,
                }))
            }
            NodeTarget::Map { key } => {
                let schema = project
                    .map_schema()
                    .ok_or_else(|| "The map schema is missing.".to_owned())?;
                let field = eostudio_core::map_model::header_field(schema, &Role::Name)
                    .ok_or_else(|| "This map has no display name field.".to_owned())?;
                let path = FieldPath::new(&field.name);
                let old = edit::map_header_value_at(&project, key, &path)
                    .map_err(|error| error.to_string())?;
                let new = Value::Str(text.trim().to_owned());
                if old == new {
                    return Ok(None);
                }
                Ok(Some(Command::SetMapHeader {
                    map: key.clone(),
                    path,
                    old,
                    new,
                }))
            }
            NodeTarget::Quest { key } => {
                if new_label.is_empty() {
                    Err("Enter a name.".to_owned())
                } else {
                    edit::set_quest_meta_command(
                        &project,
                        key,
                        Some(QuestMeta {
                            title: new_label.clone(),
                        }),
                    )
                    .map(Some)
                    .map_err(|error| error.to_string())
                }
            }
            NodeTarget::HelpPage { file } => {
                if new_label.is_empty() {
                    Err("Enter a name.".to_owned())
                } else {
                    match crate::help_doc::rename_help_page_command(&project, file, &new_label) {
                        Ok((command, new_file)) => {
                            new_node_key = Some(format!("help:{new_file}"));
                            new_label = crate::display::help_page_title(
                                crate::help_doc::help_stem(&new_file).unwrap_or(&new_file),
                            );
                            Ok(Some(command))
                        }
                        Err(error) => Err(error),
                    }
                }
            }
        })();
        let command = match built {
            Ok(Some(command)) => command,
            Ok(None) => {
                self.tree.refresh_tree(ui, &mut self.project_tree);
                return;
            }
            Err(error) => {
                status::set_message(ui, self.status, format!("Rename failed: {error}"));
                self.tree.refresh_tree(ui, &mut self.project_tree);
                return;
            }
        };
        match self.execute_project_command(ui, command) {
            Ok(notice) => {
                if let Some(node_key) = new_node_key {
                    self.tree.select_node(ui, &mut self.project_tree, &node_key);
                }
                let message =
                    notice.unwrap_or_else(|| format!("Renamed {old_label} to {new_label}"));
                status::set_message(ui, self.status, message.clone());
                self.log_output(ui, message);
            }
            Err(error) => {
                status::set_message(ui, self.status, error);
                self.tree.refresh_tree(ui, &mut self.project_tree);
            }
        }
    }

    fn selected_tree_key(&self, ui: &Ui<Msg>) -> Option<String> {
        let tree = &ui[self.project_tree];
        tree.selected()
            .and_then(|node| tree.key(node).map(str::to_owned))
    }

    fn tree_new(&mut self, ui: &mut Ui<Msg>, node_key: &str) {
        if let Some(section) = node_key.strip_prefix("table:") {
            if section == "interface" {
                let source = self.bitmaps.clone();
                crate::gui_doc::create::open_new_screen(self, ui, source.as_ref());
                return;
            }
            if section == "maps" {
                self.show_new_map_dialog(ui);
            } else if section == "quests" {
                self.show_new_quest_dialog(ui);
            } else if section == "help" {
                self.show_new_help_dialog(ui);
            } else {
                self.tree_new_record(ui, section);
            }
            return;
        }
        match NodeTarget::parse(node_key) {
            Some(NodeTarget::Record { table, .. }) => self.tree_new_record(ui, &table),
            Some(NodeTarget::Map { .. }) => self.show_new_map_dialog(ui),
            Some(NodeTarget::Quest { .. }) => self.show_new_quest_dialog(ui),
            Some(NodeTarget::HelpPage { .. }) => self.show_new_help_dialog(ui),
            None => {}
        }
    }

    fn tree_new_record(&mut self, ui: &mut Ui<Msg>, table: &str) {
        let Some(command) = self
            .open
            .as_ref()
            .and_then(|open| edit::create_record_command(&open.project, table).ok())
        else {
            status::set_message(
                ui,
                self.status,
                format!("Cannot create a record in {table}"),
            );
            return;
        };
        let key = match &command {
            Command::CreateRecord { key, .. } => key.clone(),
            _ => return,
        };
        match self.execute_project_command(ui, command) {
            Ok(notice) => {
                let node_key = format!("record:{table}:{key}");
                self.tree.select_node(ui, &mut self.project_tree, &node_key);
                self.open_document(
                    DocKey::Record {
                        table: table.to_owned(),
                        key: key.clone(),
                    },
                    ui,
                );
                let label = self
                    .open
                    .as_ref()
                    .map(|open| crate::display::record_name(&open.project, table, &key))
                    .unwrap_or_else(|| eostudio_core::keys::plain_record_name(table, &key));
                let message = notice.unwrap_or_else(|| format!("Created {label}"));
                status::set_message(ui, self.status, message.clone());
                self.log_output(ui, message);
            }
            Err(error) => status::set_message(ui, self.status, error),
        }
    }

    fn finish_open_many(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(docs) = self.tree.pending_open_many.take() else {
            return;
        };
        if result == ModalResult::Yes {
            for doc in docs {
                self.open_document(doc, ui);
            }
        }
    }

    fn tree_duplicate_keys(&mut self, ui: &mut Ui<Msg>, keys: &[String]) {
        if keys.len() == 1 {
            let Some(target) = NodeTarget::parse(&keys[0]) else {
                return;
            };
            let command = {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                match &target {
                    NodeTarget::Record { table, key } => {
                        edit::duplicate_record_command(&open.project, table, key)
                    }
                    NodeTarget::Map { key } => edit::duplicate_map_command(&open.project, key),
                    NodeTarget::Quest { key } => edit::duplicate_quest_command(&open.project, key),
                    NodeTarget::HelpPage { .. } => return,
                }
            };
            let command = match command {
                Ok(command) => command,
                Err(error) => {
                    status::set_message(ui, self.status, format!("Duplicate failed: {error}"));
                    return;
                }
            };
            let copy_key = match &command {
                Command::CreateRecord { key, .. }
                | Command::DuplicateMap { key, .. }
                | Command::DuplicateQuest { key, .. } => key.clone(),
                _ => return,
            };
            match self.execute_project_command(ui, command) {
                Ok(notice) => {
                    self.finish_duplicate(ui, notice, vec![(target, copy_key)]);
                }
                Err(error) => status::set_message(ui, self.status, error),
            }
            return;
        }

        let Some(project) = self.open.as_ref().map(|open| open.project.as_ref().clone()) else {
            return;
        };
        let mut working = project;
        let mut refs = RefIndex::build(&working);
        let mut commands: Vec<Command> = Vec::new();
        let mut created: Vec<(NodeTarget, Key)> = Vec::new();
        for node_key in keys {
            let Some(target) = NodeTarget::parse(node_key) else {
                continue;
            };
            let command = match &target {
                NodeTarget::Record { table, key } => {
                    edit::duplicate_record_command(&working, table, key)
                }
                NodeTarget::Map { key } => edit::duplicate_map_command(&working, key),
                NodeTarget::Quest { key } => edit::duplicate_quest_command(&working, key),
                NodeTarget::HelpPage { .. } => continue,
            };
            let command = match command {
                Ok(command) => command,
                Err(error) => {
                    status::set_message(ui, self.status, format!("Duplicate failed: {error}"));
                    return;
                }
            };
            let copy_key = match &command {
                Command::CreateRecord { key, .. }
                | Command::DuplicateMap { key, .. }
                | Command::DuplicateQuest { key, .. } => key.clone(),
                _ => continue,
            };
            if let Err(error) = command.validate(&working) {
                status::set_message(ui, self.status, format!("Duplicate failed: {error}"));
                return;
            }
            if let Err(error) = command.apply(&mut working, &mut refs) {
                status::set_message(ui, self.status, format!("Duplicate failed: {error}"));
                return;
            }
            commands.push(command);
            created.push((target, copy_key));
        }
        if commands.is_empty() {
            return;
        }
        let command = Command::Composite(commands);
        match self.execute_project_command(ui, command) {
            Ok(notice) => self.finish_duplicate(ui, notice, created),
            Err(error) => status::set_message(ui, self.status, error),
        }
    }

    fn finish_duplicate(
        &mut self,
        ui: &mut Ui<Msg>,
        notice: Option<String>,
        created: Vec<(NodeTarget, Key)>,
    ) {
        if created.is_empty() {
            return;
        }
        let count = created.len();
        let (first_target, first_key) = created[0].clone();
        match &first_target {
            NodeTarget::Map { .. } => {
                self.open_map_at(ui, &first_key, None);
            }
            NodeTarget::Quest { .. } => {
                self.open_quest_at(ui, &first_key, None, None);
            }
            NodeTarget::Record { table, .. } => {
                self.open_document(
                    DocKey::Record {
                        table: table.clone(),
                        key: first_key.clone(),
                    },
                    ui,
                );
            }
            NodeTarget::HelpPage { file } => {
                self.open_text_at(ui, file, 0);
            }
        }
        let mut new_node_keys = Vec::with_capacity(created.len());
        for (target, copy_key) in &created {
            let node_key = match target {
                NodeTarget::Record { table, .. } => format!("record:{table}:{copy_key}"),
                NodeTarget::Map { .. } => format!("map:{copy_key}"),
                NodeTarget::Quest { .. } => format!("quest:{copy_key}"),
                NodeTarget::HelpPage { .. } => continue,
            };
            if let Some(section) = section_for_node_key(&node_key) {
                self.tree.expanded.insert(section.to_owned());
            }
            new_node_keys.push(node_key);
        }
        self.tree.refresh_tree(ui, &mut self.project_tree);
        let nodes: Vec<NodeId> = new_node_keys
            .iter()
            .filter_map(|key| ui[self.project_tree].find(key))
            .collect();
        if !nodes.is_empty() {
            ui[self.project_tree].set_selected_rows(nodes);
        }
        let message = if count == 1 {
            let (target, copy_key) = &created[0];
            let label = self
                .open
                .as_ref()
                .map(|open| match target {
                    NodeTarget::Record { table, .. } => {
                        crate::display::record_name(&open.project, table, copy_key)
                    }
                    NodeTarget::Map { .. } => crate::display::map_name(&open.project, copy_key),
                    NodeTarget::Quest { .. } => crate::display::quest_name(&open.project, copy_key),
                    NodeTarget::HelpPage { .. } => copy_key.as_str().to_owned(),
                })
                .unwrap_or_else(|| eostudio_core::keys::plain_record_name("records", copy_key));
            let target_label = match target {
                NodeTarget::Record { .. } => "Duplicated as",
                NodeTarget::Map { .. } => "Duplicated map as",
                NodeTarget::Quest { .. } => "Duplicated quest as",
                NodeTarget::HelpPage { .. } => "Duplicated as",
            };
            format!("{target_label} {label}")
        } else {
            format!("Duplicated {count} selected items")
        };
        let message = notice.unwrap_or(message);
        status::set_message(ui, self.status, message.clone());
        self.log_output(ui, message);
    }

    fn tree_delete_request(&mut self, ui: &mut Ui<Msg>, keys: &[String]) {
        let targets: Vec<DeleteTarget> = keys
            .iter()
            .filter_map(|key| NodeTarget::parse(key))
            .map(|target| target.delete_target())
            .collect();
        if targets.is_empty() {
            return;
        }
        let dialog = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            dialogs::show_delete_dialog(
                ui,
                self.form,
                &open.project,
                &open.refs,
                targets,
                self.ref_ui.service(),
            )
        };
        self.delete_dialog = Some(dialog);
    }

    fn finish_delete_dialog(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(dialog) = self.delete_dialog.take() else {
            return;
        };
        if result != ModalResult::Ok {
            return;
        }
        let mut commands = Vec::new();
        let mut labels = Vec::new();
        {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            for target in &dialog.targets {
                let command = match target {
                    DeleteTarget::Record { table, key } => {
                        edit::delete_record_command(&open.project, table, key)
                    }
                    DeleteTarget::Map { key } => edit::delete_map_command(&open.project, key),
                    DeleteTarget::Quest { key } => edit::delete_quest_command(&open.project, key),
                    DeleteTarget::HelpPage { file } => {
                        crate::help_doc::delete_help_page_command(&open.project, file).map_err(
                            |error| edit::EditError::InvalidValue {
                                path: file.clone(),
                                reason: error,
                            },
                        )
                    }
                };
                let command = match command {
                    Ok(command) => command,
                    Err(error) => {
                        status::set_message(ui, self.status, format!("Delete failed: {error}"));
                        return;
                    }
                };
                labels.push(match target {
                    DeleteTarget::Record { table, key } => {
                        crate::display::record_name(&open.project, table, key)
                    }
                    DeleteTarget::Map { key } => crate::display::map_name(&open.project, key),
                    DeleteTarget::Quest { key } => crate::display::quest_name(&open.project, key),
                    DeleteTarget::HelpPage { file } => format!(
                        "help page {}",
                        humanize_stem(crate::help_doc::help_stem(file).unwrap_or(file))
                    ),
                });
                commands.push(command);
            }
        }
        if commands.is_empty() {
            return;
        }
        let count = commands.len();
        let command = if count == 1 {
            commands.pop().expect("one command")
        } else {
            Command::Composite(commands)
        };
        match self.execute_project_command(ui, command) {
            Ok(notice) => {
                let message = notice.unwrap_or_else(|| {
                    if count == 1 {
                        format!(
                            "Deleted {}",
                            labels.first().map(String::as_str).unwrap_or("item")
                        )
                    } else {
                        format!("Deleted {count} selected items")
                    }
                });
                status::set_message(ui, self.status, message.clone());
                self.log_output(ui, message);
            }
            Err(error) => status::set_message(ui, self.status, error),
        }
    }

    fn tree_rename_request(&mut self, ui: &mut Ui<Msg>, node_key: &str) {
        let Some(target) = NodeTarget::parse(node_key) else {
            return;
        };
        let rename_target = target.rename_target();
        let dialog = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            dialogs::show_rename_key_dialog(ui, self.form, &open.project, &open.refs, rename_target)
        };
        self.rename_key_dialog = Some(dialog);
    }

    fn rename_key_text(&mut self, ui: &mut Ui<Msg>, text: String) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(dialog) = self.rename_key_dialog.as_mut() else {
            return;
        };
        dialog.text = text.clone();
        let _ = dialogs::update_rename_key_dialog(ui, dialog, &open.project, &text);
    }

    fn finish_rename_key_dialog(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(dialog) = self.rename_key_dialog.take() else {
            return;
        };
        if result != ModalResult::Ok {
            return;
        }
        let built = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            match &dialog.target {
                RenameTarget::Record { table, key } => {
                    edit::validate_rename_key_text(&open.project, table, key, &dialog.text)
                        .map_err(|error| error.to_string())
                        .and_then(|new_key| {
                            if new_key == *key {
                                return Ok(None);
                            }
                            edit::rename_key_command(&open.project, table, key, &new_key)
                                .map(|command| {
                                    let node = format!("record:{table}:{new_key}");
                                    Some((command, new_key.to_string(), node))
                                })
                                .map_err(|error| error.to_string())
                        })
                }
                RenameTarget::Map { key } => {
                    edit::validate_rename_map_key_text(&open.project, key, &dialog.text)
                        .map_err(|error| error.to_string())
                        .and_then(|new_key| {
                            if new_key == *key {
                                return Ok(None);
                            }
                            edit::rename_map_key_command(&open.project, key, &new_key)
                                .map(|command| {
                                    let node = format!("map:{new_key}");
                                    Some((command, new_key.to_string(), node))
                                })
                                .map_err(|error| error.to_string())
                        })
                }
                RenameTarget::Quest { key } => {
                    edit::validate_rename_quest_key_text(&open.project, key, &dialog.text)
                        .map_err(|error| error.to_string())
                        .and_then(|new_key| {
                            if new_key == *key {
                                return Ok(None);
                            }
                            edit::rename_quest_key_command(&open.project, key, &new_key)
                                .map(|command| {
                                    let node = format!("quest:{new_key}");
                                    Some((command, new_key.to_string(), node))
                                })
                                .map_err(|error| error.to_string())
                        })
                }
                RenameTarget::HelpPage { file } => {
                    let old_stem = crate::help_doc::help_stem(file).unwrap_or(file).to_owned();
                    crate::help_doc::validate_help_page_name(
                        &open.project,
                        Some(file),
                        &dialog.text,
                    )
                    .and_then(|new_name| {
                        if new_name == old_stem {
                            return Ok(None);
                        }
                        crate::help_doc::rename_help_page_command(&open.project, file, &new_name)
                            .map(|(command, new_file)| {
                                let node = format!("help:{new_file}");
                                Some((command, new_name, node))
                            })
                    })
                }
            }
        };
        let Some((command, new_key, node_key)) = (match built {
            Ok(value) => value,
            Err(error) => {
                status::set_message(ui, self.status, format!("Rename failed: {error}"));
                return;
            }
        }) else {
            return;
        };
        match self.execute_project_command(ui, command) {
            Ok(notice) => {
                self.tree.select_node(ui, &mut self.project_tree, &node_key);
                let new_label = self
                    .open
                    .as_ref()
                    .map(|open| match &dialog.target {
                        RenameTarget::Record { table, .. } => Key::new(new_key.clone())
                            .map(|key| crate::display::record_name(&open.project, table, &key))
                            .unwrap_or_else(|_| new_key.clone()),
                        RenameTarget::Map { .. } => Key::new(new_key.clone())
                            .map(|key| crate::display::map_name(&open.project, &key))
                            .unwrap_or_else(|_| new_key.clone()),
                        RenameTarget::Quest { .. } => Key::new(new_key.clone())
                            .map(|key| crate::display::quest_name(&open.project, &key))
                            .unwrap_or_else(|_| new_key.clone()),
                        RenameTarget::HelpPage { .. } => crate::display::help_page_title(&new_key),
                    })
                    .unwrap_or_else(|| new_key.clone());
                let message = notice.unwrap_or_else(|| format!("Renamed to {new_label}"));
                status::set_message(ui, self.status, message.clone());
                self.log_output(ui, message);
            }
            Err(error) => status::set_message(ui, self.status, error),
        }
    }

    fn show_new_quest_dialog(&mut self, ui: &mut Ui<Msg>) {
        let dialog = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            dialogs::show_new_quest_dialog(ui, self.form, &open.project, self.ref_ui.service())
        };
        self.new_quest_dialog = Some(dialog);
    }

    fn finish_new_quest_dialog(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(dialog) = self.new_quest_dialog.take() else {
            return;
        };
        if result != ModalResult::Ok {
            return;
        }
        let built = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            match dialogs::build_new_quest_source(&dialog) {
                Ok(text) => {
                    let key = edit::unique_quest_key(&open.project, dialog.title.trim());
                    Ok(Command::CreateQuest {
                        key,
                        source: eostudio_core::project::QuestSource {
                            dialect: dialog.dialect,
                            text,
                        },
                        reserved_id: None,
                    })
                }
                Err(error) => Err(error),
            }
        };
        let command = match built {
            Ok(command) => command,
            Err(error) => {
                status::set_message(ui, self.status, format!("Create quest failed: {error}"));
                return;
            }
        };
        let key = match &command {
            Command::CreateQuest { key, .. } => key.clone(),
            _ => return,
        };
        match self.execute_project_command(ui, command) {
            Ok(notice) => {
                let node_key = format!("quest:{key}");
                self.tree.select_node(ui, &mut self.project_tree, &node_key);
                self.open_quest_at(ui, &key, None, None);
                let label = self
                    .open
                    .as_ref()
                    .map(|open| crate::display::quest_name(&open.project, &key))
                    .unwrap_or_else(|| eostudio_core::keys::plain_record_name("quests", &key));
                let message = notice.unwrap_or_else(|| format!("Created quest {label}"));
                status::set_message(ui, self.status, message.clone());
                self.log_output(ui, message);
            }
            Err(error) => status::set_message(ui, self.status, error),
        }
    }

    fn show_new_map_dialog(&mut self, ui: &mut Ui<Msg>) {
        let dialog = dialogs::show_new_map_dialog(ui, self.form);
        self.new_map_dialog = Some(dialog);
    }

    fn show_new_record_type_dialog(&mut self, ui: &mut Ui<Msg>) {
        if self.new_record_type_dialog.is_some() {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let dialog =
            dialogs::record_type::show_new_record_type_dialog(ui, self.form, &open.project);
        self.new_record_type_dialog = Some(dialog);
    }

    fn show_remove_record_type_dialog(&mut self, ui: &mut Ui<Msg>, table: &str) {
        if self.remove_record_type_dialog.is_some() {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        if let Some(dialog) = dialogs::record_type::show_remove_record_type_dialog(
            ui,
            self.form,
            &open.project,
            table,
        ) {
            self.remove_record_type_dialog = Some(dialog);
        }
    }

    fn show_new_help_dialog(&mut self, ui: &mut Ui<Msg>) {
        let dialog = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            dialogs::show_new_help_dialog(ui, self.form, &open.project)
        };
        self.new_help_dialog = Some(dialog);
    }

    fn new_help_text(&mut self, ui: &mut Ui<Msg>, text: String) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(dialog) = self.new_help_dialog.as_mut() else {
            return;
        };
        dialog.text = text.clone();
        dialog.touched = true;
        let _ = dialogs::update_new_help_dialog(ui, dialog, &open.project, &text);
    }

    fn finish_new_help_dialog(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(dialog) = self.new_help_dialog.take() else {
            return;
        };
        if result != ModalResult::Ok {
            return;
        }
        let built = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            crate::help_doc::new_help_page_command(&open.project, &dialog.text)
        };
        let (command, file) = match built {
            Ok(built) => built,
            Err(error) => {
                status::set_message(ui, self.status, format!("New help page failed: {error}"));
                return;
            }
        };
        match self.execute_project_command(ui, command) {
            Ok(notice) => {
                let node_key = format!("help:{file}");
                self.tree.select_node(ui, &mut self.project_tree, &node_key);
                self.open_document(DocKey::Text(file.clone()), ui);
                let stem = crate::help_doc::help_stem(&file).unwrap_or(&file);
                let message =
                    notice.unwrap_or_else(|| format!("Created help page {}", humanize_stem(stem)));
                status::set_message(ui, self.status, message.clone());
                self.log_output(ui, message);
            }
            Err(error) => status::set_message(ui, self.status, error),
        }
    }

    fn new_map_size_text(
        &mut self,
        ui: &mut Ui<Msg>,
        width: Option<String>,
        height: Option<String>,
    ) {
        if let Some(width) = width
            && let Some(dialog) = self.new_map_dialog.as_mut()
        {
            dialog.width = width;
        }
        if let Some(height) = height
            && let Some(dialog) = self.new_map_dialog.as_mut()
        {
            dialog.height = height;
        }
        if let Some(dialog) = self.new_map_dialog.as_ref() {
            let _ = dialogs::update_new_map_dialog(ui, dialog, &dialog.width, &dialog.height);
        }
    }

    fn finish_new_map_dialog(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(dialog) = self.new_map_dialog.take() else {
            return;
        };
        if result != ModalResult::Ok {
            return;
        }
        let parsed = dialogs::update_new_map_dialog(ui, &dialog, &dialog.width, &dialog.height);
        let (width, height) = match parsed {
            Ok(size) => size,
            Err(error) => {
                status::set_message(ui, self.status, error);
                return;
            }
        };
        let command = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            edit::create_named_map_command(&open.project, &dialog.name, width, height)
        };
        let command = match command {
            Ok(command) => command,
            Err(error) => {
                status::set_message(ui, self.status, format!("Create map failed: {error}"));
                return;
            }
        };
        let key = match &command {
            Command::CreateMap { key, .. } => key.clone(),
            _ => return,
        };
        match self.execute_project_command(ui, command) {
            Ok(notice) => {
                let node_key = format!("map:{key}");
                self.tree.select_node(ui, &mut self.project_tree, &node_key);
                self.open_map_at(ui, &key, None);
                let label = self
                    .open
                    .as_ref()
                    .map(|open| crate::display::map_name(&open.project, &key))
                    .unwrap_or_else(|| eostudio_core::keys::plain_map_name(&key));
                let message = notice.unwrap_or_else(|| format!("Created map {label}"));
                status::set_message(ui, self.status, message.clone());
                self.log_output(ui, message);
            }
            Err(error) => status::set_message(ui, self.status, error),
        }
    }

    fn show_rename_gfx_dialog(&mut self, ui: &mut Ui<Msg>, file: &str) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(number) = gfx_lib::library_number(file) else {
            status::set_message(ui, self.status, "This graphics file has no library number");
            return;
        };
        let current = open.project.gfx_display_name(file);
        self.rename_gfx_number = Some(number);
        self.rename_gfx_text = current.clone();
        let mut form = ui
            .form()
            .caption(format!("Rename {current}"))
            .client_size(420, 132)
            .border(BorderStyle::Dialog)
            .modal(self.form)
            .centered()
            .on_result(|result| Msg::Tree(TreeMsg::RenameGfxResult(result)));
        form.add(
            Label::new("Library Name:")
                .show_accel_char(false)
                .bounds(12, 12, 160, 14),
        );
        let edit = form.add(
            Edit::new(current)
                .bounds(12, 30, 396, 21)
                .on_change(|text| Msg::Tree(TreeMsg::RenameGfxText(text))),
        );
        form.ui().focus(edit);
        form.add(
            Button::new("&OK")
                .default(true)
                .modal_result(ModalResult::Ok)
                .bounds(248, 97, 75, 23),
        );
        form.add(
            Button::new("Cancel")
                .cancel(true)
                .modal_result(ModalResult::Cancel)
                .bounds(332, 97, 75, 23),
        );
    }

    fn finish_rename_gfx(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(number) = self.rename_gfx_number.take() else {
            return;
        };
        if result != ModalResult::Ok {
            return;
        }
        let new_name = self.rename_gfx_text.trim().to_owned();
        let old = self
            .open
            .as_ref()
            .and_then(|open| open.project.manifest.gfx_name_override(number))
            .map(str::to_owned);
        let new = (!new_name.is_empty()).then_some(new_name.as_str());
        if new == old.as_deref() {
            return;
        }
        let command = Command::SetGfxName {
            number,
            old,
            new: new.map(str::to_owned),
        };
        match self.execute_project_command(ui, command) {
            Ok(notice) => {
                let file = format!("gfx{number:03}");
                let title = self
                    .open
                    .as_ref()
                    .map(|open| open.project.gfx_display_name(&file))
                    .unwrap_or_else(|| file.clone());
                let message = notice.unwrap_or_else(|| format!("Renamed library to {title}"));
                status::set_message(ui, self.status, message.clone());
                self.log_output(ui, message);
            }
            Err(error) => status::set_message(ui, self.status, error),
        }
    }
}

fn show_open_many_dialog(ui: &mut Ui<Msg>, owner: FormId, count: usize) {
    let width = 380;
    let height = 135;
    let mut form = ui
        .form()
        .caption("Open Documents")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Tree(TreeMsg::OpenManyResult(result)));
    form.add(
        Label::new(format!("Open {count} documents?"))
            .show_accel_char(false)
            .bounds(14, 16, width - 28, 18),
    );
    form.add(
        Label::new("This will open a tab for each selected item.")
            .show_accel_char(false)
            .bounds(14, 38, width - 28, 18),
    );
    form.add(
        Button::new("&Open All")
            .default(true)
            .modal_result(ModalResult::Yes)
            .bounds(width - 14 - 88 - 8 - 75, height - 35, 75, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 14 - 88, height - 35, 88, 23),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_use_thousands_separators() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1000), "1,000");
        assert_eq!(format_count(1026), "1,026");
        assert_eq!(format_count(1234567), "1,234,567");
    }

    #[test]
    fn doc_keys_round_trip_node_keys() {
        assert_eq!(
            doc_key_for_node("record:items:wooden_sword"),
            Some(DocKey::Record {
                table: "items".to_owned(),
                key: Key::new("wooden_sword").unwrap(),
            })
        );
        assert_eq!(
            doc_key_for_node("map:aeven"),
            Some(DocKey::Map(Key::new("aeven").unwrap()))
        );
        assert_eq!(
            doc_key_for_node("quest:quest_0001"),
            Some(DocKey::Quest(Key::new("quest_0001").unwrap()))
        );
        assert_eq!(
            doc_key_for_node("gfx:gfx023"),
            Some(DocKey::Gfx("gfx023".to_owned()))
        );
        assert_eq!(doc_key_for_node("table:items"), None);
        assert_eq!(
            doc_key_for_node("string:strings/dat001.toml"),
            Some(DocKey::Text("strings/dat001.toml".to_owned()))
        );
        assert_eq!(
            doc_key_for_node("help:help/index.txt"),
            Some(DocKey::Text("help/index.txt".to_owned()))
        );
        assert_eq!(doc_key_for_node("clientfile:client/config/setup.ini"), None);
        assert_eq!(doc_key_for_node("formulas"), Some(DocKey::Formulas));
        assert_eq!(
            doc_key_for_node("client-drawing"),
            Some(DocKey::ClientDrawing)
        );
        assert_eq!(section_for_node_key("client-drawing"), Some("graphics"));
    }

    #[test]
    fn copy_text_extracts_keys() {
        assert_eq!(
            copy_text_for_node("record:items:wooden_sword"),
            Some("wooden_sword")
        );
        assert_eq!(copy_text_for_node("map:aeven"), Some("aeven"));
        assert_eq!(copy_text_for_node("quest:quest_0001"), Some("quest_0001"));
        assert_eq!(copy_text_for_node("gfx:gfx023"), Some("gfx023"));
        assert_eq!(
            copy_text_for_node("string:strings/dat001.toml"),
            Some("strings/dat001.toml")
        );
    }
}
