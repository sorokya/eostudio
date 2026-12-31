//! Graphics library documents (M4.5 F4).
//!
//! Opening a `DocKey::Gfx(file)` shows a searchable icon grid of the
//! library's sheets or resources, with ids, thumbnails and the records using
//! each entry, plus a detail pane with the client-faithful preview: NPC
//! actions, paperdoll sheets on a default character, looping spell effects,
//! map item icon/ground pairs and static tile/object bitmaps.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use bevel::{
    Align, Anchors, Bevel, Button, ComboBox, ComboStyle, DockHost, DockPanel, Edit, Handle, Image,
    ImageList, ImageView, Label, LinkLabel, ListItem, ListView, ListViewStyle, MouseKind, Panel,
    Point, ScrollBox, Tooltip, Ui, Viewport,
};
use eostudio::thumbs::{ThumbKey, ThumbService, ThumbSize, record_icon};
use eostudio_core::gfx_frames::PreviewWeapon;
use eostudio_core::gfx_lib::{self, GfxEntry, LibraryLayout, SheetKind};
use eostudio_core::gfx_usage::{self, MapUsageCache, MapUsageIndex};
use eostudio_core::index::Source;
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::Role;
use eostudio_render::gpu::SceneViewport;
use eostudio_render::{
    BitmapRef, BitmapSource, CharacterAction, Clock, Direction, Gender, NpcAction, Scene,
    effect_timing_with, npc_frame_for_with,
};

use crate::bitmap_source::AppBitmapSource;
use crate::client_view::{
    self, ClientSubject, ClientToolbar, ClientView, ClientViewEvent, EffectTarget,
};
use crate::documents::{DocKey, Document};
use crate::gfx_preview;
use crate::iso_stage;
use crate::msg::{EditorMsg, GfxMsg, Msg};
use eostudio::table_icons::table_icon;

pub const GFX_PREVIEW_SIZE: (i32, i32) = (220, 200);
pub const GFX_THUMB_SIZE: u32 = crate::gfx_preview::THUMBNAIL_CELL;
/// Large-icon grid cell size for 64 px graphics thumbnails: tall enough for a
/// full caption line in every theme, and wide enough for long names.
pub(crate) const GFX_CELL_WIDTH: i32 = 96;
pub(crate) const GFX_CELL_HEIGHT: i32 = 96;
/// Large-icon grid cell size for 48 px pictures in choosers.
pub(crate) const GFX_SMALL_CELL_WIDTH: i32 = 96;
pub(crate) const GFX_SMALL_CELL_HEIGHT: i32 = 88;
/// Fixed width of the details column; the thumbnail grid takes the rest of
/// the window so it gains columns at large sizes.
pub const GFX_DETAIL_WIDTH: i32 = 440;

/// What kind of preview a graphics library needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GfxDocKind {
    Npc,
    Paperdoll(SheetKind),
    Bodies,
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
            Some(LibraryLayout::CharacterBodies) => Self::Bodies,
            Some(LibraryLayout::Sheets(SheetKind::Effect)) => Self::Effect,
            Some(LibraryLayout::Sheets(SheetKind::MapItem)) => Self::MapItem,
            Some(LibraryLayout::OffsetResources { .. }) => Self::Icons,
            _ => Self::Static,
        }
    }
}

/// One record or map that uses a graphics entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxUsage {
    pub table: String,
    pub key: Key,
    pub name: String,
    /// First row-major map tile for map layer usages (`table == "maps"`).
    pub position: Option<(i32, i32)>,
}

impl GfxUsage {
    /// The link text: the record/map name, plus the first tile for maps.
    pub fn label(&self) -> String {
        match self.position {
            Some((x, y)) => format!("{} ({x}, {y})", self.name),
            None => self.name.clone(),
        }
    }

    /// The source record for a non-map usage.
    pub fn record_source(&self) -> Option<Source> {
        (self.table != "maps").then(|| Source::Record {
            table: self.table.clone(),
            key: self.key.clone(),
        })
    }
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
            tooltip = tooltip.with_image(image);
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
    /// Last observed size of the details pane.
    pub detail_size: (i32, i32),
    pub detail: Handle<Panel>,
    /// Last observed width of the document body (for the adaptive right column).
    pub body_width: i32,
    pub detail_width: i32,
    /// Standalone interface preview (`gfx001`/`gfx002`) drawn unkeyed on an
    /// opaque black background instead of the scene viewport.
    pub image_preview: Option<Handle<ImageView>>,
    pub info: Handle<Label>,
    pub used_by: Handle<Panel>,
    pub used_by_heading: Handle<Label>,
    pub used_by_scroll: Handle<ScrollBox>,
    pub used_by_empty: Handle<Label>,
    pub client_drawing: Option<crate::client_drawing::ClientDrawingPanel>,
    pub usage_links: Vec<Handle<LinkLabel<Msg>>>,
    pub(crate) usage_link_icons: Vec<(Handle<LinkLabel<Msg>>, ThumbKey)>,
    pub(crate) usage_links_for: Option<usize>,
    pub direction_label: Handle<Label>,
    pub direction_buttons: [Handle<Button<Msg>>; 4],
    pub action_label: Handle<Label>,
    pub action_combo: Handle<ComboBox<Msg>>,
    pub gender_label: Handle<Label>,
    pub gender_combo: Handle<ComboBox<Msg>>,
    pub resources_button: Handle<Button<Msg>>,
    pub animate_button: Handle<Button<Msg>>,
    pub play_button: Handle<Button<Msg>>,
    pub loop_button: Handle<Button<Msg>>,
    pub images: ImageList,
    /// Every entry's reserved image-list slot (blank until its thumbnail arrives).
    pub image_slots: HashMap<u32, usize>,
    /// Entries whose thumbnails have arrived (by entry id -> image index).
    pub image_indices: HashMap<u32, usize>,
    tooltip_model: Arc<Mutex<GfxDocTooltipModel>>,
    /// Most common real ground tile for `gfx008`–`gfx024` previews.
    pub iso_ground: Option<BitmapRef>,
    pub direction: Direction,
    pub npc_action: NpcAction,
    pub character_action: CharacterAction,
    /// Character-body preview gender (`false` female, `true` male).
    pub male: bool,
    /// Character-body raw bitmap view.
    pub resources_mode: bool,
    /// Skins present in `gfx008`'s `StandSheet` (rows = height / 58).
    pub body_skins: u32,
    /// Spell icon preview hover (shows the client's frame 1).
    pub preview_hovered: bool,
    /// User pan/zoom on the scene preview (resets when another entry is selected).
    pub preview_view: crate::preview_view::PreviewView,
    /// Last scroll band observed for the grid (to avoid bevel's band/item
    /// confusion on selection scrolling).
    pub top_band: usize,
    pub animate: bool,
    pub playing: bool,
    pub looping: bool,
    pub clock: Clock,
    pub client_state: ClientView,
    pub client_toolbar: Option<ClientToolbar<Msg>>,
    pub effect_target_label: Option<Handle<Label>>,
    pub effect_target_combo: Option<Handle<ComboBox<Msg>>>,
    pub effect_target: EffectTarget,
    synced_controls: Option<SyncedControls>,
}

/// Controls whose value can change without the document state changing; the
/// animation timer runs `sync_controls` constantly, so only real changes are
/// pushed into the widgets (never resetting the action combo every frame).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SyncedControls {
    kind: GfxDocKind,
    action_row: Option<usize>,
    gender_male: bool,
    direction: Direction,
    animate: bool,
    playing: bool,
    looping: bool,
    resources_mode: bool,
}

/// Reserves one image-list slot per entry immediately (so the grid shows at
/// once) and asks the background thumbnail service for each picture; cached
/// thumbnails are inserted right away and the rest arrive via `ThumbReady`.
fn placeholder_thumbnails(
    _project: &Project,
    file: &str,
    entries: &[GfxEntry],
    thumbs: Option<&ThumbService>,
) -> (ImageList, HashMap<u32, usize>, HashMap<u32, usize>) {
    let mut images = ImageList::new(GFX_THUMB_SIZE, GFX_THUMB_SIZE);
    let blank = Image::from_rgba(
        GFX_THUMB_SIZE,
        GFX_THUMB_SIZE,
        vec![0; (GFX_THUMB_SIZE * GFX_THUMB_SIZE * 4) as usize],
    )
    .expect("blank thumbnail");
    let mut image_slots = HashMap::with_capacity(entries.len());
    let mut image_indices = HashMap::new();
    for entry in entries {
        let slot = images.push(blank.clone());
        image_slots.insert(entry.id, slot);
    }
    if let Some(thumbs) = thumbs {
        for entry in entries {
            if let Some(image) = thumbs.request_entry(file, entry, ThumbSize::Large64) {
                if let Some(&slot) = image_slots.get(&entry.id) {
                    images.set(slot, image);
                }
                if let Some(&slot) = image_slots.get(&entry.id) {
                    image_indices.insert(entry.id, slot);
                }
            }
        }
    }
    (images, image_slots, image_indices)
}

