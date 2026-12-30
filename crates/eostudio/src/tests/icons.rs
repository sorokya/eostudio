use super::harness::*;

use bevel::{Application, Canvas, Color, Font, FormId, Point, Rect, Ui, testing::Harness};

const FONT: &[u8] = include_bytes!("../../../../../bevel/assets/fonts/wine-ms-sans-serif.bvf");
const SHEET_COLS: usize = 4;
const SHEET_CELL_W: i32 = 208;
const SHEET_CELL_H: i32 = 88;

struct SheetApp {
    #[allow(dead_code)]
    form: FormId,
}

impl Application for SheetApp {
    type Message = ();

    fn init(ui: &mut Ui<()>) -> Self {
        ui.set_font(Font::from_bytes(FONT).expect("the bundled font is valid"));
        ui.set_theme(bevel::Theme::classic());
        let icon_count = eostudio::icons::Icon::ALL.len();
        let rows = icon_count.div_ceil(SHEET_COLS);
        let width = SHEET_COLS as i32 * SHEET_CELL_W;
        let height = rows as i32 * SHEET_CELL_H;
        let mut form = ui
            .form()
            .caption("EO Studio icons")
            .size(width, height + 28);
        let canvas = form.add(
            Canvas::new()
                .color(Color::rgb(0xd4d0c8))
                .bounds(0, 0, width, height),
        );
        let entries: Vec<_> = eostudio::icons::Icon::ALL
            .iter()
            .copied()
            .map(|icon| {
                (
                    icon,
                    eostudio::icons::image(icon),
                    eostudio::icons::disabled_image(icon),
                )
            })
            .collect();
        let form = form.id();
        ui[canvas].draw(move |drawing| {
            for (index, (icon, normal, disabled)) in entries.iter().enumerate() {
                let x = (index % SHEET_COLS) as i32 * SHEET_CELL_W + 6;
                let y = (index / SHEET_COLS) as i32 * SHEET_CELL_H + 4;
                drawing.text(
                    Point::new(x, y),
                    format!("{} ({})", icon.name(), icon.id()),
                    Color::rgb(0x202020),
                );
                // 1× normal and disabled side by side.
                drawing.image(Point::new(x, y + 20), normal);
                drawing.image(Point::new(x + 22, y + 20), disabled);
                // 4× normal and disabled, nearest-neighbour stretched.
                drawing.image_stretched(Rect::new(x + 48, y + 16, 64, 64), normal);
                drawing.image_stretched(Rect::new(x + 120, y + 16, 64, 64), disabled);
            }
        });
        Self { form }
    }

    fn update(&mut self, _message: (), _ui: &mut Ui<()>) {}
}

const SPEC_COLS: usize = 5;
const SPEC_CELL_W: i32 = 200;
const SPEC_CELL_H: i32 = 92;

struct SpecSheetApp {
    #[allow(dead_code)]
    form: FormId,
}

fn spec_bevel_image(mut image: eostudio_render::Rgba8, key_black: bool) -> bevel::Image {
    for pixel in image.pixels.as_chunks_mut::<4>().0 {
        if key_black && pixel[..3] == [0, 0, 0] {
            pixel.copy_from_slice(&[0, 0, 0, 0]);
        }
    }
    bevel::Image::from_rgba(image.width, image.height, image.pixels).expect("spec icon RGBA image")
}

impl Application for SpecSheetApp {
    type Message = ();

    fn init(ui: &mut Ui<()>) -> Self {
        ui.set_font(Font::from_bytes(FONT).expect("the bundled font is valid"));
        ui.set_theme(bevel::Theme::classic());
        let schema = eostudio_core::schema::presets::load_table(
            eostudio_core::schema::presets::DEFAULT_PRESET,
            "maps",
        )
        .expect("maps schema");
        let specs: Vec<(i32, String, bevel::Image, bevel::Image)> = (0..=36)
            .map(|value| {
                let raw = eostudio_render::map::spec_bitmap(&schema, value);
                let name = eostudio_render::map::spec_name(&schema, value);
                let live = spec_bevel_image(raw.clone(), false);
                let palette = spec_bevel_image(raw, true);
                (value, name, live, palette)
            })
            .collect();
        let rows = specs.len().div_ceil(SPEC_COLS);
        let width = SPEC_COLS as i32 * SPEC_CELL_W;
        let height = rows as i32 * SPEC_CELL_H;
        let mut form = ui
            .form()
            .caption("EO Studio spec icons")
            .size(width, height + 28);
        let canvas = form.add(
            Canvas::new()
                .color(Color::rgb(0xd4d0c8))
                .bounds(0, 0, width, height),
        );
        let form = form.id();
        ui[canvas].draw(move |drawing| {
            for (index, (value, name, live, palette)) in specs.iter().enumerate() {
                let x = (index % SPEC_COLS) as i32 * SPEC_CELL_W + 6;
                let y = (index / SPEC_COLS) as i32 * SPEC_CELL_H + 4;
                drawing.text(
                    Point::new(x, y),
                    format!("{value} {name}"),
                    Color::rgb(0x202020),
                );
                // Live spec marker at 2x on the classic grey panel: the
                // semi-opaque tile backing stays visible around the icon.
                drawing.image_stretched(Rect::new(x, y + 18, 128, 64), live);
                // Palette-grid thumbnail size (32x16) with the keyed black
                // corners turned transparent, as the palette draws it.
                drawing.image_stretched(Rect::new(x + 136, y + 34, 32, 16), palette);
            }
        });
        Self { form }
    }

