//! Graphics library documents (M4.5 F4).
//!
//! Opening a `DocKey::Gfx(file)` shows a searchable icon grid of the
//! library's sheets or resources, with ids, thumbnails and the records using
//! each entry, plus a detail pane with the client-faithful preview: NPC
//! actions, paperdoll sheets on a default character, looping spell effects,
//! map item icon/ground pairs and static tile/object bitmaps.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use bevel::{
    Align, Bevel, Button, ComboBox, ComboStyle, DockHost, DockPanel, Edit, Handle, Image,
    ImageList, Label, ListItem, ListView, ListViewStyle, Panel, Tooltip, Ui, Viewport,
};
use eostudio_core::gfx_lib::{self, GfxEntry, LibraryLayout, SheetKind};
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::Role;
use eostudio_render::gpu::SceneViewport;
use eostudio_render::{
    CharacterAction, Clock, Direction, NpcAction, Scene, effect_timing, npc_frame_for,
};

use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::gfx_preview;
use crate::msg::{GfxMsg, Msg};

pub const GFX_PREVIEW_SIZE: (i32, i32) = (220, 200);
pub const GFX_THUMB_SIZE: u32 = crate::gfx_preview::THUMBNAIL_CELL;

/// What kind of preview a graphics library needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GfxDocKind {
    Npc,
    Paperdoll(SheetKind),
    Effect,
    MapItem,
    Icons,
    Static,
}

impl GfxDocKind {
    pub fn for_library(file: &str) -> Self {
        match gfx_lib::library_info(file).map(|info| info.layout) {
            Some(LibraryLayout::Sheets(SheetKind::Npc)) => Self::Npc,
            Some(LibraryLayout::Sheets(kind)) if gfx_lib::paperdoll_slot(file) == Some(kind) => {
                Self::Paperdoll(kind)
            }
            Some(LibraryLayout::Sheets(SheetKind::Effect)) => Self::Effect,
            Some(LibraryLayout::Sheets(SheetKind::MapItem)) => Self::MapItem,
            Some(LibraryLayout::OffsetResources { .. }) => Self::Icons,
            _ => Self::Static,
        }
    }
}

/// One record that uses a graphics entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxUsage {
    pub table: String,
    pub key: String,
    pub name: String,
}

/// Shared state for graphics-document row tooltips (`ListView::tooltip_for`):
/// the full-size frame and records using each entry, decoded lazily and cached.
#[derive(Debug)]
struct GfxDocTooltipModel {
    file: String,
    display_name: String,
    entries: Vec<GfxEntry>,
    usage: Vec<Vec<GfxUsage>>,
    visible: Vec<usize>,
    source: AppBitmapSource,
    images: HashMap<u32, Option<Image>>,
}

impl GfxDocTooltipModel {
    fn tooltip(&mut self, row: usize) -> Option<Tooltip> {
        let entry_index = *self.visible.get(row)?;
        let entry = self.entries.get(entry_index)?.clone();
        let used = usage_summary(self.usage.get(entry_index).map_or(&[], Vec::as_slice));
        let mut tooltip = Tooltip::new(format!(
            "{} #{}\nUsed by: {used}",
            self.display_name, entry.id
        ));
        let image = if let Some(cached) = self.images.get(&entry.id) {
            cached.clone()
        } else {
            let image = gfx_preview::entry_full_image(&self.source, &self.file, &entry);
            self.images.insert(entry.id, image.clone());
            image
        };
        if let Some(image) = image {
            tooltip = tooltip.image(image);
        }
        Some(tooltip)
    }
}

