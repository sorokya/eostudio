//! Development tasks for EO Studio. Run with `cargo xtask <command>`.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{self, Command},
};

use anyhow::{Context, Result, bail};

mod site;

const USAGE: &str = "\
usage: cargo xtask <command>

commands:
  testdata        unpack the server and client test archives into target/testdata
  check           run fmt, clippy, tests, the wasm and Windows checks and the perf step
  perf            run the ignored performance-budget tests serially
  verify-fixtures <root>
                  verify every shared project fixture under <root> and print what checked
  site capture [--list] [name...]
                  make the website captures into site/media
  site check      check website files, picture sizes, links and media
  site build      check and copy the website to target/site
  site publish    build and write target/site as one commit on gh-pages";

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
        Some("verify-fixtures") => verify_fixtures(env::args().nth(2)),
        Some("site") => {
            let root = workspace_root();
            site::run(&mut env::args().skip(2), &root)
        }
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
        std::io::copy(&mut entry, &mut out)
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
    with_fixture_run(|fixture_root| {
        let envs = [("EOSTUDIO_TEST_FIXTURE_ROOT", fixture_root)];
        cargo_step_env("test", &["test", "--workspace"], &envs)?;
        cargo_step_env(
            "test gpu",
            &["test", "-p", "eostudio-render", "--features", "gpu"],
            &envs,
        )?;
        // bevel is a path dependency, so its own workspace tests (the dock snapshots, theme
        // parts and examples) must pass too; run them in bevel's checkout.
        let bevel_dir = workspace_root()
            .join("../bevel")
            .canonicalize()
            .context("cannot find the sibling bevel workspace at ../bevel")?;
        cargo_step_dir(
            "bevel test",
            &bevel_dir,
            &["test", "--workspace", "--locked"],
            &envs,
        )?;

        const WASM_TARGET: &str = "wasm32-unknown-unknown";
        if !target_installed(WASM_TARGET)? {
            bail!(
                "the {WASM_TARGET} target is not installed; install it with: rustup target add {WASM_TARGET}"
            );
        }
        cargo_step_env(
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
            &envs,
        )?;
        cargo_step_dir(
            "bevel wasm",
            &bevel_dir,
            &[
                "clippy",
                "-p",
                "bevel",
                "--all-targets",
                "--all-features",
                "--locked",
                "--target",
                WASM_TARGET,
                "--",
                "-D",
                "warnings",
            ],
            &envs,
        )?;
        if target_installed(WINDOWS_TARGET)? {
            cargo_step_env(
                "windows",
                &[
                    "check",
                    "--target",
                    WINDOWS_TARGET,
                    "-p",
                    "eostudio",
                    "-p",
                    "eostudio-cli",
                ],
                &envs,
            )?;
        } else {
            println!(
                "skipping windows check: target {WINDOWS_TARGET} is not installed (run `rustup target add {WINDOWS_TARGET}` to enable it)"
            );
        }
        // Perf budgets are advisory during `check` unless explicitly strict.
        let strict = env::var("EOSTUDIO_PERF_STRICT").is_ok_and(|value| value == "1");
        let mut perf_envs = vec![("EOSTUDIO_TEST_FIXTURE_ROOT", fixture_root)];
        if !strict {
            perf_envs.push(("EOSTUDIO_PERF_WARN_ONLY", "1"));
        }
        perf_steps(&perf_envs)
    })
}

const WINDOWS_TARGET: &str = "x86_64-pc-windows-gnu";

fn perf() -> Result<()> {
    with_fixture_run(|fixture_root| perf_steps(&[("EOSTUDIO_TEST_FIXTURE_ROOT", fixture_root)]))
}

/// Verifies every shared fixture manifest in `root` without modifying or removing
/// anything. Fails when the root is unreadable, has no fixtures, or any file changed.
fn verify_fixtures(root: Option<String>) -> Result<()> {
    let root = PathBuf::from(root.context("verify-fixtures needs a fixture root path")?);
    let verified = eostudio_testdata::fixture::verify_all_manifests(&root)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    if verified.is_empty() {
        bail!("no fixtures found under {}", root.display());
    }
    for fixture in verified {
        println!(
            "verified fixture `{}`: {} files, combined hash {}",
            fixture.name, fixture.files, fixture.hash
        );
    }
    Ok(())
}

