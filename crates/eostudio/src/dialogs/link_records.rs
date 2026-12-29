//! The "Link Records" confirm box shown after a project opens when unresolved
//! plain numbers match existing records. Enter is Yes, Esc is No.

use std::collections::BTreeSet;
use std::time::Duration;

use bevel::{BorderStyle, Button, FormId, ImageView, Label, MessageIcon, ModalResult, TimerId, Ui};
use eostudio_core::link::{LinkableKind, LinkableSummary};

use crate::app::App;
use crate::msg::{Msg, ProjectMsg};

/// The minimum quiet time after the user edits before the question appears.
pub(crate) const LINK_PROMPT_IDLE_DELAY: Duration = Duration::from_millis(350);

/// State of a pending or visible link-records question.
#[derive(Default)]
pub(crate) struct LinkPromptState {
    pub(crate) pending: Option<PendingLinkPrompt>,
    pub(crate) form: Option<FormId>,
    pub(crate) timer: Option<TimerId>,
    pub(crate) user_started_working: bool,
}

/// A question waiting to be shown or answered for one project session.
pub(crate) struct PendingLinkPrompt {
    pub(crate) summary: LinkableSummary,
    pub(crate) project_token: u64,
    pub(crate) project_key: String,
}

/// The question text with the total count and at most two short lines by kind.
pub(crate) fn question_text(count: usize, kind_lines: &[String]) -> String {
    let main = if count == 1 {
        "1 reference in this project is stored as a plain number, but it matches an existing record. Link it now? You can undo this.".to_owned()
    } else {
        format!(
            "{count} references in this project are stored as plain numbers, but they match existing records. Link them now? You can undo this."
        )
    };
    if kind_lines.is_empty() {
        main
    } else {
        format!("{main}\n\n{}", kind_lines.join("\n"))
    }
}

/// At most two short lines of `Kind: count` pairs, largest kind first.
pub(crate) fn kind_lines(kinds: &[LinkableKind]) -> Vec<String> {
    let entries: Vec<String> = kinds
        .iter()
        .map(|kind| format!("{}: {}", kind.label, kind.count))
        .collect();
    let mut lines: Vec<String> = Vec::new();
    let mut index = 0;
    while index < entries.len() && lines.len() < 2 {
        let mut line = String::new();
        while index < entries.len() {
            let entry = &entries[index];
            let extra = if line.is_empty() {
                entry.chars().count()
            } else {
                2 + entry.chars().count()
            };
            if !line.is_empty() && line.chars().count() + extra > 44 {
                break;
            }
            if !line.is_empty() {
                line.push_str(", ");
            }
            line.push_str(entry);
            index += 1;
        }
        lines.push(line);
    }
    let remaining = entries.len().saturating_sub(index);
    if remaining > 0
        && let Some(last) = lines.last_mut()
    {
        let suffix = format!(" and {remaining} more");
        if last.chars().count() + suffix.chars().count() <= 58 {
            last.push_str(&suffix);
        }
    }
    lines
}

fn wrap_line_count(text: &str, max_chars: usize) -> usize {
    let mut total = 0usize;
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            total += 1;
            continue;
        }
        let mut current = 0usize;
        let mut lines = 1usize;
        for word in paragraph.split_whitespace() {
            let len = word.chars().count();
            if current == 0 {
                current = len;
            } else if current + 1 + len <= max_chars {
                current += 1 + len;
            } else {
                lines += 1;
                current = len;
            }
        }
        total += lines;
    }
    total.max(1)
}

/// Shows the small Yes / No confirm box and returns its form id.
pub(crate) fn show_link_records_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    count: usize,
    kind_lines: &[String],
) -> FormId {
    const WIDTH: i32 = 480;
    const MARGIN: i32 = 14;
    const ICON: i32 = 32;
    const TEXT_X: i32 = 56;
    const LINE_HEIGHT: i32 = 17;
    const BUTTON_WIDTH: i32 = 75;
    const BUTTON_HEIGHT: i32 = 23;
    const BUTTON_GAP: i32 = 6;

    let text = question_text(count, kind_lines);
    let wrapped = wrap_line_count(&text, 62) as i32;
    let text_height = (wrapped * LINE_HEIGHT).max(ICON);
    let buttons_y = MARGIN + text_height + 14;
    let client_height = buttons_y + BUTTON_HEIGHT + 12;
    let mut form = ui
        .form()
        .caption("Link Records")
        .client_size(WIDTH, client_height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Project(ProjectMsg::LinkPromptResult(result)));
    if let Some(image) = MessageIcon::Question.image() {
        form.add(ImageView::new(image).bounds(MARGIN, MARGIN, ICON, ICON));
    }
    form.add(
        Label::new(text)
            .show_accel_char(false)
            .word_wrap(true)
            .auto_size(false)
            .bounds(TEXT_X, MARGIN, WIDTH - TEXT_X - MARGIN, text_height),
    );
    let row = BUTTON_WIDTH * 2 + BUTTON_GAP;
    let mut x = (WIDTH - row) / 2;
    let yes = form.add(
        Button::new("&Yes")
            .default(true)
            .modal_result(ModalResult::Yes)
            .bounds(x, buttons_y, BUTTON_WIDTH, BUTTON_HEIGHT),
    );
    x += BUTTON_WIDTH + BUTTON_GAP;
    form.add(
        Button::new("&No")
            .cancel(true)
            .modal_result(ModalResult::No)
            .bounds(x, buttons_y, BUTTON_WIDTH, BUTTON_HEIGHT),
    );
    form.ui().focus(yes);
    form.id()
}