/// Builds a graphics library document panel and its state.
#[allow(clippy::too_many_arguments)]
pub fn build_gfx_document(
    ui: &mut Ui<Msg>,
    dock: Handle<DockHost<Msg>>,
    file: &str,
    project: &Project,
    source: &AppBitmapSource,
    thumbs: Option<&ThumbService>,
    map_usage: &mut MapUsageCache,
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
            .bounds(0, 0, 0, 68),
    );
    let search = ui.add(
        toolbar,
        Edit::new("")
            .with_placeholder("Filter\u{2026}")
            .with_accessible_name("Filter graphics")
            .with_hint("Filter by id or by a record using it")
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
    for (caption, action, x, width) in [
        (
            "Add Entry\u{2026}",
            crate::msg::GfxResourceAction::Add,
            6,
            96,
        ),
        (
            "Replace\u{2026}",
            crate::msg::GfxResourceAction::Replace,
            108,
            84,
        ),
        ("Remove", crate::msg::GfxResourceAction::Remove, 198, 72),
        (
            "Export\u{2026}",
            crate::msg::GfxResourceAction::Export,
            276,
            84,
        ),
        (
            "Paint\u{2026}",
            crate::msg::GfxResourceAction::Paint,
            366,
            84,
        ),
    ] {
        ui.add(
            toolbar,
            Button::new(caption)
                .bounds(x, 38, width, 21)
                .on_click(Msg::Gfx(GfxMsg::DocResourceAction {
                    doc: doc_key.clone(),
                    action,
                })),
        );
    }
    ui.add(
        toolbar,
        Button::new("Open Sheet")
            .with_hint("Open the selected graphic as a frame grid")
            .bounds(462, 38, 90, 21)
            .on_click(Msg::Gfx(GfxMsg::OpenSheet {
                doc: doc_key.clone(),
                row: None,
            })),
    );

    let kind = GfxDocKind::for_library(file);
    let iso_ground = (matches!(
        kind,
        GfxDocKind::Npc
            | GfxDocKind::Paperdoll(_)
            | GfxDocKind::Bodies
            | GfxDocKind::Effect
            | GfxDocKind::MapItem
    ) || gfx_usage::is_map_library(project, file))
    .then(|| iso_stage::ground_tile(project, source))
    .flatten();
    let ids = project.gfx_ids(file);
    let body_skins = gfx_preview::body_skins(source);
    let entries = gfx_lib::group_entries_with_body_skins(file, &ids, body_skins);
    let map_index = gfx_usage::is_map_library(project, file).then(|| map_usage.get(project));
    let usage = entries_usage(project, file, &entries, map_index);
    let tooltip_model = Arc::new(Mutex::new(GfxDocTooltipModel {
        file: file.to_owned(),
        display_name: project.gfx_display_name(file),
        entries: entries.clone(),
        usage: usage.clone(),
        visible: Vec::new(),
        source: source.clone(),
        images: HashMap::new(),
    }));

    let body_probe_doc = doc_key.clone();
    ui.add(
        content,
        bevel::Canvas::new()
            .align(Align::Client)
            .bounds(0, 0, 1, 1)
            .on_resize(move |size| {
                Msg::Gfx(GfxMsg::DocBodyResize {
                    doc: body_probe_doc.clone(),
                    width: size.width,
                })
            }),
    );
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
            .with_accessible_name("Graphics")
            .with_style(ListViewStyle::LargeIcon)
            .large_cell_size(GFX_CELL_WIDTH, GFX_CELL_HEIGHT)
            .hide_selection(false)
            .show_header(false)
            .with_images(ImageList::new(GFX_THUMB_SIZE, GFX_THUMB_SIZE))
            .align(Align::Client)
            .bounds(0, 0, 0, 0)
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
            })
            .on_hover({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Gfx(GfxMsg::DocGridHover {
                        doc: doc.clone(),
                        row,
                    })
                }
            })
            .on_scroll({
                let doc = doc_key.clone();
                move |_| Msg::Gfx(GfxMsg::DocScroll { doc: doc.clone() })
            })
            .on_context_menu({
                let doc = doc_key.clone();
                move |row, point| {
                    Msg::Gfx(GfxMsg::ContextMenu {
                        doc: doc.clone(),
                        row,
                        point,
                    })
                }
            })
            .on_activate({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Gfx(GfxMsg::OpenSheet {
                        doc: doc.clone(),
                        row: Some(row),
                    })
                }
            })
            .on_files_dropped({
                let doc = doc_key.clone();
                move |item, files| {
                    Some(Msg::Gfx(GfxMsg::DocFilesDropped {
                        doc: doc.clone(),
                        item,
                        files: files.to_vec(),
                    }))
                }
            }),
    );
    let detail = ui.add(
        body,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Right)
            .bounds(0, 0, GFX_DETAIL_WIDTH, 0),
    );
    let probe_doc = doc_key.clone();
    ui.add(
        detail,
        bevel::Canvas::new()
            .align(Align::Client)
            .bounds(0, 0, 1, 1)
            .on_resize(move |size| {
                Msg::Gfx(GfxMsg::DocResize {
                    doc: probe_doc.clone(),
                    width: size.width,
                    height: size.height,
                })
            }),
    );
    let editable_preview = crate::client_drawing::gfx_document_panel_spec(file).is_some();
    let mut preview_builder = Viewport::new(SceneViewport::new(source.clone()))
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
        })
        .on_resize({
            let doc = doc_key.clone();
            move |size| {
                Msg::Gfx(GfxMsg::DocClientEvent {
                    doc: doc.clone(),
                    event: ClientViewEvent::Resize {
                        width: size.width,
                        height: size.height,
                    },
                })
            }
        });
    if editable_preview {
        preview_builder = preview_builder
            .focusable(true)
            .with_accessible_name("Client View")
            .on_key({
                let doc = doc_key.clone();
                move |event| {
                    Some(Msg::Gfx(GfxMsg::DocClientEvent {
                        doc: doc.clone(),
                        event: ClientViewEvent::Key(event.clone()),
                    }))
                }
            })
            .on_mouse({
                let doc = doc_key.clone();
                move |event| {
                    Some(Msg::Gfx(GfxMsg::DocClientEvent {
                        doc: doc.clone(),
                        event: ClientViewEvent::Mouse(event),
                    }))
                }
            });
    } else {
        preview_builder = preview_builder.on_mouse({
            let doc = doc_key.clone();
            move |event| match event.kind {
                MouseKind::Wheel(_)
                | MouseKind::HorizontalWheel(_)
                | MouseKind::WheelPixels { .. }
                | MouseKind::Zoom { .. } => Some(Msg::Gfx(GfxMsg::DocPreviewMouse {
                    doc: doc.clone(),
                    event,
                })),
                MouseKind::Enter | MouseKind::Move | MouseKind::Down(_) => {
                    Some(Msg::Gfx(GfxMsg::DocPreviewHover {
                        doc: doc.clone(),
                        hovered: true,
                    }))
                }
                MouseKind::Leave => Some(Msg::Gfx(GfxMsg::DocPreviewHover {
                    doc: doc.clone(),
                    hovered: false,
                })),
                _ => None,
            }
        });
    }
    let preview = ui.add(detail, preview_builder);
    let image_preview = ui.add(
        detail,
        ImageView::empty()
            .center(true)
            .proportional(true)
            .visible(false)
            .bounds(10, 10, GFX_PREVIEW_SIZE.0, GFX_PREVIEW_SIZE.1),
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
                .toggle(true)
                .checked(*direction == Direction::Down)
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
    let action_label = ui.add(
        detail,
        Label::new("Action:")
            .show_accel_char(false)
            .bounds(244, 84, 70, 14),
    );
    let action_combo = ui.add(
        detail,
        ComboBox::new()
            .with_accessible_name("Action")
            .style(ComboStyle::DropDownList)
            .items(["Stand", "Walk", "Attack"])
            .with_selected(0)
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
    let gender_label = ui.add(
        detail,
        Label::new("Gender:")
            .show_accel_char(false)
            .bounds(244, 158, 70, 14),
    );
    let gender_combo = ui.add(
        detail,
        ComboBox::new()
            .with_accessible_name("Gender")
            .style(ComboStyle::DropDownList)
            .items(["Female", "Male"])
            .with_selected(0)
            .bounds(244, 174, 150, 21)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Gfx(GfxMsg::DocGender {
                        doc: doc.clone(),
                        male: row == Some(1),
                    })
                }
            }),
    );
    let resources_button = ui.add(
        detail,
        Button::new("Resources")
            .toggle(true)
            .checked(false)
            .bounds(340, 128, 100, 21)
            .on_toggle({
                let doc = doc_key.clone();
                move |raw| {
                    Msg::Gfx(GfxMsg::DocResources {
                        doc: doc.clone(),
                        raw,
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
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
            .bounds(10, 222, 420, 14),
    );
    let used_by = ui.add(
        detail,
        Panel::new()
            .bevel_outer(Bevel::None)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM)
            .bounds(10, 246, 420, 184),
    );
    let used_by_heading = ui.add(
        used_by,
        Label::new("Used by:")
            .show_accel_char(false)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
            .bounds(0, 0, 420, 14),
    );
    let used_by_scroll = ui.add(
        used_by,
        ScrollBox::new()
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM)
            .bounds(0, 18, 420, 162),
    );
    let used_by_empty = ui.add(
        used_by,
        Label::new("(not used by any record)")
            .show_accel_char(false)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
            .bounds(0, 20, 420, 14),
    );
    let editable = crate::client_drawing::gfx_document_panel_spec(file).is_some();
    let client_toolbar = editable.then(|| {
        let doc = doc_key.clone();
        client_view::build_toolbar(
            ui,
            detail,
            Arc::new(move |action| {
                Msg::Gfx(GfxMsg::DocClientAction {
                    doc: doc.clone(),
                    action,
                })
            }),
            None,
        )
    });
    let (effect_target_label, effect_target_combo) = if file == "gfx024" {
        let label = ui.add(
            detail,
            Label::new("Show On:")
                .show_accel_char(false)
                .bounds(0, 0, 70, 14),
        );
        let doc = doc_key.clone();
        let combo = ui.add(
            detail,
            ComboBox::new()
                .with_accessible_name("Effect Target")
                .style(ComboStyle::DropDownList)
                .items(["On Character", "On NPC"])
                .with_selected(0)
                .bounds(0, 0, 130, 21)
                .on_change(move |row| {
                    Msg::Gfx(GfxMsg::DocEffectTarget {
                        doc: doc.clone(),
                        on_npc: row == Some(1),
                    })
                }),
        );
        (Some(label), Some(combo))
    } else {
        (None, None)
    };
    let client_drawing =
        crate::client_drawing::gfx_document_panel_spec(file).map(|(_, max_rows, with_grid)| {
            crate::client_drawing::build_panel(
                ui, detail, &doc_key, max_rows, with_grid, with_grid, false,
            )
        });

    let (images, image_slots, image_indices) =
        placeholder_thumbnails(project, file, &entries, thumbs);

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
        detail_size: (GFX_DETAIL_WIDTH, 0),
        detail,
        body_width: 0,
        detail_width: GFX_DETAIL_WIDTH,
        image_preview: Some(image_preview),
        info,
        used_by,
        used_by_heading,
        used_by_scroll,
        used_by_empty,
        client_drawing,
        usage_links: Vec::new(),
        usage_link_icons: Vec::new(),
        usage_links_for: None,
        direction_label,
        direction_buttons,
        action_label,
        action_combo,
        gender_label,
        gender_combo,
        resources_button,
        animate_button,
        play_button,
        loop_button,
        images,
        image_slots,
        image_indices,
        tooltip_model,
        iso_ground,
        direction: Direction::Down,
        npc_action: NpcAction::Stand,
        character_action: CharacterAction::Stand,
        male: false,
        resources_mode: false,
        body_skins,
        preview_hovered: false,
        preview_view: crate::preview_view::PreviewView::new(),
        top_band: 0,
        animate: true,
        playing: true,
        looping: true,
        clock: Clock::default(),
        client_state: {
            let mut view = ClientView::new();
            view.zoom = client_view::ZOOM_MIN;
            view.gesture = bevel::ScrollZoom::new().scroll_zooms(true);
            view
        },
        client_toolbar,
        effect_target_label,
        effect_target_combo,
        effect_target: EffectTarget::Character,
        synced_controls: None,
    };
    ui[document.list].set_images(document.images.clone());
    document.selected = (!document.entries.is_empty()).then_some(0);
    refresh_list(ui, &mut document);
    request_visible_thumbnails(ui, &mut document, thumbs);
    refresh_document(ui, &mut document, project, source, thumbs);
    (panel, document)
}

fn entry_caption(document: &GfxDocument, entry_index: usize) -> String {
    let entry = &document.entries[entry_index];
    let bodies_raw = gfx_lib::library_info(&document.file)
        .is_some_and(|info| info.layout == LibraryLayout::CharacterBodies)
        && document.resources_mode;
    if bodies_raw {
        return gfx_lib::entry_label(entry.id);
    }
    let usage = document
        .usage
        .get(entry_index)
        .map_or(&[][..], Vec::as_slice);
    match usage.first() {
        None => crate::display::gfx_entry_caption(&document.file, entry.id),
        Some(first) if usage.len() == 1 => first.name.clone(),
        Some(first) => format!("{} and {} more", first.name, usage.len() - 1),
    }
}

/// Cuts a caption to fit a large-icon cell, ending with "..." so a long name
/// never silently loses its tail. The cell's label area is `cell_width - 6`;
/// keep a couple of pixels of slack for theme font changes.
pub(crate) fn large_icon_caption(ui: &Ui<Msg>, text: &str, cell_width: i32) -> String {
    let width = (cell_width - 8).max(1);
    if ui.text_size(text, false).width <= width {
        return text.to_owned();
    }
    let dots = "...";
    let dots_width = ui.text_size(dots, false).width;
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        let width_with = ui.text_size(&candidate, false).width + dots_width;
        if width_with > width {
            break;
        }
        out.push(ch);
    }
    out.push_str(dots);
    out
}

