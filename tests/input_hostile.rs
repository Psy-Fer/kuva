//! Builder and field values that used to panic or allocate by their size:
//! zero sample and column counts, per-axis indices near `usize::MAX`, heatmap
//! category lists that don't fit the matrix, a hexbin `z` of the wrong length,
//! huge fixed tick precisions, KDE bandwidths that aren't positive, and Sankey
//! node columns near `usize::MAX`.

mod hostile;

use hostile::bounded;
use kuva::backend::svg::SvgBackend;
use kuva::plot::{
    DensityPlot, EcdfPlot, Heatmap, HexbinPlot, JointPlot, LegendEntry, LegendPlot, LegendShape,
    MarginalType, ParallelPlot, RadarPlot, RaincloudPlot, RidgelinePlot, SankeyPlot, SlopePlot,
    SlopeValueFormat, ViolinPlot, ZReduce,
};
use kuva::render::layout::{TickFormat, MAX_FIXED_DECIMALS};
use kuva::render::render::{render_multiple, Scene};
use kuva::render::{layout::Layout, plots::Plot};

fn scene(plot: Plot) -> Scene {
    let plots = vec![plot];
    let layout = Layout::auto_from_plots(&plots);
    render_multiple(plots, layout)
}

fn svg(plot: Plot) -> String {
    SvgBackend.render_scene(&scene(plot))
}

fn warnings(scene: &Scene, code: &str) -> Vec<String> {
    scene
        .warnings
        .iter()
        .filter(|w| w.code == code)
        .map(|w| w.message.clone())
        .collect()
}

// ── ECDF and LegendPlot zero counts ──────────────────────────────────────────

#[test]
fn smooth_ecdf_with_too_few_samples_draws_the_step_curve() {
    let step = svg(Plot::Ecdf(
        EcdfPlot::new().with_data("a", vec![1.0, 2.0, 4.0]),
    ));
    for samples in [0, 1] {
        let out = svg(Plot::Ecdf(
            EcdfPlot::new()
                .with_data("a", vec![1.0, 2.0, 4.0])
                .with_smooth()
                .with_smooth_samples(samples),
        ));
        assert_eq!(out, step, "{samples} samples");
    }
}

#[test]
fn smooth_ecdf_with_a_spread_that_is_not_finite_renders() {
    // Each of these made the automatic bandwidth NaN or infinite, the KDE
    // returned no points, and the smooth branch indexed an empty buffer.
    let cases: Vec<(&str, Vec<f64>)> = vec![
        ("NaN with repeated values", vec![1.0, 1.0, 1.0, f64::NAN]),
        ("NaN with two values", vec![f64::NAN, 2.0]),
        (
            "infinity with repeated values",
            vec![3.0, 3.0, 3.0, f64::INFINITY],
        ),
        ("finite outlier", vec![0.0, 0.0, 0.0, 0.0, 0.0, 1e300]),
    ];
    for (name, data) in cases {
        let out = bounded(64 << 20, move || {
            svg(Plot::Ecdf(
                EcdfPlot::new().with_data("a", data).with_smooth(),
            ))
        });
        assert!(out.contains("<svg"), "{name}");
    }
}

#[test]
fn automatic_bandwidth_is_always_finite_and_positive() {
    for data in [
        vec![1.0, 1.0, 1.0, f64::NAN],
        vec![3.0, 3.0, f64::INFINITY],
        vec![0.0, 0.0, 0.0, 1e300],
        vec![-1e300, 1e300],
    ] {
        let h = kuva::silverman_bandwidth(&data);
        assert!(h.is_finite() && h > 0.0, "{data:?} gave {h}");
    }
}

