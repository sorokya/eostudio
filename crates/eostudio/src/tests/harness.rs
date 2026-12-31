//! Shared test harness, fixtures and helpers for the app test modules.
//!
//! The old single-file suite serialised every app test with `TEST_LOCK` because
//! two pieces of process-wide test state were global: the settings config
//! directory (`settings::set_config_dir_for_test`) and the startup project path
//! (`app::set_startup_path_for_test`). Both are now per-thread overrides in
//! `settings.rs` and `app.rs`, so each libtest worker thread is isolated.
//!
//! Everything else is safe to run in parallel: `TempDir` names include the
//! process id, a timestamp and an atomic counter; `save_app_screenshot` writes
//! distinct file names into the shared review directory; and bevel's
//! headless `Harness` creates its own renderer/GPU context (its process-wide
//! caches are immutable `OnceLock`s or atomics). No global test lock is needed.
//! If a future test introduces shared mutable process-wide state, add a narrow
//! lock here instead of serialising the whole suite.

pub(super) use super::fixture::unshare_file;
pub(super) use std::collections::{BTreeMap, BTreeSet};
pub(super) use std::fs;
pub(super) use std::path::{Path, PathBuf};
pub(super) use std::sync::atomic::{AtomicU64, Ordering};
pub(super) use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(super) use bevel::testing::Harness;
pub(super) use bevel::{
    Button, Canvas, ColorRole, Grid, Handle, Key as InputKey, Key as BevelKey, Label, Modifiers,
    MouseButton, Point, ScrollBox, TextColor,
};
pub(super) use eostudio::thumbs::{ThumbKey, ThumbSize, record_icon};
pub(super) use eostudio_core::combat::{EquipSlot, EquipSlotKind, ItemStats};
pub(super) use eostudio_core::edit::{self, Command, FieldPath, RecordRef};
pub(super) use eostudio_core::gfx_lib;
pub(super) use eostudio_core::gfx_usage::{self, MapUsageCache, MapUsageIndex};
pub(super) use eostudio_core::index::RefIndex;
pub(super) use eostudio_core::keys::Key;
pub(super) use eostudio_core::map_model::{
    self, entity_coord, entity_coord_triples, entity_first_ref, entity_layer_by_role,
    entity_layer_records, entity_records, map_display_name, map_height, map_name, map_width,
};
pub(super) use eostudio_core::project::{NativeFs, Project};
pub(super) use eostudio_core::record::{Record, RefValue, Value, record_to_toml};
pub(super) use eostudio_core::schema::{FieldType, Role, Schema};
pub(super) use eostudio_core::validate::{self, Location, Problem, Severity};
pub(super) use eostudio_formats::client::{self, ClientFile};
pub(super) use eostudio_formats::vanilla::{self, VanillaFile};
pub(super) use eostudio_render::{BitmapRef, BitmapSource, Blend, Clock, Direction};

pub(super) use crate::app::{App, set_startup_path_for_test};
pub(super) use crate::documents::{DocKey, document_title};
pub(super) use crate::editor::preview::RecordPreview;
pub(super) use crate::editor::record::FieldBinding;
pub(super) use crate::editor::ref_field::RefField;
pub(super) use crate::map_doc;
pub(super) use crate::msg::{
    CommandMsg, DocumentMsg, EditorMsg, FormulaMsg, GfxAddSource, GfxMsg, HelpMsg, MapMsg, MenuMsg,
    Msg, PanelKind, PreviewMsg, ProblemAction, ProblemsMsg, RefMsg, TreeAction, TreeMsg, ViewMsg,
};
pub(super) use crate::settings::{self, RECENT_LIMIT, Settings};

/// Installs a fake native picker on the harness and returns it for recording requests and
/// answering them. Tests that do not install one use bevel's own dialogs (the headless
/// harness has no native window for a system picker).
pub(super) fn install_fake_picker(h: &mut Harness<App>) -> bevel::testing::FakePicker {
    let fake = bevel::testing::FakePicker::new();
    h.set_native_picker(Box::new(fake.clone()));
    fake
}

/// Git's null configuration file: `NUL` on Windows, `/dev/null` elsewhere.
pub(super) fn null_config_path() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

/// The platform's command modifier for editing and menu shortcuts: Command
/// on macOS, Ctrl elsewhere, matching bevel's `Shortcut::command` and its
/// text and grid controls.
pub(super) fn command_modifiers() -> Modifiers {
    Modifiers::command_modifier()
}

/// The platform command key itself (Command on macOS, Ctrl elsewhere).
pub(super) fn command_key() -> InputKey {
    if bevel::is_macos() {
        InputKey::Super
    } else {
        InputKey::Control
    }
}

/// Command+Shift modifiers, for shifted shortcuts.
pub(super) fn command_shift_modifiers() -> Modifiers {
    let mut modifiers = command_modifiers();
    modifiers.shift = true;
    modifiers
}

/// Command+Alt modifiers, for shortcuts such as Move Tab to Other Group.
pub(super) fn command_alt_modifiers() -> Modifiers {
    let mut modifiers = command_modifiers();
    modifiers.alt = true;
    modifiers
}

/// Presses Redo's shortcut: Command+Shift+Z on macOS, Ctrl+Y elsewhere.
pub(super) fn press_redo(h: &mut Harness<App>) {
    if bevel::is_macos() {
        h.press_key(InputKey::Char('z'), command_shift_modifiers());
    } else {
        h.press_key(InputKey::Char('y'), command_modifiers());
    }
}

/// Reports one performance measurement and checks its budget.
///
/// Budget overruns panic in `cargo xtask perf` and in normal test runs, but
/// only warn when `cargo xtask check` sets `EOSTUDIO_PERF_WARN_ONLY=1`.
/// `release_only` budgets are printed in debug builds but only enforced in
/// release builds, matching the original release-budget tests.
/// A deliberately large UI font: only the 12-point strike of the bundled Wine face, so
/// every widget picks that strike instead of the usual 8-point classic face.
pub(super) fn large_font() -> bevel::Font {
    const DATA: &[u8] = include_bytes!("../../../../../bevel/assets/fonts/wine-ms-sans-serif.bvf");
    let mut out = vec![b'B', b'V', b'L', b'F', 1, 1];
    let mut offset = 6usize;
    for _ in 0..DATA[5] {
        let start = offset;
        let name_len = u16::from_le_bytes([DATA[offset], DATA[offset + 1]]) as usize;
        offset += 2 + name_len;
        let point_size = u16::from_le_bytes([DATA[offset], DATA[offset + 1]]);
        offset += 7; // point_size, height, ascent, bits
        let glyphs = u32::from_le_bytes([
            DATA[offset],
            DATA[offset + 1],
            DATA[offset + 2],
            DATA[offset + 3],
        ]) as usize;
        offset += 4 + glyphs * 18;
        let data_len = u32::from_le_bytes([
            DATA[offset],
            DATA[offset + 1],
            DATA[offset + 2],
            DATA[offset + 3],
        ]) as usize;
        offset += 4 + data_len;
        if point_size == 12 {
            out.extend_from_slice(&DATA[start..offset]);
            return bevel::Font::from_bytes(&out).expect("the 12-point Wine strike is valid");
        }
    }
    panic!("the bundled Wine font has a 12-point strike");
}

pub(super) fn perf_budget(label: &str, measured_ms: f64, budget_ms: f64, release_only: bool) {
    let checked = !release_only || !cfg!(debug_assertions);
    let status = if !checked {
        "debug build; budget checked in release"
    } else if measured_ms <= budget_ms {
        "ok"
    } else {
        "OVER BUDGET"
    };
    eprintln!(
        "perf {label}: {measured_ms:.3} ms (budget {budget_ms:.3} ms{}) [{status}]",
        if release_only { ", release only" } else { "" }
    );
    if checked && measured_ms > budget_ms {
        let message = format!(
            "perf budget overrun: {label} took {measured_ms:.3} ms, budget {budget_ms:.3} ms"
        );
        if std::env::var_os("EOSTUDIO_PERF_WARN_ONLY").is_some() {
            eprintln!("warning: {message}");
        } else {
            panic!("{message}");
        }
    }
}

pub(super) static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// Removes per-test directories left by a crashed test process. Directories younger than
/// a minute are always skipped, whether or not they have a `.lock` file, because another
/// process may have created the directory but not yet locked its file. Active processes
/// hold a lock on `.lock`, so their older directories are also left alone.
fn sweep_stale_temp_dirs_in(parent: &Path) {
    const FRESH_TEMP_AGE: Duration = Duration::from_secs(60);
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with("eostudio-a1-") {
            continue;
        }
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let age = fs::metadata(&path)
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok());
        if !age.is_some_and(|age| age >= FRESH_TEMP_AGE) {
            continue;
        }
        let lock_path = path.join(".lock");
        if lock_path.exists() {
            let Ok(lock) = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&lock_path)
            else {
                continue;
            };
            #[allow(clippy::incompatible_msrv)]
            if lock.try_lock().is_ok() {
                drop(lock);
                let _ = fs::remove_dir_all(&path);
            }
        } else {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

fn sweep_stale_temp_dirs() {
    sweep_stale_temp_dirs_in(&std::env::temp_dir());
}

pub(super) struct TempDir {
    pub(super) path: PathBuf,
    lock: Option<fs::File>,
}

impl TempDir {
    pub(super) fn new(label: &str) -> Self {
        static SWEEP: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        SWEEP.get_or_init(sweep_stale_temp_dirs);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let counter = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "eostudio-a1-{label}-{}-{nanos}-{counter}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp test directory");
        let lock_path = path.join(".lock");
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .expect("create temp test lock");
        #[allow(clippy::incompatible_msrv)]
        lock.try_lock().expect("lock temp test directory");
        Self {
            path,
            lock: Some(lock),
        }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // Close the lock before removing the folder (required on Windows).
        drop(self.lock.take());
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Makes project files and folders unwritable until dropped, so the next save
/// fails the same way for a test on every platform. On Unix this clears the
/// write bits; on Windows it holds the files open without sharing, which stops
/// the atomic replace just like a file locked by another program. Directories
/// are ignored on Windows because their read-only attribute does not block
/// creating files inside them.
pub(super) struct SaveGuard {
    #[cfg(unix)]
    restore: Vec<(std::path::PathBuf, u32)>,
    #[cfg(windows)]
    locks: Vec<fs::File>,
}

pub(super) fn block_saves(paths: &[&Path]) -> SaveGuard {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut restore = Vec::new();
        for path in paths {
            let mode = fs::metadata(path)
                .unwrap_or_else(|error| panic!("metadata {}: {error}", path.display()))
                .permissions()
                .mode()
                & 0o777;
            restore.push((path.to_path_buf(), mode));
            fs::set_permissions(path, fs::Permissions::from_mode(mode & !0o222))
                .unwrap_or_else(|error| panic!("make {} read-only: {error}", path.display()));
        }
        SaveGuard { restore }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let mut locks = Vec::new();
        for path in paths {
            if path.is_file() {
                let file = fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .share_mode(0)
                    .open(path)
                    .unwrap_or_else(|error| panic!("lock {}: {error}", path.display()));
                locks.push(file);
            }
        }
        SaveGuard { locks }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = paths;
        SaveGuard {}
    }
}

impl Drop for SaveGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for (path, mode) in self.restore.iter().rev() {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(*mode));
            }
        }
        #[cfg(windows)]
        self.locks.clear();
    }
}

