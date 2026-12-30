//! `gui-export` command: resolved GUI data, sprite PNGs, schemas, guide and
//! the example viewer page.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use eostudio_core::client_tables::ClientTables;
use eostudio_core::gui::{GuiData, builtin, builtin_for_preset};
use eostudio_core::project::{NativeFs, Project};
use eostudio_egf::bitmap::{Rgba8Image, decode_dib};
use eostudio_egf::read_egf;
use eostudio_formats::edf::decode_file;
use eostudio_formats::gui_export::model::{ExportPicture, used_sprites};
use eostudio_formats::gui_export::pictures::FigureImages;
use eostudio_formats::gui_export::{
    GuiExportFormat, GuiExportOptions, GuiPictures, SpriteImages, file_size_label, picture_defs,
    picture_sources, project_texts, record_picture_sources, record_picture_values,
    render_gui_export_with_figures, texts_from_tables,
};
use eostudio_render::types::{BitmapRef, BitmapSource, ComposeCache, ComposeLayer, Rgba8};
use eostudio_render::{
    Appearance, Camera, CharacterAction, Direction, Equipment, Gender, Scene, character_sprites,
    rasterise,
};

pub fn gui_export(args: &[String]) -> Result<()> {
    let mut options = GuiExportOptions::default();
    let mut builtin_mode = false;
    let mut preset = "0.3.x".to_owned();
    let mut client_dir: Option<PathBuf> = None;
    let mut positional = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--format" => {
                let value = iter.next().ok_or_else(|| {
                    crate::usage_error_value("gui-export", "--format needs a value")
                })?;
                options.format = match GuiExportFormat::parse(value) {
                    Some(format) => format,
                    None => {
                        return crate::usage_error(
                            "gui-export",
                            format!("unknown GUI export format `{value}`"),
                        );
                    }
                };
            }
            "--pictures" => {
                let value = iter.next().ok_or_else(|| {
                    crate::usage_error_value("gui-export", "--pictures needs a value")
                })?;
                options.pictures = match GuiPictures::parse(value) {
                    Some(pictures) => pictures,
                    None => {
                        return crate::usage_error(
                            "gui-export",
                            format!("unknown pictures mode `{value}`"),
                        );
                    }
                };
            }
            "--all-sprites" => options.all_sprites = true,
            "--include-pictures"
            | "--include-item-pictures"
            | "--item-pictures"
            | "--game-pictures" => options.include_pictures = true,
            "--no-include-pictures" => options.include_pictures = false,
            "--previews" => options.include_previews = true,
            "--no-previews" => options.include_previews = false,
            "--no-guide" => options.include_guide = false,
            "--no-example" => options.include_example = false,
            "--builtin" => builtin_mode = true,
            "--preset" => {
                let value = iter.next().ok_or_else(|| {
                    crate::usage_error_value("gui-export", "--preset needs a value")
                })?;
                preset = match value.to_ascii_lowercase().as_str() {
                    "0.3.x" | "0.3.29k" => "0.3.x".to_owned(),
                    "0.0.28" => "0.0.28".to_owned(),
                    _ => {
                        return crate::usage_error(
                            "gui-export",
                            format!("unknown GUI preset `{value}` (expected 0.3.x or 0.0.28)"),
                        );
                    }
                };
            }
            "--client" => {
                let value = iter.next().ok_or_else(|| {
                    crate::usage_error_value("gui-export", "--client needs a directory")
                })?;
                crate::reject_dash_argument("gui-export", value)?;
                client_dir = Some(PathBuf::from(value));
            }
            other if other.starts_with('-') => {
                return crate::unknown_option("gui-export", other);
            }
            other => positional.push(other.to_owned()),
        }
    }
    let (project_dir, out_dir) = if builtin_mode {
        if positional.len() != 1 {
            return crate::usage_error("gui-export", "gui-export --builtin needs <out_dir>");
        }
        (None, PathBuf::from(&positional[0]))
    } else {
        if positional.len() != 2 {
            return crate::usage_error("gui-export", "gui-export needs <project_dir> <out_dir>");
        }
        (
            Some(PathBuf::from(&positional[0])),
            PathBuf::from(&positional[1]),
        )
    };
    let client_gfx = client_dir.as_deref().map(|path| {
        if path.join("gfx").is_dir() {
            path.join("gfx")
        } else {
            path.to_path_buf()
        }
    });
    let client_data = client_dir.as_deref().map(|path| path.join("data"));

    let (data, words, images, figures) = if let Some(project_dir) = &project_dir {
        let root = project_dir.to_string_lossy().into_owned();
        let project = Project::load(&NativeFs, &root)
            .with_context(|| format!("loading project {}", project_dir.display()))?;
        let data = project.gui_data();
        let words = project_texts(&project, &data)?;
        let mut needed = sprite_sources(&data, options.all_sprites);
        needed.extend(picture_sources(&data));
        if options.include_pictures {
            options.record_pictures = record_picture_values(&project);
            needed.extend(record_picture_sources(&data, &options.record_pictures));
        }
        let mut images = SpriteImages::new();
        let mut client_cache = BTreeMap::new();
        for (file, graphic) in &needed {
            let name = format!("gfx{file:03}");
            if let Ok(image) = project.gfx_load_image(&NativeFs, &root, &name, *graphic) {
                images.insert((*file, *graphic), image);
            } else if let Some(gfx_dir) = &client_gfx
                && let Some(image) = load_client_image(gfx_dir, &mut client_cache, *file, *graphic)
            {
                images.insert((*file, *graphic), image);
            }
        }
        let figure_source = ProjectGfxSource::new(&project, &root, &project.client_tables);
        let figures = render_figures(&data, &figure_source);
        options.preset = Some(project.manifest.preset.clone());
        (data, words, images, figures)
    } else {
        let data = if preset == "0.0.28" {
            builtin_for_preset("0.0.28").clone()
        } else {
            builtin().clone()
        };
        let tables = if let Some(data_dir) = &client_data {
            load_tables(data_dir, &data)
        } else {
            BTreeMap::new()
        };
        let words = texts_from_tables(&data, &tables);
        let mut needed = sprite_sources(&data, options.all_sprites);
        needed.extend(picture_sources(&data));
        let mut images = SpriteImages::new();
        let mut figures = FigureImages::new();
        if let Some(gfx_dir) = &client_gfx {
            let mut cache = BTreeMap::new();
            for (file, graphic) in &needed {
                if let Some(image) = load_client_image(gfx_dir, &mut cache, *file, *graphic) {
                    images.insert((*file, *graphic), image);
                }
            }
            let tables = if preset == "0.0.28" {
                eostudio_core::client_tables::defaults_0028_shared()
            } else {
                eostudio_core::client_tables::defaults_03x_shared()
            };
            let source = ClientGfxSource::new(gfx_dir.clone(), tables);
            figures = render_figures(&data, &source);
        }
        options.preset = Some(preset.clone());
        (data, words, images, figures)
    };

    let rendered = render_gui_export_with_figures(&data, &words, &images, &figures, &options)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    fs::create_dir_all(&out_dir)
        .with_context(|| format!("creating output folder {}", out_dir.display()))?;
    for (relative, bytes) in &rendered.files {
        let path = out_dir.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("creating folder {}", parent.display()))?;
        }
        fs::write(&path, bytes).with_context(|| format!("writing {}", path.display()))?;
    }
    let picture_files: Vec<&Vec<u8>> = rendered
        .files
        .iter()
        .filter(|(path, _)| path.starts_with("pictures/"))
        .map(|(_, bytes)| bytes)
        .collect();
    let picture_bytes: usize = picture_files.iter().map(|bytes| bytes.len()).sum();
    let picture_text = if picture_files.is_empty() {
        String::new()
    } else {
        format!(
            ", {} picture files ({})",
            picture_files.len(),
            file_size_label(picture_bytes)
        )
    };
    println!(
        "exported {} screens, {} pictures and {} files{} to {}{}",
        rendered.screens,
        rendered.sprites + rendered.model.pictures.len(),
        rendered.files.len(),
        picture_text,
        out_dir.display(),
        if rendered.missing_pictures > 0 {
            format!(" ({} picture(s) without images)", rendered.missing_pictures)
        } else {
            String::new()
        }
    );
    Ok(())
}

