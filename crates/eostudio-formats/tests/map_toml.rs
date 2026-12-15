use eostudio_core::keys::Key;
use eostudio_core::map::ProjectMap;
use eostudio_formats::emf::{
    Emf, EmfHeader, MapGraphicLayer, MapSign, emf_to_project_map, normalize_name_padding,
    project_map_to_emf,
};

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
        let emf = Emf::decode(&bytes)
            .unwrap_or_else(|error| panic!("{} decode: {error}", path.display()));
        let project = emf_to_project_map(&emf, &to_key);
        sign_count += project.signs.len();
        sign_fallbacks += project
            .signs
            .iter()
            .filter(|sign| sign.raw.is_some())
            .count();
        let text = project.to_toml();
        let loaded = ProjectMap::from_toml(&text)
            .unwrap_or_else(|error| panic!("{} TOML load: {error}\n{text}", path.display()));
        assert_eq!(
            loaded,
            project,
            "{} project map differs after TOML load",
            path.display()
        );
        let text_again = loaded.to_toml();
        assert_eq!(
            text,
            text_again,
            "{} map TOML is not stable",
            path.display()
        );
        let back = project_map_to_emf(&loaded, &to_id)
            .unwrap_or_else(|error| panic!("{} to EMF: {error}", path.display()));
        let encoded = back
            .encode()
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
    let emf = Emf {
        header: EmfHeader {
            rid: [1, 2],
            name: "Signs".to_owned(),
            map_type: 0,
            timed_effect: 0,
            music_id: 0,
            music_control: 0,
            ambient_sound_id: 0,
            width: 10,
            height: 10,
            fill_tile: 0,
            map_available: true,
            can_scroll: false,
            relog_x: 0,
            relog_y: 0,
            reserved_header_byte: 0,
        },
        npcs: Vec::new(),
        legacy_door_keys: Vec::new(),
        items: Vec::new(),
        tile_spec_rows: Vec::new(),
        warp_rows: Vec::new(),
        graphic_layers: std::array::from_fn(|_| MapGraphicLayer { rows: Vec::new() }),
        signs: vec![
            MapSign {
                x: 2,
                y: 3,
                string_data: "HarborWelcome to the harbor".to_owned(),
                title_length: 6,
            },
            MapSign {
                x: 4,
                y: 5,
                string_data: "short".to_owned(),
                title_length: 99,
            },
        ],
    };
    let to_key = |_table: &str, _id: u32| -> Option<Key> { None };
    let to_id = |_table: &str, _key: &Key| -> Option<u32> { None };
    let project = emf_to_project_map(&emf, &to_key);
    let split = &project.signs[0];
    assert_eq!(split.title, "Harbor");
    assert_eq!(split.message, "Welcome to the harbor");
    assert!(split.raw.is_none());
    let fallback = &project.signs[1];
    assert!(fallback.raw.is_some());
    assert_eq!(fallback.raw.as_ref().map(|raw| raw.title_length), Some(99));

    let text = project.to_toml();
    assert!(text.contains("title = \"Harbor\""));
    assert!(text.contains("message = \"Welcome to the harbor\""));
    assert!(text.contains("string_data = \"short\""));
    assert!(text.contains("title_length = 99"));
    let loaded = ProjectMap::from_toml(&text).expect("load signs");
    assert_eq!(loaded, project);
    let back = project_map_to_emf(&loaded, &to_id).expect("signs back to EMF");
    assert_eq!(back, emf);
}
