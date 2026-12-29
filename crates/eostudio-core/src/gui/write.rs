//! Canonical TOML writer for the GUI format: stable field order, defaults left
//! out and deterministic output.

use std::fmt::Write as _;

use super::model::*;

pub fn write_theme(theme: &GuiTheme) -> String {
    let mut out = String::new();
    if !theme.colors.is_empty() {
        out.push_str("[colors]\n");
        for (key, color) in &theme.colors {
            let _ = writeln!(out, "{} = {}", toml_key(key), toml_string(color));
        }
    }
    for (key, style) in &theme.styles {
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = writeln!(out, "[styles.{}]", toml_key(key));
        if let Some(name) = &style.name {
            let _ = writeln!(out, "name = {}", toml_string(name));
        }
        let _ = writeln!(out, "face = {}", toml_string(&style.face));
        let _ = writeln!(out, "size = {}", style.size);
        let _ = writeln!(out, "color = {}", toml_string(&style.color));
        if style.underline {
            out.push_str("underline = true\n");
        }
        if style.bold {
            out.push_str("bold = true\n");
        }
    }
    for (key, look) in &theme.edit_looks {
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = writeln!(out, "[edit_look.{}]", toml_key(key));
        if let Some(body) = &look.body {
            let _ = writeln!(out, "body = {}", toml_string(body));
        }
        if let Some(end) = &look.end {
            let _ = writeln!(out, "end = {}", toml_string(end));
        }
        let _ = writeln!(
            out,
            "text_offset = [{}, {}]",
            look.text_offset[0], look.text_offset[1]
        );
        if let Some(rounded) = &look.rounded {
            let mut parts = vec![
                format!("fill = {}", toml_string(&rounded.fill)),
                format!("line = {}", toml_string(&rounded.line)),
                format!("radius = [{}, {}]", rounded.radius[0], rounded.radius[1]),
            ];
            if let Some(inner) = &rounded.inner_line {
                parts.push(format!("inner_line = {}", toml_string(inner)));
            }
            let _ = writeln!(out, "rounded = {{ {} }}", parts.join(", "));
        }
        if let Some(strength) = &look.strength {
            let mut parts = vec![
                format!("alpha = {}", strength.alpha),
                format!("back = {}", toml_string(&strength.back)),
                format!(
                    "back_place = [{}, {}]",
                    strength.back_place[0], strength.back_place[1]
                ),
                format!("colors = {}", write_string_array(&strength.colors)),
                format!("fill = {}", toml_string(&strength.fill)),
                format!(
                    "fill_place = [{}, {}]",
                    strength.fill_place[0], strength.fill_place[1]
                ),
                format!("fill_step = {}", strength.fill_step),
                format!("place = [{}, {}]", strength.place[0], strength.place[1]),
                format!("sprite = {}", toml_string(&strength.sprite)),
                format!("words = {}", write_string_array(&strength.words)),
                format!(
                    "words_place = [{}, {}]",
                    strength.words_place[0], strength.words_place[1]
                ),
            ];
            parts.sort();
            let _ = writeln!(out, "strength = {{ {} }}", parts.join(", "));
        }
    }
    for (key, kind) in &theme.picture_kinds {
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = writeln!(out, "[picture_kind.{}]", toml_key(key));
        let _ = writeln!(out, "graphic = {}", kind.graphic);
        let _ = writeln!(out, "multiply = {}", kind.multiply);
        let _ = writeln!(out, "add = {}", kind.add);
        if kind.frames != 1 {
            let _ = writeln!(out, "frames = {}", kind.frames);
        }
        if let Some(width) = kind.frame_width {
            let _ = writeln!(out, "frame_width = {width}");
        }
        if let Some(crop) = kind.crop {
            let _ = writeln!(out, "crop = {}", write_rect(crop));
        }
        if let Some(anchor) = kind.anchor {
            let _ = writeln!(out, "anchor = [{}, {}]", anchor[0], anchor[1]);
        }
        if let Some(view) = kind.view {
            let _ = writeln!(out, "view = [{}, {}]", view[0], view[1]);
        }
        if let Some(fit) = kind.fit {
            let _ = writeln!(out, "fit = [{}, {}]", fit[0], fit[1]);
        }
        if kind.trim_step != 20 {
            let _ = writeln!(out, "trim_step = {}", kind.trim_step);
        }
        if kind.trim_every != 50 {
            let _ = writeln!(out, "trim_every = {}", kind.trim_every);
        }
        if kind.trim_steps != 3 {
            let _ = writeln!(out, "trim_steps = {}", kind.trim_steps);
        }
    }
    out
}

pub fn write_sprites(sprites: &[SpriteDef]) -> String {
    let mut sorted: Vec<&SpriteDef> = sprites.iter().collect();
    sorted.sort_by(|left, right| left.key.cmp(&right.key));
    let mut out = String::new();
    for (index, sprite) in sorted.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str("[[sprite]]\n");
        let _ = writeln!(out, "key = {}", toml_string(&sprite.key));
        let _ = writeln!(out, "name = {}", toml_string(&sprite.name));
        let _ = writeln!(out, "file = {}", sprite.file);
        let _ = writeln!(out, "graphic = {}", sprite.graphic);
        let _ = writeln!(out, "rect = {}", write_rect(sprite.rect));
        if !sprite.accept.is_empty() {
            let _ = writeln!(out, "accept = {}", write_string_array(&sprite.accept));
        }
        if sprite.transparent != Transparent::None {
            let _ = writeln!(
                out,
                "transparent = {}",
                toml_string(sprite.transparent.as_str())
            );
        }
        if !sprite.states.is_empty() {
            out.push_str("[sprite.states]\n");
            for (state, rect) in &sprite.states {
                let _ = writeln!(out, "{} = {}", toml_key(state), write_rect(*rect));
            }
        }
        if let Some(frames) = &sprite.frames {
            out.push_str("[sprite.frames]\n");
            let _ = writeln!(out, "count = {}", frames.count);
            let _ = writeln!(out, "step = [{}, {}]", frames.step[0], frames.step[1]);
            let _ = writeln!(out, "ticks = {}", frames.ticks);
        }
        if let Some(slices) = sprite.slices {
            let _ = writeln!(
                out,
                "slices = [{}, {}, {}, {}]",
                slices[0], slices[1], slices[2], slices[3]
            );
        }
    }
    out
}

