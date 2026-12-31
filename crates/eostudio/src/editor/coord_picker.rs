//! Coordinate picker (DESIGN D19): the existing read-only map viewer in a
//! modal form, plus schema-driven coordinate widgets for record editors.
//!
//! A coordinate triple is resolved from schema roles (`coord_map`, `coord_x`,
//! `coord_y`, optional group), never from field names. The map field gets a
//! "Pick on Map…" button and the unified "Show on Map" link. Picking opens the
//! shared map viewer (`map_doc::build_map_view_into`) in a modal dialog; a
//! tile click fills map + X + Y as one composite undoable edit.

use bevel::{
    Align, Anchors, Bevel, BorderStyle, Button, FormId, GroupBox, Handle, Label, LinkLabel,
    MenuItem, ModalResult, Panel, PickList, RadioButton, Ui,
};
use eostudio::thumbs::{ThumbService, table_icon};
use eostudio_core::edit::{self, Command, FieldPath, RecordRef};
use eostudio_core::keys::Key;
use eostudio_core::map_model::{MapDocument as CoreMapDocument, map_display_name, map_tile_size};
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldType, Role, Schema};

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::client_view::ClientPlace;
use crate::documents::DocKey;
use crate::editor::record::RecordEditor;
use crate::editor::ref_field::{self, PickerEntry};
use crate::map_doc::{self, MapDocument, MapMessageTarget, MapViewState};
use crate::map_edit::warps::WarpDestinationScope;
use crate::map_edit::{MapEditMsg, record_value_path};
use crate::msg::{CoordPickerMsg, EditorMsg, Msg};
use crate::shell::status;

/// Width of the "Pick on Map…" button in the record editor's trailing column.
pub(crate) const COORD_BUTTON_WIDTH: i32 = 98;

/// A coordinate triple resolved for a schema field list and record.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FieldTriple<'a> {
    pub group: Option<&'a str>,
    pub map: &'a Field,
    pub x: &'a Field,
    pub y: &'a Field,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CoordKind {
    Map,
    X,
    Y,
}

fn role_matches(role: &Role, kind: CoordKind, group: Option<&str>) -> bool {
    match (kind, role) {
        (CoordKind::Map, Role::CoordMap(role_group)) => role_group.as_deref() == group,
        (CoordKind::X, Role::CoordX(role_group)) => role_group.as_deref() == group,
        (CoordKind::Y, Role::CoordY(role_group)) => role_group.as_deref() == group,
        _ => false,
    }
}

/// Mirrors `Schema::coord_triples` for any field list (top-level schema fields
/// or the fields of a struct list row). Roles come from the matching case when
/// it sets them, otherwise from the field's base roles.
pub(crate) fn triples_for_fields<'a>(fields: &'a [Field], record: &Record) -> Vec<FieldTriple<'a>> {
    let mut entries: Vec<(CoordKind, Option<&'a str>, &'a Field)> = Vec::new();
    for field in fields {
        for role in field.roles_for(record) {
            match role {
                Role::CoordMap(group) => entries.push((CoordKind::Map, group.as_deref(), field)),
                Role::CoordX(group) => entries.push((CoordKind::X, group.as_deref(), field)),
                Role::CoordY(group) => entries.push((CoordKind::Y, group.as_deref(), field)),
                _ => {}
            }
        }
    }
    let mut triples = Vec::new();
    for (kind, group, field) in &entries {
        if *kind != CoordKind::Map {
            continue;
        }
        let x = entries
            .iter()
            .find(|(candidate_kind, candidate_group, _)| {
                *candidate_kind == CoordKind::X && *candidate_group == *group
            })
            .map(|(_, _, candidate)| *candidate);
        let y = entries
            .iter()
            .find(|(candidate_kind, candidate_group, _)| {
                *candidate_kind == CoordKind::Y && *candidate_group == *group
            })
            .map(|(_, _, candidate)| *candidate);
        if let (Some(x), Some(y)) = (x, y) {
            triples.push(FieldTriple {
                group: *group,
                map: field,
                x,
                y,
            });
        }
    }
    triples
}

/// Triples that some case or base role could activate for the field list. Used
/// to build the coordinate widgets once so a case change (item type Teleport)
/// can show or hide them dynamically.
fn potential_triples_for_fields<'a>(fields: &'a [Field]) -> Vec<FieldTriple<'a>> {
    let all_roles = |field: &'a Field| -> Vec<&'a Role> {
        field
            .roles
            .iter()
            .chain(
                field
                    .hints
                    .cases
                    .iter()
                    .flat_map(|case| case.roles.iter().flatten()),
            )
            .collect()
    };
    let mut entries: Vec<(CoordKind, Option<&'a str>, &'a Field)> = Vec::new();
    for field in fields {
        for role in all_roles(field) {
            match role {
                Role::CoordMap(group) => entries.push((CoordKind::Map, group.as_deref(), field)),
                Role::CoordX(group) => entries.push((CoordKind::X, group.as_deref(), field)),
                Role::CoordY(group) => entries.push((CoordKind::Y, group.as_deref(), field)),
                _ => {}
            }
        }
    }
    let mut triples = Vec::new();
    for (kind, group, field) in &entries {
        if *kind != CoordKind::Map {
            continue;
        }
        let x = entries
            .iter()
            .find(|(candidate_kind, candidate_group, _)| {
                *candidate_kind == CoordKind::X && *candidate_group == *group
            })
            .map(|(_, _, candidate)| *candidate);
        let y = entries
            .iter()
            .find(|(candidate_kind, candidate_group, _)| {
                *candidate_kind == CoordKind::Y && *candidate_group == *group
            })
            .map(|(_, _, candidate)| *candidate);
        if let (Some(x), Some(y)) = (x, y) {
            triples.push(FieldTriple {
                group: *group,
                map: field,
                x,
                y,
            });
        }
    }
    triples
}

/// Extracts the effective integer bounds of a coordinate axis field for the
/// record being edited (a matching `[[fields.cases]]` min/max wins).
pub(crate) fn field_bounds(field: &Field, record: &Record) -> (i64, i64) {
    if let Some(bounds) = field.presentation_for(record).int_bounds() {
        return bounds;
    }
    match &field.ty {
        FieldType::Int { min, max } => (*min, *max),
        _ => (i64::MIN, i64::MAX),
    }
}