    fn update(&mut self, _message: (), _ui: &mut Ui<()>) {}
}

#[test]
fn fb5_maps_spec_icons_contact_sheet() {
    let rows = 37usize.div_ceil(SPEC_COLS) as u32;
    let mut h = Harness::<SpecSheetApp>::new(
        SPEC_COLS as u32 * SPEC_CELL_W as u32,
        rows * SPEC_CELL_H as u32 + 28,
    )
    .expect("a GPU adapter");
    let image = h.render();
    let dir = review_dir();
    image
        .save_png(&dir.join("fb5-maps-spec-icons.png"))
        .expect("write the spec icon contact sheet");
}

#[test]
fn fb2_icons_contact_sheet() {
    let rows = eostudio::icons::Icon::ALL.len().div_ceil(SHEET_COLS) as u32;
    let mut h = Harness::<SheetApp>::new(
        SHEET_COLS as u32 * SHEET_CELL_W as u32,
        rows * SHEET_CELL_H as u32 + 28,
    )
    .expect("a GPU adapter");
    let image = h.render();
    let dir = review_dir();
    image
        .save_png(&dir.join("fb3-icons-sheet.png"))
        .expect("write the icon contact sheet");
}

#[test]
fn fb2_toolbar_map_and_record_screenshots() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("fb2-toolbar") else {
        eprintln!("skipping fb2 toolbar test: test data is missing");
        return;
    };
    let Some(map_key) = find_town_map(&project).or_else(|| find_map_with_ground(&project)) else {
        eprintln!("skipping fb2 toolbar test: no map in test data");
        return;
    };
    let doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let toolbar = h.app().toolbar;
    for &index in crate::shell::toolbar::MAP_BUTTONS
        .iter()
        .chain(crate::shell::toolbar::NAV_BUTTONS)
    {
        assert!(
            h.ui()[toolbar].is_button_visible(index),
            "map toolbar button {index} is visible on a map tab"
        );
    }
    for index in [
        crate::shell::toolbar::OPEN,
        crate::shell::toolbar::SAVE,
        crate::shell::toolbar::UNDO,
        crate::shell::toolbar::REDO,
    ] {
        assert!(
            h.ui()[toolbar].is_button_visible(index),
            "file/edit toolbar button {index} stays visible"
        );
    }
    // Tooltips carry the name and keyboard shortcut.
    for (index, name, shortcut) in [
        (crate::shell::toolbar::TOOL_BRUSH, "Brush", "(B)".to_owned()),
        (
            crate::shell::toolbar::TOOL_ERASER,
            "Eraser",
            "(E)".to_owned(),
        ),
        (crate::shell::toolbar::TOOL_FILL, "Fill", "(G)".to_owned()),
        (
            crate::shell::toolbar::TOOL_EYEDROPPER,
            "Eye Dropper",
            "(I)".to_owned(),
        ),
        (
            crate::shell::toolbar::TOOL_SELECT,
            "Select",
            "(S)".to_owned(),
        ),
        (
            crate::shell::toolbar::ZOOM_OUT,
            "Zoom out",
            format!("({})", crate::shortcuts::zoom_out()),
        ),
        (
            crate::shell::toolbar::ZOOM_IN,
            "Zoom in",
            format!("({})", crate::shortcuts::zoom_in()),
        ),
        (
            crate::shell::toolbar::ZOOM_ACTUAL,
            "Actual size",
            format!("({})", crate::shortcuts::zoom_actual()),
        ),
        (crate::shell::toolbar::BACK, "Back", "(Alt+Left)".to_owned()),
        (
            crate::shell::toolbar::FORWARD,
            "Forward",
            "(Alt+Right)".to_owned(),
        ),
    ] {
        let hint = h.ui()[toolbar].button_hint(index).unwrap_or("");
        assert!(
            hint.contains(name),
            "toolbar hint {index} names {name}: {hint}"
        );
        assert!(
            hint.contains(&shortcut),
            "toolbar hint {index} names shortcut {shortcut}: {hint}"
        );
    }
    assert!(h.ui()[toolbar].is_down(crate::shell::toolbar::TOOL_BRUSH));
    assert!(h.ui()[toolbar].is_down(crate::shell::toolbar::ANIMATE));
    assert!(h.ui()[toolbar].is_down(crate::shell::toolbar::OVERLAYS));
    let overlays_hint = h.ui()[toolbar]
        .button_hint(crate::shell::toolbar::OVERLAYS)
        .unwrap_or("");
    assert!(
        overlays_hint.contains("warp") && overlays_hint.contains("sign"),
        "Overlays tooltip names the editor markers it toggles: {overlays_hint}"
    );
    assert!(
        !overlays_hint.to_lowercase().contains("spawn"),
        "Overlays tooltip does not claim to toggle spawn entities: {overlays_hint}"
    );

    // Radio group tool selection and icon toggle state.
    click_toolbar_button(&mut h, crate::shell::toolbar::TOOL_SELECT);
    let _ = h.render();
    assert_eq!(
        m47_v1_map_doc(&h, &doc).expect("map open").edit.tool,
        crate::map_edit::tools::Tool::Select
    );
    assert!(h.ui()[toolbar].is_down(crate::shell::toolbar::TOOL_SELECT));
    assert!(!h.ui()[toolbar].is_down(crate::shell::toolbar::TOOL_BRUSH));
    click_toolbar_button(&mut h, crate::shell::toolbar::GRID);
    let _ = h.render();
    assert!(m47_v1_map_doc(&h, &doc).expect("map open").show_iso_grid);
    assert!(h.ui()[toolbar].is_down(crate::shell::toolbar::GRID));
    click_toolbar_button(&mut h, crate::shell::toolbar::GRID);
    let _ = h.render();
    assert!(!m47_v1_map_doc(&h, &doc).expect("map open").show_iso_grid);

    // Brush shape drop-down presets are in the main toolbar.
    click_toolbar_button_arrow(&mut h, crate::shell::toolbar::SHAPE);
    let items: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption)
        .collect();
    for expected in ["1×1", "2×2", "3×3", "5×5", "Custom Shape"] {
        assert!(
            items.iter().any(|caption| caption.starts_with(expected)),
            "brush shape menu has {expected}: {items:?}"
        );
    }
    let preset = items
        .iter()
        .position(|caption| caption.starts_with("2×2"))
        .expect("2×2 preset");
    for _ in 0..=preset {
        h.press_key(InputKey::Down, Modifiers::NONE);
    }
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        m47_v1_map_doc(&h, &doc)
            .expect("map open")
            .edit
            .shape
            .summary(),
        "2×2"
    );

    // Shared map editing choices: another map opens with the tool selected
    // on the first map, and switching tabs keeps it.
    let other_key = project
        .map_documents
        .keys()
        .find(|key| *key != &map_key)
        .cloned();
    if let Some(other_key) = other_key {
        let other_doc = m47_v1_open_map(&mut h, &other_key);
        let _ = h.render();
        assert_eq!(
            m47_v1_map_doc(&h, &other_doc).expect("other map").edit.tool,
            crate::map_edit::tools::Tool::Select
        );
        assert!(h.ui()[toolbar].is_down(crate::shell::toolbar::TOOL_SELECT));
        assert!(!h.ui()[toolbar].is_down(crate::shell::toolbar::TOOL_BRUSH));
        h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
        let _ = h.render();
        assert_eq!(
            m47_v1_map_doc(&h, &doc).expect("map open").edit.tool,
            crate::map_edit::tools::Tool::Select
        );
        assert!(h.ui()[toolbar].is_down(crate::shell::toolbar::TOOL_SELECT));
    }
    // Leave the map showing the default Brush radio for the review shot.
    click_toolbar_button(&mut h, crate::shell::toolbar::TOOL_BRUSH);
    let _ = h.render();
    save_app_screenshot(&mut h, "fb2-icons-toolbar-map.png");
    save_app_screenshot(&mut h, "fb2-icons2-toolbar.png");

    // Record tab: map controls hide, file/edit commands stay visible.
    let (table, key, _name) = first_record_with_name(&project);
    let _record_doc = m47_v1_open_record(&mut h, &table, &key);
    let _ = h.render();
    for &index in crate::shell::toolbar::MAP_BUTTONS {
        assert!(
            !h.ui()[toolbar].is_button_visible(index),
            "map toolbar button {index} is hidden on a record tab"
        );
    }
    for &index in crate::shell::toolbar::NAV_BUTTONS {
        assert!(
            h.ui()[toolbar].is_button_visible(index),
            "navigation toolbar button {index} stays visible on a record tab"
        );
    }
    for index in [
        crate::shell::toolbar::OPEN,
        crate::shell::toolbar::SAVE,
        crate::shell::toolbar::UNDO,
        crate::shell::toolbar::REDO,
    ] {
        assert!(h.ui()[toolbar].is_button_visible(index));
    }
    save_app_screenshot(&mut h, "fb2-icons-toolbar-record.png");
}