/// A graphics library document's state.
#[derive(Debug)]
pub struct GfxDocument {
    pub file: String,
    pub kind: GfxDocKind,
    pub entries: Vec<GfxEntry>,
    /// Records using each entry, aligned with `entries`.
    pub usage: Vec<Vec<GfxUsage>>,
    /// Entry indices currently passing the filter.
    pub visible: Vec<usize>,
    /// Selected entry index (into `entries`), not the filtered row.
    pub selected: Option<usize>,
    pub filter: String,
    #[allow(dead_code)]
    pub search: Handle<Edit<Msg>>,
    pub list: Handle<ListView<Msg>>,
    pub preview: Handle<Viewport<Msg, SceneViewport>>,
    pub info: Handle<Label>,
    pub used_by: Handle<Label>,
    pub direction_label: Handle<Label>,
    pub direction_buttons: [Handle<Button<Msg>>; 4],
    pub action_combo: Handle<ComboBox<Msg>>,
    pub animate_button: Handle<Button<Msg>>,
    pub play_button: Handle<Button<Msg>>,
    pub loop_button: Handle<Button<Msg>>,
    pub images: ImageList,
    pub image_indices: HashMap<u32, usize>,
    tooltip_model: Arc<Mutex<GfxDocTooltipModel>>,
    pub direction: Direction,
    pub npc_action: NpcAction,
    pub character_action: CharacterAction,
    pub animate: bool,
    pub playing: bool,
    pub looping: bool,
    pub clock: Clock,
}

