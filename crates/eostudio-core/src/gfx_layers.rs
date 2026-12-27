//! Per-frame paint layers stored beside a graphics library.
//!
//! The game-facing bitmap of a graphics frame is still the PNG resource under
//! `gfx/<file>/<id>.png` (the flattened picture). When a frame is painted on
//! more than one layer, its layer stack is stored next to the library in
//! `gfx/<file>/layers/<entry>/<resource>-<slice>.toml` with one PNG per layer
//! named `<resource>-<slice>-<index>.png` (index 0 is the bottom layer).
//!
//! The flattened resource is the source of truth: a layer file whose visible
//! layers do not flatten back to the frame pixels is stale and is dropped by
//! the project (the flattened picture wins). A frame with one plain
//! `Background` layer has no layer file at all.

use std::collections::BTreeSet;

use eostudio_egf::bitmap::Rgba8Image;
use serde::Deserialize;

use crate::gfx_paint::PaintKey;
use crate::gfx_sheet::SheetRect;

/// Default name of the single implicit layer of an untouched frame.
pub const DEFAULT_LAYER_NAME: &str = "Background";
/// Version stored in each layer stack TOML file.
pub const LAYER_FILE_VERSION: u32 = 1;

/// Stable identity of one frame's layer stack within its graphics library.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GfxLayerKey {
    pub file: String,
    pub entry_id: u32,
    pub resource: u32,
    pub slice: usize,
}

impl GfxLayerKey {
    pub fn new(file: impl Into<String>, entry_id: u32, resource: u32, slice: usize) -> Self {
        Self {
            file: file.into(),
            entry_id,
            resource,
            slice,
        }
    }
}

/// One layer of a frame's stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxLayer {
    pub name: String,
    pub visible: bool,
    /// Stored game pixels (opaque, with the client colour key for transparency).
    pub image: Rgba8Image,
}

/// The layer stack of one frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxFrameLayers {
    pub rect: SheetRect,
    /// Bottom to top.
    pub layers: Vec<GfxLayer>,
}

impl GfxFrameLayers {
    /// A frame with only its implicit default layer.
    pub fn single(image: Rgba8Image, rect: SheetRect) -> Self {
        Self {
            rect,
            layers: vec![GfxLayer {
                name: DEFAULT_LAYER_NAME.to_owned(),
                visible: true,
                image,
            }],
        }
    }

    /// Whether this stack needs a layer file on disk. A single plain
    /// `Background` layer lives only in the flattened resource bitmap.
    pub fn needs_layer_file(&self) -> bool {
        match self.layers.as_slice() {
            [] => false,
            [layer] => layer.name != DEFAULT_LAYER_NAME || !layer.visible,
            _ => true,
        }
    }
}

/// A layer stack found on disk that no longer matches its flattened frame
/// picture, kept so validation and Output can name the graphic until Save
/// removes the stale files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleGfxLayer {
    pub key: GfxLayerKey,
    pub reason: String,
}

/// Project-relative directory holding one entry's layer files.
pub fn layer_dir(file: &str, entry_id: u32) -> String {
    format!("gfx/{file}/layers/{entry_id}")
}

/// Project-relative TOML path of one frame's layer stack.
pub fn layer_toml_path(key: &GfxLayerKey) -> String {
    format!(
        "gfx/{}/layers/{}/{}-{}.toml",
        key.file, key.entry_id, key.resource, key.slice
    )
}

/// Project-relative PNG path of layer `index` (0 = bottom) of one frame.
pub fn layer_png_path(key: &GfxLayerKey, index: usize) -> String {
    format!(
        "gfx/{}/layers/{}/{}-{}-{}.png",
        key.file, key.entry_id, key.resource, key.slice, index
    )
}

/// Every project-relative file a layer stack of `layer_count` layers owns.
pub fn layer_stack_paths(key: &GfxLayerKey, layer_count: usize) -> BTreeSet<String> {
    let mut paths = BTreeSet::new();
    paths.insert(layer_toml_path(key));
    for index in 0..layer_count {
        paths.insert(layer_png_path(key, index));
    }
    paths
}

