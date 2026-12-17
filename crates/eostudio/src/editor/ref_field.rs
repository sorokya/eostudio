//! Reference fields and the reusable record picker (M3 A5).
//!
//! A `RefField` composes a `LinkLabel` with the target's 16×16 icon (no raw
//! numeric id in the caption; the id lives in the link tooltip only) and a
//! drop button. A transparent focusable `Canvas` behind the
//! controls receives Tab focus and turns Alt+Down or a typed character into a
//! picker request because `LinkLabel` has no key hook; the name remains a real
//! `LinkLabel` for click and Enter. Broken references use a red `Label`
//! (`ColorRole::ErrorText`) with "pick a record" and "clear" quick-fix links.
//!
//! `RecordPicker` owns the form's single `PickList` and builds rows for any
//! table from arbitrary form-client rectangles, so Grid ref cells can reuse it
//! later. Picking emits an edit through the normal per-document undo stack.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use bevel::{
    Button, Canvas, ColorRole, Handle, Image, Key as BevelKey, Label, LinkLabel, PickList, PickRow,
    Point, Rect, Ui,
};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{GfxFsSource, ThumbConfig, ThumbKey, ThumbService, ThumbSize, record_icon};
use eostudio_core::combat::{EquipSlotKind, SpellStats};
use eostudio_core::edit::{self, FieldPath, RecordRef};
use eostudio_core::keys::Key;
use eostudio_core::project::{Fs, NativeFs, Project};
use eostudio_core::record::{RefValue, Value};
use eostudio_core::schema::{FieldLookup, FieldRef, Role};

use crate::app::App;
use crate::documents::{DocKey, Document};
use crate::editor::record::{self, FieldBinding};
use crate::msg::{EditorMsg, FormulaPick, Msg, RefMsg, SimMsg};
use crate::shell::status;

const ROW_HEIGHT: i32 = 21;
const DROP_WIDTH: i32 = 22;
const BROKEN_TEXT_WIDTH: i32 = 108;
const PICK_FIX_X: i32 = 132;
const CLEAR_FIX_X: i32 = 212;

/// Where a reference field reads its current model path. Dynamic paths follow a
/// master-detail selection (for example a skill master's selected skill row).
#[derive(Clone)]
pub enum RefPath {
    Fixed(FieldPath),
    Dynamic(Rc<dyn Fn() -> FieldPath>),
}

impl RefPath {
    pub fn current(&self) -> FieldPath {
        match self {
            Self::Fixed(path) => path.clone(),
            Self::Dynamic(path) => path(),
        }
    }
}

/// How the shared picker stores a picked row: as a project reference key or as
/// a numeric id (primitive list elements with a schema element `ref`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerValueKind {
    Reference,
    IntId {
        table: String,
    },
    /// A filtered table lookup written as a plain integer value (for example
    /// a Key item's `spec1` key number). `apply_all` is set by map forms
    /// where one picker edits every record of an entity stack (a chest key).
    Lookup {
        apply_all: bool,
    },
}

/// A case-driven reference presentation override. `table` names the table to
/// pick from; `int_id` means the underlying field is a plain integer id (the
/// value stays `Value::Int` after picking). With no override the field falls
/// back to the core reference metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RefPresentation {
    pub table: Option<String>,
    pub int_id: bool,
}

/// The widgets bound to one generated form's reference field.
#[derive(Debug, Clone)]
pub struct RefField {
    /// The field's Tab stop: a transparent Canvas that receives Alt+Down and typing.
    pub focus: Handle<Canvas<Msg>>,
    /// The target's name as a clickable link carrying the target's icon (or a
    /// generic table icon while loading).
    pub link: Handle<LinkLabel<Msg>>,
    /// "(none)" or the short disabled reason, with the same icon.
    pub none: Handle<Label>,
    /// Retained hidden label handle (the numeric id lives in the link tooltip
    /// only and is never drawn as a text suffix).
    pub id: Handle<Label>,
    /// The small drop button.
    pub drop: Handle<Button<Msg>>,
    /// Red broken-reference text, with the same icon.
    pub broken: Handle<Label>,
    /// Quick fix "pick a record".
    pub pick_fix: Handle<LinkLabel<Msg>>,
    /// Quick fix "clear".
    pub clear_fix: Handle<LinkLabel<Msg>>,
    /// The field's help text, kept so the link tooltip can append the id.
    help: RefCell<String>,
    icon_key: RefCell<Option<Box<ThumbKey>>>,
    icon_table: RefCell<Option<String>>,
    table: RefCell<Option<String>>,
    presentation: RefCell<Box<RefPresentation>>,
    enabled: Cell<bool>,
}

impl RefField {
    /// The target table currently resolved for this field (for tests and reuse).
    #[allow(dead_code)]
    pub fn current_table(&self) -> Option<String> {
        self.table.borrow().clone()
    }

    pub(crate) fn set_presentation(&self, table: Option<String>, int_id: bool) {
        let next = RefPresentation { table, int_id };
        if **self.presentation.borrow() != next {
            **self.presentation.borrow_mut() = next;
        }
    }

    pub(crate) fn set_field_enabled(&self, enabled: bool) {
        self.enabled.set(enabled);
    }

    pub(crate) fn presentation(&self) -> RefPresentation {
        (**self.presentation.borrow()).clone()
    }

    pub(crate) fn uses_int_id(&self) -> bool {
        self.presentation.borrow().int_id
    }

    pub(crate) fn set_help(&self, ui: &mut Ui<Msg>, help: impl Into<String>) {
        let help = help.into();
        if *self.help.borrow() == help {
            return;
        }
        *self.help.borrow_mut() = help.clone();
        if ui[self.focus].hint_text() != help {
            ui[self.focus].set_hint(help.clone());
        }
        if ui[self.link].hint_text() != help {
            ui[self.link].set_hint(help.clone());
        }
        if ui[self.none].hint_text() != help {
            ui[self.none].set_hint(help.clone());
        }
        if ui[self.drop].hint_text() != "Choose a record (Alt+Down)" {
            ui[self.drop].set_hint("Choose a record (Alt+Down)");
        }
    }

    fn icon_matches(&self, key: &ThumbKey) -> bool {
        self.icon_key.borrow().as_deref() == Some(key)
    }

