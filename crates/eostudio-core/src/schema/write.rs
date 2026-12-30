//! Canonical TOML writer for record schemas (DESIGN.md §4.8).
//!
//! The output is deterministic: top-level keys, enums, flags, groups, fields
//! and layouts keep their model order and each table has a fixed key order.
//! Comments and source spans are not part of the model and are not written.

use std::fmt::Write as _;

use super::model::{
    ArrayCount, Condition, ConditionValue, DefaultValue, Encoding, EnumDef, Field, FieldCase,
    FieldLookup, FieldRef, FieldType, GraphicLayerDef, GroupHints, Layout, LayoutItem, LayoutKind,
    NamedEncoding, Schema, StringDerived, StringLayout, TextLength,
};

/// Serialises a schema to canonical TOML.
pub(super) fn schema_to_toml(schema: &Schema) -> String {
    let mut out = String::new();
    key_value(&mut out, "table", &string(&schema.table));
    if let Some(description) = &schema.description {
        key_value(&mut out, "description", &string(description));
    }
    if let Some(label) = &schema.label {
        key_value(&mut out, "label", &string(label));
    }
    if let Some(singular) = &schema.singular {
        key_value(&mut out, "singular", &string(singular));
    }
    if let Some(icon) = &schema.icon {
        key_value(&mut out, "icon", &string(icon));
    }
    if let Some(attachment) = &schema.attach_to {
        key_value(&mut out, "attach_to", &string(&attachment.table));
        key_value(&mut out, "owner_field", &string(&attachment.owner_field));
    }

    for (name, definition) in &schema.enums {
        out.push('\n');
        let _ = writeln!(out, "[enums.{}]", key_name(name));
        write_enum_values(&mut out, definition);
    }
    for (name, definition) in &schema.enums {
        if definition.flags.is_empty() {
            continue;
        }
        out.push('\n');
        let _ = writeln!(out, "[enum_flags.{}]", key_name(name));
        for (flag, labels) in &definition.flags {
            let values: Vec<String> = labels.iter().map(|label| string(label)).collect();
            key_value(&mut out, flag, &format!("[{}]", values.join(", ")));
        }
    }
    for (name, definition) in &schema.enums {
        for (label, attrs) in &definition.attrs {
            if attrs.is_empty() {
                continue;
            }
            out.push('\n');
            let _ = writeln!(out, "[enum_attrs.{}.{}]", key_name(name), key_name(label));
            for (attr, value) in attrs {
                key_value(&mut out, attr, &enum_attr_value(value));
            }
        }
    }

    for (name, hints) in &schema.groups {
        out.push('\n');
        let _ = writeln!(out, "[groups.{}]", key_name(name));
        write_group_hints(&mut out, hints);
    }

    for field in &schema.fields {
        out.push('\n');
        out.push_str("[[fields]]\n");
        for (field_key, value) in field_pairs(field) {
            if field_key == "cases" {
                continue;
            }
            key_value(&mut out, &field_key, &value);
        }
        for case in &field.hints.cases {
            out.push_str("[[fields.cases]]\n");
            for (case_key, value) in case_pairs(case) {
                key_value(&mut out, &case_key, &value);
            }
        }
    }

    if let Some(map) = &schema.map {
        for layer in &map.graphic_layers {
            out.push('\n');
            out.push_str("[[map.graphic_layers]]\n");
            write_graphic_layer(&mut out, layer);
        }
        for layer in &map.grid_layers {
            out.push('\n');
            out.push_str("[[map.grid_layers]]\n");
            key_value(&mut out, "key", &string(&layer.key));
            key_value(&mut out, "label", &string(&layer.label));
            key_value(&mut out, "enum", &string(&layer.enum_name));
            key_value(&mut out, "field", &string(&layer.field));
            if let Some(role) = &layer.role {
                key_value(&mut out, "role", &string(role));
            }
        }
        for layer in &map.entity_layers {
            out.push('\n');
            out.push_str("[[map.entity_layers]]\n");
            key_value(&mut out, "key", &string(&layer.key));
            key_value(&mut out, "label", &string(&layer.label));
            if let Some(role) = &layer.role {
                key_value(&mut out, "role", &string(role));
            }
            key_value(&mut out, "stack", &layer.stack.to_string());
            key_value(&mut out, "row_grouped", &layer.row_grouped.to_string());
            if let Some(requires) = &layer.requires {
                key_value(
                    &mut out,
                    "requires",
                    &format!(
                        "{{ grid = {}, flag = {} }}",
                        string(&requires.grid),
                        string(&requires.flag)
                    ),
                );
            }
            if let Some(color) = &layer.marker_color {
                key_value(&mut out, "marker_color", &string(color));
            }
            if let Some(glyph) = &layer.marker_glyph {
                key_value(&mut out, "marker_glyph", &string(glyph));
            }
            for field in &layer.fields {
                out.push('\n');
                out.push_str("[[map.entity_layers.fields]]\n");
                for (field_key, value) in field_pairs(field) {
                    if field_key == "cases" {
                        continue;
                    }
                    key_value(&mut out, &field_key, &value);
                }
                for case in &field.hints.cases {
                    out.push_str("[[map.entity_layers.fields.cases]]\n");
                    for (case_key, value) in case_pairs(case) {
                        key_value(&mut out, &case_key, &value);
                    }
                }
            }
        }
    }

    for (format, layout) in &schema.layouts {
        out.push('\n');
        if layout.kind == LayoutKind::Records {
            let _ = writeln!(out, "[layouts.{}]", key_name(format));
        } else {
            let _ = writeln!(out, "[layouts.{}]", key_name(format));
            key_value(&mut out, "kind", &string("single"));
        }
        write_layout(&mut out, format, layout);
    }
    if let Some(strings) = &schema.strings {
        for table in &strings.tables {
            out.push('\n');
            out.push_str("[[string_tables]]\n");
            key_value(&mut out, "file", &string(&table.file));
            key_value(&mut out, "title", &string(&table.title));
            key_value(&mut out, "encoding", &string(&table.encoding.name()));
            match &table.layout {
                StringLayout::Lines => key_value(&mut out, "layout", &string("lines")),
                StringLayout::List { delimiter } => {
                    key_value(&mut out, "layout", &string("list"));
                    key_value(&mut out, "delimiter", &string(&delimiter.to_string()));
                }
                StringLayout::Derived { kind, source } => {
                    key_value(&mut out, "layout", &string("derived"));
                    key_value(
                        &mut out,
                        "derived",
                        &string(match kind {
                            StringDerived::CreditsCheck => "credits_check",
                        }),
                    );
                    key_value(&mut out, "source", &string(source));
                }
            }
            if table.indexed {
                key_value(&mut out, "indexed", "true");
            }
        }
        for group in &strings.groups {
            out.push('\n');
            out.push_str("[[string_groups]]\n");
            key_value(&mut out, "id", &string(&group.id));
            key_value(&mut out, "title", &string(&group.title));
            if group.layout != crate::schema::StringGroupLayout::Lines {
                key_value(&mut out, "layout", &string(group.layout.name()));
            }
            if group.indexed {
                key_value(&mut out, "indexed", "true");
            }
            for column in &group.columns {
                out.push('\n');
                out.push_str("[[string_groups.columns]]\n");
                key_value(&mut out, "language", &string(&column.language));
                key_value(&mut out, "file", &string(&column.file));
            }
        }
    }
    out
}

