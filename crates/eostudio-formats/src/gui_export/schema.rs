//! JSON Schema (draft 2020-12) and XML Schema generated from one description
//! of the resolved export model, plus small validators used by the tests.
//!
//! No extra schema or XML dependency is added: the JSON validator covers the
//! keywords the generated schema uses, and the XSD validator covers the small
//! XSD subset generated below.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::GuiExportError;
use super::xml::{XmlNode, parse_xml_document};

#[derive(Debug, Clone)]
enum Ty {
    Str,
    Int,
    UInt,
    Bool,
    Enum(&'static [&'static str]),
    Ref(&'static str),
    Array(Box<Ty>),
    Map(Box<Ty>),
    Nullable(Box<Ty>),
    OneOf(Vec<Ty>),
    Dyn,
    Rect,
    Pair,
    Triple,
    Places,
}

impl Ty {
    fn string() -> Self {
        Self::Str
    }

    fn integer() -> Self {
        Self::Int
    }

    fn boolean() -> Self {
        Self::Bool
    }

    fn nullable(inner: Ty) -> Self {
        Self::Nullable(Box::new(inner))
    }

    fn array(inner: Ty) -> Self {
        Self::Array(Box::new(inner))
    }

    fn map(inner: Ty) -> Self {
        Self::Map(Box::new(inner))
    }
}

struct Field {
    name: &'static str,
    ty: Ty,
    optional: bool,
}

fn field(name: &'static str, ty: Ty) -> Field {
    Field {
        name,
        ty,
        optional: false,
    }
}

fn optional(name: &'static str, ty: Ty) -> Field {
    Field {
        name,
        ty,
        optional: true,
    }
}

struct StructDef {
    name: &'static str,
    fields: Vec<Field>,
}

const TRANSPARENT: &[&str] = &["none", "black"];
const PICTURE_KINDS: &[&str] = &["item", "item-map", "spell", "npc", "figure"];
const VALUE_TYPES: &[&str] = &[
    "text", "number", "flag", "choice", "color", "graphic", "figure", "list",
];
const TRIGGERS: &[&str] = &["hover", "click", "key", "map", "server", "time"];
const ALIGN: &[&str] = &["left", "center", "right", "top-left"];
const EDIT_FILTER: &[&str] = &[
    "any",
    "letters",
    "digits",
    "letters-digits",
    "name",
    "password",
    "email",
    "amount",
];
const TEXT_CASE: &[&str] = &["as-typed", "upper", "lower", "first-upper", "name"];
const SPACES: &[&str] = &["any", "single", "none"];
const FLOW: &[&str] = &["down", "right", "inventory"];
const DRAG: &[&str] = &["window", "item", "spell", "skill", "scroll", "none"];
const SCREEN_KINDS: &[&str] = &["screen", "panel", "window", "box", "popup", "overlay"];
const ELEMENT_KINDS: &[&str] = &[
    "image",
    "fill",
    "button",
    "area",
    "label",
    "edit",
    "list",
    "scrollbar",
    "slider",
    "bar",
    "picture",
    "toggle",
    "figure",
    "group",
    "special",
];

fn ref_str(name: &'static str) -> Ty {
    Ty::Ref(name)
}

fn text_or_value() -> Ty {
    Ty::OneOf(vec![Ty::string(), ref_str("ValueRef")])
}

fn number_ref() -> Ty {
    Ty::OneOf(vec![Ty::integer(), ref_str("ValueRef")])
}

fn condition() -> Ty {
    ref_str("Condition")
}

fn direction() -> Ty {
    Ty::OneOf(vec![Ty::integer(), Ty::string(), ref_str("ValueRef")])
}

fn operand() -> Ty {
    Ty::OneOf(vec![
        Ty::Bool,
        Ty::integer(),
        Ty::string(),
        ref_str("ValueRef"),
    ])
}

fn rect() -> Ty {
    Ty::Rect
}

fn pair() -> Ty {
    Ty::Pair
}

fn case_field(name: &'static str, ty: Ty) -> Field {
    optional(name, ty)
}

