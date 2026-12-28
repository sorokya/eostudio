//! Reference fields and the reusable record picker (M3 A5).
//!
//! A `RefField` is one framed, combo-box-like field: a bevel `Panel::field`
//! draws the sunken border and window face, a `LinkLabel` carries the target's
//! 16×16 icon and name (no raw numeric id in the caption; the id lives in the
//! link tooltip only), and a frameless drop button sits at the field's right
//! edge with the arrow attached to the value. A transparent focusable `Canvas`
//! receives Tab focus and turns Alt+Down or a typed character into a picker
//! request because `LinkLabel` has no key hook; the name remains a real
//! `LinkLabel` for click and Enter. "(none)" is plain field text with no icon
//! or link colour. Broken references use a red `Label` (`ColorRole::ErrorText`)
//! with "Pick a Record" and "Clear" quick-fix links inside the same frame.
//!
//! `RecordPicker` owns the form's single `PickList` and builds rows for any
//! table from arbitrary form-client rectangles, so Grid ref cells can reuse it
//! later. Picking emits an edit through the normal per-document undo stack.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use bevel::{
    Bevel, Button, Canvas, ColorRole, Handle, Image, Key as BevelKey, Label, LinkLabel, Panel,
    PickList, PickRow, Point, Rect, Ui,
};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{GfxFsSource, ThumbConfig, ThumbKey, ThumbService, ThumbSize, record_icon};
use eostudio_core::edit::{self, Command, FieldPath, RecordRef};
use eostudio_core::keys::Key;
use eostudio_core::project::QuestDialect;
use eostudio_core::project::{Fs, NativeFs, Project};
use eostudio_core::record::{RefValue, Value};
use eostudio_core::schema::{FieldLookup, FieldRef};

use crate::app::{App, PendingAttach};
use crate::documents::{DocKey, Document};
use crate::editor::associations::AttachSpec;
use crate::editor::record::{self, FieldBinding};
use crate::msg::{EditorMsg, Msg, RefMsg};
use crate::outfit::{self, OutfitSlot};
use crate::shell::status;

const ROW_HEIGHT: i32 = 21;
const DROP_WIDTH: i32 = 22;
const BROKEN_TEXT_WIDTH: i32 = 132;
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
    /// An equipment-preview outfit slot: the chosen item key (or `None` for
    /// "(none)") goes to the project outfit, not to a record field.
    Outfit {
        slot: OutfitSlot,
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
    /// The field is the quest NPC behaviour id (D20): unresolved numbers are
    /// free rule ids rather than broken links.
    pub quest_behavior: bool,
}

/// The widgets bound to one generated form's reference field.
#[derive(Debug, Clone)]
pub struct RefField {
    /// The sunken field frame shared by the value and the drop arrow.
    pub frame: Handle<Panel>,
    /// The field's Tab stop: a transparent Canvas that receives Alt+Down and typing.
    pub focus: Handle<Canvas<Msg>>,
    /// The target's name as a clickable link carrying the target's icon (or a
    /// generic table icon while loading).
    pub link: Handle<LinkLabel<Msg>>,
    /// "(none)" or the short disabled reason, with the same icon.
    pub none: Handle<Label>,
    /// Retained hidden label handle (kept for layout compatibility; no raw id
    /// is drawn or shown in a tooltip).
    pub id: Handle<Label>,
    /// The small drop button.
    pub drop: Handle<Button<Msg>>,
    /// Red broken-reference text, with the same icon.
    pub broken: Handle<Label>,
    /// Quick fix "Pick a Record".
    pub pick_fix: Handle<LinkLabel<Msg>>,
    /// Quick fix "Clear".
    pub clear_fix: Handle<LinkLabel<Msg>>,
    /// The field's help text, used as the link's accessible description.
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

