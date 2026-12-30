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
| Add map properties, layers, tile types or objects | [Schema editor, Layers](#extend-maps) |
| Add a new kind of record, such as pets, with its own file | [New Record Type](#add-a-new-kind-of-record) |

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

Open the schema of **Maps** and go to **Layers**. The list shows everything a map can contain.

- **Add Picture Layer** adds a layer that you paint with graphics. Give it a name and choose its
  graphics file. Then set where it is drawn: on the ground, behind and in front of characters, or
  above everything.
- **Add Objects** adds things that you place on tiles, such as lights. Choose a color and a symbol
  for the map, and add fields as for any other record. A light could have a radius.
- **Add Tile Type** adds another type to the tile types, such as walls and chairs, with its number,
  color and symbol.

The new layers appear in the map editor at once. Their data is stored in the map files, at the end
of each file. To move it, open **File Layouts**. To keep a layer in your project only, set **Store
in file** to **Not exported**.

To add a property to the maps themselves, such as the weather, use **Fields** as for other records.

As with fields, your client and server must know the changed map files.
[Map schemas](schema.md#map-schemas) describes every setting.

## Add a new kind of record

You can also add a new kind of record, such as pets, with its own file.

1. In the project tree, right-click **Schemas** and choose **New Record Type…**.
2. Enter its name and the name of one record, and choose an icon. You can start from the fields of
   an existing table.
3. Give the file a name, such as `pub/dpt001.epf`. Choose which builds contain it and how the
   records are numbered.

Pets then work like the built-in records. Add fields and records, refer to pets from other fields,
and build and import them.

To change the name, icon, file name or builds later, open the schema. To delete the record type with
all its records, right-click its schema and choose **Remove Record Type…**. You can undo this.

## Import files that already have extra fields

If your server's files already have the extra fields, change the schema first and import after that:

1. Create a new, empty project.
2. Add the fields to its schema. If a field isn't at the end of the record in your files, move it to
   the right place in **File Layouts**.
3. Import the files into that project, with the Import dialog or with
   `eostudio-cli import vanilla ./server ./my-world`.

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
