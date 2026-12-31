use super::harness::*;

#[test]
fn f4_graphics_names_picker_documents_previews_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping f4 graphics test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping f4 graphics test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f4-gfx");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }

    // 1. Library default names and sheet counts.
    let project = h.app().open.as_ref().unwrap().project.clone();
    let expected_count = |file: &str| {
        let ids = project.gfx_ids(file);
        let is_sheet = gfx_lib::library_info(file).is_some_and(|info| info.is_sheet_based());
        if is_sheet {
            gfx_lib::group_entries(file, &ids).len()
        } else {
            ids.len()
        }
    };
    let tree = h.app().project_tree;
    let graphics_root = h.ui()[tree].find("table:graphics").expect("Graphics root");
    h.send(Msg::Tree(TreeMsg::Expand(graphics_root)));
    let tree = h.app().project_tree;
    let graphics_root = h.ui()[tree].find("table:graphics").expect("Graphics root");
    let children = h.ui()[tree]
        .children(graphics_root)
        .expect("Graphics children")
        .to_vec();
    let mut caption_for = |file: &str| {
        children
            .iter()
            .find(|node| h.ui()[tree].key(**node) == Some(&format!("gfx:{file}")))
            .and_then(|node| h.ui()[tree].caption(*node))
            .unwrap_or("")
            .to_owned()
    };
    assert_eq!(
        caption_for("gfx015"),
        format!("Male Hats ({} sheets)", expected_count("gfx015"))
    );
    assert_eq!(
        caption_for("gfx021"),
        format!("NPCs ({} sheets)", expected_count("gfx021"))
    );
    assert_eq!(
        caption_for("gfx024"),
        format!("Effects ({} sheets)", expected_count("gfx024"))
    );
    assert_eq!(
        caption_for("gfx003"),
        format!("Map Tiles ({})", expected_count("gfx003"))
    );
    assert_eq!(
        caption_for("gfx025"),
        format!("Spell Icons ({})", expected_count("gfx025"))
    );
    let scratch = review_dir();
    let gfx021_node = h.ui()[tree].find("gfx:gfx021").expect("NPC row");
    h.ui()[tree].set_selected(Some(gfx021_node));
    h.render()
        .save_png(&scratch.join("f4-tree.png"))
        .expect("save f4-tree.png");

    // 2. Rename via the tree context menu, undo/redo, and save persistence.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameGfx,
        node_key: "gfx:gfx015".to_owned(),
    }));
    h.press_key(InputKey::Char('a'), command_modifiers());
    h.type_text("Cool Hats");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(open.project.gfx_display_name("gfx015"), "Cool Hats");
        let tree = h.app().project_tree;
        let caption = h.ui()[tree]
            .find("gfx:gfx015")
            .and_then(|node| h.ui()[tree].caption(node))
            .unwrap_or("")
            .to_owned();
        assert_eq!(
            caption,
            format!("Cool Hats ({} sheets)", expected_count("gfx015"))
        );
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gfx_display_name("gfx015"),
        "Male Hats"
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gfx_display_name("gfx015"),
        "Cool Hats"
    );
    h.press_key(InputKey::Char('s'), command_modifiers());
    let manifest = fs::read_to_string(project_dir.join("eostudio.toml")).expect("read manifest");
    assert!(
        manifest.contains("[gfx.names]\n15 = \"Cool Hats\""),
        "manifest stores the override:\n{manifest}"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    h.press_key(InputKey::Char('s'), command_modifiers());

    // 3. NPC library document: sheets, preview and animation.
    let npc_doc = DocKey::Gfx("gfx021".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    h.paint();
    let buttons = h.widgets::<bevel::Button<crate::msg::Msg>>();
    let mut library_buttons = Vec::new();
    for button in buttons {
        if h.widget_rect(button).is_some() {
            library_buttons.push(h.ui()[button].caption().to_owned());
        }
    }
    for caption in [
        "Add Entry\u{2026}",
        "Replace\u{2026}",
        "Remove",
        "Export\u{2026}",
        "Open Sheet",
    ] {
        assert!(
            library_buttons.iter().any(|shown| shown == caption),
            "graphics library has {caption:?}: {library_buttons:?}"
        );
    }
    let (npc_entries, npc_preview, npc_kind) = {
        let index = doc_index(&h, &npc_doc);
        let gfx = h.app().documents[index].gfx.as_ref().expect("gfx doc");
        (gfx.entries.len(), gfx.preview, gfx.kind)
    };
    assert_eq!(npc_entries, expected_count("gfx021"));
    assert_eq!(npc_kind, crate::gfx_doc::GfxDocKind::Npc);
    assert!(!h.ui()[npc_preview].renderer().scene().sprites.is_empty());
    let npc_frame0 = h.ui()[npc_preview].renderer().scene().clone();
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: npc_doc.clone(),
        row: 1,
    }));
    h.send(Msg::Gfx(GfxMsg::DocFrame {
        doc: npc_doc.clone(),
        since: Duration::from_millis(240),
    }));
    let npc_frame1 = h.ui()[npc_preview].renderer().scene().clone();
    assert_ne!(npc_frame0, npc_frame1, "NPC preview animates walk frames");
    // Select a populated row for the screenshot.
    let selected_npc_row = (0..npc_entries)
        .find(|row| {
            let probe = DocKey::Gfx("gfx021".to_owned());
            let index = doc_index(&h, &probe);
            let gfx = h.app().documents[index].gfx.as_ref().unwrap();
            gfx.entries[*row]
                .primary_resource("gfx021")
                .is_some_and(|resource| {
                    h.app()
                        .bitmaps
                        .as_ref()
                        .unwrap()
                        .size(BitmapRef::new(21, resource))
                        .is_some()
                })
        })
        .unwrap_or(0);
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: npc_doc.clone(),
        row: selected_npc_row,
    }));
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: npc_doc.clone(),
        row: 0,
    }));
    h.render()
        .save_png(&scratch.join("f4-gfx-npcs.png"))
        .expect("save f4-gfx-npcs.png");

    // Resource-level export of a multi-resource entry writes every bitmap to a folder.
    let export_dir = temp.path.join("exported");
    fs::create_dir_all(&export_dir).expect("create export folder");
    let exported_resource = {
        let index = doc_index(&h, &npc_doc);
        let gfx = h.app().documents[index].gfx.as_ref().unwrap();
        let entry = &gfx.entries[gfx.selected.unwrap()];
        entry.primary_resource("gfx021").unwrap()
    };
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: npc_doc.clone(),
        action: crate::msg::GfxResourceAction::Export,
    }));
    h.send(Msg::Gfx(GfxMsg::DialogResult(bevel::ModalResult::Ok)));
    assert!(
        h.app().gfx_folder_dialog.is_some(),
        "Export opens a folder picker"
    );
    h.send(Msg::Gfx(GfxMsg::GfxFolderDialogResult(
        bevel::FolderDialogResult::Folder {
            path: export_dir.to_string_lossy().into_owned(),
        },
    )));
    assert!(
        export_dir
            .join(format!("gfx021-{exported_resource}.png"))
            .exists(),
        "Export PNG writes the bitmap files"
    );

    // 4. Hat library document: paperdoll preview on the male character.
    let hat_doc = DocKey::Gfx("gfx015".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(hat_doc.clone())));
    h.paint();
    let (hat_entries, hat_preview, hat_kind) = {
        let index = doc_index(&h, &hat_doc);
        let gfx = h.app().documents[index].gfx.as_ref().expect("gfx doc");
        (gfx.entries.len(), gfx.preview, gfx.kind)
    };
    assert_eq!(hat_entries, expected_count("gfx015"));
    assert_eq!(
        hat_kind,
        crate::gfx_doc::GfxDocKind::Paperdoll(gfx_lib::SheetKind::Hat)
    );
    assert!(!h.ui()[hat_preview].renderer().scene().sprites.is_empty());
    h.render()
        .save_png(&scratch.join("f4-gfx-hats.png"))
        .expect("save f4-gfx-hats.png");

    // 5. Smart graphic picker on an item graphic field.
    let item_key = project
        .tables
        .get("items")
        .and_then(|items| items.keys().next().cloned())
        .expect("an item");
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.paint();
    let (picker_button, old_graphic, graphic_path, item_scroll) = {
        let index = doc_index(&h, &item_doc);
        let editor = h.app().documents[index].editor.as_ref().expect("editor");
        let path = FieldPath::new("graphic_id");
        let button = *editor
            .gfx_picker_buttons
            .get(&path)
            .expect("graphic picker button");
        let record = h.app().open.as_ref().unwrap().project.tables["items"][&item_key].clone();
        let old = match record.get("graphic_id") {
            Some(Value::Int(value)) => *value,
            _ => 0,
        };
        (button, old, path, editor.scroll)
    };
    crate::editor::record::focus_and_reveal(h.ui(), item_scroll, picker_button);
    h.paint();
    h.click_widget(picker_button);
    assert!(
        h.app().gfx_picker.is_some(),
        "picker opens from the ... button"
    );
    h.render()
        .save_png(&scratch.join("f4-picker.png"))
        .expect("save f4-picker.png");
    let item_ids = project.gfx_ids("gfx023");
    let pick_value = gfx_lib::group_entries("gfx023", &item_ids)
        .into_iter()
        .map(|entry| entry.id)
        .find(|value| i64::from(*value) != old_graphic)
        .expect("another item graphic id");
    h.send(Msg::Gfx(GfxMsg::PickerFilter(pick_value.to_string())));
    h.send(Msg::Gfx(GfxMsg::PickerSelect(0)));
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Ok)));
    {
        let open = h.app().open.as_ref().unwrap();
        let target = RecordRef::new("items", item_key.clone());
        assert_eq!(
            edit::value_at(&open.project, &target, &graphic_path).unwrap(),
            Value::Int(i64::from(pick_value))
        );
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    {
        let open = h.app().open.as_ref().unwrap();
        let target = RecordRef::new("items", item_key.clone());
        assert_eq!(
            edit::value_at(&open.project, &target, &graphic_path).unwrap(),
            Value::Int(old_graphic)
        );
    }

    // 6. Item preview: inventory grid cells match the item size and the iso
    // ground scene is present.
    let sized_item = project
        .tables
        .get("items")
        .and_then(|items| {
            items.iter().find_map(|(key, record)| {
                let size = record.get("size").and_then(|value| match value {
                    Value::Enum(variant) => project
                        .schema("items")
                        .and_then(|schema| schema.fields.iter().find(|f| f.name == "size"))
                        .and_then(|field| match &field.ty {
                            eostudio_core::schema::FieldType::Enum { name } => {
                                project.schema("items").and_then(|s| s.enum_def(name))
                            }
                            _ => None,
                        })
                        .and_then(|definition| definition.values.get(variant))
                        .copied(),
                    Value::Int(value) => Some(*value),
                    _ => None,
                })?;
                (size > 0 && (0..=7).contains(&size)).then_some((key.clone(), size as u8))
            })
        })
        .unwrap_or_else(|| (item_key.clone(), 0));
    let sized_doc = DocKey::Record {
        table: "items".to_owned(),
        key: sized_item.0.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(sized_doc.clone())));
    h.paint();
    let (size, icon_viewport, ground_viewport, item_graphic) = {
        let index = doc_index(&h, &sized_doc);
        let editor = h.app().documents[index].editor.as_ref().expect("editor");
        let RecordPreview::Item(item) = editor.preview.as_ref().expect("item preview") else {
            panic!("item preview");
        };
        (
            item.state.borrow().size,
            item.icon_viewport,
            item.ground_viewport,
            item.state.borrow().graphic,
        )
    };
    assert_eq!(size as i64, sized_item.1 as i64);
    let (cols, rows) = eostudio_core::gfx_ids::item_grid_span(size);
    let inventory_scene = h.ui()[icon_viewport].renderer().scene().clone();
    let expected_highlights = usize::from(cols) * usize::from(rows);
    let highlight_count = inventory_scene
        .sprites
        .iter()
        .filter(|sprite| sprite.src == BitmapRef::new(2, 127))
        .count();
    if inventory_scene
        .sprites
        .iter()
        .any(|sprite| sprite.src == BitmapRef::new(2, 144))
    {
        assert_eq!(
            highlight_count, expected_highlights,
            "inventory grid cells for size {size} span {cols}x{rows}"
        );
    }
    if let Some((icon, _)) = eostudio_render::effects::inventory_icon(item_graphic) {
        let icon_sprite = inventory_scene
            .sprites
            .iter()
            .find(|sprite| sprite.src == icon)
            .expect("inventory icon sprite");
        assert_eq!(icon_sprite.dst, (12, 9));
    }
    let ground_scene = h.ui()[ground_viewport].renderer().scene().clone();
    assert!(!ground_scene.lines.is_empty(), "iso grid lines present");
    assert!(
        ground_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == 3 && sprite.src.id >= 101),
        "real ground tile present"
    );
    assert!(
        !ground_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == BitmapRef::new(3, 100)),
        "the pillow resource is not a ground tile"
    );
    h.render()
        .save_png(&scratch.join("f4-item-preview.png"))
        .expect("save f4-item-preview.png");

    // 7. Tree tooltip: selected record's key details appear as a text tooltip
    // (bevel tooltips are text-only and TreeView has no per-node hint).
    let tree = h.app().project_tree;
    let items_root = h.ui()[tree].find("table:items").expect("Items root");
    h.send(Msg::Tree(TreeMsg::Expand(items_root)));
    let tree = h.app().project_tree;
    let items_root = h.ui()[tree].find("table:items").expect("Items root");
    let first_item = h.ui()[tree]
        .children(items_root)
        .and_then(|children| children.first().copied())
        .expect("first item row");
    h.ui()[tree].set_selected(Some(first_item));
    h.send(Msg::Tree(TreeMsg::Selected(Some(first_item))));
    if let Some(rect) = h.widget_rect(h.app().project_tree) {
        // Interface is the first root section, so Items' first child sits one
        // row further down than in the old tree.
        h.pointer_move(Point::new(rect.x + 30, rect.y + 50));
        h.run_timers_after(Duration::from_millis(700));
    }
    assert!(
        h.ui().tooltip_text().is_some(),
        "tree shows the selected record's tooltip details"
    );
    h.render()
        .save_png(&scratch.join("f4-tooltip.png"))
        .expect("save f4-tooltip.png");
}