/// Bounds of the chosen target map along one axis: `0..=width-1` for X and
/// `0..=height-1` for Y, or `None` when the value names no existing map.
pub(crate) fn map_bounds_for_value(
    project: &Project,
    value: Option<&Value>,
    x_axis: bool,
) -> Option<(i64, i64)> {
    let key = resolve_map_key(project, value?)?;
    let map = project.map_documents.get(&key)?;
    let schema = project.map_schema()?;
    let (width_tiles, height_tiles) = map_tile_size(map, schema);
    let dimension = if x_axis { width_tiles } else { height_tiles };
    (dimension > 0).then(|| (0, i64::from(dimension - 1)))
}

/// Bounds shown for a coordinate axis field: the chosen map's tile bounds
/// intersected with the field's own game range, when the sibling map field of
/// the same coordinate triple resolves to an existing map.
pub(crate) fn coord_axis_bounds(
    project: &Project,
    fields: &[Field],
    record: &Record,
    field: &Field,
) -> Option<(i64, i64)> {
    let mut axis: Option<(bool, Option<String>)> = None;
    for role in field.roles_for(record) {
        match role {
            Role::CoordX(group) => {
                axis = Some((true, group.clone()));
                break;
            }
            Role::CoordY(group) => {
                axis = Some((false, group.clone()));
                break;
            }
            _ => {}
        }
    }
    let (x_axis, group) = axis?;
    let map_field = fields.iter().find(|candidate| {
        candidate.roles_for(record).iter().any(
            |role| matches!(role, Role::CoordMap(candidate_group) if *candidate_group == group),
        )
    })?;
    let map_bounds = map_bounds_for_value(project, record.get(&map_field.name), x_axis)?;
    let (field_min, field_max) = field_bounds(field, record);
    let low = field_min.max(map_bounds.0);
    let high = field_max.min(map_bounds.1);
    (low <= high).then_some((low, high))
}

/// Which axis role a scalar field plays for a coordinate triple, used by the
/// flow layout so an X/Y pair stays together on one row and a map gets its own
/// row with the picker beneath.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoordAxis {
    pub group: Option<String>,
    pub kind: CoordAxisKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CoordAxisKind {
    Map,
    X,
    Y,
}

/// Resolves the active coordinate role for `field` on `record`.
pub(crate) fn axis_for_field(field: &Field, record: &Record) -> Option<CoordAxis> {
    field.roles_for(record).iter().find_map(|role| match role {
        Role::CoordMap(group) => Some(CoordAxis {
            group: group.clone(),
            kind: CoordAxisKind::Map,
        }),
        Role::CoordX(group) => Some(CoordAxis {
            group: group.clone(),
            kind: CoordAxisKind::X,
        }),
        Role::CoordY(group) => Some(CoordAxis {
            group: group.clone(),
            kind: CoordAxisKind::Y,
        }),
        _ => None,
    })
}

/// Binding stored on a scalar cell whose field is the map of a potential
/// coordinate triple.
#[derive(Debug, Clone)]
pub(crate) struct CoordBinding {
    group: Option<String>,
    pub x_field: Field,
    pub y_field: Field,
}

impl CoordBinding {
    /// Whether this field is currently the map of an active triple for `record`.
    pub(crate) fn is_active(&self, map_field: &Field, record: &Record) -> bool {
        let group = self.group.as_deref();
        map_field
            .roles_for(record)
            .iter()
            .any(|role| role_matches(role, CoordKind::Map, group))
            && self
                .x_field
                .roles_for(record)
                .iter()
                .any(|role| role_matches(role, CoordKind::X, group))
            && self
                .y_field
                .roles_for(record)
                .iter()
                .any(|role| role_matches(role, CoordKind::Y, group))
    }
}

/// Finds the coordinate map binding for `field` in `fields`, preferring the
/// triple active for `record` and otherwise the first possible case triple.
pub(crate) fn binding_for_field(
    fields: &[Field],
    record: &Record,
    field: &Field,
) -> Option<CoordBinding> {
    triples_for_fields(fields, record)
        .into_iter()
        .find(|triple| triple.map.name == field.name)
        .or_else(|| {
            potential_triples_for_fields(fields)
                .into_iter()
                .find(|triple| triple.map.name == field.name)
        })
        .map(|triple| CoordBinding {
            group: triple.group.map(str::to_owned),
            x_field: triple.x.clone(),
            y_field: triple.y.clone(),
        })
}

/// Whether a field is the active map of a coordinate triple for `fields` and
/// `record`; returns the triple.
pub(crate) fn active_triple_for_map<'a>(
    fields: &'a [Field],
    record: &Record,
    field: &Field,
) -> Option<FieldTriple<'a>> {
    triples_for_fields(fields, record)
        .into_iter()
        .find(|triple| triple.map.name == field.name)
}

/// Builds the "Pick on Map…" button and "Show on Map" link for a map field.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_coord_controls(
    ui: &mut Ui<Msg>,
    group: Handle<GroupBox>,
    doc_key: &DocKey,
    map_path: FieldPath,
    x_path: FieldPath,
    y_path: FieldPath,
    master_list: Option<FieldPath>,
    x_bounds: (i64, i64),
    y_bounds: (i64, i64),
    active: bool,
) -> (Handle<Button<Msg>>, Handle<LinkLabel<Msg>>) {
    let pick = ui.add(
        group,
        Button::new("Pick on Map\u{2026}")
            .with_hint("Choose the map, X and Y on the map")
            .bounds(0, 0, COORD_BUTTON_WIDTH, 21)
            .visible(active)
            .on_click(Msg::Editor(EditorMsg::PickOnMap {
                doc: doc_key.clone(),
                map_path: map_path.clone(),
                x_path: x_path.clone(),
                y_path: y_path.clone(),
                master_list: master_list.clone(),
                x_bounds,
                y_bounds,
                refresh_path: None,
            })),
    );
    let link = ui.add(
        group,
        LinkLabel::new("Show on Map")
            .bounds(0, 0, 86, 15)
            .visible(active)
            .on_click(Msg::Editor(EditorMsg::ShowOnMap {
                doc: doc_key.clone(),
                map_path,
                x_path,
                y_path,
                master_list,
            })),
    );
    (pick, link)
}

