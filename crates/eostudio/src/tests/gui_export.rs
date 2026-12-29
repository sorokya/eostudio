//! Export Interface dialog regression tests.

use std::collections::{BTreeMap, BTreeSet};

use eostudio_core::project::Project;
use eostudio_core::record::Value;
use eostudio_core::schema::Role;

use super::harness::*;
use crate::msg::{GuiExportMsg, MenuMsg, Msg};
use crate::settings::Settings;

/// Expected record picture file names, built independently from the project
/// records: unique graphic numbers per library, expanded through the theme's
/// picture-kind rules (a graphic number used by two records appears once).
fn expected_record_picture_files(project: &Project) -> BTreeSet<String> {
    let mut numbers: BTreeMap<u32, BTreeSet<i64>> = BTreeMap::new();
    for (table, records) in &project.tables {
        let Some(schema) = project.schema(table) else {
            continue;
        };
        for record in records.values() {
            for field in &schema.fields {
                let Some(Value::Int(value)) = record.get(&field.name) else {
                    continue;
                };
                if *value <= 0 {
                    continue;
                }
                for role in field.roles_for(record) {
                    let Role::Graphic(Some(file)) = role else {
                        continue;
                    };
                    if !matches!(file.as_str(), "gfx021" | "gfx023" | "gfx025") {
                        continue;
                    }
                    let Some(library) = file
                        .strip_prefix("gfx")
                        .and_then(|rest| rest.parse::<u32>().ok())
                    else {
                        continue;
                    };
                    numbers.entry(library).or_default().insert(*value);
                }
            }
        }
    }
    assert_eq!(numbers.get(&23).map(BTreeSet::len), Some(453));
    assert_eq!(numbers.get(&21).map(BTreeSet::len), Some(171));
    assert_eq!(numbers.get(&25).map(BTreeSet::len), Some(14));
    let data = project.gui_data();
    let mut files = BTreeSet::new();
    for (library, values) in &numbers {
        for (kind, rule) in &data.theme.picture_kinds {
            if rule.graphic == 0 || rule.graphic != *library {
                continue;
            }
            for number in values {
                files.insert(format!("{kind}-{number}.png"));
            }
        }
    }
    files
}

