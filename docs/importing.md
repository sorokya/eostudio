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

### Arenas

Arenas come from EOSERV's `arenas.ini`, from REOSERV's `config/Arenas.ron` or `arenas.toml`, or from
`pub/dta001.eaf`. The original server has its five arenas in the program itself. If your server
folder has no arena file, the list offers **Arenas built into the original server**. Select it to get
them.

A map has at most one arena. An imported arena is the same as one in your project if it is on the same
map.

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

### How imported records are matched

The number decides whether an imported record is the same as one in your project. Names don't.

- **Same number:** **Replace** updates your record, even if its name has changed. References to it
  stay valid. **Keep** leaves your record as it is.
- **New number:** the record is added, even if your project has another record with that name.
- **Drops and NPC talk** belong to an NPC and are replaced or kept as a whole.
- **EOSERV homes** without an innkeeper have no number. They are matched by their name in `home.ini`.
- **Graphics, texts and other files** are matched by their file name.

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

EO Studio imports only files it can parse into the project. Everything else is left out: sounds,
music, programs, databases, settings, logs, version control folders, `setup.ini`, `dbb001.ebf`,
`dvf001.evf`, files with a different name such as `00005christmas.emf`, and hidden files and
folders. Unknown files are not read, and folders whose name starts with a dot are not walked.

The command line and the Import dialog report how many files were not imported and list their
names, up to 20 on the command line. A file of a known kind that can't be parsed still gives its
error or skipped row with the reason.

The Import dialog searches folders in the background, so it stays usable while it works and Cancel
stops the search without adding part of its result. A folder with more than 200,000 entries stops
with "This folder holds too many files. Choose the server or client folder itself."; the command
line stops with the same message. When a command line folder takes longer than about two seconds
to search, it prints one "Looking through <folder>… <count> files" line on stderr.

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
eostudio-cli import reoserv ./reoserv ./my-world    # REOSERV
eostudio-cli import client ./client ./my-world      # client, after the server
```

| Option | Meaning |
|---|---|
| `--preset 0.3.x` or `--preset 0.0.28` | Game version of a new project. `0.3.x` if you leave it out. |
| `--detect` | Work out the game version from the files (`vanilla` and `deep`). |
| `--conflicts skip` or `--conflicts overwrite` | Keep or replace what the project already has. `skip` if you leave it out. |
| `--loss-json FILE` | Save the list of things that couldn't be carried over exactly (`eoserv` and `deep`). |

`eostudio-cli import --help` lists every option. Some things differ from the Import dialog:

- **You name the format,** and one command imports one folder.
- **Point it at the right folder:** the one that has `pub`, `maps` and `quests` in it. For EOSERV
  that is `data`, where `shops.ini` is, not the folder above it.
  With a wrong folder the command stops, writes nothing and tells you what it expected.
- **Files it doesn't know are left out,** as in the Import dialog. The command prints how many and
  up to 20 names.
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
| Your server has extra fields in its files | Create an empty project, [change its schema to match](custom-fields.md#import-files-that-already-have-extra-fields), and import into it. |
