//! Native system file and folder pickers (r12-dialogs), driven by the fake picker so tests
//! never open a real system window.

use super::harness::*;

use std::time::Duration;

use crate::dialogs::messages::{FolderTarget, WorkMsg};
use crate::msg::{DocumentMsg, GfxMsg, GfxResourceAction, MenuMsg, Msg, ProjectMsg};
use bevel::{Button, FormId, ModalResult, PickerOutcome, PickerRequest};

fn settle(h: &mut Harness<App>) {
    h.paint();
    h.paint();
}

fn button_in(h: &mut Harness<App>, form: FormId, caption: &str) -> Option<Handle<Button<Msg>>> {
    h.widgets::<Button<Msg>>().into_iter().find(|button| {
        h.ui().form_of(*button) == Some(form)
            && h.widget_rect(*button).is_some()
            && h.ui()[*button].caption().replace('&', "") == caption
    })
}

fn find_button(h: &mut Harness<App>, caption: &str) -> Handle<Button<Msg>> {
    h.widgets::<Button<Msg>>()
        .into_iter()
        .find(|button| {
            h.widget_rect(*button).is_some()
                && h.ui()[*button].caption().replace('&', "") == caption
        })
        .unwrap_or_else(|| panic!("visible button {caption:?}"))
}

fn click_in(h: &mut Harness<App>, form: FormId, caption: &str) {
    let button = button_in(h, form, caption)
        .unwrap_or_else(|| panic!("button {caption:?} in form {form:?}"));
    h.click_widget(button);
}

fn answer(h: &mut Harness<App>, fake: &bevel::testing::FakePicker, outcome: PickerOutcome) {
    assert!(fake.answer(outcome), "a picker request is pending");
    assert!(
        h.wait_for_message(Duration::from_secs(5)),
        "the picker answer reached the app"
    );
    h.paint();
}

fn last_request(fake: &bevel::testing::FakePicker) -> PickerRequest {
    fake.requests()
        .pop()
        .expect("a picker request was recorded")
}

fn stop_waiting_button(h: &mut Harness<App>) -> Option<Handle<Button<Msg>>> {
    h.widgets::<Button<Msg>>().into_iter().find(|button| {
        h.widget_rect(*button).is_some()
            && h.ui()[*button].caption().replace('&', "") == "Stop Waiting"
    })
}

fn advance(h: &mut Harness<App>, millis: u64) {
    h.set_elapsed(Duration::from_millis(millis));
    h.run_due_timers();
    h.paint();
}

fn wait_for_import_scan(h: &mut Harness<App>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        h.paint();
        let scanning = h
            .app()
            .import_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.scanning());
        if !scanning {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "import scan timed out"
        );
        let _ = h.wait_for_message(Duration::from_millis(20));
    }
    h.paint();
}

fn late_cancel(h: &mut Harness<App>, fake: &bevel::testing::FakePicker, clock: &mut Duration) {
    *clock += Duration::from_secs(1);
    h.set_elapsed(*clock);
    answer(h, fake, PickerOutcome::Cancelled);
}

fn start_app(label: &str) -> (Harness<App>, TempDir, TestHooks) {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1280, 900).expect("a GPU adapter");
    settle(&mut h);
    (h, temp, hooks)
}

fn open_project_dialog(h: &mut Harness<App>) -> FormId {
    h.send(Msg::Menu(MenuMsg::OpenProject));
    h.app()
        .open_dialog_form
        .expect("Open Project dialog is open")
}

fn open_gfx_entry(h: &mut Harness<App>, file: &str, entry_id: u32) -> DocKey {
    let doc = DocKey::Gfx(file.to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(h);
    let row = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gfx.as_ref())
        .and_then(|gfx| gfx.entries.iter().position(|entry| entry.id == entry_id))
        .expect("graphics entry row");
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: doc.clone(),
        row,
    }));
    settle(h);
    doc
}

