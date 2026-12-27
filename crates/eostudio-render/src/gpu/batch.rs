//! Instanced sprite batcher for [`Scene`]s (M4 R1b).
//!
//! Sprites are drawn in strict scene order. Consecutive sprites that share an
//! atlas page and blend mode are merged into one instanced draw call. The
//! three pipelines implement the client's blend modes from
//! `docs/rendering/map.md` §5 and `docs/rendering/actors.md` §0.1:
//!
//! - `Keyed`: discard pure black, replace the destination.
//! - `PixelKeyed`: per-layer hat sheet composition only: discard the source
//!   bitmap's `(1, 32)` colour (black when the bitmap is smaller than 2×33)
//!   and keep pure black opaque, replacing the destination. The finished
//!   composed character cell is drawn with `Keyed`, `Alpha` or `Half`, whose
//!   black key cuts away what is underneath.
//! - `Alpha(a)`: discard pure black, fixed-function `SrcAlpha` /
//!   `OneMinusSrcAlpha` blend with the per-instance alpha in the fragment
//!   output, giving `d + (s - d) * a / 255`.
//! - `Half`: discard pure black, fixed-function constant blend factor 0.5,
//!   giving `(s + d) / 2`.

use std::collections::HashMap;

use bevel::wgpu;

use crate::types::{BitmapRef, BitmapSource, Blend, Camera, IRect, Rgba8, Scene};

use super::atlas::{Atlas, AtlasConfig};

/// Stride of one instance record in bytes (five `vec4<f32>` attributes).
const INSTANCE_STRIDE: u64 = 80;

/// Stride of one line vertex in bytes (`vec2<f32>` position and `vec4<f32>` colour).
const LINE_STRIDE: u64 = 24;

const LINE_ATTRIBUTES: &[wgpu::VertexAttribute] = &[
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 0,
        shader_location: 0,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x4,
        offset: 8,
        shader_location: 1,
    },
];

const INSTANCE_ATTRIBUTES: &[wgpu::VertexAttribute] = &[
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x4,
        offset: 0,
        shader_location: 0,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x4,
        offset: 16,
        shader_location: 1,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x4,
        offset: 32,
        shader_location: 2,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x4,
        offset: 48,
        shader_location: 3,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x4,
        offset: 64,
        shader_location: 4,
    },
];

/// The target texture a [`SpriteRenderer`] draws into.
#[derive(Clone, Copy)]
pub struct TargetView<'a> {
    pub view: &'a wgpu::TextureView,
    pub format: wgpu::TextureFormat,
    pub size: (u32, u32),
}

/// What [`SpriteRenderer::prepare`] did with the scene.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PrepareStats {
    /// Sprites that produced an instance (their bitmap was ready).
    pub sprites_drawn: usize,
    /// Sprites skipped because the bitmap was missing or the source rect was
    /// empty.
    pub sprites_skipped: usize,
    /// Instanced draw batches encoded in scene order.
    pub batches: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlendMode {
    Keyed,
    PixelKeyed,
    Alpha,
    Half,
}

