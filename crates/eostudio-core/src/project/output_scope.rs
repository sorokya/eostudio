//! Resolves a target's output folder, refuses folders the project itself uses
//! or that contain `.git`, and classifies folders outside the project so the
//! app and command line can ask for consent.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};

use super::Project;
use super::native_fs::canonicalize_or_normalize;
use super::output::contains_git_part;

/// Why an output folder outside the project needs a stronger warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutsideOutputKind {
    Ordinary,
    Home,
    DriveRoot,
    System,
    OtherPrograms,
}

/// An output folder outside the project folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutsideOutput {
    pub path: PathBuf,
    /// Full path in a form suitable for a dialog or message.
    pub display: String,
    pub kind: OutsideOutputKind,
}

/// Why an output folder can never be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFolderRefusal {
    GitPart,
    ProjectFolder,
    ProjectData,
    ParentOfProject,
}

impl OutputFolderRefusal {
    pub fn message(self) -> &'static str {
        match self {
            Self::GitPart => {
                "This folder is part of a Git folder. Choose another folder, for example build/vanilla."
            }
            Self::ProjectFolder => {
                "The output folder cannot be the project folder itself. Choose another folder, for example build/vanilla."
            }
            Self::ProjectData => {
                "The output folder cannot be one of the project's own folders. Choose another folder, for example build/vanilla."
            }
            Self::ParentOfProject => {
                "The output folder cannot be a parent of the project folder. Choose another folder, for example build/vanilla."
            }
        }
    }
}

impl fmt::Display for OutputFolderRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for OutputFolderRefusal {}

const PROTECTED_OUTPUT_DIRS: &[&str] = &[
    "schema",
    "maps",
    "quests",
    "gfx",
    "client",
    "passthrough",
    "gui",
    ".eostudio",
    ".git",
];

const PROTECTED_OUTPUT_FILES: &[&str] = &[
    "eostudio.toml",
    "ids.lock.toml",
    "formulas.toml",
    "music.toml",
];

/// Project folders and files that output must never be written into.
pub fn project_protected_paths(project: &Project) -> (Vec<String>, Vec<String>) {
    let mut dirs: BTreeSet<String> = PROTECTED_OUTPUT_DIRS
        .iter()
        .map(|dir| (*dir).to_owned())
        .collect();
    for schema in project.schemas.values() {
        let table = schema.table.trim_matches('/');
        if !table.is_empty() {
            dirs.insert(table.to_owned());
        }
    }
    let files = PROTECTED_OUTPUT_FILES
        .iter()
        .map(|file| (*file).to_owned())
        .collect();
    (dirs.into_iter().collect(), files)
}

fn trim_trailing_separators(path: &str) -> &str {
    let bytes = path.as_bytes();
    let mut end = path.len();
    while end > 0 && matches!(bytes[end - 1], b'/' | b'\\') {
        if end == 1 {
            break;
        }
        if end == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            break;
        }
        end -= 1;
    }
    &path[..end]
}

fn is_absolute_path(path: &str) -> bool {
    path.starts_with('/')
        || path.starts_with(r"\\")
        || (path.len() >= 2
            && path.as_bytes()[0].is_ascii_alphabetic()
            && path.as_bytes()[1] == b':'
            && (path.len() == 2 || path.as_bytes()[2] == b'\\' || path.as_bytes()[2] == b'/'))
}

/// Joins a project root and a target output setting.
pub fn resolve_output_folder(project_root: &str, output: &str) -> PathBuf {
    let output = trim_trailing_separators(output.trim());
    if is_absolute_path(output) || project_root.is_empty() {
        PathBuf::from(output)
    } else {
        Path::new(trim_trailing_separators(project_root)).join(output)
    }
}

/// Removes a Windows verbatim prefix for display.
pub fn display_full_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return rest.to_owned();
    }
    text.into_owned()
}

/// Stable key for the output folder in user settings.
pub fn output_folder_key(path: &Path) -> String {
    let text = display_full_path(path);
    if cfg!(windows) || text.contains('\\') {
        text.replace('/', "\\").to_lowercase()
    } else {
        text
    }
}

pub(crate) fn same_or_inside(root: &Path, path: &Path) -> bool {
    #[cfg(windows)]
    {
        let root = root.to_string_lossy().replace('/', "\\").to_lowercase();
        let path = path.to_string_lossy().replace('/', "\\").to_lowercase();
        let root = root.trim_end_matches('\\');
        path == root
            || path
                .strip_prefix(root)
                .is_some_and(|rest| rest.starts_with('\\'))
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}

fn fold_text(text: &str) -> String {
    if cfg!(any(windows, target_os = "macos")) {
        text.to_lowercase()
    } else {
        text.to_owned()
    }
}

fn path_key(path: &Path) -> String {
    let mut text = fold_text(&display_full_path(path).replace('\\', "/"));
    while text.len() > 1 && text.ends_with('/') {
        text.pop();
    }
    text
}

fn relative_below(root: &Path, path: &Path) -> Option<String> {
    let root = path_key(root);
    let path = path_key(path);
    if path == root {
        return Some(String::new());
    }
    let prefix = if root.ends_with('/') {
        root
    } else {
        format!("{root}/")
    };
    path.strip_prefix(&prefix).map(str::to_owned)
}

fn home_folder() -> Option<PathBuf> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE")
        .filter(|value| !value.is_empty())
        .or_else(|| std::env::var_os("HOME").filter(|value| !value.is_empty()));
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty());
    home.map(|path| canonicalize_or_normalize(Path::new(&path)))
}

