//! Schema update from a preset (project > Update schemas from preset).
//!
//! Compares every project schema (`schema/*.toml`) with a built-in preset and
//! produces atomic, checkable additions/changes grouped by table. Additive
//! changes (new fields, enum values, attributes, flags, roles, layouts) are
//! checked by default; changes that alter existing definitions or remove
//! things are listed unchecked with a warning. Applying selected items builds
//! one [`SchemaCommand::update_from_preset`] per table, validated through a
//! scratch project so records that would fail are reported before the real
//! project is touched.

use thiserror::Error;

use crate::edit::Command;
use crate::index::RefIndex;
use crate::project::Project;
use crate::schema::presets;
use crate::schema::{
    DefaultValue, EditorHints, Encoding, EnumAttrValue, EnumDef, Field, FieldCase, FieldRef,
    FieldType, GroupHints, Header, Layout, LayoutItem, MapSchema, Role, Schema,
};
use crate::schema_edit::{SchemaCommand, SchemaEditError};

/// One proposed change in a schema update plan.
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaUpdateItem {
    pub table: String,
    pub category: &'static str,
    pub description: String,
    /// True when the change only adds metadata/fields (checked by default).
    pub additive: bool,
    /// Warning shown for changes that alter or remove existing definitions.
    pub warning: Option<String>,
    pub op: SchemaUpdateOp,
}

/// The operation used to apply one update item to a candidate schema.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)] // plan items are short-lived UI/CLI data
pub enum SchemaUpdateOp {
    SetDescription(Option<String>),
    AddField {
        parent: Vec<String>,
        position: usize,
        field: Field,
    },
    RemoveField {
        path: Vec<String>,
    },
    SetFieldType {
        path: Vec<String>,
        ty: FieldType,
    },
    SetFieldReserved {
        path: Vec<String>,
        reserved: bool,
    },
    SetFieldRoles {
        path: Vec<String>,
        roles: Vec<Role>,
    },
    SetFieldReference {
        path: Vec<String>,
        reference: Option<FieldRef>,
    },
    SetFieldElementReference {
        path: Vec<String>,
        reference: Option<FieldRef>,
    },
    SetFieldHints {
        path: Vec<String>,
        hints: EditorHints,
    },
    SetFieldDefault {
        path: Vec<String>,
        default: Option<DefaultValue>,
    },
    AddEnum {
        name: String,
        def: EnumDef,
    },
    RemoveEnum {
        name: String,
    },
    AddEnumValue {
        enum_name: String,
        label: String,
        value: i64,
    },
    RemoveEnumValue {
        enum_name: String,
        label: String,
    },
    SetEnumValue {
        enum_name: String,
        label: String,
        value: i64,
    },
    SetEnumFlag {
        enum_name: String,
        flag: String,
        labels: Option<Vec<String>>,
    },
    SetEnumAttr {
        enum_name: String,
        label: String,
        attr: String,
        value: Option<EnumAttrValue>,
    },
    SetGroup {
        name: String,
        hints: Option<GroupHints>,
    },
    AddLayout {
        format: String,
        layout: Layout,
    },
    RemoveLayout {
        format: String,
    },
    SetLayoutItems {
        format: String,
        items: Vec<LayoutItem>,
    },
    SetLayoutHeader {
        format: String,
        header: Header,
    },
    SetLayoutEncodings {
        format: String,
        encodings: indexmap::IndexMap<String, crate::schema::NamedEncoding>,
    },
    SetMapSchema {
        map: Option<MapSchema>,
    },
}

/// All proposed changes for one preset comparison.
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaUpdatePlan {
    pub preset: String,
    pub items: Vec<SchemaUpdateItem>,
}

impl SchemaUpdatePlan {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Items grouped by table in project schema order.
    pub fn grouped(&self) -> Vec<(&str, Vec<(usize, &SchemaUpdateItem)>)> {
        let mut tables: Vec<(&str, Vec<(usize, &SchemaUpdateItem)>)> = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            if let Some((_, group)) = tables.iter_mut().find(|(table, _)| *table == item.table) {
                group.push((index, item));
            } else {
                tables.push((item.table.as_str(), vec![(index, item)]));
            }
        }
        tables
    }

    /// Default selection: every additive item is checked, destructive items
    /// are unchecked.
    pub fn default_selection(&self) -> Vec<bool> {
        self.items.iter().map(|item| item.additive).collect()
    }
}

#[derive(Debug, Error)]
pub enum SchemaUpdateError {
    #[error("unknown schema preset `{0}`")]
    UnknownPreset(String),
    #[error("updating schema `{table}`: {source}")]
    Schema {
        table: String,
        #[source]
        source: SchemaEditError,
    },
}

/// Compares each project schema against `preset` and returns the changes.
pub fn plan(project: &Project, preset: &str) -> Result<SchemaUpdatePlan, SchemaUpdateError> {
    if !presets::preset_names().contains(&preset) {
        return Err(SchemaUpdateError::UnknownPreset(preset.to_owned()));
    }
    let target: std::collections::BTreeMap<String, Schema> = presets::load(preset)
        .into_iter()
        .map(|schema| (schema.table.clone(), schema))
        .collect();
    let mut items = Vec::new();
    for (table, current) in &project.schemas {
        let Some(then) = target.get(table) else {
            continue;
        };
        diff_schema(
            table,
            &without_spans(current),
            &without_spans(then),
            &mut items,
        );
    }
    Ok(SchemaUpdatePlan {
        preset: preset.to_owned(),
        items,
    })
}