fn dialog_chrome(ui: &Ui<Msg>) -> (i32, i32) {
    let metrics = ui.theme_metrics();
    let border = metrics.fixed_border_width.max(0);
    let caption = if metrics.fixed_caption_height > 0 {
        metrics.fixed_caption_height
    } else {
        metrics.caption_height
    };
    (2 * border, 2 * border + caption + 1)
}

/// What the coordinate picker fills when the user confirms a tile.
#[derive(Debug, Clone)]
pub(crate) enum CoordPickPurpose {
    /// A record editor's coordinate triple (map + x + y fields).
    Record {
        target: RecordRef,
        map_path: FieldPath,
        x_path: FieldPath,
        y_path: FieldPath,
        refresh_path: Option<FieldPath>,
    },
    /// A quest source call: the quest document turns the picked tile into map/x/y text.
    Quest {
        start_map: Option<Key>,
        start_x: i32,
        start_y: i32,
    },
    /// A map entity stamp's coordinate triple (for example a warp destination).
    MapStamp {
        layer: String,
        map_path: String,
        x_path: String,
        y_path: String,
        start_map: Option<Key>,
        start_x: i32,
        start_y: i32,
        /// Number of warps in the doorway when opened from an existing warp.
        warp_group_count: usize,
    },
    /// The sample place of a Paint document's Client View.
    ClientPlace {
        start_map: Option<Key>,
        start_x: i32,
        start_y: i32,
    },
}

/// State of the open modal map coordinate picker.
pub struct CoordPicker {
    pub form: FormId,
    pub doc: DocKey,
    pub(crate) purpose: CoordPickPurpose,
    pub x_bounds: (i64, i64),
    pub y_bounds: (i64, i64),
    pub map_key: Key,
    pub map_view: MapDocument,
    #[allow(dead_code)] // retained for selector inspection/tests
    pub selector_link: Handle<LinkLabel<Msg>>,
    pub selector_drop: Handle<Button<Msg>>,
    pub map_list: Handle<PickList<Msg>>,
    pub map_entries: Vec<PickerEntry>,
    press: Option<(i32, i32)>,
    pub selected_tile: Option<(i32, i32)>,
    /// Whether the picked destination applies to this warp or its doorway.
    pub(crate) warp_scope: WarpDestinationScope,
    pub(crate) warp_scope_this: Option<Handle<RadioButton<Msg>>>,
    pub(crate) warp_scope_all: Option<Handle<RadioButton<Msg>>>,
}

impl std::fmt::Debug for CoordPicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CoordPicker")
            .field("form", &self.form)
            .field("doc", &self.doc)
            .field("map_key", &self.map_key)
            .finish()
    }
}

/// Resolves a stored map field value to a map key.
pub(crate) fn resolve_map_key(project: &Project, value: &Value) -> Option<Key> {
    match value {
        Value::Ref(RefValue::Key(key)) => {
            project.map_documents.contains_key(key).then(|| key.clone())
        }
        Value::Ref(RefValue::Dangling(id)) => project
            .lock
            .table("maps")
            .and_then(|lock| lock.key_of(*id))
            .filter(|key| project.map_documents.contains_key(*key))
            .cloned(),
        Value::Int(id) if *id > 0 => u32::try_from(*id)
            .ok()
            .and_then(|id| project.lock.table("maps").and_then(|lock| lock.key_of(id)))
            .filter(|key| project.map_documents.contains_key(*key))
            .cloned(),
        _ => None,
    }
}

fn int_value(project: &Project, target: &RecordRef, path: &FieldPath) -> Option<i64> {
    match edit::value_at(project, target, path) {
        Ok(Value::Int(value)) => Some(value),
        _ => None,
    }
}

fn map_pick_value(project: &Project, old: Option<&Value>, key: &Key) -> Value {
    match old {
        Some(Value::Int(_)) => {
            let id = project
                .lock
                .table("maps")
                .and_then(|lock| lock.id_of(key))
                .unwrap_or(0);
            Value::Int(i64::from(id))
        }
        _ => Value::Ref(RefValue::Key(key.clone())),
    }
}

impl CoordPicker {
    /// Whether `tile` is inside both the map bounds and the field's X/Y bounds.
    pub(crate) fn tile_allowed(
        &self,
        map: &CoreMapDocument,
        schema: &Schema,
        tile: (i32, i32),
    ) -> bool {
        let (x, y) = (i64::from(tile.0), i64::from(tile.1));
        let (width_tiles, height_tiles) = map_tile_size(map, schema);
        tile.0 >= 0
            && tile.1 >= 0
            && tile.0 < width_tiles
            && tile.1 < height_tiles
            && x >= self.x_bounds.0
            && x <= self.x_bounds.1
            && y >= self.y_bounds.0
            && y <= self.y_bounds.1
    }

    /// Builds the one composite edit for `tile`, or `None` when nothing changes.
    pub(crate) fn pick_command(&self, project: &Project, tile: (i32, i32)) -> Option<Command> {
        let CoordPickPurpose::Record {
            target,
            map_path,
            x_path,
            y_path,
            ..
        } = &self.purpose
        else {
            return None;
        };
        let old_map = edit::value_at(project, target, map_path).ok();
        let old_x = edit::value_at(project, target, x_path).ok();
        let old_y = edit::value_at(project, target, y_path).ok();
        let new_map = map_pick_value(project, old_map.as_ref(), &self.map_key);
        let new_x = Value::Int(i64::from(tile.0));
        let new_y = Value::Int(i64::from(tile.1));
        let mut commands = Vec::new();
        for (path, old, new) in [
            (map_path.clone(), old_map, new_map),
            (x_path.clone(), old_x, new_x),
            (y_path.clone(), old_y, new_y),
        ] {
            let Some(old) = old else {
                continue;
            };
            if old != new {
                commands.push(Command::SetValue {
                    target: target.clone(),
                    path,
                    old,
                    new,
                });
            }
        }
        match commands.len() {
            0 => None,
            1 => commands.pop(),
            _ => Some(Command::Composite(commands)),
        }
    }
}

