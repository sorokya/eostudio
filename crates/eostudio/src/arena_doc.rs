//! The arena page: a map picture with numbered waiting and arena tiles, and
//! the normal arena fields and places list beside it.
//!
//! The map uses the shared map renderer with entity markers off, plus two
//! distinct tile markers (an amber ring for a waiting tile and a blue filled
//! diamond with a cross for an arena tile) and a numbered line between each
//! pair. All edits go through the record's undo stack as ordinary commands.

use std::sync::Arc;

use bevel::{
    Align, Bevel, Button, Canvas, CheckBox, ColorRole, Column, Cursor, Edit, GroupBox, Handle,
    KeyEvent, Label, ListItem, ListView, MouseButton, MouseEvent, MouseKind, Panel, Point, Rect,
    SpinEdit, Ui, Viewport, WidgetId,
};
use eostudio::thumbs::ThumbService;
use eostudio_core::edit::{Command, FieldPath, RecordRef};
use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, map_height, map_width, spec_attr_str, spec_i32_at, spec_variant,
};
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldType, Role, Schema};
use eostudio_formats::arenas as arena_format;
use eostudio_formats::arenas::Place;
use eostudio_render::Clock;
use eostudio_render::gpu::SceneViewport;
use eostudio_render::map::{MapRenderOptions, MapSceneCache, tile_to_view, view_to_tile};

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::editor::ref_field::{self, RefField};
use crate::map_doc::{
    camera_for_center, center_tile_for_camera, next_zoom_in, next_zoom_out, pan_camera_for_drag,
    zoom_camera_around,
};
use crate::msg::Msg;
use crate::shell::status;

pub(crate) type ArenaPair = ((i32, i32), (i32, i32));

const ROW_HEIGHT: i32 = 21;
const LABEL_H: i32 = 14;
const GROUP_TOP: i32 = 22;

/// One field's schema-derived names for the arena table.
#[derive(Debug, Clone)]
pub(crate) struct ArenaFields {
    pub(crate) map: String,
    pub(crate) enabled: String,
    pub(crate) time: String,
    pub(crate) fighters: String,
    pub(crate) places: String,
    pub(crate) from_x: String,
    pub(crate) from_y: String,
    pub(crate) to_x: String,
    pub(crate) to_y: String,
}

fn schema_field<'a>(schema: &'a Schema, role: &Role) -> Option<&'a Field> {
    schema.fields.iter().find(|field| field.role(role))
}

fn fields_for(schema: &Schema) -> ArenaFields {
    let map = schema_field(schema, &Role::ArenaMap)
        .map(|field| field.name.clone())
        .unwrap_or_else(|| "map".to_owned());
    let enabled = schema
        .fields
        .iter()
        .find(|field| field.name == "enabled")
        .or_else(|| {
            schema
                .fields
                .iter()
                .find(|field| matches!(field.ty, FieldType::Bool))
        })
        .map(|field| field.name.clone())
        .unwrap_or_else(|| "enabled".to_owned());
    let time = schema_field(schema, &Role::ArenaTime)
        .map(|field| field.name.clone())
        .unwrap_or_else(|| "time".to_owned());
    let fighters = schema_field(schema, &Role::ArenaFighters)
        .map(|field| field.name.clone())
        .unwrap_or_else(|| "fighters".to_owned());
    let places_field = schema_field(schema, &Role::ArenaPlaces);
    let places = places_field
        .map(|field| field.name.clone())
        .unwrap_or_else(|| "places".to_owned());
    let empty = Vec::new();
    let inner = places_field
        .and_then(|field| match &field.ty {
            FieldType::List { item, .. } => match item.as_ref() {
                FieldType::Struct(fields) => Some(fields),
                _ => None,
            },
            _ => None,
        })
        .unwrap_or(&empty);
    let named = |role: &Role, fallback: &str| {
        inner
            .iter()
            .find(|field| field.role(role))
            .map(|field| field.name.clone())
            .unwrap_or_else(|| fallback.to_owned())
    };
    ArenaFields {
        map,
        enabled,
        time,
        fighters,
        places,
        from_x: named(&Role::CoordX(Some("from".to_owned())), "from_x"),
        from_y: named(&Role::CoordY(Some("from".to_owned())), "from_y"),
        to_x: named(&Role::CoordX(Some("to".to_owned())), "to_x"),
        to_y: named(&Role::CoordY(Some("to".to_owned())), "to_y"),
    }
}

/// Messages from the arena page.
#[derive(Debug, Clone)]
pub enum ArenaMsg {
    SelectPlace {
        doc: crate::documents::DocKey,
        row: Option<usize>,
    },
    SetEnabled {
        doc: crate::documents::DocKey,
        on: bool,
    },
    SetTime {
        doc: crate::documents::DocKey,
        text: String,
    },
    SetFighters {
        doc: crate::documents::DocKey,
        value: i32,
    },
    SetPlaceCoord {
        doc: crate::documents::DocKey,
        row: usize,
        field: PlaceCoord,
        value: i32,
    },
    AddPlace {
        doc: crate::documents::DocKey,
    },
    DeletePlace {
        doc: crate::documents::DocKey,
    },
    PickOnMap {
        doc: crate::documents::DocKey,
    },
    MapMouse {
        doc: crate::documents::DocKey,
        event: MouseEvent,
    },
    MapKey {
        doc: crate::documents::DocKey,
        event: KeyEvent,
    },
    MapResize {
        doc: crate::documents::DocKey,
        width: i32,
        height: i32,
    },
    /// The map context menu asked to open this map's arena record.
    OpenForMap {
        map: Key,
    },
    /// The map context menu asked to create an arena for this map.
    NewForMap {
        map: Key,
    },
}

/// Which tile of a place a coordinate message edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceCoord {
    FromX,
    FromY,
    ToX,
    ToY,
}

#[derive(Debug, Clone, PartialEq)]
struct PlaceDrag {
    row: usize,
    from: bool,
    start_tile: (i32, i32),
    start_camera: (f64, f64),
}

#[derive(Debug, Clone)]
struct PanDrag {
    start: Point,
    camera: (f64, f64),
}

/// The widgets and transient state of one arena record document.
#[derive(Debug, Clone)]
pub struct ArenaUi {
    pub(crate) root: Handle<Panel>,
    pub target: RecordRef,
    pub(crate) fields: ArenaFields,
    pub map_field: RefField,
    pub viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub overlay: Handle<Canvas<Msg>>,
    pub map_group: Handle<GroupBox>,
    pub arena_group: Handle<GroupBox>,
    pub places_group: Handle<GroupBox>,
    pub add_button: Handle<Button<Msg>>,
    pub delete_button: Handle<Button<Msg>>,
    pub pick_button: Handle<Button<Msg>>,
    pub map_label: Handle<Label>,
    pub enabled_check: Handle<CheckBox<Msg>>,
    pub time_label: Handle<Label>,
    pub time_edit: Handle<Edit<Msg>>,
    pub time_unit: Handle<Label>,
    pub fighters_label: Handle<Label>,
    pub fighters_spin: Handle<SpinEdit<Msg>>,
    pub legend: Handle<Canvas<Msg>>,
    pub list: Handle<ListView<Msg>>,
    pub from_x_label: Handle<Label>,
    pub from_y_label: Handle<Label>,
    pub to_x_label: Handle<Label>,
    pub to_y_label: Handle<Label>,
    pub from_x_spin: Handle<SpinEdit<Msg>>,
    pub from_y_spin: Handle<SpinEdit<Msg>>,
    pub to_x_spin: Handle<SpinEdit<Msg>>,
    pub to_y_spin: Handle<SpinEdit<Msg>>,
    pub off_map_label: Handle<Label>,
    pub live_label: Handle<Label>,
    pub camera: (f64, f64),
    pub center: (i32, i32),
    pub zoom: u16,
    pub view_size: (i32, i32),
    pub map_key: Option<Key>,
    pub auto_fit: bool,
    pub grid_backdrop: bool,
    pub selection_initialized: bool,
    pub help_entries: Vec<(WidgetId, String, String)>,
    pub selected_place: Option<usize>,
    pub hover_place: Option<usize>,
    pub hover_tile: Option<(i32, i32)>,
    pub add_mode: bool,
    pub add_from: Option<(i32, i32)>,
    pub pick_row: Option<usize>,
    pub pick_from: Option<(i32, i32)>,
    drag: Option<PlaceDrag>,
    drag_tile: Option<(i32, i32)>,
    pan: Option<PanDrag>,
    clock: Clock,
}

fn default_record<'a>(project: &'a Project, target: &RecordRef) -> Option<&'a Record> {
    project
        .tables
        .get(&target.table)
        .and_then(|records| records.get(&target.key))
}

fn fields_of(project: &Project) -> Option<&Schema> {
    project.schema("arenas")
}

fn record_places(project: &Project, target: &RecordRef) -> Vec<Place> {
    let Some(schema) = fields_of(project) else {
        return Vec::new();
    };
    let Some(record) = default_record(project, target) else {
        return Vec::new();
    };
    arena_format::extract(schema, record, 0).places
}

fn record_map_key(project: &Project, target: &RecordRef) -> Option<Key> {
    let schema = fields_of(project)?;
    let record = default_record(project, target)?;
    let fields = fields_for(schema);
    match record.get(&fields.map)? {
        Value::Ref(RefValue::Key(key)) => Some(key.clone()),
        _ => None,
    }
}

fn record_time(project: &Project, target: &RecordRef) -> i64 {
    let Some(schema) = fields_of(project) else {
        return 0;
    };
    let Some(record) = default_record(project, target) else {
        return 0;
    };
    arena_format::extract(schema, record, 0).time_ticks
}

fn record_fighters(project: &Project, target: &RecordRef) -> i64 {
    let Some(schema) = fields_of(project) else {
        return 0;
    };
    let Some(record) = default_record(project, target) else {
        return 0;
    };
    arena_format::extract(schema, record, 0).fighters
}

