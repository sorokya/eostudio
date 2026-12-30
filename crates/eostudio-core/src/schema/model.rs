//! Data types for EO Studio record schemas (DESIGN.md §4.8, D23).

use std::fmt;
use std::ops::Range;

use indexmap::IndexMap;

use super::error::SchemaWarning;
use crate::record::{Record, Value};

/// Largest value an EO char (1-byte EO number) can carry.
///
/// `eolib` 3.4.0 `src/data/mod.rs:3-12` defines `CHAR_MAX = 253` (and likewise
/// `SHORT_MAX`, `THREE_MAX`, `INT_MAX`); the largest *valid* value is
/// `TYPE_MAX - 1`, as `eo-protocol/docs/encoding.md` notes ("The largest valid
/// value for each type is `TYPE_MAX - 1`").
pub const EO_CHAR_MAX: i64 = 252;
/// Largest value an EO short (2-byte EO number) can carry.
pub const EO_SHORT_MAX: i64 = 64_008;
/// Largest value an EO three (3-byte EO number) can carry.
pub const EO_THREE_MAX: i64 = 16_194_276;
/// Largest value an EO int (4-byte EO number) can carry.
pub const EO_INT_MAX: i64 = 4_097_152_080;
/// Largest value a raw `byte` encoding can carry.
pub const BYTE_MAX: i64 = 255;

/// A parsed and validated record schema (`schema/<table>.toml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schema {
    /// Table name, e.g. `shops`.
    pub table: String,
    /// Optional free-form description.
    pub description: Option<String>,
    /// Optional display name for the table (`"Pets"`); built-in tables use
    /// this to rename themselves on screen.
    pub label: Option<String>,
    /// Optional display name for one record (`"Pet"`).
    pub singular: Option<String>,
    /// Optional app icon name (one of [`crate::schema::ICON_NAMES`]).
    pub icon: Option<String>,
    /// Present when this table's records are stored inside another table's records.
    pub attach_to: Option<Attachment>,
    /// Named enums, in declaration order.
    pub enums: IndexMap<String, EnumDef>,
    /// Fields in canonical record order.
    pub fields: Vec<Field>,
    /// Section hints keyed by group name (the `group` editor hint).
    pub groups: IndexMap<String, GroupHints>,
    /// Layouts keyed by file-format name (`vanilla`, `deep`, ...).
    pub layouts: IndexMap<String, Layout>,
    /// Map-specific definitions when this is the `maps` schema (M7): graphic
    /// layers, grid layers and entity layers. Header fields live in `fields`.
    pub map: Option<MapSchema>,
    /// Client string table definitions when this is the `strings` schema.
    pub strings: Option<ClientStringSchema>,
    /// Non-fatal parse/validation warnings (for example an unknown enum
    /// attribute name that is preserved for round-tripping).
    pub warnings: Vec<SchemaWarning>,
}

impl Schema {
    /// Parses and validates a schema file.
    ///
    /// `file` is used only for error messages (for example `schema/shops.toml`).
    /// `known_tables` is the list of tables a `ref` or `attach_to` may name.
    ///
    /// All validation errors are returned together in [`SchemaErrors`].
    pub fn parse(
        file: &str,
        source: &str,
        known_tables: &[&str],
    ) -> Result<Self, crate::schema::SchemaErrors> {
        crate::schema::parse::parse_schema(file, source, known_tables)
    }

    /// Parses and validates an attached schema whose conditions may refer to
    /// fields of its owning schema (for example `drops` conditions on an NPC's
    /// `type`). Unknown condition fields are looked up in `owner` as a fallback.
    pub fn parse_with_owner(
        file: &str,
        source: &str,
        known_tables: &[&str],
        owner: &Schema,
    ) -> Result<Self, crate::schema::SchemaErrors> {
        crate::schema::parse::parse_schema_with_owner(file, source, known_tables, Some(owner))
    }

    /// Non-fatal warnings produced while parsing this schema.
    pub fn warnings(&self) -> &[SchemaWarning] {
        &self.warnings
    }

    /// Looks up a top-level field by name.
    pub fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.name == name)
    }

    /// Looks up a layout by format name.
    pub fn layout(&self, format: &str) -> Option<&Layout> {
        self.layouts.get(format)
    }

    /// The synthetic record fields of a single-document map layout: the
    /// header fields followed by one field per grid, graphic and entity layer
    /// (keyed by the schema layer key).
    pub fn document_fields(&self) -> Vec<Field> {
        map_document_fields(&self.fields, self.map.as_ref())
    }

    /// Looks up one entity layer definition by key.
    pub fn entity_layer(&self, key: &str) -> Option<&EntityLayerDef> {
        self.map
            .as_ref()?
            .entity_layers
            .iter()
            .find(|layer| layer.key == key)
    }

    /// Looks up one grid layer definition by key.
    pub fn grid_layer(&self, key: &str) -> Option<&GridLayerDef> {
        self.map
            .as_ref()?
            .grid_layers
            .iter()
            .find(|layer| layer.key == key)
    }

    /// Looks up one graphic layer definition by key.
    pub fn graphic_layer(&self, key: &str) -> Option<&GraphicLayerDef> {
        self.map
            .as_ref()?
            .graphic_layers
            .iter()
            .find(|layer| layer.key == key)
    }

    /// The storage capacity of the integer field at `path` across this
    /// schema's layouts: the smallest `(min, max)` any layout encoding can
    /// hold. List indexes in `path` (for example `trades[0].max_amount`) are
    /// ignored. Returns `None` when no layout encodes the path as an integer.
    pub fn int_storage_capacity(&self, path: &str) -> Option<(i64, i64)> {
        let mut segments: Vec<&str> = path
            .split('.')
            .filter_map(|segment| {
                let name = segment.split('[').next().unwrap_or(segment);
                (!name.is_empty()).then_some(name)
            })
            .collect();
        if segments.is_empty() {
            return None;
        }
        // Attached records are parsed with their table name as a path prefix.
        if self.attach_to.is_some() && segments.first() == Some(&self.table.as_str()) {
            let table_is_field = self.fields.iter().any(|field| field.name == self.table);
            let next_is_field = segments
                .get(1)
                .is_some_and(|name| self.fields.iter().any(|field| field.name == *name));
            if !table_is_field || next_is_field {
                segments.remove(0);
            }
        }
        let mut cap_min: Option<i64> = None;
        let mut cap_max: Option<i64> = None;
        for layout in self.layouts.values() {
            let mut found = Vec::new();
            collect_int_capacity(&layout.items, &self.fields, &segments, &mut found);
            for (min, max) in found {
                cap_min = Some(cap_min.map_or(min, |current: i64| current.max(min)));
                cap_max = Some(cap_max.map_or(max, |current: i64| current.min(max)));
            }
        }
        cap_min.zip(cap_max)
    }

    /// Serialises this schema to canonical, deterministic TOML.
    pub fn to_toml(&self) -> String {
        crate::schema::write::schema_to_toml(self)
    }

    /// Looks up an enum by name.
    pub fn enum_def(&self, name: &str) -> Option<&EnumDef> {
        self.enums.get(name)
    }

    /// Looks up section hints and applicability for a group name.
    pub fn group(&self, name: &str) -> Option<&GroupHints> {
        self.groups.get(name)
    }

    /// The top-level field holding the record's own numeric id, if the schema
    /// declares one with the `id` role.
    pub fn id_field(&self) -> Option<&Field> {
        self.fields.iter().find(|field| field.role(&Role::Id))
    }

    /// Whether enum `enum_name` has `label` in the named flag (for example
    /// `NpcType`'s `combat` flag). Unknown enums, labels and flags return
    /// `false`; behaviour driven by a flag then simply switches off.
    pub fn enum_has_flag(&self, enum_name: &str, label: &str, flag: &str) -> bool {
        self.enums
            .get(enum_name)
            .is_some_and(|definition| definition.has_flag(label, flag))
    }

    /// Whether `record`'s value for `field` is a member of `flag` on that
    /// field's enum. An integer value is resolved through the enum definition.
    pub fn field_has_flag(&self, field: &Field, record: &Record, flag: &str) -> bool {
        let FieldType::Enum { name } = &field.ty else {
            return false;
        };
        match record.get(&field.name) {
            Some(Value::Enum(label)) => self.enum_has_flag(name, label, flag),
            Some(Value::Int(value)) => self
                .enum_def(name)
                .and_then(|definition| definition.variant(*value))
                .is_some_and(|label| self.enum_has_flag(name, label, flag)),
            _ => false,
        }
    }

    /// Looks up an attribute on one enum value (`[enum_attrs.<Enum>.<Label>]`).
    pub fn enum_attr(&self, enum_name: &str, label: &str, attr: &str) -> Option<&EnumAttrValue> {
        self.enums
            .get(enum_name)
            .and_then(|definition| definition.attr(label, attr))
    }

    /// Looks up a string enum value attribute.
    pub fn enum_attr_str(&self, enum_name: &str, label: &str, attr: &str) -> Option<&str> {
        self.enum_attr(enum_name, label, attr)
            .and_then(EnumAttrValue::as_str)
    }

    /// Looks up an integer enum value attribute.
    pub fn enum_attr_int(&self, enum_name: &str, label: &str, attr: &str) -> Option<i64> {
        self.enum_attr(enum_name, label, attr)
            .and_then(EnumAttrValue::as_int)
    }

    /// Looks up a list-of-strings enum value attribute.
    pub fn enum_attr_list(&self, enum_name: &str, label: &str, attr: &str) -> Option<&[String]> {
        self.enum_attr(enum_name, label, attr)
            .and_then(EnumAttrValue::as_list)
    }

    /// Looks up an enum value attribute for a field's current value in a
    /// record. An integer value is resolved through the field's enum.
    pub fn field_enum_attr(
        &self,
        field: &Field,
        record: &Record,
        attr: &str,
    ) -> Option<&EnumAttrValue> {
        let FieldType::Enum { name } = &field.ty else {
            return None;
        };
        let label = match record.get(&field.name)? {
            Value::Enum(label) => label.as_str(),
            Value::Int(value) => self
                .enum_def(name)
                .and_then(|definition| definition.variant(*value))?,
            _ => return None,
        };
        self.enum_attr(name, label, attr)
    }

    /// Resolves the coordinate triples in effect for `record`: every
    /// `coord_map` role paired with the `coord_x` and `coord_y` of the same
    /// optional group. Roles come from the matching case when it sets them,
    /// otherwise from the field's base roles.
    pub fn coord_triples<'a>(&'a self, record: &Record) -> Vec<CoordTriple<'a>> {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Kind {
            Map,
            X,
            Y,
        }
        let mut entries: Vec<(Kind, Option<&'a str>, &'a Field)> = Vec::new();
        for field in &self.fields {
            for role in field.roles_for(record) {
                match role {
                    Role::CoordMap(group) => entries.push((Kind::Map, group.as_deref(), field)),
                    Role::CoordX(group) => entries.push((Kind::X, group.as_deref(), field)),
                    Role::CoordY(group) => entries.push((Kind::Y, group.as_deref(), field)),
                    _ => {}
                }
            }
        }
        let mut triples = Vec::new();
        for (kind, group, field) in &entries {
            if *kind != Kind::Map {
                continue;
            }
            let x = entries
                .iter()
                .find(|(candidate_kind, candidate_group, _)| {
                    *candidate_kind == Kind::X && *candidate_group == *group
                })
                .map(|(_, _, candidate)| *candidate);
            let y = entries
                .iter()
                .find(|(candidate_kind, candidate_group, _)| {
                    *candidate_kind == Kind::Y && *candidate_group == *group
                })
                .map(|(_, _, candidate)| *candidate);
            if let (Some(x), Some(y)) = (x, y) {
                triples.push(CoordTriple {
                    group: *group,
                    map: field,
                    x,
                    y,
                });
            }
        }
        triples
    }
}

