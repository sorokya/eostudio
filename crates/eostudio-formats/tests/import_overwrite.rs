//! Importing with overwrite must match records by number, never mix up
//! same-name records, and keep preview counts and results in agreement.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use eostudio_core::index::RefIndex;
use eostudio_core::keys::Key;
use eostudio_core::map_model::{GraphicRow, GraphicTile, MapDocument, set_map_name, set_map_size};
use eostudio_core::project::{MemoryFs, Project};
use eostudio_core::record::{Record, RefValue, Value, default_record, refs_to_ids};
use eostudio_core::schema::{Schema, presets};
use eostudio_core::schema_edit::{SchemaCommand, default_graphic_layer};
use eostudio_formats::codec::{self, Header};
use eostudio_formats::emf::{EMF_LAYOUT, encode_map};
use eostudio_formats::import_flow::{
    self, DataSetId, DetectedFormat, PreviewCounts, SelectedDataset, SelectedFile,
};
use eostudio_formats::{ConflictPolicy, client, deep, eoserv, vanilla};

fn raw_blank(schema: &Schema) -> Record {
    let blank = default_record(schema);
    refs_to_ids(&blank, schema, &|_, _| None).expect("blank refs to ids")
}

fn encode_pub(table: &str, magic: &str, records: &[Record]) -> Vec<u8> {
    let schema = presets::load_table("0.3.x", table).expect("schema");
    let header = Header {
        magic: Some(magic.to_owned()),
        checksums: vec![1, 2],
        record_count: None,
        version: Some(0),
    };
    codec::encode(&schema, "vanilla", &header, records).expect("encode pub")
}

fn named_records(table: &str, names: &[&str], graphics: &[i64]) -> Vec<Record> {
    let schema = presets::load_table("0.3.x", table).expect("schema");
    names
        .iter()
        .zip(graphics)
        .map(|(name, graphic)| {
            let mut record = raw_blank(&schema);
            record.insert("name".into(), Value::Str((*name).to_owned()));
            record.insert("graphic_id".into(), Value::Int(*graphic));
            record
        })
        .collect()
}

fn map_bytes(name: &str, width: i32, height: i32) -> Vec<u8> {
    let schema = presets::load_table("0.3.x", "maps").expect("maps schema");
    let mut map = MapDocument::empty(&schema);
    set_map_name(&mut map, &schema, name);
    set_map_size(&mut map, &schema, width, height);
    encode_map(&schema, EMF_LAYOUT, "maps/00001.emf", &map).expect("encode map")
}

fn key(name: &str) -> Key {
    Key::new(name).expect("key")
}

fn pub_file(path: &str, bytes: Vec<u8>) -> vanilla::VanillaFile {
    vanilla::VanillaFile {
        path: path.to_owned(),
        bytes,
    }
}

fn snapshot(project: &Project) -> BTreeMap<String, Vec<u8>> {
    let mut copy = project.clone();
    copy.mark_all_dirty();
    let fs = MemoryFs::new();
    copy.save_bulk(&fs, "p").expect("save project");
    fs.snapshot()
        .into_iter()
        .map(|(path, bytes)| {
            let path = path.strip_prefix("p/").unwrap_or(&path).to_owned();
            (path, bytes)
        })
        .collect()
}

