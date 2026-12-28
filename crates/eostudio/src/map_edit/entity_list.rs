//! Entity List dock for the map editor (M7 C, D28/D30/D31).
//!
//! The dock lists every entity of the open map from all schema entity layers,
//! filtered by a free-text box. Each row carries its tile position, layer and a
//! description built from the schema roles and named references (no raw ids).
//! Stacked records on one tile (`stack = true`) are grouped into one
//! expandable row. Selecting a row centres the map on its tile.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bevel::{
    Align, Alignment, Anchors, Bevel, ColorRole, DockHost, DockPanel, DockSide, Edit, Handle,
    Image, ImageList, Label, NodeId, Panel, TreeNode, TreeView, Ui,
};
use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    MapDocument, entity_amount, entity_coord, entity_coord_triples, entity_direction,
    entity_first_ref, entity_layer_records, entity_refs, lookup_entries, record_i32, sign_text,
};
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{EntityLayerDef, Field, Role, Schema};

use crate::documents::DocKey;
use crate::map_edit::properties::presentation_label;
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbKey, ThumbService, ThumbSize};

use eostudio_render::map::WarpStyle;

use crate::app::App;
use crate::msg::{MapMsg, Msg};

/// Stable dock panel id for the Entity List.
pub const ENTITY_LIST_PANEL_ID: &str = "map-entity-list";

/// One member of a stacked entity row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityMember {
    /// Index of the record in its entity layer.
    pub index: usize,
    /// Stable tree-node key for the member.
    pub key: String,
    /// Short caption shown in the tree row (name and count).
    pub caption: String,
    /// Full one-line description shown in the tooltip and used by the filter.
    pub description: String,
    /// Icon table (for the generic table icon).
    pub icon_table: String,
    /// Real record thumbnail (async; generic table icon while loading).
    pub icon_key: Option<ThumbKey>,
    /// Warp marker style when this member is a warp record.
    pub warp_style: Option<WarpStyle>,
}

/// One Entity List row (a single entity or an expandable stack on one tile).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityRow {
    pub layer_key: String,
    pub layer_label: String,
    /// Tile coordinates, when the record has coordinate fields.
    pub coord: Option<(i32, i32)>,
    /// First record index in the layer (stable key helper).
    pub first_index: usize,
    /// Short caption shown in the tree row (name and count).
    pub caption: String,
    /// Full one-line description shown in the tooltip and used by the filter.
    pub description: String,
    /// Non-empty when several records are stacked on the same tile.
    pub members: Vec<EntityMember>,
    /// Stable tree-node key for the row.
    pub key: String,
    /// Icon table (generic table icon).
    pub icon_table: String,
    /// Real record thumbnail (async; generic table icon while loading).
    pub icon_key: Option<ThumbKey>,
    /// Warp marker style when this row is a warp record.
    pub warp_style: Option<WarpStyle>,
}

impl EntityRow {
    /// Short coordinate text shown after the caption in the tree: `(x, y)`.
    pub fn detail(&self) -> String {
        match self.coord {
            Some((x, y)) => format!("({x}, {y})"),
            None => "No tile".to_owned(),
        }
    }

    /// Full details shown as a tooltip: description, layer and tile coordinate.
    pub fn tooltip(&self) -> String {
        let position = match self.coord {
            Some((x, y)) => format!(" at ({x}, {y})"),
            None => String::new(),
        };
        let mut text = format!("{}{position}\n{}", self.description, self.layer_label);
        for member in &self.members {
            text.push('\n');
            text.push_str(&member.description);
        }
        text
    }
}

/// What Enter or double-clicking an Entity List row opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityOpenTarget {
    Record { table: String, key: Key },
    Map { key: Key, tile: (i32, i32) },
}

/// State and widgets of the Entity List dock.
#[derive(Debug)]
pub struct EntityListDock {
    pub panel: Handle<DockPanel>,
    pub map_key: Key,
    pub filter: Handle<Edit<Msg>>,
    pub tree: Handle<TreeView<Msg>>,
    pub rows: Vec<EntityRow>,
    pub filter_text: String,
    pub expanded: BTreeSet<String>,
    pub targets: HashMap<String, (i32, i32)>,
    /// Record/map target opened by Enter or double-click for each node.
    pub open_targets: HashMap<String, EntityOpenTarget>,
    /// Shown over the tree when the map has no entities or the filter hides them.
    pub empty: Handle<Label>,
    pub selected_key: Option<String>,
    pub revision: u64,
    /// Image list currently attached to the tree (generic + loaded thumbs).
    pub(crate) images: ImageList,
    /// Loaded thumbnail image index by key.
    pub thumb_indices: HashMap<ThumbKey, usize>,
    /// Thumbnail key each tree node's current image resolves to.
    pub node_thumbs: HashMap<String, ThumbKey>,
}