fn program_settings_roots(home: Option<&Path>) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(home) = home {
        roots.push(home.join("Library"));
        roots.push(home.join("AppData"));
        roots.push(home.join("Library").join("LaunchAgents"));
        roots.push(home.join(".config").join("autostart"));
    }
    #[cfg(windows)]
    {
        for variable in ["APPDATA", "LOCALAPPDATA"] {
            if let Some(value) = std::env::var_os(variable).filter(|value| !value.is_empty()) {
                let root = canonicalize_or_normalize(Path::new(&value));
                roots.push(
                    root.join("Microsoft")
                        .join("Windows")
                        .join("Start Menu")
                        .join("Programs")
                        .join("Startup"),
                );
                if variable == "APPDATA" {
                    roots.push(root);
                }
            }
        }
        if let Some(value) = std::env::var_os("ProgramData").filter(|value| !value.is_empty()) {
            let root = canonicalize_or_normalize(Path::new(&value));
            roots.push(
                root.join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs")
                    .join("Startup"),
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        for path in ["/Library/LaunchAgents", "/Library/LaunchDaemons"] {
            roots.push(canonicalize_or_normalize(Path::new(path)));
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        roots.push(canonicalize_or_normalize(Path::new("/etc/xdg/autostart")));
    }
    roots
}

fn system_folders() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        for variable in [
            "SystemRoot",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramData",
        ] {
            if let Some(value) = std::env::var_os(variable).filter(|value| !value.is_empty()) {
                folders.push(canonicalize_or_normalize(Path::new(&value)));
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        for path in [
            "/System",
            "/Library",
            "/Applications",
            "/usr",
            "/bin",
            "/sbin",
            "/etc",
            "/private/etc",
        ] {
            folders.push(canonicalize_or_normalize(Path::new(path)));
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for path in [
            "/bin", "/boot", "/dev", "/etc", "/lib", "/lib32", "/lib64", "/proc", "/root", "/run",
            "/sbin", "/sys", "/usr", "/var",
        ] {
            folders.push(canonicalize_or_normalize(Path::new(path)));
        }
    }
    folders
}

fn hidden_below_home(home: &Path, path: &Path) -> bool {
    let Some(relative) = relative_below(home, path) else {
        return false;
    };
    if relative.is_empty() {
        return false;
    }
    relative
        .split('/')
        .any(|part| part.starts_with('.') && part.len() > 1)
        || relative
            .split('/')
            .next()
            .is_some_and(|part| part.eq_ignore_ascii_case("Library"))
        || relative
            .split('/')
            .any(|part| part.eq_ignore_ascii_case("AppData"))
}

fn classify_kind_parts(
    path: &Path,
    home: Option<&Path>,
    system: &[PathBuf],
    program_roots: &[PathBuf],
) -> OutsideOutputKind {
    if let Some(home) = home
        && path == home
    {
        return OutsideOutputKind::Home;
    }
    if path.parent().is_none() {
        return OutsideOutputKind::DriveRoot;
    }
    if home.is_some_and(|home| hidden_below_home(home, path))
        || program_roots.iter().any(|root| same_or_inside(root, path))
    {
        return OutsideOutputKind::OtherPrograms;
    }
    if system.iter().any(|folder| same_or_inside(folder, path)) {
        return OutsideOutputKind::System;
    }
    OutsideOutputKind::Ordinary
}

fn classify_kind(path: &Path) -> OutsideOutputKind {
    let home = home_folder();
    let system = system_folders();
    let program_roots = program_settings_roots(home.as_deref());
    classify_kind_parts(path, home.as_deref(), &system, &program_roots)
}

/// Checks a resolved output folder, refusing `.git` parts, the project folder
/// itself, project data folders and files, and parents of the project.
pub fn check_output_target(
    project_root: &str,
    output: &str,
    protected_dirs: &[String],
    protected_files: &[String],
) -> Result<Option<OutsideOutput>, OutputFolderRefusal> {
    let raw = resolve_output_folder(project_root, output);
    if contains_git_part(output) || contains_git_part(&display_full_path(&raw)) {
        return Err(OutputFolderRefusal::GitPart);
    }
    let project = canonicalize_or_normalize(Path::new(project_root));
    let resolved = canonicalize_or_normalize(&raw);
    if contains_git_part(&display_full_path(&resolved)) {
        return Err(OutputFolderRefusal::GitPart);
    }
    if let Some(relative) = relative_below(&project, &resolved) {
        if relative.is_empty() {
            return Err(OutputFolderRefusal::ProjectFolder);
        }
        for file in protected_files {
            if relative == fold_text(file) {
                return Err(OutputFolderRefusal::ProjectData);
            }
        }
        for dir in protected_dirs {
            let dir = fold_text(dir);
            if !dir.is_empty() && (relative == dir || relative.starts_with(&format!("{dir}/"))) {
                return Err(OutputFolderRefusal::ProjectData);
            }
        }
        return Ok(None);
    }
    if relative_below(&resolved, &project).is_some() {
        return Err(OutputFolderRefusal::ParentOfProject);
    }
    Ok(Some(OutsideOutput {
        display: display_full_path(&resolved),
        kind: classify_kind(&resolved),
        path: resolved,
    }))
}

/// Like [`check_output_target`], using the protected folders and files of an
/// open project (including every schema table folder).
pub fn check_project_output(
    project: &Project,
    project_root: &str,
    output: &str,
) -> Result<Option<OutsideOutput>, OutputFolderRefusal> {
    let (dirs, files) = project_protected_paths(project);
    check_output_target(project_root, output, &dirs, &files)
}

/// Backwards-compatible outside classification without a project's protected
/// folders.
pub fn classify_output(project_root: &str, output: &str) -> Option<OutsideOutput> {
    check_output_target(project_root, output, &[], &[])
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_and_outside_relative_outputs_are_classified() {
        let temp =
            std::env::temp_dir().join(format!("eostudio-output-scope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(temp.join("project")).expect("temp project");
        let project = temp.join("project");
        let root = project.to_string_lossy().into_owned();

        assert!(
            check_output_target(&root, "build/vanilla", &[], &[])
                .unwrap()
                .is_none()
        );

        let outside = check_output_target(&root, "../outside", &[], &[])
            .unwrap()
            .expect("outside");
        assert!(outside.display.ends_with("outside"), "{}", outside.display);

        let absolute = temp.join("absolute");
        let outside = check_output_target(&root, &absolute.to_string_lossy(), &[], &[])
            .unwrap()
            .expect("outside");
        assert!(outside.display.ends_with("absolute"), "{}", outside.display);

        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn git_output_folders_are_refused() {
        let temp = std::env::temp_dir().join(format!("eostudio-output-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(temp.join("project")).expect("temp project");
        let project = temp.join("project");
        let root = project.to_string_lossy().into_owned();

        for bad in [
            ".git",
            "out/.git",
            "out/GIT~1",
            "out/.git::$DATA",
            "../outside/.git",
        ] {
            assert_eq!(
                check_output_target(&root, bad, &[], &[]),
                Err(OutputFolderRefusal::GitPart),
                "{bad}"
            );
        }
        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn project_folders_files_and_parents_are_refused() {
        let temp =
            std::env::temp_dir().join(format!("eostudio-output-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(temp.join("project")).expect("temp project");
        let project = temp.join("project");
        let root = project.to_string_lossy().into_owned();

        assert_eq!(
            check_output_target(&root, ".", &[], &[]),
            Err(OutputFolderRefusal::ProjectFolder)
        );
        assert_eq!(
            check_output_target(&root, "..", &[], &[]),
            Err(OutputFolderRefusal::ParentOfProject)
        );
        assert_eq!(
            check_output_target(&root, "schema", &["schema".to_owned()], &[]),
            Err(OutputFolderRefusal::ProjectData)
        );
        assert_eq!(
            check_output_target(&root, "items/out", &["items".to_owned()], &[]),
            Err(OutputFolderRefusal::ProjectData)
        );
        assert_eq!(
            check_output_target(&root, "eostudio.toml", &[], &["eostudio.toml".to_owned()]),
            Err(OutputFolderRefusal::ProjectData)
        );

        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn root_home_and_program_settings_folders_are_stronger() {
        assert_eq!(classify_kind(Path::new("/")), OutsideOutputKind::DriveRoot);
        let home = Path::new("/home/example");
        assert_eq!(
            classify_kind_parts(home, Some(home), &[], &[]),
            OutsideOutputKind::Home
        );
        for path in [
            "/home/example/.config",
            "/home/example/.ssh",
            "/home/example/project/.hidden",
            "/home/example/Library",
            "/home/example/AppData/Local",
        ] {
            assert_eq!(
                classify_kind_parts(Path::new(path), Some(home), &[], &[]),
                OutsideOutputKind::OtherPrograms,
                "{path}"
            );
        }
        assert_eq!(
            classify_kind_parts(Path::new("/home/example/server"), Some(home), &[], &[]),
            OutsideOutputKind::Ordinary
        );
        let startup = [PathBuf::from("/home/example/.config/autostart")];
        assert_eq!(
            classify_kind_parts(
                Path::new("/home/example/.config/autostart"),
                Some(home),
                &[],
                &startup
            ),
            OutsideOutputKind::OtherPrograms
        );
    }

    #[test]
    fn refusal_messages_name_the_way_out() {
        for refusal in [
            OutputFolderRefusal::GitPart,
            OutputFolderRefusal::ProjectFolder,
            OutputFolderRefusal::ProjectData,
            OutputFolderRefusal::ParentOfProject,
        ] {
            assert!(
                refusal
                    .message()
                    .contains("Choose another folder, for example build/vanilla."),
                "{}",
                refusal.message()
            );
        }
    }
}