fn record_enabled(project: &Project, target: &RecordRef) -> bool {
    let Some(schema) = fields_of(project) else {
        return false;
    };
    let Some(record) = default_record(project, target) else {
        return false;
    };
    let fields = fields_for(schema);
    matches!(record.get(&fields.enabled), Some(Value::Bool(true)))
}

fn place_coord_path(fields: &ArenaFields, row: usize, coord: PlaceCoord) -> FieldPath {
    let name = match coord {
        PlaceCoord::FromX => &fields.from_x,
        PlaceCoord::FromY => &fields.from_y,
        PlaceCoord::ToX => &fields.to_x,
        PlaceCoord::ToY => &fields.to_y,
    };
    FieldPath::new(format!("{}[{row}].{name}", fields.places))
}

fn tile_in_map(map: &CoreMapDocument, schema: &Schema, tile: (i32, i32)) -> bool {
    tile.0 >= 0
        && tile.1 >= 0
        && tile.0 <= map_width(map, schema)
        && tile.1 <= map_height(map, schema)
}

fn tile_is_wall(map: &CoreMapDocument, schema: &Schema, tile: (i32, i32)) -> bool {
    let Some(value) = spec_i32_at(map, schema, tile.0, tile.1) else {
        return false;
    };
    let variant = spec_variant(schema, value).unwrap_or("");
    let glyph = spec_attr_str(schema, value, "glyph").unwrap_or("");
    variant.eq_ignore_ascii_case("wall") || glyph.eq_ignore_ascii_case("wall")
}

fn tile_screen(arena: &ArenaUi, tile: (i32, i32)) -> (i32, i32) {
    let (origin_x, origin_y) = tile_to_view((0, 0), tile);
    let zoom = f64::from(arena.zoom.max(1)) / 100.0;
    (
        ((f64::from(origin_x + 32) - arena.camera.0) * zoom).round() as i32,
        ((f64::from(origin_y + 16) - arena.camera.1) * zoom).round() as i32,
    )
}

fn tile_at_screen(arena: &ArenaUi, point: Point) -> (i32, i32) {
    let zoom = f64::from(arena.zoom.max(1)) / 100.0;
    let view_x = (arena.camera.0 + f64::from(point.x) * 100.0 / (zoom * 100.0)).floor() as i32;
    let view_y = (arena.camera.1 + f64::from(point.y) * 100.0 / (zoom * 100.0)).floor() as i32;
    view_to_tile((0, 0), (view_x, view_y))
}

fn place_center(project: &Project, map_key: &Key) -> (i32, i32) {
    let Some(schema) = project.map_schema() else {
        return (0, 0);
    };
    let Some(map) = project.map_documents.get(map_key) else {
        return (0, 0);
    };
    (map_width(map, schema) / 2, map_height(map, schema) / 2)
}

