use super::harness::*;
use crate::outfit::{self, OutfitSettings, OutfitSlot};

#[test]
fn f5_item_tabs_fit_help_fixed_lists_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping F5 item test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping F5 item test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f5-item");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = item_for_ref_test(&initial_project);
    let other_item_key = initial_project
        .tables
        .get("items")
        .and_then(|items| {
            items
                .iter()
                .find(|(key, record)| {
                    **key != item_key
                        && matches!(
                            record.get("type"),
                            Some(Value::Enum(name))
                                if matches!(name.as_str(), "Weapon" | "Armor" | "Heal")
                        )
                })
                .or_else(|| items.iter().find(|(key, _)| **key != item_key))
                .map(|(key, _)| key.clone())
        })
        .expect("another item");
    let (shop_key, _shop_name, empty_slot) = initial_project
        .tables
        .get("shops")
        .and_then(|shops| {
            shops.iter().find_map(|(key, record)| {
                let Some(Value::List(crafts)) = record.get("crafts") else {
                    return None;
                };
                let Some(Value::Struct(craft)) = crafts.first() else {
                    return None;
                };
                let Some(Value::List(ingredients)) = craft.get("ingredients") else {
                    return None;
                };
                let empty = ingredients.iter().position(|ingredient| {
                    let Value::Struct(row) = ingredient else {
                        return false;
                    };
                    let amount_empty = matches!(row.get("amount"), Some(Value::Int(0)) | None);
                    let item_empty = match row.get("item_id") {
                        None | Some(Value::Int(0)) | Some(Value::Ref(RefValue::None)) => true,
                        Some(Value::Ref(RefValue::Key(key))) => key.as_str().is_empty(),
                        _ => false,
                    };
                    amount_empty && item_empty
                })?;
                let name = match record.get("name") {
                    Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
                    _ => key.as_str().to_owned(),
                };
                Some((key.clone(), name, empty))
            })
        })
        .expect("a shop whose first craft has an empty ingredient slot");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let (icon_viewport, ground_viewport, character_viewport) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("item document");
        let editor = document.editor.as_ref().expect("record editor");
        let Some(RecordPreview::Item(preview)) = editor.preview.as_ref() else {
            panic!("item preview");
        };
        (
            preview.icon_viewport,
            preview.ground_viewport,
            preview.character_viewport,
        )
    };
    assert!(
        !h.ui()[icon_viewport].renderer().scene().sprites.is_empty(),
        "item icon preview has sprites"
    );
    assert!(
        !h.ui()[ground_viewport]
            .renderer()
            .scene()
            .sprites
            .is_empty(),
        "item ground preview has sprites"
    );
    assert!(
        !h.ui()[character_viewport]
            .renderer()
            .scene()
            .sprites
            .is_empty(),
        "item equipment preview has sprites"
    );

    let (captions, active, scroll, subtype_widget, special_widget, size_widget, name_edit) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("item document");
        let editor = document.editor.as_ref().expect("record editor");
        let subtype_widget = match editor.fields.get(&FieldPath::new("subtype")) {
            Some(FieldBinding::Enum { widget, .. }) => *widget,
            other => panic!("subtype enum binding: {other:?}"),
        };
        let special_widget = match editor.fields.get(&FieldPath::new("special")) {
            Some(FieldBinding::Enum { widget, .. }) => *widget,
            other => panic!("special enum binding: {other:?}"),
        };
        let size_widget = match editor.fields.get(&FieldPath::new("size")) {
            Some(FieldBinding::Enum { widget, .. }) => *widget,
            other => panic!("size enum binding: {other:?}"),
        };
        let name_edit = match editor.fields.get(&FieldPath::new("name")) {
            Some(FieldBinding::Str { widget }) => *widget,
            other => panic!("name binding: {other:?}"),
        };
        (
            editor.tab_captions(),
            editor.active_tab_caption(),
            editor.tab_scroll("General").expect("General tab scroll"),
            subtype_widget,
            special_widget,
            size_widget,
            name_edit,
        )
    };
    let expected = ["General", "Stats"];
    assert_eq!(captions, expected, "item tabs: {captions:?}");
    assert_eq!(active, "General");

    // General holds the General, Requirements and Equipment sections on one page.
    let (general_sections, scroll_rect) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("item document");
        let editor = document.editor.as_ref().expect("record editor");
        (
            editor.tab_layouts[0]
                .sections
                .iter()
                .map(|section| section.caption.clone())
                .collect::<Vec<_>>(),
            h.widget_rect(scroll)
                .expect("General tab scroll box visible"),
        )
    };
    assert_eq!(
        general_sections,
        vec!["General", "Requirements", "Equipment"]
    );
    h.ui()[scroll].scroll_to(Point::new(0, 1000));
    let _ = h.render();
    let size_rect = h
        .widget_rect(size_widget)
        .expect("inventory size widget visible");
    assert!(
        size_rect.bottom() <= scroll_rect.bottom() + 200,
        "inventory size widget is reachable: {size_rect:?} in {scroll_rect:?}"
    );
    h.ui()[scroll].scroll_to(Point::new(0, 0));

    // Wide editors flow scalar fields into two columns, then reflow to one.
    h.send(Msg::Editor(EditorMsg::Resize {
        doc: doc.clone(),
        width: 1200,
    }));
    let _ = h.render();
    let wide_subtype = h.widget_rect(subtype_widget).expect("subtype visible");
    let wide_special = h.widget_rect(special_widget).expect("special visible");
    assert!(
        wide_special.x > wide_subtype.x && wide_special.y == wide_subtype.y,
        "two columns when wide: {wide_subtype:?} vs {wide_special:?}"
    );
    h.send(Msg::Editor(EditorMsg::Resize {
        doc: doc.clone(),
        width: 850,
    }));
    let _ = h.render();
    let narrow_subtype = h.widget_rect(subtype_widget).expect("subtype visible");
    let narrow_special = h.widget_rect(special_widget).expect("special visible");
    assert_eq!(narrow_special.x, narrow_subtype.x, "one column when narrow");
    assert!(narrow_special.y > narrow_subtype.y);

    // The description pane follows the focused field and wraps its help text.
    focus_with_tab(&mut h, subtype_widget);
    let (title, body) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("item editor")
        .help_text();
    assert_eq!(title, "Subtype");
    assert!(
        body.contains("Extra item class"),
        "focused field help body: {body}"
    );

    // Selecting a tab with no focused field shows the tab's description.
    select_doc_tab(&mut h, &doc, "Stats");
    let stats_help = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("item editor")
        .help_text();
    assert!(
        stats_help
            .1
            .contains("Items: equipment, consumables and special items."),
        "tab description empty state: {stats_help:?}"
    );
    let other_doc = DocKey::Record {
        table: "items".to_owned(),
        key: other_item_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(other_doc.clone())));
    let other_active = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == other_doc)
        .and_then(|document| document.editor.as_ref())
        .expect("second item editor")
        .active_tab_caption();
    assert_eq!(other_active, "Stats", "last item tab is remembered");

    // Screenshot the item editor on its General tab with field help visible.
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    select_doc_tab(&mut h, &doc, "General");
    focus_with_tab(&mut h, name_edit);
    save_app_screenshot(&mut h, "f5-item.png");

    // Spell editor: General, Effect, Combat tabs and a screenshot.
    let project = h.app().open.as_ref().expect("project").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let spell_key = scan_spell_with_effect(&project, &source).expect("a spell with an effect");
    let spell_doc = DocKey::Record {
        table: "spells".to_owned(),
        key: spell_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(spell_doc.clone())));
    let _ = h.render();
    let spell_viewport = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == spell_doc)
            .expect("spell document");
        let editor = document.editor.as_ref().expect("spell editor");
        let Some(RecordPreview::Spell(preview)) = editor.preview.as_ref() else {
            panic!("spell preview");
        };
        preview.viewport
    };
    assert!(
        !h.ui()[spell_viewport].renderer().scene().sprites.is_empty(),
        "spell effect preview has sprites"
    );
    let spell_captions = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == spell_doc)
        .and_then(|document| document.editor.as_ref())
        .expect("spell editor")
        .tab_captions();
    assert_eq!(
        spell_captions,
        vec!["General".to_owned(), "Combat".to_owned()],
        "spell tabs: {spell_captions:?}"
    );
    let spell_name = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == spell_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| match editor.fields.get(&FieldPath::new("name")) {
            Some(FieldBinding::Str { widget }) => Some(*widget),
            _ => None,
        })
        .expect("spell name widget");
    focus_with_tab(&mut h, spell_name);
    save_app_screenshot(&mut h, "f5-spell.png");

    // Shop craft ingredients are slot columns in the crafts grid: the four
    // item/amount pairs, with an empty slot shown as quiet empty cells.
    let shop_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::SectionTab {
        doc: shop_doc.clone(),
        tab: 0,
        section: 1,
    }));
    let _ = h.render();
    let crafts_grid = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == shop_doc)
            .expect("shop document");
        let editor = document.editor.as_ref().expect("shop editor");
        assert!(
            !editor
                .grids
                .contains_key(&FieldPath::new("crafts[0].ingredients")),
            "no second nested ingredients grid"
        );
        let binding = editor
            .grids
            .get(&FieldPath::new("crafts"))
            .expect("crafts grid");
        let labels: Vec<&str> = binding
            .columns
            .iter()
            .map(|column| column.label.as_str())
            .collect();
        assert_eq!(
            labels,
            vec![
                "Crafted item",
                "Ingredient 1",
                "\u{00d7}",
                "Ingredient 2",
                "\u{00d7}",
                "Ingredient 3",
                "\u{00d7}",
                "Ingredient 4",
                "\u{00d7}"
            ]
        );
        binding.grid
    };
    assert_eq!(
        h.ui()[crafts_grid].cell(0, 1 + empty_slot * 2),
        "",
        "empty slot item cell is quiet"
    );
    assert_eq!(
        h.ui()[crafts_grid].cell(0, 2 + empty_slot * 2),
        "",
        "empty slot amount cell is quiet"
    );
    let _ = h.render();
    save_app_screenshot(&mut h, "f5-shop-crafts.png");
}

