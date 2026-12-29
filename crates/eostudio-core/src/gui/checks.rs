//! Plain-language findings for the GUI data (outside parents, missing
//! references, bad cut-outs, overlapping click areas and the rest).

use std::collections::{BTreeSet, HashMap};

use super::model::*;
use super::template::{TemplatePart, parse_template};

/// One finding from checking a GUI data set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub screen: Option<String>,
    pub element: Option<String>,
    pub kind: &'static str,
    pub message: String,
}

impl Finding {
    fn screen(screen: &str, kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            screen: Some(screen.to_owned()),
            element: None,
            kind,
            message: message.into(),
        }
    }

    fn element(
        screen: &str,
        element: &str,
        kind: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            screen: Some(screen.to_owned()),
            element: Some(element.to_owned()),
            kind,
            message: message.into(),
        }
    }

    fn sprite(sprite: &str, kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            screen: None,
            element: Some(sprite.to_owned()),
            kind,
            message: message.into(),
        }
    }
}

fn collect_value_names(data: &GuiData) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for value in data.values.values() {
        names.insert(value.key.clone());
        for field in &value.fields {
            names.insert(field.key.clone());
        }
    }
    names.extend(
        [
            "item.index",
            "item.row",
            "item.column",
            "item.hovered",
            "item.selected",
        ]
        .into_iter()
        .map(str::to_owned),
    );
    names
}

fn template_refs(template: &str, values: &mut Vec<String>, texts: &mut Vec<String>) {
    if let Ok(parts) = parse_template(template) {
        for part in parts {
            match part {
                TemplatePart::Value { key, .. } => values.push(key),
                TemplatePart::Text(name) => texts.push(name),
                TemplatePart::Literal(_) => {}
            }
        }
    }
}

fn condition_refs(condition: &Condition, values: &mut Vec<String>) {
    match condition {
        Condition::All(items) | Condition::Any(items) => {
            for item in items {
                condition_refs(item, values);
            }
        }
        Condition::Test(test) => {
            if let Subject::Value(key) = &test.subject {
                values.push(key.clone());
            }
            match &test.op {
                ConditionOp::Is(Operand::Value(key))
                | ConditionOp::Not(Operand::Value(key))
                | ConditionOp::MoreThan(Operand::Value(key))
                | ConditionOp::LessThan(Operand::Value(key)) => values.push(key.clone()),
                _ => {}
            }
        }
    }
}

fn check_style_and_color(
    data: &GuiData,
    screen: &str,
    element_id: &str,
    style: Option<&str>,
    color: Option<&str>,
    findings: &mut Vec<Finding>,
) {
    if let Some(style) = style
        && !data.theme.styles.contains_key(style)
    {
        findings.push(Finding::element(
            screen,
            element_id,
            "missing-style",
            format!("Style `{style}` is not in theme.toml."),
        ));
    }
    if let Some(color) = color
        && !color.starts_with('#')
        && !data.theme.colors.contains_key(color)
    {
        findings.push(Finding::element(
            screen,
            element_id,
            "missing-style",
            format!("Color `{color}` is not in theme.toml."),
        ));
    }
}

fn check_sprite_ref(
    data: &GuiData,
    screen: &str,
    element_id: &str,
    key: &str,
    findings: &mut Vec<Finding>,
) {
    if !data.sprites.contains_key(key) {
        findings.push(Finding::element(
            screen,
            element_id,
            "missing-sprite",
            format!("Sprite `{key}` is not in sprites.toml."),
        ));
    }
}

/// Looks up the pixel size of a graphic in a client file.
pub type SizeLookup<'a> = &'a dyn Fn(u32, u32) -> Option<(u32, u32)>;

