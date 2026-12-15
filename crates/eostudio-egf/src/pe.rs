//! Hardened PE resource reader and minimal PE writer for Endless Online EGF
//! graphics libraries.
//!
//! Reference: eo-verity `client/tools/assets/Egf.cpp:1-213` (`Pe`, `Entries`,
//! `KeyOf`, `BitmapResources`, `ReadResources`), `client/tools/assets/Egf.h:28-75`
//! and `platform/include/verity/res/PeResources.h` / `platform/src/res/PeResources.cpp`.
//! Every offset is checked before use and errors carry the byte offset; nothing
//! here panics on malformed input.
//!
//! The 0.0.28 EGF files are PE32 DLLs whose RT_BITMAP (type 2) resources hold
//! BITMAPINFOHEADER DIBs. EO Studio treats them as untrusted input and clean
//! output (DESIGN.md §4.7): [`read_egf`] returns only the bitmaps plus a list of
//! everything dropped, and [`write_egf`] writes a resource-only PE image.

use std::collections::BTreeSet;

const HIGH_BIT: u32 = 0x8000_0000;
const LOW_MASK: u32 = 0x7FFF_FFFF;
/// IMAGE_DIRECTORY_ENTRY_RESOURCE is data directory 2 (8 bytes each).
const RESOURCE_DIRECTORY_INDEX: usize = 2;
const RT_BITMAP_ID: u32 = 2;
/// The old M0 walker tolerates a little extra structure; the hardened reader
/// enforces exactly the three levels type -> id -> language.
const MAX_RESOURCE_DEPTH: usize = 8;

/// Maximum accepted input size; also the maximum size [`write_egf`] will emit.
pub const MAX_EGF_FILE_SIZE: usize = 64 * 1024 * 1024;
/// Maximum size of one resource's data block (256 MiB).
pub const MAX_RESOURCE_BYTES: usize = 256 * 1024 * 1024;
/// Maximum number of leaf resources (one per type/id/language data entry).
pub const MAX_RESOURCES: usize = 16_384;
/// Maximum width or absolute height of a bitmap DIB, in pixels.
pub const MAX_BITMAP_DIMENSION: i64 = 8192;
/// Maximum decoded pixel payload of one bitmap (8192 x 8192 x 4 bytes).
pub const MAX_BITMAP_PIXEL_BYTES: u64 = 256 * 1024 * 1024;
/// Windows' classic PE limit; also keeps section parsing bounded.
const MAX_PE_SECTIONS: usize = 96;
/// Total directory entries across the whole tree (types, ids and languages).
/// Three levels need at most about two entries per resource plus types.
const MAX_RESOURCE_ENTRIES: usize = MAX_RESOURCES * 4 + 1024;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EgfError {
    #[error("offset {offset:#x}: {message}")]
    Invalid { offset: usize, message: String },
    #[error("{message}")]
    InvalidInput { message: String },
}

fn invalid(offset: usize, message: impl Into<String>) -> EgfError {
    EgfError::Invalid {
        offset,
        message: message.into(),
    }
}

fn invalid_input(message: impl Into<String>) -> EgfError {
    EgfError::InvalidInput {
        message: message.into(),
    }
}

fn read_slice<'a>(
    data: &'a [u8],
    offset: usize,
    length: usize,
    what: &str,
) -> Result<&'a [u8], EgfError> {
    let end = offset
        .checked_add(length)
        .ok_or_else(|| invalid(offset, format!("{what}: offset overflows")))?;
    data.get(offset..end)
        .ok_or_else(|| invalid(offset, format!("{what}: lies past the end of the file")))
}

fn read_u16(data: &[u8], offset: usize, what: &str) -> Result<u16, EgfError> {
    let bytes = read_slice(data, offset, 2, what)?;
    let array: [u8; 2] = bytes
        .try_into()
        .map_err(|_| invalid(offset, format!("{what}: short read")))?;
    Ok(u16::from_le_bytes(array))
}

fn read_u32(data: &[u8], offset: usize, what: &str) -> Result<u32, EgfError> {
    let bytes = read_slice(data, offset, 4, what)?;
    let array: [u8; 4] = bytes
        .try_into()
        .map_err(|_| invalid(offset, format!("{what}: short read")))?;
    Ok(u32::from_le_bytes(array))
}

fn read_i32(data: &[u8], offset: usize, what: &str) -> Result<i32, EgfError> {
    read_u32(data, offset, what).map(|value| value as i32)
}

/// A resource directory key: a numeric id or a UTF-16 name (as Egf.cpp `ResourceKey`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ResourceKey {
    Id(u32),
    Name(Vec<u16>),
}

impl ResourceKey {
    pub fn label(&self) -> String {
        match self {
            ResourceKey::Id(id) => format!("id {id}"),
            ResourceKey::Name(name) => {
                let text: String = char::decode_utf16(name.iter().copied())
                    .map(|item| item.unwrap_or('\u{FFFD}'))
                    .collect();
                format!("name {text:?}")
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitmapResource {
    pub id: u32,
    pub data_offset: usize,
    pub size: u32,
    pub language_count: usize,
    pub header_size: u32,
    pub width: i32,
    pub height: i32,
    pub bit_depth: u16,
    pub compression: u32,
    /// Entries in the colour table: `biClrUsed`, or `1 << biBitCount` for <= 8-bit DIBs when it is 0.
    pub palette_entries: u32,
    /// Size of the colour table in bytes (`palette_entries * 4`).
    pub palette_bytes: u32,
}

impl BitmapResource {
    /// Returns the raw bytes of this RT_BITMAP resource from the EGF file.
    pub fn data<'a>(&self, file: &'a [u8]) -> Result<&'a [u8], EgfError> {
        let offset = self.data_offset;
        let length = usize::try_from(self.size)
            .map_err(|_| invalid(offset, "a bitmap size does not fit in usize"))?;
        read_slice(file, offset, length, "a bitmap resource")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeSection {
    pub name: String,
    pub virtual_size: u32,
    pub virtual_address: u32,
    pub raw_size: u32,
    pub raw_offset: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherResourceType {
    pub key: ResourceKey,
    pub item_count: usize,
}

/// Summary of one EGF file, as reported by the M0 survey walker [`inspect`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EgfInfo {
    pub machine: u16,
    pub entry_point: u32,
    pub sections: Vec<PeSection>,
    pub resource_rva: u32,
    pub resource_size: u32,
    /// IMAGE_DIRECTORY_ENTRY_IMPORT (index 1) when non-zero.
    pub import_directory: Option<(u32, u32)>,
    /// All non-zero data directories as `(index, rva, size)`.
    pub nonzero_directories: Vec<(usize, u32, u32)>,
    /// Bytes after the end of the last section's raw data.
    pub overlay_bytes: usize,
    pub bitmaps: Vec<BitmapResource>,
    /// Named entries under RT_BITMAP (none expected in the 0.0.28 client).
    pub named_bitmaps: Vec<Vec<u16>>,
    pub other_resource_types: Vec<OtherResourceType>,
}

/// The PE data directory names from the PE/COFF specification (indices 0..=14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataDirectoryKind {
    Export,
    Import,
    Exception,
    Security,
    Relocation,
    Debug,
    Architecture,
    GlobalPointer,
    Tls,
    LoadConfig,
    BoundImport,
    ImportAddressTable,
    DelayImport,
    ComDescriptor,
    /// A non-zero entry at an index this version does not name.
    Other(u32),
}

fn directory_kind(index: usize) -> DataDirectoryKind {
    match index {
        0 => DataDirectoryKind::Export,
        1 => DataDirectoryKind::Import,
        3 => DataDirectoryKind::Exception,
        4 => DataDirectoryKind::Security,
        5 => DataDirectoryKind::Relocation,
        6 => DataDirectoryKind::Debug,
        7 => DataDirectoryKind::Architecture,
        8 => DataDirectoryKind::GlobalPointer,
        9 => DataDirectoryKind::Tls,
        10 => DataDirectoryKind::LoadConfig,
        11 => DataDirectoryKind::BoundImport,
        12 => DataDirectoryKind::ImportAddressTable,
        13 => DataDirectoryKind::DelayImport,
        14 => DataDirectoryKind::ComDescriptor,
        other => DataDirectoryKind::Other(u32::try_from(other).unwrap_or(u32::MAX)),
    }
}

/// One piece of original EGF content that [`read_egf`] did not return as a
/// bitmap. These are the entries an import report shows to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DroppedContent {
    /// A section whose raw data is not just the active `.rsrc` section.
    /// `size` is the section's raw byte size.
    NonResourceSection { name: String, size: u32 },
    /// The original image had a non-zero AddressOfEntryPoint, so LoadLibraryA
    /// would have run code there.
    EntryPoint { rva: u32 },
    /// A non-zero data directory other than the resource directory itself.
    DataDirectory {
        kind: DataDirectoryKind,
        rva: u32,
        size: u32,
    },
    /// Trailing bytes after the last section's raw data.
    Overlay { bytes: usize },
    /// A non-RT_BITMAP resource type. `count` is its number of items
    /// (type-level directory entries) and `bytes` the total of all their data.
    ResourceType {
        key: ResourceKey,
        count: usize,
        bytes: usize,
    },
    /// A named (non-numeric) RT_BITMAP entry, which the game cannot look up by
    /// MAKEINTRESOURCE and we do not return in [`EgfContents::bitmaps`].
    NamedBitmap { name: Vec<u16>, bytes: usize },
}

/// The cleaned contents of an EGF read by [`read_egf`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EgfContents {
    /// `(resource id, DIB bytes)` sorted by id ascending.
    pub bitmaps: Vec<(u32, Vec<u8>)>,
    /// Sorted, unique numeric language ids seen in the resource tree.
    pub language_ids: Vec<u16>,
    /// Everything read but not returned as a bitmap.
    pub dropped: Vec<DroppedContent>,
}

/// Options for [`write_egf`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EgfWriteOptions {
    /// Resource language id written into the type/id/language tree. The 0.0.28
    /// EGFs use language 0 for 15,579 of 15,580 bitmaps (and 1043 once), so the
    /// default is 0.
    pub language_id: u16,
}