pub fn write_parts(parts: &[SavedPart]) -> String {
    let mut sorted: Vec<&SavedPart> = parts.iter().collect();
    sorted.sort_by(|left, right| left.key.cmp(&right.key));
    let mut out = String::new();
    for (index, part) in sorted.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str("[[part]]\n");
        let _ = writeln!(out, "key = {}", toml_string(&part.key));
        let _ = writeln!(out, "name = {}", toml_string(&part.name));
        let _ = writeln!(out, "group = {}", toml_string(&part.group));
        let _ = writeln!(out, "width = {}", part.width);
        let _ = writeln!(out, "height = {}", part.height);
        for element in &part.elements {
            out.push('\n');
            let mut block = String::new();
            write_element(&mut block, element);
            out.push_str(&block.replace("[[element", "[[part.element"));
        }
    }
    out
}

pub fn write_screen(screen: &Screen) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "key = {}", toml_string(&screen.key));
    let _ = writeln!(out, "name = {}", toml_string(&screen.name));
    let _ = writeln!(out, "kind = {}", toml_string(screen.kind.as_str()));
    let _ = writeln!(out, "rect = {}", write_rect(screen.rect));
    if let Some(draggable) = screen.draggable {
        let _ = writeln!(out, "draggable = {}", write_rect(draggable));
    }
    let _ = writeln!(out, "layer = {}", screen.layer);
    if !screen.wheel {
        out.push_str("wheel = false\n");
    }
    if !screen.behind.is_empty() {
        let _ = writeln!(out, "behind = {}", write_string_array(&screen.behind));
    }
    if !screen.closes.is_empty() {
        let _ = writeln!(out, "closes = {}", write_string_array(&screen.closes));
    }
    if !screen.pages.is_empty() {
        let _ = writeln!(out, "pages = {}", write_string_array(&screen.pages));
    }
    if !screen.when.is_empty() {
        let _ = writeln!(out, "when = {}", write_conditions(&screen.when));
    }
    if let Some(follow) = &screen.follow {
        let _ = writeln!(out, "follow = {}", write_follow(follow));
    }
    for layout in &screen.layouts {
        out.push('\n');
        out.push_str("[[layout]]\n");
        let _ = writeln!(out, "when = {}", write_conditions(&layout.when));
        let _ = writeln!(out, "rect = {}", write_rect(layout.rect));
        if let Some(draggable) = layout.draggable {
            let _ = writeln!(out, "draggable = {}", write_rect(draggable));
        }
    }
    for element in &screen.elements {
        out.push('\n');
        write_element(&mut out, element);
    }
    for preview in &screen.previews {
        out.push('\n');
        out.push_str("[[preview]]\n");
        let _ = writeln!(out, "name = {}", toml_string(&preview.name));
        if preview.main {
            out.push_str("main = true\n");
        }
        if preview.hovers.len() > 1 {
            let _ = writeln!(out, "hover = {}", write_string_array(&preview.hovers));
        } else if let Some(hover) = preview.hover.as_ref().or_else(|| preview.hovers.first()) {
            let _ = writeln!(out, "hover = {}", toml_string(hover));
        }
        if let Some(pressed) = &preview.pressed {
            let _ = writeln!(out, "pressed = {}", toml_string(pressed));
        }
        if let Some(focused) = &preview.focused {
            let _ = writeln!(out, "focused = {}", toml_string(focused));
        }
        if !preview.open.is_empty() {
            let _ = writeln!(out, "open = {}", write_string_array(&preview.open));
        }
        if !preview.values.is_empty() {
            out.push_str("[preview.values]\n");
            for (key, value) in &preview.values {
                let _ = writeln!(out, "{} = {}", toml_key(key), write_gui_value(value));
            }
        }
    }
    out
}