fn list_items(ui: &Ui<Msg>, document: &GfxDocument) -> Vec<ListItem> {
    document
        .visible
        .iter()
        .map(|&entry_index| {
            let entry = &document.entries[entry_index];
            let id = entry.id;
            let caption =
                large_icon_caption(ui, &entry_caption(document, entry_index), GFX_CELL_WIDTH);
            match document
                .image_slots
                .get(&id)
                .or_else(|| document.image_indices.get(&id))
            {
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
    if gfx_lib::library_info(&document.file)
        .is_some_and(|info| info.layout == LibraryLayout::CharacterBodies)
        && !document.resources_mode
        && format!("skin {}", entry.id).contains(query)
    {
        return true;
    }
    document.usage[entry_index].iter().any(|usage| {
        usage.label().to_lowercase().contains(query)
            || usage.key.as_str().to_lowercase().contains(query)
            || usage.table.to_lowercase().contains(query)
    })
}

/// Asks the thumbnail service for the thumbnails of the rows currently visible
/// in the grid first (promoting any already queued), and inserts cached ones
/// immediately. Called on open, scroll, selection and reload.
pub fn request_visible_thumbnails(
    ui: &mut Ui<Msg>,
    document: &mut GfxDocument,
    thumbs: Option<&ThumbService>,
) {
    let Some(thumbs) = thumbs else {
        return;
    };
    let count = document.visible.len();
    if count == 0 {
        return;
    }
    let (cols, page) = if let Some(rect) = ui.widget_rect(document.list) {
        let (cols, page, _) = icon_grid_geometry(ui, rect.width, rect.height, count);
        (cols, page)
    } else {
        (1, 16)
    };
    let top = document.top_band.min(count.saturating_sub(1));
    let first_row = top.saturating_mul(cols);
    let last_row = (top.saturating_add(page)).saturating_mul(cols).min(count);
    let mut entries = Vec::with_capacity(last_row.saturating_sub(first_row));
    for row in (first_row..last_row).rev() {
        let Some(&entry_index) = document.visible.get(row) else {
            continue;
        };
        let Some(entry) = document.entries.get(entry_index) else {
            continue;
        };
        if document.image_indices.contains_key(&entry.id) {
            continue;
        }
        entries.push(entry.clone());
    }
    for entry in entries {
        if let Some(image) =
            thumbs.request_entry_priority(&document.file, &entry, ThumbSize::Large64)
            && let Some(&slot) = document.image_slots.get(&entry.id)
            && document.images.set(slot, image.clone())
        {
            document.image_indices.insert(entry.id, slot);
            ui[document.list].set_image(slot, image);
        }
    }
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
    let items = list_items(ui, document);
    ui[document.list].set_items(items);
    if let Some(selected) = document.selected
        && let Some(row) = document.visible.iter().position(|index| *index == selected)
    {
        ui[document.list].set_selected(Some(row));
    } else {
        ui[document.list].set_selected(None);
    }
    document.top_band = ui[document.list].top_row();
}

/// Selects the entry for graphic value `id` in an open graphics document,
/// clearing the filter and scrolling it into view when needed. Used by the
/// record editor's browse buttons.
pub fn select_entry(
    ui: &mut Ui<Msg>,
    document: &mut GfxDocument,
    project: &Project,
    source: &AppBitmapSource,
    thumbs: Option<&ThumbService>,
    id: u32,
) {
    let wanted = if document.entries.iter().any(|entry| entry.id == id) {
        id
    } else {
        gfx_lib::entry_id_for_resource(&document.file, id).unwrap_or(id)
    };
    let Some(index) = document.entries.iter().position(|entry| entry.id == wanted) else {
        return;
    };
    if !document.visible.contains(&index) {
        document.filter.clear();
        if !ui[document.search].text().is_empty() {
            ui[document.search].set_text("");
        }
        refresh_list(ui, document);
    }
    document.selected = Some(index);
    refresh_list(ui, document);
    if let Some(row) = document
        .visible
        .iter()
        .position(|visible| *visible == index)
        && let Some(rect) = ui.widget_rect(document.list)
    {
        let top = center_grid_selection(
            ui,
            document.list,
            rect.width,
            rect.height,
            document.visible.len(),
            row,
        );
        document.top_band = top;
    }
    request_visible_thumbnails(ui, document, thumbs);
    refresh_document(ui, document, project, source, thumbs);
}

/// Bevel's `ListView` LargeIcon grid layout with our 64 px thumbnail cell size.
/// Computing the grid ourselves lets us restore a sensible scroll band after
/// bevel's selection path treats the band scroll position as an item index.
pub(crate) fn icon_grid_geometry(
    ui: &Ui<Msg>,
    width: i32,
    height: i32,
    count: usize,
) -> (usize, usize, usize) {
    if count == 0 {
        return (1, 1, 0);
    }
    let metrics = ui.theme_metrics();
    let border = metrics.field_border.max(0);
    let bar = metrics.scrollbar_size.max(0);
    let cell_w = GFX_CELL_WIDTH.max(1);
    let cell_h = GFX_CELL_HEIGHT.max(1);
    let inner_w = (width - 2 * border).max(1);
    let inner_h = (height - 2 * border).max(1);
    let mut vbar = false;
    for _ in 0..2 {
        let w = inner_w - if vbar { bar } else { 0 };
        let cols = ((w / cell_w).max(1)) as usize;
        let bands = count.div_ceil(cols);
        vbar = (bands as i64) * i64::from(cell_h) > i64::from(inner_h);
    }
    let w = inner_w - if vbar { bar } else { 0 };
    let cols = ((w / cell_w).max(1)) as usize;
    let page = ((inner_h / cell_h).max(1)) as usize;
    let bands = count.div_ceil(cols);
    (cols, page, bands)
}

/// Warms `ListView`'s cached font and theme metrics so its own
/// `ensure_visible` uses the same geometry we computed.
fn warm_grid_layout(ui: &mut Ui<Msg>, list: Handle<ListView<Msg>>) {
    let font = ui.font().cloned();
    let metrics = ui.theme_metrics();
    let _ = ui[list].hit_test(Point::new(0, 0), font.as_ref(), &metrics);
}

/// Scrolls the large-icon grid to `desired_top` band and selects `row` without
/// a visible intermediate jump. Returns the resulting top band.
pub(crate) fn place_grid_selection(
    ui: &mut Ui<Msg>,
    list: Handle<ListView<Msg>>,
    width: i32,
    height: i32,
    count: usize,
    row: usize,
    desired_top: usize,
) -> usize {
    if count == 0 || row >= count {
        return 0;
    }
    let (cols, page, bands) = icon_grid_geometry(ui, width, height, count);
    let max_top = bands.saturating_sub(page);
    let desired = desired_top.min(max_top);
    warm_grid_layout(ui, list);
    let current = ui[list].top_row();
    if desired < current {
        // Selecting a row in the desired band scrolls it to the top.
        let aux_row = (desired * cols).min(count - 1);
        ui[list].set_selected(Some(aux_row));
    } else if desired > current {
        // Selecting a row in the last visible band scrolls exactly `desired`
        // to the top (`band + 1 - page == desired`).
        let aux_band = (desired + page - 1).min(bands - 1);
        let aux_row = (aux_band * cols).min(count - 1);
        ui[list].set_selected(Some(aux_row));
    }
    ui[list].set_selected(Some(row));
    ui[list].top_row()
}

/// Centres `row`'s grid band in a large-icon list of the given size, returning
/// the resulting top band. Used by the smart picker before it is first shown.
pub(crate) fn center_grid_selection(
    ui: &mut Ui<Msg>,
    list: Handle<ListView<Msg>>,
    width: i32,
    height: i32,
    count: usize,
    row: usize,
) -> usize {
    if count == 0 || row >= count {
        return 0;
    }
    let (cols, page, bands) = icon_grid_geometry(ui, width, height, count);
    let band = row / cols.max(1);
    let max_top = bands.saturating_sub(page);
    let desired = band.saturating_sub(page / 2).min(max_top);
    place_grid_selection(ui, list, width, height, count, row, desired)
}

const PLAYER_ACTIONS: [&str; 7] = [
    "Stand",
    "Walk",
    "Attack",
    "Cast",
    "Chair Sit",
    "Floor Sit",
    "Ranged Attack",
];

fn action_row(document: &GfxDocument) -> Option<usize> {
    match document.kind {
        GfxDocKind::Npc => Some(match document.npc_action {
            NpcAction::Stand => 0,
            NpcAction::Walk => 1,
            NpcAction::Attack | NpcAction::AltAttack => 2,
        }),
        GfxDocKind::Paperdoll(_) | GfxDocKind::Bodies => Some(match document.character_action {
            CharacterAction::Stand => 0,
            CharacterAction::Walk => 1,
            CharacterAction::Attack => 2,
            CharacterAction::Cast => 3,
            CharacterAction::SitChair => 4,
            CharacterAction::SitFloor => 5,
            CharacterAction::Ranged => 6,
        }),
        _ => None,
    }
}

fn sync_controls(ui: &mut Ui<Msg>, document: &mut GfxDocument) {
    let kind = document.kind;
    let desired = SyncedControls {
        kind,
        action_row: action_row(document),
        gender_male: document.male,
        direction: document.direction,
        animate: document.animate,
        playing: document.playing,
        looping: document.looping,
        resources_mode: document.resources_mode,
    };
    if document.synced_controls == Some(desired) {
        return;
    }
    let previous_kind = document.synced_controls.map(|state| state.kind);
    let editable = document.client_toolbar.is_some();
    let show_player = matches!(
        kind,
        GfxDocKind::Npc | GfxDocKind::Paperdoll(_) | GfxDocKind::Bodies
    );
    let show_effect = kind == GfxDocKind::Effect;
    let show_bodies = kind == GfxDocKind::Bodies;
    if ui[document.direction_label].is_visible() != (show_player && !editable) {
        ui[document.direction_label].set_visible(show_player && !editable);
    }
    for button in document.direction_buttons {
        if ui[button].is_visible() != (show_player && !editable) {
            ui[button].set_visible(show_player && !editable);
        }
    }
    if ui[document.action_label].is_visible() != show_player {
        ui[document.action_label].set_visible(show_player);
    }
    if ui[document.action_combo].is_visible() != show_player {
        ui[document.action_combo].set_visible(show_player);
    }
    if ui[document.animate_button].is_visible() != (show_player && !editable) {
        ui[document.animate_button].set_visible(show_player && !editable);
    }
    if ui[document.play_button].is_visible() != (show_effect && !editable) {
        ui[document.play_button].set_visible(show_effect && !editable);
    }
    if ui[document.loop_button].is_visible() != (show_effect && !editable) {
        ui[document.loop_button].set_visible(show_effect && !editable);
    }
    if let (Some(label), Some(combo)) = (document.effect_target_label, document.effect_target_combo)
    {
        let show_target = show_effect && editable;
        if ui[label].is_visible() != show_target {
            ui[label].set_visible(show_target);
            ui[combo].set_visible(show_target);
        }
        let selected = match document.effect_target {
            EffectTarget::Character => 0,
            EffectTarget::Npc => 1,
        };
        if ui[combo].selected() != Some(selected) {
            ui[combo].set_selected(Some(selected));
        }
    }
    if ui[document.gender_label].is_visible() != show_bodies {
        ui[document.gender_label].set_visible(show_bodies);
    }
    if ui[document.gender_combo].is_visible() != show_bodies {
        ui[document.gender_combo].set_visible(show_bodies);
    }
    if ui[document.resources_button].is_visible() != show_bodies {
        ui[document.resources_button].set_visible(show_bodies);
    }
    if show_player && previous_kind != Some(kind) {
        match kind {
            GfxDocKind::Npc => {
                ui[document.action_combo].set_items(["Stand", "Walk", "Attack"]);
            }
            GfxDocKind::Paperdoll(_) | GfxDocKind::Bodies => {
                ui[document.action_combo].set_items(PLAYER_ACTIONS);
            }
            _ => {}
        }
    }
    if show_player {
        ui[document.action_combo].set_selected(desired.action_row);
        for (index, direction) in Direction::ALL.iter().enumerate() {
            if let Some(button) = document.direction_buttons.get(index) {
                let checked = *direction == document.direction;
                if ui[*button].is_checked() != checked {
                    ui[*button].set_checked(checked);
                }
            }
        }
    }
    if show_bodies {
        ui[document.gender_combo].set_selected(Some(if document.male { 1 } else { 0 }));
    }
    if ui[document.resources_button].is_checked() != document.resources_mode {
        ui[document.resources_button].set_checked(document.resources_mode);
    }
    if ui[document.animate_button].is_checked() != document.animate {
        ui[document.animate_button].set_checked(document.animate);
    }
    if ui[document.play_button].is_checked() != document.playing {
        ui[document.play_button].set_checked(document.playing);
    }
    if ui[document.loop_button].is_checked() != document.looping {
        ui[document.loop_button].set_checked(document.looping);
    }
    document.synced_controls = Some(desired);
}

fn npc_frame(
    document: &GfxDocument,
    tables: &eostudio_core::client_tables::ClientTables,
    graphic: i64,
) -> u8 {
    if !document.animate {
        return 0;
    }
    match document.npc_action {
        NpcAction::Stand => {
            npc_frame_for_with(document.clock, tables, graphic, NpcAction::Stand, 0).unwrap_or(0)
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
        CharacterAction::Walk
        | CharacterAction::Attack
        | CharacterAction::Ranged
        | CharacterAction::Cast => (document.clock.animate_passes() % 4) as u8,
    }
}

/// Selected map-layer bitmap dimensions and library, for animation checks.
fn map_layer_selected_bitmap(
    document: &GfxDocument,
    source: &AppBitmapSource,
    entry: &GfxEntry,
) -> Option<(String, u32, u32)> {
    let number = gfx_lib::library_number(&document.file)?;
    let gfx = u16::try_from(number).ok()?;
    let resource = entry.primary_resource(&document.file)?;
    let (width, height) = source.size(BitmapRef::new(gfx, resource))?;
    Some((document.file.clone(), width, height))
}

/// Whether the selected entry's sheet width marks it animated in the client:
/// tiles animate at width `>= 250`, walls at `>= 120` (`docs/rendering/map.md`
/// §6.1, `Gfx_tile.cpp:69-70`, `Gfx_wall.cpp:69-70`).
fn map_layer_selected_animated(document: &GfxDocument, source: &AppBitmapSource) -> bool {
    if !document.animate {
        return false;
    }
    let Some(entry) = document
        .selected
        .and_then(|index| document.entries.get(index))
    else {
        return false;
    };
    let Some((file, width, _height)) = map_layer_selected_bitmap(document, source, entry) else {
        return false;
    };
    let _ = file;
    let Some(layer) = source.map_layer_for_file(&document.file) else {
        return false;
    };
    layer.animation != eostudio_core::schema::AnimationRule::None
        && width >= layer.animation_threshold
}

/// Current `map->tile_frame` for an animated map tile or wall sheet; `(0,
/// false)` when the selected entry is not animated or animation is paused.
fn map_layer_frame(document: &GfxDocument, source: &AppBitmapSource) -> (u8, bool) {
    if !map_layer_selected_animated(document, source) {
        return (0, false);
    }
    let frame = if source
        .map_layer_for_file(&document.file)
        .is_some_and(|layer| layer.animation == eostudio_core::schema::AnimationRule::Wall)
    {
        document.clock.map_wall_frame()
    } else {
        document.clock.map_tile_frame()
    };
    (frame, true)
}

fn effect_frame(
    document: &GfxDocument,
    tables: &eostudio_core::client_tables::ClientTables,
    graphic: i64,
) -> u32 {
    if graphic <= 0 {
        return 0;
    }
    let Ok(effect_id) = u8::try_from(graphic - 1) else {
        return 0;
    };
    let Some(timing) = effect_timing_with(tables, effect_id) else {
        return 0;
    };
    let frames = u64::from(timing.frames.max(1));
    let total = frames.saturating_mul(u64::from(timing.loops.max(1)));
    let passes = document.clock.animate_passes();
    let start = u64::from(eostudio_render::effect_preview_start_frame_with(
        tables, graphic,
    ));
    let frame_passes = passes.saturating_add(start);
    if document.looping {
        (frame_passes % frames) as u32
    } else if passes >= total {
        ((start + total - 1) % frames) as u32
    } else {
        (frame_passes % frames) as u32
    }
}

fn rebuild_entries(
    ui: &mut Ui<Msg>,
    document: &mut GfxDocument,
    project: &Project,
    thumbs: Option<&ThumbService>,
) {
    let ids = project.gfx_ids(&document.file);
    let entries = if document.resources_mode {
        gfx_lib::group_resources(&ids)
    } else {
        gfx_lib::group_entries_with_body_skins(&document.file, &ids, document.body_skins)
    };
    let usage = if gfx_lib::library_info(&document.file)
        .is_some_and(|info| info.layout == LibraryLayout::CharacterBodies)
    {
        vec![Vec::new(); entries.len()]
    } else {
        entries_usage(project, &document.file, &entries, None)
    };
    let (images, image_slots, image_indices) =
        placeholder_thumbnails(project, &document.file, &entries, thumbs);
    document.entries = entries;
    document.usage = usage;
    document.usage_links_for = None;
    document.images = images;
    document.image_slots = image_slots;
    document.image_indices = image_indices;
    ui[document.list].set_images(document.images.clone());
    if let Ok(mut model) = document.tooltip_model.lock() {
        model.entries = document.entries.clone();
        model.usage = document.usage.clone();
        model.visible = Vec::new();
        model.images.clear();
    }
}

/// Rebuilds a graphics document in place after a project edit or undo,
/// keeping its filter, selection by entry id (or the nearest row when the
/// selected entry was removed) and scroll position.
pub fn reload_document(
    ui: &mut Ui<Msg>,
    document: &mut GfxDocument,
    project: &Project,
    source: &AppBitmapSource,
    thumbs: Option<&ThumbService>,
) {
    let old_selected_id = document
        .selected
        .and_then(|index| document.entries.get(index))
        .map(|entry| entry.id);
    let old_visible_row = document.selected.and_then(|index| {
        document
            .visible
            .iter()
            .position(|visible| *visible == index)
    });
    let old_top = document.top_band;
    rebuild_entries(ui, document, project, thumbs);
    if let Some(id) = old_selected_id {
        document.selected = document
            .entries
            .iter()
            .position(|entry| entry.id == id)
            .or(Some(usize::MAX));
        if document.selected == Some(usize::MAX) {
            document.selected = None;
        }
    } else {
        document.selected = None;
    }
    refresh_list(ui, document);
    let selected_removed = old_selected_id.is_some()
        && !document
            .entries
            .iter()
            .any(|entry| Some(entry.id) == old_selected_id);
    if selected_removed {
        if let Some(row) = old_visible_row
            && !document.visible.is_empty()
        {
            let target = row.min(document.visible.len() - 1);
            document.selected = Some(document.visible[target]);
            ui[document.list].set_selected(Some(target));
        }
    } else if let Some(row) = document
        .selected
        .and_then(|selected| document.visible.iter().position(|index| *index == selected))
        && let Some(rect) = ui.widget_rect(document.list)
    {
        let top = place_grid_selection(
            ui,
            document.list,
            rect.width,
            rect.height,
            document.visible.len(),
            row,
            old_top,
        );
        document.top_band = top;
    }
    request_visible_thumbnails(ui, document, thumbs);
    refresh_document(ui, document, project, source, thumbs);
}

/// The Client View subject for an editable graphics document.
pub(crate) fn client_subject_for(
    document: &GfxDocument,
    tables: &eostudio_core::client_tables::ClientTables,
) -> Option<ClientSubject> {
    let entry = document
        .selected
        .and_then(|index| document.entries.get(index))?;
    let graphic = i64::from(entry.id);
    let (frame, effect_frame) = match document.kind {
        GfxDocKind::Npc => (npc_frame(document, tables, graphic), 0),
        GfxDocKind::Paperdoll(_) | GfxDocKind::Bodies => (character_frame(document), 0),
        GfxDocKind::Effect => (0, effect_frame(document, tables, graphic)),
        _ => (0, 0),
    };
    let gender = if gfx_lib::paperdoll_is_male(&document.file) {
        Gender::Male
    } else {
        Gender::Female
    };
    Some(match document.kind {
        GfxDocKind::Npc => ClientSubject::Npc {
            graphic,
            direction: document.direction,
            action: document.npc_action,
            frame,
        },
        GfxDocKind::Paperdoll(kind) => ClientSubject::Paperdoll {
            kind,
            value: entry.id,
            offset: 0,
            gender,
            direction: document.direction,
            action: document.character_action,
            frame,
            weapon: PreviewWeapon::Any,
        },
        GfxDocKind::Bodies => ClientSubject::Body {
            skin: entry.id,
            gender: if document.male {
                Gender::Male
            } else {
                Gender::Female
            },
            direction: document.direction,
            action: document.character_action,
            frame,
            weapon: PreviewWeapon::Any,
        },
        GfxDocKind::Effect => ClientSubject::Effect {
            graphic,
            frame: effect_frame,
            direction: document.direction,
            target: document.effect_target,
        },
        _ => ClientSubject::Picture {
            file: document.file.clone(),
            resource: entry.primary_resource(&document.file).unwrap_or(entry.id),
            src_rect: None,
        },
    })
}

/// Rebuilds the graphics library's Client View toolbar icons after an icon face change.
pub(crate) fn refresh_theme(ui: &mut Ui<Msg>, document: &GfxDocument) {
    if let Some(ref toolbar) = document.client_toolbar {
        client_view::refresh_toolbar_theme(ui, toolbar);
    }
}

/// Rebuilds the detail pane preview and labels from the current selection.
pub fn refresh_document(
    ui: &mut Ui<Msg>,
    document: &mut GfxDocument,
    project: &Project,
    source: &AppBitmapSource,
    thumbs: Option<&ThumbService>,
) {
    sync_controls(ui, document);
    let (detail_w, detail_h) = document.detail_size;
    layout_details(ui, document, project, source, detail_w, detail_h);
    let bodies = document.kind == GfxDocKind::Bodies;
    if ui[document.used_by].is_visible() == bodies {
        ui[document.used_by].set_visible(!bodies);
    }
    let Some(entry_index) = document
        .selected
        .filter(|index| *index < document.entries.len())
    else {
        ui[document.info].set_caption("No entries match the filter");
        ui[document.used_by_heading].set_caption("Used by:");
        ui[document.used_by_scroll].set_visible(false);
        ui[document.used_by_empty].set_visible(false);
        clear_usage_links(
            ui,
            &mut document.usage_links,
            &mut document.usage_link_icons,
        );
        document.usage_links_for = None;
        let animating = false;
        ui[document.preview].set_animating(animating);
        ui[document.preview]
            .renderer_mut()
            .set_scene(Scene::new(), eostudio_render::Camera::identity());
        if let Some(image_view) = document.image_preview {
            ui[image_view].set_image(None);
        }
        return;
    };
    let entry = document.entries[entry_index].clone();
    let graphic = i64::from(entry.id);
    let layout = gfx_lib::library_info(&document.file).map(|info| info.layout);
    let count = entry.resources.len();
    let plural = |unit: &str| {
        if count == 1 {
            format!("1 {unit}")
        } else {
            format!("{count} {unit}s")
        }
    };
    let summary = match layout {
        Some(LibraryLayout::CharacterBodies) => {
            if document.resources_mode {
                plural("bitmap")
            } else {
                plural("skin")
            }
        }
        Some(LibraryLayout::Sheets(kind)) => match kind {
            SheetKind::Npc
            | SheetKind::Hair
            | SheetKind::Boots
            | SheetKind::Armor
            | SheetKind::Hat
            | SheetKind::Weapon
            | SheetKind::Shield => plural("frame"),
            SheetKind::Effect => plural("layer"),
            SheetKind::MapItem => plural("bitmap"),
        },
        Some(LibraryLayout::OffsetResources { .. }) => plural("icon"),
        _ => plural("bitmap"),
    };
    let usage = document
        .usage
        .get(entry_index)
        .map_or(&[][..], Vec::as_slice);
    let fallback = match layout {
        Some(LibraryLayout::CharacterBodies) if !document.resources_mode => {
            format!(
                "{} skin {}",
                project.gfx_display_name(&document.file),
                entry.id
            )
        }
        _ => {
            let kind_label = match layout {
                Some(LibraryLayout::Sheets(_)) => "sheet",
                Some(LibraryLayout::OffsetResources { .. }) => "icon",
                Some(LibraryLayout::CharacterBodies) => "resource",
                _ => "resource",
            };
            format!(
                "{} {} {}",
                project.gfx_display_name(&document.file),
                kind_label,
                entry.id
            )
        }
    };
    let subject = match usage.first() {
        Some(first) if usage.len() == 1 => first.name.clone(),
        Some(first) => format!("{} and {} more", first.name, usage.len() - 1),
        None => fallback,
    };
    ui[document.info].set_caption(format!("{subject} \u{00b7} {summary}"));
    if !bodies {
        sync_usage_links(ui, document, project, source, entry_index, thumbs);
    }

    // Interface artwork and other non-sprite resources (for example the
    // copyright bitmap at resource 1 in the map layer libraries) are plain
    // bitmaps on an opaque black backdrop, not scenes with black as
    // transparency.
    let interface = gfx_lib::is_interface_library(&document.file);
    let plain = interface || gfx_preview::entry_is_plain_bitmap(source, &document.file, &entry);
    if let Some(image_view) = document.image_preview {
        if plain {
            let image = if interface {
                gfx_preview::entry_interface_preview(
                    source,
                    &document.file,
                    &entry,
                    GFX_PREVIEW_SIZE.0 as u32,
                    GFX_PREVIEW_SIZE.1 as u32,
                )
            } else {
                gfx_preview::entry_plain_preview(
                    source,
                    &document.file,
                    &entry,
                    GFX_PREVIEW_SIZE.0 as u32,
                    GFX_PREVIEW_SIZE.1 as u32,
                )
            };
            ui[image_view].set_image(image);
            if !ui[image_view].is_visible() {
                ui[image_view].set_visible(true);
            }
            if ui[document.preview].is_visible() {
                ui[document.preview].set_visible(false);
            }
            ui[document.preview].set_animating(false);
            return;
        }
        if ui[image_view].is_visible() {
            ui[image_view].set_visible(false);
        }
    }
    if !ui[document.preview].is_visible() {
        ui[document.preview].set_visible(true);
    }

    let tables = source.client_tables();
    if document.client_toolbar.is_some()
        && !(document.kind == GfxDocKind::Bodies && document.resources_mode)
    {
        let toolbar = document.client_toolbar.take().expect("toolbar");
        // Point 1: the editable graphic libraries show the live Client View
        // with its toolbar and the Client Drawing fields underneath.
        document.client_state.view_size = (
            document.client_state.view_size.0.max(1),
            document.client_state.view_size.1.max(1),
        );
        document.client_state.direction = document.direction;
        document.client_state.direction_override = Some(document.direction);
        document.client_state.clock = document.clock;
        let animating = match document.kind {
            GfxDocKind::Effect => document.playing,
            _ => document.animate,
        };
        document.client_state.playing = animating;
        let (frame, effect_frame) = match document.kind {
            GfxDocKind::Npc => (npc_frame(document, &tables, graphic), 0),
            GfxDocKind::Paperdoll(_) | GfxDocKind::Bodies => (character_frame(document), 0),
            GfxDocKind::Effect => {
                let frame = effect_frame(document, &tables, graphic);
                let playing = document.playing;
                if !playing || !document.looping {
                    let total = u8::try_from(graphic - 1)
                        .ok()
                        .and_then(|id| effect_timing_with(&tables, id))
                        .map(|timing| {
                            u64::from(timing.frames.max(1)) * u64::from(timing.loops.max(1))
                        })
                        .unwrap_or(0);
                    if !document.looping && document.clock.animate_passes() >= total {
                        document.playing = false;
                    }
                }
                (0, frame)
            }
            _ => (0, 0),
        };
        let gender = if gfx_lib::paperdoll_is_male(&document.file) || document.male {
            Gender::Male
        } else {
            Gender::Female
        };
        let subject = match document.kind {
            GfxDocKind::Npc => ClientSubject::Npc {
                graphic,
                direction: document.direction,
                action: document.npc_action,
                frame,
            },
            GfxDocKind::Paperdoll(kind) => ClientSubject::Paperdoll {
                kind,
                value: entry.id,
                offset: 0,
                gender,
                direction: document.direction,
                action: document.character_action,
                frame,
                weapon: PreviewWeapon::Any,
            },
            GfxDocKind::Bodies => ClientSubject::Body {
                skin: entry.id,
                gender: if document.male {
                    Gender::Male
                } else {
                    Gender::Female
                },
                direction: document.direction,
                action: document.character_action,
                frame,
                weapon: PreviewWeapon::Any,
            },
            GfxDocKind::Effect => ClientSubject::Effect {
                graphic,
                frame: effect_frame,
                direction: document.direction,
                target: document.effect_target,
            },
            _ => ClientSubject::Picture {
                file: document.file.clone(),
                resource: entry.primary_resource(&document.file).unwrap_or(entry.id),
                src_rect: None,
            },
        };
        let outfit = source.project_outfit();
        let update = document
            .client_state
            .render_update(project, source, &subject, &outfit, None);
        client_view::apply_client_update(ui, document.preview, update);
        if ui[document.preview].is_animating() != animating {
            ui[document.preview].set_animating(animating);
        }
        client_view::sync_toolbar(ui, &toolbar, &document.client_state);
        document.client_toolbar = Some(toolbar);
        if document.kind == GfxDocKind::Effect
            && let Some(combo) = document.effect_target_combo
        {
            let selected = match document.effect_target {
                EffectTarget::Character => 0,
                EffectTarget::Npc => 1,
            };
            if ui[combo].selected() != Some(selected) {
                ui[combo].set_selected(Some(selected));
            }
        }
        return;
    }
    let (frame, effect_frame, animating) = match document.kind {
        GfxDocKind::Npc => (npc_frame(document, &tables, graphic), 0, document.animate),
        GfxDocKind::Paperdoll(_) => (character_frame(document), 0, document.animate),
        GfxDocKind::Bodies => (character_frame(document), 0, document.animate),
        GfxDocKind::Effect => {
            let frame = effect_frame(document, &tables, graphic);
            let playing = document.playing;
            if !playing || !document.looping {
                let total = u8::try_from(graphic - 1)
                    .ok()
                    .and_then(|id| effect_timing_with(&tables, id))
                    .map(|timing| u64::from(timing.frames.max(1)) * u64::from(timing.loops.max(1)))
                    .unwrap_or(0);
                if !document.looping && document.clock.animate_passes() >= total {
                    document.playing = false;
                }
            }
            (0, frame, document.playing)
        }
        GfxDocKind::Static => {
            let (frame, animating) = map_layer_frame(document, source);
            (frame, 0, animating)
        }
        GfxDocKind::MapItem | GfxDocKind::Icons => (0, 0, false),
    };
    let scene = gfx_preview::entry_preview_scene(
        source,
        &document.file,
        &entry,
        document.direction,
        document.npc_action,
        document.character_action,
        frame,
        effect_frame,
        document.iso_ground,
        document.male,
        document.preview_hovered,
    )
    .unwrap_or_default();
    let base_camera = match document.kind {
        GfxDocKind::Icons => eostudio_render::Camera::with_zoom_percent(0, 0, 200),
        _ => eostudio_render::Camera::identity(),
    };
    let camera = document.preview_view.apply(base_camera);
    ui[document.preview].renderer_mut().set_scene(scene, camera);
    if ui[document.preview].is_animating() != animating {
        ui[document.preview].set_animating(animating);
    }
}

/// Lays out the fixed-width details column: the preview stays its native
/// size and the Used-by list takes only the rows it needs (capped and
/// scrollable beyond that) instead of stretching over empty space.
fn layout_details(
    ui: &mut Ui<Msg>,
    document: &mut GfxDocument,
    project: &Project,
    source: &AppBitmapSource,
    width: i32,
    height: i32,
) {
    if width <= 0 || height <= 0 {
        return;
    }
    let content_w = (width - 20).max(200);
    let editable = document.client_toolbar.is_some();
    let (info_y, panel_top) = if editable {
        let view_h = if document.kind == GfxDocKind::Effect {
            (height - 370).clamp(96, 340)
        } else {
            (height - 270).clamp(140, 380)
        };
        if let Some(ref toolbar) = document.client_toolbar {
            client_view::layout_toolbar(ui, toolbar, 10, 8, content_w, false);
        }
        ui[document.preview].set_bounds(10, 34, content_w, view_h);
        document.client_state.view_size = (content_w.max(1), view_h.max(1));
        let controls_y = 34 + view_h + 4;
        let show_player = matches!(
            document.kind,
            GfxDocKind::Npc | GfxDocKind::Paperdoll(_) | GfxDocKind::Bodies
        );
        let show_bodies = document.kind == GfxDocKind::Bodies;
        let show_effect = document.kind == GfxDocKind::Effect;
        if show_player {
            ui[document.action_label].set_bounds(10, controls_y + 3, 50, 14);
            ui[document.action_combo].set_bounds(62, controls_y, 130, 21);
        }
        if show_bodies {
            ui[document.gender_label].set_bounds(200, controls_y + 3, 46, 14);
            ui[document.gender_combo].set_bounds(248, controls_y, 88, 21);
            ui[document.resources_button].set_bounds(content_w - 82, controls_y, 82, 21);
        }
        if show_effect
            && let (Some(label), Some(combo)) =
                (document.effect_target_label, document.effect_target_combo)
        {
            ui[label].set_bounds(200, controls_y + 3, 60, 14);
            ui[combo].set_bounds(264, controls_y, 140, 21);
        }
        let info_y = controls_y + 28;
        ui[document.info].set_bounds(10, info_y, content_w, 14);
        (info_y, info_y + 18)
    } else {
        ui[document.info].set_bounds(10, 222, content_w, 14);
        (222, 238)
    };
    let target = crate::client_drawing::target_for_gfx_document(document);
    let client_h = match document.client_drawing.as_ref() {
        Some(panel) => crate::client_drawing::refresh_panel(
            ui,
            panel,
            project,
            source,
            target.as_ref(),
            10,
            panel_top,
            content_w,
        ),
        None => 0,
    };
    let _ = info_y;
    let used_top = panel_top + if client_h > 0 { client_h + 8 } else { 0 };
    // Give the Used-by list all the height left below the preview and drawing
    // panel so its rows and scroll bar have room instead of squeezing.
    let panel_h = (height - used_top - 8).max(54);
    ui[document.used_by].set_bounds(10, used_top, content_w, panel_h);
    ui[document.used_by_heading].set_bounds(0, 0, content_w, 14);
    ui[document.used_by_scroll].set_bounds(0, 18, content_w, (panel_h - 20).max(18));
    ui[document.used_by_empty].set_bounds(0, 18, content_w, 14);
}

/// Handles one graphics-document message. Returns whether the message belonged
/// to an open graphics document.
pub fn handle_message(
    ui: &mut Ui<Msg>,
    documents: &mut [Document],
    project: &Project,
    source: &AppBitmapSource,
    thumbs: Option<&ThumbService>,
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
        GfxMsg::DocResize { width, height, .. } => {
            document.detail_size = (*width, *height);
            layout_details(ui, document, project, source, *width, *height);
        }
        GfxMsg::DocBodyResize { width, .. } => {
            document.body_width = *width;
            let wanted = if document.client_toolbar.is_some() {
                ((i64::from(*width) * 40) / 100) as i32
            } else {
                GFX_DETAIL_WIDTH
            }
            .max(GFX_DETAIL_WIDTH);
            if document.detail_width != wanted {
                document.detail_width = wanted;
                ui[document.detail].set_bounds(0, 0, wanted, 0);
            }
        }
        GfxMsg::DocFilter { text, .. } => {
            document.filter = text.clone();
            refresh_list(ui, document);
            document.top_band = ui[document.list].top_row();
            request_visible_thumbnails(ui, document, thumbs);
            refresh_document(ui, document, project, source, thumbs);
        }
        GfxMsg::DocGridHover { row, .. } => {
            let _ = row;
            document.top_band = ui[document.list].top_row();
            request_visible_thumbnails(ui, document, thumbs);
        }
        GfxMsg::DocScroll { .. } => {
            document.top_band = ui[document.list].top_row();
            request_visible_thumbnails(ui, document, thumbs);
        }
        GfxMsg::DocPreviewHover { hovered, .. } => {
            if document.preview_hovered != *hovered {
                document.preview_hovered = *hovered;
                refresh_document(ui, document, project, source, thumbs);
            }
        }
        GfxMsg::DocPreviewMouse { event, .. } => {
            let base_zoom = match document.kind {
                GfxDocKind::Icons => 200,
                _ => 100,
            };
            if document
                .preview_view
                .handle(event.kind, event.modifiers, event.position, base_zoom)
            {
                refresh_document(ui, document, project, source, thumbs);
            }
        }
        GfxMsg::DocSelect { row, .. } => {
            // If the message did not come from bevel selecting the row, the
            // list's scroll position still reflects the pre-selection view.
            let bevel_selection = if *row == usize::MAX { None } else { Some(*row) };
            if ui[document.list].selected() != bevel_selection {
                document.top_band = ui[document.list].top_row();
            }
            document.preview_hovered = false;
            document.preview_view.reset();
            if *row == usize::MAX {
                document.selected = None;
                ui[document.list].set_selected(None);
            } else if let Some(entry) = document.visible.get(*row) {
                document.selected = Some(*entry);
                document.clock = Clock::default();
                if let Some(rect) = ui.widget_rect(document.list) {
                    let (cols, page, bands) =
                        icon_grid_geometry(ui, rect.width, rect.height, document.visible.len());
                    let band = row / cols.max(1);
                    let max_top = bands.saturating_sub(page);
                    let old_top = document.top_band.min(max_top);
                    let desired = if band < old_top {
                        band
                    } else if band >= old_top + page {
                        (band + 1 - page).min(max_top)
                    } else {
                        old_top
                    };
                    let actual = place_grid_selection(
                        ui,
                        document.list,
                        rect.width,
                        rect.height,
                        document.visible.len(),
                        *row,
                        desired,
                    );
                    document.top_band = actual;
                }
            }
            request_visible_thumbnails(ui, document, thumbs);
            refresh_document(ui, document, project, source, thumbs);
        }
        GfxMsg::DocDirection { direction, .. } => {
            document.direction = *direction;
            refresh_document(ui, document, project, source, thumbs);
        }
        GfxMsg::DocAction { row, .. } => match document.kind {
            GfxDocKind::Npc => {
                document.npc_action = match row {
                    1 => NpcAction::Walk,
                    2 => NpcAction::Attack,
                    _ => NpcAction::Stand,
                };
                document.clock = Clock::default();
                refresh_document(ui, document, project, source, thumbs);
            }
            GfxDocKind::Paperdoll(_) | GfxDocKind::Bodies => {
                document.character_action = match row {
                    1 => CharacterAction::Walk,
                    2 => CharacterAction::Attack,
                    3 => CharacterAction::Cast,
                    4 => CharacterAction::SitChair,
                    5 => CharacterAction::SitFloor,
                    6 => CharacterAction::Ranged,
                    _ => CharacterAction::Stand,
                };
                document.clock = Clock::default();
                refresh_document(ui, document, project, source, thumbs);
            }
            _ => {}
        },
        GfxMsg::DocGender { male, .. } => {
            if document.kind == GfxDocKind::Bodies {
                document.male = *male;
                refresh_document(ui, document, project, source, thumbs);
            }
        }
        GfxMsg::DocResources { raw, .. } => {
            if document.kind == GfxDocKind::Bodies {
                let old_id = document
                    .selected
                    .and_then(|index| document.entries.get(index))
                    .map(|entry| entry.id);
                document.resources_mode = *raw;
                rebuild_entries(ui, document, project, thumbs);
                document.selected = old_id
                    .and_then(|id| document.entries.iter().position(|entry| entry.id == id))
                    .or_else(|| (!document.entries.is_empty()).then_some(0));
                refresh_list(ui, document);
                request_visible_thumbnails(ui, document, thumbs);
                refresh_document(ui, document, project, source, thumbs);
            }
        }
        GfxMsg::DocAnimate { animate, .. } => {
            document.animate = *animate;
            refresh_document(ui, document, project, source, thumbs);
        }
        GfxMsg::DocPlay { playing, .. } => {
            document.playing = *playing;
            if *playing {
                document.clock = Clock::default();
            }
            refresh_document(ui, document, project, source, thumbs);
        }
        GfxMsg::DocLoop { looping, .. } => {
            document.looping = *looping;
            refresh_document(ui, document, project, source, thumbs);
        }
        GfxMsg::DocFrame { since, .. } => {
            let active = match document.kind {
                GfxDocKind::Npc | GfxDocKind::Paperdoll(_) | GfxDocKind::Bodies => document.animate,
                GfxDocKind::Effect => document.playing,
                GfxDocKind::Static => map_layer_selected_animated(document, source),
                _ => false,
            };
            if active {
                document.clock.advance_elapsed(*since);
                refresh_document(ui, document, project, source, thumbs);
            }
        }
        GfxMsg::DocClientEvent { event, .. } => {
            let mut changed = false;
            match event {
                ClientViewEvent::Resize { width, height } => {
                    let size = ((*width).max(1), (*height).max(1));
                    if document.client_state.view_size != size {
                        document.client_state.view_size = size;
                        changed = true;
                    }
                }
                ClientViewEvent::Frame { since } => {
                    if document.client_state.playing {
                        document.clock.advance_elapsed(*since);
                        changed = true;
                    }
                }
                ClientViewEvent::Key(event) => {
                    if event.pressed && !event.modifiers.command() {
                        match event.key {
                            bevel::Key::Char('+') | bevel::Key::Char('=')
                                if document.client_state.zoom_in(project, None) =>
                            {
                                changed = true;
                            }
                            bevel::Key::Char('-')
                                if document.client_state.zoom_out(project, None) =>
                            {
                                changed = true;
                            }
                            bevel::Key::Char('0') if document.client_state.reset_zoom(project) => {
                                changed = true;
                            }
                            _ => {}
                        }
                    }
                }
                ClientViewEvent::Mouse(event) => {
                    let outcome = document.client_state.handle_mouse(project, event);
                    changed = outcome.changed;
                }
            }
            if changed {
                refresh_document(ui, document, project, source, thumbs);
            }
        }
        GfxMsg::DocClientAction { action, .. } => {
            let changed = match action {
                crate::msg::ClientViewAction::ZoomIn => {
                    document.client_state.zoom_in(project, None)
                }
                crate::msg::ClientViewAction::ZoomOut => {
                    document.client_state.zoom_out(project, None)
                }
                crate::msg::ClientViewAction::ResetZoom => {
                    document.client_state.reset_zoom(project)
                }
                crate::msg::ClientViewAction::Grid(checked) => {
                    if document.client_state.grid != *checked {
                        document.client_state.grid = *checked;
                        true
                    } else {
                        false
                    }
                }
                crate::msg::ClientViewAction::Play(checked) => {
                    let changed = document.client_state.playing != *checked;
                    document.animate = *checked;
                    document.playing = *checked;
                    document.client_state.playing = *checked;
                    if *checked {
                        document.clock = Clock::default();
                        document.client_state.clock = document.clock;
                    }
                    changed
                }
                crate::msg::ClientViewAction::Direction(direction) => {
                    document.direction = *direction;
                    document.client_state.direction = *direction;
                    document.client_state.direction_override = Some(*direction);
                    true
                }
                crate::msg::ClientViewAction::RandomPlace => {
                    document.client_state.random_next_place(project).is_some()
                }
                crate::msg::ClientViewAction::Fit => {
                    let tables = source.client_tables();
                    let Some(entry) = document.selected.and_then(|i| document.entries.get(i))
                    else {
                        return false;
                    };
                    let graphic = i64::from(entry.id);
                    let (frame, effect_frame) = match document.kind {
                        GfxDocKind::Npc => (npc_frame(document, &tables, graphic), 0),
                        GfxDocKind::Paperdoll(_) | GfxDocKind::Bodies => {
                            (character_frame(document), 0)
                        }
                        GfxDocKind::Effect => (0, effect_frame(document, &tables, graphic)),
                        _ => (0, 0),
                    };
                    let subject = match document.kind {
                        GfxDocKind::Npc => ClientSubject::Npc {
                            graphic,
                            direction: document.direction,
                            action: document.npc_action,
                            frame,
                        },
                        GfxDocKind::Paperdoll(kind) => ClientSubject::Paperdoll {
                            kind,
                            value: entry.id,
                            offset: 0,
                            gender: if gfx_lib::paperdoll_is_male(&document.file) {
                                Gender::Male
                            } else {
                                Gender::Female
                            },
                            direction: document.direction,
                            action: document.character_action,
                            frame,
                            weapon: PreviewWeapon::Any,
                        },
                        GfxDocKind::Bodies => ClientSubject::Body {
                            skin: entry.id,
                            gender: if document.male {
                                Gender::Male
                            } else {
                                Gender::Female
                            },
                            direction: document.direction,
                            action: document.character_action,
                            frame,
                            weapon: PreviewWeapon::Any,
                        },
                        GfxDocKind::Effect => ClientSubject::Effect {
                            graphic,
                            frame: effect_frame,
                            direction: document.direction,
                            target: document.effect_target,
                        },
                        _ => return false,
                    };
                    let outfit = source.project_outfit();
                    document
                        .client_state
                        .fit(project, source, &subject, &outfit)
                }
                crate::msg::ClientViewAction::NextLayer
                | crate::msg::ClientViewAction::PickPlace => false,
            };
            if changed {
                refresh_document(ui, document, project, source, thumbs);
            }
        }
        GfxMsg::DocEffectTarget { on_npc, .. } => {
            let target = if *on_npc {
                EffectTarget::Npc
            } else {
                EffectTarget::Character
            };
            if document.effect_target != target {
                document.effect_target = target;
                refresh_document(ui, document, project, source, thumbs);
            }
        }
        _ => return false,
    }
    true
}

/// Usage lists for every entry of `file`, computed in one pass over the
/// project's table rows (and the already-built map index when this is a map
/// library), rather than scanning all tables once per entry.
fn entries_usage(
    project: &Project,
    file: &str,
    entries: &[GfxEntry],
    map_index: Option<&MapUsageIndex>,
) -> Vec<Vec<GfxUsage>> {
    let mut by_value = records_using_all(project, file);
    entries
        .iter()
        .map(|entry| {
            let mut usage = Vec::new();
            if let Some(index) = map_index {
                for use_entry in index.usage(file, entry.id) {
                    usage.push(GfxUsage {
                        table: "maps".to_owned(),
                        key: use_entry.map.clone(),
                        name: use_entry.name.clone(),
                        position: Some((use_entry.x, use_entry.y)),
                    });
                }
            }
            if let Some(mut records) = by_value.remove(&entry.id) {
                usage.append(&mut records);
            }
            sort_usages(&mut usage);
            usage
        })
        .collect()
}

/// All record usages of `file`'s graphics values in one pass over the tables.
fn records_using_all(project: &Project, file: &str) -> BTreeMap<u32, Vec<GfxUsage>> {
    let doll_kind = gfx_usage::library_equipment_slot(file);
    let mut by_value: BTreeMap<u32, Vec<GfxUsage>> = BTreeMap::new();
    for (table, records) in &project.tables {
        let Some(schema) = project.schema(table) else {
            continue;
        };
        let matching_fields: Vec<&str> = schema
            .fields
            .iter()
            .filter(|field| {
                field.roles.iter().any(|role| match role {
                    Role::Graphic(Some(gfx_file)) => gfx_file == file,
                    Role::DollGraphic => doll_kind.is_some(),
                    _ => false,
                })
            })
            .map(|field| field.name.as_str())
            .collect();
        if matching_fields.is_empty() {
            continue;
        }
        let name_field = schema.fields.iter().find(|field| field.role(&Role::Name));
        for (key, record) in records {
            if doll_kind.is_some() && !item_slot_matches(schema, record, doll_kind) {
                continue;
            }
            let mut values = BTreeSet::new();
            for field in &matching_fields {
                if let Some(Value::Int(raw)) = record.get(*field)
                    && *raw >= 0
                    && let Ok(value) = u32::try_from(*raw)
                {
                    values.insert(value);
                }
            }
            if values.is_empty() {
                continue;
            }
            let name = name_field
                .and_then(|field| record.get(&field.name))
                .and_then(|value| match value {
                    Value::Str(text) if !text.trim().is_empty() => Some(text.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| key.as_str().to_owned());
            for value in values {
                by_value.entry(value).or_default().push(GfxUsage {
                    table: table.clone(),
                    key: key.clone(),
                    name: name.clone(),
                    position: None,
                });
            }
        }
    }
    by_value
}

fn sort_usages(usages: &mut [GfxUsage]) {
    usages.sort_by(|left, right| {
        left.table
            .cmp(&right.table)
            .then_with(|| left.key.as_str().cmp(right.key.as_str()))
            .then_with(|| left.position.cmp(&right.position))
    });
}

/// Records using graphic value `value` in the given library, found purely by
/// schema roles (`graphic:<file>` and `doll_graphic`), plus maps for the map
/// layer libraries (`docs/rendering/map.md` §1.1).
pub fn records_using(project: &Project, file: &str, value: u32) -> Vec<GfxUsage> {
    records_using_indexed(project, file, value, None)
}

fn records_using_indexed(
    project: &Project,
    file: &str,
    value: u32,
    map_index: Option<&MapUsageIndex>,
) -> Vec<GfxUsage> {
    let mut out = Vec::new();
    if let Some(index) = map_index {
        for use_entry in index.usage(file, value) {
            out.push(GfxUsage {
                table: "maps".to_owned(),
                key: use_entry.map.clone(),
                name: use_entry.name.clone(),
                position: Some((use_entry.x, use_entry.y)),
            });
        }
    }
    let doll_kind = gfx_usage::library_equipment_slot(file);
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
                    key: key.clone(),
                    name,
                    position: None,
                });
            }
        }
    }
    sort_usages(&mut out);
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
    // The client draws only Weapon, Shield, Armor, Hat and Boots from an
    // item's `spec1` doll graphic, and both gendered libraries of a pair use
    // the same raw value (`K/Sys_players.cpp:542-549`; see `gfx_usage.rs`).
    gfx_usage::item_slot_kind_for_record(schema, record) == Some(kind)
}

