//! Embeds `assets/eostudio.ico` (16, 24, 32, 48 and 256 pixels, made by
//! `tools/app-icon.py`) as the Windows executable icon when a resource compiler
//! is available: `windres` for the GNU target, or `rc.exe`/`llvm-rc` for the
//! MSVC target. Uses only tools the C++ toolchain ships (no new Rust
//! dependency); other targets do nothing.

use std::env;
use std::fs;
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
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        embed_msvc(&icon, &out_dir);
    } else {
        let target = env::var("TARGET").unwrap_or_default();
        embed_windres(&icon, &out_dir, &target);
    }
}

fn embed_windres(icon: &Path, out_dir: &Path, target: &str) {
    let object = out_dir.join("eostudio_icon.o");
    let mut candidates = Vec::new();
    if let Some(explicit) = env::var_os("WINDRES") {
        candidates.push(PathBuf::from(explicit));
    }
    let prefixed = if target.starts_with("x86_64") {
        Some("x86_64-w64-mingw32-windres")
    } else if target.starts_with("i686") {
        Some("i686-w64-mingw32-windres")
    } else if target.starts_with("aarch64") {
        Some("aarch64-w64-mingw32-windres")
    } else {
        None
    };
    if let Some(prefixed) = prefixed {
        candidates.push(PathBuf::from(prefixed));
    }
    candidates.push(PathBuf::from("windres"));

    let mut failures = Vec::new();
    for candidate in candidates {
        let result = Command::new(&candidate)
            .arg("--input")
            .arg(icon)
            .arg("--output")
            .arg(&object)
            .arg("--output-format=coff")
            .status();
        match result {
            Ok(status) if status.success() => {
                println!("cargo:rustc-link-arg-bins={}", link_arg(&object));
                return;
            }
            Ok(status) => failures.push(format!("{}: exited with {status}", candidate.display())),
            Err(error) => failures.push(format!("{}: {error}", candidate.display())),
        }
    }
    println!(
        "cargo:warning=could not embed {} as the Windows executable icon ({}); the executable will use the default icon",
        icon.display(),
        failures.join("; ")
    );
}

fn embed_msvc(icon: &Path, out_dir: &Path) {
    let script = out_dir.join("eostudio_icon.rc");
    let escaped = icon
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    if let Err(error) = fs::write(&script, format!("1 ICON \"{escaped}\"\n")) {
        println!(
            "cargo:warning=could not write {} ({error}); the Windows executable will use the default icon",
            script.display()
        );
        return;
    }
    let resource = out_dir.join("eostudio_icon.res");
    let mut candidates = Vec::new();
    if let Some(explicit) = env::var_os("RC") {
        candidates.push(PathBuf::from(explicit));
    }
    for name in ["llvm-rc", "rc"] {
        if let Some(found) = find_in_path(name)
            && !candidates.contains(&found)
        {
            candidates.push(found);
        }
    }
    if let Some(found) = program_files_llvm_rc()
        && !candidates.contains(&found)
    {
        candidates.push(found);
    }
    for found in windows_sdk_rc_files() {
        if !candidates.contains(&found) {
            candidates.push(found);
        }
    }

    let mut failures = Vec::new();
    for candidate in candidates {
        let result = Command::new(&candidate)
            .arg("/nologo")
            .arg("/fo")
            .arg(&resource)
            .arg(&script)
            .status();
        match result {
            Ok(status) if status.success() => {
                println!("cargo:rustc-link-arg-bins={}", link_arg(&resource));
                return;
            }
            Ok(status) => failures.push(format!("{}: exited with {status}", candidate.display())),
            Err(error) => failures.push(format!("{}: {error}", candidate.display())),
        }
    }
    let detail = if failures.is_empty() {
        "no rc.exe or llvm-rc was found".to_owned()
    } else {
        failures.join("; ")
    };
    println!(
        "cargo:warning=could not embed {} as the Windows executable icon ({detail}); the executable will use the default icon",
        icon.display()
    );
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    let names = [format!("{name}.exe"), name.to_owned()];
    for dir in env::split_paths(&path) {
        for candidate in &names {
            let full = dir.join(candidate);
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
}

fn program_files_llvm_rc() -> Option<PathBuf> {
    for key in ["ProgramFiles", "ProgramFiles(x86)"] {
        let Some(root) = env::var_os(key) else {
            continue;
        };
        for name in ["llvm-rc.exe", "llvm-rc"] {
            let candidate = PathBuf::from(&root).join("LLVM").join("bin").join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn windows_sdk_rc_files() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for key in ["WindowsSdkVerBinPath", "WindowsSdkBinPath", "WindowsSdkDir"] {
        let Some(dir) = env::var_os(key) else {
            continue;
        };
        let dir = PathBuf::from(dir);
        for candidate in [
            dir.join("x64").join("rc.exe"),
            dir.join("x86").join("rc.exe"),
            dir.join("bin").join("x64").join("rc.exe"),
            dir.join("rc.exe"),
        ] {
            if candidate.is_file() && !candidates.contains(&candidate) {
                candidates.push(candidate);
            }
        }
    }
    if let Some(base) = env::var_os("ProgramFiles(x86)").or_else(|| env::var_os("ProgramFiles")) {
        let bin = PathBuf::from(base)
            .join("Windows Kits")
            .join("10")
            .join("bin");
        if let Ok(entries) = fs::read_dir(&bin) {
            let mut versions: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.is_dir())
                .collect();
            versions.sort();
            versions.reverse();
            for version in versions {
                for arch in ["x64", "x86", "arm64"] {
                    let candidate = version.join(arch).join("rc.exe");
                    if candidate.is_file() && !candidates.contains(&candidate) {
                        candidates.push(candidate);
                    }
                }
            }
        }
    }
    candidates
}

fn link_arg(path: &Path) -> String {
    path.display().to_string()
}