#[test]
fn system_picker_carries_options_for_every_place() {
    let Some((mut h, temp, _hooks, project)) = open_review_project("r12-native-options", 1280, 900)
    else {
        eprintln!("skipping system_picker_carries_options_for_every_place: test data missing");
        return;
    };
    h.use_virtual_clock();
    let mut clock = Duration::ZERO;
    let fake = install_fake_picker(&mut h);

    // 1. Open Project -> Browse (Open).
    let form = open_project_dialog(&mut h);
    click_in(&mut h, form, "Browse\u{2026}");
    match last_request(&fake) {
        PickerRequest::Open(options) => {
            assert_eq!(options.caption, "Open Project");
            assert_eq!(options.filters.len(), 2);
            assert_eq!(
                options.filters[0].label,
                "EO Studio project (eostudio.toml)"
            );
            assert_eq!(options.filters[0].patterns, vec!["*.toml".to_owned()]);
            assert_eq!(options.filters[1].patterns, vec!["*.*".to_owned()]);
            assert!(
                options
                    .initial_dir
                    .as_deref()
                    .is_some_and(|dir| !dir.is_empty()),
                "start folder carried over"
            );
        }
        other => panic!("Open Project requested {other:?}"),
    }
    late_cancel(&mut h, &fake, &mut clock);
    assert!(
        h.app().open_dialog,
        "canceling Browse keeps Open Project open"
    );
    assert!(h.app().open_file_dialog.is_none());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);

    // 2. Folder field (Settings Projects).
    h.send(Msg::Menu(MenuMsg::Options));
    assert!(h.app().settings_dialog.is_some(), "Options dialog");
    h.send(Msg::Work(WorkMsg::BrowseFolder(
        FolderTarget::SettingsProjects,
    )));
    match last_request(&fake) {
        PickerRequest::Folder(options) => {
            assert_eq!(options.caption, "Choose Folder");
            assert_eq!(options.view, bevel::FileView::List);
        }
        other => panic!("Settings folder requested {other:?}"),
    }
    late_cancel(&mut h, &fake, &mut clock);
    assert!(h.app().folder_pick.is_none());
    h.send(Msg::Work(WorkMsg::SettingsResult(ModalResult::Cancel)));
    settle(&mut h);

    // 3. Import -> Add Files (Open).
    h.send(Msg::Menu(MenuMsg::ImportProject));
    settle(&mut h);
    h.send(Msg::Work(WorkMsg::ImportAddFiles));
    match last_request(&fake) {
        PickerRequest::Open(options) => {
            assert_eq!(options.caption, "Add Files");
            assert_eq!(options.filters.len(), 1);
            assert_eq!(options.filters[0].label, "All files (*.*)");
            assert_eq!(options.filters[0].patterns, vec!["*.*".to_owned()]);
        }
        other => panic!("Import Add Files requested {other:?}"),
    }
    late_cancel(&mut h, &fake, &mut clock);
    assert!(h.app().import_file_dialog.is_none());
    h.send(Msg::Work(WorkMsg::ImportResult(ModalResult::Cancel)));
    settle(&mut h);

    // 4. Loss report -> Save JSON (Save).
    h.send(Msg::Work(WorkMsg::TestOpenLossReport));
    settle(&mut h);
    h.send(Msg::Work(WorkMsg::LossExportJson));
    match last_request(&fake) {
        PickerRequest::Save(options) => {
            assert_eq!(options.caption, "Save Report");
            assert_eq!(options.initial_name, "loss-report.json");
            assert_eq!(options.filters[0].label, "JSON report (*.json)");
            assert_eq!(options.filters[0].patterns, vec!["*.json".to_owned()]);
            assert_eq!(options.filters[1].patterns, vec!["*.*".to_owned()]);
        }
        other => panic!("Loss report save requested {other:?}"),
    }
    late_cancel(&mut h, &fake, &mut clock);
    assert!(h.app().loss_file_dialog.is_none());

    // 5. Graphics -> Replace image (Open).
    let gfx2 = project.gfx_ids("gfx021");
    let entry = gfx2[0];
    let display = project.gfx_display_name("gfx021").to_owned();
    let doc = open_gfx_entry(&mut h, "gfx021", entry);
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Replace,
    }));
    settle(&mut h);
    match last_request(&fake) {
        PickerRequest::Open(options) => {
            assert_eq!(options.caption, format!("Replace {display} #{entry}"));
            let labels: Vec<&str> = options.filters.iter().map(|f| f.label.as_str()).collect();
            assert_eq!(
                labels,
                vec![
                    "PNG or BMP images (*.png, *.bmp)",
                    "PNG images (*.png)",
                    "BMP images (*.bmp)",
                    "All files (*.*)",
                ]
            );
            assert_eq!(
                options.filters[0].patterns,
                vec!["*.png".to_owned(), "*.bmp".to_owned()]
            );
            assert!(
                options
                    .initial_dir
                    .as_deref()
                    .is_some_and(|dir| !dir.is_empty()),
                "the project folder carries over as the start folder"
            );
        }
        other => panic!("Graphics Replace requested {other:?}"),
    }
    late_cancel(&mut h, &fake, &mut clock);
    assert!(h.app().gfx_file_dialog.is_none());

    // 6. Graphics -> Export one bitmap (Save).
    let gfx25 = project.gfx_ids("gfx025");
    let grouped = gfx_lib::group_entries("gfx025", &gfx25);
    let export_entry = grouped
        .into_iter()
        .find(|entry| entry.resources.len() == 1)
        .expect("a single-resource entry in gfx025");
    let resource = export_entry.resources[0];
    let export_display = project.gfx_display_name("gfx025").to_owned();
    let doc = open_gfx_entry(&mut h, "gfx025", export_entry.id);
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Export,
    }));
    settle(&mut h);
    match last_request(&fake) {
        PickerRequest::Save(options) => {
            assert_eq!(
                options.caption,
                format!("Export {export_display} #{}", export_entry.id)
            );
            assert_eq!(options.initial_name, format!("gfx025-{resource}.png"));
            assert_eq!(options.filters[0].label, "PNG image (*.png)");
            assert_eq!(options.filters[1].label, "BMP image (*.bmp)");
            assert_eq!(options.filters[0].patterns, vec!["*.png".to_owned()]);
        }
        other => panic!("Graphics Export requested {other:?}"),
    }
    late_cancel(&mut h, &fake, &mut clock);
    assert!(h.app().gfx_file_dialog.is_none());

    // 7. Graphics -> Export a folder (Folder).
    let gfx24 = project.gfx_ids("gfx024");
    let folder_entry = gfx_lib::group_entries("gfx024", &gfx24)
        .into_iter()
        .find(|entry| entry.resources.len() > 1)
        .expect("a multi-resource entry in gfx024");
    let folder_display = project.gfx_display_name("gfx024").to_owned();
    let doc = open_gfx_entry(&mut h, "gfx024", folder_entry.id);
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Export,
    }));
    settle(&mut h);
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    settle(&mut h);
    match last_request(&fake) {
        PickerRequest::Folder(options) => {
            assert_eq!(
                options.caption,
                format!("Export {folder_display} #{} to Folder", folder_entry.id)
            );
            assert_eq!(options.view, bevel::FileView::List);
        }
        other => panic!("Graphics Export Folder requested {other:?}"),
    }
    late_cancel(&mut h, &fake, &mut clock);
    assert!(h.app().gfx_folder_dialog.is_none());
    drop(h);
    drop(_hooks);
    drop(temp);
}