fn model_defs() -> Vec<StructDef> {
    vec![
        StructDef {
            name: "ValueRef",
            fields: vec![field("value", Ty::string())],
        },
        StructDef {
            name: "AllCondition",
            fields: vec![field("all", Ty::array(condition()))],
        },
        StructDef {
            name: "AnyCondition",
            fields: vec![field("any", Ty::array(condition()))],
        },
        StructDef {
            name: "ConditionTest",
            fields: vec![
                optional("value", Ty::string()),
                optional("hovered", Ty::string()),
                optional("pressed", Ty::string()),
                optional("focused", Ty::string()),
                optional("is", operand()),
                optional("not", operand()),
                optional("more_than", operand()),
                optional("less_than", operand()),
                optional("empty", Ty::boolean()),
            ],
        },
        StructDef {
            name: "Condition",
            fields: vec![
                optional("all", Ty::array(ref_str("Condition"))),
                optional("any", Ty::array(ref_str("Condition"))),
                optional("value", Ty::string()),
                optional("hovered", Ty::string()),
                optional("pressed", Ty::string()),
                optional("focused", Ty::string()),
                optional("is", operand()),
                optional("not", operand()),
                optional("more_than", operand()),
                optional("less_than", operand()),
                optional("empty", Ty::boolean()),
            ],
        },
        StructDef {
            name: "ShiftRule",
            fields: vec![
                field("value", Ty::string()),
                field("from", Ty::integer()),
                field("x", Ty::integer()),
                field("y", Ty::integer()),
            ],
        },
        StructDef {
            name: "TooltipRef",
            fields: vec![
                field("screen", Ty::string()),
                field("at", Ty::nullable(pair())),
                field("flip", Ty::nullable(pair())),
            ],
        },
        StructDef {
            name: "DropRule",
            fields: vec![field("kind", Ty::string()), field("action", Ty::string())],
        },
        StructDef {
            name: "ScrollPart",
            fields: vec![
                field("rect", rect()),
                field("hit", Ty::nullable(rect())),
                field("sprite", Ty::string()),
                field("action", Ty::nullable(Ty::string())),
            ],
        },
        StructDef {
            name: "SliderKnob",
            fields: vec![
                field("rect", rect()),
                field("hit", Ty::nullable(rect())),
                field("sprite", Ty::string()),
            ],
        },
        StructDef {
            name: "Follow",
            fields: vec![
                field("what", Ty::string()),
                field("keys", Ty::array(Ty::array(Ty::string()))),
                field("offset", Ty::nullable(pair())),
                field("inside", Ty::nullable(rect())),
                field("flip", Ty::nullable(pair())),
            ],
        },
        StructDef {
            name: "ListSpan",
            fields: vec![field("columns", Ty::string()), field("rows", Ty::string())],
        },
        StructDef {
            name: "BarColor",
            fields: vec![
                field("below", Ty::integer()),
                field("color", text_or_value()),
            ],
        },
        StructDef {
            name: "SpriteFrames",
            fields: vec![
                field("count", Ty::UInt),
                field("step", pair()),
                field("ticks", Ty::UInt),
            ],
        },
        StructDef {
            name: "SpriteCut",
            fields: vec![
                field("image", Ty::nullable(Ty::string())),
                field("rect", rect()),
                field("source_rect", rect()),
                field("frame_step", pair()),
                field("source_frame_step", pair()),
            ],
        },
        StructDef {
            name: "Sprite",
            fields: vec![
                field("key", Ty::string()),
                field("name", Ty::string()),
                field("file", Ty::UInt),
                field("graphic", Ty::UInt),
                field("transparent", Ty::Enum(TRANSPARENT)),
                field("rect", rect()),
                field("states", Ty::map(rect())),
                field("frames", Ty::nullable(ref_str("SpriteFrames"))),
                field("slices", Ty::nullable(rect())),
                field("cuts", Ty::map(ref_str("SpriteCut"))),
            ],
        },
        StructDef {
            name: "FigureAppearance",
            fields: vec![
                field("gender", Ty::integer()),
                field("skin", Ty::integer()),
                field("hair_style", Ty::integer()),
                field("hair_color", Ty::integer()),
                field("direction", Ty::integer()),
            ],
        },
        StructDef {
            name: "Picture",
            fields: vec![
                field("key", Ty::string()),
                field("kind", Ty::Enum(PICTURE_KINDS)),
                field("number", Ty::integer()),
                field("name", Ty::string()),
                field("value", Ty::nullable(Ty::string())),
                field("file", Ty::nullable(Ty::UInt)),
                field("resource", Ty::nullable(Ty::UInt)),
                field("image", Ty::nullable(Ty::string())),
                field("rect", rect()),
                field("frame_step", pair()),
                field("frame_count", Ty::UInt),
                field("transparent", Ty::Enum(TRANSPARENT)),
                field("figure", Ty::nullable(ref_str("FigureAppearance"))),
            ],
        },
        StructDef {
            name: "Style",
            fields: vec![
                field("name", Ty::nullable(Ty::string())),
                field("face", Ty::string()),
                field("size", Ty::integer()),
                field("color", Ty::string()),
                field("color_hex", Ty::nullable(Ty::string())),
                field("underline", Ty::boolean()),
                field("bold", Ty::boolean()),
            ],
        },
        StructDef {
            name: "EditRounded",
            fields: vec![
                field("radius", pair()),
                field("fill", Ty::string()),
                field("line", Ty::string()),
                field("inner_line", Ty::nullable(Ty::string())),
            ],
        },
        StructDef {
            name: "EditStrength",
            fields: vec![
                field("sprite", Ty::string()),
                field("back", Ty::string()),
                field("fill", Ty::string()),
                field("place", pair()),
                field("back_place", pair()),
                field("fill_place", pair()),
                field("alpha", Ty::integer()),
                field("fill_step", Ty::integer()),
                field("words_place", pair()),
                field("words", Ty::array(Ty::string())),
                field("colors", Ty::array(Ty::string())),
            ],
        },
        StructDef {
            name: "EditLook",
            fields: vec![
                field("body", Ty::nullable(Ty::string())),
                field("end", Ty::nullable(Ty::string())),
                field("text_offset", pair()),
                field("rounded", Ty::nullable(ref_str("EditRounded"))),
                field("strength", Ty::nullable(ref_str("EditStrength"))),
            ],
        },
        StructDef {
            name: "PictureKindRule",
            fields: vec![
                field("graphic", Ty::UInt),
                field("multiply", Ty::integer()),
                field("add", Ty::integer()),
                field("frames", Ty::UInt),
                field("frame_width", Ty::nullable(Ty::integer())),
                field("crop", Ty::nullable(rect())),
                field("anchor", Ty::nullable(pair())),
                field("view", Ty::nullable(pair())),
                field("fit", Ty::nullable(pair())),
                field("trim_step", Ty::integer()),
                field("trim_every", Ty::integer()),
                field("trim_steps", Ty::integer()),
            ],
        },
        StructDef {
            name: "Theme",
            fields: vec![
                field("colors", Ty::map(Ty::string())),
                field("styles", Ty::map(ref_str("Style"))),
                field("default_style", ref_str("Style")),
                field("edit_look", Ty::map(ref_str("EditLook"))),
                field("picture_kind", Ty::map(ref_str("PictureKindRule"))),
            ],
        },
        StructDef {
            name: "ValueField",
            fields: vec![
                field("key", Ty::string()),
                field("name", Ty::string()),
                field("type", Ty::Enum(VALUE_TYPES)),
                field("description", Ty::string()),
            ],
        },
        StructDef {
            name: "ValueDef",
            fields: vec![
                field("key", Ty::string()),
                field("name", Ty::string()),
                field("type", Ty::Enum(VALUE_TYPES)),
                field("description", Ty::string()),
                field("sample", Ty::nullable(Ty::Dyn)),
                field("fields", Ty::array(ref_str("ValueField"))),
                field("choices", Ty::array(Ty::string())),
            ],
        },
        StructDef {
            name: "ActionDef",
            fields: vec![
                field("key", Ty::string()),
                field("name", Ty::string()),
                field("description", Ty::string()),
                field("opens", Ty::array(Ty::string())),
                field("closes", Ty::array(Ty::string())),
                field("messages", Ty::array(Ty::string())),
                field("effects", Ty::array(ref_str("ExportEffect"))),
            ],
        },
        StructDef {
            name: "EffectOpen",
            fields: vec![
                field("when", Ty::array(condition())),
                field("effect", Ty::Enum(&["open"])),
                field("screen", Ty::string()),
                field("page", Ty::nullable(Ty::string())),
            ],
        },
        StructDef {
            name: "EffectClose",
            fields: vec![
                field("when", Ty::array(condition())),
                field("effect", Ty::Enum(&["close"])),
                field("screen", Ty::nullable(Ty::string())),
            ],
        },
        StructDef {
            name: "EffectPage",
            fields: vec![
                field("when", Ty::array(condition())),
                field("effect", Ty::Enum(&["page"])),
                field("screen", Ty::string()),
                field("page", Ty::string()),
            ],
        },
        StructDef {
            name: "EffectSet",
            fields: vec![
                field("when", Ty::array(condition())),
                field("effect", Ty::Enum(&["set"])),
                field("value", Ty::string()),
                field("literal", Ty::nullable(Ty::Dyn)),
                field("value_from", Ty::nullable(Ty::string())),
                field("multiply", Ty::integer()),
                field("add", Ty::integer()),
                field("base", Ty::nullable(Ty::string())),
                field("base_multiply", Ty::integer()),
                field("max_from", Ty::nullable(Ty::string())),
            ],
        },
        StructDef {
            name: "EffectToggle",
            fields: vec![
                field("when", Ty::array(condition())),
                field("effect", Ty::Enum(&["toggle"])),
                field("value", Ty::string()),
            ],
        },
        StructDef {
            name: "EffectStep",
            fields: vec![
                field("when", Ty::array(condition())),
                field("effect", Ty::Enum(&["step"])),
                field("value", Ty::string()),
                field("by", Ty::integer()),
                field("min", Ty::nullable(Ty::integer())),
                field("max", Ty::nullable(Ty::integer())),
                field("wrap", Ty::boolean()),
            ],
        },
        StructDef {
            name: "EffectFocus",
            fields: vec![
                field("when", Ty::array(condition())),
                field("effect", Ty::Enum(&["focus"])),
                field("element", Ty::nullable(Ty::string())),
            ],
        },
        StructDef {
            name: "EffectMessage",
            fields: vec![
                field("when", Ty::array(condition())),
                field("effect", Ty::Enum(&["message"])),
                field("message", Ty::string()),
            ],
        },
        StructDef {
            name: "EffectSound",
            fields: vec![
                field("when", Ty::array(condition())),
                field("effect", Ty::Enum(&["sound"])),
                field("sound", Ty::string()),
            ],
        },
        StructDef {
            name: "EffectSelect",
            fields: vec![
                field("when", Ty::array(condition())),
                field("effect", Ty::Enum(&["select"])),
                field("list", Ty::string()),
            ],
        },
        StructDef {
            name: "EffectKeypad",
            fields: vec![
                field("when", Ty::array(condition())),
                field("effect", Ty::Enum(&["keypad"])),
                field("operation", Ty::string()),
                field("value", Ty::string()),
                field("column", Ty::nullable(Ty::string())),
                field("row", Ty::nullable(Ty::string())),
                field("max_length", Ty::nullable(Ty::integer())),
            ],
        },
        StructDef {
            name: "EffectType",
            fields: vec![
                field("when", Ty::array(condition())),
                field("effect", Ty::Enum(&["type"])),
                field("element", Ty::string()),
                field("text", Ty::string()),
            ],
        },
        StructDef {
            name: "MessageCategory",
            fields: vec![
                field("key", Ty::string()),
                field("label", Ty::string()),
                field("label_resolved", Ty::string()),
            ],
        },
        StructDef {
            name: "MessageDef",
            fields: vec![
                field("key", Ty::string()),
                field("name", Ty::string()),
                field("trigger", Ty::Enum(TRIGGERS)),
                field("on", Ty::nullable(Ty::string())),
                field("when", Ty::array(condition())),
                field("category", Ty::nullable(Ty::string())),
                field("text", Ty::string()),
                field("text_resolved", Ty::string()),
                field("hold", Ty::boolean()),
                field("fixed", Ty::boolean()),
            ],
        },
        StructDef {
            name: "Messages",
            fields: vec![
                field("categories", Ty::map(ref_str("MessageCategory"))),
                field("messages", Ty::map(ref_str("MessageDef"))),
            ],
        },
        StructDef {
            name: "TextDef",
            fields: vec![
                field("key", Ty::string()),
                field("table", Ty::UInt),
                field("line", Ty::UInt),
                field("text", Ty::nullable(Ty::string())),
            ],
        },
        StructDef {
            name: "SoundDef",
            fields: vec![
                field("key", Ty::string()),
                field("name", Ty::string()),
                field("number", Ty::UInt),
            ],
        },
        StructDef {
            name: "CaseFields",
            fields: vec![
                case_field("name", Ty::string()),
                case_field("hidden", Ty::boolean()),
                case_field("in_front", Ty::boolean()),
                case_field("rect", rect()),
                case_field("hit", Ty::nullable(rect())),
                case_field("hover_hit", Ty::nullable(rect())),
                case_field("hit_shape", Ty::nullable(Ty::array(pair()))),
                case_field("parent", Ty::nullable(Ty::string())),
                case_field("clip", Ty::nullable(rect())),
                case_field("follow", ref_str("Follow")),
                case_field("action", Ty::nullable(Ty::string())),
                case_field("right_action", Ty::nullable(Ty::string())),
                case_field("double_action", Ty::nullable(Ty::string())),
                case_field("hint", Ty::nullable(Ty::string())),
                case_field("tooltip", Ty::nullable(ref_str("TooltipRef"))),
                case_field("sound", Ty::nullable(Ty::string())),
                case_field("drag", Ty::nullable(Ty::Enum(DRAG))),
                case_field("drop", Ty::array(ref_str("DropRule"))),
                case_field("shift", Ty::array(ref_str("ShiftRule"))),
                case_field("sprite", text_or_value()),
                case_field("state", text_or_value()),
                case_field("frame", number_ref()),
                case_field("alpha", number_ref()),
                case_field("tile", Ty::boolean()),
                case_field("color", text_or_value()),
                case_field("caption", Ty::string()),
                case_field("text", Ty::string()),
                case_field("style", text_or_value()),
                case_field("width", number_ref()),
                case_field("height", number_ref()),
                case_field("underline", Ty::boolean()),
                case_field("bold", Ty::boolean()),
                case_field("size", Ty::integer()),
                case_field("align", Ty::Enum(ALIGN)),
                case_field("picture_kind", Ty::string()),
                case_field("wrap", Ty::integer()),
                case_field("line_height", Ty::integer()),
                case_field("max_lines", Ty::integer()),
                case_field("value", Ty::string()),
                case_field("max_length", Ty::integer()),
                case_field("filter", Ty::Enum(EDIT_FILTER)),
                case_field("letter_case", Ty::Enum(TEXT_CASE)),
                case_field("password", Ty::boolean()),
                case_field("multiline", Ty::boolean()),
                case_field("editable", Ty::boolean()),
                case_field("lines", Ty::integer()),
                case_field("look", Ty::string()),
                case_field("border", Ty::boolean()),
                case_field("background", Ty::boolean()),
                case_field("strength", Ty::boolean()),
                case_field("spaces", Ty::Enum(SPACES)),
                case_field("min", number_ref()),
                case_field("max", number_ref()),
                case_field("source", Ty::string()),
                case_field("rows", Ty::integer()),
                case_field("columns", Ty::integer()),
                case_field("cell", pair()),
                case_field("flow", Ty::Enum(FLOW)),
                case_field("span", ref_str("ListSpan")),
                case_field("cell_height", number_ref()),
                case_field("grow", Ty::boolean()),
                case_field("places", Ty::Places),
                case_field("target", Ty::string()),
                case_field("position", number_ref()),
                case_field("up", ref_str("ScrollPart")),
                case_field("down", ref_str("ScrollPart")),
                case_field("thumb", ref_str("ScrollPart")),
                case_field("travel", Ty::integer()),
                case_field("step", Ty::integer()),
                case_field("repeat", Ty::integer()),
                case_field("knob", ref_str("SliderKnob")),
                case_field("bar_background", Ty::string()),
                case_field("bar_colors", Ty::array(ref_str("BarColor"))),
                case_field("segments", Ty::integer()),
                case_field("length", Ty::integer()),
                case_field("direction", direction()),
                case_field("pose", Ty::string()),
                case_field("special", Ty::string()),
                case_field("settings", Ty::map(Ty::Dyn)),
            ],
        },
        StructDef {
            name: "ElementCase",
            fields: vec![
                field("when", Ty::array(condition())),
                field("fields", ref_str("CaseFields")),
            ],
        },
        StructDef {
            name: "Element",
            fields: vec![
                field("id", Ty::string()),
                field("name", Ty::string()),
                field("kind", Ty::Enum(ELEMENT_KINDS)),
                field("parent", Ty::nullable(Ty::string())),
                field("hidden", Ty::boolean()),
                field("in_front", Ty::boolean()),
                field("rect", rect()),
                field("hit", Ty::nullable(rect())),
                field("hover_hit", Ty::nullable(rect())),
                field("hit_shape", Ty::nullable(Ty::array(pair()))),
                field("when", Ty::array(condition())),
                field("shift", Ty::array(ref_str("ShiftRule"))),
                field("action", Ty::nullable(Ty::string())),
                field("right_action", Ty::nullable(Ty::string())),
                field("double_action", Ty::nullable(Ty::string())),
                field("hint", Ty::nullable(Ty::string())),
                field("tooltip", Ty::nullable(ref_str("TooltipRef"))),
                field("sound", Ty::nullable(Ty::string())),
                field("drag", Ty::nullable(Ty::Enum(DRAG))),
                field("drop", Ty::array(ref_str("DropRule"))),
                field("anchor", Ty::nullable(Ty::array(Ty::string()))),
                field("clip", Ty::nullable(rect())),
                field("follow", Ty::nullable(ref_str("Follow"))),
                field("width", Ty::nullable(number_ref())),
                field("height", Ty::nullable(number_ref())),
                optional("sprite", text_or_value()),
                optional("state", text_or_value()),
                optional("frame", number_ref()),
                field("alpha", number_ref()),
                field("tile", Ty::boolean()),
                optional("color", text_or_value()),
                optional("caption", Ty::string()),
                optional("text", Ty::string()),
                optional("style", text_or_value()),
                optional("underline", Ty::boolean()),
                optional("bold", Ty::boolean()),
                optional("size", Ty::integer()),
                optional("align", Ty::Enum(ALIGN)),
                optional("picture_kind", Ty::string()),
                optional("wrap", Ty::integer()),
                optional("line_height", Ty::integer()),
                optional("max_lines", Ty::integer()),
                optional("value", Ty::string()),
                optional("max_length", Ty::integer()),
                optional("filter", Ty::Enum(EDIT_FILTER)),
                optional("letter_case", Ty::Enum(TEXT_CASE)),
                field("password", Ty::boolean()),
                field("multiline", Ty::boolean()),
                optional("editable", Ty::boolean()),
                optional("lines", Ty::integer()),
                optional("look", Ty::string()),
                field("border", Ty::boolean()),
                field("background", Ty::boolean()),
                field("strength", Ty::boolean()),
                optional("spaces", Ty::Enum(SPACES)),
                optional("min", number_ref()),
                optional("max", number_ref()),
                optional("source", Ty::string()),
                optional("rows", Ty::integer()),
                optional("columns", Ty::integer()),
                optional("cell", pair()),
                optional("flow", Ty::Enum(FLOW)),
                optional("span", ref_str("ListSpan")),
                optional("cell_height", number_ref()),
                field("grow", Ty::boolean()),
                optional("places", Ty::Places),
                optional("target", Ty::string()),
                optional("position", number_ref()),
                optional("up", ref_str("ScrollPart")),
                optional("down", ref_str("ScrollPart")),
                optional("thumb", ref_str("ScrollPart")),
                optional("travel", Ty::integer()),
                optional("step", Ty::integer()),
                optional("repeat", Ty::integer()),
                optional("knob", ref_str("SliderKnob")),
                optional("bar_background", Ty::string()),
                field("bar_colors", Ty::array(ref_str("BarColor"))),
                optional("segments", Ty::integer()),
                optional("length", Ty::integer()),
                optional("direction", direction()),
                optional("pose", Ty::string()),
                optional("special", Ty::string()),
                optional("settings", Ty::map(Ty::Dyn)),
                field("cases", Ty::array(ref_str("ElementCase"))),
            ],
        },
        StructDef {
            name: "ScreenLayout",
            fields: vec![
                field("when", Ty::array(condition())),
                field("rect", rect()),
                field("draggable", Ty::nullable(rect())),
            ],
        },
        StructDef {
            name: "Preview",
            fields: vec![
                field("name", Ty::string()),
                field("main", Ty::boolean()),
                field("hover", Ty::nullable(Ty::string())),
                field("hovers", Ty::array(Ty::string())),
                field("pressed", Ty::nullable(Ty::string())),
                field("focused", Ty::nullable(Ty::string())),
                field("open", Ty::array(Ty::string())),
                field("values", Ty::map(Ty::Dyn)),
            ],
        },
        StructDef {
            name: "ScreenSample",
            fields: vec![
                field("preview", Ty::nullable(Ty::string())),
                field("open", Ty::array(Ty::string())),
                field("values", Ty::map(Ty::Dyn)),
            ],
        },
        StructDef {
            name: "Screen",
            fields: vec![
                field("key", Ty::string()),
                field("name", Ty::string()),
                field("kind", Ty::Enum(SCREEN_KINDS)),
                field("rect", rect()),
                field("draggable", Ty::nullable(rect())),
                field("layer", Ty::integer()),
                field("wheel", Ty::boolean()),
                field("behind", Ty::array(Ty::string())),
                field("closes", Ty::array(Ty::string())),
                field("pages", Ty::array(Ty::string())),
                field("when", Ty::array(condition())),
                field("follow", Ty::nullable(ref_str("Follow"))),
                field("layouts", Ty::array(ref_str("ScreenLayout"))),
                field("elements", Ty::array(ref_str("Element"))),
                field("sample", ref_str("ScreenSample")),
                optional("previews", Ty::array(ref_str("Preview"))),
            ],
        },
        StructDef {
            name: "ScreenSize",
            fields: vec![
                field("width", Ty::integer()),
                field("height", Ty::integer()),
            ],
        },
        StructDef {
            name: "GuiExport",
            fields: vec![
                field("format", Ty::string()),
                field("version", Ty::UInt),
                field("screen", ref_str("ScreenSize")),
                field("theme", ref_str("Theme")),
                field("sprites", Ty::map(ref_str("Sprite"))),
                field("pictures", Ty::map(ref_str("Picture"))),
                field("values", Ty::map(ref_str("ValueDef"))),
                field("actions", Ty::map(ref_str("ActionDef"))),
                field("messages", ref_str("Messages")),
                field("texts", Ty::map(ref_str("TextDef"))),
                field("sounds", Ty::map(ref_str("SoundDef"))),
                field("screens", Ty::map(ref_str("Screen"))),
            ],
        },
    ]
}

