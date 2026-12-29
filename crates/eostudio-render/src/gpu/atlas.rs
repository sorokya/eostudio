//! Shelf-packed RGBA8 texture atlases with LRU eviction (M4 R1b).
//!
//! Bitmaps are packed into shelf pages of `page_size × page_size` texels. A
//! bitmap that does not fit on a page (its width or height is larger than the
//! page) gets a texture of its own. Uploads keep the source RGB bytes with
//! alpha forced to 255; the colour key (pure black, or the per-bitmap
//! `PixelKeyed` colour) is checked in the shader (`docs/rendering/map.md`
//! §5.1, `docs/rendering/actors.md` §0.1). The texture format is
//! `Rgba8Unorm` so texel values are exact 8-bit values without sRGB transfer.
//!
//! [`AtlasCache`] is the pure CPU packing and LRU bookkeeping, so it can be
//! unit-tested without a GPU. [`Atlas`] owns the wgpu textures and uploads
//! pixels on first use from a [`BitmapSource`].

use std::collections::{BTreeMap, BTreeSet};

use bevel::wgpu;

use crate::types::{BitmapRef, BitmapSource, IRect, Rgba8};

/// Default atlas page edge in texels.
pub const DEFAULT_PAGE_SIZE: u32 = 2048;
/// Default atlas memory budget: 256 MiB of RGBA8 texture storage.
pub const DEFAULT_MAX_BYTES: u64 = 256 * 1024 * 1024;

/// Atlas configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasConfig {
    /// Edge of a shelf page in texels.
    pub page_size: u32,
    /// Budget in bytes of allocated RGBA8 texture storage (pages plus
    /// oversize bitmaps). Eviction keeps the total at or below this budget
    /// except when a single page or oversize bitmap is larger than the budget
    /// on its own.
    pub max_bytes: u64,
}

impl Default for AtlasConfig {
    fn default() -> Self {
        Self {
            page_size: DEFAULT_PAGE_SIZE,
            max_bytes: DEFAULT_MAX_BYTES,
        }
    }
}

/// Where one bitmap lives in an atlas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasEntry {
    /// Atlas page id. Ids are never reused, so a bind group cached for a page
    /// id can be checked against [`Atlas::has_page`].
    pub page: u32,
    /// Texel rectangle of the whole bitmap within its page texture, with the
    /// bitmap's width and height.
    pub rect: IRect,
    /// True when the bitmap was larger than a page and owns its texture.
    pub own_texture: bool,
    /// Logical time of the most recent use (monotonic, small numbers first).
    pub last_used: u64,
}

/// What [`AtlasCache::insert`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtlasInsertion {
    pub entry: AtlasEntry,
    /// True when the page id is new and the GPU needs to create its texture.
    pub created_page: bool,
    /// Bitmap keys removed to make room, in eviction order.
    pub evicted: Vec<BitmapRef>,
    /// Pages that became empty and can drop their GPU textures.
    pub freed_pages: Vec<u32>,
}

#[derive(Debug, Clone)]
struct Shelf {
    y: u32,
    height: u32,
    /// Free horizontal ranges `(x, width)` in this shelf.
    free: Vec<(u32, u32)>,
}

#[derive(Debug, Clone)]
struct CachePage {
    shelves: Vec<Shelf>,
    used_height: u32,
    bytes: u64,
    entry_count: usize,
    oversize: bool,
}

#[derive(Debug, Clone)]
struct CachedEntry {
    page: u32,
    rect: IRect,
    own_texture: bool,
    last_used: u64,
    shelf: Option<usize>,
}

impl CachedEntry {
    fn public(&self) -> AtlasEntry {
        AtlasEntry {
            page: self.page,
            rect: self.rect,
            own_texture: self.own_texture,
            last_used: self.last_used,
        }
    }
}

/// Pure CPU atlas layout, keyed bitmap cache and LRU eviction.
#[derive(Debug, Clone)]
pub struct AtlasCache {
    config: AtlasConfig,
    pages: BTreeMap<u32, CachePage>,
    entries: BTreeMap<BitmapRef, CachedEntry>,
    /// Entries referenced by earlier draws of the current frame; eviction
    /// skips them so a single frame can exceed the budget safely.
    pinned: BTreeSet<BitmapRef>,
    next_page_id: u32,
    clock: u64,
    total_bytes: u64,
}