#[test]
fn m46_g1_picker_grid_animation_iso_spell_interface_and_screenshots() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("m46-g1-a") else {
        eprintln!("skipping M4.6 G1 test: test data is missing");
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");

    // 1. Picker preselection: current value selected, visible and centred
    // before the dialog is first shown.
    let (item_key, item_graphic) = project
        .tables
        .get("items")
        .and_then(|items| {
            items
                .iter()
                .find_map(|(key, record)| match record.get("graphic_id") {
                    Some(Value::Int(graphic)) if *graphic > 300 => Some((key.clone(), *graphic)),
                    _ => None,
                })
        })
        .expect("an item with graphic > 300");
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.paint();
    let (picker_button, item_scroll) = {
        let index = doc_index(&h, &item_doc);
        let editor = h.app().documents[index]
            .editor
            .as_ref()
            .expect("item editor");
        (
            *editor
                .gfx_picker_buttons
                .get(&FieldPath::new("graphic_id"))
                .expect("graphic picker button"),
            editor.scroll,
        )
    };
    crate::editor::record::focus_and_reveal(h.ui(), item_scroll, picker_button);
    h.paint();
    h.click_widget(picker_button);
    h.paint();
    let picker_list = h.app().gfx_picker.as_ref().expect("picker open").list;
    let picker_entries = gfx_lib::group_entries("gfx023", &project.gfx_ids("gfx023"));
    let expected_row = picker_entries
        .iter()
        .position(|entry| i64::from(entry.id) == item_graphic)
        .expect("current graphic in library");
    assert_eq!(
        h.ui()[picker_list].selected(),
        Some(expected_row),
        "picker highlights the field's current graphic"
    );
    assert!(
        h.ui()[picker_list]
            .item(expected_row)
            .caption()
            .starts_with(&format!("#{item_graphic}")),
        "selected picker cell is #{item_graphic}"
    );
    let picker_rect = h.widget_rect(picker_list).expect("picker list visible");
    let (cols, page, _bands) = crate::gfx_doc::icon_grid_geometry(
        h.ui(),
        picker_rect.width,
        picker_rect.height,
        picker_entries.len(),
    );
    let top = h.ui()[picker_list].top_row();
    let band = expected_row / cols.max(1);
    assert!(
        band >= top && band < top + page,
        "selected band {band} lies in visible bands {top}..{}",
        top + page
    );
    assert!(
        band <= top + page / 2 + 1,
        "selected cell is centered (band {band}, top {top}, page {page})"
    );
    assert!(
        h.has_focus(h.app().gfx_picker.as_ref().expect("picker").filter_edit),
        "the filter box takes the initial keyboard focus so typing filters"
    );
    save_app_screenshot(&mut h, "m46-g1-picker-preselect.png");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    h.paint();
    assert!(
        h.app().gfx_picker.is_none(),
        "Enter activates the focused grid selection and closes with OK"
    );

    // 2 & 3. Female Armor: animation action stays selected across many frames
    // and the preview is anchored on the iso stage.
    let armor_doc = DocKey::Gfx("gfx014".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(armor_doc.clone())));
    h.paint();
    let (armor_preview, armor_combo, armor_ground_id) = {
        let gfx = h.app().documents[doc_index(&h, &armor_doc)]
            .gfx
            .as_ref()
            .expect("armor document");
        assert_eq!(
            gfx.kind,
            crate::gfx_doc::GfxDocKind::Paperdoll(gfx_lib::SheetKind::Armor)
        );
        (gfx.preview, gfx.action_combo, gfx.iso_ground.map(|b| b.id))
    };
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: armor_doc.clone(),
        row: 1,
    }));
    for tick in 0..40 {
        h.send(Msg::Gfx(GfxMsg::DocFrame {
            doc: armor_doc.clone(),
            since: Duration::from_millis(120),
        }));
        let action = h.app().documents[doc_index(&h, &armor_doc)]
            .gfx
            .as_ref()
            .unwrap()
            .character_action;
        assert_eq!(
            action,
            eostudio_render::CharacterAction::Walk,
            "animation tick {tick} keeps the chosen action"
        );
        assert_eq!(
            h.ui()[armor_combo].selected(),
            Some(1),
            "animation tick {tick} keeps Walk selected"
        );
    }
    {
        let gfx = h.app().documents[doc_index(&h, &armor_doc)]
            .gfx
            .as_ref()
            .unwrap();
        let entry_id = gfx.entries[gfx.selected.expect("selected entry")].id;
        let frame = (gfx.clock.animate_passes() % 4) as u8;
        let expected = crate::gfx_preview::paperdoll_scene(
            &source,
            gfx.iso_ground,
            &gfx.file,
            gfx_lib::SheetKind::Armor,
            entry_id,
            gfx.direction,
            gfx.character_action,
            frame,
        );
        assert_eq!(
            h.ui()[armor_preview].renderer().scene(),
            &expected,
            "rendered preview is the Walk equipment scene"
        );
    }
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: armor_doc.clone(),
        row: 2,
    }));
    let armor_scene = h.ui()[armor_preview].renderer().scene().clone();
    let ground = crate::iso_stage::ground_tile(&project, &source).expect("real ground tile");
    assert_ne!(ground.id, crate::iso_stage::PILLOW_RESOURCE);
    assert_eq!(
        source.size(ground),
        Some(crate::iso_stage::GROUND_TILE_SIZE)
    );
    assert_eq!(armor_ground_id, Some(ground.id));
    assert!(!armor_scene.lines.is_empty(), "iso grid lines present");
    assert!(
        armor_scene.sprites.iter().any(|sprite| {
            sprite.src == ground && sprite.dst == crate::iso_stage::stage_anchor(220, 200)
        }),
        "real ground tile sits on the center tile"
    );
    assert_iso_fills_view(&armor_scene, &source, 220, 200, "Female Armor");
    assert_character_on_centre_tile(
        &armor_scene,
        &source,
        Some(ground),
        220,
        200,
        CentreTileAnchor::Feet,
        "Female Armor",
    );
    save_app_screenshot(&mut h, "m46-g1-female-armor.png");

    // NPC sheet: iso backdrop, anchored NPC and stable action selection.
    let npc_doc = DocKey::Gfx("gfx021".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    h.paint();
    let (npc_list, npc_preview, npc_combo) = {
        let gfx = h.app().documents[doc_index(&h, &npc_doc)]
            .gfx
            .as_ref()
            .expect("npc document");
        (gfx.list, gfx.preview, gfx.action_combo)
    };
    // 5. Grid scroll: selecting a visible cell does not scroll; keyboard
    // navigation scrolls only as far as needed.
    let npc_count = h.app().documents[doc_index(&h, &npc_doc)]
        .gfx
        .as_ref()
        .unwrap()
        .visible
        .len();
    let list_rect = h.widget_rect(npc_list).expect("npc grid visible");
    h.wheel_notches(
        Point::new(
            list_rect.x + list_rect.width / 2,
            list_rect.y + list_rect.height / 2,
        ),
        -5.0,
    );
    h.paint();
    let scrolled_top = h.ui()[npc_list].top_row();
    assert!(scrolled_top > 0, "wheel scrolled the grid");
    let (cols, page, bands) =
        crate::gfx_doc::icon_grid_geometry(h.ui(), list_rect.width, list_rect.height, npc_count);
    assert!(
        scrolled_top < bands.saturating_sub(page),
        "grid has room to scroll one more band"
    );
    let click_point = Point::new(list_rect.x + 10, list_rect.y + 10);
    h.click(click_point);
    h.paint();
    assert_eq!(
        h.ui()[npc_list].top_row(),
        scrolled_top,
        "clicking a visible cell must not scroll the grid"
    );
    assert_eq!(
        h.ui()[npc_list].selected(),
        Some(scrolled_top * cols),
        "the clicked cell is in the top visible band"
    );
    let _ = cols;
    for step in 0..page.saturating_sub(1) {
        h.press_key(InputKey::Down, Modifiers::NONE);
        h.paint();
        assert_eq!(
            h.ui()[npc_list].top_row(),
            scrolled_top,
            "Down step {step} stays within the visible bands"
        );
    }
    let mut extra = 0;
    while h.ui()[npc_list].top_row() == scrolled_top && extra < 4 {
        h.press_key(InputKey::Down, Modifiers::NONE);
        h.paint();
        extra += 1;
    }
    assert_eq!(
        h.ui()[npc_list].top_row(),
        scrolled_top + 1,
        "crossing the bottom edge scrolls just one band"
    );

    h.wheel_notches(Point::new(list_rect.x + 50, list_rect.y + 100), 20.0);
    h.paint();
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: npc_doc.clone(),
        row: 1,
    }));
    h.paint();
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: npc_doc.clone(),
        row: 1,
    }));
    for _ in 0..20 {
        h.send(Msg::Gfx(GfxMsg::DocFrame {
            doc: npc_doc.clone(),
            since: Duration::from_millis(120),
        }));
        let gfx = h.app().documents[doc_index(&h, &npc_doc)]
            .gfx
            .as_ref()
            .unwrap();
        assert_eq!(gfx.npc_action, eostudio_render::NpcAction::Walk);
        assert_eq!(h.ui()[npc_combo].selected(), Some(1));
    }
    {
        let gfx = h.app().documents[doc_index(&h, &npc_doc)]
            .gfx
            .as_ref()
            .unwrap();
        let entry_id = gfx.entries[gfx.selected.expect("npc selected")].id;
        let frame = (gfx.clock.animate_passes() % 4) as u8;
        let place = gfx
            .client_state
            .resolved_place(&project)
            .expect("sample place");
        let anchor = eostudio_render::map::tile_to_view((0, 0), place.tile());
        let expected = eostudio_render::npc_sprites(
            i64::from(entry_id),
            gfx.direction,
            eostudio_render::NpcAction::Walk,
            frame,
            anchor,
            None,
            &source,
        );
        let scene = h.ui()[npc_preview].renderer().scene();
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 3),
            "NPC preview draws the real map"
        );
        for sprite in &expected {
            assert!(
                scene.sprites.contains(sprite),
                "NPC anchored on the sample tile"
            );
        }
    }
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: npc_doc.clone(),
        row: 4,
    }));
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: npc_doc.clone(),
        row: 0,
    }));
    h.paint();
    {
        let scene = h.ui()[npc_preview].renderer().scene().clone();
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 3),
            "NPC sheet draws the real map"
        );
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 21),
            "NPC sheet draws the selected NPC"
        );
    }
    save_app_screenshot(&mut h, "m46-g1-npc-sheet.png");

    // Effects also render over the iso stage.
    let effect_doc = DocKey::Gfx("gfx024".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(effect_doc.clone())));
    h.paint();
    let effect_preview = h.app().documents[doc_index(&h, &effect_doc)]
        .gfx
        .as_ref()
        .unwrap()
        .preview;
    let effect_scene = h.ui()[effect_preview].renderer().scene().clone();
    assert!(
        effect_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == 3),
        "effect preview draws the real map"
    );
    assert!(
        effect_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == 24),
        "effect preview draws the effect"
    );

    // 4. Spell Icons: renamed, first frame only in thumbnails, client cell
    // preview with the client's hover frame switch.
    assert_eq!(gfx_lib::default_library_name("gfx025"), Some("Spell Icons"));
    let icon_doc = DocKey::Gfx("gfx025".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(icon_doc.clone())));
    h.paint();
    let (icon_preview, icon_entry) = {
        let gfx = h.app().documents[doc_index(&h, &icon_doc)]
            .gfx
            .as_ref()
            .expect("icon document");
        assert_eq!(gfx.kind, crate::gfx_doc::GfxDocKind::Icons);
        (
            gfx.preview,
            gfx.entries[gfx.selected.expect("icon selected")].clone(),
        )
    };
    let keyed = crate::gfx_preview::entry_keyed_image(&source, "gfx025", &icon_entry)
        .expect("spell icon crop");
    let icon_resource = icon_entry
        .primary_resource("gfx025")
        .expect("spell icon resource");
    let raw_icon = source
        .pixels(BitmapRef::new(25, icon_resource))
        .expect("spell icon sheet");
    assert_eq!((keyed.width, keyed.height), (34, 32));
    if raw_icon.width > 34 {
        assert_ne!(keyed.width, raw_icon.width, "thumbnail crops frame 0");
    }
    assert_eq!(
        h.ui()[icon_preview].renderer().camera().zoom_percent(),
        200,
        "spell icon panel excerpt is shown at 2x nearest-neighbor"
    );
    let normal_scene = h.ui()[icon_preview].renderer().scene().clone();
    let panel = normal_scene
        .sprites
        .iter()
        .find(|sprite| sprite.src == BitmapRef::new(2, 162))
        .expect("spell panel background excerpt");
    let panel_rect = panel.src_rect.expect("cropped panel excerpt");
    assert!(
        panel_rect.x >= 0
            && panel_rect.y >= 0
            && panel_rect.right() <= 485
            && panel_rect.bottom() <= 119,
        "panel excerpt stays inside the client panel: {panel_rect:?}"
    );
    assert!(
        normal_scene.clear.is_some_and(|clear| clear != [0, 0, 0]),
        "panel excerpt margins use the panel background color, not black"
    );
    assert!(normal_scene.sprites.iter().any(|sprite| {
        sprite.src == BitmapRef::new(25, icon_resource)
            && sprite.src_rect == Some(eostudio_render::IRect::new(0, 0, 34, 32))
    }));
    let preview_rect = h.widget_rect(icon_preview).expect("icon preview visible");
    h.pointer_move(Point::new(
        preview_rect.x + preview_rect.width / 2,
        preview_rect.y + preview_rect.height / 2,
    ));
    h.paint();
    assert!(
        h.app().documents[doc_index(&h, &icon_doc)]
            .gfx
            .as_ref()
            .unwrap()
            .preview_hovered,
        "hovering the preview switches to the client's hover icon"
    );
    let hover_scene = h.ui()[icon_preview].renderer().scene().clone();
    assert!(hover_scene.sprites.iter().any(|sprite| {
        sprite.src == BitmapRef::new(25, icon_resource)
            && sprite.src_rect == Some(eostudio_render::IRect::new(34, 0, 34, 32))
    }));
    assert!(hover_scene.sprites.iter().any(|sprite| {
        sprite.src == BitmapRef::new(2, 127)
            && sprite.src_rect == Some(eostudio_render::IRect::new(49, 442, 42, 36))
    }));
    save_app_screenshot(&mut h, "m46-g1-spell-icons.png");
    h.pointer_leave();

    // 7. Interface libraries: standalone images stay unkeyed and opaque.
    let iface_doc = DocKey::Gfx("gfx002".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(iface_doc.clone())));
    h.paint();
    w2_settle_thumbs(&mut h);
    let (iface_row, iface_id, iface_preview, iface_image_view, iface_images, iface_indices) = {
        let gfx = h.app().documents[doc_index(&h, &iface_doc)]
            .gfx
            .as_ref()
            .expect("interface document");
        let row = gfx
            .entries
            .iter()
            .position(|entry| entry.id == 125)
            .expect("gfx002 resource 125");
        (
            row,
            gfx.entries[row].id,
            gfx.preview,
            gfx.image_preview.expect("interface image preview"),
            gfx.images.clone(),
            gfx.image_indices.clone(),
        )
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: iface_doc.clone(),
        row: iface_row,
    }));
    h.paint();
    let raw_iface = source
        .pixels(BitmapRef::new(2, iface_id))
        .expect("gfx002 source bitmap");
    assert!(
        raw_iface
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0),
        "gfx002 source has black pixels"
    );
    let thumb = iface_images
        .get(*iface_indices.get(&iface_id).expect("thumbnail index"))
        .expect("gfx002 thumbnail");
    assert!(
        thumb
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255),
        "gfx002 thumbnail has no transparent pixels"
    );
    assert!(
        thumb
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[..3] == [8, 8, 8]),
        "gfx002 thumbnail stays opaque on the client near-black backdrop"
    );
    let full_spec = crate::gfx_preview::ImageSpec {
        bitmap: BitmapRef::new(2, iface_id),
        crop: None,
        key_pixel: false,
    };
    let full = crate::gfx_preview::full_image(&full_spec, &source).expect("gfx002 full image");
    assert!(
        full.rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255)
    );
    assert!(
        full.rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[..3] == [0, 0, 0]),
        "gfx002 full image keeps source black opaque"
    );
    assert!(!h.ui()[iface_preview].is_visible(), "scene viewport hidden");
    let iface_image = h.ui()[iface_image_view]
        .image()
        .expect("interface preview image")
        .clone();
    assert_eq!(
        (iface_image.width(), iface_image.height()),
        (
            crate::gfx_doc::GFX_PREVIEW_SIZE.0 as u32,
            crate::gfx_doc::GFX_PREVIEW_SIZE.1 as u32
        )
    );
    assert!(
        iface_image
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255),
        "standalone interface preview is opaque black-backed"
    );
    save_app_screenshot(&mut h, "m46-g1-interface.png");
}

