use super::harness::*;

use bevel::{DroppedFile, ModalResult};
use eostudio_core::edit::GfxSnapshot;
use eostudio_egf::bitmap::{BitmapFormat, Rgba8Image, encode_dib};
use eostudio_egf::png::encode_png;

use crate::dialogs::{self, GfxDialog};
use crate::gfx_doc;
use crate::msg::GfxResourceAction;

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

fn focus_tree_and_undo(h: &mut Harness<App>) {
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
}

fn focus_tree_and_redo(h: &mut Harness<App>) {
    let tree = h.app().project_tree;
    h.focus_widget(tree);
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

    // Multi-frame Add dialog on Effects (three layer slots).
    open_gfx_and_select(&mut h, "gfx024", existing);
    let doc = DocKey::Gfx("gfx024".to_owned());
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Add,
    }));
    let _ = h.render();
    let (default_id, slot_names, slot_count) = match h.app().gfx_dialog.as_ref() {
        Some(GfxDialog::Add(dialog)) => (
            dialog.entry_id,
            dialog
                .slots
                .iter()
                .map(|slot| slot.name.clone())
                .collect::<Vec<_>>(),
            dialog.slots.len(),
        ),
        _ => panic!("Add dialog opens"),
    };
    assert_eq!(default_id, next_free, "Add defaults to the next free id");
    assert_eq!(
        slot_names,
        vec!["Base layer", "Blend layer", "Solid layer"],
        "multi-frame slots are named"
    );
    assert_eq!(slot_count, 3);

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

    // A chosen free id is accepted and updates the frame resource labels.
    h.send(Msg::Gfx(GfxMsg::AddIdChanged(chosen.to_string())));
    let _ = h.render();
    let slot_resources: Vec<u32> = {
        let (valid, ok, slots) = match h.app().gfx_dialog.as_ref() {
            Some(GfxDialog::Add(dialog)) => (dialog.id_valid, dialog.ok, dialog.slots.clone()),
            _ => panic!("Add dialog"),
        };
        assert!(valid);
        assert!(!h.ui()[ok].is_enabled(), "no files chosen yet");
        slots.iter().map(|slot| slot.resource).collect()
    };
    assert_eq!(
        slot_resources,
        gfx_lib::entry_resources("gfx024", chosen),
        "chosen id maps to that sheet's frame resources"
    );

    let add_dir = temp.path.join("add-pngs");
    fs::create_dir_all(&add_dir).expect("create add png dir");
    let files: Vec<PathBuf> = (0..3)
        .map(|index| {
            let path = add_dir.join(format!("layer{index}.png"));
            let color = match index {
                0 => [200, 20, 20, 255],
                1 => [20, 200, 20, 255],
                _ => [20, 20, 200, 255],
            };
            fs::write(&path, make_png(6, 5, |_, _| color)).expect("write slot PNG");
            path
        })
        .collect();
    for (slot, path) in files.iter().enumerate() {
        h.send(Msg::Gfx(GfxMsg::AddBrowseSlot(slot)));
        let _ = h.render();
        assert!(
            h.app().gfx_file_dialog.is_some(),
            "Browse opens bevel's file dialog for slot {slot}"
        );
        h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
            bevel::FileDialogResult::Open {
                path: path.to_string_lossy().into_owned(),
                filter: 0,
                read_only: false,
            },
        )));
        let _ = h.render();
        assert!(h.app().gfx_file_dialog.is_none());
    }
    {
        let (ok, all_prepared) = match h.app().gfx_dialog.as_ref() {
            Some(GfxDialog::Add(dialog)) => {
                (dialog.ok, dialog.prepared.iter().all(Option::is_some))
            }
            _ => panic!("Add dialog"),
        };
        assert!(h.ui()[ok].is_enabled(), "all slots chosen enables Add");
        assert!(all_prepared);
    }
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
    assert!(
        h.app()
            .project_undo
            .undo_command()
            .is_some_and(|command| command.label().contains("Add gfx024")),
        "Add is one project undo step"
    );
    let mut after = Vec::new();
    for (index, resource) in slot_resources.iter().enumerate() {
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
        assert_eq!((image.width, image.height), (6, 5));
        let expected = match index {
            0 => [200, 20, 20, 255],
            1 => [20, 200, 20, 255],
            _ => [20, 20, 200, 255],
        };
        assert_eq!(&image.pixels[..4], &expected);
        after.push(project_snapshot(&h, "gfx024", *resource));
    }
    assert!(
        h.app()
            .bitmaps
            .as_ref()
            .unwrap()
            .size(BitmapRef::new(24, slot_resources[0]))
            == Some((6, 5)),
        "render bitmap source sees the unsaved addition"
    );

    focus_tree_and_undo(&mut h);
    for resource in &slot_resources {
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
    focus_tree_and_redo(&mut h);
    for (resource, expected) in slot_resources.iter().zip(after.iter()) {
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
                .any(|w| w.contains("Key colour used as real colour"))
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
        "semi-transparent pixel converted to the black colour key"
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
    let (entry, id_edit, id_warning) = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Add dialog");
        };
        assert_eq!(dialog.entry_id, next);
        (dialog.entry_id, dialog.id_edit, dialog.id_warning)
    };
    assert_eq!(entry, next);
    {
        let ui = h.ui();
        assert_eq!(ui[id_edit].text(), next.to_string());
        let warning = ui[id_warning].caption().to_owned();
        assert_eq!(
            warning,
            format!("Entry #{next} is available (3 slots)."),
            "availability text matches the id box and uses plural slots"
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
            format!("Entry #{chosen} is available (3 slots).")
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
        format!("Entry #{next_icon} is available (1 slot).")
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
            format!("Entries #{start}-#{} are available (2 entries).", start + 1)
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

    // Multi-resource library: dropped files fill the frame slots in sorted name order.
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
    let slots = dialogs::gfx_entry_slots("gfx024", effect_start);
    assert_eq!(slots.len(), 3);
    let z_png = temp.path.join("z-red.png");
    let a_png = temp.path.join("a-green.png");
    let m_png = temp.path.join("m-blue.png");
    fs::write(&z_png, make_png(6, 5, |_, _| [220, 20, 20, 255])).expect("write z PNG");
    fs::write(&a_png, make_png(6, 5, |_, _| [20, 220, 20, 255])).expect("write a PNG");
    fs::write(&m_png, make_png(6, 5, |_, _| [20, 20, 220, 255])).expect("write m PNG");
    assert!(h.files_dropped(
        effect_empty,
        vec![
            DroppedFile::from_path(z_png),
            DroppedFile::from_path(a_png),
            DroppedFile::from_path(m_png),
        ]
    ));
    let _ = h.render();
    let id_warning = {
        let Some(GfxDialog::Add(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("multi-frame drop opens the Add dialog");
        };
        assert!(!dialog.multi_entry);
        assert_eq!(dialog.entry_id, effect_start);
        assert_eq!(dialog.slots.len(), 3);
        assert_eq!(
            dialog
                .slots
                .iter()
                .map(|slot| slot.resource)
                .collect::<Vec<_>>(),
            slots.iter().map(|slot| slot.resource).collect::<Vec<_>>()
        );
        assert_eq!(dialog.slots[0].name, "Base layer");
        assert_eq!(
            dialog.files[0].as_ref().unwrap().file_name().unwrap(),
            "a-green.png"
        );
        assert_eq!(
            dialog.files[1].as_ref().unwrap().file_name().unwrap(),
            "m-blue.png"
        );
        assert_eq!(
            dialog.files[2].as_ref().unwrap().file_name().unwrap(),
            "z-red.png"
        );
        dialog.id_warning
    };
    assert_eq!(
        h.ui()[id_warning].caption(),
        format!("Entry #{effect_start} is available (3 slots).")
    );
    assert_labels_render_no_literal_ampersand(&h, "multi-frame Add dialog");
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    let _ = h.render();
    let effect_snapshots: Vec<GfxSnapshot> = slots
        .iter()
        .map(|slot| project_snapshot(&h, "gfx024", slot.resource))
        .collect();
    {
        let open = h.app().open.as_ref().unwrap();
        let root = open.path.to_string_lossy().into_owned();
        let expected = [[20, 220, 20, 255], [20, 20, 220, 255], [220, 20, 20, 255]];
        for (index, expected) in expected.iter().enumerate() {
            let image = open
                .project
                .gfx_load_image(&NativeFs, &root, "gfx024", slots[index].resource)
                .expect("added frame");
            assert_eq!(
                &image.pixels[..4],
                expected,
                "slot {index} follows sorted names"
            );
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
    for (offset, _) in slots.iter().enumerate() {
        assert!(
            h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .gfx_format("gfx024", slots[offset].resource)
                .is_none()
        );
    }
    focus_tree_and_redo(&mut h);
    for (slot, snapshot) in slots.iter().zip(effect_snapshots.iter()) {
        assert_eq!(project_snapshot(&h, "gfx024", slot.resource), *snapshot);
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
