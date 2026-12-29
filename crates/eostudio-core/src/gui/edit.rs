//! Undoable GUI edits. Every operation returns its inverse.

use std::collections::BTreeMap;

use thiserror::Error;

use super::model::*;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EditError {
    #[error("screen `{0}` does not exist")]
    MissingScreen(String),
    #[error("element `{element}` does not exist on screen `{screen}`")]
    MissingElement { screen: String, element: String },
    #[error("element `{element}` already exists on screen `{screen}`")]
    DuplicateElement { screen: String, element: String },
    #[error("element `{element}` cannot be its own parent")]
    SelfParent { element: String },
    #[error("parent `{parent}` would create a loop for element `{element}`")]
    ParentLoop { element: String, parent: String },
    #[error("key `{0}` does not exist")]
    MissingKey(String),
    #[error("key `{0}` already exists")]
    DuplicateKey(String),
    #[error("key `{key}` is not valid for {kind}")]
    InvalidKey { key: String, kind: &'static str },
    #[error("no built-in default for `{0}`")]
    NoDefault(String),
}

/// One element field change, used by [`GuiEdit::ChangeField`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElementField {
    Name(String),
    Parent(Option<String>),
    Rect(Rect),
    Hit(Option<Rect>),
    HoverHit(Option<Rect>),
    HitShape(Option<Vec<[i32; 2]>>),
    Sprite(Option<String>),
    State(Option<StateRef>),
    Frame(Option<NumericRef>),
    Alpha(Option<u8>),
    Tile(bool),
    InFront(bool),
    Color(Option<String>),
    Caption(Option<String>),
    Text(Option<String>),
    Style(Option<String>),
    Underline(Option<bool>),
    Bold(Option<bool>),
    Size(Option<i32>),
    Align(Option<Align>),
    Wrap(Option<i32>),
    LineHeight(Option<i32>),
    MaxLines(Option<i32>),
    Value(Option<String>),
    MaxLength(Option<i32>),
    Filter(Option<EditFilter>),
    LetterCase(Option<TextCase>),
    Password(bool),
    Multiline(bool),
    Lines(Option<i32>),
    Look(Option<String>),
    PictureKind(Option<String>),
    Border(bool),
    Background(bool),
    Strength(bool),
    Spaces(Option<Spaces>),
    Min(Option<NumericRef>),
    Max(Option<NumericRef>),
    Source(Option<String>),
    Rows(Option<i32>),
    Columns(Option<i32>),
    Cell(Option<[i32; 2]>),
    Flow(Option<ListFlow>),
    Places(Option<Places>),
    Target(Option<String>),
    Up(Option<ScrollPart>),
    Down(Option<ScrollPart>),
    Thumb(Option<ScrollPart>),
    Travel(Option<i32>),
    Step(Option<i32>),
    Repeat(Option<i32>),
    Knob(Option<SliderKnob>),
    Segments(Option<i32>),
    Length(Option<i32>),
    Direction(Option<NumericRef>),
    Pose(Option<String>),
    Special(Option<String>),
    Settings(Option<SettingMap>),
    Action(Option<String>),
    RightAction(Option<String>),
    DoubleAction(Option<String>),
    Hint(Option<String>),
    Tooltip(Option<TooltipRef>),
    Sound(Option<String>),
    Drag(Option<DragKind>),
    Drop(Vec<DropRule>),
    Shift(Vec<ShiftRule>),
    When(Vec<Condition>),
}