/// Returns a schema copy with every source byte span cleared. Spans are
/// diagnostic positions in a particular TOML source, not model data: a
/// canonical rewrite (`Schema::to_toml` -> `Schema::parse`) moves them, and
/// the diff must not report those moves as schema changes.
fn without_spans(schema: &Schema) -> Schema {
    let mut schema = schema.clone();
    clear_field_spans(&mut schema.fields);
    if let Some(map) = &mut schema.map {
        for layer in &mut map.graphic_layers {
            layer.span = None;
        }
        for layer in &mut map.grid_layers {
            layer.span = None;
        }
        for layer in &mut map.entity_layers {
            layer.span = None;
            clear_field_spans(&mut layer.fields);
        }
    }
    for layout in schema.layouts.values_mut() {
        clear_layout_item_spans(&mut layout.header.fields);
        clear_layout_item_spans(&mut layout.items);
        for encoding in layout.encodings.values_mut() {
            clear_encoding_spans(&mut encoding.encoding);
        }
    }
    schema
}

fn clear_field_spans(fields: &mut [Field]) {
    for field in fields {
        field.span = None;
        for case in &mut field.hints.cases {
            case.span = None;
        }
        clear_field_type_spans(&mut field.ty);
    }
}

fn clear_field_type_spans(ty: &mut FieldType) {
    match ty {
        FieldType::Struct(fields) => clear_field_spans(fields),
        FieldType::List { item, .. } => clear_field_type_spans(item),
        _ => {}
    }
}

fn clear_layout_item_spans(items: &mut [LayoutItem]) {
    for item in items {
        item.span = None;
        clear_encoding_spans(&mut item.encoding);
    }
}

fn clear_encoding_spans(encoding: &mut Encoding) {
    match encoding {
        Encoding::Array { items, .. } | Encoding::Struct { items } => {
            clear_layout_item_spans(items);
        }
        Encoding::Named { encoding, .. } => clear_encoding_spans(encoding),
        _ => {}
    }
}

fn push(
    items: &mut Vec<SchemaUpdateItem>,
    table: &str,
    category: &'static str,
    description: String,
    additive: bool,
    op: SchemaUpdateOp,
) {
    let warning = (!additive)
        .then(|| format!("Warning: this alters or removes existing schema data ({description})."));
    items.push(SchemaUpdateItem {
        table: table.to_owned(),
        category,
        description,
        additive,
        warning,
        op,
    });
}

fn diff_schema(table: &str, current: &Schema, target: &Schema, items: &mut Vec<SchemaUpdateItem>) {
    if current.description != target.description {
        let additive = current.description.is_none();
        push(
            items,
            table,
            "Description",
            match (&current.description, &target.description) {
                (None, Some(_)) => "Add schema description".to_owned(),
                (Some(_), None) => "Remove schema description".to_owned(),
                _ => "Update schema description".to_owned(),
            },
            additive,
            SchemaUpdateOp::SetDescription(target.description.clone()),
        );
    }
    diff_fields(table, &[], &current.fields, &target.fields, items);
    diff_enums(table, &current.enums, &target.enums, items);
    diff_groups(table, &current.groups, &target.groups, items);
    diff_layouts(table, &current.layouts, &target.layouts, items);
    if current.map != target.map {
        let additive = current.map.as_ref().is_none_or(|map| {
            map.graphic_layers.is_empty()
                && map.grid_layers.is_empty()
                && map.entity_layers.is_empty()
        });
        push(
            items,
            table,
            "Maps",
            "Update map layers".to_owned(),
            additive,
            SchemaUpdateOp::SetMapSchema {
                map: target.map.clone(),
            },
        );
    }
}

