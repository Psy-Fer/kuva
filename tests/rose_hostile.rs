//! Rose plots with extreme gap or start angle values must render quickly and
//! without NaN coordinates.

mod hostile;

use hostile::{bounded, render};
use kuva::plot::rose::RosePlot;
use kuva::render::plots::Plot;

/// Single, stacked and grouped roses, each with a centre hole and without.
fn roses() -> Vec<RosePlot> {
    let single = RosePlot::new()
        .with_slice("N", 4.0)
        .with_slice("E", 2.0)
        .with_slice("S", 3.0)
        .with_slice("W", 1.0);
    let stacked = RosePlot::new()
        .with_x_labels(["a", "b", "c"])
        .with_stack("x", vec![1.0_f64, 2.0, 3.0])
        .with_stack("y", vec![3.0_f64, 2.0, 1.0]);
    let grouped = RosePlot::new()
        .with_x_labels(["a", "b", "c"])
        .with_group("x", vec![1.0_f64, 2.0, 3.0])
        .with_group("y", vec![3.0_f64, 2.0, 1.0]);
    let mut out = Vec::new();
    for rp in [single, stacked, grouped] {
        for clockwise in [true, false] {
            out.push(rp.clone().with_clockwise(clockwise));
            out.push(rp.clone().with_clockwise(clockwise).with_inner_radius(0.3));
        }
    }
    out
}

fn render_rose(rp: RosePlot) -> String {
    bounded(8 << 20, move || render(Plot::Rose(rp)))
}

#[test]
fn extreme_gaps_render() {
    // The wedge span used to be reduced to [0, 360) by adding or subtracting
    // 360 in a loop, which never finished for an infinite span or one too
    // large for 360 to change it.
    for gap in [
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        1e300,
        1e20,
        -1e20,
    ] {
        for rp in roses() {
            let mut rp = rp;
            rp.gap = gap;
            let svg = render_rose(rp);
            assert!(svg.contains("<path"), "gap {gap}: no wedges drawn");
            assert!(!svg.contains("NaN"), "gap {gap}: NaN in output");
        }
    }
}

#[test]
fn extreme_start_angles_render() {
    for start in [f64::INFINITY, f64::NEG_INFINITY, f64::MAX, 1e300, 1e20] {
        for rp in roses() {
            let svg = render_rose(rp.with_start_angle(start));
            assert!(svg.contains("<path"), "start {start}: no wedges drawn");
            assert!(!svg.contains("NaN"), "start {start}: NaN in output");
        }
    }
}

#[test]
fn non_finite_gap_and_start_draw_like_zero() {
    for rp in roses() {
        let zero = render(Plot::Rose(rp.clone().with_gap(0.0).with_start_angle(0.0)));
        for bad in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            let mut odd = rp.clone().with_start_angle(bad);
            odd.gap = bad;
            assert_eq!(render_rose(odd), zero, "value {bad}");
        }
    }
}
