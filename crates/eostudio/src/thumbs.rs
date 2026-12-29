//! Lazy thumbnail service and record-icon resolution (M3 A2).
//!
//! [`ThumbService`] decodes EGF bitmaps stored as PNGs in a project's `gfx/`
//! tree on a small worker pool, scales them to the requested thumbnail size
//! with nearest-neighbour sampling, applies the EO pure-black colour key, and
//! keeps decoded [`bevel::Image`]s in a pixel-budgeted LRU cache.
//!
//! Workers deliver [`ThumbReady`] messages through a [`bevel::Sender`] from
//! `Ui::sender()` (bevel background work, docs/bevel-notes.md §14). Requests
//! for the same [`ThumbKey`] while it is pending are deduplicated; a finished
//! image is inserted into the cache before the message is sent, so the
//! receiver can call [`ThumbService::get`] immediately.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use bevel::{Image, Sender};
use eostudio_core::client_tables::ClientTables;
use eostudio_core::gfx_ids;
use eostudio_core::gfx_lib::{self, GfxEntry, LibraryLayout, SheetKind};
use eostudio_core::project::{Fs, GFX_DIR, Project, SeenContentTracker};
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::Role;
use eostudio_egf::bitmap::Rgba8Image;
use eostudio_egf::png::decode_png;
use eostudio_render::effect_timing_with;
use eostudio_render::effects::{
    EffectLayer, effect_flags_with, record_icon_bitmap, record_icon_source_rect,
};
use thiserror::Error;

use crate::table_icons;

pub use crate::table_icons::table_icon;

/// Default thumbnail cache size: 64 MiB of RGBA pixels.
pub const DEFAULT_CACHE_BYTES: usize = 64 * 1024 * 1024;
/// Default number of decode worker threads.
pub const DEFAULT_WORKERS: usize = 4;

/// The requested thumbnail size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThumbSize {
    /// A 16x16 image (project tree and report-list icons).
    Small16,
    /// A 32x32 image (large-icon lists and pickers).
    Large32,
    /// A 64x64 image (graphics library documents).
    Large64,
    /// The resource's own dimensions, with the colour key applied.
    Native,
}

impl ThumbSize {
    /// The square box edge for the fixed sizes, or `None` for [`ThumbSize::Native`].
    pub fn box_size(self) -> Option<u32> {
        match self {
            Self::Small16 => Some(16),
            Self::Large32 => Some(32),
            Self::Large64 => Some(64),
            Self::Native => None,
        }
    }
}

/// Identifies one thumbnail in a project graphics store.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ThumbKey {
    pub gfx_file: String,
    pub resource_id: u32,
    pub size: ThumbSize,
    /// What stands behind the bitmap (near-black for ground/unkeyed
    /// interface art, see-through for sprites). Part of the key so the shared
    /// `gfx003` file can cache Ground and Top thumbnails separately.
    pub backdrop: gfx_lib::GraphicBackdrop,
}

const ENTRY_KEY_BIT: u32 = 0x8000_0000;

impl ThumbKey {
    pub fn new(gfx_file: impl Into<String>, resource_id: u32, size: ThumbSize) -> Self {
        let gfx_file = gfx_file.into();
        let backdrop = gfx_lib::graphic_backdrop(&gfx_file, resource_id, None);
        Self {
            gfx_file,
            resource_id,
            size,
            backdrop,
        }
    }

    /// A graphics-library entry thumbnail key (distinct from a record-icon
    /// resource key even when the ids coincide).
    pub fn entry(gfx_file: impl Into<String>, entry_id: u32, size: ThumbSize) -> Self {
        let gfx_file = gfx_file.into();
        let backdrop = gfx_lib::graphic_backdrop(&gfx_file, entry_id, None);
        Self {
            gfx_file,
            resource_id: ENTRY_KEY_BIT | (entry_id & !ENTRY_KEY_BIT),
            size,
            backdrop,
        }
    }

    /// Replaces the backdrop, for a bitmap shown on a known map graphic layer.
    pub fn with_backdrop(mut self, backdrop: gfx_lib::GraphicBackdrop) -> Self {
        self.backdrop = backdrop;
        self
    }

    /// Replaces the backdrop from a map graphic layer definition.
    pub fn with_layer(mut self, layer: Option<&eostudio_core::schema::GraphicLayerDef>) -> Self {
        let resource = self.resource_id & !ENTRY_KEY_BIT;
        self.backdrop = gfx_lib::graphic_backdrop(&self.gfx_file, resource, layer);
        self
    }

    /// Whether this key asks for a whole graphics-library entry thumbnail.
    pub fn is_entry(&self) -> bool {
        self.resource_id & ENTRY_KEY_BIT != 0
    }

    /// The graphics entry id of an entry thumbnail key.
    pub fn entry_id(&self) -> Option<u32> {
        self.is_entry().then_some(self.resource_id & !ENTRY_KEY_BIT)
    }
}

/// The message sent to the UI when a scheduled thumbnail has been decoded.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ThumbReady(pub ThumbKey);

impl ThumbReady {
    /// Consumes the message and returns the key.
    pub fn into_key(self) -> ThumbKey {
        self.0
    }
}

/// Thumbnail cache and worker-pool configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThumbConfig {
    /// Maximum total pixels kept in the LRU cache (an RGBA pixel is 4 bytes).
    pub cache_budget_pixels: usize,
    /// Number of decode worker threads (at least one).
    pub worker_threads: usize,
}

impl Default for ThumbConfig {
    fn default() -> Self {
        Self {
            cache_budget_pixels: DEFAULT_CACHE_BYTES / 4,
            worker_threads: DEFAULT_WORKERS,
        }
    }
}

impl ThumbConfig {
    /// Builds a config from a byte budget (rounded down to whole RGBA pixels).
    pub fn with_cache_bytes(cache_bytes: usize) -> Self {
        Self {
            cache_budget_pixels: cache_bytes / 4,
            ..Self::default()
        }
    }
}

/// Errors from reading, decoding or starting thumbnail workers.
#[derive(Debug, Error)]
pub enum ThumbError {
    #[error("reading {gfx_file}/{resource_id}.png: {message}")]
    Read {
        gfx_file: String,
        resource_id: u32,
        message: String,
    },
    #[error("decoding {gfx_file}/{resource_id}: {message}")]
    Decode {
        gfx_file: String,
        resource_id: u32,
        message: String,
    },
    #[error("could not spawn thumbnail worker: {0}")]
    Spawn(#[from] std::io::Error),
}

/// A source of PNG bytes for a graphics resource, usable from worker threads.
pub trait ThumbSource: Send + Sync {
    fn png_bytes(&self, gfx_file: &str, resource_id: u32) -> Result<Vec<u8>, ThumbError>;

    /// The project's client drawing tables used while choosing NPC/effect
    /// representative frames. The default is the built-in 0.3.x preset.
    fn client_tables(&self) -> Arc<ClientTables> {
        eostudio_core::client_tables::defaults_03x_shared()
    }
}

impl<F> ThumbSource for F
where
    F: Fn(&str, u32) -> Result<Vec<u8>, ThumbError> + Send + Sync,
{
    fn png_bytes(&self, gfx_file: &str, resource_id: u32) -> Result<Vec<u8>, ThumbError> {
        self(gfx_file, resource_id)
    }
}

/// Reads project graphics PNGs through the project's [`Fs`] and `gfx/` layout.
pub struct GfxFsSource {
    fs: Arc<dyn Fs>,
    root: String,
    content_tracker: Option<SeenContentTracker>,
    client_tables: Arc<ClientTables>,
}

impl GfxFsSource {
    /// Creates a source rooted at `root` (the project directory, or `""`).
    pub fn new(fs: Arc<dyn Fs>, root: impl Into<String>) -> Self {
        let root = root.into();
        let root = root.trim_end_matches(['/', '\\']).to_owned();
        Self {
            fs,
            root,
            content_tracker: None,
            client_tables: eostudio_core::client_tables::defaults_03x_shared(),
        }
    }

    /// Records PNG bytes read from disk in `tracker` so the file watcher can
    /// ignore metadata-only events for content the app already has.
    pub fn with_content_tracker(mut self, tracker: SeenContentTracker) -> Self {
        self.content_tracker = Some(tracker);
        self
    }

    /// Uses the project's client drawing tables for NPC and effect thumbnails.
    pub fn with_client_tables(mut self, tables: Arc<ClientTables>) -> Self {
        self.client_tables = tables;
        self
    }

    /// The project-relative path of one graphics PNG.
    pub fn png_path(&self, gfx_file: &str, resource_id: u32) -> String {
        let relative = format!("{GFX_DIR}/{gfx_file}/{resource_id}.png");
        if self.root.is_empty() {
            relative
        } else {
            format!("{}/{relative}", self.root)
        }
    }
}

impl ThumbSource for GfxFsSource {
    fn client_tables(&self) -> Arc<ClientTables> {
        self.client_tables.clone()
    }

