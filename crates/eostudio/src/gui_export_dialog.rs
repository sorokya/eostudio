//! Export Interface dialog: format, pictures mode, example page and guide,
//! previews and output folder, remembered per project.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use bevel::{
    BorderStyle, Button, CheckBox, ColorRole, ComboBox, ComboStyle, Edit, FormId, GroupBox, Handle,
    Label, ModalResult, TextColor, Ui,
};
use eostudio_core::gui::GuiData;
use eostudio_core::project::{
    NativeFs, OutputFile, Project, check_project_output, write_output_files,
};
use eostudio_egf::bitmap::Rgba8Image;
use eostudio_formats::gui_export::model::{ExportPicture, used_sprites};
use eostudio_formats::gui_export::pictures::FigureImages;
use eostudio_formats::gui_export::{
    GuiExportFormat, GuiExportOptions, GuiPictures, SpriteImages, file_size_label, picture_defs,
    picture_sources, project_texts, record_picture_sources, record_picture_stats,
    record_picture_values, render_gui_export_with_figures,
};
use eostudio_render::types::BitmapSource;
use eostudio_render::{
    Appearance, Camera, CharacterAction, Direction, Equipment, Gender, Scene, character_sprites,
    rasterise,
};

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::dialogs::messages::FolderTarget;
use crate::msg::{GuiExportMsg, Msg};
use crate::settings::{GuiExportSettings, Settings};
use crate::shell::status;

/// The modal Export Interface dialog widgets and current choices.
pub struct GuiExportDialog {
    pub form: FormId,
    #[allow(dead_code)]
    pub format_combo: Handle<ComboBox<Msg>>,
    #[allow(dead_code)]
    pub pictures_combo: Handle<ComboBox<Msg>>,
    pub output_edit: Handle<Edit<Msg>>,
    #[allow(dead_code)]
    pub example_check: Handle<CheckBox<Msg>>,
    #[allow(dead_code)]
    pub previews_check: Handle<CheckBox<Msg>>,
    #[allow(dead_code)]
    pub include_pictures_check: Handle<CheckBox<Msg>>,
    pub status_label: Handle<Label>,
    pub export_button: Handle<Button<Msg>>,
    pub cancel_button: Handle<Button<Msg>>,
    pub format_index: usize,
    pub pictures_index: usize,
    pub include_example: bool,
    pub include_previews: bool,
    pub include_pictures: bool,
    pub picture_summary: String,
    pub output: String,
    pub last_error: String,
}

