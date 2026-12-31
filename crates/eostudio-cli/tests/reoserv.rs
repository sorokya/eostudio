//! CLI tests for the REOSERV import/export/round-trip commands.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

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
            "eostudio-cli-reoserv-{label}-{}-{nanos}-{counter}",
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

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_eostudio-cli")
}

fn run(args: &[&str]) -> Output {
    Command::new(binary())
        .args(args)
        .output()
        .expect("run eostudio-cli")
}

const ARENAS_RON: &[u8] = b"// Arena rounds\r\n(\r\n  arenas: [\r\n    (\r\n      map: 46,\r\n      rate: 90,\r\n      block: 4,\r\n      spawns: [\r\n        ( from: ( x: 11, y: 44 ), to: ( x: 12, y: 24 ) ), \r\n        ( from: ( x: 13, y: 44 ), to: ( x: 12, y: 17 ) ), \r\n      ]\r\n    ),\r\n  ]\r\n)\r\n";

#[test]
fn import_export_and_roundtrip_a_standalone_arenas_ron_keeps_bytes() {
    let temp = TempDir::new("standalone");
    let source = temp.path.join("Arenas.ron");
    fs::write(&source, ARENAS_RON).expect("write Arenas.ron");
    let project = temp.path.join("project");
    let out = temp.path.join("out");
    let import_loss = temp.path.join("import-loss.json");
    let export_loss = temp.path.join("export-loss.json");
    let rt_loss = temp.path.join("rt-loss.json");

    let output = run(&[
        "import",
        "reoserv",
        source.to_str().unwrap(),
        project.to_str().unwrap(),
        "--loss-json",
        import_loss.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "import failed:\n{stdout}\n{stderr}"
    );
    assert!(stdout.contains("arenas=1"), "{stdout}");
    assert!(
        !project.join("passthrough").exists(),
        "Arenas.ron is parsed, not kept as a template"
    );
    let import_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&import_loss).expect("import loss"))
            .expect("json");
    assert_eq!(import_json["mode"], "import", "{import_json}");

    let output = run(&[
        "export",
        "reoserv",
        project.to_str().unwrap(),
        out.to_str().unwrap(),
        "--loss-json",
        export_loss.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "export failed:\n{stdout}\n{stderr}"
    );
    let exported = fs::read_to_string(out.join("config/Arenas.ron")).expect("exported Arenas.ron");
    assert!(
        exported.starts_with("// "),
        "export has a format comment: {exported}"
    );
    assert!(exported.contains("map: 46,"), "{exported}");
    assert!(exported.contains("rate: 90,"), "{exported}");
    assert!(exported.contains("block: 4,"), "{exported}");
    assert!(
        exported.contains("( from: ( x: 11, y: 44 ), to: ( x: 12, y: 24 ) )"),
        "{exported}"
    );
    let export_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&export_loss).expect("export loss"))
            .expect("json");
    assert_eq!(export_json["mode"], "export", "{export_json}");

    // Round-trip a standalone file through a fresh temp project.
    let before = fs::read(&source).expect("source bytes");
    let output = run(&[
        "roundtrip",
        "reoserv",
        source.to_str().unwrap(),
        "--loss-json",
        rt_loss.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "roundtrip failed:\n{stdout}\n{stderr}"
    );
    assert!(stdout.contains("0 differing/missing/extra"), "{stdout}");
    assert!(
        stdout.contains("| config/Arenas.ron | identical |"),
        "{stdout}"
    );
    assert_eq!(fs::read(&source).expect("source bytes after"), before);
    let rt_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&rt_loss).expect("rt loss")).expect("json");
    assert_eq!(rt_json["mode"], "roundtrip", "{rt_json}");
    assert_eq!(
        rt_json["summary"]["total"], 0,
        "no loss for an exact round trip: {rt_json}"
    );
}

#[test]
fn import_vanilla_builtin_arenas_option_and_export_reoserv_target() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping: server test data is missing");
        return;
    };
    let temp = TempDir::new("builtin");
    let project = temp.path.join("project");
    let output = run(&[
        "import",
        "vanilla",
        server.to_str().unwrap(),
        project.to_str().unwrap(),
        "--builtin-arenas",
    ]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "import failed:\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("arenas=5"),
        "built-in arenas imported:\n{stdout}"
    );
    let manifest = fs::read_to_string(project.join("eostudio.toml")).expect("manifest");
    assert!(manifest.contains("[targets.reoserv]"), "{manifest}");

    let out = temp.path.join("out");
    let output = run(&[
        "export",
        "reoserv",
        project.to_str().unwrap(),
        out.to_str().unwrap(),
        "--allow-errors",
    ]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "export failed:\n{stdout}\n{stderr}"
    );
    assert!(out.join("config/Arenas.ron").is_file());
    let text = fs::read_to_string(out.join("config/Arenas.ron")).expect("Arenas.ron");
    for map_id in [46, 137, 138, 183, 184] {
        assert!(text.contains(&format!("map: {map_id},")), "{text}");
    }
    assert!(out.join("data/maps").is_dir() || out.join("maps").is_dir());
    assert!(out.join("data/pub").is_dir() || out.join("pub").is_dir());

    // The same project builds through the REOSERV target.
    let output = run(&[
        "build",
        project.to_str().unwrap(),
        "reoserv",
        "--allow-errors",
    ]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "build failed:\n{stdout}\n{stderr}");
    assert!(
        stdout.contains("built target `reoserv` (reoserv)"),
        "{stdout}"
    );
    let build_out = project.join("build/reoserv");
    assert!(build_out.join("config/Arenas.ron").is_file());
    assert_eq!(
        fs::read(build_out.join("config/Arenas.ron")).expect("built arenas"),
        fs::read(out.join("config/Arenas.ron")).expect("exported arenas")
    );
}

