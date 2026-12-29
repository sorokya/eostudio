//! The resolved GUI export model shared by JSON, XML, schema and viewer code.
//!
//! The model is built from [`eostudio_core::gui::GuiData`] and the project's
//! resolved string tables. Every source model struct is destructured
//! completely (no `..`) so that a field added to `eostudio-core` stops this
//! module from compiling until the field is carried into the export.

use std::collections::{BTreeMap, BTreeSet};

use eostudio_core::gui::run::builtin_effect_files_for_preset;
use eostudio_core::gui::{
    ActionDef, Align, BarColor, CaseFields, Condition, ConditionOp, DragKind, EditFilter, EditLook,
    EditRounded, EditStrength, Effect, EffectKind, Element, ElementCase, ElementKind, Follow,
    GuiData, GuiTheme, GuiValue, ListFlow, ListSpan, MessageCategory, MessageDef, MessageTrigger,
    MessagesFile, NumericRef, Operand, OperandValue, PictureKind, Preview, Screen, ScreenKind,
    ScreenLayout, SettingValue, ShiftRule, SoundDef, Spaces, SpriteDef, SpriteFrames, StateRef,
    Subject, TextCase, TextDef, TextStyle, TooltipRef, Transparent, ValueDef, ValueField,
    ValueType,
};
use serde::{Deserialize, Serialize};

use super::GuiExportError;

pub const EXPORT_FORMAT: &str = "eostudio-gui-export";
pub const EXPORT_VERSION: u32 = 1;
pub const SCREEN_WIDTH: i32 = 640;
pub const SCREEN_HEIGHT: i32 = 480;

pub type Rect = [i32; 4];
pub type Pair = [i32; 2];
pub type Places = BTreeMap<String, Vec<Pair>>;

/// A plain resolved value (samples, settings, preview values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ExportValue {
    Flag(bool),
    Number(i64),
    Text(String),
    List(Vec<ExportValue>),
    Map(BTreeMap<String, ExportValue>),
}

impl ExportValue {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(value) => Some(value),
            _ => None,
        }
    }

    pub fn number(&self) -> Option<i64> {
        match self {
            Self::Number(value) => Some(*value),
            _ => None,
        }
    }

    pub fn flag(&self) -> Option<bool> {
        match self {
            Self::Flag(value) => Some(*value),
            _ => None,
        }
    }
}

fn export_value(value: &GuiValue) -> ExportValue {
    match value {
        GuiValue::Text(text) => ExportValue::Text(text.clone()),
        GuiValue::Number(number) => ExportValue::Number(*number),
        GuiValue::Flag(flag) => ExportValue::Flag(*flag),
        GuiValue::List(items) => ExportValue::List(items.iter().map(export_value).collect()),
        GuiValue::Map(map) => ExportValue::Map(
            map.iter()
                .map(|(key, value)| (key.clone(), export_value(value)))
                .collect(),
        ),
    }
}

fn export_setting(value: &SettingValue) -> ExportValue {
    match value {
        SettingValue::Text(text) => ExportValue::Text(text.clone()),
        SettingValue::Number(number) => ExportValue::Number(*number),
        SettingValue::Flag(flag) => ExportValue::Flag(*flag),
        SettingValue::List(items) => ExportValue::List(items.iter().map(export_setting).collect()),
        SettingValue::Table(map) => ExportValue::Map(
            map.iter()
                .map(|(key, value)| (key.clone(), export_setting(value)))
                .collect(),
        ),
    }
}

/// A `{ "value": "key" }` reference inside the export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValueRef {
    pub value: String,
}

/// A string literal or a value reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ExportTextOrValue {
    Text(String),
    Value(ValueRef),
}

/// A direction literal (right/left/up/down), a fixed number, or a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ExportDirection {
    Number(i64),
    Text(String),
    Value(ValueRef),
}

/// A number, or a value reference where the data allows one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ExportNumberRef {
    Fixed(i64),
    Value(ValueRef),
}

impl ExportNumberRef {
    fn fixed(value: i64) -> Self {
        Self::Fixed(value)
    }