/// Rebases concrete field paths onto the currently selected master-detail row
/// when the coordinate fields live inside a struct list.
pub(crate) fn resolve_master_paths(
    editor: &RecordEditor,
    master_list: Option<&FieldPath>,
    map_path: FieldPath,
    x_path: FieldPath,
    y_path: FieldPath,
) -> (FieldPath, FieldPath, FieldPath) {
    let Some(list) = master_list else {
        return (map_path, x_path, y_path);
    };
    let Some(row) = editor
        .master_details
        .get(list)
        .map(|detail| detail.selected_row.get())
        .filter(|row| *row != usize::MAX)
    else {
        return (map_path, x_path, y_path);
    };
    let field_name = |path: &FieldPath| -> String {
        path.as_str()
            .rsplit('.')
            .next()
            .unwrap_or(path.as_str())
            .to_owned()
    };
    let rebase = |path: &FieldPath| list.index(row).field(&field_name(path));
    (rebase(&map_path), rebase(&x_path), rebase(&y_path))
}

/// Opens the modal coordinate picker for a coordinate triple.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    source: &AppBitmapSource,
    thumbs: Option<&ThumbService>,
    doc: DocKey,
    target: RecordRef,
    map_path: FieldPath,
    x_path: FieldPath,
    y_path: FieldPath,
    x_bounds: (i64, i64),
    y_bounds: (i64, i64),
    refresh_path: Option<FieldPath>,
    forced_map: Option<Key>,
    preferred_map: Option<Key>,
) -> Option<CoordPicker> {
    let purpose = CoordPickPurpose::Record {
        target,
        map_path,
        x_path,
        y_path,
        refresh_path,
    };
    open_purpose(
        ui,
        owner,
        project,
        source,
        thumbs,
        doc,
        purpose,
        x_bounds,
        y_bounds,
        forced_map,
        preferred_map,
    )
}

/// Opens the coordinate picker for a quest source call. The picked tile is delivered back
/// through the app's normal picker result path; the quest document inserts map/x/y text.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open_quest(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    source: &AppBitmapSource,
    thumbs: Option<&ThumbService>,
    doc: DocKey,
    map_key: Option<Key>,
    x: i32,
    y: i32,
) -> Option<CoordPicker> {
    let purpose = CoordPickPurpose::Quest {
        start_map: map_key,
        start_x: x,
        start_y: y,
    };
    open_purpose(
        ui,
        owner,
        project,
        source,
        thumbs,
        doc,
        purpose,
        (0, i64::from(i32::MAX)),
        (0, i64::from(i32::MAX)),
        None,
        None,
    )
}

