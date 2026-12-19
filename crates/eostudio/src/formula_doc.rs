//! The Formulas document (M4.5 F6): formula list and editor with live sample
//! evaluation.

use std::collections::BTreeMap;

use bevel::{
    Align, Button, Canvas, ColorRole, Grid, GridColumn, GroupBox, Handle, Label, ListBox, Memo,
    ScrollBars, ScrollBox, Ui,
};
use eostudio_core::formula::{BorlandRng, Expr, Value as FormulaValue, Vars};
use eostudio_core::formulas::{self, FormulaField};
use eostudio_core::project::Project;

use crate::app::App;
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
    pub width: i32,
    pub height: i32,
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
            .accessible_name("Formulas")
            .items(captions)
            .selected(selected)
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
            .accessible_name("Expression")
            .word_wrap(false)
            .scroll_bars(ScrollBars::Both)
            .bounds(8, GROUP_INSET, 320, 220)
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
            .accessible_name("Sample values")
            .column(GridColumn::new("Variable").width(100).read_only())
            .column(GridColumn::new("Value").width(110))
            .row_select(false)
            .indicator(false)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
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
    ui[doc.list_group].set_bounds(CONTENT_X, body_top, list_w, body_h);
    ui[doc.list].set_bounds(
        6,
        GROUP_INSET,
        (list_w - 12).max(40),
        (body_h - GROUP_INSET - 6).max(40),
    );

    let right_x = CONTENT_X + list_w + GAP;
    let right_w = (width - right_x - CONTENT_X).max(260);
    let samples_w = ((right_w - GAP) * 38 / 100)
        .clamp(220, 440)
        .min((right_w - 150).max(140));
    let expr_w = (right_w - GAP - samples_w).max(140);
    let samples_x = right_x + expr_w + GAP;
    ui[doc.formula_group].set_bounds(right_x, body_top, expr_w, body_h);
    ui[doc.sample_group].set_bounds(samples_x, body_top, samples_w, body_h);

    // Expression group: memo on top; reset action directly below it; error
    // line and description at the bottom.
    let expr_inner = (expr_w - GROUP_INSET).max(100);
    let reset_h = 23;
    let reset_y = (body_h - 8 - reset_h).max(GROUP_INSET);
    ui[doc.reset_button].set_bounds(8, reset_y, 170.min(expr_inner), reset_h);
    let error_h = 32;
    let error_y = (reset_y - 6 - error_h).max(GROUP_INSET);
    let doc_y_floor = GROUP_INSET;
    let doc_h = 72.min((error_y - 6 - doc_y_floor).max(16));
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
    let sample_btn_y = (body_h - 8 - sample_btn_h).max(GROUP_INSET);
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

/// Refreshes the formula preview and labels from the model.
pub fn refresh_formula_doc(ui: &mut Ui<Msg>, doc: &mut FormulaDoc, project: &Project) {
    if doc.items.is_empty() {
        doc.items = project.formulas.items();
    }
    if let Some((field, _)) = doc.items.get(doc.selected).cloned() {
        let name = crate::display::formula_label(&field);
        ui[doc.reset_button].set_hint(format!("Restore the default expression for {name}"));
        let expr = project.formulas.get(&field).unwrap_or("").to_owned();
        if ui[doc.expression_edit].text() != expr {
            ui[doc.expression_edit].set_text(expr.clone());
            ui[doc.expression_edit].select(0, 0);
        }
        let comment = project.formulas.doc(&field).unwrap_or("").to_owned();
        ui[doc.doc_label].set_caption(comment);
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
                        ui[formula_doc.list].select(Some(row));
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
                let command = eostudio_core::edit::Command::SetFormula {
                    field,
                    old,
                    new: text,
                };
                match self.execute_command(ui, &doc, command, true) {
                    Ok(()) => self.refresh_formula_document(ui, &doc),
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
                    let command = eostudio_core::edit::Command::SetFormula {
                        field,
                        old,
                        new: default,
                    };
                    match self.execute_command(ui, &doc, command, false) {
                        Ok(()) => self.refresh_formula_document(ui, &doc),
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
