use super::harness::*;

use bevel::{Button, KeyEvent, Modifiers, MouseButtons, MouseEvent, MouseKind, Point};
use eostudio_core::project::NativeFs;
use eostudio_egf::bitmap::Rgba8Image;
use eostudio_egf::png::decode_png;
use eostudio_render::Camera;

use crate::gfx_paint_doc::GfxPaintDocument;
use crate::msg::{MenuMsg, PaintAction, PaintMsg, PaintTool};

fn paint_doc<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a GfxPaintDocument {
    let index = doc_index(h, doc);
    h.app().documents[index]
        .paint
        .as_ref()
        .expect("paint document")
}

fn mouse(kind: MouseKind, point: Point) -> MouseEvent {
    let buttons = MouseButtons {
        left: matches!(kind, MouseKind::Down(bevel::MouseButton::Left))
            || matches!(kind, MouseKind::Move),
        ..MouseButtons::default()
    };
    MouseEvent {
        kind,
        position: point,
        buttons,
        modifiers: Modifiers::NONE,
        clicks: 1,
    }
}

fn send_mouse(h: &mut Harness<App>, doc: &DocKey, kind: MouseKind, point: Point) {
    h.send(Msg::Paint(PaintMsg::Mouse {
        doc: doc.clone(),
        event: mouse(kind, point),
    }));
}

fn key_event(key: bevel::Key) -> KeyEvent {
    KeyEvent::press(key, Modifiers::NONE)
}

fn project_image(h: &Harness<App>, file: &str, resource: u32) -> Rgba8Image {
    let open = h.app().open.as_ref().expect("open project");
    let root = open.path.to_string_lossy().into_owned();
    open.project
        .gfx_load_image(&NativeFs, &root, file, resource)
        .expect("project bitmap")
}

fn project_png(h: &Harness<App>, file: &str, resource: u32) -> Vec<u8> {
    let open = h.app().open.as_ref().expect("open project");
    let root = open.path.to_string_lossy().into_owned();
    open.project
        .gfx_png_bytes(&NativeFs, &root, file, resource)
        .expect("project PNG")
}

fn pixel(image: &Rgba8Image, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * image.width + x) * 4) as usize;
    [
        image.pixels[at],
        image.pixels[at + 1],
        image.pixels[at + 2],
        image.pixels[at + 3],
    ]
}

fn raster_preview(h: &mut Harness<App>, key: &DocKey) -> Vec<u8> {
    let preview = paint_doc(h, key).preview;
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let scene = h.ui()[preview].renderer().scene().clone();
    eostudio_render::rasterise(&scene, &source, 220, 200, Camera::identity()).pixels
}

#[test]
fn w3_paint_opens_from_graphics_library_button() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("w3-paint-open-library") else {
        eprintln!("skipping w3_paint_opens_from_graphics_library_button: test data is missing");
        return;
    };
    let library = DocKey::Gfx("gfx024".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(library.clone())));
    let _ = h.render();
    let row = paint_library_entry_row(&h, &library, 1);
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: library.clone(),
        row,
    }));
    let _ = h.render();
    let paint_button = h
        .find::<Button<Msg>>("Paint\u{2026}")
        .expect("Paint button on the graphics library");
    h.click_widget(paint_button);
    let _ = h.render();
    let _ = h.render();

    let paint_key = DocKey::GfxPaint {
        file: "gfx024".to_owned(),
        id: 1,
    };
    let title = document_title(
        h.app().open.as_ref().map(|open| open.project.as_ref()),
        &paint_key,
    );
    assert!(title.ends_with("Paint"), "plain paint title: {title}");
    assert!(!title.contains('#'), "title has no raw ids: {title}");
    let index = doc_index(&h, &paint_key);
    assert!(h.app().documents[index].paint.is_some());
    let paint = paint_doc(&h, &paint_key);
    assert_eq!(
        paint.layers.len(),
        3,
        "effect entry has three layer bitmaps"
    );
    assert_eq!(
        paint
            .layers
            .iter()
            .map(|layer| layer.caption.as_str())
            .collect::<Vec<_>>(),
        vec!["Base", "Blend", "Solid"]
    );
    assert!(h.find::<Canvas<Msg>>("Paint Canvas").is_some());
    assert!(h.find::<Canvas<Msg>>("Colour Palette").is_some());
    assert!(h.find::<Canvas<Msg>>("Layers").is_some());
    assert!(h.find::<Canvas<Msg>>("Composite Preview").is_some());
}

