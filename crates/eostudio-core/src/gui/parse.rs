//! TOML reader for the GUI format with plain error messages that name the file,
//! the element or entity and the field.

use std::collections::BTreeMap;

use thiserror::Error;
use toml::{Table, Value};

use super::model::*;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{file}: {context}: {message}")]
pub struct GuiError {
    pub file: String,
    pub context: String,
    pub message: String,
}

impl GuiError {
    pub fn new(
        file: impl Into<String>,
        context: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            file: file.into(),
            context: context.into(),
            message: message.into(),
        }
    }
}

struct P<'a> {
    file: &'a str,
    context: &'a str,
}

impl<'a> P<'a> {
    fn err(&self, message: impl Into<String>) -> GuiError {
        GuiError::new(self.file, self.context, message)
    }
}

fn table<'a>(p: &P<'_>, value: &'a Value, what: &str) -> Result<&'a Table, GuiError> {
    value
        .as_table()
        .ok_or_else(|| p.err(format!("{what} must be a table")))
}

fn check_keys(p: &P<'_>, table: &Table, allowed: &[&str]) -> Result<(), GuiError> {
    for key in table.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(p.err(format!("unknown field `{key}`")));
        }
    }
    Ok(())
}

fn str_value<'a>(p: &P<'_>, value: &'a Value, what: &str) -> Result<&'a str, GuiError> {
    value
        .as_str()
        .ok_or_else(|| p.err(format!("`{what}` must be text")))
}

fn opt_str(p: &P<'_>, table: &Table, key: &str) -> Result<Option<String>, GuiError> {
    match table.get(key) {
        None => Ok(None),
        Some(value) => Ok(Some(str_value(p, value, key)?.to_owned())),
    }
}

fn req_str(p: &P<'_>, table: &Table, key: &str) -> Result<String, GuiError> {
    opt_str(p, table, key)?.ok_or_else(|| p.err(format!("missing required field `{key}`")))
}

fn opt_i64(p: &P<'_>, table: &Table, key: &str) -> Result<Option<i64>, GuiError> {
    match table.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_integer()
            .map(Some)
            .ok_or_else(|| p.err(format!("`{key}` must be a whole number"))),
    }
}

fn i64_value(p: &P<'_>, value: &Value, what: &str) -> Result<i64, GuiError> {
    value
        .as_integer()
        .ok_or_else(|| p.err(format!("`{what}` must be a whole number")))
}

fn req_i64(p: &P<'_>, table: &Table, key: &str) -> Result<i64, GuiError> {
    opt_i64(p, table, key)?.ok_or_else(|| p.err(format!("missing required field `{key}`")))
}

fn opt_bool(p: &P<'_>, table: &Table, key: &str) -> Result<Option<bool>, GuiError> {
    match table.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_bool()
            .map(Some)
            .ok_or_else(|| p.err(format!("`{key}` must be true or false"))),
    }
}

fn bool_value(p: &P<'_>, value: &Value, what: &str) -> Result<bool, GuiError> {
    value
        .as_bool()
        .ok_or_else(|| p.err(format!("`{what}` must be true or false")))
}

fn rect_from_value(p: &P<'_>, value: &Value, what: &str) -> Result<Rect, GuiError> {
    let array = value
        .as_array()
        .ok_or_else(|| p.err(format!("`{what}` must be a list of four numbers")))?;
    if array.len() != 4 {
        return Err(p.err(format!("`{what}` must have four numbers")));
    }
    let mut rect = [0; 4];
    for (index, item) in array.iter().enumerate() {
        rect[index] = i64_value(p, item, what)? as i32;
    }
    Ok(rect)
}

fn opt_rect(p: &P<'_>, table: &Table, key: &str) -> Result<Option<Rect>, GuiError> {
    match table.get(key) {
        None => Ok(None),
        Some(value) => Ok(Some(rect_from_value(p, value, key)?)),
    }
}

fn req_rect(p: &P<'_>, table: &Table, key: &str) -> Result<Rect, GuiError> {
    opt_rect(p, table, key)?.ok_or_else(|| p.err(format!("missing required field `{key}`")))
}

fn string_list(p: &P<'_>, value: &Value, what: &str) -> Result<Vec<String>, GuiError> {
    let array = value
        .as_array()
        .ok_or_else(|| p.err(format!("`{what}` must be a list of text values")))?;
    let mut out = Vec::with_capacity(array.len());
    for item in array {
        out.push(str_value(p, item, what)?.to_owned());
    }
    Ok(out)
}

fn opt_string_list(p: &P<'_>, table: &Table, key: &str) -> Result<Vec<String>, GuiError> {
    match table.get(key) {
        None => Ok(Vec::new()),
        Some(value) => string_list(p, value, key),
    }
}

fn opt_rect_table(p: &P<'_>, table: &Table, key: &str) -> Result<Option<[i32; 2]>, GuiError> {
    match table.get(key) {
        None => Ok(None),
        Some(value) => {
            let array = value
                .as_array()
                .ok_or_else(|| p.err(format!("`{key}` must be a pair of numbers")))?;
            if array.len() != 2 {
                return Err(p.err(format!("`{key}` must have two numbers")));
            }
            Ok(Some([
                i64_value(p, &array[0], key)? as i32,
                i64_value(p, &array[1], key)? as i32,
            ]))
        }
    }
}

fn check_color(p: &P<'_>, color: &str, what: &str) -> Result<(), GuiError> {
    let bytes = color.as_bytes();
    if bytes.len() == 7
        && bytes[0] == b'#'
        && bytes[1..].iter().all(|byte| byte.is_ascii_hexdigit())
    {
        Ok(())
    } else {
        Err(p.err(format!(
            "`{what}` must be a color like #rrggbb, found `{color}`"
        )))
    }
}

/// Parses a TOML document into a table with a clear file-level error.
pub fn parse_table(file: &str, text: &str) -> Result<Table, GuiError> {
    toml::from_str::<Table>(text).map_err(|error| GuiError::new(file, "file", error.to_string()))
}

fn parse_value(p: &P<'_>, value: &Value) -> Result<GuiValue, GuiError> {
    Ok(match value {
        Value::String(text) => GuiValue::Text(text.clone()),
        Value::Integer(number) => GuiValue::Number(*number),
        Value::Boolean(flag) => GuiValue::Flag(*flag),
        Value::Array(items) => GuiValue::List(
            items
                .iter()
                .map(|item| parse_value(p, item))
                .collect::<Result<_, _>>()?,
        ),
        Value::Table(map) => GuiValue::Map(
            map.iter()
                .map(|(key, item)| Ok((key.clone(), parse_value(p, item)?)))
                .collect::<Result<_, GuiError>>()?,
        ),
        Value::Float(number) => {
            return Err(p.err(format!(
                "floating point value `{number}` is not allowed here"
            )));
        }
        Value::Datetime(datetime) => {
            return Err(p.err(format!("date/time value `{datetime}` is not allowed here")));
        }
    })
}

fn parse_setting_value(p: &P<'_>, value: &Value) -> Result<SettingValue, GuiError> {
    Ok(match value {
        Value::String(text) => SettingValue::Text(text.clone()),
        Value::Integer(number) => SettingValue::Number(*number),
        Value::Boolean(flag) => SettingValue::Flag(*flag),
        Value::Array(items) => SettingValue::List(
            items
                .iter()
                .map(|item| parse_setting_value(p, item))
                .collect::<Result<_, _>>()?,
        ),
        Value::Table(map) => SettingValue::Table(
            map.iter()
                .map(|(key, item)| Ok((key.clone(), parse_setting_value(p, item)?)))
                .collect::<Result<_, GuiError>>()?,
        ),
        Value::Float(number) => SettingValue::Number(*number as i64),
        Value::Datetime(_) => return Err(p.err("date/time values are not allowed in settings")),
    })
}

fn parse_settings(p: &P<'_>, raw: &Table) -> Result<Option<SettingMap>, GuiError> {
    match raw.get("settings") {
        None => Ok(None),
        Some(value) => {
            let map = table(p, value, "settings")?;
            Ok(Some(
                map.iter()
                    .map(|(key, item)| Ok((key.clone(), parse_setting_value(p, item)?)))
                    .collect::<Result<_, GuiError>>()?,
            ))
        }
    }
}

// ----- Theme -----

pub fn parse_theme(file: &str, text: &str) -> Result<GuiTheme, GuiError> {
    let document = parse_table(file, text)?;
    let p = P {
        file,
        context: "theme",
    };
    check_keys(
        &p,
        &document,
        &["colors", "styles", "edit_look", "picture_kind"],
    )?;
    let mut theme = GuiTheme::default();
    if let Some(value) = document.get("colors") {
        let colors = table(&p, value, "colors")?;
        for (name, value) in colors {
            let color = str_value(&p, value, name)?;
            check_color(&p, color, name)?;
            theme.colors.insert(name.clone(), color.to_owned());
        }
    }
    if let Some(value) = document.get("styles") {
        let styles = table(&p, value, "styles")?;
        for (name, value) in styles {
            let style_table = table(&p, value, name)?;
            let sp = P {
                file,
                context: &format!("style `{name}`"),
            };
            check_keys(
                &sp,
                style_table,
                &["name", "face", "size", "color", "underline", "bold"],
            )?;
            let face = req_str(&sp, style_table, "face")?;
            let size = req_i64(&sp, style_table, "size")? as i32;
            let color = req_str(&sp, style_table, "color")?;
            if color.starts_with('#') {
                check_color(&sp, &color, "color")?;
            }
            let underline = opt_bool(&sp, style_table, "underline")?.unwrap_or(false);
            let bold = opt_bool(&sp, style_table, "bold")?.unwrap_or(false);
            let display_name = opt_str(&sp, style_table, "name")?;
            theme.styles.insert(
                name.clone(),
                TextStyle {
                    name: display_name,
                    face,
                    size,
                    color,
                    underline,
                    bold,
                },
            );
        }
    }
    if let Some(value) = document.get("edit_look") {
        let looks = table(&p, value, "edit_look")?;
        for (name, value) in looks {
            let lp = P {
                file,
                context: &format!("edit look `{name}`"),
            };
            let look_table = table(&lp, value, name)?;
            check_keys(
                &lp,
                look_table,
                &["body", "end", "text_offset", "rounded", "strength"],
            )?;
            let body = opt_str(&lp, look_table, "body")?;
            let end = opt_str(&lp, look_table, "end")?;
            let text_offset = opt_rect_table(&lp, look_table, "text_offset")?;
            let text_offset = text_offset.unwrap_or([5, 3]);
            let rounded = match look_table.get("rounded") {
                None => None,
                Some(value) => Some(parse_edit_rounded(&lp, value)?),
            };
            let strength = match look_table.get("strength") {
                None => None,
                Some(value) => Some(parse_edit_strength(&lp, value)?),
            };
            theme.edit_looks.insert(
                name.clone(),
                EditLook {
                    body,
                    end,
                    text_offset,
                    rounded,
                    strength,
                },
            );
        }
    }
    if let Some(value) = document.get("picture_kind") {
        let kinds = table(&p, value, "picture_kind")?;
        for (name, value) in kinds {
            let kp = P {
                file,
                context: &format!("picture kind `{name}`"),
            };
            let kind_table = table(&kp, value, name)?;
            check_keys(
                &kp,
                kind_table,
                &[
                    "graphic",
                    "multiply",
                    "add",
                    "frames",
                    "frame_width",
                    "crop",
                    "anchor",
                    "view",
                    "fit",
                    "trim_step",
                    "trim_every",
                    "trim_steps",
                ],
            )?;
            let graphic = req_i64(&kp, kind_table, "graphic")?;
            if graphic < 0 {
                return Err(kp.err("`graphic` must not be negative"));
            }
            let multiply = opt_i64(&kp, kind_table, "multiply")?.unwrap_or(1) as i32;
            let add = opt_i64(&kp, kind_table, "add")?.unwrap_or(0) as i32;
            let frames = opt_i64(&kp, kind_table, "frames")?.unwrap_or(1);
            if frames < 1 {
                return Err(kp.err("`frames` must be at least 1"));
            }
            let frame_width = opt_i64(&kp, kind_table, "frame_width")?.map(|value| value as i32);
            let crop = opt_rect(&kp, kind_table, "crop")?;
            let anchor = opt_rect_table(&kp, kind_table, "anchor")?;
            let view = opt_rect_table(&kp, kind_table, "view")?;
            let fit = opt_rect_table(&kp, kind_table, "fit")?;
            let trim_step = opt_i64(&kp, kind_table, "trim_step")?.unwrap_or(20) as i32;
            let trim_every = opt_i64(&kp, kind_table, "trim_every")?.unwrap_or(50) as i32;
            let trim_steps = opt_i64(&kp, kind_table, "trim_steps")?.unwrap_or(3) as i32;
            theme.picture_kinds.insert(
                name.clone(),
                PictureKind {
                    graphic: graphic as u32,
                    multiply,
                    add,
                    frames: frames as u32,
                    frame_width,
                    crop,
                    anchor,
                    view,
                    fit,
                    trim_step,
                    trim_every,
                    trim_steps,
                },
            );
        }
    }
    Ok(theme)
}

