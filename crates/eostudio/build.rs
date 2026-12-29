//! Embeds `assets/eostudio.ico` (16, 24, 32, 48 and 256 pixels, made by
//! `tools/app-icon.py`) as the Windows executable icon when a resource compiler
//! is available. Uses only the toolchain's `windres` (no new Rust dependency);
//! other targets do nothing.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/eostudio.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let icon = manifest.join("assets/eostudio.ico");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap_or_default());
    let object = out_dir.join("eostudio_icon.o");

    let explicit = env::var_os("WINDRES").map(PathBuf::from);
    let target = env::var("TARGET").unwrap_or_default();
    let prefixed = if target.starts_with("x86_64") {
        Some(PathBuf::from("x86_64-w64-mingw32-windres"))
    } else if target.starts_with("i686") {
        Some(PathBuf::from("i686-w64-mingw32-windres"))
    } else if target.starts_with("aarch64") {
        Some(PathBuf::from("aarch64-w64-mingw32-windres"))
    } else {
        None
    };
    let mut candidates = Vec::new();
    if let Some(explicit) = explicit {
        candidates.push(explicit);
    }
    if let Some(prefixed) = prefixed {
        candidates.push(prefixed);
    }
    candidates.push(PathBuf::from("windres"));

    let Some(windres) = candidates.into_iter().find(|candidate| {
        Command::new(candidate)
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
    }) else {
        println!(
            "cargo:warning=windres was not found; the Windows executable will use the default icon"
        );
        return;
    };
    let status = Command::new(&windres)
        .arg("--input")
        .arg(&icon)
        .arg("--output")
        .arg(&object)
        .arg("--output-format=coff")
        .status();
    match status {
        Ok(status) if status.success() => {
            println!("cargo:rustc-link-arg-bins={}", link_arg(&object));
        }
        Ok(status) => println!(
            "cargo:warning={} failed ({status}); the Windows executable will use the default icon",
            windres.display()
        ),
        Err(error) => println!(
            "cargo:warning=cannot run {}: {error}; the Windows executable will use the default icon",
            windres.display()
        ),
    }
}

fn link_arg(path: &Path) -> String {
    path.display().to_string()
}
