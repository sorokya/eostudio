//! Smart graphic picker (M4.5 F4).
//!
//! Every schema field with a `graphic:<file>` or `doll_graphic` role gets a
//! "..." button that opens a searchable grid of that library's sheets or
//! graphics. Entries are previewed the way the record will use them (items as
//! their inventory icon, NPCs as their standing frame, spells as their icon or
//! effect frame, equipment doll graphics on a default character), and the
//! chosen value goes through the normal per-document edits and undo stack.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevel::{
    Anchors, BorderStyle, Button, CheckBox, DroppedFile, Edit, FileDialogResult,
    FolderDialogResult, FormId, Handle, Image, ImageList, Label, LinkLabel, ListItem, ListView,
    ListViewStyle, Menu, MenuItem, ModalResult, ScrollBox, Shortcut, Tooltip, Ui,
};
use eostudio::thumbs::{ThumbKey, ThumbService};
use eostudio_core::client_tables::ClientGroup;
use eostudio_core::edit::{self, FieldPath, GfxSnapshot};
use eostudio_core::gfx_lib::{self, GfxEntry};
use eostudio_core::gfx_usage::MapUsageCache;
use eostudio_core::keys::Key;
use eostudio_core::project::{NativeFs, Project};
use eostudio_core::record::Value;
use eostudio_core::schema::{GraphicLayerDef, Role};
use eostudio_egf::bitmap::{Rgba8Image, encode_dib};
use eostudio_egf::png::encode_png;

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::dialogs::{
    self, GfxDialog, GfxExportFormat, GfxFilePick, GfxFilePurpose, GfxFolderPick,
    GfxSheetFolderPurpose,
};
use crate::documents::DocKey;
use crate::gfx_doc::{self, GfxUsage};
use crate::gfx_preview;
use crate::msg::{GfxAddSource, GfxMsg, GfxResourceAction, Msg};
use crate::shell::status;

pub const PICKER_WIDTH: i32 = 560;
pub const PICKER_HEIGHT: i32 = 560;
const PICKER_MARGIN: i32 = 12;
const PICKER_FILTER_TOP: i32 = 36;
const PICKER_USED_GAP: i32 = 8;
const PICKER_USED_LABEL_HEIGHT: i32 = 14;
const PICKER_USED_LABEL_GAP: i32 = 4;
/// Fixed Used-by list height: about four 20 px link rows, scrolling beyond.
const PICKER_USED_HEIGHT: i32 = 88;
const PICKER_BUTTON_GAP: i32 = 10;
const PICKER_BUTTON_WIDTH: i32 = 80;
const PICKER_BUTTON_HEIGHT: i32 = 23;
const PICKER_BUTTON_SPACING: i32 = 8;
const PICKER_BOTTOM_MARGIN: i32 = 12;

#[derive(Debug, Clone)]
struct PickerEntry {
    value: u32,
    file: String,
    resources: Vec<u32>,
    /// Overrides the previewed resource (gold piles show the ground picture).
    preview: Option<u32>,
    /// Second gendered paperdoll library for non-armor equipment (female),
    /// drawn side by side with the male sprite in the grid thumbnail.
    pair: Option<(String, Vec<u32>)>,
    usage: Vec<GfxUsage>,
}

/// Shared state for the picker list's lazy `tooltip_for`: each row's full-size
/// graphic and the records using it, with decoded tooltip images cached.
#[derive(Debug)]
struct PickerTooltipModel {
    entries: Vec<PickerEntry>,
    visible: Vec<usize>,
    names: HashMap<String, String>,
    source: Option<AppBitmapSource>,
    images: HashMap<(String, u32), Option<Image>>,
    layer: Option<GraphicLayerDef>,
}

impl PickerTooltipModel {
    fn tooltip(&mut self, row: usize) -> Option<Tooltip> {
        let entry_index = *self.visible.get(row)?;
        let entry = self.entries.get(entry_index)?.clone();
        let name = self
            .names
            .get(&entry.file)
            .map(String::as_str)
            .unwrap_or(entry.file.as_str());
        let name = match &entry.pair {
            Some((other, _)) => {
                let other = self
                    .names
                    .get(other)
                    .map(String::as_str)
                    .unwrap_or(other.as_str());
                format!("{name} / {other}")
            }
            None => name.to_owned(),
        };
        let used = gfx_doc::usage_summary(&entry.usage);
        let mut tooltip = Tooltip::new(format!("{name} #{}\nUsed by: {used}", entry.value));
        if let Some(source) = self.source.as_ref() {
            let key = (entry.file.clone(), entry.value);
            let image = if let Some(cached) = self.images.get(&key) {
                cached.clone()
            } else {
                let gfx_entry = GfxEntry {
                    id: entry.value,
                    resources: entry
                        .preview
                        .map(|resource| vec![resource])
                        .unwrap_or_else(|| entry.resources.clone()),
                };
                let image = gfx_preview::entry_full_image_with_layer(
                    source,
                    &entry.file,
                    &gfx_entry,
                    self.layer.as_ref(),
                );
                self.images.insert(key, image.clone());
                image
            };
            if let Some(image) = image {
                tooltip = tooltip.with_image(image);
            }
        }
        Some(tooltip)
    }
}

/// Client Drawing table field receiving the picker's chosen value.
#[derive(Debug, Clone)]
pub struct ClientTablesPicker {
    pub group: ClientGroup,
    pub key: String,
    pub field: String,
}

/// One open picker dialog.
pub struct GfxPicker {
    pub form: FormId,
    pub list: Handle<ListView<Msg>>,
    #[allow(dead_code)]
    pub filter_edit: Handle<Edit<Msg>>,
    #[allow(dead_code)] // exposed to app tests
    pub unused_only_check: Handle<CheckBox<Msg>>,
    #[allow(dead_code)] // asserted by layout tests
    pub ok_button: Handle<Button<Msg>>,
    #[allow(dead_code)] // asserted by layout tests
    pub cancel_button: Handle<Button<Msg>>,
    pub used_label: Handle<Label>,
    pub used_scroll: Handle<ScrollBox>,
    pub usage_links: Vec<Handle<LinkLabel<Msg>>>,
    pub(crate) used_link_icons: Vec<(Handle<LinkLabel<Msg>>, ThumbKey)>,
    used_for: Option<usize>,
    pub doc: DocKey,
    pub path: FieldPath,
    schema_layer_icon: Option<String>,
    client_tables: Option<ClientTablesPicker>,
    value_offset: i64,
    entries: Vec<PickerEntry>,
    visible: Vec<usize>,
    selected: Option<usize>,
    hovered: Option<usize>,
    images: ImageList,
    image_indices: HashMap<usize, usize>,
    tooltip_model: Arc<Mutex<PickerTooltipModel>>,
    pub(crate) filter: String,
    pub(crate) unused_only: bool,
}

impl std::fmt::Debug for GfxPicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GfxPicker")
            .field("form", &self.form)
            .field("doc", &self.doc)
            .field("path", &self.path)
            .field("entries", &self.entries.len())
            .finish()
    }
}

impl GfxPicker {
    /// Test/inspection view of the picker rows: `(value, primary file, paired file)`.
    #[cfg(test)]
    pub(crate) fn entry_files(&self) -> Vec<(u32, String, Option<String>)> {
        self.entries
            .iter()
            .map(|entry| {
                (
                    entry.value,
                    entry.file.clone(),
                    entry.pair.as_ref().map(|(file, _)| file.clone()),
                )
            })
            .collect()
    }

    /// Test/inspection view of the labels and tooltips of the grid items.
    #[cfg(test)]
    pub(crate) fn image_indices(&self) -> &HashMap<usize, usize> {
        &self.image_indices
    }

    /// Grid thumbnail for one entry value (tests).
    #[cfg(test)]
    pub(crate) fn thumbnail_image(&self, value: u32) -> Option<Image> {
        let index = self.entries.iter().position(|entry| entry.value == value)?;
        let slot = *self.image_indices.get(&index)?;
        self.images.get(slot).cloned()
    }

    fn entry_matches(&self, index: usize, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let entry = &self.entries[index];
        entry.value.to_string().contains(query)
            || format!("#{}", entry.value).contains(query)
            || entry.usage.iter().any(|usage| {
                usage.name.to_lowercase().contains(query)
                    || usage.key.as_str().to_lowercase().contains(query)
                    || usage.table.to_lowercase().contains(query)
            })
    }

    fn rebuild_rows(&mut self, ui: &mut Ui<Msg>, project: &Project, thumbs: Option<&ThumbService>) {
        let query = self.filter.trim().to_lowercase();
        let unused_only = self.unused_only;
        self.visible = (0..self.entries.len())
            .filter(|index| {
                (!unused_only || self.entries[*index].usage.is_empty())
                    && self.entry_matches(*index, &query)
            })
            .collect();
        if self
            .selected
            .is_some_and(|index| !self.visible.contains(&index))
        {
            self.selected = None;
        }
        if self
            .hovered
            .is_some_and(|index| !self.visible.contains(&index))
        {
            self.hovered = None;
        }
        if let Ok(mut model) = self.tooltip_model.lock() {
            model.visible = self.visible.clone();
        }
        let items: Vec<ListItem> = self
            .visible
            .iter()
            .map(|&index| {
                let entry = &self.entries[index];
                let mut caption = format!("#{}", entry.value);
                if !entry.usage.is_empty() {
                    caption.push_str(&format!(" \u{00b7} {}", entry.usage.len()));
                }
                let caption = gfx_doc::large_icon_caption(ui, &caption, gfx_doc::GFX_CELL_WIDTH);
                match self.image_indices.get(&index) {
                    Some(image) => ListItem::new(caption).image(*image),
                    None => ListItem::new(caption),
                }
            })
            .collect();
        ui[self.list].set_items(items);
        if let Some(selected) = self.selected
            && let Some(row) = self.visible.iter().position(|index| *index == selected)
        {
            ui[self.list].set_selected(Some(row));
        } else {
            ui[self.list].set_selected(None);
        }
        self.sync_used_links(ui, project, thumbs);
    }

    fn sync_used_links(
        &mut self,
        ui: &mut Ui<Msg>,
        project: &Project,
        thumbs: Option<&ThumbService>,
    ) {
        let target = self.hovered.or(self.selected);
        if self.used_for == target {
            return;
        }
        for link in self.usage_links.drain(..) {
            ui.remove(link);
        }
        self.used_link_icons.clear();
        match target.and_then(|index| self.entries.get(index)) {
            Some(entry) if !entry.usage.is_empty() => {
                ui[self.used_label].set_caption("Used by:");
                ui[self.used_scroll].set_visible(true);
                let widgets = gfx_doc::populate_usage_links(
                    ui,
                    self.used_scroll,
                    project,
                    &entry.usage,
                    thumbs,
                );
                self.usage_links = widgets.links;
                self.used_link_icons = widgets.icons;
            }
            Some(_) => {
                ui[self.used_label].set_caption("Used by: (not used by any record)");
                ui[self.used_scroll].set_visible(false);
            }
            None => {
                ui[self.used_label].set_caption("Used by: (no entry selected)");
                ui[self.used_scroll].set_visible(false);
            }
        }
        self.used_for = target;
    }

