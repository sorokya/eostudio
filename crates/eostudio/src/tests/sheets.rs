use super::harness::*;

use crate::dialogs;

use bevel::{DroppedFile, FolderDialogResult, ModalResult};
use eostudio_core::gfx_sheet;
use eostudio_core::project::NativeFs;
use eostudio_core::record::Value;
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

fn has_hash_digits(text: &str) -> bool {
    text.as_bytes()
        .windows(2)
        .any(|pair| pair[0] == b'#' && pair[1].is_ascii_digit())
}

fn assert_plain_sheet_text(label: &str, text: &str) {
    assert!(!has_hash_digits(text), "{label} shows a raw id: {text:?}");
    assert!(
        !text.contains("(s)"),
        "{label} shows an unexpanded plural: {text:?}"
    );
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
    h.paint();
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
    h.paint();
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
    h.paint();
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
    h.paint();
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
    let sheet_undo = {
        let index = doc_index(&h, &doc);
        let document = &h.app().documents[index];
        (
            document.undo.undo_command().map(|command| command.label()),
            document.dirty,
        )
    };
    assert!(
        sheet_undo
            .0
            .as_deref()
            .is_some_and(|label| label.contains("gfx024")),
        "frame replace is one document undo step"
    );
    assert!(sheet_undo.1, "sheet tab shows unsaved changes");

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
    h.paint();
    assert_eq!(load_resource_image(&h, "gfx024", 101), original_101);
    h.send(Msg::Menu(MenuMsg::Redo));
    h.paint();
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
    h.paint();
    h.send(Msg::Gfx(GfxMsg::OpenSheet {
        doc: library,
        row: Some(0),
    }));
    h.paint();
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
    h.paint();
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
    h.paint();
    assert!(h.app().gfx_sheet_fit_dialog.is_none());
    let scaled = load_resource_image(&h, "gfx021", 105);
    assert_eq!((scaled.width, scaled.height), (23, 23));
    assert_eq!(&scaled.pixels[..4], &[0, 200, 0, 255]);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();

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
    h.paint();
    let dropped = load_resource_image(&h, "gfx021", 105);
    assert_eq!(&dropped.pixels[..4], &[10, 20, 240, 255]);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();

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
    h.paint();
    assert_eq!(
        &load_resource_image(&h, "gfx021", 101).pixels[..4],
        &[200, 10, 10, 255]
    );
    assert_eq!(
        &load_resource_image(&h, "gfx021", 102).pixels[..4],
        &[10, 10, 200, 255]
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();

    // 4. Move right swaps the selected frame's pixels with the next slot.
    click_sheet_frame(&mut h, &doc, 12, false, false);
    let before_113 = load_resource_image(&h, "gfx021", 113);
    let before_114 = load_resource_image(&h, "gfx021", 114);
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::MoveRight,
    }));
    h.paint();
    assert_eq!(load_resource_image(&h, "gfx021", 113), before_114);
    assert_eq!(load_resource_image(&h, "gfx021", 114), before_113);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();

    // 5. Clear uses the client's pure black transparent colour key.
    click_sheet_frame(&mut h, &doc, 0, false, false);
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::Clear,
    }));
    h.paint();
    let cleared = load_resource_image(&h, "gfx021", 101);
    assert!(
        cleared
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel == [0, 0, 0, 255]),
        "cleared frame is the pure black color key"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();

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
    h.paint();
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
    h.paint();
    assert!(sheet_dir.join("gfx021-1-frame01.png").exists());
    assert!(sheet_dir.join("gfx021-1-frame18.png").exists());

    // 7. Zoom changes the grid; the dead Add Frame / Remove Frame buttons are gone.
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::ZoomIn,
    }));
    h.paint();
    assert_eq!(sheet_doc(&h, &doc).zoom, 150);
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::ZoomActual,
    }));
    h.paint();
    assert_eq!(sheet_doc(&h, &doc).zoom, 100);
    for button in h.widgets::<Button<Msg>>() {
        let caption = h.ui()[button].caption().replace('&', "");
        assert!(
            caption != "Add Frame" && caption != "Remove Frame",
            "dead sheet button {caption:?} is removed"
        );
    }
}

#[test]
fn fb5_sheetwords_titles_detail_selection_and_tooltips() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("fb5-sheetwords-text") else {
        eprintln!(
            "skipping fb5_sheetwords_titles_detail_selection_and_tooltips: test data missing"
        );
        return;
    };
    let title = |file: &str, id: u32| {
        document_title(
            Some(&project),
            &DocKey::GfxSheet {
                file: file.to_owned(),
                id,
            },
        )
    };

    // Record-named titles, several users, and fallbacks for every sheet kind.
    assert_eq!(title("gfx021", 7), "Goat \u{2014} NPC graphic");
    assert_eq!(title("gfx017", 55), "Ablo Staff \u{2014} equipment graphic");
    assert_eq!(title("gfx018", 55), "Ablo Staff \u{2014} equipment graphic");
    assert_eq!(
        title("gfx021", 2),
        "Fierce Rat and 1 more \u{2014} NPC graphic"
    );
    assert_eq!(title("gfx008", 0), "Skin 0");
    for (file, id, expected) in [
        ("gfx021", 999_999, "NPC graphic 999999"),
        ("gfx023", 999_999, "Item graphic 999999"),
        ("gfx024", 999_999, "Effect 999999"),
        ("gfx025", 999_999, "Spell icon 999999"),
        ("gfx003", 999_999, "Map tile 999999"),
        ("gfx006", 999_999, "Map wall 999999"),
        ("gfx013", 999_999, "Male armor 999999"),
        ("gfx009", 999_999, "Male hair style 999999"),
    ] {
        let actual = title(file, id);
        assert_eq!(actual, expected);
        assert_plain_sheet_text(file, &actual);
    }
    for file in [
        "gfx021", "gfx023", "gfx024", "gfx025", "gfx003", "gfx006", "gfx013",
    ] {
        for value in [1u32, 7, 55] {
            let actual = title(file, value);
            assert_plain_sheet_text(file, &actual);
            assert!(!actual.contains('#'), "{file} title has a hash: {actual}");
        }
    }
    let icon_usage = crate::gfx_doc::records_using(&project, "gfx025", 1);
    assert!(icon_usage.len() > 1, "spell icon 1 has several spells");
    assert_eq!(
        title("gfx025", 1),
        format!(
            "{} and {} more \u{2014} spell icon",
            icon_usage[0].name,
            icon_usage.len() - 1
        )
    );
    let effect_usage = crate::gfx_doc::records_using(&project, "gfx024", 1);
    assert!(!effect_usage.is_empty(), "effect 1 is used by spells");
    let effect_subject = if effect_usage.len() == 1 {
        effect_usage[0].name.clone()
    } else {
        format!(
            "{} and {} more",
            effect_usage[0].name,
            effect_usage.len() - 1
        )
    };
    assert_eq!(
        title("gfx024", 1),
        format!("{effect_subject} \u{2014} effect")
    );
    let tile_usage = eostudio_core::gfx_usage::MapUsageIndex::build(&project);
    let tile = tile_usage
        .usage("gfx003", 101)
        .first()
        .expect("a map uses tile resource 101");
    assert!(
        title("gfx003", 101).starts_with(&tile.name),
        "map tile title names the first map: {:?}",
        title("gfx003", 101)
    );
    assert!(title("gfx003", 101).ends_with(" \u{2014} map tile"));

    // Goat sheet: tab, header detail line, selection line and tooltips.
    let goat = DocKey::GfxSheet {
        file: "gfx021".to_owned(),
        id: 7,
    };
    h.send(Msg::Document(DocumentMsg::Open(goat.clone())));
    h.paint();
    h.paint();
    let (panel, info, frame_label, selected_label, title_field) = {
        let index = doc_index(&h, &goat);
        let document = &h.app().documents[index];
        let sheet = document.sheet.as_ref().expect("sheet document");
        (
            document.panel,
            sheet.info,
            sheet.frame_label,
            sheet.selected_label,
            sheet.title.clone(),
        )
    };
    assert_eq!(title_field, "Goat \u{2014} NPC graphic");
    assert_eq!(h.ui()[panel].caption(), "Goat \u{2014} NPC graphic");
    assert!(
        h.ui()[panel].hint().contains("gfx021"),
        "tab tooltip keeps the file id: {:?}",
        h.ui()[panel].hint()
    );
    let frame_count = sheet_doc(&h, &goat).frames.len();
    assert_eq!(frame_count, 18);
    let info_caption = h.ui()[info].caption().to_owned();
    assert_eq!(
        info_caption,
        "Goat \u{2014} NPC graphic \u{00b7} 18 frames \u{00b7} 100%"
    );
    assert_plain_sheet_text("header", &info_caption);
    assert!(!info_caption.contains("resource"));
    let info_hint = h.ui()[info].hint().to_owned();
    assert!(
        info_hint.contains("gfx021") && info_hint.contains("resource #"),
        "header tooltip carries file and resource ids: {info_hint:?}"
    );

    // Select Walk Down 1 (frame 5) and check the combined selection line.
    click_sheet_frame(&mut h, &goat, 4, false, false);
    let frame = sheet_doc(&h, &goat).frames[4].clone();
    assert_eq!(frame.caption, "Walk Down 1");
    let selection = h.ui()[frame_label].caption().to_owned();
    assert_eq!(
        selection,
        format!(
            "Frame 5 of 18: Walk Down 1 \u{00b7} {} \u{00d7} {} pixels",
            frame.rect.width, frame.rect.height
        )
    );
    assert_plain_sheet_text("selection", &selection);
    assert_eq!(h.ui()[selected_label].caption(), "");
    let selection_hint = h.ui()[frame_label].hint().to_owned();
    assert!(
        selection_hint.contains(&format!("resource #{}", frame.resource)),
        "selection tooltip keeps the resource id: {selection_hint:?}"
    );
    assert!(!selection.contains("selected"));

    // Multi-selection is plain and correctly pluralised.
    click_sheet_frame(&mut h, &goat, 6, false, true);
    assert_eq!(h.ui()[selected_label].caption(), "3 frames selected");
    assert_plain_sheet_text("multi selection", h.ui()[selected_label].caption());

    // Single-frame sheet pluralises "1 frame"; a two-frame sheet says "2 frames".
    let spell_icon = DocKey::GfxSheet {
        file: "gfx025".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(spell_icon.clone())));
    h.paint();
    h.paint();
    let icon_info_handle = {
        let index = doc_index(&h, &spell_icon);
        h.app().documents[index].sheet.as_ref().expect("sheet").info
    };
    let icon_info = h.ui()[icon_info_handle].caption().to_owned();
    assert!(
        icon_info.ends_with(" \u{00b7} 2 frames \u{00b7} 100%"),
        "spell icon detail line: {icon_info:?}"
    );
    assert_plain_sheet_text("spell icon header", &icon_info);

    let source = h.app().bitmaps.clone().expect("bitmap source");
    let tile_ids = project.gfx_ids("gfx003");
    let single_id = tile_ids
        .iter()
        .copied()
        .find(|id| {
            let frames = gfx_sheet::sheet_frames("gfx003", *id, &tile_ids, &|resource| {
                source.size(BitmapRef::new(3, resource))
            });
            frames.len() == 1
        })
        .expect("a single-frame tile");
    let single = DocKey::GfxSheet {
        file: "gfx003".to_owned(),
        id: single_id,
    };
    h.send(Msg::Document(DocumentMsg::Open(single.clone())));
    h.paint();
    h.paint();
    let single_info_handle = {
        let index = doc_index(&h, &single);
        h.app().documents[index].sheet.as_ref().expect("sheet").info
    };
    let single_info = h.ui()[single_info_handle].caption().to_owned();
    assert!(
        single_info.ends_with(" \u{00b7} 1 frame \u{00b7} 100%"),
        "single-frame detail line: {single_info:?}"
    );
    assert_plain_sheet_text("single frame header", &single_info);

    // The documented Crow example: frame 5, Walk Down 1, 23 x 23 pixels.
    let crow = DocKey::GfxSheet {
        file: "gfx021".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(crow.clone())));
    h.paint();
    h.paint();
    click_sheet_frame(&mut h, &crow, 4, false, false);
    let crow_frame = {
        let index = doc_index(&h, &crow);
        h.app().documents[index]
            .sheet
            .as_ref()
            .expect("sheet")
            .frame_label
    };
    assert_eq!(
        h.ui()[crow_frame].caption(),
        "Frame 5 of 18: Walk Down 1 \u{00b7} 23 \u{00d7} 23 pixels"
    );
}

