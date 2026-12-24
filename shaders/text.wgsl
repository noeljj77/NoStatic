// A piece of text drawn once into a coverage texture, then placed and coloured.
// It can light up in reading order, glow, crumble like ash, bleed like ink,
// break into pieces, and be drawn as an outline first.

/// The size of a piece, in font sizes. The same as in `text.rs`.
const SHARD = 0.55;
/// The part of a break where the letters have cracked, but still stand.
const CRACK = 0.12;
/// How far the light of an outline reaches, in font sizes. As in `trail.rs`.
const REACH = 0.06;

struct Word {
    @location(0) place: vec4f, // left, top, width, height around the pivot
    @location(1) turn: vec4f, // pivot x and y in pixels, scale, angle
    @location(2) rest: vec4f,
    @location(3) ink: vec4f,
    @location(4) hot: vec4f, // colour, then heat
    @location(5) halo: vec4f,
    @location(6) burn: vec4f, // lit, softness, dissolve, font size
    @location(7) span: vec4f, // start and end of the word across the texture, blur, trace
    @location(8) state: vec4f, // bleed, how far it has broken, force, gravity
    @location(9) piece: vec4f, // where it was hit from the pivot, then the cell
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
    @location(7) @interpolate(flat) span: vec4f,
    @location(8) @interpolate(flat) state: vec4f,
    @location(9) @interpolate(flat) piece: vec4f,
    @location(10) @interpolate(flat) across: vec2f, // the picture's size in pixels
}

@group(0) @binding(0) var<uniform> viewport: vec4f; // width, height, unused, unused
@group(0) @binding(1) var smooth_sampler: sampler;
@group(1) @binding(0) var letters: texture_2d<f32>;
@group(1) @binding(1) var soft_letters: texture_2d<f32>;
@group(1) @binding(2) var trail: texture_2d<f32>; // nearness to an edge, place along it

@vertex
fn vertex(@builtin(vertex_index) index: u32, word: Word) -> Varyings {
    var corner = vec2f(f32(index & 1u), f32(index >> 1u));
    var angle = word.turn.w;
    var scale = word.turn.z;
    var middle = vec2f(0.0);
    var moved = vec2f(0.0);
    if word.state.x > 0.0 {
        // Room for the ink to spread into.
        corner += (corner - 0.5) * 0.8 * word.state.x * word.burn.w / word.place.zw;
    }
    let gone = word.state.y;
    if gone > 0.0 {
        // Only the part of the word around this piece.
        let cell = word.piece.zw;
        let per_cell = SHARD * word.burn.w / word.place.zw;
        corner = clamp((cell - 0.7 + corner * 2.4) * per_cell, vec2f(0.0), vec2f(1.0));
        middle = word.place.xy + clamp((cell + 0.5) * per_cell, vec2f(0.0), vec2f(1.0)) * word.place.zw;
        let away = middle - word.piece.xy;
        let far = length(away) / viewport.y;
        let out = away / max(length(away), 1.0);
        // Every word breaks in its own way, and the same way each time.
        let own = cell + floor(word.place.zw);
        let chance = vec3f(random(own), random(own * 1.7 + 9.0), random(own * 2.3 + 31.0));
        // First cracks run out from the hit, and the pieces come loose.
        let crack = smoothstep(0.0, 0.06, gone - 0.06 * min(far, 1.0));
        scale *= 1.0 - 0.07 * crack;
        angle += (chance.y - 0.5) * 0.12 * crack;
        moved = (out * 0.004 + (chance.yz - 0.5) * 0.006) * crack * viewport.y;
        // Then everything bursts. Near the hit, pieces fly faster.
        let burst = flown(gone);
        let speed = word.state.z * (0.05 + 0.12 * chance.x) / (0.6 + far);
        let slowing = 1.0 - (1.0 - burst) * (1.0 - burst);
        moved += ((out + (chance.yz - 0.5) * 0.5) * speed * slowing
            + vec2f(0.0, 0.16 * word.state.w * burst * burst)) * viewport.y;
        angle += (chance.y - 0.5) * 3.0 * burst;
        // They wear away as they go, so few of them cross the same place.
        scale *= mix(1.0, 0.15 + 0.35 * chance.z, slowing);
    }
    let flat_point = (word.place.xy + corner * word.place.zw - middle) * scale;
    let c = cos(angle);
    let s = sin(angle);
    let turned = vec2f(flat_point.x * c - flat_point.y * s, flat_point.x * s + flat_point.y * c)
        + middle * word.turn.z + moved;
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
    out.state = word.state;
    out.piece = word.piece;
    out.across = word.place.zw;
    return out;
}