fn diff_fields(
    table: &str,
    parent: &[String],
    current: &[Field],
    target: &[Field],
    items: &mut Vec<SchemaUpdateItem>,
) {
    for (index, target_field) in target.iter().enumerate() {
        let path: Vec<String> = parent
            .iter()
            .cloned()
            .chain(std::iter::once(target_field.name.clone()))
            .collect();
        let display = path.join(".");
        let Some(current_field) = current.iter().find(|field| field.name == target_field.name)
        else {
            push(
                items,
                table,
                "Fields",
                format!("Add field `{display}`"),
                true,
                SchemaUpdateOp::AddField {
                    parent: parent.to_vec(),
                    position: index,
                    field: target_field.clone(),
                },
            );
            continue;
        };
        // Nested struct/list-of-struct fields recurse into their subfields.
        match (&current_field.ty, &target_field.ty) {
            (FieldType::Struct(old_fields), FieldType::Struct(new_fields)) => {
                diff_fields(table, &path, old_fields, new_fields, items);
            }
            (
                FieldType::List {
                    item: old_item,
                    min_items: old_min,
                    max_items: old_max,
                },
                FieldType::List {
                    item: new_item,
                    min_items: new_min,
                    max_items: new_max,
                },
            ) if matches!(old_item.as_ref(), FieldType::Struct(_))
                && matches!(new_item.as_ref(), FieldType::Struct(_))
                && old_min == new_min
                && old_max == new_max =>
            {
                if let (FieldType::Struct(old_fields), FieldType::Struct(new_fields)) =
                    (old_item.as_ref(), new_item.as_ref())
                {
                    diff_fields(table, &path, old_fields, new_fields, items);
                }
            }
            _ => {
                if !ty_equal(&current_field.ty, &target_field.ty) {
                    push(
                        items,
                        table,
                        "Fields",
                        format!(
                            "Change type of field `{display}` ({} -> {})",
                            type_label(&current_field.ty),
                            type_label(&target_field.ty)
                        ),
                        false,
                        SchemaUpdateOp::SetFieldType {
                            path: path.clone(),
                            ty: target_field.ty.clone(),
                        },
                    );
                }
            }
        }
        if current_field.reserved != target_field.reserved {
            let additive = target_field.reserved;
            push(
                items,
                table,
                "Fields",
                if target_field.reserved {
                    format!("Mark field `{display}` reserved")
                } else {
                    format!("Unmark field `{display}` reserved")
                },
                additive,
                SchemaUpdateOp::SetFieldReserved {
                    path: path.clone(),
                    reserved: target_field.reserved,
                },
            );
        }
        if current_field.roles != target_field.roles {
            let all_added = current_field
                .roles
                .iter()
                .all(|role| target_field.roles.contains(role));
            push(
                items,
                table,
                "Roles",
                format!("Update roles of field `{display}`"),
                all_added,
                SchemaUpdateOp::SetFieldRoles {
                    path: path.clone(),
                    roles: target_field.roles.clone(),
                },
            );
        }
        if current_field.reference != target_field.reference {
            let additive = current_field.reference.is_none();
            push(
                items,
                table,
                "Fields",
                format!("Update reference of field `{display}`"),
                additive,
                SchemaUpdateOp::SetFieldReference {
                    path: path.clone(),
                    reference: target_field.reference.clone(),
                },
            );
        }
        if current_field.element_reference != target_field.element_reference {
            let additive = current_field.element_reference.is_none();
            push(
                items,
                table,
                "Fields",
                format!("Update element reference of field `{display}`"),
                additive,
                SchemaUpdateOp::SetFieldElementReference {
                    path: path.clone(),
                    reference: target_field.element_reference.clone(),
                },
            );
        }
        if current_field.default != target_field.default {
            let additive = current_field.default.is_none();
            push(
                items,
                table,
                "Fields",
                format!("Update default of field `{display}`"),
                additive,
                SchemaUpdateOp::SetFieldDefault {
                    path: path.clone(),
                    default: target_field.default.clone(),
                },
            );
        }
        if !hints_equal(&current_field.hints, &target_field.hints) {
            let additive = hints_additive(&current_field.hints, &target_field.hints);
            push(
                items,
                table,
                "Hints",
                format!("Update editor hints of field `{display}`"),
                additive,
                SchemaUpdateOp::SetFieldHints {
                    path: path.clone(),
                    hints: target_field.hints.clone(),
                },
            );
        }
    }
    for current_field in current {
        if target.iter().any(|field| field.name == current_field.name) {
            continue;
        }
        let path: Vec<String> = parent
            .iter()
            .cloned()
            .chain(std::iter::once(current_field.name.clone()))
            .collect();
        push(
            items,
            table,
            "Fields",
            format!("Remove field `{}`", path.join(".")),
            false,
            SchemaUpdateOp::RemoveField { path },
        );
    }
}

fn hints_additive(old: &EditorHints, new: &EditorHints) -> bool {
    let opt = |old: &Option<String>, new: &Option<String>| -> bool {
        match (old, new) {
            (None, None) => true,
            (None, Some(_)) => true,
            (Some(a), Some(b)) => a == b,
            (Some(_), None) => false,
        }
    };
    opt(&old.label, &new.label)
        && opt(&old.group, &new.group)
        && opt(&old.tab, &new.tab)
        && opt(&old.help, &new.help)
        && opt(&old.unit, &new.unit)
        && opt(&old.widget, &new.widget)
        && opt(&old.short_label, &new.short_label)
        && (old.order == new.order || old.order.is_none())
        && (!new.tooltip || old.tooltip)
        && (old.labels == new.labels || old.labels.is_empty())
        && (old.columns == new.columns || old.columns.is_empty())
        && (old.applies == new.applies || old.applies.is_none())
        && (cases_equal(&old.cases, &new.cases) || old.cases.is_empty())
}

fn case_eq(old: &FieldCase, new: &FieldCase) -> bool {
    old.when == new.when
        && old.label == new.label
        && old.help == new.help
        && old.unit == new.unit
        && old.reference == new.reference
        && old.widget == new.widget
        && old.labels == new.labels
        && old.roles == new.roles
        && old.min == new.min
        && old.max == new.max
}

fn cases_equal(old: &[FieldCase], new: &[FieldCase]) -> bool {
    old.len() == new.len() && old.iter().zip(new).all(|(a, b)| case_eq(a, b))
}

fn hints_equal(old: &EditorHints, new: &EditorHints) -> bool {
    old.label == new.label
        && old.group == new.group
        && old.tab == new.tab
        && old.help == new.help
        && old.order == new.order
        && old.unit == new.unit
        && old.widget == new.widget
        && old.labels == new.labels
        && old.short_label == new.short_label
        && old.columns == new.columns
        && old.applies == new.applies
        && old.tooltip == new.tooltip
        && cases_equal(&old.cases, &new.cases)
}

fn ty_equal(old: &FieldType, new: &FieldType) -> bool {
    match (old, new) {
        (FieldType::Int { min: a, max: b }, FieldType::Int { min: c, max: d }) => a == c && b == d,
        (FieldType::String { max_length: a }, FieldType::String { max_length: b }) => a == b,
        (FieldType::Bool, FieldType::Bool) => true,
        (FieldType::Enum { name: a }, FieldType::Enum { name: b }) => a == b,
        (
            FieldType::List {
                item: ai,
                min_items: amin,
                max_items: amax,
            },
            FieldType::List {
                item: bi,
                min_items: bmin,
                max_items: bmax,
            },
        ) => amin == bmin && amax == bmax && ty_equal(ai, bi),
        (FieldType::Struct(a), FieldType::Struct(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| field_eq(x, y))
        }
        _ => false,
    }
}