impl Element {
    fn set_field(&mut self, field: ElementField) -> ElementField {
        match field {
            ElementField::Name(value) => {
                ElementField::Name(std::mem::replace(&mut self.name, value))
            }
            ElementField::Parent(value) => {
                ElementField::Parent(std::mem::replace(&mut self.parent, value))
            }
            ElementField::Rect(value) => {
                ElementField::Rect(std::mem::replace(&mut self.rect, value))
            }
            ElementField::Hit(value) => ElementField::Hit(std::mem::replace(&mut self.hit, value)),
            ElementField::HoverHit(value) => {
                ElementField::HoverHit(std::mem::replace(&mut self.hover_hit, value))
            }
            ElementField::HitShape(value) => {
                ElementField::HitShape(std::mem::replace(&mut self.hit_shape, value))
            }
            ElementField::Sprite(value) => {
                ElementField::Sprite(std::mem::replace(&mut self.sprite, value))
            }
            ElementField::State(value) => {
                ElementField::State(std::mem::replace(&mut self.state, value))
            }
            ElementField::Frame(value) => {
                ElementField::Frame(std::mem::replace(&mut self.frame, value))
            }
            ElementField::Alpha(value) => {
                ElementField::Alpha(std::mem::replace(&mut self.alpha, value))
            }
            ElementField::Tile(value) => {
                ElementField::Tile(std::mem::replace(&mut self.tile, value))
            }
            ElementField::InFront(value) => {
                ElementField::InFront(std::mem::replace(&mut self.in_front, value))
            }
            ElementField::Color(value) => {
                ElementField::Color(std::mem::replace(&mut self.color, value))
            }
            ElementField::Caption(value) => {
                ElementField::Caption(std::mem::replace(&mut self.caption, value))
            }
            ElementField::Text(value) => {
                ElementField::Text(std::mem::replace(&mut self.text, value))
            }
            ElementField::Style(value) => {
                ElementField::Style(std::mem::replace(&mut self.style, value))
            }
            ElementField::Underline(value) => {
                ElementField::Underline(std::mem::replace(&mut self.underline, value))
            }
            ElementField::Bold(value) => {
                ElementField::Bold(std::mem::replace(&mut self.bold, value))
            }
            ElementField::Size(value) => {
                ElementField::Size(std::mem::replace(&mut self.size, value))
            }
            ElementField::Align(value) => {
                ElementField::Align(std::mem::replace(&mut self.align, value))
            }
            ElementField::Wrap(value) => {
                ElementField::Wrap(std::mem::replace(&mut self.wrap, value))
            }
            ElementField::LineHeight(value) => {
                ElementField::LineHeight(std::mem::replace(&mut self.line_height, value))
            }
            ElementField::MaxLines(value) => {
                ElementField::MaxLines(std::mem::replace(&mut self.max_lines, value))
            }
            ElementField::Value(value) => {
                ElementField::Value(std::mem::replace(&mut self.value, value))
            }
            ElementField::MaxLength(value) => {
                ElementField::MaxLength(std::mem::replace(&mut self.max_length, value))
            }
            ElementField::Filter(value) => {
                ElementField::Filter(std::mem::replace(&mut self.filter, value))
            }
            ElementField::LetterCase(value) => {
                ElementField::LetterCase(std::mem::replace(&mut self.letter_case, value))
            }
            ElementField::Password(value) => {
                ElementField::Password(std::mem::replace(&mut self.password, value))
            }
            ElementField::Multiline(value) => {
                ElementField::Multiline(std::mem::replace(&mut self.multiline, value))
            }
            ElementField::Lines(value) => {
                ElementField::Lines(std::mem::replace(&mut self.lines, value))
            }
            ElementField::Look(value) => {
                ElementField::Look(std::mem::replace(&mut self.look, value))
            }
            ElementField::PictureKind(value) => {
                ElementField::PictureKind(std::mem::replace(&mut self.picture_kind, value))
            }
            ElementField::Border(value) => {
                ElementField::Border(std::mem::replace(&mut self.border, value))
            }
            ElementField::Background(value) => {
                ElementField::Background(std::mem::replace(&mut self.background, value))
            }
            ElementField::Strength(value) => {
                ElementField::Strength(std::mem::replace(&mut self.strength, value))
            }
            ElementField::Spaces(value) => {
                ElementField::Spaces(std::mem::replace(&mut self.spaces, value))
            }
            ElementField::Min(value) => ElementField::Min(std::mem::replace(&mut self.min, value)),
            ElementField::Max(value) => ElementField::Max(std::mem::replace(&mut self.max, value)),
            ElementField::Source(value) => {
                ElementField::Source(std::mem::replace(&mut self.source, value))
            }
            ElementField::Rows(value) => {
                ElementField::Rows(std::mem::replace(&mut self.rows, value))
            }
            ElementField::Columns(value) => {
                ElementField::Columns(std::mem::replace(&mut self.columns, value))
            }
            ElementField::Cell(value) => {
                ElementField::Cell(std::mem::replace(&mut self.cell, value))
            }
            ElementField::Flow(value) => {
                ElementField::Flow(std::mem::replace(&mut self.flow, value))
            }
            ElementField::Places(value) => {
                ElementField::Places(std::mem::replace(&mut self.places, value))
            }
            ElementField::Target(value) => {
                ElementField::Target(std::mem::replace(&mut self.target, value))
            }
            ElementField::Up(value) => ElementField::Up(std::mem::replace(&mut self.up, value)),
            ElementField::Down(value) => {
                ElementField::Down(std::mem::replace(&mut self.down, value))
            }
            ElementField::Thumb(value) => {
                ElementField::Thumb(std::mem::replace(&mut self.thumb, value))
            }
            ElementField::Travel(value) => {
                ElementField::Travel(std::mem::replace(&mut self.travel, value))
            }
            ElementField::Step(value) => {
                ElementField::Step(std::mem::replace(&mut self.step, value))
            }
            ElementField::Repeat(value) => {
                ElementField::Repeat(std::mem::replace(&mut self.repeat, value))
            }
            ElementField::Knob(value) => {
                ElementField::Knob(std::mem::replace(&mut self.knob, value))
            }
            ElementField::Segments(value) => {
                ElementField::Segments(std::mem::replace(&mut self.segments, value))
            }
            ElementField::Length(value) => {
                ElementField::Length(std::mem::replace(&mut self.length, value))
            }
            ElementField::Direction(value) => {
                ElementField::Direction(std::mem::replace(&mut self.direction, value))
            }
            ElementField::Pose(value) => {
                ElementField::Pose(std::mem::replace(&mut self.pose, value))
            }
            ElementField::Special(value) => {
                ElementField::Special(std::mem::replace(&mut self.special, value))
            }
            ElementField::Settings(value) => {
                ElementField::Settings(std::mem::replace(&mut self.settings, value))
            }
            ElementField::Action(value) => {
                ElementField::Action(std::mem::replace(&mut self.action, value))
            }
            ElementField::RightAction(value) => {
                ElementField::RightAction(std::mem::replace(&mut self.right_action, value))
            }
            ElementField::DoubleAction(value) => {
                ElementField::DoubleAction(std::mem::replace(&mut self.double_action, value))
            }
            ElementField::Hint(value) => {
                ElementField::Hint(std::mem::replace(&mut self.hint, value))
            }
            ElementField::Tooltip(value) => {
                ElementField::Tooltip(std::mem::replace(&mut self.tooltip, value))
            }
            ElementField::Sound(value) => {
                ElementField::Sound(std::mem::replace(&mut self.sound, value))
            }
            ElementField::Drag(value) => {
                ElementField::Drag(std::mem::replace(&mut self.drag, value))
            }
            ElementField::Drop(value) => {
                ElementField::Drop(std::mem::replace(&mut self.drop, value))
            }
            ElementField::Shift(value) => {
                ElementField::Shift(std::mem::replace(&mut self.shift, value))
            }
            ElementField::When(value) => {
                ElementField::When(std::mem::replace(&mut self.when, value))
            }
        }
    }
}

