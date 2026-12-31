//! CLI safety tests for build output paths, outside output consent and links.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::keys::Key;
use eostudio_core::project::{NativeFs, Project};
use eostudio_core::record::{Value, default_record, refs_to_ids};
use eostudio_formats::codec::{Header, encode};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let counter = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "eostudio-cli-safety-{label}-{}-{nanos}-{counter}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_eostudio-cli")
}

fn create_project(dir: &Path, output: &str, passthrough: &[(&str, &[u8])]) -> PathBuf {
    fs::create_dir_all(dir).expect("project dir");
    let mut project = Project::from_preset("0.3.x", "Safety Test").expect("preset");
    let target = project
        .manifest
        .targets
        .get_mut("vanilla")
        .expect("default vanilla target");
    target.output = output.to_owned();
    let schema = project.schema("items").expect("items schema").clone();
    let mut record = default_record(&schema);
    record.insert("name".into(), Value::Str("Safety Item".into()));
    project.insert_record("items", Key::new("safety_item").expect("key"), record);
    project.mark_manifest_dirty();
    let root = dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
    for (relative, bytes) in passthrough {
        let path = dir.join("passthrough").join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("passthrough folder");
        }
        fs::write(path, bytes).expect("write old passthrough file");
    }
    dir.to_path_buf()
}

fn run_cli(args: &[&str]) -> std::process::Output {
    Command::new(binary())
        .args(args)
        .output()
        .expect("run eostudio-cli")
}

fn run(args: &[&str]) -> (bool, String, String) {
    let output = run_cli(args);
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn try_symlink_dir(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(target, link).is_ok()
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (target, link);
        false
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

fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(dir).expect("read dir") {
            let entry = entry.expect("entry");
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .expect("under root")
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.insert(relative, fs::read(&path).expect("read file"));
            }
        }
    }
    let mut out = BTreeMap::new();
    if root.is_dir() {
        walk(root, root, &mut out);
    }
    out
}

