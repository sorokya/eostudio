//! Dialect translation loss report dialog (M8 D, DESIGN.md §6.6).
//!
//! Runs `eostudio-quest`'s translator and shows every loss with a line link
//! into the source before the translation is applied as one undoable edit.

use bevel::{BorderStyle, Button, FormId, Label, LinkLabel, ModalResult, ScrollBox, Ui};
use eostudio_core::keys::Key;
use eostudio_quest::{Dialect, LineIndex, TranslationResult, translate};

use crate::documents::DocKey;
use crate::msg::{Msg, QuestMsg};

pub struct QuestTranslationDialog {
    pub form: FormId,
    pub target: Key,
    pub to: Dialect,
    pub result: TranslationResult,
    pub loss_lines: Vec<Option<u32>>,
}

fn dialect_label(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Original => "Original (.oqf)",
        Dialect::EoPlus => "EO+ (.eqf)",
    }
}

/// Computes the translation and opens the loss report dialog.
pub fn request_translation(
    app: &mut crate::app::App,
    ui: &mut Ui<Msg>,
    key: &Key,
) -> Option<QuestTranslationDialog> {
    let open = app.open.as_ref()?;
    let source = open.project.quests.get(key).cloned()?;
    let from = match source.dialect {
        eostudio_core::project::QuestDialect::Original => Dialect::Original,
        eostudio_core::project::QuestDialect::EoPlus => Dialect::EoPlus,
    };
    let to = match from {
        Dialect::Original => Dialect::EoPlus,
        Dialect::EoPlus => Dialect::Original,
    };
    let name = crate::tooltips::quest_display_name(&open.project, key);
    let result = translate(&source.text, from, to, &open.project.quest_catalog);
    let index = LineIndex::new(&source.text);
    let loss_lines = result
        .losses
        .iter()
        .map(|loss| {
            loss.span
                .map(|span| index.line_col(&source.text, span.start).line)
        })
        .collect();
    Some(show_dialog(
        ui, app.form, key, &name, from, to, result, loss_lines,
    ))
}

#[allow(clippy::too_many_arguments)]
fn show_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    key: &Key,
    name: &str,
    from: Dialect,
    to: Dialect,
    result: TranslationResult,
    loss_lines: Vec<Option<u32>>,
) -> QuestTranslationDialog {
    let count = result.losses.len();
    let width = 660;
    let scroll_height = if count == 0 {
        34
    } else {
        (count as i32 * 24 + 8).clamp(80, 300)
    };
    let buttons_y = 108 + scroll_height + 10;
    let height = buttons_y + 23 + 12;
    let title = format!(
        "Translate {} to {}",
        name,
        dialect_label(to).split(' ').next().unwrap_or("")
    );
    let mut form = ui
        .form()
        .caption(title)
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Quest(QuestMsg::TranslateResult { result }));
    form.add(
        Label::new(format!(
            "Translate quest {name} from {} to {}.",
            dialect_label(from),
            dialect_label(to)
        ))
        .show_accel_char(false)
        .bounds(12, 10, width - 24, 16),
    );
    let summary = if count == 0 {
        "No information is lost. Apply the translation to replace the source.".to_owned()
    } else {
        format!(
            "{count} loss{} will be recorded. Review each item before applying:",
            if count == 1 { "" } else { "es" }
        )
    };
    form.add(
        Label::new(summary)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 30, width - 24, 30),
    );
    form.add(
        Label::new(format!("Losses ({count})"))
            .show_accel_char(false)
            .bounds(12, 66, width - 24, 14),
    );
    let scroll = form.add(ScrollBox::new().bounds(12, 86, width - 24, scroll_height));
    if count == 0 {
        form.add_to(
            scroll,
            Label::new("No losses.")
                .show_accel_char(false)
                .bounds(4, 6, width - 50, 14),
        );
    } else {
        for (row, loss) in result.losses.iter().enumerate() {
            let kind = loss.kind.as_str().replace('-', " ");
            match loss_lines.get(row).copied().flatten() {
                Some(line) => {
                    let caption = format!("Line {line} \u{2014} {kind}: {}", loss.message);
                    let doc = DocKey::Quest(key.clone());
                    form.add_to(
                        scroll,
                        LinkLabel::new(caption.clone())
                            .with_hint(caption)
                            .bounds(4, 4 + row as i32 * 24, width - 48, 18)
                            .on_click(Msg::Quest(QuestMsg::TranslateLossActivate { doc, row })),
                    );
                }
                None => {
                    let caption = format!("\u{2014} {kind}: {}", loss.message);
                    form.add_to(
                        scroll,
                        Label::new(caption).show_accel_char(false).bounds(
                            4,
                            4 + row as i32 * 24,
                            width - 48,
                            18,
                        ),
                    );
                }
            }
        }
    }
    form.add(
        Button::new("&Apply Translation")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 120 - 8 - 78, buttons_y, 120, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, buttons_y, 78, 23),
    );
    QuestTranslationDialog {
        form: form.id(),
        target: key.clone(),
        to,
        result,
        loss_lines,
    }
}