/// Which kind of file/key a reset or rename applies to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuiFileKind {
    Theme,
    Sprites,
    Values,
    Actions,
    Messages,
    Texts,
    Sounds,
    Screen(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenameKind {
    Screen,
    Value,
    Action,
    Message,
    Sprite,
    Style,
    Sound,
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum FileSnapshot {
    Theme(GuiTheme),
    Sprites(BTreeMap<String, SpriteDef>),
    Values(BTreeMap<String, ValueDef>),
    Actions(BTreeMap<String, ActionDef>),
    Messages(MessagesFile),
    Texts(BTreeMap<String, TextDef>),
    Sounds(BTreeMap<String, SoundDef>),
    Screen(Option<Screen>),
}

/// An undoable GUI edit. `apply_edit` returns the inverse operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuiEdit {
    ChangeField {
        screen: String,
        element: String,
        value: ElementField,
    },
    MoveElement {
        screen: String,
        element: String,
        dx: i32,
        dy: i32,
    },
    ResizeElement {
        screen: String,
        element: String,
        rect: Rect,
    },
    AddElement {
        screen: String,
        index: usize,
        element: Element,
    },
    DeleteElement {
        screen: String,
        element: String,
    },
    DuplicateElement {
        screen: String,
        element: String,
        new_id: String,
    },
    ReorderElement {
        screen: String,
        element: String,
        to_index: usize,
    },
    ReparentElement {
        screen: String,
        element: String,
        parent: Option<String>,
    },
    ResetElement {
        screen: String,
        element: String,
    },
    ResetFile {
        file: GuiFileKind,
    },
    RenameKey {
        kind: RenameKind,
        old: String,
        new: String,
    },
    /// Inverse of an operation that replaced an element.
    ReplaceElement {
        screen: String,
        index: usize,
        element: Element,
    },
    /// Inverse of ResetFile.
    RestoreFile {
        file: GuiFileKind,
        snapshot: FileSnapshot,
    },
}

fn element_index(screen: &Screen, id: &str) -> Option<usize> {
    screen.elements.iter().position(|element| element.id == id)
}

fn valid_new_key(kind: &RenameKind, key: &str) -> bool {
    if key.is_empty() {
        return false;
    }
    match kind {
        RenameKind::Value => key
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '.'),
        _ => key
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '.'),
    }
}