/// Builds the Entity List dock on the right side of `dock` and fills it for `map`.
#[allow(clippy::too_many_arguments)]
pub fn build_dock(
    ui: &mut Ui<Msg>,
    dock: Handle<DockHost<Msg>>,
    map_key: &Key,
    doc: &DocKey,
    project: &Project,
    map: &MapDocument,
    schema: &Schema,
    thumbs: Option<&ThumbService>,
) -> EntityListDock {
    let body = Panel::new().bevel_outer(Bevel::None);
    let (panel, body) = ui.dock_tool(
        dock,
        DockPanel::new("Entity List")
            .id(ENTITY_LIST_PANEL_ID)
            .closable(false),
        DockSide::Bottom,
        body,
    );
    let filter_doc = doc.clone();
    let filter = ui.add(
        body,
        Edit::new("")
            .placeholder("Filter\u{2026}")
            .accessible_name("Filter entities")
            .hint("Filter entities")
            .align(Align::Top)
            .bounds(0, 0, 0, 21)
            .on_change(move |text| {
                Msg::Map(MapMsg::EntityFilter {
                    doc: filter_doc.clone(),
                    text,
                })
            }),
    );
    let tree = ui.add(
        body,
        TreeView::new()
            .accessible_name("Entities")
            .align(Align::Client)
            .show_lines(true)
            .show_buttons(true)
            .hide_selection(false)
            .on_change({
                let doc = doc.clone();
                move |node| {
                    Msg::Map(MapMsg::EntityActivate {
                        doc: doc.clone(),
                        node,
                    })
                }
            })
            .on_click({
                let doc = doc.clone();
                move |node| {
                    Msg::Map(MapMsg::EntityActivate {
                        doc: doc.clone(),
                        node: Some(node),
                    })
                }
            })
            .on_activate({
                let doc = doc.clone();
                move |node| {
                    Msg::Map(MapMsg::EntityOpen {
                        doc: doc.clone(),
                        node,
                    })
                }
            })
            .on_expand({
                let doc = doc.clone();
                move |node| {
                    Msg::Map(MapMsg::EntityExpand {
                        doc: doc.clone(),
                        node,
                    })
                }
            })
            .on_collapse({
                let doc = doc.clone();
                move |node| {
                    Msg::Map(MapMsg::EntityCollapse {
                        doc: doc.clone(),
                        node,
                    })
                }
            }),
    );
    // Added after the tree so the empty-state message paints over the blank tree area.
    let empty = ui.add(
        body,
        Label::new("")
            .show_accel_char(false)
            .alignment(Alignment::Center)
            .word_wrap(true)
            .auto_size(false)
            .text_color(ColorRole::GrayText)
            .bounds(12, 32, 220, 48)
            .anchors(Anchors::LEFT | Anchors::TOP)
            .visible(false),
    );
    let mut state = EntityListDock {
        panel,
        map_key: map_key.clone(),
        filter,
        tree,
        rows: Vec::new(),
        filter_text: String::new(),
        expanded: BTreeSet::new(),
        targets: HashMap::new(),
        open_targets: HashMap::new(),
        empty,
        selected_key: None,
        revision: 0,
        images: ImageList::new(16, 16),
        thumb_indices: HashMap::new(),
        node_thumbs: HashMap::new(),
    };
    refresh(ui, &mut state, project, map, schema, thumbs);
    state.revision = project.revision();
    state
}

