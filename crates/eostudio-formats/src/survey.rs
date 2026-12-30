//! Fact-finding survey helpers (M0.4 and M0.5).
//!
//! Everything here is pure: callers pass `(relative path, bytes)` lists and get
//! back structured summaries. File walking lives in `eostudio-cli`.

use std::collections::BTreeMap;

use eostudio_core::schema::Schema;
use eostudio_core::schema::presets;

use crate::codec;
use crate::edf::{self, EdfEncoding, EdfFile};
use crate::ehf::{self, EhfPage};
use crate::emf::{EMF_LAYOUT, decode_map, encode_map};
use crate::vanilla;

/// A file read by the CLI and handed to a survey function.
#[derive(Debug, Clone)]
pub struct InputFile {
    /// Relative path using forward slashes, e.g. `pub/dat001.eif`.
    pub path: String,
    pub bytes: Vec<u8>,
}

/// Context around the first differing byte. Both windows cover
/// `offset - 16 .. offset + 16` (clamped to the file bounds).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstDiff {
    pub offset: usize,
    pub window_start: usize,
    pub original: Vec<u8>,
    pub roundtrip: Vec<u8>,
}

/// Parsed summary of one schema-driven map document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapSummary {
    pub name: String,
    pub width: i32,
    pub height: i32,
    /// Entity records per schema entity layer, in schema order: `(label, count)`.
    pub entities: Vec<(String, usize)>,
    /// Total rows across the schema grid layers.
    pub grid_rows: usize,
}

/// Result of parsing and re-serialising one table or map.
#[derive(Debug, Clone)]
pub struct FileSurvey {
    pub path: String,
    pub format: String,
    pub record_count: Option<usize>,
    pub header_count: Option<i32>,
    pub original_len: usize,
    pub byte_identical: Option<bool>,
    pub parse_error: Option<String>,
    pub serialize_error: Option<String>,
    pub diff: Option<FirstDiff>,
    pub note: Option<String>,
    pub map: Option<MapSummary>,
}

impl FileSurvey {
    fn parse_failed(path: &str, format: &str, original_len: usize, error: String) -> Self {
        Self {
            path: path.to_owned(),
            format: format.to_owned(),
            record_count: None,
            header_count: None,
            original_len,
            byte_identical: None,
            parse_error: Some(error),
            serialize_error: None,
            diff: None,
            note: None,
            map: None,
        }
    }
}

/// First differing offset between two byte buffers, plus a 16-byte-each-side window.
pub fn first_diff(original: &[u8], roundtrip: &[u8]) -> Option<FirstDiff> {
    if original == roundtrip {
        return None;
    }
    let offset = original
        .iter()
        .zip(roundtrip.iter())
        .position(|(left, right)| left != right)
        .unwrap_or(original.len().min(roundtrip.len()));
    let window_start = offset.saturating_sub(16);
    let window_end_original = (offset + 16).min(original.len());
    let window_end_roundtrip = (offset + 16).min(roundtrip.len());
    Some(FirstDiff {
        offset,
        window_start,
        original: original
            .get(window_start..window_end_original)
            .unwrap_or(&[])
            .to_vec(),
        roundtrip: roundtrip
            .get(window_start..window_end_roundtrip)
            .unwrap_or(&[])
            .to_vec(),
    })
}