#[test]
fn cancel_changes_nothing_and_double_click_browse_opens_only_one_picker() {
    let (mut h, _temp, _hooks) = start_app("r12-native-double");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    let form = open_project_dialog(&mut h);
    h.send(Msg::Project(ProjectMsg::OpenDialogPath(
        "before-cancel".to_owned(),
    )));
    let browse = button_in(&mut h, form, "Browse\u{2026}").expect("Browse button");
    h.click_widget(browse);
    assert_eq!(fake.requests().len(), 1);
    assert_eq!(fake.pending(), 1);
    // A second click and Escape must not start another picker or close the waiting dialog.
    let browse = button_in(&mut h, form, "Browse\u{2026}").expect("Browse button");
    h.click_widget(browse);
    assert_eq!(fake.requests().len(), 1, "double click opens one picker");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(
        h.app().open_dialog,
        "Escape does not close the waiting dialog"
    );
    assert_eq!(fake.pending(), 1);
    assert_eq!(h.app().open_dialog_path, "before-cancel");

    h.set_elapsed(Duration::from_millis(301));
    answer(&mut h, &fake, PickerOutcome::Cancelled);
    assert!(h.app().open_file_dialog.is_none());
    assert!(h.app().open_dialog, "cancel keeps Open Project open");
    assert_eq!(h.app().open_dialog_path, "before-cancel");
    assert!(h.app().open.is_none());
}

#[test]
fn answer_after_the_waiting_form_is_gone_is_ignored() {
    let (mut h, _temp, _hooks) = start_app("r12-native-gone");
    let fake = install_fake_picker(&mut h);
    let form = open_project_dialog(&mut h);
    h.send(Msg::Project(ProjectMsg::OpenDialogPath(
        "unchanged".to_owned(),
    )));
    click_in(&mut h, form, "Browse\u{2026}");
    assert_eq!(fake.pending(), 1);
    h.ui().close(form);
    settle(&mut h);
    answer(
        &mut h,
        &fake,
        PickerOutcome::Picked(PathBuf::from("changed").join("eostudio.toml")),
    );
    assert_eq!(
        h.app().open_dialog_path,
        "unchanged",
        "an answer for a closed form changes nothing"
    );
    assert!(h.app().open.is_none());
}

#[test]
fn unavailable_system_picker_falls_back_to_bevel_dialog() {
    let (mut h, _temp, _hooks) = start_app("r12-native-fallback");
    let fake = install_fake_picker(&mut h);
    fake.set_available(false);
    let form = open_project_dialog(&mut h);
    click_in(&mut h, form, "Browse\u{2026}");
    let dialog = h
        .app()
        .open_file_dialog
        .as_ref()
        .expect("bevel fallback dialog");
    assert!(!dialog.is_native());
    assert!(dialog.form().is_some(), "bevel dialog owns a form");
    assert!(
        fake.requests().is_empty(),
        "the unavailable picker was not called"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().open_file_dialog.is_none());
    assert!(
        h.app().open_dialog,
        "canceling Browse keeps Open Project open"
    );
}

#[test]
fn save_adds_a_missing_extension_and_asks_only_for_that_name() {
    let (mut h, temp, _hooks) = start_app("r12-native-save");
    let fake = install_fake_picker(&mut h);
    h.send(Msg::Work(WorkMsg::TestOpenLossReport));
    settle(&mut h);

    let existing = temp.path.join("report.json");
    fs::write(&existing, "keep").expect("seed existing json");
    h.send(Msg::Work(WorkMsg::LossExportJson));
    assert_eq!(fake.pending(), 1);
    // The platform did not add the filter's extension: bevel adds .json, finds the existing
    // file and asks once before overwriting it.
    let typed = temp.path.join("report");
    answer(&mut h, &fake, PickerOutcome::Picked(typed));
    assert!(
        h.app().loss_file_dialog.is_some(),
        "the overwrite question waits for an answer"
    );
    let no = find_button(&mut h, "No");
    h.click_widget(no);
    settle(&mut h);
    assert!(h.app().loss_file_dialog.is_none());
    assert_eq!(
        fs::read_to_string(&existing).expect("existing json"),
        "keep"
    );

    // Yes overwrites report.json.
    let fake = install_fake_picker(&mut h);
    h.send(Msg::Work(WorkMsg::LossExportJson));
    assert_eq!(fake.pending(), 1);
    answer(
        &mut h,
        &fake,
        PickerOutcome::Picked(temp.path.join("report")),
    );
    let yes = find_button(&mut h, "Yes");
    h.click_widget(yes);
    settle(&mut h);
    assert!(h.app().loss_file_dialog.is_none());
    let written = fs::read_to_string(&existing).expect("overwritten json");
    assert!(
        written.contains("\"issues\""),
        "the loss report was written"
    );

    // A name that already has the extension is not asked about again: the system already
    // asked when it saw the existing file.
    let direct = temp.path.join("direct.json");
    fs::write(&direct, "old").expect("seed direct json");
    let fake = install_fake_picker(&mut h);
    h.send(Msg::Work(WorkMsg::LossExportJson));
    assert_eq!(fake.pending(), 1);
    answer(&mut h, &fake, PickerOutcome::Picked(direct.clone()));
    assert!(h.app().loss_file_dialog.is_none());
    let main = h.app().form;
    assert!(button_in(&mut h, main, "Yes").is_none());
    let content = fs::read_to_string(&direct).expect("direct json");
    assert!(content.contains("\"issues\""));
}

