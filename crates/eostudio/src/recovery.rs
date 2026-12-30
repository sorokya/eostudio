//! Crash recovery: unsaved edits are mirrored into a per-session folder outside
//! the project (app data / recovery / <project hash> / <session>) a few seconds
//! after the last edit and at least once a minute while editing continues.
//!
//! Snapshots are built and written on a background thread. Two app windows on
//! the same project use separate session folders and never mix or delete each
//! other's data; live sessions are skipped when looking for crash leftovers.
//!
//! Recovery data is untrusted input: paths are validated to stay inside the
//! project, payloads have no path-bearing names, damaged data is skipped with a
//! message and never blocks opening a project.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevel::{Anchors, BorderStyle, Button, Column, FormId, Label, ListItem, ListView, Ui};
use eostudio_core::index::RefIndex;
use eostudio_core::project::{
    NativeFs, Project, RecoveryRestoreItem, hash_bytes, is_temp_file_name,
};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::msg::{Msg, RecoveryMsg};
use crate::shell::status;

/// Debounce after the last edit before writing a snapshot.
const SNAPSHOT_DEBOUNCE: Duration = Duration::from_millis(3000);
/// Maximum time continuous editing can go without a snapshot.
const SNAPSHOT_MAX_INTERVAL: Duration = Duration::from_secs(55);
/// Recovery file format version.
const FORMAT_VERSION: u32 = 1;

static SESSION_COUNTER: AtomicU64 = AtomicU64::new(1);

fn session_counter() -> u64 {
    SESSION_COUNTER.fetch_add(1, Ordering::Relaxed)
}

fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// State owned by the app for recovery scheduling and the restore offer.
#[derive(Default)]
pub(crate) struct RecoveryState {
    session: Option<RecoverySession>,
    timer: Option<bevel::TimerId>,
    first_dirty: Option<Instant>,
    last_seen: Option<(u64, bool)>,
    writing: bool,
    token: u64,
    cancel: Option<Arc<AtomicBool>>,
    has_snapshot: bool,
    offer: Option<RestoreOffer>,
    /// Lock file held for the whole lifetime of this window's session.
    lock: Option<File>,
    /// Crash folders from a restore: removed or trimmed to failed items once
    /// the restored state is safely captured in a snapshot or saved.
    restore_cleanup: RestoreCleanupPlan,
    /// Test hook: when false, recovery snapshots are not scheduled.
    #[cfg(test)]
    pub(crate) auto_snapshot: bool,
    /// Test hook: while true, background snapshot writes wait before writing.
    #[cfg(test)]
    pub(crate) snapshot_hold: Option<Arc<AtomicBool>>,
}

#[derive(Default)]
struct RestoreCleanupPlan {
    remove: Vec<PathBuf>,
    prune: Vec<PruneFolder>,
}

struct PruneFolder {
    dir: PathBuf,
    saved_at: u64,
    items: Vec<RecoveryRestoreItem>,
}