#[allow(clippy::too_many_arguments)]
fn show_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    format_index: usize,
    pictures_index: usize,
    include_example: bool,
    include_previews: bool,
    include_pictures: bool,
    picture_summary: &str,
    output: &str,
) -> GuiExportDialog {
    let width = 620;
    let height = 326;
    let format_index = format_index.min(GuiExportFormat::ALL.len() - 1);
    let pictures_index = pictures_index.min(GuiPictures::ALL.len() - 1);
    let mut form = ui
        .form()
        .caption("Export Interface")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::GuiExport(GuiExportMsg::Result(result)));
    form.add(
        Label::new(
            "Export the interface screens, pictures, schema and guide for your own client build.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(14, 12, width - 28, 30),
    );
    form.add(Label::new("&Format:").bounds(14, 50, 104, 14));
    let format_combo = form.add(
        ComboBox::new()
            .with_accessible_name("Format")
            .style(ComboStyle::DropDownList)
            .items(GuiExportFormat::ALL.iter().map(|format| format.label()))
            .with_selected(format_index)
            .bounds(126, 46, 300, 21)
            .on_change(|row| Msg::GuiExport(GuiExportMsg::Format(row.unwrap_or(0)))),
    );
    form.add(Label::new("&Pictures:").bounds(14, 80, 104, 14));
    let pictures_combo = form.add(
        ComboBox::new()
            .with_accessible_name("Pictures")
            .style(ComboStyle::DropDownList)
            .items(GuiPictures::ALL.iter().map(|pictures| pictures.label()))
            .with_selected(pictures_index)
            .bounds(126, 76, 300, 21)
            .on_change(|row| Msg::GuiExport(GuiExportMsg::Pictures(row.unwrap_or(0)))),
    );
    form.add(Label::new("&Output Folder:").bounds(14, 110, 104, 14));
    let output_edit = form.add(
        Edit::new(output)
            .with_accessible_name("Output folder")
            .bounds(126, 106, width - 126 - 14 - 96 - 8, 21)
            .on_change(|text| Msg::GuiExport(GuiExportMsg::Output(text))),
    );
    form.add(
        Button::new("&Browse\u{2026}")
            .bounds(width - 14 - 92, 105, 92, 23)
            .on_click(Msg::GuiExport(GuiExportMsg::Browse)),
    );
    let group = form.add(GroupBox::new("Page and Preview Options").bounds(14, 134, width - 28, 94));
    let example_check = form.ui().add(
        group,
        CheckBox::new("Include example page and guide")
            .checked(include_example)
            .with_hint("Write GUIDE.md and the example viewer page")
            .bounds(14, 20, width - 60, 17)
            .on_change(|checked| Msg::GuiExport(GuiExportMsg::Example(checked))),
    );
    let previews_check = form.ui().add(
        group,
        CheckBox::new("Include previews")
            .checked(include_previews)
            .with_hint("Write the screen previews used for design and comparison")
            .bounds(14, 39, width - 60, 17)
            .on_change(|checked| Msg::GuiExport(GuiExportMsg::Previews(checked))),
    );
    let include_pictures_check = form.ui().add(
        group,
        CheckBox::new(if picture_summary.is_empty() {
            "Include item, spell and NPC pictures".to_owned()
        } else {
            format!("Include item, spell and NPC pictures ({picture_summary})")
        })
        .checked(include_pictures)
        .with_hint("Write the sample item, spell, NPC and other picture_kind pictures used by the example data")
        .bounds(14, 58, width - 60, 17)
        .on_change(|checked| Msg::GuiExport(GuiExportMsg::IncludePictures(checked))),
    );
    let status_label = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 238, width - 28, 40),
    );
    let export_button = form.add(
        Button::new("&Export")
            .default(true)
            .bounds(width - 14 - 82 - 8 - 78, height - 37, 82, 23)
            .on_click(Msg::GuiExport(GuiExportMsg::Start)),
    );
    let cancel_button = form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 37, 78, 23),
    );
    form.ui().focus(output_edit);
    let output_end = form.ui()[output_edit].text().chars().count();
    form.ui()[output_edit].set_selection(output_end, output_end);
    let dialog = GuiExportDialog {
        form: form.id(),
        format_combo,
        pictures_combo,
        output_edit,
        example_check,
        previews_check,
        include_pictures_check,
        status_label,
        export_button,
        cancel_button,
        format_index,
        pictures_index,
        include_example,
        include_previews,
        include_pictures,
        picture_summary: picture_summary.to_owned(),
        output: output.trim().to_owned(),
        last_error: String::new(),
    };
    update_dialog(ui, &dialog);
    dialog
}