    pub(crate) fn set_presentation(
        &self,
        table: Option<String>,
        int_id: bool,
        quest_behavior: bool,
    ) {
        let next = RefPresentation {
            table,
            int_id,
            quest_behavior,
        };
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
        if ui[self.focus].accessible_description_text() != Some(help.as_str()) {
            ui[self.focus].set_accessible_description(help.clone());
        }
        if ui[self.link].accessible_description_text() != Some(help.as_str()) {
            ui[self.link].set_accessible_description(help.clone());
        }
        if ui[self.none].accessible_description_text() != Some(help.as_str()) {
            ui[self.none].set_accessible_description(help.clone());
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
        // The sunken frame encloses both the value and the attached drop arrow,
        // like a combo box: 2 px border, then the value area, then the arrow
        // strip flush at the right edge.
        let input_x = x + 2;
        let input_right = (x + width - DROP_WIDTH).max(input_x + 1);
        let input_width = (input_right - input_x).max(1);
        let link_x = input_x + 2;
        let none_x = input_x + 3;
        ui[self.frame].set_bounds(x, y, width, ROW_HEIGHT);
        ui[self.focus].set_bounds(input_x, y, input_width, ROW_HEIGHT);
        ui[self.none].set_bounds(none_x, y + 3, (input_right - none_x - 2).max(1), 14);
        // Place the broken-reference quick fixes from the right edge of the
        // input area so a narrow field (encoding range labels take trailing
        // space) never puts "Clear" under the drop button.
        let pick_caption = ui[self.pick_fix].caption().to_owned();
        let clear_caption = ui[self.clear_fix].caption().to_owned();
        let pick_width = ui.text_size(&pick_caption, false).width + 2;
        let clear_width = ui.text_size(&clear_caption, false).width + 2;
        let clear_x = (input_right - clear_width - 2).max(link_x);
        let pick_x = (clear_x - 4 - pick_width).max(link_x);
        let broken_width = (pick_x - link_x - 4).clamp(20, BROKEN_TEXT_WIDTH);
        ui[self.broken].set_bounds(
            link_x,
            y + 2,
            broken_width.min((input_right - link_x).max(1)),
            16,
        );
        // The link spans the input area inside the frame; `LinkLabel` draws
        // its 16x16 icon then its caption after the widget's 4-px image gap,
        // so the text never overlaps the icon. Height 18 keeps the icon plus
        // its 1-px padding unclipped inside the 21-px row.
        ui[self.link].set_bounds(link_x, y + 1, (input_right - link_x - 1).max(1), 18);
        ui[self.pick_fix].set_bounds(pick_x, y + 3, 10, 15);
        ui[self.clear_fix].set_bounds(clear_x, y + 3, 10, 15);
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
    let frame = ui.add(
        group,
        Panel::new()
            .bevel_outer(Bevel::None)
            .field(true)
            .bounds(x, y, width, ROW_HEIGHT),
    );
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
            .text_color(ColorRole::WindowText)
            .bounds(x, y + 3, 10, 14)
            .accessible_description(help.clone())
            .visible(false),
    );
    let broken = ui.add(
        group,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .text_color(ColorRole::ErrorText)
            .image(table_icon(""))
            .bounds(x + 4, y + 2, BROKEN_TEXT_WIDTH, 16)
            .visible(false),
    );

    let focus = ui.add(
        group,
        Canvas::new()
            .bounds(
                x + 2,
                y + 1,
                (width - DROP_WIDTH - 2).max(1),
                ROW_HEIGHT - 2,
            )
            .focusable(true)
            .accessible_description(help.clone())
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
            .bounds(x + 4, y + 1, 10, 18)
            .accessible_description(help.clone())
            .on_click(Msg::Editor(EditorMsg::OpenRef {
                doc: doc_key.clone(),
                path: path.current(),
            })),
    );
    let pick_fix = ui.add(
        group,
        LinkLabel::new("Pick a Record")
            .auto_size(false)
            .bounds(x + PICK_FIX_X, y + 3, 10, 15)
            .visible(false)
            .on_click(Msg::Ref(RefMsg::OpenPicker {
                doc: doc_key.clone(),
                path: path.current(),
                filter: None,
            })),
    );
    let clear_fix = ui.add(
        group,
        LinkLabel::new("Clear")
            .auto_size(false)
            .bounds(x + CLEAR_FIX_X, y + 3, 10, 15)
            .visible(false)
            .on_click(Msg::Ref(RefMsg::Clear {
                doc: doc_key.clone(),
                path: path.current(),
            })),
    );
    let drop = ui.add(
        group,
        Button::new("")
            .frameless(true)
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
        frame,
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
    /// A plain, non-broken value that is not a link (for example a quest
    /// behaviour number with no quest file).
    Free {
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
        Display::Free { table, .. } => Some(table.clone()),
        Display::Disabled { .. } => None,
    };

    ui[field.id].set_visible(false);
    ui[field.frame].set_visible(true);
    ui[field.frame].set_enabled(field.enabled.get());
    match display {
        Display::Normal {
            table,
            name,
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
            clear_link_hint(ui, field);
        }
        Display::None { table } => {
            update_icon(ui, field, table.as_deref(), None, service);
            let enabled = table.is_some() && field.enabled.get();
            ui[field.frame].set_enabled(enabled);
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
            ui[field.frame].set_enabled(false);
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
            ui[field.frame].set_enabled(enabled);
            ui[field.focus].set_visible(true);
            ui[field.focus].set_enabled(enabled);
            ui[field.link].set_visible(false);
            ui[field.none].set_visible(false);
            ui[field.id].set_visible(false);
            ui[field.drop].set_visible(true);
            ui[field.drop].set_enabled(enabled);
            ui[field.broken].set_caption(truncate(&text, 24));
            ui[field.broken].set_visible(true);
            ui[field.pick_fix].set_visible(true);
            ui[field.pick_fix].set_enabled(enabled);
            ui[field.clear_fix].set_visible(true);
            ui[field.clear_fix].set_enabled(enabled);
        }
        Display::Free { table, text } => {
            update_icon(ui, field, Some(&table), None, service);
            let enabled = field.enabled.get();
            ui[field.frame].set_enabled(enabled);
            ui[field.focus].set_visible(true);
            ui[field.focus].set_enabled(enabled);
            ui[field.link].set_visible(false);
            ui[field.none].set_caption(&text);
            ui[field.none].set_enabled(true);
            ui[field.none].set_visible(true);
            ui[field.id].set_visible(false);
            ui[field.drop].set_visible(true);
            ui[field.drop].set_enabled(enabled);
            ui[field.broken].set_visible(false);
            ui[field.pick_fix].set_visible(false);
            ui[field.clear_fix].set_visible(false);
        }
    }
}

fn missing_value_display(table: String, id: u32, quest_behavior: bool) -> Display {
    if quest_behavior {
        Display::Free {
            table,
            text: format!("{id} (no quest with this number)"),
        }
    } else {
        Display::Broken {
            table,
            text: format!("missing (number {id})"),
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
    let mut quest_behavior = presentation.quest_behavior;
    let table = if let Some(table) = &presentation.table {
        Some(table.clone())
    } else {
        match edit::reference_info(project, target, path) {
            Ok(Some(info)) => {
                quest_behavior = info.quest_behavior;
                info.table
            }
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
                            icon_key,
                        },
                        None => missing_value_display(table, id, quest_behavior),
                    }
                }
                _ => Display::None { table: Some(table) },
            },
            Value::Ref(RefValue::Key(key)) => {
                if let Some((name, icon_key)) = record_name_and_icon(project, &table, &key) {
                    Display::Normal {
                        table,
                        name,
                        icon_key,
                    }
                } else {
                    Display::Broken {
                        table,
                        text: "missing reference".to_owned(),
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
        Value::Ref(RefValue::Dangling(id)) => missing_value_display(table, id, quest_behavior),
        Value::Ref(RefValue::Key(key)) => {
            if let Some((name, icon_key)) = record_name_and_icon(project, &table, &key) {
                Display::Normal {
                    table,
                    name,
                    icon_key,
                }
            } else {
                Display::Broken {
                    table,
                    text: "missing reference".to_owned(),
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
                            icon_key,
                        },
                        None => missing_value_display(table, id, quest_behavior),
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
        return "No linked record for this field".to_owned();
    };
    let sibling = match path.as_str().rsplit_once('.') {
        Some((prefix, _)) => FieldPath::new(format!("{prefix}.{by}")),
        None => FieldPath::new(by),
    };
    match edit::value_at(project, target, &sibling) {
        Ok(Value::Enum(variant)) => format!("Not used for {variant}"),
        Ok(Value::Int(_)) => "Not used for this value".to_owned(),
        _ => "Not used for this record".to_owned(),
    }
}

fn record_name_and_icon(
    project: &Project,
    table: &str,
    key: &Key,
) -> Option<(String, Option<ThumbKey>)> {
    match table {
        "maps" => {
            project.map_documents.get(key)?;
            Some((crate::display::map_name(project, key), None))
        }
        "quests" => {
            project.quests.get(key)?;
            Some((crate::display::quest_name(project, key), None))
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
    _record: &eostudio_core::record::Record,
) -> String {
    crate::display::record_name(project, table, key)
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
    // "(none)" stays plain field text: no icon and no link colour.
    ui[field.link].set_image(Some(image.clone()));
    ui[field.none].set_image(None);
    ui[field.broken].set_image(Some(image));
}

/// The link's caption is icon + name only; it has no tooltip, and the field
/// help stays its accessible description.
fn clear_link_hint(ui: &mut Ui<Msg>, field: &RefField) {
    if !ui[field.link].hint_text().is_empty() {
        ui[field.link].set_hint("");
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
    /// The row's right-aligned detail text: what differs from same-named
    /// records, else the type, level or price. Never the raw key.
    #[allow(dead_code)] // read by picker tests
    pub detail: Option<String>,
    /// When set, this is the "Create ..." row for the typed name.
    pub create_name: Option<String>,
}

/// The state of a picker that is currently open.
#[derive(Debug, Clone)]
pub struct PickerSession {
    pub doc: DocKey,
    pub path: FieldPath,
    /// The rows currently displayed, parallel to the PickList rows.
    pub entries: Vec<PickerEntry>,
    /// How a picked row is written back to the record.
    pub value_kind: PickerValueKind,
    table: String,
    base: Vec<PickerEntry>,
    filter: String,
    lookup: Option<FieldLookup>,
    allow_create: bool,
    attach: Option<AttachSession>,
}

/// Picker state for "Attach to <source>...": picking a source record sets its
/// discriminator and reference fields to point at the target record.
#[derive(Debug, Clone)]
pub(crate) struct AttachSession {
    pub spec: AttachSpec,
    pub target_key: Key,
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
        let base = build_picker_base(project, table);
        let filter_text = filter.unwrap_or_default();
        let allow_create = !matches!(doc, DocKey::Map(_));
        let mut session = PickerSession {
            doc,
            path,
            entries: Vec::new(),
            value_kind,
            table: table.to_owned(),
            base,
            filter: filter_text.clone(),
            lookup: None,
            allow_create,
            attach: None,
        };
        rebuild_picker_session(project, &mut session);
        ui[self.pick].set_rows(picker_rows(&session.entries, &session.table, service));
        ui.open_pick_list(self.pick, anchor);
        ui[self.pick].set_filter(filter_text.clone());
        let selected = if filter_text.trim().is_empty() {
            current_row(&session.entries, current, project, table)
        } else {
            preferred_filtered_row(&session.entries, current, project, table)
        };
        ui[self.pick].select(selected);
        self.session = Some(session);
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
        let base = build_lookup_base(project, lookup);
        let filter_text = filter.unwrap_or_default();
        let allow_create = false;
        let mut session = PickerSession {
            doc,
            path,
            entries: Vec::new(),
            value_kind: PickerValueKind::Lookup { apply_all },
            table: lookup.table.clone(),
            base,
            filter: filter_text.clone(),
            lookup: Some(lookup.clone()),
            allow_create,
            attach: None,
        };
        rebuild_picker_session(project, &mut session);
        ui[self.pick].set_rows(picker_rows(&session.entries, &session.table, service));
        ui.open_pick_list(self.pick, anchor);
        ui[self.pick].set_filter(filter_text.clone());
        let selected = if session.filter.trim().is_empty() {
            match current {
                Some(value) if value != 0 => session
                    .entries
                    .iter()
                    .position(|entry| entry.value == Some(value))
                    .or(Some(0)),
                _ => Some(0),
            }
        } else {
            match current {
                Some(value) if value != 0 => session
                    .entries
                    .iter()
                    .position(|entry| entry.value == Some(value))
                    .or_else(|| preferred_filtered_index(&session.entries)),
                _ => preferred_filtered_index(&session.entries),
            }
        };
        ui[self.pick].select(selected);
        self.session = Some(session);
    }

    /// Opens the picker to choose the source record (for example an NPC) to
    /// attach this record to.
    #[allow(clippy::too_many_arguments)]
    pub fn open_attach(
        &mut self,
        ui: &mut Ui<Msg>,
        project: &Project,
        service: Option<&ThumbService>,
        doc: DocKey,
        target_key: Key,
        spec: &AttachSpec,
        anchor: Rect,
    ) {
        let mut base = build_picker_base(project, &spec.source_table);
        if base.first().is_some_and(|entry| entry.key.is_none()) {
            base.remove(0);
        }
        let mut session = PickerSession {
            doc,
            path: FieldPath::default(),
            entries: Vec::new(),
            value_kind: PickerValueKind::Reference,
            table: spec.source_table.clone(),
            base,
            filter: String::new(),
            lookup: None,
            allow_create: true,
            attach: Some(AttachSession {
                spec: spec.clone(),
                target_key,
            }),
        };
        rebuild_picker_session(project, &mut session);
        ui[self.pick].set_rows(picker_rows(&session.entries, &session.table, service));
        ui.open_pick_list(self.pick, anchor);
        ui[self.pick].set_filter("");
        ui[self.pick].select(Some(0));
        self.session = Some(session);
    }

    /// Refilters the open picker after the user typed in its filter box.
    pub fn set_filter(
        &mut self,
        ui: &mut Ui<Msg>,
        project: &Project,
        service: Option<&ThumbService>,
        text: String,
    ) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if session.filter == text {
            return;
        }
        session.filter = text;
        rebuild_picker_session(project, session);
        ui[self.pick].set_rows(picker_rows(&session.entries, &session.table, service));
        ui.update_pick_list(self.pick);
        let filtered = !session.filter.trim().is_empty();
        let selected = if filtered {
            preferred_filtered_index(&session.entries)
        } else {
            Some(0)
        };
        ui[self.pick].select(selected);
    }

    /// Opens the normal item picker filtered to one equipment slot, preselected
    /// to the slot's current outfit item.
    #[allow(clippy::too_many_arguments)]
    pub fn open_outfit(
        &mut self,
        ui: &mut Ui<Msg>,
        project: &Project,
        service: Option<&ThumbService>,
        doc: DocKey,
        slot: OutfitSlot,
        current: Option<&Key>,
        anchor: Rect,
    ) {
        let (entries, rows) = build_outfit_picker_rows(project, slot, service);
        let selected = current
            .and_then(|key| {
                entries
                    .iter()
                    .position(|entry| entry.key.as_ref() == Some(key))
            })
            .or(Some(0));
        ui[self.pick].set_rows(rows);
        ui.open_pick_list(self.pick, anchor);
        ui[self.pick].set_filter("");
        if let Some(index) = selected {
            ui[self.pick].select(Some(index));
        }
        self.session = Some(PickerSession {
            doc,
            path: FieldPath::default(),
            base: entries.clone(),
            entries,
            value_kind: PickerValueKind::Outfit { slot },
            table: "items".to_owned(),
            filter: String::new(),
            lookup: None,
            allow_create: false,
            attach: None,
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

fn build_outfit_picker_rows(
    project: &Project,
    slot: OutfitSlot,
    service: Option<&ThumbService>,
) -> (Vec<PickerEntry>, Vec<PickRow>) {
    let (entries, rows) = build_picker_rows(project, "items", service);
    let mut kept_entries = Vec::new();
    let mut kept_rows = Vec::new();
    for (entry, row) in entries.into_iter().zip(rows) {
        let keep = match &entry.key {
            None => true,
            Some(key) => outfit::item_matches_slot(project, slot, key),
        };
        if keep {
            kept_entries.push(entry);
            kept_rows.push(row);
        }
    }
    (kept_entries, kept_rows)
}

/// Rows for a pure map picker (coordinate picker selector): maps only, no
/// leading "(none)" row, icon + name, no raw ids.
pub(crate) fn map_picker_rows(
    project: &Project,
    service: Option<&ThumbService>,
) -> (Vec<PickerEntry>, Vec<PickRow>) {
    let mut entries = build_picker_base(project, "maps");
    if entries.first().is_some_and(|entry| entry.key.is_none()) {
        entries.remove(0);
    }
    let rows = picker_rows(&entries, "maps", service);
    (entries, rows)
}

/// The full picker list of `table` with its rows, for pickers outside the
/// record editor (the quest editor).
pub(crate) fn build_picker_rows(
    project: &Project,
    table: &str,
    service: Option<&ThumbService>,
) -> (Vec<PickerEntry>, Vec<PickRow>) {
    let entries = build_picker_base(project, table);
    let rows = picker_rows(&entries, table, service);
    (entries, rows)
}

fn build_picker_base(project: &Project, table: &str) -> Vec<PickerEntry> {
    let mut entries = vec![PickerEntry {
        key: None,
        value: None,
        icon_key: None,
        label: "(none)".to_owned(),
        detail: None,
        create_name: None,
    }];
    for record in table_records(project, table) {
        let detail = crate::display::record_picker_detail(project, table, &record.key);
        entries.push(PickerEntry {
            key: Some(record.key),
            value: None,
            icon_key: record.icon_key,
            label: record.name,
            detail,
            create_name: None,
        });
    }
    assign_duplicate_details(project, table, &mut entries);
    entries
}

/// Gives equal-named picker rows the differing detail from
/// `display::duplicate_details`; unique rows keep their type, level or price.
fn assign_duplicate_details(project: &Project, table: &str, entries: &mut [PickerEntry]) {
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, entry) in entries.iter().enumerate() {
        if entry.key.is_some() {
            groups
                .entry(entry.label.to_lowercase())
                .or_default()
                .push(index);
        }
    }
    for indices in groups.into_values() {
        if indices.len() < 2 {
            continue;
        }
        let items: Vec<_> = indices
            .iter()
            .filter_map(|&index| {
                entries[index]
                    .key
                    .as_ref()
                    .map(|key| crate::display::duplicate_item(table, key))
            })
            .collect();
        for (index, detail) in indices
            .into_iter()
            .zip(crate::display::duplicate_details(project, &items))
        {
            if !detail.is_empty() {
                entries[index].detail = Some(detail);
            }
        }
    }
}

fn build_lookup_base(project: &Project, lookup: &FieldLookup) -> Vec<PickerEntry> {
    let mut entries = vec![PickerEntry {
        key: None,
        value: None,
        icon_key: None,
        label: "(none)".to_owned(),
        detail: None,
        create_name: None,
    }];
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
        let detail = crate::display::record_picker_detail(project, &lookup.table, &choice.key);
        entries.push(PickerEntry {
            key: Some(choice.key),
            value: Some(choice.value),
            icon_key,
            label: choice.label,
            detail,
            create_name: None,
        });
    }
    assign_duplicate_details(project, &lookup.table, &mut entries);
    entries
}

fn entry_matches_filter(entry: &PickerEntry, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let ascii = query.is_ascii();
    let contains = |text: &str| {
        if ascii {
            text.to_ascii_lowercase().contains(query)
        } else {
            text.to_lowercase().contains(query)
        }
    };
    contains(&entry.label) || entry.detail.as_deref().is_some_and(contains)
}

fn picker_table_creatable(project: &Project, table: &str) -> bool {
    match table {
        "maps" | "quests" => true,
        _ => project
            .schema(table)
            .is_some_and(|schema| schema.attach_to.is_none()),
    }
}

fn rebuild_picker_session(project: &Project, session: &mut PickerSession) {
    let filter = session.filter.trim().to_owned();
    let query = filter.to_lowercase();
    let mut entries: Vec<PickerEntry> = session
        .base
        .iter()
        .filter(|entry| entry_matches_filter(entry, &query))
        .cloned()
        .collect();
    let exact = !filter.is_empty()
        && session
            .base
            .iter()
            .filter(|entry| entry.key.is_some())
            .any(|entry| entry.label.eq_ignore_ascii_case(&filter));
    if !filter.is_empty()
        && !exact
        && session.allow_create
        && session.lookup.is_none()
        && picker_table_creatable(project, &session.table)
    {
        entries.push(PickerEntry {
            key: None,
            value: None,
            icon_key: None,
            label: format!("Create \"{filter}\"\u{2026}"),
            detail: None,
            create_name: Some(filter),
        });
    }
    session.entries = entries;
}

fn preferred_filtered_index(entries: &[PickerEntry]) -> Option<usize> {
    entries
        .iter()
        .position(|entry| entry.create_name.is_none())
        .or_else(|| (!entries.is_empty()).then_some(0))
}

fn preferred_filtered_row(
    entries: &[PickerEntry],
    current: &Value,
    project: &Project,
    table: &str,
) -> Option<usize> {
    current_row(entries, current, project, table).or_else(|| preferred_filtered_index(entries))
}

fn picker_rows(
    entries: &[PickerEntry],
    table: &str,
    service: Option<&ThumbService>,
) -> Vec<PickRow> {
    let fallback = table_icon(table);
    entries
        .iter()
        .map(|entry| {
            let mut row = PickRow::new(entry.label.clone());
            if entry.create_name.is_none() {
                let image = match (&entry.icon_key, service) {
                    (Some(key), Some(service)) => service
                        .request(key.clone())
                        .unwrap_or_else(|| fallback.clone()),
                    _ => fallback.clone(),
                };
                row = row.image(image);
            }
            if let Some(detail) = &entry.detail {
                row = row.detail(detail.clone());
            }
            row
        })
        .collect()
}

struct PickerRecord {
    key: Key,
    name: String,
    id: Option<u32>,
    icon_key: Option<ThumbKey>,
}

fn table_records(project: &Project, table: &str) -> Vec<PickerRecord> {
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
                    name: crate::display::quest_name(project, key),
                    id,
                    icon_key: None,
                });
            }
        }
        _ => {
            if let Some(records) = project.tables.get(table) {
                for (key, record) in records {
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
        .accessible_name("Choose a record")
        .placeholder("Filter\u{2026}")
        .visible_rows(9)
        .width(380)
        .on_filter(|text| Msg::Ref(RefMsg::PickerFilter(text)))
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
        let Some(editor) = document.editor.as_mut() else {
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
        let tracker = open.project.seen_content_tracker();
        let fs: Arc<dyn Fs> = Arc::new(NativeFs);
        let source = Arc::new(GfxFsSource::new(fs, root).with_content_tracker(tracker));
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
            RefMsg::PickerFilter(text) => {
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let service = self.ref_ui.service.as_ref();
                let picker = &mut self.ref_ui.picker;
                picker.set_filter(ui, &project, service, text);
            }
            RefMsg::FollowFocused => self.follow_focused_grid_ref(ui),
            RefMsg::Picked(index) => {
                let Some(session) = self.ref_ui.picker.take_session() else {
                    return;
                };
                if let PickerValueKind::Outfit { slot } = &session.value_kind {
                    let slot = *slot;
                    let key = session
                        .entries
                        .get(index)
                        .and_then(|entry| entry.key.clone());
                    self.ref_ui.picker.close(ui);
                    outfit::pick_outfit_slot(self, ui, slot, key);
                    return;
                }
                let Some(entry) = session.entries.get(index) else {
                    return;
                };
                if let Some(name) = entry.create_name.clone() {
                    if let Some(attach) = session.attach.clone() {
                        self.create_and_attach(ui, &session, &attach, &name);
                    } else {
                        self.pick_create_record(ui, &session, &name);
                    }
                    return;
                }
                if let Some(attach) = session.attach.clone() {
                    if let Some(source_key) = entry.key.clone() {
                        self.attach_picked(
                            ui,
                            &session.doc,
                            &attach.target_key,
                            &attach.spec,
                            source_key,
                        );
                    }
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
                    PickerValueKind::Outfit { .. } => Value::Ref(RefValue::None),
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
                if let Some(grid_path) = grid_path {
                    let cell = self.find_grid_cell(&session.doc, &grid_path, ui, &session.path);
                    if let Some((row, col)) = cell {
                        match self.apply_grid_cell_checked(
                            ui,
                            &session.doc,
                            &grid_path,
                            row,
                            col,
                            value,
                            false,
                        ) {
                            Ok(()) => {
                                self.refresh_fields_for_doc(ui, &session.doc);
                                self.refresh_grid_for_doc(ui, &session.doc, &grid_path);
                            }
                            Err(message) => {
                                status::set_message(ui, self.status, message);
                            }
                        }
                    } else {
                        self.apply_new_value(ui, &session.doc, session.path.clone(), value, false);
                        self.refresh_grid_for_doc(ui, &session.doc, &grid_path);
                    }
                    self.focus_grid_for_doc(ui, &session.doc, &grid_path);
                } else {
                    self.apply_new_value(ui, &session.doc, session.path.clone(), value, false);
                    self.focus_ref_field(ui, &session.doc, &session.path);
                }
            }
            RefMsg::AttachConfirmResult(result) => {
                self.finish_attach_confirm(ui, result);
            }
            RefMsg::Cancelled => {
                let Some(session) = self.ref_ui.picker.take_session() else {
                    return;
                };
                if matches!(&session.value_kind, PickerValueKind::Outfit { .. }) {
                    self.ref_ui.picker.close(ui);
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
                if column.field.is_some() {
                    Some((editor.target.clone(), column.cell_path(&path, row), None))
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
                    crate::display::no_reference_target_message(&open.project, &target, &cell_path),
                );
                return;
            };
            (table, info.value)
        };
        let value_kind = PickerValueKind::Reference;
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

    fn find_grid_cell(
        &self,
        doc: &DocKey,
        grid_path: &FieldPath,
        ui: &Ui<Msg>,
        cell_path: &FieldPath,
    ) -> Option<(usize, usize)> {
        let document = self
            .documents
            .iter()
            .find(|document| &document.key == doc)?;
        let editor = document.editor.as_ref()?;
        let grid = editor.grids.get(grid_path)?;
        let rows = ui[grid.grid].rows();
        for row in 0..rows {
            for (col, spec) in grid.columns.iter().enumerate() {
                if spec.cell_path(grid_path, row) == *cell_path {
                    return Some((row, col));
                }
            }
        }
        None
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
                    if column.field.is_none() {
                        break 'search;
                    }
                    let cell_path = column.cell_path(&grid.path, row);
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
                    None => {
                        status::set_message(ui, self.status, "No linked record for this field.")
                    }
                },
                Value::Ref(RefValue::None) => {
                    status::set_message(ui, self.status, "No reference set");
                }
                Value::Ref(RefValue::Dangling(id)) => {
                    let message = if info.quest_behavior {
                        format!("{id} (no quest with this number)")
                    } else {
                        format!("That record no longer exists (number {id})")
                    };
                    status::set_message(ui, self.status, message);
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
                    crate::display::no_reference_target_message(&open.project, &target, &path),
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

    fn pick_create_record(&mut self, ui: &mut Ui<Msg>, session: &PickerSession, name: &str) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        if matches!(
            session.value_kind,
            PickerValueKind::Lookup { .. } | PickerValueKind::Outfit { .. }
        ) {
            status::set_message(ui, self.status, "Create is not available in this list");
            return;
        }
        let (mut create, key) = match create_picker_record(&project, &session.table, name) {
            Ok(created) => created,
            Err(message) => {
                status::set_message(ui, self.status, message);
                return;
            }
        };
        let value = match &session.value_kind {
            PickerValueKind::Reference => Value::Ref(RefValue::Key(key.clone())),
            PickerValueKind::IntId { .. } => {
                let id = match eostudio_core::edit::reserve_created_id(&project, &mut create) {
                    Ok(id) => id,
                    Err(error) => {
                        status::set_message(ui, self.status, format!("Create failed: {error}"));
                        return;
                    }
                };
                Value::Int(i64::from(id))
            }
            PickerValueKind::Lookup { .. } | PickerValueKind::Outfit { .. } => return,
        };
        let prefix = vec![create];
        let grid_path = self.grid_path_for_cell(&session.doc, &session.path);
        if let Some(grid_path) = grid_path {
            let cell = self.find_grid_cell(&session.doc, &grid_path, ui, &session.path);
            if let Some((row, col)) = cell {
                match self.apply_grid_cell_checked_with_prefix(
                    ui,
                    &session.doc,
                    &grid_path,
                    row,
                    col,
                    value,
                    false,
                    prefix,
                ) {
                    Ok(()) => {
                        self.refresh_fields_for_doc(ui, &session.doc);
                        self.refresh_grid_for_doc(ui, &session.doc, &grid_path);
                    }
                    Err(message) => {
                        status::set_message(ui, self.status, message);
                    }
                }
            } else {
                self.apply_new_value_with_prefix(
                    ui,
                    &session.doc,
                    session.path.clone(),
                    value,
                    false,
                    prefix,
                );
                self.refresh_grid_for_doc(ui, &session.doc, &grid_path);
            }
            self.refresh_project_tree_model(ui);
            self.focus_grid_for_doc(ui, &session.doc, &grid_path);
        } else {
            self.apply_new_value_with_prefix(
                ui,
                &session.doc,
                session.path.clone(),
                value,
                false,
                prefix,
            );
            self.refresh_project_tree_model(ui);
            self.focus_ref_field(ui, &session.doc, &session.path);
        }
    }

    pub(crate) fn open_attach_picker(&mut self, ui: &mut Ui<Msg>, doc: DocKey) -> bool {
        let Some(open) = self.open.as_ref() else {
            return false;
        };
        let Some(target_key) = (match &doc {
            DocKey::Record { key, .. } => Some(key.clone()),
            _ => None,
        }) else {
            return false;
        };
        let Some((table, anchor)) = self
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| {
                let button = editor.references.attach_button?;
                let rect = ui.widget_rect(button)?;
                let origin = ui.form_client_origin(self.form)?;
                Some((
                    editor.target.table.clone(),
                    Some(rect.translate(Point::new(-origin.x, -origin.y))),
                ))
            })
        else {
            return false;
        };
        let anchor = anchor
            .or(Some(Rect::new(8, 8, 240, 21)))
            .unwrap_or(Rect::new(8, 8, 240, 21));
        let Some(spec) = crate::editor::associations::attach_specs(&open.project, &table)
            .into_iter()
            .next()
        else {
            status::set_message(
                ui,
                self.status,
                "This record cannot be attached to another record",
            );
            return false;
        };
        let service = self.ref_ui.service.as_ref();
        let picker = &mut self.ref_ui.picker;
        picker.open_attach(ui, &open.project, service, doc, target_key, &spec, anchor);
        true
    }

    fn create_and_attach(
        &mut self,
        ui: &mut Ui<Msg>,
        session: &PickerSession,
        attach: &AttachSession,
        name: &str,
    ) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let spec = &attach.spec;
        let (mut create, source_key) =
            match create_picker_record(&project, &spec.source_table, name) {
                Ok(created) => created,
                Err(message) => {
                    status::set_message(ui, self.status, message);
                    return;
                }
            };
        let Command::CreateRecord { record, .. } = &mut create else {
            status::set_message(ui, self.status, "Create is not available here");
            return;
        };
        record.insert(
            spec.discriminator_field.clone(),
            Value::Enum(spec.discriminator_value.clone()),
        );
        record.insert(
            spec.source_field.clone(),
            Value::Ref(RefValue::Key(attach.target_key.clone())),
        );
        match self.execute_command(ui, &session.doc, create, false) {
            Ok(()) => {
                self.refresh_open_record_editors(ui);
                let button = self
                    .documents
                    .iter()
                    .find(|document| document.key == session.doc)
                    .and_then(|document| document.editor.as_ref())
                    .and_then(|editor| editor.references.attach_button);
                if let Some(button) = button {
                    ui.focus(button);
                }
                if let Some(project) = self.open.as_ref().map(|open| open.project.clone()) {
                    status::set_message(
                        ui,
                        self.status,
                        attach_status_message(
                            &project,
                            &session.doc,
                            &attach.target_key,
                            &spec.source_table,
                            &source_key,
                        ),
                    );
                }
            }
            Err(message) => status::set_message(ui, self.status, message),
        }
    }

    fn attach_picked(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        target_key: &Key,
        spec: &AttachSpec,
        source_key: Key,
    ) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let source = RecordRef::new(spec.source_table.clone(), source_key.clone());
        let ref_path = FieldPath::new(spec.source_field.clone());
        let disc_path = FieldPath::new(spec.discriminator_field.clone());
        let new_ref = Value::Ref(RefValue::Key(target_key.clone()));
        let new_disc = Value::Enum(spec.discriminator_value.clone());
        let old_ref =
            edit::value_at(&project, &source, &ref_path).unwrap_or(Value::Ref(RefValue::None));
        let old_disc =
            edit::value_at(&project, &source, &disc_path).unwrap_or(Value::Enum(String::new()));
        if old_ref == new_ref && old_disc == new_disc {
            status::set_message(ui, self.status, "Already attached");
            return;
        }
        let has_existing = !matches!(
            old_ref,
            Value::Ref(RefValue::None) | Value::Int(0) | Value::Ref(RefValue::Dangling(_))
        );
        if has_existing && old_ref != new_ref {
            let target_table = match &doc {
                DocKey::Record { table, .. } => table.clone(),
                _ => String::new(),
            };
            let target_name = crate::display::record_name(&project, &target_table, target_key);
            let source_name =
                crate::display::record_name(&project, &spec.source_table, &source_key);
            let source_table_title = crate::display::table_singular_title(&spec.source_table);
            let old_label = match &old_ref {
                Value::Ref(RefValue::Key(key)) => {
                    let old_table = edit::reference_info(&project, &source, &ref_path)
                        .ok()
                        .flatten()
                        .and_then(|info| info.table);
                    old_table
                        .map(|table| crate::display::record_name(&project, &table, key))
                        .unwrap_or_else(|| {
                            crate::display::record_name(&project, &target_table, key)
                        })
                }
                Value::Ref(RefValue::Dangling(id)) => format!("missing record ({id})"),
                Value::Int(id) => format!("record {id}"),
                _ => "another record".to_owned(),
            };
            let text = format!(
                "{source_table_title} {source_name} already opens {old_label}. Replace it with {target_name}?"
            );
            self.pending_attach = Some(PendingAttach {
                doc: doc.clone(),
                target_key: target_key.clone(),
                source_key,
                spec: spec.clone(),
            });
            let form = ui.message_box(
                self.form,
                &text,
                "Replace Link",
                bevel::MessageIcon::Warning,
                bevel::MessageButtons::YesNo,
                |result| Msg::Ref(RefMsg::AttachConfirmResult(result)),
            );
            self.attach_prompt_form = Some(form);
            return;
        }
        self.apply_attach(ui, doc, target_key, &source_key, spec);
    }

    fn finish_attach_confirm(&mut self, ui: &mut Ui<Msg>, result: bevel::ModalResult) {
        if let Some(form) = self.attach_prompt_form.take() {
            ui.close(form);
        }
        let Some(pending) = self.pending_attach.take() else {
            return;
        };
        if result == bevel::ModalResult::Yes {
            self.apply_attach(
                ui,
                &pending.doc,
                &pending.target_key,
                &pending.source_key,
                &pending.spec,
            );
        }
    }

    fn apply_attach(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        target_key: &Key,
        source_key: &Key,
        spec: &AttachSpec,
    ) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let source = RecordRef::new(spec.source_table.clone(), source_key.clone());
        let ref_path = FieldPath::new(spec.source_field.clone());
        let disc_path = FieldPath::new(spec.discriminator_field.clone());
        let new_ref = Value::Ref(RefValue::Key(target_key.clone()));
        let new_disc = Value::Enum(spec.discriminator_value.clone());
        let mut commands = Vec::new();
        let old_disc =
            edit::value_at(&project, &source, &disc_path).unwrap_or(Value::Enum(String::new()));
        if old_disc != new_disc {
            commands.push(Command::SetValue {
                target: source.clone(),
                path: disc_path,
                old: old_disc,
                new: new_disc,
            });
        }
        let old_ref =
            edit::value_at(&project, &source, &ref_path).unwrap_or(Value::Ref(RefValue::None));
        if old_ref != new_ref {
            commands.push(Command::SetValue {
                target: source,
                path: ref_path,
                old: old_ref,
                new: new_ref,
            });
        }
        let command = match commands.len() {
            0 => {
                status::set_message(ui, self.status, "Already attached");
                return;
            }
            1 => commands.remove(0),
            _ => Command::Composite(commands),
        };
        match self.execute_command(ui, doc, command, false) {
            Ok(()) => {
                self.refresh_open_record_editors(ui);
                let button = self
                    .documents
                    .iter()
                    .find(|document| &document.key == doc)
                    .and_then(|document| document.editor.as_ref())
                    .and_then(|editor| editor.references.attach_button);
                if let Some(button) = button {
                    ui.focus(button);
                }
                status::set_message(
                    ui,
                    self.status,
                    attach_status_message(
                        &project,
                        doc,
                        target_key,
                        &spec.source_table,
                        source_key,
                    ),
                );
            }
            Err(message) => status::set_message(ui, self.status, message),
        }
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
        if ui[field.focus].is_visible() && ui[field.focus].is_enabled() {
            ui.focus(field.focus);
        } else if ui[field.link].is_visible() && ui[field.link].is_enabled() {
            ui.focus(field.link);
        }
        self.refresh_help_for_focused_doc(ui, doc);
    }
}

fn attach_status_message(
    project: &Project,
    doc: &DocKey,
    target_key: &Key,
    source_table: &str,
    source_key: &Key,
) -> String {
    let target_table = match doc {
        DocKey::Record { table, .. } => table.as_str(),
        _ => {
            return format!(
                "Attached to {}",
                crate::display::record_name(project, source_table, source_key)
            );
        }
    };
    let source_name = crate::display::record_name(project, source_table, source_key);
    let target_name = crate::display::record_name(project, target_table, target_key);
    format!(
        "{source_name} is now the {} of {target_name}",
        crate::display::table_singular_title(target_table)
    )
}

/// Builds the create command and new key for a picker's "Create ..." row.
fn create_picker_record(
    project: &Project,
    table: &str,
    name: &str,
) -> Result<(Command, Key), String> {
    let command = match table {
        "maps" => eostudio_core::edit::create_named_map_command(project, name, 50, 50),
        "quests" => {
            let dialect = project
                .quests
                .values()
                .next()
                .map(|source| source.dialect)
                .unwrap_or(QuestDialect::Original);
            eostudio_core::edit::create_named_quest_command(project, dialect, name)
        }
        _ => eostudio_core::edit::create_named_record_command(project, table, name),
    }
    .map_err(|error| format!("Create failed: {error}"))?;
    let key = match &command {
        Command::CreateRecord { key, .. }
        | Command::CreateMap { key, .. }
        | Command::CreateQuest { key, .. } => key.clone(),
        _ => return Err("Create failed".to_owned()),
    };
    Ok((command, key))
}