impl AtlasCache {
    pub fn new(config: AtlasConfig) -> Self {
        Self {
            config: AtlasConfig {
                page_size: config.page_size.max(1),
                max_bytes: config.max_bytes,
            },
            pages: BTreeMap::new(),
            entries: BTreeMap::new(),
            pinned: BTreeSet::new(),
            next_page_id: 1,
            clock: 0,
            total_bytes: 0,
        }
    }

    pub fn config(&self) -> AtlasConfig {
        self.config
    }

    /// Returns a cached entry and marks it most recently used.
    pub fn get(&mut self, key: BitmapRef) -> Option<AtlasEntry> {
        if !self.entries.contains_key(&key) {
            return None;
        }
        let tick = self.next_tick();
        let entry = self.entries.get_mut(&key)?;
        entry.last_used = tick;
        Some(entry.public())
    }

    /// Starts a frame: clears any pins left from the previous frame.
    pub fn begin_frame(&mut self) {
        self.pinned.clear();
    }

    /// Ends a frame: entries pinned during it become evictable again.
    pub fn end_frame(&mut self) {
        self.pinned.clear();
    }

    /// Marks an existing entry as used and pins it for the current frame.
    ///
    /// Pinned entries are never evicted while the frame is being built, so a
    /// scene larger than the atlas budget can be uploaded and drawn in one
    /// frame (temporarily exceeding the budget).
    pub fn pin(&mut self, key: BitmapRef) -> Option<AtlasEntry> {
        if !self.entries.contains_key(&key) {
            return None;
        }
        let tick = self.next_tick();
        let entry = {
            let entry = self.entries.get_mut(&key)?;
            entry.last_used = tick;
            entry.public()
        };
        self.pinned.insert(key);
        Some(entry)
    }

    pub fn pinned_count(&self) -> usize {
        self.pinned.len()
    }

    /// Returns a cached entry without touching its LRU time.
    pub fn peek(&self, key: BitmapRef) -> Option<AtlasEntry> {
        self.entries.get(&key).map(CachedEntry::public)
    }

    pub fn contains(&self, key: BitmapRef) -> bool {
        self.entries.contains_key(&key)
    }

