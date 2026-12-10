//! Log axes and log colour bars with an infinite or NaN extent must not hang.
//! The tick loops used to run until a power of ten passed the bound, which
//! never happens for an infinite or NaN bound, pushing a tick every pass.
//!
//! Every axis range `ComputedLayout::from_layout` resolves must also be
//! finite: rounding a log maximum past 1e308, padding near `f64::MAX`, and
//! bracket growth over a very wide log range all used to leave an infinite
//! end.

mod hostile;

use hostile::bounded;
use kuva::backend::svg::SvgBackend;
use kuva::plot::BoxPlot;
use kuva::plot::{HexbinPlot, ScatterPlot, ZReduce};
use kuva::render::layout::ComputedLayout;
use kuva::render::render_utils::generate_ticks_log;
use kuva::render::{layout::Layout, plots::Plot, render::render_multiple};

fn render_with(plot: Plot, layout: impl FnOnce(Layout) -> Layout + Send + 'static) -> String {
    bounded(8 << 20, move || {
        let plots = vec![plot];
        let l = layout(Layout::auto_from_plots(&plots));
        SvgBackend.render_scene(&render_multiple(plots, l))
    })
}

fn scatter(points: Vec<(f64, f64)>) -> Plot {
    Plot::Scatter(ScatterPlot::new().with_data(points))
}

#[test]
fn log_axis_with_data_near_f64_max_renders() {
    // The auto range rounds 1e308 up to the next tick, which is infinite.
    let svg = render_with(scatter(vec![(1.0, 1.0), (2.0, 1e308)]), |l| l.with_log_y());
    assert!(svg.contains("<svg"));
}

#[test]
fn log_axis_with_an_infinite_or_nan_bound_renders() {
    for bound in [f64::INFINITY, f64::NAN, f64::MAX] {
        let svg = render_with(scatter(vec![(1.0, 1.0), (10.0, 100.0)]), move |l| {
            l.with_log_x()
                .with_log_y()
                .with_x_axis_max(bound)
                .with_y_axis_max(bound)
        });
        assert!(svg.contains("<svg"), "bound {bound}");
    }
}

fn hexbin() -> HexbinPlot {
    let x: Vec<f64> = (0..50).map(|i| (i % 7) as f64).collect();
    let y: Vec<f64> = (0..50).map(|i| (i % 5) as f64).collect();
    HexbinPlot::new().with_data(x, y).with_log_color(true)
}

#[test]
fn hexbin_log_colorbar_with_an_infinite_or_nan_range_renders() {
    for (lo, hi) in [
        (0.0, f64::INFINITY),
        (f64::NEG_INFINITY, 1.0),
        (0.0, f64::NAN),
        (f64::NAN, f64::NAN),
        (-f64::MAX, f64::MAX),
    ] {
        let plot = Plot::Hexbin(hexbin().with_color_range(lo, hi));
        let svg = render_with(plot, |l| l);
        assert!(svg.contains("<svg"), "range ({lo}, {hi})");
    }
}

#[test]
fn hexbin_log_colorbar_with_overflowing_z_renders() {
    // A sum of z values near f64::MAX overflows to infinity.
    let z: Vec<f64> = (0..50)
        .map(|i| if i % 2 == 0 { f64::MAX } else { -f64::MAX })
        .collect();
    for reduce in [ZReduce::Sum, ZReduce::Max, ZReduce::Mean] {
        let plot = Plot::Hexbin(hexbin().with_z(z.clone(), reduce));
        let svg = render_with(plot, |l| l);
        assert!(svg.contains("<svg"));
    }
}

