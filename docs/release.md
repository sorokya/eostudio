# Release packaging

EO Studio ships from the Cargo workspace as two binaries: the GUI app
`eostudio` and the headless `eostudio-cli` (DESIGN.md D22). Releases are built and
published by [cargo-dist](https://axodotdev.github.io/cargo-dist) 0.30.4, driven by
`dist-workspace.toml` and `.github/workflows/release.yml`.

## Release profile

`Cargo.toml` defines:

```toml
[profile.release]
lto = "thin"
codegen-units = 1
strip = true

[profile.dist]
inherits = "release"
```

cargo-dist builds with the `dist` profile. `cargo build --release -p eostudio -p
eostudio-cli` uses the same optimisations. For profiling with symbols,
`cargo build --profile release-debug` uses `strip = false` and `debug = 1`.

## Making a release

1. Bump `version` in `[workspace.package]` in the root `Cargo.toml` (every crate inherits
   it), add a section for the version to `CHANGELOG.md` (dist copies it onto the release
   page), change the version in `site/index.html`, update `README.md` if needed, and run the
   checks. The website's download links always lead to the newest release.
2. Commit the version bump.
3. Tag the commit with the version, for example `0.1.0`:

   ```sh
   git tag -m "EO Studio 0.1.0" 0.1.0
   git push origin master 0.1.0
   ```

The pushed tag runs `.github/workflows/release.yml`, which builds all targets and attaches
the archives, checksums and source tarballs to a GitHub Release for the tag. Pull requests
run the same build and upload the artifacts to the pull request run
(`pr-run-mode = "upload"`) without creating a release.

The workflow needs the sibling bevel checkout because `bevel = { path = "../bevel/crates/bevel" }`.
Every job in `release.yml` has a hand-added `./.github/actions/bevel` step, and
`dist-workspace.toml` sets `allow-dirty = ["ci"]` so dist accepts the hand-edited workflow
as generated; re-apply the steps if `release.yml` is ever regenerated. Check the configuration
with `dist generate --check` and the plan with `dist plan` (install cargo-dist 0.30.4 in a
local folder if needed, for example `cargo install cargo-dist --version 0.30.4 --locked
--root target/tools`).

To build locally for the host target:

```sh
dist build --target x86_64-unknown-linux-gnu   # or your host triple
```

With both manifests in the same workspace, dist treats `eostudio` and `eostudio-cli` as
separate apps (`[package.metadata.dist] dist = true` overrides `publish = false`). Each app
has its own archive per target; libraries and `xtask` are not distributed.

## What appears in a release

Targets (`dist-workspace.toml`):

- `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` (`.tar.xz`)
- `x86_64-apple-darwin`, `aarch64-apple-darwin` (`.tar.xz`)
- `x86_64-pc-windows-msvc` (`.zip`)

No static musl build, installers, MSI, Homebrew or npm packages are generated.

Each `eostudio-<target>` archive (for example
`eostudio-x86_64-unknown-linux-gnu.tar.xz`) contains `eostudio` (`eostudio.exe` on
Windows), `README.md`, `LICENSE` and the `share/` tree (see below). Each
`eostudio-cli-<target>` archive is a separate download with `eostudio-cli`
(`eostudio-cli.exe` on Windows), `README.md` and `LICENSE`. Every archive has a `.sha256`
checksum; unified checksum and source tarballs are also attached.

### Linux

In addition to the binary, README and LICENSE, the `eostudio` archive has:

- `share/applications/eostudio.desktop`
- `share/icons/hicolor/{16x16,24x24,32x32,48x48,64x64,128x128,256x256}/apps/eostudio.png`

cargo-dist's `include` is package-local and applies to all targets of that package, so the
same `share/` directory is present in the Windows and macOS archives too; only Linux
desktops use it.

Extract the archive and copy `share/` into `~/.local/share` (the release never installs
anything by itself):

```sh
tar xf eostudio-x86_64-unknown-linux-gnu.tar.xz
cd eostudio-x86_64-unknown-linux-gnu
mkdir -p ~/.local/share/applications ~/.local/share/icons
cp share/applications/eostudio.desktop ~/.local/share/applications/
cp -r share/icons/hicolor ~/.local/share/icons/
```

The desktop entry runs `eostudio` (so put the binary on `PATH`), names `Icon=eostudio` and
sets `StartupWMClass=eostudio`, matching the `eostudio` application id the window sets
itself. On Wayland that id is the `xdg_toplevel` app id; on X11 it is `WM_CLASS`.

Wayland window icons: winit 0.31.0-beta.5 (the pinned version) implements the window icon
on Wayland through the `xdg_toplevel_icon_manager_v1` protocol
(`xdg_toplevel_icon`). bevel sets the 256×256 picture with `Window::set_window_icon`; winit
adds it as one ARGB8888 buffer at scale 1 when the compositor advertises the protocol. If
the compositor does not offer it, winit logs a warning and no protocol icon is set, so the
desktop falls back to the `eostudio` app id, the desktop entry above and the installed
hicolor icons. On X11 the same 256×256 picture goes into `_NET_WM_ICON`.

### Windows

The Windows archives are built with MSVC (`x86_64-pc-windows-msvc`): the `eostudio`
archive has `eostudio.exe`, `README.md`, `LICENSE` and `share/`; the separate
`eostudio-cli` archive has `eostudio-cli.exe`, `README.md` and `LICENSE`.

`crates/eostudio/build.rs` embeds `assets/eostudio.ico` (16, 24, 32, 48 and 256 pixels) into
the executable using `rc.exe` from the Windows SDK or `llvm-rc` (in addition to `windres`
for GNU targets). If no resource compiler is found the build prints a warning and the
executable keeps the default icon. Release GUI builds use the Windows subsystem, so
launching `eostudio` does not open a console window; `eostudio --version` from a Command
Prompt or PowerShell attaches to the parent terminal and prints the version and licence.
`eostudio-cli` stays a console program. The binaries are not code-signed, so Windows
SmartScreen may show its unknown-publisher warning.

### macOS

The macOS `eostudio` archive is a raw `eostudio` binary in a `.tar.xz`, with `README.md`,
`LICENSE` and `share/`; the separate `eostudio-cli` archive has the CLI binary, `README.md`
and `LICENSE`. Neither is signed or notarised. After extracting the app binary, clear the
download quarantine flag or allow it from Finder:

```sh
xattr -d com.apple.quarantine ./eostudio
./eostudio
```

An `.app` bundle with the application icon is a follow-up.

## Icon and version

- The application icon is the brush painting the crescent moon, drawn by
  `tools/app-icon.py` into `crates/eostudio/assets/eostudio-{16,24,32,48,64,128,256}.png`
  and `eostudio.ico` (16, 24, 32, 48 and 256 pixels). The dist `share/` copies live in
  `crates/eostudio/share/` and are checked against the assets by a test.
- `crates/eostudio/src/art.rs` supplies the sizes the app and website capture use:
  16×16 in the main window caption (`FormBuilder::icon`), 256×256 as the OS
  taskbar/Alt+Tab icon (`FormBuilder::taskbar_icon`; Windows' large icon goes up to
  256 and X11/Wayland use one picture scaled by the desktop), 64×64 in Help > About,
  and 32×32 as the website favicon.
- `crates/eostudio/assets/eostudio.ico` is embedded in the Windows executable by
  `crates/eostudio/build.rs` on GNU and MSVC targets. No extra Cargo dependency
  is used; if the resource compiler is missing the build warns and keeps the default
  executable icon.
- `eostudio --version` prints the Cargo package version and licence, and
  Help > About EO Studio shows the same version and licence (MIT, `LICENSE`).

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
