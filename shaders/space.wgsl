// Drifting through dust and stars. Everything here has a real depth.
//
// Lengths are such that something one unit wide and one unit away is as wide
// as the screen is high.

const LAYERS = 3u;
const SHELLS = 4u;

struct Space {
    size: vec2f,
    // Where the viewer is, to the side and up and down.
    camera: vec2f,
    // How far the viewer has come, wrapped at `depth`.
    travel: f32,
    depth: f32,
    // How bright stars are, and the most light that dust may give.
    stars: f32,
    ceiling: f32,
    // How bright the dust is altogether, then which way its threads lie.
    exposure: vec4f,
    // The brightest part of the light on screen, how strong, and the ceiling
    // behind small messages at the bottom.
    light: vec4f,
    // The size of the small picture of dust, then how wide a shell is, and how
    // much it brightens dust.
    shell: vec4f,
    // Far to near: how far away, how solid, and which part of the dust it is.
    layers: array<vec4f, LAYERS>,
    // How far each shell has come, and its strength.
    shells: array<vec4f, SHELLS>,
    // The veil of light: which way it runs, then how wide and how long.
    band: vec4f,
    // Linear light. `edge` also has the most that a mote may add.
    deep: vec4f,
    veil: vec4f,
    edge: vec4f,
}

@group(0) @binding(0) var<uniform> space: Space;
@group(0) @binding(1) var smooth_sampler: sampler;
// Random numbers while the dust is made, and the dust after that.
@group(0) @binding(2) var picture: texture_2d<f32>;

@vertex
fn whole_screen(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    return vec4f(corner * 4.0 - 1.0, 0.0, 1.0);
}

fn brightness(colour: vec3f) -> f32 {
    return dot(colour, vec3f(0.2126, 0.7152, 0.0722));
}

// How much light the shells give at a place. They start far ahead and grow
// past the viewer.
fn shells(at: vec3f) -> f32 {
    let far = distance(at, vec3f(0.0, 0.0, space.depth));
    var sum = 0.0;
    for (var i = 0u; i < SHELLS; i++) {
        let away = (far - space.shells[i].x) / space.shell.z;
        sum += space.shells[i].y * exp(-away * away);
    }
    return min(sum, 1.0);
}

// ---- Dust, drawn small ----

// Four random clouds at once. Exact, for shapes that fill the screen, where
// the steps of the graphics card's own blending would show.
fn broad(at: vec2f) -> vec4f {
    let cell = floor(at);
    let t = smoothstep(vec2f(0.0), vec2f(1.0), at - cell);
    let a = vec2i(cell) & vec2i(255);
    let b = (a + 1) & vec2i(255);
    return mix(
        mix(textureLoad(picture, a, 0), textureLoad(picture, vec2i(b.x, a.y), 0), t.x),
        mix(textureLoad(picture, vec2i(a.x, b.y), 0), textureLoad(picture, b, 0), t.x),
        t.y,
    );
}

// The same but quick, for small shapes.
fn quick(at: vec2f) -> vec4f {
    let cell = floor(at);
    let t = smoothstep(vec2f(0.0), vec2f(1.0), at - cell);
    return textureSampleLevel(picture, smooth_sampler, (cell + t + 0.5) / 256.0, 0.0);
}

const TURN = mat2x2f(0.8, 0.6, -0.6, 0.8);

// How thick the dust is at a place, around 0.5. Dust is stirred by dust, which
// draws it out into folds. Whole regions are left empty.
fn thickness(at: vec2f, fine: bool) -> f32 {
    let stir = broad(at * 0.62 + 7.3) - 0.5;
    var p = at + stir.xy * 0.62;
    let curl = broad(p * 1.9 + 31.7) - 0.5;
    p += curl.xy * 0.20;
    var sum = 0.44 * broad(p).x + 0.42 * stir.z;
    p = TURN * p * 2.03;
    sum += 0.26 * broad(p).y;
    p = TURN * p * 2.07 + curl.zw * 0.35;
    // Billows, with creases between them.
    sum += 0.15 * abs(quick(p).z * 2.0 - 1.0) + 0.04;
    p = TURN * p * 2.11 + curl.xy * 0.4;
    sum += 0.085 * abs(quick(p).x * 2.0 - 1.0) + 0.02;
    if fine {
        p = TURN * p * 2.05;
        sum += 0.06 * quick(p).y;
        p = TURN * p * 2.09;
        sum += 0.032 * quick(p).w;
        p = TURN * p * 2.13;
        sum += 0.018 * quick(p).z;
    } else {
        sum += 0.055;
    }
    return sum;
}

// Dust lies in long threads along the veil, as if it had been combed.
fn combed(at: vec2f) -> vec2f {
    let grain = space.exposure.yz;
    return vec2f(dot(at, grain) * 0.42, dot(at, vec2f(-grain.y, grain.x)) * 1.55);
}