/// Builds the arena page widgets under `root` (called from the record editor
/// builder for arena records).
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_ui(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    doc: crate::documents::DocKey,
    target: RecordRef,
    project: &Project,
    source: &AppBitmapSource,
) -> ArenaUi {
    let schema = fields_of(project).expect("arena schema");
    let fields = fields_for(schema);
    let arena_root = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .visible(true)
            .bounds(0, 0, 900, 560),
    );
    let map_group = ui.add(
        arena_root,
        GroupBox::new("Map")
            .with_hint("Waiting tiles and arena tiles on the arena map")
            .bounds(0, 0, 500, 300),
    );
    let add_button = ui.add(
        map_group,
        Button::new("Add Place")
            .with_accessible_name("Add Place")
            .with_hint("Click the waiting tile, then the arena tile (Esc cancels)")
            .bounds(8, GROUP_TOP, 88, 23)
            .on_click(Msg::Arena(ArenaMsg::AddPlace { doc: doc.clone() })),
    );
    let delete_button = ui.add(
        map_group,
        Button::new("Delete")
            .with_accessible_name("Delete Place")
            .with_hint("Remove the selected place")
            .bounds(102, GROUP_TOP, 64, 23)
            .on_click(Msg::Arena(ArenaMsg::DeletePlace { doc: doc.clone() })),
    );
    let legend = ui.add(
        map_group,
        Canvas::new()
            .with_accessible_name("Arena marker legend")
            .mouse_transparent(true)
            .focusable(false)
            .bounds(174, GROUP_TOP + 1, 180, 18),
    );
    let live_label = ui.add(
        map_group,
        Label::new("")
            .show_accel_char(false)
            .bounds(8, GROUP_TOP + 24, 280, LABEL_H),
    );
    let viewport = ui.add(
        map_group,
        Viewport::new(SceneViewport::new(source.clone()))
            .with_accessible_name("Arena map")
            .align(Align::None)
            .focusable(false)
            .bounds(4, GROUP_TOP + 42, 492, 240),
    );
    let overlay = ui.add(
        map_group,
        Canvas::new()
            .with_accessible_name("Arena map places")
            .with_accessible_description(
                "Arena map. Drag a waiting or arena tile to move it; right-drag or middle-drag pans; the wheel zooms.",
            )
            .focusable(true)
            .cursor(Cursor::Arrow)
            .bounds(4, GROUP_TOP + 42, 492, 240)
            .on_mouse({
                let doc = doc.clone();
                move |event| Some(Msg::Arena(ArenaMsg::MapMouse { doc: doc.clone(), event }))
            })
            .on_key({
                let doc = doc.clone();
                move |event| {
                    (event.pressed && matches!(event.key, bevel::Key::Escape | bevel::Key::Delete))
                        .then(|| {
                            Msg::Arena(ArenaMsg::MapKey {
                                doc: doc.clone(),
                                event: event.clone(),
                            })
                        })
                }
            })
            .on_resize({
                let doc = doc.clone();
                move |size| {
                    Msg::Arena(ArenaMsg::MapResize {
                        doc: doc.clone(),
                        width: size.width,
                        height: size.height,
                    })
                }
            }),
    );

    let arena_group = ui.add(
        arena_root,
        GroupBox::new("Arena")
            .with_hint("Arena settings")
            .bounds(0, 0, 330, 142),
    );
    let map_label = ui.add(arena_group, Label::new("&Map:").bounds(10, 23, 54, LABEL_H));
    let map_field = ref_field::build_ref_field(
        ui,
        arena_group,
        &doc,
        &FieldPath::new(&fields.map),
        64,
        20,
        230,
        "The map where rounds run.".to_owned(),
    );
    let enabled_check = ui.add(
        arena_group,
        CheckBox::new("Enabled")
            .with_accessible_name("Enabled")
            .with_hint("Run rounds on this arena.")
            .bounds(10, 55, 110, 17)
            .on_change({
                let doc = doc.clone();
                move |on| {
                    Msg::Arena(ArenaMsg::SetEnabled {
                        doc: doc.clone(),
                        on,
                    })
                }
            }),
    );
    let time_label = ui.add(
        arena_group,
        Label::new("Time between rounds:")
            .show_accel_char(false)
            .bounds(10, 86, 132, LABEL_H),
    );
    let time_edit = ui.add(
        arena_group,
        Edit::new("")
            .with_accessible_name("Time between rounds in seconds")
            .with_hint("Time between rounds in seconds.")
            .bounds(148, 82, 76, ROW_HEIGHT)
            .on_change({
                let doc = doc.clone();
                move |text| {
                    Msg::Arena(ArenaMsg::SetTime {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let time_unit = ui.add(
        arena_group,
        Label::new("s")
            .show_accel_char(false)
            .bounds(232, 86, 18, LABEL_H),
    );
    let fighters_label = ui.add(
        arena_group,
        Label::new("Wait while this many fight:")
            .show_accel_char(false)
            .bounds(10, 114, 132, LABEL_H),
    );
    let fighters_spin = ui.add(
        arena_group,
        SpinEdit::new()
            .range(0, 252)
            .with_value(0)
            .with_accessible_name("Wait while this many are fighting")
            .with_hint("A round waits while this many or more players are still fighting.")
            .bounds(148, 110, 76, ROW_HEIGHT)
            .on_change({
                let doc = doc.clone();
                move |value| {
                    Msg::Arena(ArenaMsg::SetFighters {
                        doc: doc.clone(),
                        value,
                    })
                }
            }),
    );

    let places_group = ui.add(
        arena_root,
        GroupBox::new("Places")
            .with_hint("Waiting tile to arena tile pairs")
            .bounds(0, 0, 330, 300),
    );
    let list = ui.add(
        places_group,
        ListView::new()
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .with_accessible_name("Places")
            .row_select(true)
            .show_header(true)
            .column(Column::new("#").with_width(30))
            .column(Column::new("From").with_width(100))
            .column(Column::new("To").with_width(100))
            .bounds(10, 14, 300, 150)
            .on_change({
                let doc = doc.clone();
                move |row| {
                    Msg::Arena(ArenaMsg::SelectPlace {
                        doc: doc.clone(),
                        row,
                    })
                }
            }),
    );
    let from_x_label = ui.add(
        places_group,
        Label::new("From X:")
            .show_accel_char(false)
            .bounds(10, 182, 48, LABEL_H),
    );
    let from_x_spin = ui.add(
        places_group,
        SpinEdit::new()
            .range(0, 252)
            .with_value(0)
            .with_accessible_name("From X")
            .bounds(60, 178, 72, ROW_HEIGHT)
            .on_change({
                let doc = doc.clone();
                move |value| {
                    Msg::Arena(ArenaMsg::SetPlaceCoord {
                        doc: doc.clone(),
                        row: usize::MAX,
                        field: PlaceCoord::FromX,
                        value,
                    })
                }
            }),
    );
    let from_y_label = ui.add(
        places_group,
        Label::new("From Y:")
            .show_accel_char(false)
            .bounds(146, 182, 48, LABEL_H),
    );
    let from_y_spin = ui.add(
        places_group,
        SpinEdit::new()
            .range(0, 252)
            .with_value(0)
            .with_accessible_name("From Y")
            .bounds(196, 178, 72, ROW_HEIGHT)
            .on_change({
                let doc = doc.clone();
                move |value| {
                    Msg::Arena(ArenaMsg::SetPlaceCoord {
                        doc: doc.clone(),
                        row: usize::MAX,
                        field: PlaceCoord::FromY,
                        value,
                    })
                }
            }),
    );
    let to_x_label = ui.add(
        places_group,
        Label::new("To X:")
            .show_accel_char(false)
            .bounds(10, 210, 48, LABEL_H),
    );
    let to_x_spin = ui.add(
        places_group,
        SpinEdit::new()
            .range(0, 252)
            .with_value(0)
            .with_accessible_name("To X")
            .bounds(60, 206, 72, ROW_HEIGHT)
            .on_change({
                let doc = doc.clone();
                move |value| {
                    Msg::Arena(ArenaMsg::SetPlaceCoord {
                        doc: doc.clone(),
                        row: usize::MAX,
                        field: PlaceCoord::ToX,
                        value,
                    })
                }
            }),
    );
    let to_y_label = ui.add(
        places_group,
        Label::new("To Y:")
            .show_accel_char(false)
            .bounds(146, 210, 48, LABEL_H),
    );
    let to_y_spin = ui.add(
        places_group,
        SpinEdit::new()
            .range(0, 252)
            .with_value(0)
            .with_accessible_name("To Y")
            .bounds(196, 206, 72, ROW_HEIGHT)
            .on_change({
                let doc = doc.clone();
                move |value| {
                    Msg::Arena(ArenaMsg::SetPlaceCoord {
                        doc: doc.clone(),
                        row: usize::MAX,
                        field: PlaceCoord::ToY,
                        value,
                    })
                }
            }),
    );
    let off_map_label = ui.add(
        places_group,
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .text_color(ColorRole::ErrorText)
            .bounds(10, 232, 260, LABEL_H)
            .visible(false),
    );
    let pick_button = ui.add(
        places_group,
        Button::new("Pick on Map")
            .with_accessible_name("Pick on Map")
            .with_hint("Pick the waiting tile, then the arena tile (Esc cancels)")
            .bounds(10, 254, 112, 23)
            .on_click(Msg::Arena(ArenaMsg::PickOnMap { doc: doc.clone() })),
    );

    let help_entries = arena_help_entries(
        schema,
        &fields,
        &map_field,
        enabled_check,
        time_edit,
        fighters_spin,
        list,
        from_x_spin,
        from_y_spin,
        to_x_spin,
        to_y_spin,
        overlay,
        add_button,
        delete_button,
        pick_button,
    );

    let mut arena = ArenaUi {
        root: arena_root,
        target,
        fields,
        map_field,
        viewport,
        overlay,
        map_group,
        arena_group,
        places_group,
        add_button,
        delete_button,
        pick_button,
        map_label,
        enabled_check,
        time_label,
        time_edit,
        time_unit,
        fighters_label,
        fighters_spin,
        legend,
        list,
        from_x_label,
        from_y_label,
        to_x_label,
        to_y_label,
        from_x_spin,
        from_y_spin,
        to_x_spin,
        to_y_spin,
        off_map_label,
        live_label,
        camera: (0.0, 0.0),
        center: (0, 0),
        zoom: 100,
        view_size: (492, 240),
        map_key: None,
        auto_fit: true,
        grid_backdrop: false,
        selection_initialized: false,
        help_entries,
        selected_place: None,
        hover_place: None,
        hover_tile: None,
        add_mode: false,
        add_from: None,
        pick_row: None,
        pick_from: None,
        drag: None,
        drag_tile: None,
        pan: None,
        clock: Clock::default(),
    };
    layout(ui, &mut arena, 900, 620);
    arena
}

#[allow(clippy::too_many_arguments)]
fn arena_help_entries(
    schema: &Schema,
    fields: &ArenaFields,
    map_field: &RefField,
    enabled_check: Handle<CheckBox<Msg>>,
    time_edit: Handle<Edit<Msg>>,
    fighters_spin: Handle<SpinEdit<Msg>>,
    list: Handle<ListView<Msg>>,
    from_x_spin: Handle<SpinEdit<Msg>>,
    from_y_spin: Handle<SpinEdit<Msg>>,
    to_x_spin: Handle<SpinEdit<Msg>>,
    to_y_spin: Handle<SpinEdit<Msg>>,
    overlay: Handle<Canvas<Msg>>,
    add_button: Handle<Button<Msg>>,
    delete_button: Handle<Button<Msg>>,
    pick_button: Handle<Button<Msg>>,
) -> Vec<(WidgetId, String, String)> {
    let field_help = |field: &Field| {
        (
            crate::display::field_label(field),
            field.hints.help.clone().unwrap_or_default(),
        )
    };
    let by_role = |role: &Role| schema.fields.iter().find(|field| field.role(role));
    let by_name = |name: &str| schema.fields.iter().find(|field| field.name == name);
    let mut entries = Vec::new();
    let mut push = |id: WidgetId, label: String, body: String| {
        if !body.trim().is_empty() {
            entries.push((id, label, body));
        }
    };
    let map_meta = by_role(&Role::ArenaMap)
        .map(field_help)
        .unwrap_or_else(|| ("Map".to_owned(), String::new()));
    for id in [
        map_field.focus.id(),
        map_field.drop.id(),
        map_field.link.id(),
    ] {
        push(id, map_meta.0.clone(), map_meta.1.clone());
    }
    if let Some(field) = by_name(&fields.enabled) {
        let (label, help) = field_help(field);
        push(enabled_check.id(), label, help);
    }
    if let Some(field) = by_role(&Role::ArenaTime) {
        let (label, help) = field_help(field);
        let help = format!("{help} EOSERV and REOSERV only store whole seconds.");
        push(time_edit.id(), label, help);
    }
    if let Some(field) = by_role(&Role::ArenaFighters) {
        let (label, help) = field_help(field);
        push(fighters_spin.id(), label, help);
    }
    let places_field = by_role(&Role::ArenaPlaces);
    let inner_fields: Vec<Field> = places_field
        .and_then(|field| match &field.ty {
            FieldType::List { item, .. } => match item.as_ref() {
                FieldType::Struct(fields) => Some(fields.clone()),
                _ => None,
            },
            _ => None,
        })
        .unwrap_or_default();
    if let Some(field) = places_field {
        let (label, help) = field_help(field);
        push(list.id(), label, help);
    }
    let role_help = |role: &Role| {
        inner_fields
            .iter()
            .find(|field| field.role(role))
            .map(field_help)
            .unwrap_or_else(|| ("Tile".to_owned(), String::new()))
    };
    for (spin, role) in [
        (from_x_spin, Role::CoordX(Some("from".to_owned()))),
        (from_y_spin, Role::CoordY(Some("from".to_owned()))),
        (to_x_spin, Role::CoordX(Some("to".to_owned()))),
        (to_y_spin, Role::CoordY(Some("to".to_owned()))),
    ] {
        let (label, help) = role_help(&role);
        push(spin.id(), label, help);
    }
    push(
        overlay.id(),
        "Arena map".to_owned(),
        "Waiting tiles and arena tiles on the arena map. Drag a tile to move it; right-drag or middle-drag pans; the wheel zooms.".to_owned(),
    );
    push(
        add_button.id(),
        "Add Place".to_owned(),
        "Click the waiting tile, then the arena tile. Esc cancels.".to_owned(),
    );
    push(
        delete_button.id(),
        "Delete Place".to_owned(),
        "Remove the selected place.".to_owned(),
    );
    push(
        pick_button.id(),
        "Pick on Map".to_owned(),
        "Pick the waiting tile, then the arena tile for the selected place. Esc cancels."
            .to_owned(),
    );
    entries
}

/// Positions every arena page widget for `width × height`.
pub(crate) fn layout(ui: &mut Ui<Msg>, arena: &mut ArenaUi, width: i32, height: i32) {
    let width = width.max(420);
    let height = height.max(320);
    let margin = 8;
    let gap = 8;
    let right_w = ((width * 38) / 100)
        .clamp(300, 410)
        .min(width - margin * 2 - gap - 240);
    let left_w = (width - margin * 2 - gap - right_w).max(240);
    let right_x = margin + left_w + gap;
    let content_h = height - margin * 2;

    ui[arena.map_group].set_bounds(margin, margin, left_w, content_h);
    ui[arena.map_group].set_visible(true);
    let toolbar_y = GROUP_TOP;
    ui[arena.add_button].set_bounds(8, toolbar_y, 88, 23);
    ui[arena.delete_button].set_bounds(102, toolbar_y, 64, 23);
    let narrow = left_w < 360;
    if narrow {
        ui[arena.legend].set_bounds(8, toolbar_y + 24, (left_w - 16).max(150), 18);
        ui[arena.live_label].set_bounds(8, toolbar_y + 43, (left_w - 16).max(60), LABEL_H);
    } else {
        ui[arena.legend].set_bounds(174, toolbar_y + 1, (left_w - 182).max(150), 18);
        ui[arena.live_label].set_bounds(8, toolbar_y + 24, (left_w - 16).max(60), LABEL_H);
    }
    let map_top = if narrow {
        toolbar_y + 60
    } else {
        toolbar_y + 42
    };
    let map_view_h = (content_h - map_top - 24).max(110);
    ui[arena.viewport].set_bounds(4, map_top, left_w - 8, map_view_h);
    ui[arena.overlay].set_bounds(4, map_top, left_w - 8, map_view_h);

    let arena_h = 142;
    ui[arena.arena_group].set_bounds(right_x, margin, right_w, arena_h);
    ui[arena.places_group].set_bounds(
        right_x,
        margin + arena_h + gap,
        right_w,
        content_h - arena_h - gap,
    );
    let inner_w = (right_w - 24).max(160);
    let control_x = (right_w - 160).max(150);
    let control_w = 76;
    ui[arena.map_label].set_bounds(10, 23, 50, LABEL_H);
    arena.map_field.move_to(ui, 60, 20, inner_w - 50);
    ui[arena.enabled_check].set_bounds(10, 55, 110, 17);
    ui[arena.time_label].set_bounds(10, 86, control_x - 12, LABEL_H);
    ui[arena.time_edit].set_bounds(control_x, 82, control_w, ROW_HEIGHT);
    ui[arena.time_unit].set_bounds(control_x + control_w + 6, 86, 18, LABEL_H);
    ui[arena.fighters_label].set_bounds(10, 114, control_x - 12, LABEL_H);
    ui[arena.fighters_spin].set_bounds(control_x, 110, control_w, ROW_HEIGHT);

    let group_h = content_h - arena_h - gap;
    let list_h = (group_h - 125).max(48);
    ui[arena.list].set_bounds(10, 14, inner_w, list_h);
    let scrollbar = ui.theme_metrics().scrollbar_size.max(0);
    let usable = (inner_w - scrollbar - 8).max(80);
    let number_w = 30;
    let rest = (usable - number_w).max(40);
    let from_w = rest / 2;
    let to_w = rest - from_w;
    ui[arena.list].set_column_width(0, number_w);
    ui[arena.list].set_column_width(1, from_w);
    ui[arena.list].set_column_width(2, to_w);
    let detail_y = 14 + list_h + 8;
    ui[arena.from_x_label].set_bounds(10, detail_y + 4, 48, LABEL_H);
    ui[arena.from_x_spin].set_bounds(60, detail_y, 72, ROW_HEIGHT);
    ui[arena.from_y_label].set_bounds(140, detail_y + 4, 48, LABEL_H);
    ui[arena.from_y_spin].set_bounds(188, detail_y, 72, ROW_HEIGHT);
    let second_y = detail_y + 28;
    ui[arena.to_x_label].set_bounds(10, second_y + 4, 48, LABEL_H);
    ui[arena.to_x_spin].set_bounds(60, second_y, 72, ROW_HEIGHT);
    ui[arena.to_y_label].set_bounds(140, second_y + 4, 48, LABEL_H);
    ui[arena.to_y_spin].set_bounds(188, second_y, 72, ROW_HEIGHT);
    ui[arena.off_map_label].set_bounds(10, second_y + 24, inner_w, LABEL_H);
    ui[arena.pick_button].set_bounds(10, second_y + 42, 112, 23);
}

fn map_key_of(project: &Project, target: &RecordRef) -> Option<Key> {
    record_map_key(project, target)
}

fn has_graphics(project: &Project, schema: &Schema) -> bool {
    let Some(map_schema) = schema.map.as_ref() else {
        return false;
    };
    map_schema
        .graphic_layers
        .first()
        .and_then(|layer| project.graphics.files.get(&layer.gfx))
        .is_some_and(|gfx| !gfx.bitmaps.is_empty())
}

fn visible_tile_bounds(arena: &ArenaUi, map_w: i32, map_h: i32) -> (i32, i32, i32, i32) {
    let zoom = f64::from(arena.zoom.max(1)) / 100.0;
    let vx0 = arena.camera.0;
    let vy0 = arena.camera.1;
    let vx1 = vx0 + f64::from(arena.view_size.0.max(1)) * 100.0 / (zoom * 100.0);
    let vy1 = vy0 + f64::from(arena.view_size.1.max(1)) * 100.0 / (zoom * 100.0);
    let corners = [
        view_to_tile((0, 0), (vx0.floor() as i32, vy0.floor() as i32)),
        view_to_tile((0, 0), (vx1.floor() as i32, vy0.floor() as i32)),
        view_to_tile((0, 0), (vx0.floor() as i32, vy1.floor() as i32)),
        view_to_tile((0, 0), (vx1.floor() as i32, vy1.floor() as i32)),
    ];
    let min_x = corners.iter().map(|tile| tile.0).min().unwrap_or(0) - 2;
    let max_x = corners.iter().map(|tile| tile.0).max().unwrap_or(0) + 2;
    let min_y = corners.iter().map(|tile| tile.1).min().unwrap_or(0) - 2;
    let max_y = corners.iter().map(|tile| tile.1).max().unwrap_or(0) + 2;
    (
        min_x.clamp(0, map_w),
        max_x.clamp(0, map_w),
        min_y.clamp(0, map_h),
        max_y.clamp(0, map_h),
    )
}

fn tile_screen_at(camera: (f64, f64), zoom: u16, tile: (i32, i32)) -> (i32, i32) {
    let (origin_x, origin_y) = tile_to_view((0, 0), tile);
    let zoom = f64::from(zoom.max(1)) / 100.0;
    (
        ((f64::from(origin_x + 32) - camera.0) * zoom).round() as i32,
        ((f64::from(origin_y + 16) - camera.1) * zoom).round() as i32,
    )
}

fn marker_font() -> &'static bevel::Font {
    static FONT: std::sync::OnceLock<bevel::Font> = std::sync::OnceLock::new();
    FONT.get_or_init(|| {
        bevel::Font::from_bytes(crate::fonts::UI_SANS).expect("bundled UI font is valid")
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MarkerKind {
    Waiting,
    Arena,
}

const WAITING_RX: i32 = 14;
const WAITING_RY: i32 = 11;
const ARENA_HW: i32 = 12;
const ARENA_HH: i32 = 11;

fn fill_diamond(d: &mut bevel::Drawing, cx: i32, cy: i32, rx: i32, ry: i32, color: bevel::Color) {
    let ry = ry.max(1);
    for dy in -ry..=ry {
        let t = 1.0 - f64::from(dy.abs()) / f64::from(ry);
        let half = (f64::from(rx) * t).round() as i32;
        d.fill_rect(Rect::new(cx - half, cy + dy, half * 2 + 1, 1), color);
    }
}

fn fill_marker_shape(
    d: &mut bevel::Drawing,
    cx: i32,
    cy: i32,
    kind: MarkerKind,
    grow: i32,
    color: bevel::Color,
) {
    match kind {
        MarkerKind::Waiting => {
            fill_diamond(d, cx, cy, WAITING_RX + grow, WAITING_RY + grow, color);
        }
        MarkerKind::Arena => {
            d.fill_rect(
                Rect::new(
                    cx - ARENA_HW - grow,
                    cy - ARENA_HH - grow,
                    (ARENA_HW + grow) * 2 + 1,
                    (ARENA_HH + grow) * 2 + 1,
                ),
                color,
            );
        }
    }
}

fn marker_colors(kind: MarkerKind) -> (bevel::Color, bevel::Color) {
    match kind {
        MarkerKind::Waiting => (bevel::Color::rgb(0xf2b024), bevel::Color::rgb(0x5a3d08)),
        MarkerKind::Arena => (bevel::Color::rgb(0x2f8fe8), bevel::Color::rgb(0x0c2d52)),
    }
}

fn draw_marker_number(d: &mut bevel::Drawing, cx: i32, cy: i32, text: &str, color: bevel::Color) {
    let font = marker_font();
    let len = text.chars().count() as i32;
    let x = cx - (len * 7) / 2;
    let y = cy - 8;
    let outline = bevel::Color::rgb(0x101018);
    for (dx, dy) in [
        (-1, -1),
        (0, -1),
        (1, -1),
        (-1, 0),
        (1, 0),
        (-1, 1),
        (0, 1),
        (1, 1),
    ] {
        d.text_with(Point::new(x + dx, y + dy), text, outline, font, 12, true);
    }
    d.text_with(Point::new(x, y), text, color, font, 12, true);
}

fn draw_marker(
    d: &mut bevel::Drawing,
    cx: i32,
    cy: i32,
    kind: MarkerKind,
    number: Option<usize>,
    active: bool,
) {
    let (fill, outline) = marker_colors(kind);
    if active {
        fill_marker_shape(d, cx, cy, kind, 3, bevel::Color::rgb(0xfff3b0));
    }
    fill_marker_shape(d, cx, cy, kind, 1, outline);
    fill_marker_shape(d, cx, cy, kind, 0, fill);
    if let Some(number) = number {
        draw_marker_number(d, cx, cy, &number.to_string(), bevel::Color::rgb(0xffffff));
    }
}

fn draw_arrowhead(d: &mut bevel::Drawing, tip: Point, from: Point, color: bevel::Color) {
    let dx = f64::from(tip.x - from.x);
    let dy = f64::from(tip.y - from.y);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 2.0 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let px = -uy;
    let py = ux;
    let size = 8.0;
    let side = 4.0;
    let base_x = f64::from(tip.x) - ux * size;
    let base_y = f64::from(tip.y) - uy * size;
    d.line(
        tip,
        Point::new(
            (base_x + px * side).round() as i32,
            (base_y + py * side).round() as i32,
        ),
        color,
    );
    d.line(
        tip,
        Point::new(
            (base_x - px * side).round() as i32,
            (base_y - py * side).round() as i32,
        ),
        color,
    );
}

/// Draws the numbered waiting-to-arena lines, arrow heads and fixed-size markers.
pub(crate) fn draw_arena_overlay(
    d: &mut bevel::Drawing,
    pairs: &[ArenaPair],
    active_place: Option<usize>,
    camera: (f64, f64),
    zoom: u16,
) {
    let screens: Vec<((i32, i32), (i32, i32))> = pairs
        .iter()
        .map(|(from, to)| {
            (
                tile_screen_at(camera, zoom, *from),
                tile_screen_at(camera, zoom, *to),
            )
        })
        .collect();
    for (index, (from, to)) in screens.iter().enumerate() {
        let active = active_place == Some(index);
        let color = if active {
            bevel::Color::rgb(0xffff70)
        } else {
            bevel::Color::new(255, 224, 148, 105)
        };
        let dx = f64::from(to.0 - from.0);
        let dy = f64::from(to.1 - from.1);
        let len = (dx * dx + dy * dy).sqrt();
        let tip = if len > 20.0 {
            Point::new(
                (f64::from(to.0) - dx / len * 15.0).round() as i32,
                (f64::from(to.1) - dy / len * 15.0).round() as i32,
            )
        } else {
            Point::new(to.0, to.1)
        };
        let start = Point::new(from.0, from.1);
        d.line(start, tip, color);
        if active {
            d.line(
                Point::new(start.x, start.y + 1),
                Point::new(tip.x, tip.y + 1),
                color,
            );
        }
        draw_arrowhead(d, tip, start, color);
    }
    for (index, (from, to)) in screens.iter().enumerate() {
        let active = active_place == Some(index);
        draw_marker(
            d,
            from.0,
            from.1,
            MarkerKind::Waiting,
            Some(index + 1),
            active,
        );
        draw_marker(d, to.0, to.1, MarkerKind::Arena, Some(index + 1), active);
    }
}

/// Draws the small marker legend beside the map toolbar.
pub(crate) fn draw_arena_legend(d: &mut bevel::Drawing, text_color: bevel::Color) {
    let (waiting_fill, waiting_outline) = marker_colors(MarkerKind::Waiting);
    let (arena_fill, arena_outline) = marker_colors(MarkerKind::Arena);
    fill_diamond(d, 10, 10, 8, 6, waiting_outline);
    fill_diamond(d, 10, 10, 7, 5, waiting_fill);
    d.text(Point::new(22, 3), "Waiting tile", text_color);
    d.fill_rect(Rect::new(88, 3, 15, 15), arena_outline);
    d.fill_rect(Rect::new(89, 4, 13, 13), arena_fill);
    d.text(Point::new(108, 3), "Arena tile", text_color);
}

/// Finds the arena record whose map is `map_key`.
pub(crate) fn arena_for_map(
    project: &Project,
    map_key: &Key,
) -> Option<(Key, arena_format::ArenaSpec)> {
    let schema = project.schema(arena_format::TABLE)?;
    let map_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::ArenaMap))?;
    let records = project.tables.get(arena_format::TABLE)?;
    for (key, record) in records {
        if let Some(Value::Ref(RefValue::Key(value))) = record.get(&map_field.name)
            && value == map_key
        {
            return Some((key.clone(), arena_format::extract(schema, record, 0)));
        }
    }
    None
}

/// Centres and zooms the map so every place tile fits in the map area.
fn fit_arena_view(arena: &mut ArenaUi, project: &Project) {
    let Some(map_key) = record_map_key(project, &arena.target) else {
        return;
    };
    let places = record_places(project, &arena.target);
    let (mid_x, mid_y, world_w, world_h) = if places.is_empty() {
        let center = place_center(project, &map_key);
        let (ox, oy) = tile_to_view((0, 0), center);
        (f64::from(ox + 32), f64::from(oy + 16), 0.0f64, 0.0f64)
    } else {
        let mut min_x = i64::MAX;
        let mut max_x = i64::MIN;
        let mut min_y = i64::MAX;
        let mut max_y = i64::MIN;
        for place in &places {
            for tile in [
                (place.from_x as i32, place.from_y as i32),
                (place.to_x as i32, place.to_y as i32),
            ] {
                let (ox, oy) = tile_to_view((0, 0), tile);
                min_x = min_x.min(i64::from(ox));
                max_x = max_x.max(i64::from(ox) + 64);
                min_y = min_y.min(i64::from(oy));
                max_y = max_y.max(i64::from(oy) + 32);
            }
        }
        (
            (min_x + max_x) as f64 / 2.0,
            (min_y + max_y) as f64 / 2.0,
            (max_x - min_x) as f64,
            (max_y - min_y) as f64,
        )
    };
    let view_w = f64::from((arena.view_size.0 - 80).max(1));
    let view_h = f64::from((arena.view_size.1 - 80).max(1));
    let mut chosen = crate::map_doc::ZOOM_LEVELS[0];
    for level in crate::map_doc::ZOOM_LEVELS
        .iter()
        .rev()
        .copied()
        .filter(|level| *level <= 100)
    {
        let scale = f64::from(level) / 100.0;
        if world_w * scale <= view_w && world_h * scale <= view_h {
            chosen = level;
            break;
        }
    }
    let offset_x = f64::from(arena.view_size.0.max(1)) * 100.0 / (2.0 * f64::from(chosen));
    let offset_y = f64::from(arena.view_size.1.max(1)) * 100.0 / (2.0 * f64::from(chosen));
    arena.zoom = chosen;
    arena.camera = (mid_x - offset_x, mid_y - offset_y);
    arena.center = center_tile_for_camera(arena.camera, arena.view_size, arena.zoom);
}

/// Refreshes the widgets and draws the map with the current arena record.
pub fn refresh_ui(
    ui: &mut Ui<Msg>,
    arena: &mut ArenaUi,
    project: &Project,
    source: &AppBitmapSource,
    service: Option<&ThumbService>,
) {
    if fields_of(project).is_none() {
        return;
    }
    let places = record_places(project, &arena.target);
    let enabled = record_enabled(project, &arena.target);
    let time_ticks = record_time(project, &arena.target);
    let fighters = record_fighters(project, &arena.target);
    let map_key = map_key_of(project, &arena.target);

    if arena.map_key != map_key {
        arena.map_key = map_key.clone();
        arena.selected_place = None;
        arena.selection_initialized = false;
        arena.hover_place = None;
        arena.hover_tile = None;
        arena.auto_fit = true;
        if map_key.is_some() {
            fit_arena_view(arena, project);
        }
    }
    if !arena.selection_initialized {
        arena.selection_initialized = true;
        arena.selected_place = (!places.is_empty()).then_some(0);
    }
    if arena.selected_place.is_some_and(|row| row >= places.len()) {
        arena.selected_place = places.len().checked_sub(1);
    }
    if arena.hover_place.is_some_and(|row| row >= places.len()) {
        arena.hover_place = None;
    }
    if arena.pick_row.is_some_and(|row| row >= places.len()) {
        arena.pick_row = None;
        arena.pick_from = None;
    }

    ui[arena.enabled_check].set_checked(enabled);
    let seconds = arena_format::seconds_text(time_ticks);
    if !ui.has_focus(arena.time_edit) && ui[arena.time_edit].text() != seconds {
        ui[arena.time_edit].set_text(seconds);
    }
    if ui[arena.fighters_spin].value() != fighters as i32 {
        ui[arena.fighters_spin].set_value(fighters as i32);
    }
    ref_field::refresh_ref_field(
        ui,
        &arena.map_field,
        &arena.target,
        project,
        &FieldPath::new(&arena.fields.map),
        service,
    );

    let map_view = project
        .map_schema()
        .zip(map_key.as_ref())
        .and_then(|(map_schema, key)| {
            project
                .map_documents
                .get(key)
                .map(|map| (map_schema, key, map))
        });
    let bounds = map_view
        .map(|(map_schema, _key, map)| (map_width(map, map_schema), map_height(map, map_schema)));
    let inside_bounds = |x: i64, y: i64| {
        bounds.is_some_and(|(max_x, max_y)| {
            !(x < 0 || y < 0 || x > i64::from(max_x) || y > i64::from(max_y))
        })
    };
    let mut items = Vec::with_capacity(places.len());
    for (index, place) in places.iter().enumerate() {
        let from_text = if inside_bounds(place.from_x, place.from_y) {
            format!("{}, {}", place.from_x, place.from_y)
        } else {
            format!("{}, {} (off map)", place.from_x, place.from_y)
        };
        let to_text = if inside_bounds(place.to_x, place.to_y) {
            format!("{}, {}", place.to_x, place.to_y)
        } else {
            format!("{}, {} (off map)", place.to_x, place.to_y)
        };
        items.push(
            ListItem::new((index + 1).to_string())
                .subitem(from_text)
                .subitem(to_text),
        );
    }
    ui[arena.list].set_items(items);
    if ui[arena.list].selected() != arena.selected_place {
        ui[arena.list].set_selected(arena.selected_place);
    }
    let off_count = places
        .iter()
        .filter(|place| {
            !inside_bounds(place.from_x, place.from_y) || !inside_bounds(place.to_x, place.to_y)
        })
        .count();
    if off_count > 0 {
        let text = if off_count == 1 {
            "1 place is outside the map.".to_owned()
        } else {
            format!("{off_count} places are outside the map.")
        };
        ui[arena.off_map_label].set_caption(text);
        ui[arena.off_map_label].set_visible(true);
    } else {
        ui[arena.off_map_label].set_visible(false);
    }

    let selected = arena
        .selected_place
        .and_then(|row| places.get(row).copied());
    for (spin, coord, active) in [
        (
            arena.from_x_spin,
            selected.map(|p| p.from_x),
            selected.is_some(),
        ),
        (
            arena.from_y_spin,
            selected.map(|p| p.from_y),
            selected.is_some(),
        ),
        (
            arena.to_x_spin,
            selected.map(|p| p.to_x),
            selected.is_some(),
        ),
        (
            arena.to_y_spin,
            selected.map(|p| p.to_y),
            selected.is_some(),
        ),
    ] {
        ui[spin].set_enabled(active);
        match coord {
            Some(value) => {
                if ui[spin].value() != value as i32 || ui[spin].text().is_empty() {
                    ui[spin].set_value(value as i32);
                }
            }
            None => {
                if !ui[spin].text().is_empty() {
                    ui[spin].set_text("");
                }
            }
        }
    }
    ui[arena.delete_button].set_enabled(arena.selected_place.is_some());
    ui[arena.pick_button].set_enabled(arena.selected_place.is_some());
    ui[arena.add_button].set_checked(arena.add_mode);
    ui[arena.add_button].set_caption(if arena.add_mode {
        "Cancel Add"
    } else {
        "Add Place"
    });

    let active_place = arena
        .drag
        .as_ref()
        .map(|drag| drag.row)
        .or(arena.hover_place)
        .or(arena.selected_place);
    let drag_tile = arena.drag_tile;
    let drag_state = arena.drag.clone();
    let live_text = if let (Some(drag), Some(tile)) = (&arena.drag, drag_tile) {
        format!(
            "{} ({}, {})",
            if drag.from { "From" } else { "To" },
            tile.0,
            tile.1
        )
    } else if let Some(from) = arena.add_from.or(arena.pick_from) {
        format!("Next tile (from {}, {})", from.0, from.1)
    } else if arena.add_mode || arena.pick_row.is_some() {
        "Click the waiting tile (Esc cancels)".to_owned()
    } else {
        String::new()
    };
    ui[arena.live_label].set_caption(live_text);

    let legend_text = ui.scheme().window_text;
    ui[arena.legend].draw(move |d| draw_arena_legend(d, legend_text));

    if let Some((_map_schema, _map_key, map)) = map_view {
        let options = MapRenderOptions {
            layers: Vec::new(),
            show_editor_overlays: false,
            animate: false,
            center: Some((0, 0)),
            trap_reveal_timer: 0,
            show_specs: false,
            show_iso_grid: false,
            cursor_tile: None,
            show_npcs: false,
            show_items: false,
            preview: None,
            hidden_entity_layers: Vec::new(),
            walkability: None,
            warp_groups: None,
            warp_visible: false,
            warp_highlight: None,
            warp_landing_preview: Vec::new(),
            spec_opacity: 35,
            marker_opacity: 70,
        };
        let mut cache = MapSceneCache::new();
        let (scene, camera) = crate::map_doc::build_scene_for_camera_cached(
            map,
            project,
            source,
            &options,
            &arena.clock,
            false,
            false,
            false,
            None,
            arena.view_size,
            arena.camera,
            arena.zoom,
            &mut cache,
        );
        ui[arena.viewport].renderer_mut().set_scene(scene, camera);
    } else {
        ui[arena.viewport].renderer_mut().set_scene(
            eostudio_render::Scene::new(),
            eostudio_render::Camera::identity(),
        );
    }

    let graphics = project
        .map_schema()
        .is_some_and(|map_schema| has_graphics(project, map_schema));
    let show_grid = !graphics;
    let window_color = ui.scheme().window;
    arena.grid_backdrop = show_grid;
    if !show_grid {
        ui[arena.overlay].set_color(None);
    } else {
        ui[arena.overlay].set_color(Some(window_color));
    }
    let grid_color = bevel::Color::rgb(0x707070);
    let tile_pairs: Vec<ArenaPair> = places
        .iter()
        .enumerate()
        .map(|(index, place)| {
            let mut from = (place.from_x as i32, place.from_y as i32);
            let mut to = (place.to_x as i32, place.to_y as i32);
            if let Some(drag) = &drag_state
                && drag.row == index
                && let Some(tile) = drag_tile
            {
                if drag.from {
                    from = tile;
                } else {
                    to = tile;
                }
            }
            (from, to)
        })
        .collect();
    let pending_from_tile = arena.add_from.or(arena.pick_from);
    let pending_number = if let Some(row) = arena.pick_row {
        row + 1
    } else {
        places.len() + 1
    };
    let hover_tile = arena.hover_tile;
    let drag_label = drag_tile.map(|tile| (tile, tile_screen(arena, tile)));
    let grid_bounds = bounds.map(|(max_x, max_y)| visible_tile_bounds(arena, max_x, max_y));
    let camera = arena.camera;
    let zoom = arena.zoom;
    ui[arena.overlay].draw(move |d| {
        if show_grid && let Some((min_x, max_x, min_y, max_y)) = grid_bounds {
            let zoom_factor = f64::from(zoom.max(1)) / 100.0;
            let project_point = |wx: i32, wy: i32| -> Point {
                Point::new(
                    ((f64::from(wx) - camera.0) * zoom_factor).round() as i32,
                    ((f64::from(wy) - camera.1) * zoom_factor).round() as i32,
                )
            };
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let (ox, oy) = tile_to_view((0, 0), (x, y));
                    let top = project_point(ox + 32, oy);
                    let right = project_point(ox + 64, oy + 16);
                    let bottom = project_point(ox + 32, oy + 32);
                    let left = project_point(ox, oy + 16);
                    d.line(top, right, grid_color);
                    d.line(right, bottom, grid_color);
                    d.line(bottom, left, grid_color);
                    d.line(left, top, grid_color);
                }
            }
        }
        draw_arena_overlay(d, &tile_pairs, active_place, camera, zoom);
        if let Some(from_tile) = pending_from_tile {
            let from_screen = tile_screen_at(camera, zoom, from_tile);
            if let Some(hover_tile) = hover_tile {
                let to_screen = tile_screen_at(camera, zoom, hover_tile);
                let color = bevel::Color::new(255, 255, 150, 190);
                d.line(
                    Point::new(from_screen.0, from_screen.1),
                    Point::new(to_screen.0, to_screen.1),
                    color,
                );
                draw_arrowhead(
                    d,
                    Point::new(to_screen.0, to_screen.1),
                    Point::new(from_screen.0, from_screen.1),
                    color,
                );
            }
            draw_marker(
                d,
                from_screen.0,
                from_screen.1,
                MarkerKind::Waiting,
                Some(pending_number),
                true,
            );
        }
        if let Some((tile, screen)) = drag_label {
            let text = format!("({}, {})", tile.0, tile.1);
            let font = marker_font();
            let at = Point::new(screen.0 + 10, screen.1 - 10);
            for (dx, dy) in [
                (-1, -1),
                (0, -1),
                (1, -1),
                (-1, 0),
                (1, 0),
                (-1, 1),
                (0, 1),
                (1, 1),
            ] {
                d.text_with(
                    Point::new(at.x + dx, at.y + dy),
                    text.as_str(),
                    bevel::Color::rgb(0x101018),
                    font,
                    11,
                    true,
                );
            }
            d.text_with(
                at,
                text.as_str(),
                bevel::Color::rgb(0xffffff),
                font,
                11,
                true,
            );
        }
    });
}

impl ArenaUi {
    pub(crate) fn help_for_focus(&self, focused: Option<WidgetId>) -> Option<(String, String)> {
        let focused = focused?;
        self.help_entries
            .iter()
            .find(|(id, _, _)| *id == focused)
            .map(|(_, label, body)| (label.clone(), body.clone()))
    }

    #[cfg(test)]
    pub(crate) fn drag_tile_for_test(&self) -> Option<(i32, i32)> {
        self.drag_tile
    }

    #[cfg(test)]
    pub(crate) fn add_from_for_test(&self) -> Option<(i32, i32)> {
        self.add_from
    }

    #[cfg(test)]
    pub(crate) fn add_mode_for_test(&self) -> bool {
        self.add_mode
    }

    /// Logical screen point inside the map overlay for a tile's centre.
    #[cfg(test)]
    pub(crate) fn tile_screen_point(&self, tile: (i32, i32)) -> (i32, i32) {
        tile_screen(self, tile)
    }
}

/// Handles one message from the arena page.
pub fn handle_message(app: &mut App, ui: &mut Ui<Msg>, message: ArenaMsg) {
    match &message {
        ArenaMsg::OpenForMap { map } => {
            let project = app.open.as_ref().map(|open| open.project.clone());
            let Some(project) = project else {
                return;
            };
            if let Some((key, _)) = arena_for_map(&project, map) {
                app.open_document(
                    crate::documents::DocKey::Record {
                        table: arena_format::TABLE.to_owned(),
                        key,
                    },
                    ui,
                );
            } else {
                status::set_message(ui, app.status, "This map has no arena");
            }
            return;
        }
        ArenaMsg::NewForMap { map } => {
            let project = app.open.as_ref().map(|open| open.project.clone());
            let Some(project) = project else {
                return;
            };
            if let Some((key, _)) = arena_for_map(&project, map) {
                app.open_document(
                    crate::documents::DocKey::Record {
                        table: arena_format::TABLE.to_owned(),
                        key,
                    },
                    ui,
                );
                return;
            }
            let Some(schema) = project.schema(arena_format::TABLE) else {
                status::set_message(ui, app.status, "This project has no arenas table");
                return;
            };
            let Some(map_field) = schema
                .fields
                .iter()
                .find(|field| field.role(&Role::ArenaMap))
                .map(|field| field.name.clone())
            else {
                status::set_message(ui, app.status, "The arenas table has no map field");
                return;
            };
            let Ok(mut command) =
                eostudio_core::edit::create_record_command(&project, arena_format::TABLE)
            else {
                status::set_message(ui, app.status, "Could not create an arena");
                return;
            };
            let mut key = None;
            if let Command::CreateRecord {
                key: record_key,
                record,
                ..
            } = &mut command
            {
                let existing = project
                    .tables
                    .get(arena_format::TABLE)
                    .map(|records| records.keys().cloned().collect::<Vec<_>>())
                    .unwrap_or_default();
                let mut allocator = eostudio_core::keys::KeyAllocator::new(existing);
                *record_key = allocator.allocate(map.as_str(), "arena", 0);
                record.insert(map_field, Value::Ref(RefValue::Key(map.clone())));
                key = Some(record_key.clone());
            }
            let Some(key) = key else {
                return;
            };
            match app.execute_project_command(ui, command) {
                Ok(_) => {
                    app.open_document(
                        crate::documents::DocKey::Record {
                            table: arena_format::TABLE.to_owned(),
                            key,
                        },
                        ui,
                    );
                    status::set_message(ui, app.status, "Created arena");
                }
                Err(message) => status::set_message(ui, app.status, message),
            }
            return;
        }
        _ => {}
    }
    match message {
        ArenaMsg::OpenForMap { .. } | ArenaMsg::NewForMap { .. } => {}
        ArenaMsg::SelectPlace { doc, row } => {
            let Some(arena) = app
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.editor.as_ref())
                .and_then(|editor| editor.arena.as_deref())
            else {
                return;
            };
            let target = arena.target.clone();
            let count = app
                .open
                .as_ref()
                .map(|open| record_places(&open.project, &target).len())
                .unwrap_or(0);
            if let Some(arena) = arena_mut(app, &doc) {
                arena.selected_place = row.filter(|row| *row < count);
                arena.hover_place = None;
            }
            refresh_doc(app, ui, &doc);
        }
        ArenaMsg::SetEnabled { doc, on } => {
            let Some((target, field)) = arena_field(app, &doc, |fields| fields.enabled.clone())
            else {
                return;
            };
            app.apply_new_value(ui, &doc, FieldPath::new(field), Value::Bool(on), false);
            let _ = target;
        }
        ArenaMsg::SetTime { doc, text } => {
            let Some((_target, field)) = arena_field(app, &doc, |fields| fields.time.clone())
            else {
                return;
            };
            if let Some(ticks) = arena_format::parse_seconds_text(&text) {
                if ticks > arena_format::MAX_TICKS {
                    status::set_message(
                        ui,
                        app.status,
                        "Time between rounds can be at most 393.75 seconds",
                    );
                    refresh_doc(app, ui, &doc);
                    return;
                }
                app.apply_new_value(ui, &doc, FieldPath::new(field), Value::Int(ticks), true);
            } else if !text.trim().is_empty() {
                status::set_message(ui, app.status, "Enter the time between rounds in seconds");
            }
        }
        ArenaMsg::SetFighters { doc, value } => {
            let Some((_target, field)) = arena_field(app, &doc, |fields| fields.fighters.clone())
            else {
                return;
            };
            app.apply_new_value(
                ui,
                &doc,
                FieldPath::new(field),
                Value::Int(i64::from(value)),
                false,
            );
        }
        ArenaMsg::SetPlaceCoord {
            doc,
            row,
            field,
            value,
        } => {
            let row = if row == usize::MAX {
                arena_mut(app, &doc).and_then(|arena| arena.selected_place)
            } else {
                Some(row)
            };
            let Some(row) = row else {
                return;
            };
            let Some(path) = arena_coord_path(app, &doc, row, field) else {
                return;
            };
            app.apply_new_value(ui, &doc, path, Value::Int(i64::from(value)), false);
        }
        ArenaMsg::AddPlace { doc } => {
            let Some(arena) = arena_mut(app, &doc) else {
                return;
            };
            if arena.add_mode {
                arena.add_mode = false;
                arena.add_from = None;
                status::set_message(ui, app.status, "Add Place canceled");
            } else {
                arena.add_mode = true;
                arena.add_from = None;
                arena.pick_row = None;
                arena.pick_from = None;
                status::set_message(
                    ui,
                    app.status,
                    "Click the waiting tile, then the arena tile (Esc cancels)",
                );
            }
            refresh_doc(app, ui, &doc);
        }
        ArenaMsg::DeletePlace { doc } => {
            let Some((target, fields, row, places)) = arena_delete_context(app, &doc) else {
                return;
            };
            let Some(value) = places.get(row).cloned() else {
                return;
            };
            let command = Command::RemoveListItem {
                target,
                path: FieldPath::new(fields.places.clone()),
                index: row,
                value: Value::Struct(place_value(&fields, value)),
            };
            if let Err(message) = app.execute_command(ui, &doc, command, false) {
                status::set_message(ui, app.status, message);
                return;
            }
            if let Some(arena) = arena_mut(app, &doc) {
                arena.selected_place = if row > 0 && row - 1 < places.len() - 1 {
                    Some(row - 1)
                } else if !places.is_empty() && row < places.len() - 1 {
                    Some(row)
                } else {
                    None
                };
            }
            refresh_doc(app, ui, &doc);
        }
        ArenaMsg::PickOnMap { doc } => {
            let Some(arena) = arena_mut(app, &doc) else {
                return;
            };
            let Some(row) = arena.selected_place else {
                status::set_message(ui, app.status, "Choose a place first");
                return;
            };
            if arena.pick_row == Some(row) {
                arena.pick_row = None;
                arena.pick_from = None;
                status::set_message(ui, app.status, "Pick canceled");
            } else {
                arena.pick_row = Some(row);
                arena.pick_from = None;
                arena.add_mode = false;
                arena.add_from = None;
                status::set_message(
                    ui,
                    app.status,
                    "Click the waiting tile, then the arena tile (Esc cancels)",
                );
            }
            refresh_doc(app, ui, &doc);
        }
        ArenaMsg::MapResize { doc, width, height } => {
            let project = app.open.as_ref().map(|open| open.project.clone());
            let Some(arena) = arena_mut(app, &doc) else {
                return;
            };
            if width > 1 && height > 1 && arena.view_size != (width, height) {
                arena.view_size = (width, height);
                if arena.auto_fit {
                    if let Some(project) = project {
                        fit_arena_view(arena, &project);
                    }
                } else {
                    arena.camera = camera_for_center(arena.view_size, arena.center, arena.zoom);
                }
                refresh_doc(app, ui, &doc);
            }
        }
        ArenaMsg::MapKey { doc, event } => {
            if !event.pressed {
                return;
            }
            match event.key {
                bevel::Key::Escape => {
                    let Some(arena) = arena_mut(app, &doc) else {
                        return;
                    };
                    if arena.add_mode || arena.pick_row.is_some() || arena.drag.is_some() {
                        arena.add_mode = false;
                        arena.add_from = None;
                        arena.pick_row = None;
                        arena.pick_from = None;
                        arena.drag = None;
                        arena.drag_tile = None;
                        arena.hover_tile = None;
                        arena.pan = None;
                        status::set_message(ui, app.status, "Canceled");
                        refresh_doc(app, ui, &doc);
                    }
                }
                bevel::Key::Delete => {
                    handle_arena_message(app, ui, ArenaMsg::DeletePlace { doc });
                }
                _ => {}
            }
        }
        ArenaMsg::MapMouse { doc, event } => {
            handle_map_mouse(app, ui, &doc, event);
        }
    }
}

fn handle_arena_message(app: &mut App, ui: &mut Ui<Msg>, message: ArenaMsg) {
    handle_message(app, ui, message);
}

fn arena_mut<'a>(app: &'a mut App, doc: &crate::documents::DocKey) -> Option<&'a mut ArenaUi> {
    app.documents
        .iter_mut()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_mut())
        .and_then(|editor| editor.arena.as_deref_mut())
}

