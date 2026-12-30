use super::harness::*;

use bevel::{DroppedFile, ModalResult};
use eostudio_core::edit::GfxSnapshot;
use eostudio_core::gfx_sheet;
use eostudio_egf::bitmap::{BitmapFormat, Rgba8Image, encode_dib};
use eostudio_egf::png::encode_png;

use crate::dialogs::{self, GfxDialog};
use crate::gfx_doc;
use crate::msg::{GfxResourceAction, PaintAction, PaintMsg};

fn open_gfx_and_select(h: &mut Harness<App>, file: &str, entry_id: u32) -> DocKey {
    let doc = DocKey::Gfx(file.to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let index = doc_index(h, &doc);
    let entry_index = {
        let gfx = h.app().documents[index].gfx.as_ref().expect("gfx doc");
        gfx.entries
            .iter()
            .position(|entry| entry.id == entry_id)
            .expect("graphics entry")
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: doc.clone(),
        row: entry_index,
    }));
    let _ = h.render();
    doc
}

fn active_graphics_doc(h: &mut Harness<App>) -> Option<DocKey> {
    let dock = h.app().dock;
    let active = h.ui()[dock].active_document_id().map(str::to_owned)?;
    h.app()
        .documents
        .iter()
        .find(|document| document.key.panel_id() == active)
        .map(|document| document.key.clone())
}

fn focus_tree_and_undo(h: &mut Harness<App>) {
    let active = active_graphics_doc(h);
    let target = h
        .app()
        .documents
        .iter()
        .find(|document| {
            matches!(document.key, DocKey::Gfx(_) | DocKey::GfxSheet { .. })
                && Some(&document.key) == active.as_ref()
                && document.undo.can_undo()
        })
        .or_else(|| {
            h.app().documents.iter().find(|document| {
                matches!(document.key, DocKey::Gfx(_) | DocKey::GfxSheet { .. })
                    && document.undo.can_undo()
            })
        })
        .map(|document| document.key.clone());
    if let Some(doc) = target {
        h.send(Msg::Document(DocumentMsg::Activate(doc)));
        let _ = h.render();
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
}

fn focus_tree_and_redo(h: &mut Harness<App>) {
    let active = active_graphics_doc(h);
    let target = h
        .app()
        .documents
        .iter()
        .find(|document| {
            matches!(document.key, DocKey::Gfx(_) | DocKey::GfxSheet { .. })
                && Some(&document.key) == active.as_ref()
                && document.undo.can_redo()
        })
        .or_else(|| {
            h.app().documents.iter().find(|document| {
                matches!(document.key, DocKey::Gfx(_) | DocKey::GfxSheet { .. })
                    && document.undo.can_redo()
            })
        })
        .map(|document| document.key.clone());
    if let Some(doc) = target {
        h.send(Msg::Document(DocumentMsg::Activate(doc)));
        let _ = h.render();
    }
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
}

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

fn sheet_strip_png(template: &gfx_sheet::SheetTemplate, color: [u8; 4]) -> Vec<u8> {
    let (fw, fh) = template.frame_size.expect("uniform template frames");
    let count = template.frames.len() as u32;
    make_png(fw * count, fh, |_, _| color)
}

fn bmp_file(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let image = Rgba8Image::new(width, height, color.repeat((width * height) as usize))
        .expect("test BMP image");
    let format = BitmapFormat::default_new();
    let dib = encode_dib(&image, &format).expect("encode test DIB");
    let total = 14 + dib.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&((14 + dib.len()) as u32).to_le_bytes());
    out.extend_from_slice(&dib);
    out
}

fn files_dropped_single(h: &mut Harness<App>, point: Point, path: &std::path::Path) -> bool {
    h.files_dropped(point, vec![DroppedFile::from_path(path.to_path_buf())])
}

fn project_bytes(h: &Harness<App>, file: &str, id: u32) -> Vec<u8> {
    let open = h.app().open.as_ref().expect("open project");
    let root = open.path.to_string_lossy().into_owned();
    open.project
        .gfx_png_bytes(&NativeFs, &root, file, id)
        .expect("bitmap bytes")
}

fn project_snapshot(h: &Harness<App>, file: &str, id: u32) -> GfxSnapshot {
    let open = h.app().open.as_ref().expect("open project");
    let format = open
        .project
        .gfx_format(file, id)
        .cloned()
        .expect("bitmap format");
    GfxSnapshot {
        png: project_bytes(h, file, id),
        format,
    }
}

#[test]
fn m6_b_add_entry_free_and_chosen_ids_multi_frame_and_undo() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("m6-b-add") else {
        eprintln!(
            "skipping m6_b_add_entry_free_and_chosen_ids_multi_frame_and_undo: test data is missing"
        );
        return;
    };
    let next_free = dialogs::gfx_next_free_entry(&project, "gfx024");
    let mut chosen = next_free + 7;
    while dialogs::gfx_entry_id_taken(&project, "gfx024", chosen) {
        chosen += 1;
    }
    let existing = {
        let ids = project.gfx_ids("gfx024");
        gfx_lib::group_entries("gfx024", &ids)[0].id
    };

    // Sheet libraries take one strip/grid image (or a blank template)
    // instead of one file per frame slot.
    open_gfx_and_select(&mut h, "gfx024", existing);
    let doc = DocKey::Gfx("gfx024".to_owned());
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    let (default_id, template_frames, template_resources, ok, source) = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog opens");
        };
        assert!(dialog.sheet_mode);
        assert!(dialog.slots.is_empty(), "sheet add has no slot rows");
        let template = dialog.template.as_ref().expect("sheet template");
        assert!(!template.frames.is_empty());
        assert!(template.frame_size.is_some());
        (
            dialog.entry_id,
            template.frames.len(),
            template.resources.len(),
            dialog.ok,
            dialog.source,
        )
    };
    assert_eq!(default_id, next_free, "Add defaults to the next free id");
    assert_eq!(source, GfxAddSource::Blank, "Add Entry starts on Blank");
    assert!(template_resources >= 1);
    assert!(
        h.ui()[ok].is_enabled(),
        "a blank entry is available from the template"
    );

    // A taken id warns and disables Add.
    h.send(Msg::Gfx(GfxMsg::AddIdChanged(existing.to_string())));
    let _ = h.render();
    {
        let (valid, warning_label, ok) = match h.app().gfx_dialog.as_ref() {
            Some(GfxDialog::Add(dialog)) => (dialog.id_valid, dialog.id_warning, dialog.ok),
            _ => panic!("Add dialog"),
        };
        assert!(!valid);
        let warning = h.ui()[warning_label].caption().to_owned();
        assert!(warning.contains("already in use"), "warning: {warning}");
        assert!(!h.ui()[ok].is_enabled());
    }

    // A chosen free id is accepted and updates the template's resource ids.
    h.send(Msg::Gfx(GfxMsg::AddIdChanged(chosen.to_string())));
    let _ = h.render();
    let (template, ok, id_warning) = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        assert!(dialog.id_valid);
        let ok = dialog.ok;
        let id_warning = dialog.id_warning;
        let template = dialog.template.clone().expect("template");
        (template, ok, id_warning)
    };
    assert!(h.ui()[ok].is_enabled(), "blank entry is available");
    h.send(Msg::Gfx(GfxMsg::AddSource(GfxAddSource::Files)));
    let _ = h.render();
    assert!(!h.ui()[ok].is_enabled(), "no image chosen yet");
    assert_eq!(
        h.ui()[id_warning].caption(),
        format!("Entry #{chosen} is available ({template_frames} frames).")
    );
    assert_eq!(
        template
            .resources
            .iter()
            .map(|(resource, _, _)| *resource)
            .collect::<Vec<_>>(),
        gfx_lib::entry_resources("gfx024", chosen),
        "chosen id maps to that sheet's frame resources"
    );
    assert_eq!(template.frames.len(), template_frames);

    let add_dir = temp.path.join("add-pngs");
    fs::create_dir_all(&add_dir).expect("create add png dir");
    let sheet_png = add_dir.join("effect-strip.png");
    fs::write(&sheet_png, sheet_strip_png(&template, [200, 20, 20, 255]))
        .expect("write sheet strip PNG");
    h.send(Msg::Gfx(GfxMsg::AddBrowseSlot(0)));
    let _ = h.render();
    assert!(
        h.app().gfx_file_dialog.is_some(),
        "Browse opens bevel's file dialog for the sheet image"
    );
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: sheet_png.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    assert!(h.app().gfx_file_dialog.is_none());
    let after_ok = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        assert!(dialog.sheet_prepared.is_some());
        dialog.ok
    };
    assert!(
        h.ui()[after_ok].is_enabled(),
        "a complete strip image enables Add"
    );
    save_app_screenshot(&mut h, "m6-b-add-entry.png");

    let common = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gfx_common_format("gfx024");
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(h.app().gfx_dialog.is_none());
    let (undo_label, dirty) = {
        let index = doc_index(&h, &doc);
        let document = &h.app().documents[index];
        (
            document.undo.undo_command().map(|command| command.label()),
            document.dirty,
        )
    };
    assert!(
        undo_label
            .as_deref()
            .is_some_and(|label| label.contains("gfx024")),
        "Add is one document undo step"
    );
    assert!(dirty, "graphics tab shows unsaved changes");
    let mut after = Vec::new();
    for (resource, width, height) in &template.resources {
        assert_eq!(
            h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .gfx_format("gfx024", *resource),
            Some(&common),
            "depth follows the library common format"
        );
        let image = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gfx_load_image(
                &NativeFs,
                h.app()
                    .open
                    .as_ref()
                    .unwrap()
                    .path
                    .to_string_lossy()
                    .as_ref(),
                "gfx024",
                *resource,
            )
            .expect("added image");
        assert_eq!((image.width, image.height), (*width, *height));
        assert!(
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == [200, 20, 20, 255]),
            "sliced frame pixels fill the new bitmap"
        );
        after.push(project_snapshot(&h, "gfx024", *resource));
    }
    let first_resource = template.resources[0].0;
    let (first_w, first_h) = (template.resources[0].1, template.resources[0].2);
    assert!(
        h.app()
            .bitmaps
            .as_ref()
            .unwrap()
            .size(BitmapRef::new(24, first_resource))
            == Some((first_w, first_h)),
        "render bitmap source sees the unsaved addition"
    );

    focus_tree_and_undo(&mut h);
    for (resource, _, _) in &template.resources {
        assert!(
            h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .gfx_format("gfx024", *resource)
                .is_none(),
            "undo removes the added bitmaps"
        );
    }
    assert!(
        !h.app().documents[doc_index(&h, &doc)].dirty,
        "undo back to the save point clears the dirty marker"
    );
    focus_tree_and_redo(&mut h);
    for ((resource, _, _), expected) in template.resources.iter().zip(after.iter()) {
        assert_eq!(
            &project_snapshot(&h, "gfx024", *resource),
            expected,
            "redo restores exact PNG bytes and format"
        );
    }
    focus_tree_and_undo(&mut h);

    // Free-id Add on a single-resource library (Spell Icons, offset 100).
    let next_icon = dialogs::gfx_next_free_entry(&h.app().open.as_ref().unwrap().project, "gfx025");
    let existing_icon = {
        let project = &h.app().open.as_ref().unwrap().project;
        let ids = project.gfx_ids("gfx025");
        gfx_lib::group_entries("gfx025", &ids)[0].id
    };
    open_gfx_and_select(&mut h, "gfx025", existing_icon);
    let icon_doc = DocKey::Gfx("gfx025".to_owned());
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: icon_doc,
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        assert_eq!(dialog.entry_id, next_icon);
        assert_eq!(dialog.slots.len(), 1);
        assert_eq!(dialog.slots[0].resource, next_icon + 100);
    }
    let free_png = temp.path.join("free-icon.png");
    fs::write(&free_png, make_png(34, 32, |_, _| [90, 40, 200, 255])).expect("write free icon PNG");
    h.send(Msg::Gfx(GfxMsg::AddSource(GfxAddSource::Files)));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::AddBrowseSlot(0)));
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: free_png.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    let new_resource = next_icon + 100;
    let new_snapshot = project_snapshot(&h, "gfx025", new_resource);
    focus_tree_and_undo(&mut h);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gfx_format("gfx025", new_resource)
            .is_none()
    );
    focus_tree_and_redo(&mut h);
    assert_eq!(project_snapshot(&h, "gfx025", new_resource), new_snapshot);
}