/// Rebuilds the visible rows from the project model. User-facing setters are
/// silent, so this never emits messages.
pub fn refresh(
    ui: &mut Ui<Msg>,
    dock: &mut EntityListDock,
    project: &Project,
    map: &MapDocument,
    schema: &Schema,
    thumbs: Option<&ThumbService>,
) {
    let rows = collect_entities(project, &dock.map_key, map, schema);
    dock.rows = rows.clone();
    if ui[dock.filter].text() != dock.filter_text {
        let text = dock.filter_text.clone();
        ui[dock.filter].set_text(&text);
    }
    let query = dock.filter_text.trim().to_lowercase();
    let tree = dock.tree;
    let mut visible: Vec<(&EntityRow, String, Vec<&EntityMember>)> = Vec::new();
    for row in &rows {
        let parent_matches = query.is_empty() || row_matches(row, &query);
        let members: Vec<&EntityMember> = if row.members.is_empty() {
            Vec::new()
        } else if parent_matches {
            row.members.iter().collect()
        } else {
            row.members
                .iter()
                .filter(|member| member_matches(row, member, &query))
                .collect()
        };
        if !row.members.is_empty() && !parent_matches && members.is_empty() {
            continue;
        }
        if row.members.is_empty() && !parent_matches {
            continue;
        }
        let parent_key = if row.members.is_empty() {
            format!("row:{}:{}", row.layer_key, row.first_index)
        } else {
            format!("stack:{}:{}", row.layer_key, row.first_index)
        };
        visible.push((row, parent_key, members));
    }
    let mut icon_tables: BTreeSet<String> = BTreeSet::new();
    for (row, _, members) in &visible {
        icon_tables.insert(row.icon_table.clone());
        for member in members {
            icon_tables.insert(member.icon_table.clone());
        }
    }
    if icon_tables.is_empty() {
        icon_tables.insert(String::new());
    }
    let mut tables = BTreeMap::new();
    let mut images = ImageList::new(16, 16);
    for table in icon_tables {
        let index = images.add(&table_icon(&table));
        tables.insert(table, index);
    }
    let mut thumb_indices: HashMap<ThumbKey, usize> = HashMap::new();
    let mut node_thumbs: HashMap<String, ThumbKey> = HashMap::new();
    let mut node_images: HashMap<String, usize> = HashMap::new();
    let mut warp_swatches: HashMap<(u8, u8, bool), usize> = HashMap::new();
    for (row, parent_key, members) in &visible {
        let image = if let Some(style) = row.warp_style {
            resolve_warp_swatch(style, &mut images, &mut warp_swatches)
        } else {
            resolve_node_image(
                row.icon_key.as_ref(),
                &row.icon_table,
                &tables,
                &mut images,
                &mut thumb_indices,
                &mut node_thumbs,
                parent_key,
                thumbs,
            )
        };
        node_images.insert(parent_key.clone(), image);
        for member in members {
            let image = if let Some(style) = member.warp_style {
                resolve_warp_swatch(style, &mut images, &mut warp_swatches)
            } else {
                resolve_node_image(
                    member.icon_key.as_ref(),
                    &member.icon_table,
                    &tables,
                    &mut images,
                    &mut thumb_indices,
                    &mut node_thumbs,
                    &member.key,
                    thumbs,
                )
            };
            node_images.insert(member.key.clone(), image);
        }
    }
    dock.images = images;
    dock.thumb_indices = thumb_indices;
    dock.node_thumbs = node_thumbs;
    ui[tree].set_images(dock.images.clone());
    ui[tree].clear();
    dock.targets.clear();
    dock.open_targets.clear();
    let visible_count = visible.len();
    let empty_message = if visible_count > 0 {
        String::new()
    } else if rows_is_empty(&rows) {
        "This map has no entities".to_owned()
    } else {
        let query = dock.filter_text.trim();
        if query.is_empty() {
            "This map has no entities".to_owned()
        } else {
            format!("No entities match \"{query}\"")
        }
    };
    if ui[dock.empty].caption() != empty_message {
        ui[dock.empty].set_caption(&empty_message);
    }
    let show_empty = !empty_message.is_empty();
    if ui[dock.empty].is_visible() != show_empty {
        ui[dock.empty].set_visible(show_empty);
    }

    let mut selected: Option<NodeId> = None;
    for (row, parent_key, members) in visible {
        let image = node_images.get(&parent_key).copied().unwrap_or(0);
        let node = TreeNode::new(row.caption.clone())
            .detail(row.detail())
            .hint(row.tooltip())
            .key(parent_key.clone())
            .image(image);
        let node_id = ui[tree].add_root(node);
        if let Some(coord) = row.coord {
            dock.targets.insert(parent_key.clone(), coord);
        }
        if let Some(target) =
            entity_open_target(project, schema, map, &row.layer_key, row.first_index)
        {
            dock.open_targets.insert(parent_key.clone(), target);
        }
        if dock.selected_key.as_deref() == Some(parent_key.as_str()) {
            selected = Some(node_id);
        }
        if !row.members.is_empty() {
            for member in members {
                let member_image = node_images.get(&member.key).copied().unwrap_or(0);
                let detail = format!("#{}", member.index + 1);
                let position = row
                    .coord
                    .map(|(x, y)| format!(" at ({x}, {y})"))
                    .unwrap_or_default();
                let hint = format!("{}{position}\n{}", member.description, row.layer_label);
                let child = TreeNode::new(member.caption.clone())
                    .detail(detail)
                    .hint(hint)
                    .key(member.key.clone())
                    .image(member_image);
                if let Some(child_id) = ui[tree].add_child(node_id, child) {
                    if let Some(coord) = row.coord {
                        dock.targets.insert(member.key.clone(), coord);
                    }
                    if let Some(target) =
                        entity_open_target(project, schema, map, &row.layer_key, member.index)
                    {
                        dock.open_targets.insert(member.key.clone(), target);
                    }
                    if dock.selected_key.as_deref() == Some(member.key.as_str()) {
                        selected = Some(child_id);
                    }
                }
            }
            if !query.is_empty() || dock.expanded.contains(&parent_key) {
                ui[tree].expand(node_id);
            }
        }
    }
    if selected.is_none()
        && let Some(key) = dock.selected_key.as_deref()
        && let Some(node) = ui[tree].find(key)
    {
        selected = Some(node);
    }
    if let Some(node) = selected {
        ui[tree].select(Some(node));
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_node_image(
    icon_key: Option<&ThumbKey>,
    icon_table: &str,
    tables: &BTreeMap<String, usize>,
    images: &mut ImageList,
    thumb_indices: &mut HashMap<ThumbKey, usize>,
    node_thumbs: &mut HashMap<String, ThumbKey>,
    node_key: &str,
    thumbs: Option<&ThumbService>,
) -> usize {
    if let Some(key) = icon_key {
        node_thumbs.insert(node_key.to_owned(), key.clone());
        if let Some(index) = thumb_indices.get(key).copied() {
            return index;
        }
        if let Some(thumbs) = thumbs {
            let image = thumbs.get(key).or_else(|| thumbs.request(key.clone()));
            if let Some(image) = image {
                let index = images.push(image);
                thumb_indices.insert(key.clone(), index);
                return index;
            }
        }
    }
    tables.get(icon_table).copied().unwrap_or(0)
}

/// Returns the image-list slot for a warp colour swatch, adding a 16x16 square
/// of the marker's colour on first use.
fn resolve_warp_swatch(
    style: WarpStyle,
    images: &mut ImageList,
    cache: &mut HashMap<(u8, u8, bool), usize>,
) -> usize {
    let key = (style.color, style.pattern, style.valid);
    if let Some(index) = cache.get(&key).copied() {
        return index;
    }
    let index = images.push(warp_swatch_image(style));
    cache.insert(key, index);
    index
}

/// A small 16x16 colour square with a dark outline matching a warp marker.
pub fn warp_swatch_image(style: WarpStyle) -> Image {
    let color = style.color_rgb();
    let border = [24, 24, 34, 255];
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16i32 {
        for x in 0..16i32 {
            let pixel = if (2..14).contains(&x) && (2..14).contains(&y) {
                if !style.valid && is_question_pixel(x - 5, y - 4) {
                    [255, 255, 255, 255]
                } else {
                    [color[0], color[1], color[2], 255]
                }
            } else if (1..15).contains(&x) && (1..15).contains(&y) {
                border
            } else {
                [0, 0, 0, 0]
            };
            rgba.extend_from_slice(&pixel);
        }
    }
    Image::from_rgba(16, 16, rgba).expect("16x16 swatch")
}

fn is_question_pixel(x: i32, y: i32) -> bool {
    const ROWS: [&str; 7] = [
        "01110", "10001", "00001", "00010", "00100", "00000", "00100",
    ];
    if !(0..7).contains(&y) || !(0..5).contains(&x) {
        return false;
    }
    ROWS[y as usize].as_bytes().get(x as usize) == Some(&b'1')
}

/// Applies an arrived record thumbnail to the Entity List tree rows showing
/// that record.
pub fn apply_thumb_ready(app: &mut App, ui: &mut Ui<Msg>, key: &ThumbKey, image: &Image) {
    if key.size != ThumbSize::Small16 {
        return;
    }
    let Some(dock) = app.entity_list_dock.as_mut() else {
        return;
    };
    if !dock.node_thumbs.values().any(|value| value == key) {
        return;
    }
    let index = match dock.thumb_indices.get(key).copied() {
        Some(index) => index,
        None => {
            let index = dock.images.push(image.clone());
            dock.thumb_indices.insert(key.clone(), index);
            index
        }
    };
    let tree = dock.tree;
    ui[tree].set_images(dock.images.clone());
    let keys: Vec<String> = dock
        .node_thumbs
        .iter()
        .filter(|(_, node_thumb)| *node_thumb == key)
        .map(|(node_key, _)| node_key.clone())
        .collect();
    for node_key in keys {
        if let Some(node) = ui[tree].find(&node_key) {
            ui[tree].set_node_image(node, Some(index));
        }
    }
}

fn rows_is_empty(rows: &[EntityRow]) -> bool {
    rows.is_empty()
}

/// Record/map target for a row's entity record.
fn entity_open_target(
    project: &Project,
    schema: &Schema,
    map: &MapDocument,
    layer_key: &str,
    record_index: usize,
) -> Option<EntityOpenTarget> {
    let def = schema.entity_layer(layer_key)?;
    let record = entity_layer_records(map, layer_key).get(record_index)?;
    if def.role.as_deref() == Some("warp") {
        if let Some(triple) = entity_coord_triples(def, record)
            .into_iter()
            .find(|triple| triple.table.as_deref() == Some("maps") || triple.table.is_none())
            && let RefValue::Key(key) = triple.map
            && project.map_documents.contains_key(&key)
        {
            return Some(EntityOpenTarget::Map {
                key: key.clone(),
                tile: (triple.x, triple.y),
            });
        }
        return None;
    }
    for reference in entity_refs(def, record) {
        let RefValue::Key(key) = reference.value else {
            continue;
        };
        return Some(EntityOpenTarget::Record {
            table: reference.table,
            key: key.clone(),
        });
    }
    None
}

/// Splits an Entity List node key into `(kind, layer, record index)`.
pub fn parse_node_key(key: &str) -> Option<(&str, &str, usize)> {
    let (kind, rest) = key.split_once(':')?;
    let (layer, index) = rest.rsplit_once(':')?;
    Some((kind, layer, index.parse().ok()?))
}

fn row_matches(row: &EntityRow, query: &str) -> bool {
    let coords = row
        .coord
        .map(|(x, y)| format!("({x}, {y})"))
        .unwrap_or_default();
    row.caption.to_lowercase().contains(query)
        || row.description.to_lowercase().contains(query)
        || row.layer_label.to_lowercase().contains(query)
        || coords.contains(query)
}

fn member_matches(_row: &EntityRow, member: &EntityMember, query: &str) -> bool {
    member.caption.to_lowercase().contains(query)
        || member.description.to_lowercase().contains(query)
}

/// Collects every entity of `map` from all schema entity layers, grouped into
/// stacks on tiles where the layer allows several records.
pub fn collect_entities(
    project: &Project,
    map_key: &Key,
    map: &MapDocument,
    schema: &Schema,
) -> Vec<EntityRow> {
    let Some(map_schema) = &schema.map else {
        return Vec::new();
    };
    let warp_styles = crate::map_edit::warps::map_warp_styles(project, schema, map_key, map);
    let warp_style_at = |layer: &EntityLayerDef, index: usize| {
        (layer.role.as_deref() == Some("warp"))
            .then(|| warp_styles.get(index).copied())
            .flatten()
    };
    let mut out = Vec::new();
    for layer in &map_schema.entity_layers {
        let records = entity_layer_records(map, &layer.key);
        let mut indexed: Vec<(usize, (i32, i32), &Record)> = Vec::new();
        let mut without_coord: Vec<(usize, &Record)> = Vec::new();
        for (index, record) in records.iter().enumerate() {
            match entity_coord(&layer.fields, record) {
                Some(coord) => indexed.push((index, coord, record)),
                None => without_coord.push((index, record)),
            }
        }
        indexed.sort_by_key(|(index, (x, y), _)| (*y, *x, *index));
        if layer.stack {
            type StackGroup<'a> = ((i32, i32), Vec<(usize, &'a Record)>);
            let mut groups: Vec<StackGroup<'_>> = Vec::new();
            for (index, coord, record) in indexed {
                if let Some((_, entries)) = groups.iter_mut().find(|(at, _)| *at == coord) {
                    entries.push((index, record));
                } else {
                    groups.push((coord, vec![(index, record)]));
                }
            }
            for (coord, entries) in groups {
                let mut members = Vec::new();
                for (index, record) in &entries {
                    members.push(EntityMember {
                        index: *index,
                        key: format!("member:{}:{}", layer.key, index),
                        caption: describe_entity_caption(project, schema, layer, record),
                        description: describe_entity(project, schema, layer, record),
                        icon_table: icon_table_for(layer, record),
                        icon_key: entity_icon_key(project, layer, record),
                        warp_style: warp_style_at(layer, *index),
                    });
                }
                let first_caption = members[0].caption.clone();
                let first_description = members[0].description.clone();
                let icon_table = members[0].icon_table.clone();
                let icon_key = members[0].icon_key.clone();
                let warp_style = members[0].warp_style;
                let is_stack = entries.len() > 1;
                let extra = entries.len().saturating_sub(1);
                let more = stack_more_label(layer, extra);
                let caption = if is_stack {
                    format!("{first_caption} +{more}")
                } else {
                    first_caption
                };
                let description = if is_stack {
                    format!("{first_description} +{more}")
                } else {
                    first_description
                };
                let members = if is_stack { members } else { Vec::new() };
                let key = format!(
                    "{}:{}:{}",
                    if is_stack { "stack" } else { "row" },
                    layer.key,
                    entries[0].0
                );
                out.push(EntityRow {
                    layer_key: layer.key.clone(),
                    layer_label: crate::display::entity_layer_label(layer),
                    coord: Some(coord),
                    first_index: entries[0].0,
                    caption,
                    description,
                    members,
                    key,
                    icon_table,
                    icon_key,
                    warp_style,
                });
            }
        } else {
            for (index, coord, record) in indexed {
                let caption = describe_entity_caption(project, schema, layer, record);
                let description = describe_entity(project, schema, layer, record);
                let icon_table = icon_table_for(layer, record);
                out.push(EntityRow {
                    layer_key: layer.key.clone(),
                    layer_label: crate::display::entity_layer_label(layer),
                    coord: Some(coord),
                    first_index: index,
                    caption,
                    description,
                    members: Vec::new(),
                    key: format!("row:{}:{}", layer.key, index),
                    icon_table,
                    icon_key: entity_icon_key(project, layer, record),
                    warp_style: warp_style_at(layer, index),
                });
            }
        }
        for (index, record) in without_coord {
            let caption = describe_entity_caption(project, schema, layer, record);
            let description = describe_entity(project, schema, layer, record);
            let icon_table = icon_table_for(layer, record);
            out.push(EntityRow {
                layer_key: layer.key.clone(),
                layer_label: crate::display::entity_layer_label(layer),
                coord: None,
                first_index: index,
                caption,
                description,
                members: Vec::new(),
                key: format!("row:{}:{}", layer.key, index),
                icon_table,
                icon_key: entity_icon_key(project, layer, record),
                warp_style: warp_style_at(layer, index),
            });
        }
    }
    out
}