fn paint_library_entry_row(h: &Harness<App>, library: &DocKey, entry_id: u32) -> usize {
    let index = doc_index(h, library);
    let gfx = h.app().documents[index]
        .gfx
        .as_ref()
        .expect("graphics library");
    let entry_index = gfx
        .entries
        .iter()
        .position(|entry| entry.id == entry_id)
        .expect("graphics entry");
    gfx.visible
        .iter()
        .position(|visible| *visible == entry_index)
        .expect("visible entry row")
}

#[test]
fn w3_paint_opens_from_sheet_frame_and_edits_its_resource() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("w3-paint-open-sheet") else {
        eprintln!(
            "skipping w3_paint_opens_from_sheet_frame_and_edits_its_resource: test data is missing"
        );
        return;
    };
    let sheet = DocKey::GfxSheet {
        file: "gfx024".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(sheet.clone())));
    let _ = h.render();
    let (frame, cell) = {
        let index = doc_index(&h, &sheet);
        let sheet_doc = h.app().documents[index].sheet.as_ref().expect("sheet");
        (sheet_doc.frames[1].clone(), sheet_doc.cell_rects[1])
    };
    assert_eq!(frame.resource, 101);
    h.send(Msg::Gfx(GfxMsg::SheetClick {
        doc: sheet.clone(),
        point: Point::new(cell.0 + cell.2 / 2, cell.1 + cell.3 / 2),
        toggle: false,
        range: false,
    }));
    let _ = h.render();
    let paint_button = h
        .find::<Button<Msg>>("Paint\u{2026}")
        .expect("Paint button on the sheet document");
    h.click_widget(paint_button);
    let _ = h.render();
    let _ = h.render();

    let paint_key = DocKey::GfxPaint {
        file: "gfx024".to_owned(),
        id: 1,
    };
    let paint = paint_doc(&h, &paint_key);
    assert_eq!(paint.layers[paint.selected].resource, 101);
    assert_eq!(
        paint.focus,
        Some((101, frame.rect)),
        "the sheet frame rectangle is outlined on the canvas"
    );
    let zoom = paint.zoom as i32;
    let (x, y) = (frame.rect.x + 50, frame.rect.y + 20);
    let local = Point::new(x as i32 * zoom + zoom / 2, y as i32 * zoom + zoom / 2);
    send_mouse(
        &mut h,
        &paint_key,
        MouseKind::Down(bevel::MouseButton::Left),
        local,
    );
    send_mouse(
        &mut h,
        &paint_key,
        MouseKind::Up(bevel::MouseButton::Left),
        local,
    );
    let _ = h.render();
    let edited = project_image(&h, "gfx024", 101);
    assert_eq!(pixel(&edited, x, y), [255, 0, 0, 255]);
    assert!(
        h.app().documents[doc_index(&h, &paint_key)].dirty,
        "editing a sheet frame from Paint marks the paint tab dirty"
    );
}