#[derive(Clone)]
struct RecoverySession {
    project_hash: String,
    project_path: String,
    session_id: String,
    dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SnapshotState {
    version: u32,
    project: String,
    session: String,
    pid: u32,
    saved_at: u64,
    #[serde(default)]
    items: Vec<SnapshotItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SnapshotItem {
    path: String,
    #[serde(default)]
    base_hash: Option<String>,
    #[serde(default)]
    deleted: bool,
    #[serde(default)]
    size: u64,
    /// Quest text that Windows-1252 could not encode, stored as UTF-8.
    #[serde(default)]
    utf8: bool,
}

#[derive(Debug, Clone)]
struct RecoveryItem {
    path: String,
    base_hash: Option<String>,
    bytes: Option<Vec<u8>>,
    utf8: bool,
}

struct SnapshotOutcome {
    result: Result<u64, String>,
    warnings: Vec<String>,
}

#[derive(Debug, Clone)]
struct RecoveryCandidate {
    dir: PathBuf,
    saved_at: u64,
    items: Vec<RecoveryItem>,
}

struct RestoreOffer {
    form: FormId,
    candidates: Vec<RecoveryCandidate>,
}

fn canonical_project_path(path: &Path) -> String {
    fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn project_hash(canonical: &str) -> String {
    hash_bytes(canonical.as_bytes())
}

fn new_session(path: &Path) -> Option<RecoverySession> {
    let root = crate::settings::recovery_root()?;
    let project_path = canonical_project_path(path);
    let project_hash = project_hash(&project_path);
    let session_id = format!(
        "{}-{}-{}",
        std::process::id(),
        unix_secs(),
        session_counter()
    );
    let dir = root.join(&project_hash).join(&session_id);
    Some(RecoverySession {
        project_hash,
        project_path,
        session_id,
        dir,
    })
}

fn session_lock_path(session_dir: &Path) -> Option<PathBuf> {
    let parent = session_dir.parent()?;
    let name = session_dir.file_name()?.to_string_lossy();
    Some(parent.join(format!("{name}.lock")))
}

// `File::try_lock` is stable since Rust 1.89, the workspace MSRV.
fn acquire_lock(path: &Path) -> Option<File> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).ok()?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .ok()?;
    file.try_lock().ok()?;
    let mut file = file;
    let _ = file.set_len(0);
    let _ = write!(file, "{}", std::process::id());
    let _ = file.flush();
    Some(file)
}

/// Starts a fresh recovery session for the opened project, holds its lock
/// file for as long as this window lives and offers any recovery data left by
/// a crash.
pub(crate) fn project_opened(app: &mut App, ui: &mut Ui<Msg>, path: &Path) {
    end_session(app, ui);
    let Some(session) = new_session(path) else {
        return;
    };
    let Some(lock_path) = session_lock_path(&session.dir) else {
        return;
    };
    let lock = acquire_lock(&lock_path);
    let project = canonical_project_path(path);
    let mut notes = Vec::new();
    let candidates = scan_crashed_sessions(&session, &project, &mut notes);
    for note in notes {
        app.log_output(ui, note);
    }
    if !candidates.is_empty() {
        show_restore_dialog(app, ui, candidates);
    }
    app.recovery.session = Some(session);
    app.recovery.lock = lock;
    app.recovery.timer = None;
    app.recovery.first_dirty = None;
    app.recovery.last_seen = None;
    app.recovery.writing = false;
    app.recovery.has_snapshot = false;
    app.recovery.restore_cleanup = RestoreCleanupPlan::default();
    #[cfg(test)]
    {
        app.recovery.auto_snapshot = true;
        app.recovery.snapshot_hold = None;
    }
}

/// Stops the current session (save, discard, close, exit or project switch).
/// Removes this session's recovery data and its lock file; never touches
/// another window's session folder.
pub(crate) fn end_session(app: &mut App, ui: &mut Ui<Msg>) {
    if let Some(timer) = app.recovery.timer.take() {
        ui.kill_timer(timer);
    }
    if let Some(cancel) = app.recovery.cancel.take() {
        cancel.store(true, Ordering::SeqCst);
    }
    app.recovery.token = app.recovery.token.wrapping_add(1);
    app.recovery.writing = false;
    app.recovery.first_dirty = None;
    app.recovery.last_seen = None;
    app.recovery.restore_cleanup = RestoreCleanupPlan::default();
    close_offer(app, ui);
    if let Some(session) = app.recovery.session.take() {
        // Drop the lock before removing the lock file.
        app.recovery.lock = None;
        remove_session_folder(&session.dir);
    }
    app.recovery.lock = None;
    app.recovery.has_snapshot = false;
}

/// Removes the current session's snapshot but keeps its session identity and
/// lock, so later edits in the same window create fresh recovery data cleanly.
/// Used after a successful save and when there are no unsaved edits.
pub(crate) fn clear_snapshot(app: &mut App, ui: &mut Ui<Msg>) {
    if let Some(timer) = app.recovery.timer.take() {
        ui.kill_timer(timer);
    }
    if let Some(cancel) = app.recovery.cancel.take() {
        cancel.store(true, Ordering::SeqCst);
    }
    app.recovery.token = app.recovery.token.wrapping_add(1);
    app.recovery.writing = false;
    app.recovery.first_dirty = None;
    app.recovery.last_seen = None;
    app.recovery.has_snapshot = false;
    if let Some(session) = app.recovery.session.as_ref() {
        remove_dir_if_exists(&session.dir);
    }
}

/// Called after a save: when excluded items are still unsaved, a fresh
/// snapshot is scheduled immediately instead of leaving nothing on disk.
pub(crate) fn after_save(app: &mut App, ui: &mut Ui<Msg>) {
    let unsaved = app.has_unsaved_changes();
    if !unsaved {
        apply_restore_cleanup(app, ui);
    }
    clear_snapshot(app, ui);
    if unsaved {
        let now = Instant::now();
        app.recovery.first_dirty = Some(now);
        app.recovery.last_seen = None;
        if let Some(timer) = app.recovery.timer.take() {
            ui.kill_timer(timer);
        }
        app.recovery.timer =
            Some(ui.set_timer(SNAPSHOT_DEBOUNCE, Msg::Recovery(RecoveryMsg::Timer)));
    }
}

fn cleanup_empty_parent(path: &Path) {
    if let Some(parent) = path.parent()
        && parent
            .read_dir()
            .is_ok_and(|mut entries| entries.next().is_none())
    {
        let _ = fs::remove_dir(parent);
    }
}

fn remove_dir_if_exists(dir: &Path) {
    if dir.exists() {
        let _ = fs::remove_dir_all(dir);
    }
    cleanup_empty_parent(dir);
}

fn remove_session_folder(dir: &Path) {
    if let Some(lock) = session_lock_path(dir) {
        let _ = fs::remove_file(lock);
    }
    remove_dir_if_exists(dir);
}

/// Whether another live window holds the session's lock file. A lock file we
/// can lock (or that is absent) belongs to a dead session, regardless of
/// whether its recorded process id has since been reused.
#[allow(clippy::incompatible_msrv)]
fn session_is_live(session_dir: &Path) -> bool {
    let Some(lock_path) = session_lock_path(session_dir) else {
        return false;
    };
    if !lock_path.exists() {
        return false;
    }
    !lock_file_is_free(&lock_path)
}

/// Whether nobody holds a lock on `lock_path`.
#[allow(clippy::incompatible_msrv)]
fn lock_file_is_free(lock_path: &Path) -> bool {
    let Ok(file) = OpenOptions::new().read(true).write(true).open(lock_path) else {
        return false;
    };
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            true
        }
        Err(_) => false,
    }
}