/// Checks the GUI data. Bitmap sizes are supplied by the caller (for example
/// from the decoded EGF files); `None` skips the cut-out bounds checks.
pub fn check(data: &GuiData, sizes: Option<SizeLookup<'_>>) -> Vec<Finding> {
    let mut findings = Vec::new();
    let value_names = collect_value_names(data);
    let mut known_actions: BTreeSet<&str> = data.actions.keys().map(String::as_str).collect();
    // Actions named by drop rules use the same key namespace.
    for action in data.actions.keys() {
        known_actions.insert(action);
    }

    // Sprites and theme.
    for (name, color) in &data.theme.colors {
        if !color.starts_with('#')
            || color.len() != 7
            || !color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            findings.push(Finding::sprite(
                name,
                "bad-color",
                format!("Theme color `{name}` should be a color like #rrggbb."),
            ));
        }
    }
    for (name, style) in &data.theme.styles {
        if !style.color.starts_with('#') && !data.theme.colors.contains_key(&style.color) {
            findings.push(Finding::sprite(
                name,
                "missing-style",
                format!(
                    "Style `{name}` uses color `{}` which is not in theme.toml.",
                    style.color
                ),
            ));
        }
    }
    for sprite in data.sprites.values() {
        if let Some(sizes) = sizes
            && let Some((width, height)) = sizes(sprite.file, sprite.graphic)
        {
            let mut rects: Vec<(&str, Rect)> = vec![("rect", sprite.rect)];
            for (state, rect) in &sprite.states {
                rects.push((state.as_str(), *rect));
            }
            for (name, rect) in rects {
                if rect[0] < 0
                    || rect[1] < 0
                    || rect[2] <= 0
                    || rect[3] <= 0
                    || rect[0] + rect[2] > width as i32
                    || rect[1] + rect[3] > height as i32
                {
                    findings.push(Finding::sprite(
                        &sprite.key,
                        "cut-out-outside-bitmap",
                        format!(
                            "{} `{name}` is [{}, {}, {}, {}] but gfx{:03} graphic {} is {width} x {height}.",
                            sprite.key, rect[0], rect[1], rect[2], rect[3], sprite.file, sprite.graphic
                        ),
                    ));
                }
            }
        }
    }

    // Values, actions, messages, texts.
    for value in data.values.values() {
        for field in &value.fields {
            if !field.key.contains('.') && field.key.is_empty() {
                findings.push(Finding::sprite(
                    &value.key,
                    "missing-value",
                    format!("Value `{}` has a field with an empty key.", value.key),
                ));
            }
        }
        if value.kind == ValueType::Graphic {
            for choice in &value.choices {
                if !data.sprites.contains_key(choice) {
                    findings.push(Finding::sprite(
                        &value.key,
                        "missing-sprite",
                        format!("Choice sprite `{choice}` is not in sprites.toml."),
                    ));
                }
            }
        }
    }
    for action in data.actions.values() {
        for screen in action.opens.iter().chain(&action.closes) {
            if !data.screens.contains_key(screen) {
                findings.push(Finding::sprite(
                    &action.key,
                    "missing-screen",
                    format!(
                        "Action `{}` names screen `{screen}` which does not exist.",
                        action.key
                    ),
                ));
            }
        }
        for message in &action.messages {
            if !data.messages.messages.contains_key(message) {
                findings.push(Finding::sprite(
                    &action.key,
                    "missing-message",
                    format!(
                        "Action `{}` names message `{message}` which is not in messages.toml.",
                        action.key
                    ),
                ));
            }
        }
    }
    for message in data.messages.messages.values() {
        if let Some(category) = &message.category
            && !data.messages.categories.contains_key(category)
        {
            findings.push(Finding::sprite(
                &message.key,
                "missing-message-category",
                format!(
                    "Message `{}` uses category `{category}` which is not defined.",
                    message.key
                ),
            ));
        }
        let mut values = Vec::new();
        let mut texts = Vec::new();
        template_refs(&message.text, &mut values, &mut texts);
        for key in values {
            if !value_names.contains(&key) {
                findings.push(Finding::sprite(
                    &message.key,
                    "missing-value",
                    format!(
                        "Message `{}` uses value `{key}` which does not exist.",
                        message.key
                    ),
                ));
            }
        }
        for key in texts {
            if !data.texts.contains_key(&key) {
                findings.push(Finding::sprite(
                    &message.key,
                    "missing-text",
                    format!(
                        "Message `{}` uses text `{key}` which is not in texts.toml.",
                        message.key
                    ),
                ));
            }
        }
    }

    // Screens.
    for screen in data.screens.values() {
        check_screen(data, screen, &value_names, &known_actions, &mut findings);
    }
    let mut accepted: std::collections::BTreeMap<(String, String), Vec<String>> =
        std::collections::BTreeMap::new();
    for sprite in data.sprites.values() {
        if !sprite.accept.is_empty() {
            accepted.insert((String::new(), sprite.key.clone()), sprite.accept.clone());
        }
    }
    for screen in data.screens.values() {
        for element in &screen.elements {
            if !element.accept.is_empty() {
                accepted.insert(
                    (screen.key.clone(), element.id.clone()),
                    element.accept.clone(),
                );
            }
        }
    }
    findings.retain(|finding| {
        if let Some(element) = &finding.element
            && let Some(kinds) =
                accepted.get(&(finding.screen.clone().unwrap_or_default(), element.clone()))
            && kinds.iter().any(|kind| kind == finding.kind)
        {
            return false;
        }
        true
    });
    findings
}

/// Values the runtime engine can create for any screen (`<screen>.scroll`).
pub fn effect_value_exists(data: &GuiData, key: &str) -> bool {
    if data.values.contains_key(key) {
        return true;
    }
    if let Some(screen) = key.strip_suffix(".scroll") {
        return data.screens.contains_key(screen);
    }
    if let Some(screen) = key.strip_suffix(".page") {
        return data
            .screens
            .get(screen)
            .is_some_and(|screen| !screen.pages.is_empty());
    }
    false
}