#[test]
fn w3_paint_stroke_undo_save_preview_layers_and_reopen() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("w3-paint-stroke") else {
        eprintln!(
            "skipping w3_paint_stroke_undo_save_preview_layers_and_reopen: test data is missing"
        );
        return;
    };
    let library = DocKey::Gfx("gfx024".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(library.clone())));
    let _ = h.render();
    let row = paint_library_entry_row(&h, &library, 1);
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: library.clone(),
        row,
    }));
    let _ = h.render();
    let paint_button = h
        .find::<Button<Msg>>("Paint\u{2026}")
        .expect("Paint button");
    h.click_widget(paint_button);
    let _ = h.render();
    let _ = h.render();
    let key = DocKey::GfxPaint {
        file: "gfx024".to_owned(),
        id: 1,
    };
    let original_image = project_image(&h, "gfx024", 101);
    let original_png = project_png(&h, "gfx024", 101);
    let zoom = paint_doc(&h, &key).zoom as i32;
    let before_preview = raster_preview(&mut h, &key);

    let point = |x: u32, y: u32| Point::new(x as i32 * zoom + zoom / 2, y as i32 * zoom + zoom / 2);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        point(10, 10),
    );
    send_mouse(&mut h, &key, MouseKind::Move, point(15, 10));
    let _ = h.render();
    assert_ne!(
        raster_preview(&mut h, &key),
        before_preview,
        "the in-game preview refreshes live while dragging a stroke"
    );
    assert!(
        !h.app().documents[doc_index(&h, &key)].dirty,
        "the stroke is still one uncommitted action while dragging"
    );
    send_mouse(&mut h, &key, MouseKind::Move, point(20, 10));
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        point(20, 10),
    );
    let _ = h.render();

    let painted = project_image(&h, "gfx024", 101);
    for x in 10..=20 {
        assert_eq!(pixel(&painted, x, 10), [255, 0, 0, 255], "stroke pixel {x}");
    }
    assert!(
        h.app().documents[doc_index(&h, &key)].dirty,
        "painting marks the paint document dirty"
    );
    let panel_id = key.panel_id();
    let dock = h.app().dock;
    assert_eq!(h.ui()[dock].is_panel_dirty(&panel_id), Some(true));
    assert_eq!(h.app().documents[doc_index(&h, &key)].undo.len(), 1);
    let after_preview = raster_preview(&mut h, &key);
    assert_ne!(
        before_preview, after_preview,
        "the in-game preview updates after painting"
    );

    // Undo restores the exact original bitmap and clears the dirty marker.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(project_image(&h, "gfx024", 101), original_image);
    assert_eq!(project_png(&h, "gfx024", 101), original_png);
    assert!(!h.app().documents[doc_index(&h, &key)].dirty);
    assert_eq!(h.ui()[dock].is_panel_dirty(&panel_id), Some(false));
    assert_eq!(raster_preview(&mut h, &key), before_preview);

    // Redo brings the stroke back as one step.
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(project_image(&h, "gfx024", 101), painted);
    assert!(h.app().documents[doc_index(&h, &key)].dirty);

    // Layer visibility toggles hide the layer in the composite and preview.
    h.send(Msg::Paint(PaintMsg::LayerClick {
        doc: key.clone(),
        point: Point::new(8, 10),
    }));
    let _ = h.render();
    assert!(!paint_doc(&h, &key).layers[0].visible);
    let preview = paint_doc(&h, &key).preview;
    let preview_scene = h.ui()[preview].renderer().scene();
    assert!(
        preview_scene
            .sprites
            .iter()
            .all(|sprite| !(sprite.src.gfx == 24 && sprite.src.id == 101)),
        "hidden layer is omitted from the in-game preview"
    );
    h.send(Msg::Paint(PaintMsg::LayerClick {
        doc: key.clone(),
        point: Point::new(8, 10),
    }));
    let _ = h.render();
    assert!(paint_doc(&h, &key).layers[0].visible);

    // Saving writes the exact PNG bytes; reopening the project decodes the
    // same pixels and format.
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert!(!h.app().documents[doc_index(&h, &key)].dirty);
    let root = h
        .app()
        .open
        .as_ref()
        .expect("open project")
        .path
        .to_string_lossy()
        .into_owned();
    let saved_bytes = fs::read(format!("{root}/gfx/gfx024/101.png")).expect("saved PNG file");
    assert_eq!(saved_bytes, project_png(&h, "gfx024", 101));
    let reopened = Project::load(&NativeFs, &root).expect("reload saved project");
    assert_eq!(
        reopened
            .gfx_png_bytes(&NativeFs, &root, "gfx024", 101)
            .expect("reloaded PNG"),
        saved_bytes
    );
    let reopened_image = reopened
        .gfx_load_image(&NativeFs, &root, "gfx024", 101)
        .expect("reloaded bitmap");
    assert_eq!(reopened_image, painted);
    assert_eq!(decode_png(&saved_bytes).expect("decode saved PNG"), painted);
}

