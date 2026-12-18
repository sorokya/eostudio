# Game content / data editing tools — outside research

Scope: what makes tools for editing game content (records/databases, maps, sprites/sheets, asset import, export/build, references, validation) productive. Written for EO Studio after reading `README.md`, `DESIGN.md` and `docs/ux-review/*.md`. Based on 39 distinct pages fetched: vendor documentation, manuals, release notes, configuration wikis, issue trackers and user forums for Tiled, LDtk, RPG Maker tooling, Unity, Godot, Unreal, Aseprite, CastleDB, xEdit/Creation Kit, Mod Organizer 2, and game-tools UX articles.

Every claim is linked to its source.

---

## 1. Principles

### P1. Make one edit cost one action and show its result immediately
**Why:** Designers improve content by trying many variants; slow or multi-step loops reduce the number of revisions and therefore quality. Real-time preview and instant update are the core of fast iteration ([Khawaja, "Making Your Game Tools Fast And Efficient"](https://www.gamedeveloper.com/design/making-your-game-tools-fast-and-efficient)).
**In practice:**
- Tiled rewrote Automapping to be 10–30× faster and made "AutoMap While Drawing" part of the paint operation instead of separate undo steps ([Tiled 1.9](https://www.mapeditor.org/2022/06/25/tiled-1-9-released.html)).
- Tiled's Automapping manual shows rules applying "dynamically as you draw" ([Automapping](https://doc.mapeditor.org/en/stable/manual/automapping/)).
- LDtk auto-layers paint tiles automatically from rules as you paint the IntGrid layer ([LDtk rules](https://ldtk.io/docs/general/auto-layers/auto-layer-rules/)).

### P2. Show real things — names, icons, graphics — never raw identifiers
**Why:** Raw ids force users to remember mappings, hide mistakes, and make lists hard to scan; showing the actual asset lets people recognise what they are editing.
**In practice:**
- CastleDB's "Display Column" shows a row's human name instead of its unique identifier in references, and "Display Icon" adds a tile icon ([CastleDB](http://castledb.org)).
- Creation Kit's Object Window is a category tree with a text filter and a Preview Window for models ([Creation Kit interface](https://starfield.creationkit.bethesda.net/Creation_Kit_Interface_Introduction)).
- Tiled gives object-reference properties a context action to jump to the referenced object ([Custom Properties](https://doc.mapeditor.org/en/stable/manual/custom-properties/)).

### P3. References are picked, not typed
**Why:** Typed ids are error-prone and hide what is being referenced; a model-aware picker prevents invalid links at entry time.
**In practice:**
- CastleDB reference columns let you "select it directly"; the model validates input and eases entry ([CastleDB](http://castledb.org)).
- Tiled's typed custom properties use dedicated editors and support enums/classes ([Custom Properties](https://doc.mapeditor.org/en/stable/manual/custom-properties/)).
- Unity's search supports a visual query builder where you pick a referenced asset from a list instead of typing its path or id ([Unity search](https://docs.unity3d.com/6000.1/Documentation/Manual/search-assets.html)).

### P4. Every reference is navigable in both directions
**Why:** "Where is this used?" and "what is this pointing at?" are the two most common questions while editing connected data; answering them inside the tool avoids grep and guesswork.
**In practice:**
- CastleDB: `F4` goes to the row referenced by the cell, `F3` searches for references to the current row ([CastleDB](http://castledb.org)).
- Unity: `p: ref="Assets/…"` finds assets referencing an asset, and right-click offers Find References In Scene/Project ([Search the Asset Database](https://docs.unity3d.com/6000.1/Documentation/Manual/search-assets.html)).
- xEdit has an explicit "list records referencing a plugin" script/function ([xEdit cleaning](https://tes5edit.github.io/docs/7-mod-cleaning-and-error-checking.html)).
- Tiled object-reference properties can jump to the referenced object ([Custom Properties](https://doc.mapeditor.org/en/stable/manual/custom-properties/)).

### P5. Separate identity from display order and numeric slots
**Why:** Moving, inserting, or deleting entries that are keyed by sequential numbers breaks every reference and makes merges dangerous; stable keys make refactors and collaboration tractable.
**In practice:**
- LDtk introduced string IIDs (GUIDs) so identifiers stay unique across machines and projects shared through Git, and plans to retire integer UIDs ([LDtk identifiers](https://ldtk.io/docs/game-dev/json-overview/unique-identifiers/)).
- CastleDB rows use string unique identifiers for referencing across sheets ([CastleDB](http://castledb.org)).
- RPG Maker's internal numeric IDs mean reordering requires a third-party tool to rewrite references across all project JSON files; the tool also warns that plugin/script references cannot be rewritten automatically ([RPGMT](https://aerobiba.itch.io/rpgmt-rpg-maker-mvmz-database-tool-pro)).
- xEdit documents the cost of identity churn: deleted references and identical-to-master "dirty edits" cause crashes and conflicts ([xEdit cleaning](https://tes5edit.github.io/docs/7-mod-cleaning-and-error-checking.html)).

### P6. The data model lives with the data and drives the editor
**Why:** A schema attached to the data gives validation, typed inputs and pickers for free, and lets non-programmers extend the model without code changes.
**In practice:**
- CastleDB: "each sheet has a data model. The model allows the editor to validate data and eases user input" ([CastleDB](http://castledb.org)).
- LDtk entity fields have types, bounds, nullability and array sizes, and are edited per entity definition ([LDtk entities](https://ldtk.io/docs/general/editor-components/entities/)).
- Tiled custom types (enums and classes) are saved in the project and used by the Properties view ([Custom Properties](https://doc.mapeditor.org/en/stable/manual/custom-properties/)).

### P7. Separate definitions (templates) from instances (overrides)
**Why:** One edit to a shared definition must propagate, while individual placements still need local overrides and variations; that is what keeps large projects consistent without copy-paste drift.
**In practice:**
- LDtk explicitly divides Definitions (global behaviour) from Instances (per-level data) ([LDtk interface](https://ldtk.io/docs/general/editor-components/)).
- Unity Prefabs: edits to the Prefab Asset propagate to instances, instances can override properties, and variants group overrides ([Unity Prefabs](https://docs.unity3d.com/2020.3/Documentation/Manual/Prefabs.html)).
- Creation Kit distinguishes Base Objects (templates) from References (instances), warning that editing a base object changes every placed reference ([Creation Kit interface](https://starfield.creationkit.bethesda.net/Creation_Kit_Interface_Introduction)).
- Tiled tile properties are inherited by tile objects and overridden per object ([Custom Properties](https://doc.mapeditor.org/en/stable/manual/custom-properties/)).

### P8. Bulk editing is a first-class feature
**Why:** Content work is rarely one record at a time; changing 20 items' stack rules or 200 tiles should not mean 20 or 200 identical trips through the UI.
**In practice:**
- Unity Inspector multi-selection shows shared properties, displays a dash for differing values, copies a new value to all selected objects, and can set a property to the value of a chosen object ([Unity Inspector](https://docs.unity3d.com/2020.3/Documentation/Manual/UsingTheInspector.html)).
- Tiled's Properties view supports multi-selection "for changing the properties of many objects at once" ([Custom Properties](https://doc.mapeditor.org/en/stable/manual/custom-properties/)).
- Godot can reimport multiple selected assets at once with per-parameter checkboxes, so only checked parameters change ([Godot import](https://docs.godotengine.org/en/stable/tutorials/assets_pipeline/import_process.html)).
- CastleDB supports multi-row and range selection, copy/paste across cells/rows, and automatic column-type conversion ([CastleDB](http://castledb.org)).

### P9. Undo must match the user's unit of work
**Why:** Users think in terms of "one stroke", "one paste", "one refactor"; intermediate micro-steps make undo useless and scary.
**In practice:**
- Tiled made "AutoMap While Drawing" changes part of the same undo step as the paint operation ([Tiled 1.9](https://www.mapeditor.org/2022/06/25/tiled-1-9-released.html)).
- CastleDB provides `Ctrl+Z`/`Ctrl+Y` undo/redo as a basic editor function ([CastleDB](http://castledb.org)).
- Game-tool architecture guidance singles out undo/redo/cut/copy/paste as foundation features that must be designed early because they cut across the whole app ([Khawaja](https://www.gamedeveloper.com/design/making-your-game-tools-fast-and-efficient)).

### P10. Validation is continuous, layered and actionable
**Why:** Catching errors at the moment they are introduced, at save, and in CI prevents costly late failures and gives non-programmers confidence to edit.
**In practice:**
- Unreal's Data Validation runs on asset save by default, from Content Browser menus (asset, asset+dependencies, folder), project-wide, and in CI via a commandlet, reporting messages in the Message Log ([Unreal Data Validation](https://dev.epicgames.com/documentation/en-us/unreal-engine/data-validation-in-unreal-engine)).
- xEdit's "Check for Errors" reports unresolved references and wrong reference types, and there is a separate check for circular leveled lists ([xEdit cleaning](https://tes5edit.github.io/docs/7-mod-cleaning-and-error-checking.html)).
- CastleDB's model validates values as they are entered ([CastleDB](http://castledb.org)).

### P11. Never discard data silently; report what changed, what was lost, and where
**Why:** Different formats and sources rarely agree; hidden drops corrupt data and destroy trust, while explicit loss/conflict reports let the user decide.
**In practice:**
- Unreal data-table import exposes "Ignore Extra fields" and "Ignore Missing Fields", with warnings when they are off, plus an explicit key field ([Data Tables](https://dev.epicgames.com/documentation/en-us/unreal-engine/data-driven-gameplay-elements-in-unreal-engine)).
- Godot lets a file be imported as `Keep File (exported as is)` or `Skip File (not exported)`, and ignores folders explicitly ([Godot import](https://docs.godotengine.org/en/stable/tutorials/assets_pipeline/import_process.html)).
- RPGMT creates backups, shows a log window of changed files and warnings, and documents exactly which references it cannot rewrite ([RPGMT](https://aerobiba.itch.io/rpgmt-rpg-maker-mvmz-database-tool-pro)).
- Tiled's Automapping warns that object outputs have caveats (rotation/alignment ignored) ([Automapping](https://doc.mapeditor.org/en/stable/manual/automapping/)).

### P12. Import is a first-class workflow with defaults, presets and per-file overrides
**Why:** Content arrives from spreadsheets, older formats and other tools; a predictable import pipeline with reusable defaults avoids repetitive configuration and one-off mistakes.
**In practice:**
- Godot's Import dock edits per-asset parameters, offers `Preset…` and project-wide Import Defaults, and keeps per-asset config in committed `.import` files ([Godot import](https://docs.godotengine.org/en/stable/tutorials/assets_pipeline/import_process.html)).
- Unity's Preset Manager applies default presets for new assets/components, with filters by name, directory, extension and glob, applied in order, and partial presets ([Unity Preset Manager](https://docs.unity3d.com/2020.3/Documentation/Manual/class-PresetManager.html)).
- Tiled lets a project define an Automapping rules file while per-folder `rules.txt` overrides it and maps can be filtered by filename ([Tiled 1.9](https://www.mapeditor.org/2022/06/25/tiled-1-9-released.html); [Automapping](https://doc.mapeditor.org/en/stable/manual/automapping/)).

### P13. Make conflicts visible and explain the resolution model
**Why:** When two sources define the same thing, silent last-wins behaviour hides breakage; users need to see who wins, who loses, and why, and override per item.
**In practice:**
- xEdit colours records as conflict vs override vs identical-to-master, shows every module's version side by side, and explains the load-order winner rule; it supports Copy as Override into a patch plugin ([xEdit conflict detection](https://tes5edit.github.io/docs/5-conflict-detection-and-resolution.html)).
- Mod Organizer 2's Conflicts tab lists files this mod overwrites (lower priority), files it is overwritten by (higher priority), and non-conflicting files; it can hide a losing file per item ([MO2 mod information](https://github.com/ModOrganizer2/modorganizer/wiki/Mod-information-window)).
- Tiled stores a project "Compatibility Version" so saving/exporting targets an older format deliberately ([Tiled projects](https://doc.mapeditor.org/en/stable/manual/projects/)).

### P14. Navigation must not destroy the user's working state
**Why:** Losing a carefully built selection, brush, or view when clicking elsewhere costs time and feels like a bug; preserving context makes exploration safe.
**In practice:**
- A Tiled user reported that switching tilesets overwrote a complex brush; the discussion notes saved stamps (`Ctrl+1-9`) are hard to discover and suggests a recent-stamps panel ([Tiled issue #3654](https://github.com/mapeditor/tiled/issues/3654)).
- Tiled sessions remember last opened files and dialog parameters, and switching maps inside a world keeps the view position ([Tiled projects](https://doc.mapeditor.org/en/stable/manual/projects/); [Worlds](https://doc.mapeditor.org/en/stable/manual/worlds/)).
- Unity lets you lock an Inspector to a selection or open a focused Inspector; you can open several Object Windows in Creation Kit for parallel reference ([Unity Inspector](https://docs.unity3d.com/2020.3/Documentation/Manual/UsingTheInspector.html); [Creation Kit interface](https://starfield.creationkit.bethesda.net/Creation_Kit_Interface_Introduction)).

### P15. Search is a core tool, not a filter box
**Why:** Once a project has hundreds of maps, items and NPCs, finding things by attribute ("all items with weight > 50", "records with missing scripts", "everything referencing this map") is the main way to work.
**In practice:**
- Unity's Search window supports typed queries across assets/properties/references (`p: t=Material ref=…`, `p: missing:scripts`), provider filters and a visual query builder ([Unity search](https://docs.unity3d.com/6000.1/Documentation/Manual/search-assets.html); [Search presets](https://docs.unity3d.com/6000.2/Documentation/Manual/search-presets.html)).
- Unreal's Content Browser combines a text filter with advanced filters, Collections, and "identify assets that might contain problems" ([Content Browser](https://dev.epicgames.com/documentation/en-us/unreal-engine/content-browser-in-unreal-engine)).
- Tiled offers `File > Open File in Project` (`Ctrl+P`) to jump to any recognised file in project folders ([Tiled projects](https://doc.mapeditor.org/en/stable/manual/projects/)).

### P16. Stay fast as the project grows; make slow work explicit and interruptible
**Why:** Waiting breaks flow; a tool that slows sharply at real project scale pushes users back to text files or scripts.
**In practice:**
- Tiled rewrote its Automapping algorithm for a 10–30× speed-up because delays were noticeable ([Tiled 1.9](https://www.mapeditor.org/2022/06/25/tiled-1-9-released.html)).
- xEdit shows a progress bar and elapsed time for conflict filtering, warns that 100+ mods can take minutes and needs memory, and offers a faster "Very Quick Show Conflicts" mode ([xEdit conflict detection](https://tes5edit.github.io/docs/5-conflict-detection-and-resolution.html)).
- RPG Maker tooling warns that increasing database limits makes the event editor progressively slower ([RPGMT](https://aerobiba.itch.io/rpgmt-rpg-maker-mvmz-database-tool-pro)).
- Unreal docs note that large data tables need thought about async loading and soft references ([Quod Soler](https://www.quodsoler.com/blog/using-datatables-to-store-game-data)).

### P17. Treat the tool itself as a product
**Why:** Tools are where most content time is spent; neglected UI, unknown shortcuts and inconsistent controls cause errors and slow teams down even when the underlying engine is good.
**In practice:**
- Industry guidance notes that tool UI is often under-funded, and recommends user interaction studies, consistency with familiar controls, and saving UI state between sessions ([Khawaja](https://www.gamedeveloper.com/design/making-your-game-tools-fast-and-efficient)).
- LDtk ships an in-app keyboard-shortcut cheat sheet (`H`) and a compact-bar mode (`Tab`) ([LDtk interface](https://ldtk.io/docs/general/editor-components/)).
- Creation Kit provides a dedicated Hotkeys page and warns that first load may look unresponsive instead of failing silently ([Creation Kit interface](https://starfield.creationkit.bethesda.net/Creation_Kit_Interface_Introduction)).
- Godot users complained `.import` files clutter folders and are "not always immediately clear" in purpose — a documentation/UI clarity problem, not just a format problem ([Godot issue #24177](https://github.com/godotengine/godot/issues/24177)).

---

## 2. Patterns

### 2.1 Record / database editors
- **Grid-first with a live model.** A spreadsheet grid with typed columns, inline enum/flag editors and reference pickers; the model validates as you type. CastleDB supports text, bool, int, float, colour, enum, flags, reference, file, image, tile, list and custom types ([CastleDB](http://castledb.org)).
- **Detail-on-select / property inspector.** Selecting one or many objects shows shared properties; differing values show as a dash, and a new value applies to all selected items ([Unity Inspector](https://docs.unity3d.com/2020.3/Documentation/Manual/UsingTheInspector.html)).
- **Typed field constraints and defaults.** LDtk entity fields declare ranges, nullability and array sizes (e.g. `lifePoints` in [0,100] non-null) ([LDtk entities](https://ldtk.io/docs/general/editor-components/entities/)). Tiled custom enums can save as readable strings or numeric indices and support multi-value flags up to 31 ([Custom Properties](https://doc.mapeditor.org/en/stable/manual/custom-properties/)).
- **Display metadata on the model.** Designate which column labels a row and which image column is its icon, so references show "Iron Sword" + sprite rather than an id ([CastleDB](http://castledb.org)).
- **Master/detail lists.** CastleDB List columns open a hidden sub-sheet for one-to-many rows ([CastleDB](http://castledb.org)); RPG Maker database tooling exposes one tab per database category (Actors, Classes, Skills, Items, …) and RPGMT adds moving, renaming and expanding those lists while updating references ([RPGMT](https://aerobiba.itch.io/rpgmt-rpg-maker-mvmz-database-tool-pro)).
- **Derived visualisations.** Unreal's Curve Table editor toggles between table and graph views ([Data Driven Gameplay](https://dev.epicgames.com/documentation/en-us/unreal-engine/data-driven-gameplay-elements-in-unreal-engine)); Creation Kit shows a model preview for 3D assets ([Creation Kit interface](https://starfield.creationkit.bethesda.net/Creation_Kit_Interface_Introduction)).
- **Templates vs instances.** Prefer "definition + instance overrides" over copy-paste: LDtk definitions affect all instances ([LDtk interface](https://ldtk.io/docs/general/editor-components/)), Unity Prefabs/Variants ([Unity Prefabs](https://docs.unity3d.com/2020.3/Documentation/Manual/Prefabs.html)), Creation Kit Base Object vs Reference ([Creation Kit interface](https://starfield.creationkit.bethesda.net/Creation_Kit_Interface_Introduction)).
- **Bulk operations.** Multi-row selection, copy/paste between sheets, column reordering/conversion, insert at cursor, row separators/groups ([CastleDB](http://castledb.org)); multi-asset parameter edits with per-parameter include checkboxes ([Godot import](https://docs.godotengine.org/en/stable/tutorials/assets_pipeline/import_process.html)).

### 2.2 Map editors
- **Layers: active, visible, locked are separate.** Aseprite layers have visible and locked states ([Aseprite layers](https://www.aseprite.org/docs/layers/)); Tiled automapping does not modify locked layers by default ([Automapping](https://doc.mapeditor.org/en/stable/manual/automapping/)); LDtk's palette changes with the active layer ([LDtk interface](https://ldtk.io/docs/general/editor-components/)).
- **Layer-following palette and multi-tile picker.** LDtk's tile picker selects rectangles by drag, adds/removes with Ctrl, and saves the current selection as a stamp with `S` ([LDtk tile picker](https://ldtk.io/docs/general/tile-layers/using-the-tile-picker/)). Tiled users value saved stamps but find them hard to discover ([Tiled #3654](https://github.com/mapeditor/tiled/issues/3654)).
- **First-class entity layers and placement.** LDtk entities are placed on entity layers with typed custom fields ([LDtk entities](https://ldtk.io/docs/general/editor-components/entities/)). Creation Kit drags base objects from the Object Window into the viewport (with Alt align-to-surface), supports marquee/Ctrl multi-select, snap to grid and free movement, and hotkeys to focus/top-view/cycle camera on the selection; marker overlays toggle with `M` ([Creation Kit interface](https://starfield.creationkit.bethesda.net/Creation_Kit_Interface_Introduction)).
- **Rule-based automation.** Tiled Automapping: ordinary map files as rule maps referenced by `rules.txt`, project-wide default plus per-folder override, filename filters, `MatchInOrder`, per-rule probability/disable/no-overlap, `Automap While Drawing` ([Automapping](https://doc.mapeditor.org/en/stable/manual/automapping/); [Tiled 1.9](https://www.mapeditor.org/2022/06/25/tiled-1-9-released.html)). LDtk auto-layers use visual grid rules and allow viewing the raw IntGrid without rendered tiles (`Shift+R`) to debug what is being painted ([LDtk rules](https://ldtk.io/docs/general/auto-layers/auto-layer-rules/)).
- **World / multi-map navigation.** Tiled world files show maps positioned together; clicking another map switches files while keeping the view position; worlds reload when changed on disk; huge worlds can load only adjacent maps; filename regex patterns place maps automatically. Tiled explicitly notes splitting maps makes editing by multiple people easier by avoiding merge conflicts ([Worlds](https://doc.mapeditor.org/en/stable/manual/worlds/)).
- **Sessions and context.** Tiled sessions restore open files, editor state and dialog parameters per project ([Tiled projects](https://doc.mapeditor.org/en/stable/manual/projects/)); switching maps preserves view/selection expectations (the brush-overwrite bug shows the failure mode to avoid) ([#3654](https://github.com/mapeditor/tiled/issues/3654)).
- **Tileset-level options instead of per-map hacks.** Tiled 1.9 added tile render size, fill mode, sub-rectangles in image collections, and class properties usable on all data types ([Tiled 1.9](https://www.mapeditor.org/2022/06/25/tiled-1-9-released.html)).

### 2.3 Sprite / sheet editors
- **Layers, cels, frames, groups.** Aseprite layers have name, per-frame cels, visibility, lock, continuous mode, groups, background rules, and tilemap layers ([Aseprite layers](https://www.aseprite.org/docs/layers/)).
- **Palette as a first-class document.** Indexed vs RGB determines whether the sprite depends on the palette; the palette is edited with `F4`/"Edit Palette"; picking a colour not in the palette offers to add it; palettes can be loaded/saved as presets ([Aseprite color bar](https://www.aseprite.org/docs/color-bar/); [Aseprite tutorial](https://aseprite.org/docs/tutorial/color-bar-tutorial)).
- **Sheet import with explicit geometry.** Import Sprite Sheet asks for offset `x,y`, sprite `width,height`, padding, and sheet type; order of extracted frames depends on sheet type ([Aseprite sprite sheet](https://www.aseprite.org/docs/sprite-sheet/)).
- **Sheet export with selection rules.** Export Sprite Sheet exports all visible layers or one selected layer, and frames selected by tags; layouts include horizontal, vertical and matrix ([Aseprite sprite sheet](https://www.aseprite.org/docs/sprite-sheet/)).
- **Source file vs export copies.** Always save the editable `.aseprite` file with full information; exports are derived copies. Export remembers the last options used; supports sequence naming (`frame001.png`), exporting selected frames/layers, resize, and animation direction ([Aseprite exporting](https://www.aseprite.org/docs/exporting/)).

### 2.4 Asset import (drop files, auto-detect, conflict resolution)
- **Drop into the project.** Godot accepts files dragged from the OS file manager into the FileSystem dock; imported output goes to a hidden cache folder (`res://.godot/imported/`) ([Godot import](https://docs.godotengine.org/en/stable/tutorials/assets_pipeline/import_process.html)).
- **Sidecar config committed; generated cache ignored.** Godot's `<asset>.import` files hold import configuration and "should be committed"; `.godot/` is ignored. Drawback reported by users: many extra files, merge work, and unclear purpose ([Godot import](https://docs.godotengine.org/en/stable/tutorials/assets_pipeline/import_process.html); [Godot #24177](https://github.com/godotengine/godot/issues/24177)).
- **Defaults + presets + filters.** Godot Import Defaults tab and `Preset…` menu set project-wide or reusable per-asset settings ([Godot import](https://docs.godotengine.org/en/stable/tutorials/assets_pipeline/import_process.html)). Unity Preset Manager applies default presets on creation/import, with filename/directory/extension/glob filters, ordered top-to-bottom, and partial presets ([Unity Preset Manager](https://docs.unity3d.com/2020.3/Documentation/Manual/class-PresetManager.html)).
- **Explicit format/type choice on import.** Unreal asks which type to import as and which row struct / key field to use; import options warn on extra or missing fields ([Data Tables](https://dev.epicgames.com/documentation/en-us/unreal-engine/data-driven-gameplay-elements-in-unreal-engine); [Data Driven Gameplay](https://dev.epicgames.com/documentation/en-us/unreal-engine/data-driven-gameplay-elements-in-unreal-engine)).
- **Multi-asset reimport.** Select many assets, tick only the parameters to change, reimport ([Godot import](https://docs.godotengine.org/en/stable/tutorials/assets_pipeline/import_process.html)).
- **Auto reimport and derived-change tracking.** Godot auto-reimports when the source checksum changes; imported files are hidden and regenerated if removed ([Godot import](https://docs.godotengine.org/en/stable/tutorials/assets_pipeline/import_process.html)).
- **Conflict resolution between duplicate sources.** xEdit distinguishes overrides from conflicts, shows all plugin versions in load-order columns, and resolves via load order or a patch plugin with copy-as-override / drag values ([xEdit](https://tes5edit.github.io/docs/5-conflict-detection-and-resolution.html)). MO2 lists per-mod "Overwritten by" and "Overwrites" plus an Advanced table of all providers, with per-file hiding and a filter, and notes conflicts are not necessarily problems ([MO2](https://github.com/ModOrganizer2/modorganizer/wiki/Mod-information-window)).
- **Rewrite references when identity changes; be explicit about what cannot be rewritten.** RPGMT moves/renames/expands database entries and updates standard references across JSON, but leaves script calls/plugin commands/comments alone and tells the user to review them; it logs changed files and backs up first ([RPGMT](https://aerobiba.itch.io/rpgmt-rpg-maker-mvmz-database-tool-pro)).
- **Watch for stale rows on reimport.** In Unreal Data Tables a row rename in CSV/JSON creates a new row and leaves the old one; reimport does not delete it automatically ([Quod Soler](https://www.quodsoler.com/blog/using-datatables-to-store-game-data)).

### 2.5 Export / build presets
- **Named targets stored in version control.** Godot export presets live in `export_presets.cfg` (safe to commit) while credentials live outside VCS ([Godot export](https://docs.godotengine.org/en/stable/tutorials/export/exporting_projects.html)). Tiled's project holds compatibility version and project-wide rules ([Tiled projects](https://doc.mapeditor.org/en/stable/manual/projects/)).
- **Validate prerequisites with actionable messages.** Godot refuses to export a platform and explains when SDKs or export templates are missing; template version must match the editor exactly ([Godot export](https://docs.godotengine.org/en/stable/tutorials/export/exporting_projects.html)).
- **Content selection per target.** Godot presets choose all resources, selected scenes/resources + dependencies, all except checked, or dedicated server, plus include/exclude filters for non-resource files; hidden version-control folders like `.git` are never included ([Godot export](https://docs.godotengine.org/en/stable/tutorials/export/exporting_projects.html)).
- **One target or all targets.** Godot offers Export Project, Export All (requires an export path on all presets), or PCK/ZIP only ([Godot export](https://docs.godotengine.org/en/stable/tutorials/export/exporting_projects.html)).
- **Headless parity for CI.** Godot has `--export-release`/`--export-debug` by preset name and `--export-pack`; Unreal's validation has a commandlet for CI ([Godot export](https://docs.godotengine.org/en/stable/tutorials/export/exporting_projects.html); [Unreal Data Validation](https://dev.epicgames.com/documentation/en-us/unreal-engine/data-validation-in-unreal-engine)).
- **Remember export settings.** Aseprite's Export As dialog remembers the last options used ([Aseprite exporting](https://www.aseprite.org/docs/exporting/)).
- **Format compatibility is an explicit project property.** Tiled's Compatibility Version is used to keep output readable by older Tiled or libraries ([Tiled projects](https://doc.mapeditor.org/en/stable/manual/projects/)).

### 2.6 Reference navigation ("find usages", go to definition)
- **Go to definition in one gesture.** CastleDB `F4` on a reference cell; Tiled's object-reference context action; Unity's Open/double-click on a search result ([CastleDB](http://castledb.org); [Tiled properties](https://doc.mapeditor.org/en/stable/manual/custom-properties/); [Unity search](https://docs.unity3d.com/6000.1/Documentation/Manual/search-assets.html)).
- **Find usages from the object itself.** CastleDB `F3` and row-menu "look for references"; Unity right-click Find References In Project/Scene and `p: ref=`; xEdit list records referencing a plugin; MO2 "Goto" shows mods involved in a conflict ([CastleDB](http://castledb.org); [Unity search](https://docs.unity3d.com/6000.1/Documentation/Manual/search-assets.html); [xEdit cleaning](https://tes5edit.github.io/docs/7-mod-cleaning-and-error-checking.html); [MO2](https://github.com/ModOrganizer2/modorganizer/wiki/Mod-information-window)).
- **Show a readable label and icon in every picker and link.** Display column/icon in CastleDB; tile icon in reference lists ([CastleDB](http://castledb.org)).
- **Rename/refactor updates references in one operation.** CastleDB type conversion on column change; RPGMT reference rewrite; LDtk UUIDs to survive movement and merges ([CastleDB](http://castledb.org); [RPGMT](https://aerobiba.itch.io/rpgmt-rpg-maker-mvmz-database-tool-pro); [LDtk identifiers](https://ldtk.io/docs/game-dev/json-overview/unique-identifiers/)).
- **Search doubles as navigation.** Typed query languages (Unity), category+text filter with preview (Creation Kit), project-wide file quick open (Tiled), collections/filters (Unreal) ([Unity search](https://docs.unity3d.com/6000.1/Documentation/Manual/search-assets.html); [Creation Kit interface](https://starfield.creationkit.bethesda.net/Creation_Kit_Interface_Introduction); [Tiled projects](https://doc.mapeditor.org/en/stable/manual/projects/); [Content Browser](https://dev.epicgames.com/documentation/en-us/unreal-engine/content-browser-in-unreal-engine)).

### 2.7 Validation
- **Model-level validation on entry.** Typed columns, enum/flag sets, field bounds, reference existence ([CastleDB](http://castledb.org); [LDtk entities](https://ldtk.io/docs/general/editor-components/entities/); [Tiled custom properties](https://doc.mapeditor.org/en/stable/manual/custom-properties/)).
- **Multiple scopes and triggers.** On save, single item, item+dependencies, folder, whole project, and CI commandlet are all supported by Unreal Data Validation; messages go to the Message Log ([Unreal Data Validation](https://dev.epicgames.com/documentation/en-us/unreal-engine/data-validation-in-unreal-engine)).
- **Concrete diagnostics with location and expectation.** xEdit reports the record path and the mismatch, e.g. a NULL reference where a set of record types was expected, and flags unresolved references separately; it also checks for circular leveled lists ([xEdit cleaning](https://tes5edit.github.io/docs/7-mod-cleaning-and-error-checking.html)).
- **Distinguish categories that need different responses.** xEdit separates conflicts, harmless overrides, identical-to-master dirty edits, deleted references and wild edits, each with guidance; MO2 notes conflicts are not automatically bad ([xEdit conflict detection](https://tes5edit.github.io/docs/5-conflict-detection-and-resolution.html); [xEdit cleaning](https://tes5edit.github.io/docs/7-mod-cleaning-and-error-checking.html); [MO2](https://github.com/ModOrganizer2/modorganizer/wiki/Mod-information-window)).
- **Safe automated cleanup/fixers.** xEdit Quick Auto Clean removes ITMs/deleted references; CastleDB converts column types when a safe conversion exists; Tiled Automapping fixes repetitive tile mistakes ([xEdit cleaning](https://tes5edit.github.io/docs/7-mod-cleaning-and-error-checking.html); [CastleDB](http://castledb.org); [Tiled automapping](https://doc.mapeditor.org/en/stable/manual/automapping/)).

---

## 3. Common complaints and how the best tools avoid them

| Complaint | Evidence | How good tools avoid it |
|---|---|---|
| **Merge conflicts in large scene/prefab YAML and GUID `.meta` files are painful** | Unity users hit "please open it in a text editor and fix the merge"; scenes/prefabs are hard to merge ([Unity forum](https://discussions.unity.com/t/unity-seems-to-have-merge-conflicts-please-open-it-in-a-text-editor-and-fix-the-merge/723118)). | Small per-record text files, line-oriented formats and stable ids. CastleDB puts newline-formatted JSON under Git/SVN ([CastleDB](http://castledb.org)); LDtk's string IIDs exist for multi-user Git projects ([LDtk](https://ldtk.io/docs/game-dev/json-overview/unique-identifiers/)); Tiled's world splitting is motivated by avoiding merge conflicts ([Worlds](https://doc.mapeditor.org/en/stable/manual/worlds/)). |
| **Generated sidecar files clutter repos, add merge work, and are unclear** | Godot issue #24177 lists cluttered folders, duplicated files in repos, moves/renames requiring the sidecar to move too, default changes requiring deleting sidecars, and unclear purpose ([Godot #24177](https://github.com/godotengine/godot/issues/24177)). | Keep generated caches out of VCS and only small config in VCS; provide project-wide defaults; explain sidecars in UI. Godot docs recommend committing `.import` but ignoring `.godot/`, and offer a Preset/Defaults UI ([Godot import](https://docs.godotengine.org/en/stable/tutorials/assets_pipeline/import_process.html)). |
| **Switching context destroys carefully built tool state (brush, selection, view)** | Tiled brush is overwritten by switching tilesets; users say it "feels like a bug"; saved stamps are hard to discover ([Tiled #3654](https://github.com/mapeditor/tiled/issues/3654)). | Preserve working state across navigation, or give explicit pin/lock. Unity can lock/focus an Inspector ([Unity Inspector](https://docs.unity3d.com/2020.3/Documentation/Manual/UsingTheInspector.html)); Tiled sessions remember open files/dialog parameters and world map switching keeps view position ([Tiled projects](https://doc.mapeditor.org/en/stable/manual/projects/); [Worlds](https://doc.mapeditor.org/en/stable/manual/worlds/)). |
| **Tile palettes are cluttered; multi-tile and animated-tile workflows are tedious** | Godot proposal lists cluttered palette, lacking multi-tile selection/placement, awkward tile rearrangement, and manual animated-tile assembly that is "tedious and error prone" ([Godot #1125](https://github.com/godotengine/godot-proposals/issues/1125)). | Layer-following palettes with multi-tile pickers and saved stamps (LDtk drag/Ctrl/`S` [LDtk tile picker](https://ldtk.io/docs/general/tile-layers/using-the-tile-picker/)); tileset-level render/fill options and sub-rectangles ([Tiled 1.9](https://www.mapeditor.org/2022/06/25/tiled-1-9-released.html)); clear selection/grid modes ([#1125](https://github.com/godotengine/godot-proposals/issues/1125)). |
| **Hidden "dirty" edits and accidental overrides cause conflicts** | Creation Kit can mark things modified easily, saving unintended overrides; ITMs, deleted references and wild edits are catalogued ([xEdit cleaning](https://tes5edit.github.io/docs/7-mod-cleaning-and-error-checking.html)). | Separate base definitions from instances and show overrides (Unity bold overrides + Revert/Apply [Unity Inspector](https://docs.unity3d.com/2020.3/Documentation/Manual/UsingTheInspector.html); Creation Kit base vs reference warning [CK](https://starfield.creationkit.bethesda.net/Creation_Kit_Interface_Introduction)); deterministic serialisation and cleanup tools ([xEdit](https://tes5edit.github.io/docs/7-mod-cleaning-and-error-checking.html)). |
| **Table reimport leaves stale rows; missing columns are skipped; you cannot add columns in-editor** | Unreal Data Tables: rename creates a new row and leaves the old one; unmatched columns are skipped with a log warning; adding a column requires editing the row struct ([Quod Soler](https://www.quodsoler.com/blog/using-datatables-to-store-game-data)). | Explicit key field and import options ([Data Tables](https://dev.epicgames.com/documentation/en-us/unreal-engine/data-driven-gameplay-elements-in-unreal-engine)); report extra/missing fields and keep warnings visible; allow schema editing as data, not code (CastleDB sheets have editable models [CastleDB](http://castledb.org)). |
| **Numeric database IDs and fixed caps make reordering/growth painful** | RPG Maker tools must rewrite references after moving entries; script/plugin references cannot be rewritten automatically; vendor says expanding entries slows the editor ([RPGMT](https://aerobiba.itch.io/rpgmt-rpg-maker-mvmz-database-tool-pro)). | Stable keys for authoring, ids assigned at export from a lock/migration policy (EO Studio's design; analogous to LDtk IIDs [LDtk](https://ldtk.io/docs/game-dev/json-overview/unique-identifiers/) and CastleDB string ids [CastleDB](http://castledb.org)); warn about opaque references ([RPGMT](https://aerobiba.itch.io/rpgmt-rpg-maker-mvmz-database-tool-pro)); back up and log ([RPGMT](https://aerobiba.itch.io/rpgmt-rpg-maker-mvmz-database-tool-pro)). |
| **Slow or memory-hungry tools at scale** | xEdit conflict filter over 100+ mods takes minutes and is memory-heavy; progress is shown ([xEdit](https://tes5edit.github.io/docs/5-conflict-detection-and-resolution.html)). Tiled Automapping was slow enough to merit a 10–30× rewrite ([Tiled 1.9](https://www.mapeditor.org/2022/06/25/tiled-1-9-released.html)). | Incremental/cached processing, fast paths (xEdit's Very Quick Show Conflicts [xEdit](https://tes5edit.github.io/docs/5-conflict-detection-and-resolution.html)); explicit progress and time estimates; design for large lists (Unreal soft refs/async [Quod Soler](https://www.quodsoler.com/blog/using-datatables-to-store-game-data)). |
| **Schema/migration changes can silently lose values** | Unreal: renaming/changing/reordering struct fields can drop or reset values in every table using it ([Quod Soler](https://www.quodsoler.com/blog/using-datatables-to-store-game-data)). Godot: changing import defaults raises "what should be reimported / what gets removed" questions ([Godot #24177](https://github.com/godotengine/godot/issues/24177)). | Versioned project format and compatibility modes (Tiled [projects](https://doc.mapeditor.org/en/stable/manual/projects/)); explicit reimport/keep rules (Godot [import](https://docs.godotengine.org/en/stable/tutorials/assets_pipeline/import_process.html)); validating conversions before applying (CastleDB automatic conversion only when available [CastleDB](http://castledb.org)). |
| **Opaque conflicts between overlapping sources** | Bethesda mod conflict resolution requires separate tools and a non-obvious load-order winner rule ([xEdit](https://tes5edit.github.io/docs/5-conflict-detection-and-resolution.html)); MO2 users must read lists of overwriting/overwritten mods ([MO2](https://github.com/ModOrganizer2/modorganizer/wiki/Mod-information-window)). | Colour-coded conflict vs override with a legend, all versions side-by-side, and explicit patch/copy-as-override workflow (xEdit [conflict detection](https://tes5edit.github.io/docs/5-conflict-detection-and-resolution.html)); per-mod overwritten/overwriting lists, filters and per-file hide (MO2 [mod info](https://github.com/ModOrganizer2/modorganizer/wiki/Mod-information-window)). |
| **Features are undiscoverable; loading looks like a hang** | Tiled saved stamps are "hard to discover and require foresight" ([#3654](https://github.com/mapeditor/tiled/issues/3654)); CK first load can look unresponsive and is documented as "normal" ([CK](https://starfield.creationkit.bethesda.net/Creation_Kit_Interface_Introduction)); LDtk ships an in-app shortcut sheet ([LDtk](https://ldtk.io/docs/general/editor-components/)). | In-app cheat sheets/hotkey pages, tooltips naming shortcuts, visible progress for slow tasks, consistent familiar controls ([Khawaja](https://www.gamedeveloper.com/design/making-your-game-tools-fast-and-efficient); [LDtk](https://ldtk.io/docs/general/editor-components/); [CK](https://starfield.creationkit.bethesda.net/Creation_Kit_Interface_Introduction)). |

---

## 4. Assessment checklist (yes/no)

Use on each screen/workflow. Mark **Yes** only if it is true without documentation or workarounds; a **No** is a candidate improvement. Items derive from the principles above (P# = section 1).

### Record / database editors
1. Are references shown as icon/name rather than raw ids or keys, with raw keys confined to tooltips/Advanced? (P2)
2. Can every reference be chosen from a searchable picker showing graphic/name and cleared without typing an id? (P3)
3. Can a referenced record be opened in one action, and is there a way back? (P4)
4. Does every record show a "used by / referenced by" list with readable names and clickable links? (P4)
5. Are bounds/constraints dependent on other fields (e.g. x/y range from the selected map) updated live? (P6)
6. Does each field show plain-language help and units, with exact min/max only where it helps? (P6, P17)
7. Are validation errors shown with plain record/field names and click-to-locate, never raw diagnostic codes? (P10)
8. Does a record editor show its game-context preview (item paperdoll, drop odds, stat curve, NPC sprite) without leaving the screen? (P1)
9. Does deleting a referenced record list every reference and never cascade silently? (P4)
10. Is renaming a key one undoable project-wide operation that updates records, maps and quest sources? (P5, P9)

### Bulk editing and grids
11. Can you select multiple rows/cells and copy/paste between records and list grids? (P8)
12. Can the same property be edited across several records at once, with differing values shown as mixed and a way to copy one object's value to the rest? (P8)
13. Can list rows (drops, trades, talk, ingredients) be added, removed, reordered and edited by keyboard with one undo per action? (P8, P9)
14. Do grids support arrow navigation without trapping Tab, column resizing/sorting where useful, and full-text tooltips on truncated cells? (P8, P17)

### Search and navigation
15. Is there a single "go to anything" shortcut plus a project-wide full-text/reference search? (P15)
16. Can searches be typed by attribute (missing reference, used by X, field value, type) rather than substring only? (P15)
17. Do results show friendly record/field/tile locations and open directly there? (P4, P15)
18. Do all filter/search boxes have a visible label or placeholder, a clear button, and consistent behaviour across panels? (P17)

### Map editor
19. Are active layer, layer visibility and layer lock separate, and does automation (fill/automap/paste) respect locks? (P7, P14)
20. Does the palette/properties dock follow the active layer, with a clear "blank" ground cell distinct from erasing? (P2, P8)
21. Can the tile picker select multi-tile rectangles/stamps, save/reuse stamps, rotate/flip, and show an accurate cursor preview? (P1, P8)
22. Are paint, erase, fill, entity stamp and paste each a single undo step, and is the largest map responsive? (P9, P16)
23. Are map entities edited through typed, named forms (NPC/item/map pickers) with a filterable entity list? (P2, P3)
24. Does following a warp open the destination centred on the tile, with back/forward history that restores view and active layer? (P4, P14)
25. Does selecting an entity or problem reveal its tile without losing current zoom, panning only if off-screen? (P14)
26. Are marquee selection, copy/cut/paste between maps, pending-paste preview and a minimap available? (P1, P8)

### Sprite / graphics editor
27. Is the graphics list a virtualised thumbnail grid with clear selection state and details (id, size, depth, usage)? (P2, P16)
28. Can you see "used by N" with links to each user, and does removal warn/list references? (P4)
29. Can you add (next free id or chosen), replace from PNG/BMP with size/colour-key checks, export a bitmap, and drag-drop files? (P3, P11)
30. Are preview sets available in game context (NPC frames/directions, paperdoll parts, spell effects, map tiles/animation)? (P1)
31. Does replacing a bitmap invalidate every derived thumbnail/preview that depended on it, and is the edit undoable? (P9, P11)
32. Are sheet/palette import and export (offset, grid, padding, tags/layers, layouts, remembered options) supported without touching the editable source? (P14, P11)

### Import
33. Can files/folders be dropped onto the app, with a visible dry-run summary/report? (P12)
34. Does import auto-detect format/schema, show what it chose, allow overriding it, and report the failing offset when nothing fits? (P12, P10)
35. Are extra, missing, unmapped and lossy fields listed with names before or after import, never silently dropped? (P11)
36. When duplicate sources conflict, does the UI show which source won and why, and let the user choose per item? (P13)
37. Does re-import match records by stable key, preserving unchanged records and not leaving stale duplicates? (P5, P11)
38. Are import defaults in project config (not per-user), with per-file overrides, backups and a change/warning log? (P12, P11)

### Export / build
39. Are export targets named, stored in committed project config, with per-target options and a clear id policy? (P5, P12)
40. Can you build one target or all targets with visible progress and a clear pass/fail summary? (P1, P16)
41. Does build validate first, block on errors, and allow an explicit documented override? (P10)
42. Do cross-format exports produce a readable loss report linked to every affected record/field? (P11)
43. Is output deterministic and round-trip verified, pinned to a target version, and available headlessly via the same code path as the app? (P11, P16)

### Validation / Problems
44. Do the same validation rules run live, on save, project-wide and in CI/CLI? (P10)
45. Does Problems group by severity/category, name the owner/target in plain language, and jump to the location? (P10, P17)
46. Are warnings/info (e.g. unreachable drops, unused records) separated from errors, and are safe quick fixes single undo steps? (P8, P10)
47. Do automated cleanups/fixes preview what will change and report anything they cannot fix? (P10, P11)

### Git / shell / version control
48. Is project data stored as canonical text, one record per file, with stable field order and line-level map diffs? (P5, P11)
49. Does the app offer semantic diffs, per-record history and blame, plus branch/stage/commit without hiding raw git? (P4, P17)
50. Are generated caches/local layout/session state kept out of the repository? (P12, P17)
51. Are merge conflicts detected in-app with guidance, and do lock-style files have a merge driver/resolution path? (P5, P13)
52. Do external changes (checkout/external editor) reload affected records without clobbering unsaved local edits? (P14)

### Keyboard, accessibility and polish
53. Does Tab order follow visual order, stay inside the active document, show a focus rectangle on every control (including reference fields), and does F6 cycle panes? (P17)
54. Are shortcuts discoverable in-app (help/cheat sheet, tooltips, context menus) and consistent across editors? (P17)
55. Can every primary workflow be completed without a mouse, with accessible names on inputs/grids/viewports? (P17)
56. Does switching documents/panels preserve each document's view, selection, active layer and undo history? (P14)
57. Are empty states, loading progress and errors plain-language, with raw paths/keys moved to tooltips/Advanced? (P2, P17)