/// Restores the test hooks when a test ends, even on panic.
pub(super) struct TestHooks;

impl TestHooks {
    pub(super) fn set(config_dir: Option<PathBuf>, startup_path: Option<PathBuf>) -> Self {
        // Keep the default New Project folder inside the test's temporary directory rather
        // than the real user's Documents or home folder.
        let test_home = config_dir
            .as_ref()
            .and_then(|config| config.parent())
            .map(|temp| temp.join("home"));
        settings::set_home_folder_for_test(test_home);
        settings::set_config_dir_for_test(config_dir);
        set_startup_path_for_test(startup_path);
        Self
    }

    /// Injects the home folder that the New Project dialog uses when no default project
    /// folder is configured.
    pub(super) fn home_folder(&self, home: PathBuf) {
        settings::set_home_folder_for_test(Some(home));
    }
}

impl Drop for TestHooks {
    fn drop(&mut self) {
        settings::set_config_dir_for_test(None);
        set_startup_path_for_test(None);
        settings::set_home_folder_for_test(None);
        crate::watch::set_watching_off_for_test(false);
    }
}

/// Waits until the page problems satisfy `ready` and no validation timer or background full
/// pass is still running. Fires due debounce timers instead of sleeping for a fixed duration.
pub(super) fn wait_for_problems<F>(h: &mut Harness<App>, timeout: Duration, mut ready: F) -> bool
where
    F: FnMut(&Harness<App>) -> bool,
{
    let deadline = Instant::now() + timeout;
    loop {
        h.paint();
        if ready(h) && !h.app().validation_busy_for_test() {
            return true;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the Problems panel to settle"
        );
        if h.app().problem_state.timer.is_some() {
            h.run_timers_after(
                crate::shell::problems::VALIDATE_DEBOUNCE + Duration::from_millis(50),
            );
        } else {
            let _ = h.wait_for_message(Duration::from_millis(20));
        }
    }
}

/// Waits until the Import dialog's background folder scan stops running.
pub(super) fn wait_for_import_scan(h: &mut Harness<App>) {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        h.paint();
        let scanning = h
            .app()
            .import_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.scanning());
        if !scanning {
            return;
        }
        assert!(Instant::now() < deadline, "import folder scan timed out");
        let _ = h.wait_for_message(Duration::from_millis(20));
    }
}

/// Waits for a background save to finish and show `message` in the status bar.
pub(super) fn wait_for_save_message(h: &mut Harness<App>, message: &str) {
    let deadline = Instant::now() + Duration::from_secs(60);
    let status_handle = h.app().status;
    loop {
        let text = h.ui()[status_handle]
            .text(crate::shell::status::MESSAGE)
            .map(str::to_owned);
        if !h.app().save_in_progress_for_test() && text.as_deref() == Some(message) {
            break;
        }
        assert!(Instant::now() < deadline, "background save timed out");
        let _ = h.wait_for_message(Duration::from_millis(20));
    }
    h.paint();
}

pub(super) fn read_tree(root: &Path) -> Vec<VanillaFile> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<VanillaFile>) {
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)
            .expect("read directory")
            .map(|entry| entry.expect("entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .expect("path is under the root")
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                let bytes = fs::read(&path).expect("read test data file");
                out.push(VanillaFile {
                    path: relative,
                    bytes,
                });
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort_by(|left, right| left.path.cmp(&right.path));
    out
}

pub(super) fn import_test_project(server: &Path, project_dir: &Path) {
    super::fixture::materialize_server(server, project_dir);
}

/// Real server import for tests whose subject is importing itself.
pub(super) fn real_import_test_project(server: &Path, project_dir: &Path) {
    let files = read_tree(server);
    let mut project = Project::from_preset("0.0.28", "A1 Test Project").expect("create preset");
    vanilla::import(&files, &mut project).expect("import vanilla server test data");
    let root = project_dir.to_string_lossy().into_owned();
    project
        .save(&NativeFs, &root)
        .expect("save imported project");
}

pub(super) fn read_client_tree(root: &Path) -> Vec<ClientFile> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<ClientFile>) {
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)
            .expect("read directory")
            .map(|entry| entry.expect("entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .expect("path is under the root")
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                let bytes = fs::read(&path).expect("read test client file");
                out.push(ClientFile {
                    path: relative,
                    bytes,
                });
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort_by(|left, right| left.path.cmp(&right.path));
    out
}

pub(super) fn import_tree_test_project(server: &Path, client_dir: &Path, project_dir: &Path) {
    super::fixture::materialize_tree(server, client_dir, project_dir, false);
}

/// Full-copy tree fixture for tests that let Git rewrite files in the worktree.
pub(super) fn import_tree_test_project_full(server: &Path, client_dir: &Path, project_dir: &Path) {
    super::fixture::materialize_tree(server, client_dir, project_dir, true);
}

pub(super) fn first_item_rows(project: &Project, count: usize) -> Vec<(String, String)> {
    let schema = project.schema("items").expect("items schema");
    let name_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .expect("items name role");
    let lock = project.lock.table("items").expect("items id lock");
    let mut records: Vec<(u32, String, String)> = project
        .tables
        .get("items")
        .expect("items table")
        .iter()
        .map(|(key, record)| {
            let id = lock.id_of(key).expect("item has a locked id");
            let name = match record.get(&name_field.name) {
                Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
                _ => key.as_str().to_owned(),
            };
            (id, name, format!("#{id}"))
        })
        .collect();
    records.sort_by_key(|(id, _, _)| *id);
    records
        .into_iter()
        .take(count)
        .map(|(_, caption, detail)| (caption, detail))
        .collect()
}

pub(super) fn first_record_with_name(project: &Project) -> (String, Key, String) {
    for (table, records) in &project.tables {
        let Some(schema) = project.schema(table) else {
            continue;
        };
        let Some(name_field) = schema
            .fields
            .iter()
            .find(|field| field.role(&eostudio_core::schema::Role::Name))
        else {
            continue;
        };
        for (key, record) in records {
            if let Some(eostudio_core::record::Value::Str(name)) = record.get(&name_field.name)
                && !name.is_empty()
            {
                return (table.clone(), key.clone(), name.clone());
            }
        }
    }
    panic!("the imported test project has no named record");
}

pub(super) fn import_test_project_with_client(
    server: &Path,
    client_dir: &Path,
    project_dir: &Path,
) -> Project {
    super::fixture::materialize_client(server, client_dir, project_dir);
    super::fixture::client_project(server, client_dir)
}

/// Full-copy client fixture for tests whose external writer has a live file watcher.
pub(super) fn import_test_project_with_client_full(
    server: &Path,
    client_dir: &Path,
    project_dir: &Path,
) -> Project {
    super::fixture::materialize_client_full(server, client_dir, project_dir);
    super::fixture::client_project(server, client_dir)
}

/// Real server + client import for tests whose subject is importing itself.
pub(super) fn real_import_test_project_with_client(
    server: &Path,
    client_dir: &Path,
    project_dir: &Path,
) -> Project {
    let files = read_tree(server);
    let mut project = Project::from_preset("0.0.28", "A4 Test Project").expect("create preset");
    vanilla::import(&files, &mut project).expect("import vanilla server test data");
    let client_files = read_client_tree(client_dir);
    client::import(&client_files, &mut project).expect("import vanilla client test data");
    let root = project_dir.to_string_lossy().into_owned();
    project
        .save(&NativeFs, &root)
        .expect("save imported project");
    project
}

pub(super) fn tree_contents(root: &Path) -> BTreeMap<String, Vec<u8>> {
    read_tree(root)
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect()
}

pub(super) fn npc_with_drops(project: &Project) -> Option<Key> {
    let npcs = project.tables.get("npcs")?;
    let drop_records = project.attached.get("drops")?;
    for key in npcs.keys() {
        let has_drops = drop_records
            .get(key)
            .and_then(|records| records.first())
            .and_then(|record| record.get("drops"))
            .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()));
        if has_drops {
            return Some(key.clone());
        }
    }
    None
}

pub(super) fn goto_haystacks(project: &Project) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for (table, records) in &project.tables {
        let schema = project.schema(table);
        let name_field = schema
            .and_then(|schema| schema.fields.iter().find(|field| field.role(&Role::Name)))
            .map(|field| field.name.clone());
        let lock = project.lock.table(table);
        for (key, record) in records {
            let name = name_field
                .as_ref()
                .and_then(|field| record.get(field))
                .and_then(|value| match value {
                    Value::Str(name) if !name.trim().is_empty() => Some(name.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| key.as_str().to_owned());
            let mut haystacks = vec![name.to_lowercase(), key.as_str().to_lowercase()];
            if let Some(id) = lock.as_ref().and_then(|lock| lock.id_of(key)) {
                haystacks.push(id.to_string());
                haystacks.push(format!("#{id}"));
            }
            out.push(haystacks);
        }
    }
    let lock = project.lock.table("maps");
    for (key, map) in &project.map_documents {
        let name = project
            .map_schema()
            .map(|schema| map_display_name(key, map, schema))
            .unwrap_or_else(|| key.as_str().to_owned());
        let mut haystacks = vec![name.to_lowercase(), key.as_str().to_lowercase()];
        if let Some(id) = lock.as_ref().and_then(|lock| lock.id_of(key)) {
            haystacks.push(id.to_string());
            haystacks.push(format!("#{id}"));
        }
        out.push(haystacks);
    }
    out
}

pub(super) fn unique_name_filter(name: &str, haystacks: &[Vec<String>]) -> Option<String> {
    let chars: Vec<char> = name.trim().chars().collect();
    for length in 1..=chars.len() {
        let candidate: String = chars[..length].iter().collect::<String>().to_lowercase();
        let matches = haystacks
            .iter()
            .filter(|entry| entry.iter().any(|text| text.contains(&candidate)))
            .count();
        if matches == 1 {
            return Some(candidate);
        }
    }
    None
}

pub(super) fn npc_with_drops_and_goto_filter(project: &Project) -> Option<(Key, String, String)> {
    let npcs = project.tables.get("npcs")?;
    let drop_records = project.attached.get("drops")?;
    let schema = project.schema("npcs")?;
    let name_field = schema.fields.iter().find(|field| field.role(&Role::Name))?;
    let haystacks = goto_haystacks(project);
    for (key, record) in npcs {
        let has_drops = drop_records
            .get(key)
            .and_then(|records| records.first())
            .and_then(|record| record.get("drops"))
            .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()));
        if !has_drops {
            continue;
        }
        let Some(Value::Str(name)) = record.get(&name_field.name) else {
            continue;
        };
        if name.trim().is_empty() {
            continue;
        }
        if let Some(filter) = unique_name_filter(name, &haystacks) {
            return Some((key.clone(), name.clone(), filter));
        }
    }
    None
}

pub(super) fn scroll_field_into_view(
    h: &mut Harness<App>,
    scroll: bevel::Handle<ScrollBox>,
    target: bevel::Handle<Canvas<Msg>>,
) {
    let (scroll_rect, target_rect) = {
        let Some(scroll_rect) = h.widget_rect(scroll) else {
            return;
        };
        let Some(target_rect) = h.widget_rect(target) else {
            return;
        };
        (scroll_rect, target_rect)
    };
    let current = h.ui()[scroll].scroll_position().y;
    let new_y = current + (target_rect.y - scroll_rect.y) - 8;
    h.ui()[scroll].set_scroll_position(Point::new(0, new_y.max(0)));
    h.paint();
}