#[test]
fn w3_paint_palette_tools_hex_eyedropper_clear_and_eraser() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("w3-paint-tools") else {
        eprintln!(
            "skipping w3_paint_palette_tools_hex_eyedropper_clear_and_eraser: test data is missing"
        );
        return;
    };
    let key = DocKey::GfxPaint {
        file: "gfx025".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(key.clone())));
    let _ = h.render();
    let _ = h.render();
    let original = project_image(&h, "gfx025", 101);
    let zoom = paint_doc(&h, &key).zoom as i32;
    let point = |x: u32, y: u32| Point::new(x as i32 * zoom + zoom / 2, y as i32 * zoom + zoom / 2);

    // Click the green palette swatch (index 10 in row 0).
    h.send(Msg::Paint(PaintMsg::PaletteMouse {
        doc: key.clone(),
        event: mouse(
            MouseKind::Down(bevel::MouseButton::Left),
            Point::new(159, 9),
        ),
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).color, [0, 255, 0]);
    let hex = paint_doc(&h, &key).hex_edit;
    assert_eq!(h.ui()[hex].text(), "#00ff00");

    // Pick the Brush tool button, set size 3 and paint a 3x3 stamp.
    let brush_button = paint_doc(&h, &key)
        .buttons
        .tools
        .iter()
        .find(|(tool, _)| *tool == PaintTool::Brush)
        .map(|(_, handle)| *handle)
        .expect("Brush button");
    h.click_widget(brush_button);
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).tool, PaintTool::Brush);
    h.send(Msg::Paint(PaintMsg::BrushSize {
        doc: key.clone(),
        size: 3,
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).brush_size, 3);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        point(5, 5),
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        point(5, 5),
    );
    let _ = h.render();
    let painted = project_image(&h, "gfx025", 101);
    for y in 4..=6 {
        for x in 4..=6 {
            assert_eq!(
                pixel(&painted, x, y),
                [0, 255, 0, 255],
                "brush pixel ({x},{y})"
            );
        }
    }

    // Hex entry changes the current colour; the eyedropper picks green back.
    h.send(Msg::Paint(PaintMsg::HexChanged {
        doc: key.clone(),
        text: "#0000ff".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).color, [0, 0, 255]);
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::EyeDropper,
    }));
    let _ = h.render();
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        point(5, 5),
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        point(5, 5),
    );
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).color, [0, 255, 0]);
    let hex = paint_doc(&h, &key).hex_edit;
    assert_eq!(h.ui()[hex].text(), "#00ff00");

    // Keyboard shortcuts select tools and change zoom.
    h.send(Msg::Paint(PaintMsg::Key {
        doc: key.clone(),
        event: key_event(bevel::Key::Char('e')),
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).tool, PaintTool::Eraser);
    let before_zoom = paint_doc(&h, &key).zoom;
    h.send(Msg::Paint(PaintMsg::Key {
        doc: key.clone(),
        event: key_event(bevel::Key::Char('+')),
    }));
    let _ = h.render();
    assert!(paint_doc(&h, &key).zoom > before_zoom);

    // Eraser writes the transparent colour key; undo restores the green stamp.
    let zoom = paint_doc(&h, &key).zoom as i32;
    let local = Point::new(5 * zoom + zoom / 2, 5 * zoom + zoom / 2);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        local,
    );
    send_mouse(&mut h, &key, MouseKind::Up(bevel::MouseButton::Left), local);
    let _ = h.render();
    let erased = project_image(&h, "gfx025", 101);
    assert_eq!(pixel(&erased, 5, 5), [0, 0, 0, 255]);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(project_image(&h, "gfx025", 101), painted);

    // Clear Layer is one undoable step that empties the layer to the key.
    h.send(Msg::Paint(PaintMsg::Action {
        doc: key.clone(),
        action: PaintAction::ClearLayer,
    }));
    let _ = h.render();
    let cleared = project_image(&h, "gfx025", 101);
    assert!(
        cleared
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel == [0, 0, 0, 255]),
        "cleared layer is transparent key pixels"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(project_image(&h, "gfx025", 101), painted);

    // Reverting all edits returns the original bitmap.
    let undo_len = h.app().documents[doc_index(&h, &key)].undo.cursor();
    for _ in 0..undo_len {
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
    }
    assert_eq!(project_image(&h, "gfx025", 101), original);
}