#[cfg(unix)]
#[test]
fn non_utf8_path_shows_a_clear_message_and_changes_nothing() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let (mut h, temp, _hooks) = start_app("r12-native-utf8");
    let fake = install_fake_picker(&mut h);
    h.send(Msg::Work(WorkMsg::TestOpenLossReport));
    settle(&mut h);
    h.send(Msg::Work(WorkMsg::LossExportJson));
    assert_eq!(fake.pending(), 1);
    let mut bytes = temp.path.join("bad").into_os_string().into_vec();
    bytes.push(0xff);
    let bad = PathBuf::from(OsString::from_vec(bytes));
    answer(&mut h, &fake, PickerOutcome::Picked(bad));
    assert!(h.app().loss_file_dialog.is_none());
    let labels = h.widgets::<Label>();
    let mut captions = Vec::new();
    for label in labels {
        if h.widget_rect(label).is_some() {
            captions.push(h.ui()[label].caption().to_owned());
        }
    }
    assert!(
        captions
            .iter()
            .any(|text| text.contains("contains characters that cannot be used")),
        "a clear message is shown: {captions:?}"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .find(|doc| doc.key == DocKey::LossReport)
            .and_then(|doc| doc.loss.as_ref())
            .and_then(|loss| loss.exported_json.as_ref())
            .is_none(),
        "no changed path was recorded"
    );
}

