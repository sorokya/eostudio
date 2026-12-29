//! “Try It” runtime for the GUI data: a headless, wasm-clean interpreter of
//! screens, clicks, edits, scroll bars, sliders, drag and drop, status
//! messages and tooltips (docs/gui/format-effects.md).
//!
//! Time is supplied by the caller as ticks through [`GuiRun::tick`]. The
//! module never reads the clock, never spawns threads and is deterministic
//! for a given input sequence.

use std::collections::BTreeMap;

use super::builtin::builtin;
use super::eval::{
    DrawItem, GuiState, HitResult, evaluate as evaluate_draw, evaluate_with_hits,
    scrollbar_thumb_offset,
};
use super::model::*;
use super::template::render_template;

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
        literal: GuiValue,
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effect {
    pub when: Vec<Condition>,
    pub kind: EffectKind,
}

/// Values and initial state supplied by the caller for a new run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contents {
    /// Open screen keys. They are drawn in layer order regardless of this order.
    pub open: Vec<String>,
    /// Initial pages by screen key (`<screen>.page`).
    pub pages: BTreeMap<String, String>,
    /// Initial scroll rows by screen key (`<screen>.scroll`).
    pub scroll: BTreeMap<String, i64>,
    /// Initial moved window top-left corners by screen key.
    pub places: BTreeMap<String, [i32; 2]>,
    pub values: BTreeMap<String, GuiValue>,
    pub texts: BTreeMap<String, String>,
    pub focus: Option<String>,
    /// Held scrollbar parts, written `"element#up"` or `"element#down"`.
    pub held: Vec<String>,
}

impl Contents {
    /// A content set seeded from the value samples and defaults of `data`.
    pub fn samples(data: &GuiData) -> Self {
        let mut contents = Self::default();
        let state = GuiState::new(data);
        contents.values = state.values;
        contents
    }

    pub fn open(&mut self, screen: impl Into<String>) -> &mut Self {
        self.open.push(screen.into());
        self
    }

    pub fn page(&mut self, screen: impl Into<String>, page: impl Into<String>) -> &mut Self {
        self.pages.insert(screen.into(), page.into());
        self
    }

    pub fn scroll(&mut self, screen: impl Into<String>, row: i64) -> &mut Self {
        self.scroll.insert(screen.into(), row);
        self
    }

    pub fn place(&mut self, screen: impl Into<String>, x: i32, y: i32) -> &mut Self {
        self.places.insert(screen.into(), [x, y]);
        self
    }

    pub fn set(&mut self, key: impl Into<String>, value: impl Into<GuiValue>) -> &mut Self {
        self.values.insert(key.into(), value.into());
        self
    }

    pub fn text(&mut self, key: impl Into<String>, text: impl Into<String>) -> &mut Self {
        self.texts.insert(key.into(), text.into());
        self
    }

    pub fn focus(&mut self, element: impl Into<String>) -> &mut Self {
        self.focus = Some(element.into());
        self
    }

    pub fn held(&mut self, part: impl Into<String>) -> &mut Self {
        self.held.push(part.into());
        self
    }
}

impl From<&str> for GuiValue {
    fn from(value: &str) -> Self {
        GuiValue::Text(value.to_owned())
    }
}

impl From<String> for GuiValue {
    fn from(value: String) -> Self {
        GuiValue::Text(value)
    }
}

impl From<i64> for GuiValue {
    fn from(value: i64) -> Self {
        GuiValue::Number(value)
    }
}

impl From<i32> for GuiValue {
    fn from(value: i32) -> Self {
        GuiValue::Number(i64::from(value))
    }
}

impl From<bool> for GuiValue {
    fn from(value: bool) -> Self {
        GuiValue::Flag(value)
    }
}

/// Mouse button for [`GuiRun::pointer_down`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
}

/// A status bar message currently shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusMessage {
    pub key: Option<String>,
    pub category: Option<String>,
    pub text: String,
    /// Text as drawn after the category prefix (`[ Button ] ...`).
    pub full: String,
    pub hold: bool,
}

/// One event in the log produced by input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEvent {
    Action {
        action: String,
        screen: String,
        element: Option<String>,
        entry: Option<usize>,
    },
    Message {
        key: Option<String>,
        text: String,
        category: Option<String>,
        hold: bool,
    },
    Sound {
        key: String,
        number: Option<u32>,
    },
    Focus {
        element: Option<String>,
    },
    Opened {
        screen: String,
    },
    Closed {
        screen: String,
    },
    Changed {
        key: String,
    },
}

#[derive(Debug, Clone)]
struct HeldArrow {
    screen: String,
    action: String,
    repeat: u32,
    delay: u32,
}

#[derive(Debug, Clone)]
struct WindowDrag {
    screen: String,
    offset: [i32; 2],
}

#[derive(Debug, Clone)]
struct ThumbDrag {
    screen: String,
    element: String,
    grab_dy: i32,
}

#[derive(Debug, Clone)]
struct SliderDrag {
    screen: String,
    element: String,
    grab_dx: i32,
}

#[derive(Debug, Clone)]
struct ItemDrag {
    kind: DragKind,
}

/// The running state of one open set of screens.
pub struct GuiRun {
    data: GuiData,
    state: GuiState,
    effects: BTreeMap<String, Vec<Effect>>,
    window_pos: BTreeMap<String, [i32; 2]>,
    default_rects: BTreeMap<String, Rect>,
    default_layouts: BTreeMap<String, Vec<Rect>>,
    events: Vec<RunEvent>,
    status: Option<StatusMessage>,
    status_ticks: i32,
    status_hold: i32,
    held_arrow: Option<HeldArrow>,
    window_drag: Option<WindowDrag>,
    thumb_drag: Option<ThumbDrag>,
    slider_drag: Option<SliderDrag>,
    item_drag: Option<ItemDrag>,
    active_tooltip: Option<String>,
    tick: u64,
    password: String,
}

const EFFECT_FILES: &[(&str, &str)] = &[
    (
        "effects.menu.toml",
        include_str!("../../presets/gui/effects.menu.toml"),
    ),
    (
        "effects.windows-a.toml",
        include_str!("../../presets/gui/effects.windows-a.toml"),
    ),
    (
        "effects.panels.toml",
        include_str!("../../presets/gui/effects.panels.toml"),
    ),
    (
        "effects.windows-b.toml",
        include_str!("../../presets/gui/effects.windows-b.toml"),
    ),
];

impl GuiRun {
    /// Creates a run for `gui` with the supplied contents. Missing value keys
    /// take their sample or type default from the GUI data.
    pub fn new(gui: &GuiData, contents: Contents) -> Self {
        let contents_held = contents.held.clone();
        let mut state = GuiState::new(gui);
        for (key, value) in contents.values {
            state.values.insert(key, value);
        }
        state.texts = contents.texts;
        state.open_screens = contents.open.clone();
        state.focused = contents.focus;
        let mut window_pos = contents.places;
        for key in &state.open_screens {
            if !window_pos.contains_key(key)
                && let Some(screen) = gui.screens.get(key)
            {
                window_pos.insert(key.clone(), [screen.rect[0], screen.rect[1]]);
            }
        }
        for (screen, page) in contents.pages {
            state
                .values
                .insert(format!("{screen}.page"), GuiValue::Text(page));
        }
        for (screen, row) in contents.scroll {
            state
                .values
                .insert(format!("{screen}.scroll"), GuiValue::Number(row));
        }
        let effects = builtin_effects();
        let mut run = Self {
            data: gui.clone(),
            state,
            effects,
            window_pos,
            default_rects: BTreeMap::new(),
            default_layouts: BTreeMap::new(),
            events: Vec::new(),
            status: None,
            status_ticks: 0,
            status_hold: 0,
            held_arrow: None,
            window_drag: None,
            thumb_drag: None,
            slider_drag: None,
            item_drag: None,
            active_tooltip: None,
            tick: 0,
            password: String::new(),
        };
        run.default_rects = run
            .data
            .screens
            .iter()
            .map(|(key, screen)| (key.clone(), screen.rect))
            .collect();
        run.default_layouts = run
            .data
            .screens
            .iter()
            .map(|(key, screen)| {
                (
                    key.clone(),
                    screen.layouts.iter().map(|layout| layout.rect).collect(),
                )
            })
            .collect();
        let screens = run.data.screens.clone();
        for (key, screen) in screens {
            if let Some(first) = screen.pages.first() {
                let page_key = format!("{key}.page");
                let needs_default = match run.state.values.get(&page_key) {
                    Some(GuiValue::Text(text)) => text.is_empty(),
                    Some(_) => false,
                    None => true,
                };
                if needs_default {
                    run.state
                        .values
                        .insert(page_key, GuiValue::Text(first.clone()));
                }
            }
        }
        // Every open screen starts at its page and scroll defaults.
        let open = run.state.open_screens.clone();
        for key in open {
            run.ensure_screen_defaults(&key);
        }
        for part in &contents_held {
            run.apply_initial_held(part);
        }
        run
    }

    fn apply_initial_held(&mut self, part: &str) {
        let Some((element_id, part_name)) = part.split_once('#') else {
            return;
        };
        let screens = self.sorted_screens();
        for screen_key in screens.into_iter().rev() {
            let Some(screen) = self.data.screens.get(&screen_key) else {
                continue;
            };
            let Some(element) = screen
                .elements
                .iter()
                .find(|element| element.id == element_id && element.kind == ElementKind::Scrollbar)
            else {
                continue;
            };
            let action = match part_name {
                "up" => element.up.as_ref().and_then(|part| part.action.clone()),
                "down" => element.down.as_ref().and_then(|part| part.action.clone()),
                _ => None,
            };
            if let Some(action) = action {
                let repeat = element.repeat.unwrap_or(0).max(0) as u32;
                self.held_arrow = Some(HeldArrow {
                    screen: screen_key,
                    action,
                    repeat,
                    delay: repeat,
                });
                return;
            }
        }
    }

    /// Convenience constructor using the built-in 0.3.29K GUI data.
    pub fn from_builtin(contents: Contents) -> Self {
        Self::new(builtin(), contents)
    }

    pub fn data(&self) -> &GuiData {
        &self.data
    }

    pub fn state(&self) -> &GuiState {
        &self.state
    }

    pub fn events(&self) -> &[RunEvent] {
        &self.events
    }

    pub fn clear_events(&mut self) {
        self.events.clear();
    }

    pub fn set_value(&mut self, key: impl Into<String>, value: impl Into<GuiValue>) {
        self.state.values.insert(key.into(), value.into());
        self.after_state_change();
    }

    pub fn value(&self, key: &str) -> Option<&GuiValue> {
        self.state.values.get(key)
    }

    pub fn is_open(&self, screen: &str) -> bool {
        self.state.open_screens.iter().any(|key| key == screen)
    }

    pub fn open_screens(&self) -> &[String] {
        &self.state.open_screens
    }

    pub fn page(&self, screen: &str) -> Option<String> {
        if let Some(GuiValue::Text(page)) = self.state.values.get(&format!("{screen}.page"))
            && !page.is_empty()
        {
            return Some(page.clone());
        }
        self.data
            .screens
            .get(screen)
            .and_then(|screen| screen.pages.first().cloned())
    }

    pub fn focused(&self) -> Option<&str> {
        self.state.focused.as_deref()
    }

    pub fn hovered(&self) -> Option<&str> {
        self.state.hovered.as_deref()
    }

    pub fn status_message(&self) -> Option<&StatusMessage> {
        self.status.as_ref()
    }

    pub fn active_tooltip(&self) -> Option<&str> {
        self.active_tooltip.as_deref()
    }

    /// The current top-left place of a screen window.
    pub fn screen_place(&self, screen: &str) -> Option<[i32; 2]> {
        if let Some(place) = self.window_pos.get(screen) {
            return Some(*place);
        }
        self.data
            .screens
            .get(screen)
            .map(|screen| [screen.rect[0], screen.rect[1]])
    }

    /// The draw list of every open screen, topmost tooltip included.
    pub fn evaluate(&mut self) -> Vec<DrawItem> {
        self.sync_window_positions();
        let mut pushed = Vec::new();
        if let Some(tip) = &self.active_tooltip
            && !self.state.open_screens.contains(tip)
            && self.data.screens.contains_key(tip)
        {
            self.state.open_screens.push(tip.clone());
            pushed.push(tip.clone());
        }
        let items = evaluate_draw(&self.data, &self.state);
        for key in pushed {
            self.state.open_screens.retain(|screen| screen != &key);
        }
        items
    }

    // ----- Helpers over state -----

    fn ensure_screen_defaults(&mut self, key: &str) {
        let Some(screen) = self.data.screens.get(key) else {
            return;
        };
        let page_key = format!("{key}.page");
        let missing_page = match self.state.values.get(&page_key) {
            Some(GuiValue::Text(text)) if !text.is_empty() => false,
            Some(GuiValue::Number(_)) | Some(GuiValue::Flag(_)) => false,
            _ => true,
        };
        if missing_page && let Some(first) = screen.pages.first() {
            self.state
                .values
                .insert(page_key, GuiValue::Text(first.clone()));
        }
        let scroll_key = format!("{key}.scroll");
        self.state
            .values
            .entry(scroll_key)
            .or_insert(GuiValue::Number(0));
        if !self.window_pos.contains_key(key) {
            self.window_pos
                .insert(key.to_owned(), [screen.rect[0], screen.rect[1]]);
        }
    }

    fn sync_window_positions(&mut self) {
        for (key, screen) in self.data.screens.iter_mut() {
            let Some(place) = self.window_pos.get(key).copied() else {
                continue;
            };
            let base = self.default_rects.get(key).copied().unwrap_or(screen.rect);
            let dx = place[0] - base[0];
            let dy = place[1] - base[1];
            screen.rect[0] = place[0];
            screen.rect[1] = place[1];
            let defaults = self.default_layouts.get(key);
            for (index, layout) in screen.layouts.iter_mut().enumerate() {
                let original = defaults
                    .and_then(|rects| rects.get(index).copied())
                    .unwrap_or(layout.rect);
                layout.rect[0] = original[0] + dx;
                layout.rect[1] = original[1] + dy;
            }
        }
    }