    /// Moves and resizes the composed field when its tab reflows.
    pub fn move_to(&mut self, ui: &mut Ui<Msg>, x: i32, y: i32, width: i32) {
        let width = width.max(60);
        let input_right = x + (width - DROP_WIDTH - 4).max(1);
        let input_width = (input_right - x).max(1);
        // Place the broken-reference quick fixes from the right edge of the
        // input area so a narrow field (encoding range labels take trailing
        // space) never puts "clear" under the drop button.
        let pick_caption = ui[self.pick_fix].caption().to_owned();
        let clear_caption = ui[self.clear_fix].caption().to_owned();
        let pick_width = ui.text_size(&pick_caption, false).width + 2;
        let clear_width = ui.text_size(&clear_caption, false).width + 2;
        let clear_x = (input_right - clear_width).max(x);
        let pick_x = (clear_x - 4 - pick_width).max(x);
        let broken_width = (pick_x - x - 4).clamp(20, BROKEN_TEXT_WIDTH);
        ui[self.none].set_bounds(x, y + 2, input_width, 14);
        ui[self.broken].set_bounds(x, y + 2, broken_width.min(input_width), 16);
        ui[self.focus].set_bounds(x, y, input_width, ROW_HEIGHT);
        // The link spans the whole input area; `LinkLabel` draws its 16x16
        // icon then its caption after the widget's 4-px image gap, so the text
        // never overlaps the icon. Height 18 keeps the 16-px icon plus its
        // 1-px padding unclipped inside the 21-px row.
        ui[self.link].set_bounds(x, y + 1, input_width, 18);
        ui[self.pick_fix].set_bounds(pick_x, y + 2, 10, 15);
        ui[self.clear_fix].set_bounds(clear_x, y + 2, 10, 15);
        ui[self.drop].set_bounds(x + width - DROP_WIDTH, y, DROP_WIDTH, ROW_HEIGHT);
    }
}

/// Builds the widgets for one `ref` schema field inside `group`.
#[allow(clippy::too_many_arguments, dead_code)]
pub fn build_ref_field(
    ui: &mut Ui<Msg>,
    group: Handle<bevel::GroupBox>,
    doc_key: &DocKey,
    path: &FieldPath,
    x: i32,
    y: i32,
    width: i32,
    help: String,
) -> RefField {
    build_ref_field_with_path(
        ui,
        group,
        doc_key,
        RefPath::Fixed(path.clone()),
        x,
        y,
        width,
        help,
    )
}

/// Builds a reference field whose model path is resolved on every interaction.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_ref_field_with_path(
    ui: &mut Ui<Msg>,
    group: Handle<bevel::GroupBox>,
    doc_key: &DocKey,
    path: RefPath,
    x: i32,
    y: i32,
    width: i32,
    help: String,
) -> RefField {
    let id = ui.add(
        group,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(x, y + 3, 80, 14)
            .visible(false),
    );
    let none = ui.add(
        group,
        Label::new("(none)")
            .auto_size(false)
            .show_accel_char(false)
            .image(table_icon(""))
            .bounds(x, y + 2, 10, 14)
            .hint(help.clone())
            .visible(false),
    );
    let broken = ui.add(
        group,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .text_color(ColorRole::ErrorText)
            .image(table_icon(""))
            .bounds(x, y + 2, BROKEN_TEXT_WIDTH, 16)
            .visible(false),
    );

    let focus = ui.add(
        group,
        Canvas::new()
            .bounds(x, y, (width - DROP_WIDTH - 4).max(1), ROW_HEIGHT)
            .focusable(true)
            .hint(help.clone())
            .on_key({
                let doc = doc_key.clone();
                let path = path.clone();
                move |event| {
                    if !event.pressed {
                        return None;
                    }
                    let modifiers = event.modifiers;
                    if event.key == BevelKey::Enter
                        && !modifiers.ctrl
                        && !modifiers.alt
                        && !modifiers.logo
                    {
                        return Some(Msg::Editor(EditorMsg::OpenRef {
                            doc: doc.clone(),
                            path: path.current(),
                        }));
                    }
                    if event.key == BevelKey::Down
                        && modifiers.alt
                        && !modifiers.ctrl
                        && !modifiers.logo
                    {
                        return Some(Msg::Ref(RefMsg::OpenPicker {
                            doc: doc.clone(),
                            path: path.current(),
                            filter: None,
                        }));
                    }
                    if let BevelKey::Char(c) = event.key
                        && !modifiers.ctrl
                        && !modifiers.alt
                        && !modifiers.logo
                        && !c.is_control()
                    {
                        let text = event
                            .text
                            .clone()
                            .filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
                            .unwrap_or_else(|| c.to_string());
                        return Some(Msg::Ref(RefMsg::OpenPicker {
                            doc: doc.clone(),
                            path: path.current(),
                            filter: Some(text),
                        }));
                    }
                    None
                }
            }),
    );

    let link = ui.add(
        group,
        LinkLabel::new("")
            .auto_size(false)
            .tab_stop(false)
            .image(table_icon(""))
            .bounds(x, y + 1, 10, 15)
            .hint(help.clone())
            .on_click(Msg::Editor(EditorMsg::OpenRef {
                doc: doc_key.clone(),
                path: path.current(),
            })),
    );
    let pick_fix = ui.add(
        group,
        LinkLabel::new("pick a record")
            .auto_size(false)
            .bounds(x + PICK_FIX_X, y + 2, 10, 15)
            .visible(false)
            .on_click(Msg::Ref(RefMsg::OpenPicker {
                doc: doc_key.clone(),
                path: path.current(),
                filter: None,
            })),
    );
    let clear_fix = ui.add(
        group,
        LinkLabel::new("clear")
            .auto_size(false)
            .bounds(x + CLEAR_FIX_X, y + 2, 10, 15)
            .visible(false)
            .on_click(Msg::Ref(RefMsg::Clear {
                doc: doc_key.clone(),
                path: path.current(),
            })),
    );
    let drop = ui.add(
        group,
        Button::new("")
            .image(crate::art::drop_arrow())
            .bounds(x + width - DROP_WIDTH, y, DROP_WIDTH, ROW_HEIGHT)
            .hint("Choose a record (Alt+Down)")
            .on_click(Msg::Ref(RefMsg::OpenPicker {
                doc: doc_key.clone(),
                path: path.current(),
                filter: None,
            })),
    );

    RefField {
        focus,
        link,
        none,
        id,
        drop,
        broken,
        pick_fix,
        clear_fix,
        help: RefCell::new(help),
        icon_key: RefCell::new(None),
        icon_table: RefCell::new(None),
        table: RefCell::new(None),
        presentation: RefCell::new(Box::default()),
        enabled: Cell::new(true),
    }
}

enum Display {
    Normal {
        table: String,
        name: String,
        id: Option<u32>,
        icon_key: Option<ThumbKey>,
    },
    None {
        table: Option<String>,
    },
    Disabled {
        reason: String,
    },
    Broken {
        table: String,
        text: String,
    },
}