#[test]
fn fb5_sheetwords_screenshots_npc_character_effect_and_kinds_both_sizes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb5_sheetwords_screenshots: server test data is missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping fb5_sheetwords_screenshots: client test data is missing");
        return;
    };
    let temp = TempDir::new("fb5-sheetwords-shots");
    let project_dir = temp.path.join("project");
    let project = import_test_project_with_client(&server, &client, &project_dir);
    let mut shots: Vec<(String, u32, &str, &str)> = vec![
        ("gfx021".to_owned(), 7, "goat", "Walk Down 1"),
        ("gfx008".to_owned(), 0, "character", "Walk Female Down 1"),
        ("gfx024".to_owned(), 1, "effect", "Base 2"),
        ("gfx025".to_owned(), 1, "spellicon", "Normal"),
        ("gfx017".to_owned(), 55, "equipment", "Stand Down"),
    ];
    if let Some(id) = project.gfx_ids("gfx003").into_iter().find(|id| *id >= 101) {
        shots.push(("gfx003".to_owned(), id, "tile", "Tile 1"));
    }
    if let Some(id) = project.gfx_ids("gfx006").into_iter().find(|id| *id >= 101) {
        shots.push(("gfx006".to_owned(), id, "wall", "Wall 1"));
    }
    if let Some(id) = project
        .gfx_ids("gfx013")
        .into_iter()
        .filter(|id| *id >= 101)
        .find_map(|id| gfx_lib::entry_id_for_resource("gfx013", id))
    {
        shots.push(("gfx013".to_owned(), id, "paperdoll", "Stand Down"));
    }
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
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui()
                .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
        };
        h.paint();

        for (file, id, name, select_caption) in &shots {
            let doc = DocKey::GfxSheet {
                file: file.clone(),
                id: *id,
            };
            h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
            h.paint();
            h.paint();
            assert!(
                !sheet_doc(&h, &doc).frames.is_empty(),
                "{name} sheet has frames"
            );
            if let Some(index) = sheet_doc(&h, &doc)
                .frames
                .iter()
                .position(|frame| frame.caption == *select_caption)
            {
                click_sheet_frame(&mut h, &doc, index, false, false);
            }
            h.paint();
            save_app_screenshot(&mut h, &format!("fb5-sheetwords-{name}-{label}.png"));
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
    h.press_key(InputKey::Char('p'), command_modifiers());
    h.paint();
    let pick = h.app().search_state.pick;
    assert!(h.ui()[pick].is_open());
    let full_rect = h.ui().popup_rect(0).expect("palette popup rect");
    let state = &h.app().search_state;
    let save = state
        .entries
        .iter()
        .find(|entry| entry.text == "Save")
        .expect("Save command entry");
    assert!(save.fallback.is_some(), "the Save command shows its icon");
    assert!(
        save.detail.contains('S'),
        "the Save command shows its shortcut: {:?}",
        save.detail
    );
    let add_shop = state
        .entries
        .iter()
        .find(|entry| entry.text == "Add Shop")
        .expect("Add Shop command entry");
    assert!(add_shop.fallback.is_none(), "dynamic commands have no icon");
    let open_effects = state
        .entries
        .iter()
        .find(|entry| entry.text == "Open Effects")
        .expect("Open Effects command entry");
    assert!(
        open_effects.lower_terms.contains("spell effect"),
        "the renamed Effects command still answers to its old name: {:?}",
        open_effects.lower_terms
    );
    let effect_entry = state
        .entries
        .iter()
        .find(|entry| entry.text.starts_with("Effect "))
        .expect("an Effects graphics entry");
    assert!(
        effect_entry.lower_terms.contains("spell effect"),
        "Effects entries still answer to spell effect: {:?}",
        effect_entry.lower_terms
    );

    // One matching command fits the popup (heading + one row).
    h.type_text("add shop");
    h.paint();
    assert_eq!(h.app().search_state.filter, "add shop");
    let one_rect = h.ui().popup_rect(0).expect("fitted popup rect");
    assert!(
        one_rect.height < full_rect.height,
        "one match fits the list height: {} < {}",
        one_rect.height,
        full_rect.height
    );
    let shown = h.app().search_state.shown.len();
    assert_eq!(shown, 1, "only Add Shop matches 'add shop'");

    // No matches shows the empty row and stays compact.
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();
    h.press_key(InputKey::Char('p'), command_modifiers());
    h.paint();
    h.type_text("zzzzzz");
    h.paint();
    assert!(h.app().search_state.shown.is_empty());
    assert_eq!(h.ui()[pick].len(), 0);
    let empty_rect = h.ui().popup_rect(0).expect("empty popup rect");
    assert!(
        empty_rect.height <= one_rect.height,
        "the empty row stays one row high: {} <= {}",
        empty_rect.height,
        one_rect.height
    );
    assert_eq!(h.ui()[pick].empty_text(), "No matches");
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
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui()
                .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
        };
        h.paint();
        h.press_key(InputKey::Char('p'), command_modifiers());
        h.paint();
        save_app_screenshot(&mut h, &format!("fb5-sheets-palette-{label}.png"));
        h.type_text("save");
        h.paint();
        save_app_screenshot(&mut h, &format!("fb5-sheets-palette-save-{label}.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
        h.press_key(InputKey::Char('p'), command_modifiers());
        h.paint();
        h.type_text("zzzzzz");
        h.paint();
        save_app_screenshot(&mut h, &format!("fb5-sheets-palette-empty-{label}.png"));
        drop(h);
        drop(hooks);
    }
}