#[test]
fn r3_paint_tool_and_layer_icons_use_clear_paint_language() {
    use eostudio::icons::{Icon, image};
    let opaque = |icon: Icon, x: u32, y: u32| image(icon).pixel(x, y).a != 0;
    let has_color = |icon: Icon, color: [u8; 3]| {
        image(icon)
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] != 0 && p[..3] == color)
    };
    let color_pixels = |icon: Icon, color: [u8; 3]| -> Vec<(u32, u32)> {
        image(icon)
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, p)| p[3] != 0 && p[..3] == color)
            .map(|(index, _)| (index as u32 % 16, index as u32 / 16))
            .collect()
    };

    // Line is just a line with two endpoints, not another yellow pencil.
    assert!(
        !has_color(Icon::Line, [240, 200, 56]),
        "Line has no yellow pencil body"
    );
    assert!(opaque(Icon::Line, 13, 2), "Line has a top-right endpoint");
    assert!(opaque(Icon::Line, 2, 13), "Line has a bottom-left endpoint");

    // Pencil has a yellow body, a visible wood cone and a dark tip.
    assert!(
        has_color(Icon::Pencil, [240, 200, 56]),
        "Pencil body is yellow"
    );
    assert!(
        has_color(Icon::Pencil, [216, 176, 120]) || has_color(Icon::Pencil, [240, 216, 168]),
        "Pencil shows the wood part"
    );
    assert!(
        has_color(Icon::Pencil, [30, 30, 42]) && opaque(Icon::Pencil, 2, 14),
        "Pencil has a visible dark tip at the lower-left"
    );

    // Copy is two overlapping full-size pages, not tiny patches in the top
    // half; the main toolbar uses this same icon.
    let copy = image(Icon::Copy);
    let copy_coords: Vec<(u32, u32)> = copy
        .rgba()
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, p)| p[3] != 0)
        .map(|(index, _)| (index as u32 % 16, index as u32 / 16))
        .collect();
    let min_x = copy_coords.iter().map(|(x, _)| *x).min().unwrap();
    let max_x = copy_coords.iter().map(|(x, _)| *x).max().unwrap();
    let min_y = copy_coords.iter().map(|(_, y)| *y).min().unwrap();
    let max_y = copy_coords.iter().map(|(_, y)| *y).max().unwrap();
    assert!(
        max_x - min_x >= 10 && max_y - min_y >= 11,
        "Copy pages fill the icon: x {min_x}..={max_x}, y {min_y}..={max_y}"
    );
    assert!(
        copy_coords.iter().any(|(_, y)| *y == 12),
        "the front copy page reaches the lower part of the icon"
    );

    // Merge Down has a layer above and below with the arrow pointing down.
    let blue = [42, 92, 168];
    let arrow_row = |y: u32| {
        color_pixels(Icon::LayerMergeDown, blue)
            .iter()
            .filter(|(_, py)| *py == y)
            .count()
    };
    assert!(
        opaque(Icon::LayerMergeDown, 6, 2) && opaque(Icon::LayerMergeDown, 6, 13),
        "Merge Down has a layer above and a layer below"
    );
    assert!(
        arrow_row(5) == 2 && arrow_row(8) > arrow_row(11) && arrow_row(11) == 2,
        "Merge Down arrow points down between the layers: rows 5/8/11 = {}/{}/{}",
        arrow_row(5),
        arrow_row(8),
        arrow_row(11)
    );

    // Move: four thin arrows from one centre, with no filled body.
    let move_blue = color_pixels(Icon::Move, blue);
    assert!(
        move_blue.len() < 70,
        "Move has no filled body: {} blue pixels",
        move_blue.len()
    );
    assert!(
        opaque(Icon::Move, 7, 1)
            && opaque(Icon::Move, 7, 14)
            && opaque(Icon::Move, 1, 7)
            && opaque(Icon::Move, 14, 7),
        "Move arrows point in all four directions"
    );
    assert!(
        !opaque(Icon::Move, 3, 3),
        "Move center is not a filled block"
    );

    // Fit: a page/frame with four corner marks pointing outwards.
    assert!(
        opaque(Icon::Fit, 4, 4) && opaque(Icon::Fit, 11, 11) && opaque(Icon::Fit, 5, 5),
        "Fit has a central page/frame"
    );
    assert!(
        opaque(Icon::Fit, 0, 0)
            && opaque(Icon::Fit, 15, 0)
            && opaque(Icon::Fit, 0, 15)
            && opaque(Icon::Fit, 15, 15),
        "Fit has four outward corner marks"
    );

    // New Layer is a page with a bright-green plus at least 7x7 at its lower
    // right corner.
    let green = color_pixels(Icon::LayerAdd, [30, 196, 66]);
    assert!(!green.is_empty(), "Add Layer has a bright green plus");
    let gx0 = green.iter().map(|(x, _)| *x).min().unwrap();
    let gx1 = green.iter().map(|(x, _)| *x).max().unwrap();
    let gy0 = green.iter().map(|(_, y)| *y).min().unwrap();
    let gy1 = green.iter().map(|(_, y)| *y).max().unwrap();
    assert!(
        gx1 - gx0 + 1 >= 7 && gy1 - gy0 + 1 >= 7,
        "green plus is at least 7 px: x {gx0}..={gx1}, y {gy0}..={gy1}"
    );
    assert!(
        gx0 >= 7 && gy0 >= 6,
        "bright green plus sits at the page's lower right: ({gx0},{gy0})"
    );
    assert!(
        opaque(Icon::LayerAdd, 3, 2) && has_color(Icon::LayerAdd, [255, 255, 255]),
        "New Layer keeps its white page"
    );

    // Move up/down are plain arrows, not pages with arrows painted on them.
    assert!(
        !has_color(Icon::LayerUp, [255, 255, 255]),
        "Move Layer Up is a plain arrow"
    );
    assert!(
        !has_color(Icon::LayerDown, [255, 255, 255]),
        "Move Layer Down is a plain arrow"
    );
    // Flip icons are mirrored triangles around an axis.
    assert!(
        opaque(Icon::FlipHorizontal, 4, 4),
        "left triangle is filled"
    );
    assert!(
        opaque(Icon::FlipHorizontal, 11, 4),
        "right triangle is filled"
    );
    assert!(opaque(Icon::FlipHorizontal, 7, 1), "vertical axis is drawn");
    assert!(opaque(Icon::FlipVertical, 4, 4), "top triangle is filled");
    assert!(
        opaque(Icon::FlipVertical, 4, 11),
        "bottom triangle is filled"
    );
    assert!(opaque(Icon::FlipVertical, 1, 7), "horizontal axis is drawn");
}

