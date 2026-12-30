# AGENTS.md

Rules for contributors and coding agents working on EO Studio. Read [DESIGN.md](DESIGN.md) first.
The [documentation index](docs/README.md) lists everything else.

## Project

EO Studio is a source-controlled data studio for Endless Online, written in Rust and built
on **[bevel](https://github.com/sorokya/bevel)** (a path dependency in `../bevel`), our retro Win32-style UI toolkit. It edits every
server and client data file, imports and exports three formats (Vanilla, EOSERV, Deep), and
renders graphics the way the game client does.

Workspace: edition 2024, resolver 3, MIT licence. Crates are listed in DESIGN.md §3.1.

## Reference code (read-only, never modify unless your task says so)

Clone these next to this repository. Code comments cite them by these paths.

| Path | Use it for |
|---|---|
| [`../bevel`](https://github.com/sorokya/bevel) | the UI toolkit: `docs/book/`, `DESIGN.md`, `examples/` (especially `mapper`, `ide`, `workbench`, `datadesk`) |
| [`../eo-verity`](https://github.com/ExileStudios/eo-verity) | the original client and server rebuilt. Rendering truth: `client/game-0.3.29k/`. Data formats: `server/src/game/`, `docs/server/EOSERV_IMPORT.md`, `client/tools/assets/Egf.cpp` |
| [`../etheos`](https://github.com/ethanmoffat/etheos) | EOSERV: INI formats in `data/`, `config/`; EO+ quest engine in `src/quest.cpp`, `src/eoplus/` |
| [`../reoserv`](https://github.com/sorokya/reoserv) | Deep `serv_*.epf` loaders in `src/utils/load_*_file.rs`; eolib usage |

Cite your source in a comment where you copy a format or a rule, for example
`// eo-verity server/src/game/Shopvalues.cpp:23-80`.

## Rules

- **Projects made with a released version must keep opening in later versions.** Formats that were
  never released can change freely.
- **Stay inside your task's scope.** If you find something out of scope that needs doing,
  write it under "Follow-ups" in your final report. Do not do it.
- **bevel changes** are allowed only when your task says so. Follow `../bevel/AGENTS.md`, and
  describe the gap and the change in the commit message and your report.
- No `unwrap()`/`expect()` on data from files. Malformed input returns an error with the file
  and offset. Use `thiserror` in library crates and `anyhow` only in binaries.
- The wasm-clean crates (`eostudio-core`, `-egf`, `-formats`, `-quest`) must not use threads,
  `std::process` or direct filesystem access outside the `Fs` trait.
- Serialisation is canonical: stable field order, no timestamps, deterministic output. Running
  the same export twice gives identical bytes.
- Every format reader has a writer and a round-trip test.
- `docs/` holds what users and contributors need later. Plans, reviews and progress notes don't go into
  the repository. In documents, link other projects with permalinks to a commit.
- Tests that need the real game data use `eostudio_testdata::path()` and skip with a message
  when the data is missing. **Never commit game data, and never copy it into the repo.**
- No new dependencies beyond those your task names without saying why in your report.

## Commands

```sh
cargo xtask testdata     # unpack ~/Downloads/eodata.zip and EOzipped028.zip into target/testdata
cargo xtask check        # fmt --check, clippy -D warnings, tests, wasm build, perf (warn-only budgets)
cargo xtask perf         # ignored perf tests, serially with --nocapture; asserts budgets
cargo run -p eostudio-cli -- roundtrip vanilla target/testdata/server
cargo run -p eostudio    # the app
```

Perf budgets are advisory in `cargo xtask check` (overruns print warnings and do not fail);
run with `EOSTUDIO_PERF_STRICT=1` to enforce them there. `cargo xtask perf` enforces them.

App tests live under `crates/eostudio/src/tests/`: shared fixtures and helpers are in
`harness.rs`, and each area has its own module (for example `shell.rs`, `records.rs`,
`maps.rs`, `npcs.rs`, `schema_driven.rs`, `schema_driven_m49.rs`, `tour.rs`). Add new app
tests to the matching area module, never to a single big file; use
`save_app_screenshot` from `harness.rs` for review screenshots (it writes into
`$EOSTUDIO_REVIEW_DIR` or `target/review/`, so keep names unique because tests run in
parallel).

A task is finished only when `cargo xtask check` passes.

## Final report (required)

End with: what changed (files), how you verified it (commands and their results), any
deviations from the task and why, and follow-ups.
