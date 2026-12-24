// A fogged window with rain on it, and words wiped into the fog.

struct Glass {
    size: vec2f,
    time: f32,
    words: f32, // 1 if there are any
    fog: vec4f, // colour of the fog itself, then how thick it is
    pale: vec4f, // the light through wiped glass, then how bright once sung
    warm: vec4f, // the same while it is being sung, then how bright before
    limit: vec4f, // brightest behind words, brightest alone, how much words have the screen, unused
}

@group(0) @binding(0) var<uniform> glass: Glass;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(0) @binding(2) var again_sampler: sampler;
@group(0) @binding(3) var city: texture_2d<f32>;
@group(0) @binding(4) var small_city: texture_2d<f32>;
@group(0) @binding(5) var soft_city: texture_2d<f32>;
@group(0) @binding(6) var beads: texture_2d<f32>; // lean, height, patches, grain
@group(0) @binding(7) var tracks: texture_2d<f32>; // cleared, lit
@group(0) @binding(8) var words: texture_2d<f32>; // how sung, heat, halo, covered + halo

fn light(colour: vec3f) -> f32 {
    return dot(colour, vec3f(0.2126, 0.7152, 0.0722));
}

// Rolls bright places off gently, so that nothing is brighter than `most`.
fn held(colour: vec3f, most: f32) -> vec3f {
    let bright = max(light(colour), 1e-5);
    return colour * (most * (1.0 - exp(-bright / most)) / bright);
}

fn for_screen(colour: vec3f, grain: f32) -> vec4f {
    // The grain hides steps in the dark shades.
    return vec4f(pow(max(colour, vec3f(0.0)), vec3f(1.0 / 2.2)) + (grain - 0.5) * 1.6 / 255.0, 1.0);
}

// How bright the glass can be now.
fn brightest() -> f32 {
    return mix(glass.limit.y, glass.limit.x, glass.limit.z);
}

fn covered(at: vec2i) -> f32 {
    let here = textureLoad(words, at, 0);
    return clamp(here.a - here.b, 0.0, 1.0);
}

// Tracks.

struct TrackVaryings {
    @builtin(position) position: vec4f,
    @location(0) at: vec2f, // from the start, along and across
    @location(1) @interpolate(flat) long: f32,
    @location(2) @interpolate(flat) widths: vec2f,
    @location(3) @interpolate(flat) clear: vec2f,
    @location(4) @interpolate(flat) lit: f32,
}

@vertex
fn track_vertex(
    @builtin(vertex_index) index: u32,
    @location(0) ends: vec4f,
    @location(1) state: vec4f, // both widths, then how clear at both ends
    @location(2) lit: f32,
) -> TrackVaryings {
    let along = ends.zw - ends.xy;
    let long = max(length(along), 1e-5);
    let way = along / long;
    let reach = max(state.x, state.y) * 1.3;
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    let at = vec2f(mix(-reach, long + reach, corner.x), mix(-reach, reach, corner.y));
    let place = (ends.xy + way * at.x + vec2f(-way.y, way.x) * at.y) * glass.size.y / glass.size;
    var out: TrackVaryings;
    out.position = vec4f(place.x * 2.0 - 1.0, 1.0 - place.y * 2.0, 0.0, 1.0);
    out.at = at;
    out.long = long;
    out.widths = state.xy;
    out.clear = state.zw;
    out.lit = lit;
    return out;
}

@fragment
fn track_fragment(in: TrackVaryings) -> @location(0) vec4f {
    let t = clamp(in.at.x / in.long, 0.0, 1.0);
    let far = length(in.at - vec2f(t * in.long, 0.0));
    let width = max(mix(in.widths.x, in.widths.y, t), 1e-5);
    let clear = (1.0 - smoothstep(0.62, 1.2, far / width)) * mix(in.clear.x, in.clear.y, t);
    return vec4f(clear, clear * in.lit, 0.0, 1.0);
}

// The window.

@vertex
fn whole(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    return vec4f(corner * 4.0 - 1.0, 0.0, 1.0);
}

