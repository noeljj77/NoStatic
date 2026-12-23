//! Arranging words on the screen. Pure arithmetic, so it can be tested.
//!
//! Everything here is in font sizes or pixels, whichever the caller uses.

use std::ops::Range;

use crate::lyrics::words::{cut_cost, right_to_left};
use crate::render::fonts::Shape;

/// The gap between words, in font sizes.
pub const SPACE: f32 = 0.26;

/// The width of words side by side, at font size 1.
pub fn width(shapes: &[Shape]) -> f32 {
    let words: f32 = shapes.iter().map(|shape| shape.advance).sum();
    words + SPACE * shapes.len().saturating_sub(1) as f32
}

/// Breaks words into exactly `rows` rows of about the same width, at natural
/// places. There must be at least as many words as rows.
pub fn balanced(words: &[&str], shapes: &[Shape], rows: usize) -> Vec<Range<usize>> {
    let count = words.len();
    let rows = rows.clamp(1, count.max(1));
    let ideal = width(shapes) / rows as f32;
    // best[r][n]: the cheapest way to put the first n words in r rows.
    let mut best = vec![vec![(f32::INFINITY, 0usize); count + 1]; rows + 1];
    best[0][0].0 = 0.0;
    for row in 1..=rows {
        for end in row..=count {
            for start in row - 1..end {
                let uneven = width(&shapes[start..end]) / ideal.max(0.001) - 1.0;
                let cost = best[row - 1][start].0 + uneven * uneven + 0.04 * cut_cost(words, end);
                if cost < best[row][end].0 {
                    best[row][end] = (cost, start);
                }
            }
        }
    }
    let mut ranges = Vec::with_capacity(rows);
    let mut end = count;
    for row in (1..=rows).rev() {
        let start = best[row][end].1;
        ranges.push(start..end);
        end = start;
    }
    ranges.reverse();
    ranges
}

/// Where each word of a row starts, from the left edge, at font size 1. Words
/// go in reading order, and a phrase in the other direction keeps its own.
pub fn row(words: &[&str], shapes: &[Shape], line_is_rtl: bool) -> Vec<f32> {
    // Words without a direction, like numbers, go along with the one before.
    let mut last = line_is_rtl;
    let directions: Vec<bool> = words
        .iter()
        .map(|word| {
            last = right_to_left(word).unwrap_or(last);
            last
        })
        .collect();
    // From left to right.
    let mut order: Vec<usize> = Vec::with_capacity(words.len());
    for run in directions.chunk_by(|a, b| a == b) {
        let from = order.len();
        let run = from..from + run.len();
        if directions[from] == line_is_rtl {
            order.extend(run);
        } else {
            order.extend(run.rev());
        }
    }
    if line_is_rtl {
        order.reverse();
    }
    let mut places = vec![0.0; words.len()];
    let mut x = 0.0;
    for index in order {
        places[index] = x;
        x += shapes[index].advance + SPACE;
    }
    places
}

/// Rows of different sizes that fill a box.
#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    pub rows: Vec<StackRow>,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StackRow {
    pub words: Range<usize>,
    pub size: f32,
    pub width: f32,
    /// From the top of the stack.
    pub baseline: f32,
}

/// The gap between rows, as a share of the box's height.
const ROW_GAP: f32 = 0.045;
/// No row is this many times bigger than another.
const MOST_CONTRAST: f32 = 2.6;

/// Fills a box with words, each row as wide as it can be. Tries every way of
/// breaking them and keeps the one that uses the box best.
pub fn stack(words: &[&str], shapes: &[Shape], space: [f32; 2]) -> Stack {
    let breaks = words.len().saturating_sub(1).min(12);
    let score = |stack: &Stack| {
        let ink: f32 = stack.rows.iter().map(|row| row.width * row.size).sum();
        let cuts: f32 = stack
            .rows
            .iter()
            .map(|row| cut_cost(words, row.words.end))
            .sum();
        ink / (space[0] * space[1]) - 0.07 * cuts
    };
    (0..1usize << breaks)
        .map(|cuts| {
            let mut rows = Vec::new();
            let mut start = 0;
            for end in 1..=words.len() {
                if end == words.len() || (end <= breaks && cuts >> (end - 1) & 1 == 1) {
                    rows.push(start..end);
                    start = end;
                }
            }
            fit(rows, shapes, space)
        })
        .max_by(|a, b| score(a).total_cmp(&score(b)))
        .expect("there is always at least one way")
}