/// What a path under `gfx/<file>/layers/` names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayerPath {
    Toml(GfxLayerKey),
    Png { key: GfxLayerKey, index: usize },
}

/// Parses a project-relative layer file path. Returns `None` for other paths
/// (including ordinary resource PNGs and `_meta.toml`).
pub fn parse_layer_path(path: &str) -> Option<LayerPath> {
    let rest = path.strip_prefix("gfx/")?;
    let (file, rest) = rest.split_once('/')?;
    let (dir, rest) = rest.split_once('/')?;
    if dir != "layers" {
        return None;
    }
    let (entry, leaf) = rest.split_once('/')?;
    let entry_id = entry.parse::<u32>().ok()?;
    if leaf.contains('/') {
        return None;
    }
    if let Some(stem) = leaf.strip_suffix(".toml") {
        let (resource, slice) = parse_resource_slice(stem)?;
        return Some(LayerPath::Toml(GfxLayerKey {
            file: file.to_owned(),
            entry_id,
            resource,
            slice,
        }));
    }
    if let Some(stem) = leaf.strip_suffix(".png") {
        let (rest, index) = stem.rsplit_once('-')?;
        let index = index.parse::<usize>().ok()?;
        let (resource, slice) = parse_resource_slice(rest)?;
        return Some(LayerPath::Png {
            key: GfxLayerKey {
                file: file.to_owned(),
                entry_id,
                resource,
                slice,
            },
            index,
        });
    }
    None
}

