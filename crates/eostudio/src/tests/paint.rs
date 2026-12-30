use super::harness::*;

use bevel::{Button, KeyEvent, Modifiers, MouseButtons, MouseEvent, MouseKind, Point};
use eostudio_core::edit::GfxSnapshot;
use eostudio_core::project::NativeFs;
use eostudio_egf::bitmap::Rgba8Image;
use eostudio_egf::png::{decode_png, encode_png};

use crate::gfx_paint_doc::GfxPaintDocument;
use crate::msg::{
    CommandMsg, DocumentMsg, GfxMsg, MenuMsg, Msg, PaintAction, PaintLayerAction, PaintMsg,
    PaintTool,
};

fn paint_doc<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a GfxPaintDocument {
    let index = doc_index(h, doc);
    h.app().documents[index]
        .paint
        .as_ref()
        .expect("paint document")
}

fn mouse_with(
    kind: MouseKind,
    point: Point,
    button: bevel::MouseButton,
    modifiers: Modifiers,
) -> MouseEvent {
    let mut buttons = MouseButtons::default();
    match kind {
        MouseKind::Down(_) => {
            buttons.left = button == bevel::MouseButton::Left;
            buttons.right = button == bevel::MouseButton::Right;
            buttons.middle = button == bevel::MouseButton::Middle;
        }
        MouseKind::Move => {
            buttons.left = true;
        }
        MouseKind::Up(_) => {}
        _ => {}
    }
    MouseEvent {
        kind,
        position: point,
        buttons,
        modifiers,
        clicks: 1,
    }
}

fn send_mouse(
    h: &mut Harness<App>,
    doc: &DocKey,
    kind: MouseKind,
    point: Point,
    button: bevel::MouseButton,
) {
    h.send(Msg::Paint(PaintMsg::Mouse {
        doc: doc.clone(),
        event: mouse_with(kind, point, button, Modifiers::NONE),
    }));
}

fn send_mouse_mod(
    h: &mut Harness<App>,
    doc: &DocKey,
    kind: MouseKind,
    point: Point,
    button: bevel::MouseButton,
    modifiers: Modifiers,
) {
    h.send(Msg::Paint(PaintMsg::Mouse {
        doc: doc.clone(),
        event: mouse_with(kind, point, button, modifiers),
    }));
}

fn send_key(h: &mut Harness<App>, doc: &DocKey, key: bevel::Key, modifiers: Modifiers) {
    h.send(Msg::Paint(PaintMsg::Key {
        doc: doc.clone(),
        event: KeyEvent::press(key, modifiers),
    }));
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

fn open_paint(h: &mut Harness<App>, file: &str, id: u32) -> DocKey {
    let key = DocKey::GfxPaint {
        file: file.to_owned(),
        id,
    };
    h.send(Msg::Document(DocumentMsg::Open(key.clone())));
    let _ = h.render();
    let _ = h.render();
    key
}

#[derive(Clone)]
struct FrameSnap {
    resource: u32,
    slice: usize,
    rect: eostudio_core::gfx_sheet::SheetRect,
    caption: String,
}

fn frame_snap(h: &Harness<App>, key: &DocKey, index: usize) -> FrameSnap {
    let (resource, slice, rect, caption) = frame_info(h, key, index);
    FrameSnap {
        resource,
        slice,
        rect,
        caption,
    }
}

fn frame_info(
    h: &Harness<App>,
    key: &DocKey,
    index: usize,
) -> (u32, usize, eostudio_core::gfx_sheet::SheetRect, String) {
    let frame = &paint_doc(h, key).frames[index];
    (
        frame.resource,
        frame.slice,
        frame.rect,
        frame.caption.clone(),
    )
}

fn paint_pixel_click(h: &mut Harness<App>, key: &DocKey, x: u32, y: u32) {
    let local = paint_doc(h, key).canvas_point_for_pixel(x, y);
    send_mouse(
        h,
        key,
        MouseKind::Down(bevel::MouseButton::Left),
        local,
        bevel::MouseButton::Left,
    );
    send_mouse(
        h,
        key,
        MouseKind::Up(bevel::MouseButton::Left),
        local,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
}

fn check_no_help_tooltip(h: &mut Harness<App>, key: &DocKey) {
    let (canvas, layers, palette, frames, tools) = {
        let paint = paint_doc(h, key);
        (
            paint.canvas,
            paint.layers_canvas,
            paint.palette_canvas,
            paint.frame_canvas,
            paint
                .buttons
                .tools
                .iter()
                .map(|(_, handle)| *handle)
                .collect::<Vec<_>>(),
        )
    };
    assert!(h.ui()[canvas].hint_text().is_empty());
    assert!(h.ui()[layers].hint_text().is_empty());
    assert!(h.ui()[palette].hint_text().is_empty());
    assert!(h.ui()[frames].hint_text().is_empty());
    for handle in tools {
        let hint = h.ui()[handle].hint_text();
        assert!(!hint.is_empty(), "tool buttons have a short tooltip");
        assert!(!hint.contains('\n'), "tool tooltips are one line: {hint:?}");
    }
}

#[test]
fn r3_paint_opens_new_layout_without_composite_or_frame_layers() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-open") else {
        eprintln!(
            "skipping r3_paint_opens_new_layout_without_composite_or_frame_layers: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx024", 1);
    {
        let paint = paint_doc(&h, &key);
        assert_eq!(
            paint.frames.len(),
            12,
            "effect strip entry has twelve frames"
        );
        assert_eq!(paint.layers.len(), 1);
        assert_eq!(paint.layers[0].name, "Background");
        assert_eq!(paint.tool, PaintTool::Pencil);
        assert!(!paint.onion_skin && paint.zoom >= 1);
        assert_eq!(paint.buttons.tools.len(), PaintTool::ALL.len());
        assert!(paint.frames.len() > 1);
        assert!(paint.layers.len() < 12);
    }
    assert!(
        h.find::<Canvas<Msg>>("Composite Preview").is_none(),
        "the old composite preview box is gone"
    );
    assert!(h.find::<Canvas<Msg>>("Paint Canvas").is_some());
    assert!(h.find::<Canvas<Msg>>("Layers of This Frame").is_some());
    assert!(h.find::<Canvas<Msg>>("Color Palette").is_some());
    assert!(h.find::<Canvas<Msg>>("Frames").is_some());
    check_no_help_tooltip(&mut h, &key);
    // Opening from the graphics library still works.
    let library = DocKey::Gfx("gfx024".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(library.clone())));
    let _ = h.render();
    let _ = h.render();
    let row = {
        let index = doc_index(&h, &library);
        let gfx = h.app().documents[index].gfx.as_ref().expect("library");
        let entry_index = gfx
            .entries
            .iter()
            .position(|entry| entry.id == 1)
            .expect("entry 1");
        gfx.visible
            .iter()
            .position(|visible| *visible == entry_index)
            .expect("visible row")
    };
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
    assert!(h.app().documents.iter().any(|document| document.key == key));

    // A single-frame graphic shows no frame strip nor its splitter.
    let single = {
        let root = h
            .app()
            .open
            .as_ref()
            .expect("open")
            .path
            .to_string_lossy()
            .into_owned();
        let project = &h.app().open.as_ref().expect("open").project;
        ["gfx025", "gfx003"].into_iter().find_map(|file| {
            let stored = project.gfx_ids(file);
            let sizes = |resource: u32| {
                project
                    .gfx_load_image(&NativeFs, &root, file, resource)
                    .ok()
                    .map(|image| (image.width, image.height))
            };
            gfx_lib::group_entries(file, &stored)
                .into_iter()
                .find_map(|entry| {
                    let frames = eostudio_core::gfx_sheet::sheet_frames(
                        file,
                        entry.id,
                        &entry.resources,
                        &sizes,
                    );
                    (frames.len() == 1).then_some((file, entry.id))
                })
        })
    }
    .expect("a single-frame graphic");
    let single_key = open_paint(&mut h, single.0, single.1);
    let (frame_strip, frame_splitter) = {
        let paint = paint_doc(&h, &single_key);
        assert_eq!(paint.frames.len(), 1);
        (paint.frame_strip, paint.frame_splitter)
    };
    assert!(
        !h.ui()[frame_strip].is_visible(),
        "single-frame graphic hides the strip"
    );
    assert!(!h.ui()[frame_splitter].is_visible());
}

#[test]
fn r3_paint_single_layer_round_trip_is_identical_and_writes_no_layer_file() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-roundtrip") else {
        eprintln!(
            "skipping r3_paint_single_layer_round_trip_is_identical_and_writes_no_layer_file: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx025", 1);
    let original_png = project_png(&h, "gfx025", 101);
    paint_pixel_click(&mut h, &key, 4, 5);
    let painted = project_image(&h, "gfx025", 101);
    // Frame 0 of the 68x32 spell icon starts at (0,0).
    assert_eq!(pixel(&painted, 4, 5), [255, 0, 0, 255]);
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert!(!h.app().documents[doc_index(&h, &key)].dirty);
    let root = h
        .app()
        .open
        .as_ref()
        .expect("open")
        .path
        .to_string_lossy()
        .into_owned();
    let saved_png = fs::read(Path::new(&root).join("gfx/gfx025/101.png")).expect("saved resource");
    assert_eq!(saved_png, project_png(&h, "gfx025", 101));
    assert_eq!(decode_png(&saved_png).expect("decode"), painted);
    assert_ne!(saved_png, original_png);
    assert!(
        !Path::new(&root)
            .join("gfx/gfx025/layers/1/101-0.toml")
            .exists(),
        "a single plain layer writes no layer file"
    );
    let reopened = Project::load(&NativeFs, &root).expect("reload");
    assert_eq!(
        reopened
            .gfx_png_bytes(&NativeFs, &root, "gfx025", 101)
            .expect("reloaded png"),
        saved_png
    );
    assert_eq!(
        reopened
            .gfx_load_image(&NativeFs, &root, "gfx025", 101)
            .expect("reloaded image"),
        painted
    );
    // Undo after Save restores the original bytes and marks the tab dirty
    // because it now differs from the saved state; Redo returns to the save point.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(project_png(&h, "gfx025", 101), original_png);
    assert!(h.app().documents[doc_index(&h, &key)].dirty);
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(project_png(&h, "gfx025", 101), saved_png);
    assert!(!h.app().documents[doc_index(&h, &key)].dirty);
}

#[test]
fn r3_paint_layers_saved_reloaded_flattened_and_stale_dropped() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project_full("r3-paint-layers") else {
        eprintln!(
            "skipping r3_paint_layers_saved_reloaded_flattened_and_stale_dropped: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    let frame = frame_snap(&h, &key, 0);
    let original = project_image(&h, "gfx021", frame.resource);
    let original_pixel = pixel(&original, frame.rect.x + 1, frame.rect.y + 1);

    // Add a second layer, paint green on it, and verify the flatten changes.
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: key.clone(),
        action: PaintLayerAction::Add,
    }));
    let _ = h.render();
    let paint = paint_doc(&h, &key);
    assert_eq!(paint.layers.len(), 2);
    assert_eq!(paint.selected, 1);
    assert_eq!(paint.layers[1].name, "Layer 1");
    // Set the colour to green (#00ff00, palette index 10) and paint (1,1).
    h.send(Msg::Paint(PaintMsg::PaletteMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            Point::new(159, 9),
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let local = paint_doc(&h, &key).canvas_point_for_pixel(1, 1);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        local,
        bevel::MouseButton::Left,
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        local,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    let flat = project_image(&h, "gfx021", frame.resource);
    assert_eq!(
        pixel(&flat, frame.rect.x + 1, frame.rect.y + 1),
        [0, 255, 0, 255]
    );

    // Add a third layer, paint blue, then hide it: flatten must ignore it.
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: key.clone(),
        action: PaintLayerAction::Add,
    }));
    let _ = h.render();
    h.send(Msg::Paint(PaintMsg::HexChanged {
        doc: key.clone(),
        text: "#0000ff".to_owned(),
    }));
    let local = paint_doc(&h, &key).canvas_point_for_pixel(2, 2);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        local,
        bevel::MouseButton::Left,
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        local,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).layers.len(), 3);
    let second = {
        let paint = paint_doc(&h, &key);
        paint.layer_row_point(2, true)
    };
    h.send(Msg::Paint(PaintMsg::LayerMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            second,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    assert!(!paint_doc(&h, &key).layers[2].visible);
    let hidden_flat = project_image(&h, "gfx021", frame.resource);
    assert_eq!(
        pixel(&hidden_flat, frame.rect.x + 2, frame.rect.y + 2),
        [0, 0, 0, 255],
        "hidden layer is not part of the game picture"
    );

    // Save: layer files exist and reload preserves names, order and visibility.
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let root = h
        .app()
        .open
        .as_ref()
        .expect("open")
        .path
        .to_string_lossy()
        .into_owned();
    let layer_key =
        eostudio_core::gfx_layers::GfxLayerKey::new("gfx021", 7, frame.resource, frame.slice);
    let toml_path = format!(
        "{root}/{}",
        eostudio_core::gfx_layers::layer_toml_path(&layer_key)
    );
    assert!(std::path::Path::new(&toml_path).exists());
    assert!(
        std::path::Path::new(&format!(
            "{root}/{}",
            eostudio_core::gfx_layers::layer_png_path(&layer_key, 0)
        ))
        .exists()
    );
    assert!(
        std::path::Path::new(&format!(
            "{root}/{}",
            eostudio_core::gfx_layers::layer_png_path(&layer_key, 2)
        ))
        .exists()
    );
    let reopened = Project::load(&NativeFs, &root).expect("reload");
    let saved = reopened.gfx_frame_layers(&layer_key).expect("saved layers");
    assert_eq!(saved.layers.len(), 3);
    assert_eq!(saved.layers[0].name, "Background");
    assert_eq!(saved.layers[1].name, "Layer 1");
    assert_eq!(saved.layers[2].name, "Layer 2");
    assert!(!saved.layers[2].visible);
    assert_eq!(
        reopened
            .gfx_load_image(&NativeFs, &root, "gfx021", frame.resource)
            .expect("flattened"),
        hidden_flat
    );
    // Layer side files are never part of an export.
    let mut export_project = reopened.clone();
    let exported = eostudio_formats::client::export(&mut export_project, &NativeFs, &root)
        .expect("client export");
    assert!(
        exported.iter().all(|file| !file.path.contains("layers")),
        "layer files never appear in exports"
    );
    // Reopen the paint tab: the saved layers load again.
    h.send(Msg::Document(DocumentMsg::Open(key.clone())));
    let _ = h.render();
    let _ = h.render();
    let paint = paint_doc(&h, &key);
    assert_eq!(paint.layers.len(), 3);
    assert_eq!(paint.layers[1].name, "Layer 1");
    assert_eq!(pixel(&paint.layers[1].image, 1, 1), [0, 255, 0, 255]);
    assert!(!paint.layers[2].visible);

    // Replacing the frame picture from outside makes the layer files stale:
    // the flattened picture wins and the stale files are dropped with a note.
    let replacement = Rgba8Image::new(
        original.width,
        original.height,
        [20, 30, 40, 255].repeat((original.width * original.height) as usize),
    )
    .expect("replacement");
    fs::write(
        Path::new(&root).join(format!("gfx/gfx021/{}.png", frame.resource)),
        encode_png(&replacement).expect("png"),
    )
    .expect("write replacement");
    let mut reloaded = Project::load(&NativeFs, &root).expect("reload stale");
    assert!(reloaded.gfx_frame_layers(&layer_key).is_none());
    assert!(
        reloaded
            .stale_gfx_layers
            .iter()
            .any(|stale| stale.key == layer_key && stale.reason.contains("no longer match")),
        "stale layer record: {:?}",
        reloaded.stale_gfx_layers
    );
    assert!(
        reloaded.is_dirty(),
        "stale layer files are scheduled for deletion"
    );
    reloaded
        .save(&NativeFs, &root)
        .expect("save cleans stale files");
    assert!(!std::path::Path::new(&toml_path).exists());
    assert!(
        !std::path::Path::new(&format!(
            "{root}/{}",
            eostudio_core::gfx_layers::layer_png_path(&layer_key, 2)
        ))
        .exists()
    );
    let loaded = Project::load(&NativeFs, &root).expect("clean reload");
    assert_eq!(
        loaded
            .gfx_load_image(&NativeFs, &root, "gfx021", frame.resource)
            .expect("flattened wins"),
        replacement
    );
    // Original pixel was something else; the untouched frame is flattened.
    let _ = original_pixel;
}

#[test]
fn r3_paint_replacing_frame_in_app_drops_stale_layers_with_message() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-stale-app") else {
        eprintln!(
            "skipping r3_paint_replacing_frame_in_app_drops_stale_layers_with_message: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: key.clone(),
        action: PaintLayerAction::Add,
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).layers.len(), 2);
    let frame = frame_snap(&h, &key, 0);
    let before_png = project_png(&h, "gfx021", frame.resource);
    let format = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gfx_format("gfx021", frame.resource)
        .cloned()
        .unwrap();
    let replacement = Rgba8Image::new(
        frame.rect.width,
        frame.rect.height,
        [10, 20, 30, 255].repeat((frame.rect.width * frame.rect.height) as usize),
    )
    .unwrap();
    let mut whole = project_image(&h, "gfx021", frame.resource);
    eostudio_core::gfx_sheet::paste_image(&mut whole, frame.rect, &replacement).unwrap();
    let after = GfxSnapshot {
        png: encode_png(&whole).unwrap(),
        format: format.clone(),
    };
    let before = GfxSnapshot {
        png: before_png,
        format,
    };
    h.send(Msg::Command(CommandMsg::Apply {
        doc: key.clone(),
        command: Command::SetGfxBitmap {
            file: "gfx021".to_owned(),
            id: frame.resource,
            before: Some(before),
            after: Some(after),
            layers_before: Vec::new(),
        },
        coalesce: false,
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).layers.len(), 1);
    assert_eq!(paint_doc(&h, &key).layers[0].name, "Background");
    let open = h.app().open.as_ref().unwrap();
    let layer_key =
        eostudio_core::gfx_layers::GfxLayerKey::new("gfx021", 7, frame.resource, frame.slice);
    assert!(open.project.gfx_frame_layers(&layer_key).is_none());
}

#[test]
fn r3_paint_undo_across_frames_switches_to_the_edited_frame() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-undo-frames") else {
        eprintln!(
            "skipping r3_paint_undo_across_frames_switches_to_the_edited_frame: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    let f0 = frame_snap(&h, &key, 0);
    let f1 = frame_snap(&h, &key, 2);
    assert_ne!(f0.caption, f1.caption);
    paint_pixel_click(&mut h, &key, 4, 4);
    let frame0_after = project_image(&h, "gfx021", f0.resource);
    assert_eq!(
        pixel(&frame0_after, f0.rect.x + 4, f0.rect.y + 4),
        [255, 0, 0, 255]
    );
    // Move to frame 2 via the frame strip canvas click.
    let cell = paint_doc(&h, &key).frame_cell_center(2).expect("cell 2");
    h.send(Msg::Paint(PaintMsg::FrameMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            cell,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).current_frame, 2);
    assert_eq!(
        paint_doc(&h, &key).frame_caption(2),
        Some(f1.caption.as_str())
    );
    paint_pixel_click(&mut h, &key, 5, 5);
    let frame1_after = project_image(&h, "gfx021", f1.resource);
    assert_eq!(
        pixel(&frame1_after, f1.rect.x + 5, f1.rect.y + 5),
        [255, 0, 0, 255]
    );

    // Undo the newest edit (frame 2): the tab switches to frame 2 and restores it.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).current_frame, 2);
    assert_eq!(
        project_image(&h, "gfx021", f1.resource),
        project_image(&h, "gfx021", f1.resource)
    );
    assert_ne!(
        pixel(
            &project_image(&h, "gfx021", f1.resource),
            f1.rect.x + 5,
            f1.rect.y + 5
        ),
        [255, 0, 0, 255]
    );
    // Undo the older edit (frame 0): switches to frame 0.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).current_frame, 0);
    assert_ne!(
        pixel(
            &project_image(&h, "gfx021", f0.resource),
            f0.rect.x + 4,
            f0.rect.y + 4
        ),
        [255, 0, 0, 255]
    );
    // Redo frame 0, then frame 2 (switches as it goes).
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).current_frame, 0);
    assert_eq!(
        pixel(
            &project_image(&h, "gfx021", f0.resource),
            f0.rect.x + 4,
            f0.rect.y + 4
        ),
        [255, 0, 0, 255]
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).current_frame, 2);
    assert_eq!(
        pixel(
            &project_image(&h, "gfx021", f1.resource),
            f1.rect.x + 5,
            f1.rect.y + 5
        ),
        [255, 0, 0, 255]
    );
    assert_eq!(
        paint_doc(&h, &key).layers.len(),
        1,
        "single-layer edits keep one plain layer"
    );
    // Page Up / Page Down move between frames from the canvas.
    send_key(&mut h, &key, bevel::Key::PageUp, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).current_frame, 1);
    send_key(&mut h, &key, bevel::Key::PageDown, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).current_frame, 2);
}

#[test]
fn r3_paint_selection_copy_cut_paste_delete_select_all_and_escape() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-selection") else {
        eprintln!(
            "skipping r3_paint_selection_copy_cut_paste_delete_select_all_and_escape: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    let f0 = frame_snap(&h, &key, 0);
    let f1 = frame_snap(&h, &key, 2);
    // Paint a solid 4x4 red block in frame 0.
    send_key(
        &mut h,
        &key,
        bevel::Key::Char('r'),
        Modifiers {
            shift: true,
            ..Modifiers::NONE
        },
    );
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).tool, PaintTool::RectangleFilled);
    let start = paint_doc(&h, &key).canvas_point_for_pixel(2, 2);
    let end = paint_doc(&h, &key).canvas_point_for_pixel(5, 5);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        start,
        bevel::MouseButton::Left,
    );
    send_mouse(&mut h, &key, MouseKind::Move, end, bevel::MouseButton::Left);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        end,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    let painted_f0 = project_image(&h, "gfx021", f0.resource);
    assert_eq!(
        pixel(&painted_f0, f0.rect.x + 3, f0.rect.y + 3),
        [255, 0, 0, 255]
    );

    // Select tool drags a rectangle, Ctrl+A selects all, Esc drops it.
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Select,
    }));
    let a = paint_doc(&h, &key).canvas_point_for_pixel(2, 2);
    let b = paint_doc(&h, &key).canvas_point_for_pixel(5, 5);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        a,
        bevel::MouseButton::Left,
    );
    send_mouse(&mut h, &key, MouseKind::Move, b, bevel::MouseButton::Left);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        b,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    assert_eq!(
        paint_doc(&h, &key).selection(),
        Some(eostudio_core::gfx_sheet::SheetRect::new(2, 2, 4, 4))
    );
    send_key(&mut h, &key, bevel::Key::Char('a'), command_modifiers());
    let _ = h.render();
    assert_eq!(
        paint_doc(&h, &key).selection().map(|r| (r.width, r.height)),
        Some((f0.rect.width, f0.rect.height))
    );
    send_key(&mut h, &key, bevel::Key::Escape, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).selection(), None);

    // Re-select the 4x4 block and copy it.
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        a,
        bevel::MouseButton::Left,
    );
    send_mouse(&mut h, &key, MouseKind::Move, b, bevel::MouseButton::Left);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        b,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    h.send(Msg::Paint(PaintMsg::Action {
        doc: key.clone(),
        action: PaintAction::CopySelection,
    }));
    let _ = h.render();

    // Switch to frame 2, set a paste position with Select and paste there.
    let cell = paint_doc(&h, &key).frame_cell_center(2).unwrap();
    h.send(Msg::Paint(PaintMsg::FrameMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            cell,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).current_frame, 2);
    let a1 = paint_doc(&h, &key).canvas_point_for_pixel(6, 6);
    let a2 = paint_doc(&h, &key).canvas_point_for_pixel(7, 7);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        a1,
        bevel::MouseButton::Left,
    );
    send_mouse(&mut h, &key, MouseKind::Move, a2, bevel::MouseButton::Left);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        a2,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    h.send(Msg::Paint(PaintMsg::Action {
        doc: key.clone(),
        action: PaintAction::Paste,
    }));
    let _ = h.render();
    let pasted = project_image(&h, "gfx021", f1.resource);
    for y in 6..=9 {
        for x in 6..=9 {
            assert_eq!(
                pixel(&pasted, f1.rect.x + x, f1.rect.y + y),
                [255, 0, 0, 255],
                "pasted pixel ({x},{y})"
            );
        }
    }

    // Back to frame 0: cut removes the block, undo restores it.
    let cell0 = paint_doc(&h, &key).frame_cell_center(0).unwrap();
    h.send(Msg::Paint(PaintMsg::FrameMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            cell0,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        a,
        bevel::MouseButton::Left,
    );
    send_mouse(&mut h, &key, MouseKind::Move, b, bevel::MouseButton::Left);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        b,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    h.send(Msg::Paint(PaintMsg::Action {
        doc: key.clone(),
        action: PaintAction::CutSelection,
    }));
    let _ = h.render();
    let cut = project_image(&h, "gfx021", f0.resource);
    assert_eq!(pixel(&cut, f0.rect.x + 3, f0.rect.y + 3), [0, 0, 0, 255]);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let restored = project_image(&h, "gfx021", f0.resource);
    assert_eq!(
        pixel(&restored, f0.rect.x + 3, f0.rect.y + 3),
        [255, 0, 0, 255]
    );

    // Delete clears the selection, Ctrl+A then Delete clears the whole layer.
    send_key(&mut h, &key, bevel::Key::Delete, Modifiers::NONE);
    let _ = h.render();
    let cleared = project_image(&h, "gfx021", f0.resource);
    assert_eq!(
        pixel(&cleared, f0.rect.x + 3, f0.rect.y + 3),
        [0, 0, 0, 255]
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Paste into a different document in the same library.
    let other = open_paint(&mut h, "gfx021", 8);
    let other_frame = frame_snap(&h, &other, 0);
    let before_other = project_image(&h, "gfx021", other_frame.resource);
    h.send(Msg::Paint(PaintMsg::Action {
        doc: other.clone(),
        action: PaintAction::Paste,
    }));
    let _ = h.render();
    let after_other = project_image(&h, "gfx021", other_frame.resource);
    assert_ne!(before_other, after_other, "paste crosses documents");
    assert_eq!(
        pixel(&after_other, other_frame.rect.x, other_frame.rect.y),
        [255, 0, 0, 255]
    );
}

#[test]
fn r3_paint_moving_selection_and_drawing_tools() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-tools") else {
        eprintln!("skipping r3_paint_moving_selection_and_drawing_tools: test data is missing");
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    let frame = frame_snap(&h, &key, 0);
    let original = project_image(&h, "gfx021", frame.resource);
    // Line tool from (1,1) to (6,1), with brush size 1.
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Line,
    }));
    let p1 = paint_doc(&h, &key).canvas_point_for_pixel(1, 1);
    let p2 = paint_doc(&h, &key).canvas_point_for_pixel(6, 1);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        p1,
        bevel::MouseButton::Left,
    );
    send_mouse(&mut h, &key, MouseKind::Move, p2, bevel::MouseButton::Left);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        p2,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    let after_line = project_image(&h, "gfx021", frame.resource);
    for x in 1..=6 {
        assert_eq!(
            pixel(&after_line, frame.rect.x + x, frame.rect.y + 1),
            [255, 0, 0, 255]
        );
    }
    // Shift+click draws a line from the last point (6,1) to (6,5).
    let p3 = paint_doc(&h, &key).canvas_point_for_pixel(6, 5);
    send_mouse_mod(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        p3,
        bevel::MouseButton::Left,
        Modifiers {
            shift: true,
            ..Modifiers::NONE
        },
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        p3,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    let after_shift = project_image(&h, "gfx021", frame.resource);
    for y in 2..=5 {
        assert_eq!(
            pixel(&after_shift, frame.rect.x + 6, frame.rect.y + y),
            [255, 0, 0, 255]
        );
    }
    // Right-click with a drawing tool picks the colour under the pointer.
    h.send(Msg::Paint(PaintMsg::HexChanged {
        doc: key.clone(),
        text: "#0000ff".to_owned(),
    }));
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Brush,
    }));
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Right),
        p1,
        bevel::MouseButton::Right,
    );
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).color, [255, 0, 0]);
    // Rectangle outline and filled rectangle.
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Rectangle,
    }));
    h.send(Msg::Paint(PaintMsg::HexChanged {
        doc: key.clone(),
        text: "#00ff00".to_owned(),
    }));
    let ra = paint_doc(&h, &key).canvas_point_for_pixel(10, 2);
    let rb = paint_doc(&h, &key).canvas_point_for_pixel(14, 5);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        ra,
        bevel::MouseButton::Left,
    );
    send_mouse(&mut h, &key, MouseKind::Move, rb, bevel::MouseButton::Left);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        rb,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    let after_rect = project_image(&h, "gfx021", frame.resource);
    assert_eq!(
        pixel(&after_rect, frame.rect.x + 10, frame.rect.y + 2),
        [0, 255, 0, 255]
    );
    assert_eq!(
        pixel(&after_rect, frame.rect.x + 12, frame.rect.y + 3),
        [0, 0, 0, 255]
    );
    assert_eq!(
        pixel(&after_rect, frame.rect.x + 14, frame.rect.y + 5),
        [0, 255, 0, 255]
    );
    // Flip horizontal changes the pixels and undo restores them.
    let before_flip = project_image(&h, "gfx021", frame.resource);
    h.send(Msg::Paint(PaintMsg::Action {
        doc: key.clone(),
        action: PaintAction::FlipHorizontal,
    }));
    let _ = h.render();
    assert_ne!(project_image(&h, "gfx021", frame.resource), before_flip);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(project_image(&h, "gfx021", frame.resource), before_flip);
    // Paint a solid block, select (2,2)..(3,3), then move it by (4,0).
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::RectangleFilled,
    }));
    h.send(Msg::Paint(PaintMsg::HexChanged {
        doc: key.clone(),
        text: "#ff0000".to_owned(),
    }));
    let fa = paint_doc(&h, &key).canvas_point_for_pixel(2, 2);
    let fb = paint_doc(&h, &key).canvas_point_for_pixel(3, 3);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        fa,
        bevel::MouseButton::Left,
    );
    send_mouse(&mut h, &key, MouseKind::Move, fb, bevel::MouseButton::Left);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        fb,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Select,
    }));
    let sa = paint_doc(&h, &key).canvas_point_for_pixel(2, 2);
    let sb = paint_doc(&h, &key).canvas_point_for_pixel(3, 3);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        sa,
        bevel::MouseButton::Left,
    );
    send_mouse(&mut h, &key, MouseKind::Move, sb, bevel::MouseButton::Left);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        sb,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    let selected_before = project_image(&h, "gfx021", frame.resource);
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Move,
    }));
    let ma = paint_doc(&h, &key).canvas_point_for_pixel(2, 2);
    let mb = paint_doc(&h, &key).canvas_point_for_pixel(6, 2);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        ma,
        bevel::MouseButton::Left,
    );
    send_mouse(&mut h, &key, MouseKind::Move, mb, bevel::MouseButton::Left);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        mb,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    assert_eq!(
        paint_doc(&h, &key).selection(),
        Some(eostudio_core::gfx_sheet::SheetRect::new(6, 2, 2, 2))
    );
    let moved = project_image(&h, "gfx021", frame.resource);
    assert_ne!(moved, selected_before);
    // The original pixels were not necessarily transparent, so compare just
    // that the selection moved: pixel at the new place comes from (2,2).
    assert_eq!(
        pixel(&moved, frame.rect.x + 6, frame.rect.y + 2),
        pixel(&selected_before, frame.rect.x + 2, frame.rect.y + 2)
    );
    // Undo restores the original picture.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(project_image(&h, "gfx021", frame.resource), selected_before);
    let _ = original;
}

