//! Client Drawing export formats and readers.
//!
//! Every format is rendered from [`eostudio_core::client_tables::ClientTables::walk_entries`],
//! so all formats carry the same values in the same stable order.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use eostudio_core::client_tables::{
    ClientCategory, ClientGroup, ClientTables, FieldValue, WalkEntry,
};
use thiserror::Error;

/// Version written in every export format.
pub const CLIENT_DRAWING_EXPORT_VERSION: u32 = 1;

/// Export file formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClientDrawingFormat {
    Json,
    Ini,
    Toml,
    CHeader,
    Rust,
}

impl ClientDrawingFormat {
    pub const ALL: [Self; 5] = [Self::Json, Self::Ini, Self::Toml, Self::CHeader, Self::Rust];

    pub const fn from_index(index: usize) -> Self {
        match index {
            0 => Self::Json,
            1 => Self::Ini,
            2 => Self::Toml,
            3 => Self::CHeader,
            _ => Self::Rust,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Ini => "INI",
            Self::Toml => "TOML",
            Self::CHeader => "C Header",
            Self::Rust => "Rust Module",
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Ini => "ini",
            Self::Toml => "toml",
            Self::CHeader => "h",
            Self::Rust => "rs",
        }
    }

    pub fn file_name(self) -> String {
        format!("client_drawing.{}", self.extension())
    }

    /// Parses a CLI format name. Accepts common aliases such as `c`, `h`,
    /// `c-header`, `rust` and `rs`.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "json" => Some(Self::Json),
            "ini" => Some(Self::Ini),
            "toml" => Some(Self::Toml),
            "c" | "h" | "header" | "c-header" | "c_header" | "c89" => Some(Self::CHeader),
            "rs" | "rust" => Some(Self::Rust),
            _ => None,
        }
    }
}

/// Which values an export includes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientDrawingExportOptions {
    pub categories: BTreeSet<ClientCategory>,
    pub changed_only: bool,
}

impl Default for ClientDrawingExportOptions {
    fn default() -> Self {
        Self::all()
    }
}

impl ClientDrawingExportOptions {
    pub fn all() -> Self {
        Self {
            categories: ClientCategory::ALL.into_iter().collect(),
            changed_only: false,
        }
    }

    pub fn with_changed_only(mut self, changed_only: bool) -> Self {
        self.changed_only = changed_only;
        self
    }

    pub fn with_category(mut self, category: ClientCategory) -> Self {
        self.categories.insert(category);
        self
    }

    pub fn without_category(mut self, category: ClientCategory) -> Self {
        self.categories.remove(&category);
        self
    }
}

/// One rendered export plus the counts shown in the UI and CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedClientDrawing {
    pub format: ClientDrawingFormat,
    pub file_name: String,
    pub contents: String,
    pub entries: usize,
    pub fields: usize,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ClientDrawingExportError {
    #[error("invalid client drawing JSON: {0}")]
    Json(String),
    #[error("invalid client drawing INI: {0}")]
    Ini(String),
    #[error("invalid client drawing TOML: {0}")]
    Toml(String),
    #[error("invalid client drawing export: {0}")]
    Invalid(String),
    #[error("format {} has no reader", .0.label())]
    NoReader(ClientDrawingFormat),
}

/// Parses a category key or label (for example `npcs`, `Hats and Shields`).
pub fn parse_category(text: &str) -> Option<ClientCategory> {
    let lower = text.trim().to_ascii_lowercase();
    ClientCategory::ALL
        .into_iter()
        .find(|category| category.key() == lower || category.label().to_ascii_lowercase() == lower)
}

fn selected_entries(
    tables: &ClientTables,
    options: &ClientDrawingExportOptions,
    changed_fields_only: bool,
) -> Vec<WalkEntry> {
    let mut out = Vec::new();
    for mut entry in tables.walk_entries() {
        if !options.categories.contains(&entry.category) {
            continue;
        }
        if options.changed_only {
            let changed: Vec<_> = entry
                .fields
                .iter()
                .filter(|field| tables.field_changed(entry.group, &entry.key, &field.key))
                .cloned()
                .collect();
            if changed.is_empty() {
                continue;
            }
            if changed_fields_only {
                entry.fields = changed;
            }
        }
        out.push(entry);
    }
    out
}

