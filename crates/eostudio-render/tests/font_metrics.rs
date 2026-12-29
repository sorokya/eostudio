//! Compares the GUI renderer's MS Sans Serif and Arial strikes with the widths
//! and heights logged by the original clients' reference captures.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use eostudio_render::gui::{GuiFonts, TextRenderer};
use serde_json::Value;

const SANS: &[u8] = include_bytes!("../../../../bevel/assets/fonts/wine-ms-sans-serif.bvf");
const ARIAL: &[u8] = include_bytes!("../../../../bevel/assets/fonts/bevel-arial-metric.bvf");

#[derive(Default)]
struct Stats {
    records: usize,
    bold: usize,
    width_sum: i64,
    width_worst: i64,
    width_worst_text: String,
    height_sum: i64,
    height_worst: i64,
}

impl Stats {
    fn add(&mut self, width_delta: i64, height_delta: i64, bold: bool, text: &str) {
        self.records += 1;
        self.bold += usize::from(bold);
        self.width_sum += width_delta;
        if width_delta.abs() >= self.width_worst.abs() {
            self.width_worst = width_delta;
            self.width_worst_text = text.chars().take(28).collect();
        }
        self.height_sum += height_delta;
        if height_delta.abs() > self.height_worst.abs() {
            self.height_worst = height_delta;
        }
    }

    fn merge(&mut self, other: &Self) {
        self.records += other.records;
        self.bold += other.bold;
        self.width_sum += other.width_sum;
        if other.width_worst.abs() > self.width_worst.abs() {
            self.width_worst = other.width_worst;
            self.width_worst_text = other.width_worst_text.clone();
        }
        self.height_sum += other.height_sum;
        if other.height_worst.abs() > self.height_worst.abs() {
            self.height_worst = other.height_worst;
        }
    }
}

fn scan_folder(folder: &Path, fonts: &GuiFonts, stats: &mut BTreeMap<(String, i32), Stats>) {
    let mut files: Vec<PathBuf> = fs::read_dir(folder)
        .expect("read reference folder")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
        .filter(|path| path.file_name().and_then(|name| name.to_str()) != Some("index.json"))
        .collect();
    files.sort();
    for path in files {
        let text = fs::read_to_string(&path).expect("read capture JSON");
        let records: Value = serde_json::from_str(&text).expect("capture JSON");
        let Some(records) = records.as_array() else {
            continue;
        };
        for record in records {
            if record.get("kind").and_then(Value::as_str) != Some("text") {
                continue;
            }
            let (Some(text), Some(face), Some(size)) = (
                record.get("text").and_then(Value::as_str),
                record.get("face").and_then(Value::as_str),
                record.get("size").and_then(Value::as_i64),
            ) else {
                continue;
            };
            let (Some(width), Some(rec_height)) = (
                record.get("w").and_then(Value::as_i64),
                record.get("h").and_then(Value::as_i64),
            ) else {
                continue;
            };
            let size = size as i32;
            let (regular_width, regular_height) = fonts.measure(text, face, size);
            let (bold_width, bold_height) = fonts.measure_weight(text, face, size, true);
            let regular_delta = i64::from(regular_width) - width;
            let bold_delta = i64::from(bold_width) - width;
            // The recorder logs face/size/color/underline but not the separate
            // GDI bold flag used by 0.0.28's help heading (it only appears in
            // that screen's four bold records). Compare against the closest
            // of the two strikes and report which one matched when regular
            // does not.
            let (width_delta, our_height, is_bold) =
                if regular_delta == 0 || regular_delta.abs() <= bold_delta.abs() {
                    (regular_delta, i64::from(regular_height), false)
                } else {
                    (bold_delta, i64::from(bold_height), true)
                };
            let height_delta = our_height - rec_height;
            stats.entry((face.to_owned(), size)).or_default().add(
                width_delta,
                height_delta,
                is_bold,
                text,
            );
        }
    }
}

fn print_table(title: &str, stats: &BTreeMap<(String, i32), Stats>) {
    println!("\n{title}");
    println!(
        "{:<14} {:>4} {:>6} {:>5} {:>10} {:>6} {:>10} {:>6}  worst",
        "face", "size", "count", "bold", "width avg", "worst", "height avg", "worst"
    );
    for ((face, size), stats) in stats {
        let n = stats.records.max(1) as f64;
        println!(
            "{face:<14} {size:>4} {:>6} {:>5} {:>+10.3} {:>+6} {:>+10.3} {:>+6}  {:?}",
            stats.records,
            stats.bold,
            stats.width_sum as f64 / n,
            stats.width_worst,
            stats.height_sum as f64 / n,
            stats.height_worst,
            stats.width_worst_text
        );
    }
}

#[test]
#[ignore = "reads the git-ignored target/gui-reference captures; run with --ignored --nocapture"]
fn compare_fonts_with_recorded_text_metrics() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    // A worktree's target folder has no captures by default; point this at the
    // checkout that owns target/gui-reference* when running from one.
    let root = std::env::var_os("EOSTUDIO_GUI_REFERENCE_ROOT")
        .map(PathBuf::from)
        .unwrap_or(workspace);
    let folders = [
        ("0.3.29K", root.join("target/gui-reference")),
        ("0.0.28", root.join("target/gui-reference-0.0.28")),
    ];
    if folders.iter().all(|(_, folder)| !folder.is_dir()) {
        println!(
            "skipping font metric comparison: no target/gui-reference folders in {}",
            root.display()
        );
        return;
    }
    let fonts = GuiFonts::new(SANS, ARIAL).expect("fonts");
    let mut combined: BTreeMap<(String, i32), Stats> = BTreeMap::new();
    for (label, folder) in &folders {
        if !folder.is_dir() {
            println!("skipping {label}: {} is missing", folder.display());
            continue;
        }
        let mut stats = BTreeMap::new();
        scan_folder(folder, &fonts, &mut stats);
        for (key, entry) in &stats {
            combined.entry(key.clone()).or_default().merge(entry);
        }
        print_table(&format!("{label} ({})", folder.display()), &stats);
    }
    print_table("both client versions", &combined);
}
