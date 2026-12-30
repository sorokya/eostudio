# EO Studio

A source-controlled data studio for Endless Online, written in Rust and built on
[bevel](https://github.com/sorokya/bevel).

- [Importing data files](docs/importing.md): bring in an existing server or client
- [File formats](docs/file-formats.md): the files EO Studio reads and writes, and what is in them
- [Your own fields](docs/custom-fields.md): add fields, item types and map layers for your server

See [DESIGN.md](DESIGN.md) for the architecture, project format and roadmap, and
[docs/milestones](docs/milestones) for the milestone plans.

## Building

EO Studio needs Rust 1.89 or newer. [bevel](../bevel) is a path dependency beside this
repository, so clone both side by side:

```sh
git clone https://github.com/sorokya/bevel
git clone https://github.com/sorokya/eostudio
cd eostudio
cargo build --release -p eostudio -p eostudio-cli
cargo run -p eostudio
```

This works on Windows, macOS and Linux. The release binaries are `target/release/eostudio`
and `target/release/eostudio-cli` (`eostudio.exe` and `eostudio-cli.exe` on Windows).
Game data is not included. `cargo xtask testdata` unpacks your own test archives into
`target/testdata` for the tests that need them; without it those tests skip with a message.
`cargo xtask check` runs the development checks.

## Releases

Tagged releases provide prebuilt archives for Linux (x86-64 and arm64), macOS (Intel and
Apple silicon) and Windows (x86-64) on
[GitHub Releases](https://github.com/sorokya/eostudio/releases). `eostudio-cli` is a
separate download from the app in each release.

The Linux archive includes the desktop entry and hicolor icons under `share/`; copy them
to `~/.local/share` as described in [docs/release.md](docs/release.md). That file also
covers the unsigned macOS binary, the Windows zip, and how to make a release.