/// Applies one edit and returns the inverse edit to undo it.
pub fn apply_edit(
    data: &mut GuiData,
    builtin: &GuiData,
    edit: GuiEdit,
) -> Result<GuiEdit, EditError> {
    match edit {
        GuiEdit::ChangeField {
            screen,
            element,
            value,
        } => {
            let screen_ref = data
                .screens
                .get_mut(&screen)
                .ok_or_else(|| EditError::MissingScreen(screen.clone()))?;
            let element_ref = screen_ref
                .elements
                .iter_mut()
                .find(|candidate| candidate.id == element)
                .ok_or_else(|| EditError::MissingElement {
                    screen: screen.clone(),
                    element: element.clone(),
                })?;
            let old = element_ref.set_field(value);
            Ok(GuiEdit::ChangeField {
                screen,
                element,
                value: old,
            })
        }
        GuiEdit::MoveElement {
            screen,
            element,
            dx,
            dy,
        } => {
            let screen_ref = data
                .screens
                .get_mut(&screen)
                .ok_or_else(|| EditError::MissingScreen(screen.clone()))?;
            let element_ref = screen_ref
                .elements
                .iter_mut()
                .find(|candidate| candidate.id == element)
                .ok_or_else(|| EditError::MissingElement {
                    screen: screen.clone(),
                    element: element.clone(),
                })?;
            element_ref.rect[0] += dx;
            element_ref.rect[1] += dy;
            if let Some(hit) = &mut element_ref.hit {
                hit[0] += dx;
                hit[1] += dy;
            }
            if let Some(hit) = &mut element_ref.hover_hit {
                hit[0] += dx;
                hit[1] += dy;
            }
            Ok(GuiEdit::MoveElement {
                screen,
                element,
                dx: -dx,
                dy: -dy,
            })
        }
        GuiEdit::ResizeElement {
            screen,
            element,
            rect,
        } => {
            let screen_ref = data
                .screens
                .get_mut(&screen)
                .ok_or_else(|| EditError::MissingScreen(screen.clone()))?;
            let element_ref = screen_ref
                .elements
                .iter_mut()
                .find(|candidate| candidate.id == element)
                .ok_or_else(|| EditError::MissingElement {
                    screen: screen.clone(),
                    element: element.clone(),
                })?;
            let old = std::mem::replace(&mut element_ref.rect, rect);
            Ok(GuiEdit::ResizeElement {
                screen,
                element,
                rect: old,
            })
        }
        GuiEdit::AddElement {
            screen,
            index,
            element,
        } => {
            let screen_ref = data
                .screens
                .get_mut(&screen)
                .ok_or_else(|| EditError::MissingScreen(screen.clone()))?;
            if screen_ref
                .elements
                .iter()
                .any(|candidate| candidate.id == element.id)
            {
                return Err(EditError::DuplicateElement {
                    screen,
                    element: element.id,
                });
            }
            let id = element.id.clone();
            let index = index.min(screen_ref.elements.len());
            screen_ref.elements.insert(index, element);
            Ok(GuiEdit::DeleteElement {
                screen,
                element: id,
            })
        }
        GuiEdit::DeleteElement { screen, element } => {
            let screen_ref = data
                .screens
                .get_mut(&screen)
                .ok_or_else(|| EditError::MissingScreen(screen.clone()))?;
            let index =
                element_index(screen_ref, &element).ok_or_else(|| EditError::MissingElement {
                    screen: screen.clone(),
                    element: element.clone(),
                })?;
            let removed = screen_ref.elements.remove(index);
            Ok(GuiEdit::AddElement {
                screen,
                index,
                element: removed,
            })
        }
        GuiEdit::DuplicateElement {
            screen,
            element,
            new_id,
        } => {
            let screen_ref = data
                .screens
                .get_mut(&screen)
                .ok_or_else(|| EditError::MissingScreen(screen.clone()))?;
            if screen_ref
                .elements
                .iter()
                .any(|candidate| candidate.id == new_id)
            {
                return Err(EditError::DuplicateElement {
                    screen,
                    element: new_id,
                });
            }
            let index =
                element_index(screen_ref, &element).ok_or_else(|| EditError::MissingElement {
                    screen: screen.clone(),
                    element: element.clone(),
                })?;
            let mut copy = screen_ref.elements[index].clone();
            copy.id = new_id.clone();
            screen_ref.elements.insert(index + 1, copy);
            Ok(GuiEdit::DeleteElement {
                screen,
                element: new_id,
            })
        }
        GuiEdit::ReorderElement {
            screen,
            element,
            to_index,
        } => {
            let screen_ref = data
                .screens
                .get_mut(&screen)
                .ok_or_else(|| EditError::MissingScreen(screen.clone()))?;
            let old_index =
                element_index(screen_ref, &element).ok_or_else(|| EditError::MissingElement {
                    screen: screen.clone(),
                    element: element.clone(),
                })?;
            let item = screen_ref.elements.remove(old_index);
            let target = to_index.min(screen_ref.elements.len());
            screen_ref.elements.insert(target, item);
            Ok(GuiEdit::ReorderElement {
                screen,
                element,
                to_index: old_index,
            })
        }
        GuiEdit::ReparentElement {
            screen,
            element,
            parent,
        } => {
            let screen_ref = data
                .screens
                .get_mut(&screen)
                .ok_or_else(|| EditError::MissingScreen(screen.clone()))?;
            let index =
                element_index(screen_ref, &element).ok_or_else(|| EditError::MissingElement {
                    screen: screen.clone(),
                    element: element.clone(),
                })?;
            if parent.as_deref() == Some(element.as_str()) {
                return Err(EditError::SelfParent { element });
            }
            if let Some(parent_id) = &parent {
                let mut cursor = Some(parent_id.clone());
                let mut guard = 0;
                while let Some(current) = cursor {
                    guard += 1;
                    if guard > 64 {
                        break;
                    }
                    if current == element {
                        return Err(EditError::ParentLoop {
                            element,
                            parent: parent_id.clone(),
                        });
                    }
                    cursor = screen_ref
                        .elements
                        .iter()
                        .find(|candidate| candidate.id == current)
                        .and_then(|candidate| candidate.parent.clone());
                }
            }
            let old = std::mem::replace(&mut screen_ref.elements[index].parent, parent);
            Ok(GuiEdit::ReparentElement {
                screen,
                element,
                parent: old,
            })
        }
        GuiEdit::ResetElement { screen, element } => {
            let screen_ref = data
                .screens
                .get_mut(&screen)
                .ok_or_else(|| EditError::MissingScreen(screen.clone()))?;
            let index =
                element_index(screen_ref, &element).ok_or_else(|| EditError::MissingElement {
                    screen: screen.clone(),
                    element: element.clone(),
                })?;
            let default = builtin
                .screens
                .get(&screen)
                .and_then(|builtin_screen| {
                    builtin_screen
                        .elements
                        .iter()
                        .find(|item| item.id == element)
                })
                .cloned()
                .ok_or_else(|| EditError::NoDefault(format!("{screen}.{element}")))?;
            let old = std::mem::replace(&mut screen_ref.elements[index], default);
            Ok(GuiEdit::ReplaceElement {
                screen,
                index,
                element: old,
            })
        }
        GuiEdit::ResetFile { file } => {
            let snapshot = match &file {
                GuiFileKind::Theme => FileSnapshot::Theme(data.theme.clone()),
                GuiFileKind::Sprites => FileSnapshot::Sprites(data.sprites.clone()),
                GuiFileKind::Values => FileSnapshot::Values(data.values.clone()),
                GuiFileKind::Actions => FileSnapshot::Actions(data.actions.clone()),
                GuiFileKind::Messages => FileSnapshot::Messages(data.messages.clone()),
                GuiFileKind::Texts => FileSnapshot::Texts(data.texts.clone()),
                GuiFileKind::Sounds => FileSnapshot::Sounds(data.sounds.clone()),
                GuiFileKind::Screen(key) => FileSnapshot::Screen(data.screens.get(key).cloned()),
            };
            match &file {
                GuiFileKind::Theme => data.theme = builtin.theme.clone(),
                GuiFileKind::Sprites => data.sprites = builtin.sprites.clone(),
                GuiFileKind::Values => data.values = builtin.values.clone(),
                GuiFileKind::Actions => data.actions = builtin.actions.clone(),
                GuiFileKind::Messages => data.messages = builtin.messages.clone(),
                GuiFileKind::Texts => data.texts = builtin.texts.clone(),
                GuiFileKind::Sounds => data.sounds = builtin.sounds.clone(),
                GuiFileKind::Screen(key) => match builtin.screens.get(key) {
                    Some(screen) => {
                        data.screens.insert(key.clone(), screen.clone());
                    }
                    None => {
                        data.screens.remove(key);
                    }
                },
            }
            Ok(GuiEdit::RestoreFile { file, snapshot })
        }
        GuiEdit::ReplaceElement {
            screen,
            index,
            element,
        } => {
            let screen_ref = data
                .screens
                .get_mut(&screen)
                .ok_or_else(|| EditError::MissingScreen(screen.clone()))?;
            if index > screen_ref.elements.len() {
                return Err(EditError::MissingElement {
                    screen,
                    element: element.id,
                });
            }
            let old = if index == screen_ref.elements.len() {
                // Adding at the end when undoing a delete.
                let id = element.id.clone();
                screen_ref.elements.insert(index, element);
                return Ok(GuiEdit::DeleteElement {
                    screen,
                    element: id,
                });
            } else {
                std::mem::replace(&mut screen_ref.elements[index], element)
            };
            Ok(GuiEdit::ReplaceElement {
                screen,
                index,
                element: old,
            })
        }
        GuiEdit::RestoreFile { file, snapshot } => {
            let inverse = match snapshot {
                FileSnapshot::Theme(value) => {
                    let old = std::mem::replace(&mut data.theme, value);
                    FileSnapshot::Theme(old)
                }
                FileSnapshot::Sprites(value) => {
                    let old = std::mem::replace(&mut data.sprites, value);
                    FileSnapshot::Sprites(old)
                }
                FileSnapshot::Values(value) => {
                    let old = std::mem::replace(&mut data.values, value);
                    FileSnapshot::Values(old)
                }
                FileSnapshot::Actions(value) => {
                    let old = std::mem::replace(&mut data.actions, value);
                    FileSnapshot::Actions(old)
                }
                FileSnapshot::Messages(value) => {
                    let old = std::mem::replace(&mut data.messages, value);
                    FileSnapshot::Messages(old)
                }
                FileSnapshot::Texts(value) => {
                    let old = std::mem::replace(&mut data.texts, value);
                    FileSnapshot::Texts(old)
                }
                FileSnapshot::Sounds(value) => {
                    let old = std::mem::replace(&mut data.sounds, value);
                    FileSnapshot::Sounds(old)
                }
                FileSnapshot::Screen(value) => match &file {
                    GuiFileKind::Screen(key) => {
                        let old = match value {
                            Some(screen) => data.screens.insert(key.clone(), screen),
                            None => data.screens.remove(key),
                        };
                        FileSnapshot::Screen(old)
                    }
                    _ => FileSnapshot::Screen(None),
                },
            };
            Ok(GuiEdit::RestoreFile {
                file,
                snapshot: inverse,
            })
        }
        GuiEdit::RenameKey { kind, old, new } => {
            if !valid_new_key(&kind, &new) {
                return Err(EditError::InvalidKey {
                    key: new,
                    kind: "a key",
                });
            }
            if old == new {
                return Ok(GuiEdit::RenameKey { kind, old, new });
            }
            rename_key(data, &kind, &old, &new)?;
            Ok(GuiEdit::RenameKey {
                kind,
                old: new,
                new: old,
            })
        }
    }
}