    fn selected_value(&self) -> Option<u32> {
        self.selected
            .and_then(|index| self.entries.get(index))
            .map(|entry| entry.value)
    }
}

/// Fixed-dialog frame overhead (border and caption) around the form client.
fn dialog_chrome(ui: &Ui<Msg>) -> (i32, i32) {
    let metrics = ui.theme_metrics();
    let border = metrics.fixed_border_width.max(0);
    let caption = if metrics.fixed_caption_height > 0 {
        metrics.fixed_caption_height
    } else {
        metrics.caption_height
    };
    // Classic fixed dialogs also draw the one-pixel client separator.
    (2 * border, 2 * border + caption + 1)
}

/// Builds and opens the picker for one graphic role field.
#[allow(clippy::too_many_arguments)]
pub fn open_picker(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    source: Option<&AppBitmapSource>,
    thumbs: Option<&ThumbService>,
    map_usage: &mut MapUsageCache,
    doc: DocKey,
    path: FieldPath,
    target: &eostudio_core::edit::RecordRef,
    role: Role,
) -> Option<GfxPicker> {
    let current_value = edit::value_at(project, target, &path)
        .ok()
        .and_then(|value| match value {
            Value::Int(raw) => u32::try_from(raw).ok(),
            _ => None,
        });
    let mut entries: Vec<PickerEntry> = Vec::new();
    let library_files: Vec<String>;
    match role {
        Role::Graphic(Some(file)) => {
            let ids = project.gfx_ids(&file);
            let usage_map = gfx_doc::usage_map(project, &file, map_usage);
            for entry in gfx_lib::group_entries(&file, &ids) {
                entries.push(PickerEntry {
                    value: entry.id,
                    file: file.clone(),
                    resources: entry.resources,
                    preview: None,
                    pair: None,
                    usage: usage_map.get(&entry.id).cloned().unwrap_or_default(),
                });
            }
            library_files = vec![file];
        }
        Role::DollGraphic => {
            let record = project.tables.get(&target.table)?.get(&target.key)?;
            let kind = project.item_paperdoll(record)?;
            let male_only = project.item_gender_field(record).is_some();
            let files: Vec<String> = if male_only {
                let male = project.item_gender(record).unwrap_or(false);
                gfx_lib::paperdoll_file(kind, male)
                    .map(|file| vec![file.to_owned()])
                    .unwrap_or_default()
            } else {
                [true, false]
                    .into_iter()
                    .filter_map(|male| gfx_lib::paperdoll_file(kind, male).map(str::to_owned))
                    .collect()
            };
            library_files = files.clone();
            if male_only {
                let file = files.first()?;
                let ids = project.gfx_ids(file);
                let usage_map = gfx_doc::usage_map(project, file, map_usage);
                for entry in gfx_lib::group_entries(file, &ids) {
                    entries.push(PickerEntry {
                        value: entry.id,
                        file: file.clone(),
                        resources: entry.resources,
                        preview: None,
                        pair: None,
                        usage: usage_map.get(&entry.id).cloned().unwrap_or_default(),
                    });
                }
            } else {
                let mut seen = std::collections::BTreeMap::<u32, PickerEntry>::new();
                for (gender_index, file) in files.iter().enumerate() {
                    let ids = project.gfx_ids(file);
                    let usage_map = gfx_doc::usage_map(project, file, map_usage);
                    for entry in gfx_lib::group_entries(file, &ids) {
                        let usage = usage_map.get(&entry.id).cloned().unwrap_or_default();
                        if gender_index == 0 {
                            seen.insert(
                                entry.id,
                                PickerEntry {
                                    value: entry.id,
                                    file: file.clone(),
                                    resources: entry.resources,
                                    preview: None,
                                    pair: None,
                                    usage,
                                },
                            );
                            continue;
                        }
                        match seen.get_mut(&entry.id) {
                            Some(existing) if existing.file == *file => {
                                for usage in usage {
                                    if !existing.usage.contains(&usage) {
                                        existing.usage.push(usage);
                                    }
                                }
                            }
                            Some(existing) => {
                                existing.pair = Some((file.clone(), entry.resources));
                                for usage in usage {
                                    if !existing.usage.contains(&usage) {
                                        existing.usage.push(usage);
                                    }
                                }
                            }
                            None => {
                                seen.insert(
                                    entry.id,
                                    PickerEntry {
                                        value: entry.id,
                                        file: file.clone(),
                                        resources: entry.resources,
                                        preview: None,
                                        pair: None,
                                        usage,
                                    },
                                );
                            }
                        }
                    }
                }
                entries.extend(seen.into_values());
            }
        }
        _ => return None,
    }
    entries.sort_by_key(|entry| entry.value);
    if entries.is_empty() {
        return None;
    }
    build_picker_dialog(
        ui,
        owner,
        project,
        source,
        thumbs,
        doc,
        path,
        entries,
        library_files,
        current_value,
        None,
        None,
        None,
        0,
    )
}

/// Opens the graphic picker for one map picture layer's palette icon.
#[allow(clippy::too_many_arguments)]
pub fn open_schema_layer_icon_picker(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    source: Option<&AppBitmapSource>,
    thumbs: Option<&ThumbService>,
    map_usage: &mut MapUsageCache,
    doc: DocKey,
    layer_key: &str,
) -> Option<GfxPicker> {
    let schema = project.map_schema()?;
    let layer = schema
        .map
        .as_ref()?
        .graphic_layers
        .iter()
        .find(|layer| layer.key == layer_key)?
        .clone();
    let file = layer.gfx.clone();
    let ids = project.gfx_ids(&file);
    let usage_map = gfx_doc::usage_map(project, &file, map_usage);
    let entries: Vec<PickerEntry> = gfx_lib::group_entries(&file, &ids)
        .into_iter()
        .map(|entry| PickerEntry {
            value: entry.id,
            file: file.clone(),
            resources: entry.resources,
            preview: None,
            pair: None,
            usage: usage_map.get(&entry.id).cloned().unwrap_or_default(),
        })
        .collect();
    if entries.is_empty() {
        return None;
    }
    let current_value = layer.icon.as_deref().and_then(|icon| {
        let (icon_file, value) = icon.rsplit_once(':')?;
        (icon_file == file)
            .then(|| value.parse::<u32>().ok())
            .flatten()
    });
    let title = format!("Choose {} Palette Icon", project.gfx_display_name(&file));
    let mut picker = build_picker_dialog(
        ui,
        owner,
        project,
        source,
        thumbs,
        doc,
        FieldPath::new("icon"),
        entries,
        vec![file],
        current_value,
        Some(title),
        Some(layer),
        None,
        0,
    )?;
    picker.schema_layer_icon = Some(layer_key.to_owned());
    Some(picker)
}

/// Opens the shared graphic picker for a Client Drawing table's graphic-number field.
///
/// `ground` shows a `gfx023` item's ground picture instead of its inventory icon;
/// `value_offset` converts the library entry number to the stored table value
/// (gold piles store the zero-based graphic, one less than the gfx023 entry id).
#[allow(clippy::too_many_arguments)]
pub fn open_client_tables_picker(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    source: Option<&AppBitmapSource>,
    thumbs: Option<&ThumbService>,
    map_usage: &mut MapUsageCache,
    doc: DocKey,
    group: ClientGroup,
    key: &str,
    field: &str,
    gfx_file: &str,
    ground: bool,
    value_offset: i64,
) -> Option<GfxPicker> {
    let stored = project
        .client_tables
        .field_value(group, key, field)
        .and_then(|value| value.as_i64())?;
    let entry_value = stored.checked_sub(value_offset)?;
    let current_value = u32::try_from(entry_value).ok();
    let ids = project.gfx_ids(gfx_file);
    let usage_map = gfx_doc::usage_map(project, gfx_file, map_usage);
    let entries: Vec<PickerEntry> = gfx_lib::group_entries(gfx_file, &ids)
        .into_iter()
        .map(|entry| {
            let preview = ground
                .then(|| eostudio_core::gfx_ids::item_ground_graphic(i64::from(entry.id)))
                .flatten();
            PickerEntry {
                value: entry.id,
                file: gfx_file.to_owned(),
                resources: entry.resources,
                preview,
                pair: None,
                usage: usage_map.get(&entry.id).cloned().unwrap_or_default(),
            }
        })
        .collect();
    if entries.is_empty() {
        return None;
    }
    build_picker_dialog(
        ui,
        owner,
        project,
        source,
        thumbs,
        doc,
        FieldPath::new(format!("{key}.{field}")),
        entries,
        vec![gfx_file.to_owned()],
        current_value,
        None,
        None,
        Some(ClientTablesPicker {
            group,
            key: key.to_owned(),
            field: field.to_owned(),
        }),
        value_offset,
    )
}