#[test]
fn w7_sheet_add_takes_one_grid_or_strip_image_or_blank_template() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("w7-sheet-add") else {
        eprintln!("skipping w7_sheet_add: test data is missing");
        return;
    };
    let next = dialogs::gfx_next_free_entry(&project, "gfx021");
    let library = DocKey::Gfx("gfx021".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(library.clone())));
    h.paint();
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: library,
        action: crate::msg::GfxResourceAction::Add,
    }));
    h.paint();
    let (template, warnings_label, ok, blank_radio) = {
        let Some(crate::dialogs::GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        assert!(dialog.sheet_mode);
        assert!(dialog.slots.is_empty(), "no 40-row slot list");
        (
            dialog.template.clone().expect("sheet template"),
            dialog.warnings_label,
            dialog.ok,
            dialog.blank_radio,
        )
    };
    let (fw, fh) = template.frame_size.expect("uniform NPC frame cells");
    let count = template.frames.len();
    assert_eq!(count, 18, "NPC sheet has 18 frames");
    assert_eq!((fw, fh), (23, 23));
    assert!(
        h.ui()[blank_radio].is_checked(),
        "Add Entry starts on Blank"
    );
    assert!(h.ui()[ok].is_enabled(), "blank sheet can be added");
    h.send(Msg::Gfx(GfxMsg::AddSource(GfxAddSource::Files)));
    h.paint();
    assert!(
        !h.ui()[ok].is_enabled(),
        "Add is disabled until a complete image is chosen"
    );
    let waiting = h.ui()[warnings_label].caption().to_owned();
    assert!(
        waiting.contains("Choose one strip or grid image for all 18 frames")
            && waiting.contains("blank entry"),
        "plain waiting reason: {waiting}"
    );

    // A wrong-size image is refused with a plain reason, never added silently.
    let wrong = temp.path.join("wrong.png");
    fs::write(&wrong, solid_png(40, 40, [120, 30, 200, 255])).expect("write wrong PNG");
    h.send(Msg::Gfx(GfxMsg::AddSource(GfxAddSource::Files)));
    h.paint();
    h.send(Msg::Gfx(GfxMsg::AddBrowseSlot(0)));
    h.paint();
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: wrong.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    h.paint();
    assert!(
        !h.ui()[ok].is_enabled(),
        "an incomplete or wrongly sized image cannot be added"
    );
    let refusal = h.ui()[warnings_label].caption().to_owned();
    assert!(
        refusal.contains("The image is 40 \u{00d7} 40")
            && refusal.contains("18 frames of 23 \u{00d7} 23")
            && !refusal.contains("Ready"),
        "plain refusal reason: {refusal}"
    );

    // A 6-column x 3-row grid PNG slices into the 18 frames in order.
    let grid = temp.path.join("npc-grid.png");
    let color_for = |index: usize| [10 + index as u8 * 9, 60, 200, 255];
    let png = make_png(fw * 6, fh * 3, |x, y| {
        let col = x / fw;
        let row = y / fh;
        color_for((row * 6 + col) as usize)
    });
    fs::write(&grid, png).expect("write grid PNG");
    h.send(Msg::Gfx(GfxMsg::AddSource(GfxAddSource::Files)));
    h.paint();
    h.send(Msg::Gfx(GfxMsg::AddBrowseSlot(0)));
    h.paint();
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: grid.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    h.paint();
    assert!(
        h.ui()[ok].is_enabled(),
        "a complete grid PNG enables Add: {}",
        h.ui()[warnings_label].caption()
    );
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    h.paint();
    assert!(h.app().gfx_dialog.is_none());

    let created: Vec<u32> = template
        .resources
        .iter()
        .map(|(resource, _, _)| *resource)
        .collect();
    let open = h.app().open.as_ref().unwrap();
    let root = open.path.to_string_lossy().into_owned();
    for (resource, _, _) in &template.resources {
        let image = open
            .project
            .gfx_load_image(&NativeFs, &root, "gfx021", *resource)
            .expect("created NPC sheet bitmap");
        assert_eq!((image.width, image.height), (fw, fh));
    }
    // Frame order matches the template frames: resource slot k's pixels come
    // from grid cell k, including the right edge of each cell.
    for (index, frame) in template.frames.iter().enumerate() {
        let image = open
            .project
            .gfx_load_image(&NativeFs, &root, "gfx021", frame.resource)
            .expect("frame resource");
        let expected = color_for(index);
        for (x, y) in [(0u32, 0u32), (fw - 1, 0), (0, fh - 1), (fw - 1, fh - 1)] {
            let at = ((y * image.width + x) * 4) as usize;
            assert_eq!(
                &image.pixels[at..at + 4],
                &expected,
                "frame {index} pixel ({x},{y})"
            );
        }
    }
    let new_frames = gfx_sheet::sheet_frames(
        "gfx021",
        next,
        &open.project.gfx_ids("gfx021"),
        &|resource| {
            open.project
                .gfx_load_image(&NativeFs, &root, "gfx021", resource)
                .ok()
                .map(|image| (image.width, image.height))
        },
    );
    assert_eq!(new_frames.len(), 18, "added entry is complete");

    // Undo removes every bitmap of the entry from this library document.
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    {
        let open = h.app().open.as_ref().unwrap();
        for resource in &created {
            assert!(
                open.project.gfx_format("gfx021", *resource).is_none(),
                "undo removes bitmap {resource}"
            );
        }
    }

    // Blank Entry creates every template bitmap at the template size in black.
    h.send(Msg::Menu(MenuMsg::Redo));
    h.paint();
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Gfx(
        "gfx021".to_owned(),
    ))));
    h.paint();
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: DocKey::Gfx("gfx021".to_owned()),
        action: crate::msg::GfxResourceAction::Add,
    }));
    h.paint();
    let (blank_resources, blank_size, current_blank) = {
        let Some(crate::dialogs::GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        (
            dialog
                .template
                .as_ref()
                .expect("template")
                .resources
                .iter()
                .map(|(resource, _, _)| *resource)
                .collect::<Vec<_>>(),
            (dialog.blank_width, dialog.blank_height),
            dialog.blank_radio,
        )
    };
    assert!(h.ui()[current_blank].is_checked());
    assert!(h.ui()[current_blank].is_enabled());
    // The template updates with the entry id on undo/redo; use its resources.
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    h.paint();
    assert!(h.app().gfx_dialog.is_none());
    {
        let open = h.app().open.as_ref().unwrap();
        let root = open.path.to_string_lossy().into_owned();
        for resource in &blank_resources {
            let image = open
                .project
                .gfx_load_image(&NativeFs, &root, "gfx021", *resource)
                .expect("blank sheet bitmap");
            assert_eq!((image.width, image.height), blank_size);
            assert!(
                image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| *pixel == [0, 0, 0, 255]),
                "blank frame is the black color key"
            );
        }
    }
}

#[test]
fn w7_sheet_undo_history_is_isolated_and_survives_other_tabs() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("w7-sheet-undo") else {
        eprintln!("skipping w7_sheet_undo: test data is missing");
        return;
    };
    let doc_a = DocKey::GfxSheet {
        file: "gfx021".to_owned(),
        id: 7,
    };
    let doc_b = DocKey::GfxSheet {
        file: "gfx024".to_owned(),
        id: 1,
    };
    for doc in [&doc_a, &doc_b] {
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.paint();
    }
    h.send(Msg::Document(DocumentMsg::Activate(doc_a.clone())));
    click_sheet_frame(&mut h, &doc_a, 0, false, false);
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc_a.clone(),
        action: crate::msg::GfxSheetAction::Clear,
    }));
    h.send(Msg::Document(DocumentMsg::Activate(doc_b.clone())));
    click_sheet_frame(&mut h, &doc_b, 0, false, false);
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc_b.clone(),
        action: crate::msg::GfxSheetAction::Clear,
    }));
    h.paint();
    let (dirty_a, dirty_b) = {
        let a = &h.app().documents[doc_index(&h, &doc_a)];
        let b = &h.app().documents[doc_index(&h, &doc_b)];
        (a.dirty, b.dirty)
    };
    assert!(dirty_a && dirty_b, "both sheet tabs show unsaved changes");

    // Undo in sheet B leaves sheet A's history and pixels untouched.
    let a_resource = sheet_doc(&h, &doc_a).frames[0].resource;
    let b_resource = sheet_doc(&h, &doc_b).frames[0].resource;
    let a_after = load_resource_image(&h, "gfx021", a_resource);
    let b_before = load_resource_image(&h, "gfx024", b_resource);
    assert_eq!(&b_before.pixels[..4], &[0, 0, 0, 255]);
    h.send(Msg::Document(DocumentMsg::Activate(doc_b.clone())));
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    assert!(
        load_resource_image(&h, "gfx024", b_resource)
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| *pixel != [0, 0, 0, 255]),
        "undo in sheet B restores its own frame"
    );
    assert_eq!(load_resource_image(&h, "gfx021", a_resource), a_after);
    assert!(
        h.app().documents[doc_index(&h, &doc_a)].dirty,
        "sheet A stays dirty"
    );
    assert!(!h.app().documents[doc_index(&h, &doc_b)].dirty);

    // A record edit has its own history; undoing it does not disturb sheet A.
    let item_key = project
        .tables
        .get("items")
        .and_then(|items| items.keys().next().cloned())
        .expect("an item");
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    let old_name =
        match h.app().open.as_ref().unwrap().project.tables["items"][&item_key].get("name") {
            Some(Value::Str(name)) => name.clone(),
            other => panic!("item name: {other:?}"),
        };
    h.send(Msg::Editor(EditorMsg::Str {
        doc: item_doc.clone(),
        path: FieldPath::new("name"),
        value: "Renamed for undo".to_owned(),
        coalesce: false,
    }));
    h.paint();
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    let name_after =
        match h.app().open.as_ref().unwrap().project.tables["items"][&item_key].get("name") {
            Some(Value::Str(name)) => name.clone(),
            other => panic!("item name: {other:?}"),
        };
    assert_eq!(name_after, old_name);
    assert_eq!(
        load_resource_image(&h, "gfx021", a_resource),
        a_after,
        "record undo never touches the sheet document's edits"
    );
}

fn sheet_frame_images(h: &Harness<App>, doc: &DocKey) -> Vec<Rgba8Image> {
    let sheet = sheet_doc(h, doc);
    let file = sheet.file.clone();
    let frames = sheet.frames.clone();
    let open = h.app().open.as_ref().expect("project open");
    let root = open.path.to_string_lossy().into_owned();
    frames
        .iter()
        .map(|frame| {
            let resource = open
                .project
                .gfx_load_image(&NativeFs, &root, &file, frame.resource)
                .expect("sheet resource image");
            gfx_sheet::slice_image(&resource, frame.rect).expect("frame slice")
        })
        .collect()
}

fn sorted_frame_pixels(images: &[Rgba8Image]) -> Vec<(u32, u32, Vec<u8>)> {
    let mut out: Vec<(u32, u32, Vec<u8>)> = images
        .iter()
        .map(|image| (image.width, image.height, image.pixels.clone()))
        .collect();
    out.sort();
    out
}

fn sheet_error_message(h: &Harness<App>) -> Option<String> {
    match h.app().gfx_dialog.as_ref() {
        Some(crate::dialogs::GfxDialog::Error(dialog)) => Some(dialog.message.clone()),
        _ => None,
    }
}

fn dismiss_sheet_error(h: &mut Harness<App>) {
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    h.paint();
}