    /// Forgets a cached bitmap so the next use uploads its current pixels
    /// again (for example after a live paint stroke changed the source).
    pub fn invalidate(&mut self, key: BitmapRef) -> bool {
        let Some(entry) = self.entries.remove(&key) else {
            return false;
        };
        self.pinned.remove(&key);
        if let Some(page) = self.pages.get_mut(&entry.page) {
            if let Some(shelf_index) = entry.shelf
                && let Some(shelf) = page.shelves.get_mut(shelf_index)
            {
                let x = entry.rect.x.max(0) as u32;
                let width = entry.rect.width.max(0) as u32;
                free_range(&mut shelf.free, x, width);
            }
            page.entry_count = page.entry_count.saturating_sub(1);
            if page.entry_count == 0 {
                let bytes = page.bytes;
                self.pages.remove(&entry.page);
                self.total_bytes = self.total_bytes.saturating_sub(bytes);
            }
        }
        true
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn page_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.pages.keys().copied()
    }

    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// Bytes of RGBA8 texture storage currently allocated to pages.
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    /// Packs `key` at `size`, evicting least-recently-used entries if a new
    /// page or an oversize bitmap would exceed the byte budget.
    ///
    /// Returns `None` for a zero-sized bitmap or one whose dimensions do not
    /// fit the signed [`IRect`] coordinate type.
    pub fn insert(&mut self, key: BitmapRef, size: (u32, u32)) -> Option<AtlasInsertion> {
        let (width, height) = size;
        if width == 0 || height == 0 {
            return None;
        }
        if width > i32::MAX as u32 || height > i32::MAX as u32 {
            return None;
        }
        if let Some(entry) = self.get(key) {
            return Some(AtlasInsertion {
                entry,
                created_page: false,
                evicted: Vec::new(),
                freed_pages: Vec::new(),
            });
        }

        let page_size = self.config.page_size;
        let oversize = width > page_size || height > page_size;
        let tick = self.next_tick();
        let mut evicted = Vec::new();
        let mut freed_pages = Vec::new();

        if oversize {
            let bytes = u64::from(width)
                .saturating_mul(u64::from(height))
                .saturating_mul(4);
            while self.total_bytes.saturating_add(bytes) > self.config.max_bytes
                && !self.entries.is_empty()
            {
                if !self.evict_one(&mut evicted, &mut freed_pages) {
                    break;
                }
            }
            let page_id = self.allocate_page_id();
            let page = CachePage {
                shelves: Vec::new(),
                used_height: 0,
                bytes,
                entry_count: 1,
                oversize: true,
            };
            self.pages.insert(page_id, page);
            self.total_bytes = self.total_bytes.saturating_add(bytes);
            let entry = CachedEntry {
                page: page_id,
                rect: IRect::new(0, 0, width as i32, height as i32),
                own_texture: true,
                last_used: tick,
                shelf: None,
            };
            self.entries.insert(key, entry.clone());
            return Some(AtlasInsertion {
                entry: entry.public(),
                created_page: true,
                evicted,
                freed_pages,
            });
        }

        let page_bytes = u64::from(page_size)
            .saturating_mul(u64::from(page_size))
            .saturating_mul(4);
        loop {
            if let Some((page_id, rect, shelf)) = self.place_in_existing(width, height)
                && let Some(page) = self.pages.get_mut(&page_id)
            {
                page.entry_count += 1;
                let entry = CachedEntry {
                    page: page_id,
                    rect,
                    own_texture: false,
                    last_used: tick,
                    shelf: Some(shelf),
                };
                self.entries.insert(key, entry.clone());
                return Some(AtlasInsertion {
                    entry: entry.public(),
                    created_page: false,
                    evicted,
                    freed_pages,
                });
            }
            if self.total_bytes.saturating_add(page_bytes) <= self.config.max_bytes
                || self.entries.is_empty()
            {
                let page_id = self.allocate_page_id();
                let mut page = CachePage {
                    shelves: Vec::new(),
                    used_height: 0,
                    bytes: page_bytes,
                    entry_count: 0,
                    oversize: false,
                };
                let (rect, shelf) = allocate_in_page(&mut page, page_size, width, height)?;
                page.entry_count = 1;
                self.pages.insert(page_id, page);
                self.total_bytes = self.total_bytes.saturating_add(page_bytes);
                let entry = CachedEntry {
                    page: page_id,
                    rect,
                    own_texture: false,
                    last_used: tick,
                    shelf: Some(shelf),
                };
                self.entries.insert(key, entry.clone());
                return Some(AtlasInsertion {
                    entry: entry.public(),
                    created_page: true,
                    evicted,
                    freed_pages,
                });
            }
            if !self.evict_one(&mut evicted, &mut freed_pages) {
                // No entries left to evict: allow the single page over budget.
                let page_id = self.allocate_page_id();
                let mut page = CachePage {
                    shelves: Vec::new(),
                    used_height: 0,
                    bytes: page_bytes,
                    entry_count: 0,
                    oversize: false,
                };
                let (rect, shelf) = allocate_in_page(&mut page, page_size, width, height)?;
                page.entry_count = 1;
                self.pages.insert(page_id, page);
                self.total_bytes = self.total_bytes.saturating_add(page_bytes);
                let entry = CachedEntry {
                    page: page_id,
                    rect,
                    own_texture: false,
                    last_used: tick,
                    shelf: Some(shelf),
                };
                self.entries.insert(key, entry.clone());
                return Some(AtlasInsertion {
                    entry: entry.public(),
                    created_page: true,
                    evicted,
                    freed_pages,
                });
            }
        }
    }

    fn next_tick(&mut self) -> u64 {
        self.clock = self.clock.wrapping_add(1);
        self.clock
    }