    fn screen_origin(&self, key: &str) -> [i32; 2] {
        let Some(screen) = self.data.screens.get(key) else {
            return [0, 0];
        };
        for layout in &screen.layouts {
            if conditions_hold(&layout.when, &self.state, None) {
                return [layout.rect[0], layout.rect[1]];
            }
        }
        [screen.rect[0], screen.rect[1]]
    }

    fn sorted_screens(&self) -> Vec<String> {
        let mut screens = self.state.open_screens.clone();
        let order: Vec<String> = screens.clone();
        screens.sort_by_key(|key| {
            let layer = self
                .data
                .screens
                .get(key)
                .map(|screen| screen.layer)
                .unwrap_or(i32::MAX);
            let index = order.iter().position(|item| item == key).unwrap_or(0);
            (layer, index)
        });
        screens
    }

    fn resolved_element(&self, _screen_key: &str, element: &Element) -> Option<Element> {
        if !conditions_hold(&element.when, &self.state, None) {
            return None;
        }
        let mut resolved = element.clone();
        for case in &element.cases {
            if conditions_hold(&case.when, &self.state, None) {
                resolved.apply_case(&case.fields);
                break;
            }
        }
        if resolved.hidden {
            return None;
        }
        Some(resolved)
    }

    /// The parent origin of an element in screen coordinates (ignores follow).
    fn parent_origin(&self, screen_key: &str, element: &Element) -> [i32; 2] {
        let base = self.screen_origin(screen_key);
        let Some(parent_id) = &element.parent else {
            return base;
        };
        let Some(screen) = self.data.screens.get(screen_key) else {
            return base;
        };
        let mut chain = Vec::new();
        let mut current = Some(parent_id.clone());
        let mut guard = 0;
        while let Some(id) = current {
            if guard > 32 {
                break;
            }
            guard += 1;
            let Some(parent) = screen.elements.iter().find(|item| item.id == id) else {
                break;
            };
            let resolved = self
                .resolved_element(screen_key, parent)
                .unwrap_or_else(|| parent.clone());
            chain.push((resolved.rect[0], resolved.rect[1]));
            current = parent.parent.clone();
        }
        let mut origin = base;
        for (x, y) in chain.into_iter().rev() {
            origin[0] += x;
            origin[1] += y;
        }
        origin
    }

    fn shift_for(&self, element: &Element) -> (i32, i32) {
        let mut x = 0i64;
        let mut y = 0i64;
        for rule in &element.shift {
            let value = self.lookup_number(&rule.value).unwrap_or(rule.from);
            x += (value - rule.from).saturating_mul(rule.x);
            y += (value - rule.from).saturating_mul(rule.y);
        }
        (x as i32, y as i32)
    }

    /// Effective absolute rectangle of an evaluated hit area. `eval` leaves the
    /// element offset out of areas without their own `hit` rect; correct it here
    /// and apply `hover_hit` for hover tests.
    fn hit_rect_for(&self, screen_key: &str, area: &super::eval::HitArea, for_hover: bool) -> Rect {
        let Some(screen) = self.data.screens.get(screen_key) else {
            return area.rect;
        };
        let Some(element) = screen.elements.iter().find(|e| e.id == area.element) else {
            return area.rect;
        };
        let resolved = self
            .resolved_element(screen_key, element)
            .unwrap_or_else(|| element.clone());
        if area.shape.is_some() || area.part.is_some() {
            return area.rect;
        }
        let parent = self.parent_origin(screen_key, element);
        let (sx, sy) = self.shift_for(&resolved);
        if for_hover && let Some(hover_hit) = resolved.hover_hit {
            return [
                parent[0] + hover_hit[0],
                parent[1] + hover_hit[1],
                hover_hit[2],
                hover_hit[3],
            ];
        }
        if resolved.hit.is_none() {
            return [
                parent[0] + resolved.rect[0] + sx,
                parent[1] + resolved.rect[1] + sy,
                resolved.rect[2],
                resolved.rect[3],
            ];
        }
        area.rect
    }

    fn lookup_value(&self, key: &str) -> Option<GuiValue> {
        if let Some(value) = self.state.values.get(key) {
            return Some(value.clone());
        }
        let mut search_end = key.len();
        while let Some(dot) = key[..search_end].rfind('.') {
            let prefix = &key[..dot];
            let field = &key[dot + 1..];
            if let Some(GuiValue::Map(map)) = self.state.values.get(prefix)
                && let Some(value) = map.get(field)
            {
                return Some(value.clone());
            }
            search_end = dot;
        }
        None
    }

    fn lookup_text(&self, key: &str) -> String {
        match self.lookup_value(key) {
            Some(GuiValue::Text(text)) => text,
            Some(GuiValue::Number(number)) => number.to_string(),
            Some(GuiValue::Flag(flag)) => flag.to_string(),
            _ => String::new(),
        }
    }

    fn lookup_number(&self, key: &str) -> Option<i64> {
        match self.lookup_value(key) {
            Some(GuiValue::Number(number)) => Some(number),
            Some(GuiValue::Text(text)) => text.trim().parse().ok(),
            Some(GuiValue::Flag(flag)) => Some(i64::from(flag)),
            _ => None,
        }
    }

    // ----- Hit testing -----

