//! Visual picture picker: choose an existing sprite with search, or cut a new
//! sprite out of one of the project's interface graphics with normal, hover
//! and pressed states.

use std::collections::BTreeMap;

use bevel::{
    BorderStyle, Button, Canvas, CheckBox, Color, ColorRole, ComboBox, Drawing, Edit, FormId,
    GroupBox, Handle, Image, ImageList, Label, ListItem, ListView, ListViewStyle, ModalResult,
    MouseButton, MouseKind, Point, Rect, ScrollBox, SpinEdit, Ui,
};
use eostudio_core::gui::{self, GuiData, GuiEdit, Rect as GuiRect, SpriteDef, Transparent};
use eostudio_core::project::Project;
use eostudio_render::BitmapSource;

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::gui_doc::{self, GuiFileChange, render};
use crate::msg::{GuiMsg, GuiPickerMode, Msg};
use crate::shell::status;

const DIALOG_WIDTH: i32 = 740;
const DIALOG_HEIGHT: i32 = 584;

#[derive(Debug, Clone)]
pub struct SpriteEntry {
    pub key: String,
    pub name: String,
    pub thumbnail: Option<Image>,
}

/// One open picture picker dialog.
pub struct GuiPicker {
    pub form: FormId,
    pub doc: DocKey,
    pub part: String,
    filter_edit: Handle<Edit<Msg>>,
    pub sprite_list: Handle<ListView<Msg>>,
    preview_canvas: Handle<Canvas<Msg>>,
    sheet_canvas: Handle<Canvas<Msg>>,
    file_combo: Handle<ComboBox<Msg>>,
    image_combo: Handle<ComboBox<Msg>>,
    state_buttons: [Handle<Button<Msg>>; 3],
    include_hover: Handle<CheckBox<Msg>>,
    include_pressed: Handle<CheckBox<Msg>>,
    rect_label: Handle<Label>,
    name_edit: Handle<Edit<Msg>>,
    resize_check: Handle<CheckBox<Msg>>,
    slice_spins: [Handle<SpinEdit<Msg>>; 4],
    slice_labels: [Handle<Label>; 4],
    resize_any: bool,
    slices: [i32; 4],
    edit_paint: Handle<Button<Msg>>,
    use_sprite: Handle<Button<Msg>>,
    cut_and_use: Handle<Button<Msg>>,
    pub entries: Vec<SpriteEntry>,
    pub visible: Vec<usize>,
    filter: String,
    pub(crate) selected: Option<usize>,
    sheet_files: Vec<String>,
    sheet_file_names: Vec<String>,
    sheet_file: usize,
    sheet_resources: Vec<u32>,
    sheet_image_index: usize,
    sheet_image_size: (u32, u32),
    sheet_bitmap: Option<Image>,
    pub rects: [GuiRect; 3],
    include: [bool; 3],
    active_state: usize,
    drag_start: Option<Point>,
    name: String,
    source: Option<AppBitmapSource>,
    sprite_preview: Option<Image>,
    current_sprite: Option<String>,
}