#[test]
fn m46_g1_character_bodies_and_screenshot() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("m46-g1-bodies") else {
        eprintln!("skipping M4.6 G1 bodies test: test data is missing");
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let ground = crate::iso_stage::ground_tile(&project, &source).expect("real ground tile");

    // Tree caption shows the skin count.
    let tree = h.app().project_tree;
    let graphics_root = h.ui()[tree].find("table:graphics").expect("Graphics root");
    h.send(Msg::Tree(TreeMsg::Expand(graphics_root)));
    let tree = h.app().project_tree;
    let graphics_root = h.ui()[tree].find("table:graphics").expect("Graphics root");
    let children = h.ui()[tree]
        .children(graphics_root)
        .expect("Graphics children")
        .to_vec();
    let caption = children
        .iter()
        .find(|node| h.ui()[tree].key(**node) == Some("gfx:gfx008"))
        .and_then(|node| h.ui()[tree].caption(*node))
        .unwrap_or_default();
    assert_eq!(
        caption, "Character Bodies (7 skins)",
        "tree caption: {caption}"
    );

    let doc_key = DocKey::Gfx("gfx008".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc_key.clone())));
    h.paint();
    let (list, preview, combo, gender_combo, bodies_used_by) = {
        let gfx = h.app().documents[doc_index(&h, &doc_key)]
            .gfx
            .as_ref()
            .expect("bodies document");
        assert_eq!(gfx.kind, crate::gfx_doc::GfxDocKind::Bodies);
        assert_eq!(gfx.body_skins, 7, "StandSheet height 406 / 58 = 7 skins");
        assert_eq!(gfx.entries.len(), 7, "only existing skins are listed");
        assert_eq!(
            gfx.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
            (0..7).collect::<Vec<_>>()
        );
        (
            gfx.list,
            gfx.preview,
            gfx.action_combo,
            gfx.gender_combo,
            gfx.used_by,
        )
    };
    assert!(
        !h.ui()[bodies_used_by].is_visible(),
        "Used by is hidden for character bodies"
    );
    assert_eq!(h.ui()[list].item(0).caption(), "Skin 0");
    assert_eq!(h.ui()[list].item(6).caption(), "Skin 6");
    let gender_rect = h
        .widget_rect(gender_combo)
        .expect("bodies gender combo visible");
    assert!(
        gender_rect.width >= 72 && gender_rect.x + gender_rect.width <= 1090,
        "gender drop-down is fully inside the preview controls: {gender_rect:?}"
    );

    // Every action previews on the iso stage with its body sheet crop.
    let actions = [
        (0, eostudio_render::CharacterAction::Stand, 101u32, false),
        (1, eostudio_render::CharacterAction::Walk, 102, false),
        (2, eostudio_render::CharacterAction::Attack, 103, false),
        (3, eostudio_render::CharacterAction::Cast, 104, false),
        (4, eostudio_render::CharacterAction::SitChair, 105, false),
        (5, eostudio_render::CharacterAction::SitFloor, 106, false),
        (6, eostudio_render::CharacterAction::Ranged, 107, true),
    ];
    for (row, expected_action, body_resource, needs_frame) in actions {
        h.send(Msg::Gfx(GfxMsg::DocAction {
            doc: doc_key.clone(),
            row,
        }));
        if needs_frame {
            h.send(Msg::Gfx(GfxMsg::DocFrame {
                doc: doc_key.clone(),
                since: Duration::from_millis(120),
            }));
        }
        let gfx = h.app().documents[doc_index(&h, &doc_key)]
            .gfx
            .as_ref()
            .unwrap();
        assert_eq!(gfx.character_action, expected_action, "action row {row}");
        assert_eq!(h.ui()[combo].selected(), Some(row));
        let scene = h.ui()[preview].renderer().scene();
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 3),
            "action {row} uses the real map"
        );
        assert!(
            source.size(BitmapRef::new(8, body_resource)).is_some(),
            "action {row} body sheet resource {body_resource} exists"
        );
        assert!(
            scene.sprites.iter().any(|sprite| {
                sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX
                    && source.pixels(sprite.src).is_some_and(|cell| {
                        cell.pixels
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .any(|pixel| pixel[..3] != [0, 0, 0])
                    })
            }),
            "action {row} draws the composed character cell"
        );
    }

    // Direction and gender change the rendered body.
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: doc_key.clone(),
        row: 0,
    }));
    let down_scene = h.ui()[preview].renderer().scene().clone();
    h.send(Msg::Gfx(GfxMsg::DocDirection {
        doc: doc_key.clone(),
        direction: Direction::Left,
    }));
    let left_scene = h.ui()[preview].renderer().scene().clone();
    assert_ne!(down_scene, left_scene, "back-facing body differs");
    assert_eq!(
        h.app().documents[doc_index(&h, &doc_key)]
            .gfx
            .as_ref()
            .unwrap()
            .direction,
        Direction::Left
    );
    h.send(Msg::Gfx(GfxMsg::DocDirection {
        doc: doc_key.clone(),
        direction: Direction::Down,
    }));
    h.send(Msg::Gfx(GfxMsg::DocGender {
        doc: doc_key.clone(),
        male: true,
    }));
    assert_eq!(h.ui()[gender_combo].selected(), Some(1));
    assert!(
        h.app().documents[doc_index(&h, &doc_key)]
            .gfx
            .as_ref()
            .unwrap()
            .male
    );
    let male_scene = h.ui()[preview].renderer().scene().clone();
    assert_ne!(down_scene, male_scene, "male and female bodies differ");

    // Kind skins (0.3.29K skins 8, 9, 11) include the kind layer from
    // resource 109; older art has only rows 0..6. The composed character cell
    // changes when that layer is present.
    let cell_pixels = |scene: &eostudio_render::Scene| -> Vec<u8> {
        let sprite = scene
            .sprites
            .iter()
            .find(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX)
            .expect("composed character cell");
        source
            .pixels(sprite.src)
            .expect("composed cell pixels")
            .pixels
            .clone()
    };
    let normal_scene = crate::gfx_preview::body_scene(
        &source,
        Some(ground),
        0,
        false,
        Direction::Down,
        eostudio_render::CharacterAction::Stand,
        0,
    );
    let normal_cell = cell_pixels(&normal_scene);
    for kind_skin in [8u32, 9, 11] {
        let kind_scene = crate::gfx_preview::body_scene(
            &source,
            Some(ground),
            kind_skin,
            false,
            Direction::Down,
            eostudio_render::CharacterAction::Stand,
            0,
        );
        assert_ne!(
            cell_pixels(&kind_scene),
            normal_cell,
            "kind skin {kind_skin} draws the kind sheet layer into the cell"
        );
    }

    // Resources toggle keeps raw bitmaps reachable for resource actions.
    h.send(Msg::Gfx(GfxMsg::DocResources {
        doc: doc_key.clone(),
        raw: true,
    }));
    h.paint();
    let (raw_entries, raw_selected_row) = {
        let gfx = h.app().documents[doc_index(&h, &doc_key)]
            .gfx
            .as_ref()
            .unwrap();
        assert!(gfx.resources_mode);
        assert_eq!(gfx.entries.len(), project.gfx_ids("gfx008").len());
        assert!(gfx.entries.iter().any(|entry| entry.id == 101));
        (
            gfx.entries.clone(),
            gfx.entries
                .iter()
                .position(|entry| entry.id == 101)
                .expect("raw resource 101"),
        )
    };
    assert_eq!(
        raw_entries[raw_selected_row].primary_resource("gfx008"),
        Some(101)
    );
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: doc_key.clone(),
        row: raw_selected_row,
    }));
    let raw_scene = h.ui()[preview].renderer().scene().clone();
    assert!(
        raw_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == BitmapRef::new(8, 101)),
        "raw resource selection previews the bitmap"
    );
    let export_path = _temp.path.join("gfx008-101.png");
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc_key.clone(),
        action: crate::msg::GfxResourceAction::Export,
    }));
    assert!(
        h.app().gfx_file_dialog.is_some(),
        "Export opens a save dialog"
    );
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Save {
            path: export_path.to_string_lossy().into_owned(),
            filter: 0,
        },
    )));
    assert!(export_path.exists(), "resource export works from raw view");
    h.send(Msg::Gfx(GfxMsg::DocResources {
        doc: doc_key.clone(),
        raw: false,
    }));
    h.paint();
    assert_eq!(
        h.app().documents[doc_index(&h, &doc_key)]
            .gfx
            .as_ref()
            .unwrap()
            .entries
            .len(),
        7
    );

    // Screenshot with a skin selected and a non-default action/gender.
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: doc_key.clone(),
        row: 0,
    }));
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: doc_key.clone(),
        row: 2,
    }));
    h.send(Msg::Gfx(GfxMsg::DocGender {
        doc: doc_key.clone(),
        male: true,
    }));
    // Rendering fires the viewport's `on_frame` message with real elapsed
    // time, which advances an animating preview's clock. Pause animation so
    // the Attack frame is deterministically frame 0 regardless of load.
    h.send(Msg::Gfx(GfxMsg::DocAnimate {
        doc: doc_key.clone(),
        animate: false,
    }));
    h.paint();
    let bodies_scene = h.ui()[preview].renderer().scene().clone();
    assert!(
        bodies_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == 3),
        "Character Bodies draws the real map"
    );
    assert!(
        bodies_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX),
        "Character Bodies draws the composed character cell"
    );
    save_app_screenshot(&mut h, "m46-g1-bodies.png");
}

