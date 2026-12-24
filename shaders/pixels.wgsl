// Shows a small picture with every one of its pixels as a square.

@group(0) @binding(0) var small: texture_2d<f32>;
@group(0) @binding(1) var<uniform> side: vec4f; // of a square, in pixels

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    return vec4f(corner * 4.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let cell = vec2i(position.xy / side.x);
    let last = vec2i(textureDimensions(small)) - 1;
    return vec4f(textureLoad(small, min(cell, last), 0).rgb, 1.0);
}