fn field_eq(old: &Field, new: &Field) -> bool {
    old.name == new.name
        && ty_equal(&old.ty, &new.ty)
        && old.reserved == new.reserved
        && old.roles == new.roles
        && old.reference == new.reference
        && old.element_reference == new.element_reference
        && hints_equal(&old.hints, &new.hints)
        && old.default == new.default
}

fn type_label(ty: &FieldType) -> &'static str {
    ty.kind_name()
}

fn diff_enums(
    table: &str,
    current: &indexmap::IndexMap<String, EnumDef>,
    target: &indexmap::IndexMap<String, EnumDef>,
    items: &mut Vec<SchemaUpdateItem>,
) {
    for (name, target_def) in target {
        let Some(current_def) = current.get(name) else {
            push(
                items,
                table,
                "Enums",
                format!("Add enum `{name}`"),
                true,
                SchemaUpdateOp::AddEnum {
                    name: name.clone(),
                    def: target_def.clone(),
                },
            );
            continue;
        };
        for (label, value) in &target_def.values {
            match current_def.values.get(label) {
                None => push(
                    items,
                    table,
                    "Enums",
                    format!("Add value `{label}` ({value}) to enum `{name}`"),
                    true,
                    SchemaUpdateOp::AddEnumValue {
                        enum_name: name.clone(),
                        label: label.clone(),
                        value: *value,
                    },
                ),
                Some(old) if old != value => push(
                    items,
                    table,
                    "Enums",
                    format!("Change enum `{name}` value `{label}` ({old} -> {value})"),
                    false,
                    SchemaUpdateOp::SetEnumValue {
                        enum_name: name.clone(),
                        label: label.clone(),
                        value: *value,
                    },
                ),
                _ => {}
            }
        }
        for label in current_def.values.keys() {
            if !target_def.values.contains_key(label) {
                push(
                    items,
                    table,
                    "Enums",
                    format!("Remove value `{label}` from enum `{name}`"),
                    false,
                    SchemaUpdateOp::RemoveEnumValue {
                        enum_name: name.clone(),
                        label: label.clone(),
                    },
                );
            }
        }
        for (flag, labels) in &target_def.flags {
            match current_def.flags.get(flag) {
                None => push(
                    items,
                    table,
                    "Flags",
                    format!("Add flag `{flag}` to enum `{name}`"),
                    true,
                    SchemaUpdateOp::SetEnumFlag {
                        enum_name: name.clone(),
                        flag: flag.clone(),
                        labels: Some(labels.clone()),
                    },
                ),
                Some(old_labels) if old_labels != labels => {
                    let additive = old_labels.iter().all(|label| labels.contains(label));
                    push(
                        items,
                        table,
                        "Flags",
                        format!("Update flag `{flag}` of enum `{name}`"),
                        additive,
                        SchemaUpdateOp::SetEnumFlag {
                            enum_name: name.clone(),
                            flag: flag.clone(),
                            labels: Some(labels.clone()),
                        },
                    );
                }
                _ => {}
            }
        }
        for flag in current_def.flags.keys() {
            if !target_def.flags.contains_key(flag) {
                push(
                    items,
                    table,
                    "Flags",
                    format!("Remove flag `{flag}` from enum `{name}`"),
                    false,
                    SchemaUpdateOp::SetEnumFlag {
                        enum_name: name.clone(),
                        flag: flag.clone(),
                        labels: None,
                    },
                );
            }
        }
        for (label, target_attrs) in &target_def.attrs {
            let old_attrs = current_def.attrs.get(label);
            for (attr, value) in target_attrs {
                let old_value = old_attrs.and_then(|attrs| attrs.get(attr));
                if old_value == Some(value) {
                    continue;
                }
                let additive = old_value.is_none();
                push(
                    items,
                    table,
                    "Attributes",
                    format!(
                        "{} `{label}.{attr}` ({value}) on enum `{name}`",
                        if additive {
                            "Add attribute"
                        } else {
                            "Update attribute"
                        }
                    ),
                    additive,
                    SchemaUpdateOp::SetEnumAttr {
                        enum_name: name.clone(),
                        label: label.clone(),
                        attr: attr.clone(),
                        value: Some(value.clone()),
                    },
                );
            }
        }
        for (label, old_attrs) in &current_def.attrs {
            let target_attrs = target_def.attrs.get(label);
            for attr in old_attrs.keys() {
                if target_attrs.is_none_or(|attrs| !attrs.contains_key(attr)) {
                    push(
                        items,
                        table,
                        "Attributes",
                        format!("Remove attribute `{label}.{attr}` on enum `{name}`"),
                        false,
                        SchemaUpdateOp::SetEnumAttr {
                            enum_name: name.clone(),
                            label: label.clone(),
                            attr: attr.clone(),
                            value: None,
                        },
                    );
                }
            }
        }
    }
    for name in current.keys() {
        if !target.contains_key(name) {
            push(
                items,
                table,
                "Enums",
                format!("Remove enum `{name}`"),
                false,
                SchemaUpdateOp::RemoveEnum { name: name.clone() },
            );
        }
    }
}