fn write_element(out: &mut String, element: &Element) {
    out.push_str("[[element]]\n");
    let _ = writeln!(out, "id = {}", toml_string(&element.id));
    let _ = writeln!(out, "name = {}", toml_string(&element.name));
    let _ = writeln!(out, "kind = {}", toml_string(element.kind.as_str()));
    if let Some(parent) = &element.parent {
        let _ = writeln!(out, "parent = {}", toml_string(parent));
    }
    let _ = writeln!(out, "rect = {}", write_rect(element.rect));
    if let Some(hit) = element.hit {
        let _ = writeln!(out, "hit = {}", write_rect(hit));
    }
    if let Some(hit) = element.hover_hit {
        let _ = writeln!(out, "hover_hit = {}", write_rect(hit));
    }
    if let Some(shape) = &element.hit_shape {
        let _ = writeln!(out, "hit_shape = {}", write_point_list(shape));
    }
    if !element.when.is_empty() {
        let _ = writeln!(out, "when = {}", write_conditions(&element.when));
    }
    if element.hidden {
        out.push_str("hidden = true\n");
    }
    if element.in_front {
        out.push_str("in_front = true\n");
    }
    if let Some(follow) = &element.follow {
        let _ = writeln!(out, "follow = {}", write_follow(follow));
    }
    if let Some(clip) = element.clip {
        let _ = writeln!(out, "clip = {}", write_rect(clip));
    }
    if let Some(width) = &element.width {
        let _ = writeln!(out, "width = {}", write_numeric_ref(width));
    }
    if let Some(height) = &element.height {
        let _ = writeln!(out, "height = {}", write_numeric_ref(height));
    }
    if !element.shift.is_empty() {
        let _ = writeln!(out, "shift = {}", write_shifts(&element.shift));
    }
    if let Some(value) = &element.action {
        let _ = writeln!(out, "action = {}", toml_string(value));
    }
    if let Some(value) = &element.right_action {
        let _ = writeln!(out, "right_action = {}", toml_string(value));
    }
    if let Some(value) = &element.double_action {
        let _ = writeln!(out, "double_action = {}", toml_string(value));
    }
    if let Some(value) = &element.hint {
        let _ = writeln!(out, "hint = {}", toml_string(value));
    }
    if let Some(value) = &element.tooltip {
        let _ = writeln!(out, "tooltip = {}", write_tooltip(value));
    }
    if let Some(value) = &element.sound {
        let _ = writeln!(out, "sound = {}", toml_string(value));
    }
    if let Some(value) = element.drag {
        let _ = writeln!(out, "drag = {}", toml_string(value.as_str()));
    }
    if !element.drop.is_empty() {
        let _ = writeln!(out, "drop = {}", write_drop(&element.drop));
    }
    if !element.accept.is_empty() {
        let _ = writeln!(out, "accept = {}", write_string_array(&element.accept));
    }
    if let Some(anchor) = &element.anchor {
        let _ = writeln!(out, "anchor = {}", write_string_array(anchor));
    }
    // Kind fields in a stable order.
    if let Some(value) = &element.sprite {
        let _ = writeln!(out, "sprite = {}", toml_string(value));
    }
    if let Some(value) = &element.sprite_value {
        let _ = writeln!(out, "sprite = {{ value = {} }}", toml_string(value));
    }
    if let Some(value) = &element.state {
        let _ = writeln!(out, "state = {}", write_state_ref(value));
    }
    if let Some(value) = &element.frame {
        let _ = writeln!(out, "frame = {}", write_numeric_ref(value));
    }
    if let Some(value) = element.alpha
        && value != 255
    {
        let _ = writeln!(out, "alpha = {value}");
    }
    if let Some(value) = &element.alpha_value {
        let _ = writeln!(out, "alpha = {{ value = {} }}", toml_string(value));
    }
    if element.tile {
        out.push_str("tile = true\n");
    }
    if let Some(value) = &element.color {
        let _ = writeln!(out, "color = {}", toml_string(value));
    }
    if let Some(value) = &element.color_value {
        let _ = writeln!(out, "color = {{ value = {} }}", toml_string(value));
    }
    if let Some(value) = &element.caption {
        let _ = writeln!(out, "caption = {}", toml_string(value));
    }
    if let Some(value) = &element.text {
        let _ = writeln!(out, "text = {}", toml_string(value));
    }
    if let Some(value) = &element.style {
        let _ = writeln!(out, "style = {}", toml_string(value));
    }
    if let Some(value) = &element.style_value {
        let _ = writeln!(out, "style = {{ value = {} }}", toml_string(value));
    }
    if let Some(value) = element.underline {
        let _ = writeln!(out, "underline = {value}");
    }
    if let Some(value) = element.bold {
        let _ = writeln!(out, "bold = {value}");
    }
    if let Some(value) = element.size {
        let _ = writeln!(out, "size = {value}");
    }
    if let Some(value) = element.align {
        let _ = writeln!(out, "align = {}", toml_string(value.as_str()));
    }
    if let Some(value) = element.wrap {
        let _ = writeln!(out, "wrap = {value}");
    }
    if let Some(value) = element.line_height {
        let _ = writeln!(out, "line_height = {value}");
    }
    if let Some(value) = element.max_lines {
        let _ = writeln!(out, "max_lines = {value}");
    }
    if let Some(value) = &element.value {
        let _ = writeln!(out, "value = {}", toml_string(value));
    }
    if let Some(value) = &element.picture_kind {
        let _ = writeln!(out, "picture_kind = {}", toml_string(value));
    }
    if let Some(value) = element.max_length {
        let _ = writeln!(out, "max_length = {value}");
    }
    if let Some(value) = element.filter {
        let _ = writeln!(out, "filter = {}", toml_string(value.as_str()));
    }
    if let Some(value) = element.letter_case {
        let _ = writeln!(out, "letter_case = {}", toml_string(value.as_str()));
    }
    if element.password {
        out.push_str("password = true\n");
    }
    if element.multiline {
        out.push_str("multiline = true\n");
    }
    if let Some(value) = element.editable {
        let _ = writeln!(out, "editable = {value}");
    }
    if let Some(value) = element.lines {
        let _ = writeln!(out, "lines = {value}");
    }
    if let Some(value) = &element.look {
        let _ = writeln!(out, "look = {}", toml_string(value));
    }
    if element.border {
        out.push_str("border = true\n");
    }
    if element.background {
        out.push_str("background = true\n");
    }
    if let Some(value) = &element.bar_background {
        let _ = writeln!(out, "background = {}", toml_string(value));
    }
    if element.strength {
        out.push_str("strength = true\n");
    }
    if let Some(value) = element.spaces {
        let _ = writeln!(out, "spaces = {}", toml_string(value.as_str()));
    }
    if let Some(value) = &element.min {
        let _ = writeln!(out, "min = {}", write_numeric_ref(value));
    }
    if let Some(value) = &element.max {
        let _ = writeln!(out, "max = {}", write_numeric_ref(value));
    }
    if let Some(value) = &element.source {
        let _ = writeln!(out, "source = {}", toml_string(value));
    }
    if let Some(value) = element.rows {
        let _ = writeln!(out, "rows = {value}");
    }
    if let Some(value) = element.columns {
        let _ = writeln!(out, "columns = {value}");
    }
    if let Some(value) = element.cell {
        let _ = writeln!(out, "cell = [{}, {}]", value[0], value[1]);
    }
    if let Some(value) = element.flow {
        let _ = writeln!(out, "flow = {}", toml_string(value.as_str()));
    }
    if let Some(value) = &element.span {
        let _ = writeln!(out, "span = {}", write_span(value));
    }
    if let Some(value) = &element.cell_height {
        let _ = writeln!(out, "cell_height = {}", write_numeric_ref(value));
    }
    if element.grow {
        out.push_str("grow = true\n");
    }
    if let Some(value) = &element.places {
        let _ = writeln!(out, "places = {}", write_places(value));
    }
    if let Some(value) = &element.target {
        let _ = writeln!(out, "target = {}", toml_string(value));
    }
    if let Some(value) = &element.position {
        let _ = writeln!(out, "position = {}", write_numeric_ref(value));
    }
    if let Some(value) = &element.up {
        let _ = writeln!(out, "up = {}", write_scroll_part(value));
    }
    if let Some(value) = &element.down {
        let _ = writeln!(out, "down = {}", write_scroll_part(value));
    }
    if let Some(value) = &element.thumb {
        let _ = writeln!(out, "thumb = {}", write_scroll_part(value));
    }
    if let Some(value) = element.travel {
        let _ = writeln!(out, "travel = {value}");
    }
    if let Some(value) = element.step {
        let _ = writeln!(out, "step = {value}");
    }
    if let Some(value) = element.repeat {
        let _ = writeln!(out, "repeat = {value}");
    }
    if let Some(value) = &element.offset {
        let _ = writeln!(out, "offset = {}", toml_string(value));
    }
    if let Some(value) = &element.knob {
        let _ = writeln!(out, "knob = {}", write_slider_knob(value));
    }
    if !element.bar_colors.is_empty() {
        let _ = writeln!(out, "colors = {}", write_bar_colors(&element.bar_colors));
    }
    if let Some(value) = element.segments {
        let _ = writeln!(out, "segments = {value}");
    }
    if let Some(value) = element.length {
        let _ = writeln!(out, "length = {value}");
    }
    if let Some(value) = &element.direction {
        let _ = writeln!(out, "direction = {}", write_numeric_ref(value));
    }
    if let Some(value) = &element.pose {
        let _ = writeln!(out, "pose = {}", toml_string(value));
    }
    if let Some(value) = &element.special {
        let _ = writeln!(out, "special = {}", toml_string(value));
    }
    if let Some(value) = &element.settings {
        let _ = writeln!(out, "settings = {}", write_settings(value));
    }
    for case in &element.cases {
        out.push('\n');
        out.push_str("[[element.case]]\n");
        if !case.when.is_empty() {
            let _ = writeln!(out, "when = {}", write_conditions(&case.when));
        }
        write_case_fields(out, &case.fields);
    }
}

