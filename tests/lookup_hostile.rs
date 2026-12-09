//! Renderers and builders that looked up categories, groups or labels with a
//! linear scan per item, or copied a whole list once per group or row, must
//! finish quickly on inputs where every item is distinct. Each test runs under
//! the hostile-input harness, so a regression fails after 10 seconds (or on
//! the 2 GB memory cap) instead of hanging the test run.

mod hostile;

use kuva::plot::legend::{LegendEntry, LegendShape};
use kuva::plot::{
    BrickPlot, ColorMap, DicePlot, DotPlot, NetworkLayout, NetworkPlot, ParallelPlot, ScatterPlot,
    StripPlot,
};
use kuva::render::brick_pop::BrickPopPlot;
use kuva::render::render::{Primitive, Scene};
use kuva::render::{layout::Layout, plots::Plot, render::render_multiple};

fn scene(plot: Plot) -> Scene {
    let plots = vec![plot];
    let layout = Layout::auto_from_plots(&plots);
    render_multiple(plots, layout)
}

fn circles(scene: &Scene) -> usize {
    scene
        .elements
        .iter()
        .filter(|e| matches!(e, Primitive::Circle { .. }))
        .count()
}

#[test]
fn dot_plot_with_a_distinct_category_per_point() {
    // The builder checked each new category with Vec::contains and the
    // renderer found each point's column and row with position(): about
    // 3 x 10^9 string comparisons each here.
    let n = 80_000;
    let s = hostile::bounded(64 << 20, move || {
        let dp = DotPlot::new().with_data((0..n).map(|i| {
            (
                format!("x{i}"),
                format!("y{i}"),
                1.0 + (i % 5) as f64,
                i as f64,
            )
        }));
        assert_eq!(dp.x_categories.len(), n);
        assert_eq!(dp.y_categories.len(), n);
        scene(Plot::DotPlot(dp))
    });
    assert_eq!(circles(&s), n);
}

#[test]
fn dice_plot_with_a_distinct_category_per_point() {
    let n = 80_000;
    let s = hostile::bounded(64 << 20, move || {
        let dp = DicePlot::new(1)
            .with_points((0..n).map(|i| (format!("x{i}"), format!("y{i}"), vec![0], None, None)));
        assert_eq!(dp.x_categories.len(), n);
        scene(Plot::DicePlot(dp))
    });
    assert!(circles(&s) >= n, "{} circles", circles(&s));
}

#[test]
fn parallel_plot_with_a_group_per_row() {
    // Each row's group index was found by scanning the distinct groups
    // (twice), and each group's mean re-filtered every row.
    let n = 60_000;
    let s = hostile::bounded(64 << 20, move || {
        let mut pp = ParallelPlot::new()
            .with_axis_names(["a", "b", "c"])
            .with_mean(true);
        for i in 0..n {
            pp = pp.with_row_group(format!("g{i}"), [i as f64, (i % 7) as f64, 1.0]);
        }
        scene(Plot::Parallel(pp))
    });
    let paths = s
        .elements
        .iter()
        .filter(|e| matches!(e, Primitive::Path(_)))
        .count();
    // One polyline and one mean line per row.
    assert!(paths >= 2 * n, "{paths} paths");
}

#[test]
fn network_with_a_group_per_node() {
    // Layout, legend collection and the renderer each scanned the groups seen
    // so far once per node.
    let n = 100_000;
    for legend in [false, true] {
        let s = hostile::bounded(64 << 20, move || {
            let mut net = NetworkPlot::new().with_layout(NetworkLayout::Circle);
            for i in 0..n {
                net = net.with_node_group(format!("n{i}"), format!("g{i}"));
            }
            // An explicit node colour still overrides its group's swatch.
            net = net.with_node_color("n7", "#123456");
            if legend {
                net = net.with_legend("groups");
            }
            scene(Plot::Network(net))
        });
        let texts = s
            .elements
            .iter()
            .filter(|e| matches!(e, Primitive::Text { content, .. } if content == "g99999"))
            .count();
        assert_eq!(texts > 0, legend, "legend {legend}");
    }
}

#[test]
fn brick_pop_metric_column_with_many_rows() {
    // Each heatbox recomputed the column's range with a pass over every
    // value: rows x values.
    let n = 100_000;
    let s = hostile::bounded(64 << 20, move || {
        let brick = BrickPlot::new()
            .with_names((0..n).map(|i| format!("a{i}")).collect::<Vec<_>>())
            .with_strigars(vec![("AATGG:A".to_string(), "1A".to_string()); n]);
        BrickPopPlot::new(brick)
            .with_metric(
                "m",
                (0..n).map(|i| Some(i as f64)).collect(),
                ColorMap::Viridis,
            )
            .render(900.0)
    });
    assert!(s.elements.len() > n);
}

#[test]
fn strip_plot_with_tooltip_labels_and_a_group_per_point() {
    // The whole label list was copied once per group.
    let n = 40_000;
    let s = hostile::bounded(64 << 20, move || {
        let mut sp = StripPlot::new();
        for i in 0..n {
            sp = sp.with_group(format!("g{i}"), [i as f64]);
        }
        let sp = sp.with_tooltip_labels((0..n).map(|i| format!("tip{i}")));
        scene(Plot::Strip(sp))
    });
    let has = |t: &str| {
        s.elements
            .iter()
            .any(|e| matches!(e, Primitive::GroupStart { title: Some(x), .. } if x == t))
    };
    assert!(has("tip0") && has("tip39999"));
}

#[test]
fn legend_columns_with_labels_that_wrap_to_many_lines() {
    // The line budget for an explicit column count went up one line at a
    // time, and each step balanced the columns one line at a time too.
    let s = hostile::bounded(64 << 20, || {
        // Four entries of 60,000 lines and one of 30,000, in three columns:
        // the old searches took about 0.2 x 60,000^2 steps for this shape.
        let entries: Vec<LegendEntry> = [60_000, 60_000, 60_000, 60_000, 30_000]
            .into_iter()
            .map(|n| LegendEntry {
                label: "x ".repeat(n),
                color: "#336699".into(),
                shape: LegendShape::Rect,
                dasharray: None,
            })
            .collect();
        let plots = vec![Plot::Scatter(
            ScatterPlot::new().with_data(vec![(0.0, 0.0)]),
        )];
        let layout = Layout::auto_from_plots(&plots)
            .with_legend_entries(entries)
            .with_legend_columns(3)
            .with_legend_wrap(2);
        render_multiple(plots, layout)
    });
    assert!(!s.elements.is_empty());
}