fn parse_edit_rounded(p: &P<'_>, value: &Value) -> Result<EditRounded, GuiError> {
    let raw = table(p, value, "rounded")?;
    check_keys(p, raw, &["radius", "fill", "line", "inner_line"])?;
    let radius = opt_rect_table(p, raw, "radius")?.unwrap_or([4, 4]);
    let fill = req_str(p, raw, "fill")?.to_owned();
    if fill.starts_with('#') {
        check_color(p, &fill, "fill")?;
    }
    let line = req_str(p, raw, "line")?.to_owned();
    if line.starts_with('#') {
        check_color(p, &line, "line")?;
    }
    let inner_line = opt_str(p, raw, "inner_line")?;
    if let Some(inner) = &inner_line
        && inner.starts_with('#')
    {
        check_color(p, inner, "inner_line")?;
    }
    Ok(EditRounded {
        radius,
        fill,
        line,
        inner_line,
    })
}

fn parse_pair(p: &P<'_>, value: &Value, what: &str) -> Result<[i32; 2], GuiError> {
    let array = value
        .as_array()
        .ok_or_else(|| p.err(format!("`{what}` must be a pair of numbers")))?;
    if array.len() != 2 {
        return Err(p.err(format!("`{what}` must have two numbers")));
    }
    Ok([
        i64_value(p, &array[0], what)? as i32,
        i64_value(p, &array[1], what)? as i32,
    ])
}

fn parse_edit_strength(p: &P<'_>, value: &Value) -> Result<EditStrength, GuiError> {
    let raw = table(p, value, "strength")?;
    check_keys(
        p,
        raw,
        &[
            "sprite",
            "back",
            "fill",
            "place",
            "back_place",
            "fill_place",
            "alpha",
            "fill_step",
            "words_place",
            "words",
            "colors",
        ],
    )?;
    let sprite = req_str(p, raw, "sprite")?.to_owned();
    let back = req_str(p, raw, "back")?.to_owned();
    let fill = req_str(p, raw, "fill")?.to_owned();
    let place = match raw.get("place") {
        None => [-51, 1],
        Some(value) => parse_pair(p, value, "place")?,
    };
    let back_place = match raw.get("back_place") {
        None => [-46, -3],
        Some(value) => parse_pair(p, value, "back_place")?,
    };
    let fill_place = match raw.get("fill_place") {
        None => [-46, -3],
        Some(value) => parse_pair(p, value, "fill_place")?,
    };
    let alpha = match raw.get("alpha") {
        None => 25,
        Some(value) => {
            let alpha = i64_value(p, value, "alpha")?;
            if !(0..=255).contains(&alpha) {
                return Err(p.err("`alpha` must be between 0 and 255"));
            }
            alpha as u8
        }
    };
    let fill_step = match raw.get("fill_step") {
        None => 4,
        Some(value) => i64_value(p, value, "fill_step")? as i32,
    };
    let words_place = match raw.get("words_place") {
        None => [-27, 2],
        Some(value) => parse_pair(p, value, "words_place")?,
    };
    let words = match raw.get("words") {
        None => vec![
            "weak".to_owned(),
            "okay".to_owned(),
            "good".to_owned(),
            "strong".to_owned(),
        ],
        Some(value) => string_list(p, value, "words")?,
    };
    let colors = match raw.get("colors") {
        None => vec!["#000000".to_owned(); words.len()],
        Some(value) => string_list(p, value, "colors")?,
    };
    for color in &colors {
        if color.starts_with('#') {
            check_color(p, color, "colors")?;
        }
    }
    Ok(EditStrength {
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
    })
}

pub fn merge_theme(into: &mut GuiTheme, other: GuiTheme) {
    into.colors.extend(other.colors);
    into.styles.extend(other.styles);
    into.edit_looks.extend(other.edit_looks);
    into.picture_kinds.extend(other.picture_kinds);
}

// ----- Sprites -----

pub fn parse_sprites(file: &str, text: &str) -> Result<Vec<SpriteDef>, GuiError> {
    let document = parse_table(file, text)?;
    let p = P {
        file,
        context: "sprites",
    };
    check_keys(&p, &document, &["sprite"])?;
    let mut out = Vec::new();
    let Some(Value::Array(items)) = document.get("sprite") else {
        if document.get("sprite").is_some() {
            return Err(p.err("`sprite` must be an array of tables (`[[sprite]]`)"));
        }
        return Ok(out);
    };
    for (index, item) in items.iter().enumerate() {
        let raw = item
            .as_table()
            .ok_or_else(|| p.err(format!("sprite {index} must be a table")))?;
        let key_for_context = raw
            .get("key")
            .and_then(Value::as_str)
            .map(|key| format!("sprite `{key}`"))
            .unwrap_or_else(|| format!("sprite {}", index + 1));
        let sp = P {
            file,
            context: &key_for_context,
        };
        check_keys(
            &sp,
            raw,
            &[
                "key",
                "name",
                "file",
                "graphic",
                "rect",
                "transparent",
                "states",
                "frames",
                "slices",
                "accept",
            ],
        )?;
        let key = req_str(&sp, raw, "key")?;
        let name = req_str(&sp, raw, "name")?;
        let file_no = req_i64(&sp, raw, "file")?;
        if file_no < 0 {
            return Err(sp.err("`file` must not be negative"));
        }
        let graphic = req_i64(&sp, raw, "graphic")?;
        if graphic < 0 {
            return Err(sp.err("`graphic` must not be negative"));
        }
        let rect = req_rect(&sp, raw, "rect")?;
        let transparent = match opt_str(&sp, raw, "transparent")? {
            None => Transparent::None,
            Some(value) => match value.as_str() {
                "black" => Transparent::Black,
                "none" => Transparent::None,
                other => {
                    return Err(sp.err(format!(
                        "`transparent` must be `black` or `none`, found `{other}`"
                    )));
                }
            },
        };
        let mut states = BTreeMap::new();
        if let Some(value) = raw.get("states") {
            let state_table = table(&sp, value, "states")?;
            for (state_name, rect_value) in state_table {
                states.insert(
                    state_name.clone(),
                    rect_from_value(&sp, rect_value, state_name)?,
                );
            }
        }
        let slices = match raw.get("slices") {
            None => None,
            Some(Value::Array(values)) => {
                if values.len() != 4 {
                    return Err(
                        sp.err("`slices` must have four numbers (left, top, right, bottom)")
                    );
                }
                let mut numbers = [0i32; 4];
                for (index, value) in values.iter().enumerate() {
                    let number = i64_value(&sp, value, "slices")?;
                    if number < 0 || number > i64::from(i32::MAX) {
                        return Err(sp.err("`slices` numbers must be between 0 and 2147483647"));
                    }
                    numbers[index] = number as i32;
                }
                Some(numbers)
            }
            Some(Value::Table(table)) => {
                let slp = P {
                    file,
                    context: &format!("{key_for_context} slices"),
                };
                check_keys(&slp, table, &["left", "top", "right", "bottom"])?;
                let mut numbers = [0i32; 4];
                for (index, key) in ["left", "top", "right", "bottom"].iter().enumerate() {
                    let number = req_i64(&slp, table, key)?;
                    if number < 0 || number > i64::from(i32::MAX) {
                        return Err(slp.err("`slices` numbers must be between 0 and 2147483647"));
                    }
                    numbers[index] = number as i32;
                }
                Some(numbers)
            }
            Some(_) => {
                return Err(sp.err("`slices` must be [left, top, right, bottom]"));
            }
        };
        let frames = match raw.get("frames") {
            None => None,
            Some(value) => {
                let frames_table = table(&sp, value, "frames")?;
                let fp = P {
                    file,
                    context: &format!("{key_for_context} frames"),
                };
                check_keys(&fp, frames_table, &["count", "step", "ticks"])?;
                let count = req_i64(&fp, frames_table, "count")?;
                if count <= 0 {
                    return Err(fp.err("`count` must be at least 1"));
                }
                let step_value = frames_table
                    .get("step")
                    .ok_or_else(|| fp.err("missing required field `step`"))?;
                let step_array = step_value
                    .as_array()
                    .ok_or_else(|| fp.err("`step` must be a pair of numbers"))?;
                if step_array.len() != 2 {
                    return Err(fp.err("`step` must have two numbers"));
                }
                let step = [
                    i64_value(&fp, &step_array[0], "step")? as i32,
                    i64_value(&fp, &step_array[1], "step")? as i32,
                ];
                let ticks = req_i64(&fp, frames_table, "ticks")?;
                if ticks < 0 {
                    return Err(fp.err("`ticks` must not be negative"));
                }
                Some(SpriteFrames {
                    count: count as u32,
                    step,
                    ticks: ticks as u32,
                })
            }
        };
        let accept = match raw.get("accept") {
            None => Vec::new(),
            Some(value) => parse_accept(&sp, value)?,
        };
        out.push(SpriteDef {
            key,
            name,
            file: file_no as u32,
            graphic: graphic as u32,
            rect,
            transparent,
            states,
            frames,
            slices,
            accept,
        });
    }
    Ok(out)
}

