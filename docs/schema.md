# Record schemas

This is the complete reference. To add a field or an item type step by step, see
[Your own fields](custom-fields.md).

Each project carries `schema/<table>.toml` for every record-based data file
([DESIGN.md](../DESIGN.md) §4.8). A schema has two parts:

- **Fields** describe what a record holds: value type and bounds, roles,
  references, editor hints and default. Fields are the canonical model; record
  TOML files store them by name, in schema order.
- **Layouts** describe how those fields are encoded in one or more binary file
  formats (`vanilla`, `deep`, ...). A field absent from a layout is a loss when
  exporting to that format.

The files that the built-in layouts describe are listed in [File formats](file-formats.md).

A project's schema copy is authoritative and versioned in git. Schemas are
parsed and validated by `eostudio_core::schema::Schema::parse(file, source,
known_tables)`, which returns every error with the file name, TOML line and
column (when available from a span) and a field/layout path. Parsed fields and
layout items retain their source byte range in `span`.

Schema change commands (`eostudio_core::schema_edit::SchemaCommand`) mutate a
candidate schema, serialize it with the canonical writer, and re-parse it so
validation errors carry the same file/line positions. The canonical writer is
deterministic and drops TOML `#` comments; editing a project's schema file
therefore rewrites it canonically without comments (the citation comments in
the built-in presets are the reference copy). Schema commands are wrapped in `edit::Command::Schema` and share the
project undo stack with record/map commands.

