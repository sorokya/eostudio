//! Unit tests for the R1a render core (M4).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use eostudio_core::project::{Fs, NativeFs, Project};
use eostudio_formats::client::{self, ClientFile};
use eostudio_formats::vanilla::{self, VanillaFile};

use crate::testing::{MemoryBitmapSource, ProjectBitmapSource, assert_golden};
use crate::{
    BitmapRef, BitmapSource, Blend, CLIENT_CLEAR, Camera, Clock, IRect, Line, Rgba8, Scene, Sprite,
    rasterise, rasterise_with_stats,
};

/// Review output directory: `$EOSTUDIO_REVIEW_DIR` if set, else
/// `<workspace root>/target/review/`. Created on demand.
pub(crate) fn review_dir() -> PathBuf {
    let dir = match std::env::var_os("EOSTUDIO_REVIEW_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("target/review"),
    };
    std::fs::create_dir_all(&dir).expect("create review directory");
    dir
}

fn bitmap(w: u32, h: u32, pixels: &[[u8; 4]]) -> Rgba8 {
    let mut bytes = Vec::with_capacity(pixels.len() * 4);
    for pixel in pixels {
        bytes.extend_from_slice(pixel);
    }
    assert_eq!(bytes.len(), (w * h * 4) as usize);
    Rgba8 {
        width: w,
        height: h,
        pixels: bytes,
    }
}

fn solid(w: u32, h: u32, color: [u8; 4]) -> Rgba8 {
    Rgba8::filled(w, h, color)
}

fn rgb_at(image: &Rgba8, x: u32, y: u32) -> [u8; 4] {
    image.pixel(x, y).expect("pixel in bounds")
}

fn key(gfx: u16, id: u32) -> BitmapRef {
    BitmapRef { gfx, id }
}

fn one_sprite_scene(blend: Blend, source: Rgba8, clear: [u8; 3]) -> (Scene, MemoryBitmapSource) {
    let bmp = key(1, 1);
    let mut bitmaps = MemoryBitmapSource::new();
    bitmaps.insert(bmp, source);
    let scene = Scene {
        sprites: vec![Sprite {
            src: bmp,
            src_rect: None,
            dst: (0, 0),
            flip_x: false,
            blend,
        }],
        lines: Vec::new(),
        clear: Some(clear),
    };
    (scene, bitmaps)
}

#[test]
fn keyed_blend_skips_pure_black_and_copies_others_opaque() {
    let source = bitmap(2, 1, &[[0, 0, 0, 255], [200, 100, 50, 255]]);
    let (scene, bitmaps) = one_sprite_scene(Blend::Keyed, source, [10, 20, 30]);
    let image = rasterise(&scene, &bitmaps, 2, 1, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), [10, 20, 30, 255]);
    assert_eq!(rgb_at(&image, 1, 0), [200, 100, 50, 255]);
    // Source alpha is not used by the client; the output is opaque.
    assert_eq!(rgb_at(&image, 1, 0)[3], 255);
}

#[test]
fn keyed_blend_ignores_source_alpha_byte() {
    let source = bitmap(2, 1, &[[0, 0, 0, 0], [1, 2, 3, 0]]);
    let (scene, bitmaps) = one_sprite_scene(Blend::Keyed, source, [8, 8, 8]);
    let image = rasterise(&scene, &bitmaps, 2, 1, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), [8, 8, 8, 255]);
    assert_eq!(rgb_at(&image, 1, 0), [1, 2, 3, 255]);
}

