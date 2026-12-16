//! Set H: `Layout::with_plot_size(w, h)` fixes the plot area and grows the
//! canvas around it, whatever margins the title, labels and legend need.

mod common;
use kuva::backend::svg::SvgBackend;
use kuva::plot::{BarPlot, Heatmap, LegendPosition, LinePlot, ScatterPlot};
use kuva::render::layout::{ComputedLayout, Layout};
use kuva::render::plots::Plot;
use kuva::render::render::render_multiple;

fn plot_area(layout: &Layout) -> (f64, f64) {
    let c = ComputedLayout::from_layout(layout);
    (c.plot_width(), c.plot_height())
}

fn assert_area(layout: &Layout, want: (f64, f64), what: &str) {
    let (w, h) = plot_area(layout);
    assert!(
        (w - want.0).abs() < 1e-9 && (h - want.1).abs() < 1e-9,
        "{what}: plot area {w} x {h}, want {} x {}",
        want.0,
        want.1
    );
}

#[test]
fn plot_area_is_the_requested_size_whatever_the_margins() {
    let line = || {
        Plot::Line(
            LinePlot::new()
                .with_data(vec![(0.0_f64, 1.0), (10.0, 1e6)])
                .with_legend("a long legend label"),
        )
    };
    let want = (277.0, 98.0);

    let plain = vec![line()];
    assert_area(
        &Layout::auto_from_plots(&plain).with_plot_size(want.0, want.1),
        want,
        "plain",
    );

    let busy = vec![line()];
    let layout = Layout::auto_from_plots(&busy)
        .with_title("A title")
        .with_x_label("x label")
        .with_y_label("y label")
        .with_log_y()
        .with_plot_size(want.0, want.1);
    assert_area(&layout, want, "title, labels, log axis, right legend");
    // The margins are real: the canvas is bigger than the plot area.
    let c = ComputedLayout::from_layout(&layout);
    assert!(c.width > want.0 + 100.0 && c.height > want.1 + 50.0);

    let below = vec![line()];
    assert_area(
        &Layout::auto_from_plots(&below)
            .with_legend_position(LegendPosition::OutsideBottomCenter)
            .with_plot_size(want.0, want.1),
        want,
        "legend below",
    );

    let bars =
        vec![Plot::Bar(BarPlot::new().with_bars(vec![
            ("alpha", 3.0),
            ("a much longer category", 5.0),
        ]))];
    assert_area(
        &Layout::auto_from_plots(&bars).with_plot_size(want.0, want.1),
        want,
        "categorical bars",
    );

    // Called before the title is added: the margins are still worked out at render time.
    let scatter = vec![Plot::Scatter(
        ScatterPlot::new().with_data(vec![(1.0_f64, 2.0)]),
    )];
    assert_area(
        &Layout::auto_from_plots(&scatter)
            .with_plot_size(want.0, want.1)
            .with_title("Added after"),
        want,
        "title added after",
    );
}

/// A fixed canvas size wins on its own axis; bad sizes are ignored.
#[test]
fn canvas_size_wins_and_bad_sizes_are_ignored() {
    let plots = vec![Plot::Scatter(
        ScatterPlot::new().with_data(vec![(1.0_f64, 2.0)]),
    )];
    let layout = Layout::auto_from_plots(&plots)
        .with_plot_size(300.0, 200.0)
        .with_width(900.0);
    let c = ComputedLayout::from_layout(&layout);
    assert_eq!(c.width, 900.0);
    assert!((c.plot_height() - 200.0).abs() < 1e-9);

    let default = plot_area(&Layout::auto_from_plots(&plots));
    for bad in [0.0, -5.0, f64::NAN, f64::INFINITY] {
        let got = plot_area(&Layout::auto_from_plots(&plots).with_plot_size(bad, bad));
        assert_eq!(got, default, "{bad} should be ignored");
    }
}

/// The edkit case: a heatmap whose cells are a whole number of pixels. Each
/// cell edge in the SVG is 40 px from the next.
#[test]
fn heatmap_cells_get_exact_pixel_sizes() {
    let data = vec![vec![1.0, 2.0, 3.0], vec![4.0, 5.0, 6.0]];
    let plots = vec![Plot::Heatmap(
        Heatmap::new()
            .with_data(data)
            .with_cell_size(0.5)
            .with_legend("value"),
    )];
    let layout = Layout::auto_from_plots(&plots)
        .with_title("Cells")
        .with_plot_size(120.0, 80.0);
    let svg = SvgBackend::new()
        .with_rect_batching(false)
        .render_scene(&render_multiple(plots, layout));
    common::write_test_output("test_outputs/plot_size_heatmap.svg", &svg).unwrap();

    // Cells at 0.5 of their slot are 20 x 20; collect their x and y.
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for rect in svg.split("<rect ").skip(1) {
        let attr = |name: &str| -> Option<f64> {
            rect.split(&format!(" {name}=\""))
                .nth(1)?
                .split('"')
                .next()?
                .parse()
                .ok()
        };
        let lead = |name: &str| -> Option<f64> {
            rect.strip_prefix(&format!("{name}=\""))?
                .split('"')
                .next()?
                .parse()
                .ok()
        };
        let (Some(x), Some(y), Some(w), Some(h)) = (
            lead("x").or(attr("x")),
            attr("y"),
            attr("width"),
            attr("height"),
        ) else {
            continue;
        };
        if (w - 20.0).abs() < 1e-6 && (h - 20.0).abs() < 1e-6 {
            xs.push(x);
            ys.push(y);
        }
    }
    assert_eq!(xs.len(), 6, "six 20 x 20 cells: {svg}");
    let spread = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        v.windows(2).map(|p| p[1] - p[0]).collect::<Vec<_>>()
    };
    for step in spread(&mut xs).into_iter().chain(spread(&mut ys)) {
        assert!((step - 40.0).abs() < 1e-6, "cell pitch {step}, want 40");
    }
}
