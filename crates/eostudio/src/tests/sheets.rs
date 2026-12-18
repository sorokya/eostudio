use super::harness::*;

use bevel::{DroppedFile, FolderDialogResult, ModalResult};
use eostudio_core::gfx_sheet;
use eostudio_core::project::NativeFs;
use eostudio_egf::bitmap::{Rgba8Image, decode_dib};
use eostudio_egf::png::{decode_png, encode_png};

fn make_png(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&color(x, y));
        }
    }
    let image = Rgba8Image::new(width, height, pixels).expect("test image");
    encode_png(&image).expect("encode test PNG")
}

fn solid_png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    make_png(width, height, |_, _| color)
}

fn sheet_doc<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a crate::gfx_sheet_doc::GfxSheetDocument {
    let index = doc_index(h, doc);
    h.app().documents[index]
        .sheet
        .as_ref()
        .expect("sheet document")
}

fn click_sheet_frame(h: &mut Harness<App>, doc: &DocKey, index: usize, toggle: bool, range: bool) {
    let (x, y, w, hh) = sheet_doc(h, doc).cell_rects[index];
    h.send(Msg::Gfx(GfxMsg::SheetClick {
        doc: doc.clone(),
        point: bevel::Point::new(x + w / 2, y + hh / 2),
        toggle,
        range,
    }));
    let _ = h.render();
}

fn load_resource_png(h: &Harness<App>, file: &str, resource: u32) -> Vec<u8> {
    let open = h.app().open.as_ref().expect("project open");
    let root = open.path.to_string_lossy().into_owned();
    open.project
        .gfx_png_bytes(&NativeFs, &root, file, resource)
        .expect("bitmap PNG")
}

fn load_resource_image(h: &Harness<App>, file: &str, resource: u32) -> Rgba8Image {
    let open = h.app().open.as_ref().expect("project open");
    let root = open.path.to_string_lossy().into_owned();
    open.project
        .gfx_load_image(&NativeFs, &root, file, resource)
        .expect("bitmap image")
}

fn client_egf_bytes(h: &Harness<App>, file: &str) -> Vec<u8> {
    let open = h.app().open.as_ref().expect("project open");
    let root = open.path.to_string_lossy().into_owned();
    let mut project = (*open.project).clone();
    let files =
        eostudio_formats::client::export(&mut project, &NativeFs, &root).expect("client export");
    let path = format!("gfx/{file}.egf");
    files
        .into_iter()
        .find(|entry| entry.path == path)
        .map(|entry| entry.bytes)
        .expect("exported EGF")
}

#[test]
fn fb5_sheets_slice_and_rebuild_identity_over_all_real_sheets() {
    let Some((h, _temp, _hooks, project)) = g1_import_project("fb5-sheets-identity") else {
        eprintln!("skipping fb5_sheets_slice_and_rebuild_identity: test data is missing");
        return;
    };
    let root = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .path
        .to_string_lossy()
        .into_owned();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let body_skins = crate::gfx_preview::body_skins(&source);
    let mut multi_frame_resources = 0usize;
    let mut entries_checked = 0usize;
    for file in project.gfx_file_names() {
        let Some(number) = gfx_lib::library_number(file) else {
            continue;
        };
        let Ok(gfx) = u16::try_from(number) else {
            continue;
        };
        let ids = project.gfx_ids(file);
        let entries = gfx_lib::group_entries_with_body_skins(file, &ids, body_skins);
        for entry in &entries {
            let frames = gfx_sheet::sheet_frames(file, entry.id, &ids, &|resource| {
                source.size(BitmapRef::new(gfx, resource))
            });
            assert!(
                !frames.is_empty(),
                "{} entry #{} has a frame grid",
                file,
                entry.id
            );
            for frame in &frames {
                let Some((width, height)) = source.size(BitmapRef::new(gfx, frame.resource)) else {
                    panic!(
                        "{} #{} resource {} has no size",
                        file, entry.id, frame.resource
                    );
                };
                assert!(
                    frame.rect.fits(width, height),
                    "{} #{} frame {} rect {:?} fits {}x{}",
                    file,
                    entry.id,
                    frame.caption,
                    frame.rect,
                    width,
                    height
                );
            }
            entries_checked += 1;
        }
        for id in ids {
            let image = project
                .gfx_load_image(&NativeFs, &root, file, id)
                .expect("load bitmap");
            let entry_id = if file == "gfx008" {
                0
            } else {
                gfx_lib::entry_id_for_resource(file, id).unwrap_or(id)
            };
            let layout = gfx_sheet::resource_layout(file, entry_id, id, image.width, image.height);
            let frames = gfx_sheet::slice_frames(&image, &layout).expect("slice resource frames");
            assert!(
                !frames.is_empty(),
                "{} resource {} has at least one frame",
                file,
                id
            );
            let rebuilt = gfx_sheet::rebuild_resource(&image, &layout, &frames)
                .expect("rebuild resource sheet");
            assert_eq!(
                rebuilt, image,
                "{} resource {} slices and rebuilds identically",
                file, id
            );
            if frames.len() > 1 {
                multi_frame_resources += 1;
            }
        }
    }
    assert!(
        multi_frame_resources > 80,
        "real multi-frame sheets were covered ({multi_frame_resources})"
    );
    assert!(
        entries_checked > 300,
        "all sheet entries were checked ({entries_checked})"
    );
}

