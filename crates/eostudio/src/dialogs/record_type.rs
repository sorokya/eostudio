//! New Record Type and Remove Record Type dialogs for custom schema tables.

use bevel::{
    Anchors, BorderStyle, Button, CheckBox, ColorRole, ComboBox, ComboStyle, Edit, FormId, Handle,
    Label, ModalResult, Ui,
};
use eostudio_core::project::Project;
use eostudio_core::schema::{
    BuildKind, EditorHints, Field, FieldType, Header, HeaderItem, HeaderRole, ICON_NAMES, Layout,
    LayoutItem, LayoutKind, Role, ScalarEncoding, Schema,
};
use indexmap::IndexMap;

use crate::msg::{Msg, TreeMsg};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Numbering {
    Positional,
    Stored,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct NewRecordTypeDialog {
    pub form: FormId,
    pub name_edit: Handle<Edit<Msg>>,
    pub singular_edit: Handle<Edit<Msg>>,
    pub icon_combo: Handle<ComboBox<Msg>>,
    pub start_combo: Handle<ComboBox<Msg>>,
    pub file_edit: Handle<Edit<Msg>>,
    pub build_checks: [Handle<CheckBox<Msg>>; 5],
    pub numbering_combo: Handle<ComboBox<Msg>>,
    pub ok: Handle<Button<Msg>>,
    pub error: Handle<Label>,
    pub icon_names: Vec<&'static str>,
    pub start_tables: Vec<Option<String>>,
    pub name: String,
    pub singular: String,
    pub singular_touched: bool,
    pub icon_value: String,
    pub start_from: Option<String>,
    pub file: String,
    pub builds: [bool; 5],
    pub numbering: Numbering,
    pub file_touched: bool,
}

#[derive(Debug, Clone)]
pub struct NewRecordTypeData {
    pub table: String,
    pub label: String,
    pub singular: String,
    pub icon: String,
    pub start_from: Option<String>,
    pub file: String,
    pub builds: Vec<BuildKind>,
    pub numbering: Numbering,
}

impl NewRecordTypeDialog {
    pub fn data(&self) -> Result<NewRecordTypeData, String> {
        let display = self.name.trim().to_owned();
        if display.is_empty() {
            return Err("Enter a name for the record type.".to_owned());
        }
        let table = slugify(&display);
        if table.is_empty() {
            return Err("Enter a name using letters or numbers.".to_owned());
        }
        let singular = self.singular.trim().to_owned();
        if singular.is_empty() {
            return Err("Enter the name of one record.".to_owned());
        }
        let file = self.file.trim().to_owned();
        if file.is_empty() {
            return Err("Enter a file name, for example pub/pets001.epf.".to_owned());
        }
        let mut builds = Vec::new();
        for (index, build) in BuildKind::ALL.iter().enumerate() {
            if self.builds[index] {
                builds.push(*build);
            }
        }
        if builds.is_empty() {
            return Err("Choose at least one build for the file.".to_owned());
        }
        Ok(NewRecordTypeData {
            table,
            label: display,
            singular,
            icon: self.icon_value.clone(),
            start_from: self.start_from.clone(),
            file,
            builds,
            numbering: self.numbering,
        })
    }

    pub fn set_name(&mut self, ui: &mut Ui<Msg>, text: String) {
        self.name = text;
        if !self.singular_touched {
            self.singular = suggest_singular(&self.name);
            if ui[self.singular_edit].text() != self.singular {
                ui[self.singular_edit].set_text(self.singular.clone());
            }
        }
        if !self.file_touched {
            let slug = slugify(&self.name);
            self.file = if slug.is_empty() {
                String::new()
            } else {
                format!("pub/{slug}001.epf")
            };
            if ui[self.file_edit].text() != self.file {
                ui[self.file_edit].set_text(self.file.clone());
            }
        }
    }

    pub fn set_error(&self, ui: &mut Ui<Msg>, message: &str) {
        ui[self.error].set_caption(message);
    }
}

fn slugify(text: &str) -> String {
    let mut out = String::new();
    let mut last_underscore = true;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_underscore = false;
        } else if !last_underscore && !out.is_empty() {
            out.push('_');
            last_underscore = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    out
}

/// A simple singular suggestion from a plural display name (`Pets` -> `Pet`).
pub fn suggest_singular(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_lowercase();
    let singular = if let Some(base) = lower.strip_suffix("ies").filter(|base| !base.is_empty()) {
        format!("{base}y")
    } else if lower.ends_with("sses") || lower.ends_with("ches") || lower.ends_with("shes") {
        lower[..lower.len() - 2].to_owned()
    } else if lower.ends_with('s') && !lower.ends_with("ss") {
        lower[..lower.len() - 1].to_owned()
    } else {
        lower
    };
    let mut chars = singular.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().collect::<String>();
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

fn icon_display_name(name: &str) -> String {
    let mut out = String::new();
    for (index, word) in name.split('_').enumerate() {
        if index > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

/// Icons that make sense as a record-type picture in the project tree.
const RECORD_ICON_NAMES: &[&str] = &[
    "items",
    "npcs",
    "spells",
    "classes",
    "shops",
    "inns",
    "skill_masters",
    "drops",
    "talk",
    "maps",
    "quests",
    "graphics",
    "strings",
    "help_pages",
    "schemas",
    "formulas",
    "interface",
    "default",
];

pub fn icons_for_combo() -> Vec<&'static str> {
    icons_for_combo_with_current(None)
}

/// Record-type icons, plus `current` when a hand-written schema uses an icon
/// outside the usual record pictures so its existing value stays selectable.
pub fn icons_for_combo_with_current(current: Option<&str>) -> Vec<&'static str> {
    let mut names: Vec<&'static str> = RECORD_ICON_NAMES
        .iter()
        .copied()
        .filter(|name| ICON_NAMES.contains(name))
        .collect();
    if let Some(current) = current
        && let Some(name) = ICON_NAMES.iter().copied().find(|name| *name == current)
        && !names.contains(&name)
    {
        names.push(name);
    }
    names.sort_by_key(|name| icon_display_name(name));
    names
}

pub fn icon_images(names: &[&str]) -> Vec<Option<bevel::Image>> {
    names
        .iter()
        .map(|name| eostudio::table_icons::icon_for_name(name).map(eostudio::icons::image))
        .collect()
}

pub fn icon_display_label(name: &str) -> String {
    icon_display_name(name)
}

pub fn show_new_record_type_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
) -> NewRecordTypeDialog {
    let width = 660;
    let height = 382;
    let mut form = ui
        .form()
        .caption("New Record Type")
        .client_size(width, height)
        .border(BorderStyle::ResizableDialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Tree(TreeMsg::NewRecordTypeResult(result)));

    form.add(
        Label::new("Name:")
            .show_accel_char(false)
            .bounds(14, 14, 130, 14),
    );
    let name_edit = form.add(
        Edit::new("")
            .with_accessible_name("Record type name")
            .with_hint("Shown in the project tree, for example Pets")
            .bounds(148, 10, 390, 21)
            .on_change(|text| Msg::Tree(TreeMsg::NewRecordTypeName(text))),
    );
    form.add(
        Label::new("One of them:")
            .show_accel_char(false)
            .bounds(14, 44, 130, 14),
    );
    let singular_edit = form.add(
        Edit::new("")
            .with_accessible_name("One of them")
            .with_hint("Name of one record, for example Pet")
            .bounds(148, 40, 220, 21)
            .on_change(|text| Msg::Tree(TreeMsg::NewRecordTypeSingular(text))),
    );
    form.add(
        Label::new("Icon:")
            .show_accel_char(false)
            .bounds(14, 74, 130, 14),
    );
    let icons = icons_for_combo();
    let default_icon = icons.iter().position(|name| *name == "items").unwrap_or(0);
    let default_icon_name = icons
        .get(default_icon)
        .copied()
        .unwrap_or("default")
        .to_owned();
    let icon_combo = form.add(
        ComboBox::new()
            .with_accessible_name("Icon")
            .style(ComboStyle::DropDownList)
            .with_hint("Picture shown in the project tree")
            .items(icons.iter().map(|name| icon_display_name(name)))
            .row_images(icon_images(&icons))
            .with_selected(default_icon)
            .bounds(148, 70, 220, 21)
            .on_change(|row| Msg::Tree(TreeMsg::NewRecordTypeIcon(row.unwrap_or(0)))),
    );
    form.add(
        Label::new("Start from:")
            .show_accel_char(false)
            .bounds(14, 104, 130, 14),
    );
    let mut start_names: Vec<String> = vec!["Empty".to_owned()];
    let mut start_tables: Vec<Option<String>> = vec![None];
    for (table, schema) in &project.schemas {
        if table == "maps" || schema.attach_to.is_some() || schema.strings.is_some() {
            continue;
        }
        start_names.push(crate::display::table_title_in(Some(project), table));
        start_tables.push(Some(table.clone()));
    }
    let start_combo = form.add(
        ComboBox::new()
            .with_accessible_name("Start from")
            .style(ComboStyle::DropDownList)
            .with_hint("Start with empty fields or copy the fields of an existing table")
            .items(start_names)
            .with_selected(0)
            .bounds(148, 100, 220, 21)
            .on_change(|row| Msg::Tree(TreeMsg::NewRecordTypeStart(row.unwrap_or(0)))),
    );
    form.add(
        Label::new("File name:")
            .show_accel_char(false)
            .bounds(14, 134, 130, 14),
    );
    let file_edit = form.add(
        Edit::new("")
            .with_accessible_name("File name")
            .with_hint("Project-relative file path, for example pub/pets001.epf")
            .bounds(148, 130, 390, 21)
            .on_change(|text| Msg::Tree(TreeMsg::NewRecordTypeFile(text))),
    );
    form.add(
        Label::new("Builds:")
            .show_accel_char(false)
            .bounds(14, 168, 130, 14),
    );
    let mut build_checks = Vec::new();
    for (index, title) in ["Server", "Client", "EOSERV", "Deep", "REOSERV"]
        .into_iter()
        .enumerate()
    {
        let check = form.add(
            CheckBox::new(title)
                .with_accessible_name(title)
                .checked(true)
                .bounds(148 + index as i32 * 98, 164, 94, 17)
                .on_change(move |on| Msg::Tree(TreeMsg::NewRecordTypeBuild(index, on))),
        );
        build_checks.push(check);
    }
    let build_checks: [Handle<CheckBox<Msg>>; 5] =
        build_checks.try_into().expect("five build checks");
    form.add(
        Label::new("Numbering:")
            .show_accel_char(false)
            .bounds(14, 198, 130, 14),
    );
    let numbering_combo = form.add(
        ComboBox::new()
            .with_accessible_name("Numbering")
            .style(ComboStyle::DropDownList)
            .with_hint("How records are numbered in the file")
            .items(["By position in the file", "Number stored in each record"])
            .with_selected(0)
            .bounds(148, 194, 250, 21)
            .on_change(|row| Msg::Tree(TreeMsg::NewRecordTypeNumbering(row.unwrap_or(0)))),
    );
    let error = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 230, width - 28, 48),
    );
    form.add(
        Label::new(
            "The new table gets a name field. You can add more fields, change its file and \
             builds, or rename it later in the schema editor.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .text_color(ColorRole::GrayText)
        .bounds(14, 282, width - 28, 40),
    );
    let ok = form.add(
        Button::new("&OK")
            .default(true)
            .bounds(width - 14 - 75 - 8 - 78, height - 35, 75, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM)
            .on_click(Msg::Tree(TreeMsg::NewRecordTypeResult(ModalResult::Ok))),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 35, 78, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    form.ui().focus(name_edit);
    NewRecordTypeDialog {
        form: form.id(),
        name_edit,
        singular_edit,
        icon_combo,
        start_combo,
        file_edit,
        build_checks,
        numbering_combo,
        ok,
        error,
        icon_names: icons,
        start_tables,
        name: String::new(),
        singular: String::new(),
        singular_touched: false,
        icon_value: default_icon_name,
        start_from: None,
        file: String::new(),
        builds: [true; 5],
        numbering: Numbering::Positional,
        file_touched: false,
    }
}

fn name_field() -> Field {
    Field {
        name: "name".to_owned(),
        ty: FieldType::String { max_length: 252 },
        reserved: false,
        roles: vec![Role::Name],
        reference: None,
        element_reference: None,
        hints: EditorHints {
            label: Some("Name".to_owned()),
            group: Some("General".to_owned()),
            tab: Some("Header".to_owned()),
            order: Some(1),
            ..EditorHints::default()
        },
        default: Some(eostudio_core::schema::DefaultValue::String(String::new())),
        span: None,
    }
}

fn id_field() -> Field {
    Field {
        name: "id".to_owned(),
        ty: FieldType::Int {
            min: 0,
            max: 64_008,
        },
        reserved: false,
        roles: vec![Role::Id],
        reference: None,
        element_reference: None,
        hints: EditorHints {
            label: Some("Number".to_owned()),
            group: Some("General".to_owned()),
            order: Some(1),
            ..EditorHints::default()
        },
        default: Some(eostudio_core::schema::DefaultValue::Int(0)),
        span: None,
    }
}

fn simple_layout(table: &str, stored_id: bool) -> Layout {
    let magic: String = table
        .chars()
        .filter(|ch| ch.is_ascii_alphabetic())
        .take(3)
        .collect::<String>()
        .to_ascii_uppercase();
    let magic = if magic.len() < 3 {
        format!("{magic:_<3}").chars().take(3).collect()
    } else {
        magic
    };
    let mut items = Vec::new();
    if stored_id {
        items.push(LayoutItem {
            field: Some("id".to_owned()),
            encoding: eostudio_core::schema::Encoding::Short,
            span: None,
        });
    }
    items.push(LayoutItem {
        field: None,
        encoding: eostudio_core::schema::Encoding::Length {
            name: "name_length".to_owned(),
            encoding: ScalarEncoding::Char,
        },
        span: None,
    });
    items.push(LayoutItem {
        field: Some("name".to_owned()),
        encoding: eostudio_core::schema::Encoding::String {
            length: eostudio_core::schema::StringLength::Length("name_length".to_owned()),
        },
        span: None,
    });
    Layout {
        kind: LayoutKind::Records,
        file: None,
        split: None,
        builds: None,
        eof: false,
        header: Header {
            magic: Some(magic),
            items: vec![
                HeaderItem {
                    name: Some("checksum_1".to_owned()),
                    role: HeaderRole::Checksum,
                    encoding: ScalarEncoding::Short,
                },
                HeaderItem {
                    name: Some("checksum_2".to_owned()),
                    role: HeaderRole::Checksum,
                    encoding: ScalarEncoding::Short,
                },
                HeaderItem {
                    name: Some("record_count".to_owned()),
                    role: HeaderRole::RecordCount,
                    encoding: ScalarEncoding::Short,
                },
                HeaderItem {
                    name: Some("version".to_owned()),
                    role: HeaderRole::Version,
                    encoding: ScalarEncoding::Char,
                },
            ],
            fields: Vec::new(),
        },
        items,
        encodings: IndexMap::new(),
        file_span: None,
        split_span: None,
        builds_span: None,
    }
}

fn built_in_clash_label(project: &Project, description: &str) -> String {
    description
        .strip_prefix("the built-in `")
        .and_then(|rest| rest.strip_suffix("` file"))
        .map(|table| {
            format!(
                "the built-in {} file",
                crate::display::table_title_in(Some(project), table)
            )
        })
        .unwrap_or_else(|| description.to_owned())
}

/// Builds the schema and canonical source for a new record type.
pub fn build_record_type_schema(
    project: &Project,
    data: &NewRecordTypeData,
) -> Result<(Schema, String), String> {
    eostudio_core::schema::validate_file_path(&data.file)?;
    if let Some(with) = eostudio_core::schema::built_in_file_clash(&data.table, &data.file) {
        let with = built_in_clash_label(project, &with);
        return Err(format!("This file clashes with {with}."));
    }
    if project.schemas.contains_key(&data.table) || project.tables.contains_key(&data.table) {
        return Err(format!(
            "A record type named {} already exists.",
            data.label
        ));
    }
    let mut schema = match data.start_from.as_deref() {
        Some(source_table) => {
            let base = project
                .schema(source_table)
                .cloned()
                .ok_or_else(|| "The chosen table no longer exists.".to_owned())?;
            let mut schema = base;
            schema.table = data.table.clone();
            schema.label = Some(data.label.clone());
            schema.singular = Some(data.singular.clone());
            schema.icon = Some(data.icon.clone());
            schema.description = None;
            schema.attach_to = None;
            schema.map = None;
            schema.strings = None;
            schema.warnings.clear();
            if let Some(name) = schema
                .fields
                .iter_mut()
                .find(|field| field.role(&Role::Name))
            {
                name.hints.tab = Some("Header".to_owned());
                name.hints.order = Some(1);
            } else {
                schema.fields.insert(0, name_field());
            }
            if data.numbering == Numbering::Stored && schema.id_field().is_none() {
                schema.fields.insert(0, id_field());
                if let Some(layout) = schema.layouts.get_mut("vanilla") {
                    layout.items.insert(
                        0,
                        LayoutItem {
                            field: Some("id".to_owned()),
                            encoding: eostudio_core::schema::Encoding::Short,
                            span: None,
                        },
                    );
                }
            }
            if data.numbering == Numbering::Positional {
                for field in &mut schema.fields {
                    field.roles.retain(|role| *role != Role::Id);
                }
            }
            schema
        }
        None => {
            let mut fields = Vec::new();
            if data.numbering == Numbering::Stored {
                fields.push(id_field());
            }
            fields.push(name_field());
            Schema {
                table: data.table.clone(),
                description: None,
                label: Some(data.label.clone()),
                singular: Some(data.singular.clone()),
                icon: Some(data.icon.clone()),
                attach_to: None,
                enums: IndexMap::new(),
                fields,
                groups: IndexMap::new(),
                layouts: IndexMap::new(),
                map: None,
                strings: None,
                warnings: Vec::new(),
            }
        }
    };
    if schema.layouts.is_empty() {
        schema.layouts.insert(
            "vanilla".to_owned(),
            simple_layout(&data.table, data.numbering == Numbering::Stored),
        );
    }
    let keep = if schema.layouts.contains_key("vanilla") {
        Some("vanilla".to_owned())
    } else {
        schema.layouts.keys().next().cloned()
    };
    if let Some(keep) = &keep
        && let Some(layout) = schema.layouts.get_mut(keep)
    {
        layout.file = Some(data.file.clone());
        layout.split = None;
        layout.builds = Some(data.builds.clone());
    }
    // Keep one layout: other formats' files would also clash unless given files.
    if let Some(keep) = keep {
        schema.layouts.retain(|name, _| name == &keep);
    }
    let source = schema.to_toml();
    let mut known: Vec<String> = project.schemas.keys().cloned().collect();
    known.push(data.table.clone());
    known.push("maps".to_owned());
    known.push("quests".to_owned());
    let known_refs: Vec<&str> = known.iter().map(String::as_str).collect();
    let file = format!("schema/{}.toml", data.table);
    let parsed = Schema::parse(&file, &source, &known_refs).map_err(|errors| errors.to_string())?;
    // Cross-table file clash validation with the candidate last.
    let mut file_names = Vec::new();
    let mut sources = Vec::new();
    let mut schemas = Vec::new();
    let mut tables = Vec::new();
    for (table, existing) in &project.schemas {
        let existing_source = project
            .schema_files
            .get(table)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .map(str::to_owned)
            .unwrap_or_else(|| existing.to_toml());
        tables.push(table.clone());
        schemas.push(existing.clone());
        sources.push(existing_source);
        file_names.push(format!("schema/{table}.toml"));
    }
    tables.push(data.table.clone());
    schemas.push(parsed.clone());
    sources.push(source.clone());
    file_names.push(file);
    let entries: Vec<(&str, &Schema, &str, &str)> = tables
        .iter()
        .enumerate()
        .map(|(index, table)| {
            (
                table.as_str(),
                &schemas[index],
                sources[index].as_str(),
                file_names[index].as_str(),
            )
        })
        .collect();
    let errors = eostudio_core::schema::validate_schema_files(&entries);
    if !errors.is_empty() {
        return Err(errors
            .iter()
            .map(|error| error.to_string())
            .collect::<Vec<_>>()
            .join("\n"));
    }
    Ok((parsed, source))
}

/// Shows the confirmation dialog before removing a record type.
#[allow(dead_code)]
pub struct RemoveRecordTypeDialog {
    pub form: FormId,
}

pub fn show_remove_record_type_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    table: &str,
) -> Option<RemoveRecordTypeDialog> {
    let schema = project.schema(table)?.clone();
    let label = crate::display::table_title_in(Some(project), table);
    let noun = crate::display::table_singular_noun_in(Some(project), table);
    let record_count = project.tables.get(table).map_or(0, |records| records.len());
    let attached_count = project
        .attached
        .get(table)
        .map_or(0, |owners| owners.values().map(Vec::len).sum());
    let total = record_count + attached_count;
    let refs = eostudio_core::index::RefIndex::build(project);
    let mut references: Vec<String> = Vec::new();
    if let Some(records) = project.tables.get(table) {
        for key in records.keys() {
            for site in refs.refs_to(table, key) {
                let source = match &site.source {
                    eostudio_core::index::Source::Record {
                        table: source_table,
                        key: source_key,
                    } => format!(
                        "{} {}",
                        crate::display::table_singular_title_in(Some(project), source_table),
                        crate::display::record_name(project, source_table, source_key)
                    ),
                    eostudio_core::index::Source::Attached {
                        owner_table,
                        owner_key,
                        ..
                    } => format!(
                        "{} {}",
                        crate::display::table_singular_title_in(Some(project), owner_table),
                        crate::display::record_name(project, owner_table, owner_key)
                    ),
                    eostudio_core::index::Source::Map { key, .. } => {
                        format!("Map {}", crate::display::map_name(project, key))
                    }
                    eostudio_core::index::Source::Quest { key } => {
                        format!("Quest {}", crate::display::quest_name(project, key))
                    }
                };
                let text = format!(
                    "{source} \u{2014} {}",
                    crate::display::field_path_label(
                        project.schema(match &site.source {
                            eostudio_core::index::Source::Record { table, .. } => table,
                            eostudio_core::index::Source::Attached { table, .. } => table,
                            _ => table,
                        }),
                        site.path.as_str()
                    )
                );
                if !references.contains(&text) {
                    references.push(text);
                }
            }
        }
    }
    let width = 560;
    let height = (250 + references.len().min(8) as i32 * 20).clamp(290, 430);
    let warning_icon = bevel::MessageIcon::Warning
        .image()
        .unwrap_or_else(|| eostudio::icons::image(eostudio::icons::Icon::Warning));
    let table_key = table.to_owned();
    let mut form = ui
        .form()
        .caption("Remove Record Type")
        .client_size(width, height)
        .border(BorderStyle::ResizableDialog)
        .modal(owner)
        .centered()
        .on_result(move |result| {
            Msg::Tree(TreeMsg::RemoveRecordTypeResult {
                table: table_key.clone(),
                result,
            })
        });
    form.add(
        Label::new(format!("Remove {label}?"))
            .show_accel_char(false)
            .bold(true)
            .image(warning_icon)
            .bounds(14, 12, width - 28, 28),
    );
    let count_text = if total == 1 {
        format!("1 {noun} record")
    } else {
        format!("{total} {noun} records")
    };
    let references_text = if references.is_empty() {
        "Nothing refers to them.".to_owned()
    } else if references.len() == 1 {
        "1 place refers to them and will point to a missing record.".to_owned()
    } else {
        format!(
            "{} places refer to them and will point to missing records.",
            references.len()
        )
    };
    form.add(
        Label::new(format!(
            "This removes the {label} record type, its schema and {count_text}. {references_text} \
             Nothing else is deleted. You can undo this."
        ))
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(14, 46, width - 28, 58),
    );
    form.add(
        Label::new(format!("References ({})", references.len()))
            .show_accel_char(false)
            .bounds(14, 108, width - 28, 14),
    );
    let list_h = height - 168;
    let scroll = form.add(bevel::ScrollBox::new().bounds(14, 126, width - 28, list_h));
    if references.is_empty() {
        form.add_to(
            scroll,
            Label::new("No references.")
                .show_accel_char(false)
                .bounds(4, 4, width - 44, 14),
        );
    } else {
        let mut y = 4i32;
        for caption in references.iter().take(40) {
            form.add_to(
                scroll,
                Label::new(caption)
                    .show_accel_char(false)
                    .bounds(4, y, width - 44, 18),
            );
            y += 20;
        }
    }
    form.add(
        Button::new("&Remove")
            .modal_result(ModalResult::Ok)
            .bounds(width - 14 - 84 - 8 - 78, height - 35, 84, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    let cancel = form.add(
        Button::new("Cancel")
            .default(true)
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 35, 78, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    form.ui().focus(cancel);
    let _ = schema;
    Some(RemoveRecordTypeDialog { form: form.id() })
}
