# Validation

`eostudio_core::validate::validate(&project, &refs)` returns a deterministically
ordered `Vec<Problem>`. The CLI command `eostudio-cli validate <project_dir>`
prints the same problems grouped by severity then code (or as a JSON array with
`--json`) and exits 1 when any problem has severity `error`.

A `Problem` has a `severity` (`error`, `warning` or `info`), a stable kebab-case
`code`, a `location` (record field path, attached record field path, map key
with coordinates, or file path) and a human-readable `message`. Codes are
stable; change the meaning only by adding a new code. Rules find fields through
schema roles and references, never by hard-coded field names.

## Codes

| Code | Severity | Meaning | How to fix |
|---|---|---|---|
| `dangling-ref` | error | A reference retains a numeric id from an import because no record had that id (`Value::Ref(Dangling(id))`). | Re-link the field to an existing record with a key, or clear it if the target is optional; check the import report for the missing source id. |
| `linkable-numbers` | info | The app's Problems panel adds one project hint when unresolved numbers can be linked to existing records. It is computed in the background and is not emitted by `validate()`. | Double-click the row or use its context menu action Link Now. |
| `missing-ref` | error | A reference names a key that does not exist in the target table (or map/quest). | Pick an existing key, create the missing record, or clear the reference. |
| `value-out-of-bounds` | error | An integer is outside its field encoding's storage capacity, or a string exceeds its `max_length`. | Correct the value to the encoding capacity; imported data always fits the capacity. |
| `value-out-of-range` | warning | An integer fits its field encoding's capacity but is outside the schema's game range (`min..=max`), naming the field and range. The value still imports, loads and exports byte-identically. | Correct the value to the game range, or update the project's schema if the data legitimately needs a wider field. |
| `unknown-enum-value` | error | An integer is stored where the schema expects an enum variant name, or an enum name is not in the enum definition. | Write one of the enum names, or add the variant to the schema's `[enums.<Name>]` table. |
| `list-size` | error | A list has fewer or more items than the field's `min_items..=max_items`. | Add/remove items to fit the schema bounds, or update the schema bounds (and layout count encoding) if the format allows it. |
| `warp-off-map` | error | A warp's source tile lies outside its own map. | Move the warp onto a valid tile (`0..=width`, `0..=height` in the stored map header's coordinates) or remove it. |
| `warp-target-off-map` | error | A warp's destination coordinate lies outside the destination map. | Pick a destination tile inside the target map's bounds; follow the warp in the map editor to verify it. |
| `warp-target-blocked` | warning | One or more warps on a source map land on a tile with a blocking tile spec (wall/spec grid cell); the standable check matches the return-warp placement rule. Reported once per source map and destination landing tile at the first warp, naming the spec label when the schema has one (for example "which is blocked by a wall"). | Pick a standable landing tile, or clear the blocking spec if that is intended. |
| `spawn-off-map` | error | An NPC spawn lies outside its map. | Move the spawn inside the map bounds or remove it. |
| `sign-off-map` | error | A sign lies outside its map. | Move the sign inside the map bounds or remove it. |
| `chest-off-map` | error | A chest item spawn lies outside its map. | Move the chest inside the map bounds or remove it. |
| `tile-off-map` | error | A graphic-layer tile or tile-spec tile lies outside its map. | Move or delete the tile; the map editor's map-size check uses the same inclusive stored bounds. |
| `behavior-target-missing` | warning | An NPC's type selects a behaviour table (shop, inn, skill master or quest through the schema's polymorphic reference), but its behaviour reference is empty. Quest NPC behaviour ids are free rule ids, so a non-empty Quest `behavior_id` is never required to match an existing quest record. | Choose the shop/inn/skill master for the NPC (or a quest, usually the one it starts), or change its type if it does not need a behaviour record. |
| `unreachable-drop` | info | An NPC drop's effective rate is lower than its stored rate. The original server rolls once in 64000 and walks the drop list in order, accumulating rates until the sum reaches the roll (`eo-verity server/src/game/Npcvalues.cpp:256-285`); the drop that crosses 64000 keeps only the remainder, and any drop after the threshold never drops. List order matters: moving a drop earlier can restore its chance. | Lower this drop's rate to its effective rate, or lower earlier drops (or move this drop earlier) if it should keep its full chance. |
| `orphan-attached` | warning | An attached-table record (for example drops or talk) has no owning record, either stored standalone or left attached to a deleted owner. | Re-attach it to an existing owner or delete it. |
| `level-above-cap` | error | A level field (any schema int field whose name contains `level`, plus map warp `level_required`) is above `min(formulas.toml max_level, field encoding capacity)` and is unencodable, or is above a lower project `formulas.toml max_level`: default cap 253, but char-encoded level fields and map warps hold at most 252. A short-encoded level value above the schema's 253 game range but still encodable is `value-out-of-range` warning instead. | Lower the value to the effective cap, or raise `max_level` in `formulas.toml` (up to the field encoding capacity) if the project intentionally uses a higher cap. |
| `missing-graphic` | error | A record graphic field, worn doll graphic, or map header fill / graphic-layer tile names a graphic entry that has no bitmap in a graphics library the project has. | Restore the bitmap by adding or replacing it in the Graphics library, or change the field/tile to an existing graphic. |
| `missing-graphics-library` | warning | A whole graphics library is absent from the project (for example a server-only project without client graphics), reported once per library instead of one `missing-graphic` error per use. | Import the client graphics with Project > Import Project Data (or Import Graphics on the warning) to check every reference. |
| `coord-off-map` | warning | A schema coordinate triple (`coord_map`/`coord_x`/`coord_y`, resolved through matching cases) points outside the referenced map's bounds `0..=width`, `0..=height`. | Pick an x/y tile inside the target map, or change the map reference. The coordinate picker shows the target map. |
| `entity-requires` | warning | A map entity layer with a schema `requires = { grid, flag }` rule has records on a tile whose grid enum value does not carry the flag (or the tile is empty). One warning is reported per tile and off-map tiles are skipped (they already have an off-map error); the vanilla server ignores such chest items. The vanilla schema requires an item spawn to sit on a Chest tile. | Put the matching grid tile (for example a Chest spec) under the entity, or move/remove the entity. |
| `arena-map-twice` | error | Two arena records name the same map. The original server refuses an arena file that names a map twice (`eo-verity server/src/arenas/Arenas.cpp`). | Delete the duplicate arena or point it at another map. |
| `arena-place-off-map` | error | An arena place (waiting or arena tile) lies outside its map's bounds `0..=width`, `0..=height`. | Move the place onto the map or pick another map. |
| `arena-place-on-wall` | warning | An arena place points at a wall tile. | Move the place onto a passable tile. |
| `arena-waiting-tile-twice` | warning | Two places in one arena use the same waiting tile, so the second one never sends a separate player. | Move or remove one of the places. |
| `arena-no-places` | warning | An arena has no waiting-to-arena places, so it moves no players. | Add at least one place or disable the arena. |
| `arena-waiting-tile-not-arena` | info | A waiting tile does not have the map's Arena tile type; the game client warns players standing there. | Paint the Arena tile type on the waiting tile if the map uses it. |
| `arena-fighters-zero` | warning | An arena's fighter count is 0 or below; the original server holds every round while that many players are inside, so no round starts. | Set the fighter count to 1 or more. |
| `client-drawing-range` | error | A client drawing position (`gfx/client_tables.toml` x/y offset, attack offset or name height) is outside -512..512 pixels. | Correct the value in the Client Drawing editor or reset it to the client default. |
| `client-drawing-layer` | error | A spell effect layer is switched on but the project's `gfx024` has no picture for it. | Add the missing effect picture or switch the layer off. |
| `client-drawing-frames` | error | An effect's frame count cannot be taken from its picture: a sheet not wider than the split width has one frame, and a wide sheet must divide evenly into the frame count. | Change the frame count to fit the picture, or replace the picture. |
| `help-unknown-tag` | warning | An EHF help page line carries a tag or tag argument the 0.3.29K client does not understand (for example `<Bold>` or `<normal noicom>`). | Use one of `title`, `bold`, `newline`, `normal`, `link` and the `noicon` argument (`eo-verity client/game-0.3.29k/Ctrl_help.cpp:112-173`). |
| `help-broken-link` | warning | An EHF `<link target>` names a help page that does not exist in `client/help/`. | Create the target help page or change the link target; nothing cascades when a page is deleted. |
| `help-encoding` | error | A help page line contains a character that cannot be exported as Windows-1252. | Replace the character with one in the client's code page. |
| `string-encoding` | error | An EDF string table line contains a character that cannot be exported as Windows-1252, or an embedded line break. The client reads EDF files as ANSI text (`eo-verity client/game-0.3.29k/Ctrl_credits.cpp:70-100`, `Stringunit.cpp:46-120`), and the scramblers only reorder bytes. | Replace the character with one in the client's code page and keep each entry on one line. |
| `word-filter-delimiter` | error | A Word Filter data line has an empty entry (a stray `:` separator) or is missing its trailing `:` terminator (`eo-verity client/game-0.3.29k/Packetcontrols.cpp:52-83`). | Edit the Word Filter as one word per row; each entry must be one word without `:`. |
| `formula-unreadable` | error | A formula in `formulas.toml` does not parse. | Fix the expression syntax shown in the Problems message; the Formulas editor marks the error with a squiggle while typing. |
| `formula-unknown-name` | error | A formula in `formulas.toml` uses a variable or function the formula engine does not know. | Use one of the names in the Formulas editor's Variables and Functions list or completion list. |
| `unused-passthrough` | warning | One warning for the whole project when an old project still holds files under `passthrough/`, including old templates. Nothing is deleted or loaded. | Delete the files from the project's `passthrough` folder; if the project came from a server folder, look for account databases and settings first. If they were committed, they are still in the Git history. |
| `formula-unexpected-variable` | warning | A formula in `formulas.toml` uses a known variable that this formula's evaluation context does not receive. | Use a variable the formula receives (listed first in the Variables and Functions list), or change the formula. |