/// Client string table definitions declared by `schema/strings.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientStringSchema {
    pub tables: Vec<StringTableDef>,
    pub groups: Vec<StringGroupDef>,
}

impl ClientStringSchema {
    /// Looks up a table definition by EDF file stem (`dat001`).
    pub fn table(&self, file: &str) -> Option<&StringTableDef> {
        self.tables.iter().find(|table| table.file == file)
    }

    /// Looks up a group definition by id.
    pub fn group(&self, id: &str) -> Option<&StringGroupDef> {
        self.groups.iter().find(|group| group.id == id)
    }

    /// Looks up the group containing an EDF file stem, with its column.
    pub fn group_for_file(&self, file: &str) -> Option<(&StringGroupDef, &StringGroupColumn)> {
        self.groups.iter().find_map(|group| {
            group
                .columns
                .iter()
                .find(|column| column.file == file)
                .map(|column| (group, column))
        })
    }

    /// Whether `file` belongs to a grouped multilingual document.
    pub fn is_grouped(&self, file: &str) -> bool {
        self.group_for_file(file).is_some()
    }

    /// Looks up the source table of a derived table.
    pub fn derived_source(&self, file: &str) -> Option<&str> {
        match &self.table(file)?.layout {
            StringLayout::Derived { source, .. } => Some(source.as_str()),
            _ => None,
        }
    }

    /// Every table with a derived (generated) layout.
    pub fn derived_tables(&self) -> impl Iterator<Item = &StringTableDef> {
        self.tables
            .iter()
            .filter(|table| matches!(table.layout, StringLayout::Derived { .. }))
    }
}

/// One EDF string table declared in the schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringTableDef {
    /// File stem, e.g. `dat001` (`data/dat001.edf` / `strings/dat001.toml`).
    pub file: String,
    /// User-facing table title.
    pub title: String,
    /// How the file bytes are encoded.
    pub encoding: StringEncoding,
    /// How the decoded lines map to entries.
    pub layout: StringLayout,
    /// Whether the client looks the table's entries up by line number
    /// (song names at `id - 1`, eo-verity client/game-0.3.29k/Stringunit.cpp:119).
    /// Indexed tables keep their line positions: the editor offers only
    /// adding at the end and clearing a line.
    pub indexed: bool,
}

impl StringTableDef {
    pub fn is_derived(&self) -> bool {
        matches!(self.layout, StringLayout::Derived { .. })
    }
}

/// One EDF file encoding name accepted in the schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringEncoding {
    /// Plain Windows-1252 CRLF text (`plain`).
    Plain,
    /// Each line is scrambled independently with this divisor (`line_scramble_N`).
    LineScramble(u8),
    /// The whole file is one scrambled byte stream (`whole_file_scramble_N`).
    WholeFileScramble(u8),
}

impl StringEncoding {
    /// Parses the project/schema encoding name.
    pub fn parse(name: &str) -> Option<Self> {
        if name == "plain" {
            return Some(Self::Plain);
        }
        if let Some(digits) = name.strip_prefix("line_scramble_") {
            return digits
                .parse::<u8>()
                .ok()
                .filter(|divisor| *divisor != 0)
                .map(Self::LineScramble);
        }
        if let Some(digits) = name.strip_prefix("whole_file_scramble_") {
            return digits
                .parse::<u8>()
                .ok()
                .filter(|divisor| *divisor != 0)
                .map(Self::WholeFileScramble);
        }
        None
    }

    /// The canonical schema/TOML encoding name.
    pub fn name(self) -> String {
        match self {
            Self::Plain => "plain".to_owned(),
            Self::LineScramble(divisor) => format!("line_scramble_{divisor}"),
            Self::WholeFileScramble(divisor) => format!("whole_file_scramble_{divisor}"),
        }
    }
}

/// The generation rule for a read-only, derived string table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringDerived {
    /// `DAT001.ID{...}` credits check generated from the credits table.
    CreditsCheck,
}

impl StringDerived {
    pub fn parse(name: &str) -> Option<Self> {
        (name == "credits_check").then_some(Self::CreditsCheck)
    }
}

/// How a decoded string table's logical entries are laid out in its lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StringLayout {
    /// One logical entry per line (normal EDF text table).
    Lines,
    /// One line holding values each followed by `delimiter` (word filter).
    List { delimiter: char },
    /// A generated, read-only file computed from `source` (credits check).
    Derived { kind: StringDerived, source: String },
}

/// One language column in a grouped multilingual document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringGroupColumn {
    /// Language display name, e.g. `English`.
    pub language: String,
    /// Source EDF file stem, e.g. `dat005`.
    pub file: String,
}

/// How a grouped document's lines map to logical rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StringGroupLayout {
    /// One line per row and language (`dat006` UI texts).
    #[default]
    Lines,
    /// Two lines per row and language: a title followed by a message
    /// (eo-verity client/game-0.3.29k/Stringunit.cpp:68-83, where
    /// `GetDialogText(dialog_id, want_body)` reads lines `2*id-2` and
    /// `2*id-1`).
    Pairs,
}

impl StringGroupLayout {
    /// Parses the schema's group layout name.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "lines" => Some(Self::Lines),
            "pairs" => Some(Self::Pairs),
            _ => None,
        }
    }

    /// The canonical schema name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Lines => "lines",
            Self::Pairs => "pairs",
        }
    }

    /// Number of EDF lines per logical row and language.
    pub fn lines_per_row(self) -> usize {
        match self {
            Self::Lines => 1,
            Self::Pairs => 2,
        }
    }
}