#[test]
fn alpha_blend_matches_client_formula_hand_computed() {
    // Destination from the clear colour [10, 200, 250], source [210, 100, 20].
    // Alpha 48:
    //   R: 10 + ((210 - 10) * 48 >> 8) = 10 + (9600 >> 8) = 10 + 37 = 47
    //   G: 200 + ((100 - 200) * 48 >> 8) = 200 + (-4800 >> 8)
    //      = 200 + floor(-18.75) = 200 - 19 = 181
    //   B: 250 + ((20 - 250) * 48 >> 8) = 250 + (-11040 >> 8)
    //      = 250 + floor(-43.125) = 250 - 44 = 206
    let source = solid(1, 1, [210, 100, 20, 255]);
    let (scene, bitmaps) = one_sprite_scene(Blend::Alpha(48), source.clone(), [10, 200, 250]);
    let image = rasterise(&scene, &bitmaps, 1, 1, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), [47, 181, 206, 255]);

    // Alpha 255: per-channel d + (((s - d) * 255) >> 8).
    //   R: 10 + (200 * 255 >> 8) = 10 + 199 = 209
    //   G: 200 + (-100 * 255 >> 8) = 200 + (-25500 >> 8) = 200 - 100 = 100
    //   B: 250 + (-230 * 255 >> 8) = 250 + (-58650 >> 8) = 250 - 230 = 20
    let (scene, bitmaps) = one_sprite_scene(Blend::Alpha(255), source.clone(), [10, 200, 250]);
    let image = rasterise(&scene, &bitmaps, 1, 1, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), [209, 100, 20, 255]);

    // Alpha 0 leaves the destination unchanged.
    let (scene, bitmaps) = one_sprite_scene(Blend::Alpha(0), source.clone(), [10, 200, 250]);
    let image = rasterise(&scene, &bitmaps, 1, 1, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), [10, 200, 250, 255]);

    // Pure black is skipped even in alpha mode.
    let (scene, bitmaps) = one_sprite_scene(
        Blend::Alpha(48),
        solid(1, 1, [0, 0, 0, 255]),
        [10, 200, 250],
    );
    let image = rasterise(&scene, &bitmaps, 1, 1, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), [10, 200, 250, 255]);
}

#[test]
fn half_blend_truncates_odd_values_hand_computed() {
    // Per channel: (d >> 1) + (s >> 1).
    // R: (101 >> 1) + (201 >> 1) = 50 + 100 = 150
    // G: (100 >> 1) + (50 >> 1) = 50 + 25 = 75
    // B: (255 >> 1) + (1 >> 1) = 127 + 0 = 127
    let source = solid(1, 1, [201, 50, 1, 255]);
    let (scene, bitmaps) = one_sprite_scene(Blend::Half, source, [101, 100, 255]);
    let image = rasterise(&scene, &bitmaps, 1, 1, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), [150, 75, 127, 255]);

    // Black is skipped.
    let (scene, bitmaps) =
        one_sprite_scene(Blend::Half, solid(1, 1, [0, 0, 0, 255]), [101, 100, 255]);
    let image = rasterise(&scene, &bitmaps, 1, 1, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), [101, 100, 255, 255]);
}

#[test]
fn flip_and_source_rect() {
    let colors = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255, 255, 0, 255],
        [0, 255, 255, 255],
        [255, 0, 255, 255],
    ];
    let source = bitmap(3, 2, &colors);
    let bmp = key(1, 1);
    let mut bitmaps = MemoryBitmapSource::new();
    bitmaps.insert(bmp, source);

    // Horizontal flip of the whole 3x2 bitmap.
    let scene = Scene {
        sprites: vec![Sprite {
            src: bmp,
            src_rect: None,
            dst: (0, 0),
            flip_x: true,
            blend: Blend::Keyed,
        }],
        lines: Vec::new(),
        clear: Some([0, 0, 0]),
    };
    let image = rasterise(&scene, &bitmaps, 3, 2, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), colors[2]);
    assert_eq!(rgb_at(&image, 1, 0), colors[1]);
    assert_eq!(rgb_at(&image, 2, 0), colors[0]);
    assert_eq!(rgb_at(&image, 0, 1), colors[5]);
    assert_eq!(rgb_at(&image, 2, 1), colors[3]);

    // Source-rect crop: rows/columns (1..3, 0..2) -> x=1..3, y=0..2 of the
    // 3x2 bitmap = green, cyan on row 0; yellow, magenta on row 1.
    let scene = Scene {
        sprites: vec![Sprite {
            src: bmp,
            src_rect: Some(IRect::new(1, 0, 2, 2)),
            dst: (0, 0),
            flip_x: false,
            blend: Blend::Keyed,
        }],
        lines: Vec::new(),
        clear: Some([0, 0, 0]),
    };
    let image = rasterise(&scene, &bitmaps, 2, 2, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), colors[1]);
    assert_eq!(rgb_at(&image, 1, 0), colors[2]);
    assert_eq!(rgb_at(&image, 0, 1), colors[4]);
    assert_eq!(rgb_at(&image, 1, 1), colors[5]);
}

