//! The one place that maps schema tables and layouts to project data files.
//!
//! Built-in tables keep their historical file names when a layout omits the
//! new `file`/`split`/`builds` keys, so projects made before 0.2.0 keep opening
//! and exporting unchanged. Custom tables describe their files directly in
//! the schema (`file = "pub/dpt001.epf"`, optional `split`, optional `builds`).

use std::collections::BTreeSet;
use std::ops::Range;

use super::error::{SchemaError, location};
use super::model::{BuildKind, Layout, Schema};

/// Names of the application's icons usable in a schema's `icon` key.
///
/// These are the snake-case names of `eostudio::icons::Icon` variants.
pub const ICON_NAMES: &[&str] = &[
    "new",
    "open",
    "save",
    "save_all",
    "undo",
    "redo",
    "cut",
    "copy",
    "paste",
    "delete",
    "find",
    "build",
    "options",
    "import",
    "export",
    "git_commit",
    "git_pull",
    "git_push",
    "git_fetch",
    "git_branch",
    "git_switch",
    "git_history",
    "git_init",
    "help",
    "about",
    "brush",
    "eraser",
    "fill",
    "eye_dropper",
    "select",
    "brush_shape",
    "grid",
    "specs",
    "animate",
    "overlays",
    "zoom_in",
    "zoom_out",
    "zoom_actual",
    "back",
    "forward",
    "eye",
    "eye_hidden",
    "error",
    "warning",
    "info",
    "items",
    "npcs",
    "spells",
    "classes",
    "shops",
    "inns",
    "skill_masters",
    "drops",
    "talk",
    "maps",
    "quests",
    "graphics",
    "strings",
    "help_pages",
    "schemas",
    "formulas",
    "default",
    "drop_arrow",
    "pencil",
    "line",
    "rectangle",
    "rectangle_filled",
    "flip_horizontal",
    "flip_vertical",
    "fit",
    "layer_add",
    "layer_up",
    "layer_down",
    "layer_merge_down",
    "rename",
    "move",
    "walkability",
    "interface",
    "duplicate",
    "align_left",
    "align_center",
    "align_right",
    "align_top",
    "align_middle",
    "align_bottom",
    "same_width",
    "same_height",
    "same_size",
    "space_across",
    "space_down",
    "bring_front",
    "send_back",
    "arena",
];

/// Project folder and file names a record table may not use.
pub const RESERVED_TABLE_NAMES: &[&str] = &[
    "schema",
    "maps",
    "quests",
    "gfx",
    "client",
    "passthrough",
    "gui",
    "strings",
    "formulas",
    ".eostudio",
    "eostudio",
    "ids",
];

/// Whether `table` clashes with a built-in project folder.
pub fn is_reserved_table_name(table: &str) -> bool {
    // `maps` is itself a built-in schema table (its records live in maps/).
    if table == "maps" {
        return false;
    }
    RESERVED_TABLE_NAMES
        .iter()
        .any(|name| name.eq_ignore_ascii_case(table))
}

/// A legacy built-in file mapping for one table and layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegacyFile {
    pub file: &'static str,
    pub split: Option<u32>,
    pub builds: &'static [BuildKind],
}

const ALL_BUILDS: &[BuildKind] = &[
    BuildKind::Server,
    BuildKind::Client,
    BuildKind::Eoserv,
    BuildKind::Deep,
    BuildKind::Reoserv,
];
const SERVER_BUILD: &[BuildKind] = &[BuildKind::Server, BuildKind::Reoserv];
const DEEP_BUILD: &[BuildKind] = &[BuildKind::Deep];
const ORIGINAL_AND_DEEP_BUILD: &[BuildKind] = &[BuildKind::Server, BuildKind::Deep];

