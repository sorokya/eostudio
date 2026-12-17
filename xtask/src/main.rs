//! Development tasks for EO Studio. Run with `cargo xtask <command>`.

use std::{
    env, fs,
    io::copy,
    path::{Path, PathBuf},
    process::{self, Command},
};

use anyhow::{Context, Result, bail};

const USAGE: &str = "\
usage: cargo xtask <command>

commands:
  testdata  unpack the server and client test archives into target/testdata
  check     run fmt, clippy, tests, the wasm build and the perf step
  perf      run the ignored performance-budget tests serially";

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error:#}");
        process::exit(1);
    }
}

fn run() -> Result<()> {
    match env::args().nth(1).as_deref() {
        Some("testdata") => testdata(),
        Some("check") => check(),
        Some("perf") => perf(),
        Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            Ok(())
        }
        Some(other) => bail!("unknown command `{other}`\n\n{USAGE}"),
        None => bail!("missing command\n\n{USAGE}"),
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in the workspace root")
        .to_path_buf()
}

fn home_dir() -> Result<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .context(
            "cannot find the home directory; set HOME or EOSTUDIO_SERVER_ZIP / EOSTUDIO_CLIENT_ZIP",
        )
}

fn archive_path(env_var: &str, default_name: &str) -> Result<PathBuf> {
    if let Some(path) = env::var_os(env_var) {
        return Ok(PathBuf::from(path));
    }
    Ok(home_dir()?.join("Downloads").join(default_name))
}

fn testdata() -> Result<()> {
    let root = workspace_root().join("target/testdata");
    let server_zip = archive_path("EOSTUDIO_SERVER_ZIP", "eodata.zip")?;
    let client_zip = archive_path("EOSTUDIO_CLIENT_ZIP", "EOzipped028.zip")?;
    unpack(&server_zip, &root.join("server"))?;
    unpack(&client_zip, &root.join("client"))?;
    Ok(())
}

fn unpack(archive_path: &Path, dest: &Path) -> Result<()> {
    let file = fs::File::open(archive_path)
        .with_context(|| format!("cannot open archive {}", archive_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .with_context(|| format!("cannot read archive {}", archive_path.display()))?;
    fs::create_dir_all(dest).with_context(|| format!("cannot create {}", dest.display()))?;
    let mut files = 0;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .with_context(|| format!("cannot read entry {index} of {}", archive_path.display()))?;
        let name = entry.name().to_owned();
        let Some(relative) = entry.enclosed_name() else {
            bail!("unsafe path `{name}` in archive {}", archive_path.display());
        };
        let output = dest.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&output)
                .with_context(|| format!("cannot create {}", output.display()))?;
            continue;
        }
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        let mut out = fs::File::create(&output)
            .with_context(|| format!("cannot create {}", output.display()))?;
        copy(&mut entry, &mut out)
            .with_context(|| format!("cannot extract `{name}` to {}", output.display()))?;
        files += 1;
    }
    println!(
        "unpacked {files} files from {} into {}",
        archive_path.display(),
        dest.display()
    );
    Ok(())
}

fn check() -> Result<()> {
    cargo_step("fmt", &["fmt", "--all", "--check"])?;
    cargo_step(
        "clippy",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    cargo_step(
        "clippy gpu",
        &[
            "clippy",
            "-p",
            "eostudio-render",
            "--features",
            "gpu",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    cargo_step("test", &["test", "--workspace"])?;
    cargo_step(
        "test gpu",
        &["test", "-p", "eostudio-render", "--features", "gpu"],
    )?;

    const WASM_TARGET: &str = "wasm32-unknown-unknown";
    if !wasm_target_installed(WASM_TARGET)? {
        bail!(
            "the {WASM_TARGET} target is not installed; install it with: rustup target add {WASM_TARGET}"
        );
    }
    cargo_step(
        "wasm build",
        &[
            "build",
            "--target",
            WASM_TARGET,
            "-p",
            "eostudio-render",
            "-p",
            "eostudio-core",
            "-p",
            "eostudio-egf",
            "-p",
            "eostudio-formats",
            "-p",
            "eostudio-quest",
        ],
    )?;
    // Perf budgets are advisory during `check` unless explicitly strict.
    let strict = env::var("EOSTUDIO_PERF_STRICT").is_ok_and(|value| value == "1");
    if strict {
        perf_steps(&[])
    } else {
        perf_steps(&[("EOSTUDIO_PERF_WARN_ONLY", "1")])
    }
}

fn perf() -> Result<()> {
    perf_steps(&[])
}

fn perf_steps(envs: &[(&str, &str)]) -> Result<()> {
    cargo_step_env(
        "perf",
        &[
            "test",
            "--workspace",
            "--",
            "--ignored",
            "--test-threads=1",
            "--nocapture",
            "perf",
        ],
        envs,
    )?;
    cargo_step_env(
        "perf gpu",
        &[
            "test",
            "-p",
            "eostudio-render",
            "--features",
            "gpu",
            "--",
            "--ignored",
            "--test-threads=1",
            "--nocapture",
            "gpu::tests::perf",
        ],
        envs,
    )
}

fn cargo_step(name: &str, args: &[&str]) -> Result<()> {
    cargo_step_env(name, args, &[])
}

fn cargo_step_env(name: &str, args: &[&str], envs: &[(&str, &str)]) -> Result<()> {
    println!("==> {name}: cargo {}", args.join(" "));
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .args(args)
        .current_dir(workspace_root())
        .envs(envs.iter().copied())
        .status()
        .with_context(|| format!("cannot run `cargo {}`", args.join(" ")))?;
    if !status.success() {
        bail!(
            "{name} failed (`cargo {}` exited with {status})",
            args.join(" ")
        );
    }
    Ok(())
}

fn wasm_target_installed(target: &str) -> Result<bool> {
    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let output = Command::new(rustc)
        .args(["--print", "sysroot"])
        .output()
        .context("cannot run rustc --print sysroot")?;
    if !output.status.success() {
        bail!("`rustc --print sysroot` failed with {}", output.status);
    }
    let sysroot = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    Ok(sysroot
        .join("lib/rustlib")
        .join(target)
        .join("lib")
        .is_dir())
}