fn write_case_fields(out: &mut String, fields: &CaseFields) {
    if let Some(value) = &fields.name {
        let _ = writeln!(out, "name = {}", toml_string(value));
    }
    if let Some(value) = fields.hidden {
        let _ = writeln!(out, "hidden = {value}");
    }
    if let Some(value) = fields.in_front {
        let _ = writeln!(out, "in_front = {value}");
    }
    if let Some(value) = &fields.parent {
        match value {
            Some(parent) => {
                let _ = writeln!(out, "parent = {}", toml_string(parent));
            }
            None => out.push_str("parent = \"\"\n"),
        }
    }
    if let Some(Some(value)) = &fields.clip {
        let _ = writeln!(out, "clip = {}", write_rect(*value));
    }
    if let Some(value) = &fields.follow {
        let _ = writeln!(out, "follow = {}", write_follow(value));
    }
    if let Some(value) = fields.rect {
        let _ = writeln!(out, "rect = {}", write_rect(value));
    }
    if let Some(Some(hit)) = &fields.hit {
        let _ = writeln!(out, "hit = {}", write_rect(*hit));
    }
    if let Some(Some(hit)) = &fields.hover_hit {
        let _ = writeln!(out, "hover_hit = {}", write_rect(*hit));
    }
    if let Some(Some(shape)) = &fields.hit_shape {
        let _ = writeln!(out, "hit_shape = {}", write_point_list(shape));
    }
    if let Some(Some(action)) = &fields.action {
        let _ = writeln!(out, "action = {}", toml_string(action));
    }
    if let Some(Some(action)) = &fields.right_action {
        let _ = writeln!(out, "right_action = {}", toml_string(action));
    }
    if let Some(Some(action)) = &fields.double_action {
        let _ = writeln!(out, "double_action = {}", toml_string(action));
    }
    if let Some(Some(hint)) = &fields.hint {
        let _ = writeln!(out, "hint = {}", toml_string(hint));
    }
    if let Some(Some(tooltip)) = &fields.tooltip {
        let _ = writeln!(out, "tooltip = {}", write_tooltip(tooltip));
    }
    if let Some(Some(sound)) = &fields.sound {
        let _ = writeln!(out, "sound = {}", toml_string(sound));
    }
    if let Some(Some(value)) = fields.drag {
        let _ = writeln!(out, "drag = {}", toml_string(value.as_str()));
    }
    if let Some(value) = &fields.drop {
        let _ = writeln!(out, "drop = {}", write_drop(value));
    }
    if let Some(value) = &fields.accept {
        let _ = writeln!(out, "accept = {}", write_string_array(value));
    }
    if let Some(value) = &fields.shift {
        let _ = writeln!(out, "shift = {}", write_shifts(value));
    }
    if let Some(value) = &fields.sprite {
        let _ = writeln!(out, "sprite = {}", toml_string(value));
    }
    if let Some(value) = &fields.sprite_value {
        let _ = writeln!(out, "sprite = {{ value = {} }}", toml_string(value));
    }
    if let Some(value) = &fields.state {
        let _ = writeln!(out, "state = {}", write_state_ref(value));
    }
    if let Some(value) = &fields.frame {
        let _ = writeln!(out, "frame = {}", write_numeric_ref(value));
    }
    if let Some(value) = fields.alpha {
        let _ = writeln!(out, "alpha = {value}");
    }
    if let Some(value) = &fields.alpha_value {
        let _ = writeln!(out, "alpha = {{ value = {} }}", toml_string(value));
    }
    if let Some(value) = fields.tile {
        let _ = writeln!(out, "tile = {value}");
    }
    if let Some(value) = &fields.color {
        let _ = writeln!(out, "color = {}", toml_string(value));
    }
    if let Some(value) = &fields.color_value {
        let _ = writeln!(out, "color = {{ value = {} }}", toml_string(value));
    }
    if let Some(value) = &fields.caption {
        let _ = writeln!(out, "caption = {}", toml_string(value));
    }
    if let Some(value) = &fields.text {
        let _ = writeln!(out, "text = {}", toml_string(value));
    }
    if let Some(value) = &fields.style {
        let _ = writeln!(out, "style = {}", toml_string(value));
    }
    if let Some(value) = &fields.style_value {
        let _ = writeln!(out, "style = {{ value = {} }}", toml_string(value));
    }
    if let Some(value) = &fields.width {
        let _ = writeln!(out, "width = {}", write_numeric_ref(value));
    }
    if let Some(value) = &fields.height {
        let _ = writeln!(out, "height = {}", write_numeric_ref(value));
    }
    if let Some(value) = fields.underline {
        let _ = writeln!(out, "underline = {value}");
    }
    if let Some(value) = fields.bold {
        let _ = writeln!(out, "bold = {value}");
    }
    if let Some(value) = fields.size {
        let _ = writeln!(out, "size = {value}");
    }
    if let Some(value) = fields.align {
        let _ = writeln!(out, "align = {}", toml_string(value.as_str()));
    }
    if let Some(value) = fields.wrap {
        let _ = writeln!(out, "wrap = {value}");
    }
    if let Some(value) = fields.line_height {
        let _ = writeln!(out, "line_height = {value}");
    }
    if let Some(value) = fields.max_lines {
        let _ = writeln!(out, "max_lines = {value}");
    }
    if let Some(value) = &fields.value {
        let _ = writeln!(out, "value = {}", toml_string(value));
    }
    if let Some(value) = &fields.picture_kind {
        let _ = writeln!(out, "picture_kind = {}", toml_string(value));
    }
    if let Some(value) = fields.max_length {
        let _ = writeln!(out, "max_length = {value}");
    }
    if let Some(value) = fields.filter {
        let _ = writeln!(out, "filter = {}", toml_string(value.as_str()));
    }
    if let Some(value) = fields.letter_case {
        let _ = writeln!(out, "letter_case = {}", toml_string(value.as_str()));
    }
    if let Some(value) = fields.password {
        let _ = writeln!(out, "password = {value}");
    }
    if let Some(value) = fields.multiline {
        let _ = writeln!(out, "multiline = {value}");
    }
    if let Some(value) = fields.editable {
        let _ = writeln!(out, "editable = {value}");
    }
    if let Some(value) = fields.lines {
        let _ = writeln!(out, "lines = {value}");
    }
    if let Some(value) = &fields.look {
        let _ = writeln!(out, "look = {}", toml_string(value));
    }
    if let Some(value) = fields.border {
        let _ = writeln!(out, "border = {value}");
    }
    if let Some(value) = fields.background {
        let _ = writeln!(out, "background = {value}");
    }
    if let Some(value) = &fields.bar_background {
        let _ = writeln!(out, "background = {}", toml_string(value));
    }
    if let Some(value) = fields.strength {
        let _ = writeln!(out, "strength = {value}");
    }
    if let Some(value) = fields.spaces {
        let _ = writeln!(out, "spaces = {}", toml_string(value.as_str()));
    }
    if let Some(value) = &fields.min {
        let _ = writeln!(out, "min = {}", write_numeric_ref(value));
    }
    if let Some(value) = &fields.max {
        let _ = writeln!(out, "max = {}", write_numeric_ref(value));
    }
    if let Some(value) = &fields.source {
        let _ = writeln!(out, "source = {}", toml_string(value));
    }
    if let Some(value) = fields.rows {
        let _ = writeln!(out, "rows = {value}");
    }
    if let Some(value) = fields.columns {
        let _ = writeln!(out, "columns = {value}");
    }
    if let Some(value) = fields.cell {
        let _ = writeln!(out, "cell = [{}, {}]", value[0], value[1]);
    }
    if let Some(value) = fields.flow {
        let _ = writeln!(out, "flow = {}", toml_string(value.as_str()));
    }
    if let Some(value) = &fields.span {
        let _ = writeln!(out, "span = {}", write_span(value));
    }
    if let Some(value) = &fields.cell_height {
        let _ = writeln!(out, "cell_height = {}", write_numeric_ref(value));
    }
    if let Some(value) = fields.grow {
        let _ = writeln!(out, "grow = {value}");
    }
    if let Some(value) = &fields.places {
        let _ = writeln!(out, "places = {}", write_places(value));
    }
    if let Some(value) = &fields.target {
        let _ = writeln!(out, "target = {}", toml_string(value));
    }
    if let Some(value) = &fields.position {
        let _ = writeln!(out, "position = {}", write_numeric_ref(value));
    }
    if let Some(value) = &fields.up {
        let _ = writeln!(out, "up = {}", write_scroll_part(value));
    }
    if let Some(value) = &fields.down {
        let _ = writeln!(out, "down = {}", write_scroll_part(value));
    }
    if let Some(value) = &fields.thumb {
        let _ = writeln!(out, "thumb = {}", write_scroll_part(value));
    }
    if let Some(value) = fields.travel {
        let _ = writeln!(out, "travel = {value}");
    }
    if let Some(value) = fields.step {
        let _ = writeln!(out, "step = {value}");
    }
    if let Some(value) = fields.repeat {
        let _ = writeln!(out, "repeat = {value}");
    }
    if let Some(value) = &fields.offset {
        let _ = writeln!(out, "offset = {}", toml_string(value));
    }
    if let Some(value) = &fields.knob {
        let _ = writeln!(out, "knob = {}", write_slider_knob(value));
    }
    if let Some(value) = &fields.bar_colors
        && !value.is_empty()
    {
        let _ = writeln!(out, "colors = {}", write_bar_colors(value));
    }
    if let Some(value) = fields.segments {
        let _ = writeln!(out, "segments = {value}");
    }
    if let Some(value) = fields.length {
        let _ = writeln!(out, "length = {value}");
    }
    if let Some(value) = &fields.direction {
        let _ = writeln!(out, "direction = {}", write_numeric_ref(value));
    }
    if let Some(value) = &fields.pose {
        let _ = writeln!(out, "pose = {}", toml_string(value));
    }
    if let Some(value) = &fields.special {
        let _ = writeln!(out, "special = {}", toml_string(value));
    }
    if let Some(value) = &fields.settings {
        let _ = writeln!(out, "settings = {}", write_settings(value));
    }
}

