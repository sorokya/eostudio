//! Unit and real-data tests for the map scene builder (M4 R2).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use eostudio_core::map_model::{
    GraphicRow, GraphicTile, GridRow, GridTile, MapDocument, entity_record, map_height, map_width,
    set_map_name, set_map_size,
};
use eostudio_core::project::{NativeFs, Project};
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Schema, presets};
use eostudio_formats::client::{self, ClientFile};
use eostudio_formats::vanilla::{self, VanillaFile};

use crate::map::{
    CURSOR_FRAME_HEIGHT, CURSOR_FRAME_WIDTH, CURSOR_GFX, CURSOR_RESOURCE, EditorOverlayKind,
    MapHooks, MapRenderOptions, SPEC_MARKER_BASE, WARP_INVALID_MARKER, WarpEntry, WarpGroups,
    cursor_frame, map_scene, map_view_origin, spec_marker_ref, stack_offset, stack_offsets,
    tile_diamond_contains, tile_to_view, view_to_tile,
};

const LAYER_GROUND: usize = 0;
const LAYER_OBJECTS: usize = 1;
const LAYER_DOWN_WALL: usize = 3;
const LAYER_ROOF: usize = 5;
const LAYER_TOP: usize = 6;
const LAYER_SHADOW: usize = 7;
const LAYER_OVERLAY2: usize = 8;

fn schema() -> &'static Schema {
    static SCHEMA: OnceLock<Schema> = OnceLock::new();
    SCHEMA.get_or_init(|| presets::load_table("0.3.x", "maps").expect("built-in maps schema"))
}

fn layer_key(index: usize) -> String {
    schema().map.as_ref().expect("map schema").graphic_layers[index]
        .key
        .clone()
}
use crate::testing::{MemoryBitmapSource, ProjectBitmapSource, assert_local_golden, perf_budget};
use crate::types::{BitmapRef, BitmapSource, Blend, Camera, IRect, Rgba8, Scene, Sprite};
use crate::{Clock, rasterise};

fn solid(w: u32, h: u32, color: [u8; 4]) -> Rgba8 {
    Rgba8::filled(w, h, color)
}

fn empty_map(width: i32, height: i32, fill_tile: i32) -> MapDocument {
    let schema = schema();
    let mut document = MapDocument::empty(schema);
    set_map_name(&mut document, schema, "test");
    set_map_size(&mut document, schema, width, height);
    document
        .header
        .insert("fill_tile".into(), Value::Int(i64::from(fill_tile)));
    document
        .header
        .insert("can_scroll".into(), Value::Bool(false));
    document
}

fn set_tiles(map: &mut MapDocument, layer: usize, y: i32, tiles: &[(i32, i32)]) {
    let key = layer_key(layer);
    map.graphic_layers
        .get_mut(&key)
        .expect("graphic layer")
        .rows
        .push(GraphicRow {
            y,
            tiles: tiles
                .iter()
                .map(|&(x, graphic)| GraphicTile { x, graphic })
                .collect(),
        });
}

fn push_entity<'a>(
    map: &'a mut MapDocument,
    layer: &str,
    values: &[(&str, Value)],
) -> &'a mut Record {
    let record = entity_record(schema(), layer, values);
    let records = map.entity_layers.entry(layer.to_owned()).or_default();
    records.push(record);
    records.last_mut().expect("record")
}

fn push_spawn(map: &mut MapDocument, x: i32, y: i32, npc: RefValue) {
    push_entity(
        map,
        "spawns",
        &[
            ("x", Value::Int(i64::from(x))),
            ("y", Value::Int(i64::from(y))),
            ("npc", Value::Ref(npc)),
        ],
    );
}

fn push_item(map: &mut MapDocument, x: i32, y: i32, item: RefValue) {
    push_entity(
        map,
        "chests",
        &[
            ("x", Value::Int(i64::from(x))),
            ("y", Value::Int(i64::from(y))),
            ("item", Value::Ref(item)),
        ],
    );
}

fn push_warp(map: &mut MapDocument, x: i32, y: i32, destination: RefValue) {
    let mut to = Record::new();
    to.insert("map".into(), Value::Ref(destination));
    to.insert("x".into(), Value::Int(0));
    to.insert("y".into(), Value::Int(0));
    push_entity(
        map,
        "warps",
        &[
            ("x", Value::Int(i64::from(x))),
            ("y", Value::Int(i64::from(y))),
            ("to", Value::Struct(to)),
        ],
    );
}

fn push_sign(map: &mut MapDocument, x: i32, y: i32, title: &str, message: &str) {
    let text = format!("{title}{message}");
    push_entity(
        map,
        "signs",
        &[
            ("x", Value::Int(i64::from(x))),
            ("y", Value::Int(i64::from(y))),
            ("string_data", Value::Str(text)),
            (
                "title_length",
                Value::Int(i64::try_from(title.chars().count()).unwrap_or(0)),
            ),
        ],
    );
}

fn push_spec(map: &mut MapDocument, x: i32, y: i32, value: i32) {
    map.grid_layers
        .get_mut("specs")
        .expect("spec layer")
        .rows
        .push(GridRow {
            y,
            tiles: vec![GridTile {
                x,
                value: Value::Int(i64::from(value)),
            }],
        });
}

fn render_scene(
    map: &MapDocument,
    view: IRect,
    clock: &Clock,
    source: &dyn BitmapSource,
    options: &MapRenderOptions,
    hooks: &mut dyn MapHooks,
) -> Scene {
    map_scene(map, schema(), view, clock, source, options, hooks)
}

fn key(gfx: u16, id: u32) -> BitmapRef {
    BitmapRef::new(gfx, id)
}