#[test]
fn r2_content_sheet_moves_reorder_exactly_at_both_ends_and_undo_redo() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r2-content-moves") else {
        eprintln!("skipping r2_content_sheet_moves_reorder_exactly...: test data is missing");
        return;
    };
    let doc = DocKey::GfxSheet {
        file: "gfx021".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    let original = sheet_frame_images(&h, &doc);
    let count = original.len();
    assert_eq!(count, 18);
    let original_set = sorted_frame_pixels(&original);
    let undo_len = |h: &Harness<App>| h.app().documents[doc_index(h, &doc)].undo.len();
    let move_frame = |h: &mut Harness<App>, selected: &[usize], left: bool, first: usize| {
        click_sheet_frame(h, &doc, first, false, false);
        for &index in &selected[1..] {
            click_sheet_frame(h, &doc, index, false, true);
        }
        h.send(Msg::Gfx(GfxMsg::SheetAction {
            doc: doc.clone(),
            action: if left {
                crate::msg::GfxSheetAction::MoveLeft
            } else {
                crate::msg::GfxSheetAction::MoveRight
            },
        }));
        h.paint();
    };

    // Single frame right in the middle, then undo and redo identical pixels.
    move_frame(&mut h, &[4], false, 4);
    let moved = sheet_frame_images(&h, &doc);
    assert_eq!(moved[4], original[5]);
    assert_eq!(moved[5], original[4]);
    for index in (0..count).filter(|index| *index != 4 && *index != 5) {
        assert_eq!(moved[index], original[index], "frame {index} unchanged");
    }
    assert_eq!(sorted_frame_pixels(&moved), original_set);
    assert_eq!(undo_len(&h), 1);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    assert_eq!(sheet_frame_images(&h, &doc), original);
    h.send(Msg::Menu(MenuMsg::Redo));
    h.paint();
    assert_eq!(sheet_frame_images(&h, &doc), moved);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();

    // Single frame left at the end.
    let last = count - 1;
    move_frame(&mut h, &[last], true, last);
    let moved = sheet_frame_images(&h, &doc);
    assert_eq!(moved[last - 1], original[last]);
    assert_eq!(moved[last], original[last - 1]);
    assert_eq!(sorted_frame_pixels(&moved), original_set);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    assert_eq!(sheet_frame_images(&h, &doc), original);

    // Range right at the start.
    move_frame(&mut h, &[0, 1], false, 0);
    let moved = sheet_frame_images(&h, &doc);
    assert_eq!(moved[0], original[2]);
    assert_eq!(moved[1], original[0]);
    assert_eq!(moved[2], original[1]);
    for index in 3..count {
        assert_eq!(moved[index], original[index], "frame {index} unchanged");
    }
    assert_eq!(sorted_frame_pixels(&moved), original_set);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    assert_eq!(sheet_frame_images(&h, &doc), original);

    // Range left at the end.
    move_frame(&mut h, &[last - 1, last], true, last - 1);
    let moved = sheet_frame_images(&h, &doc);
    assert_eq!(moved[last - 2], original[last - 1]);
    assert_eq!(moved[last - 1], original[last]);
    assert_eq!(moved[last], original[last - 2]);
    assert_eq!(sorted_frame_pixels(&moved), original_set);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    assert_eq!(sheet_frame_images(&h, &doc), original);

    // Moving past either end changes nothing and adds no undo step.
    let before_undo = undo_len(&h);
    move_frame(&mut h, &[0], true, 0);
    assert_eq!(sheet_frame_images(&h, &doc), original);
    assert_eq!(undo_len(&h), before_undo);
    move_frame(&mut h, &[last], false, last);
    assert_eq!(sheet_frame_images(&h, &doc), original);
    assert_eq!(undo_len(&h), before_undo);
    move_frame(&mut h, &[0, 1], true, 0);
    assert_eq!(sheet_frame_images(&h, &doc), original);
    assert_eq!(undo_len(&h), before_undo);
    move_frame(&mut h, &[last - 1, last], false, last - 1);
    assert_eq!(sheet_frame_images(&h, &doc), original);
    assert_eq!(undo_len(&h), before_undo);
}

#[test]
fn r2_content_sheet_move_refuses_unreadable_frame_and_changes_nothing() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project_full("r2-content-badmove")
    else {
        eprintln!("skipping r2_content_sheet_move_refuses...: test data is missing");
        return;
    };
    let doc = DocKey::GfxSheet {
        file: "gfx021".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    let frames = sheet_doc(&h, &doc).frames.clone();
    let corrupt_index = 5;
    let corrupt = frames[corrupt_index].clone();
    let root = h.app().open.as_ref().expect("open").path.to_path_buf();
    let before_pngs: Vec<(u32, Vec<u8>)> = frames
        .iter()
        .map(|frame| {
            (
                frame.resource,
                load_resource_png(&h, "gfx021", frame.resource),
            )
        })
        .collect();
    let bad_path = root
        .join("gfx")
        .join("gfx021")
        .join(format!("{}.png", corrupt.resource));
    fs::write(&bad_path, b"not a png image").expect("corrupt sheet resource");
    let undo_before = h.app().documents[doc_index(&h, &doc)].undo.len();
    click_sheet_frame(&mut h, &doc, corrupt_index, false, false);
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::MoveRight,
    }));
    h.paint();
    let message = sheet_error_message(&h).expect("move shows a plain error");
    assert!(
        message.contains(&corrupt.caption),
        "the error names the frame: {message:?}"
    );
    assert!(
        message.to_lowercase().contains("could not be read")
            || message.to_lowercase().contains("nothing was moved"),
        "the error says why and that nothing changed: {message:?}"
    );
    assert!(
        !message.contains(&root.to_string_lossy().into_owned()),
        "the error has no raw project path: {message:?}"
    );
    assert_eq!(
        h.app().documents[doc_index(&h, &doc)].undo.len(),
        undo_before,
        "no undo step is added"
    );
    for (resource, png) in before_pngs {
        if resource == corrupt.resource {
            continue;
        }
        assert_eq!(
            load_resource_png(&h, "gfx021", resource),
            png,
            "resource {resource} is unchanged"
        );
    }
    assert_eq!(
        fs::read(&bad_path).expect("corrupt file stays"),
        b"not a png image"
    );
}

#[test]
fn r2_content_sheet_frame_edits_are_all_or_nothing() {
    crate::watch::set_watching_off_for_test(true);
    let Some((mut h, temp, _hooks, _project)) = g1_import_project_full("r2-content-atomic") else {
        crate::watch::set_watching_off_for_test(false);
        eprintln!("skipping r2_content_sheet_frame_edits_are_all_or_nothing: test data is missing");
        return;
    };
    let doc = DocKey::GfxSheet {
        file: "gfx021".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    let frames = sheet_doc(&h, &doc).frames.clone();
    let boundary = (1..frames.len())
        .find(|index| frames[*index].resource != frames[*index - 1].resource)
        .expect("two resources in the sheet");
    let first = frames[boundary - 1].clone();
    let second = frames[boundary].clone();
    let before_first = load_resource_png(&h, "gfx021", first.resource);
    let root = h.app().open.as_ref().expect("open").path.to_path_buf();
    let bad_path = root
        .join("gfx")
        .join("gfx021")
        .join(format!("{}.png", second.resource));
    fs::write(&bad_path, b"not a png image").expect("corrupt second resource");
    let undo_len = |h: &Harness<App>| h.app().documents[doc_index(h, &doc)].undo.len();
    let select_both = |h: &mut Harness<App>| {
        click_sheet_frame(h, &doc, boundary - 1, false, false);
        click_sheet_frame(h, &doc, boundary, false, true);
    };
    let undo_before = undo_len(&h);

    // Clear spans both resources; the second fails after the first was prepared.
    select_both(&mut h);
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::Clear,
    }));
    h.paint();
    let message = sheet_error_message(&h).expect("clear shows a plain error");
    assert!(
        message.contains(&second.caption)
            && !message.contains(&root.to_string_lossy().into_owned()),
        "clear names the frame without a raw path: {message:?}"
    );
    assert_eq!(undo_len(&h), undo_before, "failed clear adds no undo step");
    assert_eq!(
        load_resource_png(&h, "gfx021", first.resource),
        before_first,
        "first resource is unchanged after the second fails"
    );
    dismiss_sheet_error(&mut h);

    // The watcher seeing the broken PNG first must not hide Replace's error.
    h.send(Msg::Watch(crate::msg::WatchMsg::Changed {
        paths: vec![format!("gfx/gfx021/{}.png", second.resource)],
    }));
    h.paint();
    assert!(
        sheet_error_message(&h).is_none(),
        "the watcher batch itself leaves no error dialog open"
    );

    // Replace (import) a strip covering the same two resources behaves the same.
    let strip = temp.path.join("atomic-strip.png");
    fs::write(
        &strip,
        make_png(first.rect.width * 2, first.rect.height, |_, _| {
            [40, 200, 90, 255]
        }),
    )
    .expect("write strip");
    select_both(&mut h);
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: doc.clone(),
        action: crate::msg::GfxSheetAction::Replace,
    }));
    h.paint();
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: strip.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    h.paint();
    let message = sheet_error_message(&h).expect("replace shows a plain error");
    assert!(
        message.contains(&second.caption)
            && !message.contains(&root.to_string_lossy().into_owned()),
        "replace names the frame without a raw path: {message:?}"
    );
    assert_eq!(
        undo_len(&h),
        undo_before,
        "failed replace adds no undo step"
    );
    assert_eq!(
        load_resource_png(&h, "gfx021", first.resource),
        before_first,
        "first resource is unchanged after replace fails"
    );
}

#[test]
fn r2_content_sheet_toolbar_has_no_dead_frame_buttons_and_closes_the_gap() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r2-content-toolbar") else {
        eprintln!("skipping r2_content_sheet_toolbar...: test data is missing");
        return;
    };
    let doc = DocKey::GfxSheet {
        file: "gfx021".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    for button in h.widgets::<Button<Msg>>() {
        let caption = h.ui()[button].caption().replace('&', "");
        assert!(
            caption != "Add Frame" && caption != "Remove Frame",
            "dead sheet button {caption:?} is removed"
        );
    }
    let (move_right, animate) = {
        let buttons = &sheet_doc(&h, &doc).buttons;
        (buttons.move_right, buttons.animate)
    };
    let right_rect = h.widget_rect(move_right).expect("Move Right");
    let animate_rect = h.widget_rect(animate).expect("Animate");
    assert!(
        (animate_rect.x - right_rect.right()).abs() <= 8,
        "Animate closes the gap left by the removed buttons: right edge {}, Animate x {}",
        right_rect.right(),
        animate_rect.x
    );
}

