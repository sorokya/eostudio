use super::harness::*;

// ---------------------------------------------------------------------------
// M4.9 E: schema combat flag drives NPC editor applies and simulator picker
// ---------------------------------------------------------------------------

#[test]
fn m49_e_npc_combat_flag_drives_editor_and_simulator_picker() {
    let temp = TempDir::new("m49-e-combat-flag");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create test config directory");

    fn build_project(dir: &std::path::Path, schema_override: Option<&str>) {
        fs::create_dir_all(dir).expect("create project dir");
        let root = dir.to_string_lossy().into_owned();
        let mut project =
            Project::from_preset("0.3.x", "Combat Flag Test", "0.3.x").expect("preset");
        let schema = project.schema("npcs").expect("npcs schema").clone();
        for (key, name, npc_type) in [
            ("passive_test", "Passive Test", "Passive"),
            ("reserved3_test", "Reserved3 Test", "Reserved3"),
            ("friendly_test", "Friendly Test", "Friendly"),
        ] {
            let mut record = eostudio_core::project::blank_record(&schema);
            record.insert("name".into(), Value::Str(name.into()));
            record.insert("graphic_id".into(), Value::Int(1));
            record.insert("type".into(), Value::Enum(npc_type.into()));
            record.insert("hp".into(), Value::Int(10));
            record.insert("level".into(), Value::Int(1));
            project.insert_record("npcs", Key::new(key).expect("key"), record);
        }
        project.save(&NativeFs, &root).expect("save project");
        if let Some(source) = schema_override {
            fs::write(dir.join("schema/npcs.toml"), source).expect("install custom schema");
        }
    }

    fn open_reserved3_editor(h: &mut Harness<App>) -> (DocKey, bool, bool, bool) {
        let doc = DocKey::Record {
            table: "npcs".to_owned(),
            key: Key::new("reserved3_test").expect("key"),
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        let editor = w2_editor(h, &doc);
        let hp_enabled = match editor.fields.get(&FieldPath::new("hp")) {
            Some(FieldBinding::IntSpin { widget }) => h.ui()[*widget].is_enabled(),
            other => panic!("hp binding: {other:?}"),
        };
        let combat_tab = editor
            .tab_layouts
            .iter()
            .find(|tab| tab.caption == "Combat")
            .expect("Combat tab");
        let combat_enabled = combat_tab.enabled.get();
        let combat_collapsed = combat_tab
            .sections
            .iter()
            .any(|section| section.collapsed.get());
        (doc, hp_enabled, combat_enabled, combat_collapsed)
    }

    fn defender_picker_keys(h: &mut Harness<App>) -> Vec<String> {
        let sim_doc = DocKey::Simulator;
        h.send(Msg::Document(DocumentMsg::Open(sim_doc.clone())));
        let _ = h.render();
        let _ = h.render();
        h.send(Msg::Sim(SimMsg::Pick {
            owner: sim_doc.clone(),
            pick: FormulaPick::Defender,
        }));
        let _ = h.render();
        let pick = h.app().ref_ui.picker.pick_list();
        assert!(h.ui()[pick].is_open(), "defender picker opens");
        let mut keys: Vec<String> = h
            .app()
            .ref_ui
            .picker
            .entries()
            .expect("defender picker entries")
            .iter()
            .filter_map(|entry| entry.key.as_ref().map(|key| key.as_str().to_owned()))
            .collect();
        keys.sort();
        keys
    }

    let preset_npcs = include_str!("../../../eostudio-core/presets/0.3.x/npcs.toml");
    assert!(
        preset_npcs.contains(
            "combat = [\"Passive\", \"Aggressive\", \"Reserved3\", \"Reserved4\", \"Reserved5\"]"
        ),
        "preset NpcType combat flag lists types 1-5"
    );
    let custom_npcs = preset_npcs.replace(
        "combat = [\"Passive\", \"Aggressive\", \"Reserved3\", \"Reserved4\", \"Reserved5\"]",
        "combat = [\"Passive\", \"Aggressive\", \"Reserved4\", \"Reserved5\"]",
    );
    assert_ne!(custom_npcs, preset_npcs, "custom edit removes Reserved3");

    // Default preset: Reserved3 is fightable, Friendly is not.
    let default_dir = temp.path.join("default");
    build_project(&default_dir, None);
    let _hooks = TestHooks::set(Some(config.clone()), Some(default_dir));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let (reserved3_doc, hp_enabled, combat_enabled, _collapsed) = open_reserved3_editor(&mut h);
    assert!(
        hp_enabled,
        "Reserved3 combat HP is enabled by the preset flag"
    );
    assert!(
        combat_enabled,
        "Reserved3 Combat tab is enabled by the preset flag"
    );
    select_doc_tab(&mut h, &reserved3_doc, "Combat");
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &reserved3_doc);
    let _ = h.render();
    save_app_screenshot(&mut h, "m49-e-npc-reserved3-combat.png");

    let listed = defender_picker_keys(&mut h);
    assert_eq!(
        listed,
        vec!["passive_test".to_owned(), "reserved3_test".to_owned()],
        "default Combat Simulator NPC picker lists only fightable types"
    );
    save_app_screenshot(&mut h, "m49-e-sim-npc-picker.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    drop(h);

    // Custom schema removing Reserved3 from `combat`: editor fields and
    // simulator picker both drop it.
    let custom_dir = temp.path.join("custom");
    build_project(&custom_dir, Some(&custom_npcs));
    set_startup_path_for_test(Some(custom_dir));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let (_reserved3_doc, hp_enabled, combat_enabled, whose) = open_reserved3_editor(&mut h);
    assert!(
        !hp_enabled,
        "Reserved3 HP is disabled after removing it from the combat flag"
    );
    assert!(
        !combat_enabled,
        "Reserved3 Combat tab is disabled after removing it from the combat flag"
    );
    assert!(
        whose,
        "Reserved3 Combat sections collapse when no field applies"
    );
    let listed = defender_picker_keys(&mut h);
    assert_eq!(
        listed,
        vec!["passive_test".to_owned()],
        "custom combat flag filters Reserved3 out of the simulator NPC picker"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    drop(h);
    set_startup_path_for_test(None);
}

// ---------------------------------------------------------------------------
// M4.9 F: enum attributes drive equipment, paperdolls, gender and previews
// ---------------------------------------------------------------------------

#[test]
fn m49_f_enum_attributes_drive_renamed_armor_and_new_cape() {
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m49_f: client test data is missing");
        return;
    };
    let temp = TempDir::new("m49-f");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    fs::create_dir_all(&project_dir).expect("create project directory");

    let preset_items = include_str!("../../../eostudio-core/presets/0.3.x/items.toml");
    let mut custom_items = preset_items.replace("Armor = 12", "Plate = 12");
    custom_items =
        custom_items.replace("[enum_attrs.ItemType.Armor]", "[enum_attrs.ItemType.Plate]");
    custom_items = custom_items.replace("\"Armor\"", "\"Plate\"");
    custom_items = custom_items.replace("label = \"Plate\"", "label = \"Armor\"");
    custom_items = custom_items.replace("Reserved29 = 29", "Reserved29 = 29\nCape = 30");
    custom_items = custom_items.replace(
        "equippable = [\"Weapon\", \"Shield\", \"Plate\", \"Hat\", \"Boots\", \"Gloves\", \"Accessory\", \"Belt\", \"Necklace\", \"Ring\", \"Armlet\", \"Bracer\"]",
        "equippable = [\"Weapon\", \"Shield\", \"Plate\", \"Hat\", \"Boots\", \"Gloves\", \"Accessory\", \"Belt\", \"Necklace\", \"Ring\", \"Armlet\", \"Bracer\", \"Cape\"]",
    );
    custom_items = custom_items.replace("\"Bracer\"]", "\"Bracer\", \"Cape\"]");
    custom_items = custom_items.replace(
        "[groups.Stats]",
        "[enum_attrs.ItemType.Cape]\nequip_slot = \"accessory\"\npaperdoll = \"armor\"\ndoll_field = \"spec1\"\npreviews = [\"inventory\", \"ground\", \"equipment\"]\n\n[groups.Stats]",
    );
    assert_ne!(custom_items, preset_items);

    let mut project =
        Project::from_preset("0.3.x", "M4.9 F Custom Items", "0.3.x").expect("preset project");
    let client_files: Vec<ClientFile> = read_tree(&client_dir)
        .into_iter()
        .filter(|file| file.path.starts_with("gfx/"))
        .map(|file| ClientFile {
            path: file.path,
            bytes: file.bytes,
        })
        .collect();
    client::import(&client_files, &mut project).expect("import client graphics");
    let preset_schema = project.schema("items").expect("items schema").clone();
    let doll_value = ["gfx014", "gfx013"]
        .into_iter()
        .find_map(|file| {
            let ids = project.gfx_ids(file);
            gfx_lib::group_entries(file, &ids)
                .into_iter()
                .find(|entry| entry.id > 0 && !entry.resources.is_empty())
                .map(|entry| entry.id as i64)
        })
        .unwrap_or(1);

    let mut plate = eostudio_core::project::blank_record(&preset_schema);
    plate.insert("name".into(), Value::Str("Plate Armour".into()));
    plate.insert("graphic_id".into(), Value::Int(1));
    plate.insert("type".into(), Value::Enum("Plate".into()));
    plate.insert("spec1".into(), Value::Int(doll_value));
    plate.insert("spec2".into(), Value::Int(0));
    plate.insert("armor".into(), Value::Int(10));
    plate.insert("hp".into(), Value::Int(20));
    let plate_key = Key::new("plate_armour").expect("key");
    project.insert_record("items", plate_key.clone(), plate);

    let mut cape = eostudio_core::project::blank_record(&preset_schema);
    cape.insert("name".into(), Value::Str("Traveller Cape".into()));
    cape.insert("graphic_id".into(), Value::Int(2));
    cape.insert("type".into(), Value::Enum("Cape".into()));
    cape.insert("spec1".into(), Value::Int(doll_value));
    cape.insert("spec2".into(), Value::Int(0));
    cape.insert("armor".into(), Value::Int(5));
    cape.insert("hp".into(), Value::Int(10));
    let cape_key = Key::new("traveller_cape").expect("key");
    project.insert_record("items", cape_key.clone(), cape);
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save custom project");
    fs::write(project_dir.join("schema/items.toml"), &custom_items)
        .expect("install custom item schema");

    let loaded = Project::load(&NativeFs, &root).expect("custom project loads");
    let loaded_items = loaded.schema("items").expect("items schema");
    assert!(
        loaded_items
            .enum_def("ItemType")
            .expect("ItemType")
            .value("Plate")
            == Some(12)
    );
    assert!(
        loaded_items
            .enum_def("ItemType")
            .expect("ItemType")
            .value("Cape")
            == Some(30)
    );
    let plate_record = &loaded.tables["items"][&plate_key];
    let cape_record = &loaded.tables["items"][&cape_key];
    assert_eq!(loaded.item_equip_slot(plate_record), Some(EquipSlot::Armor));
    assert_eq!(
        loaded.item_equip_slot(cape_record),
        Some(EquipSlot::Accessory)
    );
    assert_eq!(
        loaded.item_paperdoll(plate_record),
        Some(gfx_lib::SheetKind::Armor)
    );
    assert_eq!(
        loaded.item_paperdoll(cape_record),
        Some(gfx_lib::SheetKind::Armor)
    );
    assert_eq!(loaded.item_gender_field(plate_record), Some("spec2"));
    assert_eq!(loaded.item_gender_field(cape_record), None);
    assert_eq!(loaded.item_gender(plate_record), Some(false));

    // gfx usage: both custom types use the armor library pair.
    for file in ["gfx013", "gfx014"] {
        let used: Vec<Key> = crate::gfx_doc::records_using(&loaded, file, doll_value as u32)
            .into_iter()
            .filter(|usage| usage.table == "items")
            .map(|usage| usage.key)
            .collect();
        assert!(
            used.contains(&plate_key),
            "{file} usage has Plate: {used:?}"
        );
        assert!(used.contains(&cape_key), "{file} usage has Cape: {used:?}");
    }

    // Combat slots: both items equip into the slots from their attributes.
    let plate_stats = ItemStats::from_project(&loaded, &plate_key).expect("Plate combat stats");
    let cape_stats = ItemStats::from_project(&loaded, &cape_key).expect("Cape combat stats");
    assert_eq!(plate_stats.equip_slot, Some(EquipSlotKind::Armor));
    assert_eq!(cape_stats.equip_slot, Some(EquipSlotKind::Accessory));
    let assigned = eostudio_core::combat::assign_slots(&[cape_stats.clone(), plate_stats.clone()]);
    assert_eq!(
        assigned.iter().map(|(slot, _)| *slot).collect::<Vec<_>>(),
        vec![EquipSlot::Accessory, EquipSlot::Armor]
    );
    let character = eostudio_core::combat::Character::build(
        &loaded.formulas,
        eostudio_core::combat::CharacterInput {
            equipment: vec![plate_stats, cape_stats],
            ..eostudio_core::combat::CharacterInput::default()
        },
    )
    .expect("character builds");
    assert_eq!(
        character
            .equipped
            .iter()
            .map(|(slot, _)| *slot)
            .collect::<Vec<_>>(),
        vec![EquipSlot::Armor, EquipSlot::Accessory]
    );
    assert_eq!(character.equip_armor, 15);

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    // Plate (renamed Armor) female: preview and thumbnail use gfx014.
    let plate_doc = DocKey::Record {
        table: "items".to_owned(),
        key: plate_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(plate_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let plate_editor = w2_editor(&h, &plate_doc);
    {
        let spec1_button = plate_editor.gfx_picker_buttons[&FieldPath::new("spec1")];
        assert!(
            h.ui()[spec1_button].hint_text().contains("Female Armor"),
            "Plate female thumbnail: {}",
            h.ui()[spec1_button].hint_text()
        );
        let RecordPreview::Item(preview) = plate_editor.preview.as_ref().expect("item preview")
        else {
            panic!("item preview");
        };
        let scene = h.ui()[preview.character_viewport]
            .renderer()
            .scene()
            .clone();
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 14),
            "Plate female preview draws gfx014"
        );
    }
    save_app_screenshot(&mut h, "m49-f-armor-female.png");

    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: plate_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    let _ = h.render();
    {
        let picker = h.app().gfx_picker.as_ref().expect("Plate picker open");
        let files = picker.entry_files();
        assert!(!files.is_empty(), "Plate picker has entries");
        assert!(
            files
                .iter()
                .all(|(_, file, pair)| file == "gfx014" && pair.is_none()),
            "Plate female picker uses gfx014 only: {files:?}"
        );
    }
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    let _ = h.render();

    // Switch Plate to male live: thumbnail and preview use gfx013.
    h.send(Msg::Editor(EditorMsg::Int {
        doc: plate_doc.clone(),
        path: FieldPath::new("spec2"),
        value: 1,
    }));
    let _ = h.render();
    let _ = h.render();
    let plate_editor = w2_editor(&h, &plate_doc);
    {
        let spec1_button = plate_editor.gfx_picker_buttons[&FieldPath::new("spec1")];
        assert!(
            h.ui()[spec1_button].hint_text().contains("Male Armor"),
            "Plate male thumbnail: {}",
            h.ui()[spec1_button].hint_text()
        );
        let RecordPreview::Item(preview) = plate_editor.preview.as_ref().expect("item preview")
        else {
            panic!("item preview");
        };
        let scene = h.ui()[preview.character_viewport]
            .renderer()
            .scene()
            .clone();
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 13),
            "Plate male preview draws gfx013"
        );
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();

    // Cape has no gender_field: picker pairs male and female sheets, the
    // preview is visible, and all three requested panes appear.
    let cape_doc = DocKey::Record {
        table: "items".to_owned(),
        key: cape_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(cape_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let cape_editor = w2_editor(&h, &cape_doc);
    {
        let RecordPreview::Item(preview) = cape_editor.preview.as_ref().expect("item preview")
        else {
            panic!("item preview");
        };
        for handle in [preview.icon_viewport, preview.ground_viewport] {
            assert!(h.ui()[handle].is_visible(), "Cape preview pane visible");
        }
        assert!(
            h.ui()[preview.character_viewport].is_visible(),
            "Cape equipment preview visible"
        );
        let scene = h.ui()[preview.character_viewport]
            .renderer()
            .scene()
            .clone();
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 14),
            "Cape preview defaults to the female armor library"
        );
    }
    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: cape_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    let _ = h.render();
    {
        let picker = h.app().gfx_picker.as_ref().expect("Cape picker open");
        let files = picker.entry_files();
        assert!(!files.is_empty(), "Cape picker has entries");
        assert!(
            files
                .iter()
                .any(|(_, file, pair)| file == "gfx013" && pair.as_deref() == Some("gfx014")),
            "Cape picker pairs male and female armor sheets: {files:?}"
        );
        assert!(
            !picker.image_indices().is_empty(),
            "Cape picker has side-by-side thumbnails"
        );
    }
    save_app_screenshot(&mut h, "m49-f-cape-picker.png");
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    let _ = h.render();

    // Simulator slot pickers use the schema equip_slot attributes.
    let sim_doc = DocKey::Simulator;
    h.send(Msg::Document(DocumentMsg::Open(sim_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let picker_keys = |h: &mut Harness<App>, slot: EquipSlot| -> Vec<Key> {
        h.send(Msg::Sim(SimMsg::Pick {
            owner: sim_doc.clone(),
            pick: FormulaPick::Slot(slot),
        }));
        let _ = h.render();
        let pick = h.app().ref_ui.picker.pick_list();
        assert!(h.ui()[pick].is_open(), "slot picker for {slot:?} opens");
        let mut keys: Vec<Key> = h
            .app()
            .ref_ui
            .picker
            .entries()
            .expect("slot picker entries")
            .iter()
            .filter_map(|entry| entry.key.clone())
            .collect();
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        keys.sort();
        keys
    };
    let armor_keys = picker_keys(&mut h, EquipSlot::Armor);
    assert!(
        armor_keys.contains(&plate_key),
        "Armor slot picker lists renamed Plate: {armor_keys:?}"
    );
    let accessory_keys = picker_keys(&mut h, EquipSlot::Accessory);
    assert!(
        accessory_keys.contains(&cape_key),
        "Accessory slot picker lists Cape: {accessory_keys:?}"
    );
}

// ---------------------------------------------------------------------------
// M4.9 H: generic master-detail list editor and dynamic forms audit
// ---------------------------------------------------------------------------

type M49HStructTests<'a> = Vec<(&'a str, &'a str)>;

const M49H_TOP_EXTRA_FIELDS: &str = r#"
[[fields]]
name = "extra_int"
type = "int"
min = 0
max = 123
default = 0
label = "Extra int"
order = 900

[[fields]]
name = "extra_str"
type = "string"
max_length = 12
default = ""
label = "Extra string"
order = 901
"#;

const M49H_STRUCT_EXTRA_FIELDS: &str = r#"  { name = "extra_int", type = "int", min = 0, max = 123, default = 0, label = "Extra int", order = 900 },
  { name = "extra_str", type = "string", max_length = 12, default = "", label = "Extra string", order = 901 },
"#;

fn m49h_insert_top_fields(source: &str) -> String {
    let marker = "\n[layouts.";
    let index = source
        .find(marker)
        .unwrap_or_else(|| panic!("schema has layouts: {source:.80}"));
    format!(
        "{}\n{}{}",
        &source[..index],
        M49H_TOP_EXTRA_FIELDS,
        &source[index..]
    )
}

fn m49h_insert_struct_fields_after(source: &str, field_name: &str) -> String {
    let needle = format!("name = \"{field_name}\"");
    let position = source
        .find(&needle)
        .unwrap_or_else(|| panic!("field {field_name} in schema"));
    let line_end = source[position..]
        .find('\n')
        .map(|offset| position + offset)
        .unwrap_or(source.len());
    format!(
        "{}\n{}{}",
        &source[..line_end],
        M49H_STRUCT_EXTRA_FIELDS,
        &source[line_end..]
    )
}

fn m49h_custom_schema_source(table: &str, source: &str) -> String {
    let source = m49h_insert_top_fields(source);
    match table {
        "shops" => {
            let source = m49h_insert_struct_fields_after(&source, "max_amount");
            let crafts_pos = source.find("name = \"crafts\"").expect("crafts field");
            let close = source[crafts_pos..]
                .find("\n] }")
                .map(|offset| crafts_pos + offset)
                .expect("crafts struct close");
            let source = format!(
                "{}\n{}{}",
                &source[..close],
                M49H_STRUCT_EXTRA_FIELDS,
                &source[close..]
            );
            m49h_insert_struct_fields_after(&source, "amount")
        }
        "skill_masters" => m49h_insert_struct_fields_after(&source, "cha_requirement"),
        "drops" => m49h_insert_struct_fields_after(&source, "rate"),
        "inns" => m49h_insert_struct_fields_after(&source, "answer"),
        "talk" => m49h_insert_struct_fields_after(&source, "message"),
        _ => source,
    }
}

fn m49h_key(text: &str) -> Key {
    Key::new(text).expect("valid key")
}

fn m49h_default_struct_value(schema: &Schema, list_field: &str) -> Record {
    let field = schema
        .field(list_field)
        .unwrap_or_else(|| panic!("field {list_field}"));
    let FieldType::List { item, .. } = &field.ty else {
        panic!("{list_field} is a list");
    };
    match edit::default_value_for_type(schema, item) {
        Value::Struct(record) => record,
        other => panic!("{list_field} item is a struct: {other:?}"),
    }
}

fn m49h_build_fixture_project(dir: &Path) -> (Key, Key, Key) {
    fs::create_dir_all(dir).expect("create project dir");
    let mut project = Project::from_preset("0.3.x", "M49H Extra Fields", "0.3.x").expect("preset");
    let item_key = m49h_key("item_a");
    let class_key = m49h_key("class_a");
    let spell_key = m49h_key("spell_a");
    let npc_key = m49h_key("npc_a");

    {
        let schema = project.schema("items").expect("items").clone();
        let mut item = eostudio_core::project::blank_record(&schema);
        item.insert("name".into(), Value::Str("Sword".into()));
        item.insert("graphic_id".into(), Value::Int(1));
        item.insert("type".into(), Value::Enum("Weapon".into()));
        project.insert_record("items", item_key.clone(), item);
    }
    {
        let schema = project.schema("classes").expect("classes").clone();
        let mut class = eostudio_core::project::blank_record(&schema);
        class.insert("name".into(), Value::Str("Warrior".into()));
        class.insert("stat_group".into(), Value::Int(0));
        project.insert_record("classes", class_key.clone(), class);
    }
    {
        let schema = project.schema("spells").expect("spells").clone();
        let mut spell = eostudio_core::project::blank_record(&schema);
        spell.insert("name".into(), Value::Str("Heal".into()));
        spell.insert("type".into(), Value::Enum("Heal".into()));
        project.insert_record("spells", spell_key.clone(), spell);
    }
    {
        let schema = project.schema("npcs").expect("npcs").clone();
        let mut npc = eostudio_core::project::blank_record(&schema);
        npc.insert("name".into(), Value::Str("Rat".into()));
        npc.insert("graphic_id".into(), Value::Int(1));
        npc.insert("type".into(), Value::Enum("Aggressive".into()));
        npc.insert("hp".into(), Value::Int(10));
        npc.insert("level".into(), Value::Int(1));
        project.insert_record("npcs", npc_key.clone(), npc);

        let drops_schema = project.schema("drops").expect("drops").clone();
        let mut drop_record = eostudio_core::project::blank_record(&drops_schema);
        drop_record.insert("npc_id".into(), Value::Ref(RefValue::Key(npc_key.clone())));
        let mut drop_row = m49h_default_struct_value(&drops_schema, "drops");
        drop_row.insert(
            "item_id".into(),
            Value::Ref(RefValue::Key(item_key.clone())),
        );
        drop_row.insert("min_amount".into(), Value::Int(1));
        drop_row.insert("max_amount".into(), Value::Int(2));
        drop_row.insert("rate".into(), Value::Int(100));
        drop_record.insert("drops".into(), Value::List(vec![Value::Struct(drop_row)]));
        project.set_attached("drops", &npc_key, vec![drop_record]);

        let talk_schema = project.schema("talk").expect("talk").clone();
        let mut talk_record = eostudio_core::project::blank_record(&talk_schema);
        talk_record.insert("npc_id".into(), Value::Ref(RefValue::Key(npc_key.clone())));
        talk_record.insert("rate".into(), Value::Int(50));
        let mut message_row = m49h_default_struct_value(&talk_schema, "messages");
        message_row.insert("message".into(), Value::Str("Hello".into()));
        talk_record.insert(
            "messages".into(),
            Value::List(vec![Value::Struct(message_row)]),
        );
        project.set_attached("talk", &npc_key, vec![talk_record]);
    }
    {
        let schema = project.schema("shops").expect("shops").clone();
        let mut shop = eostudio_core::project::blank_record(&schema);
        shop.insert("name".into(), Value::Str("Smith".into()));
        let mut trade = m49h_default_struct_value(&schema, "trades");
        trade.insert(
            "item_id".into(),
            Value::Ref(RefValue::Key(item_key.clone())),
        );
        trade.insert("buy_price".into(), Value::Int(10));
        trade.insert("sell_price".into(), Value::Int(5));
        trade.insert("max_amount".into(), Value::Int(99));
        shop.insert("trades".into(), Value::List(vec![Value::Struct(trade)]));
        let mut craft = m49h_default_struct_value(&schema, "crafts");
        craft.insert(
            "item_id".into(),
            Value::Ref(RefValue::Key(item_key.clone())),
        );
        let ingredients_field = schema
            .field("crafts")
            .and_then(|field| match &field.ty {
                FieldType::List { item, .. } => match item.as_ref() {
                    FieldType::Struct(fields) => {
                        fields.iter().find(|field| field.name == "ingredients")
                    }
                    _ => None,
                },
                _ => None,
            })
            .expect("ingredients field");
        let FieldType::List {
            item: ingredient_item,
            ..
        } = &ingredients_field.ty
        else {
            panic!("ingredients is a list");
        };
        let ingredient_item = ingredient_item.as_ref();
        let mut ingredients = Vec::new();
        for index in 0..4 {
            let mut row = match edit::default_value_for_type(&schema, ingredient_item) {
                Value::Struct(record) => record,
                other => panic!("ingredient struct: {other:?}"),
            };
            if index == 0 {
                row.insert(
                    "item_id".into(),
                    Value::Ref(RefValue::Key(item_key.clone())),
                );
                row.insert("amount".into(), Value::Int(1));
            }
            ingredients.push(Value::Struct(row));
        }
        craft.insert("ingredients".into(), Value::List(ingredients));
        shop.insert("crafts".into(), Value::List(vec![Value::Struct(craft)]));
        project.insert_record("shops", m49h_key("shop_a"), shop);
    }
    {
        let schema = project
            .schema("skill_masters")
            .expect("skill masters")
            .clone();
        let mut master = eostudio_core::project::blank_record(&schema);
        master.insert("name".into(), Value::Str("Trainer".into()));
        let mut skill = m49h_default_struct_value(&schema, "skills");
        skill.insert(
            "skill_id".into(),
            Value::Ref(RefValue::Key(spell_key.clone())),
        );
        skill.insert("level_requirement".into(), Value::Int(5));
        skill.insert(
            "class_requirement".into(),
            Value::Ref(RefValue::Key(class_key.clone())),
        );
        skill.insert("price".into(), Value::Int(100));
        master.insert("skills".into(), Value::List(vec![Value::Struct(skill)]));
        project.insert_record("skill_masters", m49h_key("master_a"), master);
    }
    {
        let schema = project.schema("inns").expect("inns").clone();
        let mut inn = eostudio_core::project::blank_record(&schema);
        inn.insert("name".into(), Value::Str("Inn".into()));
        let mut question = m49h_default_struct_value(&schema, "questions");
        question.insert("question".into(), Value::Str("Name?".into()));
        question.insert("answer".into(), Value::Str("Bob".into()));
        inn.insert(
            "questions".into(),
            Value::List(vec![Value::Struct(question)]),
        );
        project.insert_record("inns", m49h_key("inn_a"), inn);
    }
    let root = dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save fixture");
    (item_key, class_key, spell_key)
}

fn m49h_assert_record_value(
    h: &Harness<App>,
    table: &str,
    key: &Key,
    path: &str,
    expected: &Value,
) {
    let open = h.app().open.as_ref().expect("open project");
    let target = RecordRef::new(table, key.clone());
    let value = edit::value_at(&open.project, &target, &FieldPath::new(path))
        .unwrap_or_else(|error| panic!("value at {table}/{key}/{path}: {error}"));
    assert_eq!(&value, expected, "{table}/{key}/{path}");
}

#[test]
fn m49_h_every_table_extra_fields_appear_edit_undo_and_save() {
    let temp = TempDir::new("m49h-extra-fields");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let (item_key, class_key, spell_key) = m49h_build_fixture_project(&project_dir);

    // Install a custom schema for every table with extra record and struct fields.
    for (table, source) in eostudio_core::schema::presets::preset_sources("0.3.x") {
        let custom = m49h_custom_schema_source(table, source);
        fs::write(
            project_dir.join("schema").join(format!("{table}.toml")),
            custom,
        )
        .expect("write custom schema");
    }

    {
        let root = project_dir.to_string_lossy().into_owned();
        if let Err(error) = Project::load(&NativeFs, &root) {
            panic!("custom fixture load failed: {error}");
        }
    }
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let _ = item_key;
    let _ = class_key;
    let _ = spell_key;

    // (table, key, scalar prefix, grid struct tests as (grid path, value base))
    let mut checks: Vec<(String, Key, String, Value)> = Vec::new();

    let tables: Vec<(&str, Key, M49HStructTests)> = vec![
        ("items", m49h_key("item_a"), vec![]),
        ("npcs", m49h_key("npc_a"), vec![]),
        ("spells", m49h_key("spell_a"), vec![]),
        ("classes", m49h_key("class_a"), vec![]),
        (
            "shops",
            m49h_key("shop_a"),
            vec![
                ("trades", "trades[0]"),
                ("crafts", "crafts[0]"),
                ("crafts[0].ingredients", "crafts[0].ingredients[0]"),
            ],
        ),
        ("skill_masters", m49h_key("master_a"), vec![]),
        (
            "inns",
            m49h_key("inn_a"),
            vec![("questions", "questions[0]")],
        ),
    ];

    for (table, key, struct_tests) in &tables {
        let doc = DocKey::Record {
            table: (*table).to_owned(),
            key: key.clone(),
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        let editor = w2_editor(&h, &doc);
        assert!(
            editor.fields.contains_key(&FieldPath::new("extra_int")),
            "{table}: extra_int record field appears"
        );
        assert!(
            editor.fields.contains_key(&FieldPath::new("extra_str")),
            "{table}: extra_str record field appears"
        );
        let int_range = editor
            .range_label(&FieldPath::new("extra_int"))
            .unwrap_or_else(|| panic!("{table}: extra_int range label"));
        assert_eq!(h.ui()[int_range].caption(), "0\u{2013}123");
        assert!(h.ui()[int_range].hint_text().contains("Range 0\u{2013}123"));
        let str_range = editor
            .range_label(&FieldPath::new("extra_str"))
            .unwrap_or_else(|| panic!("{table}: extra_str max-length label"));
        assert_eq!(h.ui()[str_range].caption(), "max 12");
        assert!(h.ui()[str_range].hint_text().contains("Max length 12"));

        // Edit, undo and redo the added record fields through the generic form.
        let int_path = FieldPath::new("extra_int");
        let str_path = FieldPath::new("extra_str");
        h.send(Msg::Editor(EditorMsg::Int {
            doc: doc.clone(),
            path: int_path.clone(),
            value: 42,
        }));
        let _ = h.render();
        m49h_assert_record_value(&h, table, key, "extra_int", &Value::Int(42));
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m49h_assert_record_value(&h, table, key, "extra_int", &Value::Int(0));
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        m49h_assert_record_value(&h, table, key, "extra_int", &Value::Int(42));
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: str_path.clone(),
            value: "saved".into(),
            coalesce: false,
        }));
        let _ = h.render();
        m49h_assert_record_value(&h, table, key, "extra_str", &Value::Str("saved".into()));
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m49h_assert_record_value(&h, table, key, "extra_str", &Value::Str(String::new()));
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        m49h_assert_record_value(&h, table, key, "extra_str", &Value::Str("saved".into()));
        checks.push((
            (*table).to_owned(),
            key.clone(),
            "extra_int".to_owned(),
            Value::Int(42),
        ));
        checks.push((
            (*table).to_owned(),
            key.clone(),
            "extra_str".to_owned(),
            Value::Str("saved".into()),
        ));

        if *table == "skill_masters" {
            let md = editor
                .master_details
                .get(&FieldPath::new("skills"))
                .expect("skills uses the generic master-detail editor");
            assert!(
                md.detail_cells
                    .iter()
                    .any(|cell| cell.field.name == "extra_int"),
                "skill masters detail form shows extra_int"
            );
            assert!(
                md.detail_cells
                    .iter()
                    .any(|cell| cell.field.name == "extra_str"),
                "skill masters detail form shows extra_str"
            );
            // The extra struct fields are editable through their generic detail widgets.
            let int_path = FieldPath::new("skills[0].extra_int");
            let str_path = FieldPath::new("skills[0].extra_str");
            assert!(editor.range_label(&int_path).is_some());
            assert!(editor.range_label(&str_path).is_some());
            h.send(Msg::Editor(EditorMsg::Int {
                doc: doc.clone(),
                path: int_path.clone(),
                value: 77,
            }));
            let _ = h.render();
            m49h_assert_record_value(
                &h,
                "skill_masters",
                key,
                "skills[0].extra_int",
                &Value::Int(77),
            );
            h.send(Msg::Menu(MenuMsg::Undo));
            let _ = h.render();
            m49h_assert_record_value(
                &h,
                "skill_masters",
                key,
                "skills[0].extra_int",
                &Value::Int(0),
            );
            h.send(Msg::Menu(MenuMsg::Redo));
            let _ = h.render();
            h.send(Msg::Editor(EditorMsg::Str {
                doc: doc.clone(),
                path: str_path.clone(),
                value: "extra".into(),
                coalesce: false,
            }));
            let _ = h.render();
            m49h_assert_record_value(
                &h,
                "skill_masters",
                key,
                "skills[0].extra_str",
                &Value::Str("extra".into()),
            );
            h.send(Msg::Menu(MenuMsg::Undo));
            let _ = h.render();
            m49h_assert_record_value(
                &h,
                "skill_masters",
                key,
                "skills[0].extra_str",
                &Value::Str(String::new()),
            );
            h.send(Msg::Menu(MenuMsg::Redo));
            let _ = h.render();
            checks.push((
                "skill_masters".to_owned(),
                key.clone(),
                "skills[0].extra_int".to_owned(),
                Value::Int(77),
            ));
            checks.push((
                "skill_masters".to_owned(),
                key.clone(),
                "skills[0].extra_str".to_owned(),
                Value::Str("extra".into()),
            ));
        }

        for &(grid_path, value_base) in struct_tests {
            let grid = editor
                .grids
                .get(&FieldPath::new(grid_path))
                .unwrap_or_else(|| panic!("{table}: grid {grid_path}"));
            let int_col = grid
                .columns
                .iter()
                .position(|column| {
                    column
                        .field
                        .as_ref()
                        .is_some_and(|field| field.name == "extra_int")
                })
                .unwrap_or_else(|| panic!("{table}/{grid_path}: extra_int column"));
            let str_col = grid
                .columns
                .iter()
                .position(|column| {
                    column
                        .field
                        .as_ref()
                        .is_some_and(|field| field.name == "extra_str")
                })
                .unwrap_or_else(|| panic!("{table}/{grid_path}: extra_str column"));
            h.send(Msg::Editor(EditorMsg::Cell {
                doc: doc.clone(),
                path: FieldPath::new(grid_path),
                row: 0,
                col: int_col,
                text: "66".into(),
            }));
            let _ = h.render();
            let int_value_path = format!("{value_base}.extra_int");
            let str_value_path = format!("{value_base}.extra_str");
            m49h_assert_record_value(&h, table, key, &int_value_path, &Value::Int(66));
            h.send(Msg::Menu(MenuMsg::Undo));
            let _ = h.render();
            m49h_assert_record_value(&h, table, key, &int_value_path, &Value::Int(0));
            h.send(Msg::Menu(MenuMsg::Redo));
            let _ = h.render();
            h.send(Msg::Editor(EditorMsg::Cell {
                doc: doc.clone(),
                path: FieldPath::new(grid_path),
                row: 0,
                col: str_col,
                text: "cell".into(),
            }));
            let _ = h.render();
            m49h_assert_record_value(&h, table, key, &str_value_path, &Value::Str("cell".into()));
            h.send(Msg::Menu(MenuMsg::Undo));
            let _ = h.render();
            m49h_assert_record_value(&h, table, key, &str_value_path, &Value::Str(String::new()));
            h.send(Msg::Menu(MenuMsg::Redo));
            let _ = h.render();
            checks.push((
                (*table).to_owned(),
                key.clone(),
                int_value_path,
                Value::Int(66),
            ));
            checks.push((
                (*table).to_owned(),
                key.clone(),
                str_value_path,
                Value::Str("cell".into()),
            ));
        }
    }

    // Attached drops/talk records: record fields and list-struct fields.
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: m49h_key("npc_a"),
    };
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    for (table, scalar_prefix, grid_path, value_base) in [
        ("drops", "drops[0]", "drops[0].drops", "drops[0].drops[0]"),
        ("talk", "talk[0]", "talk[0].messages", "talk[0].messages[0]"),
    ] {
        select_doc_tab(
            &mut h,
            &npc_doc,
            if table == "drops" { "Drops" } else { "Talk" },
        );
        let _ = h.render();
        let editor = w2_editor(&h, &npc_doc);
        let int_path = FieldPath::new(format!("{scalar_prefix}.extra_int"));
        let str_path = FieldPath::new(format!("{scalar_prefix}.extra_str"));
        assert!(
            editor.fields.contains_key(&int_path),
            "{table}: attached extra_int record field appears"
        );
        assert!(
            editor.fields.contains_key(&str_path),
            "{table}: attached extra_str record field appears"
        );
        let int_range = editor
            .range_label(&int_path)
            .unwrap_or_else(|| panic!("{table}: attached extra_int range"));
        assert_eq!(h.ui()[int_range].caption(), "0\u{2013}123");
        let str_range = editor
            .range_label(&str_path)
            .unwrap_or_else(|| panic!("{table}: attached extra_str max length"));
        assert_eq!(h.ui()[str_range].caption(), "max 12");
        h.send(Msg::Editor(EditorMsg::Int {
            doc: npc_doc.clone(),
            path: int_path.clone(),
            value: 55,
        }));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &format!("{scalar_prefix}.extra_int"),
            &Value::Int(55),
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &format!("{scalar_prefix}.extra_int"),
            &Value::Int(0),
        );
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        h.send(Msg::Editor(EditorMsg::Str {
            doc: npc_doc.clone(),
            path: str_path.clone(),
            value: "att".into(),
            coalesce: false,
        }));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &format!("{scalar_prefix}.extra_str"),
            &Value::Str("att".into()),
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &format!("{scalar_prefix}.extra_str"),
            &Value::Str(String::new()),
        );
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        checks.push((
            "npcs".to_owned(),
            m49h_key("npc_a"),
            format!("{scalar_prefix}.extra_int"),
            Value::Int(55),
        ));
        checks.push((
            "npcs".to_owned(),
            m49h_key("npc_a"),
            format!("{scalar_prefix}.extra_str"),
            Value::Str("att".into()),
        ));

        let grid = editor
            .grids
            .get(&FieldPath::new(grid_path))
            .unwrap_or_else(|| panic!("{table}: grid {grid_path}"));
        let int_col = grid
            .columns
            .iter()
            .position(|column| {
                column
                    .field
                    .as_ref()
                    .is_some_and(|field| field.name == "extra_int")
            })
            .unwrap_or_else(|| panic!("{table}: extra_int grid column"));
        let str_col = grid
            .columns
            .iter()
            .position(|column| {
                column
                    .field
                    .as_ref()
                    .is_some_and(|field| field.name == "extra_str")
            })
            .unwrap_or_else(|| panic!("{table}: extra_str grid column"));
        h.send(Msg::Editor(EditorMsg::Cell {
            doc: npc_doc.clone(),
            path: FieldPath::new(grid_path),
            row: 0,
            col: int_col,
            text: "33".into(),
        }));
        let _ = h.render();
        let int_value_path = format!("{value_base}.extra_int");
        let str_value_path = format!("{value_base}.extra_str");
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &int_value_path,
            &Value::Int(33),
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &int_value_path,
            &Value::Int(0),
        );
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        h.send(Msg::Editor(EditorMsg::Cell {
            doc: npc_doc.clone(),
            path: FieldPath::new(grid_path),
            row: 0,
            col: str_col,
            text: "msg".into(),
        }));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &str_value_path,
            &Value::Str("msg".into()),
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &str_value_path,
            &Value::Str(String::new()),
        );
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        checks.push((
            "npcs".to_owned(),
            m49h_key("npc_a"),
            int_value_path,
            Value::Int(33),
        ));
        checks.push((
            "npcs".to_owned(),
            m49h_key("npc_a"),
            str_value_path,
            Value::Str("msg".into()),
        ));
    }

    // Save and reload from disk: every added field is stored in record TOML.
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let _ = h.render();
    drop(h);
    drop(hooks);
    let root = project_dir.to_string_lossy().into_owned();
    let loaded = Project::load(&NativeFs, &root).expect("reload saved project");
    for (table, key, path, expected) in checks {
        let target = RecordRef::new(&table, key);
        let value = edit::value_at(&loaded, &target, &FieldPath::new(&path))
            .unwrap_or_else(|error| panic!("saved {table}/{path}: {error}"));
        assert_eq!(value, expected, "saved {table}/{path}");
    }
}