// ---------------------------------------------------------------------------
// JSON Schema generation

fn json_type_for(ty: &Ty) -> Value {
    match ty {
        Ty::Str => serde_json::json!({"type": "string"}),
        Ty::Int => serde_json::json!({"type": "integer"}),
        Ty::UInt => serde_json::json!({"type": "integer", "minimum": 0}),
        Ty::Bool => serde_json::json!({"type": "boolean"}),
        Ty::Enum(values) => serde_json::json!({"type": "string", "enum": values}),
        Ty::Ref(name) => serde_json::json!({"$ref": format!("#/$defs/{name}")}),
        Ty::Array(inner) => serde_json::json!({
            "type": "array",
            "items": json_type_for(inner),
        }),
        Ty::Map(inner) => serde_json::json!({
            "type": "object",
            "additionalProperties": json_type_for(inner),
        }),
        Ty::Nullable(inner) => serde_json::json!({
            "anyOf": [json_type_for(inner), {"type": "null"}],
        }),
        Ty::OneOf(variants) => serde_json::json!({
            "oneOf": variants.iter().map(json_type_for).collect::<Vec<_>>(),
        }),
        Ty::Dyn => serde_json::json!({"$ref": "#/$defs/DynValue"}),
        Ty::Rect => serde_json::json!({
            "type": "array",
            "items": {"type": "integer"},
            "minItems": 4,
            "maxItems": 4,
        }),
        Ty::Pair => serde_json::json!({
            "type": "array",
            "items": {"type": "integer"},
            "minItems": 2,
            "maxItems": 2,
        }),
        Ty::Triple => serde_json::json!({
            "type": "array",
            "items": {"type": "integer"},
            "minItems": 3,
            "maxItems": 3,
        }),
        Ty::Places => serde_json::json!({
            "type": "object",
            "additionalProperties": {
                "type": "array",
                "items": {
                    "type": "array",
                    "items": {"type": "integer"},
                    "minItems": 2,
                    "maxItems": 2
                }
            }
        }),
    }
}

