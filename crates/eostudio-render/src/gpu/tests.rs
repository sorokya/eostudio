//! Tests for the GPU path (M4 R1b): atlas packing/eviction, GPU-vs-CPU
//! comparison, 5,000-sprite timing and an ignored interactive demo.

use std::future::Future;
use std::path::Path;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

use crate::testing::MemoryBitmapSource;
use crate::types::{BitmapRef, IRect, Rgba8, Scene, Sprite};
use crate::{Blend, Camera, Clock, rasterise};

use super::SceneViewport;
use super::atlas::{AtlasCache, AtlasConfig};
use super::batch::{SpriteRenderer, TargetView};

fn bitmap_ref(gfx: u16, id: u32) -> BitmapRef {
    BitmapRef::new(gfx, id)
}

fn cache_key(id: u32) -> BitmapRef {
    BitmapRef::new(1, id)
}

fn pattern_bitmap(width: u32, height: u32, seed: u32) -> Rgba8 {
    let mut image = Rgba8::filled(width, height, [0, 0, 0, 255]);
    for y in 0..height {
        for x in 0..width {
            let black = (x + y * 3 + seed).is_multiple_of(7) || (x == 0 && y.is_multiple_of(2));
            let color = if black {
                // Vary the alpha byte on keyed pixels too: the client ignores
                // source alpha and keys on pure RGB black.
                [0, 0, 0, ((x * 13 + y * 7 + seed) % 256) as u8]
            } else {
                [
                    ((20 + x * 31 + seed * 17) % 256) as u8,
                    ((40 + y * 47 + seed * 29) % 256) as u8,
                    ((80 + x * y + seed * 11) % 256) as u8,
                    ((x + y + seed) % 256) as u8,
                ]
            };
            image.set_pixel(x, y, color);
        }
    }
    image
}

/// A 2×33-or-larger bitmap for `Blend::PixelKeyed`: pixel (1, 32) is a
/// non-black key colour that also appears elsewhere, and pure black pixels
/// must remain opaque because this mode does not key on black.
fn pixel_keyed_bitmap(width: u32, height: u32) -> Rgba8 {
    let key = [12u8, 200, 77];
    let mut image = Rgba8::filled(width, height, [0, 0, 0, 255]);
    for y in 0..height {
        for x in 0..width {
            let color = if x == 1 && y == 32 {
                [key[0], key[1], key[2], 255]
            } else if (x + y * 3).is_multiple_of(9) || (x == 7 && y < height / 2) {
                // Pure black stays opaque in PixelKeyed mode.
                [0, 0, 0, ((x * 5 + y * 3) % 256) as u8]
            } else if (x + y * 5).is_multiple_of(13) || (y == 40 && x < 10) {
                // The (1, 32) key colour appears elsewhere and is skipped.
                [key[0], key[1], key[2], 128]
            } else {
                [
                    ((30 + x * 23) % 256) as u8,
                    ((60 + y * 37) % 256) as u8,
                    ((90 + x + y * 11) % 256) as u8,
                    200,
                ]
            };
            image.set_pixel(x, y, color);
        }
    }
    image
}

// ---------------------------------------------------------------------------
// Atlas unit tests (pure CPU layout and LRU cache)
// ---------------------------------------------------------------------------

fn rects_overlap(a: IRect, b: IRect) -> bool {
    let ax2 = a.x + a.width;
    let ay2 = a.y + a.height;
    let bx2 = b.x + b.width;
    let by2 = b.y + b.height;
    a.x < bx2 && b.x < ax2 && a.y < by2 && b.y < ay2
}