fn probe<T, E: std::fmt::Display>(
    path: &str,
    format: &str,
    bytes: &[u8],
    parse: impl FnOnce(&[u8]) -> Result<T, E>,
    serialize: impl FnOnce(&T) -> Result<Vec<u8>, E>,
    record_count: impl FnOnce(&T) -> usize,
    header_count: impl FnOnce(&T) -> Option<i32>,
) -> FileSurvey {
    let value = match parse(bytes) {
        Ok(value) => value,
        Err(error) => {
            return FileSurvey::parse_failed(path, format, bytes.len(), error.to_string());
        }
    };
    let record_count = record_count(&value);
    let header_count = header_count(&value);
    let serialized = match serialize(&value) {
        Ok(serialized) => serialized,
        Err(error) => {
            return FileSurvey {
                path: path.to_owned(),
                format: format.to_owned(),
                record_count: Some(record_count),
                header_count,
                original_len: bytes.len(),
                byte_identical: None,
                parse_error: None,
                serialize_error: Some(error.to_string()),
                diff: None,
                note: None,
                map: None,
            };
        }
    };
    let diff = first_diff(bytes, &serialized);
    let note = if diff.is_some() {
        describe_diff(path, format, bytes, &serialized)
    } else {
        None
    };
    FileSurvey {
        path: path.to_owned(),
        format: format.to_owned(),
        record_count: Some(record_count),
        header_count,
        original_len: bytes.len(),
        byte_identical: Some(diff.is_none()),
        parse_error: None,
        serialize_error: None,
        diff,
        note,
        map: None,
    }
}

fn probe_schema(
    path: &str,
    format: &str,
    table: &str,
    bytes: &[u8],
    schemas: &[Schema],
) -> FileSurvey {
    let Some(schema) = schemas.iter().find(|schema| schema.table == table) else {
        return FileSurvey::parse_failed(
            path,
            format,
            bytes.len(),
            format!("preset has no schema for table `{table}`"),
        );
    };
    let (header, records) = match codec::decode(schema, vanilla::VANILLA_LAYOUT, bytes) {
        Ok(value) => value,
        Err(error) => {
            return FileSurvey::parse_failed(path, format, bytes.len(), error.to_string());
        }
    };
    let record_count = records.len();
    let header_count = header
        .record_count
        .and_then(|count| i32::try_from(count).ok());
    let serialized = match codec::encode(schema, vanilla::VANILLA_LAYOUT, &header, &records) {
        Ok(serialized) => serialized,
        Err(error) => {
            return FileSurvey {
                path: path.to_owned(),
                format: format.to_owned(),
                record_count: Some(record_count),
                header_count,
                original_len: bytes.len(),
                byte_identical: None,
                parse_error: None,
                serialize_error: Some(error.to_string()),
                diff: None,
                note: None,
                map: None,
            };
        }
    };
    let diff = first_diff(bytes, &serialized);
    let note = if diff.is_some() {
        describe_diff(path, format, bytes, &serialized)
    } else {
        None
    };
    FileSurvey {
        path: path.to_owned(),
        format: format.to_owned(),
        record_count: Some(record_count),
        header_count,
        original_len: bytes.len(),
        byte_identical: Some(diff.is_none()),
        parse_error: None,
        serialize_error: None,
        diff,
        note,
        map: None,
    }
}

fn format_for_table(table: &str) -> &'static str {
    match table {
        "items" => "Eif",
        "npcs" => "Enf",
        "spells" => "Esf",
        "classes" => "Ecf",
        "shops" => "ShopFile",
        "skill_masters" => "SkillMasterFile",
        "drops" => "DropFile",
        "inns" => "InnFile",
        "talk" => "TalkFile",
        _ => "Record",
    }
}