#[test]
fn r4_libraries_sheet_grid_touchpad_zooms_around_pointer_and_plain_scroll_pans() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r4-sheet-touchpad") else {
        eprintln!(
            "skipping r4_libraries_sheet_grid_touchpad_zooms_around_pointer_and_plain_scroll_pans: test data is missing"
        );
        return;
    };
    let doc = DocKey::GfxSheet {
        file: "gfx024".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    for _ in 0..2 {
        h.send(Msg::Gfx(GfxMsg::SheetAction {
            doc: doc.clone(),
            action: crate::msg::GfxSheetAction::ZoomIn,
        }));
    }
    h.paint();
    assert_eq!(sheet_doc(&h, &doc).zoom, 200);

    let canvas = sheet_doc(&h, &doc).canvas;
    let scroll = sheet_doc(&h, &doc).scroll;
    let (x, y, w, hh) = sheet_doc(&h, &doc).cell_rects[0];
    let canvas_rect = h.widget_rect(canvas).expect("sheet canvas");
    // A tile larger than the viewport so the grid can pan and zoom around it.
    let global = Point::new(canvas_rect.x + x + w / 2, canvas_rect.y + y + hh / 2);
    let frame_under_pointer = |h: &Harness<App>| -> Option<usize> {
        let canvas_rect = h.widget_rect(canvas).expect("sheet canvas");
        let rects = &sheet_doc(h, &doc).cell_rects;
        let p = Point::new(global.x - canvas_rect.x, global.y - canvas_rect.y);
        rects
            .iter()
            .position(|(cx, cy, cw, ch)| p.x >= *cx && p.y >= *cy && p.x < cx + cw && p.y < cy + ch)
    };
    let before_frame = frame_under_pointer(&h);
    assert!(before_frame.is_some());

    // Many tiny Ctrl+touchpad steps do not zoom yet; crossing 15 px is one step.
    h.hold(command_modifiers());
    for _ in 0..5 {
        h.wheel_pixels(global, 0.0, -2.0);
    }
    h.paint();
    assert_eq!(sheet_doc(&h, &doc).zoom, 200);
    h.wheel_pixels(global, 0.0, -6.0);
    h.paint();
    assert_eq!(sheet_doc(&h, &doc).zoom, 300);
    assert_eq!(
        frame_under_pointer(&h),
        before_frame,
        "zoom keeps the frame under the pointer"
    );
    h.hold(Modifiers::NONE);

    // Plain two-finger scroll pans the grid without changing zoom.
    let before_scroll = h.ui()[scroll].scroll_position();
    h.wheel_pixels(global, 0.0, -24.0);
    h.paint();
    assert_eq!(sheet_doc(&h, &doc).zoom, 300);
    assert_ne!(
        h.ui()[scroll].scroll_position(),
        before_scroll,
        "plain touchpad scroll pans the sheet grid"
    );

    // Pinch zooms without Ctrl; small pinches accumulate.
    let zoom_before_pinch = sheet_doc(&h, &doc).zoom;
    let rect = h
        .widget_rect(sheet_doc(&h, &doc).preview)
        .expect("sheet preview");
    let preview_point = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    h.pinch_gesture(preview_point, 0.0, bevel::GesturePhase::Started);
    for _ in 0..4 {
        h.pinch(preview_point, 0.05);
    }
    h.pinch_gesture(preview_point, 0.0, bevel::GesturePhase::Ended);
    h.paint();
    let (sheet_preview, grid_zoom) = {
        let sheet = sheet_doc(&h, &doc);
        (sheet.preview, sheet.zoom)
    };
    let preview_camera = h.ui()[sheet_preview].renderer().camera();
    assert!(
        preview_camera.zoom_percent() > 100,
        "pinch zooms the sheet preview without Ctrl"
    );
    assert_eq!(
        grid_zoom, zoom_before_pinch,
        "preview pinch does not change the grid"
    );
}

fn sheet_test_open_library(h: &mut Harness<App>, file: &str, entry_id: u32) -> DocKey {
    let doc = DocKey::Gfx(file.to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    let index = doc_index(h, &doc);
    let row = h.app().documents[index]
        .gfx
        .as_ref()
        .unwrap()
        .visible
        .iter()
        .position(|entry_index| {
            h.app().documents[index].gfx.as_ref().unwrap().entries[*entry_index].id == entry_id
        })
        .expect("library entry visible");
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: doc.clone(),
        row,
    }));
    h.paint();
    doc
}

#[test]
fn r4_libraries_export_sheet_then_add_from_files_gives_identical_frames() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("r4-sheet-roundtrip") else {
        eprintln!(
            "skipping r4_libraries_export_sheet_then_add_from_files_gives_identical_frames: test data is missing"
        );
        return;
    };
    let original_id = 7u32;
    let sheet_key = DocKey::GfxSheet {
        file: "gfx021".to_owned(),
        id: original_id,
    };
    h.send(Msg::Document(DocumentMsg::Open(sheet_key.clone())));
    h.paint();
    let original_frames = sheet_doc(&h, &sheet_key).frames.clone();
    let export_dir = temp.path.join("exported-sheet");
    fs::create_dir_all(&export_dir).expect("export folder");
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: sheet_key,
        action: crate::msg::GfxSheetAction::ExportSheet,
    }));
    h.send(Msg::Gfx(GfxMsg::GfxFolderDialogResult(
        FolderDialogResult::Folder {
            path: export_dir.to_string_lossy().into_owned(),
        },
    )));
    h.paint();
    for index in 0..original_frames.len() {
        assert!(
            export_dir
                .join(format!("gfx021-{original_id}-frame{:02}.png", index + 1))
                .exists(),
            "Export Sheet writes frame {}",
            index + 1
        );
    }

    // Dropping the exported folder on the library opens Add with every slot
    // matched by its exported name and every picture previewed.
    let library = sheet_test_open_library(&mut h, "gfx021", original_id);
    h.send(Msg::Gfx(GfxMsg::DocFilesDropped {
        doc: library.clone(),
        item: None,
        files: vec![DroppedFile::from_path(export_dir.clone())],
    }));
    h.paint();
    let (slot_count, assigned, view_count, views, labels, unused_label, ok_button) = {
        let Some(crate::dialogs::GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog after dropping exported folder");
        };
        assert!(dialog.sheet_mode);
        assert_eq!(dialog.sheet_slot_assignments.len(), original_frames.len());
        let assigned = dialog
            .sheet_slot_assignments
            .iter()
            .filter(|slot| slot.is_some())
            .count();
        (
            dialog.sheet_slot_assignments.len(),
            assigned,
            dialog.sheet_slot_views.len(),
            dialog.sheet_slot_views.clone(),
            dialog.sheet_slot_file_labels.clone(),
            dialog.sheet_unused_label.expect("unused files label"),
            dialog.ok,
        )
    };
    let unused_caption = h.ui()[unused_label].caption().to_owned();
    let mut empty_pictures = 0usize;
    for (view, label) in views.iter().zip(labels.iter()) {
        let caption = h.ui()[*label].caption().to_owned();
        if caption == "empty picture" {
            assert!(
                h.ui()[*view].image().is_none(),
                "an empty slot preview stays blank"
            );
            empty_pictures += 1;
        } else {
            assert!(
                h.ui()[*view].image().is_some(),
                "a non-empty slot preview shows its picture: {caption:?}"
            );
        }
    }
    assert!(
        empty_pictures > 0,
        "the exported NPC has empty idle frames shown as empty picture"
    );
    assert_eq!(slot_count, original_frames.len());
    assert_eq!(assigned, original_frames.len());
    assert_eq!(view_count, original_frames.len());
    assert_eq!(unused_caption, "All chosen files are used.");
    assert!(h.ui()[ok_button].is_enabled());

    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    h.paint();
    let new_id = {
        let next = dialogs::gfx_next_free_entry(&project, "gfx021");
        assert_ne!(next, original_id);
        next
    };
    let open_root = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .path
        .to_string_lossy()
        .into_owned();
    let new_frames = {
        let open = h.app().open.as_ref().unwrap();
        gfx_sheet::sheet_frames(
            "gfx021",
            new_id,
            &open.project.gfx_ids("gfx021"),
            &|resource| {
                open.project
                    .gfx_load_image(&NativeFs, &open_root, "gfx021", resource)
                    .ok()
                    .map(|image| (image.width, image.height))
            },
        )
    };
    assert_eq!(new_frames.len(), original_frames.len());
    for (source, added) in original_frames.iter().zip(new_frames.iter()) {
        let open = h.app().open.as_ref().unwrap();
        let a = open
            .project
            .gfx_load_image(&NativeFs, &open_root, "gfx021", source.resource)
            .expect("source frame");
        let b = open
            .project
            .gfx_load_image(&NativeFs, &open_root, "gfx021", added.resource)
            .expect("added frame");
        assert_eq!(
            gfx_sheet::slice_image(&a, source.rect),
            gfx_sheet::slice_image(&b, added.rect),
            "exported and imported frame {} is identical",
            source.caption
        );
    }
    let added_resources: Vec<u32> = new_frames.iter().map(|frame| frame.resource).collect();
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    for resource in &added_resources {
        assert!(
            h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .gfx_format("gfx021", *resource)
                .is_none(),
            "one undo removes the imported sheet"
        );
    }
    h.send(Msg::Menu(MenuMsg::Redo));
    h.paint();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gfx_ids("gfx021")
            .iter()
            .filter(|resource| added_resources.contains(resource))
            .count(),
        added_resources.len()
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();

    // Extra files are listed as unused, pictures can move and be cleared, and
    // leaving an optional NPC idle slot empty is allowed.
    let mut files: Vec<DroppedFile> = original_frames
        .iter()
        .enumerate()
        .map(|(index, _)| {
            DroppedFile::from_path(
                export_dir.join(format!("gfx021-{original_id}-frame{:02}.png", index + 1)),
            )
        })
        .collect();
    let extra = temp.path.join("not_part_of_the_sheet.png");
    fs::write(&extra, solid_png(23, 23, [1, 2, 3, 255])).expect("extra PNG");
    files.push(DroppedFile::from_path(extra));
    let library = sheet_test_open_library(&mut h, "gfx021", original_id);
    h.send(Msg::Gfx(GfxMsg::DocFilesDropped {
        doc: library.clone(),
        item: None,
        files,
    }));
    h.paint();
    {
        let (unused_label, first_pixels) = {
            let Some(crate::dialogs::GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
                panic!("Add dialog");
            };
            (
                dialog.sheet_unused_label.expect("unused label"),
                dialog.sheet_slot_assignments[0]
                    .as_ref()
                    .map(|slot| slot.image.pixels[..4].to_vec()),
            )
        };
        let caption = h.ui()[unused_label].caption().to_owned();
        assert!(
            caption.contains("not_part_of_the_sheet.png"),
            "unused file is named: {caption}"
        );
        assert!(first_pixels.is_some(), "the first slot has its picture");
    }
    // Move slot 0's picture to slot 1 (swapping), then clear slot 0.
    let first_file_index = {
        let Some(crate::dialogs::GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            unreachable!()
        };
        dialog.sheet_slot_assignments[0]
            .as_ref()
            .unwrap()
            .file_index
    };
    h.send(Msg::Gfx(GfxMsg::AddSlotMove { slot: 0, delta: 1 }));
    h.paint();
    {
        let Some(crate::dialogs::GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            unreachable!()
        };
        assert_eq!(
            dialog.sheet_slot_assignments[1]
                .as_ref()
                .map(|a| a.file_index),
            Some(first_file_index),
            "the picture moved to the next slot"
        );
    }
    h.send(Msg::Gfx(GfxMsg::AddSlotClear { slot: 1 }));
    h.paint();
    {
        let Some(crate::dialogs::GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            unreachable!()
        };
        assert!(dialog.sheet_slot_assignments[1].is_none());
        // Slot 1 (Idle Down) is optional; clearing slot 0 would be required.
        h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
    }
    h.paint();

    // Natural file order: 2 before 10 when names do not name a slot.
    let library = sheet_test_open_library(&mut h, "gfx021", original_id);
    let frame_dir = temp.path.join("natural");
    fs::create_dir_all(&frame_dir).expect("natural folder");
    let mut dropped = Vec::new();
    for number in [10, 2, 1] {
        let path = frame_dir.join(format!("{number}.png"));
        fs::write(&path, solid_png(23, 23, [number as u8, 20, 30, 255])).expect("natural PNG");
        dropped.push(DroppedFile::from_path(path));
    }
    h.send(Msg::Gfx(GfxMsg::DocFilesDropped {
        doc: library,
        item: None,
        files: dropped,
    }));
    h.paint();
    {
        let Some(crate::dialogs::GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog natural");
        };
        let names: Vec<String> = (0..3)
            .map(|slot| {
                let assignment = dialog.sheet_slot_assignments[slot].as_ref().unwrap();
                dialog.sheet_files[assignment.file_index]
                    .path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, ["1.png", "2.png", "10.png"]);
    }
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
    h.paint();
}

