use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    MapDocument, entity_layer_by_role, entity_layer_records, sign_text,
};
use eostudio_core::record::Value;
use eostudio_core::schema::{Schema, presets};
use eostudio_formats::emf::{EMF_LAYOUT, decode_map, encode_map, normalize_name_padding};

fn maps_schema() -> Schema {
    presets::load_table(presets::DEFAULT_PRESET, "maps").expect("maps schema")
}

fn sign_records<'a>(
    document: &'a MapDocument,
    schema: &Schema,
) -> &'a [eostudio_core::record::Record] {
    let layer = entity_layer_by_role(schema, "sign").expect("sign layer");
    entity_layer_records(document, &layer.key)
}

fn sign_record(
    schema: &Schema,
    x: i32,
    y: i32,
    string_data: &str,
    title_length: i32,
) -> eostudio_core::record::Record {
    eostudio_core::map_model::entity_record(
        schema,
        "signs",
        &[
            ("x", Value::Int(i64::from(x))),
            ("y", Value::Int(i64::from(y))),
            ("string_data", Value::Str(string_data.to_owned())),
            ("title_length", Value::Int(i64::from(title_length))),
        ],
    )
}

#[test]
fn every_numeric_map_toml_round_trips_byte_identically() {
    let Some(root) = eostudio_testdata::path() else {
        eprintln!("skipping: test data is missing");
        return;
    };
    let maps_dir = root.join("server/maps");
    if !maps_dir.is_dir() {
        eprintln!("skipping: server test data has no maps directory");
        return;
    }
    let mut paths: Vec<_> = std::fs::read_dir(&maps_dir)
        .expect("read maps directory")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_file()
                && path.extension().is_some_and(|ext| ext == "emf")
                && path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| {
                        !stem.is_empty() && stem.bytes().all(|byte| byte.is_ascii_digit())
                    })
        })
        .collect();
    paths.sort();

    let schema = maps_schema();
    let to_key = |table: &str, id: u32| -> Option<Key> { Key::new(format!("{table}_{id}")).ok() };
    let to_id = |table: &str, key: &Key| -> Option<u32> {
        key.as_str()
            .strip_prefix(&format!("{table}_"))?
            .parse()
            .ok()
    };

    let mut count = 0usize;
    let mut sign_count = 0usize;
    let mut sign_fallbacks = 0usize;
    for path in &paths {
        let bytes = std::fs::read(path).expect("read map");
        let mut original = bytes.clone();
        normalize_name_padding(&mut original);
        let raw = decode_map(&schema, EMF_LAYOUT, "", &bytes)
            .unwrap_or_else(|error| panic!("{} decode: {error}", path.display()));
        let project = raw.ids_to_refs(&schema, &to_key);
        let signs = sign_records(&project, &schema);
        sign_count += signs.len();
        sign_fallbacks += signs
            .iter()
            .filter(|record| sign_text(record).raw.is_some())
            .count();
        let text = project.to_toml(&schema);
        let loaded = MapDocument::from_toml(&schema, &text)
            .unwrap_or_else(|error| panic!("{} TOML load: {error}\n{text}", path.display()));
        assert_eq!(
            loaded,
            project,
            "{} project map differs after TOML load",
            path.display()
        );
        let text_again = loaded.to_toml(&schema);
        assert_eq!(
            text,
            text_again,
            "{} map TOML is not stable",
            path.display()
        );
        let back = loaded
            .refs_to_ids(&schema, &to_id)
            .unwrap_or_else(|error| panic!("{} to ids: {error}", path.display()));
        let encoded = encode_map(&schema, EMF_LAYOUT, "", &back)
            .unwrap_or_else(|error| panic!("{} encode: {error}", path.display()));
        assert_eq!(
            encoded,
            original,
            "{} does not round-trip byte-identically",
            path.display()
        );
        count += 1;
    }
    println!(
        "map TOML: {count} numeric maps round-tripped byte-identically; \
         {sign_count} signs split into title/message, {sign_fallbacks} kept raw"
    );
    assert_eq!(count, 282);
}

#[test]
fn sign_split_and_raw_fallback_round_trip() {
    let schema = maps_schema();
    let mut document = MapDocument::empty(&schema);
    document
        .header
        .insert("name".to_owned(), Value::Str("Signs".to_owned()));
    document.header.insert("width".to_owned(), Value::Int(10));
    document.header.insert("height".to_owned(), Value::Int(10));
    document
        .header
        .insert("can_scroll".to_owned(), Value::Bool(false));
    document.entity_layers.insert(
        "signs".to_owned(),
        vec![
            sign_record(&schema, 2, 3, "HarborWelcome to the harbor", 6),
            sign_record(&schema, 4, 5, "short", 99),
        ],
    );
    let signs = sign_records(&document, &schema);
    let split = sign_text(&signs[0]);
    assert_eq!(split.title, "Harbor");
    assert_eq!(split.message, "Welcome to the harbor");
    assert!(split.raw.is_none());
    let fallback = sign_text(&signs[1]);
    assert!(fallback.raw.is_some());
    assert_eq!(fallback.raw.as_ref().map(|raw| raw.1), Some(99));

    let text = document.to_toml(&schema);
    assert!(text.contains("title = \"Harbor\""));
    assert!(text.contains("message = \"Welcome to the harbor\""));
    assert!(text.contains("string_data = \"short\""));
    assert!(text.contains("title_length = 99"));
    let loaded = MapDocument::from_toml(&schema, &text).expect("load signs");
    assert_eq!(loaded, document);
    let encoded = encode_map(&schema, EMF_LAYOUT, "", &loaded).expect("signs back to EMF");
    let decoded = decode_map(&schema, EMF_LAYOUT, "", &encoded).expect("decode signs");
    assert_eq!(decoded, document);
}