pub fn write_values(values: &[ValueDef]) -> String {
    let mut sorted: Vec<&ValueDef> = values.iter().collect();
    sorted.sort_by(|left, right| left.key.cmp(&right.key));
    let mut out = String::new();
    for (index, value) in sorted.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str("[[value]]\n");
        let _ = writeln!(out, "key = {}", toml_string(&value.key));
        let _ = writeln!(out, "name = {}", toml_string(&value.name));
        let _ = writeln!(out, "type = {}", toml_string(value.kind.as_str()));
        if !value.description.is_empty() {
            let _ = writeln!(out, "description = {}", toml_string(&value.description));
        }
        if !value.details.is_empty() {
            let _ = writeln!(out, "details = {}", toml_string(&value.details));
        }
        if let Some(sample) = &value.sample {
            let _ = writeln!(out, "sample = {}", write_gui_value(sample));
        }
        if !value.choices.is_empty() {
            let _ = writeln!(out, "choices = {}", write_string_array(&value.choices));
        }
        if !value.fields.is_empty() {
            out.push_str("fields = [\n");
            for (field_index, field) in value.fields.iter().enumerate() {
                if field.description.is_empty() {
                    let _ = writeln!(
                        out,
                        "  {{ key = {}, name = {}, type = {} }},",
                        toml_string(&field.key),
                        toml_string(&field.name),
                        toml_string(field.kind.as_str())
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "  {{ key = {}, name = {}, type = {}, description = {} }},",
                        toml_string(&field.key),
                        toml_string(&field.name),
                        toml_string(field.kind.as_str()),
                        toml_string(&field.description)
                    );
                }
                if field_index + 1 == value.fields.len() {
                    // trailing comma is valid in TOML arrays
                }
            }
            out.push_str("]\n");
        }
    }
    out
}

