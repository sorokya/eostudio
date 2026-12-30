//! One checked place for build and export output.
//!
//! Relative output paths are validated before anything is written, and the
//! write goes through the [`Fs`] output methods so links in the output folder
//! that lead outside it are refused. Validation is pure and portable so the
//! wasm-clean core crates keep working without a filesystem.

use thiserror::Error;

use super::fs::{Fs, FsError};

/// Why a relative output path was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OutputPathError {
    #[error("the path is empty")]
    Empty,
    #[error("the path is absolute")]
    Absolute,
    #[error("the path contains a backslash")]
    Backslash,
    #[error("the path has an empty part")]
    EmptyPart,
    #[error("the path has a `.` or `..` part")]
    ParentPart,
    #[error("the path has a `.git` part, which is not allowed")]
    GitPart,
    #[error("the path contains a colon")]
    Colon,
    #[error("the path has a control character")]
    ControlCharacter,
    #[error("the path has the Windows device name `{0}`")]
    DeviceName(String),
}

/// One file to write below an output folder.
#[derive(Debug, Clone, Copy)]
pub struct OutputFile<'a> {
    /// Slash-separated path relative to the output folder.
    pub path: &'a str,
    pub bytes: &'a [u8],
    /// Project file that produced this output, when it has one. Messages name
    /// this instead of the output path.
    pub source: Option<&'a str>,
}

impl<'a> OutputFile<'a> {
    pub fn new(path: &'a str, bytes: &'a [u8]) -> Self {
        Self {
            path,
            bytes,
            source: None,
        }
    }

    pub fn with_source(path: &'a str, bytes: &'a [u8], source: &'a str) -> Self {
        Self {
            path,
            bytes,
            source: Some(source),
        }
    }

    /// The project-facing name used in messages.
    pub fn label(&self) -> &str {
        self.source.unwrap_or(self.path)
    }
}

/// A refused or failed output write.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OutputError {
    #[error("cannot write {file}: {reason}")]
    InvalidPath { file: String, reason: String },
    #[error("{message}")]
    InvalidFolder { folder: String, message: String },
    #[error("cannot write {file}: {message}")]
    Fs { file: String, message: String },
}

/// Whether any part of `path` is `.git` in a Windows or macOS spelling.
pub fn contains_git_part(path: &str) -> bool {
    path.split(['/', '\\'])
        .any(|part| !part.is_empty() && is_git_name(part))
}

/// Characters that Windows or macOS may ignore when comparing short names, or
/// that can hide parts of a name from a person reading it.
fn is_invisible_name_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{FEFF}'
    )
}

fn fold_name(part: &str) -> String {
    part.chars()
        .filter(|ch| !is_invisible_name_char(*ch))
        .collect::<String>()
        .trim_end_matches(['.', ' '])
        .to_ascii_lowercase()
}

pub(crate) fn is_git_name(part: &str) -> bool {
    // A colon starts a Windows alternate data stream; test the name before
    // it too so `.git::$DATA` is still recognized as `.git`.
    let base = part.split(':').next().unwrap_or(part);
    let folded = fold_name(base);
    if folded == ".git" || folded == "git~1" {
        return true;
    }
    // Windows short names for `.git` are `GIT~1`, `GIT~2` and so on.
    folded
        .strip_prefix("git~")
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

fn replace_superscript_digits(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '¹' => '1',
            '²' => '2',
            '³' => '3',
            other => other,
        })
        .collect()
}

fn is_device_name(part: &str) -> Option<String> {
    let trimmed = part.trim_end_matches(['.', ' ']);
    let base = trimmed
        .split('.')
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches([' ', '.']);
    let folded = replace_superscript_digits(
        &base
            .chars()
            .filter(|ch| !is_invisible_name_char(*ch))
            .collect::<String>()
            .to_ascii_lowercase(),
    );
    let reserved = matches!(
        folded.as_str(),
        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
    ) || ((folded.starts_with("com") || folded.starts_with("lpt"))
        && folded.len() == 4
        && folded.as_bytes()[3].is_ascii_digit());
    reserved.then(|| base.to_owned())
}

