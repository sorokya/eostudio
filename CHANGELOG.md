# Changelog

The section of a version is copied onto its release page.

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