#[test]
fn legend_plot_with_zero_columns_or_entries_renders() {
    let lp = || {
        let mut lp = LegendPlot::new();
        for i in 0..5 {
            lp = lp.with_entry(LegendEntry {
                label: format!("entry {i}"),
                color: "red".into(),
                shape: LegendShape::Rect,
                dasharray: None,
            });
        }
        lp
    };
    // Zero columns is one column; zero entries is no limit.
    assert_eq!(
        svg(Plot::LegendPlot(lp().with_cols(0))),
        svg(Plot::LegendPlot(lp().with_cols(1)))
    );
    assert_eq!(
        svg(Plot::LegendPlot(lp().with_max_entries(0))),
        svg(Plot::LegendPlot(lp()))
    );
    assert!(svg(Plot::LegendPlot(lp().with_cols(0).with_max_entries(0))).contains("entry 4"));
}

// ── Parallel and radar per-axis indices ───────────────────────────────────────

#[test]
fn per_axis_options_at_huge_indices_are_ignored() {
    let huge = [usize::MAX, usize::MAX - 1, 1_000_000_000_000];
    let svgs = bounded(64 << 20, move || {
        let mut par = ParallelPlot::new()
            .with_axis_names(["a", "b"])
            .with_row([1.0, 2.0])
            .with_row([2.0, 1.0]);
        let mut radar = RadarPlot::new(["a", "b", "c"]).with_series([1.0, 2.0, 3.0]);
        for i in huge {
            par = par.with_invert_axis(i);
            radar = radar.with_axis_range(i, 0.0, 1.0).with_inverted_axis(i);
        }
        par = par.with_inverted_axes(huge);
        radar = radar.with_inverted_axes(huge);
        assert!(par.inverted_axes.is_empty());
        assert!(radar.inverted_axes.is_empty() && radar.axis_ranges.is_empty());
        (svg(Plot::Parallel(par)), svg(Plot::Radar(radar)))
    });
    let plain_par = svg(Plot::Parallel(
        ParallelPlot::new()
            .with_axis_names(["a", "b"])
            .with_row([1.0, 2.0])
            .with_row([2.0, 1.0]),
    ));
    let plain_radar = svg(Plot::Radar(
        RadarPlot::new(["a", "b", "c"]).with_series([1.0, 2.0, 3.0]),
    ));
    assert_eq!(svgs, (plain_par, plain_radar));
}

#[test]
fn per_axis_options_below_the_limit_still_apply() {
    let radar = RadarPlot::new(["a", "b"])
        .with_inverted_axis(1)
        .with_axis_range(0, 0.0, 5.0);
    assert_eq!(radar.inverted_axes, [false, true]);
    assert_eq!(radar.axis_ranges, [Some((0.0, 5.0))]);
    let par = ParallelPlot::new().with_inverted_axes([0, 2]);
    assert_eq!(par.inverted_axes, [true, false, true]);
}

// ── Heatmap categories ────────────────────────────────────────────────────────