/// Builds a graphics library document panel and its state.
pub fn build_gfx_document(
    ui: &mut Ui<Msg>,
    dock: Handle<DockHost<Msg>>,
    file: &str,
    project: &Project,
    source: &AppBitmapSource,
) -> (Handle<DockPanel>, GfxDocument) {
    let title = project.gfx_display_name(file);
    let doc_key = DocKey::Gfx(file.to_owned());
    let panel_id = doc_key.panel_id();
    let content = Panel::new().bevel_outer(Bevel::None);
    let (panel, content) =
        ui.dock_document(dock, DockPanel::new(title.as_str()).id(panel_id), content);

    let toolbar = ui.add(
        content,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .align(Align::Top)
            .bounds(0, 0, 0, 32),
    );
    let search = ui.add(
        toolbar,
        Edit::new("")
            .hint("Filter by id or by a record using it")
            .bounds(6, 5, 190, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Gfx(GfxMsg::DocFilter {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    ui.add(
        toolbar,
        Label::new(format!(
            "{} \u{2014} graphics library",
            project.gfx_display_name(file)
        ))
        .show_accel_char(false)
        .bounds(204, 9, 320, 14),
    );

    // Resource actions apply to the selected entry's primary resource.
    for (index, (caption, action)) in [
        ("Add\u{2026}", crate::msg::GfxResourceAction::Add),
        ("Replace\u{2026}", crate::msg::GfxResourceAction::Replace),
        ("Remove", crate::msg::GfxResourceAction::Remove),
        ("Export PNG\u{2026}", crate::msg::GfxResourceAction::Export),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 6 + index as i32 * 78;
        ui.add(
            toolbar,
            Button::new(caption)
                .bounds(x, 38, 74, 21)
                .on_click(Msg::Gfx(GfxMsg::DocResourceAction {
                    doc: doc_key.clone(),
                    action,
                })),
        );
    }

    let kind = GfxDocKind::for_library(file);
    let ids = project.gfx_ids(file);
    let entries = gfx_lib::group_entries(file, &ids);
    let usage: Vec<Vec<GfxUsage>> = entries
        .iter()
        .map(|entry| records_using(project, file, entry.id))
        .collect();
    let tooltip_model = Arc::new(Mutex::new(GfxDocTooltipModel {
        file: file.to_owned(),
        display_name: project.gfx_display_name(file),
        entries: entries.clone(),
        usage: usage.clone(),
        visible: Vec::new(),
        source: source.clone(),
        images: HashMap::new(),
    }));

    let body = ui.add(
        content,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Client)
            .bounds(0, 0, 0, 0),
    );
    let list = ui.add(
        body,
        ListView::new()
            .style(ListViewStyle::LargeIcon)
            .show_header(false)
            .images(ImageList::new(GFX_THUMB_SIZE, GFX_THUMB_SIZE))
            .align(Align::Left)
            .bounds(0, 0, 360, 0)
            .tooltip_for({
                let model = tooltip_model.clone();
                move |row| {
                    let mut model = model
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    model.tooltip(row)
                }
            })
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    if let Some(row) = row {
                        Msg::Gfx(GfxMsg::DocSelect {
                            doc: doc.clone(),
                            row,
                        })
                    } else {
                        Msg::Gfx(GfxMsg::DocSelect {
                            doc: doc.clone(),
                            row: usize::MAX,
                        })
                    }
                }
            }),
    );
    let detail = ui.add(
        body,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Client)
            .bounds(0, 0, 0, 0),
    );
    let preview = ui.add(
        detail,
        Viewport::new(SceneViewport::new(source.clone()))
            .bounds(10, 10, GFX_PREVIEW_SIZE.0, GFX_PREVIEW_SIZE.1)
            .animate(true)
            .on_frame({
                let doc = doc_key.clone();
                move |since| {
                    Msg::Gfx(GfxMsg::DocFrame {
                        doc: doc.clone(),
                        since,
                    })
                }
            }),
    );
    let direction_label = ui.add(
        detail,
        Label::new("Direction:")
            .show_accel_char(false)
            .bounds(244, 12, 70, 14),
    );
    let mut direction_vec = Vec::with_capacity(4);
    for (index, direction) in Direction::ALL.iter().enumerate() {
        let caption = match direction {
            Direction::Down => "Down",
            Direction::Left => "Left",
            Direction::Up => "Up",
            Direction::Right => "Right",
        };
        let button = ui.add(
            detail,
            Button::new(caption)
                .bounds(
                    244 + (index % 2) as i32 * 76,
                    30 + (index / 2) as i32 * 24,
                    72,
                    21,
                )
                .on_click(Msg::Gfx(GfxMsg::DocDirection {
                    doc: doc_key.clone(),
                    direction: *direction,
                })),
        );
        direction_vec.push(button);
    }
    let direction_buttons: [Handle<Button<Msg>>; 4] = direction_vec
        .try_into()
        .unwrap_or_else(|_| unreachable!("four direction buttons"));
    ui.add(
        detail,
        Label::new("Action:")
            .show_accel_char(false)
            .bounds(244, 84, 70, 14),
    );
    let action_combo = ui.add(
        detail,
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(["Stand", "Walk", "Attack"])
            .selected(0)
            .bounds(244, 100, 150, 21)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Gfx(GfxMsg::DocAction {
                        doc: doc.clone(),
                        row: row.unwrap_or(0),
                    })
                }
            }),
    );
    let animate_button = ui.add(
        detail,
        Button::new("Animate")
            .toggle(true)
            .checked(true)
            .bounds(244, 128, 78, 21)
            .on_toggle({
                let doc = doc_key.clone();
                move |animate| {
                    Msg::Gfx(GfxMsg::DocAnimate {
                        doc: doc.clone(),
                        animate,
                    })
                }
            }),
    );
    let play_button = ui.add(
        detail,
        Button::new("Play")
            .toggle(true)
            .checked(true)
            .bounds(244, 156, 66, 21)
            .on_toggle({
                let doc = doc_key.clone();
                move |playing| {
                    Msg::Gfx(GfxMsg::DocPlay {
                        doc: doc.clone(),
                        playing,
                    })
                }
            }),
    );
    let loop_button = ui.add(
        detail,
        Button::new("Loop")
            .toggle(true)
            .checked(true)
            .bounds(316, 156, 66, 21)
            .on_toggle({
                let doc = doc_key.clone();
                move |looping| {
                    Msg::Gfx(GfxMsg::DocLoop {
                        doc: doc.clone(),
                        looping,
                    })
                }
            }),
    );
    let info = ui.add(
        detail,
        Label::new("")
            .show_accel_char(false)
            .bounds(10, 222, 420, 14),
    );
    let used_by = ui.add(
        detail,
        Label::new("")
            .show_accel_char(false)
            .bounds(10, 242, 420, 60),
    );

    let mut images = ImageList::new(GFX_THUMB_SIZE, GFX_THUMB_SIZE);
    let mut image_indices = HashMap::new();
    for entry in &entries {
        if let Some(image) = gfx_preview::entry_thumbnail(project, source, file, entry) {
            let index = images.push(image);
            image_indices.insert(entry.id, index);
        }
    }

    let mut document = GfxDocument {
        file: file.to_owned(),
        kind,
        entries,
        usage,
        visible: Vec::new(),
        selected: None,
        filter: String::new(),
        search,
        list,
        preview,
        info,
        used_by,
        direction_label,
        direction_buttons,
        action_combo,
        animate_button,
        play_button,
        loop_button,
        images,
        image_indices,
        tooltip_model,
        direction: Direction::Down,
        npc_action: NpcAction::Stand,
        character_action: CharacterAction::Stand,
        animate: true,
        playing: true,
        looping: true,
        clock: Clock::default(),
    };
    ui[document.list].set_images(document.images.clone());
    document.selected = (!document.entries.is_empty()).then_some(0);
    refresh_list(ui, &mut document);
    refresh_document(ui, &mut document, project, source);
    (panel, document)
}

