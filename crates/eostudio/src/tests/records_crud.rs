use super::harness::*;
use bevel::Edit;
use eostudio_core::index::{RefSite, Source};

fn load_project(h: &mut Harness<App>, project_dir: &Path) {
    let _ = project_dir;
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let _ = h.render();
}

fn item_with_refs(project: &Project, refs: &RefIndex) -> Option<(Key, Vec<RefSite>)> {
    let items = project.tables.get("items")?;
    let mut best: Option<(usize, Key, Vec<RefSite>)> = None;
    for key in items.keys() {
        let sites = refs.refs_to("items", key).to_vec();
        if sites.is_empty() {
            continue;
        }
        let mut score = sites.len();
        if sites
            .iter()
            .any(|site| matches!(site.source, Source::Record { .. } | Source::Attached { .. }))
        {
            score += 100;
        }
        if sites
            .iter()
            .any(|site| matches!(site.source, Source::Map { .. }))
        {
            score += 10;
        }
        if best
            .as_ref()
            .is_none_or(|(best_score, _, _)| score > *best_score)
        {
            best = Some((score, key.clone(), sites));
        }
    }
    best.map(|(_, key, sites)| (key, sites))
}

fn button_with_caption(h: &mut Harness<App>, caption: &str) -> Option<Handle<Button<Msg>>> {
    let widgets = h.widgets::<Button<Msg>>();
    widgets.into_iter().find(|button| {
        h.ui()[*button].caption().replace('&', "") == caption && h.widget_rect(*button).is_some()
    })
}

fn type_into(h: &mut Harness<App>, edit: Handle<Edit<Msg>>, text: &str) {
    h.focus_widget(edit);
    h.ui()[edit].select_all();
    if text.is_empty() {
        h.press_key(InputKey::Backspace, Modifiers::NONE);
    } else {
        h.type_text(text);
    }
    let _ = h.render();
}

#[test]
fn m5_a_delete_dialog_lists_references_links_and_undoes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping m5_a_delete_dialog_lists_references_links_and_undoes: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping m5_a_delete_dialog_lists_references_links_and_undoes: client data is missing"
        );
        return;
    };
    let temp = TempDir::new("m5-a-delete");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    load_project(&mut h, &project_dir);

    let (item_key, sites, lock_id) = {
        let app = h.app();
        let open = app.open.as_ref().expect("open project");
        let (key, sites) = item_with_refs(&open.project, &open.refs).expect("referenced item");
        let lock_id = open
            .project
            .lock
            .table("items")
            .and_then(|lock| lock.id_of(&key));
        (key, sites, lock_id)
    };

    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: format!("record:items:{item_key}"),
    }));
    let _ = h.render();
    assert!(h.app().delete_dialog.is_some(), "delete dialog opens");
    let links: Vec<Handle<bevel::LinkLabel<Msg>>> = h
        .widgets::<bevel::LinkLabel<Msg>>()
        .into_iter()
        .filter(|link| h.widget_rect(*link).is_some())
        .collect();
    assert_eq!(links.len(), sites.len(), "dialog lists every reference");
    let captions: Vec<String> = links
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    let expected: Vec<String> = {
        let open = h.app().open.as_ref().unwrap();
        sites
            .iter()
            .map(|site| crate::editor::record::format_source_site(&open.project, site))
            .collect()
    };
    assert_eq!(captions, expected);
    let delete_form = h.app().delete_dialog.as_ref().unwrap().form;
    assert!(
        h.ui()
            .form_caption(delete_form)
            .is_some_and(|caption| caption.starts_with("Delete ")),
        "delete dialog caption"
    );
    save_app_screenshot(&mut h, "m5-a-delete-dialog.png");

    // Clicking a name link closes the dialog and opens the referencing record.
    let target_site = sites
        .iter()
        .position(|site| {
            matches!(
                site.source,
                Source::Record { .. } | Source::Attached { .. } | Source::Map { .. }
            )
        })
        .expect("a linkable reference");
    let site = &sites[target_site];
    let expected_doc = match &site.source {
        Source::Record { table, key } => Some(DocKey::Record {
            table: table.clone(),
            key: key.clone(),
        }),
        Source::Attached {
            owner_table,
            owner_key,
            ..
        } => Some(DocKey::Record {
            table: owner_table.clone(),
            key: owner_key.clone(),
        }),
        Source::Map { key, .. } => Some(DocKey::Map(key.clone())),
        Source::Quest { .. } => None,
    };
    let link = links[target_site];
    h.click_widget(link);
    let _ = h.render();
    assert!(h.app().delete_dialog.is_none(), "link closes the dialog");
    if let Some(expected_doc) = expected_doc {
        assert!(
            h.app().documents.iter().any(|doc| doc.key == expected_doc),
            "link opened {expected_doc:?}"
        );
    }

    // Deleting leaves references dangling and closes the record if open.
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    })));
    let _ = h.render();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: format!("record:items:{item_key}"),
    }));
    let _ = h.render();
    let delete_button = button_with_caption(&mut h, "Delete").expect("Delete button");
    h.click_widget(delete_button);
    let _ = h.render();
    assert!(h.app().delete_dialog.is_none());
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(!open.project.tables["items"].contains_key(&item_key));
        assert_eq!(open.refs.refs_to("items", &item_key).len(), sites.len());
        assert_eq!(
            open.project
                .lock
                .table("items")
                .and_then(|lock| lock.id_of(&item_key)),
            None
        );
    }
    assert!(
        !h.app().documents.iter().any(|doc| doc.key
            == DocKey::Record {
                table: "items".to_owned(),
                key: item_key.clone(),
            }),
        "the deleted record's open document closes"
    );
    assert!(
        h.app().project_undo.can_undo(),
        "delete is one project undo step"
    );

    // Undo restores the record and its locked id; redo deletes it again.
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(open.project.tables["items"].contains_key(&item_key));
        assert_eq!(
            open.project
                .lock
                .table("items")
                .and_then(|lock| lock.id_of(&item_key)),
            lock_id
        );
    }
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert!(!h.app().open.as_ref().unwrap().project.tables["items"].contains_key(&item_key));
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(h.app().open.as_ref().unwrap().project.tables["items"].contains_key(&item_key));
}