#[test]
fn equal_names_items_npcs_and_maps_keep_distinct_keys_in_order_and_reversed() {
    // Items: two equal names in file order and reversed.
    let items_ab = encode_pub(
        "items",
        "EIF",
        &named_records("items", &["Same", "Same"], &[1, 2]),
    );
    let items_ba = encode_pub(
        "items",
        "EIF",
        &named_records("items", &["Same", "Same"], &[2, 1]),
    );
    let mut project = Project::from_preset("0.3.x", "Equal Items").expect("preset");
    vanilla::import(
        &[pub_file("pub/dat001.eif", items_ab.clone())],
        &mut project,
    )
    .expect("import items");
    assert_eq!(
        project.tables["items"][&key("same")]["graphic_id"],
        Value::Int(1)
    );
    assert_eq!(
        project.tables["items"][&key("same_2")]["graphic_id"],
        Value::Int(2)
    );
    assert_eq!(project.tables["items"].len(), 2);

    // A fresh import in reversed file order gives the plain key to the first
    // record, and overwriting with the original order updates each by position.
    let mut reversed = Project::from_preset("0.3.x", "Equal Items Rev").expect("preset");
    vanilla::import(&[pub_file("pub/dat001.eif", items_ba)], &mut reversed)
        .expect("import reversed items");
    assert_eq!(
        reversed.tables["items"][&key("same")]["graphic_id"],
        Value::Int(2)
    );
    assert_eq!(
        reversed.tables["items"][&key("same_2")]["graphic_id"],
        Value::Int(1)
    );
    let report = vanilla::import_with_policy(
        &[pub_file("pub/dat001.eif", items_ab)],
        &mut reversed,
        ConflictPolicy::Overwrite,
    )
    .expect("overwrite items");
    assert_eq!(report.conflicts.added, 0);
    assert_eq!(reversed.tables["items"].len(), 2);
    assert_eq!(
        reversed.tables["items"][&key("same")]["graphic_id"],
        Value::Int(1)
    );
    assert_eq!(
        reversed.tables["items"][&key("same_2")]["graphic_id"],
        Value::Int(2)
    );
    assert_eq!(
        reversed.lock.table("items").unwrap().id_of(&key("same")),
        Some(1)
    );
    assert_eq!(
        reversed.lock.table("items").unwrap().id_of(&key("same_2")),
        Some(2)
    );

    // NPCs: equal names.
    let npcs_a = encode_pub(
        "npcs",
        "ENF",
        &named_records("npcs", &["Twin", "Twin"], &[3, 4]),
    );
    let npcs_b = encode_pub(
        "npcs",
        "ENF",
        &named_records("npcs", &["Twin", "Twin"], &[4, 3]),
    );
    let mut npc_project = Project::from_preset("0.3.x", "Equal NPCs").expect("preset");
    vanilla::import(
        &[pub_file("pub/dtn001.enf", npcs_a.clone())],
        &mut npc_project,
    )
    .expect("import npcs");
    assert_eq!(
        npc_project.tables["npcs"][&key("twin")]["graphic_id"],
        Value::Int(3)
    );
    assert_eq!(
        npc_project.tables["npcs"][&key("twin_2")]["graphic_id"],
        Value::Int(4)
    );
    vanilla::import_with_policy(
        &[pub_file("pub/dtn001.enf", npcs_b)],
        &mut npc_project,
        ConflictPolicy::Overwrite,
    )
    .expect("overwrite npcs");
    assert_eq!(npc_project.tables["npcs"].len(), 2);
    assert_eq!(
        npc_project.tables["npcs"][&key("twin")]["graphic_id"],
        Value::Int(4)
    );
    assert_eq!(
        npc_project.tables["npcs"][&key("twin_2")]["graphic_id"],
        Value::Int(3)
    );

    // Maps: equal names in file order and reversed file list.
    let map5 = pub_file("maps/00005.emf", map_bytes("Aeven", 10, 10));
    let map6 = pub_file("maps/00006.emf", map_bytes("Aeven", 11, 11));
    let mut map_project = Project::from_preset("0.3.x", "Equal Maps").expect("preset");
    vanilla::import(&[map5.clone(), map6.clone()], &mut map_project).expect("import maps");
    let width = |project: &Project, key: &str| {
        project.map_documents[&Key::new(key).unwrap()].header["width"].clone()
    };
    assert_eq!(width(&map_project, "aeven"), Value::Int(10));
    assert_eq!(width(&map_project, "aeven_2"), Value::Int(11));
    let report =
        vanilla::import_with_policy(&[map6, map5], &mut map_project, ConflictPolicy::Overwrite)
            .expect("overwrite reversed maps");
    assert_eq!(report.conflicts.added, 0);
    assert_eq!(map_project.map_documents.len(), 2);
    assert_eq!(width(&map_project, "aeven"), Value::Int(10));
    assert_eq!(width(&map_project, "aeven_2"), Value::Int(11));
    assert_eq!(
        map_project.lock.table("maps").unwrap().id_of(&key("aeven")),
        Some(5)
    );
    assert_eq!(
        map_project
            .lock
            .table("maps")
            .unwrap()
            .id_of(&key("aeven_2")),
        Some(6)
    );
}

