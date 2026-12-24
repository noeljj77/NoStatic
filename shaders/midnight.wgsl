// Almost nothing: near-black, and two hairlines that cross at a right angle.

struct Scene {
    size: vec2f,
    time: f32,
    lines: f32, // how visible the lines are
    dark: vec4f, // colour, then how much light there is around the crossing
    pale: vec4f,
    cross: vec4f, // x and y in screen heights from the middle, unused
    ripples: array<vec4f, 4>, // age, strength, unused
}

@group(0) @binding(0) var<uniform> scene: Scene;

/// Screen heights a second.
const SPEED = 0.62;
const WIDTH = 0.075;
const RIPPLE_SECONDS = 2.0;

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

// Beats run along the lines, away from where they cross, as if one had been
// plucked there. Gives how far the line has moved, and its extra light.
fn pluck(along: f32) -> vec2f {
    var moved = vec2f(0.0);
    for (var i = 0u; i < 4u; i++) {
        let ripple = scene.ripples[i];
        if ripple.x >= RIPPLE_SECONDS || ripple.y <= 0.0 {
            continue;
        }
        let phase = (abs(along) - ripple.x * SPEED) / WIDTH;
        if abs(phase) > 2.6 {
            continue;
        }
        let left = 1.0 - ripple.x / RIPPLE_SECONDS;
        let shape = exp(-phase * phase) * ripple.y * left * left;
        moved += vec2f(cos(phase * 3.2) * 0.026, 1.0) * shape;
    }
    return moved;
}

// A line about two pixels wide with soft edges.
fn line(away: f32, along: f32) -> f32 {
    let wave = pluck(along);
    let pixels = abs(away - wave.x) * scene.size.y;
    let thick = scene.size.y / 1080.0 * 0.9;
    let edge = 1.0 - smoothstep(thick, thick + 1.0, pixels);
    // It thins out towards the edges of the screen.
    let far = 1.0 - smoothstep(0.25, 0.95, abs(along));
    return edge * far * (0.62 + 0.38 * min(wave.y, 1.0));
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let at = (position.xy - 0.5 * scene.size) / scene.size.y - scene.cross.xy;
    var colour = scene.dark.rgb;
    let pool = exp(-dot(at, at) * 3.2) * scene.dark.a;
    colour += scene.pale.rgb * pool;
    var lit = 0.0;
    if scene.lines > 0.001 {
        // Only pixels near a line need the work.
        if abs(at.y) < 0.05 {
            lit = line(at.y, at.x);
        }
        if abs(at.x) < 0.05 {
            lit = max(lit, line(at.x, at.y));
        }
    }
    colour = mix(colour, scene.pale.rgb, lit * scene.lines);
    // Grain like film, and enough of it to hide steps in the dark.
    let grain = random(position.xy + floor(scene.time * 12.0) * 17.0) - 0.5;
    colour += grain * 0.012;
    return vec4f(colour, 1.0);
}