#[test]
fn clipping_at_all_four_edges() {
    let colors = [
        [1, 0, 0, 255],
        [2, 0, 0, 255],
        [3, 0, 0, 255],
        [4, 0, 0, 255],
        [5, 0, 0, 255],
        [6, 0, 0, 255],
        [7, 0, 0, 255],
        [8, 0, 0, 255],
    ];
    let bmp = key(1, 1);
    let mut bitmaps = MemoryBitmapSource::new();
    bitmaps.insert(bmp, bitmap(4, 2, &colors));
    const CLEAR: [u8; 3] = [9, 9, 9];

    // Left edge: dst x=-2 -> source columns 2,3 land at screen x=0,1.
    let scene = Scene {
        sprites: vec![Sprite::new(bmp, (-2, 0))],
        lines: Vec::new(),
        clear: Some(CLEAR),
    };
    let image = rasterise(&scene, &bitmaps, 2, 2, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), colors[2]);
    assert_eq!(rgb_at(&image, 1, 0), colors[3]);
    assert_eq!(rgb_at(&image, 0, 1), colors[6]);

    // Top edge: dst y=-1 -> source row 1 lands at screen y=0.
    let scene = Scene {
        sprites: vec![Sprite::new(bmp, (0, -1))],
        lines: Vec::new(),
        clear: Some(CLEAR),
    };
    let image = rasterise(&scene, &bitmaps, 4, 1, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), colors[4]);
    assert_eq!(rgb_at(&image, 3, 0), colors[7]);

    // Right edge: dst x=2 in a 4-wide view -> only source columns 0,1 show.
    let scene = Scene {
        sprites: vec![Sprite::new(bmp, (2, 0))],
        lines: Vec::new(),
        clear: Some(CLEAR),
    };
    let image = rasterise(&scene, &bitmaps, 4, 2, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), [9, 9, 9, 255]);
    assert_eq!(rgb_at(&image, 1, 0), [9, 9, 9, 255]);
    assert_eq!(rgb_at(&image, 2, 0), colors[0]);
    assert_eq!(rgb_at(&image, 3, 0), colors[1]);

    // Bottom edge: dst y=1 in a 2-high view -> only source row 0 shows.
    let scene = Scene {
        sprites: vec![Sprite::new(bmp, (0, 1))],
        lines: Vec::new(),
        clear: Some(CLEAR),
    };
    let image = rasterise(&scene, &bitmaps, 4, 2, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), [9, 9, 9, 255]);
    assert_eq!(rgb_at(&image, 0, 1), colors[0]);
    assert_eq!(rgb_at(&image, 3, 1), colors[3]);
}

#[test]
fn source_rect_clips_to_bitmap_without_shifting_content() {
    // Nominal 4x1 crop starting at x=-1 over a 2x1 bitmap: local x=1 and 2
    // are the bitmap's two pixels and land at destination x=1 and 2; x=0 and
    // x=3 are outside the bitmap and draw nothing.
    let bmp = key(1, 1);
    let mut bitmaps = MemoryBitmapSource::new();
    bitmaps.insert(bmp, bitmap(2, 1, &[[11, 0, 0, 255], [22, 0, 0, 255]]));
    let scene = Scene {
        sprites: vec![Sprite {
            src: bmp,
            src_rect: Some(IRect::new(-1, 0, 4, 1)),
            dst: (0, 0),
            flip_x: false,
            blend: Blend::Keyed,
        }],
        lines: Vec::new(),
        clear: Some([5, 5, 5]),
    };
    let image = rasterise(&scene, &bitmaps, 4, 1, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), [5, 5, 5, 255]);
    assert_eq!(rgb_at(&image, 1, 0), [11, 0, 0, 255]);
    assert_eq!(rgb_at(&image, 2, 0), [22, 0, 0, 255]);
    assert_eq!(rgb_at(&image, 3, 0), [5, 5, 5, 255]);
}

#[test]
fn flip_uses_nominal_source_rect_when_clipped() {
    // 4x1 pixels A,B,C,D; nominal dst starts at view x=-1 and flips over
    // the full 4-pixel frame. Visible view positions 0,1,2 are C,B,A.
    let bmp = key(1, 1);
    let mut bitmaps = MemoryBitmapSource::new();
    bitmaps.insert(
        bmp,
        bitmap(
            4,
            1,
            &[
                [1, 0, 0, 255],
                [2, 0, 0, 255],
                [3, 0, 0, 255],
                [4, 0, 0, 255],
            ],
        ),
    );
    let scene = Scene {
        sprites: vec![Sprite {
            src: bmp,
            src_rect: None,
            dst: (-1, 0),
            flip_x: true,
            blend: Blend::Keyed,
        }],
        lines: Vec::new(),
        clear: Some([0, 0, 0]),
    };
    let image = rasterise(&scene, &bitmaps, 3, 1, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), [3, 0, 0, 255]);
    assert_eq!(rgb_at(&image, 1, 0), [2, 0, 0, 255]);
    assert_eq!(rgb_at(&image, 2, 0), [1, 0, 0, 255]);
}