#[test]
fn m46_g2_usage_records_links_and_screenshots() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("m46-g2-usage") else {
        eprintln!("skipping M4.6 G2 usage test: test data is missing");
        return;
    };

    // Every gendered paperdoll pair lists the same equipment item for its doll graphic.
    let pairs = [
        ("Boots", "gfx011", "gfx012"),
        ("Armor", "gfx013", "gfx014"),
        ("Hat", "gfx015", "gfx016"),
        ("Weapon", "gfx017", "gfx018"),
        ("Shield", "gfx019", "gfx020"),
    ];
    let mut armor_item = None;
    for (slot, male, female) in pairs {
        let (key, name, value) = g2_find_item_with_type(&project, slot)
            .unwrap_or_else(|| panic!("test data has a {slot} item with a doll graphic"));
        for file in [male, female] {
            let usage = crate::gfx_doc::records_using(&project, file, value as u32);
            assert!(
                usage.iter().any(|entry| entry.table == "items"
                    && entry.key == key
                    && entry.name == name
                    && entry.position.is_none()),
                "{slot} {name} ({key}) spec1 {value} is missing from {file}: {usage:?}"
            );
            assert!(
                usage
                    .iter()
                    .all(|entry| entry.name != key.as_str() || entry.name == name),
                "usage names must not append raw keys: {usage:?}"
            );
        }
        if slot == "Armor" {
            armor_item = Some((key, name, value));
        }
    }
    let (armor_key, armor_name, armor_value) = armor_item.expect("armor item");

    // Non-actor equipment types store a doll graphic in the server player record
    // but never draw an actor layer (`K/Sys_players.cpp:542-549`).
    for slot in [
        "Gloves",
        "Accessory",
        "Belt",
        "Necklace",
        "Ring",
        "Armlet",
        "Bracer",
    ] {
        if let Some((key, name, value)) = g2_find_item_with_type(&project, slot) {
            for (_, male, female) in pairs {
                for file in [male, female] {
                    let usage = crate::gfx_doc::records_using(&project, file, value as u32);
                    assert!(
                        !usage.iter().any(|entry| entry.key == key),
                        "{slot} {name} must not be listed under {file}: {usage:?}"
                    );
                }
            }
        }
    }

    // Hair is character data (`hair_style`), not any item's doll graphic.
    for file in ["gfx009", "gfx010"] {
        let ids = project.gfx_ids(file);
        let mut max_id = 0u32;
        for resource in ids {
            if let Some(id) = gfx_lib::entry_id_for_resource(file, resource) {
                max_id = max_id.max(id);
            }
        }
        for value in 1..=max_id {
            let usage = crate::gfx_doc::records_using(&project, file, value);
            assert!(
                usage.is_empty(),
                "{file} #{value} is used by characters, not records: {usage:?}"
            );
        }
    }

    // NPC graphics, item icons/ground and spell icons/effects.
    let (npc_key, npc_name, npc_graphic) =
        g2_find_npc_with_graphic(&project).expect("an NPC with a graphic");
    let usage = crate::gfx_doc::records_using(&project, "gfx021", npc_graphic as u32);
    assert!(
        usage
            .iter()
            .any(|entry| entry.table == "npcs" && entry.key == npc_key && entry.name == npc_name),
        "NPC {npc_name} graphic {npc_graphic} in gfx021: {usage:?}"
    );

    let (item_key, item_name, item_graphic) =
        g2_find_item_with_graphic(&project).expect("an item with a graphic");
    let usage = crate::gfx_doc::records_using(&project, "gfx023", item_graphic as u32);
    assert!(
        usage.iter().any(|entry| entry.table == "items"
            && entry.key == item_key
            && entry.name == item_name),
        "item {item_name} graphic {item_graphic} in gfx023: {usage:?}"
    );

    let (spell_key, spell_name, icon, effect) =
        g2_find_spell_with_graphics(&project).expect("a spell with icon and effect");
    let usage = crate::gfx_doc::records_using(&project, "gfx025", icon as u32);
    assert!(
        usage.iter().any(|entry| entry.table == "spells"
            && entry.key == spell_key
            && entry.name == spell_name),
        "spell {spell_name} icon {icon} in gfx025: {usage:?}"
    );
    let usage = crate::gfx_doc::records_using(&project, "gfx024", effect as u32);
    assert!(
        usage.iter().any(|entry| entry.table == "spells"
            && entry.key == spell_key
            && entry.name == spell_name),
        "spell {spell_name} effect {effect} in gfx024: {usage:?}"
    );

    // Female Armor document: the armour item's doll graphic is a real link,
    // styled like a reference field (16x16 icon + name, no raw key).
    let armor_doc = DocKey::Gfx("gfx014".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(armor_doc.clone())));
    h.paint();
    let armor_row = {
        let gfx = h.app().documents[doc_index(&h, &armor_doc)]
            .gfx
            .as_ref()
            .expect("female armor document");
        gfx.visible
            .iter()
            .position(|entry| gfx.entries[*entry].id == armor_value as u32)
            .expect("armor doll graphic sheet is present")
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: armor_doc.clone(),
        row: armor_row,
    }));
    h.paint();
    let (used_by, link_handles, link_icons) = {
        let gfx = h.app().documents[doc_index(&h, &armor_doc)]
            .gfx
            .as_ref()
            .expect("female armor document");
        (
            gfx.used_by,
            gfx.usage_links.clone(),
            gfx.usage_link_icons
                .iter()
                .map(|(_, key)| key.clone())
                .collect::<Vec<ThumbKey>>(),
        )
    };
    let link_captions: Vec<String> = link_handles
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    assert!(
        h.ui()[used_by].is_visible(),
        "Used by panel is visible for armor"
    );
    assert!(
        link_captions.iter().any(|caption| caption == &armor_name),
        "armor item {armor_name} is a Used by link: {link_captions:?}"
    );
    assert!(
        link_captions
            .iter()
            .all(|caption| !caption.contains(armor_key.as_str())),
        "Used by links show names, not raw keys: {link_captions:?}"
    );
    assert!(
        link_icons.len() == link_captions.len(),
        "every record link has a 16x16 thumbnail key"
    );
    g2_wait_usage_icons(&mut h, &link_icons);
    h.paint();
    save_app_screenshot(&mut h, "m46-g2-female-armor-usedby.png");

    // Clicking the armour link opens its record editor.
    let armor_link = link_handles
        .iter()
        .zip(link_captions.iter())
        .find_map(|(link, caption)| (caption == &armor_name).then_some(*link))
        .expect("armor item link handle");
    h.click_widget(armor_link);
    h.paint();
    assert!(
        h.app().documents.iter().any(|document| {
            document.key
                == DocKey::Record {
                    table: "items".to_owned(),
                    key: armor_key.clone(),
                }
        }),
        "clicking the Used by link opens the item editor"
    );

    // Smart picker Used by area: same real links with icons.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: armor_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.paint();
    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: item_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    h.paint();
    let (picker_link_handles, picker_icons) = {
        let picker = h
            .app()
            .gfx_picker
            .as_ref()
            .expect("doll graphic picker open");
        (
            picker.usage_links.clone(),
            picker
                .used_link_icons
                .iter()
                .map(|(_, key)| key.clone())
                .collect::<Vec<ThumbKey>>(),
        )
    };
    let picker_links: Vec<String> = picker_link_handles
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    assert!(
        picker_links.iter().any(|caption| caption == &armor_name),
        "picker Used by lists the armor item link: {picker_links:?}"
    );
    assert!(
        picker_links
            .iter()
            .all(|caption| !caption.contains(armor_key.as_str())),
        "picker Used by links show names, not raw keys: {picker_links:?}"
    );
    g2_wait_usage_icons(&mut h, &picker_icons);
    h.paint();
    g2_assert_picker_buttons_inside(&h);
    save_app_screenshot(&mut h, "m46-g2-picker-usedby.png");

    // The dialog fits smaller windows and resizing keeps the grid flexible
    // while the fixed Used-by list and buttons stay inside the client rect.
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    h.paint();
    assert!(h.app().gfx_picker.is_none());
    let main_form = h.app().form;
    {
        let __r = h.ui().form_rect(main_form).unwrap_or_default();
        h.ui().set_form_bounds(main_form, __r.x, __r.y, 640, 480)
    };
    h.paint();
    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: item_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    h.paint();
    g2_assert_picker_buttons_inside(&h);
    let (small_picker_form, small_list_height, picker_rect, owner_rect) = {
        let picker = h.app().gfx_picker.as_ref().expect("picker open");
        let list = h.widget_rect(picker.list).expect("picker grid visible");
        let picker_rect = h.form_rect(picker.form).expect("picker dialog rect");
        let owner_rect = h.form_rect(main_form).expect("main window rect");
        (picker.form, list.height, picker_rect, owner_rect)
    };
    assert!(
        picker_rect.x >= owner_rect.x
            && picker_rect.y >= owner_rect.y
            && picker_rect.right() <= owner_rect.right()
            && picker_rect.bottom() <= owner_rect.bottom(),
        "picker {picker_rect:?} fits inside the smaller main window {owner_rect:?}"
    );
    assert!(
        small_list_height > 0 && small_list_height < 345,
        "grid shrinks to stay the flexible area: {small_list_height}"
    );
    let picker_width = picker_rect.width;
    {
        let __r = h.ui().form_rect(small_picker_form).unwrap_or_default();
        h.ui()
            .set_form_bounds(small_picker_form, __r.x, __r.y, picker_width, 340)
    };
    h.paint();
    g2_assert_picker_buttons_inside(&h);
    let resized_list_height = {
        let picker = h.app().gfx_picker.as_ref().expect("picker open");
        h.widget_rect(picker.list)
            .expect("picker grid visible")
            .height
    };
    assert!(
        resized_list_height > 0 && resized_list_height < small_list_height,
        "resizing the dialog gives the grid the extra/freed height: {resized_list_height} vs {small_list_height}"
    );
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    h.paint();
    {
        let __r = h.ui().form_rect(main_form).unwrap_or_default();
        h.ui().set_form_bounds(main_form, __r.x, __r.y, 1100, 720)
    };
    h.paint();
}