fn write_graphic_layer(out: &mut String, layer: &GraphicLayerDef) {
    key_value(out, "key", &string(&layer.key));
    key_value(out, "label", &string(&layer.label));
    key_value(out, "gfx", &string(&layer.gfx));
    key_value(out, "resource_offset", &layer.resource_offset.to_string());
    key_value(out, "pass", &string(layer.pass.name()));
    key_value(out, "order", &layer.order.to_string());
    key_value(out, "anchor", &string(layer.anchor.name()));
    key_value(out, "offset_x", &layer.offset_x.to_string());
    key_value(out, "offset_y", &layer.offset_y.to_string());
    if layer.cell_offset_y != 0 {
        key_value(out, "cell_offset_y", &layer.cell_offset_y.to_string());
    }
    if layer.animation != super::model::AnimationRule::None {
        key_value(out, "animation", &string(layer.animation.name()));
        key_value(
            out,
            "animation_threshold",
            &layer.animation_threshold.to_string(),
        );
        key_value(out, "animation_frames", &layer.animation_frames.to_string());
    }
    if layer.blend_alpha != 0 {
        key_value(out, "blend_alpha", &layer.blend_alpha.to_string());
    }
    if let Some(fill) = &layer.fill_field {
        key_value(out, "fill_field", &string(fill));
    }
    if let Some(icon) = &layer.icon {
        key_value(out, "icon", &string(icon));
    }
    if layer.spec_hidden {
        key_value(out, "spec_hidden", "true");
    }
}

