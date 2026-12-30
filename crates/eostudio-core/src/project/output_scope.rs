//! Resolves a target's output folder and classifies folders outside the
//! project, so the app and command line can ask for consent.

use std::path::{Path, PathBuf};

use super::native_fs::canonicalize_or_normalize;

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
    if is_absolute_path(output) {
        PathBuf::from(output)
    } else if project_root.is_empty() {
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

/// Returns `None` when `output` resolves inside `project_root` (or equals it),
/// otherwise the full resolved folder and how strongly to warn about it.
pub fn classify_output(project_root: &str, output: &str) -> Option<OutsideOutput> {
    let project = canonicalize_or_normalize(Path::new(project_root));
    let resolved = canonicalize_or_normalize(&resolve_output_folder(project_root, output));
    if same_or_inside(&project, &resolved) {
        return None;
    }
    Some(OutsideOutput {
        display: display_full_path(&resolved),
        kind: classify_kind(&resolved),
        path: resolved,
    })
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

        assert_eq!(classify_output(&root, "build/vanilla"), None);
        assert_eq!(classify_output(&root, "."), None);

        let outside = classify_output(&root, "../outside").expect("outside");
        assert_eq!(outside.kind, OutsideOutputKind::Ordinary);
        assert!(outside.display.ends_with("outside"), "{}", outside.display);

        let absolute = temp.join("absolute");
        let outside = classify_output(&root, &absolute.to_string_lossy()).expect("outside");
        assert_eq!(outside.kind, OutsideOutputKind::Ordinary);

        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn root_and_home_are_stronger() {
        assert_eq!(classify_kind(Path::new("/")), OutsideOutputKind::DriveRoot);
        if let Some(home) = home_folder() {
            assert_eq!(classify_kind(&home), OutsideOutputKind::Home);
        }
    }
}