#[test]
fn w3_paint_layout_fits_1024_and_1920_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping w3_paint_layout_fits: server test data is missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping w3_paint_layout_fits: client test data is missing");
        return;
    };
    let temp = TempDir::new("w3-paint-layout");
    let project_dir = temp.path.join("project");
    import_test_project_with_client(&server, &client, &project_dir);
    for (width, height, label) in [(1024u32, 768u32, "1024"), (1920, 1080, "1920")] {
        let config = temp.path.join(format!("config-{label}"));
        fs::create_dir_all(&config).expect("create config");
        let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        let deadline = Instant::now() + Duration::from_secs(60);
        while h.app().open.is_none() {
            assert!(Instant::now() < deadline, "project load timed out");
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        let form = h.app().form;
        h.ui().set_form_size(form, width as i32, height as i32);
        let _ = h.render();

        let key = DocKey::GfxPaint {
            file: "gfx021".to_owned(),
            id: 7,
        };
        h.send(Msg::Document(DocumentMsg::Open(key.clone())));
        let _ = h.render();
        let _ = h.render();
        let zoom = paint_doc(&h, &key).zoom as i32;
        let local = Point::new(4 * zoom + zoom / 2, 4 * zoom + zoom / 2);
        send_mouse(
            &mut h,
            &key,
            MouseKind::Down(bevel::MouseButton::Left),
            local,
        );
        send_mouse(
            &mut h,
            &key,
            MouseKind::Move,
            Point::new(local.x + zoom, local.y),
        );
        send_mouse(
            &mut h,
            &key,
            MouseKind::Up(bevel::MouseButton::Left),
            Point::new(local.x + zoom, local.y),
        );
        let _ = h.render();

        let paint = paint_doc(&h, &key);
        let handles = [
            h.widget_rect(paint.preview),
            h.widget_rect(paint.layers_scroll),
            h.widget_rect(paint.composite_canvas),
            h.widget_rect(paint.palette_canvas),
            h.widget_rect(paint.current_swatch),
            h.widget_rect(paint.hex_edit),
            h.widget_rect(paint.more_button),
            h.widget_rect(paint.canvas),
        ];
        let mut rects = Vec::new();
        for (index, rect) in handles.into_iter().enumerate() {
            let rect = rect.unwrap_or_else(|| panic!("widget {index} laid out at {label}"));
            assert!(rect.width > 0 && rect.height > 0, "widget {index} visible");
            assert!(
                rect.x >= 0
                    && rect.y >= 0
                    && rect.x + rect.width <= width as i32
                    && rect.y + rect.height <= height as i32,
                "widget {index} stays inside {label}: {rect:?}"
            );
            rects.push(rect);
        }
        // Side-panel widgets are stacked without overlapping each other.
        let side = &rects[0..7];
        for (i, a) in side.iter().enumerate() {
            for b in side.iter().skip(i + 1) {
                let overlaps = a.x < b.x + b.width
                    && b.x < a.x + a.width
                    && a.y < b.y + b.height
                    && b.y < a.y + a.height;
                assert!(
                    !overlaps,
                    "side widgets {i} overlap at {label}: {a:?} {b:?}"
                );
            }
        }
        assert!(
            paint.zoom >= 2,
            "small sprite is enlarged by the initial fit"
        );
        save_app_screenshot(&mut h, &format!("w3-paint-goat-{label}.png"));
        drop(h);
        drop(hooks);
    }
}