fn labels(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn heatmap_categories_with_more_labels_than_the_matrix_render() {
    // Three row labels for two rows, three column labels for two columns.
    let hm = Heatmap::new()
        .with_data(vec![vec![1.0, 2.0], vec![3.0, 4.0]])
        .with_labels(labels(&["r0", "r1", "r2"]), labels(&["c0", "c1", "c2"]))
        .with_y_categories(["r2", "r1", "r0"])
        .with_x_categories(["c2", "c1", "c0"]);
    // r2 has no row, so it's skipped; rows are stored bottom to top. Every
    // row stops at c2, which it doesn't have.
    assert_eq!(hm.data, vec![Vec::<f64>::new(), vec![]]);
    assert!(svg(Plot::Heatmap(hm)).contains("<svg"));
}

#[test]
fn heatmap_x_categories_on_ragged_rows_keep_cells_in_their_columns() {
    let hm = Heatmap::new()
        .with_data(vec![vec![1.0, 2.0, 3.0], vec![4.0], vec![]])
        .with_labels(labels(&["a", "b", "c"]), labels(&["c0", "c1", "c2"]))
        .with_x_categories(["c0", "nope", "c2", "c1"]);
    // The unknown label is skipped; the short rows stop at their first
    // missing column instead of shifting later cells left.
    assert_eq!(hm.data, vec![vec![1.0, 3.0, 2.0], vec![4.0], vec![]]);
    let hm = hm.with_y_categories(["c", "b", "a", "z"]);
    assert!(svg(Plot::Heatmap(hm)).contains("<svg"));
}

#[test]
fn heatmap_categories_on_empty_data_render() {
    let hm = Heatmap::new()
        .with_labels(labels(&["a"]), labels(&["x"]))
        .with_y_categories(["a"])
        .with_x_categories(["x"]);
    assert!(hm.data.is_empty());
    assert!(svg(Plot::Heatmap(hm)).contains("<svg"));
}

// ── Hexbin z length ───────────────────────────────────────────────────────────

#[test]
fn hexbin_z_of_any_length_renders() {
    let x: Vec<f64> = (0..50).map(|i| (i % 7) as f64).collect();
    let y: Vec<f64> = (0..50).map(|i| (i % 5) as f64).collect();
    for reduce in [
        ZReduce::Count,
        ZReduce::Mean,
        ZReduce::Sum,
        ZReduce::Min,
        ZReduce::Max,
        ZReduce::Median,
    ] {
        for z_len in [0, 10, 50, 80] {
            let z: Vec<f64> = (0..z_len).map(|i| i as f64).collect();
            let hb = HexbinPlot::new()
                .with_data(x.clone(), y.clone())
                .with_z(z, reduce.clone())
                .with_colorbar(true);
            let sc = scene(Plot::Hexbin(hb));
            let w = warnings(&sc, "hexbin.z_mismatch");
            let expect_warning = z_len != 50 && !matches!(reduce, ZReduce::Count);
            assert_eq!(
                w.len(),
                usize::from(expect_warning),
                "{reduce:?} {z_len}: {w:?}"
            );
            assert!(SvgBackend.render_scene(&sc).contains("<svg"));
        }
    }
}

#[test]
fn hexbin_points_past_z_are_left_out() {
    // The first 25 points are all at (0, 0); the rest are elsewhere. With z
    // covering only the first 25, the plot matches one with just those points.
    let x: Vec<f64> = (0..50).map(|i| if i < 25 { 0.0 } else { 5.0 }).collect();
    let y = x.clone();
    let z = vec![2.0; 25];
    let short = scene(Plot::Hexbin(
        HexbinPlot::new()
            .with_data(x.clone(), y.clone())
            .with_z(z.clone(), ZReduce::Sum)
            .with_x_range(-1.0, 6.0)
            .with_y_range(-1.0, 6.0),
    ));
    let only_first = scene(Plot::Hexbin(
        HexbinPlot::new()
            .with_data(x[..25].to_vec(), y[..25].to_vec())
            .with_z(z, ZReduce::Sum)
            .with_x_range(-1.0, 6.0)
            .with_y_range(-1.0, 6.0),
    ));
    assert_eq!(
        SvgBackend.render_scene(&short),
        SvgBackend.render_scene(&only_first)
    );
}

// ── Fixed tick and value precision ────────────────────────────────────────────

#[test]
fn huge_fixed_precision_gives_short_labels() {
    for n in [usize::MAX, u16::MAX as usize + 1, 1_000] {
        let label = TickFormat::Fixed(n).format(1.5);
        assert_eq!(label, TickFormat::Fixed(MAX_FIXED_DECIMALS).format(1.5));
        assert!(label.len() <= MAX_FIXED_DECIMALS + 3, "{label}");
    }
    // Ordinary precisions are unchanged.
    assert_eq!(TickFormat::Fixed(2).format(1.23456), "1.23");
    assert_eq!(TickFormat::Fixed(0).format(2.6), "3");

    let plots = vec![Plot::Ecdf(EcdfPlot::new().with_data("a", vec![1.0, 2.0]))];
    let layout = Layout::auto_from_plots(&plots)
        .with_x_tick_format(TickFormat::Fixed(usize::MAX))
        .with_y_tick_format(TickFormat::Fixed(usize::MAX));
    assert!(SvgBackend
        .render_scene(&render_multiple(plots, layout))
        .contains("<svg"));

    let slope = |fmt| {
        svg(Plot::Slope(
            SlopePlot::new()
                .with_point("a", 1.25, 2.5)
                .with_values(true)
                .with_value_format(fmt),
        ))
    };
    assert_eq!(
        slope(SlopeValueFormat::Fixed(usize::MAX)),
        slope(SlopeValueFormat::Fixed(MAX_FIXED_DECIMALS))
    );
}

// ── KDE bandwidth ─────────────────────────────────────────────────────────────

#[test]
fn unusable_bandwidths_fall_back_to_the_automatic_one() {
    let data = vec![1.0, 2.0, 2.5, 3.0, 7.0];
    for bw in [
        -1.0,
        -1e300,
        0.0,
        -0.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let auto = svg(Plot::Density(DensityPlot::new().with_data(data.clone())));
        let given = svg(Plot::Density(
            DensityPlot::new()
                .with_data(data.clone())
                .with_bandwidth(bw),
        ));
        assert_eq!(given, auto, "density, bandwidth {bw}");
        let bounded_density = |b: Option<f64>| {
            let mut d = DensityPlot::new()
                .with_data(data.clone())
                .with_x_range(0.0, 8.0);
            if let Some(b) = b {
                d = d.with_bandwidth(b);
            }
            svg(Plot::Density(d))
        };
        assert_eq!(
            bounded_density(Some(bw)),
            bounded_density(None),
            "bounded density {bw}"
        );

        let violin = |b: Option<f64>| {
            let mut v = ViolinPlot::new().with_group("a", data.clone());
            if let Some(b) = b {
                v = v.with_bandwidth(b);
            }
            svg(Plot::Violin(v))
        };
        assert_eq!(violin(Some(bw)), violin(None), "violin {bw}");

        let ridge = |b: Option<f64>| {
            let mut r = RidgelinePlot::new().with_group("a", data.clone());
            if let Some(b) = b {
                r = r.with_bandwidth(b);
            }
            svg(Plot::Ridgeline(r))
        };
        assert_eq!(ridge(Some(bw)), ridge(None), "ridgeline {bw}");

        let rain = |b: Option<f64>| {
            let mut r = RaincloudPlot::new().with_group("a", data.clone());
            if let Some(b) = b {
                r = r.with_bandwidth(b);
            }
            svg(Plot::Raincloud(r))
        };
        assert_eq!(rain(Some(bw)), rain(None), "raincloud {bw}");

        let joint = |b: Option<f64>| {
            let mut j = JointPlot::new()
                .with_group("a", data.clone(), data.clone(), "red")
                .with_marginal_type(MarginalType::Density);
            if let Some(b) = b {
                j = j.with_bandwidth(b);
            }
            svg(Plot::Joint(j))
        };
        assert_eq!(joint(Some(bw)), joint(None), "joint {bw}");
    }
}

#[test]
fn kde_helpers_return_nothing_for_an_unusable_bandwidth() {
    use kuva::render::render_utils::{simple_kde, simple_kde_reflect};
    for bw in [-1.0, 0.0, f64::NAN, f64::INFINITY] {
        assert!(simple_kde(&[1.0, 2.0, 3.0], bw, 50).is_empty(), "{bw}");
        assert!(
            simple_kde_reflect(&[1.0, 2.0, 3.0], bw, 50, 0.0, 4.0, true, true).is_empty(),
            "{bw}"
        );
    }
    assert_eq!(simple_kde(&[1.0, 2.0, 3.0], 0.5, 50).len(), 50);
}

// ── Sankey node columns ───────────────────────────────────────────────────────

#[test]
fn sankey_columns_near_usize_max_render_in_small_memory() {
    for top in [usize::MAX, usize::MAX - 1, 1 << 40, 1_000] {
        let sc = bounded(16 << 20, move || {
            scene(Plot::Sankey(
                SankeyPlot::new()
                    .with_node_column("a", 0)
                    .with_node_column("b", top)
                    .with_node_column("c", top / 2)
                    .with_link("a", "c", 1.0)
                    .with_link("c", "b", 1.0)
                    .with_link("b", "d", 1.0),
            ))
        });
        let w = warnings(&sc, "sankey.columns_compacted");
        assert_eq!(w.len(), 1, "{top}: {w:?}");
    }
}

#[test]
fn compacted_sankey_columns_keep_their_order() {
    // Columns 0, 10 and 20 for three nodes become 0, 1 and 2: the same
    // diagram as one given those columns directly.
    let diagram = |cols: [usize; 3]| {
        let sc = scene(Plot::Sankey(
            SankeyPlot::new()
                .with_node_column("a", cols[0])
                .with_node_column("b", cols[1])
                .with_node_column("c", cols[2])
                .with_link("a", "b", 2.0)
                .with_link("b", "c", 1.0)
                .with_link("a", "c", 1.0),
        ));
        (
            SvgBackend.render_scene(&sc),
            warnings(&sc, "sankey.columns_compacted").len(),
        )
    };
    let (sparse, warned) = diagram([0, 10, 20]);
    let (dense, not_warned) = diagram([0, 1, 2]);
    assert_eq!(sparse, dense);
    assert_eq!((warned, not_warned), (1, 0));
    // Gaps below the node count are kept as given.
    let (gap, no_warning) = diagram([0, 2, 1]);
    assert_eq!(no_warning, 0);
    assert_ne!(gap, dense);
}

// ── CLI ───────────────────────────────────────────────────────────────────────

#[cfg(feature = "cli")]
fn kuva(args: &[&str], input: &str) -> (Option<i32>, String) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new(env!("CARGO_BIN_EXE_kuva"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[cfg(feature = "cli")]
#[test]
fn cli_scatter_with_an_empty_y_range_is_an_error() {
    let table = "x\ty\n1\t2\n3\t4\n";
    for range in ["5..", "1..1", "3..=4", "..0"] {
        for extra in [&[][..], &["--color-by", "0"][..]] {
            let mut args = vec!["scatter", "--y", range];
            args.extend_from_slice(extra);
            let (code, err) = kuva(&args, table);
            assert_eq!(code, Some(1), "{args:?}: {err}");
            assert!(err.contains("selects no columns"), "{args:?}: {err}");
            assert!(err.contains(range), "{args:?}: {err}");
        }
    }
    let (code, err) = kuva(&["line", "--y", "9.."], table);
    assert_eq!(code, Some(1), "{err}");
}

#[cfg(feature = "cli")]
#[test]
fn cli_rejects_unusable_bandwidths() {
    let table = "v\n1\n2\n2.5\n7\n";
    for cmd in ["density", "violin", "ridgeline", "raincloud"] {
        for bw in ["-1", "0", "nan", "inf", "-inf"] {
            for range in [&[][..], &["--x-min", "0", "--x-max", "8"][..]] {
                if cmd != "density" && !range.is_empty() {
                    continue;
                }
                let mut args = vec![cmd, "--bandwidth", bw];
                args.extend_from_slice(range);
                let (code, err) = kuva(&args, table);
                assert_eq!(code, Some(2), "{args:?}: {err}");
                assert!(
                    err.contains("must be a finite number above 0"),
                    "{args:?}: {err}"
                );
            }
        }
    }
}

#[cfg(feature = "cli")]
#[test]
fn cli_rejects_out_of_range_fixed_tick_precision() {
    let table = "x\ty\tz\n1\t2\t3\n3\t4\t5\n";
    // Only twin-y has a secondary axis.
    for (cmd, flag) in [
        ("scatter", "--x-tick-format"),
        ("scatter", "--y-tick-format"),
        ("twin-y", "--y2-tick-format"),
    ] {
        for value in [
            "fixed:31",
            "fixed:65536",
            "fixed:99999999999999999999999",
            "fixed:-1",
        ] {
            let (code, err) = kuva(&[cmd, flag, value], table);
            assert_eq!(code, Some(2), "{flag} {value}: {err}");
            assert!(err.contains("fixed:N needs N"), "{flag} {value}: {err}");
        }
        let (code, err) = kuva(&[cmd, flag, "fixed:30"], table);
        assert_eq!(code, Some(0), "{flag}: {err}");
    }
}