    fn hit_at_mut(&mut self, x: i32, y: i32, for_hover: bool) -> Option<HitResult> {
        self.sync_window_positions();
        let screens = self.sorted_screens();
        for screen_key in screens.into_iter().rev() {
            if !self.data.screens.contains_key(&screen_key) {
                continue;
            }
            let saved = std::mem::replace(&mut self.state.open_screens, vec![screen_key.clone()]);
            let evaluation = evaluate_with_hits(&self.data, &self.state);
            self.state.open_screens = saved;
            for area in evaluation.hits.iter().rev() {
                let rect = self.hit_rect_for(&screen_key, area, for_hover);
                let inside = if let Some(shape) = &area.shape {
                    point_in_polygon(x, y, shape)
                } else {
                    x >= rect[0] && y >= rect[1] && x < rect[0] + rect[2] && y < rect[1] + rect[3]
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
                        rect,
                    });
                }
            }
        }
        None
    }

    fn hover_id(&self, hit: &HitResult) -> String {
        match hit.part.as_deref() {
            Some("entry") => format!("{}#{}", hit.element, hit.list_entry.unwrap_or_default()),
            Some("up") | Some("down") | Some("thumb") => {
                format!(
                    "{}#{}",
                    hit.element,
                    hit.part.as_deref().unwrap_or_default()
                )
            }
            _ => hit.element.clone(),
        }
    }

    // ----- Input -----

    pub fn pointer_move(&mut self, x: i32, y: i32) -> Vec<RunEvent> {
        let mut events = Vec::new();
        self.state.pointer = Some([x, y]);
        if self.handle_drag_move(x, y, &mut events) {
            self.record(&events);
            return events;
        }
        let hover = self.hit_at_mut(x, y, true);
        let new_id = hover.as_ref().map(|hit| self.hover_id(hit));
        let changed = new_id != self.state.hovered;
        let none_hover = new_id.is_none();
        self.state.hovered = new_id;
        self.state.hovers.clear();
        self.state.pressed = None;
        if changed && let Some(hit) = &hover {
            if let Some(hint) = &hit.hint {
                self.show_message_with_body(
                    Some(hint.clone()),
                    hit.status_message.clone().unwrap_or_default(),
                    &mut events,
                );
            }
            self.active_tooltip = hit.tooltip.as_ref().and_then(|tooltip| {
                if self.data.screens.contains_key(&tooltip.screen) {
                    Some(tooltip.screen.clone())
                } else {
                    None
                }
            });
            if let Some(tooltip) = &hit.tooltip
                && self.data.screens.contains_key(&tooltip.screen)
            {
                self.position_tooltip(tooltip, x, y, hit);
            }
        } else if none_hover {
            self.active_tooltip = None;
        }
        self.record(&events);
        events
    }

    fn position_tooltip(&mut self, tooltip: &TooltipRef, _x: i32, _y: i32, _hit: &HitResult) {
        // Tooltip screens position themselves through their `shift` values and
        // `follow` rules. The caller supplies the anchor values (for example
        // item_tooltip.left/top); `at` and `flip` describe the client's anchor
        // and flip edge for the data, which the editor shows and annotates.
        let _ = tooltip;
    }

    pub fn pointer_down(&mut self, x: i32, y: i32, button: MouseButton) -> Vec<RunEvent> {
        let mut events = Vec::new();
        self.state.pointer = Some([x, y]);
        let Some(hit) = self.hit_at_mut(x, y, false) else {
            self.state.pressed = None;
            self.record(&events);
            return events;
        };
        let hover_id = self.hover_id(&hit);
        self.state.pressed = Some(hover_id.clone());
        // Find the screen owning the hit for effects defaults.
        let screen_key = self.screen_of_element(&hit.element).unwrap_or_default();
        let is_edit = self
            .data
            .screens
            .get(&screen_key)
            .and_then(|screen| screen.elements.iter().find(|e| e.id == hit.element))
            .is_some_and(|element| element.kind == ElementKind::Edit);

        if button == MouseButton::Right {
            if is_edit {
                return events;
            }
            let action = hit.right_action.clone().or_else(|| hit.action.clone());
            if let Some(sound) = &hit.sound {
                self.emit_sound(sound, &mut events);
            }
            if let Some(action) = action {
                self.fire_action(
                    &action,
                    &screen_key,
                    &hit.element,
                    hit.list_entry,
                    None,
                    &mut events,
                );
            } else if let Some(drag) = hit.drag
                && matches!(drag, DragKind::Item | DragKind::Spell | DragKind::Skill)
            {
                self.item_drag = Some(ItemDrag { kind: drag });
            }
            self.record(&events);
            return events;
        }

        if is_edit {
            self.state.focused = Some(hit.element.clone());
            events.push(RunEvent::Focus {
                element: Some(hit.element.clone()),
            });
            self.record(&events);
            return events;
        }

        // Scrollbar thumb drag.
        if hit.part.as_deref() == Some("thumb")
            && let Some(thumb) = self.start_thumb_drag(&screen_key, &hit)
        {
            self.thumb_drag = Some(thumb);
            if let Some(action) = &hit.action {
                self.fire_action(
                    action,
                    &screen_key,
                    &hit.element,
                    hit.list_entry,
                    None,
                    &mut events,
                );
            }
            self.record(&events);
            return events;
        }

        // Slider knob drag.
        if hit.part.as_deref() == Some("knob") && self.start_slider_drag(&screen_key, &hit) {
            self.record(&events);
            return events;
        }

        // Scrollbar arrow: fire now and start repeating.
        if matches!(hit.part.as_deref(), Some("up") | Some("down")) {
            if let Some(action) = hit.action.clone() {
                if let Some(sound) = &hit.sound {
                    self.emit_sound(sound, &mut events);
                }
                self.fire_action(
                    &action,
                    &screen_key,
                    &hit.element,
                    hit.list_entry,
                    None,
                    &mut events,
                );
                if let Some(repeat) = self.scrollbar_repeat(&screen_key, &hit.element)
                    && repeat > 0
                {
                    self.held_arrow = Some(HeldArrow {
                        screen: screen_key.clone(),
                        action,
                        repeat,
                        delay: repeat,
                    });
                }
            }
            self.record(&events);
            return events;
        }

        // Element action, drag and window drag can coexist as in the client.
        if let Some(sound) = &hit.sound {
            self.emit_sound(sound, &mut events);
        }
        if hit.drag == Some(DragKind::Window) {
            let origin = self.screen_origin(&screen_key);
            self.window_drag = Some(WindowDrag {
                screen: screen_key.clone(),
                offset: [x - origin[0], y - origin[1]],
            });
        }
        if let Some(drag) = hit.drag
            && matches!(drag, DragKind::Item | DragKind::Spell | DragKind::Skill)
        {
            self.item_drag = Some(ItemDrag { kind: drag });
        }
        if let Some(action) = hit.action.clone() {
            let item = hit
                .list_entry
                .and_then(|entry| self.list_entry_map(&screen_key, &hit.element, entry));
            self.fire_action(
                &action,
                &screen_key,
                &hit.element,
                hit.list_entry,
                item.as_ref(),
                &mut events,
            );
        }
        if !hit.drop.is_empty() && self.item_drag.is_none() {
            // A drop area is only active while something is dragged; nothing to do.
        }
        self.record(&events);
        events
    }

    pub fn pointer_up(&mut self, x: i32, y: i32) -> Vec<RunEvent> {
        let mut events = Vec::new();
        self.state.pointer = Some([x, y]);
        self.state.pressed = None;
        self.window_drag = None;
        self.thumb_drag = None;
        self.slider_drag = None;
        self.held_arrow = None;
        if let Some(drag) = self.item_drag.take()
            && let Some(hit) = self.hit_at_mut(x, y, false)
        {
            let screen_key = self.screen_of_element(&hit.element).unwrap_or_default();
            let accepted = hit.drop.iter().any(|rule| match drag.kind {
                DragKind::Item => rule.kind == "item" || rule.kind == "gold",
                DragKind::Spell => rule.kind == "spell",
                DragKind::Skill => rule.kind == "skill",
                _ => false,
            });
            if accepted
                && let Some(rule) = hit.drop.iter().find(|rule| match drag.kind {
                    DragKind::Item => rule.kind == "item" || rule.kind == "gold",
                    DragKind::Spell => rule.kind == "spell",
                    DragKind::Skill => rule.kind == "skill",
                    _ => false,
                })
            {
                self.fire_action(
                    &rule.action.clone(),
                    &screen_key,
                    &hit.element,
                    hit.list_entry,
                    None,
                    &mut events,
                );
            }
        }
        self.record(&events);
        events
    }

    pub fn click(&mut self, x: i32, y: i32) -> Vec<RunEvent> {
        let mut events = self.pointer_move(x, y);
        events.extend(self.pointer_down(x, y, MouseButton::Left));
        events.extend(self.pointer_up(x, y));
        events
    }

    pub fn right_click(&mut self, x: i32, y: i32) -> Vec<RunEvent> {
        let mut events = self.pointer_move(x, y);
        events.extend(self.pointer_down(x, y, MouseButton::Right));
        events.extend(self.pointer_up(x, y));
        events
    }

    pub fn double_click(&mut self, x: i32, y: i32) -> Vec<RunEvent> {
        let mut events = self.pointer_move(x, y);
        let hit = self.hit_at_mut(x, y, false);
        if let Some(hit) = hit {
            let screen_key = self.screen_of_element(&hit.element).unwrap_or_default();
            let action = hit.double_action.clone().or_else(|| hit.action.clone());
            if let Some(sound) = &hit.sound {
                self.emit_sound(sound, &mut events);
            }
            if let Some(action) = action {
                self.fire_action(
                    &action,
                    &screen_key,
                    &hit.element,
                    hit.list_entry,
                    None,
                    &mut events,
                );
            }
        }
        self.record(&events);
        events
    }

    pub fn wheel(&mut self, x: i32, y: i32, delta: i32) -> Vec<RunEvent> {
        let mut events = Vec::new();
        self.state.pointer = Some([x, y]);
        if delta == 0 {
            return events;
        }
        // A hovered tooltip scrolls its own lines before the panel below.
        let mut candidates = Vec::new();
        if let Some(tip) = &self.active_tooltip {
            candidates.push(tip.clone());
        }
        candidates.extend(self.sorted_screens().into_iter().rev());
        for screen_key in candidates {
            if is_no_wheel_screen(&screen_key) && Some(&screen_key) != self.active_tooltip.as_ref()
            {
                continue;
            }
            let Some(screen) = self.data.screens.get(&screen_key) else {
                continue;
            };
            if !conditions_hold(&screen.when, &self.state, None) {
                continue;
            }
            let origin = self.screen_origin(&screen_key);
            let width = screen.rect[2].max(1);
            let height = screen.rect[3].max(1);
            let in_screen =
                x >= origin[0] && y >= origin[1] && x < origin[0] + width && y < origin[1] + height;
            let scrollbar_target = screen
                .elements
                .iter()
                .find(|element| element.kind == ElementKind::Scrollbar)
                .and_then(|element| element.target.clone());
            let list = scrollbar_target
                .as_deref()
                .and_then(|target| screen.elements.iter().find(|element| element.id == target))
                .or_else(|| {
                    screen
                        .elements
                        .iter()
                        .find(|element| element.kind == ElementKind::List)
                });
            let Some(list) = list.cloned() else {
                continue;
            };
            // Tooltips are small popups; their own rectangle can be broader
            // than the lines, so accept the pointer anywhere in the popup.
            if !in_screen {
                continue;
            }
            self.scroll_list_by(&screen_key, &list, delta);
            self.after_state_change();
            events.push(RunEvent::Changed {
                key: format!("{screen_key}.scroll"),
            });
            break;
        }
        self.record(&events);
        events
    }

    pub fn key(&mut self, key: &str) -> Vec<RunEvent> {
        let mut events = Vec::new();
        let lowered = key.to_ascii_lowercase();
        match lowered.as_str() {
            "tab" | "shift+tab" => {
                let backwards = lowered.starts_with("shift");
                self.focus_next_edit(backwards, &mut events);
            }
            "enter" | "return" => {
                if let Some(element) = self.focused_edit_resolved() {
                    if element.multiline {
                        self.append_text_to_edit(&element, "\n", &mut events);
                    } else if self.topmost_is_message_box() {
                        self.press_message_close(&mut events);
                    }
                } else if self.topmost_is_message_box() {
                    self.press_message_close(&mut events);
                }
            }
            "escape" | "esc" => {
                if let Some(element) = self.focused_edit_resolved() {
                    let value = self.lookup_text(element.value.as_deref().unwrap_or(""));
                    if !value.is_empty() {
                        // ClearFocusedText: numeric amount boxes reset to their
                        // minimum value, other edits clear to empty.
                        let replacement = if element.filter == Some(EditFilter::Amount) {
                            match &element.min {
                                Some(NumericRef::Fixed(number)) => number.to_string(),
                                Some(NumericRef::Value(key)) => self
                                    .lookup_number(key)
                                    .map(|number| number.to_string())
                                    .unwrap_or_else(|| "1".to_owned()),
                                None => "1".to_owned(),
                            }
                        } else {
                            String::new()
                        };
                        self.set_edit_text(&element, &replacement, &mut events);
                    } else {
                        self.close_topmost_window(&mut events);
                    }
                } else {
                    self.close_topmost_window(&mut events);
                }
            }
            "backspace" => {
                if let Some(element) = self.focused_edit_resolved() {
                    let key = element.value.clone().unwrap_or_default();
                    let text = self.lookup_text(&key);
                    let mut chars: Vec<char> = text.chars().collect();
                    chars.pop();
                    let next: String = chars.into_iter().collect();
                    self.set_edit_text(&element, &next, &mut events);
                }
            }
            _ => {}
        }
        self.record(&events);
        events
    }

    pub fn text(&mut self, input: &str) -> Vec<RunEvent> {
        let mut events = Vec::new();
        if let Some(element) = self.focused_edit_resolved() {
            self.append_text_to_edit(&element, input, &mut events);
        } else if let Some(top) = self.topmost_screen()
            && top == "password-grid"
            && input
                .chars()
                .any(|ch| matches!(ch, '0' | '1' | '3' | '5' | '7' | '9' | 'A'..='Z'))
        {
            // Sys_keyboard.cpp:316-440: typing one of these keys on the
            // password grid opens the information picture box.
            self.fire_action(
                "menu.password-grid-info",
                "password-grid",
                "keypad-info",
                None,
                None,
                &mut events,
            );
        }
        self.record(&events);
        events
    }

    pub fn tick(&mut self) -> Vec<RunEvent> {
        let mut events = Vec::new();
        self.tick += 1;
        if self.status_hold > 0 {
            self.status_hold -= 1;
        }
        if self.status_ticks > 0 {
            self.status_ticks -= 1;
            if self.status_ticks == 0 {
                self.status = None;
                self.state.values.insert(
                    "main.status_message_visible".to_owned(),
                    GuiValue::Flag(false),
                );
                self.state
                    .values
                    .insert("main.status_line".to_owned(), GuiValue::Text(String::new()));
            }
        }
        if let Some(held) = self.held_arrow.clone() {
            if held.delay > 0 {
                if let Some(state) = self.held_arrow.as_mut() {
                    state.delay -= 1;
                }
            } else {
                let screen = held.screen.clone();
                let action = held.action.clone();
                self.fire_action(&action, &screen, "", None, None, &mut events);
                let _ = held.repeat;
            }
        }
        self.record(&events);
        events
    }

    /// Runs a small list of test steps like `"click shop.close"`.
    pub fn script(&mut self, steps: &[&str]) -> Vec<RunEvent> {
        let mut events = Vec::new();
        for step in steps {
            events.extend(self.script_step(step));
        }
        events
    }

    fn script_step(&mut self, step: &str) -> Vec<RunEvent> {
        let trimmed = step.trim();
        let (command, rest) = trimmed
            .split_once(char::is_whitespace)
            .map(|(a, b)| (a, b.trim()))
            .unwrap_or((trimmed, ""));
        match command {
            "click" => {
                if let Some((x, y)) = self.target_point(rest) {
                    self.click(x, y)
                } else {
                    Vec::new()
                }
            }
            "right-click" | "right_click" => {
                if let Some((x, y)) = self.target_point(rest) {
                    self.right_click(x, y)
                } else {
                    Vec::new()
                }
            }
            "double-click" | "double_click" => {
                if let Some((x, y)) = self.target_point(rest) {
                    self.double_click(x, y)
                } else {
                    Vec::new()
                }
            }
            "hover" => {
                if let Some((x, y)) = self.target_point(rest) {
                    self.pointer_move(x, y)
                } else {
                    Vec::new()
                }
            }
            "move" => {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if parts.len() >= 2
                    && let (Ok(x), Ok(y)) = (parts[0].parse(), parts[1].parse())
                {
                    self.pointer_move(x, y)
                } else {
                    Vec::new()
                }
            }
            "wheel" => {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if parts.len() >= 3
                    && let (Ok(x), Ok(y), Ok(delta)) =
                        (parts[0].parse(), parts[1].parse(), parts[2].parse())
                {
                    self.wheel(x, y, delta)
                } else if parts.len() == 1 && matches!(parts[0], "up" | "down") {
                    let delta = if parts[0] == "up" { -1 } else { 1 };
                    let [x, y] = self.state.pointer.unwrap_or([320, 240]);
                    self.wheel(x, y, delta)
                } else {
                    Vec::new()
                }
            }
            "key" => self.key(rest),
            "type" => self.text(rest),
            "tick" => {
                let count = rest.parse::<usize>().unwrap_or(1);
                let mut events = Vec::new();
                for _ in 0..count {
                    events.extend(self.tick());
                }
                events
            }
            "set" => {
                if let Some((key, value)) = rest.split_once(char::is_whitespace) {
                    let key = key.trim();
                    let value = value.trim();
                    let parsed = if let Ok(number) = value.parse::<i64>() {
                        GuiValue::Number(number)
                    } else if value == "true" {
                        GuiValue::Flag(true)
                    } else if value == "false" {
                        GuiValue::Flag(false)
                    } else {
                        GuiValue::Text(value.trim_matches('"').to_owned())
                    };
                    self.set_value(key, parsed);
                }
                Vec::new()
            }
            "open" => {
                let mut events = Vec::new();
                self.open_screen(rest, None, &mut events);
                self.record(&events);
                events
            }
            "close" => {
                let mut events = Vec::new();
                self.close_screen(rest, &mut events);
                self.record(&events);
                events
            }
            "page" => {
                let mut parts = rest.split_whitespace();
                if let (Some(screen), Some(page)) = (parts.next(), parts.next()) {
                    self.state
                        .values
                        .insert(format!("{screen}.page"), GuiValue::Text(page.to_owned()));
                    self.after_state_change();
                }
                Vec::new()
            }
            "focus" => {
                self.state.focused = Some(rest.to_owned());
                vec![RunEvent::Focus {
                    element: Some(rest.to_owned()),
                }]
            }
            _ => Vec::new(),
        }
    }

    fn target_point(&mut self, target: &str) -> Option<(i32, i32)> {
        self.sync_window_positions();
        let (name, entry_filter) = match target.split_once('#') {
            Some((name, index)) => (name, index.parse::<usize>().ok()),
            None => (target, None),
        };
        let screens = self.sorted_screens();
        for screen_key in screens.into_iter().rev() {
            if !self.data.screens.contains_key(&screen_key) {
                continue;
            }
            let saved = std::mem::replace(&mut self.state.open_screens, vec![screen_key.clone()]);
            let evaluation = evaluate_with_hits(&self.data, &self.state);
            self.state.open_screens = saved;
            for area in &evaluation.hits {
                let matches = area.action.as_deref() == Some(name) || area.element == name;
                if !matches {
                    continue;
                }
                if let Some(entry) = entry_filter
                    && area.list_entry != Some(entry)
                {
                    continue;
                }
                let rect = self.hit_rect_for(&screen_key, area, false);
                if rect[2] <= 0 || rect[3] <= 0 {
                    continue;
                }
                return Some((rect[0] + rect[2] / 2, rect[1] + rect[3] / 2));
            }
        }
        None
    }

    // ----- Actions and effects -----

    fn fire_action(
        &mut self,
        action: &str,
        source_screen: &str,
        element: &str,
        entry: Option<usize>,
        item: Option<&BTreeMap<String, GuiValue>>,
        events: &mut Vec<RunEvent>,
    ) {
        events.push(RunEvent::Action {
            action: action.to_owned(),
            screen: source_screen.to_owned(),
            element: if element.is_empty() {
                None
            } else {
                Some(element.to_owned())
            },
            entry,
        });
        if source_screen == "password-grid" {
            self.password_grid_action(action, events);
        }
        self.menu_choice_action(action, element, events);
        let effects = self.effects.get(action).cloned().unwrap_or_default();
        // All conditions of one action test the state before any of its
        // effects run, so mutually exclusive branches cannot fire together.
        let effects: Vec<Effect> = effects
            .into_iter()
            .filter(|effect| conditions_hold(&effect.when, &self.state, item))
            .collect();
        for effect in effects {
            match effect.kind {
                EffectKind::Open { screen, page } => {
                    self.open_screen(&screen, page.as_deref(), events);
                }
                EffectKind::Close { screen } => {
                    let target = screen.unwrap_or_else(|| source_screen.to_owned());
                    self.close_screen(&target, events);
                }
                EffectKind::Page { screen, page } => {
                    self.state
                        .values
                        .insert(format!("{screen}.page"), GuiValue::Text(page.clone()));
                    events.push(RunEvent::Changed {
                        key: format!("{screen}.page"),
                    });
                }
                EffectKind::Set { value, literal } => {
                    self.state.values.insert(value.clone(), literal);
                    events.push(RunEvent::Changed { key: value });
                }
                EffectKind::Toggle { value } => {
                    let next = match self.lookup_value(&value) {
                        Some(GuiValue::Flag(flag)) => GuiValue::Flag(!flag),
                        Some(GuiValue::Number(number)) => {
                            GuiValue::Number(if number == 0 { 1 } else { 0 })
                        }
                        _ => GuiValue::Flag(true),
                    };
                    self.state.values.insert(value.clone(), next);
                    events.push(RunEvent::Changed { key: value });
                }
                EffectKind::Step {
                    value,
                    by,
                    min,
                    max,
                    wrap,
                } => {
                    let current = self.lookup_number(&value).unwrap_or_min(min);
                    let mut next = current.saturating_add(by);
                    if wrap
                        && let (Some(min), Some(max)) = (min, max)
                        && max >= min
                    {
                        let range = max - min + 1;
                        next = min + (next - min).rem_euclid(range);
                    } else {
                        if let Some(min) = min {
                            next = next.max(min);
                        }
                        if let Some(max) = max {
                            next = next.min(max);
                        }
                    }
                    self.state
                        .values
                        .insert(value.clone(), GuiValue::Number(next));
                    events.push(RunEvent::Changed { key: value });
                }
                EffectKind::Focus { element } => {
                    self.state.focused = element.clone();
                    events.push(RunEvent::Focus { element });
                }
                EffectKind::Message { message } => {
                    self.show_message_key(&message, events);
                }
                EffectKind::Sound { sound } => {
                    self.emit_sound(&sound, events);
                }
                EffectKind::Select { list } => {
                    if let Some(entry) = entry {
                        self.select_entry(&list, entry, events);
                    }
                }
            }
        }
        self.after_state_change();
    }

    fn open_screen(&mut self, screen_key: &str, page: Option<&str>, events: &mut Vec<RunEvent>) {
        let Some(screen) = self.data.screens.get(screen_key).cloned() else {
            return;
        };
        for close in &screen.closes {
            if self.state.open_screens.contains(close) {
                self.close_screen(close, events);
            }
        }
        let already = self.state.open_screens.iter().any(|key| key == screen_key);
        if !already {
            self.state.open_screens.push(screen_key.to_owned());
            self.ensure_screen_defaults(screen_key);
            events.push(RunEvent::Opened {
                screen: screen_key.to_owned(),
            });
        }
        if let Some(page) = page {
            self.state.values.insert(
                format!("{screen_key}.page"),
                GuiValue::Text(page.to_owned()),
            );
        }
    }

    fn close_screen(&mut self, screen_key: &str, events: &mut Vec<RunEvent>) {
        if let Some(index) = self
            .state
            .open_screens
            .iter()
            .position(|key| key == screen_key)
        {
            self.state.open_screens.remove(index);
            events.push(RunEvent::Closed {
                screen: screen_key.to_owned(),
            });
            if self.active_tooltip.as_deref() == Some(screen_key) {
                self.active_tooltip = None;
            }
            if let Some(focused) = self.state.focused.clone()
                && !self.element_is_visible(&focused)
            {
                self.state.focused = None;
                events.push(RunEvent::Focus { element: None });
            }
        }
    }

    fn element_is_visible(&self, element_id: &str) -> bool {
        for screen_key in &self.state.open_screens {
            if let Some(screen) = self.data.screens.get(screen_key)
                && let Some(element) = screen.elements.iter().find(|e| e.id == element_id)
                && self.resolved_element(screen_key, element).is_some()
            {
                return true;
            }
        }
        false
    }

    fn select_entry(&mut self, list: &str, entry: usize, events: &mut Vec<RunEvent>) {
        let mut source = None;
        for screen_key in &self.state.open_screens {
            if let Some(screen) = self.data.screens.get(screen_key)
                && let Some(element) = screen.elements.iter().find(|element| {
                    element.kind == ElementKind::List
                        && (element.id == list || element.source.as_deref() == Some(list))
                })
            {
                source = element.source.clone();
                break;
            }
        }
        let Some(source) = source.or_else(|| Some(list.to_owned())) else {
            return;
        };
        let Some(GuiValue::List(rows)) = self.state.values.get_mut(&source) else {
            return;
        };
        for (index, row) in rows.iter_mut().enumerate() {
            if let GuiValue::Map(map) = row {
                map.insert("item.selected".to_owned(), GuiValue::Flag(index == entry));
            }
        }
        events.push(RunEvent::Changed { key: source });
    }

    // ----- Status messages -----

    fn show_message_key(&mut self, key: &str, events: &mut Vec<RunEvent>) {
        let Some(def) = self.data.messages.messages.get(key).cloned() else {
            events.push(RunEvent::Message {
                key: Some(key.to_owned()),
                text: key.to_owned(),
                category: None,
                hold: false,
            });
            return;
        };
        if self.status_hold > 0 {
            return;
        }
        let text = render_template(&def.text, |name| self.lookup_value(name), &self.state.texts);
        let category = def
            .category
            .as_ref()
            .and_then(|category| self.data.messages.categories.get(category))
            .map(|category| {
                render_template(
                    &category.label,
                    |name| self.lookup_value(name),
                    &self.state.texts,
                )
            });
        self.show_rendered(Some(key.to_owned()), text, category, def.hold, events);
    }

    fn show_message_with_body(
        &mut self,
        key: Option<String>,
        body: String,
        events: &mut Vec<RunEvent>,
    ) {
        if self.status_hold > 0 {
            return;
        }
        let (category, hold) = key
            .as_ref()
            .and_then(|key| self.data.messages.messages.get(key))
            .map(|def| {
                let category = def.category.as_ref().and_then(|category| {
                    self.data.messages.categories.get(category).map(|category| {
                        render_template(
                            &category.label,
                            |name| self.lookup_value(name),
                            &self.state.texts,
                        )
                    })
                });
                (category, def.hold)
            })
            .unwrap_or((None, false));
        self.show_rendered(key, body, category, hold, events);
    }

    fn show_rendered(
        &mut self,
        key: Option<String>,
        text: String,
        category: Option<String>,
        hold: bool,
        events: &mut Vec<RunEvent>,
    ) {
        let full = match &category {
            Some(label) if !label.is_empty() => format!("[ {label} ] {text}"),
            _ => text.clone(),
        };
        self.status = Some(StatusMessage {
            key: key.clone(),
            category: category.clone(),
            text: text.clone(),
            full: full.clone(),
            hold,
        });
        self.status_ticks = 10;
        if hold {
            self.status_hold = 2;
        }
        self.state
            .values
            .insert("main.status_line".to_owned(), GuiValue::Text(full));
        self.state.values.insert(
            "main.status_message_visible".to_owned(),
            GuiValue::Flag(true),
        );
        events.push(RunEvent::Message {
            key,
            text,
            category,
            hold,
        });
    }

    fn emit_sound(&self, key: &str, events: &mut Vec<RunEvent>) {
        let number = self.data.sounds.get(key).map(|sound| sound.number);
        events.push(RunEvent::Sound {
            key: key.to_owned(),
            number,
        });
    }

    // ----- Edits -----

    fn focused_edit_resolved(&self) -> Option<Element> {
        let focused = self.state.focused.as_deref()?;
        for screen_key in &self.state.open_screens {
            let Some(screen) = self.data.screens.get(screen_key) else {
                continue;
            };
            let Some(element) = screen.elements.iter().find(|e| e.id == focused) else {
                continue;
            };
            let resolved = self.resolved_element(screen_key, element)?;
            if resolved.kind == ElementKind::Edit {
                return Some(resolved);
            }
        }
        None
    }

    fn append_text_to_edit(&mut self, element: &Element, input: &str, events: &mut Vec<RunEvent>) {
        if element.editable == Some(false) {
            return;
        }
        let key = element.value.clone().unwrap_or_default();
        let current = self.lookup_text(&key);
        let mut next = current.clone();
        let filter = element.filter.unwrap_or(EditFilter::Any);
        let spaces = element.spaces.unwrap_or(Spaces::Any);
        let max_length = element.max_length.unwrap_or(64).max(0) as usize;
        let max_amount = match &element.max {
            Some(NumericRef::Fixed(number)) => Some(*number),
            Some(NumericRef::Value(key)) => self.lookup_number(key),
            None => None,
        };
        for ch in input.chars() {
            if ch == '\n' || ch == '\r' {
                if element.multiline && next.chars().count() < max_length {
                    next.push('\n');
                }
                continue;
            }
            if next.chars().count() >= max_length {
                break;
            }
            if ch == ' ' {
                match spaces {
                    Spaces::None => continue,
                    Spaces::Single => {
                        if next.is_empty() || next.ends_with(' ') {
                            continue;
                        }
                    }
                    Spaces::Any => {}
                }
            } else if !char_allowed(ch, filter) {
                continue;
            }
            next.push(ch);
            if matches!(filter, EditFilter::Amount | EditFilter::Digits)
                && let Ok(number) = next.trim().parse::<i64>()
                && let Some(max) = max_amount
                && number > max
            {
                next = max.to_string();
            }
        }
        if next == current {
            return;
        }
        // Letter case applies to the whole text after typing (Sys_edits.cpp:94-127).
        let next = match element.letter_case.unwrap_or(TextCase::AsTyped) {
            TextCase::AsTyped => next,
            TextCase::Upper => next.to_uppercase(),
            TextCase::Lower => next.to_lowercase(),
            TextCase::FirstUpper => {
                let mut chars = next.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            }
        };
        self.state.values.insert(key.clone(), GuiValue::Text(next));
        self.sync_amount_from_text(&key);
        events.push(RunEvent::Changed { key });
    }

    fn set_edit_text(&mut self, element: &Element, text: &str, events: &mut Vec<RunEvent>) {
        let key = element.value.clone().unwrap_or_default();
        self.state
            .values
            .insert(key.clone(), GuiValue::Text(text.to_owned()));
        self.sync_amount_from_text(&key);
        events.push(RunEvent::Changed { key });
    }

    fn sync_amount_from_text(&mut self, key: &str) {
        if key != "game.amount_text" {
            return;
        }
        let Some(max) = self.lookup_number("game.amount_max") else {
            return;
        };
        if max <= 1 {
            self.state
                .values
                .insert("game.amount_slider_offset".to_owned(), GuiValue::Number(0));
            return;
        }
        let amount = self.lookup_number("game.amount_text").unwrap_or(1);
        let amount = amount.clamp(1, max);
        let offset = ((amount - 1) * 107 / (max - 1)).clamp(0, 107);
        self.state.values.insert(
            "game.amount_slider_offset".to_owned(),
            GuiValue::Number(offset),
        );
    }

    fn focus_next_edit(&mut self, backwards: bool, events: &mut Vec<RunEvent>) {
        let mut edits = Vec::new();
        for screen_key in self.sorted_screens() {
            let Some(screen) = self.data.screens.get(&screen_key) else {
                continue;
            };
            for element in &screen.elements {
                if element.kind == ElementKind::Edit
                    && self.resolved_element(&screen_key, element).is_some()
                {
                    edits.push(element.id.clone());
                }
            }
        }
        if edits.is_empty() {
            return;
        }
        let current = self
            .state
            .focused
            .as_ref()
            .and_then(|id| edits.iter().position(|item| item == id));
        let next = match (current, backwards) {
            (Some(index), false) => (index + 1) % edits.len(),
            (Some(index), true) => (index + edits.len() - 1) % edits.len(),
            (None, false) => 0,
            (None, true) => edits.len() - 1,
        };
        self.state.focused = Some(edits[next].clone());
        events.push(RunEvent::Focus {
            element: Some(edits[next].clone()),
        });
    }

    fn topmost_screen(&self) -> Option<String> {
        let screens = self.sorted_screens();
        let key = screens.last()?.clone();
        let screen = self.data.screens.get(&key)?;
        if conditions_hold(&screen.when, &self.state, None) {
            Some(key)
        } else {
            None
        }
    }

    fn topmost_is_message_box(&self) -> bool {
        self.topmost_screen()
            .is_some_and(|key| key.contains("message-box"))
    }

    fn press_message_close(&mut self, events: &mut Vec<RunEvent>) {
        let Some(screen_key) = self.topmost_screen() else {
            return;
        };
        let Some(screen) = self.data.screens.get(&screen_key) else {
            return;
        };
        let action = screen
            .elements
            .iter()
            .filter_map(|element| {
                let resolved = self.resolved_element(&screen_key, element)?;
                let action = resolved.action?;
                if action.ends_with(".close")
                    || action.ends_with("message-close")
                    || action.ends_with("message-confirm")
                {
                    Some(action)
                } else {
                    None
                }
            })
            .next();
        if let Some(action) = action {
            self.fire_action(&action, &screen_key, "", None, None, events);
        }
    }

    fn close_topmost_window(&mut self, events: &mut Vec<RunEvent>) {
        let screens = self.sorted_screens();
        for key in screens.into_iter().rev() {
            if let Some(screen) = self.data.screens.get(&key)
                && matches!(
                    screen.kind,
                    ScreenKind::Window | ScreenKind::Box | ScreenKind::Popup
                )
            {
                self.close_screen(&key, events);
                return;
            }
        }
    }

    // ----- Drag and drop helpers -----

    fn handle_drag_move(&mut self, x: i32, y: i32, _events: &mut Vec<RunEvent>) -> bool {
        if let Some(drag) = self.window_drag.clone() {
            let Some(screen) = self.data.screens.get(&drag.screen).cloned() else {
                self.window_drag = None;
                return false;
            };
            let mut nx = x - drag.offset[0];
            let mut ny = y - drag.offset[1];
            let bounds = self.effective_draggable(&drag.screen).or(screen.draggable);
            if let Some(bounds) = bounds {
                // `draggable = [min_x, min_y, max_x, max_y]`.
                nx = nx.clamp(bounds[0], bounds[2].max(bounds[0]));
                ny = ny.clamp(bounds[1], bounds[3].max(bounds[1]));
            }
            // `window_pos` stores the base screen origin; when a layout has
            // its own origin, convert the effective new origin back.
            let effective = self.screen_origin(&drag.screen);
            let current_base = self
                .window_pos
                .get(&drag.screen)
                .copied()
                .unwrap_or(effective);
            let layout_offset = [
                effective[0] - current_base[0],
                effective[1] - current_base[1],
            ];
            self.window_pos.insert(
                drag.screen.clone(),
                [nx - layout_offset[0], ny - layout_offset[1]],
            );
            self.sync_window_positions();
            return true;
        }
        if let Some(drag) = self.thumb_drag.clone() {
            self.update_thumb_drag(&drag, y);
            return true;
        }
        if let Some(drag) = self.slider_drag.clone() {
            self.update_slider_drag(&drag, x);
            return true;
        }
        false
    }

    fn effective_draggable(&self, screen_key: &str) -> Option<Rect> {
        let screen = self.data.screens.get(screen_key)?;
        for layout in &screen.layouts {
            if conditions_hold(&layout.when, &self.state, None) {
                if layout.draggable.is_some() {
                    return layout.draggable;
                }
                break;
            }
        }
        screen.draggable
    }

    fn start_thumb_drag(&self, screen_key: &str, hit: &HitResult) -> Option<ThumbDrag> {
        let element = self
            .data
            .screens
            .get(screen_key)?
            .elements
            .iter()
            .find(|e| e.id == hit.element && e.kind == ElementKind::Scrollbar)?;
        let parent = self.parent_origin(screen_key, element);
        let thumb = element.thumb.as_ref()?;
        let current = self.scrollbar_offset_value(screen_key, element);
        let thumb_y = parent[1] + thumb.rect[1] + current;
        Some(ThumbDrag {
            screen: screen_key.to_owned(),
            element: element.id.clone(),
            grab_dy: self.state.pointer.unwrap_or([0, 0])[1] - thumb_y,
        })
    }

    fn update_thumb_drag(&mut self, drag: &ThumbDrag, pointer_y: i32) {
        let Some(screen) = self.data.screens.get(&drag.screen).cloned() else {
            return;
        };
        let Some(element) = screen
            .elements
            .iter()
            .find(|e| e.id == drag.element && e.kind == ElementKind::Scrollbar)
            .cloned()
        else {
            return;
        };
        let parent = self.parent_origin(&drag.screen, &element);
        let thumb = element.thumb.as_ref().cloned().unwrap_or(ScrollPart {
            rect: [0, 0, 0, 0],
            hit: None,
            sprite: String::new(),
            action: None,
        });
        let travel = element.travel.unwrap_or(0).max(0);
        let offset = (pointer_y - drag.grab_dy - parent[1] - thumb.rect[1]).clamp(0, travel);
        let (rows, visible) = self.scrollbar_target_counts(&drag.screen, &element);
        let max_top = rows.saturating_sub(visible) as i64;
        let row = if travel > 0 && max_top > 0 {
            i64::from(offset) * max_top / i64::from(travel)
        } else {
            0
        };
        self.state
            .values
            .insert(format!("{}.scroll", drag.screen), GuiValue::Number(row));
        if let Some(key) = element.offset.clone() {
            self.state
                .values
                .insert(key, GuiValue::Number(i64::from(offset)));
        } else if let Some(NumericRef::Value(key)) = &element.position {
            self.state
                .values
                .insert(key.clone(), GuiValue::Number(i64::from(offset)));
        }
    }

    fn scrollbar_offset_value(&self, screen_key: &str, element: &Element) -> i32 {
        if let Some(key) = element.offset.as_deref()
            && let Some(value) = self.lookup_number(key)
        {
            return value as i32;
        }
        if let Some(NumericRef::Value(key)) = &element.position
            && let Some(value) = self.lookup_number(key)
        {
            return value as i32;
        }
        let travel = element.travel.unwrap_or(0);
        let (rows, visible) = self.scrollbar_target_counts(screen_key, element);
        let top = self
            .lookup_number(&format!("{screen_key}.scroll"))
            .unwrap_or(0) as i32;
        scrollbar_thumb_offset(travel, rows, visible, top)
    }

    fn start_slider_drag(&mut self, screen_key: &str, hit: &HitResult) -> bool {
        let Some(screen) = self.data.screens.get(screen_key) else {
            return false;
        };
        let Some(element) = screen.elements.iter().find(|e| e.id == hit.element) else {
            return false;
        };
        let Some(knob) = &element.knob else {
            return false;
        };
        let parent = self.parent_origin(screen_key, element);
        let current = self.slider_offset(screen_key, element);
        let knob_x = parent[0] + knob.rect[0] + current;
        let pointer_x = self.state.pointer.unwrap_or([0, 0])[0];
        self.slider_drag = Some(SliderDrag {
            screen: screen_key.to_owned(),
            element: element.id.clone(),
            grab_dx: pointer_x - knob_x,
        });
        true
    }

    fn slider_offset(&self, screen_key: &str, element: &Element) -> i32 {
        let min = match &element.min {
            Some(NumericRef::Fixed(number)) => *number,
            Some(NumericRef::Value(key)) => self.lookup_number(key).unwrap_or(0),
            None => 0,
        };
        let max = match &element.max {
            Some(NumericRef::Fixed(number)) => *number,
            Some(NumericRef::Value(key)) => self.lookup_number(key).unwrap_or(100),
            None => 100,
        };
        let value = element
            .value
            .as_deref()
            .and_then(|key| self.lookup_number(key))
            .unwrap_or(min);
        let travel = element.travel.unwrap_or(0);
        let _ = screen_key;
        if max > min {
            ((value - min) as f64 / (max - min) as f64 * f64::from(travel)) as i32
        } else {
            0
        }
    }

    fn update_slider_drag(&mut self, drag: &SliderDrag, pointer_x: i32) {
        let Some(screen) = self.data.screens.get(&drag.screen).cloned() else {
            return;
        };
        let Some(element) = screen
            .elements
            .iter()
            .find(|e| e.id == drag.element)
            .cloned()
        else {
            return;
        };
        let Some(knob) = element.knob.as_ref() else {
            return;
        };
        let parent = self.parent_origin(&drag.screen, &element);
        let travel = element.travel.unwrap_or(0).max(0);
        let offset = (pointer_x - drag.grab_dx - parent[0] - knob.rect[0]).clamp(0, travel);
        let min = match &element.min {
            Some(NumericRef::Fixed(number)) => *number,
            Some(NumericRef::Value(key)) => self.lookup_number(key).unwrap_or(0),
            None => 0,
        };
        let max = match &element.max {
            Some(NumericRef::Fixed(number)) => *number,
            Some(NumericRef::Value(key)) => self.lookup_number(key).unwrap_or(100),
            None => 100,
        };
        let value = if max > min && travel > 0 {
            min + i64::from(offset) * (max - min) / i64::from(travel)
        } else {
            min
        };
        if let Some(key) = element.value.clone() {
            self.state
                .values
                .insert(key.clone(), GuiValue::Number(value));
            if key == "game.amount_slider_offset" {
                let max_amount = self.lookup_number("game.amount_max").unwrap_or(1).max(1);
                let amount = if max_amount > 1 && travel > 0 {
                    i64::from(offset) * (max_amount - 1) / i64::from(travel) + 1
                } else {
                    1
                };
                self.state.values.insert(
                    "game.amount_text".to_owned(),
                    GuiValue::Text(amount.to_string()),
                );
            }
        }
    }

    fn scrollbar_repeat(&self, screen_key: &str, element_id: &str) -> Option<u32> {
        let screen = self.data.screens.get(screen_key)?;
        let element = screen.elements.iter().find(|e| e.id == element_id)?;
        Some(element.repeat.unwrap_or(0).max(0) as u32)
    }

    fn scrollbar_target_counts(&self, screen_key: &str, element: &Element) -> (usize, usize) {
        let Some(screen) = self.data.screens.get(screen_key) else {
            return (0, 0);
        };
        let Some(target) = element.target.as_deref() else {
            return (0, 0);
        };
        let Some(list) = screen.elements.iter().find(|e| e.id == target) else {
            return (0, 0);
        };
        let rows = match list
            .source
            .as_deref()
            .and_then(|source| self.lookup_value(source))
        {
            Some(GuiValue::List(rows)) => rows.len(),
            _ => 0,
        };
        let visible = list.rows.unwrap_or(rows as i32).max(0) as usize;
        (rows, visible)
    }

    fn scroll_list_by(&mut self, screen_key: &str, list: &Element, delta: i32) {
        let rows = match list
            .source
            .as_deref()
            .and_then(|source| self.lookup_value(source))
        {
            Some(GuiValue::List(rows)) => rows.len(),
            _ => 0,
        };
        let visible = list.rows.unwrap_or(rows as i32).max(0) as usize;
        let max_top = rows.saturating_sub(visible) as i64;
        let key = format!("{screen_key}.scroll");
        let current = self.lookup_number(&key).unwrap_or(0);
        let next = (current + i64::from(delta)).clamp(0, max_top);
        self.state.values.insert(key, GuiValue::Number(next));
        self.sync_scrollbar_offsets(screen_key);
    }

    fn sync_scrollbar_offsets(&mut self, screen_key: &str) {
        let Some(screen) = self.data.screens.get(screen_key).cloned() else {
            return;
        };
        for element in &screen.elements {
            if element.kind != ElementKind::Scrollbar {
                continue;
            }
            let travel = element.travel.unwrap_or(0);
            let (rows, visible) = self.scrollbar_target_counts(screen_key, element);
            let top = self
                .lookup_number(&format!("{screen_key}.scroll"))
                .unwrap_or(0) as i32;
            let offset = scrollbar_thumb_offset(travel, rows, visible, top);
            if let Some(key) = &element.offset {
                self.state
                    .values
                    .insert(key.clone(), GuiValue::Number(i64::from(offset)));
            }
        }
    }

    fn after_state_change(&mut self) {
        let screens = self.state.open_screens.clone();
        for screen_key in screens {
            self.normalize_scroll(&screen_key);
        }
    }

    fn normalize_scroll(&mut self, screen_key: &str) {
        let Some(screen) = self.data.screens.get(screen_key).cloned() else {
            return;
        };
        let scrollbar = screen
            .elements
            .iter()
            .find(|element| element.kind == ElementKind::Scrollbar);
        if let Some(scrollbar) = scrollbar {
            let (rows, visible) = self.scrollbar_target_counts(screen_key, scrollbar);
            let max_top = rows.saturating_sub(visible) as i64;
            let key = format!("{screen_key}.scroll");
            let current = self.lookup_number(&key).unwrap_or(0);
            let next = current.clamp(0, max_top);
            if next != current || !self.state.values.contains_key(&key) {
                self.state.values.insert(key, GuiValue::Number(next));
            }
        } else if let Some(list) = screen
            .elements
            .iter()
            .find(|element| element.kind == ElementKind::List)
        {
            let rows = match list
                .source
                .as_deref()
                .and_then(|source| self.lookup_value(source))
            {
                Some(GuiValue::List(rows)) => rows.len(),
                _ => 0,
            };
            let visible = list.rows.unwrap_or(rows as i32).max(0) as usize;
            let max_top = rows.saturating_sub(visible) as i64;
            let key = format!("{screen_key}.scroll");
            if let Some(current) = self.lookup_number(&key) {
                let next = current.clamp(0, max_top);
                if next != current {
                    self.state.values.insert(key, GuiValue::Number(next));
                }
            }
        }
        self.sync_scrollbar_offsets(screen_key);
    }

    // ----- Password grid keypad (Ctrl_menu.cpp:612-714) -----

    fn password_grid_action(&mut self, action: &str, events: &mut Vec<RunEvent>) {
        match action {
            "menu.password-select" => {
                let col = self
                    .lookup_number("menu.password_grid.grid_column")
                    .unwrap_or(0)
                    .clamp(0, 5) as usize;
                let row = self
                    .lookup_number("menu.password_grid.grid_row")
                    .unwrap_or(0)
                    .clamp(0, 5) as usize;
                if let Some(ch) = grid_key(col, row)
                    && self.password.chars().count() < 16
                {
                    self.password.push(ch);
                    self.update_password_masked(events);
                }
            }
            "menu.password-space" => {
                if self.password.chars().count() < 16 {
                    self.password.push(' ');
                    self.update_password_masked(events);
                }
            }
            "menu.password-delete" => {
                self.password.pop();
                self.update_password_masked(events);
            }
            _ => {}
        }
    }

    fn update_password_masked(&mut self, events: &mut Vec<RunEvent>) {
        let len = self.password.chars().count();
        let masked = "*".repeat(len);
        self.state.values.insert(
            "menu.password_grid.password_masked".to_owned(),
            GuiValue::Text(masked),
        );
        events.push(RunEvent::Changed {
            key: "menu.password_grid.password_masked".to_owned(),
        });
    }

    fn menu_choice_action(&mut self, action: &str, element: &str, events: &mut Vec<RunEvent>) {
        let suffix = |prefix: &str| {
            element
                .strip_prefix(prefix)
                .and_then(|rest| rest.parse::<i64>().ok())
        };
        match action {
            "menu.pick-skin" => {
                if let Some(slot) = suffix("skin-slot-") {
                    self.state
                        .values
                        .insert("menu.preview.skin".to_owned(), GuiValue::Number(slot));
                    events.push(RunEvent::Changed {
                        key: "menu.preview.skin".to_owned(),
                    });
                }
            }
            "menu.pick-hair-color" => {
                if let Some(slot) = suffix("hair-color-slot-") {
                    self.state
                        .values
                        .insert("menu.preview.hair_color".to_owned(), GuiValue::Number(slot));
                    events.push(RunEvent::Changed {
                        key: "menu.preview.hair_color".to_owned(),
                    });
                }
            }
            "menu.pick-hair-style" => {
                if let Some(slot) = suffix("hair-slot-") {
                    let page = self.lookup_number("menu.preview.hair_page").unwrap_or(0);
                    let count = self
                        .lookup_number("menu.preview.hair_style_count")
                        .unwrap_or(20);
                    let style = page * 8 + slot + 1;
                    if style <= count {
                        self.state.values.insert(
                            "menu.preview.hair_style".to_owned(),
                            GuiValue::Number(style),
                        );
                        self.state.values.insert(
                            "menu.preview.hair_style_column".to_owned(),
                            GuiValue::Number(slot + 1),
                        );
                        self.state.values.insert(
                            "menu.preview.hair_style_visible".to_owned(),
                            GuiValue::Flag(true),
                        );
                        events.push(RunEvent::Changed {
                            key: "menu.preview.hair_style".to_owned(),
                        });
                    }
                }
            }
            "barber.pick-style" => {
                if let Some(slot) = suffix("style-") {
                    let page = self.lookup_number("barber.style_page").unwrap_or(0);
                    let count = self.lookup_number("barber.style_count").unwrap_or(20);
                    let style = page * 16 + slot + 1;
                    if style <= count {
                        self.state
                            .values
                            .insert("barber.hair_style".to_owned(), GuiValue::Number(style));
                        events.push(RunEvent::Changed {
                            key: "barber.hair_style".to_owned(),
                        });
                    }
                }
            }
            "barber.pick-color" => {
                if let Some(slot) = suffix("color-") {
                    self.state
                        .values
                        .insert("barber.hair_color".to_owned(), GuiValue::Number(slot));
                    events.push(RunEvent::Changed {
                        key: "barber.hair_color".to_owned(),
                    });
                }
            }
            "menu.at-sign" => {
                // Focuses the Email box and types `@` (Sys_mouse.cpp:4035).
                if let Some(element) = self.find_edit("email") {
                    self.append_text_to_edit(&element, "@", events);
                }
            }
            "menu.account-next" => {
                // Copies the entered account name into the password grid.
                let name = self.lookup_text("menu.grid_account.account_name");
                self.state.values.insert(
                    "menu.password_grid.account_name".to_owned(),
                    GuiValue::Text(name),
                );
                events.push(RunEvent::Changed {
                    key: "menu.password_grid.account_name".to_owned(),
                });
            }
            _ => {}
        }
    }

    fn find_edit(&self, element_id: &str) -> Option<Element> {
        for screen_key in self.sorted_screens().into_iter().rev() {
            let screen = self.data.screens.get(&screen_key)?;
            if let Some(element) = screen
                .elements
                .iter()
                .find(|element| element.id == element_id && element.kind == ElementKind::Edit)
            {
                return self.resolved_element(&screen_key, element);
            }
        }
        None
    }

    fn screen_of_element(&self, element_id: &str) -> Option<String> {
        let mut found = None;
        for key in self.sorted_screens() {
            if let Some(screen) = self.data.screens.get(&key)
                && screen
                    .elements
                    .iter()
                    .any(|element| element.id == element_id)
            {
                found = Some(key);
            }
        }
        found
    }

    fn list_entry_map(
        &self,
        screen_key: &str,
        element_id: &str,
        entry: usize,
    ) -> Option<BTreeMap<String, GuiValue>> {
        let screen = self.data.screens.get(screen_key)?;
        let element = screen.elements.iter().find(|e| e.id == element_id)?;
        let source = element.source.as_deref()?;
        let Some(GuiValue::List(rows)) = self.lookup_value(source) else {
            return None;
        };
        let row = rows.get(entry)?;
        match row {
            GuiValue::Map(map) => Some(map.clone()),
            _ => None,
        }
    }

    fn record(&mut self, events: &[RunEvent]) {
        self.events.extend(events.iter().cloned());
    }
}