// The light is one long soft veil across the dark. x is how much of it
// there is here. y and z point to its brightest part.
fn veil(at: vec2f) -> vec3f {
    let to_light = space.light.xy - at;
    let along = dot(to_light, space.band.xy);
    let across = dot(to_light, vec2f(-space.band.y, space.band.x));
    let wide = across / space.band.z;
    let long = along / space.band.w;
    let much = exp(-wide * wide) / (1.0 + long * long);
    // Lit from the brightest part, and a little from above it.
    let towards = to_light + vec2f(0.0, -0.07);
    return vec3f(much, towards / max(length(towards), 0.08));
}

@fragment
fn dust(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let at = (position.xy / space.shell.xy - 0.5) * vec2f(space.size.x / space.size.y, 1.0);
    let light_here = veil(at);
    let much = light_here.x * space.light.z;
    // Most of the screen is dark. There is no need to make dust there.
    let seen = smoothstep(0.006, 0.05, much);
    if seen <= 0.0 {
        return vec4f(space.deep.rgb, 1.0);
    }

    // The light itself, far behind all of the dust.
    var colour = space.deep.rgb + space.veil.rgb * much * seen * 0.07 + space.edge.rgb * much * much * 0.05;
    var clear = 1.0;
    for (var i = 0u; i < LAYERS; i++) {
        let layer = space.layers[i];
        let far = layer.x;
        let share = far / space.depth;
        let sample_at = combed(at * far + space.camera) + layer.zw;
        let here = thickness(sample_at, true);
        let thick = smoothstep(0.45, 0.82, here) * layer.y;
        if thick <= 0.0 {
            continue;
        }
        let beyond = thickness(sample_at + combed(light_here.yz) * 0.13, false);
        let hides = 1.0 - exp(-5.0 * thick);
        // Light leaks through where it is thin, and catches edges that face it.
        // Thick dust stands in its own shade.
        let thin = exp(-4.5 * thick);
        let facing = smoothstep(-0.08, 0.15, here - beyond);
        let caught = facing * (1.0 - 0.75 * smoothstep(0.50, 0.85, beyond));
        let cloud = mix(space.veil.rgb, space.edge.rgb, caught * caught * min(much * 1.3, 1.0));
        let shell = shells(vec3f(at * far, far)) * space.shell.w;
        // Near dust is mostly a shadow.
        let near_shade = 0.12 + 0.88 * smoothstep(0.15, 0.7, share);
        let light = (0.012 * seen + 1.15 * much) * near_shade * (0.10 + 0.65 * caught + 0.40 * thin) * (1.0 + shell);
        colour = colour * (1.0 - hides * seen) + cloud * light * hides * seen;
        clear *= 1.0 - hides;
    }
    return vec4f(colour, mix(1.0, clear, seen));
}

// ---- Onto the screen ----

// Smoother than the graphics card's own blending, so no squares show.
fn smooth_dust(at: vec2f) -> vec4f {
    let size = vec2f(textureDimensions(picture));
    let place = at * size - 0.5;
    let cell = floor(place);
    let t = place - cell;
    let s = 1.0 - t;
    let w0 = s * s * s / 6.0;
    let w1 = (4.0 - 6.0 * t * t + 3.0 * t * t * t) / 6.0;
    let w3 = t * t * t / 6.0;
    let w2 = 1.0 - w0 - w1 - w3;
    let low = w0 + w1;
    let high = w2 + w3;
    let before = (cell - 0.5 + w1 / low) / size;
    let after = (cell + 1.5 + w3 / high) / size;
    return low.y * (low.x * textureSampleLevel(picture, smooth_sampler, before, 0.0)
        + high.x * textureSampleLevel(picture, smooth_sampler, vec2f(after.x, before.y), 0.0))
        + high.y * (low.x * textureSampleLevel(picture, smooth_sampler, vec2f(before.x, after.y), 0.0)
        + high.x * textureSampleLevel(picture, smooth_sampler, after, 0.0));
}

fn random(cell: vec2f) -> f32 {
    var p = fract(vec3f(cell.xyx) * 0.1031);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

@fragment
fn backdrop(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let at = position.xy / space.size;
    var colour = smooth_dust(at).rgb;
    let from_middle = (at - 0.5) * vec2f(1.0, 0.9);
    colour *= space.exposure.x * (1.0 - 1.1 * dot(from_middle, from_middle));
    // Never brighter than the ceiling, whatever the clouds do, so words can
    // always be read. Small messages at the bottom need that all the time.
    let ceiling = mix(space.ceiling, min(space.ceiling, space.light.w), smoothstep(0.80, 0.93, at.y));
    let light = brightness(colour);
    let over = light / ceiling;
    colour *= 1.0 / sqrt(1.0 + over * over);
    let shown = pow(max(colour, vec3f(0.0)), vec3f(1.0 / 2.2));
    // Too little for the eye to see, but it hides steps in the shading.
    let grain = random(position.xy) + random(position.yx + 71.0) - 1.0;
    return vec4f(shown + grain * 1.3 / 255.0, 1.0);
}

// ---- Stars and motes ----

struct Speck {
    @builtin(position) position: vec4f,
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) colour: vec3f,
    @location(2) @interpolate(flat) halo: f32,
}

