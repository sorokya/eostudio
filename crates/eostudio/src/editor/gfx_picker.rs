//! Smart graphic picker (M4.5 F4).
//!
//! Every schema field with a `graphic:<file>` or `doll_graphic` role gets a
//! "..." button that opens a searchable grid of that library's sheets or
//! graphics. Entries are previewed the way the record will use them (items as
//! their inventory icon, NPCs as their standing frame, spells as their icon or
//! effect frame, equipment doll graphics on a default character), and the
//! chosen value goes through the normal per-document edits and undo stack.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use bevel::{
    Anchors, BorderStyle, Button, Edit, FormId, Handle, Image, ImageList, Label, LinkLabel,
    ListItem, ListView, ListViewStyle, ModalResult, ScrollBox, Tooltip, Ui,
};
use eostudio::thumbs::{ThumbKey, ThumbService};
use eostudio_core::edit::{self, FieldPath};
use eostudio_core::gfx_lib::{self, GfxEntry, LibraryLayout, SheetKind};
use eostudio_core::gfx_usage::MapUsageCache;
use eostudio_core::project::{NativeFs, Project};
use eostudio_core::record::Value;
use eostudio_core::schema::Role;
use eostudio_render::EquipSlot;

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::gfx_doc::{self, GfxUsage};
use crate::gfx_preview;
use crate::msg::{GfxMsg, Msg};
use crate::shell::status;
use eostudio_egf::bitmap::{BitmapFormat, Rgba8Image, decode_dib};
use eostudio_egf::png::decode_png;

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
                    resources: entry.resources.clone(),
                };
                let image = gfx_preview::entry_full_image(source, &entry.file, &gfx_entry);
                self.images.insert(key, image.clone());
                image
            };
            if let Some(image) = image {
                tooltip = tooltip.image(image);
            }
        }
        Some(tooltip)
    }
}

