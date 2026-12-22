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

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevel::{Anchors, BorderStyle, Button, Column, FormId, Label, ListItem, ListView, Ui};
use eostudio_core::index::RefIndex;
use eostudio_core::project::{MemoryFs, NativeFs, Project, hash_bytes, is_temp_file_name};
use eostudio_core::validate;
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

static ACTIVE_SESSIONS: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();
static SESSION_COUNTER: AtomicU64 = AtomicU64::new(1);

fn active_sessions() -> &'static Mutex<BTreeSet<String>> {
    ACTIVE_SESSIONS.get_or_init(|| Mutex::new(BTreeSet::new()))
}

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
    /// Test hook: when false, recovery snapshots are not scheduled.
    #[cfg(test)]
    pub(crate) auto_snapshot: bool,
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
}

#[derive(Debug, Clone)]
struct RecoveryItem {
    path: String,
    base_hash: Option<String>,
    bytes: Option<Vec<u8>>,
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

/// Starts a fresh recovery session for the opened project, registers it as
/// live and offers any recovery data left by a crash.
pub(crate) fn project_opened(app: &mut App, ui: &mut Ui<Msg>, path: &Path) {
    end_session(app, ui);
    let Some(session) = new_session(path) else {
        return;
    };
    active_sessions()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(session.session_id.clone());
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
    app.recovery.timer = None;
    app.recovery.first_dirty = None;
    app.recovery.last_seen = None;
    app.recovery.writing = false;
    app.recovery.has_snapshot = false;
    #[cfg(test)]
    {
        app.recovery.auto_snapshot = true;
    }
}

/// Stops the current session (save, discard, close, exit or project switch).
/// Removes this session's recovery data and unregisters it; never touches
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
    close_offer(app, ui);
    if let Some(session) = app.recovery.session.take() {
        active_sessions()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&session.session_id);
        remove_dir_if_exists(&session.dir);
    }
    app.recovery.has_snapshot = false;
}

/// Removes the current session's snapshot but keeps its session identity, so
/// later edits in the same window create fresh recovery data cleanly. Used
/// after a successful save and when there are no unsaved edits.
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
    app.recovery.has_snapshot = false;
    if let Some(session) = app.recovery.session.as_ref() {
        remove_dir_if_exists(&session.dir);
    }
}

fn remove_dir_if_exists(dir: &Path) {
    if dir.exists() {
        let _ = fs::remove_dir_all(dir);
    }
    // Clean up the per-project folder when it is empty.
    if let Some(parent) = dir.parent()
        && parent
            .read_dir()
            .is_ok_and(|mut entries| entries.next().is_none())
    {
        let _ = fs::remove_dir(parent);
    }
}

/// Whether another app window is still running with `pid`.
fn pid_is_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .is_ok_and(|status| status.success())
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()
            .is_some_and(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .split_whitespace()
                    .any(|field| field.trim_matches(',') == pid.to_string())
            })
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    {
        let _ = pid;
        false
    }
}