#[test]
fn r4_libraries_sheet_import_allows_optional_empty_slot_and_mixed_frame_sizes() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("r4-sheet-mixed") else {
        eprintln!(
            "skipping r4_libraries_sheet_import_allows_optional_empty_slot_and_mixed_frame_sizes: test data is missing"
        );
        return;
    };
    // NPC: leaving optional Idle Down (slot 1) empty is allowed; all other
    // exported frame files still make a complete entry.
    let original_id = 7u32;
    let sheet_key = DocKey::GfxSheet {
        file: "gfx021".to_owned(),
        id: original_id,
    };
    h.send(Msg::Document(DocumentMsg::Open(sheet_key.clone())));
    h.paint();
    let original_frames = sheet_doc(&h, &sheet_key).frames.clone();
    let export_dir = temp.path.join("npc-optional");
    fs::create_dir_all(&export_dir).expect("export folder");
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: sheet_key,
        action: crate::msg::GfxSheetAction::ExportSheet,
    }));
    h.send(Msg::Gfx(GfxMsg::GfxFolderDialogResult(
        FolderDialogResult::Folder {
            path: export_dir.to_string_lossy().into_owned(),
        },
    )));
    h.paint();
    let files: Vec<DroppedFile> = (0..original_frames.len())
        .filter(|index| *index != 1)
        .map(|index| {
            DroppedFile::from_path(
                export_dir.join(format!("gfx021-{original_id}-frame{:02}.png", index + 1)),
            )
        })
        .collect();
    let library = sheet_test_open_library(&mut h, "gfx021", original_id);
    h.send(Msg::Gfx(GfxMsg::DocFilesDropped {
        doc: library,
        item: None,
        files,
    }));
    h.paint();
    let (ok, unused_label) = {
        let Some(crate::dialogs::GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        assert!(
            dialog.sheet_slot_assignments[1].is_none(),
            "optional idle slot is left empty"
        );
        let unused_label = dialog.sheet_unused_label.expect("unused label");
        (dialog.ok, unused_label)
    };
    assert_eq!(
        h.ui()[unused_label].caption(),
        "All chosen files are used.",
        "the missing optional slot does not make the other files unused"
    );
    assert!(
        h.ui()[ok].is_enabled(),
        "leaving an optional slot empty still allows Add"
    );
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    h.paint();
    let new_id = dialogs::gfx_next_free_entry(&project, "gfx021");
    let open_root = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .path
        .to_string_lossy()
        .into_owned();
    let new_frames = {
        let open = h.app().open.as_ref().unwrap();
        gfx_sheet::sheet_frames(
            "gfx021",
            new_id,
            &open.project.gfx_ids("gfx021"),
            &|resource| {
                open.project
                    .gfx_load_image(&NativeFs, &open_root, "gfx021", resource)
                    .ok()
                    .map(|image| (image.width, image.height))
            },
        )
    };
    assert_eq!(new_frames.len(), original_frames.len() - 1);
    assert!(
        !new_frames.iter().any(|frame| frame.caption == "Idle Down"),
        "the empty optional frame's bitmap is left out"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();

    // Mixed-size sheet (map item ground + icon): exported PNGs of different
    // sizes import together without the old dead-end message.
    let item_id = gfx_lib::group_entries("gfx023", &project.gfx_ids("gfx023"))[0].id;
    let item_sheet = DocKey::GfxSheet {
        file: "gfx023".to_owned(),
        id: item_id,
    };
    h.send(Msg::Document(DocumentMsg::Open(item_sheet.clone())));
    h.paint();
    let item_frames = sheet_doc(&h, &item_sheet).frames.clone();
    let sizes: std::collections::BTreeSet<(u32, u32)> = item_frames
        .iter()
        .map(|frame| (frame.rect.width, frame.rect.height))
        .collect();
    assert!(sizes.len() > 1, "map item sheet mixes frame sizes");
    let item_dir = temp.path.join("item-export");
    fs::create_dir_all(&item_dir).expect("item export folder");
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: item_sheet,
        action: crate::msg::GfxSheetAction::ExportSheet,
    }));
    h.send(Msg::Gfx(GfxMsg::GfxFolderDialogResult(
        FolderDialogResult::Folder {
            path: item_dir.to_string_lossy().into_owned(),
        },
    )));
    h.paint();
    let library = sheet_test_open_library(&mut h, "gfx023", item_id);
    h.send(Msg::Gfx(GfxMsg::DocFilesDropped {
        doc: library,
        item: None,
        files: vec![DroppedFile::from_path(item_dir)],
    }));
    h.paint();
    let (ok, warnings_label) = {
        let Some(crate::dialogs::GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog mixed");
        };
        assert_eq!(
            dialog
                .sheet_slot_assignments
                .iter()
                .filter(|slot| slot.is_some())
                .count(),
            item_frames.len()
        );
        (dialog.ok, dialog.warnings_label)
    };
    let warnings_caption = h.ui()[warnings_label].caption().to_owned();
    assert!(
        !warnings_caption.contains("Add its bitmaps individually"),
        "dead-end message is gone: {warnings_caption}"
    );
    assert!(
        h.ui()[ok].is_enabled(),
        "mixed frame sizes are accepted: {warnings_caption}"
    );
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    h.paint();
    let new_item_id = dialogs::gfx_next_free_entry(&project, "gfx023");
    let new_item_frames = {
        let open = h.app().open.as_ref().unwrap();
        gfx_sheet::sheet_frames(
            "gfx023",
            new_item_id,
            &open.project.gfx_ids("gfx023"),
            &|resource| {
                open.project
                    .gfx_load_image(&NativeFs, &open_root, "gfx023", resource)
                    .ok()
                    .map(|image| (image.width, image.height))
            },
        )
    };
    assert_eq!(new_item_frames.len(), item_frames.len());
    for (source, added) in item_frames.iter().zip(new_item_frames.iter()) {
        let open = h.app().open.as_ref().unwrap();
        let a = open
            .project
            .gfx_load_image(&NativeFs, &open_root, "gfx023", source.resource)
            .expect("source item frame");
        let b = open
            .project
            .gfx_load_image(&NativeFs, &open_root, "gfx023", added.resource)
            .expect("added item frame");
        assert_eq!(
            gfx_sheet::slice_image(&a, source.rect),
            gfx_sheet::slice_image(&b, added.rect)
        );
    }
}

type SyntheticFrameColors = BTreeMap<(String, u32, usize), [u8; 4]>;

fn synthetic_frame_color(counter: u64) -> [u8; 4] {
    let r = 32 + (counter % 200) as u8;
    let g = 32 + ((counter / 200) % 200) as u8;
    let b = 32 + ((counter / 40_000) % 200) as u8;
    [r, g, b, 255]
}

#[allow(clippy::too_many_arguments)]
fn put_synthetic_frame(
    project: &mut Project,
    colors: &mut SyntheticFrameColors,
    counter: &mut u64,
    file: &str,
    entry_id: u32,
    resource: u32,
    width: u32,
    height: u32,
) {
    let layout = gfx_sheet::resource_layout(file, entry_id, resource, width, height);
    let mut image = Rgba8Image {
        width,
        height,
        pixels: vec![0u8; (width * height * 4) as usize],
    };
    for pixel in image.pixels.as_chunks_mut::<4>().0 {
        pixel.copy_from_slice(&[0, 0, 0, 255]);
    }
    for frame in &layout.frames {
        let color = synthetic_frame_color(*counter);
        *counter += 1;
        colors.insert((file.to_owned(), resource, frame.slice), color);
        let seed = u64::from(resource) * 131 + frame.slice as u64 + 7;
        let max_x = frame.rect.width.saturating_sub(2).clamp(1, 12) as u64;
        let max_y = frame.rect.height.saturating_sub(2).clamp(1, 12) as u64;
        let local_x = (1 + seed % max_x).min(u64::from(frame.rect.width.saturating_sub(1))) as u32;
        let local_y =
            (1 + (seed / 7) % max_y).min(u64::from(frame.rect.height.saturating_sub(1))) as u32;
        let x = frame.rect.x + local_x;
        let y = frame.rect.y + local_y;
        let at = ((y * width + x) * 4) as usize;
        image.pixels[at..at + 4].copy_from_slice(&color);
    }
    project
        .gfx_insert_image(
            file,
            resource,
            &image,
            eostudio_egf::bitmap::BitmapFormat::default_new(),
        )
        .expect("insert synthetic frame bitmap");
}