/// A grouped document presenting the same string ids in several languages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringGroupDef {
    /// Stable group id, e.g. `dialog`.
    pub id: String,
    /// User-facing document title, e.g. `Dialog Texts`.
    pub title: String,
    /// How each language file's lines map to rows.
    pub layout: StringGroupLayout,
    /// Whether the client looks rows up by line number (`Stringunit.cpp:80-83`
    /// for dialog pairs, `:101` for UI text `id - 1`). Indexed groups keep
    /// their row positions: the editor offers only adding at the end and
    /// clearing a row.
    pub indexed: bool,
    /// Language columns in display order.
    pub columns: Vec<StringGroupColumn>,
}

/// Map-specific schema definitions (M7, D37).
///
/// Header fields are the schema's top-level [`Schema::fields`]. The layers
/// below describe the ordered graphic layers, grid layers (the tile-spec
/// grid) and entity layers (NPC spawns, doors, chests, warps, signs).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MapSchema {
    pub graphic_layers: Vec<GraphicLayerDef>,
    pub grid_layers: Vec<GridLayerDef>,
    pub entity_layers: Vec<EntityLayerDef>,
}

/// An ordered graphic layer definition (`[[map.graphic_layers]]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicLayerDef {
    pub key: String,
    pub label: String,
    /// Graphics library file holding the layer bitmaps (`gfx003`, ...).
    pub gfx: String,
    /// Resource id offset added to the stored graphic value (`g + 100`).
    pub resource_offset: i32,
    /// Draw pass the layer joins.
    pub pass: DrawPass,
    /// Order within the draw pass.
    pub order: i64,
    /// Placement anchor relative to the tile origin.
    pub anchor: Anchor,
    pub offset_x: i32,
    pub offset_y: i32,
    /// Row offset (`dy`) between the visited row and the stored tile row.
    pub cell_offset_y: i32,
    /// Animation rule for this layer.
    pub animation: AnimationRule,
    /// Width threshold above which the sheet splits into animation frames.
    pub animation_threshold: u32,
    /// Number of animation frames in the quarter-width sheet.
    pub animation_frames: u8,
    /// Alpha blend level (`0` means colour-keyed).
    pub blend_alpha: u8,
    /// Header field supplying the prefill graphic for this layer, if any.
    pub fill_field: Option<String>,
    /// Optional editor palette icon resource (`gfx003:101`).
    pub icon: Option<String>,
    /// Hide this layer's tile on trap/hidden-spike specs (client objects rule).
    pub spec_hidden: bool,
    pub span: Option<Range<usize>>,
}

/// The client draw pass a graphic layer belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawPass {
    Ground,
    Shadow,
    Row,
    Overlay2,
}

impl DrawPass {
    pub fn parse(source: &str) -> Option<Self> {
        match source {
            "ground" => Some(Self::Ground),
            "shadow" => Some(Self::Shadow),
            "row" => Some(Self::Row),
            "overlay2" => Some(Self::Overlay2),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Ground => "ground",
            Self::Shadow => "shadow",
            Self::Row => "row",
            Self::Overlay2 => "overlay2",
        }
    }
}

/// How a graphic layer sprite is anchored to its tile origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// Top-left corner at tile origin + offset.
    TopLeft,
    /// Bottom-centre at `(origin + offset) - (width/2, height)`.
    BottomCenter,
    /// Bottom-left at `(origin + offset) - (0, height)`.
    BottomLeft,
}

impl Anchor {
    pub fn parse(source: &str) -> Option<Self> {
        match source {
            "top_left" => Some(Self::TopLeft),
            "bottom_center" => Some(Self::BottomCenter),
            "bottom_left" => Some(Self::BottomLeft),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::BottomCenter => "bottom_center",
            Self::BottomLeft => "bottom_left",
        }
    }
}

/// Animation rule for a graphic layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationRule {
    None,
    Tile,
    Wall,
}

impl AnimationRule {
    pub fn parse(source: &str) -> Option<Self> {
        match source {
            "none" => Some(Self::None),
            "tile" => Some(Self::Tile),
            "wall" => Some(Self::Wall),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Tile => "tile",
            Self::Wall => "wall",
        }
    }
}

/// A tile grid layer definition (`[[map.grid_layers]]`), such as the tile
/// specs grid. Tiles hold an enum value; enum attrs name the palette icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridLayerDef {
    pub key: String,
    pub label: String,
    pub enum_name: String,
    /// Field name used inside the synthetic tile struct in layouts.
    pub field: String,
    /// Optional semantic role (`spec` for the tile-spec grid).
    pub role: Option<String>,
    pub span: Option<Range<usize>>,
}

/// A schema rule requiring an entity's tile to carry a grid enum flag.
///
/// Declared as `requires = { grid = "<grid layer key>", flag = "<enum flag>" }`
/// on an entity layer (D37). Validation checks the grid layer at the entity's
/// coordinates; when the tile is empty or its enum value is not in the flag,
/// the record is reported as `entity-requires`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityRequirement {
    /// Grid layer key the rule reads.
    pub grid: String,
    /// Named enum flag (`[enum_flags.<Enum>]`) the tile's value must carry.
    pub flag: String,
}

/// An entity layer definition (`[[map.entity_layers]]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityLayerDef {
    pub key: String,
    pub label: String,
    /// Optional semantic role (`npc_spawn`, `item_spawn`, `warp`, `sign`,
    /// `door_key`).
    pub role: Option<String>,
    /// Whether several records may share one tile (spawn stacks).
    pub stack: bool,
    /// Whether the layout groups records into rows (`y`, `tiles`), as EMF does
    /// for warps. The canonical model still stores one record per tile.
    pub row_grouped: bool,
    /// Optional schema rule tying this layer's records to a grid enum flag on
    /// the same tile.
    pub requires: Option<EntityRequirement>,
    /// Marker colour (`#rrggbb`) drawn for this layer's records on the map.
    pub marker_color: Option<String>,
    /// One-character (or built-in glyph) marker symbol for this layer.
    pub marker_glyph: Option<String>,
    pub fields: Vec<Field>,
    pub span: Option<Range<usize>>,
}

/// Roles accepted on map entity layers.
pub const ENTITY_LAYER_ROLES: &[&str] = &["npc_spawn", "item_spawn", "warp", "sign", "door_key"];

/// Semantic role accepted on a grid layer.
pub const GRID_LAYER_ROLE_SPEC: &str = "spec";

/// A resolved map/x/y coordinate triple for one record (M4.9).
///
/// `group` is the optional `coord_map:<group>` name shared by the three
/// fields. Triples are returned in schema field order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoordTriple<'a> {
    pub group: Option<&'a str>,
    pub map: &'a Field,
    pub x: &'a Field,
    pub y: &'a Field,
}

/// An attached table stored inside records of the owning table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    /// Owning table name, e.g. `npcs`.
    pub table: String,
    /// Field in this schema that holds the owning record's numeric id
    /// (for example `npc_id` in drops).
    pub owner_field: String,
}

/// A named enum: variant name to integer value, in declaration order, plus
/// named flags grouping variants (`[enum_flags.<Name>]`).
///
/// Flags live on the enum definition so later per-value attributes
/// (`[enum_attrs.<Name>.<Variant>]`, M4.9 task F) can join the same `EnumDef`
/// as another map keyed by variant name. Both top-level TOML tables are keyed
/// by enum name and merged into [`Schema::enums`] while parsing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EnumDef {
    pub values: IndexMap<String, i64>,
    /// Named flags: flag name to member variant labels, in declaration order.
    pub flags: IndexMap<String, Vec<String>>,
    /// Per-variant attributes: variant label to attribute name/value, in
    /// declaration order (`[enum_attrs.<Enum>.<Label>]`).
    pub attrs: IndexMap<String, IndexMap<String, EnumAttrValue>>,
}

/// One value in an enum value attribute table (a string, an integer, or a
/// list of strings such as `previews`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnumAttrValue {
    String(String),
    Int(i64),
    List(Vec<String>),
}

impl EnumAttrValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[String]> {
        match self {
            Self::List(values) => Some(values),
            _ => None,
        }
    }
}

impl fmt::Display for EnumAttrValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::String(value) => f.write_str(value),
            Self::Int(value) => write!(f, "{value}"),
            Self::List(values) => f.write_str(&values.join(", ")),
        }
    }
}

