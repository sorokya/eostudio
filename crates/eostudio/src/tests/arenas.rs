use super::harness::*;
use crate::arena_doc::{ArenaMsg, PlaceCoord};
use eostudio_core::map_model::{map_height, map_width, spec_attr_str, spec_i32_at, spec_variant};
use eostudio_core::record::Value;
use eostudio_formats::arenas::{self as arena_format, Place};
use eostudio_formats::loss::LossReport;
use eostudio_formats::{ConflictCounts, ConflictPolicy};

struct ArenaFixture {
    _temp: TempDir,
    _hooks: TestHooks,
    h: Harness<App>,
    arena_key: Key,
    map_key: Key,
    doc: DocKey,
}

impl ArenaFixture {
    fn places(&self) -> Vec<Place> {
        let project = &self.h.app().open.as_ref().expect("open").project;
        let schema = project.schema("arenas").expect("schema");
        let record = project.tables["arenas"][&self.arena_key].clone();
        arena_format::extract(schema, &record, 0).places
    }

    fn arena_ui(&self) -> &crate::arena_doc::ArenaUi {
        self.h
            .app()
            .documents
            .iter()
            .find(|document| document.key == self.doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.arena.as_deref())
            .expect("arena page")
    }

    fn screen_point(&self, tile: (i32, i32)) -> Point {
        let arena = self.arena_ui();
        let overlay = self.h.widget_rect(arena.overlay).expect("overlay visible");
        let (sx, sy) = arena.tile_screen_point(tile);
        Point::new(overlay.x + sx, overlay.y + sy)
    }

    fn click_tile(&mut self, tile: (i32, i32)) {
        let point = self.screen_point(tile);
        let overlay = self
            .h
            .widget_rect(self.arena_ui().overlay)
            .expect("overlay");
        assert!(
            point.x > overlay.x
                && point.x < overlay.right()
                && point.y > overlay.y
                && point.y < overlay.bottom(),
            "tile {tile:?} visible at {point:?} in {overlay:?}"
        );
        self.h.click(point);
        self.h.paint();
    }

    fn select_row(&mut self, row: usize) {
        self.h.send(Msg::Arena(ArenaMsg::SelectPlace {
            doc: self.doc.clone(),
            row: Some(row),
        }));
        self.h.paint();
    }

    fn undo(&mut self) {
        self.h.send(Msg::Menu(MenuMsg::Undo));
        self.h.paint();
        self.h.paint();
    }
}

fn open_arena_fixture(label: &str, width: i32, height: i32) -> Option<ArenaFixture> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let (arena_key, map_key) = super::fixture::prepare_client_project(
        &server,
        &client_dir,
        &project_dir,
        "Arena Page Test",
        |project| {
            let mut conflicts = ConflictCounts::default();
            let mut warnings = Vec::new();
            let mut losses = LossReport::new("test", "builtin arenas", "project");
            let count = arena_format::import_builtin_arenas(
                project,
                ConflictPolicy::Skip,
                &mut conflicts,
                &mut warnings,
                &mut losses,
            );
            assert_eq!(count, 5, "five original arenas imported");
            let schema = project.schema("arenas").expect("arenas schema").clone();
            let (key, _) = arena_format::project_arenas(project)
                .into_iter()
                .find(|(_, map_id, _)| *map_id == 46)
                .map(|(key, _, spec)| (key, spec))
                .expect("map 46 arena");
            let record = project.tables["arenas"][&key].clone();
            let map_field = schema
                .fields
                .iter()
                .find(|field| field.role(&Role::ArenaMap))
                .expect("arena map field");
            let map_key = match record.get(&map_field.name) {
                Some(Value::Ref(RefValue::Key(key))) => key.clone(),
                other => panic!("arena map reference: {other:?}"),
            };
            (key, map_key)
        },
    );
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let form = h.app().form;
    h.ui().set_form_size(form, width, height);
    h.paint();
    h.paint();
    let doc = m47_v1_open_record(&mut h, "arenas", &arena_key);
    Some(ArenaFixture {
        _temp: temp,
        _hooks: hooks,
        h,
        arena_key,
        map_key,
        doc,
    })
}

