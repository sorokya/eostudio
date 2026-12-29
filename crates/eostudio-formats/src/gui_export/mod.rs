//! GUI export: resolved JSON/XML data, sprite PNGs, schemas, guide and the
//! dependency-free example page.
//!
//! The export is built from [`eostudio_core::gui::GuiData`] without touching
//! the core crate's files. Every core model struct is destructured completely
//! in [`model`] so new fields cannot be dropped silently.

pub mod model;

use std::collections::{BTreeMap, BTreeSet};

use eostudio_core::gui::GuiData;
use eostudio_core::project::Project;
use eostudio_egf::bitmap::Rgba8Image;
use thiserror::Error;

pub use model::{
    EXPORT_FORMAT, EXPORT_VERSION, ExportAlign, ExportCaseFields, ExportCondition, ExportEditLook,
    ExportEditRounded, ExportEditStrength, ExportElement, ExportElementKind,
    ExportFigureAppearance, ExportMessages, ExportOperand, ExportPicture, ExportPictureKindRule,
    ExportPreview, ExportScreen, ExportScreenSample, ExportTheme, ExportValue, GuiExport,
    build_export, picture_defs, picture_defs_for_records, picture_sources, record_picture_sources,
    record_picture_values,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiExportFormat {
    Json,
    Xml,
}

impl GuiExportFormat {
    pub const ALL: [Self; 2] = [Self::Json, Self::Xml];

    pub const fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Xml,
            _ => Self::Json,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Json => "JSON (one file)",
            Self::Xml => "XML (one file per screen)",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "json" => Some(Self::Json),
            "xml" => Some(Self::Xml),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiPictures {
    /// One PNG per sprite part (normal, states, frame strips).
    Parts,
    /// One PNG per source game graphic, with rectangles in the data.
    Sheet,
}

impl GuiPictures {
    pub const ALL: [Self; 2] = [Self::Parts, Self::Sheet];

    pub const fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Sheet,
            _ => Self::Parts,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Parts => "One file per part",
            Self::Sheet => "One sheet per graphic",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "parts" | "part" | "cuts" => Some(Self::Parts),
            "sheet" | "sheets" => Some(Self::Sheet),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuiExportOptions {
    pub format: GuiExportFormat,
    pub pictures: GuiPictures,
    pub include_example: bool,
    pub include_guide: bool,
    pub include_previews: bool,
    pub all_sprites: bool,
    /// Include every item, spell and NPC picture from the project records in
    /// addition to the sample pictures always exported for the example data
    /// (off by default).
    pub include_pictures: bool,
    /// `(graphics library, graphic number)` pairs from project records; used
    /// when `include_pictures` is true.
    pub record_pictures: BTreeSet<(u32, i64)>,
    /// The GUI preset the data belongs to (`0.3.x` or `0.0.28`); used to pick
    /// the matching effect files. When absent the export detects it from data.
    pub preset: Option<String>,
}

impl Default for GuiExportOptions {
    fn default() -> Self {
        Self {
            format: GuiExportFormat::Json,
            pictures: GuiPictures::Parts,
            include_example: true,
            include_guide: true,
            include_previews: false,
            all_sprites: false,
            include_pictures: false,
            record_pictures: BTreeSet::new(),
            preset: None,
        }
    }
}

/// Decoded game graphics keyed by `(gfx file number, resource id)`.
pub type SpriteImages = BTreeMap<(u32, u32), Rgba8Image>;

/// Number of files and bytes the sample item, spell and NPC pictures would use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PictureFileStats {
    pub files: usize,
    pub bytes: usize,
}

/// Size label for a byte count (`0 bytes`, `12.3 KB`, `1.4 MB`).
pub fn file_size_label(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= MB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else if bytes as f64 >= KB {
        format!("{:.1} KB", bytes as f64 / KB)
    } else {
        format!("{bytes} bytes")
    }
}

/// Encodes the project record pictures without writing a full export; used
/// to tell the user how many files and bytes the option adds.
pub fn record_picture_stats(
    data: &GuiData,
    records: &BTreeSet<(u32, i64)>,
    images: &SpriteImages,
    figures: &crate::gui_export::pictures::FigureImages,
) -> Result<PictureFileStats, GuiExportError> {
    let theme = model::export_theme(&data.theme);
    let mut defs = picture_defs_for_records(data, records);
    let mut missing = 0usize;
    let files =
        pictures::build_picture_files_for(&theme, &mut defs, images, figures, &mut missing)?;
    Ok(PictureFileStats {
        files: files.len(),
        bytes: files.values().map(Vec::len).sum(),
    })
}

#[derive(Debug, Clone)]
pub struct RenderedGuiExport {
    /// Relative path in the output folder → file bytes.
    pub files: BTreeMap<String, Vec<u8>>,
    /// The resolved model (also serialized into the export folder).
    pub model: GuiExport,
    pub screens: usize,
    pub sprites: usize,
    pub missing_pictures: usize,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum GuiExportError {
    #[error("invalid GUI JSON export: {0}")]
    Json(String),
    #[error("invalid GUI XML export: {0}")]
    Xml(String),
    #[error("sprite `{sprite}`: {message}")]
    Sprite { sprite: String, message: String },
    #[error("picture output name collision for `{name}`")]
    SpriteNameCollision { name: String },
    #[error("could not encode sprite `{sprite}`: {message}")]
    SpriteEncode { sprite: String, message: String },
    #[error("could not read GUI text table `{table}`: {message}")]
    TextTable { table: String, message: String },
    #[error("could not read the interface effects: {0}")]
    Effects(String),
}

/// Resolves `{text:key}` definitions against decoded string tables.
pub fn texts_from_tables(
    data: &GuiData,
    tables: &BTreeMap<u32, Vec<String>>,
) -> BTreeMap<String, String> {
    let mut words = BTreeMap::new();
    for text in data.texts.values() {
        if text.line == 0 {
            continue;
        }
        let Some(lines) = tables.get(&text.table) else {
            continue;
        };
        if let Some(words_at_line) = lines.get((text.line - 1) as usize) {
            words.insert(text.key.clone(), words_at_line.clone());
        }
    }
    words
}

/// Reads the project's `client/strings/datNNN.toml` files into text words.
pub fn project_texts(
    project: &Project,
    data: &GuiData,
) -> Result<BTreeMap<String, String>, GuiExportError> {
    let mut tables: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for (path, bytes) in &project.client_files {
        let Some(stem) = path
            .strip_prefix("strings/")
            .and_then(|rest| rest.strip_suffix(".toml"))
        else {
            continue;
        };
        let Some(number) = stem.strip_prefix("dat") else {
            continue;
        };
        let Ok(table) = number.parse::<u32>() else {
            continue;
        };
        let file = crate::client::edf_project_from_toml(path, bytes).map_err(|error| {
            GuiExportError::TextTable {
                table: path.clone(),
                message: error.to_string(),
            }
        })?;
        tables.insert(table, file.lines);
    }
    Ok(texts_from_tables(data, &tables))
}

/// Builds the complete export in memory. The caller writes `files` into the
/// chosen output folder; nothing here touches the filesystem.
pub fn render_gui_export(
    data: &GuiData,
    words: &BTreeMap<String, String>,
    images: &SpriteImages,
    options: &GuiExportOptions,
) -> Result<RenderedGuiExport, GuiExportError> {
    render_gui_export_with_figures(
        data,
        words,
        images,
        &crate::gui_export::pictures::FigureImages::new(),
        options,
    )
}

/// Like [`render_gui_export`] with pre-rendered sample figure pictures keyed
/// by the figure value key. Game picture PNGs are cut from `images`.
pub fn render_gui_export_with_figures(
    data: &GuiData,
    words: &BTreeMap<String, String>,
    images: &SpriteImages,
    figures: &crate::gui_export::pictures::FigureImages,
    options: &GuiExportOptions,
) -> Result<RenderedGuiExport, GuiExportError> {
    let mut model = build_export(
        data,
        words,
        options.all_sprites,
        options.include_previews,
        options.preset.as_deref(),
    )?;
    if options.include_pictures && !options.record_pictures.is_empty() {
        for (key, picture) in picture_defs_for_records(data, &options.record_pictures) {
            model.pictures.entry(key).or_insert(picture);
        }
    }
    let mut files = BTreeMap::new();
    let mut missing_pictures = 0usize;
    let sprite_files = crate::gui_export::sprites::build_sprite_cuts(
        &mut model,
        images,
        options.pictures,
        &mut missing_pictures,
    )?;
    files.extend(sprite_files);
    let picture_files = crate::gui_export::pictures::build_picture_files(
        &mut model,
        images,
        figures,
        &mut missing_pictures,
    )?;
    files.extend(picture_files);
    files.insert(
        "gui.schema.json".to_owned(),
        crate::gui_export::schema::json_schema()?.into_bytes(),
    );
    files.insert(
        "gui.xsd".to_owned(),
        crate::gui_export::schema::xsd()?.into_bytes(),
    );
    files.insert(
        "LICENSE.txt".to_owned(),
        format!("{}\n", crate::gui_export::guide::LICENSE_NOTE).into_bytes(),
    );
    files.insert(
        "read_export.py".to_owned(),
        include_str!("read_export.py").as_bytes().to_vec(),
    );
    if options.include_guide {
        files.insert(
            "GUIDE.md".to_owned(),
            crate::gui_export::guide::guide(&model).into_bytes(),
        );
    }
    if options.include_example {
        files.extend(crate::gui_export::example::example_files(&model)?);
    }
    match options.format {
        GuiExportFormat::Json => {
            files.insert(
                "gui.json".to_owned(),
                crate::gui_export::json::write_json(&model)?.into_bytes(),
            );
        }
        GuiExportFormat::Xml => {
            let xml_files = crate::gui_export::xml::write_xml(&model)?;
            files.extend(xml_files);
        }
    }
    let screens = model.screens.len();
    let sprites = model.sprites.len();
    Ok(RenderedGuiExport {
        files,
        model,
        screens,
        sprites,
        missing_pictures,
    })
}

pub mod example;
pub mod guide;
pub mod json;
pub mod pictures;
pub mod schema;
pub mod sprites;
pub mod xml;

#[cfg(test)]
mod tests;
