//! The typefaces compiled into the program. System fonts are never consulted.
use ab_glyph::{Font, FontRef, GlyphId};
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/fonts.rs"));

pub struct Typeface {
    pub name: &'static str,
    pub license: &'static str,
    pub font: FontRef<'static>,
}

pub fn all() -> &'static [Typeface] {
    static FACES: OnceLock<Vec<Typeface>> = OnceLock::new();
    FACES.get_or_init(|| {
        FONT_FILES
            .iter()
            .map(|&(name, data, license)| Typeface {
                name,
                license,
                font: FontRef::try_from_slice(data)
                    .unwrap_or_else(|_| panic!("fonts/{name} is not a usable font")),
            })
            .collect()
    })
}

/// What a new document types with, and what stands in for a missing typeface.
pub fn default_index() -> usize {
    all().iter().position(|f| f.name == "Courier Prime").unwrap_or(0)
}

pub fn get(index: usize) -> &'static Typeface {
    all().get(index).unwrap_or(&all()[default_index()])
}

pub fn has_glyph(index: usize, ch: char) -> bool {
    get(index).font.glyph_id(ch) != GlyphId(0)
}