const R3_ICON_STRIP: [eostudio::icons::Icon; 22] = [
    eostudio::icons::Icon::Select,
    eostudio::icons::Icon::Move,
    eostudio::icons::Icon::Pencil,
    eostudio::icons::Icon::Brush,
    eostudio::icons::Icon::Eraser,
    eostudio::icons::Icon::Fill,
    eostudio::icons::Icon::EyeDropper,
    eostudio::icons::Icon::Line,
    eostudio::icons::Icon::Rectangle,
    eostudio::icons::Icon::RectangleFilled,
    eostudio::icons::Icon::FlipHorizontal,
    eostudio::icons::Icon::FlipVertical,
    eostudio::icons::Icon::Fit,
    eostudio::icons::Icon::LayerAdd,
    eostudio::icons::Icon::Copy,
    eostudio::icons::Icon::Delete,
    eostudio::icons::Icon::LayerUp,
    eostudio::icons::Icon::LayerDown,
    eostudio::icons::Icon::LayerMergeDown,
    eostudio::icons::Icon::ZoomIn,
    eostudio::icons::Icon::ZoomOut,
    eostudio::icons::Icon::ZoomActual,
];

struct IconStrip400App {
    #[allow(dead_code)]
    form: FormId,
}

impl Application for IconStrip400App {
    type Message = ();