/// Runs the test steps with a fresh shared fixture root and proves afterwards that every
/// fixture variant kept its recorded per-file hashes.
fn with_fixture_run<T>(steps: impl FnOnce(&str) -> Result<T>) -> Result<T> {
    let temp = env::temp_dir();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let root = temp.join(format!(
        "eostudio-test-fixture-run-{}-{nanos}",
        process::id()
    ));
    eostudio_testdata::fixture::sweep_stale_roots(&temp, "eostudio-test-fixture-run-", &root);
    let lease = eostudio_testdata::fixture::RootLease::acquire(&root)
        .with_context(|| format!("cannot create fixture root {}", root.display()))?;
    let root_text = root.to_string_lossy().into_owned();
    let result = steps(&root_text);
    let verify = eostudio_testdata::fixture::verify_all_manifests(&root).map(|_| ());
    drop(lease);
    let cleanup = if root.exists() {
        fs::remove_dir_all(&root)
            .with_context(|| format!("cannot remove fixture root {}", root.display()))
    } else {
        Ok(())
    };
    match (result, verify, cleanup) {
        (Ok(value), Ok(()), Ok(())) => Ok(value),
        (Err(error), Ok(()), Ok(())) => Err(error),
        (Ok(_), Err(error), Ok(())) => Err(anyhow::anyhow!(error)),
        (Ok(_), Ok(()), Err(error)) => Err(error),
        (Ok(_), Err(verify), Err(cleanup)) => Err(anyhow::anyhow!(
            "{verify}; cleanup also failed: {cleanup:#}"
        )),
        (Err(error), verification, cleanup) => {
            if let Err(verify) = verification {
                eprintln!("fixture hash check failed: {verify}");
            }
            if let Err(cleanup) = cleanup {
                eprintln!("fixture cleanup failed: {cleanup:#}");
            }
            Err(error)
        }
    }
}

fn perf_steps(envs: &[(&str, &str)]) -> Result<()> {
    cargo_step_env(
        "perf",
        &[
            "test",
            "--release",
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
            "--release",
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
    cargo_step_dir(name, &workspace_root(), args, envs)
}

fn cargo_step_dir(name: &str, dir: &Path, args: &[&str], envs: &[(&str, &str)]) -> Result<()> {
    println!("==> {name}: cargo {}", args.join(" "));
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .args(args)
        .current_dir(dir)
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

fn target_installed(target: &str) -> Result<bool> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_run_verifies_and_removes_its_root() {
        let seen = std::cell::RefCell::new(None);
        with_fixture_run(|root| {
            let root_path = PathBuf::from(root);
            let fixture = root_path.join("sample");
            fs::create_dir_all(&fixture).context("create fixture")?;
            fs::write(fixture.join("file.toml"), b"ok").context("write fixture")?;
            eostudio_testdata::fixture::write_manifest(
                &fixture,
                &root_path.join("sample.manifest"),
            )
            .map_err(|error| anyhow::anyhow!(error))?;
            *seen.borrow_mut() = Some(root_path);
            Ok::<(), anyhow::Error>(())
        })
        .expect("fixture run passes");
        let root = seen.into_inner().expect("root recorded");
        assert!(!root.exists(), "fixture root removed");
    }

    #[test]
    fn fixture_run_fails_when_a_fixture_changes() {
        let seen = std::cell::RefCell::new(None);
        let error = with_fixture_run(|root| {
            let root_path = PathBuf::from(root);
            let fixture = root_path.join("sample");
            fs::create_dir_all(&fixture).context("create fixture")?;
            fs::write(fixture.join("file.toml"), b"ok").context("write fixture")?;
            eostudio_testdata::fixture::write_manifest(
                &fixture,
                &root_path.join("sample.manifest"),
            )
            .map_err(|error| anyhow::anyhow!(error))?;
            fs::write(fixture.join("file.toml"), b"changed").context("change fixture")?;
            *seen.borrow_mut() = Some(root_path);
            Ok::<(), anyhow::Error>(())
        })
        .expect_err("changed fixture fails");
        assert!(error.to_string().contains("changed"), "{error}");
        let root = seen.into_inner().expect("root recorded");
        assert!(!root.exists(), "fixture root removed after failed check");
    }

    #[test]
    fn verify_fixtures_reports_each_fixture_without_deleting() {
        let temp = env::temp_dir().join(format!(
            "eostudio-xtask-verify-{}-{}",
            process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos())
        ));
        let fixture = temp.join("client");
        fs::create_dir_all(&fixture).expect("fixture dir");
        fs::write(fixture.join("file.toml"), b"ok").expect("fixture file");
        eostudio_testdata::fixture::write_manifest(&fixture, &temp.join("client.manifest"))
            .expect("manifest");
        let root = temp.to_string_lossy().into_owned();
        verify_fixtures(Some(root.clone())).expect("verify passes");
        assert!(fixture.exists(), "verify does not delete");
        fs::write(fixture.join("file.toml"), b"changed").expect("change");
        let error = verify_fixtures(Some(root)).expect_err("changed fixture fails");
        assert!(error.to_string().contains("changed"), "{error}");
        assert!(fixture.exists(), "failed verify does not delete");
        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn verify_fixtures_fails_for_missing_or_empty_roots() {
        let temp = env::temp_dir().join(format!(
            "eostudio-xtask-empty-{}-{}",
            process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos())
        ));
        fs::create_dir_all(&temp).expect("empty root");
        let error = verify_fixtures(Some(temp.to_string_lossy().into_owned()))
            .expect_err("empty root fails");
        assert!(error.to_string().contains("no fixtures"), "{error}");
        let missing = temp.join("missing");
        assert!(verify_fixtures(Some(missing.to_string_lossy().into_owned())).is_err());
        let _ = fs::remove_dir_all(&temp);
    }
}
