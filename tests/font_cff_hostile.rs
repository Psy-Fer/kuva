//! CFF fonts whose charstrings make outlining exponential (Claude Security
//! finding 018AZmvj). PNG output loads every glyph with fontdue (ttf-parser),
//! and PDF output outlines glyphs with skrifa and walks their charstrings
//! again in krilla's subsetter. Each must render in bounded time.
#![cfg(all(feature = "custom_fonts", feature = "png", feature = "pdf"))]

#[path = "../src/render/text_metrics/test_font.rs"]
mod font_builder;
mod hostile;

use font_builder::{cff_font, cs_call, cs_int, cs_square};
use kuva::backend::pdf::PdfBackend;
use kuva::backend::raster::RasterBackend;
use kuva::backend::svg::SvgBackend;
use kuva::fonts;
use kuva::plot::BarPlot;
use kuva::render::render::render_multiple;
use kuva::render::{layout::Layout, plots::Plot};

/// Ten levels of subroutines, each calling the next `fan_out` times (`op`
/// 29 for global, 10 for local); subroutine 0 draws a square.
fn nested_subrs(fan_out: usize, op: u8) -> Vec<Vec<u8>> {
    let mut subrs = vec![{
        let mut s = cs_square(300);
        s.pop();
        s.push(11);
        s
    }];
    for level in 1..=9 {
        let mut s = Vec::new();
        for _ in 0..fan_out {
            s.extend(cs_call(level - 1, 10, op));
        }
        s.push(11);
        subrs.push(s);
    }
    subrs
}

/// A glyph that calls subroutine 9 and ends.
fn calling_9(op: u8) -> Vec<u8> {
    let mut g = cs_call(9, 10, op);
    g.push(14);
    g
}

/// Render text in `family` to SVG, PNG and PDF; returns the PNG.
fn render_all(family: &'static str) -> Vec<u8> {
    hostile::bounded(64 << 20, move || {
        let plots = vec![Plot::Bar(BarPlot::new().with_bar("Hx", 3.0))];
        let layout = Layout::auto_from_plots(&plots)
            .with_title("Hxxx")
            .with_font_family(family);
        let scene = render_multiple(plots, layout);
        assert!(SvgBackend::new().render_scene(&scene).contains("Hxxx"));
        let pdf = PdfBackend::new().render_scene(&scene).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        RasterBackend::new().render_scene(&scene).unwrap()
    })
}

/// 16 calls per level over ten levels: 16^9 squares per glyph, within
/// ttf-parser's and read-fonts' nesting limit of 10.
#[test]
fn exponential_global_subroutines_do_not_hang_any_backend() {
    let family = "Kuva Cff Gsubrs";
    let font = cff_font(
        family,
        &[vec![14], calling_9(29)],
        &nested_subrs(16, 29),
        &[],
    );
    fonts::register_font_bytes(font).unwrap();
    render_all(family);
}

#[test]
fn exponential_local_subroutines_do_not_hang_any_backend() {
    let family = "Kuva Cff Subrs";
    let font = cff_font(
        family,
        &[vec![14], calling_9(10)],
        &[],
        &nested_subrs(16, 10),
    );
    fonts::register_font_bytes(font).unwrap();
    render_all(family);
}

/// ttf-parser and read-fonts read the second hint mask as two bytes, which
/// cover the `callgsubr` after it. krilla's subsetter reads one byte, then
/// runs the `callgsubr` with the last implicit stem as the subroutine number,
/// and copies every call into the subset glyph.
#[test]
fn a_glyph_only_the_pdf_subsetter_reads_as_exponential_does_not_hang() {
    let family = "Kuva Cff Masks";
    let mut g = Vec::new();
    for i in 0..16 {
        g.extend(cs_int(10 + i));
    }
    g.push(1); // hstem: 8 stems
    g.extend([19, 0xFF]); // hintmask, one byte
    for _ in 0..15 {
        g.extend(cs_int(5));
    }
    g.extend(cs_int(9 - 107));
    g.extend([19, 0xFF, 29]); // hintmask: 16 stems
    g.extend(cs_square(400));
    let font = cff_font(family, &[vec![14], g], &nested_subrs(16, 29), &[]);
    fonts::register_font_bytes(font).unwrap();
    render_all(family);
}

/// An ordinary CFF font passes the check and is drawn: its PNG differs from
/// the same text in DejaVu Sans.
#[test]
fn an_ordinary_cff_font_is_drawn() {
    let family = "Kuva Cff Plain";
    let font = cff_font(
        family,
        &[vec![14], calling_9(29)],
        &nested_subrs(2, 29),
        &[],
    );
    fonts::register_font_bytes(font).unwrap();
    let png = render_all(family);
    let dejavu = hostile::bounded(64 << 20, || {
        let plots = vec![Plot::Bar(BarPlot::new().with_bar("Hx", 3.0))];
        let layout = Layout::auto_from_plots(&plots)
            .with_title("Hxxx")
            .with_font_family("DejaVu Sans");
        let scene = render_multiple(plots, layout);
        RasterBackend::new().render_scene(&scene).unwrap()
    });
    assert_ne!(png, dejavu);
}