    fn init(ui: &mut Ui<()>) -> Self {
        ui.set_font(Font::from_bytes(FONT).expect("the bundled font is valid"));
        ui.set_theme(bevel::Theme::classic());
        const CELL_W: i32 = 78;
        const CELL_H: i32 = 92;
        let width = R3_ICON_STRIP.len() as i32 * CELL_W;
        let height = CELL_H;
        let mut form = ui
            .form()
            .caption("EO Studio Paint icons at 400%")
            .size(width, height + 28);
        let canvas = form.add(
            Canvas::new()
                .color(Color::rgb(0xd4d0c8))
                .bounds(0, 0, width, height),
        );
        let entries: Vec<_> = R3_ICON_STRIP
            .iter()
            .copied()
            .map(|icon| (icon, eostudio::icons::image(icon)))
            .collect();
        let form = form.id();
        ui[canvas].draw(move |drawing| {
            for (index, (icon, image)) in entries.iter().enumerate() {
                let x = index as i32 * CELL_W + 7;
                drawing.text(Point::new(x, 4), icon.name(), Color::rgb(0x202020));
                drawing.image_stretched(Rect::new(x, 22, 64, 64), image);
            }
        });
        Self { form }
    }

    fn update(&mut self, _message: (), _ui: &mut Ui<()>) {}
}

#[test]
fn r3_paint_icon_strip_at_400_percent() {
    let rows = 1u32;
    let mut h = Harness::<IconStrip400App>::new(R3_ICON_STRIP.len() as u32 * 78, rows * 92 + 28)
        .expect("a GPU adapter");
    let image = h.render();
    let dir = review_dir();
    image
        .save_png(&dir.join("r3-paint-icons-400.png"))
        .expect("write r3-paint-icons-400.png");
}

struct WalkabilityIconApp<const W: i32, const H: i32> {
    #[allow(dead_code)]
    form: FormId,
}

impl<const W: i32, const H: i32> Application for WalkabilityIconApp<W, H> {
    type Message = ();