/// Refreshes a reference field from the current project model.
pub fn refresh_ref_field(
    ui: &mut Ui<Msg>,
    field: &RefField,
    target: &RecordRef,
    project: &Project,
    path: &FieldPath,
    service: Option<&ThumbService>,
) {
    let display = classify(project, target, path, &field.presentation.borrow());
    *field.table.borrow_mut() = match &display {
        Display::Normal { table, .. } | Display::Broken { table, .. } => Some(table.clone()),
        Display::None { table } => table.clone(),
        Display::Disabled { .. } => None,
    };

    ui[field.id].set_visible(false);
    match display {
        Display::Normal {
            table,
            name,
            id,
            icon_key,
        } => {
            update_icon(ui, field, Some(&table), icon_key, service);
            let enabled = field.enabled.get();
            ui[field.focus].set_visible(true);
            ui[field.focus].set_enabled(enabled);
            ui[field.link].set_caption(&name);
            ui[field.link].set_visible(true);
            ui[field.link].set_enabled(enabled);
            ui[field.none].set_visible(false);
            ui[field.drop].set_visible(true);
            ui[field.drop].set_enabled(enabled);
            ui[field.broken].set_visible(false);
            ui[field.pick_fix].set_visible(false);
            ui[field.clear_fix].set_visible(false);
            update_link_hint(ui, field, id);
        }
        Display::None { table } => {
            update_icon(ui, field, table.as_deref(), None, service);
            let enabled = table.is_some() && field.enabled.get();
            ui[field.focus].set_visible(true);
            ui[field.focus].set_enabled(enabled);
            ui[field.link].set_visible(false);
            ui[field.none].set_caption("(none)");
            ui[field.none].set_enabled(true);
            ui[field.none].set_visible(true);
            ui[field.id].set_visible(false);
            ui[field.drop].set_visible(true);
            ui[field.drop].set_enabled(enabled);
            ui[field.broken].set_visible(false);
            ui[field.pick_fix].set_visible(false);
            ui[field.clear_fix].set_visible(false);
        }
        Display::Disabled { reason } => {
            update_icon(ui, field, None, None, service);
            ui[field.focus].set_visible(false);
            ui[field.focus].set_enabled(false);
            ui[field.link].set_visible(false);
            ui[field.none].set_caption(reason);
            ui[field.none].set_enabled(false);
            ui[field.none].set_visible(true);
            ui[field.id].set_visible(false);
            ui[field.drop].set_visible(true);
            ui[field.drop].set_enabled(false);
            ui[field.broken].set_visible(false);
            ui[field.pick_fix].set_visible(false);
            ui[field.clear_fix].set_visible(false);
        }
        Display::Broken { table, text } => {
            update_icon(ui, field, Some(&table), None, service);
            let enabled = field.enabled.get();
            ui[field.focus].set_visible(true);
            ui[field.focus].set_enabled(enabled);
            ui[field.link].set_visible(false);
            ui[field.none].set_visible(false);
            ui[field.id].set_visible(false);
            ui[field.drop].set_visible(true);
            ui[field.drop].set_enabled(enabled);
            ui[field.broken].set_caption(truncate(&text, 18));
            ui[field.broken].set_visible(true);
            ui[field.pick_fix].set_visible(true);
            ui[field.pick_fix].set_enabled(enabled);
            ui[field.clear_fix].set_visible(true);
            ui[field.clear_fix].set_enabled(enabled);
        }
    }
}

fn classify(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
    presentation: &RefPresentation,
) -> Display {
    let value = match edit::value_at(project, target, path) {
        Ok(value) => value,
        Err(_) => {
            return Display::Disabled {
                reason: "reference unavailable".to_owned(),
            };
        }
    };
    let table = if let Some(table) = &presentation.table {
        Some(table.clone())
    } else {
        match edit::reference_info(project, target, path) {
            Ok(Some(info)) => info.table,
            Ok(None) => {
                return Display::Disabled {
                    reason: "not a reference field".to_owned(),
                };
            }
            Err(_) => {
                return Display::Disabled {
                    reason: "reference unavailable".to_owned(),
                };
            }
        }
    };
    if presentation.int_id {
        let Some(table) = table else {
            return Display::Disabled {
                reason: disabled_reason(project, target, path),
            };
        };
        return match value {
            Value::Int(0) | Value::Ref(RefValue::None) => Display::None { table: Some(table) },
            Value::Int(number) => match u32::try_from(number) {
                Ok(id) if id > 0 => {
                    let key = project.lock.table(&table).and_then(|lock| lock.key_of(id));
                    match key
                        .as_ref()
                        .and_then(|key| record_name_and_icon(project, &table, key))
                    {
                        Some((name, icon_key)) => Display::Normal {
                            table,
                            name,
                            id: Some(id),
                            icon_key,
                        },
                        None => Display::Broken {
                            table,
                            text: format!("missing id {number}"),
                        },
                    }
                }
                _ => Display::None { table: Some(table) },
            },
            Value::Ref(RefValue::Key(key)) => {
                if let Some((name, icon_key)) = record_name_and_icon(project, &table, &key) {
                    let id = project.lock.table(&table).and_then(|lock| lock.id_of(&key));
                    Display::Normal {
                        table,
                        name,
                        id,
                        icon_key,
                    }
                } else {
                    Display::Broken {
                        table,
                        text: format!("missing: {}", key.as_str()),
                    }
                }
            }
            _ => Display::None { table: Some(table) },
        };
    }
    let Some(table) = table else {
        return Display::Disabled {
            reason: disabled_reason(project, target, path),
        };
    };
    match value {
        Value::Ref(RefValue::None) | Value::Int(0) => Display::None { table: Some(table) },
        Value::Ref(RefValue::Dangling(id)) => Display::Broken {
            table,
            text: format!("dangling id {id}"),
        },
        Value::Ref(RefValue::Key(key)) => {
            if let Some((name, icon_key)) = record_name_and_icon(project, &table, &key) {
                let id = project.lock.table(&table).and_then(|lock| lock.id_of(&key));
                Display::Normal {
                    table,
                    name,
                    id,
                    icon_key,
                }
            } else {
                Display::Broken {
                    table,
                    text: format!("missing: {}", key.as_str()),
                }
            }
        }
        Value::Int(number) => {
            // The projection's core reference fields normally use keys, but a
            // numeric value can still arrive for a case-driven id reference.
            match u32::try_from(number).ok().filter(|id| *id > 0) {
                Some(id) => {
                    let key = project.lock.table(&table).and_then(|lock| lock.key_of(id));
                    match key
                        .as_ref()
                        .and_then(|key| record_name_and_icon(project, &table, key))
                    {
                        Some((name, icon_key)) => Display::Normal {
                            table,
                            name,
                            id: Some(id),
                            icon_key,
                        },
                        None => Display::Broken {
                            table,
                            text: format!("id {number}"),
                        },
                    }
                }
                None => Display::None { table: Some(table) },
            }
        }
        _ => Display::None { table: Some(table) },
    }
}

