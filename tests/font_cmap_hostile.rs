//! Fonts whose cmap makes metric extraction enumerate far more codes than the
//! 65,536 BMP slots it fills. Measuring a face used to visit every codepoint
//! each Unicode subtable claims and collect them into one list: a single
//! format-12 group spanning all 2^32 codes, or thousands of encoding records
//! pointing at one full-BMP subtable, meant billions of steps or gigabytes.
#![cfg(feature = "custom_fonts")]

#[path = "../src/render/text_metrics/test_font.rs"]
mod font_builder;
mod hostile;

use font_builder::{cmap, cmap_overlapping, font, format12, format13, format2};

use kuva::fonts;
use kuva::plot::BarPlot;
use kuva::render::render::render_multiple;
use kuva::render::{layout::Layout, plots::Plot};

/// Register `bytes` and render a small bar chart in its family, which
/// measures the face, then draw it as a PNG. Finding 01KgN9BU: the PNG backend
/// handed the face to fontdue, which visits every code each cmap subtable
/// claims, so these fonts hung the PNG output after measuring had been fixed.
fn register_and_measure(family: &'static str, bytes: Vec<u8>) {
    hostile::bounded(64 << 20, move || {
        let infos = fonts::register_font_bytes(bytes).expect("register");
        assert_eq!(infos[0].family, family);
        let plots = vec![Plot::Bar(BarPlot::new().with_bar("label", 1.0))];
        let layout = Layout::auto_from_plots(&plots).with_font_family(family);
        let scene = render_multiple(plots, layout);
        assert!(!scene.elements.is_empty());
        #[cfg(feature = "png")]
        assert!(kuva::backend::png::PngBackend::new()
            .render_scene(&scene)
            .unwrap()
            .starts_with(b"\x89PNG"));
    });
}

#[test]
fn a_range_over_the_whole_code_space() {
    // All 2^32 codes map to glyph 1 (and past it, which is out of range).
    let bytes = font("Kuva Hostile Wide", cmap(1, format12(&[(0, u32::MAX, 1)])));
    register_and_measure("Kuva Hostile Wide", bytes);
}

#[test]
fn many_overlapping_full_bmp_groups() {
    let groups = vec![(0, 0xFFFF, 1); 20_000];
    let bytes = font("Kuva Hostile Groups", cmap(1, format12(&groups)));
    register_and_measure("Kuva Hostile Groups", bytes);
}

#[test]
fn many_records_for_one_subtable() {
    let bytes = font(
        "Kuva Hostile Records",
        cmap(20_000, format12(&[(0, 0xFFFF, 1)])),
    );
    register_and_measure("Kuva Hostile Records", bytes);
}

/// Finding 01Fg2kxZ: ttf-parser looks a code up in a format-13 subtable by
/// scanning every group, and `Face::glyph_index` (used for the ASCII mean and
/// the cap and x heights) tries every encoding record in turn. Here no group
/// covers a measured code, so each of those lookups walked 20,000 records of
/// 5,000 groups: about 10^10 steps. Format 13 is now left out of measuring and
/// every lookup goes through the capped subtable list.
#[test]
fn many_records_for_a_format13_subtable_with_many_groups() {
    let groups: Vec<(u32, u32, u32)> = (0..5_000u32)
        .map(|i| (0x10_0000 + 2 * i, 0x10_0000 + 2 * i, 1))
        .collect();
    let bytes = font("Kuva Hostile Format 13", cmap(20_000, format13(&groups)));
    register_and_measure("Kuva Hostile Format 13", bytes);
}

/// Finding 01KgN9BU: a format 2 subtable was counted as 65,792 codes without
/// reading its subheaders' entry counts. This one makes ttf-parser visit
/// 8,355,841 codes, through each of 63 records: about 5 x 10^8 lookups when
/// the PNG backend loaded the face.
#[test]
fn format2_entry_counts_over_the_spec() {
    let widest = format2(|h| 0xFFFF - (h << 8) + 1);
    let bytes = font("Kuva Hostile Format 2", cmap(63, widest));
    register_and_measure("Kuva Hostile Format 2", bytes);
}

/// Finding 01EELMLX: 60,000 encoding records at different offsets into one
/// run of 400,000 groups (4.8 MB). Each record's subtable was read to the
/// end of the table: about 2 x 10^10 group reads, with no limit.
#[test]
fn many_records_into_one_long_group_array() {
    let bytes = font("Kuva Hostile Overlap", cmap_overlapping(60_000, 400_000));
    register_and_measure("Kuva Hostile Overlap", bytes);
}
