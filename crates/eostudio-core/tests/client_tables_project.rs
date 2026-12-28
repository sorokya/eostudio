use eostudio_core::client_tables::{CLIENT_TABLES_FILE, ClientTables};
use eostudio_core::edit::Command;
use eostudio_core::project::{Fs, MemoryFs, Project};

fn edited_11() -> ClientTables {
    let mut tables = ClientTables::defaults_03x();
    tables.npc[10].x = -20;
    tables
}

#[test]
fn new_project_writes_client_tables_and_loads_it_back() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Tables").expect("preset");
    assert_eq!(project.client_tables, ClientTables::defaults_03x());
    assert!(project.is_dirty());
    project.save(&fs, "proj").expect("save");
    let text = String::from_utf8(
        fs.read("proj/gfx/client_tables.toml")
            .expect("file written"),
    )
    .unwrap();
    assert!(text.contains("preset = \"0.3.x\""));
    assert!(text.contains("id = 11, x = -15, y = -9"));
    let loaded = Project::load(&fs, "proj").expect("load");
    assert_eq!(loaded.client_tables, project.client_tables);
    assert!(!loaded.is_dirty());
}

#[test]
fn project_without_file_uses_preset_defaults_and_writes_on_next_change() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.0.28", "Old").expect("preset");
    project.save(&fs, "proj").expect("save");
    fs.remove_file("proj/gfx/client_tables.toml")
        .expect("remove file");

    let mut loaded = Project::load(&fs, "proj").expect("load without file");
    assert_eq!(loaded.client_tables, ClientTables::defaults_0028());
    assert!(!loaded.is_dirty());
    assert!(loaded.broken_file(CLIENT_TABLES_FILE).is_none());

    // A change to the drawing values marks them dirty and writes the full file.
    loaded.set_client_tables(edited_11_with_0028_graphic_11());
    loaded.save(&fs, "proj").expect("save change");
    let text = String::from_utf8(fs.read("proj/gfx/client_tables.toml").expect("written")).unwrap();
    assert!(text.contains("preset = \"0.0.28\""));
    assert!(text.contains("id = 11, x = -20, y = -5"));
}

fn edited_11_with_0028_graphic_11() -> ClientTables {
    let mut tables = ClientTables::defaults_0028();
    tables.npc[10].x = -20;
    tables
}

#[test]
fn missing_client_tables_file_is_written_when_another_change_is_saved() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Missing").expect("preset");
    project.save(&fs, "proj").expect("save");
    fs.remove_file("proj/gfx/client_tables.toml")
        .expect("remove");
    let mut loaded = Project::load(&fs, "proj").expect("load");
    assert!(!loaded.is_dirty());
    // Change a different project file, then save: the missing file appears too.
    loaded.set_client_tables(edited_11());
    assert!(loaded.is_dirty());
    loaded.save(&fs, "proj").expect("save");
    assert!(fs.exists("proj/gfx/client_tables.toml").expect("exists"));
}

#[test]
fn malformed_client_tables_file_is_reported_kept_and_defaults_are_used() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Broken").expect("preset");
    project.save(&fs, "proj").expect("save");
    let bad = "version = 1\npreset = \"0.3.x\"\nnpc = [ { id = 1, x = \"oops\" } ]\n";
    fs.write("proj/gfx/client_tables.toml", bad.as_bytes())
        .expect("write bad");

    let mut loaded = Project::load(&fs, "proj").expect("load broken");
    assert_eq!(loaded.client_tables, ClientTables::defaults_03x());
    let broken = loaded
        .broken_file(CLIENT_TABLES_FILE)
        .expect("listed broken");
    assert!(
        broken.message.contains("npc[0]") || broken.line.is_some(),
        "error should carry a place: {broken:?}"
    );
    loaded.set_client_tables(edited_11());
    loaded
        .save(&fs, "proj")
        .expect("save does not overwrite broken");
    assert_eq!(
        String::from_utf8(fs.read("proj/gfx/client_tables.toml").expect("still there")).unwrap(),
        bad
    );
}

#[test]
fn client_tables_undo_redo_reload_recovery_and_dirty_state() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Undo").expect("preset");
    project.save(&fs, "proj").expect("save");
    let mut loaded = Project::load(&fs, "proj").expect("load");
    let before = loaded.client_tables.clone();
    let after = edited_11();
    let command = Command::SetClientTables {
        before: before.clone(),
        after: after.clone(),
    };
    let mut refs = eostudio_core::index::RefIndex::build(&loaded);
    let mut undo = eostudio_core::edit::UndoStack::new();
    undo.push(command, false);
    assert!(undo.undo(&mut loaded, &mut refs).expect("undo"));
    assert_eq!(loaded.client_tables, before);
    assert!(!loaded.is_dirty());
    assert!(undo.redo(&mut loaded, &mut refs).expect("redo"));
    assert_eq!(loaded.client_tables, after);
    assert!(loaded.is_dirty());

    // External reload reads the file.
    loaded.save(&fs, "proj").expect("save edit");
    let changed = loaded
        .client_tables
        .to_toml()
        .replace("id = 11, x = -20", "id = 11, x = -33");
    fs.write("proj/gfx/client_tables.toml", changed.as_bytes())
        .expect("external edit");
    let report = loaded.reload_changed_forced(&fs, "proj", &[CLIENT_TABLES_FILE.to_owned()]);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(loaded.client_tables.npc[10].x, -33);

    // Recovery snapshot carries the edited values and restores them dirty.
    let mut edited = loaded.client_tables.clone();
    edited.npc[10].x = -44;
    loaded.set_client_tables(edited);
    assert!(loaded.is_dirty());
    let snapshot = loaded.recovery_files();
    assert!(
        snapshot
            .items
            .iter()
            .any(|item| item.path == CLIENT_TABLES_FILE)
    );
    let mut fresh_project = Project::from_preset("0.3.x", "Restore").expect("preset");
    fresh_project.save(&fs, "fresh").expect("fresh save");
    let mut fresh = Project::load(&fs, "fresh").expect("fresh load");
    let report = fresh.restore_recovery(&fs, "fresh", &snapshot.items);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(fresh.client_tables.npc[10].x, -44);
    assert!(fresh.is_dirty());
}