#[test]
fn renamed_record_updates_same_number_keeps_key_and_references() {
    let items = encode_pub("items", "EIF", &named_records("items", &["Old Name"], &[1]));
    let mut project = Project::from_preset("0.3.x", "Renamed").expect("preset");
    vanilla::import(&[pub_file("pub/dat001.eif", items)], &mut project).expect("import old item");
    let old_key = key("old_name");
    assert!(project.tables["items"].contains_key(&old_key));

    // A shop refers to the item by key.
    let shop_schema = project.schema("shops").expect("shops schema").clone();
    let mut shop = default_record(&shop_schema);
    shop.insert("behavior_id".into(), Value::Int(1));
    shop.insert("name".into(), Value::Str("Reference Shop".into()));
    let mut trade = Record::new();
    trade.insert("item_id".into(), Value::Ref(RefValue::Key(old_key.clone())));
    shop.insert("trades".into(), Value::List(vec![Value::Struct(trade)]));
    let shop_key = key("reference_shop");
    project.insert_record("shops", shop_key.clone(), shop);
    project
        .lock
        .insert_if_missing("shops", shop_key.clone(), 1)
        .unwrap();

    let renamed = encode_pub("items", "EIF", &named_records("items", &["New Name"], &[9]));
    let report = vanilla::import_with_policy(
        &[pub_file("pub/dat001.eif", renamed)],
        &mut project,
        ConflictPolicy::Overwrite,
    )
    .expect("overwrite renamed item");
    assert!(report.conflicts.overwritten >= 1);
    assert!(!project.tables["items"].contains_key(&key("new_name")));
    assert_eq!(
        project.tables["items"][&old_key]["name"],
        Value::Str("New Name".into())
    );
    assert_eq!(
        project.tables["items"][&old_key]["graphic_id"],
        Value::Int(9)
    );
    assert_eq!(
        project.lock.table("items").unwrap().id_of(&old_key),
        Some(1)
    );
    let shop = &project.tables["shops"][&shop_key];
    let Some(Value::List(trades)) = shop.get("trades") else {
        panic!("shop trades");
    };
    let Value::Struct(trade) = &trades[0] else {
        panic!("trade row");
    };
    assert_eq!(
        trade["item_id"],
        Value::Ref(RefValue::Key(old_key.clone())),
        "reference still points at the kept key"
    );

    // Skip uses the same number match and keeps the old name.
    let renamed_again = encode_pub(
        "items",
        "EIF",
        &named_records("items", &["Third Name"], &[11]),
    );
    let report = vanilla::import_with_policy(
        &[pub_file("pub/dat001.eif", renamed_again)],
        &mut project,
        ConflictPolicy::Skip,
    )
    .expect("skip renamed item");
    assert!(report.conflicts.skipped >= 1);
    assert_eq!(
        project.tables["items"][&old_key]["name"],
        Value::Str("New Name".into())
    );
}

