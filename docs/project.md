# The project format

A project is a plain-text folder (DESIGN.md §4, D12). It is meant to be
committed to git and diffed one record at a time. `eostudio-cli new <dir>`
creates the skeleton; `eostudio-cli import vanilla` fills it from a Vanilla
server folder.

## Layout

```text
eostudio.toml              manifest (this document)
schema/<table>.toml        record schemas copied from a preset
ids.lock.toml              key -> numeric id lock, per table
items/<key>.toml           records, one file per key
npcs/<key>.toml            records; drops and talk are attached sections
spells/<key>.toml
classes/<key>.toml
shops/<key>.toml
skill_masters/<key>.toml
inns/<key>.toml
maps/<key>.toml            project maps (DESIGN.md §4.5)
quests/<key>.oqf           original 0.0.28 quest sources (verbatim text)
quests/<key>.eqf           EO+ quest sources (verbatim text)
passthrough/<path>         files kept verbatim under their original path
.gitignore
.gitattributes             ids.lock.toml merge=eostudio-ids
```

`new` also runs `git init` and sets the local `merge.eostudio-ids.name` /
`merge.eostudio-ids.driver` config entries when `git` is on `PATH`; otherwise
it prints a warning and skips the git steps. It refuses a non-empty directory.

`passthrough/` keeps the original relative path (for example
`passthrough/pub/dbb001.ebf`, `passthrough/maps/00005christmas.emf` and
`passthrough/quests/tobeusedinhauntedhouse.txt2`), so exporting copies each
file back to the same place.

## `eostudio.toml`

```toml
format_version = 1
name = "Harbor World"
preset = "0.0.28"
target_game_version = "0.0.28"

[targets]

[files."pub/dat001.eif"]
checksums = [1234, 5678]
version = 1
content_hash = "0d4a2f4c9a1b7e55"
order = ["iron_sword", "wooden_sword"]
```

- `format_version` is `1`. A future incompatible format bumps it.
- `name` is the project display name (`--name` on `new`, otherwise the
  directory name).
- `preset` is the built-in schema preset the project's `schema/` was copied
  from (`0.3.x` or `0.0.28`). From then on `schema/` is authoritative.
- `target_game_version` is `"0.3.x"` or `"0.0.28"` (DESIGN D2).
- `[targets]` is an empty table until M12 adds named export targets.
- `[files."<source path>"]` records one exported binary pub file (including
  each split part such as `pub/dat002.eif`):
  - `checksums`: the carried header checksum/signature values in layout order
    (`[]` for magic-only server pubs).
  - `version`: the carried header version byte, when the layout has one.
  - `content_hash`: a 64-bit FNV-1a hash over the file's record bodies in file
    order, with length framing per record, as 16 lowercase hex digits. The
    header count and checksums are not part of the hash.
  - `order`: optional record key order, written only when it differs from
    ascending locked-id order (see below).

On export, a file whose current content hash equals `content_hash` reuses the
stored checksums and version, giving byte identity. If the content changed, a
new checksum is derived deterministically from the new content hash and the
header item index; the version byte is carried. Exporting the same project
twice therefore produces identical bytes, and no random signatures are ever
generated. A newly created part derives its checksums the same way and takes
its version from another manifest entry for the same table when one exists.

Map `rid` signatures live in `maps/<key>.toml` (the map header itself). Quests
are plain text and have no header. Passthrough files are copied verbatim.

## Own-id fields

Shops, skill masters and inns are identified by their behaviour id field, not
by position (`eo-verity/server/src/game/{Shopvalues,Learnvalues,Innvalues}.cpp`).
Their schemas mark `behavior_id` with the `id` role:

- a table has at most one `id` field;
- it must be an `int`;
- an attached table may not have one.

An `id` field is **not written to record TOML**. On import the importer seeds
`ids.lock.toml` from the value in the binary record; on export the locked id
fills the field. Record files therefore stay stable when ids change only in
the lock.

Positional tables (`items`, `npcs`, `spells`, `classes`) use 1-based record
position as their id. Maps use the number in `maps/NNNNN.emf`; quests use the
number in `quests/NNNNN.txt`. Attached `drops` and `talk` records are keyed by
their owning NPC id, which is the NPC's locked id.

## Record order

Byte-identical export needs the original record order:

- Positional tables are always written in ascending id order, with blank
  placeholder records built from schema defaults for gaps. Split pub tables
  are re-split at 900 records per part (250 for classes).
- Own-id tables (shops, skill masters, inns) and attached files (drops, talk)
  are written in ascending locked id order unless the manifest file entry has
  an `order` list. The importer writes `order` only when the source file's
  record order differs from ascending id order. For attached files the list
  holds the owning record's key for each record (repeated when one owner has
  several records).
- New rows not covered by `order` follow in ascending locked-id/key order.

The 0.0.28 test data happens to be sorted by id for every table and attached
file, so its manifest entries have no `order` lists.

## Save behaviour

The project tracks dirtiness per schema file, record, map, quest and
passthrough file:

- Saving writes only dirty items, and compares the canonical bytes with the
  existing file first, so an unchanged file is never rewritten.
- Removed records, maps, quests and passthrough files are deleted.
- Attached records are stored inside the owning record's TOML; editing an
  attached section marks the owner dirty.
- On native targets `Project::load` reads and parses files in parallel with
  `std::thread::scope`; on wasm it runs sequentially. The core crate remains
  wasm-clean and accesses files only through the `Fs` trait (`NativeFs` on
  native, `MemoryFs` for tests).