/// Opens the smart picker for a map header graphic number (for example the
/// ground layer's fill tile), listing the layer's tile palette with stored
/// graphic values instead of raw resource ids.
#[allow(clippy::too_many_arguments)]
pub fn open_map_header_picker(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    source: Option<&AppBitmapSource>,
    thumbs: Option<&ThumbService>,
    map_usage: &mut MapUsageCache,
    doc: DocKey,
    path: FieldPath,
    field: &crate::map_edit::properties::GraphicHeaderField,
) -> Option<GfxPicker> {
    let DocKey::Map(map_key) = &doc else {
        return None;
    };
    let current_value = edit::map_header_value_at(project, map_key, &path)
        .ok()
        .and_then(|value| match value {
            Value::Int(raw) => u32::try_from(raw).ok(),
            _ => None,
        });
    let schema = project.map_schema()?;
    let layer = field.layer_key.as_deref().and_then(|key| {
        schema
            .map
            .as_ref()?
            .graphic_layers
            .iter()
            .find(|layer| layer.key == key)
    });
    let file = field.file.clone();
    let usage_map = gfx_doc::usage_map(project, &file, map_usage);
    let mut entries: Vec<PickerEntry> = Vec::new();
    if let Some(layer) = layer {
        let ids = project.gfx_ids(&file);
        let groups = gfx_lib::group_entries(&file, &ids);
        for graphic in crate::map_edit::palette::graphic_palette_graphics(project, layer) {
            let Some(resource) = i64::from(graphic)
                .checked_add(i64::from(layer.resource_offset))
                .and_then(|resource| u32::try_from(resource).ok())
            else {
                continue;
            };
            let Some(entry) = groups.iter().find(|entry| {
                entry.resources.contains(&resource)
                    || entry.primary_resource(&file) == Some(resource)
            }) else {
                continue;
            };
            entries.push(PickerEntry {
                value: u32::try_from(graphic).unwrap_or(0),
                file: file.clone(),
                resources: entry.resources.clone(),
                preview: None,
                pair: None,
                usage: usage_map.get(&resource).cloned().unwrap_or_default(),
            });
        }
    } else {
        let ids = project.gfx_ids(&file);
        for entry in gfx_lib::group_entries(&file, &ids) {
            entries.push(PickerEntry {
                value: entry.id,
                file: file.clone(),
                resources: entry.resources,
                preview: None,
                pair: None,
                usage: usage_map.get(&entry.id).cloned().unwrap_or_default(),
            });
        }
    }
    entries.sort_by_key(|entry| entry.value);
    if entries.is_empty() {
        return None;
    }
    let title = if field.layer_key.is_some() {
        format!("Choose {} Tile", field.layer_label)
    } else {
        format!("Choose {}", project.gfx_display_name(&file))
    };
    build_picker_dialog(
        ui,
        owner,
        project,
        source,
        thumbs,
        doc,
        path,
        entries,
        vec![file],
        current_value,
        Some(title),
        layer.cloned(),
        None,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_picker_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    source: Option<&AppBitmapSource>,
    thumbs: Option<&ThumbService>,
    doc: DocKey,
    path: FieldPath,
    entries: Vec<PickerEntry>,
    library_files: Vec<String>,
    current_value: Option<u32>,
    title: Option<String>,
    layer: Option<GraphicLayerDef>,
    client_tables: Option<ClientTablesPicker>,
    value_offset: i64,
) -> Option<GfxPicker> {
    let title = match title {
        Some(title) => title,
        None => match library_files.as_slice() {
            [file] => format!("Choose {}", project.gfx_display_name(file)),
            [first, ..] => {
                let name = project.gfx_display_name(first);
                let label = name
                    .strip_prefix("Male ")
                    .or_else(|| name.strip_prefix("Female "))
                    .unwrap_or(&name)
                    .to_owned();
                format!("Choose {label} Graphic")
            }
            [] => "Choose Graphic".to_owned(),
        },
    };
    let names: HashMap<String, String> = library_files
        .iter()
        .map(|file| (file.clone(), project.gfx_display_name(file)))
        .collect();
    let tooltip_model = Arc::new(Mutex::new(PickerTooltipModel {
        entries: entries.clone(),
        visible: Vec::new(),
        names,
        source: source.cloned(),
        images: HashMap::new(),
        layer: layer.clone(),
    }));
    let initial_selected =
        current_value.and_then(|value| entries.iter().position(|entry| entry.value == value));
    // Fit inside the owner window on smaller desktops; the grid is the
    // flexible area between the filter row and the fixed Used-by/buttons.
    let (chrome_width, chrome_height) = dialog_chrome(ui);
    let owner_rect = ui.form_rect(owner);
    let available_width = owner_rect.map_or(PICKER_WIDTH, |rect| rect.width - 16);
    let available_height = owner_rect.map_or(PICKER_HEIGHT, |rect| rect.height - 16);
    let picker_width = PICKER_WIDTH.min(available_width).max(360);
    let picker_height = PICKER_HEIGHT.min(available_height).max(260);
    let client_width = picker_width - chrome_width;
    let client_height = picker_height - chrome_height;
    let grid_width = client_width - 2 * PICKER_MARGIN;
    let buttons_y = client_height - PICKER_BOTTOM_MARGIN - PICKER_BUTTON_HEIGHT;
    let cancel_x = client_width - PICKER_MARGIN - PICKER_BUTTON_WIDTH;
    let ok_x = cancel_x - PICKER_BUTTON_SPACING - PICKER_BUTTON_WIDTH;
    let used_scroll_y = buttons_y - PICKER_BUTTON_GAP - PICKER_USED_HEIGHT;
    let used_label_y = used_scroll_y - PICKER_USED_LABEL_GAP - PICKER_USED_LABEL_HEIGHT;
    let grid_height = (used_label_y - PICKER_USED_GAP - PICKER_FILTER_TOP).max(40);
    let mut form = ui
        .form()
        .caption(title)
        .client_size(client_width, client_height)
        .border(BorderStyle::Dialog)
        .modal(owner);
    form = match owner_rect {
        Some(rect) => form.position(
            (rect.x + (rect.width - picker_width) / 2).max(0),
            (rect.y + (rect.height - picker_height) / 2).max(0),
        ),
        None => form.centered(),
    };
    let mut form = form.on_result(|result| Msg::Gfx(GfxMsg::PickerResult(result)));
    let form_id = form.id();
    let filter_width = (client_width - 12 - PICKER_MARGIN - 118).clamp(120, 360);
    let filter_edit = form.add(
        Edit::new("")
            .with_placeholder("Filter\u{2026}")
            .with_hint("Filter by id or by a record using it")
            .bounds(12, 8, filter_width, 21)
            .anchors(Anchors::LEFT | Anchors::TOP)
            .on_change(|text| Msg::Gfx(GfxMsg::PickerFilter(text))),
    );
    let unused_only_check = form.add(
        CheckBox::new("&Unused only")
            .with_accessible_name("Unused only")
            .with_hint("Show only graphics no record uses.")
            .bounds(12 + filter_width + 8, 10, 108, 17)
            .anchors(Anchors::LEFT | Anchors::TOP)
            .on_change(|checked| Msg::Gfx(GfxMsg::PickerUnusedOnly(checked))),
    );
    let list = form.add(
        ListView::new()
            .with_style(ListViewStyle::LargeIcon)
            .large_cell_size(gfx_doc::GFX_CELL_WIDTH, gfx_doc::GFX_CELL_HEIGHT)
            .show_header(false)
            .hide_selection(false)
            .with_images(ImageList::new(
                gfx_doc::GFX_THUMB_SIZE,
                gfx_doc::GFX_THUMB_SIZE,
            ))
            .bounds(PICKER_MARGIN, PICKER_FILTER_TOP, grid_width, grid_height)
            .anchors(Anchors::ALL)
            .on_change(|row| match row {
                Some(row) => Msg::Gfx(GfxMsg::PickerSelect(row)),
                None => Msg::Gfx(GfxMsg::PickerSelect(usize::MAX)),
            })
            .on_hover(|row| Msg::Gfx(GfxMsg::PickerHover(row)))
            .tooltip_for({
                let model = tooltip_model.clone();
                move |row| {
                    let mut model = model
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    model.tooltip(row)
                }
            })
            .on_activate(|row| Msg::Gfx(GfxMsg::PickerActivate(row))),
    );
    // Typing goes to the filter first, as in a searchable picker.
    form.ui().focus(filter_edit);
    let used_label = form.add(
        Label::new("Used by:")
            .show_accel_char(false)
            .bounds(
                PICKER_MARGIN,
                used_label_y,
                grid_width,
                PICKER_USED_LABEL_HEIGHT,
            )
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::BOTTOM),
    );
    let used_scroll = form.add(
        ScrollBox::new()
            .bounds(PICKER_MARGIN, used_scroll_y, grid_width, PICKER_USED_HEIGHT)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::BOTTOM),
    );
    let ok_button = form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(ok_x, buttons_y, PICKER_BUTTON_WIDTH, PICKER_BUTTON_HEIGHT)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    let cancel_button = form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(
                cancel_x,
                buttons_y,
                PICKER_BUTTON_WIDTH,
                PICKER_BUTTON_HEIGHT,
            )
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    let mut images = ImageList::new(gfx_doc::GFX_THUMB_SIZE, gfx_doc::GFX_THUMB_SIZE);
    let mut image_indices = HashMap::new();
    if let Some(source) = source {
        for (index, entry) in entries.iter().enumerate() {
            let gfx_entry = GfxEntry {
                id: entry.value,
                resources: entry
                    .preview
                    .map(|resource| vec![resource])
                    .unwrap_or_else(|| entry.resources.clone()),
            };
            let image = match &entry.pair {
                Some((other_file, other_resources)) => {
                    let other = GfxEntry {
                        id: entry.value,
                        resources: other_resources.clone(),
                    };
                    match (
                        gfx_preview::entry_thumbnail_with_layer(
                            project,
                            source,
                            &entry.file,
                            &gfx_entry,
                            layer.as_ref(),
                        ),
                        gfx_preview::entry_thumbnail_with_layer(
                            project,
                            source,
                            other_file,
                            &other,
                            layer.as_ref(),
                        ),
                    ) {
                        (Some(male), Some(female)) => Some(overlay_side_by_side(
                            &male,
                            &female,
                            gfx_doc::GFX_THUMB_SIZE,
                        )),
                        (Some(single), None) | (None, Some(single)) => Some(single),
                        (None, None) => None,
                    }
                }
                None => gfx_preview::entry_thumbnail_with_layer(
                    project,
                    source,
                    &entry.file,
                    &gfx_entry,
                    layer.as_ref(),
                ),
            };
            if let Some(image) = image {
                let image_index = images.push(image);
                image_indices.insert(index, image_index);
            }
        }
    }
    let mut picker_for_list = GfxPicker {
        form: form_id,
        list,
        filter_edit,
        unused_only_check,
        ok_button,
        cancel_button,
        used_label,
        used_scroll,
        usage_links: Vec::new(),
        used_link_icons: Vec::new(),
        used_for: None,
        doc,
        path,
        schema_layer_icon: None,
        client_tables,
        value_offset,
        entries,
        visible: Vec::new(),
        selected: initial_selected,
        hovered: None,
        images,
        image_indices,
        tooltip_model,
        filter: String::new(),
        unused_only: false,
    };
    ui[picker_for_list.list].set_images(picker_for_list.images.clone());
    picker_for_list.rebuild_rows(ui, project, thumbs);
    if let Some(selected) = picker_for_list.selected
        && let Some(row) = picker_for_list
            .visible
            .iter()
            .position(|index| *index == selected)
    {
        gfx_doc::center_grid_selection(
            ui,
            picker_for_list.list,
            grid_width,
            grid_height,
            picker_for_list.visible.len(),
            row,
        );
    }
    Some(picker_for_list)
}