/// A quick summary used by graphics tooltips.
pub fn usage_summary(usage: &[GfxUsage]) -> String {
    if usage.is_empty() {
        "(not used by any record)".to_owned()
    } else {
        usage
            .iter()
            .map(GfxUsage::label)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Builds a map from graphics values to the records using them, for pickers.
pub fn usage_map(
    project: &Project,
    file: &str,
    map_usage: &mut MapUsageCache,
) -> BTreeMap<u32, Vec<GfxUsage>> {
    let ids = project.gfx_ids(file);
    let entries = gfx_lib::group_entries(file, &ids);
    let map_index = gfx_usage::is_map_library(project, file).then(|| map_usage.get(project));
    let mut map = BTreeMap::new();
    for entry in entries {
        let usage = records_using_indexed(project, file, entry.id, map_index);
        if !usage.is_empty() {
            map.insert(entry.id, usage);
        }
    }
    map
}

const USAGE_ROW_HEIGHT: i32 = 20;

fn clear_usage_links(
    ui: &mut Ui<Msg>,
    links: &mut Vec<Handle<LinkLabel<Msg>>>,
    icons: &mut Vec<(Handle<LinkLabel<Msg>>, ThumbKey)>,
) {
    for link in links.drain(..) {
        ui.remove(link);
    }
    icons.clear();
}

fn sync_usage_links(
    ui: &mut Ui<Msg>,
    document: &mut GfxDocument,
    project: &Project,
    source: &AppBitmapSource,
    entry_index: usize,
    thumbs: Option<&ThumbService>,
) {
    if document.usage_links_for == Some(entry_index) {
        return;
    }
    clear_usage_links(
        ui,
        &mut document.usage_links,
        &mut document.usage_link_icons,
    );
    let usage = document.usage.get(entry_index).cloned().unwrap_or_default();
    ui[document.used_by_heading].set_caption(if usage.is_empty() {
        "Used by:".to_owned()
    } else {
        format!("Used by ({}):", usage.len())
    });
    if usage.is_empty() {
        ui[document.used_by_scroll].set_visible(false);
        ui[document.used_by_empty].set_visible(true);
    } else {
        ui[document.used_by_empty].set_visible(false);
        ui[document.used_by_scroll].set_visible(true);
        let widgets = populate_usage_links(ui, document.used_by_scroll, project, &usage, thumbs);
        document.usage_links = widgets.links;
        document.usage_link_icons = widgets.icons;
    }
    document.usage_links_for = Some(entry_index);
    let (detail_w, detail_h) = document.detail_size;
    layout_details(ui, document, project, source, detail_w, detail_h);
}

/// Link widgets created for one used-by list; icons still awaiting their
/// asynchronous 16x16 thumbnail carry their thumbnail key.
pub(crate) struct UsageLinkWidgets {
    pub links: Vec<Handle<LinkLabel<Msg>>>,
    pub icons: Vec<(Handle<LinkLabel<Msg>>, ThumbKey)>,
}

/// Adds one `LinkLabel` per usage (with the record's 16x16 icon) to `parent`.
pub(crate) fn populate_usage_links(
    ui: &mut Ui<Msg>,
    parent: Handle<ScrollBox>,
    project: &Project,
    usage: &[GfxUsage],
    thumbs: Option<&ThumbService>,
) -> UsageLinkWidgets {
    let mut links = Vec::with_capacity(usage.len());
    let mut icons = Vec::new();
    for (row, usage) in usage.iter().enumerate() {
        let message = match usage.position {
            Some((x, y)) => Msg::Gfx(GfxMsg::OpenMapTile {
                map: usage.key.clone(),
                tile: (x, y),
            }),
            None => match usage.record_source() {
                Some(source) => Msg::Editor(EditorMsg::OpenSource {
                    source,
                    state: None,
                }),
                None => continue,
            },
        };
        let (image, icon_key) = usage_icon(project, usage, thumbs);
        let link = ui.add(
            parent,
            LinkLabel::new(usage.label())
                .image(image)
                .bounds(4, 4 + row as i32 * USAGE_ROW_HEIGHT, 10, 15)
                .on_click(message),
        );
        links.push(link);
        if let Some(key) = icon_key {
            icons.push((link, key));
        }
    }
    UsageLinkWidgets { links, icons }
}

fn usage_icon(
    project: &Project,
    usage: &GfxUsage,
    thumbs: Option<&ThumbService>,
) -> (Image, Option<ThumbKey>) {
    if usage.table == "maps" {
        return (table_icon("maps"), None);
    }
    let table = usage.table.as_str();
    let record = project
        .tables
        .get(table)
        .and_then(|records| records.get(&usage.key));
    let key = record.and_then(|record| record_icon(project, table, record));
    let image = match &key {
        Some(key) => thumbs
            .and_then(|service| service.request(key.clone()))
            .unwrap_or_else(|| table_icon(table)),
        None => table_icon(table),
    };
    (image, key)
}

/// Applies a finished record-icon thumbnail to matching graphics-document
/// used-by links.
pub fn apply_thumb_ready(
    ui: &mut Ui<Msg>,
    documents: &mut [Document],
    key: &ThumbKey,
    image: &Image,
) {
    for document in documents {
        let Some(gfx) = document.gfx.as_mut() else {
            continue;
        };
        if let Some(entry_id) = key.entry_id()
            && gfx.file == key.gfx_file
            && let Some(&slot) = gfx.image_slots.get(&entry_id)
            && gfx.entries.iter().any(|entry| entry.id == entry_id)
            && gfx.images.set(slot, image.clone())
        {
            gfx.image_indices.insert(entry_id, slot);
            ui[gfx.list].set_image(slot, image.clone());
        }
        for (handle, icon_key) in &gfx.usage_link_icons {
            if icon_key == key {
                ui[*handle].set_image(Some(image.clone()));
            }
        }
    }
}

/// Re-requests the thumbnails of entries whose bitmap changed without rebuilding
/// the entry list, usage or project tree. Returns false when the change added
/// or removed entries, so the caller should do a full reload.
pub fn apply_bitmaps_changed(
    ui: &mut Ui<Msg>,
    document: &mut GfxDocument,
    project: &Project,
    source: &AppBitmapSource,
    thumbs: Option<&ThumbService>,
    changed_resources: &[u32],
) -> bool {
    if changed_resources.is_empty() {
        return false;
    }
    let layout = gfx_lib::library_info(&document.file).map(|info| info.layout);
    let ids = project.gfx_ids(&document.file);
    let project_entries = if document.resources_mode {
        gfx_lib::group_resources(&ids)
    } else {
        gfx_lib::group_entries_with_body_skins(
            &document.file,
            &ids,
            gfx_preview::body_skins(source),
        )
    };
    let same_entry = |entry_id: u32| -> bool {
        let Some(project_entry) = project_entries.iter().find(|entry| entry.id == entry_id) else {
            return false;
        };
        document
            .entries
            .iter()
            .find(|entry| entry.id == entry_id)
            .is_some_and(|entry| entry.resources == project_entry.resources)
    };
    let mut affected: Vec<u32> = Vec::new();
    if layout == Some(LibraryLayout::CharacterBodies) {
        let body_sheet_changed = changed_resources
            .iter()
            .any(|resource| gfx_lib::BODY_SHEETS.contains(resource));
        if body_sheet_changed {
            if gfx_preview::body_skins(source) != document.body_skins {
                return false;
            }
            if document.resources_mode {
                for resource in changed_resources {
                    if !same_entry(*resource) {
                        return false;
                    }
                    if !affected.contains(resource) {
                        affected.push(*resource);
                    }
                }
            } else {
                let project_ids: Vec<u32> = project_entries.iter().map(|entry| entry.id).collect();
                let document_ids: Vec<u32> =
                    document.entries.iter().map(|entry| entry.id).collect();
                if project_ids != document_ids {
                    return false;
                }
                affected.extend(document_ids);
            }
        } else {
            if !document.resources_mode {
                return false;
            }
            for resource in changed_resources {
                if !same_entry(*resource) {
                    return false;
                }
                if !affected.contains(resource) {
                    affected.push(*resource);
                }
            }
        }
    } else {
        for resource in changed_resources {
            let entry_id = match layout {
                Some(LibraryLayout::Resources) => *resource,
                Some(LibraryLayout::OffsetResources { .. }) | Some(LibraryLayout::Sheets(_)) => {
                    match gfx_lib::entry_id_for_resource(&document.file, *resource) {
                        Some(entry_id) => entry_id,
                        None => return false,
                    }
                }
                _ => return false,
            };
            if !same_entry(entry_id) {
                return false;
            }
            if !affected.contains(&entry_id) {
                affected.push(entry_id);
            }
        }
    }
    if affected.is_empty() {
        return false;
    }
    for &entry_id in &affected {
        let Some(entry) = document
            .entries
            .iter()
            .find(|entry| entry.id == entry_id)
            .cloned()
        else {
            return false;
        };
        if let Some(thumbs) = thumbs
            && let Some(image) =
                thumbs.request_entry_priority(&document.file, &entry, ThumbSize::Large64)
            && let Some(&slot) = document.image_slots.get(&entry.id)
            && document.images.set(slot, image.clone())
        {
            document.image_indices.insert(entry.id, slot);
            ui[document.list].set_image(slot, image);
        }
    }
    if let Ok(mut model) = document.tooltip_model.lock() {
        for entry_id in &affected {
            model.images.remove(entry_id);
        }
    }
    let selected_affected = document
        .selected
        .and_then(|index| document.entries.get(index))
        .is_some_and(|entry| affected.contains(&entry.id));
    if selected_affected {
        refresh_document(ui, document, project, source, thumbs);
    }
    true
}