#[test]
fn zoom_2_replicates_pixels_and_applies_camera_origin() {
    let bmp = key(1, 1);
    let mut bitmaps = MemoryBitmapSource::new();
    bitmaps.insert(
        bmp,
        bitmap(
            2,
            2,
            &[
                [10, 0, 0, 255],
                [20, 0, 0, 255],
                [30, 0, 0, 255],
                [40, 0, 0, 255],
            ],
        ),
    );
    let scene = Scene {
        sprites: vec![Sprite::new(bmp, (2, 1))],
        lines: Vec::new(),
        clear: Some([1, 2, 3]),
    };
    // Camera origin (1, 0), zoom 2: dst (2,1) maps to screen
    // ((2-1)*2, (1-0)*2) = (2, 2), each pixel becomes a 2x2 block.
    let camera = Camera::new(1, 0, 2);
    let image = rasterise(&scene, &bitmaps, 8, 8, camera);
    for y in 0..8 {
        for x in 0..8 {
            let expected = if (2..4).contains(&x) && (2..4).contains(&y) {
                [10, 0, 0, 255]
            } else if (4..6).contains(&x) && (2..4).contains(&y) {
                [20, 0, 0, 255]
            } else if (2..4).contains(&x) && (4..6).contains(&y) {
                [30, 0, 0, 255]
            } else if (4..6).contains(&x) && (4..6).contains(&y) {
                [40, 0, 0, 255]
            } else {
                [1, 2, 3, 255]
            };
            assert_eq!(rgb_at(&image, x, y), expected, "at ({x},{y})");
        }
    }
}

#[test]
fn zoom_2_clips_at_view_edges() {
    let bmp = key(1, 1);
    let mut bitmaps = MemoryBitmapSource::new();
    bitmaps.insert(bmp, bitmap(2, 1, &[[10, 10, 10, 255], [20, 20, 20, 255]]));
    // dst x=-1 -> screen left=-2; first source pixel spans -2..0 (hidden),
    // second spans 0..2 (visible fully).
    let scene = Scene {
        sprites: vec![Sprite::new(bmp, (-1, 0))],
        lines: Vec::new(),
        clear: Some([0, 0, 0]),
    };
    let image = rasterise(&scene, &bitmaps, 3, 2, Camera::new(0, 0, 2));
    assert_eq!(rgb_at(&image, 0, 0), [20, 20, 20, 255]);
    assert_eq!(rgb_at(&image, 1, 0), [20, 20, 20, 255]);
    assert_eq!(rgb_at(&image, 2, 0), [0, 0, 0, 255]);
    assert_eq!(rgb_at(&image, 0, 1), [20, 20, 20, 255]);
}

#[test]
fn clear_colour_and_default_scene() {
    let empty = Scene::default();
    assert_eq!(empty.clear, Some(CLIENT_CLEAR));
    assert_eq!(CLIENT_CLEAR, [8, 8, 8]);
    let bitmaps = MemoryBitmapSource::new();
    let image = rasterise(&empty, &bitmaps, 3, 2, Camera::identity());
    for y in 0..2 {
        for x in 0..3 {
            assert_eq!(rgb_at(&image, x, y), [8, 8, 8, 255]);
        }
    }

    let no_clear = Scene {
        sprites: Vec::new(),
        lines: Vec::new(),
        clear: None,
    };
    let image = rasterise(&no_clear, &bitmaps, 2, 1, Camera::identity());
    assert_eq!(rgb_at(&image, 0, 0), [0, 0, 0, 255]);
}

#[test]
fn missing_bitmaps_are_skipped_and_counted() {
    let existing = key(1, 1);
    let missing = key(1, 999);
    let mut bitmaps = MemoryBitmapSource::new();
    bitmaps.insert(existing, solid(1, 1, [7, 8, 9, 255]));
    let scene = Scene {
        sprites: vec![
            Sprite::new(existing, (0, 0)),
            Sprite::new(missing, (0, 0)),
            Sprite {
                src: missing,
                src_rect: Some(IRect::new(0, 0, 1, 1)),
                dst: (2, 0),
                flip_x: true,
                blend: Blend::Half,
            },
        ],
        lines: Vec::new(),
        clear: Some([1, 1, 1]),
    };
    let (image, stats) = rasterise_with_stats(&scene, &bitmaps, 3, 1, Camera::identity());
    assert_eq!(stats.sprites_drawn, 1);
    assert_eq!(stats.sprites_skipped, 2);
    assert_eq!(rgb_at(&image, 0, 0), [7, 8, 9, 255]);
    assert_eq!(rgb_at(&image, 1, 0), [1, 1, 1, 255]);
    assert_eq!(rgb_at(&image, 2, 0), [1, 1, 1, 255]);
}