fn disabled_reason(project: &Project, target: &RecordRef, path: &FieldPath) -> String {
    let discriminator = edit::type_at(project, target, path)
        .ok()
        .and_then(|info| info.reference)
        .and_then(|field| match &field.reference {
            Some(FieldRef::Polymorphic { by, .. }) => Some(by.clone()),
            _ => None,
        });
    let Some(by) = discriminator else {
        return "no target table".to_owned();
    };
    let sibling = match path.as_str().rsplit_once('.') {
        Some((prefix, _)) => FieldPath::new(format!("{prefix}.{by}")),
        None => FieldPath::new(by.clone()),
    };
    match edit::value_at(project, target, &sibling) {
        Ok(Value::Enum(variant)) => format!("no table for type {variant}"),
        Ok(Value::Int(number)) => format!("no table for value {number}"),
        _ => format!("no table for `{by}`"),
    }
}

fn record_name_and_icon(
    project: &Project,
    table: &str,
    key: &Key,
) -> Option<(String, Option<ThumbKey>)> {
    match table {
        "maps" => {
            let map = project.map_documents.get(key)?;
            let schema = project.map_schema()?;
            Some((
                eostudio_core::map_model::map_display_name(key, map, schema),
                None,
            ))
        }
        "quests" => {
            project.quests.get(key)?;
            Some((key.as_str().to_owned(), None))
        }
        _ => {
            let record = project.tables.get(table)?.get(key)?;
            let name = record_display_name(project, table, key, record);
            let icon = record_icon(project, table, record).map(|mut icon| {
                icon.size = ThumbSize::Small16;
                icon
            });
            Some((name, icon))
        }
    }
}

fn record_display_name(
    project: &Project,
    table: &str,
    key: &Key,
    record: &eostudio_core::record::Record,
) -> String {
    if let Some(schema) = project.schema(table)
        && let Some(field) = schema.fields.iter().find(|field| field.role(&Role::Name))
        && let Some(Value::Str(name)) = record.get(&field.name)
        && !name.trim().is_empty()
    {
        return name.clone();
    }
    key.as_str().to_owned()
}

fn update_icon(
    ui: &mut Ui<Msg>,
    field: &RefField,
    table: Option<&str>,
    icon_key: Option<ThumbKey>,
    service: Option<&ThumbService>,
) {
    let table_changed = field.icon_table.borrow().as_deref() != table;
    let key_changed = field.icon_key.borrow().as_deref() != icon_key.as_ref();
    if table_changed || key_changed {
        *field.icon_table.borrow_mut() = table.map(str::to_owned);
        *field.icon_key.borrow_mut() = icon_key.clone().map(Box::new);
        let fallback = table_icon(table.unwrap_or(""));
        let image = match (&icon_key, service) {
            (Some(key), Some(service)) => service
                .request(key.clone())
                .unwrap_or_else(|| fallback.clone()),
            _ => fallback,
        };
        set_field_image(ui, field, image);
    }
}

fn set_field_image(ui: &mut Ui<Msg>, field: &RefField, image: Image) {
    ui[field.link].set_image(Some(image.clone()));
    ui[field.none].set_image(Some(image.clone()));
    ui[field.broken].set_image(Some(image));
}