#[test]
fn item_equipment_preview_and_spell_preview_snapshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping item/spell preview test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping item/spell preview test: client test data is missing");
        return;
    };
    let temp = TempDir::new("a9-previews");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().unwrap().project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let item_key = scan_equipment_item(&project, &source).expect("an equipment item");
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.render();
    let (has_equipment, icon_viewport, ground_viewport, char_viewport) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == item_doc)
            .expect("item document");
        let editor = document.editor.as_ref().expect("item editor");
        let RecordPreview::Item(item) = editor.preview.as_ref().expect("item preview") else {
            panic!("item preview");
        };
        (
            item.state.borrow().equipment.is_some(),
            item.icon_viewport,
            item.ground_viewport,
            item.character_viewport,
        )
    };
    let old_item_graphic = match project.tables["items"][&item_key].get("graphic_id") {
        Some(Value::Int(value)) => *value,
        other => panic!("item graphic: {other:?}"),
    };
    let expected_icon = eostudio_render::effects::inventory_icon(old_item_graphic)
        .expect("item icon")
        .0;
    assert!(has_equipment);
    assert!(!h.ui()[icon_viewport].renderer().scene().sprites.is_empty());
    assert!(h.ui()[char_viewport].is_visible());
    assert!(
        h.ui()[icon_viewport]
            .renderer()
            .scene()
            .sprites
            .iter()
            .any(|sprite| sprite.src == expected_icon),
        "inventory icon scene"
    );
    assert!(
        !h.ui()[ground_viewport]
            .renderer()
            .scene()
            .sprites
            .is_empty(),
        "ground graphic scene"
    );
    let char_scene_before = h.ui()[char_viewport].renderer().scene().clone();
    assert!(
        !char_scene_before.sprites.is_empty(),
        "character preview has sprites"
    );
    h.send(Msg::Preview(PreviewMsg::ItemDirection {
        doc: item_doc.clone(),
        direction: Direction::Left,
    }));
    assert_ne!(
        h.ui()[char_viewport].renderer().scene(),
        &char_scene_before,
        "direction button updates the character preview"
    );
    // Editing the graphic field updates the icon and ground scenes live.
    let new_item_graphic = (1..=1000)
        .find(|graphic| {
            *graphic != old_item_graphic
                && eostudio_render::effects::inventory_icon(*graphic)
                    .is_some_and(|(bitmap, _)| source.size(bitmap).is_some())
        })
        .expect("another item graphic");
    let item_icon_src = |h: &mut Harness<App>| {
        h.ui()[icon_viewport]
            .renderer()
            .scene()
            .sprites
            .last()
            .expect("inventory icon sprite")
            .src
    };
    let old_icon_src = item_icon_src(&mut h);
    assert_eq!(old_icon_src, expected_icon);
    h.send(Msg::Editor(EditorMsg::Int {
        doc: item_doc.clone(),
        path: FieldPath::new("graphic_id"),
        value: new_item_graphic,
    }));
    let new_icon_src = item_icon_src(&mut h);
    assert_ne!(new_icon_src, old_icon_src);
    assert_eq!(
        new_icon_src,
        eostudio_render::effects::inventory_icon(new_item_graphic)
            .expect("icon")
            .0
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    assert_eq!(item_icon_src(&mut h), old_icon_src);

    let scratch = review_dir();
    h.render()
        .save_png(&scratch.join("a9-item.png"))
        .expect("save a9-item.png");

    let spell_key = scan_spell_with_effect(&project, &source).expect("a spell with an effect");
    let spell_doc = DocKey::Record {
        table: "spells".to_owned(),
        key: spell_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(spell_doc.clone())));
    h.render();
    let (spell_playing, spell_looping, spell_viewport) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == spell_doc)
            .expect("spell document");
        let editor = document.editor.as_ref().expect("spell editor");
        let RecordPreview::Spell(spell) = editor.preview.as_ref().expect("spell preview") else {
            panic!("spell preview");
        };
        let state = spell.state.borrow();
        (state.playing, state.looping, spell.viewport)
    };
    assert!(spell_playing);
    assert!(spell_looping);
    assert!(!h.ui()[spell_viewport].renderer().scene().sprites.is_empty());
    let frame0 = h.ui()[spell_viewport].renderer().scene().clone();
    h.send(Msg::Preview(PreviewMsg::Frame {
        doc: spell_doc.clone(),
        part: crate::msg::PreviewPart::Spell,
        since: Duration::from_millis(120),
    }));
    let frame1 = h.ui()[spell_viewport].renderer().scene().clone();
    assert_ne!(frame1, frame0, "spell preview advances frames");
    // Editing the effect graphic field rebuilds the preview.
    let old_spell_graphic = match project.tables["spells"][&spell_key].get("graphic_id") {
        Some(Value::Int(value)) => *value,
        other => panic!("spell effect graphic: {other:?}"),
    };
    let new_spell_graphic = (1..=34)
        .find(|graphic| {
            *graphic != old_spell_graphic
                && eostudio_render::effects::effect_preview_scene(*graphic, 0, 220, 200, &source)
                    .sprites
                    .iter()
                    .any(|sprite| source.size(sprite.src).is_some())
        })
        .expect("another spell effect");
    h.send(Msg::Editor(EditorMsg::Int {
        doc: spell_doc.clone(),
        path: FieldPath::new("graphic_id"),
        value: new_spell_graphic,
    }));
    assert_ne!(h.ui()[spell_viewport].renderer().scene(), &frame1);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.render()
        .save_png(&scratch.join("a9-spell.png"))
        .expect("save a9-spell.png");
}

#[test]
fn w1_item_editor_layout_fits_and_fills_both_sizes_and_screenshots() {
    for (width, height, size) in [(1024, 768, "1024x768"), (1920, 1080, "1920x1080")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("w1-item-{size}"), width, height)
        else {
            eprintln!("skipping w1_item_editor_layout: test data is missing");
            return;
        };
        let item_key = m46_item_for_screenshot(&project);
        let doc = m47_v1_open_record(&mut h, "items", &item_key);
        w2_settle_thumbs(&mut h);
        select_doc_tab(&mut h, &doc, "General");
        w2_scroll_top(&mut h, &doc);
        let _ = h.render();
        assert_editor_layout_fits(&mut h, &doc, &format!("item {size}"));
        let editor = w2_editor(&h, &doc);
        let preview_rect = h
            .widget_rect(editor.preview.as_ref().expect("item preview").group())
            .expect("item preview group visible");
        assert!(
            preview_rect.height <= 170,
            "item preview stays compact at {size}: {preview_rect:?}"
        );
        let class_ref = ref_field_binding(h.app(), &doc, &FieldPath::new("class_requirement"));
        assert_ref_picker_framed(&h, &class_ref, &format!("item {size} class requirement"));
        save_app_screenshot(&mut h, &format!("w1-layout-{size}-item.png"));
    }
}