fn parse_effects_text(file: &str, text: &str) -> Result<Vec<(String, Effect)>, String> {
    let document: toml::Table = toml::from_str(text).map_err(|error| format!("{file}: {error}"))?;
    let mut out = Vec::new();
    for key in document.keys() {
        if key != "effect" {
            return Err(format!("{file}: unknown table `{key}`"));
        }
    }
    let Some(value) = document.get("effect") else {
        return Ok(out);
    };
    let array = value
        .as_array()
        .ok_or_else(|| format!("{file}: `effect` must be an array of tables"))?;
    for (index, item) in array.iter().enumerate() {
        let table = item
            .as_table()
            .ok_or_else(|| format!("{file}: effect {} must be a table", index + 1))?;
        let action = table
            .get("action")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| format!("{file}: effect {} is missing `action`", index + 1))?
            .to_owned();
        let context = format!("effect `{action}`");
        for key in table.keys() {
            if !matches!(
                key.as_str(),
                "action"
                    | "effect"
                    | "when"
                    | "screen"
                    | "page"
                    | "value"
                    | "literal"
                    | "by"
                    | "min"
                    | "max"
                    | "wrap"
                    | "element"
                    | "message"
                    | "sound"
                    | "list"
            ) {
                return Err(format!("{file}: {context}: unknown field `{key}`"));
            }
        }
        let when = match table.get("when") {
            None => Vec::new(),
            Some(value) => parse_conditions(file, &context, value)?,
        };
        let effect_name = table
            .get("effect")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| format!("{file}: {context}: missing `effect`"))?;
        let opt_str = |key: &str| -> Option<String> {
            table
                .get(key)
                .and_then(toml::Value::as_str)
                .map(str::to_owned)
        };
        let req_str = |key: &str| -> Result<String, String> {
            opt_str(key).ok_or_else(|| format!("{file}: {context}: missing `{key}`"))
        };
        let kind = match effect_name {
            "open" => EffectKind::Open {
                screen: req_str("screen")?,
                page: opt_str("page"),
            },
            "close" => EffectKind::Close {
                screen: opt_str("screen"),
            },
            "page" => EffectKind::Page {
                screen: req_str("screen")?,
                page: req_str("page")?,
            },
            "set" => EffectKind::Set {
                value: req_str("value")?,
                literal: match table.get("literal") {
                    Some(value) => toml_to_gui_value(file, &context, value)?,
                    None => return Err(format!("{file}: {context}: missing `literal`")),
                },
            },
            "toggle" => EffectKind::Toggle {
                value: req_str("value")?,
            },
            "step" => EffectKind::Step {
                value: req_str("value")?,
                by: table
                    .get("by")
                    .and_then(toml::Value::as_integer)
                    .unwrap_or(1),
                min: table.get("min").and_then(toml::Value::as_integer),
                max: table.get("max").and_then(toml::Value::as_integer),
                wrap: table
                    .get("wrap")
                    .and_then(toml::Value::as_bool)
                    .unwrap_or(false),
            },
            "focus" => EffectKind::Focus {
                element: opt_str("element"),
            },
            "message" => EffectKind::Message {
                message: req_str("message")?,
            },
            "sound" => EffectKind::Sound {
                sound: req_str("sound")?,
            },
            "select" => EffectKind::Select {
                list: req_str("list")?,
            },
            other => {
                return Err(format!(
                    "{file}: {context}: unknown effect `{other}` (expected open, close, page, set, toggle, step, focus, message, sound or select)"
                ));
            }
        };
        out.push((action, Effect { when, kind }));
    }
    Ok(out)
}