#[test]
fn m5_a_rename_dialog_validates_rewrites_and_undoes_as_one_step() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m5_a_rename_dialog: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m5_a_rename_dialog: client data is missing");
        return;
    };
    let temp = TempDir::new("m5-a-rename");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    load_project(&mut h, &project_dir);

    let (item_key, ref_count, lock_id, other_item_key) = {
        let app = h.app();
        let open = app.open.as_ref().expect("open project");
        let (key, sites) = item_with_refs(&open.project, &open.refs).expect("referenced item");
        let ref_count = sites.len();
        let lock_id = open
            .project
            .lock
            .table("items")
            .and_then(|lock| lock.id_of(&key));
        let other_item_key = open.project.tables["items"]
            .keys()
            .find(|candidate| **candidate != key)
            .cloned()
            .expect("another item");
        (key, ref_count, lock_id, other_item_key)
    };

    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "Edited before rename".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    {
        let app = h.app();
        let document = app.documents.iter().find(|d| d.key == doc).unwrap();
        assert!(document.undo.can_undo());
        assert_eq!(
            document
                .undo
                .undo_command()
                .and_then(Command::target)
                .unwrap()
                .key,
            item_key
        );
    }

    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameKey,
        node_key: format!("record:items:{item_key}"),
    }));
    let _ = h.render();
    let (edit, validation, references, ok) = {
        let dialog = h
            .app()
            .rename_key_dialog
            .as_ref()
            .expect("rename dialog opens");
        (dialog.edit, dialog.validation, dialog.references, dialog.ok)
    };
    let references_caption = h.ui()[references].caption().to_owned();
    assert!(
        references_caption.contains(&ref_count.to_string())
            && references_caption.contains("reference"),
        "reference count shown: {references_caption}"
    );

    // Live validation: allowed characters, empty, uniqueness.
    type_into(&mut h, edit, "Bad Key");
    assert!(!h.ui()[ok].is_enabled(), "invalid characters disable OK");
    let caption = h.ui()[validation].caption().to_owned();
    assert!(
        caption.contains("Only lowercase letters, digits, _ and - are allowed"),
        "validation explains the character rule: {caption}"
    );
    type_into(&mut h, edit, "");
    assert!(!h.ui()[ok].is_enabled(), "empty key disables OK");
    assert_eq!(
        h.ui()[validation].caption(),
        "Key cannot be empty",
        "validation explains empty key"
    );
    type_into(&mut h, edit, other_item_key.as_str());
    assert!(!h.ui()[ok].is_enabled(), "duplicate key disables OK");
    assert!(
        h.ui()[validation]
            .caption()
            .starts_with("Key already used by "),
        "validation explains duplicate: {}",
        h.ui()[validation].caption()
    );
    let new_key_text = format!("{}_renamed", item_key);
    type_into(&mut h, edit, &new_key_text);
    assert!(h.ui()[ok].is_enabled(), "valid key enables OK");
    assert_eq!(
        h.ui()[validation].caption(),
        "Key is available.",
        "valid key message"
    );
    save_app_screenshot(&mut h, "m5-a-rename-dialog.png");
    h.click_widget(ok);
    let _ = h.render();
    assert!(h.app().rename_key_dialog.is_none());

    let new_key = Key::new(new_key_text).unwrap();
    {
        let app = h.app();
        let open = app.open.as_ref().unwrap();
        assert!(!open.project.tables["items"].contains_key(&item_key));
        assert!(open.project.tables["items"].contains_key(&new_key));
        assert_eq!(open.refs.count_refs_to("items", &item_key), 0);
        assert_eq!(open.refs.count_refs_to("items", &new_key), ref_count);
        assert_eq!(
            open.project
                .lock
                .table("items")
                .and_then(|lock| lock.id_of(&new_key)),
            lock_id
        );
        let new_doc = DocKey::Record {
            table: "items".to_owned(),
            key: new_key.clone(),
        };
        let document = app
            .documents
            .iter()
            .find(|document| document.key == new_doc)
            .expect("renamed document key updated");
        assert!(
            document
                .editor
                .as_ref()
                .is_some_and(|editor| editor.target.key == new_key)
        );
        assert_eq!(
            document
                .undo
                .undo_command()
                .and_then(Command::target)
                .unwrap()
                .key,
            new_key,
            "document undo entries remapped to the new key"
        );
        assert_eq!(
            app.project_undo.undo_command().map(Command::label),
            Some(format!("Rename key {item_key}"))
        );
    }

    // The Edit menu names the project command while the tree has focus.
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    let _ = tree;
    h.send(Msg::Editor(EditorMsg::FocusChanged {
        new: Some(tree.id()),
    }));
    h.press_key(InputKey::Char('e'), Modifiers::ALT);
    let items = h.menu_items();
    assert!(
        items.iter().any(|(caption, _)| {
            caption
                .replace('&', "")
                .starts_with(&format!("Undo Rename key {item_key}"))
        }),
        "Edit menu names the command: {items:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let app = h.app();
        let open = app.open.as_ref().unwrap();
        assert!(open.project.tables["items"].contains_key(&item_key));
        assert!(!open.project.tables["items"].contains_key(&new_key));
        assert_eq!(open.refs.count_refs_to("items", &item_key), ref_count);
        assert_eq!(
            open.project
                .lock
                .table("items")
                .and_then(|lock| lock.id_of(&item_key)),
            lock_id
        );
        let document = app
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("document key restored");
        assert_eq!(
            document
                .undo
                .undo_command()
                .and_then(Command::target)
                .unwrap()
                .key,
            item_key
        );
    }
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    {
        let app = h.app();
        let open = app.open.as_ref().unwrap();
        assert!(open.project.tables["items"].contains_key(&new_key));
        assert_eq!(open.refs.count_refs_to("items", &new_key), ref_count);
    }
}