#[test]
fn m6_b_replace_warnings_alpha_key_depth_and_undo() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("m6-b-replace") else {
        eprintln!("skipping m6_b_replace_warnings_alpha_key_depth_and_undo: test data is missing");
        return;
    };
    let entry_id = project.gfx_ids("gfx003")[0];
    let resource = entry_id;
    open_gfx_and_select(&mut h, "gfx003", entry_id);
    let doc = DocKey::Gfx("gfx003".to_owned());
    let original = project_snapshot(&h, "gfx003", resource);
    let original_size = {
        let open = h.app().open.as_ref().unwrap();
        let root = open.path.to_string_lossy().into_owned();
        let image = open
            .project
            .gfx_load_image(&NativeFs, &root, "gfx003", resource)
            .expect("original image");
        (image.width, image.height)
    };
    let common = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gfx_common_format("gfx003");

    // New PNG differs in size, has transparent/semi-transparent pixels and an
    // opaque pure-black pixel used as paint.
    let (new_w, new_h) = (original_size.0 + 2, original_size.1 + 2);
    let replace_path = temp.path.join("replace.png");
    fs::write(
        &replace_path,
        make_png(new_w, new_h, |x, y| match (x, y) {
            (0, 0) => [0, 0, 0, 255],
            (1, 0) => [255, 0, 0, 128],
            (2, 0) => [0, 0, 0, 0],
            _ => [30, 60, 90, 255],
        }),
    )
    .expect("write replacement PNG");

    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Replace,
    }));
    let _ = h.render();
    assert!(
        h.app().gfx_file_dialog.is_some(),
        "Replace opens a file dialog"
    );
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: replace_path.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    assert!(h.app().gfx_file_dialog.is_none());
    {
        let (format, warnings, info, ok) = match h.app().gfx_dialog.as_ref() {
            Some(GfxDialog::Replace(dialog)) => (
                dialog.prepared.format.clone(),
                dialog.warnings.clone(),
                dialog.info,
                dialog.ok,
            ),
            _ => panic!("Replace confirmation dialog opens after choosing a file"),
        };
        assert_eq!(format, common);
        assert!(warnings.iter().any(|w| w.contains("Size differs")));
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("Alpha/semi-transparent"))
        );
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("Key color used as real color"))
        );
        let info = h.ui()[info].caption().to_owned();
        assert!(
            info.contains(&format!("Depth: {}-bit", common.bit_depth)),
            "depth info: {info}"
        );
        assert!(h.ui()[ok].is_enabled());
    }
    save_app_screenshot(&mut h, "m6-b-replace-warnings.png");

    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(h.app().gfx_dialog.is_none());
    let replaced = project_snapshot(&h, "gfx003", resource);
    assert_ne!(replaced.png, original.png);
    assert_eq!(replaced.format, common);
    let open = h.app().open.as_ref().unwrap();
    let root = open.path.to_string_lossy().into_owned();
    let image = open
        .project
        .gfx_load_image(&NativeFs, &root, "gfx003", resource)
        .expect("replaced image");
    assert_eq!((image.width, image.height), (new_w, new_h));
    assert_eq!(&image.pixels[..4], &[0, 0, 0, 255]);
    assert_eq!(
        &image.pixels[4..8],
        &[0, 0, 0, 255],
        "semi-transparent pixel converted to the black color key"
    );
    assert_eq!(
        h.app()
            .bitmaps
            .as_ref()
            .unwrap()
            .size(BitmapRef::new(3, resource)),
        Some((new_w, new_h)),
        "preview bitmap source refreshes before saving"
    );

    focus_tree_and_undo(&mut h);
    assert_eq!(
        project_snapshot(&h, "gfx003", resource),
        original,
        "undo restores the exact original bytes and format"
    );
    focus_tree_and_redo(&mut h);
    assert_eq!(project_snapshot(&h, "gfx003", resource), replaced);

    // BMP input also decodes and replaces, participating in undo/redo.
    let bmp_path = temp.path.join("replace.bmp");
    fs::write(&bmp_path, bmp_file(2, 2, [0, 0, 255, 255])).expect("write BMP");
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc,
        action: GfxResourceAction::Replace,
    }));
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: bmp_path.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    assert!(matches!(
        h.app().gfx_dialog.as_ref(),
        Some(GfxDialog::Replace(_))
    ));
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    let from_bmp = project_snapshot(&h, "gfx003", resource);
    let open = h.app().open.as_ref().unwrap();
    let root = open.path.to_string_lossy().into_owned();
    let bmp_image = open
        .project
        .gfx_load_image(&NativeFs, &root, "gfx003", resource)
        .expect("BMP replaced image");
    assert_eq!((bmp_image.width, bmp_image.height), (2, 2));
    assert_eq!(&bmp_image.pixels[..4], &[0, 0, 255, 255]);
    focus_tree_and_undo(&mut h);
    assert_eq!(project_snapshot(&h, "gfx003", resource), replaced);
    focus_tree_and_undo(&mut h);
    assert_eq!(project_snapshot(&h, "gfx003", resource), original);
    focus_tree_and_redo(&mut h);
    assert_eq!(project_snapshot(&h, "gfx003", resource), replaced);
    focus_tree_and_redo(&mut h);
    assert_eq!(project_snapshot(&h, "gfx003", resource), from_bmp);
}

#[test]
fn m6_b_remove_dialog_lists_references_and_undoes() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("m6-b-remove") else {
        eprintln!("skipping m6_b_remove_dialog_lists_references_and_undoes: test data is missing");
        return;
    };
    let item_key = project
        .tables
        .get("items")
        .and_then(|items| {
            items
                .iter()
                .find_map(|(key, record)| match record.get("graphic_id") {
                    Some(Value::Int(value)) if *value > 0 => Some((key.clone(), *value as u32)),
                    _ => None,
                })
        })
        .expect("item with a graphic");
    let (item_key, entry_id) = item_key;
    open_gfx_and_select(&mut h, "gfx023", entry_id);
    let doc = DocKey::Gfx("gfx023".to_owned());
    let resources = gfx_lib::group_entries("gfx023", &project.gfx_ids("gfx023"))
        .into_iter()
        .find(|entry| entry.id == entry_id)
        .expect("item gfx entry")
        .resources;
    let before: Vec<(u32, GfxSnapshot)> = resources
        .iter()
        .map(|resource| (*resource, project_snapshot(&h, "gfx023", *resource)))
        .collect();

    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Remove,
    }));
    let _ = h.render();
    let (record_link, dialog_link_count, expected_labels) = {
        let Some(GfxDialog::Remove(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Remove dialog opens");
        };
        let index = dialog
            .usages
            .iter()
            .position(|usage| usage.table == "items" && usage.key == item_key)
            .expect("references include the item record");
        (
            dialog.links[index],
            dialog.links.len(),
            dialog
                .usages
                .iter()
                .map(|usage| usage.label())
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(
        dialog_link_count,
        expected_labels.len(),
        "dialog lists every reference"
    );
    let dialog_links = match h.app().gfx_dialog.as_ref() {
        Some(GfxDialog::Remove(dialog)) => dialog.links.clone(),
        _ => panic!("Remove dialog"),
    };
    for (row, label) in expected_labels.iter().enumerate() {
        assert_eq!(h.ui()[dialog_links[row]].caption(), label);
    }
    save_app_screenshot(&mut h, "m6-b-remove-references.png");

    // Clicking a reference opens it and closes the dialog.
    h.click_widget(record_link);
    let _ = h.render();
    assert!(h.app().gfx_dialog.is_none(), "link closes the dialog");
    assert!(
        h.app().documents.iter().any(|document| document.key
            == DocKey::Record {
                table: "items".to_owned(),
                key: item_key.clone(),
            }),
        "link opened the referencing item"
    );

    // Reopen from the still-open graphics document and actually remove.
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc,
        action: GfxResourceAction::Remove,
    }));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(h.app().gfx_dialog.is_none());
    {
        let open = h.app().open.as_ref().unwrap();
        for resource in &resources {
            assert!(
                open.project.gfx_format("gfx023", *resource).is_none(),
                "bitmap {resource} removed"
            );
        }
        assert!(
            open.project.tables["items"].contains_key(&item_key),
            "nothing cascades to referencing records"
        );
    }
    focus_tree_and_undo(&mut h);
    for (resource, snapshot) in &before {
        assert_eq!(
            &project_snapshot(&h, "gfx023", *resource),
            snapshot,
            "undo restores exact bytes of removed {resource}"
        );
    }
    focus_tree_and_redo(&mut h);
    for resource in &resources {
        assert!(
            h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .gfx_format("gfx023", *resource)
                .is_none()
        );
    }
    focus_tree_and_undo(&mut h);

    // Map tile references are listed too.
    let map_entry = {
        let open = h.app().open.as_ref().unwrap();
        let mut cache = MapUsageCache::new();
        let map = gfx_doc::usage_map(&open.project, "gfx003", &mut cache);
        map.iter()
            .find(|(_, usages)| usages.iter().any(|usage| usage.table == "maps"))
            .map(|(entry, _)| *entry)
            .expect("a map tile used by a map")
    };
    open_gfx_and_select(&mut h, "gfx003", map_entry);
    let map_doc = DocKey::Gfx("gfx003".to_owned());
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: map_doc,
        action: GfxResourceAction::Remove,
    }));
    let _ = h.render();
    {
        let Some(GfxDialog::Remove(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Remove dialog for map tile");
        };
        assert!(
            dialog.usages.iter().any(|usage| usage.table == "maps"),
            "map tile references appear in the dialog"
        );
    }
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
    let _ = h.render();
    assert!(h.app().gfx_dialog.is_none());
}

#[test]
fn m6_b_export_png_and_bmp_and_malformed_input_error() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("m6-b-export") else {
        eprintln!(
            "skipping m6_b_export_png_and_bmp_and_malformed_input_error: test data is missing"
        );
        return;
    };
    let entry_id = project.gfx_ids("gfx003")[0];
    let resource = entry_id;
    open_gfx_and_select(&mut h, "gfx003", entry_id);
    let doc = DocKey::Gfx("gfx003".to_owned());
    let open = h.app().open.as_ref().unwrap();
    let root = open.path.to_string_lossy().into_owned();
    let original_png = project_bytes(&h, "gfx003", resource);
    let original_image = open
        .project
        .gfx_load_image(&NativeFs, &root, "gfx003", resource)
        .expect("original image");

    let png_path = temp.path.join("exported.png");
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Export,
    }));
    assert!(
        h.app().gfx_file_dialog.is_some(),
        "Export opens a save dialog"
    );
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Save {
            path: png_path.to_string_lossy().into_owned(),
            filter: 0,
        },
    )));
    let _ = h.render();
    assert_eq!(
        fs::read(&png_path).expect("read exported PNG"),
        original_png
    );

    let bmp_path = temp.path.join("exported.bmp");
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Export,
    }));
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Save {
            path: bmp_path.to_string_lossy().into_owned(),
            filter: 1,
        },
    )));
    let _ = h.render();
    let bmp = fs::read(&bmp_path).expect("read exported BMP");
    assert!(bmp.starts_with(b"BM"));
    assert_eq!(
        u32::from_le_bytes([bmp[2], bmp[3], bmp[4], bmp[5]]) as usize,
        bmp.len()
    );
    let bmp_image = dialogs::decode_gfx_image_bytes(&bmp).expect("exported BMP decodes");
    assert_eq!(bmp_image.width, original_image.width);
    assert_eq!(bmp_image.height, original_image.height);
    assert_eq!(bmp_image.pixels, original_image.pixels);

    // Malformed image shows an error dialog, never a panic.
    let bad = temp.path.join("bad.png");
    fs::write(&bad, b"this is not an image").expect("write malformed file");
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Replace,
    }));
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: bad.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    {
        let (message, label) = match h.app().gfx_dialog.as_ref() {
            Some(GfxDialog::Error(dialog)) => (dialog.message.clone(), dialog.label),
            _ => panic!("malformed image opens an error dialog"),
        };
        assert!(
            message.contains("neither a PNG nor a BMP") || message.contains("Could not decode"),
            "error message: {message}"
        );
        let caption = h.ui()[label].caption().to_owned();
        assert!(caption.contains("image") || caption.contains("PNG") || caption.contains("BMP"));
    }
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(h.app().gfx_dialog.is_none());

    // Oversized user files are refused by the untrusted-input size limit.
    let big = temp.path.join("huge.png");
    let file = fs::File::create(&big).expect("create sparse file");
    file.set_len(dialogs::MAX_GFX_FILE_BYTES + 1)
        .expect("size sparse file");
    drop(file);
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc,
        action: GfxResourceAction::Replace,
    }));
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: big.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    {
        let Some(GfxDialog::Error(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("oversized image opens an error dialog");
        };
        assert!(
            dialog.message.contains("too large"),
            "error message: {}",
            dialog.message
        );
    }
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(h.app().gfx_dialog.is_none());
}

