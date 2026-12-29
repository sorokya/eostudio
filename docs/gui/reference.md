# Client GUI reference

This document describes how the reference captures of the original 0.3.29K client are made, the format of the
captures, and the screens and states covered. The captures themselves contain game data and are written only to
`target/gui-reference/` (git-ignored); the changes to a copy of eo-verity that produce them are in
[reference.patch](reference.patch).

## How the reference is made

1. **Copy of the client.** `eo-verity` (read only) is copied to
   `~/.cache/eostudio-build/gui-reference/eo-verity`. Only that copy is built and changed.
2. **Data.** The 0.3.29K client's data files (including `data/dat013.edf`, `gfx/gfx026.egf` and the `verity/fonts`
   folder) are placed in `assets/` beside the built program. The client's `config/setup.ini` points at
   `127.0.0.1:1` (a closed loopback port) with fullscreen off. `Endless.exe` is an empty placeholder, as the
   platform entry creates it: only its name is checked.
3. **Build.** The 0.3.29K client is built natively with CMake and g++ (the machine has no clang):

   ```sh
   cmake -S client -B build/client-native-debug -G Ninja -DCMAKE_BUILD_TYPE=Debug \
     -DCMAKE_C_COMPILER=gcc -DCMAKE_CXX_COMPILER=g++ -DVERITY_UNINIT_PROBE= \
     -DVERITY_GUARD_ALLOW_LAN=OFF -DVERITY_OPERATOR_BUILD=OFF -DVERITY_DESKTOP_CLIENT=OFF \
     -DVERITY_TEST_HOOKS=ON -DVERITY_CLIENT_GAME=OFF -DVERITY_CLIENT_GAME_0329K=ON \
     -DVERITY_SDL3=ON -DVERITY_CLIENT_TOOL=$PWD/build/bootstrap/bin/verity-clientdev \
     -DVERITY_CLIENT_PROBE=OFF -DVERITY_CLIENT_TESTS=OFF
   nice -n 19 ionice -c 3 cmake --build build/client-native-debug --target verity_client_0329k --parallel 4
   ```

   `verity-clientdev` (for the `.dfm` form generator) is built from the bootstrap preset. `client/cmake/SDL3.cmake`
   uses the system SDL3 when one is installed and falls back to the pinned release otherwise.
4. **Run.** The driver runs inside the built program under SDL's offscreen video driver and dummy audio driver, with
   `VERITY_RANDOM_SEED=1` and frozen time. It writes the pictures and records directly to
   `/home/sorokya/Projects/EO/eostudio/target/gui-reference/`.
5. **Pictures.** The offscreen 640 x 480 surface is saved as a BMP and converted to PNG with `magick`.

## Record format

Each `<screen>-<state>.json` is a JSON array of drawing calls in the order they were made onto the offscreen
surface. The records have a `kind` and a `map_scene` flag (true for calls that belong to the map view: tiles,
shadows, map objects, items, npcs, players, effects, map overlays and the map's own screen tints).

| Kind | Fields |
|---|---|
| `blit` | `x`, `y`, `w`, `h`, `src` `[left, top, right, bottom]` in the source, `transparent` (a colour key was in use), `key` (`[low, high]`), `stretch` (`Blt`), `mirror_lr`, `mirror_ud`, `source` |
| `alpha` | `x`, `y`, `w`, `h`, `src`, `level` (0-255), `source` |
| `fill` | `x`, `y`, `w`, `h`, `color` (`#rrggbb`, from the DirectDraw/TColor fill) |
| `text` | `x`, `y`, `w`, `h`, `text`, `face`, `size`, `color` (`#rrggbb`), `underline` |
| `shape` | `shape` (`rect`, `roundrect`, `line`, `polyline`, `draw`), geometry and colours as drawn by `TCanvas`/`Blt` |

`source` is `{ "file": "gfxNNN.egf", "library": N, "resource": id, "surface": "..." }` for a surface loaded from an
EGF resource, or `{ "surface": "...", "composed": true }` for a surface composed at run time. The source is recorded
when a bitmap resource is loaded onto a surface; the driver names the surfaces it creates or composes itself.

`index.json` lists every file with its screen, state, the invented contents it shows and what was hovered.

## Known limits

See the final section of this document (to be filled as the stages complete).
