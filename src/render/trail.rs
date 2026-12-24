//! Finds the edges of printed letters, in the order a pen would follow them.

/// How far light reaches from the edge, in font sizes. The same as in the shader.
pub const REACH: f32 = 0.06;
/// The most pixels that is, so large words don't take longer.
const FINEST: f32 = 6.0;

/// For each pixel, how near it is to an edge, then how far along that edge it
/// is, each from 0 to 255.
pub struct Trail {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Every edge as a closed loop of points. The ink is always on the same side.
fn loops(ink: &[u8], width: usize) -> Vec<Vec<[f32; 2]>> {
    let height = ink.len() / width;
    let solid = |x: isize, y: isize| {
        let inside = (0..width as isize).contains(&x) && (0..height as isize).contains(&y);
        inside && ink[y as usize * width + x as usize] >= 128
    };
    // Right, down, left and up. Going `way` from a corner there is ink on the
    // right hand and none on the left.
    const WAYS: [[isize; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];
    let edge = |[x, y]: [isize; 2], way: usize| {
        let (right, left) = match way {
            0 => ([x, y], [x, y - 1]),
            1 => ([x - 1, y], [x, y]),
            2 => ([x - 1, y - 1], [x - 1, y]),
            _ => ([x, y - 1], [x - 1, y - 1]),
        };
        solid(right[0], right[1]) && !solid(left[0], left[1])
    };
    // Every loop has an edge that goes right.
    let mut seen = vec![false; ink.len()];
    let mut loops = Vec::new();
    // Column by column, so that letters start at their left side.
    for x in 0..width {
        for y in 0..height {
            let start = [x as isize, y as isize];
            if seen[y * width + x] || !edge(start, 0) {
                continue;
            }
            let (mut at, mut way) = (start, 0);
            let mut points = Vec::new();
            loop {
                if way == 0 {
                    seen[at[1] as usize * width + at[0] as usize] = true;
                }
                points.push([at[0] as f32, at[1] as f32]);
                at = [at[0] + WAYS[way][0], at[1] + WAYS[way][1]];
                // Turn right if possible, or straight on, or left.
                let turns = [(way + 1) % 4, way, (way + 3) % 4];
                let Some(next) = turns.into_iter().find(|way| edge(at, *way)) else {
                    break;
                };
                way = next;
                if (at, way) == (start, 0) {
                    break;
                }
            }
            loops.push(points);
        }
    }
    loops
}

pub fn trace(ink: &[u8], width: usize, size: f32) -> Trail {
    let shrink = (size * REACH / FINEST).ceil().max(1.0);
    let reach = (size * REACH / shrink).max(1.0);
    let small = |side: usize| (side as f32 / shrink).ceil() as usize;
    let (wide, tall) = (small(width), small(ink.len() / width));
    let mut pixels = vec![0u8; wide * tall * 2];
    let stride = (shrink as usize).max(1);
    for points in loops(ink, width) {
        let count = points.len();
        for index in (0..count).step_by(stride) {
            // Between its neighbours, so slopes aren't stairs.
            let mut middle = [0.0f32; 2];
            for offset in 0..5 {
                let point = points[(index + count + offset - 2) % count];
                middle = [middle[0] + point[0] / 5.0, middle[1] + point[1] / 5.0];
            }
            let [x, y] = middle.map(|side| side / shrink);
            let along = (index as f32 / count as f32 * 255.0) as u8;
            let span = |at: f32, end: usize| {
                let first = (at - reach).floor().max(0.0) as usize;
                first..((at + reach).ceil().max(0.0) as usize).min(end)
            };
            for row in span(y, tall) {
                for column in span(x, wide) {
                    let away = (column as f32 + 0.5 - x).hypot(row as f32 + 0.5 - y);
                    let near = ((1.0 - away / reach).max(0.0) * 255.0) as u8;
                    let slot = (row * wide + column) * 2;
                    if near > pixels[slot] {
                        pixels[slot] = near;
                        pixels[slot + 1] = along;
                    }
                }
            }
        }
    }
    Trail {
        width: wide,
        height: tall,
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ring, 20 pixels wide with a hole of 8, in a picture 30 wide.
    fn ring() -> Vec<u8> {
        let inside = |x: i32, y: i32, half: i32| (x - 15).abs() < half && (y - 15).abs() < half;
        let pixel = |i: i32| inside(i % 30, i / 30, 10) && !inside(i % 30, i / 30, 4);
        (0..900).map(|i| pixel(i) as u8 * 255).collect()
    }

    #[test]
    fn follows_the_outside_and_the_hole() {
        let mut lengths: Vec<usize> = loops(&ring(), 30).iter().map(Vec::len).collect();
        lengths.sort();
        assert_eq!(lengths, [28, 76]);
        assert!(loops(&[0; 900], 30).is_empty());
    }

    #[test]
    fn the_trail_is_on_the_edge_and_goes_all_the_way_round() {
        let trail = trace(&ring(), 30, 50.0);
        assert_eq!((trail.width, trail.height), (30, 30));
        let near = |x: usize, y: usize| trail.pixels[(y * 30 + x) * 2];
        assert!(near(6, 15) > 150 && near(1, 15) == 0);
        let along: Vec<u8> = trail
            .pixels
            .chunks(2)
            .filter(|p| p[0] > 200)
            .map(|p| p[1])
            .collect();
        assert!(*along.iter().min().unwrap() < 10 && *along.iter().max().unwrap() > 240);
        // Large words get a smaller picture.
        assert!(trace(&ring(), 30, 400.0).width < 10);
    }

    #[test]
    fn corners_that_only_touch_still_end() {
        let checks: Vec<u8> = (0..64).map(|i| ((i % 8 + i / 8) % 2) as u8 * 255).collect();
        assert!(!loops(&checks, 8).is_empty());
    }
}