#[test]
fn r3_paint_touchpad_zoom_accumulates_and_space_pans_without_drawing() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-zoom") else {
        eprintln!(
            "skipping r3_paint_touchpad_zoom_accumulates_and_space_pans_without_drawing: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    let old_zoom = paint_doc(&h, &key).zoom;
    let pixel_point = paint_doc(&h, &key).canvas_point_for_pixel(3, 4);
    // Many tiny plain touchpad steps below the threshold do not zoom at all.
    for _ in 0..5 {
        send_mouse_mod(
            &mut h,
            &key,
            MouseKind::WheelPixels {
                x: 0.0,
                y: -2.0,
                source: bevel::ScrollSource::Touchpad,
            },
            pixel_point,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        );
    }
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).zoom, old_zoom);
    // Crossing the threshold zooms exactly one level, at the pointer.
    send_mouse_mod(
        &mut h,
        &key,
        MouseKind::WheelPixels {
            x: 0.0,
            y: -6.0,
            source: bevel::ScrollSource::Touchpad,
        },
        pixel_point,
        bevel::MouseButton::Left,
        Modifiers::NONE,
    );
    let _ = h.render();
    let new_zoom = paint_doc(&h, &key).zoom;
    assert!(new_zoom > old_zoom);
    assert_ne!(
        new_zoom,
        old_zoom + 5,
        "accumulated swipe is not five zoom levels"
    );
    let moved_point = paint_doc(&h, &key).canvas_point_for_pixel(3, 4);
    assert!(
        (moved_point.x - pixel_point.x).abs() <= 1 && (moved_point.y - pixel_point.y).abs() <= 1,
        "zoom keeps the pixel under the pointer: {pixel_point:?} -> {moved_point:?}"
    );

    // Plain two-finger scroll zooms with the same sign as master: positive y
    // (away from the user) zooms out, keeping the pixel under the pointer.
    let before_out_point = paint_doc(&h, &key).canvas_point_for_pixel(3, 4);
    send_mouse(
        &mut h,
        &key,
        MouseKind::WheelPixels {
            x: 0.0,
            y: 30.0,
            source: bevel::ScrollSource::Touchpad,
        },
        pixel_point,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    assert!(
        paint_doc(&h, &key).zoom < new_zoom,
        "plain touchpad swipe away from the user zooms out"
    );
    assert!(paint_doc(&h, &key).zoom >= old_zoom);
    let out_point = paint_doc(&h, &key).canvas_point_for_pixel(3, 4);
    assert!(
        (out_point.x - before_out_point.x).abs() <= 1
            && (out_point.y - before_out_point.y).abs() <= 1,
        "plain scroll zoom keeps the pixel under the pointer: {before_out_point:?} -> {out_point:?}"
    );

    // Space must not start a tool; Space+left-drag pans instead of drawing.
    let f0 = frame_snap(&h, &key, 0);
    let before = project_image(&h, "gfx021", f0.resource);
    let undo_before = h.app().documents[doc_index(&h, &key)].undo.cursor();
    h.send(Msg::Paint(PaintMsg::Key {
        doc: key.clone(),
        event: KeyEvent::press(bevel::Key::Space, Modifiers::NONE),
    }));
    let p = paint_doc(&h, &key).canvas_point_for_pixel(8, 8);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        p,
        bevel::MouseButton::Left,
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Move,
        Point::new(p.x + 10, p.y + 6),
        bevel::MouseButton::Left,
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        Point::new(p.x + 10, p.y + 6),
        bevel::MouseButton::Left,
    );
    h.send(Msg::Paint(PaintMsg::Key {
        doc: key.clone(),
        event: KeyEvent::press(bevel::Key::Space, Modifiers::NONE).release(),
    }));
    let _ = h.render();
    assert_eq!(project_image(&h, "gfx021", f0.resource), before);
    assert_eq!(
        h.app().documents[doc_index(&h, &key)].undo.cursor(),
        undo_before,
        "space+drag does not draw"
    );
    let after_pan = paint_doc(&h, &key).canvas_point_for_pixel(8, 8);
    assert_ne!(after_pan, p, "space+drag panned the canvas");
    // After releasing Space, left-click draws again.
    paint_pixel_click(&mut h, &key, 8, 8);
    assert_ne!(
        pixel(
            &project_image(&h, "gfx021", f0.resource),
            f0.rect.x + 8,
            f0.rect.y + 8
        ),
        pixel(&before, f0.rect.x + 8, f0.rect.y + 8)
    );
}

#[test]
fn r3_paint_remembers_each_frames_zoom_pan_selection_and_active_layer() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-frame-state") else {
        eprintln!(
            "skipping r3_paint_remembers_each_frames_zoom_pan_selection_and_active_layer: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    let select_frame = |h: &mut Harness<App>, index: usize| {
        let cell = paint_doc(h, &key)
            .frame_cell_center(index)
            .expect("frame cell");
        h.send(Msg::Paint(PaintMsg::FrameMouse {
            doc: key.clone(),
            event: mouse_with(
                MouseKind::Down(bevel::MouseButton::Left),
                cell,
                bevel::MouseButton::Left,
                Modifiers::NONE,
            ),
        }));
        let _ = h.render();
        assert_eq!(paint_doc(h, &key).current_frame, index);
    };
    let drag = |h: &mut Harness<App>, from: (u32, u32), to: (u32, u32)| {
        let a = paint_doc(h, &key).canvas_point_for_pixel(from.0, from.1);
        let b = paint_doc(h, &key).canvas_point_for_pixel(to.0, to.1);
        send_mouse(
            h,
            &key,
            MouseKind::Down(bevel::MouseButton::Left),
            a,
            bevel::MouseButton::Left,
        );
        send_mouse(h, &key, MouseKind::Move, b, bevel::MouseButton::Left);
        send_mouse(
            h,
            &key,
            MouseKind::Up(bevel::MouseButton::Left),
            b,
            bevel::MouseButton::Left,
        );
        let _ = h.render();
    };

    // Frame 0: two layers with the top one active, zoomed in, selected and panned.
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: key.clone(),
        action: PaintLayerAction::Add,
    }));
    let _ = h.render();
    let fit = paint_doc(&h, &key).zoom;
    for _ in 0..2 {
        h.send(Msg::Paint(PaintMsg::Action {
            doc: key.clone(),
            action: PaintAction::ZoomIn,
        }));
    }
    let _ = h.render();
    let zoom0 = paint_doc(&h, &key).zoom;
    assert!(zoom0 > fit);
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Select,
    }));
    drag(&mut h, (1, 1), (2, 2));
    let selection0 = paint_doc(&h, &key).selection().expect("frame 0 selection");
    let before_pan = paint_doc(&h, &key).canvas_point_for_pixel(3, 3);
    h.send(Msg::Paint(PaintMsg::Key {
        doc: key.clone(),
        event: KeyEvent::press(bevel::Key::Space, Modifiers::NONE),
    }));
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        before_pan,
        bevel::MouseButton::Left,
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Move,
        Point::new(before_pan.x + 14, before_pan.y + 9),
        bevel::MouseButton::Left,
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        Point::new(before_pan.x + 14, before_pan.y + 9),
        bevel::MouseButton::Left,
    );
    h.send(Msg::Paint(PaintMsg::Key {
        doc: key.clone(),
        event: KeyEvent::press(bevel::Key::Space, Modifiers::NONE).release(),
    }));
    let _ = h.render();
    let frame0_point = paint_doc(&h, &key).canvas_point_for_pixel(3, 3);
    assert_ne!(frame0_point, before_pan);

    // Frame 2: its own single active layer, different zoom, selection and pan.
    select_frame(&mut h, 2);
    assert_eq!(paint_doc(&h, &key).selected, 0);
    assert_eq!(paint_doc(&h, &key).selection(), None);
    for _ in 0..3 {
        h.send(Msg::Paint(PaintMsg::Action {
            doc: key.clone(),
            action: PaintAction::ZoomOut,
        }));
    }
    let _ = h.render();
    let zoom2 = paint_doc(&h, &key).zoom;
    assert_ne!(zoom2, zoom0);
    drag(&mut h, (4, 4), (5, 5));
    let selection2 = paint_doc(&h, &key).selection().expect("frame 2 selection");
    assert_ne!(selection2, selection0);
    let before_pan2 = paint_doc(&h, &key).canvas_point_for_pixel(4, 4);
    h.send(Msg::Paint(PaintMsg::Key {
        doc: key.clone(),
        event: KeyEvent::press(bevel::Key::Space, Modifiers::NONE),
    }));
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        before_pan2,
        bevel::MouseButton::Left,
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Move,
        Point::new(before_pan2.x + 7, before_pan2.y + 5),
        bevel::MouseButton::Left,
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        Point::new(before_pan2.x + 7, before_pan2.y + 5),
        bevel::MouseButton::Left,
    );
    h.send(Msg::Paint(PaintMsg::Key {
        doc: key.clone(),
        event: KeyEvent::press(bevel::Key::Space, Modifiers::NONE).release(),
    }));
    let _ = h.render();
    let frame2_point = paint_doc(&h, &key).canvas_point_for_pixel(4, 4);
    assert_ne!(frame2_point, before_pan2);

    // Returning to frame 0 restores its own state, and back again for frame 2.
    select_frame(&mut h, 0);
    assert_eq!(paint_doc(&h, &key).selected, 1);
    assert_eq!(paint_doc(&h, &key).zoom, zoom0);
    assert_eq!(paint_doc(&h, &key).selection(), Some(selection0));
    assert_eq!(
        paint_doc(&h, &key).canvas_point_for_pixel(3, 3),
        frame0_point
    );
    select_frame(&mut h, 2);
    assert_eq!(paint_doc(&h, &key).selected, 0);
    assert_eq!(paint_doc(&h, &key).zoom, zoom2);
    assert_eq!(paint_doc(&h, &key).selection(), Some(selection2));
    assert_eq!(
        paint_doc(&h, &key).canvas_point_for_pixel(4, 4),
        frame2_point
    );
}

#[test]
fn r3_paint_layer_rename_duplicate_reorder_merge_and_delete() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-layer-ops") else {
        eprintln!(
            "skipping r3_paint_layer_rename_duplicate_reorder_merge_and_delete: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    for _ in 0..2 {
        h.send(Msg::Paint(PaintMsg::LayerAction {
            doc: key.clone(),
            action: PaintLayerAction::Add,
        }));
        let _ = h.render();
    }
    assert_eq!(paint_doc(&h, &key).layers.len(), 3);
    assert_eq!(paint_doc(&h, &key).selected, 2);

    // F2 opens the rename dialog; OK commits the new name as one undo step.
    h.send(Msg::Paint(PaintMsg::LayerKey {
        doc: key.clone(),
        event: KeyEvent::press(bevel::Key::F(2), Modifiers::NONE),
    }));
    let _ = h.render();
    assert!(h.app().paint_rename.is_some(), "F2 opens Rename Layer");
    h.send(Msg::Paint(PaintMsg::RenameText {
        doc: key.clone(),
        text: "Details".to_owned(),
    }));
    h.send(Msg::Paint(PaintMsg::RenameResult {
        doc: key.clone(),
        result: bevel::ModalResult::Ok,
    }));
    let _ = h.render();
    assert!(h.app().paint_rename.is_none());
    assert_eq!(paint_doc(&h, &key).layers[2].name, "Details");
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).layers[2].name, "Layer 2");
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).layers[2].name, "Details");

    // Double-clicking a layer name opens the same rename dialog; Cancel keeps it.
    let row = paint_doc(&h, &key).layer_row_point(2, false);
    let mut double_click = mouse_with(
        MouseKind::Down(bevel::MouseButton::Left),
        row,
        bevel::MouseButton::Left,
        Modifiers::NONE,
    );
    double_click.clicks = 2;
    h.send(Msg::Paint(PaintMsg::LayerMouse {
        doc: key.clone(),
        event: double_click,
    }));
    let _ = h.render();
    assert!(
        h.app().paint_rename.is_some(),
        "double-click opens Rename Layer"
    );
    h.send(Msg::Paint(PaintMsg::RenameResult {
        doc: key.clone(),
        result: bevel::ModalResult::Cancel,
    }));
    let _ = h.render();
    assert!(h.app().paint_rename.is_none());
    assert_eq!(paint_doc(&h, &key).layers[2].name, "Details");

    // Duplicate, move down, then drag the layer below Layer 1.
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: key.clone(),
        action: PaintLayerAction::Duplicate,
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).layers.len(), 4);
    assert_eq!(paint_doc(&h, &key).layers[3].name, "Details copy");
    assert_eq!(paint_doc(&h, &key).selected, 3);
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: key.clone(),
        action: PaintLayerAction::MoveDown,
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).selected, 2);
    assert_eq!(paint_doc(&h, &key).layers[2].name, "Details copy");
    assert_eq!(paint_doc(&h, &key).layers[3].name, "Details");
    let from = paint_doc(&h, &key).layer_row_point(3, false);
    let to = paint_doc(&h, &key).layer_row_point(1, false);
    h.send(Msg::Paint(PaintMsg::LayerMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            from,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    h.send(Msg::Paint(PaintMsg::LayerMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Move,
            to,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    h.send(Msg::Paint(PaintMsg::LayerMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Up(bevel::MouseButton::Left),
            to,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    assert_eq!(
        paint_doc(&h, &key)
            .layers
            .iter()
            .map(|layer| layer.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Background", "Details", "Layer 1", "Details copy"]
    );
    assert_eq!(paint_doc(&h, &key).selected, 1);

    // Merge Down combines Details into Background.
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: key.clone(),
        action: PaintLayerAction::MergeDown,
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).layers.len(), 3);
    assert_eq!(paint_doc(&h, &key).selected, 0);
    assert_eq!(paint_doc(&h, &key).layers[0].name, "Background");

    // Delete removes the active top layer; the last layer cannot be deleted.
    let top = paint_doc(&h, &key).layers.len() - 1;
    let point = paint_doc(&h, &key).layer_row_point(top, false);
    h.send(Msg::Paint(PaintMsg::LayerMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            point,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    h.send(Msg::Paint(PaintMsg::LayerMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Up(bevel::MouseButton::Left),
            point,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).selected, top);
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: key.clone(),
        action: PaintLayerAction::Delete,
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).layers.len(), 2);
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: key.clone(),
        action: PaintLayerAction::Delete,
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).layers.len(), 1);
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: key.clone(),
        action: PaintLayerAction::Delete,
    }));
    let _ = h.render();
    assert_eq!(
        paint_doc(&h, &key).layers.len(),
        1,
        "a frame always keeps one layer"
    );
}

#[test]
fn r5_paint_canvas_is_centred() {
    for (width, height, label) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("r5-paint-center-{label}"), width, height)
        else {
            eprintln!("skipping r5_paint_canvas_is_centered: test data is missing");
            return;
        };
        let id = project.gfx_ids("gfx021").into_iter().next().unwrap_or(1);
        let key = open_paint(&mut h, "gfx021", id);
        let _ = h.render();
        let paint = paint_doc(&h, &key);
        let rect = h.widget_rect(paint.canvas).expect("canvas visible");
        assert_eq!(
            (rect.width, rect.height),
            paint.canvas_size,
            "{label}: the paint canvas layout uses its real widget size"
        );
        let frame = paint
            .frames
            .get(paint.current_frame)
            .expect("current frame");
        let (iw, ih) = (frame.rect.width, frame.rect.height);
        let zoom = i32::try_from(paint.zoom).unwrap_or(1).max(1);
        let top_left = paint.canvas_point_for_pixel(0, 0);
        let bottom_right = paint.canvas_point_for_pixel(iw.saturating_sub(1), ih.saturating_sub(1));
        let frame_cx2 = top_left.x + bottom_right.x;
        let frame_cy2 = top_left.y + bottom_right.y;
        let canvas_cx2 = rect.width;
        let canvas_cy2 = rect.height;
        assert!(
            (frame_cx2 - canvas_cx2).abs() <= 2 && (frame_cy2 - canvas_cy2).abs() <= 2,
            "{label}: the frame is centered in the paint canvas: frame center ({}, {}), canvas center ({}, {}) (zoom {zoom})",
            frame_cx2 as f32 / 2.0,
            frame_cy2 as f32 / 2.0,
            canvas_cx2 as f32 / 2.0,
            canvas_cy2 as f32 / 2.0,
        );
    }
}

#[test]
fn r3_paint_layout_fits_1024_and_1920_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r3_paint_layout: server test data is missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping r3_paint_layout: client test data is missing");
        return;
    };
    let temp = TempDir::new("r3-paint-layout");
    let project_dir = temp.path.join("project");
    let project = import_test_project_with_client(&server, &client, &project_dir);

    // Pick entries for the screenshots from the real project.
    let hat_id = (1..=20)
        .find(|id| {
            let stored = project.gfx_ids("gfx015");
            !eostudio_core::gfx_sheet::sheet_frames("gfx015", *id, &stored, &|_| Some((23, 23)))
                .is_empty()
        })
        .unwrap_or(1);
    let map_object_id = project
        .gfx_ids("gfx004")
        .into_iter()
        .find(|id| *id >= 101)
        .unwrap_or(101);
    let item_icon_id = gfx_lib::group_entries("gfx023", &project.gfx_ids("gfx023"))
        .first()
        .map(|entry| entry.id)
        .unwrap_or(1);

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

        // Goat, with a stroke and the frame strip visible.
        let goat = open_paint(&mut h, "gfx021", 7);
        let walk_index = paint_doc(&h, &goat)
            .frames
            .iter()
            .position(|frame| frame.caption == "Walk Down 2")
            .expect("Walk Down 2 frame");
        let cell = paint_doc(&h, &goat).frame_cell_center(walk_index).unwrap();
        h.send(Msg::Paint(PaintMsg::FrameMouse {
            doc: goat.clone(),
            event: mouse_with(
                MouseKind::Down(bevel::MouseButton::Left),
                cell,
                bevel::MouseButton::Left,
                Modifiers::NONE,
            ),
        }));
        let _ = h.render();
        let local = paint_doc(&h, &goat).canvas_point_for_pixel(3, 3);
        send_mouse(
            &mut h,
            &goat,
            MouseKind::Down(bevel::MouseButton::Left),
            local,
            bevel::MouseButton::Left,
        );
        send_mouse(
            &mut h,
            &goat,
            MouseKind::Move,
            Point::new(local.x + 10, local.y + 8),
            bevel::MouseButton::Left,
        );
        send_mouse(
            &mut h,
            &goat,
            MouseKind::Up(bevel::MouseButton::Left),
            Point::new(local.x + 10, local.y + 8),
            bevel::MouseButton::Left,
        );
        let _ = h.render();
        check_no_help_tooltip(&mut h, &goat);
        assert_layout(&h, &goat, width, height, label);
        save_app_screenshot(&mut h, &format!("r3-paint-goat-{label}.png"));

        // Hat.
        let hat = open_paint(&mut h, "gfx015", hat_id);
        assert!(!paint_doc(&h, &hat).frames.is_empty());
        let mid = paint_doc(&h, &hat).frame_cell_center(0).unwrap();
        h.send(Msg::Paint(PaintMsg::FrameMouse {
            doc: hat.clone(),
            event: mouse_with(
                MouseKind::Down(bevel::MouseButton::Left),
                mid,
                bevel::MouseButton::Left,
                Modifiers::NONE,
            ),
        }));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r3-paint-hat-{label}.png"));

        // Map object.
        let _map_object = open_paint(&mut h, "gfx004", map_object_id);
        save_app_screenshot(&mut h, &format!("r3-paint-map-object-{label}.png"));

        // Item inventory icon frame from a map item sheet.
        let icon = open_paint(&mut h, "gfx023", item_icon_id);
        let icon_frame = paint_doc(&h, &icon)
            .frames
            .iter()
            .position(|frame| frame.caption.contains("Inventory Icon"))
            .unwrap_or(0);
        if let Some(cell) = paint_doc(&h, &icon).frame_cell_center(icon_frame) {
            h.send(Msg::Paint(PaintMsg::FrameMouse {
                doc: icon.clone(),
                event: mouse_with(
                    MouseKind::Down(bevel::MouseButton::Left),
                    cell,
                    bevel::MouseButton::Left,
                    Modifiers::NONE,
                ),
            }));
            let _ = h.render();
        }
        save_app_screenshot(&mut h, &format!("r3-paint-item-icon-{label}.png"));

        // Armour sheet: all actions fit the width at 1920 (no sideways scroll
        // unless the columns really exceed the strip).
        let armor_stored = project.gfx_ids("gfx013");
        let armor_id = gfx_lib::group_entries("gfx013", &armor_stored)
            .into_iter()
            .find(|entry| {
                let frames = eostudio_core::gfx_sheet::sheet_frames(
                    "gfx013",
                    entry.id,
                    &entry.resources,
                    &|resource| {
                        project
                            .gfx_load_image(
                                &NativeFs,
                                &project_dir.to_string_lossy(),
                                "gfx013",
                                resource,
                            )
                            .ok()
                            .map(|image| (image.width, image.height))
                    },
                );
                !frames.is_empty()
            })
            .map(|entry| entry.id)
            .unwrap_or(1);
        let armor = open_paint(&mut h, "gfx013", armor_id);
        let _ = h.render();
        if label == "1920" {
            let grid = paint_doc(&h, &armor).frame_grid_size();
            let scroll = h
                .widget_rect(paint_doc(&h, &armor).frame_scroll)
                .expect("armor frame scroll");
            assert!(
                grid.0 <= scroll.width - 4,
                "armor actions fit the width at 1920 without sideways scrolling: {grid:?} in {scroll:?}"
            );
        }
        save_app_screenshot(&mut h, &format!("r3-paint-armor-{label}.png"));

        // Effect sheet: several frames share one resource bitmap.
        let effect = open_paint(&mut h, "gfx024", 1);
        if let Some(cell) = paint_doc(&h, &effect).frame_cell_center(2) {
            h.send(Msg::Paint(PaintMsg::FrameMouse {
                doc: effect.clone(),
                event: mouse_with(
                    MouseKind::Down(bevel::MouseButton::Left),
                    cell,
                    bevel::MouseButton::Left,
                    Modifiers::NONE,
                ),
            }));
            let _ = h.render();
        }
        save_app_screenshot(&mut h, &format!("r3-paint-effect-{label}.png"));

        // Onion skin on the Back hat frame overlays the Middle frame faintly.
        let hat_onion = open_paint(&mut h, "gfx015", hat_id);
        if let Some(cell) = paint_doc(&h, &hat_onion).frame_cell_center(2) {
            h.send(Msg::Paint(PaintMsg::FrameMouse {
                doc: hat_onion.clone(),
                event: mouse_with(
                    MouseKind::Down(bevel::MouseButton::Left),
                    cell,
                    bevel::MouseButton::Left,
                    Modifiers::NONE,
                ),
            }));
            let _ = h.render();
        }
        h.send(Msg::Paint(PaintMsg::OnionSkin {
            doc: hat_onion.clone(),
            checked: true,
        }));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r3-paint-onion-{label}.png"));
        h.send(Msg::Paint(PaintMsg::OnionSkin {
            doc: hat_onion,
            checked: false,
        }));
        let _ = h.render();

        // A frame with three layers.
        let layered = open_paint(&mut h, "gfx021", 7);
        for _ in 0..2 {
            h.send(Msg::Paint(PaintMsg::LayerAction {
                doc: layered.clone(),
                action: PaintLayerAction::Add,
            }));
            let _ = h.render();
        }
        assert_eq!(paint_doc(&h, &layered).layers.len(), 3);
        let local = paint_doc(&h, &layered).canvas_point_for_pixel(8, 8);
        send_mouse(
            &mut h,
            &layered,
            MouseKind::Down(bevel::MouseButton::Left),
            local,
            bevel::MouseButton::Left,
        );
        send_mouse(
            &mut h,
            &layered,
            MouseKind::Move,
            Point::new(local.x + 12, local.y + 8),
            bevel::MouseButton::Left,
        );
        send_mouse(
            &mut h,
            &layered,
            MouseKind::Up(bevel::MouseButton::Left),
            Point::new(local.x + 12, local.y + 8),
            bevel::MouseButton::Left,
        );
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r3-paint-layers-{label}.png"));

        // A selection being moved: Select drag then Move drag held mid-flight.
        h.send(Msg::Paint(PaintMsg::Tool {
            doc: layered.clone(),
            tool: PaintTool::Select,
        }));
        let sel_a = paint_doc(&h, &layered).canvas_point_for_pixel(4, 4);
        let sel_b = paint_doc(&h, &layered).canvas_point_for_pixel(11, 11);
        send_mouse(
            &mut h,
            &layered,
            MouseKind::Down(bevel::MouseButton::Left),
            sel_a,
            bevel::MouseButton::Left,
        );
        send_mouse(
            &mut h,
            &layered,
            MouseKind::Move,
            sel_b,
            bevel::MouseButton::Left,
        );
        send_mouse(
            &mut h,
            &layered,
            MouseKind::Up(bevel::MouseButton::Left),
            sel_b,
            bevel::MouseButton::Left,
        );
        let _ = h.render();
        h.send(Msg::Paint(PaintMsg::Tool {
            doc: layered.clone(),
            tool: PaintTool::Move,
        }));
        let move_a = paint_doc(&h, &layered).canvas_point_for_pixel(5, 5);
        let move_b = paint_doc(&h, &layered).canvas_point_for_pixel(10, 8);
        send_mouse(
            &mut h,
            &layered,
            MouseKind::Down(bevel::MouseButton::Left),
            move_a,
            bevel::MouseButton::Left,
        );
        send_mouse(
            &mut h,
            &layered,
            MouseKind::Move,
            move_b,
            bevel::MouseButton::Left,
        );
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r3-paint-selection-{label}.png"));
        send_mouse(
            &mut h,
            &layered,
            MouseKind::Up(bevel::MouseButton::Left),
            move_b,
            bevel::MouseButton::Left,
        );
        let _ = h.render();
        // Keep the icon variable meaningful (open doc remains in tabs).
        assert!(h.app().documents.iter().any(|d| d.key == icon));
        drop(h);
        drop(hooks);
    }
}