#[test]
fn unknown_number_with_existing_name_adds_new_key_and_skip_adds_it() {
    let first = pub_file("maps/00005.emf", map_bytes("Aeven", 10, 10));
    let renamed_numbered = pub_file("maps/00005.emf", map_bytes("Renamed", 10, 10));
    let new_same_name = pub_file("maps/00099.emf", map_bytes("Aeven", 12, 12));

    // Skip: the numbered map is kept, the new number with the same name is added.
    let mut skip_project = Project::from_preset("0.3.x", "Skip New Name").expect("preset");
    vanilla::import(std::slice::from_ref(&first), &mut skip_project).expect("first import");
    let report = vanilla::import_with_policy(
        &[renamed_numbered.clone(), new_same_name.clone()],
        &mut skip_project,
        ConflictPolicy::Skip,
    )
    .expect("skip import");
    assert_eq!(report.conflicts.added, 1);
    assert_eq!(report.conflicts.skipped, 1);
    assert_eq!(
        skip_project.map_documents[&key("aeven")].header["name"],
        Value::Str("Aeven".into()),
        "skip keeps the existing record's name"
    );
    assert_eq!(
        skip_project.map_documents[&key("aeven_2")].header["name"],
        Value::Str("Aeven".into())
    );
    assert_eq!(
        skip_project.map_documents[&key("aeven_2")].header["width"],
        Value::Int(12)
    );
    assert_eq!(
        skip_project
            .lock
            .table("maps")
            .unwrap()
            .id_of(&key("aeven_2")),
        Some(99)
    );

    // Overwrite: number 5 updates its renamed record and keeps its key;
    // number 99 with the same name is still added under a new key.
    let mut overwrite_project =
        Project::from_preset("0.3.x", "Overwrite New Name").expect("preset");
    vanilla::import(std::slice::from_ref(&first), &mut overwrite_project).expect("first import");
    let report = vanilla::import_with_policy(
        &[renamed_numbered, new_same_name],
        &mut overwrite_project,
        ConflictPolicy::Overwrite,
    )
    .expect("overwrite import");
    assert_eq!(report.conflicts.added, 1);
    assert_eq!(report.conflicts.overwritten, 1);
    assert_eq!(
        overwrite_project.map_documents[&key("aeven")].header["name"],
        Value::Str("Renamed".into())
    );
    assert_eq!(
        overwrite_project.map_documents[&key("aeven_2")].header["name"],
        Value::Str("Aeven".into())
    );
    assert_eq!(overwrite_project.map_documents.len(), 2);
    assert_eq!(
        overwrite_project
            .lock
            .table("maps")
            .unwrap()
            .id_of(&key("aeven")),
        Some(5)
    );
    assert_eq!(
        overwrite_project
            .lock
            .table("maps")
            .unwrap()
            .id_of(&key("aeven_2")),
        Some(99)
    );
}

fn item_selection(bytes: Vec<u8>, replace_existing: bool) -> SelectedDataset {
    SelectedDataset {
        id: DataSetId::Table("items".into()),
        label: "Items".into(),
        format: DetectedFormat::VanillaPub,
        replace_existing,
        files: vec![SelectedFile {
            source_path: "test/pub/dat001.eif".into(),
            import_path: "pub/dat001.eif".into(),
            bytes,
        }],
    }
}

#[test]
fn preview_counts_match_the_result_for_overwrite_and_skip() {
    let initial = encode_pub(
        "items",
        "EIF",
        &named_records("items", &["Same", "Changed"], &[1, 2]),
    );
    let source = encode_pub(
        "items",
        "EIF",
        &named_records("items", &["Same", "Changed", "New"], &[1, 3, 4]),
    );
    let mut project = Project::from_preset("0.3.x", "Preview").expect("preset");
    vanilla::import(&[pub_file("pub/dat001.eif", initial)], &mut project).expect("initial items");

    let overwrite = item_selection(source.clone(), true);
    let preview = import_flow::preview_selected(std::slice::from_ref(&overwrite), &project)
        .expect("preview overwrite");
    assert_eq!(
        preview.counts,
        PreviewCounts {
            new: 1,
            changed: 1,
            same: 1
        },
        "{}",
        preview.counts.sentence()
    );
    assert_eq!(preview.counts.sentence(), "1 new, 1 changed, 1 same");

    let mut after_overwrite = project.clone();
    let report = import_flow::import_selected(&[overwrite], &mut after_overwrite, &mut |_, _| {})
        .expect("apply overwrite");
    assert_eq!(report.conflicts.added, 1);
    assert_eq!(after_overwrite.tables["items"].len(), 3);
    assert_eq!(
        after_overwrite.tables["items"][&key("same")]["graphic_id"],
        Value::Int(1)
    );
    assert_eq!(
        after_overwrite.tables["items"][&key("changed")]["graphic_id"],
        Value::Int(3)
    );
    assert_eq!(
        after_overwrite.tables["items"][&key("new")]["graphic_id"],
        Value::Int(4)
    );

    let skip = item_selection(source, false);
    let preview =
        import_flow::preview_selected(std::slice::from_ref(&skip), &project).expect("preview skip");
    assert_eq!(
        preview.counts,
        PreviewCounts {
            new: 1,
            changed: 1,
            same: 1
        }
    );
    let mut after_skip = project.clone();
    let report =
        import_flow::import_selected(&[skip], &mut after_skip, &mut |_, _| {}).expect("apply skip");
    assert_eq!(report.conflicts.added, 1);
    assert!(report.conflicts.skipped >= 2);
    assert_eq!(
        after_skip.tables["items"][&key("changed")]["graphic_id"],
        Value::Int(2),
        "skip keeps the changed project record"
    );
    assert_eq!(
        after_skip.tables["items"][&key("new")]["graphic_id"],
        Value::Int(4)
    );
}