fn object_schema(fields: &[Field]) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for field in fields {
        properties.insert(field.name.to_owned(), json_type_for(&field.ty));
        if !field.optional {
            required.push(Value::String(field.name.to_owned()));
        }
    }
    serde_json::json!({
        "type": "object",
        "properties": Value::Object(properties),
        "required": required,
        "additionalProperties": false,
    })
}

/// The generated JSON Schema (draft 2020-12) text.
pub fn json_schema() -> Result<String, GuiExportError> {
    let defs = model_defs();
    let mut defs_map = Map::new();
    for def in &defs {
        if def.name == "Condition" {
            continue;
        }
        defs_map.insert(def.name.to_owned(), object_schema(&def.fields));
    }
    defs_map.insert(
        "Condition".to_owned(),
        serde_json::json!({
            "oneOf": [
                {"$ref": "#/$defs/AllCondition"},
                {"$ref": "#/$defs/AnyCondition"},
                {"$ref": "#/$defs/ConditionTest"}
            ]
        }),
    );
    defs_map.insert(
        "ExportEffect".to_owned(),
        serde_json::json!({
            "oneOf": [
                {"$ref": "#/$defs/EffectOpen"},
                {"$ref": "#/$defs/EffectClose"},
                {"$ref": "#/$defs/EffectPage"},
                {"$ref": "#/$defs/EffectSet"},
                {"$ref": "#/$defs/EffectToggle"},
                {"$ref": "#/$defs/EffectStep"},
                {"$ref": "#/$defs/EffectFocus"},
                {"$ref": "#/$defs/EffectMessage"},
                {"$ref": "#/$defs/EffectSound"},
                {"$ref": "#/$defs/EffectSelect"},
                {"$ref": "#/$defs/EffectKeypad"},
                {"$ref": "#/$defs/EffectType"}
            ]
        }),
    );
    defs_map.insert(
        "DynValue".to_owned(),
        serde_json::json!({
            "oneOf": [
                {"type": "boolean"},
                {"type": "integer"},
                {"type": "string"},
                {
                    "type": "array",
                    "items": {"$ref": "#/$defs/DynValue"}
                },
                {
                    "type": "object",
                    "additionalProperties": {"$ref": "#/$defs/DynValue"}
                }
            ]
        }),
    );
    let schema = serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://eostudio.invalid/schemas/gui.schema.json",
        "title": "EO Studio GUI export",
        "description": "Resolved GUI data exported by EO Studio. See GUIDE.md for reading rules.",
        "$ref": "#/$defs/GuiExport",
        "$defs": Value::Object(defs_map),
    });
    let mut text = serde_json::to_string_pretty(&schema)
        .map_err(|error| GuiExportError::Json(error.to_string()))?;
    text.push('\n');
    Ok(text)
}

