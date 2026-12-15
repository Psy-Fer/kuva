//! Gridlines and minor ticks on categorical plots (#149), written to
//! `test_outputs/categorical_grid_*.svg` for a visual check.
//!
//! Every plot gets minor ticks and the minor grid turned on. The numeric axis
//! should draw major and minor gridlines; the category axis should draw none.
//! Brick and horizon plots fill the plot area and draw no grid at all.

mod common;
use kuva::backend::svg::SvgBackend;
use kuva::plot::{
    BarPlot, BoxPlot, BrickPlot, ForestPlot, GanttPlot, HorizonPlot, ParetoPlot, PopulationPyramid,
    RaincloudPlot, RidgelinePlot, SlopePlot, StripPlot, ViolinPlot,
};
use kuva::render::{layout::Layout, plots::Plot, render::render_multiple};

/// Count major gridlines (`#cccccc`, width 1) as (vertical, horizontal).
fn major_grid_lines(svg: &str) -> (usize, usize) {
    let attr = |tag: &str, name: &str| -> f64 {
        let key = format!("{name}=\"");
        let start = tag.find(&key).unwrap() + key.len();
        tag[start..].split('"').next().unwrap().parse().unwrap()
    };
    let mut counts = (0, 0);
    for tag in svg.split("<line").skip(1) {
        let tag = tag.split('>').next().unwrap();
        if !tag.contains("stroke=\"#cccccc\"") || !tag.contains("stroke-width=\"1\"") {
            continue;
        }
        if attr(tag, "x1") == attr(tag, "x2") {
            counts.0 += 1;
        } else if attr(tag, "y1") == attr(tag, "y2") {
            counts.1 += 1;
        }
    }
    counts
}

/// Render with minor ticks and the minor grid on, write the SVG, and return
/// the major gridline counts.
fn render(name: &str, title: &str, plot: Plot) -> (usize, usize) {
    let plots = vec![plot];
    let layout = Layout::auto_from_plots(&plots)
        .with_title(title)
        .with_minor_ticks(4)
        .with_show_minor_grid(true);
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    common::write_test_output(format!("test_outputs/categorical_grid_{name}.svg"), &svg).unwrap();
    major_grid_lines(&svg)
}

fn groups() -> Vec<(&'static str, Vec<f64>)> {
    vec![
        ("alpha", vec![1.0, 2.5, 3.1, 4.2, 5.0, 3.3, 2.8, 6.1]),
        ("beta", vec![2.2, 3.4, 4.8, 5.5, 6.9, 4.1, 3.9, 7.4]),
        ("gamma", vec![0.5, 1.8, 2.2, 3.0, 2.6, 1.1, 4.4, 3.7]),
    ]
}

/// Horizontal forms: gridlines run vertically at the x ticks, none between categories.
#[test]
fn horizontal_categorical_plots_grid_on_x_only() {
    let g = groups();

    let mut boxp = BoxPlot::new().with_horizontal(true);
    let mut violin = ViolinPlot::new().with_horizontal(true);
    let mut strip = StripPlot::new().with_horizontal(true);
    let mut rain = RaincloudPlot::new().with_horizontal(true);
    for (label, v) in &g {
        boxp = boxp.with_group(*label, v.clone());
        violin = violin.with_group(*label, v.clone());
        strip = strip.with_group(*label, v.clone());
        rain = rain.with_group(*label, v.clone());
    }
    let mut ridge = RidgelinePlot::new();
    for (label, v) in &g {
        ridge = ridge.with_group(*label, v.clone());
    }

    let cases: Vec<(&str, &str, Plot)> = vec![
        ("box_h", "Horizontal box", boxp.into()),
        ("violin_h", "Horizontal violin", violin.into()),
        ("strip_h", "Horizontal strip", strip.into()),
        ("raincloud_h", "Horizontal raincloud", rain.into()),
        (
            "bar_h",
            "Horizontal bar",
            BarPlot::new()
                .with_bars(vec![("alpha", 12.0), ("beta", 27.0), ("gamma", 18.0)])
                .with_horizontal(true)
                .into(),
        ),
        (
            "pareto_h",
            "Horizontal Pareto",
            ParetoPlot::new()
                .with_categories(vec![("alpha", 40.0), ("beta", 25.0), ("gamma", 10.0)])
                .with_horizontal(true)
                .into(),
        ),
        (
            "forest",
            "Forest",
            ForestPlot::new()
                .with_row("Study A", 0.8, 0.5, 1.1)
                .with_row("Study B", 1.3, 0.9, 1.8)
                .with_row("Study C", 1.0, 0.7, 1.4)
                .into(),
        ),
        (
            "gantt",
            "Gantt",
            GanttPlot::new()
                .with_task("Design", 0.0, 3.0)
                .with_task("Build", 2.0, 7.0)
                .with_task("Test", 6.0, 9.0)
                .into(),
        ),
        (
            "pyramid",
            "Population pyramid",
            PopulationPyramid::new()
                .with_group("0-19", 120.0, 115.0)
                .with_group("20-39", 140.0, 150.0)
                .with_group("40-59", 110.0, 118.0)
                .with_group("60+", 70.0, 90.0)
                .into(),
        ),
        ("ridgeline", "Ridgeline", ridge.into()),
        (
            "slope",
            "Slope",
            SlopePlot::new()
                .with_point("alpha", 3.0, 5.0)
                .with_point("beta", 6.0, 4.0)
                .with_point("gamma", 2.0, 2.5)
                .into(),
        ),
    ];

    for (name, title, plot) in cases {
        let (vertical, horizontal) = render(name, title, plot);
        assert!(vertical > 0, "{name}: no vertical gridlines");
        assert_eq!(horizontal, 0, "{name}: gridlines between categories");
    }
}