    fn png_bytes(&self, gfx_file: &str, resource_id: u32) -> Result<Vec<u8>, ThumbError> {
        let relative = format!("{GFX_DIR}/{gfx_file}/{resource_id}.png");
        let path = self.png_path(gfx_file, resource_id);
        let bytes = self.fs.read(&path).map_err(|error| ThumbError::Read {
            gfx_file: gfx_file.to_owned(),
            resource_id,
            message: error.to_string(),
        })?;
        if let Some(tracker) = &self.content_tracker {
            tracker.record(&relative, &bytes);
        }
        Ok(bytes)
    }
}

/// Decodes a project PNG, applies the EO black colour key (except for the
/// interface libraries `gfx001`/`gfx002`, which are drawn unkeyed on opaque
/// black) and scales it.
///
/// EO graphics use pure black `(0, 0, 0)` as their transparency colour. The
/// 0.3.29K client initialises its `TDDColorKey` with `ColorSpaceLowValue = 0`
/// and `ColorSpaceHighValue = 0` (`eo-verity/client/game-0.3.29k/Gfx_bank.cpp:14-16`,
/// and likewise `Gfx_item.cpp:15-17`, `Gfx_subitem.cpp:15-17`,
/// `Gfx_effect.cpp:17-19`) and applies it when drawing surfaces
/// (`Tmainform.h:276-298`, `DEFINE_LOAD_SURFACE`); NPC frame drawing also
/// explicitly sets `clBlack` transparent (`Gfx_npc.cpp:103-108`).
/// `gfx001`/`gfx002` interface art mostly uses black as paint
/// (`docs/rendering/actors.md` §0.1; M4.6 note 13), so their thumbnails keep
/// every pixel opaque.
///
/// For [`ThumbSize::Small16`] and [`ThumbSize::Large32`] the result is a
/// square canvas of that size with the source scaled to fit (preserving aspect
/// ratio, nearest-neighbour) and centred; non-interface thumbnails have
/// transparent padding.
///
/// `source_rect` is the role's first-frame crop from
/// [`gfx_ids::source_rect`] (for example the normal frame of a two-frame
/// `gfx025` spell icon sheet); it is taken before the colour key and scaling.
#[cfg(test)]
fn decode_png_to_thumbnail(
    bytes: &[u8],
    size: ThumbSize,
    source_rect: Option<gfx_ids::SourceRect>,
    keyed: bool,
    backdrop: gfx_lib::GraphicBackdrop,
) -> Result<(u32, u32, Vec<u8>), String> {
    let decoded = decode_keyed_native(bytes, source_rect, keyed, backdrop)?;
    scale_keyed_thumbnail(&decoded, size, backdrop)
}

fn decode_keyed_native(
    bytes: &[u8],
    source_rect: Option<gfx_ids::SourceRect>,
    keyed: bool,
    backdrop: gfx_lib::GraphicBackdrop,
) -> Result<Rgba8Image, String> {
    let mut decoded = decode_png(bytes).map_err(|error| error.to_string())?;
    if let Some(rect) = source_rect {
        decoded = crop_source_rect(&decoded, rect)?;
    }
    apply_color_key_mode(&mut decoded, keyed, backdrop);
    Ok(decoded)
}

fn scale_keyed_thumbnail(
    decoded: &Rgba8Image,
    size: ThumbSize,
    backdrop: gfx_lib::GraphicBackdrop,
) -> Result<(u32, u32, Vec<u8>), String> {
    let background = backdrop.rgba();
    match size {
        ThumbSize::Native => Ok((decoded.width, decoded.height, decoded.pixels.clone())),
        ThumbSize::Small16 => Ok(scale_to_fit(decoded, 16, background)),
        ThumbSize::Large32 => Ok(scale_to_fit(decoded, 32, background)),
        ThumbSize::Large64 => Ok(scale_to_fit(decoded, 64, background)),
    }
}

fn npc_graphic_from_icon_resource(resource_id: u32) -> Option<i64> {
    let offset = resource_id.checked_sub(61)?;
    if !offset.is_multiple_of(40) {
        return None;
    }
    let graphic = i64::from(offset / 40);
    (1..=240)
        .contains(&graphic)
        .then_some(graphic)
        .filter(|graphic| gfx_ids::npc_standing_frame(*graphic) == Some(resource_id))
}

fn rgba8_image_has_visible_pixels(image: &Rgba8Image) -> bool {
    image
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[3] != 0)
}

/// Resource ids of an NPC graphic's icon frames, in the NPC sprite's frame
/// order (`docs/rendering/actors.md` §1.1; `K/Gfx_mapnpcs.cpp:68-155`):
/// standing frame `R`, the four walk steps' front/back frames (`R+4..R+7`,
/// `R+8..R+11`), then the attack frames (`R+12`/`R+14`, `R+13`/`R+15`) and
/// the alternate attack frame (`R+16`/`R+17`).
pub fn npc_icon_frame_candidates(graphic: i64) -> Option<Vec<u32>> {
    let tables = eostudio_core::client_tables::defaults_03x_shared();
    npc_icon_frame_candidates_with(&tables, graphic)
}

/// Like [`npc_icon_frame_candidates`], checking the graphic against the
/// project's client drawing tables.
pub fn npc_icon_frame_candidates_with(tables: &ClientTables, graphic: i64) -> Option<Vec<u32>> {
    eostudio_render::npc_graphic_info_with(tables, graphic)?;
    let base = gfx_ids::npc_standing_frame(graphic)?;
    let mut ids = Vec::with_capacity(15);
    ids.push(base);
    for step in 0..4u32 {
        ids.push(base.checked_add(4 + step)?);
        ids.push(base.checked_add(8 + step)?);
    }
    for offset in [12, 14, 13, 15, 16, 17] {
        ids.push(base.checked_add(offset)?);
    }
    Some(ids)
}

/// Resolves the representative icon frame of an NPC graphic: the standing
/// frame if it has visible pixels, otherwise the first visible frame in the
/// NPC sprite's frame order (walk, then attack). If no candidate has visible
/// pixels, the first decodable frame (normally the blank standing frame) is
/// returned so the icon stays faithfully blank.
///
/// `frame` loads a keyed frame for a resource id; `visible` reports whether
/// it has any opaque pixel. The stand frame is tried first, so a normal NPC
/// only ever decodes its standing frame. Callers cache decoded frames/images
/// (the bitmap source LRU and [`ThumbService`] cache).
pub fn npc_representative_frame<T>(
    graphic: i64,
    frame: impl FnMut(u32) -> Option<T>,
    visible: impl Fn(&T) -> bool,
) -> Option<(u32, T)> {
    let tables = eostudio_core::client_tables::defaults_03x_shared();
    npc_representative_frame_with(&tables, graphic, frame, visible)
}

/// Like [`npc_representative_frame`], checking the graphic against the
/// project's client drawing tables.
pub fn npc_representative_frame_with<T>(
    tables: &ClientTables,
    graphic: i64,
    mut frame: impl FnMut(u32) -> Option<T>,
    visible: impl Fn(&T) -> bool,
) -> Option<(u32, T)> {
    let mut first = None;
    for resource_id in npc_icon_frame_candidates_with(tables, graphic)? {
        let Some(loaded) = frame(resource_id) else {
            continue;
        };
        if visible(&loaded) {
            return Some((resource_id, loaded));
        }
        if first.is_none() {
            first = Some((resource_id, loaded));
        }
    }
    first
}

fn crop_source_rect(image: &Rgba8Image, rect: gfx_ids::SourceRect) -> Result<Rgba8Image, String> {
    if rect.width == 0 || rect.height == 0 {
        return Err(format!(
            "source rectangle {}x{} is empty",
            rect.width, rect.height
        ));
    }
    if rect.x >= image.width || rect.y >= image.height {
        return Err(format!(
            "source rectangle at ({}, {}) is outside the {}x{} image",
            rect.x, rect.y, image.width, image.height
        ));
    }
    let width = rect.width.min(image.width - rect.x);
    let height = rect.height.min(image.height - rect.y);
    let mut pixels = Vec::with_capacity((width as usize) * (height as usize) * 4);
    for y in 0..height {
        let row_start = (((rect.y + y) * image.width + rect.x) * 4) as usize;
        let row_end = row_start + (width * 4) as usize;
        pixels.extend_from_slice(&image.pixels[row_start..row_end]);
    }
    Rgba8Image::new(width, height, pixels).map_err(|error| error.to_string())
}

fn apply_color_key_mode(image: &mut Rgba8Image, keyed: bool, backdrop: gfx_lib::GraphicBackdrop) {
    let background = gfx_lib::CLIENT_BACKGROUND;
    for pixel in image.pixels.as_chunks_mut::<4>().0 {
        let is_key = keyed && pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0;
        if is_key {
            match backdrop {
                gfx_lib::GraphicBackdrop::SeeThrough => pixel.copy_from_slice(&[0, 0, 0, 0]),
                gfx_lib::GraphicBackdrop::NearBlack => {
                    pixel.copy_from_slice(&[background[0], background[1], background[2], 255]);
                }
            }
        } else {
            pixel[3] = 255;
        }
    }
}

fn scaled_dimensions(source_width: u32, source_height: u32, target: u32) -> (u32, u32) {
    let sw = u64::from(source_width);
    let sh = u64::from(source_height);
    let target = u64::from(target);
    let (width, height) = if sw >= sh {
        let height = (sh * target + sw / 2) / sw;
        (target, height.clamp(1, target))
    } else {
        let width = (sw * target + sh / 2) / sh;
        (width.clamp(1, target), target)
    };
    (width as u32, height as u32)
}

fn scale_to_fit(image: &Rgba8Image, target: u32, background: [u8; 4]) -> (u32, u32, Vec<u8>) {
    let (dest_width, dest_height) = scaled_dimensions(image.width, image.height, target);
    let side = target as usize;
    let mut pixels = Vec::with_capacity(side * side * 4);
    for _ in 0..side * side {
        pixels.extend_from_slice(&background);
    }
    let offset_x = (target - dest_width) / 2;
    let offset_y = (target - dest_height) / 2;

    let sw = u64::from(image.width);
    let sh = u64::from(image.height);
    let dw = u64::from(dest_width);
    let dh = u64::from(dest_height);
    let downscaling = dest_width < image.width || dest_height < image.height;
    for y in 0..dest_height {
        for x in 0..dest_width {
            let color = if downscaling {
                // Downscaling with nearest sampling can miss a thin feature
                // entirely: a 23x101 item icon scaled to 16 px high becomes
                // 4 px wide, and a one-column rod falls between the sampled
                // columns. Average the covered source box instead, keeping
                // any visible pixel opaque so thin weapons stay readable.
                let sx0 = (u64::from(x) * sw / dw) as u32;
                let sx1 = ((u64::from(x) + 1) * sw)
                    .div_ceil(dw)
                    .clamp(sx0 as u64 + 1, sw) as u32;
                let sy0 = (u64::from(y) * sh / dh) as u32;
                let sy1 = ((u64::from(y) + 1) * sh)
                    .div_ceil(dh)
                    .clamp(sy0 as u64 + 1, sh) as u32;
                box_sample(image, sx0, sx1, sy0, sy1, background)
            } else {
                let source_y = ((u64::from(y) * 2 + 1) * sh / (dh * 2)) as u32;
                let source_x = ((u64::from(x) * 2 + 1) * sw / (dw * 2)) as u32;
                let source_at = ((source_y * image.width + source_x) * 4) as usize;
                let mut color = [0u8; 4];
                color.copy_from_slice(&image.pixels[source_at..source_at + 4]);
                color
            };
            let dest_at = (((y + offset_y) * target + x + offset_x) * 4) as usize;
            pixels[dest_at..dest_at + 4].copy_from_slice(&color);
        }
    }
    (target, target, pixels)
}

