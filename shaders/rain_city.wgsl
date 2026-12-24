// The city outside the window, drawn small and in real light. Everything in it
// is far out of focus, so it needs no detail. Then the soft copies of it.

struct City {
    sky: vec4f, // colour, then width over height
    haze: vec4f, // colour, then a number of its own for each song
    street: vec4f, // colour, then how bright everything is
    horizon: vec4f, // from the top, then unused
}

@group(0) @binding(0) var<uniform> city: City;

struct Varyings {
    @builtin(position) position: vec4f,
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) colour: vec4f,
    @location(2) @interpolate(flat) edge: vec2f, // how soft, and which light
}

fn random(n: f32) -> f32 {
    return fract(sin(n * 91.345 + 4.7) * 4375.85);
}

// How high the roofs are here. Soft, because nothing is in focus.
fn roofs(x: f32, seed: f32) -> f32 {
    let cell = floor(x);
    let t = smoothstep(0.36, 0.64, fract(x));
    return mix(random(cell + seed), random(cell + 1.0 + seed), t);
}

@vertex
fn whole(@builtin(vertex_index) index: u32) -> Varyings {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 2.0;
    return Varyings(vec4f(corner * 2.0 - 1.0, 0.0, 1.0), vec2f(corner.x, 1.0 - corner.y), vec4f(0.0), vec2f(0.0));
}

@fragment
fn sky(in: Varyings) -> @location(0) vec4f {
    let x = (in.at.x - 0.5) * city.sky.w;
    let y = in.at.y;
    let low = city.horizon.x;
    // Haze lies over the roofs and catches the light of the streets.
    let height = max(low - y, 0.0) / low;
    var colour = mix(city.sky.rgb, city.haze.rgb, exp(-height * 3.2));
    let seed = city.haze.w;
    let far = low - 0.10 - 0.24 * roofs(x * 4.1 + seed, 3.0);
    let near = low - 0.02 - 0.44 * roofs(x * 2.3 + seed, 17.0) * smoothstep(0.08, 0.6, abs(x));
    colour = mix(colour, mix(city.sky.rgb, city.haze.rgb, 0.40), 0.75 * smoothstep(far - 0.03, far + 0.03, y));
    colour = mix(colour, city.sky.rgb * 0.62, 0.88 * smoothstep(near - 0.035, near + 0.035, y));
    // The wet street is a dull mirror.
    let down = max(y - low, 0.0) / (1.0 - low);
    let wet = city.street.rgb * 0.8 + city.haze.rgb * 0.30 * exp(-down * 3.0);
    colour = mix(colour, wet, smoothstep(low - 0.05, low + 0.09, y));
    return vec4f(colour * city.street.w, 1.0);
}

@vertex
fn light_vertex(
    @builtin(vertex_index) index: u32,
    @location(0) place: vec4f,
    @location(1) colour: vec4f,
) -> Varyings {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0;
    let grown = place.zw + 0.008;
    let at = place.xy + corner * grown;
    let point = vec2f(at.x / city.sky.w, at.y - 0.5) * 2.0;
    // The edge of a disc is as soft for a small light as for a big one.
    return Varyings(vec4f(point.x, -point.y, 0.0, 1.0), corner, colour, vec2f(0.020 / grown.y, place.x * 40.0));
}

@fragment
fn light_fragment(in: Varyings) -> @location(0) vec4f {
    if in.colour.a < 0.5 {
        return vec4f(in.colour.rgb * mirrored(in.at, in.edge.y), 0.0);
    }
    let far = length(in.at);
    if far >= 1.0 {
        discard;
    }
    // A lens draws a point of light as a disc, a little brighter at the rim.
    let disc = (1.0 - smoothstep(1.0 - in.edge.x, 1.0, far)) * (0.58 + 0.30 * in.at.y + 0.20 * far * far);
    return vec4f(in.colour.rgb * disc, 0.0);
}

// A light in the wet street: strongest where it starts, and cut into bands by
// the rough ground, wider apart as they come closer.
fn mirrored(at: vec2f, own: f32) -> f32 {
    let down = at.y * 0.5 + 0.5;
    let wave = sin(down * down * 21.0 + own) + 0.6 * sin(down * 17.0 + own * 2.3);
    let across = at.x * (1.25 - 0.35 * down) + 0.10 * wave * down;
    let sides = max(1.0 - across * across, 0.0);
    let ends = smoothstep(0.0, 0.34, down) * pow(1.0 - down, 1.5);
    return sides * sides * ends * (0.95 + 0.26 * wave * smoothstep(0.05, 0.4, down));
}

// Soft copies.

@group(1) @binding(0) var smooth_sampler: sampler;
@group(1) @binding(1) var source: texture_2d<f32>;

@fragment
fn shrink(in: Varyings) -> @location(0) vec4f {
    // Four taps between pixels cover all sixteen.
    let pixel = 1.0 / vec2f(textureDimensions(source));
    var sum = vec3f(0.0);
    for (var i = 0u; i < 4u; i++) {
        let step = vec2f(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
        sum += textureSampleLevel(source, smooth_sampler, in.at + step * pixel, 0.0).rgb;
    }
    return vec4f(sum * 0.25, 1.0);
}

fn soften(at: vec2f, step: vec2f) -> vec4f {
    var sum = textureSampleLevel(source, smooth_sampler, at, 0.0).rgb;
    var weight = 1.0;
    for (var i = 1; i <= 7; i++) {
        let far = f32(i) * 2.0 - 0.5;
        let share = exp(-far * far / 60.0);
        sum += share * textureSampleLevel(source, smooth_sampler, at + step * far, 0.0).rgb;
        sum += share * textureSampleLevel(source, smooth_sampler, at - step * far, 0.0).rgb;
        weight += 2.0 * share;
    }
    return vec4f(sum / weight, 1.0);
}

@fragment
fn soften_across(in: Varyings) -> @location(0) vec4f {
    return soften(in.at, vec2f(1.0 / f32(textureDimensions(source).x), 0.0));
}

@fragment
fn soften_down(in: Varyings) -> @location(0) vec4f {
    return soften(in.at, vec2f(0.0, 1.0 / f32(textureDimensions(source).y)));
}
