#![cfg(not(target_arch = "wasm32"))]
//! M2.3 verification: rebuild every test EGF and check it with our own reader,
//! eo-verity's C++ PeResources parser, and `winedump -j resource`.

use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use eostudio_egf::{EgfWriteOptions, read_egf, write_egf};

const HARNESS: &str = r#"
#include <verity/res/PeResources.h>
#include <cstdint>
#include <cstdio>
#include <fstream>
#include <iterator>
#include <vector>

int main(int argc, char** argv)
{
    if (argc != 3) {
        std::fprintf(stderr, "usage: harness <input.egf> <output.bin>\n");
        return 2;
    }
    std::ifstream in(argv[1], std::ios::binary);
    if (!in) return 3;
    std::vector<std::uint8_t> bytes((std::istreambuf_iterator<char>(in)),
                                     std::istreambuf_iterator<char>());
    verity::res::PeResources resources(std::move(bytes));
    if (resources.error() != verity::res::PeError::None) {
        std::fprintf(stderr, "PeResources error: %s\n",
                     verity::res::DescribePeError(resources.error()));
        return 4;
    }
    const auto ids = resources.Ids(verity::res::kResourceTypeBitmap);
    std::ofstream out(argv[2], std::ios::binary);
    if (!out) return 5;
    for (std::uint16_t id : ids) {
        const auto span = resources.Find(verity::res::kResourceTypeBitmap, id);
        const std::uint32_t id32 = id;
        const std::uint32_t size = static_cast<std::uint32_t>(span.size());
        out.write(reinterpret_cast<const char*>(&id32), 4);
        out.write(reinterpret_cast<const char*>(&size), 4);
        if (!span.empty()) out.write(reinterpret_cast<const char*>(span.data()), span.size());
    }
    if (!out) return 6;
    return 0;
}
"#;

fn scratch_dir() -> PathBuf {
    let dir = env::var_os("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/egf-verification")
        });
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

fn compile_cpp_harness(scratch: &Path) -> Option<PathBuf> {
    let eo_verity = env::var_os("EO_VERITY")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../..")
                .join("eo-verity")
        });
    let header = eo_verity.join("platform/include/verity/res/PeResources.h");
    let source = eo_verity.join("platform/src/res/PeResources.cpp");
    if !header.exists() || !source.exists() {
        eprintln!(
            "skipping C++ PeResources harness: {} or {} is missing",
            header.display(),
            source.display()
        );
        return None;
    }
    let harness_source = scratch.join("egf_harness.cpp");
    fs::write(&harness_source, HARNESS).expect("write harness source");
    let binary = scratch.join("egf_harness");
    let include = eo_verity.join("platform/include");
    let output = Command::new("c++")
        .arg("-std=c++20")
        .arg("-O2")
        .arg("-I")
        .arg(&include)
        .arg(&harness_source)
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output();
    match output {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("skipping C++ PeResources harness: system `c++` is missing");
            None
        }
        Err(error) => panic!("cannot run c++: {error}"),
        Ok(output) if !output.status.success() => panic!(
            "compiling the C++ PeResources harness failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
        Ok(_) => Some(binary),
    }
}

fn winedump_available() -> bool {
    match Command::new("winedump")
        .arg("-h")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("skipping winedump checks: `winedump` is missing");
            false
        }
        Err(error) => panic!("cannot run winedump: {error}"),
    }
}

fn check_with_harness(harness: &Path, egf: &Path, output: &Path) -> Vec<(u32, Vec<u8>)> {
    let status = Command::new(harness)
        .arg(egf)
        .arg(output)
        .status()
        .expect("run C++ harness");
    assert!(
        status.success(),
        "C++ harness failed on {} with {status}",
        egf.display()
    );
    let bytes = fs::read(output).expect("read harness output");
    let mut cursor = 0usize;
    let mut resources = Vec::new();
    while cursor < bytes.len() {
        assert!(cursor + 8 <= bytes.len(), "truncated harness output");
        let id = u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().unwrap());
        let size = u32::from_le_bytes(bytes[cursor + 4..cursor + 8].try_into().unwrap()) as usize;
        cursor += 8;
        assert!(cursor + size <= bytes.len(), "truncated harness payload");
        resources.push((id, bytes[cursor..cursor + size].to_vec()));
        cursor += size;
    }
    resources
}