// ---------------------------------------------------------------------------
// XSD generation

fn xsd_tag_attrs(ty: &Ty) -> Vec<&'static str> {
    match ty {
        Ty::Str | Ty::Enum(_) => vec!["s"],
        Ty::Int | Ty::UInt => vec!["n"],
        Ty::Bool => vec!["b"],
        Ty::Array(_) | Ty::Rect | Ty::Pair | Ty::Triple | Ty::Places => vec!["a"],
        Ty::Map(_) => vec!["o"],
        Ty::Ref(name) => match *name {
            "DynValue" => vec!["s", "n", "b", "a", "o", "z"],
            _ => vec!["o"],
        },
        Ty::Dyn => vec!["s", "n", "b", "a", "o", "z"],
        Ty::OneOf(variants) => {
            let mut out = Vec::new();
            for variant in variants {
                for tag in xsd_tag_attrs(variant) {
                    if !out.contains(&tag) {
                        out.push(tag);
                    }
                }
            }
            out
        }
        Ty::Nullable(inner) => {
            let mut out = xsd_tag_attrs(inner);
            if !out.contains(&"z") {
                out.push("z");
            }
            out
        }
    }
}

fn xsd_attr(tag: &str, required: bool) -> String {
    let use_attr = if required { "required" } else { "optional" };
    format!("<xs:attribute name=\"t\" use=\"{use_attr}\" fixed=\"{tag}\"/>")
}

fn xsd_inline_type(ty: &Ty, defs: &BTreeMap<&'static str, &StructDef>) -> String {
    match ty {
        Ty::Str => "StringValue".to_owned(),
        Ty::Int => "IntegerValue".to_owned(),
        Ty::UInt => "NonNegativeIntegerValue".to_owned(),
        Ty::Bool => "BooleanValue".to_owned(),
        Ty::Enum(_) => "StringValue".to_owned(),
        Ty::Ref(name) => (*name).to_owned(),
        Ty::Dyn => "DynValue".to_owned(),
        Ty::Rect | Ty::Pair | Ty::Triple => {
            let count = match ty {
                Ty::Rect => 4,
                Ty::Pair => 2,
                _ => 3,
            };
            format!(
                "<xs:complexType><xs:sequence><xs:element name=\"item\" type=\"IntegerValue\" minOccurs=\"{count}\" maxOccurs=\"{count}\"/></xs:sequence>{}</xs:complexType>",
                xsd_attr("a", true)
            )
        }
        Ty::Places => format!(
            "<xs:complexType><xs:choice minOccurs=\"0\" maxOccurs=\"unbounded\"><xs:any processContents=\"skip\"/></xs:choice>{}</xs:complexType>",
            xsd_attr("o", true)
        ),
        Ty::Array(inner) => {
            let inner_type = xsd_inline_type(inner, defs);
            let body = if inner_type.starts_with('<') {
                format!(
                    "<xs:element name=\"item\" minOccurs=\"0\" maxOccurs=\"unbounded\">{inner_type}</xs:element>"
                )
            } else {
                format!(
                    "<xs:element name=\"item\" type=\"{inner_type}\" minOccurs=\"0\" maxOccurs=\"unbounded\"/>"
                )
            };
            format!(
                "<xs:complexType><xs:sequence>{body}</xs:sequence>{}</xs:complexType>",
                xsd_attr("a", true)
            )
        }
        Ty::Map(_) => format!(
            "<xs:complexType><xs:choice minOccurs=\"0\" maxOccurs=\"unbounded\"><xs:any processContents=\"skip\"/></xs:choice>{}</xs:complexType>",
            xsd_attr("o", false)
        ),
        Ty::Nullable(_) => {
            let tags = xsd_tag_attrs(ty);
            let mut attr = String::from(
                "<xs:attribute name=\"t\" use=\"optional\"><xs:simpleType><xs:restriction base=\"xs:string\">",
            );
            for tag in tags {
                attr.push_str(&format!("<xs:enumeration value=\"{tag}\"/>"));
            }
            attr.push_str("</xs:restriction></xs:simpleType></xs:attribute>");
            format!(
                "<xs:complexType mixed=\"true\"><xs:choice minOccurs=\"0\" maxOccurs=\"unbounded\"><xs:any processContents=\"skip\"/></xs:choice>{attr}</xs:complexType>"
            )
        }
        Ty::OneOf(variants) => {
            let tags = xsd_tag_attrs(ty);
            let mut attr = String::from(
                "<xs:attribute name=\"t\" use=\"optional\"><xs:simpleType><xs:restriction base=\"xs:string\">",
            );
            for tag in tags {
                attr.push_str(&format!("<xs:enumeration value=\"{tag}\"/>"));
            }
            attr.push_str("</xs:restriction></xs:simpleType></xs:attribute>");
            let mut branches = String::new();
            let mut seen = std::collections::BTreeSet::new();
            for variant in variants {
                if let Ty::Ref(name) = variant
                    && let Some(def) = defs.get(name)
                {
                    for field in &def.fields {
                        if !seen.insert(field.name) {
                            continue;
                        }
                        let ty_text = xsd_inline_type(&field.ty, defs);
                        if ty_text.starts_with('<') {
                            branches.push_str(&format!(
                                "<xs:element name=\"{}\" minOccurs=\"0\" maxOccurs=\"1\">{ty_text}</xs:element>",
                                field.name
                            ));
                        } else {
                            branches.push_str(&format!(
                                "<xs:element name=\"{}\" type=\"{ty_text}\" minOccurs=\"0\" maxOccurs=\"1\"/>",
                                field.name
                            ));
                        }
                    }
                }
            }
            let choice = if branches.is_empty() {
                String::new()
            } else {
                format!("<xs:choice minOccurs=\"0\" maxOccurs=\"unbounded\">{branches}</xs:choice>")
            };
            format!("<xs:complexType mixed=\"true\">{choice}{attr}</xs:complexType>")
        }
    }
}