/// Checks an `effects.<area>.toml` list against the GUI data.
pub fn check_effects(data: &GuiData, effects: &[(String, Effect)]) -> Vec<Finding> {
    let value_names = collect_value_names(data);
    let mut findings = Vec::new();
    let mut unknown = |action: &str, kind: &'static str, message: String| {
        findings.push(Finding::sprite(action, kind, message));
    };
    for (action, effect) in effects {
        if !data.actions.contains_key(action) {
            unknown(
                action,
                "unknown-action",
                format!("Effect names unknown action `{action}`."),
            );
            continue;
        }
        let mut refs = Vec::new();
        for condition in &effect.when {
            condition_refs(condition, &mut refs);
        }
        for key in &refs {
            if !value_names.contains(key) && !effect_value_exists(data, key) {
                unknown(
                    action,
                    "unknown-value",
                    format!("Effect `{action}` condition names unknown value `{key}`."),
                );
            }
        }
        match &effect.kind {
            EffectKind::Open { screen, page } => {
                if let Some(target) = data.screens.get(screen) {
                    if let Some(page) = page
                        && !target.pages.contains(page)
                    {
                        unknown(
                            action,
                            "unknown-page",
                            format!(
                                "Effect `{action}` opens screen `{screen}` on unknown page `{page}`."
                            ),
                        );
                    }
                } else {
                    unknown(
                        action,
                        "unknown-screen",
                        format!("Effect `{action}` names unknown screen `{screen}`."),
                    );
                }
            }
            EffectKind::Close {
                screen: Some(screen),
            } => {
                if !data.screens.contains_key(screen) {
                    unknown(
                        action,
                        "unknown-screen",
                        format!("Effect `{action}` names unknown screen `{screen}`."),
                    );
                }
            }
            EffectKind::Close { screen: None } => {}
            EffectKind::Page { screen, page } => {
                if let Some(target) = data.screens.get(screen) {
                    if !target.pages.contains(page) {
                        unknown(
                            action,
                            "unknown-page",
                            format!(
                                "Effect `{action}` names unknown page `{page}` of screen `{screen}`."
                            ),
                        );
                    }
                } else {
                    unknown(
                        action,
                        "unknown-screen",
                        format!("Effect `{action}` names unknown screen `{screen}`."),
                    );
                }
            }
            EffectKind::Set {
                value,
                value_from,
                base,
                max_from,
                ..
            } => {
                if !value_names.contains(value) && !effect_value_exists(data, value) {
                    unknown(
                        action,
                        "unknown-value",
                        format!("Effect `{action}` names unknown value `{value}`."),
                    );
                }
                let referenced: Vec<(&str, Option<&str>)> = vec![
                    ("value_from", value_from.as_deref()),
                    ("base", base.as_deref()),
                    ("max_from", max_from.as_deref()),
                ];
                for (field, key) in referenced {
                    let Some(key) = key else { continue };
                    let key = if field == "value_from" {
                        match key {
                            "item.index" | "element.index" | "element.suffix" => continue,
                            other => other.strip_prefix("value:").unwrap_or(other),
                        }
                    } else {
                        key
                    };
                    if !value_names.contains(key) && !effect_value_exists(data, key) {
                        unknown(
                            action,
                            "unknown-value",
                            format!("Effect `{action}` `{field}` names unknown value `{key}`."),
                        );
                    }
                }
            }
            EffectKind::Toggle { value } | EffectKind::Step { value, .. } => {
                if !value_names.contains(value) && !effect_value_exists(data, value) {
                    unknown(
                        action,
                        "unknown-value",
                        format!("Effect `{action}` names unknown value `{value}`."),
                    );
                }
            }
            EffectKind::Focus { element } => {
                if let Some(element) = element
                    && !data
                        .screens
                        .values()
                        .any(|screen| screen.elements.iter().any(|item| item.id == *element))
                {
                    unknown(
                        action,
                        "unknown-element",
                        format!("Effect `{action}` focuses unknown element `{element}`."),
                    );
                }
            }
            EffectKind::Message { message } => {
                if !data.messages.messages.contains_key(message) {
                    unknown(
                        action,
                        "unknown-message",
                        format!("Effect `{action}` names unknown message `{message}`."),
                    );
                }
            }
            EffectKind::Sound { sound } => {
                if !data.sounds.contains_key(sound) {
                    unknown(
                        action,
                        "unknown-sound",
                        format!("Effect `{action}` names unknown sound `{sound}`."),
                    );
                }
            }
            EffectKind::Select { list } => {
                let is_value = value_names.contains(list);
                let is_element = data
                    .screens
                    .values()
                    .any(|screen| screen.elements.iter().any(|element| element.id == *list));
                if !is_value && !is_element {
                    unknown(
                        action,
                        "unknown-value",
                        format!("Effect `{action}` selects unknown list `{list}`."),
                    );
                }
            }
            EffectKind::Keypad {
                operation,
                value,
                column,
                row,
                ..
            } => {
                if !value_names.contains(value) && !effect_value_exists(data, value) {
                    unknown(
                        action,
                        "unknown-value",
                        format!("Effect `{action}` names unknown value `{value}`."),
                    );
                }
                if !matches!(operation.as_str(), "select" | "space" | "delete") {
                    unknown(
                        action,
                        "unknown-keypad-operation",
                        format!("Effect `{action}` has unknown keypad operation `{operation}`."),
                    );
                }
                for key in [column, row].into_iter().flatten() {
                    if !value_names.contains(key) && !effect_value_exists(data, key) {
                        unknown(
                            action,
                            "unknown-value",
                            format!("Effect `{action}` names unknown value `{key}`."),
                        );
                    }
                }
            }
            EffectKind::Type { element, .. } => {
                if !data
                    .screens
                    .values()
                    .any(|screen| screen.elements.iter().any(|item| item.id == *element))
                {
                    unknown(
                        action,
                        "unknown-element",
                        format!("Effect `{action}` types into unknown element `{element}`."),
                    );
                }
            }
        }
    }
    findings
}

fn effective_rect(element: &Element, rect: Rect) -> Rect {
    if element.kind == ElementKind::Label {
        match element.align.unwrap_or(Align::Left) {
            Align::Center => [rect[0] - rect[2] / 2, rect[1], rect[2], rect[3]],
            Align::Right => [rect[0] - rect[2], rect[1], rect[2], rect[3]],
            _ => rect,
        }
    } else {
        rect
    }
}

fn absolute_relative_origin(screen: &Screen, element: &Element) -> [i32; 2] {
    let mut origin = [screen.rect[0], screen.rect[1]];
    let mut cursor = element.parent.as_deref();
    let mut guard = 0;
    while let Some(parent_id) = cursor {
        guard += 1;
        if guard > 16 {
            break;
        }
        let Some(parent) = screen
            .elements
            .iter()
            .find(|candidate| candidate.id == parent_id)
        else {
            break;
        };
        origin[0] += parent.rect[0];
        origin[1] += parent.rect[1];
        if parent.kind == ElementKind::List {
            if let Some(places) = &parent.places
                && let Some(first) = places.values().next().and_then(|items| items.first())
            {
                origin[0] += first[0];
                origin[1] += first[1];
            }
            break;
        }
        cursor = parent.parent.as_deref();
    }
    origin
}