@fragment
fn window(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let uv = position.xy / glass.size;
    let scale = 1080.0 / glass.size.y;
    let bead = textureSampleLevel(beads, again_sampler, position.xy * scale / 512.0, 0.0);
    let broad = textureSampleLevel(beads, again_sampler, uv * vec2f(glass.size.x / glass.size.y, 1.0) * 0.62 + 0.13, 0.0).b;
    let track = textureSampleLevel(tracks, smooth_sampler, uv, 0.0).rg;

    // Thinner in patches, and even where there are words.
    let thick = clamp(glass.fog.w + (broad - 0.5) * mix(0.75, 0.25, glass.limit.z), 0.0, 1.0);
    // Fog creeps back over a track bead by bead, not all at once.
    let wiped = smoothstep(0.12, 0.62, track.r + (bead.g - 0.45) * 0.30 * smoothstep(0.0, 0.2, track.r));
    let fogged = thick * (1.0 - wiped);

    // Beads scatter the light that is behind them, each from its own side.
    let lean = bead.r * 2.0 - 1.0;
    let through = textureSampleLevel(soft_city, smooth_sampler, uv + vec2f(0.0, lean * 0.05), 0.0).rgb;
    var fog = through * (1.05 + 0.45 * lean * bead.g) + glass.fog.rgb * (0.85 + 0.3 * bead.g);
    let clear = textureSampleLevel(city, smooth_sampler, uv, 0.0).rgb;
    var colour = mix(clear, fog, fogged);
    // Some haze is left even where a drop has been, or tracks look like cracks.
    colour += (glass.fog.rgb * 0.62 + through * 0.18) * wiped * thick;
    // The picture gets darker towards its corners.
    let corner = (uv - 0.5) * vec2f(1.25, 1.15);
    colour *= 1.0 - 0.75 * smoothstep(0.12, 0.85, dot(corner, corner) * 1.6);

    // Words can be anywhere, so the whole picture is quiet behind them.
    colour = held(colour, brightest());

    // A letter's own water runs down from it and carries its light.
    colour = mix(colour, glass.pale.rgb * glass.warm.w, 0.8 * track.g);
    if glass.words > 0.0 {
        colour = write(colour, position.xy, bead, broad, clear);
    }
    return for_screen(colour, bead.a);
}

// Letters are places where a finger took the fog away, and light comes through.
fn write(behind: vec3f, place: vec2f, bead: vec4f, broad: f32, clear: vec3f) -> vec3f {
    // Beads along the edge spoil the line a little, as they do under a finger.
    let rough = vec2f(bead.g - 0.4, bead.r - 0.5) * vec2f(1.0, 1.3) * glass.size.y / 1080.0;
    let near = place + rough * 0.8;
    let at = vec2i(near);
    let mark = textureSampleLevel(words, smooth_sampler, near / glass.size, 0.0);
    if mark.a < 0.002 {
        return behind;
    }
    let far = i32(max(round(glass.size.y / 430.0), 1.0));
    let left = covered(at - vec2i(far, 0));
    let right = covered(at + vec2i(far, 0));
    let up = covered(at - vec2i(0, far));
    let down = covered(at + vec2i(0, far));
    let cover = clamp(mark.a - mark.b, 0.0, 1.0);
    let sung = clamp(mark.r / max(cover, 1e-3), 0.0, 1.0);
    let heat = clamp(mark.g / max(cover, 1e-3), 0.0, 1.0);

    // Warm light spills into the fog around a word as it is sung.
    var colour = behind + glass.warm.rgb * mark.b * mark.b * 0.10;
    // Water pushed aside stands around the letter in a thin dark line.
    let around = max(max(left, right), max(up, down));
    colour *= 1.0 - 0.46 * around * (1.0 - cover);

    let bright = mix(glass.warm.w, glass.pale.w, clamp(sung * 2.0 - 1.0, 0.0, 1.0)) * smoothstep(0.0, 0.45, sung);
    // The wet edge catches light from above, and is darker below.
    let lean = clamp((down - up) * 0.7 + (right - left) * 0.5, -1.0, 1.0);
    // A half wiped letter still has beads in it. A sung one is clean.
    let film = 0.14 * (bead.r - 0.5) * (1.0 - smoothstep(0.5, 1.0, sung));
    let wet = 1.0 + 0.10 * lean + film + 0.14 * (broad - 0.5);
    var inside = mix(glass.pale.rgb, glass.warm.rgb, heat) * bright * wet;
    // A little of the city shows in it.
    inside += clear * 0.10 * sung;
    // Some styles light the air around a hot word in its own colour. It has to
    // stay faint and end softly, or it looks like a second, fatter letter.
    let faint = cover * smoothstep(0.01, 0.09, cover);
    let solid = mix(faint, pow(cover, 2.4), min(heat * 1.6, 1.0));
    return mix(colour, inside, solid);
}