fn diff_groups(
    table: &str,
    current: &indexmap::IndexMap<String, GroupHints>,
    target: &indexmap::IndexMap<String, GroupHints>,
    items: &mut Vec<SchemaUpdateItem>,
) {
    for (name, target_hints) in target {
        let Some(current_hints) = current.get(name) else {
            push(
                items,
                table,
                "Groups",
                format!("Add group `{name}`"),
                true,
                SchemaUpdateOp::SetGroup {
                    name: name.clone(),
                    hints: Some(target_hints.clone()),
                },
            );
            continue;
        };
        if current_hints != target_hints {
            let additive = current_hints.help.is_none() && target_hints.help.is_some()
                || current_hints.help == target_hints.help;
            push(
                items,
                table,
                "Groups",
                format!("Update group `{name}` hints"),
                additive && current_hints.help.is_none(),
                SchemaUpdateOp::SetGroup {
                    name: name.clone(),
                    hints: Some(target_hints.clone()),
                },
            );
        }
    }
    for name in current.keys() {
        if !target.contains_key(name) {
            push(
                items,
                table,
                "Groups",
                format!("Remove group `{name}`"),
                false,
                SchemaUpdateOp::SetGroup {
                    name: name.clone(),
                    hints: None,
                },
            );
        }
    }
}

fn diff_layouts(
    table: &str,
    current: &indexmap::IndexMap<String, Layout>,
    target: &indexmap::IndexMap<String, Layout>,
    items: &mut Vec<SchemaUpdateItem>,
) {
    for (format, target_layout) in target {
        let Some(current_layout) = current.get(format) else {
            push(
                items,
                table,
                "Layouts",
                format!("Add layout `{format}`"),
                true,
                SchemaUpdateOp::AddLayout {
                    format: format.clone(),
                    layout: target_layout.clone(),
                },
            );
            continue;
        };
        if !header_equal(&current_layout.header, &target_layout.header) {
            let additive = current_layout.header.items.is_empty()
                && current_layout.header.fields.is_empty()
                && current_layout.header.magic.is_none();
            push(
                items,
                table,
                "Layouts",
                format!("Update layout `{format}` header"),
                additive,
                SchemaUpdateOp::SetLayoutHeader {
                    format: format.clone(),
                    header: target_layout.header.clone(),
                },
            );
        }
        if current_layout.kind != target_layout.kind {
            push(
                items,
                table,
                "Layouts",
                format!("Change layout `{format}` kind"),
                false,
                SchemaUpdateOp::SetLayoutItems {
                    format: format.clone(),
                    items: target_layout.items.clone(),
                },
            );
        }
        if !layout_items_equal(&current_layout.items, &target_layout.items) {
            let additive = layout_items_subset(&current_layout.items, &target_layout.items);
            push(
                items,
                table,
                "Layouts",
                format!("Update layout `{format}` items"),
                additive,
                SchemaUpdateOp::SetLayoutItems {
                    format: format.clone(),
                    items: target_layout.items.clone(),
                },
            );
        }
        if current_layout.encodings != target_layout.encodings {
            let additive = current_layout
                .encodings
                .iter()
                .all(|(name, encoding)| target_layout.encodings.get(name) == Some(encoding));
            push(
                items,
                table,
                "Layouts",
                format!("Update layout `{format}` named encodings"),
                additive,
                SchemaUpdateOp::SetLayoutEncodings {
                    format: format.clone(),
                    encodings: target_layout.encodings.clone(),
                },
            );
        }
    }
    for format in current.keys() {
        if !target.contains_key(format) {
            push(
                items,
                table,
                "Layouts",
                format!("Remove layout `{format}`"),
                false,
                SchemaUpdateOp::RemoveLayout {
                    format: format.clone(),
                },
            );
        }
    }
}

fn header_equal(old: &Header, new: &Header) -> bool {
    old.magic == new.magic && old.items == new.items && layout_items_equal(&old.fields, &new.fields)
}

fn layout_item_eq(old: &LayoutItem, new: &LayoutItem) -> bool {
    old.field == new.field && old.encoding == new.encoding
}

fn layout_items_equal(old: &[LayoutItem], new: &[LayoutItem]) -> bool {
    old.len() == new.len() && old.iter().zip(new).all(|(a, b)| layout_item_eq(a, b))
}

fn layout_items_subset(old: &[LayoutItem], new: &[LayoutItem]) -> bool {
    let mut index = 0usize;
    for item in old {
        while index < new.len() && !layout_item_eq(item, &new[index]) {
            index += 1;
        }
        if index == new.len() {
            return false;
        }
        index += 1;
    }
    true
}