pub(crate) fn make_thumbnail(
    bitmap: &eostudio_render::Rgba8,
    rect: GuiRect,
    transparent: Transparent,
) -> Image {
    const SIZE: u32 = 48;
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];
    let [rx, ry, rw, rh] = rect;
    if rw <= 0 || rh <= 0 {
        return Image::from_rgba(SIZE, SIZE, rgba).expect("thumbnail");
    }
    let scale = (44.0 / rw as f64).min(44.0 / rh as f64).min(4.0);
    let dw = ((rw as f64 * scale).round() as u32).clamp(1, SIZE);
    let dh = ((rh as f64 * scale).round() as u32).clamp(1, SIZE);
    let ox = (SIZE - dw) / 2;
    let oy = (SIZE - dh) / 2;
    for y in 0..dh {
        for x in 0..dw {
            let sx = rx + (x as i32 * rw / dw as i32);
            let sy = ry + (y as i32 * rh / dh as i32);
            if sx < 0 || sy < 0 || sx as u32 >= bitmap.width || sy as u32 >= bitmap.height {
                continue;
            }
            let src = ((sy as u32 * bitmap.width + sx as u32) * 4) as usize;
            let Some(pixel) = bitmap.pixels.get(src..src + 4) else {
                continue;
            };
            if transparent == Transparent::Black && pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0
            {
                continue;
            }
            let dst = (((oy + y) * SIZE + (ox + x)) * 4) as usize;
            rgba[dst..dst + 4].copy_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    Image::from_rgba(SIZE, SIZE, rgba).expect("thumbnail")
}

fn sprite_entries(data: &GuiData, source: Option<&AppBitmapSource>) -> Vec<SpriteEntry> {
    let names = crate::display::gui_sprite_names(data);
    let mut entries: Vec<SpriteEntry> = data
        .sprites
        .values()
        .map(|sprite| SpriteEntry {
            key: sprite.key.clone(),
            name: names
                .get(&sprite.key)
                .cloned()
                .unwrap_or_else(|| crate::display::gui_sprite_name(data, &sprite.key)),
            thumbnail: None,
        })
        .collect();
    if let Some(source) = source {
        let mut sheets: BTreeMap<(u16, u32), Option<std::sync::Arc<eostudio_render::Rgba8>>> =
            BTreeMap::new();
        for entry in &mut entries {
            let Some(sprite) = data.sprites.get(&entry.key) else {
                continue;
            };
            let key = (sprite.file.min(u16::MAX as u32) as u16, sprite.graphic);
            let sheet = sheets
                .entry(key)
                .or_insert_with(|| source.pixels(eostudio_render::BitmapRef::new(key.0, key.1)));
            if let Some(bitmap) = sheet.as_deref() {
                entry.thumbnail = Some(make_thumbnail(bitmap, sprite.rect, sprite.transparent));
            }
        }
    }
    entries.sort_by_key(|entry| entry.name.to_lowercase());
    entries
}

fn current_sprite_rects(
    data: &GuiData,
    current: Option<&str>,
    file: &str,
    resource: u32,
    size: (u32, u32),
) -> ([GuiRect; 3], [bool; 3]) {
    let Some(sprite) = current.and_then(|key| data.sprites.get(key)) else {
        return (default_rects(size), [true, false, false]);
    };
    if format!("gfx{:03}", sprite.file) != file || sprite.graphic != resource {
        return (default_rects(size), [true, false, false]);
    }
    let normal = sprite.rect;
    let hover = sprite.states.get("hover").copied().unwrap_or(normal);
    let pressed = sprite.states.get("pressed").copied().unwrap_or(normal);
    let include = [true, hover != normal, pressed != normal];
    ([normal, hover, pressed], include)
}

fn sheet_files(project: &Project) -> Vec<String> {
    let mut files: Vec<String> = project
        .graphics
        .files
        .keys()
        .filter(|file| {
            eostudio_core::gfx_lib::is_interface_library(file) || file.as_str() <= "gfx002"
        })
        .cloned()
        .collect();
    if files.is_empty() {
        files = project.graphics.files.keys().cloned().collect();
    }
    files.sort();
    files
}

fn sheet_resources(project: &Project, file: &str) -> Vec<u32> {
    let Some(gfx) = project.graphics.files.get(file) else {
        return Vec::new();
    };
    let mut ids: Vec<u32> = gfx.bitmaps.keys().copied().collect();
    ids.sort_unstable();
    ids
}

fn load_sheet_image(
    _project: &Project,
    source: Option<&AppBitmapSource>,
    file: &str,
    resource: u32,
) -> Option<(Image, (u32, u32))> {
    let number = file.strip_prefix("gfx")?.parse::<u16>().ok()?;
    let bitmap = source?.pixels(eostudio_render::BitmapRef::new(number, resource))?;
    let image = Image::from_rgba(bitmap.width, bitmap.height, bitmap.pixels.clone()).ok()?;
    Some((image, (bitmap.width, bitmap.height)))
}

fn default_rects(size: (u32, u32)) -> [GuiRect; 3] {
    let w = size.0.min(90) as i32;
    let h = size.1.min(28) as i32;
    let normal = [0, 0, w.max(1), h.max(1)];
    let hover = if size.0 >= (w * 2) as u32 {
        [w, 0, w.max(1), h.max(1)]
    } else {
        normal
    };
    let pressed = if size.0 >= (w * 3) as u32 {
        [w * 2, 0, w.max(1), h.max(1)]
    } else {
        normal
    };
    [normal, hover, pressed]
}

/// Shows the modal picture picker.
pub fn show(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    source: Option<&AppBitmapSource>,
    doc: &DocKey,
    part: &str,
    current_sprite: Option<&str>,
) -> Option<GuiPicker> {
    source?;
    let data = project.gui_data();
    let entries = sprite_entries(&data, source);
    let files = sheet_files(project);
    let current_sprite_def = current_sprite.and_then(|key| data.sprites.get(key));
    let preferred_file = current_sprite_def.map(|sprite| format!("gfx{:03}", sprite.file));
    let default_file_index = preferred_file
        .as_deref()
        .and_then(|wanted| files.iter().position(|file| file == wanted))
        .or_else(|| files.iter().position(|file| file == "gfx002"))
        .or_else(|| files.iter().position(|file| file == "gfx001"))
        .unwrap_or(0);
    let pending_resources = files
        .get(default_file_index)
        .map(|file| sheet_resources(project, file))
        .unwrap_or_default();
    let default_resource_index = current_sprite_def
        .filter(|sprite| {
            Some(format!("gfx{:03}", sprite.file)) == files.get(default_file_index).cloned()
        })
        .and_then(|sprite| {
            pending_resources
                .iter()
                .position(|id| *id == sprite.graphic)
        })
        .unwrap_or(0);
    let initial_resource = pending_resources
        .get(default_resource_index)
        .copied()
        .unwrap_or(0);
    let (initial_image, initial_size) = files
        .get(default_file_index)
        .and_then(|file| load_sheet_image(project, source, file, initial_resource))
        .map_or((None, (1, 1)), |(image, size)| (Some(image), size));
    let initial_file = files.get(default_file_index).cloned().unwrap_or_default();
    let (rects, initial_include) = current_sprite_rects(
        &data,
        current_sprite,
        &initial_file,
        initial_resource,
        initial_size,
    );
    let current_name = current_sprite
        .map(|key| crate::display::gui_sprite_name(&data, key))
        .unwrap_or_else(|| "New Picture".to_owned());
    let current_slices = current_sprite
        .and_then(|key| data.sprites.get(key))
        .and_then(|sprite| sprite.slices);
    let initial_slices = current_slices.unwrap_or_else(|| {
        let rect = rects[0];
        let side = (rect[2] / 4).clamp(1, 8);
        let vertical = (rect[3] / 4).clamp(1, 8);
        [side, vertical, side, vertical]
    });
    let initial_resize_any = current_slices.is_some();

    let window_color = ui.scheme().window;
    let file_names: Vec<String> = files
        .iter()
        .map(|file| project.gfx_display_name(file).to_owned())
        .collect();
    let doc_key = doc.clone();
    let close_doc = doc.clone();
    let mut form = ui
        .form()
        .caption("Choose Picture")
        .client_size(DIALOG_WIDTH, DIALOG_HEIGHT)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(move |result| Msg::Gui(GuiMsg::PickerClosed(result)));
    form.add(
        Label::new("Pick an existing picture, or cut a new one from an interface graphic.")
            .show_accel_char(false)
            .bounds(14, 10, DIALOG_WIDTH - 28, 16),
    );

    let sprites_group = form.add(GroupBox::new("Existing Pictures").bounds(12, 32, 268, 506));
    let filter_edit = form.add_to(
        sprites_group,
        Edit::new("")
            .with_placeholder("Search pictures\u{2026}")
            .with_accessible_name("Search pictures")
            .bounds(8, 18, 252, 21)
            .on_change(|text| Msg::Gui(GuiMsg::PickerFilter(text))),
    );
    let sprite_list = form.add_to(
        sprites_group,
        ListView::new()
            .with_accessible_name("Pictures")
            .with_style(ListViewStyle::LargeIcon)
            .large_cell_size(
                crate::gfx_doc::GFX_SMALL_CELL_WIDTH,
                crate::gfx_doc::GFX_SMALL_CELL_HEIGHT,
            )
            .with_images(ImageList::new(48, 48))
            .row_select(true)
            .hide_selection(false)
            .show_header(false)
            .bounds(8, 44, 252, 378)
            .on_change(|row| Msg::Gui(GuiMsg::PickerSelect(row)))
            .on_activate(|_| {
                Msg::Gui(GuiMsg::PickerAccept {
                    mode: GuiPickerMode::Sprites,
                })
            }),
    );
    let preview_canvas = form.add_to(
        sprites_group,
        Canvas::new()
            .with_accessible_name("Selected picture preview")
            .color(window_color)
            .bounds(8, 428, 252, 68),
    );

    let cut_group = form.add(GroupBox::new("Cut from Graphic").bounds(290, 32, 438, 506));
    form.add_to(
        cut_group,
        Label::new("Graphic:")
            .show_accel_char(false)
            .bounds(8, 22, 50, 14),
    );
    let file_combo = form.add_to(
        cut_group,
        ComboBox::new()
            .with_accessible_name("Graphic library")
            .bounds(60, 18, 104, 21)
            .on_change(|row| Msg::Gui(GuiMsg::PickerSheetFile(row))),
    );
    form.add_to(
        cut_group,
        Label::new("Picture:")
            .show_accel_char(false)
            .bounds(172, 22, 50, 14),
    );
    let image_combo = form.add_to(
        cut_group,
        ComboBox::new()
            .with_accessible_name("Graphic picture")
            .bounds(224, 18, 204, 21)
            .on_change(|row| Msg::Gui(GuiMsg::PickerSheetImage(row))),
    );
    let sheet_scroll = form.add_to(
        cut_group,
        ScrollBox::new().fill_viewport(true).bounds(8, 46, 420, 274),
    );
    let sheet_canvas = form.add_to(
        sheet_scroll,
        Canvas::new()
            .with_accessible_name("Graphic sheet")
            .with_hint("Drag a rectangle to cut out the active state")
            .focusable(true)
            .color(window_color)
            .bounds(0, 0, 420, 274)
            .on_mouse(|event| Some(Msg::Gui(GuiMsg::PickerSheetMouse(event)))),
    );
    form.add_to(
        cut_group,
        Label::new("State:")
            .show_accel_char(false)
            .bounds(8, 330, 44, 14),
    );
    let state_buttons = [
        form.add_to(
            cut_group,
            Button::new("Normal")
                .with_accessible_name("Cut the normal state")
                .bounds(50, 326, 78, 23)
                .on_click(Msg::Gui(GuiMsg::PickerSheetState(0))),
        ),
        form.add_to(
            cut_group,
            Button::new("Hover")
                .with_accessible_name("Cut the hover state")
                .bounds(132, 326, 70, 23)
                .on_click(Msg::Gui(GuiMsg::PickerSheetState(1))),
        ),
        form.add_to(
            cut_group,
            Button::new("Pressed")
                .with_accessible_name("Cut the pressed state")
                .bounds(206, 326, 74, 23)
                .on_click(Msg::Gui(GuiMsg::PickerSheetState(2))),
        ),
    ];
    let include_hover = form.add_to(
        cut_group,
        CheckBox::new("Use a different picture for Hover")
            .bounds(8, 356, 300, 18)
            .on_change(|on| Msg::Gui(GuiMsg::PickerToggleState { state: 1, on })),
    );
    let include_pressed = form.add_to(
        cut_group,
        CheckBox::new("Use a different picture for Pressed")
            .bounds(8, 378, 300, 18)
            .on_change(|on| Msg::Gui(GuiMsg::PickerToggleState { state: 2, on })),
    );
    let rect_label = form.add_to(
        cut_group,
        Label::new("")
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(8, 392, 412, 15),
    );
    let resize_check = form.add_to(
        cut_group,
        CheckBox::new("&Resize to Any Size")
            .checked(initial_resize_any)
            .with_accessible_name("Resize the picture to any size with edge slices")
            .with_hint("Corners stay fixed; sides and center repeat when the frame is resized")
            .bounds(8, 408, 300, 18)
            .on_change(|on| Msg::Gui(GuiMsg::PickerResizeAny(on))),
    );
    let slice_names = ["Left:", "Top:", "Right:", "Bottom:"];
    let slice_positions = [(8, 42), (98, 132), (188, 226), (282, 330)];
    let mut slice_labels = Vec::new();
    let mut slice_spins = Vec::new();
    for index in 0..4 {
        let (label_x, spin_x) = slice_positions[index];
        let label = form.add_to(
            cut_group,
            Label::new(slice_names[index])
                .show_accel_char(false)
                .bounds(label_x, 434, spin_x - label_x - 2, 14),
        );
        let spin = form.add_to(
            cut_group,
            SpinEdit::new()
                .range(0, 4096)
                .with_value(initial_slices[index])
                .with_accessible_name(format!(
                    "{} slice size",
                    slice_names[index].trim_end_matches(':')
                ))
                .bounds(spin_x, 430, 48, 21)
                .on_change(move |value| Msg::Gui(GuiMsg::PickerSlice { index, value })),
        );
        slice_labels.push(label);
        slice_spins.push(spin);
    }
    let slice_labels: [Handle<Label>; 4] = slice_labels.try_into().expect("four slice labels");
    let slice_spins: [Handle<SpinEdit<Msg>>; 4] = slice_spins.try_into().expect("four slice spins");
    form.add_to(
        cut_group,
        Label::new("Name:")
            .show_accel_char(false)
            .bounds(8, 462, 40, 14),
    );
    let name_edit = form.add_to(
        cut_group,
        Edit::new(&current_name)
            .with_accessible_name("New picture name")
            .bounds(50, 458, 372, 21)
            .on_change(|text| Msg::Gui(GuiMsg::PickerName(text))),
    );

    let edit_paint = form.add(
        Button::new("Edit in Paint")
            .with_accessible_name("Edit the chosen graphic in Paint")
            .bounds(14, DIALOG_HEIGHT - 36, 108, 23)
            .on_click(Msg::Gui(GuiMsg::PickerEditPaint)),
    );
    let use_sprite = form.add(
        Button::new("Use Picture")
            .default(true)
            .with_accessible_name("Use the selected existing picture")
            .bounds(DIALOG_WIDTH - 300, DIALOG_HEIGHT - 36, 110, 23)
            .on_click(Msg::Gui(GuiMsg::PickerAccept {
                mode: GuiPickerMode::Sprites,
            })),
    );
    form.add(
        Button::new("Delete Picture")
            .with_accessible_name("Delete the selected picture")
            .bounds(128, DIALOG_HEIGHT - 36, 112, 23)
            .on_click(Msg::Gui(GuiMsg::DeleteCurrentSprite)),
    );
    let cut_and_use = form.add(
        Button::new("Cut and Use")
            .with_accessible_name("Cut the selected rectangle and use it")
            .bounds(DIALOG_WIDTH - 182, DIALOG_HEIGHT - 36, 100, 23)
            .on_click(Msg::Gui(GuiMsg::PickerAccept {
                mode: GuiPickerMode::Cut,
            })),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(DIALOG_WIDTH - 74, DIALOG_HEIGHT - 36, 60, 23),
    );
    let form_id = form.id();
    let _ = close_doc;

    let mut picker = GuiPicker {
        form: form_id,
        doc: doc_key,
        part: part.to_owned(),
        filter_edit,
        sprite_list,
        preview_canvas,
        sheet_canvas,
        file_combo,
        image_combo,
        state_buttons,
        include_hover,
        include_pressed,
        rect_label,
        name_edit,
        resize_check,
        slice_spins,
        slice_labels,
        resize_any: initial_resize_any,
        slices: initial_slices,
        edit_paint,
        use_sprite,
        cut_and_use,
        entries,
        visible: Vec::new(),
        filter: String::new(),
        selected: None,
        sheet_files: files,
        sheet_file_names: file_names,
        sheet_file: default_file_index,
        sheet_resources: pending_resources,
        sheet_image_index: default_resource_index,
        sheet_image_size: initial_size,
        sheet_bitmap: initial_image,
        rects,
        include: initial_include,
        active_state: 0,
        drag_start: None,
        name: current_name,
        source: source.cloned(),
        sprite_preview: None,
        current_sprite: current_sprite.map(str::to_owned),
    };
    if let Some(current) = current_sprite
        && let Some(index) = picker.entries.iter().position(|entry| entry.key == current)
    {
        picker.filter = String::new();
        refresh(&mut picker, ui, &data);
        picker.selected = picker.visible.iter().position(|visible| *visible == index);
    }
    refresh(&mut picker, ui, &data);
    ui.focus(filter_edit);
    Some(picker)
}

fn refresh(picker: &mut GuiPicker, ui: &mut Ui<Msg>, data: &GuiData) {
    let query = picker.filter.trim().to_lowercase();
    picker.visible = picker
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            query.is_empty()
                || entry.name.to_lowercase().contains(&query)
                || entry.key.to_lowercase().contains(&query)
        })
        .map(|(index, _)| index)
        .collect();
    let blank = Image::from_rgba(48, 48, vec![0u8; 48 * 48 * 4]).expect("blank thumbnail");
    let captions: Vec<String> = picker
        .visible
        .iter()
        .map(|&index| {
            crate::gfx_doc::large_icon_caption(
                ui,
                &picker.entries[index].name,
                crate::gfx_doc::GFX_SMALL_CELL_WIDTH,
            )
        })
        .collect();
    let mut images = ImageList::new(48, 48);
    let items: Vec<ListItem> = picker
        .visible
        .iter()
        .zip(captions)
        .map(|(&index, caption)| {
            let entry = &picker.entries[index];
            let image_index = images.push(entry.thumbnail.clone().unwrap_or_else(|| blank.clone()));
            ListItem::new(caption).image(image_index)
        })
        .collect();
    ui[picker.sprite_list].set_images(images);
    ui[picker.sprite_list].set_items(items);
    if picker
        .selected
        .is_none_or(|row| row >= picker.visible.len())
    {
        picker.selected = (!picker.visible.is_empty()).then_some(0);
    }
    ui[picker.sprite_list].set_selected(picker.selected);
    ui[picker.use_sprite].set_enabled(picker.selected.is_some());
    // Sprite preview.
    let preview = picker.selected.and_then(|row| {
        let index = *picker.visible.get(row)?;
        let key = &picker.entries.get(index)?.key;
        let source = picker.source.as_ref()?;
        render::sprite_image(data, source, key, None)
    });
    picker.sprite_preview = preview.clone();
    let scheme = ui.scheme().clone();
    let width = 252;
    ui[picker.preview_canvas].draw(move |d: &mut Drawing| {
        d.fill_rect(Rect::new(0, 0, width, 68), scheme.window);
        if let Some(image) = &preview {
            let (w, h) = (image.width() as i32, image.height() as i32);
            if w > 0 && h > 0 {
                let scale = ((width - 8) as f64 / w as f64)
                    .min(60.0 / h as f64)
                    .clamp(0.05, 2.0);
                let dw = ((w as f64 * scale) as i32).max(1);
                let dh = ((h as f64 * scale) as i32).max(1);
                let x = (width - dw) / 2;
                let y = (68 - dh) / 2;
                d.image_stretched(Rect::new(x, y, dw, dh), image);
            }
        } else {
            d.text(Point::new(8, 6), "No picture selected", scheme.gray_text);
        }
    });

    // Sheet controls.
    ui[picker.file_combo].set_items(picker.sheet_file_names.clone());
    ui[picker.file_combo].set_selected(Some(picker.sheet_file));
    let image_names: Vec<String> = picker
        .sheet_resources
        .iter()
        .enumerate()
        .map(|(index, id)| {
            // Prefer a sprite name that uses this sheet piece.
            picker
                .entries
                .iter()
                .find(|entry| {
                    data.sprites.get(&entry.key).is_some_and(|sprite| {
                        picker
                            .sheet_files
                            .get(picker.sheet_file)
                            .is_some_and(|file| {
                                Some(format!("gfx{:03}", sprite.file)) == Some(file.clone())
                                    && sprite.graphic == *id
                            })
                    })
                })
                .map(|entry| entry.name.clone())
                .unwrap_or_else(|| format!("Picture {}", index + 1))
        })
        .collect();
    ui[picker.image_combo].set_items(image_names);
    ui[picker.image_combo].set_selected(Some(
        picker
            .sheet_image_index
            .min(picker.sheet_resources.len().saturating_sub(1)),
    ));
    for (index, handle) in picker.state_buttons.iter().enumerate() {
        ui[*handle].set_checked(picker.active_state == index);
    }
    ui[picker.include_hover].set_checked(picker.include[1]);
    ui[picker.include_pressed].set_checked(picker.include[2]);
    if ui[picker.name_edit].text() != picker.name {
        ui[picker.name_edit].set_text(picker.name.clone());
    }
    ui[picker.resize_check].set_checked(picker.resize_any);
    for index in 0..4 {
        if ui[picker.slice_spins[index]].value() != picker.slices[index] {
            ui[picker.slice_spins[index]].set_value(picker.slices[index]);
        }
        ui[picker.slice_spins[index]].set_enabled(picker.resize_any);
        ui[picker.slice_labels[index]].set_enabled(picker.resize_any);
    }
    let rect = picker.rects[picker.active_state];
    let state_label = match picker.active_state {
        1 => "Hover",
        2 => "Pressed",
        _ => "Normal",
    };
    ui[picker.rect_label].set_caption(format!(
        "{state_label}: {} x {} at {}, {} on a {} x {} graphic",
        rect[2], rect[3], rect[0], rect[1], picker.sheet_image_size.0, picker.sheet_image_size.1
    ));
    // Sheet canvas.
    let (w, h) = picker.sheet_image_size;
    ui[picker.sheet_canvas].set_bounds(0, 0, w as i32, h as i32);
    let bitmap = picker.sheet_bitmap.clone();
    let rects = picker.rects;
    let active = picker.active_state;
    let include = picker.include;
    let scheme2 = ui.scheme().clone();
    ui[picker.sheet_canvas].draw(move |d: &mut Drawing| {
        d.fill_rect(Rect::new(0, 0, w as i32, h as i32), scheme2.window);
        if let Some(image) = &bitmap {
            d.image(Point::new(0, 0), image);
        }
        let colors = [
            Color::rgb(0x008000),
            Color::rgb(0xc08000),
            Color::rgb(0xc00000),
        ];
        for state in 0..3 {
            if state != 0 && !include[state] && state != active {
                continue;
            }
            let r = rects[state];
            let color = colors[state];
            let rect = Rect::new(r[0], r[1], r[2], r[3]);
            d.frame_rect(rect, color);
            if state == active {
                d.frame_rect(
                    Rect::new(rect.x - 1, rect.y - 1, rect.width + 2, rect.height + 2),
                    color,
                );
            }
        }
    });
    let available = data
        .screens
        .values()
        .flat_map(|screen| screen.elements.iter())
        .any(|element| {
            element.sprite.as_deref().is_some_and(|key| {
                picker
                    .selected
                    .and_then(|row| picker.visible.get(row))
                    .and_then(|index| picker.entries.get(*index))
                    .is_some_and(|entry| entry.key == key)
            })
        });
    let _ = available;
    ui[picker.edit_paint]
        .set_enabled(sheet_edit_target(picker, data).is_some() || picker.selected.is_some());
    ui[picker.cut_and_use].set_enabled(picker.sheet_bitmap.is_some());
    let _ = &mut picker.filter_edit;
}