pub(crate) fn update_dialog(ui: &mut Ui<Msg>, dialog: &GuiExportDialog) {
    let has_output = !dialog.output.trim().is_empty();
    let output_text = dialog.output.trim().to_owned();
    ui[dialog.output_edit].set_hint(if output_text.is_empty() {
        "Output folder".to_owned()
    } else {
        output_text
    });
    if !ui.has_focus(dialog.output_edit) {
        let end = ui[dialog.output_edit].text().chars().count();
        ui[dialog.output_edit].set_selection(end, end);
    }
    if ui[dialog.format_combo].selected() != Some(dialog.format_index) {
        ui[dialog.format_combo].set_selected(Some(dialog.format_index));
    }
    if ui[dialog.pictures_combo].selected() != Some(dialog.pictures_index) {
        ui[dialog.pictures_combo].set_selected(Some(dialog.pictures_index));
    }
    if ui[dialog.example_check].is_checked() != dialog.include_example {
        ui[dialog.example_check].set_checked(dialog.include_example);
    }
    if ui[dialog.previews_check].is_checked() != dialog.include_previews {
        ui[dialog.previews_check].set_checked(dialog.include_previews);
    }
    if ui[dialog.include_pictures_check].is_checked() != dialog.include_pictures {
        ui[dialog.include_pictures_check].set_checked(dialog.include_pictures);
    }
    let picture_caption = if dialog.picture_summary.is_empty() {
        "Include item, spell and NPC pictures".to_owned()
    } else {
        format!(
            "Include item, spell and NPC pictures ({})",
            dialog.picture_summary
        )
    };
    if ui[dialog.include_pictures_check].caption() != picture_caption {
        ui[dialog.include_pictures_check].set_caption(picture_caption);
    }
    ui[dialog.export_button].set_enabled(has_output);
    ui[dialog.cancel_button].set_enabled(true);
    let format = GuiExportFormat::from_index(dialog.format_index);
    let pictures = GuiPictures::from_index(dialog.pictures_index);
    if !dialog.last_error.is_empty() {
        ui[dialog.status_label].set_caption(format!("Export failed: {}", dialog.last_error));
        ui[dialog.status_label].set_text_color(Some(TextColor::Role(ColorRole::ErrorText)));
        return;
    }
    ui[dialog.status_label].set_text_color(None);
    let file_text = match format {
        GuiExportFormat::Json => "gui.json",
        GuiExportFormat::Xml => "the gui/ XML folder",
    };
    let extras = if dialog.include_example {
        " with GUIDE.md and the example page"
    } else {
        ""
    };
    let previews = if dialog.include_previews {
        "including previews"
    } else {
        "without previews"
    };
    let pictures_extra = if dialog.include_pictures {
        " and the sample item, spell and NPC pictures"
    } else {
        ""
    };
    ui[dialog.status_label].set_caption(format!(
        "Writes {file_text} ({}){extras}, {previews}{pictures_extra}.",
        pictures.label().to_ascii_lowercase()
    ));
}

impl App {
    pub(crate) fn open_gui_export_dialog(&mut self, ui: &mut Ui<Msg>) {
        if self.gui_export_dialog.is_some() {
            return;
        }
        let committed = self.commit_focused_edit(ui);
        crate::editor::grid_ops::finish_pending_row(self, ui);
        if self.block_save_if_invalid(ui) || !committed {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            status::set_message(ui, self.status, "No project open");
            return;
        };
        let project_key = self
            .current_project_key
            .clone()
            .or_else(|| Some(Settings::project_key(&open.path)));
        let saved = project_key
            .as_deref()
            .map(|key| self.settings.gui_export_for(key))
            .unwrap_or_default();
        let output = if !saved.output.trim().is_empty() {
            saved.output.clone()
        } else {
            self.export_dialog_dir()
                .unwrap_or_else(|| open.path.join("build").to_string_lossy().into_owned())
        };
        let data = open.project.gui_data();
        let root = open.path.to_string_lossy().into_owned();
        let picture_summary = picture_option_summary(&open.project, &root, &data);
        let dialog = show_dialog(
            ui,
            self.form,
            saved.format,
            saved.pictures,
            saved.include_example,
            saved.include_previews,
            saved.include_pictures,
            &picture_summary,
            &output,
        );
        self.gui_export_dialog = Some(dialog);
        self.remember_gui_export(ui);
    }