/// The fixed vocabulary of enum value attribute names the app understands.
pub const ENUM_ATTR_NAMES: &[&str] = &[
    "equip_slot",
    "paperdoll",
    "doll_field",
    "gender_field",
    "previews",
    "icon",
    "color",
    "glyph",
    "label",
    "cursor",
    "trap",
    "hidden",
    "marker",
];
/// Accepted values of the `equip_slot` enum attribute.
pub const EQUIP_SLOT_ATTR_VALUES: &[&str] = &[
    "weapon",
    "shield",
    "armor",
    "hat",
    "boots",
    "gloves",
    "accessory",
    "belt",
    "necklace",
    "ring",
    "armlet",
    "bracer",
];
/// Accepted values of the `paperdoll` enum attribute.
pub const PAPERDOLL_ATTR_VALUES: &[&str] = &["armor", "weapon", "shield", "hat", "boots"];
/// Accepted values of the `previews` enum attribute.
pub const PREVIEW_ATTR_VALUES: &[&str] = &["inventory", "ground", "equipment"];

/// A preview pane an item record editor can show (`previews` enum attribute).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreviewPane {
    Inventory,
    Ground,
    Equipment,
}

impl PreviewPane {
    pub fn parse(source: &str) -> Option<Self> {
        match source {
            "inventory" => Some(Self::Inventory),
            "ground" => Some(Self::Ground),
            "equipment" => Some(Self::Equipment),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Inventory => "inventory",
            Self::Ground => "ground",
            Self::Equipment => "equipment",
        }
    }
}

impl EnumDef {
    /// Returns the numeric value of a variant name.
    pub fn value(&self, name: &str) -> Option<i64> {
        self.values.get(name).copied()
    }

    /// Returns the variant name for a numeric value.
    pub fn variant(&self, value: i64) -> Option<&str> {
        self.values
            .iter()
            .find_map(|(name, candidate)| (*candidate == value).then_some(name.as_str()))
    }

    /// Returns the member labels of a named flag, if the flag exists.
    pub fn flag(&self, name: &str) -> Option<&[String]> {
        self.flags.get(name).map(Vec::as_slice)
    }

    /// Whether `label` is a member of the named flag.
    pub fn has_flag(&self, label: &str, flag: &str) -> bool {
        self.flags
            .get(flag)
            .is_some_and(|labels| labels.iter().any(|member| member == label))
    }

    /// Returns one attribute of a variant, if present.
    pub fn attr(&self, label: &str, name: &str) -> Option<&EnumAttrValue> {
        self.attrs.get(label).and_then(|attrs| attrs.get(name))
    }

    /// Returns all attributes of a variant in declaration order.
    pub fn variant_attrs(&self, label: &str) -> Option<&IndexMap<String, EnumAttrValue>> {
        self.attrs.get(label)
    }
}

/// A field in the canonical record model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub ty: FieldType,
    /// Hidden in the editor and preserved across edits and round trips.
    pub reserved: bool,
    pub roles: Vec<Role>,
    pub reference: Option<FieldRef>,
    /// Reference target for each primitive element of a list field
    /// (`of = { type = "int", ref = "spells" }`). Element values use the same
    /// reference representation as other reference fields: a resolved key,
    /// `None` for id 0, or a dangling number kept from import.
    pub element_reference: Option<FieldRef>,
    pub hints: EditorHints,
    pub default: Option<DefaultValue>,
    /// Byte range of this field's TOML table in the source document, kept for
    /// editor diagnostics and navigation.
    pub span: Option<Range<usize>>,
}

impl Field {
    pub fn role(&self, wanted: &Role) -> bool {
        self.roles.iter().any(|role| role == wanted)
    }

    /// The first `[[fields.cases]]` entry whose `when` condition matches
    /// `record`, if any.
    pub fn matching_case(&self, record: &Record) -> Option<&FieldCase> {
        self.hints.cases.iter().find(|case| {
            record
                .get(&case.when.field)
                .is_some_and(|value| case.when.matches(value))
        })
    }

    /// The roles in effect for `field` on `record`: the matching case's roles
    /// when it sets them, otherwise the field's base roles.
    pub fn roles_for(&self, record: &Record) -> &[Role] {
        match self
            .matching_case(record)
            .and_then(|case| case.roles.as_deref())
        {
            Some(roles) => roles,
            None => &self.roles,
        }
    }

    /// Whether this field is used by the given record. A field without an
    /// `applies` condition is used by every record; otherwise the condition
    /// field's value in `record` must match one of the condition values.
    pub fn applies_to(&self, record: &Record) -> bool {
        match &self.hints.applies {
            None => true,
            Some(condition) => record
                .get(&condition.field)
                .is_some_and(|value| condition.matches(value)),
        }
    }

    /// Resolves the editor presentation of this field for a record: the base
    /// hints, with the first matching `[[fields.cases]]` overriding label,
    /// help, unit, reference, widget, labels and roles.
    pub fn presentation_for(&self, record: &Record) -> FieldPresentation {
        let (base_min, base_max) = match &self.ty {
            FieldType::Int { min, max } => (Some(*min), Some(*max)),
            _ => (None, None),
        };
        let mut presentation = FieldPresentation {
            label: self.hints.label.clone(),
            help: self.hints.help.clone(),
            unit: self.hints.unit.clone(),
            reference: self.reference.clone(),
            widget: self.hints.widget.clone(),
            labels: self.hints.labels.clone(),
            lookup: self.hints.lookup.clone(),
            roles: self.roles_for(record).to_vec(),
            min: base_min,
            max: base_max,
        };
        let Some(case) = self.matching_case(record) else {
            return presentation;
        };
        if let Some(label) = &case.label {
            presentation.label = Some(label.clone());
        }
        if let Some(help) = &case.help {
            presentation.help = Some(help.clone());
        }
        if let Some(unit) = &case.unit {
            presentation.unit = Some(unit.clone());
        }
        if let Some(reference) = &case.reference {
            presentation.reference = Some(reference.clone());
        }
        if let Some(widget) = &case.widget {
            presentation.widget = Some(widget.clone());
        }
        if !case.labels.is_empty() {
            presentation.labels = case.labels.clone();
        }
        if let Some(lookup) = &case.lookup {
            presentation.lookup = Some(lookup.clone());
        }
        if let Some(min) = case.min {
            presentation.min = Some(min);
        }
        if let Some(max) = case.max {
            presentation.max = Some(max);
        }
        presentation
    }
}

/// A field's value type, independent of its binary layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldType {
    Int {
        min: i64,
        max: i64,
    },
    String {
        max_length: u32,
    },
    Bool,
    Enum {
        name: String,
    },
    /// A list; the element type may be a primitive or a [`FieldType::Struct`].
    List {
        item: Box<FieldType>,
        min_items: u32,
        max_items: u32,
    },
    /// A nested struct whose fields are themselves full schema fields.
    Struct(Vec<Field>),
}

impl FieldType {
    /// Short human-readable name used in diagnostics.
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Int { .. } => "int",
            Self::String { .. } => "string",
            Self::Bool => "bool",
            Self::Enum { .. } => "enum",
            Self::List { .. } => "list",
            Self::Struct(_) => "struct",
        }
    }
}

/// A schema field role (DESIGN.md §4.8).
///
/// The complete known set lives in [`ROLE_NAMES`]; keep the two in sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    Name,
    /// Optional graphic file, e.g. `graphic:gfx023`.
    Graphic(Option<String>),
    Ref,
    NpcType,
    BehaviorId,
    ItemType,
    EquipSlot,
    /// Equipment doll graphic (raw EIF `spec_value`, EO Studio `spec1`),
    /// used on the actor instead of the record icon (`docs/rendering/actors.md`
    /// §0.2, `K/Itemvalues.cpp:181`, `S/Packets.cpp:8486,8564,8642,8668,8694`).
    DollGraphic,
    /// Map field of a coordinate triple (`coord_map` or `coord_map:<group>`).
    /// The optional group pairs several triples on one record.
    CoordMap(Option<String>),
    /// X tile field paired with a `coord_map` of the same group.
    CoordX(Option<String>),
    /// Y tile field paired with a `coord_map` of the same group.
    CoordY(Option<String>),
    Owner,
    /// The field holds the record's own numeric id (for example a shop's
    /// behaviour id). Such a field is omitted from record TOML; the id lock
    /// supplies it on export.
    Id,
    /// A drop chance in 1/64000 units (`Npcvalues.cpp:254-280`).
    DropRate,
    /// An NPC talk-line chance percentage (0-100).
    TalkRate,
    /// The amount/quantity column of a list-of-structs row.
    Amount,
    /// A class's combat stat group selector.
    StatGroup,
    Stat(Stat),
    /// Minimum character level a shop or skill master is meant for.
    MinLevel,
    /// Maximum character level a shop or skill master is meant for.
    MaxLevel,
    /// Shop trade rows (list of item, buy price, sell price, max amount).
    TradeList,
    /// Shop trade buy price.
    BuyPrice,
    /// Shop trade sell price.
    SellPrice,
    /// Maximum quantity of a trade row or drop row.
    MaxAmount,
    /// Shop craft recipes.
    CraftList,
    /// A craft recipe's ingredient rows.
    IngredientList,
    /// Skill master spell price.
    Price,
    /// Skill master taught-spell rows.
    SkillList,
    /// Level required to learn a spell.
    LevelRequirement,
    /// Four prerequisite spell slots on a skill master row.
    SkillRequirements,
    /// Minimum amount of a drop row.
    MinAmount,
    /// Inn sleep cost field (stored by some layouts only).
    SleepCost,
    /// Character level at which an inn's alternate spawn replaces the normal one.
    AlternateSpawnLevel,
    /// Inn citizenship question/answer pairs.
    QuestionList,
    /// Citizenship question text.
    Question,
    /// Citizenship answer text.
    Answer,
    /// NPC ambient talk message rows.
    TalkMessages,
    /// One NPC ambient talk message.
    TalkMessage,
    /// Map header field holding the stored width.
    MapWidth,
    /// Map header field holding the stored height.
    MapHeight,
    /// Map header field holding the relog (reappear) X coordinate.
    MapRelogX,
    /// Map header field holding the relog (reappear) Y coordinate.
    MapRelogY,
    /// Map header struct field holding the music track and control.
    MapMusic,
    /// Facing direction value (0 Down, 1 Left, 2 Up, 3 Right). Used on the
    /// per-case time field of static NPC spawns.
    Direction,
    /// Arena map reference field.
    ArenaMap,
    /// Arena time between rounds, in 1/16-second ticks.
    ArenaTime,
    /// Arena fighter count at which a round is held.
    ArenaFighters,
    /// Arena waiting-to-arena tile pair list.
    ArenaPlaces,
}

