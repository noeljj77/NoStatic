// Flat rectangles, one instance each, placed in pixels from the top left.

struct Rect {
    @location(0) place: vec4f, // x, y, width, height
    @location(1) colour: vec4f,
}

struct Varyings {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) colour: vec4f,
}

@group(0) @binding(0) var<uniform> viewport: vec4f; // width, height, unused, unused

@vertex
fn vertex(@builtin(vertex_index) index: u32, rect: Rect) -> Varyings {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    let point = (rect.place.xy + corner * rect.place.zw) / viewport.xy;
    var out: Varyings;
    out.position = vec4f(point.x * 2.0 - 1.0, 1.0 - point.y * 2.0, 0.0, 1.0);
    out.colour = rect.colour;
    return out;
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4f {
    return in.colour;
}