struct Pe {
    sections: Vec<PeSection>,
    section_spans: Vec<u64>,
    machine: u16,
    entry_point: u32,
    resource_rva: u32,
    resource_size: u32,
    resource_section_index: usize,
    import_directory: Option<(u32, u32)>,
    nonzero_directories: Vec<(usize, u32, u32)>,
    overlay_bytes: usize,
}

impl Pe {
    fn parse(data: &[u8]) -> Result<Self, EgfError> {
        if data.len() > MAX_EGF_FILE_SIZE {
            return Err(invalid(
                0,
                format!(
                    "file is {} bytes, over the {MAX_EGF_FILE_SIZE} byte EGF size cap",
                    data.len()
                ),
            ));
        }
        if data.len() < 0x40 {
            return Err(invalid(0, "not a PE file: DOS header is too short"));
        }
        if data.get(0..2) != Some(b"MZ") {
            return Err(invalid(0, "not a PE file: missing MZ signature"));
        }
        let pe_offset = read_u32(data, 0x3C, "the PE header offset")? as usize;
        let signature = read_slice(data, pe_offset, 4, "the PE signature")?;
        if signature != b"PE\0\0" {
            return Err(invalid(pe_offset, "not a PE file: bad PE signature"));
        }
        let machine = read_u16(data, pe_offset + 4, "the COFF header")?;
        let section_count = usize::from(read_u16(data, pe_offset + 6, "the COFF header")?);
        if section_count > MAX_PE_SECTIONS {
            return Err(invalid(
                pe_offset + 6,
                format!("section count {section_count} exceeds the limit of {MAX_PE_SECTIONS}"),
            ));
        }
        let optional_size = usize::from(read_u16(data, pe_offset + 20, "the COFF header")?);
        let optional_offset = pe_offset
            .checked_add(24)
            .ok_or_else(|| invalid(pe_offset, "the optional header offset overflows"))?;
        let optional_end = optional_offset
            .checked_add(optional_size)
            .ok_or_else(|| invalid(optional_offset, "the optional header size overflows"))?;
        if optional_end > data.len() {
            return Err(invalid(
                optional_offset,
                "the optional header lies past the end of the file",
            ));
        }
        if optional_size < 20 {
            return Err(invalid(
                optional_offset,
                "the optional header is too short for the entry point",
            ));
        }
        let magic = read_u16(data, optional_offset, "the optional header")?;
        let (directory_base, directory_count_offset) = match magic {
            0x10B => (96usize, 92usize),
            0x20B => (112usize, 108usize),
            _ => {
                return Err(invalid(
                    optional_offset,
                    format!("unsupported optional header magic {magic:#06x}"),
                ));
            }
        };
        if directory_base > optional_size {
            return Err(invalid(
                optional_offset,
                "the optional header is too short for the data directories",
            ));
        }
        let directories_offset = optional_offset
            .checked_add(directory_base)
            .ok_or_else(|| invalid(optional_offset, "the data directories offset overflows"))?;
        if directory_count_offset + 4 > optional_size {
            return Err(invalid(
                optional_offset,
                "the optional header is too short for NumberOfRvaAndSizes",
            ));
        }
        let number_of_rva = read_u32(
            data,
            optional_offset + directory_count_offset,
            "NumberOfRvaAndSizes",
        )? as usize;
        let available = (optional_size - directory_base) / 8;
        let directories_count = number_of_rva.min(available);
        let entry_point = read_u32(data, optional_offset + 16, "AddressOfEntryPoint")?;

        let section_table = optional_end;
        let section_bytes = section_count
            .checked_mul(40)
            .ok_or_else(|| invalid(section_table, "the section table size overflows"))?;
        let section_table_end = section_table
            .checked_add(section_bytes)
            .ok_or_else(|| invalid(section_table, "the section table offset overflows"))?;
        if section_table_end > data.len() {
            return Err(invalid(
                section_table,
                "the section table lies past the end of the file",
            ));
        }

        let mut sections: Vec<PeSection> = Vec::with_capacity(section_count);
        let mut section_spans: Vec<u64> = Vec::with_capacity(section_count);
        let mut file_end: u64 = 0;
        for index in 0..section_count {
            let at = section_table
                .checked_add(index * 40)
                .ok_or_else(|| invalid(section_table, "the section table offset overflows"))?;
            let name_bytes = read_slice(data, at, 8, "a section name")?;
            let name_end = name_bytes
                .iter()
                .position(|&byte| byte == 0)
                .unwrap_or(name_bytes.len());
            let name = String::from_utf8_lossy(&name_bytes[..name_end]).into_owned();
            let virtual_size = read_u32(data, at + 8, "a section header")?;
            let virtual_address = read_u32(data, at + 12, "a section header")?;
            let raw_size = read_u32(data, at + 16, "a section header")?;
            let raw_offset = read_u32(data, at + 20, "a section header")?;
            let raw_end = u64::from(raw_offset)
                .checked_add(u64::from(raw_size))
                .ok_or_else(|| invalid(at, "a section's raw data range overflows"))?;
            if raw_end > data.len() as u64 {
                return Err(invalid(
                    raw_offset as usize,
                    format!("section {name:?} raw data lies past the end of the file"),
                ));
            }
            let span = u64::from(virtual_size.max(raw_size));
            let virtual_end = u64::from(virtual_address)
                .checked_add(span)
                .ok_or_else(|| invalid(at, "a section's virtual range overflows"))?;
            if virtual_end > u64::from(u32::MAX) + 1 {
                return Err(invalid(
                    at,
                    format!("section {name:?} virtual range exceeds 32-bit RVA space"),
                ));
            }
            // Reject overlapping raw or virtual ranges: an RVA or file range
            // must map to exactly one section.
            for (previous_index, previous) in sections.iter().enumerate() {
                let previous_at = section_table
                    .checked_add(previous_index * 40)
                    .unwrap_or(section_table);
                let previous_span = section_spans[previous_index];
                let ranges_overlap = |a_start: u64, a_len: u64, b_start: u64, b_len: u64| {
                    a_len != 0
                        && b_len != 0
                        && a_start < b_start.saturating_add(b_len)
                        && b_start < a_start.saturating_add(a_len)
                };
                if ranges_overlap(
                    u64::from(raw_offset),
                    u64::from(raw_size),
                    u64::from(previous.raw_offset),
                    u64::from(previous.raw_size),
                ) {
                    return Err(invalid(
                        at,
                        format!(
                            "section {name:?} raw data overlaps section {:?}",
                            previous.name
                        ),
                    ));
                }
                if ranges_overlap(
                    u64::from(virtual_address),
                    span,
                    u64::from(previous.virtual_address),
                    previous_span,
                ) {
                    return Err(invalid(
                        previous_at,
                        format!(
                            "section {name:?} virtual range overlaps section {:?}",
                            previous.name
                        ),
                    ));
                }
            }
            file_end = file_end.max(raw_end);
            sections.push(PeSection {
                name,
                virtual_size,
                virtual_address,
                raw_size,
                raw_offset,
            });
            section_spans.push(span);
        }

        let mut nonzero_directories = Vec::new();
        for index in 0..directories_count {
            let at = directories_offset
                .checked_add(index * 8)
                .ok_or_else(|| invalid(directories_offset, "a data directory offset overflows"))?;
            let rva = read_u32(data, at, "a data directory")?;
            let size = read_u32(data, at + 4, "a data directory")?;
            if rva != 0 || size != 0 {
                nonzero_directories.push((index, rva, size));
            }
        }
        let resource_entry_offset = directories_offset + RESOURCE_DIRECTORY_INDEX * 8;
        let (resource_rva, resource_size) = directory_at(
            data,
            directories_offset,
            directories_count,
            RESOURCE_DIRECTORY_INDEX,
        )?;
        if resource_rva == 0 || resource_size == 0 {
            return Err(invalid(
                resource_entry_offset,
                "no resource directory in the optional header",
            ));
        }
        let import_directory = match directory_at(data, directories_offset, directories_count, 1)? {
            (0, 0) => None,
            (rva, size) => Some((rva, size)),
        };

        // Map the resource directory into its section and keep every resource
        // offset inside that section's file and virtual extent.
        let mut resource_section_index = None;
        for (index, (section, span)) in sections.iter().zip(section_spans.iter()).enumerate() {
            let start = u64::from(section.virtual_address);
            if u64::from(resource_rva) >= start
                && u64::from(resource_rva) < start.saturating_add(*span)
            {
                resource_section_index = Some(index);
                break;
            }
        }
        let resource_section_index = resource_section_index.ok_or_else(|| {
            invalid(
                resource_entry_offset,
                format!("resource directory RVA {resource_rva:#x} is in no section"),
            )
        })?;
        let section = &sections[resource_section_index];
        let delta = u64::from(resource_rva) - u64::from(section.virtual_address);
        if delta >= u64::from(section.raw_size) {
            return Err(invalid(
                resource_entry_offset,
                format!(
                    "resource directory RVA {resource_rva:#x} is not backed by section {:?} raw data",
                    section.name
                ),
            ));
        }
        let resource_base = u64::from(section.raw_offset) + delta;
        let resource_end = resource_base
            .checked_add(u64::from(resource_size))
            .ok_or_else(|| {
                invalid(
                    resource_entry_offset,
                    "the resource directory size overflows",
                )
            })?;
        let section_raw_end = u64::from(section.raw_offset) + u64::from(section.raw_size);
        if resource_end > data.len() as u64 || resource_end > section_raw_end {
            return Err(invalid(
                resource_entry_offset,
                "the resource directory lies past the end of its section or the file",
            ));
        }
        let overlay_bytes = (data.len() as u64).saturating_sub(file_end) as usize;

        Ok(Self {
            sections,
            section_spans,
            machine,
            entry_point,
            resource_rva,
            resource_size,
            resource_section_index,
            import_directory,
            nonzero_directories,
            overlay_bytes,
        })
    }

