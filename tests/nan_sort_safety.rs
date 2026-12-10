//! Security regression: float sorts used `partial_cmp(..).unwrap_or(Equal)` (or
//! `.unwrap()`), which is not a total order once a key is NaN; the std sorts can
//! panic on such a comparator for slices over 20 elements. And the 3D projection
//! turned a finite axis range wider than `f64::MAX` into a scale of 0, so some
//! points projected to `inf * 0 = NaN` depths. Every render here must finish,
//! and the 3D ones must not emit NaN coordinates.
use kuva::backend::svg::SvgBackend;
use kuva::plot::bump::BumpPlot;
use kuva::plot::clustermap::Clustermap;
use kuva::plot::pareto::ParetoPlot;
use kuva::plot::phylo::PhyloTree;
use kuva::plot::pr::{PrGroup, PrPlot};
use kuva::plot::qq::QQPlot;
use kuva::plot::quiver::QuiverPlot;
use kuva::plot::quiver3d::Quiver3DPlot;
use kuva::plot::roc::{RocGroup, RocPlot};
use kuva::plot::scatter::ScatterPlot;
use kuva::plot::scatter3d::Scatter3DPlot;
use kuva::plot::streamgraph::StreamgraphPlot;
use kuva::plot::surface3d::Surface3DPlot;
use kuva::plot::survival::SurvivalPlot;
use kuva::plot::violin::ViolinPlot;
use kuva::plot::{ColorMap, QuiverPivot};
use kuva::render::layout::Layout;
use kuva::render::plots::Plot;
use kuva::render::render::render_multiple;

fn svg(plot: Plot) -> String {
    let plots = vec![plot];
    let layout = Layout::auto_from_plots(&plots);
    SvgBackend.render_scene(&render_multiple(plots, layout))
}

/// Values alternating between the two ends of the f64 range, so the axis span
/// (`max - min`) overflows to infinity although every value is finite.
fn extreme(i: usize) -> f64 {
    let t = (i % 7) as f64 / 6.0;
    if i.is_multiple_of(2) {
        -1e308 * t
    } else {
        1e308 * t
    }
}

fn assert_no_nan(svg: &str, what: &str) {
    assert!(!svg.contains("NaN"), "{what}: NaN in output");
    assert!(
        !svg.contains("inf"),
        "{what}: infinite coordinate in output"
    );
}

#[test]
fn scatter3d_with_an_overflowing_axis_range() {
    let data: Vec<(f64, f64, f64)> = (0..60)
        .map(|i| (extreme(i), (i % 5) as f64, (i % 3) as f64))
        .collect();
    let out = svg(Plot::Scatter3D(Scatter3DPlot::new().with_data(data)));
    assert!(out.contains("<circle"));
    assert_no_nan(&out, "scatter3d");
}

#[test]
fn surface3d_with_an_overflowing_axis_range() {
    let n = 8;
    let z: Vec<Vec<f64>> = (0..n)
        .map(|r| (0..n).map(|c| ((r * c) % 5) as f64).collect())
        .collect();
    // -1e308 ..= 1e308, interpolated without overflowing.
    let xs: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 / (n - 1) as f64;
            -1e308 * (1.0 - t) + 1e308 * t
        })
        .collect();
    let ys: Vec<f64> = (0..n).map(|i| i as f64).collect();
    let plot = Surface3DPlot::new(z).with_x_coords(xs).with_y_coords(ys);
    let out = svg(Plot::Surface3D(plot));
    assert_no_nan(&out, "surface3d");
}

#[test]
fn quiver3d_with_an_overflowing_axis_range() {
    let arrows: Vec<(f64, f64, f64, f64, f64, f64)> = (0..60)
        .map(|i| (extreme(i), (i % 5) as f64, (i % 3) as f64, 0.0, 1.0, 1.0))
        .collect();
    let out = svg(Plot::Quiver3D(
        Quiver3DPlot::new().with_arrows(arrows).with_tight_bounds(),
    ));
    assert_no_nan(&out, "quiver3d");
}