#[test]
fn atlas_cache_shelf_packs_into_pages_without_overlap() {
    let mut cache = AtlasCache::new(AtlasConfig {
        page_size: 8,
        max_bytes: 1 << 20,
    });
    let a = cache_key(1);
    let b = cache_key(2);
    let c = cache_key(3);
    let d = cache_key(4);

    let ea = cache.insert(a, (4, 3)).expect("insert a");
    let eb = cache.insert(b, (4, 3)).expect("insert b");
    assert_eq!(ea.entry.rect, IRect::new(0, 0, 4, 3));
    assert_eq!(eb.entry.rect, IRect::new(4, 0, 4, 3));
    assert_eq!(ea.entry.page, eb.entry.page, "same shelf fits both");

    let ec = cache.insert(c, (8, 3)).expect("insert c");
    assert_eq!(ec.entry.rect, IRect::new(0, 3, 8, 3));
    assert_eq!(ec.entry.page, ea.entry.page);

    let ed = cache.insert(d, (8, 3)).expect("insert d");
    assert_ne!(ed.entry.page, ea.entry.page, "third shelf needs a new page");
    assert_eq!(cache.page_count(), 2);
    assert_eq!(cache.entry_count(), 4);
    assert_eq!(cache.total_bytes(), 2 * 8 * 8 * 4);

    let entries = [ea.entry, eb.entry, ec.entry, ed.entry];
    for (i, entry) in entries.iter().enumerate() {
        assert!(!entry.own_texture);
        assert!(entry.rect.x >= 0 && entry.rect.y >= 0);
        assert!(entry.rect.right() <= 8 && entry.rect.bottom() <= 8);
        for other in &entries[i + 1..] {
            if entry.page == other.page {
                assert!(
                    !rects_overlap(entry.rect, other.rect),
                    "rects {:?} and {:?} overlap",
                    entry.rect,
                    other.rect
                );
            }
        }
    }
}

#[test]
fn atlas_cache_invalidate_forgets_one_bitmap_for_reupload() {
    let mut cache = AtlasCache::new(AtlasConfig {
        page_size: 8,
        max_bytes: 1 << 20,
    });
    let a = cache_key(1);
    let b = cache_key(2);
    let ea = cache.insert(a, (4, 3)).expect("insert a");
    let eb = cache.insert(b, (4, 3)).expect("insert b");
    assert_eq!(ea.entry.page, eb.entry.page);
    assert!(cache.invalidate(a), "invalidate existing bitmap");
    assert!(!cache.contains(a));
    assert!(cache.contains(b));
    assert!(!cache.invalidate(a), "second invalidation is a no-op");
    assert_eq!(cache.entry_count(), 1);
    let again = cache.insert(a, (4, 3)).expect("insert a again");
    assert!(
        !rects_overlap(again.entry.rect, eb.entry.rect),
        "reinserted bitmap must not overlap the surviving entry"
    );
    assert!(cache.invalidate(b));
    assert_eq!(cache.entry_count(), 1, "page survives while a is live");
    assert!(cache.invalidate(a));
    assert_eq!(cache.entry_count(), 0);
    assert_eq!(cache.page_count(), 0, "empty page is freed");
    assert_eq!(cache.total_bytes(), 0);
}

#[test]
fn atlas_cache_evicts_least_recently_used_entries_and_pages() {
    // Two pages of 8x8 RGBA8 = 512 bytes each; the budget allows two pages.
    let mut cache = AtlasCache::new(AtlasConfig {
        page_size: 8,
        max_bytes: 512,
    });
    let a = cache_key(1);
    let b = cache_key(2);
    let c = cache_key(3);
    let d = cache_key(4);

    let ea = cache.insert(a, (8, 8)).expect("insert a");
    let eb = cache.insert(b, (8, 8)).expect("insert b");
    assert_eq!(cache.page_count(), 2);
    assert_eq!(cache.total_bytes(), 512);

    // Touch A so B is the least recently used entry.
    assert_eq!(cache.get(a).expect("a present").page, ea.entry.page);

    let ec = cache.insert(c, (8, 8)).expect("insert c");
    assert_eq!(ec.evicted, vec![b]);
    assert_eq!(ec.freed_pages, vec![eb.entry.page]);
    assert!(ec.created_page);
    assert!(cache.contains(a));
    assert!(!cache.contains(b));
    assert!(cache.contains(c));
    assert_eq!(cache.page_count(), 2);
    assert_eq!(cache.total_bytes(), 512);

    // A was touched before C was inserted, so A is now the LRU entry.
    let ed = cache.insert(d, (8, 8)).expect("insert d");
    assert_eq!(ed.evicted, vec![a]);
    assert_eq!(ed.freed_pages, vec![ea.entry.page]);
    assert!(!cache.contains(a));
    assert!(cache.contains(c));
    assert!(cache.contains(d));
    assert_eq!(cache.page_count(), 2);
    assert_eq!(cache.total_bytes(), 512);

    // `peek` does not change LRU order.
    let _ = cache.peek(c);
    assert!(cache.contains(c));
}

