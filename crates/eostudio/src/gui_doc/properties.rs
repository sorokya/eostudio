//! Property rows and edits for a GUI screen part, grouped the way the
//! designer's Object Inspector shows them.

use bevel::{Color, PropertyId, PropertyRow, Value as PropValue};
use eostudio_core::gui::{
    self, Align, DragKind, EditFilter, Element, ElementField, ElementKind, GuiData, ListFlow,
    NumericRef, Rect, Screen, StateRef, TextCase, ValueType,
};
use eostudio_core::project::Project;

use crate::bitmap_source::AppBitmapSource;
use crate::gui_doc::render;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
enum P {
    // Screen rows
    ScreenName = 1,
    ScreenKind,
    ScreenLeft,
    ScreenTop,
    ScreenWidth,
    ScreenHeight,
    ScreenLayer,
    ScreenPages,
    ScreenDraggable,
    // Place
    PartName = 20,
    Left,
    Top,
    Width,
    Height,
    Parent,
    Anchor,
    // Picture
    Picture = 40,
    State,
    Frame,
    Alpha,
    Tile,
    Color,
    // Text
    Text = 60,
    Caption,
    Style,
    Underline,
    Size,
    Align,
    Wrap,
    LineHeight,
    MaxLines,
    TextColor,
    PickString,
    OpenString,
    PickCaption,
    OpenCaption,
    OpenHintString,
    // Edit fields
    Value = 90,
    MaxLength,
    Filter,
    LetterCase,
    Password,
    Multiline,
    Lines,
    Border,
    Background,
    Strength,
    Spaces,
    Min,
    Max,
    // List fields
    Source = 120,
    Rows,
    Columns,
    CellWidth,
    CellHeight,
    Flow,
    Places,
    // Scrollbar / slider / bar
    Target = 140,
    Up,
    Down,
    Thumb,
    Travel,
    Step,
    Repeat,
    Knob,
    Segments,
    Length,
    Direction,
    // Figure / special
    Pose = 170,
    Special,
    Settings,
    // Click area
    ClickArea = 200,
    HitLeft,
    HitTop,
    HitWidth,
    HitHeight,
    HoverArea,
    HoverLeft,
    HoverTop,
    HoverWidth,
    HoverHeight,
    HitShape,
    // When shown
    When = 230,
    Shift,
    // Behavior
    Action = 250,
    RightAction,
    DoubleAction,
    Sound,
    Tooltip,
    Drag,
    Drop,
    // Status bar message
    Hint = 280,
    // Motion and scroll offsets
    Follow = 300,
    Offset,
    Clip,
    // Pickers and choosers
    ChooseAction = 257,
    ChooseRightAction = 258,
    ChooseDoubleAction = 259,
    ChooseValue = 260,
}

fn pid(key: P) -> PropertyId {
    PropertyId::new(key as u32)
}

fn string_source_label(data: &GuiData, project: &Project, text_key: &str) -> String {
    data.texts
        .get(text_key)
        .map(|text| {
            format!(
                "{} \u{00b7} line {}",
                crate::strings_doc::edf_title_from_schema(
                    Some(project),
                    &format!("dat{:03}", text.table)
                ),
                text.line
            )
        })
        .unwrap_or_else(|| "Client string".to_owned())
}

fn hex_color(hex: &str) -> Color {
    let text = hex.strip_prefix('#').unwrap_or(hex);
    if text.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&text[0..2], 16),
            u8::from_str_radix(&text[2..4], 16),
            u8::from_str_radix(&text[4..6], 16),
        )
    {
        return Color::rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b));
    }
    Color::rgb(0)
}

fn edit_filter_name(filter: EditFilter) -> &'static str {
    match filter {
        EditFilter::Any => "Any characters",
        EditFilter::Letters => "Letters",
        EditFilter::Digits => "Digits",
        EditFilter::LettersDigits => "Letters and digits",
        EditFilter::Name => "Name",
        EditFilter::Password => "Password",
        EditFilter::Email => "Email",
        EditFilter::Amount => "Amount",
    }
}

fn text_case_name(case: TextCase) -> &'static str {
    match case {
        TextCase::AsTyped => "As typed",
        TextCase::Upper => "Upper case",
        TextCase::Lower => "Lower case",
        TextCase::FirstUpper => "First letter upper case",
        TextCase::Name => "Character name",
    }
}

fn spaces_name(spaces: gui::Spaces) -> &'static str {
    match spaces {
        gui::Spaces::Any => "Any",
        gui::Spaces::Single => "Single spaces",
        gui::Spaces::None => "No spaces",
    }
}

fn drag_kind_name(kind: DragKind) -> &'static str {
    match kind {
        DragKind::Window => "Move the window",
        DragKind::Item => "Drag an item",
        DragKind::Spell => "Drag a spell",
        DragKind::Skill => "Drag a skill",
        DragKind::Scroll => "Drag a scroll bar",
        DragKind::None => "Cannot be dragged",
    }
}

fn list_flow_name(flow: ListFlow) -> &'static str {
    match flow {
        ListFlow::Down => "Down",
        ListFlow::Right => "Across",
        ListFlow::Inventory => "Inventory grid",
    }
}

fn screen_kind_name(kind: gui::ScreenKind) -> &'static str {
    match kind {
        gui::ScreenKind::Screen => "Screen",
        gui::ScreenKind::Panel => "Panel",
        gui::ScreenKind::Window => "Window",
        gui::ScreenKind::Box => "Box",
        gui::ScreenKind::Popup => "Popup",
        gui::ScreenKind::Overlay => "Overlay",
    }
}

fn state_options(data: &GuiData, element: &Element) -> Vec<String> {
    let mut states: std::collections::BTreeSet<String> =
        ["normal", "hover", "pressed", "disabled", "on", "off"]
            .into_iter()
            .map(str::to_owned)
            .collect();
    if let Some(sprite) = element
        .sprite
        .as_deref()
        .and_then(|key| data.sprites.get(key))
    {
        states.extend(sprite.states.keys().cloned());
    }
    states.into_iter().collect()
}

fn color_row(name: &str, value: Option<&str>, data: &GuiData, changed: bool) -> PropertyRow {
    let resolved = value.unwrap_or("").trim();
    let friendly = |name: &str| crate::display::title_case_label(&name.replace(['-', '_'], " "));
    let (color, label) = if let Some(hex) = resolved.strip_prefix('#') {
        (hex_color(hex), format!("#{}", hex.to_lowercase()))
    } else if let Some(hex) = data.theme.colors.get(resolved) {
        (hex_color(hex), friendly(resolved))
    } else if resolved.is_empty() {
        (Color::rgb(0), "(default)".to_owned())
    } else {
        (Color::rgb(0), friendly(resolved))
    };
    let palette: Vec<(String, Color)> = data
        .theme
        .colors
        .iter()
        .map(|(name, hex)| (friendly(name), hex_color(hex)))
        .collect();
    let mut row = PropertyRow::color(name, color)
        .color_name(label)
        .palette(palette)
        .dialog()
        .id(pid(P::Color))
        .description("A theme color by name, or a fixed color.");
    if changed {
        row = row.changed(true);
    }
    row
}

fn text_row(name: &str, value: &str, key: P, changed: bool, desc: &str) -> PropertyRow {
    let mut row = PropertyRow::text(name, value)
        .id(pid(key))
        .description(desc);
    if changed {
        row = row.changed(true);
    }
    row
}

fn int_row(
    name: &str,
    value: i32,
    min: i32,
    max: i32,
    key: P,
    changed: bool,
    desc: &str,
) -> PropertyRow {
    let mut row = PropertyRow::integer(name, value, min, max)
        .id(pid(key))
        .description(desc)
        .spin();
    if changed {
        row = row.changed(true);
    }
    row
}

fn bool_row(name: &str, value: bool, key: P, changed: bool, desc: &str) -> PropertyRow {
    let mut row = PropertyRow::bool(name, value)
        .id(pid(key))
        .description(desc);
    if changed {
        row = row.changed(true);
    }
    row
}

fn enum_row(
    name: &str,
    options: Vec<String>,
    selected: usize,
    key: P,
    changed: bool,
    desc: &str,
) -> PropertyRow {
    let mut row = PropertyRow::choice(name, options, selected)
        .id(pid(key))
        .description(desc);
    if changed {
        row = row.changed(true);
    }
    row
}

fn category(name: &str, rows: Vec<PropertyRow>) -> PropertyRow {
    PropertyRow::category(name, rows).expanded(true)
}

fn field_changed<T: PartialEq>(current: &T, default: Option<&T>) -> bool {
    default.is_some_and(|default| default != current)
}

/// Which action property a chooser row edits: 0 click, 1 right click, 2 double click.
pub fn choose_action_slot(id: PropertyId) -> Option<u8> {
    match id.get() {
        k if k == pid(P::ChooseAction).get() => Some(0),
        k if k == pid(P::ChooseRightAction).get() => Some(1),
        k if k == pid(P::ChooseDoubleAction).get() => Some(2),
        _ => None,
    }
}

/// Whether this is the "Choose Value" ellipsis row.
pub fn is_choose_value_property(id: PropertyId) -> bool {
    id.get() == pid(P::ChooseValue).get()
}

pub fn default_element<'a>(builtin: &'a GuiData, screen: &str, id: &str) -> Option<&'a Element> {
    builtin
        .screens
        .get(screen)?
        .elements
        .iter()
        .find(|element| element.id == id)
}

fn numeric_ref_text(value: Option<&NumericRef>) -> String {
    match value {
        None => String::new(),
        Some(NumericRef::Fixed(number)) => number.to_string(),
        Some(NumericRef::Value(key)) => key.clone(),
    }
}

fn parse_numeric_ref(text: &str) -> Option<NumericRef> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(number) = text.parse::<i64>() {
        Some(NumericRef::Fixed(number))
    } else {
        Some(NumericRef::Value(text.to_owned()))
    }
}

fn rect_text(rect: Rect) -> String {
    format!(
        "{}, {} to {}, {}",
        rect[0],
        rect[1],
        rect[0] + rect[2],
        rect[1] + rect[3]
    )
}

fn follow_text(follow: &gui::Follow) -> String {
    let mut text = crate::display::title_case_label(&follow.what.replace(['-', '_'], " "));
    if let Some([x, y]) = follow.offset {
        text.push_str(&format!(" at {x}, {y}"));
    }
    if let Some(inside) = follow.inside {
        text.push_str(&format!(" inside {}", rect_text(inside)));
    }
    if let Some([x, y]) = follow.flip {
        text.push_str(&format!(" flipping at {x}, {y}"));
    }
    text
}

