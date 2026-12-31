# Changelog

The section of a version is copied onto its release page.

## 0.2.0 - 2026-12-31

You can now change everything about your server's data in the schema editor, including map layers and completely new kinds of records. Arenas have a page of their own. This version also fixes a security problem and two bugs that could damage or block a project, so please update.

### New

- **Map layers:** add picture layers, tile types and objects such as lights in the schema of Maps. They appear in the map editor at once and are stored in the map files.
- **New kinds of records:** add pets or anything else your server needs, with its own fields, icon and file.
- **Arenas:** see waiting tiles and arena tiles on the map and move them with the mouse. Import and build arenas for the original server, EOSERV and REOSERV.
- **REOSERV:** a new build target with the folders REOSERV expects.
- **File pickers:** opening, saving and choosing folders uses the picker of your system.
- **Import** looks through folders in the background, and you can cancel it. If you choose a folder that is far too big, it says so.
- **Command line:** every command has `--help`, wrong folders are explained, and capital letters in file names don't matter.

### Security

- A project from someone else could write files outside its own folder when you built it, or start a program named in its Git settings when you opened it. EO Studio now asks before it builds outside the project, never writes into Git folders, doesn't follow links that lead out of the project, and doesn't start such programs. Until you have updated, don't open or build projects from people you don't trust.
- Import now takes only the files that EO Studio can read. Before, `eostudio-cli` also copied everything else in the folder into the project, including account databases, settings with passwords and `.git`. If you imported a server with version 0.1.0 of the command line program, look into the `passthrough` folder of your project before you share it. **Problems** shows if there is something in it.

### Fixed

- Importing into an existing project with **Replace** could give maps, items and NPCs with equal names each other's contents. Records are now matched by their number.
- After adding a field to items, NPCs, spells or classes of an imported project, the project could no longer be built. Projects that already have this problem build again.
- On Linux with Wayland, a dialog could disappear behind the main window, and the program seemed frozen. Dialogs now stay in front.
- Dropdowns could not be changed with the mouse while an animation played, for example the target of an effect preview.
- Line numbers in the quest editor could be one line off for a moment while scrolling with the keyboard.
- New Project suggests your Documents folder.
- Frame names and previews of equipment, NPCs and effects now match the game, and frames the game never draws are marked.
- Tooltips and previews in lists appear next to the mouse pointer.
- Lines of other panels no longer cross the project tree when it slides out.
- Colors are shown as plain squares next to their codes.
- "Spell Effects" are now called "Effects", because the game uses them for more than spells.

### Good to know

- Projects made with 0.1.0 open as before. Builds no longer contain files that EO Studio doesn't edit, such as sounds. Copy a client build over a complete client.
- EOSERV's `.ini` files are written anew when you build. Your data stays the same, but comments you wrote in the imported files are not kept.
- Clients and servers read changed data files only if their own code knows the changes.

## 0.1.0 - 2026-12-30

This is the first release of EO Studio, an editor for Endless Online worlds. Maps, items, NPCs, shops, quests, graphics and game windows are all in one project, and they know about each other.

- **Maps:** paint every layer the client draws, follow warps from map to map, and see spawns, signs and blocked tiles where they are.
- **Items, NPCs, spells and shops:** pick everything by name and picture, edit lists like a spreadsheet, and change many records at once.
- **Quests:** write the original quest language or EO+ with completion and error marks, or look at a quest as a graph.
- **Graphics:** paint in the client's graphics with layers for each frame, and see the result on a real map while you draw.
- **Interface:** edit the game's own windows, build new ones, try them out with the mouse, and export them as JSON or XML with PNG parts for any client.
- **Git:** projects are plain text files and PNGs. Commit, compare and merge inside the program; map changes are shown on the map.
- **Import and build:** original server and client files, EOSERV and Deep. A command line version, `eostudio-cli`, is a separate download.
- **Themes:** Classic, XP and Vista, each with a dark color scheme.

### Good to know

- EO Studio comes without game files. Import your own server or client folder.
- Keep a copy of the files you import, or put your project in Git. This is a first release.
- The Windows and macOS versions pass the automated tests but have had little hands-on use. Please report what looks wrong on the [issues page](https://github.com/sorokya/eostudio/issues).
- The programs are not signed, so Windows and macOS may warn you the first time. The [download page](https://sorokya.github.io/eostudio/#get) says what to do.