fn write_enum_values(out: &mut String, definition: &EnumDef) {
    for (variant, value) in &definition.values {
        let _ = writeln!(out, "{} = {value}", key_name(variant));
    }
}

fn enum_attr_value(value: &super::model::EnumAttrValue) -> String {
    match value {
        super::model::EnumAttrValue::String(text) => string(text),
        super::model::EnumAttrValue::Int(number) => number.to_string(),
        super::model::EnumAttrValue::List(values) => {
            let values: Vec<String> = values.iter().map(|item| string(item)).collect();
            format!("[{}]", values.join(", "))
        }
    }
}

fn write_group_hints(out: &mut String, hints: &GroupHints) {
    if let Some(help) = &hints.help {
        key_value(out, "help", &string(help));
    }
    if let Some(applies) = &hints.applies {
        key_value(out, "applies", &condition_inline(applies));
    }
    if let Some(label) = &hints.detail_label {
        key_value(out, "detail_label", &string(label));
    }
    if let Some(help) = &hints.detail_help {
        key_value(out, "detail_help", &string(help));
    }
}

fn write_layout(out: &mut String, format: &str, layout: &Layout) {
    if let Some(file) = &layout.file {
        key_value(out, "file", &string(file));
    }
    if let Some(split) = layout.split {
        key_value(out, "split", &split.to_string());
    }
    if let Some(builds) = &layout.builds {
        let names: Vec<String> = builds.iter().map(|build| string(build.name())).collect();
        key_value(out, "builds", &format!("[{}]", names.join(", ")));
    }
    if layout.eof {
        key_value(out, "eof", "true");
    }
    if layout.header.magic.is_some()
        || !layout.header.items.is_empty()
        || !layout.header.fields.is_empty()
    {
        let _ = writeln!(out, "\n[layouts.{}.header]", key_name(format));
        if let Some(magic) = &layout.header.magic {
            key_value(out, "magic", &string(magic));
        }
        for item in &layout.header.items {
            let _ = writeln!(out, "\n[[layouts.{}.header.items]]", key_name(format));
            if let Some(name) = &item.name {
                key_value(out, "name", &string(name));
            }
            key_value(
                out,
                "role",
                &string(match item.role {
                    super::model::HeaderRole::Checksum => "checksum",
                    super::model::HeaderRole::RecordCount => "record_count",
                    super::model::HeaderRole::Version => "version",
                }),
            );
            key_value(out, "encoding", &string(item.encoding.name()));
        }
        for item in &layout.header.fields {
            let _ = writeln!(out, "\n[[layouts.{}.header.items]]", key_name(format));
            for (item_key, value) in layout_item_pairs(item) {
                key_value(out, &item_key, &value);
            }
        }
    }
    for (name, named) in &layout.encodings {
        let _ = writeln!(
            out,
            "\n[layouts.{}.encodings.{}]",
            key_name(format),
            key_name(name)
        );
        write_named_encoding(out, named);
    }
    for item in &layout.items {
        let _ = writeln!(out, "\n[[layouts.{}.items]]", key_name(format));
        for (item_key, value) in layout_item_pairs(item) {
            key_value(out, &item_key, &value);
        }
    }
}

fn write_named_encoding(out: &mut String, named: &NamedEncoding) {
    let Encoding::Text { length, transform } = &named.encoding else {
        return;
    };
    match length {
        TextLength::Fixed { length, pad } => {
            key_value(out, "encoding", &string("fixed_string"));
            key_value(out, "length", &length.to_string());
            key_value(out, "pad", &pad.to_string());
        }
        TextLength::Prefix { prefix, offset } => {
            key_value(out, "encoding", &string("string"));
            key_value(out, "prefix", &string(prefix.name()));
            if *offset != 0 {
                key_value(out, "length_offset", &offset.to_string());
            }
        }
    }
    key_value(out, "transform", &string(transform.name()));
}