/// The link's caption is icon + name only; the raw id is available in the
/// link's tooltip (appended to the field help when there is one).
fn update_link_hint(ui: &mut Ui<Msg>, field: &RefField, id: Option<u32>) {
    let help = field.help.borrow();
    let hint = match (help.is_empty(), id) {
        (_, None) => help.clone(),
        (true, Some(id)) => format!("#{id}"),
        (false, Some(id)) => format!("{help}\n#{id}"),
    };
    if ui[field.link].hint_text() != hint {
        ui[field.link].set_hint(hint);
    }
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

/// One row of the picker besides the leading "(none)" row.
#[derive(Debug, Clone)]
pub struct PickerEntry {
    /// `None` for the "(none)" row.
    pub key: Option<Key>,
    /// The numeric value for a filtered lookup row (`None` on "(none)").
    #[allow(dead_code)]
    pub value: Option<i64>,
    pub icon_key: Option<ThumbKey>,
    /// The row's primary text.
    #[allow(dead_code)] // read by picker tests
    pub label: String,
    /// The row's right-aligned detail text (the record's stable key, dimmed;
    /// omitted for the simulator's item selectors).
    #[allow(dead_code)] // read by picker tests
    pub detail: Option<String>,
}

/// The state of a picker that is currently open.
#[derive(Debug, Clone)]
pub struct PickerSession {
    pub doc: DocKey,
    pub path: FieldPath,
    pub entries: Vec<PickerEntry>,
    /// How a picked row is written back to the record.
    pub value_kind: PickerValueKind,
    /// Set when the reusable picker was opened by the Formulas document.
    pub formula_pick: Option<FormulaPick>,
}

/// The reusable table picker backed by one form-level `PickList`.
pub struct RecordPicker {
    pick: Handle<PickList<Msg>>,
    session: Option<PickerSession>,
}

impl RecordPicker {
    pub fn new(pick: Handle<PickList<Msg>>) -> Self {
        Self {
            pick,
            session: None,
        }
    }

    /// The underlying PickList handle (for snapshots and tests).
    #[allow(dead_code)]
    pub fn pick_list(&self) -> Handle<PickList<Msg>> {
        self.pick
    }

    /// Opens the picker for `table`, anchored at `anchor` in form-client coordinates.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        &mut self,
        ui: &mut Ui<Msg>,
        project: &Project,
        service: Option<&ThumbService>,
        doc: DocKey,
        path: FieldPath,
        table: &str,
        current: &Value,
        anchor: Rect,
        filter: Option<String>,
        value_kind: PickerValueKind,
    ) {
        let (entries, rows) = build_picker_rows(project, table, service, None, None, false);
        let selected = current_row(&entries, current, project, table);
        ui[self.pick].set_rows(rows);
        ui.open_pick_list(self.pick, anchor);
        if let Some(index) = selected {
            ui[self.pick].select(Some(index));
        }
        if let Some(filter) = filter {
            ui[self.pick].set_filter(filter);
        }
        self.session = Some(PickerSession {
            doc,
            path,
            entries,
            value_kind,
            formula_pick: None,
        });
    }

    /// Opens the picker for a filtered table lookup, showing each matching
    /// record with its real icon and writing the lookup value (for example an
    /// item's `spec1` key number).
    #[allow(clippy::too_many_arguments)]
    pub fn open_lookup(
        &mut self,
        ui: &mut Ui<Msg>,
        project: &Project,
        service: Option<&ThumbService>,
        doc: DocKey,
        path: FieldPath,
        lookup: &FieldLookup,
        current: Option<i64>,
        anchor: Rect,
        filter: Option<String>,
        apply_all: bool,
    ) {
        let (entries, rows) = build_lookup_rows(project, lookup, service);
        let selected = match current {
            Some(value) if value != 0 => entries
                .iter()
                .position(|entry| entry.value == Some(value))
                .or(Some(0)),
            _ => Some(0),
        };
        ui[self.pick].set_rows(rows);
        ui.open_pick_list(self.pick, anchor);
        if let Some(index) = selected {
            ui[self.pick].select(Some(index));
        }
        if let Some(filter) = filter {
            ui[self.pick].set_filter(filter);
        }
        self.session = Some(PickerSession {
            doc,
            path,
            entries,
            value_kind: PickerValueKind::Lookup { apply_all },
            formula_pick: None,
        });
    }

    /// Opens the same picker for a Formulas-document choice (class/item/NPC/spell).
    ///
    /// `spell_type` restricts the spells table by its `type` field (`SkillType`:
    /// 0 Heal, 1 Attack, 2 Bard, 3 Discover; docs/fields.md:266, docs/combat.md §3.1).
    #[allow(clippy::too_many_arguments)]
    pub fn open_formula(
        &mut self,
        ui: &mut Ui<Msg>,
        project: &Project,
        service: Option<&ThumbService>,
        doc: DocKey,
        pick: FormulaPick,
        table: &str,
        spell_type: Option<i32>,
        equip_slot: Option<EquipSlotKind>,
        current: Option<&Key>,
        anchor: Rect,
        filter: Option<String>,
    ) {
        let npc_fightable = matches!(pick, FormulaPick::Defender);
        let (entries, rows) = build_picker_rows(
            project,
            table,
            service,
            spell_type,
            equip_slot,
            npc_fightable,
        );
        let selected = current.and_then(|key| {
            entries
                .iter()
                .position(|entry| entry.key.as_ref() == Some(key))
        });
        ui[self.pick].set_rows(rows);
        ui.open_pick_list(self.pick, anchor);
        if let Some(index) = selected {
            ui[self.pick].select(Some(index));
        }
        if let Some(filter) = filter {
            ui[self.pick].set_filter(filter);
        }
        self.session = Some(PickerSession {
            doc,
            path: FieldPath::default(),
            entries,
            value_kind: PickerValueKind::Reference,
            formula_pick: Some(pick),
        });
    }

    /// Takes the active session after a pick or cancel.
    pub fn take_session(&mut self) -> Option<PickerSession> {
        self.session.take()
    }

    /// The keys listed by the active picker, for tests.
    #[cfg(test)]
    pub fn entries(&self) -> Option<&[PickerEntry]> {
        self.session
            .as_ref()
            .map(|session| session.entries.as_slice())
    }

    /// Closes the popup and forgets the session without sending a message.
    pub fn close(&mut self, ui: &mut Ui<Msg>) {
        ui.close_pick_list(self.pick);
        self.session = None;
    }

    fn apply_thumb_ready(&mut self, ui: &mut Ui<Msg>, key: &ThumbKey, image: &Image) {
        let Some(session) = &self.session else {
            return;
        };
        for (index, entry) in session.entries.iter().enumerate() {
            if entry.icon_key.as_ref() == Some(key) {
                ui[self.pick].set_row_image(index, Some(image.clone()));
            }
        }
    }
}

/// Rows for a pure map picker (coordinate picker selector): maps only, no
/// leading "(none)" row, icon + name, no raw ids.
pub(crate) fn map_picker_rows(
    project: &Project,
    service: Option<&ThumbService>,
) -> (Vec<PickerEntry>, Vec<PickRow>) {
    let (mut entries, mut rows) = build_picker_rows(project, "maps", service, None, None, false);
    if entries.first().is_some_and(|entry| entry.key.is_none()) {
        entries.remove(0);
        rows.remove(0);
    }
    (entries, rows)
}

fn build_picker_rows(
    project: &Project,
    table: &str,
    service: Option<&ThumbService>,
    spell_type: Option<i32>,
    equip_slot: Option<EquipSlotKind>,
    npc_fightable: bool,
) -> (Vec<PickerEntry>, Vec<PickRow>) {
    let fallback = table_icon(table);
    let mut entries = vec![PickerEntry {
        key: None,
        value: None,
        icon_key: None,
        label: "(none)".to_owned(),
        detail: None,
    }];
    let mut rows = vec![PickRow::new("(none)")];
    for record in table_records(project, table, spell_type, equip_slot, npc_fightable) {
        let hide_detail = table == "items" && equip_slot.is_some();
        let detail = if hide_detail {
            None
        } else {
            // The row's primary text is the record's name (for maps, the map
            // name); the dimmed right column is its stable key, never a raw id.
            Some(record.key.as_str().to_owned())
        };
        let image = match (&record.icon_key, service) {
            (Some(key), Some(service)) => service
                .request(key.clone())
                .unwrap_or_else(|| fallback.clone()),
            _ => fallback.clone(),
        };
        let mut row = PickRow::new(record.name.clone()).image(image);
        if let Some(detail) = &detail {
            row = row.detail(detail.clone());
        }
        rows.push(row);
        entries.push(PickerEntry {
            key: Some(record.key),
            value: None,
            icon_key: record.icon_key,
            label: record.name,
            detail,
        });
    }
    (entries, rows)
}