    fn offset_of(&self, data: &[u8], rva: u64) -> Result<usize, EgfError> {
        for (section, span) in self.sections.iter().zip(self.section_spans.iter()) {
            let start = u64::from(section.virtual_address);
            let end = start
                .checked_add(*span)
                .ok_or_else(|| invalid(0, "a section virtual range overflows"))?;
            if rva >= start && rva < end {
                let offset = u64::from(section.raw_offset) + (rva - start);
                if offset >= data.len() as u64 {
                    return Err(invalid(
                        offset as usize,
                        "an address maps past the end of the file",
                    ));
                }
                return usize::try_from(offset)
                    .map_err(|_| invalid(offset as usize, "an address does not fit in usize"));
            }
        }
        Err(invalid(0, format!("RVA {rva:#x} is in no section")))
    }

    /// Hardened RVA mapping used by [`read_egf`]: the RVA must fall inside a
    /// section's raw data, and the error points at the field that named it.
    fn map_rva(
        &self,
        data: &[u8],
        rva: u32,
        context_offset: usize,
    ) -> Result<(usize, usize), EgfError> {
        for (index, section) in self.sections.iter().enumerate() {
            let start = u64::from(section.virtual_address);
            let rva64 = u64::from(rva);
            if rva64 >= start && rva64 < start.saturating_add(u64::from(section.raw_size)) {
                let delta = rva64 - start;
                let offset = u64::from(section.raw_offset) + delta;
                if offset < data.len() as u64 {
                    let offset = usize::try_from(offset)
                        .map_err(|_| invalid(context_offset, "an address does not fit in usize"))?;
                    return Ok((index, offset));
                }
                return Err(invalid(
                    context_offset,
                    format!("RVA {rva:#x} maps past the end of the file"),
                ));
            }
        }
        Err(invalid(
            context_offset,
            format!("RVA {rva:#x} is in no section's raw data"),
        ))
    }

    fn resource_base(&self, data: &[u8]) -> Result<usize, EgfError> {
        self.offset_of(data, u64::from(self.resource_rva))
    }
}

fn directory_at(
    data: &[u8],
    directories_offset: usize,
    directories_count: usize,
    index: usize,
) -> Result<(u32, u32), EgfError> {
    if index >= directories_count {
        return Ok((0, 0));
    }
    let at = directories_offset
        .checked_add(index * 8)
        .ok_or_else(|| invalid(directories_offset, "a data directory offset overflows"))?;
    Ok((
        read_u32(data, at, "a data directory")?,
        read_u32(data, at + 4, "a data directory")?,
    ))
}

// ---------------------------------------------------------------------------
// M0 survey walker (kept for `inspect` and the CLI survey command).
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct DirEntry {
    key: u32,
    target: u32,
}

fn read_entries(
    data: &[u8],
    base: usize,
    directory: usize,
    visited: &mut BTreeSet<usize>,
    depth: usize,
) -> Result<Vec<DirEntry>, EgfError> {
    if depth > MAX_RESOURCE_DEPTH {
        return Err(invalid(base, "resource directory nesting is too deep"));
    }
    if !visited.insert(directory) {
        return Err(invalid(
            base.saturating_add(directory),
            "resource directory cycle detected",
        ));
    }
    let at = base
        .checked_add(directory)
        .ok_or_else(|| invalid(base, "a resource directory offset overflows"))?;
    let named = usize::from(read_u16(data, at + 12, "a resource directory")?);
    let ids = usize::from(read_u16(data, at + 14, "a resource directory")?);
    let count = named
        .checked_add(ids)
        .ok_or_else(|| invalid(at, "a resource directory entry count overflows"))?;
    let entries_size = count
        .checked_mul(8)
        .ok_or_else(|| invalid(at, "a resource directory entry table size overflows"))?;
    let _ = read_slice(data, at, 16 + entries_size, "a resource directory")?;
    let mut entries = Vec::with_capacity(count.min(MAX_RESOURCE_ENTRIES));
    for index in 0..count {
        let entry_at = at
            .checked_add(16 + index * 8)
            .ok_or_else(|| invalid(at, "a resource directory entry offset overflows"))?;
        entries.push(DirEntry {
            key: read_u32(data, entry_at, "a resource directory entry")?,
            target: read_u32(data, entry_at + 4, "a resource directory entry")?,
        });
    }
    Ok(entries)
}

fn key_of(data: &[u8], base: usize, key: u32) -> Result<ResourceKey, EgfError> {
    if (key & HIGH_BIT) == 0 {
        return Ok(ResourceKey::Id(key));
    }
    let relative = (key & LOW_MASK) as usize;
    let at = base
        .checked_add(relative)
        .ok_or_else(|| invalid(base, "a resource name offset overflows"))?;
    let length = usize::from(read_u16(data, at, "a resource name")?);
    let bytes = length
        .checked_mul(2)
        .ok_or_else(|| invalid(at, "a resource name length overflows"))?;
    let name_bytes = read_slice(data, at + 2, bytes, "a resource name")?;
    let mut name = Vec::with_capacity(length);
    let (chunks, _) = name_bytes.as_chunks::<2>();
    for chunk in chunks {
        name.push(u16::from_le_bytes(*chunk));
    }
    Ok(ResourceKey::Name(name))
}

fn parse_bitmap(
    data: &[u8],
    id: u32,
    data_offset: usize,
    size: u32,
    language_count: usize,
) -> Result<BitmapResource, EgfError> {
    let size_usize = usize::try_from(size)
        .map_err(|_| invalid(data_offset, "a bitmap size does not fit in usize"))?;
    let dib = read_slice(data, data_offset, size_usize, "a bitmap resource")?;
    if dib.len() < 40 {
        return Err(invalid(
            data_offset,
            format!("bitmap {id}: BITMAPINFOHEADER is shorter than 40 bytes"),
        ));
    }
    let header_size = read_u32(dib, 0, "a BITMAPINFOHEADER")?;
    if header_size < 40 {
        return Err(invalid(
            data_offset,
            format!("bitmap {id}: unsupported DIB header size {header_size}"),
        ));
    }
    if header_size as usize > dib.len() {
        return Err(invalid(
            data_offset,
            format!("bitmap {id}: DIB header lies past the resource"),
        ));
    }
    let width = read_i32(dib, 4, "a BITMAPINFOHEADER")?;
    let height = read_i32(dib, 8, "a BITMAPINFOHEADER")?;
    let bit_depth = read_u16(dib, 14, "a BITMAPINFOHEADER")?;
    let compression = read_u32(dib, 16, "a BITMAPINFOHEADER")?;
    let colors_used = read_u32(dib, 32, "a BITMAPINFOHEADER")?;
    let palette_entries = if colors_used != 0 {
        colors_used
    } else if bit_depth <= 8 {
        1u32.checked_shl(u32::from(bit_depth))
            .ok_or_else(|| invalid(data_offset, "a bitmap palette size overflows"))?
    } else {
        0
    };
    let palette_bytes = palette_entries
        .checked_mul(4)
        .ok_or_else(|| invalid(data_offset, "a bitmap palette byte size overflows"))?;
    Ok(BitmapResource {
        id,
        data_offset,
        size,
        language_count,
        header_size,
        width,
        height,
        bit_depth,
        compression,
        palette_entries,
        palette_bytes,
    })
}

fn read_data_entry(
    data: &[u8],
    pe: &Pe,
    base: usize,
    target: u32,
) -> Result<(usize, u32), EgfError> {
    if (target & HIGH_BIT) != 0 {
        return Err(invalid(
            base.saturating_add((target & LOW_MASK) as usize),
            "a resource data entry is unexpectedly a directory",
        ));
    }
    let entry_offset = base
        .checked_add(target as usize)
        .ok_or_else(|| invalid(base, "a resource data entry offset overflows"))?;
    let rva = read_u32(data, entry_offset, "a resource data entry")?;
    let size = read_u32(data, entry_offset + 4, "a resource data entry")?;
    let file_offset = pe.offset_of(data, u64::from(rva))?;
    let size_usize = usize::try_from(size)
        .map_err(|_| invalid(file_offset, "a resource size does not fit in usize"))?;
    let _ = read_slice(data, file_offset, size_usize, "a resource data block")?;
    Ok((file_offset, size))
}

/// Reads a PE resource-only EGF file and summarises its bitmaps and any
/// unexpected content. All offsets are bounds-checked.
pub fn inspect(data: &[u8]) -> Result<EgfInfo, EgfError> {
    let pe = Pe::parse(data)?;
    let base = pe.resource_base(data)?;
    let mut visited = BTreeSet::new();
    let top_entries = read_entries(data, base, 0, &mut visited, 0)?;

    let mut bitmaps = Vec::new();
    let mut named_bitmaps = Vec::new();
    let mut other_resource_types = Vec::new();

    for type_entry in top_entries {
        let type_key = key_of(data, base, type_entry.key)?;
        if (type_entry.target & HIGH_BIT) == 0 {
            return Err(invalid(
                base,
                format!("resource type {} is not a directory", type_key.label()),
            ));
        }
        let type_dir = (type_entry.target & LOW_MASK) as usize;
        let type_entries = read_entries(data, base, type_dir, &mut visited, 1)?;
        if type_key == ResourceKey::Id(RT_BITMAP_ID) {
            for id_entry in type_entries {
                let id_key = key_of(data, base, id_entry.key)?;
                if (id_entry.target & HIGH_BIT) == 0 {
                    return Err(invalid(
                        base,
                        format!("bitmap resource {} is not a directory", id_key.label()),
                    ));
                }
                let id_dir = (id_entry.target & LOW_MASK) as usize;
                let languages = read_entries(data, base, id_dir, &mut visited, 2)?;
                if languages.is_empty() {
                    continue;
                }
                let language_count = languages.len();
                let mut first_data = None;
                for (index, language) in languages.iter().enumerate() {
                    let (offset, size) = read_data_entry(data, &pe, base, language.target)?;
                    if index == 0 {
                        first_data = Some((offset, size));
                    }
                }
                let Some((offset, size)) = first_data else {
                    continue;
                };
                match id_key {
                    ResourceKey::Id(id) => {
                        bitmaps.push(parse_bitmap(data, id, offset, size, language_count)?);
                    }
                    ResourceKey::Name(name) => named_bitmaps.push(name),
                }
            }
        } else {
            other_resource_types.push(OtherResourceType {
                key: type_key,
                item_count: type_entries.len(),
            });
        }
    }

    Ok(EgfInfo {
        machine: pe.machine,
        entry_point: pe.entry_point,
        sections: pe.sections,
        resource_rva: pe.resource_rva,
        resource_size: pe.resource_size,
        import_directory: pe.import_directory,
        nonzero_directories: pe.nonzero_directories,
        overlay_bytes: pe.overlay_bytes,
        bitmaps,
        named_bitmaps,
        other_resource_types,
    })
}

