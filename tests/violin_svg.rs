mod common;
// use kuva::prelude::*;
use kuva::backend::svg::SvgBackend;
use kuva::plot::ViolinPlot;
use kuva::render::layout::Layout;
use kuva::render::plots::Plot;
use kuva::render::render::render_multiple;

use rand::prelude::*;
use rand_distr::{Distribution, Normal};

#[test]
fn test_violin_groups_svg_output_builder() {
    let violin = ViolinPlot::new()
        .with_group(
            "A",
            vec![
                2.3, 2.5, 2.4, 2.4, 2.4, 2.4, 2.4, 2.4, 2.4, 2.4, 2.4, 2.4, 2.4, 3.1, 1.9,
            ],
        )
        // .with_group("B", vec![2.0, 2.1, 3.5, 3.8, 4.0, 4.2])
        .with_width(0.3)
        .with_color("purple");

    // let x_labels: Vec<String> = boxplot.groups.iter().map(|g| g.label.clone()).collect();

    let plots = vec![Plot::Violin(violin)];

    let layout = Layout::auto_from_plots(&plots)
        .with_title("Viola Plot")
        .with_y_label("kde");
    // .with_x_categories(x_labels);

    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/violin_single_builder.svg", svg.clone()).unwrap();

    // Basic sanity assertion
    assert!(svg.contains("<svg"));
}

#[test]
fn test_violin_random_data() {
    let mut rng = rand::rng();

    // Group A: Normal distribution centered at 0
    let normal = Normal::new(0.0, 1.0).unwrap();
    let a_values: Vec<f64> = (0..2000).map(|_| normal.sample(&mut rng.clone())).collect();

    // Group B: Bimodal distribution about 0
    let normal1 = Normal::new(-2.0, 0.5).unwrap();
    let normal2 = Normal::new(2.0, 0.5).unwrap();
    let b_values: Vec<f64> = (0..1000)
        .map(|_| normal1.sample(&mut rng.clone()))
        .chain((0..1000).map(|_| normal2.sample(&mut rng.clone())))
        .collect();

    // Group C: Right-skewed (exponential-like)
    let c_values: Vec<f64> = (0..2000)
        .map(|_| {
            let u: f64 = rng.random();
            -(1.0 - u).ln() * 1.5 // inverse CDF for exponential
        })
        .collect();

    let violin = ViolinPlot::new()
        .with_group("Normal", a_values)
        .with_group("Bimodal", b_values)
        .with_group("Skewed", c_values)
        .with_color("purple")
        .with_width(0.8);

    let plots = vec![Plot::Violin(violin)];

    let layout = Layout::auto_from_plots(&plots)
        .with_title("Viola Plots")
        .with_y_label("kde");

    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/violin_groups_builder.svg", svg.clone()).unwrap();

    // Basic sanity assertion
    assert!(svg.contains("<svg"));
}

#[test]
fn test_violin_silverman_auto() {
    let mut rng = rand::rng();
    let normal = Normal::new(0.0, 1.0).unwrap();
    let values: Vec<f64> = (0..500).map(|_| normal.sample(&mut rng)).collect();

    let violin = ViolinPlot::new()
        .with_group("Auto", values)
        .with_color("steelblue")
        .with_width(0.8);

    let plots = vec![Plot::Violin(violin)];
    let layout = Layout::auto_from_plots(&plots).with_title("Auto Bandwidth");
    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/violin_silverman_auto.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
    assert!(svg.contains("<path"));
}

#[test]
fn test_violin_manual_bandwidth() {
    let mut rng = rand::rng();
    let normal = Normal::new(0.0, 1.0).unwrap();
    let values: Vec<f64> = (0..300).map(|_| normal.sample(&mut rng)).collect();

    let violin = ViolinPlot::new()
        .with_group("Manual", values)
        .with_color("coral")
        .with_width(0.8)
        .with_bandwidth(0.5);

    let plots = vec![Plot::Violin(violin)];
    let layout = Layout::auto_from_plots(&plots).with_title("Manual Bandwidth 0.5");
    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/violin_manual_bandwidth.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
}

#[test]
fn test_violin_degenerate_constant() {
    // All identical values — previously caused step=0 and NaN x-values
    let values: Vec<f64> = vec![5.0; 50];

    let violin = ViolinPlot::new()
        .with_group("Constant", values)
        .with_color("green")
        .with_width(0.8);

    let plots = vec![Plot::Violin(violin)];
    let layout = Layout::auto_from_plots(&plots).with_title("Degenerate Constant");
    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/violin_degenerate_constant.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
}