fn build_lookup_rows(
    project: &Project,
    lookup: &FieldLookup,
    service: Option<&ThumbService>,
) -> (Vec<PickerEntry>, Vec<PickRow>) {
    let fallback = table_icon(&lookup.table);
    let mut entries = vec![PickerEntry {
        key: None,
        value: None,
        icon_key: None,
        label: "(none)".to_owned(),
        detail: None,
    }];
    let mut rows = vec![PickRow::new("(none)")];
    for choice in eostudio_core::map_model::lookup_entries(project, lookup) {
        let icon_key = project
            .tables
            .get(&lookup.table)
            .and_then(|records| records.get(&choice.key))
            .and_then(|record| record_icon(project, &lookup.table, record))
            .map(|mut key| {
                key.size = ThumbSize::Small16;
                key
            });
        let image = match (&icon_key, service) {
            (Some(key), Some(service)) => service
                .request(key.clone())
                .unwrap_or_else(|| fallback.clone()),
            _ => fallback.clone(),
        };
        let detail = Some(choice.key.as_str().to_owned());
        let mut row = PickRow::new(choice.label.clone()).image(image);
        if let Some(detail) = &detail {
            row = row.detail(detail.clone());
        }
        rows.push(row);
        entries.push(PickerEntry {
            key: Some(choice.key),
            value: Some(choice.value),
            icon_key,
            label: choice.label,
            detail,
        });
    }
    (entries, rows)
}

struct PickerRecord {
    key: Key,
    name: String,
    id: Option<u32>,
    icon_key: Option<ThumbKey>,
}

fn table_records(
    project: &Project,
    table: &str,
    spell_type: Option<i32>,
    equip_slot: Option<EquipSlotKind>,
    npc_fightable: bool,
) -> Vec<PickerRecord> {
    let mut out = Vec::new();
    match table {
        "maps" => {
            let schema = project.map_schema();
            for (key, map) in &project.map_documents {
                let name = schema
                    .map(|schema| eostudio_core::map_model::map_display_name(key, map, schema))
                    .unwrap_or_else(|| key.as_str().to_owned());
                let id = project.lock.table(table).and_then(|lock| lock.id_of(key));
                out.push(PickerRecord {
                    key: key.clone(),
                    name,
                    id,
                    icon_key: None,
                });
            }
        }
        "quests" => {
            for key in project.quests.keys() {
                let id = project.lock.table(table).and_then(|lock| lock.id_of(key));
                out.push(PickerRecord {
                    key: key.clone(),
                    name: key.as_str().to_owned(),
                    id,
                    icon_key: None,
                });
            }
        }
        _ => {
            if let Some(records) = project.tables.get(table) {
                for (key, record) in records {
                    // docs/fields.md:266 (`type`, enum SkillType: 0 Heal, 1 Attack,
                    // 2 Bard, 3 Discover); docs/combat.md §3.1.
                    if table == "spells"
                        && let Some(wanted) = spell_type
                        && SpellStats::from_record(project, None, record).skill_type != wanted
                    {
                        continue;
                    }
                    // Equipment selectors list only items whose schema
                    // `equip_slot` attribute matches the chosen slot.
                    if table == "items"
                        && let Some(wanted) = equip_slot
                        && project.item_equip_slot_kind(record) != Some(wanted)
                    {
                        continue;
                    }
                    // The Combat Simulator's NPC picker lists only NPC types in
                    // the project schema's `combat` flag.
                    if table == "npcs" && npc_fightable && !project.npc_is_fightable(record) {
                        continue;
                    }
                    let id = project.lock.table(table).and_then(|lock| lock.id_of(key));
                    let name = record_display_name(project, table, key, record);
                    let icon_key = record_icon(project, table, record).map(|mut icon| {
                        icon.size = ThumbSize::Small16;
                        icon
                    });
                    out.push(PickerRecord {
                        key: key.clone(),
                        name,
                        id,
                        icon_key,
                    });
                }
            }
        }
    }
    out.sort_by(|left, right| {
        left.id
            .unwrap_or(u32::MAX)
            .cmp(&right.id.unwrap_or(u32::MAX))
            .then_with(|| left.key.as_str().cmp(right.key.as_str()))
    });
    out
}

fn current_row(
    entries: &[PickerEntry],
    current: &Value,
    project: &Project,
    table: &str,
) -> Option<usize> {
    match current {
        Value::Ref(RefValue::None) | Value::Int(0) => Some(0),
        Value::Ref(RefValue::Key(key)) => entries
            .iter()
            .position(|entry| entry.key.as_ref() == Some(key)),
        Value::Int(number) => {
            let id = u32::try_from(*number).ok()?;
            let key = project.lock.table(table)?.key_of(id)?;
            entries
                .iter()
                .position(|entry| entry.key.as_ref() == Some(key))
        }
        _ => None,
    }
}

/// The single `PickList` widget added to the main form.
pub fn picker_widget() -> PickList<Msg> {
    PickList::new()
        .placeholder("Filter items\u{2026}")
        .visible_rows(9)
        .width(380)
        .on_pick(|index| Msg::Ref(RefMsg::Picked(index)))
        .on_cancel(Msg::Ref(RefMsg::Cancelled))
}

/// App-owned reference-field state: the table picker and the thumbnail service.
pub struct RefUi {
    pub picker: RecordPicker,
    pub service: Option<ThumbService>,
}

impl RefUi {
    pub fn new(pick: Handle<PickList<Msg>>) -> Self {
        Self {
            picker: RecordPicker::new(pick),
            service: None,
        }
    }

    pub fn service(&self) -> Option<&ThumbService> {
        self.service.as_ref()
    }
}

/// Updates every field and open picker row showing `key` when its thumbnail arrives.
pub fn apply_thumb_ready(
    ui: &mut Ui<Msg>,
    key: &ThumbKey,
    image: &Image,
    documents: &mut [Document],
    picker: &mut RecordPicker,
) {
    for document in documents {
        let Some(editor) = document.editor.as_ref() else {
            continue;
        };
        for binding in editor.fields.values() {
            if let FieldBinding::Ref { field } = binding
                && field.icon_matches(key)
            {
                set_field_image(ui, field, image.clone());
            }
        }
        record::apply_grid_thumb_ready(ui, editor, key, image);
        record::apply_references_thumb_ready(ui, editor, key, image);
        record::apply_master_detail_thumb_ready(ui, editor, key, image);
    }
    picker.apply_thumb_ready(ui, key, image);
}

impl App {
    pub(crate) fn ref_project_loaded(&mut self, ui: &mut Ui<Msg>) {
        self.ref_ui.picker.close(ui);
        let Some(open) = self.open.as_ref() else {
            self.ref_ui.service = None;
            return;
        };
        let root = open.path.to_string_lossy().into_owned();
        let fs: Arc<dyn Fs> = Arc::new(NativeFs);
        let source = Arc::new(GfxFsSource::new(fs, root));
        self.ref_ui.service = ThumbService::new(
            source,
            ui.sender(),
            |ready| Msg::Ref(RefMsg::ThumbReady(ready)),
            ThumbConfig::default(),
        )
        .ok();
    }