fn refresh_doc(app: &mut App, ui: &mut Ui<Msg>, doc: &crate::documents::DocKey) {
    let service = app.ref_ui.service();
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let Some(source) = app.bitmaps.as_ref() else {
        return;
    };
    let project = Arc::clone(&open.project);
    let source = source.clone();
    let Some(arena) = app
        .documents
        .iter_mut()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_mut())
        .and_then(|editor| editor.arena.as_deref_mut())
    else {
        return;
    };
    refresh_ui(ui, arena, &project, &source, service);
}

fn arena_field(
    app: &App,
    doc: &crate::documents::DocKey,
    pick: impl FnOnce(&ArenaFields) -> String,
) -> Option<(RecordRef, String)> {
    let _ = app;
    let arena = app
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.arena.as_deref())?;
    Some((arena.target.clone(), pick(&arena.fields)))
}

fn arena_coord_path(
    app: &App,
    doc: &crate::documents::DocKey,
    row: usize,
    coord: PlaceCoord,
) -> Option<FieldPath> {
    let arena = app
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.arena.as_deref())?;
    let places = app
        .open
        .as_ref()
        .map(|open| record_places(&open.project, &arena.target))?;
    if row >= places.len() {
        return None;
    }
    Some(place_coord_path(&arena.fields, row, coord))
}