fn toml_to_gui_value(file: &str, context: &str, value: &toml::Value) -> Result<GuiValue, String> {
    Ok(match value {
        toml::Value::String(text) => GuiValue::Text(text.clone()),
        toml::Value::Integer(number) => GuiValue::Number(*number),
        toml::Value::Boolean(flag) => GuiValue::Flag(*flag),
        toml::Value::Array(items) => GuiValue::List(
            items
                .iter()
                .map(|item| toml_to_gui_value(file, context, item))
                .collect::<Result<_, _>>()?,
        ),
        toml::Value::Table(map) => GuiValue::Map(
            map.iter()
                .map(|(key, item)| Ok((key.clone(), toml_to_gui_value(file, context, item)?)))
                .collect::<Result<_, String>>()?,
        ),
        toml::Value::Float(_) | toml::Value::Datetime(_) => {
            return Err(format!(
                "{file}: {context}: `literal` must be text, a number, a flag, a list or a table"
            ));
        }
    })
}

fn parse_conditions(
    file: &str,
    context: &str,
    value: &toml::Value,
) -> Result<Vec<Condition>, String> {
    let array = value
        .as_array()
        .ok_or_else(|| format!("{file}: {context}: `when` must be an array of conditions"))?;
    let mut out = Vec::new();
    for item in array {
        out.push(parse_condition(file, context, item)?);
    }
    Ok(out)
}