// ---------------------------------------------------------------------------
// M2.2 hardened reader
// ---------------------------------------------------------------------------

struct TreeEntry {
    key: ResourceKey,
    target: u32,
    entry_offset: usize,
}

struct TreeReader<'a> {
    data: &'a [u8],
    pe: &'a Pe,
    base: usize,
    resource_size: usize,
    visited: BTreeSet<usize>,
    metadata: Vec<(usize, usize)>,
    data_ranges: Vec<(usize, usize, usize)>,
    languages: BTreeSet<u16>,
    leaf_count: usize,
    entry_count: usize,
}

impl<'a> TreeReader<'a> {
    fn new(data: &'a [u8], pe: &'a Pe) -> Result<Self, EgfError> {
        let section = pe
            .sections
            .get(pe.resource_section_index)
            .ok_or_else(|| invalid(0, "the resource section index is out of range"))?;
        let base = usize::try_from(
            u64::from(section.raw_offset)
                + (u64::from(pe.resource_rva) - u64::from(section.virtual_address)),
        )
        .map_err(|_| invalid(0, "the resource base does not fit in usize"))?;
        Ok(Self {
            data,
            pe,
            base,
            resource_size: pe.resource_size as usize,
            visited: BTreeSet::new(),
            metadata: Vec::new(),
            data_ranges: Vec::new(),
            languages: BTreeSet::new(),
            leaf_count: 0,
            entry_count: 0,
        })
    }

    fn rel_to_file(&self, rel: usize, context: usize, what: &str) -> Result<usize, EgfError> {
        let end = rel
            .checked_add(1)
            .ok_or_else(|| invalid(context, format!("{what}: offset overflows")))?;
        if end > self.resource_size {
            return Err(invalid(
                self.base.saturating_add(rel),
                format!("{what}: lies outside the resource section"),
            ));
        }
        self.base
            .checked_add(rel)
            .ok_or_else(|| invalid(context, format!("{what}: file offset overflows")))
    }

    fn rel_slice(
        &self,
        rel: usize,
        len: usize,
        context: usize,
        what: &str,
    ) -> Result<usize, EgfError> {
        let end = rel
            .checked_add(len)
            .ok_or_else(|| invalid(context, format!("{what}: offset overflows")))?;
        if end > self.resource_size {
            return Err(invalid(
                context,
                format!(
                    "{what}: range {rel:#x}..{end:#x} lies outside the {:#x}-byte resource section",
                    self.resource_size
                ),
            ));
        }
        self.base
            .checked_add(rel)
            .ok_or_else(|| invalid(context, format!("{what}: file offset overflows")))
    }

    fn add_metadata(&mut self, start: usize, end: usize) {
        if end > start {
            self.metadata.push((start, end));
        }
    }

    fn read_key(&mut self, raw: u32, entry_offset: usize) -> Result<ResourceKey, EgfError> {
        if (raw & HIGH_BIT) == 0 {
            return Ok(ResourceKey::Id(raw));
        }
        let rel = (raw & LOW_MASK) as usize;
        let at = self.rel_to_file(rel, entry_offset, "a resource name")?;
        if rel
            .checked_add(2)
            .is_none_or(|end| end > self.resource_size)
        {
            return Err(invalid(
                entry_offset,
                "a resource name lies outside the resource section",
            ));
        }
        let length = usize::from(read_u16(self.data, at, "a resource name")?);
        let bytes = length
            .checked_mul(2)
            .ok_or_else(|| invalid(at, "a resource name length overflows"))?;
        let name_at = self.rel_slice(rel + 2, bytes, entry_offset, "a resource name")?;
        self.add_metadata(at, name_at + bytes);
        let name_bytes = read_slice(self.data, name_at, bytes, "a resource name")?;
        let mut name = Vec::with_capacity(length);
        let (chunks, _) = name_bytes.as_chunks::<2>();
        for chunk in chunks {
            name.push(u16::from_le_bytes(*chunk));
        }
        Ok(ResourceKey::Name(name))
    }

    fn read_entries(
        &mut self,
        dir_rel: usize,
        level: usize,
        reference_offset: usize,
    ) -> Result<Vec<TreeEntry>, EgfError> {
        if level > 2 {
            return Err(invalid(
                reference_offset,
                "resource directory nesting deeper than type/id/language",
            ));
        }
        let dir_file = self.rel_slice(dir_rel, 16, reference_offset, "a resource directory")?;
        if !self.visited.insert(dir_rel) {
            return Err(invalid(
                dir_file,
                "resource directory cycle or shared directory detected",
            ));
        }
        let named = usize::from(read_u16(self.data, dir_file + 12, "a resource directory")?);
        let ids = usize::from(read_u16(self.data, dir_file + 14, "a resource directory")?);
        let count = named
            .checked_add(ids)
            .ok_or_else(|| invalid(dir_file, "a resource directory entry count overflows"))?;
        if count > MAX_RESOURCES {
            return Err(invalid(
                dir_file,
                format!(
                    "resource directory has {count} entries, over the {MAX_RESOURCES} resource limit"
                ),
            ));
        }
        let table_size = 16usize
            .checked_add(
                count
                    .checked_mul(8)
                    .ok_or_else(|| invalid(dir_file, "a resource directory size overflows"))?,
            )
            .ok_or_else(|| invalid(dir_file, "a resource directory size overflows"))?;
        let _ = self.rel_slice(
            dir_rel,
            table_size,
            reference_offset,
            "a resource directory",
        )?;
        self.add_metadata(dir_file, dir_file + table_size);
        self.entry_count = self
            .entry_count
            .checked_add(count)
            .ok_or_else(|| invalid(dir_file, "the resource entry count overflows"))?;
        if self.entry_count > MAX_RESOURCE_ENTRIES {
            return Err(invalid(
                dir_file,
                format!("resource tree has more than {MAX_RESOURCE_ENTRIES} directory entries"),
            ));
        }

        let mut keys = BTreeSet::new();
        let mut entries = Vec::with_capacity(count.min(MAX_RESOURCES));
        for index in 0..count {
            let entry_file = dir_file
                .checked_add(16 + index * 8)
                .ok_or_else(|| invalid(dir_file, "a resource directory entry offset overflows"))?;
            let raw_key = read_u32(self.data, entry_file, "a resource directory entry")?;
            let target = read_u32(self.data, entry_file + 4, "a resource directory entry")?;
            let is_named = (raw_key & HIGH_BIT) != 0;
            if index < named && !is_named {
                return Err(invalid(
                    entry_file,
                    "a named resource entry has a numeric key",
                ));
            }
            if index >= named && is_named {
                return Err(invalid(
                    entry_file,
                    "an integer resource entry has a named key",
                ));
            }
            let key = self.read_key(raw_key, entry_file)?;
            if !keys.insert(key.clone()) {
                return Err(invalid(
                    entry_file,
                    format!("duplicate resource key {} in one directory", key.label()),
                ));
            }
            entries.push(TreeEntry {
                key,
                target,
                entry_offset: entry_file,
            });
        }
        Ok(entries)
    }

    fn record_language_key(&mut self, key: &ResourceKey, offset: usize) -> Result<(), EgfError> {
        if let ResourceKey::Id(id) = key {
            let id = u16::try_from(*id).map_err(|_| {
                invalid(
                    offset,
                    format!("language id {id} does not fit in a 16-bit language id"),
                )
            })?;
            self.languages.insert(id);
        }
        Ok(())
    }

    fn read_data_entry(
        &mut self,
        target: u32,
        language_entry_offset: usize,
    ) -> Result<(usize, usize, usize), EgfError> {
        if (target & HIGH_BIT) != 0 {
            return Err(invalid(
                language_entry_offset,
                "a resource language entry points to a directory",
            ));
        }
        let rel = target as usize;
        let entry_file = self.rel_slice(rel, 16, language_entry_offset, "a resource data entry")?;
        self.add_metadata(entry_file, entry_file + 16);
        let rva = read_u32(self.data, entry_file, "a resource data entry")?;
        let size = read_u32(self.data, entry_file + 4, "a resource data entry")?;
        if u64::from(size) > MAX_RESOURCE_BYTES as u64 {
            return Err(invalid(
                entry_file,
                format!(
                    "resource data size {size} bytes exceeds the {MAX_RESOURCE_BYTES} byte limit"
                ),
            ));
        }
        let (section_index, data_offset) = self.pe.map_rva(self.data, rva, entry_file)?;
        if section_index != self.pe.resource_section_index {
            return Err(invalid(
                entry_file,
                format!("resource data RVA {rva:#x} is outside the resource section"),
            ));
        }
        let data_end = data_offset
            .checked_add(size as usize)
            .ok_or_else(|| invalid(entry_file, "a resource data range overflows"))?;
        let resource_end = self
            .base
            .checked_add(self.resource_size)
            .ok_or_else(|| invalid(entry_file, "the resource section range overflows"))?;
        if data_offset < self.base || data_end > resource_end || data_end > self.data.len() {
            return Err(invalid(
                entry_file,
                format!(
                    "resource data {data_offset:#x}..{data_end:#x} lies outside the resource section"
                ),
            ));
        }
        self.leaf_count = self
            .leaf_count
            .checked_add(1)
            .ok_or_else(|| invalid(entry_file, "the resource count overflows"))?;
        if self.leaf_count > MAX_RESOURCES {
            return Err(invalid(
                entry_file,
                format!("resource count exceeds the {MAX_RESOURCES} resource limit"),
            ));
        }
        if size != 0 {
            self.data_ranges.push((data_offset, data_end, entry_file));
        }
        Ok((data_offset, size as usize, entry_file))
    }