/// The historical file name, split size and builds of a built-in table layout.
pub fn legacy_file(table: &str, layout: &str) -> Option<LegacyFile> {
    let info = match (table, layout) {
        ("items", "vanilla") => ("pub/dat001.eif", Some(900), ALL_BUILDS),
        ("npcs", "vanilla") => ("pub/dtn001.enf", Some(900), ALL_BUILDS),
        ("spells", "vanilla") => ("pub/dsl001.esf", Some(900), ALL_BUILDS),
        ("classes", "vanilla") => ("pub/dat001.ecf", Some(250), ALL_BUILDS),
        ("shops", "vanilla") => ("pub/dts001.esf", None, SERVER_BUILD),
        ("skill_masters", "vanilla") => ("pub/dsm001.emf", None, SERVER_BUILD),
        ("drops", "vanilla") => ("pub/dtd001.edf", None, SERVER_BUILD),
        ("inns", "vanilla") => ("pub/din001.eid", None, SERVER_BUILD),
        ("talk", "vanilla") => ("pub/ttd001.etf", None, SERVER_BUILD),
        ("arenas", "vanilla") => ("pub/dta001.eaf", None, ORIGINAL_AND_DEEP_BUILD),
        ("shops", "deep") => ("pub/serv_shops.epf", None, DEEP_BUILD),
        ("skill_masters", "deep") => ("pub/serv_trainers.epf", None, DEEP_BUILD),
        ("drops", "deep") => ("pub/serv_drops.epf", None, DEEP_BUILD),
        ("inns", "deep") => ("pub/serv_inns.epf", None, DEEP_BUILD),
        ("talk", "deep") => ("pub/serv_chats.epf", None, DEEP_BUILD),
        _ => return None,
    };
    Some(LegacyFile {
        file: info.0,
        split: info.1,
        builds: info.2,
    })
}

/// All legacy file entries for the built-in tables (in a stable order).
pub fn legacy_files() -> Vec<FileEntry> {
    let mut out = Vec::new();
    for table in super::presets::TABLE_NAMES {
        for layout in ["vanilla", "deep"] {
            if let Some(legacy) = legacy_file(table, layout) {
                out.push(FileEntry {
                    table: (*table).to_owned(),
                    layout: layout.to_owned(),
                    file: legacy.file.to_owned(),
                    file_lower: legacy.file.to_ascii_lowercase(),
                    split: legacy.split,
                    builds: legacy.builds.to_vec(),
                });
            }
        }
    }
    out
}

/// Whether `ch` is an invisible format character (zero-width and direction
/// controls that Windows and macOS ignore when comparing names).
fn is_invisible_format(ch: char) -> bool {
    matches!(
        ch,
        '\u{00AD}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061C}'
            | '\u{06DD}'
            | '\u{070F}'
            | '\u{0890}'..='\u{0891}'
            | '\u{08E2}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{110BD}'
            | '\u{110CD}'
            | '\u{13430}'..='\u{1343F}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0001}'
            | '\u{E0020}'..='\u{E007F}'
    )
}

/// Whether `ch` is printable text allowed in a project file or folder name.
fn is_printable_name_char(ch: char) -> bool {
    if ch.is_control() || is_invisible_format(ch) {
        return false;
    }
    // Unicode line/paragraph separators and private-use code points are not
    // visible file name text.
    if matches!(ch, '\u{2028}' | '\u{2029}' | '\u{FDD0}'..='\u{FDEF}') {
        return false;
    }
    if matches!(ch, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{FFFFD}' | '\u{100000}'..='\u{10FFFD}')
    {
        return false;
    }
    // Noncharacters at the end of each plane.
    let code = ch as u32;
    (code & 0xFFFF) < 0xFFFE
}

/// Whether a path part is `.git` in a spelling Windows or macOS treat as the
/// same: letter case, invisible characters, trailing dots/spaces and the
/// Windows 8.3 short name `GIT~1`.
fn is_git_path_part(segment: &str) -> bool {
    let cleaned: String = segment
        .chars()
        .filter(|ch| !is_invisible_format(*ch))
        .flat_map(char::to_lowercase)
        .collect();
    let trimmed = cleaned.trim_end_matches(['.', ' ']);
    if trimmed == ".git" || trimmed == ".git~1" {
        return true;
    }
    let stem = trimmed.split('.').next().unwrap_or(trimmed);
    if let Some(rest) = stem.strip_prefix("git~") {
        return !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit());
    }
    false
}

/// Whether `name` is a Windows device name (`CON`, `NUL`, `COM1`, ...).
pub(crate) fn is_windows_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit())
}