#[test]
fn m6_b_npc_fallback_icon_refreshes_after_edit() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("m6-b-fallback") else {
        eprintln!("skipping m6_b_npc_fallback_icon_refreshes_after_edit: test data is missing");
        return;
    };
    let Some((npc_key, record)) = project.tables.get("npcs").and_then(|npcs| {
        npcs.iter()
            .find(|(_, record)| record.get("graphic_id") == Some(&Value::Int(171)))
            .map(|(key, record)| (key.clone(), record.clone()))
    }) else {
        eprintln!("skipping m6_b_npc_fallback_icon_refreshes_after_edit: NPC graphic 171 missing");
        return;
    };
    let key =
        eostudio::thumbs::record_icon(&project, "npcs", &record).expect("NPC record icon key");
    let base = 40 * 171 + 61;
    let fallback = base + 12;
    assert_eq!(key.resource_id, base, "icon key uses the standing frame");

    // Prime the service: blank stand/walk frames fall back to the visible attack frame.
    h.app().ref_ui.service().unwrap().request(key.clone());
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().ref_ui.service().unwrap().get(&key).is_none() {
        assert!(Instant::now() < deadline, "initial fallback icon times out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let before = h.app().ref_ui.service().unwrap().get(&key).unwrap();

    // Replace the fallback attack frame with a solid green bitmap through the UI.
    open_gfx_and_select(&mut h, "gfx021", 171);
    let doc = DocKey::Gfx("gfx021".to_owned());
    let green_path = temp.path.join("green.png");
    fs::write(&green_path, make_png(8, 8, |_, _| [0, 255, 0, 255])).expect("write green PNG");
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc,
        action: GfxResourceAction::Replace,
    }));
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: green_path.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    let frame_index = match h.app().gfx_dialog.as_ref() {
        Some(GfxDialog::Replace(dialog)) => dialog
            .resources
            .iter()
            .position(|resource| *resource == fallback)
            .expect("fallback frame listed"),
        _ => panic!("Replace dialog"),
    };
    h.send(Msg::Gfx(GfxMsg::ReplaceFrame(frame_index)));
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();

    // The cached thumbnail was invalidated via the fallback frame and
    // re-resolves to the new green frame. The graphics document keeps its
    // selection in place, so its Used-by link may already have requested the
    // refreshed icon; wait for it either way.
    let service = h.app().ref_ui.service().unwrap();
    if service.get(&key).is_none() {
        service.request(key.clone());
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().ref_ui.service().unwrap().get(&key).is_none() {
        assert!(
            Instant::now() < deadline,
            "refreshed fallback icon times out"
        );
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let after = h.app().ref_ui.service().unwrap().get(&key).unwrap();
    assert_ne!(after.rgba(), before.rgba());
    let has_green = after
        .rgba()
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[1] > 150 && pixel[0] < 80 && pixel[2] < 80 && pixel[3] > 0);
    assert!(has_green, "refreshed icon shows the edited frame");
    let _ = npc_key;

    // Undo restores the original bytes and refreshes the thumbnail again.
    focus_tree_and_undo(&mut h);
    h.app().ref_ui.service().unwrap().request(key.clone());
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().ref_ui.service().unwrap().get(&key).is_none() {
        assert!(Instant::now() < deadline, "undo fallback icon times out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let restored = h.app().ref_ui.service().unwrap().get(&key).unwrap();
    assert_eq!(restored.rgba(), before.rgba());
}

fn assert_labels_render_no_literal_ampersand(h: &Harness<App>, context: &str) {
    let labels = h.widgets::<Label>();
    for label in labels {
        if let Some(accessible) = h.accessible(label) {
            assert!(
                !accessible.name.contains('&'),
                "{context}: label renders a literal &: {:?}",
                accessible.name
            );
        }
    }
}

#[test]
fn m6_b2_labels_render_without_literal_ampersands() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("m6-b2-labels") else {
        eprintln!("skipping m6_b2_labels_render_without_literal_ampersands: test data is missing");
        return;
    };
    let _ = h.render();
    assert_labels_render_no_literal_ampersand(&h, "main shell");

    // Add Entry dialog.
    let entry_id = project.gfx_ids("gfx024")[0];
    open_gfx_and_select(&mut h, "gfx024", entry_id);
    let doc = DocKey::Gfx("gfx024".to_owned());
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    assert_labels_render_no_literal_ampersand(&h, "Add Entry dialog");
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
    let _ = h.render();

    // Replace dialog with its Frame and Warnings labels.
    let entry_id = project.gfx_ids("gfx003")[0];
    open_gfx_and_select(&mut h, "gfx003", entry_id);
    let doc = DocKey::Gfx("gfx003".to_owned());
    let image = temp.path.join("label-replace.png");
    fs::write(&image, make_png(4, 4, |_, _| [10, 20, 30, 255])).expect("write PNG");
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc,
        action: GfxResourceAction::Replace,
    }));
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: image.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    assert!(matches!(h.app().gfx_dialog, Some(GfxDialog::Replace(_))));
    assert_labels_render_no_literal_ampersand(&h, "Replace dialog");
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
    let _ = h.render();

    // New Map dialog (Width/Height labels).
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:maps".to_owned(),
    }));
    let _ = h.render();
    assert!(h.app().new_map_dialog.is_some());
    assert_labels_render_no_literal_ampersand(&h, "New Map dialog");
    h.send(Msg::Tree(TreeMsg::NewMapResult(ModalResult::Cancel)));
    let _ = h.render();

    // Rename key and library name dialogs.
    let item_key = project
        .tables
        .get("items")
        .and_then(|items| items.keys().next())
        .cloned()
        .expect("an item record");
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameKey,
        node_key: format!("record:items:{item_key}"),
    }));
    let _ = h.render();
    assert!(h.app().rename_key_dialog.is_some());
    assert_labels_render_no_literal_ampersand(&h, "Rename key dialog");
    h.send(Msg::Tree(TreeMsg::RenameKeyResult(ModalResult::Cancel)));
    let _ = h.render();

    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameGfx,
        node_key: "gfx:gfx015".to_owned(),
    }));
    let _ = h.render();
    assert!(h.app().rename_gfx_number.is_some());
    assert_labels_render_no_literal_ampersand(&h, "Rename library dialog");
    h.send(Msg::Tree(TreeMsg::RenameGfxResult(ModalResult::Cancel)));
    let _ = h.render();
}

#[test]
fn m6_b2_add_dialog_id_and_availability_agree_and_pluralise_slots() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("m6-b2-add-wording") else {
        eprintln!(
            "skipping m6_b2_add_dialog_id_and_availability_agree_and_pluralise_slots: test data is missing"
        );
        return;
    };
    let next = dialogs::gfx_next_free_entry(&project, "gfx024");
    let mut chosen = next + 11;
    while dialogs::gfx_entry_id_taken(&project, "gfx024", chosen) {
        chosen += 1;
    }
    let existing = project.gfx_ids("gfx024")[0];
    open_gfx_and_select(&mut h, "gfx024", existing);
    let doc = DocKey::Gfx("gfx024".to_owned());
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc,
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    let (entry, id_edit, id_warning, template_frames) = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        assert_eq!(dialog.entry_id, next);
        assert!(dialog.sheet_mode);
        let frames = dialog
            .template
            .as_ref()
            .map_or(0, |template| template.frames.len());
        (dialog.entry_id, dialog.id_edit, dialog.id_warning, frames)
    };
    assert_eq!(entry, next);
    {
        let ui = h.ui();
        assert_eq!(ui[id_edit].text(), next.to_string());
        let warning = ui[id_warning].caption().to_owned();
        assert_eq!(
            warning,
            format!("Using entry #{next}."),
            "no validation message before the user edits the id"
        );
    }
    h.send(Msg::Gfx(GfxMsg::AddIdChanged(chosen.to_string())));
    let _ = h.render();
    let (entry, id_edit, id_warning) = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        (dialog.entry_id, dialog.id_edit, dialog.id_warning)
    };
    assert_eq!(entry, chosen);
    {
        let ui = h.ui();
        assert_eq!(
            ui[id_edit].text(),
            chosen.to_string(),
            "id box follows the id change"
        );
        assert_eq!(
            ui[id_warning].caption(),
            format!("Entry #{chosen} is available ({template_frames} frames).")
        );
    }
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
    let _ = h.render();

    // Single-slot library uses the singular.
    let next_icon = dialogs::gfx_next_free_entry(&project, "gfx025");
    let existing_icon = project.gfx_ids("gfx025")[0];
    open_gfx_and_select(&mut h, "gfx025", existing_icon);
    let icon_doc = DocKey::Gfx("gfx025".to_owned());
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: icon_doc,
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    let id_warning = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        dialog.id_warning
    };
    assert_eq!(
        h.ui()[id_warning].caption(),
        format!("Using entry #{next_icon}.")
    );
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
    let _ = h.render();
}

#[test]
fn m6_b2_drag_drop_replace_onto_entry_undoes_and_reports_malformed() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("m6-b2-drop-replace") else {
        eprintln!(
            "skipping m6_b2_drag_drop_replace_onto_entry_undoes_and_reports_malformed: test data is missing"
        );
        return;
    };
    let entry_id = project.gfx_ids("gfx003")[0];
    let doc = DocKey::Gfx("gfx003".to_owned());
    open_gfx_and_select(&mut h, "gfx003", entry_id);
    let (list, resource) = {
        let index = doc_index(&h, &doc);
        let gfx = h.app().documents[index].gfx.as_ref().expect("gfx doc");
        let entry = gfx.entries[gfx.selected.expect("selected")].clone();
        (gfx.list, entry.resources[0])
    };
    let before = project_snapshot(&h, "gfx003", resource);
    let rect = h.widget_rect(list).expect("grid visible");
    let item_point = Point::new(rect.x + 20, rect.y + 20);

    let replacement = temp.path.join("dropped-replace.png");
    fs::write(&replacement, make_png(7, 7, |_, _| [12, 200, 50, 255]))
        .expect("write replacement PNG");
    assert!(
        h.files_dropped(
            item_point,
            vec![DroppedFile::from_path(replacement.clone())]
        ),
        "dropping onto an entry is accepted"
    );
    let _ = h.render();
    {
        let Some(GfxDialog::Replace(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("drop onto an entry opens the Replace dialog");
        };
        assert_eq!(dialog.file, "gfx003");
        assert_eq!(dialog.entry_id, entry_id);
        assert_eq!(dialog.resources[0], resource);
        assert_eq!(dialog.prepared.size, (7, 7));
    }
    assert_labels_render_no_literal_ampersand(&h, "Replace dialog after drop");
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(h.app().gfx_dialog.is_none());
    let replaced = project_snapshot(&h, "gfx003", resource);
    assert_ne!(replaced.png, before.png);
    focus_tree_and_undo(&mut h);
    assert_eq!(project_snapshot(&h, "gfx003", resource), before);
    focus_tree_and_redo(&mut h);
    assert_eq!(project_snapshot(&h, "gfx003", resource), replaced);
    focus_tree_and_undo(&mut h);

    // Malformed and oversized files show the existing error dialog.
    let bad = temp.path.join("drop-bad.png");
    fs::write(&bad, b"not an image").expect("write malformed file");
    assert!(h.file_dropped(item_point, bad));
    let _ = h.render();
    match h.app().gfx_dialog.as_ref() {
        Some(GfxDialog::Error(dialog)) => assert!(
            dialog.message.contains("neither a PNG nor a BMP")
                || dialog.message.contains("Could not decode"),
            "error message: {}",
            dialog.message
        ),
        _ => panic!("malformed drop opens the error dialog"),
    }
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(h.app().gfx_dialog.is_none());
    assert_eq!(project_snapshot(&h, "gfx003", resource), before);

    let huge = temp.path.join("drop-huge.png");
    fs::File::create(&huge)
        .expect("create sparse file")
        .set_len(dialogs::MAX_GFX_FILE_BYTES + 1)
        .expect("size sparse file");
    assert!(h.file_dropped(item_point, huge));
    let _ = h.render();
    match h.app().gfx_dialog.as_ref() {
        Some(GfxDialog::Error(dialog)) => assert!(
            dialog.message.contains("too large"),
            "error message: {}",
            dialog.message
        ),
        _ => panic!("oversized drop opens the error dialog"),
    }
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
}

#[test]
fn m6_b2_drag_drop_adds_consecutive_single_resources_and_multi_frame_entry() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("m6-b2-drop-add") else {
        eprintln!(
            "skipping m6_b2_drag_drop_adds_consecutive_single_resources_and_multi_frame_entry: test data is missing"
        );
        return;
    };

    // Single-resource library: two files on empty space become consecutive ids.
    let doc = DocKey::Gfx("gfx003".to_owned());
    let existing = project.gfx_ids("gfx003")[0];
    open_gfx_and_select(&mut h, "gfx003", existing);
    h.send(Msg::Gfx(GfxMsg::DocFilter {
        doc: doc.clone(),
        text: "no-such-entry-zzz".to_owned(),
    }));
    let _ = h.render();
    let list = {
        let index = doc_index(&h, &doc);
        h.app().documents[index].gfx.as_ref().unwrap().list
    };
    let rect = h.widget_rect(list).expect("grid visible");
    let empty_point = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    let start = dialogs::gfx_next_free_entry(&project, "gfx003");

    let b_png = temp.path.join("b-second.png");
    let a_png = temp.path.join("a-first.png");
    fs::write(&b_png, make_png(6, 4, |_, _| [220, 30, 30, 255])).expect("write b PNG");
    fs::write(&a_png, make_png(5, 3, |_, _| [30, 220, 30, 255])).expect("write a PNG");
    assert!(h.files_dropped(
        empty_point,
        vec![DroppedFile::from_path(b_png), DroppedFile::from_path(a_png),]
    ));
    let _ = h.render();
    let (id_edit, id_warning, ok) = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("multi-file drop on empty space opens the Add dialog");
        };
        assert!(dialog.multi_entry, "one consecutive entry id per file");
        assert_eq!(dialog.entry_id, start);
        assert_eq!(dialog.entry_ids, vec![start, start + 1]);
        assert_eq!(
            dialog.files[0].as_ref().unwrap().file_name().unwrap(),
            "a-first.png"
        );
        assert_eq!(
            dialog.files[1].as_ref().unwrap().file_name().unwrap(),
            "b-second.png"
        );
        assert!(dialog.prepared.iter().all(Option::is_some));
        (dialog.id_edit, dialog.id_warning, dialog.ok)
    };
    {
        let ui = h.ui();
        assert_eq!(ui[id_edit].text(), start.to_string());
        assert_eq!(
            ui[id_warning].caption(),
            format!("Using entries #{start}-#{} (one per file).", start + 1)
        );
        assert!(ui[ok].is_enabled());
    }
    assert_labels_render_no_literal_ampersand(&h, "multi-entry Add dialog");
    // Changing the id shifts every consecutive entry and updates the id box.
    let shifted = start + 5;
    h.send(Msg::Gfx(GfxMsg::AddIdChanged(shifted.to_string())));
    let _ = h.render();
    let entry_ids = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        assert_eq!(dialog.entry_ids, vec![shifted, shifted + 1]);
        dialog.entry_ids.clone()
    };
    assert_eq!(entry_ids, vec![shifted, shifted + 1]);
    {
        let ui = h.ui();
        assert_eq!(ui[id_edit].text(), shifted.to_string());
        assert_eq!(
            ui[id_warning].caption(),
            format!(
                "Entries #{shifted}-#{} are available (2 entries).",
                shifted + 1
            )
        );
    }
    h.send(Msg::Gfx(GfxMsg::AddIdChanged(start.to_string())));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(h.app().gfx_dialog.is_none());
    let added: Vec<GfxSnapshot> = (0..2)
        .map(|offset| project_snapshot(&h, "gfx003", start + offset))
        .collect();
    {
        let open = h.app().open.as_ref().unwrap();
        let root = open.path.to_string_lossy().into_owned();
        let first = open
            .project
            .gfx_load_image(&NativeFs, &root, "gfx003", start)
            .expect("first added");
        let second = open
            .project
            .gfx_load_image(&NativeFs, &root, "gfx003", start + 1)
            .expect("second added");
        assert_eq!((first.width, first.height), (5, 3));
        assert_eq!(&first.pixels[..4], &[30, 220, 30, 255]);
        assert_eq!((second.width, second.height), (6, 4));
        assert_eq!(&second.pixels[..4], &[220, 30, 30, 255]);
    }
    focus_tree_and_undo(&mut h);
    for offset in 0u32..2 {
        assert!(
            h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .gfx_format("gfx003", start + offset)
                .is_none()
        );
    }
    focus_tree_and_redo(&mut h);
    for (offset, snapshot) in added.iter().enumerate() {
        assert_eq!(
            project_snapshot(&h, "gfx003", start + offset as u32),
            *snapshot
        );
    }
    focus_tree_and_undo(&mut h);

    // Sheet library: one dropped strip/grid image fills every frame in order.
    let effect_doc = DocKey::Gfx("gfx024".to_owned());
    let effect_existing = project.gfx_ids("gfx024")[0];
    open_gfx_and_select(&mut h, "gfx024", effect_existing);
    h.send(Msg::Gfx(GfxMsg::DocFilter {
        doc: effect_doc.clone(),
        text: "no-such-entry-zzz".to_owned(),
    }));
    let _ = h.render();
    let effect_list = {
        let index = doc_index(&h, &effect_doc);
        h.app().documents[index].gfx.as_ref().unwrap().list
    };
    let effect_rect = h.widget_rect(effect_list).expect("effect grid visible");
    let effect_empty = Point::new(
        effect_rect.x + effect_rect.width / 2,
        effect_rect.y + effect_rect.height / 2,
    );
    let effect_start = dialogs::gfx_next_free_entry(&project, "gfx024");
    let strip_png = temp.path.join("effect-strip.png");
    // Build the expected template geometry for this new free id.
    let effect_ids = project.gfx_ids("gfx024");
    let template = {
        let source = h.app().bitmaps.clone().expect("bitmap source");
        let template_id = gfx_lib::group_entries("gfx024", &effect_ids)[0].id;
        gfx_sheet::sheet_template(
            "gfx024",
            template_id,
            effect_start,
            &effect_ids,
            &|resource| source.size(BitmapRef::new(24, resource)),
        )
        .expect("effect template")
    };
    fs::write(&strip_png, sheet_strip_png(&template, [20, 100, 220, 255]))
        .expect("write effect strip PNG");
    assert!(files_dropped_single(&mut h, effect_empty, &strip_png));
    let _ = h.render();
    let (id_warning, image_ok) = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("sheet drop opens the Add dialog");
        };
        assert!(dialog.sheet_mode);
        assert!(!dialog.multi_entry);
        assert_eq!(dialog.entry_id, effect_start);
        assert!(dialog.sheet_prepared.is_some());
        (dialog.id_warning, dialog.ok)
    };
    assert_eq!(
        h.ui()[id_warning].caption(),
        format!("Using entry #{effect_start}.")
    );
    assert!(
        h.ui()[image_ok].is_enabled(),
        "a matching dropped strip enables Add"
    );
    assert_labels_render_no_literal_ampersand(&h, "sheet Add dialog");
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    let effect_resources: Vec<u32> = template
        .resources
        .iter()
        .map(|(resource, _, _)| *resource)
        .collect();
    let effect_snapshots: Vec<GfxSnapshot> = effect_resources
        .iter()
        .map(|resource| project_snapshot(&h, "gfx024", *resource))
        .collect();
    {
        let open = h.app().open.as_ref().unwrap();
        let root = open.path.to_string_lossy().into_owned();
        for (index, resource) in effect_resources.iter().enumerate() {
            let (_, width, height) = template.resources[index];
            let image = open
                .project
                .gfx_load_image(&NativeFs, &root, "gfx024", *resource)
                .expect("added frame");
            assert_eq!((image.width, image.height), (width, height));
            assert_eq!(&image.pixels[..4], &[20, 100, 220, 255]);
        }
    }
    // Select the new entry and screenshot the grid after the drop.
    let new_entry_index = {
        let index = doc_index(&h, &effect_doc);
        let gfx = h.app().documents[index].gfx.as_ref().unwrap();
        gfx.visible
            .iter()
            .position(|entry_index| gfx.entries[*entry_index].id == effect_start)
            .expect("new entry visible in the grid")
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: effect_doc.clone(),
        row: new_entry_index,
    }));
    let _ = h.render();
    save_app_screenshot(&mut h, "m6-b2-grid-after-drop.png");

    focus_tree_and_undo(&mut h);
    for resource in &effect_resources {
        assert!(
            h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .gfx_format("gfx024", *resource)
                .is_none()
        );
    }
    focus_tree_and_redo(&mut h);
    for (resource, snapshot) in effect_resources.iter().zip(effect_snapshots.iter()) {
        assert_eq!(project_snapshot(&h, "gfx024", *resource), *snapshot);
    }
    focus_tree_and_undo(&mut h);
}