/// Best-effort cause note based on the shape of the difference. It covers the
/// common patterns so the CLI table is readable.
fn describe_diff(path: &str, format: &str, original: &[u8], roundtrip: &[u8]) -> Option<String> {
    if original.len() != roundtrip.len() {
        if roundtrip.starts_with(original) {
            return Some(format!(
                "reserialized output adds {} trailing bytes",
                roundtrip.len() - original.len()
            ));
        }
        if original.starts_with(roundtrip) {
            return Some(format!(
                "original has {} bytes after the parsed records (trailing/padding)",
                original.len() - roundtrip.len()
            ));
        }
        return Some(format!(
            "length {} -> {}; bytes differ in a string or variable field",
            original.len(),
            roundtrip.len()
        ));
    }
    match format {
        "Eif" => Some(
            "EIF unnamed weapon_target_area char: eolib hardcodes 0, original stores 100"
                .to_owned(),
        ),
        "Esf" => Some(
            "ESF unnamed constant char: eolib hardcodes 1, original stores 0 in 21 spells"
                .to_owned(),
        ),
        "Emf" => Some(
            "EMF map name field: bytes after the 0xFF terminator normalized to 0xFF padding"
                .to_owned(),
        ),
        _ if path.ends_with(".eif") => {
            Some("EIF unnamed char field normalized by eolib".to_owned())
        }
        _ => Some("same length: byte encoding differs".to_owned()),
    }
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_split_pub(file_name: &str, prefix: &str, extension: &str) -> bool {
    let Some(rest) = file_name.strip_prefix(prefix) else {
        return false;
    };
    let Some(digits) = rest.strip_suffix(extension) else {
        return false;
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Survey of the server directory (M0.4).
#[derive(Debug, Clone)]
pub struct ServerSurvey {
    /// pub/datNNN.eif, dtnNNN.enf, dslNNN.esf, datNNN.ecf.
    pub pubs: Vec<FileSurvey>,
    /// pub/dts001.esf, dsm001.emf, dtd001.edf, din001.eid, ttd001.etf.
    pub server_pubs: Vec<FileSurvey>,
    /// Numeric maps/NNNNN.emf files.
    pub maps: Vec<FileSurvey>,
    /// Non-numeric maps/*.emf names, reported separately (e.g. 00005christmas.emf).
    pub non_numeric_maps: Vec<String>,
    /// Every other file under the server directory (quests, dbb, dvf, ...).
    pub unhandled: Vec<String>,
}

/// Survey every server file.
pub fn survey_server(files: &[InputFile]) -> ServerSurvey {
    let mut pubs = Vec::new();
    let mut server_pubs = Vec::new();
    let mut maps = Vec::new();
    let mut non_numeric_maps = Vec::new();
    let mut unhandled = Vec::new();
    let schemas = presets::load(vanilla::DEFAULT_PRESET);

    for file in files {
        let path = normalize(&file.path);
        let name = basename(&path);
        if let Some(rest) = path.strip_prefix("pub/") {
            if rest.contains('/') {
                unhandled.push(path);
                continue;
            }
            if path == "pub/dts001.esf"
                || path == "pub/dsm001.emf"
                || path == "pub/dtd001.edf"
                || path == "pub/din001.eid"
                || path == "pub/ttd001.etf"
            {
                if let Some(table) = vanilla::table_for_path(&path) {
                    server_pubs.push(probe_schema(
                        &path,
                        format_for_table(&table),
                        &table,
                        &file.bytes,
                        &schemas,
                    ));
                } else {
                    unhandled.push(path);
                }
            } else if is_split_pub(name, "dat", ".eif")
                || is_split_pub(name, "dtn", ".enf")
                || is_split_pub(name, "dsl", ".esf")
                || is_split_pub(name, "dat", ".ecf")
            {
                if let Some(table) = vanilla::table_for_path(&path) {
                    pubs.push(probe_schema(
                        &path,
                        format_for_table(&table),
                        &table,
                        &file.bytes,
                        &schemas,
                    ));
                } else {
                    unhandled.push(path);
                }
            } else {
                unhandled.push(path);
            }
        } else if let Some(rest) = path.strip_prefix("maps/") {
            if rest.contains('/') {
                unhandled.push(path);
                continue;
            }
            if !name.ends_with(".emf") {
                unhandled.push(path);
                continue;
            }
            let stem = name.strip_suffix(".emf").unwrap_or("");
            if stem.is_empty() || !stem.bytes().all(|b| b.is_ascii_digit()) {
                non_numeric_maps.push(path);
                continue;
            }
            let Some(map_schema) = schemas.iter().find(|schema| schema.table == "maps") else {
                unhandled.push(path);
                continue;
            };
            let mut survey = probe(
                &path,
                "Emf",
                &file.bytes,
                |bytes| decode_map(map_schema, EMF_LAYOUT, &path, bytes),
                |map| encode_map(map_schema, EMF_LAYOUT, &path, map),
                |_value: &eostudio_core::map_model::MapDocument| 1,
                |_| None,
            );
            if survey.parse_error.is_none()
                && let Ok(map) = decode_map(map_schema, EMF_LAYOUT, &path, &file.bytes)
            {
                let entities = map_schema
                    .map
                    .as_ref()
                    .map(|schema| {
                        schema
                            .entity_layers
                            .iter()
                            .map(|layer| {
                                let count = eostudio_core::map_model::entity_layer_records(
                                    &map, &layer.key,
                                )
                                .len();
                                (layer.label.clone(), count)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let grid_rows = map_schema
                    .map
                    .as_ref()
                    .map(|schema| {
                        schema
                            .grid_layers
                            .iter()
                            .map(|layer| {
                                map.grid_layers
                                    .get(&layer.key)
                                    .map_or(0, |grid| grid.rows.len())
                            })
                            .sum()
                    })
                    .unwrap_or(0);
                survey.map = Some(MapSummary {
                    name: eostudio_core::map_model::map_name(&map, map_schema).to_owned(),
                    width: eostudio_core::map_model::map_width(&map, map_schema),
                    height: eostudio_core::map_model::map_height(&map, map_schema),
                    entities,
                    grid_rows,
                });
            }
            maps.push(survey);
        } else {
            unhandled.push(path);
        }
    }

    sort_surveys(&mut pubs);
    sort_surveys(&mut server_pubs);
    sort_surveys(&mut maps);
    non_numeric_maps.sort();
    unhandled.sort();
    ServerSurvey {
        pubs,
        server_pubs,
        maps,
        non_numeric_maps,
        unhandled,
    }
}

fn sort_surveys(items: &mut [FileSurvey]) {
    items.sort_by(|left, right| left.path.cmp(&right.path));
}

fn normalize(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches("./").to_owned()
}

/// A client pub compared byte-for-byte with the same path in the server folder.
#[derive(Debug, Clone)]
pub struct PubComparison {
    pub path: String,
    pub client_len: usize,
    pub server_len: Option<usize>,
    pub identical: Option<bool>,
    pub diff: Option<FirstDiff>,
}

#[derive(Debug, Clone)]
pub struct EdfSurvey {
    pub path: String,
    pub encoding: EdfEncoding,
    pub lines: usize,
    pub trailing_newline: bool,
    pub byte_identical: bool,
    pub error: Option<String>,
    pub sample: Option<String>,
    pub diff: Option<FirstDiff>,
}

#[derive(Debug, Clone)]
pub struct EhfSurvey {
    pub path: String,
    pub lines: usize,
    pub trailing_newline: bool,
    pub tags: BTreeMap<String, usize>,
    pub untagged_lines: usize,
    pub byte_identical: bool,
    pub error: Option<String>,
    pub sample: Option<String>,
    pub diff: Option<FirstDiff>,
}

#[derive(Debug, Clone)]
pub struct TextFileSummary {
    pub path: String,
    pub bytes: usize,
    pub lines: usize,
    pub trailing_newline: bool,
    pub non_ascii_bytes: usize,
    pub sections: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AudioDirSurvey {
    pub dir: String,
    pub files: usize,
    pub extensions: Vec<(String, usize)>,
    pub formats: Vec<(String, usize)>,
}

/// Survey of the client directory (M0.5), excluding EGF files (surveyed by `eostudio-egf`).
#[derive(Debug, Clone)]
pub struct ClientSurvey {
    /// client/pub/* parsed with the same eolib pub types.
    pub pubs: Vec<FileSurvey>,
    /// client/pub/* compared with the same path under the server folder.
    pub pub_comparisons: Vec<PubComparison>,
    /// client/data/datNNN.edf decoded and re-encoded.
    pub edfs: Vec<EdfSurvey>,
    /// client/help/*.ehf decoded and re-encoded.
    pub ehfs: Vec<EhfSurvey>,
    /// client/config/setup.ini summary (encoding/format only).
    pub setup_ini: Option<TextFileSummary>,
    /// sfx/, mfx/ and jbox/ counts and detected formats.
    pub audio: Vec<AudioDirSurvey>,
    /// Other client files not covered by the tables above.
    pub other: Vec<String>,
}

/// Survey the client files, comparing client pubs against the server files.
pub fn survey_client(client_files: &[InputFile], server_files: &[InputFile]) -> ClientSurvey {
    let server_by_path: BTreeMap<String, &[u8]> = server_files
        .iter()
        .map(|file| (normalize(&file.path), file.bytes.as_slice()))
        .collect();

    let mut pubs = Vec::new();
    let mut pub_comparisons = Vec::new();
    let mut edfs = Vec::new();
    let mut ehfs = Vec::new();
    let mut setup_ini = None;
    let mut audio_files: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut other = Vec::new();
    let schemas = presets::load(vanilla::DEFAULT_PRESET);

    for file in client_files {
        let path = normalize(&file.path);
        let name = basename(&path);
        if let Some(rest) = path.strip_prefix("pub/") {
            if rest.contains('/') {
                other.push(path);
                continue;
            }
            let survey = if is_split_pub(name, "dat", ".eif")
                || is_split_pub(name, "dtn", ".enf")
                || is_split_pub(name, "dsl", ".esf")
                || is_split_pub(name, "dat", ".ecf")
            {
                vanilla::table_for_path(&path).map(|table| {
                    probe_schema(
                        &path,
                        format_for_table(&table),
                        &table,
                        &file.bytes,
                        &schemas,
                    )
                })
            } else {
                None
            };
            match survey {
                Some(survey) => pubs.push(survey),
                None => {
                    other.push(path.clone());
                    continue;
                }
            }
            let server = server_by_path.get(&path).copied();
            let diff = server.and_then(|server| first_diff(server, &file.bytes));
            pub_comparisons.push(PubComparison {
                path,
                client_len: file.bytes.len(),
                server_len: server.map(<[u8]>::len),
                identical: server.map(|server| server == file.bytes.as_slice()),
                diff,
            });
        } else if let Some(rest) = path.strip_prefix("data/") {
            if !rest.contains('/') && is_dat_edf(name) {
                edfs.push(survey_edf(&path, &file.bytes));
            } else {
                other.push(path);
            }
        } else if let Some(rest) = path.strip_prefix("help/") {
            if !rest.contains('/') && name.ends_with(".ehf") {
                ehfs.push(survey_ehf(&path, &file.bytes));
            } else {
                other.push(path);
            }
        } else if path == "config/setup.ini" {
            setup_ini = Some(summarize_text_file(&path, &file.bytes, true));
        } else if path.starts_with("gfx/") {
            // EGF files are surveyed by eostudio-egf; keep them out of `other`
            // only when that is the CLI's job.
            if !name.ends_with(".egf") {
                other.push(path);
            }
        } else if let Some(dir) = audio_dir(&path) {
            let extension = name
                .rsplit_once('.')
                .map(|(_, ext)| ext.to_ascii_lowercase())
                .unwrap_or_else(|| "(none)".to_owned());
            let format = detect_audio_format(name, &file.bytes);
            audio_files
                .entry(dir.to_owned())
                .or_default()
                .push((extension, format));
        } else {
            other.push(path);
        }
    }

    sort_surveys(&mut pubs);
    pub_comparisons.sort_by(|left, right| left.path.cmp(&right.path));
    edfs.sort_by(|left, right| left.path.cmp(&right.path));
    ehfs.sort_by(|left, right| left.path.cmp(&right.path));
    other.sort();

    let mut audio = Vec::new();
    for (dir, entries) in audio_files {
        let mut extensions = BTreeMap::new();
        let mut formats = BTreeMap::new();
        for (extension, format) in &entries {
            *extensions.entry(extension.clone()).or_insert(0) += 1;
            *formats.entry(format.clone()).or_insert(0) += 1;
        }
        audio.push(AudioDirSurvey {
            dir,
            files: entries.len(),
            extensions: extensions.into_iter().collect(),
            formats: formats.into_iter().collect(),
        });
    }

    ClientSurvey {
        pubs,
        pub_comparisons,
        edfs,
        ehfs,
        setup_ini,
        audio,
        other,
    }
}

fn is_dat_edf(name: &str) -> bool {
    let Some(stem) = name
        .strip_prefix("dat")
        .and_then(|rest| rest.strip_suffix(".edf"))
    else {
        return false;
    };
    stem.len() == 3 && stem.bytes().all(|b| b.is_ascii_digit())
}

fn audio_dir(path: &str) -> Option<&'static str> {
    if path.starts_with("sfx/") {
        Some("sfx")
    } else if path.starts_with("mfx/") {
        Some("mfx")
    } else if path.starts_with("jbox/") {
        Some("jbox")
    } else {
        None
    }
}

fn detect_audio_format(name: &str, bytes: &[u8]) -> String {
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return "WAV (RIFF/WAVE)".to_owned();
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"RMID" {
        return "RIFF RMID (RIFF/RMID)".to_owned();
    }
    if bytes.len() >= 4 && &bytes[..4] == b"MThd" {
        return "MIDI (MThd)".to_owned();
    }
    if name.to_ascii_lowercase().ends_with(".txt") {
        return "text".to_owned();
    }
    "unknown".to_owned()
}

fn survey_edf(path: &str, bytes: &[u8]) -> EdfSurvey {
    let Some(encoding) = edf::encoding_for_file(path) else {
        return EdfSurvey {
            path: path.to_owned(),
            encoding: EdfEncoding::Plain,
            lines: 0,
            trailing_newline: false,
            byte_identical: false,
            error: Some(format!("unknown EDF file number: {path}")),
            sample: None,
            diff: None,
        };
    };
    match EdfFile::decode(encoding, bytes) {
        Ok(file) => {
            let encoded = edf::encode_file(&file);
            match encoded {
                Ok(encoded) => {
                    let diff = first_diff(bytes, &encoded);
                    let sample = file
                        .lines
                        .iter()
                        .find(|line| !line.is_empty())
                        .map(|line| truncate(line, 100));
                    EdfSurvey {
                        path: path.to_owned(),
                        encoding: file.encoding,
                        lines: file.lines.len(),
                        trailing_newline: file.trailing_newline,
                        byte_identical: diff.is_none(),
                        error: None,
                        sample,
                        diff,
                    }
                }
                Err(error) => EdfSurvey {
                    path: path.to_owned(),
                    encoding: file.encoding,
                    lines: file.lines.len(),
                    trailing_newline: file.trailing_newline,
                    byte_identical: false,
                    error: Some(error.to_string()),
                    sample: None,
                    diff: None,
                },
            }
        }
        Err(error) => EdfSurvey {
            path: path.to_owned(),
            encoding,
            lines: 0,
            trailing_newline: false,
            byte_identical: false,
            error: Some(error.to_string()),
            sample: None,
            diff: None,
        },
    }
}

fn survey_ehf(path: &str, bytes: &[u8]) -> EhfSurvey {
    match EhfPage::decode(bytes) {
        Ok(page) => {
            let mut tags = BTreeMap::new();
            let mut untagged_lines = 0;
            for line in &page.lines {
                match &line.tag {
                    Some(tag) => {
                        let name = tag.split(' ').next().unwrap_or(tag).to_owned();
                        *tags.entry(name).or_insert(0) += 1;
                    }
                    None => untagged_lines += 1,
                }
            }
            let encoded = ehf::encode_file(&page);
            match encoded {
                Ok(encoded) => {
                    let diff = first_diff(bytes, &encoded);
                    let sample = page
                        .lines
                        .iter()
                        .find(|line| {
                            line.tag.is_some()
                                && !line.is_newline()
                                && !line.is_title()
                                && !line.text.is_empty()
                        })
                        .map(|line| truncate(&line.text, 90));
                    EhfSurvey {
                        path: path.to_owned(),
                        lines: page.lines.len(),
                        trailing_newline: page.trailing_newline,
                        tags,
                        untagged_lines,
                        byte_identical: diff.is_none(),
                        error: None,
                        sample,
                        diff,
                    }
                }
                Err(error) => EhfSurvey {
                    path: path.to_owned(),
                    lines: page.lines.len(),
                    trailing_newline: page.trailing_newline,
                    tags,
                    untagged_lines,
                    byte_identical: false,
                    error: Some(error.to_string()),
                    sample: None,
                    diff: None,
                },
            }
        }
        Err(error) => EhfSurvey {
            path: path.to_owned(),
            lines: 0,
            trailing_newline: false,
            tags: BTreeMap::new(),
            untagged_lines: 0,
            byte_identical: false,
            error: Some(error.to_string()),
            sample: None,
            diff: None,
        },
    }
}

fn summarize_text_file(path: &str, bytes: &[u8], collect_sections: bool) -> TextFileSummary {
    let text = crate::text::decode_cp1252(bytes);
    let mut non_ascii_bytes = 0;
    for &byte in bytes {
        if byte >= 0x80 {
            non_ascii_bytes += 1;
        }
    }
    let (lines, trailing_newline, error) = match crate::text::split_crlf(bytes) {
        Ok((lines, trailing)) => (lines.len(), trailing, None),
        Err(error) => (
            text.lines().count(),
            bytes.ends_with(b"\r\n"),
            Some(error.to_string()),
        ),
    };
    let mut sections = Vec::new();
    if collect_sections {
        for line in text.split("\r\n") {
            let trimmed = line.trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() > 2 {
                sections.push(trimmed[1..trimmed.len() - 1].to_owned());
            }
        }
    }
    TextFileSummary {
        path: path.to_owned(),
        bytes: bytes.len(),
        lines,
        trailing_newline,
        non_ascii_bytes,
        sections,
        error,
    }
}

fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(limit).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_tree(root: &std::path::Path) -> Vec<InputFile> {
        fn walk(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<InputFile>) {
            for entry in std::fs::read_dir(dir).expect("read dir") {
                let path = entry.expect("dir entry").path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else if path.is_file() {
                    let relative = path.strip_prefix(root).expect("relative path");
                    let relative = relative
                        .components()
                        .map(|part| part.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/");
                    out.push(InputFile {
                        path: relative,
                        bytes: std::fs::read(&path).expect("read file"),
                    });
                }
            }
        }
        let mut files = Vec::new();
        walk(root, root, &mut files);
        files.sort_by(|left, right| left.path.cmp(&right.path));
        files
    }

    #[test]
    fn server_testdata_parses_and_round_trips_known_files() {
        let Some(server) = eostudio_testdata::server() else {
            eprintln!("skipping: server test data is missing");
            return;
        };
        let files = read_tree(&server);
        let survey = survey_server(&files);
        assert_eq!(survey.pubs.len(), 4);
        assert_eq!(survey.server_pubs.len(), 5);
        assert_eq!(survey.maps.len(), 282);
        assert_eq!(survey.non_numeric_maps.len(), 7);
        assert_eq!(survey.unhandled.len(), 39);
        for file in survey
            .pubs
            .iter()
            .chain(survey.server_pubs.iter())
            .chain(survey.maps.iter())
        {
            assert!(
                file.parse_error.is_none(),
                "{}: {:?}",
                file.path,
                file.parse_error
            );
            assert!(file.serialize_error.is_none(), "{}", file.path);
        }
        let identical = survey
            .pubs
            .iter()
            .chain(survey.server_pubs.iter())
            .filter(|file| file.byte_identical == Some(true))
            .count();
        assert_eq!(
            identical, 9,
            "every pub and server pub round-trips through the schema codec"
        );
        let map_identical = survey
            .maps
            .iter()
            .filter(|file| file.byte_identical == Some(true))
            .count();
        assert_eq!(map_identical, 275);
    }

    #[test]
    fn first_diff_reports_offset_and_context() {
        let original = b"abcdefghijklmnopqrstuvwxyz0123456789";
        let mut changed = original.to_vec();
        changed[20] = b'X';
        let diff = first_diff(original, &changed).expect("diff");
        assert_eq!(diff.offset, 20);
        assert_eq!(diff.window_start, 4);
        assert_eq!(diff.original.len(), 32);
        assert_eq!(diff.roundtrip.len(), 32);
    }
}