/// The six Endless Online character stats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stat {
    Str,
    Intl,
    Wis,
    Agi,
    Con,
    Cha,
}

impl Stat {
    pub fn parse(source: &str) -> Option<Self> {
        match source {
            "str" => Some(Self::Str),
            "intl" => Some(Self::Intl),
            "wis" => Some(Self::Wis),
            "agi" => Some(Self::Agi),
            "con" => Some(Self::Con),
            "cha" => Some(Self::Cha),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Str => "str",
            Self::Intl => "intl",
            Self::Wis => "wis",
            Self::Agi => "agi",
            Self::Con => "con",
            Self::Cha => "cha",
        }
    }
}

/// All role spellings accepted by the schema language, for docs and diagnostics.
///
/// `graphic:<file>` is a family; any non-empty file name after the colon is valid.
pub const ROLE_NAMES: &[&str] = &[
    "name",
    "graphic",
    "graphic:<file>",
    "ref",
    "npc_type",
    "behavior_id",
    "item_type",
    "equip_slot",
    "doll_graphic",
    "coord_map",
    "coord_x",
    "coord_y",
    "coord_map:<group>",
    "coord_x:<group>",
    "coord_y:<group>",
    "owner",
    "id",
    "drop_rate",
    "talk_rate",
    "amount",
    "stat_group",
    "min_level",
    "max_level",
    "trade_list",
    "buy_price",
    "sell_price",
    "max_amount",
    "craft_list",
    "ingredient_list",
    "price",
    "skill_list",
    "level_requirement",
    "skill_requirements",
    "min_amount",
    "sleep_cost",
    "alternate_spawn_level",
    "question_list",
    "question",
    "answer",
    "talk_messages",
    "talk_message",
    "map_width",
    "map_height",
    "map_relog_x",
    "map_relog_y",
    "map_music",
    "direction",
    "arena_map",
    "arena_time",
    "arena_fighters",
    "arena_places",
    "stats.str",
    "stats.intl",
    "stats.wis",
    "stats.agi",
    "stats.con",
    "stats.cha",
];

impl Role {
    /// Parses a role string, returning `None` for an unknown role.
    pub fn parse(source: &str) -> Option<Self> {
        match source {
            "name" => Some(Self::Name),
            "graphic" => Some(Self::Graphic(None)),
            "ref" => Some(Self::Ref),
            "npc_type" => Some(Self::NpcType),
            "behavior_id" => Some(Self::BehaviorId),
            "item_type" => Some(Self::ItemType),
            "equip_slot" => Some(Self::EquipSlot),
            "doll_graphic" => Some(Self::DollGraphic),
            "coord_map" => Some(Self::CoordMap(None)),
            "coord_x" => Some(Self::CoordX(None)),
            "coord_y" => Some(Self::CoordY(None)),
            "owner" => Some(Self::Owner),
            "id" => Some(Self::Id),
            "drop_rate" => Some(Self::DropRate),
            "talk_rate" => Some(Self::TalkRate),
            "amount" => Some(Self::Amount),
            "stat_group" => Some(Self::StatGroup),
            "min_level" => Some(Self::MinLevel),
            "max_level" => Some(Self::MaxLevel),
            "trade_list" => Some(Self::TradeList),
            "buy_price" => Some(Self::BuyPrice),
            "sell_price" => Some(Self::SellPrice),
            "max_amount" => Some(Self::MaxAmount),
            "craft_list" => Some(Self::CraftList),
            "ingredient_list" => Some(Self::IngredientList),
            "price" => Some(Self::Price),
            "skill_list" => Some(Self::SkillList),
            "level_requirement" => Some(Self::LevelRequirement),
            "skill_requirements" => Some(Self::SkillRequirements),
            "min_amount" => Some(Self::MinAmount),
            "sleep_cost" => Some(Self::SleepCost),
            "alternate_spawn_level" => Some(Self::AlternateSpawnLevel),
            "question_list" => Some(Self::QuestionList),
            "question" => Some(Self::Question),
            "answer" => Some(Self::Answer),
            "talk_messages" => Some(Self::TalkMessages),
            "talk_message" => Some(Self::TalkMessage),
            "map_width" => Some(Self::MapWidth),
            "map_height" => Some(Self::MapHeight),
            "map_relog_x" => Some(Self::MapRelogX),
            "map_relog_y" => Some(Self::MapRelogY),
            "map_music" => Some(Self::MapMusic),
            "direction" => Some(Self::Direction),
            "arena_map" => Some(Self::ArenaMap),
            "arena_time" => Some(Self::ArenaTime),
            "arena_fighters" => Some(Self::ArenaFighters),
            "arena_places" => Some(Self::ArenaPlaces),
            _ => {
                if let Some(file) = source.strip_prefix("graphic:") {
                    if !file.is_empty() {
                        return Some(Self::Graphic(Some(file.to_owned())));
                    }
                    return None;
                }
                if let Some(stat) = source.strip_prefix("stats.") {
                    return Stat::parse(stat).map(Self::Stat);
                }
                if let Some(group) = source.strip_prefix("coord_map:") {
                    return (!group.is_empty()).then(|| Self::CoordMap(Some(group.to_owned())));
                }
                if let Some(group) = source.strip_prefix("coord_x:") {
                    return (!group.is_empty()).then(|| Self::CoordX(Some(group.to_owned())));
                }
                if let Some(group) = source.strip_prefix("coord_y:") {
                    return (!group.is_empty()).then(|| Self::CoordY(Some(group.to_owned())));
                }
                None
            }
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name => f.write_str("name"),
            Self::Graphic(None) => f.write_str("graphic"),
            Self::Graphic(Some(file)) => write!(f, "graphic:{file}"),
            Self::Ref => f.write_str("ref"),
            Self::NpcType => f.write_str("npc_type"),
            Self::BehaviorId => f.write_str("behavior_id"),
            Self::ItemType => f.write_str("item_type"),
            Self::EquipSlot => f.write_str("equip_slot"),
            Self::DollGraphic => f.write_str("doll_graphic"),
            Self::CoordMap(None) => f.write_str("coord_map"),
            Self::CoordMap(Some(group)) => write!(f, "coord_map:{group}"),
            Self::CoordX(None) => f.write_str("coord_x"),
            Self::CoordX(Some(group)) => write!(f, "coord_x:{group}"),
            Self::CoordY(None) => f.write_str("coord_y"),
            Self::CoordY(Some(group)) => write!(f, "coord_y:{group}"),
            Self::Owner => f.write_str("owner"),
            Self::Id => f.write_str("id"),
            Self::DropRate => f.write_str("drop_rate"),
            Self::TalkRate => f.write_str("talk_rate"),
            Self::Amount => f.write_str("amount"),
            Self::StatGroup => f.write_str("stat_group"),
            Self::Stat(stat) => write!(f, "stats.{}", stat.as_str()),
            Self::MinLevel => f.write_str("min_level"),
            Self::MaxLevel => f.write_str("max_level"),
            Self::TradeList => f.write_str("trade_list"),
            Self::BuyPrice => f.write_str("buy_price"),
            Self::SellPrice => f.write_str("sell_price"),
            Self::MaxAmount => f.write_str("max_amount"),
            Self::CraftList => f.write_str("craft_list"),
            Self::IngredientList => f.write_str("ingredient_list"),
            Self::Price => f.write_str("price"),
            Self::SkillList => f.write_str("skill_list"),
            Self::LevelRequirement => f.write_str("level_requirement"),
            Self::SkillRequirements => f.write_str("skill_requirements"),
            Self::MinAmount => f.write_str("min_amount"),
            Self::SleepCost => f.write_str("sleep_cost"),
            Self::AlternateSpawnLevel => f.write_str("alternate_spawn_level"),
            Self::QuestionList => f.write_str("question_list"),
            Self::Question => f.write_str("question"),
            Self::Answer => f.write_str("answer"),
            Self::TalkMessages => f.write_str("talk_messages"),
            Self::TalkMessage => f.write_str("talk_message"),
            Self::MapWidth => f.write_str("map_width"),
            Self::MapHeight => f.write_str("map_height"),
            Self::MapRelogX => f.write_str("map_relog_x"),
            Self::MapRelogY => f.write_str("map_relog_y"),
            Self::MapMusic => f.write_str("map_music"),
            Self::Direction => f.write_str("direction"),
            Self::ArenaMap => f.write_str("arena_map"),
            Self::ArenaTime => f.write_str("arena_time"),
            Self::ArenaFighters => f.write_str("arena_fighters"),
            Self::ArenaPlaces => f.write_str("arena_places"),
        }
    }
}