// ----- Screens -----

fn parse_cond_list(p: &P<'_>, value: &Value, what: &str) -> Result<Vec<Condition>, GuiError> {
    let array = value
        .as_array()
        .ok_or_else(|| p.err(format!("`{what}` must be a list of conditions")))?;
    array.iter().map(|item| parse_condition(p, item)).collect()
}

fn parse_opt_conditions(p: &P<'_>, table: &Table, key: &str) -> Result<Vec<Condition>, GuiError> {
    match table.get(key) {
        None => Ok(Vec::new()),
        Some(value) => parse_cond_list(p, value, key),
    }
}

fn parse_condition(p: &P<'_>, value: &Value) -> Result<Condition, GuiError> {
    let raw = value
        .as_table()
        .ok_or_else(|| p.err("condition must be a table"))?;
    if raw.len() == 1 {
        if let Some(any_value) = raw.get("any") {
            let array = any_value
                .as_array()
                .ok_or_else(|| p.err("`any` must be a list of conditions"))?;
            let items = array
                .iter()
                .map(|item| parse_condition(p, item))
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(Condition::Any(items));
        }
        if let Some(all_value) = raw.get("all") {
            let array = all_value
                .as_array()
                .ok_or_else(|| p.err("`all` must be a list of conditions"))?;
            let items = array
                .iter()
                .map(|item| parse_condition(p, item))
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(Condition::All(items));
        }
    }
    let mut subject: Option<Subject> = None;
    let mut ops: Vec<ConditionOp> = Vec::new();
    for (key, item) in raw {
        match key.as_str() {
            "value" => {
                if subject.is_some() {
                    return Err(p.err("condition has more than one subject"));
                }
                subject = Some(Subject::Value(str_value(p, item, "value")?.to_owned()));
            }
            "hovered" => {
                if subject.is_some() {
                    return Err(p.err("condition has more than one subject"));
                }
                subject = Some(Subject::Hovered(str_value(p, item, "hovered")?.to_owned()));
            }
            "pressed" => {
                if subject.is_some() {
                    return Err(p.err("condition has more than one subject"));
                }
                subject = Some(Subject::Pressed(str_value(p, item, "pressed")?.to_owned()));
            }
            "focused" => {
                if subject.is_some() {
                    return Err(p.err("condition has more than one subject"));
                }
                subject = Some(Subject::Focused(str_value(p, item, "focused")?.to_owned()));
            }
            "is" => ops.push(ConditionOp::Is(parse_operand(p, item)?)),
            "not" => ops.push(ConditionOp::Not(parse_operand(p, item)?)),
            "more_than" => ops.push(ConditionOp::MoreThan(parse_operand(p, item)?)),
            "less_than" => ops.push(ConditionOp::LessThan(parse_operand(p, item)?)),
            "empty" => ops.push(ConditionOp::Empty(bool_value(p, item, "empty")?)),
            other => {
                return Err(p.err(format!("unknown condition field `{other}`")));
            }
        }
    }
    let subject = subject.ok_or_else(|| {
        p.err("condition needs a subject (`value`, `hovered`, `pressed` or `focused`)")
    })?;
    if ops.is_empty() {
        if matches!(subject, Subject::Value(_)) {
            return Err(
                p.err("condition needs a test (`is`, `not`, `more_than`, `less_than` or `empty`)")
            );
        }
        ops.push(ConditionOp::Is(Operand::Literal(OperandValue::Flag(true))));
    }
    if ops.len() == 1 {
        Ok(Condition::Test(ConditionTest {
            subject,
            op: ops.remove(0),
        }))
    } else {
        Ok(Condition::All(
            ops.into_iter()
                .map(|op| {
                    Condition::Test(ConditionTest {
                        subject: subject.clone(),
                        op,
                    })
                })
                .collect(),
        ))
    }
}

fn parse_operand(p: &P<'_>, value: &Value) -> Result<Operand, GuiError> {
    match value {
        Value::Table(map) => {
            let op = P {
                file: p.file,
                context: p.context,
            };
            check_keys(&op, map, &["value"])?;
            let key = map
                .get("value")
                .ok_or_else(|| p.err("value reference needs `value = \"key\"`"))?;
            Ok(Operand::Value(str_value(p, key, "value")?.to_owned()))
        }
        Value::String(text) => Ok(Operand::Literal(OperandValue::Text(text.clone()))),
        Value::Integer(number) => Ok(Operand::Literal(OperandValue::Number(*number))),
        Value::Boolean(flag) => Ok(Operand::Literal(OperandValue::Flag(*flag))),
        _ => {
            Err(p.err("condition value must be text, a number, true/false or { value = \"...\" }"))
        }
    }
}

fn parse_shift(p: &P<'_>, value: &Value) -> Result<Vec<ShiftRule>, GuiError> {
    let array = value
        .as_array()
        .ok_or_else(|| p.err("`shift` must be a list of rules"))?;
    let mut out = Vec::new();
    for item in array {
        let raw = item
            .as_table()
            .ok_or_else(|| p.err("each shift rule must be a table"))?;
        let sp = P {
            file: p.file,
            context: &format!("{} shift rule", p.context),
        };
        check_keys(&sp, raw, &["value", "from", "x", "y"])?;
        let value_key = req_str(&sp, raw, "value")?;
        let from = opt_i64(&sp, raw, "from")?.unwrap_or(0);
        let x = opt_i64(&sp, raw, "x")?.unwrap_or(0);
        let y = opt_i64(&sp, raw, "y")?.unwrap_or(0);
        out.push(ShiftRule {
            value: value_key,
            from,
            x,
            y,
        });
    }
    Ok(out)
}

fn parse_tooltip(p: &P<'_>, value: &Value) -> Result<TooltipRef, GuiError> {
    let raw = value
        .as_table()
        .ok_or_else(|| p.err("`tooltip` must be a table like { screen = \"item-tip\" }"))?;
    let tp = P {
        file: p.file,
        context: &format!("{} tooltip", p.context),
    };
    check_keys(&tp, raw, &["screen", "at", "flip"])?;
    let screen = req_str(&tp, raw, "screen")?;
    let at = opt_rect_table(&tp, raw, "at")?;
    let flip = opt_rect_table(&tp, raw, "flip")?;
    Ok(TooltipRef { screen, at, flip })
}

fn parse_drop(p: &P<'_>, value: &Value) -> Result<Vec<DropRule>, GuiError> {
    let array = value
        .as_array()
        .ok_or_else(|| p.err("`drop` must be a list of rules like [{ item = \"action\" }]"))?;
    let mut out = Vec::new();
    for item in array {
        let raw = item
            .as_table()
            .ok_or_else(|| p.err("each drop rule must be a table"))?;
        if raw.len() != 1 {
            return Err(p.err("a drop rule has one `kind = \"action\"` entry"));
        }
        for (kind, action) in raw {
            out.push(DropRule {
                kind: kind.clone(),
                action: str_value(p, action, kind)?.to_owned(),
            });
        }
    }
    Ok(out)
}

fn parse_scroll_part(p: &P<'_>, value: &Value, what: &str) -> Result<ScrollPart, GuiError> {
    let raw = value
        .as_table()
        .ok_or_else(|| p.err(format!("`{what}` must be a table")))?;
    let sp = P {
        file: p.file,
        context: &format!("{} `{what}`", p.context),
    };
    check_keys(&sp, raw, &["rect", "hit", "sprite", "action"])?;
    let rect = req_rect(&sp, raw, "rect")?;
    let hit = opt_rect(&sp, raw, "hit")?;
    let sprite = req_str(&sp, raw, "sprite")?;
    let action = opt_str(&sp, raw, "action")?;
    Ok(ScrollPart {
        rect,
        hit,
        sprite,
        action,
    })
}

fn parse_slider_knob(p: &P<'_>, value: &Value) -> Result<SliderKnob, GuiError> {
    let raw = value
        .as_table()
        .ok_or_else(|| p.err("`knob` must be a table"))?;
    let kp = P {
        file: p.file,
        context: &format!("{} knob", p.context),
    };
    check_keys(&kp, raw, &["rect", "hit", "sprite"])?;
    Ok(SliderKnob {
        rect: req_rect(&kp, raw, "rect")?,
        hit: opt_rect(&kp, raw, "hit")?,
        sprite: req_str(&kp, raw, "sprite")?,
    })
}

fn parse_places(p: &P<'_>, value: &Value) -> Result<Places, GuiError> {
    let raw = table(p, value, "places")?;
    let mut out = Places::new();
    for (count_key, places_value) in raw {
        let count: u32 = count_key.parse().map_err(|_| {
            p.err(format!(
                "`places` key `{count_key}` is not a number of entries"
            ))
        })?;
        let array = places_value.as_array().ok_or_else(|| {
            p.err(format!(
                "`places.{count}` must be a list of [x, y] positions"
            ))
        })?;
        let mut positions = Vec::with_capacity(array.len());
        for item in array {
            let pair = item
                .as_array()
                .ok_or_else(|| p.err(format!("`places.{count}` entries must be [x, y]")))?;
            if pair.len() != 2 {
                return Err(p.err(format!("`places.{count}` entries must have two numbers")));
            }
            positions.push([
                i64_value(p, &pair[0], "places")? as i32,
                i64_value(p, &pair[1], "places")? as i32,
            ]);
        }
        out.insert(count, positions);
    }
    Ok(out)
}

fn parse_numeric_ref(p: &P<'_>, value: &Value, what: &str) -> Result<NumericRef, GuiError> {
    match value {
        Value::Integer(number) => Ok(NumericRef::Fixed(*number)),
        Value::String(key) => Ok(NumericRef::Value(key.clone())),
        Value::Table(raw) => {
            let rp = P {
                file: p.file,
                context: &format!("{} `{what}`", p.context),
            };
            check_keys(&rp, raw, &["value"])?;
            let key = raw
                .get("value")
                .ok_or_else(|| rp.err("expected `{ value = \"...\" }`"))?;
            Ok(NumericRef::Value(str_value(&rp, key, "value")?.to_owned()))
        }
        _ => Err(p.err(format!("`{what}` must be a number or a value key"))),
    }
}

fn opt_numeric_ref(p: &P<'_>, table: &Table, key: &str) -> Result<Option<NumericRef>, GuiError> {
    match table.get(key) {
        None => Ok(None),
        Some(value) => Ok(Some(parse_numeric_ref(p, value, key)?)),
    }
}

fn parse_frame_ref(p: &P<'_>, value: &Value) -> Result<NumericRef, GuiError> {
    parse_numeric_ref(p, value, "frame")
}