#[test]
fn answer_after_the_asking_document_is_gone_is_ignored() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r12-native-doc-gone", 1280, 900)
    else {
        eprintln!(
            "skipping answer_after_the_asking_document_is_gone_is_ignored: test data missing"
        );
        return;
    };
    let fake = install_fake_picker(&mut h);
    let entry = project.gfx_ids("gfx021")[0];
    let doc = open_gfx_entry(&mut h, "gfx021", entry);
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc.clone(),
        action: GfxResourceAction::Replace,
    }));
    assert_eq!(fake.pending(), 1);
    h.send(Msg::Menu(MenuMsg::CloseDocument));
    settle(&mut h);
    assert!(
        !h.app().documents.iter().any(|document| document.key == doc),
        "the graphics document closed while the picker was open"
    );
    answer(
        &mut h,
        &fake,
        PickerOutcome::Picked(PathBuf::from("ignored.png")),
    );
    assert!(
        h.app().gfx_dialog.is_none(),
        "an answer for a closed document opens nothing"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn linux_quick_cancel_opens_bevel_dialog_and_remembers_broken_picker() {
    let (mut h, temp, _hooks) = start_app("r12-native-quick");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    let form = open_project_dialog(&mut h);
    let picked = temp.path.join("picked");
    fs::create_dir_all(&picked).expect("picked folder");
    let manifest = picked.join("eostudio.toml");
    fs::write(&manifest, "").expect("manifest file");
    h.send(Msg::Project(ProjectMsg::OpenDialogPath(
        manifest.to_string_lossy().into_owned(),
    )));
    click_in(&mut h, form, "Browse\u{2026}");
    assert_eq!(fake.pending(), 1);
    h.set_elapsed(Duration::from_millis(100));
    answer(&mut h, &fake, PickerOutcome::Cancelled);
    let dialog = h
        .app()
        .open_file_dialog
        .as_ref()
        .expect("fallback bevel dialog");
    assert!(
        !dialog.is_native(),
        "quick cancel fell back to bevel's dialog"
    );
    let fallback_form = dialog.form().expect("fallback bevel dialog form");
    assert_ne!(fallback_form, form);
    assert_eq!(fake.requests().len(), 1);
    assert_eq!(fake.pending(), 0);

    // The fallback dialog's answer arrives through the same app result message.
    h.send(Msg::Project(ProjectMsg::OpenFileDialogAction(
        bevel::FileDialogAction::Accept,
    )));
    settle(&mut h);
    assert!(h.app().open_file_dialog.is_none());
    assert_eq!(
        h.app().open_dialog_path,
        picked.to_string_lossy(),
        "the fallback dialog returned the chosen project folder"
    );

    // The next request goes straight to bevel's dialog, without asking the fake again.
    click_in(&mut h, form, "Browse\u{2026}");
    let dialog = h
        .app()
        .open_file_dialog
        .as_ref()
        .expect("second bevel dialog");
    assert!(!dialog.is_native());
    assert!(dialog.form().is_some());
    assert_eq!(fake.requests().len(), 1, "no second system picker call");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().open_file_dialog.is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_late_cancel_stays_cancel_and_does_not_remember() {
    let (mut h, _temp, _hooks) = start_app("r12-native-late");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    let form = open_project_dialog(&mut h);
    click_in(&mut h, form, "Browse\u{2026}");
    assert_eq!(fake.pending(), 1);
    h.set_elapsed(Duration::from_millis(301));
    answer(&mut h, &fake, PickerOutcome::Cancelled);
    assert!(h.app().open_file_dialog.is_none());
    assert!(h.app().open_dialog);

    click_in(&mut h, form, "Browse\u{2026}");
    assert_eq!(fake.requests().len(), 2, "the fake is still used");
    assert_eq!(fake.pending(), 1);
    h.set_elapsed(Duration::from_millis(700));
    answer(&mut h, &fake, PickerOutcome::Cancelled);
    assert!(h.app().open_file_dialog.is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_quick_cancel_applies_to_saving_and_folders() {
    let (mut h, _temp, _hooks) = start_app("r12-native-quick-save");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    h.send(Msg::Work(WorkMsg::TestOpenLossReport));
    settle(&mut h);
    h.send(Msg::Work(WorkMsg::LossExportJson));
    assert_eq!(fake.pending(), 1);
    h.set_elapsed(Duration::from_millis(50));
    answer(&mut h, &fake, PickerOutcome::Cancelled);
    let dialog = h
        .app()
        .loss_file_dialog
        .as_ref()
        .expect("fallback save dialog");
    assert!(!dialog.is_native());
    assert!(dialog.form().is_some());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().loss_file_dialog.is_none());
    drop(h);
    drop(_hooks);

    let (mut h, _temp2, _hooks2) = start_app("r12-native-quick-folder");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    h.send(Msg::Menu(MenuMsg::Options));
    let settings_form = h
        .app()
        .settings_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("Settings dialog");
    h.send(Msg::Work(WorkMsg::BrowseFolder(
        FolderTarget::SettingsProjects,
    )));
    assert_eq!(fake.pending(), 1);
    h.set_elapsed(Duration::from_millis(50));
    answer(&mut h, &fake, PickerOutcome::Cancelled);
    let pick = h
        .app()
        .folder_pick
        .as_ref()
        .expect("fallback folder dialog");
    assert!(!pick.dialog.is_native());
    let fallback_form = pick.dialog.form().expect("fallback folder form");
    assert_ne!(fallback_form, settings_form);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().folder_pick.is_none());
    assert_eq!(fake.requests().len(), 1);
    h.send(Msg::Work(WorkMsg::BrowseFolder(
        FolderTarget::SettingsProjects,
    )));
    let pick = h
        .app()
        .folder_pick
        .as_ref()
        .expect("direct folder fallback");
    assert!(!pick.dialog.is_native());
    assert_eq!(fake.requests().len(), 1, "remembered for folders too");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().folder_pick.is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_quick_cancel_after_owner_closed_opens_nothing() {
    let (mut h, _temp, _hooks) = start_app("r12-native-quick-gone");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    let form = open_project_dialog(&mut h);
    click_in(&mut h, form, "Browse\u{2026}");
    assert_eq!(fake.pending(), 1);
    h.ui().close(form);
    settle(&mut h);
    h.set_elapsed(Duration::from_millis(50));
    answer(&mut h, &fake, PickerOutcome::Cancelled);
    let dialog = h
        .app()
        .open_file_dialog
        .as_ref()
        .expect("native handle still recorded");
    assert!(dialog.is_native(), "no bevel fallback was opened");
    assert!(dialog.form().is_none());
    assert!(
        !h.widgets::<Button<Msg>>().into_iter().any(|button| {
            h.widget_rect(button).is_some() && h.ui()[button].caption().replace('&', "") == "Open"
        }),
        "no fallback file dialog form is visible"
    );
}

#[test]
fn choosing_a_path_focuses_the_continue_button() {
    let (mut h, temp, _hooks) = start_app("r12-native-continue");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);

    // Open Project: Browse picks a manifest, so OK takes the focus and Enter confirms.
    let form = open_project_dialog(&mut h);
    let browse = button_in(&mut h, form, "Browse\u{2026}").expect("Browse button");
    h.focus_widget(browse);
    h.click_widget(browse);
    answer(
        &mut h,
        &fake,
        PickerOutcome::Picked(temp.path.join("chosen-project/eostudio.toml")),
    );
    let ok = button_in(&mut h, form, "OK").expect("OK button");
    assert!(h.ui()[ok].is_enabled());
    assert!(
        h.has_focus(ok),
        "Open Project focuses OK after Browse chooses a file"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(!h.app().open_dialog, "Escape closes Open Project");

    // New Project: Browse picks a fresh folder, so Create takes the focus.
    h.send(Msg::Menu(MenuMsg::NewProject));
    settle(&mut h);
    let form = h
        .app()
        .new_project_dialog
        .as_ref()
        .expect("New Project dialog")
        .form;
    let browse = button_in(&mut h, form, "Browse\u{2026}").expect("Browse button");
    h.focus_widget(browse);
    h.click_widget(browse);
    let folder = temp.path.join("chosen-new-project");
    answer(&mut h, &fake, PickerOutcome::Picked(folder));
    let create = button_in(&mut h, form, "Create").expect("Create button");
    assert!(h.ui()[create].is_enabled());
    assert!(
        h.has_focus(create),
        "New Project focuses Create after Browse chooses a folder"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().new_project_dialog.is_none());
}

#[test]
fn import_browse_focuses_import_when_it_is_enabled() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping import_browse_focuses_import_when_it_is_enabled: server data missing");
        return;
    };
    let (mut h, temp, _hooks) = start_app("r12-native-import-continue");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    h.send(Msg::Menu(MenuMsg::ImportProject));
    settle(&mut h);
    let form = h.app().import_dialog.as_ref().expect("Import dialog").form;

    // Add Files chooses one recognised file. The target folder is still empty, so Import
    // stays disabled and does not take focus yet.
    let add_files = button_in(&mut h, form, "Add Files\u{2026}").expect("Add Files button");
    h.focus_widget(add_files);
    h.click_widget(add_files);
    answer(
        &mut h,
        &fake,
        PickerOutcome::Picked(server.join("pub/dat001.eif")),
    );
    wait_for_import_scan(&mut h);
    let import = button_in(&mut h, form, "Import").expect("Import button");
    assert!(!h.ui()[import].is_enabled(), "new project needs a folder");
    assert!(!h.has_focus(import), "disabled Import is not focused");

    // Browse chooses the project folder, enabling Import and moving focus to it.
    let browse = button_in(&mut h, form, "Browse\u{2026}").expect("Browse button");
    h.focus_widget(browse);
    h.click_widget(browse);
    let target = temp.path.join("chosen-import-target");
    answer(&mut h, &fake, PickerOutcome::Picked(target));
    let import = button_in(&mut h, form, "Import").expect("Import button");
    assert!(h.ui()[import].is_enabled());
    assert!(
        h.has_focus(import),
        "Import focuses Import after Browse chooses the project folder"
    );

    // Add Folder runs the background scan; Import takes the focus when the scan finishes.
    let add_folder = button_in(&mut h, form, "Add Folder\u{2026}").expect("Add Folder button");
    h.focus_widget(add_folder);
    h.click_widget(add_folder);
    answer(&mut h, &fake, PickerOutcome::Picked(server.join("pub")));
    wait_for_import_scan(&mut h);
    let import = button_in(&mut h, form, "Import").expect("Import button");
    assert!(h.ui()[import].is_enabled());
    assert!(
        h.has_focus(import),
        "Import takes the focus when the Add Folder scan finishes"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().import_dialog.is_none());
}

#[test]
fn waiting_picker_escape_click_and_second_picker_keep_the_form_usable() {
    let (mut h, temp, _hooks) = start_app("r12-native-wait-escape");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    let form = open_project_dialog(&mut h);
    h.send(Msg::Project(ProjectMsg::OpenDialogPath(
        "before-picker".to_owned(),
    )));
    click_in(&mut h, form, "Browse\u{2026}");
    assert_eq!(fake.pending(), 1);
    let status = h.app().status;
    assert_eq!(
        h.ui()[status].text(crate::shell::status::MESSAGE),
        Some(crate::dialogs::WAITING_FOR_PICKER),
        "the waiting message is shown in the status bar"
    );

    // Clicking the waiting form does nothing (OK does not close it, Browse does not open
    // a second picker).
    click_in(&mut h, form, "OK");
    assert!(h.app().open_dialog, "OK is ignored while waiting");
    click_in(&mut h, form, "Browse\u{2026}");
    assert_eq!(fake.requests().len(), 1, "no second picker while waiting");

    // Esc abandons the picker, returns the form to normal input and ignores its later answer.
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().open_dialog, "Esc cancels the picker, not the form");
    assert!(h.app().open_file_dialog.is_none());
    answer(
        &mut h,
        &fake,
        PickerOutcome::Picked(temp.path.join("late/eostudio.toml")),
    );
    assert_eq!(
        h.app().open_dialog_path,
        "before-picker",
        "the abandoned picker's late answer is ignored"
    );

    // The form works again: Browse opens a fresh picker whose answer is accepted.
    click_in(&mut h, form, "Browse\u{2026}");
    assert_eq!(fake.requests().len(), 2);
    answer(
        &mut h,
        &fake,
        PickerOutcome::Picked(temp.path.join("fresh/eostudio.toml")),
    );
    assert_eq!(
        h.app().open_dialog_path,
        temp.path.join("fresh").to_string_lossy(),
        "the new picker updates the form"
    );
}