#[test]
fn m6_b2_folder_export_of_multi_resource_entry_offers_png_and_bmp() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("m6-b2-folder-format") else {
        eprintln!(
            "skipping m6_b2_folder_export_of_multi_resource_entry_offers_png_and_bmp: test data is missing"
        );
        return;
    };
    let entry = project.gfx_ids("gfx024");
    let entries = gfx_lib::group_entries("gfx024", &entry);
    let Some(entry) = entries.into_iter().find(|entry| entry.resources.len() > 1) else {
        eprintln!("skipping folder export test: no multi-resource effects entry");
        return;
    };
    open_gfx_and_select(&mut h, "gfx024", entry.id);
    let doc = DocKey::Gfx("gfx024".to_owned());

    // PNG (default choice).
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Export,
    }));
    let _ = h.render();
    assert!(
        matches!(h.app().gfx_dialog, Some(GfxDialog::ExportFolder(_))),
        "multi-resource export asks for PNG or BMP first"
    );
    assert_labels_render_no_literal_ampersand(&h, "folder export format dialog");
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(h.app().gfx_folder_dialog.is_some(), "folder picker opens");
    let png_dir = temp.path.join("folder-png");
    fs::create_dir_all(&png_dir).expect("create png folder");
    h.send(Msg::Gfx(GfxMsg::GfxFolderDialogResult(
        bevel::FolderDialogResult::Folder {
            path: png_dir.to_string_lossy().into_owned(),
        },
    )));
    let _ = h.render();
    let open = h.app().open.as_ref().unwrap();
    let root = open.path.to_string_lossy().into_owned();
    for resource in &entry.resources {
        let target = png_dir.join(format!("gfx024-{resource}.png"));
        let bytes = fs::read(&target).expect("exported PNG exists");
        assert_eq!(
            bytes,
            open.project
                .gfx_png_bytes(&NativeFs, &root, "gfx024", *resource)
                .expect("project PNG")
        );
    }

    // BMP choice.
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc,
        action: GfxResourceAction::Export,
    }));
    let _ = h.render();
    let combo = match h.app().gfx_dialog.as_ref() {
        Some(GfxDialog::ExportFolder(dialog)) => dialog.format_combo,
        _ => panic!("folder export format dialog"),
    };
    h.ui()[combo].select(Some(1));
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    let bmp_dir = temp.path.join("folder-bmp");
    fs::create_dir_all(&bmp_dir).expect("create bmp folder");
    h.send(Msg::Gfx(GfxMsg::GfxFolderDialogResult(
        bevel::FolderDialogResult::Folder {
            path: bmp_dir.to_string_lossy().into_owned(),
        },
    )));
    let _ = h.render();
    let open = h.app().open.as_ref().unwrap();
    for resource in &entry.resources {
        let target = bmp_dir.join(format!("gfx024-{resource}.bmp"));
        let bytes = fs::read(&target).expect("exported BMP exists");
        assert!(bytes.starts_with(b"BM"), "BMP signature");
        let decoded = dialogs::decode_gfx_image_bytes(&bytes).expect("BMP decodes");
        let original = open
            .project
            .gfx_load_image(&NativeFs, &root, "gfx024", *resource)
            .expect("project image");
        assert_eq!(decoded.width, original.width);
        assert_eq!(decoded.height, original.height);
        assert_eq!(decoded.pixels, original.pixels);
    }
}

#[test]
fn w7_graphics_document_undo_histories_are_separate_and_isolated_from_records() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("w7-gfx-undo") else {
        eprintln!("skipping w7_graphics_document_undo_histories: test data is missing");
        return;
    };
    let doc_a = DocKey::Gfx("gfx003".to_owned());
    let doc_b = DocKey::Gfx("gfx025".to_owned());
    for doc in [&doc_a, &doc_b] {
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
    }
    let cmd_a = edit::Command::SetGfxBitmap {
        file: "gfx003".to_owned(),
        id: 9991,
        before: None,
        after: Some(GfxSnapshot {
            png: make_png(3, 3, |_, _| [210, 30, 30, 255]),
            format: project.gfx_common_format("gfx003"),
        }),
        layers_before: Vec::new(),
    };
    let cmd_b = edit::Command::SetGfxBitmap {
        file: "gfx025".to_owned(),
        id: 9992,
        before: None,
        after: Some(GfxSnapshot {
            png: make_png(2, 2, |_, _| [30, 30, 210, 255]),
            format: project.gfx_common_format("gfx025"),
        }),
        layers_before: Vec::new(),
    };
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc_a.clone(),
        command: cmd_a,
        coalesce: false,
    }));
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc_b.clone(),
        command: cmd_b,
        coalesce: false,
    }));
    let _ = h.render();
    {
        let a = &h.app().documents[doc_index(&h, &doc_a)];
        let b = &h.app().documents[doc_index(&h, &doc_b)];
        assert!(
            a.dirty && b.dirty,
            "both graphics tabs mark unsaved changes"
        );
        assert!(a.undo.can_undo() && b.undo.can_undo());
        assert!(
            h.app().project_undo.undo_command().is_none(),
            "graphics edits never land on the shared project stack"
        );
    }
    let dock = h.app().dock;
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_a.panel_id()), Some(true));
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_b.panel_id()), Some(true));
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gfx_format("gfx003", 9991)
            .is_some()
            && h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .gfx_format("gfx025", 9992)
                .is_some()
    );

    // Undo in library A removes only A's bitmap.
    h.send(Msg::Document(DocumentMsg::Activate(doc_a.clone())));
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(open.project.gfx_format("gfx003", 9991).is_none());
        assert!(open.project.gfx_format("gfx025", 9992).is_some());
        assert!(!h.app().documents[doc_index(&h, &doc_a)].dirty);
        assert!(h.app().documents[doc_index(&h, &doc_b)].dirty);
    }
    let dock = h.app().dock;
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_a.panel_id()), Some(false));
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_b.panel_id()), Some(true));

    // A record edit uses its own undo stack.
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
        value: "Record edit".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    assert!(h.app().documents[doc_index(&h, &item_doc)].dirty);

    // Undo in graphics library B leaves the record edit and library A history alone.
    h.send(Msg::Document(DocumentMsg::Activate(doc_b.clone())));
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(open.project.gfx_format("gfx025", 9992).is_none());
        assert_eq!(
            open.project.tables["items"][&item_key].get("name"),
            Some(&Value::Str("Record edit".to_owned()))
        );
        assert!(h.app().documents[doc_index(&h, &item_doc)].dirty);
        assert!(!h.app().documents[doc_index(&h, &doc_b)].dirty);
        assert!(h.app().documents[doc_index(&h, &doc_a)].undo.can_redo());
    }

    // Undo in the record document reverts only the record.
    h.send(Msg::Document(DocumentMsg::Activate(item_doc.clone())));
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let open = h.app().open.as_ref().unwrap();
    assert_eq!(
        open.project.tables["items"][&item_key].get("name"),
        Some(&Value::Str(old_name))
    );
    assert!(open.project.gfx_format("gfx003", 9991).is_none());
    assert!(open.project.gfx_format("gfx025", 9992).is_none());
    assert!(!h.app().documents[doc_index(&h, &item_doc)].dirty);

    // A map edit keeps its own undo history across graphics edits.
    let map_key = project.map_documents.keys().next().cloned().expect("a map");
    let map_doc = DocKey::Map(map_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(map_doc.clone())));
    let _ = h.render();
    let old_map_name = h.app().open.as_ref().unwrap().project.map_documents[&map_key]
        .header
        .get("name")
        .cloned()
        .unwrap_or_else(|| Value::Str(String::new()));
    let new_map_name = Value::Str("Undo isolation map".to_owned());
    h.send(Msg::Command(CommandMsg::Apply {
        doc: map_doc.clone(),
        command: edit::Command::SetMapHeader {
            map: map_key.clone(),
            path: FieldPath::new("name"),
            old: old_map_name.clone(),
            new: new_map_name.clone(),
        },
        coalesce: false,
    }));
    let _ = h.render();
    assert!(
        h.app().documents[doc_index(&h, &map_doc)].undo.can_undo(),
        "map edit is on the map document's stack"
    );
    // Redo in A still restores only A's edit and never rebuilds the map tab.
    h.send(Msg::Document(DocumentMsg::Activate(doc_a.clone())));
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(open.project.gfx_format("gfx003", 9991).is_some());
        assert!(open.project.gfx_format("gfx025", 9992).is_none());
        assert_eq!(
            open.project.map_documents[&map_key].header.get("name"),
            Some(&new_map_name)
        );
    }
    assert!(!h.app().documents[doc_index(&h, &doc_b)].dirty);
    assert!(
        h.app().documents[doc_index(&h, &map_doc)].undo.can_undo(),
        "graphics undo preserves the map document's undo stack"
    );
    assert!(h.app().documents[doc_index(&h, &map_doc)].dirty);
    // Undo in the map document restores the map without touching graphics.
    h.send(Msg::Document(DocumentMsg::Activate(map_doc.clone())));
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let open = h.app().open.as_ref().unwrap();
    assert_eq!(
        open.project.map_documents[&map_key].header.get("name"),
        Some(&old_map_name)
    );
    assert!(open.project.gfx_format("gfx003", 9991).is_some());
    assert!(!h.app().documents[doc_index(&h, &map_doc)].dirty);
}

