//! CLI safety tests for build output paths, outside output consent and links.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::project::{NativeFs, Project};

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
    project.mark_manifest_dirty();
    for (relative, bytes) in passthrough {
        project.insert_passthrough((*relative).to_owned(), bytes.to_vec());
    }
    let root = dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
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
    let target = temp.path.join("outside").join("owned.txt");

    let (success, _stdout, stderr) =
        run(&["build", project.to_str().expect("utf8 path"), "vanilla"]);
    assert!(!success, "build into an outside folder must stop");
    assert_eq!(
        fs::read(&target).ok(),
        None,
        "nothing may be written outside the project without consent"
    );
    let outside = temp.path.join("outside");
    let shown = outside.to_string_lossy();
    assert!(
        stderr.contains(&*shown),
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
    assert_eq!(fs::read(&target).expect("written"), b"owned");
}

#[test]
fn build_refuses_git_folder_parts_and_writes_nothing() {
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
    assert!(!success, "build with a .git output part must fail");
    let all = format!("{stdout}\n{stderr}");
    assert!(
        all.contains("passthrough/server/.git/config"),
        "error names the project file:\n{all}"
    );
    assert!(
        tree(&project.join("build/out")).is_empty(),
        "nothing is written when one file is refused"
    );
}

#[test]
fn build_does_not_follow_output_links_outside_the_output_folder() {
    let temp = TempDir::new("output-link");
    let project = temp.path.join("project");
    create_project(&project, "build/out", &[("server/owned.txt", b"new")]);
    let outside = temp.path.join("outside");
    fs::create_dir_all(&outside).expect("outside dir");
    fs::write(outside.join("owned.txt"), b"old").expect("old file");
    let output = project.join("build/out");
    fs::create_dir_all(&output).expect("output dir");
    if !try_symlink_file(&outside.join("owned.txt"), &output.join("owned.txt")) {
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
        fs::read(outside.join("owned.txt")).expect("outside file"),
        b"old",
        "outside file is untouched"
    );
}