/// Validates a recovery item path: must be a project-relative, slash-separated
/// path with no parent traversal, drive prefix or internal folders.
fn safe_relative_path(path: &str) -> Option<String> {
    if path.is_empty()
        || path.len() > 1024
        || path.starts_with('/')
        || path.contains('\\')
        || path.contains(':')
        || path.contains('\0')
    {
        return None;
    }
    let mut parts = Vec::new();
    for part in path.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part == ".git"
            || part == ".eostudio"
            || is_temp_file_name(part)
        {
            return None;
        }
        parts.push(part);
    }
    Some(parts.join("/"))
}

/// Reads one complete snapshot folder, validating every item payload and path.
fn load_snapshot(
    snapshot_dir: &Path,
    session_name: &str,
    project: &str,
) -> Result<(u64, Vec<RecoveryItem>), String> {
    let state_text = fs::read_to_string(snapshot_dir.join("state.toml"))
        .map_err(|error| format!("could not read state.toml ({error})"))?;
    let state: SnapshotState =
        toml::from_str(&state_text).map_err(|error| format!("invalid state.toml ({error})"))?;
    if state.version != FORMAT_VERSION || state.project != project || state.session != session_name
    {
        return Err("it does not belong to this project".to_owned());
    }
    let mut items = Vec::new();
    for (index, item) in state.items.iter().enumerate() {
        let Some(path) = safe_relative_path(&item.path) else {
            return Err("an entry has an unsafe path".to_owned());
        };
        let bytes = if item.deleted {
            None
        } else {
            let payload = snapshot_dir.join("files").join(format!("{index}.bin"));
            let bytes = fs::read(&payload)
                .map_err(|error| format!("could not read item {index} ({error})"))?;
            if bytes.len() as u64 != item.size {
                return Err(format!("item {index} has the wrong size"));
            }
            Some(bytes)
        };
        items.push(RecoveryItem {
            path,
            base_hash: item.base_hash.clone(),
            bytes,
            utf8: item.utf8,
        });
    }
    if items.is_empty() {
        return Err("it has no items".to_owned());
    }
    Ok((state.saved_at, items))
}

