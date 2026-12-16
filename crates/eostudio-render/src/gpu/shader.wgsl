// Sprite shader for the 0.3.29K client's blend modes (M4 R1b).
//
// Each instance is an integer-positioned quad in target pixels. The fragment
// maps its local coordinates back to the nominal source rectangle, applies
// horizontal flip over that full rectangle, clips against the bitmap bounds
// without shifting, and reads one exact texel with textureLoad (nearest
// sampling). The atlas is Rgba8Unorm, so texel components convert back to
// exact 8-bit integers via round(value * 255). Pure black is the colour key
// in the normal blend modes (`docs/rendering/map.md` §5.1;
// `Gfx_alpha.cpp:2904,3174`); `PixelKeyed` discards the per-instance key
// colour instead (`docs/rendering/actors.md` §0.1; `K/Gfx_player.cpp:123-159`).

struct Globals {
    target_size: vec2<f32>,
    _padding: vec2<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var atlas_texture: texture_2d<f32>;

struct Instance {
    // Screen-space quad in target pixels: left, top, width, height.
    @location(0) quad: vec4<f32>,
    // Nominal source rectangle: x, y, width, height.
    @location(1) rect: vec4<f32>,
    // Bitmap placement and size: atlas_x, atlas_y, bitmap_width, bitmap_height.
    @location(2) bitmap: vec4<f32>,
    // Flip (0/1), fragment alpha (0..1 for Alpha, 1 otherwise), spare, spare.
    @location(3) misc: vec4<f32>,
    // PixelKeyed key colour (RGB 0..255), key mode (0 = black, 1 = pixel key).
    @location(4) key: vec4<f32>,
};

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) rect: vec4<f32>,
    @location(2) @interpolate(flat) bitmap: vec4<f32>,
    @location(3) @interpolate(flat) misc: vec4<f32>,
    @location(4) @interpolate(flat) key: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32, instance: Instance) -> VertexOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let corner = corners[vertex_index];
    let pixel = instance.quad.xy + corner * instance.quad.zw;
    let ndc = vec2<f32>(
        (pixel.x / globals.target_size.x) * 2.0 - 1.0,
        1.0 - (pixel.y / globals.target_size.y) * 2.0,
    );

    var out: VertexOut;
    out.position = vec4<f32>(ndc, 0.0, 1.0);
    out.local = vec2<f32>(corner.x * instance.rect.z, corner.y * instance.rect.w);
    out.rect = instance.rect;
    out.bitmap = instance.bitmap;
    out.misc = instance.misc;
    out.key = instance.key;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let dx = i32(floor(in.local.x));
    let dy = i32(floor(in.local.y));
    let rect_width = i32(round(in.rect.z));
    let rect_height = i32(round(in.rect.w));
    if (dx < 0 || dx >= rect_width || dy < 0 || dy >= rect_height) {
        discard;
    }

    let rect_x = i32(round(in.rect.x));
    let rect_y = i32(round(in.rect.y));
    let flipped = in.misc.x > 0.5;
    let local_x = select(dx, rect_width - 1 - dx, flipped);
    let source_x = rect_x + local_x;
    let source_y = rect_y + dy;

    let bitmap_width = i32(round(in.bitmap.z));
    let bitmap_height = i32(round(in.bitmap.w));
    if (source_x < 0 || source_x >= bitmap_width || source_y < 0 || source_y >= bitmap_height) {
        discard;
    }

    let atlas_x = i32(round(in.bitmap.x));
    let atlas_y = i32(round(in.bitmap.y));
    let texel = textureLoad(atlas_texture, vec2<i32>(atlas_x + source_x, atlas_y + source_y), 0);
    let texel8 = vec3<i32>(
        i32(round(texel.r * 255.0)),
        i32(round(texel.g * 255.0)),
        i32(round(texel.b * 255.0)),
    );
    if (in.key.w > 0.5) {
        let key8 = vec3<i32>(
            i32(round(in.key.x)),
            i32(round(in.key.y)),
            i32(round(in.key.z)),
        );
        if (all(texel8 == key8)) {
            discard;
        }
    } else if (all(texel8 == vec3<i32>(0, 0, 0))) {
        discard;
    }
    return vec4<f32>(texel.rgb, in.misc.y);
}

struct LineIn {
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
};

struct LineOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_line(in: LineIn) -> LineOut {
    let ndc = vec2<f32>(
        (in.pos.x / globals.target_size.x) * 2.0 - 1.0,
        1.0 - (in.pos.y / globals.target_size.y) * 2.0,
    );
    var out: LineOut;
    out.position = vec4<f32>(ndc, 0.0, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    return in.color;
}
