use super::harness::*;

use eostudio_core::idlock::IdPolicy;
use eostudio_core::project::{
    NativeFs, Project, Target, TargetFormat, classify_output, output_folder_key,
};

use crate::dialogs::messages::WorkMsg;

fn wait_until(h: &mut Harness<App>, label: &str, mut done: impl FnMut(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(300);
    while !done(h.app()) {
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    h.paint();
}

fn wait_for_open(h: &mut Harness<App>) {
    wait_until(h, "project to open", |app| app.open.is_some());
}

fn dialog_button(h: &mut Harness<App>, caption: &str) -> Option<Handle<Button<Msg>>> {
    h.widgets::<Button<Msg>>().into_iter().find(|button| {
        h.ui()[*button].caption().replace('&', "") == caption && h.widget_rect(*button).is_some()
    })
}

fn wait_for_button(h: &mut Harness<App>, caption: &str) -> Handle<Button<Msg>> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(button) = dialog_button(h, caption) {
            return button;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for button `{caption}`"
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
        h.paint();
    }
}

fn dialog_text(h: &mut Harness<App>) -> String {
    let mut text = String::new();
    for label in h.widgets::<Label>() {
        let caption = h.ui()[label].caption();
        if !caption.is_empty() {
            text.push_str(caption);
            text.push('\n');
        }
    }
    text
}

fn empty_project(dir: &Path, targets: &[(&str, &str)]) {
    let mut project = Project::from_preset("0.3.x", "Safety Test").expect("preset");
    let item_schema = project.schema("items").expect("items schema").clone();
    let mut item = eostudio_core::record::default_record(&item_schema);
    item.insert(
        "name".into(),
        eostudio_core::record::Value::Str("Safety Item".into()),
    );
    project.insert_record("items", Key::new("safety_item").expect("item key"), item);
    if !targets.is_empty() {
        let keep: BTreeSet<&str> = targets.iter().map(|(name, _)| *name).collect();
        project
            .manifest
            .targets
            .retain(|name, _| keep.contains(name.as_str()));
    }
    for (name, output) in targets {
        if let Some(target) = project.manifest.targets.get_mut(*name) {
            target.output = (*output).to_owned();
        } else {
            project.manifest.targets.insert(
                (*name).to_owned(),
                Target {
                    format: TargetFormat::Vanilla,
                    output: (*output).to_owned(),
                    id_policy: IdPolicy::Stable,
                    server_schema: None,
                    engines: Vec::new(),
                },
            );
        }
    }
    project.mark_manifest_dirty();
    let root = dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
}

fn open_app(temp: &TempDir, label: &str, project: &Path) -> (Harness<App>, TestHooks) {
    let config = temp.path.join(format!("config-{label}"));
    fs::create_dir_all(&config).expect("config dir");
    let hooks = TestHooks::set(Some(config), Some(project.to_path_buf()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_for_open(&mut h);
    h.paint();
    (h, hooks)
}

/// `name` inside `temp` the way the app shows it: with links and Windows short names
/// (`RUNNER~1`) resolved, because the question names the real folder.
fn shown_path(temp: &TempDir, name: &str) -> String {
    let real = fs::canonicalize(&temp.path).expect("real temp folder");
    let text = real.join(name).to_string_lossy().into_owned();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

#[test]
fn build_outside_cancel_writes_nothing() {
    let temp = TempDir::new("r12-outside-cancel");
    let project = temp.path.join("project");
    empty_project(&project, &[("vanilla", "../outside")]);
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let hooks = TestHooks::set(Some(config), Some(project.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_for_open(&mut h);
    let before = tree_contents(&project);

    h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
    h.paint();
    let cancel = wait_for_button(&mut h, "Cancel");
    assert!(
        h.app().build_state.active_token.is_none(),
        "no build starts before the answer"
    );
    assert!(
        !temp.path.join("outside").exists(),
        "nothing is written before the answer"
    );
    h.click_widget(cancel);
    wait_until(&mut h, "consent dialog to close", |app| {
        app.build_state.pending_outside.is_none() && app.build_state.outside_form.is_none()
    });
    assert!(
        !temp.path.join("outside").exists(),
        "cancel writes nothing to the outside folder"
    );
    assert_eq!(
        tree_contents(&project),
        before,
        "cancel does not change any project file"
    );
    assert!(h.app().build_state.active_token.is_none());
    drop(h);
    drop(hooks);
}

#[test]
fn build_outside_consent_is_remembered_and_changed_folder_asks_again() {
    let temp = TempDir::new("r12-outside-remember");
    let project = temp.path.join("project");
    empty_project(&project, &[("vanilla", "../outside")]);
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let hooks = TestHooks::set(Some(config.clone()), Some(project.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_for_open(&mut h);

    h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
    h.paint();
    let outside = temp.path.join("outside");
    let outside_text = shown_path(&temp, "outside");
    let build_there = wait_for_button(&mut h, "Build There");
    let text = dialog_text(&mut h);
    assert!(
        text.contains(&outside_text)
            && text.contains("outside the project folder:")
            && text.contains("EO Studio asks once for each folder."),
        "question names the full folder and asks plainly:\n{text}"
    );
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines.iter().any(|line| line.trim() == outside_text),
        "the folder sits on its own line:\n{text}"
    );
    h.click_widget(build_there);
    wait_until(&mut h, "allowed build to finish", |app| {
        app.build_state.active_token.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("Built Vanilla Server:"))
    });
    assert!(
        outside.join("pub/dat001.eif").is_file(),
        "the build wrote a real exported file"
    );

    let root = project.to_string_lossy().into_owned();
    let project_key = Settings::project_key(&project);
    let outside_class =
        classify_output(&root, "../outside").expect("outside output classification");
    let output_key = output_folder_key(&outside_class.path);
    let saved = Settings::load();
    assert!(
        saved.build_output_allowed(&project_key, &output_key),
        "the consent is stored in the user's settings"
    );

    // The same folder in the same project is remembered for the next build.
    h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
    h.paint();
    assert!(
        h.app().build_state.pending_outside.is_none(),
        "the remembered folder is not asked about again"
    );
    assert!(dialog_button(&mut h, "Build There").is_none());
    wait_until(&mut h, "second allowed build", |app| {
        app.build_state.active_token.is_none()
    });

    // Changing the folder in the project file asks again.
    let mut project_data = Project::load(&NativeFs, &root).expect("reload project");
    project_data
        .manifest
        .targets
        .get_mut("vanilla")
        .expect("vanilla target")
        .output = "../other".to_owned();
    project_data.mark_manifest_dirty();
    project_data
        .save(&NativeFs, &root)
        .expect("save changed target");
    drop(h);
    drop(hooks);

    let hooks = TestHooks::set(Some(config), Some(project.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_for_open(&mut h);
    h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
    h.paint();
    let _ = wait_for_button(&mut h, "Build There");
    assert!(
        h.app().build_state.pending_outside.is_some(),
        "a changed output folder asks again"
    );
    let text = dialog_text(&mut h);
    assert!(
        text.contains(&shown_path(&temp, "other")),
        "the new folder is shown:\n{text}"
    );
    let cancel = dialog_button(&mut h, "Cancel").expect("cancel");
    h.click_widget(cancel);
    h.paint();
    assert!(!temp.path.join("other").exists());
    drop(h);
    drop(hooks);
}

#[test]
fn build_all_asks_once_for_all_outside_folders() {
    let temp = TempDir::new("r12-outside-all");
    let project = temp.path.join("project");
    empty_project(
        &project,
        &[("first", "../outside-a"), ("second", "../outside-b")],
    );
    let (mut h, hooks) = open_app(&temp, "all", &project);

    h.send(Msg::Menu(MenuMsg::BuildAll));
    h.paint();
    let build_there = wait_for_button(&mut h, "Build There");
    let text = dialog_text(&mut h);
    assert!(
        text.contains(&shown_path(&temp, "outside-a"))
            && text.contains(&shown_path(&temp, "outside-b")),
        "the one question lists both folders:\n{text}"
    );
    h.click_widget(build_there);
    wait_until(&mut h, "allowed Build All to finish", |app| {
        app.build_state.active_token.is_none()
            && app
                .output_lines
                .iter()
                .filter(|line| line.contains("Built Vanilla Server:"))
                .count()
                >= 2
    });
    assert!(dialog_button(&mut h, "Build There").is_none());
    assert!(
        temp.path.join("outside-a/pub/dat001.eif").is_file(),
        "the first build wrote a real exported file"
    );
    assert!(
        temp.path.join("outside-b/pub/dat001.eif").is_file(),
        "the second build wrote a real exported file"
    );
    drop(h);
    drop(hooks);
}

#[test]
fn choosing_outside_folder_in_build_targets_counts_as_consent() {
    let temp = TempDir::new("r12-outside-targets");
    let project = temp.path.join("project");
    empty_project(&project, &[("vanilla", "build/vanilla")]);
    let (mut h, hooks) = open_app(&temp, "targets", &project);
    let output = temp.path.join("chosen");

    h.send(Msg::Menu(MenuMsg::ManageTargets));
    h.paint();
    let output_edit = {
        let dialog = h.app().targets_dialog.as_ref().expect("targets dialog");
        let row = dialog
            .names
            .iter()
            .position(|name| name == "vanilla")
            .expect("vanilla row");
        h.send(Msg::Work(WorkMsg::TargetsSelect(row)));
        h.paint();
        h.app()
            .targets_dialog
            .as_ref()
            .expect("targets dialog")
            .output_edit
    };
    let output_text = output.to_string_lossy().into_owned();
    h.ui()[output_edit].set_text(output_text.clone());
    h.send(Msg::Work(WorkMsg::TargetsOutput(output_text)));
    h.paint();
    let ok = h.app().targets_dialog.as_ref().expect("targets dialog").ok;
    h.click_widget(ok);
    h.paint();
    assert!(h.app().targets_dialog.is_none());

    h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
    h.paint();
    assert!(
        h.app().build_state.pending_outside.is_none(),
        "choosing the folder in Build Targets already gave consent"
    );
    wait_until(&mut h, "build into chosen folder", |app| {
        app.build_state.active_token.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("Built Vanilla Server:"))
    });
    assert!(
        output.join("pub/dat001.eif").is_file(),
        "the build wrote a real exported file into the chosen folder"
    );
    drop(h);
    drop(hooks);
}

#[test]
fn build_outside_question_for_sensitive_folders_is_stronger() {
    use eostudio_core::project::{OutsideOutput, OutsideOutputKind};
    let home = OutsideOutput {
        path: PathBuf::from("/home/example"),
        display: "/home/example".to_owned(),
        kind: OutsideOutputKind::Home,
    };
    let root = OutsideOutput {
        path: PathBuf::from("/"),
        display: "/".to_owned(),
        kind: OutsideOutputKind::DriveRoot,
    };
    let system = OutsideOutput {
        path: PathBuf::from("/etc"),
        display: "/etc".to_owned(),
        kind: OutsideOutputKind::System,
    };
    let settings = OutsideOutput {
        path: PathBuf::from("/home/example/.config"),
        display: "/home/example/.config".to_owned(),
        kind: OutsideOutputKind::OtherPrograms,
    };
    for output in [&home, &root, &system] {
        let text =
            crate::dialogs::output_consent::output_consent_message(std::slice::from_ref(output));
        assert!(
            text.contains("Files in it may be replaced.")
                || text.contains("Files on it may be replaced."),
            "stronger sentence: {text}"
        );
        assert!(
            text.contains("EO Studio asks once for each folder."),
            "second line: {text}"
        );
    }
    let text =
        crate::dialogs::output_consent::output_consent_message(std::slice::from_ref(&settings));
    assert!(
        text.contains("This folder holds settings of other programs."),
        "settings sentence: {text}"
    );
    assert!(text.contains("EO Studio asks once for each folder."));
}

#[test]
fn build_outside_question_screenshots_classic_and_dark_1024x768() {
    use eostudio_core::project::{OutsideOutput, OutsideOutputKind};
    for (label, scheme_name, file_suffix) in [
        ("classic", "Windows Standard", "classic"),
        ("classic-dark", "Classic Dark", "classic-dark"),
    ] {
        let temp = TempDir::new(&format!("r12-outside-shot-{label}"));
        let project = temp.path.join("project");
        empty_project(&project, &[("vanilla", "build/vanilla")]);
        let config = temp.path.join("config");
        fs::create_dir_all(&config).expect("config dir");
        let settings = Settings {
            theme: "Classic".to_owned(),
            color_scheme: scheme_name.to_owned(),
            ..Settings::default()
        };
        settings.save().expect("save review settings");
        let hooks = TestHooks::set(Some(config), Some(project.clone()));
        let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
        wait_for_open(&mut h);
        let message = crate::dialogs::output_consent::output_consent_message(&[OutsideOutput {
            path: PathBuf::from("/srv/server"),
            display: "/srv/server".to_owned(),
            kind: OutsideOutputKind::Ordinary,
        }]);
        let owner = h.app().form;
        let form =
            crate::dialogs::output_consent::show_output_consent_dialog(h.ui(), owner, &message);
        h.paint();
        save_app_screenshot(
            &mut h,
            &format!("r12-safety-build-outside-{file_suffix}-1024x768.png"),
        );
        h.ui().close(form);
        h.paint();
        drop(h);
        drop(hooks);
    }
}

fn try_symlink_file(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link).is_ok()
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (target, link);
        false
    }
}

#[test]
fn music_file_link_outside_project_is_not_read() {
    let temp = TempDir::new("r12-music-link");
    let project = temp.path.join("project");
    empty_project(&project, &[("vanilla", "build/vanilla")]);
    let outside = temp.path.join("outside-music.toml");
    fs::write(&outside, "[tracks]\n1 = \"Secret Track\"\n").expect("outside music");
    if !try_symlink_file(&outside, &project.join("music.toml")) {
        eprintln!("skipping music link test: symbolic links are not permitted here");
        return;
    }
    let (h, hooks) = open_app(&temp, "music", &project);
    assert_eq!(h.app().music_names.label(1), "Track 1");
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.contains("leads outside the project and was not read")),
        "the link is reported in Output: {:?}",
        h.app().output_lines
    );
    drop(h);
    drop(hooks);
}

#[test]
fn opening_a_link_outside_the_project_is_refused() {
    let temp = TempDir::new("r12-open-link");
    let project = temp.path.join("project");
    empty_project(&project, &[("vanilla", "build/vanilla")]);
    let help = project.join("client/help");
    fs::create_dir_all(&help).expect("help dir");
    let outside = temp.path.join("outside.txt");
    fs::write(&outside, b"secret").expect("outside file");
    let link = help.join("page.txt");
    if !try_symlink_file(&outside, &link) {
        eprintln!("skipping open link test: symbolic links are not permitted here");
        return;
    }
    let (mut h, hooks) = open_app(&temp, "open-link", &project);
    let path = link.to_string_lossy().into_owned();
    h.send(Msg::Help(HelpMsg::OpenExternalFile(path)));
    h.paint();
    let output = h.app().output_lines.join("\n");
    assert!(
        output.contains("leads outside the project and was not read"),
        "outside link is refused: {output}"
    );
    assert!(
        !output.contains("Open file:"),
        "the outside file is not opened: {output}"
    );
    drop(h);
    drop(hooks);
}

fn assert_output_folders_refused_in_app(label: &str, initial: &str, bad_folders: &[(&str, &str)]) {
    let temp = TempDir::new(label);
    let project = temp.path.join("project");
    empty_project(&project, &[("vanilla", initial)]);
    let before = tree_contents(&project);
    let (mut h, hooks) = open_app(&temp, "forbidden", &project);

    h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
    h.paint();
    let ok = wait_for_button(&mut h, "OK");
    let text = dialog_text(&mut h);
    assert!(
        text.contains("Choose another folder, for example build/vanilla."),
        "refusal message has the way out:\n{text}"
    );
    assert!(
        h.app().build_state.pending_outside.is_none(),
        "a refused folder is not asked about as outside consent"
    );
    h.click_widget(ok);
    h.paint();
    assert_eq!(tree_contents(&project), before, "nothing was written");

    h.send(Msg::Menu(MenuMsg::ManageTargets));
    h.paint();
    let (output_edit, validation, ok_button) = {
        let dialog = h.app().targets_dialog.as_ref().expect("targets dialog");
        let row = dialog
            .names
            .iter()
            .position(|name| name == "vanilla")
            .expect("vanilla row");
        h.send(Msg::Work(WorkMsg::TargetsSelect(row)));
        h.paint();
        let dialog = h.app().targets_dialog.as_ref().expect("targets dialog");
        (dialog.output_edit, dialog.validation, dialog.ok)
    };
    for (bad, expected_prefix) in bad_folders {
        h.ui()[output_edit].set_text((*bad).to_owned());
        h.send(Msg::Work(WorkMsg::TargetsOutput((*bad).to_owned())));
        h.paint();
        let caption = h.ui()[validation].caption().to_owned();
        assert!(
            caption.starts_with(expected_prefix)
                && caption.contains("Choose another folder, for example build/vanilla."),
            "validation for {bad}: {caption}"
        );
        assert!(!h.ui()[ok_button].is_enabled(), "{bad} disables OK");
    }
    h.ui()[output_edit].set_text("build/vanilla".to_owned());
    h.send(Msg::Work(WorkMsg::TargetsOutput(
        "build/vanilla".to_owned(),
    )));
    h.paint();
    assert!(
        h.ui()[ok_button].is_enabled(),
        "a normal folder is accepted"
    );
    let cancel = dialog_button(&mut h, "Cancel").expect("cancel targets");
    h.click_widget(cancel);
    h.paint();
    drop(h);
    drop(hooks);
}

#[test]
fn git_output_folders_are_refused_in_app_and_build_targets() {
    assert_output_folders_refused_in_app(
        "r12-forbidden-git-app",
        ".git",
        &[
            (".git", "This folder is part of a Git folder."),
            ("build/.git", "This folder is part of a Git folder."),
        ],
    );
}

#[test]
fn project_output_folders_are_refused_in_app_and_build_targets() {
    assert_output_folders_refused_in_app(
        "r12-forbidden-project-app",
        ".",
        &[
            (
                ".",
                "The output folder cannot be the project folder itself.",
            ),
            (
                "..",
                "The output folder cannot be a parent of the project folder.",
            ),
            (
                "schema",
                "The output folder cannot be one of the project's own folders.",
            ),
            (
                "items",
                "The output folder cannot be one of the project's own folders.",
            ),
            (
                "eostudio.toml",
                "The output folder cannot be one of the project's own folders.",
            ),
        ],
    );
}

#[test]
fn build_targets_only_consents_to_changed_outside_targets() {
    let temp = TempDir::new("r12-targets-consent");
    let project = temp.path.join("project");
    empty_project(
        &project,
        &[("first", "../outside-a"), ("second", "../outside-b")],
    );
    let (mut h, hooks) = open_app(&temp, "targets-consent", &project);

    // Pressing OK without changing any folder approves nothing.
    h.send(Msg::Menu(MenuMsg::ManageTargets));
    h.paint();
    let ok = h.app().targets_dialog.as_ref().expect("targets dialog").ok;
    h.click_widget(ok);
    h.paint();
    assert!(h.app().targets_dialog.is_none());

    h.send(Msg::Menu(MenuMsg::BuildTarget("second".to_owned())));
    h.paint();
    let _ = wait_for_button(&mut h, "Build There");
    assert!(
        h.app().build_state.pending_outside.is_some(),
        "an untouched outside target still asks"
    );
    let cancel = dialog_button(&mut h, "Cancel").expect("cancel consent");
    h.click_widget(cancel);
    wait_until(&mut h, "consent dialog to close", |app| {
        app.build_state.pending_outside.is_none()
    });

    // Change only the first target's folder in Build Targets.
    h.send(Msg::Menu(MenuMsg::ManageTargets));
    h.paint();
    let (row, output_edit) = {
        let dialog = h.app().targets_dialog.as_ref().expect("targets dialog");
        let row = dialog
            .names
            .iter()
            .position(|name| name == "first")
            .expect("first row");
        (row, dialog.output_edit)
    };
    h.send(Msg::Work(WorkMsg::TargetsSelect(row)));
    h.paint();
    let changed = "../outside-c/".to_owned();
    h.ui()[output_edit].set_text(changed.clone());
    h.send(Msg::Work(WorkMsg::TargetsOutput(changed)));
    h.paint();
    let ok = h.app().targets_dialog.as_ref().expect("targets dialog").ok;
    h.click_widget(ok);
    h.paint();

    // The changed target is allowed; the untouched target still asks.
    h.send(Msg::Menu(MenuMsg::BuildTarget("first".to_owned())));
    h.paint();
    assert!(
        h.app().build_state.pending_outside.is_none(),
        "the changed folder in Build Targets gave consent"
    );
    wait_until(&mut h, "changed target build", |app| {
        app.build_state.active_token.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("Built Vanilla Server:"))
    });
    assert!(temp.path.join("outside-c/pub/dat001.eif").is_file());

    h.send(Msg::Menu(MenuMsg::BuildTarget("second".to_owned())));
    h.paint();
    let _ = wait_for_button(&mut h, "Build There");
    assert!(
        h.app().build_state.pending_outside.is_some(),
        "the untouched outside target still asks after another target changed"
    );
    let cancel = dialog_button(&mut h, "Cancel").expect("cancel consent");
    h.click_widget(cancel);
    h.paint();
    drop(h);
    drop(hooks);
}

#[test]
fn build_outside_question_screenshots_home_and_all_1024x768() {
    use eostudio_core::project::{OutsideOutput, OutsideOutputKind};
    for (label, scheme_name, file_suffix) in [
        ("classic", "Windows Standard", "classic"),
        ("classic-dark", "Classic Dark", "classic-dark"),
    ] {
        for kind in ["home", "build-all"] {
            let temp = TempDir::new(&format!("r12-shot-{label}-{kind}"));
            let project = temp.path.join("project");
            empty_project(&project, &[("vanilla", "build/vanilla")]);
            let config = temp.path.join("config");
            fs::create_dir_all(&config).expect("config dir");
            let settings = Settings {
                theme: "Classic".to_owned(),
                color_scheme: scheme_name.to_owned(),
                ..Settings::default()
            };
            settings.save().expect("save review settings");
            let hooks = TestHooks::set(Some(config), Some(project.clone()));
            let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
            wait_for_open(&mut h);
            let message = if kind == "home" {
                crate::dialogs::output_consent::output_consent_message(&[OutsideOutput {
                    path: PathBuf::from("/home/example"),
                    display: "/home/example".to_owned(),
                    kind: OutsideOutputKind::Home,
                }])
            } else {
                crate::dialogs::output_consent::output_consent_message(&[
                    OutsideOutput {
                        path: PathBuf::from("/srv/eo/first"),
                        display: "/srv/eo/first".to_owned(),
                        kind: OutsideOutputKind::Ordinary,
                    },
                    OutsideOutput {
                        path: PathBuf::from("/srv/eo/second"),
                        display: "/srv/eo/second".to_owned(),
                        kind: OutsideOutputKind::Ordinary,
                    },
                ])
            };
            let owner = h.app().form;
            let form =
                crate::dialogs::output_consent::show_output_consent_dialog(h.ui(), owner, &message);
            h.paint();
            save_app_screenshot(
                &mut h,
                &format!("r12-safety-build-outside-{kind}-{file_suffix}-1024x768.png"),
            );
            h.ui().close(form);
            h.paint();
            drop(h);
            drop(hooks);
        }
    }
}