pub fn write_actions(actions: &[ActionDef]) -> String {
    let mut sorted: Vec<&ActionDef> = actions.iter().collect();
    sorted.sort_by(|left, right| left.key.cmp(&right.key));
    let mut out = String::new();
    for (index, action) in sorted.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str("[[action]]\n");
        let _ = writeln!(out, "key = {}", toml_string(&action.key));
        let _ = writeln!(out, "name = {}", toml_string(&action.name));
        let _ = writeln!(out, "description = {}", toml_string(&action.description));
        if !action.details.is_empty() {
            let _ = writeln!(out, "details = {}", toml_string(&action.details));
        }
        if !action.opens.is_empty() {
            let _ = writeln!(out, "opens = {}", write_string_array(&action.opens));
        }
        if !action.closes.is_empty() {
            let _ = writeln!(out, "closes = {}", write_string_array(&action.closes));
        }
        if !action.messages.is_empty() {
            let _ = writeln!(out, "messages = {}", write_string_array(&action.messages));
        }
    }
    out
}

pub fn write_effects(effects: &[(String, Effect)]) -> String {
    let mut out = String::new();
    for (index, (action, effect)) in effects.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str("[[effect]]\n");
        let _ = writeln!(out, "action = {}", toml_string(action));
        if !effect.when.is_empty() {
            let _ = writeln!(out, "when = {}", write_conditions(&effect.when));
        }
        match &effect.kind {
            EffectKind::Open { screen, page } => {
                out.push_str("effect = \"open\"\n");
                let _ = writeln!(out, "screen = {}", toml_string(screen));
                if let Some(page) = page {
                    let _ = writeln!(out, "page = {}", toml_string(page));
                }
            }
            EffectKind::Close { screen } => {
                out.push_str("effect = \"close\"\n");
                if let Some(screen) = screen {
                    let _ = writeln!(out, "screen = {}", toml_string(screen));
                }
            }
            EffectKind::Page { screen, page } => {
                out.push_str("effect = \"page\"\n");
                let _ = writeln!(out, "screen = {}", toml_string(screen));
                let _ = writeln!(out, "page = {}", toml_string(page));
            }
            EffectKind::Set {
                value,
                literal,
                value_from,
                multiply,
                add,
                base,
                base_multiply,
                max_from,
            } => {
                out.push_str("effect = \"set\"\n");
                let _ = writeln!(out, "value = {}", toml_string(value));
                if let Some(literal) = literal {
                    let _ = writeln!(out, "literal = {}", write_gui_value(literal));
                }
                if let Some(value_from) = value_from {
                    let _ = writeln!(out, "value_from = {}", toml_string(value_from));
                }
                if *multiply != 1 {
                    let _ = writeln!(out, "multiply = {multiply}");
                }
                if *add != 0 {
                    let _ = writeln!(out, "add = {add}");
                }
                if let Some(base) = base {
                    let _ = writeln!(out, "base = {}", toml_string(base));
                }
                if *base_multiply != 0 {
                    let _ = writeln!(out, "base_multiply = {base_multiply}");
                }
                if let Some(max_from) = max_from {
                    let _ = writeln!(out, "max_from = {}", toml_string(max_from));
                }
            }
            EffectKind::Toggle { value } => {
                out.push_str("effect = \"toggle\"\n");
                let _ = writeln!(out, "value = {}", toml_string(value));
            }
            EffectKind::Step {
                value,
                by,
                min,
                max,
                wrap,
            } => {
                out.push_str("effect = \"step\"\n");
                let _ = writeln!(out, "value = {}", toml_string(value));
                if *by != 1 {
                    let _ = writeln!(out, "by = {by}");
                }
                if let Some(min) = min {
                    let _ = writeln!(out, "min = {min}");
                }
                if let Some(max) = max {
                    let _ = writeln!(out, "max = {max}");
                }
                if *wrap {
                    out.push_str("wrap = true\n");
                }
            }
            EffectKind::Focus { element } => {
                out.push_str("effect = \"focus\"\n");
                if let Some(element) = element {
                    let _ = writeln!(out, "element = {}", toml_string(element));
                }
            }
            EffectKind::Message { message } => {
                out.push_str("effect = \"message\"\n");
                let _ = writeln!(out, "message = {}", toml_string(message));
            }
            EffectKind::Sound { sound } => {
                out.push_str("effect = \"sound\"\n");
                let _ = writeln!(out, "sound = {}", toml_string(sound));
            }
            EffectKind::Select { list } => {
                out.push_str("effect = \"select\"\n");
                let _ = writeln!(out, "list = {}", toml_string(list));
            }
            EffectKind::Keypad {
                operation,
                value,
                column,
                row,
                max_length,
            } => {
                out.push_str("effect = \"keypad\"\n");
                let _ = writeln!(out, "operation = {}", toml_string(operation));
                let _ = writeln!(out, "value = {}", toml_string(value));
                if let Some(column) = column {
                    let _ = writeln!(out, "column = {}", toml_string(column));
                }
                if let Some(row) = row {
                    let _ = writeln!(out, "row = {}", toml_string(row));
                }
                if let Some(max_length) = max_length {
                    let _ = writeln!(out, "max_length = {max_length}");
                }
            }
            EffectKind::Type { element, text } => {
                out.push_str("effect = \"type\"\n");
                let _ = writeln!(out, "element = {}", toml_string(element));
                let _ = writeln!(out, "text = {}", toml_string(text));
            }
        }
    }
    out
}

