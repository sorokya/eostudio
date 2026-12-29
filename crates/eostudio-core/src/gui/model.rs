//! Typed model of the GUI data files described in `docs/gui/format.md`.

use std::collections::BTreeMap;

/// A rectangle `[x, y, width, height]`.
pub type Rect = [i32; 4];

/// The specials allowed by the format (docs/gui/format.md).
pub const ALLOWED_SPECIALS: &[&str] = &[
    "credits-scroll",
    "hair-styles",
    "map-view",
    "minimap",
    "speech-balloon",
    "damage-number",
    "captcha-picture",
    "document-picture",
];

/// A plain value used in samples, conditions and templates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuiValue {
    Text(String),
    Number(i64),
    Flag(bool),
    List(Vec<GuiValue>),
    Map(BTreeMap<String, GuiValue>),
}

impl GuiValue {
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_number(&self) -> Option<i64> {
        match self {
            Self::Number(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_flag(&self) -> Option<bool> {
        match self {
            Self::Flag(value) => Some(*value),
            _ => None,
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Self::Text(value) => value.is_empty(),
            Self::List(values) => values.is_empty(),
            Self::Map(values) => values.is_empty(),
            Self::Number(_) | Self::Flag(_) => false,
        }
    }
}

/// A theme color and text style store.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuiTheme {
    pub colors: BTreeMap<String, String>,
    pub styles: BTreeMap<String, TextStyle>,
    /// Text-box looks: frame sprites or a rounded code frame, text offset and strength meter.
    pub edit_looks: BTreeMap<String, EditLook>,
    /// Picture kinds: graphic file, number formula, frames, crop and placement of picture values.
    pub picture_kinds: BTreeMap<String, PictureKind>,
}

/// One `[picture_kind.<key>]` entry in theme.toml.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureKind {
    /// Graphic file (gfx0NN) number.
    pub graphic: u32,
    /// Resource number = value * multiply + add.
    pub multiply: i32,
    pub add: i32,
    /// Number of frames in the sheet (default 1).
    pub frames: u32,
    /// Width of one frame in the source sheet (default crop width or bitmap width).
    pub frame_width: Option<i32>,
    /// Fixed source crop [x, y, width, height]; absent uses the whole bitmap.
    pub crop: Option<Rect>,
    /// Center anchor inside the element rect, relative to its top-left corner.
    pub anchor: Option<[i32; 2]>,
    /// Preview view area [width, height] for anchored pictures: the draw is clipped to it.
    pub view: Option<[i32; 2]>,
    /// Fit the frame inside [width, height], trimming the excess from the center.
    pub fit: Option<[i32; 2]>,
    /// Vertical trim step in pixels and the excess threshold between steps.
    pub trim_step: i32,
    pub trim_every: i32,
    pub trim_steps: i32,
}

impl Default for PictureKind {
    fn default() -> Self {
        Self {
            graphic: 0,
            multiply: 1,
            add: 0,
            frames: 1,
            frame_width: None,
            crop: None,
            anchor: None,
            view: None,
            fit: None,
            trim_step: 20,
            trim_every: 50,
            trim_steps: 3,
        }
    }
}

/// One `[edit_look.<key>]` entry in theme.toml.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditLook {
    /// Body sprite key (the client's edit sheet body; width capped by the sprite).
    pub body: Option<String>,
    /// End-piece sprite key.
    pub end: Option<String>,
    /// Text offset from the box origin.
    pub text_offset: [i32; 2],
    /// A rounded frame drawn by code instead of body/end sprites.
    pub rounded: Option<EditRounded>,
    /// Password strength meter sprites, placement, words and colors.
    pub strength: Option<EditStrength>,
}

/// A rounded edit frame drawn by code (0.0.28 RoundRect).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditRounded {
    pub radius: [i32; 2],
    pub fill: String,
    pub line: String,
    /// Inner highlight line drawn from (x + 1, y + 1) along the top and left.
    pub inner_line: Option<String>,
}

/// The password strength meter of an edit look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditStrength {
    pub sprite: String,
    pub back: String,
    pub fill: String,
    /// Offsets from the right edge and top of the box.
    pub place: [i32; 2],
    /// Offsets from the right edge and bottom of the box.
    pub back_place: [i32; 2],
    pub fill_place: [i32; 2],
    pub alpha: u8,
    pub fill_step: i32,
    pub words_place: [i32; 2],
    pub words: Vec<String>,
    /// One color per word (theme color name or #rrggbb).
    pub colors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextStyle {
    pub name: Option<String>,
    pub face: String,
    pub size: i32,
    pub color: String,
    pub underline: bool,
    pub bold: bool,
}

