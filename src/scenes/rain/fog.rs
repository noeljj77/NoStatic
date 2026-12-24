//! Condensation: a picture of thousands of tiny beads, made once at the start.

use super::drops::Chance;

/// Pixels along each side. It repeats across the screen without a seam.
pub const SIDE: usize = 512;
const BEADS: usize = 15_000;

/// Four bytes for each pixel: how a bead leans up or down here, how thick it is,
/// how thick the fog is in large soft patches, and plain grain.
pub fn make() -> Vec<u8> {
    let mut chance = Chance::new(0xF06);
    let mut pixels = vec![[0.5f32, 0.0, 0.5, 0.5]; SIDE * SIDE];
    for _ in 0..BEADS {
        let [x, y] = [0; 2].map(|_: i32| chance.part() * SIDE as f32);
        let luck = chance.part();
        bead(&mut pixels, [x, y], 1.0 + 2.9 * luck * luck);
    }
    let patches = [3, 5, 11].map(|cells| patches(&mut chance, cells));
    for (index, pixel) in pixels.iter_mut().enumerate() {
        let [a, b, c] = [0, 1, 2].map(|i| patches[i][index]);
        pixel[2] = 0.5 * a + 0.32 * b + 0.18 * c;
        pixel[3] = chance.part();
    }
    let bytes = pixels.iter().flatten().map(|part| (part * 255.0) as u8);
    bytes.collect()
}

fn bead(pixels: &mut [[f32; 4]], [x, y]: [f32; 2], radius: f32) {
    let reach = radius.ceil() as i32 + 1;
    for down in -reach..=reach {
        for across in -reach..=reach {
            let [column, row] = [x as i32 + across, y as i32 + down];
            let away = [column as f32 + 0.5 - x, row as f32 + 0.5 - y];
            let far = (away[0] * away[0] + away[1] * away[1]).sqrt() / radius;
            let cover = ((1.0 - far) * radius).clamp(0.0, 1.0);
            let wrap = |place: i32| place.rem_euclid(SIDE as i32) as usize;
            let pixel = &mut pixels[wrap(row) * SIDE + wrap(column)];
            // The newest bead is on top.
            let lean = 0.5 + 0.5 * (0.45 * away[0] + 0.9 * away[1]) / radius;
            pixel[0] += (lean.clamp(0.0, 1.0) - pixel[0]) * cover;
            let height = (1.0 - far * far).max(0.0).sqrt();
            pixel[1] += (height - pixel[1]) * cover;
        }
    }
}

/// Soft random patches, this many across.
fn patches(chance: &mut Chance, cells: usize) -> Vec<f32> {
    let corners: Vec<f32> = (0..cells * cells).map(|_| chance.part()).collect();
    let corner = |x: usize, y: usize| corners[(y % cells) * cells + x % cells];
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let mut all = Vec::with_capacity(SIDE * SIDE);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let [at_x, at_y] = [x, y].map(|place| (place * cells) as f32 / SIDE as f32);
            let [left, top] = [at_x, at_y].map(|at| at as usize);
            let [across, down] = [smooth(at_x.fract()), smooth(at_y.fract())];
            let row = |y| corner(left, y) + (corner(left + 1, y) - corner(left, y)) * across;
            all.push(row(top) + (row(top + 1) - row(top)) * down);
        }
    }
    all
}
