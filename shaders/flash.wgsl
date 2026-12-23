// The last step before the screen. Nothing may flash more than 3 times in a
// second, however the picture was made.
//
// The screen is divided into cells. For each one this follows how bright, and
// how red, the picture that was really shown has been. A change of direction
// counts once it is big enough to matter, and a flash is two of them. When a
// cell has used up its changes, the new picture is only let in as far as it
// can go without making another.

const GRID = vec2u(64u, 36u);
/// A change smaller than this, out of 1, doesn't count. Guidelines use 0.1.
const LIGHT_STEP = 0.07;
const RED_STEP = 0.05;
/// Changes of direction allowed at once. Six would be exactly 3 flashes.
const LIGHT_CHANGES = 5u;
const RED_CHANGES = 3u;
/// Slightly over a second, so rounding can't let one more in.
const WINDOW = 1.05;

struct Track {
    // 1 after rising, -1 after falling, 0 before either.
    direction: f32,
    low: f32,
    high: f32,
    // Seconds since each recent change, newest first.
    ages: array<f32, 5>,
}

struct Cell {
    light: Track,
    red: Track,
    seen: u32,
}

struct Frame {
    seconds: f32, // since the last frame
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(0) @binding(2) var wanted: texture_2d<f32>;
@group(0) @binding(3) var shown: texture_2d<f32>;
@group(0) @binding(4) var<storage, read_write> cells: array<Cell>;
@group(0) @binding(5) var<storage, read_write> amounts: array<f32>;
@group(0) @binding(6) var spread_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(7) var spread: texture_2d<f32>;

fn light(colour: vec3f) -> f32 {
    return dot(colour, vec3f(0.2126, 0.7152, 0.0722));
}

// Above zero only for strong reds.
fn redness(colour: vec3f) -> f32 {
    return colour.r - colour.g - colour.b;
}

fn follow(before: Track, level: f32, step: f32) -> Track {
    var track = before;
    for (var i = 0u; i < 5u; i++) {
        track.ages[i] = min(track.ages[i] + frame.seconds, 1000.0);
    }
    track.low = min(track.low, level);
    track.high = max(track.high, level);
    let rose = track.direction <= 0.0 && level - track.low >= step;
    let fell = track.direction >= 0.0 && track.high - level >= step;
    if rose || fell {
        for (var i = 4u; i > 0u; i--) {
            track.ages[i] = track.ages[i - 1u];
        }
        track.ages[0] = 0.0;
        track.direction = select(-1.0, 1.0, rose);
        track.low = level;
        track.high = level;
    }
    return track;
}

// How much of the new picture can be shown, if it could make the level rise or
// fall by this much.
fn room(track: Track, level: f32, rise: f32, fall: f32, step: f32, most: u32) -> f32 {
    if track.ages[most - 1u] > WINDOW {
        return 1.0;
    }
    let slack = 0.9 * step;
    if track.direction > 0.0 {
        return clamp((level - (track.high - slack)) / max(fall, 1e-6), 0.0, 1.0);
    }
    return clamp((track.low + slack - level) / max(rise, 1e-6), 0.0, 1.0);
}

fn fresh(level: f32) -> Track {
    return Track(0.0, level, level, array(1000.0, 1000.0, 1000.0, 1000.0, 1000.0));
}

@compute @workgroup_size(8, 4)
fn measure(@builtin(global_invocation_id) id: vec3u) {
    let size = textureDimensions(wanted);
    let first = id.xy * size / GRID;
    let to = max((id.xy + 1u) * size / GRID, first + 1u);
    var light_now = 0.0;
    var light_rise = 0.0;
    var light_fall = 0.0;
    var red_now = 0.0;
    var red_rise = 0.0;
    var red_fall = 0.0;
    var count = 0.0;
    // Each sample is the average of four pixels.
    for (var y = first.y; y < to.y; y += 2u) {
        for (var x = first.x; x < to.x; x += 2u) {
            let at = (vec2f(f32(x), f32(y)) + 1.0) / vec2f(size);
            let new_colour = textureSampleLevel(wanted, smooth_sampler, at, 0.0).rgb;
            let old_colour = textureSampleLevel(shown, smooth_sampler, at, 0.0).rgb;
            let old_light = light(old_colour);
            let change = light(new_colour) - old_light;
            light_now += old_light;
            light_rise += max(change, 0.0);
            light_fall += max(-change, 0.0);
            let old_red = redness(old_colour);
            let new_red = redness(new_colour);
            red_now += max(old_red, 0.0);
            red_rise += max(max(new_red, 0.0) - max(old_red, 0.0), 0.0);
            red_fall += select(0.0, max(old_red - new_red, 0.0), old_red > 0.0);
            count += 1.0;
        }
    }
    light_now /= count;
    red_now /= count;

    let index = id.y * GRID.x + id.x;
    var cell = cells[index];
    var amount = 1.0;
    if cell.seen < 2u {
        // Nothing had been shown before the first frame.
        cell.light = fresh(light_now);
        cell.red = fresh(red_now);
        cell.seen += 1u;
    } else {
        cell.light = follow(cell.light, light_now, LIGHT_STEP);
        cell.red = follow(cell.red, red_now, RED_STEP);
        amount = min(
            room(cell.light, light_now, light_rise / count, light_fall / count, LIGHT_STEP, LIGHT_CHANGES),
            room(cell.red, red_now, red_rise / count, red_fall / count, RED_STEP, RED_CHANGES),
        );
    }
    cells[index] = cell;
    amounts[index] = amount;
}

// Gives every cell the strictest amount around it, so that blending smoothly
// between cells can't give any pixel more than its own cell allows.
@compute @workgroup_size(8, 4)
fn soften(@builtin(global_invocation_id) id: vec3u) {
    var least = 1.0;
    let here = vec2i(id.xy);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let near = clamp(here + vec2i(x, y), vec2i(0), vec2i(GRID) - 1);
            least = min(least, amounts[u32(near.y) * GRID.x + u32(near.x)]);
        }
    }
    textureStore(spread_out, here, vec4f(least));
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    return vec4f(corner * 4.0 - 1.0, 0.0, 1.0);
}

// The same picture goes to the screen and into memory for the next frame.
struct Shown {
    @location(0) screen: vec4f,
    @location(1) kept: vec4f,
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> Shown {
    let new_colour = textureLoad(wanted, vec2i(position.xy), 0).rgb;
    let at = position.xy / vec2f(textureDimensions(wanted));
    let amount = textureSampleLevel(spread, smooth_sampler, at, 0.0).r;
    if amount >= 1.0 {
        return Shown(vec4f(new_colour, 1.0), vec4f(new_colour, 1.0));
    }
    let old_colour = textureSampleLevel(shown, smooth_sampler, at, 0.0).rgb;
    let colour = vec4f(mix(old_colour, new_colour, amount), 1.0);
    return Shown(colour, colour);
}
