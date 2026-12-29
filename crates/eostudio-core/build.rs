use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn collect(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, root, out);
        } else if path.extension().and_then(|x| x.to_str()) == Some("toml") {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if rel != "removed.toml" {
                out.push((rel, path));
            }
        }
    }
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let overlay = manifest.join("presets/gui-0.0.28");
    println!("cargo:rerun-if-changed={}", overlay.display());
    let mut files = Vec::new();
    collect(&overlay, &overlay, &mut files);
    let mut source = String::from("static OVERLAY_FILES: &[BuiltinFile] = &[\n");
    for (rel, path) in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        source.push_str(&format!(
            "    BuiltinFile {{ path: {:?}, text: include_str!({:?}) }},\n",
            rel,
            path.display().to_string()
        ));
    }
    source.push_str("];\n");
    let removed = overlay.join("removed.toml");
    if removed.is_file() {
        println!("cargo:rerun-if-changed={}", removed.display());
        source.push_str(&format!(
            "const REMOVED_TEXT: Option<&str> = Some(include_str!({:?}));\n",
            removed.display().to_string()
        ));
    } else {
        source.push_str("const REMOVED_TEXT: Option<&str> = None;\n");
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("gui_overlays.rs");
    fs::write(out, source).unwrap();
}