#[test]
fn import_reoserv_reads_a_folder_with_local_override() {
    let temp = TempDir::new("folder");
    let source = temp.path.join("reoserv");
    fs::create_dir_all(source.join("config")).expect("mkdir config");
    fs::write(source.join("config/Arenas.ron"), ARENAS_RON).expect("base ron");
    let local = br#"(
  arenas: [
    (
      map: 47,
      rate: 30,
      block: 2,
      spawns: [ ( from: ( x: 1, y: 2 ), to: ( x: 3, y: 4 ) ) ]
    )
  ]
)
"#;
    fs::write(source.join("config/Arenas.local.ron"), local).expect("local ron");
    let project = temp.path.join("project");
    let out = temp.path.join("out");
    let before = fs::read(source.join("config/Arenas.ron")).expect("base bytes");
    let output = run(&[
        "import",
        "reoserv",
        source.to_str().unwrap(),
        project.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "import failed:\n{stdout}\n{stderr}"
    );
    assert!(stdout.contains("arenas=1"), "{stdout}");

    let output = run(&[
        "export",
        "reoserv",
        project.to_str().unwrap(),
        out.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "export failed:\n{stdout}\n{stderr}"
    );
    let text = fs::read_to_string(out.join("config/Arenas.ron")).expect("exported");
    assert!(text.contains("map: 47,"), "{text}");
    assert!(text.contains("rate: 30,"), "{text}");
    assert!(text.contains("block: 2,"), "{text}");
    assert!(
        text.contains("from: ( x: 1, y: 2 ), to: ( x: 3, y: 4 )"),
        "{text}"
    );
    assert!(
        !text.contains("46"),
        "base arena is replaced by local: {text}"
    );
    assert_eq!(
        fs::read(source.join("config/Arenas.ron")).expect("base bytes after"),
        before
    );
}

#[test]
fn reoserv_build_and_export_use_checked_output_safety() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping: server test data is missing");
        return;
    };
    let temp = TempDir::new("safety");
    let project = temp.path.join("project");
    let output = run(&[
        "import",
        "vanilla",
        server.to_str().unwrap(),
        project.to_str().unwrap(),
        "--builtin-arenas",
    ]);
    assert!(
        output.status.success(),
        "import failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let manifest_path = project.join("eostudio.toml");
    let original_manifest = fs::read_to_string(&manifest_path).expect("manifest");
    let set_reoserv_output = |output: &str| {
        let text = original_manifest.replace(
            "output = \"build/reoserv\"",
            &format!("output = \"{output}\""),
        );
        assert_ne!(text, original_manifest, "reoserv target is in the manifest");
        fs::write(&manifest_path, text).expect("write manifest");
    };

    // A .git output folder is refused for the REOSERV target even with consent.
    set_reoserv_output(".git");
    let git_dir = project.join(".git");
    fs::create_dir_all(&git_dir).expect("git dir");
    fs::write(git_dir.join("config"), b"original").expect("git config");
    let output = run(&[
        "build",
        project.to_str().unwrap(),
        "reoserv",
        "--allow-outside",
        "--allow-errors",
    ]);
    assert!(!output.status.success(), "build into .git must fail");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Choose another folder, for example build/vanilla."),
        "{stderr}"
    );
    assert_eq!(fs::read(git_dir.join("config")).unwrap(), b"original");

    // An outside folder needs --allow-outside on build, then succeeds.
    let outside = temp.path.join("outside-build");
    fs::create_dir_all(&outside).expect("outside dir");
    set_reoserv_output(&outside.to_string_lossy());
    let output = run(&[
        "build",
        project.to_str().unwrap(),
        "reoserv",
        "--allow-errors",
    ]);
    assert!(!output.status.success(), "outside build must need consent");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--allow-outside"), "{stderr}");
    assert!(!outside.join("config/Arenas.ron").exists());
    let output = run(&[
        "build",
        project.to_str().unwrap(),
        "reoserv",
        "--allow-errors",
        "--allow-outside",
    ]);
    assert!(
        output.status.success(),
        "outside build failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(outside.join("config/Arenas.ron").is_file());

    // Export refuses a .git folder and writes to an outside folder through the
    // checked writer (the CLI output folder is explicit consent).
    let output = run(&[
        "export",
        "reoserv",
        project.to_str().unwrap(),
        project.join("build/.git").to_str().unwrap(),
    ]);
    assert!(!output.status.success(), "export into .git must fail");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Choose another folder, for example build/vanilla."),
        "{stderr}"
    );
    let outside_export = temp.path.join("outside-export");
    let output = run(&[
        "export",
        "reoserv",
        project.to_str().unwrap(),
        outside_export.to_str().unwrap(),
        "--allow-outside",
        "--allow-errors",
        "--loss-json",
        temp.path.join("loss.json").to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "outside export failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(outside_export.join("config/Arenas.ron").is_file());
    assert!(temp.path.join("loss.json").is_file());
}