fn sprite_sources(data: &GuiData, all: bool) -> BTreeSet<(u32, u32)> {
    let keys = used_sprites(data, all);
    keys.into_iter()
        .filter_map(|key| data.sprites.get(&key))
        .map(|sprite| (sprite.file, sprite.graphic))
        .collect()
}

fn load_tables(data_dir: &Path, data: &GuiData) -> BTreeMap<u32, Vec<String>> {
    let mut tables = BTreeMap::new();
    let numbers: BTreeSet<u32> = data.texts.values().map(|text| text.table).collect();
    for number in numbers {
        let path = data_dir.join(format!("dat{number:03}.edf"));
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let name = format!("dat{number:03}.edf");
        if let Ok(file) = decode_file(&name, &bytes) {
            tables.insert(number, file.lines);
        }
    }
    tables
}

fn load_client_image(
    gfx_dir: &Path,
    cache: &mut BTreeMap<u32, Option<eostudio_egf::EgfContents>>,
    file: u32,
    graphic: u32,
) -> Option<eostudio_egf::bitmap::Rgba8Image> {
    let contents = cache.entry(file).or_insert_with(|| {
        let path = gfx_dir.join(format!("gfx{file:03}.egf"));
        fs::read(&path).ok().and_then(|bytes| read_egf(&bytes).ok())
    });
    let contents = contents.as_ref()?;
    let (_, dib) = contents.bitmaps.iter().find(|(id, _)| *id == graphic)?;
    decode_dib(dib).ok().map(|(image, _)| image)
}