fn layout_item_pairs(item: &LayoutItem) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    if let Some(field) = &item.field {
        pairs.push(("field".to_owned(), string(field)));
    }
    match &item.encoding {
        Encoding::Char | Encoding::Short | Encoding::Three | Encoding::Int | Encoding::Byte => {
            pairs.push(("encoding".to_owned(), string(item.encoding.name().as_str())))
        }
        Encoding::Scaled {
            encoding,
            numerator,
            denominator,
        } => {
            pairs.push(("encoding".to_owned(), string(encoding.name())));
            pairs.push((
                "scale".to_owned(),
                format!("{{ numerator = {numerator}, denominator = {denominator} }}"),
            ));
        }
        Encoding::Length { name, encoding } => {
            pairs.push(("length".to_owned(), string(name)));
            pairs.push(("encoding".to_owned(), string(encoding.name())));
        }
        Encoding::String { length } => {
            pairs.push(("encoding".to_owned(), string("string")));
            match length {
                super::model::StringLength::Prefix(prefix) => {
                    pairs.push(("prefix".to_owned(), string(prefix.name())));
                }
                super::model::StringLength::Length(name) => {
                    pairs.push(("length".to_owned(), string(name)));
                }
            }
        }
        Encoding::FixedString { length, pad } => {
            pairs.push(("encoding".to_owned(), string("fixed_string")));
            pairs.push(("length".to_owned(), length.to_string()));
            if *pad != 0 {
                pairs.push(("pad".to_owned(), pad.to_string()));
            }
        }
        Encoding::Array { count, items } => {
            pairs.push(("encoding".to_owned(), string("array")));
            match count {
                ArrayCount::Fixed(count) => pairs.push(("count".to_owned(), count.to_string())),
                ArrayCount::FixedPadded(count) => {
                    pairs.push(("count".to_owned(), count.to_string()));
                    pairs.push(("pad_missing".to_owned(), "true".to_owned()));
                }
                ArrayCount::Length(name) => pairs.push(("count".to_owned(), string(name))),
            }
            pairs.push(("items".to_owned(), layout_items_array(items)));
        }
        Encoding::Struct { items } => {
            pairs.push(("encoding".to_owned(), string("struct")));
            pairs.push(("items".to_owned(), layout_items_array(items)));
        }
        Encoding::Text { length, transform } => {
            pairs.push(("encoding".to_owned(), string("text")));
            match length {
                TextLength::Fixed { length, pad } => {
                    pairs.push(("length".to_owned(), length.to_string()));
                    pairs.push(("pad".to_owned(), pad.to_string()));
                }
                TextLength::Prefix { prefix, offset } => {
                    pairs.push(("prefix".to_owned(), string(prefix.name())));
                    if *offset != 0 {
                        pairs.push(("length_offset".to_owned(), offset.to_string()));
                    }
                }
            }
            pairs.push(("transform".to_owned(), string(transform.name())));
        }
        Encoding::Named { name, .. } => {
            pairs.push(("encoding".to_owned(), string(name)));
        }
    }
    pairs
}

fn layout_items_array(items: &[LayoutItem]) -> String {
    let rendered: Vec<String> = items.iter().map(layout_item_inline).collect();
    format!("[{}]", rendered.join(", "))
}

fn layout_item_inline(item: &LayoutItem) -> String {
    let pairs: Vec<String> = layout_item_pairs(item)
        .into_iter()
        .map(|(key, value)| format!("{} = {value}", key_name(&key)))
        .collect();
    format!("{{ {} }}", pairs.join(", "))
}