impl From<Blend> for BlendMode {
    fn from(blend: Blend) -> Self {
        match blend {
            Blend::Keyed => Self::Keyed,
            Blend::PixelKeyed => Self::PixelKeyed,
            Blend::Alpha(_) => Self::Alpha,
            Blend::Half => Self::Half,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Batch {
    page: u32,
    mode: BlendMode,
    start: usize,
    count: usize,
}

struct Prepared {
    batches: Vec<Batch>,
    instance_count: usize,
    line_vertices: usize,
    clear: [u8; 3],
}

struct Pipelines {
    keyed: wgpu::RenderPipeline,
    alpha: wgpu::RenderPipeline,
    half: wgpu::RenderPipeline,
}

struct InstanceBuffer {
    buffer: wgpu::Buffer,
    capacity: u64,
}

struct Gpu {
    bind_group_layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    line_bind_group_layout: wgpu::BindGroupLayout,
    line_pipeline_layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    uniform: wgpu::Buffer,
    pipelines: HashMap<wgpu::TextureFormat, Pipelines>,
    line_pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    bind_groups: HashMap<u32, wgpu::BindGroup>,
    line_bind_group: Option<wgpu::BindGroup>,
    instances: Option<InstanceBuffer>,
    line_buffer: Option<InstanceBuffer>,
}

impl Gpu {
    fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("eostudio-render sprites"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("eostudio-render sprites"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("eostudio-render sprites"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let line_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("eostudio-render lines"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
        let line_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("eostudio-render lines"),
            bind_group_layouts: &[Some(&line_bind_group_layout)],
            immediate_size: 0,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("eostudio-render globals"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            bind_group_layout,
            pipeline_layout,
            line_bind_group_layout,
            line_pipeline_layout,
            shader,
            uniform,
            pipelines: HashMap::new(),
            line_pipelines: HashMap::new(),
            bind_groups: HashMap::new(),
            line_bind_group: None,
            instances: None,
            line_buffer: None,
        }
    }

    fn ensure_pipelines(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        if !self.pipelines.contains_key(&format) {
            let pipelines = create_pipelines(device, &self.shader, &self.pipeline_layout, format);
            self.pipelines.insert(format, pipelines);
        }
        if !self.line_pipelines.contains_key(&format) {
            let pipeline =
                create_line_pipeline(device, &self.shader, &self.line_pipeline_layout, format);
            self.line_pipelines.insert(format, pipeline);
        }
    }

    fn write_instances(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) {
        write_vertex_buffer(
            device,
            queue,
            bytes,
            &mut self.instances,
            INSTANCE_STRIDE,
            "eostudio-render instances",
        );
    }

    fn write_lines(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) {
        write_vertex_buffer(
            device,
            queue,
            bytes,
            &mut self.line_buffer,
            LINE_STRIDE,
            "eostudio-render lines",
        );
    }
}

fn write_vertex_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    bytes: &[u8],
    slot: &mut Option<InstanceBuffer>,
    stride: u64,
    label: &str,
) {
    if bytes.is_empty() {
        return;
    }
    let needed = bytes.len() as u64;
    let needs_buffer = slot.as_ref().is_none_or(|buffer| buffer.capacity < needed);
    if needs_buffer {
        let capacity = needed.next_power_of_two().max(stride * 64);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: capacity,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        *slot = Some(InstanceBuffer { buffer, capacity });
    }
    if let Some(buffer) = slot {
        queue.write_buffer(&buffer.buffer, 0, bytes);
    }
}

fn create_pipelines(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    pipeline_layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
) -> Pipelines {
    let make = |blend: Option<wgpu::BlendState>| {
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: INSTANCE_STRIDE,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: INSTANCE_ATTRIBUTES,
        })];
        let targets = [Some(wgpu::ColorTargetState {
            format,
            blend,
            write_mask: wgpu::ColorWrites::ALL,
        })];
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("eostudio-render sprites"),
            layout: Some(pipeline_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &targets,
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    };

    let keyed = make(None);
    let alpha = make(Some(wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    }));
    let half = make(Some(wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Constant,
            dst_factor: wgpu::BlendFactor::Constant,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Constant,
            dst_factor: wgpu::BlendFactor::Constant,
            operation: wgpu::BlendOperation::Add,
        },
    }));
    Pipelines { keyed, alpha, half }
}