// Drops.

struct DropVaryings {
    @builtin(position) position: vec4f,
    @location(0) at: vec2f, // 1 is the edge
    @location(1) @interpolate(flat) state: vec4f, // seed, stretch, lit, radius in pixels
    @location(2) @interpolate(flat) middle: vec2f,
}

@vertex
fn drop_vertex(
    @builtin(vertex_index) index: u32,
    @location(0) place: vec4f, // middle, half width, half height
    @location(1) state: vec4f,
) -> DropVaryings {
    let corner = (vec2f(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0) * 1.35;
    let wide = glass.size.y / glass.size;
    let at = (place.xy + corner * place.zw) * wide;
    var out: DropVaryings;
    out.position = vec4f(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0);
    out.at = corner;
    out.state = vec4f(state.xyz, place.z * glass.size.y);
    out.middle = place.xy * wide;
    return out;
}

@fragment
fn drop_fragment(in: DropVaryings) -> @location(0) vec4f {
    let seed = in.state.x * 6.283;
    let stretch = in.state.y;
    let radius = in.state.w;
    // Running drops are heavy at the bottom. Still ones are a little uneven.
    var at = in.at;
    at.x *= 1.0 + 0.42 * stretch * (-at.y * 0.5 + 0.1);
    let turn = atan2(at.y, at.x);
    let uneven = 0.075 * sin(2.0 * turn + seed) + 0.05 * sin(3.0 * turn + seed * 3.0);
    let far = length(at) / (0.93 + uneven * smoothstep(3.0, 8.0, radius) * (1.0 - 0.6 * stretch));
    let soft = 1.2 / max(radius, 1.2);
    let cover = 1.0 - smoothstep(1.0 - soft, 1.0 + soft * 0.4, far);
    // Its shadow on the fog, just below.
    let shade = 0.34 * (1.0 - smoothstep(0.72, 1.32, length(at - vec2f(0.0, 0.12)))) * (1.0 - cover);

    var strength = 1.0;
    let still = 1.0 - smoothstep(0.05, 0.3, stretch);
    if glass.words > 0.0 {
        // A finger has wiped these away. Running ones let the letter through.
        strength = 1.0 - covered(vec2i(in.position.xy)) * mix(0.94, 1.0, still);
    }

    // A drop is a strong lens, so the whole city is in it upside down.
    let height = sqrt(max(1.0 - far * far, 0.0));
    let bend = at * (0.45 + 0.55 * far * far);
    let look = vec2f(mix(0.5, in.middle.x, 0.7), 0.50) - bend * vec2f(0.20, 0.40);
    let seen = textureSampleLevel(small_city, smooth_sampler, look, 0.0).rgb;
    let around = textureSampleLevel(soft_city, smooth_sampler, look, 0.0).rgb;
    var colour = mix(seen, around, 0.35) * 1.45 + glass.fog.rgb * 0.35;
    // Dark at the rim, most of all at the top, and light gathers at the bottom.
    let rim = smoothstep(0.55, 1.0, far);
    colour *= 1.0 - rim * mix(0.88, 0.45, smoothstep(-0.6, 0.8, at.y));
    let bow = smoothstep(0.42, 0.74, far) * (1.0 - smoothstep(0.76, 0.98, far)) * smoothstep(0.25, 0.95, at.y / max(far, 0.01));
    colour += (around * 1.3 + glass.pale.rgb * 0.06) * bow;
    let glint = 1.0 - smoothstep(0.08, 0.26, length((at - vec2f(-0.30, -0.42)) * vec2f(1.0, 1.5)));
    colour += glass.pale.rgb * 0.42 * glint * smoothstep(2.5, 6.0, radius);
    colour = mix(colour, glass.pale.rgb * (0.30 + 0.45 * height), 0.4 * in.state.z);
    colour = held(colour, brightest() * 1.8);

    let alpha = cover * strength;
    let screen = for_screen(colour, 0.5).rgb;
    return vec4f(screen * alpha, alpha + shade * strength);
}
