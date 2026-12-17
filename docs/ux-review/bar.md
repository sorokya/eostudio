# UX review: search and filter bars

Reviewed the search/filter boxes with empty text at 1024×768 and 1920×1080.

| Where | Defect | Severity | Action |
|---|---|---|---|
| Project tree filter | Empty box had no in-field hint; a grey caption line ("Filter records, maps and files") sat under it, looked makeshift and clipped, and took a row from the tree | rough | Added `Edit::placeholder` in bevel (bevel `fc92036`); the filter uses the cue banner "Filter", keeps the full tooltip, and the caption label is removed so the tree gets the space back |
| Graphics browser filter | Empty box only had a tooltip | rough | Placeholder "Filter" (tooltip kept) |
| Entity List filter | Empty box only had a tooltip | rough | Placeholder "Filter items…" (tooltip kept) |
| Palette / stamp lookup filters and reference record pickers | Empty filter box in every `PickList` popup had no cue | rough | `PickList::placeholder` in bevel; all app pickers use "Filter items…" |
| Go to popup (Ctrl+,) | Empty filter box had no cue | rough | Placeholder "Search the project" |
| Find results panel | Empty query box had no cue | rough | Placeholder "Search the project" |
| Client strings editor | Empty filter box only had a tooltip | rough | Placeholder "Filter items…" (tooltip kept) |
| Ground tile / smart graphic picker | Empty filter box only had a tooltip | rough | Placeholder "Filter items…" (tooltip kept) |
| Problems panel | No text filter exists (severity toggles only) | — | No change |

Regression tests check that placeholders are separate from `text()`, stay visible when focused and
empty, use GrayText, and that the Project tree caption is gone.
