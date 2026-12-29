//! Test support for renderer tests (M4 R1a).
//!
//! Available with `#[cfg(test)]` inside this crate and behind the non-default
//! `testing` cargo feature for other crates/tests. It contains:
//!
//! - [`MemoryBitmapSource`]: a small in-memory [`BitmapSource`] for unit tests.
//! - [`ProjectBitmapSource`]: a [`BitmapSource`] over an EO Studio project's
//!   `gfx/` store (`eostudio-core` graphics metadata + `eostudio-egf` PNG
//!   decode), caching decoded images as `Arc<Rgba8>`.
//! - [`assert_golden`] / [`assert_local_golden`]: golden PNG comparison with
//!   `*.actual.png` on mismatch and `EOSTUDIO_BLESS=1` to update.
//!
//! **Committed versus local goldens.** Only synthetic goldens made from
//! test-authored bitmaps may be committed, under
//! `crates/eostudio-render/tests/golden/` (`assert_golden`). Goldens rendered
//! from real game data must never be committed: use [`assert_local_golden`],
//! which stores baselines under the gitignored workspace `target/goldens/`.
//! Those are local, human-reviewed baselines for checking against the real
//! client (DESIGN.md §9, M4 acceptance).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eostudio_core::project::{Fs, Project};

use crate::types::{BitmapRef, BitmapSource, ComposeCache, ComposeLayer, Rgba8};

/// Reports one performance measurement and checks its budget.
///
/// Budget overruns panic in `cargo xtask perf` and normal test runs, but only
/// warn when `cargo xtask check` sets `EOSTUDIO_PERF_WARN_ONLY=1`.
/// `release_only` budgets print in debug but are enforced in release builds.
#[cfg(test)]
pub(crate) fn perf_budget(label: &str, measured_ms: f64, budget_ms: f64, release_only: bool) {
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

/// An in-memory bitmap source for unit tests.
#[derive(Debug, Default, Clone)]
pub struct MemoryBitmapSource {
    bitmaps: HashMap<BitmapRef, Arc<Rgba8>>,
    composed: Arc<Mutex<ComposeCache>>,
    tables: Option<Arc<eostudio_core::client_tables::ClientTables>>,
}

impl MemoryBitmapSource {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces a bitmap.
    pub fn insert(&mut self, key: BitmapRef, image: Rgba8) -> &mut Self {
        self.bitmaps.insert(key, Arc::new(image));
        self
    }

    pub fn with(mut self, key: BitmapRef, image: Rgba8) -> Self {
        self.insert(key, image);
        self
    }

    /// Uses editable client drawing tables for scene builders.
    pub fn with_tables(mut self, tables: Arc<eostudio_core::client_tables::ClientTables>) -> Self {
        self.tables = Some(tables);
        self
    }

    pub fn set_tables(&mut self, tables: Arc<eostudio_core::client_tables::ClientTables>) {
        self.tables = Some(tables);
    }
}

impl BitmapSource for MemoryBitmapSource {
    fn client_tables(&self) -> Arc<eostudio_core::client_tables::ClientTables> {
        self.tables
            .clone()
            .unwrap_or_else(eostudio_core::client_tables::defaults_03x_shared)
    }

    fn size(&self, r: BitmapRef) -> Option<(u32, u32)> {
        if let Some((width, height)) = self
            .composed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .size(r)
        {
            return Some((width, height));
        }
        self.bitmaps
            .get(&r)
            .map(|image| (image.width, image.height))
    }

    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        if let Some(image) = self
            .composed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pixels(r)
        {
            return Some(image);
        }
        self.bitmaps.get(&r).cloned()
    }

    fn compose_cell(&self, width: u32, height: u32, layers: &[ComposeLayer]) -> Option<BitmapRef> {
        let inputs: Vec<Option<Arc<Rgba8>>> = layers
            .iter()
            .map(|layer| self.bitmaps.get(&layer.src).cloned())
            .collect();
        self.composed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .resolve(width, height, layers, &inputs)
    }
}