fn value_display_name(data: &GuiData, key: &str) -> String {
    data.values
        .get(key)
        .map(|value| value.name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| crate::display::title_case_label(&key.replace(['.', '_', '-'], " ")))
}

fn action_display_name(data: &GuiData, key: &str) -> String {
    data.actions
        .get(key)
        .map(|action| action.name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| crate::display::humanize_slug(&key.replace(['.', '_', '-'], " ")))
}

fn part_display_name(screen: &Screen, id: &str) -> String {
    screen
        .elements
        .iter()
        .find(|element| element.id == id)
        .map(|element| {
            if element.name.trim().is_empty() {
                crate::display::humanize_slug(&element.id)
            } else {
                element.name.clone()
            }
        })
        .unwrap_or_else(|| crate::display::humanize_slug(id))
}

fn condition_text(data: &GuiData, screen: &Screen, condition: &gui::Condition) -> String {
    match condition {
        gui::Condition::All(items) => items
            .iter()
            .map(|item| condition_text(data, screen, item))
            .collect::<Vec<_>>()
            .join(" and "),
        gui::Condition::Any(items) => format!(
            "any of ({})",
            items
                .iter()
                .map(|item| condition_text(data, screen, item))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        gui::Condition::Test(test) => {
            let subject = match &test.subject {
                gui::Subject::Value(key) => value_display_name(data, key),
                gui::Subject::Hovered(id) => format!("{} hovered", part_display_name(screen, id)),
                gui::Subject::Pressed(id) => format!("{} pressed", part_display_name(screen, id)),
                gui::Subject::Focused(id) => format!("{} focused", part_display_name(screen, id)),
            };
            let op = match &test.op {
                gui::ConditionOp::Is(operand) => format!("is {}", operand_text(data, operand)),
                gui::ConditionOp::Not(operand) => format!("is not {}", operand_text(data, operand)),
                gui::ConditionOp::MoreThan(operand) => {
                    format!("more than {}", operand_text(data, operand))
                }
                gui::ConditionOp::LessThan(operand) => {
                    format!("less than {}", operand_text(data, operand))
                }
                gui::ConditionOp::Empty(flag) => {
                    if *flag {
                        "is empty".to_owned()
                    } else {
                        "is not empty".to_owned()
                    }
                }
            };
            format!("{subject} {op}")
        }
    }
}

fn operand_text(data: &GuiData, operand: &gui::Operand) -> String {
    match operand {
        gui::Operand::Value(key) => value_display_name(data, key),
        gui::Operand::Literal(value) => match value {
            gui::OperandValue::Text(text) => format!("\"{text}\""),
            gui::OperandValue::Number(number) => number.to_string(),
            gui::OperandValue::Flag(flag) => {
                if *flag {
                    "Yes".to_owned()
                } else {
                    "No".to_owned()
                }
            }
        },
    }
}

fn list_value_names(data: &GuiData) -> Vec<(String, String)> {
    data.values
        .values()
        .filter(|value| value.kind == ValueType::List)
        .map(|value| (value.key.clone(), value_display_name(data, &value.key)))
        .collect()
}

fn graphic_value_names(data: &GuiData) -> Vec<(String, String)> {
    data.values
        .values()
        .filter(|value| value.kind == ValueType::Graphic)
        .map(|value| (value.key.clone(), value_display_name(data, &value.key)))
        .collect()
}

fn figure_value_names(data: &GuiData) -> Vec<(String, String)> {
    data.values
        .values()
        .filter(|value| value.kind == ValueType::Figure)
        .map(|value| (value.key.clone(), value_display_name(data, &value.key)))
        .collect()
}

fn sprite_name(data: &GuiData, key: &str) -> String {
    if data.sprites.contains_key(key) {
        crate::display::gui_sprite_name(data, key)
    } else {
        "(no picture)".to_owned()
    }
}

/// A screen-level property change (the empty-selection Properties view).
#[derive(Debug, Clone)]
pub enum ScreenEdit {
    Rect(Rect),
    Pages(Vec<String>),
    Layer(i32),
    Draggable(Option<Rect>),
}

fn page_names(screen: &Screen) -> String {
    if screen.pages.is_empty() {
        "(none)".to_owned()
    } else {
        screen
            .pages
            .iter()
            .map(|page| crate::display::title_case_label(&page.replace(['-', '_'], " ")))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn parse_pages(text: &str) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("(none)") {
        return Vec::new();
    }
    trimmed
        .split(',')
        .map(|part| part.trim().to_lowercase().replace(' ', "-"))
        .filter(|part| !part.is_empty() && part != "(none)")
        .collect()
}

fn draggable_text(rect: Option<Rect>) -> String {
    rect.map(|rect| {
        format!(
            "{}, {} to {}, {}",
            rect[0],
            rect[1],
            rect[0] + rect[2],
            rect[1] + rect[3]
        )
    })
    .unwrap_or_else(|| "Fixed".to_owned())
}

fn parse_draggable(text: &str) -> Option<Option<Rect>> {
    let trimmed = text.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("fixed")
        || trimmed.eq_ignore_ascii_case("(none)")
    {
        return Some(None);
    }
    let numbers: Vec<i32> = trimmed
        .split(|ch: char| !ch.is_ascii_digit() && ch != '-')
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<i32>().ok())
        .collect();
    if numbers.len() != 4 {
        return None;
    }
    let x0 = numbers[0].min(numbers[2]);
    let y0 = numbers[1].min(numbers[3]);
    let x1 = numbers[0].max(numbers[2]);
    let y1 = numbers[1].max(numbers[3]);
    Some(Some([x0, y0, (x1 - x0).max(1), (y1 - y0).max(1)]))
}

fn layer_screen_name(screen: &Screen) -> String {
    match screen.key.as_str() {
        "hud" => "Top Bars".to_owned(),
        "notification" => "Notification".to_owned(),
        "fps" => "Frame Rate".to_owned(),
        "social" => "Friends".to_owned(),
        "panel-playerlist" => "Player List".to_owned(),
        _ => screen.name.clone(),
    }
}

fn layer_options(data: &GuiData, screen_key: &str, current_layer: i32) -> (Vec<String>, usize) {
    let mut others: Vec<&Screen> = data
        .screens
        .values()
        .filter(|screen| screen.key != screen_key)
        .collect();
    others.sort_by(|a, b| a.layer.cmp(&b.layer).then_with(|| a.name.cmp(&b.name)));
    let mut options = vec!["Behind All".to_owned()];
    let mut selected = 0usize;
    for (index, other) in others.iter().enumerate() {
        options.push(format!("In Front Of {}", layer_screen_name(other)));
        if other.layer < current_layer {
            selected = index + 1;
        }
    }
    options.push("In Front Of All".to_owned());
    (options, selected)
}

fn layer_for_choice(data: &GuiData, screen_key: &str, choice: usize) -> i32 {
    let mut others: Vec<&Screen> = data
        .screens
        .values()
        .filter(|screen| screen.key != screen_key)
        .collect();
    others.sort_by(|a, b| a.layer.cmp(&b.layer).then_with(|| a.name.cmp(&b.name)));
    if choice == 0 {
        return others
            .iter()
            .map(|screen| screen.layer)
            .min()
            .map_or(0, |min| min - 1);
    }
    if choice > others.len() {
        return others
            .iter()
            .map(|screen| screen.layer)
            .max()
            .map_or(0, |max| max + 1);
    }
    let other = others[choice - 1];
    other.layer + 1
}

fn screen_rows(
    data: &GuiData,
    builtin: &GuiData,
    project: &Project,
    screen: &Screen,
) -> Vec<PropertyRow> {
    let default = builtin.screens.get(&screen.key);
    let (layer_options, layer_selected) = layer_options(data, &screen.key, screen.layer);
    let layer_label = layer_options
        .get(layer_selected)
        .cloned()
        .unwrap_or_else(|| "Behind All".to_owned());
    let _ = project;
    let place = vec![
        PropertyRow::read_only("Name", screen.name.clone())
            .id(pid(P::ScreenName))
            .description("The screen's name in the tree and tab."),
        PropertyRow::read_only("Kind", screen_kind_name(screen.kind))
            .id(pid(P::ScreenKind))
            .description("How the client opens and draws the screen."),
        int_row(
            "Left",
            screen.rect[0],
            -2000,
            4000,
            P::ScreenLeft,
            default.is_some_and(|d| d.rect[0] != screen.rect[0]),
            "Where the screen opens, measured from the left of the game screen.",
        ),
        int_row(
            "Top",
            screen.rect[1],
            -2000,
            4000,
            P::ScreenTop,
            default.is_some_and(|d| d.rect[1] != screen.rect[1]),
            "Where the screen opens, measured from the top of the game screen.",
        ),
        int_row(
            "Width",
            screen.rect[2].max(1),
            1,
            4000,
            P::ScreenWidth,
            default.is_some_and(|d| d.rect[2] != screen.rect[2]),
            "The screen's width in pixels.",
        ),
        int_row(
            "Height",
            screen.rect[3].max(1),
            1,
            4000,
            P::ScreenHeight,
            default.is_some_and(|d| d.rect[3] != screen.rect[3]),
            "The screen's height in pixels.",
        ),
        text_row(
            "Pages",
            &page_names(screen),
            P::ScreenPages,
            default.is_some_and(|d| d.pages != screen.pages),
            "The states the screen can show, separated by commas (for example Menu, Buy, Sell).",
        ),
        enum_row(
            "Layer",
            layer_options,
            layer_selected,
            P::ScreenLayer,
            default.is_some_and(|d| d.layer != screen.layer),
            "Where the screen draws among the other screens.",
        ),
        text_row(
            "Drag Area",
            &draggable_text(screen.draggable),
            P::ScreenDraggable,
            default.is_some_and(|d| d.draggable != screen.draggable),
            "The area that drags the window, such as 10, 8 to 356, 19, or Fixed.",
        ),
    ];
    let pages = page_names(screen);
    let _ = (pages, layer_label);
    vec![
        PropertyRow::category("Place", place).expanded(true),
        PropertyRow::category(
            "About",
            [PropertyRow::read_only("Editing", "Screen properties")
                .description("Pick a part to see and change its properties.")],
        )
        .expanded(true),
    ]
}

/// Applies a screen-level property edit from the empty-selection grid.
pub fn screen_property_edit(
    key: u32,
    value: PropValue,
    data: &GuiData,
    screen: &Screen,
) -> Option<ScreenEdit> {
    let pk = |p: P| pid(p).get() == key;
    if pk(P::ScreenLeft) || pk(P::ScreenTop) || pk(P::ScreenWidth) || pk(P::ScreenHeight) {
        let number = value.as_integer()?;
        let mut rect = screen.rect;
        match key {
            k if k == pid(P::ScreenLeft).get() => rect[0] = number,
            k if k == pid(P::ScreenTop).get() => rect[1] = number,
            k if k == pid(P::ScreenWidth).get() => rect[2] = number.max(1),
            _ => rect[3] = number.max(1),
        }
        return Some(ScreenEdit::Rect(rect));
    }
    if pk(P::ScreenPages) {
        return Some(ScreenEdit::Pages(parse_pages(value.as_text()?)));
    }
    if pk(P::ScreenLayer) {
        let choice = value.as_index()?;
        return Some(ScreenEdit::Layer(layer_for_choice(
            data,
            &screen.key,
            choice,
        )));
    }
    if pk(P::ScreenDraggable) {
        return parse_draggable(value.as_text()?).map(ScreenEdit::Draggable);
    }
    None
}

/// Client-default value for a screen property reset.
pub fn screen_from_builtin_field(
    builtin: &GuiData,
    screen_key: &str,
    key: u32,
) -> Option<ScreenEdit> {
    let screen = builtin.screens.get(screen_key)?;
    let pk = |p: P| pid(p).get() == key;
    if pk(P::ScreenLeft) || pk(P::ScreenTop) || pk(P::ScreenWidth) || pk(P::ScreenHeight) {
        return Some(ScreenEdit::Rect(screen.rect));
    }
    if pk(P::ScreenPages) {
        return Some(ScreenEdit::Pages(screen.pages.clone()));
    }
    if pk(P::ScreenLayer) {
        return Some(ScreenEdit::Layer(screen.layer));
    }
    if pk(P::ScreenDraggable) {
        return Some(ScreenEdit::Draggable(screen.draggable));
    }
    None
}

/// Builds the property rows for the selected part or the whole screen.
pub fn property_rows(
    data: &GuiData,
    builtin: &GuiData,
    project: &Project,
    source: Option<&AppBitmapSource>,
    screen_key: &str,
    selected: Option<&str>,
) -> Vec<PropertyRow> {
    let Some(screen) = data.screens.get(screen_key) else {
        return Vec::new();
    };
    let Some(selected) = selected else {
        return screen_rows(data, builtin, project, screen);
    };
    let Some(element) = screen
        .elements
        .iter()
        .find(|element| element.id == selected)
    else {
        return screen_rows(data, builtin, project, screen);
    };
    let default = default_element(builtin, screen_key, selected);

    let mut place = Vec::new();
    place.push(text_row(
        "Name",
        &element.name,
        P::PartName,
        field_changed(&element.name, default.map(|d| &d.name)),
        "The part's readable name in the tree and properties.",
    ));
    let drect = default.map(|d| d.rect).unwrap_or([0; 4]);
    place.push(int_row(
        "Left",
        element.rect[0],
        -2000,
        4000,
        P::Left,
        default.is_some() && element.rect[0] != drect[0],
        "Distance from the parent's left edge, in pixels.",
    ));
    place.push(int_row(
        "Top",
        element.rect[1],
        -2000,
        4000,
        P::Top,
        default.is_some() && element.rect[1] != drect[1],
        "Distance from the parent's top edge, in pixels.",
    ));
    place.push(int_row(
        "Width",
        element.rect[2],
        1,
        4000,
        P::Width,
        default.is_some() && element.rect[2] != drect[2],
        "Width in pixels.",
    ));
    place.push(int_row(
        "Height",
        element.rect[3],
        1,
        4000,
        P::Height,
        default.is_some() && element.rect[3] != drect[3],
        "Height in pixels.",
    ));
    let parent_options: Vec<(String, String)> =
        std::iter::once(("".to_owned(), "(screen)".to_owned()))
            .chain(
                screen
                    .elements
                    .iter()
                    .filter(|candidate| candidate.id != element.id)
                    .map(|candidate| (candidate.id.clone(), candidate.name.clone())),
            )
            .collect();
    let parent_selected = parent_options
        .iter()
        .position(|(key, _)| Some(key) == element.parent.as_ref())
        .unwrap_or(0);
    place.push(
        PropertyRow::choice(
            "Parent",
            parent_options.iter().map(|(_, name)| name.clone()),
            parent_selected,
        )
        .id(pid(P::Parent))
        .description("The part this one moves with.")
        .changed(default.is_some() && element.parent != default.and_then(|d| d.parent.clone())),
    );
    let anchor = element
        .anchor
        .as_ref()
        .map(|edges| edges.join(", "))
        .unwrap_or_else(|| "(none)".to_owned());
    place.push(
        PropertyRow::read_only("Anchors", anchor)
            .id(pid(P::Anchor))
            .description("Screen edges the part keeps to on a larger screen."),
    );

    let mut picture = Vec::new();
    let supports_sprite = matches!(element.kind, ElementKind::Image | ElementKind::Button)
        || element.sprite.is_some();
    let supports_state = matches!(element.kind, ElementKind::Image | ElementKind::Button);
    let supports_alpha = matches!(
        element.kind,
        ElementKind::Image | ElementKind::Fill | ElementKind::Picture
    );
    let supports_tile = element.kind == ElementKind::Image;
    let supports_color =
        matches!(element.kind, ElementKind::Fill | ElementKind::Bar) || element.color.is_some();
    if supports_sprite {
        let picture_image = element.sprite.as_deref().and_then(|key| {
            source.and_then(|source| {
                render::sprite_image(
                    data,
                    source,
                    key,
                    element.state.as_ref().and_then(|state| match state {
                        StateRef::Name(name) => Some(name.as_str()),
                        StateRef::Value(_) => None,
                    }),
                )
            })
        });
        let sprite_label = element
            .sprite
            .as_deref()
            .map(|key| sprite_name(data, key))
            .unwrap_or_else(|| "(no picture)".to_owned());
        picture.push(
            PropertyRow::picture("Picture", picture_image)
                .id(pid(P::Picture))
                .description(format!(
                    "The picture shown for this part ({}). Activate to choose another.",
                    sprite_label
                ))
                .changed(default.is_some_and(|d| d.sprite != element.sprite)),
        );
        if supports_state {
            let state_names = state_options(data, element);
            let current_state = match &element.state {
                None => None,
                Some(StateRef::Name(name)) => Some(name.as_str()),
                Some(StateRef::Value(key)) => Some(key.as_str()),
            };
            let mut state_labels = vec!["(not set)".to_owned()];
            state_labels.extend(
                state_names
                    .iter()
                    .map(|name| crate::display::title_case_label(&name.replace(['-', '_'], " "))),
            );
            let state_selected = current_state
                .and_then(|current| state_names.iter().position(|name| name == current))
                .map(|index| index + 1)
                .unwrap_or(0);
            picture.push(enum_row(
                "State",
                state_labels,
                state_selected,
                P::State,
                default.is_some() && element.state != default.and_then(|d| d.state.clone()),
                "Which state of the picture to show by default.",
            ));
        }
        if element.kind == ElementKind::Image {
            let frame_text = match &element.frame {
                None => String::new(),
                Some(NumericRef::Fixed(number)) => number.to_string(),
                Some(NumericRef::Value(key)) => key.clone(),
            };
            picture.push(text_row(
                "Frame",
                &frame_text,
                P::Frame,
                default.is_some() && element.frame != default.and_then(|d| d.frame.clone()),
                "A frame number, or the value name that picks the frame.",
            ));
        }
    }
    if supports_alpha {
        picture.push(int_row(
            "Opacity",
            i32::from(element.alpha.unwrap_or(255)),
            0,
            255,
            P::Alpha,
            default.is_some() && element.alpha != default.and_then(|d| d.alpha),
            "Blend level from 0 (invisible) to 255 (solid).",
        ));
    }
    if supports_tile {
        picture.push(bool_row(
            "Tile",
            element.tile,
            P::Tile,
            default.is_some() && element.tile != default.is_some_and(|d| d.tile),
            "Draw the picture repeated across the rectangle.",
        ));
    }
    if supports_color {
        picture.push(color_row(
            "Color",
            element.color.as_deref(),
            data,
            default.is_some() && element.color != default.and_then(|d| d.color.clone()),
        ));
    }
    if element.kind == ElementKind::Picture {
        let align_index = match element.align.unwrap_or(Align::TopLeft) {
            Align::Center => 1,
            _ => 0,
        };
        picture.push(enum_row(
            "Align",
            vec!["Top Left".to_owned(), "Center".to_owned()],
            align_index,
            P::Align,
            default.is_some() && element.align != default.and_then(|d| d.align),
            "How the picture sits in its rectangle.",
        ));
    }

    let mut text = Vec::new();
    if element.kind == ElementKind::Label || element.text.is_some() {
        let template = element.text.clone().unwrap_or_default();
        let words = if template.is_empty() {
            String::new()
        } else {
            super::content::words_for_template(data, project, &template)
        };
        text.push(
            PropertyRow::multiline("Text", words)
                .lines(2)
                .id(pid(P::Text))
                .description(
                    "The real words drawn by the label; edit text backed by a client string in place.",
                )
                .changed(default.is_some() && element.text != default.and_then(|d| d.text.clone())),
        );
        if let Some(text_key) = super::content::text_key_of_template(&template) {
            let source = string_source_label(data, project, &text_key);
            text.push(
                PropertyRow::ellipsis("Client String", source)
                    .id(pid(P::PickString))
                    .description("Pick a line from the client's string tables by its words."),
            );
            text.push(
                PropertyRow::ellipsis("Open in String Table", "Open")
                    .id(pid(P::OpenString))
                    .description("Open the string table at this line."),
            );
        } else if element.kind == ElementKind::Label {
            text.push(
                PropertyRow::ellipsis("Client String", "Pick a String\u{2026}")
                    .id(pid(P::PickString))
                    .description("Choose a line from the client's string tables by its words."),
            );
        }
    }
    if element.kind == ElementKind::Button || element.caption.is_some() {
        let template = element.caption.clone().unwrap_or_default();
        let words = if template.is_empty() {
            String::new()
        } else {
            super::content::words_for_template(data, project, &template)
        };
        text.push(text_row(
            "Caption",
            &words,
            P::Caption,
            default.is_some() && element.caption != default.and_then(|d| d.caption.clone()),
            "The real words drawn on the button.",
        ));
        if let Some(text_key) = super::content::text_key_of_template(&template) {
            text.push(
                PropertyRow::ellipsis(
                    "Client String",
                    string_source_label(data, project, &text_key),
                )
                .id(pid(P::PickCaption))
                .description("Pick a line from the client's string tables by its words."),
            );
            text.push(
                PropertyRow::ellipsis("Open in String Table", "Open")
                    .id(pid(P::OpenCaption))
                    .description("Open the string table at this line."),
            );
        } else {
            text.push(
                PropertyRow::ellipsis("Client String", "Pick a String\u{2026}")
                    .id(pid(P::PickCaption))
                    .description("Choose a line from the client's string tables by its words."),
            );
        }
    }
    if element.kind == ElementKind::Label || element.kind == ElementKind::Edit {
        if element.style.is_some() || element.kind == ElementKind::Label {
            let style_keys: Vec<&str> = data.theme.styles.keys().map(String::as_str).collect();
            let mut style_options = vec!["(not set)".to_owned()];
            style_options.extend(
                style_keys
                    .iter()
                    .map(|key| crate::display::title_case_label(&key.replace(['-', '_'], " "))),
            );
            let style_selected = element
                .style
                .as_deref()
                .and_then(|current| style_keys.iter().position(|key| *key == current))
                .map(|index| index + 1)
                .unwrap_or(0);
            text.push(enum_row(
                "Style",
                style_options,
                style_selected,
                P::Style,
                default.is_some() && element.style != default.and_then(|d| d.style.clone()),
                "The text style (font, size and color) from Colors and Text Styles.",
            ));
        }
        if element.kind == ElementKind::Label {
            text.push(bool_row(
                "Underline",
                element.underline.unwrap_or(false),
                P::Underline,
                default.is_some() && element.underline != default.and_then(|d| d.underline),
                "Underline the text.",
            ));
            text.push(int_row(
                "Size",
                element.size.unwrap_or(0),
                0,
                72,
                P::Size,
                default.is_some() && element.size != default.and_then(|d| d.size),
                "Override the style's point size (0 keeps the style's size).",
            ));
            let align_options = vec!["Left".to_owned(), "Center".to_owned(), "Right".to_owned()];
            let align_index = match element.align.unwrap_or(Align::Left) {
                Align::Center => 1,
                Align::Right => 2,
                _ => 0,
            };
            text.push(enum_row(
                "Align",
                align_options,
                align_index,
                P::Align,
                default.is_some() && element.align != default.and_then(|d| d.align),
                "Where the text sits in its rectangle.",
            ));
            text.push(int_row(
                "Wrap Width",
                element.wrap.unwrap_or(0),
                0,
                2000,
                P::Wrap,
                default.is_some() && element.wrap != default.and_then(|d| d.wrap),
                "Wrap lines at this width in pixels (0 does not wrap).",
            ));
            text.push(int_row(
                "Line Height",
                element.line_height.unwrap_or(0),
                0,
                200,
                P::LineHeight,
                default.is_some() && element.line_height != default.and_then(|d| d.line_height),
                "Distance between wrapped lines (0 uses the font's own line height).",
            ));
            text.push(int_row(
                "Max Lines",
                element.max_lines.unwrap_or(0),
                0,
                100,
                P::MaxLines,
                default.is_some() && element.max_lines != default.and_then(|d| d.max_lines),
                "Stop after this many wrapped lines (0 has no limit).",
            ));
            let mut row = color_row(
                "Text Color",
                element.color.as_deref(),
                data,
                default.is_some() && element.color != default.and_then(|d| d.color.clone()),
            );
            row = row.id(pid(P::TextColor));
            text.push(row);
        }
    }
    if element.kind == ElementKind::Edit {
        text.push(text_row(
            "Value",
            element.value.as_deref().unwrap_or(""),
            P::Value,
            default.is_some() && element.value != default.and_then(|d| d.value.clone()),
            "The value shown in the box.",
        ));
        text.push(int_row(
            "Max Length",
            element.max_length.unwrap_or(0),
            0,
            1000,
            P::MaxLength,
            default.is_some() && element.max_length != default.and_then(|d| d.max_length),
            "Longest text the player may type (0 has no limit).",
        ));
        let filters_all = [
            EditFilter::Any,
            EditFilter::Letters,
            EditFilter::Digits,
            EditFilter::LettersDigits,
            EditFilter::Name,
            EditFilter::Password,
            EditFilter::Email,
            EditFilter::Amount,
        ];
        let filters: Vec<String> = filters_all
            .iter()
            .map(|filter| edit_filter_name(*filter).to_owned())
            .collect();
        let filter_index = filters_all
            .iter()
            .position(|filter| *filter == element.filter.unwrap_or(EditFilter::Any))
            .unwrap_or(0);
        text.push(enum_row(
            "Filter",
            filters,
            filter_index,
            P::Filter,
            default.is_some() && element.filter != default.and_then(|d| d.filter),
            "The kind of characters the box accepts.",
        ));
        let cases_all = [
            TextCase::AsTyped,
            TextCase::Upper,
            TextCase::Lower,
            TextCase::FirstUpper,
            TextCase::Name,
        ];
        let cases: Vec<String> = cases_all
            .iter()
            .map(|case| text_case_name(*case).to_owned())
            .collect();
        let case_index = cases_all
            .iter()
            .position(|case| *case == element.letter_case.unwrap_or(TextCase::AsTyped))
            .unwrap_or(0);
        text.push(enum_row(
            "Letter Case",
            cases,
            case_index,
            P::LetterCase,
            default.is_some() && element.letter_case != default.and_then(|d| d.letter_case),
            "Change typed letters to upper or lower case.",
        ));
        text.push(bool_row(
            "Password",
            element.password,
            P::Password,
            default.is_some() && element.password != default.is_some_and(|d| d.password),
            "Hide typed characters as stars.",
        ));
        text.push(bool_row(
            "Multiline",
            element.multiline,
            P::Multiline,
            default.is_some() && element.multiline != default.is_some_and(|d| d.multiline),
            "Allow more than one line of text.",
        ));
        text.push(int_row(
            "Lines",
            element.lines.unwrap_or(0),
            0,
            100,
            P::Lines,
            default.is_some() && element.lines != default.and_then(|d| d.lines),
            "Number of visible lines in a multiline box.",
        ));
        text.push(bool_row(
            "Border",
            element.border,
            P::Border,
            default.is_some() && element.border != default.is_some_and(|d| d.border),
            "Draw a border around the box.",
        ));
        text.push(bool_row(
            "Background",
            element.background,
            P::Background,
            default.is_some() && element.background != default.is_some_and(|d| d.background),
            "Fill the box with its background color.",
        ));
        text.push(bool_row(
            "Strength Bar",
            element.strength,
            P::Strength,
            default.is_some() && element.strength != default.is_some_and(|d| d.strength),
            "Show the password strength panel.",
        ));
        let spaces: Vec<String> = [gui::Spaces::Any, gui::Spaces::Single, gui::Spaces::None]
            .into_iter()
            .map(|space| spaces_name(space).to_owned())
            .collect();
        let spaces_index = match element.spaces.unwrap_or(gui::Spaces::Any) {
            gui::Spaces::Any => 0,
            gui::Spaces::Single => 1,
            gui::Spaces::None => 2,
        };
        text.push(enum_row(
            "Spaces",
            spaces,
            spaces_index,
            P::Spaces,
            default.is_some() && element.spaces != default.and_then(|d| d.spaces),
            "Which spaces the box accepts.",
        ));
        text.push(text_row(
            "Minimum",
            &numeric_ref_text(element.min.as_ref()),
            P::Min,
            default.is_some() && element.min != default.and_then(|d| d.min.clone()),
            "Smallest accepted number, or the value name that holds it.",
        ));
        text.push(text_row(
            "Maximum",
            &numeric_ref_text(element.max.as_ref()),
            P::Max,
            default.is_some() && element.max != default.and_then(|d| d.max.clone()),
            "Largest accepted number, or the value name that holds it.",
        ));
    }

    let mut click = Vec::new();
    let click_label = if element.hit.is_some() {
        "Match Picture"
    } else {
        "Same as the picture"
    };
    click.push(
        PropertyRow::ellipsis("Click Area", click_label)
            .id(pid(P::ClickArea))
            .description("Activate to make the click area match the picture again.")
            .changed(element.hit.is_some()),
    );
    if let Some(hit) = element.hit {
        let dhit = default.and_then(|d| d.hit);
        click.push(int_row(
            "Click Left",
            hit[0],
            -2000,
            4000,
            P::HitLeft,
            dhit.is_some_and(|rect| rect[0] != hit[0]),
            "Left edge of the click area, relative to the parent.",
        ));
        click.push(int_row(
            "Click Top",
            hit[1],
            -2000,
            4000,
            P::HitTop,
            dhit.is_some_and(|rect| rect[1] != hit[1]),
            "Top edge of the click area, relative to the parent.",
        ));
        click.push(int_row(
            "Click Width",
            hit[2],
            1,
            4000,
            P::HitWidth,
            dhit.is_some_and(|rect| rect[2] != hit[2]),
            "Width of the click area.",
        ));
        click.push(int_row(
            "Click Height",
            hit[3],
            1,
            4000,
            P::HitHeight,
            dhit.is_some_and(|rect| rect[3] != hit[3]),
            "Height of the click area.",
        ));
    }
    let hover_label = if element.hover_hit.is_some() {
        "Different from the click area"
    } else {
        "Same as the click area"
    };
    click.push(
        PropertyRow::ellipsis("Hover Area", hover_label)
            .id(pid(P::HoverArea))
            .description("Activate to make the hover area match the click area again.")
            .changed(element.hover_hit.is_some()),
    );
    if let Some(hover) = element.hover_hit {
        let dhover = default.and_then(|d| d.hover_hit);
        click.push(int_row(
            "Hover Left",
            hover[0],
            -2000,
            4000,
            P::HoverLeft,
            dhover.is_some_and(|rect| rect[0] != hover[0]),
            "Left edge of the hover area, relative to the parent.",
        ));
        click.push(int_row(
            "Hover Top",
            hover[1],
            -2000,
            4000,
            P::HoverTop,
            dhover.is_some_and(|rect| rect[1] != hover[1]),
            "Top edge of the hover area, relative to the parent.",
        ));
        click.push(int_row(
            "Hover Width",
            hover[2],
            1,
            4000,
            P::HoverWidth,
            dhover.is_some_and(|rect| rect[2] != hover[2]),
            "Width of the hover area.",
        ));
        click.push(int_row(
            "Hover Height",
            hover[3],
            1,
            4000,
            P::HoverHeight,
            dhover.is_some_and(|rect| rect[3] != hover[3]),
            "Height of the hover area.",
        ));
    }
    let shape = element
        .hit_shape
        .as_ref()
        .map(|points| format!("{} points", points.len()))
        .unwrap_or_else(|| "(rectangle)".to_owned());
    click.push(
        PropertyRow::read_only("Click Shape", shape)
            .id(pid(P::HitShape))
            .description("A non-rectangular click shape, when the original client has one."),
    );
    let drag_names: Vec<String> = [
        DragKind::Window,
        DragKind::Item,
        DragKind::Spell,
        DragKind::Skill,
        DragKind::Scroll,
        DragKind::None,
    ]
    .into_iter()
    .map(|kind| drag_kind_name(kind).to_owned())
    .collect();
    let drag_index = element
        .drag
        .and_then(|drag| {
            [
                DragKind::Window,
                DragKind::Item,
                DragKind::Spell,
                DragKind::Skill,
                DragKind::Scroll,
                DragKind::None,
            ]
            .iter()
            .position(|kind| *kind == drag)
        })
        .map(|index| index + 1)
        .unwrap_or(0);
    click.push(
        PropertyRow::choice("Drag", drag_names, drag_index)
            .id(pid(P::Drag))
            .description("What can be dragged from this part.")
            .changed(default.is_some() && element.drag != default.and_then(|d| d.drag)),
    );

    let mut when = Vec::new();
    let when_text = if element.when.is_empty() {
        "Always".to_owned()
    } else {
        element
            .when
            .iter()
            .map(|condition| condition_text(data, screen, condition))
            .collect::<Vec<_>>()
            .join(" and ")
    };
    when.push(
        PropertyRow::read_only("Shown When", when_text)
            .id(pid(P::When))
            .description("The conditions that decide whether the part is drawn."),
    );
    let shift_text = if element.shift.is_empty() {
        "(none)".to_owned()
    } else {
        element
            .shift
            .iter()
            .map(|rule| {
                format!(
                    "moves with {} from {} by {}, {}",
                    rule.value, rule.from, rule.x, rule.y
                )
            })
            .collect::<Vec<_>>()
            .join("; ")
    };
    when.push(
        PropertyRow::read_only("Shift", shift_text)
            .id(pid(P::Shift))
            .description("Offsets that follow a value, such as a scroll position or slider."),
    );

    let mut behavior = Vec::new();
    if matches!(
        element.kind,
        ElementKind::List
            | ElementKind::Picture
            | ElementKind::Figure
            | ElementKind::Edit
            | ElementKind::Slider
            | ElementKind::Bar
            | ElementKind::Toggle
    ) {
        let current = match element.kind {
            ElementKind::List => element.source.as_deref(),
            _ => element.value.as_deref(),
        };
        let label = current
            .map(|key| value_display_name(data, key))
            .unwrap_or_else(|| "Pick or Make\u{2026}".to_owned());
        behavior.push(
            PropertyRow::ellipsis("Choose Value", label)
                .id(pid(P::ChooseValue))
                .description(
                    "Pick a value by its plain name with search and description, or make your own.",
                ),
        );
    }
    let mut action_options: Vec<String> = vec!["(none)".to_owned()];
    for key in data.actions.keys() {
        action_options.push(action_display_name(data, key));
    }
    let action_keys: Vec<Option<&str>> = std::iter::once(None)
        .chain(data.actions.keys().map(|key| Some(key.as_str())))
        .collect();
    let action_index = action_keys
        .iter()
        .position(|key| *key == element.action.as_deref())
        .unwrap_or(0);
    behavior.push(enum_row(
        "Action",
        action_options,
        action_index,
        P::Action,
        default.is_some() && element.action != default.and_then(|d| d.action.clone()),
        "What clicking the part asks the client to do.",
    ));
    let action_pick_label = element
        .action
        .as_deref()
        .map(|key| action_display_name(data, key))
        .unwrap_or_else(|| "Pick or Make\u{2026}".to_owned());
    behavior.push(
        PropertyRow::ellipsis("Choose Action", action_pick_label)
            .id(pid(P::ChooseAction))
            .description(
                "Pick an action by its plain name with search and description, or make your own.",
            ),
    );
    let right_keys: Vec<Option<&str>> = action_keys.clone();
    let right_options: Vec<String> = std::iter::once("(none)".to_owned())
        .chain(
            data.actions
                .keys()
                .map(|key| action_display_name(data, key)),
        )
        .collect();
    let right_index = right_keys
        .iter()
        .position(|key| *key == element.right_action.as_deref())
        .unwrap_or(0);
    behavior.push(enum_row(
        "Right Click Action",
        right_options,
        right_index,
        P::RightAction,
        default.is_some() && element.right_action != default.and_then(|d| d.right_action.clone()),
        "What right-clicking the part asks the client to do.",
    ));
    let right_pick_label = element
        .right_action
        .as_deref()
        .map(|key| action_display_name(data, key))
        .unwrap_or_else(|| "Pick or Make\u{2026}".to_owned());
    behavior.push(
        PropertyRow::ellipsis("Choose Right Click Action", right_pick_label)
            .id(pid(P::ChooseRightAction))
            .description("Pick the right-click action by name with search and description."),
    );
    let double_options: Vec<String> = std::iter::once("(none)".to_owned())
        .chain(
            data.actions
                .keys()
                .map(|key| action_display_name(data, key)),
        )
        .collect();
    let double_index = action_keys
        .iter()
        .position(|key| *key == element.double_action.as_deref())
        .unwrap_or(0);
    behavior.push(enum_row(
        "Double Click Action",
        double_options,
        double_index,
        P::DoubleAction,
        default.is_some() && element.double_action != default.and_then(|d| d.double_action.clone()),
        "What double-clicking the part asks the client to do.",
    ));
    let double_pick_label = element
        .double_action
        .as_deref()
        .map(|key| action_display_name(data, key))
        .unwrap_or_else(|| "Pick or Make\u{2026}".to_owned());
    behavior.push(
        PropertyRow::ellipsis("Choose Double Click Action", double_pick_label)
            .id(pid(P::ChooseDoubleAction))
            .description("Pick the double-click action by name with search and description."),
    );
    let sound_keys: Vec<&str> = data.sounds.keys().map(String::as_str).collect();
    let mut sound_options = vec!["(not set)".to_owned()];
    sound_options.extend(data.sounds.values().map(|sound| {
        if sound.name.trim().is_empty() {
            crate::display::title_case_label(&sound.key.replace(['-', '_'], " "))
        } else {
            sound.name.clone()
        }
    }));
    let sound_selected = element
        .sound
        .as_deref()
        .and_then(|current| sound_keys.iter().position(|key| *key == current))
        .map(|index| index + 1)
        .unwrap_or(0);
    behavior.push(enum_row(
        "Sound",
        sound_options,
        sound_selected,
        P::Sound,
        default.is_some() && element.sound != default.and_then(|d| d.sound.clone()),
        "The sound played when the part is clicked.",
    ));
    let tooltip_text = element
        .tooltip
        .as_ref()
        .map(|tooltip| {
            data.screens
                .get(&tooltip.screen)
                .map(|screen| screen.name.clone())
                .unwrap_or_else(|| tooltip.screen.clone())
        })
        .unwrap_or_else(|| "(none)".to_owned());
    behavior.push(
        PropertyRow::read_only("Tooltip", tooltip_text)
            .id(pid(P::Tooltip))
            .description("The tip shown while the mouse is over the part."),
    );
    let drop_text = if element.drop.is_empty() {
        "(none)".to_owned()
    } else {
        element
            .drop
            .iter()
            .map(|rule| {
                let action = data
                    .actions
                    .get(&rule.action)
                    .map(|action| action.name.clone())
                    .unwrap_or_else(|| rule.action.clone());
                format!("{}: {action}", rule.kind)
            })
            .collect::<Vec<_>>()
            .join("; ")
    };
    behavior.push(
        PropertyRow::read_only("Accept Drop", drop_text)
            .id(pid(P::Drop))
            .description("What may be dropped on the part and what that does."),
    );
    if let Some(follow) = &element.follow {
        behavior.push(
            PropertyRow::read_only("Follows", follow_text(follow))
                .id(pid(P::Follow))
                .description(
                    "What the part moves with, such as the mouse pointer or the map view.",
                ),
        );
    }
    if let Some(clip) = element.clip {
        behavior.push(
            PropertyRow::read_only("Clipped To", rect_text(clip))
                .id(pid(P::Clip))
                .description("The rectangle the part is cut off to."),
        );
    }
    // Kind-specific fields.
    match element.kind {
        ElementKind::Picture => {
            let graphics = graphic_value_names(data);
            let mut options = vec!["(none)".to_owned()];
            options.extend(graphics.iter().map(|(_, name)| name.clone()));
            let selected = element
                .value
                .as_ref()
                .and_then(|key| graphics.iter().position(|(candidate, _)| candidate == key))
                .map(|index| index + 1)
                .unwrap_or(0);
            behavior.push(
                PropertyRow::choice("Picture Value", options, selected)
                    .id(pid(P::Value))
                    .description("The value that picks which picture is shown.")
                    .changed(
                        default.is_some() && element.value != default.and_then(|d| d.value.clone()),
                    ),
            );
        }
        ElementKind::List => {
            let lists = list_value_names(data);
            let mut options = vec!["(none)".to_owned()];
            options.extend(lists.iter().map(|(_, name)| name.clone()));
            let selected = element
                .source
                .as_ref()
                .and_then(|key| lists.iter().position(|(candidate, _)| candidate == key))
                .map(|index| index + 1)
                .unwrap_or(0);
            behavior.push(
                PropertyRow::choice("Items", options, selected)
                    .id(pid(P::Source))
                    .description("The list of rows the list shows.")
                    .changed(
                        default.is_some()
                            && element.source != default.and_then(|d| d.source.clone()),
                    ),
            );
            behavior.push(int_row(
                "Rows",
                element.rows.unwrap_or(0),
                0,
                100,
                P::Rows,
                default.is_some() && element.rows != default.and_then(|d| d.rows),
                "Number of visible rows.",
            ));
            behavior.push(int_row(
                "Columns",
                element.columns.unwrap_or(1),
                1,
                64,
                P::Columns,
                default.is_some() && element.columns != default.and_then(|d| d.columns),
                "Number of columns.",
            ));
            let cell = element.cell.unwrap_or([0, 0]);
            behavior.push(int_row(
                "Cell Width",
                cell[0],
                1,
                2000,
                P::CellWidth,
                default.is_some() && element.cell != default.and_then(|d| d.cell),
                "Width of one row's cell.",
            ));
            behavior.push(int_row(
                "Cell Height",
                cell[1],
                1,
                2000,
                P::CellHeight,
                default.is_some() && element.cell != default.and_then(|d| d.cell),
                "Height of one row's cell.",
            ));
            let flows = [ListFlow::Down, ListFlow::Right, ListFlow::Inventory];
            let flow_options = flows
                .iter()
                .map(|flow| list_flow_name(*flow).to_owned())
                .collect();
            let flow_index = flows
                .iter()
                .position(|flow| *flow == element.flow.unwrap_or(ListFlow::Down))
                .unwrap_or(0);
            behavior.push(enum_row(
                "Flow",
                flow_options,
                flow_index,
                P::Flow,
                default.is_some() && element.flow != default.and_then(|d| d.flow),
                "Whether rows go down, across, or fill an inventory grid.",
            ));
            let places = element
                .places
                .as_ref()
                .map(|places| {
                    places
                        .keys()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .map(|keys| format!("{} entry counts", keys))
                .unwrap_or_else(|| "(none)".to_owned());
            behavior.push(
                PropertyRow::read_only("Places", places)
                    .id(pid(P::Places))
                    .description("Row positions chosen by the number of entries."),
            );
        }
        ElementKind::Scrollbar => {
            let targets: Vec<&str> = screen
                .elements
                .iter()
                .filter(|candidate| {
                    candidate.kind == ElementKind::List || candidate.kind == ElementKind::Label
                })
                .map(|candidate| candidate.id.as_str())
                .collect();
            let mut options = vec!["(none)".to_owned()];
            options.extend(targets.iter().filter_map(|id| {
                screen
                    .elements
                    .iter()
                    .find(|element| element.id == *id)
                    .map(|element| element.name.clone())
            }));
            let target_selected = element
                .target
                .as_ref()
                .and_then(|target| targets.iter().position(|id| *id == target))
                .map(|index| index + 1)
                .unwrap_or(0);
            behavior.push(
                PropertyRow::choice("Scrolls", options, target_selected)
                    .id(pid(P::Target))
                    .description("The list or text the scroll bar moves.")
                    .changed(
                        default.is_some()
                            && element.target != default.and_then(|d| d.target.clone()),
                    ),
            );
            for (label, part, key, default_part) in [
                (
                    "Up Arrow",
                    element.up.as_ref(),
                    P::Up,
                    default.and_then(|d| d.up.as_ref()),
                ),
                (
                    "Down Arrow",
                    element.down.as_ref(),
                    P::Down,
                    default.and_then(|d| d.down.as_ref()),
                ),
                (
                    "Thumb",
                    element.thumb.as_ref(),
                    P::Thumb,
                    default.and_then(|d| d.thumb.as_ref()),
                ),
            ] {
                let summary = part
                    .map(|part| {
                        format!(
                            "{} at {}, {}",
                            sprite_name(data, &part.sprite),
                            part.rect[0],
                            part.rect[1]
                        )
                    })
                    .unwrap_or_else(|| "(none)".to_owned());
                behavior.push(
                    PropertyRow::read_only(label, summary)
                        .id(pid(key))
                        .description("A picture part of the scroll bar.")
                        .changed(part != default_part),
                );
            }
            behavior.push(int_row(
                "Travel",
                element.travel.unwrap_or(0),
                0,
                2000,
                P::Travel,
                default.is_some() && element.travel != default.and_then(|d| d.travel),
                "Pixels the thumb moves along the track.",
            ));
            behavior.push(int_row(
                "Step",
                element.step.unwrap_or(1),
                1,
                1000,
                P::Step,
                default.is_some() && element.step != default.and_then(|d| d.step),
                "Rows moved per click.",
            ));
            behavior.push(int_row(
                "Repeat",
                element.repeat.unwrap_or(0),
                0,
                1000,
                P::Repeat,
                default.is_some() && element.repeat != default.and_then(|d| d.repeat),
                "Ticks between repeats while an arrow is held.",
            ));
            if let Some(offset) = element.offset.as_deref() {
                behavior.push(
                    PropertyRow::read_only("Thumb Offset", value_display_name(data, offset))
                        .id(pid(P::Offset))
                        .description("The value that holds how far the thumb has moved."),
                );
            }
        }
        ElementKind::Slider => {
            behavior.push(text_row(
                "Value",
                element.value.as_deref().unwrap_or(""),
                P::Value,
                default.is_some() && element.value != default.and_then(|d| d.value.clone()),
                "The value the slider sets.",
            ));
            behavior.push(text_row(
                "Minimum",
                &numeric_ref_text(element.min.as_ref()),
                P::Min,
                default.is_some() && element.min != default.and_then(|d| d.min.clone()),
                "Smallest value, or the value name that holds it.",
            ));
            behavior.push(text_row(
                "Maximum",
                &numeric_ref_text(element.max.as_ref()),
                P::Max,
                default.is_some() && element.max != default.and_then(|d| d.max.clone()),
                "Largest value, or the value name that holds it.",
            ));
            behavior.push(
                PropertyRow::read_only(
                    "Knob",
                    element
                        .knob
                        .as_ref()
                        .map(|knob| sprite_name(data, &knob.sprite))
                        .unwrap_or_else(|| "(none)".to_owned()),
                )
                .id(pid(P::Knob))
                .description("The slider's movable thumb picture.")
                .changed(element.knob != default.and_then(|d| d.knob.clone())),
            );
            behavior.push(int_row(
                "Travel",
                element.travel.unwrap_or(0),
                0,
                2000,
                P::Travel,
                default.is_some() && element.travel != default.and_then(|d| d.travel),
                "Pixels the knob moves along the track.",
            ));
        }
        ElementKind::Bar => {
            behavior.push(text_row(
                "Value",
                element.value.as_deref().unwrap_or(""),
                P::Value,
                default.is_some() && element.value != default.and_then(|d| d.value.clone()),
                "The value the bar shows.",
            ));
            behavior.push(text_row(
                "Maximum",
                &numeric_ref_text(element.max.as_ref()),
                P::Max,
                default.is_some() && element.max != default.and_then(|d| d.max.clone()),
                "The value that fills the whole bar.",
            ));
            behavior.push(int_row(
                "Length",
                element.length.unwrap_or(element.rect[2]),
                0,
                2000,
                P::Length,
                default.is_some() && element.length != default.and_then(|d| d.length),
                "Full length of the bar in pixels.",
            ));
            behavior.push(int_row(
                "Segments",
                element.segments.unwrap_or(0),
                0,
                100,
                P::Segments,
                default.is_some() && element.segments != default.and_then(|d| d.segments),
                "Round the fill to this many steps (0 is smooth).",
            ));
            behavior.push(text_row(
                "Direction",
                &numeric_ref_text(element.direction.as_ref()),
                P::Direction,
                default.is_some() && element.direction != default.and_then(|d| d.direction.clone()),
                "Fill direction, or the value name that holds it.",
            ));
        }
        ElementKind::Toggle => {
            behavior.push(text_row(
                "Value",
                element.value.as_deref().unwrap_or(""),
                P::Value,
                default.is_some() && element.value != default.and_then(|d| d.value.clone()),
                "The on/off value the switch changes.",
            ));
        }
        ElementKind::Figure => {
            let figures = figure_value_names(data);
            let mut options = vec!["(none)".to_owned()];
            options.extend(figures.iter().map(|(_, name)| name.clone()));
            let selected = element
                .value
                .as_ref()
                .and_then(|key| figures.iter().position(|(candidate, _)| candidate == key))
                .map(|index| index + 1)
                .unwrap_or(0);
            behavior.push(
                PropertyRow::choice("Figure", options, selected)
                    .id(pid(P::Value))
                    .description("The character or creature drawn here.")
                    .changed(
                        default.is_some() && element.value != default.and_then(|d| d.value.clone()),
                    ),
            );
            behavior.push(text_row(
                "Pose",
                element.pose.as_deref().unwrap_or(""),
                P::Pose,
                default.is_some() && element.pose != default.and_then(|d| d.pose.clone()),
                "Standing, walking, sitting or another pose.",
            ));
        }
        ElementKind::Special => {
            let mut options = vec!["(none)".to_owned()];
            options.extend(
                gui::ALLOWED_SPECIALS
                    .iter()
                    .map(|name| crate::display::title_case_label(&name.replace(['-', '_'], " "))),
            );
            let selected = element
                .special
                .as_deref()
                .and_then(|name| gui::ALLOWED_SPECIALS.iter().position(|item| *item == name))
                .map(|index| index + 1)
                .unwrap_or(0);
            behavior.push(
                PropertyRow::choice("Special", options, selected)
                    .id(pid(P::Special))
                    .description("The drawing rule that needs live game data.")
                    .changed(
                        default.is_some()
                            && element.special != default.and_then(|d| d.special.clone()),
                    ),
            );
            behavior.push(
                PropertyRow::read_only(
                    "Settings",
                    element
                        .settings
                        .as_ref()
                        .map(|settings| format!("{} values", settings.len()))
                        .unwrap_or_else(|| "(none)".to_owned()),
                )
                .id(pid(P::Settings))
                .description("Numbers and words that configure the special drawing rule."),
            );
        }
        _ => {}
    }

    let hint = element.hint.as_deref().unwrap_or("");
    let hint_words = if hint.is_empty() {
        String::new()
    } else {
        let words = super::content::message_words(data, project, hint);
        if words.is_empty() {
            hint.to_owned()
        } else {
            words
        }
    };
    let mut status = vec![text_row(
        "Message",
        &hint_words,
        P::Hint,
        default.is_some() && element.hint != default.and_then(|d| d.hint.clone()),
        "The real status bar words shown while the mouse is over this part; edits the string or message in place.",
    )];
    if let Some(text_key) = super::content::message_text_key(data, hint) {
        status.push(
            PropertyRow::ellipsis(
                "Client String",
                string_source_label(data, project, &text_key),
            )
            .id(pid(P::OpenHintString))
            .description("Open the client string table at the message's line."),
        );
    }

    let mut rows = Vec::new();
    if !place.is_empty() {
        rows.push(category("Place", place));
    }
    if !picture.is_empty() {
        rows.push(category("Picture", picture));
    }
    if !text.is_empty() {
        rows.push(category("Text", text));
    }
    if !click.is_empty() {
        rows.push(category("Click Area", click));
    }
    if !when.is_empty() {
        rows.push(category("When Shown", when));
    }
    if !behavior.is_empty() {
        rows.push(category("Behavior", behavior));
    }
    if !status.is_empty() {
        rows.push(category("Status Bar Message", status));
    }
    rows
}

fn collect_property_values(
    rows: &[PropertyRow],
    out: &mut std::collections::BTreeMap<u32, String>,
) {
    for row in rows {
        if !row.children_rows().is_empty() {
            collect_property_values(row.children_rows(), out);
            continue;
        }
        let id = row.property_id().get();
        if id == 0 {
            continue;
        }
        let comparable = match row.value() {
            bevel::Value::Picture(_) => format!(
                "picture:{}",
                row.description_text().unwrap_or("").to_owned()
            ),
            value => format!("{value:?}"),
        };
        out.insert(id, comparable);
    }
}

/// The leaf property ids whose values differ across the selected parts.
pub fn differing_fields(
    data: &GuiData,
    builtin: &GuiData,
    project: &Project,
    source: Option<&AppBitmapSource>,
    screen_key: &str,
    primary: &str,
    selected: &[String],
) -> Vec<u32> {
    let base_rows = property_rows(data, builtin, project, source, screen_key, Some(primary));
    let mut base = std::collections::BTreeMap::new();
    collect_property_values(&base_rows, &mut base);
    let mut differing = std::collections::BTreeSet::new();
    for other in selected.iter().filter(|other| other.as_str() != primary) {
        let rows = property_rows(data, builtin, project, source, screen_key, Some(other));
        let mut values = std::collections::BTreeMap::new();
        collect_property_values(&rows, &mut values);
        for (id, value) in &base {
            if values.get(id) != Some(value) {
                differing.insert(*id);
            }
        }
    }
    differing.into_iter().collect()
}

/// Reads the value of one property row for reset-to-default actions.
pub fn property_edit(
    key: u32,
    value: PropValue,
    data: &GuiData,
    screen: &Screen,
    element: &Element,
) -> Option<ElementField> {
    macro_rules! text {
        () => {
            value.as_text().map(str::to_owned).unwrap_or_default()
        };
    }
    let pk = |p: P| pid(p).get() == key;
    if pk(P::PartName) {
        return Some(ElementField::Name(text!()));
    }
    if pk(P::Left) || pk(P::Top) || pk(P::Width) || pk(P::Height) {
        let number = value.as_integer()?;
        let mut rect: Rect = element.rect;
        match key {
            k if k == pid(P::Left).get() => rect[0] = number,
            k if k == pid(P::Top).get() => rect[1] = number,
            k if k == pid(P::Width).get() => rect[2] = number.max(1),
            k if k == pid(P::Height).get() => rect[3] = number.max(1),
            _ => {}
        }
        return Some(ElementField::Rect(rect));
    }
    if pk(P::Parent) {
        let index = value.as_index()?;
        let others: Vec<&Element> = screen
            .elements
            .iter()
            .filter(|candidate| candidate.id != element.id)
            .collect();
        return Some(ElementField::Parent(parent_choice_ref(&others, index)?));
    }
    if pk(P::Alpha) {
        let number = value.as_integer()?;
        let clamped = number.clamp(0, 255) as u8;
        return Some(ElementField::Alpha((clamped != 255).then_some(clamped)));
    }
    if pk(P::Tile) {
        return Some(ElementField::Tile(value.as_bool()?));
    }
    if pk(P::Text) {
        return Some(ElementField::Text(Some(text!())));
    }
    if pk(P::Caption) {
        return Some(ElementField::Caption(Some(text!())));
    }
    if pk(P::Style) {
        let index = value.as_index()?;
        if index == 0 {
            return Some(ElementField::Style(None));
        }
        let key = data.theme.styles.keys().nth(index - 1)?.clone();
        return Some(ElementField::Style(Some(key)));
    }
    if pk(P::Underline) {
        return Some(ElementField::Underline(Some(value.as_bool()?)));
    }
    if pk(P::Size) {
        let number = value.as_integer()?;
        return Some(ElementField::Size((number > 0).then_some(number)));
    }
    if pk(P::Align) {
        let index = value.as_index()?;
        return Some(ElementField::Align(Some(
            if element.kind == ElementKind::Picture {
                if index == 1 {
                    Align::Center
                } else {
                    Align::TopLeft
                }
            } else {
                match index {
                    1 => Align::Center,
                    2 => Align::Right,
                    _ => Align::Left,
                }
            },
        )));
    }
    if pk(P::Wrap) {
        let number = value.as_integer()?;
        return Some(ElementField::Wrap((number > 0).then_some(number)));
    }
    if pk(P::LineHeight) {
        let number = value.as_integer()?;
        return Some(ElementField::LineHeight((number > 0).then_some(number)));
    }
    if pk(P::MaxLines) {
        let number = value.as_integer()?;
        return Some(ElementField::MaxLines((number > 0).then_some(number)));
    }
    if pk(P::Value) {
        if element.kind == ElementKind::Picture {
            return Some(ElementField::Value(picture_value_choice(
                data,
                value.as_index()?,
            )?));
        }
        if element.kind == ElementKind::Figure {
            return Some(ElementField::Value(figure_choice(data, value.as_index()?)?));
        }
        let text = text!();
        return Some(ElementField::Value((!text.is_empty()).then_some(text)));
    }
    if pk(P::MaxLength) {
        let number = value.as_integer()?;
        return Some(ElementField::MaxLength((number > 0).then_some(number)));
    }
    if pk(P::Filter) {
        let filter = [
            EditFilter::Any,
            EditFilter::Letters,
            EditFilter::Digits,
            EditFilter::LettersDigits,
            EditFilter::Name,
            EditFilter::Password,
            EditFilter::Email,
            EditFilter::Amount,
        ]
        .get(value.as_index()?)
        .copied()?;
        return Some(ElementField::Filter(
            (filter != EditFilter::Any).then_some(filter),
        ));
    }
    if pk(P::LetterCase) {
        let case = [
            TextCase::AsTyped,
            TextCase::Upper,
            TextCase::Lower,
            TextCase::FirstUpper,
            TextCase::Name,
        ]
        .get(value.as_index()?)
        .copied()?;
        return Some(ElementField::LetterCase(
            (case != TextCase::AsTyped).then_some(case),
        ));
    }
    if pk(P::Password) {
        return Some(ElementField::Password(value.as_bool()?));
    }
    if pk(P::Multiline) {
        return Some(ElementField::Multiline(value.as_bool()?));
    }
    if pk(P::Lines) {
        let number = value.as_integer()?;
        return Some(ElementField::Lines((number > 0).then_some(number)));
    }
    if pk(P::Border) {
        return Some(ElementField::Border(value.as_bool()?));
    }
    if pk(P::Background) {
        return Some(ElementField::Background(value.as_bool()?));
    }
    if pk(P::Strength) {
        return Some(ElementField::Strength(value.as_bool()?));
    }
    if pk(P::Spaces) {
        let spaces = match value.as_index()? {
            1 => gui::Spaces::Single,
            2 => gui::Spaces::None,
            _ => gui::Spaces::Any,
        };
        return Some(ElementField::Spaces(
            (spaces != gui::Spaces::Any).then_some(spaces),
        ));
    }
    if pk(P::Min) {
        return Some(ElementField::Min(parse_numeric_ref(
            value.as_text().unwrap_or(""),
        )));
    }
    if pk(P::Max) {
        return Some(ElementField::Max(parse_numeric_ref(
            value.as_text().unwrap_or(""),
        )));
    }
    if pk(P::Rows) {
        let number = value.as_integer()?;
        return Some(ElementField::Rows((number > 0).then_some(number)));
    }
    if pk(P::Columns) {
        let number = value.as_integer()?;
        return Some(ElementField::Columns((number > 0).then_some(number)));
    }
    if pk(P::CellWidth) || pk(P::CellHeight) {
        let number = value.as_integer()?;
        let mut cell = element
            .cell
            .unwrap_or([element.rect[2].max(1), element.rect[3].max(1)]);
        if pk(P::CellWidth) {
            cell[0] = number.max(1);
        } else {
            cell[1] = number.max(1);
        }
        return Some(ElementField::Cell(Some(cell)));
    }
    if pk(P::Flow) {
        let flow = match value.as_index()? {
            1 => ListFlow::Right,
            2 => ListFlow::Inventory,
            _ => ListFlow::Down,
        };
        return Some(ElementField::Flow((flow != ListFlow::Down).then_some(flow)));
    }
    if pk(P::Travel) {
        let number = value.as_integer()?;
        return Some(ElementField::Travel((number > 0).then_some(number)));
    }
    if pk(P::Step) {
        let number = value.as_integer()?;
        return Some(ElementField::Step((number != 1).then_some(number)));
    }
    if pk(P::Repeat) {
        let number = value.as_integer()?;
        return Some(ElementField::Repeat((number > 0).then_some(number)));
    }
    if pk(P::Length) {
        let number = value.as_integer()?;
        return Some(ElementField::Length(Some(number)));
    }
    if pk(P::Segments) {
        let number = value.as_integer()?;
        return Some(ElementField::Segments((number > 0).then_some(number)));
    }
    if pk(P::HitLeft) || pk(P::HitTop) || pk(P::HitWidth) || pk(P::HitHeight) {
        let number = value.as_integer()?;
        let mut rect = element.hit.unwrap_or(element.rect);
        if pk(P::HitLeft) {
            rect[0] = number;
        } else if pk(P::HitTop) {
            rect[1] = number;
        } else if pk(P::HitWidth) {
            rect[2] = number.max(1);
        } else {
            rect[3] = number.max(1);
        }
        return Some(ElementField::Hit(Some(rect)));
    }
    if pk(P::HoverLeft) || pk(P::HoverTop) || pk(P::HoverWidth) || pk(P::HoverHeight) {
        let number = value.as_integer()?;
        let mut rect = element
            .hover_hit
            .unwrap_or(element.hit.unwrap_or(element.rect));
        if pk(P::HoverLeft) {
            rect[0] = number;
        } else if pk(P::HoverTop) {
            rect[1] = number;
        } else if pk(P::HoverWidth) {
            rect[2] = number.max(1);
        } else {
            rect[3] = number.max(1);
        }
        return Some(ElementField::HoverHit(Some(rect)));
    }
    if pk(P::When) {
        let _ = text!();
        return None;
    }
    if pk(P::Shift) {
        return None;
    }
    if pk(P::Action) || pk(P::RightAction) || pk(P::DoubleAction) {
        let index = value.as_index()?;
        let key = if index == 0 {
            None
        } else {
            data.actions.keys().nth(index - 1).cloned()
        };
        return Some(if pk(P::Action) {
            ElementField::Action(key)
        } else if pk(P::RightAction) {
            ElementField::RightAction(key)
        } else {
            ElementField::DoubleAction(key)
        });
    }
    if pk(P::Sound) {
        let index = value.as_index()?;
        let key = if index == 0 {
            None
        } else {
            data.sounds.keys().nth(index - 1).cloned()
        };
        return Some(ElementField::Sound(key));
    }
    if pk(P::Drag) {
        let index = value.as_index()?;
        let kind = match index {
            1 => Some(DragKind::Window),
            2 => Some(DragKind::Item),
            3 => Some(DragKind::Spell),
            4 => Some(DragKind::Skill),
            5 => Some(DragKind::Scroll),
            6 => Some(DragKind::None),
            _ => None,
        };
        return Some(ElementField::Drag(kind));
    }
    if pk(P::Direction) {
        return Some(ElementField::Direction(parse_numeric_ref(
            value.as_text().unwrap_or(""),
        )));
    }
    if pk(P::Pose) {
        let text = text!();
        return Some(ElementField::Pose((!text.is_empty()).then_some(text)));
    }
    if pk(P::Special) {
        let index = value.as_index()?;
        let name = if index == 0 {
            None
        } else {
            gui::ALLOWED_SPECIALS
                .get(index - 1)
                .map(|name| (*name).to_owned())
        };
        return Some(ElementField::Special(name));
    }
    if pk(P::Hint) {
        let text = text!();
        return Some(ElementField::Hint((!text.is_empty()).then_some(text)));
    }
    if pk(P::State) {
        let index = value.as_index()?;
        if index == 0 {
            return Some(ElementField::State(None));
        }
        let options = state_options(data, element);
        let name = options.get(index - 1)?.clone();
        return Some(ElementField::State(Some(StateRef::Name(name))));
    }
    if pk(P::Frame) {
        let text = text!();
        return Some(ElementField::Frame(parse_numeric_ref(&text)));
    }
    if pk(P::Target) {
        let index = value.as_index()?;
        let options: Vec<&Element> = screen
            .elements
            .iter()
            .filter(|candidate| {
                candidate.kind == ElementKind::List || candidate.kind == ElementKind::Label
            })
            .collect();
        return Some(ElementField::Target(target_choice_ref(&options, index)?));
    }
    None
}

pub fn is_picture_property(id: PropertyId) -> bool {
    id == pid(P::Picture)
}

/// Which text property an id edits, if any ("text", "caption" or "hint").
pub fn text_field_kind(id: PropertyId) -> Option<&'static str> {
    match id.get() {
        x if x == pid(P::Text).get() => Some("text"),
        x if x == pid(P::Caption).get() => Some("caption"),
        x if x == pid(P::Hint).get() => Some("hint"),
        _ => None,
    }
}

/// Which string picker field opens for this id ("text" or "caption").
pub fn pick_string_field(id: PropertyId) -> Option<&'static str> {
    match id.get() {
        x if x == pid(P::PickString).get() => Some("text"),
        x if x == pid(P::PickCaption).get() => Some("caption"),
        _ => None,
    }
}

/// Whether activating this id opens a string table line.
pub fn opens_string_table(id: PropertyId) -> bool {
    id.get() == pid(P::OpenString).get()
        || id.get() == pid(P::OpenCaption).get()
        || id.get() == pid(P::OpenHintString).get()
}

/// Which field's string table an Open in String Table row belongs to.
pub fn open_string_field(id: PropertyId) -> Option<&'static str> {
    match id.get() {
        x if x == pid(P::OpenString).get() => Some("text"),
        x if x == pid(P::OpenCaption).get() => Some("caption"),
        x if x == pid(P::OpenHintString).get() => Some("hint"),
        _ => None,
    }
}