/// One value accepted by a [`Condition`]: an enum label or an integer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConditionValue {
    /// An enum label (or string value).
    Label(String),
    /// An integer value for an int field.
    Int(i64),
}

impl fmt::Display for ConditionValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Label(label) => f.write_str(label),
            Self::Int(number) => write!(f, "{number}"),
        }
    }
}

/// A condition on another field's value: the field must exist in the same
/// scope (or the owning schema for attached tables) and be an enum or int.
///
/// Used by field and group `applies` and by field case `when` conditions.
/// A condition tests either an explicit list of `values` or a named enum
/// `flag` (`{ field = "type", flag = "combat" }`). For a flag condition,
/// [`Condition::values`] is resolved to the flag's member labels while parsing
/// so matching needs no schema; [`Condition::flag`] keeps the flag name for
/// canonical writing and diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    /// Field whose value is tested (for example `type`).
    pub field: String,
    /// Values for which the condition holds: enum labels or integers.
    /// For a flag condition this is the flag's resolved member labels.
    pub values: Vec<ConditionValue>,
    /// Enum flag tested on `field`'s enum, when written as `flag = "..."`.
    pub flag: Option<String>,
}

impl Condition {
    /// Whether `record` matches this condition using `schema` (the target
    /// table's schema). Used by lookup filters, where the condition's field
    /// lives in another schema. Flag conditions test the field's enum flag;
    /// value conditions behave like [`Self::matches`].
    pub fn matches_in_schema(&self, schema: &Schema, record: &Record) -> bool {
        let Some(value) = record.get(&self.field) else {
            return false;
        };
        let Some(flag) = &self.flag else {
            return self.matches(value);
        };
        let Some(field) = schema.fields.iter().find(|field| field.name == self.field) else {
            return false;
        };
        let FieldType::Enum { name } = &field.ty else {
            return false;
        };
        let Some(definition) = schema.enum_def(name) else {
            return false;
        };
        let variant = match value {
            Value::Enum(label) => label.clone(),
            Value::Int(number) => match definition.variant(*number) {
                Some(variant) => variant.to_owned(),
                None => return false,
            },
            _ => return false,
        };
        definition.has_flag(&variant, flag)
    }

    /// Whether `record_value` matches any of this condition's accepted values.
    ///
    /// Enum labels match [`Value::Enum`] (or strings); integers match
    /// [`Value::Int`].
    pub fn matches(&self, record_value: &Value) -> bool {
        self.values
            .iter()
            .any(|candidate| match (candidate, record_value) {
                (ConditionValue::Label(label), Value::Enum(variant)) => label == variant,
                (ConditionValue::Label(label), Value::Str(text)) => label == text,
                (ConditionValue::Int(number), Value::Int(value)) => number == value,
                _ => false,
            })
    }
}

/// A schema-driven choice list drawn from another table's records.
///
/// `table` names the source table; `value_field` optionally names the record
/// field whose stored value is written to this field (for key items the key
/// number is the item's `spec1`, not its id). `filter` restricts the records
/// by a condition on the target table's fields, e.g. `type` has the enum flag
/// `key`. Used by map key/door fields and other filtered pickers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldLookup {
    pub table: String,
    pub value_field: Option<String>,
    pub filter: Option<Condition>,
}

/// A conditional override of a field's editor presentation.
///
/// The first case whose `when` condition matches the record replaces any
/// presentation value it sets. Cases never change the stored value or its
/// encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldCase {
    pub when: Condition,
    pub label: Option<String>,
    pub help: Option<String>,
    pub unit: Option<String>,
    /// Picker table override (`ref = "<table>"` or a polymorphic ref).
    pub reference: Option<FieldRef>,
    /// Widget override, for example `"choice"`.
    pub widget: Option<String>,
    /// Choice labels override; empty means inherit the field's labels.
    pub labels: Vec<String>,
    /// Filtered lookup override (`lookup = { ... }`).
    pub lookup: Option<FieldLookup>,
    /// Role override; `None` inherits the field's base roles.
    pub roles: Option<Vec<Role>>,
    /// Optional lower bound override for validation and presentation of an
    /// `int` field. Never changes the encoding; must lie inside the encoding
    /// capacity (checked by [`Schema::parse`]).
    pub min: Option<i64>,
    /// Optional upper bound override for validation and presentation of an
    /// `int` field. Never changes the encoding; must lie inside the encoding
    /// capacity (checked by [`Schema::parse`]).
    pub max: Option<i64>,
    /// Byte range of this case table in the source document, when parsed.
    pub span: Option<Range<usize>>,
}

/// A reference from a field to another table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldRef {
    /// Always points at one table.
    Table(String),
    /// The target table depends on the value of an enum field.
    Polymorphic {
        by: String,
        map: IndexMap<String, String>,
    },
}

/// Editor presentation hints for a field (DESIGN.md §4.8, §6.3).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditorHints {
    pub label: Option<String>,
    pub group: Option<String>,
    /// Editor tab caption. The special value `"Header"` pins the field in the
    /// record header strip beside the preview; on a list field it names the
    /// list's own tab. When absent, `group` (or `General`) chooses the tab.
    pub tab: Option<String>,
    pub help: Option<String>,
    pub order: Option<i64>,
    pub unit: Option<String>,
    /// Optional editor widget override. `"checkbox"` draws an int field as a
    /// checkbox: any non-zero value is checked, and toggling writes 1 or 0.
    /// `"choice"` draws an int field as a drop-down over [`Self::labels`].
    pub widget: Option<String>,
    /// Labels for an int field with `widget = "choice"`; label index equals value.
    pub labels: Vec<String>,
    /// Optional table/value lookup for a filtered choice list.
    pub lookup: Option<FieldLookup>,
    /// Optional shorter caption for a table column (falls back to `label`).
    pub short_label: Option<String>,
    /// Struct fields shown as the table columns of a `widget = "master_detail"`
    /// list, in order. Empty means every visible struct field.
    pub columns: Vec<String>,
    /// Optional condition on another field of the record. When it does not
    /// match, the field is disabled in the editor and its value is kept.
    pub applies: Option<Condition>,
    /// Show this field in generated record tooltips (M4.9).
    pub tooltip: bool,
    /// Conditional presentation overrides; the first matching case wins.
    pub cases: Vec<FieldCase>,
}

/// The resolved presentation of a field for one record, after applying any
/// matching case on top of the field's base hints and reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldPresentation {
    pub label: Option<String>,
    pub help: Option<String>,
    pub unit: Option<String>,
    pub reference: Option<FieldRef>,
    pub widget: Option<String>,
    pub labels: Vec<String>,
    /// Table/attribute choice lookup (filtered record values) when set.
    pub lookup: Option<FieldLookup>,
    /// Roles in effect for the record (case roles override base roles).
    pub roles: Vec<Role>,
    /// Resolved inclusive lower integer bound for this record, if the field is
    /// an `int` field (a matching case's `min` overrides the field's).
    pub min: Option<i64>,
    /// Resolved inclusive upper integer bound for this record, if the field is
    /// an `int` field (a matching case's `max` overrides the field's).
    pub max: Option<i64>,
}

impl FieldPresentation {
    /// The resolved inclusive integer bounds, when the field is an `int`.
    pub fn int_bounds(&self) -> Option<(i64, i64)> {
        self.min.zip(self.max)
    }
}