/// Stack suffix words: "+1 more NPC" reads clearly for every layer kind.
fn stack_more_label(layer: &EntityLayerDef, extra: usize) -> String {
    let noun = match layer.role.as_deref() {
        Some("npc_spawn") => "NPC",
        Some("item_spawn") => "item",
        Some("warp") => "warp",
        Some("sign") => "sign",
        Some("door_key") => "door key",
        _ => return format!("{extra} more"),
    };
    if extra == 1 {
        format!("1 more {noun}")
    } else {
        format!("{extra} more {noun}s")
    }
}

/// Short tree caption for an entity: name and count only, with details kept
/// for the tooltip so a narrow Entity List stays scannable.
fn describe_entity_caption(
    project: &Project,
    schema: &Schema,
    layer: &EntityLayerDef,
    record: &Record,
) -> String {
    describe_entity_caption_body(project, schema, layer, record)
}

fn describe_entity_caption_body(
    project: &Project,
    schema: &Schema,
    layer: &EntityLayerDef,
    record: &Record,
) -> String {
    match layer.role.as_deref() {
        Some("npc_spawn") => {
            let name = first_ref_name(project, layer, record);
            if name == "(none)" {
                "No NPC".to_owned()
            } else {
                format!("{name} ×{}", entity_amount(layer, record).max(1))
            }
        }
        Some("item_spawn") => {
            let name = first_ref_name(project, layer, record);
            if name == "(none)" {
                "Empty item".to_owned()
            } else {
                format!("{name} ×{}", entity_amount(layer, record).max(1))
            }
        }
        Some("warp") => {
            if let Some(triple) = entity_coord_triples(layer, record)
                .into_iter()
                .find(|triple| triple.table.as_deref() == Some("maps"))
            {
                let destination = match &triple.map {
                    RefValue::Key(key) => crate::display::map_name(project, key),
                    _ => "(none)".to_owned(),
                };
                if destination == "(none)" {
                    "Warp (no destination)".to_owned()
                } else {
                    format!("Warp to {destination}")
                }
            } else {
                "Warp".to_owned()
            }
        }
        Some("sign") => {
            let text = sign_text(record);
            let title = text.title.trim();
            let message = text.message.trim();
            if !title.is_empty() {
                format!("Sign: {}", ellipsize(title, 28))
            } else if !message.is_empty() {
                format!("Sign: {}", ellipsize(message, 28))
            } else {
                "Sign (untitled)".to_owned()
            }
        }
        Some("door_key") => match key_value(layer, record) {
            Some(0) | None => "Door (no key)".to_owned(),
            Some(key) => format!("Door key {key}"),
        },
        _ => {
            let _ = schema;
            let name = first_ref_name(project, layer, record);
            if name != "(none)" {
                if has_amount_field(layer) {
                    format!("{name} ×{}", entity_amount(layer, record).max(1))
                } else {
                    ellipsize(&name, 32)
                }
            } else {
                ellipsize(&layer.label, 32)
            }
        }
    }
}