#[test]
fn test_violin_group_colors_full() {
    let violin = ViolinPlot::new()
        .with_group("A", vec![1.0, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0])
        .with_group("B", vec![2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5])
        .with_group("C", vec![3.0, 3.2, 3.8, 4.0, 4.2, 4.8, 5.0, 5.8])
        .with_color("black")
        .with_group_colors(["steelblue", "tomato", "seagreen"])
        .with_width(0.8);

    let plots = vec![Plot::Violin(violin)];
    let layout = Layout::auto_from_plots(&plots).with_title("Per-group Colors");
    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/violin_group_colors_full.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
    assert!(svg.contains("steelblue") || svg.contains("#4682b4"));
    assert!(svg.contains("tomato") || svg.contains("#ff6347"));
    assert!(svg.contains("seagreen") || svg.contains("#2e8b57"));
}

#[test]
fn test_violin_group_colors_partial() {
    // Only 1 color provided for 3 groups — groups B and C fall back to "black"
    let violin = ViolinPlot::new()
        .with_group("A", vec![1.0, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0])
        .with_group("B", vec![2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5])
        .with_group("C", vec![3.0, 3.2, 3.8, 4.0, 4.2, 4.8, 5.0, 5.8])
        .with_color("black")
        .with_group_colors(["tomato"])
        .with_width(0.8);

    let plots = vec![Plot::Violin(violin)];
    let layout = Layout::auto_from_plots(&plots).with_title("Partial Per-group Colors");
    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/violin_group_colors_partial.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
    assert!(svg.contains("tomato") || svg.contains("#ff6347"));
    // Fallback color must appear for the uncolored groups
    assert!(svg.contains("black"));
}

#[test]
fn test_violin_single_value() {
    let violin = ViolinPlot::new()
        .with_group("Single", vec![std::f64::consts::PI])
        .with_color("orange")
        .with_width(0.8);

    let plots = vec![Plot::Violin(violin)];
    let layout = Layout::auto_from_plots(&plots).with_title("Single Value");
    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/violin_single_value.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
}

#[test]
fn test_violin_horizontal() {
    let plot = ViolinPlot::new()
        .with_group("Alpha", vec![1.0, 2.0, 2.5, 3.0, 3.5, 4.0, 5.0])
        .with_group("Beta", vec![3.0, 4.0, 4.5, 5.0, 5.5, 6.0, 7.0])
        .with_group("Gamma", vec![5.0, 6.0, 6.5, 7.0, 7.5, 8.0, 9.0])
        .with_color("steelblue")
        .with_horizontal(true);

    let plots = vec![Plot::Violin(plot)];
    let layout = Layout::auto_from_plots(&plots)
        .with_title("Horizontal Violin Plot")
        .with_x_label("Value")
        .with_y_label("Group");
    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/violin_horizontal.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
    assert!(svg.contains("Alpha"));
    assert!(svg.contains("Beta"));
    assert!(svg.contains("Gamma"));
}

// ── Split violin ──────────────────────────────────────────────────────────────

#[test]
fn test_violin_split_vertical() {
    let plot = ViolinPlot::new()
        .with_group("Mon", vec![4.1, 5.0, 5.3, 5.8, 6.2, 7.0, 5.5, 4.8])
        .with_split_group(vec![5.5, 6.1, 6.4, 7.2, 7.8, 8.5, 6.9, 7.0])
        .with_group("Tue", vec![3.5, 4.5, 4.8, 5.2, 5.6, 6.1, 4.9, 4.2])
        .with_split_group(vec![6.0, 6.6, 6.9, 7.5, 8.0, 8.8, 7.2, 7.4])
        .with_split(true)
        .with_color("steelblue")
        .with_split_color("tomato")
        .with_legend("Male")
        .with_split_legend("Female");

    let plots = vec![Plot::Violin(plot)];
    let layout = Layout::auto_from_plots(&plots)
        .with_title("Split Violin Plot")
        .with_x_label("Day")
        .with_y_label("Value");
    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/violin_split_vertical.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
    assert!(svg.contains("steelblue") || svg.contains("#4682b4"));
    assert!(svg.contains("tomato") || svg.contains("#ff6347"));
    assert!(svg.contains("Male"));
    assert!(svg.contains("Female"));
    // 2 categories x 2 halves = 4 violin path shapes
    let path_count = svg.matches("<path").count();
    assert!(
        path_count >= 4,
        "expected at least 4 violin half-paths, got {path_count}"
    );
}