/// Resolve the layout and render it, both under the time and stack limits, and
/// check that every axis range is finite, with a finite span on a linear axis
/// and a bounded number of ticks on a log one.
fn check_finite_ranges(
    name: &str,
    plots: impl FnOnce() -> Vec<Plot> + Send + 'static,
    layout: impl FnOnce(Layout) -> Layout + Send + 'static,
) {
    let name = name.to_string();
    bounded(8 << 20, move || {
        let plots = plots();
        let l = layout(Layout::auto_from_plots(&plots));
        let c = ComputedLayout::from_layout(&l);
        let axes = [
            ("x", Some(c.x_range), c.log_x),
            ("y", Some(c.y_range), c.log_y),
            ("y2", c.y2_range, c.log_y2),
            ("x2", c.x2_range, c.log_x2),
        ];
        for (axis, range, log) in axes {
            let Some((lo, hi)) = range else { continue };
            assert!(
                lo.is_finite() && hi.is_finite() && (log || (hi - lo).is_finite()),
                "{name}: {axis} range ({lo}, {hi})"
            );
            if log {
                let ticks = generate_ticks_log(lo, hi);
                assert!(
                    ticks.len() < 1000,
                    "{name}: {axis} has {} ticks",
                    ticks.len()
                );
            }
        }
        let svg = SvgBackend.render_scene(&render_multiple(plots, l));
        assert!(svg.contains("<svg"), "{name}");
    });
}

#[test]
fn log_axis_rounding_past_1e308_gives_a_finite_range() {
    for (name, max) in [("1.5e308", 1.5e308), ("f64::MAX", f64::MAX)] {
        check_finite_ranges(
            name,
            move || vec![scatter(vec![(1.0, 1.0), (2.0, max)])],
            |l| l.with_log_x().with_log_y(),
        );
    }
}

#[test]
fn padding_near_f64_max_gives_a_finite_range() {
    let near = f64::MAX * 0.999;
    for log in [false, true] {
        check_finite_ranges(
            &format!("padding, log {log}"),
            move || vec![scatter(vec![(-near, 1.0), (near, near)])],
            move |l| if log { l.with_log_y() } else { l },
        );
    }
}

#[test]
fn infinite_values_from_the_library_api_give_finite_ranges() {
    // Explicit limits are passed through unchecked, so they reach the layout.
    for log in [false, true] {
        for (lo, hi) in [
            (f64::NEG_INFINITY, f64::INFINITY),
            (1.0, f64::INFINITY),
            (f64::NAN, f64::NAN),
        ] {
            check_finite_ranges(
                &format!("limits ({lo}, {hi}), log {log}"),
                || vec![scatter(vec![(1.0, 1.0), (10.0, 100.0)])],
                move |l| {
                    let l = l
                        .with_x_axis_min(lo)
                        .with_x_axis_max(hi)
                        .with_y_axis_min(lo)
                        .with_y_axis_max(hi);
                    if log {
                        l.with_log_x().with_log_y()
                    } else {
                        l
                    }
                },
            );
        }
    }
}

#[test]
fn secondary_axes_with_infinite_ranges_are_finite() {
    for log in [false, true] {
        check_finite_ranges(
            &format!("x2/y2, log {log}"),
            || vec![scatter(vec![(1.0, 1.0), (10.0, 100.0)])],
            move |l| {
                let l = l
                    .with_y2_range(1.0, f64::INFINITY)
                    .with_x2_range(f64::NEG_INFINITY, f64::INFINITY);
                if log {
                    l.with_log_y2().with_log_x2()
                } else {
                    l
                }
            },
        );
    }
}

#[test]
fn brackets_over_a_very_wide_log_range_give_a_finite_max() {
    // About 60 decades: the bracket search seed was hi * span^10, which is
    // infinite from about 28 decades. The min is set by hand because a box
    // plot's padded range goes below zero, and the log axis then falls back
    // to a min only 7 decades under the max.
    check_finite_ranges(
        "brackets",
        || {
            vec![Plot::Box(
                BoxPlot::new()
                    .with_group("A", vec![1e-30, 2e-30, 3e-30, 4e-30])
                    .with_group("B", vec![1.0, 2.0, 3.0, 4.0])
                    .with_group("C", vec![1e30, 2e30, 3e30, 4e30]),
            )]
        },
        |l| {
            let l = l
                .with_log_y()
                .with_y_axis_min(1e-30)
                .with_significance("A", "B", 0.04)
                .with_significance("B", "C", 0.004)
                .with_significance("A", "C", 0.0004);
            // With an infinite seed the search never comes down from it, and the
            // range guard alone would leave the max at f64::MAX.
            let max = ComputedLayout::from_layout(&l).y_range.1;
            assert!(max < 1e100, "bracket max {max}");
            l
        },
    );
}