#[test]
fn w7_item_equipment_preview_shows_appearance_and_poses_with_selected_state() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("w7-item-preview") else {
        eprintln!("skipping w7_item_equipment_preview: test data is missing");
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let item_key = scan_equipment_item(&project, &source).expect("an equipment item");
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let (char_viewport, direction_buttons, pose_buttons, controls_panel, outfit_button) = {
        let editor = w2_editor(&h, &doc);
        let Some(RecordPreview::Item(item)) = editor.preview.as_ref() else {
            panic!("item preview");
        };
        (
            item.character_viewport,
            item.direction_buttons,
            item.pose_buttons,
            item.controls_panel,
            item.outfit_button,
        )
    };
    assert!(
        h.ui()[controls_panel].is_visible(),
        "pose and outfit controls visible"
    );
    h.click_widget(outfit_button);
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app().outfit_dialog.is_some(),
        "Outfit... opens the Preview Outfit dialog"
    );
    close_outfit_dialog(&mut h);
    let mut current = h.ui()[char_viewport].renderer().scene().clone();
    assert!(
        !current.sprites.is_empty(),
        "equipment preview renders a character"
    );

    // Direction is a toggle group with exactly the current direction checked.
    for (index, button) in direction_buttons.iter().enumerate() {
        assert_eq!(
            h.ui()[*button].is_checked(),
            Direction::ALL[index] == Direction::Down,
            "only Down starts checked"
        );
    }
    h.send(Msg::Preview(PreviewMsg::ItemDirection {
        doc: doc.clone(),
        direction: Direction::Left,
    }));
    let _ = h.render();
    assert!(h.ui()[direction_buttons[1]].is_checked());
    assert!(!h.ui()[direction_buttons[0]].is_checked());
    let left_scene = h.ui()[char_viewport].renderer().scene().clone();
    assert_ne!(left_scene, current, "direction changes the rendered body");
    current = left_scene;
    h.send(Msg::Preview(PreviewMsg::ItemDirection {
        doc: doc.clone(),
        direction: Direction::Down,
    }));
    let _ = h.render();

    // Walk, attack and sit poses are toggle buttons; each changes the frame
    // and leaves exactly its own button selected.
    for (index, action) in [
        eostudio_render::CharacterAction::Walk,
        eostudio_render::CharacterAction::Attack,
        eostudio_render::CharacterAction::SitChair,
        eostudio_render::CharacterAction::SitFloor,
    ]
    .into_iter()
    .enumerate()
    {
        let button_index = index + 1;
        h.send(Msg::Preview(PreviewMsg::ItemAction {
            doc: doc.clone(),
            action,
        }));
        let _ = h.render();
        let scene = h.ui()[char_viewport].renderer().scene().clone();
        assert_ne!(
            scene, current,
            "pose {action:?} renders a different frame than the previous pose"
        );
        current = scene;
        for (pose_index, button) in pose_buttons.iter().enumerate() {
            assert_eq!(
                h.ui()[*button].is_checked(),
                pose_index == button_index,
                "pose {action:?} checks only its own button"
            );
        }
    }
    // Restore standing for the appearance checks.
    h.send(Msg::Preview(PreviewMsg::ItemAction {
        doc: doc.clone(),
        action: eostudio_render::CharacterAction::Stand,
    }));
    let _ = h.render();
    current = h.ui()[char_viewport].renderer().scene().clone();
    assert!(h.ui()[pose_buttons[0]].is_checked());
    assert!(
        !pose_buttons[1..]
            .iter()
            .any(|button| h.ui()[*button].is_checked()),
        "Stand is checked alone"
    );

    // Gender choice changes the rendered character and follows the combo.
    h.send(Msg::Preview(PreviewMsg::ItemGender {
        doc: doc.clone(),
        male: true,
    }));
    let _ = h.render();
    assert_eq!(
        h.app().bitmaps.as_ref().unwrap().project_outfit().male,
        Some(true)
    );
    let male_scene = h.ui()[char_viewport].renderer().scene().clone();
    assert_ne!(male_scene, current, "male body renders differently");
    current = male_scene;

    // Skin rows come from the gfx008 StandSheet (12 skins in 0.3.29K, 7 in
    // the 0.0.28 art; `docs/rendering/actors.md` §2.2).
    assert!(crate::gfx_preview::body_skins(&source) >= 7);
    h.send(Msg::Preview(PreviewMsg::ItemSkin {
        doc: doc.clone(),
        skin: 3,
    }));
    let _ = h.render();
    assert_eq!(h.app().bitmaps.as_ref().unwrap().project_outfit().skin, 3);
    let skin_scene = h.ui()[char_viewport].renderer().scene().clone();
    assert_ne!(skin_scene, current, "skin row changes the body crop");
    current = skin_scene;

    // Hair style and colour select layers from the gendered hair library
    // (`40*hair_style + 4*hair_color + 61`; `K/Sys_players.cpp:544`).
    h.send(Msg::Preview(PreviewMsg::ItemHair {
        doc: doc.clone(),
        style: 1,
    }));
    let _ = h.render();
    assert_eq!(
        h.app()
            .bitmaps
            .as_ref()
            .unwrap()
            .project_outfit()
            .hair_style,
        1
    );
    let hair_scene = h.ui()[char_viewport].renderer().scene().clone();
    assert_ne!(hair_scene, current, "hair style adds hair layers");
    current = hair_scene;
    h.send(Msg::Preview(PreviewMsg::ItemHairColour {
        doc: doc.clone(),
        colour: 1,
    }));
    let _ = h.render();
    assert_eq!(
        h.app()
            .bitmaps
            .as_ref()
            .unwrap()
            .project_outfit()
            .hair_color,
        1
    );
    let colour_scene = h.ui()[char_viewport].renderer().scene().clone();
    assert_ne!(colour_scene, current, "hair color changes the hair sheet");

    assert_editor_layout_fits(&mut h, &doc, "w7 item equipment preview");
}

#[test]
fn w7_item_equipment_preview_screenshots_both_sizes() {
    for (width, height, label) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("w7-item-shot-{label}"), width, height)
        else {
            eprintln!("skipping w7_item_equipment_preview_screenshots: test data is missing");
            return;
        };
        let source = h.app().bitmaps.clone().expect("bitmap source");
        let item_key = scan_equipment_item(&project, &source).expect("equipment item");
        let doc = m47_v1_open_record(&mut h, "items", &item_key);
        w2_settle_thumbs(&mut h);
        h.send(Msg::Preview(PreviewMsg::ItemDirection {
            doc: doc.clone(),
            direction: Direction::Left,
        }));
        h.send(Msg::Preview(PreviewMsg::ItemAction {
            doc: doc.clone(),
            action: eostudio_render::CharacterAction::Attack,
        }));
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("w7-graphics-{label}-item.png"));
    }
}