fn list_items(document: &GfxDocument) -> Vec<ListItem> {
    document
        .visible
        .iter()
        .map(|&entry_index| {
            let entry = &document.entries[entry_index];
            let id = entry.id;
            let mut caption = gfx_lib::entry_label(id);
            let used = document.usage[entry_index].len();
            if used > 0 {
                caption.push_str(&format!(" \u{00b7} {used}"));
            }
            match document.image_indices.get(&id) {
                Some(index) => ListItem::new(caption).image(*index),
                None => ListItem::new(caption),
            }
        })
        .collect()
}

fn entry_matches(document: &GfxDocument, entry_index: usize, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let entry = &document.entries[entry_index];
    if entry.id.to_string().contains(query) || format!("#{}", entry.id).contains(query) {
        return true;
    }
    document.usage[entry_index].iter().any(|usage| {
        usage.name.to_lowercase().contains(query)
            || usage.key.to_lowercase().contains(query)
            || usage.table.to_lowercase().contains(query)
    })
}

/// Recomputes the filtered row list and selection after a filter edit.
pub fn refresh_list(ui: &mut Ui<Msg>, document: &mut GfxDocument) {
    let query = document.filter.trim().to_lowercase();
    document.visible = (0..document.entries.len())
        .filter(|index| entry_matches(document, *index, &query))
        .collect();
    let selected_entry = document
        .selected
        .filter(|index| *index < document.entries.len());
    if selected_entry.is_none_or(|index| !document.visible.contains(&index)) {
        document.selected = document.visible.first().copied();
    }
    if let Ok(mut model) = document.tooltip_model.lock() {
        model.visible = document.visible.clone();
    }
    ui[document.list].set_items(list_items(document));
    if let Some(selected) = document.selected
        && let Some(row) = document.visible.iter().position(|index| *index == selected)
    {
        ui[document.list].select(Some(row));
    } else {
        ui[document.list].select(None);
    }
}