fn eoserv_shops_ini(bytes: &str) -> eoserv::EoservFile {
    eoserv::EoservFile {
        path: "shops.ini".into(),
        bytes: bytes.as_bytes().to_vec(),
    }
}

fn deep_shops_bytes(records: &[(u32, &str)]) -> Vec<u8> {
    let schema = presets::load_table("0.3.x", "shops").expect("shops schema");
    let records: Vec<Record> = records
        .iter()
        .map(|(id, name)| {
            let mut record = deep::blank_record(&schema);
            record.insert("behavior_id".into(), Value::Int(i64::from(*id)));
            record.insert("name".into(), Value::Str((*name).to_owned()));
            record
        })
        .collect();
    let header = Header {
        magic: Some("ESF".into()),
        checksums: Vec::new(),
        record_count: None,
        version: None,
    };
    codec::encode(&schema, deep::DEEP_LAYOUT, &header, &records).expect("encode deep shops")
}

#[test]
fn eoserv_and_deep_match_own_id_records_by_number() {
    // EOSERV shops.ini: number 1 updates its renamed shop and keeps its key;
    // number 2 with the same name as the existing key is added under a new one.
    let mut project = Project::from_preset("0.3.x", "EOSERV Number").expect("preset");
    eoserv::import(
        &[eoserv_shops_ini(
            "Version = 2\n1.name = Same\n1.trade = 1,10,5\n",
        )],
        &mut project,
    )
    .expect("first eoserv import");
    assert!(project.tables["shops"].contains_key(&key("same")));
    eoserv::import_with_policy(
        &[eoserv_shops_ini(
            "Version = 2\n1.name = Renamed\n1.trade = 1,20,10\n2.name = Same\n2.trade = 1,30,15\n",
        )],
        &mut project,
        ConflictPolicy::Overwrite,
    )
    .expect("overwrite eoserv shops");
    assert_eq!(
        project.tables["shops"][&key("same")]["name"],
        Value::Str("Renamed".into())
    );
    assert_eq!(
        project.tables["shops"][&key("same_2")]["name"],
        Value::Str("Same".into())
    );
    assert_eq!(
        project.lock.table("shops").unwrap().id_of(&key("same")),
        Some(1)
    );
    assert_eq!(
        project.lock.table("shops").unwrap().id_of(&key("same_2")),
        Some(2)
    );

    // Deep serv_shops.epf follows the same number rule, including equal names
    // and a later rename of one of them.
    let mut deep_project = Project::from_preset("0.3.x", "Deep Number").expect("preset");
    let first = deep_shops_bytes(&[(1, "Same"), (2, "Same")]);
    deep::import(
        &[deep::DeepFile {
            path: "pub/serv_shops.epf".into(),
            bytes: first,
        }],
        &mut deep_project,
    )
    .expect("first deep import");
    assert_eq!(
        deep_project.tables["shops"][&key("same")]["name"],
        Value::Str("Same".into())
    );
    assert_eq!(
        deep_project.tables["shops"][&key("same_2")]["name"],
        Value::Str("Same".into())
    );
    let second = deep_shops_bytes(&[(1, "Same"), (2, "Renamed")]);
    deep::import_with_policy(
        &[deep::DeepFile {
            path: "pub/serv_shops.epf".into(),
            bytes: second,
        }],
        &mut deep_project,
        ConflictPolicy::Overwrite,
    )
    .expect("overwrite deep shops");
    assert_eq!(deep_project.tables["shops"].len(), 2);
    assert_eq!(
        deep_project.tables["shops"][&key("same")]["name"],
        Value::Str("Same".into())
    );
    assert_eq!(
        deep_project.tables["shops"][&key("same_2")]["name"],
        Value::Str("Renamed".into())
    );
    assert_eq!(
        deep_project
            .lock
            .table("shops")
            .unwrap()
            .id_of(&key("same")),
        Some(1)
    );
    assert_eq!(
        deep_project
            .lock
            .table("shops")
            .unwrap()
            .id_of(&key("same_2")),
        Some(2)
    );
}

