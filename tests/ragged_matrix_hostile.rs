//! A ragged heatmap or surface matrix must cost memory and time in proportion
//! to the cells it holds (Claude Security finding 01HrpsDX). Both renderers
//! took the column count from the first row: the heatmap reserved
//! rows x first-row length for five vectors, and the surface reserved and
//! looped over (rows - 1) x (first-row length - 1) faces. One long first row
//! over many empty rows then reserved gigabytes from a few hundred kilobytes of
//! data.

mod hostile;

use hostile::{bounded, render};
use kuva::plot::{Heatmap, Surface3DPlot};
use kuva::render::plots::Plot;

/// One row of `n` values, then `n` empty rows. The old reservations were
/// about n^2 entries: 16 GB for the heatmap and over 30 GB for the surface at
/// this size, far over the test allocator's 2 GB cap.
fn long_first_row(n: usize) -> Vec<Vec<f64>> {
    let mut rows = vec![(0..n).map(|i| (i % 17) as f64).collect::<Vec<f64>>()];
    rows.extend(std::iter::repeat_n(Vec::new(), n));
    rows
}

#[test]
fn heatmap_with_a_long_first_row_over_empty_rows_renders() {
    bounded(8 << 20, || {
        let svg = render(Plot::Heatmap(
            Heatmap::new().with_data(long_first_row(20_000)),
        ));
        assert!(svg.contains("<svg"));
    });
}

#[test]
fn surface_with_a_long_first_row_over_empty_rows_renders() {
    bounded(8 << 20, || {
        let mut rows = long_first_row(20_000);
        // A second full row gives one strip of real faces to draw.
        rows[1] = rows[0].clone();
        let svg = render(Plot::Surface3D(Surface3DPlot::new(rows)));
        assert!(svg.contains("<svg"));
        assert!(
            svg.matches("<path").count() > 1_000,
            "the real faces are drawn"
        );
    });
}
