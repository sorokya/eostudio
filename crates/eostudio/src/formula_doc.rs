//! The Formulas document (M4.5 F6): formula list/editor with live sample
//! evaluation, and a button that opens the Tools > Combat Simulator document.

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
use crate::msg::{DocumentMsg, FormulaMsg, Msg, SimMsg};
use crate::shell::status;

const CONTENT_X: i32 = 6;
const LIST_W: i32 = 190;
const RIGHT_X: i32 = 204;
const RIGHT_W: i32 = 575;
const FORMULA_H: i32 = 372;
const LIST_H: i32 = 480;

/// Widgets and sample-input state for one open Formulas document.
#[derive(Debug)]
pub struct FormulaDoc {
    #[allow(dead_code)]
    pub scroll: Handle<ScrollBox>,
    #[allow(dead_code)]
    pub list: Handle<ListBox<Msg>>,
    pub items: Vec<(FormulaField, String)>,
    pub selected: usize,
    pub list_label: Handle<Label>,
    pub formula_group: Handle<GroupBox>,
    pub variables_label: Handle<Label>,
    /// Multi-line, word-wrapping expression editor.
    pub expression_edit: Handle<Memo<Msg>>,
    pub error_label: Handle<Label>,
    pub doc_label: Handle<Label>,
    pub variables_grid: Handle<Grid<Msg>>,
    pub variable_names: Vec<String>,
    pub sample_inputs: BTreeMap<String, String>,
    pub result_label: Handle<Label>,
    #[allow(dead_code)]
    pub reset_button: Handle<Button<Msg>>,
    /// Opens (or focuses) the standalone Combat Simulator document.
    #[allow(dead_code)]
    pub open_simulator_button: Handle<Button<Msg>>,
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
    let list_label = ui.add(
        scroll,
        Label::new("Formulas and stat groups")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(CONTENT_X, 8, LIST_W, 16),
    );
    let captions: Vec<String> = items
        .iter()
        .map(|(field, _)| crate::display::formula_label(field))
        .collect();
    let list = ui.add(
        scroll,
        ListBox::new()
            .accessible_name("Formulas and stat groups")
            .items(captions)
            .selected(selected)
            .bounds(CONTENT_X, 24, LIST_W, LIST_H)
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

    let formula_group = ui.add(
        scroll,
        GroupBox::new("Formula").bounds(RIGHT_X, 8, RIGHT_W, FORMULA_H),
    );
    let expression_edit = ui.add(
        formula_group,
        Memo::new("")
            .accessible_name("Expression")
            .word_wrap(true)
            .scroll_bars(ScrollBars::Vertical)
            .bounds(8, 14, 320, 166)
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
    let error_label = ui.add(
        formula_group,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .word_wrap(true)
            .text_color(ColorRole::ErrorText)
            .bounds(8, 184, 320, 24)
            .visible(false),
    );
    let doc_label = ui.add(
        formula_group,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(8, 210, 320, 76),
    );
    let result_label = ui.add(
        formula_group,
        Label::new("Result:")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(8, 290, 320, 16),
    );
    let open_simulator_button = ui.add(
        formula_group,
        Button::new("Open Combat Simulator")
            .hint("Open the Combat Simulator document from the Tools menu")
            .bounds(8, 320, 180, 23)
            .on_click(Msg::Document(DocumentMsg::Open(DocKey::Simulator))),
    );
    let variables_label = ui.add(
        formula_group,
        Label::new("Variables (edit sample values):")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(338, 2, 225, 13),
    );
    let variables_grid = ui.add(
        formula_group,
        Grid::new()
            .accessible_name("Variables")
            .column(GridColumn::new("Variable").width(100).read_only())
            .column(GridColumn::new("Value").width(110))
            .row_select(false)
            .indicator(false)
            .row_height(18)
            .bounds(338, 17, 225, 284)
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
    let reset_button = ui.add(
        formula_group,
        Button::new("Reset to default")
            .bounds(338, 308, 130, 21)
            .on_click(Msg::Formula(FormulaMsg::ResetDefault { doc: doc.clone() })),
    );

    let mut document = FormulaDoc {
        scroll,
        list,
        items,
        selected,
        list_label,
        formula_group,
        variables_label,
        expression_edit,
        error_label,
        doc_label,
        variables_grid,
        variable_names: Vec::new(),
        sample_inputs: BTreeMap::new(),
        result_label,
        reset_button,
        open_simulator_button,
        width: 780,
        height: 540,
    };
    layout_formula_doc(ui, &document, document.width, document.height);
    refresh_formula_doc(ui, &mut document, project);
    document
}

/// Reflows the Formulas document to the pane's width and height: the formula
/// list keeps a fixed width and the editor group fills the remaining space.
pub fn layout_formula_doc(ui: &mut Ui<Msg>, doc: &FormulaDoc, width: i32, height: i32) {
    let width = width.max(420);
    let height = height.max(280);
    let list_w = 180;
    let gap = 8;
    let right_x = CONTENT_X + list_w + gap;
    let right_w = (width - right_x - CONTENT_X).max(260);
    let body_top = 8;
    let body_h = (height - body_top - 12).max(220);
    let list_h = (body_h - 24).max(140);
    ui[doc.list_label].set_bounds(CONTENT_X, body_top, list_w, 16);
    ui[doc.list].set_bounds(CONTENT_X, body_top + 16, list_w, list_h);
    let formula_h = body_h.max(280);
    ui[doc.formula_group].set_bounds(right_x, body_top, right_w, formula_h);
    let inner_w = (right_w - 16).max(200);
    let vars_w = ((inner_w - 12) * 38 / 100).clamp(230, 520);
    let expr_w = (inner_w - vars_w - 12).max(140);
    let vars_x = 8 + expr_w + 12;
    let button_y = formula_h - 8 - 23;
    let result_y = button_y - 8 - 16;
    let doc_y = result_y - 8 - 64;
    let error_y = doc_y - 8 - 24;
    let expr_h = (error_y - 8 - 14).max(80);
    ui[doc.expression_edit].set_bounds(8, 14, expr_w, expr_h);
    ui[doc.error_label].set_bounds(8, error_y, expr_w, 24);
    ui[doc.doc_label].set_bounds(8, doc_y, expr_w, 64);
    ui[doc.result_label].set_bounds(8, result_y, expr_w, 16);
    ui[doc.open_simulator_button].set_bounds(8, button_y, 180, 23);
    ui[doc.variables_label].set_bounds(vars_x, 2, vars_w, 13);
    let reset_y = formula_h - 8 - 21;
    let grid_h = (reset_y - 17 - 4).max(80);
    ui[doc.variables_grid].set_bounds(vars_x, 17, vars_w, grid_h);
    let grid_inner = (vars_w - 22).max(120);
    let name_w = (grid_inner * 45 / 100).clamp(70, grid_inner - 60);
    ui[doc.variables_grid].set_column_width(0, name_w);
    ui[doc.variables_grid].set_column_width(1, (grid_inner - name_w).max(50));
    ui[doc.reset_button].set_bounds(vars_x, reset_y, 130, 21);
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
        .map_err(|_| format!("`{trimmed}` is not a number or true/false"))
}

/// Refreshes the formula preview and labels from the model.
pub fn refresh_formula_doc(ui: &mut Ui<Msg>, doc: &mut FormulaDoc, project: &Project) {
    if doc.items.is_empty() {
        doc.items = project.formulas.items();
    }
    if let Some((field, _)) = doc.items.get(doc.selected).cloned() {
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
                ui[doc.error_label].set_caption(format!("Parse error: {error}"));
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
                            sample_error = Some(format!("Sample `{name}`: {message}"));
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
                            ui[doc.error_label].set_caption(format!("Evaluation error: {error}"));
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
            FormulaMsg::Pick { doc, pick } => {
                self.handle_sim_message(ui, SimMsg::Pick { owner: doc, pick });
            }
            FormulaMsg::Picked { doc, pick, key } => {
                self.handle_sim_message(
                    ui,
                    SimMsg::Picked {
                        owner: doc,
                        pick,
                        key,
                    },
                );
            }
            FormulaMsg::SimLevel { doc, value } => {
                self.handle_sim_message(ui, SimMsg::Level { owner: doc, value });
            }
            FormulaMsg::AutoStats { doc, enabled } => {
                self.handle_sim_message(
                    ui,
                    SimMsg::AutoStats {
                        owner: doc,
                        enabled,
                    },
                );
            }
            FormulaMsg::BaseStat { doc, index, value } => {
                self.handle_sim_message(
                    ui,
                    SimMsg::BaseStat {
                        owner: doc,
                        index,
                        value,
                    },
                );
            }
            FormulaMsg::SimRounds { doc, value } => {
                self.handle_sim_message(ui, SimMsg::Rounds { owner: doc, value });
            }
            FormulaMsg::SimSeed { doc, value } => {
                self.handle_sim_message(ui, SimMsg::Seed { owner: doc, value });
            }
            FormulaMsg::SimParty { doc, value } => {
                self.handle_sim_message(ui, SimMsg::Party { owner: doc, value });
            }
            FormulaMsg::Run { doc } => {
                self.handle_sim_message(ui, SimMsg::Run { owner: doc });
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