fn assert_layout(h: &Harness<App>, key: &DocKey, width: u32, height: u32, label: &str) {
    let paint = paint_doc(h, key);
    let mut rects: Vec<(&str, bevel::Rect)> = Vec::new();
    let handles = [
        ("canvas", h.widget_rect(paint.canvas)),
        ("client view", h.widget_rect(paint.client_view)),
        ("layers list", h.widget_rect(paint.layers_canvas)),
        ("palette", h.widget_rect(paint.palette_canvas)),
        ("current swatch", h.widget_rect(paint.current_swatch)),
        ("hex", h.widget_rect(paint.hex_edit)),
        ("more colors", h.widget_rect(paint.more_button)),
        ("frame grid", h.widget_rect(paint.frame_canvas)),
        ("tool strip", h.widget_rect(paint.tool_strip)),
    ];
    for (name, rect) in handles {
        let rect = rect.unwrap_or_else(|| panic!("{name} laid out at {label}"));
        assert!(
            rect.width > 0 && rect.height > 0,
            "{name} visible at {label}"
        );
        assert!(
            rect.x >= 0
                && rect.y >= 0
                && rect.x + rect.width <= width as i32
                && rect.y + rect.height <= height as i32,
            "{name} inside {label}: {rect:?}"
        );
        rects.push((name, rect));
    }
    // Main regions do not overlap.
    let by_name = |name: &str| rects.iter().find(|(n, _)| *n == name).unwrap().1;
    let canvas = by_name("canvas");
    let client_view = by_name("client view");
    let frame_grid = by_name("frame grid");
    let tool_strip = by_name("tool strip");
    let frame_strip = h
        .widget_rect(paint.frame_strip)
        .expect("frame strip visible");
    assert!(canvas.x >= tool_strip.x + tool_strip.width);
    assert!(
        canvas.right() <= client_view.x,
        "canvas left of the client view: {canvas:?} {client_view:?}"
    );
    assert!(canvas.bottom() <= frame_strip.y || frame_strip.y <= canvas.y);
    assert!(client_view.y + client_view.height <= height as i32);
    // The canvas keeps most of the document body height at 1024x768.
    if label == "1024" {
        assert!(
            canvas.height >= height as i32 * 40 / 100,
            "canvas keeps most of the height at 1024: {canvas:?}"
        );
        assert!(canvas.height > frame_grid.height);
    }
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_paint_stroke_step_and_frame_switch_on_largest_sheet() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-perf") else {
        eprintln!(
            "skipping perf_paint_stroke_step_and_frame_switch_on_largest_sheet: test data is missing"
        );
        return;
    };
    let (file, entry_id, frame_count, best_score) = {
        let open = h.app().open.as_ref().expect("project open");
        let root = open.path.to_string_lossy().into_owned();
        let project = &open.project;
        let mut best: Option<(String, u32, usize, u64)> = None;
        for file in ["gfx008", "gfx021", "gfx024", "gfx004", "gfx003"] {
            let stored = project.gfx_ids(file);
            let mut sizes = BTreeMap::new();
            for resource in &stored {
                if let Ok(image) = project.gfx_load_image(&NativeFs, &root, file, *resource) {
                    sizes.insert(*resource, (image.width, image.height));
                }
            }
            let lookup = |resource: u32| sizes.get(&resource).copied();
            for entry in gfx_lib::group_entries(file, &stored) {
                let resources = if file == "gfx008" {
                    &stored
                } else {
                    &entry.resources
                };
                let frames =
                    eostudio_core::gfx_sheet::sheet_frames(file, entry.id, resources, &lookup);
                if frames.is_empty() {
                    continue;
                }
                let max_area = frames
                    .iter()
                    .map(|frame| u64::from(frame.rect.width) * u64::from(frame.rect.height))
                    .max()
                    .unwrap_or(0);
                let score = frames.len() as u64 * max_area;
                if best.as_ref().is_none_or(|candidate| score > candidate.3) {
                    best = Some((file.to_owned(), entry.id, frames.len(), score));
                }
            }
        }
        best.expect("a graphics sheet to paint")
    };
    eprintln!(
        "perf paint largest sheet: {file} entry {entry_id}, {frame_count} frames, score {best_score}"
    );
    assert!(frame_count > 1, "the largest sheet has several frames");
    let key = open_paint(&mut h, &file, entry_id);
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Brush,
    }));
    h.send(Msg::Paint(PaintMsg::BrushSize {
        doc: key.clone(),
        size: 2,
    }));
    let _ = h.render();

    let start = paint_doc(&h, &key).canvas_point_for_pixel(2, 2);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        start,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    const WARMUP: usize = 3;
    const MOVES: usize = 20;
    let mut stroke_event = Vec::with_capacity(MOVES);
    let mut stroke_render = Vec::with_capacity(MOVES);
    for index in 0..(WARMUP + MOVES) {
        let step = index as i32;
        let point = Point::new(start.x + step % 7, start.y + step / 7);
        let started = Instant::now();
        send_mouse(
            &mut h,
            &key,
            MouseKind::Move,
            point,
            bevel::MouseButton::Left,
        );
        let event_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        let _ = h.render();
        let render_ms = started.elapsed().as_secs_f64() * 1000.0;
        if index >= WARMUP {
            stroke_event.push(event_ms);
            stroke_render.push(render_ms);
        }
    }
    send_mouse(
        &mut h,
        &key,
        MouseKind::Move,
        start,
        bevel::MouseButton::Left,
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        start,
        bevel::MouseButton::Left,
    );
    let _ = h.render();

    const SWITCHES: usize = 10;
    let mut switch_event = Vec::with_capacity(SWITCHES);
    let mut switch_render = Vec::with_capacity(SWITCHES);
    for index in 0..SWITCHES {
        let target = if index % 2 == 0 { 1 } else { 0 };
        let cell = paint_doc(&h, &key)
            .frame_cell_center(target)
            .expect("frame cell visible");
        let started = Instant::now();
        h.send(Msg::Paint(PaintMsg::FrameMouse {
            doc: key.clone(),
            event: mouse_with(
                MouseKind::Down(bevel::MouseButton::Left),
                cell,
                bevel::MouseButton::Left,
                Modifiers::NONE,
            ),
        }));
        let event_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        let _ = h.render();
        let render_ms = started.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(paint_doc(&h, &key).current_frame, target);
        switch_event.push(event_ms);
        switch_render.push(render_ms);
    }

    let avg = |values: &[f64]| values.iter().sum::<f64>() / values.len().max(1) as f64;
    let max = |values: &[f64]| values.iter().copied().fold(0.0, f64::max);
    let stroke_total = avg(&stroke_event) + avg(&stroke_render);
    let switch_total = avg(&switch_event) + avg(&switch_render);
    eprintln!(
        "perf paint stroke step: event avg {:.3} ms max {:.3} ms, frame paint avg {:.3} ms max {:.3} ms; frame switch: event avg {:.3} ms max {:.3} ms, frame paint avg {:.3} ms max {:.3} ms ({file} entry {entry_id}, {frame_count} frames)",
        avg(&stroke_event),
        max(&stroke_event),
        avg(&stroke_render),
        max(&stroke_render),
        avg(&switch_event),
        max(&switch_event),
        avg(&switch_render),
        max(&switch_render),
    );
    perf_budget(
        "paint stroke step (largest sheet, event + frame paint)",
        stroke_total,
        16.0,
        true,
    );
    perf_budget(
        "paint frame switch (largest sheet, event + frame paint)",
        switch_total,
        16.0,
        true,
    );
}

fn snapshot_resource(h: &Harness<App>, file: &str, resource: u32) -> GfxSnapshot {
    let open = h.app().open.as_ref().expect("open project");
    let format = open
        .project
        .gfx_format(file, resource)
        .cloned()
        .expect("resource format");
    GfxSnapshot {
        png: project_png(h, file, resource),
        format,
    }
}

fn apply_gfx_command(h: &mut Harness<App>, doc: &DocKey, command: Command) {
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command,
        coalesce: false,
    }));
    let _ = h.render();
}

fn add_layer_to_current_frame(
    h: &mut Harness<App>,
    key: &DocKey,
) -> eostudio_core::gfx_layers::GfxLayerKey {
    let paint = paint_doc(h, key);
    let frame = &paint.frames[paint.current_frame];
    let layer_key = eostudio_core::gfx_layers::GfxLayerKey::new(
        paint.file.clone(),
        paint.entry_id,
        frame.resource,
        frame.slice,
    );
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: key.clone(),
        action: PaintLayerAction::Add,
    }));
    let _ = h.render();
    assert_eq!(paint_doc(h, key).layers.len(), 2);
    assert!(
        h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .gfx_frame_layers(&layer_key)
            .is_some(),
        "adding a layer stores the layer stack"
    );
    layer_key
}

fn assert_layer_present(h: &Harness<App>, layer_key: &eostudio_core::gfx_layers::GfxLayerKey) {
    assert!(
        h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .gfx_frame_layers(layer_key)
            .is_some(),
        "layer stack {layer_key:?} is present in the project"
    );
}

fn assert_layer_absent(h: &Harness<App>, layer_key: &eostudio_core::gfx_layers::GfxLayerKey) {
    assert!(
        h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .gfx_frame_layers(layer_key)
            .is_none(),
        "layer stack {layer_key:?} was dropped in the project"
    );
}

fn assert_layer_saved_on_disk(
    project_dir: &Path,
    layer_key: &eostudio_core::gfx_layers::GfxLayerKey,
) {
    let root = project_dir.to_string_lossy().into_owned();
    let loaded = Project::load(&NativeFs, &root).expect("reload project");
    let frame = loaded
        .gfx_frame_layers(layer_key)
        .expect("saved layer stack");
    assert_eq!(frame.layers.len(), 2, "saved stack keeps both layers");
}

#[test]
fn r3_paint_undo_restores_layers_after_replace_clear_delete_and_frame_move() {
    let Some((mut h, temp, _hooks, _project)) = g1_import_project_full("r3-paint-undo-layers")
    else {
        eprintln!(
            "skipping r3_paint_undo_restores_layers_after_replace_clear_delete_and_frame_move: test data is missing"
        );
        return;
    };
    let project_dir = temp.path.join("project");
    let key = open_paint(&mut h, "gfx021", 7);
    let frame = frame_snap(&h, &key, 0);
    let layer_key = add_layer_to_current_frame(&mut h, &key);
    let before = snapshot_resource(&h, "gfx021", frame.resource);
    let dims = project_image(&h, "gfx021", frame.resource);
    let replacing = GfxSnapshot {
        png: encode_png(
            &Rgba8Image::new(
                dims.width,
                dims.height,
                [11, 22, 33, 255].repeat((dims.width * dims.height) as usize),
            )
            .expect("image"),
        )
        .expect("png"),
        format: before.format.clone(),
    };
    let clearing = GfxSnapshot {
        png: encode_png(
            &Rgba8Image::new(
                dims.width,
                dims.height,
                [0, 0, 0, 255].repeat((dims.width * dims.height) as usize),
            )
            .expect("image"),
        )
        .expect("png"),
        format: before.format.clone(),
    };
    let frame1 = frame_snap(&h, &key, 1);
    let before1 = snapshot_resource(&h, "gfx021", frame1.resource);

    let operations: Vec<(&str, Command)> = vec![
        (
            "replace",
            Command::SetGfxBitmap {
                file: "gfx021".to_owned(),
                id: frame.resource,
                before: Some(before.clone()),
                after: Some(replacing),
                layers_before: Vec::new(),
            },
        ),
        (
            "clear",
            Command::SetGfxBitmap {
                file: "gfx021".to_owned(),
                id: frame.resource,
                before: Some(before.clone()),
                after: Some(clearing),
                layers_before: Vec::new(),
            },
        ),
        (
            "delete",
            Command::SetGfxBitmap {
                file: "gfx021".to_owned(),
                id: frame.resource,
                before: Some(before.clone()),
                after: None,
                layers_before: Vec::new(),
            },
        ),
        (
            "move",
            Command::Composite(vec![
                Command::SetGfxBitmap {
                    file: "gfx021".to_owned(),
                    id: frame.resource,
                    before: Some(before.clone()),
                    after: Some(before1.clone()),
                    layers_before: Vec::new(),
                },
                Command::SetGfxBitmap {
                    file: "gfx021".to_owned(),
                    id: frame1.resource,
                    before: Some(before1.clone()),
                    after: Some(before.clone()),
                    layers_before: Vec::new(),
                },
            ]),
        ),
    ];

    for (name, command) in operations {
        apply_gfx_command(&mut h, &key, command);
        assert_layer_absent(&h, &layer_key);
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        assert_layer_present(&h, &layer_key);
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        assert_layer_absent(&h, &layer_key);
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        assert_layer_present(&h, &layer_key);
        h.send(Msg::Menu(MenuMsg::Save));
        let _ = h.render();
        assert_layer_saved_on_disk(&project_dir, &layer_key);
        let _ = name;
    }
}

#[test]
fn r3_paint_effect_shared_bitmap_keeps_other_frames_layers() {
    let Some((mut h, temp, _hooks, _project)) = g1_import_project_full("r3-paint-shared-bitmap")
    else {
        eprintln!(
            "skipping r3_paint_effect_shared_bitmap_keeps_other_frames_layers: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx024", 1);
    let frames: Vec<_> = paint_doc(&h, &key)
        .frames
        .iter()
        .enumerate()
        .map(|(index, frame)| (index, frame.resource, frame.slice, frame.caption.clone()))
        .collect();
    let (first_index, resource, first_slice) = frames
        .iter()
        .find_map(|(index, resource, slice, _)| {
            if *slice != 1 {
                return None;
            }
            frames
                .iter()
                .any(|(_, other, other_slice, _)| other == resource && *other_slice == 2)
                .then_some((*index, *resource, *slice))
        })
        .expect("an effect bitmap with slices 1 and 2");
    let second_slice = 2usize;
    let second_index = frames
        .iter()
        .find(|(_, r, slice, _)| *r == resource && *slice == second_slice)
        .map(|(index, _, _, _)| *index)
        .expect("second frame");
    let key_first = eostudio_core::gfx_layers::GfxLayerKey::new("gfx024", 1, resource, first_slice);
    let key_second =
        eostudio_core::gfx_layers::GfxLayerKey::new("gfx024", 1, resource, second_slice);
    let switch = |h: &mut Harness<App>, index: usize| {
        let cell = paint_doc(h, &key).frame_cell_center(index).expect("cell");
        h.send(Msg::Paint(PaintMsg::FrameMouse {
            doc: key.clone(),
            event: mouse_with(
                MouseKind::Down(bevel::MouseButton::Left),
                cell,
                bevel::MouseButton::Left,
                Modifiers::NONE,
            ),
        }));
        let _ = h.render();
        assert_eq!(paint_doc(h, &key).current_frame, index);
    };

    switch(&mut h, first_index);
    add_layer_to_current_frame(&mut h, &key);
    paint_pixel_click(&mut h, &key, 1, 1);
    let slice_rect = paint_doc(&h, &key).frames[first_index].rect;
    assert!(
        h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .gfx_frame_layers(&key_first)
            .is_some()
    );
    switch(&mut h, second_index);
    add_layer_to_current_frame(&mut h, &key);
    paint_pixel_click(&mut h, &key, 2, 2);
    assert!(
        h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .gfx_frame_layers(&key_first)
            .is_some(),
        "editing slice {second_slice} must not drop slice {first_slice} layers"
    );
    assert!(
        h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .gfx_frame_layers(&key_second)
            .is_some()
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(
        h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .gfx_frame_layers(&key_first)
            .is_some(),
        "undoing slice {second_slice} keeps slice {first_slice} layers"
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert!(
        h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .gfx_frame_layers(&key_first)
            .is_some(),
        "redoing slice {second_slice} keeps slice {first_slice} layers"
    );
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let root = temp.path.join("project");
    let root = root.to_string_lossy().into_owned();
    let loaded = Project::load(&NativeFs, &root).expect("reload");
    let first = loaded
        .gfx_frame_layers(&key_first)
        .expect("first slice layers survive save and reload");
    let second = loaded
        .gfx_frame_layers(&key_second)
        .expect("second slice layers survive save and reload");
    assert_eq!(first.layers.len(), 2);
    assert_eq!(second.layers.len(), 2);
    assert!(
        loaded.load_notes.iter().all(|note| !note.contains("stale")),
        "no stale-layer notice for shared bitmap: {:?}",
        loaded.load_notes
    );
    let _ = slice_rect;
}

#[test]
fn r3_paint_stale_layers_on_load_are_reported_without_deleting_before_save() {
    let temp = TempDir::new("r3-paint-stale-load");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let mut project = Project::from_preset("0.3.x", "Stale Layers").expect("preset");
    let format = eostudio_egf::bitmap::BitmapFormat::default_new();
    let image = Rgba8Image::new(2, 2, [0, 200, 0, 255].repeat(4)).expect("image");
    project
        .gfx_insert_image("gfx003", 7, &image, format)
        .expect("bitmap");
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
    let frame = eostudio_core::gfx_layers::GfxFrameLayers {
        rect: eostudio_core::gfx_sheet::SheetRect::new(0, 0, 2, 2),
        layers: vec![eostudio_core::gfx_layers::GfxLayer {
            name: "Top".to_owned(),
            visible: true,
            image: Rgba8Image::new(2, 2, [200, 0, 0, 255].repeat(4)).expect("layer"),
        }],
    };
    // Two stale frame layer files for the same graphics entry: Problems and
    // Output must combine them into one entry for that frame group.
    let key = eostudio_core::gfx_layers::GfxLayerKey::new("gfx003", 7, 7, 0);
    let key_slice = eostudio_core::gfx_layers::GfxLayerKey::new("gfx003", 7, 7, 1);
    let toml_path = project_dir.join(eostudio_core::gfx_layers::layer_toml_path(&key));
    let png_path = project_dir.join(eostudio_core::gfx_layers::layer_png_path(&key, 0));
    let second_toml = project_dir.join(eostudio_core::gfx_layers::layer_toml_path(&key_slice));
    fs::create_dir_all(toml_path.parent().expect("parent")).expect("layers dir");
    fs::write(
        &toml_path,
        eostudio_core::gfx_layers::layers_toml(&key, &frame),
    )
    .expect("write toml");
    fs::write(
        &second_toml,
        eostudio_core::gfx_layers::layers_toml(&key_slice, &frame),
    )
    .expect("write second toml");
    fs::write(
        &png_path,
        eostudio_egf::png::encode_png(&frame.layers[0].image).expect("encode"),
    )
    .expect("write png");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();
    let (subject, title, expected) = {
        let open = h.app().open.as_ref().expect("open");
        let subject = crate::display::gfx_subject_title(Some(&open.project), "gfx003", 7);
        let title = crate::display::gfx_sheet_title(Some(&open.project), "gfx003", 7);
        let expected = format!(
            "The picture of {subject} was changed outside Paint, so its saved layers no longer fit. They will be removed when you save."
        );
        (subject, title, expected)
    };
    assert!(
        !subject.contains("gfx"),
        "subject is a display name: {subject:?}"
    );
    let matching_output: Vec<&String> = h
        .app()
        .output_lines
        .iter()
        .filter(|line| line.contains("picture of"))
        .collect();
    assert_eq!(
        matching_output.len(),
        1,
        "one Output entry per frame group: {:?}",
        h.app().output_lines
    );
    assert_eq!(matching_output[0], &expected, "Output uses plain wording");
    assert!(
        !matching_output[0].contains("gfx")
            && !matching_output[0].to_ascii_lowercase().contains("stale"),
        "Output has no raw ids, file names or jargon: {matching_output:?}"
    );

    let problems = h.app().problem_state.all().to_vec();
    let stale_problems: Vec<_> = problems
        .iter()
        .filter(|problem| problem.code == eostudio_core::validate::STALE_LAYERS)
        .collect();
    assert_eq!(
        stale_problems.len(),
        1,
        "one Problems entry per frame group: {problems:?}"
    );
    let problem = stale_problems[0];
    let project = h.app().open.as_ref().map(|open| open.project.as_ref());
    let location = crate::display::problem_location(project, problem);
    let message = crate::display::problem_message(project, problem);
    assert_eq!(message, expected, "Problems uses the same plain sentence");
    assert_eq!(
        location, title,
        "Problems names the graphic as the tree does"
    );
    assert!(
        !location.contains("gfx")
            && !message.contains("gfx")
            && !message.to_ascii_lowercase().contains("stale"),
        "Problems row has no raw ids, file names or jargon: {location:?} {message:?}"
    );
    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|row| row.problem.code == eostudio_core::validate::STALE_LAYERS)
        .expect("stale Layers row");
    assert_eq!(h.app().problem_state.view[row].message, expected);
    assert!(h.app().problem_state.view[row].detail.is_empty());

    // Double-clicking the problem opens the graphic's frame-grid document.
    h.send(Msg::Problems(crate::msg::ProblemsMsg::Activate(row)));
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app().documents.iter().any(|document| {
            document.key
                == DocKey::GfxSheet {
                    file: "gfx003".to_owned(),
                    id: 7,
                }
                && document.open
        }),
        "activating the problem opens the graphic"
    );

    assert!(toml_path.exists(), "stale toml is not deleted before Save");
    assert!(png_path.exists(), "stale png is not deleted before Save");
    assert!(
        second_toml.exists(),
        "second stale toml is not deleted before Save"
    );

    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert!(!toml_path.exists(), "Save removes the stale toml");
    assert!(!png_path.exists(), "Save removes the stale png");
    assert!(!second_toml.exists(), "Save removes the second stale toml");
    assert!(
        h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .stale_gfx_layers
            .is_empty(),
        "Save clears the stale layer record"
    );
    h.send(Msg::Problems(crate::msg::ProblemsMsg::Validate));
    let _ = h.render();
    let deadline = Instant::now() + Duration::from_secs(5);
    while h
        .app()
        .problem_state
        .all()
        .iter()
        .any(|problem| problem.code == eostudio_core::validate::STALE_LAYERS)
    {
        assert!(
            Instant::now() < deadline,
            "stale layer warning clears after Save"
        );
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
}

#[test]
fn r3_paint_checkerboard_ends_at_frame_edges() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-checker") else {
        eprintln!("skipping r3_paint_checkerboard_ends_at_frame_edges: test data is missing");
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    h.send(Msg::Paint(PaintMsg::Action {
        doc: key.clone(),
        action: PaintAction::ZoomActual,
    }));
    let _ = h.render();
    let shot = h.render();
    let (canvas_rect, local, zoom, frame_rect) = {
        let paint = paint_doc(&h, &key);
        let frame = &paint.frames[paint.current_frame];
        (
            h.widget_rect(paint.canvas).expect("canvas rect"),
            paint.canvas_point_for_pixel(0, 0),
            paint.zoom as i32,
            frame.rect,
        )
    };
    let origin_x = canvas_rect.x + local.x - zoom / 2;
    let origin_y = canvas_rect.y + local.y - zoom / 2;
    let frame_w = frame_rect.width as i32 * zoom;
    let frame_h = frame_rect.height as i32 * zoom;
    let sample = |x: i32, y: i32| {
        let at = ((y as u32 * shot.width + x as u32) * 4) as usize;
        [shot.pixels[at], shot.pixels[at + 1], shot.pixels[at + 2]]
    };
    let surround = [0x2f, 0x34, 0x3b];
    assert_eq!(
        sample(origin_x + frame_w + 3, origin_y + 5),
        surround,
        "no checker cell leaks past the right frame edge"
    );
    assert_eq!(
        sample(origin_x + 5, origin_y + frame_h + 3),
        surround,
        "no checker cell leaks past the bottom frame edge"
    );
    // The interior still has checkerboard pixels (light grey, not the surround).
    let inside = sample(origin_x + 2, origin_y + 2);
    assert_ne!(inside, surround, "checkerboard fills the frame interior");
}

#[test]
fn r3_paint_hat_pixel_key_matches_the_client_preview_and_canvas() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-hat-key") else {
        eprintln!(
            "skipping r3_paint_hat_pixel_key_matches_the_client_preview_and_canvas: test data is missing"
        );
        return;
    };
    let hat_id = (1..=20)
        .find(|id| {
            let stored = h.app().open.as_ref().unwrap().project.gfx_ids("gfx015");
            !eostudio_core::gfx_sheet::sheet_frames("gfx015", *id, &stored, &|_| Some((30, 34)))
                .is_empty()
        })
        .unwrap_or(1);
    let key = open_paint(&mut h, "gfx015", hat_id);
    let (frame_resource, image) = {
        let paint = paint_doc(&h, &key);
        let resource = paint.frames[paint.current_frame].resource;
        let image = project_image(&h, "gfx015", resource);
        (resource, image)
    };
    let key_pixel = pixel(&image, 1, 32);
    assert_ne!(
        [key_pixel[0], key_pixel[1], key_pixel[2]],
        [0, 0, 0],
        "the hat sheet has a non-black pixel key (docs/rendering/actors.md §0.1)"
    );
    let paint_key = eostudio_core::gfx_paint::PaintKey::for_file("gfx015", Some(&image));
    assert!(
        paint_key.is_transparent(key_pixel),
        "the (1,32) color is See-through"
    );
    assert!(
        !paint_key.is_transparent([0, 0, 0, 255]),
        "hats key only pixel (1,32); pure black is opaque (K/Gfx_player.cpp:123-159, K/Gfxtransfers.cpp:49-59)"
    );
    assert!(
        paint_key.is_cutout([0, 0, 0, 255]),
        "pure black on a hat is a cut-out that hides the hair"
    );

    // Black from the palette paints the cut-out; the eraser paints the (1,32)
    // see-through key colour.
    let frame_index = paint_doc(&h, &key).current_frame;
    let (frame_w, frame_h) = {
        let paint = paint_doc(&h, &key);
        let rect = paint.frames[frame_index].rect;
        (rect.width, rect.height)
    };
    assert!(
        frame_w >= 6 && frame_h >= 4,
        "hat frame {frame_w}x{frame_h}"
    );
    let cutout_at = (2u32, 2u32);
    let see_at = (4u32, 2u32);
    h.send(Msg::Paint(PaintMsg::PaletteMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            Point::new(9, 9),
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).color, [0, 0, 0], "palette black chosen");
    paint_pixel_click(&mut h, &key, cutout_at.0, cutout_at.1);
    let key_pixel_stored = paint_key.erase_pixel();
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Eraser,
    }));
    let _ = h.render();
    paint_pixel_click(&mut h, &key, see_at.0, see_at.1);
    let pixel_of_layer = |h: &Harness<App>, at: (u32, u32)| {
        let layer = &paint_doc(h, &key).layers[0];
        eostudio_core::gfx_paint::pixel_at(&layer.image, at.0 as i32, at.1 as i32)
            .expect("painted pixel")
    };
    assert_eq!(
        pixel_of_layer(&h, cutout_at),
        [0, 0, 0, 255],
        "black from the palette paints the cut-out"
    );
    assert!(paint_key.is_cutout(pixel_of_layer(&h, cutout_at)));
    assert_eq!(
        pixel_of_layer(&h, see_at),
        key_pixel_stored,
        "the eraser paints the key color"
    );
    assert!(paint_key.is_transparent(pixel_of_layer(&h, see_at)));

    // Status bar names both kinds of nothing.
    let status = h.app().status;
    let local_cutout = paint_doc(&h, &key).canvas_point_for_pixel(cutout_at.0, cutout_at.1);
    h.send(Msg::Paint(PaintMsg::Mouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Move,
            local_cutout,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    let status_text = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        status_text.contains("Hides the hair"),
        "status names the black cut-out: {status_text:?}"
    );
    let local_see = paint_doc(&h, &key).canvas_point_for_pixel(see_at.0, see_at.1);
    h.send(Msg::Paint(PaintMsg::Mouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Move,
            local_see,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    let status_text = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        status_text.contains("See-through"),
        "status names the key-color hole: {status_text:?}"
    );
    // Remove the hover outline before sampling the canvas.
    h.send(Msg::Paint(PaintMsg::Mouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Leave,
            Point::new(0, 0),
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    h.send(Msg::Paint(PaintMsg::Action {
        doc: key.clone(),
        action: PaintAction::ZoomActual,
    }));
    let _ = h.render();
    let shot = h.render();
    let sample = |x: i32, y: i32| -> [u8; 3] {
        let at = ((y as u32 * shot.width + x as u32) * 4) as usize;
        [shot.pixels[at], shot.pixels[at + 1], shot.pixels[at + 2]]
    };
    let canvas_rect = h
        .widget_rect(paint_doc(&h, &key).canvas)
        .expect("canvas rect");
    let local_cutout = paint_doc(&h, &key).canvas_point_for_pixel(cutout_at.0, cutout_at.1);
    let local_see = paint_doc(&h, &key).canvas_point_for_pixel(see_at.0, see_at.1);
    let cutout_color = sample(
        canvas_rect.x + local_cutout.x,
        canvas_rect.y + local_cutout.y,
    );
    let see_color = sample(canvas_rect.x + local_see.x, canvas_rect.y + local_see.y);
    let dark = [[0x5c, 0x62, 0x6a], [0x3e, 0x44, 0x4b]];
    let light = [[0xe4, 0xe4, 0xe4], [0xc8, 0xc8, 0xc8]];
    assert!(
        dark.contains(&cutout_color),
        "canvas shows black as a dark checkerboard: {cutout_color:?}"
    );
    assert!(
        light.contains(&see_color),
        "canvas shows the key color as the usual light checkerboard: {see_color:?}"
    );

    // The frame thumbnail makes the same distinction: key pixels are
    // transparent and cut-out pixels carry the darker checker.
    let thumb = paint_doc(&h, &key).frames[frame_index]
        .thumb
        .clone()
        .expect("frame thumbnail");
    let thumb_pixel = |x: u32, y: u32| -> [u8; 4] {
        let at = ((y * thumb.width() + x) * 4) as usize;
        let rgba = thumb.rgba();
        [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
    };
    let cutout_thumb = thumb_pixel(cutout_at.0, cutout_at.1);
    assert!(
        dark.iter()
            .any(|color| cutout_thumb == [color[0], color[1], color[2], 255]),
        "thumbnail shows the cut-out as a dark checker: {cutout_thumb:?}"
    );
    assert_eq!(
        thumb_pixel(see_at.0, see_at.1)[3],
        0,
        "thumbnail leaves the see-through key transparent"
    );
    let _ = frame_resource;
}

#[test]
fn r3_paint_frame_grid_rows_are_directions_columns_actions_and_fit_without_scrolling() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-grid") else {
        eprintln!(
            "skipping r3_paint_frame_grid_rows_are_directions_columns_actions_and_fit_without_scrolling: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    let _ = h.render();
    let paint = paint_doc(&h, &key);
    assert_eq!(paint.frame_grid_rows(), ["Down", "Left"]);
    let center = |caption: &str| {
        let index = paint
            .frames
            .iter()
            .position(|frame| frame.caption == caption)
            .unwrap_or_else(|| panic!("frame {caption}"));
        paint.frame_cell_center(index).expect("cell")
    };
    let stand_down = center("Stand Down");
    let stand_left = center("Stand Left");
    let walk_down = center("Walk Down 1");
    let idle_down = center("Idle Down");
    assert_eq!(
        stand_down.x, stand_left.x,
        "same action is one column across directions"
    );
    assert_ne!(stand_down.y, stand_left.y, "directions are the grid rows");
    assert_eq!(stand_down.y, idle_down.y, "Down frames share a row");
    assert_eq!(stand_down.y, walk_down.y, "Walk Down frames share the row");
    assert!(
        walk_down.x > stand_down.x,
        "actions run left to right across columns"
    );
    // All cells are the same size.
    let (w, hgt) = paint.frame_cell_rect(0).map(|(_, _, w, h)| (w, h)).unwrap();
    for index in 0..paint.frames.len() {
        assert_eq!(
            paint.frame_cell_rect(index).map(|(_, _, w, h)| (w, h)),
            Some((w, hgt)),
            "cell {index} has the same size"
        );
    }
    let grid = paint.frame_grid_size();
    let scroll_rect = h.widget_rect(paint.frame_scroll).expect("frame scroll");
    assert!(
        grid.0 <= scroll_rect.width - 4,
        "goat fits the width at 1024 without sideways scrolling: {grid:?} in {scroll_rect:?}"
    );
    assert!(
        grid.1 <= scroll_rect.height - 4,
        "goat needs two rows and no vertical scrolling at 1024: {grid:?} in {scroll_rect:?}"
    );
    // An empty frame draws an empty checkerboard in its thumbnail cell.
    let empty_index = paint
        .frames
        .iter()
        .enumerate()
        .find(|(_, frame)| {
            let image = project_image(&h, "gfx021", frame.resource);
            let slice = eostudio_core::gfx_sheet::slice_image(&image, frame.rect).expect("slice");
            slice
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[..3] == [0, 0, 0])
        })
        .map(|(index, _)| index)
        .expect("an empty goat frame");
    let frame_canvas = paint.frame_canvas;
    let (cx, cy, cw, ch) = paint.frame_cell_rect(empty_index).expect("cell");
    let shot = h.render();
    let canvas_rect = h.widget_rect(frame_canvas).expect("frame canvas");
    let mut colors = BTreeSet::new();
    for sy in (cy + 6..cy + ch - 6).step_by(3) {
        for sx in (cx + 6..cx + cw - 6).step_by(3) {
            let px = (canvas_rect.x + sx) as u32;
            let py = (canvas_rect.y + sy) as u32;
            let at = ((py * shot.width + px) * 4) as usize;
            colors.insert([shot.pixels[at], shot.pixels[at + 1], shot.pixels[at + 2]]);
        }
    }
    assert!(
        colors.contains(&[0xe4, 0xe4, 0xe4]) && colors.contains(&[0xc8, 0xc8, 0xc8]),
        "an empty frame is drawn as a checkerboard: {colors:?}"
    );
}

#[test]
fn r3_paint_frame_strip_height_follows_rows_and_keeps_user_splitter() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-strip-height") else {
        eprintln!(
            "skipping r3_paint_frame_strip_height_follows_rows_and_keeps_user_splitter: test data is missing"
        );
        return;
    };
    let hat_id = (1..=20)
        .find(|id| {
            let stored = h.app().open.as_ref().unwrap().project.gfx_ids("gfx015");
            !eostudio_core::gfx_sheet::sheet_frames("gfx015", *id, &stored, &|_| Some((30, 34)))
                .is_empty()
        })
        .unwrap_or(1);
    let hat = open_paint(&mut h, "gfx015", hat_id);
    let _ = h.render();
    assert_eq!(
        paint_doc(&h, &hat).frame_grid_rows().len(),
        1,
        "a hat is one row"
    );
    let hat_strip = h
        .widget_rect(paint_doc(&h, &hat).frame_strip)
        .expect("hat strip");
    assert!(
        hat_strip.height < 110,
        "one-row hat strip is only as tall as its row: {:?}",
        hat_strip
    );
    let goat = open_paint(&mut h, "gfx021", 7);
    let _ = h.render();
    let goat_strip = h
        .widget_rect(paint_doc(&h, &goat).frame_strip)
        .expect("goat strip");
    assert!(
        goat_strip.height > hat_strip.height,
        "two-row goat strip is taller than the one-row hat strip"
    );
    let body_h = h
        .widget_rect(paint_doc(&h, &goat).canvas)
        .expect("canvas")
        .height;
    assert!(
        goat_strip.height <= (body_h + 33 + goat_strip.height + 3) / 3,
        "default strip stays under one third of the editor"
    );

    // Dragging the splitter sets the user's height; later layout changes keep it.
    let splitter = h
        .widget_rect(paint_doc(&h, &goat).frame_splitter)
        .expect("splitter");
    let from = Point::new(
        splitter.x + splitter.width / 2,
        splitter.y + splitter.height / 2,
    );
    let before = goat_strip.height;
    h.drag(from, Point::new(from.x, from.y - 30));
    let _ = h.render();
    let after = h
        .widget_rect(paint_doc(&h, &goat).frame_strip)
        .expect("goat strip")
        .height;
    assert!(
        after >= before + 20,
        "dragging the splitter up grows the strip: {before} -> {after}"
    );
    // Switching to another frame and back keeps the splitter height.
    let cell = paint_doc(&h, &goat).frame_cell_center(1).expect("cell");
    h.send(Msg::Paint(PaintMsg::FrameMouse {
        doc: goat.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            cell,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    assert_eq!(
        h.widget_rect(paint_doc(&h, &goat).frame_strip)
            .expect("goat strip")
            .height,
        after,
        "user splitter position wins after switching frames"
    );
    // A window resize also keeps the user's splitter height.
    let form = h.app().form;
    h.ui().set_form_size(form, 1100, 680);
    let _ = h.render();
    assert_eq!(
        h.widget_rect(paint_doc(&h, &goat).frame_strip)
            .expect("goat strip")
            .height,
        after,
        "user splitter position wins after the editor is resized"
    );
}

#[test]
fn r3_paint_frame_strip_default_height_is_capped_at_one_third_of_editor() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-strip-cap") else {
        eprintln!(
            "skipping r3_paint_frame_strip_default_height_is_capped_at_one_third_of_editor: test data is missing"
        );
        return;
    };
    let form = h.app().form;
    h.ui().set_form_size(form, 1024, 430);
    let _ = h.render();
    let key = open_paint(&mut h, "gfx021", 7);
    let _ = h.render();
    let canvas = h.widget_rect(paint_doc(&h, &key).canvas).expect("canvas");
    let strip = h
        .widget_rect(paint_doc(&h, &key).frame_strip)
        .expect("strip");
    let total = canvas.height + strip.height + 33;
    assert!(
        strip.height <= total / 3 + 1,
        "default strip height is at most a third of the editor: {strip:?} in total {total}"
    );
}

#[test]
fn r3_paint_layers_list_fills_its_white_panel_and_rows_span_the_width() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-layer-panel") else {
        eprintln!(
            "skipping r3_paint_layers_list_fills_its_white_panel_and_rows_span_the_width: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    let _ = h.render();
    let (scroll, canvas, layers_scroll_rect) = {
        let paint = paint_doc(&h, &key);
        (
            paint.layers_scroll,
            paint.layers_canvas,
            h.widget_rect(paint.layers_scroll).expect("layers scroll"),
        )
    };
    let canvas_rect = h.widget_rect(canvas).expect("layers canvas");
    assert!(
        canvas_rect.height >= layers_scroll_rect.height - 4,
        "layers canvas fills the panel height: {canvas_rect:?} in {layers_scroll_rect:?}"
    );
    assert!(
        canvas_rect.width >= layers_scroll_rect.width - 4,
        "layers canvas fills the panel width: {canvas_rect:?} in {layers_scroll_rect:?}"
    );
    let shot = h.render();
    let scheme = h.ui().scheme().clone();
    let sample = |x: i32, y: i32| {
        let at = ((y as u32 * shot.width + x as u32) * 4) as usize;
        [shot.pixels[at], shot.pixels[at + 1], shot.pixels[at + 2]]
    };
    // The right edge of the selected row is inside the scroll box's client area.
    let right_x = layers_scroll_rect.right() - 5;
    let row_y = layers_scroll_rect.y + 8;
    assert_eq!(
        sample(right_x, row_y),
        [scheme.highlight.r, scheme.highlight.g, scheme.highlight.b],
        "selected row spans the full list width"
    );
    // Below the single row the panel is still white to its bottom edge.
    let bottom_y = layers_scroll_rect.bottom() - 5;
    assert_eq!(
        sample(right_x, bottom_y),
        [scheme.window.r, scheme.window.g, scheme.window.b],
        "layer list is white to its bottom and right edge"
    );
    // With many layers the scrollbar appears; with one it stays hidden.
    let _ = scroll;
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: key.clone(),
        action: PaintLayerAction::Add,
    }));
    let _ = h.render();
    // Add enough layers to overflow the panel.
    for _ in 0..10 {
        h.send(Msg::Paint(PaintMsg::LayerAction {
            doc: key.clone(),
            action: PaintLayerAction::Add,
        }));
        let _ = h.render();
    }
    let (canvas_rect, scroll_rect) = {
        let paint = paint_doc(&h, &key);
        (
            h.widget_rect(paint.layers_canvas).expect("layers canvas"),
            h.widget_rect(paint.layers_scroll).expect("layers scroll"),
        )
    };
    assert!(
        canvas_rect.height > scroll_rect.height - 4,
        "many layers make the list scroll vertically: {canvas_rect:?} in {scroll_rect:?}"
    );
    assert!(
        canvas_rect.width <= scroll_rect.width - 4 - 17,
        "the vertical scrollbar only takes width when shown: {canvas_rect:?} in {scroll_rect:?}"
    );
}