fn check_with_winedump(path: &Path, expected: usize) -> Result<(), String> {
    let mut child = Command::new("winedump")
        .arg("-j")
        .arg("resource")
        .arg(path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot spawn winedump: {error}"))?;
    let stdout = child.stdout.take().expect("winedump stdout pipe");
    let mut reader = BufReader::new(stdout);
    let mut line = Vec::new();
    let mut count = 0usize;
    loop {
        line.clear();
        let read = reader
            .read_until(b'\n', &mut line)
            .map_err(|error| format!("reading winedump output: {error}"))?;
        if read == 0 {
            break;
        }
        if line
            .windows(b"BITMAP Name=".len())
            .any(|window| window == b"BITMAP Name=")
        {
            count += 1;
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("waiting for winedump: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "winedump exited with {}:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    if count != expected {
        return Err(format!(
            "winedump listed {count} RT_BITMAP resources, expected {expected}"
        ));
    }
    Ok(())
}

#[test]
fn every_egf_rebuilds_and_verifies() {
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping: client test data is missing");
        return;
    };
    let gfx = client.join("gfx");
    if !gfx.exists() {
        eprintln!("skipping: client gfx folder is missing");
        return;
    }
    let mut files: Vec<PathBuf> = fs::read_dir(&gfx)
        .expect("read gfx dir")
        .map(|entry| entry.expect("dir entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "egf"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 25);

    let scratch = scratch_dir();
    let harness = compile_cpp_harness(&scratch);
    let have_winedump = winedump_available();

    let mut rebuilt_files: Vec<(PathBuf, usize)> = Vec::new();
    for (index, path) in files.iter().enumerate() {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .expect("egf filename");
        let original = fs::read(path).expect("read original egf");
        let contents =
            read_egf(&original).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let rebuilt = write_egf(&contents.bitmaps, EgfWriteOptions::default())
            .unwrap_or_else(|error| panic!("write {}: {error}", path.display()));

        let again =
            read_egf(&rebuilt).unwrap_or_else(|error| panic!("read rebuilt {name}: {error}"));
        assert_eq!(again.bitmaps, contents.bitmaps, "{name}: bitmap mismatch");
        assert!(
            again.dropped.is_empty(),
            "{name}: rebuilt file has dropped content: {:?}",
            again.dropped
        );

        let rebuilt_path = scratch.join(name);
        fs::write(&rebuilt_path, &rebuilt).expect("write rebuilt egf");

        if let Some(harness) = &harness {
            let harness_output = scratch.join(format!("{name}.resources"));
            let resources = check_with_harness(harness, &rebuilt_path, &harness_output);
            assert_eq!(
                resources, contents.bitmaps,
                "{name}: C++ PeResources mismatch"
            );
            let _ = fs::remove_file(harness_output);
        }

        println!(
            "egf size {name}: original {} bytes, rebuilt {} bytes",
            original.len(),
            rebuilt.len()
        );
        if have_winedump {
            rebuilt_files.push((rebuilt_path, contents.bitmaps.len()));
        } else {
            let _ = fs::remove_file(&rebuilt_path);
        }
        let _ = index;
    }

    if have_winedump {
        let workers = std::thread::available_parallelism()
            .map(|value| value.get())
            .unwrap_or(1)
            .min(8)
            .min(rebuilt_files.len().max(1));
        let next = AtomicUsize::new(0);
        let failures = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, Ordering::SeqCst);
                        let Some((path, expected)) = rebuilt_files.get(index) else {
                            break;
                        };
                        if let Err(error) = check_with_winedump(path, *expected) {
                            failures
                                .lock()
                                .unwrap()
                                .push(format!("{}: {error}", path.display()));
                        }
                    }
                });
            }
        });
        let failures = failures.into_inner().unwrap();
        assert!(
            failures.is_empty(),
            "winedump failures:\n{}",
            failures.join("\n")
        );
        for (path, _) in &rebuilt_files {
            let _ = fs::remove_file(path);
        }
    }
}