type HookCall = (&'static str, (i32, i32), (i32, i32));

#[derive(Default)]
struct RecordingHook {
    calls: Vec<HookCall>,
    markers: Vec<(i32, i32)>,
    post_map: bool,
    has_player: Option<(i32, i32)>,
}

impl MapHooks for RecordingHook {
    fn ground_items(&mut self, tile: (i32, i32), anchor: (i32, i32), _scene: &mut Scene) {
        self.calls.push(("items", tile, anchor));
    }

    fn players(&mut self, tile: (i32, i32), anchor: (i32, i32), scene: &mut Scene) {
        self.calls.push(("players", tile, anchor));
        if self.markers.contains(&tile) {
            scene.sprites.push(Sprite::new(key(9, 1), anchor));
        }
    }

    fn npcs(&mut self, tile: (i32, i32), anchor: (i32, i32), _scene: &mut Scene) {
        self.calls.push(("npcs", tile, anchor));
    }

    fn map_effects(&mut self, tile: (i32, i32), anchor: (i32, i32), _scene: &mut Scene) {
        self.calls.push(("effects", tile, anchor));
    }

    fn has_player_at(&self, tile: (i32, i32)) -> bool {
        self.has_player == Some(tile)
    }

    fn post_map(&mut self, _scene: &mut Scene) {
        self.post_map = true;
    }
}

#[test]
fn projection_and_inverse_match_the_worked_example() {
    let map = empty_map(20, 20, 0);
    let center = (10, 10);
    assert_eq!(crate::map::view_scroll_offset(center), (0, -320));
    assert_eq!(tile_to_view(center, (10, 10)), (278, 134));
    assert_eq!(tile_to_view(center, (11, 10)), (310, 150));
    assert_eq!(tile_to_view(center, (10, 11)), (246, 150));
    assert_eq!(map_view_origin(schema(), &map, (10, 10)), (278, 134));
    assert_eq!(map_view_origin(schema(), &map, (11, 10)), (310, 150));

    // Tile centres round-trip through the diamond inverse.
    for y in -3..=23 {
        for x in -3..=23 {
            let origin = tile_to_view(center, (x, y));
            let centre = (origin.0 + 32, origin.1 + 16);
            assert_eq!(view_to_tile(center, centre), (x, y));
            assert!(tile_diamond_contains(center, (x, y), centre));
        }
    }

    // Points just inside the diamonds around the centre map to their own
    // tile; the diamond test agrees with the inverse at the tested pixels.
    for (tile, point) in [
        ((10, 10), (310, 150)),
        ((10, 10), (338, 150)),
        ((10, 10), (310, 136)),
        ((11, 10), (342, 166)),
        ((11, 10), (338, 168)),
        ((10, 11), (278, 166)),
        ((10, 11), (282, 164)),
        ((9, 10), (278, 134)),
        ((9, 10), (274, 136)),
        ((9, 11), (246, 150)),
        ((9, 11), (250, 148)),
    ] {
        assert_eq!(view_to_tile(center, point), tile, "point {point:?}");
        assert!(tile_diamond_contains(center, tile, point));
    }
    let origin = tile_to_view(center, (10, 10));
    let tile_centre = (origin.0 + 32, origin.1 + 16);
    assert!(tile_diamond_contains(center, (10, 10), tile_centre));
    assert!(tile_diamond_contains(
        center,
        (10, 10),
        (origin.0 + 32, origin.1)
    ));
    assert!(!tile_diamond_contains(
        center,
        (10, 10),
        (tile_centre.0, tile_centre.1 + 17)
    ));
    assert!(!tile_diamond_contains(
        center,
        (10, 10),
        (tile_centre.0 + 33, tile_centre.1)
    ));
}

fn worked_example() -> (MapDocument, MemoryBitmapSource) {
    let mut map = empty_map(20, 20, 0);
    set_tiles(&mut map, LAYER_GROUND, 10, &[(10, 1)]);
    set_tiles(&mut map, LAYER_SHADOW, 10, &[(10, 3)]);
    set_tiles(&mut map, LAYER_OBJECTS, 10, &[(10, 2)]);
    set_tiles(&mut map, LAYER_DOWN_WALL, 10, &[(10, 4)]);
    set_tiles(&mut map, 4, 11, &[(10, 5)]);
    set_tiles(&mut map, LAYER_ROOF, 10, &[(10, 6)]);

    let mut source = MemoryBitmapSource::new();
    source.insert(key(3, 101), solid(64, 32, [10, 20, 30, 255]));
    source.insert(key(22, 103), solid(64, 32, [0, 0, 0, 255]));
    source.insert(key(4, 102), solid(32, 64, [40, 50, 60, 255]));
    source.insert(key(6, 104), solid(64, 96, [70, 80, 90, 255]));
    source.insert(key(6, 105), solid(64, 96, [100, 110, 120, 255]));
    source.insert(key(7, 106), solid(64, 64, [130, 140, 150, 255]));
    (map, source)
}

#[test]
fn worked_example_has_exact_sprite_order_and_positions() {
    let (map, source) = worked_example();
    let options = MapRenderOptions::default().with_center(10, 10);
    let mut hooks = RecordingHook::default();
    let scene = render_scene(
        &map,
        IRect::new(0, 0, 620, 300),
        &Clock::from_ticks(0),
        &source,
        &options,
        &mut hooks,
    );
    assert_eq!(scene.clear, Some(crate::CLIENT_CLEAR));
    assert!(hooks.post_map);
    let expected = vec![
        Sprite::new(key(3, 101), (278, 134)),
        Sprite {
            blend: Blend::Alpha(48),
            ..Sprite::new(key(22, 103), (254, 122))
        },
        Sprite::new(key(4, 102), (292, 100)),
        Sprite::new(key(6, 104), (278, 69)),
        Sprite::new(key(6, 105), (278, 85)),
        Sprite::new(key(7, 106), (278, 70)),
    ];
    assert_eq!(scene.sprites, expected);

    // Hooks ran at the exact per-cell order and received the tile origin.
    let cell_calls: Vec<&str> = hooks
        .calls
        .iter()
        .filter(|(_, tile, _)| *tile == (10, 10))
        .map(|(name, _, _)| *name)
        .collect();
    assert_eq!(cell_calls, ["items", "players", "npcs", "effects"]);
    for (_, tile, anchor) in &hooks.calls {
        assert_eq!(*anchor, tile_to_view((10, 10), *tile));
    }
}

#[test]
fn hook_marker_is_ordered_against_walls_behind_and_in_front() {
    let mut map = empty_map(20, 20, 0);
    set_tiles(&mut map, LAYER_GROUND, 10, &[(9, 1), (10, 1)]);
    // Wall at (9,10) is earlier in row order: behind the marker. Wall at
    // (10,10) is drawn after players in the same cell: in front of the marker.
    set_tiles(&mut map, LAYER_DOWN_WALL, 10, &[(9, 4), (10, 4)]);

    let mut source = MemoryBitmapSource::new();
    source.insert(key(3, 101), solid(64, 32, [10, 20, 30, 255]));
    source.insert(key(6, 104), solid(64, 96, [70, 80, 90, 255]));
    source.insert(key(9, 1), solid(8, 8, [255, 0, 0, 255]));

    let options = MapRenderOptions::default().with_center(10, 10);
    let mut hooks = RecordingHook {
        markers: vec![(10, 10)],
        ..RecordingHook::default()
    };
    let scene = render_scene(
        &map,
        IRect::new(0, 0, 620, 300),
        &Clock::from_ticks(0),
        &source,
        &options,
        &mut hooks,
    );
    let pos = |pred: &dyn Fn(&Sprite) -> bool| {
        scene.sprites.iter().position(pred).expect("sprite present")
    };
    let wall_behind = pos(&|s| s.src == key(6, 104) && s.dst == (246, 53));
    let marker = pos(&|s| s.src == key(9, 1));
    let wall_front = pos(&|s| s.src == key(6, 104) && s.dst == (278, 69));
    let ground = pos(&|s| s.src == key(3, 101) && s.dst == (246, 118));
    assert!(ground < wall_behind, "ground before wall");
    assert!(
        wall_behind < marker && marker < wall_front,
        "wall behind {wall_behind} < marker {marker} < wall front {wall_front}"
    );
}

#[test]
fn animated_ground_and_wall_frames_follow_clock_and_thresholds() {
    let mut map = empty_map(0, 0, 0);
    set_tiles(&mut map, LAYER_GROUND, 0, &[(0, 1)]);
    set_tiles(&mut map, LAYER_DOWN_WALL, 0, &[(0, 2)]);
    let mut source = MemoryBitmapSource::new();
    // 256 wide tile: 4 frames of 64x32 (split threshold > 250).
    source.insert(key(3, 101), solid(256, 32, [1, 2, 3, 255]));
    // 128 wide wall: 4 frames of 32x96 (split threshold > 120).
    source.insert(key(6, 102), solid(128, 96, [4, 5, 6, 255]));
    let options = MapRenderOptions::default().with_center(0, 0);
    let mut hooks = RecordingHook::default();
    for (ticks, frame) in [(0, 0), (99, 0), (100, 1), (200, 2), (300, 3), (400, 0)] {
        let scene = render_scene(
            &map,
            IRect::new(0, 0, 620, 300),
            &Clock::from_ticks(ticks),
            &source,
            &options,
            &mut hooks,
        );
        let ground = scene
            .sprites
            .iter()
            .find(|s| s.src == key(3, 101))
            .expect("ground sprite");
        assert_eq!(
            ground.src_rect,
            Some(IRect::new(64 * frame, 0, 64, 32)),
            "ground frame at tick {ticks}"
        );
        let wall = scene
            .sprites
            .iter()
            .find(|s| s.src == key(6, 102))
            .expect("wall sprite");
        assert_eq!(
            wall.src_rect,
            Some(IRect::new(32 * frame, 0, 32, 96)),
            "wall frame at tick {ticks}"
        );
    }

    // Animation off freezes at frame 0 but still crops the first quarter.
    let frozen = options.clone().with_animation(false);
    let scene = render_scene(
        &map,
        IRect::new(0, 0, 620, 300),
        &Clock::from_ticks(200),
        &source,
        &frozen,
        &mut hooks,
    );
    assert_eq!(
        scene
            .sprites
            .iter()
            .find(|s| s.src == key(3, 101))
            .unwrap()
            .src_rect,
        Some(IRect::new(0, 0, 64, 32))
    );
    assert_eq!(
        scene
            .sprites
            .iter()
            .find(|s| s.src == key(6, 102))
            .unwrap()
            .src_rect,
        Some(IRect::new(0, 0, 32, 96))
    );

    // At the exact thresholds the client marks the sheet animated but draws
    // the whole sheet (Gfx_tile.cpp:37,69-70; Gfx_wall.cpp:37,69-70).
    let mut edge_map = empty_map(0, 0, 0);
    set_tiles(&mut edge_map, LAYER_GROUND, 0, &[(0, 1)]);
    set_tiles(&mut edge_map, LAYER_DOWN_WALL, 0, &[(0, 2)]);
    let mut edge_source = MemoryBitmapSource::new();
    edge_source.insert(key(3, 101), solid(250, 32, [1, 2, 3, 255]));
    edge_source.insert(key(6, 102), solid(120, 96, [4, 5, 6, 255]));
    let scene = render_scene(
        &edge_map,
        IRect::new(0, 0, 620, 300),
        &Clock::from_ticks(200),
        &edge_source,
        &options,
        &mut hooks,
    );
    assert!(
        scene
            .sprites
            .iter()
            .find(|s| s.src == key(3, 101))
            .unwrap()
            .src_rect
            .is_none()
    );
    assert!(
        scene
            .sprites
            .iter()
            .find(|s| s.src == key(6, 102))
            .unwrap()
            .src_rect
            .is_none()
    );
}

#[test]
fn fill_tile_prefill_and_explicit_ground_zero_hole() {
    let mut map = empty_map(2, 0, 7);
    // Explicit ground zero overwrites the fill tile and shows the clear colour.
    set_tiles(&mut map, LAYER_GROUND, 0, &[(0, 0)]);
    let mut source = MemoryBitmapSource::new();
    source.insert(key(3, 107), solid(64, 32, [200, 0, 0, 255]));
    let options = MapRenderOptions::default().with_center(0, 0);
    let mut hooks = RecordingHook::default();
    let scene = render_scene(
        &map,
        IRect::new(0, 0, 620, 300),
        &Clock::from_ticks(0),
        &source,
        &options,
        &mut hooks,
    );
    let ground: Vec<_> = scene
        .sprites
        .iter()
        .filter(|s| s.src == key(3, 107))
        .collect();
    assert_eq!(ground.len(), 2, "tiles (1,0) and (2,0) inherit fill 7");
    assert!(ground.iter().all(|s| s.dst != (278, 134)));
    assert!(ground.iter().any(|s| s.dst == tile_to_view((0, 0), (1, 0))));
    assert!(ground.iter().any(|s| s.dst == tile_to_view((0, 0), (2, 0))));
    let image = rasterise(&scene, &source, 620, 300, crate::types::Camera::identity());
    assert_eq!(
        image.pixel(300, 140).expect("hole pixel")[..3],
        crate::CLIENT_CLEAR,
        "explicit ground 0 draws the map background, not the fill tile"
    );
}

#[test]
fn real_map_explicit_ground_zero_renders_background() {
    let Some(root) = eostudio_testdata::path() else {
        eprintln!("skipping real map ground-zero test: testdata is missing");
        return;
    };
    let server = root.join("server");
    let client = root.join("client");
    if !server.is_dir() || !client.join("gfx/gfx003.egf").is_file() {
        eprintln!("skipping real map ground-zero test: test data is incomplete");
        return;
    }
    let temp = TempDir::new("real-ground-zero");
    let project_dir = temp.path.join("project");
    std::fs::create_dir_all(&project_dir).expect("create temp project directory");
    let project = import_map_project(&server, &client, &project_dir);
    let root_text = project_dir.to_string_lossy().into_owned();
    let source = ProjectBitmapSource::new(project, Arc::new(NativeFs), root_text);
    let schema = schema();
    let ground = schema
        .map
        .as_ref()
        .expect("map schema")
        .graphic_layers
        .iter()
        .find(|layer| layer.key == "ground")
        .expect("ground layer");
    let mut chosen: Option<(eostudio_core::keys::Key, (i32, i32))> = None;
    for (map_key, map) in &source.project().map_documents {
        let fill = eostudio_core::map_model::layer_fill_tile(map, ground);
        if fill < 1
            || source
                .size(key(3, (fill + ground.resource_offset) as u32))
                .is_none()
        {
            continue;
        }
        let Some(layer) = map.graphic_layers.get("ground") else {
            continue;
        };
        'rows: for row in &layer.rows {
            for tile in &row.tiles {
                if tile.graphic == 0 {
                    chosen = Some((map_key.clone(), (tile.x, row.y)));
                    break 'rows;
                }
            }
        }
        if chosen.is_some() {
            break;
        }
    }
    let Some((map_key, tile)) = chosen else {
        eprintln!("skipping real map ground-zero test: no map has an explicit 0 ground tile");
        return;
    };
    let map = source
        .project()
        .map_documents
        .get(&map_key)
        .expect("chosen map");
    let mut options = MapRenderOptions::default()
        .with_center(tile.0, tile.1)
        .with_editor_overlays(false)
        .with_specs(false)
        .with_animation(false);
    let layer_count = schema
        .map
        .as_ref()
        .expect("map schema")
        .graphic_layers
        .len();
    for index in 1..layer_count {
        options = options.with_layer(index, false);
    }
    let mut hooks = RecordingHook::default();
    let scene = render_scene(
        map,
        IRect::new(0, 0, 620, 300),
        &Clock::from_ticks(0),
        &source,
        &options,
        &mut hooks,
    );
    let image = rasterise(&scene, &source, 620, 300, Camera::identity());
    assert_eq!(
        image.pixel(310, 150).expect("center pixel")[..3],
        crate::CLIENT_CLEAR,
        "real map {map_key} explicit ground 0 at {tile:?} renders background"
    );
}