    fn check_ranges(&self) -> Result<(), EgfError> {
        let mut ranges = self.data_ranges.clone();
        ranges.sort_unstable_by_key(|range| range.0);
        let mut previous_end = 0usize;
        for (start, end, offset) in &ranges {
            if *start < previous_end {
                return Err(invalid(
                    *offset,
                    format!("resource data range {start:#x}..{end:#x} overlaps another resource"),
                ));
            }
            previous_end = *end;
        }

        let mut metadata = self.metadata.clone();
        metadata.sort_unstable_by_key(|range| range.0);
        let mut merged: Vec<(usize, usize)> = Vec::with_capacity(metadata.len());
        for (start, end) in metadata {
            if let Some(last) = merged.last_mut()
                && start <= last.1
            {
                last.1 = last.1.max(end);
                continue;
            }
            merged.push((start, end));
        }
        let mut next_meta = 0usize;
        for (start, end, offset) in &ranges {
            while next_meta < merged.len() && merged[next_meta].1 <= *start {
                next_meta += 1;
            }
            if let Some(&(meta_start, meta_end)) = merged.get(next_meta)
                && meta_start < *end
                && *start < meta_end
            {
                return Err(invalid(
                    *offset,
                    format!(
                        "resource data range {start:#x}..{end:#x} overlaps resource directory metadata"
                    ),
                ));
            }
        }
        Ok(())
    }
}

fn validate_dib(data: &[u8], data_offset: usize, size: usize, id: u32) -> Result<(), EgfError> {
    let dib = read_slice(data, data_offset, size, "a bitmap resource")?;
    if dib.len() < 40 {
        return Err(invalid(
            data_offset,
            format!("bitmap {id}: BITMAPINFOHEADER is shorter than 40 bytes"),
        ));
    }
    let header_size = read_u32(data, data_offset, "a BITMAPINFOHEADER")?;
    if header_size < 40 {
        return Err(invalid(
            data_offset,
            format!("bitmap {id}: unsupported DIB header size {header_size}"),
        ));
    }
    if header_size as usize > dib.len() {
        return Err(invalid(
            data_offset,
            format!("bitmap {id}: DIB header lies past the resource"),
        ));
    }
    let width = read_i32(data, data_offset + 4, "a BITMAPINFOHEADER")?;
    let height = read_i32(data, data_offset + 8, "a BITMAPINFOHEADER")?;
    if width <= 0 {
        return Err(invalid(
            data_offset + 4,
            format!("bitmap {id}: width {width} is not positive"),
        ));
    }
    if height == 0 {
        return Err(invalid(
            data_offset + 8,
            format!("bitmap {id}: height is zero"),
        ));
    }
    let abs_height = i64::from(height).abs();
    if i64::from(width) > MAX_BITMAP_DIMENSION || abs_height > MAX_BITMAP_DIMENSION {
        return Err(invalid(
            data_offset + 4,
            format!(
                "bitmap {id}: dimensions {width}x{height} exceed the {MAX_BITMAP_DIMENSION} pixel limit"
            ),
        ));
    }
    let bit_depth = read_u16(data, data_offset + 14, "a BITMAPINFOHEADER")?;
    if !matches!(bit_depth, 1 | 2 | 4 | 8 | 16 | 24 | 32) {
        return Err(invalid(
            data_offset + 14,
            format!("bitmap {id}: unsupported bit depth {bit_depth}"),
        ));
    }
    let pixel_bytes = u64::try_from(width)
        .ok()
        .and_then(|w| w.checked_mul(abs_height as u64))
        .and_then(|pixels| pixels.checked_mul(u64::from(bit_depth)))
        .map(|bits| bits.div_ceil(8))
        .ok_or_else(|| invalid(data_offset, format!("bitmap {id}: pixel size overflows")))?;
    if pixel_bytes > MAX_BITMAP_PIXEL_BYTES {
        return Err(invalid(
            data_offset,
            format!(
                "bitmap {id}: {pixel_bytes} pixel bytes exceed the {MAX_BITMAP_PIXEL_BYTES} byte limit"
            ),
        ));
    }
    Ok(())
}

/// Reads an EGF file and returns only its RT_BITMAP resources plus a list of
/// everything else in the file that was dropped.
///
/// The reader rejects files over [`MAX_EGF_FILE_SIZE`], more than
/// [`MAX_RESOURCES`] resources, more than 256 MiB in one resource, resource
/// directory cycles or shared directories, malformed depths, out-of-section
/// entries, duplicate directory keys (including duplicate type+id+language),
/// overlapping resource data ranges, and overlapping data/metadata.
/// Multiple distinct language entries for one bitmap id are allowed; the first
/// language entry in directory order wins, matching `FindResource`.
pub fn read_egf(data: &[u8]) -> Result<EgfContents, EgfError> {
    let pe = Pe::parse(data)?;
    let mut reader = TreeReader::new(data, &pe)?;

    let mut dropped = Vec::new();
    for (index, section) in pe.sections.iter().enumerate() {
        if index != pe.resource_section_index || section.name != ".rsrc" {
            dropped.push(DroppedContent::NonResourceSection {
                name: section.name.clone(),
                size: section.raw_size,
            });
        }
    }
    if pe.entry_point != 0 {
        dropped.push(DroppedContent::EntryPoint {
            rva: pe.entry_point,
        });
    }
    for &(index, rva, size) in &pe.nonzero_directories {
        if index == RESOURCE_DIRECTORY_INDEX {
            continue;
        }
        dropped.push(DroppedContent::DataDirectory {
            kind: directory_kind(index),
            rva,
            size,
        });
    }
    if pe.overlay_bytes != 0 {
        dropped.push(DroppedContent::Overlay {
            bytes: pe.overlay_bytes,
        });
    }

    let mut bitmaps = Vec::new();
    let top_entries = reader.read_entries(0, 0, 0)?;
    for type_entry in top_entries {
        if (type_entry.target & HIGH_BIT) == 0 {
            return Err(invalid(
                type_entry.entry_offset,
                format!(
                    "resource type {} is not a directory",
                    type_entry.key.label()
                ),
            ));
        }
        let type_dir = (type_entry.target & LOW_MASK) as usize;
        let type_entries = reader.read_entries(type_dir, 1, type_entry.entry_offset)?;
        if type_entry.key == ResourceKey::Id(RT_BITMAP_ID) {
            for id_entry in type_entries {
                if (id_entry.target & HIGH_BIT) == 0 {
                    return Err(invalid(
                        id_entry.entry_offset,
                        format!(
                            "bitmap resource {} is not a directory",
                            id_entry.key.label()
                        ),
                    ));
                }
                let id_dir = (id_entry.target & LOW_MASK) as usize;
                let languages = reader.read_entries(id_dir, 2, id_entry.entry_offset)?;
                let mut first_data = None;
                let mut bytes = 0usize;
                for (index, language) in languages.iter().enumerate() {
                    reader.record_language_key(&language.key, language.entry_offset)?;
                    let (offset, size, _) =
                        reader.read_data_entry(language.target, language.entry_offset)?;
                    bytes = bytes.checked_add(size).ok_or_else(|| {
                        invalid(
                            language.entry_offset,
                            "a resource's total data size overflows",
                        )
                    })?;
                    if index == 0 {
                        first_data = Some((offset, size));
                    }
                }
                let Some((offset, size)) = first_data else {
                    continue;
                };
                match id_entry.key {
                    ResourceKey::Id(id) => {
                        validate_dib(data, offset, size, id)?;
                        let dib = read_slice(data, offset, size, "a bitmap resource")?;
                        bitmaps.push((id, dib.to_vec()));
                    }
                    ResourceKey::Name(name) => {
                        dropped.push(DroppedContent::NamedBitmap { name, bytes });
                    }
                }
            }
        } else {
            let mut count = 0usize;
            let mut bytes = 0usize;
            for id_entry in type_entries {
                if (id_entry.target & HIGH_BIT) == 0 {
                    return Err(invalid(
                        id_entry.entry_offset,
                        format!("resource {} is not a directory", id_entry.key.label()),
                    ));
                }
                count += 1;
                let id_dir = (id_entry.target & LOW_MASK) as usize;
                let languages = reader.read_entries(id_dir, 2, id_entry.entry_offset)?;
                for language in languages {
                    reader.record_language_key(&language.key, language.entry_offset)?;
                    let (_, size, _) =
                        reader.read_data_entry(language.target, language.entry_offset)?;
                    bytes = bytes.checked_add(size).ok_or_else(|| {
                        invalid(
                            language.entry_offset,
                            "a resource type's data size overflows",
                        )
                    })?;
                }
            }
            dropped.push(DroppedContent::ResourceType {
                key: type_entry.key,
                count,
                bytes,
            });
        }
    }

    reader.check_ranges()?;
    bitmaps.sort_by_key(|(id, _)| *id);
    let language_ids: Vec<u16> = reader.languages.iter().copied().collect();
    Ok(EgfContents {
        bitmaps,
        language_ids,
        dropped,
    })
}

// ---------------------------------------------------------------------------
// M2.3 minimal writer
// ---------------------------------------------------------------------------

const PE_OFFSET: usize = 0x80;
const OPTIONAL_HEADER_OFFSET: usize = PE_OFFSET + 4 + 20;
const OPTIONAL_HEADER_SIZE: usize = 0xE0;
const SECTION_TABLE_OFFSET: usize = OPTIONAL_HEADER_OFFSET + OPTIONAL_HEADER_SIZE;
const FILE_ALIGNMENT: usize = 0x200;
const SECTION_ALIGNMENT: u32 = 0x1000;
const SECTION_RVA: u32 = 0x1000;
const IMAGE_BASE: u32 = 0x1000_0000;
const IMAGE_FILE_MACHINE_I386: u16 = 0x014C;
const IMAGE_FILE_EXECUTABLE_IMAGE: u16 = 0x0002;
const IMAGE_FILE_LINE_NUMS_STRIPPED: u16 = 0x0004;
const IMAGE_FILE_LOCAL_SYMS_STRIPPED: u16 = 0x0008;
const IMAGE_FILE_32BIT_MACHINE: u16 = 0x0100;
const IMAGE_FILE_DLL: u16 = 0x2000;
const IMAGE_SUBSYSTEM_WINDOWS_GUI: u16 = 2;
const IMAGE_SCN_CNT_INITIALIZED_DATA: u32 = 0x0000_0040;
const IMAGE_SCN_MEM_READ: u32 = 0x4000_0000;

