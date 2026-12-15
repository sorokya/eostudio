//! Headless binary (DESIGN.md D22): import, export, validate, build and round-trip checks.

const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
usage: eostudio-cli <command> [options]

options:
  -V, --version  print the version
  -h, --help     print this help";

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("-V" | "--version") => println!("eostudio-cli {VERSION}"),
        Some("-h" | "--help") | None => println!("{USAGE}"),
        Some(other) => {
            eprintln!("error: unknown argument `{other}`\n\n{USAGE}");
            std::process::exit(2);
        }
    }
}