/// A [`BitmapSource`] over an EO Studio project's graphics store.
///
/// `Project` stores one PNG per bitmap under `gfx/gfxNNN/<id>.png` and reads
/// them lazily through an [`Fs`]; this source decodes PNGs through
/// `eostudio-egf::png` on first use and caches each decoded image (including
/// failures) as `Arc<Rgba8>`. The project's graphics file name for a library
/// number is `gfx{:03}` (for example `BitmapRef { gfx: 21, .. }` is `gfx021`).
///
/// The PNG pixels are kept as RGB; the black colour key is applied by the
/// rasteriser per blend mode (`docs/rendering/map.md` §5.1).
pub struct ProjectBitmapSource {
    project: Project,
    fs: Arc<dyn Fs>,
    root: String,
    cache: Mutex<HashMap<BitmapRef, Option<Arc<Rgba8>>>>,
    composed: Mutex<ComposeCache>,
    tables: Arc<eostudio_core::client_tables::ClientTables>,
}

impl ProjectBitmapSource {
    /// Creates a source over `project`, reading PNGs through `fs` rooted at
    /// `root` (the project directory, or `""`).
    pub fn new(project: Project, fs: Arc<dyn Fs>, root: impl Into<String>) -> Self {
        let root = root.into();
        let root = root.trim_end_matches('/').to_owned();
        let tables = Arc::new(project.client_tables.clone());
        Self {
            project,
            fs,
            root,
            cache: Mutex::new(HashMap::new()),
            composed: Mutex::new(ComposeCache::new()),
            tables,
        }
    }

    /// Clones `project` metadata into a new source.
    pub fn from_project(project: &Project, fs: Arc<dyn Fs>, root: impl Into<String>) -> Self {
        Self::new(project.clone(), fs, root)
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The project graphics file stem for an EGF library number.
    pub fn gfx_file_name(gfx: u16) -> String {
        format!("gfx{gfx:03}")
    }

    fn load(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        if let Some(image) = self
            .composed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pixels(r)
        {
            return Some(image);
        }
        {
            let cache = self
                .cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(cached) = cache.get(&r) {
                return cached.clone();
            }
        }
        let file = Self::gfx_file_name(r.gfx);
        let loaded = self
            .project
            .gfx_load_image(self.fs.as_ref(), &self.root, &file, r.id)
            .ok()
            .map(|image| {
                Arc::new(Rgba8 {
                    width: image.width,
                    height: image.height,
                    pixels: image.pixels,
                })
            });
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cache.insert(r, loaded.clone());
        loaded
    }
}

impl BitmapSource for ProjectBitmapSource {
    fn client_tables(&self) -> Arc<eostudio_core::client_tables::ClientTables> {
        self.tables.clone()
    }

    fn size(&self, r: BitmapRef) -> Option<(u32, u32)> {
        self.load(r).map(|image| (image.width, image.height))
    }

    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        self.load(r)
    }

    fn compose_cell(&self, width: u32, height: u32, layers: &[ComposeLayer]) -> Option<BitmapRef> {
        let inputs: Vec<Option<Arc<Rgba8>>> =
            layers.iter().map(|layer| self.load(layer.src)).collect();
        self.composed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .resolve(width, height, layers, &inputs)
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod golden {
    use std::path::{Path, PathBuf};

    use eostudio_egf::bitmap::Rgba8Image;
    use eostudio_egf::png::{decode_png, encode_png};

    use crate::types::Rgba8;

    /// Directory for committed synthetic goldens:
    /// `crates/eostudio-render/tests/golden/`.
    pub fn synthetic_golden_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
    }

    /// Directory for local real-data goldens: workspace `target/goldens/`.
    pub fn local_golden_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("target/goldens")
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum GoldenKind {
        Synthetic,
        Local,
    }

    impl GoldenKind {
        fn label(self) -> &'static str {
            match self {
                Self::Synthetic => "synthetic",
                Self::Local => "local",
            }
        }

        fn missing_is_created(self) -> bool {
            matches!(self, Self::Local)
        }
    }

    /// Compares `actual` against the committed synthetic golden
    /// `crates/eostudio-render/tests/golden/<name>.png`.
    ///
    /// On mismatch writes `<name>.actual.png` next to the baseline and panics.
    /// With `EOSTUDIO_BLESS=1` writes/updates the baseline instead. Only use
    /// this for images made from test-authored bitmaps; real game art must use
    /// [`assert_local_golden`].
    pub fn assert_golden(name: &str, actual: &Rgba8) {
        assert_golden_at(
            &synthetic_golden_dir(),
            name,
            actual,
            GoldenKind::Synthetic,
            bless_from_env(),
        );
    }