#[test]
fn r4_libraries_file_dialogs_remember_last_import_and_export_folder_per_project() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("r4-folder-memory") else {
        eprintln!(
            "skipping r4_libraries_file_dialogs_remember_last_import_and_export_folder_per_project: test data is missing"
        );
        return;
    };
    let root = h
        .app()
        .open
        .as_ref()
        .expect("open project")
        .path
        .to_string_lossy()
        .into_owned();
    let project_key = Settings::project_key(Path::new(&root));

    // Add dialog Browse remembers the last import folder.
    open_gfx_and_select(&mut h, "gfx021", 1);
    let doc = DocKey::Gfx("gfx021".to_owned());
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::AddBrowseSlot(0)));
    let _ = h.render();
    {
        let pick = h.app().gfx_file_dialog.as_ref().expect("file dialog open");
        assert_eq!(
            Path::new(pick.dialog.directory()),
            Path::new(&root),
            "first import starts at the project root"
        );
    }
    let art_in = temp.path.join("art-in");
    fs::create_dir_all(&art_in).expect("art-in folder");
    let png = art_in.join("tile.png");
    fs::write(&png, make_png(23, 23, |_, _| [10, 20, 30, 255])).expect("write PNG");
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: png.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
    let _ = h.render();

    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc,
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::AddSource(GfxAddSource::Files)));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::AddBrowseSlot(0)));
    let _ = h.render();
    {
        let pick = h.app().gfx_file_dialog.as_ref().expect("file dialog open");
        assert_eq!(
            Path::new(pick.dialog.directory()),
            art_in.as_path(),
            "the next import starts in the last import folder"
        );
    }
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Cancelled,
    )));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
    let _ = h.render();

    // Exporting a single bitmap remembers the last export folder.
    let export_entry = project.gfx_ids("gfx025").into_iter().find(|resource| {
        gfx_lib::group_entries("gfx025", &project.gfx_ids("gfx025"))
            .iter()
            .any(|entry| {
                entry.id == gfx_lib::entry_id_for_resource("gfx025", *resource).unwrap_or(*resource)
                    && entry.resources.len() == 1
            })
    });
    let export_entry = export_entry.or_else(|| {
        gfx_lib::group_entries("gfx025", &project.gfx_ids("gfx025"))
            .into_iter()
            .find(|entry| entry.resources.len() == 1)
            .map(|entry| entry.id)
    });
    let export_entry = export_entry.expect("single-resource spell icon entry");
    open_gfx_and_select(&mut h, "gfx025", export_entry);
    let export_doc = DocKey::Gfx("gfx025".to_owned());
    let art_out = temp.path.join("art-out");
    fs::create_dir_all(&art_out).expect("art-out folder");
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: export_doc.clone(),
        action: GfxResourceAction::Export,
    }));
    let _ = h.render();
    {
        let pick = h.app().gfx_file_dialog.as_ref().expect("save dialog open");
        assert_eq!(
            Path::new(pick.dialog.directory()),
            Path::new(&root),
            "first export starts at the project root"
        );
    }
    let target = art_out.join("icon.png");
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Save {
            path: target.to_string_lossy().into_owned(),
            filter: 0,
        },
    )));
    let _ = h.render();
    assert!(target.exists(), "exported PNG written");
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: export_doc,
        action: GfxResourceAction::Export,
    }));
    let _ = h.render();
    {
        let pick = h.app().gfx_file_dialog.as_ref().expect("save dialog open");
        assert_eq!(
            Path::new(pick.dialog.directory()),
            art_out.as_path(),
            "the next export starts in the last export folder"
        );
    }
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Cancelled,
    )));
    let _ = h.render();

    // Exporting sheet frames to a folder remembers that export folder too.
    let sheet_doc = DocKey::GfxSheet {
        file: "gfx021".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(sheet_doc.clone())));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: sheet_doc.clone(),
        action: crate::msg::GfxSheetAction::ExportFrames,
    }));
    let _ = h.render();
    if let Some(pick) = h.app().gfx_folder_dialog.as_ref() {
        // No frame is selected yet, so the action is refused with a status message.
        let _ = pick;
    }
    let sheet_index = doc_index(&h, &sheet_doc);
    let (x, y, w, hh) = h.app().documents[sheet_index]
        .sheet
        .as_ref()
        .expect("sheet document")
        .cell_rects[0];
    h.send(Msg::Gfx(GfxMsg::SheetClick {
        doc: sheet_doc.clone(),
        point: bevel::Point::new(x + w / 2, y + hh / 2),
        toggle: false,
        range: false,
    }));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: sheet_doc.clone(),
        action: crate::msg::GfxSheetAction::ExportFrames,
    }));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::GfxFolderDialogResult(
        bevel::FolderDialogResult::Folder {
            path: art_out.to_string_lossy().into_owned(),
        },
    )));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: sheet_doc,
        action: crate::msg::GfxSheetAction::ExportFrames,
    }));
    let _ = h.render();
    {
        let pick = h
            .app()
            .gfx_folder_dialog
            .as_ref()
            .expect("folder dialog open");
        assert_eq!(
            Path::new(pick.dialog.directory()),
            art_out.as_path(),
            "the next folder export starts in the last export folder"
        );
    }

    // Stored in local settings, per project, never inside the project.
    let saved = Settings::load();
    assert_eq!(
        saved.import_folder_for(&project_key).as_deref(),
        Some(art_in.to_string_lossy().as_ref())
    );
    assert_eq!(
        saved.export_folder_for(&project_key).as_deref(),
        Some(art_out.to_string_lossy().as_ref())
    );
    assert_eq!(saved.import_folder_for("/another/project"), None);
    let mut local = Settings::default();
    local.set_import_folder("project-a", &art_in.to_string_lossy());
    local.set_export_folder("project-a", &art_out.to_string_lossy());
    assert_eq!(
        local.import_folder_for("project-a").as_deref(),
        Some(art_in.to_string_lossy().as_ref())
    );
    assert_eq!(local.import_folder_for("project-b"), None);
}

#[test]
fn r4_libraries_blank_and_copy_of_selected_work_everywhere_and_open_paint() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r4-blank-copy") else {
        eprintln!(
            "skipping r4_libraries_blank_and_copy_of_selected_work_everywhere_and_open_paint: test data is missing"
        );
        return;
    };
    let open_root = h
        .app()
        .open
        .as_ref()
        .expect("open project")
        .path
        .to_string_lossy()
        .into_owned();

    // A plain resource library: Blank uses the chosen size, fills black, is
    // one undo step, and opens Paint on the new entry.
    let existing_tile = project.gfx_ids("gfx003")[0];
    let tile_doc = open_gfx_and_select(&mut h, "gfx003", existing_tile);
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: tile_doc.clone(),
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    let (
        blank_radio,
        copy_radio,
        files_radio,
        width_spin,
        height_spin,
        default_width,
        default_height,
    ) = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        (
            dialog.blank_radio,
            dialog.copy_radio,
            dialog.files_radio,
            dialog.width_spin,
            dialog.height_spin,
            dialog.blank_width,
            dialog.blank_height,
        )
    };
    assert!(default_width > 0 && default_height > 0);
    assert!(h.ui()[width_spin].get_value() == default_width as i32);
    assert!(h.ui()[height_spin].get_value() == default_height as i32);
    assert!(h.ui()[blank_radio].is_checked());
    assert!(h.ui()[blank_radio].is_enabled());
    assert!(h.ui()[copy_radio].is_enabled());
    assert!(h.ui()[files_radio].is_enabled());
    h.send(Msg::Gfx(GfxMsg::AddSizeChanged {
        width: Some(16),
        height: Some(12),
    }));
    let _ = h.render();
    {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        assert_eq!((dialog.blank_width, dialog.blank_height), (16, 12));
    }
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(h.app().gfx_dialog.is_none());
    let next_tile = dialogs::gfx_next_free_entry(&project, "gfx003");
    let paint_doc = DocKey::GfxPaint {
        file: "gfx003".to_owned(),
        id: next_tile,
    };
    assert!(
        h.app().documents.iter().any(|doc| doc.key == paint_doc),
        "Paint opens on the new blank entry"
    );
    let dock = h.app().dock;
    let active = h.ui()[dock].active_document_id().map(str::to_owned);
    assert_eq!(active.as_deref(), Some(paint_doc.panel_id().as_str()));
    {
        let open = h.app().open.as_ref().unwrap();
        let image = open
            .project
            .gfx_load_image(&NativeFs, &open_root, "gfx003", next_tile)
            .expect("blank tile bitmap");
        assert_eq!((image.width, image.height), (16, 12));
        assert!(
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == [0, 0, 0, 255]),
            "plain blank entry is the black color key"
        );
    }
    // Undo and redo as one step on the library document.
    h.send(Msg::Document(DocumentMsg::Activate(tile_doc.clone())));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gfx_format("gfx003", next_tile)
            .is_none(),
        "one undo removes the blank entry"
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    let restored = project_snapshot(&h, "gfx003", next_tile);
    assert_eq!(
        restored.png,
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gfx_png_bytes(&NativeFs, &open_root, "gfx003", next_tile)
            .expect("redone blank entry")
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Copy of Selected copies the selected entry's bitmaps to a new id.
    let tile_doc = open_gfx_and_select(&mut h, "gfx003", existing_tile);
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: tile_doc.clone(),
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::AddSource(GfxAddSource::Copy)));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(h.app().gfx_dialog.is_none());
    let next_copy = dialogs::gfx_next_free_entry(&project, "gfx003");
    assert_eq!(
        project_snapshot(&h, "gfx003", next_copy).png,
        project_snapshot(&h, "gfx003", existing_tile).png,
        "copied tile is pixel-identical"
    );
    assert!(
        h.app().documents.iter().any(|doc| doc.key
            == DocKey::GfxPaint {
                file: "gfx003".to_owned(),
                id: next_copy,
            }),
        "Paint opens on the copied entry"
    );
    h.send(Msg::Document(DocumentMsg::Activate(tile_doc)));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gfx_format("gfx003", next_copy)
            .is_none()
    );

    // Sheet libraries: blank a whole sheet with a chosen frame size; undo/redo
    // is one step and Paint opens.
    let npc_existing = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))[0].id;
    let npc_doc = open_gfx_and_select(&mut h, "gfx021", npc_existing);
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: npc_doc.clone(),
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    let npc_resources: Vec<u32> = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        assert!(dialog.sheet_mode);
        dialog
            .template
            .as_ref()
            .expect("NPC template")
            .resources
            .iter()
            .map(|(resource, _, _)| *resource)
            .collect()
    };
    h.send(Msg::Gfx(GfxMsg::AddSizeChanged {
        width: Some(10),
        height: Some(12),
    }));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    let next_npc = dialogs::gfx_next_free_entry(&project, "gfx021");
    {
        let open = h.app().open.as_ref().unwrap();
        for resource in &npc_resources {
            let image = open
                .project
                .gfx_load_image(&NativeFs, &open_root, "gfx021", *resource)
                .expect("blank NPC frame");
            assert_eq!((image.width, image.height), (10, 12));
            assert!(
                image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| *pixel == [0, 0, 0, 255])
            );
        }
    }
    assert!(
        h.app().documents.iter().any(|doc| doc.key
            == DocKey::GfxPaint {
                file: "gfx021".to_owned(),
                id: next_npc,
            }),
        "Paint opens on the blank sheet"
    );
    // The template followed the chosen size while the dialog was open.
    h.send(Msg::Document(DocumentMsg::Activate(npc_doc)));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    for resource in &npc_resources {
        assert!(
            h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .gfx_format("gfx021", *resource)
                .is_none()
        );
    }

    // Copy of Selected for a sheet copies every frame and opens Paint.
    let npc_doc = open_gfx_and_select(&mut h, "gfx021", npc_existing);
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: npc_doc.clone(),
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::AddSource(GfxAddSource::Copy)));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    let next_npc_copy = dialogs::gfx_next_free_entry(&project, "gfx021");
    let source_frames = gfx_sheet::sheet_frames(
        "gfx021",
        npc_existing,
        &project.gfx_ids("gfx021"),
        &|resource| {
            project
                .gfx_load_image(&NativeFs, &open_root, "gfx021", resource)
                .ok()
                .map(|image| (image.width, image.height))
        },
    );
    let copied_frames = {
        let open = h.app().open.as_ref().unwrap();
        gfx_sheet::sheet_frames(
            "gfx021",
            next_npc_copy,
            &open.project.gfx_ids("gfx021"),
            &|resource| {
                open.project
                    .gfx_load_image(&NativeFs, &open_root, "gfx021", resource)
                    .ok()
                    .map(|image| (image.width, image.height))
            },
        )
    };
    assert_eq!(copied_frames.len(), source_frames.len());
    for (source, copied) in source_frames.iter().zip(copied_frames.iter()) {
        assert_eq!(source.caption, copied.caption);
        let open = h.app().open.as_ref().unwrap();
        let a = open
            .project
            .gfx_load_image(&NativeFs, &open_root, "gfx021", source.resource)
            .expect("source frame");
        let b = open
            .project
            .gfx_load_image(&NativeFs, &open_root, "gfx021", copied.resource)
            .expect("copied frame");
        assert_eq!(
            gfx_sheet::slice_image(&a, source.rect),
            gfx_sheet::slice_image(&b, copied.rect)
        );
    }
    assert!(
        h.app().documents.iter().any(|doc| doc.key
            == DocKey::GfxPaint {
                file: "gfx021".to_owned(),
                id: next_npc_copy,
            }),
        "Paint opens on the copied sheet"
    );
    h.send(Msg::Document(DocumentMsg::Activate(npc_doc)));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // A blank hat is filled with a see-through colour that is not black.
    let hat_existing = gfx_lib::group_entries("gfx015", &project.gfx_ids("gfx015"))[0].id;
    let hat_doc = open_gfx_and_select(&mut h, "gfx015", hat_existing);
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: hat_doc,
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    let hat_resources: Vec<u32> = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("hat Add dialog");
        };
        dialog
            .template
            .as_ref()
            .expect("hat template")
            .resources
            .iter()
            .map(|(resource, _, _)| *resource)
            .collect()
    };
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    let next_hat = dialogs::gfx_next_free_entry(&project, "gfx015");
    {
        let open = h.app().open.as_ref().unwrap();
        for resource in &hat_resources {
            let image = open
                .project
                .gfx_load_image(&NativeFs, &open_root, "gfx015", *resource)
                .expect("blank hat frame");
            let fill = &image.pixels[..4];
            assert_ne!(
                fill,
                &[0, 0, 0, 255],
                "blank hat's see-through color is not black"
            );
            assert!(
                image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| pixel == fill),
                "the whole blank hat frame uses its see-through color"
            );
            if image.width > 1 && image.height > 32 {
                let at = ((32 * image.width + 1) * 4) as usize;
                assert_eq!(
                    &image.pixels[at..at + 4],
                    fill,
                    "pixel (1,32) carries the hat's see-through color"
                );
            }
        }
    }
    let _ = next_hat;
}