#[test]
fn r3_paint_hat_item_with_hair_style_preview_screenshot() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r3-paint-hat-item-hair", 1024, 768)
    else {
        eprintln!(
            "skipping r3_paint_hat_item_with_hair_style_preview_screenshot: test data is missing"
        );
        return;
    };
    let schema = project.schema("items").expect("items schema");
    let mut candidates: Vec<(eostudio_core::keys::Key, eostudio_render::DollGraphic)> = Vec::new();
    for (key, record) in project
        .tables
        .get("items")
        .into_iter()
        .flat_map(|items| items.iter())
    {
        let Some(kind) = project.item_paperdoll(record) else {
            continue;
        };
        let Some(slot) = eostudio_render::EquipSlot::from_sheet_kind(kind) else {
            continue;
        };
        if slot != eostudio_render::EquipSlot::Hat {
            continue;
        }
        let Some(doll) = eostudio_render::doll_from_item(record, schema, slot) else {
            continue;
        };
        candidates.push((key.clone(), doll));
    }
    assert!(
        !candidates.is_empty(),
        "the test project has a hat equipment item"
    );
    candidates.sort_by(|(a, _), (b, _)| a.as_str().cmp(b.as_str()));
    let (item_key, doll) = candidates
        .iter()
        .find(|(_, doll)| !doll.hair_hidden() && !doll.hair_over_hat())
        .cloned()
        .unwrap_or_else(|| candidates[0].clone());
    assert_eq!(doll.slot, Some(eostudio_render::EquipSlot::Hat));
    let doc = m47_v1_open_record(&mut h, "items", &item_key);
    let _ = h.render();
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    h.send(Msg::Preview(PreviewMsg::ItemHair {
        doc: doc.clone(),
        style: 1,
    }));
    h.send(Msg::Preview(PreviewMsg::ItemHairColour {
        doc: doc.clone(),
        colour: 1,
    }));
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &doc);
    let RecordPreview::Item(preview) = editor.preview.as_ref().expect("item preview") else {
        panic!("item preview");
    };
    let scene = h.ui()[preview.character_viewport]
        .renderer()
        .scene()
        .clone();
    assert!(
        scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX),
        "the item preview draws the composed character cell"
    );
    save_app_screenshot(&mut h, "r3-paint-hat-item-hair.png");
}

pub(super) fn outfit_slot_candidates(
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    slot: OutfitSlot,
) -> Vec<Key> {
    let Some(schema) = project.schema("items") else {
        return Vec::new();
    };
    let Some(items) = project.tables.get("items") else {
        return Vec::new();
    };
    let mut keys: Vec<&Key> = items.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    let mut out = Vec::new();
    for key in keys {
        let Some(record) = items.get(key) else {
            continue;
        };
        if project.item_paperdoll(record) != Some(slot.sheet_kind()) {
            continue;
        }
        let Some(doll) = eostudio_render::doll_from_item(record, schema, slot.equip_slot()) else {
            continue;
        };
        if doll.value <= 0 {
            continue;
        }
        let equipment = OutfitSettings::default().equipment(project, Some(doll));
        let sprites = eostudio_render::character_sprites(
            eostudio_render::Appearance::default(),
            equipment,
            Direction::Down,
            eostudio_render::CharacterAction::Stand,
            0,
            (0, 0),
            source,
        );
        if sprites
            .iter()
            .any(|sprite| source.size(sprite.src).is_some())
        {
            out.push(key.clone());
        }
    }
    out
}

fn outfit_button_for_item(h: &Harness<App>, doc: &DocKey) -> bevel::Handle<Button<Msg>> {
    let editor = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("open item editor");
    let Some(RecordPreview::Item(item)) = editor.preview.as_ref() else {
        panic!("item preview");
    };
    item.outfit_button
}

fn open_outfit_dialog_with_button(h: &mut Harness<App>, doc: &DocKey) -> bevel::FormId {
    if let Some(dialog) = h.app().outfit_dialog.as_ref() {
        return dialog.form;
    }
    let button = outfit_button_for_item(h, doc);
    h.click_widget(button);
    let _ = h.render();
    let _ = h.render();
    h.app()
        .outfit_dialog
        .as_ref()
        .expect("Preview Outfit dialog opens")
        .form
}

fn close_outfit_dialog(h: &mut Harness<App>) {
    if h.app().outfit_dialog.is_some() {
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        let _ = h.render();
    }
    assert!(
        h.app().outfit_dialog.is_none(),
        "Preview Outfit dialog closes"
    );
}

pub(super) fn pick_outfit_with_picker(
    h: &mut Harness<App>,
    doc: &DocKey,
    project: &Project,
    slot: OutfitSlot,
    key: &Key,
) {
    let opened = h.app().outfit_dialog.is_none();
    let _ = open_outfit_dialog_with_button(h, doc);
    h.send(Msg::Preview(PreviewMsg::ItemOutfitPick {
        doc: doc.clone(),
        slot,
    }));
    let _ = h.render();
    let entries = h
        .app()
        .outfit_dialog
        .as_ref()
        .expect("Preview Outfit dialog open")
        .pick_entries
        .clone();
    assert!(entries.len() > 1, "outfit picker lists items for {slot:?}");
    for entry in entries.iter().skip(1) {
        let entry_key = entry.key.as_ref().expect("item row");
        assert!(
            outfit::item_matches_slot(project, slot, entry_key),
            "outfit picker for {slot:?} lists only matching schema slot items"
        );
    }
    let index = entries
        .iter()
        .position(|entry| entry.key.as_ref() == Some(key))
        .unwrap_or_else(|| panic!("{slot:?} picker contains {}", key.as_str()));
    h.send(Msg::Preview(PreviewMsg::ItemOutfitPicked {
        doc: doc.clone(),
        row: index,
    }));
    let _ = h.render();
    let _ = h.render();
    if opened {
        close_outfit_dialog(h);
    }
}

#[test]
fn r6_outfit_picks_each_piece_with_normal_picker_and_clear() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r6-outfit-pieces", 1024, 768)
    else {
        eprintln!(
            "skipping r6_outfit_picks_each_piece_with_normal_picker_and_clear: test data is missing"
        );
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let candidates: Vec<(OutfitSlot, Vec<Key>)> = OutfitSlot::ALL
        .iter()
        .map(|slot| (*slot, outfit_slot_candidates(&project, &source, *slot)))
        .collect();
    for (slot, keys) in &candidates {
        assert!(!keys.is_empty(), "test data has an item for {slot:?}");
    }
    let base_slot = OutfitSlot::Armor;
    let base_key = candidates[base_slot.index()].1[0].clone();
    let doc = m47_v1_open_record(&mut h, "items", &base_key);
    let _ = h.render();
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    let (character_viewport, outfit_button) = {
        let editor = w2_editor(&h, &doc);
        let Some(RecordPreview::Item(item)) = editor.preview.as_ref() else {
            panic!("item preview");
        };
        (item.character_viewport, item.outfit_button)
    };
    assert!(h.ui()[outfit_button].is_visible());
    let initial_scene = h.ui()[character_viewport].renderer().scene().clone();
    assert!(
        initial_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX)
    );
    let project_key = h.app().current_project_key.clone().expect("project key");

    let mut current_scene = initial_scene.clone();
    for slot in [
        OutfitSlot::Hat,
        OutfitSlot::Boots,
        OutfitSlot::Weapon,
        OutfitSlot::Shield,
    ] {
        let key = candidates[slot.index()].1[0].clone();
        pick_outfit_with_picker(&mut h, &doc, &project, slot, &key);
        assert_eq!(source.project_outfit().key(slot), Some(&key));
        assert_eq!(
            h.app().settings.outfit_for(&project_key).key(slot),
            Some(&key)
        );
        let scene = h.ui()[character_viewport].renderer().scene().clone();
        assert_ne!(
            scene, current_scene,
            "{slot:?} picker choice changes the worn character"
        );
        current_scene = scene;
    }

    // The saved outfit belongs to this project and round-trips through the
    // local settings file.
    let saved = source.project_outfit();
    assert_eq!(h.app().settings.outfit_for(&project_key), saved);
    assert_eq!(Settings::load().outfit_for(&project_key), saved);
    assert!(saved.hat.is_some() && saved.boots.is_some());
    assert!(saved.weapon.is_some() && saved.shield.is_some());

    // Appearance is part of the per-project outfit and updates live too.
    h.send(Msg::Preview(PreviewMsg::ItemGender {
        doc: doc.clone(),
        male: true,
    }));
    h.send(Msg::Preview(PreviewMsg::ItemSkin {
        doc: doc.clone(),
        skin: 1,
    }));
    h.send(Msg::Preview(PreviewMsg::ItemHair {
        doc: doc.clone(),
        style: 1,
    }));
    h.send(Msg::Preview(PreviewMsg::ItemHairColour {
        doc: doc.clone(),
        colour: 1,
    }));
    let _ = h.render();
    let with_appearance = source.project_outfit();
    assert_eq!(with_appearance.male, Some(true));
    assert_eq!(with_appearance.skin, 1);
    assert_eq!(with_appearance.hair_style, 1);
    assert_eq!(with_appearance.hair_color, 1);
    assert_eq!(h.app().settings.outfit_for(&project_key), with_appearance);
    assert_eq!(Settings::load().outfit_for(&project_key), with_appearance);
    assert_ne!(
        h.ui()[character_viewport].renderer().scene(),
        &current_scene,
        "appearance changes update the preview"
    );

    // Clear returns to the piece alone and forgets the project outfit.
    h.send(Msg::Preview(PreviewMsg::ItemOutfitClear {
        doc: doc.clone(),
    }));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(source.project_outfit(), OutfitSettings::default());
    assert_eq!(
        h.app().settings.outfit_for(&project_key),
        OutfitSettings::default()
    );
    assert_eq!(
        Settings::load().outfit_for(&project_key),
        OutfitSettings::default()
    );
    assert_eq!(
        h.ui()[character_viewport].renderer().scene(),
        &initial_scene
    );
    assert_editor_layout_fits(&mut h, &doc, "r6 outfit pieces");
}