    pub(crate) fn handle_gui_export_message(
        &mut self,
        ui: &mut Ui<Msg>,
        msg: GuiExportMsg,
    ) -> bool {
        match msg {
            GuiExportMsg::Format(row) => {
                if let Some(dialog) = self.gui_export_dialog.as_mut() {
                    dialog.format_index = row.min(GuiExportFormat::ALL.len() - 1);
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            GuiExportMsg::Pictures(row) => {
                if let Some(dialog) = self.gui_export_dialog.as_mut() {
                    dialog.pictures_index = row.min(GuiPictures::ALL.len() - 1);
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            GuiExportMsg::Example(checked) => {
                if let Some(dialog) = self.gui_export_dialog.as_mut() {
                    dialog.include_example = checked;
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            GuiExportMsg::Previews(checked) => {
                if let Some(dialog) = self.gui_export_dialog.as_mut() {
                    dialog.include_previews = checked;
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            GuiExportMsg::IncludePictures(checked) => {
                if let Some(dialog) = self.gui_export_dialog.as_mut() {
                    dialog.include_pictures = checked;
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            GuiExportMsg::Output(text) => {
                if let Some(dialog) = self.gui_export_dialog.as_mut() {
                    dialog.output = text;
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            GuiExportMsg::Browse => {
                self.open_folder_picker(ui, FolderTarget::GuiExportOutput);
                return true;
            }
            GuiExportMsg::Start => {
                self.start_gui_export(ui);
                return true;
            }
            GuiExportMsg::Result(result) => {
                if let Some(dialog) = self.gui_export_dialog.take() {
                    ui.close(dialog.form);
                    self.remember_gui_export(ui);
                }
                let _ = result;
                return true;
            }
        }
        self.remember_gui_export(ui);
        true
    }

    fn start_gui_export(&mut self, ui: &mut Ui<Msg>) {
        let Some(dialog) = self.gui_export_dialog.as_ref() else {
            return;
        };
        let mut options = GuiExportOptions {
            format: GuiExportFormat::from_index(dialog.format_index),
            pictures: GuiPictures::from_index(dialog.pictures_index),
            include_example: dialog.include_example,
            include_guide: dialog.include_example,
            include_previews: dialog.include_previews,
            all_sprites: false,
            include_pictures: dialog.include_pictures,
            ..GuiExportOptions::default()
        };
        let output = dialog.output.trim().to_owned();
        if output.is_empty() {
            if let Some(dialog) = self.gui_export_dialog.as_mut() {
                dialog.last_error = "Choose an output folder.".to_owned();
                update_dialog(ui, dialog);
            }
            return;
        }
        if let Some(open) = self.open.as_ref() {
            let root = open.path.to_string_lossy();
            if let Err(refusal) = check_project_output(&open.project, &root, &output) {
                let message = refusal.message().to_owned();
                if let Some(dialog) = self.gui_export_dialog.as_mut() {
                    dialog.last_error = message.clone();
                    update_dialog(ui, dialog);
                }
                status::set_message(ui, self.status, message);
                return;
            }
        }
        let bitmap_source = self.bitmaps.clone();
        let rendered = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let data = open.project.gui_data();
            let words = match project_texts(&open.project, &data) {
                Ok(words) => words,
                Err(error) => {
                    if let Some(dialog) = self.gui_export_dialog.as_mut() {
                        dialog.last_error = error.to_string();
                        update_dialog(ui, dialog);
                    }
                    status::set_message(ui, self.status, format!("Export failed: {error}"));
                    return;
                }
            };
            let mut images = SpriteImages::new();
            let root = open.path.to_string_lossy().into_owned();
            let mut needed: BTreeSet<(u32, u32)> = used_sprites(&data, options.all_sprites)
                .into_iter()
                .filter_map(|key| data.sprites.get(&key))
                .map(|sprite| (sprite.file, sprite.graphic))
                .collect();
            needed.extend(picture_sources(&data));
            if options.include_pictures {
                options.record_pictures = record_picture_values(&open.project);
                needed.extend(record_picture_sources(&data, &options.record_pictures));
            }
            options.preset = Some(open.project.manifest.preset.clone());
            for (file, graphic) in needed {
                let name = format!("gfx{file:03}");
                if let Ok(image) = open
                    .project
                    .gfx_load_image(&NativeFs, &root, &name, graphic)
                {
                    images.insert((file, graphic), image);
                }
            }
            let figure_source = bitmap_source
                .unwrap_or_else(|| AppBitmapSource::new(Arc::new(NativeFs), root.clone()));
            let figures = render_figures(&data, &figure_source);
            match render_gui_export_with_figures(&data, &words, &images, &figures, &options) {
                Ok(rendered) => rendered,
                Err(error) => {
                    if let Some(dialog) = self.gui_export_dialog.as_mut() {
                        dialog.last_error = error.to_string();
                        update_dialog(ui, dialog);
                    }
                    status::set_message(ui, self.status, format!("Export failed: {error}"));
                    return;
                }
            }
        };
        let folder = Path::new(&output);
        let outputs: Vec<OutputFile<'_>> = rendered
            .files
            .iter()
            .map(|(relative, bytes)| OutputFile::new(relative, bytes))
            .collect();
        if let Err(error) = write_output_files(&NativeFs, &output, &outputs) {
            let message = format!("Could not write to {}: {error}", folder.display());
            if let Some(dialog) = self.gui_export_dialog.as_mut() {
                dialog.last_error = message.clone();
                update_dialog(ui, dialog);
            }
            status::set_message(ui, self.status, message);
            return;
        }
        self.remember_gui_export(ui);
        let picture_files: Vec<&Vec<u8>> = rendered
            .files
            .iter()
            .filter(|(path, _)| path.starts_with("pictures/"))
            .map(|(_, bytes)| bytes)
            .collect();
        let picture_bytes: usize = picture_files.iter().map(|bytes| bytes.len()).sum();
        let picture_text = if picture_files.is_empty() {
            String::new()
        } else {
            format!(
                ", {} picture files ({})",
                picture_files.len(),
                file_size_label(picture_bytes)
            )
        };
        let message = format!(
            "Exported Interface to {} ({} screens, {} pictures, {} files{}{})",
            folder.display(),
            rendered.screens,
            rendered.sprites + rendered.model.pictures.len(),
            rendered.files.len(),
            picture_text,
            if rendered.missing_pictures > 0 {
                format!(", {} sprite(s) without pictures", rendered.missing_pictures)
            } else {
                String::new()
            }
        );
        self.log_output(ui, message.clone());
        status::set_message(ui, self.status, message);
        if let Some(dialog) = self.gui_export_dialog.take() {
            ui.close(dialog.form);
        }
    }

    pub(crate) fn remember_gui_export(&mut self, ui: &mut Ui<Msg>) {
        let Some(dialog) = self.gui_export_dialog.as_ref() else {
            return;
        };
        let Some(key) = self.current_project_key.clone().or_else(|| {
            self.open
                .as_ref()
                .map(|open| Settings::project_key(&open.path))
        }) else {
            return;
        };
        let settings = GuiExportSettings {
            format: dialog.format_index,
            pictures: dialog.pictures_index,
            include_example: dialog.include_example,
            include_previews: dialog.include_previews,
            include_pictures: dialog.include_pictures,
            output: dialog.output.clone(),
        };
        if self.settings.gui_export_for(&key) != settings {
            self.settings.set_gui_export(&key, settings);
            self.save_settings(ui);
        }
    }
}

fn picture_option_summary(project: &Project, root: &str, data: &GuiData) -> String {
    let records = record_picture_values(project);
    let mut images = SpriteImages::new();
    for (file, graphic) in record_picture_sources(data, &records) {
        let name = format!("gfx{file:03}");
        if let Ok(image) = project.gfx_load_image(&NativeFs, root, &name, graphic) {
            images.insert((file, graphic), image);
        }
    }
    match record_picture_stats(data, &records, &images, &FigureImages::new()) {
        Ok(stats) if stats.files > 0 => {
            format!("{} files, {}", stats.files, file_size_label(stats.bytes))
        }
        Ok(_) => "no picture files".to_owned(),
        Err(error) => format!("unavailable: {error}"),
    }
}

fn render_figures(data: &eostudio_core::gui::GuiData, source: &dyn BitmapSource) -> FigureImages {
    let mut out = FigureImages::new();
    for picture in picture_defs(data).values() {
        if picture.figure.is_none() {
            continue;
        }
        let Some(value) = picture.value.as_deref() else {
            continue;
        };
        if let Some(image) = render_figure_picture(picture, source) {
            out.insert(value.to_owned(), image);
        }
    }
    out
}

fn render_figure_picture(picture: &ExportPicture, source: &dyn BitmapSource) -> Option<Rgba8Image> {
    let figure = picture.figure.as_ref()?;
    let gender = if figure.gender == 0 {
        Gender::Male
    } else {
        Gender::Female
    };
    let appearance = Appearance {
        gender,
        skin: figure.skin,
        hair_style: figure.hair_style,
        hair_color: figure.hair_color,
    };
    let direction = Direction::from_u8(u8::try_from(figure.direction.clamp(0, 3)).ok()?)
        .unwrap_or(Direction::Down);
    let sprites = character_sprites(
        appearance,
        Equipment::none(),
        direction,
        CharacterAction::Stand,
        0,
        (0, 0),
        source,
    );
    let dst = sprites.first()?.dst;
    let scene = Scene {
        sprites,
        lines: Vec::new(),
        clear: Some([0, 0, 0]),
    };
    let image = rasterise(&scene, source, 68, 84, Camera::new(dst.0, dst.1, 1));
    let mut pixels = image.pixels;
    for pixel in pixels.as_chunks_mut::<4>().0 {
        if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
            pixel[3] = 0;
        }
    }
    Some(Rgba8Image {
        width: image.width,
        height: image.height,
        pixels,
    })
}