pub fn is_click_area_property(id: PropertyId) -> bool {
    id == pid(P::ClickArea)
}

pub fn is_hover_area_property(id: PropertyId) -> bool {
    id == pid(P::HoverArea)
}

pub fn is_hint_property(id: PropertyId) -> bool {
    id == pid(P::Hint)
}

pub fn is_color_property(id: PropertyId) -> bool {
    id == pid(P::Color) || id == pid(P::TextColor)
}

/// Applies a color row's picked Color back to a model color string.
pub fn color_value(data: &GuiData, color: Color, palette_name: Option<&str>) -> String {
    if let Some(name) = palette_name {
        return name.to_owned();
    }
    if let Some((name, _)) = data
        .theme
        .colors
        .iter()
        .find(|(_, hex)| hex_color(hex) == color)
    {
        return name.clone();
    }
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

/// Extra context needed to resolve enum choices whose options are dynamic.
pub fn parent_choice_ref(elements: &[&Element], index: usize) -> Option<Option<String>> {
    if index == 0 {
        Some(None)
    } else {
        elements
            .get(index - 1)
            .map(|element| Some(element.id.clone()))
    }
}

pub fn target_choice_ref(elements: &[&Element], index: usize) -> Option<Option<String>> {
    if index == 0 {
        Some(None)
    } else {
        elements
            .get(index - 1)
            .map(|element| Some(element.id.clone()))
    }
}

pub fn picture_value_choice(data: &GuiData, index: usize) -> Option<Option<String>> {
    if index == 0 {
        Some(None)
    } else {
        let graphics = graphic_value_names(data);
        graphics.get(index - 1).map(|(key, _)| Some(key.clone()))
    }
}

pub fn figure_choice(data: &GuiData, index: usize) -> Option<Option<String>> {
    if index == 0 {
        Some(None)
    } else {
        let figures = figure_value_names(data);
        figures.get(index - 1).map(|(key, _)| Some(key.clone()))
    }
}

pub fn element_from_builtin_field(
    builtin: &GuiData,
    screen: &str,
    element_id: &str,
    field_key: u32,
) -> Option<ElementField> {
    let default = default_element(builtin, screen, element_id)?;
    let pk = |p: P| pid(p).get() == field_key;
    Some(if pk(P::PartName) {
        ElementField::Name(default.name.clone())
    } else if pk(P::Left) || pk(P::Top) || pk(P::Width) || pk(P::Height) {
        ElementField::Rect(default.rect)
    } else if pk(P::Parent) {
        ElementField::Parent(default.parent.clone())
    } else if pk(P::Picture) {
        ElementField::Sprite(default.sprite.clone())
    } else if pk(P::State) {
        ElementField::State(default.state.clone())
    } else if pk(P::Frame) {
        ElementField::Frame(default.frame.clone())
    } else if pk(P::Alpha) {
        ElementField::Alpha(default.alpha)
    } else if pk(P::Tile) {
        ElementField::Tile(default.tile)
    } else if pk(P::Color) || pk(P::TextColor) {
        ElementField::Color(default.color.clone())
    } else if pk(P::Text) {
        ElementField::Text(default.text.clone())
    } else if pk(P::Caption) {
        ElementField::Caption(default.caption.clone())
    } else if pk(P::Style) {
        ElementField::Style(default.style.clone())
    } else if pk(P::Underline) {
        ElementField::Underline(default.underline)
    } else if pk(P::Size) {
        ElementField::Size(default.size)
    } else if pk(P::Align) {
        ElementField::Align(default.align)
    } else if pk(P::Wrap) {
        ElementField::Wrap(default.wrap)
    } else if pk(P::LineHeight) {
        ElementField::LineHeight(default.line_height)
    } else if pk(P::MaxLines) {
        ElementField::MaxLines(default.max_lines)
    } else if pk(P::Value) {
        ElementField::Value(default.value.clone())
    } else if pk(P::MaxLength) {
        ElementField::MaxLength(default.max_length)
    } else if pk(P::Filter) {
        ElementField::Filter(default.filter)
    } else if pk(P::LetterCase) {
        ElementField::LetterCase(default.letter_case)
    } else if pk(P::Password) {
        ElementField::Password(default.password)
    } else if pk(P::Multiline) {
        ElementField::Multiline(default.multiline)
    } else if pk(P::Lines) {
        ElementField::Lines(default.lines)
    } else if pk(P::Border) {
        ElementField::Border(default.border)
    } else if pk(P::Background) {
        ElementField::Background(default.background)
    } else if pk(P::Strength) {
        ElementField::Strength(default.strength)
    } else if pk(P::Spaces) {
        ElementField::Spaces(default.spaces)
    } else if pk(P::Min) {
        ElementField::Min(default.min.clone())
    } else if pk(P::Max) {
        ElementField::Max(default.max.clone())
    } else if pk(P::Source) {
        ElementField::Source(default.source.clone())
    } else if pk(P::Rows) {
        ElementField::Rows(default.rows)
    } else if pk(P::Columns) {
        ElementField::Columns(default.columns)
    } else if pk(P::CellWidth) || pk(P::CellHeight) {
        ElementField::Cell(default.cell)
    } else if pk(P::Flow) {
        ElementField::Flow(default.flow)
    } else if pk(P::Places) {
        ElementField::Places(default.places.clone())
    } else if pk(P::Target) {
        ElementField::Target(default.target.clone())
    } else if pk(P::Up) {
        ElementField::Up(default.up.clone())
    } else if pk(P::Down) {
        ElementField::Down(default.down.clone())
    } else if pk(P::Thumb) {
        ElementField::Thumb(default.thumb.clone())
    } else if pk(P::Travel) {
        ElementField::Travel(default.travel)
    } else if pk(P::Step) {
        ElementField::Step(default.step)
    } else if pk(P::Repeat) {
        ElementField::Repeat(default.repeat)
    } else if pk(P::Knob) {
        ElementField::Knob(default.knob.clone())
    } else if pk(P::Segments) {
        ElementField::Segments(default.segments)
    } else if pk(P::Length) {
        ElementField::Length(default.length)
    } else if pk(P::Direction) {
        ElementField::Direction(default.direction.clone())
    } else if pk(P::Pose) {
        ElementField::Pose(default.pose.clone())
    } else if pk(P::Special) {
        ElementField::Special(default.special.clone())
    } else if pk(P::Settings) {
        ElementField::Settings(default.settings.clone())
    } else if pk(P::Action) {
        ElementField::Action(default.action.clone())
    } else if pk(P::RightAction) {
        ElementField::RightAction(default.right_action.clone())
    } else if pk(P::DoubleAction) {
        ElementField::DoubleAction(default.double_action.clone())
    } else if pk(P::Sound) {
        ElementField::Sound(default.sound.clone())
    } else if pk(P::Tooltip) {
        ElementField::Tooltip(default.tooltip.clone())
    } else if pk(P::Drag) {
        ElementField::Drag(default.drag)
    } else if pk(P::Drop) {
        ElementField::Drop(default.drop.clone())
    } else if pk(P::When) {
        ElementField::When(default.when.clone())
    } else if pk(P::Shift) {
        ElementField::Shift(default.shift.clone())
    } else if pk(P::Hint) {
        ElementField::Hint(default.hint.clone())
    } else if pk(P::ClickArea) {
        ElementField::Hit(default.hit)
    } else if pk(P::HoverArea) {
        ElementField::HoverHit(default.hover_hit)
    } else if pk(P::HitLeft) || pk(P::HitTop) || pk(P::HitWidth) || pk(P::HitHeight) {
        ElementField::Hit(default.hit)
    } else if pk(P::HoverLeft) || pk(P::HoverTop) || pk(P::HoverWidth) || pk(P::HoverHeight) {
        ElementField::HoverHit(default.hover_hit)
    } else {
        return None;
    })
}
