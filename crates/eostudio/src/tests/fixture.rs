//! Shared imported-project fixtures for the app tests (r2-tests).
//!
//! Importing the real server and client data creates about 17,000 project files.
//! The first test that needs a fixture imports it once into a shared directory under
//! the temp folder; every test then gets its own hard-linked (or copied across volumes)
//! project directory. Manifests record a hash per file so changed, missing or added
//! fixture files can be named if a test ever modifies the shared project.

use super::harness::{read_client_tree, read_tree};
use eostudio_core::project::{NativeFs, Project};
use eostudio_formats::client;
use eostudio_formats::vanilla;
use eostudio_testdata::fixture;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const FIXTURE_VERSION: &str = "1";
const FALLBACK_ROOT_PREFIX: &str = "eostudio-test-fixtures-";
const RUN_ROOT_PREFIX: &str = "eostudio-test-fixture-run-";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FixtureKind {
    Server,
    Client,
}

impl FixtureKind {
    fn name(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Client => "client",
        }
    }

    fn project_name(self) -> &'static str {
        match self {
            Self::Server => "A1 Test Project",
            Self::Client => "A4 Test Project",
        }
    }
}

struct FixtureState {
    root: PathBuf,
    _lease: fixture::RootLease,
    server: OnceLock<PathBuf>,
    client: OnceLock<PathBuf>,
}

fn fnv_add(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn fnv_str(mut hash: u64, text: &str) -> u64 {
    hash = fnv_add(hash, &(text.len() as u64).to_le_bytes());
    fnv_add(hash, text.as_bytes())
}

fn default_root() -> PathBuf {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    hash = fnv_str(hash, env!("CARGO_MANIFEST_DIR"));
    hash = fnv_str(hash, FIXTURE_VERSION);
    if let Some(testdata) = eostudio_testdata::path() {
        hash = fnv_str(hash, &testdata.to_string_lossy());
        for directory in ["server", "client"] {
            let path = testdata.join(directory);
            let modified = fs::metadata(&path)
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |duration| duration.as_nanos());
            hash = fnv_str(hash, &format!("{directory}:{modified}"));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        hash = fnv_str(hash, &exe.to_string_lossy());
        if let Ok(metadata) = fs::metadata(&exe) {
            hash = fnv_add(hash, &metadata.len().to_le_bytes());
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |duration| duration.as_nanos());
            hash = fnv_add(hash, &modified.to_le_bytes());
        }
    }
    std::env::temp_dir().join(format!("{FALLBACK_ROOT_PREFIX}{hash:016x}"))
}

fn fixture_state() -> &'static FixtureState {
    static STATE: OnceLock<FixtureState> = OnceLock::new();
    STATE.get_or_init(|| {
        let root = std::env::var_os("EOSTUDIO_TEST_FIXTURE_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(default_root);
        let lease = fixture::RootLease::acquire(&root).unwrap_or_else(|error| {
            panic!(
                "could not acquire shared test fixture root {}: {error}",
                root.display()
            )
        });
        let parent = std::env::temp_dir();
        fixture::sweep_stale_roots(&parent, FALLBACK_ROOT_PREFIX, &root);
        fixture::sweep_stale_roots(&parent, RUN_ROOT_PREFIX, &root);
        FixtureState {
            root,
            _lease: lease,
            server: OnceLock::new(),
            client: OnceLock::new(),
        }
    })
}

fn timing_enabled() -> bool {
    std::env::var_os("EOSTUDIO_TEST_FIXTURE_TIMING").is_some()
}