/// Mutates a candidate schema according to one plan item.
pub fn apply_op(schema: &mut Schema, op: &SchemaUpdateOp) -> Result<(), String> {
    match op {
        SchemaUpdateOp::SetDescription(description) => schema.description = description.clone(),
        SchemaUpdateOp::AddField {
            parent,
            position,
            field,
        } => {
            let fields = parent_fields_mut(&mut schema.fields, parent)
                .ok_or_else(|| format!("unknown field parent `{}`", parent.join(".")))?;
            let position = (*position).min(fields.len());
            if fields.iter().any(|candidate| candidate.name == field.name) {
                return Ok(());
            }
            fields.insert(position, field.clone());
        }
        SchemaUpdateOp::RemoveField { path } => {
            remove_field_path(&mut schema.fields, path);
        }
        SchemaUpdateOp::SetFieldType { path, ty } => {
            if let Some(field) = field_at_path_mut(&mut schema.fields, path) {
                field.ty = ty.clone();
            }
        }
        SchemaUpdateOp::SetFieldReserved { path, reserved } => {
            if let Some(field) = field_at_path_mut(&mut schema.fields, path) {
                field.reserved = *reserved;
            }
        }
        SchemaUpdateOp::SetFieldRoles { path, roles } => {
            if let Some(field) = field_at_path_mut(&mut schema.fields, path) {
                field.roles = roles.clone();
            }
        }
        SchemaUpdateOp::SetFieldReference { path, reference } => {
            if let Some(field) = field_at_path_mut(&mut schema.fields, path) {
                field.reference = reference.clone();
            }
        }
        SchemaUpdateOp::SetFieldElementReference { path, reference } => {
            if let Some(field) = field_at_path_mut(&mut schema.fields, path) {
                field.element_reference = reference.clone();
            }
        }
        SchemaUpdateOp::SetFieldHints { path, hints } => {
            if let Some(field) = field_at_path_mut(&mut schema.fields, path) {
                field.hints = hints.clone();
            }
        }
        SchemaUpdateOp::SetFieldDefault { path, default } => {
            if let Some(field) = field_at_path_mut(&mut schema.fields, path) {
                field.default = default.clone();
            }
        }
        SchemaUpdateOp::AddEnum { name, def } => {
            schema
                .enums
                .entry(name.clone())
                .or_insert_with(|| def.clone());
        }
        SchemaUpdateOp::RemoveEnum { name } => {
            schema.enums.shift_remove(name);
        }
        SchemaUpdateOp::AddEnumValue {
            enum_name,
            label,
            value,
        } => {
            if let Some(def) = schema.enums.get_mut(enum_name) {
                def.values.insert(label.clone(), *value);
            }
        }
        SchemaUpdateOp::RemoveEnumValue { enum_name, label } => {
            if let Some(def) = schema.enums.get_mut(enum_name) {
                def.values.shift_remove(label);
                def.attrs.shift_remove(label);
                for members in def.flags.values_mut() {
                    members.retain(|member| member != label);
                }
            }
        }
        SchemaUpdateOp::SetEnumValue {
            enum_name,
            label,
            value,
        } => {
            if let Some(def) = schema.enums.get_mut(enum_name)
                && let Some(slot) = def.values.get_mut(label)
            {
                *slot = *value;
            }
        }
        SchemaUpdateOp::SetEnumFlag {
            enum_name,
            flag,
            labels,
        } => {
            if let Some(def) = schema.enums.get_mut(enum_name) {
                match labels {
                    Some(labels) => {
                        def.flags.insert(flag.clone(), labels.clone());
                    }
                    None => {
                        def.flags.shift_remove(flag);
                    }
                }
            }
        }
        SchemaUpdateOp::SetEnumAttr {
            enum_name,
            label,
            attr,
            value,
        } => {
            if let Some(def) = schema.enums.get_mut(enum_name) {
                match value {
                    Some(value) => {
                        def.attrs
                            .entry(label.clone())
                            .or_default()
                            .insert(attr.clone(), value.clone());
                    }
                    None => {
                        if let Some(attrs) = def.attrs.get_mut(label) {
                            attrs.shift_remove(attr);
                            if attrs.is_empty() {
                                def.attrs.shift_remove(label);
                            }
                        }
                    }
                }
            }
        }
        SchemaUpdateOp::SetGroup { name, hints } => match hints {
            Some(hints) => {
                schema.groups.insert(name.clone(), hints.clone());
            }
            None => {
                schema.groups.shift_remove(name);
            }
        },
        SchemaUpdateOp::AddLayout { format, layout } => {
            schema
                .layouts
                .entry(format.clone())
                .or_insert_with(|| layout.clone());
        }
        SchemaUpdateOp::RemoveLayout { format } => {
            schema.layouts.shift_remove(format);
        }
        SchemaUpdateOp::SetLayoutItems { format, items } => {
            if let Some(layout) = schema.layouts.get_mut(format) {
                layout.items = items.clone();
            }
        }
        SchemaUpdateOp::SetLayoutHeader { format, header } => {
            if let Some(layout) = schema.layouts.get_mut(format) {
                layout.header = header.clone();
            }
        }
        SchemaUpdateOp::SetLayoutEncodings { format, encodings } => {
            if let Some(layout) = schema.layouts.get_mut(format) {
                layout.encodings = encodings.clone();
            }
        }
        SchemaUpdateOp::SetMapSchema { map } => {
            schema.map = map.clone();
        }
    }
    Ok(())
}

fn parent_fields_mut<'a>(
    fields: &'a mut Vec<Field>,
    parent: &[String],
) -> Option<&'a mut Vec<Field>> {
    let Some((first, rest)) = parent.split_first() else {
        return Some(fields);
    };
    let index = fields.iter().position(|field| field.name == *first)?;
    match &mut fields[index].ty {
        FieldType::Struct(subfields) => parent_fields_mut(subfields, rest),
        FieldType::List { item, .. } => match item.as_mut() {
            FieldType::Struct(subfields) => parent_fields_mut(subfields, rest),
            _ => None,
        },
        _ => None,
    }
}

fn field_at_path_mut<'a>(fields: &'a mut Vec<Field>, path: &[String]) -> Option<&'a mut Field> {
    let (leaf, parent) = path.split_last()?;
    let scope = parent_fields_mut(fields, parent)?;
    scope.iter_mut().find(|field| field.name == *leaf)
}

fn remove_field_path(fields: &mut Vec<Field>, path: &[String]) {
    let Some((leaf, parent)) = path.split_last() else {
        return;
    };
    if let Some(scope) = parent_fields_mut(fields, parent)
        && let Some(index) = scope.iter().position(|field| field.name == *leaf)
    {
        scope.remove(index);
    }
}