fn contains_rect(outer: Rect, inner: Rect) -> bool {
    inner[0] >= outer[0]
        && inner[1] >= outer[1]
        && inner[0] + inner[2] <= outer[0] + outer[2]
        && inner[1] + inner[3] <= outer[1] + outer[3]
}

fn rect_overlap(a: Rect, b: Rect) -> Option<Rect> {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    if x1 > x0 && y1 > y0 {
        Some([x0, y0, x1 - x0, y1 - y0])
    } else {
        None
    }
}

fn rect_gap(a: Rect, b: Rect) -> i32 {
    let dx = if a[0] + a[2] < b[0] {
        b[0] - (a[0] + a[2])
    } else if b[0] + b[2] < a[0] {
        a[0] - (b[0] + b[2])
    } else {
        0
    };
    let dy = if a[1] + a[3] < b[1] {
        b[1] - (a[1] + a[3])
    } else if b[1] + b[3] < a[1] {
        a[1] - (b[1] + b[3])
    } else {
        0
    };
    dx.max(dy).max(0)
}

fn condition_values(conditions: &[Condition]) -> Option<HashMap<String, Vec<(String, String)>>> {
    // A lightweight satisfiability check used for overlapping click areas:
    // returns per-value constraints when the condition is a plain AND list.
    let mut map: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for condition in conditions {
        match condition {
            Condition::Test(test) => {
                let Subject::Value(key) = &test.subject else {
                    continue;
                };
                let desc = match &test.op {
                    ConditionOp::Is(op) => Some(("is", operand_token(op))),
                    ConditionOp::Not(op) => Some(("not", operand_token(op))),
                    ConditionOp::MoreThan(op) => Some(("more", operand_token(op))),
                    ConditionOp::LessThan(op) => Some(("less", operand_token(op))),
                    ConditionOp::Empty(_) => None,
                };
                if let Some((kind, token)) = desc {
                    map.entry(key.clone())
                        .or_default()
                        .push((kind.to_owned(), token));
                }
            }
            Condition::All(items) => {
                if let Some(inner) = condition_values(items) {
                    for (key, list) in inner {
                        map.entry(key).or_default().extend(list);
                    }
                }
            }
            Condition::Any(_) => {}
        }
    }
    Some(map)
}

fn operand_token(operand: &Operand) -> String {
    match operand {
        Operand::Literal(OperandValue::Text(text)) => format!("t:{text}"),
        Operand::Literal(OperandValue::Number(number)) => format!("n:{number}"),
        Operand::Literal(OperandValue::Flag(flag)) => format!("b:{flag}"),
        Operand::Value(key) => format!("v:{key}"),
    }
}