fn parse_condition(file: &str, context: &str, value: &toml::Value) -> Result<Condition, String> {
    let table = value
        .as_table()
        .ok_or_else(|| format!("{file}: {context}: condition must be a table"))?;
    if let Some(any) = table.get("any") {
        let array = any
            .as_array()
            .ok_or_else(|| format!("{file}: {context}: `any` must be an array"))?;
        let mut items = Vec::new();
        for item in array {
            items.push(parse_condition(file, context, item)?);
        }
        return Ok(Condition::Any(items));
    }
    if let Some(all) = table.get("all") {
        let array = all
            .as_array()
            .ok_or_else(|| format!("{file}: {context}: `all` must be an array"))?;
        let mut items = Vec::new();
        for item in array {
            items.push(parse_condition(file, context, item)?);
        }
        return Ok(Condition::All(items));
    }
    let subject = if let Some(value) = table.get("value") {
        Subject::Value(
            value
                .as_str()
                .ok_or_else(|| format!("{file}: {context}: `value` must be text"))?
                .to_owned(),
        )
    } else if let Some(id) = table.get("hovered") {
        Subject::Hovered(
            id.as_str()
                .ok_or_else(|| format!("{file}: {context}: `hovered` must be text"))?
                .to_owned(),
        )
    } else if let Some(id) = table.get("pressed") {
        Subject::Pressed(
            id.as_str()
                .ok_or_else(|| format!("{file}: {context}: `pressed` must be text"))?
                .to_owned(),
        )
    } else if let Some(id) = table.get("focused") {
        Subject::Focused(
            id.as_str()
                .ok_or_else(|| format!("{file}: {context}: `focused` must be text"))?
                .to_owned(),
        )
    } else {
        return Err(format!(
            "{file}: {context}: condition needs `value`, `hovered`, `pressed` or `focused`"
        ));
    };
    let op = if let Some(value) = table.get("is") {
        ConditionOp::Is(parse_operand(file, context, value)?)
    } else if let Some(value) = table.get("not") {
        ConditionOp::Not(parse_operand(file, context, value)?)
    } else if let Some(value) = table.get("more_than") {
        ConditionOp::MoreThan(parse_operand(file, context, value)?)
    } else if let Some(value) = table.get("less_than") {
        ConditionOp::LessThan(parse_operand(file, context, value)?)
    } else if let Some(value) = table.get("empty") {
        ConditionOp::Empty(
            value
                .as_bool()
                .ok_or_else(|| format!("{file}: {context}: `empty` must be true or false"))?,
        )
    } else {
        return Err(format!(
            "{file}: {context}: condition needs `is`, `not`, `more_than`, `less_than` or `empty`"
        ));
    };
    Ok(Condition::Test(ConditionTest { subject, op }))
}

fn parse_operand(file: &str, context: &str, value: &toml::Value) -> Result<Operand, String> {
    if let Some(table) = value.as_table() {
        let key = table
            .get("value")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| format!("{file}: {context}: operand table needs `value`"))?;
        return Ok(Operand::Value(key.to_owned()));
    }
    let literal = match value {
        toml::Value::String(text) => OperandValue::Text(text.clone()),
        toml::Value::Integer(number) => OperandValue::Number(*number),
        toml::Value::Boolean(flag) => OperandValue::Flag(*flag),
        _ => {
            return Err(format!(
                "{file}: {context}: condition value must be text, a number, a flag or `{{ value = \"..\" }}`"
            ));
        }
    };
    Ok(Operand::Literal(literal))
}

fn conditions_hold(
    conditions: &[Condition],
    state: &GuiState,
    item: Option<&BTreeMap<String, GuiValue>>,
) -> bool {
    conditions
        .iter()
        .all(|condition| condition_holds(condition, state, item))
}

fn condition_holds(
    condition: &Condition,
    state: &GuiState,
    item: Option<&BTreeMap<String, GuiValue>>,
) -> bool {
    match condition {
        Condition::All(items) => items
            .iter()
            .all(|item_condition| condition_holds(item_condition, state, item)),
        Condition::Any(items) => items
            .iter()
            .any(|item_condition| condition_holds(item_condition, state, item)),
        Condition::Test(test) => condition_test_holds(test, state, item),
    }
}

fn state_lookup(
    state: &GuiState,
    item: Option<&BTreeMap<String, GuiValue>>,
    key: &str,
) -> Option<GuiValue> {
    if key.starts_with("item.")
        && let Some(item) = item
    {
        if let Some(value) = item
            .get(key)
            .or_else(|| item.get(key.trim_start_matches("item.")))
        {
            return Some(value.clone());
        }
        if key == "item.hovered" || key == "item.selected" {
            return Some(GuiValue::Flag(false));
        }
    }
    if let Some(value) = state.values.get(key) {
        return Some(value.clone());
    }
    let mut search_end = key.len();
    while let Some(dot) = key[..search_end].rfind('.') {
        let prefix = &key[..dot];
        let field = &key[dot + 1..];
        if let Some(GuiValue::Map(map)) = state.values.get(prefix)
            && let Some(value) = map.get(field)
        {
            return Some(value.clone());
        }
        search_end = dot;
    }
    None
}

fn value_matches(left: Option<&GuiValue>, right: Option<&GuiValue>) -> bool {
    match (left, right) {
        (None, None) => true,
        (None, Some(value)) | (Some(value), None) => {
            matches!(value, GuiValue::Text(text) if text.is_empty())
        }
        (Some(GuiValue::Text(a)), Some(GuiValue::Text(b))) => a == b,
        (Some(GuiValue::Number(a)), Some(GuiValue::Number(b))) => a == b,
        (Some(GuiValue::Flag(a)), Some(GuiValue::Flag(b))) => a == b,
        (Some(GuiValue::Number(a)), Some(GuiValue::Text(b))) => {
            b.trim().parse::<i64>().ok() == Some(*a)
        }
        (Some(GuiValue::Text(a)), Some(GuiValue::Number(b))) => {
            a.trim().parse::<i64>().ok() == Some(*b)
        }
        _ => false,
    }
}

fn operand_to_value(
    operand: &Operand,
    state: &GuiState,
    item: Option<&BTreeMap<String, GuiValue>>,
) -> Option<GuiValue> {
    match operand {
        Operand::Literal(OperandValue::Text(text)) => Some(GuiValue::Text(text.clone())),
        Operand::Literal(OperandValue::Number(number)) => Some(GuiValue::Number(*number)),
        Operand::Literal(OperandValue::Flag(flag)) => Some(GuiValue::Flag(*flag)),
        Operand::Value(key) => state_lookup(state, item, key),
    }
}

fn operand_to_number(
    operand: &Operand,
    state: &GuiState,
    item: Option<&BTreeMap<String, GuiValue>>,
) -> Option<i64> {
    match operand_to_value(operand, state, item)? {
        GuiValue::Number(number) => Some(number),
        GuiValue::Text(text) => text.trim().parse().ok(),
        GuiValue::Flag(flag) => Some(i64::from(flag)),
        _ => None,
    }
}