fn parse_state_ref(p: &P<'_>, value: &Value) -> Result<StateRef, GuiError> {
    match value {
        Value::String(name) => Ok(StateRef::Name(name.clone())),
        Value::Table(raw) => {
            let sp = P {
                file: p.file,
                context: &format!("{} state", p.context),
            };
            check_keys(&sp, raw, &["value"])?;
            let key = raw
                .get("value")
                .ok_or_else(|| sp.err("expected `{ value = \"...\" }`"))?;
            Ok(StateRef::Value(str_value(&sp, key, "value")?.to_owned()))
        }
        _ => Err(p.err("`state` must be a state name or { value = \"...\" }")),
    }
}

fn parse_string_or_value(
    p: &P<'_>,
    value: &Value,
    what: &str,
    check_color_value: bool,
) -> Result<(Option<String>, Option<String>), GuiError> {
    match value {
        Value::String(text) => {
            if check_color_value && text.starts_with('#') {
                check_color(p, text, what)?;
            }
            Ok((Some(text.clone()), None))
        }
        Value::Table(raw) => {
            let rp = P {
                file: p.file,
                context: &format!("{} `{what}`", p.context),
            };
            check_keys(&rp, raw, &["value"])?;
            let key = raw
                .get("value")
                .ok_or_else(|| rp.err("expected `{ value = \"\" }`"))?;
            Ok((None, Some(str_value(&rp, key, "value")?.to_owned())))
        }
        _ => Err(p.err(format!("`{what}` must be text or {{ value = \"...\" }}"))),
    }
}

fn parse_alpha_value(p: &P<'_>, value: &Value) -> Result<(Option<u8>, Option<String>), GuiError> {
    match value {
        Value::Integer(alpha) => {
            if !(0..=255).contains(alpha) {
                return Err(p.err("`alpha` must be between 0 and 255"));
            }
            Ok((Some(*alpha as u8), None))
        }
        Value::Table(raw) => {
            let rp = P {
                file: p.file,
                context: &format!("{} `alpha`", p.context),
            };
            check_keys(&rp, raw, &["value"])?;
            let key = raw
                .get("value")
                .ok_or_else(|| rp.err("expected `{ value = \"...\" }`"))?;
            Ok((None, Some(str_value(&rp, key, "value")?.to_owned())))
        }
        _ => Err(p.err("`alpha` must be a number or { value = \"...\" }")),
    }
}

fn parse_accept(p: &P<'_>, value: &Value) -> Result<Vec<String>, GuiError> {
    match value {
        Value::String(text) => Ok(vec![text.clone()]),
        Value::Array(_) => string_list(p, value, "accept"),
        _ => Err(p.err("`accept` must be text or a list of finding kinds")),
    }
}

fn parse_follow(p: &P<'_>, value: &Value) -> Result<Follow, GuiError> {
    let raw = value
        .as_table()
        .ok_or_else(|| p.err("`follow` must be a table"))?;
    let fp = P {
        file: p.file,
        context: &format!("{} follow", p.context),
    };
    check_keys(&fp, raw, &["what", "keys", "offset", "inside", "flip"])?;
    let keys = match raw.get("keys") {
        None => Vec::new(),
        Some(value) => {
            let array = value
                .as_array()
                .ok_or_else(|| fp.err("`keys` must be a list of [x_key, y_key] pairs"))?;
            let mut out = Vec::with_capacity(array.len());
            for pair in array {
                let pair_array = pair
                    .as_array()
                    .ok_or_else(|| fp.err("each `keys` entry must be [x_key, y_key]"))?;
                if pair_array.len() != 2 {
                    return Err(fp.err("each `keys` entry must have two value keys"));
                }
                out.push([
                    str_value(&fp, &pair_array[0], "keys")?.to_owned(),
                    str_value(&fp, &pair_array[1], "keys")?.to_owned(),
                ]);
            }
            out
        }
    };
    Ok(Follow {
        what: req_str(&fp, raw, "what")?,
        keys,
        offset: opt_rect_table(&fp, raw, "offset")?,
        inside: opt_rect(&fp, raw, "inside")?,
        flip: opt_rect_table(&fp, raw, "flip")?,
    })
}

fn parse_span(p: &P<'_>, value: &Value) -> Result<ListSpan, GuiError> {
    let raw = value.as_table().ok_or_else(|| {
        p.err("`span` must be a table like { columns = \"item.columns\", rows = \"item.rows\" }")
    })?;
    let sp = P {
        file: p.file,
        context: &format!("{} span", p.context),
    };
    check_keys(&sp, raw, &["columns", "rows"])?;
    Ok(ListSpan {
        columns: req_str(&sp, raw, "columns")?,
        rows: req_str(&sp, raw, "rows")?,
    })
}

fn parse_bar_colors(p: &P<'_>, value: &Value) -> Result<Vec<BarColor>, GuiError> {
    let array = value
        .as_array()
        .ok_or_else(|| p.err("`colors` must be a list of { below, color } tables"))?;
    let mut out = Vec::with_capacity(array.len());
    for item in array {
        let raw = item
            .as_table()
            .ok_or_else(|| p.err("each color band must be a table"))?;
        let bp = P {
            file: p.file,
            context: &format!("{} color band", p.context),
        };
        check_keys(&bp, raw, &["below", "color"])?;
        let below = req_i64(&bp, raw, "below")? as i32;
        let color = req_str(&bp, raw, "color")?;
        if color.starts_with('#') {
            check_color(&bp, &color, "color")?;
        }
        out.push(BarColor { below, color });
    }
    Ok(out)
}

fn parse_align(p: &P<'_>, text: &str, kind: ElementKind) -> Result<Align, GuiError> {
    match (kind, text) {
        (ElementKind::Label, "left") => Ok(Align::Left),
        (ElementKind::Label, "center") => Ok(Align::Center),
        (ElementKind::Label, "right") => Ok(Align::Right),
        (ElementKind::Picture, "top-left") => Ok(Align::TopLeft),
        (ElementKind::Picture, "center") => Ok(Align::Center),
        _ => Err(p.err(format!(
            "`align` value `{text}` is not valid for this element"
        ))),
    }
}

fn parse_element_kind(p: &P<'_>, text: &str) -> Result<ElementKind, GuiError> {
    ElementKind::parse(text).ok_or_else(|| {
        p.err(format!(
            "unknown element kind `{text}` (expected image, fill, button, area, label, edit, list, scrollbar, slider, bar, picture, toggle, figure, group or special)"
        ))
    })
}

const COMMON_FIELDS: &[&str] = &[
    "id",
    "name",
    "kind",
    "parent",
    "hidden",
    "in_front",
    "rect",
    "hit",
    "hover_hit",
    "hit_shape",
    "when",
    "action",
    "right_action",
    "double_action",
    "hint",
    "tooltip",
    "sound",
    "drag",
    "drop",
    "accept",
    "anchor",
    "clip",
    "follow",
    "width",
    "height",
    "shift",
    "case",
];

fn allowed_fields(kind: ElementKind) -> &'static [&'static str] {
    match kind {
        ElementKind::Image => &["sprite", "state", "frame", "alpha", "tile", "grow"],
        ElementKind::Fill => &["color", "alpha", "grow"],
        ElementKind::Button => &["sprite", "state", "action", "caption"],
        ElementKind::Area => &["action", "hint"],
        ElementKind::Label => &[
            "text",
            "style",
            "color",
            "underline",
            "bold",
            "size",
            "align",
            "wrap",
            "line_height",
            "max_lines",
            "alpha",
        ],
        ElementKind::Edit => &[
            "value",
            "style",
            "max_length",
            "filter",
            "letter_case",
            "password",
            "multiline",
            "editable",
            "lines",
            "look",
            "border",
            "background",
            "strength",
            "spaces",
            "min",
            "max",
            "alpha",
        ],
        ElementKind::List => &[
            "source",
            "rows",
            "columns",
            "cell",
            "flow",
            "places",
            "tooltip",
            "span",
            "cell_height",
            "sprite",
            "tile",
            "alpha",
        ],
        ElementKind::Scrollbar => &[
            "target", "up", "down", "thumb", "travel", "step", "repeat", "offset", "position",
        ],
        ElementKind::Slider => &["value", "min", "max", "knob", "travel"],
        ElementKind::Bar => &[
            "value",
            "max",
            "sprite",
            "color",
            "direction",
            "length",
            "segments",
            "background",
            "alpha",
            "colors",
        ],
        ElementKind::Picture => &["value", "picture_kind", "align", "alpha", "state", "frame"],
        ElementKind::Toggle => &["value", "sprite", "action"],
        ElementKind::Figure => &["value", "direction", "pose"],
        ElementKind::Group => &[],
        ElementKind::Special => &["special", "settings"],
    }
}

fn parse_hit_shape(p: &P<'_>, value: &Value) -> Result<Vec<[i32; 2]>, GuiError> {
    let array = value
        .as_array()
        .ok_or_else(|| p.err("`hit_shape` must be a list of [x, y] points"))?;
    let mut points = Vec::with_capacity(array.len());
    for point in array {
        let pair = point
            .as_array()
            .ok_or_else(|| p.err("`hit_shape` points must be [x, y]"))?;
        if pair.len() != 2 {
            return Err(p.err("`hit_shape` points must have two numbers"));
        }
        points.push([
            i64_value(p, &pair[0], "hit_shape")? as i32,
            i64_value(p, &pair[1], "hit_shape")? as i32,
        ]);
    }
    if points.len() < 3 {
        return Err(p.err("`hit_shape` needs at least three points"));
    }
    Ok(points)
}

fn check_common_and_kind(
    p: &P<'_>,
    raw: &Table,
    kind: Option<ElementKind>,
    is_case: bool,
) -> Result<(), GuiError> {
    for key in raw.keys() {
        if is_case && key == "when" {
            continue;
        }
        if COMMON_FIELDS.contains(&key.as_str()) {
            if !is_case && matches!(key.as_str(), "id" | "name" | "kind") {
                continue;
            }
            if !is_case && key == "case" {
                continue;
            }
            if is_case && matches!(key.as_str(), "id" | "kind" | "case") {
                return Err(p.err(format!("`{key}` is not allowed in an element case")));
            }
            continue;
        }
        if let Some(kind) = kind
            && allowed_fields(kind).contains(&key.as_str())
        {
            continue;
        }
        let Some(kind) = kind else {
            // Element kind not known yet (fields before kind); checked later.
            continue;
        };
        return Err(p.err(format!(
            "unknown field `{key}` for a {} element",
            kind.as_str()
        )));
    }
    Ok(())
}