/// Normalises and validates a project-relative data file path.
pub fn validate_file_path(path: &str) -> Result<String, String> {
    if path.trim().is_empty() {
        return Err("the file name is empty".to_owned());
    }
    let normalized = path.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err("absolute paths are not allowed".to_owned());
    }
    if normalized.len() >= 2
        && normalized.as_bytes()[0].is_ascii_alphabetic()
        && normalized.as_bytes()[1] == b':'
    {
        return Err("drive paths are not allowed".to_owned());
    }
    if normalized.contains(':') {
        return Err("drive paths are not allowed".to_owned());
    }
    if normalized.ends_with('/') {
        return Err("the path names a folder, not a file".to_owned());
    }
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err("the path may not contain `.` or `..` parts".to_owned());
        }
        if segment.chars().any(|ch| !is_printable_name_char(ch)) {
            return Err("the path contains characters outside printable text".to_owned());
        }
        if is_git_path_part(segment) {
            return Err(format!(
                "`{segment}` is the `.git` folder in another spelling and cannot be used"
            ));
        }
        if segment.starts_with('.') {
            return Err("file and folder names may not start with a dot".to_owned());
        }
        if segment.ends_with('.') || segment.ends_with(' ') {
            return Err("file and folder names may not end with a dot or space".to_owned());
        }
        if segment
            .chars()
            .any(|ch| matches!(ch, '<' | '>' | '"' | '|' | '?' | '*'))
        {
            return Err("the path contains characters Windows does not allow".to_owned());
        }
        if is_windows_device_name(segment) {
            return Err(format!(
                "`{segment}` is a Windows device name and cannot be used as a file"
            ));
        }
    }
    Ok(normalized)
}

/// Largest allowed table name length.
pub const MAX_TABLE_NAME_LEN: usize = 64;

/// Validates a table name, which also becomes the table's project folder.
///
/// Only `[a-z][a-z0-9_]*`, at most 64 characters, and never a Windows device
/// name.
pub fn validate_table_name(name: &str) -> Result<(), String> {
    if name.chars().count() > MAX_TABLE_NAME_LEN {
        return Err(format!(
            "table names are at most {MAX_TABLE_NAME_LEN} characters"
        ));
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err("the table name is empty".to_owned());
    };
    if !first.is_ascii_lowercase() {
        return Err(
            "table names must start with a lowercase letter and use only lowercase letters, numbers and underscores"
                .to_owned(),
        );
    }
    if !chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_') {
        return Err(
            "table names must start with a lowercase letter and use only lowercase letters, numbers and underscores"
                .to_owned(),
        );
    }
    if is_windows_device_name(name) {
        return Err(format!("`{name}` is a Windows device name"));
    }
    Ok(())
}

/// The table stem a schema file name stands for (`schema/pets.toml` -> `pets`).
pub fn schema_file_stem(file: &str) -> Option<&str> {
    let name = file.rsplit(['/', '\\']).next()?;
    let stem = name.strip_suffix(".toml").unwrap_or(name);
    (!stem.is_empty()).then_some(stem)
}

/// Why `file` clashes with a built-in data file, if it does.
pub fn built_in_file_clash(table: &str, file: &str) -> Option<String> {
    let normalized = file.replace('\\', "/");
    let lower = normalized.to_ascii_lowercase();
    if lower.starts_with("maps/") {
        return Some("map files".to_owned());
    }
    if lower.starts_with("quests/") {
        return Some("quest files".to_owned());
    }
    if lower.starts_with("gfx/") || lower.starts_with("data/") || lower.starts_with("client/") {
        return Some("built-in client files".to_owned());
    }
    if matches!(
        lower.as_str(),
        "shops.ini"
            | "skills.ini"
            | "drops.ini"
            | "home.ini"
            | "speech.ini"
            | "formulas.ini"
            | "config/setup.ini"
            | "arenas.ini"
            | "config/arenas.ron"
            | "config/arenas.local.ron"
            | "arenas.toml"
            | "config/arenas.toml"
    ) {
        return Some("a built-in data file".to_owned());
    }
    if lower == "pub/dta001.eaf" && table != "arenas" {
        return Some("the built-in `arenas` file".to_owned());
    }
    if matches!(lower.as_str(), "eostudio.toml" | "ids.lock.toml") {
        return Some("a built-in project file".to_owned());
    }
    for entry in legacy_files() {
        if entry.table != table && entry.matches_path(&normalized).is_some() {
            return Some(format!("the built-in `{}` file", entry.table));
        }
    }
    None
}

fn split_file_base(file: &str) -> Option<(String, usize, u32, String)> {
    // `dir/dpt001.epf` -> prefix `dir/dpt`, width 3, number 1, suffix `.epf`
    let (dir, name) = match file.rsplit_once('/') {
        Some((dir, name)) => (format!("{dir}/"), name.to_owned()),
        None => (String::new(), file.to_owned()),
    };
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) => (stem.to_owned(), format!(".{ext}")),
        None => (name.clone(), String::new()),
    };
    let digits_len = stem
        .bytes()
        .rev()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if digits_len == 0 {
        return None;
    }
    let prefix_len = stem.len() - digits_len;
    let prefix = format!("{dir}{}", &stem[..prefix_len]);
    let digits = &stem[prefix_len..];
    let number = digits.parse::<u32>().ok()?;
    Some((prefix, digits.len(), number, ext))
}