const DOS_STUB_CODE: [u8; 14] = [
    0x0e, 0x1f, 0xba, 0x0e, 0x00, 0xb4, 0x09, 0xcd, 0x21, 0xb8, 0x01, 0x4c, 0xcd, 0x21,
];
const DOS_STUB_MESSAGE: &[u8] = b"This program cannot be run in DOS mode.\r\r\n$";

fn align_up(value: usize, alignment: usize) -> Result<usize, EgfError> {
    if alignment == 0 {
        return Err(invalid_input("alignment must not be zero"));
    }
    let mask = alignment - 1;
    value
        .checked_add(mask)
        .map(|rounded| rounded & !mask)
        .ok_or_else(|| invalid_input("size overflows while aligning"))
}

fn to_u32(value: usize, what: &str) -> Result<u32, EgfError> {
    u32::try_from(value).map_err(|_| invalid_input(format!("{what} does not fit in 32 bits")))
}

fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn build_resource_section(
    bitmaps: &[&(u32, Vec<u8>)],
    language_id: u16,
    section_rva: u32,
) -> Result<Vec<u8>, EgfError> {
    if bitmaps.is_empty() {
        // A root directory with no entries, padded to the 8-byte convention.
        return Ok(vec![0u8; 16]);
    }
    let count = bitmaps.len();
    let root_at = 0usize;
    let type_at = 24usize; // root directory: 16 bytes + one 8-byte entry
    let type_size = 16 + count * 8;
    let mut language_dirs_at = Vec::with_capacity(count);
    let mut cursor = type_at + type_size;
    for _ in 0..count {
        language_dirs_at.push(cursor);
        cursor = cursor
            .checked_add(24)
            .ok_or_else(|| invalid_input("resource directory layout overflows"))?;
    }
    // No names are written, so the name table is empty. Windows' resource
    // compiler aligns the data entries to 4 and each data blob to 8
    // (eo-verity client/tools/assets/Egf.cpp BuildResourceSection).
    let data_entries_at = align_up(cursor, 4)?;
    let mut data_at = Vec::with_capacity(count);
    let mut size = data_entries_at
        .checked_add(count * 16)
        .ok_or_else(|| invalid_input("resource data entry layout overflows"))?;
    for (_, dib) in bitmaps {
        size = align_up(size, 8)?;
        data_at.push(size);
        size = size
            .checked_add(dib.len())
            .ok_or_else(|| invalid_input("resource section size overflows"))?;
    }
    let section_len = align_up(size, 8)?;
    let _ = to_u32(section_len, "resource section size")?;
    let mut out = vec![0u8; section_len];

    // Root directory: one integer type entry, RT_BITMAP (2).
    put_u16(&mut out, root_at + 12, 0);
    put_u16(&mut out, root_at + 14, 1);
    put_u32(&mut out, root_at + 16, RT_BITMAP_ID);
    put_u32(
        &mut out,
        root_at + 20,
        HIGH_BIT | to_u32(type_at, "type directory offset")?,
    );

    // Type directory: ids sorted ascending, each pointing at its language dir.
    put_u16(&mut out, type_at + 12, 0);
    put_u16(&mut out, type_at + 14, count as u16);
    for (index, (id, dib)) in bitmaps.iter().enumerate() {
        let dir_at = language_dirs_at[index];
        let entry_at = type_at + 16 + index * 8;
        put_u32(&mut out, entry_at, *id);
        put_u32(
            &mut out,
            entry_at + 4,
            HIGH_BIT | to_u32(dir_at, "language directory offset")?,
        );

        // Language directory: one language entry pointing at its data entry.
        let data_entry_at = data_entries_at + index * 16;
        put_u16(&mut out, dir_at + 12, 0);
        put_u16(&mut out, dir_at + 14, 1);
        put_u32(&mut out, dir_at + 16, u32::from(language_id));
        put_u32(
            &mut out,
            dir_at + 20,
            to_u32(data_entry_at, "resource data entry offset")?,
        );

        let data_offset = data_at[index];
        let rva = section_rva
            .checked_add(to_u32(data_offset, "resource data offset")?)
            .ok_or_else(|| invalid_input("resource data RVA overflows"))?;
        put_u32(&mut out, data_entry_at, rva);
        put_u32(
            &mut out,
            data_entry_at + 4,
            to_u32(dib.len(), "resource data size")?,
        );
        put_u32(&mut out, data_entry_at + 8, 0); // CodePage: 0 like the originals
        put_u32(&mut out, data_entry_at + 12, 0); // Reserved

        out[data_offset..data_offset + dib.len()].copy_from_slice(dib);
    }
    Ok(out)
}

fn compute_pe_checksum(bytes: &mut [u8], checksum_offset: usize) {
    // CheckSumMappedFile algorithm: sum 16-bit little-endian words with carry
    // folding, skipping the checksum field, add the file length.
    let mut sum: u32 = 0;
    let mut index = 0usize;
    while index + 1 < bytes.len() {
        if index == checksum_offset {
            index += 4;
            continue;
        }
        let word = u16::from_le_bytes([bytes[index], bytes[index + 1]]);
        sum = sum.wrapping_add(u32::from(word));
        sum = (sum >> 16) + (sum & 0xFFFF);
        index += 2;
    }
    if index < bytes.len() {
        sum = sum.wrapping_add(u32::from(bytes[index]));
        sum = (sum >> 16) + (sum & 0xFFFF);
    }
    sum = (sum >> 16) + (sum & 0xFFFF);
    let length = to_u32_unchecked(bytes.len());
    sum = sum.wrapping_add(length);
    put_u32(bytes, checksum_offset, sum);
}

fn to_u32_unchecked(value: usize) -> u32 {
    // Callers cap the file at 64 MiB before calling this.
    value as u32
}