#[test]
fn gui_export_dialog_writes_json_xml_and_remembers_choices() {
    let Some((mut h, temp, _hooks, project)) =
        open_review_project("r11-gui-export-dialog", 1024, 768)
    else {
        eprintln!("skipping gui_export_dialog: test data is missing");
        return;
    };
    let output_dir = temp.path.join("interface-out");
    let output_text = output_dir.to_string_lossy().into_owned();
    let xml_dir = temp.path.join("interface-xml");
    let xml_text = xml_dir.to_string_lossy().into_owned();

    h.send(Msg::Menu(MenuMsg::ExportGui));
    let _ = h.render();
    let _ = h.render();
    assert!(h.app().gui_export_dialog.is_some());
    let (
        dialog_form,
        export_button,
        format_combo,
        pictures_combo,
        example_check,
        previews_check,
        include_pictures_check,
        output_edit,
        status_label,
    ) = {
        let dialog = h.app().gui_export_dialog.as_ref().expect("dialog");
        (
            dialog.form,
            dialog.export_button,
            dialog.format_combo,
            dialog.pictures_combo,
            dialog.example_check,
            dialog.previews_check,
            dialog.include_pictures_check,
            dialog.output_edit,
            dialog.status_label,
        )
    };
    let output_end = h.ui()[output_edit].text().chars().count();
    assert_eq!(
        h.ui()[output_edit].selection(),
        (output_end, output_end),
        "the folder box scrolls to show the last folder without a selection"
    );
    assert_eq!(h.ui()[output_edit].caret(), output_end);
    assert!(h.ui()[output_edit].selected_text().is_empty());
    assert!(!h.ui()[status_label].caption().contains("sprites"));
    let form_rect = h.form_rect(dialog_form).expect("dialog form rect");
    assert!(
        form_rect.width <= 1024 && form_rect.height <= 768,
        "dialog fits 1024x768: {form_rect:?}"
    );
    assert_eq!(h.ui()[format_combo].selection(), Some(0));
    assert_eq!(h.ui()[pictures_combo].selection(), Some(0));
    assert!(h.ui()[example_check].is_checked());
    assert!(!h.ui()[previews_check].is_checked());
    assert!(!h.ui()[include_pictures_check].is_checked());
    let expected_pictures = expected_record_picture_files(&project);
    assert_eq!(
        expected_pictures.len(),
        1715,
        "all item, spell and NPC picture files for the real records"
    );
    let picture_caption = h.ui()[include_pictures_check].caption().to_owned();
    assert!(
        picture_caption.contains("Include item, spell and NPC pictures")
            && picture_caption.contains(&format!("({} files,", expected_pictures.len())),
        "picture option shows all {} record picture files: {picture_caption}",
        expected_pictures.len()
    );
    assert!(h.ui()[export_button].is_enabled());
    save_app_screenshot(&mut h, "r11-gui-export-dialog-1024.png");

    h.send(Msg::GuiExport(GuiExportMsg::Output(output_text.clone())));
    h.send(Msg::GuiExport(GuiExportMsg::Pictures(1)));
    h.send(Msg::GuiExport(GuiExportMsg::Previews(true)));
    h.send(Msg::GuiExport(GuiExportMsg::IncludePictures(true)));
    let _ = h.render();
    assert_eq!(h.ui()[pictures_combo].selection(), Some(1));
    assert!(h.ui()[previews_check].is_checked());
    assert!(h.ui()[include_pictures_check].is_checked());
    let button = h
        .app()
        .gui_export_dialog
        .as_ref()
        .expect("dialog")
        .export_button;
    h.click_widget(button);
    let _ = h.render();
    let error = h
        .app()
        .gui_export_dialog
        .as_ref()
        .map(|dialog| dialog.last_error.clone());
    assert!(
        h.app().gui_export_dialog.is_none(),
        "dialog stayed open: {error:?}"
    );
    for name in [
        "gui.json",
        "gui.schema.json",
        "gui.xsd",
        "GUIDE.md",
        "example/index.html",
        "example/viewer.js",
        "example/gui.js",
    ] {
        assert!(output_dir.join(name).is_file(), "missing {name}");
    }
    let json = fs::read_to_string(output_dir.join("gui.json")).expect("read gui.json");
    assert!(json.contains("\"previews\""));
    let exported_pictures: BTreeSet<String> = fs::read_dir(output_dir.join("pictures"))
        .expect("pictures folder")
        .map(|entry| {
            entry
                .expect("picture entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let missing: Vec<&String> = expected_pictures
        .iter()
        .filter(|name| !exported_pictures.contains(*name))
        .collect();
    assert!(
        missing.is_empty(),
        "the real-record export is missing {} of {} picture files: {:?}",
        missing.len(),
        expected_pictures.len(),
        &missing[..missing.len().min(10)]
    );
    let output_handle = h.app().output;
    let output_log = h.ui()[output_handle].text().to_owned();
    assert!(
        output_log.contains("Exported Interface to")
            && output_log.contains("screens")
            && output_log.contains("pictures"),
        "output log: {output_log}"
    );
    let project_key = Settings::project_key(&h.app().open.as_ref().expect("open project").path);
    let saved = h.app().settings.gui_export_for(&project_key);
    assert_eq!(saved.format, 0);
    assert_eq!(saved.pictures, 1);
    assert!(saved.include_example);
    assert!(saved.include_previews);
    assert!(saved.include_pictures);
    assert_eq!(saved.output, output_text);

    // Reopen: choices remembered; export XML with the example page left out.
    h.send(Msg::Menu(MenuMsg::ExportGui));
    let _ = h.render();
    let (
        format_combo,
        pictures_combo,
        example_check,
        previews_check,
        include_pictures_check,
        output_edit,
    ) = {
        let dialog = h.app().gui_export_dialog.as_ref().expect("dialog");
        (
            dialog.format_combo,
            dialog.pictures_combo,
            dialog.example_check,
            dialog.previews_check,
            dialog.include_pictures_check,
            dialog.output_edit,
        )
    };
    assert_eq!(h.ui()[format_combo].selection(), Some(0));
    assert_eq!(h.ui()[pictures_combo].selection(), Some(1));
    assert!(h.ui()[example_check].is_checked());
    assert!(h.ui()[previews_check].is_checked());
    assert!(h.ui()[include_pictures_check].is_checked());
    assert_eq!(h.ui()[output_edit].text(), output_text);
    h.send(Msg::GuiExport(GuiExportMsg::Format(1)));
    h.send(Msg::GuiExport(GuiExportMsg::Example(false)));
    h.send(Msg::GuiExport(GuiExportMsg::Output(xml_text.clone())));
    let _ = h.render();
    let button = h
        .app()
        .gui_export_dialog
        .as_ref()
        .expect("dialog")
        .export_button;
    h.click_widget(button);
    let _ = h.render();
    assert!(xml_dir.join("gui/shared.xml").is_file());
    assert!(xml_dir.join("gui/shop.xml").is_file());
    assert!(!xml_dir.join("gui.json").exists());
    assert!(!xml_dir.join("GUIDE.md").exists());
    assert!(!xml_dir.join("example/index.html").exists());
    let saved = h.app().settings.gui_export_for(&project_key);
    assert_eq!(saved.format, 1);
    assert!(!saved.include_example);
    assert_eq!(saved.output, xml_text);
}

#[test]
fn gui_export_dialog_fits_a_large_window() {
    let Some((mut h, _temp, _hooks, _project)) =
        open_review_project("r11-gui-export-dialog-large", 1920, 1080)
    else {
        eprintln!("skipping gui_export_dialog large: test data is missing");
        return;
    };
    h.send(Msg::Menu(MenuMsg::ExportGui));
    let _ = h.render();
    let _ = h.render();
    let form = h
        .app()
        .gui_export_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("dialog");
    let rect = h.form_rect(form).expect("dialog rect");
    assert!(rect.width <= 1920 && rect.height <= 1080);
    save_app_screenshot(&mut h, "r11-gui-export-dialog-1920.png");
}

#[test]
#[ignore = "Export Interface review screenshots (run with --ignored)"]
fn gui_export_dialog_theme_review_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping gui_export_dialog review screenshots: server test data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping gui_export_dialog review screenshots: client test data missing");
        return;
    };
    for (label, theme_name, scheme_name) in [
        ("classic", "Classic", "Windows Standard"),
        ("lunadark", "XP", "Luna Dark"),
    ] {
        for (width, height) in [(1024i32, 768i32), (1280, 800), (1920, 1080)] {
            let temp = TempDir::new(&format!("r11-export-dialog-{label}-{width}"));
            let config = temp.path.join("config");
            let project_dir = temp.path.join("project");
            fs::create_dir_all(&config).expect("config dir");
            import_test_project_with_client(&server, &client_dir, &project_dir);
            let hooks = TestHooks::set(Some(config), Some(project_dir));
            Settings {
                theme: theme_name.to_owned(),
                color_scheme: scheme_name.to_owned(),
                reopen_last_project: true,
                ..Settings::default()
            }
            .save()
            .expect("seed review settings");
            let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
            let deadline = Instant::now() + Duration::from_secs(60);
            while h.app().open.is_none() {
                assert!(Instant::now() < deadline, "project load timed out");
                let _ = h.wait_for_message(Duration::from_millis(100));
            }
            maximize_main_form(&mut h);
            let _ = h.render();
            let _ = h.render();
            h.send(Msg::Menu(MenuMsg::ExportGui));
            let _ = h.render();
            let _ = h.render();
            let output_edit = h
                .app()
                .gui_export_dialog
                .as_ref()
                .expect("dialog")
                .output_edit;
            h.ui()[output_edit].set_text(r"C:\Exports\Interface");
            let _ = h.render();
            save_app_screenshot(
                &mut h,
                &format!("r11-export-dialog-{label}-{width}x{height}.png"),
            );
            drop(hooks);
        }
    }
}
