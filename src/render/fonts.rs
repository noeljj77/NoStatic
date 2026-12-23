//! Choosing fonts, measuring words and turning them into pixels.
//!
//! Only fonts that come with Windows are needed. Nicer ones that some PCs have
//! are used when they are there.

use std::collections::{HashMap, HashSet};

use cosmic_text::{
    Align, Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight,
};

const LINE_HEIGHT: f32 = 1.35;
/// The size words are measured at. Everything else is scaled from it.
const MEASURE_AT: f32 = 100.0;

/// What a piece of text is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    /// Small messages.
    Plain,
    /// Calm and bookish, for reading.
    Book,
    /// Written with a finger.
    Hand,
    /// Thin and wide open.
    Light,
    /// As heavy as possible, for filling the screen.
    Poster,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Script {
    Other,
    India,
    Arabic,
    Korean,
    Japanese,
}

fn script(text: &str) -> Script {
    let of = |c: char| match c {
        '\u{0900}'..='\u{0dff}' => Script::India,
        '\u{0600}'..='\u{08ff}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}' => {
            Script::Arabic
        }
        '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7a3}' => {
            Script::Korean
        }
        '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' => Script::Japanese,
        _ => Script::Other,
    };
    text.chars()
        .find(|c| c.is_alphabetic())
        .map_or(Script::Other, of)
}

/// The first of these that is installed is used.
fn wanted(face: Face, script: Script) -> &'static [(&'static str, u16)] {
    match (face, script) {
        (Face::Light, Script::India) => &[("Nirmala UI", 400)],
        (Face::Light, Script::Korean) => &[("Malgun Gothic", 400)],
        (Face::Light, Script::Japanese) => &[("Yu Gothic", 400)],
        (Face::Light, _) => &[("Segoe UI", 300)],
        (_, Script::India) => &[("Nirmala UI", 700)],
        (_, Script::Korean) => &[("Malgun Gothic", 700)],
        (_, Script::Japanese) => &[("Yu Gothic", 700)],
        (Face::Plain, _) => &[("Segoe UI", 600)],
        (Face::Book | Face::Hand, Script::Arabic) => &[("Times New Roman", 700)],
        (Face::Hand, Script::Other) => &[("Segoe Print", 700), ("Georgia", 700)],
        (Face::Poster, Script::Arabic) => &[("Dubai", 700), ("Segoe UI", 700)],
        (Face::Book, Script::Other) => &[("Georgia", 700)],
        (Face::Poster, Script::Other) => &[("Segoe UI Black", 900), ("Arial Black", 900)],
    }
}

/// How big a word is, for each pixel of font size. The start of the baseline is
/// at zero, and down is positive.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    /// How far along the next word would start, without a space.
    pub advance: f32,
    /// The top and bottom of the ink.
    pub top: f32,
    pub bottom: f32,
}

/// A piece of text as a picture.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// How much ink is on each pixel.
    pub ink: Vec<u8>,
    /// Where the start of the first baseline is in the picture.
    pub origin: [f32; 2],
    /// The width of the first line.
    pub advance: f32,
}

pub struct Fonts {
    system: FontSystem,
    glyphs: SwashCache,
    installed: HashSet<String>,
    shapes: HashMap<(Face, String), Shape>,
}

impl Default for Fonts {
    fn default() -> Self {
        let mut system = FontSystem::new();
        let faces = system.db_mut().faces();
        // "Segoe UI Black" is a heavier "Segoe UI" to the font list.
        let names = |face: &cosmic_text::fontdb::FaceInfo| {
            let family = face.families.first().map(|(name, _)| name.clone());
            let heavy = face.weight.0 == 900;
            family.map(|name| if heavy { format!("{name} Black") } else { name })
        };
        Self {
            installed: faces.filter_map(names).collect(),
            system,
            glyphs: SwashCache::new(),
            shapes: HashMap::new(),
        }
    }
}

impl Fonts {
    fn lay_out(&mut self, text: &str, face: Face, size: f32, wrap: Option<f32>) -> Buffer {
        let options = wanted(face, script(text));
        let best = options
            .iter()
            .find(|(name, _)| self.installed.contains(*name));
        let (name, weight) = *best.unwrap_or(&options[0]);
        let family = name.strip_suffix(" Black").unwrap_or(name);
        let mut buffer = Buffer::new(&mut self.system, Metrics::new(size, size * LINE_HEIGHT));
        buffer.set_size(wrap, None);
        let attributes = Attrs::new()
            .family(Family::Name(family))
            .weight(Weight(weight));
        let align = wrap.map(|_| Align::Center);
        buffer.set_text(text, &attributes, Shaping::Advanced, align);
        buffer.shape_until_scroll(&mut self.system, false);
        buffer
    }