pub(super) fn select_doc_tab(h: &mut Harness<App>, doc: &DocKey, caption: &str) {
    let index = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .expect("open record editor");
        editor
            .tab_captions()
            .iter()
            .position(|tab| tab == caption || tab.starts_with(&format!("{caption} (")))
            .unwrap_or_else(|| panic!("tab {caption:?} exists"))
    };
    h.send(Msg::Editor(EditorMsg::TabSelected {
        doc: doc.clone(),
        index,
    }));
    h.paint();
}

/// Moves the user keyboard focus with Tab until `widget` has it (no timers involved).
pub(super) fn focus_with_tab<W: bevel::Widget<Msg>>(h: &mut Harness<App>, widget: Handle<W>) {
    let mut tabs = 0;
    while !h.has_focus(widget) && tabs < 200 {
        h.press_key(BevelKey::Tab, Modifiers::NONE);
        tabs += 1;
    }
    assert!(
        h.has_focus(widget),
        "Tab should reach the widget (stopped after {tabs} tabs)"
    );
}

pub(super) fn doc_tab_scroll(
    h: &Harness<App>,
    doc: &DocKey,
    caption: &str,
) -> bevel::Handle<ScrollBox> {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.tab_scroll(caption))
        .unwrap_or_else(|| panic!("tab {caption:?} scroll"))
}

pub(super) fn ref_field_binding(app: &App, doc: &DocKey, path: &FieldPath) -> RefField {
    let document = app
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .expect("open document");
    let editor = document.editor.as_ref().expect("record editor");
    match editor.fields.get(path) {
        Some(FieldBinding::Ref { field }) => field.clone(),
        other => panic!("expected ref binding at {path}: {other:?}"),
    }
}

pub(super) fn class_names_by_id(project: &Project) -> Vec<(Key, String)> {
    let Some(classes) = project.tables.get("classes") else {
        return Vec::new();
    };
    let Some(lock) = project.lock.table("classes") else {
        return Vec::new();
    };
    let mut rows: Vec<(Option<u32>, Key, String)> = classes
        .iter()
        .map(|(key, record)| {
            let name = match record.get("name") {
                Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
                _ => key.as_str().to_owned(),
            };
            (lock.id_of(key), key.clone(), name)
        })
        .collect();
    rows.sort_by(|left, right| {
        left.0
            .unwrap_or(u32::MAX)
            .cmp(&right.0.unwrap_or(u32::MAX))
            .then_with(|| left.1.as_str().cmp(right.1.as_str()))
    });
    rows.into_iter().map(|(_, key, name)| (key, name)).collect()
}

pub(super) fn unique_class_target(project: &Project) -> (Key, String, usize) {
    let classes = class_names_by_id(project);
    for (index, (key, name)) in classes.iter().enumerate() {
        let lower = name.to_lowercase();
        if lower.chars().count() >= 2
            && classes
                .iter()
                .filter(|(_, other)| other.to_lowercase().contains(&lower))
                .count()
                == 1
        {
            return (key.clone(), name.clone(), index + 1);
        }
    }
    let (key, name) = classes
        .into_iter()
        .next()
        .expect("the test data has classes");
    (key, name, 1)
}

pub(super) fn item_for_ref_test(project: &Project) -> Key {
    let items = project.tables.get("items").expect("items table");
    let classes = project.tables.get("classes").expect("classes table");
    for (key, record) in items {
        if let Some(Value::Ref(RefValue::Key(target))) = record.get("class_requirement")
            && classes.contains_key(target)
            && matches!(record.get("name"), Some(Value::Str(name)) if !name.trim().is_empty())
        {
            return key.clone();
        }
    }
    items
        .iter()
        .find(|(_, record)| matches!(record.get("name"), Some(Value::Str(name)) if !name.trim().is_empty()))
        .map(|(key, _)| key.clone())
        .unwrap_or_else(|| items.keys().next().expect("the test data has items").clone())
}

pub(super) fn records_by_id(project: &Project, table: &str) -> Vec<(Key, String)> {
    let Some(records) = project.tables.get(table) else {
        return Vec::new();
    };
    let lock = project.lock.table(table);
    let mut rows: Vec<(Option<u32>, Key, String)> = records
        .iter()
        .map(|(key, record)| {
            let name = match project
                .schema(table)
                .and_then(|schema| schema.fields.iter().find(|field| field.role(&Role::Name)))
                .and_then(|field| record.get(&field.name))
            {
                Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
                _ => key.as_str().to_owned(),
            };
            let id = lock.and_then(|lock| lock.id_of(key));
            (id, key.clone(), name)
        })
        .collect();
    rows.sort_by(|left, right| {
        left.0
            .unwrap_or(u32::MAX)
            .cmp(&right.0.unwrap_or(u32::MAX))
            .then_with(|| left.1.as_str().cmp(right.1.as_str()))
    });
    rows.into_iter().map(|(_, key, name)| (key, name)).collect()
}

pub(super) fn npc_graphic_for(project: &Project, key: &Key) -> Option<i64> {
    let schema = project.schema("npcs")?;
    let field = schema.fields.iter().find(|field| {
        field
            .roles
            .iter()
            .any(|role| matches!(role, Role::Graphic(Some(file)) if file == "gfx021"))
    })?;
    let record = project.tables.get("npcs")?.get(key)?;
    match record.get(&field.name) {
        Some(Value::Int(graphic)) => Some(*graphic),
        _ => None,
    }
}

pub(super) fn npc_sprite_visible(
    source: &crate::bitmap_source::AppBitmapSource,
    project: &Project,
    key: &Key,
) -> bool {
    let Some(graphic) = npc_graphic_for(project, key) else {
        return false;
    };
    let scene = eostudio_render::ActorPreview::new(150, 150).npc_scene(
        graphic,
        Direction::Down,
        eostudio_render::NpcAction::Stand,
        0,
        None,
        source,
    );
    !scene.sprites.is_empty()
        && scene.sprites.iter().any(|sprite| {
            source.pixels(sprite.src).is_some_and(|image| {
                image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
            })
        })
}

pub(super) fn npc_preview_state(h: &mut Harness<App>, doc: &DocKey) -> (usize, bool) {
    let viewport = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .expect("NPC document");
        let editor = document.editor.as_ref().expect("NPC editor");
        let Some(RecordPreview::Npc(preview)) = editor.preview.as_ref() else {
            panic!("NPC preview");
        };
        preview.viewport
    };
    let scene = h.ui()[viewport].renderer().scene().clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let visible = scene.sprites.iter().any(|sprite| {
        source.pixels(sprite.src).is_some_and(|image| {
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
        })
    });
    (scene.sprites.len(), visible)
}

pub(super) fn drop_item_icon_keys(project: &Project, target: &RecordRef) -> Vec<Option<ThumbKey>> {
    let rows = match edit::value_at(project, target, &FieldPath::new("drops[0].drops")) {
        Ok(Value::List(rows)) => rows,
        _ => Vec::new(),
    };
    rows.iter()
        .map(|row| {
            let Value::Struct(record) = row else {
                return None;
            };
            let Some(Value::Ref(RefValue::Key(key))) = record.get("item_id") else {
                return None;
            };
            let record = project.tables.get("items")?.get(key)?;
            record_icon(project, "items", record).map(|mut icon| {
                icon.size = ThumbSize::Small16;
                icon
            })
        })
        .collect()
}

pub(super) fn unique_item_picker_target(project: &Project, current: &Key) -> PickerTarget {
    let items = project.tables.get("items").expect("items table");
    let lock = project.lock.table("items");
    let mut rows: Vec<(Key, String, String, Option<u32>)> = items
        .iter()
        .map(|(key, record)| {
            let name = match record.get("name") {
                Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
                _ => key.as_str().to_owned(),
            };
            let id = lock.as_ref().and_then(|lock| lock.id_of(key));
            let detail = match id {
                Some(id) => format!("#{id} \u{00b7} {key}"),
                None => key.as_str().to_owned(),
            };
            let combined = format!("{name} {detail}").to_lowercase();
            (key.clone(), name, combined, id)
        })
        .collect();
    rows.sort_by(|left, right| {
        left.3
            .unwrap_or(u32::MAX)
            .cmp(&right.3.unwrap_or(u32::MAX))
            .then_with(|| left.0.as_str().cmp(right.0.as_str()))
    });
    let mut haystacks: Vec<String> = rows
        .iter()
        .map(|(_, _, combined, _)| combined.clone())
        .collect();
    haystacks.push("(none)".to_owned());
    for (key, name, combined, _) in &rows {
        if key == current {
            continue;
        }
        let trimmed = name.trim();
        if trimmed.is_empty() || !combined.contains(&trimmed.to_lowercase()) {
            continue;
        }
        let chars: Vec<char> = trimmed.chars().collect();
        for length in 1..=chars.len() {
            let candidate: String = chars[..length].iter().collect::<String>().to_lowercase();
            let count = haystacks
                .iter()
                .filter(|hay| hay.contains(&candidate))
                .count();
            if count == 1 {
                return PickerTarget {
                    key: key.clone(),
                    name: name.clone(),
                    filter: candidate,
                };
            }
        }
    }
    panic!("the test project has no item with a unique picker filter besides {current}");
}

pub(super) fn wait_for_grid_icons(
    h: &mut Harness<App>,
    grid: Handle<Grid<Msg>>,
    keys: &[Option<ThumbKey>],
) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let mut ready = true;
        for (row, key) in keys.iter().enumerate() {
            let Some(key) = key else {
                continue;
            };
            let cached = h
                .app()
                .ref_ui
                .service
                .as_ref()
                .and_then(|service| service.get(key));
            let cell = h.ui()[grid].cell_image(row, 0).cloned();
            if !matches!((cached, cell), (Some(cached), Some(cell)) if cached == cell) {
                ready = false;
                break;
            }
        }
        if ready {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the grid's item thumbnails"
        );
        let _ = h.wait_for_message(Duration::from_millis(200));
    }
}

pub(super) struct PickerTarget {
    pub(super) key: Key,
    pub(super) name: String,
    pub(super) filter: String,
}

// ---------------------------------------------------------------------------
// M4 A9: map document, map previews and record previews
// ---------------------------------------------------------------------------

pub(super) fn find_map_with_ground(project: &Project) -> Option<Key> {
    let schema = project.map_schema()?;
    let first_layer = schema
        .map
        .as_ref()
        .and_then(|map| map.graphic_layers.first())
        .map(|layer| layer.key.clone())?;
    let mut best: Option<(usize, Key)> = None;
    for (key, map) in &project.map_documents {
        let ground = map
            .graphic_layers
            .get(&first_layer)
            .map(|layer| layer.rows.iter().map(|row| row.tiles.len()).sum::<usize>())
            .unwrap_or(0);
        let fill = map
            .header
            .get("fill_tile")
            .and_then(map_model::value_i32)
            .unwrap_or(0)
            .max(0) as usize;
        let score = ground + fill;
        if score > 0 && best.as_ref().is_none_or(|(old, _)| score > *old) {
            best = Some((score, key.clone()));
        }
    }
    best.map(|(_, key)| key)
}