fn field_pairs(field: &Field) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    pairs.push(("name".to_owned(), string(&field.name)));
    pairs.extend(type_pairs(&field.ty, field.element_reference.as_ref()));
    if field.reserved {
        pairs.push(("reserved".to_owned(), "true".to_owned()));
    }
    if !field.roles.is_empty() {
        let roles: Vec<String> = field
            .roles
            .iter()
            .map(|role| string(&role.to_string()))
            .collect();
        pairs.push(("roles".to_owned(), format!("[{}]", roles.join(", "))));
    }
    if let Some(reference) = &field.reference {
        pairs.push(("ref".to_owned(), ref_inline(reference)));
    }
    if let Some(default) = &field.default {
        pairs.push(("default".to_owned(), default_value(default)));
    }
    let hints = &field.hints;
    if let Some(label) = &hints.label {
        pairs.push(("label".to_owned(), string(label)));
    }
    if let Some(group) = &hints.group {
        pairs.push(("group".to_owned(), string(group)));
    }
    if let Some(tab) = &hints.tab {
        pairs.push(("tab".to_owned(), string(tab)));
    }
    if let Some(help) = &hints.help {
        pairs.push(("help".to_owned(), string(help)));
    }
    if let Some(order) = hints.order {
        pairs.push(("order".to_owned(), order.to_string()));
    }
    if let Some(unit) = &hints.unit {
        pairs.push(("unit".to_owned(), string(unit)));
    }
    if let Some(widget) = &hints.widget {
        pairs.push(("widget".to_owned(), string(widget)));
    }
    if !hints.labels.is_empty() {
        let labels: Vec<String> = hints.labels.iter().map(|label| string(label)).collect();
        pairs.push(("labels".to_owned(), format!("[{}]", labels.join(", "))));
    }
    if let Some(lookup) = &hints.lookup {
        pairs.push(("lookup".to_owned(), lookup_inline(lookup)));
    }
    if hints.tooltip {
        pairs.push(("tooltip".to_owned(), "true".to_owned()));
    }
    if let Some(short_label) = &hints.short_label {
        pairs.push(("short_label".to_owned(), string(short_label)));
    }
    if !hints.columns.is_empty() {
        let columns: Vec<String> = hints.columns.iter().map(|column| string(column)).collect();
        pairs.push(("columns".to_owned(), format!("[{}]", columns.join(", "))));
    }
    if let Some(applies) = &hints.applies {
        pairs.push(("applies".to_owned(), condition_inline(applies)));
    }
    if !hints.cases.is_empty() {
        let cases: Vec<String> = hints.cases.iter().map(case_inline).collect();
        pairs.push(("cases".to_owned(), format!("[{}]", cases.join(", "))));
    }
    pairs
}

fn type_pairs(ty: &FieldType, element_reference: Option<&FieldRef>) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    match ty {
        FieldType::Int { min, max } => {
            pairs.push(("type".to_owned(), string("int")));
            pairs.push(("min".to_owned(), min.to_string()));
            pairs.push(("max".to_owned(), max.to_string()));
        }
        FieldType::String { max_length } => {
            pairs.push(("type".to_owned(), string("string")));
            pairs.push(("max_length".to_owned(), max_length.to_string()));
        }
        FieldType::Bool => pairs.push(("type".to_owned(), string("bool"))),
        FieldType::Enum { name } => {
            pairs.push(("type".to_owned(), string("enum")));
            pairs.push(("enum".to_owned(), string(name)));
        }
        FieldType::List {
            item,
            min_items,
            max_items,
        } => {
            pairs.push(("type".to_owned(), string("list")));
            pairs.push(("min_items".to_owned(), min_items.to_string()));
            pairs.push(("max_items".to_owned(), max_items.to_string()));
            let of = type_inline(item, element_reference);
            pairs.push(("of".to_owned(), of));
        }
        FieldType::Struct(fields) => {
            pairs.push(("type".to_owned(), string("struct")));
            let fields: Vec<String> = fields.iter().map(field_inline).collect();
            pairs.push(("fields".to_owned(), format!("[{}]", fields.join(", "))));
        }
    }
    pairs
}

fn type_inline(ty: &FieldType, reference: Option<&FieldRef>) -> String {
    let pairs = type_pairs(ty, None);
    let mut rendered: Vec<String> = pairs
        .into_iter()
        .map(|(key, value)| format!("{} = {value}", key_name(&key)))
        .collect();
    if let Some(reference) = reference {
        rendered.push(format!("ref = {}", ref_inline(reference)));
    }
    format!("{{ {} }}", rendered.join(", "))
}

fn field_inline(field: &Field) -> String {
    let rendered: Vec<String> = field_pairs(field)
        .into_iter()
        .map(|(key, value)| format!("{} = {value}", key_name(&key)))
        .collect();
    format!("{{ {} }}", rendered.join(", "))
}