#[test]
fn r6_outfit_piece_updates_live_for_every_equipment_slot() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r6-outfit-live", 1024, 768)
    else {
        eprintln!(
            "skipping r6_outfit_piece_updates_live_for_every_equipment_slot: test data is missing"
        );
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let schema = project.schema("items").expect("items schema");
    let candidates: Vec<(OutfitSlot, Vec<Key>)> = OutfitSlot::ALL
        .iter()
        .map(|slot| (*slot, outfit_slot_candidates(&project, &source, *slot)))
        .collect();
    for (slot, keys) in &candidates {
        assert!(!keys.is_empty(), "test data has an item for {slot:?}");
    }
    for slot in OutfitSlot::ALL {
        let key = candidates[slot.index()].1[0].clone();
        let doc = m47_v1_open_record(&mut h, "items", &key);
        let _ = h.render();
        let _ = h.render();
        h.send(Msg::Preview(PreviewMsg::ItemOutfitClear {
            doc: doc.clone(),
        }));
        let _ = h.render();
        let character_viewport = {
            let editor = w2_editor(&h, &doc);
            let Some(RecordPreview::Item(item)) = editor.preview.as_ref() else {
                panic!("item preview");
            };
            item.character_viewport
        };
        let single_scene = h.ui()[character_viewport].renderer().scene().clone();
        let other_slot = OutfitSlot::ALL[(slot.index() + 1) % OutfitSlot::ALL.len()];
        let other_key = candidates[other_slot.index()].1[0].clone();
        pick_outfit_with_picker(&mut h, &doc, &project, other_slot, &other_key);
        let outfit_scene = h.ui()[character_viewport].renderer().scene().clone();
        assert_ne!(
            outfit_scene, single_scene,
            "choosing {other_slot:?} changes the {slot:?} preview"
        );

        let current = h
            .app()
            .open
            .as_ref()
            .expect("project")
            .project
            .tables
            .get("items")
            .and_then(|items| items.get(&key))
            .cloned()
            .expect("current item");
        let field = project
            .item_doll_field(&current)
            .expect("schema doll_field for equipment type")
            .to_owned();
        let old_value = match current.get(&field) {
            Some(Value::Int(value)) => *value,
            other => panic!("doll value: {other:?}"),
        };
        let new_value = candidates[slot.index()]
            .1
            .iter()
            .filter_map(|candidate| {
                let record = project.tables.get("items")?.get(candidate)?;
                eostudio_render::doll_from_item(record, schema, slot.equip_slot())
                    .map(|doll| doll.value)
            })
            .find(|value| *value != old_value)
            .unwrap_or(old_value + 1);
        h.send(Msg::Editor(EditorMsg::Int {
            doc: doc.clone(),
            path: FieldPath::new(field),
            value: new_value,
        }));
        let _ = h.render();
        let _ = h.render();
        let edited_scene = h.ui()[character_viewport].renderer().scene().clone();
        assert_ne!(
            edited_scene, outfit_scene,
            "editing the {slot:?} piece updates its preview live with the outfit"
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        let _ = h.render();
        assert_eq!(
            h.ui()[character_viewport].renderer().scene(),
            &outfit_scene,
            "undo restores the {slot:?} preview live"
        );
    }
}

#[test]
fn r6_outfit_settings_round_trip_per_project() {
    let hat = Key::new("travel_hat").expect("test key");
    let mut settings = Settings::default();
    let outfit = OutfitSettings {
        hat: Some(hat.clone()),
        male: Some(true),
        skin: 2,
        hair_style: 1,
        hair_color: 3,
        ..OutfitSettings::default()
    };
    settings.set_outfit("project-a", outfit.clone());
    assert_eq!(settings.outfit_for("project-a"), outfit);
    assert_eq!(settings.outfit_for("project-b"), OutfitSettings::default());
    let text = toml::to_string(&settings).expect("serialize settings");
    let loaded: Settings = toml::from_str(&text).expect("parse settings");
    assert_eq!(loaded.outfit_for("project-a"), outfit);
    assert_eq!(loaded.outfit_for("project-b"), OutfitSettings::default());
    settings.set_outfit("project-a", OutfitSettings::default());
    assert!(settings.project_outfits.is_empty());
}

#[test]
fn r6_outfit_screenshots_both_sizes() {
    for (width, height, size) in [(1024, 768, "1024x768"), (1920, 1080, "1920x1080")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("r6-outfit-shot-{size}"), width, height)
        else {
            eprintln!("skipping r6_outfit_screenshots_both_sizes: test data is missing");
            return;
        };
        let source = h.app().bitmaps.clone().expect("bitmap source");
        let candidates: Vec<(OutfitSlot, Vec<Key>)> = OutfitSlot::ALL
            .iter()
            .map(|slot| (*slot, outfit_slot_candidates(&project, &source, *slot)))
            .collect();
        let base_slot = OutfitSlot::Armor;
        let base_key = candidates[base_slot.index()].1[0].clone();
        let doc = m47_v1_open_record(&mut h, "items", &base_key);
        let _ = h.render();
        let _ = h.render();
        w2_settle_thumbs(&mut h);
        for slot in [
            OutfitSlot::Hat,
            OutfitSlot::Boots,
            OutfitSlot::Weapon,
            OutfitSlot::Shield,
        ] {
            let key = candidates[slot.index()].1[0].clone();
            pick_outfit_with_picker(&mut h, &doc, &project, slot, &key);
        }
        h.send(Msg::Preview(PreviewMsg::ItemGender {
            doc: doc.clone(),
            male: true,
        }));
        h.send(Msg::Preview(PreviewMsg::ItemSkin {
            doc: doc.clone(),
            skin: 1,
        }));
        h.send(Msg::Preview(PreviewMsg::ItemHair {
            doc: doc.clone(),
            style: 1,
        }));
        h.send(Msg::Preview(PreviewMsg::ItemHairColour {
            doc: doc.clone(),
            colour: 1,
        }));
        let _ = h.render();
        let _ = h.render();
        assert_editor_layout_fits(&mut h, &doc, &format!("r6 outfit {size}"));
        let (outfit_button, preview_group) = {
            let editor = w2_editor(&h, &doc);
            let Some(RecordPreview::Item(item)) = editor.preview.as_ref() else {
                panic!("item preview");
            };
            (item.outfit_button, item.group)
        };
        h.click_widget(outfit_button);
        let _ = h.render();
        let _ = h.render();
        let dialog_form = h
            .app()
            .outfit_dialog
            .as_ref()
            .expect("Preview Outfit dialog open")
            .form;
        let dialog_rect = h.form_rect(dialog_form).expect("dialog rect");
        let group_rect = h.widget_rect(preview_group).expect("preview group rect");
        assert!(
            dialog_rect.x >= group_rect.right()
                || dialog_rect.right() <= group_rect.x
                || dialog_rect.y >= group_rect.bottom()
                || dialog_rect.bottom() <= group_rect.y,
            "dialog {dialog_rect:?} opens beside preview {group_rect:?}, never over it"
        );
        save_app_screenshot(&mut h, &format!("r6-outfit-{size}.png"));

        h.send(Msg::Preview(PreviewMsg::ItemOutfitPick {
            doc: doc.clone(),
            slot: OutfitSlot::Hat,
        }));
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r6-outfit-picker-{size}.png"));
        h.send(Msg::Preview(PreviewMsg::ItemOutfitPickCancelled {
            doc: doc.clone(),
        }));
        let _ = h.render();
        close_outfit_dialog(&mut h);
    }
}