pub fn write_messages(messages: &MessagesFile) -> String {
    let mut out = String::new();
    for (key, category) in &messages.categories {
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = writeln!(out, "[categories.{}]", toml_key(key));
        let _ = writeln!(out, "label = {}", toml_string(&category.label));
    }
    for (key, message) in &messages.messages {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("[[message]]\n");
        let _ = writeln!(out, "key = {}", toml_string(key));
        let _ = writeln!(out, "name = {}", toml_string(&message.name));
        let _ = writeln!(out, "trigger = {}", toml_string(message.trigger.as_str()));
        if let Some(on) = &message.on {
            let _ = writeln!(out, "on = {}", toml_string(on));
        }
        if !message.when.is_empty() {
            let _ = writeln!(out, "when = {}", write_conditions(&message.when));
        }
        if let Some(category) = &message.category {
            let _ = writeln!(out, "category = {}", toml_string(category));
        }
        let _ = writeln!(out, "text = {}", toml_string(&message.text));
        if message.hold {
            out.push_str("hold = true\n");
        }
        if message.fixed {
            out.push_str("fixed = true\n");
        }
    }
    out
}

pub fn write_texts(texts: &[TextDef]) -> String {
    let mut sorted: Vec<&TextDef> = texts.iter().collect();
    sorted.sort_by(|left, right| left.key.cmp(&right.key));
    let mut out = String::new();
    for (index, text) in sorted.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str("[[text]]\n");
        let _ = writeln!(out, "key = {}", toml_string(&text.key));
        let _ = writeln!(out, "table = {}", text.table);
        let _ = writeln!(out, "line = {}", text.line);
    }
    out
}

pub fn write_sounds(sounds: &[SoundDef]) -> String {
    let mut sorted: Vec<&SoundDef> = sounds.iter().collect();
    sorted.sort_by(|left, right| left.key.cmp(&right.key));
    let mut out = String::new();
    for (index, sound) in sorted.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str("[[sound]]\n");
        let _ = writeln!(out, "key = {}", toml_string(&sound.key));
        let _ = writeln!(out, "name = {}", toml_string(&sound.name));
        let _ = writeln!(out, "number = {}", sound.number);
    }
    out
}

// ----- Shared value writers -----