impl App {
    pub(crate) fn handle_gfx_message(&mut self, ui: &mut Ui<Msg>, message: GfxMsg) {
        if matches!(
            &message,
            GfxMsg::OpenSheet { .. }
                | GfxMsg::SheetClick { .. }
                | GfxMsg::SheetHover { .. }
                | GfxMsg::SheetKey { .. }
                | GfxMsg::SheetZoomWheel { .. }
                | GfxMsg::SheetMouse { .. }
                | GfxMsg::SheetPreviewMouse { .. }
                | GfxMsg::SheetResize { .. }
                | GfxMsg::SheetFrame { .. }
                | GfxMsg::SheetAction { .. }
                | GfxMsg::SheetFilesDropped { .. }
                | GfxMsg::SheetFitResult { .. }
        ) {
            self.handle_gfx_sheet_message(ui, message);
            return;
        }
        if let GfxMsg::DocClientAction { doc, action } = &message
            && *action == crate::msg::ClientViewAction::PickPlace
        {
            self.open_client_place_picker(ui, doc.clone());
            return;
        }
        if let GfxMsg::DocClientEvent { doc, event } = &message {
            let handled = match event {
                crate::client_view::ClientViewEvent::Mouse(event) => {
                    self.handle_gfx_client_mouse(ui, doc, event)
                }
                crate::client_view::ClientViewEvent::Key(event) => {
                    self.handle_gfx_client_key(ui, doc, event)
                }
                _ => false,
            };
            if handled {
                return;
            }
        }
        match message {
            GfxMsg::OpenPicker { doc, path } => self.open_gfx_picker(ui, doc, path),
            GfxMsg::PickerFilter(text) => {
                if let Some(picker) = self.gfx_picker.as_mut() {
                    picker.filter = text;
                }
                self.rebuild_gfx_picker_rows(ui);
            }
            GfxMsg::PickerUnusedOnly(unused) => {
                if let Some(picker) = self.gfx_picker.as_mut() {
                    picker.unused_only = unused;
                }
                self.rebuild_gfx_picker_rows(ui);
            }
            GfxMsg::PickerHover(row) => {
                if let Some(picker) = self.gfx_picker.as_mut() {
                    picker.hovered = row.and_then(|row| picker.visible.get(row).copied());
                }
                self.sync_gfx_picker_used(ui);
            }
            GfxMsg::PickerSelect(row) => {
                if let Some(picker) = self.gfx_picker.as_mut() {
                    picker.hovered = None;
                    picker.selected = if row == usize::MAX {
                        None
                    } else {
                        picker.visible.get(row).copied()
                    };
                }
                self.sync_gfx_picker_used(ui);
            }
            GfxMsg::PickerActivate(row) => {
                if let Some(picker) = self.gfx_picker.as_mut() {
                    if row == usize::MAX {
                        return;
                    }
                    picker.hovered = None;
                    picker.selected = picker.visible.get(row).copied();
                }
                self.sync_gfx_picker_used(ui);
                self.finish_gfx_picker(ui, ModalResult::Ok);
            }
            GfxMsg::PickerResult(result) => self.finish_gfx_picker(ui, result),
            GfxMsg::OpenMapTile { map, tile } => {
                self.open_map_at(ui, &map, Some(tile));
            }
            GfxMsg::DocResourceAction { doc, action } => {
                self.handle_gfx_resource_action(ui, &doc, action);
            }
            GfxMsg::ContextMenu { doc, row, point } => {
                self.gfx_library_context_menu(ui, &doc, row, point);
            }
            GfxMsg::DocFilesDropped { doc, item, files } => {
                self.gfx_drop_files(ui, &doc, item, files);
            }
            GfxMsg::DialogResult(result) => self.finish_gfx_dialog(ui, result),
            GfxMsg::AddIdChanged(text) => self.gfx_add_id_changed(ui, text),
            GfxMsg::AddBrowseSlot(slot) => self.gfx_add_browse_slot(ui, slot),
            GfxMsg::AddSizeChanged { width, height } => {
                self.gfx_add_size_changed(ui, width, height)
            }
            GfxMsg::AddSource(source) => self.gfx_add_source(ui, source),
            GfxMsg::AddSlotMove { slot, delta } => self.gfx_add_slot_move(ui, slot, delta),
            GfxMsg::AddSlotClear { slot } => self.gfx_add_slot_clear(ui, slot),
            GfxMsg::ReplaceFrame(row) => self.gfx_replace_frame(ui, row),
            GfxMsg::GfxFileDialogAction(action) => {
                if let Some(pick) = self.gfx_file_dialog.as_mut() {
                    pick.dialog.handle(action, ui);
                }
            }
            GfxMsg::GfxFileDialogResult(result) => self.gfx_file_dialog_result(ui, result),
            GfxMsg::GfxFolderDialogAction(action) => {
                if let Some(pick) = self.gfx_folder_dialog.as_mut() {
                    pick.dialog.handle(action, ui);
                }
            }
            GfxMsg::GfxFolderDialogResult(result) => self.gfx_folder_dialog_result(ui, result),
            GfxMsg::RemoveOpenReference {
                table,
                key,
                position,
            } => self.gfx_remove_open_reference(ui, table, key, position),
            other => {
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let project = &open.project;
                // Clone the project is too costly; borrow split by taking the
                // source clone (cheap, Arc) and using open's project.
                let source = source.clone();
                let thumbs = self.ref_ui.service();
                let _ = gfx_doc::handle_message(
                    ui,
                    &mut self.documents,
                    project,
                    &source,
                    thumbs,
                    &other,
                );
            }
        }
    }

    fn rebuild_gfx_picker_rows(&mut self, ui: &mut Ui<Msg>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = &open.project;
        let thumbs = self.ref_ui.service();
        if let Some(picker) = self.gfx_picker.as_mut() {
            picker.rebuild_rows(ui, project, thumbs);
        }
    }

    fn sync_gfx_picker_used(&mut self, ui: &mut Ui<Msg>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = &open.project;
        let thumbs = self.ref_ui.service();
        if let Some(picker) = self.gfx_picker.as_mut() {
            picker.sync_used_links(ui, project, thumbs);
        }
    }

    fn finish_gfx_picker(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(picker) = self.gfx_picker.take() else {
            return;
        };
        let form = picker.form;
        ui.close(form);
        if result != ModalResult::Ok {
            return;
        }
        let Some(value) = picker.selected_value() else {
            return;
        };
        if let Some(layer_key) = picker.schema_layer_icon.clone() {
            let file = picker
                .entries
                .iter()
                .find(|entry| entry.value == value)
                .map(|entry| entry.file.clone())
                .unwrap_or_default();
            let icon = format!("{file}:{value}");
            crate::schema_doc::layers::apply_layer_icon(
                self,
                ui,
                &picker.doc,
                &layer_key,
                Some(icon),
            );
            return;
        }
        let raw = i64::from(value) + picker.value_offset;
        if let Some(client) = picker.client_tables.as_ref() {
            self.apply_client_tables_value(
                ui,
                &picker.doc,
                client.group,
                &client.key,
                &client.field,
                eostudio_core::client_tables::FieldValue::Int(raw),
            );
        } else if matches!(picker.doc, DocKey::Map(_)) {
            self.map_header_edit(ui, &picker.doc, picker.path.clone(), Value::Int(raw), false);
        } else {
            self.apply_new_value(ui, &picker.doc, picker.path.clone(), Value::Int(raw), false);
        }
    }

    fn open_gfx_picker(&mut self, ui: &mut Ui<Msg>, doc: DocKey, path: FieldPath) {
        if self.gfx_picker.is_some() {
            status::set_message(ui, self.status, "A graphic picker is already open");
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let picker = if let DocKey::Map(_) = &doc {
            let Some(schema) = open.project.map_schema() else {
                return;
            };
            let Some(field) =
                crate::map_edit::properties::graphic_header_field(schema, path.as_str())
            else {
                status::set_message(ui, self.status, "This field has no graphics library role");
                return;
            };
            open_map_header_picker(
                ui,
                self.form,
                &open.project,
                self.bitmaps.as_ref(),
                self.ref_ui.service(),
                &mut self.gfx_usage_cache,
                doc,
                path,
                &field,
            )
        } else {
            let Some(target) = self
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.editor.as_ref())
                .map(|editor| editor.target.clone())
            else {
                return;
            };
            let Some(role) = edit_role(&open.project, &target, &path) else {
                status::set_message(ui, self.status, "This field has no graphics library role");
                return;
            };
            open_picker(
                ui,
                self.form,
                &open.project,
                self.bitmaps.as_ref(),
                self.ref_ui.service(),
                &mut self.gfx_usage_cache,
                doc,
                path,
                &target,
                role,
            )
        };
        match picker {
            Some(picker) => self.gfx_picker = Some(picker),
            None => {
                status::set_message(
                    ui,
                    self.status,
                    "No graphics are available for this field's library",
                );
            }
        }
    }

    pub(crate) fn open_schema_layer_icon_picker(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: DocKey,
        layer: String,
    ) {
        if self.gfx_picker.is_some() {
            status::set_message(ui, self.status, "A graphic picker is already open");
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let picker = open_schema_layer_icon_picker(
            ui,
            self.form,
            &open.project,
            self.bitmaps.as_ref(),
            self.ref_ui.service(),
            &mut self.gfx_usage_cache,
            doc,
            &layer,
        );
        match picker {
            Some(picker) => self.gfx_picker = Some(picker),
            None => {
                status::set_message(
                    ui,
                    self.status,
                    "No graphics are available for this layer's palette icon",
                );
            }
        }
    }

    /// Opens the graphics browser at the value of a record field's graphic,
    /// or activates it and selects that entry when it is already open.
    pub(crate) fn open_gfx_entry(&mut self, ui: &mut Ui<Msg>, file: &str, entry: u32) {
        let key = DocKey::Gfx(file.to_owned());
        if let Some(index) = self
            .documents
            .iter()
            .position(|document| document.key == key)
        {
            let panel = self.documents[index].panel;
            ui.activate_panel(panel);
        } else {
            self.open_document(key.clone(), ui);
        }
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let thumbs = self.ref_ui.service();
        let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| document.key == key)
            .and_then(|document| document.gfx.as_mut())
        else {
            return;
        };
        gfx_doc::select_entry(ui, document, &project, &source, thumbs, entry);
        self.focus_document(ui, &key);
    }