#[test]
fn layer_toggles_editor_overlays_and_object_spec_hiding() {
    let mut map = empty_map(4, 4, 0);
    set_tiles(&mut map, LAYER_GROUND, 0, &[(0, 1)]);
    set_tiles(&mut map, LAYER_SHADOW, 0, &[(0, 3)]);
    set_tiles(&mut map, LAYER_OBJECTS, 0, &[(0, 2)]);
    set_tiles(&mut map, LAYER_TOP, 0, &[(0, 2)]);
    set_tiles(&mut map, LAYER_ROOF, 0, &[(0, 2)]);
    set_tiles(&mut map, LAYER_OVERLAY2, 0, &[(0, 2)]);
    // Stored spec 9 (chest) at (0, 0); the object layer was loaded after the
    // spec rows in the client, so it is not suppressed.
    push_spec(&mut map, 0, 0, 9);
    push_warp(&mut map, 2, 1, RefValue::None);
    push_sign(&mut map, 1, 1, "t", "m");
    push_item(&mut map, 2, 2, RefValue::None);
    push_spawn(&mut map, 3, 3, RefValue::None);

    let mut source = MemoryBitmapSource::new();
    source.insert(key(3, 101), solid(64, 32, [1, 1, 1, 255]));
    source.insert(key(22, 103), solid(64, 32, [2, 2, 2, 255]));
    source.insert(key(4, 102), solid(32, 32, [3, 3, 3, 255]));
    source.insert(key(5, 102), solid(32, 32, [4, 4, 4, 255]));
    source.insert(key(7, 102), solid(32, 32, [5, 5, 5, 255]));
    let mut hooks = RecordingHook::default();
    let view = IRect::new(0, 0, 1000, 1000);

    let scene = render_scene(
        &map,
        view,
        &Clock::from_ticks(0),
        &source,
        &MapRenderOptions::default()
            .with_center(0, 0)
            .with_layer(LAYER_SHADOW, false)
            .with_layer(LAYER_OBJECTS, false)
            .with_layer(LAYER_ROOF, false)
            .with_editor_overlays(true)
            .with_warp_groups(Some(Arc::new(WarpGroups::compute(
                "test",
                &[WarpEntry {
                    source_tile: Some((2, 1)),
                    dest_map: None,
                    dest_tile: (0, 0),
                    valid_destination: false,
                }],
            )))),
        &mut hooks,
    );
    assert!(!scene.sprites.iter().any(|s| s.src == key(22, 103)));
    assert!(!scene.sprites.iter().any(|s| s.src == key(7, 102)));
    // Spec 9 clears objects; layer 1 is also disabled explicitly here.
    assert!(!scene.sprites.iter().any(|s| s.src == key(4, 102)));
    // Top layer 6 and overlay2 layer 8 use the other layer's bitmaps.
    assert!(scene.sprites.iter().any(|s| s.src == key(3, 101)));
    assert_eq!(
        scene
            .sprites
            .iter()
            .filter(|s| s.src == key(5, 102))
            .count(),
        1
    );
    let centered = |tile: (i32, i32)| {
        let origin = tile_to_view((0, 0), tile);
        (origin.0 + 16, origin.1 + 8)
    };
    let marker_positions: Vec<_> = scene
        .sprites
        .iter()
        .filter(|s| s.src.gfx == crate::map::EDITOR_MARKER_GFX)
        .map(|s| (s.src.id, s.dst))
        .collect();
    assert_eq!(
        marker_positions,
        vec![
            (EditorOverlayKind::Sign.marker_id(), centered((1, 1))),
            (WARP_INVALID_MARKER, centered((2, 1))),
        ],
        "only warp/sign synthetic markers remain; they center on their tiles"
    );
    assert!(scene.lines.is_empty(), "no marker connector lines");
    let last_client = scene
        .sprites
        .iter()
        .rposition(|s| s.src.gfx != crate::map::EDITOR_MARKER_GFX)
        .unwrap_or(0);
    let first_marker = scene
        .sprites
        .iter()
        .position(|s| s.src.gfx == crate::map::EDITOR_MARKER_GFX)
        .expect("marker present");
    assert!(
        last_client < first_marker,
        "editor markers stay after the client layers"
    );
}

#[test]
fn chest_spec_renders_its_object_layer_art_and_editor_marker() {
    let mut map = empty_map(0, 0, 0);
    set_tiles(&mut map, LAYER_OBJECTS, 0, &[(0, 2)]);
    push_spec(&mut map, 0, 0, 9);
    let mut source = MemoryBitmapSource::new();
    source.insert(key(4, 102), solid(32, 32, [3, 3, 3, 255]));
    let options = MapRenderOptions::default()
        .with_center(0, 0)
        .with_editor_overlays(true);
    let mut hooks = RecordingHook::default();
    let scene = render_scene(
        &map,
        IRect::new(0, 0, 620, 300),
        &Clock::from_ticks(0),
        &source,
        &options,
        &mut hooks,
    );
    // The client loads spec rows before the object layer, so chest art in
    // layer 1 is drawn (gfx004 resource g + 100 at the object anchor).
    assert!(
        scene
            .sprites
            .iter()
            .any(|sprite| { sprite.src == key(4, 102) && sprite.dst == (292, 132) })
    );
    // The chest spec no longer draws a synthetic item marker; item spawn
    // markers come from the real item ground graphic on item-spawn records.
    assert!(
        scene
            .sprites
            .iter()
            .all(|sprite| sprite.src.gfx != crate::map::EDITOR_MARKER_GFX)
    );
}

#[test]
fn stack_offsets_fan_entries_tightly_around_the_tile_centre() {
    for count in 1..=crate::map::GROUP_VISIBLE_LIMIT {
        let offsets = stack_offsets(count);
        assert_eq!(offsets.len(), count);
        let unique: std::collections::HashSet<_> = offsets.iter().copied().collect();
        assert_eq!(unique.len(), count, "count {count} has unique fan offsets");
        for (index, &offset) in offsets.iter().enumerate() {
            assert_eq!(stack_offset(index, count), offset);
            let radius_sq = i64::from(offset.0).pow(2) + i64::from(offset.1).pow(2);
            assert!(
                radius_sq <= 52 * 52,
                "count {count} offset too far: {offset:?}"
            );
            if count > 1 {
                assert_ne!(offset, (0, 0), "count {count} fans off the tile center");
            }
        }
    }
}