pub(super) fn find_town_map(project: &Project) -> Option<Key> {
    let schema = project.map_schema()?;
    let mut best: Option<(bool, usize, Key)> = None;
    for (key, map) in &project.map_documents {
        let warps = entity_records(map, schema, "warp").len();
        let signs = entity_records(map, schema, "sign").len();
        let npcs = entity_records(map, schema, "npc_spawn").len();
        let items = entity_records(map, schema, "item_spawn").len();
        let score = warps * 4 + signs * 3 + npcs + items;
        let preferred = map_name(map, schema).trim().eq_ignore_ascii_case("Aeven");
        if score > 0
            && best
                .as_ref()
                .is_none_or(|(old_pref, old_score, _)| (preferred, score) > (*old_pref, *old_score))
        {
            best = Some((preferred, score, key.clone()));
        }
    }
    best.map(|(_, _, key)| key)
}

pub(super) type WarpCandidate = (Key, (i32, i32), Key, (i32, i32));

pub(super) fn find_visible_warp(project: &Project) -> Option<WarpCandidate> {
    let schema = project.map_schema()?;
    let layer = entity_layer_by_role(schema, "warp")?;
    let mut keys: Vec<&Key> = project.map_documents.keys().collect();
    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    let mut fallback = None;
    for key in keys {
        let map = &project.map_documents[key];
        for record in entity_layer_records(map, &layer.key) {
            let Some(tile) = entity_coord(&layer.fields, record) else {
                continue;
            };
            let Some(triple) = entity_coord_triples(layer, record)
                .into_iter()
                .find(|triple| triple.table.as_deref() == Some("maps"))
            else {
                continue;
            };
            let RefValue::Key(dest) = &triple.map else {
                continue;
            };
            if !project.map_documents.contains_key(dest) {
                continue;
            }
            let dest_tile = (triple.x, triple.y);
            if fallback.is_none() {
                fallback = Some((key.clone(), tile, dest.clone(), dest_tile));
            }
            if dest == key {
                continue;
            }
            let center = eostudio_render::map::default_view_center(schema, map);
            let (origin_x, origin_y) = eostudio_render::tile_to_view(center, tile);
            let sx = origin_x + 32;
            let sy = origin_y + 16;
            if (40..580).contains(&sx) && (30..270).contains(&sy) {
                return Some((key.clone(), tile, dest.clone(), dest_tile));
            }
        }
    }
    fallback
}

pub(super) fn find_visible_spawn(project: &Project) -> Option<(Key, (i32, i32), Key)> {
    let schema = project.map_schema()?;
    let layer = entity_layer_by_role(schema, "npc_spawn")?;
    let mut keys: Vec<&Key> = project.map_documents.keys().collect();
    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    let mut fallback = None;
    for key in keys {
        let map = &project.map_documents[key];
        for record in entity_layer_records(map, &layer.key) {
            let Some(tile) = entity_coord(&layer.fields, record) else {
                continue;
            };
            let Some(reference) = entity_first_ref(layer, record) else {
                continue;
            };
            let RefValue::Key(npc_key) = reference.value else {
                continue;
            };
            if !project
                .tables
                .get(&reference.table)
                .is_some_and(|npcs| npcs.contains_key(npc_key))
            {
                continue;
            }
            if fallback.is_none() {
                fallback = Some((key.clone(), tile, npc_key.clone()));
            }
            let center = eostudio_render::map::default_view_center(schema, map);
            let (origin_x, origin_y) = eostudio_render::tile_to_view(center, tile);
            let sx = origin_x + 32;
            let sy = origin_y + 16;
            if (40..580).contains(&sx) && (30..270).contains(&sy) {
                return Some((key.clone(), tile, npc_key.clone()));
            }
        }
    }
    fallback
}

pub(super) fn scan_npc_with_graphic(project: &Project) -> Option<(Key, i64)> {
    let schema = project.schema("npcs")?;
    let field = schema
        .fields
        .iter()
        .find(|field| {
            field
                .roles
                .iter()
                .any(|role| matches!(role, Role::Graphic(Some(file)) if file == "gfx021"))
        })?
        .name
        .clone();
    let mut keys: Vec<&Key> = project.tables.get("npcs")?.keys().collect();
    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    for key in keys {
        let record = project.tables.get("npcs")?.get(key)?;
        if let Some(Value::Int(graphic)) = record.get(&field)
            && (1..=240).contains(graphic)
        {
            return Some((key.clone(), *graphic));
        }
    }
    None
}

pub(super) fn scan_equipment_item(
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
) -> Option<Key> {
    let schema = project.schema("items")?;
    let mut keys: Vec<&Key> = project.tables.get("items")?.keys().collect();
    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    for key in keys {
        let record = project.tables.get("items")?.get(key)?;
        let Some(slot) = project
            .item_paperdoll(record)
            .and_then(eostudio_render::EquipSlot::from_sheet_kind)
        else {
            continue;
        };
        let Some(doll) = eostudio_render::doll_from_item(record, schema, slot) else {
            continue;
        };
        let mut equipment = eostudio_render::Equipment::none();
        match doll.slot {
            Some(eostudio_render::EquipSlot::Weapon) => equipment.weapon = Some(doll),
            Some(eostudio_render::EquipSlot::Shield) => equipment.shield = Some(doll),
            Some(eostudio_render::EquipSlot::Armor) => equipment.armor = Some(doll),
            Some(eostudio_render::EquipSlot::Hat) => equipment.hat = Some(doll),
            Some(eostudio_render::EquipSlot::Boots) => equipment.boots = Some(doll),
            None => {}
        }
        let sprites = eostudio_render::character_sprites(
            eostudio_render::Appearance::default(),
            equipment,
            eostudio_render::Direction::Down,
            eostudio_render::CharacterAction::Stand,
            0,
            (0, 0),
            source,
        );
        if sprites
            .iter()
            .any(|sprite| source.size(sprite.src).is_some())
        {
            return Some(key.clone());
        }
    }
    None
}

pub(super) fn scan_spell_with_effect(
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
) -> Option<Key> {
    let schema = project.schema("spells")?;
    let field = schema
        .fields
        .iter()
        .find(|field| {
            field
                .roles
                .iter()
                .any(|role| matches!(role, Role::Graphic(Some(file)) if file == "gfx024"))
        })?
        .name
        .clone();
    let mut keys: Vec<&Key> = project.tables.get("spells")?.keys().collect();
    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    for key in keys {
        let record = project.tables.get("spells")?.get(key)?;
        if let Some(Value::Int(graphic)) = record.get(&field)
            && (1..=34).contains(graphic)
        {
            let scene =
                eostudio_render::effects::effect_preview_scene(*graphic, 0, 220, 200, source);
            if scene
                .sprites
                .iter()
                .any(|sprite| source.size(sprite.src).is_some())
            {
                return Some(key.clone());
            }
        }
    }
    None
}

pub(super) fn find_stacked_spawn_tile(project: &Project) -> Option<(Key, (i32, i32), usize)> {
    let schema = project.map_schema()?;
    let layer = entity_layer_by_role(schema, "npc_spawn")?;
    let mut keys: Vec<&Key> = project.map_documents.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    let mut best: Option<(Key, (i32, i32), usize)> = None;
    for key in keys {
        let map = &project.map_documents[key];
        let mut counts: BTreeMap<(i32, i32), usize> = BTreeMap::new();
        for record in entity_layer_records(map, &layer.key) {
            if let Some(tile) = entity_coord(&layer.fields, record) {
                *counts.entry(tile).or_insert(0) += 1;
            }
        }
        for (tile, count) in counts {
            if count >= 3 && best.as_ref().is_none_or(|(_, _, old)| count > *old) {
                best = Some((key.clone(), tile, count));
            }
        }
    }
    best
}

pub(super) fn find_chest_object_tile(project: &Project) -> Option<(Key, (i32, i32), i32)> {
    let schema = project.map_schema()?;
    let map_schema = schema.map.as_ref()?;
    let spec_def = map_model::spec_grid_def(schema)?;
    let object_key = map_schema.graphic_layers.get(1)?.key.clone();
    let mut keys: Vec<&Key> = project.map_documents.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let map = &project.map_documents[key];
        let Some(grid) = map.grid_layers.get(&spec_def.key) else {
            continue;
        };
        for row in &grid.rows {
            for tile in &row.tiles {
                if map_model::enum_value_i32(schema, &spec_def.enum_name, &tile.value) != 9 {
                    continue;
                }
                let graphic = map
                    .graphic_layers
                    .get(&object_key)
                    .and_then(|layer| layer.rows.iter().find(|graphic_row| graphic_row.y == row.y))
                    .and_then(|graphic_row| {
                        graphic_row
                            .tiles
                            .iter()
                            .find(|entry| entry.x == tile.x)
                            .map(|entry| entry.graphic)
                    })
                    .unwrap_or(0);
                if graphic > 0 {
                    return Some((key.clone(), (tile.x, row.y), graphic));
                }
            }
        }
    }
    None
}

/// Clicks the centre of main-toolbar button `index` (the flat toolbar starts
/// after its 9 px gripper; hidden buttons take no space).
pub(super) fn click_toolbar_button(h: &mut Harness<App>, index: usize) {
    let point = toolbar_button_point(h, index, false);
    h.click(point);
}

/// Clicks the drop-down arrow part of main-toolbar button `index`.
pub(super) fn click_toolbar_button_arrow(h: &mut Harness<App>, index: usize) {
    let point = toolbar_button_point(h, index, true);
    h.click(point);
}

fn toolbar_button_point(h: &mut Harness<App>, index: usize, arrow: bool) -> Point {
    let toolbar = h.app().toolbar;
    let rect = h.widget_rect(toolbar).expect("main toolbar is visible");
    let mut x = 9;
    for slot in 0..index {
        if h.ui()[toolbar].is_button_visible(slot) {
            x += crate::shell::toolbar::button_width(slot);
        }
    }
    let width = crate::shell::toolbar::button_width(index);
    let local_x = if arrow {
        x + crate::shell::toolbar::BUTTON_WIDTH + 5
    } else {
        x + width / 2
    };
    Point::new(rect.x + local_x, rect.y + 2 + 11)
}

/// Review output directory: `$EOSTUDIO_REVIEW_DIR` if set, else
/// `<workspace root>/target/review/`. Created on demand.
pub(super) fn review_dir() -> PathBuf {
    let dir = match std::env::var_os("EOSTUDIO_REVIEW_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("target/review"),
    };
    fs::create_dir_all(&dir).expect("create review directory");
    dir
}

/// Saves the app render to `<review dir>/<name>.png` for review.
///
/// Add new app tests to the matching area module under `crates/eostudio/src/tests/`
/// (for example `maps.rs`, `npcs.rs`, `schema_driven_m49.rs`), never to the old
/// single file, and keep screenshot names unique because tests run in parallel.
pub(super) fn save_app_screenshot(h: &mut Harness<App>, name: &str) {
    let path = review_dir().join(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create review directory");
    }
    h.render()
        .save_png(&path)
        .unwrap_or_else(|error| panic!("save {name}: {error}"));
}

pub(super) fn h_rect(
    h: &Harness<App>,
    viewport: Handle<bevel::Viewport<Msg, eostudio_render::gpu::SceneViewport>>,
) -> bevel::Rect {
    h.widget_rect(viewport).expect("map viewport visible")
}

/// The text currently in the main status bar's message panel.
pub(super) fn status_message_text(h: &mut Harness<App>) -> String {
    let status = h.app().status;
    h.ui()[status]
        .text(crate::shell::status::MESSAGE)
        .unwrap_or("")
        .to_owned()
}

