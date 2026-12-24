// A sheet of paper in low, moving light, with shapes printed on it.

struct Scene {
    size: vec2f,
    time: f32,
    loudness: f32,
    paper: vec4f,
    shapes: array<vec4f, 3>, // x, y, radius, strength
    inks: array<vec4f, 3>,
    ripples: array<vec4f, 4>, // x, y, age, strength
    light: vec4f, // direction x and y, bend, detail
}

@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(0) @binding(2) var sheet: texture_2d<f32>; // grain, fibres, slope x, slope y

const RIPPLE_SPEED = 0.42;
const RIPPLE_WIDTH = 0.085;
const RIPPLE_SECONDS = 2.0;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    return vec4f(corner * 4.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    // Screen heights from the middle.
    let at = (position.xy - 0.5 * scene.size) / scene.size.y;
    let broad = textureSampleLevel(sheet, smooth_sampler, position.xy / scene.size.y * vec2f(0.5625, 1.0), 0.0);
    // The grain stays the same size on every screen.
    let fine = textureSampleLevel(sheet, smooth_sampler, position.xy / scene.light.w / vec2f(960.0, 540.0), 0.0);

    // Which way the sheet leans here.
    var slope = (broad.zw * 2.0 - 1.0) * 0.38;
    for (var i = 0u; i < 4u; i++) {
        let ripple = scene.ripples[i];
        if ripple.z >= RIPPLE_SECONDS || ripple.w <= 0.0 {
            continue;
        }
        let away = at - ripple.xy;
        let far = length(away);
        let phase = (far - ripple.z * RIPPLE_SPEED) / RIPPLE_WIDTH;
        if abs(phase) > 2.5 {
            continue;
        }
        let fade = (1.0 - ripple.z / RIPPLE_SECONDS);
        let ring = sin(phase * 3.0) * exp(-phase * phase);
        slope += away / max(far, 0.02) * ring * ripple.w * fade * fade * min(ripple.z * 5.0, 1.0) * min(far * 6.0, 1.0) * 0.45;
    }
    // A slow swell across the whole sheet.
    slope += 0.10 * scene.light.z * vec2f(
        sin(at.x * 3.1 + at.y * 1.7 + scene.time * 0.23),
        cos(at.y * 3.7 - at.x * 1.3 + scene.time * 0.19),
    );
    let lean = dot(slope, scene.light.xy);

    // Shapes are printed one over another, a little rough at the edge and thin
    // where the paper is coarse. The paper bends, so they bend with it.
    var colour = scene.paper.rgb;
    let on_sheet = at + slope * 0.004;
    let blot = (fine.g - 0.5) * 0.004 + (fine.r - 0.5) * 0.003;
    let dark = dot(scene.paper.rgb, vec3f(0.33)) < 0.45;
    for (var i = 0u; i < 3u; i++) {
        let shape = scene.shapes[i];
        let edge = length(on_sheet - shape.xy) - shape.z + blot;
        let inside = 1.0 - smoothstep(-0.0015, 0.0015, edge);
        let speckle = 0.86 + 0.28 * smoothstep(0.35, 0.65, fine.r) - 0.14;
        let cover = inside * shape.w * speckle;
        // Ink darkens light paper. On dark paper it is opaque.
        let printed = select(colour * mix(scene.inks[i].rgb, vec3f(1.0), 0.06) * 1.06, scene.inks[i].rgb, dark);
        colour = mix(colour, printed, cover);
    }

    // Light.
    let grain = (fine.r - 0.5) * 0.055 + (fine.g - 0.5) * 0.045;
    let pool = 1.0 - 0.11 * smoothstep(0.25, 1.15, length(at - scene.light.xy * vec2f(0.35, -0.2)));
    colour *= pool * (1.0 + 0.085 * lean + grain);
    // Too little for the eye to see, but it hides steps in the shading.
    colour += (fine.r - 0.5) / 255.0;
    return vec4f(colour, 1.0);
}