fn session_is_live(pid: u32, session: &str) -> bool {
    if active_sessions()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .contains(session)
    {
        return true;
    }
    if pid == std::process::id() as u32 {
        return false;
    }
    pid_is_alive(pid)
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
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    let mut out = Vec::new();
    for dir in dirs {
        let Some(name) = dir.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name == current.session_id {
            continue;
        }
        if name.starts_with(".tmp-") {
            continue;
        }
        let state_path = dir.join("state.toml");
        let text = match fs::read_to_string(&state_path) {
            Ok(text) => text,
            Err(error) => {
                notes.push(format!(
                    "Skipped damaged recovery data ({name}): could not read it ({error})"
                ));
                continue;
            }
        };
        let state: SnapshotState = match toml::from_str(&text) {
            Ok(state) => state,
            Err(error) => {
                notes.push(format!("Skipped damaged recovery data ({name}): {error}"));
                continue;
            }
        };
        if state.version != FORMAT_VERSION || state.project != project || state.session != name {
            notes.push(format!(
                "Skipped recovery data that does not belong to this project ({name})"
            ));
            continue;
        }
        if session_is_live(state.pid, &state.session) {
            continue;
        }
        let mut items = Vec::new();
        let mut damaged = false;
        for (index, item) in state.items.iter().enumerate() {
            let Some(path) = safe_relative_path(&item.path) else {
                notes.push(format!(
                    "Skipped a recovery entry with an unsafe path in {name}"
                ));
                damaged = true;
                break;
            };
            let bytes = if item.deleted {
                None
            } else {
                let payload = dir.join("files").join(format!("{index}.bin"));
                match fs::read(&payload) {
                    Ok(bytes) if bytes.len() as u64 == item.size => Some(bytes),
                    Ok(_) => {
                        notes.push(format!(
                            "Skipped damaged recovery data ({name}): an item has the wrong size"
                        ));
                        damaged = true;
                        break;
                    }
                    Err(error) => {
                        notes.push(format!(
                            "Skipped damaged recovery data ({name}): could not read an item ({error})"
                        ));
                        damaged = true;
                        break;
                    }
                }
            };
            items.push(RecoveryItem {
                path,
                base_hash: item.base_hash.clone(),
                bytes,
            });
        }
        if damaged {
            continue;
        }
        if items.is_empty() {
            continue;
        }
        out.push(RecoveryCandidate {
            dir,
            saved_at: state.saved_at,
            items,
        });
    }
    out.sort_by_key(|candidate| candidate.saved_at);
    out
}

fn format_time(unix: u64) -> String {
    let days = (unix / 86_400) as i64;
    let secs = unix % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        secs / 3600,
        (secs % 3600) / 60
    )
}

