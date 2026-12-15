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
use kuva::plot::{MAX_COUNT_OPTION, MAX_KDE_SAMPLES};
use kuva::render::render::{render_multiple, Scene};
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

/// Render `make(limit - 1)`, `make(limit)` and `make(usize::MAX)` to SVG. A
/// KDE sample count changes one path rather than the number of elements, so
/// this compares the drawings: the count has to change the drawing below the
/// limit, and `usize::MAX` has to draw exactly what the limit draws, with one
/// `count.capped` warning that names `what`.
fn check_kde_capped(what: &'static str, make: fn(usize) -> Plot) {
    use kuva::backend::svg::SvgBackend;
    let (below, at, over) = hostile::bounded(64 << 20, move || {
        let limit = MAX_KDE_SAMPLES;
        (
            scene(make(limit - 1)),
            scene(make(limit)),
            scene(make(usize::MAX)),
        )
    });
    let svg = |s: &Scene| SvgBackend::new().render_scene(s);
    assert_ne!(
        svg(&below),
        svg(&at),
        "{what}: the count does not change the drawing"
    );
    assert_eq!(svg(&at), svg(&over), "{what}");
    assert!(capped_warnings(&at).is_empty(), "{what}: {:?}", at.warnings);
    let w = capped_warnings(&over);
    assert_eq!(w.len(), 1, "{what}: {:?}", over.warnings);
    assert!(
        w[0].starts_with(&format!("{what} is {}", usize::MAX)),
        "{}",
        w[0]
    );
}

const KDE_DATA: [f64; 6] = [1.0, 2.0, 2.5, 3.0, 4.5, 7.0];

/// Finding 01N16oiU: the KDE sample counts of every plot that draws a
/// density curve went unbounded to `simple_kde`, which allocated and
/// evaluated that many points (a capacity overflow panic at `usize::MAX`).
#[test]
fn kde_sample_counts_are_capped() {
    use kuva::plot::{DensityPlot, EcdfPlot, RaincloudPlot, RidgelinePlot, ViolinPlot};
    check_kde_capped("histogram kde_samples", |n| {
        Plot::Histogram(
            Histogram::new()
                .with_data(KDE_DATA)
                .with_range((0.0, 8.0))
                .with_kde(true)
                .with_kde_samples(n),
        )
    });
    check_kde_capped("density kde_samples", |n| {
        Plot::Density(DensityPlot::new().with_data(KDE_DATA).with_kde_samples(n))
    });
    // With bounds, the density goes through the reflecting KDE.
    check_kde_capped("density kde_samples", |n| {
        Plot::Density(
            DensityPlot::new()
                .with_data(KDE_DATA)
                .with_x_range(0.0, 8.0)
                .with_kde_samples(n),
        )
    });
    check_kde_capped("violin kde_samples", |n| {
        Plot::Violin(
            ViolinPlot::new()
                .with_group("a", KDE_DATA)
                .with_kde_samples(n),
        )
    });
    check_kde_capped("ridgeline kde_samples", |n| {
        Plot::Ridgeline(
            RidgelinePlot::new()
                .with_group("a", KDE_DATA)
                .with_kde_samples(n),
        )
    });
    check_kde_capped("raincloud kde_samples", |n| {
        Plot::Raincloud(
            RaincloudPlot::new()
                .with_group("a", KDE_DATA.to_vec())
                .with_kde_samples(n),
        )
    });
    check_kde_capped("ecdf smooth_samples", |n| {
        Plot::Ecdf(
            EcdfPlot::new()
                .with_data("a", KDE_DATA)
                .with_smooth()
                .with_smooth_samples(n),
        )
    });
}

/// Finding 01J259LQ: `RosePlot::with_bearing_data` allocated, labelled and
/// drew as many bins as it was asked for.
#[test]
fn rose_bearing_bins_are_capped() {
    check_capped("rose bearing bins", MAX_COUNT_OPTION, |n| {
        Plot::Rose(RosePlot::new().with_bearing_data(vec![10.0, 95.0, 200.0, 359.0], n))
    });
}

/// A long sequence logo for the wrap tests: `n` positions of DNA.
fn long_logo(n: usize) -> kuva::plot::logo::SequenceLogo {
    use kuva::plot::logo::{Alphabet, SequenceLogo};
    SequenceLogo::from_matrix(
        (0..n)
            .map(|p| {
                let mut row = vec![1.0; 4];
                row[p % 4] = 9.0;
                row
            })
            .collect(),
        Alphabet::Dna,
    )
}

/// Finding 01EUB5vc: a long logo wrapped onto as many rows as it needed,
/// each a full plot, so the canvas had no height limit. Rows past
/// `MAX_LOGO_ROWS` are now left out with a warning.
#[test]
fn a_wrapped_logo_stops_at_the_row_limit() {
    use kuva::render::logo_render::{AUTO_WRAP_PER_LINE, MAX_LOGO_ROWS};
    let rows = |s: &Scene| {
        s.warnings
            .iter()
            .filter(|w| w.code == "logo.rows_capped")
            .map(|w| w.message.clone())
            .collect::<Vec<_>>()
    };
    let (at, over, far) = hostile::bounded(64 << 20, || {
        let at = scene(Plot::SequenceLogo(long_logo(
            MAX_LOGO_ROWS * AUTO_WRAP_PER_LINE,
        )));
        let over = scene(Plot::SequenceLogo(long_logo(
            MAX_LOGO_ROWS * AUTO_WRAP_PER_LINE + 1,
        )));
        // 2,000 rows asked for.
        let far = scene(Plot::SequenceLogo(long_logo(100_000)));
        (at, over, far)
    });
    assert!(rows(&at).is_empty(), "{:?}", at.warnings);
    assert_eq!(over.height, at.height);
    assert_eq!(far.height, at.height);
    assert_eq!(over.elements.len(), at.elements.len());
    let w = rows(&far);
    assert_eq!(w.len(), 1, "{:?}", far.warnings);
    assert!(
        w[0].starts_with("the logo wraps onto 2000 rows, over the limit of 200"),
        "{}",
        w[0]
    );
    assert_eq!(rows(&over).len(), 1);
}

/// One long line (an explicit per-line count at least the logo length) is
/// auto-sized to at most `MAX_LOGO_AUTO_WIDTH` pixels.
#[test]
fn an_auto_sized_logo_line_has_a_width_limit() {
    use kuva::render::logo_render::MAX_LOGO_AUTO_WIDTH;
    let s = hostile::bounded(64 << 20, || {
        scene(Plot::SequenceLogo(long_logo(5_000).with_per_line(5_000)))
    });
    assert_eq!(s.width, MAX_LOGO_AUTO_WIDTH);
    let s = hostile::bounded(64 << 20, || {
        scene(Plot::SequenceLogo(long_logo(10_000).with_per_line(5_000)))
    });
    assert_eq!(s.width, MAX_LOGO_AUTO_WIDTH);
}
