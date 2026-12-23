// A block of text drawn once into a coverage texture, then placed and coloured.

struct Block {
    @location(0) place: vec4f, // x, y, width, height in pixels
    @location(1) colour: vec4f,
}

struct Varyings {
    @builtin(position) position: vec4f,
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) colour: vec4f,
}

@group(0) @binding(0) var<uniform> viewport: vec4f; // width, height, unused, unused
@group(0) @binding(1) var smooth_sampler: sampler;
@group(1) @binding(0) var coverage: texture_2d<f32>;

@vertex
fn vertex(@builtin(vertex_index) index: u32, block: Block) -> Varyings {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    let point = (block.place.xy + corner * block.place.zw) / viewport.xy;
    var out: Varyings;
    out.position = vec4f(point.x * 2.0 - 1.0, 1.0 - point.y * 2.0, 0.0, 1.0);
    out.at = corner;
    out.colour = block.colour;
    return out;
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4f {
    let covered = textureSample(coverage, smooth_sampler, in.at).r;
    return vec4f(in.colour.rgb, in.colour.a * covered);
}