/// Converts days since 1970-01-01 to (year, month, day), Howard Hinnant's algorithm.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (year + i64::from(month <= 2), month, day)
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
        .size(width, height)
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
    let list = form.add(
        ListView::new()
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .accessible_name("Recovered items")
            .row_select(true)
            .show_header(true)
            .column(Column::new("Item").width(width - 24 - 180))
            .column(Column::new("Saved").width(180))
            .bounds(12, 62, width - 24, client_height - 62 - 68),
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
    let mut items = Vec::new();
    for candidate in &candidates {
        for item in &candidate.items {
            let display = crate::display::changed_path_title(project, &item.path);
            let saved_at = candidate.saved_at;
            items.push(
                ListItem::new(display.clone())
                    .subitem(format_time(saved_at))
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
        RecoveryMsg::SnapshotDone { token, error } => {
            if token != app.recovery.token {
                return;
            }
            app.recovery.writing = false;
            match error {
                Some(error) => {
                    app.log_output(ui, format!("Recovery snapshot failed: {error}"));
                }
                None => {
                    app.recovery.has_snapshot = true;
                }
            }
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
        remove_dir_if_exists(&candidate.dir);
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
    let mut merged: BTreeMap<String, (Option<Vec<u8>>, Option<String>)> = BTreeMap::new();
    for candidate in &offer.candidates {
        for item in &candidate.items {
            merged.insert(
                item.path.clone(),
                (item.bytes.clone(), item.base_hash.clone()),
            );
        }
    }
    let items: Vec<(String, Option<Vec<u8>>, Option<String>)> = merged
        .into_iter()
        .map(|(path, (bytes, base))| (path, bytes, base))
        .collect();
    let restored = items.len();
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
    for note in &report.notes {
        app.log_output(ui, note.clone());
    }
    for error in &report.errors {
        app.log_output(
            ui,
            format!("Could not restore {}: {}", error.path, error.message),
        );
    }
    let problems = app
        .open
        .as_ref()
        .map(|open| validate::validate(&open.project, &open.refs));
    if let Some(problems) = problems {
        app.load_problems(ui, problems, 0);
    }
    app.refresh_after_recovery_restore(ui);
    let message = format!("Restored {restored} recovered item(s) as unsaved edits");
    app.log_output(ui, message.clone());
    status::set_message(ui, app.status, message);
    // Restored items are now the session's current edits; the old recovered
    // folders can be removed after they have been loaded into the model.
    for candidate in &offer.candidates {
        remove_dir_if_exists(&candidate.dir);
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
    ui.spawn(async move {
        let result = write_snapshot(project, session, cancel);
        match result {
            Ok(_) => Msg::Recovery(RecoveryMsg::SnapshotDone { token, error: None }),
            Err(error) => Msg::Recovery(RecoveryMsg::SnapshotDone {
                token,
                error: Some(error),
            }),
        }
    });
}

fn write_snapshot(
    project: Arc<Project>,
    session: RecoverySession,
    cancel: Arc<AtomicBool>,
) -> Result<u64, String> {
    let paths = project.pending_save_paths();
    if paths.is_empty() {
        return Ok(unix_secs());
    }
    let mut clone = (*project).clone();
    let mem = MemoryFs::new();
    let _ = clone.save(&mem, "");
    let snapshot = mem.snapshot();
    let project_dir = session
        .dir
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "no recovery folder".to_owned())?;
    fs::create_dir_all(&project_dir).map_err(|error| error.to_string())?;
    let tmp_dir = project_dir.join(format!(".tmp-{}-{}", std::process::id(), session_counter()));
    let files_dir = tmp_dir.join("files");
    fs::create_dir_all(&files_dir).map_err(|error| error.to_string())?;
    let mut items = Vec::new();
    for path in &paths {
        if cancel.load(Ordering::Relaxed) {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err("cancelled".to_owned());
        }
        let Some(valid) = safe_relative_path(path) else {
            continue;
        };
        let base_hash = project.disk_baseline_hash(&valid);
        match snapshot.get(&valid) {
            Some(bytes) => {
                let index = items.len();
                let payload = files_dir.join(format!("{index}.bin"));
                fs::write(&payload, bytes).map_err(|error| error.to_string())?;
                items.push(SnapshotItem {
                    path: valid,
                    base_hash,
                    deleted: false,
                    size: bytes.len() as u64,
                });
            }
            None => {
                items.push(SnapshotItem {
                    path: valid,
                    base_hash,
                    deleted: true,
                    size: 0,
                });
            }
        }
    }
    let saved_at = unix_secs();
    let state = SnapshotState {
        version: FORMAT_VERSION,
        project: session.project_path.clone(),
        session: session.session_id.clone(),
        pid: std::process::id(),
        saved_at,
        items,
    };
    let text = toml::to_string(&state).map_err(|error| error.to_string())?;
    fs::write(tmp_dir.join("state.toml"), text).map_err(|error| error.to_string())?;
    if cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err("cancelled".to_owned());
    }
    // Replace this session's old folder with the fresh snapshot.
    if session.dir.exists() {
        let _ = fs::remove_dir_all(&session.dir);
    }
    let moved = fs::rename(&tmp_dir, &session.dir).map_err(|error| error.to_string());
    if cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_dir_all(&tmp_dir);
        let _ = fs::remove_dir_all(&session.dir);
        return Err("cancelled".to_owned());
    }
    moved?;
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
    write_snapshot(project, session, cancel)?;
    Ok(())
}

/// Test helper: the recovery folder for one project path.
#[cfg(test)]
pub(crate) fn project_recovery_dir_for_test(path: &Path) -> Option<PathBuf> {
    let canonical = canonical_project_path(path);
    Some(crate::settings::recovery_root()?.join(project_hash(&canonical)))
}

/// Test helper: leaves the session's files on disk but unregisters it, as if
/// the process had crashed.
#[cfg(test)]
pub(crate) fn simulate_crash_for_test(app: &App) {
    if let Some(session) = app.recovery.session.as_ref() {
        active_sessions()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&session.session_id);
    }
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
                            format_time(candidate.saved_at),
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