    /// Compares `actual` against the local, gitignored golden
    /// `target/goldens/<name>.png`.
    ///
    /// Use this for renders from real test data. A missing local baseline is
    /// created from `actual` and the test passes with a notice to review it
    /// (fresh checkouts do not have local goldens). A present-but-different
    /// baseline writes `<name>.actual.png` and panics; `EOSTUDIO_BLESS=1`
    /// updates an existing local baseline. Real-data goldens are local,
    /// human-reviewed baselines and are never committed.
    pub fn assert_local_golden(name: &str, actual: &Rgba8) {
        assert_golden_at(
            &local_golden_dir(),
            name,
            actual,
            GoldenKind::Local,
            bless_from_env(),
        );
    }

    fn bless_from_env() -> bool {
        std::env::var_os("EOSTUDIO_BLESS").is_some_and(|value| value == "1")
    }

    fn encode(image: &Rgba8) -> Vec<u8> {
        let egf_image = Rgba8Image {
            width: image.width,
            height: image.height,
            pixels: image.pixels.clone(),
        };
        encode_png(&egf_image).expect("encode golden RGBA8 PNG")
    }

    fn decode(bytes: &[u8]) -> Result<Rgba8, String> {
        let image = decode_png(bytes).map_err(|error| error.to_string())?;
        Ok(Rgba8 {
            width: image.width,
            height: image.height,
            pixels: image.pixels,
        })
    }

    fn describe_difference(expected: &Rgba8, actual: &Rgba8) -> String {
        if expected.width != actual.width || expected.height != actual.height {
            return format!(
                "dimensions differ: expected {}x{}, actual {}x{}",
                expected.width, expected.height, actual.width, actual.height
            );
        }
        let pixels = (expected.width as usize) * (expected.height as usize);
        let mut differing = 0usize;
        let mut first: Option<(u32, u32, [u8; 4], [u8; 4])> = None;
        for index in 0..pixels {
            let at = index * 4;
            let e = &expected.pixels[at..at + 4];
            let a = &actual.pixels[at..at + 4];
            if e != a {
                differing += 1;
                if first.is_none() {
                    let x = (index % expected.width as usize) as u32;
                    let y = (index / expected.width as usize) as u32;
                    first = Some((x, y, [e[0], e[1], e[2], e[3]], [a[0], a[1], a[2], a[3]]));
                }
            }
        }
        match first {
            Some((x, y, e, a)) => format!(
                "{differing} pixel(s) differ; first at ({x},{y}): expected {e:?}, actual {a:?}"
            ),
            None => "images differ".to_owned(),
        }
    }