/// Validates a slash-separated relative output path.
pub fn validate_relative_path(path: &str) -> Result<(), OutputPathError> {
    if path.is_empty() {
        return Err(OutputPathError::Empty);
    }
    if path.starts_with('/') || path.starts_with('\\') {
        return Err(OutputPathError::Absolute);
    }
    if path.contains('\\') {
        return Err(OutputPathError::Backslash);
    }
    if path
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_alphabetic())
        && path.as_bytes().get(1) == Some(&b':')
    {
        return Err(OutputPathError::Absolute);
    }
    if path.chars().any(|ch| ch.is_control()) {
        return Err(OutputPathError::ControlCharacter);
    }
    for part in path.split('/') {
        if part.is_empty() {
            return Err(OutputPathError::EmptyPart);
        }
        if part == "." || part == ".." {
            return Err(OutputPathError::ParentPart);
        }
        if is_git_name(part) {
            return Err(OutputPathError::GitPart);
        }
        if part.contains(':') {
            return Err(OutputPathError::Colon);
        }
        if let Some(name) = is_device_name(part) {
            return Err(OutputPathError::DeviceName(name));
        }
    }
    Ok(())
}

/// Writes `files` below `output_folder` through `fs`.
///
/// Every relative path is checked first, then every link in the output folder
/// is checked, and only then is anything written. Returns how many files were
/// new or had different bytes from what was already there.
pub fn write_output_files(
    fs: &dyn Fs,
    output_folder: &str,
    files: &[OutputFile<'_>],
) -> Result<usize, OutputError> {
    let folder_message = "The output folder cannot be inside a .git folder. Choose another folder, for example build/vanilla.";
    if contains_git_part(output_folder) {
        return Err(OutputError::InvalidFolder {
            folder: output_folder.to_owned(),
            message: folder_message.to_owned(),
        });
    }
    fs.check_output_root(output_folder)
        .map_err(|error| OutputError::InvalidFolder {
            folder: output_folder.to_owned(),
            message: match error {
                FsError::Other { message, .. } => message,
                FsError::NotFound { .. } => folder_message.to_owned(),
            },
        })?;
    for file in files {
        if let Err(reason) = validate_relative_path(file.path) {
            return Err(OutputError::InvalidPath {
                file: file.label().to_owned(),
                reason: reason.to_string(),
            });
        }
    }
    for file in files {
        fs.check_output_path(output_folder, file.path)
            .map_err(|error| output_fs_error(file.label(), error))?;
    }
    fs.create_output_dir_all(output_folder, "")
        .map_err(|error| output_fs_error(output_folder, error))?;
    let mut changed = 0usize;
    for file in files {
        if let Some((parent, _)) = file.path.rsplit_once('/')
            && !parent.is_empty()
        {
            fs.create_output_dir_all(output_folder, parent)
                .map_err(|error| output_fs_error(file.label(), error))?;
        }
        let unchanged = matches!(
            fs.read_output(output_folder, file.path),
            Ok(existing) if existing == file.bytes
        );
        if !unchanged {
            changed += 1;
        }
        fs.write_output_bulk(output_folder, file.path, file.bytes)
            .map_err(|error| output_fs_error(file.label(), error))?;
    }
    Ok(changed)
}

fn output_fs_error(file: &str, error: FsError) -> OutputError {
    let message = match &error {
        FsError::NotFound { path } => format!("file not found: {path}"),
        FsError::Other { message, .. } => message.clone(),
    };
    OutputError::Fs {
        file: file.to_owned(),
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::MemoryFs;

    #[test]
    fn safe_relative_paths_pass() {
        for path in [
            "pub/dat001.eif",
            "server/plugins.txt",
            "migrations/id-mapping.json",
            "pictures/item-1.png",
            "file with spaces.txt",
            "gfx/gfx001/1.png",
        ] {
            assert_eq!(validate_relative_path(path), Ok(()), "{path}");
        }
    }

    #[test]
    fn dangerous_paths_are_refused() {
        assert_eq!(validate_relative_path(""), Err(OutputPathError::Empty));
        assert_eq!(
            validate_relative_path("/etc/passwd"),
            Err(OutputPathError::Absolute)
        );
        assert_eq!(
            validate_relative_path("C:/Windows/win.ini"),
            Err(OutputPathError::Absolute)
        );
        assert_eq!(
            validate_relative_path(r"C:\Windows\win.ini"),
            Err(OutputPathError::Backslash)
        );
        for path in [
            "../outside.txt",
            "server/../../outside.txt",
            "./file.txt",
            "server//file.txt",
            "server/",
        ] {
            assert!(validate_relative_path(path).is_err(), "{path}");
        }
        for path in [
            ".git/config",
            "server/.git/config",
            "server/.GIT/config",
            "server/.git./config",
            "server/.git /config",
            "server/.gi\u{200b}t/config",
            "server/GIT~1/config",
            "server/git~12/config",
            "server/.git::$DATA/config",
        ] {
            assert_eq!(
                validate_relative_path(path),
                Err(OutputPathError::GitPart),
                "{path}"
            );
        }
        for path in [
            "CON",
            "server/nul.txt",
            "server/COM1",
            "server/lpt9.log",
            "server/con .txt",
            "server/aux:stream",
        ] {
            let error = validate_relative_path(path).expect_err(path);
            assert!(
                matches!(
                    error,
                    OutputPathError::DeviceName(_) | OutputPathError::Colon
                ),
                "{path}: {error:?}"
            );
        }
        assert!(matches!(
            validate_relative_path("server/a\u{0007}b.txt"),
            Err(OutputPathError::ControlCharacter)
        ));
    }

    #[test]
    fn nothing_is_written_when_one_path_is_refused() {
        let fs = MemoryFs::new();
        let files = [
            OutputFile::new("good.txt", b"good"),
            OutputFile::with_source(
                "server/.git/config",
                b"bad",
                "passthrough/server/.git/config",
            ),
        ];
        let error = write_output_files(&fs, "out", &files).expect_err("refused");
        let text = error.to_string();
        assert!(text.contains("passthrough/server/.git/config"), "{text}");
        assert!(fs.snapshot().is_empty(), "no file may be written");
    }

    #[test]
    fn output_folder_with_git_part_is_refused_before_writing() {
        let fs = MemoryFs::new();
        for folder in [".git", "out/.git", "out/GIT~1", "out/.git::$DATA"] {
            let error = write_output_files(&fs, folder, &[OutputFile::new("a.txt", b"a")])
                .expect_err(folder);
            let text = error.to_string();
            assert!(
                text.contains("Choose another folder, for example build/vanilla."),
                "{folder}: {text}"
            );
            assert!(fs.snapshot().is_empty(), "{folder} wrote files");
        }
        assert!(contains_git_part("/tmp/out/.git"));
        assert!(!contains_git_part("/tmp/out/git"));
    }

    #[test]
    fn writes_sorted_files_and_counts_changes() {
        let fs = MemoryFs::new();
        let files = [
            OutputFile::new("a/one.txt", b"one"),
            OutputFile::new("two.txt", b"two"),
        ];
        assert_eq!(write_output_files(&fs, "out", &files), Ok(2));
        assert_eq!(fs.read("out/a/one.txt").unwrap(), b"one");
        assert_eq!(fs.read("out/two.txt").unwrap(), b"two");
        assert_eq!(write_output_files(&fs, "out", &files), Ok(0));
        let changed = [OutputFile::new("a/one.txt", b"changed")];
        assert_eq!(write_output_files(&fs, "out", &changed), Ok(1));
        assert_eq!(fs.read("out/a/one.txt").unwrap(), b"changed");
    }
}