/// Opens the coordinate picker for a Paint Client View sample place.
pub(crate) fn open_client_place(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    source: &AppBitmapSource,
    thumbs: Option<&ThumbService>,
    doc: DocKey,
    place: Option<ClientPlace>,
) -> Option<CoordPicker> {
    let purpose = CoordPickPurpose::ClientPlace {
        start_map: place.as_ref().map(|place| place.map.clone()),
        start_x: place.as_ref().map_or(0, |place| place.x),
        start_y: place.as_ref().map_or(0, |place| place.y),
    };
    open_purpose(
        ui,
        owner,
        project,
        source,
        thumbs,
        doc,
        purpose,
        (0, i64::from(i32::MAX)),
        (0, i64::from(i32::MAX)),
        place.as_ref().map(|place| place.map.clone()),
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn open_purpose(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    source: &AppBitmapSource,
    thumbs: Option<&ThumbService>,
    doc: DocKey,
    purpose: CoordPickPurpose,
    x_bounds: (i64, i64),
    y_bounds: (i64, i64),
    forced_map: Option<Key>,
    preferred_map: Option<Key>,
) -> Option<CoordPicker> {
    let (map_entries, map_rows) = ref_field::map_picker_rows(project, thumbs);
    if map_entries.is_empty() {
        return None;
    }
    let (stored_map, x, y) = match &purpose {
        CoordPickPurpose::Record {
            target,
            map_path,
            x_path,
            y_path,
            ..
        } => {
            let stored_map = edit::value_at(project, target, map_path)
                .ok()
                .as_ref()
                .and_then(|value| resolve_map_key(project, value));
            let x = int_value(project, target, x_path).unwrap_or(0) as i32;
            let y = int_value(project, target, y_path).unwrap_or(0) as i32;
            (stored_map, x, y)
        }
        CoordPickPurpose::Quest {
            start_map,
            start_x,
            start_y,
        }
        | CoordPickPurpose::MapStamp {
            start_map,
            start_x,
            start_y,
            ..
        }
        | CoordPickPurpose::ClientPlace {
            start_map,
            start_x,
            start_y,
        } => (start_map.clone(), *start_x, *start_y),
    };
    let had_forced_map = forced_map.is_some();
    let schema = project.map_schema()?;
    let map_key = forced_map
        .filter(|key| project.map_documents.contains_key(key.as_str()))
        .or(stored_map.clone())
        .or_else(|| {
            preferred_map
                .clone()
                .filter(|key| project.map_documents.contains_key(key.as_str()))
        })
        .or_else(|| {
            map_entries
                .iter()
                .find_map(|entry| entry.key.clone())
                .filter(|key| project.map_documents.contains_key(key.as_str()))
        })?;
    let map = project.map_documents.get(&map_key)?;
    let (width_tiles, height_tiles) = map_tile_size(map, schema);
    let in_map = x >= 0 && y >= 0 && x < width_tiles && y < height_tiles;
    let centre_current = (!had_forced_map && stored_map.is_some()) || (had_forced_map && in_map);
    let (center, highlight) = if centre_current {
        ((x, y), Some((x, y)))
    } else {
        (eostudio_render::map::default_view_center(schema, map), None)
    };
    let map_name = map_display_name(&map_key, map, schema);
    let (chrome_w, chrome_h) = dialog_chrome(ui);
    let owner_rect = ui.form_rect(owner);
    let dialog_width = owner_rect.map_or(1000, |rect| (rect.width - 16).clamp(560, 1000));
    let dialog_height = owner_rect.map_or(660, |rect| (rect.height - 16).clamp(360, 660));
    let client_width = dialog_width - chrome_w;
    let client_height = dialog_height - chrome_h;
    let warp_group_count = match &purpose {
        CoordPickPurpose::MapStamp {
            warp_group_count, ..
        } => *warp_group_count,
        _ => 0,
    };
    let has_warp_scope = warp_group_count > 1;
    let top_height = if has_warp_scope { 58 } else { 34 };
    let button_y = 6;
    let cancel_x = client_width - 12 - 80;
    let ok_x = cancel_x - 8 - 80;
    let mut form = ui
        .form()
        .caption("Pick Map Coordinate")
        .client_size(client_width, client_height)
        .border(BorderStyle::Dialog)
        .modal(owner);
    form = match owner_rect {
        Some(rect) => form.position(
            (rect.x + (rect.width - dialog_width) / 2).max(0),
            (rect.y + (rect.height - dialog_height) / 2).max(0),
        ),
        None => form.centered(),
    };
    let mut form = form.on_result(|result| Msg::CoordPicker(CoordPickerMsg::Result(result)));
    let form_id = form.id();
    let top = form.add(
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, client_width, top_height),
    );
    let label = form.add_to(
        top,
        Label::new("Map:")
            .show_accel_char(false)
            .bounds(10, 10, 36, 14),
    );
    let _ = label;
    form.add_to(
        top,
        Panel::new()
            .bevel_outer(Bevel::None)
            .field(true)
            .bounds(46, 6, 350, 21),
    );
    let selector_link = form.add_to(
        top,
        LinkLabel::new(map_name)
            .image(table_icon("maps"))
            .with_hint("Choose a map")
            .bounds(51, 7, 320, 18)
            .on_click(Msg::CoordPicker(CoordPickerMsg::OpenMapList)),
    );
    let selector_drop = form.add_to(
        top,
        Button::new("")
            .frameless(true)
            .image(crate::art::drop_arrow())
            .with_hint("Choose a map")
            .bounds(374, 6, 22, 21)
            .on_click(Msg::CoordPicker(CoordPickerMsg::OpenMapList)),
    );
    let hint = form.add_to(
        top,
        Label::new("Click a tile to fill map, X and Y")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::GrayText)
            .bounds(408, 10, 260, 14),
    );
    let _ = hint;
    let (warp_scope_this, warp_scope_all) = if has_warp_scope {
        form.add_to(
            top,
            Label::new("Apply to:")
                .show_accel_char(false)
                .bounds(10, 36, 56, 14),
        );
        let this_radio = form.add_to(
            top,
            RadioButton::new("This &warp")
                .with_accessible_name("This warp")
                .bounds(68, 33, 100, 17)
                .on_select(Msg::CoordPicker(CoordPickerMsg::WarpScope {
                    scope: WarpDestinationScope::ThisWarp,
                })),
        );
        let all_radio = form.add_to(
            top,
            RadioButton::new(format!("&All {warp_group_count} warps of this doorway"))
                .with_accessible_name(format!("All {warp_group_count} warps of this doorway"))
                .checked(true)
                .bounds(176, 33, 240, 17)
                .on_select(Msg::CoordPicker(CoordPickerMsg::WarpScope {
                    scope: WarpDestinationScope::Doorway,
                })),
        );
        (Some(this_radio), Some(all_radio))
    } else {
        (None, None)
    };
    let ok_button = form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(ok_x, button_y, 80, 23)
            .anchors(Anchors::RIGHT | Anchors::TOP),
    );
    let cancel_button = form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(cancel_x, button_y, 80, 23)
            .anchors(Anchors::RIGHT | Anchors::TOP),
    );
    let _ = (ok_button, cancel_button);
    let content = form.add(
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Client)
            .bounds(
                0,
                top_height,
                client_width,
                (client_height - top_height).max(1),
            ),
    );
    let map_list = form.add(
        PickList::new()
            .with_placeholder("Filter\u{2026}")
            .visible_rows(10)
            .width(320)
            .on_pick(|index| Msg::CoordPicker(CoordPickerMsg::MapPicked(index)))
            .on_cancel(Msg::CoordPicker(CoordPickerMsg::MapListCancelled)),
    );
    let view = MapViewState::default();
    let map_view = map_doc::build_map_view_into(
        ui,
        content,
        &map_key,
        project,
        source,
        Some(center),
        highlight,
        &view,
        MapMessageTarget::Picker,
    );
    ui[map_list].set_rows(map_rows.clone());
    if let Some(row) = map_entries
        .iter()
        .position(|entry| entry.key.as_ref() == Some(&map_key))
    {
        ui[map_list].set_selected(Some(row));
    }
    ui.focus(map_view.viewport);
    Some(CoordPicker {
        form: form_id,
        doc,
        purpose,
        x_bounds,
        y_bounds,
        map_key,
        map_view,
        selector_link,
        selector_drop,
        map_list,
        map_entries,
        press: None,
        selected_tile: highlight,
        warp_scope: WarpDestinationScope::Doorway,
        warp_scope_this,
        warp_scope_all,
    })
}

/// Opens the map selector popup anchored below the drop button.
pub(crate) fn open_map_list(ui: &mut Ui<Msg>, picker: &CoordPicker) {
    let pick = picker.map_list;
    let drop = picker.selector_drop;
    if let Some(row) = picker
        .map_entries
        .iter()
        .position(|entry| entry.key.as_ref() == Some(&picker.map_key))
    {
        ui[pick].set_selected(Some(row));
    }
    ui.open_pick_list_below(pick, drop);
}

/// Result of one mouse event in the picker's map viewport.
pub(crate) enum PickerClick {
    /// Nothing to pick (a drag, hover, or a button other than a click).
    Ignored,
    /// The user clicked an allowed tile.
    Picked((i32, i32)),
    /// The user clicked a tile outside the map or field bounds.
    Outside,
}