#[test]
fn clock_map_frames_follow_100_tick_steps() {
    assert_eq!(Clock::from_ticks(0).map_tile_frame(), 0);
    assert_eq!(Clock::from_ticks(99).map_tile_frame(), 0);
    assert_eq!(Clock::from_ticks(100).map_tile_frame(), 1);
    assert_eq!(Clock::from_ticks(200).map_tile_frame(), 2);
    assert_eq!(Clock::from_ticks(300).map_tile_frame(), 3);
    assert_eq!(Clock::from_ticks(400).map_tile_frame(), 0);
    assert_eq!(Clock::from_ticks(500).map_tile_frame(), 1);
    assert_eq!(Clock::from_ticks(600).map_wall_frame(), 2);
    // 6 ms per tick: 600 ms = 100 ticks = frame 1.
    assert_eq!(Clock::from_millis(600).map_tile_frame(), 1);
    assert_eq!(Clock::from_millis(599).map_tile_frame(), 0);
    assert_eq!(Clock::from_ticks(0).ticks(), 0);
    assert_eq!(Clock::from_millis(11).ticks(), 1);
    let mut clock = Clock::from_ticks(5);
    clock.advance(95);
    assert_eq!(clock.ticks(), 100);
    assert_eq!(clock.map_tile_frame(), 1);
    assert!(Clock::tile_is_animated(250));
    assert!(!Clock::tile_is_animated(249));
    assert!(Clock::wall_is_animated(120));
    assert!(!Clock::wall_is_animated(119));
}

#[test]
fn clock_npc_idle_cycle_matches_the_unsigned_counter() {
    // passes = ticks / 20. idle raw values from pass 1: 1,2,3,255,0.
    let raw = |ticks| Clock::from_ticks(ticks).npc_idle_raw_frame(true);
    assert_eq!(raw(0), 0);
    assert_eq!(raw(19), 0);
    assert_eq!(raw(20), 1);
    assert_eq!(raw(40), 2);
    assert_eq!(raw(60), 3);
    assert_eq!(raw(80), 255);
    assert_eq!(raw(100), 0);
    assert_eq!(raw(120), 1);
    assert_eq!(raw(140), 2);

    let frame = |ticks| Clock::from_ticks(ticks).npc_idle_frame(true);
    assert_eq!(frame(0), 0);
    assert_eq!(frame(20), 0); // idle_frame 1
    assert_eq!(frame(40), 1); // 2
    assert_eq!(frame(60), 1); // 3
    assert_eq!(frame(80), 1); // 255
    assert_eq!(frame(100), 0); // 0
    assert_eq!(frame(120), 0); // 1
    assert_eq!(frame(140), 1); // 2
    assert_eq!(
        Clock::from_ticks(40).npc_idle_frame(false),
        0,
        "non-idle graphics stay on frame 0"
    );
    assert_eq!(Clock::from_ticks(40).npc_idle_raw_frame(false), 0);
}

#[test]
fn clock_actor_action_steps_are_four_passes_and_then_none() {
    // Started at tick 0: first Animate pass at tick 20 -> step 0, tick 100
    // (fifth pass) ends the action.
    let frames: Vec<Option<u8>> = [0, 19, 20, 40, 60, 80, 100, 120]
        .into_iter()
        .map(|ticks| Clock::from_ticks(ticks).player_walk_frame(0))
        .collect();
    assert_eq!(
        frames,
        vec![None, None, Some(0), Some(1), Some(2), Some(3), None, None]
    );

    for ticks in [20, 40, 60, 80, 100] {
        let clock = Clock::from_ticks(ticks);
        assert_eq!(clock.npc_walk_frame(0), clock.player_walk_frame(0));
        assert_eq!(clock.npc_attack_frame(0), clock.player_attack_frame(0));
        assert_eq!(clock.player_cast_frame(0), clock.player_walk_frame(0));
        assert_eq!(clock.player_jump_frame(0), clock.player_walk_frame(0));
    }
    assert_eq!(Clock::from_ticks(20).npc_alt_attack_frame(0), Some(0));
    assert_eq!(Clock::from_ticks(40).npc_alt_attack_frame(0), Some(1));
    assert_eq!(Clock::from_ticks(60).npc_alt_attack_frame(0), Some(2));
    assert_eq!(Clock::from_ticks(80).npc_alt_attack_frame(0), Some(3));
    assert_eq!(Clock::from_ticks(100).npc_alt_attack_frame(0), None);

    // A start inside a 20-tick interval is picked up by the next pass.
    let clock = Clock::from_ticks(39);
    assert_eq!(clock.passes_since(15), 1);
    assert_eq!(clock.npc_walk_frame(15), Some(0));
    assert_eq!(Clock::from_ticks(40).npc_walk_frame(20), Some(0));
    assert_eq!(Clock::from_ticks(119).npc_walk_frame(20), Some(3));
    assert_eq!(Clock::from_ticks(120).npc_walk_frame(20), None);
}