fn render_figures(data: &GuiData, source: &dyn BitmapSource) -> FigureImages {
    let mut out = FigureImages::new();
    for picture in picture_defs(data).values() {
        if picture.figure.is_none() {
            continue;
        }
        let Some(value) = picture.value.as_deref() else {
            continue;
        };
        if let Some(image) = render_figure_picture(picture, source) {
            out.insert(value.to_owned(), image);
        }
    }
    out
}

fn render_figure_picture(picture: &ExportPicture, source: &dyn BitmapSource) -> Option<Rgba8Image> {
    let figure = picture.figure.as_ref()?;
    let gender = if figure.gender == 0 {
        Gender::Male
    } else {
        Gender::Female
    };
    let appearance = Appearance {
        gender,
        skin: figure.skin,
        hair_style: figure.hair_style,
        hair_color: figure.hair_color,
    };
    let direction = Direction::from_u8(u8::try_from(figure.direction.clamp(0, 3)).ok()?)
        .unwrap_or(Direction::Down);
    let sprites = character_sprites(
        appearance,
        Equipment::none(),
        direction,
        CharacterAction::Stand,
        0,
        (0, 0),
        source,
    );
    let dst = sprites.first()?.dst;
    let scene = Scene {
        sprites,
        lines: Vec::new(),
        clear: Some([0, 0, 0]),
    };
    let image = rasterise(&scene, source, 68, 84, Camera::new(dst.0, dst.1, 1));
    let mut pixels = image.pixels;
    for pixel in pixels.as_chunks_mut::<4>().0 {
        if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
            pixel[3] = 0;
        }
    }
    Some(Rgba8Image {
        width: image.width,
        height: image.height,
        pixels,
    })
}

struct ClientGfxSource {
    dir: PathBuf,
    files: RefCell<HashMap<u32, Option<eostudio_egf::EgfContents>>>,
    bitmaps: RefCell<HashMap<BitmapRef, Option<Arc<Rgba8>>>>,
    composed: Mutex<ComposeCache>,
    tables: Arc<ClientTables>,
}

impl ClientGfxSource {
    fn new(dir: PathBuf, tables: Arc<ClientTables>) -> Self {
        Self {
            dir,
            files: RefCell::new(HashMap::new()),
            bitmaps: RefCell::new(HashMap::new()),
            composed: Mutex::new(ComposeCache::new()),
            tables,
        }
    }