    /// Browse button on a graphic field: opens the field's library in the
    /// graphics browser at the current graphic value.
    pub(crate) fn browse_gfx_field(&mut self, ui: &mut Ui<Msg>, doc: &DocKey, path: &FieldPath) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = &open.project;
        if let DocKey::Map(map_key) = doc {
            let Some(schema) = project.map_schema() else {
                return;
            };
            let Some(field) =
                crate::map_edit::properties::graphic_header_field(schema, path.as_str())
            else {
                status::set_message(ui, self.status, "This field has no graphics library role");
                return;
            };
            let stored = match edit::map_header_value_at(project, map_key, path) {
                Ok(Value::Int(value)) => value,
                _ => 0,
            };
            let entry = if stored >= 1 {
                i64::from(field.resource_offset)
                    .checked_add(stored)
                    .and_then(|value| u32::try_from(value).ok())
                    .unwrap_or(0)
            } else {
                0
            };
            let file = field.file;
            self.open_gfx_entry(ui, &file, entry);
            return;
        }
        let Some(target) = self
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .map(|editor| editor.target.clone())
        else {
            return;
        };
        let Some(role) = edit_role(project, &target, path) else {
            status::set_message(ui, self.status, "This field has no graphics library role");
            return;
        };
        let value = match edit::value_at(project, &target, path) {
            Ok(Value::Int(value)) => u32::try_from(value).unwrap_or(0),
            _ => 0,
        };
        let file = match role {
            Role::Graphic(Some(file)) => file,
            Role::DollGraphic => {
                let Some(record) = project
                    .tables
                    .get(&target.table)
                    .and_then(|records| records.get(&target.key))
                else {
                    return;
                };
                let Some(kind) = project.item_paperdoll(record) else {
                    status::set_message(
                        ui,
                        self.status,
                        "Choose an item type with a worn graphic first",
                    );
                    return;
                };
                let male = if project.item_gender_field(record).is_some() {
                    project.item_gender(record).unwrap_or(false)
                } else {
                    true
                };
                let Some(file) = gfx_lib::paperdoll_file(kind, male) else {
                    return;
                };
                file.to_owned()
            }
            _ => return,
        };
        self.open_gfx_entry(ui, &file, value);
    }

    fn selected_gfx_entry(&self, doc: &DocKey) -> Option<(String, GfxEntry)> {
        let DocKey::Gfx(file) = doc else {
            return None;
        };
        let document = self
            .documents
            .iter()
            .find(|document| &document.key == doc)?;
        let gfx = document.gfx.as_ref()?;
        let entry = gfx.entries.get(gfx.selected?)?.clone();
        Some((file.clone(), entry))
    }

    fn gfx_library_context_menu(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        row: usize,
        point: bevel::Point,
    ) {
        let DocKey::Gfx(_) = doc else {
            return;
        };
        self.handle_gfx_message(
            ui,
            GfxMsg::DocSelect {
                doc: doc.clone(),
                row,
            },
        );
        let Some(list_rect) = self
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.gfx.as_ref())
            .and_then(|gfx| ui.widget_rect(gfx.list))
        else {
            return;
        };
        let Some(origin) = ui.form_client_origin(self.form) else {
            return;
        };
        let menu_point = bevel::Point::new(
            list_rect.x - origin.x + point.x,
            list_rect.y - origin.y + point.y,
        );
        let has_selection = self.selected_gfx_entry(doc).is_some();
        let has_picture = ui.clipboard_has_image();
        let action = |action| {
            Msg::Gfx(GfxMsg::DocResourceAction {
                doc: doc.clone(),
                action,
            })
        };
        let menu = Menu::new()
            .item(
                MenuItem::new("&Copy Picture")
                    .with_shortcut(Shortcut::command('c'))
                    .enabled(has_selection)
                    .on_click(action(GfxResourceAction::CopyPicture)),
            )
            .item(
                MenuItem::new("&Paste Picture")
                    .with_shortcut(Shortcut::command('v'))
                    .enabled(has_selection && has_picture)
                    .on_click(action(GfxResourceAction::PastePicture)),
            )
            .separator()
            .item(
                MenuItem::new("&Open Sheet")
                    .enabled(has_selection)
                    .on_click(Msg::Gfx(GfxMsg::OpenSheet {
                        doc: doc.clone(),
                        row: Some(row),
                    })),
            )
            .item(
                MenuItem::new("&Paint\u{2026}")
                    .enabled(has_selection)
                    .on_click(action(GfxResourceAction::Paint)),
            )
            .item(
                MenuItem::new("&Replace\u{2026}")
                    .enabled(has_selection)
                    .on_click(action(GfxResourceAction::Replace)),
            )
            .item(
                MenuItem::new("Re&move")
                    .enabled(has_selection)
                    .on_click(action(GfxResourceAction::Remove)),
            )
            .item(
                MenuItem::new("&Export\u{2026}")
                    .enabled(has_selection)
                    .on_click(action(GfxResourceAction::Export)),
            )
            .separator()
            .item(MenuItem::new("&Add Entry\u{2026}").on_click(action(GfxResourceAction::Add)));
        ui.popup_menu(self.form, menu, menu_point);
    }

    pub(crate) fn handle_gfx_resource_action(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        action: GfxResourceAction,
    ) {
        let DocKey::Gfx(file) = doc else {
            return;
        };
        let file = file.clone();
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        if action == GfxResourceAction::Add {
            let source = self.bitmaps.clone();
            let selected = self.selected_gfx_entry(doc).map(|(_, entry)| entry.id);
            let dialog = dialogs::show_gfx_add_dialog_with_selection(
                ui,
                self.form,
                &project,
                source.as_ref(),
                &file,
                selected,
            );
            self.gfx_dialog = Some(GfxDialog::Add(dialog));
            return;
        }
        let Some((_, entry)) = self.selected_gfx_entry(doc) else {
            status::set_message(ui, self.status, "Select a graphics entry first");
            return;
        };
        let display = project.gfx_display_name(&file).to_owned();
        match action {
            GfxResourceAction::Paint => {
                let resources = crate::gfx_paint_doc::entry_resources(&project, &file, entry.id);
                if resources.is_empty() {
                    status::set_message(ui, self.status, "The selected entry has no bitmap");
                    return;
                }
                self.open_gfx_paint(ui, &file, entry.id, None, None);
            }
            GfxResourceAction::Add => {}
            GfxResourceAction::CopyPicture => {
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(image) = gfx_preview::entry_full_image(source, &file, &entry) else {
                    status::set_message(ui, self.status, "The selected entry has no picture");
                    return;
                };
                ui.set_clipboard_image(image);
                status::set_message(
                    ui,
                    self.status,
                    format!("Copied picture from {display} #{}", entry.id),
                );
            }
            GfxResourceAction::PastePicture => {
                let Some(clipboard) = ui.clipboard_image() else {
                    status::set_message(ui, self.status, "The clipboard has no picture");
                    return;
                };
                let image = Rgba8Image {
                    width: clipboard.width(),
                    height: clipboard.height(),
                    pixels: clipboard.rgba().to_vec(),
                };
                let prepared =
                    dialogs::prepare_gfx_image(image, &file, project.gfx_common_format(&file));
                let Some(resource) = entry
                    .primary_resource(&file)
                    .or_else(|| entry.resources.first().copied())
                else {
                    status::set_message(ui, self.status, "The selected entry has no bitmap");
                    return;
                };
                let root = self
                    .open
                    .as_ref()
                    .map(|open| open.path.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let before = match bitmap_snapshot(&project, &root, &file, resource) {
                    Ok(before) => before,
                    Err(error) => {
                        self.show_gfx_error(ui, "Graphics Error", &error);
                        return;
                    }
                };
                let after = match snapshot_from_prepared(&prepared) {
                    Ok(after) => after,
                    Err(error) => {
                        self.show_gfx_error(ui, "Graphics Error", &error);
                        return;
                    }
                };
                let command = edit::Command::SetGfxBitmap {
                    file: file.clone(),
                    id: resource,
                    before,
                    after: Some(after),
                    layers_before: Vec::new(),
                };
                let doc_key = DocKey::Gfx(file.clone());
                match self.execute_command(ui, &doc_key, command, false) {
                    Ok(_) => {
                        status::set_message(
                            ui,
                            self.status,
                            format!("Pasted picture into {display} #{}", entry.id),
                        );
                    }
                    Err(error) => self.show_gfx_error(ui, "Graphics Error", &error),
                }
            }
            GfxResourceAction::Replace => {
                if entry.resources.is_empty() {
                    status::set_message(ui, self.status, "The selected entry has no bitmap");
                    return;
                }
                let resources = entry.resources.clone();
                let selected = entry
                    .primary_resource(&file)
                    .and_then(|resource| resources.iter().position(|value| *value == resource))
                    .unwrap_or(0);
                let title = format!("Replace {display} #{}", entry.id);
                let initial_dir = self.import_dialog_dir();
                let dialog = dialogs::show_gfx_open_image_dialog(
                    ui,
                    self.form,
                    &title,
                    initial_dir.as_deref(),
                    None,
                );
                self.gfx_file_dialog = Some(GfxFilePick {
                    dialog,
                    purpose: GfxFilePurpose::Replace {
                        file,
                        entry_id: entry.id,
                        resources,
                        selected,
                    },
                });
            }
            GfxResourceAction::Remove => {
                if entry.resources.is_empty() {
                    status::set_message(ui, self.status, "The selected entry has no bitmap");
                    return;
                }
                let resources = entry.resources.clone();
                let usages = gfx_doc::usage_map(&project, &file, &mut self.gfx_usage_cache)
                    .get(&entry.id)
                    .cloned()
                    .unwrap_or_default();
                let thumbs = self.ref_ui.service();
                let dialog = dialogs::show_gfx_remove_dialog(
                    ui, self.form, &project, &file, entry.id, resources, usages, thumbs,
                );
                self.gfx_dialog = Some(GfxDialog::Remove(dialog));
            }
            GfxResourceAction::Export => {
                if entry.resources.is_empty() {
                    status::set_message(ui, self.status, "The selected entry has no bitmap");
                    return;
                }
                if entry.resources.len() == 1 {
                    let resource = entry.resources[0];
                    let title = format!("Export {display} #{}", entry.id);
                    let initial_name = format!("{file}-{resource}.png");
                    let initial_dir = self.export_dialog_dir();
                    let dialog = dialogs::show_gfx_save_bitmap_dialog(
                        ui,
                        self.form,
                        &title,
                        initial_dir.as_deref(),
                        &initial_name,
                    );
                    self.gfx_file_dialog = Some(GfxFilePick {
                        dialog,
                        purpose: GfxFilePurpose::ExportBitmap { file, resource },
                    });
                } else {
                    let dialog = dialogs::show_gfx_export_folder_format_dialog(
                        ui,
                        self.form,
                        &project,
                        &file,
                        entry.id,
                        entry.resources.clone(),
                    );
                    self.gfx_dialog = Some(GfxDialog::ExportFolder(dialog));
                }
            }
        }
    }

    pub(crate) fn show_gfx_error(&mut self, ui: &mut Ui<Msg>, caption: &str, message: &str) {
        if let Some(old) = self.gfx_dialog.take() {
            ui.close(old.form());
        }
        let dialog = dialogs::show_gfx_error_dialog(ui, self.form, caption, message);
        self.gfx_dialog = Some(GfxDialog::Error(dialog));
    }

    fn gfx_add_id_changed(&mut self, ui: &mut Ui<Msg>, text: String) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        if let Some(GfxDialog::Add(dialog)) = self.gfx_dialog.as_mut() {
            if ui[dialog.id_edit].text() != text {
                ui[dialog.id_edit].set_text(text.clone());
            }
            dialog.id_text = text;
            dialog.id_touched = true;
            dialogs::refresh_gfx_add_dialog(ui, dialog, &project);
        }
    }

    fn gfx_add_size_changed(&mut self, ui: &mut Ui<Msg>, width: Option<i32>, height: Option<i32>) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        if let Some(GfxDialog::Add(dialog)) = self.gfx_dialog.as_mut() {
            dialogs::update_gfx_add_size(ui, dialog, width, height, &project);
        }
    }

    fn gfx_add_source(&mut self, ui: &mut Ui<Msg>, source: GfxAddSource) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        if let Some(GfxDialog::Add(dialog)) = self.gfx_dialog.as_mut() {
            if source == GfxAddSource::Copy && dialog.copy_from.is_none() {
                return;
            }
            dialog.source = source;
            dialogs::refresh_gfx_add_dialog(ui, dialog, &project);
        }
    }

    fn apply_add_copy_dialog(&mut self, ui: &mut Ui<Msg>, dialog: dialogs::GfxAddDialog) {
        if !dialog.id_valid {
            return;
        }
        let Some(from_id) = dialog.copy_from else {
            self.show_gfx_error(ui, "Graphics Error", "Select an entry to copy first.");
            return;
        };
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let source = self.bitmaps.clone();
        let resources = match dialogs::copy_gfx_entry_resources(
            &project,
            source.as_ref(),
            &dialog.file,
            from_id,
            dialog.entry_id,
        ) {
            Ok(resources) => resources,
            Err(error) => {
                self.show_gfx_error(ui, "Graphics Error", &error);
                return;
            }
        };
        if resources.is_empty() {
            self.show_gfx_error(
                ui,
                "Graphics Error",
                "The selected entry has no bitmap to copy.",
            );
            return;
        }
        self.apply_added_resources(ui, &dialog.file, dialog.entry_id, resources, false, true);
    }

    fn gfx_add_slot_move(&mut self, ui: &mut Ui<Msg>, slot: usize, delta: i32) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        if let Some(GfxDialog::Add(dialog)) = self.gfx_dialog.as_mut() {
            let len = dialog.sheet_slot_assignments.len();
            let target = slot as i64 + i64::from(delta);
            if target >= 0
                && (target as usize) < len
                && target as usize != slot
                && dialog
                    .sheet_slot_assignments
                    .get(slot)
                    .is_some_and(Option::is_some)
            {
                let target = target as usize;
                dialog.sheet_slot_assignments.swap(slot, target);
                dialogs::refresh_gfx_add_dialog(ui, dialog, &project);
            }
        }
    }

    fn gfx_add_slot_clear(&mut self, ui: &mut Ui<Msg>, slot: usize) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        if let Some(GfxDialog::Add(dialog)) = self.gfx_dialog.as_mut()
            && let Some(entry) = dialog.sheet_slot_assignments.get_mut(slot)
        {
            *entry = None;
            dialogs::refresh_gfx_add_dialog(ui, dialog, &project);
        }
    }

    fn gfx_add_browse_slot(&mut self, ui: &mut Ui<Msg>, slot: usize) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let initial_dir = self.import_dialog_dir();
        let Some(GfxDialog::Add(dialog)) = self.gfx_dialog.as_ref() else {
            return;
        };
        let owner = dialog.form;
        let title = if dialog.sheet_mode {
            format!(
                "Choose Sheet Image for {} #{}",
                project.gfx_display_name(&dialog.file),
                dialog.entry_id
            )
        } else {
            let Some(frame) = dialog.slots.get(slot) else {
                return;
            };
            format!(
                "Choose {} for {} #{}",
                frame.name,
                project.gfx_display_name(&dialog.file),
                dialog.entry_id
            )
        };
        let file_dialog =
            dialogs::show_gfx_open_image_dialog(ui, owner, &title, initial_dir.as_deref(), None);
        self.gfx_file_dialog = Some(GfxFilePick {
            dialog: file_dialog,
            purpose: GfxFilePurpose::AddSlot { slot },
        });
    }

    fn gfx_replace_frame(&mut self, ui: &mut Ui<Msg>, row: usize) {
        if let Some(GfxDialog::Replace(dialog)) = self.gfx_dialog.as_mut() {
            let max = dialog.resources.len().saturating_sub(1);
            dialog.selected = row.min(max);
            dialogs::refresh_gfx_replace_dialog(ui, dialog);
        }
    }

    fn gfx_file_dialog_result(&mut self, ui: &mut Ui<Msg>, result: FileDialogResult) {
        let Some(pick) = self.gfx_file_dialog.take() else {
            return;
        };
        if let Some(form) = pick.dialog.form() {
            ui.close(form);
        }
        let asked_doc_gone = match &pick.purpose {
            GfxFilePurpose::SheetReplace { doc } => {
                !self.documents.iter().any(|document| &document.key == doc)
            }
            GfxFilePurpose::Replace { file, .. } | GfxFilePurpose::ExportBitmap { file, .. } => {
                !self
                    .documents
                    .iter()
                    .any(|document| matches!(&document.key, DocKey::Gfx(open) if open == file))
            }
            GfxFilePurpose::AddSlot { .. } => false,
        };
        if asked_doc_gone {
            return;
        }
        match (&pick.purpose, &result) {
            (
                GfxFilePurpose::Replace { .. }
                | GfxFilePurpose::AddSlot { .. }
                | GfxFilePurpose::SheetReplace { .. },
                FileDialogResult::Open { path, .. },
            ) => self.remember_import_folder(ui, path, false),
            (GfxFilePurpose::ExportBitmap { .. }, FileDialogResult::Save { path, .. }) => {
                self.remember_export_folder(ui, path, false)
            }
            _ => {}
        }
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        match pick.purpose {
            GfxFilePurpose::SheetReplace { doc } => {
                let FileDialogResult::Open { path, .. } = result else {
                    return;
                };
                self.sheet_replace_from_path(ui, &doc, Path::new(&path));
            }
            GfxFilePurpose::AddSlot { slot } => {
                let FileDialogResult::Open { path, .. } = result else {
                    return;
                };
                let Some(GfxDialog::Add(dialog)) = self.gfx_dialog.as_ref() else {
                    return;
                };
                let file = dialog.file.clone();
                let sheet_mode = dialog.sheet_mode;
                let prepared = match prepare_user_image(Path::new(&path), &file, &project) {
                    Ok(prepared) => prepared,
                    Err(error) => {
                        self.show_gfx_error(ui, "Graphics Error", &error);
                        return;
                    }
                };
                if let Some(GfxDialog::Add(dialog)) = self.gfx_dialog.as_mut() {
                    if sheet_mode {
                        dialogs::update_gfx_add_sheet_image(
                            ui,
                            dialog,
                            PathBuf::from(path),
                            prepared,
                            &project,
                        );
                    } else {
                        dialogs::update_gfx_add_slot(
                            ui,
                            dialog,
                            slot,
                            PathBuf::from(path),
                            prepared,
                            &project,
                        );
                    }
                }
            }
            GfxFilePurpose::Replace {
                file,
                entry_id,
                resources,
                selected,
            } => {
                let FileDialogResult::Open { path, .. } = result else {
                    return;
                };
                let prepared = match prepare_user_image(Path::new(&path), &file, &project) {
                    Ok(prepared) => prepared,
                    Err(error) => {
                        self.show_gfx_error(ui, "Graphics Error", &error);
                        return;
                    }
                };
                let root = self
                    .open
                    .as_ref()
                    .map(|open| open.path.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let original_sizes: Vec<Option<(u32, u32)>> = resources
                    .iter()
                    .map(|resource| {
                        project
                            .gfx_load_image(&NativeFs, &root, &file, *resource)
                            .ok()
                            .map(|image| (image.width, image.height))
                    })
                    .collect();
                let dialog = dialogs::show_gfx_replace_dialog(
                    ui,
                    self.form,
                    &project,
                    &file,
                    entry_id,
                    resources,
                    selected,
                    PathBuf::from(path),
                    prepared,
                    original_sizes,
                );
                self.gfx_dialog = Some(GfxDialog::Replace(dialog));
            }
            GfxFilePurpose::ExportBitmap { file, resource } => {
                let FileDialogResult::Save { path, filter } = result else {
                    return;
                };
                self.export_bitmap_to(ui, &file, resource, &path, filter);
            }
        }
    }

    fn gfx_folder_dialog_result(&mut self, ui: &mut Ui<Msg>, result: FolderDialogResult) {
        let Some(pick) = self.gfx_folder_dialog.take() else {
            return;
        };
        if let Some(form) = pick.dialog.form() {
            ui.close(form);
        }
        let asked_doc_gone = match &pick.sheet {
            Some(GfxSheetFolderPurpose::Frames { doc, .. }) => {
                !self.documents.iter().any(|document| &document.key == doc)
            }
            None => !self
                .documents
                .iter()
                .any(|document| matches!(&document.key, DocKey::Gfx(open) if open == &pick.file)),
        };
        if asked_doc_gone {
            return;
        }
        let FolderDialogResult::Folder { path } = result else {
            return;
        };
        self.remember_export_folder(ui, &path, true);
        if let Some(purpose) = pick.sheet {
            self.sheet_folder_result(ui, purpose, &path);
            return;
        }
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let root = self
            .open
            .as_ref()
            .map(|open| open.path.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Err(refusal) = eostudio_core::project::check_project_output(&project, &root, &path) {
            self.show_gfx_error(ui, "Export failed", refusal.message());
            return;
        }
        let folder = Path::new(&path);
        let extension = pick.format.extension();
        let mut outputs = Vec::new();
        for resource in &pick.resources {
            let bytes =
                match export_bitmap_bytes(&project, &root, &pick.file, *resource, pick.format) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        self.show_gfx_error(ui, "Export failed", &error);
                        return;
                    }
                };
            outputs.push((format!("{}-{resource}.{extension}", pick.file), bytes));
        }
        let count = outputs.len();
        let files: Vec<eostudio_core::project::OutputFile<'_>> = outputs
            .iter()
            .map(|(name, bytes)| eostudio_core::project::OutputFile::new(name, bytes.as_slice()))
            .collect();
        if let Err(error) = eostudio_core::project::write_output_files(
            &eostudio_core::project::NativeFs,
            &path,
            &files,
        ) {
            self.show_gfx_error(
                ui,
                "Export failed",
                &format!("Could not write to {}: {error}", folder.display()),
            );
            return;
        }
        let display = project.gfx_display_name(&pick.file);
        let bitmaps = if count == 1 { "bitmap" } else { "bitmaps" };
        status::set_message(
            ui,
            self.status,
            format!(
                "Exported {count} {bitmaps} from {display} #{} to {path}",
                pick.entry_id
            ),
        );
    }

    fn export_bitmap_to(
        &mut self,
        ui: &mut Ui<Msg>,
        file: &str,
        resource: u32,
        path: &str,
        filter: usize,
    ) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let root = self
            .open
            .as_ref()
            .map(|open| open.path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let format = if filter == 1 {
            GfxExportFormat::Bmp
        } else {
            GfxExportFormat::Png
        };
        let result: Result<(), String> = (|| {
            let bytes = export_bitmap_bytes(&project, &root, file, resource, format)?;
            std::fs::write(path, bytes).map_err(|error| format!("Could not write {path}: {error}"))
        })();
        match result {
            Ok(()) => {
                let display = project.gfx_display_name(file);
                let entry = gfx_lib::entry_id_for_resource(file, resource).unwrap_or(resource);
                status::set_message(
                    ui,
                    self.status,
                    format!("Exported {display} #{entry} to {path}"),
                );
            }
            Err(error) => self.show_gfx_error(ui, "Export failed", &error),
        }
    }

    fn finish_gfx_dialog(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(dialog) = self.gfx_dialog.take() else {
            return;
        };
        ui.close(dialog.form());
        if matches!(dialog, GfxDialog::Error(_)) {
            return;
        }
        match dialog {
            GfxDialog::Add(dialog) if result == ModalResult::Ok => match dialog.source {
                GfxAddSource::Blank => self.apply_add_blank_dialog(ui, dialog),
                GfxAddSource::Copy => self.apply_add_copy_dialog(ui, dialog),
                GfxAddSource::Files => self.apply_add_dialog(ui, dialog),
            },
            GfxDialog::Replace(dialog) if result == ModalResult::Ok => {
                self.apply_replace_dialog(ui, dialog)
            }
            GfxDialog::Remove(dialog) if result == ModalResult::Ok => {
                self.apply_remove_dialog(ui, dialog)
            }
            GfxDialog::ExportFolder(dialog) if result == ModalResult::Ok => {
                self.open_export_folder_dialog(ui, dialog)
            }
            _ => {}
        }
    }

    fn open_export_folder_dialog(
        &mut self,
        ui: &mut Ui<Msg>,
        dialog: dialogs::GfxExportFolderDialog,
    ) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let format = if ui[dialog.format_combo].selected() == Some(1) {
            GfxExportFormat::Bmp
        } else {
            GfxExportFormat::Png
        };
        let initial_dir = self.export_dialog_dir();
        let title = format!(
            "Export {} #{} to Folder",
            project.gfx_display_name(&dialog.file),
            dialog.entry_id
        );
        let folder_dialog =
            dialogs::show_gfx_export_folder_dialog(ui, self.form, &title, initial_dir.as_deref());
        self.gfx_folder_dialog = Some(GfxFolderPick {
            dialog: folder_dialog,
            file: dialog.file,
            entry_id: dialog.entry_id,
            resources: dialog.resources,
            format,
            sheet: None,
        });
    }

    fn gfx_drop_files(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        item: Option<usize>,
        files: Vec<DroppedFile>,
    ) {
        if files.is_empty() {
            return;
        }
        let DocKey::Gfx(file) = doc else {
            return;
        };
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let file = file.clone();
        let entry = if let Some(row) = item {
            self.documents
                .iter()
                .find(|document| &document.key == doc)
                .and_then(|document| document.gfx.as_ref())
                .and_then(|gfx| {
                    gfx.visible
                        .get(row)
                        .copied()
                        .and_then(|index| gfx.entries.get(index).cloned())
                })
        } else {
            None
        };
        if let Some(entry) = entry {
            self.gfx_drop_replace(ui, &file, entry, files, &project);
        } else {
            self.gfx_drop_add(ui, &file, files, &project);
        }
    }

    fn gfx_drop_replace(
        &mut self,
        ui: &mut Ui<Msg>,
        file: &str,
        entry: GfxEntry,
        files: Vec<DroppedFile>,
        project: &Project,
    ) {
        if entry.resources.is_empty() {
            status::set_message(ui, self.status, "The selected entry has no bitmap");
            return;
        }
        if files.len() != 1 {
            self.show_gfx_error(
                ui,
                "Graphics Error",
                "Drop one image file onto an entry to replace it, or onto empty space to add entries.",
            );
            return;
        }
        let dropped = &files[0];
        let prepared = match prepare_dropped_image(dropped, file, project) {
            Ok(prepared) => prepared,
            Err(error) => {
                self.show_gfx_error(ui, "Graphics Error", &error);
                return;
            }
        };
        let root = self
            .open
            .as_ref()
            .map(|open| open.path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let resources = entry.resources.clone();
        let selected = entry
            .primary_resource(file)
            .and_then(|resource| resources.iter().position(|value| *value == resource))
            .unwrap_or(0);
        let original_sizes: Vec<Option<(u32, u32)>> = resources
            .iter()
            .map(|resource| {
                project
                    .gfx_load_image(&NativeFs, &root, file, *resource)
                    .ok()
                    .map(|image| (image.width, image.height))
            })
            .collect();
        let path = dropped
            .path
            .clone()
            .unwrap_or_else(|| PathBuf::from(&dropped.name));
        let dialog = dialogs::show_gfx_replace_dialog(
            ui,
            self.form,
            project,
            file,
            entry.id,
            resources,
            selected,
            path,
            prepared,
            original_sizes,
        );
        self.gfx_dialog = Some(GfxDialog::Replace(dialog));
    }

    fn gfx_drop_add(
        &mut self,
        ui: &mut Ui<Msg>,
        file: &str,
        mut files: Vec<DroppedFile>,
        project: &Project,
    ) {
        files.sort_by(|left, right| {
            left.name
                .to_lowercase()
                .cmp(&right.name.to_lowercase())
                .then_with(|| left.name.cmp(&right.name))
        });
        let sheet_library = matches!(
            gfx_lib::library_info(file).map(|info| info.layout),
            Some(gfx_lib::LibraryLayout::Sheets(_))
        );
        let entry_id = dialogs::gfx_next_free_entry(project, file);
        let mut prepared = Vec::with_capacity(files.len());
        for dropped in &files {
            if sheet_library
                && let Some(path) = dropped.path.as_deref()
                && path.is_dir()
            {
                let mut image_paths = Vec::new();
                collect_image_files(path, &mut image_paths);
                if image_paths.is_empty() {
                    self.show_gfx_error(
                        ui,
                        "Graphics Error",
                        &format!("The folder {} has no PNG or BMP images.", path.display()),
                    );
                    return;
                }
                image_paths.sort_by(|left, right| {
                    dialogs::natural_file_cmp(&left.to_string_lossy(), &right.to_string_lossy())
                });
                for image_path in image_paths {
                    match prepare_user_image(&image_path, file, project) {
                        Ok(image) => prepared.push((image_path, image)),
                        Err(error) => {
                            self.show_gfx_error(ui, "Graphics Error", &error);
                            return;
                        }
                    }
                }
                continue;
            }
            let image = match prepare_dropped_image(dropped, file, project) {
                Ok(image) => image,
                Err(error) => {
                    self.show_gfx_error(ui, "Graphics Error", &error);
                    return;
                }
            };
            let path = dropped
                .path
                .clone()
                .unwrap_or_else(|| PathBuf::from(&dropped.name));
            prepared.push((path, image));
        }
        let multi_entry = !sheet_library && prepared.len() > 1;
        let source = self.bitmaps.clone();
        let selected = self
            .selected_gfx_entry(&DocKey::Gfx(file.to_owned()))
            .map(|(_, entry)| entry.id);
        let dialog = dialogs::show_gfx_add_dialog_with_drop(
            ui,
            self.form,
            project,
            source.as_ref(),
            file,
            entry_id,
            multi_entry,
            prepared,
            selected,
        );
        self.gfx_dialog = Some(GfxDialog::Add(dialog));
    }

    fn select_gfx_entry_in_doc(&mut self, ui: &mut Ui<Msg>, file: &str, entry_id: u32) {
        let doc = DocKey::Gfx(file.to_owned());
        let Some(index) = self
            .documents
            .iter()
            .position(|document| document.key == doc)
        else {
            return;
        };
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let App {
            documents, ref_ui, ..
        } = self;
        let thumbs = ref_ui.service();
        if let Some(gfx) = documents[index].gfx.as_mut() {
            gfx_doc::select_entry(ui, gfx, &project, &source, thumbs, entry_id);
        }
    }

    fn apply_add_dialog(&mut self, ui: &mut Ui<Msg>, dialog: dialogs::GfxAddDialog) {
        if dialog.sheet_mode {
            let Some(template) = dialogs::effective_sheet_template(&dialog) else {
                self.show_gfx_error(
                    ui,
                    "Graphics Error",
                    "The frame pictures cannot be placed in this sheet.",
                );
                return;
            };
            let resources = match dialogs::sheet_slot_resources(
                &dialog.file,
                &template,
                &dialog.sheet_slot_assignments,
            ) {
                Ok(resources) if !resources.is_empty() => resources,
                Ok(_) => {
                    self.show_gfx_error(
                        ui,
                        "Graphics Error",
                        "Choose a frame image, strip or grid for the sheet first.",
                    );
                    return;
                }
                Err(error) => {
                    self.show_gfx_error(ui, "Graphics Error", &error);
                    return;
                }
            };
            self.apply_added_resources(ui, &dialog.file, dialog.entry_id, resources, false, false);
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let root = open.path.to_string_lossy().into_owned();
        let project = open.project.clone();
        let file = dialog.file.clone();
        let entry_id = dialog.entry_id;
        let added = dialog
            .prepared
            .iter()
            .filter(|value| value.is_some())
            .count();
        let mut commands = Vec::new();
        for (index, prepared) in dialog.prepared.iter().enumerate() {
            let Some(prepared) = prepared.as_ref() else {
                continue;
            };
            let Some(slot) = dialog.slots.get(index) else {
                continue;
            };
            let before = match bitmap_snapshot(&project, &root, &file, slot.resource) {
                Ok(before) => before,
                Err(error) => {
                    self.show_gfx_error(ui, "Graphics Error", &error);
                    return;
                }
            };
            let after = match snapshot_from_prepared(prepared) {
                Ok(after) => after,
                Err(error) => {
                    self.show_gfx_error(ui, "Graphics Error", &error);
                    return;
                }
            };
            commands.push(edit::Command::SetGfxBitmap {
                file: file.clone(),
                id: slot.resource,
                before,
                after: Some(after),
                layers_before: Vec::new(),
            });
        }
        let Some(command) = single_or_composite(commands) else {
            return;
        };
        let doc = DocKey::Gfx(file.clone());
        match self.execute_command(ui, &doc, command, false) {
            Ok(_) => {
                let display = project.gfx_display_name(&file);
                let destination = if dialog.multi_entry
                    && let Some(&last) = dialog.entry_ids.last()
                {
                    format!("{display} #{entry_id}\u{2013}#{last}")
                } else {
                    format!("{display} #{entry_id}")
                };
                let bitmaps = if added == 1 { "bitmap" } else { "bitmaps" };
                status::set_message(
                    ui,
                    self.status,
                    format!("Added {added} {bitmaps} to {destination}"),
                );
                self.select_gfx_entry_in_doc(ui, &file, entry_id);
            }
            Err(error) => self.show_gfx_error(ui, "Graphics Error", &error),
        }
    }

    fn apply_add_blank_dialog(&mut self, ui: &mut Ui<Msg>, dialog: dialogs::GfxAddDialog) {
        let resources = match dialogs::blank_gfx_entry_resources(
            &dialog.file,
            dialog.template.as_ref(),
            dialog.entry_id,
            dialog.blank_width,
            dialog.blank_height,
            dialog.sheet_mode,
        ) {
            Ok(resources) => resources,
            Err(error) => {
                self.show_gfx_error(ui, "Graphics Error", &error);
                return;
            }
        };
        if resources.is_empty() {
            self.show_gfx_error(
                ui,
                "Graphics Error",
                "This library has no bitmap slots to create a blank entry in.",
            );
            return;
        }
        self.apply_added_resources(ui, &dialog.file, dialog.entry_id, resources, true, true);
    }

    fn apply_added_resources(
        &mut self,
        ui: &mut Ui<Msg>,
        file: &str,
        entry_id: u32,
        resources: Vec<(u32, Rgba8Image)>,
        blank: bool,
        open_paint: bool,
    ) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let root = open.path.to_string_lossy().into_owned();
        let project = open.project.clone();
        let format = project.gfx_common_format(file);
        let mut commands = Vec::new();
        for (resource, image) in &resources {
            let before = match bitmap_snapshot(&project, &root, file, *resource) {
                Ok(before) => before,
                Err(error) => {
                    self.show_gfx_error(ui, "Graphics Error", &error);
                    return;
                }
            };
            let png = match encode_png(image) {
                Ok(png) => png,
                Err(error) => {
                    self.show_gfx_error(
                        ui,
                        "Graphics Error",
                        &format!("Could not encode PNG: {error}"),
                    );
                    return;
                }
            };
            commands.push(edit::Command::SetGfxBitmap {
                file: file.to_owned(),
                id: *resource,
                before,
                after: Some(GfxSnapshot {
                    png,
                    format: format.clone(),
                }),
                layers_before: Vec::new(),
            });
        }
        let Some(command) = single_or_composite(commands) else {
            return;
        };
        let doc = DocKey::Gfx(file.to_owned());
        match self.execute_command(ui, &doc, command, false) {
            Ok(_) => {
                let display = project.gfx_display_name(file);
                let count = resources.len();
                let bitmaps = if count == 1 { "bitmap" } else { "bitmaps" };
                if blank {
                    status::set_message(
                        ui,
                        self.status,
                        format!("Added blank entry to {display} #{entry_id} ({count} {bitmaps})"),
                    );
                } else {
                    status::set_message(
                        ui,
                        self.status,
                        format!("Added {count} {bitmaps} to {display} #{entry_id}"),
                    );
                }
                self.select_gfx_entry_in_doc(ui, file, entry_id);
                if open_paint {
                    self.open_gfx_paint(ui, file, entry_id, None, None);
                }
            }
            Err(error) => self.show_gfx_error(ui, "Graphics Error", &error),
        }
    }

    fn apply_replace_dialog(&mut self, ui: &mut Ui<Msg>, dialog: dialogs::GfxReplaceDialog) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let root = open.path.to_string_lossy().into_owned();
        let project = open.project.clone();
        let file = dialog.file.clone();
        let Some(&resource) = dialog.resources.get(dialog.selected) else {
            return;
        };
        let before = match bitmap_snapshot(&project, &root, &file, resource) {
            Ok(before) => before,
            Err(error) => {
                self.show_gfx_error(ui, "Graphics Error", &error);
                return;
            }
        };
        let after = match snapshot_from_prepared(&dialog.prepared) {
            Ok(after) => after,
            Err(error) => {
                self.show_gfx_error(ui, "Graphics Error", &error);
                return;
            }
        };
        let command = edit::Command::SetGfxBitmap {
            file: file.clone(),
            id: resource,
            before,
            after: Some(after),
            layers_before: Vec::new(),
        };
        let doc = DocKey::Gfx(file.clone());
        match self.execute_command(ui, &doc, command, false) {
            Ok(_) => {
                let display = project.gfx_display_name(&file);
                status::set_message(
                    ui,
                    self.status,
                    format!("Replaced bitmap in {display} #{}", dialog.entry_id),
                );
            }
            Err(error) => self.show_gfx_error(ui, "Graphics Error", &error),
        }
    }

    fn apply_remove_dialog(&mut self, ui: &mut Ui<Msg>, dialog: dialogs::GfxRemoveDialog) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let root = open.path.to_string_lossy().into_owned();
        let project = open.project.clone();
        let file = dialog.file.clone();
        let entry_id = dialog.entry_id;
        let removed = dialog.resources.len();
        let mut commands = Vec::new();
        for resource in dialog.resources {
            let before = match bitmap_snapshot(&project, &root, &file, resource) {
                Ok(Some(before)) => before,
                Ok(None) => continue,
                Err(error) => {
                    self.show_gfx_error(ui, "Graphics Error", &error);
                    return;
                }
            };
            commands.push(edit::Command::SetGfxBitmap {
                file: file.clone(),
                id: resource,
                before: Some(before),
                after: None,
                layers_before: Vec::new(),
            });
        }
        let Some(command) = single_or_composite(commands) else {
            return;
        };
        let doc = DocKey::Gfx(file.clone());
        match self.execute_command(ui, &doc, command, false) {
            Ok(_) => {
                let display = project.gfx_display_name(&file);
                let bitmaps = if removed == 1 { "bitmap" } else { "bitmaps" };
                status::set_message(
                    ui,
                    self.status,
                    format!("Removed {display} #{entry_id} ({removed} {bitmaps})"),
                );
            }
            Err(error) => self.show_gfx_error(ui, "Graphics Error", &error),
        }
    }

    fn gfx_remove_open_reference(
        &mut self,
        ui: &mut Ui<Msg>,
        table: String,
        key: Key,
        position: Option<(i32, i32)>,
    ) {
        if let Some(dialog) = self.gfx_dialog.take() {
            ui.close(dialog.form());
        }
        if table == "maps" {
            self.open_map_at(ui, &key, position);
        } else {
            self.open_record_ref(ui, &table, &key);
        }
    }
}