#[test]
fn fb5_sheets_replace_effect_frame_export_and_undo() {
    let Some((mut h, temp, _hooks, _project)) = g1_import_project("fb5-sheets-replace") else {
        eprintln!("skipping fb5_sheets_replace_effect_frame_export_and_undo: test data is missing");
        return;
    };
    let doc = DocKey::GfxSheet {
        file: "gfx024".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let frames = sheet_doc(&h, &doc).frames.clone();
    assert_eq!(frames.len(), 12, "effect 1 has 3 layers of 4 frames");
    let target = 1usize;
    assert_eq!(frames[target].resource, 101);
    assert_eq!(frames[target].rect.width, 100);
    assert_eq!(frames[target].rect.height, 100);

    let original_101 = load_resource_image(&h, "gfx024", 101);
    let original_102_png = load_resource_png(&h, "gfx024", 102);
    let original_103_png = load_resource_png(&h, "gfx024", 103);
    let baseline_egf = client_egf_bytes(&h, "gfx024");

    click_sheet_frame(&mut h, &doc, target, false, false);
    let replacement = temp.path.join("base2.png");
    fs::write(&replacement, solid_png(100, 100, [220, 30, 40, 255])).expect("write PNG");
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::Replace,
    }));
    let _ = h.render();
    assert!(
        h.app().gfx_file_dialog.is_some(),
        "Replace opens the file dialog"
    );
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: replacement.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    assert!(
        h.app().gfx_dialog.is_none(),
        "matching frame size applies directly"
    );

    let edited_101 = load_resource_image(&h, "gfx024", 101);
    assert_ne!(edited_101, original_101);
    for y in 0..100u32 {
        for x in 0..400u32 {
            let from = ((y * 400 + x) * 4) as usize;
            let expected = if (100..200).contains(&x) {
                &[220, 30, 40, 255][..]
            } else {
                &original_101.pixels[from..from + 4]
            };
            assert_eq!(
                &edited_101.pixels[from..from + 4],
                expected,
                "pixel ({x},{y}) changes only inside the replaced frame"
            );
        }
    }
    assert_eq!(load_resource_png(&h, "gfx024", 102), original_102_png);
    assert_eq!(load_resource_png(&h, "gfx024", 103), original_103_png);
    assert!(
        h.app()
            .project_undo
            .undo_command()
            .is_some_and(|command| command.label().contains("gfx024")),
        "frame replace is one project undo step"
    );

    // Export after the edit: only the replaced frame's pixels in resource 101 differ.
    let edited_egf = client_egf_bytes(&h, "gfx024");
    let before = eostudio_egf::read_egf(&baseline_egf).expect("baseline EGF");
    let after = eostudio_egf::read_egf(&edited_egf).expect("edited EGF");
    assert_eq!(
        before.bitmaps.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        after.bitmaps.iter().map(|(id, _)| *id).collect::<Vec<_>>()
    );
    for ((id, before_dib), (_, after_dib)) in before.bitmaps.iter().zip(after.bitmaps.iter()) {
        if *id == 101 {
            let (before_image, _) = decode_dib(before_dib).expect("decode before");
            let (after_image, _) = decode_dib(after_dib).expect("decode after");
            assert_eq!(after_image.width, before_image.width);
            assert_eq!(after_image.height, before_image.height);
            for y in 0..before_image.height {
                for x in 0..before_image.width {
                    let at = ((y * before_image.width + x) * 4) as usize;
                    if (100..200).contains(&x) {
                        assert_ne!(
                            &after_image.pixels[at..at + 4],
                            &before_image.pixels[at..at + 4],
                            "exported frame pixel ({x},{y}) changed"
                        );
                    } else {
                        assert_eq!(
                            &after_image.pixels[at..at + 4],
                            &before_image.pixels[at..at + 4],
                            "exported untouched pixel ({x},{y})"
                        );
                    }
                }
            }
        } else {
            assert_eq!(after_dib, before_dib, "resource {id} exports unchanged");
        }
    }

    // Undo restores the exact original bitmap and PNG bytes.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(load_resource_image(&h, "gfx024", 101), original_101);
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(load_resource_image(&h, "gfx024", 101), edited_101);
}