fn rename_in_map<T>(map: &mut BTreeMap<String, T>, old: &str, new: &str) -> Result<(), EditError> {
    if !map.contains_key(old) {
        return Err(EditError::MissingKey(old.to_owned()));
    }
    if map.contains_key(new) {
        return Err(EditError::DuplicateKey(new.to_owned()));
    }
    let value = map
        .remove(old)
        .ok_or_else(|| EditError::MissingKey(old.to_owned()))?;
    map.insert(new.to_owned(), value);
    Ok(())
}

fn rename_key(
    data: &mut GuiData,
    kind: &RenameKind,
    old: &str,
    new: &str,
) -> Result<(), EditError> {
    match kind {
        RenameKind::Style => {
            rename_in_map(&mut data.theme.styles, old, new)?;
            for screen in data.screens.values_mut() {
                for element in &mut screen.elements {
                    rewrite_element_style(element, old, new);
                }
            }
        }
        RenameKind::Sound => {
            rename_in_map(&mut data.sounds, old, new)?;
            for screen in data.screens.values_mut() {
                for element in &mut screen.elements {
                    if element.sound.as_deref() == Some(old) {
                        element.sound = Some(new.to_owned());
                    }
                    for case in &mut element.cases {
                        if let Some(Some(sound)) = &mut case.fields.sound
                            && sound == old
                        {
                            *sound = new.to_owned();
                        }
                    }
                }
            }
        }
        RenameKind::Sprite => {
            rename_in_map(&mut data.sprites, old, new)?;
            for value in data.values.values_mut() {
                for choice in &mut value.choices {
                    if choice == old {
                        *choice = new.to_owned();
                    }
                }
                if let Some(GuiValue::Text(text)) = &mut value.sample
                    && text == old
                {
                    *text = new.to_owned();
                }
            }
            for screen in data.screens.values_mut() {
                for element in &mut screen.elements {
                    rewrite_element_sprite(element, old, new);
                }
            }
        }
        RenameKind::Action => {
            rename_in_map(&mut data.actions, old, new)?;
            for screen in data.screens.values_mut() {
                for element in &mut screen.elements {
                    rewrite_element_action(element, old, new);
                }
            }
        }
        RenameKind::Message => {
            if !data.messages.messages.contains_key(old) {
                return Err(EditError::MissingKey(old.to_owned()));
            }
            if data.messages.messages.contains_key(new) {
                return Err(EditError::DuplicateKey(new.to_owned()));
            }
            let mut message = data
                .messages
                .messages
                .remove(old)
                .ok_or_else(|| EditError::MissingKey(old.to_owned()))?;
            message.key = new.to_owned();
            data.messages.messages.insert(new.to_owned(), message);
            for action in data.actions.values_mut() {
                for item in &mut action.messages {
                    if item == old {
                        *item = new.to_owned();
                    }
                }
            }
            for screen in data.screens.values_mut() {
                for element in &mut screen.elements {
                    if element.hint.as_deref() == Some(old) {
                        element.hint = Some(new.to_owned());
                    }
                    for case in &mut element.cases {
                        if let Some(Some(hint)) = &mut case.fields.hint
                            && hint == old
                        {
                            *hint = new.to_owned();
                        }
                    }
                }
            }
        }
        RenameKind::Text => {
            rename_in_map(&mut data.texts, old, new)?;
            rewrite_all_templates(data, old, new, true);
        }
        RenameKind::Screen => {
            if !data.screens.contains_key(old) {
                return Err(EditError::MissingKey(old.to_owned()));
            }
            if data.screens.contains_key(new) {
                return Err(EditError::DuplicateKey(new.to_owned()));
            }
            let mut screen = data
                .screens
                .remove(old)
                .ok_or_else(|| EditError::MissingKey(old.to_owned()))?;
            screen.key = new.to_owned();
            data.screens.insert(new.to_owned(), screen);
            for action in data.actions.values_mut() {
                for item in action.opens.iter_mut().chain(action.closes.iter_mut()) {
                    if item == old {
                        *item = new.to_owned();
                    }
                }
            }
            for screen in data.screens.values_mut() {
                for behind in &mut screen.behind {
                    if behind == old {
                        *behind = new.to_owned();
                    }
                }
                for close in &mut screen.closes {
                    if close == old {
                        *close = new.to_owned();
                    }
                }
                for preview in &mut screen.previews {
                    for open in &mut preview.open {
                        if open == old {
                            *open = new.to_owned();
                        }
                    }
                }
                for element in &mut screen.elements {
                    if let Some(tooltip) = &mut element.tooltip
                        && tooltip.screen == old
                    {
                        tooltip.screen = new.to_owned();
                    }
                }
            }
            // Rewrite screen-local value names old.page/old.scroll.
            let old_page = format!("{old}.page");
            let new_page = format!("{new}.page");
            let old_scroll = format!("{old}.scroll");
            let new_scroll = format!("{new}.scroll");
            rewrite_value_key(data, &old_page, &new_page);
            rewrite_value_key(data, &old_scroll, &new_scroll);
        }
        RenameKind::Value => {
            rename_in_map(&mut data.values, old, new)?;
            if let Some(value) = data.values.get_mut(new) {
                value.key = new.to_owned();
            }
            rewrite_value_key(data, old, new);
        }
    }
    Ok(())
}