/// Arrow tips `x + u * scale` overflowed to inf for finite inputs, which made
/// the box range (and so every projected coordinate) NaN; vectors this large
/// also gave an infinite magnitude, and `inf / inf` in the colour mapping.
#[test]
fn quiver3d_with_overflowing_arrow_tips() {
    let mut cases: Vec<(&str, Quiver3DPlot)> = vec![
        (
            "far anchors, explicit scale",
            Quiver3DPlot::new()
                .with_arrows((0..20).map(|i| (1e308, i as f64, 0.0, 1e308, 1.0, 1.0)))
                .with_scale(10.0),
        ),
        (
            "tight bounds, explicit scale",
            Quiver3DPlot::new()
                .with_arrows((0..20).map(|i| (i as f64, i as f64, 0.0, 1e308, 1.0, 1.0)))
                .with_scale(10.0)
                .with_tight_bounds(),
        ),
        (
            "auto scale, tip pivot",
            Quiver3DPlot::new()
                .with_arrows((0..20).map(|i| (extreme(i), i as f64, 0.0, f64::MAX, -f64::MAX, 1.0)))
                .with_pivot(QuiverPivot::Tip),
        ),
        (
            "magnitude colormap",
            Quiver3DPlot::new()
                .with_arrows((0..20).map(|i| {
                    let u = if i % 2 == 0 { f64::MAX } else { 1.0 };
                    (i as f64, (i % 4) as f64, 0.0, u, u, u)
                }))
                .with_magnitude_colormap(ColorMap::Viridis, "|v|"),
        ),
    ];
    cases.push((
        "absurd auto-scale fraction over a tiny vector",
        Quiver3DPlot::new()
            .with_arrows([
                (0.0, 0.0, 0.0, 1e-150, 0.0, 0.0),
                (1.0, 1.0, 1.0, 0.0, 0.0, 0.0),
            ])
            .with_auto_scale(1e300),
    ));
    for (what, q) in cases {
        let out = svg(Plot::Quiver3D(q));
        assert!(out.contains("<path"), "{what}: no arrows drawn");
        assert_no_nan(&out, what);
    }
}

/// The 2D quiver had the same overflows as the 3D one: `x + u * scale` and
/// the magnitude `sqrt(u * u + v * v)` reached inf for finite inputs, which
/// put inf or NaN into the axis range, the arrow coordinates and the colour
/// mapping (`inf / inf`).
#[test]
fn quiver_with_overflowing_arrow_tips() {
    let cases: Vec<(&str, QuiverPlot)> = vec![
        (
            "far anchors, explicit scale",
            QuiverPlot::new()
                .with_arrows((0..20).map(|i| (1e308, i as f64, 1e308, 1.0)))
                .with_scale(10.0),
        ),
        (
            "tight bounds, explicit scale",
            QuiverPlot::new()
                .with_arrows((0..20).map(|i| (i as f64, i as f64, 1e308, 1.0)))
                .with_scale(10.0)
                .with_tight_bounds(),
        ),
        (
            // Unsaturated, the tail is `x - inf` and the tip `-inf + inf = NaN`.
            "explicit scale, middle pivot",
            QuiverPlot::new()
                .with_arrows((0..20).map(|i| (i as f64, i as f64, 1e308, -1e308)))
                .with_scale(10.0)
                .with_pivot(QuiverPivot::Middle),
        ),
        (
            "auto scale, tip pivot",
            QuiverPlot::new()
                .with_arrows((0..20).map(|i| (extreme(i), i as f64, f64::MAX, -f64::MAX)))
                .with_pivot(QuiverPivot::Tip),
        ),
        (
            "magnitude colormap",
            QuiverPlot::new()
                .with_arrows((0..20).map(|i| {
                    let u = if i % 2 == 0 { f64::MAX } else { 1.0 };
                    (i as f64, (i % 4) as f64, u, u)
                }))
                .with_magnitude_colormap(ColorMap::Viridis, "|v|"),
        ),
        (
            "absurd auto-scale fraction over a tiny vector",
            QuiverPlot::new()
                .with_arrows([(0.0, 0.0, 1e-150, 0.0), (1.0, 1.0, 0.0, 0.0)])
                .with_auto_scale(1e300),
        ),
    ];
    for (what, q) in cases {
        let out = svg(Plot::Quiver(q));
        assert!(out.contains("<path"), "{what}: no arrows drawn");
        assert_no_nan(&out, what);
    }
}

/// Data near `f64::MAX` lies past the clamped axis end (`f64::MAX / 2`), and
/// mapping it to pixels overflowed to `inf`. Pixel coordinates are now
/// clamped to `MAX_PIXEL_COORD`, so the point is drawn off the canvas.
#[test]
fn scatter_far_past_the_axis_end() {
    for xs in [[1e308, f64::MAX], [-f64::MAX, f64::MAX], [0.0, f64::MAX]] {
        let pts: Vec<(f64, f64)> = xs.iter().map(|&x| (x, 1.0)).collect();
        let out = svg(Plot::Scatter(ScatterPlot::new().with_data(pts)));
        assert_no_nan(&out, &format!("scatter {xs:?}"));
        assert_eq!(out.matches("<circle").count(), 2, "{xs:?}");
    }
}

