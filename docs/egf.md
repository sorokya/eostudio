# EGF graphics libraries: reader, writer and PE layout

An Endless Online `.egf` file is a 32-bit (i386) Windows PE DLL whose only
meaningful content is `RT_BITMAP` (resource type 2) resources holding packed
DIBs. EO Studio treats EGFs as **untrusted input and clean output**
([DESIGN.md](../DESIGN.md) §4.7): it reads them with a bounds-checked parser that only returns
the bitmaps, and it rebuilds them as minimal resource-only PE files that never
copy source headers, code or other resources.

The code is in `crates/eostudio-egf/src/pe.rs` and re-exported from
`crates/eostudio-egf/src/lib.rs`.

## Why source EGFs must not be copied

The 0.0.28 client opens each graphics library with plain `LoadLibraryA`
([`eo-verity/client/game/Gfx_maptiles.cpp:18`](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/client/game/Gfx_maptiles.cpp#L18), `Gfx_mapblends.cpp:18`,
`Gfx_mapeffects.cpp:18`, `Gfx_mapicons.cpp:18`, `Gfx_mapitems.cpp:22`, and the
other `Gfx_*.cpp` files). On Windows, `LoadLibraryA` maps a PE image and runs
its `DllMain` entry point and TLS callbacks. The 0.0.28 EGFs are full PE images
with a non-zero entry point (`0x1000`), code and data sections, a `.tls`
section, imports, exports, relocations and a `RT_RCDATA` resource. A tampered
file can put arbitrary code in those places; that is how malicious EGFs
circulated.

The 0.3.29K client instead uses
`LoadLibraryExA(path, 0, 35)`
([`eo-verity/client/game-0.3.29k/Gfxvault.cpp:54`](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/client/game-0.3.29k/Gfxvault.cpp#L54)). 35 is
`DONT_RESOLVE_DLL_REFERENCES (1) | LOAD_LIBRARY_AS_DATAFILE (2) |
LOAD_LIBRARY_AS_IMAGE_RESOURCE (0x20)`, which treats the image as data rather
than running it. The writer still produces a valid DLL with no entry point, no
TLS and no imports so it works with both loaders.

## Reader (`read_egf`)

`read_egf(bytes) -> Result<EgfContents, EgfError>` returns:

- `bitmaps: Vec<(u32, Vec<u8>)>` — only numeric `RT_BITMAP` entries, sorted by
  resource id ascending; each `Vec<u8>` is the raw DIB resource data
  (`BITMAPINFOHEADER`, optional masks/colour table, pixels) exactly as stored.
- `language_ids: Vec<u16>` — sorted unique numeric language ids seen in the
  resource tree. The 0.0.28 set uses language `0` for 15,579 bitmaps and `1043`
  (en-US) for `gfx001.egf` id `101`; both are reported for `gfx001`.
- `dropped: Vec<DroppedContent>` — everything present in the file but not
  returned as a bitmap, for the import report:
  - `NonResourceSection { name, size }` — every section other than the active
    `.rsrc` section (`size` is its raw byte size);
  - `EntryPoint { rva }` — a non-zero `AddressOfEntryPoint`;
  - `DataDirectory { kind, rva, size }` — every non-zero data directory except
    the resource directory itself (export, import, exception, security,
    relocation, debug, TLS, and any other non-zero index);
  - `Overlay { bytes }` — bytes after the last section's raw data;
  - `ResourceType { key, count, bytes }` — a non-`RT_BITMAP` resource type,
    with its item count and the total byte size of all its language data;
  - `NamedBitmap { name, bytes }` — a named entry under `RT_BITMAP` (the game
    looks bitmaps up by numeric id and ours returns only numeric ids).

The 25 EGFs in the 0.0.28 test data each report six dropped non-`.rsrc`
sections (`.text`, `.data`, `.tls`, `.idata`, `.edata`, `.reloc`), entry point
`0x1000`, the export/import/relocation data directories, no overlay, and one
`RT_RCDATA` type (`id 10`, 1 item, 16 bytes). Their data directory 9 (TLS) is
zero, so TLS appears in the dropped list as the `.tls` section, not as a
directory entry.

### Caps

Constants in `pe.rs` (documented there as well):

| Cap | Value | Applies to |
|---|---:|---|
| `MAX_EGF_FILE_SIZE` | 64 MiB | input file (and rebuilt output) |
| `MAX_RESOURCES` | 16,384 | leaf resource data entries, and entries in one directory |
| `MAX_RESOURCE_ENTRIES` | 4 × 16,384 + 1,024 | total directory entries across the tree |
| `MAX_RESOURCE_BYTES` | 256 MiB | one resource's data block |
| `MAX_BITMAP_DIMENSION` | 8192 | DIB width and absolute height |
| `MAX_BITMAP_PIXEL_BYTES` | 256 MiB | decoded DIB pixel payload |
| `MAX_PE_SECTIONS` | 96 | PE section count |

### Validation and duplicate policy

Every read is bounds-checked before allocation or slicing; errors are
`EgfError::Invalid { offset, message }` with the file offset of the offending
field. The reader additionally rejects:

- a file that is not `MZ`/`PE\0\0`, has a bad optional-header magic, or has
  overlapping/out-of-file section raw or virtual ranges;
- resource directory cycles **and** shared directories: each directory's
  section-relative offset is visited at most once, tracked in a set;
- nesting other than the PE resource tree's three levels
  (type → id/name → language); a directory at the wrong level or a data entry
  where a directory is expected is rejected;
- entries pointing outside the resource section or past the file, and
  `RVA → file offset` mapping that is not backed by a section's raw data;
- duplicate keys in any directory, including duplicate type+id+language
  resource entries (rejected instead of last-wins);
- overlapping resource data ranges, and resource data overlapping resource
  directory metadata (directories, name strings, data-entry structs);
- absurd counts (`named + ids` or the running entry count over cap) and
  malformed named/id entry ordering;
- bitmap DIBs shorter than 40 bytes, unsupported header sizes, non-positive
  width, zero height, dimension/pixel caps, or unsupported bit depths.

Multiple **distinct** language entries under one bitmap id are valid PE; the
first language entry in directory order is returned (matching
`FindResource`/`LoadResource` and `Egf.cpp`'s `languages.front()`), while all
language entries are still validated and their numeric ids recorded. A named
bitmap entry is validated and reported as dropped.

The reader never maps or executes anything: it reads the file's bytes only.

## Normalised on import

EGFs are rebuilt, never copied (DESIGN.md §4.7), and header fields that no client uses are not kept either. The reader
accepts them, but `BitmapFormat` stores only bit depth, compression and
`BI_BITFIELDS` masks; encode writes canonical values:

| Field / data | Canonical output | Reason |
|---|---|---|
| `biSizeImage` | `stride * height`, computed from the dimensions, for both `BI_RGB` and `BI_BITFIELDS` | Derived from dimensions and bit depth; eo-verity `ParsePackedDib` ignores it and Windows accepts a computed size for both compressions. |
| `biXPelsPerMeter`, `biYPelsPerMeter` | `0` | Print DPI metadata; neither the 0.0.28 client, eo-verity `Dib.cpp` nor `PeResources.h` reads them. |
| `biPlanes` | `1` | Standard DIB plane count; not part of the pixel format. |
| `biClrUsed`, `biClrImportant` | `0` | Only 16/24/32-bpp true-colour DIBs are supported; a true-colour colour table does not affect pixels and is skipped on read. |
| Colour table / palette | none | Same reason; dropped on encode. |
| Extended header tail (`header_extra`) | none | V4/V5 fields (colour space, endpoints, gamma, intent) are unused; only the masks are kept. |
| Header size | 40 bytes (`BITMAPINFOHEADER`), or 56 bytes (V3) when `BI_BITFIELDS` carries an explicit alpha mask | A 40-byte header can hold only the three colour masks; the 56-byte V3 layout is the minimal header that can store the fourth (alpha) mask. V2/V4/V5 inputs otherwise normalise to 40. |
| Row order | bottom-up (`biHeight > 0`) | Top-down input is decoded correctly and rewritten bottom-up; the decoded pixels are identical and the client accepts the canonical bottom-up layout. |
| Row padding, unused 16-bpp high bits, trailing bytes | zero / zero / none | No client reads it, so it is dropped. |

`BitmapFormat` therefore contains only `bit_depth`, `compression` and
`masks`, so `_meta.toml` overrides appear only where those fields genuinely
differ from the file default.

## Writer (`write_egf`)

`write_egf(bitmaps, options) -> Result<Vec<u8>, EgfError>` where
`options: EgfWriteOptions { language_id: u16 }` defaults to language `0`.
Inputs are sorted by id ascending. It rejects duplicate ids, ids above
`u16::MAX`, more than 16,384 resources, resources over 256 MiB and output over
64 MiB. The same input always gives identical bytes.

The output is a PE32 image with **one** `.rsrc` section and no code, no entry
point, no imports, no exports, no TLS directory, no relocations, no debug
directory and no overlay. The `.rsrc` tree is type `2` → ids in ascending order
→ one language id (`options.language_id`, default `0`). Directory tables, data
entries and data blobs are laid out as Windows' resource compiler does
([`eo-verity/client/tools/assets/Egf.cpp`](https://github.com/ExileStudios/eo-verity/blob/f781020f731387fd25d5b98a39f152e208ff060a/client/tools/assets/Egf.cpp) `BuildResourceSection`): root
directory, type directory, language directories, (empty name table), data
entries aligned to 4, then each data blob aligned to 8, with the section
padded to 8. Data-entry offsets are section-relative; data entries store
`RVA = 0x1000 + offset`, size, code page `0` (as in the originals) and
reserved `0`.

### PE/COFF header fields

Fixed layout: PE signature at `0x80`, optional header at `0x98` (224 bytes),
section header at `0x178`, headers padded to `0x200`.

| Field | Value | Reason |
|---|---|---|
| DOS `e_magic` / stub | `MZ`, standard 64-byte DOS header and "This program cannot be run in DOS mode." stub, `e_lfanew = 0x80` | Valid DOS header for PE tools and Windows; PE starts on a fixed conventional boundary. `e_cblp=0x90`, `e_cp=3`, `e_cparhdr=4`, `e_maxalloc=0xffff`, `e_sp=0xb8`, `e_lfarlc=0x40` follow the common minimal DOS header. |
| PE signature | `PE\0\0` | Required by PE/COFF; eo-verity `PeResources.cpp` checks it. |
| `Machine` | `0x014c` (`IMAGE_FILE_MACHINE_I386`) | The 0.0.28 EGFs are i386 PE32; the client is 32-bit and eo-verity's parser expects a PE32/PE32+ optional header. |
| `NumberOfSections` | 1 | Only `.rsrc`. |
| `TimeDateStamp` | `0` | Deterministic output (DESIGN.md §4.7); current Windows loaders do not require a real timestamp and `0` is a legal fixed value. |
| `PointerToSymbolTable` / `NumberOfSymbols` | `0` / `0` | No COFF symbol table. |
| `SizeOfOptionalHeader` | `0xe0` (224) | Standard PE32 optional header with 16 data directories. |
| `Characteristics` | `0x210e`: `EXECUTABLE_IMAGE (0x2) \| LINE_NUMS_STRIPPED (0x4) \| LOCAL_SYMS_STRIPPED (0x8) \| 32BIT_MACHINE (0x100) \| DLL (0x2000)` | Marks a 32-bit DLL image. Line-number and local-symbol flags accurately describe the stripped file (no COFF symbols/lines). **`RELOCS_STRIPPED (0x1)` is deliberately clear**: the image has no relocations, but with that flag set Windows requires loading at the preferred base and can fail if it is unavailable. With it clear the loader may map at another base; since there is no code or absolute-addressed data, no fixups are needed. |
| `Magic` | `0x10b` (PE32) | 32-bit image; eo-verity accepts `0x10b`/`0x20b` and uses the PE32 data-directory offset (96). |
| `MajorLinkerVersion` / `MinorLinkerVersion` | `0` / `0` | No real linker; fixed deterministic value. |
| `SizeOfCode` | `0` | No code. |
| `SizeOfInitializedData` | `.rsrc` raw size | Sum of initialized-data section raw sizes. |
| `SizeOfUninitializedData` | `0` | No uninitialized data. |
| `AddressOfEntryPoint` | `0` | **No entry point**: plain `LoadLibraryA` in the 0.0.28 client must not run a `DllMain`; Windows skips DllMain when the entry point is 0 (resource-only DLLs built with `/NOENTRY`). |
| `BaseOfCode` / `BaseOfData` | `0` / `0` | No code or data section. |
| `ImageBase` | `0x10000000` | Conventional DLL base; avoids colliding with the main EXE's usual `0x400000` (the source EGFs used `0x400000` and needed relocations). With `RELOCS_STRIPPED` clear the loader can also map it elsewhere without fixups. |
| `SectionAlignment` | `0x1000` | Page alignment, matches the source EGFs and Windows PE requirements (`SectionAlignment >= FileAlignment`). |
| `FileAlignment` | `0x200` | Minimum/standard PE file alignment, matches the source EGFs. |
| `Major/MinorOperatingSystemVersion` | `4.0` | Matches the source EGFs; accepted by all Windows versions and Wine. |
| `Major/MinorImageVersion` | `0.0` | No versioned image. |
| `Major/MinorSubsystemVersion` | `4.0` | Matches the source EGFs and the minimum commonly accepted by the loader. |
| `Win32VersionValue` | `0` | Reserved; must be 0. |
| `SizeOfImage` | aligned `0x1000 + .rsrc virtual size`, rounded up to `SectionAlignment` | Correct mapped image extent: one section at RVA `0x1000`. |
| `SizeOfHeaders` | `0x200` (aligned headers) | Header block is `0x1a0` bytes, rounded to `FileAlignment`; the section's raw data starts at `0x200`. |
| `CheckSum` | Computed PE checksum | Implemented with the `CheckSumMappedFile` algorithm: sum all 16-bit little-endian words with carry folding, skipping the checksum field itself, fold once more, add the file length. Windows' user-mode loader does not verify checksums for ordinary DLLs (the PE/COFF spec lists drivers, boot-time DLLs and critical-process DLLs as checked); Wine's loader likewise does not require a checksum for normal images. Computing the correct value is deterministic and keeps tools happy. |
| `Subsystem` | `2` (`IMAGE_SUBSYSTEM_WINDOWS_GUI`) | Matches the source EGFs; irrelevant to a no-entry-point resource DLL but keeps the header close to the originals. |
| `DllCharacteristics` | `0` | No ASLR/DynamicBase, NX/CFG or other dynamic flags; matches the legacy source EGFs. With no entry point and no relocations there is nothing for those mechanisms to affect. |
| `SizeOfStackReserve` / `SizeOfStackCommit` | `0x100000` / `0x1000` | Standard safe nonzero values; unused by a resource-only DLL with no entry point. |
| `SizeOfHeapReserve` / `SizeOfHeapCommit` | `0x100000` / `0x1000` | Same; matches the source heap sizes. |
| `LoaderFlags` | `0` | Obsolete; must be 0. |
| `NumberOfRvaAndSizes` | `16` | Full standard PE32 data-directory count. |
| Data directory 2 (`RESOURCE`) | RVA `0x1000`, size = `.rsrc` virtual size (8-byte padded section) | The only non-zero directory; eo-verity reads it at optional offset 96 + 2×8 and requires RVA/size non-zero. All other 15 directories are zero. |
| Section name | `.rsrc` | The 0.0.28 EGFs and the eo-verity parser treat `.rsrc` as the resource section. |
| Section `VirtualSize` | resource section length (padded to 8) | All resource tree/data bytes including the 8-byte tail padding. |
| Section `VirtualAddress` | `0x1000` | First section after the aligned headers. |
| Section `SizeOfRawData` | `.rsrc` length rounded to `0x200` | File-backed bytes of the section. |
| Section `PointerToRawData` | `0x200` | Immediately after headers. |
| Section `PointerToRelocations` / `PointerToLinenumbers` / counts | `0` | No relocations or line numbers. |
| Section `Characteristics` | `0x40000040`: `CNT_INITIALIZED_DATA (0x40) \| MEM_READ (0x40000000)` | Read-only initialized resource data, matching the source `.rsrc`; no execute/write bits. |

### Loader requirements checked

- **eo-verity `PeResources.h` / `PeResources.cpp`**: requires a 64-byte DOS
  header with `MZ`, a PE signature, a valid PE32/PE32+ optional header, the
  resource data directory, a section table, and section raw ranges covering
  the resource RVA and data. Its `ReadDirectory` walks numeric entries at
  levels 0 and 1 and the first language entry at level 2, truncating resource
  keys to 16 bits — hence the writer's `u16::MAX` id limit. The test harness in
  `crates/eostudio-egf/tests/verification.rs` compiles this exact parser and
  compares every rebuilt bitmap byte-for-byte.
- **Windows PE/COFF loader (and the 0.0.28 client's `LoadLibraryA`)**: needs a
  valid PE32 image, section table and resource directory; a resource-only DLL
  with `AddressOfEntryPoint = 0` has no `DllMain`, no TLS directory and no
  imports to resolve. Keeping `RELOCS_STRIPPED` clear allows mapping at another
  base even though there are no relocation entries. `LoadLibraryExA` with flags
  35 (0.3.29K) only needs the resource directory.
- **Wine loader**: Wine's PE loader maps sections and does not verify the PE
  checksum for ordinary user-mode images. An actual `LoadLibraryA` /
  `LoadLibraryExA` run under Wine or Windows is checked by hand;
  the automated suite verifies our reader, eo-verity's parser, and
  `winedump -j resource`.

## Verification (`crates/eostudio-egf/tests/verification.rs`)

For all 25 test EGFs, each test run:

1. `read_egf` reads the original; `write_egf(read_egf(original).bitmaps)` is
   rebuilt; the rebuilt bytes are read back and must have identical ids and DIB
   bytes and an empty `dropped` list.
2. If `c++` and the eo-verity `PeResources.h`/`PeResources.cpp` are present,
   a small harness compiled into the target scratch directory loads every
   `RT_BITMAP` with `verity::res::PeResources` and its output is compared byte
   for byte with our DIBs.
3. If `winedump` is present, `winedump -j resource <rebuilt>` must exit 0 and
   list the same number of `BITMAP` resources as the original.

The 0.0.28 test EGFs have no named bitmaps, all bitmap resources use language
`0` except `gfx001.egf` id `101` (language `1043`), and the writer's default
language `0` is the most common one. A per-file size report is printed by the
verification test (`cargo test -p eostudio-egf --test verification -- --nocapture`).
