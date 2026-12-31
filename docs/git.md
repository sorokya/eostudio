# Git and the id lock

EO Studio projects commit `ids.lock.toml`, the key → numeric id table used by exports
([DESIGN.md](../DESIGN.md) §4.3). Two branches that each add records to the same table will usually both
allocate the same next id for their new key. A normal text merge sees both lines as new and
reports a conflict, even though the ids can be reconciled mechanically.

The **id lock merge driver** resolves that merge deterministically.

## Installing it manually

In the project repository, register the driver in the local git config:

```sh
git config --local merge.eostudio-ids.name "EO Studio id lock merge driver"
git config --local merge.eostudio-ids.driver "eostudio-cli merge-ids %O %A %B %L %P"
```

If `eostudio-cli` is not on `PATH`, use its absolute path in the `driver` value. Git runs the
driver command through a shell from the top of the work tree and substitutes:

| Placeholder | Meaning |
|---|---|
| `%O` | ancestor version (base) |
| `%A` | current version (ours); the driver writes the merged result here |
| `%B` | other branch's version (theirs) |
| `%L` | conflict marker size (accepted and ignored) |
| `%P` | path in the repository (accepted and ignored) |

Then make sure the repository's `.gitattributes` contains:

```gitattributes
ids.lock.toml merge=eostudio-ids
```

New projects created with `eostudio-cli new` get both for you, together
with LF line-ending rules for canonical project text (`* text=auto eol=lf`) and
verbatim handling for quest sources. Existing projects are not changed when
opened. Old projects may still have files under `passthrough/`; they are left on disk unchanged.

## Read-only Git views and filters

Status, diff and other read-only Git views in EO Studio never start a filter
program configured by the repository itself (local or worktree config,
including files those include), and they keep the user's global filter setup.
The `lfs` filter is handled internally instead of by a program: an LFS
pointer in the index is compared with the working file by SHA-256 and size,
so unchanged LFS content stays clean even when its modification time changes.
Explicit stage, discard and merge operations still use the filters the
repository configures, as Git does.

## What the driver does

`eostudio-cli merge-ids <base> <ours> <theirs> [<marker-size> <path>]`:

1. Reads and parses all three lock files. If any file is missing, unreadable or fails to parse
   (for example because it already contains conflict markers), the driver leaves `<ours>`
   untouched, explains the problem on stderr and exits 1. Git then reports a normal conflict
   so the lock can be fixed by hand (and a conflicted lock is repaired on open).
2. Calls `eostudio_core::idlock::merge` and writes the result to `<ours>` in the canonical
   `IdLock::to_toml` format: tables sorted by name, entries sorted by ascending id, and
   `_high_water` last in each table.
3. Prints a readable one-line note on stderr for each change it had to make, then exits 0.

## Merge rules

The rules are in `crates/eostudio-core/src/idlock.rs`:

- The result is the union of the keys in ours and theirs, per table. Keys deleted on both
  sides are dropped; tables keep their high water mark so deleted ids are never reused.
- A key that has the same id on both sides keeps that id.
- A key that has different ids on both sides keeps the base branch's id when the key is in
  base; otherwise ours wins. The choice is reported as a `KeyIdConflict` note.
- Two different keys claiming the same id: a key present in base keeps it; otherwise a key
  present in ours keeps it. Every other claimant gets a fresh id above the maximum high water
  mark of all three locks, in sorted table/key order. Each reassignment is reported as an
  `IdCollision` note.
- The table's high water mark is the maximum of the three inputs, bumped by any fresh ids
  assigned during the merge.
- Conflicting input text inside a lock file itself is not merged line-by-line: parsing fails,
  the file is left for manual resolution, and the driver exits 1.