#[test]
fn arena_page_shows_original_arenas_and_edits_places() {
    let Some(mut f) = open_arena_fixture("arena-page", 1024, 768) else {
        eprintln!("skipping arena page test: test data is missing");
        return;
    };
    let initial = f.places();
    assert_eq!(initial.len(), 8, "map 46 has eight places");
    assert_eq!(
        initial[0],
        Place {
            from_x: 11,
            from_y: 44,
            to_x: 12,
            to_y: 24
        }
    );
    let (
        overlay_handle,
        time_edit,
        enabled_check,
        fighters_spin,
        list,
        from_x_spin,
        pick_button,
        add_button,
        delete_button,
    ) = {
        let arena = f.arena_ui();
        (
            arena.overlay,
            arena.time_edit,
            arena.enabled_check,
            arena.fighters_spin,
            arena.list,
            arena.from_x_spin,
            arena.pick_button,
            arena.add_button,
            arena.delete_button,
        )
    };
    assert_eq!(
        f.h.ui()[time_edit].text(),
        "93.75",
        "original 60 ticks is 93.75 seconds"
    );
    assert!(f.h.ui()[enabled_check].is_checked());
    assert_eq!(f.h.ui()[fighters_spin].get_value(), 4);
    let overlay = f.h.widget_rect(overlay_handle).expect("overlay");
    assert!(
        overlay.width >= 240 && overlay.height >= 120,
        "map area fits: {overlay:?}"
    );
    assert_eq!(f.h.ui()[list].selection(), None);

    // Select the first place with the list and edit its tiles with the spins.
    let list_rect = f.h.widget_rect(list).expect("list");
    f.h.click(Point::new(list_rect.x + 20, list_rect.y + 25));
    f.h.paint();
    assert_eq!(f.h.ui()[list].selection(), Some(0));
    assert!(f.h.ui()[from_x_spin].is_enabled());
    assert_eq!(f.h.ui()[from_x_spin].get_value(), 11);
    f.h.ui()[from_x_spin].set_value(12);
    f.h.send(Msg::Arena(ArenaMsg::SetPlaceCoord {
        doc: f.doc.clone(),
        row: 0,
        field: PlaceCoord::FromX,
        value: 12,
    }));
    f.h.paint();
    assert_eq!(f.places()[0].from_x, 12);
    f.undo();
    assert_eq!(f.places()[0], initial[0], "spin edit undoes");

    // Pick On Map: click the button, then the waiting tile, then the arena tile.
    f.h.click_widget(pick_button);
    f.h.paint();
    f.click_tile((13, 44));
    f.click_tile((12, 17));
    let after_pick = f.places();
    assert_eq!(
        after_pick[0],
        Place {
            from_x: 13,
            from_y: 44,
            to_x: 12,
            to_y: 17
        },
        "Pick on Map replaces both endpoints"
    );
    f.undo();
    assert_eq!(f.places()[0], initial[0], "Pick on Map is one undo step");

    // Drag the waiting tile to a new tile; the line and markers follow the drag.
    f.select_row(0);
    let start = f.screen_point((11, 44));
    let target = f.screen_point((15, 44));
    f.h.pointer_move(start);
    f.h.mouse_button(MouseButton::Left, true);
    f.h.paint();
    f.h.pointer_move(target);
    f.h.paint();
    assert_eq!(
        f.arena_ui().drag_tile_for_test(),
        Some((15, 44)),
        "dragging tracks the tile under the pointer"
    );
    f.h.mouse_button(MouseButton::Left, false);
    f.h.paint();
    f.h.paint();
    assert_eq!(f.places()[0].from_x, 15, "drag moves the waiting tile");
    assert_eq!(f.places()[0].from_y, 44);
    assert_eq!(f.places()[0].to_x, 12, "drag leaves the arena tile alone");
    f.undo();
    assert_eq!(f.places()[0], initial[0], "drag is one undo step");

    // Add Place: click the button, then a waiting tile, then an arena tile.
    f.h.click_widget(add_button);
    f.h.paint();
    f.click_tile((17, 44));
    f.click_tile((18, 24));
    let after_add = f.places();
    assert_eq!(after_add.len(), initial.len() + 1);
    assert_eq!(
        after_add[initial.len()],
        Place {
            from_x: 17,
            from_y: 44,
            to_x: 18,
            to_y: 24
        }
    );
    f.undo();
    assert_eq!(f.places().len(), initial.len(), "Add Place undoes");

    // Esc cancels a pending Add Place after the first click.
    f.h.click_widget(add_button);
    f.h.paint();
    f.click_tile((17, 44));
    assert_eq!(f.arena_ui().add_from_for_test(), Some((17, 44)));
    f.h.press_key(BevelKey::Escape, Modifiers::NONE);
    f.h.paint();
    assert!(!f.arena_ui().add_mode_for_test());
    assert_eq!(f.places().len(), initial.len());

    // Delete button removes the selected place.
    f.select_row(0);
    f.h.click_widget(delete_button);
    f.h.paint();
    f.h.paint();
    assert_eq!(f.places().len(), initial.len() - 1);
    f.undo();
    assert_eq!(f.places(), initial, "Delete Place undoes");

    // A wall tile is refused with a clear status message.
    let wall_tile = {
        let project = &f.h.app().open.as_ref().expect("open").project;
        let schema = project.map_schema().expect("map schema");
        let map = project.map_documents.get(&f.map_key).expect("map");
        let overlay = f.h.widget_rect(f.arena_ui().overlay).expect("overlay");
        let mut found = None;
        'search: for y in 0..=map_height(map, schema) {
            for x in 0..=map_width(map, schema) {
                let Some(value) = spec_i32_at(map, schema, x, y) else {
                    continue;
                };
                let variant = spec_variant(schema, value).unwrap_or("");
                let glyph = spec_attr_str(schema, value, "glyph").unwrap_or("");
                if !variant.eq_ignore_ascii_case("wall") && !glyph.eq_ignore_ascii_case("wall") {
                    continue;
                }
                let (sx, sy) = f.arena_ui().tile_screen_point((x, y));
                let point = Point::new(overlay.x + sx, overlay.y + sy);
                if point.x > overlay.x + 6
                    && point.x < overlay.right() - 6
                    && point.y > overlay.y + 6
                    && point.y < overlay.bottom() - 6
                {
                    found = Some((x, y));
                    break 'search;
                }
            }
        }
        found.expect("a visible wall tile on the arena map")
    };
    f.h.click_widget(add_button);
    f.h.paint();
    f.click_tile(wall_tile);
    assert_eq!(
        status_message_text(&mut f.h),
        "Walls cannot be used as arena places"
    );
    assert_eq!(f.places().len(), initial.len());
    assert!(
        f.arena_ui().add_mode_for_test(),
        "the pick can continue after a wall"
    );
    assert_eq!(f.arena_ui().add_from_for_test(), None);
    f.h.press_key(BevelKey::Escape, Modifiers::NONE);
    f.h.paint();
    assert!(!f.arena_ui().add_mode_for_test());

    // Time between rounds shows seconds and stores ticks.
    type_into_edit(&mut f.h, time_edit, "30");
    let record =
        f.h.app().open.as_ref().expect("open").project.tables["arenas"][&f.arena_key].clone();
    let schema =
        f.h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .schema("arenas")
            .expect("schema")
            .clone();
    assert_eq!(arena_format::extract(&schema, &record, 0).time_ticks, 480);

    // Enabled checkbox toggles the stored flag.
    f.h.click_widget(enabled_check);
    f.h.paint();
    let record =
        f.h.app().open.as_ref().expect("open").project.tables["arenas"][&f.arena_key].clone();
    assert!(!arena_format::extract(&schema, &record, 0).enabled);
    f.h.click_widget(enabled_check);
    f.h.paint();
    let record =
        f.h.app().open.as_ref().expect("open").project.tables["arenas"][&f.arena_key].clone();
    assert!(arena_format::extract(&schema, &record, 0).enabled);

    save_app_screenshot(&mut f.h, "r12-arenas-page-1024.png");
}