#[test]
fn clock_spell_effect_timing_matches_effects_spec() {
    // Actor effect F=4, L=2 (effects.md §3.3): renders passes 1..7 as
    // frames 1,2,3,0,1,2,3 and ends on pass 8.
    let actor = |ticks| Clock::from_ticks(ticks).actor_effect_frame(0, 4, 2);
    assert_eq!(actor(0), None);
    assert_eq!(actor(19), None);
    assert_eq!(actor(20), Some(1));
    assert_eq!(actor(40), Some(2));
    assert_eq!(actor(60), Some(3));
    assert_eq!(actor(80), Some(0));
    assert_eq!(actor(100), Some(1));
    assert_eq!(actor(120), Some(2));
    assert_eq!(actor(140), Some(3));
    assert_eq!(actor(160), None);

    // Actor effect F=4, L=1: frames 1,2,3 for three ticks, ends on the 4th.
    let one_loop = |ticks| Clock::from_ticks(ticks).actor_effect_frame(0, 4, 1);
    assert_eq!(one_loop(20), Some(1));
    assert_eq!(one_loop(40), Some(2));
    assert_eq!(one_loop(60), Some(3));
    assert_eq!(one_loop(80), None);

    // Map effect F=4, L=2: frame 0 is drawable before the first animate, then
    // passes 1..7 draw 1,2,3,0,1,2,3 and the 8th pass finishes it.
    let map = |ticks| Clock::from_ticks(ticks).map_effect_frame(0, 4, 2);
    assert_eq!(map(0), Some(0));
    assert_eq!(map(19), Some(0));
    assert_eq!(map(20), Some(1));
    assert_eq!(map(40), Some(2));
    assert_eq!(map(60), Some(3));
    assert_eq!(map(80), Some(0));
    assert_eq!(map(100), Some(1));
    assert_eq!(map(120), Some(2));
    assert_eq!(map(140), Some(3));
    assert_eq!(map(160), None);

    // MagicMapper table spot checks: Heal (id 9) is 5 frames, 1 loop;
    // MagicWhirl (id 30) is 15 frames, 1 loop; ids > 33 are unsupported.
    let heal = crate::effect_timing(9).expect("Heal timing");
    assert_eq!((heal.frames, heal.loops), (5, 1));
    let whirl = crate::effect_timing(30).expect("MagicWhirl timing");
    assert_eq!((whirl.frames, whirl.loops), (15, 1));
    assert_eq!(crate::effect_timing(34), None);
    // Heal actor effect (F=5, L=1): frames 1,2,3,4 then ends.
    assert_eq!(
        Clock::from_ticks(20).actor_spell_effect_frame(0, 9),
        Some(1)
    );
    assert_eq!(
        Clock::from_ticks(80).actor_spell_effect_frame(0, 9),
        Some(4)
    );
    assert_eq!(Clock::from_ticks(100).actor_spell_effect_frame(0, 9), None);
}