const PETS: &str = r#"
table = "pets"
label = "Pets"
singular = "Pet"
[[fields]]
name = "name"
type = "string"
max_length = 32
default = ""
roles = ["name"]
[[fields]]
name = "graphic_id"
type = "int"
min = 0
max = 64008
default = 0
[layouts.vanilla]
file = "pub/dpt001.epf"
builds = ["server"]
[layouts.vanilla.header]
magic = "EPT"
[[layouts.vanilla.header.items]]
name = "checksum_1"
role = "checksum"
encoding = "short"
[[layouts.vanilla.header.items]]
name = "checksum_2"
role = "checksum"
encoding = "short"
[[layouts.vanilla.header.items]]
name = "record_count"
role = "record_count"
encoding = "short"
[[layouts.vanilla.header.items]]
name = "version"
role = "version"
encoding = "char"
[[layouts.vanilla.items]]
length = "name_length"
encoding = "char"
[[layouts.vanilla.items]]
field = "name"
encoding = "string"
length = "name_length"
[[layouts.vanilla.items]]
field = "graphic_id"
encoding = "short"
"#;

#[test]
fn custom_record_type_and_custom_map_layer_survive_overwrite() {
    let mut project = Project::from_preset("0.3.x", "Custom Overwrite").expect("preset");
    let known: Vec<&str> = presets::TABLE_NAMES
        .iter()
        .copied()
        .chain(["pets"])
        .collect();
    let schema = Schema::parse("schema/pets.toml", PETS, &known).expect("pets schema");
    project.set_schema("pets", schema, PETS.as_bytes().to_vec());

    // Add a custom picture layer to maps.
    let mut refs = RefIndex::build(&project);
    let aura = default_graphic_layer("aura".into(), "Aura".into(), "gfx004".into());
    let command = SchemaCommand::add_graphic_layer(&project, aura, Some(EMF_LAYOUT.into()))
        .expect("add map layer");
    command
        .apply(&mut project, &mut refs)
        .expect("apply map layer");

    // Import two custom records with equal names.
    let pets_schema = project.schema("pets").expect("pets").clone();
    let pets_header = Header {
        magic: Some("EPT".into()),
        checksums: vec![111, 222],
        record_count: None,
        version: Some(1),
    };
    let rex = {
        let mut record = raw_blank(&pets_schema);
        record.insert("name".into(), Value::Str("Rex".into()));
        record.insert("graphic_id".into(), Value::Int(1));
        record
    };
    let rex_again = {
        let mut record = raw_blank(&pets_schema);
        record.insert("name".into(), Value::Str("Rex".into()));
        record.insert("graphic_id".into(), Value::Int(2));
        record
    };
    let pet_bytes =
        codec::encode(&pets_schema, "vanilla", &pets_header, &[rex, rex_again]).expect("pets");
    vanilla::import_with_policy(
        &[pub_file("pub/dpt001.epf", pet_bytes.clone())],
        &mut project,
        ConflictPolicy::Skip,
    )
    .expect("import pets");
    assert_eq!(project.tables["pets"].len(), 2);
    assert_eq!(
        project.tables["pets"][&key("rex")]["graphic_id"],
        Value::Int(1)
    );
    assert_eq!(
        project.tables["pets"][&key("rex_2")]["graphic_id"],
        Value::Int(2)
    );

    // Import a map using the custom layer.
    let maps_schema = project.schema("maps").expect("maps schema").clone();
    let mut map = MapDocument::empty(&maps_schema);
    set_map_name(&mut map, &maps_schema, "Aura Map");
    set_map_size(&mut map, &maps_schema, 10, 10);
    map.graphic_layers.get_mut("aura").unwrap().rows = vec![GraphicRow {
        y: 2,
        tiles: vec![GraphicTile { x: 3, graphic: 12 }],
    }];
    let map5 = map_bytes_for_schema(&maps_schema, "maps/00005.emf", &map);
    let map6 = map_bytes_for_schema(&maps_schema, "maps/00006.emf", &map);
    vanilla::import(
        &[
            pub_file("maps/00005.emf", map5.clone()),
            pub_file("maps/00006.emf", map6.clone()),
        ],
        &mut project,
    )
    .expect("import custom maps");
    assert_eq!(project.map_documents.len(), 2);

    // Overwrite a copy with the same source bytes.
    let before = snapshot(&project);
    let mut copy = project.clone();
    vanilla::import_with_policy(
        &[
            pub_file("pub/dpt001.epf", pet_bytes),
            pub_file("maps/00005.emf", map5),
            pub_file("maps/00006.emf", map6),
        ],
        &mut copy,
        ConflictPolicy::Overwrite,
    )
    .expect("overwrite copy");
    let after = snapshot(&copy);
    assert_eq!(
        diff_paths(&before, &after),
        BTreeSet::new(),
        "custom records and layers stay byte-identical"
    );
    let schema = copy.schema("maps").expect("maps schema").clone();
    for map in copy.map_documents.values() {
        let aura = map.graphic_layers.get("aura").expect("aura layer");
        assert_eq!(aura.rows[0].tiles[0].graphic, 12);
    }
    assert_eq!(copy.tables["pets"].len(), 2);
    assert_eq!(copy.lock.table("pets").unwrap().id_of(&key("rex")), Some(1));
    assert_eq!(
        copy.lock.table("pets").unwrap().id_of(&key("rex_2")),
        Some(2)
    );
    let _ = schema;
}

