# Record schemas

Each project carries `schema/<table>.toml` for every record-based data file
(DESIGN.md §4.8, D23). A schema has two parts:

- **Fields** describe what a record holds: value type and bounds, roles,
  references, editor hints and default. Fields are the canonical model; record
  TOML files store them by name, in schema order.
- **Layouts** describe how those fields are encoded in one or more binary file
  formats (`vanilla`, `deep`, ...). A field absent from a layout is a loss when
  exporting to that format.

A project's schema copy is authoritative and versioned in git. Schemas are
parsed and validated by `eostudio_core::schema::Schema::parse(file, source,
known_tables)`, which returns every error with the file name, TOML line and
column (when available from a span) and a field/layout path. Parsed fields and
layout items retain their source byte range in `span`.

## File structure

A schema file is TOML with these top-level keys:

| Key | Meaning |
|---|---|
| `table` | Table name, e.g. `"shops"`. Required. |
| `description` | Optional free-form description. |
| `attach_to` | Optional owning table name. Records are stored inside the owning table's records, e.g. drops attached to `npcs`. |
| `owner_field` | Field in this attached schema holding the owning record's numeric id (e.g. `npc_id`). Required when `attach_to` is set unless a field has the `owner` role. Must be an `int` field. |
| `[enums.<Name>]` | Enum definition: variant name to integer value, e.g. `Shop = 6`. |
| `[[fields]]` | Ordered array of field tables. |
| `[layouts.<format>]` | One layout per binary format name. |

`attach_to` and every `ref` target are checked against the `known_tables`
list passed to `Schema::parse`.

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
| `of` | Required for `list`: an inline field type table (same type keys, without a name or metadata), e.g. `{ type = "int", min = 0, max = 252 }` or `{ type = "struct", fields = [...] }`. |
| `fields` | Required for `struct`: array of nested field tables (full field syntax, including names, roles, refs and hints). |
| `reserved` | `true` hides the field in the editor and preserves it across round trips (unknown/private bytes and fixed constant bytes). Default `false`. |
| `roles` | Optional list of roles connecting the field to app features. |
| `ref` | Optional reference target: `"<table>"` or polymorphic `{ by = "<field>", map = { "<EnumValue>" = "<table>", ... } }`. |
| `label`, `group`, `help`, `order`, `unit` | Optional editor hints (label, group, help text, display order, unit). |
| `default` | Optional default value, validated against the field type/bounds/enum. |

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
- `owner` — the field holding an attached record's owning id.
- `stats.str`, `stats.intl`, `stats.wis`, `stats.agi`, `stats.con`,
  `stats.cha`.

Any other role string is an `unknown_role` validation error.

### References

A static reference is `ref = "items"`. A polymorphic reference names the enum
field that decides the target, for example
`ref = { by = "type", map = { Shop = "shops", Inn = "inns" } }`. Validation
requires the `by` field to exist in the same scope and be an `enum`, every map
key to be a value of that enum, every target table to be known, and static
targets to be known.

## Layouts

A `[layouts.<format>]` table has:

- `header` — optional file header table:
  - `magic` — literal magic bytes as a string (`"EIF"`, `"ESF"`, ...).
  - `items` — ordered array of header items:
    `{ name = "optional", role = "checksum" | "record_count" | "version", encoding = "char" | "short" | "three" | "int" | "byte" }`.
    Checksum items carry the pub signature (DESIGN.md §4.6); a `record_count`
    item supplies the number of records, and if there is no `record_count`
    item records are read until end of file. A pub header may have only
    `magic` (for example eo-protocol's `ShopFile` has `ESF` then records).
- `items` — ordered array of encoding items for one record body.

### Encoding items

Every item in `items` has `encoding`. Ordinary items bind to a field with
`field = "<field name>"` (which may be a normal or `reserved` field); a
layout-only **length item** uses `length = "<name>"` instead and is never part
of a record.

| Item / `encoding` | Meaning / extra keys |
|---|---|
| `length` (layout-only item) | `{ length = "<name>", encoding = "char" | "short" | "three" | "int" }`. Defines a scoped length/count value. It is not stored in records; the decoder keeps it in the per-record scope and the encoder computes it from its consumer. |
| `char`, `short`, `three`, `int` | EO-encoded numbers (1/2/3/4 bytes via eolib's `EoReader`/`EoWriter`). |
| `byte` | Raw unencoded byte. |
| `string` | Variable-length string. Takes either `prefix = "char" | "short"` (length immediately before the bytes) or `length = "<length name>"` (references an earlier length item in the same scope). |
| `fixed_string` | Fixed-width string; `length = <n>` is required, `pad = <byte>` is optional (default 0). |
| `array` | `count = <n>` (fixed) or `count = "<length name>"` (references an earlier length item in the same scope), and `items = [...]` for one element. For a struct element, the nested items bind directly to the struct's subfields (or a single unbound `struct` item may be used); for a primitive element there is exactly one unbound element item. |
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

### Validation errors

`Schema::parse` reports all of these together:

- duplicate field names at any nesting level (`duplicate_field`);
- unknown roles (`unknown_role`), unknown field types (`invalid_type`) and
  unknown enum names (`unknown_enum`);
- `ref` targets or `attach_to` naming unknown tables (`unknown_table`);
- polymorphic refs whose `by` field is missing or not an enum
  (`ref_by_not_enum`) or whose map key is not an enum value
  (`ref_map_unknown_value`);
- layout items bound to missing fields (`missing_field`);
- field types or bounds an encoding cannot hold, such as an `int` with
  `max = 70000` in a `short` (`bound_exceeds_encoding`), an enum value out of
  range (`enum_value_exceeds_encoding`), a string longer than its length or
  fixed width (`string_too_long_for_encoding`), a list whose `max_items`
  exceeds its length encoding (`list_too_long_for_encoding`), or a
  string/list/struct bound to an incompatible scalar encoding
  (`incompatible_encoding`);
- fixed array counts that do not exactly match the list field's
  `min_items`/`max_items` (`fixed_array_count_mismatch`);
- length item errors: unused (`length_unused`), undefined
  (`length_undefined`), referenced before definition
  (`length_used_before_definition`), two consumers (`length_ref_used_twice`),
  and duplicate names (`duplicate_length`);
- invalid defaults (`invalid_default`) and malformed layout constructs
  (`invalid_layout`, `unknown_encoding`, `unknown_prefix`,
  `unknown_header_role`);
- TOML syntax/type errors (`toml`), located using `toml::de::Error::span`.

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

Its `deep` layout matches reoserv's `src/utils/load_shop_file.rs` (`load_pub`,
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
roles = ["behavior_id"]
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
