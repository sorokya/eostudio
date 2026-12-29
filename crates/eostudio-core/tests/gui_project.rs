use eostudio_core::project::{Fs, MemoryFs, Project};

const CUSTOM_SCREEN: &str = r##"
key = "custom"
name = "Custom"
kind = "popup"
rect = [10, 20, 100, 80]
layer = 400

[[element]]
id = "box"
name = "Box"
kind = "fill"
rect = [0, 0, 100, 80]
color = "#112233"
"##;

#[test]
fn project_gui_overlay_loads_saves_reloads_and_resets() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Gui").expect("preset");
    project.save(&fs, "proj").expect("initial save");
    assert!(
        !fs.snapshot().contains_key("proj/gui/theme.toml"),
        "projects without GUI changes keep the built-in files"
    );

    project
        .set_gui_file("screens/custom.toml", CUSTOM_SCREEN)
        .expect("custom screen parses");
    let generation = project.gui_generation();
    project.save(&fs, "proj").expect("save custom screen");
    assert!(project.gui_generation() >= generation || generation == 0);
    let saved = fs.read("proj/gui/screens/custom.toml").expect("written");
    assert!(
        String::from_utf8(saved)
            .unwrap()
            .contains("key = \"custom\"")
    );

    let mut loaded = Project::load(&fs, "proj").expect("reload project");
    let data = loaded.gui_data();
    assert!(data.screens.contains_key("custom"));
    assert!(data.screens.contains_key("main-menu"));

    // A present theme file replaces the built-in theme.
    let custom_theme = r##"
[colors]
dialog = "#010203"

[styles.dialog]
face = "MS Sans Serif"
size = 8
color = "dialog"
"##;
    loaded
        .set_gui_file("theme.toml", custom_theme)
        .expect("theme parses");
    loaded.save(&fs, "proj").expect("save theme");
    let loaded = Project::load(&fs, "proj").expect("reload with theme");
    assert_eq!(
        loaded
            .gui_data()
            .theme
            .colors
            .get("dialog")
            .map(String::as_str),
        Some("#010203")
    );

    // Reload after an outside edit.
    let mut loaded = loaded;
    let edited = CUSTOM_SCREEN.replace("#112233", "#445566");
    fs.write("proj/gui/screens/custom.toml", edited.as_bytes())
        .unwrap();
    let before = loaded.gui_generation();
    let report = loaded.reload_changed(&fs, "proj", &["gui/screens/custom.toml".to_owned()]);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.changes.len(), 1);
    assert!(loaded.gui_generation() > before);
    let color = loaded.gui_data().screens["custom"].elements[0]
        .color
        .clone();
    assert_eq!(color.as_deref(), Some("#445566"));

    // Reload after external deletion falls back to the built-in (custom disappears).
    fs.remove_file("proj/gui/screens/custom.toml").unwrap();
    let report = loaded.reload_changed(&fs, "proj", &["gui/screens/custom.toml".to_owned()]);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert!(!loaded.gui_data().screens.contains_key("custom"));

    // Reset (remove) the theme file and save deletes it from disk.
    assert!(loaded.remove_gui_file("theme.toml"));
    loaded.save(&fs, "proj").expect("save removal");
    assert!(!fs.snapshot().contains_key("proj/gui/theme.toml"));
    let loaded = Project::load(&fs, "proj").expect("reload after removal");
    assert_ne!(
        loaded
            .gui_data()
            .theme
            .colors
            .get("dialog")
            .map(String::as_str),
        Some("#010203")
    );
}

#[test]
fn broken_gui_overlay_is_listed_and_uses_builtin() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Gui").expect("preset");
    project.save(&fs, "proj").unwrap();
    let bad = "key = \"bad\"\nname = \"Bad\"\nkind = \"screen\"\nrect = [0, 0, 10, 10]\nlayer = 100\n\n[[element]]\nid = \"x\"\nname = \"X\"\nkind = \"label\"\nrect = [0, 0, 5, 5]\ntext = \"hi\"\ntypo = true\n";
    fs.create_dir_all("proj/gui/screens").unwrap();
    fs.write("proj/gui/screens/bad.toml", bad.as_bytes())
        .unwrap();
    let loaded = Project::load(&fs, "proj").expect("broken gui does not block open");
    assert!(loaded.broken_files.contains_key("gui/screens/bad.toml"));
    assert!(
        loaded.broken_files["gui/screens/bad.toml"]
            .message
            .contains("typo")
    );
    assert!(!loaded.gui_data().screens.contains_key("bad"));
    assert!(loaded.gui_data().screens.contains_key("main-menu"));
}
