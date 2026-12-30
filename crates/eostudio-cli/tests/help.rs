//! Tests for command help, usage errors and dash-leading arguments.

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
            "eostudio-cli-help-{label}-{}-{nanos}-{counter}",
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

fn run_in(cwd: Option<&PathBuf>, args: &[&str]) -> Output {
    let mut command = Command::new(binary());
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    command.args(args).output().expect("run eostudio-cli")
}

fn run(args: &[&str]) -> Output {
    run_in(None, args)
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

const COMMANDS: &[&[&str]] = &[
    &["new"],
    &["import"],
    &["import", "vanilla"],
    &["import", "client"],
    &["import", "eoserv"],
    &["import", "deep"],
    &["export"],
    &["export", "vanilla"],
    &["export", "client"],
    &["export", "eoserv"],
    &["export", "deep"],
    &["export", "client-drawing"],
    &["build"],
    &["migrate-db"],
    &["roundtrip"],
    &["roundtrip", "vanilla"],
    &["roundtrip", "client"],
    &["roundtrip", "eoserv"],
    &["roundtrip", "deep"],
    &["schema-update"],
    &["validate"],
    &["survey"],
    &["gui-check"],
    &["gui-compare"],
    &["gui-export"],
    &["merge-ids"],
    &["help"],
];

fn assert_help(args: &[&str]) -> String {
    let output = run(args);
    assert!(
        output.status.success(),
        "{args:?} failed with {:?}\nstdout:\n{}\nstderr:\n{}",
        output.status.code(),
        stdout(&output),
        stderr(&output)
    );
    let text = stdout(&output);
    assert!(
        stderr(&output).is_empty(),
        "{args:?} wrote to stderr: {}",
        stderr(&output)
    );
    assert!(
        text.starts_with("usage: "),
        "{args:?} help has no usage:\n{text}"
    );
    assert!(
        text.contains("-h, --help"),
        "{args:?} help omits -h/--help:\n{text}"
    );
    assert!(
        text.contains("examples:"),
        "{args:?} help has no examples:\n{text}"
    );
    assert!(
        text.contains("(default:"),
        "{args:?} help has no option defaults:\n{text}"
    );
    text
}

#[test]
fn every_command_has_help_from_its_own_table() {
    let overview_output = run(&["--help"]);
    assert!(overview_output.status.success());
    let overview = stdout(&overview_output);
    assert!(overview.starts_with("usage: "), "{overview}");
    let short_output = run(&["-h"]);
    assert!(short_output.status.success());
    assert_eq!(overview, stdout(&short_output));
    for command in COMMANDS {
        let joined = command.join(" ");
        assert!(
            overview.contains(&joined),
            "overview is missing command `{joined}`:\n{overview}"
        );
        let mut flag_args = command.to_vec();
        flag_args.push("--help");
        let flag_help = assert_help(&flag_args);
        let mut short_args = command.to_vec();
        short_args.push("-h");
        assert_eq!(
            flag_help,
            assert_help(&short_args),
            "{joined}: -h differs from --help"
        );
        let mut help_args = vec!["help"];
        help_args.extend_from_slice(command);
        assert_eq!(
            flag_help,
            assert_help(&help_args),
            "`help {joined}` differs from `{joined} --help`"
        );
    }
    let import_help = assert_help(&["import", "--help"]);
    for format in ["vanilla", "client", "eoserv", "deep", "reoserv"] {
        assert!(
            import_help.contains(&format!("import {format}")),
            "import help is missing `{format}`:\n{import_help}"
        );
    }
    let export_help = assert_help(&["export", "--help"]);
    for format in [
        "vanilla",
        "client",
        "eoserv",
        "deep",
        "reoserv",
        "client-drawing",
    ] {
        assert!(
            export_help.contains(&format!("export {format}")),
            "export help is missing `{format}`:\n{export_help}"
        );
    }
    let roundtrip_help = assert_help(&["roundtrip", "--help"]);
    for format in ["vanilla", "client", "eoserv", "deep", "reoserv"] {
        assert!(
            roundtrip_help.contains(&format!("roundtrip {format}")),
            "roundtrip help is missing `{format}`:\n{roundtrip_help}"
        );
    }
}

#[test]
fn help_anywhere_writes_nothing_and_exits_zero() {
    let temp = TempDir::new("read-only");
    let output = run_in(Some(&temp.path), &["new", "--help"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        fs::read_dir(&temp.path).expect("read temp").count(),
        0,
        "`new --help` must not create a project or folder"
    );

    let missing = temp.path.join("does-not-exist");
    let missing_text = missing.to_string_lossy().into_owned();
    let target = temp.path.join("target");
    let target_text = target.to_string_lossy().into_owned();
    let output = run(&["import", "eoserv", &missing_text, &target_text, "--help"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("import eoserv"));
    assert!(!target.exists(), "help must not create the target project");
    assert!(!missing.exists(), "help must not create anything");

    let out = temp.path.join("out");
    let out_text = out.to_string_lossy().into_owned();
    let output = run(&["export", "deep", &missing_text, &out_text, "-h"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("export deep"));
    assert!(!out.exists(), "help must not create the output folder");
    assert_eq!(
        fs::read_dir(&temp.path).expect("read temp").count(),
        0,
        "help wrote files into the working folder"
    );
}

#[test]
fn unknown_commands_and_options_exit_two_with_a_help_hint() {
    let output = run(&["bogus"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("unknown command"),
        "{}",
        stderr(&output)
    );
    assert!(stderr(&output).contains("--help"), "{}", stderr(&output));

    let option_cases: &[(&[&str], &str)] = &[
        (&["new", "--bogus"], "new"),
        (&["import", "--bogus"], "import"),
        (
            &["import", "vanilla", "src", "project", "--bogus"],
            "import vanilla",
        ),
        (
            &["export", "vanilla", "project", "out", "--bogus"],
            "export vanilla",
        ),
        (
            &["export", "client-drawing", "project", "out", "--bogus"],
            "export client-drawing",
        ),
        (
            &["roundtrip", "vanilla", "src", "--bogus"],
            "roundtrip vanilla",
        ),
        (&["schema-update", "project", "--bogus"], "schema-update"),
        (&["validate", "project", "--bogus"], "validate"),
        (&["build", "project", "--all", "--bogus"], "build"),
        (&["survey", "server", "client", "--bogus"], "survey"),
        (&["gui-check", "--bogus"], "gui-check"),
        (&["gui-compare", "--bogus"], "gui-compare"),
        (&["gui-export", "--bogus"], "gui-export"),
    ];
    for (args, command) in option_cases {
        let output = run(args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?} should be a usage error:\nstdout:\n{}\nstderr:\n{}",
            stdout(&output),
            stderr(&output)
        );
        let message = stderr(&output);
        assert!(message.contains("unknown option"), "{args:?}: {message}");
        assert!(
            message.contains(&format!("eostudio-cli {command} --help")),
            "{args:?} hint is missing for `{command}`: {message}"
        );
    }
}

#[test]
fn dash_leading_file_arguments_are_unknown_options() {
    let temp = TempDir::new("dash");
    let cases: &[(&[&str], &str)] = &[
        (&["new", "-project"], "-project"),
        (&["import", "vanilla", "-src", "project"], "-src"),
        (&["import", "vanilla", "src", "-project"], "-project"),
        (&["export", "vanilla", "-project", "out"], "-project"),
        (&["export", "vanilla", "project", "-out"], "-out"),
        (&["roundtrip", "vanilla", "-src"], "-src"),
        (&["schema-update", "-project"], "-project"),
        (&["validate", "-project"], "-project"),
        (&["build", "-project", "--all"], "-project"),
        (&["migrate-db", "-db", "map.json"], "-db"),
        (&["survey", "-server", "client"], "-server"),
        (&["gui-check", "-folder"], "-folder"),
        (&["gui-compare", "-reference"], "-reference"),
        (&["gui-export", "-project", "out"], "-project"),
    ];
    for (args, argument) in cases {
        let output = run_in(Some(&temp.path), args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?} should be a usage error:\nstdout:\n{}\nstderr:\n{}",
            stdout(&output),
            stderr(&output)
        );
        let message = stderr(&output);
        assert!(
            message.contains(&format!("unknown option `{argument}`")),
            "{args:?}: {message}"
        );
        assert!(message.contains("--help"), "{args:?}: {message}");
    }
    assert_eq!(
        fs::read_dir(&temp.path).expect("read temp").count(),
        0,
        "rejected dash arguments must not create anything"
    );

    let output = run_in(Some(&temp.path), &["new", "./-project"]);
    assert!(
        output.status.success(),
        "`./-project` should be accepted as a path:\n{}",
        stderr(&output)
    );
    assert!(temp.path.join("-project").join("eostudio.toml").is_file());
}

#[test]
fn merge_ids_keeps_its_error_exit_code_and_has_help() {
    let output = run(&["merge-ids"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "missing merge-ids arguments must keep exit code 1:\n{}",
        stderr(&output)
    );
    let temp = TempDir::new("merge");
    let base = temp.path.join("base.toml");
    let ours = temp.path.join("ours.toml");
    let theirs = temp.path.join("theirs.toml");
    let output = run(&[
        "merge-ids",
        &base.to_string_lossy(),
        &ours.to_string_lossy(),
        &theirs.to_string_lossy(),
    ]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "a merge-ids input error must keep exit code 1:\n{}",
        stderr(&output)
    );
}