fn fit(rows: Vec<Range<usize>>, shapes: &[Shape], space: [f32; 2]) -> Stack {
    let gap = space[1] * ROW_GAP;
    let wide: Vec<f32> = rows.iter().map(|row| width(&shapes[row.clone()])).collect();
    let mut sizes: Vec<f32> = wide.iter().map(|wide| space[0] / wide.max(0.01)).collect();
    let smallest = sizes.iter().copied().fold(f32::INFINITY, f32::min);
    for size in &mut sizes {
        *size = size.min(smallest * MOST_CONTRAST);
    }
    let edge = |row: &Range<usize>, of: fn(&Shape) -> f32| {
        shapes[row.clone()].iter().map(of).fold(0.0, f32::max)
    };
    let tall = |sizes: &[f32]| {
        let rows = rows.iter().zip(sizes);
        let ink = rows.map(|(row, size)| (edge(row, |s| -s.top) + edge(row, |s| s.bottom)) * size);
        ink.sum::<f32>()
    };
    let gaps = gap * rows.len().saturating_sub(1) as f32;
    let shrink = ((space[1] - gaps) / tall(&sizes).max(0.01)).min(1.0);
    let mut stack = Stack {
        rows: Vec::new(),
        width: 0.0,
        height: 0.0,
    };
    for ((words, size), wide) in rows.iter().zip(sizes).zip(wide) {
        let size = size * shrink;
        if stack.height > 0.0 {
            stack.height += gap;
        }
        let baseline = stack.height + edge(words, |s| -s.top) * size;
        stack.height = baseline + edge(words, |s| s.bottom) * size;
        stack.width = stack.width.max(wide * size);
        stack.rows.push(StackRow {
            words: words.clone(),
            size,
            width: wide * size,
            baseline,
        });
    }
    stack
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shapes(words: &[&str]) -> Vec<Shape> {
        let shape = |word: &&str| Shape {
            advance: 0.5 * word.chars().count() as f32,
            top: -0.7,
            bottom: 0.2,
        };
        words.iter().map(shape).collect()
    }

    #[test]
    fn balances_rows() {
        let words = ["we", "folded", "the", "evening", "into", "paper", "boats"];
        let rows = balanced(&words, &shapes(&words), 2);
        assert_eq!(rows, [0..4, 4..7]);
        assert_eq!(balanced(&words, &shapes(&words), 1).len(), 1);
        let one = balanced(&words[..1], &shapes(&words[..1]), 3);
        assert_eq!(one.len(), 1);
    }

    #[test]
    fn puts_arabic_from_right_to_left() {
        let words = ["تحت", "المطر", "أغنية"];
        let places = row(&words, &shapes(&words), true);
        assert!(places[0] > places[1] && places[1] > places[2]);
        assert_eq!(places[2], 0.0);
    }

    #[test]
    fn keeps_english_readable_inside_arabic() {
        let words = ["المطر", "paper", "boats", "أغنية"];
        let places = row(&words, &shapes(&words), true);
        assert!(places[0] > places[2] && places[2] > places[1] && places[1] > places[3]);
        let words = ["rain", "تحت", "المطر", "again"];
        let places = row(&words, &shapes(&words), false);
        assert!(places[0] < places[2] && places[2] < places[1] && places[1] < places[3]);
    }

    #[test]
    fn a_stack_never_leaves_its_box() {
        let lines: [&[&str]; 6] = [
            &["rain"],
            &["a"],
            &["incomprehensibilities"],
            &["let", "it", "rain"],
            &["one", "remembers", "everything", "in", "the", "evening"],
            &[
                "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o",
            ],
        ];
        for words in lines {
            for space in [[1600.0, 700.0], [500.0, 900.0], [300.0, 60.0]] {
                let stack = stack(words, &shapes(words), space);
                assert!(stack.width <= space[0] + 0.5, "{words:?} {space:?}");
                assert!(stack.height <= space[1] + 0.5, "{words:?} {space:?}");
                let covered: usize = stack.rows.iter().map(|row| row.words.len()).sum();
                assert_eq!(covered, words.len());
                let sizes = stack.rows.iter().map(|row| row.size);
                let biggest = sizes.clone().fold(0.0, f32::max);
                assert!(biggest <= sizes.fold(f32::INFINITY, f32::min) * MOST_CONTRAST + 0.1);
            }
        }
    }
}
