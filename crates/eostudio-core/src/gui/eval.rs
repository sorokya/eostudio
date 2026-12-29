//! Evaluation of GUI screens into ordered draw items and click areas.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::model::*;
use super::template::{TemplatePart, parse_template, render_parts, render_template};

/// State of the client used to evaluate a screen.
#[derive(Debug, Clone, Default)]
pub struct GuiState {
    pub values: BTreeMap<String, GuiValue>,
    pub hovered: Option<String>,
    /// All hovered ids (a preview may light several parts at once).
    pub hovers: Vec<String>,
    pub pressed: Option<String>,
    pub focused: Option<String>,
    pub open_screens: Vec<String>,
    pub texts: BTreeMap<String, String>,
    /// Pointer and map tile positions for elements with `follow`.
    pub pointer: Option<[i32; 2]>,
    pub tile: Option<[i32; 2]>,
}

impl GuiState {
    /// A state filled with every value's sample (or the type's default).
    pub fn new(data: &GuiData) -> Self {
        let mut state = Self::default();
        for value in data.values.values() {
            let default = value.sample.clone().unwrap_or_else(|| default_value(value));
            state.values.insert(value.key.clone(), default);
        }
        state
    }

    pub fn set(&mut self, key: impl Into<String>, value: GuiValue) -> &mut Self {
        self.values.insert(key.into(), value);
        self
    }

    pub fn open(&mut self, screen: impl Into<String>) -> &mut Self {
        let key = screen.into();
        if !self.open_screens.contains(&key) {
            self.open_screens.push(key);
        }
        self
    }

    /// Opens `screen_key` together with its `behind` surroundings, keeping their order.
    pub fn open_with_behind(&mut self, data: &GuiData, screen_key: &str) -> &mut Self {
        for key in data.screen_with_behind(screen_key) {
            if !self.open_screens.contains(&key) {
                self.open_screens.push(key);
            }
        }
        self
    }

    /// Whether the element id (or part/list entry) is hovered.
    pub fn is_hovered(&self, id: &str) -> bool {
        self.hovered.as_deref() == Some(id)
            || self.hovers.iter().any(|hover| {
                hover == id
                    || hover
                        .strip_prefix(id)
                        .is_some_and(|rest| rest.starts_with('#') || rest.starts_with(':'))
            })
    }

    /// Whether exactly this hover id is hovered.
    pub fn is_hovered_exact(&self, id: &str) -> bool {
        self.hovered.as_deref() == Some(id) || self.hovers.iter().any(|hover| hover == id)
    }

    /// Builds the state of one preview of `screen_key`.
    pub fn for_preview(data: &GuiData, screen_key: &str, preview: &Preview) -> Self {
        let mut state = Self::new(data);
        for (key, value) in &preview.values {
            state.values.insert(key.clone(), value.clone());
        }
        state.hovered = preview
            .hover
            .clone()
            .or_else(|| preview.hovers.first().cloned());
        state.hovers = if preview.hovers.is_empty() {
            preview.hover.iter().cloned().collect()
        } else {
            preview.hovers.clone()
        };
        state.pressed = preview.pressed.clone();
        state.focused = preview.focused.clone();
        if preview.open.is_empty() {
            state.open_with_behind(data, screen_key);
        } else {
            state.open_screens = preview.open.clone();
            if !state.open_screens.iter().any(|key| key == screen_key) {
                state.open_screens.push(screen_key.to_owned());
            }
        }
        state
    }
}

/// Real text metrics supplied by the caller (the renderer's strikes or a table).
pub trait TextMetrics {
    /// Returns `(width, line_height)` in pixels for one line of text.
    fn measure(&self, text: &str, face: &str, size: i32, bold: bool) -> (i32, i32);
}

/// No metrics: used only by callers that do not draw or wrap text (widths are zero).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoTextMetrics;

impl TextMetrics for NoTextMetrics {
    fn measure(&self, _text: &str, _face: &str, _size: i32, _bold: bool) -> (i32, i32) {
        (0, 0)
    }
}

fn default_value(value: &ValueDef) -> GuiValue {
    match value.kind {
        ValueType::Text | ValueType::Choice | ValueType::Color => GuiValue::Text(String::new()),
        ValueType::Number => GuiValue::Number(0),
        ValueType::Flag => GuiValue::Flag(false),
        ValueType::Graphic => value
            .choices
            .first()
            .map(|choice| GuiValue::Text(choice.clone()))
            .unwrap_or(GuiValue::Number(0)),
        ValueType::Figure => GuiValue::Map(BTreeMap::new()),
        ValueType::List => GuiValue::List(Vec::new()),
    }
}