fn parse_case_fields(p: &P<'_>, raw: &Table, kind: ElementKind) -> Result<CaseFields, GuiError> {
    check_common_and_kind(p, raw, Some(kind), true)?;
    let mut fields = CaseFields::default();
    if let Some(value) = raw.get("name") {
        fields.name = Some(str_value(p, value, "name")?.to_owned());
    }
    if let Some(value) = raw.get("hidden") {
        fields.hidden = Some(bool_value(p, value, "hidden")?);
    }
    if let Some(value) = raw.get("in_front") {
        fields.in_front = Some(bool_value(p, value, "in_front")?);
    }
    if let Some(value) = raw.get("parent") {
        fields.parent = Some(match value {
            Value::String(text) => Some(text.clone()),
            _ => return Err(p.err("`parent` must be text")),
        });
    }
    if let Some(value) = raw.get("accept") {
        fields.accept = Some(parse_accept(p, value)?);
    }
    if let Some(value) = raw.get("clip") {
        fields.clip = Some(match value {
            Value::String(text) if text == "none" => None,
            _ => Some(rect_from_value(p, value, "clip")?),
        });
    }
    if let Some(value) = raw.get("follow") {
        fields.follow = Some(parse_follow(p, value)?);
    }
    if let Some(value) = raw.get("width") {
        fields.width = Some(parse_numeric_ref(p, value, "width")?);
    }
    if let Some(value) = raw.get("height") {
        fields.height = Some(parse_numeric_ref(p, value, "height")?);
    }
    if let Some(value) = raw.get("hit") {
        fields.hit = Some(match value {
            Value::String(text) if text == "none" => None,
            _ => Some(rect_from_value(p, value, "hit")?),
        });
    }
    if let Some(value) = raw.get("hover_hit") {
        fields.hover_hit = Some(match value {
            Value::String(text) if text == "none" => None,
            _ => Some(rect_from_value(p, value, "hover_hit")?),
        });
    }
    if let Some(value) = raw.get("hit_shape") {
        fields.hit_shape = Some(match value {
            Value::String(text) if text == "none" => None,
            _ => Some(parse_hit_shape(p, value)?),
        });
    }
    if let Some(value) = raw.get("rect") {
        fields.rect = Some(rect_from_value(p, value, "rect")?);
    }
    if raw.contains_key("action") {
        fields.action = Some(opt_str(p, raw, "action")?);
    }
    if raw.contains_key("right_action") {
        fields.right_action = Some(opt_str(p, raw, "right_action")?);
    }
    if raw.contains_key("double_action") {
        fields.double_action = Some(opt_str(p, raw, "double_action")?);
    }
    if raw.contains_key("hint") {
        fields.hint = Some(opt_str(p, raw, "hint")?);
    }
    if let Some(value) = raw.get("tooltip") {
        fields.tooltip = Some(Some(parse_tooltip(p, value)?));
    }
    if raw.contains_key("sound") {
        fields.sound = Some(opt_str(p, raw, "sound")?);
    }
    if let Some(value) = raw.get("drag") {
        let text = str_value(p, value, "drag")?;
        fields.drag =
            Some(Some(DragKind::parse(text).ok_or_else(|| {
                p.err(format!("unknown `drag` value `{text}`"))
            })?));
    }
    if let Some(value) = raw.get("drop") {
        fields.drop = Some(parse_drop(p, value)?);
    }
    if let Some(value) = raw.get("shift") {
        fields.shift = Some(parse_shift(p, value)?);
    }
    if let Some(value) = raw.get("sprite") {
        let (fixed, dynamic) = parse_string_or_value(p, value, "sprite", false)?;
        fields.sprite = fixed;
        fields.sprite_value = dynamic;
    }
    if let Some(value) = raw.get("state") {
        fields.state = Some(parse_state_ref(p, value)?);
    }
    if let Some(value) = raw.get("frame") {
        fields.frame = Some(parse_frame_ref(p, value)?);
    }
    if let Some(value) = raw.get("alpha") {
        let (alpha, dynamic) = parse_alpha_value(p, value)?;
        fields.alpha = alpha;
        fields.alpha_value = dynamic;
    }
    if let Some(value) = raw.get("tile") {
        fields.tile = Some(bool_value(p, value, "tile")?);
    }
    if let Some(value) = raw.get("color") {
        let (fixed, dynamic) = parse_string_or_value(p, value, "color", true)?;
        fields.color = fixed;
        fields.color_value = dynamic;
    }
    if let Some(value) = raw.get("caption") {
        fields.caption = Some(str_value(p, value, "caption")?.to_owned());
    }
    if let Some(value) = raw.get("text") {
        fields.text = Some(str_value(p, value, "text")?.to_owned());
    }
    if let Some(value) = raw.get("style") {
        let (fixed, dynamic) = parse_string_or_value(p, value, "style", false)?;
        fields.style = fixed;
        fields.style_value = dynamic;
    }
    if let Some(value) = raw.get("underline") {
        fields.underline = Some(bool_value(p, value, "underline")?);
    }
    if let Some(value) = raw.get("bold") {
        fields.bold = Some(bool_value(p, value, "bold")?);
    }
    if let Some(value) = raw.get("size") {
        fields.size = Some(i64_value(p, value, "size")? as i32);
    }
    if let Some(value) = raw.get("align") {
        fields.align = Some(parse_align(p, str_value(p, value, "align")?, kind)?);
    }
    if let Some(value) = raw.get("wrap") {
        fields.wrap = Some(i64_value(p, value, "wrap")? as i32);
    }
    if let Some(value) = raw.get("line_height") {
        fields.line_height = Some(i64_value(p, value, "line_height")? as i32);
    }
    if let Some(value) = raw.get("max_lines") {
        fields.max_lines = Some(i64_value(p, value, "max_lines")? as i32);
    }
    if let Some(value) = raw.get("value") {
        fields.value = Some(str_value(p, value, "value")?.to_owned());
    }
    if let Some(value) = raw.get("max_length") {
        fields.max_length = Some(i64_value(p, value, "max_length")? as i32);
    }
    if let Some(value) = raw.get("filter") {
        let text = str_value(p, value, "filter")?;
        fields.filter = Some(
            EditFilter::parse(text)
                .ok_or_else(|| p.err(format!("unknown edit filter `{text}`")))?,
        );
    }
    if let Some(value) = raw.get("letter_case") {
        let text = str_value(p, value, "letter_case")?;
        fields.letter_case = Some(
            TextCase::parse(text).ok_or_else(|| p.err(format!("unknown text case `{text}`")))?,
        );
    }
    if let Some(value) = raw.get("password") {
        fields.password = Some(bool_value(p, value, "password")?);
    }
    if let Some(value) = raw.get("multiline") {
        fields.multiline = Some(bool_value(p, value, "multiline")?);
    }
    if let Some(value) = raw.get("editable") {
        fields.editable = Some(bool_value(p, value, "editable")?);
    }
    if let Some(value) = raw.get("lines") {
        fields.lines = Some(i64_value(p, value, "lines")? as i32);
    }
    if let Some(value) = raw.get("picture_kind") {
        fields.picture_kind = Some(str_value(p, value, "picture_kind")?.to_owned());
    }
    if let Some(value) = raw.get("look") {
        fields.look = Some(str_value(p, value, "look")?.to_owned());
    }
    if let Some(value) = raw.get("border") {
        fields.border = Some(bool_value(p, value, "border")?);
    }
    if let Some(value) = raw.get("background") {
        if kind == ElementKind::Bar {
            fields.bar_background = Some(str_value(p, value, "background")?.to_owned());
        } else {
            fields.background = Some(bool_value(p, value, "background")?);
        }
    }
    if let Some(value) = raw.get("strength") {
        fields.strength = Some(bool_value(p, value, "strength")?);
    }
    if let Some(value) = raw.get("spaces") {
        let text = str_value(p, value, "spaces")?;
        fields.spaces = Some(
            Spaces::parse(text).ok_or_else(|| p.err(format!("unknown spaces rule `{text}`")))?,
        );
    }
    if let Some(value) = raw.get("min") {
        fields.min = Some(parse_numeric_ref(p, value, "min")?);
    }
    if let Some(value) = raw.get("max") {
        fields.max = Some(parse_numeric_ref(p, value, "max")?);
    }
    if let Some(value) = raw.get("source") {
        fields.source = Some(str_value(p, value, "source")?.to_owned());
    }
    if let Some(value) = raw.get("rows") {
        fields.rows = Some(i64_value(p, value, "rows")? as i32);
    }
    if let Some(value) = raw.get("columns") {
        fields.columns = Some(i64_value(p, value, "columns")? as i32);
    }
    if let Some(value) = raw.get("cell") {
        let array = value
            .as_array()
            .ok_or_else(|| p.err("`cell` must be [width, height]"))?;
        if array.len() != 2 {
            return Err(p.err("`cell` must have two numbers"));
        }
        fields.cell = Some([
            i64_value(p, &array[0], "cell")? as i32,
            i64_value(p, &array[1], "cell")? as i32,
        ]);
    }
    if let Some(value) = raw.get("flow") {
        let text = str_value(p, value, "flow")?;
        fields.flow = Some(
            ListFlow::parse(text).ok_or_else(|| p.err(format!("unknown list flow `{text}`")))?,
        );
    }
    if let Some(value) = raw.get("span") {
        fields.span = Some(parse_span(p, value)?);
    }
    if let Some(value) = raw.get("cell_height") {
        fields.cell_height = Some(parse_numeric_ref(p, value, "cell_height")?);
    }
    if let Some(value) = raw.get("grow") {
        fields.grow = Some(bool_value(p, value, "grow")?);
    }
    if let Some(value) = raw.get("places") {
        fields.places = Some(parse_places(p, value)?);
    }
    if let Some(value) = raw.get("target") {
        fields.target = Some(str_value(p, value, "target")?.to_owned());
    }
    if let Some(value) = raw.get("up") {
        fields.up = Some(parse_scroll_part(p, value, "up")?);
    }
    if let Some(value) = raw.get("down") {
        fields.down = Some(parse_scroll_part(p, value, "down")?);
    }
    if let Some(value) = raw.get("thumb") {
        fields.thumb = Some(parse_scroll_part(p, value, "thumb")?);
    }
    if let Some(value) = raw.get("travel") {
        fields.travel = Some(i64_value(p, value, "travel")? as i32);
    }
    if let Some(value) = raw.get("step") {
        fields.step = Some(i64_value(p, value, "step")? as i32);
    }
    if let Some(value) = raw.get("repeat") {
        fields.repeat = Some(i64_value(p, value, "repeat")? as i32);
    }
    if let Some(value) = raw.get("offset") {
        fields.offset = Some(str_value(p, value, "offset")?.to_owned());
    }
    if let Some(value) = raw.get("position") {
        fields.position = Some(parse_numeric_ref(p, value, "position")?);
    }
    if let Some(value) = raw.get("knob") {
        fields.knob = Some(parse_slider_knob(p, value)?);
    }
    if let Some(value) = raw.get("colors") {
        fields.bar_colors = Some(parse_bar_colors(p, value)?);
    }
    if let Some(value) = raw.get("segments") {
        fields.segments = Some(i64_value(p, value, "segments")? as i32);
    }
    if let Some(value) = raw.get("length") {
        fields.length = Some(i64_value(p, value, "length")? as i32);
    }
    if let Some(value) = raw.get("direction") {
        fields.direction = Some(parse_numeric_ref(p, value, "direction")?);
    }
    if let Some(value) = raw.get("pose") {
        fields.pose = Some(str_value(p, value, "pose")?.to_owned());
    }
    if let Some(value) = raw.get("special") {
        let name = str_value(p, value, "special")?;
        if !ALLOWED_SPECIALS.contains(&name) {
            return Err(p.err(format!(
                "unknown special `{name}` (allowed: {})",
                ALLOWED_SPECIALS.join(", ")
            )));
        }
        fields.special = Some(name.to_owned());
    }
    if let Some(value) = raw.get("settings") {
        fields.settings = parse_settings(p, raw)?.or(Some(BTreeMap::new()));
        let _ = value;
    }
    Ok(fields)
}