fn constraints_conflict(
    a: &HashMap<String, Vec<(String, String)>>,
    b: &HashMap<String, Vec<(String, String)>>,
) -> bool {
    for (key, left) in a {
        let Some(right) = b.get(key) else {
            continue;
        };
        for (ak, av) in left {
            for (bk, bv) in right {
                if ak == "is" && bk == "is" && av != bv {
                    return true;
                }
                if ak == "is" && bk == "not" && av == bv {
                    return true;
                }
                if bk == "is" && ak == "not" && av == bv {
                    return true;
                }
                if ak == "not" && bk == "not" && av != bv {
                    // Both excluding different values can still both hold.
                }
                if let (Some(av_n), Some(bv_n)) = (parse_num(av), parse_num(bv)) {
                    if ak == "is" && bk == "more" && av_n <= bv_n {
                        return true;
                    }
                    if bk == "is" && ak == "more" && bv_n <= av_n {
                        return true;
                    }
                    if ak == "is" && bk == "less" && av_n >= bv_n {
                        return true;
                    }
                    if bk == "is" && ak == "less" && bv_n >= av_n {
                        return true;
                    }
                    if (ak == "more" && bk == "less" || ak == "less" && bk == "more")
                        && av_n == bv_n
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn parse_num(token: &str) -> Option<i64> {
    token.strip_prefix("n:")?.parse().ok()
}

fn conditions_may_hold_together(a: &[Condition], b: &[Condition]) -> bool {
    if has_any(a) || has_any(b) {
        return true;
    }
    match (condition_values(a), condition_values(b)) {
        (Some(left), Some(right)) => !constraints_conflict(&left, &right),
        _ => true,
    }
}

fn has_any(conditions: &[Condition]) -> bool {
    conditions.iter().any(|condition| match condition {
        Condition::Any(_) => true,
        Condition::All(items) => has_any(items),
        Condition::Test(_) => false,
    })
}

fn check_screen(
    data: &GuiData,
    screen: &Screen,
    value_names: &BTreeSet<String>,
    known_actions: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    let screen_key = screen.key.as_str();
    let mut ids: HashMap<&str, usize> = HashMap::new();
    for element in &screen.elements {
        *ids.entry(element.id.as_str()).or_default() += 1;
    }
    for (id, count) in ids {
        if count > 1 {
            findings.push(Finding::element(
                screen_key,
                id,
                "doubled-id",
                format!("Element id `{id}` is used {count} times on this screen."),
            ));
        }
    }
    // Screen-level references.
    let mut values = Vec::new();
    for condition in &screen.when {
        condition_refs(condition, &mut values);
    }
    for layout in &screen.layouts {
        for condition in &layout.when {
            condition_refs(condition, &mut values);
        }
    }
    let mut seen_behind: Vec<&str> = Vec::new();
    for key in &screen.behind {
        if key == screen_key {
            findings.push(Finding::screen(
                screen_key,
                "behind-self",
                "The screen's `behind` list names the screen itself.",
            ));
        } else if !data.screens.contains_key(key) {
            findings.push(Finding::screen(
                screen_key,
                "missing-screen",
                format!("The screen's `behind` list names screen `{key}` which does not exist."),
            ));
        } else if seen_behind.contains(&key.as_str()) {
            findings.push(Finding::screen(
                screen_key,
                "doubled-behind",
                format!("The screen's `behind` list names `{key}` twice."),
            ));
        }
        seen_behind.push(key);
    }
    for key in &screen.closes {
        if !data.screens.contains_key(key) {
            findings.push(Finding::screen(
                screen_key,
                "missing-screen",
                format!("The screen's `closes` list names screen `{key}` which does not exist."),
            ));
        }
    }
    for preview in &screen.previews {
        for key in &preview.open {
            if !data.screens.contains_key(key) {
                findings.push(Finding::screen(
                    screen_key,
                    "missing-screen",
                    format!(
                        "Preview `{}` opens screen `{key}` which does not exist.",
                        preview.name
                    ),
                ));
            }
        }
    }
    for key in values {
        if !value_names.contains(&key)
            && key != format!("{screen_key}.page")
            && key != format!("{screen_key}.scroll")
        {
            findings.push(Finding::screen(
                screen_key,
                "missing-value",
                format!("The screen's condition uses value `{key}` which does not exist."),
            ));
        }
    }

    let screen_rect = [0, 0, 640, 480];
    let mut max_width = screen.rect[2];
    let mut max_height = screen.rect[3];
    for layout in &screen.layouts {
        max_width = max_width.max(layout.rect[2]);
        max_height = max_height.max(layout.rect[3]);
    }
    let root_rect = [0, 0, max_width, max_height];
    let mut clickable: Vec<(String, Rect, Vec<Condition>, &'static str)> = Vec::new();
    for element in &screen.elements {
        let el = element.id.as_str();
        if element.kind == ElementKind::Picture {
            let kind_name = element.picture_kind.as_deref().unwrap_or("item-icon");
            if !data.theme.picture_kinds.contains_key(kind_name) {
                findings.push(Finding::element(
                    screen_key,
                    el,
                    "missing-picture-kind",
                    format!("Picture kind `{kind_name}` is not in theme.toml."),
                ));
            }
        }
        // Edit box look.
        if element.kind == ElementKind::Edit {
            let look_name = element.look.as_deref().unwrap_or("standard");
            match data.theme.edit_looks.get(look_name) {
                None => findings.push(Finding::element(
                    screen_key,
                    el,
                    "missing-edit-look",
                    format!("Edit look `{look_name}` is not in theme.toml."),
                )),
                Some(look) => {
                    let mut sprite_keys: Vec<&str> = Vec::new();
                    if let Some(key) = &look.body {
                        sprite_keys.push(key);
                    }
                    if let Some(key) = &look.end {
                        sprite_keys.push(key);
                    }
                    if let Some(strength) = &look.strength {
                        sprite_keys.push(&strength.sprite);
                        sprite_keys.push(&strength.back);
                        sprite_keys.push(&strength.fill);
                    }
                    for key in sprite_keys {
                        if !data.sprites.contains_key(key) {
                            findings.push(Finding::element(
                                screen_key,
                                el,
                                "missing-sprite",
                                format!(
                                    "Edit look `{look_name}` names sprite `{key}` which does not exist."
                                ),
                            ));
                        }
                    }
                    let mut colors: Vec<&str> = Vec::new();
                    if let Some(rounded) = &look.rounded {
                        colors.push(&rounded.fill);
                        colors.push(&rounded.line);
                        if let Some(inner) = &rounded.inner_line {
                            colors.push(inner);
                        }
                    }
                    if let Some(strength) = &look.strength {
                        colors.extend(strength.colors.iter().map(String::as_str));
                    }
                    for color in colors {
                        if !color.starts_with('#') && !data.theme.colors.contains_key(color) {
                            findings.push(Finding::element(
                                screen_key,
                                el,
                                "missing-color",
                                format!(
                                    "Edit look `{look_name}` names color `{color}` which is not in theme.toml."
                                ),
                            ));
                        }
                    }
                }
            }
        }
        // Parent exists?
        if let Some(parent) = &element.parent
            && !screen
                .elements
                .iter()
                .any(|candidate| &candidate.id == parent)
        {
            findings.push(Finding::element(
                screen_key,
                el,
                "missing-element",
                format!("Parent `{parent}` does not exist on this screen."),
            ));
        }
        // Static geometry within parent and screen.
        let rel_rect = effective_rect(element, element.rect);
        let (parent_rect, parent_name) = if let Some(parent_id) = &element.parent {
            if let Some(parent) = screen
                .elements
                .iter()
                .find(|candidate| &candidate.id == parent_id)
            {
                if parent.kind == ElementKind::List {
                    let cell = parent.cell.unwrap_or([parent.rect[2], parent.rect[3]]);
                    ([0, 0, cell[0], cell[1]], format!("list `{parent_id}` cell"))
                } else {
                    (
                        [0, 0, parent.rect[2], parent.rect[3]],
                        format!("parent `{parent_id}`"),
                    )
                }
            } else {
                (root_rect, "screen".to_owned())
            }
        } else {
            (root_rect, "screen".to_owned())
        };
        let zero_list_cell = element.parent.as_deref().is_some_and(|parent_id| {
            screen
                .elements
                .iter()
                .find(|candidate| candidate.id == parent_id)
                .is_some_and(|parent| {
                    parent.kind == ElementKind::List
                        && parent.cell.is_some_and(|cell| cell[0] <= 0 || cell[1] <= 0)
                })
        });
        if !zero_list_cell && !contains_rect(parent_rect, rel_rect) {
            findings.push(Finding::element(
                screen_key,
                el,
                "outside-parent",
                format!(
                    "Element `{el}` at [{}, {}, {}, {}] is outside its {parent_name}.",
                    rel_rect[0], rel_rect[1], rel_rect[2], rel_rect[3]
                ),
            ));
        }
        let origin = absolute_relative_origin(screen, element);
        let absolute = [
            origin[0] + rel_rect[0],
            origin[1] + rel_rect[1],
            rel_rect[2],
            rel_rect[3],
        ];
        if !contains_rect(screen_rect, absolute) {
            findings.push(Finding::element(
                screen_key,
                el,
                "outside-screen",
                format!(
                    "Element `{el}` at [{}, {}, {}, {}] is outside the screen.",
                    absolute[0], absolute[1], absolute[2], absolute[3]
                ),
            ));
        }
        // Click area far from picture.
        for (label, hit_opt) in [("hit", element.hit), ("hover_hit", element.hover_hit)] {
            if let Some(hit) = hit_opt
                && element.hit_shape.is_none()
            {
                let gap = rect_gap(element.rect, hit);
                if gap > 16 {
                    findings.push(Finding::element(
                        screen_key,
                        el,
                        "hit-far-from-picture",
                        format!(
                            "The {label} area of `{el}` is {gap} pixels away from the picture."
                        ),
                    ));
                }
            }
        }
        // Style and color.
        check_style_and_color(
            data,
            screen_key,
            el,
            element.style.as_deref(),
            element.color.as_deref(),
            findings,
        );
        // Value references and templates.
        let mut refs = Vec::new();
        let mut texts = Vec::new();
        if let Some(text) = &element.text {
            template_refs(text, &mut refs, &mut texts);
        }
        if let Some(caption) = &element.caption {
            template_refs(caption, &mut refs, &mut texts);
        }
        if let Some(hint) = &element.hint {
            if !hint.contains('{')
                && hint.contains('.')
                && !data.messages.messages.contains_key(hint)
            {
                findings.push(Finding::element(
                    screen_key,
                    el,
                    "missing-message",
                    format!("Hint `{hint}` is not a message in messages.toml."),
                ));
            }
            template_refs(hint, &mut refs, &mut texts);
        }
        for condition in &element.when {
            condition_refs(condition, &mut refs);
        }
        for rule in &element.shift {
            refs.push(rule.value.clone());
        }
        for case in &element.cases {
            for condition in &case.when {
                condition_refs(condition, &mut refs);
            }
            if let Some(text) = &case.fields.text {
                template_refs(text, &mut refs, &mut texts);
            }
            if let Some(caption) = &case.fields.caption {
                template_refs(caption, &mut refs, &mut texts);
            }
            if let Some(Some(hint)) = &case.fields.hint {
                template_refs(hint, &mut refs, &mut texts);
            }
            check_style_and_color(
                data,
                screen_key,
                el,
                case.fields.style.as_deref(),
                case.fields.color.as_deref(),
                findings,
            );
        }
        let in_list = element
            .parent
            .as_deref()
            .and_then(|parent| {
                screen
                    .elements
                    .iter()
                    .find(|candidate| candidate.id == parent)
            })
            .is_some_and(|parent| parent.kind == ElementKind::List);
        for value_key in [
            element.source.as_deref(),
            element.sprite_value.as_deref(),
            element.color_value.as_deref(),
            element.style_value.as_deref(),
            element.alpha_value.as_deref(),
            element.offset.as_deref(),
            element.value.as_deref(),
            element.min.as_ref().and_then(|v| match v {
                NumericRef::Value(k) => Some(k.as_str()),
                _ => None,
            }),
            element.max.as_ref().and_then(|v| match v {
                NumericRef::Value(k) => Some(k.as_str()),
                _ => None,
            }),
        ]
        .into_iter()
        .flatten()
        {
            refs.push(value_key.to_owned());
        }
        for numeric in [
            &element.frame,
            &element.width,
            &element.height,
            &element.cell_height,
            &element.position,
        ]
        .into_iter()
        .flatten()
        {
            if let NumericRef::Value(key) = numeric {
                refs.push(key.clone());
            }
        }
        if let Some(NumericRef::Value(key)) = &element.direction
            && !matches!(key.as_str(), "left" | "right" | "up" | "down")
        {
            refs.push(key.clone());
        }
        if let Some(StateRef::Value(key)) = &element.state {
            refs.push(key.clone());
        }
        if let Some(span) = &element.span {
            refs.push(span.columns.clone());
            refs.push(span.rows.clone());
        }
        for case in &element.cases {
            for value_key in [
                case.fields.source.as_deref(),
                case.fields.sprite_value.as_deref(),
                case.fields.color_value.as_deref(),
                case.fields.style_value.as_deref(),
                case.fields.alpha_value.as_deref(),
                case.fields.offset.as_deref(),
                case.fields.value.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                refs.push(value_key.to_owned());
            }
            for numeric in [
                &case.fields.frame,
                &case.fields.width,
                &case.fields.height,
                &case.fields.cell_height,
                &case.fields.position,
            ]
            .into_iter()
            .flatten()
            {
                if let NumericRef::Value(key) = numeric {
                    refs.push(key.clone());
                }
            }
            if let Some(NumericRef::Value(key)) = &case.fields.direction
                && !matches!(key.as_str(), "left" | "right" | "up" | "down")
            {
                refs.push(key.clone());
            }
            if let Some(StateRef::Value(key)) = &case.fields.state {
                refs.push(key.clone());
            }
            if let Some(Some(tooltip)) = &case.fields.tooltip
                && !data.screens.contains_key(&tooltip.screen)
            {
                findings.push(Finding::element(
                    screen_key,
                    el,
                    "missing-screen",
                    format!("Tooltip screen `{}` does not exist.", tooltip.screen),
                ));
            }
        }
        let literal_sprite_ok =
            |key: &str| element.kind == ElementKind::Picture && data.sprites.contains_key(key);
        if !in_list {
            for key in &refs {
                if !value_names.contains(key)
                    && !literal_sprite_ok(key)
                    && *key != format!("{screen_key}.page")
                    && *key != format!("{screen_key}.scroll")
                {
                    findings.push(Finding::element(
                        screen_key,
                        el,
                        "missing-value",
                        format!("Element `{el}` uses value `{key}` which does not exist."),
                    ));
                }
            }
        } else {
            for key in &refs {
                if !value_names.contains(key)
                    && !literal_sprite_ok(key)
                    && !key.starts_with("item.")
                {
                    findings.push(Finding::element(
                        screen_key,
                        el,
                        "missing-value",
                        format!("Element `{el}` uses value `{key}` which does not exist."),
                    ));
                }
            }
        }
        for key in &texts {
            if !data.texts.contains_key(key) {
                findings.push(Finding::element(
                    screen_key,
                    el,
                    "missing-text",
                    format!("Element `{el}` uses text `{key}` which is not in texts.toml."),
                ));
            }
        }
        // Missing sprite/action references.
        if let Some(sprite) = &element.sprite {
            check_sprite_ref(data, screen_key, el, sprite, findings);
        }
        for case in &element.cases {
            if let Some(sprite) = &case.fields.sprite {
                check_sprite_ref(data, screen_key, el, sprite, findings);
            }
        }
        for part in [&element.up, &element.down, &element.thumb]
            .into_iter()
            .flatten()
        {
            check_sprite_ref(data, screen_key, el, &part.sprite, findings);
            if let Some(action) = &part.action
                && !known_actions.contains(action.as_str())
            {
                findings.push(Finding::element(
                    screen_key,
                    el,
                    "missing-action",
                    format!("Element `{el}` uses action `{action}` which is not in actions.toml."),
                ));
            }
        }
        if let Some(knob) = &element.knob {
            check_sprite_ref(data, screen_key, el, &knob.sprite, findings);
        }
        for action in [
            element.action.as_deref(),
            element.right_action.as_deref(),
            element.double_action.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if !known_actions.contains(action) {
                findings.push(Finding::element(
                    screen_key,
                    el,
                    "missing-action",
                    format!("Element `{el}` uses action `{action}` which is not in actions.toml."),
                ));
            }
        }
        for case in &element.cases {
            for action in [
                case.fields.action.as_ref().and_then(|a| a.as_deref()),
                case.fields.right_action.as_ref().and_then(|a| a.as_deref()),
                case.fields
                    .double_action
                    .as_ref()
                    .and_then(|a| a.as_deref()),
            ]
            .into_iter()
            .flatten()
            {
                if !known_actions.contains(action) {
                    findings.push(Finding::element(
                        screen_key,
                        el,
                        "missing-action",
                        format!(
                            "Element `{el}` uses action `{action}` which is not in actions.toml."
                        ),
                    ));
                }
            }
        }
        for rule in &element.drop {
            if !known_actions.contains(rule.action.as_str()) {
                findings.push(Finding::element(
                    screen_key,
                    el,
                    "missing-action",
                    format!(
                        "Element `{el}` drops onto action `{}` which is not in actions.toml.",
                        rule.action
                    ),
                ));
            }
        }
        if let Some(tooltip) = &element.tooltip
            && !data.screens.contains_key(&tooltip.screen)
        {
            findings.push(Finding::element(
                screen_key,
                el,
                "missing-screen",
                format!("Tooltip screen `{}` does not exist.", tooltip.screen),
            ));
        }
        // List fit.
        if element.kind == ElementKind::List {
            let rows = element.rows.unwrap_or(0).max(0);
            let columns = element.columns.unwrap_or(1).max(0);
            let cell = element.cell.unwrap_or([0, 0]);
            if element.places.is_some() {
                if let Some(places) = &element.places {
                    for positions in places.values() {
                        for pos in positions {
                            if pos[0] < 0
                                || pos[1] < 0
                                || pos[0] + cell[0] > element.rect[2]
                                || pos[1] + cell[1] > element.rect[3]
                            {
                                findings.push(Finding::element(
                                    screen_key,
                                    el,
                                    "list-does-not-fit",
                                    format!(
                                        "List `{el}` has a placed entry at [{}, {}] that does not fit its window.",
                                        pos[0], pos[1]
                                    ),
                                ));
                                break;
                            }
                        }
                    }
                }
            } else if rows * cell[1] > element.rect[3] || columns * cell[0] > element.rect[2] {
                findings.push(Finding::element(
                    screen_key,
                    el,
                    "list-does-not-fit",
                    format!(
                        "List `{el}` needs {} x {} pixels for its cells but its box is {} x {}.",
                        columns * cell[0],
                        rows * cell[1],
                        element.rect[2],
                        element.rect[3]
                    ),
                ));
            }
        }
        // Click area variants for overlap checking.
        if element.cases.is_empty() {
            if let Some((rect, shape)) =
                element_hit_area(data, screen, element, element.rect, element.hit)
                && shape.is_none()
            {
                clickable.push((el.to_owned(), rect, element.when.clone(), "base"));
            }
        } else {
            for case in &element.cases {
                let mut resolved = element.clone();
                resolved.apply_case(&case.fields);
                if let Some((rect, shape)) =
                    element_hit_area(data, screen, &resolved, resolved.rect, resolved.hit)
                    && shape.is_none()
                {
                    clickable.push((el.to_owned(), rect, case.when.clone(), "case"));
                }
            }
        }
    }
    // Overlapping click areas of different simultaneously visible elements.
    let mut reported: BTreeSet<(String, String)> = BTreeSet::new();
    for left in 0..clickable.len() {
        for right in left + 1..clickable.len() {
            let (left_id, left_rect, left_when, _) = &clickable[left];
            let (right_id, right_rect, right_when, _) = &clickable[right];
            if left_id == right_id {
                continue;
            }
            if rect_overlap(*left_rect, *right_rect).is_some()
                && conditions_may_hold_together(left_when, right_when)
            {
                let pair = if left_id < right_id {
                    (left_id.clone(), right_id.clone())
                } else {
                    (right_id.clone(), left_id.clone())
                };
                if reported.insert(pair.clone()) {
                    findings.push(Finding::element(
                        screen_key,
                        &pair.0,
                        "overlapping-click-areas",
                        format!(
                            "Click areas of `{}` and `{}` overlap while both can be shown.",
                            pair.0, pair.1
                        ),
                    ));
                }
            }
        }
    }
    // Unreachable pages.
    if screen.pages.len() > 1 {
        let mut mentioned: BTreeSet<String> = BTreeSet::new();
        let page_key = format!("{screen_key}.page");
        let mut visit = |condition: &Condition| {
            collect_page_mentions(condition, &page_key, &mut mentioned);
        };
        for element in &screen.elements {
            for condition in &element.when {
                visit(condition);
            }
            for case in &element.cases {
                for condition in &case.when {
                    visit(condition);
                }
            }
        }
        for condition in &screen.when {
            visit(condition);
        }
        for preview in &screen.previews {
            if let Some(GuiValue::Text(page)) = preview.values.get(&page_key) {
                mentioned.insert(page.clone());
            }
        }
        for (index, page) in screen.pages.iter().enumerate() {
            let reachable = index == 0 || mentioned.contains(page);
            if !reachable {
                findings.push(Finding::screen(
                    screen_key,
                    "unreachable-page",
                    format!(
                        "Page `{page}` of screen `{screen_key}` is never shown by any condition."
                    ),
                ));
            }
        }
    }
}

fn collect_page_mentions(condition: &Condition, page_key: &str, out: &mut BTreeSet<String>) {
    match condition {
        Condition::All(items) | Condition::Any(items) => {
            for item in items {
                collect_page_mentions(item, page_key, out);
            }
        }
        Condition::Test(test) => {
            if let Subject::Value(key) = &test.subject
                && key == page_key
                && let ConditionOp::Is(op) | ConditionOp::Not(op) = &test.op
                && let Operand::Literal(OperandValue::Text(text)) = op
            {
                out.insert(text.clone());
            }
        }
    }
}

fn element_clickable(element: &Element) -> bool {
    matches!(
        element.kind,
        ElementKind::Area
            | ElementKind::Button
            | ElementKind::List
            | ElementKind::Edit
            | ElementKind::Toggle
            | ElementKind::Scrollbar
            | ElementKind::Slider
    ) || element.action.is_some()
        || element.right_action.is_some()
        || element.double_action.is_some()
        || !element.drop.is_empty()
        || matches!(
            element.drag,
            Some(
                DragKind::Item
                    | DragKind::Spell
                    | DragKind::Skill
                    | DragKind::Scroll
                    | DragKind::None
            )
        )
        || element.hint.is_some()
        || element.tooltip.is_some()
        || element.hit.is_some()
        || element.hover_hit.is_some()
        || element.hit_shape.is_some()
}

fn element_hit_area(
    _data: &GuiData,
    screen: &Screen,
    element: &Element,
    rect: Rect,
    hit: Option<Rect>,
) -> Option<(Rect, Option<Vec<[i32; 2]>>)> {
    if element.kind == ElementKind::List || !element_clickable(element) {
        return None;
    }
    let mut offset = [0, 0];
    let mut parent = element.parent.as_deref();
    let mut guard = 0;
    while let Some(parent_id) = parent {
        guard += 1;
        if guard > 16 {
            break;
        }
        let Some(parent_el) = screen
            .elements
            .iter()
            .find(|candidate| candidate.id == parent_id)
        else {
            break;
        };
        if parent_el.kind == ElementKind::List {
            return None;
        }
        offset[0] += parent_el.rect[0];
        offset[1] += parent_el.rect[1];
        parent = parent_el.parent.as_deref();
    }
    let base = hit.unwrap_or(rect);
    let abs = [offset[0] + base[0], offset[1] + base[1], base[2], base[3]];
    let shape = element.hit_shape.as_ref().map(|points| {
        points
            .iter()
            .map(|point| [offset[0] + point[0], offset[1] + point[1]])
            .collect()
    });
    Some((abs, shape))
}