fn ellipsize(text: &str, max_chars: usize) -> String {
    let max_chars = max_chars.max(1);
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_none() || max_chars == 1 {
        head
    } else {
        let mut out: String = head.chars().take(max_chars - 1).collect();
        out.push('\u{2026}');
        out
    }
}

/// One-line schema-driven description of an entity record with named refs.
pub fn describe_entity(
    project: &Project,
    _schema: &Schema,
    layer: &EntityLayerDef,
    record: &Record,
) -> String {
    match layer.role.as_deref() {
        Some("npc_spawn") => {
            let name = first_ref_name(project, layer, record);
            let amount = entity_amount(layer, record).max(1);
            let mut details = Vec::new();
            if let Some(first) = entity_first_ref(layer, record)
                && let RefValue::Key(key) = first.value
                && let Some(label) = npc_type_label(project, &first.table, key)
            {
                details.push(label);
            }
            if let Some(direction) = direction_detail(layer, record) {
                details.push(direction);
            } else if let Some(time) = time_detail(layer, record) {
                details.push(time);
            }
            if details.is_empty() {
                format!("{name} ×{amount}")
            } else {
                format!("{name} ×{amount} ({})", details.join(", "))
            }
        }
        Some("item_spawn") => {
            let name = first_ref_name(project, layer, record);
            let amount = entity_amount(layer, record).max(1);
            let mut details = Vec::new();
            if let Some(key) = key_detail(project, layer, record) {
                details.push(key);
            }
            if let Some(time) = time_detail(layer, record) {
                details.push(time);
            }
            if details.is_empty() {
                format!("{name} ×{amount}")
            } else {
                format!("{name} ×{amount} ({})", details.join(", "))
            }
        }
        Some("warp") => {
            if let Some(triple) = entity_coord_triples(layer, record)
                .into_iter()
                .find(|triple| triple.table.as_deref() == Some("maps"))
            {
                let destination = match &triple.map {
                    RefValue::Key(key) => crate::display::map_name(project, key),
                    _ => "(none)".to_owned(),
                };
                format!("Warp to {destination} ({}, {})", triple.x, triple.y)
            } else {
                "Warp".to_owned()
            }
        }
        Some("sign") => {
            let text = sign_text(record);
            let title = text.title.trim();
            let message = text.message.trim();
            match (title.is_empty(), message.is_empty()) {
                (true, true) => "Sign (untitled)".to_owned(),
                (true, false) => format!("Sign: {message}"),
                (false, true) => format!("Sign: {title}"),
                (false, false) => format!("Sign: {title} — {message}"),
            }
        }
        Some("door_key") => match key_value(layer, record) {
            Some(0) | None => "Door (no key)".to_owned(),
            Some(key) => format!("Door key {key}"),
        },
        _ => {
            let name = first_ref_name(project, layer, record);
            if name != "(none)" {
                if has_amount_field(layer) {
                    format!("{name} ×{}", entity_amount(layer, record).max(1))
                } else {
                    name
                }
            } else {
                let mut parts = Vec::new();
                for field in &layer.fields {
                    if field.roles.iter().any(|role| {
                        matches!(role, Role::CoordX(_) | Role::CoordY(_) | Role::CoordMap(_))
                    }) {
                        continue;
                    }
                    if let Some(value) = record.get(&field.name)
                        && let Some(text) = display_value(value)
                    {
                        let label = field_label(field);
                        parts.push(format!("{label} {text}"));
                    }
                    if parts.len() == 2 {
                        break;
                    }
                }
                if parts.is_empty() {
                    layer.label.clone()
                } else {
                    parts.join(", ")
                }
            }
        }
    }
}