#[test]
fn closing_a_waiting_form_abandons_the_picker_and_ignores_its_late_answer() {
    let (mut h, _temp, _hooks) = start_app("r12-native-wait-close");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    h.send(Msg::Menu(MenuMsg::NewProject));
    settle(&mut h);
    let form = h
        .app()
        .new_project_dialog
        .as_ref()
        .expect("New Project dialog")
        .form;
    click_in(&mut h, form, "Browse\u{2026}");
    assert_eq!(fake.pending(), 1);

    // Alt+F4 closes the waiting form instead of being blocked by the picker.
    h.press_key(
        InputKey::F(4),
        Modifiers {
            alt: true,
            ..Modifiers::NONE
        },
    );
    settle(&mut h);
    assert!(
        h.app().new_project_dialog.is_none(),
        "closing the waiting form works"
    );
    answer(
        &mut h,
        &fake,
        PickerOutcome::Picked(PathBuf::from("late-project")),
    );
    assert!(h.app().new_project_dialog.is_none());
    assert!(h.app().open.is_none(), "late answer creates nothing");
}

#[test]
fn picker_watchdog_shows_file_box_after_focus_and_answer_closes_it() {
    let (mut h, temp, _hooks) = start_app("r12-native-watch-file");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    let form = open_project_dialog(&mut h);
    h.send(Msg::Project(ProjectMsg::OpenDialogPath(
        "before-watch".to_owned(),
    )));
    click_in(&mut h, form, "Browse\u{2026}");
    assert_eq!(fake.pending(), 1);

    // No focus change yet: no box even after the delay.
    advance(&mut h, 1000);
    assert!(
        stop_waiting_button(&mut h).is_none(),
        "no box without focus change"
    );

    // Focus returns to the waiting form: the box appears 400 ms later, once.
    h.form_focus_returned(form);
    advance(&mut h, 1399);
    assert!(stop_waiting_button(&mut h).is_none(), "box waits 400 ms");
    advance(&mut h, 1400);
    let button = stop_waiting_button(&mut h).expect("watchdog box appears");
    let box_form = h.ui().form_of(button).expect("box form");
    assert_eq!(h.ui().form_caption(box_form), Some("Open Project"));
    assert!(
        h.widgets::<Label>().into_iter().any(|label| {
            h.widget_rect(label).is_some()
                && h.ui()[label].caption()
                    == "The file window is still open. It may be behind this window."
        }),
        "file picker wording"
    );
    h.form_focus_returned(form);
    advance(&mut h, 1000);
    assert_eq!(
        h.widgets::<Button<Msg>>()
            .into_iter()
            .filter(|button| {
                h.widget_rect(*button).is_some()
                    && h.ui()[*button].caption().replace('&', "") == "Stop Waiting"
            })
            .count(),
        1,
        "never more than one box"
    );

    // The answer closes the box and still counts.
    answer(
        &mut h,
        &fake,
        PickerOutcome::Picked(temp.path.join("answered/eostudio.toml")),
    );
    assert!(
        stop_waiting_button(&mut h).is_none(),
        "answer closes the box"
    );
    assert_eq!(
        h.app().open_dialog_path,
        temp.path.join("answered").to_string_lossy()
    );
}

