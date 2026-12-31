//! The Formulas document (M4.5 F6): formula list and editor with live sample
//! evaluation.

use std::collections::BTreeMap;

use bevel::{
    Align, Button, Canvas, ColorRole, Column, CompletionContext, CompletionItem, CompletionKind,
    CompletionStyle, Decoration, DecorationStyle, Grid, GridColumn, GroupBox, Handle, Label,
    ListBox, ListItem, ListView, ListViewStyle, Memo, ScrollBars, ScrollBox, TextColor, Ui,
};
use eostudio_core::formula::{BorlandRng, Expr, Value as FormulaValue, Vars};
use eostudio_core::formulas::{self, FormulaField};
use eostudio_core::project::Project;

use crate::app::App;
use crate::app_colors::AppColors;
use crate::documents::DocKey;
use crate::msg::{FormulaMsg, Msg};
use crate::shell::status;

const CONTENT_X: i32 = 6;
const LIST_W: i32 = 190;
const GAP: i32 = 8;
const BODY_TOP: i32 = 8;
const GROUP_INSET: i32 = 16;

/// Widgets and sample-input state for one open Formulas document.
#[derive(Debug)]
pub struct FormulaDoc {
    #[allow(dead_code)]
    pub scroll: Handle<ScrollBox>,
    #[allow(dead_code)]
    pub list: Handle<ListBox<Msg>>,
    pub items: Vec<(FormulaField, String)>,
    pub selected: usize,
    pub list_group: Handle<GroupBox>,
    /// The expression group (kept under the old name for tests and callers).
    pub formula_group: Handle<GroupBox>,
    pub sample_group: Handle<GroupBox>,
    /// Multi-line expression editor; long expressions scroll horizontally rather
    /// than breaking inside a token.
    pub expression_edit: Handle<Memo<Msg>>,
    pub error_label: Handle<Label>,
    pub doc_label: Handle<Label>,
    pub variables_grid: Handle<Grid<Msg>>,
    pub variable_names: Vec<String>,
    pub sample_inputs: BTreeMap<String, String>,
    pub result_label: Handle<Label>,
    pub reset_button: Handle<Button<Msg>>,
    pub reset_samples_button: Handle<Button<Msg>>,
    /// Clickable list of formula variables and functions with their meanings.
    pub catalog_group: Handle<GroupBox>,
    pub catalog_list: Handle<ListView<Msg>>,
    /// Ordered clickable helper rows for the selected formula: `(name, function, meaning)`.
    pub catalog_symbols: Vec<(String, bool, String)>,
    /// Level comparison of the default and edited formula.
    pub levels_group: Handle<GroupBox>,
    pub levels_grid: Handle<Grid<Msg>>,
    pub width: i32,
    pub height: i32,
}

/// One clickable entry in the formula helper list: `(usage, name, meaning, function)`.
/// Variables received by the selected formula come first.
fn formula_symbols(field: Option<&FormulaField>) -> Vec<(String, String, String, bool)> {
    let mut out = Vec::new();
    let received = field.and_then(formulas::received_variables);
    if let Some(received) = received {
        for name in received {
            if let Some((_, description)) =
                formulas::VARIABLES.iter().find(|(known, _)| known == name)
            {
                out.push((
                    (*name).to_owned(),
                    (*name).to_owned(),
                    (*description).to_owned(),
                    false,
                ));
            }
        }
    }
    for (name, description) in formulas::VARIABLES {
        if received.is_some_and(|received| received.contains(name)) {
            continue;
        }
        out.push((
            (*name).to_owned(),
            (*name).to_owned(),
            (*description).to_owned(),
            false,
        ));
    }
    for function in eostudio_core::formula::FUNCTIONS {
        out.push((
            function.usage.to_owned(),
            function.name.to_owned(),
            function.description.to_owned(),
            true,
        ));
    }
    out
}

fn catalog_items(symbols: &[(String, String, String, bool)]) -> Vec<ListItem> {
    symbols
        .iter()
        .map(|(usage, _name, meaning, _function)| {
            ListItem::new(usage.clone())
                .subitem(meaning.clone())
                .hint(meaning.clone())
        })
        .collect()
}