fn first_ref_name(project: &Project, layer: &EntityLayerDef, record: &Record) -> String {
    match entity_first_ref(layer, record) {
        Some(reference) => match reference.value {
            RefValue::Key(key) => crate::display::record_name(project, &reference.table, key),
            RefValue::Dangling(_) => "(missing)".to_owned(),
            RefValue::None => "(none)".to_owned(),
        },
        None => "(none)".to_owned(),
    }
}

fn npc_type_label(project: &Project, table: &str, key: &Key) -> Option<String> {
    let schema = project.schema(table)?;
    let field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::NpcType))?;
    let record = project.tables.get(table)?.get(key)?;
    enum_label(schema, field, record.get(&field.name)?)
}

fn enum_label(schema: &Schema, field: &Field, value: &Value) -> Option<String> {
    crate::display::field_enum_label(schema, field, value)
}

/// Label for the `direction`-role field (static NPC spawns read direction
/// from the time value; the case labels are Down/Left/Up/Right).
fn direction_detail(layer: &EntityLayerDef, record: &Record) -> Option<String> {
    let direction = usize::from(entity_direction(layer, record)?);
    for field in &layer.fields {
        if !field
            .roles_for(record)
            .iter()
            .any(|role| matches!(role, Role::Direction))
        {
            continue;
        }
        let presentation = field.presentation_for(record);
        if let Some(label) = presentation.labels.get(direction) {
            return Some(format!("facing {label}"));
        }
    }
    None
}