/// Section-level hints for one `group` name, from `[groups.<Name>]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GroupHints {
    /// Inline explanation shown with the section.
    pub help: Option<String>,
    /// Optional condition limiting the whole section to some records.
    pub applies: Option<Condition>,
    /// Title of the detail form for a `widget = "master_detail"` list in this
    /// group; falls back to the list field's `label`.
    pub detail_label: Option<String>,
    /// Inline help above the detail form of a `widget = "master_detail"` list in
    /// this group; falls back to the list field's `help`.
    pub detail_help: Option<String>,
}

impl GroupHints {
    /// Whether this section is used by the given record.
    pub fn applies_to(&self, record: &Record) -> bool {
        match &self.applies {
            None => true,
            Some(condition) => record
                .get(&condition.field)
                .is_some_and(|value| condition.matches(value)),
        }
    }
}

/// A default value for a field, already checked against the field's type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefaultValue {
    Int(i64),
    String(String),
    Enum(String),
    Bool(bool),
    List(Vec<DefaultValue>),
    Struct(IndexMap<String, DefaultValue>),
}

/// One binary layout of a schema's records (for example `vanilla` or `deep`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Whether the layout encodes repeated records or a single document.
    pub kind: LayoutKind,
    /// Optional project-relative file path (`"pub/dpt001.epf"`).
    pub file: Option<String>,
    /// Optional split size: a new numbered part starts after this many records.
    pub split: Option<u32>,
    /// Optional builds that contain this file
    /// (`server`, `client`, `eoserv`, `deep`). `None` keeps the built-in
    /// defaults for built-in tables.
    pub builds: Option<Vec<BuildKind>>,
    /// Whether export appends a trailing record named `eof` as an export
    /// artifact. Built-in split Vanilla tables always have one; custom tables
    /// default to no unless their schema sets `eof = true`.
    pub eof: bool,
    pub header: Header,
    /// Ordered encoding items for the body of one record/document.
    pub items: Vec<LayoutItem>,
    /// Named encodings declared by this layout (`[layouts.<fmt>.encodings.<name>]`).
    pub encodings: IndexMap<String, NamedEncoding>,
    /// Source byte ranges of `file`/`split`/`builds`, kept for diagnostics.
    pub file_span: Option<Range<usize>>,
    pub split_span: Option<Range<usize>>,
    pub builds_span: Option<Range<usize>>,
}

/// One export build that can contain a table's file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BuildKind {
    Server,
    Client,
    Eoserv,
    Deep,
    Reoserv,
}

impl BuildKind {
    pub const ALL: [Self; 5] = [
        Self::Server,
        Self::Client,
        Self::Eoserv,
        Self::Deep,
        Self::Reoserv,
    ];

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "server" => Some(Self::Server),
            "client" => Some(Self::Client),
            "eoserv" => Some(Self::Eoserv),
            "deep" => Some(Self::Deep),
            "reoserv" => Some(Self::Reoserv),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Client => "client",
            Self::Eoserv => "eoserv",
            Self::Deep => "deep",
            Self::Reoserv => "reoserv",
        }
    }
}

/// Whether a layout describes repeated records or one map document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutKind {
    /// Repeated records until the header record count or EOF (pubs).
    #[default]
    Records,
    /// One document record with no record repetition (EMF maps).
    Single,
}

/// A named encoding declared by a layout and referenced by `encoding = "<name>"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedEncoding {
    pub encoding: Encoding,
}

/// File header before the records.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Header {
    /// Literal magic bytes (for pub files, three ASCII letters such as `ESF`).
    pub magic: Option<String>,
    /// Ordered header fields (checksums, record count, version).
    pub items: Vec<HeaderItem>,
    /// Ordered document-header fields bound to schema fields (map layouts).
    pub fields: Vec<LayoutItem>,
}

/// A single item in the file header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderItem {
    /// Optional name for diagnostics and carried metadata.
    pub name: Option<String>,
    pub role: HeaderRole,
    pub encoding: ScalarEncoding,
}

/// The meaning of a header item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderRole {
    /// Part of the file's checksum/signature value (DESIGN.md §4.6).
    Checksum,
    /// Number of records in the file. If absent, records run to end of file.
    RecordCount,
    /// File format version byte.
    Version,
}

/// Scalar encodings usable in headers and layout items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalarEncoding {
    /// EO-encoded 1-byte number, 0..=252.
    Char,
    /// EO-encoded 2-byte number, 0..=64008.
    Short,
    /// EO-encoded 3-byte number, 0..=16194276.
    Three,
    /// EO-encoded 4-byte number, 0..=4097152080.
    Int,
    /// Raw unencoded byte, 0..=255.
    Byte,
}

impl ScalarEncoding {
    pub fn parse(source: &str) -> Option<Self> {
        match source {
            "char" => Some(Self::Char),
            "short" => Some(Self::Short),
            "three" => Some(Self::Three),
            "int" => Some(Self::Int),
            "byte" => Some(Self::Byte),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Char => "char",
            Self::Short => "short",
            Self::Three => "three",
            Self::Int => "int",
            Self::Byte => "byte",
        }
    }

    pub fn max_value(self) -> i64 {
        match self {
            Self::Char => EO_CHAR_MAX,
            Self::Short => EO_SHORT_MAX,
            Self::Three => EO_THREE_MAX,
            Self::Int => EO_INT_MAX,
            Self::Byte => BYTE_MAX,
        }
    }
}

/// Length-prefix encoding for variable-length strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LengthPrefix {
    /// EO char length prefix, at most 252 bytes.
    Char,
    /// EO short length prefix, at most 64008 bytes.
    Short,
}

impl LengthPrefix {
    pub fn parse(source: &str) -> Option<Self> {
        match source {
            "char" => Some(Self::Char),
            "short" => Some(Self::Short),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Char => "char",
            Self::Short => "short",
        }
    }

    pub fn max_length(self) -> i64 {
        match self {
            Self::Char => EO_CHAR_MAX,
            Self::Short => EO_SHORT_MAX,
        }
    }
}

/// One encoding item in a record layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutItem {
    /// Bound field name. Always `Some` except for layout-only length items and
    /// the single element item of an array, where the field is implied by the
    /// array field.
    pub field: Option<String>,
    pub encoding: Encoding,
    /// Byte range of this item's TOML table in the source document.
    pub span: Option<Range<usize>>,
}

impl LayoutItem {
    pub fn field_name(&self) -> Option<&str> {
        self.field.as_deref()
    }
}

/// The binary encoding of a layout item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Encoding {
    Char,
    Short,
    Three,
    Int,
    Byte,
    /// A scalar integer carried in a different scale from the canonical field.
    ///
    /// The canonical value `v` is encoded as
    /// `round(v * numerator / denominator)` and decoded back as
    /// `floor(stored * denominator / numerator)`. Used by Deep
    /// `serv_drops.epf`, where the rate is stored in 1/10000 units while the
    /// canonical model uses 1/64000 (reoserv `load_drop_file.rs`).
    Scaled {
        encoding: ScalarEncoding,
        numerator: i64,
        denominator: i64,
    },
    /// Layout-only integer length/count item. Not bound to a record field.
    Length {
        name: String,
        encoding: ScalarEncoding,
    },
    String {
        length: StringLength,
    },
    FixedString {
        length: u32,
        pad: u8,
    },
    Array {
        count: ArrayCount,
        items: Vec<LayoutItem>,
    },
    Struct {
        items: Vec<LayoutItem>,
    },
    /// Text encoded through a named file transform (EMF map name and sign
    /// text: reverse + mirrored Windows-1252 bytes).
    Text {
        length: TextLength,
        transform: TextTransform,
    },
    /// A reference to a named encoding declared by the layout. The resolved
    /// encoding is kept alongside the name for validation and codec use.
    Named {
        name: String,
        encoding: Box<Encoding>,
    },
}

/// How an [`Encoding::Text`] field carries its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextLength {
    /// Fixed-width field padded with `pad` before the transform.
    Fixed { length: u32, pad: u8 },
    /// Length prefix immediately before the bytes; the stored length is the
    /// byte count plus `offset` (EMF signs store byte count + 1).
    Prefix { prefix: LengthPrefix, offset: i32 },
}

/// A named text transform used by [`Encoding::Text`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextTransform {
    /// EMF `DeobfuscateString`: reverse and mirror bytes 34..=125 by position
    /// and parity.
    EmfMapString,
}

impl TextTransform {
    pub fn parse(source: &str) -> Option<Self> {
        match source {
            "emf" => Some(Self::EmfMapString),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::EmfMapString => "emf",
        }
    }
}

/// How a variable-length string's byte length is carried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StringLength {
    /// Length prefix immediately before the string bytes.
    Prefix(LengthPrefix),
    /// Reference to an earlier layout-local `length` item in the same scope.
    Length(String),
}