#[test]
fn entity_stack_entries_do_not_emit_synthetic_markers_or_connector_lines() {
    use eostudio_core::keys::Key;

    let mut map = empty_map(5, 5, 0);
    let spawn_ref = RefValue::Key(Key::new("guard").expect("key"));
    let item_ref = RefValue::Key(Key::new("sword").expect("key"));
    let stack_tile = (2, 1);
    for _ in 0..3 {
        push_spawn(&mut map, stack_tile.0, stack_tile.1, spawn_ref.clone());
    }
    push_spawn(&mut map, 1, 2, spawn_ref);
    let item_tile = (3, 1);
    for _ in 0..2 {
        push_item(&mut map, item_tile.0, item_tile.1, item_ref.clone());
    }
    let source = MemoryBitmapSource::new();
    let options = MapRenderOptions::default()
        .with_center(0, 0)
        .with_editor_overlays(true);
    let mut hooks = RecordingHook::default();
    let scene = render_scene(
        &map,
        IRect::new(0, 0, 1000, 1000),
        &Clock::from_ticks(0),
        &source,
        &options,
        &mut hooks,
    );
    assert!(
        scene
            .sprites
            .iter()
            .all(|sprite| sprite.src.gfx != crate::map::EDITOR_MARKER_GFX),
        "NPC/item spawn markers are fitted entity graphics, not synthetic diamonds"
    );
    assert!(scene.lines.is_empty(), "no connector lines are drawn");
}

#[test]
fn specs_layer_produces_a_marker_for_each_spec_kind_present() {
    let mut map = empty_map(40, 0, 0);
    let kinds = [0i32, 1, 7, 8, 9, 16, 17, 18, 20, 28, 29, 30, 32, 33, 34, 36];
    let tiles: Vec<_> = kinds
        .iter()
        .map(|&value| GridTile {
            x: value,
            value: Value::Int(i64::from(value)),
        })
        .collect();
    map.grid_layers
        .get_mut("specs")
        .expect("spec layer")
        .rows
        .push(GridRow { y: 0, tiles });
    let source = MemoryBitmapSource::new();
    let options = MapRenderOptions::default()
        .with_center(0, 0)
        .with_specs(true)
        .with_editor_overlays(false);
    let mut hooks = RecordingHook::default();
    let view = IRect::new(0, -400, 2400, 1600);
    let scene = render_scene(
        &map,
        view,
        &Clock::from_ticks(0),
        &source,
        &options,
        &mut hooks,
    );
    let spec_sprites: Vec<_> = scene
        .sprites
        .iter()
        .filter(|sprite| {
            sprite.src.gfx == crate::map::EDITOR_MARKER_GFX
                && (SPEC_MARKER_BASE..SPEC_MARKER_BASE + 256).contains(&sprite.src.id)
        })
        .collect();
    for value in kinds {
        let reference = spec_marker_ref(value);
        let matching: Vec<_> = spec_sprites
            .iter()
            .filter(|sprite| sprite.src == reference)
            .collect();
        assert_eq!(matching.len(), 1, "spec {value} has one marker sprite");
        assert_eq!(matching[0].dst, tile_to_view((0, 0), (value, 0)));
        assert!(matches!(matching[0].blend, Blend::Alpha(_)));
    }
    // Turning the layer off leaves no spec markers.
    let off = MapRenderOptions::default()
        .with_center(0, 0)
        .with_specs(false)
        .with_editor_overlays(false);
    let scene = render_scene(&map, view, &Clock::from_ticks(0), &source, &off, &mut hooks);
    assert!(
        scene
            .sprites
            .iter()
            .all(|sprite| sprite.src.gfx != crate::map::EDITOR_MARKER_GFX)
    );
}

#[test]
fn client_cursor_uses_gfx002_resource_124_and_frame_rects() {
    let mut map = empty_map(2, 0, 0);
    set_tiles(&mut map, LAYER_GROUND, 0, &[(0, 1), (1, 1), (2, 1)]);
    push_spec(&mut map, 1, 0, 1);
    push_spawn(&mut map, 1, 0, RefValue::None);
    push_item(&mut map, 2, 0, RefValue::None);
    assert_eq!(cursor_frame(&map, schema(), (0, 0)), 0);
    assert_eq!(cursor_frame(&map, schema(), (1, 0)), 1);
    assert_eq!(cursor_frame(&map, schema(), (2, 0)), 2);
    let source = MemoryBitmapSource::new();
    let clock = Clock::from_ticks(0);
    for (tile, frame) in [((0, 0), 0i32), ((1, 0), 1), ((2, 0), 2)] {
        let options = MapRenderOptions::default()
            .with_center(0, 0)
            .with_editor_overlays(false)
            .with_specs(false)
            .with_cursor(Some(tile));
        let mut hooks = RecordingHook::default();
        let scene = render_scene(
            &map,
            IRect::new(0, 0, 620, 300),
            &clock,
            &source,
            &options,
            &mut hooks,
        );
        let cursor = scene
            .sprites
            .iter()
            .find(|sprite| sprite.src == key(CURSOR_GFX, CURSOR_RESOURCE))
            .expect("cursor sprite present");
        assert_eq!(
            cursor.src_rect,
            Some(IRect::new(
                CURSOR_FRAME_WIDTH * frame,
                0,
                CURSOR_FRAME_WIDTH,
                CURSOR_FRAME_HEIGHT
            ))
        );
        assert_eq!(cursor.dst, tile_to_view((0, 0), tile));
    }
}

#[test]
fn iso_grid_lines_follow_every_tile_diamond_edge() {
    let mut map = empty_map(2, 0, 0);
    set_tiles(&mut map, LAYER_GROUND, 0, &[(0, 0)]);
    let source = MemoryBitmapSource::new();
    let options = MapRenderOptions::default()
        .with_center(0, 0)
        .with_iso_grid(true)
        .with_editor_overlays(false);
    let mut hooks = RecordingHook::default();
    let scene = render_scene(
        &map,
        IRect::new(200, 100, 200, 100),
        &Clock::from_ticks(0),
        &source,
        &options,
        &mut hooks,
    );
    assert!(!scene.lines.is_empty(), "iso grid produces overlay lines");
    assert!(
        scene
            .lines
            .iter()
            .all(|line| line.color == [0, 0, 0] && (50..=70).contains(&line.alpha)),
        "iso grid lines are thin dark lines at low alpha"
    );
    let origin = tile_to_view((0, 0), (0, 0));
    let top = (origin.0 + 32, origin.1);
    let left = (origin.0, origin.1 + 16);
    let right = (origin.0 + 64, origin.1 + 16);
    assert!(scene.lines.iter().any(|line| {
        (line.start == top && line.end == left) || (line.start == left && line.end == top)
    }));
    assert!(scene.lines.iter().any(|line| {
        (line.start == top && line.end == right) || (line.start == right && line.end == top)
    }));
}