/// 40 values with NaN mixed in: long enough for the std sorts' merge path.
/// (Survival also used to spin forever on a NaN time: its tie scan relied on
/// `t == t`.)
fn with_nans() -> Vec<f64> {
    (0..40usize)
        .map(|i| {
            if i.is_multiple_of(3) {
                f64::NAN
            } else {
                (i * 7 % 13) as f64
            }
        })
        .collect()
}

#[test]
fn violin_with_nan_values() {
    svg(Plot::Violin(ViolinPlot::new().with_group("a", with_nans())));
}

#[test]
fn survival_with_nan_values() {
    let v = with_nans();
    let events: Vec<bool> = (0..v.len()).map(|i| i.is_multiple_of(2)).collect();
    let out = svg(Plot::Survival(
        SurvivalPlot::new().with_group("g", v, events),
    ));
    assert_no_nan(&out, "survival");
}

#[test]
fn pareto_with_nan_values() {
    let cats: Vec<(String, f64)> = with_nans()
        .into_iter()
        .enumerate()
        .map(|(i, x)| (format!("c{i}"), x))
        .collect();
    svg(Plot::Pareto(ParetoPlot::new().with_categories(cats)));
}

#[test]
fn bump_with_nan_values() {
    let v = with_nans();
    let mut bump = BumpPlot::new();
    for s in 0..25usize {
        bump = bump.with_series(format!("s{s}"), v.iter().take(4).map(|x| x + s as f64));
    }
    svg(Plot::Bump(bump));
}

#[test]
fn streamgraph_with_nan_values() {
    let mut stream = StreamgraphPlot::new().with_x((0..12).map(|i| i as f64).collect::<Vec<_>>());
    for s in 0..25usize {
        let ys: Vec<f64> = (0..12usize)
            .map(|i| {
                if (i + s).is_multiple_of(4) {
                    f64::NAN
                } else {
                    (i + s) as f64
                }
            })
            .collect();
        stream = stream.with_series(ys);
    }
    svg(Plot::Streamgraph(stream));
}

/// Under the NaN-last total order a NaN score would be the maximum, so the
/// optimal-point marker must skip NaN points rather than land on one.
#[test]
fn roc_and_pr_optimal_point_skips_nan() {
    let pts = [(0.0, 0.0), (0.2, 0.8), (0.5, f64::NAN), (1.0, 1.0)];
    let roc = |opt: bool| {
        let g = RocGroup::new("g").with_points(pts);
        let g = if opt { g.with_optimal_point() } else { g };
        svg(Plot::Roc(RocPlot::new().with_group(g)))
            .matches("NaN")
            .count()
    };
    assert_eq!(roc(true), roc(false), "ROC optimal marker drawn at NaN");
    let pr = |opt: bool| {
        let g = PrGroup::new("g").with_points(pts);
        let g = if opt { g.with_optimal_point() } else { g };
        svg(Plot::Pr(PrPlot::new().with_group(g)))
            .matches("NaN")
            .count()
    };
    assert_eq!(pr(true), pr(false), "PR optimal marker drawn at NaN");
}

/// Finding 01WBLXkk: the normal-mode QQ sort unwrapped `partial_cmp` and
/// panicked on the first NaN. NaN alone, mixed with finite values and mixed
/// with infinities must all render.
#[test]
fn qq_with_nan_and_infinite_values() {
    let mut mixed_inf = with_nans();
    mixed_inf[1] = f64::INFINITY;
    mixed_inf[2] = f64::NEG_INFINITY;
    for (what, data) in [
        ("mixed", with_nans()),
        ("with infinities", mixed_inf),
        ("only NaN", vec![f64::NAN; 30]),
    ] {
        let plot = QQPlot::new()
            .with_data("g", data.clone())
            .with_data("ok", vec![1.0, 2.0, 3.0]);
        let out = svg(Plot::QQ(plot));
        assert_no_nan(&out, what);
        // Non-finite values are skipped: the plot is the one drawn without them.
        let finite: Vec<f64> = data.into_iter().filter(|v| v.is_finite()).collect();
        let n = finite.len();
        let without = QQPlot::new()
            .with_data("g", finite)
            .with_data("ok", vec![1.0, 2.0, 3.0]);
        assert_eq!(out, svg(Plot::QQ(without)), "{what}");
        assert_eq!(out.matches("<circle").count(), n + 3, "{what}");
    }
}

