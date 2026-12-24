// Spreads a smaller picture smoothly over the whole screen.

@group(0) @binding(0) var small: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) at: vec2f,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 2.0;
    return Corner(vec4f(corner * 2.0 - 1.0, 0.0, 1.0), vec2f(corner.x, 1.0 - corner.y));
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4f {
    return vec4f(textureSampleLevel(small, smooth_sampler, in.at, 0.0).rgb, 1.0);
}
