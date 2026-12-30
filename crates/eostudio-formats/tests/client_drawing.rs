use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::client_tables::{ClientCategory, ClientGroup, ClientTables, FieldValue};
use eostudio_formats::client_drawing::{
    ClientDrawingExportOptions, ClientDrawingFormat, read_client_drawing, render_all_formats,
    render_client_drawing,
};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let counter = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "eostudio-client-drawing-{label}-{}-{nanos}-{counter}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn tool_available(program: &str) -> bool {
    Command::new(program)
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

fn edited_tables() -> ClientTables {
    let mut tables = ClientTables::defaults_03x();
    tables.set_field(ClientGroup::Npc, "11", "x", FieldValue::Int(-33));
    tables.set_field(
        ClientGroup::Effect,
        "22",
        "character_0_x",
        FieldValue::Int(9),
    );
    tables.set_field(ClientGroup::Hat, "7", "hair", FieldValue::Int(2));
    tables.set_field(ClientGroup::Place, "npc_name", "x", FieldValue::Int(400));
    tables.set_field(
        ClientGroup::Constant,
        "damage_digit_step",
        "value",
        FieldValue::Int(11),
    );
    tables.set_field(ClientGroup::Gold, "2", "graphic", FieldValue::Int(142));
    tables
}

#[test]
fn text_formats_round_trip_full_and_changed_only() {
    for tables in [ClientTables::defaults_03x(), edited_tables()] {
        for format in [
            ClientDrawingFormat::Json,
            ClientDrawingFormat::Ini,
            ClientDrawingFormat::Toml,
        ] {
            let rendered =
                render_client_drawing(&tables, format, &ClientDrawingExportOptions::all())
                    .expect("render full");
            assert!(rendered.contents.ends_with('\n'));
            assert!(rendered.entries >= 900, "all entries: {}", rendered.entries);
            let parsed = read_client_drawing(format, &rendered.contents).expect("read full export");
            assert_eq!(parsed, tables, "full round trip for {format:?}");

            let changed = render_client_drawing(
                &tables,
                format,
                &ClientDrawingExportOptions::all().with_changed_only(true),
            )
            .expect("render changed only");
            assert!(changed.contents.len() < rendered.contents.len());
            let parsed =
                read_client_drawing(format, &changed.contents).expect("read changed-only export");
            assert_eq!(parsed, tables, "changed-only round trip for {format:?}");
        }
    }
}

#[test]
fn unchanged_changed_only_export_is_metadata_only_and_reads_as_defaults() {
    let tables = ClientTables::defaults_03x();
    let options = ClientDrawingExportOptions::all().with_changed_only(true);
    for format in [
        ClientDrawingFormat::Json,
        ClientDrawingFormat::Ini,
        ClientDrawingFormat::Toml,
    ] {
        let rendered = render_client_drawing(&tables, format, &options).expect("render");
        assert_eq!(rendered.entries, 0, "{format:?}");
        let parsed = read_client_drawing(format, &rendered.contents).expect("read");
        assert_eq!(parsed, tables);
    }
}

#[test]
fn category_filter_exports_only_selected_groups() {
    let tables = ClientTables::defaults_03x();
    let mut categories = BTreeSet::new();
    categories.insert(ClientCategory::Gold);
    let options = ClientDrawingExportOptions {
        categories,
        changed_only: false,
    };
    for format in ClientDrawingFormat::ALL {
        let rendered = render_client_drawing(&tables, format, &options).expect("render");
        assert_eq!(rendered.entries, 6, "{format:?} entries");
        assert!(rendered.contents.contains("min_amount"));
        assert!(rendered.contents.contains("item_anchor"));
        assert!(!rendered.contents.contains("npc_name"));
        if matches!(
            format,
            ClientDrawingFormat::Json | ClientDrawingFormat::Ini | ClientDrawingFormat::Toml
        ) {
            let parsed = read_client_drawing(format, &rendered.contents).expect("read");
            assert_eq!(parsed, tables);
        }
    }
}

#[test]
fn exports_are_deterministic_and_every_field_is_named() {
    let tables = ClientTables::defaults_03x();
    let options = ClientDrawingExportOptions::all();
    let first = render_all_formats(&tables, &options).expect("render all");
    let second = render_all_formats(&tables, &options).expect("render all again");
    assert_eq!(first, second);
    let entries = tables.walk_entries();
    for group in ClientGroup::ALL {
        let sample = entries
            .iter()
            .find(|entry| entry.group == group)
            .expect("group sample");
        for field in &sample.fields {
            let packed = group == ClientGroup::Effect
                && (field.key.starts_with("character_") || field.key.starts_with("npc_"));
            for rendered in [&first[0], &first[2], &first[3], &first[4]] {
                if packed
                    && matches!(
                        rendered.format,
                        ClientDrawingFormat::CHeader | ClientDrawingFormat::Rust
                    )
                {
                    continue;
                }
                assert!(
                    rendered.contents.contains(&field.key),
                    "{:?} misses {group:?} field {}",
                    rendered.format,
                    field.key
                );
            }
        }
    }
    // Effect frame fields live in the per-frame rows for every format.
    for rendered in &first {
        if matches!(
            rendered.format,
            ClientDrawingFormat::CHeader | ClientDrawingFormat::Rust
        ) {
            assert!(rendered.contents.contains("character_x"));
            assert!(rendered.contents.contains("npc_y"));
        } else {
            assert!(rendered.contents.contains("character_0_x"));
            assert!(rendered.contents.contains("npc_0_y"));
        }
    }
}