fn synth_project_with_frames(
    label: &str,
) -> Option<(Harness<App>, TempDir, TestHooks, SyntheticFrameColors)> {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    fs::create_dir_all(&project_dir).expect("project dir");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "Synthetic Frames").expect("preset");
    let mut colors = BTreeMap::new();
    let mut counter = 1u64;
    let mut add_stride = |file: &str, entry_id: u32, width: u32, height: u32| {
        for resource in gfx_lib::entry_resources(file, entry_id) {
            put_synthetic_frame(
                &mut project,
                &mut colors,
                &mut counter,
                file,
                entry_id,
                resource,
                width,
                height,
            );
        }
    };
    add_stride("gfx009", 1, 32, 36);
    add_stride("gfx011", 1, 32, 36);
    add_stride("gfx013", 1, 32, 36);
    add_stride("gfx015", 1, 32, 36);
    add_stride("gfx017", 1, 32, 36);
    add_stride("gfx017", 42, 32, 36);
    add_stride("gfx019", 2, 32, 36);
    add_stride("gfx019", 10, 32, 36);
    add_stride("gfx021", 7, 24, 24);
    add_stride("gfx021", 22, 24, 24);
    add_stride("gfx024", 1, 40, 10);
    add_stride("gfx025", 1, 68, 32);
    add_stride("gfx023", 1, 16, 16);
    // Character body sheets (resources 101..109) for a normal skin (0) and a
    // kind skin (8).
    for (resource, width, height) in [
        (101, 72, 696),
        (102, 416, 732),
        (103, 192, 696),
        (104, 72, 744),
        (105, 96, 624),
        (106, 96, 516),
        (107, 100, 696),
        (108, 143, 336),
        (109, 96, 129),
    ] {
        for entry_id in [0, 8] {
            put_synthetic_frame(
                &mut project,
                &mut colors,
                &mut counter,
                "gfx008",
                entry_id,
                resource,
                width,
                height,
            );
        }
    }
    project
        .save(&NativeFs, &root)
        .expect("save synthetic project");
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1400, 900).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    Some((h, temp, hooks, colors))
}

fn scene_contains_color(
    scene: &eostudio_render::Scene,
    source: &crate::bitmap_source::AppBitmapSource,
    color: [u8; 4],
) -> bool {
    for sprite in &scene.sprites {
        let Some(image) = source.pixels(sprite.src) else {
            continue;
        };
        let (x0, y0, x1, y1) = match sprite.src_rect {
            Some(rect) => (
                rect.x.max(0) as u32,
                rect.y.max(0) as u32,
                (rect.x + rect.width).max(0).min(image.width as i32) as u32,
                (rect.y + rect.height).max(0).min(image.height as i32) as u32,
            ),
            None => (0, 0, image.width, image.height),
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let at = ((y * image.width + x) * 4) as usize;
                if image.pixels.get(at..at + 4) == Some(&color[..]) {
                    return true;
                }
            }
        }
    }
    false
}

fn paint_mouse(kind: bevel::MouseKind, point: bevel::Point) -> bevel::MouseEvent {
    bevel::MouseEvent {
        kind,
        position: point,
        buttons: bevel::MouseButtons::default(),
        modifiers: bevel::Modifiers::NONE,
        clicks: 1,
    }
}

#[test]
fn r12_frame_labels_and_previews_draw_the_selected_frame_on_both_pages() {
    let Some((mut h, _temp, _hooks, colors)) = synth_project_with_frames("r12-frame-proof") else {
        return;
    };
    let entries: [(&str, u32); 15] = [
        ("gfx009", 1),
        ("gfx011", 1),
        ("gfx013", 1),
        ("gfx015", 1),
        ("gfx017", 1),
        ("gfx017", 42),
        ("gfx019", 2),
        ("gfx019", 10),
        ("gfx021", 7),
        ("gfx021", 22),
        ("gfx008", 0),
        ("gfx008", 8),
        ("gfx024", 1),
        ("gfx025", 1),
        ("gfx023", 1),
    ];
    for (file, entry_id) in entries {
        let sheet_key = DocKey::GfxSheet {
            file: file.to_owned(),
            id: entry_id,
        };
        h.send(Msg::Document(DocumentMsg::Open(sheet_key.clone())));
        h.paint();
        h.paint();
        // Turn animation off first.
        h.send(Msg::Gfx(GfxMsg::SheetAction {
            doc: sheet_key.clone(),
            action: crate::msg::GfxSheetAction::ToggleAnimate,
        }));
        h.paint();
        let frames = sheet_doc(&h, &sheet_key).frames.clone();
        assert!(!frames.is_empty(), "{file} #{entry_id} has frames");
        let paint_key = DocKey::GfxPaint {
            file: file.to_owned(),
            id: entry_id,
        };
        h.send(Msg::Document(DocumentMsg::Open(paint_key.clone())));
        h.paint();
        h.paint();
        for (index, frame) in frames.iter().enumerate() {
            let info = eostudio_core::gfx_frames::frame_info(frame.role, entry_id);
            assert_eq!(
                frame.caption, info.caption,
                "{file} #{entry_id} frame {index}"
            );
            if !info.used {
                assert_eq!(frame.caption, "Not used by the game");
            }
            let expected = *colors
                .get(&(file.to_owned(), frame.resource, frame.slice))
                .unwrap_or_else(|| {
                    panic!(
                        "missing synthetic color for {file} {} {}",
                        frame.resource, frame.slice
                    )
                });
            // Graphics/sheet page, animation off.
            let (x, y, w, height) = sheet_doc(&h, &sheet_key).cell_rects[index];
            h.send(Msg::Gfx(GfxMsg::SheetClick {
                doc: sheet_key.clone(),
                point: bevel::Point::new(x + w / 2, y + height / 2),
                toggle: false,
                range: false,
            }));
            h.paint();
            {
                let idx = doc_index(&h, &sheet_key);
                let preview = h.app().documents[idx]
                    .sheet
                    .as_ref()
                    .expect("sheet doc")
                    .preview;
                let scene = h.ui()[preview].renderer().scene().clone();
                let source = h.app().bitmaps.as_ref().expect("source");
                assert!(
                    scene_contains_color(&scene, source, expected),
                    "{file} #{entry_id} frame {index} ({}) sheet preview shows resource {}",
                    frame.caption,
                    frame.resource
                );
            }
            // Paint page (including its game view), animation off.
            {
                let idx = doc_index(&h, &paint_key);
                let center = h.app().documents[idx]
                    .paint
                    .as_ref()
                    .expect("paint doc")
                    .frame_cell_center(index)
                    .expect("paint frame cell");
                h.send(Msg::Paint(crate::msg::PaintMsg::ClientAction {
                    doc: paint_key.clone(),
                    action: crate::msg::ClientViewAction::Play(false),
                }));
                h.send(Msg::Paint(crate::msg::PaintMsg::FrameMouse {
                    doc: paint_key.clone(),
                    event: paint_mouse(bevel::MouseKind::Down(bevel::MouseButton::Left), center),
                }));
                h.paint();
                let idx = doc_index(&h, &paint_key);
                let view = h.app().documents[idx]
                    .paint
                    .as_ref()
                    .expect("paint doc")
                    .client_view;
                let scene = h.ui()[view].renderer().scene().clone();
                let source = h.app().bitmaps.as_ref().expect("source");
                assert!(
                    scene_contains_color(&scene, source, expected),
                    "{file} #{entry_id} frame {index} ({}) paint game view shows resource {}",
                    frame.caption,
                    frame.resource
                );
            }
            // Animation on: the cycle must contain the selected frame (and its
            // facing) for both pages.
            if info.mode == eostudio_core::gfx_frames::FrameMode::Actor
                || matches!(
                    info.mode,
                    eostudio_core::gfx_frames::FrameMode::Effect { .. }
                )
            {
                h.send(Msg::Gfx(GfxMsg::SheetAction {
                    doc: sheet_key.clone(),
                    action: crate::msg::GfxSheetAction::ToggleAnimate,
                }));
                h.paint();
                let mut found_sheet = false;
                for pass in 0..5u64 {
                    h.send(Msg::Gfx(GfxMsg::SheetFrame {
                        doc: sheet_key.clone(),
                        since: Duration::from_millis(pass * 120),
                    }));
                    let idx = doc_index(&h, &sheet_key);
                    let preview = h.app().documents[idx]
                        .sheet
                        .as_ref()
                        .expect("sheet doc")
                        .preview;
                    let scene = h.ui()[preview].renderer().scene().clone();
                    let source = h.app().bitmaps.as_ref().expect("source");
                    if scene_contains_color(&scene, source, expected) {
                        found_sheet = true;
                        break;
                    }
                }
                assert!(
                    found_sheet,
                    "{file} #{entry_id} frame {index} ({}) appears in the sheet animation cycle",
                    frame.caption
                );
                // Turn sheet animation back off for the next frame.
                h.send(Msg::Gfx(GfxMsg::SheetAction {
                    doc: sheet_key.clone(),
                    action: crate::msg::GfxSheetAction::ToggleAnimate,
                }));
                h.paint();

                h.send(Msg::Paint(crate::msg::PaintMsg::ClientAction {
                    doc: paint_key.clone(),
                    action: crate::msg::ClientViewAction::Play(true),
                }));
                let mut found_paint = false;
                for pass in 0..5u64 {
                    h.send(Msg::Paint(crate::msg::PaintMsg::ClientEvent {
                        doc: paint_key.clone(),
                        event: crate::client_view::ClientViewEvent::Frame {
                            since: Duration::from_millis(pass * 120),
                        },
                    }));
                    let idx = doc_index(&h, &paint_key);
                    let view = h.app().documents[idx]
                        .paint
                        .as_ref()
                        .expect("paint doc")
                        .client_view;
                    let scene = h.ui()[view].renderer().scene().clone();
                    let source = h.app().bitmaps.as_ref().expect("source");
                    if scene_contains_color(&scene, source, expected) {
                        found_paint = true;
                        break;
                    }
                }
                assert!(
                    found_paint,
                    "{file} #{entry_id} frame {index} ({}) appears in the paint animation cycle",
                    frame.caption
                );
            }
        }
    }
}