fn sync_controls(ui: &mut Ui<Msg>, document: &GfxDocument) {
    let kind = document.kind;
    let show_player = matches!(kind, GfxDocKind::Npc | GfxDocKind::Paperdoll(_));
    let show_effect = kind == GfxDocKind::Effect;
    ui[document.direction_label].set_visible(show_player);
    for button in document.direction_buttons {
        ui[button].set_visible(show_player);
    }
    ui[document.action_combo].set_visible(show_player);
    ui[document.animate_button].set_visible(show_player);
    ui[document.play_button].set_visible(show_effect);
    ui[document.loop_button].set_visible(show_effect);
    if show_player {
        match kind {
            GfxDocKind::Npc => {
                ui[document.action_combo].set_items(["Stand", "Walk", "Attack"]);
                let row = match document.npc_action {
                    NpcAction::Walk => 1,
                    NpcAction::Attack | NpcAction::AltAttack => 2,
                    NpcAction::Stand => 0,
                };
                ui[document.action_combo].select(Some(row));
            }
            GfxDocKind::Paperdoll(_) => {
                ui[document.action_combo].set_items(["Stand", "Walk", "Attack", "Cast"]);
                let row = match document.character_action {
                    CharacterAction::Walk => 1,
                    CharacterAction::Attack | CharacterAction::Ranged => 2,
                    CharacterAction::Cast => 3,
                    _ => 0,
                };
                ui[document.action_combo].select(Some(row));
            }
            _ => {}
        }
    }
    ui[document.animate_button].set_checked(document.animate);
    ui[document.play_button].set_checked(document.playing);
    ui[document.loop_button].set_checked(document.looping);
}

fn npc_frame(document: &GfxDocument, graphic: i64) -> u8 {
    if !document.animate {
        return 0;
    }
    match document.npc_action {
        NpcAction::Stand => {
            npc_frame_for(document.clock, graphic, NpcAction::Stand, 0).unwrap_or(0)
        }
        NpcAction::Walk | NpcAction::Attack | NpcAction::AltAttack => {
            (document.clock.animate_passes() % 4) as u8
        }
    }
}

fn character_frame(document: &GfxDocument) -> u8 {
    if !document.animate {
        return 0;
    }
    match document.character_action {
        CharacterAction::Stand | CharacterAction::SitFloor | CharacterAction::SitChair => 0,
        CharacterAction::Walk => (document.clock.animate_passes() % 4) as u8,
        CharacterAction::Attack | CharacterAction::Ranged => {
            (document.clock.animate_passes() % 4) as u8
        }
        CharacterAction::Cast => (document.clock.animate_passes() % 4) as u8,
    }
}

fn effect_frame(document: &GfxDocument, graphic: i64) -> u32 {
    if graphic <= 0 {
        return 0;
    }
    let Ok(effect_id) = u8::try_from(graphic - 1) else {
        return 0;
    };
    let Some(timing) = effect_timing(effect_id) else {
        return 0;
    };
    let frames = u64::from(timing.frames.max(1));
    let total = frames.saturating_mul(u64::from(timing.loops.max(1)));
    let passes = document.clock.animate_passes();
    if document.looping {
        (passes % frames) as u32
    } else if passes >= total {
        ((total - 1) % frames) as u32
    } else {
        (passes % frames) as u32
    }
}