#[test]
fn r4_libraries_picture_clipboard_round_trips_paint_library_and_other_programs() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r4-picture-clipboard") else {
        eprintln!(
            "skipping r4_libraries_picture_clipboard_round_trips_paint_library_and_other_programs: test data is missing"
        );
        return;
    };
    let open_root = h
        .app()
        .open
        .as_ref()
        .expect("open project")
        .path
        .to_string_lossy()
        .into_owned();

    // A picture from another program pastes into Paint (transparent pixels stay
    // transparent; opaque pixels are copied).
    let external = bevel::Image::from_rgba(
        3,
        2,
        vec![
            200, 10, 20, 255, 0, 0, 0, 0, 30, 40, 50, 255, 60, 70, 80, 255, 0, 0, 0, 0, 90, 100,
            110, 255,
        ],
    )
    .expect("external RGBA image");
    h.set_clipboard_image(external.clone());
    let paint_doc = DocKey::GfxPaint {
        file: "gfx021".to_owned(),
        id: 7,
    };
    h.send(Msg::Document(DocumentMsg::Open(paint_doc.clone())));
    let _ = h.render();
    let (frame_resource, frame_rect) = {
        let index = doc_index(&h, &paint_doc);
        let frame = &h.app().documents[index]
            .paint
            .as_ref()
            .expect("paint document")
            .frames[0];
        (frame.resource, frame.rect)
    };
    h.send(Msg::Paint(PaintMsg::Action {
        doc: paint_doc.clone(),
        action: PaintAction::Paste,
    }));
    let _ = h.render();
    let pasted = {
        let open = h.app().open.as_ref().unwrap();
        open.project
            .gfx_load_image(&NativeFs, &open_root, "gfx021", frame_resource)
            .expect("pasted frame bitmap")
    };
    let at = |x: u32, y: u32| {
        let start = ((y * pasted.width + x) * 4) as usize;
        [
            pasted.pixels[start],
            pasted.pixels[start + 1],
            pasted.pixels[start + 2],
            pasted.pixels[start + 3],
        ]
    };
    assert_eq!(
        at(frame_rect.x, frame_rect.y),
        [200, 10, 20, 255],
        "opaque external pixel pasted at the top-left"
    );
    assert_eq!(at(frame_rect.x + 2, frame_rect.y), [30, 40, 50, 255]);
    assert_eq!(at(frame_rect.x + 2, frame_rect.y + 1), [90, 100, 110, 255]);

    // Copying pixels in Paint puts the RGBA picture on the shared clipboard so
    // another program can read it.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    h.send(Msg::Paint(PaintMsg::Action {
        doc: paint_doc.clone(),
        action: PaintAction::SelectAll,
    }));
    let _ = h.render();
    h.send(Msg::Paint(PaintMsg::Action {
        doc: paint_doc.clone(),
        action: PaintAction::CopySelection,
    }));
    let _ = h.render();
    let copied = h
        .clipboard_image()
        .expect("Paint copied a picture to the clipboard");
    assert_eq!(
        (copied.width(), copied.height()),
        (frame_rect.width, frame_rect.height)
    );

    // A graphics library entry copies its picture out and pastes one in, undoable.
    let tile = project.gfx_ids("gfx003")[0];
    let tile_doc = open_gfx_and_select(&mut h, "gfx003", tile);
    let original = project_snapshot(&h, "gfx003", tile);
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: tile_doc.clone(),
        action: GfxResourceAction::CopyPicture,
    }));
    let _ = h.render();
    let from_library = h
        .clipboard_image()
        .expect("library copied a picture to the clipboard");
    assert_eq!(
        (from_library.width(), from_library.height()),
        original_format_size(&h, "gfx003", tile)
    );

    let replacement = bevel::Image::from_rgba(
        5,
        4,
        [12, 34, 56, 255]
            .iter()
            .copied()
            .cycle()
            .take(5 * 4 * 4)
            .collect(),
    )
    .expect("replacement picture");
    h.set_clipboard_image(replacement);
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: tile_doc.clone(),
        action: GfxResourceAction::PastePicture,
    }));
    let _ = h.render();
    let changed = {
        let open = h.app().open.as_ref().unwrap();
        open.project
            .gfx_load_image(&NativeFs, &open_root, "gfx003", tile)
            .expect("pasted library bitmap")
    };
    assert_eq!((changed.width, changed.height), (5, 4));
    assert!(
        changed
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel == [12, 34, 56, 255])
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(project_snapshot(&h, "gfx003", tile), original);
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gfx_load_image(&NativeFs, &open_root, "gfx003", tile)
            .expect("redone library paste"),
        changed
    );
}

fn original_format_size(h: &Harness<App>, file: &str, id: u32) -> (u32, u32) {
    let open = h.app().open.as_ref().expect("open project");
    let root = open.path.to_string_lossy().into_owned();
    let image = open
        .project
        .gfx_load_image(&NativeFs, &root, file, id)
        .expect("bitmap image");
    (image.width, image.height)
}

#[test]
fn r4_libraries_previews_and_library_zoom_pan_with_touchpad_and_pinch() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r4-preview-touchpad") else {
        eprintln!(
            "skipping r4_libraries_previews_and_library_zoom_pan_with_touchpad_and_pinch: test data is missing"
        );
        return;
    };
    let library = open_gfx_and_select(&mut h, "gfx021", 7);
    let preview = {
        let index = doc_index(&h, &library);
        h.app().documents[index].gfx.as_ref().unwrap().preview
    };
    let rect = h.widget_rect(preview).expect("library preview");
    let point = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    let local = Point::new(rect.width / 2, rect.height / 2);
    let camera_before = h.ui()[preview].renderer().camera();
    let world_before = (
        camera_before.x + f64::from(local.x) * 100.0 / f64::from(camera_before.zoom_percent()),
        camera_before.y + f64::from(local.y) * 100.0 / f64::from(camera_before.zoom_percent()),
    );
    h.hold(command_modifiers());
    for _ in 0..5 {
        h.wheel_pixels(point, 0.0, -2.0);
    }
    let _ = h.render();
    assert_eq!(h.ui()[preview].renderer().camera().zoom_percent(), 100);
    h.wheel_pixels(point, 0.0, -6.0);
    let _ = h.render();
    let camera_zoomed = h.ui()[preview].renderer().camera();
    assert!(camera_zoomed.zoom_percent() > 100);
    let world_after = (
        camera_zoomed.x + f64::from(local.x) * 100.0 / f64::from(camera_zoomed.zoom_percent()),
        camera_zoomed.y + f64::from(local.y) * 100.0 / f64::from(camera_zoomed.zoom_percent()),
    );
    assert!(
        (world_after.0 - world_before.0).abs() < 0.05
            && (world_after.1 - world_before.1).abs() < 0.05,
        "zoom keeps the preview point under the pointer: {world_before:?} -> {world_after:?}"
    );
    h.hold(Modifiers::NONE);
    let world_before_plain = (
        camera_zoomed.x + f64::from(local.x) * 100.0 / f64::from(camera_zoomed.zoom_percent()),
        camera_zoomed.y + f64::from(local.y) * 100.0 / f64::from(camera_zoomed.zoom_percent()),
    );
    h.wheel_pixels(point, 0.0, 30.0);
    let _ = h.render();
    let camera_plain = h.ui()[preview].renderer().camera();
    assert!(
        camera_plain.zoom_percent() < camera_zoomed.zoom_percent(),
        "plain touchpad scroll zooms the preview out"
    );
    let world_after_plain = (
        camera_plain.x + f64::from(local.x) * 100.0 / f64::from(camera_plain.zoom_percent()),
        camera_plain.y + f64::from(local.y) * 100.0 / f64::from(camera_plain.zoom_percent()),
    );
    assert!(
        (world_after_plain.0 - world_before_plain.0).abs() < 0.05
            && (world_after_plain.1 - world_before_plain.1).abs() < 0.05,
        "plain scroll zoom keeps the preview point under the pointer: {world_before_plain:?} -> {world_after_plain:?}"
    );

    // Record previews use the same helper: a small pinch zooms without Ctrl.
    let project = h.app().open.as_ref().unwrap().project.clone();
    let (npc_key, _) = project
        .tables
        .get("npcs")
        .and_then(|npcs| {
            npcs.iter().find_map(|(key, record)| {
                record.get("graphic_id").and_then(|value| match value {
                    Value::Int(id) if *id > 0 => Some((key.clone(), *id)),
                    _ => None,
                })
            })
        })
        .expect("an NPC with a graphic");
    let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    let _ = h.render();
    let viewport = {
        let index = doc_index(&h, &npc_doc);
        match h.app().documents[index]
            .editor
            .as_ref()
            .unwrap()
            .preview
            .as_ref()
            .unwrap()
        {
            crate::editor::preview::RecordPreview::Npc(preview) => preview.viewport,
            _ => panic!("NPC preview"),
        }
    };
    let base_camera = h.ui()[viewport].renderer().camera();
    let rect = h.widget_rect(viewport).expect("NPC preview viewport");
    let point = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    h.pinch_gesture(point, 0.0, bevel::GesturePhase::Started);
    for _ in 0..4 {
        h.pinch(point, 0.05);
    }
    h.pinch_gesture(point, 0.0, bevel::GesturePhase::Ended);
    let _ = h.render();
    let zoomed = h.ui()[viewport].renderer().camera();
    assert!(
        zoomed.zoom_percent() > base_camera.zoom_percent(),
        "pinch zooms an NPC preview without Ctrl: {:?} -> {:?}",
        base_camera,
        zoomed
    );
}

#[test]
fn r4_libraries_large_library_opens_with_grid_before_thumbnails_finish() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r4-library-open") else {
        eprintln!(
            "skipping r4_libraries_large_library_opens_with_grid_before_thumbnails_finish: test data is missing"
        );
        return;
    };
    let (file, entry_count) = project
        .gfx_file_names()
        .into_iter()
        .filter_map(|file| {
            let ids = project.gfx_ids(file);
            let entries =
                gfx_lib::group_entries_with_body_skins(file, &ids, gfx_lib::BODY_SKIN_COUNT);
            (!entries.is_empty()).then_some((file.to_owned(), entries.len()))
        })
        .max_by_key(|(_, count)| *count)
        .expect("a graphics library");
    assert!(
        entry_count >= 100,
        "the largest library in the test data should be big enough to matter: {file} ({entry_count})"
    );
    let doc = DocKey::Gfx(file.clone());
    let started = Instant::now();
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let open_ms = started.elapsed().as_secs_f64() * 1000.0;
    let _ = h.render();
    let (list, visible_len) = {
        let gfx = h.app().documents[doc_index(&h, &doc)]
            .gfx
            .as_ref()
            .expect("graphics document");
        assert_eq!(gfx.entries.len(), entry_count, "all entries are listed");
        assert_eq!(
            gfx.image_slots.len(),
            entry_count,
            "every entry has a reserved image slot immediately"
        );
        assert_eq!(
            gfx.images.len(),
            entry_count,
            "the grid image list has a slot for every entry"
        );
        (gfx.list, gfx.visible.len())
    };
    assert_eq!(
        h.ui()[list].len(),
        visible_len,
        "the grid shows every filtered entry immediately"
    );
    let pending = h
        .app()
        .ref_ui
        .service
        .as_ref()
        .map_or(0, |service| service.pending_len());
    eprintln!(
        "open largest graphics library {file} ({entry_count} entries): {open_ms:.3} ms, {pending} thumbnails pending"
    );
    assert!(
        pending > 0,
        "thumbnails decode in the background instead of blocking the open"
    );
    // Scrolling the grid asks for the newly visible rows without rebuilding it.
    let rect = h.widget_rect(list).expect("graphics grid visible");
    h.wheel(
        Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2),
        -8,
    );
    let _ = h.render();
    let top_row = h.ui()[list].top_row();
    assert!(
        top_row > 0,
        "the wheel scrolled the large-icon grid: {top_row}"
    );
    let gfx = h.app().documents[doc_index(&h, &doc)]
        .gfx
        .as_ref()
        .expect("graphics document");
    assert_eq!(
        gfx.entries.len(),
        entry_count,
        "scrolling keeps the entries"
    );
    w2_settle_thumbs(&mut h);
    let gfx = h.app().documents[doc_index(&h, &doc)]
        .gfx
        .as_ref()
        .expect("graphics document");
    assert_eq!(
        gfx.image_indices.len(),
        entry_count,
        "every entry thumbnail arrives in the background"
    );
    assert!(
        (0..entry_count).all(|index| {
            let entry = &gfx.entries[index];
            gfx.image_slots
                .get(&entry.id)
                .is_some_and(|slot| gfx.image_indices.get(&entry.id) == Some(slot))
        }),
        "ready thumbnails fill their reserved slots"
    );
}