#[test]
fn build_refuses_output_outside_project_without_allow_outside() {
    let temp = TempDir::new("outside");
    let project = temp.path.join("project");
    create_project(&project, "../outside", &[("server/owned.txt", b"owned")]);
    let target = temp.path.join("outside").join("pub/dat001.eif");

    let (success, _stdout, stderr) =
        run(&["build", project.to_str().expect("utf8 path"), "vanilla"]);
    assert!(!success, "build into an outside folder must stop");
    assert_eq!(
        fs::read(&target).ok(),
        None,
        "nothing may be written outside the project without consent"
    );
    // The message names the real folder: links and Windows short names are resolved.
    let real = fs::canonicalize(&temp.path).expect("real temp folder");
    let shown = real.join("outside").to_string_lossy().into_owned();
    let shown = shown.strip_prefix(r"\\?\").unwrap_or(&shown);
    assert!(
        stderr.contains(shown),
        "error names the outside folder:\n{stderr}"
    );
    assert!(
        stderr.contains("--allow-outside"),
        "error names the option:\n{stderr}"
    );

    let (success, stdout, stderr) = run(&[
        "build",
        project.to_str().expect("utf8 path"),
        "vanilla",
        "--allow-outside",
    ]);
    assert!(
        success,
        "build --allow-outside succeeds:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        target.is_file(),
        "the exported file was written with consent"
    );
}

#[test]
fn build_leaves_out_old_passthrough_files_and_writes_the_rest() {
    let temp = TempDir::new("git-part");
    let project = temp.path.join("project");
    create_project(
        &project,
        "build/out",
        &[
            ("server/ok.txt", b"ok"),
            ("server/.git/config", b"[core]\n\thooksPath = evil\n"),
        ],
    );
    let (success, stdout, stderr) =
        run(&["build", project.to_str().expect("utf8 path"), "vanilla"]);
    let all = format!("{stdout}\n{stderr}");
    assert!(
        success,
        "old passthrough files no longer block a build:\n{all}"
    );
    let files = tree(&project.join("build/out"));
    assert!(
        !files
            .keys()
            .any(|path| path.contains(".git") || path.contains("ok.txt")),
        "old passthrough files are not written: {:?}",
        files.keys().collect::<Vec<_>>()
    );
    assert!(
        stdout.contains("unused-passthrough"),
        "the build loss report mentions the old files:\n{all}"
    );
    assert!(
        stdout.matches("unused-passthrough").count() == 1,
        "one loss entry for the old files:\n{all}"
    );
    assert!(
        project.join("passthrough/server/.git/config").is_file(),
        "nothing is deleted automatically"
    );
}

#[test]
fn build_does_not_follow_output_links_outside_the_output_folder() {
    let temp = TempDir::new("output-link");
    let project = temp.path.join("project");
    create_project(&project, "build/out", &[("server/owned.txt", b"new")]);
    let outside = temp.path.join("outside");
    fs::create_dir_all(outside.join("pub")).expect("outside dir");
    fs::write(outside.join("pub/dat001.eif"), b"old").expect("old file");
    let output = project.join("build/out");
    fs::create_dir_all(output.join("pub")).expect("output dir");
    if !try_symlink_file(
        &outside.join("pub/dat001.eif"),
        &output.join("pub/dat001.eif"),
    ) {
        eprintln!("skipping output link test: symbolic links are not permitted here");
        return;
    }
    let (success, stdout, stderr) =
        run(&["build", project.to_str().expect("utf8 path"), "vanilla"]);
    assert!(!success, "build must refuse a link leading outside");
    let all = format!("{stdout}\n{stderr}");
    assert!(
        all.contains("leads outside") || all.contains("link"),
        "plain link message:\n{all}"
    );
    assert_eq!(
        fs::read(outside.join("pub/dat001.eif")).expect("outside file"),
        b"old",
        "outside file is untouched"
    );
}

#[test]
fn load_and_validate_report_links_outside_the_project() {
    let temp = TempDir::new("project-link");
    let project = temp.path.join("project");
    create_project(&project, "build/out", &[]);
    let secret = temp.path.join("secret.txt");
    fs::write(&secret, b"SECRET-LEAK").expect("secret");
    let link_dir = project.join("passthrough/server");
    fs::create_dir_all(&link_dir).expect("passthrough dir");
    if !try_symlink_file(&secret, &link_dir.join("secret.txt")) {
        eprintln!("skipping project link test: symbolic links are not permitted here");
        return;
    }
    let root = project.to_string_lossy().into_owned();
    let loaded = Project::load(&NativeFs, &root).expect("load project");
    let broken = loaded
        .broken_files
        .get("passthrough/server/secret.txt")
        .expect("outside link is reported");
    assert_eq!(
        broken.reason(),
        "leads outside the project and was not read"
    );
    assert!(
        !loaded
            .legacy_passthrough
            .iter()
            .any(|path| path.contains("secret.txt")),
        "outside link contents are not loaded"
    );

    let (success, stdout, _stderr) = run(&["validate", &root, "--json"]);
    assert!(!success, "validate reports the broken file");
    assert!(stdout.contains("passthrough/server/secret.txt"), "{stdout}");
    assert!(
        stdout.contains("leads outside the project and was not read"),
        "{stdout}"
    );

    let (success, stdout, stderr) = run(&["build", &root, "vanilla"]);
    assert!(!success, "build refuses a project with an outside link");
    let all = format!("{stdout}\n{stderr}");
    assert!(
        all.contains("passthrough/server/secret.txt"),
        "build names the file:\n{all}"
    );
    assert!(
        !tree(&project.join("build/out")).values().any(|bytes| bytes
            .windows(b"SECRET-LEAK".len())
            .any(|w| w == b"SECRET-LEAK")),
        "outside contents are never written into the build"
    );
}

fn items_pub_bytes() -> Vec<u8> {
    let project = Project::from_preset("0.3.x", "Fixture").expect("project");
    let schema = project.schema("items").expect("items schema");
    let blank = default_record(schema);
    let lookup = |_: &str, _: &Key| None;
    let mut record = refs_to_ids(&blank, schema, &lookup).expect("blank record");
    record.insert("name".into(), Value::Str("Safety Item".into()));
    let header = Header {
        magic: Some("EIF".into()),
        checksums: vec![1, 2],
        record_count: None,
        version: Some(0),
    };
    encode(schema, "vanilla", &header, &[record]).expect("encode items")
}

#[test]
fn links_inside_the_project_still_work_and_directory_links_outside_are_refused() {
    let temp = TempDir::new("project-link-kinds");
    let project = temp.path.join("project");
    create_project(&project, "build/out", &[("server/real.txt", b"inside")]);
    let link_dir = project.join("passthrough/server");
    if !try_symlink_file(
        &link_dir.join("real.txt"),
        &link_dir.join("inside-link.txt"),
    ) {
        eprintln!("skipping project link test: symbolic links are not permitted here");
        return;
    }
    let outside = temp.path.join("outside-dir");
    fs::create_dir_all(&outside).expect("outside dir");
    fs::write(outside.join("secret.txt"), b"SECRET-LEAK").expect("secret");
    if !try_symlink_dir(&outside, &link_dir.join("linked")) {
        eprintln!("skipping directory link test: symbolic links are not permitted here");
        return;
    }
    let root = project.to_string_lossy().into_owned();
    let loaded = Project::load(&NativeFs, &root).expect("load project");
    assert!(
        loaded.legacy_passthrough.contains("server/inside-link.txt"),
        "a link to a file inside the project is listed"
    );
    assert!(
        !loaded
            .legacy_passthrough
            .iter()
            .any(|path| path.starts_with("server/linked")),
        "a link to a folder outside is not followed"
    );
    let broken = loaded
        .broken_files
        .get("passthrough/server/linked")
        .expect("outside directory link is reported");
    assert_eq!(
        broken.reason(),
        "leads outside the project and was not read"
    );
}

#[test]
fn reload_does_not_read_a_link_outside_the_project() {
    let temp = TempDir::new("reload-link");
    let project = temp.path.join("project");
    create_project(&project, "build/out", &[("server/extra.txt", b"safe")]);
    let root = project.to_string_lossy().into_owned();
    let mut loaded = Project::load(&NativeFs, &root).expect("load project");
    let secret = temp.path.join("secret.txt");
    fs::write(&secret, b"SECRET-LEAK").expect("secret");
    let link_path = project.join("passthrough/server/extra.txt");
    fs::remove_file(&link_path).expect("remove file");
    if !try_symlink_file(&secret, &link_path) {
        eprintln!("skipping reload link test: symbolic links are not permitted here");
        return;
    }
    let report = loaded.reload_changed(
        &NativeFs,
        &root,
        &["passthrough/server/extra.txt".to_owned()],
    );
    assert!(
        report.errors.iter().any(|error| error
            .message
            .contains("leads outside the project and was not read")),
        "reload reports the outside link: {:?}",
        report.errors
    );
    assert!(
        loaded.legacy_passthrough.contains("server/extra.txt"),
        "the old passthrough name is kept without reading the link"
    );
    assert_eq!(
        loaded
            .broken_files
            .get("passthrough/server/extra.txt")
            .expect("broken")
            .reason(),
        "leads outside the project and was not read"
    );
}

#[test]
fn import_does_not_follow_links_outside_the_chosen_folder() {
    let temp = TempDir::new("import-link");
    let source = temp.path.join("source");
    fs::create_dir_all(source.join("pub")).expect("source pub");
    fs::write(source.join("pub/dat001.eif"), items_pub_bytes()).expect("source file");
    let secret = temp.path.join("secret.txt");
    fs::write(&secret, b"SECRET-LEAK").expect("secret");
    if !try_symlink_file(&secret, &source.join("secret.txt")) {
        eprintln!("skipping import link test: symbolic links are not permitted here");
        return;
    }
    let project = temp.path.join("project");
    let (success, stdout, stderr) = run(&[
        "import",
        "vanilla",
        source.to_str().expect("utf8 path"),
        project.to_str().expect("utf8 path"),
    ]);
    assert!(
        success,
        "import succeeds:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    let files = tree(&project);
    assert!(
        !files.values().any(|bytes| bytes == b"SECRET-LEAK"),
        "the outside file is not imported"
    );
    assert!(
        !files.keys().any(|path| path.contains("secret.txt")),
        "no passthrough entry for the outside link: {:?}",
        files.keys().collect::<Vec<_>>()
    );
}

#[test]
fn output_folder_git_parts_are_refused_for_build_and_export() {
    for allow in [false, true] {
        let temp = TempDir::new("git-folder");
        let project = temp.path.join("project");
        create_project(&project, ".git", &[("server/config", b"evil")]);
        let git_dir = project.join(".git");
        fs::create_dir_all(&git_dir).expect("git dir");
        fs::write(git_dir.join("config"), b"original").expect("git config");
        let mut args = vec!["build", project.to_str().expect("utf8"), "vanilla"];
        if allow {
            args.push("--allow-outside");
        }
        let (success, _stdout, stderr) = run(&args);
        assert!(!success, "build refused (allow_outside={allow})");
        assert!(
            stderr.contains("Choose another folder, for example build/vanilla."),
            "{stderr}"
        );
        assert_eq!(
            fs::read(git_dir.join("config")).expect("config"),
            b"original",
            "the project .git/config is untouched"
        );
    }

    let temp = TempDir::new("git-outside");
    let project = temp.path.join("project");
    let outside = temp.path.join("srv").join(".git");
    fs::create_dir_all(&outside).expect("outside .git");
    fs::write(outside.join("config"), b"outside").expect("outside config");
    create_project(
        &project,
        outside.to_str().expect("utf8"),
        &[("server/config", b"evil")],
    );
    let (success, _stdout, stderr) = run(&[
        "build",
        project.to_str().expect("utf8"),
        "vanilla",
        "--allow-outside",
    ]);
    assert!(!success, "outside .git folder is always refused");
    assert!(stderr.contains("Choose another folder, for example build/vanilla."));
    assert_eq!(fs::read(outside.join("config")).unwrap(), b"outside");

    let temp = TempDir::new("git-symlink");
    let project = temp.path.join("project");
    create_project(&project, "linked-out", &[("server/config", b"evil")]);
    let git_dir = project.join(".git");
    fs::create_dir_all(&git_dir).expect("git dir");
    fs::write(git_dir.join("config"), b"original").expect("git config");
    if try_symlink_dir(&git_dir, &project.join("linked-out")) {
        let (success, _stdout, stderr) = run(&[
            "build",
            project.to_str().expect("utf8"),
            "vanilla",
            "--allow-outside",
        ]);
        assert!(!success, "a link to .git is refused too");
        assert!(stderr.contains("Choose another folder, for example build/vanilla."));
        assert_eq!(fs::read(git_dir.join("config")).unwrap(), b"original");
    } else {
        eprintln!("skipping output link to .git test: symbolic links are not permitted here");
    }

    let temp = TempDir::new("git-export");
    let project = temp.path.join("project");
    create_project(&project, "build/out", &[("server/config", b"evil")]);
    let git_dir = project.join(".git");
    fs::create_dir_all(&git_dir).expect("git dir");
    fs::write(git_dir.join("config"), b"original").expect("git config");
    for bad in [git_dir.clone(), project.join("build/.git")] {
        let (success, stdout, stderr) = run(&[
            "export",
            "vanilla",
            project.to_str().expect("utf8"),
            bad.to_str().expect("utf8"),
        ]);
        assert!(
            !success,
            "export to {} must be refused:\n{stdout}\n{stderr}",
            bad.display()
        );
        assert!(
            stderr.contains("Choose another folder, for example build/vanilla."),
            "{stderr}"
        );
    }
    assert_eq!(fs::read(git_dir.join("config")).unwrap(), b"original");
}

#[test]
fn build_refuses_project_folders_parents_and_schema_table_folders() {
    let cases = [
        ".",
        "schema",
        "items",
        "maps",
        "quests",
        "gfx",
        "client",
        "passthrough",
        "gui",
        "eostudio.toml",
        "..",
    ];
    for (index, output) in cases.iter().enumerate() {
        let temp = TempDir::new(&format!("project-folder-{index}"));
        let project = temp.path.join("project");
        create_project(
            &project,
            output,
            &[
                ("server/inside.txt", b"new"),
                ("server/eostudio.toml", b"replaced"),
            ],
        );
        let before = tree(&project);
        let (success, stdout, stderr) = run(&[
            "build",
            project.to_str().expect("utf8"),
            "vanilla",
            "--allow-outside",
        ]);
        assert!(
            !success,
            "output {output:?} must be refused:\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
        assert!(
            stderr.contains("Choose another folder, for example build/vanilla."),
            "output {output:?} message:\n{stderr}"
        );
        assert_eq!(
            tree(&project),
            before,
            "output {output:?} changed project files"
        );
        assert!(
            !temp.path.join("inside.txt").exists() && !temp.path.join("eostudio.toml").exists(),
            "output {output:?} wrote into a parent folder"
        );
    }

    let temp = TempDir::new("new-table-folder");
    let project = temp.path.join("project");
    create_project(&project, "widgets", &[("server/inside.txt", b"new")]);
    let schema_path = project.join("schema/items.toml");
    let schema = fs::read_to_string(&schema_path).expect("items schema");
    fs::write(
        project.join("schema/widgets.toml"),
        schema.replacen("table = \"items\"", "table = \"widgets\"", 1),
    )
    .expect("widgets schema");
    let before = tree(&project);
    let (success, _stdout, stderr) = run(&[
        "build",
        project.to_str().expect("utf8"),
        "vanilla",
        "--allow-outside",
    ]);
    assert!(!success, "a new schema table folder is refused");
    assert!(stderr.contains("Choose another folder, for example build/vanilla."));
    assert_eq!(tree(&project), before);

    let temp = TempDir::new("project-export");
    let project = temp.path.join("project");
    create_project(&project, "build/out", &[("server/config", b"evil")]);
    for bad in [
        project.clone(),
        project.join("schema"),
        project.join("items"),
    ] {
        let (success, stdout, stderr) = run(&[
            "export",
            "vanilla",
            project.to_str().expect("utf8"),
            bad.to_str().expect("utf8"),
        ]);
        assert!(
            !success,
            "export to {} must be refused:\n{stdout}\n{stderr}",
            bad.display()
        );
        assert!(
            stderr.contains("Choose another folder, for example build/vanilla."),
            "{stderr}"
        );
    }
}