/// Renders one export format from `tables`.
pub fn render_client_drawing(
    tables: &ClientTables,
    format: ClientDrawingFormat,
    options: &ClientDrawingExportOptions,
) -> Result<RenderedClientDrawing, ClientDrawingExportError> {
    if options.categories.is_empty() {
        return Err(ClientDrawingExportError::Invalid(
            "no client drawing groups selected".to_owned(),
        ));
    }
    let entries = selected_entries(tables, options, true);
    let entries_count = entries.len();
    let fields_count: usize = entries.iter().map(|entry| entry.fields.len()).sum();
    let contents = match format {
        ClientDrawingFormat::Json => render_json(tables, options, &entries),
        ClientDrawingFormat::Ini => render_ini(tables, options, &entries),
        ClientDrawingFormat::Toml => render_toml(tables, options, &entries),
        ClientDrawingFormat::CHeader => {
            let entries = selected_entries(tables, options, false);
            render_c_header(tables, options, &entries)
        }
        ClientDrawingFormat::Rust => {
            let entries = selected_entries(tables, options, false);
            render_rust(tables, options, &entries)
        }
    };
    Ok(RenderedClientDrawing {
        format,
        file_name: format.file_name(),
        contents,
        entries: entries_count,
        fields: fields_count,
    })
}

/// Renders several formats through the same selected entries.
pub fn render_all_formats(
    tables: &ClientTables,
    options: &ClientDrawingExportOptions,
) -> Result<Vec<RenderedClientDrawing>, ClientDrawingExportError> {
    ClientDrawingFormat::ALL
        .into_iter()
        .map(|format| render_client_drawing(tables, format, options))
        .collect()
}

fn json_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04X}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out
}

fn json_string(text: &str) -> String {
    format!("\"{}\"", json_escape(text))
}

fn json_value(value: FieldValue) -> String {
    match value {
        FieldValue::Int(number) => number.to_string(),
        FieldValue::Bool(flag) => flag.to_string(),
    }
}

fn render_json(
    tables: &ClientTables,
    options: &ClientDrawingExportOptions,
    entries: &[WalkEntry],
) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    let _ = writeln!(
        out,
        "  \"format_version\": {CLIENT_DRAWING_EXPORT_VERSION},"
    );
    let _ = writeln!(out, "  \"preset\": {},", json_string(&tables.preset));
    let groups: Vec<ClientGroup> = ClientGroup::ALL
        .into_iter()
        .filter(|group| entries.iter().any(|entry| entry.group == *group))
        .collect();
    let _ = writeln!(
        out,
        "  \"changed_only\": {}{}",
        options.changed_only,
        if groups.is_empty() { "" } else { "," }
    );
    for (group_index, group) in groups.iter().enumerate() {
        let _ = writeln!(out, "  {}: [", json_string(group.key()));
        let rows: Vec<&WalkEntry> = entries
            .iter()
            .filter(|entry| entry.group == *group)
            .collect();
        for (row_index, entry) in rows.iter().enumerate() {
            let mut props = Vec::new();
            props.push(format!("\"key\": {}", json_string(&entry.key)));
            if let Some(id) = entry.id {
                props.push(format!("\"id\": {id}"));
            }
            for (tag, value) in &entry.tags {
                props.push(format!("\"{tag}\": {}", json_string(value)));
            }
            for field in &entry.fields {
                props.push(format!("\"{}\": {}", field.key, json_value(field.value)));
            }
            let comma = if row_index + 1 == rows.len() { "" } else { "," };
            let _ = writeln!(out, "    {{ {} }}{comma}", props.join(", "));
        }
        let comma = if group_index + 1 == groups.len() {
            ""
        } else {
            ","
        };
        let _ = writeln!(out, "  ]{comma}");
    }
    out.push_str("}\n");
    out
}