#[test]
fn picker_watchdog_no_box_when_answer_arrives_at_once() {
    let (mut h, temp, _hooks) = start_app("r12-native-watch-fast");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    let form = open_project_dialog(&mut h);
    click_in(&mut h, form, "Browse\u{2026}");
    h.form_focus_returned(form);
    answer(
        &mut h,
        &fake,
        PickerOutcome::Picked(temp.path.join("instant/eostudio.toml")),
    );
    advance(&mut h, 1000);
    assert!(
        stop_waiting_button(&mut h).is_none(),
        "an answer right after focus never shows the box"
    );
    assert_eq!(
        h.app().open_dialog_path,
        temp.path.join("instant").to_string_lossy()
    );
}

#[test]
fn picker_watchdog_stop_waiting_abandons_picker_and_late_answer_is_ignored() {
    let (mut h, _temp, _hooks) = start_app("r12-native-watch-stop");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    h.send(Msg::Menu(MenuMsg::ImportProject));
    settle(&mut h);
    let (form, add_folder) = {
        let dialog = h.app().import_dialog.as_ref().expect("Import dialog");
        (dialog.form, dialog.add_folder)
    };
    let main = h.app().form;
    h.click_widget(add_folder);
    assert_eq!(fake.pending(), 1);

    // Focus returning to the blocked main window watches the Import form waiting for a
    // folder picker.
    h.form_focus_returned(main);
    advance(&mut h, 400);
    let button = stop_waiting_button(&mut h).expect("folder watchdog box");
    let box_form = h.ui().form_of(button).expect("box form");
    assert_eq!(h.ui().form_parent(box_form), Some(form));
    assert_eq!(h.ui().form_caption(box_form), Some("Choose Folder"));
    assert!(
        h.widgets::<Label>().into_iter().any(|label| {
            h.widget_rect(label).is_some()
                && h.ui()[label].caption()
                    == "The folder window is still open. It may be behind this window."
        }),
        "folder picker wording"
    );

    h.click_widget(button);
    settle(&mut h);
    assert!(stop_waiting_button(&mut h).is_none(), "box closed");
    assert!(h.app().import_dialog.is_some(), "form still open");
    let status = h.app().status;
    assert_eq!(
        h.ui()[status].text(crate::shell::status::MESSAGE),
        Some("Folder picker canceled")
    );
    answer(
        &mut h,
        &fake,
        PickerOutcome::Picked(PathBuf::from("late-folder")),
    );
    assert!(h.app().import_dialog.is_some());
    assert_eq!(
        h.ui()[status].text(crate::shell::status::MESSAGE),
        Some("Folder picker canceled"),
        "late answer ignored"
    );

    // The form works again.
    let add_folder = h.app().import_dialog.as_ref().unwrap().add_folder;
    h.click_widget(add_folder);
    assert_eq!(fake.requests().len(), 2);
}