#[test]
fn m46_g2_map_usage_index_cache_links_and_screenshot() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("m46-g2-maps") else {
        eprintln!("skipping M4.6 G2 map usage test: test data is missing");
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");

    // Full index on the real maps: functional assertions stay here; the
    // timing budget lives in `perf_map_usage_index_build_and_cache`.
    let index = MapUsageIndex::build(&project);
    eprintln!(
        "M4.6 G2 map usage index: {} resources from {} maps",
        index.resource_count(),
        project.map_documents.len()
    );

    // Cached per project revision.
    let mut cache = MapUsageCache::new();
    assert!(!cache.is_built());
    let _ = cache.get(&project);
    assert!(cache.is_built());
    assert!(cache.is_cached_for(&project));
    let _ = cache.get(&project);
    let mut changed = (*project).clone();
    let first_map_key = changed.map_documents.keys().next().cloned().expect("a map");
    let revision = changed.revision();
    assert!(changed.map_document_mut(&first_map_key).is_some());
    assert!(changed.revision() > revision, "map_mut bumps the revision");
    assert!(!cache.is_cached_for(&changed));
    let _ = cache.get(&changed);
    assert!(cache.is_cached_for(&changed));

    // Independent check of one gfx003 Map Tiles resource: first row-major
    // occurrence per map, sorted by map key. Skip fill tiles so the check only
    // scans explicit layer entries.
    let tile_resource = (1..=900u32)
        .find(|resource| {
            let usage = index.usage("gfx003", *resource);
            usage.len() >= 2
                && source.size(BitmapRef::new(3, *resource)) == Some((64, 32))
                && usage.iter().all(|entry| {
                    project
                        .map_documents
                        .get(&entry.map)
                        .and_then(|map| {
                            let schema = project.map_schema()?;
                            let def = schema.map.as_ref()?.graphic_layers.first()?;
                            Some(
                                map_model::layer_fill_tile(map, def) + def.resource_offset
                                    != *resource as i32,
                            )
                        })
                        .unwrap_or(false)
                })
        })
        .expect("a gfx003 tile used by several maps");
    let expected = g2_expected_map_usage(&project, "gfx003", tile_resource);
    let indexed: Vec<(Key, String, i32, i32)> = index
        .usage("gfx003", tile_resource)
        .iter()
        .map(|entry| (entry.map.clone(), entry.name.clone(), entry.x, entry.y))
        .collect();
    assert_eq!(
        indexed, expected,
        "gfx003 #{tile_resource} map usage is the first row-major tile per map"
    );
    assert!(expected.len() >= 2);
    let (expected_map, expected_name, expected_x, expected_y) = expected[0].clone();
    assert_eq!(expected_name, g2_map_name(&project, &expected_map));

    // Also verify a gfx004 object resource and every map layer library family.
    let object_resource =
        g2_index_usage_first(&project, &index, "gfx004").expect("a used gfx004 resource");
    let object_expected = g2_expected_map_usage(&project, "gfx004", object_resource);
    let object_indexed: Vec<(Key, String, i32, i32)> = index
        .usage("gfx004", object_resource)
        .iter()
        .map(|entry| (entry.map.clone(), entry.name.clone(), entry.x, entry.y))
        .collect();
    assert_eq!(object_indexed, object_expected);
    for file in ["gfx003", "gfx004", "gfx005", "gfx006", "gfx007", "gfx022"] {
        assert!(
            g2_index_usage_first(&project, &index, file).is_some(),
            "{file} has map layer usages"
        );
    }

    // Fill tiles: a map's header fill tile counts at its first ground cell.
    let schema = project.map_schema().expect("maps schema");
    let fill_layer = schema
        .map
        .as_ref()
        .and_then(|map| map.graphic_layers.first())
        .expect("ground layer")
        .clone();
    let fill_map = {
        let mut keys: Vec<&Key> = project.map_documents.keys().collect();
        keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
        keys.into_iter().find(|key| {
            let map = &project.map_documents[*key];
            map_model::layer_fill_tile(map, &fill_layer) >= 1
                && map
                    .graphic_layers
                    .get(&fill_layer.key)
                    .map(|layer| {
                        layer
                            .rows
                            .iter()
                            .all(|row| row.y != 0 || row.tiles.iter().all(|tile| tile.x != 0))
                    })
                    .unwrap_or(true)
        })
    };
    if let Some(fill_key) = fill_map {
        let map = &project.map_documents[fill_key];
        let fill = map_model::layer_fill_tile(map, &fill_layer);
        let fill_resource = (fill + fill_layer.resource_offset) as u32;
        let usage = index.usage(&fill_layer.gfx, fill_resource);
        assert!(
            usage
                .iter()
                .any(|entry| &entry.map == fill_key && entry.x == 0 && entry.y == 0),
            "fill tile of {} maps to ground (0,0): {usage:?}",
            map_name(map, schema)
        );
    }

    // Open Map Tiles, select the used tile, save the screenshot, and follow its
    // first map link: the map document opens centred on and selecting the tile.
    let tile_doc = DocKey::Gfx("gfx003".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(tile_doc.clone())));
    h.paint();
    let tile_row = {
        let gfx = h.app().documents[doc_index(&h, &tile_doc)]
            .gfx
            .as_ref()
            .expect("map tiles document");
        gfx.visible
            .iter()
            .position(|entry| gfx.entries[*entry].id == tile_resource)
            .expect("tile resource row")
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: tile_doc.clone(),
        row: tile_row,
    }));
    h.paint();
    {
        let preview = h.app().documents[doc_index(&h, &tile_doc)]
            .gfx
            .as_ref()
            .expect("map tiles document")
            .preview;
        let scene = h.ui()[preview].renderer().scene();
        let tile_bitmap = BitmapRef::new(3, tile_resource);
        assert!(
            scene.sprites.len() > 1,
            "selected Map Tile is tiled across the iso preview"
        );
        assert!(
            scene.sprites.iter().all(|sprite| sprite.src == tile_bitmap),
            "every preview tile is the selected resource"
        );
        assert!(
            scene
                .sprites
                .iter()
                .any(|sprite| sprite.dst == crate::iso_stage::stage_anchor(220, 200)),
            "one copy sits on the center tile"
        );
        assert!(!scene.lines.is_empty(), "iso grid lines overlay the tiles");
    }
    let (map_link, map_link_handles, map_icons) = {
        let gfx = h.app().documents[doc_index(&h, &tile_doc)]
            .gfx
            .as_ref()
            .expect("map tiles document");
        let link = *gfx.usage_links.first().expect("map usage link");
        (
            link,
            gfx.usage_links.clone(),
            gfx.usage_link_icons
                .iter()
                .map(|(_, key)| key.clone())
                .collect::<Vec<ThumbKey>>(),
        )
    };
    let map_captions: Vec<String> = map_link_handles
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    let expected_caption = format!("{expected_name} ({expected_x}, {expected_y})");
    assert_eq!(
        map_captions.first().map(String::as_str),
        Some(expected_caption.as_str()),
        "first map link caption shows name and first tile: {map_captions:?}"
    );
    assert!(
        map_captions
            .iter()
            .all(|caption| !caption.contains(expected_map.as_str())
                || expected_name.contains(expected_map.as_str())),
        "map links show names, not raw map keys: {map_captions:?}"
    );
    let _ = map_icons;
    h.paint();
    save_app_screenshot(&mut h, "m46-g2-tile-maps.png");

    h.click_widget(map_link);
    h.paint();
    let map_doc_key = DocKey::Map(expected_map.clone());
    let map_document = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == map_doc_key)
        .and_then(|document| document.map.as_ref())
        .expect("map link opens the map document");
    assert_eq!(
        map_document.center,
        (expected_x, expected_y),
        "map opens centered on the tile from the usage link"
    );
    assert_eq!(
        map_document.highlight,
        Some((expected_x, expected_y)),
        "the tile is highlighted/selected on open"
    );

    // Animated 256x32 tile sheets draw the current map tile frame quarter and
    // animate through the four frames.
    let animated_resource = gfx_lib::group_entries("gfx003", &project.gfx_ids("gfx003"))
        .into_iter()
        .map(|entry| entry.id)
        .find(|resource| source.size(BitmapRef::new(3, *resource)) == Some((256, 32)))
        .expect("an animated 4-frame gfx003 tile sheet");
    h.send(Msg::Document(DocumentMsg::Open(tile_doc.clone())));
    h.paint();
    let animated_row = {
        let gfx = h.app().documents[doc_index(&h, &tile_doc)]
            .gfx
            .as_ref()
            .expect("map tiles document");
        gfx.visible
            .iter()
            .position(|entry| gfx.entries[*entry].id == animated_resource)
            .expect("animated tile row")
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: tile_doc.clone(),
        row: animated_row,
    }));
    h.paint();
    let preview = h.app().documents[doc_index(&h, &tile_doc)]
        .gfx
        .as_ref()
        .expect("map tiles document")
        .preview;
    let animated_bitmap = BitmapRef::new(3, animated_resource);
    let frame0 = h.ui()[preview].renderer().scene().clone();
    assert!(
        frame0.sprites.len() > 1
            && frame0
                .sprites
                .iter()
                .all(|sprite| sprite.src == animated_bitmap
                    && sprite.src_rect == Some(eostudio_render::IRect::new(0, 0, 64, 32))),
        "animated tile frame 0 is the first 64x32 quarter tiled on the grid"
    );
    assert!(
        h.ui()[preview].is_animating(),
        "animated tile preview runs its frame clock"
    );
    h.send(Msg::Gfx(GfxMsg::DocFrame {
        doc: tile_doc.clone(),
        since: Duration::from_millis(600),
    }));
    let frame1 = h.ui()[preview].renderer().scene().clone();
    assert!(
        frame1
            .sprites
            .iter()
            .all(|sprite| sprite.src == animated_bitmap
                && sprite.src_rect == Some(eostudio_render::IRect::new(64, 0, 64, 32))),
        "600 ms advances the tile sheet to its second quarter"
    );
    assert_ne!(frame0, frame1);

    // Other map libraries draw the selected graphic on the iso stage at the
    // map renderer's centre-tile anchor for that layer.
    let anchor = crate::iso_stage::stage_anchor(220, 200);
    for (file, gfx_num) in [
        ("gfx004", 4u16),
        ("gfx005", 5),
        ("gfx006", 6),
        ("gfx007", 7),
        ("gfx022", 22),
    ] {
        let doc = DocKey::Gfx(file.to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.paint();
        let row = {
            let gfx = h.app().documents[doc_index(&h, &doc)]
                .gfx
                .as_ref()
                .expect("map layer document");
            gfx.visible
                .iter()
                .position(|index| {
                    let entry = &gfx.entries[*index];
                    !crate::gfx_preview::entry_is_plain_bitmap(&source, file, entry)
                        && source.size(BitmapRef::new(gfx_num, entry.id)).is_some_and(
                            |(width, height)| {
                                (8..=512).contains(&width) && (8..=512).contains(&height)
                            },
                        )
                })
                .expect("map layer entry with a bitmap")
        };
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: doc.clone(),
            row,
        }));
        h.paint();
        let (entry_id, preview, iso_ground) = {
            let gfx = h.app().documents[doc_index(&h, &doc)]
                .gfx
                .as_ref()
                .expect("map layer document");
            (
                gfx.entries[gfx.selected.expect("selected map layer entry")].id,
                gfx.preview,
                gfx.iso_ground,
            )
        };
        let bitmap = BitmapRef::new(gfx_num, entry_id);
        let (width, height) = source.size(bitmap).expect("selected bitmap size");
        let expected_dst = match file {
            "gfx004" | "gfx005" => (
                anchor.0 + 30 - width as i32 / 2,
                anchor.1 + 30 - height as i32,
            ),
            "gfx006" => (anchor.0, anchor.1 + 31 - height as i32),
            "gfx007" => (anchor.0, anchor.1 - 64),
            "gfx022" => (anchor.0 - 24, anchor.1 - 12),
            _ => unreachable!(),
        };
        assert!(iso_ground.is_some(), "{file} preview has an iso ground");
        let scene = h.ui()[preview].renderer().scene();
        assert!(!scene.lines.is_empty(), "{file} preview draws the iso grid");
        let sprite = scene
            .sprites
            .iter()
            .find(|sprite| sprite.src == bitmap)
            .unwrap_or_else(|| panic!("{file} preview draws the selected graphic"));
        assert_eq!(sprite.dst, expected_dst, "{file} anchor");
        let expected_blend = if file == "gfx022" {
            Blend::Alpha(48)
        } else {
            Blend::Keyed
        };
        assert_eq!(sprite.blend, expected_blend, "{file} blend");
    }
}