/// Handles one mouse event in the picker's map viewport. Returns a valid tile
/// when the user clicked one to pick, or `Outside` so the app can explain a
/// rejected click.
pub(crate) fn handle_mouse(
    ui: &mut Ui<Msg>,
    picker: &mut CoordPicker,
    map: &CoreMapDocument,
    project: &Project,
    source: &AppBitmapSource,
    event: bevel::MouseEvent,
) -> PickerClick {
    let point = (event.position.x, event.position.y);
    let Some(schema) = project.map_schema() else {
        return PickerClick::Ignored;
    };
    match event.kind {
        bevel::MouseKind::Down(bevel::MouseButton::Left) => {
            picker.press = Some(point);
            let activation =
                map_doc::handle_mouse(ui, &mut picker.map_view, map, project, source, event);
            if let Some(tile) = activation {
                picker.selected_tile = Some(tile);
                return if picker.tile_allowed(map, schema, tile) {
                    PickerClick::Picked(tile)
                } else {
                    PickerClick::Outside
                };
            }
            PickerClick::Ignored
        }
        bevel::MouseKind::Up(bevel::MouseButton::Left) => {
            let press = picker.press.take();
            map_doc::handle_mouse(ui, &mut picker.map_view, map, project, source, event);
            let Some(press) = press else {
                return PickerClick::Ignored;
            };
            if (point.0 - press.0).abs() > 3 || (point.1 - press.1).abs() > 3 {
                return PickerClick::Ignored;
            }
            let tile = picker.map_view.tile_at_point(point);
            picker.selected_tile = Some(tile);
            if picker.tile_allowed(map, schema, tile) {
                PickerClick::Picked(tile)
            } else {
                PickerClick::Outside
            }
        }
        _ => {
            map_doc::handle_mouse(ui, &mut picker.map_view, map, project, source, event);
            PickerClick::Ignored
        }
    }
}

/// Shows the coordinate context menu for a list-grid row whose struct carries a
/// coordinate triple. Returns whether a menu was shown.
#[allow(clippy::too_many_arguments)]
pub(crate) fn grid_coordinate_items(
    project: &Project,
    editor: &RecordEditor,
    doc: &DocKey,
    path: &FieldPath,
    row: usize,
) -> Vec<MenuItem<Msg>> {
    let Some(grid) = editor.grids.get(path) else {
        return Vec::new();
    };
    let base = path.index(row);
    let Ok(Value::Struct(row_record)) = edit::value_at(project, &editor.target, &base) else {
        return Vec::new();
    };
    let triples = triples_for_fields(&grid.item_fields, &row_record);
    let mut items = Vec::new();
    for triple in &triples {
        let map_path = base.field(&triple.map.name);
        let x_path = base.field(&triple.x.name);
        let y_path = base.field(&triple.y.name);
        let label = triple
            .map
            .hints
            .label
            .clone()
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| crate::editor::record::humanize_name(&triple.map.name));
        let suffix = if triples.len() > 1 {
            format!(" ({label})")
        } else {
            String::new()
        };
        let (x_bounds, y_bounds) = (
            field_bounds(triple.x, &row_record),
            field_bounds(triple.y, &row_record),
        );
        items.push(
            MenuItem::new(format!("Pick on Map\u{2026}{suffix}")).on_click(Msg::Editor(
                EditorMsg::PickOnMap {
                    doc: doc.clone(),
                    map_path: map_path.clone(),
                    x_path: x_path.clone(),
                    y_path: y_path.clone(),
                    master_list: None,
                    x_bounds,
                    y_bounds,
                    refresh_path: Some(path.clone()),
                },
            )),
        );
        items.push(
            MenuItem::new(format!("Show on Map{suffix}")).on_click(Msg::Editor(
                EditorMsg::ShowOnMap {
                    doc: doc.clone(),
                    map_path,
                    x_path,
                    y_path,
                    master_list: None,
                },
            )),
        );
    }
    items
}

impl App {
    fn close_coord_picker_form(&mut self, ui: &mut Ui<Msg>) -> Option<CoordPicker> {
        let picker = self.coord_picker.take()?;
        ui.close(picker.form);
        Some(picker)
    }