fn box_sample(
    image: &Rgba8Image,
    sx0: u32,
    sx1: u32,
    sy0: u32,
    sy1: u32,
    background: [u8; 4],
) -> [u8; 4] {
    let mut sum = [0u64; 3];
    let mut weight = 0u64;
    let mut max_alpha = 0u8;
    for sy in sy0..sy1 {
        for sx in sx0..sx1 {
            let at = ((sy * image.width + sx) * 4) as usize;
            let pixel = &image.pixels[at..at + 4];
            let alpha = u64::from(pixel[3]);
            if alpha == 0 {
                continue;
            }
            max_alpha = max_alpha.max(pixel[3]);
            for channel in 0..3 {
                sum[channel] += u64::from(pixel[channel]) * alpha;
            }
            weight += alpha;
        }
    }
    if weight == 0 {
        return background;
    }
    let mut color = [0u8; 4];
    for channel in 0..3 {
        color[channel] = ((sum[channel] + weight / 2) / weight).min(255) as u8;
    }
    color[3] = max_alpha;
    color
}

fn make_image(width: u32, height: u32, pixels: Vec<u8>) -> Result<Image, String> {
    Image::from_rgba(width, height, pixels).map_err(|error| error.to_string())
}

struct CacheEntry {
    image: Image,
    pixels: usize,
    seq: u64,
}

struct LruCache {
    entries: HashMap<ThumbKey, CacheEntry>,
    order: BTreeMap<u64, ThumbKey>,
    next_seq: u64,
    total_pixels: usize,
    budget_pixels: usize,
}

impl LruCache {
    fn new(budget_pixels: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: BTreeMap::new(),
            next_seq: 0,
            total_pixels: 0,
            budget_pixels,
        }
    }

    fn get(&mut self, key: &ThumbKey) -> Option<Image> {
        let entry = self.entries.get_mut(key)?;
        let image = entry.image.clone();
        let old_seq = entry.seq;
        self.order.remove(&old_seq);
        self.next_seq = self.next_seq.wrapping_add(1);
        entry.seq = self.next_seq;
        self.order.insert(entry.seq, key.clone());
        Some(image)
    }

    fn insert(&mut self, key: ThumbKey, image: Image, pixels: usize) {
        if let Some(old) = self.entries.remove(&key) {
            self.order.remove(&old.seq);
            self.total_pixels -= old.pixels;
        }
        self.next_seq = self.next_seq.wrapping_add(1);
        let seq = self.next_seq;
        self.entries
            .insert(key.clone(), CacheEntry { image, pixels, seq });
        self.order.insert(seq, key);
        self.total_pixels += pixels;

        // The most recently inserted entry is always kept, even if it alone
        // exceeds the budget, so the caller's follow-up `get` succeeds.
        while self.total_pixels > self.budget_pixels && self.entries.len() > 1 {
            let Some((&oldest_seq, oldest_key)) = self.order.iter().next() else {
                break;
            };
            let oldest_key = oldest_key.clone();
            self.order.remove(&oldest_seq);
            if let Some(old) = self.entries.remove(&oldest_key) {
                self.total_pixels -= old.pixels;
            }
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.total_pixels = 0;
    }

    fn remove_matching(&mut self, gfx_file: &str, resource_id: u32) {
        let keys: Vec<ThumbKey> = self
            .entries
            .keys()
            .filter(|key| key_affected_by(gfx_file, resource_id, key))
            .cloned()
            .collect();
        for key in keys {
            if let Some(old) = self.entries.remove(&key) {
                self.order.remove(&old.seq);
                self.total_pixels -= old.pixels;
            }
        }
    }
}

struct State {
    cache: LruCache,
    pending: HashMap<ThumbKey, u64>,
    queue: VecDeque<(ThumbKey, u64)>,
    next_generation: u64,
    shutdown: bool,
}

type GfxOverrideMap = HashMap<(String, u32), Option<Vec<u8>>>;

struct Shared {
    state: Mutex<State>,
    ready: Condvar,
    source: Arc<dyn ThumbSource>,
    deliver: Mutex<Box<dyn Fn(ThumbReady) + Send>>,
    /// In-memory bitmap bytes for unsaved graphics edits (M6 B). `Some(None)`
    /// marks a bitmap removed until the project is saved or the edit undone.
    overrides: Mutex<GfxOverrideMap>,
    /// The stored resources of graphics-library entries being thumbnailed.
    entry_resources: Mutex<HashMap<(String, u32), Vec<u32>>>,
    /// Project client drawing tables for NPC and effect frame choices.
    client_tables: Mutex<Arc<ClientTables>>,
}

/// Whether a thumbnail key can be affected by changing one graphics resource.
/// NPC icon thumbnails are cached under the standing-frame key but may resolve
/// to any frame of the same NPC sheet (the fallback chain), so invalidate the
/// whole sheet entry for `gfx021`.
fn key_affected_by(gfx_file: &str, changed_resource: u32, key: &ThumbKey) -> bool {
    if key.gfx_file != gfx_file {
        return false;
    }
    if let Some(entry_id) = key.entry_id() {
        return match gfx_lib::library_info(gfx_file).map(|info| info.layout) {
            Some(LibraryLayout::CharacterBodies) => true,
            Some(LibraryLayout::Resources) => entry_id == changed_resource,
            _ => gfx_lib::entry_id_for_resource(gfx_file, changed_resource) == Some(entry_id),
        };
    }
    if key.resource_id == changed_resource {
        return true;
    }
    gfx_file == gfx_ids::GFX_NPCS
        && gfx_lib::entry_id_for_resource(gfx_file, changed_resource).is_some()
        && gfx_lib::entry_id_for_resource(gfx_file, changed_resource)
            == gfx_lib::entry_id_for_resource(gfx_file, key.resource_id)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

fn decode_key(shared: &Shared, key: &ThumbKey) -> Result<(Image, usize), ThumbError> {
    if key.is_entry() {
        return decode_entry_key(shared, key);
    }
    let tables = lock(&shared.client_tables).clone();
    let rect = record_icon_source_rect(&key.gfx_file).map(|rect| gfx_ids::SourceRect {
        x: rect.x as u32,
        y: rect.y as u32,
        width: rect.width as u32,
        height: rect.height as u32,
    });
    let keyed = gfx_lib::resource_uses_black_key_for_gfx(
        gfx_lib::library_number(&key.gfx_file).unwrap_or(0),
        key.resource_id,
    );
    let backdrop = key.backdrop;
    let decode_frame = |resource_id: u32| -> Result<Rgba8Image, ThumbError> {
        let override_bytes = {
            let overrides = lock(&shared.overrides);
            overrides.get(&(key.gfx_file.clone(), resource_id)).cloned()
        };
        let bytes = match override_bytes {
            Some(Some(bytes)) => bytes,
            Some(None) => {
                return Err(ThumbError::Read {
                    gfx_file: key.gfx_file.clone(),
                    resource_id,
                    message: "bitmap was removed".to_owned(),
                });
            }
            None => shared.source.png_bytes(&key.gfx_file, resource_id)?,
        };
        decode_keyed_native(&bytes, rect, keyed, backdrop).map_err(|message| ThumbError::Decode {
            gfx_file: key.gfx_file.clone(),
            resource_id,
            message,
        })
    };
    let decoded = if key.gfx_file == gfx_ids::GFX_NPCS
        && let Some(graphic) = npc_graphic_from_icon_resource(key.resource_id)
    {
        // Resolve the NPC's representative frame: stand frame when visible,
        // else first visible walk/attack frame (`gfx_preview::npc_representative_frame`).
        // Normal NPCs stop after decoding their standing frame; the finished
        // thumbnail is cached under the original key by the LRU cache.
        let mut first_error: Option<ThumbError> = None;
        let resolved = npc_representative_frame_with(
            &tables,
            graphic,
            |resource_id| match decode_frame(resource_id) {
                Ok(image) => Some(image),
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                    None
                }
            },
            rgba8_image_has_visible_pixels,
        );
        match resolved {
            Some((_, image)) => image,
            None => {
                return Err(first_error.unwrap_or_else(|| ThumbError::Decode {
                    gfx_file: key.gfx_file.clone(),
                    resource_id: key.resource_id,
                    message: "no decodable NPC frame".to_owned(),
                }));
            }
        }
    } else {
        decode_frame(key.resource_id)?
    };
    let (width, height, pixels) =
        scale_keyed_thumbnail(&decoded, key.size, backdrop).map_err(|message| {
            ThumbError::Decode {
                gfx_file: key.gfx_file.clone(),
                resource_id: key.resource_id,
                message,
            }
        })?;
    let image = make_image(width, height, pixels).map_err(|message| ThumbError::Decode {
        gfx_file: key.gfx_file.clone(),
        resource_id: key.resource_id,
        message,
    })?;
    Ok((image, (width as usize) * (height as usize)))
}

fn raw_resource(shared: &Shared, file: &str, resource_id: u32) -> Option<Rgba8Image> {
    let override_bytes = {
        let overrides = lock(&shared.overrides);
        overrides.get(&(file.to_owned(), resource_id)).cloned()
    };
    let bytes = match override_bytes {
        Some(Some(bytes)) => bytes,
        Some(None) => return None,
        None => shared.source.png_bytes(file, resource_id).ok()?,
    };
    decode_png(&bytes).ok()
}

fn crop_rgba8(image: &Rgba8Image, x: u32, y: u32, width: u32, height: u32) -> Option<Rgba8Image> {
    if width == 0 || height == 0 || x >= image.width || y >= image.height {
        return None;
    }
    let width = width.min(image.width - x);
    let height = height.min(image.height - y);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height {
        let start = (((y + row) * image.width + x) * 4) as usize;
        let end = start + (width * 4) as usize;
        pixels.extend_from_slice(image.pixels.get(start..end)?);
    }
    Some(Rgba8Image {
        width,
        height,
        pixels,
    })
}

fn key_entry_image(
    image: &mut Rgba8Image,
    keyed: bool,
    pixel_key: Option<[u8; 3]>,
    backdrop: gfx_lib::GraphicBackdrop,
) {
    let pixel_key = pixel_key.filter(|key| *key != [0, 0, 0]);
    let background = gfx_lib::CLIENT_BACKGROUND;
    for pixel in image.pixels.as_chunks_mut::<4>().0 {
        let is_key = keyed
            && ((pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0)
                || pixel_key.is_some_and(|key| pixel[..3] == key));
        if is_key {
            match backdrop {
                gfx_lib::GraphicBackdrop::SeeThrough => pixel.copy_from_slice(&[0, 0, 0, 0]),
                gfx_lib::GraphicBackdrop::NearBlack => {
                    pixel.copy_from_slice(&[background[0], background[1], background[2], 255]);
                }
            }
        } else {
            pixel[3] = 255;
        }
    }
}