pub(super) fn doc_index(h: &Harness<App>, doc: &DocKey) -> usize {
    h.app()
        .documents
        .iter()
        .position(|document| &document.key == doc)
        .expect("document open")
}

pub(super) fn f7_record_name(project: &Project, table: &str, key: &Key) -> String {
    let Some(schema) = project.schema(table) else {
        return key.as_str().to_owned();
    };
    let Some(field) = schema.fields.iter().find(|field| field.role(&Role::Name)) else {
        return key.as_str().to_owned();
    };
    let Some(record) = project.tables.get(table).and_then(|table| table.get(key)) else {
        return key.as_str().to_owned();
    };
    match record.get(&field.name) {
        Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
        _ => key.as_str().to_owned(),
    }
}

pub(super) fn f7_find_graphic_record(
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    table: &str,
) -> Key {
    let records = project.tables.get(table).expect("record table");
    let mut keys: Vec<&Key> = records.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    keys.into_iter()
        .find(|key| {
            let Some(spec) = crate::tooltips::record_image_spec(project, source, table, key) else {
                return false;
            };
            source.pixels(spec.bitmap).is_some_and(|image| {
                image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
            })
        })
        .cloned()
        .unwrap_or_else(|| panic!("a {table} record with a visible graphic"))
}

pub(super) fn f7_tree_node_point(
    h: &mut Harness<App>,
    tree: Handle<bevel::TreeView<Msg>>,
    target: bevel::NodeId,
) -> Point {
    let rect = h.widget_rect(tree).expect("project tree visible");
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    for y in (0..rect.height).step_by(2) {
        for x in (0..rect.width).step_by(4) {
            if h.ui()[tree].hit_test(Point::new(x, y), font.as_ref(), &metrics) == Some(target) {
                return Point::new(rect.x + x, rect.y + y);
            }
        }
    }
    panic!("tree node is not visible in the tree viewport");
}

pub(super) fn f7_hover_tree_record(
    h: &mut Harness<App>,
    project: &Project,
    table: &str,
    key: &Key,
) -> (bevel::NodeId, Point) {
    let name = f7_record_name(project, table, key);
    let haystacks = goto_haystacks(project);
    let filter = unique_name_filter(&name, &haystacks).unwrap_or_else(|| key.as_str().to_owned());
    h.send(Msg::Tree(TreeMsg::FilterChanged(filter)));
    let tree = h.app().project_tree;
    let node_key = format!("record:{table}:{}", key.as_str());
    let node = h.ui()[tree]
        .find(&node_key)
        .unwrap_or_else(|| panic!("tree row for {node_key} after filtering"));
    let point = f7_tree_node_point(h, tree, node);
    (node, point)
}

pub(super) fn picker_used_signature(h: &mut Harness<App>, picker_used: Handle<Label>) -> String {
    let links: Vec<Handle<bevel::LinkLabel<Msg>>> = h
        .app()
        .gfx_picker
        .as_ref()
        .expect("picker open")
        .usage_links
        .clone();
    let captions: Vec<String> = links
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    format!("{}|{}", h.ui()[picker_used].caption(), captions.join("|"))
}

pub(super) fn m46_find_shop_npc(project: &Project) -> Option<Key> {
    let npcs = project.tables.get("npcs")?;
    let mut keys: Vec<&Key> = npcs.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let record = &npcs[key];
        if !matches!(record.get("type"), Some(Value::Enum(value)) if value == "Shop") {
            continue;
        }
        if let Some(Value::Ref(RefValue::Key(shop_key))) = record.get("behavior_id")
            && project
                .tables
                .get("shops")
                .is_some_and(|shops| shops.contains_key(shop_key))
        {
            return Some(key.clone());
        }
    }
    None
}

pub(super) fn m46_find_monster_with_drops(project: &Project) -> Option<Key> {
    let npcs = project.tables.get("npcs")?;
    let drops = project.attached.get("drops")?;
    let mut keys: Vec<&Key> = npcs.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let record = &npcs[key];
        let combat = matches!(
            record.get("type"),
            Some(Value::Enum(value))
                if matches!(
                    value.as_str(),
                    "Passive" | "Aggressive" | "Reserved3" | "Reserved4" | "Reserved5"
                )
        );
        if !combat {
            continue;
        }
        let has_drops = drops.get(key).into_iter().flatten().any(
            |record| matches!(record.get("drops"), Some(Value::List(rows)) if !rows.is_empty()),
        );
        if has_drops {
            return Some(key.clone());
        }
    }
    None
}

pub(super) fn m46_find_heal_spell(project: &Project) -> Option<Key> {
    let spells = project.tables.get("spells")?;
    let mut keys: Vec<&Key> = spells.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    keys.into_iter()
        .find(|key| {
            let record = &spells[*key];
            matches!(record.get("type"), Some(Value::Enum(value)) if value == "Heal")
                && matches!(record.get("hp_heal"), Some(Value::Int(value)) if *value > 0)
        })
        .cloned()
}

pub(super) fn m46_show_tooltip(
    h: &mut Harness<App>,
    project: &Project,
    table: &str,
    key: &Key,
) -> Vec<String> {
    let (node, point) = f7_hover_tree_record(h, project, table, key);
    let tip = h
        .app()
        .tree
        .tooltip_for_node(node)
        .expect("tree tooltip content");
    let lines = tip.lines().to_vec();
    h.pointer_move(point);
    h.run_timers_after(Duration::from_millis(700));
    assert!(h.ui().has_tooltip(), "tooltip shown for {table}/{key}");
    assert_eq!(
        h.ui().tooltip_text(),
        Some(lines.join("\n").as_str()),
        "hovered tooltip text for {table}/{key}"
    );
    lines
}

/// The centre of row `row` in an open combo box's popup list, in desktop coordinates.
pub(super) fn combo_popup_row_point(
    h: &mut Harness<App>,
    combo: bevel::Handle<bevel::ComboBox<Msg>>,
    row: usize,
) -> Point {
    let popup = h.ui().popup_rect(0).expect("combo list popup is open");
    let count = h.ui()[combo].len();
    assert!(row < count, "combo has row {row} of {count}");
    let shown = count.clamp(1, 8) as i32;
    let row_height = (popup.height - 2) / shown;
    assert!(row_height > 0, "combo rows have a positive height");
    let client = h
        .form_client_rect(h.app().form)
        .expect("main form client rect");
    Point::new(
        client.x + popup.x + popup.width / 2,
        client.y + popup.y + 1 + row as i32 * row_height + row_height / 2,
    )
}

/// Opens `combo` with a real mouse click on its field and checks the list is down.
pub(super) fn open_combo_with_mouse(
    h: &mut Harness<App>,
    combo: bevel::Handle<bevel::ComboBox<Msg>>,
) {
    let r = h.widget_rect(combo).expect("combo visible");
    h.click(Point::new(r.x + r.width / 2, r.y + r.height / 2));
    h.paint();
    assert!(
        h.ui()[combo].is_dropped_down(),
        "clicking the combo opens its list"
    );
}

pub(super) fn g1_import_project(
    label: &str,
) -> Option<(Harness<App>, TempDir, TestHooks, std::sync::Arc<Project>)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let project = h.app().open.as_ref().unwrap().project.clone();
    Some((h, temp, hooks, project))
}

/// Like [`g1_import_project`], with independent files for tests that let another
/// program rewrite files while the app's watcher is running.
pub(super) fn g1_import_project_full(
    label: &str,
) -> Option<(Harness<App>, TempDir, TestHooks, std::sync::Arc<Project>)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    import_test_project_with_client_full(&server, &client_dir, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let project = h.app().open.as_ref().unwrap().project.clone();
    Some((h, temp, hooks, project))
}

pub(super) fn g1_character_pixels(
    scene: &eostudio_render::Scene,
    source: &crate::bitmap_source::AppBitmapSource,
    ground: Option<BitmapRef>,
    width: u32,
    height: u32,
) -> Vec<(u32, u32)> {
    let stage_scene =
        crate::iso_stage::iso_stage(source, ground, width as i32, height as i32).scene;
    let full = eostudio_render::rasterise(
        scene,
        source,
        width,
        height,
        eostudio_render::Camera::identity(),
    );
    let base = eostudio_render::rasterise(
        &stage_scene,
        source,
        width,
        height,
        eostudio_render::Camera::identity(),
    );
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let at = ((y * width + x) * 4) as usize;
            if full.pixels[at..at + 4] != base.pixels[at..at + 4] {
                pixels.push((x, y));
            }
        }
    }
    pixels
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CentreTileAnchor {
    /// Characters stand on the tile, feet at the bottom of their art.
    Feet,
    /// NPCs stand on the preset's NPC anchor plus their graphic offset.
    NpcFeet(i64),
    /// Ground items are drawn centred on the tile diamond.
    Centred,
}

pub(super) fn assert_character_on_centre_tile(
    scene: &eostudio_render::Scene,
    source: &crate::bitmap_source::AppBitmapSource,
    ground: Option<BitmapRef>,
    width: u32,
    height: u32,
    anchor_kind: CentreTileAnchor,
    label: &str,
) {
    let pixels = g1_character_pixels(scene, source, ground, width, height);
    assert!(!pixels.is_empty(), "{label}: preview has character pixels");
    let min_x = pixels.iter().map(|(x, _)| *x).min().unwrap();
    let max_x = pixels.iter().map(|(x, _)| *x).max().unwrap();
    let min_y = pixels.iter().map(|(_, y)| *y).min().unwrap();
    let max_y = pixels.iter().map(|(_, y)| *y).max().unwrap();
    let anchor = crate::iso_stage::stage_anchor(width as i32, height as i32);
    let centre = (anchor.0 + 32, anchor.1 + 16);
    let mid_x = (min_x + max_x) as f32 / 2.0;
    let mid_y = (min_y + max_y) as f32 / 2.0;
    match anchor_kind {
        CentreTileAnchor::Feet => {
            let tables = source.client_tables();
            let character_anchor =
                tables.place(eostudio_core::client_tables::PlaceId::CharacterAnchor);
            // The original anchor was (+32, -32) from the tile origin; a preset
            // with a different anchor shifts the same art by that difference.
            let expected_x = centre.0 + character_anchor.x - 32;
            let expected_y = centre.1 + character_anchor.y + 32;
            let lowest: Vec<u32> = pixels
                .iter()
                .filter(|(_, y)| *y == max_y)
                .map(|(x, _)| *x)
                .collect();
            let feet_min = *lowest.iter().min().unwrap();
            let feet_max = *lowest.iter().max().unwrap();
            let feet_mid = (feet_min + feet_max) as f32 / 2.0;
            assert!(
                (feet_mid - expected_x as f32).abs() <= 4.0,
                "{label}: character feet x {feet_min}..={feet_max} centered at {feet_mid},          preset character anchor at {expected_x}"
            );
            for x in &lowest {
                let dx = (*x as i32 - centre.0).abs();
                let dy = (max_y as i32 - centre.1).abs();
                assert!(
                    dx + 2 * dy <= 33,
                    "{label}: lowest character pixel ({x}, {max_y}) is outside the center diamond"
                );
            }
            assert!(
                abs_diff_i32(max_y as i32, expected_y) <= 16,
                "{label}: lowest row {max_y} lies inside the preset center diamond vertically (expected {expected_y})"
            );
        }
        CentreTileAnchor::NpcFeet(_graphic) => {
            let tables = source.client_tables();
            let npc_anchor = tables.place(eostudio_core::client_tables::PlaceId::NpcAnchor);
            // The original 0.3.x anchor is (+31, +40) from the tile origin;
            // a preset with a different anchor shifts the same art by the
            // difference while keeping the original sprite bounding checks.
            let expected_x = centre.0 + npc_anchor.x - 31;
            let expected_y = centre.1 + npc_anchor.y - 40;
            let lowest: Vec<u32> = pixels
                .iter()
                .filter(|(_, y)| *y == max_y)
                .map(|(x, _)| *x)
                .collect();
            let feet_min = *lowest.iter().min().unwrap();
            let feet_max = *lowest.iter().max().unwrap();
            let feet_mid = (feet_min + feet_max) as f32 / 2.0;
            assert!(
                (feet_mid - expected_x as f32).abs() <= 4.0,
                "{label}: NPC feet x {feet_min}..={feet_max} centered at {feet_mid},          preset NPC anchor at {expected_x}"
            );
            for x in &lowest {
                let dx = (*x as i32 - expected_x).abs();
                let dy = (max_y as i32 - expected_y).abs();
                assert!(
                    dx + 2 * dy <= 33,
                    "{label}: lowest NPC pixel ({x}, {max_y}) is outside the preset center diamond"
                );
            }
            assert!(
                abs_diff_i32(max_y as i32, expected_y) <= 16,
                "{label}: lowest NPC row {max_y} lies inside the preset center diamond"
            );
        }
        CentreTileAnchor::Centred => {
            assert!(
                (mid_x - centre.0 as f32).abs() <= 4.0,
                "{label}: ground item bbox x {min_x}..={max_x} centered at {mid_x},          center tile diamond at {centre:?}"
            );
            assert!(
                (mid_y - centre.1 as f32).abs() <= 4.0,
                "{label}: ground item bbox y {min_y}..={max_y} centered at {mid_y},          center tile diamond at {centre:?}"
            );
            assert!(
                min_x as i32 <= centre.0
                    && max_x as i32 >= centre.0
                    && min_y as i32 <= centre.1
                    && max_y as i32 >= centre.1,
                "{label}: ground item bbox x {min_x}..={max_x} y {min_y}..={max_y} does not cover center tile {centre:?}"
            );
        }
    }
}

