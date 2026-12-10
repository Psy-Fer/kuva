//! Counts given to a plot (grid lines, spokes, contour levels, horizon bands,
//! histogram bins, waffle and 2D-histogram grid sizes) each drive a loop or an
//! allocation. They had no upper bound, so a count near `usize::MAX` ran until
//! memory ran out, and a 2D histogram with zero bins panicked. Each count is
//! now limited, with a render warning where the renderer applies the limit.

mod hostile;

use kuva::plot::histogram::MAX_BINS;
use kuva::plot::histogram2d::MAX_CELLS;
use kuva::plot::{
    ContourPlot, HexbinPlot, Histogram, Histogram2D, HorizonPlot, JointPlot, PolarPlot,
    Quiver3DPlot, RadarPlot, RosePlot, Scatter3DPlot, Surface3DPlot, TernaryPlot, WafflePlot,
};
use kuva::render::render::{render_multiple, Scene};
use kuva::render::render_utils::MAX_COUNT_OPTION;
use kuva::render::{layout::Layout, plots::Plot};

fn scene(plot: Plot) -> Scene {
    let plots = vec![plot];
    let layout = Layout::auto_from_plots(&plots);
    render_multiple(plots, layout)
}

fn capped_warnings(s: &Scene) -> Vec<String> {
    s.warnings
        .iter()
        .filter(|w| w.code == "count.capped")
        .map(|w| w.message.clone())
        .collect()
}

/// Render `make(limit - 1)`, `make(limit)` and `make(usize::MAX)`. The
/// count has to change the drawing below the limit, and `usize::MAX` has to
/// draw exactly what the limit draws, with one `count.capped` warning that
/// names `what`.
fn check_capped(what: &'static str, limit: usize, make: fn(usize) -> Plot) {
    let (below, at, over) = hostile::bounded(64 << 20, move || {
        (
            scene(make(limit - 1)),
            scene(make(limit)),
            scene(make(usize::MAX)),
        )
    });
    assert!(
        at.elements.len() > below.elements.len(),
        "{what}: the count does not change the drawing"
    );
    assert_eq!(at.elements.len(), over.elements.len(), "{what}");
    assert!(capped_warnings(&at).is_empty(), "{what}: {:?}", at.warnings);
    let w = capped_warnings(&over);
    assert_eq!(w.len(), 1, "{what}: {:?}", over.warnings);
    assert!(
        w[0].starts_with(&format!("{what} is {}", usize::MAX)),
        "{}",
        w[0]
    );
}

#[test]
fn polar_spokes_and_rings_are_capped() {
    check_capped("polar theta_divisions", MAX_COUNT_OPTION, |n| {
        Plot::Polar(
            PolarPlot::new()
                .with_series(vec![1.0, 2.0], vec![0.0, 90.0])
                .with_theta_divisions(n),
        )
    });
    check_capped("polar r_grid_lines", MAX_COUNT_OPTION, |n| {
        Plot::Polar(
            PolarPlot::new()
                .with_series(vec![1.0, 2.0], vec![0.0, 90.0])
                .with_r_grid_lines(n),
        )
    });
}

#[test]
fn radar_rose_and_ternary_grids_are_capped() {
    check_capped("radar grid_lines", MAX_COUNT_OPTION, |n| {
        Plot::Radar(
            RadarPlot::new(vec!["a", "b", "c"])
                .with_series(vec![1.0, 0.5, 0.8])
                .with_axis_ticks(true)
                .with_grid_lines(n),
        )
    });
    check_capped("rose grid_lines", MAX_COUNT_OPTION, |n| {
        Plot::Rose(
            RosePlot::new()
                .with_slice("a", 1.0)
                .with_slice("b", 2.0)
                .with_grid_lines(n),
        )
    });
    check_capped("ternary grid_lines", MAX_COUNT_OPTION, |n| {
        Plot::Ternary(
            TernaryPlot::new()
                .with_point(0.2, 0.3, 0.5)
                .with_grid_lines(n),
        )
    });
}

#[test]
fn the_3d_box_grid_is_capped() {
    check_capped("3D grid_lines", MAX_COUNT_OPTION, |n| {
        Plot::Scatter3D(
            Scatter3DPlot::new()
                .with_data(vec![(0.0, 0.0, 0.0), (1.0, 1.0, 1.0)])
                .with_grid_lines(n),
        )
    });
    check_capped("3D grid_lines", MAX_COUNT_OPTION, |n| {
        Plot::Surface3D(Surface3DPlot::new(vec![vec![0.0, 1.0], vec![1.0, 2.0]]).with_grid_lines(n))
    });
    check_capped("3D grid_lines", MAX_COUNT_OPTION, |n| {
        Plot::Quiver3D(
            Quiver3DPlot::new()
                .with_arrow(0.0, 0.0, 0.0, 1.0, 1.0, 1.0)
                .with_grid_lines(n),
        )
    });
}

#[test]
fn contour_levels_and_horizon_bands_are_capped() {
    check_capped("contour n_levels", MAX_COUNT_OPTION, |n| {
        let z: Vec<Vec<f64>> = (0..8)
            .map(|r| (0..8).map(|c| (r * 8 + c) as f64).collect())
            .collect();
        let xs: Vec<f64> = (0..8).map(f64::from).collect();
        Plot::Contour(
            ContourPlot::new()
                .with_grid(z, xs.clone(), xs)
                .with_n_levels(n),
        )
    });
    check_capped("horizon n_bands", MAX_COUNT_OPTION, |n| {
        Plot::Horizon(
            HorizonPlot::new()
                .with_series("s", vec![0.0, 1.0, 2.0], vec![0.0, 5.0, -5.0])
                .with_n_bands(n),
        )
    });
}