fn parse_resource_slice(stem: &str) -> Option<(u32, usize)> {
    let (resource, slice) = stem.split_once('-')?;
    if slice.contains('-') {
        return None;
    }
    Some((resource.parse::<u32>().ok()?, slice.parse::<usize>().ok()?))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayersTomlRead {
    version: u32,
    entry: u32,
    resource: u32,
    slice: usize,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    layers: Vec<LayerTomlRead>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayerTomlRead {
    name: String,
    visible: bool,
}

/// Parses the metadata part of a layer stack TOML, without reading PNGs.
/// Returns the frame rectangle and the layer names/visibility in bottom-to-top
/// order, or a plain error message.
pub fn parse_layers_toml(
    key: &GfxLayerKey,
    text: &str,
) -> Result<(SheetRect, Vec<(String, bool)>), String> {
    let raw: LayersTomlRead =
        toml::from_str(text).map_err(|error| format!("invalid layer file: {error}"))?;
    if raw.version != LAYER_FILE_VERSION {
        return Err(format!("unsupported layer file version {}", raw.version));
    }
    if raw.entry != key.entry_id || raw.resource != key.resource || raw.slice != key.slice {
        return Err("layer file frame identity does not match its path".to_owned());
    }
    if raw.layers.is_empty() {
        return Err("layer file has no layers".to_owned());
    }
    for layer in &raw.layers {
        if layer.name.trim().is_empty() {
            return Err("a layer has an empty name".to_owned());
        }
    }
    let rect = SheetRect::new(raw.x, raw.y, raw.width, raw.height);
    if rect.width == 0 || rect.height == 0 {
        return Err("layer frame has zero size".to_owned());
    }
    Ok((
        rect,
        raw.layers
            .into_iter()
            .map(|layer| (layer.name, layer.visible))
            .collect(),
    ))
}

fn toml_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\u{08}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{0c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if u32::from(c) < 0x20 || u32::from(c) == 0x7f => {
                out.push_str(&format!("\\u{:04X}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Canonical, deterministic TOML for one frame's layer stack.
pub fn layers_toml(key: &GfxLayerKey, frame: &GfxFrameLayers) -> String {
    let mut out = String::new();
    out.push_str(&format!("version = {LAYER_FILE_VERSION}\n"));
    out.push_str(&format!("entry = {}\n", key.entry_id));
    out.push_str(&format!("resource = {}\n", key.resource));
    out.push_str(&format!("slice = {}\n", key.slice));
    out.push_str(&format!("x = {}\n", frame.rect.x));
    out.push_str(&format!("y = {}\n", frame.rect.y));
    out.push_str(&format!("width = {}\n", frame.rect.width));
    out.push_str(&format!("height = {}\n", frame.rect.height));
    for layer in &frame.layers {
        out.push_str("\n[[layers]]\n");
        out.push_str(&format!("name = {}\n", toml_string(&layer.name)));
        out.push_str(&format!("visible = {}\n", layer.visible));
    }
    out
}

/// Flattens the visible layers of a frame into the stored-pixel bitmap the
/// game draws. Pixels covered by no visible opaque layer become the keyed
/// transparent colour. For a single visible layer this returns that layer's
/// pixels unchanged.
pub fn flatten_layers(frame: &GfxFrameLayers, key: PaintKey) -> Rgba8Image {
    let width = frame.rect.width;
    let height = frame.rect.height;
    let transparent = key.erase_pixel();
    let mut pixels = transparent.repeat((width as usize) * (height as usize));
    for layer in frame.layers.iter().filter(|layer| layer.visible) {
        let copy_w = layer.image.width.min(width);
        let copy_h = layer.image.height.min(height);
        for y in 0..copy_h {
            for x in 0..copy_w {
                let at = ((y as usize * layer.image.width as usize) + x as usize) * 4;
                let Some(pixel) = layer.image.pixels.get(at..at + 4) else {
                    continue;
                };
                if key.is_transparent([pixel[0], pixel[1], pixel[2], pixel[3]]) {
                    continue;
                }
                let dest = ((y as usize * width as usize) + x as usize) * 4;
                if let Some(slot) = pixels.get_mut(dest..dest + 4) {
                    slot.copy_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
                }
            }
        }
    }
    Rgba8Image {
        width,
        height,
        pixels,
    }
}

/// Flips every layer of a frame horizontally or vertically.
pub fn flip_frame_layers(frame: &mut GfxFrameLayers, horizontal: bool) {
    for layer in &mut frame.layers {
        if let Some(flipped) = flip_image(&layer.image, horizontal) {
            layer.image = flipped;
        }
    }
}

/// Returns a horizontally or vertically mirrored copy of `image`.
pub fn flip_image(image: &Rgba8Image, horizontal: bool) -> Option<Rgba8Image> {
    let width = image.width as usize;
    let height = image.height as usize;
    if width == 0 || height == 0 || image.pixels.len() != width * height * 4 {
        return None;
    }
    let mut pixels = vec![0u8; image.pixels.len()];
    for y in 0..height {
        for x in 0..width {
            let sx = if horizontal { width - 1 - x } else { x };
            let sy = if horizontal { y } else { height - 1 - y };
            let src = (sy * width + sx) * 4;
            let dst = (y * width + x) * 4;
            pixels[dst..dst + 4].copy_from_slice(&image.pixels[src..src + 4]);
        }
    }
    Some(Rgba8Image {
        width: image.width,
        height: image.height,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32, fill: [u8; 4]) -> Rgba8Image {
        Rgba8Image {
            width,
            height,
            pixels: fill.repeat((width * height) as usize),
        }
    }

    #[test]
    fn plain_single_layer_needs_no_file_but_named_or_hidden_does() {
        let frame = GfxFrameLayers::single(image(2, 2, [0, 0, 0, 255]), SheetRect::new(0, 0, 2, 2));
        assert!(!frame.needs_layer_file());
        let mut renamed = frame.clone();
        renamed.layers[0].name = "Ground".to_owned();
        assert!(renamed.needs_layer_file());
        let mut hidden = frame.clone();
        hidden.layers[0].visible = false;
        assert!(hidden.needs_layer_file());
        let mut two = frame.clone();
        two.layers.push(GfxLayer {
            name: "Top".to_owned(),
            visible: true,
            image: image(2, 2, [0, 0, 0, 255]),
        });
        assert!(two.needs_layer_file());
    }

    #[test]
    fn flatten_uses_visible_layers_and_transparent_key() {
        let mut bottom = image(2, 1, [0, 0, 0, 255]);
        bottom.pixels[0..4].copy_from_slice(&[255, 0, 0, 255]);
        let mut top = image(2, 1, [0, 0, 0, 255]);
        top.pixels[4..8].copy_from_slice(&[0, 255, 0, 255]);
        let frame = GfxFrameLayers {
            rect: SheetRect::new(0, 0, 2, 1),
            layers: vec![
                GfxLayer {
                    name: "Bottom".to_owned(),
                    visible: true,
                    image: bottom,
                },
                GfxLayer {
                    name: "Top".to_owned(),
                    visible: true,
                    image: top,
                },
            ],
        };
        let flat = flatten_layers(&frame, PaintKey::Black);
        assert_eq!(&flat.pixels[0..4], &[255, 0, 0, 255]);
        assert_eq!(&flat.pixels[4..8], &[0, 255, 0, 255]);
        let mut hidden = frame.clone();
        hidden.layers[1].visible = false;
        let flat = flatten_layers(&hidden, PaintKey::Black);
        assert_eq!(&flat.pixels[0..4], &[255, 0, 0, 255]);
        assert_eq!(&flat.pixels[4..8], &[0, 0, 0, 255]);
        // A single visible layer round-trips its exact pixels.
        let single = flatten_layers(&frame, PaintKey::Black);
        let single = GfxFrameLayers {
            rect: SheetRect::new(0, 0, 2, 1),
            layers: vec![GfxLayer {
                name: DEFAULT_LAYER_NAME.to_owned(),
                visible: true,
                image: single,
            }],
        };
        assert_eq!(
            flatten_layers(&single, PaintKey::Black),
            single.layers[0].image
        );
    }

    #[test]
    fn layer_paths_round_trip_and_toml_is_canonical() {
        let key = GfxLayerKey::new("gfx021", 7, 101, 0);
        let toml_path = layer_toml_path(&key);
        assert_eq!(toml_path, "gfx/gfx021/layers/7/101-0.toml");
        assert_eq!(
            parse_layer_path(&toml_path),
            Some(LayerPath::Toml(key.clone()))
        );
        let png_path = layer_png_path(&key, 2);
        assert_eq!(png_path, "gfx/gfx021/layers/7/101-0-2.png");
        assert_eq!(
            parse_layer_path(&png_path),
            Some(LayerPath::Png {
                key: key.clone(),
                index: 2
            })
        );
        assert_eq!(parse_layer_path("gfx/gfx021/101.png"), None);

        let frame = GfxFrameLayers {
            rect: SheetRect::new(1, 2, 3, 4),
            layers: vec![
                GfxLayer {
                    name: "Bottom \"one\"".to_owned(),
                    visible: true,
                    image: image(3, 4, [0, 0, 0, 255]),
                },
                GfxLayer {
                    name: "Top".to_owned(),
                    visible: false,
                    image: image(3, 4, [0, 0, 0, 255]),
                },
            ],
        };
        let text = layers_toml(&key, &frame);
        assert_eq!(text, layers_toml(&key, &frame));
        let (rect, layers) = parse_layers_toml(&key, &text).expect("parse");
        assert_eq!(rect, frame.rect);
        assert_eq!(
            layers,
            vec![
                ("Bottom \"one\"".to_owned(), true),
                ("Top".to_owned(), false)
            ]
        );
        let wrong = GfxLayerKey::new("gfx021", 8, 101, 0);
        assert!(parse_layers_toml(&wrong, &text).is_err());
    }

    #[test]
    fn flip_image_mirrors_both_axes() {
        let mut img = image(3, 2, [0, 0, 0, 255]);
        img.pixels[0..4].copy_from_slice(&[255, 0, 0, 255]);
        let h = flip_image(&img, true).expect("flip");
        assert_eq!(&h.pixels[8..12], &[255, 0, 0, 255]);
        let v = flip_image(&img, false).expect("flip");
        assert_eq!(&v.pixels[12..16], &[255, 0, 0, 255]);
    }
}