/// Picks the newest complete snapshot inside a dead session folder, cleaning
/// abandoned `.tmp-*` folders first.
fn load_newest_snapshot(
    session_dir: &Path,
    session_name: &str,
    project: &str,
    notes: &mut Vec<String>,
) -> Option<RecoveryCandidate> {
    let Ok(entries) = fs::read_dir(session_dir) else {
        return None;
    };
    let mut snapshots = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(".tmp-") {
            if path.is_dir() {
                let _ = fs::remove_dir_all(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
            continue;
        }
        if path.is_dir() && name.starts_with("snap-") {
            snapshots.push((name, path));
        }
    }
    snapshots.sort_by(|left, right| left.0.cmp(&right.0));
    let mut best: Option<RecoveryCandidate> = None;
    for (name, dir) in snapshots {
        match load_snapshot(&dir, session_name, project) {
            Ok((saved_at, items)) => {
                let replace = best
                    .as_ref()
                    .is_none_or(|current| saved_at >= current.saved_at);
                if replace {
                    best = Some(RecoveryCandidate {
                        dir: session_dir.to_path_buf(),
                        saved_at,
                        items,
                    });
                }
            }
            Err(reason) => {
                notes.push(format!(
                    "Skipped damaged recovery snapshot ({session_name}/{name}): {reason}"
                ));
            }
        }
    }
    best
}

/// Finds crash recovery folders for this project other than `current`, skipping
/// live windows and reporting damaged data as notes.
fn scan_crashed_sessions(
    current: &RecoverySession,
    project: &str,
    notes: &mut Vec<String>,
) -> Vec<RecoveryCandidate> {
    let Some(root) = crate::settings::recovery_root() else {
        return Vec::new();
    };
    let project_dir = root.join(&current.project_hash);
    let Ok(entries) = fs::read_dir(&project_dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut lock_files: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(".tmp-") {
            if path.is_dir() {
                let _ = fs::remove_dir_all(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
            continue;
        }
        if path.is_dir() {
            if name != current.session_id {
                dirs.push(path);
            }
        } else if path.is_file() && name.ends_with(".lock") {
            lock_files.push((name, path));
        }
    }
    dirs.sort();
    let session_names: BTreeSet<String> = dirs
        .iter()
        .filter_map(|dir| dir.file_name().and_then(|name| name.to_str()))
        .map(str::to_owned)
        .collect();
    for (name, path) in lock_files {
        let Some(session_name) = name.strip_suffix(".lock") else {
            continue;
        };
        if session_name == current.session_id || session_names.contains(session_name) {
            continue;
        }
        // Orphan lock file with no session folder and no live holder.
        if lock_file_is_free(&path) {
            let _ = fs::remove_file(&path);
        }
    }
    let mut out = Vec::new();
    for dir in dirs {
        let Some(name) = dir.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if session_is_live(&dir) {
            continue;
        }
        if let Some(candidate) = load_newest_snapshot(&dir, name, project, notes) {
            out.push(candidate);
        }
    }
    out.sort_by_key(|candidate| candidate.saved_at);
    out
}

/// Relative local time such as "just now", "12 minutes ago" or "3 days ago".
fn format_time(saved_at: u64, now: u64) -> String {
    let age = now.saturating_sub(saved_at);
    if age < 60 {
        "just now".to_owned()
    } else if age < 3600 {
        let minutes = age / 60;
        if minutes == 1 {
            "1 minute ago".to_owned()
        } else {
            format!("{minutes} minutes ago")
        }
    } else if age < 86_400 {
        let hours = age / 3600;
        if hours == 1 {
            "1 hour ago".to_owned()
        } else {
            format!("{hours} hours ago")
        }
    } else {
        let days = age / 86_400;
        if days == 1 {
            "1 day ago".to_owned()
        } else {
            format!("{days} days ago")
        }
    }
}

fn show_restore_dialog(app: &mut App, ui: &mut Ui<Msg>, candidates: Vec<RecoveryCandidate>) {
    close_offer(app, ui);
    let width = 640;
    let height = 380;
    let metrics = ui.theme_metrics();
    let border = metrics.fixed_border_width.max(0);
    let caption_height = if metrics.fixed_caption_height > 0 {
        metrics.fixed_caption_height
    } else {
        metrics.caption_height
    };
    let client_height = (height - (2 * border + caption_height + 1)).max(260);
    let mut form = ui
        .form()
        .caption("Recover Unsaved Work")
        .client_size(width, client_height)
        .border(BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result(|result| Msg::Recovery(RecoveryMsg::Result(result)));
    form.add(
        Label::new(
            "EO Studio closed while this project had unsaved edits. Choose whether to restore them as unsaved edits, discard them, or decide later.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(14, 12, width - 28, 44),
    );
    let list_width = width - 24;
    let usable = list_width - 4;
    let saved_width = 110;
    let list = form.add(
        ListView::new()
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .accessible_name("Recovered items")
            .row_select(true)
            .show_header(true)
            .column(Column::new("Item").width(usable - saved_width))
            .column(Column::new("Saved").width(saved_width))
            .bounds(12, 62, list_width, client_height - 62 - 68),
    );
    let buttons_y = client_height - 12 - 23;
    let restore = form.add(
        Button::new("&Restore")
            .modal_result(bevel::ModalResult::Yes)
            .default(true)
            .accessible_name("Restore")
            .bounds(14, buttons_y, 96, 23)
            .anchors(Anchors::LEFT | Anchors::BOTTOM),
    );
    form.add(
        Button::new("&Discard")
            .modal_result(bevel::ModalResult::No)
            .accessible_name("Discard")
            .bounds(118, buttons_y, 96, 23)
            .anchors(Anchors::LEFT | Anchors::BOTTOM),
    );
    form.add(
        Button::new("Decide &Later")
            .modal_result(bevel::ModalResult::Cancel)
            .cancel(true)
            .accessible_name("Decide Later")
            .bounds(width - 14 - 112, buttons_y, 112, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    let project = app.open.as_ref().map(|open| open.project.as_ref());
    let now = unix_secs();
    let mut items = Vec::new();
    for candidate in &candidates {
        for item in &candidate.items {
            let display = crate::display::changed_path_title(project, &item.path);
            let saved_at = candidate.saved_at;
            items.push(
                ListItem::new(display.clone())
                    .subitem(format_time(saved_at, now))
                    .hint(format!("Saved {display}")),
            );
        }
    }
    let form_id = form.id();
    form.ui().focus(restore);
    ui[list].set_items(items);
    if !candidates
        .iter()
        .all(|candidate| candidate.items.is_empty())
    {
        ui[list].select(Some(0));
    }
    let offer = RestoreOffer {
        form: form_id,
        candidates,
    };
    app.recovery.offer = Some(offer);
}

fn close_offer(app: &mut App, ui: &mut Ui<Msg>) {
    if let Some(offer) = app.recovery.offer.take()
        && ui.form_rect(offer.form).is_some()
    {
        ui.close(offer.form);
    }
}

/// Routes recovery messages from the app loop.
pub(crate) fn handle_message(app: &mut App, ui: &mut Ui<Msg>, message: RecoveryMsg) {
    match message {
        RecoveryMsg::Timer => {
            app.recovery.timer = None;
            if app.has_unsaved_changes() {
                if app.recovery.writing {
                    app.recovery.timer = Some(ui.set_timer(
                        Duration::from_millis(500),
                        Msg::Recovery(RecoveryMsg::Timer),
                    ));
                } else {
                    take_snapshot(app, ui);
                }
            }
        }
        RecoveryMsg::SnapshotDone {
            token,
            error,
            warnings,
        } => {
            if token != app.recovery.token {
                return;
            }
            app.recovery.writing = false;
            for warning in warnings {
                app.log_output(ui, warning);
            }
            match error {
                Some(error) => {
                    app.log_output(ui, format!("Recovery snapshot failed: {error}"));
                }
                None => {
                    app.recovery.has_snapshot = true;
                    // The fresh snapshot of the restored state is complete, so
                    // the old crash folders it replaces can be removed or
                    // trimmed to their failed items.
                    apply_restore_cleanup(app, ui);
                }
            }
        }
        #[cfg(test)]
        RecoveryMsg::CrashForTest => {
            if let Some(timer) = app.recovery.timer.take() {
                ui.kill_timer(timer);
            }
            simulate_crash(app);
        }
        #[cfg(test)]
        RecoveryMsg::AfterSaveForTest => {
            after_save(app, ui);
        }
        #[cfg(test)]
        RecoveryMsg::SetSnapshotHoldForTest(hold) => {
            app.recovery.snapshot_hold = hold;
        }
        RecoveryMsg::Result(result) => {
            let Some(offer) = app.recovery.offer.take() else {
                return;
            };
            ui.close(offer.form);
            match result {
                bevel::ModalResult::Yes => restore_offer(app, ui, offer),
                bevel::ModalResult::No => discard_offer(app, ui, offer),
                _ => {
                    status::set_message(ui, app.status, "Recovery decision postponed");
                }
            }
        }
    }
}

fn discard_offer(app: &mut App, ui: &mut Ui<Msg>, offer: RestoreOffer) {
    let mut count = 0;
    for candidate in &offer.candidates {
        remove_session_folder(&candidate.dir);
        count += 1;
    }
    let message = if count == 1 {
        "Discarded recovered edits".to_owned()
    } else {
        format!("Discarded recovered edits from {count} sessions")
    };
    app.log_output(ui, message.clone());
    status::set_message(ui, app.status, message);
    app.refresh_commands(ui);
}

fn restore_offer(app: &mut App, ui: &mut Ui<Msg>, offer: RestoreOffer) {
    let Some(root) = app
        .open
        .as_ref()
        .map(|open| open.path.to_string_lossy().into_owned())
    else {
        return;
    };
    // Oldest snapshot first so a newer session's version of the same file wins.
    let mut merged: BTreeMap<String, RecoveryRestoreItem> = BTreeMap::new();
    for candidate in &offer.candidates {
        for item in &candidate.items {
            merged.insert(
                item.path.clone(),
                RecoveryRestoreItem {
                    path: item.path.clone(),
                    bytes: item.bytes.clone(),
                    base_hash: item.base_hash.clone(),
                    utf8: item.utf8,
                },
            );
        }
    }
    let items: Vec<RecoveryRestoreItem> = merged.into_values().collect();
    let report = app.edit_project(|project, refs| {
        let report = project.restore_recovery(&NativeFs, &root, &items);
        if report.has_model_changes() {
            *refs = RefIndex::build(project);
        }
        report
    });
    let Some(report) = report else {
        return;
    };
    let failed: BTreeSet<String> = report
        .errors
        .iter()
        .map(|error| error.path.replace('\\', "/"))
        .collect();
    let restored = items
        .iter()
        .filter(|item| !failed.contains(&item.path))
        .count();
    let failed_paths: Vec<String> = items
        .iter()
        .filter(|item| failed.contains(&item.path))
        .map(|item| item.path.clone())
        .collect();
    let failed_names: Vec<String> = {
        let project = app.open.as_ref().map(|open| open.project.as_ref());
        let mut names: Vec<String> = failed_paths
            .iter()
            .map(|path| crate::display::changed_path_title(project, path))
            .collect();
        names.sort();
        names.dedup();
        names
    };
    for note in &report.notes {
        app.log_output(ui, note.clone());
    }
    for error in &report.errors {
        app.log_output(
            ui,
            format!("Could not restore {}: {}", error.path, error.message),
        );
    }
    let problems = app.open.as_ref().map(|open| {
        crate::app::validate_with_source(&open.project, &open.refs, app.bitmaps.as_ref())
    });
    if let Some(problems) = problems {
        app.clear_link_prompt(ui);
        app.load_problems(ui, problems, 0, 0);
        app.refresh_linkable_numbers_background(ui, true);
    }
    app.refresh_after_recovery_restore(ui);
    let noun = if restored == 1 { "item" } else { "items" };
    let mut message = format!("Restored {restored} recovered {noun} as unsaved edits");
    if !failed_names.is_empty() {
        let item_noun = if failed_names.len() == 1 {
            "item"
        } else {
            "items"
        };
        message.push_str(&format!(
            "; {} {item_noun} could not be restored: {}",
            failed_names.len(),
            failed_names.join(", ")
        ));
    }
    app.log_output(ui, message.clone());
    status::set_message(ui, app.status, message);
    // Keep any session folder that still has an item we failed to restore:
    // fully restored folders are removed, partly failed ones are trimmed to
    // only their failed items once the restored state is safely captured.
    let mut plan = RestoreCleanupPlan::default();
    for candidate in &offer.candidates {
        let failed_items: Vec<RecoveryRestoreItem> = candidate
            .items
            .iter()
            .filter(|item| failed.contains(&item.path))
            .map(|item| RecoveryRestoreItem {
                path: item.path.clone(),
                bytes: item.bytes.clone(),
                base_hash: item.base_hash.clone(),
                utf8: item.utf8,
            })
            .collect();
        let has_restored = candidate
            .items
            .iter()
            .any(|item| !failed.contains(&item.path));
        if failed_items.is_empty() {
            plan.remove.push(candidate.dir.clone());
        } else if has_restored {
            plan.prune.push(PruneFolder {
                dir: candidate.dir.clone(),
                saved_at: candidate.saved_at,
                items: failed_items,
            });
        }
    }
    app.recovery.restore_cleanup = plan;
    if restored > 0 {
        // Write a fresh snapshot of the restored unsaved state first; the old
        // folders are removed or trimmed only once that snapshot is complete.
        spawn_snapshot(app, ui);
    }
    if !failed_names.is_empty() {
        let item_noun = if failed_names.len() == 1 {
            "item"
        } else {
            "items"
        };
        let text = format!(
            "Could not restore {} recovered {item_noun}: {}.\n\nThose items are still in the recovery data so nothing is lost; the others were restored as unsaved edits.",
            failed_names.len(),
            failed_names.join(", ")
        );
        ui.message_box(
            app.form,
            &text,
            "Restore Recovered Work",
            bevel::MessageIcon::Error,
            bevel::MessageButtons::Ok,
            |_| Msg::Help(crate::msg::HelpMsg::MessageBoxClosed),
        );
    }
    app.recovery.last_seen = None;
    app.refresh_commands(ui);
}

/// Called after every app message: detects dirty changes, schedules the
/// debounce snapshot timer and clears recovery data when nothing is unsaved.
pub(crate) fn on_app_update(app: &mut App, ui: &mut Ui<Msg>) {
    if app.open.is_none() || app.recovery.session.is_none() {
        return;
    }
    #[cfg(test)]
    if !app.recovery.auto_snapshot {
        return;
    }
    let revision = app.open.as_ref().map_or(0, |open| open.project.revision());
    let unsaved = app.has_unsaved_changes();
    let seen = (revision, unsaved);
    if app.recovery.last_seen == Some(seen) {
        return;
    }
    app.recovery.last_seen = Some(seen);
    if !unsaved {
        if app.recovery.has_snapshot || app.recovery.timer.is_some() || app.recovery.writing {
            clear_snapshot(app, ui);
        }
        app.recovery.first_dirty = None;
        return;
    }
    let now = Instant::now();
    let first = *app.recovery.first_dirty.get_or_insert(now);
    if now.duration_since(first) >= SNAPSHOT_MAX_INTERVAL {
        // Continuous editing for nearly a minute: snapshot now rather than
        // waiting for the debounce to settle.
        if let Some(timer) = app.recovery.timer.take() {
            ui.kill_timer(timer);
        }
        app.recovery.first_dirty = Some(now);
        if !app.recovery.writing {
            take_snapshot(app, ui);
        }
        return;
    }
    // Debounce from the latest edit.
    if let Some(timer) = app.recovery.timer.take() {
        ui.kill_timer(timer);
    }
    app.recovery.timer = Some(ui.set_timer(SNAPSHOT_DEBOUNCE, Msg::Recovery(RecoveryMsg::Timer)));
}

fn take_snapshot(app: &mut App, ui: &mut Ui<Msg>) {
    spawn_snapshot(app, ui);
}

fn spawn_snapshot(app: &mut App, ui: &mut Ui<Msg>) {
    if let Some(timer) = app.recovery.timer.take() {
        ui.kill_timer(timer);
    }
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(session) = app.recovery.session.clone() else {
        return;
    };
    if let Some(old_cancel) = app.recovery.cancel.take() {
        old_cancel.store(true, Ordering::SeqCst);
    }
    app.recovery.token = app.recovery.token.wrapping_add(1);
    let token = app.recovery.token;
    let cancel = Arc::new(AtomicBool::new(false));
    app.recovery.cancel = Some(cancel.clone());
    app.recovery.writing = true;
    #[cfg(test)]
    let hold = app.recovery.snapshot_hold.clone();
    ui.spawn(async move {
        #[cfg(test)]
        if let Some(hold) = hold {
            while hold.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let outcome = write_snapshot(project, session, cancel);
        Msg::Recovery(RecoveryMsg::SnapshotDone {
            token,
            error: outcome.result.err(),
            warnings: outcome.warnings,
        })
    });
}

fn write_payload(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
        .map_err(|error| error.to_string())?;
    file.write_all(bytes).map_err(|error| error.to_string())?;
    file.flush().map_err(|error| error.to_string())?;
    Ok(())
}

fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_payload(path, bytes)?;
    if !cfg!(test) {
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|file| file.sync_all())
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Flushes snapshot payload files in parallel. Every payload is durable before
/// `state.toml` is written, so a crash leaves either the previous complete
/// snapshot or a temporary folder that is ignored and cleaned later.
fn sync_payloads(paths: &[PathBuf], cancel: &AtomicBool) -> Result<(), String> {
    if paths.is_empty() || cfg!(test) {
        return Ok(());
    }
    let queue = Mutex::new(VecDeque::from(paths.to_vec()));
    let failed = Mutex::new(None::<String>);
    let workers = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .clamp(2, 8)
        .min(paths.len());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let next = {
                        let mut queue = queue
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        queue.pop_front()
                    };
                    let Some(path) = next else {
                        break;
                    };
                    if let Err(error) = OpenOptions::new()
                        .write(true)
                        .open(&path)
                        .and_then(|file| file.sync_all())
                    {
                        let mut failed = failed
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        if failed.is_none() {
                            *failed = Some(format!("syncing {}: {error}", path.display()));
                        }
                        break;
                    }
                }
            });
        }
    });
    let failed = failed
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(error) = failed {
        return Err(error);
    }
    Ok(())
}

fn write_snapshot(
    project: Arc<Project>,
    session: RecoverySession,
    cancel: Arc<AtomicBool>,
) -> SnapshotOutcome {
    // Serialise only the dirty items while briefly borrowing the project, then
    // drop the Arc before touching the disk so the next UI edit never has to
    // copy the project.
    let files = project.recovery_files();
    drop(project);
    let mut warnings = files.warnings;
    let result = write_snapshot_items(
        &session.dir,
        &session.project_path,
        &session.session_id,
        None,
        &files.items,
        cancel.as_ref(),
        &mut warnings,
    );
    SnapshotOutcome { result, warnings }
}

/// Removes fully restored crash folders and trims partly failed ones to only
/// their failed items, once the restored state is captured in a snapshot or
/// saved.
fn apply_restore_cleanup(app: &mut App, ui: &mut Ui<Msg>) {
    let plan = std::mem::take(&mut app.recovery.restore_cleanup);
    if plan.remove.is_empty() && plan.prune.is_empty() {
        return;
    }
    let project_path = app
        .recovery
        .session
        .as_ref()
        .map(|session| session.project_path.clone())
        .or_else(|| {
            app.open
                .as_ref()
                .map(|open| canonical_project_path(&open.path))
        });
    for dir in plan.remove {
        remove_session_folder(&dir);
    }
    let Some(project_path) = project_path else {
        return;
    };
    let never = AtomicBool::new(false);
    for target in plan.prune {
        let Some(session_name) = target
            .dir
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
        else {
            continue;
        };
        let mut warnings = Vec::new();
        let result = write_snapshot_items(
            &target.dir,
            &project_path,
            &session_name,
            Some(target.saved_at),
            &target.items,
            &never,
            &mut warnings,
        );
        for warning in warnings {
            app.log_output(ui, warning);
        }
        if let Err(error) = result {
            app.log_output(ui, format!("Could not update kept recovery data: {error}"));
        }
    }
}

fn write_snapshot_items(
    session_dir: &Path,
    project_path: &str,
    session_name: &str,
    saved_at: Option<u64>,
    source_items: &[RecoveryRestoreItem],
    cancel: &AtomicBool,
    warnings: &mut Vec<String>,
) -> Result<u64, String> {
    if source_items.is_empty() {
        return Ok(saved_at.unwrap_or_else(unix_secs));
    }
    fs::create_dir_all(session_dir).map_err(|error| error.to_string())?;
    let tmp_dir = session_dir.join(format!(".tmp-{}-{}", std::process::id(), session_counter()));
    let files_dir = tmp_dir.join("files");
    fs::create_dir_all(&files_dir).map_err(|error| error.to_string())?;
    let mut items = Vec::new();
    let mut payloads = Vec::new();
    for item in source_items {
        if cancel.load(Ordering::Relaxed) {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err("canceled".to_owned());
        }
        let Some(valid) = safe_relative_path(&item.path) else {
            warnings.push(format!(
                "Recovery snapshot skipped {}: unsafe path",
                item.path
            ));
            continue;
        };
        match &item.bytes {
            Some(bytes) => {
                let index = items.len();
                let payload = files_dir.join(format!("{index}.bin"));
                if let Err(error) = write_payload(&payload, bytes) {
                    let _ = fs::remove_dir_all(&tmp_dir);
                    return Err(error);
                }
                payloads.push(payload);
                items.push(SnapshotItem {
                    path: valid,
                    base_hash: item.base_hash.clone(),
                    deleted: false,
                    size: bytes.len() as u64,
                    utf8: item.utf8,
                });
            }
            None => {
                items.push(SnapshotItem {
                    path: valid,
                    base_hash: item.base_hash.clone(),
                    deleted: true,
                    size: 0,
                    utf8: false,
                });
            }
        }
    }
    if items.is_empty() {
        let _ = fs::remove_dir_all(&tmp_dir);
        let _ = fs::remove_dir(session_dir);
        return Ok(saved_at.unwrap_or_else(unix_secs));
    }
    if let Err(error) = sync_payloads(&payloads, cancel) {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(error);
    }
    if cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err("canceled".to_owned());
    }
    let saved_at = saved_at.unwrap_or_else(unix_secs);
    let state = SnapshotState {
        version: FORMAT_VERSION,
        project: project_path.to_owned(),
        session: session_name.to_owned(),
        pid: std::process::id(),
        saved_at,
        items,
    };
    let text = toml::to_string(&state).map_err(|error| error.to_string())?;
    // State is written and synced last, once every payload file is complete.
    write_synced(&tmp_dir.join("state.toml"), text.as_bytes())?;
    if cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err("canceled".to_owned());
    }
    let final_name = format!("snap-{saved_at:020}-{:020}", session_counter());
    let final_dir = session_dir.join(&final_name);
    fs::rename(&tmp_dir, &final_dir).map_err(|error| {
        let _ = fs::remove_dir_all(&tmp_dir);
        error.to_string()
    })?;
    if cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_dir_all(&final_dir);
        return Err("canceled".to_owned());
    }
    // The new snapshot is complete; now remove this session's older snapshots.
    if let Ok(entries) = fs::read_dir(session_dir) {
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("snap-") && name != final_name {
                let path = entry.path();
                if path.is_dir() {
                    let _ = fs::remove_dir_all(path);
                }
            } else if name.starts_with(".tmp-") {
                let path = entry.path();
                if path.is_dir() {
                    let _ = fs::remove_dir_all(path);
                } else {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }
    Ok(saved_at)
}

/// Test helper: writes a recovery snapshot immediately on the UI thread.
#[cfg(test)]
pub(crate) fn snapshot_now_for_test(app: &App) -> Result<(), String> {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return Ok(());
    };
    let Some(session) = app.recovery.session.clone() else {
        return Ok(());
    };
    let cancel = Arc::new(AtomicBool::new(false));
    write_snapshot(project, session, cancel).result?;
    Ok(())
}

