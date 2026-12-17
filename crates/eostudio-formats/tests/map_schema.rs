use eostudio_core::map_model::MapDocument;
use eostudio_core::record::Value;
use eostudio_core::schema::{Schema, presets};
use eostudio_formats::emf::{EMF_LAYOUT, decode_map, encode_map};

fn custom_maps_source() -> String {
    let sources = presets::preset_sources("0.3.x");
    let source = sources
        .iter()
        .find(|(table, _)| *table == "maps")
        .map(|(_, source)| *source)
        .expect("maps preset source");

    // Extra field on the NPC spawn entity layer.
    let anchor = "[[map.entity_layers]]\nkey = \"doors\"";
    let source = source.replacen(
        anchor,
        "[[map.entity_layers.fields]]\nname = \"custom_tag\"\ntype = \"int\"\nmin = 0\nmax = 252\ndefault = 0\nlabel = \"Custom tag\"\n\n[[map.entity_layers]]\nkey = \"doors\"",
        1,
    );
    // Insert the extra field into the spawns EMF layout between time and amount.
    let source = source.replacen(
        "  { field = \"time\", encoding = \"short\" },\n  { field = \"amount\", encoding = \"char\" },",
        "  { field = \"time\", encoding = \"short\" },\n  { field = \"custom_tag\", encoding = \"char\" },\n  { field = \"amount\", encoding = \"char\" },",
        1,
    );
    // Extra graphic layer definition.
    let source = source.replacen(
        "# Grid layers: the tile-spec grid.",
        "[[map.graphic_layers]]\nkey = \"extra\"\nlabel = \"Extra\"\ngfx = \"gfx901\"\nresource_offset = 50\npass = \"row\"\norder = 70\nanchor = \"top_left\"\noffset_x = 6\noffset_y = 4\nanimation = \"tile\"\nanimation_threshold = 40\nanimation_frames = 2\nicon = \"gfx901:101\"\n\n# Grid layers: the tile-spec grid.",
        1,
    );
    // Extra layer layout item at its position between overlay2 and signs.
    source.replacen(
        "[[layouts.emf.items]]\nlength = \"signs_count\"",
        "[[layouts.emf.items]]\nfield = \"extra\"\nencoding = \"struct\"\nitems = [\n  { length = \"rows_count\", encoding = \"char\" },\n  { field = \"rows\", encoding = \"array\", count = \"rows_count\", items = [\n    { field = \"y\", encoding = \"char\" },\n    { length = \"tiles_count\", encoding = \"char\" },\n    { field = \"tiles\", encoding = \"array\", count = \"tiles_count\", items = [\n      { field = \"x\", encoding = \"char\" },\n      { field = \"graphic\", encoding = \"short\" },\n    ] },\n  ] },\n]\n\n[[layouts.emf.items]]\nlength = \"signs_count\"",
        1,
    )
}

fn custom_map_toml() -> String {
    let mut text = String::new();
    text.push_str("[map]\n");
    text.push_str("rid = [1, 2]\n");
    text.push_str("name = \"Custom Map\"\n");
    text.push_str("type = \"normal\"\n");
    text.push_str("timed_effect = \"none\"\n");
    text.push_str("music = { id = 3, control = \"interrupt_play_once\" }\n");
    text.push_str("ambient_sound_id = 0\n");
    text.push_str("width = 10\nheight = 10\nfill_tile = 0\n");
    text.push_str("map_available = true\ncan_scroll = true\n");
    text.push_str("relog_x = 0\nrelog_y = 0\nreserved_header_byte = 0\n\n");
    text.push_str("[[spawns]]\n");
    text.push_str(
        "npc = \"\"\nx = 1\ny = 2\nspawn_type = 3\ntime = 4\ncustom_tag = 42\namount = 5\n\n",
    );
    text.push_str("[specs]\nrows = []\n\n");
    for key in [
        "ground",
        "objects",
        "overlay",
        "down_wall",
        "right_wall",
        "roof",
        "top",
        "shadow",
        "overlay2",
        "extra",
    ] {
        text.push_str(&format!("[layers.{key}]\nrows = []\n\n"));
    }
    text.push_str("[layers.extra]\nrows = [\n  { y = 1, tiles = [[2, 7]] },\n]\n");
    // Replace the empty extra section just written with the populated one.
    let empty = "[layers.extra]\nrows = []\n\n";
    let first = text.find(empty).expect("empty extra section");
    let populated = "[layers.extra]\nrows = [\n  { y = 1, tiles = [[2, 7]] },\n]\n";
    let last = text.rfind(populated).expect("populated extra section");
    text.replace_range(last..last + populated.len(), "");
    text.replace_range(first..first + empty.len(), populated);
    text
}