#[test]
fn m5_a_maps_new_duplicate_rename_and_delete_keyboard_and_dialog() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m5_a_maps_crud: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m5_a_maps_crud: client data is missing");
        return;
    };
    let temp = TempDir::new("m5-a-maps");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    load_project(&mut h, &project_dir);

    let tree = h.app().project_tree;
    let maps_node = h.ui()[tree].find("table:maps").expect("Maps table node");
    h.ui()[tree].select(Some(maps_node));
    h.focus_widget(tree);
    h.press_key(InputKey::Char('n'), Modifiers::CTRL);
    let _ = h.render();
    let (width_edit, height_edit, validation, ok) = {
        let dialog = h
            .app()
            .new_map_dialog
            .as_ref()
            .expect("new map dialog opens from Ctrl+N on a table");
        (
            dialog.width_edit,
            dialog.height_edit,
            dialog.validation,
            dialog.ok,
        )
    };
    type_into(&mut h, width_edit, "999");
    assert!(!h.ui()[ok].is_enabled(), "out-of-range width disables OK");
    assert!(
        h.ui()[validation].caption().contains("Width"),
        "validation names width: {}",
        h.ui()[validation].caption()
    );
    type_into(&mut h, width_edit, "10");
    type_into(&mut h, height_edit, "8");
    assert!(h.ui()[ok].is_enabled(), "valid size enables OK");
    h.click_widget(ok);
    let _ = h.render();
    assert!(h.app().new_map_dialog.is_none());

    let new_map_key = {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.map_schema().expect("maps schema");
        let (key, map) = open
            .project
            .map_documents
            .iter()
            .find(|(_, map)| map_name(map, schema) == "New Map")
            .expect("new map created");
        assert_eq!(map_width(map, schema), 10);
        assert_eq!(map_height(map, schema), 8);
        key.clone()
    };
    assert_eq!(
        h.ui()[tree]
            .selection()
            .and_then(|node| h.ui()[tree].key(node)),
        Some(format!("map:{new_map_key}").as_str()),
        "new map selected in the tree"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .any(|doc| doc.key == DocKey::Map(new_map_key.clone())),
        "new map document opens"
    );

    // Duplicate the new map.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Duplicate,
        node_key: format!("map:{new_map_key}"),
    }));
    let _ = h.render();
    let copy_key = {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.map_schema().expect("maps schema");
        let (key, map) = open
            .project
            .map_documents
            .iter()
            .find(|(key, map)| **key != new_map_key && map_name(map, schema) == "New Map copy")
            .expect("duplicated map");
        assert_eq!(map_width(map, schema), 10);
        assert_eq!(map_height(map, schema), 8);
        key.clone()
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|doc| doc.key == DocKey::Map(copy_key.clone()))
    );

    // F2 on the selected map row renames the key.
    h.focus_widget(tree);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    let _ = h.render();
    let (edit, ok) = {
        let dialog = h
            .app()
            .rename_key_dialog
            .as_ref()
            .expect("F2 opens the rename key dialog");
        (dialog.edit, dialog.ok)
    };
    type_into(&mut h, edit, "harbor");
    assert!(h.ui()[ok].is_enabled());
    h.click_widget(ok);
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(!open.project.map_documents.contains_key(&copy_key));
        assert!(open.project.map_documents.contains_key(&hero_key("harbor")));
    }
    assert!(
        h.app()
            .documents
            .iter()
            .any(|doc| doc.key == DocKey::Map(hero_key("harbor")))
    );
    assert!(
        !h.app()
            .documents
            .iter()
            .any(|doc| doc.key == DocKey::Map(copy_key.clone()))
    );

    // Del on the selected map row shows the D17 dialog; Delete closes its doc.
    let harbor_node = h.ui()[tree].find("map:harbor").expect("renamed map node");
    h.ui()[tree].select(Some(harbor_node));
    h.focus_widget(tree);
    h.press_key(InputKey::Delete, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.app().delete_dialog.is_some(),
        "Del opens the delete dialog"
    );
    let delete_button = button_with_caption(&mut h, "Delete").expect("Delete button");
    h.click_widget(delete_button);
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(!open.project.map_documents.contains_key(&hero_key("harbor")));
    }
    assert!(
        !h.app()
            .documents
            .iter()
            .any(|doc| doc.key == DocKey::Map(hero_key("harbor"))),
        "deleted map's document closes"
    );
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .map_documents
            .contains_key(&hero_key("harbor"))
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert!(
        !h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .map_documents
            .contains_key(&hero_key("harbor"))
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Deleting a map referenced by warps warns with links to the warp maps.
    let (warp_target, warp_source_map) = {
        let open = h.app().open.as_ref().unwrap();
        let mut found = None;
        let schema = open.project.map_schema().expect("maps schema");
        for key in open.project.map_documents.keys() {
            for site in open.refs.refs_to("maps", key) {
                if let Source::Map {
                    key: source_key,
                    site: map_site,
                } = &site.source
                    && schema
                        .entity_layer(&map_site.layer)
                        .and_then(|layer| layer.role.as_deref())
                        == Some("warp")
                {
                    found = Some((key.clone(), source_key.clone()));
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        found.expect("test maps have an inbound warp")
    };
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: format!("map:{warp_target}"),
    }));
    let _ = h.render();
    let links: Vec<Handle<bevel::LinkLabel<Msg>>> = h
        .widgets::<bevel::LinkLabel<Msg>>()
        .into_iter()
        .filter(|link| h.widget_rect(*link).is_some())
        .collect();
    let warp_link = links
        .into_iter()
        .find(|link| h.ui()[*link].caption().contains("Warp"))
        .expect("delete dialog lists the inbound warp");
    h.click_widget(warp_link);
    let _ = h.render();
    assert!(h.app().delete_dialog.is_none());
    assert!(
        h.app()
            .documents
            .iter()
            .any(|doc| doc.key == DocKey::Map(warp_source_map.clone()))
    );
}