#[test]
fn r3_paint_current_colour_sits_under_tools_and_recent_is_only_shown_when_used() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-color-panel") else {
        eprintln!(
            "skipping r3_paint_current_color_sits_under_tools_and_recent_is_only_shown_when_used: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    let _ = h.render();
    assert!(
        paint_doc(&h, &key).recent.is_empty(),
        "no recent colors before one is used"
    );
    let (swatch, tool_strip, tools, palette_before) = {
        let paint = paint_doc(&h, &key);
        (
            h.widget_rect(paint.current_swatch).expect("swatch"),
            h.widget_rect(paint.tool_strip).expect("tool strip"),
            paint
                .buttons
                .tools
                .iter()
                .map(|(_, handle)| h.widget_rect(*handle).expect("tool"))
                .collect::<Vec<_>>(),
            h.widget_rect(paint.palette_canvas).expect("palette"),
        )
    };
    let tools_bottom = tools.iter().map(|rect| rect.bottom()).max().unwrap_or(0);
    assert!(
        swatch.y >= tools_bottom && swatch.y <= tools_bottom + 16,
        "current color sits directly under the tools: swatch {swatch:?}, tools bottom {tools_bottom}"
    );
    assert!(
        swatch.x >= tool_strip.x && swatch.right() <= tool_strip.right(),
        "current color is inside the tool strip: {swatch:?} in {tool_strip:?}"
    );
    assert!(
        palette_before.height < 44,
        "with no recent colors the palette has no recent row: {palette_before:?}"
    );
    h.send(Msg::Paint(PaintMsg::HexChanged {
        doc: key.clone(),
        text: "#123456".to_owned(),
    }));
    let _ = h.render();
    let (recent, palette_after) = {
        let paint = paint_doc(&h, &key);
        (
            paint.recent.clone(),
            h.widget_rect(paint.palette_canvas).expect("palette"),
        )
    };
    assert_eq!(recent.first().copied(), Some([0x12, 0x34, 0x56]));
    assert!(
        palette_after.height > palette_before.height,
        "using a color adds the labeled recent row: {palette_before:?} -> {palette_after:?}"
    );
}

#[test]
fn r3_paint_zoom_percentage_offers_presets_between_the_zoom_buttons() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-zoom-menu") else {
        eprintln!(
            "skipping r3_paint_zoom_percentage_offers_presets_between_the_zoom_buttons: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    let _ = h.render();
    let (zoom_out, zoom_label, zoom_in) = {
        let paint = paint_doc(&h, &key);
        (
            h.widget_rect(paint.buttons.zoom_out).expect("zoom out"),
            h.widget_rect(paint.zoom_label).expect("zoom label"),
            h.widget_rect(paint.buttons.zoom_in).expect("zoom in"),
        )
    };
    assert!(
        zoom_label.x - (zoom_out.x + zoom_out.width) <= 2,
        "percentage sits next to zoom out without a wide gap: {zoom_out:?} {zoom_label:?}"
    );
    assert!(
        zoom_in.x - zoom_label.right() <= 2,
        "zoom in sits next to the percentage without a wide gap: {zoom_label:?} {zoom_in:?}"
    );
    assert!(
        zoom_label.width <= 60,
        "percentage control stays compact: {zoom_label:?}"
    );
    let zoom_label_handle = paint_doc(&h, &key).zoom_label;
    h.click_widget(zoom_label_handle);
    let _ = h.render();
    let items: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption)
        .collect();
    for expected in ["100%", "200%", "400%", "800%", "1600%", "Fit"] {
        assert!(
            items.iter().any(|item| item == expected),
            "zoom menu offers {expected}: {items:?}"
        );
    }
    let target_index = items
        .iter()
        .position(|item| item == "800%")
        .expect("800% item");
    for _ in 0..=target_index {
        h.press_key(InputKey::Down, Modifiers::NONE);
    }
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).zoom, 8, "choosing 800% sets 800% zoom");
}

#[test]
fn r3_paint_size_option_only_shows_for_sized_tools_without_jumping() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-size-option") else {
        eprintln!(
            "skipping r3_paint_size_option_only_shows_for_sized_tools_without_jumping: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    let _ = h.render();
    let (brush_label, brush_spin, zoom_out_rect, zoom_in_rect) = {
        let paint = paint_doc(&h, &key);
        (
            paint.brush_label,
            paint.brush_spin,
            h.widget_rect(paint.buttons.zoom_out).expect("zoom out"),
            h.widget_rect(paint.buttons.zoom_in).expect("zoom in"),
        )
    };
    let set_tool = |h: &mut Harness<App>, tool: PaintTool| {
        h.send(Msg::Paint(PaintMsg::Tool {
            doc: key.clone(),
            tool,
        }));
        let _ = h.render();
    };
    for tool in PaintTool::ALL {
        set_tool(&mut h, tool);
        let visible = matches!(
            tool,
            PaintTool::Pencil | PaintTool::Brush | PaintTool::Eraser | PaintTool::Line
        );
        assert_eq!(
            h.ui()[brush_label].is_visible(),
            visible,
            "Size label visibility for {}",
            tool.caption()
        );
        assert_eq!(
            h.ui()[brush_spin].is_visible(),
            visible,
            "Size field visibility for {}",
            tool.caption()
        );
        let paint = paint_doc(&h, &key);
        assert_eq!(
            h.widget_rect(paint.buttons.zoom_out),
            Some(zoom_out_rect),
            "zoom controls do not jump for {}",
            tool.caption()
        );
        assert_eq!(
            h.widget_rect(paint.buttons.zoom_in),
            Some(zoom_in_rect),
            "zoom controls do not jump for {}",
            tool.caption()
        );
    }
}

#[test]
fn r3_paint_ctrl_z_after_open_and_closing_paint_leave_project_clean() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-clean-open") else {
        eprintln!(
            "skipping r3_paint_ctrl_z_after_open_and_closing_paint_leave_project_clean: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    let _ = h.render();
    {
        let index = doc_index(&h, &key);
        let document = &h.app().documents[index];
        assert!(!document.dirty, "opening Paint starts clean");
        assert!(
            !document.undo.can_undo(),
            "opening Paint leaves no undo step"
        );
    }
    assert!(
        !h.app().open.as_ref().expect("open").project.is_dirty(),
        "opening Paint does not mark the project changed"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(
        !h.app().open.as_ref().expect("open").project.is_dirty(),
        "Ctrl+Z right after opening leaves the project clean"
    );
    assert!(
        !h.app().documents[doc_index(&h, &key)].dirty,
        "Ctrl+Z right after opening leaves no unsaved mark"
    );
    h.press_key(InputKey::Char('w'), command_modifiers());
    let _ = h.render();
    assert!(
        !h.app()
            .documents
            .iter()
            .any(|document| document.key == key && document.open),
        "Ctrl+W closes the Paint tab"
    );
    assert!(
        !h.app().open.as_ref().expect("open").project.is_dirty(),
        "opening and closing Paint never marks the project changed"
    );
}

#[test]
fn r3_paint_with_tree_250_and_closed_problems_gives_room_to_the_canvas() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r3-paint-tree-250") else {
        eprintln!(
            "skipping r3_paint_with_tree_250_and_closed_problems_gives_room_to_the_canvas: test data is missing"
        );
        return;
    };
    let form = h.app().form;
    h.ui().set_form_size(form, 1024, 768);
    let dock = h.app().dock;
    let mut layout = h.ui()[dock].layout();
    layout.sizes.left = 250;
    h.ui().apply_dock_layout(dock, &layout);
    let _ = h.render();
    let key = open_paint(&mut h, "gfx021", 7);
    let _ = h.render();
    let (canvas_before, client_before, joint_width, strip_before, doc_width) = {
        let paint = paint_doc(&h, &key);
        let canvas = h.widget_rect(paint.canvas).expect("canvas");
        let client = h.widget_rect(paint.client_panel).expect("client view");
        let tool = h.widget_rect(paint.tool_strip).expect("tools");
        let side = h.widget_rect(paint.side_panel).expect("side");
        let strip = h.widget_rect(paint.frame_strip).expect("strip");
        (
            canvas,
            client,
            tool.width + side.width,
            strip.height,
            canvas.width + client.width + tool.width + side.width,
        )
    };
    assert!(
        (canvas_before.width - client_before.width).abs() <= 2,
        "canvas and Client View split the room half and half: {canvas_before:?} / {client_before:?}"
    );
    assert!(
        canvas_before.width + client_before.width > joint_width,
        "the canvas and Client View together are the largest horizontal part with a 250 px tree: {canvas_before:?} + {client_before:?} vs tool+side {joint_width}"
    );
    assert!(
        (canvas_before.width + client_before.width) * 2 > doc_width,
        "canvas and Client View together take more than half the paint width with a 250 px tree: {canvas_before:?} + {client_before:?} of {doc_width}"
    );
    for id in [
        crate::shell::dock::PROBLEMS_ID,
        crate::shell::dock::OUTPUT_ID,
        crate::shell::dock::FIND_ID,
        crate::shell::dock::GIT_ID,
    ] {
        h.send(Msg::Dock(crate::msg::DockMsg::CloseRequested(
            id.to_owned(),
        )));
        let _ = h.render();
    }
    let (canvas_after, strip_after) = {
        let paint = paint_doc(&h, &key);
        (
            h.widget_rect(paint.canvas).expect("canvas"),
            h.widget_rect(paint.frame_strip).expect("strip").height,
        )
    };
    assert!(
        canvas_after.height >= canvas_before.height + 20,
        "closing Problems gives the room to the canvas: {canvas_before:?} -> {canvas_after:?}"
    );
    assert!(
        (strip_after - strip_before).abs() <= 2,
        "closing Problems leaves the frame strip at its row height: {strip_before} -> {strip_after}"
    );
}

#[test]
fn r3_paint_wide_frame_grid_scrolls_sideways_only_when_needed() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r3-paint-grid-wide") else {
        eprintln!(
            "skipping r3_paint_wide_frame_grid_scrolls_sideways_only_when_needed: test data is missing"
        );
        return;
    };
    let Some(entry) = gfx_lib::group_entries("gfx009", &project.gfx_ids("gfx009"))
        .into_iter()
        .next()
    else {
        return;
    };
    let key = open_paint(&mut h, "gfx009", entry.id);
    let _ = h.render();
    let paint = paint_doc(&h, &key);
    if paint.frames.len() < 20 {
        return;
    }
    let grid = paint.frame_grid_size();
    let scroll = h.widget_rect(paint.frame_scroll).expect("frame scroll");
    assert!(
        grid.0 > scroll.width - 4,
        "a long sheet scrolls sideways when its columns exceed the strip: {grid:?} in {scroll:?}"
    );
}

#[test]
fn r7_ground_tiles_draw_on_the_client_near_black() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-ground-backdrop") else {
        eprintln!("skipping r7_ground_tiles_draw_on_the_client_near_black: test data is missing");
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let open = h.app().open.as_ref().expect("open project");
    let root = open.path.to_string_lossy().into_owned();
    let (id, black_at) =
        project
            .gfx_ids("gfx003")
            .into_iter()
            .filter(|id| *id >= 101)
            .find_map(|id| {
                let image = project
                    .gfx_load_image(&NativeFs, &root, "gfx003", id)
                    .ok()?;
                let black = image.pixels.as_chunks::<4>().0.iter().enumerate().find_map(
                    |(index, pixel)| {
                        let x = index as u32 % image.width;
                        let y = index as u32 / image.width;
                        (x > 0
                            && y > 0
                            && x + 1 < image.width
                            && y + 1 < image.height
                            && pixel[0] == 0
                            && pixel[1] == 0
                            && pixel[2] == 0)
                            .then_some((x, y))
                    },
                );
                let (x, y) = black?;
                Some((id, (x, y)))
            })
            .expect("a gfx003 tile with a black pixel");

    let entry = eostudio_core::gfx_lib::GfxEntry {
        id,
        resources: vec![id],
    };
    let thumbnail = crate::gfx_preview::entry_thumbnail(&project, &source, "gfx003", &entry)
        .expect("ground tile thumbnail");
    assert!(
        thumbnail
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255),
        "a ground tile thumbnail is opaque (near-black around the diamond)"
    );
    assert!(
        thumbnail
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[..3] == [8, 8, 8]),
        "the black ground pixel shows the client's RGB(8,8,8)"
    );
    let key = open_paint(&mut h, "gfx003", id);
    h.send(Msg::Paint(PaintMsg::Action {
        doc: key.clone(),
        action: PaintAction::ZoomActual,
    }));
    let _ = h.render();
    let thumb = {
        let paint = paint_doc(&h, &key);
        let frame = &paint.frames[paint.current_frame];
        let thumb = frame.thumb.clone().expect("frame thumbnail");
        let rgba = thumb.rgba();
        let at = ((black_at.1 * thumb.width() + black_at.0) * 4) as usize;
        [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
    };
    assert_eq!(
        thumb,
        [8, 8, 8, 255],
        "Paint's frame grid shows ground black as near-black opaque"
    );
    let shot = h.render();
    let canvas_rect = h.widget_rect(paint_doc(&h, &key).canvas).expect("canvas");
    let local = paint_doc(&h, &key).canvas_point_for_pixel(black_at.0, black_at.1);
    let at = (((canvas_rect.y + local.y) as u32 * shot.width + (canvas_rect.x + local.x) as u32)
        * 4) as usize;
    assert_eq!(
        &shot.pixels[at..at + 3],
        &[8, 8, 8],
        "Paint's canvas shows ground black as the client near-black, not checkerboard"
    );

    // The library document preview uses the same near-black view.
    let library_doc = DocKey::Gfx("gfx003".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(library_doc.clone())));
    h.render();
    let (preview, row) = {
        let index = doc_index(&h, &library_doc);
        let gfx = h.app().documents[index].gfx.as_ref().expect("gfx doc");
        (
            gfx.preview,
            gfx.entries
                .iter()
                .position(|entry| entry.id == id)
                .expect("ground tile row"),
        )
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: library_doc,
        row,
    }));
    h.render();
    let scene = h.ui()[preview].renderer().scene();
    assert_eq!(
        scene.clear,
        Some([8, 8, 8]),
        "the ground tile preview clears to the client near-black"
    );
}

