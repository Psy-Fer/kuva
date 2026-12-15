//! A filled series whose values alternate low and high, drawn to PNG
//! (Claude Security finding 01SWkPEv). Every polygon edge then crosses most
//! rows, and the scanline fill stored every span of every row before painting:
//! about rows x points / 2 spans, gigabytes for a long series. Spans are now
//! painted as each row is found.
//!
//! One test per binary: the memory measurement counts every thread.
#![cfg(feature = "png")]

mod hostile;

use kuva::backend::raster::RasterBackend;
use kuva::plot::LinePlot;
use kuva::render::render::render_multiple;
use kuva::render::{layout::Layout, plots::Plot};

#[test]
fn an_alternating_filled_series_paints_without_storing_every_span() {
    let n = 100_000;
    let data: Vec<(f64, f64)> = (0..n)
        .map(|i| (i as f64, if i % 2 == 0 { 0.0 } else { 1.0 }))
        .collect();
    let plots = vec![Plot::Line(LinePlot::new().with_data(data).with_fill())];
    let layout = Layout::new((0.0, n as f64), (0.0, 1.0))
        .with_width(300.0)
        .with_height(200.0);
    let scene = render_multiple(plots, layout);
    let (extra, png) = hostile::bounded(8 << 20, move || {
        hostile::peak_extra_bytes(|| RasterBackend::new().with_scale(1.0).render_scene(&scene))
    });
    let png = png.unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    // Storing every span held about 180 MB here (measured); painting each row
    // as it is found holds about 30 MB, mostly the edge table, path and canvas.
    assert!(extra < 64 << 20, "the PNG render held {} MB", extra >> 20);
}