fn hero_key(name: &str) -> Key {
    Key::new(name).unwrap()
}

#[test]
fn m5_a_undo_routing_follows_focus_and_drops_deleted_undo_entries() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m5_a_undo_routing: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m5_a_undo_routing: client data is missing");
        return;
    };
    let temp = TempDir::new("m5-a-routing");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    load_project(&mut h, &project_dir);

    let item_key = {
        let open = h.app().open.as_ref().unwrap();
        open.project.tables["items"]
            .keys()
            .find(|key| {
                open.project.tables["items"][*key]
                    .get("name")
                    .is_some_and(|value| matches!(value, Value::Str(name) if !name.is_empty()))
            })
            .cloned()
            .expect("named item")
    };
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let name_path = FieldPath::new("name");
    let old_name = {
        let open = h.app().open.as_ref().unwrap();
        match edit::value_at(
            &open.project,
            &RecordRef::new("items", item_key.clone()),
            &name_path,
        )
        .unwrap()
        {
            Value::Str(name) => name,
            other => panic!("name is a string: {other:?}"),
        }
    };
    let new_name = format!("{old_name} edited");
    let name_edit = {
        let app = h.app();
        let editor = app
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .expect("record editor");
        match editor.fields.get(&name_path) {
            Some(FieldBinding::Str { widget }) => *widget,
            other => panic!("name binding: {other:?}"),
        }
    };
    h.focus_widget(name_edit);
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: name_path.clone(),
        value: new_name.clone(),
        coalesce: false,
    }));
    let _ = h.render();

    // With the tree focused, Undo talks to the empty project stack, not the document.
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(
                &open.project,
                &RecordRef::new("items", item_key.clone()),
                &name_path
            )
            .unwrap(),
            Value::Str(new_name.clone())
        );
    }

    // Make a project command (New item from the table) and undo it from the tree.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:items".to_owned(),
    }));
    let _ = h.render();
    let created_key = {
        let open = h.app().open.as_ref().unwrap();
        open.project.tables["items"]
            .keys()
            .find(|key| **key != item_key && key.as_str().starts_with("item_"))
            .cloned()
            .expect("new item key from the fallback prefix")
    };
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(!open.project.tables["items"].contains_key(&created_key));
        assert_eq!(
            edit::value_at(
                &open.project,
                &RecordRef::new("items", item_key.clone()),
                &name_path
            )
            .unwrap(),
            Value::Str(new_name.clone()),
            "project undo does not touch document edits"
        );
    }

    // With the document focused, Undo reverts the document edit.
    let name_edit = {
        let app = h.app();
        let editor = app
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .expect("record editor after refresh");
        match editor.fields.get(&name_path) {
            Some(FieldBinding::Str { widget }) => *widget,
            other => panic!("name binding: {other:?}"),
        }
    };
    h.focus_widget(name_edit);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(
                &open.project,
                &RecordRef::new("items", item_key.clone()),
                &name_path
            )
            .unwrap(),
            Value::Str(old_name.clone())
        );
    }

    // Deleting an edited record closes its document and drops its undo entries
    // with a status message; undo brings the record back.
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: name_path.clone(),
        value: new_name.clone(),
        coalesce: false,
    }));
    let _ = h.render();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: format!("record:items:{item_key}"),
    }));
    let _ = h.render();
    let delete_button = button_with_caption(&mut h, "Delete").expect("Delete button");
    h.click_widget(delete_button);
    let _ = h.render();
    assert!(
        !h.app().documents.iter().any(|document| document.key == doc),
        "deleted record document closes"
    );
    let status = h.app().status;
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("Dropped 1 undo step") && message.contains(&format!("items/{item_key}")),
        "status reports dropped undo entries: {message}"
    );
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(open.project.tables["items"].contains_key(&item_key));
    }
}