fn parse_element(p: &P<'_>, value: &Value) -> Result<Element, GuiError> {
    let raw = value
        .as_table()
        .ok_or_else(|| p.err("element must be a table (`[[element]]`)"))?;
    let id = raw
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| p.err("missing required field `id`"))?
        .to_owned();
    let ep = P {
        file: p.file,
        context: &format!("element `{id}`"),
    };
    let kind_text = req_str(&ep, raw, "kind")?;
    let kind = parse_element_kind(&ep, &kind_text)?;
    check_common_and_kind(&ep, raw, Some(kind), false)?;
    let name = opt_str(&ep, raw, "name")?.unwrap_or_default();
    let hidden = opt_bool(&ep, raw, "hidden")?.unwrap_or(false);
    let in_front = opt_bool(&ep, raw, "in_front")?.unwrap_or(false);
    let parent = opt_str(&ep, raw, "parent")?;
    let accept = match raw.get("accept") {
        None => Vec::new(),
        Some(value) => parse_accept(&ep, value)?,
    };
    let clip = match raw.get("clip") {
        None => None,
        Some(Value::String(text)) if text == "none" => None,
        Some(value) => Some(rect_from_value(&ep, value, "clip")?),
    };
    let follow = match raw.get("follow") {
        None => None,
        Some(value) => Some(parse_follow(&ep, value)?),
    };
    let width = opt_numeric_ref(&ep, raw, "width")?;
    let height = opt_numeric_ref(&ep, raw, "height")?;
    let rect = req_rect(&ep, raw, "rect")?;
    let hit = opt_rect(&ep, raw, "hit")?;
    let hover_hit = opt_rect(&ep, raw, "hover_hit")?;
    let hit_shape = match raw.get("hit_shape") {
        None => None,
        Some(value) => Some(parse_hit_shape(&ep, value)?),
    };
    let when = parse_opt_conditions(&ep, raw, "when")?;
    let shift = match raw.get("shift") {
        None => Vec::new(),
        Some(value) => parse_shift(&ep, value)?,
    };
    let action = opt_str(&ep, raw, "action")?;
    let right_action = opt_str(&ep, raw, "right_action")?;
    let double_action = opt_str(&ep, raw, "double_action")?;
    let hint = opt_str(&ep, raw, "hint")?;
    let tooltip = match raw.get("tooltip") {
        None => None,
        Some(value) => Some(parse_tooltip(&ep, value)?),
    };
    let sound = opt_str(&ep, raw, "sound")?;
    let drag = match raw.get("drag") {
        None => None,
        Some(value) => {
            let text = str_value(&ep, value, "drag")?;
            Some(
                DragKind::parse(text)
                    .ok_or_else(|| ep.err(format!("unknown `drag` value `{text}`")))?,
            )
        }
    };
    let drop = match raw.get("drop") {
        None => Vec::new(),
        Some(value) => parse_drop(&ep, value)?,
    };
    let anchor = match raw.get("anchor") {
        None => None,
        Some(value) => Some(match value {
            Value::String(text) => vec![text.clone()],
            Value::Array(_) => string_list(&ep, value, "anchor")?,
            _ => return Err(ep.err("`anchor` must be text or a list of edge names")),
        }),
    };
    let (sprite, sprite_value) = match raw.get("sprite") {
        None => (None, None),
        Some(value) => parse_string_or_value(&ep, value, "sprite", false)?,
    };
    let (alpha, alpha_value) = match raw.get("alpha") {
        None => (None, None),
        Some(value) => parse_alpha_value(&ep, value)?,
    };
    let (color, color_value) = match raw.get("color") {
        None => (None, None),
        Some(value) => parse_string_or_value(&ep, value, "color", true)?,
    };
    let (style, style_value) = match raw.get("style") {
        None => (None, None),
        Some(value) => parse_string_or_value(&ep, value, "style", false)?,
    };
    let bar_background = match raw.get("background") {
        Some(Value::String(text)) if kind == ElementKind::Bar => Some(text.clone()),
        _ => None,
    };
    let mut element = Element {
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
        accept,
        anchor,
        clip,
        follow,
        sprite,
        sprite_value,
        state: match raw.get("state") {
            None => None,
            Some(value) => Some(parse_state_ref(&ep, value)?),
        },
        frame: opt_numeric_ref(&ep, raw, "frame")?,
        alpha,
        alpha_value,
        tile: opt_bool(&ep, raw, "tile")?.unwrap_or(false),
        color,
        color_value,
        caption: opt_str(&ep, raw, "caption")?,
        text: opt_str(&ep, raw, "text")?,
        style,
        style_value,
        width,
        height,
        underline: opt_bool(&ep, raw, "underline")?,
        bold: opt_bool(&ep, raw, "bold")?,
        size: opt_i64(&ep, raw, "size")?.map(|value| value as i32),
        align: match raw.get("align") {
            None => None,
            Some(value) => Some(parse_align(&ep, str_value(&ep, value, "align")?, kind)?),
        },
        picture_kind: opt_str(&ep, raw, "picture_kind")?,
        wrap: opt_i64(&ep, raw, "wrap")?.map(|value| value as i32),
        line_height: opt_i64(&ep, raw, "line_height")?.map(|value| value as i32),
        max_lines: opt_i64(&ep, raw, "max_lines")?.map(|value| value as i32),
        value: opt_str(&ep, raw, "value")?,
        max_length: opt_i64(&ep, raw, "max_length")?.map(|value| value as i32),
        filter: match raw.get("filter") {
            None => None,
            Some(value) => {
                let text = str_value(&ep, value, "filter")?;
                Some(
                    EditFilter::parse(text)
                        .ok_or_else(|| ep.err(format!("unknown edit filter `{text}`")))?,
                )
            }
        },
        letter_case: match raw.get("letter_case") {
            None => None,
            Some(value) => {
                let text = str_value(&ep, value, "letter_case")?;
                Some(
                    TextCase::parse(text)
                        .ok_or_else(|| ep.err(format!("unknown text case `{text}`")))?,
                )
            }
        },
        password: opt_bool(&ep, raw, "password")?.unwrap_or(false),
        multiline: opt_bool(&ep, raw, "multiline")?.unwrap_or(false),
        editable: opt_bool(&ep, raw, "editable")?,
        lines: opt_i64(&ep, raw, "lines")?.map(|value| value as i32),
        look: opt_str(&ep, raw, "look")?,
        border: opt_bool(&ep, raw, "border")?.unwrap_or(false),
        background: if kind == ElementKind::Bar {
            false
        } else {
            opt_bool(&ep, raw, "background")?.unwrap_or(false)
        },
        strength: opt_bool(&ep, raw, "strength")?.unwrap_or(false),
        spaces: match raw.get("spaces") {
            None => None,
            Some(value) => {
                let text = str_value(&ep, value, "spaces")?;
                Some(
                    Spaces::parse(text)
                        .ok_or_else(|| ep.err(format!("unknown spaces rule `{text}`")))?,
                )
            }
        },
        min: opt_numeric_ref(&ep, raw, "min")?,
        max: opt_numeric_ref(&ep, raw, "max")?,
        source: opt_str(&ep, raw, "source")?,
        rows: opt_i64(&ep, raw, "rows")?.map(|value| value as i32),
        columns: opt_i64(&ep, raw, "columns")?.map(|value| value as i32),
        cell: match raw.get("cell") {
            None => None,
            Some(value) => {
                let array = value
                    .as_array()
                    .ok_or_else(|| ep.err("`cell` must be [width, height]"))?;
                if array.len() != 2 {
                    return Err(ep.err("`cell` must have two numbers"));
                }
                Some([
                    i64_value(&ep, &array[0], "cell")? as i32,
                    i64_value(&ep, &array[1], "cell")? as i32,
                ])
            }
        },
        flow: match raw.get("flow") {
            None => None,
            Some(value) => {
                let text = str_value(&ep, value, "flow")?;
                Some(
                    ListFlow::parse(text)
                        .ok_or_else(|| ep.err(format!("unknown list flow `{text}`")))?,
                )
            }
        },
        span: match raw.get("span") {
            None => None,
            Some(value) => Some(parse_span(&ep, value)?),
        },
        cell_height: opt_numeric_ref(&ep, raw, "cell_height")?,
        grow: opt_bool(&ep, raw, "grow")?.unwrap_or(false),
        places: match raw.get("places") {
            None => None,
            Some(value) => Some(parse_places(&ep, value)?),
        },
        target: opt_str(&ep, raw, "target")?,
        position: opt_numeric_ref(&ep, raw, "position")?,
        up: match raw.get("up") {
            None => None,
            Some(value) => Some(parse_scroll_part(&ep, value, "up")?),
        },
        down: match raw.get("down") {
            None => None,
            Some(value) => Some(parse_scroll_part(&ep, value, "down")?),
        },
        thumb: match raw.get("thumb") {
            None => None,
            Some(value) => Some(parse_scroll_part(&ep, value, "thumb")?),
        },
        travel: opt_i64(&ep, raw, "travel")?.map(|value| value as i32),
        step: opt_i64(&ep, raw, "step")?.map(|value| value as i32),
        repeat: opt_i64(&ep, raw, "repeat")?.map(|value| value as i32),
        offset: opt_str(&ep, raw, "offset")?,
        knob: match raw.get("knob") {
            None => None,
            Some(value) => Some(parse_slider_knob(&ep, value)?),
        },
        bar_background,
        bar_colors: match raw.get("colors") {
            None => Vec::new(),
            Some(value) => parse_bar_colors(&ep, value)?,
        },
        segments: opt_i64(&ep, raw, "segments")?.map(|value| value as i32),
        length: opt_i64(&ep, raw, "length")?.map(|value| value as i32),
        direction: opt_numeric_ref(&ep, raw, "direction")?,
        pose: opt_str(&ep, raw, "pose")?,
        special: match opt_str(&ep, raw, "special")? {
            None => None,
            Some(name) => {
                if !ALLOWED_SPECIALS.contains(&name.as_str()) {
                    return Err(ep.err(format!(
                        "unknown special `{name}` (allowed: {})",
                        ALLOWED_SPECIALS.join(", ")
                    )));
                }
                Some(name)
            }
        },
        settings: parse_settings(&ep, raw)?,
        cases: Vec::new(),
    };
    if kind == ElementKind::Special && element.special.is_none() {
        return Err(ep.err("a special element needs `special = \"name\"`"));
    }
    if let Some(value) = raw.get("case") {
        let array = value
            .as_array()
            .ok_or_else(|| ep.err("`case` must be an array of tables (`[[element.case]]`)"))?;
        for case_item in array {
            let case_table = case_item
                .as_table()
                .ok_or_else(|| ep.err("each element case must be a table"))?;
            let when = parse_opt_conditions(&ep, case_table, "when")?;
            let fields = parse_case_fields(&ep, case_table, kind)?;
            element.cases.push(ElementCase { when, fields });
        }
    }
    Ok(element)
}

