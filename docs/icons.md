# Application icon inventory

The application icon set lives in
[`crates/eostudio/src/icons.rs`](../crates/eostudio/src/icons.rs). Every icon is an original
16×16 character grid using one shared palette (`icons::palette`): a dark navy outline
(`#1e1e2a`, not pure black), a top-left highlight, bottom-right shadow pixels and a few fixed
accent colours (folder yellow, floppy blue, error red, warning yellow, map green, etc.).
There is no copied or third-party art. The disabled variant is generated from the same art the
Windows 2000 way (`icons::disabled_image` and bevel's widget disabled drawing): the art is
reduced to three grey tones that keep outlines and inner lines, with a white highlight copy one
pixel down and right; pure white drops out so the detail stays recognisable. `Icon::ALL` is both the image-list order and the source for the contact sheet.

Refinement passes: each icon is drawn inside a ~14×14 box with a 1 px transparent margin,
the same navy outline, a top-left highlight and bottom-right shadow. Delete is a bold red X,
Error/Info/Warning/Help are classic status discs/triangle, Options is a grey gear, Undo/Redo are
curved blue arrows, Build is a straight-handled hammer, Find is a plain magnifier, NPCs is a goat,
Spells is a magic wand, Quests is a rolled scroll, Shops is a striped-awning stall with a gold
coin, Inns is a bed, Skill Masters is a mortarboard cap, and Layers/Git/table icons use the
metaphors listed below.

## Shared image list and indexes

| Location | What it draws | Before | After |
|---|---|---|---|
| `art.rs` -> `icon::*` | Indices into the shared 16×16 `ImageList` used by menus/toolbars | 4 icons (Open, Save, Undo, Redo), drawn as primitives | All 63 icons are in the list at `Icon::index()`; `art::icon` exports every index; `art::images()` is `icons::image_list()` |
| `art.rs` -> `drop_arrow` | Drop-button arrow on pickers/ref fields | 12×12 polygon primitive | `Icon::DropArrow` from the shared set |
| `art.rs` -> `app_icon_*` | Application icon sizes for the caption (16), About (64), OS taskbar (256) and website (32/64) | One 32×32 PNG `assets/eostudio.png` | `assets/eostudio-{16,24,32,48,64,128,256}.png` and `eostudio.ico` (16, 24, 32, 48 and 256), drawn by `tools/app-icon.py` (the brush painting the crescent moon) |

The dedicated application icon is separate from the 16×16 toolbar/menu set below. Its Linux
desktop files are `assets/eostudio.desktop` (installed to
`share/applications/eostudio.desktop`) and the PNGs under
`share/icons/hicolor/<N>x<N>/apps/eostudio.png`; the window sets the app id / WM_CLASS
`eostudio` to match them (see `docs/release.md` for the Wayland icon note and copying them
to `~/.local/share`).

## 1. Toolbar and menus

| Icon | Usage | Before | After |
|---|---|---|---|
| New | File > New Project; `Icon::New` | Missing | New |
| Open | Main toolbar, File > Open | Primitive folder | Open |
| Save | Main toolbar, File > Save | Primitive floppy | Save |
| Save All | Available in the set (no separate menu command yet) | Missing | SaveAll |
| Undo / Redo | Main toolbar, Edit menu, dynamic captions | Primitive arrows | Undo, Redo |
| Cut / Copy / Paste / Delete | Edit menu, tile context menu; `Icon::Delete` is a red X | Missing (text only) | Cut, Copy, Paste, Delete |
| Select None | Edit menu | Missing | Select marquee |
| Find / Find Next / Find Previous | Edit menu | Missing (find panel itself used table icons) | Plain magnifier (empty lens) |
| Build | Build menu items | Missing | Hammer |
| Import / Export | Project menu submenus | Missing | Folder + arrow in/out |
| Git actions | Git menu (Commit, Pull, Push, Fetch, Switch Branch, New Branch, History, Initialize) | Missing | GitCommit (page + green check), GitPull (down arrow into box), GitPush (up arrow over box), GitFetch (down arrow + dashed box), GitSwitch (two curved arrows), GitBranch (branching line with nodes), GitHistory (clock), GitInit (folder + star) |
| Options | Tools > Options | Missing | Gear |
| Help / About | Help > About; help menu icon in the set | Missing | Help (blue ?), About (info) |
| View / zoom / grid | View menu Zoom In/Out/Actual Size, Iso Grid, Specs Layer | Missing | ZoomIn, ZoomOut, ZoomActual, Grid, Specs |

## 2. Map toolbar and map editor

| Icon | Usage | Before | After |
|---|---|---|---|
| Brush | Main toolbar tool radio, tile context menu | Monochrome `tools.rs` drawing (pencil-ish) | Pencil |
| Eraser | Main toolbar tool radio, tile context menu | Monochrome `tools.rs` drawing | Eraser block |
| Fill | Main toolbar tool radio, tile context menu | Monochrome `tools.rs` drawing | Paint bucket pouring |
| Eye Dropper | Main toolbar tool radio, tile context menu | Monochrome `tools.rs` drawing | Pipette |
| Select | Main toolbar tool radio, tile context menu | Monochrome arrow pointer | Dashed marquee |
| Brush shape | Main toolbar drop-down (presets + custom 5×5 shape dialog) | Text `Brush: 1×1` button and 5×5 `DropDownPanel` on the map row | Grid-with-centre-cell icon; menu presets + `Custom shape…` dialog |
| Grid | Main toolbar toggle, modal picker toggle, View menu | Text `Grid` button | Isometric grid diamond |
| Specs | Main toolbar toggle, modal picker toggle, View menu | Text `Specs` button | Tile diamond with gold centre |
| Animate | Main toolbar toggle, modal picker toggle | Text `Animate` button | Film frame with play triangle |
| Overlays | Main toolbar toggle, modal picker toggle | Text `Overlays` button | Stacked translucent diamond tiles |
| Zoom In / Zoom Out / 1:1 | Main toolbar, modal picker, View menu | Text `-`, `+`, `1:1` | Magnifier with bold `+`, bold `−`, bold `1` |
| Back / Forward | Main toolbar; modal picker history buttons | Text `<` and `>` | Green arrows |
| Clipboard scope | Removed: copy/cut/delete/paste always act on visible layers | Text `All layers` / `Active layer` toggle on the map row | Removed |

The map document's own toolbar row is removed; its tools, toggles, zoom and history live in
the main application toolbar after Open/Save/Undo/Redo, separated into groups, and are hidden
when the active document is not a map. The modal coordinate picker keeps its compact row of
icon controls.

## 3. Project tree, tables and panels

All generic table/tree icons are mapped by `table_icons::table_icon`:

| Section/table | Before (`table_icons.rs`) | After |
|---|---|---|
| Items | Sword | Items |
| NPCs | Person | NPCs (side-view goat) |
| Spells | Star/sparkle | Spells (magic wand, white tip, star) |
| Classes | Card/list | Shield with sword |
| Shops | Shop front | Shops (market stall, striped awning, gold coin) |
| Inns | House | Inns (bed: headboard, pillow, blanket) |
| Skill Masters | Medal/document | SkillMasters (mortarboard cap with tassel) |
| Drops | Drop record glyph | Drops (sack) |
| Talk | Speech bubble | Talk |
| Maps | Green map | Maps (folded map with path) |
| Quests | Quest page | Quests (rolled parchment scroll, text lines, red seal) |
| Graphics (`graphics`/`gfx`) | Picture frame | Graphics |
| Client Strings (`strings`) | **Missing** (used generic default) | Page with `Aa` and lines |
| Help Pages (`help`) | **Missing** (used generic default) | Book with `?` |
| Schemas (`schemas`) | **Missing** (used generic default) | Table grid with header row |
| Formulas | **Missing** (extra root used generic default) | Formulas (Σ page) |
| Unknown / empty | Default document | Default document |

These icons also flow through Find results (client text/help now use Strings/HelpPages),
Git changed-file rows (Client text/Schemas/Formulas groups now have their own icons), the
Entity List, palette stamp lists, reference fields, record editors, pickers and dialogs
(`site_icon`, `gfx_usage_icon`, `ref_field`, etc.).

## 4. Problems panel

| Icon | Before (`shell/problems.rs`) | After |
|---|---|---|
| Error | Hand-drawn red disc/X | Shared `Icon::Error` |
| Warning | Hand-drawn yellow triangle/! | Shared `Icon::Warning` |
| Info | Hand-drawn blue disc/i | Shared `Icon::Info` |

## 5. Layers, Git panel, dialogs, other

| Item | Before | After |
|---|---|---|
| Layer visibility (`map_edit/layers.rs`) | Manual 14×14 checkbox + pixel checkmark | Crisp eye / grey eye with red slash from the shared set |
| Git panel action buttons | Text-only buttons; rows used table icons | Branch/Pull/Push/Fetch/Commit buttons use shared icons; rows use shared table icons (Stage/Unstage/Refresh remain text-only) |
| Entity layer markers (warp/sign/spawn/item) | Rendered overlays in `eostudio-render`, not 16×16 app icons | Unchanged (owned by map render view; no icon art) |
| Coordinate picker / pickers / drop buttons | Table icons + 12×12 drop arrow | Shared table icons + 16×16 DropArrow |
| Dialog command buttons | Standard bevel buttons, no custom icons | Unchanged |
| Help page fallback glyph | 13×13 original page generated in `help_doc.rs` | Unchanged (game help document content, not a toolbar icon) |

## 6. Verification / contact sheet

`crates/eostudio/src/icons.rs` unit tests check every grid is 16×16, uses only the shared
palette, is distinct and has a distinct non-empty disabled variant. The app test
`fb2_icons_contact_sheet` renders every icon at 1× and 4×, normal and disabled, with names to
`target/review/fb3-icons-sheet.png`. Toolbar review shots are
`fb2-icons-toolbar-map.png` and `fb2-icons2-toolbar.png` (map tab active), and
`fb2-icons-toolbar-record.png` (record tab active).
