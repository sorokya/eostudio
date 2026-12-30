//! Resolves a target's output folder, refuses folders that contain `.git`, and
//! classifies folders outside the project so the app and command line can ask
//! for consent.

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
}

impl OutputFolderRefusal {
    pub fn message(self) -> &'static str {
        match self {
            Self::GitPart => {
                "This folder is part of a Git folder. Choose another folder, for example build/vanilla."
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

fn home_folder() -> Option<PathBuf> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE")
        .filter(|value| !value.is_empty())
        .or_else(|| std::env::var_os("HOME").filter(|value| !value.is_empty()));
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty());
    home.map(|path| canonicalize_or_normalize(Path::new(&path)))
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

fn classify_kind(path: &Path) -> OutsideOutputKind {
    if let Some(home) = home_folder()
        && path == home
    {
        return OutsideOutputKind::Home;
    }
    if path.parent().is_none() {
        return OutsideOutputKind::DriveRoot;
    }
    if system_folders()
        .iter()
        .any(|folder| same_or_inside(folder, path))
    {
        return OutsideOutputKind::System;
    }
    OutsideOutputKind::Ordinary
}

/// Checks an output folder, refusing `.git` parts.
pub fn check_output_target(
    project_root: &str,
    output: &str,
    _protected_dirs: &[String],
    _protected_files: &[String],
) -> Result<Option<OutsideOutput>, OutputFolderRefusal> {
    let raw = resolve_output_folder(project_root, output);
    if contains_git_part(output) || contains_git_part(&display_full_path(&raw)) {
        return Err(OutputFolderRefusal::GitPart);
    }
    let resolved = canonicalize_or_normalize(&raw);
    if contains_git_part(&display_full_path(&resolved)) {
        return Err(OutputFolderRefusal::GitPart);
    }
    let project = canonicalize_or_normalize(Path::new(project_root));
    if same_or_inside(&project, &resolved) {
        return Ok(None);
    }
    Ok(Some(OutsideOutput {
        display: display_full_path(&resolved),
        kind: classify_kind(&resolved),
        path: resolved,
    }))
}

/// Like [`check_output_target`], checking the output of an open project.
pub fn check_project_output(
    _project: &Project,
    project_root: &str,
    output: &str,
) -> Result<Option<OutsideOutput>, OutputFolderRefusal> {
    check_output_target(project_root, output, &[], &[])
}

/// Backwards-compatible outside classification.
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
    fn refusal_messages_name_the_way_out() {
        assert!(
            OutputFolderRefusal::GitPart
                .message()
                .contains("Choose another folder, for example build/vanilla.")
        );
    }

    #[test]
    fn root_and_home_are_stronger() {
        assert_eq!(classify_kind(Path::new("/")), OutsideOutputKind::DriveRoot);
        if let Some(home) = home_folder() {
            assert_eq!(classify_kind(&home), OutsideOutputKind::Home);
        }
    }
}