/// Builds the schema commands for the selected plan items against a scratch
/// project (validating candidate schemas and records), returning one
/// [`Command::Schema`] per changed table. Nothing in `project` is modified.
pub fn build_commands(
    project: &Project,
    plan: &SchemaUpdatePlan,
    selected: &[bool],
) -> Result<Vec<Command>, SchemaUpdateError> {
    let mut scratch = project.clone();
    let mut refs = RefIndex::build(&scratch);
    let mut commands = Vec::new();
    let grouped = plan.grouped();
    for (table, entries) in grouped {
        let Some(mut candidate) = scratch.schema(table).cloned() else {
            continue;
        };
        let mut any = false;
        for (index, item) in entries {
            if !selected.get(index).copied().unwrap_or(false) {
                continue;
            }
            apply_op(&mut candidate, &item.op).map_err(|message| SchemaUpdateError::Schema {
                table: table.to_owned(),
                source: SchemaEditError::InvalidFieldName(message),
            })?;
            any = true;
        }
        if !any {
            continue;
        }
        let command =
            SchemaCommand::update_from_preset(&scratch, table, candidate).map_err(|source| {
                SchemaUpdateError::Schema {
                    table: table.to_owned(),
                    source,
                }
            })?;
        command
            .apply(&mut scratch, &mut refs)
            .map_err(|source| SchemaUpdateError::Schema {
                table: table.to_owned(),
                source,
            })?;
        commands.push(Command::Schema(Box::new(command)));
    }
    Ok(commands)
}