    pub(crate) fn ref_project_closed(&mut self, ui: &mut Ui<Msg>) {
        self.ref_ui.service = None;
        self.ref_ui.picker.close(ui);
    }

    pub(crate) fn handle_ref_message(&mut self, ui: &mut Ui<Msg>, message: RefMsg) {
        match message {
            RefMsg::OpenPicker { doc, path, filter } => {
                self.open_ref_picker(ui, doc, path, filter);
            }
            RefMsg::OpenGridPicker {
                doc,
                path,
                row,
                col,
                anchor,
                filter,
            } => {
                self.open_grid_picker(ui, doc, path, row, col, anchor, filter);
            }
            RefMsg::FollowFocused => self.follow_focused_grid_ref(ui),
            RefMsg::Picked(index) => {
                let Some(session) = self.ref_ui.picker.take_session() else {
                    return;
                };
                let Some(entry) = session.entries.get(index) else {
                    return;
                };
                if let Some(pick) = session.formula_pick {
                    let key = entry.key.clone();
                    self.handle_sim_message(
                        ui,
                        SimMsg::Picked {
                            owner: session.doc,
                            pick,
                            key,
                        },
                    );
                    return;
                }
                let value = match &session.value_kind {
                    PickerValueKind::Reference => match &entry.key {
                        Some(key) => Value::Ref(RefValue::Key(key.clone())),
                        None => Value::Ref(RefValue::None),
                    },
                    PickerValueKind::IntId { table } => match &entry.key {
                        Some(key) => {
                            let id = self
                                .open
                                .as_ref()
                                .and_then(|open| {
                                    open.project
                                        .lock
                                        .table(table)
                                        .and_then(|lock| lock.id_of(key))
                                })
                                .unwrap_or(0);
                            Value::Int(i64::from(id))
                        }
                        None => Value::Int(0),
                    },
                    PickerValueKind::Lookup { .. } => Value::Int(entry.value.unwrap_or(0)),
                };
                if matches!(session.doc, DocKey::Map(_)) {
                    if let PickerValueKind::Lookup { apply_all } = &session.value_kind {
                        let lookup_value = match value {
                            Value::Int(number) if number != 0 => Some(number),
                            _ => None,
                        };
                        crate::map_edit::apply_stamp_lookup(
                            self,
                            ui,
                            &session.doc,
                            &session.path,
                            lookup_value,
                            *apply_all,
                        );
                    } else {
                        crate::map_edit::apply_stamp_pick(
                            self,
                            ui,
                            &session.doc,
                            &session.path,
                            match value {
                                Value::Ref(reference) => reference,
                                _ => RefValue::None,
                            },
                        );
                    }
                    return;
                }
                let grid_path = self.grid_path_for_cell(&session.doc, &session.path);
                self.apply_new_value(ui, &session.doc, session.path.clone(), value, false);
                if let Some(grid_path) = grid_path {
                    self.refresh_grid_for_doc(ui, &session.doc, &grid_path);
                    self.focus_grid_for_doc(ui, &session.doc, &grid_path);
                } else {
                    self.focus_ref_field(ui, &session.doc, &session.path);
                }
            }
            RefMsg::Cancelled => {
                let Some(session) = self.ref_ui.picker.take_session() else {
                    return;
                };
                if session.formula_pick.is_some() {
                    return;
                }
                let grid_path = self.grid_path_for_cell(&session.doc, &session.path);
                if let Some(grid_path) = grid_path {
                    self.focus_grid_for_doc(ui, &session.doc, &grid_path);
                } else {
                    self.focus_ref_field(ui, &session.doc, &session.path);
                }
            }
            RefMsg::Clear { doc, path } => {
                if matches!(doc, DocKey::Map(_)) {
                    crate::map_edit::clear_stamp_pick(self, ui, &doc, &path);
                    return;
                }
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let value = self
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_ref())
                    .map(|editor| crate::editor::record::ref_clear_value(&project, editor, &path))
                    .unwrap_or(Value::Ref(RefValue::None));
                self.apply_new_value(ui, &doc, path.clone(), value, false);
                self.focus_ref_field(ui, &doc, &path);
            }
            RefMsg::ThumbReady(ready) => {
                let key = ready.into_key();
                let image = self
                    .ref_ui
                    .service
                    .as_ref()
                    .and_then(|service| service.get(&key));
                if let Some(image) = image {
                    apply_thumb_ready(
                        ui,
                        &key,
                        &image,
                        &mut self.documents,
                        &mut self.ref_ui.picker,
                    );
                    crate::gfx_doc::apply_thumb_ready(ui, &mut self.documents, &key, &image);
                    crate::map_edit::palette::apply_thumb_ready(self, ui, &key, &image);
                    if let Some(picker) = self.gfx_picker.as_mut() {
                        crate::editor::gfx_picker::apply_thumb_ready(ui, picker, &key, &image);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn open_grid_picker(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: DocKey,
        path: FieldPath,
        row: usize,
        col: usize,
        anchor: Rect,
        filter: Option<String>,
    ) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some((target, cell_path, fixed_table)) = self
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| {
                let grid = editor.grids.get(&path)?;
                let column = grid.columns.get(col)?;
                if !column.reference {
                    return None;
                }
                if let Some(field) = column.field.as_ref() {
                    Some((
                        editor.target.clone(),
                        path.clone().index(row).field(&field.name),
                        None,
                    ))
                } else {
                    let table = column.ref_table.clone()?;
                    Some((editor.target.clone(), path.clone().index(row), Some(table)))
                }
            })
        else {
            return;
        };
        let (table, current) = if let Some(table) = fixed_table {
            let current =
                edit::value_at(&open.project, &target, &cell_path).unwrap_or(Value::Int(0));
            (table, current)
        } else {
            let info = match edit::reference_info(&open.project, &target, &cell_path) {
                Ok(Some(info)) => info,
                Ok(None) => return,
                Err(error) => {
                    status::set_message(ui, self.status, format!("Edit failed: {error}"));
                    return;
                }
            };
            let Some(table) = info.table.clone() else {
                status::set_message(
                    ui,
                    self.status,
                    "Reference has no target table for this record type",
                );
                return;
            };
            (table, info.value)
        };
        let value_kind = if self
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&path))
            .and_then(|grid| grid.columns.get(col))
            .is_some_and(|column| column.field.is_none())
        {
            PickerValueKind::IntId {
                table: table.clone(),
            }
        } else {
            PickerValueKind::Reference
        };
        let picker = &mut self.ref_ui.picker;
        let service = self.ref_ui.service.as_ref();
        picker.open(
            ui,
            &open.project,
            service,
            doc,
            cell_path,
            &table,
            &current,
            anchor,
            filter,
            value_kind,
        );
    }