    fn allocate_page_id(&mut self) -> u32 {
        let id = self.next_page_id;
        self.next_page_id = self.next_page_id.wrapping_add(1);
        if self.next_page_id == 0 {
            self.next_page_id = 1;
        }
        id
    }

    fn place_in_existing(&mut self, width: u32, height: u32) -> Option<(u32, IRect, usize)> {
        let page_size = self.config.page_size;
        for (&page_id, page) in self.pages.iter_mut() {
            if page.oversize {
                continue;
            }
            if let Some((rect, shelf)) = allocate_in_page(page, page_size, width, height) {
                return Some((page_id, rect, shelf));
            }
        }
        None
    }

    fn evict_one(&mut self, evicted: &mut Vec<BitmapRef>, freed_pages: &mut Vec<u32>) -> bool {
        let candidate = self
            .entries
            .iter()
            .filter(|(key, _)| !self.pinned.contains(*key))
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(&key, _)| key);
        let Some(key) = candidate else {
            return false;
        };
        let Some(entry) = self.entries.remove(&key) else {
            return false;
        };
        self.pinned.remove(&key);
        evicted.push(key);
        if let Some(page) = self.pages.get_mut(&entry.page) {
            if let Some(shelf_index) = entry.shelf
                && let Some(shelf) = page.shelves.get_mut(shelf_index)
            {
                let x = entry.rect.x.max(0) as u32;
                let width = entry.rect.width.max(0) as u32;
                free_range(&mut shelf.free, x, width);
            }
            page.entry_count = page.entry_count.saturating_sub(1);
            if page.entry_count == 0 {
                let bytes = page.bytes;
                self.pages.remove(&entry.page);
                self.total_bytes = self.total_bytes.saturating_sub(bytes);
                freed_pages.push(entry.page);
            }
        }
        true
    }
}

fn allocate_in_page(
    page: &mut CachePage,
    page_size: u32,
    width: u32,
    height: u32,
) -> Option<(IRect, usize)> {
    if width == 0 || height == 0 || width > page_size || height > page_size {
        return None;
    }
    for (index, shelf) in page.shelves.iter_mut().enumerate() {
        if shelf.height < height {
            continue;
        }
        let Some(free_index) = shelf
            .free
            .iter()
            .position(|&(_, free_width)| free_width >= width)
        else {
            continue;
        };
        let (x, free_width) = shelf.free[free_index];
        if free_width == width {
            shelf.free.remove(free_index);
        } else {
            shelf.free[free_index] = (x + width, free_width - width);
        }
        return Some((
            IRect::new(x as i32, shelf.y as i32, width as i32, height as i32),
            index,
        ));
    }
    let next_y = page.used_height.saturating_add(height);
    if next_y > page_size {
        return None;
    }
    let y = page.used_height;
    let mut free = Vec::new();
    if width < page_size {
        free.push((width, page_size - width));
    }
    page.shelves.push(Shelf { y, height, free });
    page.used_height = next_y;
    Some((
        IRect::new(0, y as i32, width as i32, height as i32),
        page.shelves.len() - 1,
    ))
}

fn free_range(ranges: &mut Vec<(u32, u32)>, x: u32, width: u32) {
    if width == 0 {
        return;
    }
    ranges.push((x, width));
    ranges.sort_unstable_by_key(|range| range.0);
    let mut merged: Vec<(u32, u32)> = Vec::with_capacity(ranges.len());
    for (start, len) in ranges.drain(..) {
        let end = start.saturating_add(len);
        if let Some(last) = merged.last_mut() {
            let last_end = last.0.saturating_add(last.1);
            if start <= last_end {
                if end > last_end {
                    last.1 = end - last.0;
                }
                continue;
            }
        }
        merged.push((start, len));
    }
    *ranges = merged;
}

struct GpuPage {
    texture: wgpu::Texture,
}

/// GPU texture atlas: [`AtlasCache`] plus wgpu textures uploaded on demand.
pub struct Atlas {
    cache: AtlasCache,
    pages: BTreeMap<u32, GpuPage>,
    pinning: bool,
}

impl Atlas {
    pub fn new(config: AtlasConfig) -> Self {
        Self {
            cache: AtlasCache::new(config),
            pages: BTreeMap::new(),
            pinning: false,
        }
    }