fn xsd_element(field: &Field, defs: &BTreeMap<&'static str, &StructDef>) -> String {
    let min = if field.optional { 0 } else { 1 };
    let ty_text = xsd_inline_type(&field.ty, defs);
    if ty_text.starts_with('<') {
        format!(
            "<xs:element name=\"{}\" minOccurs=\"{min}\" maxOccurs=\"1\">{ty_text}</xs:element>",
            field.name
        )
    } else {
        format!(
            "<xs:element name=\"{}\" type=\"{ty_text}\" minOccurs=\"{min}\" maxOccurs=\"1\"/>",
            field.name
        )
    }
}

/// The generated XML Schema (XSD) text.
pub fn xsd() -> Result<String, GuiExportError> {
    let defs = model_defs();
    let by_name: BTreeMap<&'static str, &StructDef> =
        defs.iter().map(|def| (def.name, def)).collect();
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" elementFormDefault=\"qualified\">\n");
    out.push_str("  <xs:complexType name=\"StringValue\"><xs:simpleContent><xs:extension base=\"xs:string\"><xs:attribute name=\"t\" use=\"required\" fixed=\"s\"/></xs:extension></xs:simpleContent></xs:complexType>\n");
    out.push_str("  <xs:complexType name=\"IntegerValue\"><xs:simpleContent><xs:extension base=\"xs:integer\"><xs:attribute name=\"t\" use=\"required\" fixed=\"n\"/></xs:extension></xs:simpleContent></xs:complexType>\n");
    out.push_str("  <xs:complexType name=\"NonNegativeIntegerValue\"><xs:simpleContent><xs:extension base=\"xs:nonNegativeInteger\"><xs:attribute name=\"t\" use=\"required\" fixed=\"n\"/></xs:extension></xs:simpleContent></xs:complexType>\n");
    out.push_str("  <xs:complexType name=\"BooleanValue\"><xs:simpleContent><xs:extension base=\"xs:boolean\"><xs:attribute name=\"t\" use=\"required\" fixed=\"b\"/></xs:extension></xs:simpleContent></xs:complexType>\n");
    out.push_str("  <xs:complexType name=\"NullValue\"><xs:attribute name=\"t\" use=\"required\" fixed=\"z\"/></xs:complexType>\n");
    out.push_str("  <xs:complexType name=\"DynValue\" mixed=\"true\"><xs:choice minOccurs=\"0\" maxOccurs=\"unbounded\"><xs:element name=\"item\" type=\"DynValue\"/><xs:any processContents=\"skip\"/></xs:choice><xs:attribute name=\"t\" use=\"optional\"><xs:simpleType><xs:restriction base=\"xs:string\"><xs:enumeration value=\"s\"/><xs:enumeration value=\"n\"/><xs:enumeration value=\"b\"/><xs:enumeration value=\"a\"/><xs:enumeration value=\"o\"/><xs:enumeration value=\"z\"/></xs:restriction></xs:simpleType></xs:attribute></xs:complexType>\n");
    let condition_type = Ty::OneOf(vec![
        ref_str("AllCondition"),
        ref_str("AnyCondition"),
        ref_str("ConditionTest"),
    ]);
    let condition_xml = xsd_inline_type(&condition_type, &by_name);
    out.push_str(&condition_xml.replacen(
        "<xs:complexType",
        "<xs:complexType name=\"Condition\"",
        1,
    ));
    out.push('\n');
    let effect_type = Ty::OneOf(vec![
        ref_str("EffectOpen"),
        ref_str("EffectClose"),
        ref_str("EffectPage"),
        ref_str("EffectSet"),
        ref_str("EffectToggle"),
        ref_str("EffectStep"),
        ref_str("EffectFocus"),
        ref_str("EffectMessage"),
        ref_str("EffectSound"),
        ref_str("EffectSelect"),
        ref_str("EffectKeypad"),
        ref_str("EffectType"),
    ]);
    let effect_xml = xsd_inline_type(&effect_type, &by_name);
    out.push_str(&effect_xml.replacen(
        "<xs:complexType",
        "<xs:complexType name=\"ExportEffect\"",
        1,
    ));
    out.push('\n');
    for def in &defs {
        if def.name == "Condition" {
            continue;
        }
        out.push_str(&format!("  <xs:complexType name=\"{}\">\n", def.name));
        out.push_str("    <xs:all>\n");
        for field in &def.fields {
            out.push_str("      ");
            out.push_str(&xsd_element(field, &by_name));
            out.push('\n');
        }
        out.push_str("    </xs:all>\n");
        out.push_str("    <xs:attribute name=\"t\" use=\"optional\" fixed=\"o\"/>\n");
        out.push_str("  </xs:complexType>\n");
    }
    let root = by_name["GuiExport"];
    out.push_str("  <xs:element name=\"gui-shared\">\n    <xs:complexType>\n      <xs:all>\n");
    for field in &root.fields {
        if field.name == "screens" {
            continue;
        }
        out.push_str("        ");
        out.push_str(&xsd_element(field, &by_name));
        out.push('\n');
    }
    out.push_str("      </xs:all>\n    </xs:complexType>\n  </xs:element>\n");
    out.push_str("  <xs:element name=\"screen\" type=\"Screen\"/>\n");
    out.push_str("</xs:schema>\n");
    Ok(out)
}

// ---------------------------------------------------------------------------
// Small JSON Schema validator