    fn init(ui: &mut Ui<()>) -> Self {
        ui.set_font(Font::from_bytes(FONT).expect("the bundled font is valid"));
        ui.set_theme(bevel::Theme::classic());
        let mut form = ui.form().caption("Walkability footprint icon").size(W, H);
        let canvas = form.add(Canvas::new().color(Color::rgb(0xd4d0c8)).bounds(0, 0, W, H));
        let normal = eostudio::icons::image(eostudio::icons::Icon::Walkability);
        let disabled = eostudio::icons::disabled_image(eostudio::icons::Icon::Walkability);
        let form = form.id();
        ui[canvas].draw(move |drawing| {
            let ink = Color::rgb(0x202020);
            drawing.text(
                Point::new(32, 24),
                "Walkability footprint icon (same 16x16 art at 16x, 64x, 192x, plus disabled 64x)",
                ink,
            );
            let sizes = [16, 64, 192];
            let total: i32 = sizes.iter().sum::<i32>() + 3 * 56 + 64;
            let mut x = ((W - total) / 2).max(32);
            let y = ((H - 192) / 2).max(80);
            for size in sizes {
                drawing.image_stretched(Rect::new(x, y, size, size), &normal);
                drawing.text(Point::new(x, y + size + 10), format!("{size}x normal"), ink);
                x += size + 56;
            }
            drawing.image_stretched(Rect::new(x, y, 64, 64), &disabled);
            drawing.text(Point::new(x, y + 74), "64x disabled", ink);
        });
        Self { form }
    }

    fn update(&mut self, _message: (), _ui: &mut Ui<()>) {}
}

fn save_walkability_icon_shot<const W: i32, const H: i32>(name: &str) {
    let mut h =
        Harness::<WalkabilityIconApp<W, H>>::new(W as u32, H as u32).expect("a GPU adapter");
    let image = h.render();
    image
        .save_png(&review_dir().join(name))
        .unwrap_or_else(|error| panic!("save {name}: {error}"));
}

#[test]
fn r2_mappaint_walkability_icon_screenshots() {
    save_walkability_icon_shot::<1024, 768>("r2-mappaint2-icon-1024x768.png");
    save_walkability_icon_shot::<1920, 1080>("r2-mappaint2-icon-1920x1080.png");
}
#[test]
fn r7_map_spec_icons_on_grass_stone_and_wood_sheets() {
    let schema = eostudio_core::schema::presets::load_table(
        eostudio_core::schema::presets::DEFAULT_PRESET,
        "maps",
    )
    .expect("maps schema");
    let dir = review_dir();
    let _ = std::fs::create_dir_all(&dir);
    let grounds = [
        ("grass", [58, 140, 52], [88, 172, 68], [38, 106, 38]),
        ("stone", [142, 140, 134], [168, 165, 157], [112, 110, 104]),
        ("wood", [150, 96, 54], [188, 132, 78], [108, 62, 34]),
    ];
    for (scale, filename) in [
        (1u32, "r7-map-spec-icons-1x.png"),
        (3u32, "r7-map-spec-icons-3x.png"),
    ] {
        let icon_w = 64 * scale;
        let icon_h = 32 * scale;
        let cell_w = icon_w + 2 * scale;
        let cell_h = icon_h + 2 * scale;
        let cols = 8u32;
        let rows_per_ground = 37u32.div_ceil(cols);
        let width = cols * cell_w;
        let height = grounds.len() as u32 * rows_per_ground * cell_h;
        let mut sheet = vec![0u8; (width * height * 4) as usize];
        fn put(sheet: &mut [u8], width: u32, height: u32, x: u32, y: u32, rgb: [u8; 3]) {
            if x >= width || y >= height {
                return;
            }
            let at = ((y * width + x) * 4) as usize;
            sheet[at] = rgb[0];
            sheet[at + 1] = rgb[1];
            sheet[at + 2] = rgb[2];
            sheet[at + 3] = 255;
        }
        for (ground_index, (_, base, light, dark)) in grounds.iter().enumerate() {
            let ground_top = ground_index as u32 * rows_per_ground * cell_h;
            for value in 0..=36i32 {
                let col = value as u32 % cols;
                let row = value as u32 / cols;
                let cell_x = col * cell_w;
                let cell_y = ground_top + row * cell_h;
                for cy in 0..icon_h {
                    for cx in 0..icon_w {
                        let pattern = ((cx / scale) / 5 + (cy / scale) / 3) % 7;
                        let color = match pattern {
                            1 => *light,
                            4 => *dark,
                            6 => {
                                if ((cx / scale) + (cy / scale)) % 2 == 0 {
                                    *light
                                } else {
                                    *base
                                }
                            }
                            _ => *base,
                        };
                        put(
                            &mut sheet,
                            width,
                            height,
                            cell_x + scale + cx,
                            cell_y + scale + cy,
                            color,
                        );
                    }
                }
                let icon = eostudio_render::map::spec_bitmap(&schema, value);
                for sy in 0..icon.height {
                    for sx in 0..icon.width {
                        let Some(src) = icon.pixel(sx, sy) else {
                            continue;
                        };
                        if src[3] == 0 || src[..3] == [0, 0, 0] {
                            continue;
                        }
                        let dst_x = cell_x + scale + sx * scale;
                        let dst_y = cell_y + scale + sy * scale;
                        let at = ((dst_y * width + dst_x) * 4) as usize;
                        let alpha = u32::from(src[3]);
                        let inv = 255 - alpha;
                        let blend = |c: u8, b: u8| -> u8 {
                            ((u32::from(c) * alpha + u32::from(b) * inv) / 255) as u8
                        };
                        let rgb = [
                            blend(src[0], sheet[at]),
                            blend(src[1], sheet[at + 1]),
                            blend(src[2], sheet[at + 2]),
                        ];
                        for dy in 0..scale {
                            for dx in 0..scale {
                                put(&mut sheet, width, height, dst_x + dx, dst_y + dy, rgb);
                            }
                        }
                    }
                }
            }
        }
        let image =
            eostudio_egf::bitmap::Rgba8Image::new(width, height, sheet).expect("sheet image");
        let png = eostudio_egf::png::encode_png(&image).expect("encode sheet PNG");
        std::fs::write(dir.join(filename), png).expect("write sheet PNG");
    }
}