fn collect_image_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_image_files(&path, out);
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png") || ext.eq_ignore_ascii_case("bmp"))
        {
            out.push(path);
        }
    }
}

fn bitmap_snapshot(
    project: &Project,
    root: &str,
    file: &str,
    id: u32,
) -> Result<Option<GfxSnapshot>, String> {
    let Some(format) = project.gfx_format(file, id).cloned() else {
        return Ok(None);
    };
    let png = project
        .gfx_png_bytes(&NativeFs, root, file, id)
        .map_err(|error| format!("Could not read bitmap: {error}"))?;
    Ok(Some(GfxSnapshot { png, format }))
}

fn snapshot_from_prepared(prepared: &dialogs::GfxPreparedImage) -> Result<GfxSnapshot, String> {
    let png =
        encode_png(&prepared.image).map_err(|error| format!("Could not encode PNG: {error}"))?;
    Ok(GfxSnapshot {
        png,
        format: prepared.format.clone(),
    })
}

fn prepare_user_image(
    path: &Path,
    file: &str,
    project: &Project,
) -> Result<dialogs::GfxPreparedImage, String> {
    let bytes = dialogs::read_gfx_image_file(path)?;
    let image = dialogs::decode_gfx_image_bytes(&bytes)?;
    let format = project.gfx_common_format(file);
    Ok(dialogs::prepare_gfx_image(image, file, format))
}