impl Encoding {
    /// Human-readable encoding name used in validation errors.
    pub fn name(&self) -> String {
        match self {
            Self::Char => "char".to_owned(),
            Self::Short => "short".to_owned(),
            Self::Three => "three".to_owned(),
            Self::Int => "int".to_owned(),
            Self::Byte => "byte".to_owned(),
            Self::Scaled {
                encoding,
                numerator,
                denominator,
            } => format!("{} scaled {numerator}/{denominator}", encoding.name()),
            Self::Length { name, encoding } => format!("length `{name}` ({})", encoding.name()),
            Self::String { length } => match length {
                StringLength::Prefix(prefix) => format!("string({})", prefix.name()),
                StringLength::Length(name) => format!("string(length `{name}`)"),
            },
            Self::FixedString { length, .. } => format!("fixed_string({length})"),
            Self::Array { .. } => "array".to_owned(),
            Self::Struct { .. } => "struct".to_owned(),
            Self::Text { length, transform } => match length {
                TextLength::Fixed { length, .. } => {
                    format!("text(fixed {length}, {})", transform.name())
                }
                TextLength::Prefix { prefix, offset } => {
                    format!(
                        "text({}, offset {offset}, {})",
                        prefix.name(),
                        transform.name()
                    )
                }
            },
            Self::Named { name, .. } => format!("named `{name}`"),
        }
    }
}

/// How many elements an array layout item contains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArrayCount {
    /// Fixed element count.
    Fixed(u32),
    /// Fixed element count whose canonical list may be shorter; the decoder
    /// still reads all `count` elements, and the encoder pads a shorter list
    /// with default element values. Declared with `pad_missing = true`.
    FixedPadded(u32),
    /// Count read from an earlier layout-local `length` item in the same scope.
    Length(String),
}

fn encoding_int_capacity(encoding: &Encoding) -> Option<(i64, i64)> {
    match encoding {
        Encoding::Char => Some((0, ScalarEncoding::Char.max_value())),
        Encoding::Short => Some((0, ScalarEncoding::Short.max_value())),
        Encoding::Three => Some((0, ScalarEncoding::Three.max_value())),
        Encoding::Int => Some((0, ScalarEncoding::Int.max_value())),
        Encoding::Byte => Some((0, ScalarEncoding::Byte.max_value())),
        Encoding::Scaled {
            encoding,
            numerator,
            denominator,
        } => {
            let max = (i128::from(encoding.max_value()) * i128::from(*denominator)
                / i128::from(*numerator))
            .try_into()
            .ok()?;
            Some((0, max))
        }
        _ => None,
    }
}

fn collect_int_capacity(
    items: &[LayoutItem],
    fields: &[Field],
    segments: &[&str],
    out: &mut Vec<(i64, i64)>,
) {
    let Some(first) = segments.first().copied() else {
        return;
    };
    for item in items {
        let Some(field_name) = item.field.as_deref() else {
            continue;
        };
        if field_name != first {
            continue;
        }
        let Some(field) = fields.iter().find(|field| field.name == field_name) else {
            continue;
        };
        if segments.len() == 1 {
            if let Some(capacity) = encoding_int_capacity(&item.encoding) {
                out.push(capacity);
            } else if matches!(field.ty, FieldType::List { .. })
                && let Encoding::Array {
                    items: elements, ..
                } = &item.encoding
                && let Some(element) = elements.first()
                && let Some(capacity) = encoding_int_capacity(&element.encoding)
            {
                out.push(capacity);
            }
            continue;
        }
        let rest = &segments[1..];
        match (&field.ty, &item.encoding) {
            (FieldType::Struct(subfields), Encoding::Struct { items: nested }) => {
                collect_int_capacity(nested, subfields, rest, out);
            }
            (FieldType::List { item: element, .. }, Encoding::Array { items: nested, .. }) => {
                let FieldType::Struct(subfields) = element.as_ref() else {
                    continue;
                };
                if nested.len() == 1
                    && nested[0].field.is_none()
                    && let Encoding::Struct { items: inner } = &nested[0].encoding
                {
                    collect_int_capacity(inner, subfields, rest, out);
                } else {
                    collect_int_capacity(nested, subfields, rest, out);
                }
            }
            _ => {}
        }
    }
}

pub fn map_document_fields(header_fields: &[Field], map: Option<&MapSchema>) -> Vec<Field> {
    let mut fields = header_fields.to_vec();
    let Some(map) = map else {
        return fields;
    };
    for grid in &map.grid_layers {
        let value_field = make_synthetic_field(
            &grid.field,
            FieldType::Enum {
                name: grid.enum_name.clone(),
            },
        );
        let tile_fields = vec![
            make_synthetic_field(
                "x",
                FieldType::Int {
                    min: 0,
                    max: EO_CHAR_MAX,
                },
            ),
            value_field,
        ];
        let row_fields = vec![
            make_synthetic_field(
                "y",
                FieldType::Int {
                    min: 0,
                    max: EO_CHAR_MAX,
                },
            ),
            make_synthetic_field(
                "tiles",
                FieldType::List {
                    item: Box::new(FieldType::Struct(tile_fields)),
                    min_items: 0,
                    max_items: EO_CHAR_MAX as u32,
                },
            ),
        ];
        fields.push(make_synthetic_field(
            &grid.key,
            FieldType::Struct(vec![make_synthetic_field(
                "rows",
                FieldType::List {
                    item: Box::new(FieldType::Struct(row_fields)),
                    min_items: 0,
                    max_items: EO_CHAR_MAX as u32,
                },
            )]),
        ));
    }
    for layer in &map.graphic_layers {
        let tile_fields = vec![
            make_synthetic_field(
                "x",
                FieldType::Int {
                    min: 0,
                    max: EO_CHAR_MAX,
                },
            ),
            make_synthetic_field(
                "graphic",
                FieldType::Int {
                    min: 0,
                    max: EO_SHORT_MAX,
                },
            ),
        ];
        let row_fields = vec![
            make_synthetic_field(
                "y",
                FieldType::Int {
                    min: 0,
                    max: EO_CHAR_MAX,
                },
            ),
            make_synthetic_field(
                "tiles",
                FieldType::List {
                    item: Box::new(FieldType::Struct(tile_fields)),
                    min_items: 0,
                    max_items: EO_CHAR_MAX as u32,
                },
            ),
        ];
        fields.push(make_synthetic_field(
            &layer.key,
            FieldType::Struct(vec![make_synthetic_field(
                "rows",
                FieldType::List {
                    item: Box::new(FieldType::Struct(row_fields)),
                    min_items: 0,
                    max_items: EO_CHAR_MAX as u32,
                },
            )]),
        ));
    }
    for layer in &map.entity_layers {
        if layer.row_grouped {
            let y_name = layer
                .fields
                .iter()
                .find(|field| {
                    field
                        .roles
                        .iter()
                        .any(|role| matches!(role, Role::CoordY(_)))
                })
                .map(|field| field.name.clone())
                .unwrap_or_else(|| "y".to_owned());
            let y_ty = layer
                .fields
                .iter()
                .find(|field| field.name == y_name)
                .map(|field| field.ty.clone())
                .unwrap_or(FieldType::Int {
                    min: 0,
                    max: EO_CHAR_MAX,
                });
            let tile_fields: Vec<Field> = layer
                .fields
                .iter()
                .filter(|field| field.name != y_name)
                .cloned()
                .collect();
            let row_fields = vec![
                make_synthetic_field(&y_name, y_ty),
                make_synthetic_field(
                    "tiles",
                    FieldType::List {
                        item: Box::new(FieldType::Struct(tile_fields)),
                        min_items: 0,
                        max_items: EO_CHAR_MAX as u32,
                    },
                ),
            ];
            fields.push(make_synthetic_field(
                &layer.key,
                FieldType::Struct(vec![make_synthetic_field(
                    "rows",
                    FieldType::List {
                        item: Box::new(FieldType::Struct(row_fields)),
                        min_items: 0,
                        max_items: EO_CHAR_MAX as u32,
                    },
                )]),
            ));
        } else {
            fields.push(make_synthetic_field(
                &layer.key,
                FieldType::List {
                    item: Box::new(FieldType::Struct(layer.fields.clone())),
                    min_items: 0,
                    max_items: EO_CHAR_MAX as u32,
                },
            ));
        }
    }
    fields
}

fn make_synthetic_field(name: &str, ty: FieldType) -> Field {
    Field {
        name: name.to_owned(),
        ty,
        reserved: false,
        roles: Vec::new(),
        reference: None,
        element_reference: None,
        hints: EditorHints::default(),
        default: None,
        span: None,
    }
}