    fn from_numeric(value: &NumericRef) -> Self {
        match value {
            NumericRef::Fixed(number) => Self::Fixed(*number),
            NumericRef::Value(key) => Self::Value(ValueRef { value: key.clone() }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportTransparent {
    None,
    Black,
}

impl From<Transparent> for ExportTransparent {
    fn from(value: Transparent) -> Self {
        match value {
            Transparent::None => Self::None,
            Transparent::Black => Self::Black,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportAlign {
    Left,
    Center,
    Right,
    TopLeft,
}

impl From<Align> for ExportAlign {
    fn from(value: Align) -> Self {
        match value {
            Align::Left => Self::Left,
            Align::Center => Self::Center,
            Align::Right => Self::Right,
            Align::TopLeft => Self::TopLeft,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportValueType {
    Text,
    Number,
    Flag,
    Choice,
    Color,
    Graphic,
    Figure,
    List,
}

impl From<ValueType> for ExportValueType {
    fn from(value: ValueType) -> Self {
        match value {
            ValueType::Text => Self::Text,
            ValueType::Number => Self::Number,
            ValueType::Flag => Self::Flag,
            ValueType::Choice => Self::Choice,
            ValueType::Color => Self::Color,
            ValueType::Graphic => Self::Graphic,
            ValueType::Figure => Self::Figure,
            ValueType::List => Self::List,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportMessageTrigger {
    Hover,
    Click,
    Key,
    Map,
    Server,
    Time,
}

impl From<MessageTrigger> for ExportMessageTrigger {
    fn from(value: MessageTrigger) -> Self {
        match value {
            MessageTrigger::Hover => Self::Hover,
            MessageTrigger::Click => Self::Click,
            MessageTrigger::Key => Self::Key,
            MessageTrigger::Map => Self::Map,
            MessageTrigger::Server => Self::Server,
            MessageTrigger::Time => Self::Time,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportEditFilter {
    Any,
    Letters,
    Digits,
    LettersDigits,
    Name,
    Password,
    Email,
    Amount,
}

impl From<EditFilter> for ExportEditFilter {
    fn from(value: EditFilter) -> Self {
        match value {
            EditFilter::Any => Self::Any,
            EditFilter::Letters => Self::Letters,
            EditFilter::Digits => Self::Digits,
            EditFilter::LettersDigits => Self::LettersDigits,
            EditFilter::Name => Self::Name,
            EditFilter::Password => Self::Password,
            EditFilter::Email => Self::Email,
            EditFilter::Amount => Self::Amount,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportTextCase {
    AsTyped,
    Upper,
    Lower,
    FirstUpper,
    Name,
}

impl From<TextCase> for ExportTextCase {
    fn from(value: TextCase) -> Self {
        match value {
            TextCase::AsTyped => Self::AsTyped,
            TextCase::Upper => Self::Upper,
            TextCase::Lower => Self::Lower,
            TextCase::FirstUpper => Self::FirstUpper,
            TextCase::Name => Self::Name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportSpaces {
    Any,
    Single,
    None,
}

impl From<Spaces> for ExportSpaces {
    fn from(value: Spaces) -> Self {
        match value {
            Spaces::Any => Self::Any,
            Spaces::Single => Self::Single,
            Spaces::None => Self::None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportListFlow {
    Down,
    Right,
    Inventory,
}

impl From<ListFlow> for ExportListFlow {
    fn from(value: ListFlow) -> Self {
        match value {
            ListFlow::Down => Self::Down,
            ListFlow::Right => Self::Right,
            ListFlow::Inventory => Self::Inventory,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportDragKind {
    Window,
    Item,
    Spell,
    Skill,
    Scroll,
    None,
}

impl From<DragKind> for ExportDragKind {
    fn from(value: DragKind) -> Self {
        match value {
            DragKind::Window => Self::Window,
            DragKind::Item => Self::Item,
            DragKind::Spell => Self::Spell,
            DragKind::Skill => Self::Skill,
            DragKind::Scroll => Self::Scroll,
            DragKind::None => Self::None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportScreenKind {
    Screen,
    Panel,
    Window,
    Box,
    Popup,
    Overlay,
}

impl From<ScreenKind> for ExportScreenKind {
    fn from(value: ScreenKind) -> Self {
        match value {
            ScreenKind::Screen => Self::Screen,
            ScreenKind::Panel => Self::Panel,
            ScreenKind::Window => Self::Window,
            ScreenKind::Box => Self::Box,
            ScreenKind::Popup => Self::Popup,
            ScreenKind::Overlay => Self::Overlay,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportElementKind {
    Image,
    Fill,
    Button,
    Area,
    Label,
    Edit,
    List,
    Scrollbar,
    Slider,
    Bar,
    Picture,
    Toggle,
    Figure,
    Group,
    Special,
}

impl From<ElementKind> for ExportElementKind {
    fn from(value: ElementKind) -> Self {
        match value {
            ElementKind::Image => Self::Image,
            ElementKind::Fill => Self::Fill,
            ElementKind::Button => Self::Button,
            ElementKind::Area => Self::Area,
            ElementKind::Label => Self::Label,
            ElementKind::Edit => Self::Edit,
            ElementKind::List => Self::List,
            ElementKind::Scrollbar => Self::Scrollbar,
            ElementKind::Slider => Self::Slider,
            ElementKind::Bar => Self::Bar,
            ElementKind::Picture => Self::Picture,
            ElementKind::Toggle => Self::Toggle,
            ElementKind::Figure => Self::Figure,
            ElementKind::Group => Self::Group,
            ElementKind::Special => Self::Special,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AllCondition {
    pub all: Vec<ExportCondition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnyCondition {
    pub any: Vec<ExportCondition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportConditionTest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hovered: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is: Option<ExportOperand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not: Option<ExportOperand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more_than: Option<ExportOperand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub less_than: Option<ExportOperand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ExportCondition {
    All(AllCondition),
    Any(AnyCondition),
    Test(Box<ExportConditionTest>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ExportOperand {
    Flag(bool),
    Number(i64),
    Text(String),
    Value(ValueRef),
}

impl From<&Operand> for ExportOperand {
    fn from(operand: &Operand) -> Self {
        match operand {
            Operand::Value(key) => Self::Value(ValueRef { value: key.clone() }),
            Operand::Literal(value) => match value {
                OperandValue::Text(text) => Self::Text(text.clone()),
                OperandValue::Number(number) => Self::Number(*number),
                OperandValue::Flag(flag) => Self::Flag(*flag),
            },
        }
    }
}

fn export_condition(condition: &Condition) -> ExportCondition {
    match condition {
        Condition::All(items) => ExportCondition::All(AllCondition {
            all: items.iter().map(export_condition).collect(),
        }),
        Condition::Any(items) => ExportCondition::Any(AnyCondition {
            any: items.iter().map(export_condition).collect(),
        }),
        Condition::Test(test) => {
            let mut out = ExportConditionTest {
                value: None,
                hovered: None,
                pressed: None,
                focused: None,
                is: None,
                not: None,
                more_than: None,
                less_than: None,
                empty: None,
            };
            match &test.subject {
                Subject::Value(key) => out.value = Some(key.clone()),
                Subject::Hovered(id) => out.hovered = Some(id.clone()),
                Subject::Pressed(id) => out.pressed = Some(id.clone()),
                Subject::Focused(id) => out.focused = Some(id.clone()),
            }
            match &test.op {
                ConditionOp::Is(operand) => out.is = Some(ExportOperand::from(operand)),
                ConditionOp::Not(operand) => out.not = Some(ExportOperand::from(operand)),
                ConditionOp::MoreThan(operand) => {
                    out.more_than = Some(ExportOperand::from(operand));
                }
                ConditionOp::LessThan(operand) => {
                    out.less_than = Some(ExportOperand::from(operand));
                }
                ConditionOp::Empty(empty) => out.empty = Some(*empty),
            }
            ExportCondition::Test(Box::new(out))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportShiftRule {
    pub value: String,
    pub from: i64,
    pub x: i64,
    pub y: i64,
}

impl From<&ShiftRule> for ExportShiftRule {
    fn from(rule: &ShiftRule) -> Self {
        Self {
            value: rule.value.clone(),
            from: rule.from,
            x: rule.x,
            y: rule.y,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportTooltipRef {
    pub screen: String,
    #[serde(default)]
    pub at: Option<Pair>,
    #[serde(default)]
    pub flip: Option<Pair>,
}

impl From<&TooltipRef> for ExportTooltipRef {
    fn from(value: &TooltipRef) -> Self {
        Self {
            screen: value.screen.clone(),
            at: value.at,
            flip: value.flip,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportDropRule {
    pub kind: String,
    pub action: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportScrollPart {
    pub rect: Rect,
    #[serde(default)]
    pub hit: Option<Rect>,
    pub sprite: String,
    #[serde(default)]
    pub action: Option<String>,
}

impl From<&eostudio_core::gui::ScrollPart> for ExportScrollPart {
    fn from(value: &eostudio_core::gui::ScrollPart) -> Self {
        Self {
            rect: value.rect,
            hit: value.hit,
            sprite: value.sprite.clone(),
            action: value.action.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportSliderKnob {
    pub rect: Rect,
    #[serde(default)]
    pub hit: Option<Rect>,
    pub sprite: String,
}

impl From<&eostudio_core::gui::SliderKnob> for ExportSliderKnob {
    fn from(value: &eostudio_core::gui::SliderKnob) -> Self {
        Self {
            rect: value.rect,
            hit: value.hit,
            sprite: value.sprite.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportFollow {
    pub what: String,
    #[serde(default)]
    pub keys: Vec<[String; 2]>,
    #[serde(default)]
    pub offset: Option<Pair>,
    #[serde(default)]
    pub inside: Option<Rect>,
    #[serde(default)]
    pub flip: Option<Pair>,
}

impl From<&Follow> for ExportFollow {
    fn from(value: &Follow) -> Self {
        Self {
            what: value.what.clone(),
            keys: value.keys.clone(),
            offset: value.offset,
            inside: value.inside,
            flip: value.flip,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportListSpan {
    pub columns: String,
    pub rows: String,
}

impl From<&ListSpan> for ExportListSpan {
    fn from(value: &ListSpan) -> Self {
        Self {
            columns: value.columns.clone(),
            rows: value.rows.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportBarColor {
    pub below: i32,
    pub color: ExportTextOrValue,
}

impl From<&BarColor> for ExportBarColor {
    fn from(value: &BarColor) -> Self {
        Self {
            below: value.below,
            color: ExportTextOrValue::Text(value.color.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "effect", rename_all = "kebab-case")]
pub enum ExportEffectKind {
    Open {
        screen: String,
        #[serde(default)]
        page: Option<String>,
    },
    Close {
        #[serde(default)]
        screen: Option<String>,
    },
    Page {
        screen: String,
        page: String,
    },
    Set {
        value: String,
        #[serde(default)]
        literal: Option<ExportValue>,
        #[serde(default)]
        value_from: Option<String>,
        multiply: i64,
        add: i64,
        #[serde(default)]
        base: Option<String>,
        base_multiply: i64,
        #[serde(default)]
        max_from: Option<String>,
    },
    Toggle {
        value: String,
    },
    Step {
        value: String,
        by: i64,
        #[serde(default)]
        min: Option<i64>,
        #[serde(default)]
        max: Option<i64>,
        wrap: bool,
    },
    Focus {
        #[serde(default)]
        element: Option<String>,
    },
    Message {
        message: String,
    },
    Sound {
        sound: String,
    },
    Select {
        list: String,
    },
    Keypad {
        operation: String,
        value: String,
        #[serde(default)]
        column: Option<String>,
        #[serde(default)]
        row: Option<String>,
        #[serde(default)]
        max_length: Option<i32>,
    },
    Type {
        element: String,
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportEffect {
    pub when: Vec<ExportCondition>,
    #[serde(flatten)]
    pub kind: ExportEffectKind,
}

fn export_effect(effect: &Effect) -> ExportEffect {
    let Effect { when, kind } = effect;
    let kind = match kind {
        EffectKind::Open { screen, page } => ExportEffectKind::Open {
            screen: screen.clone(),
            page: page.clone(),
        },
        EffectKind::Close { screen } => ExportEffectKind::Close {
            screen: screen.clone(),
        },
        EffectKind::Page { screen, page } => ExportEffectKind::Page {
            screen: screen.clone(),
            page: page.clone(),
        },
        EffectKind::Set {
            value,
            literal,
            value_from,
            multiply,
            add,
            base,
            base_multiply,
            max_from,
        } => ExportEffectKind::Set {
            value: value.clone(),
            literal: literal.as_ref().map(export_value),
            value_from: value_from.clone(),
            multiply: *multiply,
            add: *add,
            base: base.clone(),
            base_multiply: *base_multiply,
            max_from: max_from.clone(),
        },
        EffectKind::Toggle { value } => ExportEffectKind::Toggle {
            value: value.clone(),
        },
        EffectKind::Step {
            value,
            by,
            min,
            max,
            wrap,
        } => ExportEffectKind::Step {
            value: value.clone(),
            by: *by,
            min: *min,
            max: *max,
            wrap: *wrap,
        },
        EffectKind::Focus { element } => ExportEffectKind::Focus {
            element: element.clone(),
        },
        EffectKind::Message { message } => ExportEffectKind::Message {
            message: message.clone(),
        },
        EffectKind::Sound { sound } => ExportEffectKind::Sound {
            sound: sound.clone(),
        },
        EffectKind::Select { list } => ExportEffectKind::Select { list: list.clone() },
        EffectKind::Keypad {
            operation,
            value,
            column,
            row,
            max_length,
        } => ExportEffectKind::Keypad {
            operation: operation.clone(),
            value: value.clone(),
            column: column.clone(),
            row: row.clone(),
            max_length: *max_length,
        },
        EffectKind::Type { element, text } => ExportEffectKind::Type {
            element: element.clone(),
            text: text.clone(),
        },
    };
    ExportEffect {
        when: when.iter().map(export_condition).collect(),
        kind,
    }
}

/// Effects attached to the actions present in this data set, in file order.
pub fn effects_by_action(
    data: &GuiData,
    preset: Option<&str>,
) -> Result<BTreeMap<String, Vec<ExportEffect>>, GuiExportError> {
    let preset = preset.unwrap_or_else(|| {
        if data
            .theme
            .edit_looks
            .values()
            .any(|look| look.rounded.is_some())
        {
            "0.0.28"
        } else {
            "0.3.x"
        }
    });
    let entries = builtin_effect_files_for_preset(preset).map_err(GuiExportError::Effects)?;
    let mut out: BTreeMap<String, Vec<ExportEffect>> = BTreeMap::new();
    for (action, effect) in entries {
        if data.actions.contains_key(&action) {
            out.entry(action).or_default().push(export_effect(&effect));
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportSpriteFrames {
    pub count: u32,
    pub step: Pair,
    pub ticks: u32,
}

impl From<&SpriteFrames> for ExportSpriteFrames {
    fn from(value: &SpriteFrames) -> Self {
        Self {
            count: value.count,
            step: value.step,
            ticks: value.ticks,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportSpriteCut {
    /// Image path relative to the export folder, or null when no picture was
    /// available at export time.
    pub image: Option<String>,
    /// Rectangle of the first frame inside `image`.
    pub rect: Rect,
    /// Rectangle of the first frame in the original game graphic.
    pub source_rect: Rect,
    /// Offset to the next frame inside `image`.
    pub frame_step: Pair,
    /// Offset to the next frame in the original game graphic.
    pub source_frame_step: Pair,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportSprite {
    pub key: String,
    pub name: String,
    pub file: u32,
    pub graphic: u32,
    pub transparent: ExportTransparent,
    pub rect: Rect,
    pub states: BTreeMap<String, Rect>,
    pub frames: Option<ExportSpriteFrames>,
    pub slices: Option<[i32; 4]>,
    /// Cut-outs by state name; `"normal"` is always present.
    pub cuts: BTreeMap<String, ExportSpriteCut>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportStyle {
    #[serde(default)]
    pub name: Option<String>,
    pub face: String,
    pub size: i32,
    pub color: String,
    pub color_hex: Option<String>,
    pub underline: bool,
    pub bold: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportEditRounded {
    pub radius: Pair,
    pub fill: String,
    pub line: String,
    pub inner_line: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportEditStrength {
    pub sprite: String,
    pub back: String,
    pub fill: String,
    pub place: Pair,
    pub back_place: Pair,
    pub fill_place: Pair,
    pub alpha: u8,
    pub fill_step: i32,
    pub words_place: Pair,
    pub words: Vec<String>,
    pub colors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportEditLook {
    pub body: Option<String>,
    pub end: Option<String>,
    pub text_offset: Pair,
    pub rounded: Option<ExportEditRounded>,
    pub strength: Option<ExportEditStrength>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportPictureKindRule {
    pub graphic: u32,
    pub multiply: i32,
    pub add: i32,
    pub frames: u32,
    pub frame_width: Option<i32>,
    pub crop: Option<Rect>,
    pub anchor: Option<Pair>,
    pub view: Option<Pair>,
    pub fit: Option<Pair>,
    pub trim_step: i32,
    pub trim_every: i32,
    pub trim_steps: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportTheme {
    pub colors: BTreeMap<String, String>,
    pub styles: BTreeMap<String, ExportStyle>,
    /// Fallback text style for labels or edits without a style or override.
    pub default_style: ExportStyle,
    pub edit_look: BTreeMap<String, ExportEditLook>,
    pub picture_kind: BTreeMap<String, ExportPictureKindRule>,
}

fn resolve_color_hex(theme: &GuiTheme, color: &str) -> Option<String> {
    if color.starts_with('#') {
        return Some(color.to_ascii_lowercase());
    }
    theme
        .colors
        .get(color)
        .map(|value| value.to_ascii_lowercase())
}

fn export_theme(theme: &GuiTheme) -> ExportTheme {
    let GuiTheme {
        colors,
        styles,
        edit_looks,
        picture_kinds,
    } = theme;
    let colors_out = colors
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect::<BTreeMap<_, _>>();
    let styles_out = styles
        .iter()
        .map(|(key, style)| {
            let TextStyle {
                name,
                face,
                size,
                color,
                underline,
                bold,
            } = style;
            (
                key.clone(),
                ExportStyle {
                    name: name.clone(),
                    face: face.clone(),
                    size: *size,
                    color: color.clone(),
                    color_hex: resolve_color_hex(theme, color),
                    underline: *underline,
                    bold: *bold,
                },
            )
        })
        .collect();
    let edit_look = edit_looks
        .iter()
        .map(|(key, look)| {
            let EditLook {
                body,
                end,
                text_offset,
                rounded,
                strength,
            } = look;
            (
                key.clone(),
                ExportEditLook {
                    body: body.clone(),
                    end: end.clone(),
                    text_offset: *text_offset,
                    rounded: rounded.as_ref().map(|rounded| {
                        let EditRounded {
                            radius,
                            fill,
                            line,
                            inner_line,
                        } = rounded;
                        ExportEditRounded {
                            radius: *radius,
                            fill: fill.clone(),
                            line: line.clone(),
                            inner_line: inner_line.clone(),
                        }
                    }),
                    strength: strength.as_ref().map(|strength| {
                        let EditStrength {
                            sprite,
                            back,
                            fill,
                            place,
                            back_place,
                            fill_place,
                            alpha,
                            fill_step,
                            words_place,
                            words,
                            colors,
                        } = strength;
                        ExportEditStrength {
                            sprite: sprite.clone(),
                            back: back.clone(),
                            fill: fill.clone(),
                            place: *place,
                            back_place: *back_place,
                            fill_place: *fill_place,
                            alpha: *alpha,
                            fill_step: *fill_step,
                            words_place: *words_place,
                            words: words.clone(),
                            colors: colors.clone(),
                        }
                    }),
                },
            )
        })
        .collect();
    let picture_kind = picture_kinds
        .iter()
        .map(|(key, kind)| {
            let PictureKind {
                graphic,
                multiply,
                add,
                frames,
                frame_width,
                crop,
                anchor,
                view,
                fit,
                trim_step,
                trim_every,
                trim_steps,
            } = kind;
            (
                key.clone(),
                ExportPictureKindRule {
                    graphic: *graphic,
                    multiply: *multiply,
                    add: *add,
                    frames: *frames,
                    frame_width: *frame_width,
                    crop: *crop,
                    anchor: *anchor,
                    view: *view,
                    fit: *fit,
                    trim_step: *trim_step,
                    trim_every: *trim_every,
                    trim_steps: *trim_steps,
                },
            )
        })
        .collect();
    ExportTheme {
        colors: colors_out,
        styles: styles_out,
        default_style: ExportStyle {
            name: None,
            face: "MS Sans Serif".to_owned(),
            size: 8,
            color: "#000000".to_owned(),
            color_hex: Some("#000000".to_owned()),
            underline: false,
            bold: false,
        },
        edit_look,
        picture_kind,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportValueField {
    pub key: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ExportValueType,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportValueDef {
    pub key: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ExportValueType,
    pub description: String,
    pub sample: Option<ExportValue>,
    pub fields: Vec<ExportValueField>,
    pub choices: Vec<String>,
}

fn export_value_def(value: &ValueDef) -> ExportValueDef {
    let ValueDef {
        key,
        name,
        kind,
        description,
        sample,
        fields,
        choices,
    } = value;
    ExportValueDef {
        key: key.clone(),
        name: name.clone(),
        kind: ExportValueType::from(*kind),
        description: description.clone(),
        sample: sample.as_ref().map(export_value),
        fields: fields
            .iter()
            .map(|field| {
                let ValueField {
                    key,
                    name,
                    kind,
                    description,
                } = field;
                ExportValueField {
                    key: key.clone(),
                    name: name.clone(),
                    kind: ExportValueType::from(*kind),
                    description: description.clone(),
                }
            })
            .collect(),
        choices: choices.clone(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportActionDef {
    pub key: String,
    pub name: String,
    pub description: String,
    pub opens: Vec<String>,
    pub closes: Vec<String>,
    pub messages: Vec<String>,
    pub effects: Vec<ExportEffect>,
}

fn export_action_def(action: &ActionDef, effects: &[ExportEffect]) -> ExportActionDef {
    let ActionDef {
        key,
        name,
        description,
        opens,
        closes,
        messages,
    } = action;
    ExportActionDef {
        key: key.clone(),
        name: name.clone(),
        description: description.clone(),
        opens: opens.clone(),
        closes: closes.clone(),
        messages: messages.clone(),
        effects: effects.to_vec(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportMessageCategory {
    pub key: String,
    pub label: String,
    pub label_resolved: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportMessageDef {
    pub key: String,
    pub name: String,
    pub trigger: ExportMessageTrigger,
    pub on: Option<String>,
    pub when: Vec<ExportCondition>,
    pub category: Option<String>,
    pub text: String,
    pub text_resolved: String,
    pub hold: bool,
    pub fixed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportMessages {
    pub categories: BTreeMap<String, ExportMessageCategory>,
    pub messages: BTreeMap<String, ExportMessageDef>,
}

/// Replaces `{text:Name}` placeholders with the project's actual words.
pub fn resolve_text_names(template: &str, texts: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let chars: Vec<char> = template.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '{' {
            if chars.get(index + 1) == Some(&'{') {
                out.push('{');
                index += 2;
                continue;
            }
            if let Some(end) = chars[index + 1..].iter().position(|ch| *ch == '}') {
                let inner: String = chars[index + 1..index + 1 + end].iter().collect();
                if let Some(name) = inner.strip_prefix("text:") {
                    if let Some(words) = texts.get(name) {
                        out.push_str(words);
                    } else {
                        out.push('{');
                        out.push_str(&inner);
                        out.push('}');
                    }
                    index += end + 2;
                    continue;
                }
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn export_messages(file: &MessagesFile, texts: &BTreeMap<String, String>) -> ExportMessages {
    let MessagesFile {
        categories,
        messages,
    } = file;
    ExportMessages {
        categories: categories
            .iter()
            .map(|(key, category)| {
                let MessageCategory { label } = category;
                (
                    key.clone(),
                    ExportMessageCategory {
                        key: key.clone(),
                        label: label.clone(),
                        label_resolved: resolve_text_names(label, texts),
                    },
                )
            })
            .collect(),
        messages: messages
            .values()
            .map(|message| {
                let MessageDef {
                    key,
                    name,
                    trigger,
                    on,
                    when,
                    category,
                    text,
                    hold,
                    fixed,
                } = message;
                (
                    key.clone(),
                    ExportMessageDef {
                        key: key.clone(),
                        name: name.clone(),
                        trigger: ExportMessageTrigger::from(*trigger),
                        on: on.clone(),
                        when: when.iter().map(export_condition).collect(),
                        category: category.clone(),
                        text: text.clone(),
                        text_resolved: resolve_text_names(text, texts),
                        hold: *hold,
                        fixed: *fixed,
                    },
                )
            })
            .collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportTextDef {
    pub key: String,
    pub table: u32,
    pub line: u32,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportSoundDef {
    pub key: String,
    pub name: String,
    pub number: u32,
}

fn export_text_def(text: &TextDef, words: &BTreeMap<String, String>) -> ExportTextDef {
    let TextDef { key, table, line } = text;
    ExportTextDef {
        key: key.clone(),
        table: *table,
        line: *line,
        text: words.get(key).cloned(),
    }
}

fn export_sound_def(sound: &SoundDef) -> ExportSoundDef {
    let SoundDef { key, name, number } = sound;
    ExportSoundDef {
        key: key.clone(),
        name: name.clone(),
        number: *number,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportCaseFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_front: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<Rect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit: Option<Option<Rect>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover_hit: Option<Option<Rect>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_shape: Option<Option<Vec<Pair>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<Option<Rect>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow: Option<ExportFollow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_action: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub double_action: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<Option<ExportTooltipRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drag: Option<Option<ExportDragKind>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drop: Option<Vec<ExportDropRule>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shift: Option<Vec<ExportShiftRule>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite: Option<ExportTextOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ExportTextOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<ExportNumberRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alpha: Option<ExportNumberRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ExportTextOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<ExportTextOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<ExportNumberRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<ExportNumberRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<ExportAlign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_lines: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<ExportEditFilter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_case: Option<ExportTextCase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spaces: Option<ExportSpaces>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<ExportNumberRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<ExportNumberRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<Pair>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<ExportListFlow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<ExportListSpan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_height: Option<ExportNumberRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grow: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub places: Option<Places>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<ExportNumberRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<ExportScrollPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub down: Option<ExportScrollPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb: Option<ExportScrollPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub travel: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knob: Option<ExportSliderKnob>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar_background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar_colors: Option<Vec<ExportBarColor>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segments: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<ExportDirection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pose: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub special: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<BTreeMap<String, ExportValue>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportElementCase {
    pub when: Vec<ExportCondition>,
    pub fields: ExportCaseFields,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportElement {
    pub id: String,
    pub name: String,
    pub kind: ExportElementKind,
    pub parent: Option<String>,
    pub hidden: bool,
    pub in_front: bool,
    pub rect: Rect,
    pub hit: Option<Rect>,
    pub hover_hit: Option<Rect>,
    pub hit_shape: Option<Vec<Pair>>,
    pub when: Vec<ExportCondition>,
    pub shift: Vec<ExportShiftRule>,
    pub action: Option<String>,
    pub right_action: Option<String>,
    pub double_action: Option<String>,
    pub hint: Option<String>,
    pub tooltip: Option<ExportTooltipRef>,
    pub sound: Option<String>,
    pub drag: Option<ExportDragKind>,
    pub drop: Vec<ExportDropRule>,
    pub anchor: Option<Vec<String>>,
    pub clip: Option<Rect>,
    pub follow: Option<ExportFollow>,
    pub width: Option<ExportNumberRef>,
    pub height: Option<ExportNumberRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite: Option<ExportTextOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ExportTextOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<ExportNumberRef>,
    pub alpha: ExportNumberRef,
    pub tile: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ExportTextOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<ExportTextOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<ExportAlign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_lines: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<ExportEditFilter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_case: Option<ExportTextCase>,
    pub password: bool,
    pub multiline: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<String>,
    pub border: bool,
    pub background: bool,
    pub strength: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spaces: Option<ExportSpaces>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<ExportNumberRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<ExportNumberRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<Pair>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<ExportListFlow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<ExportListSpan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_height: Option<ExportNumberRef>,
    pub grow: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub places: Option<Places>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<ExportNumberRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<ExportScrollPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub down: Option<ExportScrollPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb: Option<ExportScrollPart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub travel: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knob: Option<ExportSliderKnob>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bar_background: Option<String>,
    pub bar_colors: Vec<ExportBarColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segments: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<ExportDirection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pose: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub special: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<BTreeMap<String, ExportValue>>,
    pub cases: Vec<ExportElementCase>,
}

fn places_to_export(places: &eostudio_core::gui::model::Places) -> Places {
    places
        .iter()
        .map(|(count, positions)| (count.to_string(), positions.clone()))
        .collect()
}

fn state_ref_to_export(state: &StateRef) -> ExportTextOrValue {
    match state {
        StateRef::Name(name) => ExportTextOrValue::Text(name.clone()),
        StateRef::Value(key) => ExportTextOrValue::Value(ValueRef { value: key.clone() }),
    }
}

fn direction_to_export(direction: &NumericRef) -> ExportDirection {
    match direction {
        NumericRef::Fixed(number) => ExportDirection::Number(*number),
        NumericRef::Value(key) if matches!(key.as_str(), "left" | "right" | "up" | "down") => {
            ExportDirection::Text(key.clone())
        }
        NumericRef::Value(key) => ExportDirection::Value(ValueRef { value: key.clone() }),
    }
}

fn text_look(fixed: &Option<String>, dynamic: &Option<String>) -> Option<ExportTextOrValue> {
    if let Some(key) = dynamic {
        Some(ExportTextOrValue::Value(ValueRef { value: key.clone() }))
    } else {
        fixed.clone().map(ExportTextOrValue::Text)
    }
}

fn optional_alpha_look(alpha: Option<u8>, dynamic: &Option<String>) -> Option<ExportNumberRef> {
    if let Some(key) = dynamic {
        Some(ExportNumberRef::Value(ValueRef { value: key.clone() }))
    } else {
        alpha.map(|value| ExportNumberRef::Fixed(i64::from(value)))
    }
}

fn resolved_alpha_look(alpha: Option<u8>, dynamic: &Option<String>) -> ExportNumberRef {
    optional_alpha_look(alpha, dynamic).unwrap_or(ExportNumberRef::Fixed(255))
}

fn scrollbar_position(
    position: &Option<NumericRef>,
    offset: &Option<String>,
) -> Option<ExportNumberRef> {
    position
        .as_ref()
        .map(ExportNumberRef::from_numeric)
        .or_else(|| {
            offset
                .as_ref()
                .map(|key| ExportNumberRef::Value(ValueRef { value: key.clone() }))
        })
}

fn export_case_fields(fields: &CaseFields) -> ExportCaseFields {
    let CaseFields {
        name,
        hidden,
        in_front,
        rect,
        hit,
        hover_hit,
        hit_shape,
        parent,
        accept: _,
        clip,
        follow,
        action,
        right_action,
        double_action,
        hint,
        tooltip,
        sound,
        drag,
        drop,
        shift,
        sprite,
        sprite_value,
        state,
        frame,
        alpha,
        alpha_value,
        tile,
        color,
        color_value,
        caption,
        text,
        style,
        style_value,
        width,
        height,
        underline,
        bold,
        size,
        align,
        picture_kind,
        wrap,
        line_height,
        max_lines,
        value,
        max_length,
        filter,
        letter_case,
        password,
        multiline,
        editable,
        lines,
        look,
        border,
        background,
        strength,
        spaces,
        min,
        max,
        source,
        rows,
        columns,
        cell,
        flow,
        span,
        cell_height,
        grow,
        places,
        target,
        position,
        up,
        down,
        thumb,
        travel,
        step,
        repeat,
        offset,
        knob,
        bar_background,
        bar_colors,
        segments,
        length,
        direction,
        pose,
        special,
        settings,
    } = fields;
    ExportCaseFields {
        name: name.clone(),
        hidden: *hidden,
        in_front: *in_front,
        rect: *rect,
        hit: *hit,
        hover_hit: *hover_hit,
        hit_shape: hit_shape.clone(),
        parent: parent.clone(),
        clip: *clip,
        follow: follow.as_ref().map(ExportFollow::from),
        action: action.clone(),
        right_action: right_action.clone(),
        double_action: double_action.clone(),
        hint: hint.clone(),
        tooltip: tooltip
            .as_ref()
            .map(|value| value.as_ref().map(ExportTooltipRef::from)),
        sound: sound.clone(),
        drag: drag.map(|option| option.map(ExportDragKind::from)),
        drop: drop.as_ref().map(|rules| {
            rules
                .iter()
                .map(|rule| ExportDropRule {
                    kind: rule.kind.clone(),
                    action: rule.action.clone(),
                })
                .collect()
        }),
        shift: shift
            .as_ref()
            .map(|rules| rules.iter().map(ExportShiftRule::from).collect()),
        sprite: text_look(sprite, sprite_value),
        state: state.as_ref().map(state_ref_to_export),
        frame: frame.as_ref().map(ExportNumberRef::from_numeric),
        alpha: optional_alpha_look(*alpha, alpha_value),
        tile: *tile,
        color: text_look(color, color_value),
        caption: caption.clone(),
        text: text.clone(),
        style: text_look(style, style_value),
        width: width.as_ref().map(ExportNumberRef::from_numeric),
        height: height.as_ref().map(ExportNumberRef::from_numeric),
        underline: *underline,
        bold: *bold,
        size: *size,
        align: align.map(ExportAlign::from),
        picture_kind: picture_kind.clone(),
        wrap: *wrap,
        line_height: *line_height,
        max_lines: *max_lines,
        value: value.clone(),
        max_length: *max_length,
        filter: filter.map(ExportEditFilter::from),
        letter_case: letter_case.map(ExportTextCase::from),
        password: *password,
        multiline: *multiline,
        editable: *editable,
        lines: *lines,
        look: look.clone(),
        border: *border,
        background: *background,
        strength: *strength,
        spaces: spaces.map(ExportSpaces::from),
        min: min.as_ref().map(ExportNumberRef::from_numeric),
        max: max.as_ref().map(ExportNumberRef::from_numeric),
        source: source.clone(),
        rows: *rows,
        columns: *columns,
        cell: *cell,
        flow: flow.map(ExportListFlow::from),
        span: span.as_ref().map(ExportListSpan::from),
        cell_height: cell_height.as_ref().map(ExportNumberRef::from_numeric),
        grow: *grow,
        places: places.as_ref().map(places_to_export),
        target: target.clone(),
        position: scrollbar_position(position, offset),
        up: up.as_ref().map(ExportScrollPart::from),
        down: down.as_ref().map(ExportScrollPart::from),
        thumb: thumb.as_ref().map(ExportScrollPart::from),
        travel: *travel,
        step: *step,
        repeat: *repeat,
        knob: knob.as_ref().map(ExportSliderKnob::from),
        bar_background: bar_background.clone(),
        bar_colors: bar_colors
            .as_ref()
            .map(|colors| colors.iter().map(ExportBarColor::from).collect()),
        segments: *segments,
        length: *length,
        direction: direction.as_ref().map(direction_to_export),
        pose: pose.clone(),
        special: special.clone(),
        settings: settings.as_ref().map(|settings| {
            settings
                .iter()
                .map(|(key, value)| (key.clone(), export_setting(value)))
                .collect()
        }),
    }
}

fn export_element(element: &Element) -> ExportElement {
    let Element {
        id,
        name,
        kind,
        parent,
        hidden,
        in_front,
        rect,
        hit,
        hover_hit,
        hit_shape,
        when,
        shift,
        action,
        right_action,
        double_action,
        hint,
        tooltip,
        sound,
        drag,
        drop,
        accept: _,
        anchor,
        clip,
        follow,
        sprite,
        sprite_value,
        state,
        frame,
        alpha,
        alpha_value,
        tile,
        color,
        color_value,
        caption,
        text,
        style,
        style_value,
        width,
        height,
        underline,
        bold,
        size,
        align,
        picture_kind,
        wrap,
        line_height,
        max_lines,
        value,
        max_length,
        filter,
        letter_case,
        password,
        multiline,
        editable,
        lines,
        look,
        border,
        background,
        strength,
        spaces,
        min,
        max,
        source,
        rows,
        columns,
        cell,
        flow,
        span,
        cell_height,
        grow,
        places,
        target,
        position,
        up,
        down,
        thumb,
        travel,
        step,
        repeat,
        offset,
        knob,
        bar_background,
        bar_colors,
        segments,
        length,
        direction,
        pose,
        special,
        settings,
        cases,
    } = element;
    let default_align = match kind {
        ElementKind::Label => Some(ExportAlign::Left),
        ElementKind::Picture => Some(ExportAlign::TopLeft),
        _ => None,
    };
    let resolved_align = align.map(ExportAlign::from).or(default_align);
    let resolved_underline = match kind {
        ElementKind::Label | ElementKind::Edit => Some(underline.unwrap_or(false)),
        _ => *underline,
    };
    let resolved_line_height = match kind {
        ElementKind::Label => Some(line_height.unwrap_or(16)),
        _ => *line_height,
    };
    let resolved_flow = match kind {
        ElementKind::List => Some(
            flow.map(ExportListFlow::from)
                .unwrap_or(ExportListFlow::Down),
        ),
        _ => flow.map(ExportListFlow::from),
    };
    let resolved_max = match kind {
        ElementKind::Bar | ElementKind::Slider => max
            .as_ref()
            .map(ExportNumberRef::from_numeric)
            .or_else(|| Some(ExportNumberRef::fixed(100))),
        _ => max.as_ref().map(ExportNumberRef::from_numeric),
    };
    let resolved_length = match kind {
        ElementKind::Bar => Some(length.unwrap_or(rect[2])),
        _ => *length,
    };
    let resolved_direction = match kind {
        ElementKind::Bar => Some(
            direction
                .as_ref()
                .map(direction_to_export)
                .unwrap_or_else(|| ExportDirection::Text("right".to_owned())),
        ),
        _ => direction.as_ref().map(direction_to_export),
    };
    ExportElement {
        id: id.clone(),
        name: name.clone(),
        kind: ExportElementKind::from(*kind),
        parent: parent.clone(),
        hidden: *hidden,
        in_front: *in_front,
        rect: *rect,
        hit: *hit,
        hover_hit: *hover_hit,
        hit_shape: hit_shape.clone(),
        when: when.iter().map(export_condition).collect(),
        shift: shift.iter().map(ExportShiftRule::from).collect(),
        action: action.clone(),
        right_action: right_action.clone(),
        double_action: double_action.clone(),
        hint: hint.clone(),
        tooltip: tooltip.as_ref().map(ExportTooltipRef::from),
        sound: sound.clone(),
        drag: drag.map(ExportDragKind::from),
        drop: drop
            .iter()
            .map(|rule| ExportDropRule {
                kind: rule.kind.clone(),
                action: rule.action.clone(),
            })
            .collect(),
        anchor: anchor.clone(),
        clip: *clip,
        follow: follow.as_ref().map(ExportFollow::from),
        width: width.as_ref().map(ExportNumberRef::from_numeric),
        height: height.as_ref().map(ExportNumberRef::from_numeric),
        sprite: text_look(sprite, sprite_value),
        state: state.as_ref().map(state_ref_to_export),
        frame: frame.as_ref().map(ExportNumberRef::from_numeric),
        alpha: resolved_alpha_look(*alpha, alpha_value),
        tile: *tile,
        color: text_look(color, color_value),
        caption: caption.clone(),
        text: text.clone(),
        style: text_look(style, style_value),
        underline: resolved_underline,
        bold: *bold,
        size: *size,
        align: resolved_align,
        picture_kind: picture_kind.clone(),
        wrap: *wrap,
        line_height: resolved_line_height,
        max_lines: *max_lines,
        value: value.clone(),
        max_length: *max_length,
        filter: filter.map(ExportEditFilter::from),
        letter_case: letter_case.map(ExportTextCase::from),
        password: *password,
        multiline: *multiline,
        editable: *editable,
        lines: *lines,
        look: look.clone(),
        border: *border,
        background: *background,
        strength: *strength,
        spaces: spaces.map(ExportSpaces::from),
        min: min.as_ref().map(ExportNumberRef::from_numeric),
        max: resolved_max,
        source: source.clone(),
        rows: *rows,
        columns: *columns,
        cell: *cell,
        flow: resolved_flow,
        span: span.as_ref().map(ExportListSpan::from),
        cell_height: cell_height.as_ref().map(ExportNumberRef::from_numeric),
        grow: *grow,
        places: places.as_ref().map(places_to_export),
        target: target.clone(),
        position: scrollbar_position(position, offset),
        up: up.as_ref().map(ExportScrollPart::from),
        down: down.as_ref().map(ExportScrollPart::from),
        thumb: thumb.as_ref().map(ExportScrollPart::from),
        travel: *travel,
        step: *step,
        repeat: *repeat,
        knob: knob.as_ref().map(ExportSliderKnob::from),
        bar_background: bar_background.clone(),
        bar_colors: bar_colors.iter().map(ExportBarColor::from).collect(),
        segments: *segments,
        length: resolved_length,
        direction: resolved_direction,
        pose: pose.clone(),
        special: special.clone(),
        settings: settings.as_ref().map(|settings| {
            settings
                .iter()
                .map(|(key, value)| (key.clone(), export_setting(value)))
                .collect()
        }),
        cases: cases
            .iter()
            .map(|case| {
                let ElementCase { when, fields } = case;
                ExportElementCase {
                    when: when.iter().map(export_condition).collect(),
                    fields: export_case_fields(fields),
                }
            })
            .collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportScreenLayout {
    pub when: Vec<ExportCondition>,
    pub rect: Rect,
    pub draggable: Option<Rect>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportPreview {
    pub name: String,
    pub main: bool,
    pub hover: Option<String>,
    pub hovers: Vec<String>,
    pub pressed: Option<String>,
    pub focused: Option<String>,
    pub open: Vec<String>,
    pub values: BTreeMap<String, ExportValue>,
}

fn export_preview(preview: &Preview) -> ExportPreview {
    let Preview {
        name,
        main,
        hover,
        hovers,
        pressed,
        focused,
        open,
        values,
    } = preview;
    ExportPreview {
        name: name.clone(),
        main: *main,
        hover: hover.clone(),
        hovers: hovers.clone(),
        pressed: pressed.clone(),
        focused: focused.clone(),
        open: open.clone(),
        values: values
            .iter()
            .map(|(key, value)| (key.clone(), export_value(value)))
            .collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportScreenSample {
    /// Name of the first explicit preview; null when the screen has none.
    pub preview: Option<String>,
    /// Screens drawn beneath this one when it opens alone (the preview's
    /// `open` list, or a preview that names this screen when it has none).
    pub open: Vec<String>,
    /// Values and lists of the first preview, laid over the shared value
    /// samples. Always exported, even when previews are left out.
    pub values: BTreeMap<String, ExportValue>,
}

fn sample_open(data: &GuiData, screen: &Screen) -> Vec<String> {
    if let Some(first) = screen.previews.first() {
        return first.open.clone();
    }
    for other in data.screens.values() {
        for preview in &other.previews {
            if preview.open.iter().any(|key| key == &screen.key) {
                return preview.open.clone();
            }
        }
    }
    if screen.kind != ScreenKind::Screen
        && let Some(main) = data.screens.get("main")
        && let Some(preview) = main
            .previews
            .iter()
            .find(|preview| !preview.open.is_empty())
    {
        return preview.open.clone();
    }
    Vec::new()
}

fn export_screen_sample(data: &GuiData, screen: &Screen) -> ExportScreenSample {
    let first = screen.previews.first();
    ExportScreenSample {
        preview: first.map(|preview| preview.name.clone()),
        open: sample_open(data, screen),
        values: first
            .map(|preview| {
                preview
                    .values
                    .iter()
                    .map(|(key, value)| (key.clone(), export_value(value)))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportScreen {
    pub key: String,
    pub name: String,
    pub kind: ExportScreenKind,
    pub rect: Rect,
    pub draggable: Option<Rect>,
    pub layer: i32,
    pub wheel: bool,
    pub behind: Vec<String>,
    pub closes: Vec<String>,
    pub pages: Vec<String>,
    pub when: Vec<ExportCondition>,
    pub follow: Option<ExportFollow>,
    pub layouts: Vec<ExportScreenLayout>,
    pub elements: Vec<ExportElement>,
    pub sample: ExportScreenSample,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previews: Vec<ExportPreview>,
}

fn export_screen(data: &GuiData, screen: &Screen, include_previews: bool) -> ExportScreen {
    let Screen {
        key,
        name,
        kind,
        rect,
        draggable,
        layer,
        wheel,
        behind,
        closes,
        pages,
        when,
        follow,
        layouts,
        elements,
        previews,
    } = screen;
    ExportScreen {
        key: key.clone(),
        name: name.clone(),
        kind: ExportScreenKind::from(*kind),
        rect: *rect,
        draggable: *draggable,
        layer: *layer,
        wheel: *wheel,
        behind: behind.clone(),
        closes: closes.clone(),
        pages: pages.clone(),
        when: when.iter().map(export_condition).collect(),
        follow: follow.as_ref().map(ExportFollow::from),
        layouts: layouts
            .iter()
            .map(|layout| {
                let ScreenLayout {
                    when,
                    rect,
                    draggable,
                } = layout;
                ExportScreenLayout {
                    when: when.iter().map(export_condition).collect(),
                    rect: *rect,
                    draggable: *draggable,
                }
            })
            .collect(),
        elements: elements.iter().map(export_element).collect(),
        sample: export_screen_sample(data, screen),
        previews: if include_previews {
            previews.iter().map(export_preview).collect()
        } else {
            Vec::new()
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportPictureKind {
    Item,
    ItemMap,
    Spell,
    Npc,
    Figure,
}

impl ExportPictureKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Item => "item",
            Self::ItemMap => "item-map",
            Self::Spell => "spell",
            Self::Npc => "npc",
            Self::Figure => "figure",
        }
    }
}

/// Appearance values used to render a sample figure picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportFigureAppearance {
    /// GUI gender value: 0 male, 1 female (`values.menu.toml`).
    pub gender: i64,
    pub skin: i64,
    pub hair_style: i64,
    pub hair_color: i64,
    pub direction: i64,
}

/// One exported game picture from the client's item, spell or NPC graphics,
/// or a rendered sample figure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportPicture {
    pub key: String,
    pub kind: ExportPictureKind,
    /// Graphic number (zero-based item graphic for item pictures, spell/skill
    /// icon number, NPC graphic number); 0 for figures.
    pub number: i64,
    pub name: String,
    /// Value key for a sample figure picture; null for game pictures.
    pub value: Option<String>,
    /// Graphics library number (`23` items, `25` spell icons, `21` NPCs) or
    /// null for figures.
    pub file: Option<u32>,
    /// Base resource id in that library or null for figures.
    pub resource: Option<u32>,
    pub image: Option<String>,
    /// First frame rectangle inside `image` (or the expected size before an
    /// image was available).
    pub rect: Rect,
    /// Offset to the next frame inside `image`.
    pub frame_step: Pair,
    pub frame_count: u32,
    pub transparent: ExportTransparent,
    /// Sample appearance for a figure picture; null for game pictures.
    pub figure: Option<ExportFigureAppearance>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportScreenSize {
    pub width: i32,
    pub height: i32,
}

/// The resolved export model. BTreeMaps make the order canonical.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuiExport {
    pub format: String,
    pub version: u32,
    pub screen: ExportScreenSize,
    pub theme: ExportTheme,
    pub sprites: BTreeMap<String, ExportSprite>,
    pub pictures: BTreeMap<String, ExportPicture>,
    pub values: BTreeMap<String, ExportValueDef>,
    pub actions: BTreeMap<String, ExportActionDef>,
    pub messages: ExportMessages,
    pub texts: BTreeMap<String, ExportTextDef>,
    pub sounds: BTreeMap<String, ExportSoundDef>,
    pub screens: BTreeMap<String, ExportScreen>,
}

fn export_slices(slices: &Option<[i32; 3]>) -> Option<[i32; 4]> {
    // The core model still carries the vertical [top, middle, bottom] slices;
    // the export format uses the nine-part [left, top, right, bottom] tuple.
    slices.map(|[top, _middle, bottom]| [0, top, 0, bottom])
}

fn export_sprite_base(sprite: &SpriteDef) -> ExportSprite {
    let SpriteDef {
        key,
        name,
        file,
        graphic,
        rect,
        transparent,
        states,
        frames,
        slices,
        accept: _,
    } = sprite;
    let cuts = std::iter::once(("normal".to_owned(), *rect))
        .chain(states.iter().map(|(state, rect)| (state.clone(), *rect)))
        .map(|(state, rect)| {
            (
                state,
                ExportSpriteCut {
                    image: None,
                    rect,
                    source_rect: rect,
                    frame_step: frames.as_ref().map(|frames| frames.step).unwrap_or([0, 0]),
                    source_frame_step: frames.as_ref().map(|frames| frames.step).unwrap_or([0, 0]),
                },
            )
        })
        .collect();
    ExportSprite {
        key: key.clone(),
        name: name.clone(),
        file: *file,
        graphic: *graphic,
        transparent: ExportTransparent::from(*transparent),
        rect: *rect,
        states: states.clone(),
        frames: frames.as_ref().map(ExportSpriteFrames::from),
        slices: export_slices(slices),
        cuts,
    }
}

/// Collects the sprite keys used by the screens, or every sprite when `all`.
pub fn used_sprites(data: &GuiData, all: bool) -> BTreeSet<String> {
    if all {
        return data.sprites.keys().cloned().collect();
    }
    let mut used = BTreeSet::new();
    fn scan_settings(value: &SettingValue, add: &mut dyn FnMut(&str), data: &GuiData) {
        match value {
            SettingValue::Text(text) => {
                if data.sprites.contains_key(text) {
                    add(text);
                }
            }
            SettingValue::List(items) => {
                for item in items {
                    scan_settings(item, add, data);
                }
            }
            SettingValue::Table(map) => {
                for item in map.values() {
                    scan_settings(item, add, data);
                }
            }
            SettingValue::Number(_) | SettingValue::Flag(_) => {}
        }
    }
    fn scan_value_choices(value_key: &str, add: &mut dyn FnMut(&str), data: &GuiData) {
        if let Some(value) = data.values.get(value_key) {
            for choice in &value.choices {
                if data.sprites.contains_key(choice) {
                    add(choice);
                }
            }
        }
    }
    fn scan_fields(fields: &CaseFields, add: &mut dyn FnMut(&str)) {
        if let Some(sprite) = &fields.sprite {
            add(sprite);
        }
        if let Some(part) = &fields.up {
            add(&part.sprite);
        }
        if let Some(part) = &fields.down {
            add(&part.sprite);
        }
        if let Some(part) = &fields.thumb {
            add(&part.sprite);
        }
        if let Some(knob) = &fields.knob {
            add(&knob.sprite);
        }
    }
    let mut add = |key: &str| {
        if data.sprites.contains_key(key) {
            used.insert(key.to_owned());
        }
    };
    fn scan_gui_value(value: &GuiValue, add: &mut dyn FnMut(&str), data: &GuiData) {
        match value {
            GuiValue::Text(text) => {
                if data.sprites.contains_key(text) {
                    add(text);
                }
            }
            GuiValue::List(items) => {
                for item in items {
                    scan_gui_value(item, add, data);
                }
            }
            GuiValue::Map(map) => {
                for item in map.values() {
                    scan_gui_value(item, add, data);
                }
            }
            GuiValue::Number(_) | GuiValue::Flag(_) => {}
        }
    }
    for screen in data.screens.values() {
        for element in &screen.elements {
            if let Some(sprite) = &element.sprite {
                add(sprite);
            }
            if let Some(fields) = element.settings.as_ref() {
                for value in fields.values() {
                    scan_settings(value, &mut add, data);
                }
            }
            if let Some(part) = &element.up {
                add(&part.sprite);
            }
            if let Some(part) = &element.down {
                add(&part.sprite);
            }
            if let Some(part) = &element.thumb {
                add(&part.sprite);
            }
            if let Some(knob) = &element.knob {
                add(&knob.sprite);
            }
            if element.kind == ElementKind::Picture
                && let Some(value) = &element.value
            {
                add(value);
                scan_value_choices(value, &mut add, data);
            }
            if let Some(value) = &element.sprite_value {
                scan_value_choices(value, &mut add, data);
            }
            for case in &element.cases {
                scan_fields(&case.fields, &mut add);
                if let Some(value) = &case.fields.value {
                    add(value);
                    scan_value_choices(value, &mut add, data);
                }
                if let Some(value) = &case.fields.sprite_value {
                    scan_value_choices(value, &mut add, data);
                }
            }
        }
        for preview in &screen.previews {
            for value in preview.values.values() {
                scan_gui_value(value, &mut add, data);
            }
        }
    }
    for value in data.values.values() {
        if let Some(sample) = &value.sample {
            scan_gui_value(sample, &mut add, data);
        }
        for choice in &value.choices {
            add(choice);
        }
    }
    for look in data.theme.edit_looks.values() {
        if let Some(body) = &look.body {
            add(body);
        }
        if let Some(end) = &look.end {
            add(end);
        }
        if let Some(strength) = &look.strength {
            add(&strength.sprite);
            add(&strength.back);
            add(&strength.fill);
        }
    }
    used
}

fn graphic_number(value: &GuiValue) -> Option<i64> {
    match value {
        GuiValue::Number(number) if *number > 0 => Some(*number),
        _ => None,
    }
}

fn value_text_lookup<'a>(
    values: Option<&'a BTreeMap<String, GuiValue>>,
    data: &'a GuiData,
    key: &str,
) -> Option<&'a str> {
    values
        .and_then(|map| map.get(key))
        .and_then(GuiValue::as_text)
        .or_else(|| {
            data.values
                .get(key)
                .and_then(|def| def.sample.as_ref())
                .and_then(GuiValue::as_text)
        })
}

fn add_picture(out: &mut BTreeMap<String, ExportPicture>, kind: ExportPictureKind, number: i64) {
    let key = format!("{}-{number}", kind.as_str());
    if out.contains_key(&key) || number <= 0 {
        return;
    }
    let Ok(number_u32) = u32::try_from(number) else {
        return;
    };
    let (name, file, resource, frames, rect, frame_step) = match kind {
        ExportPictureKind::Item => {
            let Some(resource) = number_u32.checked_mul(2).and_then(|v| v.checked_add(100)) else {
                return;
            };
            (
                format!("Item picture {number} (gfx023 resource {resource})"),
                23,
                resource,
                1,
                [0, 0, 0, 0],
                [0, 0],
            )
        }
        ExportPictureKind::ItemMap => {
            let Some(resource) = number_u32.checked_mul(2).and_then(|v| v.checked_add(99)) else {
                return;
            };
            (
                format!("Item map picture {number} (gfx023 resource {resource})"),
                23,
                resource,
                1,
                [0, 0, 0, 0],
                [0, 0],
            )
        }
        ExportPictureKind::Spell => {
            let Some(resource) = number_u32.checked_add(100) else {
                return;
            };
            (
                format!("Spell icon {number} (gfx025 resource {resource})"),
                25,
                resource,
                2,
                [0, 0, 34, 32],
                [34, 0],
            )
        }
        ExportPictureKind::Npc => {
            let Some(resource) = number_u32.checked_mul(40).and_then(|v| v.checked_add(61)) else {
                return;
            };
            (
                format!("NPC first frame {number} (gfx021 resource {resource})"),
                21,
                resource,
                1,
                [0, 0, 0, 0],
                [0, 0],
            )
        }
        ExportPictureKind::Figure => (format!("Figure {number}"), 0, 0, 1, [0, 0, 68, 84], [0, 0]),
    };
    out.insert(
        key.clone(),
        ExportPicture {
            key,
            kind,
            number,
            name,
            value: None,
            file: (kind != ExportPictureKind::Figure).then_some(file),
            resource: (kind != ExportPictureKind::Figure).then_some(resource),
            image: None,
            rect,
            frame_step,
            frame_count: frames,
            transparent: ExportTransparent::Black,
            figure: None,
        },
    );
}

fn is_graphic_key(key: &str) -> bool {
    key.ends_with(".icon")
        || key.ends_with("_icon")
        || key.ends_with(".graphic")
        || key.ends_with("_graphic")
}

fn scan_graphic_value(
    out: &mut BTreeMap<String, ExportPicture>,
    data: &GuiData,
    key: &str,
    number: i64,
    preview_values: Option<&BTreeMap<String, GuiValue>>,
) {
    if number <= 0 {
        return;
    }
    if key.starts_with("paperdoll.") || key == "inventory.drag_icon" {
        add_picture(out, ExportPictureKind::Item, number);
    } else if key.starts_with("skills.") || key.starts_with("spells.") {
        add_picture(out, ExportPictureKind::Spell, number);
    } else if key == "notification.icon" {
        let kind = value_text_lookup(preview_values, data, "notification.kind").unwrap_or("item");
        if kind == "spell" {
            add_picture(out, ExportPictureKind::Spell, number);
        } else {
            add_picture(out, ExportPictureKind::Item, number);
        }
    } else if key == "memo.preview_graphic" {
        let page = value_text_lookup(preview_values, data, "memo.page").unwrap_or("text");
        if page == "npc" {
            add_picture(out, ExportPictureKind::Npc, number);
        } else if page == "item" {
            add_picture(out, ExportPictureKind::Item, number);
        }
    }
}

fn scan_list_sample(
    out: &mut BTreeMap<String, ExportPicture>,
    data: &GuiData,
    key: &str,
    items: &[GuiValue],
    preview_values: Option<&BTreeMap<String, GuiValue>>,
) {
    let _ = (preview_values, data);
    for item in items {
        let GuiValue::Map(row) = item else {
            continue;
        };
        let hotkey_spell = key.starts_with("hotkeys.")
            && matches!(row.get("item.kind"), Some(GuiValue::Number(2)));
        let spell_list = key.starts_with("skills.") || key.starts_with("spells.") || hotkey_spell;
        for (field, value) in row {
            let Some(number) = graphic_number(value) else {
                continue;
            };
            match field.as_str() {
                "item.icon" => {
                    let kind = if spell_list {
                        ExportPictureKind::Spell
                    } else {
                        ExportPictureKind::Item
                    };
                    add_picture(out, kind, number);
                }
                "item.graphic" => add_picture(out, ExportPictureKind::ItemMap, number),
                "item.sub_graphic" => add_picture(out, ExportPictureKind::Item, number),
                _ => {}
            }
        }
    }
}

fn figure_i64(
    value: &GuiValue,
    data: &GuiData,
    key: &str,
    preview: Option<&BTreeMap<String, GuiValue>>,
    field: &str,
    default: i64,
) -> i64 {
    let full = format!("{key}.{field}");
    let from_map = match value {
        GuiValue::Map(map) => map
            .get(&full)
            .or_else(|| map.get(field))
            .and_then(GuiValue::as_number),
        _ => None,
    };
    from_map
        .or_else(|| {
            preview
                .and_then(|map| map.get(&full))
                .and_then(GuiValue::as_number)
        })
        .or_else(|| {
            preview.and_then(|map| {
                let siblings: &[&str] = match (key, field) {
                    ("barber.preview", "hair_style") => &["barber.hair_style"],
                    ("barber.preview", "hair_color") => &["barber.hair_color"],
                    ("barber.preview", "direction") => &["barber.preview_direction"],
                    ("menu.preview_character", "direction") => &["menu.preview.direction"],
                    ("menu.preview_character", "gender") => &["menu.preview.gender"],
                    ("menu.preview_character", "hair_style") => &["menu.preview.hair_style"],
                    ("menu.preview_character", "hair_color") => &["menu.preview.hair_color"],
                    ("menu.preview_character", "skin") => &["menu.preview.skin"],
                    _ => &[],
                };
                siblings
                    .iter()
                    .find_map(|sibling| map.get(*sibling).and_then(GuiValue::as_number))
            })
        })
        .or_else(|| {
            data.values
                .get(&full)
                .and_then(|def| def.sample.as_ref())
                .and_then(GuiValue::as_number)
        })
        .unwrap_or(default)
}

fn figure_appearance(data: &GuiData, key: &str) -> ExportFigureAppearance {
    let mut previews: Vec<&BTreeMap<String, GuiValue>> = Vec::new();
    for screen in data.screens.values() {
        for preview in &screen.previews {
            if preview.values.values().any(|value| {
                matches!(value, GuiValue::Map(_))
                    && (preview.values.contains_key(key)
                        || preview.values.contains_key(&format!("{key}.direction")))
            }) || (key == "barber.preview" && preview.values.contains_key("barber.hair_style"))
                || (key == "menu.preview_character"
                    && preview.values.contains_key("menu.preview.hair_style"))
            {
                previews.push(&preview.values);
            }
        }
    }
    let preview = previews.first().copied();
    let sample = data
        .values
        .get(key)
        .and_then(|def| def.sample.as_ref())
        .cloned()
        .unwrap_or(GuiValue::Map(BTreeMap::new()));
    ExportFigureAppearance {
        gender: figure_i64(&sample, data, key, preview, "gender", 0),
        skin: figure_i64(&sample, data, key, preview, "skin", 1),
        hair_style: figure_i64(&sample, data, key, preview, "hair_style", 3),
        hair_color: figure_i64(&sample, data, key, preview, "hair_color", 2),
        direction: figure_i64(&sample, data, key, preview, "direction", 0),
    }
}

/// Collects the sample game pictures and figure pictures named by the GUI
/// values and previews.
pub fn picture_defs(data: &GuiData) -> BTreeMap<String, ExportPicture> {
    let mut out = BTreeMap::new();
    for value in data.values.values() {
        match value.kind {
            ValueType::Graphic => {
                if let Some(sample) = &value.sample
                    && let Some(number) = graphic_number(sample)
                {
                    scan_graphic_value(&mut out, data, &value.key, number, None);
                }
            }
            ValueType::List => {
                if let Some(GuiValue::List(items)) = &value.sample {
                    scan_list_sample(&mut out, data, &value.key, items, None);
                }
            }
            ValueType::Figure => {
                let key = format!("figure-{}", value.key);
                if !out.contains_key(&key) {
                    out.insert(
                        key.clone(),
                        ExportPicture {
                            key,
                            kind: ExportPictureKind::Figure,
                            number: 0,
                            name: value.name.clone(),
                            value: Some(value.key.clone()),
                            file: None,
                            resource: None,
                            image: None,
                            rect: [0, 0, 68, 84],
                            frame_step: [0, 0],
                            frame_count: 1,
                            transparent: ExportTransparent::Black,
                            figure: Some(figure_appearance(data, &value.key)),
                        },
                    );
                }
            }
            _ => {}
        }
    }
    for screen in data.screens.values() {
        for preview in &screen.previews {
            for (key, value) in &preview.values {
                match value {
                    GuiValue::Number(number) if is_graphic_key(key) => {
                        scan_graphic_value(&mut out, data, key, *number, Some(&preview.values))
                    }
                    GuiValue::List(items) => {
                        scan_list_sample(&mut out, data, key, items, Some(&preview.values))
                    }
                    _ => {}
                }
            }
        }
    }
    if !data.screens.is_empty() && !out.keys().any(|key| key.starts_with("npc-")) {
        // Keep one sample NPC picture even when the previews use NPC graphic 0.
        add_picture(&mut out, ExportPictureKind::Npc, 2);
    }
    out
}

/// Graphics resources needed to render the exported game pictures.
pub fn picture_sources(data: &GuiData) -> BTreeSet<(u32, u32)> {
    picture_defs(data)
        .values()
        .filter_map(|picture| picture.file.zip(picture.resource))
        .collect()
}

/// Builds the resolved export model.
pub fn build_export(
    data: &GuiData,
    words: &BTreeMap<String, String>,
    all_sprites: bool,
    include_previews: bool,
    preset: Option<&str>,
) -> Result<GuiExport, GuiExportError> {
    let GuiData {
        theme,
        sprites,
        screens,
        values,
        actions,
        messages,
        texts,
        sounds,
    } = data;
    let include_keys = used_sprites(data, all_sprites);
    let sprites_out = sprites
        .iter()
        .filter(|(key, _)| include_keys.contains(*key))
        .map(|(key, sprite)| (key.clone(), export_sprite_base(sprite)))
        .collect();
    let effects = effects_by_action(data, preset)?;
    let pictures = picture_defs(data);
    Ok(GuiExport {
        format: EXPORT_FORMAT.to_owned(),
        version: EXPORT_VERSION,
        screen: ExportScreenSize {
            width: SCREEN_WIDTH,
            height: SCREEN_HEIGHT,
        },
        theme: export_theme(theme),
        sprites: sprites_out,
        pictures,
        values: values
            .iter()
            .map(|(key, value)| (key.clone(), export_value_def(value)))
            .collect(),
        actions: actions
            .iter()
            .map(|(key, action)| {
                let action_effects = effects.get(key).map(Vec::as_slice).unwrap_or(&[]);
                (key.clone(), export_action_def(action, action_effects))
            })
            .collect(),
        messages: export_messages(messages, words),
        texts: texts
            .iter()
            .map(|(key, text)| (key.clone(), export_text_def(text, words)))
            .collect(),
        sounds: sounds
            .iter()
            .map(|(key, sound)| (key.clone(), export_sound_def(sound)))
            .collect(),
        screens: screens
            .iter()
            .map(|(key, screen)| (key.clone(), export_screen(data, screen, include_previews)))
            .collect(),
    })
}
