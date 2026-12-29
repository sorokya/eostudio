# EO Studio

A source-controlled data studio for Endless Online, written in Rust and built on
[bevel](../bevel).

See [DESIGN.md](DESIGN.md) for the architecture, project format and roadmap, and
[docs/milestones](docs/milestones) for the milestone plans.

## Build and run

```sh
cargo xtask testdata
cargo run -p eostudio
cargo xtask check
```

## Linux desktop entry and icons

The Linux package from `cargo xtask dist` includes `share/applications/eostudio.desktop`
and the icons under `share/icons/hicolor/*/apps/eostudio.png`. Run these from the extracted
package folder to make them available to your user (nothing is installed automatically):

```sh
mkdir -p ~/.local/share/applications ~/.local/share/icons
cp share/applications/eostudio.desktop ~/.local/share/applications/
cp -r share/icons/hicolor ~/.local/share/icons/
```

The entry runs `eostudio`, so the binary must be on your `PATH`. See
[docs/release.md](docs/release.md) for details.
