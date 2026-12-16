# Roadmap rework after M4.8

DESIGN.md §11 now lists only what remains after M4.5–M4.8. This file records where
the old milestones went, what is already built, what is obsolete and the few open
questions.

## Old milestone → new milestone

| Old | New | Notes |
|---|---|---|
| M5 Record editors | M5 (remaining) + M6 (client data) | Editors, previews, formulas, simulator, help, references and type-aware fields are built (M3–M4.8). Left: record CRUD/delete warnings/rename, schema editor, Find, class stat curve/association links, D19 coordinate picker, and EDF/EHF editors. |
| M6 Graphics editor | M6 (remaining) | Browsing, previews, picker and used-by built (M4.5–M4.7); basic add/remove/replace/export exists. Left: reference warnings, size/colour-key checks, chosen id, file dialogs, drag-drop, undo. |
| M7 Map editor I | M5 (coordinate picker) + M7 (editing) | Viewer, warp following, tooltips, overlays and spawn stacks built. Entity editing joins the single map editor M7; D19 seat is M5. |
| M8 Quest editor | M8 | Untouched (`eostudio-quest` is a stub). Quest dialect translation moves here from old M9 because it needs the parser. |
| M9 EOSERV and Deep | M9 | Deep schema layouts and EOSERV formula conversion exist; importers, exporters, round trips and loss reports remain. |
| M10 Git | M10 | Id-lock merge driver CLI exists (`eostudio-cli merge-ids`); Git panel, diffs, history, branches and file watching remain. |
| M11 Map editor II | M7 | Merged with Map editor I into one map editor milestone (DESIGN §6.5, D24–D36). |
| M12 Build and polish | M5/M6/M10/M11 | Dialogs, Settings, targets, Build All, id policies, SQL migrations, packaging and the performance pass are M11; Find is M5; file watching is M10. |

## What M4.5–M4.8 already delivered

By old milestone:

- **M5 Record editors:** generated editors for every record table (M3), NPC/item/spell
  previews (M4), nested grids and fixed-size lists, compact header/tabs/help strip,
  designer help text and encoding ranges, `formulas.toml` + Formulas document, Combat
  Simulator document, skill master master-detail editor, references list in the Record
  panel, and M4.8 type-aware fields (`applies`/`cases`), help text and encoding limits.
- **M6 Graphics editor:** named gfx libraries, graphics library documents with grid,
  animated client-faithful previews, used-by links and per-map tile usage, smart graphic
  picker with sheet previews, item previews on the iso stage, body skins, spell icon
  hover. Resource Add/Replace/Remove/Export actions exist but still need the checks,
  warnings, file dialogs, drag-drop and undo listed in M6.
- **M7 Map editor I:** read-only map viewer with pixel pan and 25–400% zoom, layer/spec/
  grid/overlay toggles, client cursor, hover tooltips, activation chooser, double-click
  warp following (no Back/Forward history yet), and M4.8 stacked-spawn markers. No
  entity editing and no coordinate picker yet.
- **M8 Quest editor:** nothing.
- **M9 EOSERV and Deep:** `deep` layouts in the schema presets, EOSERV/etheos formula
  infix ↔ RPN conversion and defaults (not wired to an exporter yet). No EOSERV or Deep
  importer/exporter and no loss report writer.
- **M10 Git:** `eostudio-cli merge-ids`, `.gitattributes` and `git init` on new projects
  (`eostudio-cli new`). The `eostudio-git` crate is still a stub.
- **M11 Map editor II:** none; the viewer parts are in M7.
- **M12 Build and polish:** CLI `new`, `import/export/roundtrip` for Vanilla server and
  client, `validate`, `merge-ids`; Open Project dialog, Welcome page and persisted shell
  settings (M4.7 W1). No New Project/Import/Export/Build/Settings dialogs, export
  targets, id policies, SQL migrations, packaging or §8 performance pass.
- **M4.8:** type rules and applicable fields, citation-free help, encoding ranges and
  string limits, references list in the Record panel, skill requirements panel, and
  one-marker spawn stacks with leafed spawns.

## Obsolete and moved items

- "Record editors" and "Graphics editor browse/preview sets" as standalone milestones
  are obsolete: M3–M4.8 built them. Only the gaps above remain.
- The Map editor I / II split is obsolete: DESIGN §6.5 and M7 define one editor with
  painting and entity editing from the start.
- The old non-goal "server-only formulas" is obsolete: reversed in M4.5, updated in
  DESIGN §1 and §4.1.
- Quest dialect translation moves from old M9 to M8 (still delivered, used by EOSERV
  export in M9).
- No promised item is dropped. Carried forward: EOSERV/Deep import/export (M9), both
  quest dialects (M8), Git panel (M10), EDF/EHF editors (M6), schema editor (M5),
  New Project/Import/Export/Build dialogs and Settings (M11), delete-with-references
  warnings and key rename (M5), graphics add/remove/replace (M6), packaging and SQL id
  migrations (M11), selection/copy-paste and minimap (M7), Find results (M5), file
  watching (M10), class stat curve and association links (M5).
- **D19 seat is M5:** the read-only viewer already renders, pans, zooms, hovers and
  reports the tile under the cursor, so modal tile picking needs no map-editing code;
  it removes the coordinate-field gap before M7 adds editing to the same viewer.
- **Legacy `[[doors]]` keys:** the user-decided layer list has no Doors layer, so the
  legacy EMF door-key list sits in Map Properties; warp `door` and chest `key` remain
  optional fields in the Warp and Item Spawn stamps.

## Decisions

1. **Eraser shape:** the Eraser uses the same 5×5 shape grid as the Brush (DESIGN D33).
2. **Cursor preview:** while a paint tool is active, draw a semi-transparent preview of the
   stamp at every brush cell with the real render's anchoring, offsets and draw order
   (pixel-aligned); the Eraser previews the empty client cursor tile at each cell (DESIGN
   D35).
3. **Music names:** the map picker defaults to "Track N"; optional project names live in
   `music.toml` (display only; the map stores the number).
4. **Map variants:** `00005christmas.emf` and similar stay passthrough for v1; modelling
   them is a post-v1 idea.
5. **Quest state-flow graph:** included in M8 (no longer v2; DESIGN §6.6).
6. **Selection:** a separate Select tool in the toolbar selects an isometric rectangle (a
   rectangle in map tile coordinates, drawn as an iso diamond/parallelogram on screen);
   copy/cut/paste between maps works on that selection (DESIGN D32).