/// Formats a field carrying a schema unit, except a field presented as a
/// direction. The stored value is shown with its schema unit label as-is
/// (`60 s` for respawn time, `10 periods × 78 s` for chest refill time).
fn time_detail(layer: &EntityLayerDef, record: &Record) -> Option<String> {
    for field in &layer.fields {
        let presentation = field.presentation_for(record);
        if presentation
            .roles
            .iter()
            .any(|role| matches!(role, Role::Direction))
        {
            continue;
        }
        let Some(unit) = presentation
            .unit
            .as_deref()
            .map(str::trim)
            .filter(|unit| !unit.is_empty())
        else {
            continue;
        };
        let Some(value) = record_i32(record, &field.name) else {
            continue;
        };
        return Some(if unit == "seconds" {
            format!("{value} s")
        } else {
            format!("{value} {unit}")
        });
    }
    None
}

/// Names a key field's item through its schema lookup (Key items filtered by
/// the item type's `key` flag, valued by `spec1`).
fn key_detail(project: &Project, layer: &EntityLayerDef, record: &Record) -> Option<String> {
    for field in &layer.fields {
        let presentation = field.presentation_for(record);
        let Some(lookup) = &presentation.lookup else {
            continue;
        };
        if presentation.widget.as_deref() == Some("door") {
            continue;
        }
        let Some(value) = record_i32(record, &field.name) else {
            continue;
        };
        if value <= 0 {
            continue;
        }
        let label = presentation_label(field, &presentation);
        let entries = lookup_entries(project, lookup);
        return Some(
            match entries.iter().find(|entry| entry.value == i64::from(value)) {
                Some(entry) => format!("{label} {}", entry.label),
                None => format!("{label} {value}"),
            },
        );
    }
    None
}

