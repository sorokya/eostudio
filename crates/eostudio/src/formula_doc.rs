//! The Formulas document (M4.5 F6): formula list/editor with live sample
//! evaluation plus the shared combat simulator panel.

use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};

use bevel::{
    Button, ColorRole, Grid, GridColumn, GroupBox, Handle, Label, ListBox, Memo, ScrollBars,
    ScrollBox, Ui,
};
use eostudio_core::formula::{BorlandRng, Expr, Value as FormulaValue, Vars};
use eostudio_core::formulas::{self, FormulaField};
use eostudio_core::project::Project;

use crate::app::App;
use crate::documents::DocKey;
use crate::msg::{FormulaMsg, Msg, SimMsg};
use crate::shell::status;
use crate::sim_panel::{SimPanel, SimPanelOptions, SimState, build_sim_panel, refresh_sim_panel};

#[allow(unused_imports)]
pub use crate::sim_panel::auto_base_stats;

const CONTENT_X: i32 = 6;
const LIST_W: i32 = 190;
const RIGHT_X: i32 = 204;
const RIGHT_W: i32 = 575;
const FORMULA_H: i32 = 164;
const SIM_Y: i32 = 174;

/// Widgets and simulator state for one open Formulas document.
#[derive(Debug)]
pub struct FormulaDoc {
    #[allow(dead_code)]
    pub scroll: Handle<ScrollBox>,
    #[allow(dead_code)]
    pub list: Handle<ListBox<Msg>>,
    pub items: Vec<(FormulaField, String)>,
    pub selected: usize,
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
    pub sim: SimPanel,
}

impl Deref for FormulaDoc {
    type Target = SimPanel;

    fn deref(&self) -> &Self::Target {
        &self.sim
    }
}

impl DerefMut for FormulaDoc {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.sim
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

    ui.add(
        scroll,
        Label::new("Formulas and stat groups")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(CONTENT_X, 8, LIST_W, 16),
    );
    let captions: Vec<String> = items.iter().map(|(_, caption)| caption.clone()).collect();
    let list = ui.add(
        scroll,
        ListBox::new()
            .items(captions)
            .selected(selected)
            .bounds(CONTENT_X, 24, LIST_W, 380)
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
            .word_wrap(true)
            .scroll_bars(ScrollBars::Vertical)
            .bounds(8, 14, 320, 66)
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
            .bounds(8, 82, 320, 24)
            .visible(false),
    );
    let doc_label = ui.add(
        formula_group,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(8, 108, 320, 36),
    );
    let result_label = ui.add(
        formula_group,
        Label::new("Result:")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(8, 146, 320, 16),
    );
    ui.add(
        formula_group,
        Label::new("Variables (edit sample values):")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(338, 2, 225, 13),
    );
    let variables_grid = ui.add(
        formula_group,
        Grid::new()
            .column(GridColumn::new("Variable").width(100).read_only())
            .column(GridColumn::new("Value").width(110))
            .row_select(false)
            .indicator(false)
            .row_height(18)
            .bounds(338, 17, 225, 99)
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
            .bounds(338, 118, 130, 21)
            .on_click(Msg::Formula(FormulaMsg::ResetDefault { doc: doc.clone() })),
    );

    let sim = build_sim_panel(
        ui,
        scroll,
        doc,
        RIGHT_X,
        SIM_Y,
        RIGHT_W,
        SimState::formula_defaults(project),
        SimPanelOptions::default(),
    );

    let mut document = FormulaDoc {
        scroll,
        list,
        items,
        selected,
        expression_edit,
        error_label,
        doc_label,
        variables_grid,
        variable_names: Vec::new(),
        sample_inputs: BTreeMap::new(),
        result_label,
        reset_button,
        sim,
    };
    refresh_formula_doc(ui, &mut document, project);
    document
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

/// Refreshes the formula preview and simulator labels/results from the model.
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

    refresh_sim_panel(ui, &mut doc.sim, project);
}

impl App {
    pub(crate) fn handle_formula_message(&mut self, ui: &mut Ui<Msg>, message: FormulaMsg) {
        match message {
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
