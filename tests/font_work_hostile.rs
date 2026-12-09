//! Fonts that are small but make outlining or name decoding take forever
//! (Claude Security findings 018AZmvj, 013Nc8U7 and 01WEaUST).
#![cfg(all(feature = "custom_fonts", feature = "png", feature = "pdf"))]

#[path = "../src/render/text_metrics/test_font.rs"]
mod font_builder;
mod hostile;

use font_builder::{cmap, collection, font_spec, format12, Spec};
use kuva::backend::pdf::PdfBackend;
use kuva::backend::raster::RasterBackend;
use kuva::backend::svg::SvgBackend;
use kuva::fonts::{self, FontError, MAX_NAME_RECORDS};
use kuva::plot::BarPlot;
use kuva::render::render::render_multiple;
use kuva::render::{layout::Layout, plots::Plot};

/// Printable ASCII (so 'H' and 'x' too) maps to `glyph`.
fn ascii_to(glyph: u32) -> Vec<u8> {
    let groups: Vec<(u32, u32, u32)> = (0x20..=0x7E).map(|c| (c, c, glyph)).collect();
    cmap(1, format12(&groups))
}

/// A font whose glyph 31 is built from four copies of glyph 30, which is
/// built from four of glyph 29, and so on down to the square glyph 1: 4^30
/// outlines. ttf-parser allows 32 levels and doesn't count the total, so
/// outlining it never finishes.
fn exponential_font(family: &str) -> Vec<u8> {
    let composites: Vec<Vec<u16>> = (1..=30).map(|prev| vec![prev; 4]).collect();
    font_spec(
        family,
        ascii_to(31),
        &Spec {
            advances: vec![600; 32],
            square: Some(700),
            composites,
            ..Spec::default()
        },
    )
}

#[test]
fn an_exponential_composite_glyph_does_not_hang_any_backend() {
    let family = "Kuva Exponential";
    fonts::register_font_bytes(exponential_font(family)).unwrap();
    let pdf_ok = hostile::bounded(64 << 20, move || {
        let plots = vec![Plot::Bar(
            BarPlot::new().with_bar("Hx", 3.0).with_bar("xH", 5.0),
        )];
        let layout = Layout::auto_from_plots(&plots)
            .with_title("Hxxx")
            .with_font_family(family);
        // Layout measured the cap and x heights by outlining 'H' and 'x'.
        let scene = render_multiple(plots, layout);
        let svg = SvgBackend::new().render_scene(&scene);
        assert!(svg.contains("Hxxx"));
        // fontdue outlines every glyph of a font when it loads it.
        let png = RasterBackend::new().render_scene(&scene).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        PdfBackend::new()
            .render_scene(&scene)
            .unwrap()
            .starts_with(b"%PDF")
    });
    assert!(pdf_ok);
}

/// A face with `records` family-name records, all pointing at one string.
fn many_names(family: &str, records: u16) -> Vec<u8> {
    font_spec(
        family,
        ascii_to(1),
        &Spec {
            extra_family_records: records - 1,
            ..Spec::default()
        },
    )
}

#[test]
fn a_collection_over_the_name_record_budget_is_refused() {
    // 5,000 family records per face. kuva and fontdb decode them once per
    // face, so 13 faces are within the limit and 14 are over it.
    const { assert!(13 * 5_000 <= MAX_NAME_RECORDS && 14 * 5_000 > MAX_NAME_RECORDS) };
    let thirteen = hostile::bounded(64 << 20, || {
        fonts::register_font_bytes(collection(&vec![many_names("Kuva Names Ok", 5_000); 13]))
    });
    assert_eq!(thirteen.unwrap().len(), 13);
    let fourteen = hostile::bounded(64 << 20, || {
        fonts::register_font_bytes(collection(&vec![many_names("Kuva Names Over", 5_000); 14]))
    });
    match fourteen {
        Err(FontError::Parse { reason, .. }) => {
            assert!(reason.contains("more than 65536"), "{reason}")
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn name_records_over_the_byte_budget_are_refused() {
    // 400-byte family names in 5,000 records: 2 MB a face. Two faces are
    // within the 4 MiB limit, three are over it (with only 15,000 records).
    let family: String = "N".repeat(200);
    let face = many_names(&family, 5_000);
    let two = fonts::register_font_bytes(collection(&[face.clone(), face.clone()]));
    assert_eq!(two.unwrap().len(), 2);
    match fonts::register_font_bytes(collection(&[face.clone(), face.clone(), face])) {
        Err(FontError::Parse { reason, .. }) => {
            assert!(reason.contains("more than 4194304 bytes"), "{reason}")
        }
        other => panic!("{other:?}"),
    }
}