fn case_pairs(case: &FieldCase) -> Vec<(String, String)> {
    let mut pairs = vec![("when".to_owned(), condition_inline(&case.when))];
    if let Some(min) = case.min {
        pairs.push(("min".to_owned(), min.to_string()));
    }
    if let Some(max) = case.max {
        pairs.push(("max".to_owned(), max.to_string()));
    }
    if let Some(label) = &case.label {
        pairs.push(("label".to_owned(), string(label)));
    }
    if let Some(help) = &case.help {
        pairs.push(("help".to_owned(), string(help)));
    }
    if let Some(unit) = &case.unit {
        pairs.push(("unit".to_owned(), string(unit)));
    }
    if let Some(roles) = &case.roles {
        if let [role] = roles.as_slice() {
            pairs.push(("role".to_owned(), string(&role.to_string())));
        } else {
            let roles: Vec<String> = roles.iter().map(|role| string(&role.to_string())).collect();
            pairs.push(("roles".to_owned(), format!("[{}]", roles.join(", "))));
        }
    }
    if let Some(reference) = &case.reference {
        pairs.push(("ref".to_owned(), ref_inline(reference)));
    }
    if let Some(widget) = &case.widget {
        pairs.push(("widget".to_owned(), string(widget)));
    }
    if !case.labels.is_empty() {
        let labels: Vec<String> = case.labels.iter().map(|label| string(label)).collect();
        pairs.push(("labels".to_owned(), format!("[{}]", labels.join(", "))));
    }
    if let Some(lookup) = &case.lookup {
        pairs.push(("lookup".to_owned(), lookup_inline(lookup)));
    }
    pairs
}

fn lookup_inline(lookup: &FieldLookup) -> String {
    let mut parts = vec![format!("table = {}", string(&lookup.table))];
    if let Some(value) = &lookup.value_field {
        parts.push(format!("value = {}", string(value)));
    }
    if let Some(filter) = &lookup.filter {
        parts.push(format!("filter = {}", condition_inline(filter)));
    }
    format!("{{ {} }}", parts.join(", "))
}

fn case_inline(case: &FieldCase) -> String {
    let rendered: Vec<String> = case_pairs(case)
        .into_iter()
        .map(|(key, value)| format!("{} = {value}", key_name(&key)))
        .collect();
    format!("{{ {} }}", rendered.join(", "))
}

fn condition_inline(condition: &Condition) -> String {
    let mut parts = vec![format!("field = {}", string(&condition.field))];
    if let Some(flag) = &condition.flag {
        parts.push(format!("flag = {}", string(flag)));
    } else {
        let values: Vec<String> = condition
            .values
            .iter()
            .map(|value| match value {
                ConditionValue::Label(label) => string(label),
                ConditionValue::Int(number) => number.to_string(),
            })
            .collect();
        parts.push(format!("values = [{}]", values.join(", ")));
    }
    format!("{{ {} }}", parts.join(", "))
}

fn ref_inline(reference: &FieldRef) -> String {
    match reference {
        FieldRef::Table(table) => string(table),
        FieldRef::Polymorphic { by, map } => ref_polymorphic_inline(by, map),
    }
}

fn ref_polymorphic_inline(by: &str, map: &indexmap::IndexMap<String, String>) -> String {
    let mut parts = vec![format!("by = {}", string(by))];
    let entries: Vec<String> = map
        .iter()
        .map(|(key, table)| format!("{} = {}", key_name(key), string(table)))
        .collect();
    parts.push(format!("map = {{ {} }}", entries.join(", ")));
    format!("{{ {} }}", parts.join(", "))
}

fn default_value(value: &DefaultValue) -> String {
    match value {
        DefaultValue::Int(number) => number.to_string(),
        DefaultValue::String(text) => string(text),
        DefaultValue::Enum(label) => string(label),
        DefaultValue::Bool(flag) => flag.to_string(),
        DefaultValue::List(values) => {
            let values: Vec<String> = values.iter().map(default_value).collect();
            format!("[{}]", values.join(", "))
        }
        DefaultValue::Struct(fields) => {
            let entries: Vec<String> = fields
                .iter()
                .map(|(key, value)| format!("{} = {}", key_name(key), default_value(value)))
                .collect();
            format!("{{ {} }}", entries.join(", "))
        }
    }
}

fn key_value(out: &mut String, key: &str, value: &str) {
    let _ = writeln!(out, "{} = {value}", key_name(key));
}

fn key_name(key: &str) -> String {
    if !key.is_empty()
        && key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        key.to_owned()
    } else {
        string(key)
    }
}

/// TOML basic-string quoting with the standard escapes.
fn string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            ch if (ch as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04X}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}