fn type_into_edit(h: &mut Harness<App>, handle: Handle<bevel::Edit<Msg>>, text: &str) {
    h.focus_widget(handle);
    h.press_key(InputKey::Char('a'), command_modifiers());
    h.type_text(text);
    h.paint();
}

fn wait_for_import_done(h: &mut Harness<App>, target: &Path) {
    let deadline = Instant::now() + Duration::from_secs(120);
    while !h
        .app()
        .open
        .as_ref()
        .is_some_and(|open| open.path == target)
        || h.app().import_dialog.is_some()
        || h.app().build_state.active_token.is_some()
    {
        assert!(Instant::now() < deadline, "import timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    h.paint();
}

#[test]
fn arena_import_dialog_offers_builtin_arenas_unchecked() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping built-in arena import dialog test: test data is missing");
        return;
    };
    let temp = TempDir::new("arena-import-dialog");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let target = temp.path.join("imported");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
    h.send(Msg::Menu(MenuMsg::ImportProject));
    h.paint();
    let (target_edit, target_path) = {
        let dialog = h.app().import_dialog.as_ref().expect("import dialog");
        (dialog.target_edit, target.to_string_lossy().into_owned())
    };
    h.focus_widget(target_edit);
    h.type_text(&target_path);
    h.send(Msg::Work(
        crate::dialogs::messages::WorkMsg::ImportProjectFolder(target_path),
    ));
    h.send(Msg::Work(
        crate::dialogs::messages::WorkMsg::ImportAddPaths(vec![server.to_path_buf()]),
    ));
    h.paint();
    h.paint();
    let row = {
        let dialog = h.app().import_dialog.as_ref().expect("import dialog");
        let labels: Vec<&str> = dialog
            .rows
            .iter()
            .map(|row| row.info.label.as_str())
            .collect();
        let row = dialog
            .rows
            .iter()
            .position(|row| row.info.label == "Arenas built into the original server")
            .unwrap_or_else(|| panic!("built-in arenas row in {labels:?}"));
        assert!(!dialog.rows[row].include, "unchecked by default");
        assert!(dialog.rows[row].info.selectable());
        row
    };
    h.send(Msg::Work(
        crate::dialogs::messages::WorkMsg::ImportToggleInclude(row, true),
    ));
    h.paint();
    let ok = h.app().import_dialog.as_ref().expect("import dialog").ok;
    h.click_widget(ok);
    wait_for_import_done(&mut h, &target);
    let project = &h.app().open.as_ref().expect("open project").project;
    assert_eq!(
        project.tables["arenas"].len(),
        5,
        "built-in arenas imported"
    );
}