fn rewrite_value_key(data: &mut GuiData, old: &str, new: &str) {
    // Value map itself is already renamed by the caller; rewrite references.
    for value in data.values.values_mut() {
        if let Some(GuiValue::Map(map)) = &mut value.sample
            && let Some(item) = map.remove(old)
        {
            map.insert(new.to_owned(), item);
        }
    }
    for screen in data.screens.values_mut() {
        for condition in &mut screen.when {
            rewrite_condition_values(condition, old, new);
        }
        for layout in &mut screen.layouts {
            for condition in &mut layout.when {
                rewrite_condition_values(condition, old, new);
            }
        }
        for preview in &mut screen.previews {
            if let Some(value) = preview.values.remove(old) {
                preview.values.insert(new.to_owned(), value);
            }
        }
        for element in &mut screen.elements {
            rewrite_element_values(element, old, new);
        }
    }
    for message in data.messages.messages.values_mut() {
        for condition in &mut message.when {
            rewrite_condition_values(condition, old, new);
        }
        message.text = replace_template_key(&message.text, old, new, false);
    }
    rewrite_all_templates(data, old, new, false);
}

fn rewrite_all_templates(data: &mut GuiData, old: &str, new: &str, text: bool) {
    for value in data.values.values_mut() {
        if let Some(GuiValue::Text(sample)) = &mut value.sample {
            *sample = replace_template_key(sample, old, new, text);
        }
    }
    for screen in data.screens.values_mut() {
        for element in &mut screen.elements {
            for template in [&mut element.text, &mut element.hint, &mut element.caption]
                .into_iter()
                .flatten()
            {
                *template = replace_template_key(template, old, new, text);
            }
            for case in &mut element.cases {
                if let Some(template) = &mut case.fields.text {
                    *template = replace_template_key(template, old, new, text);
                }
                if let Some(Some(template)) = &mut case.fields.hint {
                    *template = replace_template_key(template, old, new, text);
                }
                if let Some(template) = &mut case.fields.caption {
                    *template = replace_template_key(template, old, new, text);
                }
            }
        }
    }
    for message in data.messages.messages.values_mut() {
        message.text = replace_template_key(&message.text, old, new, text);
    }
}