fn entry_alpha_bounds(image: &Rgba8Image) -> Option<(u32, u32, u32, u32)> {
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0;
    let mut max_y = 0;
    let mut any = false;
    for y in 0..image.height {
        for x in 0..image.width {
            let at = ((y * image.width + x) * 4) as usize;
            let Some(pixel) = image.pixels.get(at..at + 4) else {
                continue;
            };
            if pixel[3] == 0 {
                continue;
            }
            any = true;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if any {
        Some((min_x, min_y, max_x - min_x + 1, max_y - min_y + 1))
    } else {
        None
    }
}

fn decode_entry_key(shared: &Shared, key: &ThumbKey) -> Result<(Image, usize), ThumbError> {
    let file = key.gfx_file.as_str();
    let entry_id = key.entry_id().ok_or_else(|| ThumbError::Decode {
        gfx_file: file.to_owned(),
        resource_id: key.resource_id,
        message: "not an entry key".to_owned(),
    })?;
    let layout = gfx_lib::library_info(file)
        .map(|info| info.layout)
        .ok_or_else(|| ThumbError::Decode {
            gfx_file: file.to_owned(),
            resource_id: entry_id,
            message: "unknown graphics library".to_owned(),
        })?;
    let tables = lock(&shared.client_tables).clone();
    let resources = lock(&shared.entry_resources)
        .get(&(file.to_owned(), entry_id))
        .cloned()
        .unwrap_or_else(|| gfx_lib::entry_resources(file, entry_id));
    let entry = GfxEntry {
        id: entry_id,
        resources: resources.clone(),
    };
    let backdrop = key.backdrop;
    let mut cache: HashMap<u32, Option<Rgba8Image>> = HashMap::new();
    let mut load_raw = |resource: u32| -> Option<Rgba8Image> {
        if let Some(cached) = cache.get(&resource) {
            return cached.clone();
        }
        let image = raw_resource(shared, file, resource);
        cache.insert(resource, image.clone());
        image
    };
    let keyed = match layout {
        LibraryLayout::Sheets(SheetKind::Effect) => {
            let graphic = i64::from(entry_id);
            let effect_id = u8::try_from(graphic.saturating_sub(1)).ok();
            let timing = effect_id.and_then(|id| effect_timing_with(&tables, id));
            let flags = effect_id.and_then(|id| effect_flags_with(&tables, id));
            let layers = gfx_ids::spell_effect_layers(graphic);
            match (timing, flags, layers) {
                (Some(timing), Some(flags), Some(ids)) => {
                    let frames = u32::from(timing.frames.max(1));
                    let mut best: Option<(usize, Rgba8Image)> = None;
                    for layer in EffectLayer::ALL {
                        if !flags.enabled(layer) {
                            continue;
                        }
                        let resource = ids[layer.resource_offset() as usize];
                        if !entry.resources.contains(&resource) {
                            continue;
                        }
                        let Some(raw) = load_raw(resource) else {
                            continue;
                        };
                        for frame in 0..frames {
                            let Some(rect) =
                                gfx_ids::effect_frame_rect(raw.width, raw.height, frames, frame)
                            else {
                                continue;
                            };
                            let Some(mut crop) =
                                crop_rgba8(&raw, rect.x, rect.y, rect.width, rect.height)
                            else {
                                continue;
                            };
                            key_entry_image(&mut crop, true, None, backdrop);
                            let opaque = crop
                                .pixels
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .filter(|pixel| pixel[3] != 0)
                                .count();
                            if best
                                .as_ref()
                                .is_none_or(|(best_opaque, _)| opaque > *best_opaque)
                            {
                                best = Some((opaque, crop));
                            }
                        }
                    }
                    best.map(|(_, image)| image)
                }
                _ => None,
            }
        }
        LibraryLayout::Sheets(kind) if gfx_lib::paperdoll_slot(file) == Some(kind) => {
            let hat = kind == SheetKind::Hat;
            let mut first = None;
            let mut chosen = None;
            for &resource in &entry.resources {
                let pixel_key = if hat {
                    load_raw(resource).and_then(|raw| {
                        if raw.width > 1 && raw.height > 32 {
                            let at = ((32 * raw.width + 1) * 4) as usize;
                            raw.pixels
                                .get(at..at + 3)
                                .map(|pixel| [pixel[0], pixel[1], pixel[2]])
                        } else {
                            None
                        }
                    })
                } else {
                    None
                };
                let Some(mut image) = load_raw(resource) else {
                    continue;
                };
                key_entry_image(&mut image, true, pixel_key, backdrop);
                if first.is_none() {
                    first = Some(image.clone());
                }
                if image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[3] != 0)
                {
                    chosen = Some(image);
                    break;
                }
            }
            chosen.or(first)
        }
        LibraryLayout::Sheets(SheetKind::Npc) => npc_representative_frame_with(
            &tables,
            i64::from(entry_id),
            |resource| {
                let mut image = load_raw(resource)?;
                key_entry_image(&mut image, true, None, backdrop);
                Some(image)
            },
            |image| {
                image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[3] != 0)
            },
        )
        .map(|(_, image)| image),
        LibraryLayout::CharacterBodies => {
            if entry_id < gfx_lib::BODY_SKIN_COUNT {
                load_raw(101).and_then(|raw| {
                    let crop = crop_rgba8(&raw, 0, 58 * entry_id, 18, 58)?;
                    let mut image = crop;
                    key_entry_image(&mut image, true, None, backdrop);
                    Some(image)
                })
            } else {
                load_raw(entry_id).map(|mut image| {
                    let keyed = gfx_lib::resource_uses_black_key(file, entry_id);
                    key_entry_image(&mut image, keyed, None, backdrop);
                    image
                })
            }
        }
        LibraryLayout::Sheets(_)
        | LibraryLayout::OffsetResources { .. }
        | LibraryLayout::Resources => (|| {
            let primary = entry.primary_resource(file)?;
            let mut image = load_raw(primary)?;
            if let Some(rect) = gfx_ids::source_rect(file)
                && let Some(cropped) = crop_rgba8(&image, rect.x, rect.y, rect.width, rect.height)
            {
                image = cropped;
            }
            let keyed = gfx_lib::resource_uses_black_key(file, primary);
            key_entry_image(&mut image, keyed, None, backdrop);
            Some(image)
        })(),
    };
    let keyed = keyed.ok_or_else(|| ThumbError::Decode {
        gfx_file: file.to_owned(),
        resource_id: entry_id,
        message: "the entry has no decodable picture".to_owned(),
    })?;
    let target = key.size.box_size().unwrap_or(64);
    let background = backdrop.rgba();
    let cropped = entry_alpha_bounds(&keyed)
        .and_then(|(x, y, w, h)| crop_rgba8(&keyed, x, y, w, h))
        .unwrap_or(keyed);
    let (width, height, pixels) = scale_to_fit(&cropped, target, background);
    let image = make_image(width, height, pixels).map_err(|message| ThumbError::Decode {
        gfx_file: file.to_owned(),
        resource_id: entry_id,
        message,
    })?;
    Ok((image, (width as usize) * (height as usize)))
}

fn worker_loop(shared: Arc<Shared>) {
    loop {
        let (key, generation) = {
            let mut state = lock(&shared.state);
            loop {
                if state.shutdown {
                    return;
                }
                if let Some((key, generation)) = state.queue.pop_front() {
                    if state.pending.get(&key) == Some(&generation) {
                        break (key, generation);
                    }
                    continue;
                }
                state = shared
                    .ready
                    .wait(state)
                    .unwrap_or_else(|error| error.into_inner());
            }
        };

        let decoded = decode_key(&shared, &key);

        let inserted = {
            let mut state = lock(&shared.state);
            if state.shutdown || state.pending.get(&key) != Some(&generation) {
                false
            } else if let Ok((image, pixels)) = decoded {
                state.pending.remove(&key);
                state.cache.insert(key.clone(), image, pixels);
                true
            } else {
                state.pending.remove(&key);
                false
            }
        };
        if inserted {
            let deliver = lock(&shared.deliver);
            deliver(ThumbReady(key));
        }
    }
}

/// Decodes PNGs in the background and caches the resulting bevel images.
pub struct ThumbService {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

impl ThumbService {
    /// Creates a service that sends [`ThumbReady`] messages through a bevel
    /// [`Sender`] (from `Ui::sender()`), mapping each ready key to the app's
    /// message type with `make_message`.
    pub fn new<M, F>(
        source: Arc<dyn ThumbSource>,
        sender: Sender<M>,
        make_message: F,
        config: ThumbConfig,
    ) -> Result<Self, ThumbError>
    where
        M: Send + 'static,
        F: Fn(ThumbReady) -> M + Send + 'static,
    {
        Self::with_delivery(
            source,
            move |ready| sender.send(make_message(ready)),
            config,
        )
    }