pub(super) fn abs_diff_i32(left: i32, right: i32) -> i32 {
    (left - right).abs()
}

pub(super) fn assert_iso_fills_view(
    scene: &eostudio_render::Scene,
    source: &crate::bitmap_source::AppBitmapSource,
    width: u32,
    height: u32,
    label: &str,
) {
    let image = eostudio_render::rasterise(
        scene,
        source,
        width,
        height,
        eostudio_render::Camera::identity(),
    );
    let clear = scene.clear.unwrap_or([0, 0, 0]);
    let mut coords = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let at = ((y * width + x) * 4) as usize;
            if image.pixels[at] == clear[0]
                && image.pixels[at + 1] == clear[1]
                && image.pixels[at + 2] == clear[2]
            {
                coords.push((x, y));
            }
        }
    }
    assert!(
        coords.is_empty(),
        "{label}: iso ground covers the whole viewport; first clear pixels {:?}",
        &coords[..coords.len().min(12)]
    );
}

// ---------------------------------------------------------------------------
// M4.6 R1: record editor fixes
// ---------------------------------------------------------------------------

pub(super) fn m46_item_for_screenshot(project: &Project) -> Key {
    if let Some(items) = project.tables.get("items") {
        for (key, record) in items {
            if matches!(record.get("type"), Some(Value::Enum(variant)) if variant == "Weapon")
                && matches!(record.get("graphic_id"), Some(Value::Int(value)) if *value > 0)
                && matches!(record.get("name"), Some(Value::Str(name)) if !name.trim().is_empty())
            {
                return key.clone();
            }
        }
    }
    item_for_ref_test(project)
}

pub(super) fn m46_npc_with_graphic(project: &Project, graphic: i64) -> Option<Key> {
    let npcs = project.tables.get("npcs")?;
    npcs.iter().find_map(|(key, record)| {
        matches!(record.get("graphic_id"), Some(Value::Int(value)) if *value == graphic)
            .then(|| key.clone())
    })
}

pub(super) fn g2_find_item_with_type(project: &Project, slot: &str) -> Option<(Key, String, i64)> {
    let mut keys: Vec<&Key> = project.tables.get("items")?.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let record = &project.tables["items"][key];
        let is_type = matches!(record.get("type"), Some(Value::Enum(name)) if name == slot);
        if !is_type {
            continue;
        }
        let Some(Value::Int(spec)) = record.get("spec1") else {
            continue;
        };
        if *spec <= 0 {
            continue;
        }
        let name = match record.get("name") {
            Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
            _ => key.as_str().to_owned(),
        };
        return Some((key.clone(), name, *spec));
    }
    None
}

pub(super) fn g2_find_item_with_graphic(project: &Project) -> Option<(Key, String, i64)> {
    let mut keys: Vec<&Key> = project.tables.get("items")?.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let record = &project.tables["items"][key];
        let Some(Value::Int(graphic)) = record.get("graphic_id") else {
            continue;
        };
        if *graphic <= 0 {
            continue;
        }
        let name = match record.get("name") {
            Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
            _ => key.as_str().to_owned(),
        };
        return Some((key.clone(), name, *graphic));
    }
    None
}

pub(super) fn g2_find_npc_with_graphic(project: &Project) -> Option<(Key, String, i64)> {
    let mut keys: Vec<&Key> = project.tables.get("npcs")?.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let record = &project.tables["npcs"][key];
        let Some(Value::Int(graphic)) = record.get("graphic_id") else {
            continue;
        };
        if *graphic <= 0 {
            continue;
        }
        let name = match record.get("name") {
            Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
            _ => key.as_str().to_owned(),
        };
        return Some((key.clone(), name, *graphic));
    }
    None
}

pub(super) fn g2_find_spell_with_graphics(project: &Project) -> Option<(Key, String, i64, i64)> {
    let mut keys: Vec<&Key> = project.tables.get("spells")?.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let record = &project.tables["spells"][key];
        let (Some(Value::Int(icon)), Some(Value::Int(graphic))) =
            (record.get("icon_id"), record.get("graphic_id"))
        else {
            continue;
        };
        if *icon <= 0 || *graphic <= 0 {
            continue;
        }
        let name = match record.get("name") {
            Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
            _ => key.as_str().to_owned(),
        };
        return Some((key.clone(), name, *icon, *graphic));
    }
    None
}

pub(super) fn g2_map_name(project: &Project, key: &Key) -> String {
    let map = &project.map_documents[key];
    let Some(schema) = project.map_schema() else {
        return key.as_str().to_owned();
    };
    map_display_name(key, map, schema)
}

/// Independent scan of the map graphic layers for `resource`: one entry per
/// map at the first row-major tile, sorted by map key.
pub(super) fn g2_expected_map_usage(
    project: &Project,
    file: &str,
    resource: u32,
) -> Vec<(Key, String, i32, i32)> {
    let Some(schema) = project.map_schema() else {
        return Vec::new();
    };
    let layers = gfx_usage::library_map_layers(schema, file).unwrap_or_default();
    let definitions = schema
        .map
        .as_ref()
        .map(|map| map.graphic_layers.clone())
        .unwrap_or_default();
    let mut keys: Vec<&Key> = project.map_documents.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    let mut out = Vec::new();
    for key in keys {
        let map = &project.map_documents[key];
        let mut best: Option<(i32, i32)> = None;
        for &layer_index in &layers {
            let Some(def) = definitions.get(layer_index) else {
                continue;
            };
            let Some(layer) = map.graphic_layers.get(&def.key) else {
                continue;
            };
            for row in &layer.rows {
                for tile in &row.tiles {
                    if tile.graphic < 1
                        || i64::from(tile.graphic) + i64::from(def.resource_offset)
                            != i64::from(resource)
                    {
                        continue;
                    }
                    let position = (tile.x, row.y);
                    if best.is_none_or(|old| (position.1, position.0) < (old.1, old.0)) {
                        best = Some(position);
                    }
                }
            }
        }
        if let Some((x, y)) = best {
            out.push((key.clone(), g2_map_name(project, key), x, y));
        }
    }
    out
}

pub(super) fn g2_assert_picker_buttons_inside(h: &Harness<App>) {
    let picker = h.app().gfx_picker.as_ref().expect("picker open");
    let client = h.form_client_rect(picker.form).expect("picker client rect");
    let ok = h.widget_rect(picker.ok_button).expect("OK button visible");
    let cancel = h
        .widget_rect(picker.cancel_button)
        .expect("Cancel button visible");
    for (name, rect) in [("OK", ok), ("Cancel", cancel)] {
        assert!(
            rect.x >= client.x
                && rect.y >= client.y
                && rect.right() <= client.right()
                && rect.bottom() <= client.bottom(),
            "{name} button {rect:?} must lie inside dialog client {client:?}"
        );
    }
    let used = h
        .widget_rect(picker.used_scroll)
        .expect("used-by scroll box visible");
    assert_eq!(used.height, 88, "used-by list keeps a fixed ~4-row height");
}

pub(super) fn g2_wait_usage_icons(h: &mut Harness<App>, keys: &[ThumbKey]) {
    if keys.is_empty() {
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let ready = h
            .app()
            .ref_ui
            .service
            .as_ref()
            .is_some_and(|service| keys.iter().all(|key| service.get(key).is_some()));
        if ready {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for usage link icon thumbnails"
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    // Drain the ThumbReady messages into the link widgets.
    let drain_deadline = Instant::now() + Duration::from_secs(30);
    loop {
        while h.wait_for_message(Duration::ZERO) {}
        let pending = h
            .app()
            .ref_ui
            .service
            .as_ref()
            .map_or(0, |service| service.pending_len());
        if pending == 0 {
            if !h.wait_for_message(Duration::from_millis(100)) {
                while h.wait_for_message(Duration::ZERO) {}
                return;
            }
            continue;
        }
        assert!(
            Instant::now() < drain_deadline,
            "timed out draining usage link thumbnails ({pending} pending)"
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
}

pub(super) fn g2_index_usage_first(
    project: &Project,
    index: &MapUsageIndex,
    file: &str,
) -> Option<u32> {
    gfx_lib::group_entries(file, &project.gfx_ids(file))
        .into_iter()
        .map(|entry| entry.id)
        .find(|resource| !index.usage(file, *resource).is_empty())
}

pub(super) fn u1_find_npc_with_drops_and_talk(project: &Project) -> Option<Key> {
    let npcs = project.tables.get("npcs")?;
    let drops = project.attached.get("drops")?;
    let talk = project.attached.get("talk")?;
    for key in npcs.keys() {
        let has_drops = drops
            .get(key)
            .and_then(|records| records.first())
            .and_then(|record| record.get("drops"))
            .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()));
        let has_talk = talk
            .get(key)
            .and_then(|records| records.first())
            .and_then(|record| record.get("messages"))
            .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()));
        if has_drops && has_talk {
            return Some(key.clone());
        }
    }
    None
}

pub(super) fn u1_find_skill_master(project: &Project) -> Option<(Key, usize)> {
    let masters = project.tables.get("skill_masters")?;
    for (key, record) in masters {
        let Some(Value::List(rows)) = record.get("skills") else {
            continue;
        };
        for (index, row) in rows.iter().enumerate() {
            if let Value::Struct(skill) = row
                && matches!(skill.get("skill_id"), Some(Value::Ref(RefValue::Key(_))))
            {
                return Some((key.clone(), index));
            }
        }
    }
    None
}