fn render_ini(
    tables: &ClientTables,
    options: &ClientDrawingExportOptions,
    entries: &[WalkEntry],
) -> String {
    let mut out = String::new();
    out.push_str("; EO Studio client drawing tables.\n");
    let _ = writeln!(out, "; Preset: {}", tables.preset);
    out.push_str("; Units: pixels; x grows right and y grows down as the player sees them.\n");
    out.push_str("; Directions: down=0, left=1, up=2, right=3.\n");
    out.push_str("; Graphic ids count from 1; character skin values count from 0.\n");
    let _ = writeln!(out, "format_version={CLIENT_DRAWING_EXPORT_VERSION}");
    let _ = writeln!(out, "preset={}", tables.preset);
    let _ = writeln!(out, "changed_only={}", options.changed_only);
    for entry in entries {
        let _ = writeln!(out);
        let _ = writeln!(out, "[{}.{}]", entry.group.key(), entry.key);
        if let Some(id) = entry.id {
            let _ = writeln!(out, "id={id}");
        }
        for (tag, value) in &entry.tags {
            let _ = writeln!(out, "{tag}={value}");
        }
        for field in &entry.fields {
            match field.value {
                FieldValue::Int(number) => {
                    let _ = writeln!(out, "{}={number}", field.key);
                }
                FieldValue::Bool(flag) => {
                    let _ = writeln!(out, "{}={flag}", field.key);
                }
            }
        }
    }
    out
}

