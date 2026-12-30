# Importing data files

This guide shows how to bring an existing Endless Online server or client into EO Studio. Which
files are read, and what is inside them, is described in [File formats](file-formats.md).

Importing only reads your files. Nothing in the folder you import from is changed.
Links inside an import folder are followed only while they stay inside that folder; a
link that leads outside it is skipped and not read. In an open project, links that lead
outside the project folder are not read and appear under **Problems** as "leads outside
the project and was not read". Links to files inside the project work as usual.

## Import a server or client

1. Choose **Project > Import…**, or **Import…** on the Welcome page.
2. Drop your folders on the dialog, or use **Add Files…** and **Add Folder…**. You can add several,
   for example your server folder and your client folder. Folders inside them are searched too.
3. Look through the list. Every row is one set of data, such as Items, Map 5 or Graphics: NPCs.
   Clear the check box of anything you don't want.
4. If no project is open, choose an empty **Project Folder**, a **Name** and the **Game Version**.
5. Click **Import**. The **Import Report** then says what came in, what was linked and what was
   skipped.

Import the server and the client together if you have both. The server has the shops, drops, inns,
skill masters, quests and maps. The client has the graphics, help pages and game texts.

### The Status column

| Status | Meaning |
|---|---|
| Ready | It will be imported. |
| Conflict | Two of the files you added hold the same data, but they differ. Choose one under **Source File**. The most recently changed one is selected at first. |
| Ready (2 identical copies) | The same data was found twice, with no difference. |
| In project | The open project already has this data. See below. |
| Skipped | The file can't be used. Select the row to see why. |

Items, NPCs, spells and classes are in both the server and the client folder, so a conflict there
is normal. The server's files are usually the right choice: client files can be older or have
fewer records.

### Game version

Pick the client your players use:

- **0.3.x** for the 0.3.29K client and other 0.3 versions. Choose this if you are not sure.
- **0.0.28** for the old client.

The files look the same in both versions, so EO Studio usually has to ask. The choice decides a few
names and value lists (0.3.x has one more spell type, for example), the drawing offsets of the
client, and which game windows you can edit.

### Importing into an open project

Data that the project already has is left alone unless you select its row and choose **Replace with
File**. Replacing updates the project records that match the file by number and adds records with
numbers the project does not have yet. Records that only your project has are kept. A record that
only shares a name with a project record is added as a new record, not silently treated as the same
one.

Replacing data in the open project is one undo step: **Undo** restores every record and file the
import changed or added.

Commit or copy your project before you replace a lot of data.

### How EO Studio matches imported records

The project's number decides whether an imported record is the same one as a record already in the
project. The number is kept in `ids.lock.toml`. Names never decide this on their own.

- **Numbered records:** maps use the number in `maps/NNNNN.emf`; quests use the number in
  `quests/NNNNN.txt` or `.eqf`; items, NPCs, spells, classes and custom record types without an id
  field use the 1-based position in the file; shops, inns, skill masters and custom record types
  with an id field use that field's value.
- **Same number:** the imported record updates (with **Replace**) or keeps (with **Keep**) the
  project record locked to that number, even when the name in the file changed. Its key does not
  change, so all references to it stay valid. The record shows the new name after **Replace**.
- **New number:** even if a project record has the same name, the imported record is added under a
  new unique key (for example `aeven_2` after an existing `aeven`). When a data set is imported
  with `--conflicts skip` (or a new row is imported with **Keep**), new numbered records are still
  added; only records whose number already exists are skipped. In the Import dialog, **Keep
  Project Version** on a data set that is already in the project leaves that whole data set
  alone.
- **Duplicate names in one import:** the first gets the plain key and the next ones get `_2`,
  `_3`, and so on, in file order. This is the same on a fresh import and when new records are added
  to an existing project.
- **Records without a number of their own:**
  - Attached data (`drops`, `talk`, custom attached tables) belongs to an owning record. The owner
    number is matched by the rule above, and all rows for that owner are replaced or kept together.
  - Shop trades and crafts are part of the shop record; they follow the shop's number.
  - In EOSERV `home.ini`, a home whose `innkeeper` is set uses that number. A home without an
    innkeeper has no number and is matched by its home key (the section name in `home.ini`).
  - Custom record types made in the project follow the same rules: a table with an id field uses
    that number, a table without one uses position, and an attached table uses its owner.
  - Client files (graphics, text tables, help pages and kept files) are matched by their path or
    file name, not by a record number.