#[test]
fn atlas_cache_pins_current_frame_entries_over_budget() {
    // Two 4x4 pages: the budget holds 128 bytes (two pages).
    let mut cache = AtlasCache::new(AtlasConfig {
        page_size: 4,
        max_bytes: 128,
    });
    let a = cache_key(1);
    let b = cache_key(2);
    let c = cache_key(3);
    let d = cache_key(4);

    cache.begin_frame();
    cache.insert(a, (4, 4)).expect("insert a");
    cache.pin(a);
    cache.insert(b, (4, 4)).expect("insert b");
    cache.pin(b);
    assert_eq!(cache.total_bytes(), 128);

    // One frame uses three pages (192 bytes > 128 budget): neither A nor B
    // may be evicted because they were touched earlier in this frame.
    let ec = cache.insert(c, (4, 4)).expect("insert c");
    cache.pin(c);
    assert!(ec.evicted.is_empty());
    assert!(ec.freed_pages.is_empty());
    for key in [a, b, c] {
        assert!(cache.contains(key), "pinned entry {key:?} must survive");
    }
    assert_eq!(cache.page_count(), 3);
    assert_eq!(cache.total_bytes(), 192);
    assert_eq!(cache.pinned_count(), 3);
    cache.end_frame();
    assert_eq!(cache.pinned_count(), 0);

    // Next frame: old unpinned entries become evictable again, oldest first.
    cache.begin_frame();
    cache.pin(a); // touch A so B is the oldest
    let ed = cache.insert(d, (4, 4)).expect("insert d");
    assert!(ed.created_page);
    assert_eq!(
        ed.evicted,
        vec![b, c],
        "unpinned entries are evicted LRU first"
    );
    assert!(!cache.contains(b));
    assert!(!cache.contains(c));
    assert!(cache.contains(a), "pinned A survives");
    assert!(cache.contains(d));
    assert_eq!(cache.total_bytes(), 128);
    cache.end_frame();
}

#[test]
fn atlas_cache_gives_oversize_bitmaps_their_own_texture() {
    let mut cache = AtlasCache::new(AtlasConfig {
        page_size: 4,
        max_bytes: 1024,
    });
    let big = cache_key(1);
    let small = cache_key(2);

    let eb = cache.insert(big, (10, 2)).expect("insert oversize");
    assert!(eb.entry.own_texture);
    assert!(eb.created_page);
    assert_eq!(eb.entry.rect, IRect::new(0, 0, 10, 2));
    assert_eq!(cache.total_bytes(), 10 * 2 * 4);

    let es = cache.insert(small, (3, 3)).expect("insert small");
    assert!(!es.entry.own_texture);
    assert_ne!(es.entry.page, eb.entry.page);
    assert_eq!(es.entry.rect, IRect::new(0, 0, 3, 3));
    assert_eq!(cache.page_count(), 2);
    assert_eq!(cache.total_bytes(), 10 * 2 * 4 + 4 * 4 * 4);
}

#[test]
fn atlas_cache_evicts_oversize_textures_when_over_budget() {
    let mut cache = AtlasCache::new(AtlasConfig {
        page_size: 4,
        max_bytes: 64,
    });
    let big = cache_key(1);
    let small = cache_key(2);

    // The oversize 10x2 bitmap is 80 bytes, larger than the budget on its own;
    // it is still kept when nothing else can be evicted.
    let eb = cache.insert(big, (10, 2)).expect("insert oversize");
    assert_eq!(cache.total_bytes(), 80);

    let es = cache.insert(small, (3, 3)).expect("insert small");
    assert_eq!(es.evicted, vec![big]);
    assert_eq!(es.freed_pages, vec![eb.entry.page]);
    assert!(!cache.contains(big));
    assert!(cache.contains(small));
    assert_eq!(cache.page_count(), 1);
    assert_eq!(cache.total_bytes(), 4 * 4 * 4);
}

// ---------------------------------------------------------------------------
// Headless wgpu helpers
// ---------------------------------------------------------------------------

fn block_on<F: Future>(future: F) -> F::Output {
    struct ThreadWaker(std::thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park(),
        }
    }
}