    fn open_coord_picker(&mut self, ui: &mut Ui<Msg>, request: EditorMsg) {
        let EditorMsg::PickOnMap {
            doc,
            map_path,
            x_path,
            y_path,
            master_list,
            x_bounds,
            y_bounds,
            refresh_path,
        } = request
        else {
            return;
        };
        if self.coord_picker.is_some() {
            status::set_message(ui, self.status, "The coordinate picker is already open");
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(source) = self.bitmaps.as_ref() else {
            return;
        };
        let Some((target, map_path, x_path, y_path)) = self
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .map(|editor| {
                let (map_path, x_path, y_path) =
                    resolve_master_paths(editor, master_list.as_ref(), map_path, x_path, y_path);
                (editor.target.clone(), map_path, x_path, y_path)
            })
        else {
            return;
        };
        let picker = self::open(
            ui,
            self.form,
            &open.project,
            source,
            self.ref_ui.service(),
            doc,
            target,
            map_path,
            x_path,
            y_path,
            x_bounds,
            y_bounds,
            refresh_path,
            None,
            self.last_picked_map.clone(),
        );
        match picker {
            Some(picker) => self.coord_picker = Some(picker),
            None => status::set_message(ui, self.status, "No maps are available"),
        }
    }

    fn finish_coord_picker(&mut self, ui: &mut Ui<Msg>, tile: Option<(i32, i32)>) {
        let Some(picker) = self.close_coord_picker_form(ui) else {
            return;
        };
        let Some(tile) = tile else {
            return;
        };
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(map) = open.project.map_documents.get(&picker.map_key) else {
            return;
        };
        let Some(schema) = open.project.map_schema() else {
            return;
        };
        if !picker.tile_allowed(map, schema, tile) {
            status::set_message(ui, self.status, "Outside the map");
            return;
        }
        let map_name = map_display_name(&picker.map_key, map, schema);
        let doc = picker.doc.clone();
        self.last_picked_map = Some(picker.map_key.clone());
        match &picker.purpose {
            CoordPickPurpose::Quest { .. } => {
                crate::quest_doc::finish_coord_picker(self, ui, &doc, &picker.map_key, tile);
                return;
            }
            CoordPickPurpose::ClientPlace { .. } => {
                let place = ClientPlace {
                    map: picker.map_key.clone(),
                    x: tile.0,
                    y: tile.1,
                };
                self.set_paint_client_place(ui, &doc, place, true);
                status::set_message(
                    ui,
                    self.status,
                    format!("Sample tile ({}, {}) on {map_name}", tile.0, tile.1),
                );
                return;
            }
            CoordPickPurpose::MapStamp {
                layer,
                map_path,
                x_path,
                y_path,
                ..
            } => {
                let editing_warp = self
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.map.as_ref())
                    .and_then(|map| map.edit.editing.as_ref())
                    .is_some_and(|editing| editing.layer == *layer);
                if editing_warp {
                    if crate::map_edit::warps::destination_picked(
                        self,
                        ui,
                        &doc,
                        layer,
                        map_path,
                        x_path,
                        y_path,
                        &picker.map_key,
                        tile,
                        picker.warp_scope,
                    ) {
                        status::set_message(
                            ui,
                            self.status,
                            format!("Picked tile ({}, {}) on {map_name}", tile.0, tile.1),
                        );
                    }
                    return;
                }
                let edit = MapEditMsg::StampCoordSet {
                    layer: layer.clone(),
                    map_path: map_path.clone(),
                    x_path: x_path.clone(),
                    y_path: y_path.clone(),
                    map: RefValue::Key(picker.map_key.clone()),
                    x: tile.0,
                    y: tile.1,
                };
                crate::map_edit::handle_edit(self, ui, &doc, edit);
                status::set_message(
                    ui,
                    self.status,
                    format!("Picked tile ({}, {}) on {map_name}", tile.0, tile.1),
                );
                return;
            }
            CoordPickPurpose::Record { .. } => {}
        }
        let refresh_path = match &picker.purpose {
            CoordPickPurpose::Record { refresh_path, .. } => refresh_path.clone(),
            CoordPickPurpose::Quest { .. }
            | CoordPickPurpose::MapStamp { .. }
            | CoordPickPurpose::ClientPlace { .. } => None,
        };
        let Some(command) = picker.pick_command(&open.project, tile) else {
            return;
        };
        match self.execute_command(ui, &doc, command, false) {
            Ok(()) => {
                self.refresh_fields_for_doc(ui, &doc);
                if let Some(grid_path) = &refresh_path {
                    self.refresh_grid_for_doc(ui, &doc, grid_path);
                }
                status::set_message(
                    ui,
                    self.status,
                    format!("Picked tile ({}, {}) on {map_name}", tile.0, tile.1),
                );
            }
            Err(message) => status::set_message(ui, self.status, message),
        }
    }