#[test]
fn m47_w4_ancient_wraith_attack_preview_renders_and_thumbnail_falls_back() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_w4_ancient_wraith: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m47_w4_ancient_wraith: client test data is missing");
        return;
    };
    let temp = TempDir::new("m47-w4-wraith");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let wraith_key =
        m46_npc_with_graphic(&initial_project, 171).expect("Ancient Wraith graphic 171");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
        h.paint();
    }
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let doc = m47_v1_open_record(&mut h, "npcs", &wraith_key);
    h.paint();
    h.paint();

    // The stand frame (6901) is blank in gfx021; the record preview falls back
    // to the first visible frame (6913) and draws the wraith translucent.
    let viewport = {
        let editor = w2_editor(&h, &doc);
        let RecordPreview::Npc(preview) = editor.preview.as_ref().expect("NPC preview") else {
            panic!("NPC preview");
        };
        assert_eq!(preview.state.borrow().graphic, 171);
        preview.viewport
    };
    let visible_npc_pixels = |h: &mut Harness<App>,
                              viewport: bevel::Handle<
        bevel::Viewport<Msg, eostudio_render::gpu::SceneViewport>,
    >| {
        let scene = h.ui()[viewport].renderer().scene();
        let mut visible = 0usize;
        for sprite in scene.sprites.iter().filter(|sprite| sprite.src.gfx == 21) {
            if let Some(image) = source.pixels(sprite.src) {
                visible += image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
                    .count();
            }
        }
        visible
    };
    assert!(
        visible_npc_pixels(&mut h, viewport) > 0,
        "Ancient Wraith stand preview falls back to a visible frame"
    );
    let stand_scene = h.ui()[viewport].renderer().scene().clone();
    let stand_sprite = stand_scene
        .sprites
        .iter()
        .find(|sprite| sprite.src.gfx == 21)
        .expect("Ancient Wraith fallback sprite");
    assert_eq!(stand_sprite.src, BitmapRef::new(21, 6913));
    assert_eq!(
        stand_sprite.blend,
        Blend::Alpha(eostudio_render::NPC_PREVIEW_TRANSLUCENT_ALPHA)
    );

    // Action = Attack draws its visible attack frames (base + 12..), not blank.
    h.send(Msg::Preview(PreviewMsg::NpcAction {
        doc: doc.clone(),
        action: eostudio_render::NpcAction::Attack,
    }));
    h.paint();
    h.paint();
    assert!(
        visible_npc_pixels(&mut h, viewport) > 0,
        "Ancient Wraith attack preview draws visible art"
    );
    let attack_scene = h.ui()[viewport].renderer().scene().clone();
    assert!(
        attack_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == 21 && (6913..=6918).contains(&sprite.src.id)),
        "attack preview uses an attack-frame gfx021 resource: {:?}",
        attack_scene
            .sprites
            .iter()
            .filter(|sprite| sprite.src.gfx == 21)
            .map(|sprite| sprite.src.id)
            .collect::<Vec<_>>()
    );

    // The inline graphic thumbnail falls back to the first non-blank frame of
    // the same NPC instead of showing an empty transparent button image.
    let editor = w2_editor(&h, &doc);
    let gfx = editor
        .gfx_fields
        .get(&FieldPath::new("graphic_id"))
        .expect("NPC graphic field");
    let thumbnail = crate::editor::record::graphic_field_thumbnail(&source, &gfx.gfx_file, 171)
        .expect("Ancient Wraith fallback thumbnail");
    assert!(
        crate::gfx_preview::image_has_visible_pixels(&thumbnail),
        "fallback thumbnail has visible opaque pixels"
    );
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_map_usage_index_build_and_cache() {
    let Some((_h, _temp, _hooks, project)) = g1_import_project("m46-g2-perf") else {
        eprintln!("skipping perf_map_usage_index_build_and_cache: test data is missing");
        return;
    };
    let start = Instant::now();
    let index = MapUsageIndex::build(&project);
    let build_time = start.elapsed();
    eprintln!(
        "perf map usage index: {} resources from {} maps",
        index.resource_count(),
        project.map_documents.len()
    );
    assert!(index.resource_count() > 0, "the real maps use graphics");
    perf_budget(
        "map usage index build",
        build_time.as_secs_f64() * 1000.0,
        200.0,
        false,
    );

    let mut cache = MapUsageCache::new();
    let _ = cache.get(&project);
    let cached_start = Instant::now();
    let _ = cache.get(&project);
    let cached_time = cached_start.elapsed();
    perf_budget(
        "map usage cached lookup",
        cached_time.as_secs_f64() * 1000.0,
        1.0,
        false,
    );
}

fn w7_unique_item_graphic(project: &Project) -> Option<(Key, u32)> {
    let items = project.tables.get("items")?;
    let entries = gfx_lib::group_entries("gfx023", &project.gfx_ids("gfx023"));
    let mut keys: Vec<&Key> = items.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let Some(Value::Int(value)) = items.get(key).and_then(|record| record.get("graphic_id"))
        else {
            continue;
        };
        if *value <= 0 {
            continue;
        }
        let Ok(value) = u32::try_from(*value) else {
            continue;
        };
        if !entries.iter().any(|entry| entry.id == value) {
            continue;
        }
        let usage = crate::gfx_doc::records_using(project, "gfx023", value);
        if usage.iter().filter(|usage| usage.table == "items").count() == 1 {
            return Some((key.clone(), value));
        }
    }
    None
}

#[test]
fn w7_missing_graphic_problem_names_record_and_opens_it() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("w7-missing-graphic") else {
        eprintln!("skipping w7_missing_graphic_problem: test data is missing");
        return;
    };
    let (item_key, graphic) =
        w7_unique_item_graphic(&project).expect("an item with a unique graphic");
    let item_name = crate::display::record_name(&project, "items", &item_key);
    let gfx_doc = DocKey::Gfx("gfx023".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(gfx_doc.clone())));
    h.paint();
    let row = {
        let gfx = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == gfx_doc)
            .and_then(|document| document.gfx.as_ref())
            .expect("gfx023 document");
        gfx.entries
            .iter()
            .position(|entry| entry.id == graphic)
            .expect("item graphic entry")
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: gfx_doc.clone(),
        row,
    }));
    h.paint();
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: gfx_doc,
        action: crate::msg::GfxResourceAction::Remove,
    }));
    h.paint();
    // The Remove dialog warns that references will point to a missing graphic.
    {
        let Some(crate::dialogs::GfxDialog::Remove(dialog)) = h.app().gfx_dialog.as_ref() else {
            panic!("Remove dialog");
        };
        assert!(
            dialog
                .usages
                .iter()
                .any(|usage| usage.table == "items" && usage.key == item_key),
            "the item is listed as a reference: {:?}",
            dialog.usages
        );
    }
    h.send(Msg::Gfx(GfxMsg::DialogResult(bevel::ModalResult::Ok)));
    h.paint();
    assert!(h.app().gfx_dialog.is_none());

    // Validation reports the broken reference in Problems with a plain message.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if h.app().problem_state.all().iter().any(|problem| {
            problem.code == "missing-graphic"
                && problem.location
                    == Location::Record {
                        table: "items".to_owned(),
                        key: item_key.clone(),
                        path: FieldPath::new("graphic_id"),
                    }
        }) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "missing-graphic problem did not appear"
        );
        h.run_timers_after(Duration::from_millis(100));
        let _ = h.wait_for_message(Duration::from_millis(20));
        h.paint();
    }
    let project_now = h.app().open.as_ref().unwrap().project.clone();
    let problem = h
        .app()
        .problem_state
        .all()
        .iter()
        .find(|problem| {
            problem.code == "missing-graphic"
                && problem.location
                    == Location::Record {
                        table: "items".to_owned(),
                        key: item_key.clone(),
                        path: FieldPath::new("graphic_id"),
                    }
        })
        .expect("missing-graphic problem")
        .clone();
    assert_eq!(problem.severity, Severity::Error);
    let message = crate::display::problem_message(Some(&project_now), &problem);
    assert!(
        message.contains(&item_name)
            && message.contains("Graphic")
            && message.contains(&graphic.to_string()),
        "plain message names the record, field and graphic: {message}"
    );
    assert_eq!(
        crate::display::problem_category(problem.code),
        "Missing graphic"
    );

    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|entry| {
            entry.problem.code == "missing-graphic"
                && entry.problem.location
                    == Location::Record {
                        table: "items".to_owned(),
                        key: item_key.clone(),
                        path: FieldPath::new("graphic_id"),
                    }
        })
        .expect("grouped Problems row");
    h.send(Msg::Problems(ProblemsMsg::Activate(row)));
    h.paint();
    assert!(
        h.app().documents.iter().any(|document| {
            document.key
                == DocKey::Record {
                    table: "items".to_owned(),
                    key: item_key.clone(),
                }
                && document.open
        }),
        "activating the problem opens the item record"
    );
}