#[test]
fn r6_outfit_kept_per_project_loads_on_reopen() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r6_outfit_kept_per_project_loads_on_reopen: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping r6_outfit_kept_per_project_loads_on_reopen: client data is missing");
        return;
    };
    let temp = TempDir::new("r6-outfit-reopen");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let schema = project.schema("items").expect("items schema");
    let candidate = |slot: OutfitSlot| -> Key {
        let mut keys: Vec<&Key> = project.tables["items"].keys().collect();
        keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
        keys.into_iter()
            .find(|key| {
                let Some(record) = project.tables["items"].get(*key) else {
                    return false;
                };
                project.item_paperdoll(record) == Some(slot.sheet_kind())
                    && eostudio_render::doll_from_item(record, schema, slot.equip_slot())
                        .is_some_and(|doll| doll.value > 0)
            })
            .cloned()
            .unwrap_or_else(|| panic!("test project has an item for {slot:?}"))
    };
    let base_key = candidate(OutfitSlot::Armor);
    let hat_key = candidate(OutfitSlot::Hat);
    let mut outfit = OutfitSettings::default();
    outfit.set(OutfitSlot::Hat, Some(hat_key.clone()));
    outfit.male = Some(true);
    outfit.skin = 2;
    outfit.hair_style = 1;
    outfit.hair_color = 2;
    let project_key = Settings::project_key(&project_dir);
    let mut settings = Settings {
        reopen_last_project: false,
        ..Settings::default()
    };
    settings.set_outfit(&project_key, outfit.clone());
    fs::write(
        config.join("settings.toml"),
        toml::to_string(&settings).expect("serialize settings"),
    )
    .expect("seed settings");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let source = h.app().bitmaps.clone().expect("bitmap source");
    assert_eq!(
        source.project_outfit(),
        outfit,
        "saved project outfit loads when the project reopens"
    );
    let doc = m47_v1_open_record(&mut h, "items", &base_key);
    let _ = h.render();
    let _ = h.render();
    let (character_viewport, state_gender, state_appearance) = {
        let editor = w2_editor(&h, &doc);
        let Some(RecordPreview::Item(item)) = editor.preview.as_ref() else {
            panic!("item preview");
        };
        let state = item.state.borrow();
        (item.character_viewport, state.gender, state.appearance)
    };
    assert_eq!(state_gender, eostudio_render::Gender::Male);
    assert_eq!(state_appearance.skin, 2);
    assert_eq!(state_appearance.hair_style, 1);
    assert_eq!(state_appearance.hair_color, 2);
    assert_eq!(
        source.project_outfit().key(OutfitSlot::Hat),
        Some(&hat_key),
        "saved hat stays selected"
    );
    let scene = h.ui()[character_viewport].renderer().scene();
    assert!(
        scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX),
        "reopened preview draws the saved outfit"
    );
}

fn choose_combo_with_keyboard(
    h: &mut Harness<App>,
    combo: bevel::Handle<bevel::ComboBox<Msg>>,
    target_row: usize,
) {
    assert!(h.has_focus(combo), "combo has keyboard focus");
    h.press_key(InputKey::F(4), Modifiers::NONE);
    let _ = h.render();
    assert!(h.ui()[combo].is_dropped_down(), "F4 drops the combo list");
    h.press_key(InputKey::Home, Modifiers::NONE);
    for _ in 0..target_row {
        h.press_key(InputKey::Down, Modifiers::NONE);
    }
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert!(
        !h.ui()[combo].is_dropped_down(),
        "Enter commits the combo choice"
    );
}