pub(super) fn u1_find_shop_with_trades_and_crafts(project: &Project) -> Option<(Key, usize)> {
    let shops = project.tables.get("shops")?;
    for (key, record) in shops {
        let trades_nonempty =
            matches!(record.get("trades"), Some(Value::List(rows)) if !rows.is_empty());
        let Some(Value::List(crafts)) = record.get("crafts") else {
            continue;
        };
        if !trades_nonempty {
            continue;
        }
        for (index, craft) in crafts.iter().enumerate() {
            let Value::Struct(craft) = craft else {
                continue;
            };
            let Some(Value::List(ingredients)) = craft.get("ingredients") else {
                continue;
            };
            if ingredients.len() >= 4
                && ingredients.iter().any(|ingredient| match ingredient {
                    Value::Struct(row) => {
                        matches!(row.get("item_id"), Some(Value::Ref(RefValue::Key(_))))
                            && matches!(row.get("amount"), Some(Value::Int(value)) if *value > 0)
                    }
                    _ => false,
                })
            {
                return Some((key.clone(), index));
            }
        }
    }
    None
}

pub(super) fn u1_find_inn_with_map(project: &Project) -> Option<Key> {
    let inns = project.tables.get("inns")?;
    for (key, record) in inns {
        if let Some(Value::Ref(RefValue::Key(map_key))) = record.get("spawn_map")
            && project.map_documents.contains_key(map_key)
        {
            return Some(key.clone());
        }
    }
    inns.keys().next().cloned()
}

pub(super) fn u1_assert_skill_master_layout(
    h: &mut Harness<App>,
    doc: &DocKey,
    label: &str,
) -> (i32, i32) {
    h.paint();
    h.paint();
    let editor = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("skill master editor")
        .clone();
    assert!(
        editor.tab_captions().is_empty(),
        "{label}: skill master has no tabs: {:?}",
        editor.tab_captions()
    );
    let scroll = editor.scroll;
    h.ui()[scroll].set_scroll_position(Point::new(0, 1000));
    h.paint();
    assert_eq!(
        h.ui()[scroll].scroll_position().y,
        0,
        "{label}: skill master does not need vertical scrolling"
    );
    let scroll_rect = h.widget_rect(scroll).expect("master scroll visible");
    let md = editor
        .master_details
        .get(&FieldPath::new("skills"))
        .expect("skills master-detail ui");
    let detail_group = md.detail_group;
    let detail_rect = h.widget_rect(detail_group).expect("detail group visible");
    assert!(
        detail_rect.y >= scroll_rect.y && detail_rect.bottom() <= scroll_rect.bottom(),
        "{label}: detail pane {detail_rect:?} inside scroll client {scroll_rect:?}"
    );
    let list_grid = md.list_grid;
    let grid_rect = h.widget_rect(list_grid).expect("skills grid visible");
    assert!(
        grid_rect.y >= scroll_rect.y && grid_rect.bottom() <= scroll_rect.bottom(),
        "{label}: skills grid {grid_rect:?} inside scroll client {scroll_rect:?}"
    );
    assert!(
        grid_rect.height >= 130,
        "{label}: skills list is large ({} px tall)",
        grid_rect.height
    );
    for cell in &md.detail_cells {
        let label_rect = h.widget_rect(cell.label).expect("detail label visible");
        assert!(
            label_rect.x >= detail_rect.x
                && label_rect.y >= detail_rect.y
                && label_rect.right() <= detail_rect.right()
                && label_rect.bottom() <= detail_rect.bottom(),
            "{label}: detail label {:?} outside detail pane {detail_rect:?}",
            label_rect
        );
        if let Some(binding) = editor.fields.get(&cell.path) {
            match binding {
                crate::editor::record::FieldBinding::IntSpin { widget } => {
                    let rect = h.widget_rect(*widget).expect("detail field visible");
                    assert!(
                        rect.x >= detail_rect.x
                            && rect.y >= detail_rect.y
                            && rect.right() <= detail_rect.right()
                            && rect.bottom() <= detail_rect.bottom(),
                        "{label}: detail field {:?} outside detail pane {detail_rect:?}",
                        rect
                    );
                }
                crate::editor::record::FieldBinding::IntEdit { widget } => {
                    let rect = h.widget_rect(*widget).expect("detail field visible");
                    assert!(
                        rect.x >= detail_rect.x
                            && rect.y >= detail_rect.y
                            && rect.right() <= detail_rect.right()
                            && rect.bottom() <= detail_rect.bottom(),
                        "{label}: detail field {:?} outside detail pane {detail_rect:?}",
                        rect
                    );
                }
                crate::editor::record::FieldBinding::Ref { field } => {
                    for (name, rect) in [
                        ("focus", h.widget_rect(field.focus)),
                        ("drop", h.widget_rect(field.drop)),
                    ] {
                        let rect = rect.expect("detail ref visible");
                        assert!(
                            rect.x >= detail_rect.x
                                && rect.y >= detail_rect.y
                                && rect.right() <= detail_rect.right()
                                && rect.bottom() <= detail_rect.bottom(),
                            "{label}: detail ref {name} {rect:?} outside detail pane {detail_rect:?}"
                        );
                    }
                }
                _ => {}
            }
        }
    }
    let requires_button = md
        .detail_lists
        .iter()
        .find(|list| list.field.name == "skill_requirements")
        .map(|list| list.button)
        .expect("Required spells button");
    let button_rect = h
        .widget_rect(requires_button)
        .expect("Required spells button visible");
    assert!(
        button_rect.y >= detail_rect.y
            && button_rect.bottom() <= detail_rect.bottom()
            && button_rect.bottom() <= scroll_rect.bottom(),
        "{label}: Required spells button {button_rect:?} inside detail pane {detail_rect:?}"
    );
    assert!(
        h.ui()[requires_button]
            .caption()
            .starts_with("Required spells ("),
        "{label}: Required spells button shows a count: {}",
        h.ui()[requires_button].caption()
    );
    (grid_rect.width, grid_rect.height)
}

/// Opens a top-level main-menu item by its access key on every platform. F10 enters
/// menu-bar mode first, so macOS does not treat Option+letter as typing in the
/// focused editor.
pub(super) fn open_main_menu(h: &mut Harness<App>, letter: char) {
    h.press_key(InputKey::F(10), Modifiers::NONE);
    h.press_key(InputKey::Char(letter), Modifiers::NONE);
}

pub(super) fn m47_v1_close_menus(h: &mut Harness<App>) {
    let mut guard = 0;
    while !h.menu_items().is_empty() && guard < 6 {
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
        guard += 1;
    }
}

pub(super) fn m47_v1_sorted_keys(project: &Project, table: &str) -> Vec<Key> {
    let Some(records) = project.tables.get(table) else {
        return Vec::new();
    };
    let mut keys: Vec<Key> = records.keys().cloned().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    keys
}

pub(super) fn m47_v1_find_by_enum(
    project: &Project,
    table: &str,
    field: &str,
    variant: &str,
) -> Option<Key> {
    let records = project.tables.get(table)?;
    m47_v1_sorted_keys(project, table).into_iter().find(|key| {
        matches!(
            records.get(key).and_then(|record| record.get(field)),
            Some(Value::Enum(value)) if value == variant
        )
    })
}

pub(super) fn m47_v1_npc_has_attachment(
    project: &Project,
    key: &Key,
    attachment: &str,
    list_field: &str,
) -> bool {
    project
        .attached
        .get(attachment)
        .and_then(|owners| owners.get(key))
        .and_then(|records| records.first())
        .and_then(|record| record.get(list_field))
        .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()))
}

pub(super) fn m47_v1_find_npc_by_type(project: &Project, variant: &str) -> Option<Key> {
    let npcs = project.tables.get("npcs")?;
    let matches: Vec<Key> = m47_v1_sorted_keys(project, "npcs")
        .into_iter()
        .filter(|key| {
            matches!(
                npcs.get(key).and_then(|record| record.get("type")),
                Some(Value::Enum(value)) if value == variant
            )
        })
        .collect();
    matches
        .iter()
        .find(|key| {
            m47_v1_npc_has_attachment(project, key, "drops", "drops")
                && m47_v1_npc_has_attachment(project, key, "talk", "messages")
        })
        .or_else(|| {
            matches
                .iter()
                .find(|key| m47_v1_npc_has_attachment(project, key, "drops", "drops"))
        })
        .or_else(|| {
            matches
                .iter()
                .find(|key| m47_v1_npc_has_attachment(project, key, "talk", "messages"))
        })
        .or_else(|| matches.first())
        .cloned()
}

pub(super) fn m47_v1_open_record(h: &mut Harness<App>, table: &str, key: &Key) -> DocKey {
    let doc = DocKey::Record {
        table: table.to_owned(),
        key: key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    doc
}

pub(super) fn m47_v1_select_tab(h: &mut Harness<App>, doc: &DocKey, caption: &str) -> bool {
    let Some(index) = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| {
            editor.tab_captions().iter().position(|candidate| {
                candidate == caption || candidate.starts_with(&format!("{caption} ("))
            })
        })
    else {
        return false;
    };
    h.send(Msg::Editor(EditorMsg::TabSelected {
        doc: doc.clone(),
        index,
    }));
    h.paint();
    true
}

pub(super) fn m47_v1_tree_clear_filter(h: &mut Harness<App>) {
    h.send(Msg::Tree(TreeMsg::FilterChanged(String::new())));
    h.paint();
}

pub(super) fn m47_v1_tree_set_filter(h: &mut Harness<App>, query: &str) {
    h.send(Msg::Tree(TreeMsg::FilterChanged(query.to_owned())));
    h.paint();
}

pub(super) fn m47_v1_tree_point(h: &mut Harness<App>, target: bevel::NodeId) -> Option<Point> {
    let tree = h.app().project_tree;
    let rect = h.widget_rect(tree)?;
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    for y in (0..rect.height).step_by(2) {
        for x in (0..rect.width).step_by(4) {
            if h.ui()[tree].hit_test(Point::new(x, y), font.as_ref(), &metrics) == Some(target) {
                return Some(Point::new(rect.x + x, rect.y + y));
            }
        }
    }
    None
}

pub(super) fn m47_v1_open_map(h: &mut Harness<App>, key: &Key) -> DocKey {
    let doc = DocKey::Map(key.clone());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    doc
}

pub(super) fn m47_v1_map_doc<'a>(
    h: &'a Harness<App>,
    doc: &DocKey,
) -> Option<&'a crate::map_doc::MapDocument> {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.map.as_ref())
}

pub(super) fn m47_v1_map_tile_point(
    h: &Harness<App>,
    doc: &DocKey,
    tile: (i32, i32),
) -> Option<(Point, bevel::Rect)> {
    let map = m47_v1_map_doc(h, doc)?;
    let rect = h.widget_rect(map.viewport)?;
    let (sx, sy) = map.tile_screen_point(tile);
    Some((Point::new(rect.x + sx, rect.y + sy), rect))
}