fn sheet_edit_target(picker: &GuiPicker, data: &GuiData) -> Option<(String, u32)> {
    let file = picker.sheet_files.get(picker.sheet_file)?;
    let resource = *picker.sheet_resources.get(picker.sheet_image_index)?;
    file.strip_prefix("gfx")?.parse::<u16>().ok()?;
    let _ = data;
    Some((file.clone(), resource))
}

fn selected_sprite_key(picker: &GuiPicker) -> Option<String> {
    let row = picker.selected?;
    let index = *picker.visible.get(row)?;
    picker.entries.get(index).map(|entry| entry.key.clone())
}

fn unique_sprite_key(data: &GuiData, name: &str) -> String {
    let mut stem = name
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect::<String>();
    while stem.contains("--") {
        stem = stem.replace("--", "-");
    }
    let stem = stem.trim_matches('-').to_owned();
    let base = format!("custom.{}", if stem.is_empty() { "picture" } else { &stem });
    if !data.sprites.contains_key(&base) {
        return base;
    }
    let mut index = 2;
    loop {
        let candidate = format!("{base}-{index}");
        if !data.sprites.contains_key(&candidate) {
            return candidate;
        }
        index += 1;
    }
}

fn apply_picker_result(app: &mut App, ui: &mut Ui<Msg>, picker: &GuiPicker, mode: GuiPickerMode) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let key = picker.doc.clone();
    let Some(screen_key) = (match &key {
        DocKey::GuiScreen(screen) => Some(screen.clone()),
        _ => None,
    }) else {
        return;
    };
    let part = picker.part.clone();
    match mode {
        GuiPickerMode::Sprites => {
            let Some(sprite_key) = selected_sprite_key(picker) else {
                status::set_message(ui, app.status, "Choose a picture first");
                return;
            };
            let edit = GuiEdit::ChangeField {
                screen: screen_key,
                element: part,
                value: gui::ElementField::Sprite(Some(sprite_key)),
            };
            if let Err(error) = gui_doc::apply_gui_edits(
                app,
                ui,
                &key,
                "Change Picture",
                vec![edit],
                Vec::new(),
                false,
            ) {
                status::set_message(ui, app.status, error);
            }
        }
        GuiPickerMode::Cut => {
            let data = project.gui_data();
            let Some(file) = picker.sheet_files.get(picker.sheet_file).cloned() else {
                return;
            };
            let Some(&resource) = picker.sheet_resources.get(picker.sheet_image_index) else {
                return;
            };
            let Some(number) = file
                .strip_prefix("gfx")
                .and_then(|rest| rest.parse::<u32>().ok())
            else {
                return;
            };
            let rect = picker.rects[0];
            if rect[2] <= 0 || rect[3] <= 0 {
                status::set_message(ui, app.status, "Drag a rectangle on the graphic first");
                return;
            }
            let key_name = unique_sprite_key(&data, &picker.name);
            let mut states = std::collections::BTreeMap::new();
            if picker.include[1] && picker.rects[1] != rect {
                states.insert("hover".to_owned(), picker.rects[1]);
            }
            if picker.include[2] && picker.rects[2] != rect {
                states.insert("pressed".to_owned(), picker.rects[2]);
            }
            let sprite = SpriteDef {
                key: key_name.clone(),
                name: if picker.name.trim().is_empty() {
                    "Custom picture".to_owned()
                } else {
                    picker.name.trim().to_owned()
                },
                file: number,
                graphic: resource,
                rect,
                transparent: Transparent::None,
                states,
                frames: None,
                slices: picker.resize_any.then_some(picker.slices),
                accept: Vec::new(),
            };
            let result = app.edit_project(|project, _refs| -> Result<Vec<GuiFileChange>, String> {
                let before_sprites = project.gui.file_toml("sprites.toml");
                let before_screen = project.gui.file_toml(&format!("screens/{screen_key}.toml"));
                let mut data = project.gui_data();
                data.sprites.insert(key_name.clone(), sprite);
                let edit = GuiEdit::ChangeField {
                    screen: screen_key.clone(),
                    element: part.clone(),
                    value: gui::ElementField::Sprite(Some(key_name.clone())),
                };
                gui::apply_edit(
                    &mut data,
                    gui::builtin_for_preset(&project.manifest.preset),
                    edit,
                )
                .map_err(|error| error.to_string())?;
                let after_sprites =
                    gui::write::write_sprites(&data.sprites.values().cloned().collect::<Vec<_>>());
                let after_screen = data
                    .screens
                    .get(&screen_key)
                    .map(gui::write::write_screen)
                    .ok_or_else(|| "Screen disappeared".to_owned())?;
                project
                    .set_gui_file("sprites.toml", &after_sprites)
                    .map_err(|error| error.to_string())?;
                project
                    .set_gui_file(&format!("screens/{screen_key}.toml"), &after_screen)
                    .map_err(|error| error.to_string())?;
                Ok(vec![
                    GuiFileChange {
                        relative: "sprites.toml".to_owned(),
                        before: before_sprites,
                        after: Some(after_sprites),
                    },
                    GuiFileChange {
                        relative: format!("screens/{screen_key}.toml"),
                        before: before_screen,
                        after: Some(after_screen),
                    },
                ])
            });
            match result {
                Some(Ok(files)) => {
                    gui_doc::record_history_and_refresh(
                        app,
                        ui,
                        &key,
                        "Cut New Picture",
                        files,
                        false,
                    );
                }
                Some(Err(error)) => status::set_message(ui, app.status, error),
                None => {}
            }
        }
    }
}

