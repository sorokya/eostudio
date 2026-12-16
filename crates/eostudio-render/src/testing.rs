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

use crate::types::{BitmapRef, BitmapSource, Rgba8};

/// An in-memory bitmap source for unit tests.
#[derive(Debug, Default, Clone)]
pub struct MemoryBitmapSource {
    bitmaps: HashMap<BitmapRef, Arc<Rgba8>>,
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
}

impl BitmapSource for MemoryBitmapSource {
    fn size(&self, r: BitmapRef) -> Option<(u32, u32)> {
        self.bitmaps
            .get(&r)
            .map(|image| (image.width, image.height))
    }

    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        self.bitmaps.get(&r).cloned()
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
}

impl ProjectBitmapSource {
    /// Creates a source over `project`, reading PNGs through `fs` rooted at
    /// `root` (the project directory, or `""`).
    pub fn new(project: Project, fs: Arc<dyn Fs>, root: impl Into<String>) -> Self {
        let root = root.into();
        let root = root.trim_end_matches('/').to_owned();
        Self {
            project,
            fs,
            root,
            cache: Mutex::new(HashMap::new()),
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
    fn size(&self, r: BitmapRef) -> Option<(u32, u32)> {
        self.load(r).map(|image| (image.width, image.height))
    }

    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        self.load(r)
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

    /// Compares `actual` against the committed synthetic golden
    /// `crates/eostudio-render/tests/golden/<name>.png`.
    ///
    /// On mismatch writes `<name>.actual.png` next to the baseline and panics.
    /// With `EOSTUDIO_BLESS=1` writes/updates the baseline instead. Only use
    /// this for images made from test-authored bitmaps; real game art must use
    /// [`assert_local_golden`].
    pub fn assert_golden(name: &str, actual: &Rgba8) {
        assert_golden_at(&synthetic_golden_dir(), name, actual, "synthetic");
    }

    /// Compares `actual` against the local, gitignored golden
    /// `target/goldens/<name>.png`.
    ///
    /// Use this for renders from real test data. Mismatches write
    /// `<name>.actual.png` in the same directory and panic; `EOSTUDIO_BLESS=1`
    /// updates the local baseline. Real-data goldens are local, human-reviewed
    /// baselines and are never committed.
    pub fn assert_local_golden(name: &str, actual: &Rgba8) {
        assert_golden_at(&local_golden_dir(), name, actual, "local");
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

    fn assert_golden_at(dir: &Path, name: &str, actual: &Rgba8, kind: &str) {
        let baseline_path = dir.join(format!("{name}.png"));
        let actual_path = dir.join(format!("{name}.actual.png"));
        let bless = std::env::var_os("EOSTUDIO_BLESS").is_some_and(|value| value == "1");

        let mismatch = match std::fs::read(&baseline_path) {
            Ok(bytes) => match decode(&bytes) {
                Ok(expected) => {
                    if expected == *actual {
                        let _ = std::fs::remove_file(&actual_path);
                        return;
                    }
                    Some(describe_difference(&expected, actual))
                }
                Err(error) => Some(format!("baseline is not a valid PNG: {error}")),
            },
            Err(_) => Some("baseline is missing".to_owned()),
        };

        let encoded = encode(actual);
        if bless {
            if let Some(parent) = baseline_path.parent() {
                std::fs::create_dir_all(parent).expect("create golden directory");
            }
            std::fs::write(&baseline_path, &encoded).expect("write golden baseline");
            let _ = std::fs::remove_file(&actual_path);
            return;
        }

        if let Some(parent) = actual_path.parent() {
            std::fs::create_dir_all(parent).expect("create golden actual directory");
        }
        std::fs::write(&actual_path, &encoded).expect("write golden actual PNG");
        panic!(
            "{kind} golden `{name}` mismatch ({}) at {}; wrote {}; run with EOSTUDIO_BLESS=1 to update",
            mismatch.unwrap_or_else(|| "images differ".to_owned()),
            baseline_path.display(),
            actual_path.display(),
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use golden::{assert_golden, assert_local_golden, local_golden_dir, synthetic_golden_dir};