fn toml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 || ch == '\u{7f}' => {
                let _ = write!(out, "\\u{:04X}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn render_toml(
    tables: &ClientTables,
    options: &ClientDrawingExportOptions,
    entries: &[WalkEntry],
) -> String {
    let mut out = String::new();
    out.push_str("# EO Studio client drawing tables.\n");
    let _ = writeln!(out, "# Preset: {}", tables.preset);
    out.push_str("# Units: pixels; x grows right and y grows down as the player sees them.\n");
    out.push_str("# Directions: down=0, left=1, up=2, right=3.\n");
    out.push_str("# Graphic ids count from 1; character skin values count from 0.\n");
    let _ = writeln!(out, "format_version = {CLIENT_DRAWING_EXPORT_VERSION}");
    let _ = writeln!(out, "preset = {}", toml_escape(&tables.preset));
    let _ = writeln!(out, "changed_only = {}", options.changed_only);
    for entry in entries {
        let _ = writeln!(out);
        let _ = writeln!(out, "[[{}]]", entry.group.key());
        let _ = writeln!(out, "key = {}", toml_escape(&entry.key));
        if let Some(id) = entry.id {
            let _ = writeln!(out, "id = {id}");
        }
        for (tag, value) in &entry.tags {
            let _ = writeln!(out, "{tag} = {}", toml_escape(value));
        }
        for field in &entry.fields {
            match field.value {
                FieldValue::Int(number) => {
                    let _ = writeln!(out, "{} = {number}", field.key);
                }
                FieldValue::Bool(flag) => {
                    let _ = writeln!(out, "{} = {flag}", field.key);
                }
            }
        }
    }
    out
}

fn c_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 || ch as u32 > 0x7e => {
                let _ = write!(out, "\\x{:02x}", ch as u32 & 0xff);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn rust_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 || ch == '\u{7f}' => {
                let _ = write!(out, "\\u{{{:x}}}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn is_bool_field(name: &str) -> bool {
    matches!(
        name,
        "idle_animation"
            | "see_through"
            | "behind"
            | "blend"
            | "front"
            | "flicker"
            | "ranged"
            | "instrument"
            | "on_back"
            | "extra_body_part"
    )
}

fn is_effect_offset_field(name: &str) -> bool {
    name.starts_with("character_") || name.starts_with("npc_")
}

fn group_struct_names(group: ClientGroup) -> (&'static str, &'static str, &'static str) {
    match group {
        ClientGroup::Npc => ("NpcDrawing", "EoNpcDrawing", "EO_NPC_DRAWING"),
        ClientGroup::Effect => ("EffectDrawing", "EoEffectDrawing", "EO_EFFECT_DRAWING"),
        ClientGroup::Weapon => ("WeaponDrawing", "EoWeaponDrawing", "EO_WEAPON_DRAWING"),
        ClientGroup::Hat => ("HatDrawing", "EoHatDrawing", "EO_HAT_DRAWING"),
        ClientGroup::Shield => ("ShieldDrawing", "EoShieldDrawing", "EO_SHIELD_DRAWING"),
        ClientGroup::Skin => ("SkinDrawing", "EoSkinDrawing", "EO_SKIN_DRAWING"),
        ClientGroup::Pose => ("PoseDrawing", "EoPoseDrawing", "EO_POSE_DRAWING"),
        ClientGroup::Screen => ("ScreenDrawing", "EoScreenDrawing", "EO_SCREEN_DRAWING"),
        ClientGroup::Place => ("PlaceDrawing", "EoPlaceDrawing", "EO_PLACE_DRAWING"),
        ClientGroup::Constant => (
            "ConstantDrawing",
            "EoConstantDrawing",
            "EO_CONSTANT_DRAWING",
        ),
        ClientGroup::Gold => ("GoldDrawing", "EoGoldDrawing", "EO_GOLD_DRAWING"),
    }
}

fn group_layout(
    tables: &ClientTables,
    group: ClientGroup,
) -> (Vec<String>, Vec<(String, bool)>, bool) {
    let all = tables.walk_entries();
    let Some(sample) = all.iter().find(|entry| entry.group == group) else {
        return (Vec::new(), Vec::new(), false);
    };
    let tags = sample
        .tags
        .iter()
        .map(|(tag, _)| (*tag).to_owned())
        .collect();
    let fields = sample
        .fields
        .iter()
        .filter(|field| group != ClientGroup::Effect || !is_effect_offset_field(&field.key))
        .map(|field| (field.key.clone(), is_bool_field(&field.key)))
        .collect();
    (tags, fields, sample.id.is_some())
}

fn c_struct(name: &str, id: bool, tags: &[String], fields: &[(String, bool)]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "typedef struct {name} {{");
    out.push_str("    const char *key;\n");
    if id {
        out.push_str("    int id;\n");
    }
    for tag in tags {
        let _ = writeln!(out, "    const char *{tag};");
    }
    for (field, bool_field) in fields {
        if *bool_field {
            let _ = writeln!(out, "    int {field}; /* bool */");
        } else {
            let _ = writeln!(out, "    int {field};");
        }
    }
    let _ = writeln!(out, "}} {name};");
    out
}

fn c_value(value: Option<FieldValue>) -> String {
    match value {
        Some(FieldValue::Int(number)) => number.to_string(),
        Some(FieldValue::Bool(flag)) => {
            if flag {
                "1".to_owned()
            } else {
                "0".to_owned()
            }
        }
        None => "0".to_owned(),
    }
}

fn c_string_value(text: Option<&str>) -> String {
    c_escape(text.unwrap_or(""))
}

fn c_row(entry: &WalkEntry, id: bool, tags: &[String], fields: &[(String, bool)]) -> String {
    let mut values = vec![c_escape(&entry.key)];
    if id {
        values.push(entry.id.unwrap_or(0).to_string());
    }
    for tag in tags {
        let value = entry
            .tags
            .iter()
            .find(|(key, _)| key == tag)
            .map(|(_, value)| value.as_str());
        values.push(c_string_value(value));
    }
    for (field, _) in fields {
        values.push(c_value(entry.field(field)));
    }
    format!("{{ {} }}", values.join(", "))
}

fn render_c_header(
    tables: &ClientTables,
    options: &ClientDrawingExportOptions,
    entries: &[WalkEntry],
) -> String {
    let mut out = String::new();
    out.push_str("#ifndef EO_STUDIO_CLIENT_DRAWING_H\n");
    out.push_str("#define EO_STUDIO_CLIENT_DRAWING_H\n");
    out.push_str("/* Generated by EO Studio from the project's client drawing values. */\n");
    let _ = writeln!(out, "/* EO Studio client drawing tables. */");
    let _ = writeln!(out, "/* Preset: {} */", tables.preset);
    out.push_str("/* Units: pixels; x grows right and y grows down as the player sees them. */\n");
    out.push_str("/* Directions: down=0, left=1, up=2, right=3. */\n");
    out.push_str("/* Graphic ids count from 1; character skin values count from 0. */\n");
    let _ = writeln!(
        out,
        "#define EO_STUDIO_CLIENT_DRAWING_FORMAT_VERSION {CLIENT_DRAWING_EXPORT_VERSION}"
    );
    let _ = writeln!(
        out,
        "#define EO_STUDIO_CLIENT_DRAWING_PRESET {}",
        c_escape(&tables.preset)
    );
    let _ = writeln!(
        out,
        "#define EO_STUDIO_CLIENT_DRAWING_CHANGED_ONLY {}",
        if options.changed_only { 1 } else { 0 }
    );
    for group in ClientGroup::ALL {
        let (_, c_name, _) = group_struct_names(group);
        let (tags, fields, has_id) = group_layout(tables, group);
        if group == ClientGroup::Effect {
            out.push('\n');
            let _ = write!(out, "{}", c_struct(c_name, has_id, &tags, &fields));
            out.push_str(
                "typedef struct EoEffectFrameDrawing {\n\
                 \x20   int effect_id;\n\
                 \x20   int frame;\n\
                 \x20   int character_x;\n\
                 \x20   int character_y;\n\
                 \x20   int npc_x;\n\
                 \x20   int npc_y;\n\
                 } EoEffectFrameDrawing;\n",
            );
        } else {
            out.push('\n');
            let _ = write!(out, "{}", c_struct(c_name, has_id, &tags, &fields));
        }
    }
    for group in ClientGroup::ALL {
        let rows: Vec<&WalkEntry> = entries
            .iter()
            .filter(|entry| entry.group == group)
            .collect();
        if rows.is_empty() {
            continue;
        }
        let (_, c_name, const_name) = group_struct_names(group);
        let (tags, fields, has_id) = group_layout(tables, group);
        out.push('\n');
        let _ = writeln!(out, "static const {c_name} {const_name}[] = {{");
        for (index, entry) in rows.iter().enumerate() {
            let comma = if index + 1 == rows.len() { "" } else { "," };
            let _ = writeln!(out, "    {}{comma}", c_row(entry, has_id, &tags, &fields));
        }
        out.push_str("};\n");
        let _ = writeln!(out, "#define {const_name}_COUNT {}", rows.len());
        if group == ClientGroup::Effect {
            let ids: BTreeSet<u16> = rows
                .iter()
                .filter_map(|entry| entry.key.parse::<u16>().ok())
                .collect();
            let mut frames = Vec::new();
            for effect in &tables.effects {
                if !ids.contains(&effect.id) {
                    continue;
                }
                for frame in 0..effect.frames as usize {
                    let character = effect
                        .character_offsets
                        .get(frame)
                        .copied()
                        .unwrap_or_default();
                    let npc = effect.npc_offsets.get(frame).copied().unwrap_or_default();
                    frames.push((effect.id, frame, character.x, character.y, npc.x, npc.y));
                }
            }
            if !frames.is_empty() {
                out.push('\n');
                out.push_str("static const EoEffectFrameDrawing EO_EFFECT_FRAME_DRAWING[] = {\n");
                for (index, (effect_id, frame, cx, cy, nx, ny)) in frames.iter().enumerate() {
                    let comma = if index + 1 == frames.len() { "" } else { "," };
                    let _ = writeln!(
                        out,
                        "    {{ {effect_id}, {frame}, {cx}, {cy}, {nx}, {ny} }}{comma}"
                    );
                }
                out.push_str("};\n");
                let _ = writeln!(
                    out,
                    "#define EO_EFFECT_FRAME_DRAWING_COUNT {}",
                    frames.len()
                );
            }
        }
    }
    out.push_str("\n#endif\n");
    out
}

fn rust_struct(name: &str, id: bool, tags: &[String], fields: &[(String, bool)]) -> String {
    let mut out = String::new();
    out.push_str("#[derive(Debug, Clone, Copy)]\n");
    let _ = writeln!(out, "pub struct {name} {{");
    out.push_str("    pub key: &'static str,\n");
    if id {
        out.push_str("    pub id: i32,\n");
    }
    for tag in tags {
        let _ = writeln!(out, "    pub {tag}: &'static str,");
    }
    for (field, bool_field) in fields {
        let ty = if *bool_field { "bool" } else { "i32" };
        let _ = writeln!(out, "    pub {field}: {ty},");
    }
    out.push_str("}\n");
    out
}

fn rust_value(value: Option<FieldValue>) -> String {
    match value {
        Some(FieldValue::Int(number)) => number.to_string(),
        Some(FieldValue::Bool(flag)) => flag.to_string(),
        None => "0".to_owned(),
    }
}

fn rust_string_value(text: Option<&str>) -> String {
    rust_escape(text.unwrap_or(""))
}

fn rust_row(entry: &WalkEntry, id: bool, tags: &[String], fields: &[(String, bool)]) -> String {
    let mut values = vec![format!("key: {}", rust_escape(&entry.key))];
    if id {
        values.push(format!("id: {}", entry.id.unwrap_or(0)));
    }
    for tag in tags {
        let value = entry
            .tags
            .iter()
            .find(|(key, _)| key == tag)
            .map(|(_, value)| value.as_str());
        values.push(format!("{tag}: {}", rust_string_value(value)));
    }
    for (field, _) in fields {
        values.push(format!("{field}: {}", rust_value(entry.field(field))));
    }
    values.join(", ")
}

fn render_rust(
    tables: &ClientTables,
    options: &ClientDrawingExportOptions,
    entries: &[WalkEntry],
) -> String {
    let mut out = String::new();
    out.push_str("//! Generated by EO Studio from the project's client drawing values.\n\n");
    out.push_str("//! EO Studio client drawing tables.\n");
    let _ = writeln!(out, "//! Preset: {}", tables.preset);
    out.push_str("//! Units: pixels; x grows right and y grows down as the player sees them.\n");
    out.push_str("//! Directions: down=0, left=1, up=2, right=3.\n");
    out.push_str("//! Graphic ids count from 1; character skin values count from 0.\n");
    let _ = writeln!(
        out,
        "pub const FORMAT_VERSION: u32 = {CLIENT_DRAWING_EXPORT_VERSION};"
    );
    let _ = writeln!(
        out,
        "pub const PRESET: &str = {};",
        rust_escape(&tables.preset)
    );
    let _ = writeln!(
        out,
        "pub const CHANGED_ONLY: bool = {};",
        options.changed_only
    );
    for group in ClientGroup::ALL {
        let (rust_name, _, _) = group_struct_names(group);
        let (tags, fields, has_id) = group_layout(tables, group);
        out.push('\n');
        let _ = write!(out, "{}", rust_struct(rust_name, has_id, &tags, &fields));
        if group == ClientGroup::Effect {
            out.push_str(
                "\n#[derive(Debug, Clone, Copy)]\npub struct EffectFrameDrawing {\n\
                 \x20   pub effect_id: i32,\n\
                 \x20   pub frame: i32,\n\
                 \x20   pub character_x: i32,\n\
                 \x20   pub character_y: i32,\n\
                 \x20   pub npc_x: i32,\n\
                 \x20   pub npc_y: i32,\n\
                 }\n",
            );
        }
    }
    for group in ClientGroup::ALL {
        let rows: Vec<&WalkEntry> = entries
            .iter()
            .filter(|entry| entry.group == group)
            .collect();
        if rows.is_empty() {
            continue;
        }
        let (rust_name, _, const_name) = group_struct_names(group);
        let (tags, fields, has_id) = group_layout(tables, group);
        out.push('\n');
        let _ = writeln!(out, "pub const {const_name}: &[{rust_name}] = &[");
        for entry in rows {
            let _ = writeln!(
                out,
                "    {rust_name} {{ {} }},",
                rust_row(entry, has_id, &tags, &fields)
            );
        }
        out.push_str("];\n");
        if group == ClientGroup::Effect {
            let ids: BTreeSet<u16> = entries
                .iter()
                .filter(|entry| entry.group == ClientGroup::Effect)
                .filter_map(|entry| entry.key.parse::<u16>().ok())
                .collect();
            let mut frames = Vec::new();
            for effect in &tables.effects {
                if !ids.contains(&effect.id) {
                    continue;
                }
                for frame in 0..effect.frames as usize {
                    let character = effect
                        .character_offsets
                        .get(frame)
                        .copied()
                        .unwrap_or_default();
                    let npc = effect.npc_offsets.get(frame).copied().unwrap_or_default();
                    frames.push((effect.id, frame, character.x, character.y, npc.x, npc.y));
                }
            }
            if !frames.is_empty() {
                out.push_str("\npub const EFFECT_FRAME_DRAWING: &[EffectFrameDrawing] = &[\n");
                for (effect_id, frame, cx, cy, nx, ny) in frames {
                    let _ = writeln!(
                        out,
                        "    EffectFrameDrawing {{ effect_id: {effect_id}, frame: {frame}, character_x: {cx}, character_y: {cy}, npc_x: {nx}, npc_y: {ny} }},"
                    );
                }
                out.push_str("];\n");
            }
        }
    }
    out
}

fn is_tag(group: ClientGroup, name: &str) -> bool {
    match group {
        ClientGroup::Pose => matches!(name, "action" | "side" | "gender"),
        ClientGroup::Screen => matches!(name, "action" | "direction"),
        ClientGroup::Place | ClientGroup::Constant => name == "name",
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParsedValue {
    Int(i64),
    Bool(bool),
    Str(String),
}

#[derive(Debug, Clone)]
struct ParsedEntry {
    group: ClientGroup,
    key: String,
    fields: Vec<(String, ParsedValue)>,
}

fn apply_parsed_entries(
    preset: &str,
    entries: &[ParsedEntry],
) -> Result<ClientTables, ClientDrawingExportError> {
    let mut tables = ClientTables::for_preset(preset)
        .map_err(|error| ClientDrawingExportError::Invalid(error.to_string()))?;
    for entry in entries {
        for (name, value) in &entry.fields {
            if name == "key" || name == "id" || is_tag(entry.group, name) {
                continue;
            }
            let field = match value {
                ParsedValue::Int(number) => FieldValue::Int(*number),
                ParsedValue::Bool(flag) => FieldValue::Bool(*flag),
                ParsedValue::Str(_) => {
                    return Err(ClientDrawingExportError::Invalid(format!(
                        "{} field {} expects a number or true/false",
                        entry.group.key(),
                        name
                    )));
                }
            };
            if tables.field_value(entry.group, &entry.key, name).is_none() {
                return Err(ClientDrawingExportError::Invalid(format!(
                    "unknown {} field {} for {}",
                    entry.group.key(),
                    name,
                    entry.key
                )));
            }
            tables.set_field(entry.group, &entry.key, name, field);
            if tables.field_value(entry.group, &entry.key, name) != Some(field) {
                return Err(ClientDrawingExportError::Invalid(format!(
                    "invalid value for {} {} field {}",
                    entry.group.key(),
                    entry.key,
                    name
                )));
            }
        }
    }
    Ok(tables)
}

fn require_preset<'a>(
    value: Option<&'a str>,
    format: &str,
) -> Result<&'a str, ClientDrawingExportError> {
    value
        .filter(|preset| !preset.trim().is_empty())
        .ok_or_else(|| ClientDrawingExportError::Invalid(format!("missing preset in {format}")))
}

fn parsed_from_json(
    value: &serde_json::Value,
) -> Result<(String, Vec<ParsedEntry>), ClientDrawingExportError> {
    let error = |message: String| ClientDrawingExportError::Json(message);
    let object = value
        .as_object()
        .ok_or_else(|| error("root must be an object".to_owned()))?;
    let preset = require_preset(
        object.get("preset").and_then(serde_json::Value::as_str),
        "JSON",
    )?;
    let mut entries = Vec::new();
    for (key, value) in object {
        if matches!(key.as_str(), "format_version" | "preset" | "changed_only") {
            continue;
        }
        let Some(group) = ClientGroup::from_key(key) else {
            return Err(error(format!("unknown group `{key}`")));
        };
        let rows = value
            .as_array()
            .ok_or_else(|| error(format!("group `{key}` must be an array")))?;
        for row in rows {
            let table = row
                .as_object()
                .ok_or_else(|| error(format!("group `{key}` row must be an object")))?;
            let entry_key = table
                .get("key")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| error(format!("group `{key}` row needs a string key")))?;
            let mut fields = Vec::new();
            for (name, value) in table {
                if name == "key" || name == "id" {
                    continue;
                }
                let parsed = if let Some(number) = value.as_i64() {
                    ParsedValue::Int(number)
                } else if let Some(flag) = value.as_bool() {
                    ParsedValue::Bool(flag)
                } else if let Some(text) = value.as_str() {
                    ParsedValue::Str(text.to_owned())
                } else {
                    return Err(error(format!(
                        "group `{key}` field `{name}` has an unsupported JSON value"
                    )));
                };
                fields.push((name.clone(), parsed));
            }
            entries.push(ParsedEntry {
                group,
                key: entry_key.to_owned(),
                fields,
            });
        }
    }
    Ok((preset.to_owned(), entries))
}

/// Reads a JSON export back into tables, starting from the exported preset's
/// defaults when the file is a changed-only export.
pub fn read_json(text: &str) -> Result<ClientTables, ClientDrawingExportError> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|error| ClientDrawingExportError::Json(error.to_string()))?;
    let (preset, entries) = parsed_from_json(&value)?;
    apply_parsed_entries(&preset, &entries)
}

