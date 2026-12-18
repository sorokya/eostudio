# EO Studio – Design

An all-in-one, source-controlled data studio for Endless Online, built on
[bevel](../bevel) (our retro Win32 UI toolkit) as its first real dogfooding app.

## 1. Goals

- **One studio for every data file** a server and client need: graphics (EGF), items, classes,
  spells, NPCs (with talk lines and drops), inns, skill masters, shops, quests, maps, and the
  client's own data (EDF resource strings, EHF help pages, and the rest).
- **Seamless navigation.** Every reference is a link. Follow a warp and the destination map
  opens, centred on the destination tile. Open an NPC and see its shop, inn, skill master and
  quests, each one click away.
- **No bare numbers.** Every id field (item, NPC, spell, class, map, graphic) is shown as its
  graphic and name and edited with a searchable picker.
- **Client-faithful rendering**, following eo-verity's 0.3.29K client (`../eo-verity/client/game-0.3.29k`),
  optimised for a GPU.
- **Built around git.** A project is a plain-text folder that diffs, blames and merges well.
- **Import and export**: Vanilla (eo-verity / original 0.0.28 server), EOSERV (pubs plus INI
  files, `../etheos`), and Deep (the official EoPub editor's `serv_*.epf` export; loader reference `../reoserv/src/utils/load_*_file.rs`).
- **Fast**: it opens instantly, decodes graphics lazily and redraws only when something changes,
  following bevel's own performance rules.

### Non-goals (v1)

- Server-only data with no pub equivalent: arenas, EOSERV `level.N` home tiers,
  etheos `race.N` spawns, speech frequency, global drops. Importers report these as losses.
  (Combat formulas moved into scope in M4.5 as `formulas.toml`; see §4.1 and §6.3.)
- Running a game server, or acting as a client.
- A browser build. The core crates stay wasm-clean so one stays possible.
- Day/night and weather rendering.

## 2. Summary of decisions

| # | Decision |
|---|---|
| D1 | Desktop first; `eostudio-core`, `-formats`, `-quest` and `-egf` compile for `wasm32-unknown-unknown`. |
| D2 | Rendering follows the 0.3.29K client. A project names its export target version (0.0.28 or 0.3.29K). |
| D3 | bevel is a path dependency (`../bevel`). Gaps found are fixed in bevel itself and logged in `docs/bevel-gaps.md`. |
| D4 | From `eolib` we use only the encoding primitives (`EoReader`/`EoWriter`: EO numbers and strings). Every data file is serialised by our own code. Record files are driven by the project's record schemas (D23). The `eoplus` crate is **not** used: we write our own error-tolerant quest lexer and parser. |
| D5 | One canonical superset model. Exporting to a narrower format writes a loss report. |
| D6 | **Records are identified by stable string keys.** Numeric ids exist only in exported files and are assigned at export from a committed lock file (§4.3). |
| D7 | TOML, one file per record. |
| D8 | A map is one TOML file; each layer is stored as sparse sorted rows of non-zero tiles. |
| D9 | Graphics are one PNG per bitmap under `gfx/gfxNNN/`. EGFs are written as **minimal, clean** resource-only PE files, never copied (§4.7). New projects enable Git LFS for those PNGs. |
| D10 | Importing and exporting the same format is byte-identical (pub checksums carried through, unknown fields kept). EGFs are the exception: bitmap-identical, not byte-identical (§4.7). |
| D11 | Git: status, stage, commit, per-record history, semantic diffs and branches inside the app (`gix`); push, pull and auth through the system `git` binary. |
| D12 | New projects get `git init`, `.gitattributes` (including the id-lock merge driver), `.gitignore` and `eostudio.toml`. |
| D13 | Both quest dialects are supported natively: **original** (`.oqf`, the 0.0.28 grammar) and **EO+** (`.eqf`). |
| D14 | Named export targets in `eostudio.toml`, with Build and Build All. |
| D15 | Docked shell: project tree on the left, document tabs in the centre, property grid on the right, and Problems / Output / Git at the bottom. |
| D16 | Live validation, with a Problems panel. |
| D17 | Deleting a referenced record warns, lists the references and links to each one. Nothing cascades. |
| D18 | Undo/redo is per document. Project-wide refactors (key renames) are single undoable steps. |
| D19 | Any coordinate field opens a map picker: the map viewer in modal mode, clicking a tile to fill map + x + y. |
| D20 | A quest NPC is an NPC whose type is Quest. Its behaviour id is the value quest rules use. |
| D21 | MIT licence. |
| D23 | **Each project defines the binary layout of every record type** in editable schema files (§4.8). New projects start from the built-in 0.3.x (PubStudio-era) schema. Fields such as `aoe_area`, added for one private server, are not built in. A project can add them to its own schema. |
| D22 | A headless CLI (`eostudio-cli`) does everything except editing: import, export, validate, build and round-trip checks. It is the test harness and the CI entry point. |
| D24 | **One map editing model.** The active layer is selected from a layer list: the nine graphic layers (`ground`, `objects`, `overlay`, `down_wall`, `right_wall`, `roof`, `top`, `shadow`, `overlay2`; shown as Ground, Objects, Overlay, Down Wall, Right Wall, Roof, Top, Shadow, Overlay 2), then Spec and the entity layers Warp, NPC Spawn, Item Spawn, Sign. Each layer has a visibility eye separate from being active. |
| D25 | A right-hand **Palette / Properties** dock follows the active layer: a graphic layer shows its tile palette (that layer's gfx library, thumbnails, animated tiles); Spec shows the tile-spec list with icons; an entity layer shows its property form as the stamp (Warp: destination map, dest x/y, door, level requirement; NPC Spawn and Item Spawn: lists with + Add; Sign: title and message). |
| D26 | Entities are painted and erased like tiles. Tools: Brush, Eraser, Fill Bucket, Eye Dropper (picks the tile or the entity's properties at a coordinate into the palette/stamp), Select (D32). Painting an entity layer always overwrites what is on the tile (a spawn stack is replaced by the stamp's list). Each stroke is one undo command. Warps are never offset automatically. |
| D27 | Tile context menu (right-click without dragging): switch tool, `Copy <layer>` for every layer with content at that coordinate (D34), follow warp. |
| D28 | Map docks: **Entity List** (all entities of the map: position, type, description with names; filterable; clicking centres the map) and **Map Properties** (name, type, size, music by name, flags, relog, fill tile, legacy door keys). Music defaults to "Track N"; optional project names live in `music.toml` and are display only (the map stores the number). The map list is the project tree. |
| D29 | Map controls: pan with right or middle mouse button held and dragged; wheel or two-finger touchpad scroll zooms (including Wayland touchpads); arrow keys do nothing. |
| D30 | No raw ids anywhere in the map editor: every reference shows icon + name (NPC, item, map `Name (x,y)`, music name). Validation checks data links: a chest item needs a Chest spec under it; doors and chests do not require keys. |
| D31 | Stacked spawns on one tile draw as one marker with the spawns leafed around it (built in M4.8). |
| D32 | The toolbar has a Select tool: it selects an isometric rectangle (a rectangle in map tile coordinates, drawn as an iso diamond/parallelogram on screen); copy/cut/paste between maps works on that selection. A toggleable minimap shows the map and viewport. |
| D33 | The Brush has a configurable shape: a 5×5 grid of toggleable cells (default only the centre cell, a 1×1 tile). Painting stamps the selected cell pattern centred on the cursor on every layer, including Spec and entity layers. The Eraser uses the same shape. |
| D34 | The tile context menu lists one `Copy <layer>` entry for every layer with content at that coordinate (each graphic layer, Spec, Warp, NPC Spawn, Item Spawn, Sign). Choosing one switches the active layer to it and selects that content as the current palette entry: the bitmap in the tile palette, the spec in the spec list, or the entity's properties loaded into the stamp form, ready to paint. |
| D35 | **Cursor preview in edit mode.** While a paint tool is active, the cursor draws a semi-transparent preview of the current stamp at every cell of the brush shape: the selected layer's bitmap, spec graphic, or entity (NPC sprites, item graphics, warp/sign markers) exactly as it will render once placed — same anchoring, offsets and draw order as the real render, lining up pixel for pixel. For the Eraser, the preview is the empty client cursor tile at each brush cell. |
| D36 | Map variants (`00005christmas.emf` and similar) stay passthrough files for v1; modelling them is a post-v1 idea. |
| D37 | The project schema drives all editor behaviour: enum attributes/flags, field roles and `applies`/`cases`; no vanilla type or field names in code. Every record, map entity and quest catalogue form is generated from the schema, and custom panels only add to it. Maps get a schema (custom graphic layers with gfx library and render rules, extra entity fields). Encodings cover everything the 2013 files use. Projects default to the vanilla schema. (M4.9 for records; M5 schema editor; M7 maps; M8 quests.) |

## 3. Architecture

### 3.1 Crates

```
crates/
  eostudio-core     model, keys, references, project load/save (TOML), id lock, reference index,
                    validation, edit commands (undo). No I/O beyond std::fs behind a trait. wasm-clean.
  eostudio-egf      hardened PE resource reader, minimal PE writer, BMP decode/encode, PNG store. wasm-clean.
  eostudio-formats  importers/exporters: vanilla, eoserv, deep; client data (EDF, EHF, ...);
                    loss reports; the schema-driven record codec (§4.8). Uses eolib's EoReader/EoWriter only. wasm-clean.
  eostudio-quest    lexer, error-tolerant parser for both dialects, signature catalogue,
                    symbolic-reference resolution, diagnostics, completion, dialect translation.
  eostudio-render   client-faithful renderer: texture atlases, sprite batches, map renderer,
                    character/NPC/item/spell compositors, animation clocks. wgpu; offscreen-testable.
  eostudio-git      gix-based status/history/diff, shelling out to `git` for network operations;
                    the id-lock merge driver.
  eostudio-cli      headless binary (D22).
  eostudio          the bevel application.
```

Dependencies flow downwards: `eostudio` → (`render`, `git`, `quest`, `formats`) → (`egf`, `core`).
Only `eostudio` depends on bevel. `render` takes a `wgpu::Device` and a target, so it works
inside a bevel `Viewport` and in headless tests alike.

### 3.2 Runtime model

- **`Project`** holds every table in memory as `IndexMap<Key, Record>`. Loading parses every
  TOML file in parallel. Graphics load metadata only; bitmaps are decoded on demand.
- **`RefIndex`** is a reverse index (target key → list of `(table, key, field path)`). It is
  rebuilt incrementally on each edit and drives "used by" panels, delete warnings, renames and
  validation.
- **Edits** are `Command` values (apply/revert) on a per-document stack. A refactor is one
  composite command that spans files.
- **Saving** writes only dirty records, through a canonical serializer (stable field order, stable
  formatting), so an unchanged record never changes on disk.
- **File watching**: changes made outside the app (a `git checkout`, an external editor) reload
  the affected records and mark open documents.

## 4. The project format

### 4.1 Layout

```
eostudio.toml              manifest: name, schema preset (game version), export targets, settings
schema/<table>.toml        record schemas: binary layout, enums, roles, editor hints (§4.8)
ids.lock.toml              key → numeric id, per table (§4.3)
items/<key>.toml
classes/<key>.toml
spells/<key>.toml
npcs/<key>.toml            includes drops and talk lines
shops/<key>.toml
inns/<key>.toml
skill_masters/<key>.toml
quests/<key>.eqf | <key>.oqf   source, with symbolic references (§4.4)
quests/<key>.toml          quest metadata (key, dialect, title) – optional
maps/<key>.toml            header, warps, spawns, chests, signs, items, doors; layers as sparse rows
gfx/gfxNNN/<resource>.png  one bitmap per resource id; <resource>.meta.toml sidecar when needed
client/strings/<file>.toml EDF resource string tables
client/help/<page>.txt     EHF help pages
music.toml                 optional music track names (display only; the map stores the number)
passthrough/...            files we keep but do not model (boards dbb001.ebf, dvf001.evf, sfx/mfx/jbox
                           audio, map variants such as 00005christmas.emf for v1), copied as they are
```

### 4.2 Keys

- A key is a lowercase slug (`[a-z0-9][a-z0-9_-]*`) and is unique within its table. It is the
  file stem.
- On import, the key comes from the record's name (`wooden_sword`), with a numeric suffix on a
  collision (`wooden_sword_2`). An empty name becomes `item_0123`.
- References in TOML are keys: `drops = [{ item = "wooden_sword", min = 1, max = 1, rate = 12.5 }]`.
- Renaming a key is a refactor: one command rewrites every referencing file, quest sources included.
- The UI shows names and graphics, never keys, except in an "Advanced" field and in diffs.
- **Graphics are not keyed.** Resource ids are part of the client's EGF format and are not
  renumbered on export, so graphics are referenced by `(file, resource id)` and shown as thumbnails.

### 4.3 The id lock

Exported files need numeric ids, and live servers store those ids in player data. They must
not shift from one export to the next.

- `ids.lock.toml` maps each key to its numeric id, per table, and is committed.
- At export, a key already in the lock keeps its id. A new key takes the lowest id never used
  before (deleted ids are **not** reused by default). Gaps are exported as blank placeholder records.
- Each export target picks an **id policy**: `stable` (the default, as above) or `compact`
  (ids renumbered densely in key order, with no gaps).
- **Player-data migrations.** Whenever an export changes the numeric id of a key that the
  previous export used (compact policy, or an explicit renumber), it also writes SQL migration
  scripts that rewrite player data from the old ids to the new ones: inventories, banks and
  lockers, equipment and paperdolls, spells, quest progress, and spawn/home references. One
  dialect is written per target server schema: eo-verity (`../eo-verity/server/sql`), EOSERV/etheos
  (`../etheos/install.sql`) and REOSERV (`../reoserv/data/migrations`), each for SQLite and
  MySQL/MariaDB where the server supports them. The previous export's mapping comes from the
  committed lock, so a migration is always old lock → new lock. Each script is idempotent
  (guarded by a migration id table) and runs in one transaction. Columns that pack ids into
  strings (EOSERV's `inventory`/`paperdoll` text fields, for example) are rewritten by generated
  SQL where possible, with a small `eostudio-cli migrate-db` fallback for engines where it is not.
- **Merging:** `.gitattributes` registers `ids.lock.toml merge=eostudio-ids`. The driver
  (`eostudio-cli merge-ids`) takes the union of both sides. A key that is the same on both sides
  stays. Two keys claiming the same id: the one from the base branch keeps it and the other gets
  a fresh id. The result is reported. Without the driver, a conflicted lock is repaired on open.
- NPC behaviour ids (shop, inn, skill master and quest ids) are tables in the lock too. An NPC
  references `behavior = { shop = "aeven_general_store" }`, and the number is resolved at export.

### 4.4 Quest sources and symbolic references

Quest sources keep their dialect's grammar but may not contain raw ids that have keys. Typed
arguments are written as symbolic references: `@item:wooden_sword`, `@npc:aeven_guard`,
`@map:aeven`, `@class:priest`, `@spell:heal`.

There is one `@npc:key` reference kind. The catalogue parameter type decides which number it
represents at export and import:

- An `npc` parameter is the **NPC record id** (the id the server compares in a rule such as
  `KilledNpcs`: etheos `src/npc.cpp:946`).
- An `npc_behavior` parameter is the **quest NPC behaviour/vendor id**, the value inside the
  NPC's schema field with the `behavior_id` role that the server uses for dialog and talk rules
  (`AddNpcText`, `AddNpcInput`, `AddNpcChat`, `TalkedToNpc`: etheos `src/quest.cpp:421,1057`).

Renaming an NPC key rewrites every `@npc:key`. Import resolves a numeric `npc_behavior`
argument to the NPC whose behaviour id matches (lowest NPC record id when several share an id);
an `@npc:key` in an `npc_behavior` parameter whose NPC has no behaviour id is an error.

- The editor shows each reference as an inline chip with its icon and name (§6.9). A raw number
  in a typed argument is still accepted, and a quick fix converts it.
- Import converts numeric arguments to references wherever the signature catalogue (§6.9)
  knows the type. Export substitutes the locked numbers back.
- Coordinates, amounts and state names stay literal.

### 4.5 Maps

```toml
[map]
name = "Aeven"
width = 50
height = 40
type = "normal"   # pk/normal
music = { id = 4, control = "..." }
...

[[warps]]
x = 12; y = 3
to = { map = "aeven_inn", x = 5, y = 9 }
door = { key = "none" }

[[spawns]]
npc = "aeven_guard"; x = 20; y = 20; spawn_type = 7; time = 60; amount = 2

[layers.ground]   # one table per layer: ground, objects, overlay, down_wall, right_wall, roof, top, shadow, overlay2
rows = [
  { y = 0, tiles = [[0, 101], [1, 101], [2, 104]] },   # [x, gfx]; zero tiles omitted
]
[specs]
rows = [ { y = 4, tiles = [[7, "wall"], [8, "chair_down"]] } ]
```

Tile ids in layers are numeric graphic ids (graphics are not keyed, §4.2). A row stays on one
line, so painting a tile changes one line of the diff.

### 4.6 Round trips (D10)

- Vanilla → project → Vanilla, EOSERV → project → EOSERV, Deep → project → Deep: byte-identical.
  This is enforced by `eostudio-cli roundtrip` in CI against the test data (§9).
- The one allowed difference: bytes after a map name's 0xFF terminator (legacy map-editor
  password bytes, unused) are written as 0xFF padding, and the round-trip check ignores them.
- Bytes no known program uses are still fields in the schema (`reserved_NN`, hidden in the
  editor), so they survive the round trip.
- Pub "checksums" (the random signature in each header) are carried in `eostudio.toml` and
  regenerated only when the table's content changes.
- **EGFs are the exception** (§4.7): an EGF round trip keeps every bitmap and resource id, not
  the original file's bytes.
- **Cross-format** exports write a loss report (JSON and readable text, modelled on eo-verity's
  `import-report.schema.json`).

### 4.7 Graphics files are rebuilt, never copied

Malicious EGF files have circulated in the community. An EGF is a Windows PE DLL, so a copied
file can carry code, extra sections, overlays or crafted resource trees. EO Studio therefore
treats EGFs as **untrusted input and clean output**:

- **Reading** is a hardened, bounds-checked parser. It reads only the resource directory and
  `RT_BITMAP` entries, never executes or maps anything, rejects cycles, overlaps, out-of-range
  offsets and absurd sizes with a clear error, and has a size cap per bitmap. It is fuzz-tested
  (`cargo fuzz`). Anything other than bitmaps (code, imports, exports, TLS, overlays, other
  resource types) is dropped, and the import report says so, so the user learns that a file
  carried unexpected content.
- **Writing** produces a **minimal** PE: the headers plus one `.rsrc` section holding only the
  bitmap resources. There is no code, no entry point, and no imports, relocations or overlay.
  Timestamps are fixed and layout is deterministic, so the same project always builds the
  same bytes. M2 confirms what the 0.0.28 and 0.3.29K clients need from the file (machine type,
  DLL flags, alignment, the resource language id) by loading the result through eo-verity's
  `client/tools/assets/Egf.cpp` path and the client itself.
- Bitmaps are normalised to the formats the client handles, as found in the M0/M2 survey.

### 4.8 Record schemas (D23)

Pub layouts vary between servers. Fields have been added, renamed or reused for individual
servers: the 0.3.x "aoe area" bytes, for example, were added to PubStudio and the 0.3.x client
for one private server. EO Studio therefore hard-codes no record layout. Each project carries
`schema/<table>.toml` for every record-based file, and **one schema-driven codec** reads and
writes them all.

- **Attached tables**: drops and talk are separate files keyed by NPC id, but a schema can
  declare `attach_to = "npcs"`, and its records are then stored inside the owning NPC's TOML.
  Polymorphic references are declared in the schema too: an NPC's behaviour id points at a shop,
  inn, skill master or quest depending on the NPC's type (`ref = { by = "type", ... }`).
- **Which files** have schemas: items (EIF), NPCs (ENF), spells (ESF), classes (ECF), the Vanilla
  server pubs (shops, skill masters, drops, inns, talk), and the Deep `serv_*.epf` files. Maps
  get a schema too (D37, built in M7): graphic layers with their gfx library and render rules,
  the spec enum, entity layers with extensible fields, and the EMF layout. EDF, EHF and EGF have
  fixed layouts and are serialised in code.
- **No vanilla knowledge in code (D37).** Code never compares an enum label, type id or field
  name from the vanilla data. Behaviour hangs off the schema: enum value attributes and flags
  (`equip_slot`, `paperdoll`, `gender_field`, NpcType `combat`), field roles (also per `cases`
  entry), and `applies`. The vanilla presets supply today's behaviour. How things are drawn
  stays in code to match the 0.3.29K client; which rule applies to which type is schema data.
- **Presets**: `0.3.x` (the default, matching what PubStudio and the 0.3.x clients write, with no
  private-server additions) and `0.0.28` (the original). Both ship built in. A new project copies
  a preset into `schema/`, and from then on the project's copy is authoritative and versioned in git.
- **A schema has two parts.** **Fields** say what a record holds: value type (integer with
  bounds, string, bool, enum, list, nested struct), roles and editor hints. The fields are the
  canonical model, and record TOML files store them by name. **Layouts**, one per file format
  (`vanilla`, `deep`; client pubs share one), say how the fields are encoded in that file: their
  order, encodings, reserved bytes, and the file header. Vanilla `dts001.esf` and Deep
  `serv_shops.epf` are two layouts of one `shops` schema. A field that a layout lacks is a loss
  when exporting to that format.
- **Layout language** (small, modelled on eo-protocol's XML):
  - file header: magic, checksum/signature fields, count field, version byte;
  - encodings: `char`, `short`, `three`, `int` (EO-encoded via EoReader/EoWriter), `byte` (raw),
    `string` with a length prefix (`char` or `short`), `fixed_string(n)` with its padding byte,
    `array` with a count taken from a field or fixed, and nested `struct`;
  - `reserved = true` for bytes with no known use: hidden in the editor and kept as they are;
  - `enum` tables (item type, NPC type, …) and the bounds of each value.
- **Roles** connect schema fields to app features. A role says what a field *means* to EO
  Studio, whatever it is called: `name`, `graphic` (with its gfx file), `ref = "item"` / `"npc"` /
  `"spell"` / `"class"` / `"map"`, `npc_type`, `behavior_id`, `item_type`, `equip_slot`, `stats.*`,
  and so on. Previews, `RefField`s, association panels, validation and the EOSERV/Deep mappings
  find fields by role, never by name. A missing role switches off only the feature that needs it,
  and the app shows which feature and why.
- **Editor hints**: label, group, help text, display order and units. These are what the form
  engine reads (§6.3).
- **Changing a schema** is a project-wide command shown as one diff: renaming a field rewrites
  every record's TOML; adding one fills a default; removing one asks first and keeps a backup
  until the next commit; changing a type validates every value first. The Schema editor (M5)
  is a grid of fields with live re-encoding of a sample record, so the effect on the binary
  layout is visible.
- **Import picks a schema.** Each importer is given the project schema, and the "detect" option
  tries the presets and reports which one parses the files cleanly (exact record sizes, no
  trailing bytes). A file that fits no preset is reported with the offset where parsing failed.
- **Formats with a fixed external meaning** (the EOSERV INI keys, the SQL migrations) map
  through roles. A role they need that the schema lacks is a loss in the report.

## 5. Formats

| Data | Vanilla (0.0.28 server/client) | EOSERV / etheos | Deep (EoPub `serv_*.epf`) |
|---|---|---|---|
| Items, NPCs, spells, classes | `pub/dat001.eif`, `dtn001.enf`, `dsl001.esf`, `dat001.ecf`, split into 900-record parts (250 for classes) | single-file pubs | single-file pubs |
| Shops | `pub/dts001.esf` | `shops.ini` | `serv_shops.epf` |
| Skill masters | `pub/dsm001.emf` | `skills.ini` | `serv_trainers.epf` |
| Drops | `pub/dtd001.edf` | `drops.ini` | `serv_drops.epf` |
| Inns | `pub/din001.eid` | `home.ini` | `serv_inns.epf` |
| Talk | `pub/ttd001.etf` | `speech.ini` (etheos) | `serv_chats.epf` |
| Quests | `quests/NNNNN.txt` (original grammar) | `quests/NNNNN.eqf` (EO+) | as EOSERV |
| Maps | `maps/NNNNN.emf` | the same | the same |
| Client data | `data/dat0NN.edf`, `help/*.ehf`, `gfx/*.egf` (`config/setup.ini` is per-user and not tracked) | client unchanged | client unchanged |

**Drop rates.** The project stores drops as the original server uses them: rates out of 64000,
rolled once and walked in list order (eo-verity `Npcvalues.cpp:256-285`). A list can add up to
more than 64000. The drop that crosses 64000 gets only the remainder, and any drop after it
never drops. Validation reports these as `unreachable-drop` (Info), not as errors. Exporting
to a format with other semantics (EOSERV `drops.ini` percentages) first converts every drop to
its effective rate (`effective_drop_rates`), so the odds players see do not change. Every drop
whose rate changes is listed in the loss report.

Exact field mappings are taken from `../eo-verity/docs/server/EOSERV_IMPORT.md` §4–6 (drop rate
= percent × 640, the shop id rules, and so on) and from the `serv_*.epf` export of the official EoPub editor (loader reference
`../reoserv/src/utils/load_*_file.rs`). Each importer cites its sources in a comment, eo-verity style.

## 6. The application

### 6.1 Shell

A bevel `DockHost`: **Project** tree (tables, then records, with icon and name, filterable) on
the left; document tabs in the centre; **Properties** (`PropertyGrid`) on the right; **Problems**,
**Output**, **Git**, **Find results** as bottom tabs. The layout is saved per user (not in the
project). Menus are File, Edit, View, Project, Build, Git, Tools, Window, Help. A Ctrl+, "Go to
anything" box searches every record by name, key or id.

### 6.2 Reference fields

The `RefField` widget is reused everywhere. It shows a graphic, the name and a ▸ link button.
Clicking it opens a searchable drop-down list with icon, name and id columns. Ctrl+click or the
link button opens the record. A broken reference is shown in red, with a quick fix. This is
built once, in M3, and every editor uses it.

### 6.3 Record editors

The project's record schema (§4.8) drives a generic form engine. It builds a two-column form, with grouped panels and the property
grid. Hand-built panels add previews and association lists. Items, classes and spells are
mostly generated; NPCs and shops get custom panels.

- **Item**: icon and ground graphic, and an equipped preview on a character (gender, skin, hair,
  walk/attack/sit) for armor, weapons, shields, hats and boots.
- **NPC**: an animated sprite preview, a drops grid (item picker, min, max, rate, with the odds
  shown), talk lines and rate, and an **Associations** panel listing the shop, inn, skill master
  and quests that use its behaviour id, plus the maps that spawn it, each with a link.
- **Spell**: an animated effect preview on a dummy target, and its icon.
- **Shop**: trade and craft grids with item pickers, and the NPCs that host it.
- **Inn**: spawn and alternate coordinates (map pickers), questions and answers, innkeeper NPCs.
- **Skill master**: spells taught, with requirements and NPCs.
- **Class**: stats and its derived stat curve (read-only preview).

### 6.4 Graphics editor

- Pick an EGF file. A virtualised thumbnail grid (`ListView` icon mode) shows each resource,
  with a details pane (id, size, depth, usage: "used by 3 items").
- Add (next free id, or choose one), Remove (warns when referenced), Replace (from PNG/BMP,
  with checks on size and colour key), Export bitmap, and drag and drop from the file manager.
- **Preview sets** chosen from the file being viewed: NPCs (`gfx021`) in every frame and direction;
  character parts (`gfx008`–`gfx017` as the deep dive finds them) on a paperdoll; items
  (`gfx023`) as icon and ground graphic; spells (`gfx024`); map tiles (`gfx003`–`gfx007`)
  including animated tiles. The full list comes from the M4 rendering spec.

### 6.5 Map editor

- A `Viewport` hosting `eostudio-render`'s map renderer: pan, zoom around the pointer, iso grid
  toggle, animation, and layers with separate visibility eyes. Hover tooltips, the client
  cursor, the Specs overlay and stacked-spawn markers stay as built in M4/M4.5/M4.6/M4.8.
- **One editing model** (D24). The active layer is chosen from a layer list: Ground, Objects,
  Overlay, Down Wall, Right Wall, Roof, Top, Shadow, Overlay 2 (`ground`, `objects`, `overlay`,
  `down_wall`, `right_wall`, `roof`, `top`, `shadow`, `overlay2` in the map model), then Spec,
  Warp, NPC Spawn, Item Spawn and Sign. Each layer row has a visibility eye independent of
  being active.
- **Palette / Properties dock** on the right follows the active layer (D25):
  - a graphic layer: that layer's tile palette from its gfx library, with thumbnails and
    animated tiles;
  - Spec: the list of tile specs (Wall, chairs, Chest, …) with icons;
  - Warp: a stamp with destination map picker, dest x/y, door and level requirement;
  - NPC Spawn: a list of spawns (NPC picker, spawn type, spawn time, amount) with "+ Add NPC";
  - Item Spawn: a list (item, key, chest slot, spawn time, amount) with "+ Add item";
  - Sign: title and message.
- **Painting and erasing** (D26). Entities are painted and erased exactly like tiles. Tools in
  the document toolbar: Brush, Eraser, Fill Bucket, Eye Dropper (picks the tile or the entity's
  properties at a coordinate into the palette/stamp), Select. Painting an entity layer always
  overwrites what is on the tile (a spawn stack is replaced by the stamp's list). Each stroke
  is one undo command. Warps are never offset automatically. The Brush has a configurable
  shape: a 5×5 grid of toggleable cells (default only the centre cell, a 1×1 tile); painting
  stamps the selected pattern centred on the cursor on every layer, including Spec and entity
  layers (D33). The Eraser uses the same shape.
- **Cursor preview** (D35): while a paint tool is active, the cursor draws a semi-transparent
  preview of the current stamp at every cell of the brush shape — the selected layer's bitmap,
  spec graphic, or entity (NPC sprites, item graphics, warp/sign markers) with the same
  anchoring, offsets and draw order as the real render, pixel-aligned with the result. For the
  Eraser, the preview is the empty client cursor tile at each brush cell.
- **Context menu** on a tile (right-click without dragging, D27): switch tool, follow warp, and
  one `Copy <layer>` entry for every layer that has content at that coordinate (each graphic
  layer, Spec, Warp, NPC Spawn, Item Spawn, Sign). Choosing a `Copy <layer>` entry switches the
  active layer to it and selects that content as the current palette entry: the bitmap in the
  tile palette, the spec in the spec list, or the entity's properties loaded into the stamp
  form, ready to paint (D34).
- **Selection and clipboard** (D32): the Select tool selects an isometric rectangle (a
  rectangle in map tile coordinates, drawn as an iso diamond/parallelogram on screen);
  Ctrl+C/X/V copies, cuts and pastes between maps; Esc clears. A minimap toggle shows the map
  and viewport; clicking it centres the view.
- **Docks** (D28): Entity List (all entities of the map: position, type, description with
  names; filterable; clicking centres the map) and Map Properties (name, type, size, music as
  a named picker with control, timed effect, ambient sound, flags, relog, fill tile, legacy
  door keys). Music names default to "Track N"; optional project names live in `music.toml`
  and are display only (the map stores the number). The map list is the existing project tree.
- **Controls** (D29): pan with the right or middle mouse button held and dragged; the wheel or
  a two-finger touchpad scroll zooms (must work on Wayland touchpads); arrow keys do nothing.
  The View menu zoom commands remain.
- **Following a warp** (double-click or context menu, existing) opens or reuses the destination
  map's tab and centres it on the destination tile. Back and Forward history, like a browser.
- **No raw ids** (D30): references show icon + name (`Crow`, `Aeven (11,47)`, music by name).
  Validation checks data links: a chest item needs a Chest spec under it; doors and chests do
  not require keys (keys are optional). Map bounds and reference checks in Problems stay live.
- **Stacked spawns** (D31) draw as one marker with the spawns leafed around it; editing the
  NPC or Item Spawn layer edits the whole stack at that tile.
- **Coordinate picker** (D19): this view in modal mode. It is built in M5 on the existing
  read-only viewer and shares the same component when M7 adds editing.

### 6.6 Quest editor

A bevel `Memo` with:

- **Highlighting** for both dialects: keywords, states, actions and rules (separate colours),
  strings, numbers, comments, and symbolic references drawn as chips.
- **Completion** (Ctrl+Space and automatic in argument position): keywords, action and rule
  names valid for the dialect, state names, and typed arguments. An `npc_behavior` argument
  opens a searchable list of quest NPCs with a behaviour id (D20), while an `npc` argument
  offers every NPC;
  an item argument opens the item list with icons; coordinate arguments offer "Pick on map…".
- **Signature hints** from the catalogue (parameter names and types, dialect notes).
- **Diagnostics**: squiggles and Problems entries for unknown states, wrong argument counts or
  types, features the file's dialect does not support (for example `if` in `.oqf`, or more than
  4 arguments), and unreachable states.
- Go to state (F12), find references, rename state.
- A read-only state-flow graph.

The signature catalogue (`eostudio-quest/catalog.toml`) lists every action and rule: dialects,
parameters, types (`npc`, `npc_behavior`, `item`, `map`, `class`, `spell`, `coord_x`, `coord_y`,
`int`, `string`, `state`) and a short doc. It is built from eo-verity `Questengine.cpp` (original)
and etheos `src/quest.cpp` / `src/eoplus` (EO+).

### 6.7 Client data editors

EDF string tables as a grid (id, text, with a filter) and EHF help pages in a `Memo` with a
preview. Other client text files are edited as text.

### 6.8 Git panel

Changed records grouped by table, with readable names rather than paths. Stage and unstage,
a commit box, branch switch and create, pull and push (via `git`). Per-record history from the
record's context menu. **Semantic diff**: field-level for records, and a visual before/after
overlay for maps.

### 6.9 Build

Build runs one export target and Build All runs every target, in the background with progress
in Output. Validation errors block a build unless overridden. Loss reports open in a tab.

## 7. Rendering

`eostudio-render` reproduces the 0.3.29K client's drawing. **M4 begins with a written spec**
(`docs/rendering.md`) taken from `../eo-verity/client/game-0.3.29k`, covering:

- the EGF resource id scheme for each file and the colour key / transparency rules;
- map draw order: layer order, per-tile offsets for walls and objects, the diagonal draw order
  and depth sorting against characters and NPCs, shadows and their blending, overlay and roof rules;
- animated tiles (frame counts, timing);
- NPC frames: standing, walking and attacking per direction, the frame offsets in the ENF;
- the character paperdoll: layer order per direction and action, per-item offsets, hair and hat
  rules, weapon and shield ordering;
- spell effects: frame layout, timing and anchoring;
- whether the 0.3.29K files (`Gfxprotection.cpp`, `Gfxvault.cpp`) differ from 0.0.28 EGFs.

Implementation: bitmaps are decoded on demand into shelf-packed texture atlases (LRU eviction),
and each frame is drawn as one instanced sprite batch per pass, sorted the way the client
sorts. Only visible tiles are submitted, and nothing is redrawn while idle. Animation runs on
the client's tick clock. Each feature has a test that renders it headlessly and compares a
golden PNG against output from the real client (eo-verity screenshots where available).

## 8. Performance targets

| Measure | Target |
|---|---|
| Open the test project (≈300 maps, all tables) | < 1 s to an interactive shell |
| Open a map tab | < 100 ms |
| Map panning | 60 fps on integrated graphics at 1080p |
| Idle CPU | ≈0 % |
| Save after one edit | writes one file |

## 9. Testing

- **Test data** is never committed. `cargo xtask testdata` unpacks `~/Downloads/eodata.zip`
  (the 2013 server dump) and `~/Downloads/EOzipped028.zip` (the 0.0.28 client) into
  `target/testdata/` (paths overridable by environment variable). Tests that need it skip with
  a message when it is missing.
- Unit tests in every crate. Round-trip tests per format (§4.6). Golden-image render tests.
- UI tests through bevel's test harness (see `../bevel/docs/testing.md`), plus
  `BEVEL_SCREENSHOT` captures reviewed at milestone end.
- `cargo xtask check` runs fmt, clippy (deny warnings), the tests and a wasm build of the
  wasm-clean crates.

## 10. Process

Implementation is done by opencode agents (`opencode-go/deepseek-v4.1-flash`), with tasks
written and reviewed by Claude. Each milestone file lists numbered tasks with scope, files
and acceptance criteria. A task is accepted only after review of its diff and a passing
`cargo xtask check`. See `AGENTS.md`.

## 11. Roadmap

| M | Name | Outcome |
|---|---|---|
| M0 | Foundations | workspace, crates, xtask, test data, CLI skeleton, AGENTS.md |
| M1 | Model and Vanilla round trip | schema language and codec, 0.3.x/0.0.28 presets, keys, TOML records, id lock, Vanilla import/export byte-identical, validation, merge driver |
| M2 | EGF | hardened EGF reader (fuzzed), minimal EGF writer, PNG store, bitmap-level round trip; client data files (EDF/EHF) round trip |
| M3 | Shell | bevel app: docking, project tree, generic record editor, `RefField`, property grid, Problems, undo, save |
| M4 | Rendering | rendering spec, then the renderer: atlases, map, NPC, character/paperdoll, items, spells |
| M4.5 | Feedback round 1 | gfx library names/documents/picker, formulas + combat simulator, field help, map viewer zoom/pan/specs/cursor/spawn stacks |
| M4.6 | Review fixes round 2 | animation/grid/picker fixes, combat simulator document, tooltips, per-map tile usage, editable grids |
| M4.7 | Quirks, layout, UI review | level cap 253, semantic INT/WIS/STR quirks, compact tabs, master-detail skill masters, screenshot review fixes |
| M4.8 | Type-aware fields and references | `applies`/`cases` schema rules, designer help text, encoding ranges, references panel, skill requirements panel, spawn-stack markers |
| M4.9 | Schema-driven semantics | enum attributes/flags (NpcType `combat`, equipment slot/paperdoll/gender), roles in cases, schema-generated tooltips, dynamic custom panels, encoding survey; see `docs/milestones/M4.9.md` |

### M5 — Record management, schema editor and coordinate picker

Scope:
- Tree record actions for every record table and map: New, Duplicate, Delete (D17: warns, lists
  every reference with icon/name links, nothing cascades) and Rename key (one undoable
  project-wide refactor rewriting every reference, D18). Quests join once M8 adds their
  references.
- Project-wide Find (Ctrl+F): results in the Find results bottom tab, grouped by table; clicking
  opens the record/field, map tile, quest position or text line.
- Schema editor document for `schema/<table>.toml`: edit fields, types, bounds, roles, refs,
  editor hints, `applies`/`cases`, enums and layouts in a grid, with live sample-record
  re-encoding so the binary effect is visible and schema errors shown with file/line. Schema
  changes are project-wide one-diff undoable commands: rename rewrites every record TOML, add
  fills a default, remove asks first and keeps a backup until the next commit, type change
  validates every value first. Project > Update schemas from preset applies selected changes from
  a built-in preset.
- Finishing the §6.3 record editors: class derived-stat curve preview, and association links
  for shops/inns/skill masters (host NPCs) and NPCs' map spawns via `RefIndex` (already carries
  map sites). Help text, encoding ranges and type-aware fields come from M4.8.
- D19 coordinate picker: schema coordinate hints/roles identify map + x + y fields; "Pick on
  map…" opens the existing read-only map viewer in modal mode and a tile click fills map + x + y
  (keeping "Show on map" navigation). This lands in M5 because the M4 viewer already renders,
  pans, zooms, hovers and selects tiles; painting is not needed, and it unblocks coordinate
  fields across record editors. M7 adds editing to the same component.
- Per-case numeric bounds (M4.9 follow-up): `[[fields.cases]]` may set `min`/`max` (presentation
  and validation only, never the encoding), so a field's game range can depend on the record's
  type. First use: item `spec2`/`spec3` carry the 0–249 map-coordinate range only for Teleport
  (today the base field carries it for every item type).

Done when: record/map CRUD, delete warnings and key renames work with undo and single-diff
serialisation; Show references links resolve; Find covers records, maps, quests and client text;
the schema editor edits every schema part with live sample encoding and project-wide refactors;
coordinate fields open the modal map picker and round-trip the filled values; tests and
`cargo xtask check` pass.

### M6 — Client data and graphics editors

Scope:
- EDF string tables as a document: grid (id, text, filter), edit/add/remove lines, preserving
  encoding name and trailing newline; undo and canonical save.
- EHF help pages as a `Memo` with rendered preview, edit, undo and save; other client text and
  binary passthrough files stay under `passthrough/` and are not shown or edited (user decision).
  Existing EDF/EHF codecs and import/export stay byte-exact.
- Graphics editor completion on the existing library documents (browsing, previews, used-by and
  map tile usage are built in M4.5–M4.7): Add (next free id or a chosen id), Remove (warns when
  referenced and links references), Replace from PNG/BMP with size and colour-key checks,
  Export bitmap, and drag-and-drop from the file manager.
  (M4.9 follow-up: when a bitmap is replaced, `ThumbService::invalidate` must also drop the
  thumbnail of any NPC whose icon falls back to that walk/attack frame, not only the exact
  resource id.) Use file dialogs rather than path
  boxes; edits are undoable and save canonically.

Done when: edited EDF/EHF files export byte-identically, passthrough files stay byte-identical,
and graphics add, remove, replace, export and drag-drop work with reference warnings, validation,
undo and tests.

### M7 — Map editor

Scope (DESIGN §6.5, D24–D37):
- `schema/maps.toml` (D37): graphic layers (gfx library, draw order/pass, offsets, anchoring,
  animation), spec enum with icons, entity layers with fields and editor hints plus user-added
  fields, and the EMF layout; the renderer, layer list, palettes and entity forms are generated
  from it, and the vanilla definition reproduces today's goldens.
- One editing model: active layer list (nine graphic layers, Spec, Warp, NPC Spawn, Item Spawn,
  Sign) with independent visibility eyes; the right-hand Palette / Properties dock follows the
  active layer (tile palettes with thumbnails and animated tiles; spec list with icons; entity
  property forms as stamps, including spawn lists with + Add and Sign title/message).
- Tools in the document toolbar: Brush, Eraser, Fill Bucket, Eye Dropper, Select; the Brush and
  Eraser share a configurable 5×5 shape grid of toggleable cells (default centre cell only, a
  1×1 tile) and stamp/erase the selected pattern centred on the cursor on every layer including
  Spec and entities; entities painted and erased like tiles; painting an entity layer always
  overwrites the tile's content; each stroke one undo command; no automatic warp-destination
  offsetting. Tile context menu: switch tool, follow warp, and one `Copy <layer>` entry per
  layer with content at the coordinate that switches the active layer and selects that content
  in the palette/stamp form (bitmap, spec or entity properties) ready to paint.
- Cursor preview in edit mode (D35): while a paint tool is active, show a semi-transparent
  preview of the stamp at every brush cell — bitmap, spec graphic or entity with the real
  render's anchoring, offsets and draw order, pixel-aligned; the Eraser previews the empty
  client cursor tile at each brush cell.
- Docks: Entity List (filterable, named descriptions, click centres) and Map Properties (name,
  type, size, music named picker defaulting to "Track N" with optional `music.toml` names,
  flags, relog, fill tile, legacy `[[doors]]` keys). The map list is the project tree.
- Controls: pan with right or middle mouse held and dragged; wheel/two-finger touchpad scroll
  zooms, including Wayland touchpads; arrow keys do nothing. Keep warp following with
  Back/Forward history, grid/spec toggles, tooltips, client cursor and stacked spawn markers.
- No raw ids: every reference shows icon + name. Live validation for data links: a chest item
  requires a Chest spec under it; doors and chests do not require keys; bounds/references stay
  checked.
- Select tool with isometric-rectangle selection (map tile rectangle drawn as an iso
  diamond/parallelogram) and copy/cut/paste between maps, plus a toggleable minimap. Coordinate
  picker (M5) is the same viewer in modal mode.
- Wayland touchpad (M4.9 follow-up): two-finger scroll/pinch zoom on Wayland has never been
  confirmed on the user's machine; M7 ends with a hands-on check there and fixes what it finds.

Done when: every layer, spec and entity can be painted with configurable Brush/Eraser shapes,
filled, eye-dropped and edited with the palette/stamps and per-stroke undo; cursor previews
match the placed render pixel for pixel (and the Eraser shows empty cursor tiles); `Copy
<layer>` switches the active layer and loads the palette/spec/stamp; context menu, docks,
controls (including Wayland touchpad zoom), named references and validation all work; the
Select tool's isometric selection and cross-map copy/cut/paste, minimap, warp history and
stacked spawns work; saving edits one map TOML file with line-level diffs; tests and
`cargo xtask check` pass.

### M8 — Quest editor

Scope:
- The signature catalogue ships as the default; a project may override or extend it in
  `schema/quests.toml` (D37), and completion, checks and translation use the merged catalogue.
- `eostudio-quest`: lexer and error-tolerant parser for both dialects (`.oqf` original, `.eqf`
  EO+), signature catalogue (`catalog.toml`) from eo-verity and etheos with dialect, parameter
  names/types and short docs, symbolic-reference resolution (`@item:`, `@npc:` for record
  and behaviour ids by parameter type, `@map:`, `@class:`, `@spell:`), diagnostics,
  completion and dialect
  translation.
- Quest source references in `RefIndex`: used-by, delete warnings and key renames cover quests;
  import converts typed numeric arguments to symbolic refs and export substitutes locked ids;
  raw numbers in typed arguments are accepted with a quick fix.
- Quest editor document: Memo with highlighting (keywords, states, actions/rules, strings,
  numbers, comments, reference chips), completion (Ctrl+Space and argument position: keywords,
  valid actions/rules, states, typed pickers including quest NPCs, item icons, "Pick on map…"
  for coordinates), signature hints, diagnostics squiggles and Problems entries (unknown
  states, argument count/type, unsupported dialect features, unreachable states), F12 go to
  state, find references, rename state. Read-only state-flow graph (DESIGN §6.6).
- Quest tree lifecycle (New, Duplicate, Delete with references, Rename key) and optional quest
  metadata; dialect translation both ways with a loss report, reused by EOSERV export.

Done when: both dialects open, edit, validate and save; highlighting, completion, hints,
diagnostics, go-to-state, find references and rename state work; symbolic references round-trip
and participate in reference checks; dialect translation reports losses; state-flow graph
renders read-only; tests and `cargo xtask check` pass.

### M9 — EOSERV and Deep

Scope:
- EOSERV/etheos import and export: client pubs, `shops.ini`, `skills.ini`, `drops.ini`,
  `home.ini`, `speech.ini`, `formulas.ini` (using the M4.5 infix ↔ RPN conversion and its loss
  entries), maps and EO+ quests (using M8 translation); exact mappings from eo-verity
  `EOSERV_IMPORT.md` and etheos, cited in code.
- Deep (EoPub `serv_*.epf`) import and export: `serv_shops.epf`, `serv_trainers.epf`, `serv_drops.epf`,
  `serv_inns.epf`, `serv_chats.epf` using the `deep` schema layouts already present, plus maps
  and quests; mappings cited from the `serv_*.epf` loader reference.
- Drop rates normalised to effective rates when exporting to EOSERV percentages and every
  changed drop listed in the loss report; import picks a schema (or `--detect` reports failures
  with offset); role-based mappings report any missing role as a loss.
- Loss reports (JSON and readable text, modelled on eo-verity's `import-report.schema.json`) for
  cross-format imports/exports; `eostudio-cli import/export/roundtrip` for `eoserv` and `deep`;
  byte-identical same-format round trips where the format supports it, loss reports otherwise.
  (M4.9 follow-up: the CLI has only `roundtrip vanilla` today; `eoserv` and `deep` are added here.)

Done when: EOSERV and Deep import, export and round-trip through the CLI and core with cited
mappings, byte-identical same-format tests, effective drop rates, formulas.ini and quest
translation, and complete loss reports; real test data covered or skipped with a message.

### M10 — Git

Scope:
- `eostudio-git` with `gix`: status, stage/unstage, commit, branch list/switch/create, history,
  semantic diff; push, pull and authentication through the system `git` binary.
- Git dock panel and Git menu: changed records grouped by table with readable names, stage and
  unstage, commit box, branch controls, pull/push, per-record history from the context menu.
  Semantic diff: field-level for records, visual before/after overlay for maps, textual diff
  for quests and client text.
- File watching: external changes (`git checkout`, external editor) reload affected records and
  mark open documents; a conflicted `ids.lock.toml` is repaired on open (§4.3). The merge driver
  CLI and project setup already exist.

Done when: a temporary repository shows status, staging, commit, branch create/switch, history,
semantic record/map diffs and push/pull through system git; external changes reload; conflicted
locks repair; tests and `cargo xtask check` pass.

### M11 — Build, dialogs and polish

Scope:
- Named export targets in `eostudio.toml` `[targets]` (format, target game version, output
  folder, `stable`/`compact` id policy); Build one target and Build All in the background with
  progress in Output; validation errors block a build unless overridden; loss reports open in a
  tab.
- ID policies (D6, §4.3) and player-data SQL migrations whenever an export changes an id used
  by the previous export: scripts for eo-verity, EOSERV/etheos and REOSERV, for SQLite and
  MySQL/MariaDB where supported, old lock → new lock, idempotent guarded migration table run in
  one transaction; packed id strings rewritten by generated SQL where possible with
  `eostudio-cli migrate-db` fallback.
- Dialogs: New Project (preset, name, LFS option, `git init`, `.gitattributes`, `.gitignore`,
  `eostudio.toml`), Import and Export (Vanilla server/client, EOSERV, Deep; schema detect,
  options, progress, loss report), Build (target selection/progress), Settings (per-user
  preferences, layout reset, recent projects, default folders); Welcome page New/Import
  enabled; Tools > Options wired.
- Packaging: release builds/archives or installers for supported platforms with bundled assets,
  icon, version and licence; performance pass against §8 targets (open, map tab, panning at
  60 fps, idle CPU, single-file save) and a final UI/UX screenshot review.

Done when: all dialogs work end to end; manifest targets, Build/Build All, validation override
and loss-report tab work; stable/compact policies and migrations are generated and tested for
all supported server schemas and databases (including `migrate-db`); packaging artifacts build;
§8 targets are measured and met; `cargo xtask check` passes.

## 12. Open questions

- Whether the `compact` id policy should become the default once migrations are proven (§4.3).
- Where the 0.0.28 and 0.3.29K rendering differ in ways that matter to a 0.0.28 target. Recorded
  in the M4 spec.