fn condition_test_holds(
    test: &ConditionTest,
    state: &GuiState,
    item: Option<&BTreeMap<String, GuiValue>>,
) -> bool {
    let subject_bool = match &test.subject {
        Subject::Value(_) => None,
        Subject::Hovered(id) => Some(
            state.hovered.as_deref() == Some(id.as_str())
                || state.hovers.iter().any(|hover| {
                    hover == id
                        || hover
                            .strip_prefix(id)
                            .is_some_and(|rest| rest.starts_with('#') || rest.starts_with(':'))
                }),
        ),
        Subject::Pressed(id) => Some(state.pressed.as_deref() == Some(id.as_str())),
        Subject::Focused(id) => Some(state.focused.as_deref() == Some(id.as_str())),
    };
    if let Some(truth) = subject_bool {
        return match &test.op {
            ConditionOp::Is(Operand::Literal(OperandValue::Flag(flag))) => truth == *flag,
            ConditionOp::Not(Operand::Literal(OperandValue::Flag(flag))) => truth != *flag,
            ConditionOp::Is(_) | ConditionOp::Not(_) => false,
            ConditionOp::MoreThan(_) | ConditionOp::LessThan(_) | ConditionOp::Empty(_) => truth,
        };
    }
    let Subject::Value(key) = &test.subject else {
        return false;
    };
    let left = state_lookup(state, item, key);
    match &test.op {
        ConditionOp::Is(operand) => value_matches(
            left.as_ref(),
            operand_to_value(operand, state, item).as_ref(),
        ),
        ConditionOp::Not(operand) => !value_matches(
            left.as_ref(),
            operand_to_value(operand, state, item).as_ref(),
        ),
        ConditionOp::MoreThan(operand) => {
            let l = match &left {
                Some(GuiValue::Number(number)) => Some(*number),
                Some(GuiValue::Text(text)) => text.trim().parse().ok(),
                Some(GuiValue::Flag(flag)) => Some(i64::from(*flag)),
                _ => None,
            };
            matches!(
                (l, operand_to_number(operand, state, item)),
                (Some(a), Some(b)) if a > b
            )
        }
        ConditionOp::LessThan(operand) => {
            let l = match &left {
                Some(GuiValue::Number(number)) => Some(*number),
                Some(GuiValue::Text(text)) => text.trim().parse().ok(),
                Some(GuiValue::Flag(flag)) => Some(i64::from(*flag)),
                _ => None,
            };
            matches!(
                (l, operand_to_number(operand, state, item)),
                (Some(a), Some(b)) if a < b
            )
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

/// Menu screens ignore the mouse wheel (Sys_mouse.cpp:4613) and trade has no
/// wheel scroll handler either (docs/gui/client/windows-a.md).
fn is_no_wheel_screen(key: &str) -> bool {
    matches!(
        key,
        "intro"
            | "main-menu"
            | "credits"
            | "create-account"
            | "login"
            | "account-name-grid"
            | "password-grid"
            | "password-reset"
            | "signup-code"
            | "character-select"
            | "create-character"
            | "change-password"
            | "menu-loading"
            | "menu-message-box"
            | "menu-text-window"
            | "trade"
    )
}

fn char_allowed(ch: char, filter: EditFilter) -> bool {
    let alphanumeric = ch.is_ascii_alphanumeric();
    let password_symbol = matches!(
        ch,
        '#' | '$' | '%' | '&' | '!' | '_' | '+' | '-' | '*' | '^' | '@'
    );
    match filter {
        EditFilter::Any => !ch.is_control(),
        EditFilter::Letters | EditFilter::Name => ch.is_ascii_alphabetic(),
        EditFilter::Digits => ch.is_ascii_digit(),
        EditFilter::LettersDigits => alphanumeric,
        EditFilter::Password => alphanumeric || password_symbol,
        EditFilter::Email => alphanumeric || password_symbol || ch == '.',
        EditFilter::Amount => ch.is_ascii_digit(),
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
    inside
}

/// Client keypad layout, `Ctrl_menu.cpp:612-714`: six columns by six rows.
fn grid_key(column: usize, row: usize) -> Option<char> {
    const KEYS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    KEYS.get(row.checked_mul(6)?.checked_add(column)?)
        .map(|byte| *byte as char)
}

fn builtin_effects() -> BTreeMap<String, Vec<Effect>> {
    let mut map: BTreeMap<String, Vec<Effect>> = BTreeMap::new();
    for (file, text) in EFFECT_FILES {
        if let Ok(entries) = parse_effects_text(file, text) {
            for (action, effect) in entries {
                map.entry(action).or_default().push(effect);
            }
        }
    }
    map
}

/// Parses one effects TOML file; public for tests and the editor.
pub fn parse_effects(file: &str, text: &str) -> Result<Vec<(String, Effect)>, String> {
    parse_effects_text(file, text)
}

/// All built-in effect entries, parsed.
pub fn builtin_effect_files() -> Result<Vec<(String, Effect)>, String> {
    let mut out = Vec::new();
    for (file, text) in EFFECT_FILES {
        out.extend(parse_effects_text(file, text)?);
    }
    Ok(out)
}

trait OptionNumberExt {
    fn unwrap_or_min(self, min: Option<i64>) -> i64;
}

impl OptionNumberExt for Option<i64> {
    fn unwrap_or_min(self, min: Option<i64>) -> i64 {
        self.unwrap_or(min.unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::super::eval::DrawKind;
    use super::*;

    fn map(pairs: &[(&str, GuiValue)]) -> GuiValue {
        let mut out = BTreeMap::new();
        for (key, value) in pairs {
            out.insert((*key).to_owned(), value.clone());
        }
        GuiValue::Map(out)
    }

    fn number(value: i64) -> GuiValue {
        GuiValue::Number(value)
    }

    fn item_rows(count: usize) -> GuiValue {
        GuiValue::List(
            (0..count)
                .map(|index| {
                    map(&[
                        ("item.name", GuiValue::Text(format!("Item {}", index + 1))),
                        ("item.price", number(10 + index as i64)),
                        ("item.type", number(1)),
                        ("item.gender", GuiValue::Flag(false)),
                        ("item.icon", GuiValue::Text("game.icon-0".to_owned())),
                        ("item.amount", number(1)),
                        ("item.hovered", GuiValue::Flag(false)),
                    ])
                })
                .collect(),
        )
    }

    fn contents_with(open: &[&str]) -> Contents {
        let mut contents = Contents::samples(builtin());
        for screen in open {
            contents.open.push((*screen).to_owned());
        }
        contents
    }

    fn click_action(run: &mut GuiRun, action: &str) -> Vec<RunEvent> {
        run.script(&[&format!("click {action}")])
    }

    #[test]
    fn effect_files_parse_and_name_known_actions() {
        let effects = builtin_effect_files().expect("builtin effect files parse");
        assert!(effects.len() > 250);
        let data = builtin();
        for (action, effect) in &effects {
            assert!(
                data.actions.contains_key(action),
                "effect names unknown action `{action}`: {effect:?}"
            );
        }
        // No duplicate effect entries are needed for the same action/kind/key.
        assert!(effects.iter().any(|(key, _)| key == "shop.show-buy"));
    }

    #[test]
    fn shop_open_buy_scroll_hover_back_close() {
        let mut contents = contents_with(&["shop"]);
        contents.set("shop.items", item_rows(12));
        contents.set("shop.buy_count", 12);
        contents.set("shop.sell_count", 4);
        contents.set("shop.has_craft_items", false);
        contents.set("shop.npc_name", "Merchant");
        contents.set("shop.page", "menu");
        contents.text("game.Button", "Button");
        contents.text("game.Information", "Information");
        let mut run = GuiRun::from_builtin(contents);
        assert_eq!(run.page("shop").as_deref(), Some("menu"));

        click_action(&mut run, "shop.show-buy");
        assert_eq!(run.page("shop").as_deref(), Some("buy"));

        // Scroll arrow down.
        click_action(&mut run, "shop.scroll-down");
        assert_eq!(run.value("shop.scroll"), Some(&number(1)));
        // Wheel down.
        run.wheel(200, 160, 1);
        assert_eq!(run.value("shop.scroll"), Some(&number(2)));
        // Thumb drag: shop at (49,13), the thumb has moved with the scroll row.
        let current_offset = run
            .value("shop.thumb_offset")
            .and_then(GuiValue::as_number)
            .unwrap_or(0) as i32;
        let (tx, ty) = (49 + 252 + 8, 13 + 58 + current_offset + 8);
        run.pointer_move(tx, ty);
        run.pointer_down(tx, ty, MouseButton::Left);
        run.pointer_move(tx, ty + 100);
        run.pointer_up(tx, ty + 100);
        assert!(
            run.value("shop.scroll")
                .and_then(GuiValue::as_number)
                .unwrap_or(0)
                > 2,
            "thumb drag scrolls the list: {:?}",
            run.value("shop.scroll")
        );
        assert!(
            run.value("shop.thumb_offset")
                .and_then(GuiValue::as_number)
                .unwrap_or(0)
                > 0
        );

        // Hover the first row shows the row hint in the status bar.
        run.pointer_move(49 + 100, 13 + 50 + 10);
        let status = run
            .status_message()
            .expect("hovering a shop row shows a status message");
        assert_eq!(status.key.as_deref(), Some("shop.row-hover"));
        assert!(
            run.events().iter().any(|event| matches!(
                event,
                RunEvent::Message { key: Some(key), .. } if key == "shop.row-hover"
            )),
            "{:?}",
            run.events()
        );

        // Back goes to the menu page; Close hides the shop.
        click_action(&mut run, "shop.back");
        assert_eq!(run.page("shop").as_deref(), Some("menu"));
        click_action(&mut run, "shop.close");
        assert!(!run.is_open("shop"));
    }

    #[test]
    fn inventory_tab_replaces_chat_panel() {
        let mut contents = contents_with(&["main", "hud", "bottom-hud", "panel-chat"]);
        contents.set("main.page", "play");
        contents.set("chat.lines", GuiValue::List(Vec::new()));
        contents.set("inventory.items", item_rows(3));
        let mut run = GuiRun::from_builtin(contents);
        click_action(&mut run, "ui.open-inventory");
        assert!(run.is_open("panel-inventory"));
        assert!(!run.is_open("panel-chat"));
        assert!(run.is_open("main"));
        assert!(run.is_open("bottom-hud"));
    }

    #[test]
    fn message_box_ok_closes_it() {
        let mut contents = contents_with(&["main-menu", "menu-message-box"]);
        contents.set("menu-message-box.page", "plain");
        contents.set("menu.message.title", "Information");
        contents.set("menu.message.line_1", "Hello");
        let mut run = GuiRun::from_builtin(contents);
        click_action(&mut run, "menu.message-close");
        assert!(!run.is_open("menu-message-box"));
        assert!(run.is_open("main-menu"));

        let mut contents = contents_with(&["main", "hud", "bottom-hud", "message-box"]);
        contents.set("main.page", "play");
        contents.set("game.message_buttons", 1);
        contents.set("game.message_kind", 0);
        let mut run = GuiRun::from_builtin(contents);
        click_action(&mut run, "message.close");
        assert!(!run.is_open("message-box"));
    }

    #[test]
    fn create_character_arrows_and_steps() {
        let mut contents = contents_with(&["create-character"]);
        contents.set("menu.preview.gender", 0);
        contents.set("menu.preview.hair_page", 0);
        contents.set("menu.preview.hair_style_count", 20);
        contents.set("menu.preview.next_hair_page", true);
        contents.set("menu.preview.skin_count", 4);
        contents.set("menu.preview.name_max_length", 12);
        let mut run = GuiRun::from_builtin(contents);

        click_action(&mut run, "menu.hair-page-next");
        assert_eq!(run.value("menu.preview.hair_page"), Some(&number(1)));
        click_action(&mut run, "menu.hair-page-prev");
        assert_eq!(run.value("menu.preview.hair_page"), Some(&number(0)));

        click_action(&mut run, "menu.toggle-gender");
        assert_eq!(run.value("menu.preview.gender"), Some(&number(1)));
        click_action(&mut run, "menu.toggle-gender");
        assert_eq!(run.value("menu.preview.gender"), Some(&number(0)));

        click_action(&mut run, "menu.rotate-preview");
        assert_eq!(run.value("menu.preview.direction"), Some(&number(1)));

        click_action(&mut run, "menu.pick-skin");
        // skin-slot-0 is the first matching hit.
        assert_eq!(run.value("menu.preview.skin"), Some(&number(0)));
        click_action(&mut run, "menu.pick-hair-color");
        assert_eq!(run.value("menu.preview.hair_color"), Some(&number(0)));
        click_action(&mut run, "menu.pick-hair-style");
        assert_eq!(run.value("menu.preview.hair_style"), Some(&number(1)));
    }

    #[test]
    fn password_grid_keypad_typing_and_info() {
        let mut contents = contents_with(&["password-grid"]);
        contents.set("menu.password_grid.grid_column", 0);
        contents.set("menu.password_grid.grid_row", 0);
        contents.set("menu.password_grid.password_masked", "");
        let mut run = GuiRun::from_builtin(contents);

        click_action(&mut run, "menu.password-right");
        assert_eq!(
            run.value("menu.password_grid.grid_column"),
            Some(&number(1))
        );
        click_action(&mut run, "menu.password-down");
        assert_eq!(run.value("menu.password_grid.grid_row"), Some(&number(1)));
        click_action(&mut run, "menu.password-left");
        click_action(&mut run, "menu.password-up");
        assert_eq!(
            run.value("menu.password_grid.grid_column"),
            Some(&number(0))
        );
        assert_eq!(run.value("menu.password_grid.grid_row"), Some(&number(0)));

        click_action(&mut run, "menu.password-select");
        assert_eq!(
            run.value("menu.password_grid.password_masked"),
            Some(&GuiValue::Text("*".to_owned()))
        );
        click_action(&mut run, "menu.password-space");
        assert_eq!(
            run.value("menu.password_grid.password_masked"),
            Some(&GuiValue::Text("**".to_owned()))
        );
        click_action(&mut run, "menu.password-delete");
        assert_eq!(
            run.value("menu.password_grid.password_masked"),
            Some(&GuiValue::Text("*".to_owned()))
        );

        click_action(&mut run, "menu.password-grid-info");
        assert!(run.is_open("menu-message-box"));
        assert_eq!(run.page("menu-message-box").as_deref(), Some("plain"));
        assert_eq!(
            run.value("menu.message.shows_image"),
            Some(&GuiValue::Flag(true))
        );
        click_action(&mut run, "menu.message-close");
        assert!(!run.is_open("menu-message-box"));

        // Typing a key from Sys_keyboard.cpp on the password grid reopens the help box.
        run.text("A");
        assert!(run.is_open("menu-message-box"));
    }

    #[test]
    fn amount_slider_and_edit_limits() {
        let mut contents = contents_with(&["amount-box"]);
        contents.set("game.amount_max", 50);
        contents.set("game.amount_text", "1");
        contents.set("game.amount_slider_offset", 0);
        contents.set("game.amount_box_kind", 8);
        let mut run = GuiRun::from_builtin(contents);

        // Knob at screen origin (190,70) + (25,96), grab near its left.
        let (kx, ky) = (190 + 25 + 8, 70 + 97 + 7);
        run.pointer_move(kx, ky);
        run.pointer_down(kx, ky, MouseButton::Left);
        run.pointer_move(190 + 25 + 107 + 8, ky);
        run.pointer_up(190 + 25 + 107 + 8, ky);
        assert_eq!(run.value("game.amount_slider_offset"), Some(&number(107)));
        assert_eq!(
            run.value("game.amount_text"),
            Some(&GuiValue::Text("50".to_owned()))
        );

        // Drag to the middle.
        run.pointer_move(190 + 25 + 8, ky);
        // The knob is now at offset 107, so grab it there.
        let (kx2, ky2) = (190 + 25 + 107 + 8, ky);
        run.pointer_down(kx2, ky2, MouseButton::Left);
        run.pointer_move(190 + 25 + 53 + 8, ky2);
        run.pointer_up(190 + 25 + 53 + 8, ky2);
        assert_eq!(run.value("game.amount_slider_offset"), Some(&number(53)));
        assert_eq!(
            run.value("game.amount_text"),
            Some(&GuiValue::Text("25".to_owned()))
        );
        let _ = ky2;

        // Type a larger amount in the edit: the box caps it at the max and moves the slider.
        run.click(190 + 158 + 20, 70 + 94 + 10);
        assert_eq!(run.focused(), Some("amount-edit"));
        run.text("999");
        assert_eq!(
            run.value("game.amount_text"),
            Some(&GuiValue::Text("50".to_owned()))
        );
        assert_eq!(run.value("game.amount_slider_offset"), Some(&number(107)));

        // Single line amount box rejects letters and spaces.
        run.text("ab 12");
        assert_eq!(
            run.value("game.amount_text"),
            Some(&GuiValue::Text("50".to_owned()))
        );

        // Escape resets the amount box text to its minimum, not empty.
        run.key("Escape");
        assert_eq!(
            run.value("game.amount_text"),
            Some(&GuiValue::Text("1".to_owned()))
        );

        // Cancel closes the amount box.
        click_action(&mut run, "amount.cancel");
        assert!(!run.is_open("amount-box"));
    }

    #[test]
    fn text_box_filters_case_spaces_and_tab() {
        let mut contents = contents_with(&["create-account"]);
        contents.focus("account-name");
        let mut run = GuiRun::from_builtin(contents);
        run.text("  ab  cd12!@345678901234567890");
        let name = run
            .value("menu.account_form.account_name")
            .and_then(GuiValue::as_text)
            .unwrap_or_default()
            .to_owned();
        assert_eq!(name.chars().count(), 16, "name: {name:?}");
        assert!(
            name.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == ' ')
        );
        assert!(!name.starts_with(' '));
        assert!(!name.contains("  "));

        run.key("Tab");
        assert_eq!(run.focused(), Some("password"));
        run.text("abc 123!@");
        assert_eq!(
            run.value("menu.account_form.password"),
            Some(&GuiValue::Text("abc123!@".to_owned()))
        );
        run.key("Escape");
        assert_eq!(
            run.value("menu.account_form.password"),
            Some(&GuiValue::Text(String::new()))
        );

        // First-upper on the character name box.
        let mut contents = contents_with(&["create-character"]);
        contents.focus("name");
        contents.set("menu.create_character.name", "");
        let mut run = GuiRun::from_builtin(contents);
        run.text("aria");
        assert_eq!(
            run.value("menu.create_character.name"),
            Some(&GuiValue::Text("Aria".to_owned()))
        );
    }

    #[test]
    fn dragging_a_window_clamps_to_its_limits() {
        let contents = contents_with(&["shop"]);
        let mut run = GuiRun::from_builtin(contents);
        assert_eq!(run.screen_place("shop"), Some([49, 13]));
        // Empty part of the shop background (between the menu rows and close button).
        run.pointer_move(60, 213);
        run.pointer_down(60, 213, MouseButton::Left);
        run.pointer_move(-1000, -1000);
        run.pointer_up(-1000, -1000);
        assert_eq!(run.screen_place("shop"), Some([10, 8]));
        run.pointer_move(110, 208);
        run.pointer_down(110, 208, MouseButton::Left);
        run.pointer_move(2000, 2000);
        run.pointer_up(2000, 2000);
        assert_eq!(run.screen_place("shop"), Some([346, 19]));
        let _ = run.evaluate();
    }

    #[test]
    fn tips_follow_the_pointer_and_tooltip_screen_opens() {
        // Follow the pointer with the drag picture.
        let mut contents = contents_with(&["drag"]);
        contents.set("inventory.dragging", true);
        contents.set("inventory.drag_icon", "iface.small-icon-1");
        contents.set("drag.item_offset_x", 0);
        contents.set("drag.item_offset_y", 0);
        let mut run = GuiRun::from_builtin(contents);
        run.pointer_move(200, 300);
        let items = run.evaluate();
        let drag = items
            .iter()
            .find(|item| item.element == "drag-item")
            .expect("drag picture drawn");
        match &drag.kind {
            DrawKind::Sprite(sprite) => {
                assert_eq!((sprite.x, sprite.y), (200, 300));
            }
            other => panic!("expected sprite, got {other:?}"),
        }
        run.pointer_move(630, 470);
        let items = run.evaluate();
        let drag = items
            .iter()
            .find(|item| item.element == "drag-item")
            .expect("drag picture drawn");
        if let DrawKind::Sprite(sprite) = &drag.kind {
            assert_eq!((sprite.x, sprite.y), (590, 378));
        }

        // Hovering the inventory grid opens the inventory tooltip popup.
        let mut contents = contents_with(&["main", "hud", "bottom-hud", "panel-inventory"]);
        contents.set("main.page", "play");
        contents.set("inventory.items", item_rows(4));
        contents.set("inventory.tooltip_visible", true);
        contents.set("item_tooltip.lines", item_rows(3));
        contents.set("item_tooltip.line_count", 3);
        let mut run = GuiRun::from_builtin(contents);
        run.pointer_move(102 + 12 + 13, 330 + 9 + 13);
        assert_eq!(run.active_tooltip(), Some("inventory-tooltip"));
        let items = run.evaluate();
        assert!(
            items.iter().any(|item| item.element == "frame"),
            "tooltip frame drawn"
        );
    }

    #[test]
    fn panels_chat_settings_and_player_filter() {
        let mut contents =
            contents_with(&["main", "hud", "bottom-hud", "panel-chat", "panel-settings"]);
        contents.set("main.page", "play");
        contents.set("chat.first_private_name", "Alice");
        contents.set("chat.second_private_name", "");
        contents.set("settings.sound_text", "enabled");
        contents.set("settings.filter_text", "disabled");
        let mut run = GuiRun::from_builtin(contents);
        click_action(&mut run, "chat.show-global");
        assert_eq!(run.page("panel-chat").as_deref(), Some("global"));
        click_action(&mut run, "chat.close-private-1");
        assert_eq!(
            run.value("chat.first_private_name"),
            Some(&GuiValue::Text(String::new()))
        );
        click_action(&mut run, "chat.show-local");
        assert_eq!(run.page("panel-chat").as_deref(), Some("local"));
        click_action(&mut run, "chat.toggle-auto-scroll");
        assert_eq!(run.value("chat.auto_scroll"), Some(&GuiValue::Flag(false)));

        // Settings switches and cycle.
        click_action(&mut run, "settings.toggle-sound");
        assert_eq!(
            run.value("settings.sound_text"),
            Some(&GuiValue::Text("disabled".to_owned()))
        );
        click_action(&mut run, "settings.toggle-sound");
        assert_eq!(
            run.value("settings.sound_text"),
            Some(&GuiValue::Text("enabled".to_owned()))
        );
        click_action(&mut run, "settings.cycle-filter");
        assert_eq!(
            run.value("settings.filter_text"),
            Some(&GuiValue::Text("normal".to_owned()))
        );
        click_action(&mut run, "settings.cycle-filter");
        assert_eq!(
            run.value("settings.filter_text"),
            Some(&GuiValue::Text("exclusive".to_owned()))
        );
        click_action(&mut run, "settings.cycle-filter");
        assert_eq!(
            run.value("settings.filter_text"),
            Some(&GuiValue::Text("disabled".to_owned()))
        );
        click_action(&mut run, "ui.toggle-minimap");
        assert_eq!(run.page("minimap").as_deref(), Some("small"));
        click_action(&mut run, "ui.toggle-minimap");
        assert_eq!(run.page("minimap").as_deref(), Some("full"));

        // Player list filter and tabs.
        let mut contents = contents_with(&["main", "hud", "bottom-hud", "panel-playerlist"]);
        contents.set("main.page", "play");
        contents.set("playerlist.filter", "all");
        contents.set("playerlist.shown", item_rows(3));
        let mut run = GuiRun::from_builtin(contents);
        click_action(&mut run, "playerlist.cycle-filter");
        assert_eq!(
            run.value("playerlist.filter"),
            Some(&GuiValue::Text("friends".to_owned()))
        );
        click_action(&mut run, "ui.open-chat");
        assert!(run.is_open("panel-chat"));
        assert!(!run.is_open("panel-playerlist"));
    }

    #[test]
    fn windows_b_pages_and_close_flows() {
        let mut contents = contents_with(&["quest"]);
        contents.set("quest.page", "progress");
        contents.set("quest.lines", item_rows(2));
        contents.set("quest.history_lines", item_rows(2));
        let mut run = GuiRun::from_builtin(contents);
        click_action(&mut run, "quest.toggle-history");
        assert_eq!(run.page("quest").as_deref(), Some("history"));
        click_action(&mut run, "quest.toggle-history");
        assert_eq!(run.page("quest").as_deref(), Some("progress"));

        let mut contents = contents_with(&["dialog"]);
        contents.set("dialog.page", "talk");
        let mut run = GuiRun::from_builtin(contents);
        click_action(&mut run, "dialog.toggle-quest-list");
        assert_eq!(run.page("dialog").as_deref(), Some("quest-list"));
        click_action(&mut run, "dialog.toggle-quest-list");
        assert_eq!(run.page("dialog").as_deref(), Some("talk"));

        let mut contents = contents_with(&["guild"]);
        contents.set("guild.page", "main");
        let mut run = GuiRun::from_builtin(contents);
        click_action(&mut run, "guild.show-membership");
        assert_eq!(run.page("guild").as_deref(), Some("membership"));
        click_action(&mut run, "guild.show-join");
        assert_eq!(run.page("guild").as_deref(), Some("join"));
        click_action(&mut run, "guild.back");
        assert_eq!(run.page("guild").as_deref(), Some("membership"));
        click_action(&mut run, "guild.back");
        assert_eq!(run.page("guild").as_deref(), Some("main"));
        click_action(&mut run, "guild.close");
        assert!(!run.is_open("guild"));

        let mut contents = contents_with(&["message-board"]);
        contents.set("message-board.page", "write");
        let mut run = GuiRun::from_builtin(contents);
        click_action(&mut run, "message-board.close");
        assert_eq!(run.page("message-board").as_deref(), Some("list"));
        assert!(run.is_open("message-board"));
        click_action(&mut run, "message-board.close");
        assert!(!run.is_open("message-board"));
    }

    #[test]
    fn pointer_move_is_fast_with_main_panel_and_window() {
        let mut contents = contents_with(&["main", "hud", "bottom-hud", "panel-inventory", "shop"]);
        contents.set("main.page", "play");
        contents.set("inventory.items", item_rows(4));
        contents.set("shop.items", item_rows(12));
        contents.set("shop.buy_count", 12);
        contents.set("shop.page", "buy");
        let mut run = GuiRun::from_builtin(contents);
        // Warm up.
        for _ in 0..20 {
            run.pointer_move(500, 120);
        }
        let start = std::time::Instant::now();
        let moves = 200u32;
        for index in 0..moves {
            run.pointer_move(450 + (index as i32 % 100), 100 + (index as i32 % 120));
        }
        let average = start.elapsed() / moves;
        let budget = if cfg!(debug_assertions) {
            std::time::Duration::from_millis(5)
        } else {
            std::time::Duration::from_millis(1)
        };
        assert!(
            average < budget,
            "pointer move averaged {average:?}, over {budget:?}"
        );
    }

    #[test]
    fn drag_and_drop_between_lists_emits_target_action() {
        let mut contents =
            contents_with(&["main", "hud", "bottom-hud", "panel-inventory", "hotkeys"]);
        contents.set("main.page", "play");
        contents.set("inventory.items", item_rows(3));
        contents.set("hotkeys.left_slots", item_rows(8));
        contents.set("hotkeys.right_slots", item_rows(8));
        let mut run = GuiRun::from_builtin(contents);
        // Pick up inventory cell 0 (panel at 102,330; grid at 12,9; cell 26).
        let (sx, sy) = (102 + 12 + 13, 330 + 9 + 13);
        run.pointer_move(sx, sy);
        run.pointer_down(sx, sy, MouseButton::Left);
        // Drop on the first left hotkey slot (hotkeys at 97,135; slots at 18,25; cell 51x46).
        let (dx, dy) = (97 + 18 + 20, 135 + 25 + 20);
        run.pointer_move(dx, dy);
        let events = run.pointer_up(dx, dy);
        assert!(
            events.iter().any(|event| matches!(
                event,
                RunEvent::Action { action, screen, entry: Some(_), .. }
                    if action == "hotkeys.drop-item" && screen == "hotkeys"
            )) || run.events().iter().any(|event| matches!(
                event,
                RunEvent::Action { action, screen, .. }
                    if action == "hotkeys.drop-item" && screen == "hotkeys"
            )),
            "{:?}",
            run.events()
        );
    }
}
