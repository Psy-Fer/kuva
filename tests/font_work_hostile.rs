//! Fonts that are small but make outlining, loading or name decoding take
//! forever (Claude Security findings 018AZmvj, 013Nc8U7, 01WEaUST and
//! 01Tpht7j).
#![cfg(all(feature = "custom_fonts", feature = "png", feature = "pdf"))]

#[path = "../src/render/text_metrics/test_font.rs"]
mod font_builder;
mod hostile;

use font_builder::{
    cmap, collection, font_spec, format12, kern_table, kern_zero_length, overlap_glyph, Spec,
};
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

/// Register `bytes` (family `family`), then render a chart in that family to
/// SVG, PNG and PDF on a bounded thread. The PNG backend loads the whole face
/// with fontdue; the PDF backend outlines the glyphs it draws.
fn renders_in_every_backend(family: &'static str, bytes: Vec<u8>) {
    fonts::register_font_bytes(bytes).unwrap();
    let pdf_ok = hostile::bounded(64 << 20, move || {
        let plots = vec![Plot::Bar(BarPlot::new().with_bar("Hx", 3.0))];
        let layout = Layout::auto_from_plots(&plots)
            .with_title("Hxxx")
            .with_font_family(family);
        let scene = render_multiple(plots, layout);
        assert!(SvgBackend::new().render_scene(&scene).contains("Hxxx"));
        let png = RasterBackend::new().render_scene(&scene).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        PdfBackend::new()
            .render_scene(&scene)
            .unwrap()
            .starts_with(b"%PDF")
    });
    assert!(pdf_ok);
}

/// Finding 01Tpht7j: the glyph check counted 1,001 outlines for a composite
/// of 1,000 copies of a 65,535-point glyph, which is 65 million points:
/// gigabytes once fontdue has outlined it.
#[test]
fn a_composite_of_a_huge_simple_glyph_does_not_exhaust_memory() {
    let family = "Kuva Huge Composite";
    let bytes = font_spec(
        family,
        ascii_to(2),
        &Spec {
            advances: vec![600; 3],
            square: Some(700),
            square_points: u16::MAX,
            composites: vec![vec![1; 1_000]],
            ..Spec::default()
        },
    );
    renders_in_every_backend(family, bytes);
}

/// Finding 01Tpht7j: `loca` points 1,000 glyph ids at one 65,535-point glyph
/// and the cmap maps a code to each, so fontdue outlines it 1,000 times.
#[test]
fn glyph_ids_sharing_a_huge_glyph_do_not_exhaust_memory() {
    let family = "Kuva Huge Aliases";
    let font = font_spec(
        family,
        cmap(1, format12(&[(0x20, 0x20 + 1_999, 1)])),
        &Spec {
            advances: vec![600; 2_001],
            square: Some(700),
            square_points: u16::MAX,
            ..Spec::default()
        },
    );
    renders_in_every_backend(family, overlap_glyph(&font, 1));
}

/// fontdue reads `kern` when it loads a face, though kuva doesn't kern. A
/// format 3 subtable for 65,535 glyphs makes it build a value for each of
/// 4.3 billion glyph pairs.
#[test]
fn a_kern_table_for_every_glyph_pair_does_not_hang_png() {
    let family = "Kuva Kern Pairs";
    let bytes = font_spec(
        family,
        ascii_to(1),
        &Spec {
            extra_tables: vec![(*b"kern", kern_table(3, u16::MAX))],
            ..Spec::default()
        },
    );
    renders_in_every_backend(family, bytes);
}

/// A version 1 `kern` table whose first subtable has length 0: fontdue reads
/// it again for each of the 4.3 billion subtables the header claims.
#[test]
fn a_kern_subtable_of_length_zero_does_not_hang_png() {
    let family = "Kuva Kern Loop";
    let bytes = font_spec(
        family,
        ascii_to(1),
        &Spec {
            extra_tables: vec![(*b"kern", kern_zero_length(u32::MAX))],
            ..Spec::default()
        },
    );
    renders_in_every_backend(family, bytes);
}
