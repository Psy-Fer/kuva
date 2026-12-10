//! Stacked area plots and streamgraphs with a long `x` and many short series.
//! Every series was laid out and drawn at every `x`, so the cost was
//! `x.len()` times the series count however little data the series held.

mod hostile;

use hostile::{bounded, render};
use kuva::plot::streamgraph::{StreamgraphPlot, MAX_STREAM_CELLS};
use kuva::plot::StackedAreaPlot;
use kuva::render::render::Scene;
use kuva::render::{layout::Layout, plots::Plot, render::render_multiple};

fn scene(plot: Plot) -> Scene {
    let plots = vec![plot];
    let layout = Layout::auto_from_plots(&plots);
    render_multiple(plots, layout)
}

fn long_x_short_series(n_x: usize, n_series: usize) -> StackedAreaPlot {
    let mut sa = StackedAreaPlot::new().with_x((0..n_x).map(|i| i as f64));
    sa = sa.with_series((0..n_x).map(|i| (i % 7) as f64));
    for k in 0..n_series {
        let len = k % 2; // empty or one value
        sa = sa.with_series((0..len).map(|_| 1.0));
    }
    sa
}

#[test]
fn stacked_area_with_a_long_x_and_many_short_series() {
    // 200,000 x values and 20,000 short series: 4 x 10^9 points before.
    for normalized in [false, true] {
        let svg = bounded(64 << 20, move || {
            let mut sa = long_x_short_series(200_000, 20_000);
            if normalized {
                sa = sa.with_normalized();
            }
            render(Plot::StackedArea(sa))
        });
        assert!(svg.len() < 100 << 20, "{} bytes", svg.len());
    }
}

#[test]
fn a_short_stacked_series_is_drawn_up_to_where_it_closes() {
    let svg = render(Plot::StackedArea(
        StackedAreaPlot::new()
            .with_x([1.0, 2.0, 3.0, 4.0, 5.0])
            .with_series([1.0, 2.0])
            .with_series([1.0, 1.0, 1.0, 1.0, 1.0]),
    ));
    let paths: Vec<&str> = svg
        .split("<path d=\"")
        .skip(1)
        .map(|p| &p[..p.find('"').unwrap()])
        .collect();
    let points = |d: &str| d.matches(['M', 'L']).count();
    // Fill and stroke of the short series: its two values and the point where
    // it drops back to 0. Then the full series: five points each way.
    assert_eq!(
        paths.iter().map(|d| points(d)).collect::<Vec<_>>(),
        [6, 3, 10, 5],
        "{paths:#?}"
    );
}

#[test]
fn streamgraph_over_the_cell_limit_is_skipped_with_a_warning() {
    let scene = bounded(64 << 20, || {
        let mut sg = StreamgraphPlot::new().with_x((0..200_000).map(|i| i as f64));
        sg = sg.with_series((0..200_000).map(|i| (i % 5) as f64));
        for _ in 0..20_000 {
            sg = sg.with_series([1.0]);
        }
        scene(Plot::Streamgraph(sg))
    });
    let warned: Vec<&str> = scene
        .warnings
        .iter()
        .filter(|w| w.code == "streamgraph.too_many_cells")
        .map(|w| w.message.as_str())
        .collect();
    assert_eq!(warned.len(), 1, "{:?}", scene.warnings);
    assert!(
        warned[0].contains("20001 series x 200000 x values"),
        "{}",
        warned[0]
    );
}

#[test]
fn streamgraph_cell_limit_is_inclusive() {
    let sg = |n_x: usize| {
        let mut sg = StreamgraphPlot::new().with_x((0..n_x).map(|i| i as f64));
        for _ in 0..4 {
            sg = sg.with_series([1.0, 2.0]);
        }
        sg
    };
    let n_x = MAX_STREAM_CELLS / 4;
    assert_eq!(sg(n_x).cell_count(), MAX_STREAM_CELLS);
    assert!(sg(n_x).compute_geometry().is_some());
    assert!(sg(n_x + 1).compute_geometry().is_none());

    // An ordinary streamgraph draws without the warning.
    let scene = scene(Plot::Streamgraph(
        StreamgraphPlot::new()
            .with_x([1.0, 2.0, 3.0])
            .with_series([1.0, 2.0, 3.0])
            .with_series([2.0, 1.0, 2.0]),
    ));
    assert!(scene.warnings.is_empty(), "{:?}", scene.warnings);
}