/// Reads an INI export back into tables.
pub fn read_ini(text: &str) -> Result<ClientTables, ClientDrawingExportError> {
    let error = |message: String| ClientDrawingExportError::Ini(message);
    let mut preset: Option<String> = None;
    let mut entries: Vec<ParsedEntry> = Vec::new();
    let mut index: Option<usize> = None;
    for (line_index, raw) in text.lines().enumerate() {
        let line_number = line_index + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            let (group_key, key) = rest
                .split_once('.')
                .ok_or_else(|| error(format!("line {line_number}: section needs group.key")))?;
            let group = ClientGroup::from_key(group_key)
                .ok_or_else(|| error(format!("line {line_number}: unknown group `{group_key}`")))?;
            entries.push(ParsedEntry {
                group,
                key: key.to_owned(),
                fields: Vec::new(),
            });
            index = Some(entries.len() - 1);
            continue;
        }
        let (name, value) = line
            .split_once('=')
            .ok_or_else(|| error(format!("line {line_number}: expected key=value")))?;
        let name = name.trim();
        let value = value.trim();
        if let Some(entry_index) = index {
            let parsed = if value.eq_ignore_ascii_case("true") {
                ParsedValue::Bool(true)
            } else if value.eq_ignore_ascii_case("false") {
                ParsedValue::Bool(false)
            } else if let Ok(number) = value.parse::<i64>() {
                ParsedValue::Int(number)
            } else {
                ParsedValue::Str(value.to_owned())
            };
            entries[entry_index].fields.push((name.to_owned(), parsed));
        } else {
            match name {
                "format_version" | "changed_only" => {}
                "preset" => preset = Some(value.to_owned()),
                _ => {
                    return Err(error(format!(
                        "line {line_number}: unknown header `{name}`"
                    )));
                }
            }
        }
    }
    let preset = require_preset(preset.as_deref(), "INI")?;
    apply_parsed_entries(preset, &entries)
}

