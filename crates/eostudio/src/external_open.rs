//! Opening project files and folders with the operating system's default
//! application. The decision and command arguments are pure so they can be
//! tested without launching anything.

/// What the user asked to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenTarget {
    File,
    Folder,
}

/// The operating system whose command line convention is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenPlatform {
    Windows,
    MacOs,
    Linux,
}

impl OpenPlatform {
    pub(crate) fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }
}

/// Whether a project file is one of the project's own data types that may be
/// opened with the OS association. Anything else (for example a stray `.bat`
/// in a graphics folder from an untrusted project) is folder-only.
pub(crate) fn can_open_file(path: &str) -> bool {
    let normalized = path.replace('\\', "/").to_ascii_lowercase();
    if normalized.split('/').any(|part| part == "..") {
        return false;
    }
    let name = normalized.rsplit('/').next().unwrap_or(&normalized);
    let Some((_, extension)) = name.rsplit_once('.') else {
        return false;
    };
    match extension {
        "toml" | "oqf" | "eqf" | "png" => true,
        "txt" | "ini" | "edf" | "ehf" => {
            normalized.starts_with("client/") || normalized.contains("/client/")
        }
        _ => false,
    }
}

/// The program and arguments used to open `path`, never through a command
/// shell. Windows uses `explorer.exe` with backslash paths because `/` makes
/// it open the wrong folder.
pub(crate) fn open_command(
    path: &str,
    target: OpenTarget,
    platform: OpenPlatform,
) -> (String, Vec<String>) {
    let _ = target;
    match platform {
        OpenPlatform::Windows => ("explorer.exe".to_owned(), vec![path.replace('/', "\\")]),
        OpenPlatform::MacOs => ("open".to_owned(), vec![path.to_owned()]),
        OpenPlatform::Linux => ("xdg-open".to_owned(), vec![path.to_owned()]),
    }
}