#[test]
fn r7_paint_interface_keyed_resource_shows_checkerboard() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-paint-interface-keyed")
    else {
        eprintln!(
            "skipping r7_paint_interface_keyed_resource_shows_checkerboard: test data is missing"
        );
        return;
    };
    if !project.gfx_ids("gfx002").contains(&124) {
        eprintln!(
            "skipping r7_paint_interface_keyed_resource_shows_checkerboard: gfx002 #124 missing"
        );
        return;
    }
    let key = open_paint(&mut h, "gfx002", 124);
    let thumb = paint_doc(&h, &key).frames[0]
        .thumb
        .clone()
        .expect("frame thumbnail");
    assert!(
        thumb
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] == 0),
        "a keyed interface resource shows the checkerboard in Paint"
    );
    if project.gfx_ids("gfx002").contains(&125) {
        let plain = open_paint(&mut h, "gfx002", 125);
        let thumb = paint_doc(&h, &plain).frames[0]
            .thumb
            .clone()
            .expect("frame thumbnail");
        assert!(
            thumb
                .rgba()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255),
            "an unkeyed interface resource stays on black"
        );
    }
}

#[test]
fn r7_saving_unchanged_graphics_with_backdrops_keeps_identical_bytes() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-backdrop-save") else {
        eprintln!(
            "skipping r7_saving_unchanged_graphics_with_backdrops_keeps_identical_bytes: test data is missing"
        );
        return;
    };
    let ground = project
        .gfx_ids("gfx003")
        .into_iter()
        .find(|id| *id >= 101)
        .expect("a ground tile");
    let object = project
        .gfx_ids("gfx004")
        .into_iter()
        .find(|id| *id >= 101)
        .expect("a map object");
    let mut cases = vec![("gfx003", ground), ("gfx004", object)];
    if project.gfx_ids("gfx002").contains(&124) {
        cases.push(("gfx002", 124));
    }
    if project.gfx_ids("gfx001").contains(&104) {
        cases.push(("gfx001", 104));
    }
    for (file, id) in cases {
        let before = project_png(&h, file, id);
        let key = open_paint(&mut h, file, id);
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::Save));
        let _ = h.render();
        let after = project_png(&h, file, id);
        assert_eq!(
            after, before,
            "{file} #{id} stored PNG bytes stay identical when saved unchanged"
        );
        assert!(
            !h.app().documents[doc_index(&h, &key)].dirty,
            "opening Paint and saving leaves no dirty document"
        );
    }
}

#[test]
fn r7_drag_point2_paint_edit_offsets_is_off_by_default_and_drags_when_on() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-paint-edit-offsets") else {
        eprintln!("skipping r7_drag_point2_paint_edit_offsets: test data is missing");
        return;
    };
    let Some(entry) = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .find(|entry| {
            project.tables.get("npcs").is_some_and(|npcs| {
                npcs.values().any(|record| {
                    record.get("graphic_id") == Some(&Value::Int(i64::from(entry.id)))
                })
            })
        })
        .or_else(|| {
            gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
                .into_iter()
                .next()
        })
    else {
        eprintln!("skipping r7_drag_point2_paint_edit_offsets: no NPC graphic");
        return;
    };
    let key = open_paint(&mut h, "gfx021", entry.id);
    let _ = h.render();
    let button = h
        .find::<Button<Msg>>("Edit Offsets")
        .expect("Edit Offsets button");
    assert!(!h.ui()[button].is_checked());
    assert!(!paint_doc(&h, &key).edit_offsets);
    let view = paint_doc(&h, &key).client_view;
    let find_point = |h: &mut Harness<App>| -> Option<Point> {
        let _ = h.render();
        let rect = h.widget_rect(view)?;
        let project = h.app().open.as_ref()?.project.clone();
        let source = h.app().bitmaps.clone()?;
        let outfit = source.project_outfit();
        let paint = paint_doc(h, &key);
        let subject = crate::gfx_paint_doc::client_subject(paint, &project)?;
        for y in (4..(rect.height - 4)).step_by(3) {
            for x in (4..(rect.width - 4)).step_by(3) {
                if let Some(hit) = paint.client_state.offset_hit(
                    &project,
                    &source,
                    &subject,
                    &outfit,
                    (x, y),
                    false,
                ) && hit.group == eostudio_core::client_tables::ClientGroup::Npc
                    && !hit.label.contains("Name Tag")
                {
                    return Some(Point::new(rect.x + x, rect.y + y));
                }
            }
        }
        None
    };
    let point = find_point(&mut h).expect("NPC offset hit in Paint");
    h.pointer_move(point);
    let _ = h.render();
    assert_eq!(
        h.cursor(),
        bevel::Cursor::Arrow,
        "Edit Offsets off: hovering does not offer dragging"
    );
    // Clicking while off still moves the sample place, not an offset.
    let table_before = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .npc
        .iter()
        .find(|row| row.id == entry.id as u16)
        .copied()
        .unwrap();
    h.click_widget(button);
    let _ = h.render();
    assert!(paint_doc(&h, &key).edit_offsets);
    assert!(h.ui()[button].is_checked());
    let label = paint_doc(&h, &key).client_edit_label;
    assert!(h.ui()[label].is_visible());
    let view_rect = h.widget_rect(view).expect("view visible");
    let label_rect = h.widget_rect(label).expect("edit line visible");
    assert!(
        label_rect.y >= view_rect.bottom() - 2,
        "the edit line sits under the view: {label_rect:?} / {view_rect:?}"
    );
    let point = find_point(&mut h).expect("NPC offset hit after enabling");
    h.pointer_move(point);
    let _ = h.render();
    assert_eq!(h.cursor(), bevel::Cursor::Grab);
    let line = h.ui()[label].caption().to_owned();
    assert!(
        line.contains("Used by") && line.contains("NPC"),
        "edit line names the thing and its users: {line:?}"
    );
    let stats_before = paint_doc(&h, &key).client_state.stats();
    let undo_before = h.app().documents[doc_index(&h, &key)].undo.len();
    let to = Point::new(point.x + 16, point.y + 8);
    h.pointer_move(point);
    h.mouse_button(bevel::MouseButton::Left, true);
    h.pointer_move(to);
    let _ = h.render();
    h.mouse_button(bevel::MouseButton::Left, false);
    let _ = h.render();
    let after = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .npc
        .iter()
        .find(|row| row.id == entry.id as u16)
        .copied()
        .unwrap();
    assert!(
        after.x != table_before.x || after.y != table_before.y,
        "dragging edits the NPC offsets at once"
    );
    assert_eq!(
        h.app().documents[doc_index(&h, &key)].undo.len(),
        undo_before + 1,
        "one drag is one undo step"
    );
    let stats_after = paint_doc(&h, &key).client_state.stats();
    assert_eq!(
        stats_after.map_builds, stats_before.map_builds,
        "a drag step keeps the map scene cached"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let restored = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_tables
        .npc
        .iter()
        .find(|row| row.id == entry.id as u16)
        .copied()
        .unwrap();
    assert_eq!((restored.x, restored.y), (table_before.x, table_before.y));
    h.click_widget(button);
    let _ = h.render();
    assert!(!paint_doc(&h, &key).edit_offsets);
    assert!(!h.ui()[button].is_checked());
}

#[test]
fn r7_drag_paint_edit_offsets_screenshots_both_sizes() {
    for (width, height, size) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("r7-paint-edit-shots-{size}"), width, height)
        else {
            eprintln!("skipping r7_drag_paint_edit_offsets_screenshots: test data is missing");
            return;
        };
        let Some(entry) = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
            .into_iter()
            .next()
        else {
            eprintln!("skipping r7_drag_paint_edit_offsets_screenshots: no NPC graphic");
            return;
        };
        let key = open_paint(&mut h, "gfx021", entry.id);
        let _ = h.render();
        let button = h.find::<Button<Msg>>("Edit Offsets").expect("Edit Offsets");
        h.click_widget(button);
        let _ = h.render();
        let view = paint_doc(&h, &key).client_view;
        let rect = h.widget_rect(view).expect("view");
        let mut point = None;
        'scan: for y in (4..(rect.height - 4)).step_by(3) {
            for x in (4..(rect.width - 4)).step_by(3) {
                let project = h.app().open.as_ref().unwrap().project.clone();
                let source = h.app().bitmaps.clone().unwrap();
                let outfit = source.project_outfit();
                let paint = paint_doc(&h, &key);
                let Some(subject) = crate::gfx_paint_doc::client_subject(paint, &project) else {
                    break 'scan;
                };
                if let Some(hit) = paint.client_state.offset_hit(
                    &project,
                    &source,
                    &subject,
                    &outfit,
                    (x, y),
                    false,
                ) && hit.group == eostudio_core::client_tables::ClientGroup::Npc
                    && !hit.label.contains("Name Tag")
                {
                    point = Some(Point::new(rect.x + x, rect.y + y));
                    break 'scan;
                }
            }
        }
        if let Some(point) = point {
            h.pointer_move(point);
            let _ = h.render();
        }
        save_app_screenshot(&mut h, &format!("r7-drag-paint-edit-offsets-{size}.png"));
    }
}

#[test]
fn r7_paint_client_view_sits_beside_canvas_on_by_default() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r7-client-view-layout") else {
        eprintln!(
            "skipping r7_paint_client_view_sits_beside_canvas_on_by_default: test data is missing"
        );
        return;
    };
    let key = open_paint(&mut h, "gfx021", 7);
    let _ = h.render();
    assert!(
        h.find::<bevel::Viewport<Msg, eostudio_render::gpu::SceneViewport>>("In Game Preview")
            .is_none(),
        "the small Preview box in the right column is gone"
    );
    assert!(
        h.find::<bevel::Viewport<Msg, eostudio_render::gpu::SceneViewport>>("Client View")
            .is_some(),
        "a real Client View sits beside the canvas by default"
    );
    let button = h
        .find::<Button<Msg>>("Client View")
        .expect("Paint toolbar has a Client View button");
    let (canvas_before, client_before, divider, layers_rect, side_rect) = {
        let paint = paint_doc(&h, &key);
        (
            h.widget_rect(paint.canvas).expect("canvas"),
            h.widget_rect(paint.client_panel).expect("client panel"),
            h.widget_rect(paint.client_divider).expect("divider"),
            h.widget_rect(paint.layers_scroll).expect("layers"),
            h.widget_rect(paint.side_panel).expect("side panel"),
        )
    };
    assert!(
        (canvas_before.width - client_before.width).abs() <= 2,
        "canvas and client view split half and half: {canvas_before:?} / {client_before:?}"
    );
    assert!(
        layers_rect.y - side_rect.y <= 24 && layers_rect.height >= side_rect.height / 2,
        "the layers list takes the removed Preview box's room: {layers_rect:?} in {side_rect:?}"
    );
    // Dragging the divider resizes both sides and saves the position.
    let from = Point::new(divider.x + divider.width / 2, divider.y + 120);
    let to = Point::new(from.x - 36, from.y);
    h.drag(from, to);
    let _ = h.render();
    let canvas_after = h.widget_rect(paint_doc(&h, &key).canvas).expect("canvas");
    let client_after = h
        .widget_rect(paint_doc(&h, &key).client_panel)
        .expect("client panel");
    assert!(
        canvas_after.width + 24 <= canvas_before.width
            && client_after.width >= client_before.width + 24,
        "dragging the divider left narrows the canvas and widens Client View: {canvas_before:?}/{client_before:?} -> {canvas_after:?}/{client_after:?}"
    );
    let saved_split = h
        .app()
        .settings
        .paint_client_split
        .expect("divider position saved in settings");
    assert_eq!(
        crate::settings::Settings::load().paint_client_split,
        Some(saved_split)
    );
    // The button and View menu command toggle the view and remember it.
    h.click_widget(button);
    let _ = h.render();
    assert!(
        !h.app().settings.paint_client_view,
        "button hides Client View"
    );
    let client_handle = paint_doc(&h, &key).client_panel;
    assert!(
        h.widget_rect(client_handle).is_none(),
        "the client panel is hidden"
    );
    assert!(
        !crate::settings::Settings::load().paint_client_view,
        "off state is saved in settings"
    );
    h.send(Msg::View(ViewMsg::ToggleClientView));
    let _ = h.render();
    assert!(
        h.app().settings.paint_client_view,
        "View command shows it again"
    );
    let client_handle = paint_doc(&h, &key).client_panel;
    assert!(
        h.widget_rect(client_handle).is_some(),
        "the client panel is visible again"
    );
}

#[test]
fn r7_paint_client_view_renders_the_real_map_and_subject() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-scene") else {
        eprintln!(
            "skipping r7_paint_client_view_renders_the_real_map_and_subject: test data is missing"
        );
        return;
    };
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .next()
        .expect("an NPC entry");
    let key = open_paint(&mut h, "gfx021", entry.id);
    let _ = h.render();
    let walk = paint_doc(&h, &key)
        .frames
        .iter()
        .position(|frame| frame.caption.starts_with("Walk Down"))
        .expect("a walk frame");
    let cell = paint_doc(&h, &key)
        .frame_cell_center(walk)
        .expect("frame cell");
    h.send(Msg::Paint(PaintMsg::FrameMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            cell,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    let view = paint_doc(&h, &key).client_view;
    let scene = h.ui()[view].renderer().scene().clone();
    let camera = h.ui()[view].renderer().camera();
    assert!(
        scene.sprites.iter().any(|sprite| sprite.src.gfx == 3),
        "the Client View draws the real map ground layer, got {} sprites",
        scene.sprites.len()
    );
    assert!(
        scene.sprites.iter().all(|sprite| sprite.src.gfx != 0),
        "the Client View hides editor markers"
    );
    let frame_resource = paint_doc(&h, &key).frames[walk].resource;
    assert!(
        scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == eostudio_render::BitmapRef::new(21, frame_resource)),
        "the Client View shows the NPC frame being painted on the sample tile"
    );
    assert_eq!(camera.zoom_percent(), 200, "Client View starts at 200%");
    assert_eq!(scene.clear, Some(eostudio_core::gfx_lib::CLIENT_BACKGROUND));
}

#[test]
fn r7_paint_client_view_defaults_to_a_real_map_tile_and_plain_grass_fallback() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-place") else {
        eprintln!(
            "skipping r7_paint_client_view_defaults_to_a_real_map_tile_and_plain_grass_fallback: test data is missing"
        );
        return;
    };
    let view = crate::client_view::ClientView::new();
    let place = view
        .resolved_place(&project)
        .expect("a project with maps samples a real map tile");
    let map = project
        .map_documents
        .get(&place.map)
        .expect("the sample map exists");
    let schema = project.map_schema().expect("map schema");
    let (width, height) = eostudio_core::map_model::map_tile_size(map, schema);
    assert!(place.x >= 0 && place.x < width && place.y >= 0 && place.y < height);
    // A remembered place survives opening and stays on its map.
    let remembered = crate::client_view::ClientPlace {
        map: place.map.clone(),
        x: 0,
        y: 0,
    };
    let mut view = crate::client_view::ClientView::new();
    view.place = Some(remembered.clone());
    assert_eq!(view.resolved_place(&project), Some(remembered));
    // The Client View opens on the first map at 200%.
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .next()
        .expect("an NPC entry");
    let key = open_paint(&mut h, "gfx021", entry.id);
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).client_state.zoom, 200);
}

#[test]
fn r7_paint_client_view_paperdoll_uses_outfit_and_own_piece() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-paperdoll")
    else {
        eprintln!(
            "skipping r7_paint_client_view_paperdoll_uses_outfit_and_own_piece: test data is missing"
        );
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let armor_key =
        super::items::outfit_slot_candidates(&project, &source, crate::outfit::OutfitSlot::Armor)
            .into_iter()
            .next()
            .expect("an armor item");
    let hat_key =
        super::items::outfit_slot_candidates(&project, &source, crate::outfit::OutfitSlot::Hat)
            .into_iter()
            .next()
            .expect("a hat item");
    let hat_value = {
        let record = &project.tables["items"][&hat_key];
        eostudio_render::doll_from_item(
            record,
            project.schema("items").expect("items schema"),
            eostudio_render::EquipSlot::Hat,
        )
        .expect("hat doll graphic")
        .value
    };
    let paint_key = open_paint(&mut h, "gfx015", hat_value as u32);
    let _ = h.render();
    let view = paint_doc(&h, &paint_key).client_view;
    let first_scene = h.ui()[view].renderer().scene().clone();
    let first_cell = first_scene
        .sprites
        .iter()
        .find(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX)
        .expect("paperdoll client view draws a composed character cell")
        .src;
    assert!(
        first_scene.sprites.iter().any(|sprite| sprite.src.gfx == 3),
        "the character stands on the real map"
    );
    let first_pixels = source
        .pixels(first_cell)
        .expect("composed cell pixels")
        .clone();
    assert!(
        first_pixels
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[..3] != [0, 0, 0]),
        "the painted hat piece is visible in the composed cell"
    );
    // Choosing another worn piece updates the live Paperdoll Client View.
    let item_doc = m47_v1_open_record(&mut h, "items", &hat_key);
    let _ = h.render();
    super::items::pick_outfit_with_picker(
        &mut h,
        &item_doc,
        &project,
        crate::outfit::OutfitSlot::Armor,
        &armor_key,
    );
    let _ = h.render();
    let second_scene = h.ui()[view].renderer().scene().clone();
    let second_cell = second_scene
        .sprites
        .iter()
        .find(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX)
        .expect("composed character cell after outfit change")
        .src;
    let second_pixels = source
        .pixels(second_cell)
        .expect("updated composed cell pixels")
        .clone();
    assert_ne!(
        first_pixels.pixels, second_pixels.pixels,
        "the Client View shows the chosen armor piece"
    );
    // The own piece overrides its slot: a different hat sheet composes differently.
    let hats: Vec<u32> = gfx_lib::group_entries("gfx015", &project.gfx_ids("gfx015"))
        .into_iter()
        .map(|entry| entry.id)
        .filter(|id| *id != hat_value as u32)
        .take(1)
        .collect();
    if let Some(other_hat) = hats.first() {
        let other_key = open_paint(&mut h, "gfx015", *other_hat);
        let _ = h.render();
        let other_view = paint_doc(&h, &other_key).client_view;
        let other_scene = h.ui()[other_view].renderer().scene().clone();
        let other_cell = other_scene
            .sprites
            .iter()
            .find(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX)
            .expect("other hat composed cell")
            .src;
        let other_pixels = source
            .pixels(other_cell)
            .expect("other cell pixels")
            .clone();
        assert_ne!(
            second_pixels.pixels, other_pixels.pixels,
            "the sheet being painted overrides its own slot"
        );
    }
}

#[test]
fn r7_paint_client_view_body_and_ground_item_follow_the_painted_frame() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-body-item")
    else {
        eprintln!(
            "skipping r7_paint_client_view_body_and_ground_item_follow_the_painted_frame: test data is missing"
        );
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let body_key = open_paint(&mut h, "gfx008", 0);
    let _ = h.render();
    let view = paint_doc(&h, &body_key).client_view;
    let body_scene = h.ui()[view].renderer().scene().clone();
    let cell_of = |scene: &eostudio_render::Scene| {
        scene
            .sprites
            .iter()
            .find(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX)
            .expect("body client view draws a composed character")
            .src
    };
    let female_cell = cell_of(&body_scene);
    let female = source
        .pixels(female_cell)
        .expect("female body cell")
        .clone();
    let male_left = paint_doc(&h, &body_key)
        .frames
        .iter()
        .position(|frame| frame.caption.starts_with("Stand Male Left"))
        .expect("a male left stand frame");
    let cell = paint_doc(&h, &body_key)
        .frame_cell_center(male_left)
        .expect("frame cell");
    h.send(Msg::Paint(PaintMsg::FrameMouse {
        doc: body_key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            cell,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    let male_scene = h.ui()[view].renderer().scene().clone();
    let male_cell = cell_of(&male_scene);
    let male = source.pixels(male_cell).expect("male body cell").clone();
    assert_ne!(
        female.pixels, male.pixels,
        "the body Client View follows the frame's gender and facing"
    );

    let item_entry = gfx_lib::group_entries("gfx023", &project.gfx_ids("gfx023"))
        .into_iter()
        .find(|entry| {
            source
                .size(eostudio_render::BitmapRef::new(23, 2 * entry.id + 99))
                .is_some()
        })
        .expect("an item entry with a ground graphic");
    let item_key = open_paint(&mut h, "gfx023", item_entry.id);
    let _ = h.render();
    let item_view = paint_doc(&h, &item_key).client_view;
    let item_scene = h.ui()[item_view].renderer().scene().clone();
    let expected = eostudio_render::BitmapRef::new(23, 2 * item_entry.id + 99);
    assert!(
        item_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == expected),
        "the ground item is drawn on the sample tile"
    );
}

#[test]
fn r7_paint_client_view_spell_effect_stacks_behind_character_then_front() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-effect") else {
        eprintln!(
            "skipping r7_paint_client_view_spell_effect_stacks_behind_character_then_front: test data is missing"
        );
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let effect = gfx_lib::group_entries("gfx024", &project.gfx_ids("gfx024"))
        .into_iter()
        .find(|entry| {
            let Ok(id) = u8::try_from(entry.id.saturating_sub(1)) else {
                return false;
            };
            let Some(layers) = eostudio_core::gfx_ids::spell_effect_layers(i64::from(entry.id))
            else {
                return false;
            };
            eostudio_render::effects::EffectLayer::ALL
                .iter()
                .all(|layer| {
                    eostudio_render::effects::effect_layer_enabled(id, *layer)
                        && layers[layer.resource_offset() as usize] > 0
                        && source
                            .size(eostudio_render::BitmapRef::new(
                                24,
                                layers[layer.resource_offset() as usize],
                            ))
                            .is_some()
                })
        })
        .expect("an effect entry with all three layers");
    let key = open_paint(&mut h, "gfx024", effect.id);
    let _ = h.render();
    let view = paint_doc(&h, &key).client_view;
    let scene = h.ui()[view].renderer().scene().clone();
    let layers = eostudio_core::gfx_ids::spell_effect_layers(i64::from(effect.id)).expect("layers");
    let behind = eostudio_render::BitmapRef::new(24, layers[0]);
    let blend = eostudio_render::BitmapRef::new(24, layers[1]);
    let front = eostudio_render::BitmapRef::new(24, layers[2]);
    let behind_at = scene
        .sprites
        .iter()
        .position(|sprite| sprite.src == behind)
        .expect("behind layer");
    let cell_at = scene
        .sprites
        .iter()
        .position(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX)
        .expect("character under the effect");
    let blend_sprite = scene
        .sprites
        .iter()
        .position(|sprite| sprite.src == blend)
        .expect("blend layer");
    let front_at = scene
        .sprites
        .iter()
        .position(|sprite| sprite.src == front)
        .expect("front layer");
    assert!(
        behind_at < cell_at && cell_at < blend_sprite && cell_at < front_at,
        "effect layer order is Behind, character, then Blend/Front"
    );
    assert_eq!(
        scene.sprites[blend_sprite].blend,
        eostudio_render::Blend::Half,
        "the blend layer uses half blending"
    );
}

#[test]
fn r7_paint_client_view_map_graphics_patterns_and_shared_layer_choices() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-map") else {
        eprintln!(
            "skipping r7_paint_client_view_map_graphics_patterns_and_shared_layer_choices: test data is missing"
        );
        return;
    };
    assert_eq!(
        crate::client_view::layer_choices(&project, "gfx003"),
        vec!["ground".to_owned(), "top".to_owned()]
    );
    assert_eq!(
        crate::client_view::layer_choices(&project, "gfx005"),
        vec!["overlay".to_owned(), "overlay2".to_owned()]
    );
    assert_eq!(
        crate::client_view::layer_choices(&project, "gfx006"),
        vec!["down_wall".to_owned(), "right_wall".to_owned()]
    );
    let schema = project.map_schema().expect("map schema");
    let layers = &schema.map.as_ref().expect("map schema").graphic_layers;
    let ground = layers.iter().find(|layer| layer.key == "ground").unwrap();
    let top = layers.iter().find(|layer| layer.key == "top").unwrap();
    let objects = layers.iter().find(|layer| layer.key == "objects").unwrap();
    let down_wall = layers
        .iter()
        .find(|layer| layer.key == "down_wall")
        .unwrap();
    let right_wall = layers
        .iter()
        .find(|layer| layer.key == "right_wall")
        .unwrap();
    let ground_cells = crate::client_view::map_graphic_cells(ground, (6, 7));
    assert_eq!(ground_cells.len(), 25, "ground shows a 5x5 patch");
    assert!(ground_cells.contains(&(4, 5)) && ground_cells.contains(&(8, 9)));
    assert_eq!(
        crate::client_view::map_graphic_cells(top, (6, 7)),
        vec![(6, 7)],
        "other layers show one tile"
    );
    assert_eq!(
        crate::client_view::map_graphic_cells(objects, (6, 7)),
        vec![(6, 7)]
    );
    let down_cells = crate::client_view::map_graphic_cells(down_wall, (6, 7));
    assert_eq!(down_cells.len(), 3, "walls show a run of three tiles");
    assert_eq!(down_cells, vec![(6, 7), (7, 7), (8, 7)]);
    let right_cells = crate::client_view::map_graphic_cells(right_wall, (6, 7));
    assert_eq!(right_cells, vec![(6, 7), (6, 8), (6, 9)]);
    let (_, default_layer) = crate::client_view::resolved_layer(&project, "gfx006", None).unwrap();
    assert_eq!(default_layer.key, "down_wall");
    let (_, chosen) =
        crate::client_view::resolved_layer(&project, "gfx006", Some("right_wall")).unwrap();
    assert_eq!(chosen.key, "right_wall");

    // Opening a shared tile library shows the painted tile on the map.
    let tile = gfx_lib::group_entries("gfx003", &project.gfx_ids("gfx003"))
        .into_iter()
        .find(|entry| entry.id >= 101)
        .expect("a map tile entry");
    let key = open_paint(&mut h, "gfx003", tile.id);
    let _ = h.render();
    let view = paint_doc(&h, &key).client_view;
    let scene = h.ui()[view].renderer().scene().clone();
    assert!(
        scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == eostudio_render::BitmapRef::new(3, tile.id)),
        "the painted tile is placed in its map layer"
    );
}

#[test]
fn r7_paint_client_view_interface_picture_is_1x_on_black_without_map() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-picture") else {
        eprintln!(
            "skipping r7_paint_client_view_interface_picture_is_1x_on_black_without_map: test data is missing"
        );
        return;
    };
    let file = ["gfx001", "gfx002"]
        .into_iter()
        .find(|file| !project.gfx_ids(file).is_empty())
        .expect("an interface library");
    let id = project.gfx_ids(file)[0];
    let key = open_paint(&mut h, file, id);
    let _ = h.render();
    let view = paint_doc(&h, &key).client_view;
    let scene = h.ui()[view].renderer().scene().clone();
    let camera = h.ui()[view].renderer().camera();
    assert_eq!(camera.zoom_percent(), 100, "interface pictures draw at 1x");
    assert_eq!(camera.x, 0.0);
    assert_eq!(camera.y, 0.0);
    assert_eq!(scene.clear, Some(eostudio_core::gfx_lib::CLIENT_BACKGROUND));
    assert_eq!(scene.sprites.len(), 1, "no map is drawn behind a picture");
    let gfx = u16::try_from(gfx_lib::library_number(file).unwrap()).unwrap();
    assert_eq!(
        scene.sprites[0].src,
        eostudio_render::BitmapRef::new(gfx, id)
    );
    assert_eq!(scene.sprites[0].dst, (0, 0));
    assert!(scene.sprites.iter().all(|sprite| sprite.src.gfx != 3));
}

#[test]
fn r7_paint_client_view_repaints_live_when_painting_a_map_tile() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-live-map") else {
        eprintln!(
            "skipping r7_paint_client_view_repaints_live_when_painting_a_map_tile: test data is missing"
        );
        return;
    };
    let tile = gfx_lib::group_entries("gfx003", &project.gfx_ids("gfx003"))
        .into_iter()
        .find(|entry| entry.id >= 101)
        .expect("a map tile entry");
    let key = open_paint(&mut h, "gfx003", tile.id);
    let _ = h.render();
    let frame = frame_snap(&h, &key, 0);
    let view = paint_doc(&h, &key).client_view;
    let view_rect = h.widget_rect(view).expect("client view visible");
    let before = h.render();
    // Paint a red dot at the centre of the tile frame.
    let local_x = (frame.rect.x + frame.rect.width / 2).min(frame.rect.width.saturating_sub(1));
    let local_y = (frame.rect.y + frame.rect.height / 2).min(frame.rect.height.saturating_sub(1));
    paint_pixel_click(&mut h, &key, local_x, local_y);
    let after = h.render();
    let mut changed = 0usize;
    let x0 = view_rect.x.max(0) as u32;
    let y0 = view_rect.y.max(0) as u32;
    let x1 = (view_rect.right()).min(before.width as i32).max(0) as u32;
    let y1 = (view_rect.bottom()).min(before.height as i32).max(0) as u32;
    for y in y0..y1 {
        for x in x0..x1 {
            if before.pixel(x, y) != after.pixel(x, y) {
                changed += 1;
            }
        }
    }
    assert!(
        changed > 0,
        "the Client View repaints the painted map tile live ({changed} pixels changed in {view_rect:?})"
    );
}