fn map_bytes_for_schema(schema: &Schema, path: &str, map: &MapDocument) -> Vec<u8> {
    encode_map(schema, EMF_LAYOUT, path, map).expect("encode map")
}

fn read_tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(dir).expect("read dir") {
            let entry = entry.expect("entry");
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path.strip_prefix(root).expect("relative");
                let key = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.insert(key, fs::read(&path).expect("read file"));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn diff_paths(
    before: &BTreeMap<String, Vec<u8>>,
    after: &BTreeMap<String, Vec<u8>>,
) -> BTreeSet<String> {
    let mut paths: BTreeSet<String> = before.keys().cloned().collect();
    paths.extend(after.keys().cloned());
    paths
        .into_iter()
        .filter(|path| before.get(path) != after.get(path))
        .collect()
}

fn quest_keys(files: &BTreeMap<String, Vec<u8>>) -> BTreeSet<String> {
    files
        .keys()
        .filter_map(|path| {
            let rest = path.strip_prefix("quests/")?;
            let (stem, _) = rest.rsplit_once('.')?;
            Some(stem.to_owned())
        })
        .collect()
}

fn allowed_eoserv_path(path: &str) -> Option<&'static str> {
    if path.starts_with("shops/") {
        return Some("EOSERV shops.ini has no level limits or per-row max amount");
    }
    if path.starts_with("skill_masters/") {
        return Some("EOSERV skills.ini has no trainer level limit");
    }
    if path.starts_with("inns/") {
        return Some(
            "EOSERV home.ini has no alternate spawn tiers and omits empty question placeholders",
        );
    }
    if path.starts_with("npcs/") {
        return Some(
            "EOSERV drops.ini normalises drop rates to effective percentages and speech.ini trims trailing spaces",
        );
    }
    if path == "formulas.toml" {
        return Some(
            "EOSERV formulas.ini stores RPN and cannot keep every canonical formula expression or unsupported formula",
        );
    }
    if path.starts_with("passthrough/eoserv/") {
        return Some("EOSERV keeps its INI files as templates under passthrough/eoserv");
    }
    None
}