fn create_line_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    pipeline_layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let buffers = [Some(wgpu::VertexBufferLayout {
        array_stride: LINE_STRIDE,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: LINE_ATTRIBUTES,
    })];
    let targets = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        }),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("eostudio-render lines"),
        layout: Some(pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_line"),
            compilation_options: Default::default(),
            buffers: &buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_line"),
            compilation_options: Default::default(),
            targets: &targets,
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// Draws [`Scene`]s with wgpu using an [`Atlas`].
pub struct SpriteRenderer {
    atlas: Atlas,
    gpu: Option<Gpu>,
    prepared: Option<Prepared>,
    /// Cached `PixelKeyed` key colour per bitmap, read from source pixel
    /// `(1, 32)` (`docs/rendering/actors.md` §0.1; `K/Gfx_player.cpp:123-159`).
    pixel_keys: HashMap<BitmapRef, [u8; 3]>,
    /// Reused per-frame instance and line staging buffers, so panning does not
    /// allocate fresh vertex data on every mouse move.
    instance_bytes: Vec<u8>,
    line_bytes: Vec<u8>,
}

impl SpriteRenderer {
    pub fn new() -> Self {
        Self::with_config(AtlasConfig::default())
    }

    pub fn with_config(config: AtlasConfig) -> Self {
        Self {
            atlas: Atlas::new(config),
            gpu: None,
            prepared: None,
            pixel_keys: HashMap::new(),
            instance_bytes: Vec::new(),
            line_bytes: Vec::new(),
        }
    }

    pub fn atlas(&self) -> &Atlas {
        &self.atlas
    }

    pub fn atlas_mut(&mut self) -> &mut Atlas {
        &mut self.atlas
    }

    /// Uploads any new bitmaps, encodes the scene's instances in order and
    /// writes them to the GPU instance buffer. The result is reused by
    /// [`Self::draw`] until the next `prepare`.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &Scene,
        camera: Camera,
        source: &dyn BitmapSource,
        scale: u32,
    ) -> PrepareStats {
        if self.gpu.is_none() {
            self.gpu = Some(Gpu::new(device));
        }

        let Self {
            atlas,
            gpu: _,
            prepared: _,
            pixel_keys,
            instance_bytes,
            line_bytes,
        } = self;
        let zoom = f64::from(camera.zoom_percent()) / 100.0 * f64::from(scale.max(1));
        instance_bytes.clear();
        instance_bytes.reserve(scene.sprites.len().saturating_mul(INSTANCE_STRIDE as usize));
        let mut batches: Vec<Batch> = Vec::new();
        let mut instance_count = 0usize;
        let mut sprites_drawn = 0usize;
        let mut sprites_skipped = 0usize;

        atlas.begin_frame();
        for sprite in &scene.sprites {
            let Some(entry) = atlas.ensure(device, queue, source, sprite.src) else {
                sprites_skipped += 1;
                continue;
            };
            let bitmap_width = entry.rect.width;
            let bitmap_height = entry.rect.height;
            let rect = sprite
                .src_rect
                .unwrap_or_else(|| IRect::new(0, 0, bitmap_width, bitmap_height));
            if rect.width <= 0 || rect.height <= 0 {
                sprites_skipped += 1;
                continue;
            }

            let left = (f64::from(sprite.dst.0) - camera.x) * zoom;
            let top = (f64::from(sprite.dst.1) - camera.y) * zoom;
            let width = f64::from(rect.width) * zoom;
            let height = f64::from(rect.height) * zoom;

            let mode = BlendMode::from(sprite.blend);
            let (alpha, key_enabled, key) = match sprite.blend {
                Blend::Alpha(alpha) => (f32::from(alpha) / 255.0, 0.0, [0, 0, 0]),
                Blend::PixelKeyed => {
                    let key = pixel_key(pixel_keys, sprite.src, source);
                    (1.0, 1.0, key)
                }
                Blend::Keyed | Blend::Half => (1.0, 0.0, [0, 0, 0]),
            };
            if let Some(last) = batches.last_mut()
                && last.page == entry.page
                && last.mode == mode
            {
                last.count += 1;
            } else {
                batches.push(Batch {
                    page: entry.page,
                    mode,
                    start: instance_count,
                    count: 1,
                });
            }

            push_vec4(
                instance_bytes,
                left as f32,
                top as f32,
                width as f32,
                height as f32,
            );
            push_vec4(
                instance_bytes,
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
            );
            push_vec4(
                instance_bytes,
                entry.rect.x as f32,
                entry.rect.y as f32,
                bitmap_width as f32,
                bitmap_height as f32,
            );
            push_vec4(
                instance_bytes,
                if sprite.flip_x { 1.0 } else { 0.0 },
                alpha,
                0.0,
                0.0,
            );
            push_vec4(
                instance_bytes,
                f32::from(key[0]),
                f32::from(key[1]),
                f32::from(key[2]),
                key_enabled,
            );
            instance_count += 1;
            sprites_drawn += 1;
        }
        atlas.end_frame();

        line_bytes.clear();
        line_bytes.reserve(scene.lines.len() * 6 * LINE_STRIDE as usize);
        let line_scale = f64::from(camera.zoom_percent()) / 100.0 * f64::from(scale.max(1));
        let line_thickness = f64::from(scale.max(1)).max(1.0);
        for line in &scene.lines {
            push_line_quad(line_bytes, line, camera, line_scale, line_thickness);
        }
        let line_vertices = line_bytes.len() / LINE_STRIDE as usize;

        if let Some(gpu) = self.gpu.as_mut() {
            gpu.write_instances(device, queue, instance_bytes);
            gpu.write_lines(device, queue, line_bytes);
        }
        let clear = scene.clear.unwrap_or([0, 0, 0]);
        let batch_count = batches.len();
        self.prepared = Some(Prepared {
            batches,
            instance_count,
            line_vertices,
            clear,
        });
        PrepareStats {
            sprites_drawn,
            sprites_skipped,
            batches: batch_count,
        }
    }

    /// Records the prepared scene into `target`, clearing it to the scene's
    /// clear colour. Call [`Self::prepare`] first (or use [`Self::render`]).
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: TargetView<'_>,
    ) {
        if target.size.0 == 0 || target.size.1 == 0 {
            return;
        }
        let Self {
            atlas,
            gpu,
            prepared,
            ..
        } = self;
        let Some(gpu) = gpu.as_mut() else {
            return;
        };

        let globals: [f32; 4] = [target.size.0 as f32, target.size.1 as f32, 0.0, 0.0];
        let mut globals_bytes = [0u8; 16];
        for (index, value) in globals.iter().enumerate() {
            globals_bytes[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
        }
        queue.write_buffer(&gpu.uniform, 0, &globals_bytes);

        gpu.ensure_pipelines(device, target.format);
        gpu.bind_groups.retain(|page, _| atlas.has_page(*page));

        if let Some(prepared) = prepared.as_ref() {
            for batch in &prepared.batches {
                if gpu.bind_groups.contains_key(&batch.page) {
                    continue;
                }
                let Some(texture) = atlas.texture(batch.page) else {
                    continue;
                };
                let view = texture.create_view(&Default::default());
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("eostudio-render atlas page"),
                    layout: &gpu.bind_group_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: gpu.uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                    ],
                });
                gpu.bind_groups.insert(batch.page, bind_group);
            }
        }

        let has_lines = prepared
            .as_ref()
            .is_some_and(|prepared| prepared.line_vertices > 0);
        if has_lines && gpu.line_bind_group.is_none() {
            gpu.line_bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("eostudio-render line globals"),
                layout: &gpu.line_bind_group_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu.uniform.as_entire_binding(),
                }],
            }));
        }

        let clear = prepared
            .as_ref()
            .map_or([0, 0, 0], |prepared| prepared.clear);
        let color = wgpu::Color {
            r: f64::from(clear[0]) / 255.0,
            g: f64::from(clear[1]) / 255.0,
            b: f64::from(clear[2]) / 255.0,
            a: 1.0,
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("eostudio-render sprites"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(color),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });

        if let (Some(prepared), Some(pipelines), Some(instances)) = (
            prepared.as_ref(),
            gpu.pipelines.get(&target.format),
            gpu.instances.as_ref(),
        ) && prepared.instance_count > 0
        {
            for batch in &prepared.batches {
                if batch.count == 0 {
                    continue;
                }
                let pipeline = match batch.mode {
                    BlendMode::Keyed | BlendMode::PixelKeyed => &pipelines.keyed,
                    BlendMode::Alpha => &pipelines.alpha,
                    BlendMode::Half => {
                        pass.set_blend_constant(wgpu::Color {
                            r: 0.5,
                            g: 0.5,
                            b: 0.5,
                            a: 0.5,
                        });
                        &pipelines.half
                    }
                };
                let Some(bind_group) = gpu.bind_groups.get(&batch.page) else {
                    continue;
                };
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, bind_group, &[]);
                let start = (batch.start as u64).saturating_mul(INSTANCE_STRIDE);
                let end = (batch.start.saturating_add(batch.count) as u64)
                    .saturating_mul(INSTANCE_STRIDE);
                pass.set_vertex_buffer(0, instances.buffer.slice(start..end));
                pass.draw(0..6, 0..batch.count as u32);
            }
        }

        if let (Some(prepared), Some(pipeline), Some(bind_group), Some(buffer)) = (
            prepared.as_ref(),
            gpu.line_pipelines.get(&target.format),
            gpu.line_bind_group.as_ref(),
            gpu.line_buffer.as_ref(),
        ) && prepared.line_vertices > 0
        {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            let end = (prepared.line_vertices as u64).saturating_mul(LINE_STRIDE);
            pass.set_vertex_buffer(0, buffer.buffer.slice(0..end));
            pass.draw(0..prepared.line_vertices as u32, 0..1);
        }
    }

    /// Convenience: prepares `scene` and draws it into `target` in one call.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: TargetView<'_>,
        scene: &Scene,
        camera: Camera,
        source: &dyn BitmapSource,
        scale: u32,
    ) -> PrepareStats {
        let stats = self.prepare(device, queue, scene, camera, source, scale);
        self.draw(device, queue, encoder, target);
        stats
    }
}