#[test]
fn synthetic_scene_golden() {
    let mut bitmaps = MemoryBitmapSource::new();
    bitmaps.insert(
        key(1, 1),
        bitmap(
            4,
            4,
            &[
                [0, 0, 0, 255],
                [220, 60, 40, 255],
                [0, 0, 0, 255],
                [220, 60, 40, 255],
                [30, 200, 90, 255],
                [0, 0, 0, 255],
                [250, 240, 200, 255],
                [0, 0, 0, 255],
                [0, 0, 0, 255],
                [40, 120, 230, 255],
                [0, 0, 0, 255],
                [230, 40, 200, 255],
                [200, 200, 200, 255],
                [0, 0, 0, 255],
                [80, 80, 80, 255],
                [0, 0, 0, 255],
            ],
        ),
    );
    bitmaps.insert(key(1, 2), solid(6, 6, [180, 90, 30, 255]));
    bitmaps.insert(key(1, 3), solid(5, 5, [20, 220, 230, 255]));

    let scene = Scene {
        sprites: vec![
            Sprite {
                src: key(1, 2),
                src_rect: Some(IRect::new(1, 1, 4, 4)),
                dst: (6, 4),
                flip_x: false,
                blend: Blend::Alpha(48),
            },
            Sprite {
                src: key(1, 3),
                src_rect: None,
                dst: (15, 8),
                flip_x: true,
                blend: Blend::Half,
            },
            Sprite {
                src: key(1, 1),
                src_rect: None,
                dst: (2, 9),
                flip_x: false,
                blend: Blend::Keyed,
            },
        ],
        lines: Vec::new(),
        clear: Some(CLIENT_CLEAR),
    };
    let image = rasterise(&scene, &bitmaps, 32, 20, Camera::identity());
    assert_golden("raster_synthetic", &image);
}