#[test]
fn every_commented_export_has_the_same_head_comment() {
    let tables = edited_tables();
    let expected = [
        "EO Studio client drawing tables.",
        "Preset: 0.3.x",
        "Units: pixels; x grows right and y grows down as the player sees them.",
        "Directions: down=0, left=1, up=2, right=3.",
        "Graphic ids count from 1; character skin values count from 0.",
    ];
    for format in [
        ClientDrawingFormat::Ini,
        ClientDrawingFormat::Toml,
        ClientDrawingFormat::CHeader,
        ClientDrawingFormat::Rust,
    ] {
        let rendered = render_client_drawing(&tables, format, &ClientDrawingExportOptions::all())
            .expect("render");
        for line in expected {
            assert!(
                rendered.contents.contains(line),
                "{format:?} head comment is missing {line:?}:\n{}",
                rendered
                    .contents
                    .lines()
                    .take(10)
                    .collect::<Vec<_>>()
                    .join("\n")
            );
        }
    }
}

#[test]
fn c_header_compiles_as_c89_and_cpp() {
    if !tool_available("cc") || !tool_available("c++") {
        eprintln!("skipping c_header_compiles_as_c89_and_cpp: cc/c++ is not installed");
        return;
    }
    let tables = edited_tables();
    let rendered = render_client_drawing(
        &tables,
        ClientDrawingFormat::CHeader,
        &ClientDrawingExportOptions::all(),
    )
    .expect("render C header");
    assert!(!rendered.contents.contains("//"), "C89 comments only");
    let temp = TempDir::new("c-header");
    fs::write(temp.path.join("client_drawing.h"), &rendered.contents).expect("write header");
    let c_source = temp.path.join("check.c");
    fs::write(
        &c_source,
        "#include \"client_drawing.h\"\nint main(void) { return EO_NPC_DRAWING[0].id == 1 ? 0 : 1; }\n",
    )
    .expect("write C source");
    let c_object = temp.path.join("check.o");
    let status = Command::new("cc")
        .args(["-std=c89", "-pedantic", "-c"])
        .arg(&c_source)
        .arg("-I")
        .arg(&temp.path)
        .arg("-o")
        .arg(&c_object)
        .status()
        .expect("run cc");
    assert!(status.success(), "C89 compilation failed");

    let cpp_source = temp.path.join("check.cpp");
    fs::write(
        &cpp_source,
        "#include \"client_drawing.h\"\nint main() { return EO_NPC_DRAWING[0].id == 1 ? 0 : 1; }\n",
    )
    .expect("write C++ source");
    let cpp_object = temp.path.join("check-cpp.o");
    let status = Command::new("c++")
        .args(["-std=c++17", "-pedantic", "-c"])
        .arg(&cpp_source)
        .arg("-I")
        .arg(&temp.path)
        .arg("-o")
        .arg(&cpp_object)
        .status()
        .expect("run c++");
    assert!(status.success(), "C++ compilation failed");
}

#[test]
fn rust_module_compiles_as_a_library() {
    if !tool_available("rustc") {
        eprintln!("skipping rust_module_compiles_as_a_library: rustc is not installed");
        return;
    }
    let tables = edited_tables();
    let rendered = render_client_drawing(
        &tables,
        ClientDrawingFormat::Rust,
        &ClientDrawingExportOptions::all(),
    )
    .expect("render Rust");
    let temp = TempDir::new("rust-module");
    let source = temp.path.join("client_drawing.rs");
    fs::write(&source, &rendered.contents).expect("write Rust module");
    let out = temp.path.join("libclient_drawing.rlib");
    let status = Command::new("rustc")
        .args(["--edition", "2021", "--crate-type=lib"])
        .arg(&source)
        .arg("-o")
        .arg(&out)
        .status()
        .expect("run rustc");
    assert!(status.success(), "Rust module compilation failed");
}

#[test]
fn gold_export_matches_golden_files() {
    let tables = ClientTables::defaults_03x();
    let mut categories = BTreeSet::new();
    categories.insert(ClientCategory::Gold);
    let options = ClientDrawingExportOptions {
        categories,
        changed_only: false,
    };
    for (format, golden) in [
        (
            ClientDrawingFormat::Json,
            include_str!("snapshots/client-drawing-gold.json"),
        ),
        (
            ClientDrawingFormat::Ini,
            include_str!("snapshots/client-drawing-gold.ini"),
        ),
        (
            ClientDrawingFormat::Toml,
            include_str!("snapshots/client-drawing-gold.toml"),
        ),
        (
            ClientDrawingFormat::CHeader,
            include_str!("snapshots/client-drawing-gold.h"),
        ),
        (
            ClientDrawingFormat::Rust,
            include_str!("snapshots/client-drawing-gold.rs"),
        ),
    ] {
        let rendered = render_client_drawing(&tables, format, &options).expect("render gold");
        assert_eq!(rendered.contents, golden, "golden drift for {format:?}");
    }
}