#[test]
fn m49_h_shop_trades_master_detail_and_master_detail_modal_work() {
    let temp = TempDir::new("m49h-shop-md");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    m49h_build_fixture_project(&project_dir);
    let shop_source = eostudio_core::schema::presets::preset_sources("0.3.x")
        .into_iter()
        .find_map(|(table, source)| (table == "shops").then_some(source))
        .expect("shops preset");
    let custom = m49h_custom_schema_source("shops", shop_source)
        .replace(
            "label = \"Trades\"\ngroup = \"Trades\"\ntab = \"General\"",
            "label = \"Trades\"\nwidget = \"master_detail\"\ncolumns = [\"item_id\", \"buy_price\", \"sell_price\"]\ngroup = \"Trades\"\ntab = \"Trades\"",
        )
        .replace(
            "label = \"Crafts\"\ngroup = \"Crafts\"\ntab = \"General\"",
            "label = \"Crafts\"\ngroup = \"Crafts\"\ntab = \"Crafts\"",
        );
    assert!(custom.contains("widget = \"master_detail\""));
    fs::write(project_dir.join("schema/shops.toml"), custom).expect("write custom shops schema");

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();
    let shop_key = m49h_key("shop_a");
    let doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &doc, "Trades");
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &doc);
    let md = editor
        .master_details
        .get(&FieldPath::new("trades"))
        .expect("trades uses the generic master-detail editor");
    assert_eq!(
        h.ui()[md.list_group].caption(),
        "Trades",
        "table group uses the list field label"
    );
    let captions: Vec<String> = editor
        .grids
        .get(&FieldPath::new("trades"))
        .expect("trades grid")
        .columns
        .iter()
        .map(|column| column.label.clone())
        .collect();
    assert_eq!(captions, vec!["Item", "Buy price", "Sell price"]);
    for expected in [
        "buy_price",
        "sell_price",
        "max_amount",
        "extra_int",
        "extra_str",
    ] {
        assert!(
            md.detail_cells
                .iter()
                .any(|cell| cell.field.name == expected),
            "detail form shows the selected row's {expected} field"
        );
    }
    let buy_range = editor
        .range_label(&FieldPath::new("trades[0].buy_price"))
        .expect("detail field range label");
    assert_eq!(h.ui()[buy_range].caption(), "0\u{2013}16,194,276");
    h.send(Msg::Editor(EditorMsg::Int {
        doc: doc.clone(),
        path: FieldPath::new("trades[0].buy_price"),
        value: 250,
    }));
    let _ = h.render();
    m49h_assert_record_value(
        &h,
        "shops",
        &shop_key,
        "trades[0].buy_price",
        &Value::Int(250),
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    m49h_assert_record_value(
        &h,
        "shops",
        &shop_key,
        "trades[0].buy_price",
        &Value::Int(10),
    );
    // Generic fixed-reference-list modal check from the skill master fixture.
    let master_doc = DocKey::Record {
        table: "skill_masters".to_owned(),
        key: m49h_key("master_a"),
    };
    h.send(Msg::Document(DocumentMsg::Open(master_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &master_doc);
    let list_path = FieldPath::new("skills");
    let button = editor
        .master_details
        .get(&list_path)
        .expect("skills master detail")
        .detail_lists
        .iter()
        .find(|list| list.field.name == "skill_requirements")
        .map(|list| list.button)
        .expect("required spells button");
    assert!(h.ui()[button].caption().starts_with("Required spells ("));
    h.click_widget(button);
    let _ = h.render();
    let _ = h.render();
    let modal = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.ref_list_modal.as_ref())
        .expect("generic reference-list modal open")
        .clone();
    assert_eq!(modal.slot_buttons.len(), 4);
    assert!(modal.entries.iter().any(|entry| entry.name == "Heal"));
    h.send(Msg::Editor(EditorMsg::RefListSlotPick {
        doc: master_doc.clone(),
        slot: 0,
    }));
    let _ = h.render();
    assert!(h.ui()[modal.pick_list].is_open());
    assert_eq!(
        h.ui()[modal.pick_list].placeholder_text(),
        "Filter items\u{2026}"
    );
    h.send(Msg::Editor(EditorMsg::RefListSlotPicked {
        doc: master_doc.clone(),
        index: 1,
    }));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::RefListResult {
        doc: master_doc.clone(),
        result: bevel::ModalResult::Ok,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    m49h_assert_record_value(
        &h,
        "skill_masters",
        &m49h_key("master_a"),
        "skills[0].skill_requirements[0]",
        &Value::Int(0),
    );
}

#[test]
fn m49_h_simulator_reads_stats_by_schema_role() {
    use eostudio_core::combat::{ClassInfo, ItemStats};
    let mut project = Project::from_preset("0.3.x", "M49H Stats Role", "0.3.x").expect("preset");
    let class_source = include_str!("../../../eostudio-core/presets/0.3.x/classes.toml")
        .replace("name = \"str\"", "name = \"muscle\"")
        .replace("field = \"str\"", "field = \"muscle\"");
    let schema = Schema::parse(
        "schema/classes.toml",
        &class_source,
        &[
            "items",
            "npcs",
            "spells",
            "classes",
            "shops",
            "skill_masters",
            "drops",
            "inns",
            "talk",
            "maps",
            "quests",
        ],
    )
    .expect("custom classes schema");
    project.schemas.insert("classes".to_owned(), schema.clone());
    let class_key = m49h_key("class_a");
    let mut class = eostudio_core::project::blank_record(&schema);
    class.insert("name".into(), Value::Str("Warrior".into()));
    class.insert("muscle".into(), Value::Int(21));
    class.insert("extra_hp".into(), Value::Int(999));
    project.insert_record("classes", class_key.clone(), class);
    let info = ClassInfo::from_project(&project, &class_key).expect("class info");
    assert_eq!(info.stats.strength, 21, "stats are read by role, not name");
    assert_eq!(info.stats.intelligence, 0);

    let item_source = include_str!("../../../eostudio-core/presets/0.3.x/items.toml")
        .replace("name = \"str\"", "name = \"might\"")
        .replace("field = \"str\"", "field = \"might\"");
    let item_schema = Schema::parse(
        "schema/items.toml",
        &item_source,
        &[
            "items",
            "npcs",
            "spells",
            "classes",
            "shops",
            "skill_masters",
            "drops",
            "inns",
            "talk",
            "maps",
            "quests",
        ],
    )
    .expect("custom items schema");
    project
        .schemas
        .insert("items".to_owned(), item_schema.clone());
    let item_key = m49h_key("item_a");
    let mut item = eostudio_core::project::blank_record(&item_schema);
    item.insert("name".into(), Value::Str("Sword".into()));
    item.insert("might".into(), Value::Int(17));
    item.insert("extra_slot".into(), Value::Int(1));
    project.insert_record("items", item_key.clone(), item);
    let stats = ItemStats::from_project(&project, &item_key).expect("item stats");
    assert_eq!(stats.stats.strength, 17, "item stats are read by role");
}

#[test]
fn m49_h_screenshots_skill_master_and_extra_fields_tables() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m49_h_screenshots: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m49_h_screenshots: client test data is missing");
        return;
    };
    let temp = TempDir::new("m49h-shots");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let (master_key, master_row) = u1_find_skill_master(&initial_project)
        .or_else(|| {
            m47_v1_sorted_keys(&initial_project, "skill_masters")
                .into_iter()
                .next()
                .map(|key| (key, 0))
        })
        .expect("skill master in test data");
    let shop_key = u1_find_shop_with_trades_and_crafts(&initial_project)
        .map(|(key, _)| key)
        .or_else(|| {
            initial_project
                .tables
                .get("shops")
                .and_then(|shops| shops.keys().next().cloned())
        })
        .expect("shop in test data");
    let npc_key = u1_find_npc_with_drops_and_talk(&initial_project)
        .or_else(|| npc_with_drops(&initial_project))
        .expect("NPC with drops in test data");

    let _hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));

    // Skill master after shots at 1600x900 and 900x700 on the preset schema.
    for (width, height, name) in [
        (1600usize, 900usize, "m49-h-skill-master-after-1600.png"),
        (900, 700, "m49-h-skill-master-after-900.png"),
    ] {
        set_startup_path_for_test(Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
        while h.app().open.is_none() {
            assert!(
                h.wait_for_message(Duration::from_secs(30)),
                "project load message"
            );
        }
        let main_form = h.app().form;
        h.ui().set_form_size(main_form, width as i32, height as i32);
        let _ = h.render();
        let _ = h.render();
        let doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
        if let Some(grid) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
            .map(|grid| grid.grid)
        {
            h.ui()[grid].select(Some((master_row, 0)));
        }
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: doc.clone(),
            path: FieldPath::new("skills"),
            row: master_row,
        }));
        let _ = h.render();
        let _ = h.render();
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, name);
        let editor = w2_editor(&h, &doc);
        let violations = editor.layout_violations(h.ui(), 4);
        assert!(
            violations.is_empty(),
            "{name}: layout violations: {violations:#?}"
        );
        drop(h);
    }

    // Extra schema fields: shop trades table gets extra columns, NPC drops table
    // gets extra fields and the Drops editor shows them.
    let preset_sources: BTreeMap<&str, &str> =
        eostudio_core::schema::presets::preset_sources("0.3.x")
            .into_iter()
            .collect();
    let shops_source = preset_sources["shops"];
    let drops_source = preset_sources["drops"];
    fs::write(
        project_dir.join("schema/shops.toml"),
        m49h_custom_schema_source("shops", shops_source),
    )
    .expect("write custom shops schema");
    fs::write(
        project_dir.join("schema/drops.toml"),
        m49h_custom_schema_source("drops", drops_source),
    )
    .expect("write custom drops schema");

    set_startup_path_for_test(Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let shop_doc = m47_v1_open_record(&mut h, "shops", &shop_key);
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &shop_doc);
    let trades = editor
        .grids
        .get(&FieldPath::new("trades"))
        .expect("trades grid");
    assert!(
        trades
            .columns
            .iter()
            .any(|column| column.label == "Extra int")
    );
    save_app_screenshot(&mut h, "m49-h-shop-extra-trades-column.png");

    let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    select_doc_tab(&mut h, &npc_doc, "Drops");
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &npc_doc);
    let drops_grid = editor
        .grids
        .iter()
        .find(|(path, grid)| {
            path.as_str().starts_with("drops[")
                && grid.columns.iter().any(|c| c.label == "Extra int")
        })
        .map(|(_, grid)| grid.grid)
        .expect("drops grid with extra fields");
    if h.ui()[drops_grid].rows() > 0 {
        h.ui()[drops_grid].select(Some((0, 0)));
    }
    let _ = h.render();
    let _ = h.render();
    save_app_screenshot(&mut h, "m49-h-table-extra-fields.png");
    drop(h);
    set_startup_path_for_test(None);
}