    fn write_baseline(path: &Path, actual: &Rgba8) {
        let encoded = encode(actual);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create golden directory");
        }
        std::fs::write(path, encoded).expect("write golden baseline");
    }

    fn assert_golden_at(dir: &Path, name: &str, actual: &Rgba8, kind: GoldenKind, bless: bool) {
        let baseline_path = dir.join(format!("{name}.png"));
        let actual_path = dir.join(format!("{name}.actual.png"));

        let bytes = match std::fs::read(&baseline_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if kind.missing_is_created() {
                    write_baseline(&baseline_path, actual);
                    let _ = std::fs::remove_file(&actual_path);
                    eprintln!(
                        "created local golden {}; review it",
                        baseline_path.display()
                    );
                    return;
                }
                let mismatch = "baseline is missing".to_owned();
                if bless {
                    write_baseline(&baseline_path, actual);
                    let _ = std::fs::remove_file(&actual_path);
                    return;
                }
                let encoded = encode(actual);
                if let Some(parent) = actual_path.parent() {
                    std::fs::create_dir_all(parent).expect("create golden actual directory");
                }
                std::fs::write(&actual_path, encoded).expect("write golden actual PNG");
                panic!(
                    "{} golden `{name}` mismatch ({mismatch}) at {}; wrote {}; run with EOSTUDIO_BLESS=1 to update",
                    kind.label(),
                    baseline_path.display(),
                    actual_path.display(),
                );
            }
            Err(error) => {
                panic!(
                    "cannot read {} golden baseline {}: {error}",
                    kind.label(),
                    baseline_path.display()
                );
            }
        };

        let mismatch = match decode(&bytes) {
            Ok(expected) => {
                if expected == *actual {
                    let _ = std::fs::remove_file(&actual_path);
                    return;
                }
                describe_difference(&expected, actual)
            }
            Err(error) => format!("baseline is not a valid PNG: {error}"),
        };

        if bless {
            write_baseline(&baseline_path, actual);
            let _ = std::fs::remove_file(&actual_path);
            return;
        }

        let encoded = encode(actual);
        if let Some(parent) = actual_path.parent() {
            std::fs::create_dir_all(parent).expect("create golden actual directory");
        }
        std::fs::write(&actual_path, encoded).expect("write golden actual PNG");
        panic!(
            "{} golden `{name}` mismatch ({mismatch}) at {}; wrote {}; run with EOSTUDIO_BLESS=1 to update",
            kind.label(),
            baseline_path.display(),
            actual_path.display(),
        );
    }

    #[cfg(test)]
    mod tests {
        use std::path::{Path, PathBuf};
        use std::sync::atomic::{AtomicU64, Ordering};

        use super::{GoldenKind, assert_golden_at, decode};
        use crate::types::Rgba8;

        struct TempDir {
            path: PathBuf,
        }

        impl TempDir {
            fn new(label: &str) -> Self {
                static NEXT: AtomicU64 = AtomicU64::new(0);
                let counter = NEXT.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!(
                    "eostudio-render-golden-{label}-{}-{counter}",
                    std::process::id()
                ));
                std::fs::create_dir_all(&path).expect("create temp golden directory");
                Self { path }
            }

            fn path(&self) -> &Path {
                &self.path
            }
        }

        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.path);
            }
        }

        fn read_image(path: &Path) -> Rgba8 {
            let bytes = std::fs::read(path).expect("read PNG");
            decode(&bytes).expect("decode PNG")
        }

        #[test]
        fn local_missing_baseline_is_created_and_present_mismatch_fails() {
            let temp = TempDir::new("local");
            let actual = Rgba8::filled(2, 2, [10, 20, 30, 255]);
            let baseline = temp.path().join("local_missing.png");
            assert!(!baseline.exists());

            // Missing local baseline: created from actual and the test passes.
            assert_golden_at(
                temp.path(),
                "local_missing",
                &actual,
                GoldenKind::Local,
                false,
            );
            assert!(baseline.exists());
            assert_eq!(read_image(&baseline), actual);
            assert!(!temp.path().join("local_missing.actual.png").exists());

            // Matching local baseline passes.
            assert_golden_at(
                temp.path(),
                "local_missing",
                &actual,
                GoldenKind::Local,
                false,
            );

            // Present-but-different local baseline fails and writes .actual.
            let different = Rgba8::filled(2, 2, [40, 50, 60, 255]);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                assert_golden_at(
                    temp.path(),
                    "local_missing",
                    &different,
                    GoldenKind::Local,
                    false,
                );
            }));
            assert!(result.is_err(), "different local baseline must fail");
            assert_eq!(read_image(&baseline), actual);
            assert_eq!(
                read_image(&temp.path().join("local_missing.actual.png")),
                different
            );

            // Bless updates an existing local baseline in place.
            assert_golden_at(
                temp.path(),
                "local_missing",
                &different,
                GoldenKind::Local,
                true,
            );
            assert_eq!(read_image(&baseline), different);
            assert!(!temp.path().join("local_missing.actual.png").exists());
        }

        #[test]
        fn synthetic_missing_baseline_still_fails() {
            let temp = TempDir::new("synthetic");
            let actual = Rgba8::filled(2, 2, [10, 20, 30, 255]);
            let baseline = temp.path().join("synthetic_missing.png");
            assert!(!baseline.exists());

            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                assert_golden_at(
                    temp.path(),
                    "synthetic_missing",
                    &actual,
                    GoldenKind::Synthetic,
                    false,
                );
            }));
            assert!(result.is_err(), "missing synthetic baseline must fail");
            assert!(!baseline.exists());

            // Present synthetic baseline matches and a different one fails.
            assert_golden_at(
                temp.path(),
                "synthetic_missing",
                &actual,
                GoldenKind::Synthetic,
                true,
            );
            assert_eq!(read_image(&baseline), actual);
            let different = Rgba8::filled(2, 2, [40, 50, 60, 255]);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                assert_golden_at(
                    temp.path(),
                    "synthetic_missing",
                    &different,
                    GoldenKind::Synthetic,
                    false,
                );
            }));
            assert!(result.is_err(), "different synthetic baseline must fail");
            assert_eq!(
                read_image(&temp.path().join("synthetic_missing.actual.png")),
                different
            );
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use golden::{assert_golden, assert_local_golden, local_golden_dir, synthetic_golden_dir};