#[test]
fn w7_graphics_library_screenshots_and_missing_graphic_problems_both_sizes() {
    for (width, height, label) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("w7-gfx-shots-{label}"), width, height)
        else {
            eprintln!("skipping w7_graphics_library_screenshots: test data is missing");
            return;
        };
        let library = DocKey::Gfx("gfx021".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(library.clone())));
        h.paint();
        w2_settle_thumbs(&mut h);
        let row = {
            let gfx = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == library)
                .and_then(|document| document.gfx.as_ref())
                .expect("gfx021 document");
            gfx.visible
                .iter()
                .position(|index| !gfx.usage[*index].is_empty())
                .expect("a used NPC sheet")
        };
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: library.clone(),
            row,
        }));
        h.paint();
        w2_settle_thumbs(&mut h);
        h.paint();
        save_app_screenshot(&mut h, &format!("w7-graphics-{label}-library.png"));

        // Sheet Add dialog on the same sheet library.
        h.send(Msg::Gfx(GfxMsg::DocResourceAction {
            doc: library,
            action: crate::msg::GfxResourceAction::Add,
        }));
        h.paint();
        save_app_screenshot(&mut h, &format!("w7-graphics-{label}-sheet-add.png"));
        h.send(Msg::Gfx(GfxMsg::DialogResult(bevel::ModalResult::Cancel)));
        h.paint();

        // Remove a referenced item graphic and show the resulting problem.
        let (item_key, graphic) =
            w7_unique_item_graphic(&project).expect("an item with a unique graphic");
        let gfx_doc = DocKey::Gfx("gfx023".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(gfx_doc.clone())));
        h.paint();
        let gfx_row = {
            let gfx = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == gfx_doc)
                .and_then(|document| document.gfx.as_ref())
                .expect("gfx023 document");
            gfx.entries
                .iter()
                .position(|entry| entry.id == graphic)
                .expect("item graphic entry")
        };
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: gfx_doc.clone(),
            row: gfx_row,
        }));
        h.paint();
        h.send(Msg::Gfx(GfxMsg::DocResourceAction {
            doc: gfx_doc,
            action: crate::msg::GfxResourceAction::Remove,
        }));
        h.paint();
        h.send(Msg::Gfx(GfxMsg::DialogResult(bevel::ModalResult::Ok)));
        h.paint();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if h.app().problem_state.all().iter().any(|problem| {
                problem.code == "missing-graphic"
                    && problem.location
                        == Location::Record {
                            table: "items".to_owned(),
                            key: item_key.clone(),
                            path: FieldPath::new("graphic_id"),
                        }
            }) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "missing-graphic problem did not appear"
            );
            h.run_timers_after(Duration::from_millis(100));
            let _ = h.wait_for_message(Duration::from_millis(20));
            h.paint();
        }
        let problems_panel = h.app().problems_panel;
        h.ui().activate_panel(problems_panel);
        let row = h
            .app()
            .problem_state
            .view
            .iter()
            .position(|entry| entry.problem.code == "missing-graphic")
            .expect("a missing-graphic Problems row");
        let list = h.app().problem_state.list;
        h.ui()[list].set_selected(Some(row));
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("w7-graphics-{label}-problems.png"));
    }
}

#[test]
fn r6_missing_graphics_library_is_one_warning_and_import_opens() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r6_missing_graphics_library: server test data is missing");
        return;
    };
    let temp = TempDir::new("r6-missing-library");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    h.paint();

    let problems = h.app().problem_state.all().to_vec();
    assert!(
        !problems
            .iter()
            .any(|problem| problem.code == eostudio_core::validate::MISSING_GRAPHIC),
        "a project without client graphics must not list one error per use: {}",
        problems.len()
    );
    let warnings: Vec<&Problem> = problems
        .iter()
        .filter(|problem| problem.code == eostudio_core::validate::MISSING_GRAPHICS_LIBRARY)
        .collect();
    assert!(
        !warnings.is_empty(),
        "the server-only project reports absent graphics libraries"
    );
    let map_tiles = warnings
        .iter()
        .find(|problem| {
            problem
                .message
                .starts_with("The graphics library Map Tiles is not in this project")
        })
        .expect("Map Tiles warning");
    assert_eq!(map_tiles.severity, Severity::Warning);
    assert_eq!(
        map_tiles.message,
        "The graphics library Map Tiles is not in this project, so its graphics cannot be checked"
    );
    assert!(
        warnings
            .iter()
            .all(|problem| problem.severity == Severity::Warning),
        "absent libraries are warnings"
    );

    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|entry| entry.location == "Map Tiles")
        .expect("a Map Tiles graphics library Problems row");
    let entry = h.app().problem_state.view[row].clone();
    assert_eq!(entry.category, "Graphics not in project");
    assert_eq!(
        entry.message,
        "The graphics library Map Tiles is not in this project, so its graphics cannot be checked"
    );
    assert_eq!(entry.location, "Map Tiles");
    assert!(
        entry.detail.is_empty(),
        "no raw gfx path in the row: {}",
        entry.detail
    );

    // Activating the warning offers the normal Import dialog.
    h.send(Msg::Problems(ProblemsMsg::Activate(row)));
    h.paint();
    assert!(
        h.app().import_dialog.is_some(),
        "activating the warning opens Import to add the client graphics"
    );
}

#[test]
fn r6_missing_graphics_library_screenshots_both_sizes() {
    for (width, height, label) in [(1024, 768, "1024x768"), (1920, 1080, "1920x1080")] {
        let Some(server) = eostudio_testdata::server() else {
            eprintln!("skipping r6_missing_graphics_library_screenshots: server test data missing");
            return;
        };
        let temp = TempDir::new(&format!("r6-missing-library-shots-{label}"));
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        fs::create_dir_all(&config).expect("create test config directory");
        import_test_project(&server, &project_dir);
        let _hooks = TestHooks::set(Some(config), Some(project_dir));
        let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
        let deadline = Instant::now() + Duration::from_secs(60);
        while h.app().open.is_none() {
            assert!(Instant::now() < deadline, "project load timed out");
            let _ = h.wait_for_message(Duration::from_millis(100));
        }
        let form = h.app().form;
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui().set_form_bounds(form, __r.x, __r.y, width, height)
        };
        maximize_main_form(&mut h);
        h.paint();
        let problems_panel = h.app().problems_panel;
        h.ui().activate_panel(problems_panel);
        let row = h
            .app()
            .problem_state
            .view
            .iter()
            .position(|entry| entry.location == "Map Tiles")
            .expect("a Map Tiles graphics library Problems row");
        let list = h.app().problem_state.list;
        h.ui()[list].set_selected(Some(row));
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("r6-missing-graphics-{label}.png"));
        // Also capture the way to import the graphics: the row's context menu.
        h.send(Msg::Problems(ProblemsMsg::ContextMenu {
            row,
            point: Point::new(40, 8),
        }));
        h.paint();
        save_app_screenshot(&mut h, &format!("r6-missing-graphics-menu-{label}.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
    }
}

#[test]
fn r6_missing_library_warnings_stay_single_through_incremental_edits() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping r6_missing_library_warnings_stay_single_through_incremental_edits: server test data is missing"
        );
        return;
    };
    let temp = TempDir::new("r6-missing-incremental");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    h.paint();
    let library_counts = |h: &Harness<App>| -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for problem in h.app().problem_state.all() {
            if problem.code == eostudio_core::validate::MISSING_GRAPHICS_LIBRARY
                && let Location::GfxLibrary { file } = &problem.location
            {
                *counts.entry(file.clone()).or_insert(0) += 1;
            }
        }
        counts
    };
    let initial = library_counts(&h);
    assert!(
        !initial.is_empty(),
        "server-only project reports missing libraries"
    );
    assert!(initial.values().all(|count| *count == 1));
    assert!(
        initial.contains_key("gfx023"),
        "Map Items is one missing library"
    );

    let project = h.app().open.as_ref().expect("open").project.clone();
    let item_key = project
        .tables
        .get("items")
        .and_then(|items| items.keys().next().cloned())
        .expect("an item");
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.paint();
    let old_graphic = match project.tables["items"][&item_key].get("graphic_id") {
        Some(Value::Int(value)) => *value,
        _ => 1,
    };
    for step in 0..5 {
        h.send(Msg::Editor(EditorMsg::Int {
            doc: item_doc.clone(),
            path: FieldPath::new("graphic_id"),
            value: old_graphic + step + 1,
        }));
        h.paint();
        h.run_timers_after(Duration::from_millis(300));
        h.paint();
    }
    let after_items = library_counts(&h);
    assert_eq!(
        after_items, initial,
        "editing items five times keeps one warning per library"
    );

    let map_key = project.map_documents.keys().next().cloned().expect("a map");
    let map_doc = DocKey::Map(map_key);
    h.send(Msg::Document(DocumentMsg::Open(map_doc.clone())));
    h.paint();
    h.send(Msg::Map(MapMsg::HeaderEdit {
        doc: map_doc,
        path: FieldPath::new("fill_tile"),
        value: Value::Int(2),
        coalesce: false,
    }));
    h.paint();
    h.run_timers_after(Duration::from_millis(300));
    h.paint();
    assert_eq!(
        library_counts(&h),
        initial,
        "a map edit keeps one warning per library"
    );

    h.send(Msg::Menu(MenuMsg::Validate));
    h.run_timers_after(Duration::from_millis(500));
    h.paint();
    h.paint();
    assert_eq!(
        library_counts(&h),
        initial,
        "a full check still shows one warning per absent library"
    );
}

#[test]
fn r5_used_by_shows_several_rows_at_1024() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r5-used-by-rows", 1024, 768)
    else {
        eprintln!("skipping r5_used_by_shows_several_rows_at_1024: test data is missing");
        return;
    };
    let file = ["gfx003", "gfx004", "gfx006", "gfx007"]
        .into_iter()
        .find(|file| !project.gfx_ids(file).is_empty())
        .expect("a map graphics library");
    let doc = DocKey::Gfx(file.to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    let row = {
        let gfx = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.gfx.as_ref())
            .expect("graphics document");
        gfx.entries
            .iter()
            .enumerate()
            .find_map(|(index, _entry)| {
                let usages = gfx.usage.get(index).map_or(0, Vec::len);
                (usages >= 4).then(|| {
                    gfx.visible
                        .iter()
                        .position(|visible| *visible == index)
                        .unwrap_or(index)
                })
            })
            .expect("an entry used by several records or maps")
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: doc.clone(),
        row,
    }));
    h.paint();
    h.paint();
    let gfx = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gfx.as_ref())
        .expect("graphics document");
    let scroll = gfx.used_by_scroll;
    let panel = gfx.used_by;
    let links = gfx.usage_links.clone();
    let preview = gfx.preview;
    let scroll_rect = h.widget_rect(scroll).expect("Used by list visible");
    let panel_rect = h.widget_rect(panel).expect("Used by panel visible");
    let preview_rect = h.widget_rect(preview).expect("preview visible");
    assert!(
        links.len() >= 4,
        "the selected entry is used by several records: {}",
        links.len()
    );
    assert!(
        scroll_rect.height >= 3 * 20,
        "Used By shows several rows at 1024: scroll {scroll_rect:?} in panel {panel_rect:?}"
    );
    assert!(
        panel_rect.y >= preview_rect.bottom(),
        "Used By sits below the preview without overlap: preview {preview_rect:?}, panel {panel_rect:?}"
    );
    assert!(
        scroll_rect.height >= panel_rect.height - 24,
        "Used By uses the free height below the preview: scroll {scroll_rect:?}, panel {panel_rect:?}"
    );

    // A single usage gets the same free height and needs no tiny scroll bar.
    let single_row = {
        let gfx = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.gfx.as_ref())
            .expect("graphics document");
        gfx.entries
            .iter()
            .enumerate()
            .find_map(|(index, _)| {
                (gfx.usage.get(index).map_or(0, Vec::len) == 1).then(|| {
                    gfx.visible
                        .iter()
                        .position(|visible| *visible == index)
                        .unwrap_or(index)
                })
            })
            .expect("an entry used by one record")
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: doc.clone(),
        row: single_row,
    }));
    h.paint();
    h.paint();
    let gfx = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gfx.as_ref())
        .expect("graphics document");
    let scroll = gfx.used_by_scroll;
    let panel = gfx.used_by;
    let link = *gfx.usage_links.first().expect("one usage link");
    let scroll_rect = h.widget_rect(scroll).expect("Used by list visible");
    let panel_rect = h.widget_rect(panel).expect("Used by panel visible");
    let link_rect = h.widget_rect(link).expect("usage link visible");
    assert_eq!(gfx.usage_links.len(), 1);
    assert!(
        scroll_rect.height >= 100 && scroll_rect.height >= panel_rect.height - 24,
        "one usage still gets the free height below: scroll {scroll_rect:?}, panel {panel_rect:?}"
    );
    assert!(
        link_rect.bottom() <= scroll_rect.bottom() - 4,
        "one usage fits the list without a tiny scroll bar: link {link_rect:?}, scroll {scroll_rect:?}"
    );
}