fn icon_luma(pixel: &[u8]) -> u32 {
    (299 * u32::from(pixel[0]) + 587 * u32::from(pixel[1]) + 114 * u32::from(pixel[2])) / 1000
}

fn icon_contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    fn luminance(c: [u8; 3]) -> f32 {
        fn channel(v: u8) -> f32 {
            let v = f32::from(v) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(c[0]) + 0.7152 * channel(c[1]) + 0.0722 * channel(c[2])
    }
    let la = luminance(a);
    let lb = luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Icons whose colours are kept as drawn on a dark face: status signs and the
/// small category pictures of game data.
fn icon_kept_on_dark(icon: eostudio::icons::Icon) -> bool {
    use eostudio::icons::Icon::*;
    matches!(
        icon,
        Error
            | Warning
            | Info
            | Items
            | Npcs
            | Spells
            | Classes
            | Shops
            | Inns
            | SkillMasters
            | Drops
            | Talk
            | Maps
            | Quests
            | Graphics
            | Strings
            | HelpPages
            | Schemas
            | Formulas
            | Default
    )
}

fn icon_is_pure_lines(light: &[u8]) -> bool {
    let chunks = light.as_chunks::<4>().0;
    let mut opaque = 0;
    for (index, pixel) in chunks.iter().enumerate() {
        if pixel[3] == 0 {
            continue;
        }
        opaque += 1;
        if icon_luma(pixel) >= 115 {
            return false;
        }
        let _ = index;
    }
    opaque > 0
}

fn icon_touches_outside(light: &[u8], x: usize, y: usize) -> bool {
    let chunks = light.as_chunks::<4>().0;
    for dy in -1i32..=1 {
        for dx in -1i32..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            if nx < 0 || ny < 0 || nx >= 16 || ny >= 16 {
                return true;
            }
            if chunks[ny as usize * 16 + nx as usize][3] == 0 {
                return true;
            }
        }
    }
    false
}