fn arena_delete_context(
    app: &App,
    doc: &crate::documents::DocKey,
) -> Option<(RecordRef, ArenaFields, usize, Vec<Place>)> {
    let arena = app
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.arena.as_deref())?;
    let row = arena.selected_place?;
    let places = record_places(&app.open.as_ref()?.project, &arena.target);
    if row >= places.len() {
        return None;
    }
    Some((arena.target.clone(), arena.fields.clone(), row, places))
}

fn place_value(fields: &ArenaFields, place: Place) -> Record {
    let mut record = Record::new();
    record.insert(fields.from_x.clone(), Value::Int(place.from_x));
    record.insert(fields.from_y.clone(), Value::Int(place.from_y));
    record.insert(fields.to_x.clone(), Value::Int(place.to_x));
    record.insert(fields.to_y.clone(), Value::Int(place.to_y));
    record
}

#[allow(clippy::needless_return)]
fn handle_map_mouse(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: &crate::documents::DocKey,
    event: MouseEvent,
) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let project = Arc::clone(&open.project);
    let Some(arena) = arena_mut(app, doc) else {
        return;
    };
    let arena_target = arena.target.clone();
    let map_key = record_map_key(&project, &arena_target);
    let map_view = map_key
        .as_ref()
        .and_then(|key| project.map_documents.get(key).map(|map| (key, map)));
    let schema = project.map_schema();

    match event.kind {
        MouseKind::Down(MouseButton::Right) | MouseKind::Down(MouseButton::Middle) => {
            arena.auto_fit = false;
            arena.pan = Some(PanDrag {
                start: event.position,
                camera: arena.camera,
            });
            refresh_doc(app, ui, doc);
            return;
        }
        MouseKind::Up(MouseButton::Right) | MouseKind::Up(MouseButton::Middle) => {
            if arena.pan.is_some() {
                arena.pan = None;
                refresh_doc(app, ui, doc);
            }
            return;
        }
        MouseKind::Wheel(delta) if delta != 0 => {
            let steps = (delta.abs() / 3).max(1);
            let mut zoom = arena.zoom;
            for _ in 0..steps {
                zoom = if delta > 0 {
                    next_zoom_in(zoom)
                } else {
                    next_zoom_out(zoom)
                };
            }
            if zoom != arena.zoom {
                arena.auto_fit = false;
                let old = arena.zoom;
                arena.camera = zoom_camera_around(
                    arena.camera,
                    old,
                    zoom,
                    (f64::from(event.position.x), f64::from(event.position.y)),
                );
                arena.zoom = zoom;
                arena.center = center_tile_for_camera(arena.camera, arena.view_size, arena.zoom);
                refresh_doc(app, ui, doc);
            }
            return;
        }
        MouseKind::Move => {
            if let Some(pan) = &arena.pan
                && (event.buttons.right || event.buttons.middle)
            {
                let dx = event.position.x - pan.start.x;
                let dy = event.position.y - pan.start.y;
                let camera = pan_camera_for_drag(pan.camera, arena.zoom, dx, dy);
                arena.camera = camera;
                arena.center = center_tile_for_camera(arena.camera, arena.view_size, arena.zoom);
                refresh_doc(app, ui, doc);
                return;
            }
            let tile = tile_at_screen(arena, event.position);
            arena.hover_tile = Some(tile);
            if arena.drag.is_some() {
                arena.drag_tile = Some(tile);
                refresh_doc(app, ui, doc);
                return;
            }
            let places = record_places(&project, &arena_target);
            let hovered = places.iter().position(|place| {
                (place.from_x as i32, place.from_y as i32) == tile
                    || (place.to_x as i32, place.to_y as i32) == tile
            });
            if arena.hover_place != hovered {
                arena.hover_place = hovered;
                if hovered.is_some() && arena.drag.is_none() && !arena.add_mode {
                    arena.selected_place = hovered;
                }
            }
            if arena.add_mode || arena.pick_row.is_some() || arena.hover_place.is_some() {
                refresh_doc(app, ui, doc);
            }
            return;
        }
        MouseKind::Leave => {
            if (arena.hover_place.is_some() || arena.hover_tile.is_some()) && arena.drag.is_none() {
                arena.hover_place = None;
                arena.hover_tile = None;
                refresh_doc(app, ui, doc);
            }
            return;
        }
        MouseKind::Down(MouseButton::Left) => {
            let tile = tile_at_screen(arena, event.position);
            let Some((map_key, map)) = map_view else {
                status::set_message(ui, app.status, "Choose a map for this arena first");
                return;
            };
            let Some(map_schema) = schema else {
                return;
            };
            if !tile_in_map(map, map_schema, tile) {
                status::set_message(ui, app.status, "That tile is outside the map");
                refresh_doc(app, ui, doc);
                return;
            }
            if arena.add_mode || arena.pick_row.is_some() {
                if tile_is_wall(map, map_schema, tile) {
                    status::set_message(ui, app.status, "Walls cannot be used as arena places");
                    refresh_doc(app, ui, doc);
                    return;
                }
                let is_pick = arena.pick_row.is_some();
                let first = arena.add_from.or(arena.pick_from);
                match first {
                    None => {
                        if is_pick {
                            arena.pick_from = Some(tile);
                        } else {
                            arena.add_from = Some(tile);
                        }
                        arena.hover_place = None;
                        let _ = map_key;
                        refresh_doc(app, ui, doc);
                    }
                    Some(from) => {
                        if is_pick {
                            let row = arena.pick_row.unwrap_or(0);
                            arena.pick_row = None;
                            arena.pick_from = None;
                            refresh_doc(app, ui, doc);
                            commit_replace_place(app, ui, doc, row, from, tile);
                        } else {
                            arena.add_mode = false;
                            arena.add_from = None;
                            refresh_doc(app, ui, doc);
                            commit_add_place(app, ui, doc, from, tile);
                        }
                    }
                }
                return;
            }
            let places = record_places(&project, &arena_target);
            let hit = places.iter().enumerate().find_map(|(index, place)| {
                if (place.from_x as i32, place.from_y as i32) == tile {
                    Some((index, true))
                } else if (place.to_x as i32, place.to_y as i32) == tile {
                    Some((index, false))
                } else {
                    None
                }
            });
            arena.hover_tile = Some(tile);
            if let Some((row, from)) = hit {
                arena.selected_place = Some(row);
                arena.hover_place = Some(row);
                arena.drag_tile = Some(tile);
                arena.drag = Some(PlaceDrag {
                    row,
                    from,
                    start_tile: tile,
                    start_camera: arena.camera,
                });
                arena.pan = None;
            } else {
                arena.selected_place = None;
                arena.hover_place = None;
            }
            refresh_doc(app, ui, doc);
            return;
        }
        MouseKind::Up(MouseButton::Left) => {
            if let Some(drag) = arena.drag.take() {
                let tile = tile_at_screen(arena, event.position);
                arena.drag_tile = None;
                arena.hover_tile = Some(tile);
                let Some((_map_key, map)) = map_view else {
                    refresh_doc(app, ui, doc);
                    return;
                };
                let Some(map_schema) = schema else {
                    return;
                };
                if !tile_in_map(map, map_schema, tile) {
                    status::set_message(ui, app.status, "That tile is outside the map");
                    refresh_doc(app, ui, doc);
                    return;
                }
                if tile_is_wall(map, map_schema, tile) {
                    status::set_message(ui, app.status, "Walls cannot be used as arena places");
                    refresh_doc(app, ui, doc);
                    return;
                }
                if tile == drag.start_tile {
                    refresh_doc(app, ui, doc);
                    return;
                }
                let (x_coord, y_coord) = if drag.from {
                    (PlaceCoord::FromX, PlaceCoord::FromY)
                } else {
                    (PlaceCoord::ToX, PlaceCoord::ToY)
                };
                let (old_x, old_y, row) = {
                    let places = record_places(&project, &arena_target);
                    let Some(place) = places.get(drag.row) else {
                        refresh_doc(app, ui, doc);
                        return;
                    };
                    let (old_x, old_y) = if drag.from {
                        (place.from_x, place.from_y)
                    } else {
                        (place.to_x, place.to_y)
                    };
                    (old_x, old_y, drag.row)
                };
                refresh_doc(app, ui, doc);
                commit_move_endpoint(
                    app,
                    ui,
                    doc,
                    row,
                    x_coord,
                    y_coord,
                    (old_x, old_y),
                    (i64::from(tile.0), i64::from(tile.1)),
                );
            }
            return;
        }
        _ => {}
    }
}