#[test]
fn project_bitmap_source_rasterises_real_test_data() {
    let Some(root) = eostudio_testdata::path() else {
        eprintln!("skipping project bitmap test: EOSTUDIO_TESTDATA/testdata is missing");
        return;
    };
    let server = root.join("server");
    let gfx_file = root.join("client/gfx/gfx021.egf");
    if !server.is_dir() || !gfx_file.is_file() {
        eprintln!("skipping project bitmap test: test data is incomplete");
        return;
    }

    let temp = TempDir::new("render-project");
    let mut project =
        Project::from_preset("0.0.28", "R1a test", "0.0.28").expect("create preset project");
    let vanilla_files = read_files(&server);
    vanilla::import(&vanilla_files, &mut project).expect("import vanilla server test data");
    let client_files = vec![ClientFile {
        path: "gfx/gfx021.egf".to_owned(),
        bytes: std::fs::read(&gfx_file).expect("read gfx021 test data"),
    }];
    client::import(&client_files, &mut project).expect("import client gfx021 test data");

    let temp_root = temp.path.to_string_lossy().into_owned();
    let native = NativeFs;
    project
        .save(&native, &temp_root)
        .expect("save temp test project");
    let loaded = Project::load(&native, &temp_root).expect("load temp test project");
    let fs: Arc<dyn Fs> = Arc::new(native);
    let source = ProjectBitmapSource::new(loaded, fs, temp_root);
    assert_eq!(source.project().gfx_file_names(), vec!["gfx021"]);

    let mut chosen = None;
    for id in source.project().gfx_ids("gfx021") {
        let r = BitmapRef { gfx: 21, id };
        let Some(size) = source.size(r) else {
            continue;
        };
        let Some(image) = source.pixels(r) else {
            continue;
        };
        assert_eq!((image.width, image.height), size);
        let non_black = image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] != 0 || p[1] != 0 || p[2] != 0);
        if non_black {
            let again = source.pixels(r).expect("cached bitmap");
            assert!(
                Arc::ptr_eq(&image, &again),
                "ProjectBitmapSource caches decoded bitmaps"
            );
            chosen = Some((r, image));
            break;
        }
    }
    let Some((bitmap_ref, pixels)) = chosen else {
        eprintln!("skipping project bitmap test: gfx021 has no non-black bitmap");
        return;
    };

    let scene = Scene {
        sprites: vec![Sprite::new(bitmap_ref, (0, 0))],
        lines: Vec::new(),
        clear: Some(CLIENT_CLEAR),
    };
    let (image, stats) = rasterise_with_stats(
        &scene,
        &source,
        pixels.width,
        pixels.height,
        Camera::identity(),
    );
    assert_eq!(stats.sprites_drawn, 1);
    assert_eq!(stats.sprites_skipped, 0);
    let mut saw_drawn = false;
    for index in 0..(pixels.width as usize * pixels.height as usize) {
        let at = index * 4;
        let src = &pixels.pixels[at..at + 3];
        let out = &image.pixels[at..at + 3];
        if src == [0, 0, 0] {
            assert_eq!(out, &CLIENT_CLEAR);
        } else {
            assert_eq!(out, src);
            saw_drawn = true;
        }
    }
    assert!(saw_drawn, "real bitmap should contain visible pixels");
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_benchmark_2000_sprites_into_640x480() {
    let bmp = key(1, 1);
    let mut pixels = vec![0u8; 64 * 32 * 4];
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        pixel.copy_from_slice(&[
            (index % 251) as u8,
            ((index * 3) % 241) as u8,
            ((index * 7) % 239) as u8,
            255,
        ]);
    }
    let mut bitmaps = MemoryBitmapSource::new();
    bitmaps.insert(
        bmp,
        Rgba8 {
            width: 64,
            height: 32,
            pixels,
        },
    );
    let mut scene = Scene::new();
    for index in 0..2000i32 {
        let x = (index * 7) % 640 - 32;
        let y = (index * 11) % 480 - 16;
        scene.sprites.push(Sprite {
            src: bmp,
            src_rect: None,
            dst: (x, y),
            flip_x: index % 2 == 0,
            blend: match index % 3 {
                0 => Blend::Keyed,
                1 => Blend::Alpha(48),
                _ => Blend::Half,
            },
        });
    }
    // Warm up and measure a few runs.
    let mut best = f64::MAX;
    let mut stats = Default::default();
    for _ in 0..3 {
        let start = Instant::now();
        let (_, run_stats) = rasterise_with_stats(&scene, &bitmaps, 640, 480, Camera::identity());
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
        best = best.min(elapsed_ms);
        stats = run_stats;
    }
    assert_eq!(stats.sprites_drawn, 2000);
    assert_eq!(stats.sprites_skipped, 0);
    eprintln!("2000 64x32 sprites into 640x480: {best:.3} ms (best of 3)");
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let counter = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "eostudio-render-{label}-{}-{counter}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create temp test directory");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn read_files(root: &Path) -> Vec<VanillaFile> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<VanillaFile>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .expect("read test data directory")
            .map(|entry| entry.expect("entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .expect("path under root")
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push(VanillaFile {
                    path: relative,
                    bytes: std::fs::read(&path).expect("read test data file"),
                });
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort_by(|left, right| left.path.cmp(&right.path));
    out
}

#[test]
fn zoom_50_and_25_downscale_with_nearest_sampling() {
    let bmp = key(1, 1);
    let mut bitmaps = MemoryBitmapSource::new();
    let mut pixels = Vec::new();
    for y in 0..4u8 {
        for x in 0..4u8 {
            pixels.push([x * 40 + 10, y * 40 + 20, 30, 255]);
        }
    }
    bitmaps.insert(bmp, bitmap(4, 4, &pixels));
    let scene = Scene {
        sprites: vec![Sprite::new(bmp, (0, 0))],
        lines: Vec::new(),
        clear: Some([0, 0, 0]),
    };
    // 50%: a 4x4 bitmap occupies 2x2 destination pixels; each destination
    // pixel samples the same local coordinate the GPU fragment mapping uses.
    let image = rasterise(&scene, &bitmaps, 2, 2, Camera::with_zoom_percent(0, 0, 50));
    assert_eq!(rgb_at(&image, 0, 0)[..3], [50, 60, 30]);
    assert_eq!(rgb_at(&image, 1, 0)[..3], [130, 60, 30]);
    assert_eq!(rgb_at(&image, 0, 1)[..3], [50, 140, 30]);
    assert_eq!(rgb_at(&image, 1, 1)[..3], [130, 140, 30]);

    // 25%: the same 4x4 bitmap is one destination pixel; the nearest-sample
    // coordinate at the pixel centre is 2.0, which floors to source (2, 2).
    let image = rasterise(&scene, &bitmaps, 1, 1, Camera::with_zoom_percent(0, 0, 25));
    assert_eq!(rgb_at(&image, 0, 0)[..3], [90, 100, 30]);
}

#[test]
fn scene_lines_draw_after_sprites_in_the_requested_colour() {
    let bmp = key(1, 1);
    let mut bitmaps = MemoryBitmapSource::new();
    bitmaps.insert(bmp, solid(4, 1, [200, 0, 0, 255]));
    let scene = Scene {
        sprites: vec![Sprite::new(bmp, (0, 0))],
        lines: vec![Line::new((0, 0), (3, 0), [0, 200, 0], 255)],
        clear: Some([0, 0, 0]),
    };
    let image = rasterise(&scene, &bitmaps, 4, 1, Camera::identity());
    for x in 0..4 {
        assert_eq!(rgb_at(&image, x, 0), [0, 200, 0, 255]);
    }
}