- **Trades and references:** because the key of a replaced record stays the same, references to it
  in other records and quests still point to it. A new record never takes over an existing key.

## What happens during an import

- **Records get names.** Each record is saved under a name made from its title, such as
  `wooden_sword`, with `_2`, `_3` added for equal names. The original number is kept in
  `ids.lock.toml`, so building gives every item, NPC and map the number it had before.
- **Numbers become links.** A shop that sold item 21 now refers to that item itself. If a file
  refers to a record that isn't there yet, the number stays and appears under **Problems**.
  It is linked when you import the missing data. When you open a project that still has numbers
  that match a record, EO Studio offers to link them.
- **Quests keep their language.** Original quests stay original quests, and EO+ quests stay EO+.
- **Graphics become PNG files,** one per picture. Graphics files are Windows program files, and
  harmful ones have been passed around, so EO Studio takes only the pictures and never runs or
  copies anything else in them.

### Files that are not imported

- `config/setup.ini` holds one player's own settings.
- `data/dat002.edf` is made from the credits when you build.
- Files with a different name, such as a map called `00005christmas.emf`. Give the file a number of
  its own if you want it in the project.
- Sounds, music, programs and anything else EO Studio doesn't edit. The Import dialog leaves them
  out, so a client built from such a project doesn't have them. Copy the built files over a
  complete client. The command line keeps these files, see below.

## After the import

Check **Problems**. Original data has mistakes of its own: the 2013 server data, for instance, has
chests and warps that lie outside their map. Errors stop a build, so fix them or choose **Build
Anyway**.

If you import from one kind of server and build for another, some things can't be carried over
exactly. The build report lists each one. [File formats](file-formats.md#moving-between-formats)
has the common cases.

## With the command line

`eostudio-cli` is a separate download. It creates the project if the folder doesn't exist or is
empty:

```sh
eostudio-cli import vanilla ./server ./my-world     # original server
eostudio-cli import eoserv ./eoserv/data ./my-world # EOSERV or etheos
eostudio-cli import deep ./deep/data ./my-world     # Deep
eostudio-cli import client ./client ./my-world      # client, after the server
```

| Option | Meaning |
|---|---|
| `--preset 0.3.x` or `--preset 0.0.28` | Game version of a new project. `0.3.x` if you leave it out. |
| `--detect` | Work out the game version from the files (`vanilla` and `deep`). |
| `--conflicts skip` or `--conflicts overwrite` | Keep or replace what the project already has. `skip` if you leave it out. |
| `--loss-json FILE` | Save the list of things that couldn't be carried over exactly (`eoserv` and `deep`). |

It is stricter than the Import dialog:

- **You name the format,** and one command imports one folder.
- **Point it at the right folder:** the one that has `pub`, `maps` and `quests` in it. For EOSERV
  that is `data`, where `shops.ini` is, not the folder above it.
- **File and folder names must be lower case,** as in [File formats](file-formats.md).
- **Unknown files are kept.** They are stored in the project's `passthrough` folder and written
  back when you build for the same format. Sounds and music therefore survive a client import.
- **A wrong folder is not an error.** Every file counts as unknown then. If the `counts:` line shows
  only zeros, check the folder and the file names.
- **The client doesn't replace server records.** If the project already has items, NPCs, spells or
  classes, `import client` compares them with the client's and lists the differences.

To check that EO Studio reads your data without losing anything, run a round trip. It imports your
folder, builds it again in a temporary place and compares every file:

```sh
eostudio-cli roundtrip vanilla ./server
```

## If something goes wrong

| What you see | What to do |
|---|---|
| *Not recognized* for a file you know is right | Check its name. EO Studio finds files by name: `dat001.eif`, `00005.emf`, `gfx021.egf`. |
| *Could not read … unexpected end of file* | The file is damaged or incomplete. The message says at which record. Try another copy. |
| *The project folder is not empty* | A new project needs a new or empty folder. To add to an existing project, open it first. |
| NPCs without their shop or inn | The client has no shops, inns or skill masters. Import the server too. |
| A number under Problems that matches no record | The data refers to something that doesn't exist. Choose another record or clear the field. |
| Your server has extra fields in its files | The Import dialog can't read them. Create a project, change its schema to match, see [Record schemas](schema.md), and import with `eostudio-cli`. |
