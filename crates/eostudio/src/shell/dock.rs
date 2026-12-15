//! The docked workspace: Project (left), Problems and Output (bottom tabs) and the central
//! document area.

use bevel::{
    Align, Button, Column, DirtyMarker, DockHost, DockLayout, DockPanel, DockSide, DockSizes, Edit,
    FormBuilder, Handle, ListItem, ListView, Memo, Panel, ScrollBars, TreeView, Ui,
};
use eostudio_core::validate::{Problem, Severity};

use crate::msg::{DockMsg, Msg, TreeMsg};
use crate::shell::project_tree;

pub const PROJECT_ID: &str = "project";
pub const PROBLEMS_ID: &str = "problems";
pub const OUTPUT_ID: &str = "output";

/// Handles to the shell's docked widgets plus the layout at startup.
pub struct DockChrome {
    pub host: Handle<DockHost<Msg>>,
    pub project_panel: Handle<DockPanel>,
    pub problems_panel: Handle<DockPanel>,
    pub output_panel: Handle<DockPanel>,
    pub project_body: Handle<Panel>,
    pub project_filter: Handle<Edit<Msg>>,
    pub project_tree: Handle<TreeView<Msg>>,
    pub problems_list: Handle<ListView<Msg>>,
    pub output: Handle<Memo<Msg>>,
    pub default_layout: Option<DockLayout>,
}

/// Builds the dock host and its tool panels.
pub fn build(form: &mut FormBuilder<'_, Msg>) -> DockChrome {
    let host = form.add(
        DockHost::new()
            .sizes(DockSizes {
                left: 240,
                right: 220,
                top: 160,
                bottom: 190,
            })
            .dirty_marker(DirtyMarker::Star)
            .tab_close_buttons(true)
            .middle_click_closes(true)
            .active_files_menu(true)
            .on_close(|id| Msg::Dock(DockMsg::Close(id.to_owned())))
            .on_activate(|id| Msg::Dock(DockMsg::Activate(id.to_owned())))
            .on_state_changed(|id, state| Msg::Dock(DockMsg::StateChanged(id.to_owned(), state)))
            .on_layout_changed(|| Msg::Dock(DockMsg::LayoutChanged))
            .on_document_order_changed(|ids| {
                Msg::Dock(DockMsg::DocumentOrderChanged(
                    ids.iter().map(|id| (*id).to_owned()).collect(),
                ))
            }),
    );

    let project_body = Panel::new().bevel_outer(bevel::Bevel::None);
    let (project_panel, project_body) = form.ui().dock_tool(
        host,
        DockPanel::new("Project").id(PROJECT_ID),
        DockSide::Left,
        project_body,
    );
    let project_filter = form.add_to(
        project_body,
        Edit::new("")
            .align(Align::Top)
            .on_change(|text| Msg::Tree(TreeMsg::FilterChanged(text))),
    );
    // bevel's keyboard handling swallows plain Esc before widgets or the form handler
    // (keyboard.rs:161-167). A zero-sized, non-tab-stop cancel button is the only public
    // hook that receives Esc; it clears the filter (`docs/bevel-gaps.md`).
    form.add_to(
        project_body,
        Button::<Msg>::new("")
            .cancel(true)
            .tab_stop(false)
            .bounds(0, 0, 0, 0)
            .on_click(Msg::Tree(TreeMsg::Escape)),
    );
    let project_tree = form.add_to(project_body, project_tree::initial_tree());
    project_tree::show_no_project(form.ui(), project_tree);

    let problems = ListView::new()
        .style(bevel::ListViewStyle::Report)
        .row_select(true)
        .show_header(true)
        .column(Column::new("Severity").width(86))
        .column(Column::new("Code").width(160))
        .column(Column::new("Location").width(260))
        .column(Column::new("Message").width(520));
    let (problems_panel, problems_list) = form.ui().dock_tool(
        host,
        DockPanel::new("Problems").id(PROBLEMS_ID),
        DockSide::Bottom,
        problems,
    );

    let output = Memo::new("")
        .read_only(true)
        .word_wrap(false)
        .scroll_bars(ScrollBars::Both);
    let (output_panel, output) = form.ui().dock_tool(
        host,
        DockPanel::new("Output").id(OUTPUT_ID),
        DockSide::Bottom,
        output,
    );

    form.ui().activate_panel(project_panel);
    form.ui().activate_panel(problems_panel);
    let default_layout = form.ui().dock_layout(host);

    DockChrome {
        host,
        project_panel,
        problems_panel,
        output_panel,
        project_body,
        project_filter,
        project_tree,
        problems_list,
        output,
        default_layout,
    }
}

/// Fills the Problems list from validation findings.
pub fn set_problems_rows(ui: &mut Ui<Msg>, list: Handle<ListView<Msg>>, problems: &[Problem]) {
    let items: Vec<ListItem> = problems
        .iter()
        .map(|problem| {
            let severity = match problem.severity {
                Severity::Error => "Error",
                Severity::Warning => "Warning",
                Severity::Info => "Info",
            };
            ListItem::new(severity)
                .subitem(problem.code)
                .subitem(problem.location.to_string())
                .subitem(problem.message.clone())
        })
        .collect();
    ui[list].set_items(items);
}

/// Shows `lines` in the read-only Output pane.
pub fn set_output_lines(ui: &mut Ui<Msg>, output: Handle<Memo<Msg>>, lines: &[String]) {
    let text = lines.join("\n");
    ui[output].set_text(text);
    let end = ui[output].text().len();
    ui[output].set_caret(end);
}