/// Rebuilds the detail pane preview and labels from the current selection.
pub fn refresh_document(
    ui: &mut Ui<Msg>,
    document: &mut GfxDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    sync_controls(ui, document);
    let Some(entry_index) = document
        .selected
        .filter(|index| *index < document.entries.len())
    else {
        ui[document.info].set_caption("No entries match the filter");
        ui[document.used_by].set_caption("");
        let animating = false;
        ui[document.preview].set_animating(animating);
        ui[document.preview]
            .renderer_mut()
            .set_scene(Scene::new(), eostudio_render::Camera::identity());
        return;
    };
    let entry = document.entries[entry_index].clone();
    let graphic = i64::from(entry.id);
    let resources: Vec<String> = entry.resources.iter().take(8).map(u32::to_string).collect();
    let more = if entry.resources.len() > 8 {
        " \u{2026}"
    } else {
        ""
    };
    let kind_label = match gfx_lib::library_info(&document.file).map(|info| info.layout) {
        Some(LibraryLayout::Sheets(_)) => "sheet",
        Some(LibraryLayout::OffsetResources { .. }) => "icon",
        _ => "resource",
    };
    ui[document.info].set_caption(format!(
        "{} {} #{} \u{00b7} resources {}{}",
        project.gfx_display_name(&document.file),
        kind_label,
        entry.id,
        resources.join(", "),
        more
    ));
    let used_by = &document.usage[entry_index];
    let used_text = if used_by.is_empty() {
        "Used by: (no records)".to_owned()
    } else {
        let names: Vec<String> = used_by
            .iter()
            .take(12)
            .map(|usage| format!("{} {}", usage.name, usage.key))
            .collect();
        let more = if used_by.len() > 12 { " \u{2026}" } else { "" };
        format!("Used by: {}{}", names.join(", "), more)
    };
    ui[document.used_by].set_caption(used_text);

    let (frame, effect_frame, animating) = match document.kind {
        GfxDocKind::Npc => (npc_frame(document, graphic), 0, document.animate),
        GfxDocKind::Paperdoll(_) => (character_frame(document), 0, document.animate),
        GfxDocKind::Effect => {
            let frame = effect_frame(document, graphic);
            let playing = document.playing;
            if !playing || !document.looping {
                let total = u8::try_from(graphic - 1)
                    .ok()
                    .and_then(effect_timing)
                    .map(|timing| u64::from(timing.frames.max(1)) * u64::from(timing.loops.max(1)))
                    .unwrap_or(0);
                if !document.looping && document.clock.animate_passes() >= total {
                    document.playing = false;
                }
            }
            (0, frame, document.playing)
        }
        GfxDocKind::MapItem | GfxDocKind::Icons | GfxDocKind::Static => (0, 0, false),
    };
    let scene = gfx_preview::entry_preview_scene(
        project,
        source,
        &document.file,
        &entry,
        document.direction,
        document.npc_action,
        document.character_action,
        frame,
        effect_frame,
    )
    .unwrap_or_default();
    ui[document.preview]
        .renderer_mut()
        .set_scene(scene, eostudio_render::Camera::identity());
    if ui[document.preview].is_animating() != animating {
        ui[document.preview].set_animating(animating);
    }
}

/// Handles one graphics-document message. Returns whether the message belonged
/// to an open graphics document.
pub fn handle_message(
    ui: &mut Ui<Msg>,
    documents: &mut [crate::documents::Document],
    project: &Project,
    source: &AppBitmapSource,
    message: &GfxMsg,
) -> bool {
    let Some(doc_key) = message.doc() else {
        return false;
    };
    let Some(document) = documents
        .iter_mut()
        .find(|document| &document.key == doc_key)
        .and_then(|document| document.gfx.as_mut())
    else {
        return false;
    };
    match message {
        GfxMsg::DocFilter { text, .. } => {
            document.filter = text.clone();
            refresh_list(ui, document);
            refresh_document(ui, document, project, source);
        }
        GfxMsg::DocSelect { row, .. } => {
            if *row == usize::MAX {
                document.selected = None;
            } else if let Some(entry) = document.visible.get(*row) {
                document.selected = Some(*entry);
                document.clock = Clock::default();
            }
            refresh_document(ui, document, project, source);
        }
        GfxMsg::DocDirection { direction, .. } => {
            document.direction = *direction;
            refresh_document(ui, document, project, source);
        }
        GfxMsg::DocAction { row, .. } => match document.kind {
            GfxDocKind::Npc => {
                document.npc_action = match row {
                    1 => NpcAction::Walk,
                    2 => NpcAction::Attack,
                    _ => NpcAction::Stand,
                };
                document.clock = Clock::default();
                refresh_document(ui, document, project, source);
            }
            GfxDocKind::Paperdoll(_) => {
                document.character_action = match row {
                    1 => CharacterAction::Walk,
                    2 => CharacterAction::Attack,
                    3 => CharacterAction::Cast,
                    _ => CharacterAction::Stand,
                };
                document.clock = Clock::default();
                refresh_document(ui, document, project, source);
            }
            _ => {}
        },
        GfxMsg::DocAnimate { animate, .. } => {
            document.animate = *animate;
            ui[document.animate_button].set_checked(*animate);
            refresh_document(ui, document, project, source);
        }
        GfxMsg::DocPlay { playing, .. } => {
            document.playing = *playing;
            if *playing {
                document.clock = Clock::default();
            }
            ui[document.play_button].set_checked(*playing);
            refresh_document(ui, document, project, source);
        }
        GfxMsg::DocLoop { looping, .. } => {
            document.looping = *looping;
            ui[document.loop_button].set_checked(*looping);
            refresh_document(ui, document, project, source);
        }
        GfxMsg::DocFrame { since, .. } => {
            let active = match document.kind {
                GfxDocKind::Npc | GfxDocKind::Paperdoll(_) => document.animate,
                GfxDocKind::Effect => document.playing,
                _ => false,
            };
            if active {
                document.clock.advance_elapsed(*since);
                refresh_document(ui, document, project, source);
            }
        }
        _ => return false,
    }
    true
}