/// A survival time of +inf or -inf can't be placed on the time axis. Like a
/// NaN time it is dropped everywhere: the curve, censoring ticks, the risk
/// table, the log-rank test and the axis range. The plot must match the one
/// drawn without those rows.
#[test]
fn survival_drops_infinite_times() {
    let times = vec![
        1.0,
        f64::INFINITY,
        2.0,
        3.0,
        f64::NEG_INFINITY,
        4.0,
        f64::NAN,
        5.0,
        6.0,
    ];
    let events = vec![true, true, false, true, true, true, true, false, true];
    let other_t = vec![1.5, 2.5, f64::INFINITY, 3.5, 7.0];
    let other_e = vec![true, false, false, true, true];
    let build = |t: Vec<f64>, e: Vec<bool>, t2: Vec<f64>, e2: Vec<bool>| {
        Plot::Survival(
            SurvivalPlot::new()
                .with_group("a", t, e)
                .with_group("b", t2, e2)
                .with_risk_table(true)
                .with_median_lines(true)
                .with_logrank_pvalue(true)
                .with_legend("group"),
        )
    };
    let keep = |t: &[f64], e: &[bool]| -> (Vec<f64>, Vec<bool>) {
        t.iter()
            .zip(e)
            .filter(|(t, _)| t.is_finite())
            .map(|(&t, &e)| (t, e))
            .unzip()
    };
    let out = svg(build(
        times.clone(),
        events.clone(),
        other_t.clone(),
        other_e.clone(),
    ));
    assert_no_nan(&out, "survival with infinite times");
    let (t1, e1) = keep(&times, &events);
    let (t2, e2) = keep(&other_t, &other_e);
    assert_eq!(out, svg(build(t1, e1, t2, e2)));
}

/// Finding 01JdVHEq: the clustermap dendrograms sorted node depths with
/// `partial_cmp(..).unwrap()`, so a supplied tree whose depths summed to NaN
/// panicked. A NaN length (from an edge list), +inf and -inf on one path
/// (Newick lengths past f64::MAX) and an infinite length must all render.
#[test]
fn clustermap_with_nan_and_infinite_branch_lengths() {
    let n = 25;
    let leaves: Vec<String> = (0..n).map(|i| format!("L{i}")).collect();
    // A caterpillar tree: I0 -> (L0, I1), I1 -> (L1, I2), ...
    let tree = |len: &dyn Fn(usize) -> f64| {
        let mut edges: Vec<(String, String, f64)> = Vec::new();
        for i in 0..n - 1 {
            edges.push((format!("I{i}"), format!("L{i}"), len(i)));
            let next = if i + 1 == n - 1 {
                format!("L{}", n - 1)
            } else {
                format!("I{}", i + 1)
            };
            edges.push((format!("I{i}"), next, len(i)));
        }
        PhyloTree::from_edges(&edges)
    };
    let mut newick = String::from("L0:1");
    for i in 1..n {
        let len = match i {
            3 => "1e400",
            9 => "-1e400",
            _ => "1",
        };
        newick = format!("({newick},L{i}:1):{len}");
    }
    newick.push(';');
    let trees = vec![
        ("NaN edge", tree(&|i| if i == 5 { f64::NAN } else { 1.0 })),
        (
            "inf edge",
            tree(&|i| if i == 5 { f64::INFINITY } else { 1.0 }),
        ),
        ("+inf and -inf", PhyloTree::from_newick(&newick)),
    ];
    for (what, t) in trees {
        let data: Vec<Vec<f64>> = (0..n)
            .map(|r| (0..4).map(|c| (r * c) as f64).collect())
            .collect();
        let row = Clustermap::new()
            .with_data(data.clone())
            .with_row_labels(leaves.clone())
            .with_row_tree(t);
        assert!(svg(Plot::Clustermap(row)).contains("<svg"), "row {what}");
    }
    // The column dendrogram has its own copy of the sort.
    let data: Vec<Vec<f64>> = (0..4)
        .map(|r| (0..n).map(|c| (r * c) as f64).collect())
        .collect();
    let col = Clustermap::new()
        .with_data(data)
        .with_col_labels(leaves.clone())
        .with_col_tree(tree(&|i| if i == 5 { f64::NAN } else { 1.0 }));
    assert!(svg(Plot::Clustermap(col)).contains("<svg"), "col NaN edge");
}