/// The path of `part` (1-based) of a file family.
pub fn part_path(base: &str, part: u32) -> String {
    if part <= 1 {
        return base.to_owned();
    }
    if let Some((prefix, width, number, ext)) = split_file_base(base) {
        let next = number.saturating_add(part - 1);
        return format!("{prefix}{next:0width$}{ext}");
    }
    // No number in the source name: keep the base for part 1 and add a
    // three-digit part number before the extension for later parts.
    match base.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem}{part:03}.{ext}"),
        None => format!("{base}{part:03}"),
    }
}

/// One table layout's resolved data file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub table: String,
    pub layout: String,
    pub file: String,
    /// `file` with `/` separators in ASCII lower case, for path matching.
    file_lower: String,
    pub split: Option<u32>,
    pub builds: Vec<BuildKind>,
}

impl FileEntry {
    /// The path of a 1-based part of this file.
    pub fn part_path(&self, part: u32) -> String {
        part_path(&self.file, part)
    }

    /// Matches `path` (case-insensitively) against this entry or one of its
    /// split parts, returning the 1-based part number.
    pub fn matches_path(&self, path: &str) -> Option<u32> {
        let lower = path.replace('\\', "/").to_ascii_lowercase();
        self.matches_path_lower(&lower)
    }

    /// Like [`Self::matches_path`] for a path already using `/` separators and
    /// ASCII lower case.
    pub fn matches_path_lower(&self, lower: &str) -> Option<u32> {
        let base = self.file_lower.as_str();
        if self.split.is_none() {
            return (lower == base).then_some(1);
        }
        if lower == base {
            return Some(1);
        }
        if let Some((prefix, _width, _number, ext)) = split_file_base(base) {
            let rest = lower.strip_prefix(&prefix)?;
            let digits = rest.strip_suffix(&ext)?;
            if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            let part = digits.parse::<u32>().ok()?;
            return (part >= 1).then_some(part);
        }
        // Unnumbered split family: base is part 1 and later parts end in three
        // digits before the extension.
        let (stem, ext) = match base.rsplit_once('.') {
            Some((stem, ext)) => (stem, format!(".{ext}")),
            None => (base, String::new()),
        };
        let rest = lower.strip_prefix(stem)?.strip_suffix(&ext)?;
        if rest.len() == 3 && rest.bytes().all(|byte| byte.is_ascii_digit()) {
            let part = rest.parse::<u32>().ok()?;
            return (part >= 1).then_some(part);
        }
        None
    }
}

/// One match from [`FileMap::classify`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMatch {
    pub table: String,
    pub layout: String,
    pub part: u32,
    /// The project-relative path this file maps to (the table's base path for
    /// part 1 and the numbered sibling for later parts).
    pub path: String,
    pub entry: FileEntry,
}

/// All resolved table files of a project or preset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileMap {
    entries: Vec<FileEntry>,
}