#[test]
fn r7_paint_client_view_caches_the_map_through_strokes_layers_and_undo() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-cache") else {
        eprintln!(
            "skipping r7_paint_client_view_caches_the_map_through_strokes_layers_and_undo: test data is missing"
        );
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let hat_key =
        super::items::outfit_slot_candidates(&project, &source, crate::outfit::OutfitSlot::Hat)
            .into_iter()
            .next()
            .expect("a hat item");
    let hat_value = {
        let record = &project.tables["items"][&hat_key];
        eostudio_render::doll_from_item(
            record,
            project.schema("items").expect("items schema"),
            eostudio_render::EquipSlot::Hat,
        )
        .expect("hat doll graphic")
        .value
    };
    let key = open_paint(&mut h, "gfx015", hat_value as u32);
    let _ = h.render();
    let view = paint_doc(&h, &key).client_view;
    let cell_pixels = |h: &mut Harness<App>| {
        let scene = h.ui()[view].renderer().scene();
        let sprite = scene
            .sprites
            .iter()
            .find(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX)
            .expect("composed character cell");
        source
            .pixels(sprite.src)
            .expect("cell pixels")
            .pixels
            .clone()
    };
    let initial_pixels = cell_pixels(&mut h);
    let initial_stats = paint_doc(&h, &key).client_state.stats();
    assert!(
        initial_stats.map_builds >= 1,
        "the map scene is built for the initial view"
    );
    assert_eq!(initial_stats.scene_builds, initial_stats.map_builds);

    // Start a brush stroke; the Client View updates live before mouse-up.
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Pencil,
    }));
    let frame = frame_snap(&h, &key, 0);
    let from = (frame.rect.x + 2, frame.rect.y + frame.rect.height / 2);
    let to = (frame.rect.right() - 2, from.1);
    let a = paint_doc(&h, &key).canvas_point_for_pixel(from.0, from.1);
    let b = paint_doc(&h, &key).canvas_point_for_pixel(to.0, to.1);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        a,
        bevel::MouseButton::Left,
    );
    send_mouse(&mut h, &key, MouseKind::Move, b, bevel::MouseButton::Left);
    let _ = h.render();
    let during_pixels = cell_pixels(&mut h);
    assert_ne!(
        during_pixels, initial_pixels,
        "the Client View shows the stroke while it is in progress"
    );
    let during_stats = paint_doc(&h, &key).client_state.stats();
    assert_eq!(
        during_stats.map_builds, initial_stats.map_builds,
        "a stroke step does not rebuild the map scene"
    );
    assert_eq!(during_stats.scene_builds, initial_stats.scene_builds);
    assert!(during_stats.live_updates > initial_stats.live_updates);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        b,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    let painted_pixels = cell_pixels(&mut h);

    // Hiding the active layer changes the Client View without rebuilding the map.
    let eye = paint_doc(&h, &key).layer_row_point(0, true);
    h.send(Msg::Paint(PaintMsg::LayerMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            eye,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    let hidden_pixels = cell_pixels(&mut h);
    assert_ne!(
        hidden_pixels, painted_pixels,
        "hiding the layer updates the Client View"
    );
    let hidden_stats = paint_doc(&h, &key).client_state.stats();
    assert_eq!(hidden_stats.map_builds, initial_stats.map_builds);
    let eye = paint_doc(&h, &key).layer_row_point(0, true);
    h.send(Msg::Paint(PaintMsg::LayerMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            eye,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    assert_eq!(
        cell_pixels(&mut h),
        painted_pixels,
        "showing the layer restores the painted Client View"
    );

    // Undo restores the earlier Client View pixels and still reuses the map
    // (the two visibility toggles and the stroke are three undo steps).
    for _ in 0..3 {
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
    }
    assert_eq!(
        cell_pixels(&mut h),
        initial_pixels,
        "undo restores the Client View"
    );
    let undo_stats = paint_doc(&h, &key).client_state.stats();
    assert_eq!(undo_stats.map_builds, initial_stats.map_builds);
    assert_eq!(undo_stats.scene_builds, initial_stats.scene_builds);
}

#[test]
fn r7_paint_client_view_map_tile_stroke_caches_map_and_repaints_only_the_tile() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-tile-cache")
    else {
        eprintln!(
            "skipping r7_paint_client_view_map_tile_stroke_caches_map_and_repaints_only_the_tile: test data is missing"
        );
        return;
    };
    let tile = gfx_lib::group_entries("gfx003", &project.gfx_ids("gfx003"))
        .into_iter()
        .find(|entry| entry.id >= 101)
        .expect("a map tile entry");
    let key = open_paint(&mut h, "gfx003", tile.id);
    let _ = h.render();
    let view = paint_doc(&h, &key).client_view;
    let stats = paint_doc(&h, &key).client_state.stats();
    assert!(stats.map_builds >= 1, "the map scene is built initially");
    let frame = frame_snap(&h, &key, 0);
    let before_prepared = h.ui()[view].renderer().prepared_frames();
    let local_x = (frame.rect.x + frame.rect.width / 2).min(frame.rect.width.saturating_sub(1));
    let local_y = (frame.rect.y + frame.rect.height / 2).min(frame.rect.height.saturating_sub(1));
    paint_pixel_click(&mut h, &key, local_x, local_y);
    let _ = h.render();
    let after = paint_doc(&h, &key).client_state.stats();
    assert_eq!(
        after.map_builds, stats.map_builds,
        "painting a map tile repaints through the atlas without rebuilding the map scene"
    );
    assert_eq!(after.scene_builds, stats.scene_builds);
    assert!(after.live_updates > stats.live_updates);
    assert!(
        h.ui()[view].renderer().prepared_frames() > before_prepared,
        "invalidating the painted bitmap re-prepares the viewport even with an identical scene"
    );
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_paint_client_view_stroke_step_keeps_map_cached() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-perf") else {
        eprintln!(
            "skipping perf_paint_client_view_stroke_step_keeps_map_cached: test data is missing"
        );
        return;
    };
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .find(|entry| {
            eostudio_core::gfx_sheet::sheet_frames(
                "gfx021",
                entry.id,
                &entry.resources,
                &|resource| {
                    let source = h.app().bitmaps.as_ref()?;
                    source.size(eostudio_render::BitmapRef::new(21, resource))
                },
            )
            .iter()
            .any(|frame| frame.caption == "Walk Down 2")
        })
        .expect("an NPC sheet with a walk frame");
    let key = open_paint(&mut h, "gfx021", entry.id);
    let walk = paint_doc(&h, &key)
        .frames
        .iter()
        .position(|frame| frame.caption == "Walk Down 2")
        .expect("Walk Down 2 frame");
    let cell = paint_doc(&h, &key)
        .frame_cell_center(walk)
        .expect("frame cell");
    h.send(Msg::Paint(PaintMsg::FrameMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            cell,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Brush,
    }));
    h.send(Msg::Paint(PaintMsg::BrushSize {
        doc: key.clone(),
        size: 2,
    }));
    let _ = h.render();
    let stats = paint_doc(&h, &key).client_state.stats();
    let start = paint_doc(&h, &key).canvas_point_for_pixel(2, 2);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        start,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    const WARMUP: usize = 3;
    const MOVES: usize = 20;
    let mut steps = Vec::with_capacity(MOVES);
    for index in 0..(WARMUP + MOVES) {
        let point = Point::new(start.x + (index as i32) % 7, start.y + (index as i32) / 7);
        let started = Instant::now();
        send_mouse(
            &mut h,
            &key,
            MouseKind::Move,
            point,
            bevel::MouseButton::Left,
        );
        let _ = h.render();
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        if index >= WARMUP {
            steps.push(elapsed);
        }
    }
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        start,
        bevel::MouseButton::Left,
    );
    let avg = steps.iter().sum::<f64>() / steps.len().max(1) as f64;
    let max = steps.iter().copied().fold(0.0, f64::max);
    let after = paint_doc(&h, &key).client_state.stats();
    eprintln!(
        "perf paint Client View stroke step: avg {avg:.3} ms max {max:.3} ms; map builds {} -> {}",
        stats.map_builds, after.map_builds
    );
    assert_eq!(
        after.map_builds, stats.map_builds,
        "stroke steps reuse the cached map scene"
    );
    assert_eq!(after.scene_builds, stats.scene_builds);
    perf_budget(
        "paint stroke step with Client View (event + frame paint)",
        avg,
        8.0,
        true,
    );
}

#[test]
fn r7_paint_client_view_toolbar_is_one_row_and_drives_view_settings() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-toolbar") else {
        eprintln!(
            "skipping r7_paint_client_view_toolbar_is_one_row_and_drives_view_settings: test data is missing"
        );
        return;
    };
    let form = h.app().form;
    h.ui().set_form_size(form, 1024, 768);
    let _ = h.render();
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .next()
        .expect("an NPC entry");
    let key = open_paint(&mut h, "gfx021", entry.id);
    let _ = h.render();
    let walk = paint_doc(&h, &key)
        .frames
        .iter()
        .position(|frame| frame.caption.starts_with("Walk Down"))
        .expect("a walk frame");
    let cell = paint_doc(&h, &key)
        .frame_cell_center(walk)
        .expect("frame cell");
    h.send(Msg::Paint(PaintMsg::FrameMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            cell,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    let _ = h.render();
    let names = [
        "Client Zoom Out",
        "Client View Zoom",
        "Client Zoom In",
        "Client Fit",
        "Client Grid",
        "Client Play",
        "Client Direction Down",
        "Client Direction Left",
        "Client Direction Up",
        "Client Direction Right",
        "Map and Coordinates",
        "Random Place",
    ];
    let buttons: Vec<_> = names
        .iter()
        .map(|name| {
            h.find::<Button<Msg>>(name)
                .unwrap_or_else(|| panic!("toolbar button {name}"))
        })
        .collect();
    let mut ys = BTreeSet::new();
    for (name, handle) in names.iter().zip(buttons.iter()) {
        let rect = h
            .widget_rect(*handle)
            .unwrap_or_else(|| panic!("{name} laid out at 1024"));
        assert!(rect.width > 0 && rect.height > 0, "{name} visible");
        assert!(
            rect.x >= 0 && rect.x + rect.width <= 1024,
            "{name} fits window: {rect:?}"
        );
        ys.insert(rect.y);
        let hint = h.ui()[*handle].hint_text();
        assert!(!hint.is_empty(), "{name} has a short tooltip");
        assert!(
            !hint.contains('\n') && hint.chars().count() <= 80,
            "{name} hint: {hint:?}"
        );
    }
    assert_eq!(
        ys.len(),
        1,
        "all Client View toolbar controls share one row: {ys:?}"
    );
    let view = paint_doc(&h, &key).client_view;
    assert!(
        h.ui()[view].hint_text().is_empty(),
        "no help tooltip over the Client View"
    );
    let project_key =
        crate::settings::Settings::project_key(&h.app().open.as_ref().expect("open").path);
    let zoom_button = h
        .find::<Button<Msg>>("Client View Zoom")
        .expect("zoom percentage");
    let zoom_in_button = h.find::<Button<Msg>>("Client Zoom In").expect("zoom in");
    let zoom_out_button = h.find::<Button<Msg>>("Client Zoom Out").expect("zoom out");
    let fit_button = h.find::<Button<Msg>>("Client Fit").expect("fit");
    let grid_button = h.find::<Button<Msg>>("Client Grid").expect("grid");
    let play_button = h.find::<Button<Msg>>("Client Play").expect("play");
    let left_button = h
        .find::<Button<Msg>>("Client Direction Left")
        .expect("direction left");

    h.click_widget(zoom_in_button);
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).client_state.zoom, 300);
    assert_eq!(h.ui()[zoom_button].caption(), "300%");
    assert_eq!(
        crate::settings::Settings::load()
            .paint_client_for(&project_key)
            .zoom,
        Some(300),
        "zoom persists per project"
    );
    assert_eq!(h.ui()[view].renderer().camera().zoom_percent(), 300);
    h.click_widget(zoom_out_button);
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).client_state.zoom, 200);
    h.click_widget(zoom_in_button);
    let _ = h.render();
    h.click_widget(fit_button);
    let _ = h.render();
    let fitted = paint_doc(&h, &key).client_state.zoom;
    assert!(
        fitted >= 100 && fitted.is_multiple_of(100),
        "Fit uses a whole zoom: {fitted}"
    );
    assert_eq!(h.ui()[zoom_button].caption(), format!("{fitted}%"));

    // Grid toggles the tile grid overlay and saves per project.
    assert!(h.ui()[view].renderer().scene().lines.is_empty());
    h.click_widget(grid_button);
    let _ = h.render();
    assert!(paint_doc(&h, &key).client_state.grid);
    assert!(
        !h.ui()[view].renderer().scene().lines.is_empty(),
        "Grid draws the tile grid"
    );
    assert_eq!(
        crate::settings::Settings::load()
            .paint_client_for(&project_key)
            .grid,
        Some(true)
    );
    h.click_widget(grid_button);
    let _ = h.render();
    assert!(!paint_doc(&h, &key).client_state.grid);

    // Play animates the viewport and drives the map/subject clock.
    h.click_widget(play_button);
    let _ = h.render();
    assert!(paint_doc(&h, &key).client_state.playing);
    assert!(
        h.ui()[view].is_animating(),
        "Play starts viewport animation"
    );
    h.send(Msg::Paint(PaintMsg::ClientEvent {
        doc: key.clone(),
        event: crate::client_view::ClientViewEvent::Frame {
            since: std::time::Duration::from_millis(1200),
        },
    }));
    let _ = h.render();
    assert!(paint_doc(&h, &key).client_state.clock.ticks() > 0);
    h.click_widget(play_button);
    let _ = h.render();
    assert!(!paint_doc(&h, &key).client_state.playing);
    assert!(
        !h.ui()[view].is_animating(),
        "pausing stops viewport animation"
    );

    // Direction buttons face the subject and update the checked state.
    let before = h.ui()[view].renderer().scene().clone();
    h.click_widget(left_button);
    let _ = h.render();
    assert_eq!(
        paint_doc(&h, &key).client_state.direction_override,
        Some(eostudio_render::Direction::Left)
    );
    assert!(h.ui()[left_button].is_checked());
    let after = h.ui()[view].renderer().scene().clone();
    assert_ne!(before.sprites, after.sprites, "direction turns the NPC");
}

#[test]
fn r7_paint_client_view_shared_library_has_a_layer_chooser() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-layers-ui")
    else {
        eprintln!(
            "skipping r7_paint_client_view_shared_library_has_a_layer_chooser: test data is missing"
        );
        return;
    };
    let wall = gfx_lib::group_entries("gfx006", &project.gfx_ids("gfx006"))
        .into_iter()
        .find(|entry| entry.id >= 101)
        .expect("a wall entry");
    let key = open_paint(&mut h, "gfx006", wall.id);
    let _ = h.render();
    let layer_button = h
        .find::<Button<Msg>>("Map Layer")
        .expect("shared library has a layer chooser");
    assert!(h.widget_rect(layer_button).is_some());
    assert!(
        h.ui()[layer_button].hint_text().contains("Down Wall"),
        "tooltip names the current layer: {}",
        h.ui()[layer_button].hint_text()
    );
    let view = paint_doc(&h, &key).client_view;
    let before = h.ui()[view].renderer().scene().clone();
    h.click_widget(layer_button);
    let _ = h.render();
    assert_eq!(
        paint_doc(&h, &key).client_state.layer.as_deref(),
        Some("right_wall")
    );
    assert!(
        h.ui()[layer_button].hint_text().contains("Right Wall"),
        "tooltip follows the chosen layer"
    );
    // A heavy map build may finish on a background task; wait for the new scene.
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let _ = h.render();
        if h.ui()[view].renderer().scene().sprites != before.sprites {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "layer choice redraws the subject"
        );
        let _ = h.wait_for_message(Duration::from_millis(20));
    }
    let after = h.ui()[view].renderer().scene().clone();
    assert_ne!(
        before.sprites, after.sprites,
        "layer choice redraws the subject"
    );
    // A non-shared library has no layer chooser.
    let npc = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .next()
        .expect("an NPC entry");
    let npc_key = open_paint(&mut h, "gfx021", npc.id);
    let _ = h.render();
    let npc_layer = paint_doc(&h, &npc_key).client_toolbar.layer;
    assert!(
        h.widget_rect(npc_layer).is_none(),
        "no chooser for one-layer files"
    );
}

#[test]
fn r7_paint_client_view_pans_zooms_clicks_tiles_and_remembers_the_place() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-gestures") else {
        eprintln!(
            "skipping r7_paint_client_view_pans_zooms_clicks_tiles_and_remembers_the_place: test data is missing"
        );
        return;
    };
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .next()
        .expect("an NPC entry");
    let key = open_paint(&mut h, "gfx021", entry.id);
    let _ = h.render();
    let view = paint_doc(&h, &key).client_view;
    let rect = h.widget_rect(view).expect("client view visible");
    let point = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    let project_key =
        crate::settings::Settings::project_key(&h.app().open.as_ref().expect("open").path);

    // Wheel zooms in whole levels around the pointer.
    h.wheel(point, 1);
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).client_state.zoom, 300);
    h.wheel(point, -1);
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).client_state.zoom, 200);
    // Pinch zooms in and out.
    h.pinch(point, 0.2);
    let _ = h.render();
    assert_eq!(paint_doc(&h, &key).client_state.zoom, 300);
    let zoom = paint_doc(&h, &key).client_state.zoom;
    assert_eq!(zoom, 300);

    // Two-finger scroll pans instead of zooming.
    let camera_before = paint_doc(&h, &key).client_state.camera;
    h.wheel_pixels(point, 12.0, 6.0);
    let _ = h.render();
    let camera_after = paint_doc(&h, &key).client_state.camera;
    assert_ne!(
        camera_before, camera_after,
        "two-finger scroll pans the view"
    );
    assert_eq!(paint_doc(&h, &key).client_state.zoom, zoom);

    // Right-drag and middle-drag pan 1:1 at the current zoom.
    for button in [bevel::MouseButton::Right, bevel::MouseButton::Middle] {
        let before = paint_doc(&h, &key).client_state.camera.unwrap();
        let start = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
        h.pointer_move(start);
        h.mouse_button(button, true);
        h.pointer_move(Point::new(start.x + 24, start.y + 8));
        h.mouse_button(button, false);
        let _ = h.render();
        let after = paint_doc(&h, &key).client_state.camera.unwrap();
        assert_ne!(before, after, "{button:?} drag pans the view");
    }

    // A left click moves the sample to the tile under the pointer.
    let place_before = paint_doc(&h, &key)
        .client_state
        .resolved_place(&project)
        .expect("sample place");
    let camel = paint_doc(&h, &key)
        .client_state
        .resolved_camera(&project)
        .unwrap();
    let zoom_now = paint_doc(&h, &key).client_state.zoom;
    let mut chosen = None;
    for (dx, dy) in [
        (80, 40),
        (-80, 40),
        (80, -40),
        (-80, -40),
        (120, 0),
        (0, 80),
        (100, 60),
        (-100, 60),
    ] {
        let local = (rect.width / 2 + dx, rect.height / 2 + dy);
        if local.0 < 4 || local.1 < 4 || local.0 >= rect.width - 4 || local.1 >= rect.height - 4 {
            continue;
        }
        let world = (
            (camel.0 + f64::from(local.0) * 100.0 / f64::from(zoom_now)).floor() as i32,
            (camel.1 + f64::from(local.1) * 100.0 / f64::from(zoom_now)).floor() as i32,
        );
        let tile = eostudio_render::map::view_to_tile((0, 0), world);
        if tile != (place_before.x, place_before.y) {
            chosen = Some((Point::new(rect.x + local.0, rect.y + local.1), tile));
            break;
        }
    }
    let (click, expected_tile) = chosen.expect("an off-center tile inside the viewport");
    h.click(click);
    let _ = h.render();
    let place_after = paint_doc(&h, &key)
        .client_state
        .resolved_place(&project)
        .expect("sample place after click");
    assert_eq!(
        (place_after.x, place_after.y),
        expected_tile,
        "left click moves the sample to the tile under the pointer"
    );
    assert_eq!(place_after.map, place_before.map);
    assert_ne!(
        (place_after.x, place_after.y),
        (place_before.x, place_before.y),
        "clicked an off-center tile"
    );
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .map_documents
            .len(),
        project.map_documents.len()
    );
    let saved = crate::settings::Settings::load()
        .paint_client_for(&project_key)
        .place
        .expect("clicked place saved");
    assert_eq!(
        saved,
        crate::client_view::ClientPlace {
            map: place_after.map.clone(),
            x: place_after.x,
            y: place_after.y,
        }
    );
}

#[test]
fn r7_paint_client_view_map_button_uses_the_coordinate_picker() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-place-picker")
    else {
        eprintln!(
            "skipping r7_paint_client_view_map_button_uses_the_coordinate_picker: test data is missing"
        );
        return;
    };
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .next()
        .expect("an NPC entry");
    let key = open_paint(&mut h, "gfx021", entry.id);
    let _ = h.render();
    let button = h
        .find::<Button<Msg>>("Map and Coordinates")
        .expect("Map and Coordinates button");
    h.click_widget(button);
    let _ = h.render();
    let picker = h
        .app()
        .coord_picker
        .as_ref()
        .expect("coordinate picker opened");
    let start_map = picker.map_key.clone();
    let schema = project.map_schema().expect("map schema");
    let map = project.map_documents.get(&start_map).expect("pick map");
    let (width, height) = eostudio_core::map_model::map_tile_size(map, schema);
    let current = paint_doc(&h, &key)
        .client_state
        .resolved_place(&project)
        .expect("current place");
    let target = if current.x > 0 {
        (0, current.y)
    } else {
        (width.min(2).saturating_sub(1), current.y)
    };
    assert!(target.0 >= 0 && target.0 < width && target.1 >= 0 && target.1 < height);
    h.send(Msg::CoordPicker(crate::msg::CoordPickerMsg::CenterOn {
        tile: Some(target),
    }));
    let _ = h.render();
    let picker = h.app().coord_picker.as_ref().expect("picker still open");
    let map_view = &picker.map_view;
    let rect = h.widget_rect(map_view.viewport).expect("picker viewport");
    let (sx, sy) = map_view.tile_screen_point(target);
    h.click(Point::new(rect.x + sx, rect.y + sy));
    let _ = h.render();
    assert!(
        h.app().coord_picker.is_none(),
        "picker closes after picking"
    );
    let place = paint_doc(&h, &key)
        .client_state
        .resolved_place(&project)
        .expect("picked place");
    assert_eq!(
        (place.map.clone(), place.x, place.y),
        (start_map.clone(), target.0, target.1)
    );
    assert_eq!(
        paint_doc(&h, &key).client_state.camera,
        None,
        "picking centers on the chosen tile"
    );
    assert_eq!(
        paint_doc(&h, &key).client_state.resolved_place(&project),
        Some(place)
    );
}

#[test]
fn r7_paint_client_view_random_place_is_seeded_and_never_repeats() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-random") else {
        eprintln!(
            "skipping r7_paint_client_view_random_place_is_seeded_and_never_repeats: test data is missing"
        );
        return;
    };
    let first = crate::client_view::random_place(&project, None, 42).expect("a random place");
    let again = crate::client_view::random_place(&project, None, 42).expect("same random place");
    assert_eq!(first, again, "the same seed picks the same place");
    let schema = project.map_schema().expect("map schema");
    let map = project.map_documents.get(&first.map).expect("valid map");
    let (width, height) = eostudio_core::map_model::map_tile_size(map, schema);
    assert!(first.x >= 0 && first.x < width && first.y >= 0 && first.y < height);
    let mut current = Some(first.clone());
    for seed in 0..20u64 {
        let next = crate::client_view::random_place(&project, current.as_ref(), seed)
            .expect("another random place");
        assert_ne!(
            next,
            *current.as_ref().unwrap(),
            "random place never repeats the current place"
        );
        current = Some(next);
    }
    // The toolbar button moves the sample twice to different places and saves it.
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .next()
        .expect("an NPC entry");
    let key = open_paint(&mut h, "gfx021", entry.id);
    let _ = h.render();
    let button = h
        .find::<Button<Msg>>("Random Place")
        .expect("Random Place button");
    let before = paint_doc(&h, &key)
        .client_state
        .resolved_place(&project)
        .expect("initial place");
    h.click_widget(button);
    let _ = h.render();
    let first_random = paint_doc(&h, &key)
        .client_state
        .resolved_place(&project)
        .expect("first random");
    assert_ne!(first_random, before, "Random Place moves the sample");
    h.click_widget(button);
    let _ = h.render();
    let second_random = paint_doc(&h, &key)
        .client_state
        .resolved_place(&project)
        .expect("second random");
    assert_ne!(second_random, first_random, "no repeat on the next click");
    let project_key =
        crate::settings::Settings::project_key(&h.app().open.as_ref().expect("open").path);
    assert_eq!(
        crate::settings::Settings::load()
            .paint_client_for(&project_key)
            .place,
        Some(second_random)
    );
}

#[test]
fn r7_paint_client_view_loads_a_slow_map_on_a_worker_thread() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-worker") else {
        eprintln!(
            "skipping r7_paint_client_view_loads_a_slow_map_on_a_worker_thread: test data is missing"
        );
        return;
    };
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .next()
        .expect("an NPC entry");
    let key = open_paint(&mut h, "gfx021", entry.id);
    let _ = h.render();
    let before = paint_doc(&h, &key).client_state.stats();
    h.send(Msg::Paint(PaintMsg::ForceAsyncMapForTest {
        doc: key.clone(),
    }));
    // A key-changing action starts the background map load instead of blocking.
    h.send(Msg::Paint(PaintMsg::ClientAction {
        doc: key.clone(),
        action: crate::msg::ClientViewAction::Grid(true),
    }));
    let view = paint_doc(&h, &key).client_view;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while paint_doc(&h, &key).client_state.stats().async_loads == before.async_loads {
        assert!(
            std::time::Instant::now() < deadline,
            "background map load timed out"
        );
        let _ = h.wait_for_message(std::time::Duration::from_millis(50));
    }
    let _ = h.render();
    let after = paint_doc(&h, &key).client_state.stats();
    assert!(
        after.async_loads > before.async_loads,
        "worker built the scene"
    );
    assert!(after.map_builds > before.map_builds);
    assert!(!h.ui()[view].renderer().scene().lines.is_empty());
}

#[test]
fn r7_paint_client_view_remembers_zoom_grid_and_place_for_the_project() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-remember") else {
        eprintln!(
            "skipping r7_paint_client_view_remembers_zoom_grid_and_place_for_the_project: test data is missing"
        );
        return;
    };
    let entries = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"));
    let first = entries.first().expect("an NPC entry").id;
    let key = open_paint(&mut h, "gfx021", first);
    let _ = h.render();
    let zoom_in = h.find::<Button<Msg>>("Client Zoom In").expect("zoom in");
    let grid = h.find::<Button<Msg>>("Client Grid").expect("grid");
    h.click_widget(zoom_in);
    let _ = h.render();
    h.click_widget(grid);
    let _ = h.render();
    let saved_zoom = paint_doc(&h, &key).client_state.zoom;
    let saved_place = paint_doc(&h, &key)
        .client_state
        .resolved_place(&project)
        .expect("place");
    // Open another Paint document in the same project: it starts with the saved prefs.
    let second = entries
        .iter()
        .find(|entry| entry.id != first)
        .map(|entry| entry.id)
        .unwrap_or(first);
    let key2 = open_paint(&mut h, "gfx021", second);
    let _ = h.render();
    let paint = paint_doc(&h, &key2);
    assert_eq!(paint.client_state.zoom, saved_zoom);
    assert!(paint.client_state.grid);
    assert_eq!(
        paint.client_state.resolved_place(&project),
        Some(saved_place)
    );
}