#[test]
fn test_violin_split_horizontal() {
    let plot = ViolinPlot::new()
        .with_group("Alpha", vec![1.0, 2.0, 2.5, 3.0, 3.5, 4.0, 5.0])
        .with_split_group(vec![3.0, 4.0, 4.5, 5.0, 5.5, 6.0, 7.0])
        .with_group("Beta", vec![2.0, 3.0, 3.5, 4.0, 4.5, 5.0, 6.0])
        .with_split_group(vec![4.0, 5.0, 5.5, 6.0, 6.5, 7.0, 8.0])
        .with_split(true)
        .with_horizontal(true)
        .with_color("seagreen")
        .with_split_color("gold");

    let plots = vec![Plot::Violin(plot)];
    let layout = Layout::auto_from_plots(&plots)
        .with_title("Split Violin Plot (Horizontal)")
        .with_x_label("Value")
        .with_y_label("Group");
    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/violin_split_horizontal.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
    assert!(svg.contains("Alpha"));
    assert!(svg.contains("Beta"));
}

#[test]
fn test_violin_split_missing_pair_skips_gracefully() {
    // Only one split_group provided for two groups — the second category
    // should render its primary half only, without panicking.
    let plot = ViolinPlot::new()
        .with_group("A", vec![1.0, 2.0, 3.0, 4.0, 5.0])
        .with_split_group(vec![2.0, 3.0, 4.0, 5.0, 6.0])
        .with_group("B", vec![3.0, 4.0, 5.0, 6.0, 7.0])
        .with_split(true);

    let plots = vec![Plot::Violin(plot)];
    let layout = Layout::auto_from_plots(&plots).with_title("Split Violin, Unpaired Category");
    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/violin_split_unpaired.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
}

/// `(x1, y1, x2, y2, dashed)` of every `<line>` stroked in `stroke`.
fn lines_in(svg: &str, stroke: &str) -> Vec<(f64, f64, f64, f64, bool)> {
    svg.split("<line ")
        .skip(1)
        .map(|l| l.split("/>").next().unwrap_or(""))
        .filter(|l| l.contains(&format!("stroke=\"{stroke}\"")))
        .filter_map(|l| {
            let a = |n: &str| -> Option<f64> {
                l.split(&format!("{n}=\""))
                    .nth(1)?
                    .split('"')
                    .next()?
                    .parse()
                    .ok()
            };
            Some((
                a("x1")?,
                a("y1")?,
                a("x2")?,
                a("y2")?,
                l.contains("stroke-dasharray"),
            ))
        })
        .collect()
}

/// Set A: `with_quantiles` draws a line across the violin at each quantile of the
/// finite values: the median solid, the others dashed, in white on the default
/// black fill.
#[test]
fn violin_quantile_lines() {
    use kuva::render::layout::ComputedLayout;
    // Finite values 1..=9: quartiles 3, 5, 7. NaN and infinity are left out.
    let mut values: Vec<f64> = (1..=9).map(|v| v as f64).collect();
    values.extend([f64::NAN, f64::INFINITY]);
    for horizontal in [false, true] {
        let make = || {
            ViolinPlot::new()
                .with_group("a", values.clone())
                .with_horizontal(horizontal)
        };
        let plots = vec![Plot::Violin(
            make().with_quantiles([0.25, 0.5, 0.75, 1.5, -0.1]),
        )];
        let layout = Layout::auto_from_plots(&plots);
        let computed = ComputedLayout::from_layout(&layout);
        let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
        if !horizontal {
            common::write_test_output("test_outputs/violin_quantiles.svg", &svg).unwrap();
        }
        let mut lines = lines_in(&svg, "#ffffff");
        assert_eq!(lines.len(), 3, "out-of-range quantiles dropped: {lines:?}");
        let at = |l: &(f64, f64, f64, f64, bool)| if horizontal { l.0 } else { l.1 };
        lines.sort_by(|a, b| at(a).total_cmp(&at(b)));
        if !horizontal {
            lines.reverse(); // pixel y grows downward
        }
        let centre = if horizontal {
            computed.map_y(1.0)
        } else {
            computed.map_x(1.0)
        };
        for (line, (value, dashed)) in lines.iter().zip([(3.0, true), (5.0, false), (7.0, true)]) {
            let (want, along, a, b) = if horizontal {
                (computed.map_x(value), line.0, line.1, line.3)
            } else {
                (computed.map_y(value), line.1, line.0, line.2)
            };
            assert!(
                (along - want).abs() < 0.02,
                "line at {along}, want {want} ({value})"
            );
            assert_eq!(line.4, dashed, "{value}: median solid, others dashed");
            // Symmetric about the violin's centre line, and of some width.
            assert!(((a + b) / 2.0 - centre).abs() < 0.02, "{line:?}");
            assert!((a - b).abs() > 5.0, "{line:?}");
        }

        let plain = vec![Plot::Violin(make())];
        let layout = Layout::auto_from_plots(&plain);
        let svg = SvgBackend.render_scene(&render_multiple(plain, layout));
        assert!(lines_in(&svg, "#ffffff").is_empty(), "no lines by default");
    }
}