fn commit_add_place(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: &crate::documents::DocKey,
    from: (i32, i32),
    to: (i32, i32),
) {
    let Some(arena) = arena_mut(app, doc) else {
        return;
    };
    let target = arena.target.clone();
    let fields = arena.fields.clone();
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let places = record_places(&project, &target);
    let place = Place {
        from_x: i64::from(from.0),
        from_y: i64::from(from.1),
        to_x: i64::from(to.0),
        to_y: i64::from(to.1),
    };
    let command = Command::InsertListItem {
        target,
        path: FieldPath::new(fields.places.clone()),
        index: places.len(),
        value: Value::Struct(place_value(&fields, place)),
    };
    if let Err(message) = app.execute_command(ui, doc, command, false) {
        status::set_message(ui, app.status, message);
        return;
    }
    if let Some(arena) = arena_mut(app, doc) {
        arena.selected_place = Some(places.len());
        arena.hover_place = None;
    }
    status::set_message(ui, app.status, "Added place");
    refresh_doc(app, ui, doc);
}

fn commit_replace_place(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: &crate::documents::DocKey,
    row: usize,
    from: (i32, i32),
    to: (i32, i32),
) {
    let Some(arena) = arena_mut(app, doc) else {
        return;
    };
    let target = arena.target.clone();
    let fields = arena.fields.clone();
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let places = record_places(&project, &target);
    let Some(place) = places.get(row) else {
        return;
    };
    let old = *place;
    let mut commands = Vec::new();
    for (coord, old_value, new_value) in [
        (PlaceCoord::FromX, old.from_x, i64::from(from.0)),
        (PlaceCoord::FromY, old.from_y, i64::from(from.1)),
        (PlaceCoord::ToX, old.to_x, i64::from(to.0)),
        (PlaceCoord::ToY, old.to_y, i64::from(to.1)),
    ] {
        if old_value != new_value {
            commands.push(Command::SetValue {
                target: target.clone(),
                path: place_coord_path(&fields, row, coord),
                old: Value::Int(old_value),
                new: Value::Int(new_value),
            });
        }
    }
    if commands.is_empty() {
        refresh_doc(app, ui, doc);
        return;
    }
    let command = if commands.len() == 1 {
        commands.pop().unwrap_or(Command::Composite(Vec::new()))
    } else {
        Command::Composite(commands)
    };
    if let Err(message) = app.execute_command(ui, doc, command, false) {
        status::set_message(ui, app.status, message);
        return;
    }
    status::set_message(ui, app.status, "Updated place");
    refresh_doc(app, ui, doc);
}