#[test]
fn custom_npc_field_and_graphic_layer_round_trip_at_layout_position() {
    let source = custom_maps_source();
    let known: Vec<&str> = presets::TABLE_NAMES.to_vec();
    let schema =
        Schema::parse("schema/maps.toml", &source, &known).expect("custom maps schema parses");
    assert_eq!(
        schema
            .map
            .as_ref()
            .expect("map schema")
            .graphic_layers
            .len(),
        10
    );
    let spawns = schema.entity_layer("spawns").expect("spawns layer");
    assert!(spawns.fields.iter().any(|field| field.name == "custom_tag"));

    let text = custom_map_toml();
    let document = MapDocument::from_toml(&schema, &text).expect("custom map TOML loads");
    assert_eq!(
        document.entity_layers["spawns"][0].get("custom_tag"),
        Some(&Value::Int(42))
    );
    let canonical = document.to_toml(&schema);
    assert!(canonical.contains("custom_tag = 42"), "{canonical}");
    assert!(canonical.contains("[layers.extra]"), "{canonical}");
    assert!(canonical.contains("tiles = [[2, 7]]"), "{canonical}");
    let reparsed = MapDocument::from_toml(&schema, &canonical).expect("canonical TOML reloads");
    assert_eq!(reparsed, document);

    let raw = document
        .refs_to_ids(&schema, &|_, _| Some(1))
        .expect("refs to ids");
    let encoded = encode_map(&schema, EMF_LAYOUT, "custom.emf", &raw).expect("encode custom EMF");
    // Header is 46 bytes. One spawn: x(1), y(1), npc(2), spawn_type(1),
    // time(2), custom_tag(1), amount(1). The custom field sits between time
    // and amount exactly as the layout item declares.
    // EO numbers are stored +1: char 1 is byte 2.
    assert_eq!(encoded[46], 2, "one spawn");
    assert_eq!(encoded[54], 43, "custom_tag 42 is at its layout position");
    assert_eq!(encoded[55], 6, "amount 5 follows custom_tag");

    let decoded =
        decode_map(&schema, EMF_LAYOUT, "custom.emf", &encoded).expect("decode custom EMF");
    assert_eq!(
        decoded.entity_layers["spawns"][0].get("custom_tag"),
        Some(&Value::Int(42))
    );
    let extra = decoded.graphic_layers.get("extra").expect("extra layer");
    assert_eq!(extra.rows.len(), 1);
    assert_eq!(extra.rows[0].y, 1);
    assert_eq!(extra.rows[0].tiles[0].x, 2);
    assert_eq!(extra.rows[0].tiles[0].graphic, 7);
    assert_eq!(decoded, raw);
}

#[test]
fn malformed_emf_error_names_the_file_and_offset() {
    let schema = presets::load_table("0.3.x", "maps").expect("maps schema");
    let error = decode_map(&schema, EMF_LAYOUT, "maps/bad.emf", b"EMF")
        .expect_err("truncated EMF must fail");
    assert_eq!(error.file(), Some("maps/bad.emf"));
    assert!(error.offset() > 0);
    let message = error.to_string();
    assert!(message.contains("maps/bad.emf"), "{message}");
    assert!(message.contains("offset 0x"), "{message}");

    let bad_magic = decode_map(&schema, EMF_LAYOUT, "maps/not_emf.emf", b"XYZ").unwrap_err();
    assert_eq!(bad_magic.file(), Some("maps/not_emf.emf"));
    assert_eq!(bad_magic.offset(), 0);
    assert!(bad_magic.to_string().contains("maps/not_emf.emf"));
}

#[test]
fn old_format_map_toml_loads_and_reserialises_identically() {
    let schema = presets::load_table("0.3.x", "maps").expect("maps schema");
    let old = "[map]
rid = [1, 2]
name = \"Old Map\"
type = \"normal\"
timed_effect = \"none\"
music = { id = 0, control = \"interrupt_if_different_play_once\" }
ambient_sound_id = 0
width = 5
height = 5
fill_tile = 0
map_available = true
can_scroll = true
relog_x = 0
relog_y = 0
reserved_header_byte = 0

[[spawns]]
npc = \"\"
x = 1
y = 2
spawn_type = 0
time = 30
amount = 1

[[warps]]
x = 3
y = 4
to = { map = \"\", x = 0, y = 0 }
level_required = 0
door = 0

[[signs]]
x = 2
y = 2
title = \"Harbor\"
message = \"Welcome\"

[specs]
rows = [
  { y = 1, tiles = [[2, \"chest\"]] },
]

[layers.ground]
rows = [
  { y = 0, tiles = [[1, 101]], zeros = [0, 2] },
]

[layers.objects]
rows = []

[layers.overlay]
rows = []

[layers.down_wall]
rows = []

[layers.right_wall]
rows = []

[layers.roof]
rows = []

[layers.top]
rows = []

[layers.shadow]
rows = []

[layers.overlay2]
rows = []
";
    let document = MapDocument::from_toml(&schema, old).expect("old map TOML loads");
    // Old numeric spawn_type 0 reserialises as the canonical enum label.
    let canonical = old.replace("spawn_type = 0", "spawn_type = \"very_fast\"");
    assert_eq!(document.to_toml(&schema), canonical);
    let spawn = &document.entity_layers["spawns"][0];
    assert_eq!(spawn.get("time"), Some(&Value::Int(30)));
    let sign = &document.entity_layers["signs"][0];
    assert_eq!(
        sign.get("string_data"),
        Some(&Value::Str("HarborWelcome".to_owned()))
    );
    assert_eq!(sign.get("title_length"), Some(&Value::Int(6)));
}