fn parse_layout(p: &P<'_>, value: &Value) -> Result<ScreenLayout, GuiError> {
    let raw = value
        .as_table()
        .ok_or_else(|| p.err("layout must be a table (`[[layout]]`)"))?;
    let lp = P {
        file: p.file,
        context: "layout",
    };
    check_keys(&lp, raw, &["when", "rect", "draggable"])?;
    let when = parse_opt_conditions(&lp, raw, "when")?;
    if when.is_empty() {
        return Err(lp.err("a layout needs `when`"));
    }
    Ok(ScreenLayout {
        when,
        rect: req_rect(&lp, raw, "rect")?,
        draggable: opt_rect(&lp, raw, "draggable")?,
    })
}

fn parse_preview(p: &P<'_>, value: &Value) -> Result<Preview, GuiError> {
    let raw = value
        .as_table()
        .ok_or_else(|| p.err("preview must be a table (`[[preview]]`)"))?;
    let pp = P {
        file: p.file,
        context: "preview",
    };
    check_keys(
        &pp,
        raw,
        &[
            "name", "main", "hover", "pressed", "focused", "open", "values",
        ],
    )?;
    let name = req_str(&pp, raw, "name")?;
    let main = opt_bool(&pp, raw, "main")?.unwrap_or(false);
    let pp = P {
        file: p.file,
        context: &format!("preview `{name}`"),
    };
    let (hover, hovers) = match raw.get("hover") {
        None => (None, Vec::new()),
        Some(Value::String(text)) => (Some(text.clone()), vec![text.clone()]),
        Some(Value::Array(_)) => {
            let list = string_list(&pp, raw.get("hover").expect("checked"), "hover")?;
            (list.first().cloned(), list)
        }
        Some(_) => return Err(pp.err("`hover` must be text or a list of element ids")),
    };
    let pressed = opt_str(&pp, raw, "pressed")?;
    let focused = opt_str(&pp, raw, "focused")?;
    let open = opt_string_list(&pp, raw, "open")?;
    let mut values = BTreeMap::new();
    if let Some(value) = raw.get("values") {
        let value_table = table(&pp, value, "values")?;
        for (key, item) in value_table {
            values.insert(key.clone(), parse_value(&pp, item)?);
        }
    }
    Ok(Preview {
        name,
        main,
        hover,
        hovers,
        pressed,
        focused,
        open,
        values,
    })
}

/// Parses a project parts file (`gui/parts.toml`): reusable groups of elements.
pub fn parse_parts(file: &str, text: &str) -> Result<Vec<SavedPart>, GuiError> {
    let document = parse_table(file, text)?;
    let p = P {
        file,
        context: "parts",
    };
    check_keys(&p, &document, &["part"])?;
    let mut out = Vec::new();
    let Some(Value::Array(items)) = document.get("part") else {
        if document.get("part").is_some() {
            return Err(p.err("`part` must be an array of tables (`[[part]]`)"));
        }
        return Ok(out);
    };
    for item in items {
        let raw = item
            .as_table()
            .ok_or_else(|| p.err("part must be a table"))?;
        let key = raw
            .get("key")
            .and_then(Value::as_str)
            .ok_or_else(|| p.err("part is missing `key`"))?
            .to_owned();
        let pp = P {
            file,
            context: &format!("part `{key}`"),
        };
        check_keys(
            &pp,
            raw,
            &["key", "name", "group", "width", "height", "element"],
        )?;
        let width = req_i64(&pp, raw, "width")? as i32;
        let height = req_i64(&pp, raw, "height")? as i32;
        if width <= 0 || height <= 0 {
            return Err(pp.err("`width` and `height` must be positive"));
        }
        let mut elements = Vec::new();
        if let Some(value) = raw.get("element") {
            let array = value.as_array().ok_or_else(|| {
                pp.err("`element` must be an array of tables (`[[part.element]]`)")
            })?;
            for element in array {
                elements.push(parse_element(&pp, element)?);
            }
        }
        out.push(SavedPart {
            key,
            name: opt_str(&pp, raw, "name")?.unwrap_or_default(),
            group: opt_str(&pp, raw, "group")?.unwrap_or_else(|| "Project Parts".to_owned()),
            width,
            height,
            elements,
        });
    }
    Ok(out)
}

pub fn parse_screen(file: &str, text: &str) -> Result<Screen, GuiError> {
    let document = parse_table(file, text)?;
    let p = P {
        file,
        context: "screen",
    };
    check_keys(
        &p,
        &document,
        &[
            "key",
            "name",
            "kind",
            "rect",
            "draggable",
            "layer",
            "wheel",
            "behind",
            "closes",
            "pages",
            "when",
            "follow",
            "layout",
            "element",
            "preview",
        ],
    )?;
    let key = req_str(&p, &document, "key")?;
    let sp = P {
        file,
        context: &format!("screen `{key}`"),
    };
    let name = req_str(&sp, &document, "name")?;
    let kind_text = req_str(&sp, &document, "kind")?;
    let kind = ScreenKind::parse(&kind_text).ok_or_else(|| {
        sp.err(format!(
            "unknown screen kind `{kind_text}` (expected screen, panel, window, box, popup or overlay)"
        ))
    })?;
    let rect = req_rect(&sp, &document, "rect")?;
    let draggable = opt_rect(&sp, &document, "draggable")?;
    let layer = req_i64(&sp, &document, "layer")? as i32;
    let wheel = opt_bool(&sp, &document, "wheel")?.unwrap_or(true);
    let behind = opt_string_list(&sp, &document, "behind")?;
    let closes = opt_string_list(&sp, &document, "closes")?;
    let pages = opt_string_list(&sp, &document, "pages")?;
    let when = parse_opt_conditions(&sp, &document, "when")?;
    let follow = match document.get("follow") {
        None => None,
        Some(value) => Some(parse_follow(&sp, value)?),
    };
    let mut layouts = Vec::new();
    if let Some(value) = document.get("layout") {
        let array = value
            .as_array()
            .ok_or_else(|| sp.err("`layout` must be an array of tables (`[[layout]]`)"))?;
        for item in array {
            layouts.push(parse_layout(&sp, item)?);
        }
    }
    let mut elements = Vec::new();
    if let Some(value) = document.get("element") {
        let array = value
            .as_array()
            .ok_or_else(|| sp.err("`element` must be an array of tables (`[[element]]`)"))?;
        for item in array {
            elements.push(parse_element(&sp, item)?);
        }
    }
    let mut previews = Vec::new();
    if let Some(value) = document.get("preview") {
        let array = value
            .as_array()
            .ok_or_else(|| sp.err("`preview` must be an array of tables (`[[preview]]`)"))?;
        for item in array {
            previews.push(parse_preview(&sp, item)?);
        }
    }
    Ok(Screen {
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
    })
}

// ----- Values, actions, messages, texts, sounds -----

pub fn parse_values(file: &str, text: &str) -> Result<Vec<ValueDef>, GuiError> {
    let document = parse_table(file, text)?;
    let p = P {
        file,
        context: "values",
    };
    check_keys(&p, &document, &["value"])?;
    let mut out = Vec::new();
    let Some(value) = document.get("value") else {
        return Ok(out);
    };
    let array = value
        .as_array()
        .ok_or_else(|| p.err("`value` must be an array of tables (`[[value]]`)"))?;
    for item in array {
        let raw = item
            .as_table()
            .ok_or_else(|| p.err("value must be a table"))?;
        let key = raw
            .get("key")
            .and_then(Value::as_str)
            .ok_or_else(|| p.err("value is missing `key`"))?
            .to_owned();
        let vp = P {
            file,
            context: &format!("value `{key}`"),
        };
        check_keys(
            &vp,
            raw,
            &[
                "key",
                "name",
                "type",
                "description",
                "details",
                "sample",
                "fields",
                "choices",
            ],
        )?;
        let name = opt_str(&vp, raw, "name")?.unwrap_or_default();
        let type_text = req_str(&vp, raw, "type")?;
        let kind = ValueType::parse(&type_text)
            .ok_or_else(|| vp.err(format!("unknown value type `{type_text}`")))?;
        let description = opt_str(&vp, raw, "description")?.unwrap_or_default();
        let details = opt_str(&vp, raw, "details")?.unwrap_or_default();
        let sample = match raw.get("sample") {
            None => None,
            Some(value) => Some(parse_value(&vp, value)?),
        };
        let mut fields = Vec::new();
        if let Some(value) = raw.get("fields") {
            let array = value
                .as_array()
                .ok_or_else(|| vp.err("`fields` must be a list of field tables"))?;
            for field in array {
                let field_table = field
                    .as_table()
                    .ok_or_else(|| vp.err("each field must be a table"))?;
                let field_key = field_table
                    .get("key")
                    .and_then(Value::as_str)
                    .ok_or_else(|| vp.err("field is missing `key`"))?
                    .to_owned();
                let fp = P {
                    file,
                    context: &format!("value `{key}` field `{field_key}`"),
                };
                check_keys(&fp, field_table, &["key", "name", "type", "description"])?;
                let field_name = opt_str(&fp, field_table, "name")?.unwrap_or_default();
                let field_type_text = req_str(&fp, field_table, "type")?;
                let field_type = ValueType::parse(&field_type_text)
                    .ok_or_else(|| fp.err(format!("unknown field type `{field_type_text}`")))?;
                fields.push(ValueField {
                    key: field_key,
                    name: field_name,
                    kind: field_type,
                    description: opt_str(&fp, field_table, "description")?.unwrap_or_default(),
                });
            }
        }
        let choices = opt_string_list(&vp, raw, "choices")?;
        out.push(ValueDef {
            key,
            name,
            kind,
            description,
            details,
            sample,
            fields,
            choices,
        });
    }
    Ok(out)
}

pub fn parse_actions(file: &str, text: &str) -> Result<Vec<ActionDef>, GuiError> {
    let document = parse_table(file, text)?;
    let p = P {
        file,
        context: "actions",
    };
    check_keys(&p, &document, &["action"])?;
    let mut out = Vec::new();
    let Some(value) = document.get("action") else {
        return Ok(out);
    };
    let array = value
        .as_array()
        .ok_or_else(|| p.err("`action` must be an array of tables (`[[action]]`)"))?;
    for item in array {
        let raw = item
            .as_table()
            .ok_or_else(|| p.err("action must be a table"))?;
        let key = raw
            .get("key")
            .and_then(Value::as_str)
            .ok_or_else(|| p.err("action is missing `key`"))?
            .to_owned();
        let ap = P {
            file,
            context: &format!("action `{key}`"),
        };
        check_keys(
            &ap,
            raw,
            &[
                "key",
                "name",
                "description",
                "details",
                "opens",
                "closes",
                "messages",
            ],
        )?;
        out.push(ActionDef {
            key,
            name: opt_str(&ap, raw, "name")?.unwrap_or_default(),
            description: opt_str(&ap, raw, "description")?.unwrap_or_default(),
            details: opt_str(&ap, raw, "details")?.unwrap_or_default(),
            opens: opt_string_list(&ap, raw, "opens")?,
            closes: opt_string_list(&ap, raw, "closes")?,
            messages: opt_string_list(&ap, raw, "messages")?,
        });
    }
    Ok(out)
}