fn resolve_ref<'a>(schema: &'a Value, defs: &'a Value) -> &'a Value {
    let Some(reference) = schema.get("$ref").and_then(Value::as_str) else {
        return schema;
    };
    let Some(name) = reference.strip_prefix("#/$defs/") else {
        return schema;
    };
    defs.get(name).unwrap_or(schema)
}

fn type_matches(instance: &Value, ty: &str) -> bool {
    match ty {
        "object" => instance.is_object(),
        "array" => instance.is_array(),
        "string" => instance.is_string(),
        "integer" => instance.is_i64() || instance.is_u64(),
        "boolean" => instance.is_boolean(),
        "null" => instance.is_null(),
        _ => true,
    }
}

fn validate_json_value(instance: &Value, schema: &Value, root: &Value, path: &str) -> Vec<String> {
    let defs = root.get("$defs").cloned().unwrap_or(Value::Null);
    validate_json_inner(instance, schema, &defs, path)
}

fn validate_json_inner(instance: &Value, schema: &Value, defs: &Value, path: &str) -> Vec<String> {
    let schema = resolve_ref(schema, defs);
    let mut errors = Vec::new();
    if let Some(ty) = schema.get("type").and_then(Value::as_str)
        && !type_matches(instance, ty)
    {
        errors.push(format!("{path}: expected {ty}, found {instance}"));
        return errors;
    }
    if let Some(values) = schema.get("enum").and_then(Value::as_array)
        && !values.contains(instance)
    {
        errors.push(format!("{path}: {instance} is not one of {values:?}"));
    }
    if let Some(minimum) = schema.get("minimum").and_then(Value::as_i64)
        && let Some(number) = instance.as_i64()
        && number < minimum
    {
        errors.push(format!("{path}: {number} is below {minimum}"));
    }
    if let Some(variants) = schema.get("oneOf").and_then(Value::as_array) {
        let matches = variants
            .iter()
            .filter(|variant| validate_json_inner(instance, variant, defs, path).is_empty())
            .count();
        if matches != 1 {
            errors.push(format!(
                "{path}: matched {matches} oneOf branches (expected 1): {instance}"
            ));
        }
    }
    if let Some(variants) = schema.get("anyOf").and_then(Value::as_array) {
        let matches = variants
            .iter()
            .any(|variant| validate_json_inner(instance, variant, defs, path).is_empty());
        if !matches {
            errors.push(format!("{path}: matched no anyOf branch: {instance}"));
        }
    }
    if let Some(object) = instance.as_object() {
        let properties = schema.get("properties").and_then(Value::as_object);
        if let Some(required) = schema.get("required").and_then(Value::as_array) {
            for name in required.iter().filter_map(Value::as_str) {
                if !object.contains_key(name) {
                    errors.push(format!("{path}: missing required field `{name}`"));
                }
            }
        }
        for (key, value) in object {
            if let Some(property) = properties.and_then(|props| props.get(key)) {
                errors.extend(validate_json_inner(
                    value,
                    property,
                    defs,
                    &format!("{path}.{key}"),
                ));
            } else if let Some(additional) = schema.get("additionalProperties") {
                match additional {
                    Value::Bool(false) => {
                        errors.push(format!("{path}: unknown field `{key}`"));
                    }
                    Value::Bool(true) => {}
                    other => errors.extend(validate_json_inner(
                        value,
                        other,
                        defs,
                        &format!("{path}.{key}"),
                    )),
                }
            }
        }
    }
    if let Some(array) = instance.as_array() {
        if let Some(min) = schema.get("minItems").and_then(Value::as_u64)
            && (array.len() as u64) < min
        {
            errors.push(format!("{path}: fewer than {min} items"));
        }
        if let Some(max) = schema.get("maxItems").and_then(Value::as_u64)
            && (array.len() as u64) > max
        {
            errors.push(format!("{path}: more than {max} items"));
        }
        if let Some(items) = schema.get("items") {
            for (index, item) in array.iter().enumerate() {
                errors.extend(validate_json_inner(
                    item,
                    items,
                    defs,
                    &format!("{path}[{index}]"),
                ));
            }
        }
    }
    errors
}

/// Validates one JSON export document against the generated schema text.
pub fn validate_json_document(document: &str, schema_text: &str) -> Result<(), String> {
    let instance: Value =
        serde_json::from_str(document).map_err(|error| format!("invalid JSON: {error}"))?;
    let schema: Value = serde_json::from_str(schema_text)
        .map_err(|error| format!("invalid schema JSON: {error}"))?;
    let errors = validate_json_value(&instance, &schema, &schema, "$");
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

// ---------------------------------------------------------------------------
// Small XSD validator for the subset generated above

fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn attr<'a>(node: &'a XmlNode, name: &str) -> Option<&'a str> {
    node.attrs.get(name).map(String::as_str)
}

fn child<'a>(node: &'a XmlNode, name: &str) -> Option<&'a XmlNode> {
    node.children
        .iter()
        .find(|child| local_name(&child.name) == name)
}

struct XsdSchema {
    complex_types: BTreeMap<String, XmlNode>,
    simple_types: BTreeMap<String, XmlNode>,
    elements: BTreeMap<String, XmlNode>,
}

fn parse_xsd(text: &str) -> Result<XsdSchema, String> {
    let root = parse_xml_document(text).map_err(|error| error.to_string())?;
    if local_name(&root.name) != "schema" {
        return Err("XSD root is not xs:schema".to_owned());
    }
    let mut schema = XsdSchema {
        complex_types: BTreeMap::new(),
        simple_types: BTreeMap::new(),
        elements: BTreeMap::new(),
    };
    for node in &root.children {
        let name = attr(node, "name").unwrap_or_default().to_owned();
        match local_name(&node.name) {
            "complexType" if !name.is_empty() => {
                schema.complex_types.insert(name, node.clone());
            }
            "simpleType" if !name.is_empty() => {
                schema.simple_types.insert(name, node.clone());
            }
            "element" if !name.is_empty() => {
                schema.elements.insert(name, node.clone());
            }
            _ => {}
        }
    }
    Ok(schema)
}

fn check_attrs(node: &XmlNode, type_node: &XmlNode) -> Vec<String> {
    let mut errors = Vec::new();
    for attr_decl in &type_node.children {
        if local_name(&attr_decl.name) != "attribute" {
            continue;
        }
        let name = attr(attr_decl, "name").unwrap_or_default();
        let use_attr = attr(attr_decl, "use").unwrap_or("optional");
        let value = node.attrs.get(name);
        if value.is_none() && use_attr == "required" {
            errors.push(format!(
                "<{}>: missing required attribute `{name}`",
                node.name
            ));
        }
        if let (Some(value), Some(fixed)) = (value, attr(attr_decl, "fixed"))
            && value != fixed
        {
            errors.push(format!(
                "<{}>: attribute `{name}` must be `{fixed}`, found `{value}`",
                node.name
            ));
        }
    }
    errors
}