impl Default for SpriteRenderer {
    fn default() -> Self {
        Self::new()
    }
}

fn pixel_key(
    pixel_keys: &mut HashMap<BitmapRef, [u8; 3]>,
    bitmap: BitmapRef,
    source: &dyn BitmapSource,
) -> [u8; 3] {
    if let Some(&key) = pixel_keys.get(&bitmap) {
        return key;
    }
    let key = source
        .pixels(bitmap)
        .as_deref()
        .map(pixel_key_for_image)
        .unwrap_or([0, 0, 0]);
    pixel_keys.insert(bitmap, key);
    key
}

fn push_vec4(bytes: &mut Vec<u8>, x: f32, y: f32, z: f32, w: f32) {
    for value in [x, y, z, w] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

fn push_line_quad(
    bytes: &mut Vec<u8>,
    line: &crate::types::Line,
    camera: Camera,
    scale: f64,
    thickness: f64,
) {
    let x0 = ((f64::from(line.start.0) - camera.x) * scale).round();
    let y0 = ((f64::from(line.start.1) - camera.y) * scale).round();
    let x1 = ((f64::from(line.end.0) - camera.x) * scale).round();
    let y1 = ((f64::from(line.end.1) - camera.y) * scale).round();
    let dx = x1 - x0;
    let dy = y1 - y0;
    let length = (dx * dx + dy * dy).sqrt();
    if length <= f64::EPSILON {
        return;
    }
    let half = thickness.max(1.0) / 2.0;
    let nx = -dy / length * half;
    let ny = dx / length * half;
    let color = [
        f32::from(line.color[0]) / 255.0,
        f32::from(line.color[1]) / 255.0,
        f32::from(line.color[2]) / 255.0,
        f32::from(line.alpha) / 255.0,
    ];
    let corners = [
        (x0 - nx, y0 - ny),
        (x0 + nx, y0 + ny),
        (x1 - nx, y1 - ny),
        (x1 + nx, y1 + ny),
    ];
    for index in [0usize, 1, 2, 2, 1, 3] {
        let (x, y) = corners[index];
        bytes.extend_from_slice(&(x as f32).to_le_bytes());
        bytes.extend_from_slice(&(y as f32).to_le_bytes());
        for channel in color {
            bytes.extend_from_slice(&channel.to_le_bytes());
        }
    }
}

/// Mirrors the CPU reference in `raster.rs`: the key is the source bitmap's
/// pixel `(1, 32)`, or pure black when the bitmap is smaller than 2×33
/// (`docs/rendering/actors.md` §0.1, `K/Gfx_player.cpp:123-159`).
fn pixel_key_for_image(image: &Rgba8) -> [u8; 3] {
    if image.width > 1 && image.height > 32 {
        let at = ((32 * image.width as usize) + 1) * 4;
        if let Some(pixel) = image.pixels.get(at..at + 4) {
            return [pixel[0], pixel[1], pixel[2]];
        }
    }
    [0, 0, 0]
}