#[test]
fn fb5_sheets_frame_actions_mismatch_strip_drop_move_clear_and_export() {
    let Some((mut h, temp, _hooks, _project)) = g1_import_project("fb5-sheets-actions") else {
        eprintln!("skipping fb5_sheets_frame_actions: test data is missing");
        return;
    };
    // Open from the graphics library document using its Open Sheet message.
    let library = DocKey::Gfx("gfx021".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(library.clone())));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::OpenSheet {
        doc: library,
        row: Some(0),
    }));
    let _ = h.render();
    let doc = DocKey::GfxSheet {
        file: "gfx021".to_owned(),
        id: 1,
    };
    let frames = sheet_doc(&h, &doc).frames.clone();
    assert_eq!(frames.len(), 18);
    assert!(frames.iter().any(|frame| frame.caption == "Walk Down 1"));
    assert!(frames.iter().any(|frame| frame.caption == "Attack Left 2"));

    // 1. Size mismatch prompts Scale/Crop/Pad and never replaces silently.
    click_sheet_frame(&mut h, &doc, 4, false, false);
    let small = temp.path.join("small.png");
    fs::write(&small, solid_png(10, 10, [0, 200, 0, 255])).expect("write small PNG");
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::Replace,
    }));
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: small.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    assert!(
        h.app().gfx_sheet_fit_dialog.is_some(),
        "size mismatch opens the Scale/Crop/Pad prompt"
    );
    assert!(h.app().gfx_sheet_pending.is_some());
    assert_eq!(
        load_resource_image(&h, "gfx021", 105).width,
        23,
        "nothing replaced before choosing"
    );
    h.send(Msg::Gfx(GfxMsg::SheetFitResult {
        doc: doc.clone(),
        result: ModalResult::Yes,
    }));
    let _ = h.render();
    assert!(h.app().gfx_sheet_fit_dialog.is_none());
    let scaled = load_resource_image(&h, "gfx021", 105);
    assert_eq!((scaled.width, scaled.height), (23, 23));
    assert_eq!(&scaled.pixels[..4], &[0, 200, 0, 255]);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // 2. Drag a PNG onto a frame cell replaces it.
    let drop_path = temp.path.join("drop.png");
    fs::write(&drop_path, solid_png(23, 23, [10, 20, 240, 255])).expect("write drop PNG");
    let canvas = sheet_doc(&h, &doc).canvas;
    let canvas_rect = h.widget_rect(canvas).expect("canvas rect");
    let (fx, fy, fw, fh) = sheet_doc(&h, &doc).cell_rects[4];
    assert!(
        h.files_dropped(
            bevel::Point::new(canvas_rect.x + fx + fw / 2, canvas_rect.y + fy + fh / 2),
            vec![DroppedFile::from_path(drop_path)],
        ),
        "the frame grid accepts dropped files"
    );
    let _ = h.render();
    let dropped = load_resource_image(&h, "gfx021", 105);
    assert_eq!(&dropped.pixels[..4], &[10, 20, 240, 255]);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // 3. A strip PNG fills several selected frames in order.
    click_sheet_frame(&mut h, &doc, 0, false, false);
    click_sheet_frame(&mut h, &doc, 1, false, true);
    let strip = temp.path.join("strip.png");
    fs::write(
        &strip,
        make_png(46, 23, |x, _| {
            if x < 23 {
                [200, 10, 10, 255]
            } else {
                [10, 10, 200, 255]
            }
        }),
    )
    .expect("write strip PNG");
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::Replace,
    }));
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: strip.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    assert_eq!(
        &load_resource_image(&h, "gfx021", 101).pixels[..4],
        &[200, 10, 10, 255]
    );
    assert_eq!(
        &load_resource_image(&h, "gfx021", 102).pixels[..4],
        &[10, 10, 200, 255]
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // 4. Move right swaps the selected frame's pixels with the next slot.
    click_sheet_frame(&mut h, &doc, 12, false, false);
    let before_113 = load_resource_image(&h, "gfx021", 113);
    let before_114 = load_resource_image(&h, "gfx021", 114);
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::MoveRight,
    }));
    let _ = h.render();
    assert_eq!(load_resource_image(&h, "gfx021", 113), before_114);
    assert_eq!(load_resource_image(&h, "gfx021", 114), before_113);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // 5. Clear uses the client's pure black transparent colour key.
    click_sheet_frame(&mut h, &doc, 0, false, false);
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::Clear,
    }));
    let _ = h.render();
    let cleared = load_resource_image(&h, "gfx021", 101);
    assert!(
        cleared
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel == [0, 0, 0, 255]),
        "cleared frame is the pure black colour key"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // 6. Export frame(s) and whole sheet write PNG files.
    click_sheet_frame(&mut h, &doc, 4, false, false);
    let frames_dir = temp.path.join("frames-out");
    fs::create_dir_all(&frames_dir).expect("frames folder");
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::ExportFrames,
    }));
    h.send(Msg::Gfx(GfxMsg::GfxFolderDialogResult(
        FolderDialogResult::Folder {
            path: frames_dir.to_string_lossy().into_owned(),
        },
    )));
    let _ = h.render();
    let exported_frame = frames_dir.join("gfx021-1-frame05.png");
    let png = fs::read(&exported_frame).expect("exported frame PNG");
    let image = decode_png(&png).expect("decode exported frame");
    assert_eq!((image.width, image.height), (23, 23));

    let sheet_dir = temp.path.join("sheet-out");
    fs::create_dir_all(&sheet_dir).expect("sheet folder");
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::ExportSheet,
    }));
    h.send(Msg::Gfx(GfxMsg::GfxFolderDialogResult(
        FolderDialogResult::Folder {
            path: sheet_dir.to_string_lossy().into_owned(),
        },
    )));
    let _ = h.render();
    assert!(sheet_dir.join("gfx021-101.png").exists());
    assert!(sheet_dir.join("gfx021-118.png").exists());

    // 7. Zoom changes the grid and fixed-frame Add/Remove stay disabled.
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::ZoomIn,
    }));
    let _ = h.render();
    assert_eq!(sheet_doc(&h, &doc).zoom, 150);
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::ZoomActual,
    }));
    let _ = h.render();
    assert_eq!(sheet_doc(&h, &doc).zoom, 100);
    let (add_frame, remove_frame) = {
        let buttons = &sheet_doc(&h, &doc).buttons;
        (buttons.add_frame, buttons.remove_frame)
    };
    assert!(!h.ui()[add_frame].is_enabled());
    assert!(!h.ui()[remove_frame].is_enabled());
}