fn key_value(layer: &EntityLayerDef, record: &Record) -> Option<i32> {
    let field = layer.fields.iter().find(|field| {
        field
            .hints
            .label
            .as_deref()
            .is_some_and(|label| label.to_ascii_lowercase().contains("key"))
            || field.name == "key"
    })?;
    record_i32(record, &field.name)
}

fn has_amount_field(layer: &EntityLayerDef) -> bool {
    layer
        .fields
        .iter()
        .any(|field| field.role(&Role::Amount) || field.name == "amount")
}

fn field_label(field: &Field) -> String {
    crate::display::field_label(field)
}

fn display_value(value: &Value) -> Option<String> {
    match value {
        Value::Int(number) => Some(number.to_string()),
        Value::Str(text) if !text.is_empty() => Some(text.clone()),
        Value::Bool(flag) => Some(if *flag { "yes" } else { "no" }.to_owned()),
        Value::Enum(label) => Some(label.clone()),
        _ => None,
    }
}

fn entity_icon_key(project: &Project, layer: &EntityLayerDef, record: &Record) -> Option<ThumbKey> {
    let reference = entity_first_ref(layer, record)?;
    let RefValue::Key(key) = &reference.value else {
        return None;
    };
    let record = project.tables.get(&reference.table)?.get(key)?;
    eostudio::thumbs::record_icon(project, &reference.table, record)
}

fn icon_table_for(layer: &EntityLayerDef, record: &Record) -> String {
    match layer.role.as_deref() {
        Some("warp") | Some("sign") => "maps".to_owned(),
        Some("door_key") => String::new(),
        _ => entity_first_ref(layer, record)
            .map(|reference| reference.table)
            .unwrap_or_default(),
    }
}

/// Finds the tile for a tree node key (used by selection activation).
pub fn target_for_key(dock: &EntityListDock, key: &str) -> Option<(i32, i32)> {
    dock.targets.get(key).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_core::schema::presets;

    #[test]
    fn time_detail_shows_the_schema_unit_label() {
        let schema = presets::load_table("0.3.x", "maps").expect("maps schema");
        let mut chest = Record::new();
        chest.insert("time".to_owned(), Value::Int(10));
        let chests = schema.entity_layer("chests").expect("chests layer");
        assert_eq!(
            time_detail(chests, &chest).as_deref(),
            Some("10 periods × 78 s")
        );

        let mut spawn = Record::new();
        spawn.insert("time".to_owned(), Value::Int(60));
        spawn.insert("spawn_type".to_owned(), Value::Enum("very_fast".to_owned()));
        let spawns = schema.entity_layer("spawns").expect("spawns layer");
        assert_eq!(time_detail(spawns, &spawn).as_deref(), Some("60 s"));
    }
}