fn replace_template_key(template: &str, old: &str, new: &str, is_text: bool) -> String {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '{' {
            if chars.peek() == Some(&'{') {
                out.push('{');
                chars.next();
                out.push('{');
                continue;
            }
            let mut inner = String::new();
            let mut closed = false;
            for next in chars.by_ref() {
                if next == '}' {
                    closed = true;
                    break;
                }
                inner.push(next);
            }
            if !closed {
                out.push('{');
                out.push_str(&inner);
                continue;
            }
            if is_text {
                if let Some(name) = inner.strip_prefix("text:") {
                    if name == old {
                        out.push_str("{text:");
                        out.push_str(new);
                        out.push('}');
                    } else {
                        out.push('{');
                        out.push_str(&inner);
                        out.push('}');
                    }
                    continue;
                }
            } else {
                let (key, filter) = match inner.split_once('|') {
                    Some((key, filter)) => (key, Some(filter)),
                    None => (inner.as_str(), None),
                };
                if key == old {
                    out.push('{');
                    out.push_str(new);
                    if let Some(filter) = filter {
                        out.push('|');
                        out.push_str(filter);
                    }
                    out.push('}');
                    continue;
                }
            }
            out.push('{');
            out.push_str(&inner);
            out.push('}');
        } else {
            out.push(ch);
        }
    }
    out
}

fn rewrite_condition_values(condition: &mut Condition, old: &str, new: &str) {
    match condition {
        Condition::All(items) | Condition::Any(items) => {
            for item in items {
                rewrite_condition_values(item, old, new);
            }
        }
        Condition::Test(test) => {
            if let Subject::Value(key) = &mut test.subject
                && key == old
            {
                *key = new.to_owned();
            }
            let rewrite_operand = |operand: &mut Operand| {
                if let Operand::Value(key) = operand
                    && key == old
                {
                    *key = new.to_owned();
                }
            };
            match &mut test.op {
                ConditionOp::Is(operand)
                | ConditionOp::Not(operand)
                | ConditionOp::MoreThan(operand)
                | ConditionOp::LessThan(operand) => rewrite_operand(operand),
                ConditionOp::Empty(_) => {}
            }
        }
    }
}