// ---------------------------------------------------------------------------
// M4.9 J: preset game ranges and out-of-range warning screenshot
// ---------------------------------------------------------------------------

#[test]
fn m49_j_preset_game_ranges_show_narrowed_label_and_problem_warning() {
    let temp = TempDir::new("m49-j-ranges");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    fs::create_dir_all(&project_dir).expect("project dir");

    let npc_key = Key::new("range_walker").expect("key");
    {
        let root = project_dir.to_string_lossy().into_owned();
        let mut project = Project::from_preset("0.3.x", "M49 J Ranges", "0.3.x").expect("preset");
        {
            let schema = project.schema("npcs").expect("npcs").clone();
            let mut npc = eostudio_core::project::blank_record(&schema);
            npc.insert("name".into(), Value::Str("Range Walker".into()));
            npc.insert("graphic_id".into(), Value::Int(1));
            npc.insert("type".into(), Value::Enum("Friendly".into()));
            npc.insert("hp".into(), Value::Int(10));
            npc.insert("level".into(), Value::Int(1));
            project.insert_record("npcs", npc_key.clone(), npc);
        }
        {
            let talk_schema = project.schema("talk").expect("talk").clone();
            let mut talk = eostudio_core::project::blank_record(&talk_schema);
            talk.insert("npc_id".into(), Value::Ref(RefValue::Key(npc_key.clone())));
            // 150 fits the char encoding (0..=252) but is outside the
            // game's talk percentage range (0..=100).
            talk.insert("rate".into(), Value::Int(150));
            let mut message = Record::new();
            message.insert("message".into(), Value::Str("Hello".into()));
            talk.insert("messages".into(), Value::List(vec![Value::Struct(message)]));
            project.set_attached("talk", &npc_key, vec![talk]);
        }
        project.save(&NativeFs, &root).expect("save project");
    }

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    // The out-of-range value loaded and is kept as 150 in the project model.
    assert_eq!(
        edit::value_at(
            &h.app().open.as_ref().expect("open project").project,
            &RecordRef::new("npcs", npc_key.clone()),
            &FieldPath::new("talk[0].rate"),
        )
        .expect("talk rate"),
        Value::Int(150),
        "out-of-range value survives project load"
    );

    let doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    select_doc_tab(&mut h, &doc, "Talk");
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &doc);
    let _ = h.render();
    let editor = w2_editor(&h, &doc);
    let rate_range = editor
        .range_label(&FieldPath::new("talk[0].rate"))
        .expect("talk rate range label");
    assert_eq!(h.ui()[rate_range].caption(), "0\u{2013}100");
    assert_eq!(h.ui()[rate_range].hint_text(), "Range 0\u{2013}100");

    let view = h.app().problem_state.view.clone();
    let warning = view
        .iter()
        .find(|row| row.problem.code == "value-out-of-range")
        .expect("out-of-range warning in Problems");
    assert_eq!(warning.problem.severity, Severity::Warning);
    assert!(
        warning.problem.message.contains("Talk rate")
            && warning.problem.message.contains("150")
            && warning.problem.message.contains("0..=100"),
        "{}",
        warning.problem.message
    );
    save_app_screenshot(&mut h, "m49-j-ranges-out-of-range.png");
    drop(h);
    set_startup_path_for_test(None);
}

