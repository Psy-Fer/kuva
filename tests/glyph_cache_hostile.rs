//! The PNG glyph cache must stay within a fixed memory budget (Claude Security
//! finding 01L5tCfm). It kept one bitmap per distinct character and size, with
//! no total limit, so a label of thousands of distinct characters in a font
//! whose glyphs are near the 8 em size limit held one large bitmap for each,
//! even when every character used the same glyph.
//!
//! One test in this binary: `peak_extra_bytes` counts every thread.
#![cfg(all(feature = "custom_fonts", feature = "png"))]

#[path = "../src/render/text_metrics/test_font.rs"]
mod font_builder;
mod hostile;

use font_builder::{cmap, cmap_of, font_spec, format12, format13, Spec};
use kuva::backend::png::PngBackend;
use kuva::fonts;
use kuva::render::render::{Primitive, Scene, TextAnchor};

/// Distinct characters in the label.
const N: u32 = 4_000;
const FIRST: u32 = 0x4E00;

/// A 7.9 em square: at 12 px and the PNG backend's scale of 2 it is a
/// 190 x 190 px bitmap, about 36 KB.
fn spec(composites: usize) -> Spec {
    Spec {
        units_per_em: 1000,
        advances: vec![1000; 2 + composites],
        square: Some(7_900),
        composites: vec![vec![1]; composites],
        ..Spec::default()
    }
}

fn label_scene(family: &str) -> Scene {
    let mut scene = Scene::new(400.0, 300.0);
    scene.font_family = Some(family.to_string());
    let content: String = (FIRST..FIRST + N).filter_map(char::from_u32).collect();
    scene.add(Primitive::Text {
        x: 10.0,
        y: 150.0,
        content,
        size: 12,
        anchor: TextAnchor::Start,
        rotate: None,
        bold: false,
        color: None,
    });
    scene
}

fn peak_of_render(family: &'static str) -> usize {
    let (peak, png) = hostile::peak_extra_bytes(|| {
        hostile::bounded(64 << 20, move || {
            PngBackend::new().render_scene(&label_scene(family))
        })
    });
    assert!(png.unwrap().starts_with(b"\x89PNG"));
    peak
}

#[test]
fn glyph_bitmaps_stay_within_the_cache_budget() {
    // Every character maps to glyph 1 (one format-13 group). The old cache
    // stored its bitmap once per character: 4,000 x 36 KB, about 145 MB.
    fonts::register_font_bytes(font_spec(
        "Kuva One Glyph",
        cmap(1, format13(&[(FIRST, FIRST + N - 1, 1)])),
        &spec(0),
    ))
    .unwrap();
    let one = peak_of_render("Kuva One Glyph");
    assert!(one < 32 << 20, "one shared glyph: peak {one} bytes");

    // Every character has its own glyph, each a composite of glyph 1, so the
    // bitmaps really are distinct. The cache now empties itself at 64 MiB.
    fonts::register_font_bytes(font_spec(
        "Kuva Many Glyphs",
        cmap_of(&[format12(&[(FIRST, FIRST + N - 1, 2)])]),
        &spec(N as usize),
    ))
    .unwrap();
    let many = peak_of_render("Kuva Many Glyphs");
    assert!(many < 100 << 20, "distinct glyphs: peak {many} bytes");
}