fn rewrite_numeric_ref(value: &mut Option<NumericRef>, old: &str, new: &str) {
    if let Some(NumericRef::Value(key)) = value
        && key == old
    {
        *key = new.to_owned();
    }
}

fn rewrite_element_values(element: &mut Element, old: &str, new: &str) {
    for template in [&mut element.text, &mut element.hint, &mut element.caption]
        .into_iter()
        .flatten()
    {
        *template = replace_template_key(template, old, new, false);
    }
    for condition in &mut element.when {
        rewrite_condition_values(condition, old, new);
    }
    for rule in &mut element.shift {
        if rule.value == old {
            rule.value = new.to_owned();
        }
    }
    if element.source.as_deref() == Some(old) {
        element.source = Some(new.to_owned());
    }
    if element.value.as_deref() == Some(old) {
        element.value = Some(new.to_owned());
    }
    rewrite_numeric_ref(&mut element.min, old, new);
    rewrite_numeric_ref(&mut element.max, old, new);
    rewrite_numeric_ref(&mut element.frame, old, new);
    rewrite_numeric_ref(&mut element.direction, old, new);
    if let Some(settings) = &mut element.settings {
        rewrite_settings(settings, old, new);
    }
    for case in &mut element.cases {
        for condition in &mut case.when {
            rewrite_condition_values(condition, old, new);
        }
        if let Some(template) = &mut case.fields.text {
            *template = replace_template_key(template, old, new, false);
        }
        if let Some(Some(template)) = &mut case.fields.hint {
            *template = replace_template_key(template, old, new, false);
        }
        if let Some(template) = &mut case.fields.caption {
            *template = replace_template_key(template, old, new, false);
        }
        if let Some(src) = &mut case.fields.source
            && src == old
        {
            *src = new.to_owned();
        }
        if let Some(val) = &mut case.fields.value
            && val == old
        {
            *val = new.to_owned();
        }
        rewrite_numeric_ref(&mut case.fields.min, old, new);
        rewrite_numeric_ref(&mut case.fields.max, old, new);
        rewrite_numeric_ref(&mut case.fields.frame, old, new);
        rewrite_numeric_ref(&mut case.fields.direction, old, new);
    }
}

fn rewrite_settings(settings: &mut SettingMap, old: &str, new: &str) {
    for value in settings.values_mut() {
        match value {
            SettingValue::Text(text) => {
                if text == old {
                    *text = new.to_owned();
                } else {
                    *text = replace_template_key(text, old, new, false);
                }
            }
            SettingValue::List(items) => {
                for item in items {
                    if let SettingValue::Text(text) = item
                        && text == old
                    {
                        *text = new.to_owned();
                    }
                }
            }
            SettingValue::Table(map) => rewrite_settings(map, old, new),
            SettingValue::Number(_) | SettingValue::Flag(_) => {}
        }
    }
}

fn rewrite_element_style(element: &mut Element, old: &str, new: &str) {
    if let Some(style) = &mut element.style
        && style == old
    {
        *style = new.to_owned();
    }
    for case in &mut element.cases {
        if let Some(style) = &mut case.fields.style
            && style == old
        {
            *style = new.to_owned();
        }
    }
}

fn rewrite_element_sprite(element: &mut Element, old: &str, new: &str) {
    if let Some(sprite) = &mut element.sprite
        && sprite == old
    {
        *sprite = new.to_owned();
    }
    for part in [&mut element.up, &mut element.down, &mut element.thumb]
        .into_iter()
        .flatten()
    {
        if part.sprite == old {
            part.sprite = new.to_owned();
        }
    }
    if let Some(knob) = &mut element.knob
        && knob.sprite == old
    {
        knob.sprite = new.to_owned();
    }
    for case in &mut element.cases {
        if let Some(sprite) = &mut case.fields.sprite
            && sprite == old
        {
            *sprite = new.to_owned();
        }
    }
}

fn rewrite_element_action(element: &mut Element, old: &str, new: &str) {
    for slot in [
        &mut element.action,
        &mut element.right_action,
        &mut element.double_action,
    ] {
        if slot.as_deref() == Some(old) {
            *slot = Some(new.to_owned());
        }
    }
    for rule in &mut element.drop {
        if rule.action == old {
            rule.action = new.to_owned();
        }
    }
    for part in [&mut element.up, &mut element.down, &mut element.thumb]
        .into_iter()
        .flatten()
    {
        if part.action.as_deref() == Some(old) {
            part.action = Some(new.to_owned());
        }
    }
    for case in &mut element.cases {
        for slot in [
            &mut case.fields.action,
            &mut case.fields.right_action,
            &mut case.fields.double_action,
        ] {
            if let Some(Some(action)) = slot
                && action == old
            {
                *action = new.to_owned();
            }
        }
        if let Some(drop) = &mut case.fields.drop {
            for rule in drop {
                if rule.action == old {
                    rule.action = new.to_owned();
                }
            }
        }
    }
}