// ---------------------------------------------------------------------------
// M4.9 L: out-of-range values display as stored and stay editable
// ---------------------------------------------------------------------------

#[test]
fn m49_l_out_of_range_values_display_marked_and_stay_editable() {
    let temp = TempDir::new("m49-l-out-of-range");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    fs::create_dir_all(&project_dir).expect("project dir");

    let npc_key = Key::new("range_keeper").expect("key");
    let item_key = Key::new("drop_item").expect("key");
    {
        let root = project_dir.to_string_lossy().into_owned();
        let mut project = Project::from_preset("0.3.x", "M49 L Ranges", "0.3.x").expect("preset");
        {
            let schema = project.schema("items").expect("items").clone();
            let mut item = eostudio_core::project::blank_record(&schema);
            item.insert("name".into(), Value::Str("Drop Item".into()));
            item.insert("graphic_id".into(), Value::Int(1));
            item.insert("type".into(), Value::Enum("Weapon".into()));
            project.insert_record("items", item_key.clone(), item);
        }
        {
            let schema = project.schema("npcs").expect("npcs").clone();
            let mut npc = eostudio_core::project::blank_record(&schema);
            npc.insert("name".into(), Value::Str("Range Keeper".into()));
            npc.insert("graphic_id".into(), Value::Int(1));
            npc.insert("type".into(), Value::Enum("Aggressive".into()));
            npc.insert("hp".into(), Value::Int(10));
            npc.insert("level".into(), Value::Int(1));
            project.insert_record("npcs", npc_key.clone(), npc);
        }
        {
            let drops_schema = project.schema("drops").expect("drops").clone();
            let mut drops_record = eostudio_core::project::blank_record(&drops_schema);
            drops_record.insert("npc_id".into(), Value::Ref(RefValue::Key(npc_key.clone())));
            let drop_field = drops_schema.field("drops").expect("drops field");
            let FieldType::List {
                item: drop_item, ..
            } = &drop_field.ty
            else {
                panic!("drops is a list");
            };
            let mut row = match edit::default_value_for_type(&drops_schema, drop_item) {
                Value::Struct(record) => record,
                other => panic!("drop row struct: {other:?}"),
            };
            row.insert(
                "item_id".into(),
                Value::Ref(RefValue::Key(item_key.clone())),
            );
            row.insert("min_amount".into(), Value::Int(1));
            row.insert("max_amount".into(), Value::Int(1));
            // 64005 fits the short encoding (0..=64008) but is outside the
            // game range 0..=64000.
            row.insert("rate".into(), Value::Int(64005));
            drops_record.insert("drops".into(), Value::List(vec![Value::Struct(row)]));
            project.set_attached("drops", &npc_key, vec![drops_record]);
        }
        {
            let talk_schema = project.schema("talk").expect("talk").clone();
            let mut talk = eostudio_core::project::blank_record(&talk_schema);
            talk.insert("npc_id".into(), Value::Ref(RefValue::Key(npc_key.clone())));
            // 150 fits the char encoding (0..=252) but is outside the game
            // range 0..=100.
            talk.insert("rate".into(), Value::Int(150));
            let mut message = Record::new();
            message.insert("message".into(), Value::Str("Hello".into()));
            talk.insert("messages".into(), Value::List(vec![Value::Struct(message)]));
            project.set_attached("talk", &npc_key, vec![talk]);
        }
        project.save(&NativeFs, &root).expect("save project");
    }
    let npc_file = project_dir.join(format!("npcs/{npc_key}.toml"));
    let untouched_toml = fs::read(&npc_file).expect("read NPC record TOML");

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let target = RecordRef::new("npcs", npc_key.clone());
    let value = |h: &Harness<App>, path: &str| {
        edit::value_at(
            &h.app().open.as_ref().expect("open project").project,
            &target,
            &FieldPath::new(path),
        )
        .unwrap_or_else(|error| panic!("value at {path}: {error}"))
    };
    let find_warning_row = |h: &Harness<App>, table: &str, index: usize, suffix: &str| {
        h.app()
            .problem_state
            .view
            .iter()
            .position(|row| {
                row.problem.code == "value-out-of-range"
                    && matches!(
                        &row.problem.location,
                        Location::Attached {
                            table: problem_table,
                            index: problem_index,
                            path,
                            ..
                        } if problem_table == table
                            && *problem_index == index
                            && path.as_str().ends_with(suffix)
                    )
            })
            .unwrap_or_else(|| panic!("value-out-of-range warning for {table}[{index}].{suffix}"))
    };
    let _ = find_warning_row(&h, "talk", 0, "rate");

    // Talk rate 150 displays as stored, unclamped, with the char encoding
    // capacity as its spin range and the game range still in the label.
    let doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    select_doc_tab(&mut h, &doc, "Talk");
    let _ = h.render();
    let rate_path = FieldPath::new("talk[0].rate");
    let rate_spin = {
        let editor = w2_editor(&h, &doc);
        let FieldBinding::IntSpin { widget } = editor.fields.get(&rate_path).unwrap_or_else(|| {
            panic!(
                "talk rate binding: {:?}",
                editor.fields.keys().collect::<Vec<_>>()
            )
        }) else {
            panic!("talk rate is a spin edit");
        };
        let rate_range = editor
            .range_label(&rate_path)
            .expect("talk rate range label");
        assert_eq!(h.ui()[rate_range].caption(), "0\u{2013}100");
        assert_eq!(h.ui()[rate_range].hint_text(), "Range 0\u{2013}100");
        *widget
    };
    assert_eq!(h.ui()[rate_spin].get_value(), 150);
    assert_eq!((h.ui()[rate_spin].min(), h.ui()[rate_spin].max()), (0, 252));
    let talk_tooltip = "150 is outside the usual range 0\u{2013}100. The game may not handle it.";
    assert_eq!(h.ui()[rate_spin].hint_text(), talk_tooltip);

    // Drop rate 64005 in the Drops grid displays as stored and is marked in
    // the error colour like a broken reference cell, with the warning tooltip.
    select_doc_tab(&mut h, &doc, "Drops");
    let _ = h.render();
    let (drops_grid, rate_col) = {
        let editor = w2_editor(&h, &doc);
        let drops = editor
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .expect("drops grid");
        let rate_col = drops
            .columns
            .iter()
            .position(|column| {
                column
                    .field
                    .as_ref()
                    .is_some_and(|field| field.name == "rate")
            })
            .expect("drops rate column");
        (drops.grid, rate_col)
    };
    assert_eq!(h.ui()[drops_grid].cell(0, rate_col), "64005");
    assert_eq!(
        h.ui()[drops_grid].cell_color(0, rate_col),
        Some(TextColor::Role(ColorRole::ErrorText)),
        "out-of-range grid cell is marked"
    );
    assert_eq!(
        h.ui()[drops_grid].hint_text(),
        "64005 is outside the usual range 0\u{2013}64,000. The game may not handle it."
    );

    // Screenshot of the marked talk rate field with its warning tooltip shown.
    select_doc_tab(&mut h, &doc, "Talk");
    w2_scroll_top(&mut h, &doc);
    let _ = h.render();
    let rect = h.widget_rect(rate_spin).expect("talk rate spin visible");
    h.pointer_move(Point::new(
        rect.x + rect.width / 2,
        rect.y + rect.height / 2,
    ));
    h.run_timers_after(Duration::from_millis(700));
    let _ = h.render();
    assert!(h.ui().has_tooltip(), "warning tooltip is shown");
    assert_eq!(h.ui().tooltip_text(), Some(talk_tooltip));
    save_app_screenshot(&mut h, "m49-l-out-of-range-tooltip.png");
    h.pointer_leave();
    let _ = h.render();

    // Opening, rendering and tabbing through leaves the stored value intact
    // and saving an untouched record keeps its TOML byte-identical.
    h.focus_widget(rate_spin);
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(value(&h, "talk[0].rate"), Value::Int(150));
    assert_eq!(value(&h, "drops[0].drops[0].rate"), Value::Int(64005));
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        fs::read(&npc_file).expect("read saved NPC record TOML"),
        untouched_toml,
        "untouched out-of-range record TOML is unchanged"
    );
    assert_eq!(
        value(&h, "talk[0].rate"),
        Value::Int(150),
        "opening and saving did not rewrite the talk rate"
    );
    assert_eq!(
        value(&h, "drops[0].drops[0].rate"),
        Value::Int(64005),
        "opening and saving did not rewrite the drop rate"
    );

    // Clicking the Problems row opens the record, switches to the field's tab
    // and focuses the out-of-range widget.
    h.send(Msg::Document(DocumentMsg::CloseAll));
    let _ = h.render();
    let talk_row = find_warning_row(&h, "talk", 0, "rate");
    h.send(Msg::Problems(ProblemsMsg::Activate(talk_row)));
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &doc);
    assert_eq!(editor.active_tab_caption(), "Talk");
    let FieldBinding::IntSpin {
        widget: focused_spin,
    } = editor
        .fields
        .get(&rate_path)
        .expect("talk rate binding after Problems navigation")
    else {
        panic!("talk rate is a spin edit");
    };
    let focused_spin = *focused_spin;
    assert!(
        h.has_focus(focused_spin),
        "Problems click focuses the out-of-range field"
    );
    assert_eq!(h.ui()[focused_spin].get_value(), 150);

    // Spinning from the out-of-range value moves one step from the stored value.
    h.press_key(InputKey::Up, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(value(&h, "talk[0].rate"), Value::Int(151));
    assert_eq!(h.ui()[focused_spin].get_value(), 151);
    assert_eq!(
        h.ui()[focused_spin].hint_text(),
        "151 is outside the usual range 0\u{2013}100. The game may not handle it."
    );

    // Typing an out-of-range value is accepted, marks the field and updates
    // the warning in the Problems dock.
    h.focus_widget(focused_spin);
    h.press_key(InputKey::End, Modifiers::NONE);
    for _ in 0..3 {
        h.press_key(InputKey::Backspace, Modifiers::NONE);
    }
    h.type_text("180");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(value(&h, "talk[0].rate"), Value::Int(180));
    assert_eq!(h.ui()[focused_spin].get_value(), 180);
    assert_eq!(
        h.ui()[focused_spin].hint_text(),
        "180 is outside the usual range 0\u{2013}100. The game may not handle it."
    );
    h.run_timers_after(Duration::from_millis(320));
    let edited_row = find_warning_row(&h, "talk", 0, "rate");
    let message = &h.app().problem_state.view[edited_row].problem.message;
    assert!(
        message.contains("180") && message.contains("0..=100"),
        "out-of-range warning updates after typing: {message}"
    );

    // Typing beyond the encoding capacity in a grid cell is rejected as before
    // and the stored value is kept.
    select_doc_tab(&mut h, &doc, "Drops");
    let _ = h.render();
    let (drops_grid, rate_col) = {
        let editor = w2_editor(&h, &doc);
        let drops = editor
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .expect("drops grid");
        let rate_col = drops
            .columns
            .iter()
            .position(|column| {
                column
                    .field
                    .as_ref()
                    .is_some_and(|field| field.name == "rate")
            })
            .expect("drops rate column");
        (drops.grid, rate_col)
    };
    h.ui()[drops_grid].select(Some((0, rate_col)));
    h.focus_widget(drops_grid);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    h.type_text("64009");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        value(&h, "drops[0].drops[0].rate"),
        Value::Int(64005),
        "beyond-capacity value is rejected"
    );
    assert_eq!(h.ui()[drops_grid].cell(0, rate_col), "64005");

    drop(h);
    set_startup_path_for_test(None);
}