fn blend_pixel(dst: &mut [u8], x: u32, y: u32, width: u32, color: [u8; 4]) {
    let at = ((y * width + x) * 4) as usize;
    if at + 4 > dst.len() {
        return;
    }
    let a = u16::from(color[3]);
    let inv = 255 - a;
    for channel in 0..3 {
        let value = color[channel];
        dst[at + channel] =
            ((u16::from(value) * a + u16::from(dst[at + channel]) * inv) / 255) as u8;
    }
    dst[at + 3] = 255;
}

#[allow(clippy::too_many_arguments)]
fn blit_rgba(
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    src: &[u8],
    src_w: u32,
    src_h: u32,
    x: i32,
    y: i32,
    scale: u32,
) {
    let scale = scale.max(1);
    for sy in 0..src_h {
        for sx in 0..src_w {
            let at = ((sy * src_w + sx) * 4) as usize;
            if at + 4 > src.len() || src[at + 3] == 0 {
                continue;
            }
            let color = [src[at], src[at + 1], src[at + 2], src[at + 3]];
            for dy in 0..scale {
                for dx in 0..scale {
                    let px = x + (sx * scale + dx) as i32;
                    let py = y + (sy * scale + dy) as i32;
                    if px >= 0 && py >= 0 && (px as u32) < dst_w && (py as u32) < dst_h {
                        blend_pixel(dst, px as u32, py as u32, dst_w, color);
                    }
                }
            }
        }
    }
}

fn draw_caption(
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    font: &bevel::Font,
    text: &str,
    x: i32,
    y: i32,
) {
    let line = font.render_line(text, 8, false, bevel::Color::new(240, 240, 240, 255));
    let rgba = line.rgba();
    for sy in 0..line.height() {
        for sx in 0..line.width() {
            let at = ((sy * line.width() + sx) * 4) as usize;
            if at + 4 > rgba.len() || rgba[at + 3] == 0 {
                continue;
            }
            let px = x + sx as i32;
            let py = y + sy as i32;
            if px >= 0 && py >= 0 && (px as u32) < dst_w && (py as u32) < dst_h {
                blend_pixel(
                    dst,
                    px as u32,
                    py as u32,
                    dst_w,
                    [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]],
                );
            }
        }
    }
}

#[test]
fn r12_frames_contact_sheets_real_data() {
    let Some((h, _temp, _hooks, project)) = g1_import_project("r12-frames-sheets") else {
        eprintln!("skipping r12_frames_contact_sheets_real_data: test data is missing");
        return;
    };
    let Some(source) = h.app().bitmaps.clone() else {
        return;
    };
    let root = h
        .app()
        .open
        .as_ref()
        .expect("project open")
        .path
        .to_string_lossy()
        .into_owned();
    let ground = crate::iso_stage::ground_tile(&project, &source);
    let font = bevel::Font::from_bytes(crate::fonts::FALLBACK).expect("bundled font");
    let pick =
        |file: &str, pred: &dyn Fn(u32) -> bool| -> Option<(u32, Vec<gfx_sheet::SheetFrame>)> {
            let ids = project.gfx_ids(file);
            let gfx = u16::try_from(gfx_lib::library_number(file)?).ok()?;
            gfx_lib::group_entries(file, &ids)
                .into_iter()
                .find_map(|entry| {
                    if !pred(entry.id) {
                        return None;
                    }
                    let frames = gfx_sheet::sheet_frames(file, entry.id, &ids, &|resource| {
                        source.size(BitmapRef::new(gfx, resource))
                    });
                    (!frames.is_empty()).then_some((entry.id, frames))
                })
        };
    let sheets: Vec<(&str, &str, u32, Vec<gfx_sheet::SheetFrame>)> = {
        let mut out: Vec<(&'static str, &'static str, u32, Vec<gfx_sheet::SheetFrame>)> =
            Vec::new();
        let mut add = |name: &'static str,
                       file: &'static str,
                       found: Option<(u32, Vec<gfx_sheet::SheetFrame>)>| {
            if let Some((id, frames)) = found {
                out.push((name, file, id, frames));
            } else {
                eprintln!("skipping contact sheet {name}: no real entry found");
            }
        };
        add("hair", "gfx009", pick("gfx009", &|_| true));
        add("hat", "gfx015", pick("gfx015", &|_| true));
        add("armor", "gfx013", pick("gfx013", &|_| true));
        add("boots", "gfx011", pick("gfx011", &|_| true));
        add(
            "weapon-melee",
            "gfx017",
            pick("gfx017", &|id| {
                !eostudio_core::gfx_frames::is_ranged_weapon_graphic(id)
            }),
        );
        add(
            "weapon-ranged",
            "gfx017",
            pick("gfx017", &|id| {
                eostudio_core::gfx_frames::is_ranged_weapon_graphic(id)
            }),
        );
        add(
            "shield-hand",
            "gfx019",
            pick("gfx019", &|id| {
                !eostudio_core::gfx_frames::is_back_shield_graphic(id)
            }),
        );
        add(
            "shield-back",
            "gfx019",
            pick("gfx019", &|id| {
                eostudio_core::gfx_frames::is_back_shield_graphic(id)
            }),
        );
        add("body", "gfx008", pick("gfx008", &|id| id == 0));
        add(
            "npc",
            "gfx021",
            pick("gfx021", &|id| id == 7).or(pick("gfx021", &|_| true)),
        );
        add(
            "effect",
            "gfx024",
            pick("gfx024", &|id| id == 1).or(pick("gfx024", &|_| true)),
        );
        add("spell-icon", "gfx025", pick("gfx025", &|_| true));
        add(
            "map-item",
            "gfx023",
            pick("gfx023", &|id| id == 1).or(pick("gfx023", &|_| true)),
        );
        out
    };
    const FRAME_COL: i32 = 120;
    const PREVIEW_W: i32 = 160;
    const PREVIEW_H: i32 = 140;
    const CAPTION_H: i32 = 20;
    let width = (FRAME_COL + PREVIEW_W + 12) as u32;
    let row_h = PREVIEW_H + CAPTION_H + 4;
    for (name, file, entry_id, frames) in sheets {
        let height = (row_h * frames.len() as i32 + 4).max(32) as u32;
        let mut sheet_pixels = vec![0u8; (width * height * 4) as usize];
        for pixel in sheet_pixels.as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&[45, 47, 54, 255]);
        }
        for (row, frame) in frames.iter().enumerate() {
            let y0 = 2 + row as i32 * row_h;
            // Vertical divider between the frame and its in-game preview.
            for y in y0..(y0 + PREVIEW_H) {
                blend_pixel(
                    &mut sheet_pixels,
                    FRAME_COL as u32 - 3,
                    y as u32,
                    width,
                    [80, 84, 94, 255],
                );
            }
            let info = eostudio_core::gfx_frames::frame_info(frame.role, entry_id);
            let image = project
                .gfx_load_image(&NativeFs, &root, file, frame.resource)
                .ok()
                .and_then(|raw| {
                    let rgba = eostudio_render::Rgba8 {
                        width: raw.width,
                        height: raw.height,
                        pixels: raw.pixels,
                    };
                    let x = frame.rect.x as i32;
                    let y = frame.rect.y as i32;
                    let mut crop = eostudio_render::Rgba8 {
                        width: frame.rect.width,
                        height: frame.rect.height,
                        pixels: Vec::new(),
                    };
                    for row in 0..frame.rect.height {
                        let start = (((y as u32 + row) * rgba.width + x as u32) * 4) as usize;
                        let end = start + (frame.rect.width * 4) as usize;
                        crop.pixels.extend_from_slice(rgba.pixels.get(start..end)?);
                    }
                    let pixel_key = if matches!(file, "gfx015" | "gfx016")
                        && crop.width > 1
                        && crop.height > 32
                    {
                        crop.pixel(1, 32).map(|p| [p[0], p[1], p[2]])
                    } else {
                        None
                    };
                    crate::gfx_preview::apply_key_and_backdrop(
                        &mut crop,
                        true,
                        pixel_key,
                        eostudio_core::gfx_lib::GraphicBackdrop::SeeThrough,
                    );
                    Some(crop)
                });
            if let Some(image) = image {
                let max_w = (FRAME_COL - 8).max(1) as u32;
                let max_h = (PREVIEW_H - 8).max(1) as u32;
                let scale = (max_w / image.width.max(1))
                    .min(max_h / image.height.max(1))
                    .clamp(1, 6);
                let dw = image.width * scale;
                let dh = image.height * scale;
                blit_rgba(
                    &mut sheet_pixels,
                    width,
                    height,
                    &image.pixels,
                    image.width,
                    image.height,
                    4 + ((FRAME_COL - 8) - dw as i32) / 2,
                    y0 + 4 + ((PREVIEW_H - 8) - dh as i32) / 2,
                    scale,
                );
            }
            if let Some(scene) = crate::gfx_preview::frame_preview_scene(
                &source,
                file,
                entry_id,
                Some(frame),
                &info,
                false,
                0,
                0,
                ground,
            ) {
                let rendered = eostudio_render::rasterise(
                    &scene,
                    &source,
                    220,
                    200,
                    eostudio_render::Camera::identity(),
                );
                let mut scaled = vec![0u8; (PREVIEW_W * PREVIEW_H * 4) as usize];
                for y in 0..PREVIEW_H {
                    for x in 0..PREVIEW_W {
                        let sx = x * 220 / PREVIEW_W;
                        let sy = y * 200 / PREVIEW_H;
                        let from = ((sy * 220 + sx) * 4) as usize;
                        let to = ((y * PREVIEW_W + x) * 4) as usize;
                        scaled[to..to + 4].copy_from_slice(&rendered.pixels[from..from + 4]);
                    }
                }
                blit_rgba(
                    &mut sheet_pixels,
                    width,
                    height,
                    &scaled,
                    PREVIEW_W as u32,
                    PREVIEW_H as u32,
                    FRAME_COL + 3,
                    y0,
                    1,
                );
            }
            draw_caption(
                &mut sheet_pixels,
                width,
                height,
                &font,
                &format!("{} (resource {})", frame.caption, frame.resource),
                4,
                y0 + PREVIEW_H + 3,
            );
        }
        let image = Rgba8Image::new(width, height, sheet_pixels).expect("contact sheet image");
        let png = encode_png(&image).expect("encode contact sheet");
        let path = review_dir().join(format!("r12-bugs-frames-{name}.png"));
        fs::write(&path, png).expect("write contact sheet");
        eprintln!("contact sheet: {}", path.display());
    }
}