#[test]
fn r4_libraries_paint_edit_updates_only_its_library_entry_and_never_rebuilds_tree() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r4-library-incremental") else {
        eprintln!(
            "skipping r4_libraries_paint_edit_updates_only_its_library_entry_and_never_rebuilds_tree: test data is missing"
        );
        return;
    };
    let doc = DocKey::Gfx("gfx021".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    let row = {
        let gfx = h.app().documents[doc_index(&h, &doc)]
            .gfx
            .as_ref()
            .expect("graphics document");
        gfx.visible
            .iter()
            .position(|index| !gfx.usage[*index].is_empty())
            .expect("a used NPC sheet")
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: doc.clone(),
        row,
    }));
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    let (
        entry_id,
        other_id,
        links_before,
        other_slot,
        other_pixels,
        selected_slot,
        selected_before,
    ) = {
        let gfx = h.app().documents[doc_index(&h, &doc)]
            .gfx
            .as_ref()
            .expect("graphics document");
        assert!(!gfx.usage_links.is_empty(), "the entry has Used by links");
        let selected_index = gfx.selected.expect("selected entry");
        let entry = &gfx.entries[selected_index];
        let other = gfx
            .entries
            .iter()
            .find(|candidate| candidate.id != entry.id)
            .expect("another entry");
        let selected_slot = *gfx.image_slots.get(&entry.id).expect("selected slot");
        let other_slot = *gfx.image_slots.get(&other.id).expect("other slot");
        (
            entry.id,
            other.id,
            gfx.usage_links.clone(),
            other_slot,
            gfx.images
                .get(other_slot)
                .expect("other thumb")
                .rgba()
                .to_vec(),
            selected_slot,
            gfx.images
                .get(selected_slot)
                .expect("selected thumb")
                .rgba()
                .to_vec(),
        )
    };
    assert_ne!(entry_id, other_id);
    let tree_refreshes = h.app().tree.refresh_count;

    // Paint a new picture into the same entry through Paint.
    let external = bevel::Image::from_rgba(
        7,
        5,
        [220, 40, 160, 255]
            .iter()
            .copied()
            .cycle()
            .take(7 * 5 * 4)
            .collect(),
    )
    .expect("replacement picture");
    h.set_clipboard_image(external);
    let paint_doc = DocKey::GfxPaint {
        file: "gfx021".to_owned(),
        id: entry_id,
    };
    h.send(Msg::Document(DocumentMsg::Open(paint_doc.clone())));
    let _ = h.render();
    h.send(Msg::Paint(PaintMsg::Action {
        doc: paint_doc,
        action: PaintAction::Paste,
    }));
    let _ = h.render();
    w2_settle_thumbs(&mut h);

    assert_eq!(
        h.app().tree.refresh_count,
        tree_refreshes,
        "a paint edit never rebuilds the project tree"
    );
    let gfx = h.app().documents[doc_index(&h, &doc)]
        .gfx
        .as_ref()
        .expect("graphics document");
    assert_eq!(
        gfx.usage_links, links_before,
        "the library entry's Used by widgets are kept, not rebuilt"
    );
    assert!(
        gfx.usage_links_for.is_some(),
        "the selected entry stays selected without a full reload"
    );
    assert_eq!(
        gfx.images
            .get(*gfx.image_slots.get(&other_id).expect("other slot"))
            .expect("other thumb")
            .rgba()
            .to_vec(),
        other_pixels,
        "unrelated entry thumbnails are untouched"
    );
    assert_ne!(
        gfx.image_indices.get(&entry_id).copied(),
        None,
        "the changed entry thumbnail is re-requested"
    );
    let selected_after = gfx
        .images
        .get(*gfx.image_slots.get(&entry_id).expect("selected slot"))
        .expect("selected thumb")
        .rgba()
        .to_vec();
    assert_ne!(
        selected_after, selected_before,
        "the changed entry's thumbnail is refreshed without rebuilding the rest"
    );
    assert_eq!(
        *gfx.image_slots.get(&entry_id).expect("selected slot"),
        selected_slot,
        "the entry keeps its reserved thumbnail slot"
    );
    assert_eq!(
        other_slot,
        *gfx.image_slots.get(&other_id).expect("other slot")
    );
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_open_largest_graphics_library() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping perf_open_largest_graphics_library: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping perf_open_largest_graphics_library: client test data is missing");
        return;
    };
    let temp = TempDir::new("r4-perf-library-open");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1920, 1080).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let (file, entry_count) = project
        .gfx_file_names()
        .into_iter()
        .filter_map(|file| {
            let ids = project.gfx_ids(file);
            let entries =
                gfx_lib::group_entries_with_body_skins(file, &ids, gfx_lib::BODY_SKIN_COUNT);
            (!entries.is_empty()).then_some((file.to_owned(), entries.len()))
        })
        .max_by_key(|(_, count)| *count)
        .expect("a graphics library");
    let doc = DocKey::Gfx(file.clone());
    let started = Instant::now();
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let pending = h
        .app()
        .ref_ui
        .service
        .as_ref()
        .map_or(0, |service| service.pending_len());
    eprintln!(
        "perf open largest graphics library {file} ({entry_count} entries): {elapsed:.3} ms, {pending} thumbnails pending"
    );
    let gfx = h.app().documents[doc_index(&h, &doc)]
        .gfx
        .as_ref()
        .expect("graphics document");
    assert_eq!(gfx.entries.len(), entry_count);
    assert_eq!(gfx.image_slots.len(), entry_count);
    perf_budget("open the largest graphics library", elapsed, 100.0, true);
}

#[test]
fn r4_libraries_screenshots_at_both_sizes() {
    for (width, height, label) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let Some((mut h, temp, _hooks, project)) =
            open_review_project(&format!("r4-lib-shots-{label}"), width, height)
        else {
            eprintln!("skipping r4_libraries_screenshots_at_both_sizes: test data is missing");
            return;
        };

        // A library open with its thumbnails loaded and a used entry selected.
        let library = DocKey::Gfx("gfx021".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(library.clone())));
        let _ = h.render();
        w2_settle_thumbs(&mut h);
        let used_row = {
            let gfx = h.app().documents[doc_index(&h, &library)]
                .gfx
                .as_ref()
                .expect("gfx021 document");
            gfx.visible
                .iter()
                .position(|index| !gfx.usage[*index].is_empty())
                .expect("a used NPC sheet")
        };
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: library.clone(),
            row: used_row,
        }));
        let _ = h.render();
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r4-lib-{label}-library.png"));

        // Export an NPC sheet and open it in the Add dialog via a dropped folder,
        // so every frame slot shows its picture preview.
        let original_id = 7u32;
        let sheet_key = DocKey::GfxSheet {
            file: "gfx021".to_owned(),
            id: original_id,
        };
        h.send(Msg::Document(DocumentMsg::Open(sheet_key.clone())));
        let _ = h.render();
        let export_dir = temp.path.join(format!("exported-sheet-{label}"));
        fs::create_dir_all(&export_dir).expect("export folder");
        h.send(Msg::Gfx(GfxMsg::SheetAction {
            doc: sheet_key,
            action: crate::msg::GfxSheetAction::ExportSheet,
        }));
        h.send(Msg::Gfx(GfxMsg::GfxFolderDialogResult(
            bevel::FolderDialogResult::Folder {
                path: export_dir.to_string_lossy().into_owned(),
            },
        )));
        let _ = h.render();
        h.send(Msg::Document(DocumentMsg::Activate(library.clone())));
        let _ = h.render();
        h.send(Msg::Gfx(GfxMsg::DocFilesDropped {
            doc: library.clone(),
            item: None,
            files: vec![DroppedFile::from_path(export_dir)],
        }));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r4-lib-{label}-sheet-import.png"));
        h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
        let _ = h.render();

        // Copy of Selected on the same used library entry.
        h.send(Msg::Document(DocumentMsg::Activate(library.clone())));
        let _ = h.render();
        h.send(Msg::Gfx(GfxMsg::DocResourceAction {
            doc: library,
            action: GfxResourceAction::Add,
        }));
        let _ = h.render();
        h.send(Msg::Gfx(GfxMsg::AddSource(GfxAddSource::Copy)));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r4-lib-{label}-copy.png"));
        h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
        let _ = h.render();

        // The Add dialog for a tile, showing the Blank width/height form.
        let tile_id = gfx_lib::group_entries("gfx003", &project.gfx_ids("gfx003"))[0].id;
        let tile_doc = open_gfx_and_select(&mut h, "gfx003", tile_id);
        w2_settle_thumbs(&mut h);
        h.send(Msg::Gfx(GfxMsg::DocResourceAction {
            doc: tile_doc,
            action: GfxResourceAction::Add,
        }));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r4-lib-{label}-blank.png"));
        h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
        let _ = h.render();
    }
}

#[test]
fn r4_libraries_character_body_blank_and_copy_open_paint() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r4-bodies") else {
        eprintln!(
            "skipping r4_libraries_character_body_blank_and_copy_open_paint: test data is missing"
        );
        return;
    };
    let body_doc = open_gfx_and_select(&mut h, "gfx008", 0);
    let before = project.gfx_ids("gfx008").last().copied().unwrap_or(100);
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: body_doc.clone(),
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    let (blank_radio, copy_radio, copy_from) = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("gfx008 Add dialog");
        };
        (dialog.blank_radio, dialog.copy_radio, dialog.copy_from)
    };
    assert!(h.ui()[blank_radio].is_checked(), "gfx008 starts on Blank");
    assert!(
        h.ui()[copy_radio].is_enabled(),
        "gfx008 offers Copy of the selected skin"
    );
    assert_eq!(copy_from, Some(0));
    h.send(Msg::Gfx(GfxMsg::AddSource(GfxAddSource::Copy)));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(h.app().gfx_dialog.is_none(), "copy closes the dialog");
    let next = dialogs::gfx_next_free_entry(&project, "gfx008");
    assert!(next > before);
    assert!(
        h.app().documents.iter().any(|doc| doc.key
            == DocKey::GfxPaint {
                file: "gfx008".to_owned(),
                id: next,
            }),
        "Paint opens on the copied body bitmap"
    );
    let open_root = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .path
        .to_string_lossy()
        .into_owned();
    let copied = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gfx_load_image(&NativeFs, &open_root, "gfx008", next)
        .expect("copied body bitmap");
    assert!(!copied.pixels.is_empty());
    h.send(Msg::Document(DocumentMsg::Activate(body_doc.clone())));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: body_doc,
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    assert!(
        h.app().documents.iter().any(|doc| doc.key
            == DocKey::GfxPaint {
                file: "gfx008".to_owned(),
                id: next,
            }),
        "Paint opens on the blank body bitmap"
    );
}

#[test]
fn r4_libraries_toolbar_one_row_and_clipboard_shortcuts_menu_and_help() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r4-library-toolbar") else {
        eprintln!(
            "skipping r4_libraries_toolbar_one_row_and_clipboard_shortcuts_menu_and_help: test data is missing"
        );
        return;
    };
    let tile = project.gfx_ids("gfx003")[0];
    let tile_doc = open_gfx_and_select(&mut h, "gfx003", tile);
    w2_settle_thumbs(&mut h);
    let _ = h.render();

    // One toolbar row: no second-row picture buttons; all toolbar buttons share a y
    // and sit above the grid.
    let buttons: Vec<(String, bevel::Rect)> = h
        .widgets::<bevel::Button<Msg>>()
        .into_iter()
        .filter_map(|button| {
            let caption = h.ui()[button].caption().replace('&', "");
            let rect = h.widget_rect(button)?;
            Some((caption, rect))
        })
        .collect();
    assert!(
        !buttons
            .iter()
            .any(|(caption, _)| caption == "Copy Picture" || caption == "Paste Picture"),
        "picture buttons are gone from the toolbar: {:?}",
        buttons
            .iter()
            .map(|(caption, _)| caption)
            .collect::<Vec<_>>()
    );
    let toolbar_buttons: Vec<bevel::Rect> = [
        "Add Entry\u{2026}",
        "Replace\u{2026}",
        "Remove",
        "Export\u{2026}",
        "Paint\u{2026}",
        "Open Sheet",
    ]
    .iter()
    .map(|caption| {
        buttons
            .iter()
            .find(|(text, _)| text == caption)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("{caption:?} button missing"))
    })
    .collect();
    let first_y = toolbar_buttons[0].y;
    assert!(
        toolbar_buttons.iter().all(|rect| rect.y == first_y),
        "library toolbar is one row: {toolbar_buttons:?}"
    );
    let list = {
        let index = doc_index(&h, &tile_doc);
        h.app().documents[index].gfx.as_ref().unwrap().list
    };
    let list_rect = h.widget_rect(list).expect("graphics grid");
    assert!(
        toolbar_buttons
            .iter()
            .all(|rect| rect.bottom() < list_rect.y),
        "one-row toolbar sits above the grid: buttons {toolbar_buttons:?} list {list_rect:?}"
    );

    // Ctrl+C copies the selected library picture, Ctrl+V pastes one undoably.
    let original = project_snapshot(&h, "gfx003", tile);
    h.focus_widget(list);
    h.press_key(InputKey::Char('c'), command_modifiers());
    let _ = h.render();
    let copied = h
        .clipboard_image()
        .expect("Ctrl+C copied the library picture");
    assert_eq!(
        (copied.width(), copied.height()),
        original_format_size(&h, "gfx003", tile)
    );
    let replacement =
        bevel::Image::from_rgba(4, 3, [10, 20, 30, 255].repeat(12)).expect("replacement picture");
    h.set_clipboard_image(replacement);
    h.press_key(InputKey::Char('v'), command_modifiers());
    let _ = h.render();
    let open_root = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .path
        .to_string_lossy()
        .into_owned();
    let pasted = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gfx_load_image(&NativeFs, &open_root, "gfx003", tile)
        .expect("Ctrl+V pasted the library picture");
    assert_eq!((pasted.width, pasted.height), (4, 3));
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(project_snapshot(&h, "gfx003", tile), original);

    // Right-click offers Copy Picture and Paste Picture with their shortcuts.
    let point = Point::new(list_rect.x + 20, list_rect.y + 20);
    h.right_click(point);
    let _ = h.render();
    let items = h.menu_items_with_shortcuts();
    let captions: Vec<String> = items
        .iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    for expected in ["Copy Picture", "Paste Picture"] {
        let (_, shortcut) = items
            .iter()
            .find(|(caption, _)| caption.replace('&', "") == expected)
            .unwrap_or_else(|| panic!("library context menu has {expected:?}: {captions:?}"));
        assert!(
            shortcut
                .as_deref()
                .is_some_and(|text| text.contains("+C") || text.contains("+V")),
            "{expected} shows its shortcut: {shortcut:?}"
        );
    }
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Help names both keys in Keyboard and Mouse.
    let form = h.app().form;
    h.ui().set_form_size(form, 1024, 768);
    let _ = h.render();
    let help_button = h.app().help_button;
    h.click_widget(help_button);
    let _ = h.render();
    let label_handles: Vec<Handle<Label>> = h
        .widgets::<Label>()
        .into_iter()
        .filter(|label| h.widget_rect(*label).is_some())
        .collect();
    let labels: Vec<String> = label_handles
        .into_iter()
        .map(|label| h.ui()[label].caption().to_owned())
        .collect();
    let copy_key = bevel::Shortcut::command('c').to_string();
    let paste_key = bevel::Shortcut::command('v').to_string();
    assert!(
        labels
            .iter()
            .any(|text| text.contains(&copy_key) && text.contains(&paste_key)),
        "Help > Keyboard and Mouse names copy and paste: {labels:?}"
    );
}