fn prepare_dropped_image(
    dropped: &DroppedFile,
    file: &str,
    project: &Project,
) -> Result<dialogs::GfxPreparedImage, String> {
    let bytes = if let Some(path) = dropped.path.as_deref() {
        dialogs::read_gfx_image_file(path)?
    } else if let Some(bytes) = dropped.bytes.as_ref() {
        if bytes.len() as u64 > dialogs::MAX_GFX_FILE_BYTES {
            return Err(format!(
                "{} is too large ({} bytes; the limit is {} bytes).",
                dropped.name,
                bytes.len(),
                dialogs::MAX_GFX_FILE_BYTES
            ));
        }
        bytes.clone()
    } else {
        return Err(format!("{} has no readable image data.", dropped.name));
    };
    let image = dialogs::decode_gfx_image_bytes(&bytes)?;
    let format = project.gfx_common_format(file);
    Ok(dialogs::prepare_gfx_image(image, file, format))
}

fn export_bitmap_bytes(
    project: &Project,
    root: &str,
    file: &str,
    resource: u32,
    format: GfxExportFormat,
) -> Result<Vec<u8>, String> {
    match format {
        GfxExportFormat::Png => project
            .gfx_png_bytes(&NativeFs, root, file, resource)
            .map_err(|error| format!("Could not read bitmap: {error}")),
        GfxExportFormat::Bmp => {
            let image = project
                .gfx_load_image(&NativeFs, root, file, resource)
                .map_err(|error| format!("Could not read bitmap: {error}"))?;
            let bitmap_format = project
                .gfx_format(file, resource)
                .cloned()
                .unwrap_or_default();
            let dib = encode_dib(&image, &bitmap_format)
                .map_err(|error| format!("Could not encode BMP: {error}"))?;
            let total = 14usize
                .checked_add(dib.len())
                .ok_or_else(|| "BMP file size overflows".to_owned())?;
            let total_u32 = u32::try_from(total).map_err(|_| "BMP file is too large".to_owned())?;
            let offset_u32 =
                u32::try_from(14 + dib.len()).map_err(|_| "BMP file is too large".to_owned())?;
            let mut bmp = Vec::with_capacity(total);
            bmp.extend_from_slice(b"BM");
            bmp.extend_from_slice(&total_u32.to_le_bytes());
            bmp.extend_from_slice(&0u16.to_le_bytes());
            bmp.extend_from_slice(&0u16.to_le_bytes());
            bmp.extend_from_slice(&offset_u32.to_le_bytes());
            bmp.extend_from_slice(&dib);
            Ok(bmp)
        }
    }
}