#[test]
fn r7_interface_thumbnails_are_keyed_per_resource() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-interface-keyed") else {
        eprintln!("skipping r7_interface_thumbnails_are_keyed_per_resource: test data is missing");
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    h.paint();
    for (file, resource, keyed) in [
        ("gfx002", 124u32, true),
        ("gfx002", 125, false),
        ("gfx002", 140, true),
        ("gfx002", 127, false),
        ("gfx001", 104, true),
        ("gfx001", 101, false),
    ] {
        if !project.gfx_ids(file).contains(&resource) {
            continue;
        }
        let entry = gfx_lib::GfxEntry {
            id: resource,
            resources: vec![resource],
        };
        let image = crate::gfx_preview::entry_thumbnail(&project, &source, file, &entry)
            .unwrap_or_else(|| panic!("{file} #{resource} thumbnail"));
        let pixels = image.rgba().as_chunks::<4>().0;
        if keyed {
            assert!(
                pixels.iter().any(|pixel| pixel[3] == 0),
                "{file} #{resource} is see-through in the client"
            );
        } else {
            assert!(
                pixels.iter().all(|pixel| pixel[3] == 255),
                "{file} #{resource} stays opaque on black"
            );
        }
    }
}

#[test]
fn large_icon_captions_are_readable_in_classic_xp_and_vista() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping large-icon caption test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping large-icon caption test: client test data is missing");
        return;
    };
    let cell_w = crate::gfx_doc::GFX_CELL_WIDTH;
    let cell_h = crate::gfx_doc::GFX_CELL_HEIGHT;
    for (theme, scheme) in [
        ("Classic", "Windows Standard"),
        ("XP", "Luna Blue"),
        ("Vista", "Aero Basic"),
    ] {
        let temp = TempDir::new(&format!("r12-large-icons-{theme}"));
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        fs::create_dir_all(&config).expect("config dir");
        import_test_project_with_client(&server, &client_dir, &project_dir);
        let _hooks = TestHooks::set(Some(config), Some(project_dir));
        Settings {
            theme: theme.to_owned(),
            color_scheme: scheme.to_owned(),
            reopen_last_project: true,
            ..Settings::default()
        }
        .save()
        .expect("seed theme settings");
        let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
        let deadline = Instant::now() + Duration::from_secs(60);
        while h.app().open.is_none() {
            assert!(Instant::now() < deadline, "project load timed out");
            let _ = h.wait_for_message(Duration::from_millis(100));
        }
        h.paint();
        let row_h = h.ui().text_size("Ag", false).height.max(1);
        let label_top = crate::gfx_doc::GFX_THUMB_SIZE as i32 + 2;
        assert!(
            label_top + row_h + 2 <= cell_h,
            "{theme}: cell height {cell_h} cannot hold a caption below {label_top} px of icon (line {row_h} px)"
        );

        // NPC graphics library: captions fit on one line in the cell and long
        // names end with an ellipsis instead of losing their tail.
        let doc = DocKey::Gfx("gfx021".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.paint();
        let list = h.app().documents[doc_index(&h, &doc)]
            .gfx
            .as_ref()
            .expect("gfx doc")
            .list;
        assert_eq!(
            h.ui()[list].fixed_large_cell(),
            Some((cell_w, cell_h)),
            "{theme}: NPC library uses the tall caption cell"
        );
        let mut saw_crow = false;
        for row in 0..h.ui()[list].len() {
            let caption = h.ui()[list].item(row).caption().to_owned();
            if caption == "Crow" {
                saw_crow = true;
            }
            assert!(
                !caption.contains('\n'),
                "{theme}: caption {caption:?} stays on one line"
            );
            let width = h.ui().text_size(&caption, false).width;
            assert!(
                width <= cell_w - 6,
                "{theme}: caption {caption:?} is {width} px, cell label area is {} px",
                cell_w - 6
            );
            assert!(
                !caption.is_empty(),
                "{theme}: NPC library entry has a caption"
            );
        }
        assert!(saw_crow, "{theme}: the NPC library shows Crow's name");
        let long = crate::gfx_doc::large_icon_caption(
            h.ui(),
            "A very long caption that cannot fit into one cell",
            cell_w,
        );
        assert!(
            long.ends_with("..."),
            "{theme}: a long caption ends with an ellipsis: {long:?}"
        );
        assert!(
            h.ui().text_size(&long, false).width <= cell_w - 6,
            "{theme}: the ellipsized caption still fits the cell: {long:?}"
        );
        assert!(!h.ui()[list].item(0).caption().is_empty());
        h.paint();

        // Graphics picker: the same 64 px thumbnails and captions.
        let (item_key, _) = project_item_with_graphic(&h);
        let item_doc = DocKey::Record {
            table: "items".to_owned(),
            key: item_key,
        };
        h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
        h.paint();
        let (picker_button, item_scroll) = {
            let editor = h.app().documents[doc_index(&h, &item_doc)]
                .editor
                .as_ref()
                .expect("item editor");
            (
                *editor
                    .gfx_picker_buttons
                    .get(&FieldPath::new("graphic_id"))
                    .expect("graphic picker button"),
                editor.scroll,
            )
        };
        crate::editor::record::focus_and_reveal(h.ui(), item_scroll, picker_button);
        h.paint();
        h.click_widget(picker_button);
        h.paint();
        let picker_list = h.app().gfx_picker.as_ref().expect("picker open").list;
        assert_eq!(
            h.ui()[picker_list].fixed_large_cell(),
            Some((cell_w, cell_h)),
            "{theme}: picker uses the tall caption cell"
        );
        for row in 0..h.ui()[picker_list].len() {
            let caption = h.ui()[picker_list].item(row).caption().to_owned();
            let width = h.ui().text_size(&caption, false).width;
            assert!(
                width <= cell_w - 6,
                "{theme}: picker caption {caption:?} is {width} px"
            );
        }
        h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
        h.paint();
    }
}

fn project_item_with_graphic(h: &Harness<App>) -> (Key, Value) {
    let project = &h.app().open.as_ref().expect("open project").project;
    project
        .tables
        .get("items")
        .and_then(|items| {
            items
                .iter()
                .find_map(|(key, record)| match record.get("graphic_id") {
                    Some(value @ Value::Int(graphic)) if *graphic > 300 => {
                        Some((key.clone(), value.clone()))
                    }
                    _ => None,
                })
        })
        .expect("an item with a graphic")
}

#[test]
fn r12_combo_effect_target_picks_with_mouse_while_effect_animates() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r12-combo-effect") else {
        eprintln!("skipping r12_combo_effect_target: test data is missing");
        return;
    };
    let effect_doc = DocKey::Gfx("gfx024".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(effect_doc.clone())));
    h.paint();
    h.paint();
    let row = {
        let gfx = h.app().documents[doc_index(&h, &effect_doc)]
            .gfx
            .as_ref()
            .expect("effect document");
        gfx.entries
            .iter()
            .position(|entry| {
                project
                    .client_tables
                    .effect(entry.id.saturating_sub(1) as u8)
                    .is_some_and(|effect| effect.frames >= 2)
            })
            .unwrap_or(0)
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: effect_doc.clone(),
        row,
    }));
    h.paint();
    let combo = h.app().documents[doc_index(&h, &effect_doc)]
        .gfx
        .as_ref()
        .expect("effect document")
        .effect_target_combo
        .expect("effect target list");
    let initial_target = h.app().documents[doc_index(&h, &effect_doc)]
        .gfx
        .as_ref()
        .unwrap()
        .effect_target;
    assert_eq!(initial_target, crate::client_view::EffectTarget::Character);
    open_combo_with_mouse(&mut h, combo);
    let tick = |h: &mut Harness<App>| {
        h.send(Msg::Gfx(GfxMsg::DocFrame {
            doc: effect_doc.clone(),
            since: Duration::from_millis(120),
        }));
    };
    for _ in 0..3 {
        tick(&mut h);
    }
    let npc_row = combo_popup_row_point(&mut h, combo, 1);
    h.pointer_move(npc_row);
    for _ in 0..3 {
        tick(&mut h);
    }
    h.pointer_down();
    for _ in 0..3 {
        tick(&mut h);
    }
    h.pointer_up();
    h.paint();
    assert!(!h.ui()[combo].is_dropped_down());
    {
        let gfx = h.app().documents[doc_index(&h, &effect_doc)]
            .gfx
            .as_ref()
            .unwrap();
        assert_eq!(gfx.effect_target, crate::client_view::EffectTarget::Npc);
        assert_eq!(h.ui()[combo].selected(), Some(1));
    }
    for tick_index in 0..5 {
        tick(&mut h);
        let gfx = h.app().documents[doc_index(&h, &effect_doc)]
            .gfx
            .as_ref()
            .unwrap();
        assert_eq!(
            gfx.effect_target,
            crate::client_view::EffectTarget::Npc,
            "tick {tick_index} keeps the mouse pick"
        );
        assert_eq!(h.ui()[combo].selected(), Some(1));
    }
}

#[test]
fn r12_combo_player_preview_action_and_gender_pick_with_mouse_while_animating() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r12-combo-player") else {
        eprintln!("skipping r12_combo_player_preview: test data is missing");
        return;
    };
    let doc = DocKey::Gfx("gfx008".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    let (action_combo, gender_combo) = {
        let gfx = h.app().documents[doc_index(&h, &doc)]
            .gfx
            .as_ref()
            .expect("bodies document");
        (gfx.action_combo, gfx.gender_combo)
    };
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: doc.clone(),
        row: 0,
    }));
    h.send(Msg::Gfx(GfxMsg::DocGender {
        doc: doc.clone(),
        male: false,
    }));
    h.paint();
    let tick = |h: &mut Harness<App>| {
        h.send(Msg::Gfx(GfxMsg::DocFrame {
            doc: doc.clone(),
            since: Duration::from_millis(120),
        }));
    };
    // Action list: Stand -> Walk with the mouse while the preview plays.
    open_combo_with_mouse(&mut h, action_combo);
    for _ in 0..3 {
        tick(&mut h);
    }
    let walk = combo_popup_row_point(&mut h, action_combo, 1);
    h.pointer_move(walk);
    for _ in 0..3 {
        tick(&mut h);
    }
    h.pointer_down();
    for _ in 0..3 {
        tick(&mut h);
    }
    h.pointer_up();
    h.paint();
    assert!(!h.ui()[action_combo].is_dropped_down());
    for _ in 0..5 {
        tick(&mut h);
        let gfx = h.app().documents[doc_index(&h, &doc)].gfx.as_ref().unwrap();
        assert_eq!(gfx.character_action, eostudio_render::CharacterAction::Walk);
        assert_eq!(h.ui()[action_combo].selected(), Some(1));
    }
    // Gender list: Female -> Male with the mouse while the preview plays.
    open_combo_with_mouse(&mut h, gender_combo);
    for _ in 0..3 {
        tick(&mut h);
    }
    let male = combo_popup_row_point(&mut h, gender_combo, 1);
    h.pointer_move(male);
    for _ in 0..3 {
        tick(&mut h);
    }
    h.pointer_down();
    for _ in 0..3 {
        tick(&mut h);
    }
    h.pointer_up();
    h.paint();
    assert!(!h.ui()[gender_combo].is_dropped_down());
    for _ in 0..5 {
        tick(&mut h);
        let gfx = h.app().documents[doc_index(&h, &doc)].gfx.as_ref().unwrap();
        assert!(gfx.male);
        assert_eq!(h.ui()[gender_combo].selected(), Some(1));
    }
}
