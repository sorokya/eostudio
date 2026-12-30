use eostudio_core::keys::Key;
use eostudio_core::project::{Project, blank_record};
use eostudio_core::record::Value;
use eostudio_formats::codec;
use eostudio_formats::{deep, eoserv, vanilla};

fn project_with_locked_item(id: u32) -> Project {
    let mut project = Project::from_preset("0.3.x", "Limits").expect("preset");
    let schema = project.schema("items").expect("items schema").clone();
    let mut record = blank_record(&schema);
    record.insert("name".into(), Value::Str("Sword".into()));
    record.insert("graphic_id".into(), Value::Int(1));
    let key = Key::new("sword").expect("key");
    project.insert_record("items", key.clone(), record);
    project
        .lock
        .insert_if_missing("items", key, id)
        .expect("lock item");
    project.mark_lock_dirty();
    project
}

#[test]
fn huge_positional_id_is_rejected_before_allocating_for_vanilla_deep_and_eoserv() {
    let huge = 4_000_000_000;
    let mut project = project_with_locked_item(huge);
    let error = vanilla::export(&mut project).expect_err("vanilla rejects huge id");
    let text = error.to_string();
    assert!(text.contains("sword"), "{text}");
    assert!(text.contains("4000000000"), "{text}");
    assert!(text.contains("pub/dat001.eif"), "{text}");
    assert!(text.contains("64008"), "{text}");
    assert!(text.contains("record count"), "{text}");

    let mut project = project_with_locked_item(huge);
    let error = deep::export(&mut project).expect_err("deep rejects huge id");
    let text = error.to_string();
    assert!(text.contains("sword"), "{text}");
    assert!(text.contains("4000000000"), "{text}");
    assert!(text.contains("64008"), "{text}");

    let mut project = project_with_locked_item(huge);
    let error = eoserv::export(&mut project).expect_err("eoserv rejects huge id");
    let text = error.to_string();
    assert!(text.contains("sword"), "{text}");
    assert!(text.contains("4000000000"), "{text}");
    assert!(text.contains("64008"), "{text}");
}

#[test]
fn a_gap_of_a_few_thousand_positional_ids_still_exports() {
    let gap = 3_000;
    let mut project = project_with_locked_item(gap);
    let files = vanilla::export(&mut project).expect("vanilla exports gap");
    let item_files: Vec<_> = files
        .iter()
        .filter(|file| file.path.starts_with("pub/dat"))
        .collect();
    assert_eq!(
        item_files.len(),
        4,
        "{:?}",
        item_files.iter().map(|f| &f.path).collect::<Vec<_>>()
    );
    let schema = project.schema("items").expect("items schema");
    let mut total = 0usize;
    for file in item_files {
        let (_header, records) =
            codec::decode(schema, "vanilla", &file.bytes).expect("decode items part");
        total += records.len();
    }
    // Built-in items are a split Vanilla table: the last part ends with `eof`.
    assert_eq!(total, gap as usize + 1);

    let mut project = project_with_locked_item(gap);
    let export = deep::export(&mut project).expect("deep exports gap");
    let item_file = export
        .files
        .iter()
        .find(|file| file.path == "pub/dat001.eif")
        .expect("deep item file");
    let (_header, records) =
        codec::decode(schema, "vanilla", &item_file.bytes).expect("decode deep items");
    assert_eq!(records.len(), gap as usize + 1);
}