/// Reads a TOML export back into tables.
pub fn read_toml(text: &str) -> Result<ClientTables, ClientDrawingExportError> {
    let error = |message: String| ClientDrawingExportError::Toml(message);
    let value: toml::Value =
        toml::from_str(text).map_err(|error| ClientDrawingExportError::Toml(error.to_string()))?;
    let table = value
        .as_table()
        .ok_or_else(|| error("root must be a table".to_owned()))?;
    let preset = require_preset(table.get("preset").and_then(toml::Value::as_str), "TOML")?;
    let mut entries = Vec::new();
    for (key, value) in table {
        if matches!(key.as_str(), "format_version" | "preset" | "changed_only") {
            continue;
        }
        let Some(group) = ClientGroup::from_key(key) else {
            return Err(error(format!("unknown group `{key}`")));
        };
        let rows = value
            .as_array()
            .ok_or_else(|| error(format!("group `{key}` must be an array of tables")))?;
        for row in rows {
            let row = row
                .as_table()
                .ok_or_else(|| error(format!("group `{key}` row must be a table")))?;
            let entry_key = row
                .get("key")
                .and_then(toml::Value::as_str)
                .ok_or_else(|| error(format!("group `{key}` row needs a string key")))?;
            let mut fields = Vec::new();
            for (name, value) in row {
                if name == "key" || name == "id" {
                    continue;
                }
                let parsed = if let Some(number) = value.as_integer() {
                    ParsedValue::Int(number)
                } else if let Some(flag) = value.as_bool() {
                    ParsedValue::Bool(flag)
                } else if let Some(text) = value.as_str() {
                    ParsedValue::Str(text.to_owned())
                } else {
                    return Err(error(format!(
                        "group `{key}` field `{name}` has an unsupported TOML value"
                    )));
                };
                fields.push((name.clone(), parsed));
            }
            entries.push(ParsedEntry {
                group,
                key: entry_key.to_owned(),
                fields,
            });
        }
    }
    apply_parsed_entries(preset, &entries)
}

/// Reads a text export. C headers and Rust modules have no reader.
pub fn read_client_drawing(
    format: ClientDrawingFormat,
    text: &str,
) -> Result<ClientTables, ClientDrawingExportError> {
    match format {
        ClientDrawingFormat::Json => read_json(text),
        ClientDrawingFormat::Ini => read_ini(text),
        ClientDrawingFormat::Toml => read_toml(text),
        ClientDrawingFormat::CHeader | ClientDrawingFormat::Rust => {
            Err(ClientDrawingExportError::NoReader(format))
        }
    }
}