/// Parses one `effects.<area>.toml` file into `(action, effect)` entries.
pub fn parse_effects(file: &str, text: &str) -> Result<Vec<(String, Effect)>, GuiError> {
    let document = parse_table(file, text)?;
    let p = P {
        file,
        context: "effects",
    };
    check_keys(&p, &document, &["effect"])?;
    let mut out = Vec::new();
    let Some(value) = document.get("effect") else {
        return Ok(out);
    };
    let array = value
        .as_array()
        .ok_or_else(|| p.err("`effect` must be an array of tables (`[[effect]]`)"))?;
    for (index, item) in array.iter().enumerate() {
        let raw = item
            .as_table()
            .ok_or_else(|| p.err(format!("effect {} must be a table", index + 1)))?;
        let action = raw
            .get("action")
            .and_then(Value::as_str)
            .ok_or_else(|| p.err(format!("effect {} is missing `action`", index + 1)))?
            .to_owned();
        let ep = P {
            file,
            context: &format!("effect `{action}`"),
        };
        check_keys(
            &ep,
            raw,
            &[
                "action",
                "effect",
                "when",
                "screen",
                "page",
                "value",
                "literal",
                "value_from",
                "multiply",
                "add",
                "base",
                "base_multiply",
                "max_from",
                "by",
                "min",
                "max",
                "wrap",
                "element",
                "message",
                "sound",
                "list",
                "operation",
                "column",
                "row",
                "max_length",
                "text",
            ],
        )?;
        let when = parse_opt_conditions(&ep, raw, "when")?;
        let effect_name = req_str(&ep, raw, "effect")?;
        let kind = match effect_name.as_str() {
            "open" => EffectKind::Open {
                screen: req_str(&ep, raw, "screen")?,
                page: opt_str(&ep, raw, "page")?,
            },
            "close" => EffectKind::Close {
                screen: opt_str(&ep, raw, "screen")?,
            },
            "page" => EffectKind::Page {
                screen: req_str(&ep, raw, "screen")?,
                page: req_str(&ep, raw, "page")?,
            },
            "set" => {
                let literal = match raw.get("literal") {
                    Some(value) => Some(parse_value(&ep, value)?),
                    None => None,
                };
                let value_from = opt_str(&ep, raw, "value_from")?;
                if literal.is_none() && value_from.is_none() {
                    return Err(ep.err("`set` needs `literal` or `value_from`"));
                }
                EffectKind::Set {
                    value: req_str(&ep, raw, "value")?,
                    literal,
                    value_from,
                    multiply: opt_i64(&ep, raw, "multiply")?.unwrap_or(1),
                    add: opt_i64(&ep, raw, "add")?.unwrap_or(0),
                    base: opt_str(&ep, raw, "base")?,
                    base_multiply: opt_i64(&ep, raw, "base_multiply")?.unwrap_or(0),
                    max_from: opt_str(&ep, raw, "max_from")?,
                }
            }
            "toggle" => EffectKind::Toggle {
                value: req_str(&ep, raw, "value")?,
            },
            "step" => EffectKind::Step {
                value: req_str(&ep, raw, "value")?,
                by: opt_i64(&ep, raw, "by")?.unwrap_or(1),
                min: opt_i64(&ep, raw, "min")?,
                max: opt_i64(&ep, raw, "max")?,
                wrap: opt_bool(&ep, raw, "wrap")?.unwrap_or(false),
            },
            "focus" => EffectKind::Focus {
                element: opt_str(&ep, raw, "element")?,
            },
            "message" => EffectKind::Message {
                message: req_str(&ep, raw, "message")?,
            },
            "sound" => EffectKind::Sound {
                sound: req_str(&ep, raw, "sound")?,
            },
            "select" => EffectKind::Select {
                list: req_str(&ep, raw, "list")?,
            },
            "keypad" => EffectKind::Keypad {
                operation: req_str(&ep, raw, "operation")?,
                value: req_str(&ep, raw, "value")?,
                column: opt_str(&ep, raw, "column")?,
                row: opt_str(&ep, raw, "row")?,
                max_length: opt_i64(&ep, raw, "max_length")?.map(|value| value as i32),
            },
            "type" => EffectKind::Type {
                element: req_str(&ep, raw, "element")?,
                text: req_str(&ep, raw, "text")?,
            },
            other => {
                return Err(ep.err(format!(
                    "unknown effect `{other}` (expected open, close, page, set, toggle, step, focus, message, sound, select, keypad or type)"
                )));
            }
        };
        out.push((action, Effect { when, kind }));
    }
    Ok(out)
}

pub fn parse_messages(file: &str, text: &str) -> Result<MessagesFile, GuiError> {
    let document = parse_table(file, text)?;
    let p = P {
        file,
        context: "messages",
    };
    check_keys(&p, &document, &["categories", "message"])?;
    let mut data = MessagesFile::default();
    if let Some(value) = document.get("categories") {
        let categories = table(&p, value, "categories")?;
        for (key, item) in categories {
            let cat_table = table(&p, item, key)?;
            let cp = P {
                file,
                context: &format!("message category `{key}`"),
            };
            check_keys(&cp, cat_table, &["label"])?;
            data.categories.insert(
                key.clone(),
                MessageCategory {
                    label: req_str(&cp, cat_table, "label")?,
                },
            );
        }
    }
    if let Some(value) = document.get("message") {
        let array = value
            .as_array()
            .ok_or_else(|| p.err("`message` must be an array of tables (`[[message]]`)"))?;
        for item in array {
            let raw = item
                .as_table()
                .ok_or_else(|| p.err("message must be a table"))?;
            let key = raw
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(|| p.err("message is missing `key`"))?
                .to_owned();
            let mp = P {
                file,
                context: &format!("message `{key}`"),
            };
            check_keys(
                &mp,
                raw,
                &[
                    "key", "name", "trigger", "on", "when", "category", "text", "hold", "fixed",
                ],
            )?;
            let trigger_text = req_str(&mp, raw, "trigger")?;
            let trigger = MessageTrigger::parse(&trigger_text)
                .ok_or_else(|| mp.err(format!("unknown message trigger `{trigger_text}`")))?;
            let when = parse_opt_conditions(&mp, raw, "when")?;
            data.messages.insert(
                key.clone(),
                MessageDef {
                    key,
                    name: opt_str(&mp, raw, "name")?.unwrap_or_default(),
                    trigger,
                    on: opt_str(&mp, raw, "on")?,
                    when,
                    category: opt_str(&mp, raw, "category")?,
                    text: opt_str(&mp, raw, "text")?.unwrap_or_default(),
                    hold: opt_bool(&mp, raw, "hold")?.unwrap_or(false),
                    fixed: opt_bool(&mp, raw, "fixed")?.unwrap_or(false),
                },
            );
        }
    }
    Ok(data)
}

pub fn parse_texts(file: &str, text: &str) -> Result<Vec<TextDef>, GuiError> {
    let document = parse_table(file, text)?;
    let p = P {
        file,
        context: "texts",
    };
    check_keys(&p, &document, &["text"])?;
    let mut out = Vec::new();
    let Some(value) = document.get("text") else {
        return Ok(out);
    };
    let array = value
        .as_array()
        .ok_or_else(|| p.err("`text` must be an array of tables (`[[text]]`)"))?;
    for item in array {
        let raw = item
            .as_table()
            .ok_or_else(|| p.err("text must be a table"))?;
        let key = raw
            .get("key")
            .and_then(Value::as_str)
            .ok_or_else(|| p.err("text is missing `key`"))?
            .to_owned();
        let tp = P {
            file,
            context: &format!("text `{key}`"),
        };
        check_keys(&tp, raw, &["key", "table", "line"])?;
        let table_no = req_i64(&tp, raw, "table")?;
        let line_no = req_i64(&tp, raw, "line")?;
        if table_no < 0 || line_no < 0 {
            return Err(tp.err("`table` and `line` must not be negative"));
        }
        out.push(TextDef {
            key,
            table: table_no as u32,
            line: line_no as u32,
        });
    }
    Ok(out)
}

pub fn parse_sounds(file: &str, text: &str) -> Result<Vec<SoundDef>, GuiError> {
    let document = parse_table(file, text)?;
    let p = P {
        file,
        context: "sounds",
    };
    check_keys(&p, &document, &["sound"])?;
    let mut out = Vec::new();
    let Some(value) = document.get("sound") else {
        return Ok(out);
    };
    let array = value
        .as_array()
        .ok_or_else(|| p.err("`sound` must be an array of tables (`[[sound]]`)"))?;
    for item in array {
        let raw = item
            .as_table()
            .ok_or_else(|| p.err("sound must be a table"))?;
        let key = raw
            .get("key")
            .and_then(Value::as_str)
            .ok_or_else(|| p.err("sound is missing `key`"))?
            .to_owned();
        let sp = P {
            file,
            context: &format!("sound `{key}`"),
        };
        check_keys(&sp, raw, &["key", "name", "number"])?;
        let number = req_i64(&sp, raw, "number")?;
        if number < 0 {
            return Err(sp.err("`number` must not be negative"));
        }
        out.push(SoundDef {
            key,
            name: opt_str(&sp, raw, "name")?.unwrap_or_default(),
            number: number as u32,
        });
    }
    Ok(out)
}

/// Parses `removed.toml` (a list of GUI-relative paths that the preset lacks).
pub fn parse_removed(file: &str, text: &str) -> Result<RemovedKeys, GuiError> {
    let document = parse_table(file, text)?;
    let p = P {
        file,
        context: "removed",
    };
    check_keys(
        &p,
        &document,
        &["screens", "sprites", "values", "actions", "messages"],
    )?;
    let list = |key: &str| -> Result<Vec<String>, GuiError> {
        match document.get(key) {
            None => Ok(Vec::new()),
            Some(value) => {
                let array = value
                    .as_array()
                    .ok_or_else(|| p.err(format!("`{key}` must be a list of keys")))?;
                array
                    .iter()
                    .map(|item| {
                        item.as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| p.err(format!("`{key}` entries must be text")))
                    })
                    .collect()
            }
        }
    };
    Ok(RemovedKeys {
        screens: list("screens")?,
        sprites: list("sprites")?,
        values: list("values")?,
        actions: list("actions")?,
        messages: list("messages")?,
    })
}