impl FileMap {
    /// Builds the map from schemas in the given order.
    pub fn from_schemas<'a>(schemas: impl IntoIterator<Item = &'a Schema>) -> Self {
        let mut entries = Vec::new();
        for schema in schemas {
            for (layout_name, layout) in &schema.layouts {
                if layout.kind != super::model::LayoutKind::Records {
                    continue;
                }
                if let Some(entry) = file_entry_for_layout(schema, layout_name, layout) {
                    entries.push(entry);
                }
            }
        }
        Self { entries }
    }

    /// Builds the map from a project's own schemas.
    pub fn for_project(project: &crate::project::Project) -> Self {
        Self::from_schemas(project.schemas.values())
    }

    /// Builds the map from a built-in preset.
    pub fn for_preset(preset: &str) -> Self {
        let schemas = super::presets::load(preset);
        Self::from_schemas(schemas.iter())
    }

    pub fn entries(&self) -> &[FileEntry] {
        &self.entries
    }

    /// Classifies `path` to the table and layout that own it (any build).
    pub fn classify(&self, path: &str) -> Option<FileMatch> {
        let lower = path.replace('\\', "/").to_ascii_lowercase();
        self.entries.iter().find_map(|entry| {
            entry.matches_path_lower(&lower).map(|part| FileMatch {
                table: entry.table.clone(),
                layout: entry.layout.clone(),
                part,
                path: entry.part_path(part),
                entry: entry.clone(),
            })
        })
    }

    /// Classifies `path` among entries that belong to `build`.
    pub fn classify_for_build(&self, path: &str, build: BuildKind) -> Option<FileMatch> {
        let lower = path.replace('\\', "/").to_ascii_lowercase();
        self.classify_lower_for_build(&lower, build)
    }

    fn classify_lower_for_build(&self, lower: &str, build: BuildKind) -> Option<FileMatch> {
        self.entries
            .iter()
            .filter(|entry| entry.builds.contains(&build))
            .find_map(|entry| {
                entry.matches_path_lower(lower).map(|part| FileMatch {
                    table: entry.table.clone(),
                    layout: entry.layout.clone(),
                    part,
                    path: entry.part_path(part),
                    entry: entry.clone(),
                })
            })
    }

    /// Like [`Self::classify_for_build`], also accepting a bare root file
    /// name for a `pub/...` entry (the CLI's documented root-or-pub rule).
    pub fn classify_for_build_or_root(&self, path: &str, build: BuildKind) -> Option<FileMatch> {
        let lower = path.replace('\\', "/").to_ascii_lowercase();
        if let Some(matched) = self.classify_lower_for_build(&lower, build) {
            return Some(matched);
        }
        if !lower.contains('/') {
            return self.classify_lower_for_build(&format!("pub/{lower}"), build);
        }
        None
    }

    /// The file entry a build uses for `table`, preferring the layout meant
    /// for that build when more than one is eligible.
    pub fn entry_for(&self, table: &str, build: BuildKind) -> Option<&FileEntry> {
        let candidates: Vec<&FileEntry> = self
            .entries
            .iter()
            .filter(|entry| entry.table == table && entry.builds.contains(&build))
            .collect();
        let preferred = if build == BuildKind::Deep {
            "deep"
        } else {
            "vanilla"
        };
        candidates
            .iter()
            .copied()
            .find(|entry| entry.layout == preferred)
            .or_else(|| candidates.first().copied())
    }

    /// All entries for one table.
    pub fn entries_for_table<'a>(&'a self, table: &'a str) -> impl Iterator<Item = &'a FileEntry> {
        self.entries
            .iter()
            .filter(move |entry| entry.table == table)
    }
}

/// Resolves the builds of a layout (explicit, built-in legacy or all for an
/// explicit custom file).
pub fn resolved_builds(schema: &Schema, layout_name: &str, layout: &Layout) -> Vec<BuildKind> {
    if let Some(builds) = &layout.builds {
        return builds.clone();
    }
    if let Some(legacy) = legacy_file(&schema.table, layout_name) {
        return legacy.builds.to_vec();
    }
    if layout.file.is_some() {
        if layout_name == "deep" {
            return vec![BuildKind::Deep];
        }
        return BuildKind::ALL.to_vec();
    }
    Vec::new()
}

/// Resolves one layout to its file entry, if it has a file.
pub fn file_entry_for_layout(
    schema: &Schema,
    layout_name: &str,
    layout: &Layout,
) -> Option<FileEntry> {
    let file = match &layout.file {
        Some(file) => file.clone(),
        None => legacy_file(&schema.table, layout_name)?.file.to_owned(),
    };
    let split = layout
        .split
        .or_else(|| legacy_file(&schema.table, layout_name).and_then(|legacy| legacy.split));
    let file_lower = file.replace('\\', "/").to_ascii_lowercase();
    Some(FileEntry {
        table: schema.table.clone(),
        layout: layout_name.to_owned(),
        file,
        file_lower,
        split,
        builds: resolved_builds(schema, layout_name, layout),
    })
}

/// The layout a build uses for a record table: `deep` for the Deep build when
/// present and eligible, otherwise `vanilla` or the first eligible layout.
pub fn layout_for_build(schema: &Schema, build: BuildKind) -> Option<(&str, &Layout)> {
    let eligible: Vec<(&str, &Layout)> = schema
        .layouts
        .iter()
        .filter(|(name, layout)| {
            layout.kind == super::model::LayoutKind::Records
                && resolved_builds(schema, name, layout).contains(&build)
        })
        .map(|(name, layout)| (name.as_str(), layout))
        .collect();
    let preferred = if build == BuildKind::Deep {
        "deep"
    } else {
        "vanilla"
    };
    eligible
        .iter()
        .copied()
        .find(|(name, _)| *name == preferred)
        .or_else(|| eligible.first().copied())
}

