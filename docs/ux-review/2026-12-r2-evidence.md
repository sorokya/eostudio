# UX review round 2: what was checked, and the visual findings

Companion to `2026-12-r2-plan.md`. The detailed findings, with file and line, are in
`2026-12-r2-shell.md`, `-records.md`, `-maps.md` and `-content.md`. Those four came from reading
code; "CONFIRMED" there means the code path was traced, not that it was reproduced. Line numbers
are for commit `d0b2c5b`.

## Reproduced with probe tests

| Finding | Observation |
|---|---|
| records 1 | HP typed as 77 then Ctrl+S: stored value stayed 100, status "Project saved", project not dirty |
| records 2 | F2 in a drops cell, Home, Delete: the row count went from 1 to 0 |
| maps 1 | Brush double-click on a warp: destination `halowdale (58,18)` became none (0,0), nothing opened |
| maps 4 | Ctrl+Z with the button down undid the previous paint; the live stroke stayed |
| maps 4 | Changing tool with the button down left the stroke live |
| content 1 | Ctrl+W ignored with focus in the Paint layers list; works from the paint canvas |
| records 9 | Of 302 NPCs, 188 have no drops record and 217 no talk record, so those tabs are missing |

## Checked by reading the code a second time

Shell: build replaces the live project, project undo survives a project switch, unsaved records
without a tab are reloaded, reload skips `gfx/`, saves are plain writes, merge commits have one
parent. Maps: the coordinate picker excludes the last row and column (stored width is the highest
coordinate, `crates/eostudio-core/src/validate.rs:1457-1463`), New Map stores tiles minus one while
Properties shows the raw value. Content: schema detail boxes rewrite their text, the client reads
dialog texts by line (`../eo-verity/client/game-0.3.29k/Stringunit.cpp:65-87`), quest undo is per
character, Schema tabs use the project undo, Paint zoom takes a full step per scroll event.

## Timing (optimised test profile)

| Action | Result |
|---|---|
| Open project | 386 ms |
| Open map tab | 75 ms |
| Map pan, per frame | 2.4 ms |
| Map hover | 2.0 ms |
| Map paint drag, per move | 4.6 ms |
| Typing in a quest or a record name, per key | about 20 ms, plus 6 to 7 ms of repaint |

## Visual findings (screenshots at 1024x768 and 1920x1080)

1. The item preview shows both scroll bars and hides a row of buttons, even at 1920.
2. Brush Shape cuts off Reset and Close (`map_doc.rs:2083-2084`: 204x232, buttons at height - 38).
3. Long formulas run off one line (`formula_doc.rs:117`, `word_wrap(false)`).
4. The quest graph hint shows "?" for the minus sign U+2212 (`quest_doc/mod.rs:734`).
5. The Project tree is about 130 px wide while a map is open, even at 1920.
6. Build and Manage Targets lists show about two of four targets; Git shows half a row at 1024.
7. "Clear Recent" overlaps its frame on the Start page, which is otherwise static.
8. The help strip on Drops and Talk is empty.
9. Inn map and coordinate rows are uneven.
10. Problems repeats a row for the same map.
11. NPC General and class pages are mostly empty at 1920.
12. "Refill time ... periods" is unclear, and Entity List text formats are inconsistent.
13. The Paint canvas is not centred.
14. "Used By" in the graphics library is one row tall.

## Reported by the owner

15. Paint treats every frame of a sheet as a layer (`gfx_paint_doc.rs`, `reload_paint_document`: one
    `PaintLayer` per resource of the entry) and "Composite" stacks all the poses. Layers are meant
    for drawing one frame: each frame needs its own canvas and layer stack, with a grid to choose
    the frame. The single-frame preview is good and stays. A resource that holds several frames
    (effects) must be split into its frames too.