fn check_format_limits(
    label: &str,
    before: &BTreeMap<String, Vec<u8>>,
    after: &BTreeMap<String, Vec<u8>>,
    allowed: impl Fn(&str) -> Option<&'static str>,
) {
    let diffs = diff_paths(before, after);
    let mut explained = Vec::new();
    for path in &diffs {
        // EOSERV and Deep store quests in the EO+ dialect only: an original
        // .oqf quest becomes .eqf, with the same quest key, when it comes back.
        if path.starts_with("quests/") {
            continue;
        }
        match allowed(path) {
            Some(reason) => explained.push(format!("{path}: {reason}")),
            None => panic!("{label}: unexpected project file change at {path}"),
        }
    }
    let before_quests = quest_keys(before);
    let after_quests = quest_keys(after);
    assert_eq!(
        before_quests, after_quests,
        "{label}: quest keys changed during format round trip"
    );
    let _ = explained;
}

#[test]
fn real_data_overwrite_round_trip_is_identical_except_known_format_limits() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping real_data_overwrite_round_trip: test data is missing");
        return;
    };
    let source_files: Vec<vanilla::VanillaFile> = read_tree(&server)
        .into_iter()
        .map(|(path, bytes)| vanilla::VanillaFile { path, bytes })
        .collect();

    // Vanilla
    {
        let mut base = Project::from_preset("0.3.x", "Vanilla Real").expect("preset");
        vanilla::import(&source_files, &mut base).expect("import vanilla");
        let before = snapshot(&base);
        let exported = vanilla::export(&mut base.clone()).expect("export vanilla");
        let mut copy = base.clone();
        vanilla::import_with_policy(&exported, &mut copy, ConflictPolicy::Overwrite)
            .expect("overwrite vanilla");
        let after = snapshot(&copy);
        assert_eq!(
            diff_paths(&before, &after),
            BTreeSet::new(),
            "vanilla project files must be identical after overwrite import"
        );
    }

    // EOSERV
    {
        let mut base = Project::from_preset("0.3.x", "EOSERV Real").expect("preset");
        vanilla::import(&source_files, &mut base).expect("import vanilla");
        let before = snapshot(&base);
        let exported = eoserv::export(&mut base.clone()).expect("export eoserv");
        let mut copy = base.clone();
        eoserv::import_with_policy(&exported.files, &mut copy, ConflictPolicy::Overwrite)
            .expect("overwrite eoserv");
        let after = snapshot(&copy);
        check_format_limits("eoserv", &before, &after, allowed_eoserv_path);
    }

    // Deep
    {
        let mut base = Project::from_preset("0.3.x", "Deep Real").expect("preset");
        vanilla::import(&source_files, &mut base).expect("import vanilla");
        let before = snapshot(&base);
        let exported = deep::export(&mut base.clone()).expect("export deep");
        let mut copy = base.clone();
        deep::import_with_policy(&exported.files, &mut copy, ConflictPolicy::Overwrite)
            .expect("overwrite deep");
        let after = snapshot(&copy);
        check_format_limits("deep", &before, &after, |path| {
            if path == "eostudio.toml" {
                Some("Deep stores its own pub/serv_*.epf manifest entries")
            } else {
                None
            }
        });
    }

    // Client
    {
        let mut base = Project::from_preset("0.3.x", "Client Real").expect("preset");
        vanilla::import(&source_files, &mut base).expect("import vanilla");
        let before = snapshot(&base);
        let exported =
            client::export(&mut base.clone(), &MemoryFs::new(), "").expect("export client");
        let mut copy = base.clone();
        client::import_with_policy(&exported, &mut copy, ConflictPolicy::Overwrite)
            .expect("overwrite client");
        let after = snapshot(&copy);
        assert_eq!(
            diff_paths(&before, &after),
            BTreeSet::new(),
            "client project files must be identical after overwrite import"
        );
    }
}
