//! Hardened, read-only PE resource reader for Endless Online EGF graphics
//! libraries, plus (later) a minimal PE writer, BMP codec and PNG store.
//! wasm-clean.
//!
//! Reference: eo-verity client/tools/assets/Egf.cpp:1-213 (`Pe`, `Entries`,
//! `KeyOf`, `BitmapResources`, `ReadResources`). Every offset is checked before
//! use and errors carry the byte offset; nothing here panics on malformed input.
//!
//! The 0.0.28 EGF files are resource-only PE DLLs whose RT_BITMAP (type 2)
//! resources hold BITMAPINFOHEADER DIBs.

use std::collections::BTreeSet;

pub mod bitmap;
pub mod png;

const HIGH_BIT: u32 = 0x8000_0000;
const LOW_MASK: u32 = 0x7FFF_FFFF;
/// IMAGE_DIRECTORY_ENTRY_RESOURCE is data directory 2 (8 bytes each).
const RESOURCE_DIRECTORY_INDEX: usize = 2;
const RT_BITMAP_ID: u32 = 2;
const MAX_RESOURCE_DEPTH: usize = 8;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EgfError {
    #[error("offset {offset:#x}: {message}")]
    Invalid { offset: usize, message: String },
}

fn invalid(offset: usize, message: impl Into<String>) -> EgfError {
    EgfError::Invalid {
        offset,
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
#[derive(Debug, Clone, PartialEq, Eq)]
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

/// Summary of one EGF file.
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

struct Pe {
    sections: Vec<PeSection>,
    section_spans: Vec<u64>,
    machine: u16,
    entry_point: u32,
    resource_rva: u32,
    resource_size: u32,
    import_directory: Option<(u32, u32)>,
    nonzero_directories: Vec<(usize, u32, u32)>,
    overlay_bytes: usize,
}

impl Pe {
    fn parse(data: &[u8]) -> Result<Self, EgfError> {
        if data.len() < 0x40 {
            return Err(invalid(0, "not a PE file: DOS header is too short"));
        }
        let pe_offset = read_u32(data, 0x3C, "the PE header offset")? as usize;
        let signature = read_slice(data, pe_offset, 4, "the PE signature")?;
        if signature != b"PE\0\0" {
            return Err(invalid(pe_offset, "not a PE file: bad PE signature"));
        }
        let machine = read_u16(data, pe_offset + 4, "the COFF header")?;
        let section_count = usize::from(read_u16(data, pe_offset + 6, "the COFF header")?);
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

        let mut sections = Vec::with_capacity(section_count);
        let mut section_spans = Vec::with_capacity(section_count);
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
            file_end = file_end.max(raw_end);
            sections.push(PeSection {
                name,
                virtual_size,
                virtual_address,
                raw_size,
                raw_offset,
            });
            section_spans.push(u64::from(virtual_size.max(raw_size)));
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
        let (resource_rva, resource_size) = directory_at(
            data,
            directories_offset,
            directories_count,
            RESOURCE_DIRECTORY_INDEX,
        )?;
        if resource_rva == 0 {
            return Err(invalid(
                directories_offset + RESOURCE_DIRECTORY_INDEX * 8,
                "no resource directory in the optional header",
            ));
        }
        let import_directory = match directory_at(data, directories_offset, directories_count, 1)? {
            (0, 0) => None,
            (rva, size) => Some((rva, size)),
        };
        let overlay_bytes = (data.len() as u64).saturating_sub(file_end) as usize;

        Ok(Self {
            sections,
            section_spans,
            machine,
            entry_point,
            resource_rva,
            resource_size,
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
                if offset > data.len() as u64 {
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
    let mut entries = Vec::with_capacity(count);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_inputs_return_errors_without_panicking() {
        let inputs: [&[u8]; 6] = [
            &[],
            b"MZ",
            &[0u8; 0x40],
            &[b'M', b'Z', 0, 0, 0, 0, 0, 0],
            b"not a PE file at all",
            &[0x4d, 0x5a, 0, 0, 0x3c, 0, 0, 0],
        ];
        for input in inputs {
            assert!(inspect(input).is_err());
        }
    }

    #[test]
    fn every_egf_in_testdata_parses() {
        let Some(client) = eostudio_testdata::client() else {
            eprintln!("skipping: client test data is missing");
            return;
        };
        let dir = client.join("gfx");
        if !dir.exists() {
            eprintln!("skipping: client gfx folder is missing");
            return;
        }
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .expect("read gfx dir")
            .map(|entry| entry.expect("dir entry").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "egf"))
            .collect();
        files.sort();
        assert_eq!(files.len(), 25);
        for path in files {
            let bytes = std::fs::read(&path).expect("read egf");
            inspect(&bytes).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        }
    }
}