#[test]
fn view_culling_skips_offscreen_tiles_but_keeps_tall_bitmap_margins() {
    // A tall object anchored below the view can reach into it: the object's
    // bitmap is 64x400, anchored at tile origin + (30 - 32, 30 - 400). Place
    // it at a tile whose origin y is beyond the view but whose bitmap reaches
    // the top rows of the view.
    let mut map = empty_map(40, 40, 0);
    // Tile (26, 26) has origin (278, 326), below the 620x300 view, but its
    // 64x400 object at (276, -44) reaches into the view.
    set_tiles(&mut map, LAYER_OBJECTS, 26, &[(26, 2)]);
    let mut source = MemoryBitmapSource::new();
    source.insert(key(4, 102), solid(64, 400, [3, 3, 3, 255]));
    let options = MapRenderOptions::default().with_center(20, 20);
    let mut hooks = RecordingHook::default();
    let scene = render_scene(
        &map,
        IRect::new(0, 0, 620, 300),
        &Clock::from_ticks(0),
        &source,
        &options,
        &mut hooks,
    );
    assert_eq!(scene.sprites.len(), 1);
    assert_eq!(scene.sprites[0].src, key(4, 102));
    assert_eq!(scene.sprites[0].dst, (276, -44));

    // Only a small set of tiles is visited for a small view on a big map.
    let map_big = empty_map(240, 240, 0);
    let mut small_hooks = RecordingHook::default();
    let _ = render_scene(
        &map_big,
        IRect::new(300, 140, 20, 20),
        &Clock::from_ticks(0),
        &source,
        &MapRenderOptions::default().with_center(120, 120),
        &mut small_hooks,
    );
    assert!(
        small_hooks.calls.len() < 500,
        "visited {} hook calls, expected a small visible window",
        small_hooks.calls.len()
    );
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_map_scene_rasterises_in_release_budget() {
    // Synthetic busy map view: fill tile 64x32 plus objects/shadows on a
    // 25x25 tile area inside a 640x480 view. The release check is on elapsed
    // time; debug builds still exercise the path and print the measurement.
    let mut map = empty_map(60, 60, 1);
    let mut row_tiles = Vec::new();
    for x in 0..=60 {
        row_tiles.push((x, 1));
    }
    for y in 0..=60 {
        set_tiles(&mut map, LAYER_GROUND, y, &row_tiles);
        let mut shadows = Vec::new();
        let mut objects = Vec::new();
        for x in 0..=60 {
            if (x + y) % 3 == 0 {
                shadows.push((x, 3));
            }
            if (x * 7 + y * 5) % 4 == 0 {
                objects.push((x, 2));
            }
        }
        if !shadows.is_empty() {
            set_tiles(&mut map, LAYER_SHADOW, y, &shadows);
        }
        if !objects.is_empty() {
            set_tiles(&mut map, LAYER_OBJECTS, y, &objects);
        }
    }
    let mut source = MemoryBitmapSource::new();
    source.insert(key(3, 101), solid(64, 32, [30, 80, 40, 255]));
    source.insert(key(22, 103), solid(64, 32, [0, 0, 0, 255]));
    source.insert(key(4, 102), solid(32, 64, [120, 90, 50, 255]));
    let options = MapRenderOptions::default().with_center(30, 30);
    let clock = Clock::from_ticks(0);
    let mut hooks = RecordingHook::default();
    let view = IRect::new(0, 0, 640, 480);

    let mut best_build = f64::MAX;
    let mut best_raster = f64::MAX;
    let mut sprites = 0usize;
    for _ in 0..3 {
        let start = Instant::now();
        let scene = render_scene(&map, view, &clock, &source, &options, &mut hooks);
        best_build = best_build.min(start.elapsed().as_secs_f64() * 1000.0);
        sprites = scene.sprites.len();
        let start = Instant::now();
        let _image = rasterise(&scene, &source, 640, 480, Camera::identity());
        best_raster = best_raster.min(start.elapsed().as_secs_f64() * 1000.0);
    }
    eprintln!("perf synthetic map scene: {sprites} sprites, build {best_build:.3} ms");
    assert!(sprites > 0);
    perf_budget("synthetic map scene raster", best_raster, 5.0, true);
}

fn read_test_tree(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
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
                    .expect("path under root")
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push((relative, std::fs::read(&path).expect("read file")));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let counter = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "eostudio-render-map-{label}-{}-{counter}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create temp directory");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn import_map_project(server: &Path, client_dir: &Path, root: &Path) -> Project {
    let server_files: Vec<VanillaFile> = read_test_tree(server)
        .into_iter()
        .map(|(path, bytes)| VanillaFile { path, bytes })
        .collect();
    let mut project = Project::from_preset("0.0.28", "R2 Map Test").expect("create preset project");
    vanilla::import(&server_files, &mut project).expect("import vanilla server data");
    let mut client_files = Vec::new();
    for stem in ["gfx003", "gfx004", "gfx005", "gfx006", "gfx007", "gfx022"] {
        let path = client_dir.join(format!("gfx/{stem}.egf"));
        if path.is_file() {
            client_files.push(ClientFile {
                path: format!("gfx/{stem}.egf"),
                bytes: std::fs::read(&path).expect("read client gfx"),
            });
        }
    }
    client::import(&client_files, &mut project).expect("import client map graphics");
    let root_text = root.to_string_lossy().into_owned();
    project
        .save(&NativeFs, &root_text)
        .expect("save test project");
    Project::load(&NativeFs, &root_text).expect("load test project")
}

fn save_scratch_png(name: &str, image: &Rgba8) {
    let dir = crate::tests::review_dir();
    let png_image = eostudio_egf::bitmap::Rgba8Image {
        width: image.width,
        height: image.height,
        pixels: image.pixels.clone(),
    };
    let bytes = eostudio_egf::png::encode_png(&png_image).expect("encode scratch PNG");
    std::fs::write(dir.join(name), bytes).expect("write scratch PNG");
}

fn run_real_render(
    source: &ProjectBitmapSource,
    key: &str,
    center: Option<(i32, i32)>,
    view: IRect,
    golden_name: &str,
    scratch_name: &str,
) -> (Rgba8, usize, f64, f64) {
    let project = source.project();
    let map = project
        .map_documents
        .get(&eostudio_core::keys::Key::new(key).expect("valid map key"))
        .unwrap_or_else(|| panic!("test data map `{key}` is missing"));
    let options = match center {
        Some((x, y)) => MapRenderOptions::default().with_center(x, y),
        None => MapRenderOptions::default(),
    };
    let clock = Clock::from_ticks(0);
    let mut hooks = RecordingHook::default();
    let start = Instant::now();
    let scene = render_scene(map, view, &clock, source, &options, &mut hooks);
    let build_ms = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    let image = rasterise(
        &scene,
        source,
        view.width as u32,
        view.height as u32,
        Camera::new(view.x, view.y, 1),
    );
    let raster_ms = start.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "map {key}: {} sprites, build {build_ms:.3} ms, raster {raster_ms:.3} ms ({} build)",
        scene.sprites.len(),
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    assert_local_golden(golden_name, &image);
    save_scratch_png(scratch_name, &image);
    (image, scene.sprites.len(), build_ms, raster_ms)
}

#[test]
fn real_maps_render_and_match_local_goldens() {
    let Some(root) = eostudio_testdata::path() else {
        eprintln!("skipping real map renders: EOSTUDIO_TESTDATA/testdata is missing");
        return;
    };
    let server = root.join("server");
    let client = root.join("client");
    if !server.is_dir() || !client.join("gfx/gfx003.egf").is_file() {
        eprintln!("skipping real map renders: test data is incomplete");
        return;
    }
    let temp = TempDir::new("real");
    let project_dir = temp.path.join("project");
    std::fs::create_dir_all(&project_dir).expect("create temp project directory");
    let project = import_map_project(&server, &client, &project_dir);
    let root_text = project_dir.to_string_lossy().into_owned();
    let source = ProjectBitmapSource::new(project, Arc::new(NativeFs), root_text);

    let view = IRect::new(0, 0, 620, 300);
    let map = |key: &str| {
        source
            .project()
            .map_documents
            .get(&eostudio_core::keys::Key::new(key).expect("key"))
            .unwrap_or_else(|| panic!("missing map {key}"))
    };
    let count_layer = |map: &MapDocument, layer: usize| -> usize {
        map.graphic_layers
            .get(&layer_key(layer))
            .map(|layer| layer.rows.iter().map(|row| row.tiles.len()).sum())
            .unwrap_or(0)
    };
    // Identified by scanning the test maps' layer data:
    // - limbo_desert: desert port settlement with clustered houses: 109
    //   down_wall tiles (layer 3), 35 right_wall tiles (layer 4) and 75 roof
    //   tiles (layer 5), plus 125 shadows. Center (13, 6) is the densest
    //   wall/roof cluster and frames two houses with roofs and standing walls;
    //   also used for the full-map render.
    // - west_woodlands: outdoor map with 25 shadow tiles and 88 object tiles
    //   (trees/rocks).
    // - cyclops_cave: cave/dungeon with fill_tile 0, 164 wall tiles and 61
    //   shadows; center (40, 11) frames the cave walls, door and crystal.
    // - meeting_room: animated ground tiles (gfx003 resource 396, width 256)
    //   at (5, 11) and (8, 11), plus 25 roof tiles.
    // - aeven: busy town view centered on a building/wall cluster for the
    //   release scene-build measurement.
    // (Aeven has walls but no layer-5 roof tiles in this test data; the
    // scans above picked limbo_desert for the walls+roofs town render.)
    let town = map("limbo_desert");
    assert!(
        count_layer(town, 3) > 0 && count_layer(town, 4) > 0 && count_layer(town, 5) > 0,
        "limbo_desert has clustered down_wall, right_wall and roof tiles"
    );
    let woodlands = map("west_woodlands");
    assert!(count_layer(woodlands, 7) > 0 && count_layer(woodlands, 1) > 0);
    let cave = map("cyclops_cave");
    assert_eq!(
        eostudio_core::map_model::layer_fill_tile(
            cave,
            &schema().map.as_ref().unwrap().graphic_layers[0]
        ),
        0
    );
    assert!(count_layer(cave, 3) > 0 && count_layer(cave, 4) > 0);
    let meeting = map("meeting_room");
    let has_animated_ground = meeting
        .graphic_layers
        .get(&layer_key(0))
        .map(|layer| {
            layer
                .rows
                .iter()
                .flat_map(|row| row.tiles.iter())
                .filter(|tile| tile.graphic >= 1)
                .any(|tile| {
                    source
                        .size(key(3, (tile.graphic + 100) as u32))
                        .is_some_and(|(w, _)| Clock::tile_is_animated(w))
                })
        })
        .unwrap_or(false);
    assert!(has_animated_ground, "meeting_room has animated ground");

    run_real_render(
        &source,
        "limbo_desert",
        Some((13, 6)),
        view,
        "map_limbo_desert",
        "map-limbo_desert.png",
    );
    run_real_render(
        &source,
        "west_woodlands",
        Some((13, 19)),
        view,
        "map_west_woodlands",
        "map-west_woodlands.png",
    );
    run_real_render(
        &source,
        "cyclops_cave",
        Some((40, 11)),
        view,
        "map_cyclops_cave",
        "map-cyclops_cave.png",
    );
    run_real_render(
        &source,
        "meeting_room",
        Some((7, 10)),
        view,
        "map_meeting_room",
        "map-meeting_room.png",
    );
    let (_, _, build_ms, raster_ms) = run_real_render(
        &source,
        "aeven",
        Some((65, 50)),
        view,
        "map_aeven",
        "map-aeven.png",
    );
    eprintln!("busy map aeven view: build {build_ms:.3} ms, raster {raster_ms:.3} ms");
    {
        let map = map("aeven");
        let options = MapRenderOptions::default().with_center(65, 50);
        let clock = Clock::from_ticks(0);
        let mut hooks = RecordingHook::default();
        let start = Instant::now();
        let warm_scene = render_scene(map, view, &clock, &source, &options, &mut hooks);
        let warm_ms = start.elapsed().as_secs_f64() * 1000.0;
        let start = Instant::now();
        let warm_image = rasterise(&warm_scene, &source, 620, 300, Camera::identity());
        let warm_raster_ms = start.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "busy map aeven warm cache: {} sprites, build {warm_ms:.3} ms, raster {warm_raster_ms:.3} ms",
            warm_scene.sprites.len()
        );
        let _ = warm_image;
    }

    // Whole-map render of the town: compute a view-space rect covering every
    // tile origin plus generous margins for tall walls/roofs and shadows.
    let town_width = map_width(town, schema());
    let town_height = map_height(town, schema());
    let center = (town_width.max(0) / 2, town_height.max(0) / 2);
    let corners = [
        (0, 0),
        (town_width, 0),
        (0, town_height),
        (town_width, town_height),
    ];
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for corner in corners {
        let (x, y) = tile_to_view(center, corner);
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x + crate::map::TILE_WIDTH);
        max_y = max_y.max(y + crate::map::TILE_HEIGHT);
    }
    let left = min_x - 128;
    let top = min_y - 420;
    let right = max_x + 256;
    let bottom = max_y + 192;
    let full_view = IRect::new(left, top, right - left, bottom - top);
    let map_options = MapRenderOptions::default().with_center(center.0, center.1);
    let mut hooks = RecordingHook::default();
    let scene = render_scene(
        town,
        full_view,
        &Clock::from_ticks(0),
        &source,
        &map_options,
        &mut hooks,
    );
    let image = rasterise(
        &scene,
        &source,
        full_view.width as u32,
        full_view.height as u32,
        Camera::new(full_view.x, full_view.y, 1),
    );
    assert_local_golden("map_full_limbo_desert", &image);
    save_scratch_png("map-full-limbo_desert.png", &image);
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_real_maps_render_budget() {
    let Some(root) = eostudio_testdata::path() else {
        eprintln!("skipping perf_real_maps_render_budget: test data is missing");
        return;
    };
    let server = root.join("server");
    let client = root.join("client");
    if !server.is_dir() || !client.join("gfx/gfx003.egf").is_file() {
        eprintln!("skipping perf_real_maps_render_budget: test data is incomplete");
        return;
    }
    let temp = TempDir::new("real-perf");
    let project_dir = temp.path.join("project");
    std::fs::create_dir_all(&project_dir).expect("create temp project directory");
    let project = import_map_project(&server, &client, &project_dir);
    let root_text = project_dir.to_string_lossy().into_owned();
    let source = ProjectBitmapSource::new(project, Arc::new(NativeFs), root_text);
    let view = IRect::new(0, 0, 620, 300);
    let map = source
        .project()
        .map_documents
        .get(&eostudio_core::keys::Key::new("aeven").expect("key"))
        .expect("aeven map");
    let options = MapRenderOptions::default().with_center(65, 50);
    let clock = Clock::from_ticks(0);
    let mut hooks = RecordingHook::default();
    let start = Instant::now();
    let scene = render_scene(map, view, &clock, &source, &options, &mut hooks);
    let build_ms = start.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    let _image = rasterise(&scene, &source, 620, 300, Camera::identity());
    let raster_ms = start.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "perf real map aeven view: {} sprites, build {build_ms:.3} ms",
        scene.sprites.len()
    );
    assert!(!scene.sprites.is_empty(), "aeven view draws sprites");
    perf_budget("real map aeven 620x300 raster", raster_ms, 5.0, true);
}