/// Records using graphic value `value` in the given library, found purely by
/// schema roles (`graphic:<file>` and `doll_graphic`).
pub fn records_using(project: &Project, file: &str, value: u32) -> Vec<GfxUsage> {
    let mut out = Vec::new();
    let doll_kind = gfx_lib::paperdoll_slot(file);
    for (table, records) in &project.tables {
        let Some(schema) = project.schema(table) else {
            continue;
        };
        let name_field = schema.fields.iter().find(|field| field.role(&Role::Name));
        for (key, record) in records {
            let mut used = false;
            for field in &schema.fields {
                let role_matches = field.roles.iter().any(|role| match role {
                    Role::Graphic(Some(gfx_file)) => gfx_file == file,
                    Role::DollGraphic => doll_kind.is_some(),
                    _ => false,
                });
                if !role_matches {
                    continue;
                }
                let Some(Value::Int(raw)) = record.get(&field.name) else {
                    continue;
                };
                if *raw < 0 || *raw as u64 != u64::from(value) {
                    continue;
                }
                if doll_kind.is_some() && !item_slot_matches(schema, record, doll_kind) {
                    continue;
                }
                used = true;
                break;
            }
            if used {
                let name = name_field
                    .and_then(|field| record.get(&field.name))
                    .and_then(|value| match value {
                        Value::Str(text) if !text.trim().is_empty() => Some(text.clone()),
                        _ => None,
                    })
                    .unwrap_or_else(|| key.as_str().to_owned());
                out.push(GfxUsage {
                    table: table.clone(),
                    key: key.as_str().to_owned(),
                    name,
                });
            }
        }
    }
    out.sort_by(|left, right| {
        left.table
            .cmp(&right.table)
            .then_with(|| left.key.cmp(&right.key))
    });
    out
}

fn item_slot_matches(
    schema: &eostudio_core::schema::Schema,
    record: &Record,
    doll_kind: Option<SheetKind>,
) -> bool {
    let Some(kind) = doll_kind else {
        return false;
    };
    let Some(field) = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::EquipSlot) || field.role(&Role::ItemType))
    else {
        return false;
    };
    let Some(Value::Enum(slot_name)) = record.get(&field.name) else {
        return false;
    };
    matches!(
        (kind, slot_name.as_str()),
        (SheetKind::Hat, "Hat")
            | (SheetKind::Boots, "Boots")
            | (SheetKind::Armor, "Armor")
            | (SheetKind::Weapon, "Weapon")
            | (SheetKind::Shield, "Shield")
    )
}

/// A quick summary used by the graphics document and pickers.
pub fn usage_summary(usage: &[GfxUsage]) -> String {
    if usage.is_empty() {
        "(not used by any record)".to_owned()
    } else {
        usage
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Builds a map from graphics values to the records using them, for pickers.
pub fn usage_map(project: &Project, file: &str) -> BTreeMap<u32, Vec<GfxUsage>> {
    let ids = project.gfx_ids(file);
    let entries = gfx_lib::group_entries(file, &ids);
    let mut map = BTreeMap::new();
    for entry in entries {
        let usage = records_using(project, file, entry.id);
        if !usage.is_empty() {
            map.insert(entry.id, usage);
        }
    }
    map
}