fn unique_suffix() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    format!(
        "{}-{nanos}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// How long a test process waits for another process to finish creating the shared
/// fixture before failing with a clear timeout. Only contention retries; any other lock
/// error fails immediately with the lock path.
const FIXTURE_LOCK_TIMEOUT: Duration = Duration::from_secs(10 * 60);

fn lock_exclusive(path: &Path) -> File {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .unwrap_or_else(|error| panic!("open fixture lock {}: {error}", path.display()));
    let started = Instant::now();
    loop {
        #[allow(clippy::incompatible_msrv)]
        match file.try_lock() {
            Ok(()) => return file,
            Err(std::fs::TryLockError::WouldBlock) => {
                if started.elapsed() >= FIXTURE_LOCK_TIMEOUT {
                    panic!(
                        "timed out after {} seconds waiting for fixture lock {} (held by another process)",
                        FIXTURE_LOCK_TIMEOUT.as_secs(),
                        path.display()
                    );
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(std::fs::TryLockError::Error(error)) => {
                panic!("could not lock fixture lock {}: {error}", path.display());
            }
        }
    }
}

fn cleanup_staging(root: &Path, variant: &str) {
    let prefix = format!("{}{variant}-", fixture::STAGING_PREFIX);
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn imported_project(kind: FixtureKind, server: &Path, client_dir: Option<&Path>) -> Project {
    let mut project =
        Project::from_preset("0.0.28", kind.project_name()).expect("create fixture preset");
    let server_files = read_tree(server);
    vanilla::import(&server_files, &mut project).expect("import vanilla server fixture data");
    if kind == FixtureKind::Client {
        let client_dir = client_dir.expect("client fixture needs client test data");
        let client_files = read_client_tree(client_dir);
        client::import(&client_files, &mut project).expect("import vanilla client fixture data");
    }
    project
}

fn build_variant(kind: FixtureKind, server: &Path, client_dir: Option<&Path>, staging: &Path) {
    let mut project = match kind {
        FixtureKind::Server => imported_project(kind, server, client_dir),
        FixtureKind::Client => {
            fresh_client_project(server, client_dir.expect("client fixture data")).clone()
        }
    };
    let root = staging.to_string_lossy().into_owned();
    project
        .save_bulk(&NativeFs, &root)
        .expect("save imported fixture project");
}

fn ensure_variant(kind: FixtureKind, server: &Path, client_dir: Option<&Path>) -> PathBuf {
    let state = fixture_state();
    let root = &state.root;
    fs::create_dir_all(root)
        .unwrap_or_else(|error| panic!("create shared fixture root {}: {error}", root.display()));
    let dir = root.join(kind.name());
    let manifest = root.join(format!("{}{}", kind.name(), fixture::MANIFEST_SUFFIX));
    let lock_path = root.join(format!("{}.lock", kind.name()));
    let lock = lock_exclusive(&lock_path);
    if dir.exists() {
        if manifest.exists() {
            let start = Instant::now();
            fixture::verify_manifest(&dir, &manifest).unwrap_or_else(|error| panic!("{error}"));
            if timing_enabled() {
                eprintln!(
                    "test fixture {} verified in {:.1} ms",
                    kind.name(),
                    start.elapsed().as_secs_f64() * 1000.0
                );
            }
        } else {
            // Only a crashed creator can leave a final directory without its manifest,
            // because the manifest is published first; rebuild it.
            let _ = fs::remove_dir_all(&dir);
        }
    }
    if !dir.exists() {
        let _ = fs::remove_file(&manifest);
        cleanup_staging(root, kind.name());
        let staging = root.join(format!(
            "{}{}-{}",
            fixture::STAGING_PREFIX,
            kind.name(),
            unique_suffix()
        ));
        let start = Instant::now();
        build_variant(kind, server, client_dir, &staging);
        let built = start.elapsed();
        let hash_start = Instant::now();
        let (hash, files) = fixture::write_manifest(&staging, &manifest).unwrap_or_else(|error| {
            let _ = fs::remove_dir_all(&staging);
            panic!("hash shared test fixture {}: {error}", staging.display())
        });
        let hashed = hash_start.elapsed();
        if let Err(error) = fs::rename(&staging, &dir) {
            let _ = fs::remove_dir_all(&staging);
            let _ = fs::remove_file(&manifest);
            panic!(
                "publish shared test fixture {} to {}: {error}",
                staging.display(),
                dir.display()
            );
        }
        if timing_enabled() {
            eprintln!(
                "test fixture {} imported {} files in {:.1} ms, hashed {hash} in {:.1} ms",
                kind.name(),
                files,
                built.as_secs_f64() * 1000.0,
                hashed.as_secs_f64() * 1000.0
            );
        }
    }
    drop(lock);
    dir
}

fn fixture_dir(kind: FixtureKind, server: &Path, client_dir: Option<&Path>) -> PathBuf {
    let state = fixture_state();
    match kind {
        FixtureKind::Server => state
            .server
            .get_or_init(|| ensure_variant(kind, server, client_dir))
            .clone(),
        FixtureKind::Client => state
            .client
            .get_or_init(|| ensure_variant(kind, server, client_dir))
            .clone(),
    }
}

fn copy_fixture(
    kind: FixtureKind,
    server: &Path,
    client_dir: Option<&Path>,
    project_dir: &Path,
    full: bool,
) {
    let source = fixture_dir(kind, server, client_dir);
    let start = Instant::now();
    let report = if full {
        fixture::copy_tree_full(&source, project_dir)
    } else {
        fixture::copy_tree_links(&source, project_dir)
    }
    .unwrap_or_else(|error| {
        panic!(
            "copy shared fixture {} to {}: {error}",
            source.display(),
            project_dir.display()
        )
    });
    if timing_enabled() {
        eprintln!(
            "test fixture {} copy {} files ({} hard links, {} copies) in {:.1} ms to {}",
            kind.name(),
            report.files,
            report.linked,
            report.copied,
            start.elapsed().as_secs_f64() * 1000.0,
            project_dir.display()
        );
    }
}

pub(super) fn materialize_server(server: &Path, project_dir: &Path) {
    copy_fixture(FixtureKind::Server, server, None, project_dir, false);
}

pub(super) fn materialize_client(server: &Path, client_dir: &Path, project_dir: &Path) {
    copy_fixture(
        FixtureKind::Client,
        server,
        Some(client_dir),
        project_dir,
        false,
    );
}

pub(super) fn materialize_client_full(server: &Path, client_dir: &Path, project_dir: &Path) {
    copy_fixture(
        FixtureKind::Client,
        server,
        Some(client_dir),
        project_dir,
        true,
    );
}

fn patch_manifest_name(project_dir: &Path, name: &str) {
    let manifest = project_dir.join("eostudio.toml");
    fixture::unshare_file(&manifest)
        .unwrap_or_else(|error| panic!("unshare {}: {error}", manifest.display()));
    let text = fs::read_to_string(&manifest)
        .unwrap_or_else(|error| panic!("read {}: {error}", manifest.display()));
    let patched = text.replace("name = \"A4 Test Project\"", &format!("name = \"{name}\""));
    assert_ne!(
        text, patched,
        "client fixture manifest carries the A4 project name: {text}"
    );
    fs::write(&manifest, patched)
        .unwrap_or_else(|error| panic!("write {}: {error}", manifest.display()));
}

pub(super) fn materialize_tree(server: &Path, client_dir: &Path, project_dir: &Path, full: bool) {
    copy_fixture(
        FixtureKind::Client,
        server,
        Some(client_dir),
        project_dir,
        full,
    );
    patch_manifest_name(project_dir, "A3 Tree Test Project");
}

/// Materializes the client fixture under a different project name, for helpers whose
/// existing fixtures had their own manifest name.
pub(super) fn materialize_client_named(
    server: &Path,
    client_dir: &Path,
    project_dir: &Path,
    name: &str,
) {
    copy_fixture(
        FixtureKind::Client,
        server,
        Some(client_dir),
        project_dir,
        false,
    );
    patch_manifest_name(project_dir, name);
}

/// Materializes the client fixture, runs `prepare` on a clean project copy, and saves
/// the changed project files into `project_dir` (unchanged files stay hard-linked).
pub(super) fn prepare_client_project<T>(
    server: &Path,
    client_dir: &Path,
    project_dir: &Path,
    name: &str,
    prepare: impl FnOnce(&mut Project) -> T,
) -> T {
    copy_fixture(
        FixtureKind::Client,
        server,
        Some(client_dir),
        project_dir,
        false,
    );
    let mut project = client_project(server, client_dir);
    project.manifest.name = name.to_owned();
    let prepared = prepare(&mut project);
    project.mark_all_dirty();
    let root = project_dir.to_string_lossy().into_owned();
    project
        .save(&NativeFs, &root)
        .expect("save prepared fixture project");
    prepared
}

fn fresh_client_project(server: &Path, client_dir: &Path) -> &'static Project {
    static FRESH: OnceLock<Project> = OnceLock::new();
    FRESH.get_or_init(|| imported_project(FixtureKind::Client, server, Some(client_dir)))
}

fn reorder_by_keys<K: std::hash::Hash + Eq + Clone, V>(
    map: &mut indexmap::IndexMap<K, V>,
    order: &[K],
) {
    let mut old = std::mem::take(map);
    let mut reordered = indexmap::IndexMap::with_capacity(old.len());
    for key in order {
        if let Some(value) = old.shift_remove(key) {
            reordered.insert(key.clone(), value);
        }
    }
    for (key, value) in old {
        reordered.insert(key, value);
    }
    *map = reordered;
}

/// Copies the import's insertion order into a clean loaded project so helpers that scan
/// the returned project pick the same records as the old per-test import did.
fn reorder_to_import_order(project: &mut Project, fresh: &Project) {
    let keys: Vec<String> = fresh.tables.keys().cloned().collect();
    reorder_by_keys(&mut project.tables, &keys);
    for (table, fresh_records) in &fresh.tables {
        let keys: Vec<eostudio_core::keys::Key> = fresh_records.keys().cloned().collect();
        if let Some(records) = project.tables.get_mut(table) {
            reorder_by_keys(records, &keys);
        }
    }
    let keys: Vec<String> = fresh.attached.keys().cloned().collect();
    reorder_by_keys(&mut project.attached, &keys);
    for (table, fresh_owners) in &fresh.attached {
        let keys: Vec<eostudio_core::keys::Key> = fresh_owners.keys().cloned().collect();
        if let Some(owners) = project.attached.get_mut(table) {
            reorder_by_keys(owners, &keys);
        }
    }
    let keys: Vec<eostudio_core::keys::Key> = fresh.map_documents.keys().cloned().collect();
    reorder_by_keys(&mut project.map_documents, &keys);
    let keys: Vec<eostudio_core::keys::Key> = fresh.quests.keys().cloned().collect();
    reorder_by_keys(&mut project.quests, &keys);
    let keys: Vec<eostudio_core::keys::Key> = fresh.quest_meta.keys().cloned().collect();
    reorder_by_keys(&mut project.quest_meta, &keys);
    let keys: Vec<String> = fresh.passthrough.keys().cloned().collect();
    reorder_by_keys(&mut project.passthrough, &keys);
    let keys: Vec<String> = fresh.client_files.keys().cloned().collect();
    reorder_by_keys(&mut project.client_files, &keys);
    let keys: Vec<String> = fresh.graphics.files.keys().cloned().collect();
    reorder_by_keys(&mut project.graphics.files, &keys);
    let keys: Vec<String> = fresh.schemas.keys().cloned().collect();
    reorder_by_keys(&mut project.schemas, &keys);
    let keys: Vec<String> = fresh.schema_files.keys().cloned().collect();
    reorder_by_keys(&mut project.schema_files, &keys);
}

/// A clean clone of the imported client fixture project, matching the project data
/// returned by the original per-test import helper (clean saved state and Key order).
pub(super) fn client_project(server: &Path, client_dir: &Path) -> Project {
    static TEMPLATE: OnceLock<Project> = OnceLock::new();
    TEMPLATE
        .get_or_init(|| {
            let fresh = fresh_client_project(server, client_dir);
            let dir = fixture_dir(FixtureKind::Client, server, Some(client_dir));
            let root = dir.to_string_lossy().into_owned();
            let mut project = Project::load(&NativeFs, &root).unwrap_or_else(|error| {
                panic!("load shared client fixture {}: {error}", dir.display())
            });
            reorder_to_import_order(&mut project, fresh);
            project
        })
        .clone()
}

pub(super) fn unshare_file(path: &Path) {
    fixture::unshare_file(path)
        .unwrap_or_else(|error| panic!("unshare {} before direct write: {error}", path.display()));
}