// How far the pieces are through their flight, from 0 to 1.
fn flown(gone: f32) -> f32 {
    return clamp((gone - CRACK) / (1.0 - CRACK), 0.0, 1.0);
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

// The point each piece is grown around, in cells.
fn seed(cell: vec2f) -> vec2f {
    return cell + 0.5 + 0.7 * (vec2f(random(cell + 3.1), random(cell + 17.7)) - 0.5);
}

// Is this place nearer to this piece's point than to any other's? There are only
// `count` pieces across and down, so the ones at the edge reach further out.
fn belongs(at: vec2f, piece: vec2f, count: vec2f) -> bool {
    let own = distance(at, seed(piece));
    let cell = floor(at);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let other = cell + vec2f(f32(x), f32(y));
            let real = all(other >= vec2f(0.0)) && all(other < count);
            if real && any(other != piece) && distance(at, seed(other)) < own {
                return false;
            }
        }
    }
    return true;
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4f {
    let bleed = in.state.x;
    var at = in.at;
    if bleed > 0.0 {
        // Water carries the ink about, in big slow curls and small quick ones.
        let slow = vec2f(noise(in.ems * 2.3 + 5.0), noise(in.ems * 2.3 + 40.0)) - 0.5;
        let quick = vec2f(noise(in.ems * 8.0 + 11.0), noise(in.ems * 8.0 + 70.0)) - 0.5;
        // Threads of it are drawn upwards, some much further than others.
        let thread = noise(vec2f(in.ems.x * 3.4 + slow.y * 2.0, in.ems.y * 0.9 + 23.0));
        let pull = vec2f(0.0, 0.7 * thread * thread);
        at += (slow * 0.5 + quick * 0.1 + pull) * bleed * in.burn.w / in.across;
    }
    var covered = textureSampleLevel(letters, smooth_sampler, at, 0.0).r;
    let around = textureSampleLevel(soft_letters, smooth_sampler, at, 0.0).r;
    if covered + around < 0.002 {
        discard;
    }
    if bleed > 0.0 {
        // Letters blur into a cloud that is thicker in some places.
        let thick = 0.55 + 0.9 * noise(in.ems * 4.0 + vec2f(0.0, bleed * 1.5));
        covered = mix(covered, min(around * thick, 1.0), smoothstep(0.0, 0.55, bleed));
    }
    let broken = in.state.y;
    if broken > 0.0 {
        let count = ceil(in.across / in.burn.w / SHARD);
        if !belongs(in.ems / SHARD, in.piece.zw, count) {
            discard;
        }
    }
    // Out of focus.
    covered = mix(covered, around, in.span.z);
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
    var colour = mix(plain.rgb, in.hot.rgb, heat);
    var alpha = plain.a * covered * (1.0 - eaten);
    if broken > 0.0 {
        // Pieces catch the light differently as they turn.
        colour *= mix(1.0, 0.78 + 0.34 * random(in.piece.zw + 5.0), min(broken / CRACK, 1.0));
        // Faint before they have gone far. Solid pieces crossing each other would
        // flicker, and be in the way of the next line.
        alpha *= (1.0 - 0.25 * min(broken / CRACK, 1.0)) * pow(max(1.0 - flown(broken) * 1.5, 0.0), 3.0);
    }
    let glow = clamp(in.halo.a * around * sung * (1.0 - gone) * (1.0 - min(broken * 4.0, 1.0)), 0.0, 1.0) * (1.0 - alpha);
    if in.span.w >= 0.0 {
        return traced(in, colour, alpha, glow);
    }
    return vec4f(colour * alpha + in.halo.rgb * glow, alpha + glow);
}

// The outline, as far as it has been drawn, with the filling over it.
fn traced(in: Varyings, colour: vec3f, alpha: f32, glow: f32) -> vec4f {
    let drawn = min(in.span.w, 1.0);
    let filled = max(in.span.w - 1.0, 0.0);
    let near = textureSampleLevel(trail, smooth_sampler, in.at, 0.0).r;
    let cells = vec2f(textureDimensions(trail));
    let along = textureLoad(trail, vec2i(clamp(in.at * cells, vec2f(0.0), cells - 1.0)), 0).g;
    let size = in.burn.w;
    let away = (1.0 - near) * REACH * size; // in pixels
    let line = clamp(max(0.015 * size, 0.7) + 0.5 - away, 0.0, 1.0) * f32(near > 0.0);

    // The pen starts past nothing, and is off the paper once it is done.
    let pen = drawn * 1.04 - 0.02;
    let done = smoothstep(-0.012, 0.0, pen - along);
    let writing = smoothstep(0.0, 0.05, drawn) * (1.0 - smoothstep(0.93, 1.0, drawn));
    let light = exp(-max(pen - along, 0.0) * 14.0) * done * writing;
    let solid = in.ink.a * (1.0 - in.burn.z);
    let stroke = line * done * mix(0.85, 1.0, light) * solid * (1.0 - filled * filled * filled);
    let spill = near * near * light * 0.5 * solid;

    let inside = alpha * filled;
    let full = max(inside, stroke);
    let shine = max(glow * filled, spill) * (1.0 - full);
    let ink = mix(colour, in.hot.rgb, light);
    let around = select(in.halo.rgb, in.hot.rgb, spill > glow * filled);
    return vec4f(ink * full + around * shine, full + shine);
}