impl App {
    /// Queues the link-records question for the current project unless the
    /// user declined exactly these places and numbers before.
    pub(crate) fn offer_link_prompt(
        &mut self,
        ui: &mut Ui<Msg>,
        summary: LinkableSummary,
        project_token: u64,
    ) {
        if summary.total == 0
            || self.link_prompt.form.is_some()
            || self.open.is_none()
            || self.open_generation != project_token
        {
            return;
        }
        let Some(project_key) = self.current_project_key.clone() else {
            return;
        };
        let declined = self.settings.declined_link_items(&project_key);
        if !summary.items.is_empty()
            && summary
                .items
                .iter()
                .all(|item| declined.iter().any(|declined| declined == item))
        {
            return;
        }
        self.link_prompt.pending = Some(PendingLinkPrompt {
            summary,
            project_token,
            project_key,
        });
        self.pump_link_prompt(ui);
    }

    /// Drops any pending or visible link question and its timer.
    pub(crate) fn clear_link_prompt(&mut self, ui: &mut Ui<Msg>) {
        self.link_prompt.pending = None;
        self.link_prompt.user_started_working = false;
        if let Some(timer) = self.link_prompt.timer.take() {
            ui.kill_timer(timer);
        }
        if let Some(form) = self.link_prompt.form.take() {
            ui.close(form);
        }
    }

    fn cancel_link_prompt_timer(&mut self, ui: &mut Ui<Msg>) {
        if let Some(timer) = self.link_prompt.timer.take() {
            ui.kill_timer(timer);
        }
    }

    fn schedule_link_prompt_timer(&mut self, ui: &mut Ui<Msg>) {
        self.cancel_link_prompt_timer(ui);
        self.link_prompt.timer = Some(ui.set_timer(
            LINK_PROMPT_IDLE_DELAY,
            Msg::Project(ProjectMsg::LinkPromptTimer),
        ));
    }

    /// Records user activity while a question is pending; the question waits
    /// for a quiet pause before appearing.
    pub(crate) fn note_link_prompt_activity(&mut self, ui: &mut Ui<Msg>) {
        if self.link_prompt.pending.is_some() && self.link_prompt.form.is_none() {
            self.link_prompt.user_started_working = true;
            self.schedule_link_prompt_timer(ui);
        }
    }

    /// Re-checks a waiting question after a project edit: if the user linked
    /// or removed linkable items by hand, the question is dropped; if new
    /// items appeared, its summary is refreshed.
    pub(crate) fn sync_link_prompt_after_edit(&mut self, ui: &mut Ui<Msg>) {
        if self.link_prompt.pending.is_none() || self.link_prompt.form.is_some() {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let current = eostudio_core::link::linkable_summary(&open.project);
        let Some(pending) = self.link_prompt.pending.as_ref() else {
            return;
        };
        if current.items == pending.summary.items {
            return;
        }
        let current_items: BTreeSet<&str> = current.items.iter().map(String::as_str).collect();
        let pending_items: BTreeSet<&str> =
            pending.summary.items.iter().map(String::as_str).collect();
        if current_items.is_subset(&pending_items) {
            self.clear_link_prompt(ui);
            return;
        }
        if let Some(pending) = self.link_prompt.pending.as_mut() {
            pending.summary = current;
        }
    }

    /// Shows the pending question as soon as the project is idle and no other
    /// question is on top.
    pub(crate) fn pump_link_prompt(&mut self, ui: &mut Ui<Msg>) {
        if self.link_prompt.form.is_some() {
            return;
        }
        let Some(pending) = self.link_prompt.pending.as_ref() else {
            self.cancel_link_prompt_timer(ui);
            return;
        };
        if self.open.is_none()
            || self.open_generation != pending.project_token
            || self.current_project_key.as_deref() != Some(pending.project_key.as_str())
        {
            self.clear_link_prompt(ui);
            return;
        }
        let blocked = ui.has_modal(self.form)
            || self.has_live_map_stroke()
            || self.typing_refresh_timer.is_some();
        if blocked || self.link_prompt.user_started_working {
            if self.link_prompt.timer.is_none() {
                self.schedule_link_prompt_timer(ui);
            }
            return;
        }
        let lines = kind_lines(&pending.summary.kinds);
        let count = pending.summary.total;
        self.cancel_link_prompt_timer(ui);
        let form = show_link_records_dialog(ui, self.form, count, &lines);
        self.link_prompt.form = Some(form);
    }

    /// The quiet-pause timer fired: the user has paused, so try to show the box.
    pub(crate) fn link_prompt_timer(&mut self, ui: &mut Ui<Msg>) {
        self.link_prompt.timer = None;
        if self.link_prompt.pending.is_none() {
            return;
        }
        self.link_prompt.user_started_working = false;
        self.pump_link_prompt(ui);
    }

    /// The confirm box closed with Yes or No (Esc and the close button are No).
    pub(crate) fn link_prompt_result(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        self.link_prompt.form = None;
        if result == ModalResult::Yes {
            self.link_numbers_to_records(ui);
            return;
        }
        let Some(pending) = self.link_prompt.pending.take() else {
            return;
        };
        self.cancel_link_prompt_timer(ui);
        self.link_prompt.user_started_working = false;
        if self.open.is_some()
            && self.open_generation == pending.project_token
            && self.current_project_key.as_deref() == Some(pending.project_key.as_str())
            && !pending.summary.items.is_empty()
        {
            self.settings
                .set_declined_link_items(&pending.project_key, &pending.summary.items);
            self.save_settings(ui);
        }
    }
}