fn check_simple_text(text: &str, base: &str) -> Vec<String> {
    let trimmed = text.trim();
    match base {
        "xs:integer" | "integer" => {
            if trimmed.parse::<i64>().is_err() {
                vec![format!("`{text}` is not an integer")]
            } else {
                Vec::new()
            }
        }
        "xs:nonNegativeInteger" | "nonNegativeInteger" => match trimmed.parse::<u64>() {
            Ok(_) => Vec::new(),
            Err(_) => vec![format!("`{text}` is not a non-negative integer")],
        },
        "xs:boolean" | "boolean" => {
            if matches!(trimmed, "true" | "false" | "1" | "0") {
                Vec::new()
            } else {
                vec![format!("`{text}` is not a boolean")]
            }
        }
        _ => Vec::new(),
    }
}

fn validate_named_type(
    node: &XmlNode,
    type_name: &str,
    schema: &XsdSchema,
    path: &str,
) -> Vec<String> {
    if let Some(complex) = schema.complex_types.get(type_name) {
        return validate_complex(node, complex, schema, path);
    }
    if let Some(simple) = schema.simple_types.get(type_name) {
        return validate_simple_type(&node.text, simple, schema, path);
    }
    validate_builtin_type(node, type_name, path)
}

fn validate_builtin_type(node: &XmlNode, type_name: &str, path: &str) -> Vec<String> {
    let base = local_name(type_name);
    if matches!(
        base,
        "string" | "integer" | "nonNegativeInteger" | "boolean" | "anyType"
    ) {
        if base != "string" && base != "anyType" {
            return check_simple_text(&node.text, base)
                .into_iter()
                .map(|error| format!("{path}: {error}"))
                .collect();
        }
        return Vec::new();
    }
    vec![format!("{path}: unknown XSD type `{type_name}`")]
}

fn validate_simple_type(
    text: &str,
    simple: &XmlNode,
    schema: &XsdSchema,
    path: &str,
) -> Vec<String> {
    let mut errors = Vec::new();
    if let Some(restriction) = child(simple, "restriction") {
        let base = attr(restriction, "base").unwrap_or("xs:string");
        for error in check_simple_text(text, base) {
            errors.push(format!("{path}: {error}"));
        }
        for enum_node in &restriction.children {
            if local_name(&enum_node.name) == "enumeration" {
                // Handled below as a set.
                let _ = enum_node;
            }
        }
        let values: Vec<&str> = restriction
            .children
            .iter()
            .filter(|node| local_name(&node.name) == "enumeration")
            .filter_map(|node| attr(node, "value"))
            .collect();
        if !values.is_empty() && !values.iter().any(|value| *value == text.trim()) {
            errors.push(format!("{path}: `{text}` is not one of {values:?}"));
        }
        let _ = schema;
    }
    errors
}

fn element_decl_matches(decl: &XmlNode, child: &XmlNode) -> bool {
    attr(decl, "name").is_some_and(|name| name == local_name(&child.name))
}

fn validate_element_against_decl(
    node: &XmlNode,
    decl: &XmlNode,
    schema: &XsdSchema,
    path: &str,
) -> Vec<String> {
    if let Some(type_name) = attr(decl, "type") {
        validate_named_type(node, type_name, schema, path)
    } else if let Some(inline) = child(decl, "complexType") {
        validate_complex(node, inline, schema, path)
    } else if let Some(inline) = child(decl, "simpleType") {
        validate_simple_type(&node.text, inline, schema, path)
    } else {
        Vec::new()
    }
}

fn collect_element_decls<'a>(node: &'a XmlNode, out: &mut Vec<&'a XmlNode>, has_any: &mut bool) {
    for child in &node.children {
        match local_name(&child.name) {
            "element" => out.push(child),
            "any" => *has_any = true,
            "sequence" | "choice" | "all" => collect_element_decls(child, out, has_any),
            _ => {}
        }
    }
}

fn validate_complex(
    node: &XmlNode,
    complex: &XmlNode,
    schema: &XsdSchema,
    path: &str,
) -> Vec<String> {
    let mut errors = check_attrs(node, complex);
    if let Some(simple_content) = child(complex, "simpleContent")
        && let Some(extension) = child(simple_content, "extension")
    {
        let base = attr(extension, "base").unwrap_or("xs:string");
        if let Some(simple) = schema.simple_types.get(base) {
            errors.extend(
                validate_simple_type(&node.text, simple, schema, path)
                    .into_iter()
                    .map(|error| format!("{path}: {error}")),
            );
        } else {
            for error in check_simple_text(&node.text, base) {
                errors.push(format!("{path}: {error}"));
            }
        }
        return errors;
    }
    let mut declared = Vec::new();
    let mut has_any = false;
    for part in &complex.children {
        match local_name(&part.name) {
            "sequence" | "choice" | "all" => {
                collect_element_decls(part, &mut declared, &mut has_any);
            }
            _ => {}
        }
    }
    // Any wildcard skips its whole content.
    if has_any {
        for child in &node.children {
            if let Some(decl) = decl_for(&declared, child) {
                errors.extend(validate_element_against_decl(
                    child,
                    decl,
                    schema,
                    &format!("{path}/{}", child.name),
                ));
            }
        }
        return errors;
    }
    for child in &node.children {
        let Some(decl) = decl_for(&declared, child) else {
            errors.push(format!("{path}: unexpected element `<{}>`", child.name));
            continue;
        };
        errors.extend(validate_element_against_decl(
            child,
            decl,
            schema,
            &format!("{path}/{}", child.name),
        ));
    }
    for decl in &declared {
        let name = attr(decl, "name").unwrap_or_default();
        let min = attr(decl, "minOccurs")
            .and_then(|text| text.parse::<usize>().ok())
            .unwrap_or(1);
        let max = attr(decl, "maxOccurs");
        let count = node
            .children
            .iter()
            .filter(|child| local_name(&child.name) == name)
            .count();
        if count < min {
            errors.push(format!("{path}: missing element `<{name}>`"));
        }
        let unlimited = max == Some("unbounded");
        if !unlimited
            && let Some(max) = max.and_then(|text| text.parse::<usize>().ok())
            && count > max
        {
            errors.push(format!("{path}: too many `<{name}>` elements"));
        }
    }
    errors
}

fn decl_for<'a>(declared: &[&'a XmlNode], child: &XmlNode) -> Option<&'a XmlNode> {
    declared
        .iter()
        .copied()
        .find(|decl| element_decl_matches(decl, child))
}

/// Validates every `gui/*.xml` file against the generated XSD text.
pub fn validate_xml_documents(
    files: &BTreeMap<String, Vec<u8>>,
    xsd_text: &str,
) -> Result<(), String> {
    let schema = parse_xsd(xsd_text)?;
    let mut errors = Vec::new();
    for (path, bytes) in files {
        if !path.ends_with(".xml") {
            continue;
        }
        let text = String::from_utf8(bytes.clone())
            .map_err(|error| format!("{path} is not UTF-8: {error}"))?;
        let root = parse_xml_document(&text).map_err(|error| format!("{path}: {error}"))?;
        let root_name = local_name(&root.name);
        let Some(decl) = schema.elements.get(root_name) else {
            errors.push(format!("{path}: no global element `{root_name}`"));
            continue;
        };
        let result = if let Some(type_name) = attr(decl, "type") {
            validate_named_type(&root, type_name, &schema, &format!("{path}:{root_name}"))
        } else if let Some(complex) = child(decl, "complexType") {
            validate_complex(&root, complex, &schema, &format!("{path}:{root_name}"))
        } else {
            Vec::new()
        };
        errors.extend(result);
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}