fn headless_gpu() -> Option<(bevel::wgpu::Device, bevel::wgpu::Queue)> {
    use bevel::wgpu;
    let mut attempts = Vec::new();
    if let Some(backends) = wgpu::Backends::from_env() {
        attempts.push(backends);
    } else {
        let native = if cfg!(windows) {
            wgpu::Backends::DX12
        } else if cfg!(target_vendor = "apple") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        attempts.push(native);
        attempts.push(wgpu::Backends::all() - native - wgpu::Backends::BROWSER_WEBGPU);
    }
    for backends in attempts {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        descriptor.backends = backends;
        let instance = wgpu::Instance::new(descriptor);
        for force_fallback_adapter in [false, true] {
            let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                force_fallback_adapter,
                compatible_surface: None,
                ..Default::default()
            }));
            let Ok(adapter) = adapter else {
                continue;
            };
            let device =
                block_on(
                    adapter.request_device(&wgpu::DeviceDescriptor {
                        label: Some("eostudio-render test"),
                        required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                            .using_resolution(adapter.limits()),
                        memory_hints: wgpu::MemoryHints::MemoryUsage,
                        ..Default::default()
                    }),
                );
            if let Ok((device, queue)) = device {
                return Some((device, queue));
            }
        }
    }
    None
}

struct Offscreen {
    texture: bevel::wgpu::Texture,
    view: bevel::wgpu::TextureView,
    width: u32,
    height: u32,
}

impl Offscreen {
    const FORMAT: bevel::wgpu::TextureFormat = bevel::wgpu::TextureFormat::Rgba8Unorm;

    fn new(device: &bevel::wgpu::Device, width: u32, height: u32) -> Self {
        use bevel::wgpu;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("eostudio-render offscreen"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: Self::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        Self {
            texture,
            view,
            width,
            height,
        }
    }

    fn target(&self) -> TargetView<'_> {
        TargetView {
            view: &self.view,
            format: Self::FORMAT,
            size: (self.width, self.height),
        }
    }