    /// Creates a service with an arbitrary delivery closure (used by tests and
    /// by callers that route messages themselves).
    pub fn with_delivery<F>(
        source: Arc<dyn ThumbSource>,
        delivery: F,
        config: ThumbConfig,
    ) -> Result<Self, ThumbError>
    where
        F: Fn(ThumbReady) + Send + 'static,
    {
        let client_tables = source.client_tables();
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                cache: LruCache::new(config.cache_budget_pixels),
                pending: HashMap::new(),
                queue: VecDeque::new(),
                next_generation: 0,
                shutdown: false,
            }),
            ready: Condvar::new(),
            source,
            deliver: Mutex::new(Box::new(delivery)),
            overrides: Mutex::new(HashMap::new()),
            entry_resources: Mutex::new(HashMap::new()),
            client_tables: Mutex::new(client_tables),
        });
        let worker_count = config.worker_threads.max(1);
        let mut workers = Vec::with_capacity(worker_count);
        for index in 0..worker_count {
            let worker_shared = shared.clone();
            match thread::Builder::new()
                .name(format!("eo-thumb-{index}"))
                .spawn(move || worker_loop(worker_shared))
            {
                Ok(handle) => workers.push(handle),
                Err(error) => {
                    {
                        let mut state = lock(&shared.state);
                        state.shutdown = true;
                    }
                    shared.ready.notify_all();
                    for worker in workers.drain(..) {
                        let _ = worker.join();
                    }
                    return Err(ThumbError::Spawn(error));
                }
            }
        }
        Ok(Self { shared, workers })
    }

    /// Uses the project's client drawing tables for future decodes and drops
    /// cached thumbnails that may have been chosen by the old tables.
    pub fn set_client_tables(&self, tables: Arc<ClientTables>) {
        *lock(&self.shared.client_tables) = tables;
        let mut state = lock(&self.shared.state);
        state.cache.clear();
        state.pending.clear();
        state.queue.clear();
    }

    /// Returns the cached image and marks it recently used, or schedules a
    /// background decode and returns `None`.
    ///
    /// A key already pending is not scheduled twice; its single
    /// [`ThumbReady`] message covers every caller.
    pub fn request(&self, key: ThumbKey) -> Option<Image> {
        self.request_with_priority(key, false)
    }

    /// Requests a graphics-library entry's 64 px representative thumbnail.
    pub fn request_entry(
        &self,
        gfx_file: &str,
        entry: &GfxEntry,
        size: ThumbSize,
    ) -> Option<Image> {
        lock(&self.shared.entry_resources)
            .insert((gfx_file.to_owned(), entry.id), entry.resources.clone());
        let key = ThumbKey::entry(gfx_file, entry.id, size);
        self.request_with_priority(key, false)
    }

    /// Requests a graphics-library entry thumbnail ahead of the background fill
    /// (for a row the user is looking at).
    pub fn request_entry_priority(
        &self,
        gfx_file: &str,
        entry: &GfxEntry,
        size: ThumbSize,
    ) -> Option<Image> {
        lock(&self.shared.entry_resources)
            .insert((gfx_file.to_owned(), entry.id), entry.resources.clone());
        let key = ThumbKey::entry(gfx_file, entry.id, size);
        self.request_with_priority(key, true)
    }

    fn request_with_priority(&self, key: ThumbKey, priority: bool) -> Option<Image> {
        let mut state = lock(&self.shared.state);
        if let Some(image) = state.cache.get(&key) {
            return Some(image);
        }
        let mut scheduled = false;
        if let Some(&generation) = state.pending.get(&key) {
            if priority
                && let Some(position) = state.queue.iter().position(|(k, _)| k == &key)
                && let Some(item) = state.queue.remove(position)
            {
                state.queue.push_front(item);
            }
            let _ = generation;
        } else {
            state.next_generation = state.next_generation.wrapping_add(1);
            let generation = state.next_generation;
            state.pending.insert(key.clone(), generation);
            if priority {
                state.queue.push_front((key, generation));
            } else {
                state.queue.push_back((key, generation));
            }
            scheduled = true;
        }
        drop(state);
        if scheduled {
            self.shared.ready.notify_one();
        }
        None
    }

    /// Returns the cached image without scheduling work, marking it used.
    pub fn get(&self, key: &ThumbKey) -> Option<Image> {
        let mut state = lock(&self.shared.state);
        state.cache.get(key)
    }

    /// Drops cached and pending thumbnails for one graphics resource (all
    /// sizes), for graphics edits. A decode in progress is discarded when it
    /// finishes.
    pub fn invalidate(&self, gfx_file: &str, resource_id: u32) {
        let mut state = lock(&self.shared.state);
        state.cache.remove_matching(gfx_file, resource_id);
        state
            .pending
            .retain(|key, _| !key_affected_by(gfx_file, resource_id, key));
        state
            .queue
            .retain(|(key, _)| !key_affected_by(gfx_file, resource_id, key));
    }

    /// Updates the in-memory PNG bytes for one bitmap (a graphics edit that is
    /// not on disk yet) and invalidates every thumbnail it affects. `None`
    /// marks the bitmap removed; a later edit or undo replaces the entry.
    pub fn set_bitmap(&self, gfx_file: &str, resource_id: u32, png: Option<Vec<u8>>) {
        lock(&self.shared.overrides).insert((gfx_file.to_owned(), resource_id), png);
        self.invalidate(gfx_file, resource_id);
    }

    /// Drops any unsaved PNG override for one bitmap and invalidates its
    /// cached/pending thumbnails so an external reload decodes the disk file.
    pub fn clear_bitmap(&self, gfx_file: &str, resource_id: u32) {
        lock(&self.shared.overrides).remove(&(gfx_file.to_owned(), resource_id));
        self.invalidate(gfx_file, resource_id);
    }

    /// Total pixels currently held in the cache.
    pub fn cached_pixels(&self) -> usize {
        lock(&self.shared.state).cache.total_pixels
    }

    /// Number of cached thumbnails.
    pub fn cached_len(&self) -> usize {
        lock(&self.shared.state).cache.entries.len()
    }

    /// Number of thumbnail requests queued or currently decoding.
    pub fn pending_len(&self) -> usize {
        lock(&self.shared.state).pending.len()
    }
}

impl Drop for ThumbService {
    fn drop(&mut self) {
        {
            let mut state = lock(&self.shared.state);
            state.shutdown = true;
        }
        self.shared.ready.notify_all();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

/// Finds the record's `graphic:<file>` role through the project schema (never
/// a field name) and resolves its thumbnail resource.
///
/// Tables with no graphic role, records with graphic value 0, or graphic
/// libraries with no known formula return `None`; callers draw
/// [`table_icon`] instead. The key uses [`ThumbSize::Small16`].
pub fn record_icon(project: &Project, table: &str, record: &Record) -> Option<ThumbKey> {
    let schema = project.schema(table)?;
    for field in &schema.fields {
        let Some(gfx_file) = field.roles.iter().find_map(|role| match role {
            Role::Graphic(Some(file)) => Some(file.as_str()),
            _ => None,
        }) else {
            continue;
        };
        let Some(Value::Int(raw)) = record.get(&field.name) else {
            continue;
        };
        if let Some((bitmap, _source_rect)) = record_icon_bitmap(gfx_file, *raw) {
            return Some(ThumbKey::new(
                format!("gfx{:03}", bitmap.gfx),
                bitmap.id,
                ThumbSize::Small16,
            ));
        }
    }
    None
}

/// Returns the original 16x16 generic icon for a table.
pub fn generic_table_icon(table: &str) -> Image {
    table_icons::table_icon(table)
}

/// Fits a keyed thumbnail image into `max_height` pixels: images that already
/// fit are returned unchanged at 1:1, while taller images are downscaled with
/// nearest-neighbour sampling (preserving aspect ratio, no square padding).
pub fn fit_image_height(image: Image, max_height: u32) -> Image {
    let max_height = max_height.max(1);
    let width = image.width();
    let height = image.height();
    if height == 0 || height <= max_height {
        return image;
    }
    let dest_height = max_height;
    let dest_width = ((u64::from(width) * u64::from(dest_height) * 2 + u64::from(height))
        / (u64::from(height) * 2))
        .max(1) as u32;
    let source = image.rgba();
    let mut pixels = vec![0u8; (dest_width * dest_height * 4) as usize];
    for y in 0..dest_height {
        let sy = ((u64::from(y) * 2 + 1) * u64::from(height) / (u64::from(dest_height) * 2)) as u32;
        for x in 0..dest_width {
            let sx =
                ((u64::from(x) * 2 + 1) * u64::from(width) / (u64::from(dest_width) * 2)) as u32;
            let from = ((sy * width + sx) * 4) as usize;
            let to = ((y * dest_width + x) * 4) as usize;
            if let (Some(src), Some(dst)) = (source.get(from..from + 4), pixels.get_mut(to..to + 4))
            {
                dst.copy_from_slice(src);
            }
        }
    }
    match Image::from_rgba(dest_width, dest_height, pixels) {
        Ok(fitted) => fitted,
        Err(_) => image,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use eostudio_core::keys::Key;
    use eostudio_core::project::MemoryFs;
    use eostudio_core::record::{RefValue, default_record};
    use eostudio_egf::png::encode_png;
    use eostudio_formats::client::{self, ClientFile};
    use eostudio_formats::vanilla::{self, VanillaFile};

    fn review_dir() -> std::path::PathBuf {
        let dir = match std::env::var_os("EOSTUDIO_REVIEW_DIR") {
            Some(dir) => std::path::PathBuf::from(dir),
            None => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join("target/review"),
        };
        std::fs::create_dir_all(&dir).expect("create review directory");
        dir
    }

    fn tiny_png() -> Vec<u8> {
        let image = Rgba8Image::new(
            4,
            2,
            vec![
                255, 0, 0, 255, 0, 0, 0, 255, 0, 0, 1, 255, 0, 255, 0, 255, 1, 2, 3, 255, 0, 0, 0,
                255, 9, 9, 9, 255, 255, 255, 255, 255,
            ],
        )
        .expect("4x2 test image");
        encode_png(&image).expect("encode test PNG")
    }

    fn test_key(resource_id: u32, size: ThumbSize) -> ThumbKey {
        ThumbKey::new("gfx023", resource_id, size)
    }

    #[test]
    fn decode_applies_black_colour_key_and_fits_aspect() {
        let png = tiny_png();

        let (width, height, pixels) = decode_png_to_thumbnail(
            &png,
            ThumbSize::Native,
            None,
            true,
            gfx_lib::GraphicBackdrop::SeeThrough,
        )
        .expect("native decode");
        assert_eq!((width, height), (4, 2));
        // Pure black is transparent; near black (0, 0, 1) is opaque.
        assert_eq!(&pixels[4..8], &[0, 0, 0, 0]);
        assert_eq!(&pixels[8..12], &[0, 0, 1, 255]);
        assert_eq!(&pixels[20..24], &[0, 0, 0, 0]);

        let (width, height, pixels) = decode_png_to_thumbnail(
            &png,
            ThumbSize::Small16,
            None,
            true,
            gfx_lib::GraphicBackdrop::SeeThrough,
        )
        .expect("small decode");
        assert_eq!((width, height), (16, 16));
        let at = |x: usize, y: usize| {
            let start = (y * 16 + x) * 4;
            &pixels[start..start + 4]
        };
        // 4x2 fits 16x8, centred at y=4..12, with transparent padding.
        assert_eq!(at(0, 0), &[0, 0, 0, 0]);
        assert_eq!(at(0, 4), &[255, 0, 0, 255]);
        assert_eq!(at(4, 4), &[0, 0, 0, 0]);
        assert_eq!(at(8, 4), &[0, 0, 1, 255]);
        assert_eq!(at(12, 4), &[0, 255, 0, 255]);
        assert_eq!(at(0, 11), &[1, 2, 3, 255]);

        let (width, height, _) = decode_png_to_thumbnail(
            &png,
            ThumbSize::Large32,
            None,
            true,
            gfx_lib::GraphicBackdrop::SeeThrough,
        )
        .expect("large decode");
        assert_eq!((width, height), (32, 32));
    }

    #[test]
    fn spell_icon_sheet_is_cropped_to_its_first_frame() {
        // 68x32 sheet: frame 0 (x 0..34) red, frame 1 (x 34..68) green, like
        // gfx025's two-frame normal/highlighted icon sheets
        // (`Gfx_icon.cpp:32-43`).
        let mut pixels = vec![0u8; 68 * 32 * 4];
        for y in 0..32 {
            for x in 0..68 {
                let at = (y * 68 + x) * 4;
                let color = if x < 34 {
                    [255, 0, 0, 255]
                } else {
                    [0, 255, 0, 255]
                };
                pixels[at..at + 4].copy_from_slice(&color);
            }
        }
        let sheet = Rgba8Image::new(68, 32, pixels).expect("68x32 sheet");
        let png = encode_png(&sheet).expect("encode sheet");

        let (width, height, cropped) = decode_png_to_thumbnail(
            &png,
            ThumbSize::Large32,
            gfx_ids::source_rect("gfx025"),
            true,
            gfx_lib::GraphicBackdrop::SeeThrough,
        )
        .expect("cropped decode");
        assert_eq!((width, height), (32, 32));
        let corner = |x: usize, y: usize| {
            let at = (y * 32 + x) * 4;
            [
                cropped[at],
                cropped[at + 1],
                cropped[at + 2],
                cropped[at + 3],
            ]
        };
        // The scaled 32x30 image (centred with 1 px top/bottom padding) is the
        // first (red) frame, not the green one.
        assert_eq!(corner(16, 0), [0, 0, 0, 0]);
        assert_eq!(corner(16, 16), [255, 0, 0, 255]);
        assert_eq!(corner(0, 16), [255, 0, 0, 255]);
        assert_eq!(corner(31, 16), [255, 0, 0, 255]);

        // A native thumbnail is cropped too, retaining the 34x32 frame shape.
        let (width, height, native) = decode_png_to_thumbnail(
            &png,
            ThumbSize::Native,
            gfx_ids::source_rect("gfx025"),
            true,
            gfx_lib::GraphicBackdrop::SeeThrough,
        )
        .expect("cropped native decode");
        assert_eq!((width, height), (34, 32));
        assert_eq!(&native[..4], &[255, 0, 0, 255]);
        assert_eq!(&native[native.len() - 4..], &[255, 0, 0, 255]);
    }

    #[test]
    fn interface_thumbnails_keep_black_opaque() {
        // gfx002 interface art draws black as paint: no pixel may be keyed out.
        let png = tiny_png();
        let (width, height, pixels) = decode_png_to_thumbnail(
            &png,
            ThumbSize::Native,
            None,
            false,
            gfx_lib::GraphicBackdrop::NearBlack,
        )
        .expect("interface native decode");
        assert_eq!((width, height), (4, 2));
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255)
        );
        assert_eq!(&pixels[4..8], &[0, 0, 0, 255]);
        let (width, height, pixels) = decode_png_to_thumbnail(
            &png,
            ThumbSize::Large32,
            None,
            false,
            gfx_lib::GraphicBackdrop::NearBlack,
        )
        .expect("interface large decode");
        assert_eq!((width, height), (32, 32));
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255)
        );