#[test]
fn icons_have_light_edge_variant_for_dark_faces() {
    use eostudio::icons::{Icon, disabled_image_for, image_for, image_list_for};
    let light_list = image_list_for(false);
    let dark_list = image_list_for(true);
    assert_eq!(light_list.len(), Icon::ALL.len());
    assert_eq!(dark_list.len(), Icon::ALL.len());
    const DARK_FACES: [[u8; 3]; 4] = [
        [0x3c, 0x3c, 0x3c],
        [0x2a, 0x2a, 0x2a],
        [0x34, 0x36, 0x3a],
        [0x32, 0x36, 0x3a],
    ];
    for &icon in Icon::ALL {
        let name = icon.name();
        let light = image_for(icon, false);
        let dark = image_for(icon, true);
        assert_eq!((dark.width(), dark.height()), (16, 16), "{name}");
        let light_px = light.rgba();
        let dark_px = dark.rgba();
        assert_eq!(light_px.len(), dark_px.len());
        let lchunks = light_px.as_chunks::<4>().0;
        let dchunks = dark_px.as_chunks::<4>().0;
        if icon_kept_on_dark(icon) {
            assert_eq!(light_px, dark_px, "{name} keeps its colors on a dark face");
        } else if icon_is_pure_lines(light_px) {
            for (index, (l, d)) in lchunks.iter().zip(dchunks.iter()).enumerate() {
                assert_eq!(l[3], d[3], "{name} keeps its silhouette");
                if l[3] == 0 {
                    continue;
                }
                assert_ne!(l, d, "{name} line pixel {index} becomes light");
                for face in DARK_FACES {
                    let ratio = icon_contrast([d[0], d[1], d[2]], face);
                    assert!(
                        ratio >= 3.0,
                        "{name} line pixel {index} is {ratio:.2}:1 on {face:?}: {d:?}"
                    );
                }
            }
        } else {
            for y in 0..16usize {
                for x in 0..16usize {
                    let index = y * 16 + x;
                    let l = lchunks[index];
                    let d = dchunks[index];
                    assert_eq!(l[3], d[3], "{name} keeps its silhouette at {x},{y}");
                    let touches = icon_touches_outside(light_px, x, y);
                    let dark_pixel = l[3] != 0 && icon_luma(&l) < 115;
                    if !touches {
                        assert_eq!(
                            l, d,
                            "{name} interior pixel at {x},{y} stays as drawn: {l:?} -> {d:?}"
                        );
                    } else if dark_pixel {
                        assert_ne!(l, d, "{name} dark outline pixel at {x},{y} lightens");
                        for face in DARK_FACES {
                            let ratio = icon_contrast([d[0], d[1], d[2]], face);
                            assert!(
                                ratio >= 3.0,
                                "{name} outline pixel at {x},{y} is {ratio:.2}:1 on {face:?}: {d:?}"
                            );
                        }
                    } else {
                        assert_eq!(
                            l, d,
                            "{name} non-dark edge pixel at {x},{y} stays as drawn: {l:?} -> {d:?}"
                        );
                    }
                }
            }
        }

        let disabled = disabled_image_for(icon, true);
        let disabled_px = disabled.rgba();
        assert_eq!((disabled.width(), disabled.height()), (16, 16));
        let mut gray: Option<[u8; 4]> = None;
        let mut max_disabled = 0.0f32;
        for p in disabled_px.as_chunks::<4>().0 {
            if p[3] == 0 {
                continue;
            }
            if let Some(first) = gray {
                assert_eq!(
                    *p, first,
                    "{name} disabled icon on dark is a flat gray, got {p:?} and {first:?}"
                );
            } else {
                gray = Some(*p);
            }
            let ratio = icon_contrast([p[0], p[1], p[2]], [0x3c, 0x3c, 0x3c]);
            max_disabled = max_disabled.max(ratio);
        }
        assert!(gray.is_some(), "{name} disabled icon is not empty");
        let mut max_enabled = 0.0f32;
        for p in dchunks.iter().filter(|p| p[3] != 0) {
            let ratio = icon_contrast([p[0], p[1], p[2]], [0x3c, 0x3c, 0x3c]);
            max_enabled = max_enabled.max(ratio);
        }
        assert!(
            max_disabled < 3.0 && max_disabled + 1.5 < max_enabled,
            "{name} disabled is weaker than enabled: disabled {max_disabled:.2}, enabled {max_enabled:.2}"
        );
    }
}

#[test]
fn client_view_glyphs_get_light_lines_on_dark() {
    use crate::gfx_paint_doc::{ClientGlyph, client_glyph_image};
    fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
        fn channel(v: u8) -> f32 {
            let v = f32::from(v) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        let lum =
            |c: [u8; 3]| 0.2126 * channel(c[0]) + 0.7152 * channel(c[1]) + 0.0722 * channel(c[2]);
        let (a, b) = (lum(a), lum(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    let glyphs = [
        ClientGlyph::Down,
        ClientGlyph::Left,
        ClientGlyph::Up,
        ClientGlyph::Right,
        ClientGlyph::Dice,
        ClientGlyph::EditOffsets,
    ];
    eostudio::icons::set_dark_face(false);
    let light: Vec<Vec<u8>> = glyphs
        .iter()
        .map(|glyph| client_glyph_image(*glyph).rgba().to_vec())
        .collect();
    eostudio::icons::set_dark_face(true);
    for (index, glyph) in glyphs.iter().enumerate() {
        let dark = client_glyph_image(*glyph);
        let dark_px = dark.rgba();
        let light_px = &light[index];
        assert_ne!(dark_px, light_px.as_slice(), "{glyph:?} changes on dark");
        let mut changed = 0;
        for (l, d) in light_px
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dark_px.as_chunks::<4>().0.iter())
        {
            if l == d {
                continue;
            }
            changed += 1;
            assert_eq!(l[3], d[3]);
            for face in [[0x3c, 0x3c, 0x3c], [0x34, 0x36, 0x3a], [0x32, 0x36, 0x3a]] {
                let ratio = contrast([d[0], d[1], d[2]], face);
                assert!(
                    ratio >= 3.0,
                    "{glyph:?} dark changed pixel is {ratio:.2}:1 on {face:?}: {d:?}"
                );
            }
        }
        assert!(changed > 0, "{glyph:?} has light-edge pixels on dark");
    }
    eostudio::icons::set_dark_face(false);
}