fn custom_maps_schema() -> Schema {
    let source = presets::preset_sources("0.3.x")
        .into_iter()
        .find(|(table, _)| *table == "maps")
        .map(|(_, source)| source)
        .expect("maps preset");
    let source = source.replacen(
        "[[map.entity_layers]]\nkey = \"doors\"",
        "[[map.entity_layers.fields]]\nname = \"custom_tag\"\ntype = \"int\"\nmin = 0\nmax = 252\ndefault = 0\nlabel = \"Custom tag\"\n\n[[map.entity_layers]]\nkey = \"doors\"",
        1,
    );
    let source = source.replacen(
        "  { field = \"time\", encoding = \"short\" },\n  { field = \"amount\", encoding = \"char\" },",
        "  { field = \"time\", encoding = \"short\" },\n  { field = \"custom_tag\", encoding = \"char\" },\n  { field = \"amount\", encoding = \"char\" },",
        1,
    );
    let source = source.replacen(
        "# Grid layers: the tile-spec grid.",
        "[[map.graphic_layers]]\nkey = \"extra\"\nlabel = \"Extra\"\ngfx = \"gfx901\"\nresource_offset = 50\npass = \"row\"\norder = 70\nanchor = \"top_left\"\noffset_x = 6\noffset_y = 4\nanimation = \"tile\"\nanimation_threshold = 40\nanimation_frames = 2\nicon = \"gfx901:101\"\n\n# Grid layers: the tile-spec grid.",
        1,
    );
    let source = source.replacen(
        "[[layouts.emf.items]]\nlength = \"signs_count\"",
        "[[layouts.emf.items]]\nfield = \"extra\"\nencoding = \"struct\"\nitems = [\n  { length = \"rows_count\", encoding = \"char\" },\n  { field = \"rows\", encoding = \"array\", count = \"rows_count\", items = [\n    { field = \"y\", encoding = \"char\" },\n    { length = \"tiles_count\", encoding = \"char\" },\n    { field = \"tiles\", encoding = \"array\", count = \"tiles_count\", items = [\n      { field = \"x\", encoding = \"char\" },\n      { field = \"graphic\", encoding = \"short\" },\n    ] },\n  ] },\n]\n\n[[layouts.emf.items]]\nlength = \"signs_count\"",
        1,
    );
    let known: Vec<&str> = presets::TABLE_NAMES.to_vec();
    Schema::parse("schema/maps.toml", &source, &known).expect("custom maps schema")
}

#[test]
fn custom_schema_graphic_layer_renders_with_offsets_and_animation() {
    let schema = custom_maps_schema();
    let mut map = MapDocument::empty(&schema);
    set_map_name(&mut map, &schema, "Custom");
    set_map_size(&mut map, &schema, 2, 0);
    map.graphic_layers
        .get_mut("extra")
        .expect("custom layer")
        .rows
        .push(GraphicRow {
            y: 0,
            tiles: vec![GraphicTile { x: 0, graphic: 1 }],
        });
    map.entity_layers
        .get_mut("spawns")
        .expect("spawns")
        .push(entity_record(
            &schema,
            "spawns",
            &[
                ("npc", Value::Ref(RefValue::None)),
                ("x", Value::Int(0)),
                ("y", Value::Int(0)),
                ("custom_tag", Value::Int(42)),
            ],
        ));

    let mut source = MemoryBitmapSource::new();
    source.insert(key(901, 51), solid(128, 32, [255, 0, 255, 255]));
    let options = MapRenderOptions::default()
        .with_center(0, 0)
        .with_animation(true)
        .with_editor_overlays(false);
    let origin = tile_to_view((0, 0), (0, 0));
    for (ticks, frame) in [(0u64, 0i32), (100, 1), (200, 0), (300, 1)] {
        let mut hooks = RecordingHook::default();
        let scene = map_scene(
            &map,
            &schema,
            IRect::new(0, 0, 620, 300),
            &Clock::from_ticks(ticks),
            &source,
            &options,
            &mut hooks,
        );
        let sprite = scene
            .sprites
            .iter()
            .find(|sprite| sprite.src == key(901, 51))
            .expect("custom layer sprite");
        assert_eq!(
            sprite.src_rect,
            Some(IRect::new(64 * frame, 0, 64, 32)),
            "custom layer frame at tick {ticks}"
        );
        assert_eq!(sprite.dst, (origin.0 + 6, origin.1 + 4));
        assert!(
            hooks
                .calls
                .iter()
                .any(|(name, tile, _)| *name == "npcs" && *tile == (0, 0)),
            "custom spawn record still triggers entity hooks"
        );
    }
    let frozen = options.clone().with_animation(false);
    let mut hooks = RecordingHook::default();
    let scene = map_scene(
        &map,
        &schema,
        IRect::new(0, 0, 620, 300),
        &Clock::from_ticks(200),
        &source,
        &frozen,
        &mut hooks,
    );
    assert_eq!(
        scene
            .sprites
            .iter()
            .find(|sprite| sprite.src == key(901, 51))
            .unwrap()
            .src_rect,
        Some(IRect::new(0, 0, 64, 32))
    );

    let text = map.to_toml(&schema);
    let loaded = MapDocument::from_toml(&schema, &text).expect("custom map TOML loads");
    assert_eq!(
        loaded.entity_layers["spawns"][0].get("custom_tag"),
        Some(&Value::Int(42))
    );
    assert_eq!(loaded.graphic_layers["extra"].rows[0].tiles[0].graphic, 1);
    assert!(text.contains("custom_tag = 42"), "{text}");
    assert!(text.contains("[layers.extra]"), "{text}");
    let reparsed = MapDocument::from_toml(&schema, &loaded.to_toml(&schema)).expect("re-serialize");
    assert_eq!(reparsed, loaded);
}

fn warp_entry(
    source: (i32, i32),
    dest_map: Option<&'static str>,
    dest_tile: (i32, i32),
) -> crate::map::WarpEntry<'static> {
    crate::map::WarpEntry {
        source_tile: Some(source),
        dest_map,
        dest_tile,
        valid_destination: dest_map.is_some(),
    }
}