#[test]
fn fb5_sheets_screenshots_npc_character_effect_both_sizes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb5_sheets_screenshots: server test data is missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping fb5_sheets_screenshots: client test data is missing");
        return;
    };
    let temp = TempDir::new("fb5-sheets-shots");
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

        for (file, id, name, select_caption) in [
            ("gfx021", 1u32, "npc", "Walk Down 1"),
            ("gfx008", 0u32, "character", "Walk Female Down 1"),
            ("gfx024", 1u32, "effect", "Base 2"),
        ] {
            let doc = DocKey::GfxSheet {
                file: file.to_owned(),
                id,
            };
            h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
            let _ = h.render();
            let _ = h.render();
            if let Some(index) = sheet_doc(&h, &doc)
                .frames
                .iter()
                .position(|frame| frame.caption == select_caption)
            {
                click_sheet_frame(&mut h, &doc, index, false, false);
            }
            let _ = h.render();
            save_app_screenshot(&mut h, &format!("fb5-sheets-{name}-{label}.png"));
        }
        drop(h);
        drop(hooks);
    }
}

#[test]
fn fb5_sheets_palette_fitted_list_shortcuts_icons_and_empty_row() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("fb5-sheets-palette") else {
        eprintln!("skipping fb5_sheets_palette_fitted_list: test data is missing");
        return;
    };
    h.press_key(InputKey::Char('p'), Modifiers::CTRL);
    let _ = h.render();
    let pick = h.app().palette_state.pick;
    assert!(h.ui()[pick].is_open());
    let full_rect = h.ui().popup_rect(0).expect("palette popup rect");
    let rows = {
        let state = &h.app().palette_state;
        crate::shell::commands::pick_rows(&state.specs, &state.shown)
    };
    let save = rows
        .iter()
        .find(|row| row.text == "Save")
        .expect("Save command row");
    assert!(save.image.is_some(), "the Save command shows its icon");
    assert!(
        save.detail
            .as_deref()
            .is_some_and(|detail| detail.contains('S')),
        "the Save command shows its shortcut: {:?}",
        save.detail
    );
    let add_shop = rows
        .iter()
        .find(|row| row.text == "Add Shop")
        .expect("Add Shop command row");
    assert!(add_shop.image.is_none(), "dynamic commands have no icon");

    // One matching command fits the popup to a single row.
    h.type_text("add shop");
    let _ = h.render();
    assert_eq!(h.app().palette_state.filter, "add shop");
    let one_rect = h.ui().popup_rect(0).expect("fitted popup rect");
    assert!(
        one_rect.height < full_rect.height,
        "one match fits the list height: {} < {}",
        one_rect.height,
        full_rect.height
    );
    let shown = h.app().palette_state.shown.len();
    assert_eq!(shown, 1, "only Add Shop matches 'add shop'");

    // No matches shows the empty row and stays compact.
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    h.press_key(InputKey::Char('p'), Modifiers::CTRL);
    let _ = h.render();
    h.type_text("zzzzzz");
    let _ = h.render();
    assert!(h.app().palette_state.shown.is_empty());
    assert_eq!(h.ui()[pick].len(), 0);
    let empty_rect = h.ui().popup_rect(0).expect("empty popup rect");
    assert!(
        empty_rect.height <= one_rect.height,
        "the empty row stays one row high: {} <= {}",
        empty_rect.height,
        one_rect.height
    );
    assert_eq!(h.ui()[pick].empty_text_text(), "No matching commands");
}

#[test]
fn fb5_sheets_palette_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb5_sheets_palette_screenshots: server test data is missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping fb5_sheets_palette_screenshots: client test data is missing");
        return;
    };
    let temp = TempDir::new("fb5-sheets-palette-shots");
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
        h.press_key(InputKey::Char('p'), Modifiers::CTRL);
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("fb5-sheets-palette-{label}.png"));
        h.type_text("save");
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("fb5-sheets-palette-save-{label}.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        h.press_key(InputKey::Char('p'), Modifiers::CTRL);
        let _ = h.render();
        h.type_text("zzzzzz");
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("fb5-sheets-palette-empty-{label}.png"));
        drop(h);
        drop(hooks);
    }
}