/// How a sprite treats its source color key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Transparent {
    #[default]
    None,
    Black,
}

impl Transparent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Black => "black",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpriteDef {
    pub key: String,
    pub name: String,
    pub file: u32,
    pub graphic: u32,
    pub rect: Rect,
    pub transparent: Transparent,
    pub states: BTreeMap<String, Rect>,
    pub frames: Option<SpriteFrames>,
    /// Nine-part slices `[left, top, right, bottom]` in pixels: the corners stay at
    /// their native size, while the sides and centre repeat to fill a larger frame.
    pub slices: Option<[i32; 4]>,
    /// Check finding kinds accepted as original quirks.
    pub accept: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpriteFrames {
    pub count: u32,
    pub step: [i32; 2],
    pub ticks: u32,
}

/// One named value in `values.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueType {
    Text,
    Number,
    Flag,
    Choice,
    Color,
    Graphic,
    Figure,
    List,
}

impl ValueType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "number",
            Self::Flag => "flag",
            Self::Choice => "choice",
            Self::Color => "color",
            Self::Graphic => "graphic",
            Self::Figure => "figure",
            Self::List => "list",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "text" => Self::Text,
            "number" => Self::Number,
            "flag" => Self::Flag,
            "choice" => Self::Choice,
            "color" => Self::Color,
            "graphic" => Self::Graphic,
            "figure" => Self::Figure,
            "list" => Self::List,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueField {
    pub key: String,
    pub name: String,
    pub kind: ValueType,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueDef {
    pub key: String,
    pub name: String,
    pub kind: ValueType,
    pub description: String,
    pub details: String,
    pub sample: Option<GuiValue>,
    pub fields: Vec<ValueField>,
    pub choices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionDef {
    pub key: String,
    pub name: String,
    pub description: String,
    pub details: String,
    pub opens: Vec<String>,
    pub closes: Vec<String>,
    pub messages: Vec<String>,
}

/// One effect attached to an action in `effects.<area>.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectKind {
    Open {
        screen: String,
        page: Option<String>,
    },
    Close {
        screen: Option<String>,
    },
    Page {
        screen: String,
        page: String,
    },
    Set {
        value: String,
        literal: Option<GuiValue>,
        value_from: Option<String>,
        multiply: i64,
        add: i64,
        base: Option<String>,
        base_multiply: i64,
        max_from: Option<String>,
    },
    Toggle {
        value: String,
    },
    Step {
        value: String,
        by: i64,
        min: Option<i64>,
        max: Option<i64>,
        wrap: bool,
    },
    Focus {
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
        column: Option<String>,
        row: Option<String>,
        max_length: Option<i32>,
    },
    Type {
        element: String,
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effect {
    pub when: Vec<Condition>,
    pub kind: EffectKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageTrigger {
    Hover,
    Click,
    Key,
    Map,
    Server,
    Time,
}

impl MessageTrigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hover => "hover",
            Self::Click => "click",
            Self::Key => "key",
            Self::Map => "map",
            Self::Server => "server",
            Self::Time => "time",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "hover" => Self::Hover,
            "click" => Self::Click,
            "key" => Self::Key,
            "map" => Self::Map,
            "server" => Self::Server,
            "time" => Self::Time,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageCategory {
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageDef {
    pub key: String,
    pub name: String,
    pub trigger: MessageTrigger,
    pub on: Option<String>,
    pub when: Vec<Condition>,
    pub category: Option<String>,
    pub text: String,
    pub hold: bool,
    pub fixed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessagesFile {
    pub categories: BTreeMap<String, MessageCategory>,
    pub messages: BTreeMap<String, MessageDef>,
}

impl MessagesFile {
    pub fn is_empty(&self) -> bool {
        self.categories.is_empty() && self.messages.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextDef {
    pub key: String,
    pub table: u32,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundDef {
    pub key: String,
    pub name: String,
    pub number: u32,
}

/// A condition in an element, screen, layout or preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Condition {
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Test(ConditionTest),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConditionTest {
    pub subject: Subject,
    pub op: ConditionOp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    Value(String),
    Hovered(String),
    Pressed(String),
    Focused(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConditionOp {
    Is(Operand),
    Not(Operand),
    MoreThan(Operand),
    LessThan(Operand),
    Empty(bool),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operand {
    Literal(OperandValue),
    Value(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperandValue {
    Text(String),
    Number(i64),
    Flag(bool),
}

/// `shift = [{ value = "...", from = 0, x = 22, y = 0 }]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShiftRule {
    pub value: String,
    pub from: i64,
    pub x: i64,
    pub y: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooltipRef {
    pub screen: String,
    pub at: Option<[i32; 2]>,
    pub flip: Option<[i32; 2]>,
}

/// A placement that follows the pointer, a hovered part/entry or a map object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Follow {
    pub what: String,
    /// Value key pairs tried in order when the runtime has no pointer/tile/part origin.
    pub keys: Vec<[String; 2]>,
    pub offset: Option<[i32; 2]>,
    pub inside: Option<Rect>,
    pub flip: Option<[i32; 2]>,
}

/// An inventory list entry that covers several cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListSpan {
    pub columns: String,
    pub rows: String,
}

/// A percent band of a bar's fill color.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarColor {
    pub below: i32,
    pub color: String,
}

/// One entry of `drop = [{ item = "action" }]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropRule {
    pub kind: String,
    pub action: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrollPart {
    pub rect: Rect,
    pub hit: Option<Rect>,
    pub sprite: String,
    pub action: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliderKnob {
    pub rect: Rect,
    pub hit: Option<Rect>,
    pub sprite: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateRef {
    Name(String),
    Value(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumericRef {
    Fixed(i64),
    Value(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    TopLeft,
}

impl Align {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
            Self::TopLeft => "top-left",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditFilter {
    Any,
    Letters,
    Digits,
    LettersDigits,
    Name,
    Password,
    Email,
    Amount,
}

impl EditFilter {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Letters => "letters",
            Self::Digits => "digits",
            Self::LettersDigits => "letters-digits",
            Self::Name => "name",
            Self::Password => "password",
            Self::Email => "email",
            Self::Amount => "amount",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "any" => Self::Any,
            "letters" => Self::Letters,
            "digits" => Self::Digits,
            "letters-digits" => Self::LettersDigits,
            "name" => Self::Name,
            "password" => Self::Password,
            "email" => Self::Email,
            "amount" => Self::Amount,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextCase {
    AsTyped,
    Upper,
    Lower,
    FirstUpper,
    Name,
}

impl TextCase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AsTyped => "as-typed",
            Self::Upper => "upper",
            Self::Lower => "lower",
            Self::FirstUpper => "first-upper",
            Self::Name => "name",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "as-typed" => Self::AsTyped,
            "upper" => Self::Upper,
            "lower" => Self::Lower,
            "first-upper" => Self::FirstUpper,
            "name" => Self::Name,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spaces {
    Any,
    Single,
    None,
}

impl Spaces {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Single => "single",
            Self::None => "none",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "any" => Self::Any,
            "single" => Self::Single,
            "none" => Self::None,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListFlow {
    Down,
    Right,
    Inventory,
}

impl ListFlow {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Right => "right",
            Self::Inventory => "inventory",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "down" => Self::Down,
            "right" => Self::Right,
            "inventory" => Self::Inventory,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragKind {
    Window,
    Item,
    Spell,
    Skill,
    Scroll,
    None,
}

impl DragKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Item => "item",
            Self::Spell => "spell",
            Self::Skill => "skill",
            Self::Scroll => "scroll",
            Self::None => "none",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "window" => Self::Window,
            "item" => Self::Item,
            "spell" => Self::Spell,
            "skill" => Self::Skill,
            "scroll" => Self::Scroll,
            "none" => Self::None,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenKind {
    Screen,
    Panel,
    Window,
    Box,
    Popup,
    Overlay,
}

impl ScreenKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Panel => "panel",
            Self::Window => "window",
            Self::Box => "box",
            Self::Popup => "popup",
            Self::Overlay => "overlay",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "screen" => Self::Screen,
            "panel" => Self::Panel,
            "window" => Self::Window,
            "box" => Self::Box,
            "popup" => Self::Popup,
            "overlay" => Self::Overlay,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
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

impl ElementKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Fill => "fill",
            Self::Button => "button",
            Self::Area => "area",
            Self::Label => "label",
            Self::Edit => "edit",
            Self::List => "list",
            Self::Scrollbar => "scrollbar",
            Self::Slider => "slider",
            Self::Bar => "bar",
            Self::Picture => "picture",
            Self::Toggle => "toggle",
            Self::Figure => "figure",
            Self::Group => "group",
            Self::Special => "special",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "image" => Self::Image,
            "fill" => Self::Fill,
            "button" => Self::Button,
            "area" => Self::Area,
            "label" => Self::Label,
            "edit" => Self::Edit,
            "list" => Self::List,
            "scrollbar" => Self::Scrollbar,
            "slider" => Self::Slider,
            "bar" => Self::Bar,
            "picture" => Self::Picture,
            "toggle" => Self::Toggle,
            "figure" => Self::Figure,
            "group" => Self::Group,
            "special" => Self::Special,
            _ => return None,
        })
    }
}

/// Special element settings; plain data (keys are sorted for canonical output).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingValue {
    Text(String),
    Number(i64),
    Flag(bool),
    List(Vec<SettingValue>),
    Table(BTreeMap<String, SettingValue>),
}

pub type SettingMap = BTreeMap<String, SettingValue>;

/// A list's named places by entry count: `places = { 1 = [[30, 183]], 2 = ... }`.
pub type Places = BTreeMap<u32, Vec<[i32; 2]>>;

/// Fields that a `[[element.case]]` may override.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CaseFields {
    pub name: Option<String>,
    pub hidden: Option<bool>,
    pub in_front: Option<bool>,
    pub rect: Option<Rect>,
    pub hit: Option<Option<Rect>>,
    pub hover_hit: Option<Option<Rect>>,
    pub hit_shape: Option<Option<Vec<[i32; 2]>>>,
    pub parent: Option<Option<String>>,
    pub accept: Option<Vec<String>>,
    pub clip: Option<Option<Rect>>,
    pub follow: Option<Follow>,
    pub action: Option<Option<String>>,
    pub right_action: Option<Option<String>>,
    pub double_action: Option<Option<String>>,
    pub hint: Option<Option<String>>,
    pub tooltip: Option<Option<TooltipRef>>,
    pub sound: Option<Option<String>>,
    pub drag: Option<Option<DragKind>>,
    pub drop: Option<Vec<DropRule>>,
    pub shift: Option<Vec<ShiftRule>>,
    pub sprite: Option<String>,
    pub sprite_value: Option<String>,
    pub state: Option<StateRef>,
    pub frame: Option<NumericRef>,
    pub alpha: Option<u8>,
    pub alpha_value: Option<String>,
    pub tile: Option<bool>,
    pub color: Option<String>,
    pub color_value: Option<String>,
    pub caption: Option<String>,
    pub text: Option<String>,
    pub style: Option<String>,
    pub style_value: Option<String>,
    pub width: Option<NumericRef>,
    pub height: Option<NumericRef>,
    pub underline: Option<bool>,
    pub bold: Option<bool>,
    pub size: Option<i32>,
    pub align: Option<Align>,
    pub picture_kind: Option<String>,
    pub wrap: Option<i32>,
    pub line_height: Option<i32>,
    pub max_lines: Option<i32>,
    pub value: Option<String>,
    pub max_length: Option<i32>,
    pub filter: Option<EditFilter>,
    pub letter_case: Option<TextCase>,
    pub password: Option<bool>,
    pub multiline: Option<bool>,
    pub editable: Option<bool>,
    pub lines: Option<i32>,
    pub look: Option<String>,
    pub border: Option<bool>,
    pub background: Option<bool>,
    pub strength: Option<bool>,
    pub spaces: Option<Spaces>,
    pub min: Option<NumericRef>,
    pub max: Option<NumericRef>,
    pub source: Option<String>,
    pub rows: Option<i32>,
    pub columns: Option<i32>,
    pub cell: Option<[i32; 2]>,
    pub flow: Option<ListFlow>,
    pub span: Option<ListSpan>,
    pub cell_height: Option<NumericRef>,
    pub grow: Option<bool>,
    pub places: Option<Places>,
    pub target: Option<String>,
    pub position: Option<NumericRef>,
    pub up: Option<ScrollPart>,
    pub down: Option<ScrollPart>,
    pub thumb: Option<ScrollPart>,
    pub travel: Option<i32>,
    pub step: Option<i32>,
    pub repeat: Option<i32>,
    pub offset: Option<String>,
    pub knob: Option<SliderKnob>,
    pub bar_background: Option<String>,
    pub bar_colors: Option<Vec<BarColor>>,
    pub segments: Option<i32>,
    pub length: Option<i32>,
    pub direction: Option<NumericRef>,
    pub pose: Option<String>,
    pub special: Option<String>,
    pub settings: Option<SettingMap>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementCase {
    pub when: Vec<Condition>,
    pub fields: CaseFields,
}

/// One element in a screen's drawing order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub id: String,
    pub name: String,
    pub kind: ElementKind,
    pub parent: Option<String>,
    pub hidden: bool,
    pub in_front: bool,
    pub rect: Rect,
    pub hit: Option<Rect>,
    pub hover_hit: Option<Rect>,
    pub hit_shape: Option<Vec<[i32; 2]>>,
    pub when: Vec<Condition>,
    pub shift: Vec<ShiftRule>,
    pub action: Option<String>,
    pub right_action: Option<String>,
    pub double_action: Option<String>,
    pub hint: Option<String>,
    pub tooltip: Option<TooltipRef>,
    pub sound: Option<String>,
    pub drag: Option<DragKind>,
    pub drop: Vec<DropRule>,
    pub accept: Vec<String>,
    pub anchor: Option<Vec<String>>,
    pub clip: Option<Rect>,
    pub follow: Option<Follow>,
    pub sprite: Option<String>,
    pub sprite_value: Option<String>,
    pub state: Option<StateRef>,
    pub frame: Option<NumericRef>,
    pub alpha: Option<u8>,
    pub alpha_value: Option<String>,
    pub tile: bool,
    pub color: Option<String>,
    pub color_value: Option<String>,
    pub caption: Option<String>,
    pub text: Option<String>,
    pub style: Option<String>,
    pub style_value: Option<String>,
    pub width: Option<NumericRef>,
    pub height: Option<NumericRef>,
    pub underline: Option<bool>,
    pub bold: Option<bool>,
    pub size: Option<i32>,
    pub align: Option<Align>,
    pub picture_kind: Option<String>,
    pub wrap: Option<i32>,
    pub line_height: Option<i32>,
    pub max_lines: Option<i32>,
    pub value: Option<String>,
    pub max_length: Option<i32>,
    pub filter: Option<EditFilter>,
    pub letter_case: Option<TextCase>,
    pub password: bool,
    pub multiline: bool,
    pub editable: Option<bool>,
    pub lines: Option<i32>,
    pub look: Option<String>,
    pub border: bool,
    pub background: bool,
    pub strength: bool,
    pub spaces: Option<Spaces>,
    pub min: Option<NumericRef>,
    pub max: Option<NumericRef>,
    pub source: Option<String>,
    pub rows: Option<i32>,
    pub columns: Option<i32>,
    pub cell: Option<[i32; 2]>,
    pub flow: Option<ListFlow>,
    pub span: Option<ListSpan>,
    pub cell_height: Option<NumericRef>,
    pub grow: bool,
    pub places: Option<Places>,
    pub target: Option<String>,
    pub position: Option<NumericRef>,
    pub up: Option<ScrollPart>,
    pub down: Option<ScrollPart>,
    pub thumb: Option<ScrollPart>,
    pub travel: Option<i32>,
    pub step: Option<i32>,
    pub repeat: Option<i32>,
    pub offset: Option<String>,
    pub knob: Option<SliderKnob>,
    pub bar_background: Option<String>,
    pub bar_colors: Vec<BarColor>,
    pub segments: Option<i32>,
    pub length: Option<i32>,
    pub direction: Option<NumericRef>,
    pub pose: Option<String>,
    pub special: Option<String>,
    pub settings: Option<SettingMap>,
    pub cases: Vec<ElementCase>,
}

impl Element {
    /// The fields before any case is applied (all optional case fields copied).
    pub fn base_case_fields(&self) -> CaseFields {
        CaseFields {
            name: Some(self.name.clone()),
            hidden: Some(self.hidden),
            in_front: Some(self.in_front),
            rect: Some(self.rect),
            hit: Some(self.hit),
            hover_hit: Some(self.hover_hit),
            hit_shape: Some(self.hit_shape.clone()),
            parent: Some(self.parent.clone()),
            accept: Some(self.accept.clone()),
            clip: Some(self.clip),
            follow: self.follow.clone(),
            action: Some(self.action.clone()),
            right_action: Some(self.right_action.clone()),
            double_action: Some(self.double_action.clone()),
            hint: Some(self.hint.clone()),
            tooltip: Some(self.tooltip.clone()),
            sound: Some(self.sound.clone()),
            drag: Some(self.drag),
            drop: Some(self.drop.clone()),
            shift: Some(self.shift.clone()),
            sprite: self.sprite.clone(),
            sprite_value: self.sprite_value.clone(),
            state: self.state.clone(),
            frame: self.frame.clone(),
            alpha: self.alpha,
            alpha_value: self.alpha_value.clone(),
            tile: Some(self.tile),
            color: self.color.clone(),
            color_value: self.color_value.clone(),
            caption: self.caption.clone(),
            text: self.text.clone(),
            style: self.style.clone(),
            style_value: self.style_value.clone(),
            width: self.width.clone(),
            height: self.height.clone(),
            underline: self.underline,
            bold: self.bold,
            size: self.size,
            align: self.align,
            picture_kind: self.picture_kind.clone(),
            wrap: self.wrap,
            line_height: self.line_height,
            max_lines: self.max_lines,
            value: self.value.clone(),
            max_length: self.max_length,
            filter: self.filter,
            letter_case: self.letter_case,
            password: Some(self.password),
            multiline: Some(self.multiline),
            editable: self.editable,
            lines: self.lines,
            look: self.look.clone(),
            border: Some(self.border),
            background: Some(self.background),
            strength: Some(self.strength),
            spaces: self.spaces,
            min: self.min.clone(),
            max: self.max.clone(),
            source: self.source.clone(),
            rows: self.rows,
            columns: self.columns,
            cell: self.cell,
            flow: self.flow,
            span: self.span.clone(),
            cell_height: self.cell_height.clone(),
            grow: Some(self.grow),
            places: self.places.clone(),
            target: self.target.clone(),
            position: self.position.clone(),
            up: self.up.clone(),
            down: self.down.clone(),
            thumb: self.thumb.clone(),
            travel: self.travel,
            step: self.step,
            repeat: self.repeat,
            offset: self.offset.clone(),
            knob: self.knob.clone(),
            bar_background: self.bar_background.clone(),
            bar_colors: Some(self.bar_colors.clone()),
            segments: self.segments,
            length: self.length,
            direction: self.direction.clone(),
            pose: self.pose.clone(),
            special: self.special.clone(),
            settings: self.settings.clone(),
        }
    }

    /// Applies one case's overrides to a resolved copy of the element fields.
    pub fn apply_case(&mut self, patch: &CaseFields) {
        if let Some(value) = &patch.name {
            self.name = value.clone();
        }
        if let Some(value) = patch.hidden {
            self.hidden = value;
        }
        if let Some(value) = patch.in_front {
            self.in_front = value;
        }
        if let Some(value) = patch.rect {
            self.rect = value;
        }
        if let Some(value) = &patch.hit {
            self.hit = *value;
        }
        if let Some(value) = &patch.hover_hit {
            self.hover_hit = *value;
        }
        if let Some(value) = &patch.hit_shape {
            self.hit_shape = value.clone();
        }
        if let Some(value) = &patch.parent {
            self.parent = value.clone();
        }
        if let Some(value) = &patch.accept {
            self.accept = value.clone();
        }
        if let Some(value) = patch.clip {
            self.clip = value;
        }
        if let Some(value) = &patch.follow {
            self.follow = Some(value.clone());
        }
        if let Some(value) = &patch.action {
            self.action = value.clone();
        }
        if let Some(value) = &patch.right_action {
            self.right_action = value.clone();
        }
        if let Some(value) = &patch.double_action {
            self.double_action = value.clone();
        }
        if let Some(value) = &patch.hint {
            self.hint = value.clone();
        }
        if let Some(value) = &patch.tooltip {
            self.tooltip = value.clone();
        }
        if let Some(value) = &patch.sound {
            self.sound = value.clone();
        }
        if let Some(value) = &patch.drag {
            self.drag = *value;
        }
        if let Some(value) = &patch.drop {
            self.drop = value.clone();
        }
        if let Some(value) = &patch.shift {
            self.shift = value.clone();
        }
        if let Some(value) = &patch.sprite {
            self.sprite = Some(value.clone());
            self.sprite_value = None;
        }
        if let Some(value) = &patch.sprite_value {
            self.sprite_value = Some(value.clone());
            self.sprite = None;
        }
        if let Some(value) = &patch.state {
            self.state = Some(value.clone());
        }
        if let Some(value) = &patch.frame {
            self.frame = Some(value.clone());
        }
        if let Some(value) = patch.alpha {
            self.alpha = Some(value);
            self.alpha_value = None;
        }
        if let Some(value) = &patch.alpha_value {
            self.alpha_value = Some(value.clone());
            self.alpha = None;
        }
        if let Some(value) = &patch.width {
            self.width = Some(value.clone());
        }
        if let Some(value) = &patch.height {
            self.height = Some(value.clone());
        }
        if let Some(value) = patch.tile {
            self.tile = value;
        }
        if let Some(value) = &patch.color {
            self.color = Some(value.clone());
            self.color_value = None;
        }
        if let Some(value) = &patch.color_value {
            self.color_value = Some(value.clone());
            self.color = None;
        }
        if let Some(value) = &patch.caption {
            self.caption = Some(value.clone());
        }
        if let Some(value) = &patch.text {
            self.text = Some(value.clone());
        }
        if let Some(value) = &patch.style {
            self.style = Some(value.clone());
            self.style_value = None;
        }
        if let Some(value) = &patch.style_value {
            self.style_value = Some(value.clone());
            self.style = None;
        }
        if let Some(value) = patch.underline {
            self.underline = Some(value);
        }
        if let Some(value) = patch.bold {
            self.bold = Some(value);
        }
        if let Some(value) = patch.size {
            self.size = Some(value);
        }
        if let Some(value) = patch.align {
            self.align = Some(value);
        }
        if let Some(value) = &patch.picture_kind {
            self.picture_kind = Some(value.clone());
        }
        if let Some(value) = patch.wrap {
            self.wrap = Some(value);
        }
        if let Some(value) = patch.line_height {
            self.line_height = Some(value);
        }
        if let Some(value) = patch.max_lines {
            self.max_lines = Some(value);
        }
        if let Some(value) = &patch.value {
            self.value = Some(value.clone());
        }
        if let Some(value) = patch.max_length {
            self.max_length = Some(value);
        }
        if let Some(value) = patch.filter {
            self.filter = Some(value);
        }
        if let Some(value) = patch.letter_case {
            self.letter_case = Some(value);
        }
        if let Some(value) = patch.password {
            self.password = value;
        }
        if let Some(value) = patch.multiline {
            self.multiline = value;
        }
        if let Some(value) = patch.editable {
            self.editable = Some(value);
        }
        if let Some(value) = patch.lines {
            self.lines = Some(value);
        }
        if let Some(value) = &patch.look {
            self.look = Some(value.clone());
        }
        if let Some(value) = patch.border {
            self.border = value;
        }
        if let Some(value) = patch.background {
            self.background = value;
        }
        if let Some(value) = patch.strength {
            self.strength = value;
        }
        if let Some(value) = patch.spaces {
            self.spaces = Some(value);
        }
        if let Some(value) = &patch.min {
            self.min = Some(value.clone());
        }
        if let Some(value) = &patch.max {
            self.max = Some(value.clone());
        }
        if let Some(value) = &patch.source {
            self.source = Some(value.clone());
        }
        if let Some(value) = patch.rows {
            self.rows = Some(value);
        }
        if let Some(value) = patch.columns {
            self.columns = Some(value);
        }
        if let Some(value) = patch.cell {
            self.cell = Some(value);
        }
        if let Some(value) = patch.flow {
            self.flow = Some(value);
        }
        if let Some(value) = &patch.span {
            self.span = Some(value.clone());
        }
        if let Some(value) = &patch.cell_height {
            self.cell_height = Some(value.clone());
        }
        if let Some(value) = patch.grow {
            self.grow = value;
        }
        if let Some(value) = &patch.places {
            self.places = Some(value.clone());
        }
        if let Some(value) = &patch.target {
            self.target = Some(value.clone());
        }
        if let Some(value) = &patch.offset {
            self.offset = Some(value.clone());
        }
        if let Some(value) = &patch.position {
            self.position = Some(value.clone());
        }
        if let Some(value) = &patch.up {
            self.up = Some(value.clone());
        }
        if let Some(value) = &patch.down {
            self.down = Some(value.clone());
        }
        if let Some(value) = &patch.thumb {
            self.thumb = Some(value.clone());
        }
        if let Some(value) = patch.travel {
            self.travel = Some(value);
        }
        if let Some(value) = patch.step {
            self.step = Some(value);
        }
        if let Some(value) = patch.repeat {
            self.repeat = Some(value);
        }
        if let Some(value) = &patch.knob {
            self.knob = Some(value.clone());
        }
        if let Some(value) = &patch.bar_background {
            self.bar_background = Some(value.clone());
        }
        if let Some(value) = &patch.bar_colors {
            self.bar_colors = value.clone();
        }
        if let Some(value) = patch.segments {
            self.segments = Some(value);
        }
        if let Some(value) = patch.length {
            self.length = Some(value);
        }
        if let Some(value) = &patch.direction {
            self.direction = Some(value.clone());
        }
        if let Some(value) = &patch.pose {
            self.pose = Some(value.clone());
        }
        if let Some(value) = &patch.special {
            self.special = Some(value.clone());
        }
        if let Some(value) = &patch.settings {
            self.settings = Some(value.clone());
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenLayout {
    pub when: Vec<Condition>,
    pub rect: Rect,
    pub draggable: Option<Rect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub name: String,
    /// The preview that best shows this screen in the tree/example page.
    pub main: bool,
    pub hover: Option<String>,
    /// All hovered element ids/parts for a preview that lights several at once.
    pub hovers: Vec<String>,
    pub pressed: Option<String>,
    pub focused: Option<String>,
    pub open: Vec<String>,
    pub values: BTreeMap<String, GuiValue>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub key: String,
    pub name: String,
    pub kind: ScreenKind,
    pub rect: Rect,
    pub draggable: Option<Rect>,
    pub layer: i32,
    /// Whether the mouse wheel scrolls this screen (false for the menu screens and trade).
    pub wheel: bool,
    /// Screens opened beneath this one in previews, Try It, the editor backdrop and examples.
    pub behind: Vec<String>,
    pub closes: Vec<String>,
    pub pages: Vec<String>,
    pub when: Vec<Condition>,
    pub follow: Option<Follow>,
    pub layouts: Vec<ScreenLayout>,
    pub elements: Vec<Element>,
    pub previews: Vec<Preview>,
}

/// A reusable group of parts saved in the project (`gui/parts.toml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedPart {
    pub key: String,
    pub name: String,
    pub group: String,
    pub width: i32,
    pub height: i32,
    pub elements: Vec<Element>,
}

/// Key lists from a preset's `removed.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemovedKeys {
    pub screens: Vec<String>,
    pub sprites: Vec<String>,
    pub values: Vec<String>,
    pub actions: Vec<String>,
    pub messages: Vec<String>,
}

/// Every GUI data collection merged (built-in or built-in plus a project overlay).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuiData {
    pub theme: GuiTheme,
    pub sprites: BTreeMap<String, SpriteDef>,
    pub screens: BTreeMap<String, Screen>,
    pub values: BTreeMap<String, ValueDef>,
    pub actions: BTreeMap<String, ActionDef>,
    pub messages: MessagesFile,
    pub texts: BTreeMap<String, TextDef>,
    pub sounds: BTreeMap<String, SoundDef>,
    pub parts: BTreeMap<String, SavedPart>,
}

impl GuiData {
    /// The screens open around `screen_key`: its `behind` list in order, then the screen itself.
    /// Unknown keys are skipped.
    pub fn screen_with_behind(&self, screen_key: &str) -> Vec<String> {
        let mut open = Vec::new();
        if let Some(screen) = self.screens.get(screen_key) {
            for key in &screen.behind {
                if key != screen_key
                    && self.screens.contains_key(key)
                    && !open.iter().any(|seen| seen == key)
                {
                    open.push(key.clone());
                }
            }
            open.push(screen_key.to_owned());
        }
        open
    }
}