fn edit_in_paint(app: &mut App, ui: &mut Ui<Msg>, picker: &GuiPicker) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let data = project.gui_data();
    let target =
        if let Some(key) = selected_sprite_key(picker).filter(|_| picker.selected.is_some()) {
            data.sprites
                .get(&key)
                .map(|sprite| (sprite.file, sprite.graphic))
        } else if let Some((file, resource)) = sheet_edit_target(picker, &data) {
            file.strip_prefix("gfx")
                .and_then(|rest| rest.parse::<u32>().ok())
                .map(|number| (number, resource))
        } else {
            None
        };
    let Some((number, resource)) = target else {
        status::set_message(ui, app.status, "Choose a picture to edit first");
        return;
    };
    let file = format!("gfx{number:03}");
    if let Some(picker) = app.gui_picker.take() {
        ui.close(picker.form);
    }
    let entry = eostudio_core::gfx_lib::entry_id_for_resource(&file, resource).unwrap_or(resource);
    app.open_gfx_paint(ui, &file, entry, Some(resource), None);
}

pub(crate) fn handle_message(app: &mut App, ui: &mut Ui<Msg>, message: GuiMsg) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let data = project.gui_data();
    match message {
        GuiMsg::PickerAccept { mode } => {
            if let Some(picker) = app.gui_picker.as_ref()
                && mode == GuiPickerMode::Cut
                && picker.resize_any
            {
                let rect = picker.rects[0];
                let [left, top, right, bottom] = picker.slices;
                if left + right > rect[2].max(1) || top + bottom > rect[3].max(1) {
                    status::set_message(
                        ui,
                        app.status,
                        "The edge slices must fit inside the cut picture",
                    );
                    return;
                }
            }
            let Some(picker) = app.gui_picker.take() else {
                return;
            };
            apply_picker_result(app, ui, &picker, mode);
            ui.close(picker.form);
            return;
        }
        GuiMsg::PickerEditPaint => {
            let Some(picker) = app.gui_picker.take() else {
                return;
            };
            edit_in_paint(app, ui, &picker);
            return;
        }
        GuiMsg::PickerClosed(result) => {
            if let Some(picker) = app.gui_picker.take() {
                ui.close(picker.form);
            }
            let _ = result;
            return;
        }
        _ => {}
    }
    let Some(picker) = app.gui_picker.as_mut() else {
        return;
    };
    match message {
        GuiMsg::PickerFilter(text) => {
            picker.filter = text;
            refresh(picker, ui, &data);
        }
        GuiMsg::PickerSelect(row) => {
            picker.selected = row.filter(|row| *row < picker.visible.len());
            refresh(picker, ui, &data);
        }
        GuiMsg::PickerSheetFile(index) => {
            if let Some(index) = index.filter(|index| *index < picker.sheet_files.len()) {
                picker.sheet_file = index;
                picker.sheet_resources = sheet_resources(&project, &picker.sheet_files[index]);
                picker.sheet_image_index = 0;
                let file = picker.sheet_files[index].clone();
                let resource = picker.sheet_resources.first().copied().unwrap_or(0);
                let loaded = load_sheet_image(&project, picker.source.as_ref(), &file, resource);
                if let Some((image, size)) = loaded {
                    picker.sheet_bitmap = Some(image);
                    picker.sheet_image_size = size;
                    let (rects, include) = current_sprite_rects(
                        &data,
                        picker.current_sprite.as_deref(),
                        &file,
                        resource,
                        size,
                    );
                    picker.rects = rects;
                    picker.include = include;
                } else {
                    picker.sheet_bitmap = None;
                    picker.sheet_image_size = (1, 1);
                }
            }
            refresh(picker, ui, &data);
        }
        GuiMsg::PickerSheetImage(index) => {
            if let Some(index) = index.filter(|index| *index < picker.sheet_resources.len()) {
                picker.sheet_image_index = index;
                let file = picker
                    .sheet_files
                    .get(picker.sheet_file)
                    .cloned()
                    .unwrap_or_default();
                let resource = picker.sheet_resources[index];
                let loaded = load_sheet_image(&project, picker.source.as_ref(), &file, resource);
                if let Some((image, size)) = loaded {
                    picker.sheet_bitmap = Some(image);
                    picker.sheet_image_size = size;
                    let (rects, include) = current_sprite_rects(
                        &data,
                        picker.current_sprite.as_deref(),
                        &file,
                        resource,
                        size,
                    );
                    picker.rects = rects;
                    picker.include = include;
                } else {
                    picker.sheet_bitmap = None;
                    picker.sheet_image_size = (1, 1);
                }
            }
            refresh(picker, ui, &data);
        }
        GuiMsg::PickerSheetState(state) => {
            picker.active_state = state.min(2);
            refresh(picker, ui, &data);
        }
        GuiMsg::PickerToggleState { state, on } => {
            if state == 1 || state == 2 {
                picker.include[state] = on;
                if on && picker.rects[state] == picker.rects[0] {
                    let rect = picker.rects[0];
                    let next_x = rect[0] + rect[2] + 2;
                    if next_x + rect[2] <= picker.sheet_image_size.0 as i32 {
                        picker.rects[state] = [next_x, rect[1], rect[2], rect[3]];
                    }
                }
            }
            refresh(picker, ui, &data);
        }
        #[cfg(test)]
        GuiMsg::PickerRect(rect) => {
            picker.rects[picker.active_state] = [rect.x, rect.y, rect.width, rect.height];
            refresh(picker, ui, &data);
        }
        GuiMsg::PickerSheetMouse(event) => {
            handle_sheet_mouse(picker, event);
            refresh(picker, ui, &data);
        }
        GuiMsg::PickerResizeAny(on) => {
            picker.resize_any = on;
            refresh(picker, ui, &data);
        }
        GuiMsg::PickerSlice { index, value } => {
            if index < 4 {
                picker.slices[index] = value.max(0);
            }
            refresh(picker, ui, &data);
        }
        GuiMsg::PickerName(text) => {
            picker.name = text;
            // Do not reset the edit text while the user types.
            let rect = picker.rects[picker.active_state];
            let state_label = match picker.active_state {
                1 => "Hover",
                2 => "Pressed",
                _ => "Normal",
            };
            ui[picker.rect_label].set_caption(format!(
                "{state_label}: {} x {} at {}, {} on a {} x {} graphic",
                rect[2],
                rect[3],
                rect[0],
                rect[1],
                picker.sheet_image_size.0,
                picker.sheet_image_size.1
            ));
        }
        _ => {}
    }
}