        // Through the service's decode path, keyed from the gfx file name.
        let source: Arc<dyn ThumbSource> = Arc::new(move |_file: &str, _id: u32| Ok(png.clone()));
        let (tx, rx) = mpsc::channel();
        let service = ThumbService::with_delivery(
            source,
            move |ready| {
                let _ = tx.send(ready);
            },
            ThumbConfig::default(),
        )
        .expect("service");
        let key = ThumbKey::new("gfx002", 127, ThumbSize::Native);
        assert!(service.request(key.clone()).is_none());
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(30)).expect("ready"),
            ThumbReady(key.clone())
        );
        let image = service.get(&key).expect("decoded interface bitmap");
        assert!((0..image.height()).any(|y| {
            (0..image.width()).any(|x| {
                let at = ((y * image.width() + x) * 4) as usize;
                image.rgba()[at..at + 4] == [0, 0, 0, 255]
            })
        }));
        assert!(
            image
                .rgba()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255)
        );
    }

    #[test]
    fn service_uses_the_gfx025_source_rect_rule() {
        let mut pixels = vec![0u8; 68 * 32 * 4];
        for y in 0..32 {
            for x in 0..68 {
                let at = (y * 68 + x) * 4;
                let color = if x < 34 {
                    [0, 0, 200, 255]
                } else {
                    [0, 200, 0, 255]
                };
                pixels[at..at + 4].copy_from_slice(&color);
            }
        }
        let sheet = Rgba8Image::new(68, 32, pixels).expect("68x32 sheet");
        let png = encode_png(&sheet).expect("encode sheet");
        let source: Arc<dyn ThumbSource> = Arc::new(move |_file: &str, _id: u32| Ok(png.clone()));
        let (tx, rx) = mpsc::channel();
        let service = ThumbService::with_delivery(
            source,
            move |ready| {
                let _ = tx.send(ready);
            },
            ThumbConfig::default(),
        )
        .expect("service");
        let key = ThumbKey::new("gfx025", 101, ThumbSize::Large32);
        assert!(service.request(key.clone()).is_none());
        let ready = rx
            .recv_timeout(Duration::from_secs(30))
            .expect("ready message");
        assert_eq!(ready, ThumbReady(key.clone()));
        let image = service.get(&key).expect("decoded thumbnail");
        let centre = (16 * 32 + 16) * 4;
        assert_eq!(&image.rgba()[centre..centre + 4], &[0, 0, 200, 255]);
    }

    #[test]
    fn lru_cache_evicts_least_recently_used() {
        let mut cache = LruCache::new(100);
        let image = Image::from_rgba(4, 4, vec![0; 4 * 4 * 4]).expect("image");
        let a = test_key(1, ThumbSize::Small16);
        let b = test_key(2, ThumbSize::Small16);
        let c = test_key(3, ThumbSize::Small16);

        cache.insert(a.clone(), image.clone(), 40);
        cache.insert(b.clone(), image.clone(), 40);
        assert_eq!(cache.total_pixels, 80);

        // Touching A makes B the oldest entry.
        assert!(cache.get(&a).is_some());
        cache.insert(c.clone(), image.clone(), 40);
        assert_eq!(cache.total_pixels, 80);
        assert!(cache.get(&b).is_none(), "B should have been evicted");
        assert!(cache.get(&a).is_some());
        assert!(cache.get(&c).is_some());

        // Replacing an existing key replaces its pixel accounting.
        cache.insert(c.clone(), image.clone(), 60);
        assert_eq!(cache.total_pixels, 100);
        // A new entry now evicts A (oldest).
        let d = test_key(4, ThumbSize::Small16);
        cache.insert(d.clone(), image.clone(), 30);
        assert!(cache.get(&a).is_none());
        assert!(cache.get(&c).is_some());
        assert!(cache.get(&d).is_some());
        assert!(cache.total_pixels <= 100);
    }

    #[test]
    fn lru_cache_keeps_a_single_oversized_image() {
        let mut cache = LruCache::new(10);
        let image = Image::from_rgba(4, 4, vec![0; 4 * 4 * 4]).expect("image");
        let key = test_key(1, ThumbSize::Small16);
        cache.insert(key.clone(), image, 16);
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.total_pixels, 16);
        assert!(cache.get(&key).is_some());
    }

    #[test]
    fn service_deduplicates_and_invalidates() {
        let png = tiny_png();
        let reads = Arc::new(Mutex::new(0usize));
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let source_reads = reads.clone();
        let source_gate = gate.clone();
        let source: Arc<dyn ThumbSource> = Arc::new(move |_file: &str, _id: u32| {
            *lock(&source_reads) += 1;
            let (released, cv) = &*source_gate;
            let mut released = lock(released);
            while !*released {
                released = cv.wait(released).unwrap_or_else(|e| e.into_inner());
            }
            Ok(png.clone())
        });
        let (tx, rx) = mpsc::channel();
        let service = ThumbService::with_delivery(
            source,
            move |ready| {
                let _ = tx.send(ready);
            },
            ThumbConfig::default(),
        )
        .expect("service");
        let key = test_key(42, ThumbSize::Small16);
        assert!(service.request(key.clone()).is_none());
        assert!(service.request(key.clone()).is_none());
        {
            let (released, cv) = &*gate;
            *lock(released) = true;
            cv.notify_all();
        }
        let ready = rx
            .recv_timeout(Duration::from_secs(30))
            .expect("ready message");
        assert_eq!(ready, ThumbReady(key.clone()));
        assert_eq!(*lock(&reads), 1, "pending request must be deduplicated");
        let image = service.get(&key).expect("cached after ready");
        assert_eq!((image.width(), image.height()), (16, 16));
        assert_eq!(service.cached_len(), 1);

        // A cached request returns immediately and does not reschedule.
        assert!(service.request(key.clone()).is_some());
        assert_eq!(*lock(&reads), 1);

        service.invalidate(&key.gfx_file, key.resource_id);
        assert!(service.get(&key).is_none());
        assert!(service.request(key.clone()).is_none());
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(30))
                .expect("ready again"),
            ThumbReady(key)
        );
        assert_eq!(*lock(&reads), 2);
    }

    #[test]
    fn service_evicts_by_pixel_budget() {
        let png = tiny_png();
        let source: Arc<dyn ThumbSource> = Arc::new(move |_file: &str, _id: u32| Ok(png.clone()));
        let (tx, rx) = mpsc::channel();
        let config = ThumbConfig {
            cache_budget_pixels: 16 * 16,
            worker_threads: 2,
        };
        let service = ThumbService::with_delivery(
            source,
            move |ready| {
                let _ = tx.send(ready);
            },
            config,
        )
        .expect("service");
        let a = test_key(1, ThumbSize::Small16);
        let b = test_key(2, ThumbSize::Small16);
        assert!(service.request(a.clone()).is_none());
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(30)).expect("ready").0,
            a
        );
        assert!(service.get(&a).is_some());
        assert!(service.request(b.clone()).is_none());
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(30)).expect("ready").0,
            b
        );
        assert!(service.get(&a).is_none(), "only one 16x16 icon fits");
        assert!(service.get(&b).is_some());
        assert_eq!(service.cached_pixels(), 256);
    }

    fn set_graphic_field(project: &Project, table: &str, record: &mut Record, value: i64) {
        let schema = project.schema(table).expect("schema");
        let field = schema
            .fields
            .iter()
            .find(|field| {
                field
                    .roles
                    .iter()
                    .any(|role| matches!(role, Role::Graphic(_)))
            })
            .expect("graphic role");
        record.insert(field.name.clone(), Value::Int(value));
    }

    #[test]
    fn record_icon_uses_schema_role_for_each_table() {
        let project = Project::from_preset("0.3.x", "Icons").expect("project");

        let item_schema = project.schema("items").expect("items schema").clone();
        let mut item = default_record(&item_schema);
        set_graphic_field(&project, "items", &mut item, 35);
        assert_eq!(
            record_icon(&project, "items", &item),
            Some(ThumbKey::new("gfx023", 170, ThumbSize::Small16))
        );
        set_graphic_field(&project, "items", &mut item, 0);
        assert_eq!(record_icon(&project, "items", &item), None);

        let npc_schema = project.schema("npcs").expect("npcs schema").clone();
        let mut npc = default_record(&npc_schema);
        set_graphic_field(&project, "npcs", &mut npc, 34);
        assert_eq!(
            record_icon(&project, "npcs", &npc),
            Some(ThumbKey::new("gfx021", 1421, ThumbSize::Small16))
        );

        let spell_schema = project.schema("spells").expect("spells schema").clone();
        let mut spell = default_record(&spell_schema);
        // The spell icon is the preferred thumbnail even when the effect
        // graphic is also set.
        for field in &spell_schema.fields {
            if field
                .roles
                .iter()
                .any(|role| matches!(role, Role::Graphic(Some(file)) if file == "gfx025"))
            {
                spell.insert(field.name.clone(), Value::Int(1));
            }
            if field
                .roles
                .iter()
                .any(|role| matches!(role, Role::Graphic(Some(file)) if file == "gfx024"))
            {
                spell.insert(field.name.clone(), Value::Int(10));
            }
        }
        assert_eq!(
            record_icon(&project, "spells", &spell),
            Some(ThumbKey::new("gfx025", 101, ThumbSize::Small16))
        );
        // With icon 0 it falls back to the effect graphic formula.
        for field in &spell_schema.fields {
            if field
                .roles
                .iter()
                .any(|role| matches!(role, Role::Graphic(Some(file)) if file == "gfx025"))
            {
                spell.insert(field.name.clone(), Value::Int(0));
            }
        }
        assert_eq!(
            record_icon(&project, "spells", &spell),
            Some(ThumbKey::new("gfx024", 128, ThumbSize::Small16))
        );

        let class_schema = project.schema("classes").expect("classes schema").clone();
        let class = default_record(&class_schema);
        assert_eq!(record_icon(&project, "classes", &class), None);
        assert_eq!(record_icon(&project, "no_such_table", &item), None);
    }

    #[test]
    fn record_icon_finds_a_renamed_graphic_field_by_role() {
        let mut project = Project::from_preset("0.3.x", "Renamed").expect("project");
        let schema = project.schemas.get_mut("items").expect("items schema");
        let field = schema
            .fields
            .iter_mut()
            .find(|field| field.role(&Role::Graphic(Some("gfx023".to_owned()))))
            .expect("item graphic field");
        field.name = "renamed_art".to_owned();

        let mut record = Record::new();
        record.insert("renamed_art".to_owned(), Value::Int(35));
        assert_eq!(
            record_icon(&project, "items", &record),
            Some(ThumbKey::new("gfx023", 170, ThumbSize::Small16))
        );
        let mut empty = default_record(project.schema("items").expect("items"));
        assert_eq!(record_icon(&project, "items", &empty), None);
        empty.insert("renamed_art".to_owned(), Value::Ref(RefValue::None));
        assert_eq!(record_icon(&project, "items", &empty), None);
    }

    #[test]
    fn fit_image_height_keeps_small_images_1_to_1_and_downscales_tall_ones() {
        let small = Image::from_rgba(10, 20, vec![7; 10 * 20 * 4]).expect("small image");
        let same = fit_image_height(small, 36);
        assert_eq!((same.width(), same.height()), (10, 20));

        let tall = Image::from_rgba(20, 80, vec![9; 20 * 80 * 4]).expect("tall image");
        let fitted = fit_image_height(tall, 36);
        assert_eq!((fitted.width(), fitted.height()), (9, 36));
        assert!(
            fitted
                .rgba()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [9, 9, 9, 9])
        );
    }

    #[test]
    fn defaults_are_sensible() {
        let config = ThumbConfig::default();
        assert_eq!(config.worker_threads, 4);
        assert_eq!(config.cache_budget_pixels, DEFAULT_CACHE_BYTES / 4);
        assert_eq!(ThumbConfig::with_cache_bytes(400).cache_budget_pixels, 100);
        assert_eq!(ThumbSize::Small16.box_size(), Some(16));
        assert_eq!(ThumbSize::Large32.box_size(), Some(32));
        assert_eq!(ThumbSize::Native.box_size(), None);
    }

    struct Fixture {
        project: Project,
        source: Arc<dyn ThumbSource>,
    }

    fn build_test_project(gfx_names: &[&str]) -> Option<Fixture> {
        let root = eostudio_testdata::path()?;
        let server = root.join("server");
        let client_dir = root.join("client");
        let mut project = Project::from_preset("0.3.x", "A2 test").expect("preset project");

        let mut vanilla_files = Vec::new();
        for relative in [
            "pub/dat001.eif",
            "pub/dtn001.enf",
            "pub/dsl001.esf",
            "pub/dat001.ecf",
        ] {
            let path = server.join(relative);
            if !path.exists() {
                eprintln!("skipping thumbnail test: missing {}", path.display());
                return None;
            }
            let bytes = std::fs::read(&path).ok()?;
            vanilla_files.push(VanillaFile {
                path: relative.to_owned(),
                bytes,
            });
        }
        vanilla::import(&vanilla_files, &mut project).expect("import vanilla");

        let mut client_files = Vec::new();
        for name in gfx_names {
            let relative = format!("gfx/{name}.egf");
            let path = client_dir.join(&relative);
            if !path.exists() {
                eprintln!("skipping thumbnail test: missing {}", path.display());
                return None;
            }
            let bytes = std::fs::read(&path).ok()?;
            client_files.push(ClientFile {
                path: relative,
                bytes,
            });
        }
        client::import(&client_files, &mut project).expect("import client gfx");

        let memory = Arc::new(MemoryFs::new());
        let fs: Arc<dyn Fs> = memory;
        project.save(fs.as_ref(), "proj").expect("save project");
        let source: Arc<dyn ThumbSource> = Arc::new(GfxFsSource::new(fs, "proj"));
        Some(Fixture { project, source })
    }

    fn perf_budget(label: &str, measured_ms: f64, budget_ms: f64, release_only: bool) {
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

    fn decode_1000_item_icons(fixture: &Fixture) -> Option<Duration> {
        let mut keys: Vec<ThumbKey> = fixture
            .project
            .tables
            .get("items")
            .into_iter()
            .flat_map(|records| records.values())
            .filter_map(|record| record_icon(&fixture.project, "items", record))
            .collect();
        keys.sort_by_key(|key| key.resource_id);
        keys.dedup();
        if keys.is_empty() {
            eprintln!("skipping thumbnail test: no item icons");
            return None;
        }

        let (tx, rx) = mpsc::channel::<ThumbReady>();
        let service = ThumbService::with_delivery(
            fixture.source.clone(),
            move |ready| {
                let _ = tx.send(ready);
            },
            ThumbConfig::default(),
        )
        .expect("thumbnail service");

        let start = Instant::now();
        let mut decoded = 0usize;
        while decoded < 1000 {
            let count = (1000 - decoded).min(keys.len());
            let chunk: Vec<ThumbKey> = keys.iter().take(count).cloned().collect();
            for key in &chunk {
                service.invalidate(&key.gfx_file, key.resource_id);
            }
            for key in chunk.iter().cloned() {
                assert!(
                    service.request(key).is_none(),
                    "invalidated key should schedule"
                );
            }
            for _ in 0..chunk.len() {
                let ready = rx
                    .recv_timeout(Duration::from_secs(30))
                    .expect("thumbnail ready message");
                let image = service
                    .get(&ready.0)
                    .expect("decoded thumbnail should be cached");
                assert_eq!((image.width(), image.height()), (16, 16));
            }
            decoded += chunk.len();
        }
        Some(start.elapsed())
    }

    #[test]
    fn decodes_1000_item_icons_at_small16() {
        let Some(fixture) = build_test_project(&["gfx023"]) else {
            return;
        };
        let _ = decode_1000_item_icons(&fixture);
    }

    #[test]
    #[ignore = "perf: run with cargo xtask perf"]
    fn perf_decode_1000_item_icons_at_small16() {
        let Some(fixture) = build_test_project(&["gfx023"]) else {
            eprintln!("skipping perf_decode_1000_item_icons_at_small16: test data is missing");
            return;
        };
        let Some(elapsed) = decode_1000_item_icons(&fixture) else {
            return;
        };
        perf_budget(
            "decode 1000 item icons at Small16",
            elapsed.as_secs_f64() * 1000.0,
            2000.0,
            true,
        );
    }

    #[test]
    #[ignore = "writes the visual contact sheet PNG"]
    fn write_contact_sheet() {
        let Some(fixture) = build_test_project(&["gfx021", "gfx023", "gfx025"]) else {
            return;
        };
        let project = &fixture.project;

        fn collect(project: &Project, table: &str, limit: usize, size: ThumbSize) -> Vec<ThumbKey> {
            let mut records: Vec<(&Key, &Record)> = project
                .tables
                .get(table)
                .into_iter()
                .flat_map(|table| table.iter())
                .collect();
            records.sort_by(|left, right| left.0.as_str().cmp(right.0.as_str()));
            let mut keys = Vec::new();
            for (_, record) in records {
                if let Some(mut key) = record_icon(project, table, record) {
                    key.size = size;
                    keys.push(key);
                    if keys.len() == limit {
                        break;
                    }
                }
            }
            keys
        }

        let items = collect(project, "items", 64, ThumbSize::Large32);
        // NPC index 12 is ancient_wraith (graphic 171 -> gfx021 resources 6901-6904).
        // Its stand/walk resources are all black and keyed out; the icon uses the
        // first visible attack frame (`npc_representative_frame`).
        let npcs = collect(project, "npcs", 32, ThumbSize::Large32);
        let spells = collect(project, "spells", 16, ThumbSize::Large32);
        assert_eq!(items.len(), 64, "not enough item icons");
        assert_eq!(npcs.len(), 32, "not enough NPC icons");
        assert_eq!(spells.len(), 16, "not enough spell icons");

        let (tx, rx) = mpsc::channel::<ThumbReady>();
        let service = ThumbService::with_delivery(
            fixture.source.clone(),
            move |ready| {
                let _ = tx.send(ready);
            },
            ThumbConfig::default(),
        )
        .expect("thumbnail service");
        let mut unique = HashSet::new();
        for key in items.iter().chain(npcs.iter()).chain(spells.iter()) {
            unique.insert(key.clone());
        }
        for key in &unique {
            service.request(key.clone());
        }
        for _ in 0..unique.len() {
            rx.recv_timeout(Duration::from_secs(30))
                .expect("contact sheet thumbnail ready");
        }

        const COLS: usize = 8;
        const CELL: usize = 36;
        let rows = 8 + 1 + 4 + 1 + 2;
        let width = (COLS * CELL) as u32;
        let height = (rows * CELL) as u32;
        let mut canvas = vec![0u8; (width * height * 4) as usize];
        for pixel in canvas.as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&[0x24, 0x24, 0x2e, 0xff]);
        }

        let mut place = |keys: &[ThumbKey], start_row: usize| {
            for (index, key) in keys.iter().enumerate() {
                let Some(image) = service.get(key) else {
                    continue;
                };
                let cell_x = (index % COLS) * CELL;
                let cell_y = (start_row + index / COLS) * CELL;
                for y in 0..CELL {
                    for x in 0..CELL {
                        let px = cell_x + x;
                        let py = cell_y + y;
                        let at = (py * width as usize + px) * 4;
                        let border = x == 0 || y == 0 || x + 1 == CELL || y + 1 == CELL;
                        if border {
                            canvas[at..at + 4].copy_from_slice(&[0x60, 0x60, 0x70, 0xff]);
                        }
                    }
                }
                let offset_x = cell_x + (CELL - image.width() as usize) / 2;
                let offset_y = cell_y + (CELL - image.height() as usize) / 2;
                for y in 0..image.height() as usize {
                    for x in 0..image.width() as usize {
                        let source_at = (y * image.width() as usize + x) * 4;
                        let src = &image.rgba()[source_at..source_at + 4];
                        let dest_x = offset_x + x;
                        let dest_y = offset_y + y;
                        if dest_x >= width as usize || dest_y >= height as usize {
                            continue;
                        }
                        let dest_at = (dest_y * width as usize + dest_x) * 4;
                        let alpha = u32::from(src[3]);
                        for channel in 0..3 {
                            let dst = u32::from(canvas[dest_at + channel]);
                            let value =
                                (u32::from(src[channel]) * alpha + dst * (255 - alpha) + 127) / 255;
                            canvas[dest_at + channel] = value as u8;
                        }
                        canvas[dest_at + 3] = 255;
                    }
                }
            }
        };
        place(&items, 0);
        place(&npcs, 9);
        place(&spells, 14);

        let sheet = Rgba8Image::new(width, height, canvas).expect("contact sheet image");
        let png = encode_png(&sheet).expect("encode contact sheet");
        let path = review_dir().join("contact.png");
        std::fs::write(&path, png).expect("write contact sheet");
        eprintln!(
            "wrote contact sheet {} ({width}x{height}: 64 items, 32 NPCs, 16 spells)",
            path.display()
        );
    }

    #[test]
    fn npc_representative_frame_stops_at_visible_stand_and_orders_walk_then_attack() {
        // Normal NPC: the visible stand frame is the only frame touched.
        let base = gfx_ids::npc_standing_frame(1).expect("graphic 1");
        let mut requested = Vec::new();
        let (resource, _) = npc_representative_frame(
            1,
            |id| {
                requested.push(id);
                Some(id)
            },
            |_| true,
        )
        .expect("stand frame");
        assert_eq!(resource, base);
        assert_eq!(requested, vec![base]);

        // Blank stand: walk frames are tried before attack frames; the first
        // visible frame wins.
        requested.clear();
        let attack = base + 13;
        let (resource, _) = npc_representative_frame(
            1,
            |id| {
                requested.push(id);
                Some(id)
            },
            |id| *id == attack,
        )
        .expect("attack frame");
        assert_eq!(resource, attack);
        let walk = base + 4;
        let attack_index = requested.iter().position(|id| *id == attack).unwrap();
        let walk_index = requested.iter().position(|id| *id == walk).unwrap();
        let attack_pass = requested.iter().position(|id| *id == base + 12).unwrap();
        assert!(
            walk_index < attack_pass,
            "walk before attack: {requested:?}"
        );
        assert!(
            attack_pass < attack_index,
            "first attack frame precedes the later target: {requested:?}"
        );
        assert!(
            requested[..attack_pass]
                .iter()
                .all(|id| *id == base || (base + 4..base + 12).contains(id)),
            "only stand and walk frames precede the attack pass: {requested:?}"
        );

        // All blank: the stand frame is returned so the icon stays faithfully blank.
        let (resource, _) = npc_representative_frame(1, Some, |_| false).expect("blank stand");
        assert_eq!(resource, base);
        assert!(npc_representative_frame(0, Some, |_| true).is_none());
        assert!(npc_representative_frame(241, Some, |_| true).is_none());
    }

    struct TablesSource {
        png: Vec<u8>,
        tables: Arc<ClientTables>,
    }

    impl ThumbSource for TablesSource {
        fn png_bytes(&self, _gfx_file: &str, _resource_id: u32) -> Result<Vec<u8>, ThumbError> {
            Ok(self.png.clone())
        }

        fn client_tables(&self) -> Arc<ClientTables> {
            self.tables.clone()
        }
    }

    #[test]
    fn thumbnails_use_project_client_tables() {
        let png = tiny_png();
        let (tx, rx) = mpsc::channel();
        let mut tables = ClientTables::defaults_03x();
        tables.effects[0].behind = false;
        tables.effects[0].blend = false;
        tables.effects[0].front = false;
        let source: Arc<dyn ThumbSource> = Arc::new(TablesSource {
            png: png.clone(),
            tables: Arc::new(tables),
        });
        let service = ThumbService::with_delivery(
            source,
            move |ready| {
                let _ = tx.send(ready);
            },
            ThumbConfig::default(),
        )
        .expect("service");
        let key = ThumbKey::entry("gfx024", 1, ThumbSize::Native);
        assert!(service.request(key.clone()).is_none());
        assert!(
            rx.recv_timeout(Duration::from_millis(500)).is_err(),
            "an effect with every layer disabled in the project tables has no thumbnail"
        );
        // Switching back to tables with the front layer enabled decodes it.
        service.set_client_tables(eostudio_core::client_tables::defaults_03x_shared());
        assert!(service.request(key.clone()).is_none());
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(30)).expect("ready"),
            ThumbReady(key)
        );
    }

    #[test]
    fn invalidating_a_fallback_npc_frame_refreshes_the_standing_icon() {
        fn solid_png(color: [u8; 4]) -> Vec<u8> {
            let image = Rgba8Image::new(4, 4, color.repeat(16)).expect("4x4 solid image");
            encode_png(&image).expect("encode solid PNG")
        }
        // Graphic 171: standing frame 6901 is blank; the first visible walk
        // frame 6905 supplies the icon through `npc_representative_frame`.
        let base = 40 * 171 + 61;
        let walk = base + 4;
        let black = solid_png([0, 0, 0, 255]);
        let red = solid_png([255, 0, 0, 255]);
        let green = solid_png([0, 255, 0, 255]);
        let source: Arc<dyn ThumbSource> = Arc::new(move |_file: &str, id: u32| {
            if id == base {
                Ok(black.clone())
            } else {
                Ok(red.clone())
            }
        });
        let (tx, rx) = mpsc::channel();
        let service = ThumbService::with_delivery(
            source,
            move |ready| {
                let _ = tx.send(ready);
            },
            ThumbConfig::default(),
        )
        .expect("service");
        let key = ThumbKey::new("gfx021", base, ThumbSize::Small16);
        assert!(service.request(key.clone()).is_none());
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(30)).expect("ready"),
            ThumbReady(key.clone())
        );
        let image = service.get(&key).expect("fallback thumbnail");
        let centre = (8 * 16 + 8) * 4;
        assert_eq!(&image.rgba()[centre..centre + 4], &[255, 0, 0, 255]);

        // Invalidate by changing the fallback walk frame, not the key's
        // standing resource id; the icon must re-resolve to the new pixels.
        service.set_bitmap("gfx021", walk, Some(green));
        assert!(service.request(key.clone()).is_none());
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(30))
                .expect("ready after invalidate"),
            ThumbReady(key.clone())
        );
        let image = service.get(&key).expect("refreshed thumbnail");
        assert_eq!(&image.rgba()[centre..centre + 4], &[0, 255, 0, 255]);
    }
    #[test]
    fn downscaling_keeps_thin_tall_item_icons_visible() {
        // A 23x101 transparent icon with one visible column of pixels (like a
        // pole arm or trident) scaled to 16 px high must keep visible pixels at
        // the 4 px wide result instead of sampling only transparent columns.
        let mut pixels = vec![0u8; 23 * 101 * 4];
        for y in 0..101 {
            let at = (y * 23 + 10) * 4;
            pixels[at..at + 4].copy_from_slice(&[200, 120, 40, 255]);
        }
        let icon = Rgba8Image::new(23, 101, pixels).expect("23x101 icon");
        let (width, height, scaled) = scale_to_fit(&icon, 16, [0, 0, 0, 0]);
        assert_eq!((width, height), (16, 16));
        let visible = scaled
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[3] != 0)
            .count();
        assert!(
            visible >= 12,
            "the thin tall icon keeps a visible column in the 16x16 thumbnail ({visible} px)"
        );
    }

    #[test]
    fn gfx_fs_source_trims_a_windows_trailing_backslash_from_the_root() {
        let source = GfxFsSource::new(Arc::new(MemoryFs::new()), r"C:\project\");
        assert_eq!(source.png_path("gfx001", 5), "C:\\project/gfx/gfx001/5.png");
        let source = GfxFsSource::new(Arc::new(MemoryFs::new()), "project/");
        assert_eq!(source.png_path("gfx001", 5), "project/gfx/gfx001/5.png");
    }
}