/// Writes a minimal resource-only PE32 (i386) DLL holding `bitmaps` as
/// RT_BITMAP resources sorted by id ascending, all under `options.language_id`.
///
/// The output is deterministic: fixed headers, timestamp 0, fixed alignment,
/// no entry point, imports, exports, TLS, relocations, debug data or overlay.
pub fn write_egf(
    bitmaps: &[(u32, Vec<u8>)],
    options: EgfWriteOptions,
) -> Result<Vec<u8>, EgfError> {
    if bitmaps.len() > MAX_RESOURCES {
        return Err(invalid_input(format!(
            "{} bitmaps exceed the {MAX_RESOURCES} resource limit",
            bitmaps.len()
        )));
    }
    let mut sorted: Vec<&(u32, Vec<u8>)> = bitmaps.iter().collect();
    sorted.sort_by_key(|(id, _)| *id);
    for window in sorted.windows(2) {
        if window[0].0 == window[1].0 {
            return Err(invalid_input(format!(
                "duplicate bitmap resource id {}",
                window[0].0
            )));
        }
    }
    for (id, dib) in &sorted {
        if *id > u32::from(u16::MAX) {
            return Err(invalid_input(format!(
                "bitmap resource id {id} does not fit in the 16-bit MAKEINTRESOURCE limit"
            )));
        }
        if dib.len() > MAX_RESOURCE_BYTES {
            return Err(invalid_input(format!(
                "bitmap resource {id} is {} bytes, over the {MAX_RESOURCE_BYTES} byte limit",
                dib.len()
            )));
        }
    }

    let section = build_resource_section(&sorted, options.language_id, SECTION_RVA)?;
    let section_virtual_size = section.len();
    let section_raw_size = align_up(section_virtual_size, FILE_ALIGNMENT)?;
    let headers_size = align_up(SECTION_TABLE_OFFSET + 40, FILE_ALIGNMENT)?;
    // 0x80 DOS/stub + 24 COFF/PE + 0xE0 optional + 40 section header = 0x1A0.
    if headers_size != FILE_ALIGNMENT {
        return Err(invalid_input(
            "the written PE headers do not fit in one 0x200-byte header block",
        ));
    }
    let file_size = headers_size
        .checked_add(section_raw_size)
        .ok_or_else(|| invalid_input("the output file size overflows"))?;
    if file_size > MAX_EGF_FILE_SIZE {
        return Err(invalid_input(format!(
            "the rebuilt EGF is {file_size} bytes, over the {MAX_EGF_FILE_SIZE} byte limit"
        )));
    }
    let size_of_image = align_up(
        usize::try_from(SECTION_RVA)
            .map_err(|_| invalid_input("section RVA does not fit in usize"))?
            .checked_add(section_virtual_size)
            .ok_or_else(|| invalid_input("SizeOfImage overflows"))?,
        SECTION_ALIGNMENT as usize,
    )?;
    let size_of_image = to_u32(size_of_image, "SizeOfImage")?;
    let size_of_initialized_data = to_u32(section_raw_size, "SizeOfInitializedData")?;

    let mut out = vec![0u8; file_size];
    // DOS header and minimal DOS stub (PE offset 0x80).
    out[0] = b'M';
    out[1] = b'Z';
    put_u16(&mut out, 0x02, 0x0090); // e_cblp
    put_u16(&mut out, 0x04, 3); // e_cp
    put_u16(&mut out, 0x08, 4); // e_cparhdr
    put_u16(&mut out, 0x0C, 0xFFFF); // e_maxalloc
    put_u16(&mut out, 0x10, 0x00B8); // e_sp
    put_u16(&mut out, 0x18, 0x0040); // e_lfarlc
    put_u32(&mut out, 0x3C, PE_OFFSET as u32); // e_lfanew
    out[0x40..0x40 + DOS_STUB_CODE.len()].copy_from_slice(&DOS_STUB_CODE);
    let message_at = 0x40 + DOS_STUB_CODE.len();
    out[message_at..message_at + DOS_STUB_MESSAGE.len()].copy_from_slice(DOS_STUB_MESSAGE);

    // PE signature and COFF header.
    out[PE_OFFSET..PE_OFFSET + 4].copy_from_slice(b"PE\0\0");
    put_u16(&mut out, PE_OFFSET + 4, IMAGE_FILE_MACHINE_I386);
    put_u16(&mut out, PE_OFFSET + 6, 1); // NumberOfSections
    put_u32(&mut out, PE_OFFSET + 8, 0); // TimeDateStamp
    put_u32(&mut out, PE_OFFSET + 12, 0); // PointerToSymbolTable
    put_u32(&mut out, PE_OFFSET + 16, 0); // NumberOfSymbols
    put_u16(&mut out, PE_OFFSET + 20, OPTIONAL_HEADER_SIZE as u16);
    put_u16(
        &mut out,
        PE_OFFSET + 22,
        IMAGE_FILE_EXECUTABLE_IMAGE
            | IMAGE_FILE_LINE_NUMS_STRIPPED
            | IMAGE_FILE_LOCAL_SYMS_STRIPPED
            | IMAGE_FILE_32BIT_MACHINE
            | IMAGE_FILE_DLL,
    );

    // PE32 optional header.
    let optional = OPTIONAL_HEADER_OFFSET;
    put_u16(&mut out, optional, 0x10B);
    out[optional + 2] = 0; // MajorLinkerVersion
    out[optional + 3] = 0; // MinorLinkerVersion
    put_u32(&mut out, optional + 4, 0); // SizeOfCode
    put_u32(&mut out, optional + 8, size_of_initialized_data);
    put_u32(&mut out, optional + 12, 0); // SizeOfUninitializedData
    put_u32(&mut out, optional + 16, 0); // AddressOfEntryPoint
    put_u32(&mut out, optional + 20, 0); // BaseOfCode
    put_u32(&mut out, optional + 24, 0); // BaseOfData
    put_u32(&mut out, optional + 28, IMAGE_BASE);
    put_u32(&mut out, optional + 32, SECTION_ALIGNMENT);
    put_u32(&mut out, optional + 36, FILE_ALIGNMENT as u32);
    put_u16(&mut out, optional + 40, 4); // MajorOperatingSystemVersion
    put_u16(&mut out, optional + 42, 0); // MinorOperatingSystemVersion
    put_u16(&mut out, optional + 44, 0); // MajorImageVersion
    put_u16(&mut out, optional + 46, 0); // MinorImageVersion
    put_u16(&mut out, optional + 48, 4); // MajorSubsystemVersion
    put_u16(&mut out, optional + 50, 0); // MinorSubsystemVersion
    put_u32(&mut out, optional + 52, 0); // Win32VersionValue
    put_u32(&mut out, optional + 56, size_of_image);
    put_u32(&mut out, optional + 60, headers_size as u32);
    // Checksum at optional + 64 is computed once the whole image is built.
    put_u16(&mut out, optional + 68, IMAGE_SUBSYSTEM_WINDOWS_GUI);
    put_u16(&mut out, optional + 70, 0); // DllCharacteristics
    put_u32(&mut out, optional + 72, 0x0010_0000); // SizeOfStackReserve
    put_u32(&mut out, optional + 76, 0x0000_1000); // SizeOfStackCommit
    put_u32(&mut out, optional + 80, 0x0010_0000); // SizeOfHeapReserve
    put_u32(&mut out, optional + 84, 0x0000_1000); // SizeOfHeapCommit
    put_u32(&mut out, optional + 88, 0); // LoaderFlags
    put_u32(&mut out, optional + 92, 16); // NumberOfRvaAndSizes
    // DataDirectory[IMAGE_DIRECTORY_ENTRY_RESOURCE] (index 2).
    let resource_directory = optional + 96 + RESOURCE_DIRECTORY_INDEX * 8;
    put_u32(&mut out, resource_directory, SECTION_RVA);
    put_u32(
        &mut out,
        resource_directory + 4,
        to_u32(section_virtual_size, "resource directory size")?,
    );

    // One .rsrc section header.
    let section_header = SECTION_TABLE_OFFSET;
    out[section_header..section_header + 8].copy_from_slice(b".rsrc\0\0\0");
    put_u32(
        &mut out,
        section_header + 8,
        to_u32(section_virtual_size, "section virtual size")?,
    );
    put_u32(&mut out, section_header + 12, SECTION_RVA);
    put_u32(
        &mut out,
        section_header + 16,
        to_u32(section_raw_size, "section raw size")?,
    );
    put_u32(
        &mut out,
        section_header + 20,
        to_u32(headers_size, "section raw offset")?,
    );
    put_u32(&mut out, section_header + 24, 0); // PointerToRelocations
    put_u32(&mut out, section_header + 28, 0); // PointerToLinenumbers
    put_u16(&mut out, section_header + 32, 0); // NumberOfRelocations
    put_u16(&mut out, section_header + 34, 0); // NumberOfLinenumbers
    put_u32(
        &mut out,
        section_header + 36,
        IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_MEM_READ,
    );

    out[headers_size..headers_size + section.len()].copy_from_slice(&section);
    compute_pe_checksum(&mut out, optional + 64);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED_BITMAP_COUNTS: [usize; 25] = [
        47, 70, 726, 539, 42, 1065, 48, 9, 801, 801, 833, 833, 1101, 1123, 151, 151, 1285, 1285,
        246, 252, 3081, 70, 947, 59, 15,
    ];

    fn egf_paths() -> Option<Vec<std::path::PathBuf>> {
        let Some(client) = eostudio_testdata::client() else {
            eprintln!("skipping: client test data is missing");
            return None;
        };
        let dir = client.join("gfx");
        if !dir.exists() {
            eprintln!("skipping: client gfx folder is missing");
            return None;
        }
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .expect("read gfx dir")
            .map(|entry| entry.expect("dir entry").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "egf"))
            .collect();
        files.sort();
        assert_eq!(files.len(), 25);
        Some(files)
    }

    fn one_egf(name: &str) -> Option<(std::path::PathBuf, Vec<u8>)> {
        let client = eostudio_testdata::client()?;
        let path = client.join("gfx").join(name);
        if !path.exists() {
            eprintln!("skipping: {name} is missing from the client test data");
            return None;
        }
        let bytes = std::fs::read(&path).expect("read egf");
        Some((path, bytes))
    }

    fn resource_base(data: &[u8]) -> usize {
        let info = inspect(data).expect("inspect original");
        let section = info
            .sections
            .iter()
            .find(|section| {
                section.virtual_address <= info.resource_rva
                    && info.resource_rva
                        < section.virtual_address + section.virtual_size.max(section.raw_size)
            })
            .expect("resource section");
        (section.raw_offset + (info.resource_rva - section.virtual_address)) as usize
    }

    fn tiny_dib(width: i32, height: i32) -> Vec<u8> {
        let row = (width as usize * 24).div_ceil(32) * 4;
        let mut dib = vec![0u8; 40 + row * height.unsigned_abs() as usize];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&width.to_le_bytes());
        dib[8..12].copy_from_slice(&height.to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&24u16.to_le_bytes());
        dib
    }

    #[test]
    fn truncated_inputs_return_errors_without_panicking() {
        let inputs: [&[u8]; 7] = [
            &[],
            b"MZ",
            &[0u8; 0x40],
            &[b'M', b'Z', 0, 0, 0, 0, 0, 0],
            b"not a PE file at all",
            &[0x4d, 0x5a, 0, 0, 0x3c, 0, 0, 0],
            &[0u8; 0x100],
        ];
        for input in inputs {
            assert!(inspect(input).is_err());
            assert!(read_egf(input).is_err());
        }
    }

    #[test]
    fn every_egf_in_testdata_parses() {
        let Some(files) = egf_paths() else {
            return;
        };
        for path in files {
            let bytes = std::fs::read(&path).expect("read egf");
            inspect(&bytes).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        }
    }

    #[test]
    fn every_egf_reads_with_expected_dropped_summary() {
        let Some(files) = egf_paths() else {
            return;
        };
        let mut total = 0usize;
        for (index, path) in files.iter().enumerate() {
            let bytes = std::fs::read(path).expect("read egf");
            let contents =
                read_egf(&bytes).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            assert_eq!(
                contents.bitmaps.len(),
                EXPECTED_BITMAP_COUNTS[index],
                "{}",
                path.display()
            );
            total += contents.bitmaps.len();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "gfx001.egf" {
                assert_eq!(contents.language_ids, vec![0, 1043]);
            } else {
                assert_eq!(contents.language_ids, vec![0]);
            }

            let mut sections = Vec::new();
            let mut entry_points = 0;
            let mut directories = Vec::new();
            let mut overlays = 0;
            let mut other_types = Vec::new();
            for dropped in &contents.dropped {
                match dropped {
                    DroppedContent::NonResourceSection { name, size } => {
                        sections.push((name.as_str(), *size));
                    }
                    DroppedContent::EntryPoint { rva } => {
                        assert_eq!(*rva, 0x1000);
                        entry_points += 1;
                    }
                    DroppedContent::DataDirectory { kind, .. } => directories.push(*kind),
                    DroppedContent::Overlay { bytes } => overlays += *bytes,
                    DroppedContent::ResourceType { key, count, bytes } => {
                        other_types.push((key.clone(), *count, *bytes));
                    }
                    DroppedContent::NamedBitmap { .. } => panic!("unexpected named bitmap"),
                }
            }
            assert_eq!(
                sections,
                vec![
                    (".text", 0x7400),
                    (".data", 0x2600),
                    (".tls", 0x0200),
                    (".idata", 0x0600),
                    (".edata", 0x0200),
                    (".reloc", 0x0800),
                ],
                "{}",
                path.display()
            );
            assert_eq!(entry_points, 1);
            assert_eq!(
                directories,
                vec![
                    DataDirectoryKind::Export,
                    DataDirectoryKind::Import,
                    DataDirectoryKind::Relocation,
                ],
                "{}",
                path.display()
            );
            assert_eq!(overlays, 0);
            assert_eq!(other_types, vec![(ResourceKey::Id(10), 1, 16)]);
            assert_eq!(
                contents
                    .bitmaps
                    .iter()
                    .map(|(id, _)| *id)
                    .collect::<Vec<_>>(),
                {
                    let mut ids: Vec<_> = contents.bitmaps.iter().map(|(id, _)| *id).collect();
                    ids.sort_unstable();
                    ids
                }
            );
        }
        assert_eq!(total, 15_580);
    }

    #[test]
    fn rejects_file_over_size_cap() {
        let oversized = vec![0u8; MAX_EGF_FILE_SIZE + 1];
        let error = read_egf(&oversized).expect_err("oversized file must fail");
        assert!(error.to_string().contains("size cap"));
    }

    #[test]
    fn rejects_cycles_duplicates_overlaps_and_absurd_counts() {
        let Some((_, original)) = one_egf("gfx025.egf") else {
            return;
        };
        let base = resource_base(&original);

        // Directory cycle: point the RT_BITMAP type entry back at the root.
        let mut cycled = original.clone();
        put_u32(&mut cycled, base + 20, HIGH_BIT);
        let error = read_egf(&cycled).expect_err("cycle must fail");
        assert!(error.to_string().contains("cycle"), "{error}");

        // Absurd entry count in the root directory.
        let mut absurd = original.clone();
        put_u16(&mut absurd, base + 14, u16::MAX);
        let error = read_egf(&absurd).expect_err("absurd count must fail");
        assert!(error.to_string().contains("resource limit"), "{error}");

        // Find the RT_BITMAP type directory.
        let type_target = read_u32(&original, base + 20, "root entry").unwrap();
        let type_dir = base + (type_target & LOW_MASK) as usize;

        // Duplicate id in the type directory.
        let mut duplicate = original.clone();
        let first_key = read_u32(&original, type_dir + 16, "id entry").unwrap();
        put_u32(&mut duplicate, type_dir + 16 + 8, first_key);
        let error = read_egf(&duplicate).expect_err("duplicate id must fail");
        assert!(
            error.to_string().contains("duplicate resource key"),
            "{error}"
        );

        // Duplicate type+id+language: duplicate the first language entry.
        let first_id_target = read_u32(&original, type_dir + 20, "id entry").unwrap();
        let second_id_target = read_u32(&original, type_dir + 16 + 8 + 4, "id entry").unwrap();
        let first_lang = base + (first_id_target & LOW_MASK) as usize;
        let second_lang = base + (second_id_target & LOW_MASK) as usize;
        let first_lang_key = read_u32(&original, first_lang + 16, "lang entry").unwrap();
        let first_data_rel = read_u32(&original, first_lang + 20, "lang entry").unwrap();
        let mut duplicate_language = original.clone();
        put_u16(&mut duplicate_language, first_lang + 14, 2);
        put_u32(&mut duplicate_language, first_lang + 24, first_lang_key);
        put_u32(&mut duplicate_language, first_lang + 28, first_data_rel);
        let error = read_egf(&duplicate_language).expect_err("duplicate language must fail");
        assert!(
            error.to_string().contains("duplicate resource key"),
            "{error}"
        );

        // Overlapping data ranges: point the second bitmap's data at the first.
        let second_data_rel = read_u32(&original, second_lang + 20, "lang entry").unwrap();
        let first_data_entry = base + first_data_rel as usize;
        let second_data_entry = base + second_data_rel as usize;
        let first_rva = read_u32(&original, first_data_entry, "data entry").unwrap();
        let mut overlapping = original.clone();
        put_u32(&mut overlapping, second_data_entry, first_rva);
        let error = read_egf(&overlapping).expect_err("overlap must fail");
        assert!(
            error.to_string().contains("overlaps another resource"),
            "{error}"
        );

        // An entry pointing outside the resource section (into .text at RVA 0x1000).
        let mut outside = original.clone();
        put_u32(&mut outside, second_data_entry, 0x1000);
        let error = read_egf(&outside).expect_err("out-of-section data must fail");
        assert!(
            error.to_string().contains("outside the resource section"),
            "{error}"
        );
    }

    #[test]
    fn writer_is_deterministic_and_roundtrips() {
        let dib_a = tiny_dib(2, 1);
        let dib_b = tiny_dib(1, 2);
        let input = vec![(9u32, dib_a.clone()), (3u32, dib_b.clone())];
        let first = write_egf(&input, EgfWriteOptions::default()).expect("write");
        let second = write_egf(&input, EgfWriteOptions::default()).expect("write again");
        assert_eq!(first, second);

        // Header choices.
        assert_eq!(&first[0..2], b"MZ");
        let pe = read_u32(&first, 0x3c, "e_lfanew").unwrap() as usize;
        assert_eq!(&first[pe..pe + 4], b"PE\0\0");
        assert_eq!(read_u16(&first, pe + 4, "machine").unwrap(), 0x014c);
        assert_eq!(read_u16(&first, pe + 6, "sections").unwrap(), 1);
        assert_eq!(read_u32(&first, pe + 8, "timestamp").unwrap(), 0);
        let characteristics = read_u16(&first, pe + 22, "characteristics").unwrap();
        assert_ne!(characteristics & IMAGE_FILE_DLL, 0);
        assert_ne!(characteristics & IMAGE_FILE_EXECUTABLE_IMAGE, 0);
        assert_eq!(characteristics & 0x0001, 0, "RELOCS_STRIPPED must be clear");
        let optional = pe + 24;
        assert_eq!(read_u16(&first, optional, "magic").unwrap(), 0x10b);
        assert_eq!(read_u32(&first, optional + 16, "entry point").unwrap(), 0);
        assert_ne!(read_u32(&first, optional + 64, "checksum").unwrap(), 0);
        let dirs = optional + 96;
        assert_eq!(
            read_u32(&first, dirs + 4 * 8, "import directory rva").unwrap(),
            0
        );
        assert_eq!(
            read_u32(&first, dirs + 5 * 8, "reloc directory rva").unwrap(),
            0
        );
        assert_eq!(
            read_u32(&first, dirs + 9 * 8, "tls directory rva").unwrap(),
            0
        );
        assert_ne!(read_u32(&first, dirs + 2 * 8, "resource rva").unwrap(), 0);
        let section = optional + 0xe0;
        assert_eq!(&first[section..section + 6], b".rsrc\0");

        let contents = read_egf(&first).expect("read back");
        assert!(contents.dropped.is_empty());
        assert_eq!(contents.bitmaps, vec![(3, dib_b), (9, dib_a)]);
        assert_eq!(contents.language_ids, vec![0]);

        let custom = write_egf(&input, EgfWriteOptions { language_id: 1043 }).expect("write");
        let custom_contents = read_egf(&custom).expect("read custom");
        assert_eq!(custom_contents.language_ids, vec![1043]);

        let empty = write_egf(&[], EgfWriteOptions::default()).expect("empty write");
        let empty_contents = read_egf(&empty).expect("read empty");
        assert!(empty_contents.bitmaps.is_empty());
        assert!(empty_contents.dropped.is_empty());
    }

    #[test]
    fn writer_rejects_bad_ids_and_resource_overflow() {
        let dib = tiny_dib(1, 1);
        assert!(write_egf(&[(1, dib.clone()), (1, dib.clone())], Default::default()).is_err());
        assert!(
            write_egf(
                &[(u32::from(u16::MAX) + 1, dib.clone())],
                Default::default()
            )
            .is_err()
        );
        let too_many: Vec<(u32, Vec<u8>)> =
            (0..=MAX_RESOURCES as u32).map(|id| (id, vec![])).collect();
        assert!(write_egf(&too_many, Default::default()).is_err());
    }

    #[test]
    fn rejects_absurd_dib_dimensions() {
        let mut dib = tiny_dib(1, 1);
        dib[4..8].copy_from_slice(&(MAX_BITMAP_DIMENSION as i32 + 1).to_le_bytes());
        let written = write_egf(&[(1, dib)], Default::default()).expect("write");
        assert!(read_egf(&written).is_err());
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }

        fn below(&mut self, bound: usize) -> usize {
            if bound == 0 {
                0
            } else {
                (self.next() % bound as u64) as usize
            }
        }
    }

    fn mutate(base: &[u8], res_base: usize, rng: &mut Rng, iteration: usize) -> Vec<u8> {
        let mut bytes = base.to_vec();
        if bytes.is_empty() {
            return bytes;
        }
        match iteration % 8 {
            0 => {
                let at = rng.below(bytes.len());
                bytes[at] ^= 1u8 << rng.below(8);
            }
            1 => {
                let at = rng.below(bytes.len().min(0x600));
                bytes[at] = (rng.next() & 0xff) as u8;
            }
            2 => {
                let at = rng.below(bytes.len());
                let keep = rng.below(at + 1);
                bytes.truncate(keep);
            }
            3 => {
                let start = res_base.min(bytes.len().saturating_sub(1));
                let at = start + rng.below((bytes.len() - start).min(0x400));
                let value = 0xFFFF_FFFFu32.to_le_bytes();
                let end = (at + 4).min(bytes.len());
                bytes[at..end].copy_from_slice(&value[..end - at]);
            }
            4 => {
                // Inflate a length/count field near the resource directory.
                let start = res_base.min(bytes.len().saturating_sub(2));
                let at = start + rng.below((bytes.len() - start).min(0x200));
                if at + 2 <= bytes.len() {
                    bytes[at..at + 2].copy_from_slice(&u16::MAX.to_le_bytes());
                }
            }
            5 => {
                let at = rng.below(bytes.len().min(0x100));
                bytes[at] = rng.next() as u8;
            }
            6 => {
                let start = res_base.min(bytes.len().saturating_sub(1));
                let at = start + rng.below((bytes.len() - start).min(0x400));
                bytes[at] ^= 0x80;
            }
            _ => {
                let at = rng.below(bytes.len());
                bytes[at] = bytes[at].wrapping_add(1);
            }
        }
        bytes
    }

    #[test]
    fn seeded_mutations_never_panic() {
        let Some(files) = egf_paths() else {
            return;
        };
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let mut calls = 0usize;
        for (file_index, path) in files.iter().enumerate() {
            let bytes = std::fs::read(path).expect("read egf");
            let res_base = resource_base(&bytes);
            let rounds = if file_index == 24 { 3500 } else { 48 };
            for iteration in 0..rounds {
                let mutated = mutate(&bytes, res_base, &mut rng, iteration + file_index);
                let _ = read_egf(&mutated);
                calls += 1;
            }
        }
        assert!(calls > 4000, "expected thousands of mutations, ran {calls}");
    }
}