#[test]
fn r4_libraries_add_dialog_children_fit_client_area() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r4-add-dialog-bounds") else {
        eprintln!(
            "skipping r4_libraries_add_dialog_children_fit_client_area: test data is missing"
        );
        return;
    };
    let check = |h: &mut Harness<App>, label: &str| {
        let _ = h.render();
        let _ = h.render();
        let dialog = match h.app().gfx_dialog.as_ref() {
            Some(GfxDialog::Add(dialog)) => dialog,
            _ => panic!("{label}: Add dialog open"),
        };
        let form = dialog.form;
        let client = h.form_client_rect(form).expect("dialog client rect");
        let children = h.ui().form_child_rects(form);
        assert!(!children.is_empty(), "{label}: dialog has children");
        for (name, rect) in &children {
            assert!(
                rect.x >= 0
                    && rect.y >= 0
                    && rect.right() <= client.width
                    && rect.bottom() <= client.height,
                "{label}: {name:?} is outside the client {client:?}: {rect:?}"
            );
        }
    };
    let libraries = [
        ("gfx003", project.gfx_ids("gfx003")[0]),
        ("gfx021", 1),
        ("gfx008", 0),
    ];
    for (file, entry) in libraries {
        let _ = open_gfx_and_select(&mut h, file, entry);
        let doc = DocKey::Gfx(file.to_owned());
        h.send(Msg::Gfx(GfxMsg::DocResourceAction {
            doc: doc.clone(),
            action: GfxResourceAction::Add,
        }));
        for source in [GfxAddSource::Blank, GfxAddSource::Copy, GfxAddSource::Files] {
            if source != GfxAddSource::Blank {
                h.send(Msg::Gfx(GfxMsg::AddSource(source)));
            }
            check(&mut h, &format!("{file} {source:?}"));
        }
        h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
        let _ = h.render();
    }
    h.ui().set_font(large_font());
    let _ = h.render();
    for (file, entry) in libraries {
        let _ = open_gfx_and_select(&mut h, file, entry);
        h.send(Msg::Gfx(GfxMsg::DocResourceAction {
            doc: DocKey::Gfx(file.to_owned()),
            action: GfxResourceAction::Add,
        }));
        for source in [GfxAddSource::Blank, GfxAddSource::Copy, GfxAddSource::Files] {
            if source != GfxAddSource::Blank {
                h.send(Msg::Gfx(GfxMsg::AddSource(source)));
            }
            check(&mut h, &format!("{file} {source:?} with the large font"));
        }
        h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
        let _ = h.render();
    }
}

#[test]
fn r4_libraries_add_dialog_start_from_sections_slots_and_drag_swap() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("r4-add-sections") else {
        eprintln!(
            "skipping r4_libraries_add_dialog_start_from_sections_slots_and_drag_swap: test data is missing"
        );
        return;
    };
    let _ = open_gfx_and_select(&mut h, "gfx021", 7);
    let doc = DocKey::Gfx("gfx021".to_owned());
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    let (
        form,
        blank_radio,
        copy_radio,
        files_radio,
        source,
        width_spin,
        copy_info,
        blank_summary,
        template_label,
        warnings_label,
        ok,
    ) = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        assert_eq!(dialog.source, GfxAddSource::Blank);
        (
            dialog.form,
            dialog.blank_radio,
            dialog.copy_radio,
            dialog.files_radio,
            dialog.source,
            dialog.width_spin,
            dialog.copy_info_label,
            dialog.blank_summary_label,
            dialog.template_label.expect("template label"),
            dialog.warnings_label,
            dialog.ok,
        )
    };
    assert_eq!(source, GfxAddSource::Blank, "Add Entry starts on Blank");
    assert!(h.ui()[blank_radio].is_checked());
    assert!(h.ui()[blank_radio].is_enabled());
    assert!(h.ui()[copy_radio].is_enabled());
    assert!(
        h.ui()[copy_radio]
            .caption()
            .replace('&', "")
            .contains("Copy of Goat"),
        "copy radio names the selected entry: {:?}",
        h.ui()[copy_radio].caption()
    );
    assert!(h.ui()[files_radio].is_enabled());
    assert!(h.ui()[width_spin].is_visible());
    assert!(!h.ui()[copy_info].is_visible());
    assert!(!h.ui()[template_label].is_visible());
    assert!(!h.ui()[warnings_label].is_visible());
    let client_blank = h.form_client_rect(form).expect("client rect");
    // One Add button and Cancel, no third/fourth finish button.
    let finish_buttons: Vec<String> = {
        let handles: Vec<Handle<Button<Msg>>> = h.widgets::<Button<Msg>>();
        let handles: Vec<Handle<Button<Msg>>> = handles
            .into_iter()
            .filter(|button| h.ui().form_of(*button) == Some(form))
            .collect();
        handles
            .into_iter()
            .map(|button| h.ui()[button].caption().replace('&', ""))
            .collect()
    };
    assert!(finish_buttons.iter().any(|text| text == "Add"));
    assert!(finish_buttons.iter().any(|text| text == "Cancel"));
    assert!(
        !finish_buttons
            .iter()
            .any(|text| text == "Blank" || text == "Copy of Selected" || text == "Add Entry"),
        "only one finishing button and Cancel: {finish_buttons:?}"
    );

    // Blank size is the size it uses, and its summary has the same single size.
    h.send(Msg::Gfx(GfxMsg::AddSizeChanged {
        width: Some(36),
        height: Some(36),
    }));
    let _ = h.render();
    let blank_caption = h
        .ui()
        .get(blank_summary)
        .expect("blank summary")
        .caption()
        .to_owned();
    assert!(
        blank_caption.contains("36 \u{00d7} 36") && !blank_caption.contains("23"),
        "blank summary uses the chosen size: {blank_caption:?}"
    );
    assert!(h.ui()[ok].is_enabled(), "blank sheet can be added");

    // Switching to Picture files hides Blank and shows the file controls and slots.
    h.send(Msg::Gfx(GfxMsg::AddSource(GfxAddSource::Files)));
    let _ = h.render();
    let client_files = h.form_client_rect(form).expect("files client rect");
    assert!(h.ui()[files_radio].is_checked());
    assert!(!h.ui()[blank_radio].is_checked());
    assert!(!h.ui()[width_spin].is_visible());
    assert!(h.ui()[template_label].is_visible());
    assert!(h.ui()[warnings_label].is_visible());
    assert!(
        client_files.height > client_blank.height + 100,
        "the window grows for the picture files part: blank {client_blank:?}, files {client_files:?}"
    );
    assert!(!h.ui()[ok].is_enabled(), "Files needs pictures first");
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
    let _ = h.render();

    // The sheet header follows the picture size actually used, not the blank size.
    let dir = temp.path.join("frames-36");
    fs::create_dir_all(&dir).expect("create frames folder");
    let mut files = Vec::new();
    for index in 0..18 {
        let path = dir.join(format!("gfx021-7-frame{:02}.png", index + 1));
        let color = match index {
            1 | 3 => [0u8, 0, 0, 255],
            _ => [40 + index as u8 * 6, 90, 160, 255],
        };
        fs::write(&path, make_png(36, 36, |_, _| color)).expect("write frame PNG");
        files.push(DroppedFile::from_path(path));
    }
    h.send(Msg::Gfx(GfxMsg::DocFilesDropped {
        doc: doc.clone(),
        item: None,
        files,
    }));
    let _ = h.render();
    let (slot_views, slot_labels, slot_up, slot_down, template_head, ok) = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog files");
        };
        assert_eq!(dialog.source, GfxAddSource::Files);
        assert_eq!(
            dialog
                .sheet_slot_assignments
                .iter()
                .filter(|s| s.is_some())
                .count(),
            18
        );
        (
            dialog.sheet_slot_views.clone(),
            dialog.sheet_slot_file_labels.clone(),
            dialog.sheet_slot_up.clone(),
            dialog.sheet_slot_down.clone(),
            dialog.template_label.expect("template label"),
            dialog.ok,
        )
    };
    let used_caption = h.ui()[template_head].caption().to_owned();
    assert!(
        used_caption.contains("36 \u{00d7} 36"),
        "picture header shows the size used: {used_caption:?}"
    );
    assert!(h.ui()[ok].is_enabled(), "all frames ready");
    // Empty see-through frames are named, blank previews, not silent gaps.
    for (slot, expected_empty) in [(1usize, true), (3, true), (0, false), (2, false)] {
        let caption = h.ui()[slot_labels[slot]].caption().to_owned();
        if expected_empty {
            assert_eq!(caption, "empty picture", "slot {} is empty", slot + 1);
            assert!(h.ui()[slot_views[slot]].image().is_none());
        } else {
            assert_ne!(caption, "empty picture");
            assert!(h.ui()[slot_views[slot]].image().is_some());
        }
    }
    // Rows are about 28 px, so more than five slots fit in the slot list.
    let first = h.widget_rect(slot_views[0]).expect("slot 1 preview");
    let second = h.widget_rect(slot_views[1]).expect("slot 2 preview");
    let pitch = second.y - first.y;
    assert!(
        (24..=32).contains(&pitch),
        "slot rows are about 28 px, not 44: pitch {pitch}"
    );
    // Up/Down still move one slot; dragging a picture swaps with the target slot.
    assert!(!h.ui()[slot_up[0]].is_enabled());
    assert!(h.ui()[slot_up[2]].is_enabled());
    assert!(h.ui()[slot_down[0]].is_enabled());
    let before: Vec<Option<usize>> = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            unreachable!()
        };
        dialog
            .sheet_slot_assignments
            .iter()
            .map(|slot| slot.as_ref().map(|slot| slot.file_index))
            .collect()
    };
    let start = h.widget_rect(slot_views[0]).expect("slot 1 preview");
    let start_point = Point::new(start.x + start.width / 2, start.y + start.height / 2);
    h.pointer_move(start_point);
    h.mouse_button(bevel::MouseButton::Left, true);
    h.pointer_move(Point::new(start_point.x, start_point.y + pitch * 2));
    h.mouse_button(bevel::MouseButton::Left, false);
    let _ = h.render();
    {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            unreachable!()
        };
        let after: Vec<Option<usize>> = dialog
            .sheet_slot_assignments
            .iter()
            .map(|slot| slot.as_ref().map(|slot| slot.file_index))
            .collect();
        assert_eq!(after[0], before[2], "dragging slot 1 to slot 3 swaps them");
        assert_eq!(after[2], before[0], "the target slot's picture moves back");
    }
    h.send(Msg::Gfx(GfxMsg::AddSlotMove { slot: 0, delta: 1 }));
    let _ = h.render();
    {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            unreachable!()
        };
        assert_eq!(
            dialog.sheet_slot_assignments[1]
                .as_ref()
                .map(|slot| slot.file_index),
            before[2],
            "Up/Down still move one slot"
        );
    }
    // Adding uses the 36 x 36 size shown in the picture header.
    let new_entry = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            unreachable!()
        };
        dialog.entry_id
    };
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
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
            new_entry,
            &open.project.gfx_ids("gfx021"),
            &|resource| {
                open.project
                    .gfx_load_image(&NativeFs, &open_root, "gfx021", resource)
                    .ok()
                    .map(|image| (image.width, image.height))
            },
        )
    };
    assert_eq!(new_frames.len(), 18);
    assert!(
        new_frames
            .iter()
            .all(|frame| (frame.rect.width, frame.rect.height) == (36, 36)),
        "the added frames use 36 x 36, the size the dialog showed"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Dropping files starts the Add dialog on Picture files.
    let _ = open_gfx_and_select(&mut h, "gfx003", project.gfx_ids("gfx003")[0]);
    let tile_doc = DocKey::Gfx("gfx003".to_owned());
    let drop_png = temp.path.join("tile-drop.png");
    fs::write(&drop_png, make_png(5, 4, |_, _| [20, 30, 40, 255])).expect("write PNG");
    let list = {
        let index = doc_index(&h, &tile_doc);
        h.app().documents[index].gfx.as_ref().unwrap().list
    };
    let rect = h.widget_rect(list).expect("grid visible");
    h.send(Msg::Gfx(GfxMsg::DocFilesDropped {
        doc: tile_doc.clone(),
        item: None,
        files: vec![DroppedFile::from_path(drop_png)],
    }));
    let _ = h.render();
    {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("drop Add dialog");
        };
        assert_eq!(dialog.source, GfxAddSource::Files);
        let (blank_radio, files_radio) = (dialog.blank_radio, dialog.files_radio);
        assert!(!h.ui()[blank_radio].is_checked());
        assert!(h.ui()[files_radio].is_checked());
    }
    let _ = rect;
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
    let _ = h.render();

    // With nothing selected, Copy is greyed out.
    let _ = open_gfx_and_select(&mut h, "gfx003", project.gfx_ids("gfx003")[1]);
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: tile_doc,
        row: usize::MAX,
    }));
    let _ = h.render();
    let lib_doc = DocKey::Gfx("gfx003".to_owned());
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: lib_doc,
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog with no selection");
        };
        let copy_radio = dialog.copy_radio;
        let form = dialog.form;
        let _ = form;
        assert!(
            !h.ui()[copy_radio].is_enabled(),
            "Copy is grayed when nothing is selected"
        );
    }
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
    let _ = h.render();
}
