//! Fonts that got past the composite glyph check because it read the font
//! differently from ttf-parser, or that made the check itself slow, and a
//! registered font path replaced by a FIFO (Claude Security findings
//! 01ASEDnm, 013aa5y4 and 015ayRrf). Each must render in every backend in
//! bounded time.
#![cfg(all(feature = "custom_fonts", feature = "png", feature = "pdf"))]

#[path = "../src/render/text_metrics/test_font.rs"]
mod font_builder;
mod hostile;

use font_builder::{
    cmap, collection, font_spec, format12, move_record_to_end, out_of_range_record,
    overlap_glyph_2, point_match_record, two_scale_record, xy_offset_record, Spec,
};
use kuva::backend::pdf::PdfBackend;
use kuva::backend::raster::RasterBackend;
use kuva::backend::svg::SvgBackend;
use kuva::fonts;
use kuva::plot::BarPlot;
use kuva::render::render::render_multiple;
use kuva::render::{layout::Layout, plots::Plot};

/// Printable ASCII maps to `glyph` (one group per code: a format 12 group
/// gives consecutive codes consecutive glyphs).
fn ascii_to(glyph: u32) -> Vec<u8> {
    let groups: Vec<(u32, u32, u32)> = (0x20..=0x7E).map(|c| (c, c, glyph)).collect();
    cmap(1, format12(&groups))
}

/// Glyph 31 is four copies of glyph 30, and so on down to the square glyph
/// 1: 4^30 outlines when ttf-parser reads the records from `record`.
fn nested_font(family: &str, record: fn(u16, bool) -> Vec<u8>) -> Vec<u8> {
    font_spec(
        family,
        ascii_to(31),
        &Spec {
            advances: vec![600; 32],
            square: Some(700),
            composites: (1..=30).map(|prev| vec![prev; 4]).collect(),
            component_record: record,
            ..Spec::default()
        },
    )
}

/// Register `font` and render text in `family` to SVG, PNG and PDF, each
/// within the hostile harness's time limit.
fn renders_everywhere(family: &'static str, font: Vec<u8>) {
    fonts::register_font_bytes(font).unwrap();
    let ok = hostile::bounded(64 << 20, move || {
        let plots = vec![Plot::Bar(BarPlot::new().with_bar("Hx", 3.0))];
        let layout = Layout::auto_from_plots(&plots)
            .with_title("Hxxx")
            .with_font_family(family);
        let scene = render_multiple(plots, layout);
        let svg = SvgBackend::new().render_scene(&scene);
        let png = RasterBackend::new().render_scene(&scene).unwrap();
        let pdf = PdfBackend::new().render_scene(&scene).unwrap();
        svg.contains("Hxxx") && png.starts_with(b"\x89PNG") && pdf.starts_with(b"%PDF")
    });
    assert!(ok, "{family}");
}

/// The `glyf` record moved to the end of the directory: the check's binary
/// search no longer finds it, but ttf-parser's `Face::parse` does.
#[test]
fn an_unsorted_table_directory_does_not_hide_glyphs() {
    let font = nested_font("Kuva Guard Unsorted", xy_offset_record);
    renders_everywhere("Kuva Guard Unsorted", move_record_to_end(&font, b"glyf"));
}

/// ARGS_ARE_XY_VALUES clear: ttf-parser reads no argument bytes.
#[test]
fn records_without_xy_arguments_are_counted_as_ttf_parser_reads_them() {
    renders_everywhere(
        "Kuva Guard Point",
        nested_font("Kuva Guard Point", point_match_record),
    );
}

/// Two transform flags: ttf-parser reads the larger transform.
#[test]
fn records_with_two_transform_flags_are_counted_as_ttf_parser_reads_them() {
    renders_everywhere(
        "Kuva Guard Scales",
        nested_font("Kuva Guard Scales", two_scale_record),
    );
}

/// A collection of 16 faces, each with 65,535 glyphs, every even one
/// pointing at the same 20,000 component records. The old check read 6.5e8
/// records per face, and PDF output checks every registered face.
#[test]
fn overlapping_glyph_ranges_are_checked_quickly() {
    let families: Vec<String> = (0..16)
        .map(|i| format!("Kuva Guard Overlap {i:02}"))
        .collect();
    let faces: Vec<Vec<u8>> = families
        .iter()
        .map(|family| {
            let font = font_spec(
                family,
                ascii_to(1),
                &Spec {
                    advances: vec![600; 65_535],
                    square: Some(700),
                    composites: vec![vec![0; 20_000]],
                    component_record: out_of_range_record,
                    ..Spec::default()
                },
            );
            overlap_glyph_2(&font)
        })
        .collect();
    renders_everywhere("Kuva Guard Overlap 00", collection(&faces));
}

/// A FIFO with no writer renamed over a registered font: the first use, here
/// a PDF render, which reads every registered file, must not wait on it.
#[cfg(unix)]
#[test]
fn a_registered_font_replaced_by_a_fifo_does_not_block_pdf_output() {
    use std::os::unix::ffi::OsStrExt;
    let dir = std::env::temp_dir();
    let path = dir.join(format!("kuva-guard-fifo-{}.ttf", std::process::id()));
    let fifo = dir.join(format!("kuva-guard-fifo-new-{}.ttf", std::process::id()));
    std::fs::write(
        &path,
        font_spec("Kuva Guard Fifo", ascii_to(1), &Spec::default()),
    )
    .unwrap();
    fonts::register_font_file(&path).unwrap();
    std::fs::remove_file(&fifo).ok();
    let c = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    std::fs::rename(&fifo, &path).unwrap();
    let ok = hostile::bounded(64 << 20, || {
        let plots = vec![Plot::Bar(BarPlot::new().with_bar("Hx", 3.0))];
        let layout = Layout::auto_from_plots(&plots);
        let scene = render_multiple(plots, layout);
        PdfBackend::new()
            .render_scene(&scene)
            .unwrap()
            .starts_with(b"%PDF")
    });
    std::fs::remove_file(&path).ok();
    assert!(ok);
}