pub(super) fn m47_v1_open_gfx(h: &mut Harness<App>, file: &str) -> DocKey {
    let doc = DocKey::Gfx(file.to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    w2_settle_thumbs(h);
    h.paint();
    if let Some(gfx) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gfx.as_ref())
        && gfx.selected.is_none()
        && !gfx.visible.is_empty()
    {
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: doc.clone(),
            row: 0,
        }));
        h.paint();
    }
    doc
}

pub(super) fn m47_v1_close_all_docs(h: &mut Harness<App>) {
    h.send(Msg::Document(DocumentMsg::CloseAll));
    h.paint();
}

// ---------------------------------------------------------------------------
// M4.7 W2: compact record editors, graphic thumbnails, drops grid, spell stage
// ---------------------------------------------------------------------------

pub(super) fn w2_editor(h: &Harness<App>, doc: &DocKey) -> crate::editor::record::RecordEditor {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("record editor")
        .clone()
}

pub(super) fn w2_settle_thumbs(h: &mut Harness<App>) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        while h.wait_for_message(Duration::ZERO) {}
        let pending = h
            .app()
            .ref_ui
            .service
            .as_ref()
            .map_or(0, |service| service.pending_len())
            + h.app().tree.pending_count()
            + h.app().search_state.pending_thumbs.len()
            + h.app().find.pending_count();
        if pending == 0 {
            if !h.wait_for_message(Duration::from_millis(100)) {
                while h.wait_for_message(Duration::ZERO) {}
                return;
            }
            continue;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for thumbnails ({pending} pending)"
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
}

pub(super) fn w2_close_all(h: &mut Harness<App>) {
    h.send(Msg::Document(DocumentMsg::CloseAll));
    h.paint();
}

pub(super) fn w2_scroll_top(h: &mut Harness<App>, doc: &DocKey) {
    if let Some(scroll) = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .map(|editor| editor.scroll)
    {
        h.ui()[scroll].set_scroll_position(Point::new(0, 0));
        h.paint();
    }
}

pub(super) fn m48_c_leaf_screen_point(
    h: &Harness<App>,
    doc: &DocKey,
    tile: (i32, i32),
    position: usize,
    total: usize,
) -> Option<Point> {
    let map = m47_v1_map_doc(h, doc)?;
    let rect = h.widget_rect(map.viewport)?;
    let (sx, sy) = map.tile_screen_point(tile);
    let offset = eostudio_render::map::stack_offset(position, total);
    let zoom = f64::from(map.zoom.max(1)) / 100.0;
    Some(Point::new(
        rect.x + sx + (f64::from(offset.0) * zoom).round() as i32,
        rect.y + sy + (f64::from(offset.1) * zoom).round() as i32,
    ))
}

/// Maximises the main window on the headless desktop through its own system
/// menu (Alt+Space, End, Up, Enter).
///
/// The virtual desktop cascades normal windows from (8, 8), so a window sized
/// to the desktop used to run 8 px past its right and bottom edges and clip the
/// status bar in review captures. A maximized virtual window fills the desktop
/// exactly (`layouts` uses the desktop rect).
pub(super) fn maximize_main_form(h: &mut Harness<App>) {
    let form = h.app().form;
    if h.form_state(form) == Some("maximized") {
        return;
    }
    h.press_key(InputKey::Space, Modifiers::ALT);
    h.press_key(InputKey::End, Modifiers::NONE);
    h.press_key(InputKey::Up, Modifiers::NONE);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    h.paint();
    assert_eq!(
        h.form_state(form),
        Some("maximized"),
        "the main window maximizes on the headless desktop"
    );
}

/// Asserts the maximised main window covers the whole `width`x`height`
/// desktop and the status bar sits completely inside it.
pub(super) fn assert_main_window_fills(h: &Harness<App>, width: u32, height: u32) {
    let form = h.app().form;
    let rect = h.form_rect(form).expect("the main form is laid out");
    assert_eq!(
        (rect.x, rect.y, rect.width, rect.height),
        (0, 0, width as i32, height as i32),
        "the main window fills the {width}x{height} desktop"
    );
    let status = h.app().status;
    let status_rect = h
        .widget_rect(status)
        .expect("the status bar is visible inside the main window");
    assert!(
        status_rect.x >= 0
            && status_rect.y >= 0
            && status_rect.right() <= width as i32
            && status_rect.bottom() <= height as i32,
        "the status bar stays inside the {width}x{height} window: {status_rect:?}"
    );
    assert!(
        status_rect.height > 0,
        "the status bar has a visible height: {status_rect:?}"
    );
}

/// Opens a fresh imported test project at `width`x`height` and settles the
/// responsive dock/editor layout, for the W1 layout tests.
pub(super) fn open_review_project(
    label: &str,
    width: i32,
    height: i32,
) -> Option<(Harness<App>, TempDir, TestHooks, Project)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, width, height)
    };
    maximize_main_form(&mut h);
    h.paint();
    h.paint();
    Some((h, temp, hooks, project))
}

/// Asserts a record editor has no clipped controls, readable fields, a
/// bottom-anchored help strip, a tab body filling the space above it, and
/// fills the document area.
pub(super) fn assert_editor_layout_fits(h: &mut Harness<App>, doc: &DocKey, label: &str) {
    h.paint();
    h.paint();
    let editor = w2_editor(h, doc);
    let violations = editor.layout_violations(h.ui(), 4);
    assert!(
        violations.is_empty(),
        "{label}: layout violations: {violations:#?}"
    );
    let readability = editor.readability_violations(h.ui(), 120);
    assert!(
        readability.is_empty(),
        "{label}: readability violations: {readability:#?}"
    );
    let root = h.widget_rect(editor.root).expect("editor root visible");
    let help = h.widget_rect(editor.help_pane);
    let scroll = h
        .widget_rect(editor.scroll)
        .expect("active tab scroll visible");
    if let Some(help) = help {
        assert!(
            help.bottom() >= root.bottom() - 4 && help.bottom() <= root.bottom() + 1,
            "{label}: help strip is anchored to the bottom of the editor: help={help:?} root={root:?}"
        );
        assert!(
            help.x >= root.x && help.right() <= root.right(),
            "{label}: help strip stays inside the editor width: help={help:?} root={root:?}"
        );
        assert!(
            scroll.y >= root.y && scroll.bottom() <= help.y + 1,
            "{label}: tab body sits above the help strip: scroll={scroll:?} help={help:?}"
        );
    } else {
        assert!(
            scroll.bottom() <= root.bottom() + 1 && scroll.bottom() >= root.bottom() - 4,
            "{label}: an empty help strip takes no space; tab body reaches the editor bottom: scroll={scroll:?} root={root:?}"
        );
    }
    assert!(
        scroll.height >= 120,
        "{label}: tab body has usable height at this window size: {scroll:?}"
    );
    if let Some(pages) = editor.pages {
        let pages_rect = h.widget_rect(pages).expect("page control visible");
        let body_bottom = help.map_or(root.bottom(), |help| help.y);
        assert!(
            (pages_rect.bottom() - body_bottom).abs() <= 4,
            "{label}: page body fills the space to the help strip: pages={pages_rect:?} help={help:?}"
        );
    }
    if let Some(panel) = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .map(|document| document.panel)
        && let Some(panel_rect) = h.widget_rect(panel)
    {
        assert!(
            root.height >= panel_rect.height - 40,
            "{label}: editor fills its document panel: root={root:?} panel={panel_rect:?}"
        );
    }
}

/// Asserts a reference field is one sunken framed field with the drop arrow
/// attached flush to the value area.
pub(super) fn assert_ref_picker_framed(h: &Harness<App>, field: &RefField, label: &str) {
    let frame = h.widget_rect(field.frame).expect("ref field frame visible");
    let focus = h.widget_rect(field.focus).expect("ref field input visible");
    let drop = h.widget_rect(field.drop).expect("ref field arrow visible");
    assert!(
        drop.x >= focus.right() && drop.x - focus.right() <= 1,
        "{label}: picker arrow is attached to its field: focus={focus:?} drop={drop:?}"
    );
    assert!(
        frame.x <= focus.x
            && frame.right() >= drop.right()
            && frame.y <= drop.y
            && frame.bottom() >= drop.bottom(),
        "{label}: one frame encloses the value and arrow: frame={frame:?} focus={focus:?} drop={drop:?}"
    );
}

/// Audits a record editor's layout and readability; shared by the screenshot/edit suites.
pub(super) fn assert_editor_audits(h: &mut Harness<App>, doc: &DocKey, label: &str) {
    let editor = w2_editor(h, doc);
    let violations = editor.layout_violations(h.ui(), 4);
    assert!(
        violations.is_empty(),
        "{label}: layout violations: {violations:#?}"
    );
    let readability = editor.readability_violations(h.ui(), 120);
    assert!(
        readability.is_empty(),
        "{label}: readability violations: {readability:#?}"
    );
}

/// Whether `id` belongs to one of the Start page's clickable links, so dialog
/// tests that scan the whole window do not count the dashboard behind them.
pub(super) fn is_start_page_link(app: &App, id: bevel::WidgetId) -> bool {
    let Some(page) = app.start_page.as_ref() else {
        return false;
    };
    [
        page.error_link.id(),
        page.warning_link.id(),
        page.info_link.id(),
        page.git_branch_link.id(),
        page.git_changes_link.id(),
        page.git_init_link.id(),
    ]
    .contains(&id)
        || page.problem_links.iter().any(|link| link.id() == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "timing probe (run with --ignored --nocapture)"]
    fn timing_harness_paint_and_render() {
        let temp = TempDir::new("timing-paint-render");
        let config = temp.path.join("config");
        fs::create_dir_all(&config).expect("config dir");
        let _hooks = TestHooks::set(Some(config), None);
        let new_start = Instant::now();
        let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
        let new_ms = new_start.elapsed().as_secs_f64() * 1000.0;
        const PAINT_FRAMES: usize = 10;
        let paint_start = Instant::now();
        for _ in 0..PAINT_FRAMES {
            h.paint();
        }
        let paint_ms = paint_start.elapsed().as_secs_f64() * 1000.0 / PAINT_FRAMES as f64;
        const RENDER_FRAMES: usize = 5;
        let render_start = Instant::now();
        for _ in 0..RENDER_FRAMES {
            let image = h.render();
            assert_eq!((image.width, image.height), (1024, 768));
        }
        let render_ms = render_start.elapsed().as_secs_f64() * 1000.0 / RENDER_FRAMES as f64;
        eprintln!(
            "timing harness: new {new_ms:.1} ms, paint {paint_ms:.1} ms/frame, render {render_ms:.1} ms/frame"
        );
    }

    #[test]
    fn fresh_temp_dirs_survive_sweep_with_or_without_unlocked_lock() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let parent = std::env::temp_dir().join(format!(
            "eostudio-sweep-test-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&parent).expect("parent");
        let with_lock = parent.join("eostudio-a1-fresh-lock-test");
        let without_lock = parent.join("eostudio-a1-fresh-no-lock-test");
        fs::create_dir_all(&with_lock).expect("with lock dir");
        fs::create_dir_all(&without_lock).expect("without lock dir");
        let lock = with_lock.join(".lock");
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock)
            .expect("create unlocked lock file");
        sweep_stale_temp_dirs_in(&parent);
        assert!(
            with_lock.exists() && lock.exists(),
            "a fresh directory with an unlocked lock survives the sweep"
        );
        assert!(
            without_lock.exists(),
            "a fresh directory without a lock survives the sweep"
        );
        let _ = fs::remove_dir_all(&parent);
    }
}