#[test]
fn r6_outfit_dialog_is_real_controls_and_fully_keyboard_operable() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r6-outfit-dialog", 1024, 768)
    else {
        eprintln!(
            "skipping r6_outfit_dialog_is_real_controls_and_fully_keyboard_operable: test data is missing"
        );
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let candidates: Vec<(OutfitSlot, Vec<Key>)> = OutfitSlot::ALL
        .iter()
        .map(|slot| (*slot, outfit_slot_candidates(&project, &source, *slot)))
        .collect();
    for (slot, keys) in &candidates {
        assert!(!keys.is_empty(), "test data has an item for {slot:?}");
    }
    let base_slot = OutfitSlot::Armor;
    let base_key = candidates[base_slot.index()].1[0].clone();
    let doc = m47_v1_open_record(&mut h, "items", &base_key);
    let _ = h.render();
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    let (character_viewport, outfit_button, preview_group) = {
        let editor = w2_editor(&h, &doc);
        let Some(RecordPreview::Item(item)) = editor.preview.as_ref() else {
            panic!("item preview");
        };
        (item.character_viewport, item.outfit_button, item.group)
    };
    let host = w2_editor(&h, &doc).preview_host.expect("preview host");
    let host_rect = h.widget_rect(host).expect("preview host rect");
    assert!(
        host_rect.height <= 170,
        "preview area keeps its old compact height: {host_rect:?}"
    );
    let initial_scene = h.ui()[character_viewport].renderer().scene().clone();

    // Reach Outfit... and open the Preview Outfit dialog using only the keyboard.
    let mut tabs = 0;
    while !h.has_focus(outfit_button) && tabs < 500 {
        h.press_key(InputKey::Tab, Modifiers::NONE);
        tabs += 1;
    }
    assert!(
        h.has_focus(outfit_button),
        "Tab reaches Outfit... (stopped after {tabs} tabs)"
    );
    h.press_key(InputKey::Space, Modifiers::NONE);
    let _ = h.render();
    let _ = h.render();
    let (dialog_form, gender, skin, hair, colour, clear, pieces) = {
        let dialog = h
            .app()
            .outfit_dialog
            .as_ref()
            .expect("Preview Outfit dialog opens");
        (
            dialog.form,
            dialog.gender,
            dialog.skin,
            dialog.hair,
            dialog.colour,
            dialog.clear,
            dialog.pieces.clone(),
        )
    };
    let initial_gender = h.ui()[gender].selection();
    let initial_hair_row = h.ui()[hair].selection();
    assert!(
        h.has_focus(gender),
        "dialog opens with keyboard focus on the Gender combo"
    );
    for (combo, name) in [
        (gender, "Gender"),
        (skin, "Skin"),
        (hair, "Hair"),
        (colour, "Color"),
    ] {
        let accessible = h.accessible(combo).expect("combo accessible info");
        assert_eq!(accessible.role, bevel::Role::ComboBox, "{name} role");
        assert_eq!(accessible.name, name, "{name} accessible name");
    }
    let group_rect = h.widget_rect(preview_group).expect("preview group rect");
    let dialog_rect = h.form_rect(dialog_form).expect("dialog rect");
    assert!(
        dialog_rect.x >= group_rect.right()
            || dialog_rect.right() <= group_rect.x
            || dialog_rect.y >= group_rect.bottom()
            || dialog_rect.bottom() <= group_rect.y,
        "dialog {dialog_rect:?} opens beside preview {group_rect:?}, never over it"
    );
    // The edited Armor piece is a greyed "this item" field.
    let armor = &pieces[OutfitSlot::Armor.index()];
    assert_eq!(h.ui()[armor.none].caption(), "this item");
    assert!(!h.ui()[armor.none].is_enabled(), "this item is grayed");
    assert!(
        !h.ui()[armor.frame].is_enabled(),
        "this item frame is grayed"
    );
    assert!(!h.ui()[armor.focus].is_visible());
    assert!(!h.ui()[armor.link].is_visible());

    let mut current = initial_scene.clone();
    let target_gender = usize::from(initial_gender == Some(0));
    choose_combo_with_keyboard(&mut h, gender, target_gender);
    assert_eq!(source.project_outfit().male, Some(target_gender == 1));
    assert!(
        h.app().outfit_dialog.is_some(),
        "appearance change keeps the dialog open"
    );
    let scene = h.ui()[character_viewport].renderer().scene().clone();
    assert_ne!(
        scene, current,
        "gender changes the preview behind the dialog"
    );
    current = scene;

    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    assert!(h.has_focus(skin), "Tab reaches Skin");
    choose_combo_with_keyboard(&mut h, skin, 1);
    assert_eq!(source.project_outfit().skin, 1);
    let scene = h.ui()[character_viewport].renderer().scene().clone();
    assert_ne!(scene, current, "skin changes the preview behind the dialog");
    current = scene;

    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    assert!(h.has_focus(hair), "Tab reaches Hair");
    choose_combo_with_keyboard(&mut h, hair, 1);
    assert_ne!(
        h.ui()[hair].selection(),
        initial_hair_row,
        "hair choice changes"
    );
    assert!(source.project_outfit().hair_style > 0);
    let scene = h.ui()[character_viewport].renderer().scene().clone();
    assert_ne!(scene, current, "hair changes the preview behind the dialog");
    current = scene;

    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    assert!(h.has_focus(colour), "Tab reaches Color");
    choose_combo_with_keyboard(&mut h, colour, 1);
    assert_eq!(source.project_outfit().hair_color, 1);
    let scene = h.ui()[character_viewport].renderer().scene().clone();
    assert_ne!(
        scene, current,
        "hair color changes the preview behind the dialog"
    );
    current = scene;

    // Tab skips the disabled edited piece and reaches the Hat picker field.
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    let hat = &pieces[OutfitSlot::Hat.index()];
    assert!(
        h.has_focus(hat.focus),
        "Tab skips this item and reaches the Hat field"
    );
    assert_eq!(
        h.accessible(hat.focus).expect("hat accessible").name,
        "Hat piece"
    );
    let hat_keys = &candidates[OutfitSlot::Hat.index()].1;
    let (hat_key, hat_name) = hat_keys
        .iter()
        .find_map(|key| {
            let name = crate::display::record_name(&project, "items", key);
            let count = hat_keys
                .iter()
                .filter(|other| crate::display::record_name(&project, "items", other) == name)
                .count();
            (count == 1).then(|| (key.clone(), name))
        })
        .expect("a uniquely named hat item");
    h.press_key(InputKey::Space, Modifiers::NONE);
    let _ = h.render();
    let dialog_picker = h.app().outfit_dialog.as_ref().expect("dialog open").picker;
    assert!(
        h.ui()[dialog_picker].is_open(),
        "Space on Hat opens the normal record picker"
    );
    h.type_text(&hat_name);
    let _ = h.render();
    h.press_key(InputKey::Home, Modifiers::NONE);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    let _ = h.render();
    assert_eq!(source.project_outfit().key(OutfitSlot::Hat), Some(&hat_key));
    assert!(
        h.app().outfit_dialog.is_some(),
        "picking a piece keeps the dialog open"
    );
    assert!(
        h.has_focus(hat.focus),
        "focus returns to the Hat field after picking"
    );
    let hat_link =
        h.app().outfit_dialog.as_ref().expect("dialog open").pieces[OutfitSlot::Hat.index()].link;
    assert_eq!(
        h.ui()[hat_link].caption(),
        hat_name,
        "the Hat field shows the picked item name"
    );
    assert!(h.ui()[hat_link].is_visible());
    let scene = h.ui()[character_viewport].renderer().scene().clone();
    assert_ne!(scene, current, "picked Hat shows in the preview at once");

    // Tab to Clear and press it from the keyboard.
    let mut tabs = 0;
    while !h.has_focus(clear) && tabs < 20 {
        h.press_key(InputKey::Tab, Modifiers::NONE);
        tabs += 1;
    }
    assert!(h.has_focus(clear), "Tab reaches Clear");
    h.press_key(InputKey::Space, Modifiers::NONE);
    let _ = h.render();
    let _ = h.render();
    assert_eq!(source.project_outfit(), OutfitSettings::default());
    assert!(
        h.app().outfit_dialog.is_some(),
        "Clear keeps the dialog open"
    );
    assert_eq!(
        h.ui()[character_viewport].renderer().scene(),
        &initial_scene,
        "Clear shows the edited piece alone again at once"
    );
    let (clear_after, hat_link, hat_none) = {
        let dialog = h.app().outfit_dialog.as_ref().expect("dialog open");
        let hat = &dialog.pieces[OutfitSlot::Hat.index()];
        (dialog.clear, hat.link, hat.none)
    };
    assert!(
        !h.ui()[clear_after].is_enabled(),
        "Clear is grayed when the outfit is already empty"
    );
    assert!(!h.ui()[hat_link].is_visible());
    assert_eq!(h.ui()[hat_none].caption(), "(none)");

    // Escape closes and returns focus to Outfit...; Enter closes too.
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    let _ = h.render();
    assert!(h.app().outfit_dialog.is_none(), "Escape closes the dialog");
    assert!(
        h.has_focus(outfit_button),
        "focus returns to Outfit... after Escape"
    );
    h.press_key(InputKey::Space, Modifiers::NONE);
    let _ = h.render();
    let _ = h.render();
    let reopened_gender = h
        .app()
        .outfit_dialog
        .as_ref()
        .expect("dialog reopens")
        .gender;
    assert!(h.has_focus(reopened_gender));
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    let _ = h.render();
    assert!(h.app().outfit_dialog.is_none(), "Enter closes the dialog");
    assert!(
        h.has_focus(outfit_button),
        "focus returns to Outfit... after Enter"
    );
    assert_editor_layout_fits(&mut h, &doc, "r6 outfit dialog");
}

#[test]
fn r6_outfit_follows_rename_and_keeps_deleted_key_for_undo() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r6-outfit-rename", 1024, 768)
    else {
        eprintln!(
            "skipping r6_outfit_follows_rename_and_keeps_deleted_key_for_undo: test data is missing"
        );
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let base_key = outfit_slot_candidates(&project, &source, OutfitSlot::Armor)
        .into_iter()
        .next()
        .expect("armor item");
    let hat_key = outfit_slot_candidates(&project, &source, OutfitSlot::Hat)
        .into_iter()
        .next()
        .expect("hat item");
    let doc = m47_v1_open_record(&mut h, "items", &base_key);
    let _ = h.render();
    pick_outfit_with_picker(&mut h, &doc, &project, OutfitSlot::Hat, &hat_key);
    assert_eq!(source.project_outfit().key(OutfitSlot::Hat), Some(&hat_key));
    let project_key = h.app().current_project_key.clone().expect("project key");
    let renamed = Key::new("renamed_hat").expect("key");
    let command = edit::rename_key_command(
        &h.app().open.as_ref().expect("open").project,
        "items",
        &hat_key,
        &renamed,
    )
    .expect("rename command");
    h.send(Msg::Command(CommandMsg::ApplyProjectForTest {
        command,
        coalesce: false,
    }));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        source.project_outfit().key(OutfitSlot::Hat),
        Some(&renamed),
        "outfit follows the renamed item key"
    );
    assert_eq!(
        h.app()
            .settings
            .outfit_for(&project_key)
            .key(OutfitSlot::Hat),
        Some(&renamed)
    );
    let command = edit::delete_record_command(
        &h.app().open.as_ref().expect("open").project,
        "items",
        &renamed,
    )
    .expect("delete command");
    h.send(Msg::Command(CommandMsg::ApplyProjectForTest {
        command,
        coalesce: false,
    }));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        source.project_outfit().key(OutfitSlot::Hat),
        Some(&renamed),
        "deleting the item keeps its key in the outfit"
    );
    assert!(
        outfit::item_display_name(
            &h.app().open.as_ref().expect("open").project,
            OutfitSlot::Hat,
            &renamed
        )
        .is_none(),
        "unknown key has no display name and shows as empty"
    );
    assert!(
        outfit::resolve_item_doll(
            &h.app().open.as_ref().expect("open").project,
            OutfitSlot::Hat,
            &renamed
        )
        .is_none(),
        "unknown key resolves to an empty slot"
    );
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        source.project_outfit().key(OutfitSlot::Hat),
        Some(&renamed),
        "undo restores the item because the key was kept"
    );
    assert!(
        outfit::item_display_name(
            &h.app().open.as_ref().expect("open").project,
            OutfitSlot::Hat,
            &renamed
        )
        .is_some(),
        "undo makes the kept key resolve again"
    );
}