#[allow(clippy::too_many_arguments)]
fn commit_move_endpoint(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: &crate::documents::DocKey,
    row: usize,
    x_coord: PlaceCoord,
    y_coord: PlaceCoord,
    old: (i64, i64),
    new: (i64, i64),
) {
    let Some(arena) = arena_mut(app, doc) else {
        return;
    };
    let target = arena.target.clone();
    let fields = arena.fields.clone();
    let mut commands = Vec::new();
    if old.0 != new.0 {
        commands.push(Command::SetValue {
            target: target.clone(),
            path: place_coord_path(&fields, row, x_coord),
            old: Value::Int(old.0),
            new: Value::Int(new.0),
        });
    }
    if old.1 != new.1 {
        commands.push(Command::SetValue {
            target: target.clone(),
            path: place_coord_path(&fields, row, y_coord),
            old: Value::Int(old.1),
            new: Value::Int(new.1),
        });
    }
    if commands.is_empty() {
        return;
    }
    let command = if commands.len() == 1 {
        commands.pop().unwrap_or(Command::Composite(Vec::new()))
    } else {
        Command::Composite(commands)
    };
    if let Err(message) = app.execute_command(ui, doc, command, false) {
        status::set_message(ui, app.status, message);
        return;
    }
    status::set_message(ui, app.status, "Moved place");
    refresh_doc(app, ui, doc);
}
/// Redraws the arena page after a theme change.
pub(crate) fn refresh_theme(ui: &mut Ui<Msg>, arena: &mut ArenaUi) {
    ref_field::refresh_theme(ui, &arena.map_field);
    if arena.grid_backdrop {
        let window_color = ui.scheme().window;
        ui[arena.overlay].set_color(Some(window_color));
    }
    let legend_text = ui.scheme().window_text;
    ui[arena.legend].draw(move |d| draw_arena_legend(d, legend_text));
}