#[test]
fn warp_groups_local_same_landing_joins_even_when_far_apart() {
    let entries = [
        warp_entry((0, 0), Some("home"), (9, 9)),
        warp_entry((20, 20), Some("home"), (9, 9)),
        warp_entry((4, 4), Some("home"), (1, 1)),
    ];
    let groups = crate::map::WarpGroups::compute("home", &entries);
    assert_eq!(groups.groups().len(), 2, "same landing tile is one group");
    let first = groups.group_of(0).expect("group 0");
    let second = groups.group_of(1).expect("group 1");
    let other = groups.group_of(2).expect("group 2");
    assert_eq!(first, second, "same local landing tile groups warps");
    assert_ne!(first, other, "another landing tile is another group");
    assert_eq!(
        groups.groups()[first].landing_tiles,
        vec![(9, 9)],
        "local group landing tile"
    );
    assert_eq!(groups.groups()[first].warps.len(), 2);
    assert_eq!(
        groups.groups_at_landing((9, 9)),
        vec![first],
        "landing lookup finds the local group"
    );
}

#[test]
fn warp_groups_touch_transitively_for_local_doorways() {
    let entries = [
        warp_entry((0, 0), Some("home"), (10, 10)),
        warp_entry((1, 1), Some("home"), (11, 11)),
        warp_entry((2, 2), Some("home"), (12, 12)),
    ];
    let groups = crate::map::WarpGroups::compute("home", &entries);
    assert_eq!(
        groups.groups().len(),
        1,
        "a diagonal touching doorway is one group"
    );
    let group = &groups.groups()[0];
    assert!(group.local);
    assert_eq!(group.warps.len(), 3);
    assert_eq!(group.source_tiles, vec![(0, 0), (1, 1), (2, 2)]);
    assert_eq!(group.landing_tiles, vec![(10, 10), (11, 11), (12, 12)]);
}

#[test]
fn warp_groups_other_map_doorway_needs_touching_tiles_and_landings() {
    let entries = [
        // Doorway of two tiles going to the same other map and touching landings.
        warp_entry((0, 0), Some("cave"), (4, 4)),
        warp_entry((1, 0), Some("cave"), (5, 4)),
        // Another separate door to the same other map and landing tile.
        warp_entry((8, 8), Some("cave"), (4, 4)),
        // Touching source tiles but far-apart landings are not one doorway.
        warp_entry((20, 0), Some("cave"), (1, 1)),
        warp_entry((21, 0), Some("cave"), (9, 9)),
        // Same landing tile but touching? not here: far away is separate.
    ];
    let groups = crate::map::WarpGroups::compute("home", &entries);
    let g = |index: usize| groups.group_of(index).expect("group");
    assert_eq!(
        g(0),
        g(1),
        "touching doorway tiles with touching landings group"
    );
    assert_ne!(g(0), g(2), "a separate door stays a separate group");
    assert_ne!(
        g(3),
        g(4),
        "touching sources with distant landings stay apart"
    );
    assert_eq!(groups.groups().len(), 4);
    assert!(
        groups.groups_at_landing((4, 4)).is_empty(),
        "other-map landings are not local landings on this map"
    );
}

#[test]
fn warp_groups_ignore_invalid_destinations_and_support_stacks() {
    let entries = [
        crate::map::WarpEntry {
            source_tile: Some((1, 1)),
            dest_map: Some("missing"),
            dest_tile: (0, 0),
            valid_destination: false,
        },
        warp_entry((1, 1), Some("other"), (2, 2)),
        warp_entry((1, 1), Some("other"), (2, 2)),
        warp_entry((1, 1), Some("home"), (3, 3)),
    ];
    let groups = crate::map::WarpGroups::compute("home", &entries);
    assert!(
        groups.group_of(0).is_none(),
        "invalid destination has no group"
    );
    assert_eq!(
        groups.group_of(1),
        groups.group_of(2),
        "two warps stacked on one tile with the same destination share a group"
    );
    assert_ne!(groups.group_of(1), groups.group_of(3));
    assert_eq!(groups.groups_at_source((1, 1)).len(), 2);
    assert_eq!(groups.warp_count_at_source((1, 1)), 4);
}

#[test]
fn warp_rest_draws_calm_markers_landing_outlines_and_stack_badge() {
    use crate::map::{
        WARP_INVALID_MARKER, WARP_LANDING_OUTLINE_MARKER, WARP_LOCAL_MARKER, WARP_OTHER_MARKER,
        WarpEntry, WarpGroups,
    };
    let map = empty_map(8, 0, 0);
    let source = MemoryBitmapSource::new();
    let local = (0, 0);
    let other = (1, 0);
    let invalid = (2, 0);
    let stacked = (4, 0);
    let landing = (3, 1);
    let entries = [
        WarpEntry {
            source_tile: Some(local),
            dest_map: Some("home"),
            dest_tile: landing,
            valid_destination: true,
        },
        WarpEntry {
            source_tile: Some(other),
            dest_map: Some("cave"),
            dest_tile: (1, 1),
            valid_destination: true,
        },
        WarpEntry {
            source_tile: Some(invalid),
            dest_map: Some("missing"),
            dest_tile: (0, 0),
            valid_destination: false,
        },
        WarpEntry {
            source_tile: Some(stacked),
            dest_map: Some("cave"),
            dest_tile: (2, 2),
            valid_destination: true,
        },
        WarpEntry {
            source_tile: Some(stacked),
            dest_map: Some("cave"),
            dest_tile: (2, 2),
            valid_destination: true,
        },
    ];
    let groups = Arc::new(WarpGroups::compute("home", &entries));
    let options = MapRenderOptions::default()
        .with_center(0, 0)
        .with_editor_overlays(true)
        .with_warp_groups(Some(groups.clone()));
    let mut hooks = RecordingHook::default();
    let scene = render_scene(
        &map,
        IRect::new(0, -400, 2400, 1600),
        &Clock::from_ticks(0),
        &source,
        &options,
        &mut hooks,
    );
    let at = |tile: (i32, i32)| {
        let origin = tile_to_view((0, 0), tile);
        (
            (origin.0 + 24, origin.1 + 12),
            (origin.0 + 21, origin.1 + 11),
            (origin.0 + 16, origin.1 + 8),
            origin,
        )
    };
    let sprites = |id: u32| -> Vec<_> {
        scene
            .sprites
            .iter()
            .filter(|sprite| sprite.src.id == id && sprite.src.gfx == crate::map::EDITOR_MARKER_GFX)
            .map(|sprite| (sprite.dst, sprite.blend))
            .collect()
    };
    let local_markers = sprites(WARP_LOCAL_MARKER);
    assert_eq!(local_markers.len(), 1, "one pale local marker");
    assert_eq!(
        local_markers[0].0,
        at(local).0,
        "small marker centers on tile"
    );
    assert!(
        matches!(local_markers[0].1, Blend::Alpha(alpha) if (170..=190).contains(&alpha)),
        "rest markers follow the Markers slider: {:?}",
        local_markers[0].1
    );
    let other_markers = sprites(WARP_OTHER_MARKER);
    assert_eq!(
        other_markers.len(),
        2,
        "blue markers on other-map warp tiles"
    );
    assert!(other_markers.iter().any(|(dst, _)| *dst == at(other).1));
    assert!(other_markers.iter().any(|(dst, _)| *dst == at(stacked).1));
    let invalid_markers = sprites(WARP_INVALID_MARKER);
    assert_eq!(
        invalid_markers.len(),
        1,
        "a gray question mark for a missing destination"
    );
    assert_eq!(invalid_markers[0].0, at(invalid).2);
    let outlines = sprites(WARP_LANDING_OUTLINE_MARKER);
    assert_eq!(
        outlines.len(),
        1,
        "only the local landing tile gets an outline"
    );
    assert_eq!(outlines[0].0, at(landing).3);
    let badge = crate::map::stack_badge_ref(2);
    assert_eq!(
        scene
            .sprites
            .iter()
            .filter(|sprite| sprite.src == badge)
            .count(),
        1,
        "a tile with several warps keeps its stack badge"
    );

    // The Warps layer eye hides markers and outlines.
    let hidden = options.clone().with_warp_visible(false);
    let mut hooks = RecordingHook::default();
    let scene = render_scene(
        &map,
        IRect::new(0, -400, 2400, 1600),
        &Clock::from_ticks(0),
        &source,
        &hidden,
        &mut hooks,
    );
    assert!(
        scene
            .sprites
            .iter()
            .all(|sprite| sprite.src.id != WARP_LOCAL_MARKER
                && sprite.src.id != WARP_OTHER_MARKER
                && sprite.src.id != WARP_INVALID_MARKER
                && sprite.src.id != WARP_LANDING_OUTLINE_MARKER),
        "the Warps layer eye hides rest markers and landing outlines"
    );
}