fn single_or_composite(mut commands: Vec<edit::Command>) -> Option<edit::Command> {
    match commands.len() {
        0 => None,
        1 => commands.pop(),
        _ => Some(edit::Command::Composite(commands)),
    }
}

/// Applies a finished record-icon thumbnail to matching picker used-by links.
pub fn apply_thumb_ready(ui: &mut Ui<Msg>, picker: &mut GfxPicker, key: &ThumbKey, image: &Image) {
    for (handle, icon_key) in &picker.used_link_icons {
        if icon_key == key {
            ui[*handle].set_image(Some(image.clone()));
        }
    }
}

/// Draws two square thumbnails side by side inside one `target` square icon,
/// preserving each image's aspect ratio and centring it in its half.
fn overlay_side_by_side(left: &Image, right: &Image, target: u32) -> Image {
    let target = target.max(2);
    let half = (target / 2).max(1);
    let mut pixels = vec![0u8; (target * target * 4) as usize];
    paste_fit(&mut pixels, target, target, left, 0, half);
    paste_fit(&mut pixels, target, target, right, half, target - half);
    Image::from_rgba(target, target, pixels).unwrap_or_else(|_| left.clone())
}

fn paste_fit(dst: &mut [u8], dst_w: u32, dst_h: u32, src: &Image, box_x: u32, box_w: u32) {
    let sw = src.width();
    let sh = src.height();
    if sw == 0 || sh == 0 || box_w == 0 {
        return;
    }
    let scale = (f64::from(box_w) / f64::from(sw)).min(f64::from(dst_h) / f64::from(sh));
    let dw = ((f64::from(sw) * scale).round() as u32).clamp(1, box_w);
    let dh = ((f64::from(sh) * scale).round() as u32).clamp(1, dst_h);
    let ox = box_x + (box_w - dw) / 2;
    let oy = (dst_h - dh) / 2;
    let rgba = src.rgba();
    for y in 0..dh {
        let sy = ((u64::from(y) * 2 + 1) * u64::from(sh) / (u64::from(dh) * 2)) as u32;
        for x in 0..dw {
            let sx = ((u64::from(x) * 2 + 1) * u64::from(sw) / (u64::from(dw) * 2)) as u32;
            let from = ((sy * sw + sx) * 4) as usize;
            let to = (((oy + y) * dst_w + ox + x) * 4) as usize;
            if let (Some(s), Some(d)) = (rgba.get(from..from + 4), dst.get_mut(to..to + 4)) {
                d.copy_from_slice(s);
            }
        }
    }
}

fn edit_role(
    project: &Project,
    target: &eostudio_core::edit::RecordRef,
    path: &FieldPath,
) -> Option<Role> {
    let info = eostudio_core::edit::type_at(project, target, path).ok()?;
    let field = info.reference?;
    let record = project
        .tables
        .get(&target.table)
        .and_then(|records| records.get(&target.key));
    let roles = record.map_or(field.roles.as_slice(), |record| field.roles_for(record));
    roles.iter().find_map(|role| match role {
        Role::Graphic(Some(_)) | Role::DollGraphic => Some(role.clone()),
        _ => None,
    })
}
