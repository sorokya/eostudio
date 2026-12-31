# EO Studio design

How EO Studio is built and why. For using it, start at the [documentation](docs/README.md).

## 1. Goals

- **One studio for every data file** of a server and client: graphics, items, NPCs, spells, classes,
  shops, inns, skill masters, drops, talk, quests, maps, client texts, help pages and the interface.
- **Every reference is a link.** Records are shown by picture and name, never as a bare number, and
  one click opens them.
- **It looks like the game.** Rendering follows the 0.3.29K client as rebuilt in
  [eo-verity](https://github.com/ExileStudios/eo-verity).
- **Made for Git.** A project is a folder of text files that diffs and merges well.
- **Files survive.** Importing and building the same format gives the same bytes.
- **No fixed file formats.** A project's schema describes its records and files, and can be changed.
- **Fast.** Graphics are decoded when needed, and nothing is redrawn while nothing changes.

Not goals: running a game server, playing the game, and server settings without a place in the data
files, such as arenas. The import report lists what was left out.

## 2. Decisions

Comments in the code refer to these numbers.

| # | Decision |
|---|---|
| D2 | Rendering follows the 0.3.29K client. A project names the game version it builds for. |
| D3 | The interface uses [bevel](https://github.com/sorokya/bevel). Something missing in the toolkit is fixed in bevel, not worked around here. |
| D4 | From `eolib` we use only the reading and writing of EO numbers and strings. All files are written by our own code, and quests have their own lexer and parser that tolerate errors. |
| D8 | A map is one TOML file. Each layer is stored as sorted rows of the tiles that aren't empty. |
| D12 | New projects get `git init`, `.gitattributes` with the id lock merge driver, `.gitignore` and `eostudio.toml`. |
| D13 | Both quest dialects are supported: the original one (`.oqf`) and EO+ (`.eqf`). |
| D14 | Export targets have names and live in `eostudio.toml`. |
| D16 | Validation runs while you work. |
| D17 | Deleting a record that is in use warns and lists the uses. Nothing else is deleted with it. |
| D18 | Undo is per document. A change to the whole project, such as renaming a key, is one step. |
| D19 | Every coordinate field can be filled in by clicking on a map. |
| D20 | A quest NPC is an NPC whose type is Quest. Quest rules use its behavior id. |
| D22 | `eostudio-cli` does everything except editing. It is also the test tool. |
| D23 | Each project defines the binary layout of its records in schema files (§4.8). |
| D24 | The map editor has one active layer: a picture layer, the tile types, or a kind of object. Visibility is separate. |
| D25 | The dock on the right follows the active layer: pictures, tile types, or the form of the object to place. |
| D26 | Objects are painted and erased like tiles. Painting replaces what is on the tile. One stroke is one undo step. |
| D27 | The context menu of a tile switches tools, follows warps and copies from any layer there. |
| D28 | A map has two more docks: the list of its objects and its properties. |
| D29 | Right or middle drag pans, the wheel or two fingers zoom, and arrow keys do nothing. |
| D30 | No raw ids in the map editor. |
| D31 | Several spawns on one tile share one marker. |
| D32 | The Select tool selects a rectangle of tiles, which can be copied to other maps. |
| D33 | Brush and Eraser share a shape of up to 5 × 5 tiles. |
| D34 | Copying from a layer makes that layer active and loads what was there, ready to paint. |
| D35 | While painting, the cursor shows the result exactly as it will be drawn. |
| D37 | The schema decides how the editor behaves. Code never compares names or numbers from the original data. |

## 3. Architecture

### 3.1 Crates

| Crate | What it does |
|---|---|
| `eostudio-core` | Model, keys, references, loading and saving, id lock, schemas, validation, undoable edits |
| `eostudio-egf` | Reads and writes graphics files (EGF) and bitmaps |
| `eostudio-formats` | Imports and exports: original, client, EOSERV and Deep; loss reports; the schema-driven codec |
| `eostudio-quest` | Quest lexer, parser, catalog of actions and rules, completion, translation between dialects |
| `eostudio-render` | Draws maps, characters, NPCs, items and effects like the client, with wgpu |
| `eostudio-git` | Status, history, diffs and commits with `gix`; push and pull through `git` |
| `eostudio-cli` | The command line program |
| `eostudio` | The application |
| `eostudio-testdata`, `xtask` | Finding test data; development commands |

`eostudio` uses all the others, and only it depends on bevel. `eostudio-render` draws to any wgpu
target, so it works in the application and in tests without a window.

`eostudio-core`, `-egf`, `-formats` and `-quest` also build for WebAssembly. They don't use threads or
processes, and they reach files only through the `Fs` trait.

### 3.2 While it runs

- **`Project`** holds all records in memory. Pictures are decoded when they're needed.
- **`RefIndex`** knows what refers to what. It is updated with every edit and serves Used by, delete
  warnings, renames and validation.
- **Edits** are commands that can be applied and reverted.
- **Saving** writes only what changed, always in the same order and form.
- **Changes from outside,** such as a Git checkout, are noticed and loaded.

## 4. The project format

[The project format](docs/project.md) describes the files in detail. These are the ideas behind it.

### 4.1 Layout

One folder per kind of record with one TOML file per record, plus `eostudio.toml` (settings and
targets), `ids.lock.toml` (§4.3), `schema/` (§4.8), `gfx/` with one PNG per bitmap, `client/` with
texts and help pages. Imports take only files EO Studio parses; unknown files are reported and not
stored.

### 4.2 Keys

A record is identified by a key, such as `wooden_sword`, which is also its file name. Importing makes
keys from names. References in files are keys, so they stay readable, and renaming a key rewrites
all references. The application shows names and pictures instead of keys.

Graphics have no keys. Their numbers are part of the graphics files and never change.

### 4.3 The id lock

Game files need numbers, and servers store those numbers with their players. `ids.lock.toml` maps
each key to its number, so a number never moves to another record. New records take unused numbers;
numbers of deleted records are not used again.

A target can use the policy `compact` instead, which closes gaps. If a build changes numbers, it
also writes SQL scripts that update the players' data for
[eo-verity](https://github.com/ExileStudios/eo-verity),
[EOSERV and etheos](https://github.com/ethanmoffat/etheos) and [REOSERV](https://reoserv.net/docs/database).

When two branches add records, a merge driver joins both locks. See [Git and the id lock](docs/git.md).

### 4.4 Quests

Quests keep the grammar of their dialect, but refer to records by key: `@item:wooden_sword`,
`@npc:aeven_guard`, `@map:aeven`, `@class:priest`, `@spell:heal`. Import turns numbers into
references where the catalog knows the type of an argument, and export turns them back.

For `@npc`, the type of the argument decides which number is meant: `npc` is the number of the NPC
record, and `npc_behavior` is the behavior id that dialog and talk rules use.

### 4.5 Maps

A map file holds the properties, the objects by kind, and each layer as rows. A row is one line, so
painting a tile changes one line in Git.

### 4.6 Same bytes

Importing and building the same format gives identical files. `eostudio-cli roundtrip` checks it.
Unknown bytes are fields too, marked as reserved. The random signature in the header of a pub file is
kept and changes only when the content does.

There are two exceptions. Leftover bytes after a map's name are cleared, and graphics files are
rebuilt (§4.7).

Building for another format writes a report of what it couldn't hold.

### 4.7 Graphics files are never copied

An EGF file is a Windows program library, and harmful ones have been passed around. EO Studio reads
only the bitmaps, with strict checks, and writes new files that contain nothing else.
[EGF graphics files](docs/egf.md) has the details.

### 4.8 Schemas

Every project carries a schema for each kind of record. It has **fields**, which say what a record
holds, and **layouts**, which say how the fields are stored in a file. One codec reads and writes all
files by schema.

- **Roles** connect fields to features. The picture preview looks for the role `graphic`, not for a field
  with a certain name. If a role is missing, only that feature is off.
- **Flags and attributes** of choices do the same for types: which item types can be worn, which NPCs
  fight.
- **Presets** for 0.3.x and 0.0.28 are built in. A new project gets a copy, and from then on only the
  copy counts.
- **Attached tables,** such as drops and talk, are own files in the game but are stored with their NPC.

See [Your own fields](docs/custom-fields.md) and the [reference](docs/schema.md).

## 5. Formats

[File formats](docs/file-formats.md) lists all files and their layouts. Two things are worth knowing in
the code:

- **Drop chances** are stored as the original server uses them: one roll out of 64,000, walked in list
  order. Formats that count in another way get the chance that players really have.
- **EOSERV files** are matched to fields by role. The rules come from eo-verity's
  [EOSERV_IMPORT.md](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/docs/server/EOSERV_IMPORT.md).

## 6. The application

### 6.1 Shell

A dock layout: the project tree on the left, documents in the middle, and Problems, Output, Find
Results and Git at the bottom. The layout is saved per user, not in the project.

### 6.2 References

A field that refers to a record shows its picture and name, opens it with a click, and is chosen from
a list with search. All editors share this one part.

### 6.3 Record editors

Forms are generated from the schema: pages, groups, lists and help texts. Previews and lists such as
Used by are added to them. A new field needs no code.

### 6.4 Graphics

Graphics files open as a grid of pictures. Pictures can be painted in the application, with layers and a
live preview of the game, or replaced from files.

### 6.5 Maps

The map editor uses the same renderer as the previews. Decisions D24 to D35 describe it.

### 6.6 Quests

A text editor with completion, checks and links to records, and a graph of the states. The catalog of
actions and rules is `crates/eostudio-quest/catalog.toml`.

### 6.7 Client texts and interface

Client texts are edited as tables and help pages as text with a preview. The GUI editor describes the
client's screens as data. See [GUI format](docs/gui/format.md).

### 6.8 Git

Changes are listed by record name. Diffs compare fields, or show both versions of a map.

### 6.9 Build

A build runs in the background. Errors stop it unless the user builds anyway.

## 7. Rendering

The rules were taken from the client's code and written down before they were implemented:
[maps](docs/rendering/map.md), [characters and NPCs](docs/rendering/actors.md),
[items and effects](docs/rendering/effects.md). Pictures are packed into textures and drawn in batches,
in the client's order. Animations follow the client's clock.

## 8. Performance targets

| Measure | Target |
|---|---|
| Open a project with 300 maps | less than 1 s |
| Open a map | less than 100 ms |
| Move a map | 60 frames per second on integrated graphics at 1080p |
| Processor use while idle | about 0 % |
| Save after one edit | writes one file |

`cargo xtask perf` measures them.

## 9. Testing

- `cargo xtask check` runs everything: formatting, lints, tests, the WebAssembly build and performance.
- **Game data is never part of the repository.** `cargo xtask testdata` unpacks your own copies, and tests
  that need them are skipped without them.
- Every format has a test that imports and builds it again.
- Rendering is compared with stored pictures.
- The application is tested through bevel's test harness, with real clicks and keys.