#[test]
fn r7_paint_body_reference_controls_and_canvas_only() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-paint-body") else {
        eprintln!(
            "skipping r7_paint_body_reference_controls_and_canvas_only: test data is missing"
        );
        return;
    };
    let entry = gfx_lib::group_entries("gfx013", &project.gfx_ids("gfx013"))
        .into_iter()
        .find(|entry| !entry.resources.is_empty())
        .expect("a male armor entry");
    let key = open_paint(&mut h, "gfx013", entry.id);
    let _ = h.render();
    let show = h
        .find::<bevel::CheckBox<Msg>>("Show Body")
        .expect("Show Body checkbox");
    let strength = h
        .find::<bevel::TrackBar<Msg>>("Body Strength")
        .expect("Body Strength slider");
    let percent_label = paint_doc(&h, &key).body_controls.percent;
    let skin = h
        .find::<bevel::ComboBox<Msg>>("Body Skin")
        .expect("Body Skin combo");
    let gender = h
        .find::<bevel::ComboBox<Msg>>("Body Gender")
        .expect("Body Gender combo");
    assert!(h.ui()[show].is_checked(), "Show Body is on by default");
    assert_eq!(h.ui()[strength].get_range(), (10, 100));
    assert_eq!(
        h.ui()[strength].get_position(),
        40,
        "strength defaults to 40%"
    );
    assert_eq!(h.ui()[percent_label].caption(), "40%");
    assert_eq!(
        h.ui()[gender].selection(),
        Some(1),
        "male armor defaults to male body"
    );
    assert!(h.widget_rect(show).is_some());
    assert!(h.widget_rect(skin).is_some());
    assert!(h.widget_rect(gender).is_some());
    assert!(h.widget_rect(strength).is_some());
    let canvas = paint_doc(&h, &key).canvas;
    let canvas_rect = h.widget_rect(canvas).expect("canvas visible");
    let canvas_snapshot = |h: &mut Harness<App>| {
        let image = h.render();
        let mut pixels = Vec::new();
        for y in canvas_rect.y.max(0)..canvas_rect.bottom().min(image.height as i32) {
            for x in canvas_rect.x.max(0)..canvas_rect.right().min(image.width as i32) {
                pixels.push(image.pixel(x as u32, y as u32));
            }
        }
        pixels
    };
    let frame = frame_snap(&h, &key, 0);
    let original_png = project_png(&h, "gfx013", frame.resource);
    let original_layers = paint_doc(&h, &key).layers.clone();
    let with_body = canvas_snapshot(&mut h);
    let body_layers = paint_doc(&h, &key).layers.len();
    assert_eq!(
        body_layers,
        original_layers.len(),
        "body is not a paint layer"
    );

    // Hiding the body changes the canvas only, never the document or stored bytes.
    h.click_widget(show);
    let _ = h.render();
    assert!(
        !h.app().settings.paint_show_body,
        "Show Body setting saved off"
    );
    assert!(!paint_doc(&h, &key).body_show);
    let without_body = canvas_snapshot(&mut h);
    assert_ne!(
        with_body, without_body,
        "Show Body toggles the canvas reference"
    );
    assert!(!h.app().documents[doc_index(&h, &key)].dirty);
    assert_eq!(
        paint_doc(&h, &key).layers[0].image.pixels,
        original_layers[0].image.pixels
    );
    assert_eq!(project_png(&h, "gfx013", frame.resource), original_png);
    h.click_widget(show);
    let _ = h.render();
    assert!(h.app().settings.paint_show_body);
    assert_eq!(
        canvas_snapshot(&mut h),
        with_body,
        "showing body restores the canvas"
    );

    // Strength is clamped to 10..=100 and changes only the reference opacity.
    h.send(Msg::Paint(PaintMsg::BodyStrength {
        doc: key.clone(),
        value: 100,
    }));
    let _ = h.render();
    assert_eq!(h.app().settings.paint_body_strength, 100);
    assert_eq!(h.ui()[strength].get_position(), 100);
    assert_eq!(h.ui()[percent_label].caption(), "100%");
    let full_strength = canvas_snapshot(&mut h);
    assert_ne!(
        full_strength, with_body,
        "strength changes the body opacity"
    );
    h.send(Msg::Paint(PaintMsg::BodyStrength {
        doc: key.clone(),
        value: 2,
    }));
    let _ = h.render();
    assert_eq!(
        h.app().settings.paint_body_strength,
        10,
        "strength clamps at 10%"
    );
    h.send(Msg::Paint(PaintMsg::BodyStrength {
        doc: key.clone(),
        value: 40,
    }));
    let _ = h.render();

    // Gender and skin choose the reference body, still without touching the art.
    h.send(Msg::Paint(PaintMsg::BodyGender {
        doc: key.clone(),
        row: Some(0),
    }));
    let _ = h.render();
    assert_eq!(h.app().settings.paint_body_male, Some(false));
    assert_eq!(h.ui()[gender].selection(), Some(0));
    let female_body = canvas_snapshot(&mut h);
    assert_ne!(female_body, with_body, "gender changes the body reference");
    let body_rows = crate::gfx_preview::body_skins(h.app().bitmaps.as_ref().unwrap());
    if body_rows > 1 {
        h.send(Msg::Paint(PaintMsg::BodySkin {
            doc: key.clone(),
            row: Some(1),
        }));
        let _ = h.render();
        assert_eq!(h.app().settings.paint_body_skin, 1);
        assert_eq!(h.ui()[skin].selection(), Some(1));
        assert_ne!(
            canvas_snapshot(&mut h),
            female_body,
            "skin changes the body reference"
        );
    }
    assert!(!h.app().documents[doc_index(&h, &key)].dirty);
    assert_eq!(
        paint_doc(&h, &key).layers[0].image.pixels,
        original_layers[0].image.pixels
    );
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert_eq!(
        project_png(&h, "gfx013", frame.resource),
        original_png,
        "toggling body reference never changes saved graphic bytes"
    );

    // A body-only pixel is invisible to fill and the eyedropper.
    let diff_point = {
        let width = (canvas_rect.width).max(0) as usize;
        (canvas_rect.y.max(0)..canvas_rect.bottom().min(h.render().height as i32))
            .flat_map(|y| {
                (canvas_rect.x.max(0)..canvas_rect.right().min(width as i32 + canvas_rect.x))
                    .map(move |x| (x, y))
            })
            .find(|&(x, y)| {
                let index = ((y - canvas_rect.y.max(0)) as usize) * width
                    + (x - canvas_rect.x.max(0)) as usize;
                index < with_body.len()
                    && index < without_body.len()
                    && with_body[index] != without_body[index]
            })
            .map(|(x, y)| Point::new(x - canvas_rect.x, y - canvas_rect.y))
            .expect("a body-only canvas pixel")
    };
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Fill,
    }));
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        diff_point,
        bevel::MouseButton::Left,
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        diff_point,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    let filled_with_body = paint_doc(&h, &key).layers[0].image.clone();
    // Undo, hide the body and fill the same pixel again: body pixels never
    // change which layer pixels the fill bucket sees.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    h.click_widget(show);
    let _ = h.render();
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        diff_point,
        bevel::MouseButton::Left,
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        diff_point,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    let filled_without_body = paint_doc(&h, &key).layers[0].image.clone();
    assert_eq!(
        filled_without_body.pixels, filled_with_body.pixels,
        "fill produces identical layer pixels with the body shown or hidden"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let colour_before = paint_doc(&h, &key).color;
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::EyeDropper,
    }));
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        diff_point,
        bevel::MouseButton::Left,
    );
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        diff_point,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    assert_eq!(
        paint_doc(&h, &key).color,
        colour_before,
        "eyedropper ignores the reference body pixels"
    );
    assert!(!h.app().documents[doc_index(&h, &key)].dirty);
}

#[test]
fn r7_paint_body_controls_only_show_for_worn_graphics() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-paint-body-hidden") else {
        eprintln!(
            "skipping r7_paint_body_controls_only_show_for_worn_graphics: test data is missing"
        );
        return;
    };
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .next()
        .expect("an NPC entry");
    let key = open_paint(&mut h, "gfx021", entry.id);
    let _ = h.render();
    let body = &paint_doc(&h, &key).body_controls;
    assert!(h.widget_rect(body.show).is_none(), "Show Body hidden");
    assert!(
        h.widget_rect(body.strength).is_none(),
        "Body Strength hidden"
    );
    assert!(h.widget_rect(body.skin).is_none(), "Body Skin hidden");
    assert!(h.widget_rect(body.gender).is_none(), "Body Gender hidden");
}

#[test]
fn r7_paint_body_cell_sits_at_art_offset_and_scale() {
    use eostudio_render::{
        Appearance, BitmapSource, CharacterAction, Direction, Equipment, Gender,
    };

    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-paint-body-grid") else {
        eprintln!("skipping r7_paint_body_cell_sits_at_art_offset_and_scale: test data is missing");
        return;
    };
    let entry = gfx_lib::group_entries("gfx013", &project.gfx_ids("gfx013"))
        .into_iter()
        .find(|entry| !entry.resources.is_empty())
        .expect("a male armor entry");
    let key = open_paint(&mut h, "gfx013", entry.id);
    h.send(Msg::Paint(PaintMsg::Action {
        doc: key.clone(),
        action: PaintAction::ZoomActual,
    }));
    h.send(Msg::Paint(PaintMsg::BodyStrength {
        doc: key.clone(),
        value: 100,
    }));
    let _ = h.render();
    let shot = h.render();
    let frame = frame_snap(&h, &key, 0);
    let (canvas_rect, local, zoom) = {
        let paint = paint_doc(&h, &key);
        (
            h.widget_rect(paint.canvas).expect("canvas rect"),
            paint.canvas_point_for_pixel(0, 0),
            paint.zoom as i32,
        )
    };
    let origin_x = canvas_rect.x + local.x - zoom / 2;
    let origin_y = canvas_rect.y + local.y - zoom / 2;
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let tables = source.client_tables();
    let plan = eostudio_render::character_layer_plan(
        &tables,
        Appearance::new(Gender::Male),
        Equipment {
            armor: Some(eostudio_render::DollGraphic::with_slot(
                i64::from(entry.id),
                eostudio_render::EquipSlot::Armor,
            )),
            ..Equipment::none()
        },
        Direction::Down,
        CharacterAction::Stand,
        0,
    );
    let piece = plan
        .iter()
        .find(|layer| layer.gfx == 13 && layer.resource == frame.resource)
        .expect("armor stand down layer");
    let body = eostudio_render::character_sprites(
        Appearance::new(Gender::Male),
        Equipment::none(),
        Direction::Down,
        CharacterAction::Stand,
        0,
        (0, 0),
        &source,
    );
    let cell = source
        .pixels(body[0].src)
        .expect("body cell pixels")
        .clone();
    let (fw, fh) = (frame.rect.width as i32, frame.rect.height as i32);
    let art = source
        .pixels(eostudio_render::BitmapRef::new(13, frame.resource))
        .expect("art pixels");
    let cell_pixel = |cx: i32, cy: i32| -> [u8; 4] {
        if cx < 0 || cy < 0 || cx >= cell.width as i32 || cy >= cell.height as i32 {
            return [0, 0, 0, 0];
        }
        let at = ((cy as u32 * cell.width + cx as u32) * 4) as usize;
        [
            cell.pixels[at],
            cell.pixels[at + 1],
            cell.pixels[at + 2],
            cell.pixels[at + 3],
        ]
    };
    let art_pixel = |ax: i32, ay: i32| -> [u8; 4] {
        if ax < 0 || ay < 0 || ax >= fw || ay >= fh {
            return [0, 0, 0, 0];
        }
        let at = ((ay as u32 * art.width + ax as u32) * 4) as usize;
        [
            art.pixels[at],
            art.pixels[at + 1],
            art.pixels[at + 2],
            art.pixels[at + 3],
        ]
    };
    // Choose a pixel where the art is see-through, the body puts skin there at
    // the client's layer offset, and the old squeezed mapping would not.
    let zoom = zoom.max(1);
    let mut found = None;
    // Find expected body pixels inside the art frame where the art is keyed black.
    for ay in 0..fh {
        for ax in 0..fw {
            let ap = art_pixel(ax, ay);
            if !(ap[0] == 0 && ap[1] == 0 && ap[2] == 0) {
                continue;
            }
            let bp = cell_pixel(ax + piece.offset.0, ay + piece.offset.1);
            if bp[0..3] == [0, 0, 0] || bp[3] == 0 {
                continue;
            }
            let old_cx = (ax * 68 / fw).min(67);
            let old_cy = (ay * 84 / fh).min(83);
            let old = cell_pixel(old_cx, old_cy);
            if old[0..3] == bp[0..3] {
                continue;
            }
            let sx = origin_x + ax * zoom;
            let sy = origin_y + ay * zoom;
            if sx < 0 || sy < 0 || sx >= shot.width as i32 || sy >= shot.height as i32 {
                continue;
            }
            let sat = ((sy as u32 * shot.width + sx as u32) * 4) as usize;
            let got = [shot.pixels[sat], shot.pixels[sat + 1], shot.pixels[sat + 2]];
            found = Some((ax, ay, got, bp));
        }
    }
    let (ax, ay, got, expected) = found.expect("a body pixel where the art is see-through");
    assert_eq!(
        got,
        expected[0..3],
        "body at art pixel ({ax}, {ay}) must be the renderer body cell at layer offset ({}, {})",
        piece.offset.0,
        piece.offset.1
    );
}

#[test]
fn r7_paint_body_reference_matches_renderer_for_every_worn_frame() {
    use eostudio_core::gfx_lib::SheetKind;
    use eostudio_core::gfx_paint::PaintKey;
    use eostudio_core::gfx_sheet::SheetRect;
    use eostudio_render::{
        Appearance, BitmapRef, BitmapSource, DollGraphic, EquipSlot, Equipment, Gender,
    };

    use crate::gfx_paint_doc::{BodyFrameSpec, compose_body_reference};

    let Some((h, _temp, _hooks, project)) = g1_import_project("r7-paint-body-proof") else {
        eprintln!(
            "skipping r7_paint_body_reference_matches_renderer_for_every_worn_frame: test data is missing"
        );
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let mut compared = 0usize;
    let mut undrawn = Vec::new();
    let mut cases: Vec<(SheetKind, &str, Gender)> = Vec::new();
    for file in ["gfx009", "gfx010"] {
        cases.push((SheetKind::Hair, file, gender_for_file(file)));
    }
    for file in ["gfx011", "gfx012"] {
        cases.push((SheetKind::Boots, file, gender_for_file(file)));
    }
    for file in ["gfx013", "gfx014"] {
        cases.push((SheetKind::Armor, file, gender_for_file(file)));
    }
    for file in ["gfx015", "gfx016"] {
        cases.push((SheetKind::Hat, file, gender_for_file(file)));
    }
    for file in ["gfx017", "gfx018"] {
        cases.push((SheetKind::Weapon, file, gender_for_file(file)));
    }
    for file in ["gfx019", "gfx020"] {
        cases.push((SheetKind::Shield, file, gender_for_file(file)));
    }
    for (kind, file, gender) in cases {
        let stored: Vec<u32> = project.gfx_ids(file);
        if stored.is_empty() {
            continue;
        }
        let mut entries: Vec<u32> = gfx_lib::group_entries(file, &stored)
            .into_iter()
            .map(|entry| entry.id)
            .collect();
        entries.sort_unstable();
        // Representative entries: the first has all the ordinary frames; for
        // weapons and shields also cover ranged frames and a back-worn shield.
        let mut chosen = vec![entries[0]];
        if kind == SheetKind::Weapon {
            for id in [42u32, 43] {
                if stored.contains(&(100 * id + 1)) && !chosen.contains(&id) {
                    chosen.push(id);
                }
            }
        }
        if kind == SheetKind::Shield && stored.contains(&(50 * 10 + 51)) {
            chosen.push(10);
        }
        for entry_id in chosen {
            let gfx = u16::try_from(gfx_lib::library_number(file).unwrap_or(0)).expect("gfx");
            let base = gfx_lib::entry_resources(file, entry_id)
                .into_iter()
                .next()
                .expect("entry base");
            for resource in gfx_lib::entry_resources(file, entry_id) {
                if !stored.contains(&resource) {
                    continue;
                }
                let Some((w, h)) = source.size(BitmapRef::new(gfx, resource)) else {
                    continue;
                };
                let Some(image) = source.pixels(BitmapRef::new(gfx, resource)) else {
                    continue;
                };
                let offset = resource.saturating_sub(base);
                let spec = BodyFrameSpec {
                    file,
                    entry_id,
                    resource,
                    rect: SheetRect::new(0, 0, w, h),
                    kind,
                    offset,
                    gender,
                    skin: 0,
                    strength: 100,
                };
                let reference = compose_body_reference(&source, &spec)
                    .unwrap_or_else(|| panic!("{file} #{resource} has a reference body"));
                let mut appearance = Appearance::new(gender);
                let mut equipment = Equipment::none();
                if kind == SheetKind::Hair {
                    appearance.hair_style = i64::from(entry_id);
                    appearance.hair_color = i64::from((offset / 4).min(9));
                } else {
                    let slot = match kind {
                        SheetKind::Boots => EquipSlot::Boots,
                        SheetKind::Armor => EquipSlot::Armor,
                        SheetKind::Hat => EquipSlot::Hat,
                        SheetKind::Weapon => EquipSlot::Weapon,
                        SheetKind::Shield => EquipSlot::Shield,
                        _ => unreachable!(),
                    };
                    let doll = DollGraphic::with_slot(i64::from(entry_id), slot);
                    match slot {
                        EquipSlot::Armor => equipment.armor = Some(doll),
                        EquipSlot::Boots => equipment.boots = Some(doll),
                        EquipSlot::Hat => equipment.hat = Some(doll),
                        EquipSlot::Weapon => equipment.weapon = Some(doll),
                        EquipSlot::Shield => equipment.shield = Some(doll),
                    }
                }
                if !reference.piece_drawn {
                    undrawn.push(format!("{file} #{resource} (offset {offset})"));
                    assert!(
                        reference.frame_in_cell != (0, 0) || kind == SheetKind::Weapon,
                        "{file} #{resource}: undrawn frame must use the nearest drawn picture's offset"
                    );
                    continue;
                }
                let (direction, action, frame) = reference.pose;
                let tables = source.client_tables();
                let plan = eostudio_render::character_layer_plan(
                    &tables, appearance, equipment, direction, action, frame,
                );
                let piece_index = plan
                    .iter()
                    .position(|layer| layer.gfx == gfx && layer.resource == resource)
                    .expect("renderer plans the drawn piece");
                let renderer_layers: Vec<eostudio_render::ComposeLayer> = plan
                    .iter()
                    .enumerate()
                    .filter(|(index, layer)| layer.is_body() || *index == piece_index)
                    .map(|(_, layer)| layer.compose())
                    .collect();
                let renderer_cell = source
                    .compose_cell(68, 84, &renderer_layers)
                    .expect("renderer composes body and piece");
                let renderer = source.pixels(renderer_cell).expect("renderer cell");
                let cell_w = 68i32;
                let cell_h = 84i32;
                let mut overlay = vec![[0u8, 0u8, 0u8, 0u8]; (cell_w * cell_h) as usize];
                let draw_body = |overlay: &mut Vec<[u8; 4]>| {
                    let rgba = reference.image.rgba();
                    for cy in 0..cell_h {
                        for cx in 0..cell_w {
                            let at = ((cy as u32 * cell_w as u32 + cx as u32) * 4) as usize;
                            if rgba[at + 3] == 0 {
                                continue;
                            }
                            overlay[(cy * cell_w + cx) as usize] =
                                [rgba[at], rgba[at + 1], rgba[at + 2], 255];
                        }
                    }
                };
                let key_image = Rgba8Image {
                    width: image.width,
                    height: image.height,
                    pixels: image.pixels.clone(),
                };
                let key = PaintKey::for_resource(file, resource, Some(&key_image));
                let draw_art = |overlay: &mut Vec<[u8; 4]>| {
                    for ay in 0..h as i32 {
                        for ax in 0..w as i32 {
                            let (sx, sy) = (ax as u32, ay as u32);
                            let at = ((sy * image.width + sx) * 4) as usize;
                            let pixel = [
                                image.pixels[at],
                                image.pixels[at + 1],
                                image.pixels[at + 2],
                                255,
                            ];
                            let cx = reference.frame_in_cell.0 + ax;
                            let cy = reference.frame_in_cell.1 + ay;
                            if cx < 0 || cy < 0 || cx >= cell_w || cy >= cell_h {
                                continue;
                            }
                            let index = (cy * cell_w + cx) as usize;
                            if key.is_transparent(pixel) {
                                continue;
                            }
                            if key.is_cutout(pixel) {
                                overlay[index] = [0, 0, 0, 0];
                            } else {
                                overlay[index] = [pixel[0], pixel[1], pixel[2], 255];
                            }
                        }
                    }
                };
                if reference.behind_art {
                    draw_body(&mut overlay);
                    draw_art(&mut overlay);
                } else {
                    draw_art(&mut overlay);
                    draw_body(&mut overlay);
                }
                for cy in 0..cell_h {
                    for cx in 0..cell_w {
                        let at = ((cy as u32 * renderer.width + cx as u32) * 4) as usize;
                        let expected = [
                            renderer.pixels[at],
                            renderer.pixels[at + 1],
                            renderer.pixels[at + 2],
                        ];
                        let got = overlay[(cy * cell_w + cx) as usize];
                        if expected == [0, 0, 0] {
                            assert_eq!(
                                got[3], 0,
                                "{file} #{resource} offset {offset} pose {direction:?}/{action:?}/{frame}: cell ({cx},{cy}) should be see-through"
                            );
                        } else {
                            assert_eq!(
                                [got[0], got[1], got[2]],
                                expected,
                                "{file} #{resource} offset {offset} pose {direction:?}/{action:?}/{frame}: cell ({cx},{cy}) differs from renderer"
                            );
                            assert_eq!(got[3], 255);
                        }
                    }
                }
                compared += 1;
            }
        }
    }
    assert!(compared > 200, "compared {compared} worn frames");
    eprintln!("compared {compared} frames; undrawn: {undrawn:?}");
}

fn gender_for_file(file: &str) -> eostudio_render::Gender {
    if gfx_lib::paperdoll_is_male(file) {
        eostudio_render::Gender::Male
    } else {
        eostudio_render::Gender::Female
    }
}

#[test]
fn r7_client_view_draws_only_graphic_layers_and_the_subject() {
    use eostudio_core::map_model::{
        entity_layer_by_role, entity_layer_records, graphic_cell, layer_fill_tile,
    };
    use std::collections::BTreeSet;

    let Some((h, _temp, _hooks, project)) = g1_import_project("r7-client-view-only-graphics")
    else {
        eprintln!(
            "skipping r7_client_view_draws_only_graphic_layers_and_the_subject: test data is missing"
        );
        return;
    };
    let schema = project.map_schema().expect("map schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema");
    let spawn_def = entity_layer_by_role(&schema, "npc_spawn").expect("npc spawn layer");
    // A map with real NPC spawns, viewed on one of its spawn tiles.
    let (map_key, spawn_tile) = project
        .map_documents
        .iter()
        .find_map(|(key, map)| {
            entity_layer_records(map, &spawn_def.key)
                .iter()
                .find_map(|record| entity_coord(&spawn_def.fields, record))
                .map(|tile| (key.clone(), tile))
        })
        .expect("a map with an NPC spawn");
    let map = project.map_documents.get(&map_key).expect("spawn map");
    assert!(
        map_schema.graphic_layers.iter().any(|layer| {
            let value = graphic_cell(map, &layer.key, spawn_tile.0, spawn_tile.1)
                .unwrap_or_else(|| layer_fill_tile(map, layer));
            value >= 1
        }),
        "the spawn tile has at least one drawn graphic layer"
    );
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let mut view = crate::client_view::ClientView::new();
    view.place = Some(crate::client_view::ClientPlace {
        map: map_key.clone(),
        x: spawn_tile.0,
        y: spawn_tile.1,
    });
    let subject = crate::client_view::ClientSubject::Body {
        skin: 0,
        gender: eostudio_render::Gender::Female,
        direction: eostudio_render::Direction::Down,
        action: eostudio_render::CharacterAction::Stand,
        frame: 0,
    };
    let outfit = source.project_outfit();
    let scene = view.build_scene(&project, &source, &subject, &outfit).scene;
    let mut allowed: BTreeSet<u16> = map_schema
        .graphic_layers
        .iter()
        .filter_map(|layer| gfx_lib::library_number(&layer.gfx).and_then(|n| u16::try_from(n).ok()))
        .collect();
    allowed.insert(eostudio_render::CHARACTER_CELL_GFX);
    let unexpected: Vec<_> = scene
        .sprites
        .iter()
        .map(|sprite| (sprite.src.gfx, sprite.src.id))
        .filter(|(gfx, _)| !allowed.contains(gfx))
        .collect();
    assert!(
        unexpected.is_empty(),
        "only schema graphic layers and the subject may draw; unexpected sprites: {unexpected:?}"
    );
    assert!(
        scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX),
        "the subject character is drawn"
    );
}

#[test]
fn r7_client_view_default_place_prefers_distinct_warp_destinations() {
    use eostudio_core::map_model::{MapDocument, set_map_name, set_map_size};
    use eostudio_core::schema::{DrawPass, FieldType};

    let mut project = Project::from_preset("0.3.x", "Warp Ranking").expect("create preset");
    let schema = project.map_schema().expect("map schema").clone();
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    let ground = schema
        .map
        .as_ref()
        .expect("map schema")
        .graphic_layers
        .iter()
        .find(|layer| layer.pass == DrawPass::Ground)
        .expect("ground layer");
    let source_x = warp_layer
        .fields
        .iter()
        .find(|field| field.role(&Role::CoordX(None)))
        .expect("warp x field");
    let source_y = warp_layer
        .fields
        .iter()
        .find(|field| field.role(&Role::CoordY(None)))
        .expect("warp y field");
    let destination_struct = warp_layer
        .fields
        .iter()
        .find_map(|field| {
            let FieldType::Struct(subfields) = &field.ty else {
                return None;
            };
            let map_field = subfields.iter().find(|subfield| {
                subfield
                    .roles
                    .iter()
                    .any(|role| matches!(role, Role::CoordMap(None)))
            })?;
            let x_field = subfields.iter().find(|subfield| {
                subfield
                    .roles
                    .iter()
                    .any(|role| matches!(role, Role::CoordX(None)))
            })?;
            let y_field = subfields.iter().find(|subfield| {
                subfield
                    .roles
                    .iter()
                    .any(|role| matches!(role, Role::CoordY(None)))
            })?;
            Some((
                field.name.clone(),
                map_field.name.clone(),
                x_field.name.clone(),
                y_field.name.clone(),
            ))
        })
        .expect("warp destination struct fields");
    let mut add_map = |key_name: &str, destinations: &[&str]| {
        let mut map = MapDocument::empty(&schema);
        set_map_name(&mut map, &schema, key_name);
        set_map_size(&mut map, &schema, 19, 19);
        if let Some(fill) = &ground.fill_field {
            map.header.insert(fill.clone(), Value::Int(1));
        }
        for (index, destination) in destinations.iter().enumerate() {
            let mut record = Record::new();
            record.insert(source_x.name.clone(), Value::Int((index % 20) as i64));
            record.insert(source_y.name.clone(), Value::Int((index / 20) as i64));
            let mut to = Record::new();
            to.insert(
                destination_struct.1.clone(),
                Value::Ref(RefValue::Key(
                    Key::new(*destination).expect("destination key"),
                )),
            );
            to.insert(destination_struct.2.clone(), Value::Int(1));
            to.insert(destination_struct.3.clone(), Value::Int(1));
            record.insert(destination_struct.0.clone(), Value::Struct(to));
            map.entity_layers
                .get_mut(&warp_layer.key)
                .expect("warp records")
                .push(record);
        }
        project.insert_map_document(Key::new(key_name).expect("map key"), map);
    };

    // A maze with 100 warps all leading to one map.
    add_map("aaa_maze", &["dest_a"; 100]);
    // A town with 3 warps leading to 3 different maps.
    add_map("zzz_town", &["dest_a", "dest_b", "dest_c"]);
    add_map("dest_a", &[]);
    add_map("dest_b", &[]);
    add_map("dest_c", &[]);

    let place = crate::client_view::default_place(&project).expect("a default place");
    assert_eq!(
        place.map.as_str(),
        "zzz_town",
        "the town with 3 destinations beats the maze with 100 warps to one map"
    );
}