#[test]
fn r6_item_preview_frame_encloses_pose_controls_and_matches_record() {
    for (width, height) in [(1024u32, 768u32), (1920, 1080)] {
        for (font_label, font) in [("normal", None), ("large", Some(large_font()))] {
            let splits: &[bool] = if width == 1024 {
                &[false, true]
            } else {
                &[false]
            };
            for &split in splits {
                let label = format!("r6-preview-frame-{width}-{font_label}-split{split}");
                let Some((mut h, _temp, _hooks, project)) =
                    open_review_project(&label, width as i32, height as i32)
                else {
                    eprintln!(
                        "skipping r6_item_preview_frame_encloses_pose_controls: test data is missing"
                    );
                    return;
                };
                if let Some(font) = font.clone() {
                    h.ui().set_font(font);
                    let _ = h.render();
                    let _ = h.render();
                }
                let items = project.tables.get("items").expect("items");
                let target_key = m47_v1_sorted_keys(&project, "items")
                    .into_iter()
                    .find(|key| {
                        items.get(key).is_some_and(|record| {
                            project
                                .item_previews(record)
                                .contains(&eostudio_core::schema::PreviewPane::Equipment)
                        })
                    })
                    .expect("an equipment item");
                let filler_key = m47_v1_sorted_keys(&project, "items")
                    .into_iter()
                    .find(|key| key != &target_key)
                    .expect("another item");
                let doc = m47_v1_open_record(&mut h, "items", &target_key);
                if split {
                    let _filler = m47_v1_open_record(&mut h, "items", &filler_key);
                    let _ = h.render();
                    h.send(Msg::Menu(MenuMsg::SplitEditor));
                }
                w2_settle_thumbs(&mut h);
                let _ = h.render();
                let _ = h.render();
                let editor = w2_editor(&h, &doc);
                let Some(RecordPreview::Item(item)) = editor.preview.as_ref() else {
                    panic!("item preview");
                };
                let group_rect = h
                    .widget_rect(item.group)
                    .unwrap_or_else(|| panic!("{label}: preview group visible"));
                let mut controls: Vec<(String, bevel::Rect)> = Vec::new();
                let mut push = |name: &str, rect: Option<bevel::Rect>| {
                    if let Some(rect) = rect {
                        controls.push((name.to_owned(), rect));
                    }
                };
                push("inventory label", h.widget_rect(item.inventory_label));
                push("inventory viewport", h.widget_rect(item.icon_viewport));
                push("ground label", h.widget_rect(item.ground_label));
                push("ground viewport", h.widget_rect(item.ground_viewport));
                push("equipment label", h.widget_rect(item.character_label));
                push("equipment viewport", h.widget_rect(item.character_viewport));
                push("direction label", h.widget_rect(item.direction_label));
                for (index, button) in item.direction_buttons.iter().enumerate() {
                    push(&format!("direction button {index}"), h.widget_rect(*button));
                }
                push("pose label", h.widget_rect(item.pose_label));
                for (index, button) in item.pose_buttons.iter().enumerate() {
                    push(&format!("pose button {index}"), h.widget_rect(*button));
                }
                push("outfit button", h.widget_rect(item.outfit_button));
                assert!(!controls.is_empty(), "{label}: preview controls visible");
                let mut last_bottom = group_rect.y;
                for (name, rect) in &controls {
                    assert!(
                        rect.x >= group_rect.x
                            && rect.right() <= group_rect.right()
                            && rect.y >= group_rect.y
                            && rect.bottom() <= group_rect.bottom(),
                        "{label}: {name} {rect:?} lies inside the Preview frame {group_rect:?}"
                    );
                    last_bottom = last_bottom.max(rect.bottom());
                }
                let bottom_gap = group_rect.bottom() - last_bottom;
                assert!(
                    (6..=12).contains(&bottom_gap),
                    "{label}: the Preview frame leaves about 8 px under its last row, got {bottom_gap} (group {group_rect:?}, last row {last_bottom})"
                );

                let record_rect = h
                    .widget_rect(editor.record_group())
                    .unwrap_or_else(|| panic!("{label}: Record group visible"));
                if record_rect.x >= group_rect.right()
                    && record_rect.y <= group_rect.bottom()
                    && record_rect.bottom() >= group_rect.y
                {
                    let host_rect = h
                        .widget_rect(editor.preview_host.expect("preview host visible"))
                        .expect("preview host rect");
                    assert!(
                        record_rect.bottom() >= group_rect.bottom()
                            && record_rect.bottom() < host_rect.bottom() + 4,
                        "{label}: the Record frame beside the Preview fills the header height: Record {record_rect:?}, Preview {group_rect:?}, host {host_rect:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn r5_split_item_preview_wraps_without_scrollbars() {
    for (width, height) in [(1024, 768)] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project("r5-split-item-preview", width, height)
        else {
            eprintln!(
                "skipping r5_split_item_preview_wraps_without_scrollbars: test data is missing"
            );
            return;
        };
        let items = project.tables.get("items").expect("items");
        let target_key = m47_v1_sorted_keys(&project, "items")
            .into_iter()
            .find(|key| {
                items.get(key).is_some_and(|record| {
                    project
                        .item_previews(record)
                        .contains(&eostudio_core::schema::PreviewPane::Equipment)
                })
            })
            .expect("an equipment item");
        let filler_key = m47_v1_sorted_keys(&project, "items")
            .into_iter()
            .find(|key| key != &target_key)
            .expect("another item");
        let doc = m47_v1_open_record(&mut h, "items", &target_key);
        let _filler = m47_v1_open_record(&mut h, "items", &filler_key);
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::SplitEditor));
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        let _ = h.render();
        let dock = h.app().dock;
        assert!(h.ui()[dock].is_document_area_split());
        let (editor, group, host, controls_panel) = {
            let editor = w2_editor(&h, &doc);
            (
                editor.clone(),
                editor.preview.as_ref().expect("preview").group(),
                editor.preview_host.expect("preview host"),
                {
                    let Some(RecordPreview::Item(item)) = editor.preview.as_ref() else {
                        panic!("item preview");
                    };
                    item.controls_panel
                },
            )
        };
        let host_rect = h.widget_rect(host).expect("preview host visible");
        let group_rect = h.widget_rect(group).expect("preview group visible");
        let panel_rect = h.widget_rect(controls_panel).expect("pose panel visible");
        let inner = host_rect.inset(2);
        assert!(
            group_rect.x >= inner.x
                && group_rect.right() <= inner.right()
                && group_rect.y >= inner.y
                && group_rect.bottom() <= inner.bottom(),
            "{width}: wrapped preview group fits its host without scrollbars: group={group_rect:?} inner={inner:?}"
        );
        assert!(
            panel_rect.x >= inner.x
                && panel_rect.right() <= inner.right()
                && panel_rect.y >= inner.y
                && panel_rect.bottom() <= inner.bottom(),
            "{width}: wrapped pose controls fit their host without scrollbars: panel={panel_rect:?} inner={inner:?}"
        );
        let Some(RecordPreview::Item(item)) = editor.preview.as_ref() else {
            panic!("item preview");
        };
        let picture_bottom = [
            item.icon_viewport,
            item.ground_viewport,
            item.character_viewport,
        ]
        .iter()
        .filter_map(|viewport| h.widget_rect(*viewport))
        .map(|rect| rect.bottom())
        .max()
        .expect("pictures visible");
        let direction_rect = h
            .widget_rect(item.direction_label)
            .expect("direction label visible");
        assert!(
            direction_rect.y >= picture_bottom,
            "{width}: Direction is below the pictures in a narrow split: {direction_rect:?} vs pictures bottom {picture_bottom}"
        );
        assert!(
            panel_rect.y >= direction_rect.bottom(),
            "{width}: Pose controls are below Direction: {panel_rect:?} vs {direction_rect:?}"
        );
        let mut violations = Vec::new();
        editor
            .preview
            .as_ref()
            .expect("preview")
            .layout_violations(h.ui(), 4, &mut violations);
        assert!(
            violations.is_empty(),
            "{width}: wrapped preview controls stay inside their boxes: {violations:#?}"
        );
        let mut readability = Vec::new();
        editor
            .preview
            .as_ref()
            .expect("preview")
            .readability_violations(h.ui(), &mut readability);
        assert!(
            readability.is_empty(),
            "{width}: wrapped preview labels fit their text: {readability:#?}"
        );
        for rect in [
            h.widget_rect(item.pose_label),
            h.widget_rect(item.outfit_button),
        ] {
            let rect = rect.expect("pose control visible");
            assert!(
                rect.x >= panel_rect.x
                    && rect.right() <= panel_rect.right()
                    && rect.y >= panel_rect.y
                    && rect.bottom() <= panel_rect.bottom(),
                "{width}: pose control {rect:?} stays inside {panel_rect:?}"
            );
        }
    }
}