#[test]
fn warp_highlight_fills_groups_marks_landings_fades_others_and_lines_warp_to_landing() {
    use crate::map::{
        WARP_FILL_LOCAL_MARKER, WARP_FILL_OTHER_MARKER, WARP_HIGHLIGHT_OUTLINE_MARKER,
        WARP_INVALID_MARKER, WARP_LANDING_OUTLINE_MARKER, WARP_LOCAL_MARKER, WARP_OTHER_MARKER,
        WarpEntry, WarpGroups, WarpHighlight, WarpPointKind,
    };
    let map = empty_map(10, 0, 0);
    let source = MemoryBitmapSource::new();
    let entries = [
        WarpEntry {
            source_tile: Some((0, 0)),
            dest_map: Some("home"),
            dest_tile: (3, 3),
            valid_destination: true,
        },
        WarpEntry {
            source_tile: Some((1, 0)),
            dest_map: Some("home"),
            dest_tile: (4, 3),
            valid_destination: true,
        },
        WarpEntry {
            source_tile: Some((2, 2)),
            dest_map: Some("home"),
            dest_tile: (6, 6),
            valid_destination: true,
        },
        WarpEntry {
            source_tile: Some((5, 0)),
            dest_map: Some("cave"),
            dest_tile: (1, 1),
            valid_destination: true,
        },
        WarpEntry {
            source_tile: Some((7, 0)),
            dest_map: None,
            dest_tile: (0, 0),
            valid_destination: false,
        },
    ];
    let groups = Arc::new(WarpGroups::compute("home", &entries));
    let group_id = groups.group_of(0).expect("local doorway group");
    let highlight = WarpHighlight {
        groups: vec![group_id],
        pointed_tile: Some((0, 0)),
        pointed_kind: Some(WarpPointKind::Warp),
    };
    let options = MapRenderOptions::default()
        .with_center(0, 0)
        .with_editor_overlays(true)
        .with_warp_groups(Some(groups.clone()))
        .with_warp_highlight(Some(highlight.clone()));
    let mut hooks = RecordingHook::default();
    let scene = render_scene(
        &map,
        IRect::new(0, -400, 2400, 1600),
        &Clock::from_ticks(0),
        &source,
        &options,
        &mut hooks,
    );
    let origin = |tile: (i32, i32)| tile_to_view((0, 0), tile);
    let fill_at = |id: u32, tile: (i32, i32)| -> Option<u8> {
        scene
            .sprites
            .iter()
            .find(|sprite| sprite.src.id == id && sprite.dst == origin(tile))
            .and_then(|sprite| match sprite.blend {
                Blend::Alpha(alpha) => Some(alpha),
                _ => None,
            })
    };
    let pointed_source = fill_at(WARP_FILL_LOCAL_MARKER, (0, 0)).expect("pointed source fill");
    let other_source = fill_at(WARP_FILL_LOCAL_MARKER, (1, 0)).expect("group source fill");
    assert!(
        (100..=150).contains(&other_source),
        "group floor fill is about half opaque: {other_source}"
    );
    assert!(
        pointed_source > other_source + 20,
        "the pointed tile fill is stronger: {pointed_source} vs {other_source}"
    );
    assert!(
        fill_at(WARP_FILL_LOCAL_MARKER, (2, 2)).is_none(),
        "another group is not filled"
    );
    assert!(
        fill_at(WARP_FILL_OTHER_MARKER, (5, 0)).is_none(),
        "an other-map warp in another group is not filled"
    );
    // Pointing at a warp: its landing tile is bright with an outline and the
    // doorway's other landing tile is weaker.
    let bright_landing = fill_at(WARP_FILL_LOCAL_MARKER, (3, 3)).expect("bright landing fill");
    let weak_landing = fill_at(WARP_FILL_LOCAL_MARKER, (4, 3)).expect("weak landing fill");
    assert!(bright_landing > weak_landing, "pointed landing is stronger");
    let outline_alpha = |tile: (i32, i32)| -> Option<u8> {
        scene
            .sprites
            .iter()
            .find(|sprite| {
                sprite.src.id == WARP_HIGHLIGHT_OUTLINE_MARKER && sprite.dst == origin(tile)
            })
            .map(|sprite| match sprite.blend {
                Blend::Keyed => 255,
                Blend::Alpha(alpha) => alpha,
                _ => 0,
            })
    };
    assert!(
        outline_alpha((3, 3)).is_some(),
        "bright landing has an outline"
    );
    assert!(
        outline_alpha((3, 3)).unwrap_or(0) > outline_alpha((4, 3)).unwrap_or(0),
        "the pointed landing outline is stronger"
    );
    // Other markers and rest outlines fade to about a fifth.
    let alpha_of = |id: u32, tile: (i32, i32), size: (i32, i32)| -> Option<u8> {
        let expected = (
            origin(tile).0 + (64 - size.0) / 2,
            origin(tile).1 + (32 - size.1) / 2,
        );
        scene
            .sprites
            .iter()
            .find(|sprite| sprite.src.id == id && sprite.dst == expected)
            .map(|sprite| match sprite.blend {
                Blend::Alpha(alpha) => alpha,
                Blend::Keyed => 255,
                _ => 0,
            })
    };
    let faded_other = alpha_of(WARP_OTHER_MARKER, (5, 0), (22, 10)).expect("other marker");
    assert!(faded_other < 80, "other warp markers fade: {faded_other}");
    let faded_invalid = alpha_of(WARP_INVALID_MARKER, (7, 0), (32, 16)).expect("invalid marker");
    assert!(faded_invalid < 80, "invalid marker fades: {faded_invalid}");
    let faded_outline = scene
        .sprites
        .iter()
        .filter(|sprite| {
            sprite.src.id == WARP_LANDING_OUTLINE_MARKER && sprite.dst == origin((6, 6))
        })
        .map(|sprite| match sprite.blend {
            Blend::Alpha(alpha) => alpha,
            Blend::Keyed => 255,
            _ => 0,
        })
        .next()
        .expect("other local landing outline");
    assert!(
        faded_outline < 80,
        "other landing outlines fade: {faded_outline}"
    );
    // One thin line from the pointed warp to its landing tile, but none from
    // a pointed landing tile.
    assert!(
        !scene.lines.is_empty(),
        "a pointed warp draws one line to its landing"
    );
    let landing_highlight = WarpHighlight {
        groups: vec![group_id],
        pointed_tile: Some((3, 3)),
        pointed_kind: Some(WarpPointKind::Landing),
    };
    let landing_options = options.clone().with_warp_highlight(Some(landing_highlight));
    let mut hooks = RecordingHook::default();
    let scene = render_scene(
        &map,
        IRect::new(0, -400, 2400, 1600),
        &Clock::from_ticks(0),
        &source,
        &landing_options,
        &mut hooks,
    );
    assert!(
        scene.lines.is_empty(),
        "no lines from a pointed landing tile"
    );
    let pointed_landing = scene
        .sprites
        .iter()
        .find(|sprite| sprite.src.id == WARP_FILL_LOCAL_MARKER && sprite.dst == origin((3, 3)))
        .and_then(|sprite| match sprite.blend {
            Blend::Alpha(alpha) => Some(alpha),
            _ => None,
        })
        .expect("pointed landing fill");
    let other_landing = scene
        .sprites
        .iter()
        .find(|sprite| sprite.src.id == WARP_FILL_LOCAL_MARKER && sprite.dst == origin((4, 3)))
        .and_then(|sprite| match sprite.blend {
            Blend::Alpha(alpha) => Some(alpha),
            _ => None,
        })
        .expect("other landing fill");
    assert!(
        pointed_landing > other_landing,
        "the pointed landing tile is brighter: {pointed_landing} vs {other_landing}"
    );
    let _ = WARP_LOCAL_MARKER;
}

#[test]
fn old_odd_map_schema_values_draw_with_fallbacks_without_panicking() {
    let source = presets::preset_sources("0.3.x")
        .into_iter()
        .find(|(table, _)| *table == "maps")
        .expect("maps preset")
        .1;
    let source = source.replacen("color = \"#8a8f98\"", "color = \"#fff\"", 1);
    let source = source.replacen("glyph = \"wall\"", "glyph = \"my-wall\"", 1);
    let source = source.replacen(
        "# Grid layers: the tile-spec grid.",
        "[[map.graphic_layers]]\nkey = \"My Picture!\"\nlabel = \"Odd Picture\"\ngfx = \"gfx003\"\npass = \"row\"\nanchor = \"top_left\"\n\n# Grid layers: the tile-spec grid.",
        1,
    );
    let schema = Schema::parse("schema/maps.toml", &source, presets::TABLE_NAMES)
        .expect("odd old map schema loads");
    let style = crate::map::spec_style(&schema, 0);
    assert_eq!(style.color, [140, 140, 140], "fallback colour");
    assert_eq!(style.glyph, crate::map::SpecGlyph::Reserved);
    let bitmap = crate::map::spec_bitmap(&schema, 0);
    assert_eq!((bitmap.width, bitmap.height), (64, 32));

    let mut map = MapDocument::empty(&schema);
    set_map_name(&mut map, &schema, "Odd");
    set_map_size(&mut map, &schema, 2, 2);
    map.graphic_layers
        .get_mut("ground")
        .expect("ground")
        .rows
        .push(GraphicRow {
            y: 0,
            tiles: vec![GraphicTile { x: 0, graphic: 1 }],
        });
    map.grid_layers
        .get_mut("specs")
        .expect("specs")
        .rows
        .push(GridRow {
            y: 0,
            tiles: vec![GridTile {
                x: 0,
                value: Value::Enum("wall".into()),
            }],
        });
    let mut source = MemoryBitmapSource::new();
    source.insert(key(3, 101), solid(64, 32, [10, 20, 30, 255]));
    let options = MapRenderOptions::default()
        .with_center(0, 0)
        .with_editor_overlays(true);
    let mut hooks = RecordingHook::default();
    let scene = map_scene(
        &map,
        &schema,
        IRect::new(0, 0, 620, 300),
        &Clock::from_ticks(0),
        &source,
        &options,
        &mut hooks,
    );
    assert!(!scene.sprites.is_empty(), "odd old schema still draws");
}