#[test]
fn picker_watchdog_box_closes_with_form_and_closing_it_abandons_picker() {
    let (mut h, _temp, _hooks) = start_app("r12-native-watch-close");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    h.send(Msg::Menu(MenuMsg::NewProject));
    settle(&mut h);
    let form = h
        .app()
        .new_project_dialog
        .as_ref()
        .expect("New Project dialog")
        .form;
    let browse = button_in(&mut h, form, "Browse\u{2026}").expect("Browse button");
    h.click_widget(browse);
    h.form_focus_returned(form);
    advance(&mut h, 400);
    assert!(stop_waiting_button(&mut h).is_some());

    // Closing the waiting form closes its box and abandons the picker.
    h.ui().close(form);
    h.paint();
    assert!(
        stop_waiting_button(&mut h).is_none(),
        "box closes with its form"
    );
    answer(
        &mut h,
        &fake,
        PickerOutcome::Picked(PathBuf::from("late-project")),
    );
    assert!(h.app().open.is_none(), "late answer creates nothing");

    // Also: closing the box itself (Esc) abandons the picker like Esc in the form.
    let (mut h, _temp, _hooks) = start_app("r12-native-watch-box-close");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    h.send(Msg::Menu(MenuMsg::NewProject));
    settle(&mut h);
    let form = h
        .app()
        .new_project_dialog
        .as_ref()
        .expect("New Project dialog")
        .form;
    let browse = button_in(&mut h, form, "Browse\u{2026}").expect("Browse button");
    h.click_widget(browse);
    h.form_focus_returned(form);
    advance(&mut h, 400);
    assert!(stop_waiting_button(&mut h).is_some());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(stop_waiting_button(&mut h).is_none(), "Esc closes the box");
    assert!(h.app().new_project_dialog.is_some(), "form stays usable");
    answer(
        &mut h,
        &fake,
        PickerOutcome::Picked(PathBuf::from("late-project")),
    );
    assert!(h.app().open.is_none());
}

#[test]
fn picker_watchdog_texts_can_be_translated_through_strings() {
    let (mut h, _temp, _hooks) = start_app("r12-native-watch-strings");
    h.use_virtual_clock();
    let mut strings = h.ui().strings().clone();
    strings.file_dialog.picker_still_open_folder = "Fenêtre dossier encore ouverte.".into();
    strings.file_dialog.picker_stop_waiting = "Arrêter".into();
    h.ui().set_strings(strings);
    let fake = install_fake_picker(&mut h);
    h.send(Msg::Menu(MenuMsg::NewProject));
    settle(&mut h);
    let form = h
        .app()
        .new_project_dialog
        .as_ref()
        .expect("New Project dialog")
        .form;
    let browse = button_in(&mut h, form, "Browse\u{2026}").expect("Browse button");
    h.click_widget(browse);
    h.form_focus_returned(form);
    advance(&mut h, 400);
    let stop = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .find(|button| {
            h.widget_rect(*button).is_some()
                && h.ui()[*button].caption().replace('&', "") == "Arrêter"
        })
        .expect("translated stop button");
    assert!(
        h.widgets::<Label>().into_iter().any(|label| {
            h.widget_rect(label).is_some()
                && h.ui()[label].caption() == "Fenêtre dossier encore ouverte."
        }),
        "translated folder message"
    );
    h.click_widget(stop);
    settle(&mut h);
    assert!(h.app().new_project_dialog.is_some(), "form works again");
    answer(&mut h, &fake, PickerOutcome::Cancelled);
}

#[test]
fn picker_watchdog_pending_drops_on_focus_loss_and_shown_box_stays() {
    let (mut h, _temp, _hooks) = start_app("r12-native-watch-focus-lost");
    h.use_virtual_clock();
    let fake = install_fake_picker(&mut h);
    h.send(Msg::Menu(MenuMsg::NewProject));
    settle(&mut h);
    let form = h
        .app()
        .new_project_dialog
        .as_ref()
        .expect("New Project dialog")
        .form;
    let browse = button_in(&mut h, form, "Browse\u{2026}").expect("Browse button");
    h.click_widget(browse);
    h.form_focus_returned(form);
    h.form_focus_lost(form);
    advance(&mut h, 1000);
    assert!(
        stop_waiting_button(&mut h).is_none(),
        "a pending watchdog drops when the focus leaves again"
    );

    h.form_focus_returned(form);
    advance(&mut h, 1400);
    assert!(stop_waiting_button(&mut h).is_some());
    h.form_focus_lost(form);
    advance(&mut h, 2000);
    assert!(
        stop_waiting_button(&mut h).is_some(),
        "a shown box stays when the focus moves away"
    );
    let stop = stop_waiting_button(&mut h).expect("Stop Waiting button");
    h.click_widget(stop);
    settle(&mut h);
    assert!(h.app().new_project_dialog.is_some());
    answer(&mut h, &fake, PickerOutcome::Cancelled);
}