    pub(crate) fn handle_coord_picker_message(
        &mut self,
        ui: &mut Ui<Msg>,
        message: CoordPickerMsg,
    ) {
        match message {
            CoordPickerMsg::WarpScope { scope } => {
                if let Some(picker) = self.coord_picker.as_mut() {
                    picker.warp_scope = scope;
                    if let Some(radio) = picker.warp_scope_this {
                        ui[radio].set_checked(scope == WarpDestinationScope::ThisWarp);
                    }
                    if let Some(radio) = picker.warp_scope_all {
                        ui[radio].set_checked(scope == WarpDestinationScope::Doorway);
                    }
                }
            }
            CoordPickerMsg::Result(result) => {
                if result == ModalResult::Ok {
                    let tile = self
                        .coord_picker
                        .as_ref()
                        .and_then(|picker| picker.selected_tile);
                    self.finish_coord_picker(ui, tile);
                } else {
                    self.close_coord_picker_form(ui);
                }
            }
            CoordPickerMsg::OpenMapList => {
                if let Some(picker) = self.coord_picker.as_ref() {
                    open_map_list(ui, picker);
                }
            }
            CoordPickerMsg::MapListCancelled => {
                if let Some(picker) = self.coord_picker.as_ref() {
                    ui.close_pick_list(picker.map_list);
                }
            }
            CoordPickerMsg::MapPicked(index) => {
                let Some(picker) = self.coord_picker.as_mut() else {
                    return;
                };
                ui.close_pick_list(picker.map_list);
                let Some(key) = picker
                    .map_entries
                    .get(index)
                    .and_then(|entry| entry.key.clone())
                else {
                    return;
                };
                if key == picker.map_key {
                    return;
                }
                self.last_picked_map = Some(key.clone());
                let Some(old) = self.close_coord_picker_form(ui) else {
                    return;
                };
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let reopened = open_purpose(
                    ui,
                    self.form,
                    &open.project,
                    source,
                    self.ref_ui.service(),
                    old.doc,
                    old.purpose,
                    old.x_bounds,
                    old.y_bounds,
                    Some(key),
                    None,
                );
                self.coord_picker = reopened;
            }
            other => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(picker) = self.coord_picker.as_mut() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&picker.map_key) else {
                    return;
                };
                let mut picked = None;
                let mut outside = false;
                match other {
                    CoordPickerMsg::Mouse { event } => {
                        match handle_mouse(ui, picker, map, &open.project, source, event) {
                            PickerClick::Picked(tile) => picked = Some(tile),
                            PickerClick::Outside => outside = true,
                            PickerClick::Ignored => {}
                        }
                    }
                    CoordPickerMsg::Key { event } => {
                        let _ = map_doc::handle_key(
                            ui,
                            &mut picker.map_view,
                            map,
                            &open.project,
                            source,
                            &event,
                        );
                    }
                    CoordPickerMsg::Resize { size } => {
                        map_doc::handle_resize(
                            ui,
                            &mut picker.map_view,
                            map,
                            &open.project,
                            source,
                            size,
                        );
                    }
                    CoordPickerMsg::Frame { since } => {
                        map_doc::handle_frame(
                            ui,
                            &mut picker.map_view,
                            map,
                            &open.project,
                            source,
                            since,
                        );
                    }
                    CoordPickerMsg::ToggleLayer { layer, visible } => {
                        map_doc::set_layer_visible(
                            ui,
                            &mut picker.map_view,
                            map,
                            &open.project,
                            source,
                            layer,
                            visible,
                        );
                    }
                    CoordPickerMsg::ToggleOverlays { visible } => {
                        map_doc::set_editor_overlays(
                            ui,
                            &mut picker.map_view,
                            map,
                            &open.project,
                            source,
                            visible,
                        );
                    }
                    CoordPickerMsg::ToggleAnimate { animate } => {
                        map_doc::set_animate(
                            ui,
                            &mut picker.map_view,
                            map,
                            &open.project,
                            source,
                            animate,
                        );
                    }
                    CoordPickerMsg::ToggleGrid { visible } => {
                        map_doc::set_iso_grid(
                            ui,
                            &mut picker.map_view,
                            map,
                            &open.project,
                            source,
                            visible,
                        );
                    }
                    CoordPickerMsg::ToggleSpecs { visible } => {
                        map_doc::set_specs(
                            ui,
                            &mut picker.map_view,
                            map,
                            &open.project,
                            source,
                            visible,
                        );
                    }
                    CoordPickerMsg::ZoomIn => {
                        map_doc::zoom_in(ui, &mut picker.map_view, map, &open.project, source);
                    }
                    CoordPickerMsg::ZoomOut => {
                        map_doc::zoom_out(ui, &mut picker.map_view, map, &open.project, source);
                    }
                    CoordPickerMsg::ZoomActual => {
                        map_doc::zoom_actual(ui, &mut picker.map_view, map, &open.project, source);
                    }
                    CoordPickerMsg::CenterOn { tile } => {
                        map_doc::picker_center_on(
                            ui,
                            &mut picker.map_view,
                            map,
                            &open.project,
                            source,
                            tile,
                            tile,
                        );
                    }
                    CoordPickerMsg::Result(_)
                    | CoordPickerMsg::OpenMapList
                    | CoordPickerMsg::MapPicked(_)
                    | CoordPickerMsg::MapListCancelled
                    | CoordPickerMsg::WarpScope { .. } => {}
                }
                if let Some(tile) = picked {
                    self.finish_coord_picker(ui, Some(tile));
                } else if outside {
                    status::set_message(ui, self.status, "Outside the map");
                }
            }
        }
    }

    /// Opens the coordinate picker for a map entity stamp's coordinate triple
    /// (for example the warp destination struct).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open_map_stamp_picker(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        layer: &str,
        map_path: &str,
        x_path: &str,
        y_path: &str,
        x_bounds: (i64, i64),
        y_bounds: (i64, i64),
    ) {
        if self.coord_picker.is_some() {
            status::set_message(ui, self.status, "The coordinate picker is already open");
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(source) = self.bitmaps.as_ref() else {
            return;
        };
        let record = self
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.map.as_ref())
            .and_then(|map| map.edit.stamp(layer))
            .and_then(|stamp| stamp.selected_record().cloned());
        let start_map = record
            .as_ref()
            .and_then(|record| record_value_path(record, map_path))
            .and_then(|value| resolve_map_key(&open.project, value));
        let start_x = record
            .as_ref()
            .and_then(|record| record_value_path(record, x_path))
            .and_then(|value| match value {
                Value::Int(value) => i32::try_from(*value).ok(),
                _ => None,
            })
            .unwrap_or(0);
        let start_y = record
            .as_ref()
            .and_then(|record| record_value_path(record, y_path))
            .and_then(|value| match value {
                Value::Int(value) => i32::try_from(*value).ok(),
                _ => None,
            })
            .unwrap_or(0);
        let warp_group_count = match doc {
            DocKey::Map(map_key) => self
                .documents
                .iter()
                .find(|document| &document.key == doc)
                .and_then(|document| document.map.as_ref())
                .and_then(|map_doc| {
                    let editing = map_doc.edit.editing.as_ref()?;
                    if editing.layer != *layer {
                        return None;
                    }
                    let schema = open.project.map_schema()?;
                    let map = open.project.map_documents.get(map_key)?;
                    Some(crate::map_edit::warps::warp_group_size_for_record(
                        &open.project,
                        schema,
                        map_key,
                        map,
                        layer,
                        editing.tile,
                        editing.stamp.selected,
                    ))
                })
                .unwrap_or(0),
            _ => 0,
        };
        let purpose = CoordPickPurpose::MapStamp {
            layer: layer.to_owned(),
            map_path: map_path.to_owned(),
            x_path: x_path.to_owned(),
            y_path: y_path.to_owned(),
            start_map,
            start_x,
            start_y,
            warp_group_count,
        };
        let preferred = match doc {
            DocKey::Map(key) => Some(key.clone()),
            _ => self.last_picked_map.clone(),
        };
        let picker = open_purpose(
            ui,
            self.form,
            &open.project,
            source,
            self.ref_ui.service(),
            doc.clone(),
            purpose,
            x_bounds,
            y_bounds,
            None,
            preferred,
        );
        match picker {
            Some(picker) => self.coord_picker = Some(picker),
            None => status::set_message(ui, self.status, "No maps are available"),
        }
    }

    /// Handles an `EditorMsg::PickOnMap` request from the record editor.
    pub(crate) fn open_coord_picker_for(&mut self, ui: &mut Ui<Msg>, request: EditorMsg) {
        self.open_coord_picker(ui, request);
    }

    /// Opens the coordinate picker to choose a Paint Client View sample place.
    pub(crate) fn open_client_place_picker(&mut self, ui: &mut Ui<Msg>, doc: DocKey) {
        if self.coord_picker.is_some() {
            status::set_message(ui, self.status, "The coordinate picker is already open");
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(source) = self.bitmaps.as_ref() else {
            return;
        };
        let place = self
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| {
                document
                    .paint
                    .as_ref()
                    .map(|paint| &paint.client_state)
                    .or_else(|| document.gfx.as_ref().map(|gfx| &gfx.client_state))
                    .or_else(|| {
                        document
                            .client_drawing
                            .as_ref()
                            .map(|drawing| &drawing.client_state)
                    })
            })
            .and_then(|state| state.resolved_place(&open.project));
        let picker = self::open_client_place(
            ui,
            self.form,
            &open.project,
            source,
            self.ref_ui.service(),
            doc,
            place,
        );
        match picker {
            Some(picker) => self.coord_picker = Some(picker),
            None => status::set_message(ui, self.status, "No maps are available"),
        }
    }
}