/// File entry a build uses for a table.
pub fn file_for_build(schema: &Schema, build: BuildKind) -> Option<FileEntry> {
    let (layout_name, layout) = layout_for_build(schema, build)?;
    file_entry_for_layout(schema, layout_name, layout)
}

/// Cross-schema validation of explicit layout files: two tables may not share
/// a file or one table's split part, and no file may clash with a built-in
/// data file.
///
/// `entries` holds `(table, schema, source_toml, display_file_name)` in load
/// order. Errors point at the later/offending schema's `file` key with its
/// TOML line and column.
pub fn validate_schema_files(entries: &[(&str, &Schema, &str, &str)]) -> Vec<SchemaError> {
    let mut errors = Vec::new();
    let mut seen: Vec<(String, String, FileEntry)> = Vec::new();

    // Built-in families are reserved for custom tables. Explicit matches of a
    // built-in table's own legacy file are allowed.
    for (table, schema, source, file_name) in entries {
        for (layout_name, layout) in &schema.layouts {
            let Some(file) = &layout.file else {
                continue;
            };
            let span = layout.file_span.clone().unwrap_or(0..0);
            let normalized = match validate_file_path(file) {
                Ok(path) => path,
                Err(reason) => {
                    errors.push(schema_error(
                        file_name,
                        source,
                        span,
                        format!("layouts.{layout_name}.file"),
                        super::error::SchemaErrorKind::InvalidFile {
                            file: file.clone(),
                            reason,
                        },
                    ));
                    continue;
                }
            };
            let legacy_arena_file =
                *table != "arenas" && normalized.eq_ignore_ascii_case("pub/dta001.eaf");
            if let Some(with) = (!legacy_arena_file)
                .then(|| built_in_file_clash(schema.table.as_str(), &normalized))
                .flatten()
            {
                errors.push(schema_error(
                    file_name,
                    source,
                    span,
                    format!("layouts.{layout_name}.file"),
                    super::error::SchemaErrorKind::FileClash {
                        file: normalized,
                        with,
                    },
                ));
                continue;
            }
            let Some(entry) = file_entry_for_layout(schema, layout_name, layout) else {
                continue;
            };
            // Check against everything already registered (built-ins included).
            for (other_table, other_layout, other) in &seen {
                if let Some((clash_file, _with)) = entries_clash(&entry, other) {
                    errors.push(schema_error(
                        file_name,
                        source,
                        span.clone(),
                        format!("layouts.{layout_name}.file"),
                        super::error::SchemaErrorKind::FileClash {
                            file: clash_file,
                            with: format!("{other_table} ({other_layout}), `{}`", other.file),
                        },
                    ));
                    break;
                }
            }
            if !errors.iter().any(|error| {
                error.file == *file_name && error.path == format!("layouts.{layout_name}.file")
            }) {
                seen.push((table.to_string(), layout_name.clone(), entry));
            }
        }
    }
    errors
}

fn entries_clash(left: &FileEntry, right: &FileEntry) -> Option<(String, String)> {
    if left.matches_path(&right.file).is_some() {
        return Some((left.file.clone(), right.file.clone()));
    }
    if right.matches_path(&left.file).is_some() {
        return Some((right.file.clone(), left.file.clone()));
    }
    let left_family = split_file_base(&left.file.replace('\\', "/").to_ascii_lowercase());
    let right_family = split_file_base(&right.file.replace('\\', "/").to_ascii_lowercase());
    if let (Some((lp, _, _, le)), Some((rp, _, _, re))) = (left_family, right_family)
        && lp == rp
        && le == re
        && (left.split.is_some() || right.split.is_some())
    {
        return Some((left.file.clone(), right.file.clone()));
    }
    None
}

fn schema_error(
    file_name: &str,
    source: &str,
    span: Range<usize>,
    path: String,
    kind: super::error::SchemaErrorKind,
) -> SchemaError {
    let (line, column) = location(source, span.start);
    SchemaError {
        file: file_name.to_owned(),
        line: Some(line),
        column: Some(column),
        path,
        kind,
    }
}

/// The set of all built-in file paths that a custom table may not use.
pub fn built_in_paths() -> BTreeSet<String> {
    let mut paths = BTreeSet::new();
    for entry in legacy_files() {
        paths.insert(entry.file.to_ascii_lowercase());
        if let Some(split) = entry.split {
            let _ = split;
            for part in 1..=99 {
                paths.insert(entry.part_path(part).to_ascii_lowercase());
            }
        }
    }
    paths
}
