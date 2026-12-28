//! Count badges on the bottom dock tabs (Problems, Output, Git and Find Results).
//!
//! Every badge is derived from the panel's own state so it always matches what the panel
//! lists: Problems counts errors and warnings, Git the changed files, Find Results the last
//! search's matches, and Output the errors and warnings of the last build. Zero counts show
//! no badge.

use bevel::{BadgeKind, DockBadge, Ui};

use crate::app::App;
use crate::msg::Msg;
use crate::shell::problems::counts;

fn singular(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn problems_label(errors: usize, warnings: usize) -> String {
    format!(
        "{}, {}",
        singular(errors, "error", "errors"),
        singular(warnings, "warning", "warnings")
    )
}

pub(crate) fn update_problems(app: &mut App, ui: &mut Ui<Msg>) {
    let (errors, warnings, _) = counts(app.problem_state.all());
    let total = errors + warnings;
    let badge = (total > 0).then(|| {
        let kind = if errors > 0 {
            BadgeKind::Error
        } else {
            BadgeKind::Warning
        };
        DockBadge::count(total as u32)
            .kind(kind)
            .accessible(problems_label(errors, warnings))
    });
    ui.set_panel_badge(app.problems_panel, badge);
}

pub(crate) fn update_git(app: &mut App, ui: &mut Ui<Msg>) {
    let count = app.git.rows.len();
    let badge = (count > 0).then(|| {
        DockBadge::count(count as u32)
            .kind(BadgeKind::Neutral)
            .accessible(singular(count, "changed file", "changed files"))
    });
    ui.set_panel_badge(app.git_panel, badge);
}

pub(crate) fn update_find(app: &mut App, ui: &mut Ui<Msg>) {
    let count = app.find.results.len();
    let badge = (count > 0).then(|| {
        DockBadge::count(count as u32)
            .kind(BadgeKind::Neutral)
            .accessible(singular(count, "match", "matches"))
    });
    ui.set_panel_badge(app.find_panel, badge);
}

pub(crate) fn update_output(app: &mut App, ui: &mut Ui<Msg>) {
    let Some((errors, warnings)) = app.build_state.output_counts else {
        ui.set_panel_badge(app.output_panel, None);
        return;
    };
    let total = errors + warnings;
    let badge = (total > 0).then(|| {
        let kind = if errors > 0 {
            BadgeKind::Error
        } else {
            BadgeKind::Warning
        };
        DockBadge::count(total as u32)
            .kind(kind)
            .accessible(problems_label(errors, warnings))
    });
    ui.set_panel_badge(app.output_panel, badge);
}