Map bounds follow the EMF header: the project map stores the EO char values
(`width`, `height`), and the original server adds one when loading
(`eo-verity/server/src/game/Mapcontrol.cpp:879-880`), so valid coordinates are
`0..=width` and `0..=height` (the 0.3.29K client checks `x <= width` and
`y <= height`, `Mapprotection.cpp:534`).

Duplicate display names are not a problem: the game deliberately reuses one name for
several items that differ by colour, gender and so on.

## Quest problems

Quest sources are validated with the merged signature catalogue (`schema/quests.toml`
overrides the built-in entries). Each quest diagnostic is reported at
`quests/<key>.<extension>:<line>` with its severity and quest diagnostic code
(`unknown-action`, `unknown-rule`, `argument-count`, `argument-type`, `unknown-state`,
`unreachable-state`, `dialect-unsupported`, `raw-number` and parse diagnostics). A raw
number in a typed argument is a warning, never an error. Symbolic references to missing
keys are reported as `missing-ref` at the reference line.

## Incremental validation

`eostudio_core::validate::validate_incremental(&project, &refs, &changed)` re-validates only
the rules affected by edits to `changed` records or maps. It runs record-local, reference,
attached-record and map rules for the edited records plus the records whose references point
at an edited or renamed key (found through the `RefIndex`). Its `IncrementalValidation`
result lists the affected records and carries the fresh problems; `apply_incremental`
replaces just those entries in a stored problem list. `validate_records` is a convenience
wrapper returning only the problems. A property test checks that incremental updates equal a
full `validate` after random edits.