/// Vertical forms: gridlines run horizontally at the y ticks, none between categories.
#[test]
fn vertical_categorical_plots_grid_on_y_only() {
    let g = groups();
    let mut boxp = BoxPlot::new();
    let mut violin = ViolinPlot::new();
    for (label, v) in &g {
        boxp = boxp.with_group(*label, v.clone());
        violin = violin.with_group(*label, v.clone());
    }
    let cases: Vec<(&str, &str, Plot)> = vec![
        ("box_v", "Vertical box", boxp.into()),
        ("violin_v", "Vertical violin", violin.into()),
        (
            "bar_baseline",
            "Bars from a -120 dB baseline",
            BarPlot::new()
                .with_bars(vec![("20 Hz", -75.0), ("1 kHz", -42.0), ("10 kHz", -60.0)])
                .with_baseline(-120.0)
                .into(),
        ),
    ];
    for (name, title, plot) in cases {
        let (vertical, horizontal) = render(name, title, plot);
        assert_eq!(vertical, 0, "{name}: gridlines between categories");
        assert!(horizontal > 0, "{name}: no horizontal gridlines");
    }
}

/// Brick and horizon plots draw no grid, even with the minor grid asked for.
#[test]
fn brick_and_horizon_draw_no_grid() {
    let x: Vec<f64> = (0..40).map(|i| i as f64).collect();
    let y: Vec<f64> = x.iter().map(|&t| (t * 0.3).sin() * 5.0).collect();
    let horizon = HorizonPlot::new()
        .with_series("CPU", x.clone(), y.clone())
        .with_series("Memory", x, y.iter().map(|v| -v).collect::<Vec<_>>());
    let brick = BrickPlot::new().with_strigars(vec![
        ("CAG:A".to_string(), "5A".to_string()),
        ("CAG:A".to_string(), "8A".to_string()),
        ("CAG:A".to_string(), "6A".to_string()),
    ]);
    assert_eq!(render("horizon", "Horizon", horizon.into()), (0, 0));
    assert_eq!(render("brick", "Brick", brick.into()), (0, 0));
}

/// Brick x positions are nucleotides, so minor ticks fall on whole positions:
/// with majors every 5, one minor gridline and tick mark per nucleotide.
#[test]
fn brick_minor_ticks_are_whole_nucleotides() {
    let brick = BrickPlot::new().with_strigars(vec![
        ("CAG:A".to_string(), "5A".to_string()),
        ("CAG:A".to_string(), "8A".to_string()),
        ("CAG:A".to_string(), "6A".to_string()),
    ]);
    let plots = vec![Plot::Brick(brick)];
    let layout = Layout::auto_from_plots(&plots)
        .with_minor_ticks(4)
        .with_show_minor_grid(true);
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    // Vertical minor-weight lines: the grid, one per position 1..=25 (the major
    // grid is off for bricks, so major positions get minor lines too).
    let mut xs: Vec<f64> = svg
        .split("<line")
        .skip(1)
        .map(|t| t.split('>').next().unwrap())
        .filter(|t| t.contains("stroke-width=\"0.5\""))
        .filter_map(|t| {
            let x1 = t
                .split("x1=\"")
                .nth(1)?
                .split('"')
                .next()?
                .parse::<f64>()
                .ok()?;
            let x2 = t
                .split("x2=\"")
                .nth(1)?
                .split('"')
                .next()?
                .parse::<f64>()
                .ok()?;
            (x1 == x2).then_some(x1)
        })
        .collect();
    xs.sort_by(f64::total_cmp);
    assert_eq!(xs.len(), 25, "{xs:?}");
    // One gridline per nucleotide: the spacing is a fifth of the gap between
    // the "0" and "5" tick labels.
    let label_x = |text: &str| -> f64 {
        let tag = svg
            .split("<text")
            .find(|t| t.contains(&format!(">{text}</text>")))
            .unwrap();
        tag.split("x=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    let per_nt = (label_x("5") - label_x("0")) / 5.0;
    assert!(
        xs.windows(2).all(|w| (w[1] - w[0] - per_nt).abs() < 0.05),
        "{xs:?}"
    );
}