fn numeric_map_bytes(id: u32) -> Option<Vec<u8>> {
    let root = eostudio_testdata::path()?;
    let path = root.join(format!("server/maps/{id:05}.emf"));
    if !path.is_file() {
        eprintln!("skipping: test data has no maps/{id:05}.emf");
        return None;
    }
    Some(std::fs::read(&path).expect("read map"))
}

#[test]
fn real_map_sign_text_decodes_readably_and_round_trips() {
    let schema = maps_schema();
    // Map 2 has three readable signs including the first sign in the data.
    let Some(bytes) = numeric_map_bytes(2) else {
        return;
    };
    let document = decode_map(&schema, EMF_LAYOUT, "00002.emf", &bytes).expect("decode map 2");
    let signs = sign_records(&document, &schema);
    assert_eq!(signs.len(), 3, "map 2 has three signs");
    let texts: Vec<_> = signs.iter().map(sign_text).collect();
    assert_eq!(texts[0].title, "Welcome to Endless");
    assert!(
        texts[0]
            .message
            .starts_with("The area below cannot be entered"),
        "{:?}",
        texts[0]
    );
    assert_eq!(texts[1].title, "Souther Woodslands");
    assert!(texts[1].message.starts_with("Go left to enter"));
    assert_eq!(texts[2].title, "Aeven");
    assert_eq!(texts[2].message, "Go up to enter Aeven (town)");
    for text in &texts {
        assert!(text.raw.is_none(), "sign splits losslessly: {text:?}");
    }

    let Some(bytes5) = numeric_map_bytes(5) else {
        return;
    };
    let document5 = decode_map(&schema, EMF_LAYOUT, "00005.emf", &bytes5).expect("decode map 5");
    let signs5: Vec<_> = sign_records(&document5, &schema)
        .iter()
        .map(sign_text)
        .collect();
    let town = signs5
        .iter()
        .find(|text| text.title == "Aeven Town")
        .expect("Aeven Town sign");
    assert_eq!(
        town.message,
        "Welcome in Aeven town, please enjoy your stay."
    );

    // Canonical TOML and EMF stay byte-identical for the signed map.
    let to_key = |table: &str, id: u32| -> Option<Key> { Key::new(format!("{table}_{id}")).ok() };
    let to_id = |table: &str, key: &Key| -> Option<u32> {
        key.as_str()
            .strip_prefix(&format!("{table}_"))?
            .parse()
            .ok()
    };
    let project = document5.ids_to_refs(&schema, &to_key);
    let text = project.to_toml(&schema);
    assert!(text.contains("title = \"Aeven Town\""));
    assert!(text.contains("message = \"Welcome in Aeven town, please enjoy your stay.\""));
    let loaded = MapDocument::from_toml(&schema, &text).expect("sign TOML loads");
    assert_eq!(loaded, project);
    let raw = loaded.refs_to_ids(&schema, &to_id).expect("refs to ids");
    let encoded = encode_map(&schema, EMF_LAYOUT, "00005.emf", &raw).expect("encode map 5");
    let mut original = bytes5.clone();
    normalize_name_padding(&mut original);
    assert_eq!(encoded, original);
}

#[test]
fn real_map_door_key_fields_round_trip_at_their_encoded_values() {
    let schema = maps_schema();
    // Map 19 has legacy door keys 1, 2 and 3.
    let Some(bytes19) = numeric_map_bytes(19) else {
        return;
    };
    let document19 = decode_map(&schema, EMF_LAYOUT, "00019.emf", &bytes19).expect("decode map 19");
    let keys: Vec<i64> = entity_layer_records(&document19, "doors")
        .iter()
        .filter_map(|record| match record.get("key") {
            Some(Value::Int(value)) => Some(*value),
            _ => None,
        })
        .collect();
    assert_eq!(&keys[..3], &[1, 2, 3], "legacy door key numbers");
    let encoded19 =
        encode_map(&schema, EMF_LAYOUT, "00019.emf", &document19).expect("encode map 19");
    let mut original19 = bytes19.clone();
    normalize_name_padding(&mut original19);
    assert_eq!(encoded19, original19);

    // Map 76 has keyed chest spawns (key 1 = Normal Key spec1).
    let Some(bytes76) = numeric_map_bytes(76) else {
        return;
    };
    let document76 = decode_map(&schema, EMF_LAYOUT, "00076.emf", &bytes76).expect("decode map 76");
    let chests = entity_layer_records(&document76, "chests");
    assert!(
        chests
            .iter()
            .any(|record| record.get("key") == Some(&Value::Int(1))),
        "keyed chest spawn decoded"
    );
    let encoded76 =
        encode_map(&schema, EMF_LAYOUT, "00076.emf", &document76).expect("encode map 76");
    let mut original76 = bytes76.clone();
    normalize_name_padding(&mut original76);
    assert_eq!(encoded76, original76);

    // Map 273 has keyed warp doors encoded as 4 (Wraith Key spec1).
    let Some(bytes273) = numeric_map_bytes(273) else {
        return;
    };
    let document273 =
        decode_map(&schema, EMF_LAYOUT, "00273.emf", &bytes273).expect("decode map 273");
    let warps = entity_layer_records(&document273, "warps");
    assert!(
        warps
            .iter()
            .any(|record| record.get("door") == Some(&Value::Int(4))),
        "warp door key value 4 decoded"
    );
    let encoded273 =
        encode_map(&schema, EMF_LAYOUT, "00273.emf", &document273).expect("encode map 273");
    let mut original273 = bytes273.clone();
    normalize_name_padding(&mut original273);
    assert_eq!(encoded273, original273);
}