// Four random numbers for each star.
fn chances(index: u32) -> vec4f {
    var v = vec4u(index, index ^ 0x9e3779b9u, index * 3u + 7u, index + 0x51f15eedu) * 1664525u + 1013904223u;
    v += v.yzwx * v.wxyz;
    v ^= v >> vec4u(16u);
    v += v.yzwx * v.wxyz;
    v ^= v >> vec4u(15u);
    return vec4f(v >> vec4u(8u)) / 16777216.0;
}

fn nowhere() -> Speck {
    return Speck(vec4f(2.0, 2.0, 0.0, 1.0), vec2f(0.0), vec3f(0.0), 0.0);
}

fn speck(index: u32, at: vec2f, radius: f32, colour: vec3f, halo: f32) -> Speck {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0;
    let point = (at * space.size.y + corner * radius) / space.size * 2.0;
    return Speck(vec4f(point.x, -point.y, 0.0, 1.0), corner, colour, halo);
}

@vertex
fn star(@builtin(vertex_index) index: u32, @builtin(instance_index) which: u32) -> Speck {
    let chance = chances(which);
    let more = chances(which + 100000u);
    let wide = max(space.size.x / space.size.y, 1.0) * 1.05;
    let far = fract(chance.z - space.travel / space.depth) * space.depth;
    // The same stars come round again to the side too.
    let room = vec2f(wide, 1.05) * space.depth;
    let place = (fract(chance.xy - space.camera / room) - 0.5) * room;
    let at = place / max(far, 0.01);
    if far < 0.05 || abs(at.x) > 0.52 * wide || abs(at.y) > 0.52 {
        return nowhere();
    }
    let share = far / space.depth;
    let shows = smoothstep(0.03, 0.14, share) * (1.0 - smoothstep(0.78, 1.0, share));
    // Few are bright, most are faint.
    let bright = 0.10 + 0.26 * more.x * more.x + 0.64 * pow(more.x, 24.0);
    let screen_at = at * vec2f(space.size.y / space.size.x, 1.0) + 0.5;
    let clear = textureSampleLevel(picture, smooth_sampler, screen_at, 0.0).a;
    let hidden = mix(1.0, 0.06 + 0.94 * clear, smoothstep(0.12, 0.42, share));
    let shell = shells(vec3f(place, far));
    let power = bright * shows * hidden * space.stars * (1.0 + 2.2 * shell) * (0.8 + 0.12 / share);
    let warmth = more.y;
    var colour = mix(vec3f(1.0, 0.86, 0.72), vec3f(1.0, 0.96, 0.90), smoothstep(0.0, 0.5, warmth));
    colour = mix(colour, vec3f(0.88, 0.93, 1.0), smoothstep(0.62, 1.0, warmth));
    // Drawn as a dot that is never smaller than a pixel, or it would twinkle.
    let scale = space.size.y / 1080.0;
    let halo = smoothstep(0.5, 1.0, bright);
    let radius = (2.5 + 3.4 * bright * (0.7 + 0.12 / share) + 8.0 * halo) * max(scale, 0.7);
    return speck(index, at, radius, colour * min(power, 1.0), halo);
}

@fragment
fn star_light(in: Speck) -> @location(0) vec4f {
    let far = length(in.at);
    if far >= 1.0 {
        discard;
    }
    // Bright ones have a small soft skirt, as in a photograph.
    let core = exp(-far * far * mix(6.5, 42.0, in.halo));
    let skirt = 0.10 * in.halo * pow(1.0 - far, 3.0);
    let light = in.colour * (core + skirt) * (1.0 - far * far);
    return vec4f(light, brightness(light));
}

// Specks of dust near the viewer, too close to be sharp.
@vertex
fn mote(@builtin(vertex_index) index: u32, @builtin(instance_index) which: u32) -> Speck {
    let chance = chances(which + 7000u);
    let more = chances(which + 9000u);
    let deep = 0.9;
    let far = 0.12 + fract(chance.z - space.travel / deep) * deep;
    let wide = max(space.size.x / space.size.y, 1.0) * 1.3;
    let room = vec2f(wide, 1.3) * (deep + 0.12) * 0.75;
    let place = (fract(chance.xy - space.camera / room) - 0.5) * room;
    let at = place / far;
    let shows = smoothstep(0.12, 0.3, far) * (1.0 - smoothstep(0.7, 1.0, far));
    let radius = (0.006 + 0.012 * more.x) / far;
    if shows <= 0.0 || abs(at.x) > wide || abs(at.y) > 0.5 + radius {
        return nowhere();
    }
    let light = space.light.z * 0.035 * (0.5 + 0.5 * more.y) * shows;
    let colour = pow(mix(space.veil.rgb, space.edge.rgb, 0.5 + 0.5 * more.z), vec3f(1.0 / 2.2));
    return speck(index, at, radius * space.size.y, colour * min(light, space.edge.a), 0.0);
}

@fragment
fn mote_light(in: Speck) -> @location(0) vec4f {
    let far = length(in.at);
    let light = in.colour * (1.0 - smoothstep(0.3, 1.0, far));
    return vec4f(light, brightness(light));
}