fn handle_sheet_mouse(picker: &mut GuiPicker, event: bevel::MouseEvent) {
    match event.kind {
        MouseKind::Down(MouseButton::Left) => {
            picker.drag_start = Some(event.position);
            let start = clamp_sheet_point(picker, event.position);
            picker.rects[picker.active_state] = [start.0, start.1, 1, 1];
            if picker.active_state > 0 {
                picker.include[picker.active_state] = true;
            }
        }
        MouseKind::Move => {
            if let Some(start) = picker.drag_start {
                let end = clamp_sheet_point(picker, event.position);
                let _ = start;
                let anchor = picker
                    .rects
                    .get(picker.active_state)
                    .copied()
                    .unwrap_or([0, 0, 1, 1]);
                let x0 = anchor[0].min(end.0);
                let y0 = anchor[1].min(end.1);
                let x1 = anchor[0].max(end.0);
                let y1 = anchor[1].max(end.1);
                picker.rects[picker.active_state] = [x0, y0, (x1 - x0).max(1), (y1 - y0).max(1)];
            }
        }
        MouseKind::Up(_) => {
            picker.drag_start = None;
        }
        _ => {}
    }
}

fn clamp_sheet_point(picker: &GuiPicker, point: Point) -> (i32, i32) {
    let max_x = (picker.sheet_image_size.0.saturating_sub(1)) as i32;
    let max_y = (picker.sheet_image_size.1.saturating_sub(1)) as i32;
    (point.x.clamp(0, max_x), point.y.clamp(0, max_y))
}