    /// Measures a word.
    pub fn measure(&mut self, text: &str, face: Face) -> Shape {
        if let Some(shape) = self.shapes.get(&(face, text.to_string())) {
            return *shape;
        }
        let buffer = self.lay_out(text, face, MEASURE_AT, None);
        let mut shape = Shape::default();
        for run in buffer.layout_runs().take(1) {
            shape.advance = run.line_w / MEASURE_AT;
            for glyph in run.glyphs {
                let key = glyph.physical((0.0, 0.0), 1.0);
                let image = self.glyphs.get_image(&mut self.system, key.cache_key);
                let Some(image) = image else { continue };
                let top = (key.y - image.placement.top) as f32 / MEASURE_AT;
                let bottom = top + image.placement.height as f32 / MEASURE_AT;
                shape.top = shape.top.min(top);
                shape.bottom = shape.bottom.max(bottom);
            }
        }
        self.glyphs.image_cache.clear();
        // Lyrics keep bringing new words, so don't remember them for ever.
        if self.shapes.len() > 4_096 {
            self.shapes.clear();
        }
        self.shapes.insert((face, text.to_string()), shape);
        shape
    }

    /// Draws text no larger than `limit` pixels each way. With `wrap` it is
    /// broken into centred lines of that width. `None` if there is nothing to see.
    pub fn draw(
        &mut self,
        text: &str,
        face: Face,
        size: f32,
        wrap: Option<f32>,
        limit: usize,
    ) -> Option<Picture> {
        let buffer = self.lay_out(text, face, size, wrap);
        // Marks and halos reach outside the line, so leave room all round.
        let margin = (size * 0.4).ceil();
        let mut advance = 0.0f32;
        let mut baseline = 0.0f32;
        let mut end = 0.0f32;
        for (index, run) in buffer.layout_runs().enumerate() {
            if index == 0 {
                (advance, baseline) = (run.line_w, run.line_y);
            }
            end = end.max(run.line_top + run.line_height);
        }
        let width = (wrap.unwrap_or(advance).ceil() + 2.0 * margin) as usize;
        let height = (end.ceil() + 2.0 * margin) as usize;
        let (width, height) = (width.min(limit), height.min(limit));
        let mut ink = vec![0u8; width * height];
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                let glyph = glyph.physical((margin, margin + run.line_y), 1.0);
                let image = self.glyphs.get_image(&mut self.system, glyph.cache_key);
                let Some(image) = image else { continue };
                let left = glyph.x + image.placement.left;
                let top = glyph.y - image.placement.top;
                let across = image.placement.width as usize;
                let step = match image.content {
                    SwashContent::Mask => 1,
                    SwashContent::Color | SwashContent::SubpixelMask => 4,
                };
                for (i, pixel) in image.data.chunks_exact(step).enumerate() {
                    let x = left + (i % across) as i32;
                    let y = top + (i / across) as i32;
                    if (0..width as i32).contains(&x) && (0..height as i32).contains(&y) {
                        let slot = &mut ink[y as usize * width + x as usize];
                        *slot = slot.saturating_add(darkness(pixel));
                    }
                }
            }
        }
        // Large glyphs add up, and each word is only drawn once.
        self.glyphs.image_cache.clear();
        ink.iter().any(|pixel| *pixel > 0).then_some(Picture {
            width,
            height,
            ink,
            origin: [margin, margin + baseline],
            advance,
        })
    }
}

/// How much ink a pixel needs. Emoji are printed in one colour like the rest,
/// with their dark parts darkest, so they keep their drawing.
fn darkness(pixel: &[u8]) -> u8 {
    let [r, g, b, a] = *pixel else {
        return pixel[0];
    };
    let light = (r as u32 * 2 + g as u32 * 5 + b as u32) / 8;
    (a as u32 * (320 - light) / 320) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: [&str; 8] = [
        "river",
        "പെയ്യുമ്പോൾ",
        "மழையின்",
        "बारिश",
        "المطر",
        "노래가",
        "歌になる",
        "🌧️",
    ];

    #[test]
    fn every_language_has_letters_and_not_empty_boxes() {
        let mut fonts = Fonts::default();
        for face in [
            Face::Plain,
            Face::Book,
            Face::Hand,
            Face::Light,
            Face::Poster,
        ] {
            for word in WORDS {
                let buffer = fonts.lay_out(word, face, 50.0, None);
                let mut glyphs = buffer.layout_runs().flat_map(|run| run.glyphs);
                assert!(glyphs.all(|glyph| glyph.glyph_id != 0), "{word} {face:?}");
            }
        }
    }

    #[test]
    fn a_picture_matches_its_measurements() {
        let mut fonts = Fonts::default();
        for word in WORDS {
            let shape = fonts.measure(word, Face::Poster);
            let picture = fonts.draw(word, Face::Poster, 200.0, None, 4_096).unwrap();
            assert!(
                (picture.advance / 200.0 - shape.advance).abs() < 0.05,
                "{word}"
            );
            let rows = picture.ink.chunks(picture.width);
            let inked = |row: &[u8]| row.iter().any(|pixel| *pixel > 0);
            let first = rows.clone().position(inked).unwrap() as f32;
            let last = rows.clone().rposition(inked).unwrap() as f32;
            let top = picture.origin[1] + shape.top * 200.0;
            let bottom = picture.origin[1] + shape.bottom * 200.0;
            assert!((first - top).abs() < 6.0, "{word}: {first} {top}");
            assert!((last - bottom).abs() < 6.0, "{word}: {last} {bottom}");
            // Nothing is cut off at the edge of the picture.
            assert!(
                first > 0.0 && (last as usize) < picture.height - 1,
                "{word}"
            );
        }
    }
}
