// A piece of text drawn once into a coverage texture, then placed and coloured.
// It can light up in reading order, glow, and dissolve like ink or ash.

struct Word {
    @location(0) place: vec4f, // left, top, width, height around the pivot
    @location(1) turn: vec4f, // pivot x and y in pixels, scale, angle
    @location(2) rest: vec4f,
    @location(3) ink: vec4f,
    @location(4) hot: vec4f, // colour, then heat
    @location(5) halo: vec4f,
    @location(6) burn: vec4f, // lit, softness, dissolve, font size
    @location(7) span: vec2f, // start and end of the word across the texture
}

struct Varyings {
    @builtin(position) position: vec4f,
    @location(0) at: vec2f,
    @location(1) ems: vec2f, // the same place, in font sizes
    @location(2) @interpolate(flat) rest: vec4f,
    @location(3) @interpolate(flat) ink: vec4f,
    @location(4) @interpolate(flat) hot: vec4f,
    @location(5) @interpolate(flat) halo: vec4f,
    @location(6) @interpolate(flat) burn: vec4f,
    @location(7) @interpolate(flat) span: vec2f,
}

@group(0) @binding(0) var<uniform> viewport: vec4f; // width, height, unused, unused
@group(0) @binding(1) var smooth_sampler: sampler;
@group(1) @binding(0) var letters: texture_2d<f32>;
@group(1) @binding(1) var soft_letters: texture_2d<f32>;

@vertex
fn vertex(@builtin(vertex_index) index: u32, word: Word) -> Varyings {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    let flat_point = (word.place.xy + corner * word.place.zw) * word.turn.z;
    let c = cos(word.turn.w);
    let s = sin(word.turn.w);
    let turned = vec2f(flat_point.x * c - flat_point.y * s, flat_point.x * s + flat_point.y * c);
    let point = (word.turn.xy + turned) / viewport.xy;
    var out: Varyings;
    out.position = vec4f(point.x * 2.0 - 1.0, 1.0 - point.y * 2.0, 0.0, 1.0);
    out.at = corner;
    out.ems = corner * word.place.zw / word.burn.w;
    out.rest = word.rest;
    out.ink = word.ink;
    out.hot = word.hot;
    out.halo = word.halo;
    out.burn = word.burn;
    out.span = word.span;
    return out;
}

fn random(cell: vec2f) -> f32 {
    var p = fract(vec3f(cell.xyx) * 0.1031);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

fn noise(at: vec2f) -> f32 {
    let cell = floor(at);
    let t = smoothstep(vec2f(0.0), vec2f(1.0), at - cell);
    return mix(
        mix(random(cell), random(cell + vec2f(1.0, 0.0)), t.x),
        mix(random(cell + vec2f(0.0, 1.0)), random(cell + 1.0), t.x),
        t.y,
    );
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4f {
    let covered = textureSample(letters, smooth_sampler, in.at).r;
    let around = textureSample(soft_letters, smooth_sampler, in.at).r;
    if covered + around < 0.002 {
        discard;
    }
    let soft = in.burn.y;
    let gone = in.burn.z;

    // How far the singing has got.
    let along = (in.at.x - in.span.x) / (in.span.y - in.span.x);
    let front = in.burn.x * (1.0 + 2.0 * soft) - soft;
    let sung = smoothstep(clamp(along, 0.0, 1.0) - soft, clamp(along, 0.0, 1.0) + soft, front);

    // Holes open and grow until nothing is left.
    var eaten = 0.0;
    if gone > 0.0 {
        let grain = 0.62 * noise(in.ems * 9.0) + 0.38 * noise(in.ems * 31.0);
        eaten = smoothstep(grain - 0.12, grain + 0.12, gone * 1.24 - 0.12);
    }

    let heat = clamp(in.hot.a * sung, 0.0, 1.0);
    let plain = mix(in.rest, in.ink, sung);
    let colour = mix(plain.rgb, in.hot.rgb, heat);
    let alpha = plain.a * covered * (1.0 - eaten);
    let glow = clamp(in.halo.a * around * sung * (1.0 - gone), 0.0, 1.0) * (1.0 - alpha);
    return vec4f(colour * alpha + in.halo.rgb * glow, alpha + glow);
}