/// A pale fill gets black lines; a split violin gets lines on each half only.
#[test]
fn violin_quantile_lines_colour_and_split() {
    let values: Vec<f64> = (1..=9).map(|v| v as f64).collect();
    let render = |v: ViolinPlot| {
        let plots = vec![Plot::Violin(v)];
        let layout = Layout::auto_from_plots(&plots);
        SvgBackend.render_scene(&render_multiple(plots, layout))
    };
    let pale = render(
        ViolinPlot::new()
            .with_group("a", values.clone())
            .with_color("#f0f0f0")
            .with_quantiles([0.5]),
    );
    let pale_plain = render(
        ViolinPlot::new()
            .with_group("a", values.clone())
            .with_color("#f0f0f0"),
    );
    // Axes and ticks are black too, so count the extra black lines.
    assert_eq!(
        lines_in(&pale, "#000000").len(),
        lines_in(&pale_plain, "#000000").len() + 1
    );

    let split = render(
        ViolinPlot::new()
            .with_group("a", values.clone())
            .with_color("#000000")
            .with_split(true)
            .with_split_group(values.iter().map(|v| v + 2.0).collect::<Vec<_>>())
            .with_split_color("#f0f0f0")
            .with_quantiles([0.25, 0.5, 0.75]),
    );
    common::write_test_output("test_outputs/violin_quantiles_split.svg", &split).unwrap();
    let left = lines_in(&split, "#ffffff");
    assert_eq!(left.len(), 3, "{split}");
    let centre = left[0].2;
    // The right half's black lines: the ones starting at the centre (axes don't).
    let right: Vec<_> = lines_in(&split, "#000000")
        .into_iter()
        .filter(|l| (l.0 - centre).abs() < 0.02 && (l.1 - l.3).abs() < 1e-9)
        .collect();
    assert_eq!(right.len(), 3, "{split}");
    // Every left line ends at the shared centre line and every right line starts there.
    assert!(left.iter().all(|l| (l.2 - centre).abs() < 0.02 && l.0 < l.2));
    assert!(right.iter().all(|l| l.0 < l.2));
    // Two dashed quartile lines and a solid median on each half.
    for half in [&left, &right] {
        assert_eq!(half.iter().filter(|l| l.4).count(), 2);
    }
    // Medians 5 and 7: different heights.
    let median = |h: &Vec<(f64, f64, f64, f64, bool)>| h.iter().find(|l| !l.4).unwrap().1;
    assert!((median(&left) - median(&right)).abs() > 1.0);
}

/// NaN and infinite values are left out of the density curve and the range.
#[test]
fn violin_ignores_non_finite_values() {
    let clean: Vec<f64> = (1..=9).map(|v| v as f64).collect();
    let mut dirty = clean.clone();
    dirty.extend([f64::NAN, f64::INFINITY, f64::NEG_INFINITY]);
    let render = |v: Vec<f64>| {
        let plots = vec![Plot::Violin(ViolinPlot::new().with_group("a", v))];
        let layout = Layout::auto_from_plots(&plots);
        SvgBackend.render_scene(&render_multiple(plots, layout))
    };
    assert_eq!(render(clean), render(dirty));
    let only_nan = Plot::Violin(ViolinPlot::new().with_group("a", vec![f64::NAN]));
    assert_eq!(only_nan.bounds(), None);
}