#[test]
fn horizon_band_width_uses_the_capped_count() {
    let max = HorizonPlot::new()
        .with_series("s", vec![0.0, 1.0], vec![0.0, 1000.0])
        .with_n_bands(usize::MAX);
    assert_eq!(max.drawn_bands(), MAX_COUNT_OPTION);
    // 1000 / 1000 bands: each band is one unit tall, so the bands still
    // add up to the full value.
    assert_eq!(max.pos_band_width(), 1.0);
    // The bands and the full-scale labels match the drawing at the limit.
    let svg = |n| {
        hostile::render(Plot::Horizon(
            HorizonPlot::new()
                .with_series("s", vec![0.0, 1.0, 2.0], vec![0.0, 8.5, -3.0])
                .with_value_labels(true)
                .with_n_bands(n),
        ))
    };
    assert_eq!(svg(usize::MAX), svg(MAX_COUNT_OPTION));
    assert_ne!(svg(MAX_COUNT_OPTION - 1), svg(MAX_COUNT_OPTION));
}

#[test]
fn explicit_histogram_bins_are_capped() {
    let data: Vec<f64> = (0..100).map(f64::from).collect();
    let (at, over) = hostile::bounded(64 << 20, move || {
        let h = |n| Histogram::new().with_data(data.clone()).with_bins(n);
        let over = h(usize::MAX);
        assert_eq!(over.compute_bins().unwrap().bins, MAX_BINS);
        (
            scene(Plot::Histogram(h(MAX_BINS))),
            scene(Plot::Histogram(over)),
        )
    });
    assert!(capped_warnings(&at).is_empty(), "{:?}", at.warnings);
    assert_eq!(at.elements.len(), over.elements.len());
    let w = capped_warnings(&over);
    assert_eq!(w.len(), 1, "{:?}", over.warnings);
    assert!(w[0].starts_with("histogram bins is"), "{}", w[0]);
}

#[test]
fn joint_marginal_bins_are_capped() {
    // Empty bins draw no bar, so use enough points to fill every bin.
    check_capped("joint bins", MAX_BINS, |n| {
        let v: Vec<f64> = (0..2 * MAX_BINS).map(|i| i as f64).collect();
        Plot::Joint(JointPlot::new().with_xy(v.clone(), v).with_bins(n))
    });
}

#[test]
fn a_huge_hexbin_count_does_not_overflow() {
    let s = hostile::bounded(64 << 20, || {
        scene(Plot::Hexbin(
            HexbinPlot::new()
                .with_data(vec![0.0, 1.0, 2.0], vec![0.0, 1.0, 2.0])
                .with_n_bins(usize::MAX),
        ))
    });
    assert!(!s.elements.is_empty());
}

#[test]
fn histogram_2d_grids_are_limited_and_zero_bins_do_not_panic() {
    fn pts() -> Vec<(f64, f64)> {
        vec![(0.0, 0.0), (5.0, 5.0), (10.0, 10.0)]
    }
    let grid = |bx: usize, by: usize| {
        let h = Histogram2D::new().with_data(pts(), (0.0, 10.0), (0.0, 10.0), bx, by);
        (h.bins_x, h.bins_y, h.bins.len(), h.bins[0].len())
    };
    let (zero, huge, wide, exact) = hostile::bounded(64 << 20, move || {
        (
            grid(0, 0),
            grid(usize::MAX, usize::MAX),
            grid(10, usize::MAX),
            grid(1000, 1000),
        )
    });
    assert_eq!(zero, (1, 1, 1, 1));
    assert_eq!(huge, (MAX_CELLS, 1, 1, MAX_CELLS));
    assert_eq!(wide, (10, MAX_CELLS / 10, MAX_CELLS / 10, 10));
    assert_eq!(exact, (1000, 1000, 1000, 1000));
    // Every point still lands in a bin.
    let total: usize = Histogram2D::new()
        .with_data(pts(), (0.0, 10.0), (0.0, 10.0), 0, 0)
        .bins
        .iter()
        .flatten()
        .sum();
    assert_eq!(total, 3);
}

#[test]
fn waffle_grids_over_the_cell_limit_are_not_drawn() {
    for (rows, cols) in [(usize::MAX, usize::MAX), (usize::MAX, 2), (1001, 1000)] {
        let s = hostile::bounded(64 << 20, move || {
            scene(Plot::Waffle(
                WafflePlot::new()
                    .with_category("a", 1.0, "red")
                    .with_category("b", 2.0, "blue")
                    .with_legend("x")
                    .with_show_counts()
                    .with_grid(rows, cols),
            ))
        });
        let w: Vec<_> = s
            .warnings
            .iter()
            .filter(|w| w.code == "waffle.too_many_cells")
            .collect();
        assert_eq!(w.len(), 1, "{rows} x {cols}: {:?}", s.warnings);
        assert!(w[0].message.contains(&format!("{rows} x {cols}")));
        let svg = kuva::backend::svg::SvgBackend.render_scene(&s);
        // The legend still lists both categories, with zero cells each.
        assert!(svg.contains("a (0 cells)"), "{svg}");
    }
}