    fn read(&self, device: &bevel::wgpu::Device, queue: &bevel::wgpu::Queue) -> Rgba8 {
        use bevel::wgpu;
        let row_bytes = self.width * 4;
        let alignment = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = row_bytes.div_ceil(alignment) * alignment;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("eostudio-render readback"),
            size: u64::from(padded_row) * u64::from(self.height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        buffer.map_async(wgpu::MapMode::Read, .., |_| {});
        if let Err(error) = device.poll(wgpu::PollType::wait_indefinitely()) {
            panic!("GPU readback poll failed: {error}");
        }
        let mapped = buffer.get_mapped_range(..).expect("mapped readback buffer");
        let mut pixels = Vec::with_capacity((row_bytes * self.height) as usize);
        for row in mapped.chunks(padded_row as usize) {
            pixels.extend_from_slice(&row[..row_bytes as usize]);
        }
        drop(mapped);
        buffer.unmap();
        Rgba8 {
            width: self.width,
            height: self.height,
            pixels,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_scene_to_image(
    device: &bevel::wgpu::Device,
    queue: &bevel::wgpu::Queue,
    renderer: &mut SpriteRenderer,
    scene: &Scene,
    camera: Camera,
    source: &dyn crate::BitmapSource,
    width: u32,
    height: u32,
) -> Rgba8 {
    let target = Offscreen::new(device, width, height);
    let mut encoder = device.create_command_encoder(&Default::default());
    renderer.render(
        device,
        queue,
        &mut encoder,
        target.target(),
        scene,
        camera,
        source,
        1,
    );
    queue.submit([encoder.finish()]);
    target.read(device, queue)
}

fn write_gpu_vs_cpu_png(gpu: &Rgba8, cpu: &Rgba8, path: &Path) {
    use eostudio_egf::bitmap::Rgba8Image;
    use eostudio_egf::png::encode_png;

    let width = cpu.width;
    let height = cpu.height;
    let gap = 4u32;
    let sheet_width = width * 3 + gap * 2;
    let mut pixels = vec![0u8; (sheet_width * height * 4) as usize];
    let mut sheet = Rgba8 {
        width: sheet_width,
        height,
        pixels: {
            pixels.fill(255);
            pixels
        },
    };
    // Reset to opaque black gaps.
    for y in 0..height {
        for x in 0..sheet_width {
            sheet.set_pixel(x, y, [0, 0, 0, 255]);
        }
    }
    let panels = [gpu, cpu];
    for (panel_index, panel) in panels.iter().enumerate() {
        let offset_x = panel_index as u32 * (width + gap);
        for y in 0..height {
            for x in 0..width {
                let pixel = panel.pixel(x, y).unwrap_or([0, 0, 0, 255]);
                sheet.set_pixel(offset_x + x, y, pixel);
            }
        }
    }
    let diff_offset = 2 * (width + gap);
    for y in 0..height {
        for x in 0..width {
            let g = gpu.pixel(x, y).unwrap_or([0, 0, 0, 255]);
            let c = cpu.pixel(x, y).unwrap_or([0, 0, 0, 255]);
            let diff = [0, 1, 2].map(|channel| {
                let d = i32::from(g[channel]) - i32::from(c[channel]);
                (d.unsigned_abs().saturating_mul(64)).min(255) as u8
            });
            sheet.set_pixel(diff_offset + x, y, [diff[0], diff[1], diff[2], 255]);
        }
    }
    let image = Rgba8Image {
        width: sheet.width,
        height: sheet.height,
        pixels: sheet.pixels,
    };
    let encoded = encode_png(&image).expect("encode gpu-vs-cpu.png");
    std::fs::write(path, encoded).expect("write gpu-vs-cpu.png");
}

// ---------------------------------------------------------------------------
// GPU-vs-CPU comparison
// ---------------------------------------------------------------------------

#[test]
fn gpu_matches_cpu_rasteriser_on_synthetic_scene() {
    let Some((device, queue)) = headless_gpu() else {
        eprintln!(
            "skipping gpu_matches_cpu_rasteriser_on_synthetic_scene: no wgpu adapter is available"
        );
        return;
    };

    let a_key = bitmap_ref(3, 1);
    let b_key = bitmap_ref(3, 2);
    let c_key = bitmap_ref(3, 3);
    let d_key = bitmap_ref(3, 4);
    let e_key = bitmap_ref(3, 5);
    let f_key = bitmap_ref(3, 6);
    let missing_key = bitmap_ref(9, 99);

    let mut source = MemoryBitmapSource::new();
    source.insert(a_key, pattern_bitmap(24, 16, 1));
    source.insert(b_key, pattern_bitmap(24, 16, 2));
    source.insert(c_key, pattern_bitmap(24, 16, 3));
    source.insert(d_key, pattern_bitmap(40, 12, 4)); // oversize for page_size 32
    source.insert(e_key, pattern_bitmap(8, 8, 5));
    source.insert(f_key, pixel_keyed_bitmap(24, 48));

    let mut scene = Scene::new();
    scene.clear = Some([16, 32, 48]);
    let mut push =
        |src: BitmapRef, src_rect: Option<IRect>, dst: (i32, i32), flip_x: bool, blend: Blend| {
            scene.push(Sprite {
                src,
                src_rect,
                dst,
                flip_x,
                blend,
            });
        };

    // Background keyed sprite, then all three blends, flip and crops over it.
    push(a_key, None, (0, 0), false, Blend::Keyed);
    push(b_key, None, (10, 5), true, Blend::Keyed);
    push(c_key, None, (20, 8), false, Blend::Alpha(48));
    push(a_key, None, (30, 10), false, Blend::Alpha(0));
    push(c_key, None, (40, 12), false, Blend::Alpha(255));
    push(d_key, None, (5, 20), false, Blend::Half);

    // Source-rect crops, including a negative origin and flip over the full
    // nominal rectangle; outside-bitmap pixels are skipped without shifting.
    push(
        a_key,
        Some(IRect::new(2, 1, 8, 6)),
        (12, 28),
        false,
        Blend::Keyed,
    );
    push(
        a_key,
        Some(IRect::new(-2, 3, 12, 7)),
        (30, 28),
        true,
        Blend::Keyed,
    );
    push(
        b_key,
        Some(IRect::new(14, 2, 16, 10)),
        (52, 26),
        true,
        Blend::Alpha(128),
    );

    // View-edge clipping at left/top and right/bottom, plus an off-view sprite.
    push(b_key, None, (-10, 2), false, Blend::Alpha(128));
    push(c_key, None, (43, 30), false, Blend::Half);
    push(c_key, None, (200, 200), false, Blend::Keyed);

    // Overlapping order test across page and blend batches.
    push(e_key, None, (25, 30), false, Blend::Keyed);
    push(a_key, None, (27, 31), false, Blend::Alpha(96));
    push(c_key, None, (29, 32), false, Blend::Keyed);
    push(b_key, None, (31, 33), false, Blend::Half);
    push(d_key, None, (33, 34), true, Blend::Alpha(64));

    // PixelKeyed: key colour at (1, 32) is skipped while pure black stays
    // opaque; flipped crops use the full bitmap's key, and a bitmap smaller
    // than 2×33 falls back to black like the CPU reference.
    push(f_key, None, (16, -6), false, Blend::PixelKeyed);
    push(
        f_key,
        Some(IRect::new(1, 20, 18, 22)),
        (34, 0),
        true,
        Blend::PixelKeyed,
    );
    push(e_key, None, (25, 30), false, Blend::PixelKeyed);

    // Missing bitmap and empty source rect draw nothing.
    push(missing_key, None, (3, 3), false, Blend::Keyed);
    push(
        e_key,
        Some(IRect::new(2, 2, 0, 4)),
        (3, 40),
        false,
        Blend::Keyed,
    );

    let camera = Camera::new(-3, 2, 2);
    let width = 96;
    let height = 72;
    let cpu = rasterise(&scene, &source, width, height, camera);

    let mut renderer = SpriteRenderer::with_config(AtlasConfig {
        page_size: 32,
        max_bytes: 4 * 1024 * 1024,
    });
    let gpu = draw_scene_to_image(
        &device,
        &queue,
        &mut renderer,
        &scene,
        camera,
        &source,
        width,
        height,
    );

    write_gpu_vs_cpu_png(
        &gpu,
        &cpu,
        &crate::tests::review_dir().join("gpu-vs-cpu.png"),
    );

    assert_eq!(gpu.width, cpu.width);
    assert_eq!(gpu.height, cpu.height);
    let mut max_diff = 0i32;
    let mut failures = 0usize;
    let mut first_failure = None;
    for y in 0..height {
        for x in 0..width {
            let g = gpu.pixel(x, y).expect("gpu pixel");
            let c = cpu.pixel(x, y).expect("cpu pixel");
            for channel in 0..4 {
                let diff = (i32::from(g[channel]) - i32::from(c[channel])).abs();
                if diff > max_diff {
                    max_diff = diff;
                }
                if diff > 2 {
                    failures += 1;
                    if first_failure.is_none() {
                        first_failure = Some((x, y, g, c));
                    }
                }
            }
        }
    }
    assert!(
        failures == 0,
        "{failures} channel(s) differ beyond tolerance 2 (max diff {max_diff}); first at {:?}",
        first_failure
    );

    // Also check the opaque-black clear when Scene::clear is None.
    let empty = Scene {
        sprites: Vec::new(),
        lines: Vec::new(),
        clear: None,
    };
    let black = draw_scene_to_image(
        &device,
        &queue,
        &mut renderer,
        &empty,
        camera,
        &source,
        4,
        4,
    );
    let cpu_black = rasterise(&empty, &source, 4, 4, camera);
    assert_eq!(black, cpu_black);
}

#[test]
fn gpu_matches_cpu_for_composed_character_cells() {
    let Some((device, queue)) = headless_gpu() else {
        eprintln!(
            "skipping gpu_matches_cpu_for_composed_character_cells: no wgpu adapter is available"
        );
        return;
    };
    use crate::actors::character_sprites_with_blend;
    use crate::{Appearance, CharacterAction, Direction, DollGraphic, Equipment, Gender};

    let hair = [200, 120, 40, 255];
    let skin = [230, 180, 140, 255];
    let hat_art = [250, 240, 20, 255];
    let key = [8, 0, 0, 255];
    let mut source = MemoryBitmapSource::new();
    source.insert(BitmapRef::new(8, 101), Rgba8::filled(72, 58, skin));
    for resource in [101u32, 102, 103, 104] {
        source.insert(BitmapRef::new(10, resource), Rgba8::filled(40, 78, hair));
    }
    for resource in [131u32, 133] {
        let mut image = Rgba8::filled(40, 40, key);
        image.set_pixel(4, 10, [0, 0, 0, 255]);
        image.set_pixel(6, 10, hat_art);
        image.set_pixel(8, 10, key);
        // More black/key patches cover larger areas for blend comparison.
        for y in 18..30 {
            for x in 4..14 {
                image.set_pixel(
                    x,
                    y,
                    if (x + y) % 3 == 0 {
                        key
                    } else {
                        [0, 0, 0, 255]
                    },
                );
            }
        }
        source.insert(BitmapRef::new(16, resource), image);
    }
    let appearance = Appearance {
        gender: Gender::Female,
        skin: 0,
        hair_style: 1,
        hair_color: 0,
    };
    let equipment = Equipment {
        hat: Some(DollGraphic::new(4)),
        ..Equipment::none()
    };
    for (direction, blend) in [
        (Direction::Down, Blend::Keyed),
        (Direction::Right, Blend::Alpha(128)),
        (Direction::Left, Blend::Keyed),
        (Direction::Up, Blend::Half),
    ] {
        let mut scene = Scene::new();
        scene.clear = Some([5, 10, 20]);
        scene.sprites = character_sprites_with_blend(
            appearance,
            equipment,
            direction,
            CharacterAction::Stand,
            0,
            (60, 60),
            &source,
            blend,
        );
        let width = 140;
        let height = 120;
        let camera = Camera::identity();
        let cpu = rasterise(&scene, &source, width, height, camera);
        let mut renderer = SpriteRenderer::new();
        let gpu = draw_scene_to_image(
            &device,
            &queue,
            &mut renderer,
            &scene,
            camera,
            &source,
            width,
            height,
        );
        let mut failures = 0usize;
        let mut max_diff = 0i32;
        for y in 0..height {
            for x in 0..width {
                let g = gpu.pixel(x, y).expect("gpu pixel");
                let c = cpu.pixel(x, y).expect("cpu pixel");
                for channel in 0..4 {
                    let diff = (i32::from(g[channel]) - i32::from(c[channel])).abs();
                    max_diff = max_diff.max(diff);
                    if diff > 2 {
                        failures += 1;
                    }
                }
            }
        }
        assert_eq!(
            failures, 0,
            "{direction:?} {blend:?}: GPU and raster disagree (max diff {max_diff})"
        );
    }
}

// ---------------------------------------------------------------------------
// Timing: 5,000 sprites per frame
// ---------------------------------------------------------------------------

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_gpu_5000_sprite_frame_timing() {
    let Some((device, queue)) = headless_gpu() else {
        eprintln!("skipping gpu_5000_sprite_frame_timing: no wgpu adapter is available");
        return;
    };

    const SPRITES: usize = 5000;
    let mut source = MemoryBitmapSource::new();
    let keys: Vec<BitmapRef> = (0..8).map(|index| bitmap_ref(4, 100 + index)).collect();
    for (index, key) in keys.iter().enumerate() {
        source.insert(*key, pattern_bitmap(24, 16, index as u32 + 10));
    }

    let mut scene = Scene::new();
    scene.clear = Some([8, 8, 8]);
    for index in 0..SPRITES {
        let key = keys[index % keys.len()];
        let x = ((index * 37) % 680) as i32 - 20;
        let y = ((index * 53) % 340) as i32 - 20;
        let blend = if index % 29 == 0 {
            Blend::Alpha(48)
        } else if index % 71 == 0 {
            Blend::Half
        } else {
            Blend::Keyed
        };
        scene.push(Sprite {
            src: key,
            src_rect: None,
            dst: (x, y),
            flip_x: index % 3 == 0,
            blend,
        });
    }

    let target = Offscreen::new(&device, 620, 300);
    let mut renderer = SpriteRenderer::new();
    let camera = Camera::identity();

    // Warm up atlas uploads and pipeline creation.
    let mut stats = None;
    for _ in 0..3 {
        let mut encoder = device.create_command_encoder(&Default::default());
        let frame_stats = renderer.render(
            &device,
            &queue,
            &mut encoder,
            target.target(),
            &scene,
            camera,
            &source,
            1,
        );
        queue.submit([encoder.finish()]);
        if let Err(error) = device.poll(bevel::wgpu::PollType::wait_indefinitely()) {
            panic!("GPU poll failed: {error}");
        }
        stats = Some(frame_stats);
    }

    const FRAMES: usize = 60;
    let mut times = Vec::with_capacity(FRAMES);
    for frame in 0..FRAMES {
        // Animate the scene a little, as the app does on each tick.
        for (index, sprite) in scene.sprites.iter_mut().enumerate() {
            sprite.dst.0 = ((index as i32 * 37 + frame as i32) % 680) - 20;
        }
        let started = Instant::now();
        let mut encoder = device.create_command_encoder(&Default::default());
        renderer.render(
            &device,
            &queue,
            &mut encoder,
            target.target(),
            &scene,
            camera,
            &source,
            1,
        );
        queue.submit([encoder.finish()]);
        if let Err(error) = device.poll(bevel::wgpu::PollType::wait_indefinitely()) {
            panic!("GPU poll failed: {error}");
        }
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let avg = times.iter().sum::<f64>() / times.len() as f64;
    let median = times[times.len() / 2];
    let p95 = times[(times.len() * 95) / 100];
    let min = times[0];
    let max = times[times.len() - 1];
    let batches = stats.map_or(0, |stats| stats.batches);
    eprintln!(
        "5000 sprites/frame (620x300, {batches} batches): avg {avg:.2} ms, median {median:.2} ms, min {min:.2} ms, p95 {p95:.2} ms, max {max:.2} ms"
    );
    assert!(avg > 0.0);
}

// ---------------------------------------------------------------------------
// Ignored interactive demo
// ---------------------------------------------------------------------------

#[test]
#[ignore = "opens a bevel window with a synthetic animated SceneViewport demo"]
fn gpu_demo_window() {
    use bevel::{Align, Application, Font, Handle, Theme, Ui, Viewport};

    const FONT: &[u8] = include_bytes!("../../../../../bevel/assets/fonts/wine-ms-sans-serif.bvf");

    enum Msg {
        Frame(Duration),
    }

    struct Demo {
        view: Handle<Viewport<Msg, SceneViewport>>,
        clock: Clock,
    }

    impl Application for Demo {
        type Message = Msg;

        fn init(ui: &mut Ui<Msg>) -> Self {
            ui.set_font(Font::from_bytes(FONT).expect("bundled font"));
            ui.set_theme(Theme::classic());
            let mut renderer = SceneViewport::new(demo_source());
            let clock = Clock::from_ticks(0);
            renderer.set_scene(demo_scene(clock), Camera::identity());
            let mut form = ui
                .form()
                .caption("EO Studio — SceneViewport demo")
                .size(360, 260);
            let view = form.add(
                Viewport::new(renderer)
                    .align(Align::Client)
                    .animate(true)
                    .on_frame(Msg::Frame),
            );
            Demo { view, clock }
        }

        fn update(&mut self, message: Msg, ui: &mut Ui<Msg>) {
            let Msg::Frame(since) = message;
            self.clock.advance_elapsed(since);
            let scene = demo_scene(self.clock);
            ui[self.view]
                .renderer_mut()
                .set_scene(scene, Camera::identity());
        }
    }

    bevel::run::<Demo>().expect("run demo window");
}

fn demo_source() -> MemoryBitmapSource {
    let mut source = MemoryBitmapSource::new();
    // A 4-frame sheet: each frame is 24x16.
    let mut sheet = Rgba8::filled(96, 16, [0, 0, 0, 255]);
    for frame in 0..4u32 {
        let frame_bitmap = pattern_bitmap(24, 16, frame + 1);
        for y in 0..16 {
            for x in 0..24 {
                if let Some(pixel) = frame_bitmap.pixel(x, y) {
                    sheet.set_pixel(frame * 24 + x, y, pixel);
                }
            }
        }
    }
    source.insert(bitmap_ref(3, 1), sheet);
    source.insert(bitmap_ref(3, 2), pattern_bitmap(24, 16, 20));
    source.insert(bitmap_ref(3, 3), pattern_bitmap(24, 16, 30));
    source
}

fn demo_scene(clock: Clock) -> Scene {
    let frame = (clock.animate_passes() % 4) as i32;
    let phase = (clock.ticks() / 10) as i32;
    let x = (phase * 2).rem_euclid(260);
    let mut scene = Scene::new();
    scene.push(Sprite {
        src: bitmap_ref(3, 1),
        src_rect: Some(IRect::new(frame * 24, 0, 24, 16)),
        dst: (20 + x, 60),
        flip_x: (phase / 50) % 2 == 0,
        blend: Blend::Keyed,
    });
    scene.push(Sprite {
        src: bitmap_ref(3, 2),
        src_rect: None,
        dst: (110 - x / 2, 80),
        flip_x: true,
        blend: Blend::Alpha(96),
    });
    scene.push(Sprite {
        src: bitmap_ref(3, 3),
        src_rect: None,
        dst: (60, 110 + (phase % 20)),
        flip_x: false,
        blend: Blend::Half,
    });
    scene
}
