//! Makes a sheet of paper: grain, fibres, and faint creases that catch light.

pub const WIDTH: usize = 960;
pub const HEIGHT: usize = 540;

fn random(x: i32, y: i32, seed: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x8DA6_B343)
        ^ (y as u32).wrapping_mul(0xD816_3841)
        ^ seed.wrapping_mul(0xCB1A_B31F);
    n = (n ^ n >> 13).wrapping_mul(0x5BD1_E995);
    n = (n ^ n >> 15).wrapping_mul(0x5BD1_E995);
    (n ^ n >> 16) as f32 / u32::MAX as f32
}

/// The slope of a sheet that was crumpled and smoothed out again. It is made of
/// flat pieces, each tilted its own way.
fn crease(x: f32, y: f32, seed: u32) -> [f32; 2] {
    let (column, row) = (x.floor() as i32, y.floor() as i32);
    let mut near = [(f32::INFINITY, [0.0; 2]); 2];
    for j in row - 1..=row + 1 {
        for i in column - 1..=column + 1 {
            let dx = i as f32 + random(i, j, seed) - x;
            let dy = j as f32 + random(i, j, seed + 1) - y;
            let far = dx * dx + dy * dy;
            let tilt = [2, 3].map(|n| random(i, j, seed + n) * 2.0 - 1.0);
            if far < near[0].0 {
                near = [(far, tilt), near[0]];
            } else if far < near[1].0 {
                near[1] = (far, tilt);
            }
        }
    }
    // Folds are rounded, not perfectly sharp.
    let edge = near[1].0.sqrt() - near[0].0.sqrt();
    let share = 0.5 + 0.5 * (edge / 0.12).min(1.0);
    let [(_, a), (_, b)] = near;
    [0, 1].map(|i| a[i] * share + b[i] * (1.0 - share))
}

/// Four bytes for each pixel: grain, fibres, and the slope across and down.
pub fn make() -> Vec<u8> {
    let mut sheet = Vec::with_capacity(WIDTH * HEIGHT * 4);
    for y in 0..HEIGHT as i32 {
        for x in 0..WIDTH as i32 {
            let grain = (random(x, y, 7) + random(x, y, 8) + random(x, y, 9)) / 3.0;
            let (u, v) = (x as f32 / HEIGHT as f32, y as f32 / HEIGHT as f32);
            // Fibres run mostly along the sheet.
            let fibre = |across: f32, down: f32, seed| {
                let (a, b) = (u * across, v * down);
                let (i, j) = (a.floor(), b.floor());
                let (s, t) = (a - i, b - j);
                let at = |di: i32, dj: i32| random(i as i32 + di, j as i32 + dj, seed);
                let top = at(0, 0) + (at(1, 0) - at(0, 0)) * s;
                let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * s;
                top + (bottom - top) * t
            };
            let fibres = 0.5 * fibre(9.0, 220.0, 20) + 0.5 * fibre(60.0, 90.0, 21);
            let big = crease(u * 2.6, v * 2.6, 30);
            let small = crease(u * 7.0 + 3.7, v * 7.0, 40);
            let slope = [0, 1].map(|i| 0.7 * big[i] + 0.3 * small[i]);
            let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
            sheet.extend([grain, fibres, slope[0] * 0.5 + 0.5, slope[1] * 0.5 + 0.5].map(byte));
        }
    }
    sheet
}