    fn grid_path_for_cell(&self, doc: &DocKey, cell_path: &FieldPath) -> Option<FieldPath> {
        let document = self
            .documents
            .iter()
            .find(|document| &document.key == doc)?;
        let editor = document.editor.as_ref()?;
        let cell = cell_path.as_str();
        editor
            .grids
            .keys()
            .filter(|path| {
                let prefix = path.as_str();
                cell.strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('['))
            })
            .max_by_key(|path| path.as_str().len())
            .cloned()
    }

    fn focus_grid_for_doc(&self, ui: &mut Ui<Msg>, doc: &DocKey, path: &FieldPath) {
        let Some(grid) = self
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(path))
            .map(|grid| grid.grid)
        else {
            return;
        };
        ui.focus(grid);
        self.refresh_help_for_focused_doc(ui, doc);
    }

    fn refresh_help_for_focused_doc(&self, ui: &mut Ui<Msg>, doc: &DocKey) {
        let focused = ui.focused();
        let Some(editor) = self
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_ref())
        else {
            return;
        };
        record::refresh_help_for_focus(ui, editor, focused);
    }

    fn follow_focused_grid_ref(&mut self, ui: &mut Ui<Msg>) {
        let found = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let mut found = None;
            'search: for document in &self.documents {
                if !document.open {
                    continue;
                }
                let Some(editor) = document.editor.as_ref() else {
                    continue;
                };
                for grid in editor.grids.values() {
                    if !ui.has_focus(grid.grid) {
                        continue;
                    }
                    let cell = ui[grid.grid]
                        .caret()
                        .or_else(|| ui[grid.grid].selection().map(|(start, _)| start));
                    let Some((row, col)) = cell else {
                        break 'search;
                    };
                    let Some(column) = grid.columns.get(col) else {
                        break 'search;
                    };
                    if !column.reference {
                        break 'search;
                    }
                    let Some(field) = column.field.as_ref() else {
                        break 'search;
                    };
                    let cell_path = grid.path.clone().index(row).field(&field.name);
                    let target = editor.target.clone();
                    let info = edit::reference_info(&open.project, &target, &cell_path);
                    found = Some(info);
                    break 'search;
                }
            }
            found
        };
        match found {
            Some(Ok(Some(info))) => match info.value {
                Value::Ref(RefValue::Key(key)) => match info.table {
                    Some(table) => {
                        self.open_record_ref(ui, &table, &key);
                        let doc = DocKey::Record {
                            table,
                            key: key.clone(),
                        };
                        self.focus_document(ui, &doc);
                    }
                    None => status::set_message(
                        ui,
                        self.status,
                        "Reference has no target table for this record type",
                    ),
                },
                Value::Ref(RefValue::None) => {
                    status::set_message(ui, self.status, "No reference set");
                }
                Value::Ref(RefValue::Dangling(id)) => {
                    status::set_message(ui, self.status, format!("Dangling id {id}"));
                }
                _ => status::set_message(ui, self.status, "No reference set"),
            },
            Some(Ok(None)) => status::set_message(ui, self.status, "Not a reference field"),
            Some(Err(error)) => {
                status::set_message(ui, self.status, format!("Edit failed: {error}"));
            }
            None => {}
        }
    }

    fn open_ref_picker(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: DocKey,
        path: FieldPath,
        filter: Option<String>,
    ) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some((target, presentation)) = self
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .map(|editor| {
                let presentation = editor
                    .fields
                    .get(&path)
                    .and_then(|binding| match binding {
                        FieldBinding::Ref { field } => Some(field.presentation()),
                        _ => None,
                    })
                    .unwrap_or_default();
                (editor.target.clone(), presentation)
            })
        else {
            return;
        };
        let (table, current, value_kind) = if let Some(table) = presentation.table.clone() {
            let current = match edit::value_at(&open.project, &target, &path) {
                Ok(value) => value,
                Err(error) => {
                    status::set_message(ui, self.status, format!("Edit failed: {error}"));
                    return;
                }
            };
            let value_kind = if presentation.int_id {
                PickerValueKind::IntId {
                    table: table.clone(),
                }
            } else {
                PickerValueKind::Reference
            };
            (table, current, value_kind)
        } else {
            let info = match edit::reference_info(&open.project, &target, &path) {
                Ok(Some(info)) => info,
                Ok(None) => return,
                Err(error) => {
                    status::set_message(ui, self.status, format!("Edit failed: {error}"));
                    return;
                }
            };
            let Some(table) = info.table.clone() else {
                status::set_message(
                    ui,
                    self.status,
                    "Reference has no target table for this record type",
                );
                return;
            };
            let value_kind = if presentation.int_id {
                PickerValueKind::IntId {
                    table: table.clone(),
                }
            } else {
                PickerValueKind::Reference
            };
            (table, info.value, value_kind)
        };
        let Some(anchor) = self.ref_anchor(ui, &doc, &path) else {
            return;
        };
        let picker = &mut self.ref_ui.picker;
        let service = self.ref_ui.service.as_ref();
        picker.open(
            ui,
            &open.project,
            service,
            doc,
            path,
            &table,
            &current,
            anchor,
            filter,
            value_kind,
        );
    }

    fn ref_anchor(&self, ui: &Ui<Msg>, doc: &DocKey, path: &FieldPath) -> Option<Rect> {
        let binding = self
            .documents
            .iter()
            .find(|document| &document.key == doc)?
            .editor
            .as_ref()?
            .fields
            .get(path)?;
        let FieldBinding::Ref { field } = binding else {
            return None;
        };
        let rect = ui.widget_rect(field.focus)?;
        let origin = ui.form_client_origin(self.form)?;
        Some(rect.translate(Point::new(-origin.x, -origin.y)))
    }

    fn focus_ref_field(&self, ui: &mut Ui<Msg>, doc: &DocKey, path: &FieldPath) {
        let Some(field) = self
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.fields.get(path))
            .and_then(|binding| match binding {
                FieldBinding::Ref { field } => Some(field.clone()),
                _ => None,
            })
        else {
            return;
        };
        if ui[field.link].is_visible() && ui[field.link].is_enabled() {
            ui.focus(field.link);
        } else if ui[field.focus].is_visible() && ui[field.focus].is_enabled() {
            ui.focus(field.focus);
        }
        self.refresh_help_for_focused_doc(ui, doc);
    }
}