/// One draw item produced by evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawItem {
    pub element: String,
    pub list_entry: Option<usize>,
    pub kind: DrawKind,
    /// Clip rectangle in screen coordinates (from an element's `clip`).
    pub clip: Option<Rect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawKind {
    Sprite(DrawSprite),
    Fill(DrawFill),
    Text(DrawText),
    Graphic(DrawGraphic),
    Figure(DrawFigure),
    Special(DrawSpecial),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawSprite {
    pub file: u32,
    pub graphic: u32,
    pub src: Rect,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub transparent: Transparent,
    pub alpha: u8,
    pub sprite_key: String,
    pub state: Option<String>,
    pub frame: u32,
    /// Nine-part slices `[left, top, right, bottom]` for a resized frame.
    pub slices: Option<[i32; 4]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawFill {
    pub rect: Rect,
    pub color: [u8; 3],
    pub alpha: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawText {
    pub text: String,
    pub face: String,
    pub size: i32,
    pub color: [u8; 3],
    pub alpha: u8,
    pub underline: bool,
    pub bold: bool,
    /// True when the words come from a value rather than fixed UI text.
    pub content: bool,
    /// X anchor (left, center or right according to `align`).
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub align: Align,
}

/// A numeric picture drawn from its `[picture_kind.<key>]` rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawGraphic {
    pub key: String,
    pub value: GuiValue,
    pub rect: Rect,
    pub align: Align,
    pub alpha: u8,
    pub picture: PictureKind,
    pub frame: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawFigure {
    pub value: GuiValue,
    pub direction: GuiValue,
    pub pose: String,
    pub rect: Rect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawSpecial {
    pub name: String,
    pub rect: Rect,
    pub settings: SettingMap,
}

/// One clickable area found while evaluating (coordinates on the 640x480 screen).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HitArea {
    pub element: String,
    pub rect: Rect,
    pub shape: Option<Vec<[i32; 2]>>,
    pub action: Option<String>,
    pub right_action: Option<String>,
    pub double_action: Option<String>,
    pub hint: Option<String>,
    pub status_message: Option<String>,
    pub tooltip: Option<TooltipRef>,
    pub sound: Option<String>,
    pub drag: Option<DragKind>,
    pub drop: Vec<DropRule>,
    pub list_entry: Option<usize>,
    pub part: Option<String>,
}

/// The result of a hit test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HitResult {
    pub element: String,
    pub action: Option<String>,
    pub right_action: Option<String>,
    pub double_action: Option<String>,
    pub hint: Option<String>,
    pub status_message: Option<String>,
    pub tooltip: Option<TooltipRef>,
    pub sound: Option<String>,
    pub drag: Option<DragKind>,
    pub drop: Vec<DropRule>,
    pub list_entry: Option<usize>,
    pub part: Option<String>,
    pub rect: Rect,
}

/// Resolves a named palette color or `#rrggbb` to RGB.
pub fn resolve_color(data: &GuiData, color: &str) -> [u8; 3] {
    let value = if let Some(hex) = color.strip_prefix('#') {
        hex
    } else if let Some(hex) = data.theme.colors.get(color) {
        hex.strip_prefix('#').unwrap_or(hex)
    } else {
        return [0, 0, 0];
    };
    if value.len() != 6 {
        return [0, 0, 0];
    }
    let parse = |range: std::ops::Range<usize>| u8::from_str_radix(&value[range], 16).unwrap_or(0);
    [parse(0..2), parse(2..4), parse(4..6)]
}

/// The thumb offset on a scrollbar track (`travel * top / (count - visible)`).
pub fn scrollbar_thumb_offset(travel: i32, count: usize, visible: usize, top_row: i32) -> i32 {
    if count <= visible || visible == 0 || travel <= 0 {
        return 0;
    }
    let max_top = (count - visible) as i32;
    let top = top_row.clamp(0, max_top);
    let ratio = f64::from(top) / f64::from(max_top);
    (f64::from(travel) * ratio) as i32
}

struct Context<'a> {
    data: &'a GuiData,
    state: &'a GuiState,
    screen: &'a Screen,
    item: Option<&'a BTreeMap<String, GuiValue>>,
    metrics: &'a dyn TextMetrics,
}

impl<'a> Context<'a> {
    fn with_item<'b>(&'b self, item: &'b BTreeMap<String, GuiValue>) -> Context<'b> {
        Context {
            data: self.data,
            state: self.state,
            screen: self.screen,
            item: Some(item),
            metrics: self.metrics,
        }
    }

    fn lookup(&self, key: &str) -> Option<GuiValue> {
        if key.starts_with("item.")
            && let Some(item) = self.item
        {
            if let Some(value) = item.get(key) {
                return Some(value.clone());
            }
            if let Some(value) = item.get(key.trim_start_matches("item.")) {
                return Some(value.clone());
            }
            if key == "item.hovered" {
                return Some(GuiValue::Flag(false));
            }
            if key == "item.selected" {
                return Some(GuiValue::Flag(false));
            }
        }
        if key == format!("{}.page", self.screen.key) {
            if let Some(GuiValue::Text(page)) = self.state.values.get(key)
                && !page.is_empty()
            {
                return Some(GuiValue::Text(page.clone()));
            }
            return self.screen.pages.first().cloned().map(GuiValue::Text);
        }
        if key == format!("{}.scroll", self.screen.key) {
            return Some(
                self.state
                    .values
                    .get(key)
                    .cloned()
                    .unwrap_or(GuiValue::Number(0)),
            );
        }
        if let Some(value) = self.state.values.get(key) {
            return Some(value.clone());
        }
        // Figure and record values keep their fields in a map under the value key.
        // Resolve `menu.character_1.occupied` (and `item.foo` inside row maps) by
        // trying each dotted prefix as a map in the state.
        let mut search_end = key.len();
        while let Some(dot) = key[..search_end].rfind('.') {
            let prefix = &key[..dot];
            let field = &key[dot + 1..];
            if let Some(GuiValue::Map(map)) = self.state.values.get(prefix) {
                if let Some(value) = map.get(key) {
                    return Some(value.clone());
                }
                if let Some(value) = map.get(field) {
                    return Some(value.clone());
                }
                if let Some(value) = map.get(&format!("item.{field}")) {
                    return Some(value.clone());
                }
            }
            search_end = dot;
        }
        self.data
            .values
            .get(key)
            .map(|def| def.sample.clone().unwrap_or_else(|| default_value(def)))
    }

    fn lookup_text(&self, key: &str) -> String {
        match self.lookup(key) {
            Some(GuiValue::Text(text)) => text,
            Some(GuiValue::Number(number)) => number.to_string(),
            Some(GuiValue::Flag(flag)) => flag.to_string(),
            _ => String::new(),
        }
    }

    fn lookup_number(&self, key: &str) -> Option<i64> {
        match self.lookup(key) {
            Some(GuiValue::Number(number)) => Some(number),
            Some(GuiValue::Text(text)) => text.trim().parse().ok(),
            Some(GuiValue::Flag(flag)) => Some(i64::from(flag)),
            _ => None,
        }
    }

    fn render(&self, template: &str) -> String {
        let lookup = |key: &str| self.lookup(key);
        render_template(template, lookup, &self.state.texts)
    }
}

fn eval_condition(condition: &Condition, ctx: &Context<'_>) -> bool {
    match condition {
        Condition::All(items) => items.iter().all(|item| eval_condition(item, ctx)),
        Condition::Any(items) => items.iter().any(|item| eval_condition(item, ctx)),
        Condition::Test(test) => eval_test(test, ctx),
    }
}

fn eval_conditions(conditions: &[Condition], ctx: &Context<'_>) -> bool {
    conditions
        .iter()
        .all(|condition| eval_condition(condition, ctx))
}

fn operand_value(operand: &Operand, ctx: &Context<'_>) -> Option<GuiValue> {
    match operand {
        Operand::Literal(OperandValue::Text(text)) => Some(GuiValue::Text(text.clone())),
        Operand::Literal(OperandValue::Number(number)) => Some(GuiValue::Number(*number)),
        Operand::Literal(OperandValue::Flag(flag)) => Some(GuiValue::Flag(*flag)),
        Operand::Value(key) => ctx.lookup(key),
    }
}

fn value_eq(left: &Option<GuiValue>, right: &Option<GuiValue>) -> bool {
    match (left, right) {
        (None, None) => true,
        (None, Some(value)) | (Some(value), None) => {
            matches!(value, GuiValue::Text(text) if text.is_empty())
        }
        (Some(left), Some(right)) => match (left, right) {
            (GuiValue::Text(a), GuiValue::Text(b)) => a == b,
            (GuiValue::Number(a), GuiValue::Number(b)) => a == b,
            (GuiValue::Flag(a), GuiValue::Flag(b)) => a == b,
            (GuiValue::Number(a), GuiValue::Text(b)) => b.trim().parse::<i64>().ok() == Some(*a),
            (GuiValue::Text(a), GuiValue::Number(b)) => a.trim().parse::<i64>().ok() == Some(*b),
            _ => false,
        },
    }
}

fn operand_number(operand: &Operand, ctx: &Context<'_>) -> Option<i64> {
    match operand_value(operand, ctx) {
        Some(GuiValue::Number(number)) => Some(number),
        Some(GuiValue::Text(text)) => text.trim().parse().ok(),
        Some(GuiValue::Flag(flag)) => Some(i64::from(flag)),
        _ => None,
    }
}

fn eval_test(test: &ConditionTest, ctx: &Context<'_>) -> bool {
    let subject_bool = match &test.subject {
        Subject::Value(_key) => None,
        Subject::Hovered(id) => Some(ctx.state.is_hovered(id)),
        Subject::Pressed(id) => Some(ctx.state.pressed.as_deref() == Some(id.as_str())),
        Subject::Focused(id) => Some(ctx.state.focused.as_deref() == Some(id.as_str())),
    };
    if let Some(truth) = subject_bool {
        return match &test.op {
            ConditionOp::Is(Operand::Literal(OperandValue::Flag(flag))) => truth == *flag,
            ConditionOp::Not(Operand::Literal(OperandValue::Flag(flag))) => truth != *flag,
            ConditionOp::Is(_) | ConditionOp::Not(_) => false,
            ConditionOp::MoreThan(_) | ConditionOp::LessThan(_) | ConditionOp::Empty(_) => truth,
        };
    }
    let key = match &test.subject {
        Subject::Value(key) => key,
        _ => return false,
    };
    let left = ctx.lookup(key);
    match &test.op {
        ConditionOp::Is(operand) => value_eq(&left, &operand_value(operand, ctx)),
        ConditionOp::Not(operand) => !value_eq(&left, &operand_value(operand, ctx)),
        ConditionOp::MoreThan(operand) => {
            let l = match &left {
                Some(GuiValue::Number(number)) => Some(*number),
                Some(GuiValue::Text(text)) => text.trim().parse().ok(),
                _ => None,
            };
            matches!((l, operand_number(operand, ctx)), (Some(a), Some(b)) if a > b)
        }
        ConditionOp::LessThan(operand) => {
            let l = match &left {
                Some(GuiValue::Number(number)) => Some(*number),
                Some(GuiValue::Text(text)) => text.trim().parse().ok(),
                _ => None,
            };
            matches!((l, operand_number(operand, ctx)), (Some(a), Some(b)) if a < b)
        }
        ConditionOp::Empty(empty) => {
            let is_empty = match &left {
                None => true,
                Some(GuiValue::Text(text)) => text.is_empty(),
                Some(GuiValue::List(items)) => items.is_empty(),
                Some(GuiValue::Map(map)) => map.is_empty(),
                Some(GuiValue::Number(_)) | Some(GuiValue::Flag(_)) => false,
            };
            is_empty == *empty
        }
    }
}

fn numeric_ref_value(value: &NumericRef, ctx: &Context<'_>) -> Option<i64> {
    match value {
        NumericRef::Fixed(number) => Some(*number),
        NumericRef::Value(key) => ctx.lookup_number(key),
    }
}

fn resolve_element(element: &Element, ctx: &Context<'_>) -> Option<Element> {
    if !eval_conditions(&element.when, ctx) {
        return None;
    }
    let mut resolved = element.clone();
    for case in &element.cases {
        if eval_conditions(&case.when, ctx) {
            resolved.apply_case(&case.fields);
            break;
        }
    }
    if resolved.hidden {
        return None;
    }
    if let Some(key) = &resolved.sprite_value {
        let value = ctx.lookup_text(key);
        resolved.sprite = if value.is_empty() { None } else { Some(value) };
    }
    if let Some(key) = &resolved.color_value {
        let value = ctx.lookup_text(key);
        resolved.color = if value.is_empty() { None } else { Some(value) };
    }
    if let Some(key) = &resolved.style_value {
        let value = ctx.lookup_text(key);
        resolved.style = if value.is_empty() { None } else { Some(value) };
    }
    if let Some(key) = &resolved.alpha_value
        && let Some(value) = ctx.lookup_number(key)
    {
        resolved.alpha = Some(value.clamp(0, 255) as u8);
    }
    if let Some(width) = &resolved.width
        && let Some(value) = numeric_ref_value(width, ctx)
    {
        resolved.rect[2] = value as i32;
    }
    if let Some(height) = &resolved.height
        && let Some(value) = numeric_ref_value(height, ctx)
    {
        resolved.rect[3] = value as i32;
    }
    Some(resolved)
}

fn shift_offset(element: &Element, ctx: &Context<'_>) -> (i32, i32) {
    let mut x = 0i64;
    let mut y = 0i64;
    for rule in &element.shift {
        let value = ctx.lookup_number(&rule.value).unwrap_or(rule.from);
        x += (value - rule.from).saturating_mul(rule.x);
        y += (value - rule.from).saturating_mul(rule.y);
    }
    (x as i32, y as i32)
}

fn style_for_label(data: &GuiData, element: &Element) -> (String, i32, [u8; 3], bool, bool) {
    let style = element
        .style
        .as_ref()
        .and_then(|name| data.theme.styles.get(name));
    let face = style
        .map(|style| style.face.clone())
        .unwrap_or_else(|| "MS Sans Serif".to_owned());
    let size = element
        .size
        .or_else(|| style.map(|style| style.size))
        .unwrap_or(8);
    let color_name = element
        .color
        .as_deref()
        .or_else(|| style.map(|style| style.color.as_str()))
        .unwrap_or("#000000");
    let color = resolve_color(data, color_name);
    let underline = element
        .underline
        .or_else(|| style.map(|style| style.underline))
        .unwrap_or(false);
    let bold = element
        .bold
        .or_else(|| style.map(|style| style.bold))
        .unwrap_or(false);
    (face, size, color, underline, bold)
}

fn choose_sprite(
    data: &GuiData,
    sprite_key: &str,
    state_name: Option<&str>,
) -> Option<(SpriteDef, Rect)> {
    let sprite = data.sprites.get(sprite_key)?.clone();
    let rect = state_name
        .and_then(|name| sprite.states.get(name).copied())
        .unwrap_or(sprite.rect);
    Some((sprite, rect))
}

#[allow(clippy::too_many_arguments)]
fn wrap_paragraph(
    paragraph: &str,
    wrap_width: i32,
    face: &str,
    size: i32,
    bold: bool,
    metrics: &dyn TextMetrics,
    lines: &mut Vec<String>,
) {
    if paragraph.is_empty() {
        lines.push(String::new());
        return;
    }
    if metrics.measure(paragraph, face, size, bold).0 <= wrap_width {
        lines.push(paragraph.to_owned());
        return;
    }
    let chars: Vec<char> = paragraph.chars().collect();
    let mut start = 0usize;
    while start < chars.len() {
        let mut end = start;
        let mut width = 0i32;
        while end < chars.len() {
            let mut one = String::new();
            one.push(chars[end]);
            width += metrics.measure(&one, face, size, bold).0;
            end += 1;
            if width >= wrap_width {
                break;
            }
        }
        if end >= chars.len() {
            lines.push(chars[start..end].iter().collect());
            break;
        }
        let mut split = end;
        for index in (start..end).rev() {
            if chars[index] == ' ' {
                split = index + 1; // the client keeps the trailing space
                break;
            }
        }
        lines.push(chars[start..split].iter().collect());
        start = split;
        while start < chars.len() && chars[start] == ' ' {
            start += 1;
        }
        if start >= chars.len() {
            break;
        }
    }
}

fn template_is_content(template: &str) -> bool {
    parse_template(template)
        .map(|parts| {
            parts
                .iter()
                .any(|part| matches!(part, TemplatePart::Value { .. }))
        })
        .unwrap_or(false)
}

#[allow(clippy::too_many_arguments)]
fn draw_text_lines(
    element: &Element,
    resolved: &Element,
    ctx: &Context<'_>,
    output: &mut Vec<DrawItem>,
    x: i32,
    y: i32,
    text_template: &str,
    list_entry: Option<usize>,
) {
    let (face, size, color, underline, bold) = style_for_label(ctx.data, resolved);
    let mut text = ctx.render(text_template);
    // A list line starting with `*` is a link; the client hides the marker.
    if ctx
        .item
        .and_then(|item| item.get("item.link"))
        .and_then(GuiValue::as_flag)
        .unwrap_or(false)
        && text.starts_with('*')
    {
        text.remove(0);
    }
    if text.is_empty() {
        // Empty labels are skipped (the client records an empty text call, but draws nothing).
        return;
    }
    let align = resolved.align.unwrap_or(Align::Left);
    let line_height = resolved.line_height.unwrap_or(16);
    let max_lines = resolved.max_lines.unwrap_or(i32::MAX).max(0) as usize;
    let mut lines: Vec<String> = Vec::new();
    if let Some(wrap_width) = resolved.wrap {
        if wrap_width > 0 {
            for paragraph in text.split('\n') {
                wrap_paragraph(
                    paragraph,
                    wrap_width,
                    &face,
                    size,
                    bold,
                    ctx.metrics,
                    &mut lines,
                );
            }
        } else {
            lines = text.split('\n').map(str::to_owned).collect();
        }
    } else {
        lines = text.split('\n').map(str::to_owned).collect();
    }
    lines.truncate(max_lines);
    for (index, line) in lines.into_iter().enumerate() {
        if line.is_empty() && resolved.wrap.is_none() && index > 0 {
            continue;
        }
        output.push(DrawItem {
            element: element.id.clone(),
            list_entry,
            clip: None,
            kind: DrawKind::Text(DrawText {
                text: line,
                face: face.clone(),
                size,
                color,
                alpha: resolved.alpha.unwrap_or(255),
                underline,
                bold,
                content: template_is_content(text_template),
                x,
                y: y + index as i32 * line_height,
                width: resolved.rect[2],
                height: resolved.rect[3],
                align,
            }),
        });
    }
    let _ = element;
}

fn password_strength(text: &str) -> i32 {
    // Port of Sys_edits.cpp GetPasswordStrength (including its lowercase test
    // without an upper bound and the symbol list with `*` listed twice).
    let chars: Vec<char> = text.chars().collect();
    let length = chars.len() as i32;
    let mut strength = if length > 6 { length - 6 } else { 0 };
    let mut kinds = 0;
    let has_upper = chars.iter().any(|ch| ch.is_ascii_uppercase());
    if has_upper {
        strength += 1;
    }
    // The original tests `password[j] >= 'a'` without `<= 'z'`.
    let has_lower = chars.iter().any(|ch| *ch >= 'a');
    if has_lower {
        strength += 1;
    }
    let digit_count = chars.iter().filter(|ch| ch.is_ascii_digit()).count();
    if digit_count >= 1 {
        strength += 1;
        kinds += 1;
    }
    if has_upper {
        kinds += 1;
    }
    if has_lower {
        kinds += 1;
    }
    let symbol_count = chars
        .iter()
        .filter(|ch| matches!(ch, '!' | '_' | '+' | '-' | '*' | '^' | '@' | '&'))
        .count();
    if symbol_count >= 1 {
        strength += 1;
        kinds += 1;
    }
    if kinds <= 1 && strength > 5 {
        strength = 5;
    }
    if kinds <= 2 {
        let cap = if length >= 16 { 7 } else { 6 };
        if cap < strength {
            strength = cap;
        }
    }
    if kinds >= 4 {
        strength += 1;
    }
    strength.min(10)
}

#[allow(clippy::too_many_arguments)]
fn draw_edit(
    element: &Element,
    resolved: &Element,
    ctx: &Context<'_>,
    output: &mut Vec<DrawItem>,
    x: i32,
    y: i32,
    list_entry: Option<usize>,
) {
    let width = resolved.rect[2];
    let height = resolved.rect[3];
    let look_name = resolved.look.as_deref().unwrap_or("standard");
    let look = ctx
        .data
        .theme
        .edit_looks
        .get(look_name)
        .or_else(|| ctx.data.theme.edit_looks.get("standard"));
    const DEFAULT_TEXT_OFFSET: [i32; 2] = [5, 3];
    let text_offset = look.map_or(DEFAULT_TEXT_OFFSET, |look| look.text_offset);
    if let Some(look) = look {
        if let Some(rounded) = &look.rounded {
            let fill = resolve_color(ctx.data, &rounded.fill);
            let line = resolve_color(ctx.data, &rounded.line);
            draw_rounded_frame(
                element, resolved, ctx, output, x, y, width, height, rounded, fill, line,
                list_entry,
            );
        } else {
            if let Some(body_key) = &look.body
                && let Some(sprite) = ctx.data.sprites.get(body_key)
            {
                let box_width = width.min(sprite.rect[2] + 3) - 3;
                if box_width > 0 {
                    output.push(DrawItem {
                        element: element.id.clone(),
                        list_entry,
                        clip: None,
                        kind: DrawKind::Sprite(DrawSprite {
                            file: sprite.file,
                            graphic: sprite.graphic,
                            src: [sprite.rect[0], sprite.rect[1], box_width, sprite.rect[3]],
                            x,
                            y,
                            width: box_width,
                            height: sprite.rect[3],
                            transparent: sprite.transparent,
                            alpha: resolved.alpha.unwrap_or(255),
                            sprite_key: body_key.clone(),
                            state: None,
                            frame: 0,
                            slices: None,
                        }),
                    });
                }
            }
            if let Some(end_key) = &look.end
                && let Some(sprite) = ctx.data.sprites.get(end_key)
            {
                output.push(DrawItem {
                    element: element.id.clone(),
                    list_entry,
                    clip: None,
                    kind: DrawKind::Sprite(DrawSprite {
                        file: sprite.file,
                        graphic: sprite.graphic,
                        src: sprite.rect,
                        x: x + width - 3,
                        y,
                        width: sprite.rect[2],
                        height: sprite.rect[3],
                        transparent: sprite.transparent,
                        alpha: resolved.alpha.unwrap_or(255),
                        sprite_key: end_key.clone(),
                        state: None,
                        frame: 0,
                        slices: None,
                    }),
                });
            }
        }
    }
    let text_value = resolved
        .value
        .as_deref()
        .map(|key| ctx.lookup_text(key))
        .unwrap_or_default();
    let masked = if resolved.password {
        "*".repeat(text_value.chars().count())
    } else {
        text_value.clone()
    };
    let (face, size, color, underline, bold) = style_for_label(ctx.data, resolved);
    if resolved.strength
        && let Some(strength) = look.and_then(|look| look.strength.as_ref())
    {
        draw_edit_strength(
            element, resolved, ctx, output, x, y, width, height, strength, list_entry,
        );
    }
    output.push(DrawItem {
        element: element.id.clone(),
        list_entry,
        clip: None,
        kind: DrawKind::Text(DrawText {
            text: masked,
            face: face.clone(),
            size,
            color,
            alpha: resolved.alpha.unwrap_or(255),
            underline,
            bold,
            content: true,
            x: x + text_offset[0],
            y: y + text_offset[1],
            width: width - 8,
            height,
            align: Align::Left,
        }),
    });
    if resolved.strength
        && let Some(strength) = look.and_then(|look| look.strength.as_ref())
    {
        let level = password_strength(&text_value);
        let index = match level {
            0..=4 => 0,
            5..=6 => 1,
            7..=9 => 2,
            _ => 3,
        }
        .min(strength.words.len().saturating_sub(1));
        let word = strength
            .words
            .get(index)
            .cloned()
            .unwrap_or_else(|| "weak".to_owned());
        let word_color = strength
            .colors
            .get(index)
            .map(|color| resolve_color(ctx.data, color))
            .unwrap_or(color);
        output.push(DrawItem {
            element: element.id.clone(),
            list_entry,
            clip: None,
            kind: DrawKind::Text(DrawText {
                text: word,
                face,
                size,
                color: word_color,
                alpha: resolved.alpha.unwrap_or(255),
                underline,
                bold,
                content: false,
                x: x + width + strength.words_place[0],
                y: y + strength.words_place[1],
                width: 0,
                height: 0,
                align: Align::Center,
            }),
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rounded_frame(
    element: &Element,
    resolved: &Element,
    ctx: &Context<'_>,
    output: &mut Vec<DrawItem>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    rounded: &EditRounded,
    fill: [u8; 3],
    line: [u8; 3],
    list_entry: Option<usize>,
) {
    if width <= 0 || height <= 0 {
        return;
    }
    let alpha = resolved.alpha.unwrap_or(255);
    // GDI RoundRect shape: eo-verity platform/src/gfx/Shapes.cpp:14-91.
    let mut push_fill = |rect: Rect, color: [u8; 3]| {
        if rect[2] > 0 && rect[3] > 0 {
            output.push(DrawItem {
                element: element.id.clone(),
                list_entry,
                clip: None,
                kind: DrawKind::Fill(DrawFill { rect, color, alpha }),
            });
        }
    };
    let inset = |row: i32| round_rect_inset(row, rounded.radius[0], rounded.radius[1]);
    for row in 0..height {
        let current = inset(row.min(height - 1 - row));
        let row_width = width - 2 * current;
        if row_width <= 0 {
            continue;
        }
        push_fill([x + current, y + row, row_width, 1], fill);
        if row == 0 || row == height - 1 {
            push_fill([x + current, y + row, row_width, 1], line);
            continue;
        }
        let nearer = inset(if row < height - 1 - row {
            row - 1
        } else {
            row + 1
        });
        // The pen runs from the row's inset through nearer - 1 on both sides (Shapes.cpp:84-88).
        let pen_width = (nearer - 1 - current).max(0) + 1;
        push_fill([x + current, y + row, pen_width, 1], line);
        push_fill(
            [x + width - current - pen_width, y + row, pen_width, 1],
            line,
        );
    }
    if let Some(inner) = &rounded.inner_line {
        let color = resolve_color(ctx.data, inner);
        // LineTo from (x+1, y+1) to (x+width-1, y+1) and (x+1, y+height+1), endpoint excluded.
        push_fill([x + 1, y + 1, width - 2, 1], color);
        push_fill([x + 1, y + 1, 1, height], color);
    }
}

fn round_rect_inset(row: i32, corner_width: i32, corner_height: i32) -> i32 {
    const INSETS: [[i32; 9]; 22] = [
        [0, -1, 0, 0, 0, 0, 0, 0, 0],
        [0, -1, 0, 0, 0, 0, 0, 0, 0],
        [1, 0, -1, 0, 0, 0, 0, 0, 0],
        [1, 0, -1, 0, 0, 0, 0, 0, 0],
        [1, 0, -1, 0, 0, 0, 0, 0, 0],
        [2, 1, 0, -1, 0, 0, 0, 0, 0],
        [2, 1, 0, -1, 0, 0, 0, 0, 0],
        [3, 1, 1, 0, -1, 0, 0, 0, 0],
        [3, 1, 1, 0, -1, 0, 0, 0, 0],
        [4, 2, 1, 1, 0, -1, 0, 0, 0],
        [4, 2, 1, 1, 0, -1, 0, 0, 0],
        [5, 2, 1, 1, 1, 0, -1, 0, 0],
        [4, 3, 2, 1, 1, 0, -1, 0, 0],
        [4, 3, 2, 1, 0, -1, 0, 0, 0],
        [5, 3, 2, 1, 1, 0, -1, 0, 0],
        [5, 4, 2, 2, 1, 0, -1, 0, 0],
        [6, 4, 3, 2, 1, 1, 0, -1, 0],
        [6, 4, 3, 2, 1, 1, 0, -1, 0],
        [7, 5, 3, 2, 2, 1, 1, 0, -1],
        [7, 5, 4, 3, 2, 1, 1, 0, -1],
        [8, 5, 4, 3, 2, 1, 1, 1, 0],
        [8, 6, 4, 3, 2, 2, 1, 1, 0],
    ];
    if corner_width == corner_height && (0..22).contains(&corner_width) {
        let insets = INSETS[corner_width as usize];
        if !(0..9).contains(&row) || insets[row as usize] < 0 {
            return 0;
        }
        return insets[row as usize];
    }
    let radius_x = f64::from(corner_width) / 2.0;
    let radius_y = f64::from(corner_height) / 2.0;
    let near_edge = f64::from(row) + 0.5;
    if near_edge >= radius_y || radius_y <= 0.0 {
        return 0;
    }
    let t = (radius_y - near_edge) / radius_y;
    (radius_x * (1.0 - (1.0 - t * t).max(0.0).sqrt()) + 0.5) as i32
}

#[allow(clippy::too_many_arguments)]
fn draw_edit_strength(
    element: &Element,
    resolved: &Element,
    ctx: &Context<'_>,
    output: &mut Vec<DrawItem>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    strength: &EditStrength,
    list_entry: Option<usize>,
) {
    let alpha = resolved.alpha.unwrap_or(255);
    let draw_part = |out: &mut Vec<DrawItem>,
                     key: &str,
                     part_x: i32,
                     part_y: i32,
                     src: Rect,
                     dest_width: i32,
                     dest_height: i32,
                     level: u8| {
        let Some(sprite) = ctx.data.sprites.get(key) else {
            return;
        };
        out.push(DrawItem {
            element: element.id.clone(),
            list_entry,
            clip: None,
            kind: DrawKind::Sprite(DrawSprite {
                file: sprite.file,
                graphic: sprite.graphic,
                src,
                x: part_x,
                y: part_y,
                width: dest_width,
                height: dest_height,
                transparent: sprite.transparent,
                alpha: level,
                sprite_key: key.to_owned(),
                state: None,
                frame: 0,
                slices: None,
            }),
        });
    };
    if let Some(sprite) = ctx.data.sprites.get(&strength.sprite) {
        draw_part(
            output,
            &strength.sprite,
            x + width + strength.place[0],
            y + strength.place[1],
            sprite.rect,
            sprite.rect[2],
            sprite.rect[3],
            strength.alpha,
        );
    }
    if let Some(sprite) = ctx.data.sprites.get(&strength.back) {
        draw_part(
            output,
            &strength.back,
            x + width + strength.back_place[0],
            y + height + strength.back_place[1],
            sprite.rect,
            sprite.rect[2],
            sprite.rect[3],
            alpha,
        );
    }
    let text_value = resolved
        .value
        .as_deref()
        .map(|key| ctx.lookup_text(key))
        .unwrap_or_default();
    let level = password_strength(&text_value);
    if let Some(sprite) = ctx.data.sprites.get(&strength.fill) {
        let row = (level / 2).clamp(0, 5);
        let fill_width = strength.fill_step * level;
        draw_part(
            output,
            &strength.fill,
            x + width + strength.fill_place[0],
            y + height + strength.fill_place[1],
            [sprite.rect[0], sprite.rect[1] + 2 * row, fill_width, 1],
            fill_width,
            1,
            alpha,
        );
    }
}

fn draw_credits_special(
    element: &Element,
    resolved: &Element,
    ctx: &Context<'_>,
    output: &mut Vec<DrawItem>,
    list_entry: Option<usize>,
) {
    let settings = resolved.settings.clone().unwrap_or_default();
    let source = match settings.get("source") {
        Some(SettingValue::Text(text)) => text.clone(),
        _ => return,
    };
    let rows = match ctx.lookup(&source) {
        Some(GuiValue::List(rows)) => rows,
        _ => return,
    };
    let styles = match settings.get("styles") {
        Some(SettingValue::Table(table)) => table.clone(),
        _ => BTreeMap::new(),
    };
    let name_indent = match settings.get("name_indent") {
        Some(SettingValue::Number(number)) => *number as i32,
        _ => 0,
    };
    let base_x = resolved.rect[0];
    for row in rows {
        let map = match row {
            GuiValue::Map(map) => map,
            _ => continue,
        };
        let text = map
            .get("item.text")
            .or_else(|| map.get("text"))
            .and_then(GuiValue::as_text)
            .unwrap_or("");
        let style_key = map
            .get("item.style")
            .or_else(|| map.get("style"))
            .and_then(GuiValue::as_text)
            .unwrap_or("n");
        let y = map
            .get("item.y")
            .or_else(|| map.get("y"))
            .and_then(GuiValue::as_number)
            .unwrap_or(0) as i32;
        let style_name = match styles.get(style_key) {
            Some(SettingValue::Text(name)) => name.clone(),
            _ => "dialog".to_owned(),
        };
        let Some(style) = ctx.data.theme.styles.get(&style_name) else {
            continue;
        };
        let indent = if matches!(style_key, "n" | "s") {
            name_indent
        } else {
            0
        };
        output.push(DrawItem {
            element: element.id.clone(),
            list_entry,
            clip: None,
            kind: DrawKind::Text(DrawText {
                text: text.to_owned(),
                face: style.face.clone(),
                size: style.size,
                color: resolve_color(ctx.data, &style.color),
                alpha: resolved.alpha.unwrap_or(255),
                underline: style.underline,
                bold: style.bold,
                content: true,
                x: base_x + indent,
                y,
                width: 0,
                height: 0,
                align: Align::Left,
            }),
        });
        if style_key == "t"
            && let Some(SettingValue::Table(underline)) = settings.get("title_underline")
        {
            let number = |key: &str| match underline.get(key) {
                Some(SettingValue::Number(value)) => *value as i32,
                Some(SettingValue::Text(value)) => value.trim().parse().unwrap_or(0),
                _ => 0,
            };
            let color = match underline.get("color") {
                Some(SettingValue::Text(value)) => resolve_color(ctx.data, value),
                _ => [0, 0, 0],
            };
            output.push(DrawItem {
                element: element.id.clone(),
                list_entry,
                clip: None,
                kind: DrawKind::Fill(DrawFill {
                    rect: [
                        number("x"),
                        y + number("dy"),
                        number("width"),
                        number("height"),
                    ],
                    color,
                    alpha: resolved.alpha.unwrap_or(255),
                }),
            });
        }
    }
}

fn draw_special(
    element: &Element,
    resolved: &Element,
    ctx: &Context<'_>,
    output: &mut Vec<DrawItem>,
    x: i32,
    y: i32,
    list_entry: Option<usize>,
) {
    let name = resolved.special.clone().unwrap_or_default();
    if name == "credits-scroll" {
        let mut item_resolved = resolved.clone();
        item_resolved.rect[0] = x;
        item_resolved.rect[1] = y;
        draw_credits_special(element, &item_resolved, ctx, output, list_entry);
        return;
    }
    let mut settings = resolved.settings.clone().unwrap_or_default();
    if name == "hair-styles" {
        for key in [
            "style",
            "gender",
            "skin",
            "hair_color",
            "hair_page",
            "style_count",
        ] {
            if let Some(SettingValue::Text(value)) = settings.get(key).cloned()
                && let Some(number) = ctx.lookup_number(&value)
            {
                settings.insert(key.to_owned(), SettingValue::Number(number));
            }
        }
        let fill = |key: &str, source: &str, settings: &mut SettingMap| {
            if !settings.contains_key(key) {
                settings.insert(
                    key.to_owned(),
                    SettingValue::Number(ctx.lookup_number(source).unwrap_or(0)),
                );
            }
        };
        match ctx.screen.key.as_str() {
            "create-character" => {
                fill("gender", "menu.preview.gender", &mut settings);
                fill("skin", "menu.preview.skin", &mut settings);
                fill("hair_color", "menu.preview.hair_color", &mut settings);
                fill("hair_page", "menu.preview.hair_page", &mut settings);
                fill(
                    "style_count",
                    "menu.preview.hair_style_count",
                    &mut settings,
                );
            }
            "barber" => {
                fill("gender", "barber.preview.gender", &mut settings);
                fill("skin", "barber.preview.skin", &mut settings);
                fill("hair_color", "barber.hair_color", &mut settings);
            }
            _ => {}
        }
    }
    if name == "document-picture" {
        for key in [
            "graphic",
            "library",
            "scroll_x",
            "scroll_y",
            "image_width",
            "image_height",
            "scrolls_x",
            "scrolls_y",
            "view_left",
            "view_top",
            "view_width",
            "view_height",
            "arrow_blink_down",
            "arrow_blink_left",
            "arrow_blink_right",
            "arrow_blink_up",
            "arrow_dimmed_offset",
            "arrow_fade_mod",
            "arrow_lit_ticks",
            "arrow_open_ticks",
        ] {
            if let Some(SettingValue::Text(value)) = settings.get(key).cloned()
                && let Some(number) = ctx.lookup_number(&value)
            {
                settings.insert(key.to_owned(), SettingValue::Number(number));
            }
        }
    }
    if name == "captcha-picture" {
        for key in [
            "frame",
            "hidden_letter",
            "second_hidden_letter",
            "noise_row",
            "noise_offset",
            "decoy_letter",
            "decoy_slot",
            "decoy_y",
        ] {
            if let Some(SettingValue::Text(value)) = settings.get(key).cloned()
                && let Some(number) = ctx.lookup_number(&value)
            {
                settings.insert(key.to_owned(), SettingValue::Number(number));
            }
        }
        for key in ["answer", "decoy_letter"] {
            if let Some(SettingValue::Text(value)) = settings.get(key).cloned() {
                settings.insert(key.to_owned(), SettingValue::Text(ctx.lookup_text(&value)));
            }
        }
        if let Some(SettingValue::Text(value)) = settings.get("letter_offsets").cloned() {
            let offsets = match ctx.lookup(&value) {
                Some(GuiValue::List(items)) => items
                    .iter()
                    .map(|item| {
                        let number = match item {
                            GuiValue::Map(map) => map
                                .get("item.offset")
                                .or_else(|| map.get("offset"))
                                .and_then(GuiValue::as_number)
                                .unwrap_or(0),
                            other => other.as_number().unwrap_or(0),
                        };
                        SettingValue::Number(number)
                    })
                    .collect(),
                _ => Vec::new(),
            };
            settings.insert("letter_offsets".to_owned(), SettingValue::List(offsets));
        }
    }
    output.push(DrawItem {
        element: element.id.clone(),
        list_entry,
        clip: None,
        kind: DrawKind::Special(DrawSpecial {
            name,
            rect: [x, y, resolved.rect[2], resolved.rect[3]],
            settings,
        }),
    });
}

fn status_message_text(ctx: &Context<'_>, hint: &str) -> String {
    if let Some(message) = ctx.data.messages.messages.get(hint) {
        if !message.when.is_empty() && !eval_conditions(&message.when, ctx) {
            return String::new();
        }
        let text = ctx.render(&message.text);
        if let Some(category) = &message.category
            && let Some(def) = ctx.data.messages.categories.get(category)
        {
            return format!("[ {} ] {text}", ctx.render(&def.label));
        }
        return text;
    }
    ctx.render(hint)
}

#[allow(clippy::too_many_arguments)]
fn push_hit_area(
    hits: &mut Vec<HitArea>,
    element: &Element,
    resolved: &Element,
    ctx: &Context<'_>,
    rect: Rect,
    shape: Option<Vec<[i32; 2]>>,
    list_entry: Option<usize>,
    part: Option<String>,
) {
    let clickable = matches!(
        resolved.kind,
        ElementKind::Area
            | ElementKind::Button
            | ElementKind::List
            | ElementKind::Edit
            | ElementKind::Toggle
            | ElementKind::Scrollbar
            | ElementKind::Slider
    ) || resolved.action.is_some()
        || resolved.right_action.is_some()
        || resolved.double_action.is_some()
        || !resolved.drop.is_empty()
        || resolved.drag.is_some()
        || resolved.hint.is_some()
        || resolved.tooltip.is_some()
        || resolved.hit.is_some()
        || resolved.hover_hit.is_some()
        || resolved.hit_shape.is_some();
    if !clickable {
        return;
    }
    let status_message = resolved
        .hint
        .as_ref()
        .map(|hint| status_message_text(ctx, hint));
    hits.push(HitArea {
        element: resolved.id.clone(),
        rect,
        shape,
        action: resolved.action.clone(),
        right_action: resolved.right_action.clone(),
        double_action: resolved.double_action.clone(),
        hint: resolved.hint.clone(),
        status_message,
        tooltip: resolved.tooltip.clone(),
        sound: resolved.sound.clone(),
        drag: resolved.drag,
        drop: resolved.drop.clone(),
        list_entry,
        part,
    });
    let _ = element;
    let _ = ctx;
}

fn hit_rect(resolved: &Element, x: i32, y: i32, parent_origin: (i32, i32)) -> Rect {
    if let Some(hit) = resolved.hit {
        [
            parent_origin.0 + hit[0],
            parent_origin.1 + hit[1],
            hit[2],
            hit[3],
        ]
    } else {
        [x, y, resolved.rect[2], resolved.rect[3]]
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_normal_element(
    element: &Element,
    resolved: &Element,
    ctx: &Context<'_>,
    output: &mut Vec<DrawItem>,
    hits: &mut Vec<HitArea>,
    x: i32,
    y: i32,
    parent_origin: (i32, i32),
    list_entry: Option<usize>,
) {
    // Absolute click area uses the same parent origin as the element itself.
    let parent_x = parent_origin.0;
    let parent_y = parent_origin.1;
    let _ = parent_x;
    let _ = parent_y;
    match resolved.kind {
        ElementKind::Fill => {
            let color = resolved
                .color
                .as_deref()
                .map(|color| resolve_color(ctx.data, color))
                .unwrap_or([0, 0, 0]);
            output.push(DrawItem {
                element: element.id.clone(),
                list_entry,
                clip: None,
                kind: DrawKind::Fill(DrawFill {
                    rect: [x, y, resolved.rect[2], resolved.rect[3]],
                    color,
                    alpha: resolved.alpha.unwrap_or(255),
                }),
            });
        }
        ElementKind::Image | ElementKind::Button | ElementKind::Toggle => {
            let sprite_key = resolved.sprite.clone().unwrap_or_default();
            let mut state_name = match &resolved.state {
                Some(StateRef::Name(name)) => Some(name.clone()),
                Some(StateRef::Value(key)) => Some(ctx.lookup_text(key)),
                None => None,
            };
            if resolved.kind == ElementKind::Toggle {
                let on = match resolved.value.as_deref().and_then(|key| ctx.lookup(key)) {
                    Some(GuiValue::Flag(flag)) => flag,
                    Some(GuiValue::Text(text)) => text == "on" || text == "true",
                    Some(GuiValue::Number(number)) => number != 0,
                    _ => false,
                };
                state_name = Some(if on { "on" } else { "off" }.to_owned());
            }
            if state_name.is_none() {
                if ctx.state.is_hovered_exact(&resolved.id) {
                    if ctx
                        .data
                        .sprites
                        .get(&sprite_key)
                        .is_some_and(|sprite| sprite.states.contains_key("hover"))
                    {
                        state_name = Some("hover".to_owned());
                    }
                } else if ctx.state.pressed.as_deref() == Some(resolved.id.as_str())
                    && ctx
                        .data
                        .sprites
                        .get(&sprite_key)
                        .is_some_and(|sprite| sprite.states.contains_key("pressed"))
                {
                    state_name = Some("pressed".to_owned());
                }
            }
            if let Some((sprite, rect)) =
                choose_sprite(ctx.data, &sprite_key, state_name.as_deref())
            {
                let mut frame = 0i32;
                let mut src = rect;
                let mut drawable = true;
                if let Some(frames) = &sprite.frames
                    && let Some(frame_ref) = &resolved.frame
                {
                    let requested = match frame_ref {
                        NumericRef::Fixed(number) => *number as i32,
                        NumericRef::Value(key) => ctx.lookup_number(key).unwrap_or(0) as i32,
                    };
                    let count = frames.count.max(1) as i32;
                    if !(0..count).contains(&requested) {
                        drawable = false;
                    } else {
                        frame = requested;
                        src[0] += requested * frames.step[0];
                        src[1] += requested * frames.step[1];
                    }
                }
                if drawable {
                    let nine_part = sprite.slices.is_some();
                    let dst_w = if resolved.width.is_some() || nine_part {
                        resolved.rect[2]
                    } else {
                        rect[2]
                    };
                    let dst_h = if resolved.height.is_some() || resolved.grow || nine_part {
                        resolved.rect[3]
                    } else {
                        rect[3]
                    };
                    let alpha = resolved.alpha.unwrap_or(255);
                    let push_piece = |output: &mut Vec<DrawItem>,
                                      px: i32,
                                      py: i32,
                                      src: Rect,
                                      w: i32,
                                      h: i32| {
                        if w <= 0 || h <= 0 || src[2] <= 0 || src[3] <= 0 {
                            return;
                        }
                        output.push(DrawItem {
                            element: element.id.clone(),
                            list_entry,
                            clip: None,
                            kind: DrawKind::Sprite(DrawSprite {
                                file: sprite.file,
                                graphic: sprite.graphic,
                                src,
                                x: px,
                                y: py,
                                width: w,
                                height: h,
                                transparent: sprite.transparent,
                                alpha,
                                sprite_key: sprite_key.clone(),
                                state: state_name.clone(),
                                frame: frame as u32,
                                slices: if w != src[2] || h != src[3] {
                                    sprite.slices
                                } else {
                                    None
                                },
                            }),
                        });
                    };
                    let mut src = src;
                    if sprite.slices.is_none() {
                        if resolved.width.is_some() {
                            src[2] = src[2].min(resolved.rect[2]);
                        }
                        if resolved.height.is_some() {
                            src[3] = src[3].min(resolved.rect[3]);
                        }
                    }
                    push_piece(output, x, y, src, dst_w, dst_h);
                }
            }
        }
        ElementKind::Label => {
            let template = resolved.text.clone().unwrap_or_default();
            draw_text_lines(element, resolved, ctx, output, x, y, &template, list_entry);
        }
        ElementKind::Edit => {
            draw_edit(element, resolved, ctx, output, x, y, list_entry);
        }
        ElementKind::Picture => {
            let key = resolved.value.clone().unwrap_or_default();
            let value = ctx.lookup(&key).unwrap_or_else(|| {
                if ctx.data.sprites.contains_key(&key) {
                    GuiValue::Text(key.clone())
                } else {
                    GuiValue::Text(String::new())
                }
            });
            let align = resolved.align.unwrap_or(Align::TopLeft);
            let state_name = match &resolved.state {
                Some(StateRef::Name(name)) => Some(name.clone()),
                Some(StateRef::Value(key)) => Some(ctx.lookup_text(key)),
                None => None,
            };
            let mut drawn = false;
            if let Some(sprite_key) = value.as_text() {
                if sprite_key.is_empty() {
                    // An empty sprite key means "nothing to show" (for example a blink off).
                    drawn = true;
                } else if let Some((sprite, rect)) =
                    choose_sprite(ctx.data, sprite_key, state_name.as_deref())
                {
                    let mut src = rect;
                    let mut frame = 0i32;
                    let mut drawable = true;
                    if let Some(frames) = &sprite.frames
                        && let Some(frame_ref) = &resolved.frame
                    {
                        let requested = numeric_ref_value(frame_ref, ctx).unwrap_or(0) as i32;
                        let count = frames.count.max(1) as i32;
                        if !(0..count).contains(&requested) {
                            drawable = false;
                        } else {
                            frame = requested;
                            src[0] += requested * frames.step[0];
                            src[1] += requested * frames.step[1];
                        }
                    }
                    if drawable {
                        let (px, py) = match align {
                            Align::Center => (
                                x + resolved.rect[2] / 2 - rect[2] / 2,
                                y + resolved.rect[3] / 2 - rect[3] / 2,
                            ),
                            _ => (x, y),
                        };
                        output.push(DrawItem {
                            element: element.id.clone(),
                            list_entry,
                            clip: None,
                            kind: DrawKind::Sprite(DrawSprite {
                                file: sprite.file,
                                graphic: sprite.graphic,
                                src,
                                x: px,
                                y: py,
                                width: rect[2],
                                height: rect[3],
                                transparent: sprite.transparent,
                                alpha: resolved.alpha.unwrap_or(255),
                                sprite_key: sprite_key.to_owned(),
                                state: state_name.clone(),
                                frame: frame as u32,
                                slices: None,
                            }),
                        });
                    }
                    drawn = true;
                }
            }
            if !drawn {
                let kind_name = resolved.picture_kind.as_deref().unwrap_or("item-icon");
                let picture = ctx
                    .data
                    .theme
                    .picture_kinds
                    .get(kind_name)
                    .cloned()
                    .unwrap_or_default();
                let frame = resolved
                    .frame
                    .as_ref()
                    .map(|frame| numeric_ref_value(frame, ctx).unwrap_or(0))
                    .unwrap_or(0);
                if picture.frames > 0 && (0..i64::from(picture.frames)).contains(&frame) {
                    output.push(DrawItem {
                        element: element.id.clone(),
                        list_entry,
                        clip: None,
                        kind: DrawKind::Graphic(DrawGraphic {
                            key,
                            value,
                            rect: [x, y, resolved.rect[2], resolved.rect[3]],
                            align,
                            alpha: resolved.alpha.unwrap_or(255),
                            picture,
                            frame: frame as u32,
                        }),
                    });
                }
            }
        }
        ElementKind::Bar => {
            let value = resolved
                .value
                .as_deref()
                .and_then(|key| ctx.lookup_number(key))
                .unwrap_or(0);
            let max = match &resolved.max {
                Some(NumericRef::Fixed(number)) => *number,
                Some(NumericRef::Value(key)) => ctx.lookup_number(key).unwrap_or(0),
                None => 100,
            };
            let length = resolved.length.unwrap_or(resolved.rect[2]);
            let mut drawn = if max > 0 {
                ((length as i64 * value) / max).clamp(0, i64::from(length)) as i32
            } else {
                0
            };
            if let Some(segments) = resolved.segments
                && segments > 0
            {
                let step = (length as f64 / segments as f64).max(1.0);
                drawn = ((drawn as f64 / step).floor() * step) as i32;
            }
            let alpha = resolved.alpha.unwrap_or(255);
            if let Some(background) = &resolved.bar_background
                && let Some((sprite, rect)) = choose_sprite(ctx.data, background, None)
            {
                output.push(DrawItem {
                    element: element.id.clone(),
                    list_entry,
                    clip: None,
                    kind: DrawKind::Sprite(DrawSprite {
                        file: sprite.file,
                        graphic: sprite.graphic,
                        src: rect,
                        x,
                        y,
                        width: resolved.rect[2],
                        height: resolved.rect[3],
                        transparent: sprite.transparent,
                        alpha,
                        sprite_key: background.clone(),
                        state: None,
                        frame: 0,
                        slices: None,
                    }),
                });
            }
            let direction = match &resolved.direction {
                Some(NumericRef::Value(text)) => {
                    if matches!(text.as_str(), "left" | "right" | "up" | "down") {
                        text.clone()
                    } else {
                        ctx.lookup_text(text)
                    }
                }
                Some(NumericRef::Fixed(_)) | None => "right".to_owned(),
            };
            let mut color = resolved
                .color
                .as_deref()
                .map(|color| resolve_color(ctx.data, color))
                .unwrap_or([0, 0, 0]);
            if !resolved.bar_colors.is_empty() {
                let percent = if max > 0 { value * 100 / max } else { 0 };
                if let Some(band) = resolved
                    .bar_colors
                    .iter()
                    .find(|band| percent < i64::from(band.below))
                {
                    color = resolve_color(ctx.data, &band.color);
                }
            }
            if let Some(sprite_key) = &resolved.sprite
                && let Some((sprite, rect)) = choose_sprite(ctx.data, sprite_key, None)
            {
                if drawn > 0 {
                    let width = drawn.min(rect[2]);
                    let height = drawn.min(rect[3]);
                    let horizontal = matches!(direction.as_str(), "left" | "right");
                    let (sx, sy, dw, dh, px, py) = match direction.as_str() {
                        "left" => (rect[0], rect[1], width, rect[3], x + length - width, y),
                        "up" => (
                            rect[0],
                            rect[1] + rect[3] - height,
                            rect[2],
                            height,
                            x,
                            y + length - height,
                        ),
                        "down" => (rect[0], rect[1], rect[2], height, x, y),
                        _ => (rect[0], rect[1], width, rect[3], x, y),
                    };
                    let _ = horizontal;
                    output.push(DrawItem {
                        element: element.id.clone(),
                        list_entry,
                        clip: None,
                        kind: DrawKind::Sprite(DrawSprite {
                            file: sprite.file,
                            graphic: sprite.graphic,
                            src: [sx, sy, dw, dh],
                            x: px,
                            y: py,
                            width: dw,
                            height: dh,
                            transparent: sprite.transparent,
                            alpha,
                            sprite_key: sprite_key.clone(),
                            state: None,
                            frame: 0,
                            slices: None,
                        }),
                    });
                }
            } else if drawn > 0 {
                let rect = match direction.as_str() {
                    "left" => [x + length - drawn, y, drawn, resolved.rect[3]],
                    "up" => [x, y + length - drawn, resolved.rect[2], drawn],
                    "down" => [x, y, resolved.rect[2], drawn],
                    _ => [x, y, drawn, resolved.rect[3]],
                };
                output.push(DrawItem {
                    element: element.id.clone(),
                    list_entry,
                    clip: None,
                    kind: DrawKind::Fill(DrawFill { rect, color, alpha }),
                });
            }
        }
        ElementKind::Figure => {
            let key = resolved.value.clone().unwrap_or_default();
            let value = ctx.lookup(&key).unwrap_or(GuiValue::Map(BTreeMap::new()));
            let direction = resolved
                .direction
                .as_ref()
                .map(|dir| match dir {
                    NumericRef::Fixed(number) => GuiValue::Number(*number),
                    NumericRef::Value(key) => ctx.lookup(key).unwrap_or(GuiValue::Number(0)),
                })
                .unwrap_or(GuiValue::Number(0));
            output.push(DrawItem {
                element: element.id.clone(),
                list_entry,
                clip: None,
                kind: DrawKind::Figure(DrawFigure {
                    value,
                    direction,
                    pose: resolved
                        .pose
                        .clone()
                        .unwrap_or_else(|| "standing".to_owned()),
                    rect: [x, y, resolved.rect[2], resolved.rect[3]],
                }),
            });
        }
        ElementKind::Special => {
            draw_special(element, resolved, ctx, output, x, y, list_entry);
        }
        ElementKind::Area
        | ElementKind::Group
        | ElementKind::List
        | ElementKind::Scrollbar
        | ElementKind::Slider => {}
    }
    // Click area (hit is relative to the same parent as rect).
    if let Some(shape) = &resolved.hit_shape {
        let absolute: Vec<[i32; 2]> = shape
            .iter()
            .map(|point| [parent_origin.0 + point[0], parent_origin.1 + point[1]])
            .collect();
        push_hit_area(
            hits,
            element,
            resolved,
            ctx,
            [0, 0, 0, 0],
            Some(absolute),
            list_entry,
            None,
        );
    } else {
        push_hit_area(
            hits,
            element,
            resolved,
            ctx,
            hit_rect(resolved, x, y, parent_origin),
            None,
            list_entry,
            None,
        );
    }
}

type VisibleEntries = (Vec<GuiValue>, Vec<(usize, (i32, i32))>, usize);

fn row_field_number(row: &GuiValue, key: &str) -> Option<i64> {
    let GuiValue::Map(map) = row else {
        return None;
    };
    map.get(key)
        .or_else(|| map.get(key.trim_start_matches("item.")))
        .and_then(GuiValue::as_number)
}

fn list_cell_height(list: &Element, row: &GuiValue, ctx: &Context<'_>, default: i32) -> i32 {
    match &list.cell_height {
        None => default,
        Some(NumericRef::Fixed(value)) => *value as i32,
        Some(NumericRef::Value(key)) => row_field_number(row, key)
            .or_else(|| ctx.lookup_number(key))
            .map(|value| value as i32)
            .unwrap_or(default),
    }
}

fn visible_entries(list: &Element, ctx: &Context<'_>) -> VisibleEntries {
    let rows = match list.source.as_deref().and_then(|source| ctx.lookup(source)) {
        Some(GuiValue::List(rows)) => rows,
        _ => Vec::new(),
    };
    let count = rows.len();
    let visible_rows = list.rows.unwrap_or(count as i32).max(0) as usize;
    let columns = list.columns.unwrap_or(1).max(0) as usize;
    let cell = list.cell.unwrap_or([0, 0]);
    let flow = list.flow.unwrap_or(ListFlow::Down);
    if let Some(places) = &list.places
        && let Some(positions) = places.get(&(count as u32))
    {
        let entries = rows
            .into_iter()
            .enumerate()
            .take(positions.len().max(visible_rows * columns))
            .map(|(index, _row)| {
                let pos = positions.get(index).copied().unwrap_or([0, 0]);
                (index, (pos[0], pos[1]))
            })
            .collect();
        return (Vec::new(), entries, count);
    }
    let top_row = ctx
        .lookup_number(&format!("{}.scroll", ctx.screen.key))
        .unwrap_or(0)
        .max(0) as usize;
    let visible_count = visible_rows.saturating_mul(columns.max(1));
    let start = top_row.saturating_mul(columns.max(1));
    let mut entries = Vec::new();
    if flow == ListFlow::Inventory {
        for (index, row) in rows.iter().enumerate() {
            let col_coord = row_field_number(row, "item.column");
            let row_coord = row_field_number(row, "item.row");
            let (col, abs_row) = if let (Some(col), Some(row)) = (col_coord, row_coord) {
                (col.max(0) as usize, row.max(0) as usize)
            } else {
                if index < start {
                    continue;
                }
                let slot = index - start;
                if slot >= visible_count {
                    break;
                }
                let cols = columns.max(1);
                (slot % cols, slot / cols + top_row)
            };
            if abs_row < top_row || abs_row >= top_row + visible_rows {
                continue;
            }
            let row_in_view = abs_row - top_row;
            entries.push((index, (col as i32 * cell[0], row_in_view as i32 * cell[1])));
            if entries.len() >= visible_count {
                break;
            }
        }
        return (rows, entries, count);
    }
    if flow == ListFlow::Down && list.cell_height.is_some() {
        let cols = columns.max(1);
        let mut column_y = vec![0i32; cols.max(1)];
        for slot in 0..visible_count {
            let index = start + slot;
            if index >= count {
                break;
            }
            let col = slot.checked_div(visible_rows).unwrap_or(slot % cols);
            if col >= column_y.len() {
                column_y.resize(col + 1, 0);
            }
            let height = list_cell_height(list, &rows[index], ctx, cell[1]);
            entries.push((index, (col as i32 * cell[0], column_y[col])));
            column_y[col] += height;
        }
        return (rows, entries, count);
    }
    for slot in 0..visible_count {
        let index = start + slot;
        if index >= count {
            break;
        }
        let (col, row) = match flow {
            ListFlow::Down if visible_rows > 0 => (slot / visible_rows, slot % visible_rows),
            ListFlow::Down | ListFlow::Right | ListFlow::Inventory => {
                let cols = columns.max(1);
                (slot % cols, slot / cols)
            }
        };
        let x = col as i32 * cell[0];
        let y = row as i32 * cell[1];
        entries.push((index, (x, y)));
    }
    (rows, entries, count)
}

fn row_map(row: &GuiValue, index: usize, hovered: bool) -> BTreeMap<String, GuiValue> {
    let mut map = match row {
        GuiValue::Map(map) => map.clone(),
        _ => BTreeMap::new(),
    };
    map.insert("item.index".to_owned(), GuiValue::Number(index as i64));
    map.insert("item.hovered".to_owned(), GuiValue::Flag(hovered));
    map.entry("item.selected".to_owned())
        .or_insert(GuiValue::Flag(false));
    map
}

fn list_entries(
    _list: &Element,
    resolved: &Element,
    ctx: &Context<'_>,
) -> Vec<(usize, (i32, i32), GuiValue)> {
    let (all_rows, entries, _count) = visible_entries(resolved, ctx);
    let mut out = Vec::new();
    for (index, place) in entries {
        let row = if let Some(row) = all_rows.get(index) {
            row.clone()
        } else {
            match resolved
                .source
                .as_deref()
                .and_then(|source| ctx.lookup(source))
            {
                Some(GuiValue::List(rows)) => rows
                    .get(index)
                    .cloned()
                    .unwrap_or(GuiValue::Map(BTreeMap::new())),
                _ => GuiValue::Map(BTreeMap::new()),
            }
        };
        out.push((index, place, row));
    }
    out
}

fn scrollbar_draw(
    element: &Element,
    resolved: &Element,
    ctx: &Context<'_>,
    output: &mut Vec<DrawItem>,
    hits: &mut Vec<HitArea>,
    parent_origin: (i32, i32),
    list_entry: Option<usize>,
) {
    let target = resolved.target.as_deref().unwrap_or("");
    let (list_rows, visible_rows) = ctx
        .screen
        .elements
        .iter()
        .find(|candidate| candidate.id == target)
        .map(|list| {
            let rows = match list.source.as_deref().and_then(|source| ctx.lookup(source)) {
                Some(GuiValue::List(rows)) => rows.len(),
                _ => 0,
            };
            let visible = list.rows.unwrap_or(rows as i32).max(0) as usize;
            (rows, visible)
        })
        .unwrap_or((0, 0));
    let top_row = ctx
        .lookup_number(&format!("{}.scroll", ctx.screen.key))
        .unwrap_or(0) as i32;
    let travel = resolved.travel.unwrap_or(0);
    let thumb_offset = resolved
        .position
        .as_ref()
        .and_then(|position| numeric_ref_value(position, ctx))
        .map(|value| value as i32)
        .or_else(|| {
            resolved
                .offset
                .as_deref()
                .and_then(|key| ctx.lookup_number(key))
                .map(|value| value as i32)
        })
        .unwrap_or_else(|| scrollbar_thumb_offset(travel, list_rows, visible_rows, top_row));
    let mut draw_part = |part_name: &str, part: &ScrollPart, offset_y: i32, active: bool| {
        let sprite_key = &part.sprite;
        let part_hovered = ctx
            .state
            .is_hovered_exact(&format!("{}#{part_name}", resolved.id))
            || ctx
                .state
                .is_hovered_exact(&format!("{}:{part_name}", resolved.id))
            || (active && ctx.state.is_hovered_exact(&resolved.id));
        let state_name = if part_hovered {
            ctx.data
                .sprites
                .get(sprite_key)
                .filter(|sprite| sprite.states.contains_key("hover"))
                .map(|_| "hover")
        } else {
            None
        };
        if let Some((sprite, rect)) = choose_sprite(ctx.data, sprite_key, state_name) {
            output.push(DrawItem {
                element: element.id.clone(),
                list_entry,
                clip: None,
                kind: DrawKind::Sprite(DrawSprite {
                    file: sprite.file,
                    graphic: sprite.graphic,
                    src: rect,
                    x: parent_origin.0 + part.rect[0],
                    y: parent_origin.1 + part.rect[1] + offset_y,
                    width: rect[2],
                    height: rect[3],
                    transparent: sprite.transparent,
                    alpha: resolved.alpha.unwrap_or(255),
                    sprite_key: sprite_key.clone(),
                    state: state_name.map(str::to_owned),
                    frame: 0,
                    slices: None,
                }),
            });
        }
        let hit = part.hit.unwrap_or(part.rect);
        let hit_x = parent_origin.0 + hit[0];
        let hit_y = parent_origin.1 + hit[1] + offset_y;
        hits.push(HitArea {
            element: resolved.id.clone(),
            rect: [hit_x, hit_y, hit[2], hit[3]],
            shape: None,
            action: part.action.clone().or_else(|| resolved.action.clone()),
            right_action: resolved.right_action.clone(),
            double_action: resolved.double_action.clone(),
            hint: resolved.hint.clone(),
            status_message: resolved
                .hint
                .as_ref()
                .map(|hint| status_message_text(ctx, hint)),
            tooltip: resolved.tooltip.clone(),
            sound: resolved.sound.clone(),
            drag: if part_name == "thumb" {
                resolved.drag
            } else {
                None
            },
            drop: Vec::new(),
            list_entry,
            part: Some(part_name.to_owned()),
        });
        let _ = element;
    };
    if let Some(up) = &resolved.up {
        draw_part("up", up, 0, false);
    }
    if let Some(down) = &resolved.down {
        draw_part("down", down, 0, false);
    }
    if let Some(thumb) = &resolved.thumb {
        draw_part("thumb", thumb, thumb_offset, false);
    }
}

fn draw_slider(
    element: &Element,
    resolved: &Element,
    ctx: &Context<'_>,
    output: &mut Vec<DrawItem>,
    hits: &mut Vec<HitArea>,
    parent_origin: (i32, i32),
    list_entry: Option<usize>,
) {
    let min = match &resolved.min {
        Some(NumericRef::Fixed(number)) => *number,
        Some(NumericRef::Value(key)) => ctx.lookup_number(key).unwrap_or(0),
        None => 0,
    };
    let max = match &resolved.max {
        Some(NumericRef::Fixed(number)) => *number,
        Some(NumericRef::Value(key)) => ctx.lookup_number(key).unwrap_or(0),
        None => 100,
    };
    let value = resolved
        .value
        .as_deref()
        .and_then(|key| ctx.lookup_number(key))
        .unwrap_or(min);
    let travel = resolved.travel.unwrap_or(0);
    let offset = if max > min {
        ((value - min) as f64 / (max - min) as f64 * f64::from(travel)) as i32
    } else {
        0
    };
    if let Some(knob) = &resolved.knob {
        let state_name = if ctx.state.is_hovered_exact(&resolved.id)
            || ctx.state.pressed.as_deref() == Some(resolved.id.as_str())
        {
            ctx.data
                .sprites
                .get(&knob.sprite)
                .filter(|sprite| {
                    sprite.states.contains_key("hover") || sprite.states.contains_key("grabbed")
                })
                .map(|sprite| {
                    if sprite.states.contains_key("grabbed")
                        && ctx.state.pressed.as_deref() == Some(resolved.id.as_str())
                    {
                        "grabbed"
                    } else {
                        "hover"
                    }
                })
        } else {
            None
        };
        if let Some((sprite, rect)) = choose_sprite(ctx.data, &knob.sprite, state_name) {
            output.push(DrawItem {
                element: element.id.clone(),
                list_entry,
                clip: None,
                kind: DrawKind::Sprite(DrawSprite {
                    file: sprite.file,
                    graphic: sprite.graphic,
                    src: rect,
                    x: parent_origin.0 + knob.rect[0] + offset,
                    y: parent_origin.1 + knob.rect[1],
                    width: rect[2],
                    height: rect[3],
                    transparent: sprite.transparent,
                    alpha: resolved.alpha.unwrap_or(255),
                    sprite_key: knob.sprite.clone(),
                    state: state_name.map(str::to_owned),
                    frame: 0,
                    slices: None,
                }),
            });
        }
        let hit = knob.hit.unwrap_or(knob.rect);
        hits.push(HitArea {
            element: resolved.id.clone(),
            rect: [
                parent_origin.0 + hit[0] + offset,
                parent_origin.1 + hit[1],
                hit[2],
                hit[3],
            ],
            shape: None,
            action: resolved.action.clone(),
            right_action: resolved.right_action.clone(),
            double_action: resolved.double_action.clone(),
            hint: resolved.hint.clone(),
            status_message: resolved
                .hint
                .as_ref()
                .map(|hint| status_message_text(ctx, hint)),
            tooltip: resolved.tooltip.clone(),
            sound: resolved.sound.clone(),
            drag: resolved.drag,
            drop: Vec::new(),
            list_entry,
            part: Some("knob".to_owned()),
        });
    }
}

pub struct Evaluation {
    pub items: Vec<DrawItem>,
    pub hits: Vec<HitArea>,
}

fn clip_intersect(a: Rect, b: Rect) -> Rect {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    [x0, y0, (x1 - x0).max(0), (y1 - y0).max(0)]
}

fn merge_clip(a: Option<Rect>, b: Option<Rect>) -> Option<Rect> {
    match (a, b) {
        (None, other) | (other, None) => other,
        (Some(a), Some(b)) => Some(clip_intersect(a, b)),
    }
}

fn first_value_position(ctx: &Context<'_>, keys: &[[String; 2]]) -> Option<[i32; 2]> {
    for [x_key, y_key] in keys {
        if let (Some(x), Some(y)) = (ctx.lookup_number(x_key), ctx.lookup_number(y_key)) {
            return Some([x as i32, y as i32]);
        }
    }
    None
}

fn follow_position(
    follow: &Follow,
    width: i32,
    height: i32,
    ctx: &Context<'_>,
    origins: &HashMap<String, (i32, i32)>,
) -> Option<[i32; 2]> {
    let base = match follow.what.as_str() {
        "pointer" => ctx
            .state
            .pointer
            .or_else(|| first_value_position(ctx, &follow.keys)),
        "tile" => ctx
            .state
            .tile
            .or_else(|| first_value_position(ctx, &follow.keys)),
        "part" | "entry" => {
            let mut found: Option<[i32; 2]> = None;
            let hovered = ctx
                .state
                .hovered
                .iter()
                .chain(ctx.state.hovers.iter())
                .chain(ctx.state.hovered.iter());
            for hover in hovered {
                let key = hover.as_str();
                if let Some(origin) = origins.get(key) {
                    found = Some([origin.0, origin.1]);
                    break;
                }
                if let Some((head, _)) = key.split_once('#')
                    && let Some(origin) = origins.get(head)
                {
                    found = Some([origin.0, origin.1]);
                    break;
                }
            }
            found.or_else(|| first_value_position(ctx, &follow.keys))
        }
        "player" | "npc" => first_value_position(ctx, &follow.keys),
        _ => first_value_position(ctx, &follow.keys),
    }?;
    let offset = follow.offset.unwrap_or([0, 0]);
    let mut x = base[0] + offset[0];
    let mut y = base[1] + offset[1];
    if let Some(flip) = follow.flip {
        if x + width > flip[0] {
            x = flip[0] - width;
        }
        if y + height > flip[1] {
            y = flip[1] - height;
        }
    }
    if let Some(inside) = follow.inside {
        let max_x = inside[0] + inside[2] - width;
        let max_y = inside[1] + inside[3] - height;
        x = x.clamp(inside[0], max_x.max(inside[0]));
        y = y.clamp(inside[1], max_y.max(inside[1]));
    }
    Some([x, y])
}

#[allow(clippy::too_many_arguments)]
fn evaluate_screen_inner(
    data: &GuiData,
    state: &GuiState,
    screen_key: &str,
    metrics: &dyn TextMetrics,
    output: &mut Vec<DrawItem>,
    hits: &mut Vec<HitArea>,
    front_items: &mut Vec<DrawItem>,
    front_hits: &mut Vec<HitArea>,
) {
    let Some(screen) = data.screens.get(screen_key) else {
        return;
    };
    let root_ctx = Context {
        data,
        state,
        screen,
        item: None,
        metrics,
    };
    if !eval_conditions(&screen.when, &root_ctx) {
        return;
    }
    let mut layout_rect = screen.rect;
    for layout in &screen.layouts {
        if eval_conditions(&layout.when, &root_ctx) {
            layout_rect = layout.rect;
            break;
        }
    }
    let mut screen_origin = (layout_rect[0], layout_rect[1]);
    let mut origins: HashMap<String, (i32, i32)> = HashMap::new();
    if let Some(follow) = &screen.follow
        && let Some(position) =
            follow_position(follow, screen.rect[2], screen.rect[3], &root_ctx, &origins)
    {
        screen_origin = (position[0], position[1]);
    }
    let list_ids: HashSet<&str> = screen
        .elements
        .iter()
        .filter(|element| element.kind == ElementKind::List)
        .map(|element| element.id.as_str())
        .collect();
    let mut visible: HashMap<String, bool> = HashMap::new();
    let mut clips: HashMap<String, Option<Rect>> = HashMap::new();
    let mut parent_abs: HashMap<String, (i32, i32)> = HashMap::new();
    let mut front_ids: HashSet<String> = HashSet::new();

    for element in &screen.elements {
        if let Some(parent) = &element.parent
            && list_ids.contains(parent.as_str())
        {
            continue;
        }
        if let Some(parent) = &element.parent
            && visible.get(parent) == Some(&false)
        {
            visible.insert(element.id.clone(), false);
            continue;
        }
        let parent_origin = element
            .parent
            .as_ref()
            .and_then(|parent| origins.get(parent).copied())
            .unwrap_or(screen_origin);
        let Some(resolved) = resolve_element(element, &root_ctx) else {
            visible.insert(element.id.clone(), false);
            continue;
        };
        let (sx, sy) = shift_offset(&resolved, &root_ctx);
        let mut abs_x = parent_origin.0 + resolved.rect[0] + sx;
        let mut abs_y = parent_origin.1 + resolved.rect[1] + sy;
        if let Some(follow) = &resolved.follow
            && let Some(position) = follow_position(
                follow,
                resolved.rect[2],
                resolved.rect[3],
                &root_ctx,
                &origins,
            )
        {
            abs_x = position[0] + sx;
            abs_y = position[1] + sy;
        }
        let inherited_clip = element
            .parent
            .as_ref()
            .and_then(|parent| clips.get(parent).copied().flatten());
        let own_clip = resolved.clip.map(|clip| {
            [
                parent_origin.0 + clip[0],
                parent_origin.1 + clip[1],
                clip[2],
                clip[3],
            ]
        });
        let element_clip = merge_clip(inherited_clip, own_clip);
        let in_front = resolved.in_front
            || element
                .parent
                .as_ref()
                .is_some_and(|parent| front_ids.contains(parent));
        if in_front {
            front_ids.insert(element.id.clone());
        }
        visible.insert(element.id.clone(), true);
        origins.insert(element.id.clone(), (abs_x, abs_y));
        parent_abs.insert(element.id.clone(), parent_origin);
        clips.insert(element.id.clone(), element_clip);
        let output_start = output.len();
        let hit_start = hits.len();

        match resolved.kind {
            ElementKind::List => {
                origin_marker();
                let entries = list_entries(element, &resolved, &root_ctx);
                let cell = resolved
                    .cell
                    .unwrap_or([resolved.rect[2], resolved.rect[3]]);
                if let Some(sprite_key) = resolved.sprite.as_deref()
                    && let Some((sprite, rect)) = choose_sprite(root_ctx.data, sprite_key, None)
                {
                    let draw_cell = |output: &mut Vec<DrawItem>, x: i32, y: i32| {
                        output.push(DrawItem {
                            element: element.id.clone(),
                            list_entry: None,
                            clip: element_clip,
                            kind: DrawKind::Sprite(DrawSprite {
                                file: sprite.file,
                                graphic: sprite.graphic,
                                src: rect,
                                x,
                                y,
                                width: rect[2],
                                height: rect[3],
                                transparent: sprite.transparent,
                                alpha: resolved.alpha.unwrap_or(255),
                                sprite_key: sprite_key.to_owned(),
                                state: None,
                                frame: 0,
                                slices: None,
                            }),
                        });
                    };
                    if resolved.tile {
                        let columns = resolved.columns.unwrap_or(1).max(0);
                        let rows = resolved.rows.unwrap_or(0).max(0);
                        for row in 0..rows {
                            for column in 0..columns {
                                draw_cell(
                                    output,
                                    abs_x + column * cell[0] + (cell[0] - rect[2]).div_euclid(2),
                                    abs_y + row * cell[1] + (cell[1] - rect[3]).div_euclid(2),
                                );
                            }
                        }
                    } else {
                        draw_cell(output, abs_x, abs_y);
                    }
                }
                let child_elements: Vec<&Element> = screen
                    .elements
                    .iter()
                    .filter(|child| child.parent.as_deref() == Some(element.id.as_str()))
                    .collect();
                for (index, place, row) in entries {
                    let entry_x = parent_origin.0 + resolved.rect[0] + place.0 + sx;
                    let entry_y = parent_origin.1 + resolved.rect[1] + place.1 + sy;
                    let entry_hover = format!("{}#{}", element.id, index);
                    let hovered = state.is_hovered_exact(&entry_hover);
                    origins.insert(entry_hover, (entry_x, entry_y));
                    let mut item_map = row_map(&row, index, hovered);
                    let column = if cell[0] != 0 { place.0 / cell[0] } else { 0 };
                    let row_index = if cell[1] != 0 { place.1 / cell[1] } else { 0 };
                    item_map
                        .entry("item.row".to_owned())
                        .or_insert(GuiValue::Number(i64::from(row_index)));
                    item_map
                        .entry("item.column".to_owned())
                        .or_insert(GuiValue::Number(i64::from(column)));
                    let item_ctx = root_ctx.with_item(&item_map);
                    let (span_cols, span_rows) = match &resolved.span {
                        Some(span) => (
                            item_map
                                .get(&span.columns)
                                .or_else(|| item_map.get(span.columns.trim_start_matches("item.")))
                                .and_then(GuiValue::as_number)
                                .unwrap_or(1)
                                .max(1),
                            item_map
                                .get(&span.rows)
                                .or_else(|| item_map.get(span.rows.trim_start_matches("item.")))
                                .and_then(GuiValue::as_number)
                                .unwrap_or(1)
                                .max(1),
                        ),
                        None => (1, 1),
                    };
                    let entry_rect = [
                        entry_x,
                        entry_y,
                        cell[0] * span_cols as i32,
                        cell[1] * span_rows as i32,
                    ];
                    push_hit_area(
                        hits,
                        element,
                        &resolved,
                        &item_ctx,
                        entry_rect,
                        None,
                        Some(index),
                        Some("entry".to_owned()),
                    );
                    for child in &child_elements {
                        let Some(child_resolved) = resolve_element(child, &item_ctx) else {
                            continue;
                        };
                        let (csx, csy) = shift_offset(&child_resolved, &item_ctx);
                        let child_x = entry_x + child_resolved.rect[0] + csx;
                        let child_y = entry_y + child_resolved.rect[1] + csy;
                        let child_clip = match child_resolved.clip {
                            Some(clip) => {
                                let own = [entry_x + clip[0], entry_y + clip[1], clip[2], clip[3]];
                                merge_clip(element_clip, Some(own))
                            }
                            None => element_clip,
                        };
                        let child_start = output.len();
                        draw_normal_element(
                            child,
                            &child_resolved,
                            &item_ctx,
                            output,
                            hits,
                            child_x,
                            child_y,
                            (entry_x, entry_y),
                            Some(index),
                        );
                        for item in &mut output[child_start..] {
                            item.clip = merge_clip(item.clip, child_clip);
                        }
                    }
                }
            }
            ElementKind::Scrollbar => {
                scrollbar_draw(
                    element,
                    &resolved,
                    &root_ctx,
                    output,
                    hits,
                    parent_origin,
                    None,
                );
            }
            ElementKind::Slider => {
                draw_slider(
                    element,
                    &resolved,
                    &root_ctx,
                    output,
                    hits,
                    parent_origin,
                    None,
                );
            }
            _ => {
                draw_normal_element(
                    element,
                    &resolved,
                    &root_ctx,
                    output,
                    hits,
                    abs_x,
                    abs_y,
                    parent_origin,
                    None,
                );
            }
        }
        for item in &mut output[output_start..] {
            item.clip = merge_clip(item.clip, element_clip);
        }
        if in_front {
            front_items.extend(output.drain(output_start..));
            front_hits.extend(hits.drain(hit_start..));
        }
    }
}

fn origin_marker() {}

/// Evaluates the open screens of `state` in drawing order.
pub fn evaluate(data: &GuiData, state: &GuiState) -> Vec<DrawItem> {
    evaluate_with_metrics(data, state, &NoTextMetrics)
}

/// Evaluates open screens with the caller's real text metrics (wrapping, widths).
pub fn evaluate_with_metrics(
    data: &GuiData,
    state: &GuiState,
    metrics: &dyn TextMetrics,
) -> Vec<DrawItem> {
    evaluate_with_hits_metrics(data, state, metrics).items
}

/// Evaluates one screen as if only it is open (with preview values from `state`).
pub fn evaluate_screen(data: &GuiData, screen_key: &str, state: &GuiState) -> Vec<DrawItem> {
    evaluate_screen_with_metrics(data, screen_key, state, &NoTextMetrics)
}

/// Evaluates one screen with the caller's real text metrics.
pub fn evaluate_screen_with_metrics(
    data: &GuiData,
    screen_key: &str,
    state: &GuiState,
    metrics: &dyn TextMetrics,
) -> Vec<DrawItem> {
    let mut state = state.clone();
    if state.open_screens.is_empty() {
        state.open_screens.push(screen_key.to_owned());
    }
    evaluate_with_metrics(data, &state, metrics)
}

/// Evaluates open screens and returns both draw items and click areas.
pub fn evaluate_with_hits(data: &GuiData, state: &GuiState) -> Evaluation {
    evaluate_with_hits_metrics(data, state, &NoTextMetrics)
}

/// Evaluates open screens with real text metrics and returns draw items and hit areas.
pub fn evaluate_with_hits_metrics(
    data: &GuiData,
    state: &GuiState,
    metrics: &dyn TextMetrics,
) -> Evaluation {
    let mut screens: Vec<&str> = state.open_screens.iter().map(String::as_str).collect();
    screens.sort_by_key(|key| {
        data.screens
            .get(*key)
            .map(|screen| screen.layer)
            .unwrap_or(i32::MAX)
    });
    let mut output = Vec::new();
    let mut hits = Vec::new();
    let mut front_items = Vec::new();
    let mut front_hits = Vec::new();
    for key in screens {
        evaluate_screen_inner(
            data,
            state,
            key,
            metrics,
            &mut output,
            &mut hits,
            &mut front_items,
            &mut front_hits,
        );
    }
    output.extend(front_items);
    hits.extend(front_hits);
    Evaluation {
        items: output,
        hits,
    }
}

fn point_in_polygon(x: i32, y: i32, points: &[[i32; 2]]) -> bool {
    if points.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = points.len() - 1;
    for i in 0..points.len() {
        let (xi, yi) = (points[i][0], points[i][1]);
        let (xj, yj) = (points[j][0], points[j][1]);
        if ((yi > y) != (yj > y))
            && (x as f64) < ((xj - xi) as f64 * (y - yi) as f64 / (yj - yi) as f64 + xi as f64)
        {
            inside = !inside;
        }
        j = i;
    }
    // Include points on edges (the client's slanted tests include the border).
    for i in 0..points.len() {
        let (x1, y1) = (points[i][0], points[i][1]);
        let (x2, y2) = (points[j][0], points[j][1]);
        j = i;
        if (x - x1) * (y2 - y1) == (y - y1) * (x2 - x1)
            && x >= x1.min(x2)
            && x <= x1.max(x2)
            && y >= y1.min(y2)
            && y <= y1.max(y2)
        {
            return true;
        }
    }
    inside
}

/// The topmost click area at `(x, y)` and what it does, with its status bar message.
pub fn hit_test(data: &GuiData, state: &GuiState, x: i32, y: i32) -> Option<HitResult> {
    let evaluation = evaluate_with_hits(data, state);
    for area in evaluation.hits.iter().rev() {
        let inside = if let Some(shape) = &area.shape {
            point_in_polygon(x, y, shape)
        } else {
            x >= area.rect[0]
                && y >= area.rect[1]
                && x < area.rect[0] + area.rect[2]
                && y < area.rect[1] + area.rect[3]
        };
        if inside {
            return Some(HitResult {
                element: area.element.clone(),
                action: area.action.clone(),
                right_action: area.right_action.clone(),
                double_action: area.double_action.clone(),
                hint: area.hint.clone(),
                status_message: area.status_message.clone(),
                tooltip: area.tooltip.clone(),
                sound: area.sound.clone(),
                drag: area.drag,
                drop: area.drop.clone(),
                list_entry: area.list_entry,
                part: area.part.clone(),
                rect: area.rect,
            });
        }
    }
    None
}

/// Parses a template and reports its error, used by checks.
pub fn template_error(template: &str) -> Option<String> {
    parse_template(template).err()
}

/// Renders a template with explicit values and texts.
pub fn render_template_with(
    template: &str,
    values: &BTreeMap<String, GuiValue>,
    texts: &BTreeMap<String, String>,
) -> String {
    let parts = match parse_template(template) {
        Ok(parts) => parts,
        Err(_) => return template.to_owned(),
    };
    render_parts(&parts, |key| values.get(key).cloned(), texts)
}