    /// Pins entries touched by [`Atlas::ensure`] for one frame so eviction
    /// cannot remove a page already referenced by an earlier batch of the
    /// same scene.
    pub fn begin_frame(&mut self) {
        self.pinning = true;
        self.cache.begin_frame();
    }

    pub fn end_frame(&mut self) {
        self.pinning = false;
        self.cache.end_frame();
    }

    pub fn config(&self) -> AtlasConfig {
        self.cache.config()
    }

    pub fn cache(&self) -> &AtlasCache {
        &self.cache
    }

    pub fn total_bytes(&self) -> u64 {
        self.cache.total_bytes()
    }

    pub fn entry_count(&self) -> usize {
        self.cache.entry_count()
    }

    pub fn page_count(&self) -> usize {
        self.cache.page_count()
    }

    pub fn has_page(&self, page: u32) -> bool {
        self.pages.contains_key(&page)
    }

    pub fn texture(&self, page: u32) -> Option<&wgpu::Texture> {
        self.pages.get(&page).map(|page| &page.texture)
    }

    /// Drops a cached bitmap and its GPU page when that page becomes empty,
    /// so the next layout uploads the bitmap's current pixels.
    pub fn invalidate(&mut self, bitmap: BitmapRef) -> bool {
        if !self.cache.invalidate(bitmap) {
            return false;
        }
        let live_pages: std::collections::BTreeSet<u32> = self.cache.page_ids().collect();
        self.pages.retain(|page, _| live_pages.contains(page));
        true
    }

    /// Returns the atlas placement for `bitmap`, uploading its pixels on first
    /// use or after an eviction. Returns `None` when the source has no bitmap.
    pub fn ensure(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        source: &dyn BitmapSource,
        bitmap: BitmapRef,
    ) -> Option<AtlasEntry> {
        if self.pinning {
            if let Some(entry) = self.cache.pin(bitmap)
                && self.pages.contains_key(&entry.page)
            {
                return Some(entry);
            }
        } else if let Some(entry) = self.cache.get(bitmap)
            && self.pages.contains_key(&entry.page)
        {
            return Some(entry);
        }
        source.size(bitmap)?;
        let image = source.pixels(bitmap)?;
        let size = (image.width, image.height);
        if size.0 == 0 || size.1 == 0 {
            return None;
        }
        let insertion = self.cache.insert(bitmap, size)?;
        for freed in &insertion.freed_pages {
            self.pages.remove(freed);
        }
        if insertion.created_page || !self.pages.contains_key(&insertion.entry.page) {
            let config = self.cache.config();
            let (width, height) = if insertion.entry.own_texture {
                (size.0, size.1)
            } else {
                (config.page_size, config.page_size)
            };
            let texture = create_page_texture(device, width, height);
            self.pages.insert(insertion.entry.page, GpuPage { texture });
        }
        let page = self.pages.get(&insertion.entry.page)?;
        upload_bitmap(queue, &page.texture, insertion.entry.rect, &image);
        if self.pinning {
            self.cache.pin(bitmap);
        }
        Some(insertion.entry)
    }
}

fn create_page_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("eostudio-render atlas page"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn upload_bitmap(queue: &wgpu::Queue, texture: &wgpu::Texture, rect: IRect, image: &Rgba8) {
    let width = image.width;
    let height = image.height;
    if width == 0 || height == 0 {
        return;
    }
    let pixel_count = (width as usize).saturating_mul(height as usize);
    let mut data = vec![0u8; pixel_count.saturating_mul(4)];
    for (index, pixel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let at = index.saturating_mul(4);
        if let Some(source) = image.pixels.get(at..at + 4) {
            pixel[0] = source[0];
            pixel[1] = source[1];
            pixel[2] = source[2];
        }
        // The client ignores the source alpha byte and uses the RGB colour
        // key; uploads are raw RGB with alpha 255 (`docs/rendering/map.md` §5.1).
        pixel[3] = 255;
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: rect.x.max(0) as u32,
                y: rect.y.max(0) as u32,
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        &data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width.saturating_mul(4)),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}