pub fn toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 || ch == '\u{7f}' => {
                let _ = write!(out, "\\u{:04X}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

pub fn toml_key(key: &str) -> String {
    if !key.is_empty()
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        key.to_owned()
    } else {
        toml_string(key)
    }
}

fn write_rect(rect: Rect) -> String {
    format!("[{}, {}, {}, {}]", rect[0], rect[1], rect[2], rect[3])
}

fn write_string_array(values: &[String]) -> String {
    let items: Vec<String> = values.iter().map(|value| toml_string(value)).collect();
    format!("[{}]", items.join(", "))
}

fn write_point_list(points: &[[i32; 2]]) -> String {
    let items: Vec<String> = points
        .iter()
        .map(|point| format!("[{}, {}]", point[0], point[1]))
        .collect();
    format!("[{}]", items.join(", "))
}

fn write_state_ref(value: &StateRef) -> String {
    match value {
        StateRef::Name(name) => toml_string(name),
        StateRef::Value(key) => format!("{{ value = {} }}", toml_string(key)),
    }
}

fn write_numeric_ref(value: &NumericRef) -> String {
    match value {
        NumericRef::Fixed(number) => number.to_string(),
        NumericRef::Value(key) => format!("{{ value = {} }}", toml_string(key)),
    }
}

fn write_scroll_part(part: &ScrollPart) -> String {
    let mut parts = vec![
        format!("rect = {}", write_rect(part.rect)),
        format!("sprite = {}", toml_string(&part.sprite)),
    ];
    if let Some(hit) = part.hit {
        parts.insert(1, format!("hit = {}", write_rect(hit)));
    }
    if let Some(action) = &part.action {
        parts.push(format!("action = {}", toml_string(action)));
    }
    format!("{{ {} }}", parts.join(", "))
}

fn write_slider_knob(knob: &SliderKnob) -> String {
    let mut parts = vec![
        format!("rect = {}", write_rect(knob.rect)),
        format!("sprite = {}", toml_string(&knob.sprite)),
    ];
    if let Some(hit) = knob.hit {
        parts.insert(1, format!("hit = {}", write_rect(hit)));
    }
    format!("{{ {} }}", parts.join(", "))
}

fn write_follow(follow: &Follow) -> String {
    let mut parts = vec![format!("what = {}", toml_string(&follow.what))];
    if !follow.keys.is_empty() {
        let pairs: Vec<String> = follow
            .keys
            .iter()
            .map(|pair| format!("[{}, {}]", toml_string(&pair[0]), toml_string(&pair[1])))
            .collect();
        parts.push(format!("keys = [{}]", pairs.join(", ")));
    }
    if let Some(offset) = follow.offset {
        parts.push(format!("offset = [{}, {}]", offset[0], offset[1]));
    }
    if let Some(inside) = follow.inside {
        parts.push(format!("inside = {}", write_rect(inside)));
    }
    if let Some(flip) = follow.flip {
        parts.push(format!("flip = [{}, {}]", flip[0], flip[1]));
    }
    format!("{{ {} }}", parts.join(", "))
}

fn write_span(span: &ListSpan) -> String {
    format!(
        "{{ columns = {}, rows = {} }}",
        toml_string(&span.columns),
        toml_string(&span.rows)
    )
}

fn write_bar_colors(colors: &[BarColor]) -> String {
    let items: Vec<String> = colors
        .iter()
        .map(|band| {
            format!(
                "{{ below = {}, color = {} }}",
                band.below,
                toml_string(&band.color)
            )
        })
        .collect();
    format!("[{}]", items.join(", "))
}

fn write_tooltip(tooltip: &TooltipRef) -> String {
    let mut parts = vec![format!("screen = {}", toml_string(&tooltip.screen))];
    if let Some(at) = tooltip.at {
        parts.push(format!("at = [{}, {}]", at[0], at[1]));
    }
    if let Some(flip) = tooltip.flip {
        parts.push(format!("flip = [{}, {}]", flip[0], flip[1]));
    }
    format!("{{ {} }}", parts.join(", "))
}

fn write_drop(rules: &[DropRule]) -> String {
    let items: Vec<String> = rules
        .iter()
        .map(|rule| {
            format!(
                "{{ {} = {} }}",
                toml_key(&rule.kind),
                toml_string(&rule.action)
            )
        })
        .collect();
    format!("[{}]", items.join(", "))
}

fn write_places(places: &Places) -> String {
    let items: Vec<String> = places
        .iter()
        .map(|(count, positions)| {
            let points: Vec<String> = positions
                .iter()
                .map(|point| format!("[{}, {}]", point[0], point[1]))
                .collect();
            format!("{} = [{}]", count, points.join(", "))
        })
        .collect();
    format!("{{ {} }}", items.join(", "))
}

fn write_shifts(rules: &[ShiftRule]) -> String {
    let items: Vec<String> = rules
        .iter()
        .map(|rule| {
            let mut parts = vec![format!("value = {}", toml_string(&rule.value))];
            if rule.from != 0 {
                parts.push(format!("from = {}", rule.from));
            }
            if rule.x != 0 {
                parts.push(format!("x = {}", rule.x));
            }
            if rule.y != 0 {
                parts.push(format!("y = {}", rule.y));
            }
            format!("{{ {} }}", parts.join(", "))
        })
        .collect();
    format!("[{}]", items.join(", "))
}

fn write_operand(operand: &Operand) -> String {
    match operand {
        Operand::Literal(OperandValue::Text(text)) => toml_string(text),
        Operand::Literal(OperandValue::Number(number)) => number.to_string(),
        Operand::Literal(OperandValue::Flag(flag)) => flag.to_string(),
        Operand::Value(key) => format!("{{ value = {} }}", toml_string(key)),
    }
}

fn write_condition(condition: &Condition) -> String {
    match condition {
        Condition::Any(items) => {
            let parts: Vec<String> = items.iter().map(write_condition).collect();
            format!("{{ any = [{}] }}", parts.join(", "))
        }
        Condition::All(items) => {
            let parts: Vec<String> = items.iter().map(write_condition).collect();
            format!("{{ all = [{}] }}", parts.join(", "))
        }
        Condition::Test(test) => {
            let subject = match &test.subject {
                Subject::Value(key) => format!("value = {}", toml_string(key)),
                Subject::Hovered(id) => format!("hovered = {}", toml_string(id)),
                Subject::Pressed(id) => format!("pressed = {}", toml_string(id)),
                Subject::Focused(id) => format!("focused = {}", toml_string(id)),
            };
            if !matches!(test.subject, Subject::Value(_))
                && matches!(
                    test.op,
                    ConditionOp::Is(Operand::Literal(OperandValue::Flag(true)))
                )
            {
                return format!("{{ {subject} }}");
            }
            let op = match &test.op {
                ConditionOp::Is(operand) => format!("is = {}", write_operand(operand)),
                ConditionOp::Not(operand) => format!("not = {}", write_operand(operand)),
                ConditionOp::MoreThan(operand) => format!("more_than = {}", write_operand(operand)),
                ConditionOp::LessThan(operand) => format!("less_than = {}", write_operand(operand)),
                ConditionOp::Empty(flag) => format!("empty = {flag}"),
            };
            format!("{{ {subject}, {op} }}")
        }
    }
}

fn write_conditions(conditions: &[Condition]) -> String {
    let items: Vec<String> = conditions.iter().map(write_condition).collect();
    format!("[{}]", items.join(", "))
}

fn write_gui_value(value: &GuiValue) -> String {
    match value {
        GuiValue::Text(text) => toml_string(text),
        GuiValue::Number(number) => number.to_string(),
        GuiValue::Flag(flag) => flag.to_string(),
        GuiValue::List(items) => {
            let parts: Vec<String> = items.iter().map(write_gui_value).collect();
            format!("[{}]", parts.join(", "))
        }
        GuiValue::Map(map) => {
            let parts: Vec<String> = map
                .iter()
                .map(|(key, item)| format!("{} = {}", toml_key(key), write_gui_value(item)))
                .collect();
            format!("{{ {} }}", parts.join(", "))
        }
    }
}

fn write_setting_value(value: &SettingValue) -> String {
    match value {
        SettingValue::Text(text) => toml_string(text),
        SettingValue::Number(number) => number.to_string(),
        SettingValue::Flag(flag) => flag.to_string(),
        SettingValue::List(items) => {
            let parts: Vec<String> = items.iter().map(write_setting_value).collect();
            format!("[{}]", parts.join(", "))
        }
        SettingValue::Table(map) => {
            let parts: Vec<String> = map
                .iter()
                .map(|(key, item)| format!("{} = {}", toml_key(key), write_setting_value(item)))
                .collect();
            format!("{{ {} }}", parts.join(", "))
        }
    }
}

fn write_settings(settings: &SettingMap) -> String {
    let parts: Vec<String> = settings
        .iter()
        .map(|(key, value)| format!("{} = {}", toml_key(key), write_setting_value(value)))
        .collect();
    format!("{{ {} }}", parts.join(", "))
}
