# Your own fields

Private servers often change the data files: a new stat on items, another item type, one more layer
on maps. EO Studio has no fixed list of fields. Each project has its own **schema**, which describes
every kind of record and how it is stored in the files. The forms, the checks, Find, import and
build all work from it. Change the schema, and they follow.

A new project starts with the schema of the game version you choose. After that it's yours to
change, and changing it doesn't affect other projects.

## What you can change

| You want to | Where |
|---|---|
| Add a field to items, NPCs, spells, classes, shops, inns, skill masters, drops or talk | [Schema editor, Fields](#add-a-field) |
| Add a column to a list, such as an extra price in shop trades | Schema editor, Fields: choose the list under **Add to** |
| Add an item type or NPC type, or give a reserved one a name | [Schema editor, Enums](#add-an-item-type) |
| Change labels, help texts, limits, default values, and the group or page a field is on | Schema editor, Fields and Groups |
| Show a field only for some types, or with another label | Schema editor, Fields: **Applies** and **Cases** |
| Change the order and size of fields in the file | [Schema editor, File Layouts](#change-the-file-layout) |
| Add map properties, layers, tile types or objects | [The file `schema/maps.toml`](#extend-maps) |

What you can't add yet is a new *kind* of record, such as pets, with a file of its own.

## Add a field

Say your server gives items a mana regeneration stat.

1. In the project tree, open **Schemas** and then **Items**.
2. Click **Add Field**. Enter `Mana Regen` as the label. The name used in the project's files,
   `mana_regen`, is filled in for you.
3. Choose the type **Whole number (0 to 252)** and the group **Stats**.
4. Under **Store in file**, choose **Vanilla**. The field goes at the end of each item in the item
   file. With **Not exported**, the field stays in your project only, which is useful for notes.
5. Click **OK**.

Every item now has the field, with its default value. Open an item to fill it in. You can undo this
like any other change.

To let the field point to another record, choose a table under **Refers to**. The form then
shows a picker with names and pictures instead of a number.

> **Your client and server must know the field too.** The game reads these files byte by byte, so an
> unchanged client can't read an item file with an extra field. EO Studio changes the files, not the
> programs that read them.

## Add an item type

1. Open the schema of **Items** and go to **Enums**.
2. Choose **ItemType**. Enter a value, such as `MountWhistle`, and its number, and click
   **Add Value**. To use one of the reserved types instead, rename it in the list.
3. Select the new type to set what it does in EO Studio. The flag **equippable** marks something a
   character wears. Attributes such as `equip_slot` say where. Look at **Armor** for an example.

NPC types work the same way in the schema of **NPCs**.

## Change the file layout

**File Layouts** lists what is in the file, in order, with the size of each entry. A table can have
several layouts, one for each file format. Move entries with **Up** and **Down**, add one with
**Insert**, and set the file's first letters and header below.

**Sample Record** shows the bytes of one of your records in that layout. Select a field to see which
bytes belong to it, and compare them with a file from your server.

EO Studio checks each change. A field that is too large for its place in the file, or a change that
existing records don't fit, is refused with the reason.

## Extend maps

Map layers aren't in the schema editor yet. Open `schema/maps.toml` in your project folder with a
text editor. This adds an object called Lights, with a position and a radius:

```toml
[[map.entity_layers]]
key = "lights"
label = "Lights"
stack = false
row_grouped = false

[[map.entity_layers.fields]]
name = "x"
type = "int"
min = 0
max = 252
default = 0
roles = ["coord_x"]
label = "X"

[[map.entity_layers.fields]]
name = "y"
type = "int"
min = 0
max = 252
default = 0
roles = ["coord_y"]
label = "Y"

[[map.entity_layers.fields]]
name = "radius"
type = "int"
min = 0
max = 252
default = 3
label = "Radius"
```

Put it after the other `[[map.entity_layers]]` parts, before `[layouts.emf]`. Then say where it is
stored, here at the end of the map file:

```toml
[[layouts.emf.items]]
length = "lights_count"
encoding = "char"

[[layouts.emf.items]]
field = "lights"
encoding = "array"
count = "lights_count"
items = [
  { field = "x", encoding = "char" },
  { field = "y", encoding = "char" },
  { field = "radius", encoding = "char" },
]
```

Picture layers and tile types are added in the same file. [Map schemas](schema.md#map-schemas)
describes every setting.

## Import files that already have extra fields

If your server's files already have the extra fields, change the schema first and import after that:

1. Create a new, empty project.
2. Add the fields to its schema. If a field isn't at the end of the record in your files, move it to
   the right place in **File Layouts**.
3. Import the files into that project. In version 0.1.0 the Import dialog can't read such files, so
   use the command line: `eostudio-cli import vanilla ./server ./my-world`.

To check the result, build the project and compare the files with your originals. They should be the
same.

## Share a schema

Schemas are text files in the project's `schema` folder, one for each kind of record. They are saved in
Git with everything else, so you can see who changed what. To use them in another project, copy the
files into its `schema` folder before you import anything.

## See also

- [Record schemas](schema.md): the complete reference
- [File formats](file-formats.md): the built-in layouts
- [Importing data files](importing.md)