The schema editor edits every documented schema part: top-level `description`,
`label`, `singular` and `icon`, field
types/bounds/roles/refs/applies/cases/defaults (scalar, list and struct
defaults as TOML text), `reserved`, hints (`label`, `group`, `tab`, `help`,
`order`, `unit`, `short_label`, `columns`, `labels`, `tooltip`, `widget`),
groups, enums with flags and attributes, layout encodings and item bindings,
layout file settings (`file`, `split`, `builds`) and layout headers (magic and
header items). The map schema adds a **Layers** page after Fields for picture
layers, tile types and object layers; see
[Editing maps in the Schema editor](#editing-maps-in-the-schema-editor).

## File structure

A schema file is TOML with these top-level keys:

| Key | Meaning |
|---|---|
| `table` | Table name, e.g. `"shops"`. Required. |
| `description` | Optional free-form description. |
| `label` | Optional plural display name, e.g. `"Pets"`. Built-in tables may set it too; the project tree, dialogs, Find and documents use it instead of the built-in name. |
| `singular` | Optional singular display name, e.g. `"Pet"`, used by New and Add commands and in messages. |
| `icon` | Optional app icon name from `eostudio_core::schema::ICON_NAMES` (for example `"npcs"` or `"items"`), shown in the project tree, pickers and Find. |
| `attach_to` | Optional owning table name. Records are stored inside the owning table's records, e.g. drops attached to `npcs`. |
| `owner_field` | Field in this attached schema holding the owning record's numeric id (e.g. `npc_id`). Required when `attach_to` is set unless a field has the `owner` role. Must be an `int` field. |
| `[enums.<Name>]` | Enum definition: variant name to integer value, e.g. `Shop = 6`. |
| `[enum_flags.<Name>]` | Optional named value flags on an enum: flag name to list of variant labels, e.g. `combat = ["Passive", "Aggressive", "Reserved3"]`. See below. |
| `[enum_attrs.<Name>.<Variant>]` | Optional per-value attributes on an enum variant: attribute name to string, integer or string-list value, e.g. `[enum_attrs.ItemType.Armor]` `equip_slot = "armor"`. See below. |
| `[[fields]]` | Ordered array of field tables. |
| `[groups.<Name>]` | Optional section-level `help` and `applies` condition, keyed by the `group` editor hint. Quote names with spaces (`[groups."Alternate spawn"]`). |
| `[layouts.<format>]` | One layout per binary format name. |

`attach_to` and every `ref` target are checked against the `known_tables`
list passed to `Schema::parse`. Attached schemas (`attach_to` set) may also
write conditions on fields of their owning schema, such as an NPC's `type`:
`Schema::parse_with_owner` validates those against the owner schema, and the
project loader parses the owner before the attached schema.

## Client string tables

`schema/strings.toml` is a schema in the same family: it declares the client's
EDF text files instead of a binary record table. Both built-in presets ship
the same definitions (the 0.0.28 and 0.3.29K EDF numbering matches eo-verity
`client/game/Datafile.h:4-19`).

```toml
table = "strings"

[[string_tables]]
file = "dat001"
title = "Credits"
encoding = "plain"        # plain | line_scramble_N | whole_file_scramble_N
layout = "lines"          # lines | list | derived

[[string_tables]]
file = "dat002"
title = "Credits Check"
encoding = "plain"
layout = "derived"
derived = "credits_check"
source = "dat001"

[[string_tables]]
file = "dat003"
title = "Word Filter"
encoding = "whole_file_scramble_26"
layout = "list"
delimiter = ":"

[[string_tables]]
file = "dat004"
title = "Song Names"
encoding = "line_scramble_7"
layout = "lines"
indexed = true            # optional: client looks entries up by line number

[[string_groups]]
id = "dialog"
title = "Dialog Texts"
layout = "pairs"          # lines (default) | pairs
indexed = true

[[string_groups.columns]]
language = "English"
file = "dat005"
```

- Every **table** has its EDF file stem, a display title, its scrambling
  encoding and a layout. `lines` is one logical entry per line. `list` is one
  line holding words each terminated by `delimiter`; the editor presents one
  row per word, allows add/remove/move/sort, and writes the words back with
  the delimiter after each word ([`eo-verity/client/game/Packetcontrols.cpp:52-79`](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/client/game/Packetcontrols.cpp#L52-L79)).
  `derived` is a read-only generated file: `credits_check` builds
  `DAT001.ID{size*3013-11:145:aeo_count:size*21}` from the encoded credits
  table ([`eo-verity/client/game/Ctrl_credits.cpp:141-214`](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/client/game/Ctrl_credits.cpp#L141-L214)) and is what
  client export writes for `dat002.edf`. `indexed = true` on a `lines` table
  marks rows the client looks up by line number: song names use
  `Strings[song_id - 1]` ([`eo-verity/client/game-0.3.29k/Stringunit.cpp:119`](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/client/game-0.3.29k/Stringunit.cpp#L119)),
  so the studio keeps every row at its position and offers only "Add at End"
  and "Clear" (a cleared row stays as an empty line). The Credits table is
  scrolled in order (`Animationprotector.cpp:293-306`) and the word filter is
  a token list, so they keep insert, move and remove.
- A **group** declares a multilingual document: its title, optional `layout`
  (`lines` by default, or `pairs`), `indexed` and ordered columns, each naming
  a language and an EDF file. The studio shows one row per string id and one
  column per language; a cell edit writes the target language's
  `client/strings/<file>.toml`, and a missing entry shows empty. A `pairs`
  group reads two lines per row and language, shown as Title and Message
  columns: the 0.3.29K client reads dialog `id` as title line `2*id-2` and
  message line `2*id-1` ([`eo-verity/client/game-0.3.29k/Stringunit.cpp:80-83`](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/client/game-0.3.29k/Stringunit.cpp#L80-L83)),
  and UI text `id` as line `id - 1` (`Stringunit.cpp:101`). Both preset groups
  set `indexed = true` (`indexed` defaults to false for both layouts), so rows
  keep their line positions: "Add at End" appends a blank row to every language file and
  "Clear" empties every language cell of the selected row in one undo step,
  leaving an empty line that exports and round-trips. Non-indexed groups would
  allow insert, move and remove across every language file in one undo step.
  The detail pane below the grid shows and edits the full selected cell.
  Grouped files have no individual tree rows; the group document is keyed by
  its first column's file.
- Table and group titles, languages, files, encodings and layouts all come
  from this schema; the app has no built-in language or EDF-file table.

## Enum flags

Named flags group enum values so schema conditions and code rules can refer to
a concept instead of repeating labels:

```toml
[enums.NpcType]
Friendly = 0
Passive = 1
Aggressive = 2
Reserved3 = 3
Reserved4 = 4
Reserved5 = 5
Shop = 6

[enum_flags.NpcType]
combat = ["Passive", "Aggressive", "Reserved3", "Reserved4", "Reserved5"]
```

- A flag table must name an enum defined in `[enums]` in the same schema
  (`unknown_enum` otherwise; an attached schema's conditions resolve flags on
  the owning schema's enum).
- Every label in a flag must be a variant of that enum
  (`enum_flag_unknown_value`).
- Flags live on `EnumDef::flags` (`flag(name)` returns its labels,
  `has_flag(label, flag)` tests membership). `Schema::enum_has_flag(enum,
  label, flag)` and `Schema::field_has_flag(field, record, flag)` read them
  from code; `Project::npc_is_fightable(record)` checks an NPC's `combat` flag.
- Per-value enum attributes (`[enum_attrs.<Enum>.<Variant>]`
  tables) join the same `EnumDef` as a second map keyed by variant label. The
  top-level split keeps flags (one named set of labels) separate from
  attributes (per-value key/value hints) while both merge into one enum
  definition during parsing and write back separately in canonical TOML.

## Enum attributes

Enum attributes attach behaviour and editor hints to individual enum values:

```toml
[enums.ItemType]
Weapon = 10
Shield = 11
Armor = 12

[enum_flags.ItemType]
equippable = ["Weapon", "Shield", "Armor"]

[enum_attrs.ItemType.Armor]
equip_slot = "armor"
paperdoll = "armor"
doll_field = "spec1"
gender_field = "spec2"
previews = ["inventory", "ground", "equipment"]
```

- Each `[enum_attrs.<Enum>.<Variant>]` table must name an enum defined in
  `[enums]` (`unknown_enum`) and a variant of that enum
  (`enum_attr_unknown_value`). Unknown enum/label and wrong value type errors
  carry the TOML span (line and column) and path.
- Values are strings, integers, or lists of strings. The app understands this
  fixed vocabulary:
  - `equip_slot`: the equipment slot (`weapon`, `shield`, `armor`,
    `hat`, `boots`, `gloves`, `accessory`, `belt`, `necklace`, `ring`,
    `armlet`, `bracer`).
  - `paperdoll`: the gendered gfx library pair holding the worn graphic
    (`armor`, `weapon`, `shield`, `hat`, `boots`); absent means the type draws
    no worn graphic.
  - `doll_field`: the field holding the worn graphic id (vanilla `spec1`).
  - `gender_field`: the field holding gender `0` = female, `1` = male
    (vanilla `Armor`: `spec2`); absent means the picker shows the male and
    female libraries side by side.
  - `previews`: the item editor panes to show (`inventory`, `ground`,
    `equipment`); absent defaults to inventory and ground, plus equipment when
    the type has a `paperdoll`.
  - `icon`: a resource reference `gfxNNN:resource` for icon lists (the map
    schema's `TileSpec` enum uses the editor's synthetic marker library
    `gfx000` at resource `200 + stored spec value`).
- Unknown attribute names are kept in `EnumDef::attrs` and written back by
  `Schema::to_toml()`, so they survive round trips, and produce a non-fatal
  `SchemaWarning` (shown in project load notes) rather than an error.
- `EnumDef::attr(label, name)`, `Schema::enum_attr(enum, label, attr)` and
  `Schema::field_enum_attr(field, record, attr)` read them from code.
  `Project::item_equip_slot(record)`, `Project::item_paperdoll(record)`,
  `Project::item_gender(record)` and `Project::item_previews(record)` apply
  the item type's attributes to a record, so renaming an item type or adding
  a new one needs only schema data.

## Fields

Each `[[fields]]` table has:

| Key | Meaning |
|---|---|
| `name` | Field name, unique within its scope (top-level fields or nested struct fields). Required. |
| `type` | `"int"`, `"string"`, `"bool"`, `"enum"`, `"list"` or `"struct"`. Required. |
| `min`, `max` | Required for `int`: inclusive bounds. |
| `max_length` | Required for `string`: maximum encoded byte length. |
| `enum` | Required for `enum`: name of a `[enums.<Name>]` definition. |
| `min_items`, `max_items` | Required for `list`: inclusive element-count bounds (`min_items <= max_items`). A fixed-count array layout must match them exactly; a length-driven array layout checks its length encoding against `max_items`. |
| `of` | Required for `list`: an inline field type table (same type keys, without a name or metadata), e.g. `{ type = "int", min = 0, max = 252 }` or `{ type = "struct", fields = [...] }`. A primitive element may add `ref = "<table>"` (for example `{ type = "int", min = 0, max = 64008, ref = "spells" }`) so list elements are references: they use record pickers, link to record keys on import and are indexed like other references. |
| `fields` | Required for `struct`: array of nested field tables (full field syntax, including names, roles, refs and hints). |
| `reserved` | `true` hides the field in the editor and preserves it across round trips (unknown/private bytes and fixed constant bytes). Default `false`. |
| `roles` | Optional list of roles connecting the field to app features. |
| `ref` | Optional reference target: `"<table>"` or polymorphic `{ by = "<field>", map = { "<EnumValue>" = "<table>", ... } }`. |
| `label`, `group`, `tab`, `help`, `order`, `unit` | Optional editor hints (label, group, editor page, help text, display order, unit). `tab` names the editor page; `group` names the titled section (group box) inside that page, and fields in a page's small sections flow into two columns where width allows. The special `tab = "Header"` pins a field in the header strip beside the preview. Fields are shown in `order` order within their section. On a list field, `help` is shown as the explanation above the grid and as the empty-state description; `tab` names the list's own page. Help text explains the field's in-game behaviour and never cites source files or line numbers; citations belong in TOML `#` comments. |
| `widget` | Optional editor widget override. `"checkbox"` draws an `int` field as a checkbox: any non-zero value is checked, and toggling writes 1 (on) or 0 (off) only then, so other stored values survive until toggled. `"choice"` draws an `int` field as a drop-down over `labels`; label index equals the stored value, and a value above the last label index shows the last label plus a note and is preserved until the user picks another value. `"master_detail"` on a list-of-structs field draws a table of chosen columns on the left and a generated form for the selected row on the right: see [Master-detail lists](#master-detail-lists). |
| `labels` | Optional labels for an `int` field with `widget = "choice"`, e.g. `["None", "Boss", "Boss (second rank icon)"]`. |
| `short_label` | Optional short caption for a table column (for example `Lvl`); falls back to `label`. |
| `columns` | Optional names of the struct fields shown as table columns in a `widget = "master_detail"` list, in order. Empty shows every visible struct field. |
| `applies` | Optional condition `{ field = "<field>", values = [...] }` or `{ field = "<field>", flag = "<flag>" }`; when it does not match the record, the field is disabled in the editor and its value is kept. A field without `applies` is used by every record. |
| `cases` | Optional array of `[[fields.cases]]` presentation overrides; the first matching case wins. See below. |
| `tooltip` | Optional `true` to include the field in generated record tree tooltips when it applies to the record (`Field::applies_to`). The tooltip uses the resolved case label, unit and enum label; `tooltip = true` on a `coord_map` field prints the whole triple as `Map name (x,y)`. Fields without the hint are omitted from tooltips. |
| `default` | Optional default value, validated against the field type/bounds/enum. |

### Type-aware fields, cases and group hints

Fields and whole `group` sections can be limited to some record types, and a
field's editor presentation can change with another field's value:

```toml
[[fields]]
name = "spec1"
applies = { field = "type", values = ["Teleport", "Weapon", "Armor"] }
label = "Special value"
help = "Type-dependent value; the selected item type decides what it means."
[[fields.cases]]
when = { field = "type", values = ["Teleport"] }
label = "Map"
ref = "maps"
help = "Map the scroll teleports to."
unit = "tiles"
widget = "choice"
labels = ["Protected", "Unprotected"]

[groups.Stats]
help = "Bonus stat points every character of this class has, on top of the points they spend."
applies = { field = "type", values = ["Passive", "Aggressive"] }
```

- A condition tests either `values` or `flag`, never both. `values` are enum
  labels of the condition field, or integers when the condition field is an
  `int`. A condition field must exist in the same field scope (top-level
  conditions may also name a top-level field of the owning schema of an
  attached table), must be an enum or int, enum labels must be values of its
  enum, and integer values must lie inside the field's bounds.
- `flag = "<name>"` tests whether the condition field's enum value is a member
  of that flag. The condition field must be an `enum` (`condition_flag_not_enum`)
  and the enum must define the flag (`condition_flag_unknown`). The flag's
  member labels are resolved through the condition field's enum (or the owning
  schema's enum for attached tables) when parsing, so `Condition::matches` works
  the same way as for `values`; `Condition::flag` keeps the flag name for
  canonical writing. Flag conditions work in field `applies`, `[[fields.cases]]
  when` and `[groups.*] applies`. For example:
  `applies = { field = "type", flag = "combat" }`.
- A field whose `applies` condition does not match is disabled (greyed) and
  keeps its value. A section whose fields are all disabled collapses to one
  line, `Not used by <type label> records`. A tab whose fields are all
  disabled is disabled, with that text in its tooltip.
- Cases change only presentation and validation: `label`, `help`, `unit`,
  `ref`, `widget`, `labels`, `role`/`roles`, and for an `int` field `min`/`max`
  set on the matching case replace the field's values; anything not set is
  inherited. Cases never change the stored value or its encoding. Case
  `min`/`max` must lie within the field's encoding capacity and resolve to a
  non-empty range (`invalid_case_bounds` otherwise); `FieldPresentation`
  exposes the resolved `min`/`max` (`int_bounds()`) and validation uses them
  for `value-out-of-range`. When a case sets `widget = "choice"`, the choice
  widget is used instead of any reference picker.
- `role = "coord_map"` sets one role (the `role` spelling) or
  `roles = ["coord_map", "ref"]` sets several (the `roles` spelling) as the
  resolved roles for a matching case. Both spellings are accepted; canonical
  TOML writes `role` for one role and `roles` for several. The model exposes
  `Field::roles_for(record)` and `FieldPresentation::roles`, which resolve to
  the matching case's roles or the field's base roles. A case setting
  `role = "coord_map"` on `spec1` is how the vanilla presets mark the
  Teleport destination's map field while leaving the same field's wearable
  meaning (`doll_graphic`) intact.
- `[groups.<Name>]` supplies inline section `help`, an optional `applies`
  condition, and for a `widget = "master_detail"` list in that group the
  `detail_label` (detail form title; falls back to the list field `label`) and
  `detail_help` (inline help above the detail form; falls back to the list
  field `help`). `Schema::group(name)` returns its `GroupHints`.
- Helpers on the parsed model: `Condition::matches(&value)` tells whether a
  record value matches a condition; `Field::applies_to(&record)` evaluates the
  field's `applies`; `Field::presentation_for(&record)` returns the resolved
  `FieldPresentation` (label, help, unit, reference, widget, labels, roles);
  `GroupHints::applies_to(&record)` evaluates a section condition.
- Attached schemas (`drops`, `talk`) evaluate conditions against the owning
  record when the editor passes it; for example `drops` is limited to the NPC
  types that can be fought while `talk` applies to every NPC.
- The existing polymorphic `ref = { by = "<field>", map = { ... } }` keeps
  working and can be combined with cases: `npcs.behavior_id` keeps its
  polymorphic reference for record resolution and validation, while its cases
  present the per-type picker and the kill-steal choice for Passive and
  Aggressive NPCs.

Counts and byte lengths are **not** record fields: they are layout-only `length`
items derived from the list/string they describe, so they can never disagree
with the record after an edit.

### Roles

The known role set lives in `eostudio_core::schema::ROLE_NAMES`:

- `name` — the record's display name.
- `graphic` or `graphic:<file>` — a graphic id and, optionally, its EGF file
  (for example `graphic:gfx023`).
- `ref` — marks a reference field (the target table is in `ref`).
- `npc_type`, `behavior_id`, `item_type`, `equip_slot`.
- `doll_graphic` — the equipment doll graphic used to draw an equipped item
  on an actor (EIF `spec_value`, EO Studio `spec1`; `docs/rendering/actors.md`
  §0.2, `K/Itemvalues.cpp:181`). It is distinct from `graphic` (the record
  icon/ground graphic).
- `owner` — the field holding an attached record's owning id.
- `drop_rate` — a drop chance in 1/64000 units, used by validation to sum an
  NPC's drop rates against the 64000 roll.
- `talk_rate` — an NPC talk-line chance percentage (0–100), shown with a live
  percentage hint.
- `amount` — the quantity column of a list-of-structs row, used by nested-list
  summary cells.
- `min_level`, `max_level`, `trade_list`, `buy_price`, `sell_price`,
  `max_amount`, `craft_list`, `ingredient_list`, `price`, `skill_list`,
  `level_requirement`, `skill_requirements`, `min_amount` — shop, skill-master
  and drop field roles used by the EOSERV/Deep mappings.
- `sleep_cost`, `alternate_spawn_level`, `question_list`, `question`,
  `answer` — inn fields used by the EOSERV/Deep mappings.
- `talk_messages`, `talk_message` — NPC ambient talk lines.
- `map_width`, `map_height` — map header fields for the stored width and height;
  the Map Properties dock pairs them into the Size editor.
- `map_music` — the map header struct holding the music track id (int subfield)
  and music control (enum subfield); the dock shows a named track picker.
- `stat_group` — a class's combat stat group selector.
- `id` — the field holds the record's own numeric id (shop, skill master and inn
  behaviour ids). At most one per table, must be an `int`, and is not allowed in
  attached tables. Such a field is omitted from record TOML; the id lock supplies
  it on export and the importer seeds the lock from it.
- `coord_map` or `coord_map:<group>`, `coord_x` or `coord_x:<group>`,
  `coord_y` or `coord_y:<group>` — a map/x/y coordinate triple. The optional
  group name lets one record carry several triples (the vanilla `inns` preset
  uses `spawn`, `sleep` and `alternate_spawn`; the Teleport case on item
  `spec1`/`spec2`/`spec3` is the unnamed triple). `Schema::coord_triples(record)`
  returns the resolved `CoordTriple { group, map, x, y }` entries for a record,
  using case roles when present. Validation warns (`coord-off-map`) when a
  triple's x/y lies outside the referenced map's bounds, and record tooltips
  show a `coord_map` field marked for tooltips as `Map name (x,y)`.
- `stats.str`, `stats.intl`, `stats.wis`, `stats.agi`, `stats.con`,
  `stats.cha` — a character stat field. The item/class combat evaluation reads
  these six stats through their roles and ignores extra schema fields; skill
  master stat-requirement rows also carry these roles for the compact
  `Requires` summary column.

Any other role string is an `unknown_role` validation error. Roles in a
matching case replace the base roles for that record; `roles` on a case field
is validated with the same role vocabulary and reports `unknown_role` at
`fields.<name>.cases[i].role` or `...roles[j]`.

### Editor pages, sections and lists

The record editor groups scalar fields into pages using `tab` (falling back to
`General`); `group` names the titled group box (section) inside that page.
`tab = "Header"` puts a field in the header strip beside the preview instead of
a page. Pages only split into tabs when there is a list to isolate or a page
would clearly exceed a screen: items are `General` (with General, Requirements
and Equipment sections) and `Stats`; NPCs are `General`, `Combat`, `Drops` and
`Talk`; spells are `General` (with the effect sections) and `Combat`; shops are
`General` (with Requirements), `Trades` and `Crafts`; classes and inns are a
single untabbed page with sections (inns: Spawn, Sleep, Alternate spawn and
Questions), and skill masters use a master-detail page. Small sections flow in
two columns where width allows. A page's empty-state description uses the
schema `description`; a list page uses the list field's `help`. Attached tables
(`drops`, `talk`) appear as their own tabs after the owning table's pages. The
`Used by` list is a collapsible section at the bottom of every page (its
caption carries the reference count), never a tab.

A list with `min_items == max_items` (for example shop craft `ingredients`,
four slots) is fixed-size: the editor shows no Add/Remove/Up/Down buttons and
empty slots read `(empty slot)`.

### Master-detail lists

A list-of-structs field with `widget = "master_detail"` uses the generic
master-detail presentation instead of a plain row grid:

```toml
[groups.Skills]
help = "Spells this trainer teaches; each row sets its own price and requirements."
detail_label = "Skill requirements"
detail_help = "What a character needs before this master will teach the selected skill."

[[fields]]
name = "skills"
type = "list"
label = "Skills"
widget = "master_detail"
columns = ["skill_id", "level_requirement", "class_requirement", "price"]
# ...
```

- The left group is titled with the list field's `label` and shows the table of
  chosen `columns` (each a struct field name; a field's `short_label` overrides
  its caption). Reference columns show the target icon and name and support the
  normal in-cell reference picking (double-click, F2, Alt+Down, typing or the
  drop button). Add/Remove/Up/Down are shown unless the list has fixed bounds.
- The right group title comes from the list field's `[groups.<group>]`
  `detail_label` (falling back to the field `label`) and its help strip from
  `detail_help`/`help`. The detail form is generated from the schema with the
  normal field widgets (spin boxes with encoding ranges, text with max length,
  choice/checkbox widgets, reference pickers, unit labels, help strip,
  `applies`/`cases`). It shows every visible non-reserved struct field except
  the first table column (the row's identity, already shown in the table).
- Computed columns are appended generically: `Requires` with a short non-zero
  `stats.*` summary when the struct has stat-role fields, and `Req.` counting
  non-zero slots when the struct has a fixed-count list of primitive references.
- A fixed-count list (`min_items == max_items`) of primitive references inside
  the struct (for example four `ref = "spells"` slots) is edited through a
  compact `Label… (N)` button that opens the generic slot modal; OK applies all
  slots as one undoable composite edit.
- Nothing in the presentation is specific to a table or field name: a shop's
  `trades` list can use the same hint and gets the same table, detail form,
  extra-field widgets and undo behaviour.

### References

A static reference is `ref = "items"`. A polymorphic reference names the enum
field that decides the target, for example
`ref = { by = "type", map = { Shop = "shops", Inn = "inns" } }`. Validation
requires the `by` field to exist in the same scope and be an `enum`, every map
key to be a value of that enum, every target table to be known, and static
targets to be known.

## Layouts

A `[layouts.<format>]` table describes one file format for the table's records.
The built-in tables keep their historical file names, split sizes and builds
when the file keys below are absent, so projects made with release 0.1.0 open
unchanged. A custom record type sets its own file:

```toml
table = "pets"
label = "Pets"
singular = "Pet"
icon = "npcs"

[[fields]]
name = "name"
type = "string"
max_length = 32
roles = ["name"]

[layouts.vanilla]
file = "pub/dpt001.epf"
split = 900
builds = ["server", "client", "eoserv", "deep"]

[layouts.vanilla.header]
magic = "EPT"
```

- `file` — optional project-relative data file path, e.g. `"pub/dpt001.epf"`.
  It must be a safe relative path: no `..` parts, no absolute or drive paths
  and no Windows device names (`CON`, `NUL`, `COM1`, ...). It may not clash
  with another table's file or split part, with `maps/` or `quests/` files, or
  with any built-in data file. Table names may not clash with project folders
  (`schema`, `quests`, `gfx`, `client`, `passthrough`, ...).
- `split` — optional positive number of records per file. When set, a new
  numbered part starts after that many records (`pub/dpt001.epf`,
  `pub/dpt002.epf`, ...). Missing means one file. The Vanilla and client
  builds split tables; EOSERV and Deep always write one file per table.
- `builds` — optional list of builds that contain this file:
  `"server"`, `"client"`, `"eoserv"` and/or `"deep"`. When omitted, a built-in
  table keeps its known builds; a custom file belongs to all four builds (a
  `deep` layout belongs to the Deep build). A custom table with no file for a
  build is named in that build's loss report.
- `eof` — optional boolean (default `false`). When true, import treats the
  final record named `eof` as an export artifact and export appends one. Only
  the built-in `items`, `npcs`, `spells` and `classes` Vanilla layouts use it
  by default; other built-in tables and the Deep `serv_*.epf` files do not.
- `header` — optional file header table:
  - `magic` — literal magic bytes as a string (`"EIF"`, `"ESF"`, ...).
  - `items` — ordered array of header items:
    `{ name = "optional", role = "checksum" | "record_count" | "version", encoding = "char" | "short" | "three" | "int" | "byte" }`.
    Checksum items carry the pub signature; a `record_count`
    item supplies the number of records, and if there is no `record_count`
    item records are read until end of file. A pub header may have only
    `magic` (for example eo-protocol's `ShopFile` has `ESF` then records).
- `items` — ordered array of encoding items for one record body.

Both numbering schemes work for custom tables: positional tables number
records by their position in the file, while a table with a field carrying the
`id` role stores the number in each record. Attached tables (`attach_to`) may
have their own file too; its records are flattened with the owner id on export
and attached back to their owner records on import.

### Encoding items

Every item in `items` has `encoding`. Ordinary items bind to a field with
`field = "<field name>"` (which may be a normal or `reserved` field); a
layout-only **length item** uses `length = "<name>"` instead and is never part
of a record. An item with no `field` and a scalar or `fixed_string` encoding
is a **reserved/raw item**: it occupies bytes in the record without a
canonical field (decoding skips the bytes; encoding writes zero values, or the
`pad` byte for `fixed_string`).

| Item / `encoding` | Meaning / extra keys |
|---|---|
| `length` (layout-only item) | `{ length = "<name>", encoding = "char" | "short" | "three" | "int" }`. Defines a scoped length/count value. It is not stored in records; the decoder keeps it in the per-record scope and the encoder computes it from its consumer. |
| `char`, `short`, `three`, `int` | EO-encoded numbers (1/2/3/4 bytes via eolib's `EoReader`/`EoWriter`). |
| `byte` | Raw unencoded byte. |
| `scale` (item option) | Optional on a scalar integer encoding bound to an `int` field: `scale = { numerator = <n>, denominator = <d> }` with positive `n` and `d`. The canonical value is stored as `round(value * n / d)` and decoded as `floor(stored * d / n)`. Used by Deep `serv_drops.epf`, whose rate is stored in 1/10000 units while the canonical drop rate is in 1/64000: `{ numerator = 5, denominator = 32 }`. |
| `string` | Variable-length string. Takes either `prefix = "char" | "short"` (length immediately before the bytes) or `length = "<length name>"` (references an earlier length item in the same scope). |
| `fixed_string` | Fixed-width string; `length = <n>` is required, `pad = <byte>` is optional (default 0). |
| `array` | `count = <n>` (fixed) or `count = "<length name>"` (references an earlier length item in the same scope), and `items = [...]` for one element. For a struct element, the nested items bind directly to the struct's subfields (or a single unbound `struct` item may be used); for a primitive element there is exactly one unbound element item. A fixed-count array may add `pad_missing = true`: the field's list bounds may then span fewer than `count` elements (with `count` inside `min_items..=max_items`); the decoder still reads all `count` elements and the encoder pads a shorter list with default element values. Used by the vanilla inn questions array (always three fixed pairs) while the Deep layout has a variable count. |
| `struct` | Binds to a `struct` field; `items = [...]` bind to its subfields. |

Length items are scoped to the item list they appear in (top-level record items,
struct items, or array element items). Within that scope, a length item must
appear before its reference, be referenced exactly once, and its encoding must
hold the consumer's bound: a `string`'s `max_length` or a list field's
`max_items`. An unused length item, an undefined or later reference, a length
item with two consumers, and a length encoding too small are all validation
errors.

For example, eo-protocol's `EsfRecord` starts with two grouped length chars
before the name and chant bodies, expressed directly as
`{ length = "name_length", encoding = "char" }`,
`{ length = "chant_length", encoding = "char" }`,
`{ field = "name", encoding = "string", length = "name_length" }`,
`{ field = "chant", encoding = "string", length = "chant_length" }`,
then the remaining fields. No special record-leading string case is needed.

EO number limits (`char` 0–252, `short` 0–64008, `three` 0–16194276,
`int` 0–4097152080) come from eolib 3.4.0 `src/data/mod.rs:3-12` and
`eo-protocol/docs/encoding.md`: `CHAR_MAX = 253` and the largest valid value
is `TYPE_MAX - 1`. A raw `byte` is 0–255. A string length prefix uses the
same EO limits (`char` up to 252 bytes, `short` up to 64008 bytes).

**Bounds are the game range clamped to the encoding.** Preset integer fields
declare the game's real min/max wherever the game defines a narrower range,
clamped to the smallest layout encoding capacity; otherwise they declare the
encoding capacity (`char` 0–252, `short` 0–64008, `three` 0–16194276, `int`
0–4097152080; scaled encodings use their canonical capacity). Every string
declares `max_length` equal to its smallest fixed or prefixed capacity. A core
test asserts this and lists the fields with narrower game ranges (see
`docs/fields.md`). Values within the encoding capacity but outside a game
range still import, load and export byte-identically and produce a
`value-out-of-range` validation warning. The effective character level cap
remains `min(formulas.toml max_level, field encoding capacity)`, so with the
default `max_level = 253` validation still reports unencodable or above-lowered-cap
values as `level-above-cap`.

### Validation errors

`Schema::parse` reports all of these together:

- duplicate field names at any nesting level (`duplicate_field`);
- unknown roles (`unknown_role`), unknown field types (`invalid_type`) and
  unknown enum names (`unknown_enum`);
- `ref` targets or `attach_to` naming unknown tables (`unknown_table`);
- polymorphic refs whose `by` field is missing or not an enum
  (`ref_by_not_enum`) or whose map key is not an enum value
  (`ref_map_unknown_value`);
- condition errors (`applies`, case `when` and group `applies`): a missing
  condition field (`condition_field_missing`), a condition field that is not
  an enum or int (`condition_field_not_enum_or_int`), an empty `values` array
  (`condition_empty`), a condition setting both `values` and `flag`
  (`condition_invalid`), a `flag` on a non-enum field
  (`condition_flag_not_enum`), a flag the enum does not define
  (`condition_flag_unknown`), and an enum label that is unknown or an integer
  that is not valid for the condition field (`condition_value_invalid`). Case
  `ref` targets are checked like ordinary refs (`unknown_table`);
- enum flags (`enum_flags`): a flag table naming an unknown enum
  (`unknown_enum`) and a flag label that is not a value of the enum
  (`enum_flag_unknown_value`);
- enum attributes (`enum_attrs`): an attribute table naming an unknown enum
  (`unknown_enum`), an unknown variant (`enum_attr_unknown_value`), a wrong
  value type or unknown slot/paperdoll/preview value (`enum_attr_invalid_value`).
  Unknown attribute names are warnings (`Schema::warnings`), not errors;
- layout items bound to missing fields (`missing_field`);
- field types or bounds an encoding cannot hold, such as an `int` with
  `max = 70000` in a `short` (`bound_exceeds_encoding`), an enum value out of
  range (`enum_value_exceeds_encoding`), a string longer than its length or
  fixed width (`string_too_long_for_encoding`), a list whose `max_items`
  exceeds its length encoding (`list_too_long_for_encoding`), or a
  string/list/struct bound to an incompatible scalar encoding
  (`incompatible_encoding`);
- fixed array counts that do not exactly match the list field's
  `min_items`/`max_items` (`fixed_array_count_mismatch`), unless the array
  sets `pad_missing = true`, in which case the fixed count must still lie
  inside `min_items..=max_items`; `pad_missing` on a non-array or with a
  length-driven count, and `scale` on a non-scalar/non-int field or with a
  non-positive numerator or denominator, are `invalid_layout` errors;
- length item errors: unused (`length_unused`), undefined
  (`length_undefined`), referenced before definition
  (`length_used_before_definition`), two consumers (`length_ref_used_twice`),
  and duplicate names (`duplicate_length`);
- invalid defaults (`invalid_default`), invalid per-case bounds
  (`invalid_case_bounds`: not an int field, empty range, or outside the
  encoding capacity) and malformed layout constructs (`invalid_layout`,
  `unknown_encoding`, `unknown_prefix`, `unknown_header_role`);
- map layer errors (`invalid_map_layer`, `duplicate_map_layer`,
  `unknown_map_layer_role`): `marker_color` must look like `#rrggbb` and
  `marker_glyph` must be one character or a symbol name. Older `color`/`glyph`
  enum attributes and layer keys that release 0.1.0 accepted are kept unchanged
  and fall back to the renderer defaults instead of stopping the project from
  loading;
- TOML syntax/type errors (`toml`), located using `toml::de::Error::span`.

## Map schemas

The built-in `maps.toml` project schema describes EMF maps. It uses
the same fields, enums, enum attributes, groups and layouts as record schemas,
with four map-specific extensions. Header fields are ordinary top-level
`[[fields]]`; each layer below is keyed by a unique name that is also its
map-TOML section name and its synthetic field name in the single-document
layout. The schema editor creates lowercase slug keys, `#rrggbb` colors and
one-character or built-in symbol glyphs; odd keys and `color`/`glyph` values
from older projects stay in the file unchanged.

### Graphic layers

`[[map.graphic_layers]]` is an ordered list in EMF file order. Each entry
carries the renderer and editor metadata formerly hard-coded per layer:

```toml
[[map.graphic_layers]]
key = "ground"
label = "Ground"
gfx = "gfx003"                 # Graphics library file (gfxNNN)
resource_offset = 100          # Resource id = stored graphic + offset
pass = "ground"                # ground | shadow | row | overlay2
order = 0                      # Order inside the pass (row sub-order)
anchor = "top_left"            # top_left | bottom_center | bottom_left
offset_x = 0
offset_y = 0
cell_offset_y = 0              # Row offset read by the layer (right_wall = 1)
animation = "tile"             # none | tile | wall
animation_threshold = 250      # Sheet-width split threshold for frames
animation_frames = 4           # Quarter-width frames
blend_alpha = 0                # 0 = colour-keyed, otherwise alpha
fill_field = "fill_tile"       # Header field prefilled into this layer
icon = "gfx003:101"            # Optional palette icon resource
spec_hidden = true             # Hide this layer on trap/hidden-spike spec tiles
```

`anchor = "top_left"` places the sprite at tile origin + offset;
`bottom_center` at `(origin + offset) - (width/2, height)`; `bottom_left` at
`(origin + offset) - (0, height)`. `animation = "tile"` or `"wall"` means a
sheet wider than `animation_threshold` splits into `animation_frames` frames
using the renderer's tile/wall animation clocks; `none` draws it whole.

### Grid layers

`[[map.grid_layers]]` defines a tile grid of an enum (the tile-spec grid):

```toml
[[map.grid_layers]]
key = "specs"
label = "Specs"
enum = "TileSpec"
field = "tile_spec"            # Enum field name inside the synthetic tile struct
role = "spec"                  # Optional semantic role (`spec`)
```

The enum variants are the stored values; `[enum_attrs.TileSpec.<Variant>]`
attributes carry editor and render rules: `icon = "gfxNNN:resource"` is the
palette icon, `color = "#rrggbb"` and `glyph` style its Specs overlay marker,
`label` overrides the display name, `cursor = 1` marks a spec that triggers the
client tile cursor, `trap = 1` / `hidden = 1` hide spec-hidden layers on that
tile (with `trap_reveal_timer` / player presence), and
`marker = "item_spawn"` places the item-spawn editor marker on that tile.

### Entity layers

`[[map.entity_layers]]` defines per-tile records (NPC/item spawns, legacy door
keys, warps and signs). Each layer has `key`, `label`, an optional `role`
(`npc_spawn`, `item_spawn`, `warp`, `sign`, `door_key` or absent for custom
layers), `stack = true|false` (several records allowed on one tile) and
`row_grouped = true|false` (the binary layout groups records into rows with a
`coord_y` field, as EMF does for warps). An optional `requires` rule points at a
grid layer and an enum flag: every record of the layer must sit on a tile whose
grid value belongs to that flag (for example an item spawn on a Chest spec).
Custom layers can set `marker_color = "#rrggbb"` and `marker_glyph = "L"` (a
built-in map symbol name such as `chest`, or a letter) for their map marker; a
layer without a built-in role draws that marker at every record's tile
(default `#e0a030`, first letter of the label). Its fields use the full field
syntax:

```toml
[[map.entity_layers]]
key = "spawns"
label = "NPC Spawns"
role = "npc_spawn"
stack = true
row_grouped = false
# requires = { grid = "specs", flag = "chest" }

[[map.entity_layers.fields]]
name = "npc"
type = "int"
min = 0
max = 64008
default = 0
roles = ["ref"]
ref = "npcs"
label = "NPC"

[[map.entity_layers.fields]]
name = "x"
type = "int"
min = 0
max = 252
default = 0
roles = ["coord_x"]
label = "X"
```

Entity fields support refs, coordinate roles (`coord_map`/`coord_x`/`coord_y`,
including inside struct fields such as a warp destination), enums, defaults,
applies/cases and editor hints like record fields. Adding a field here and a
matching layout item stores it in map TOML and EMF at that position; nothing
is dropped on export. Validation evaluates `requires` generically and reports
one `entity-requires` warning per offending tile (skipping off-map tiles);
the vanilla preset flags the Chest
spec with `[enum_flags.TileSpec] chest = ["chest"]` and puts
`requires = { grid = "specs", flag = "chest" }` on the item-spawn layer. Doors
and chests do not require keys; their key fields default to 0.

### Editing maps in the Schema editor

**Schema: Maps** has a **Layers** page after **Fields**. It edits the same
`schema/maps.toml` data described above, in plain language, and keeps the EMF
layout and every map document in step:

- The left list shows every layer in drawing order with its kind: **Picture**,
  **Tile Types** and **Objects**. Picture layers are listed by pass
  (`Ground`, `Shadow`, `Behind and in front of characters`, `Above
  everything`) and order inside the pass.
- **Add Picture Layer** asks only for a name and a graphics file (chosen from
  the app's named graphics libraries) and appends a counted-rows layout item at
  the end of the map file. The settings are name, graphics file, **Drawn**
  (`Ground`, `Shadow`, `Behind and in front of characters`, `Above
  everything`), **Position on tile** (`Top Left`, `Bottom Center`, `Bottom
  Left`), offset, opacity percent (100% is solid, lower values blend), and
  animation (`None`, `Tile`, `Wall`). The separate **Advanced** group holds the
  layer key, draw order in the pass, graphic and row offsets, frame width and
  frames, fill field, palette icon (chosen with the graphic picker),
  hide-on-trap switch and **Store in file** (`Map (EMF)` or **Not exported**),
  each with a one-line help tooltip. A live sample renders the first graphic of
  the layer on a few iso tiles with the map renderer.
- **Add Objects** asks only for a name and creates an object layer with `x`
  and `y` position fields (`coord_x` / `coord_y` roles), a counted-list layout
  item at the end of the file and a default marker. Its settings are name,
  several on one tile (`stack`), a marker color swatch and symbol picker
  (built-in map symbol pictures or a letter), needs a tile type (`requires`, a
  grid layer and enum flag such as the Chest flag), and its fields in the same
  grid and **Add Field** dialog as record fields (type, limits, default,
  reference, choices, group, help, and **Store in File**). Layout entries can
  be moved in **File Layouts**.
- **Add Tile Type** (the top-left button) adds an enum value to the grid
  layer's enum (normally `TileSpec`) with a name, number (the next free number
  is suggested), a color swatch and symbol picker, stored as the same enum
  value and `label`, `color` and `glyph` attributes. The **Tile Types** table
  shows each type's color swatch and the map's drawn symbol; click either cell
  to change it. When the **Enums** page shows the map's tile-type list, a link
  at the top opens the **Layers** page on its **Tile Types** view; the rest of
  the **Enums** page stays the same.
- **Up** and **Down** reorder picture or object layers; **Remove** removes the
  selected picture or object layer and its layout entry. For a selected tile
  type these buttons are disabled with a tooltip explaining why. Removing a
  layer that maps use asks first and names how many maps hold data in it; undo
  restores all of that data. Renaming a layer key rewrites every map so the old
  section is not left behind. Built-in layers can be edited, renamed or
  removed; code features that need a role (warps, NPC spawns, signs, …) switch
  off when that role is gone.
- The **Layers** page fits 900×700 and 1024×768 without sideways scrolling;
  fields shrink to the pane width.
- A layer or object field set to **Not exported** stays in the project and map
  TOML but has no layout item; build reports it as `map-layer-not-exported` or
  `map-field-not-exported` in the loss report. Adding a layer does not rewrite
  unchanged map files; map data changes are written only for maps whose data
  actually changed.
- Every edit is one undoable schema command; the map editor follows open maps
  at once (new layers appear in the layer list and palette, tile types in the
  Specs palette and marker overlays, custom objects with their marker). The
  extra header fields are edited on **Fields**; storing one in `Map (EMF)` adds
  it to the map header. **Sample Record** encodes a real map document (its
  header and body bytes) and **File Layouts** shows field-bound header rows and
  any named encodings.

### Single-document layouts and named encodings

`[layouts.<format>]` may set `kind = "single"` (default `"records"`). A single
layout describes one map document instead of repeated records. Its
`header.items` entries may bind to header fields with `field = "..."` (using
the same item syntax as record layouts) in addition to the pub header roles.
Top-level `items` bind to the header fields and the synthetic layer fields
(given the layer key): grid and graphic layers are structs containing `rows`,
a list of `{ y, tiles = [{ x, value }] }` rows; entity layers are lists of
their record structs, or row-grouped `{ rows = [{ y, tiles = [...] }] }` for
`row_grouped = true`. Row-grouped tile sections are written as nested counted
lists with local `length` items, so the schema controls their exact order.

Named encodings are declared once per layout and referenced by name:

```toml
[layouts.emf.encodings.map_name]
encoding = "fixed_string"
length = 24
pad = 255
transform = "emf"

[layouts.emf.encodings.sign_string]
encoding = "string"
prefix = "short"
length_offset = 1
transform = "emf"

[[layouts.emf.header.items]]
field = "name"
encoding = "map_name"

[[layouts.emf.items]]
field = "signs"
encoding = "array"
count = "signs_count"
items = [
  { field = "x", encoding = "char" },
  { field = "y", encoding = "char" },
  { field = "string_data", encoding = "sign_string" },
  { field = "title_length", encoding = "char" },
]
```

`encoding = "fixed_string"` in a named encoding takes a fixed `length` and
`pad`; `encoding = "string"` takes `prefix = "char" | "short"` and an optional
`length_offset`. `transform = "emf"` applies the client's reverse-and-mirror
map-string transform (`DeobfuscateString`); the fixed form transforms the full
padded field and cuts at the first `0xFF`, while prefixed text stores its byte
length plus `length_offset` (EMF signs store length + 1). `length_offset` is
validated against the prefix capacity. Bool fields in a scalar layout decode
any non-zero value as true and encode 1/0 (EMF truthiness); unknown enum
integer values decode as `int` and re-encode unchanged.

## Complete worked example: `shops`

The following schema is the canonical example fixture
(`crates/eostudio-core/tests/data/shops.toml`); the test suite parses this
exact block. Its `vanilla` layout matches eo-protocol's `ShopFile`
(`xml/pub/server/protocol.xml`) and eo-verity's
`server/src/game/Shopvalues.cpp:27-63`: magic `ESF` only (no checksum, count or
version header items), records until end of file, and `min_level`/`max_level`
as `char`. `name_length`, `trades_count` and `crafts_count` are layout-only
`length` items, and the fixed four-ingredient array matches the
`ingredients` list's exact `min_items = 4`, `max_items = 4` bounds.

Its `deep` layout matches the official EoPub editor's `serv_shops.epf` export (loader reference [`reoserv/src/utils/load_shop_file.rs`](https://github.com/sorokya/reoserv/blob/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/utils/load_shop_file.rs), `load_pub`,
`serv_shops.epf` branch): magic `ESF`, two checksum shorts, a short record
count, a version char, and `min_level`/`max_level` as `short`.

```toml
table = "shops"
description = "Shop records: trade and craft lists hosted by shop NPCs."

[[fields]]
name = "behavior_id"
type = "int"
min = 0
max = 64008
default = 0
roles = ["behavior_id", "id"]
label = "Behaviour id"
group = "General"
help = "Numeric id shared with the shop NPC's behaviour id."
order = 1

[[fields]]
name = "name"
type = "string"
max_length = 252
default = ""
roles = ["name"]
label = "Name"
group = "General"
order = 2

[[fields]]
name = "min_level"
type = "int"
min = 0
max = 252
default = 0
group = "Requirements"
label = "Minimum level"
unit = "level"
order = 3

[[fields]]
name = "max_level"
type = "int"
min = 0
max = 252
default = 252
group = "Requirements"
label = "Maximum level"
unit = "level"
order = 4

[[fields]]
name = "class_requirement"
type = "int"
min = 0
max = 252
default = 0
roles = ["ref"]
ref = "classes"
group = "Requirements"
label = "Class"
order = 5

[[fields]]
name = "trades"
type = "list"
order = 6
min_items = 0
max_items = 64008
of = { type = "struct", fields = [
  { name = "item_id", type = "int", min = 0, max = 64008, default = 0, roles = ["ref"], ref = "items", label = "Item", order = 1 },
  { name = "buy_price", type = "int", min = 0, max = 16194276, default = 0, label = "Buy price", unit = "gold", order = 2 },
  { name = "sell_price", type = "int", min = 0, max = 16194276, default = 0, label = "Sell price", unit = "gold", order = 3 },
  { name = "max_amount", type = "int", min = 0, max = 252, default = 0, label = "Max amount", order = 4 },
] }

[[fields]]
name = "crafts"
type = "list"
order = 7
min_items = 0
max_items = 252
of = { type = "struct", fields = [
  { name = "item_id", type = "int", min = 0, max = 64008, default = 0, roles = ["ref"], ref = "items", label = "Crafted item", order = 1 },
  { name = "ingredients", type = "list", order = 2, min_items = 4, max_items = 4, label = "Ingredients", of = { type = "struct", fields = [
    { name = "item_id", type = "int", min = 0, max = 64008, default = 0, roles = ["ref"], ref = "items", label = "Ingredient", order = 1 },
    { name = "amount", type = "int", min = 0, max = 252, default = 0, label = "Amount", order = 2 },
  ] } },
] }

[layouts.vanilla.header]
magic = "ESF"

[[layouts.vanilla.items]]
field = "behavior_id"
encoding = "short"

[[layouts.vanilla.items]]
length = "name_length"
encoding = "char"

[[layouts.vanilla.items]]
field = "name"
encoding = "string"
length = "name_length"

[[layouts.vanilla.items]]
field = "min_level"
encoding = "char"

[[layouts.vanilla.items]]
field = "max_level"
encoding = "char"

[[layouts.vanilla.items]]
field = "class_requirement"
encoding = "char"

[[layouts.vanilla.items]]
length = "trades_count"
encoding = "short"

[[layouts.vanilla.items]]
length = "crafts_count"
encoding = "char"

[[layouts.vanilla.items]]
field = "trades"
encoding = "array"
count = "trades_count"
items = [
  { field = "item_id", encoding = "short" },
  { field = "buy_price", encoding = "three" },
  { field = "sell_price", encoding = "three" },
  { field = "max_amount", encoding = "char" },
]

[[layouts.vanilla.items]]
field = "crafts"
encoding = "array"
count = "crafts_count"
items = [
  { field = "item_id", encoding = "short" },
  { field = "ingredients", encoding = "array", count = 4, items = [
    { field = "item_id", encoding = "short" },
    { field = "amount", encoding = "char" },
  ] },
]

[layouts.deep.header]
magic = "ESF"

[[layouts.deep.header.items]]
name = "checksum_1"
role = "checksum"
encoding = "short"

[[layouts.deep.header.items]]
name = "checksum_2"
role = "checksum"
encoding = "short"

[[layouts.deep.header.items]]
name = "record_count"
role = "record_count"
encoding = "short"

[[layouts.deep.header.items]]
name = "version"
role = "version"
encoding = "char"

[[layouts.deep.items]]
field = "behavior_id"
encoding = "short"

[[layouts.deep.items]]
length = "name_length"
encoding = "char"

[[layouts.deep.items]]
field = "name"
encoding = "string"
length = "name_length"

[[layouts.deep.items]]
field = "min_level"
encoding = "short"

[[layouts.deep.items]]
field = "max_level"
encoding = "short"

[[layouts.deep.items]]
field = "class_requirement"
encoding = "char"

[[layouts.deep.items]]
length = "trades_count"
encoding = "short"

[[layouts.deep.items]]
length = "crafts_count"
encoding = "char"

[[layouts.deep.items]]
field = "trades"
encoding = "array"
count = "trades_count"
items = [
  { field = "item_id", encoding = "short" },
  { field = "buy_price", encoding = "three" },
  { field = "sell_price", encoding = "three" },
  { field = "max_amount", encoding = "char" },
]

[[layouts.deep.items]]
field = "crafts"
encoding = "array"
count = "crafts_count"
items = [
  { field = "item_id", encoding = "short" },
  { field = "ingredients", encoding = "array", count = 4, items = [
    { field = "item_id", encoding = "short" },
    { field = "amount", encoding = "char" },
  ] },
]
```

## Presets

Two built-in schema presets ship in `crates/eostudio-core/presets/`:

- `0.3.x` (the default, `presets::DEFAULT_PRESET`) — the PubStudio / 0.3.29K-era
  data model. It has no private-server `aoe_area` fields; projects that
  want them rename the reserved fields in their own schema copy.
- `0.0.28` — the original 0.0.28 server/client model.

They are embedded with `include_str!` and loaded by
`eostudio_core::schema::presets::{preset_names(), load(preset)}`. Both presets
contain the same nine record tables in canonical order: `items`, `npcs`,
`spells`, `classes`, `shops`, `skill_masters`, `drops`, `inns` and `talk`,
followed by the map schema `maps` described under [Map schemas](#map-schemas). Their `tab`
and `group` hints group the editors into pages and sections (items: General with
General/Requirements/Equipment sections and Stats; NPCs: General, Combat, Drops,
Talk; spells: General with effect sections and Combat; shops: General, Trades,
Crafts; classes and inns: one untabbed page; skill masters: the generic
master-detail list editor with its required-spells slot modal), and every list field carries a designer-facing
`help` explanation. Every table
has the `vanilla` layout; `shops`, `skill_masters`, `drops`, `inns` and `talk`
also have the `deep` layout. `drops` and `talk` set `attach_to = "npcs"`.

Every preset help string explains in-game behaviour only; source citations
live in TOML `#` comments above the field or section. `[groups.<Name>]`
supplies section help (for example the class Stats bonus points, item
Requirements, NPC combat, and spell Targeting sections). Both presets mark the
tooltip fields with `tooltip = true`
and carry the coordinate roles (`items` Teleport `spec1`/`spec2`/`spec3` via
cases; `inns` spawn, sleep and alternate spawn triples on the base fields).
`Schema::to_toml()` writes a schema back as canonical, deterministic TOML
(stable key order, no comments or spans), and a core test checks that both
presets and the worked example round-trip through it.

### Type rules in the presets

- **Items:** shared fields (`name`, `graphic_id`, `type`, `special`, `weight`,
  `size`) are always enabled. `[enum_flags.ItemType] equippable` lists the
  twelve wearables Weapon..Bracer; `subtype` applies to Weapon and Shield;
  `hp` and `tp` apply to Heal and the wearables; damage, accuracy, evade,
  armor, return damage, stat bonuses, resistances, element/element_damage,
  class and stat requirements apply to the wearables through
  `flag = "equippable"`; `level_requirement` applies to the wearables and
  Teleport. `[enum_attrs.ItemType.*]` gives each wearable its `equip_slot`;
  Weapon, Shield, Armor, Hat and Boots add `paperdoll`, `doll_field = "spec1"`
  and `previews = ["inventory", "ground", "equipment"]`, and Armor adds
  `gender_field = "spec2"`. `spec1`, `spec2` and `spec3` apply only to the
  types that use them, and their cases present the type-specific meaning:
  Teleport (`spec1` Map ref maps, `spec2` X, `spec3` Y with case bounds
  0..=249), wearables (`spec1`
  doll graphic), Armor (`spec2` Gender choice Female/Male in source order
  0/1), ExpReward (`spec1` Experience), EffectPotion (`spec1` Effect), HairDye
  (`spec1` Hair colour), Alcohol (`spec1` Drunk time), Key (`spec1` Key
  number), Transformation (`spec1` Skin), SkillBook (`spec1` Spell ref spells),
  VisualDocument (`spec1` Document) and HairTool (`spec1` Hair style). The
  wearables, Teleport, ExpReward, EffectPotion, HairDye, Alcohol, Key and the
  client-only Transformation/SkillBook/VisualDocument/HairTool are the types
  that use `spec1`.
- **Spells:** `element`, `element_power`, `min_damage`, `max_damage` and
  `accuracy` apply to Attack spells; `hp_heal`, `tp_heal` and `sp_heal` apply
  to Heal spells (`applies` conditions). Tooltip-marked fields are `type`,
  `icon_id`, `graphic_id`, costs, cast time, target type and the applicable
  combat or healing fields.
- **NPCs:** the preset defines `[enum_flags.NpcType] combat = ["Passive",
  "Aggressive", "Reserved3", "Reserved4", "Reserved5"]` (types 1-5, the
  server's attack and spell target range; the 0.3.29K client can click-target
  Passive, Aggressive, Monster4 and Monster5 but treats Reserved3 as
  Untargetable). Combat fields and the Stats/Combat sections apply through
  `flag = "combat"`, so changing the project's flag changes which types are
  fightable. `behavior_id` applies only to Shop, Inn, Trainer, Quest, Passive
  and Aggressive; its cases pick the shop, inn, skill master or quest table,
  and for Passive/Aggressive present kill-steal protection as the choice
  Protected (0) / Unprotected (other values). A Quest NPC's behaviour id is a
  free quest-rule id: it only needs to match a quest number when that NPC
  starts the quest, and other quest NPCs can use any id referenced by rules
  or actions. `behavior_id` keeps its polymorphic
  `ref = { by = "type", ... }` for core reference resolution and validation.
  The attached `drops` section applies through the same
  `flag = "combat"` condition on the owning NPC's `type`; `talk` applies to all
  NPC types.
- **Encoding bounds:** every integer field's base `min`/`max` and every
  string's `max_length` equals its smallest layout encoding capacity; the core
  test `preset_numeric_bounds_and_string_lengths_equal_their_encoding_capacities`
  enforces this for both presets. The items `spec2`/`spec3` fields keep the char capacity 0..=252 on the base field and narrow the Teleport
  case to 0..=249 (the 250x250 tile range).

### Vanilla layouts: byte-identical between presets

The `vanilla` layouts are **byte-identical for every table** in `0.0.28` and
`0.3.x`; a core test compares their headers and encoding lists. The sizes are
the original's: EIF name + 58 bytes, ENF name + 39, ESF name + chant + 51, ECF
name + 14 (`eo-verity/docs/server/EOSERV_IMPORT.md` §4.1), and the five server
pubs have the same record layouts in both eras. What differs is semantics,
names and version handling, described below.

### What differs between 0.0.28 and 0.3.x

| Area | 0.0.28 | 0.3.x | Source |
|---|---|---|---|
| Item STR requirement | The server reads two bytes one byte early, at `name_end+41`: the top byte of `class_requirement` followed by the low byte of the real field, skipping the high byte of `str_requirement`. EO Studio does not emulate this misread anywhere: `str_requirement` is always the aligned field at `name_end+42`, which the 0.3.29K client reads. The file layout is unchanged. | The 0.3.29K client reads the aligned field at `name_end+42`. | `server/src/game/Itemvalues.cpp:98`; `client/game-0.3.29k/Itemvalues.cpp:185-186`; `EOSERV_IMPORT.md` §4.2 |
| NPC HP | The server clamps `hp < 1` to 1 in memory when loading; the stored bytes are kept. | The 0.3.29K client keeps the stored value. | `server/src/game/Npcvalues.cpp:317-318`; `client/game-0.3.29k/Npcvalues.cpp:167` |
| EIF `weapon_target_area` / 0.3.29K `spare_byte` | Unused; the server calls it `weapon_target_area` and the client `spare_byte`. Test data stores 0 or 100. | The 0.3.29K client shows values 1..5 as item AOE (`aoe:`, 3x3..9x9) in tooltips. It is reserved in both presets and hidden; it is intentionally **not** named `aoe_area`. | `protocol.xml:141-142`; `server/src/game/Itemvalues.cpp:103`; `client/game-0.3.29k/Ctrl_tooltip.cpp:237-249` |
| ESF `esf_constant` / `spare_byte` | The server calls it `esf_constant`; 21 of 32 test spells store 0 instead of eo-protocol's "always 1". | The 0.3.29K client calls it `spare_byte` and preserves it. Reserved and hidden in both presets. | `protocol.xml:272-273`; `server/src/game/Skillvalues.cpp:82,113`; `client/game-0.3.29k/Skillvalues.cpp:170` |
| ESF `skill_range_area` / `area` | The server calls it `skill_range_area`; no 0.0.28 program uses it. | The 0.3.29K client calls it `area` and shows values 1..5 as spell AOE in extended tooltips. Reserved and hidden in both presets (not `aoe_area`). | `protocol.xml:281-282`; `server/src/game/Skillvalues.cpp:85,114`; `client/game-0.3.29k/Skillvalues.cpp:177`; `Ctrl_tooltip.cpp:473,501-512` |
| Spell type enum | `SkillType` has Heal=0, Attack=1, Bard=2. | The 0.3.x preset also has Discover=3; the 0.3.29K client handles type 3 in tooltips, targeting and mouse handling. `eo-protocol` 3.4.0 itself lists only 0..2. | `client/game-0.3.29k/Ctrl_tooltip.cpp:496-498`; `Ctrl_spells.cpp:844-845`; `Sys_mouse.cpp:3031` |
| Field names in 0.3.29K | EIF `spec2` is `spec2`; ESF `chant` is `chant`. | The 0.3.29K client calls EIF `spec2` `gender` and ESF `chant` `shout`; the values and offsets are unchanged. eo-protocol names are used in both presets. | `client/game-0.3.29k/Itemvalues.cpp:182`; `Skillvalues.cpp:161-177` |
| Item/NPC enum labels | Same numeric values as eo-protocol. | The 0.3.29K client names item types 5/7/8/26..29 Transformation, SkillBook, VisualDocument, Buff, Debuff, TitleCertificate and HairTool (eo-protocol calls them Reserved5/7/8/26..29) and NPC types 3..5 Untargetable/Monster4/Monster5 (eo-protocol Reserved3..5). Values are unchanged; the presets use the eo-protocol names. | `client/game-0.3.29k/Itemvalue.h:10-38`; `Npcvalues.h:14-30`; `eo-protocol/xml/pub/protocol.xml:13-52,155-176` |
| Pub headers and parts | The server reads `rid` and the record count from part 1 only; parts are 900 records (250 for classes). | The 0.3.29K client reads `rid`, count and version from every part header; PubStudio writes 900 records or 64,000 bytes per part. The binary header layout is the same. | `server/src/game/Itemvalues.cpp:66-79`; `client/game-0.3.29k/Itemvalues.cpp:128-145`; `EOSERV_IMPORT.md` §4.2 |

### Deep layouts

The `deep` layouts describe the official EoPub editor's `serv_*.epf` export
(compare the [loaders in REOSERV](https://github.com/sorokya/reoserv/tree/6ab1cf74089311bfce7a7fb22f80fc3feebcaf19/src/utils)):

- **Shops** (`serv_shops.epf`): magic `ESF`, two checksum shorts, short record
  count, version char; `min_level` and `max_level` are shorts instead of
  chars. (`load_shop_file.rs:81-152`.)
- **Skill masters** (`serv_trainers.epf`): the export uses magic `ETF` (the
  DESIGN table's `serv_skillmasters.epf` name differs from the code), then the
  common checksum/count/version header; `min_level`, `max_level`,
  `level_requirement` and `class_requirement` handling differs from vanilla
  (`min_level`/`max_level`/`level_requirement` are shorts, `price` is a three
  instead of an int). (`load_skill_master_file.rs:75-139`.)
  **INT/WIS requirement offsets:** the canonical fields are `int_requirement`
  (INT) and `wis_requirement` (WIS). The original server and 0.3.29K client
  wire format puts WIS at offset +18 and INT at +20
  (`S/Learnvalues.cpp:66-68`, `S/Packets.cpp:5570-5572`,
  `K/Packetproces.cpp:4368-4376`), so both presets' **vanilla** layouts bind
  `wis_requirement` before `int_requirement` (while eo-protocol/eolib call
  those wire slots `int_requirement` and `wis_requirement`). The Deep
  layout reads +18 into `int_requirement` and checks INT against it, and +20 into
  `wis_requirement` and checks WIS (`load_skill_master_file.rs:123-127`,
  `learn_skill.rs:66-68`), so the **deep** layouts bind `int_requirement`
  before `wis_requirement`. EOSERV `skills.ini` lists `str,int,wis`
  semantically and `StatSkill_Open` sends `str,wis,int` on the wire
  (`npc_data.cpp:223-225`, `StatSkill.cpp:49-51`).
- **Drops** (`serv_drops.epf`): magic `EDF`, common header; identical record
  bytes except that the stored drop rate is in 1/10000 units and the loader
  computes `rate = floor(stored / 10000 * 64000)`. The layout uses
  `scale = { numerator = 5, denominator = 32 }` to map it to the canonical
  1/64000 rate. (`load_drop_file.rs:57-100`.)
- **Inns** (`serv_inns.epf`): magic `EID`, common header; a three-byte sleep
  cost (read and discarded by the loader, canonical field `sleep_cost` missing
  from vanilla), sleep coordinates before spawn coordinates, alternate spawn
  level as a short, and a char count before the question/answer pairs instead
  of vanilla's fixed three. (`load_inn_file.rs:95-157`.)
- **Talk** (`serv_chats.epf`): magic `ETF`, common header; an extra reserved
  char between `npc_id` and `rate`, read and discarded by the loader.
  (`load_talk_file.rs:55-101`.)

### Graphics roles

The graphic roles were checked against the 0.3.29K client's graphics libraries
(`client/game-0.3.29k/Fileprotection.h:23-52`):

- Items: `graphic_id` is `graphic:gfx023` (GfxLibrary_MapItems = 23, resource
  `2*graphic_id+99` map / `+100` inventory for the raw EIF value, because the
  client subtracts one before loading `2*id+101`/`+102`;
  `Itemvalues.cpp:352-357`, `Gfx_mapitems.cpp:83,123`).
- NPCs: `graphic_id` is `graphic:gfx021` (GfxLibrary_Npcs = 21, standing
  frame resource `40*graphic_id+61`; `Gfx_mapnpcs.cpp:68,243,253`).
- Spells: `icon_id` is `graphic:gfx025` (GfxLibrary_MapIcons = 25, resource
  `icon+100`; `Gfx_mapicons.cpp:41,60`; requested by
  `Gfx_interface.cpp:2309,2391`) and `graphic_id` is `graphic:gfx024`
  (GfxLibrary_Effects = 24, layers starting at
  `3*(graphic_id-1)+101 = 3*graphic_id+98`; `Gfx_mapeffects.cpp:41,60`,
  `Gfx_effect.cpp:72`; `StartEffect` in `Packetproces.cpp:1702-1774`).
