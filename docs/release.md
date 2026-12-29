# Release packaging

EO Studio ships from the Cargo workspace as two binaries: the GUI app
`eostudio` and the headless `eostudio-cli` (DESIGN.md D22).

## Release profile

`Cargo.toml` defines:

```toml
[profile.release]
lto = "thin"
codegen-units = 1
strip = true
```

`cargo build --release -p eostudio -p eostudio-cli` produces the stripped
optimised binaries. For profiling with symbols, `cargo build --profile
release-debug` uses the same optimisations with `strip = false` and `debug = 1`.

## Icon and version

- The application icon is the brush painting the crescent moon, drawn by
  `tools/app-icon.py` into `crates/eostudio/assets/eostudio-{16,24,32,48,64,128,256}.png`
  and `eostudio.ico` (16, 24, 32, 48 and 256 pixels).
- `crates/eostudio/src/art.rs` embeds the sizes the app shows: 16×16 in the main
  window caption (`FormBuilder::icon`), 256×256 as the OS taskbar/Alt+Tab icon
  (`FormBuilder::taskbar_icon`; Windows' large icon goes up to 256 and X11/Wayland
  use one picture scaled by the desktop), 64×64 in Help > About, and 32×32 as the
  website favicon.
- `crates/eostudio/assets/eostudio.ico` is embedded in the Windows executable by
  `crates/eostudio/build.rs` when `windres` is on PATH. No extra Cargo dependency
  is used; if `windres` is missing the build warns and keeps the default
  executable icon.
- `eostudio --version` prints the Cargo package version and licence, and
  Help > About EO Studio shows the same version and licence (MIT, `LICENSE`).

## Distributing

```sh
cargo xtask dist
```

This builds the release binaries and writes them to `target/dist/`:

- Linux (host triple, for example `eostudio-0.1.0-x86_64-unknown-linux-gnu.tar.gz`):
  `eostudio`, `eostudio-cli`, `LICENSE` and `README.md` under one
  `eostudio-<version>-<target>/` directory.
- Windows (`eostudio-0.1.0-x86_64-pc-windows-gnu.zip`) is built too when the
  `x86_64-pc-windows-gnu` rustup target and the mingw-w64 linker
  (`x86_64-w64-mingw32-gcc`, or `CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER`)
  are installed. Otherwise `dist` prints a skip message and does not install
  toolchains.

The schema presets are compiled into the binaries with `include_str!` in
`eostudio-core/src/schema/presets.rs`, so no preset/schema files are needed at
runtime; project schemas are copied into each project on creation. The app
fonts and all UI art are embedded in the binaries too. `LICENSE` and
`README.md` are included in every archive.

## Performance checks (DESIGN.md §8)

`cargo xtask perf` runs the ignored performance tests serially in the release
profile against the real unpacked test data (`cargo xtask testdata`; tests skip
with a message when the data is missing). The §8 table is covered by:

| Measure | Test | Budget |
|---|---|---|
| Open project to interactive shell | `shell::perf_project_open` | < 1000 ms |
| Open a map tab | `maps::perf_open_map_tab` | < 100 ms |
| Map pan frame at 1920×1080 | `maps::perf_map_pan_1080p` | ≤ 16.7 ms/frame |
| Idle repaint/timer wakeups | `shell::perf_idle_requests_no_redraw_or_timers` | 0 while nothing animates |
| Save after one edit | `shell::perf_save_after_one_edit_writes_one_file` | one file; < 100 ms |

`cargo xtask check` runs the same release perf step with warning-only budgets
(unless `EOSTUDIO_PERF_STRICT=1` is set).
