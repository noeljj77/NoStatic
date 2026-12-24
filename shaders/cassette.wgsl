// A pixel world at night, drawn on a small grid. `back` is behind the words, and
// `front` is before them.

struct World {
    size: vec2f,
    ground: f32, // the row where the ground starts
    scroll: f32, // how far the walker has come, in cells
    spin: f32, // how far the reel has turned, in radians
    swell: f32, // bass
    calm: f32, // 1 when nobody sings
    time: f32,
    walker: vec4f, // left, top, frame, lamp light
}

@group(0) @binding(0) var<uniform> world: World;
@group(0) @binding(1) var walker: texture_2d<f32>;

const NIGHT = vec3f(0.030, 0.030, 0.052);
const DUSK = vec3f(0.128, 0.098, 0.165);
const FAR = vec3f(0.098, 0.082, 0.140);
const NEAR = vec3f(0.052, 0.047, 0.082);
const AMBER = vec3f(0.93, 0.62, 0.28);
const CREAM = vec3f(0.92, 0.87, 0.76);
const TAPE = vec3f(0.150, 0.098, 0.088);
const WALKER = vec2f(16.0, 24.0);

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    return vec4f(corner * 4.0 - 1.0, 0.0, 1.0);
}

fn random(cell: vec2f) -> f32 {
    var p = fract(vec3f(cell.xyx) * 0.1031);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

// A pattern of thresholds, for mixing two colours without a third one.
fn pattern(cell: vec2f) -> f32 {
    let x = u32(cell.x) & 3u;
    let y = u32(cell.y) & 3u;
    let a = ((x ^ y) & 1u) * 2u + (y & 1u);
    let b = (((x >> 1u) ^ (y >> 1u)) & 1u) * 2u + ((y >> 1u) & 1u);
    return (f32(a * 4u + b) + 0.5) / 16.0;
}

// A few steps from 0 to 1 instead of a smooth one.
fn steps(value: f32, count: f32, cell: vec2f) -> f32 {
    return floor(value * count + pattern(cell)) / count;
}

// The moon is a reel of tape.
fn reel(cell: vec2f, under: vec3f) -> vec3f {
    let radius = 0.215 * world.size.y + 2.0 * world.swell;
    let apart = cell - floor(vec2f(0.74 * world.size.x, 0.35 * world.size.y));
    let away = length(apart);
    if away > radius {
        return under;
    }
    let bright = mix(0.35, 1.0, world.calm);
    let angle = atan2(apart.y, apart.x) - world.spin;
    let hub = 0.44 * radius;
    if away > hub {
        // Wound tape, with a rim and a slow gleam that doesn't turn.
        let gleam = pow(abs(cos(atan2(apart.y, apart.x) - 0.7)), 10.0);
        let wound = 0.75 + 0.25 * step(2.0, fract(away / 5.0) * 5.0);
        let rim = step(radius - 1.6, away);
        return mix(under, TAPE * wound * (1.0 + steps(gleam, 3.0, cell)) + 0.13 * rim, bright);
    }
    // Three windows in the hub, and six teeth in the middle.
    let plastic = CREAM * 0.36 * bright;
    let third = abs(fract(angle / 2.094395) - 0.5);
    let hole = away > 0.5 * hub && away < 0.84 * hub && third < 0.31;
    let sixth = abs(fract(angle / 1.047198) - 0.5);
    let teeth = (away < 0.24 * hub) || (away < 0.36 * hub && sixth > 0.2);
    return select(plastic, NIGHT, hole || teeth);
}

// A row of houses. Gives a colour, and whether there is a house here.
fn houses(cell: vec2f, wide: f32, low: f32, high: f32, colour: vec3f, lit: f32, seed: f32) -> vec4f {
    let place = floor(cell.x / wide);
    let own = random(vec2f(place, seed));
    let height = floor(mix(low, high, own * own));
    let inside = vec2f(cell.x - place * wide, world.ground - cell.y);
    var top = height;
    // Some have a chimney or an aerial.
    let extra = random(vec2f(place, seed + 5.0));
    if extra > 0.55 && inside.x >= 4.0 && inside.x < 7.0 {
        top += 4.0;
    }
    if extra < 0.2 && inside.x == 9.0 {
        top += 9.0;
    }
    if inside.y > top {
        return vec4f(0.0);
    }
    let window = vec2f(floor(inside.x / 5.0), floor((height - inside.y) / 7.0));
    let at = vec2f(inside.x - window.x * 5.0, (height - inside.y) - window.y * 7.0);
    let glass = at.x >= 2.0 && at.x < 4.0 && at.y >= 3.0 && at.y < 6.0;
    let someone = random(vec2f(place * 7.0 + window.x, window.y + seed * 3.0));
    if glass && someone < lit && inside.y > 3.0 {
        return vec4f(AMBER * (0.30 + 0.35 * random(vec2f(someone * 90.0, seed))), 1.0);
    }
    return vec4f(colour, 1.0);
}

@fragment
fn back(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let cell = floor(position.xy);
    let down = cell.y / world.ground;
    var colour = mix(NIGHT, DUSK, steps(down * down * down, 7.0, cell));

    let sky = vec2f(cell.x + floor(world.scroll * 0.02), cell.y);
    let tile = floor(sky / 19.0);
    let star = tile * 19.0 + floor(19.0 * vec2f(random(tile), random(tile + 40.0)));
    if all(sky == star) && random(tile + 80.0) > 0.35 {
        let twinkle = 0.75 + 0.25 * sin(world.time * 0.9 + 60.0 * random(tile + 9.0));
        colour += CREAM * 0.42 * random(tile + 120.0) * twinkle * (1.0 - down);
    }
    colour = reel(cell, colour);

    let far = houses(vec2f(cell.x + floor(world.scroll * 0.18), cell.y), 21.0, 16.0, 62.0, FAR, 0.10, 3.0);
    colour = mix(colour, far.rgb, far.a);
    let near = houses(vec2f(cell.x + floor(world.scroll * 0.42), cell.y), 34.0, 8.0, 38.0, NEAR, 0.13, 11.0);
    colour = mix(colour, near.rgb, near.a);
    return vec4f(colour, 1.0);
}

@fragment
fn front(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let cell = floor(position.xy);
    let own = cell - world.walker.xy;
    if all(own >= vec2f(0.0)) && all(own < WALKER) {
        let at = vec2i(own + vec2f(world.walker.z * WALKER.x, 0.0));
        let drawn = textureLoad(walker, at, 0);
        if drawn.a > 0.5 {
            return vec4f(drawn.rgb, 1.0);
        }
    }
    let along = cell.x + floor(world.scroll);
    let below = cell.y - world.ground;
    if below >= 0.0 {
        if below < 1.0 {
            return vec4f(CREAM * 0.62, 1.0);
        }
        if below < 8.0 {
            // The street is tape too, with gleams that show it moving.
            let part = floor(along / 23.0);
            let apart = along - part * 23.0 - below;
            let gleam = f32(apart >= 4.0 && apart < 4.0 + 9.0 * random(vec2f(part, 2.0)));
            return vec4f(TAPE * (1.0 + 0.6 * gleam), 1.0);
        }
        return vec4f(NIGHT * 0.8, 1.0);
    }

    // Street lamps.
    let lamp = floor(along / 170.0);
    let apart = vec2f(along - lamp * 170.0 - 85.0, -below);
    let high = 46.0;
    if (apart.x == 0.0 && apart.y <= high) || (apart.y == high && apart.x >= 0.0 && apart.x < 7.0) {
        return vec4f(FAR * 1.5, 1.0);
    }
    if apart.y == high - 1.0 && apart.x >= 4.0 && apart.x < 8.0 {
        return vec4f(AMBER, 1.0);
    }
    // Light falls in a cone, in a few steps.
    let fall = high - 1.0 - apart.y;
    let aside = abs(apart.x - 5.5);
    if fall > 0.0 && aside < 3.0 + fall * 0.42 {
        let light = (0.10 + 0.08 * world.walker.w) * (1.0 - fall / high * 0.6);
        let soft = 1.0 - aside / (3.0 + fall * 0.42);
        let alpha = light * steps(min(soft * 2.0, 1.0), 2.0, cell);
        return vec4f(AMBER * alpha, alpha);
    }
    return vec4f(0.0);
}