/// One open picker dialog.
pub struct GfxPicker {
    pub form: FormId,
    pub list: Handle<ListView<Msg>>,
    #[allow(dead_code)]
    pub filter_edit: Handle<Edit<Msg>>,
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
    entries: Vec<PickerEntry>,
    visible: Vec<usize>,
    selected: Option<usize>,
    hovered: Option<usize>,
    images: ImageList,
    image_indices: HashMap<usize, usize>,
    tooltip_model: Arc<Mutex<PickerTooltipModel>>,
    filter: String,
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
        self.visible = (0..self.entries.len())
            .filter(|index| self.entry_matches(*index, &query))
            .collect();
        if self
            .selected
            .is_none_or(|index| !self.visible.contains(&index))
        {
            self.selected = self.visible.first().copied();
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
            ui[self.list].select(Some(row));
        } else {
            ui[self.list].select(None);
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

fn library_for_doll_slot(slot: EquipSlot) -> Option<SheetKind> {
    Some(match slot {
        EquipSlot::Weapon => SheetKind::Weapon,
        EquipSlot::Shield => SheetKind::Shield,
        EquipSlot::Armor => SheetKind::Armor,
        EquipSlot::Hat => SheetKind::Hat,
        EquipSlot::Boots => SheetKind::Boots,
    })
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
                    pair: None,
                    usage: usage_map.get(&entry.id).cloned().unwrap_or_default(),
                });
            }
            library_files = vec![file];
        }
        Role::DollGraphic => {
            let schema = project.schema(&target.table)?;
            let record = project.tables.get(&target.table)?.get(&target.key)?;
            let slot_field = schema
                .fields
                .iter()
                .find(|field| field.role(&Role::EquipSlot) || field.role(&Role::ItemType))?;
            let slot_name = match record.get(&slot_field.name)? {
                Value::Enum(name) => name.as_str(),
                _ => return None,
            };
            let slot = EquipSlot::from_item_type(slot_name)?;
            let kind = library_for_doll_slot(slot)?;
            let male_only = kind == SheetKind::Armor;
            let files: Vec<String> = if male_only {
                let male = crate::editor::record::item_gender_male(record, schema).unwrap_or(false);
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
    let title = match library_files.as_slice() {
        [file] => format!("Choose {}", project.gfx_display_name(file)),
        [first, ..] => {
            let name = project.gfx_display_name(first);
            let label = name
                .strip_prefix("Male ")
                .or_else(|| name.strip_prefix("Female "))
                .unwrap_or(&name)
                .to_owned();
            format!("Choose {label} graphic")
        }
        [] => "Choose graphic".to_owned(),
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
    }));
    let initial_selected = current_value
        .and_then(|value| entries.iter().position(|entry| entry.value == value))
        .or_else(|| (!entries.is_empty()).then_some(0));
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
        .size(picker_width, picker_height)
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
    form.add(
        Label::new("&Filter:")
            .show_accel_char(false)
            .bounds(12, 12, 54, 14)
            .anchors(Anchors::LEFT | Anchors::TOP),
    );
    let filter_width = (client_width - 68 - PICKER_MARGIN).clamp(120, 360);
    let filter_edit = form.add(
        Edit::new("")
            .hint("Filter by id or by a record using it")
            .bounds(68, 8, filter_width, 21)
            .anchors(Anchors::LEFT | Anchors::TOP | Anchors::RIGHT)
            .on_change(|text| Msg::Gfx(GfxMsg::PickerFilter(text))),
    );
    let list = form.add(
        ListView::new()
            .style(ListViewStyle::LargeIcon)
            .show_header(false)
            .hide_selection(false)
            .images(ImageList::new(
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
    // Focus the grid so the preselected cell draws the active selection
    // highlight; Enter on the grid keeps activating the selected cell (OK).
    form.ui().focus(list);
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
                resources: entry.resources.clone(),
            };
            let image = match &entry.pair {
                Some((other_file, other_resources)) => {
                    let other = GfxEntry {
                        id: entry.value,
                        resources: other_resources.clone(),
                    };
                    match (
                        gfx_preview::entry_thumbnail(project, source, &entry.file, &gfx_entry),
                        gfx_preview::entry_thumbnail(project, source, other_file, &other),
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
                None => gfx_preview::entry_thumbnail(project, source, &entry.file, &gfx_entry),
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
        ok_button,
        cancel_button,
        used_label,
        used_scroll,
        usage_links: Vec::new(),
        used_link_icons: Vec::new(),
        used_for: None,
        doc,
        path,
        entries,
        visible: Vec::new(),
        selected: initial_selected,
        hovered: None,
        images,
        image_indices,
        tooltip_model,
        filter: String::new(),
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
        match message {
            GfxMsg::OpenPicker { doc, path } => self.open_gfx_picker(ui, doc, path),
            GfxMsg::PickerFilter(text) => {
                if let Some(picker) = self.gfx_picker.as_mut() {
                    picker.filter = text;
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
            GfxMsg::PathChanged(text) => {
                if let Some(dialog) = self.gfx_dialog.as_mut() {
                    dialog.path = text;
                }
            }
            GfxMsg::PathResult(result) => self.finish_gfx_path_dialog(ui, result),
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
                let handled = gfx_doc::handle_message(
                    ui,
                    &mut self.documents,
                    project,
                    &source,
                    thumbs,
                    &other,
                );
                if !handled {
                    // Resource actions need mutable project access; handle them
                    // separately below.
                    if let GfxMsg::DocResourceAction { doc, action } = other {
                        self.handle_gfx_resource_action(ui, &doc, action);
                    }
                }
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
        self.apply_new_value(
            ui,
            &picker.doc,
            picker.path.clone(),
            Value::Int(i64::from(value)),
            false,
        );
    }

    fn open_gfx_picker(&mut self, ui: &mut Ui<Msg>, doc: DocKey, path: FieldPath) {
        if self.gfx_picker.is_some() {
            status::set_message(ui, self.status, "A graphic picker is already open");
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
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
        let picker = open_picker(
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
        );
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

    fn handle_gfx_resource_action(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        action: crate::msg::GfxResourceAction,
    ) {
        if self.open.is_none() {
            return;
        }
        let file = match doc {
            DocKey::Gfx(file) => file.clone(),
            _ => return,
        };
        let Some(entry_index) = self
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.gfx.as_ref())
            .and_then(|gfx| gfx.selected)
        else {
            status::set_message(ui, self.status, "Select a graphics entry first");
            return;
        };
        let entry = self
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.gfx.as_ref())
            .and_then(|gfx| gfx.entries.get(entry_index))
            .cloned();
        let Some(entry) = entry else {
            return;
        };
        let Some(resource) = entry.primary_resource(&file) else {
            status::set_message(ui, self.status, "The selected entry has no bitmap");
            return;
        };
        match action {
            crate::msg::GfxResourceAction::Remove => {
                let Some(removed) =
                    self.edit_project(|project, _| project.gfx_remove_bitmap(&file, resource))
                else {
                    return;
                };
                if removed {
                    self.tree_project_loaded(ui);
                    self.refresh_gfx_doc(ui, doc);
                    status::set_message(
                        ui,
                        self.status,
                        format!("Removed {file} resource {resource}"),
                    );
                } else {
                    status::set_message(ui, self.status, "Could not remove bitmap");
                }
            }
            crate::msg::GfxResourceAction::Export => {
                self.show_gfx_path_dialog(
                    ui,
                    "Export PNG",
                    format!("{file}-{resource}.png"),
                    doc.clone(),
                    action,
                );
            }
            crate::msg::GfxResourceAction::Replace => {
                self.show_gfx_path_dialog(ui, "Replace Bitmap", String::new(), doc.clone(), action);
            }
            crate::msg::GfxResourceAction::Add => {
                self.show_gfx_path_dialog(ui, "Add Bitmap", String::new(), doc.clone(), action);
            }
        }
    }

    fn finish_gfx_path_dialog(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(dialog) = self.gfx_dialog.take() else {
            return;
        };
        ui.close(dialog.form);
        if result != ModalResult::Ok {
            return;
        }
        let path = dialog.path.trim().to_owned();
        if path.is_empty() {
            status::set_message(ui, self.status, "No file path entered");
            return;
        }
        let DocKey::Gfx(file) = dialog.doc.clone() else {
            return;
        };
        match dialog.action {
            crate::msg::GfxResourceAction::Export => {
                let Some(resource) = self.selected_gfx_resource(&dialog.doc) else {
                    status::set_message(ui, self.status, "Select a graphics entry first");
                    return;
                };
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let root = open.path.to_string_lossy().into_owned();
                match open
                    .project
                    .gfx_png_bytes(&NativeFs, &root, &file, resource)
                {
                    Ok(bytes) => match std::fs::write(&path, bytes) {
                        Ok(()) => status::set_message(
                            ui,
                            self.status,
                            format!("Exported {file} resource {resource} to {path}"),
                        ),
                        Err(error) => status::set_message(
                            ui,
                            self.status,
                            format!("Could not write {path}: {error}"),
                        ),
                    },
                    Err(error) => status::set_message(
                        ui,
                        self.status,
                        format!("Could not read bitmap: {error}"),
                    ),
                }
            }
            crate::msg::GfxResourceAction::Replace => {
                let Some(resource) = self.selected_gfx_resource(&dialog.doc) else {
                    status::set_message(ui, self.status, "Select a graphics entry first");
                    return;
                };
                let bytes = match std::fs::read(&path) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        status::set_message(
                            ui,
                            self.status,
                            format!("Could not read {path}: {error}"),
                        );
                        return;
                    }
                };
                match decode_gfx_image(&bytes) {
                    Ok((image, format)) => {
                        let Some(result) = self.edit_project(|project, _| {
                            project.gfx_insert_image(&file, resource, &image, format)
                        }) else {
                            return;
                        };
                        if let Err(error) = result {
                            status::set_message(
                                ui,
                                self.status,
                                format!("Could not replace bitmap: {error}"),
                            );
                            return;
                        }
                        self.reload_after_graphics_edit(ui, &file);
                        status::set_message(
                            ui,
                            self.status,
                            format!("Replaced {file} resource {resource}"),
                        );
                    }
                    Err(error) => status::set_message(ui, self.status, error),
                }
            }
            crate::msg::GfxResourceAction::Add => {
                let bytes = match std::fs::read(&path) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        status::set_message(
                            ui,
                            self.status,
                            format!("Could not read {path}: {error}"),
                        );
                        return;
                    }
                };
                match decode_gfx_image(&bytes) {
                    Ok((image, format)) => {
                        let Some((resource, result)) = self.edit_project(|project, _| {
                            let resource = next_free_resource(project, &file);
                            let result = project.gfx_insert_image(&file, resource, &image, format);
                            (resource, result)
                        }) else {
                            return;
                        };
                        if let Err(error) = result {
                            status::set_message(
                                ui,
                                self.status,
                                format!("Could not add bitmap: {error}"),
                            );
                            return;
                        }
                        self.reload_after_graphics_edit(ui, &file);
                        status::set_message(
                            ui,
                            self.status,
                            format!("Added {file} resource {resource}"),
                        );
                    }
                    Err(error) => status::set_message(ui, self.status, error),
                }
            }
            crate::msg::GfxResourceAction::Remove => {}
        }
    }

    fn selected_gfx_resource(&self, doc: &DocKey) -> Option<u32> {
        let DocKey::Gfx(file) = doc else {
            return None;
        };
        let document = self
            .documents
            .iter()
            .find(|document| &document.key == doc)?;
        let gfx = document.gfx.as_ref()?;
        let entry = gfx.entries.get(gfx.selected?)?;
        entry.primary_resource(file)
    }

    fn reload_after_graphics_edit(&mut self, ui: &mut Ui<Msg>, file: &str) {
        self.tree_project_loaded(ui);
        let doc = DocKey::Gfx(file.to_owned());
        self.refresh_gfx_doc(ui, &doc);
    }

    fn show_gfx_path_dialog(
        &mut self,
        ui: &mut Ui<Msg>,
        caption: &str,
        initial: String,
        doc: DocKey,
        action: crate::msg::GfxResourceAction,
    ) {
        let mut form = ui
            .form()
            .caption(caption)
            .size(460, 140)
            .border(BorderStyle::Dialog)
            .modal(self.form)
            .centered()
            .on_result(|result| Msg::Gfx(GfxMsg::PathResult(result)));
        let form_id = form.id();
        self.gfx_dialog = Some(GfxDialog {
            form: form_id,
            doc,
            action,
            path: initial.clone(),
        });
        form.add(
            Label::new("&File path (PNG or BMP):")
                .show_accel_char(false)
                .bounds(12, 12, 180, 14),
        );
        let edit = form.add(
            Edit::new(initial)
                .bounds(12, 30, 436, 21)
                .on_change(|text| Msg::Gfx(GfxMsg::PathChanged(text))),
        );
        form.ui().focus(edit);
        form.add(
            Button::new("&OK")
                .default(true)
                .modal_result(ModalResult::Ok)
                .bounds(288, 92, 75, 23),
        );
        form.add(
            Button::new("Cancel")
                .cancel(true)
                .modal_result(ModalResult::Cancel)
                .bounds(372, 92, 75, 23),
        );
    }
}

/// Dialog state for add/replace/export.
pub struct GfxDialog {
    pub form: FormId,
    pub doc: DocKey,
    pub action: crate::msg::GfxResourceAction,
    pub path: String,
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

fn decode_gfx_image(bytes: &[u8]) -> Result<(Rgba8Image, BitmapFormat), String> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        decode_png(bytes)
            .map(|image| (image, BitmapFormat::default_new()))
            .map_err(|error| format!("Could not decode PNG: {error}"))
    } else if bytes.starts_with(b"BM") && bytes.len() > 54 {
        decode_dib(&bytes[14..]).map_err(|error| format!("Could not decode BMP: {error}"))
    } else {
        Err("The file is neither a PNG nor a BMP image".to_owned())
    }
}

fn next_free_resource(project: &Project, file: &str) -> u32 {
    let ids = project.gfx_ids(file);
    match gfx_lib::library_info(file).map(|info| info.layout) {
        Some(LibraryLayout::Sheets(_)) | Some(LibraryLayout::OffsetResources { .. }) => {
            let entries = gfx_lib::group_entries(file, &ids);
            let next_id = entries.last().map_or(1, |entry| entry.id.saturating_add(1));
            gfx_lib::entry_resources(file, next_id)
                .into_iter()
                .next()
                .unwrap_or(101)
        }
        _ => ids.last().map_or(101, |id| id.saturating_add(1)).max(101),
    }
}

fn edit_role(
    project: &Project,
    target: &eostudio_core::edit::RecordRef,
    path: &FieldPath,
) -> Option<Role> {
    let info = eostudio_core::edit::type_at(project, target, path).ok()?;
    let field = info.reference?;
    field.roles.iter().find_map(|role| match role {
        Role::Graphic(Some(_)) | Role::DollGraphic => Some(role.clone()),
        _ => None,
    })
}