/// Test helper: the recovery folder for one project path.
#[cfg(test)]
pub(crate) fn project_recovery_dir_for_test(path: &Path) -> Option<PathBuf> {
    let canonical = canonical_project_path(path);
    Some(crate::settings::recovery_root()?.join(project_hash(&canonical)))
}

/// Test helper: releases the session lock and forgets the live session while
/// leaving its folder on disk, as if the process had crashed.
#[cfg(test)]
pub(crate) fn simulate_crash(app: &mut App) {
    app.recovery.lock = None;
    app.recovery.session = None;
    app.recovery.timer = None;
    if let Some(cancel) = app.recovery.cancel.take() {
        cancel.store(true, Ordering::SeqCst);
    }
    app.recovery.writing = false;
    app.recovery.first_dirty = None;
    app.recovery.last_seen = None;
    app.recovery.restore_cleanup = RestoreCleanupPlan::default();
}

/// Test helper: newest complete snapshot folder inside a session folder.
#[cfg(test)]
pub(crate) fn newest_snapshot_dir_for_test(session_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(session_dir).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_dir()
                && path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("snap-"))
        })
        .collect();
    dirs.sort();
    dirs.pop()
}

/// Test helper: number of crash-recovery session folders stored for a project.
#[cfg(test)]
pub(crate) fn session_dirs_for_test(path: &Path) -> Vec<PathBuf> {
    let Some(dir) = project_recovery_dir_for_test(path) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_dir()
                && !path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with(".tmp-"))
        })
        .collect();
    out.sort();
    out
}

/// Test helper: whether the restore dialog is currently offered.
#[cfg(test)]
pub(crate) fn offer_rows_for_test(app: &App) -> Vec<(String, String)> {
    let project = app.open.as_ref().map(|open| open.project.as_ref());
    app.recovery
        .offer
        .as_ref()
        .map(|offer| {
            offer
                .candidates
                .iter()
                .flat_map(|candidate| {
                    candidate.items.iter().map(|item| {
                        (
                            crate::display::changed_path_title(project, &item.path),
                            format_time(candidate.saved_at, unix_secs()),
                        )
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Test helper: whether the restore dialog is currently offered.
#[cfg(test)]
pub(crate) fn has_offer_for_test(app: &App) -> bool {
    app.recovery.offer.is_some()
}

/// Test helper: a fresh counter for synthetic snapshot folder names.
#[cfg(test)]
pub(crate) fn session_counter_for_test() -> u64 {
    session_counter()
}