fn completion_source()
-> impl Fn(&CompletionContext<'_>) -> Vec<CompletionItem> + Send + Sync + 'static {
    move |context| {
        let prefix = context.prefix.to_lowercase();
        if !prefix.is_empty() && prefix.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
            return Vec::new();
        }
        let matches = |text: &str| {
            prefix.is_empty()
                || text
                    .split(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
                    .filter(|word| !word.is_empty())
                    .any(|word| word.to_lowercase().starts_with(&prefix))
        };
        let mut items = Vec::new();
        for (name, description) in formulas::VARIABLES {
            if matches(name) {
                items.push(
                    CompletionItem::new(*name, CompletionKind::Field)
                        .detail(*description)
                        .match_text(*name),
                );
            }
        }
        for function in eostudio_core::formula::FUNCTIONS {
            if matches(function.name) {
                items.push(
                    CompletionItem::new(function.name, CompletionKind::Method)
                        .detail(function.description)
                        .match_text(format!("{} {}", function.name, function.usage)),
                );
            }
        }
        items
    }
}

/// Builds the Formulas document body into `scroll`.
pub fn build_formula_document(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
    doc: DocKey,
    project: &Project,
) -> FormulaDoc {
    let items = project.formulas.items();
    let selected = items
        .iter()
        .position(|(field, _)| *field == FormulaField::Named("damage".to_owned()))
        .unwrap_or(0);

    let probe_doc = doc.clone();
    ui.add(
        scroll,
        Canvas::new()
            .align(Align::Client)
            .bounds(0, 0, 1, 1)
            .on_resize(move |size| {
                Msg::Formula(FormulaMsg::Resize {
                    doc: probe_doc.clone(),
                    width: size.width,
                    height: size.height,
                })
            }),
    );

    let list_group = ui.add(
        scroll,
        GroupBox::new("Formulas").bounds(CONTENT_X, BODY_TOP, LIST_W, 400),
    );
    let captions: Vec<String> = items
        .iter()
        .map(|(field, _)| crate::display::formula_label(field))
        .collect();
    let list = ui.add(
        list_group,
        ListBox::new()
            .with_accessible_name("Formulas")
            .items(captions)
            .with_selected(selected)
            .bounds(6, GROUP_INSET, LIST_W - 12, 360)
            .on_change({
                let doc = doc.clone();
                move |row| {
                    Msg::Formula(FormulaMsg::Select {
                        doc: doc.clone(),
                        row: row.unwrap_or(0),
                    })
                }
            }),
    );

    // Expression group: the expression, its reset-to-default action, any
    // plain-language error and the formula's description.
    let formula_group = ui.add(
        scroll,
        GroupBox::new("Expression").bounds(0, BODY_TOP, 340, 400),
    );
    let expression_edit = ui.add(
        formula_group,
        Memo::new("")
            .with_accessible_name("Expression")
            .word_wrap(true)
            .with_scroll_bars(ScrollBars::Vertical)
            .completion_style(CompletionStyle::IntelliSense)
            .completion_source(completion_source())
            .auto_completion(true)
            .bounds(8, GROUP_INSET, 320, 140)
            .on_change({
                let doc = doc.clone();
                move |text| {
                    Msg::Formula(FormulaMsg::ExpressionChanged {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let reset_button = ui.add(
        formula_group,
        Button::new("Reset Formula to Default")
            .bounds(8, 340, 170, 23)
            .on_click(Msg::Formula(FormulaMsg::ResetDefault { doc: doc.clone() })),
    );
    let error_label = ui.add(
        formula_group,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .word_wrap(true)
            .text_color(ColorRole::ErrorText)
            .bounds(8, 296, 320, 32)
            .visible(false),
    );
    let doc_label = ui.add(
        formula_group,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(8, 220, 320, 68),
    );

    // Sample values group: variables, their live result directly underneath,
    // and a separate reset for the sample inputs.
    let sample_group = ui.add(
        scroll,
        GroupBox::new("Sample Values").bounds(0, BODY_TOP, 220, 400),
    );
    let variables_grid = ui.add(
        sample_group,
        Grid::new()
            .with_accessible_name("Sample values")
            .column(GridColumn::new("Variable").with_width(100).read_only())
            .column(GridColumn::new("Value").with_width(110))
            .row_select(false)
            .indicator(false)
            .with_row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .bounds(8, GROUP_INSET, 204, 330)
            .on_edit({
                let doc = doc.clone();
                move |row, _col, text| {
                    Msg::Formula(FormulaMsg::VariableEdited {
                        doc: doc.clone(),
                        row,
                        text,
                    })
                }
            }),
    );
    let result_label = ui.add(
        sample_group,
        Label::new("Result:")
            .auto_size(false)
            .show_accel_char(false)
            .bold(true)
            .bounds(8, 360, 204, 18),
    );
    let reset_samples_button = ui.add(
        sample_group,
        Button::new("Reset Sample Values")
            .bounds(8, 388, 150, 23)
            .on_click(Msg::Formula(FormulaMsg::ResetSampleValues {
                doc: doc.clone(),
            })),
    );

    let catalog_group = ui.add(
        scroll,
        GroupBox::new("Variables and Functions").bounds(0, 0, 280, 160),
    );
    let initial_field = items.get(selected).map(|(field, _)| field);
    let initial_symbols = formula_symbols(initial_field);
    let initial_catalog = catalog_items(&initial_symbols);
    let catalog_list = ui.add(
        catalog_group,
        ListView::new()
            .with_accessible_name("Variables and Functions")
            .with_style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .show_header(true)
            .with_hint("Click a name to insert it at the caret")
            .column(Column::new("Name").with_width(110))
            .column(Column::new("Meaning"))
            .items(initial_catalog)
            .bounds(8, GROUP_INSET, 264, 134)
            .on_change({
                let doc = doc.clone();
                move |row| {
                    Msg::Formula(FormulaMsg::CatalogSelected {
                        doc: doc.clone(),
                        row: row.unwrap_or(0),
                    })
                }
            })
            .on_click({
                let doc = doc.clone();
                move |row| {
                    Msg::Formula(FormulaMsg::InsertCatalog {
                        doc: doc.clone(),
                        row,
                    })
                }
            })
            .on_activate({
                let doc = doc.clone();
                move |row| {
                    Msg::Formula(FormulaMsg::InsertCatalog {
                        doc: doc.clone(),
                        row,
                    })
                }
            }),
    );
    let levels_group = ui.add(
        scroll,
        GroupBox::new("Results by Level").bounds(0, 0, 320, 160),
    );
    let levels_grid = ui.add(
        levels_group,
        Grid::new()
            .with_accessible_name("Results by level")
            .row_select(false)
            .indicator(false)
            .with_row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .column(GridColumn::new("Level").with_width(56).read_only())
            .column(GridColumn::new("Default").with_width(76).read_only())
            .column(GridColumn::new("Edited").with_width(76).read_only())
            .column(GridColumn::new("Difference").with_width(76).read_only())
            .bounds(8, GROUP_INSET, 304, 134),
    );

    let mut document = FormulaDoc {
        scroll,
        list,
        items,
        selected,
        list_group,
        formula_group,
        sample_group,
        expression_edit,
        error_label,
        doc_label,
        variables_grid,
        variable_names: Vec::new(),
        sample_inputs: BTreeMap::new(),
        result_label,
        reset_button,
        reset_samples_button,
        catalog_group,
        catalog_list,
        catalog_symbols: initial_symbols
            .iter()
            .map(|(_, name, meaning, function)| (name.clone(), *function, meaning.clone()))
            .collect(),
        levels_group,
        levels_grid,
        width: 780,
        height: 540,
    };
    layout_formula_doc(ui, &document, document.width, document.height);
    refresh_formula_doc(ui, &mut document, project);
    document
}

/// Reflows the Formulas document to the pane's width and height: three matched
/// groups ("Formulas", "Expression", "Sample Values") share the height and fill
/// the pane horizontally.
pub fn layout_formula_doc(ui: &mut Ui<Msg>, doc: &FormulaDoc, width: i32, height: i32) {
    let width = width.max(420);
    let height = height.max(280);
    let list_w = LIST_W;
    let body_top = BODY_TOP;
    let body_h = (height - body_top - 12).max(220);
    let gap = GAP;
    let bottom_h = (body_h / 3).clamp(96, 182);
    let top_h = (body_h - bottom_h - gap).max(190);
    ui[doc.list_group].set_bounds(CONTENT_X, body_top, list_w, top_h);
    ui[doc.list].set_bounds(
        6,
        GROUP_INSET,
        (list_w - 12).max(40),
        (top_h - GROUP_INSET - 6).max(40),
    );

    let right_x = CONTENT_X + list_w + gap;
    let right_w = (width - right_x - CONTENT_X).max(260);
    let samples_w = ((right_w - gap) * 38 / 100)
        .clamp(220, 440)
        .min((right_w - 150).max(140));
    let expr_w = (right_w - gap - samples_w).max(140);
    let samples_x = right_x + expr_w + gap;
    ui[doc.formula_group].set_bounds(right_x, body_top, expr_w, top_h);
    ui[doc.sample_group].set_bounds(samples_x, body_top, samples_w, top_h);

    // Expression group: memo on top; reset action directly below it; error
    // line and description at the bottom.
    let expr_inner = (expr_w - GROUP_INSET).max(100);
    let reset_h = 23;
    let reset_y = (top_h - 8 - reset_h).max(GROUP_INSET);
    ui[doc.reset_button].set_bounds(8, reset_y, 170.min(expr_inner), reset_h);
    let error_h = 32;
    let error_y = (reset_y - 6 - error_h).max(GROUP_INSET);
    let doc_y_floor = GROUP_INSET;
    let doc_h = 60.min((error_y - 6 - doc_y_floor).max(16));
    let doc_y = (error_y - 6 - doc_h).max(doc_y_floor);
    let expr_y = GROUP_INSET;
    let expr_h = (doc_y - 6 - expr_y).max(48);
    ui[doc.expression_edit].set_bounds(8, expr_y, expr_inner, expr_h);
    ui[doc.error_label].set_bounds(8, error_y, expr_inner, error_h);
    ui[doc.doc_label].set_bounds(8, doc_y, expr_inner, doc_h);

    // Sample Values group: the grid stretches; result and reset sit directly
    // under it so inputs and output read together.
    let sample_inner = (samples_w - GROUP_INSET).max(100);
    let sample_btn_h = 23;
    let sample_btn_y = (top_h - 8 - sample_btn_h).max(GROUP_INSET);
    let result_h = 18;
    let result_y = (sample_btn_y - 6 - result_h).max(GROUP_INSET);
    let grid_y = GROUP_INSET;
    let grid_h = (result_y - 8 - grid_y).max(48);
    ui[doc.variables_grid].set_bounds(8, grid_y, sample_inner, grid_h);
    ui[doc.result_label].set_bounds(8, result_y, sample_inner, result_h);
    ui[doc.reset_samples_button].set_bounds(8, sample_btn_y, 150.min(sample_inner), sample_btn_h);
    let grid_inner = (sample_inner - 22).max(100);
    let name_w = (grid_inner * 45 / 100).clamp(70, (grid_inner - 50).max(70));
    let value_w = (grid_inner - name_w).max(40);
    ui[doc.variables_grid].set_column_width(0, name_w);
    ui[doc.variables_grid].set_column_width(1, value_w);

    // Below: clickable variable/function list beside the level comparison table.
    let bottom_y = body_top + top_h + gap;
    let bottom_w = width - CONTENT_X * 2 - gap;
    let left_w = (bottom_w * 54 / 100)
        .clamp(380, 640)
        .min((bottom_w - 300).max(200));
    let right_w = (bottom_w - left_w).max(180);
    ui[doc.catalog_group].set_bounds(CONTENT_X, bottom_y, left_w, bottom_h);
    ui[doc.levels_group].set_bounds(CONTENT_X + left_w + gap, bottom_y, right_w, bottom_h);
    let catalog_inner_w = (left_w - 16).max(100);
    let catalog_inner_h = (bottom_h - GROUP_INSET - 6).max(44);
    ui[doc.catalog_list].set_bounds(8, GROUP_INSET, catalog_inner_w, catalog_inner_h);
    let metrics = ui.theme_metrics();
    let catalog_border = metrics.field_border.max(0) * 2;
    let catalog_usable = (catalog_inner_w - catalog_border - metrics.scrollbar_size.max(0)).max(80);
    let name_w = 112.min(catalog_usable / 2);
    ui[doc.catalog_list].set_column_width(0, name_w);
    ui[doc.catalog_list].set_column_width(1, (catalog_usable - name_w).max(40));
    let levels_inner_w = (right_w - 16).max(100);
    let levels_inner_h = (bottom_h - GROUP_INSET - 6).max(44);
    ui[doc.levels_grid].set_bounds(8, GROUP_INSET, levels_inner_w, levels_inner_h);
    let levels_border = metrics.field_border.max(0) * 2;
    let levels_usable = (levels_inner_w - levels_border).max(80);
    let col_w = (levels_usable / 4).max(40);
    let mut remaining = levels_usable;
    for col in 0..4 {
        let width = if col == 3 {
            remaining
        } else {
            col_w.min(remaining)
        };
        ui[doc.levels_grid].set_column_width(col, width);
        remaining -= width;
    }
}

fn default_sample_text(name: &str) -> String {
    match formulas::sample_value(name) {
        Some(value) => value.to_string(),
        None => "0".to_owned(),
    }
}

fn parse_sample_value(text: &str) -> Result<FormulaValue, String> {
    let trimmed = text.trim();
    if trimmed.eq_ignore_ascii_case("true") {
        return Ok(FormulaValue::Bool(true));
    }
    if trimmed.eq_ignore_ascii_case("false") {
        return Ok(FormulaValue::Bool(false));
    }
    trimmed
        .parse::<f64>()
        .map(FormulaValue::Number)
        .map_err(|_| "must be a number, true or false".to_owned())
}

fn sentence(text: &str) -> String {
    let trimmed = text.trim().trim_end_matches('.');
    let mut chars = trimmed.chars();
    let mut out = String::new();
    if let Some(first) = chars.next() {
        out.extend(first.to_uppercase());
        out.push_str(chars.as_str());
    }
    out.push('.');
    out
}

fn level_rows(max_level: i32) -> Vec<i32> {
    let max_level = max_level.max(1);
    let mut rows = vec![1, 10, 50, 100, max_level];
    rows.retain(|level| *level > 0 && *level <= max_level);
    rows.sort_unstable();
    rows.dedup();
    rows
}

fn sample_vars(parsed: &Expr, doc: &FormulaDoc, level: i32) -> Option<Vars> {
    let mut vars = Vars::new();
    for name in parsed.variables() {
        if name == "level" {
            vars.insert(name, FormulaValue::Number(f64::from(level)));
            continue;
        }
        let text = doc
            .sample_inputs
            .get(&name)
            .cloned()
            .unwrap_or_else(|| default_sample_text(&name));
        vars.insert(name, parse_sample_value(&text).ok()?);
    }
    Some(vars)
}

fn evaluate_at(parsed: &Expr, doc: &FormulaDoc, level: i32) -> Option<FormulaValue> {
    let vars = sample_vars(parsed, doc, level)?;
    let mut rng = BorlandRng::seeded(1);
    parsed.eval(&vars, &mut rng).ok()
}

fn byte_line_col(text: &str, byte: usize) -> (usize, usize) {
    let byte = byte.min(text.len());
    let prefix = &text[..byte];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count();
    let line_start = prefix.rfind('\n').map_or(0, |index| index + 1);
    let col = text[line_start..byte].chars().count();
    (line, col)
}

fn formula_decorations(
    source: &str,
    diagnostics: &[formulas::FormulaDiagnostic],
    colors: &AppColors,
) -> Vec<Decoration> {
    let error = colors.error;
    let mut decorations = Vec::new();
    for diagnostic in diagnostics {
        let (line, start) = byte_line_col(source, diagnostic.pos);
        let end_byte = (diagnostic.pos + diagnostic.len.max(1)).min(source.len());
        let (end_line, mut end) = byte_line_col(source, end_byte);
        let line_start = source[..diagnostic.pos.min(source.len())]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        let line_len = source[line_start..]
            .split('\n')
            .next()
            .map_or(0, |line| line.chars().count());
        let mut start = start;
        if end_line != line {
            end = line_len;
        }
        if line_len == 0 {
            continue;
        }
        if start >= line_len {
            start = line_len.saturating_sub(1);
        }
        end = end.max(start + 1).min(line_len);
        if end > start {
            decorations.push(
                Decoration::new((line, start, end), DecorationStyle::Squiggle(error))
                    .hint(diagnostic.message.clone()),
            );
        }
    }
    decorations
}

fn refresh_levels_table(
    ui: &mut Ui<Msg>,
    doc: &mut FormulaDoc,
    field: &FormulaField,
    edited: &str,
    edited_calculable: bool,
    max_level: i32,
) {
    let default_expr = formulas::Formulas::default_expr(field).unwrap_or_default();
    let default_parsed = Expr::parse(&default_expr).ok();
    let edited_parsed = Expr::parse(edited).ok();
    let levels = level_rows(max_level);
    let mut cells = Vec::with_capacity(levels.len());
    let mut differences = Vec::with_capacity(levels.len());
    for level in levels {
        let default_value = default_parsed
            .as_ref()
            .and_then(|parsed| evaluate_at(parsed, doc, level));
        let edited_value = if edited_calculable {
            edited_parsed
                .as_ref()
                .and_then(|parsed| evaluate_at(parsed, doc, level))
        } else {
            None
        };
        let default_text = default_value
            .map(|value| value.to_string())
            .unwrap_or_else(|| "\u{2014}".to_owned());
        let edited_text = edited_value
            .map(|value| value.to_string())
            .unwrap_or_else(|| "\u{2014}".to_owned());
        let (difference, differs) = match (default_value, edited_value) {
            (Some(left), Some(right)) if left == right => (String::new(), false),
            (Some(FormulaValue::Number(left)), Some(FormulaValue::Number(right))) => {
                let delta = right - left;
                let text = if delta.fract() == 0.0 && delta.abs() < 1.0e15 {
                    format!("{:+}", delta as i64)
                } else {
                    format!("{delta:+}")
                };
                (text, true)
            }
            (Some(_), Some(_)) => ("Changed".to_owned(), true),
            _ => ("\u{2014}".to_owned(), false),
        };
        cells.push(vec![
            level.to_string(),
            default_text,
            edited_text,
            difference,
        ]);
        differences.push(differs);
    }
    ui[doc.levels_grid].set_cells(cells);
    let rows = ui[doc.levels_grid].rows();
    for row in 0..rows {
        for col in 0..4 {
            let color = if differences.get(row).copied().unwrap_or(false) && (col == 2 || col == 3)
            {
                Some(TextColor::Role(ColorRole::Link))
            } else {
                None
            };
            ui[doc.levels_grid].set_cell_color(row, col, color);
        }
    }
}

/// Refreshes the formula preview and labels from the model.
pub fn refresh_formula_doc(ui: &mut Ui<Msg>, doc: &mut FormulaDoc, project: &Project) {
    if doc.items.is_empty() {
        doc.items = project.formulas.items();
    }
    if let Some((field, _)) = doc.items.get(doc.selected).cloned() {
        let symbols = formula_symbols(Some(&field));
        let updated: Vec<(String, bool, String)> = symbols
            .iter()
            .map(|(_, name, meaning, function)| (name.clone(), *function, meaning.clone()))
            .collect();
        if doc.catalog_symbols != updated {
            doc.catalog_symbols = updated;
            let items = catalog_items(&symbols);
            ui[doc.catalog_list].set_items(items);
        }
        let name = crate::display::formula_label(&field);
        ui[doc.reset_button].set_hint(format!("Restore the default expression for {name}"));
        let expr = project.formulas.get(&field).unwrap_or("").to_owned();
        if ui[doc.expression_edit].text() != expr {
            ui[doc.expression_edit].set_text(expr.clone());
            ui[doc.expression_edit].set_selection(0, 0);
        }
        let comment = project.formulas.doc(&field).unwrap_or("").to_owned();
        ui[doc.doc_label].set_caption(comment);
        let diagnostics = formulas::check_expression(&expr);
        let colors = AppColors::from_scheme(ui.scheme());
        ui[doc.expression_edit].set_decorations(formula_decorations(&expr, &diagnostics, &colors));
        refresh_levels_table(
            ui,
            doc,
            &field,
            &expr,
            diagnostics.is_empty(),
            project.formulas.max_level,
        );
        match Expr::parse(&expr) {
            Err(error) => {
                doc.variable_names.clear();
                ui[doc.variables_grid].set_cells(Vec::<Vec<String>>::new());
                ui[doc.error_label].set_caption(format!(
                    "This formula can't be read: {}",
                    sentence(&error.message)
                ));
                ui[doc.error_label].set_visible(true);
                ui[doc.result_label].set_caption("Result: \u{2014}");
            }
            Ok(parsed) => {
                if let Some(issue) = diagnostics.first() {
                    doc.variable_names = parsed
                        .variables()
                        .into_iter()
                        .filter(|name| formulas::is_known_variable(name))
                        .collect();
                    let cells: Vec<Vec<String>> = doc
                        .variable_names
                        .iter()
                        .map(|name| {
                            let value = doc
                                .sample_inputs
                                .entry(name.clone())
                                .or_insert_with(|| default_sample_text(name));
                            vec![name.clone(), value.clone()]
                        })
                        .collect();
                    ui[doc.variables_grid].set_cells(cells);
                    ui[doc.error_label].set_caption(format!(
                        "This formula can't be calculated: {}",
                        sentence(&issue.message)
                    ));
                    ui[doc.error_label].set_visible(true);
                    ui[doc.result_label].set_caption("Result: \u{2014}");
                    return;
                }
                doc.variable_names = parsed.variables();
                let cells: Vec<Vec<String>> = doc
                    .variable_names
                    .iter()
                    .map(|name| {
                        let value = doc
                            .sample_inputs
                            .entry(name.clone())
                            .or_insert_with(|| default_sample_text(name));
                        vec![name.clone(), value.clone()]
                    })
                    .collect();
                ui[doc.variables_grid].set_cells(cells);
                let mut vars = Vars::new();
                let mut sample_error = None;
                for name in &doc.variable_names {
                    let text = doc
                        .sample_inputs
                        .get(name)
                        .cloned()
                        .unwrap_or_else(|| default_sample_text(name));
                    match parse_sample_value(&text) {
                        Ok(value) => {
                            vars.insert(name.clone(), value);
                        }
                        Err(message) => {
                            sample_error = Some(format!(
                                "{name} {message}. Enter a value to preview the result."
                            ));
                            break;
                        }
                    }
                }
                if let Some(message) = sample_error {
                    ui[doc.error_label].set_caption(message);
                    ui[doc.error_label].set_visible(true);
                    ui[doc.result_label].set_caption("Result: \u{2014}");
                } else {
                    let mut rng = BorlandRng::seeded(1);
                    match parsed.eval(&vars, &mut rng) {
                        Ok(value) => {
                            ui[doc.error_label].set_caption("");
                            ui[doc.error_label].set_visible(false);
                            ui[doc.result_label].set_caption(format!("Result: {value}"));
                        }
                        Err(error) => {
                            ui[doc.error_label].set_caption(format!(
                                "This formula can't be calculated: {}",
                                sentence(&error.message)
                            ));
                            ui[doc.error_label].set_visible(true);
                            ui[doc.result_label].set_caption("Result: \u{2014}");
                        }
                    }
                }
            }
        }
    }
}

impl App {
    pub(crate) fn handle_formula_message(&mut self, ui: &mut Ui<Msg>, message: FormulaMsg) {
        match message {
            FormulaMsg::Resize { doc, width, height } => {
                if let Some(formula_doc) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_mut())
                    && (formula_doc.width != width || formula_doc.height != height)
                {
                    formula_doc.width = width;
                    formula_doc.height = height;
                    layout_formula_doc(ui, formula_doc, width, height);
                }
            }
            FormulaMsg::Select { doc, row } => {
                if let Some(formula_doc) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_mut())
                {
                    if row < formula_doc.items.len() {
                        formula_doc.selected = row;
                        ui[formula_doc.list].set_selected(Some(row));
                    }
                    if let Some(open) = self.open.as_ref() {
                        refresh_formula_doc(ui, formula_doc, &open.project);
                    }
                }
            }
            FormulaMsg::ExpressionChanged { doc, text } => {
                let spec = self
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_ref())
                    .and_then(|formula_doc| formula_doc.items.get(formula_doc.selected).cloned());
                let Some((field, _)) = spec else {
                    return;
                };
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(old) = open.project.formulas.get(&field).map(str::to_owned) else {
                    return;
                };
                if old == text {
                    return;
                }
                if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc) {
                    let continues = document.text_edit_continues(&old, &text);
                    if !continues {
                        document.undo.seal();
                    }
                }
                let command = eostudio_core::edit::Command::SetFormula {
                    field,
                    old,
                    new: text,
                };
                match self.execute_command(ui, &doc, command, true) {
                    Ok(()) => {
                        self.refresh_formula_document(ui, &doc);
                        self.schedule_validation(ui, None, false);
                    }
                    Err(error) => status::set_message(ui, self.status, error),
                }
            }
            FormulaMsg::ResetDefault { doc } => {
                let spec = self
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_ref())
                    .and_then(|formula_doc| formula_doc.items.get(formula_doc.selected).cloned());
                let Some((field, _)) = spec else {
                    return;
                };
                let Some(default) = formulas::Formulas::default_expr(&field) else {
                    return;
                };
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(old) = open.project.formulas.get(&field).map(str::to_owned) else {
                    return;
                };
                if old != default {
                    if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc) {
                        document.reset_text_edit();
                    }
                    let command = eostudio_core::edit::Command::SetFormula {
                        field,
                        old,
                        new: default,
                    };
                    match self.execute_command(ui, &doc, command, false) {
                        Ok(()) => {
                            self.refresh_formula_document(ui, &doc);
                            self.schedule_validation(ui, None, false);
                        }
                        Err(error) => status::set_message(ui, self.status, error),
                    }
                } else {
                    self.refresh_formula_document(ui, &doc);
                }
            }
            FormulaMsg::ResetSampleValues { doc } => {
                if let Some(formula_doc) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_mut())
                {
                    formula_doc.sample_inputs.clear();
                    if let Some(open) = self.open.as_ref() {
                        refresh_formula_doc(ui, formula_doc, &open.project);
                    }
                }
            }
            FormulaMsg::VariableEdited { doc, row, text } => {
                if let Some(formula_doc) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_mut())
                    && let Some(name) = formula_doc.variable_names.get(row).cloned()
                {
                    formula_doc.sample_inputs.insert(name, text);
                    if let Some(open) = self.open.as_ref() {
                        refresh_formula_doc(ui, formula_doc, &open.project);
                    }
                }
            }
            FormulaMsg::InsertCatalog { doc, row } => {
                let Some((name, function, _meaning)) = self
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_ref())
                    .and_then(|formula| formula.catalog_symbols.get(row))
                    .cloned()
                else {
                    return;
                };
                self.handle_formula_message(
                    ui,
                    FormulaMsg::InsertSymbol {
                        doc,
                        name,
                        function,
                    },
                );
            }
            FormulaMsg::CatalogSelected { doc, row } => {
                let Some(meaning) = self
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_ref())
                    .and_then(|formula| formula.catalog_symbols.get(row))
                    .map(|(_, _, meaning)| meaning.clone())
                else {
                    return;
                };
                if !meaning.is_empty() {
                    status::set_message(ui, self.status, meaning);
                }
            }
            FormulaMsg::InsertSymbol {
                doc,
                name,
                function,
            } => {
                if name.is_empty() {
                    return;
                }
                let spec = self
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_ref())
                    .and_then(|formula_doc| formula_doc.items.get(formula_doc.selected).cloned());
                let Some((field, _)) = spec else {
                    return;
                };
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(old) = open.project.formulas.get(&field).map(str::to_owned) else {
                    return;
                };
                let insertion = if function {
                    format!("{name}()")
                } else {
                    name.clone()
                };
                let (start, end) = {
                    let Some(formula_doc) = self
                        .documents
                        .iter()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.formula.as_ref())
                    else {
                        return;
                    };
                    let edit = formula_doc.expression_edit;
                    let (start, end) = ui[edit].selection();
                    (ui[edit].byte_at_char(start), ui[edit].byte_at_char(end))
                };
                let mut new_text = old.clone();
                new_text.replace_range(start..end, &insertion);
                let new_text_chars_before = new_text[..start].chars().count();
                let caret_char =
                    new_text_chars_before + insertion.chars().count() - usize::from(function);
                if let Some(formula_doc) = self
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_ref())
                {
                    let edit = formula_doc.expression_edit;
                    ui[edit].replace_byte_range(start, end, &insertion);
                    ui[edit].set_caret(caret_char);
                    ui.focus(edit);
                }
                if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc) {
                    document.reset_text_edit();
                }
                let command = eostudio_core::edit::Command::SetFormula {
                    field,
                    old,
                    new: new_text,
                };
                match self.execute_command(ui, &doc, command, false) {
                    Ok(()) => {
                        self.refresh_formula_document(ui, &doc);
                        self.schedule_validation(ui, None, false);
                    }
                    Err(error) => status::set_message(ui, self.status, error),
                }
            }
        }
    }

    fn refresh_formula_document(&mut self, ui: &mut Ui<Msg>, doc: &DocKey) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == doc)
        else {
            return;
        };
        let Some(formula_doc) = document.formula.as_mut() else {
            return;
        };
        refresh_formula_doc(ui, formula_doc, &open.project);
    }
}