/// Applies selected plan items to `project` (through the M5 schema commands),
/// returning the applied commands for undo/redo.
pub fn apply_plan(
    project: &mut Project,
    refs: &mut RefIndex,
    plan: &SchemaUpdatePlan,
    selected: &[bool],
) -> Result<Vec<Command>, SchemaUpdateError> {
    let commands = build_commands(project, plan, selected)?;
    if commands.is_empty() {
        return Ok(commands);
    }
    let composite = Command::Composite(commands.clone());
    composite
        .apply(project, refs)
        .map_err(|error| SchemaUpdateError::Schema {
            table: "project".to_owned(),
            source: SchemaEditError::InvalidFieldName(error.to_string()),
        })?;
    Ok(commands)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{NativeFs, Project};
    use crate::record::{Value, default_record};

    fn project_missing_item_attrs() -> Project {
        let mut project =
            Project::from_preset("0.3.x", "Schema Update Test", "0.3.x").expect("preset");
        let mut items = project.schema("items").expect("items schema").clone();
        if let Some(def) = items.enums.get_mut("ItemType") {
            def.attrs.clear();
        }
        let source = items.to_toml().into_bytes();
        project.schemas.insert("items".to_owned(), items);
        project.schema_files.insert("items".to_owned(), source);
        project
    }

    #[test]
    fn canonical_schemas_match_their_preset_even_after_reparsing_spans() {
        let known = [
            "items",
            "npcs",
            "spells",
            "classes",
            "shops",
            "skill_masters",
            "drops",
            "inns",
            "talk",
            "maps",
            "quests",
        ];
        for preset in presets::preset_names() {
            let mut project =
                Project::from_preset(preset, "Canonical Schema Plan", preset).expect("preset");
            let names: Vec<String> = project.schemas.keys().cloned().collect();
            for table in &names {
                let canonical = project.schema(table).expect("schema").to_toml();
                let owner = project
                    .schema(table)
                    .and_then(|schema| schema.attach_to.as_ref())
                    .map(|attachment| attachment.table.clone());
                let reparsed = match owner.as_deref().and_then(|owner| project.schema(owner)) {
                    Some(owner_schema) => Schema::parse_with_owner(
                        &format!("schema/{table}.toml"),
                        &canonical,
                        &known,
                        owner_schema,
                    ),
                    None => Schema::parse(&format!("schema/{table}.toml"), &canonical, &known),
                }
                .expect("canonical schema reparses");
                project.schemas.insert(table.clone(), reparsed);
            }
            let plan = plan(&project, preset).expect("plan");
            assert!(
                plan.items.is_empty(),
                "canonical {preset} schemas have no pending changes: {:?}",
                plan.items
            );
        }
    }

    #[test]
    fn fresh_preset_project_has_no_pending_changes() {
        for preset in presets::preset_names() {
            let temp = std::env::temp_dir().join(format!(
                "eostudio-schema-update-fresh-{preset}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&temp);
            let root = temp.to_string_lossy().into_owned();
            let mut project =
                Project::from_preset(preset, "Fresh Preset Project", preset).expect("preset");
            project.save(&NativeFs, &root).expect("save");
            let loaded = Project::load(&NativeFs, &root).expect("load");
            let plan = plan(&loaded, preset).expect("plan");
            assert!(
                plan.items.is_empty(),
                "fresh {preset} project has no pending changes: {:?}",
                plan.items
            );
            let _ = std::fs::remove_dir_all(&temp);
        }
    }

    #[test]
    fn plan_lists_item_type_attributes_and_flags_as_additive() {
        let project = project_missing_item_attrs();
        let plan = plan(&project, "0.3.x").expect("plan");
        let attrs: Vec<_> = plan
            .items
            .iter()
            .filter(|item| item.table == "items" && item.category == "Attributes")
            .collect();
        assert!(
            attrs.len() >= 10,
            "expected item type attributes in plan: {attrs:?}"
        );
        assert!(
            attrs
                .iter()
                .all(|item| item.additive && item.warning.is_none())
        );
        assert!(
            attrs
                .iter()
                .any(|item| item.description.contains("equip_slot"))
        );
        assert!(
            plan.items.iter().all(|item| item.category == "Attributes"
                || item.additive
                || item.warning.is_some())
        );
        let selection = plan.default_selection();
        assert!(
            plan.items
                .iter()
                .zip(selection.iter())
                .all(|(item, selected)| *selected == item.additive)
        );
    }

    #[test]
    fn apply_default_selection_adds_attrs_and_commands_revert() {
        let mut project = project_missing_item_attrs();
        let plan = plan(&project, "0.3.x").expect("plan");
        let selection = plan.default_selection();
        let mut refs = RefIndex::build(&project);
        let commands = apply_plan(&mut project, &mut refs, &plan, &selection).expect("apply");
        assert!(!commands.is_empty());
        let after = project.schema("items").expect("items schema");
        let target = presets::load_table("0.3.x", "items").expect("preset items");
        assert_eq!(after.to_toml(), target.to_toml());
        for command in commands.iter().rev() {
            command
                .revert(&mut project, &mut refs)
                .expect("revert schema update");
        }
        assert!(
            project
                .schema("items")
                .expect("items schema")
                .enum_def("ItemType")
                .expect("enum")
                .attrs
                .is_empty()
        );
    }

    #[test]
    fn destructive_removal_is_unchecked_with_warning_and_validation_reports_failures() {
        let mut project = Project::from_preset("0.3.x", "Legacy", "0.3.x").expect("preset");
        let mut items = project.schema("items").expect("items schema").clone();
        items
            .enums
            .get_mut("ItemType")
            .expect("ItemType")
            .values
            .insert("LegacyOnly".to_owned(), 99);
        let schema = items.clone();
        project.schemas.insert("items".to_owned(), items);
        let mut record = default_record(&schema);
        record.insert("name".to_owned(), Value::Str("Old Relic".to_owned()));
        record.insert("type".to_owned(), Value::Enum("LegacyOnly".to_owned()));
        let key = crate::keys::Key::new("old_relic").expect("key");
        project.insert_record("items", key.clone(), record);

        let plan = plan(&project, "0.3.x").expect("plan");
        let remove = plan
            .items
            .iter()
            .find(|item| item.description.contains("Remove value `LegacyOnly`"))
            .expect("remove enum value item");
        assert!(!remove.additive);
        assert!(remove.warning.is_some());
        assert!(!plan.default_selection()[plan_item_index(&plan, remove)]);

        let selected: Vec<bool> = plan.items.iter().map(|_| true).collect();
        let error = build_commands(&project, &plan, &selected).expect_err("record fails check");
        let text = error.to_string();
        assert!(
            text.contains("old_relic") && text.contains("LegacyOnly"),
            "failure names the record and value: {text}"
        );
        // Nothing changed in the real project.
        assert!(
            project
                .schema("items")
                .unwrap()
                .enum_def("ItemType")
                .unwrap()
                .values
                .contains_key("LegacyOnly")
        );
    }

    fn plan_item_index(plan: &SchemaUpdatePlan, item: &SchemaUpdateItem) -> usize {
        plan.items
            .iter()
            .position(|candidate| candidate == item)
            .expect("item in plan")
    }

    #[test]
    fn adding_field_fills_existing_records_and_validates_layouts() {
        let mut project = project_missing_item_attrs();
        let mut items = project.schema("items").expect("items schema").clone();
        items.fields.retain(|field| field.name != "weight");
        fn remove_layout(items: &mut Vec<LayoutItem>) {
            items.retain(|item| item.field.as_deref() != Some("weight"));
            for item in items.iter_mut() {
                if let crate::schema::Encoding::Array { items, .. }
                | crate::schema::Encoding::Struct { items } = &mut item.encoding
                {
                    remove_layout(items);
                }
            }
        }
        if let Some(layout) = items.layouts.get_mut("vanilla") {
            let mut layout_items = layout.items.clone();
            remove_layout(&mut layout_items);
            layout.items = layout_items;
        }
        project.schemas.insert("items".to_owned(), items);
        let mut record = default_record(project.schema("items").unwrap());
        record.insert("name".to_owned(), Value::Str("Blade".to_owned()));
        let key = crate::keys::Key::new("blade").expect("key");
        project.insert_record("items", key.clone(), record);

        let plan = plan(&project, "0.3.x").expect("plan");
        assert!(
            plan.items
                .iter()
                .any(|item| item.description == "Add field `weight`" && item.additive)
        );
        let selection = plan.default_selection();
        let mut refs = RefIndex::build(&project);
        apply_plan(&mut project, &mut refs, &plan, &selection).expect("apply");
        assert!(project.schema("items").unwrap().field("weight").is_some());
        let record = &project.tables["items"][&key];
        assert_eq!(record.get("weight"), Some(&Value::Int(0)));
    }

    #[test]
    fn plan_saves_and_reloads_through_project_toml() {
        let temp = std::env::temp_dir().join(format!(
            "eostudio-schema-update-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&temp);
        let root = temp.to_string_lossy().into_owned();
        let mut project = project_missing_item_attrs();
        project.save(&NativeFs, &root).expect("save");
        let loaded = Project::load(&NativeFs, &root).expect("load");
        let plan = plan(&loaded, "0.3.x").expect("plan");
        assert!(plan.items.iter().any(|item| item.category == "Attributes"));
        let _ = std::fs::remove_dir_all(&temp);
    }
}