#[test]
fn r7_sample_place_hiding_layers_follow_schema_draw_pass() {
    use eostudio_core::schema::{DrawPass, presets};

    let schema = presets::load_table("0.3.x", "maps").expect("maps schema");
    let layers = &schema.map.as_ref().expect("map schema").graphic_layers;
    assert!(
        layers
            .iter()
            .any(|layer| layer.pass == DrawPass::Row && !layer.gfx.eq_ignore_ascii_case("gfx004")),
        "the preset has row-pass layers beyond the old object/wall/roof graphics"
    );
    for layer in layers {
        let expected = matches!(layer.pass, DrawPass::Row | DrawPass::Overlay2);
        assert_eq!(
            crate::sample_place::is_hiding_layer(layer),
            expected,
            "hiding follows the schema draw pass for layer `{}` ({:?}, {})",
            layer.key,
            layer.pass,
            layer.gfx
        );
    }
}

#[test]
fn r7_client_view_places_are_good_tiles_on_best_warp_map() {
    use eostudio_core::map_model::{
        entity_layer_by_role, entity_layer_records, graphic_cell, layer_fill_tile, map_tile_size,
    };
    use eostudio_core::schema::DrawPass;

    let Some((_h, _temp, _hooks, project)) = g1_import_project("r7-client-view-good-places") else {
        eprintln!(
            "skipping r7_client_view_places_are_good_tiles_on_best_warp_map: test data is missing"
        );
        return;
    };
    let schema = project.map_schema().expect("map schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema");
    let ground = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.pass == DrawPass::Ground)
        .expect("ground layer");
    let hiding: Vec<_> = map_schema
        .graphic_layers
        .iter()
        .filter(|layer| matches!(layer.pass, DrawPass::Row | DrawPass::Overlay2))
        .collect();
    let ground_at = |map: &eostudio_core::map_model::MapDocument, x: i32, y: i32| -> i32 {
        graphic_cell(map, &ground.key, x, y).unwrap_or_else(|| layer_fill_tile(map, ground))
    };
    let good_tile = |place: &crate::client_view::ClientPlace| -> bool {
        let Some(map) = project.map_documents.get(&place.map) else {
            return false;
        };
        let (w, h) = map_tile_size(map, &schema);
        if place.x < 0 || place.y < 0 || place.x >= w || place.y >= h {
            return false;
        }
        if ground_at(map, place.x, place.y) <= 0 {
            return false;
        }
        let drawn = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|(x, y)| ground_at(map, *x, *y) > 0)
            .count();
        if drawn < 200 {
            return false;
        }
        if w >= 17 {
            for dx in 1..=8 {
                if ground_at(map, place.x - dx, place.y) <= 0
                    || ground_at(map, place.x + dx, place.y) <= 0
                {
                    return false;
                }
            }
        }
        if h >= 17 {
            for dy in 1..=8 {
                if ground_at(map, place.x, place.y - dy) <= 0
                    || ground_at(map, place.x, place.y + dy) <= 0
                {
                    return false;
                }
            }
        }
        for (fx, fy) in [(1, 0), (0, 1), (1, 1)] {
            let (tx, ty) = (place.x + fx, place.y + fy);
            if tx < 0 || ty < 0 || tx >= w || ty >= h {
                continue;
            }
            if hiding
                .iter()
                .any(|layer| graphic_cell(map, &layer.key, tx, ty).unwrap_or(0) >= 1)
            {
                return false;
            }
        }
        let overlay = crate::map_edit::walkability::compute(&project, &place.map, &schema);
        !overlay.cells.iter().any(|(tile, kind)| {
            *tile == (place.x, place.y) && *kind == eostudio_render::map::WalkabilityKind::Blocked
        })
    };
    let default = crate::client_view::default_place(&project).expect("a default place");
    let started = std::time::Instant::now();
    for _ in 0..10 {
        let _ = crate::client_view::default_place(&project);
    }
    let per_call_ms = started.elapsed().as_secs_f64() * 1000.0 / 10.0;
    eprintln!("default_place per call: {per_call_ms:.3} ms");
    assert!(
        per_call_ms < 20.0,
        "default_place stays fast after the first call: {per_call_ms:.3} ms"
    );
    let warp_def = entity_layer_by_role(&schema, "warp").expect("warp layer");
    let connections = |map_key: &Key| -> usize {
        let Some(map) = project.map_documents.get(map_key) else {
            return 0;
        };
        entity_layer_records(map, &warp_def.key)
            .iter()
            .filter_map(|record| {
                entity_coord_triples(warp_def, record)
                    .into_iter()
                    .find_map(|triple| {
                        if triple.table.as_deref() != Some(schema.table.as_str()) {
                            return None;
                        }
                        match triple.map {
                            RefValue::Key(destination)
                                if destination != *map_key
                                    && project.map_documents.contains_key(&destination) =>
                            {
                                Some(destination)
                            }
                            _ => None,
                        }
                    })
            })
            .collect::<BTreeSet<_>>()
            .len()
    };
    let default_connections = connections(&default.map);
    let best_connections = project
        .map_documents
        .keys()
        .map(&connections)
        .max()
        .unwrap_or(0);
    assert!(
        default_connections >= 10,
        "default place is on a map whose warps lead to at least 10 other maps: {} ({default_connections})",
        default.map.as_str()
    );
    assert_eq!(
        (default.map.as_str(), default_connections),
        ("aeven", 29),
        "the test data's best-connected map is the town Aeven"
    );
    assert_eq!(
        default_connections, best_connections,
        "default place comes from the map whose warps lead to the most different other maps"
    );
    assert!(
        good_tile(&default),
        "default place is a good sample tile: {default:?}"
    );
    for seed in 0..10u64 {
        let place = crate::client_view::random_place(&project, Some(&default), seed)
            .expect("a random place");
        assert_ne!(place, default, "random never repeats the current tile");
        assert!(
            good_tile(&place),
            "random place {place:?} for seed {seed} is a good sample tile"
        );
    }
}

#[test]
fn r7_client_view_wall_roof_object_places_fit_their_layer() {
    use eostudio_core::map_model::graphic_cell;

    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-client-view-layer-place")
    else {
        eprintln!(
            "skipping r7_client_view_wall_roof_object_places_fit_their_layer: test data is missing"
        );
        return;
    };
    for file in ["gfx004", "gfx006", "gfx007"] {
        let Some(entry) = gfx_lib::group_entries(file, &project.gfx_ids(file))
            .into_iter()
            .find(|entry| entry.id >= 101)
        else {
            continue;
        };
        let key = open_paint(&mut h, file, entry.id);
        let _ = h.render();
        let place = paint_doc(&h, &key)
            .client_state
            .resolved_place(&project)
            .unwrap_or_else(|| panic!("{file}: a sample place"));
        let chosen = paint_doc(&h, &key).client_state.layer.clone();
        let (_, layer) = crate::client_view::resolved_layer(&project, file, chosen.as_deref())
            .unwrap_or_else(|| panic!("{file}: a map layer"));
        let map = project
            .map_documents
            .get(&place.map)
            .expect("place map exists");
        assert!(
            graphic_cell(map, &layer.key, place.x, place.y).unwrap_or(0) >= 1,
            "{file} places on {} ({}, {}) where its layer {} is already used",
            place.map,
            place.x,
            place.y,
            layer.key
        );
    }
}

#[test]
fn r7_paint_client_toolbar_shows_place_text_and_starts_left() {
    let Some((mut h, _temp, _hooks, project)) =
        g1_import_project("r7-client-view-toolbar-place-text")
    else {
        eprintln!(
            "skipping r7_paint_client_toolbar_shows_place_text_and_starts_left: test data is missing"
        );
        return;
    };
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .next()
        .expect("an NPC entry");
    let form = h.app().form;
    h.ui().set_form_size(form, 1920, 1080);
    let key = open_paint(&mut h, "gfx021", entry.id);
    let _ = h.render();
    let _ = h.render();
    let place = paint_doc(&h, &key)
        .client_state
        .resolved_place(&project)
        .expect("default place");
    let schema = project.map_schema().expect("map schema");
    let map = project.map_documents.get(&place.map).expect("sample map");
    let name = eostudio_core::map_model::map_display_name(&place.map, map, schema);
    let expected = format!("{name} ({}, {})", place.x, place.y);
    let button = h
        .find::<Button<Msg>>("Map and Coordinates")
        .expect("map button");
    assert_eq!(
        h.ui()[button].caption(),
        expected,
        "the map button shows the map name and coordinates when there is room"
    );
    let rect = h.widget_rect(button).expect("map button visible");
    let panel = h
        .widget_rect(paint_doc(&h, &key).client_view)
        .expect("client view");
    assert!(
        rect.x < panel.x + panel.width / 3,
        "the Client View toolbar starts at the left, above the picture: {rect:?} in {panel:?}"
    );
    // In a narrow view only the icon remains.
    h.ui().set_form_size(form, 760, 600);
    let _ = h.render();
    let _ = h.render();
    let button = h
        .find::<Button<Msg>>("Map and Coordinates")
        .expect("map button after resize");
    assert_eq!(
        h.ui()[button].caption(),
        "",
        "a narrow toolbar keeps only the map icon"
    );
    let rect = h
        .widget_rect(button)
        .expect("map button visible after resize");
    assert!(
        rect.width <= 18,
        "narrow map button is just the icon: {rect:?}"
    );
}

#[test]
fn r7_drag4_point2_paint_toolbar_skips_layout_while_place_width_and_choice_are_unchanged() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-drag4-point2", 1024, 768)
    else {
        eprintln!("skipping r7_drag4_point2: test data is missing");
        return;
    };
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .next()
        .expect("an NPC entry");
    let key = open_paint(&mut h, "gfx021", entry.id);
    let _ = h.render();
    let _ = h.render();
    crate::client_view::reset_toolbar_layout_count();
    let cell = paint_doc(&h, &key)
        .frame_cell_center(0)
        .expect("a frame cell");
    h.send(Msg::Paint(PaintMsg::FrameMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            cell,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Brush,
    }));
    h.send(Msg::Paint(PaintMsg::BrushSize {
        doc: key.clone(),
        size: 2,
    }));
    let _ = h.render();
    let before_steps = crate::client_view::toolbar_layout_count();
    let start = paint_doc(&h, &key).canvas_point_for_pixel(2, 2);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        start,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    for index in 0..20 {
        let point = Point::new(start.x + index % 5, start.y + index / 5);
        send_mouse(
            &mut h,
            &key,
            MouseKind::Move,
            point,
            bevel::MouseButton::Left,
        );
        let _ = h.render();
    }
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        start,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    assert_eq!(
        crate::client_view::toolbar_layout_count(),
        before_steps,
        "brush steps neither measure nor lay out the toolbar again"
    );

    // Changing the place lays out once more.
    crate::client_view::reset_toolbar_layout_count();
    h.send(Msg::Paint(PaintMsg::ClientAction {
        doc: key.clone(),
        action: crate::msg::ClientViewAction::RandomPlace,
    }));
    let _ = h.render();
    let _ = h.render();
    assert!(
        crate::client_view::toolbar_layout_count() >= 1,
        "a new place updates the toolbar caption and layout"
    );

    // Changing the toolbar width lays out once more.
    crate::client_view::reset_toolbar_layout_count();
    for (kind, x) in [
        (MouseKind::Down(bevel::MouseButton::Left), 0),
        (MouseKind::Move, 24),
        (MouseKind::Up(bevel::MouseButton::Left), 24),
    ] {
        h.send(Msg::Paint(PaintMsg::ClientDivider {
            doc: key.clone(),
            event: mouse_with(
                kind,
                Point::new(x, 100),
                bevel::MouseButton::Left,
                Modifiers::NONE,
            ),
        }));
    }
    let _ = h.render();
    let _ = h.render();
    assert!(
        crate::client_view::toolbar_layout_count() >= 1,
        "a new width lays out the toolbar again"
    );
}
#[test]
fn r7_drag4_point1_default_place_is_cached_during_stroke_drag_and_across_documents() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-drag4-point1", 1024, 768)
    else {
        eprintln!("skipping r7_drag4_point1: test data is missing");
        return;
    };
    let entries: Vec<_> = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .take(2)
        .collect();
    let [first_entry, second_entry] = entries.as_slice() else {
        eprintln!("skipping r7_drag4_point1: two NPC entries needed");
        return;
    };
    let actual_project = h.app().open.as_ref().expect("open project").project.clone();
    crate::client_view::reset_default_place_search_count(&actual_project);
    let first = open_paint(&mut h, "gfx021", first_entry.id);
    let _ = h.render();
    let _ = h.render();
    let after_first = crate::client_view::default_place_search_count(&actual_project);
    let second = open_paint(&mut h, "gfx021", second_entry.id);
    let _ = h.render();
    let _ = h.render();
    let after_second = crate::client_view::default_place_search_count(&actual_project);
    assert_eq!(
        after_first, 1,
        "the first document searches the default place once"
    );
    assert_eq!(
        after_second, after_first,
        "a second document of the same project and layer shares the remembered place"
    );
    let _ = first;

    crate::client_view::reset_default_place_search_count(&actual_project);
    // 20 brush steps on the second document must not search the default place.
    let key = second;
    let cell = paint_doc(&h, &key)
        .frame_cell_center(0)
        .expect("a frame cell");
    h.send(Msg::Paint(PaintMsg::FrameMouse {
        doc: key.clone(),
        event: mouse_with(
            MouseKind::Down(bevel::MouseButton::Left),
            cell,
            bevel::MouseButton::Left,
            Modifiers::NONE,
        ),
    }));
    h.send(Msg::Paint(PaintMsg::Tool {
        doc: key.clone(),
        tool: PaintTool::Brush,
    }));
    h.send(Msg::Paint(PaintMsg::BrushSize {
        doc: key.clone(),
        size: 2,
    }));
    let _ = h.render();
    let start = paint_doc(&h, &key).canvas_point_for_pixel(2, 2);
    send_mouse(
        &mut h,
        &key,
        MouseKind::Down(bevel::MouseButton::Left),
        start,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    for index in 0..20 {
        let point = Point::new(start.x + index % 5, start.y + index / 5);
        send_mouse(
            &mut h,
            &key,
            MouseKind::Move,
            point,
            bevel::MouseButton::Left,
        );
        let _ = h.render();
    }
    send_mouse(
        &mut h,
        &key,
        MouseKind::Up(bevel::MouseButton::Left),
        start,
        bevel::MouseButton::Left,
    );
    let _ = h.render();
    let after_strokes = crate::client_view::default_place_search_count(&actual_project);
    assert_eq!(
        after_strokes, 0,
        "twenty brush steps do not search the default place"
    );

    // Dragging an offset also never searches the default place.
    h.send(Msg::Paint(PaintMsg::EditOffsets {
        doc: key.clone(),
        checked: true,
    }));
    let _ = h.render();
    let view = paint_doc(&h, &key).client_view;
    let find_point = |h: &mut Harness<App>| -> Option<Point> {
        let _ = h.render();
        let rect = h.widget_rect(view)?;
        let project = h.app().open.as_ref()?.project.clone();
        let source = h.app().bitmaps.clone()?;
        let outfit = source.project_outfit();
        let paint = paint_doc(h, &key);
        let subject = crate::gfx_paint_doc::client_subject(paint, &project)?;
        for y in (4..(rect.height - 4)).step_by(6) {
            for x in (4..(rect.width - 4)).step_by(6) {
                if let Some(hit) = paint.client_state.offset_hit(
                    &project,
                    &source,
                    &subject,
                    &outfit,
                    (x, y),
                    false,
                ) && hit.group == eostudio_core::client_tables::ClientGroup::Npc
                {
                    return Some(Point::new(rect.x + x, rect.y + y));
                }
            }
        }
        None
    };
    let point = find_point(&mut h).expect("an NPC offset point in Paint");
    h.pointer_move(point);
    h.mouse_button(bevel::MouseButton::Left, true);
    h.pointer_move(Point::new(point.x + 12, point.y + 6));
    let _ = h.render();
    h.mouse_button(bevel::MouseButton::Left, false);
    let _ = h.render();
    let after_drag = crate::client_view::default_place_search_count(&actual_project);
    assert_eq!(
        after_drag, 0,
        "dragging an offset does not search the default place"
    );
}
#[test]
fn r7_drag3_point4_paint_edit_offsets_is_an_icon_and_toolbar_fits_at_1024() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-drag3-point4", 1024, 768)
    else {
        eprintln!("skipping r7_drag3_point4: test data is missing");
        return;
    };
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .next()
        .expect("an NPC entry");
    let key = open_paint(&mut h, "gfx021", entry.id);
    let _ = h.render();
    let _ = h.render();
    let (panel, view, toolbar) = {
        let doc = paint_doc(&h, &key);
        (
            doc.client_panel,
            doc.client_view,
            crate::client_view::ClientToolbar {
                bar: doc.client_toolbar.bar,
                zoom_out: doc.client_toolbar.zoom_out,
                zoom: doc.client_toolbar.zoom,
                zoom_in: doc.client_toolbar.zoom_in,
                fit: doc.client_toolbar.fit,
                grid: doc.client_toolbar.grid,
                play: doc.client_toolbar.play,
                directions: doc.client_toolbar.directions,
                place: doc.client_toolbar.place,
                random: doc.client_toolbar.random,
                layer: doc.client_toolbar.layer,
                edit_offsets: doc.client_toolbar.edit_offsets,
            },
        )
    };
    let edit = h
        .find::<Button<Msg>>("Edit Offsets")
        .expect("Edit Offsets button");
    assert_eq!(
        toolbar.edit_offsets,
        Some(edit),
        "Paint uses the shared toolbar Edit Offsets button"
    );
    let edit_rect = h.widget_rect(edit).expect("Edit Offsets visible");
    assert!(
        edit_rect.width <= 20 && edit_rect.height == 22,
        "Edit Offsets is an icon button like its neighbors: {edit_rect:?}"
    );
    assert_eq!(
        h.ui()[edit].caption(),
        "",
        "the icon replaces the long caption"
    );
    assert!(
        h.ui()[edit].hint_text().contains("Edit Offsets"),
        "the caption is in the tooltip: {:?}",
        h.ui()[edit].hint_text()
    );

    let panel_rect = h.widget_rect(panel).expect("Paint Client View panel");
    let view_rect = h.widget_rect(view).expect("Paint Client View");
    let mut handles = vec![
        toolbar.zoom_out,
        toolbar.zoom,
        toolbar.zoom_in,
        toolbar.fit,
        toolbar.grid,
        toolbar.play,
        toolbar.place,
        toolbar.random,
        edit,
    ];
    handles.extend(toolbar.directions);
    let mut rects: Vec<(bevel::Rect, String)> = Vec::new();
    for handle in handles {
        let rect = h
            .widget_rect(handle)
            .unwrap_or_else(|| panic!("toolbar handle {handle:?} visible at 1024"));
        assert!(
            rect.width > 0 && rect.height > 0,
            "toolbar control has a real size: {rect:?}"
        );
        assert!(
            rect.x >= panel_rect.x && rect.right() <= panel_rect.right(),
            "toolbar control inside the Client View panel: {rect:?} / {panel_rect:?}"
        );
        assert!(
            rect.right() <= view_rect.right(),
            "toolbar control not cut off: {rect:?} / {view_rect:?}"
        );
        rects.push((rect, format!("{handle:?}")));
    }
    let zoom_rect = h.widget_rect(toolbar.zoom).expect("zoom button");
    let zoom_text_w = h.ui().text_size("200%", false).width;
    assert!(
        zoom_rect.width >= zoom_text_w + 4,
        "the zoom text has room: {zoom_rect:?} text {zoom_text_w}"
    );
    rects.sort_by_key(|(rect, _)| rect.x);
    let first_y = rects[0].0.y;
    for (rect, name) in &rects {
        assert!(
            (rect.y - first_y).abs() <= 1,
            "{name} shares the one row: {rect:?}"
        );
    }
    // No button overlaps or leaves a gap that looks clipped; all fit left to right.
    for pair in rects.windows(2) {
        let (a, b) = (&pair[0].0, &pair[1].0);
        assert!(
            a.right() <= b.x + 1,
            "toolbar controls do not overlap: {a:?} / {b:?}"
        );
    }
    // Turning it on keeps the line under the view naming what is edited.
    h.click_widget(edit);
    let _ = h.render();
    assert!(paint_doc(&h, &key).edit_offsets);
    assert!(h.ui()[edit].is_checked());
    let label = paint_doc(&h, &key).client_edit_label;
    assert!(
        h.widget_rect(label).is_some(),
        "the edit line remains under the view"
    );
}
#[test]
fn r7_drag2_point5_shared_toolbar_starts_left_one_row_in_paint_library_and_client_drawing() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-drag2-point5", 1920, 1080)
    else {
        eprintln!("skipping r7_drag2_point5: test data is missing");
        return;
    };
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .next()
        .expect("an NPC entry");
    let toolbar_rects =
        |h: &Harness<App>, toolbar: &crate::client_view::ClientToolbar<Msg>| -> Vec<bevel::Rect> {
            let mut handles = vec![
                toolbar.zoom_out,
                toolbar.zoom,
                toolbar.zoom_in,
                toolbar.fit,
                toolbar.grid,
                toolbar.play,
                toolbar.place,
                toolbar.random,
            ];
            handles.extend(toolbar.directions);
            if let Some(edit) = toolbar.edit_offsets {
                handles.push(edit);
            }
            handles
                .into_iter()
                .filter_map(|handle| h.widget_rect(handle))
                .collect()
        };
    let assert_left_row =
        |rects: &[bevel::Rect], label: &str, preview: bevel::Rect, expect_edit: bool| {
            assert!(!rects.is_empty(), "{label} toolbar visible");
            if expect_edit {
                assert!(
                    rects.len() >= 13,
                    "{label} includes Edit Offsets in the row: {rects:?}"
                );
            }
            let first_y = rects[0].y;
            assert!(
                rects.iter().all(|rect| (rect.y - first_y).abs() <= 1),
                "{label} toolbar is one row: {rects:?}"
            );
            let min_x = rects.iter().map(|rect| rect.x).min().unwrap();
            assert!(
                min_x - preview.x <= 2,
                "{label} toolbar starts at the left: {min_x} vs preview {}",
                preview.x
            );
        };

    // Paint: one row starting at the left over the picture, including Edit
    // Offsets in the same row.
    let key = open_paint(&mut h, "gfx021", entry.id);
    let _ = h.render();
    let _ = h.render();
    let (paint_panel, paint_view) = {
        let doc = paint_doc(&h, &key);
        (
            h.widget_rect(doc.client_panel)
                .expect("Paint Client View panel"),
            h.widget_rect(doc.client_view).expect("Paint Client View"),
        )
    };
    let rects = toolbar_rects(&h, &paint_doc(&h, &key).client_toolbar);
    assert_left_row(&rects, "Paint", paint_panel, true);
    assert!(paint_view.x >= paint_panel.x);

    // Library document: refreshed by the merge to use the same layout.
    let lib = DocKey::Gfx("gfx021".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(lib.clone())));
    let _ = h.render();
    let _ = h.render();
    let library_row = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == lib)
        .and_then(|d| d.gfx.as_ref())
        .and_then(|gfx| {
            gfx.visible
                .iter()
                .position(|&index| gfx.entries[index].id == entry.id)
        });
    if let Some(row) = library_row {
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: lib.clone(),
            row,
        }));
        let _ = h.render();
        let _ = h.render();
    }
    let gfx = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == lib)
        .and_then(|d| d.gfx.as_ref())
        .expect("library document");
    let library_preview = h.widget_rect(gfx.preview).expect("library preview");
    let library_toolbar = gfx.client_toolbar.as_ref().expect("library toolbar");
    let rects = toolbar_rects(&h, library_toolbar);
    assert_left_row(&rects, "Library", library_preview, false);

    // Client Drawing document: same shared left-starting row.
    h.send(Msg::Document(DocumentMsg::Open(DocKey::ClientDrawing)));
    let _ = h.render();
    let _ = h.render();
    let drawing = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == DocKey::ClientDrawing)
        .and_then(|d| d.client_drawing.as_ref())
        .expect("Client Drawing");
    let drawing_preview = h.widget_rect(drawing.preview).expect("drawing preview");
    let drawing_toolbar = drawing.client_toolbar.as_ref().expect("drawing toolbar");
    let rects = toolbar_rects(&h, drawing_toolbar);
    assert_left_row(&rects, "Client Drawing", drawing_preview, false);
}

#[test]
fn r7_paint_client_view_uses_project_client_tables_for_npc_and_effect() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-paint-project-tables") else {
        eprintln!(
            "skipping r7_paint_client_view_uses_project_client_tables_for_npc_and_effect: test data is missing"
        );
        return;
    };
    // NPC graphic 22 idles by default; the project turns its idle animation off.
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .find(|entry| entry.id == 22)
        .unwrap_or_else(|| {
            gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
                .into_iter()
                .next()
                .expect("an NPC entry")
        });
    let mut tables = project.client_tables.clone();
    tables.npc[(entry.id - 1) as usize].idle_animation = false;
    h.app()
        .bitmaps
        .as_ref()
        .expect("bitmap source")
        .set_client_tables(&tables);
    let key = open_paint(&mut h, "gfx021", entry.id);
    h.send(Msg::Paint(PaintMsg::ClientAction {
        doc: key.clone(),
        action: crate::msg::ClientViewAction::Play(true),
    }));
    h.send(Msg::Paint(PaintMsg::ClientEvent {
        doc: key.clone(),
        event: crate::client_view::ClientViewEvent::Frame {
            since: std::time::Duration::from_millis(240),
        },
    }));
    let _ = h.render();
    let view = paint_doc(&h, &key).client_view;
    let scene = h.ui()[view].renderer().scene().clone();
    let base = 40 * entry.id + 61;
    assert!(
        scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == eostudio_render::BitmapRef::new(21, base)),
        "NPC idle animation off from the project table shows frame 0"
    );
    assert!(
        !scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == eostudio_render::BitmapRef::new(21, base + 1)),
        "the built-in idle animation is not used"
    );

    // Effect frames change from 4 to 2 in the project table; two passes draw
    // frame 0 instead of the built-in frame 2.
    let effect = gfx_lib::group_entries("gfx024", &project.gfx_ids("gfx024"))
        .into_iter()
        .find(|entry| {
            let Ok(id) = u8::try_from(entry.id.saturating_sub(1)) else {
                return false;
            };
            let Some(layers) = eostudio_core::gfx_ids::spell_effect_layers(i64::from(entry.id))
            else {
                return false;
            };
            eostudio_render::effects::EffectLayer::ALL
                .iter()
                .all(|layer| {
                    eostudio_render::effects::effect_layer_enabled(id, *layer)
                        && layers[layer.resource_offset() as usize] > 0
                })
        })
        .expect("an effect entry with all three layers");
    let mut tables = project.client_tables.clone();
    tables.effects[(effect.id - 1) as usize].frames = 2;
    h.app()
        .bitmaps
        .as_ref()
        .expect("bitmap source")
        .set_client_tables(&tables);
    let effect_key = open_paint(&mut h, "gfx024", effect.id);
    h.send(Msg::Paint(PaintMsg::ClientAction {
        doc: effect_key.clone(),
        action: crate::msg::ClientViewAction::Play(true),
    }));
    h.send(Msg::Paint(PaintMsg::ClientEvent {
        doc: effect_key.clone(),
        event: crate::client_view::ClientViewEvent::Frame {
            since: std::time::Duration::from_millis(240),
        },
    }));
    let _ = h.render();
    let effect_view = paint_doc(&h, &effect_key).client_view;
    let scene = h.ui()[effect_view].renderer().scene().clone();
    let effect_sprites: Vec<_> = scene
        .sprites
        .iter()
        .filter(|sprite| sprite.src.gfx == 24)
        .collect();
    assert!(!effect_sprites.is_empty(), "the effect draws its layers");
    assert!(
        effect_sprites
            .iter()
            .all(|sprite| sprite.src_rect.is_some_and(|rect| rect.x == 0)),
        "the project table's two-frame effect draws frame 0 after two passes"
    );
}