    fn load(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        if let Some(found) = self.bitmaps.borrow().get(&r) {
            return found.clone();
        }
        let number = u32::from(r.gfx);
        let decoded = {
            let mut files = self.files.borrow_mut();
            let contents = files.entry(number).or_insert_with(|| {
                let path = self.dir.join(format!("gfx{number:03}.egf"));
                fs::read(path).ok().and_then(|bytes| read_egf(&bytes).ok())
            });
            contents
                .as_ref()
                .and_then(|contents| contents.bitmaps.iter().find(|(id, _)| *id == r.id))
                .and_then(|(_, dib)| decode_dib(dib).ok())
                .map(|(image, _)| {
                    Arc::new(Rgba8 {
                        width: image.width,
                        height: image.height,
                        pixels: image.pixels,
                    })
                })
        };
        self.bitmaps.borrow_mut().insert(r, decoded.clone());
        decoded
    }
}

impl BitmapSource for ClientGfxSource {
    fn client_tables(&self) -> Arc<ClientTables> {
        self.tables.clone()
    }

    fn size(&self, r: BitmapRef) -> Option<(u32, u32)> {
        if let Some(size) = self.composed.lock().ok().and_then(|cache| cache.size(r)) {
            return Some(size);
        }
        let image = self.load(r)?;
        Some((image.width, image.height))
    }

    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        if let Some(image) = self.composed.lock().ok().and_then(|cache| cache.pixels(r)) {
            return Some(image);
        }
        self.load(r)
    }

    fn compose_cell(&self, width: u32, height: u32, layers: &[ComposeLayer]) -> Option<BitmapRef> {
        let inputs: Vec<Option<Arc<Rgba8>>> =
            layers.iter().map(|layer| self.load(layer.src)).collect();
        self.composed
            .lock()
            .ok()?
            .resolve(width, height, layers, &inputs)
    }
}

struct ProjectGfxSource<'a> {
    project: &'a Project,
    root: String,
    bitmaps: RefCell<HashMap<BitmapRef, Option<Arc<Rgba8>>>>,
    composed: Mutex<ComposeCache>,
    tables: Arc<ClientTables>,
}

impl<'a> ProjectGfxSource<'a> {
    fn new(project: &'a Project, root: &str, tables: &ClientTables) -> Self {
        Self {
            project,
            root: root.to_owned(),
            bitmaps: RefCell::new(HashMap::new()),
            composed: Mutex::new(ComposeCache::new()),
            tables: Arc::new(tables.clone()),
        }
    }

    fn load(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        if let Some(found) = self.bitmaps.borrow().get(&r) {
            return found.clone();
        }
        let name = format!("gfx{:03}", r.gfx);
        let decoded = self
            .project
            .gfx_load_image(&NativeFs, &self.root, &name, r.id)
            .ok()
            .map(|image| {
                Arc::new(Rgba8 {
                    width: image.width,
                    height: image.height,
                    pixels: image.pixels,
                })
            });
        self.bitmaps.borrow_mut().insert(r, decoded.clone());
        decoded
    }
}

impl BitmapSource for ProjectGfxSource<'_> {
    fn client_tables(&self) -> Arc<ClientTables> {
        self.tables.clone()
    }

    fn size(&self, r: BitmapRef) -> Option<(u32, u32)> {
        if let Some(size) = self.composed.lock().ok().and_then(|cache| cache.size(r)) {
            return Some(size);
        }
        let image = self.load(r)?;
        Some((image.width, image.height))
    }

    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        if let Some(image) = self.composed.lock().ok().and_then(|cache| cache.pixels(r)) {
            return Some(image);
        }
        self.load(r)
    }

    fn compose_cell(&self, width: u32, height: u32, layers: &[ComposeLayer]) -> Option<BitmapRef> {
        let inputs: Vec<Option<Arc<Rgba8>>> =
            layers.iter().map(|layer| self.load(layer.src)).collect();
        self.composed
            .lock()
            .ok()?
            .resolve(width, height, layers, &inputs)
    }
}
