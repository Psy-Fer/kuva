mod common;
use kuva::backend::svg::SvgBackend;
use kuva::plot::BoxPlot;
use kuva::render::layout::Layout;
use kuva::render::plots::Plot;
use kuva::render::render::render_multiple;

#[test]
fn test_boxplot_groups_svg_output_builder() {
    let boxplot = BoxPlot::new()
        .with_group("A", vec![1.0, 2.0, 2.5, 3.0, 4.0, 5.0])
        .with_group("B", vec![2.0, 2.1, 3.5, 3.8, 4.0, 4.2])
        .with_color("darkred");

    // let x_labels: Vec<String> = boxplot.groups.iter().map(|g| g.label.clone()).collect();

    let plots = vec![Plot::Box(boxplot)];

    let layout = Layout::auto_from_plots(&plots)
        .with_title("Box Plot")
        .with_y_label("Values");
    // .with_x_categories(x_labels);

    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/boxplot_groups_builder.svg", svg.clone()).unwrap();

    // Basic sanity assertion
    assert!(svg.contains("<svg"));
}

#[test]
fn test_boxplot_svg_output_builder() {
    let boxplot = BoxPlot::new()
        .with_group("A", vec![1.0, 2.0, 2.5, 3.0, 4.0, 5.0])
        .with_color("darkred");

    let plots = vec![Plot::Box(boxplot)];

    let layout = Layout::auto_from_plots(&plots)
        .with_title("Box Plot")
        .with_y_label("Values");

    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/boxplot_builder.svg", svg.clone()).unwrap();

    // Basic sanity assertion
    assert!(svg.contains("<svg"));
}

#[test]
fn test_boxplot_group_colors_full() {
    let boxplot = BoxPlot::new()
        .with_group("A", vec![1.0, 2.0, 2.5, 3.0, 4.0, 5.0])
        .with_group("B", vec![2.0, 2.1, 3.5, 3.8, 4.0, 4.2])
        .with_group("C", vec![3.0, 3.5, 4.0, 4.5, 5.0, 5.5])
        .with_color("black")
        .with_group_colors(["steelblue", "tomato", "seagreen"]);

    let plots = vec![Plot::Box(boxplot)];
    let layout = Layout::auto_from_plots(&plots).with_title("Per-group Colors");
    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/boxplot_group_colors_full.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
    // Each group color must appear; the fallback "black" must not be used as a fill
    assert!(svg.contains("steelblue") || svg.contains("#4682b4"));
    assert!(svg.contains("tomato") || svg.contains("#ff6347"));
    assert!(svg.contains("seagreen") || svg.contains("#2e8b57"));
}

#[test]
fn test_boxplot_group_colors_partial() {
    // Only 1 color provided for 3 groups — groups B and C fall back to "black"
    let boxplot = BoxPlot::new()
        .with_group("A", vec![1.0, 2.0, 2.5, 3.0, 4.0, 5.0])
        .with_group("B", vec![2.0, 2.1, 3.5, 3.8, 4.0, 4.2])
        .with_group("C", vec![3.0, 3.5, 4.0, 4.5, 5.0, 5.5])
        .with_color("black")
        .with_group_colors(["tomato"]);

    let plots = vec![Plot::Box(boxplot)];
    let layout = Layout::auto_from_plots(&plots).with_title("Partial Per-group Colors");
    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/boxplot_group_colors_partial.svg", svg.clone())
        .unwrap();

    assert!(svg.contains("<svg"));
    assert!(svg.contains("tomato") || svg.contains("#ff6347"));
    // Fallback color must appear for the uncolored groups
    assert!(svg.contains("black"));
}

#[test]
fn test_boxplot_horizontal() {
    let plot = BoxPlot::new()
        .with_group("Alpha", vec![1.0, 2.0, 3.0, 4.0, 5.0])
        .with_group("Beta", vec![2.0, 3.5, 4.0, 4.5, 6.0])
        .with_group("Gamma", vec![3.0, 4.0, 5.0, 6.0, 8.0])
        .with_color("steelblue")
        .with_horizontal(true);

    let plots = vec![Plot::Box(plot)];
    let layout = Layout::auto_from_plots(&plots)
        .with_title("Horizontal Box Plot")
        .with_x_label("Value")
        .with_y_label("Group");
    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/boxplot_horizontal.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
    // Groups should appear as y-axis tick labels
    assert!(svg.contains("Alpha"));
    assert!(svg.contains("Beta"));
    assert!(svg.contains("Gamma"));
}

// ── Notch ─────────────────────────────────────────────────────────────────────

#[test]
fn test_boxplot_notch_vertical() {
    let plot = BoxPlot::new()
        .with_group("Control", vec![4.1, 5.0, 5.3, 5.8, 6.2, 7.0, 5.5, 4.8, 6.5])
        .with_group("Treated", vec![5.5, 6.1, 6.4, 7.2, 7.8, 8.5, 6.9, 7.0, 7.5])
        .with_color("steelblue")
        .with_notch(true);

    let plots = vec![Plot::Box(plot)];
    let layout = Layout::auto_from_plots(&plots)
        .with_title("Notched Box Plot")
        .with_y_label("Value");
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    common::write_test_output("test_outputs/boxplot_notch_vertical.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
    // Notched boxes render as a <path>, not a plain <rect>, for the box body.
    assert!(svg.contains("<path"));
}

#[test]
fn test_boxplot_notch_horizontal() {
    let plot = BoxPlot::new()
        .with_group("Alpha", vec![1.0, 2.0, 3.0, 4.0, 5.0, 3.5, 2.5])
        .with_group("Beta", vec![2.0, 3.5, 4.0, 4.5, 6.0, 3.0, 5.0])
        .with_color("seagreen")
        .with_notch(true)
        .with_horizontal(true);

    let plots = vec![Plot::Box(plot)];
    let layout = Layout::auto_from_plots(&plots)
        .with_title("Notched Box Plot (Horizontal)")
        .with_x_label("Value")
        .with_y_label("Group");
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    common::write_test_output("test_outputs/boxplot_notch_horizontal.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
    assert!(svg.contains("<path"));
}

#[test]
fn test_boxplot_notch_small_n_clamped() {
    // With only 2 points, IQR is small and n is tiny — the notch half-width
    // formula could exceed the hinge-to-median distance. Must not panic or
    // produce a self-intersecting/inverted polygon; just render something sane.
    let plot = BoxPlot::new()
        .with_group("Tiny", vec![1.0, 100.0])
        .with_color("tomato")
        .with_notch(true);

    let plots = vec![Plot::Box(plot)];
    let layout = Layout::auto_from_plots(&plots).with_title("Notch Clamping (n=2)");
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    common::write_test_output("test_outputs/boxplot_notch_clamped.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
}

/// Flatten a single `<path d="...">`'s numeric coordinates in order,
/// stripping the `M`/`L`/`Z` command letters.
fn extract_first_path_coords(svg: &str) -> Vec<f64> {
    let start = svg.find("<path d=\"").expect("no <path> in svg") + "<path d=\"".len();
    let end = svg[start..].find('"').unwrap() + start;
    svg[start..end]
        .split(' ')
        .filter(|s| !s.is_empty() && *s != "M" && *s != "L" && *s != "Z")
        .map(|s| s.parse::<f64>().expect("non-numeric path token"))
        .collect()
}

#[test]
fn test_boxplot_notch_default_depth_does_not_reach_center() {
    // Regression test for the "notch cuts all the way to the middle" bug —
    // default notch_depth (0.3) must stop well short of the box's horizontal
    // center, not collapse into a full bowtie.
    let plot = BoxPlot::new()
        .with_group("A", vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0])
        .with_color("steelblue")
        .with_notch(true);

    let plots = vec![Plot::Box(plot)];
    let layout = Layout::auto_from_plots(&plots).with_title("Default Notch Depth");
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    common::write_test_output("test_outputs/boxplot_notch_default_depth.svg", svg.clone()).unwrap();

    let coords = extract_first_path_coords(&svg);
    // Path point order: (x0,yq3) (x1,yq3) (x1,ynt) (pinch_right,ymed) ...
    let x0 = coords[0];
    let x1 = coords[2];
    let pinch_right = coords[6];
    let xmid = (x0 + x1) / 2.0;

    assert!(
        pinch_right > xmid + 1.0,
        "default notch_depth should stop well short of center: pinch_right={pinch_right:.2}, xmid={xmid:.2}"
    );
}

#[test]
fn test_boxplot_notch_depth_one_reaches_center() {
    // `.with_notch_depth(1.0)` restores the old full-bowtie behavior — the
    // pinch point should land exactly on the box's horizontal center.
    let plot = BoxPlot::new()
        .with_group("A", vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0])
        .with_color("steelblue")
        .with_notch(true)
        .with_notch_depth(1.0);

    let plots = vec![Plot::Box(plot)];
    let layout = Layout::auto_from_plots(&plots).with_title("Notch Depth = 1.0");
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    common::write_test_output("test_outputs/boxplot_notch_depth_full.svg", svg.clone()).unwrap();

    let coords = extract_first_path_coords(&svg);
    let x0 = coords[0];
    let x1 = coords[2];
    let pinch_right = coords[6];
    let xmid = (x0 + x1) / 2.0;

    assert!(
        (pinch_right - xmid).abs() < 0.1,
        "notch_depth=1.0 should pinch exactly to center: pinch_right={pinch_right:.2}, xmid={xmid:.2}"
    );
}

#[test]
fn test_boxplot_notch_width_scales_vertical_span() {
    let base_data = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 5.5, 4.5];

    let narrow = BoxPlot::new()
        .with_group("A", base_data.clone())
        .with_notch(true)
        .with_notch_width(0.2);
    let wide = BoxPlot::new()
        .with_group("A", base_data)
        .with_notch(true)
        .with_notch_width(0.9);

    let narrow_plots = vec![Plot::Box(narrow)];
    let narrow_layout = Layout::auto_from_plots(&narrow_plots).with_title("Narrow Notch Width");
    let narrow_svg = SvgBackend.render_scene(&render_multiple(narrow_plots, narrow_layout));
    common::write_test_output(
        "test_outputs/boxplot_notch_width_narrow.svg",
        narrow_svg.clone(),
    )
    .unwrap();

    let wide_plots = vec![Plot::Box(wide)];
    let wide_layout = Layout::auto_from_plots(&wide_plots).with_title("Wide Notch Width");
    let wide_svg = SvgBackend.render_scene(&render_multiple(wide_plots, wide_layout));
    common::write_test_output(
        "test_outputs/boxplot_notch_width_wide.svg",
        wide_svg.clone(),
    )
    .unwrap();

    // Point order: (x0,yq3) (x1,yq3) (x1,y_notch_top) (pinch_right,ymed) ...
    // — y_notch_top is coords[5], ymed is coords[7]. The notch's vertical
    // half-span is the distance from the median line to the notch's flare
    // point, not from the notch to the box's own top edge.
    let narrow_coords = extract_first_path_coords(&narrow_svg);
    let wide_coords = extract_first_path_coords(&wide_svg);
    let narrow_notch_top = narrow_coords[5];
    let narrow_ymed = narrow_coords[7];
    let wide_notch_top = wide_coords[5];
    let wide_ymed = wide_coords[7];

    let narrow_span = (narrow_notch_top - narrow_ymed).abs();
    let wide_span = (wide_notch_top - wide_ymed).abs();

    assert!(
        wide_span > narrow_span,
        "notch_width=0.9 should produce a taller notch than notch_width=0.2: \
         narrow_span={narrow_span:.2}, wide_span={wide_span:.2}"
    );
}

/// Centres `(cx, cy)` of the diamond markers filled with `fill`, read from their path:
/// `M cx,cy-s L cx+s,cy ...`.
fn diamond_centres(svg: &str, fill: &str) -> Vec<(f64, f64)> {
    svg.split("<path d=\"M")
        .skip(1)
        .map(|p| p.split("/>").next().unwrap_or(""))
        .filter(|p| p.contains(&format!("fill=\"{fill}\"")))
        .filter_map(|p| {
            let d = p.split('"').next()?;
            let mut pts = d.split(" L").map(|pt| {
                let mut xy = pt.trim().trim_end_matches(" Z").split(',');
                (
                    xy.next()?.parse::<f64>().ok()?,
                    xy.next()?.parse::<f64>().ok()?,
                )
                    .into()
            });
            let first: Option<(f64, f64)> = pts.next()?;
            let second: Option<(f64, f64)> = pts.next()?;
            Some((first?.0, second?.1))
        })
        .collect()
}

/// Set A: `with_show_mean` marks each group's mean (of its finite values) with a
/// diamond, here well above the median of a skewed group.
#[test]
fn box_mean_marker_sits_at_the_mean() {
    use kuva::render::layout::ComputedLayout;
    for horizontal in [false, true] {
        let make = |show: bool| {
            BoxPlot::new()
                .with_group("skewed", vec![1.0, 2.0, 3.0, 4.0, 20.0])
                .with_group("with NaN", vec![2.0, f64::NAN, 4.0, 6.0])
                .with_color("#336699")
                .with_horizontal(horizontal)
                .with_show_mean(show)
        };
        let plots = vec![Plot::Box(make(true))];
        let layout = Layout::auto_from_plots(&plots);
        let computed = ComputedLayout::from_layout(&layout);
        let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
        if !horizontal {
            common::write_test_output("test_outputs/boxplot_show_mean.svg", &svg).unwrap();
        }

        let inner = diamond_centres(&svg, "#ffffff");
        let edge = diamond_centres(&svg, "#336699");
        assert_eq!(inner.len(), 2, "one diamond per group: {svg}");
        assert_eq!(edge.len(), 2, "each with an edge in the box colour");
        // Means: 30 / 5 = 6, and (2 + 4 + 6) / 3 = 4 with the NaN left out.
        for (k, mean) in [(0, 6.0), (1, 4.0)] {
            let (cx, cy) = inner[k];
            let cat = k as f64 + 1.0;
            let (want_x, want_y) = if horizontal {
                (computed.map_x(mean), computed.map_y(cat))
            } else {
                (computed.map_x(cat), computed.map_y(mean))
            };
            assert!(
                (cx - want_x).abs() < 0.02 && (cy - want_y).abs() < 0.02,
                "horizontal={horizontal} group {k}: ({cx}, {cy}), want ({want_x}, {want_y})"
            );
        }

        let off = SvgBackend.render_scene(&render_multiple(
            vec![Plot::Box(make(false))],
            Layout::auto_from_plots(&[Plot::Box(make(false))]),
        ));
        assert!(
            diamond_centres(&off, "#ffffff").is_empty(),
            "off by default"
        );
    }
}

/// The axis range takes in the mean when it is shown: here the fences are both 0
/// and the mean is 200.
#[test]
fn box_range_includes_a_shown_mean() {
    let make = |show: bool| {
        Plot::Box(
            BoxPlot::new()
                .with_group("a", vec![0.0, 0.0, 0.0, 0.0, 1000.0])
                .with_show_mean(show),
        )
    };
    let (_, (_, hi)) = make(true).bounds().unwrap();
    assert!(hi >= 200.0, "range should reach the mean: {hi}");
    let (_, (_, hi_off)) = make(false).bounds().unwrap();
    assert!(hi_off < 200.0, "no mean, no extension: {hi_off}");
}

/// NaN and infinite values are left out of the box statistics and the range.
#[test]
fn box_ignores_non_finite_values() {
    let clean = BoxPlot::new().with_group("a", vec![1.0, 2.0, 3.0, 4.0, 5.0]);
    let dirty = BoxPlot::new().with_group(
        "a",
        vec![
            1.0,
            f64::NAN,
            2.0,
            3.0,
            f64::INFINITY,
            4.0,
            5.0,
            f64::NEG_INFINITY,
        ],
    );
    let render = |b: BoxPlot| {
        let plots = vec![Plot::Box(b)];
        let layout = Layout::auto_from_plots(&plots);
        SvgBackend.render_scene(&render_multiple(plots, layout))
    };
    assert_eq!(
        Plot::Box(BoxPlot::new().with_group("a", vec![1.0, 2.0, 3.0, 4.0, 5.0])).bounds(),
        Plot::Box(BoxPlot::new().with_group(
            "a",
            vec![
                1.0,
                f64::NAN,
                2.0,
                3.0,
                f64::INFINITY,
                4.0,
                5.0,
                f64::NEG_INFINITY
            ],
        ))
        .bounds()
    );
    assert_eq!(render(clean), render(dirty), "same drawing");
    let only_nan = Plot::Box(BoxPlot::new().with_group("a", vec![f64::NAN]));
    assert_eq!(only_nan.bounds(), None);
}

/// `(cx, cy, r)` of the open circles (fill none) stroked in `stroke`.
fn open_circles(svg: &str, stroke: &str) -> Vec<(f64, f64, f64)> {
    svg.split("<circle ")
        .skip(1)
        .map(|c| c.split("/>").next().unwrap_or(""))
        .filter(|c| c.contains("fill=\"none\"") && c.contains(&format!("stroke=\"{stroke}\"")))
        .filter_map(|c| {
            let attr = |n: &str| -> Option<f64> {
                c.split(&format!("{n}=\""))
                    .nth(1)?
                    .split('"')
                    .next()?
                    .parse()
                    .ok()
            };
            Some((attr("cx")?, attr("cy")?, attr("r")?))
        })
        .collect()
}

/// Set A: `with_show_outliers` draws the values beyond the fences as open circles
/// and the axis range covers them.
#[test]
fn box_outliers_are_drawn_and_in_range() {
    use kuva::render::layout::ComputedLayout;
    // Q1 2.5, Q3 4, IQR 1.5, fences 0.25 to 6.25. Outliers -4, 7 and 30; 7 is
    // inside a 3 x IQR fence, so it pins the 1.5 factor.
    let values = vec![-4.0, 2.0, 2.5, 3.0, 3.0, 3.5, 4.0, 7.0, 30.0];
    for horizontal in [false, true] {
        let make = || {
            BoxPlot::new()
                .with_group("a", values.clone())
                .with_color("#336699")
                .with_horizontal(horizontal)
        };
        let plots = vec![Plot::Box(make().with_show_outliers(true))];
        let layout = Layout::auto_from_plots(&plots);
        let computed = ComputedLayout::from_layout(&layout);
        let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
        if !horizontal {
            common::write_test_output("test_outputs/boxplot_outliers.svg", &svg).unwrap();
        }
        let mut circles = open_circles(&svg, "#336699");
        assert_eq!(circles.len(), 3, "horizontal={horizontal}: {svg}");
        circles.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut want: Vec<(f64, f64)> = [-4.0, 7.0, 30.0]
            .iter()
            .map(|&v| {
                if horizontal {
                    (computed.map_x(v), computed.map_y(1.0))
                } else {
                    (computed.map_x(1.0), computed.map_y(v))
                }
            })
            .collect();
        want.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        for ((cx, cy, r), (wx, wy)) in circles.iter().zip(&want) {
            assert!(
                (cx - wx).abs() < 0.02 && (cy - wy).abs() < 0.02,
                "{cx},{cy} vs {wx},{wy}"
            );
            assert_eq!(*r, 3.0);
        }

        // Range: the whiskers (2 to 4) without outliers, all the data with them.
        let axis = |b: BoxPlot| {
            let (x, y) = Plot::Box(b).bounds().unwrap();
            if horizontal {
                x
            } else {
                y
            }
        };
        assert_eq!(axis(make()), (2.0, 4.0));
        assert_eq!(axis(make().with_show_outliers(true)), (-4.0, 30.0));
        assert_eq!(
            axis(make().with_strip(0.2)),
            (-4.0, 30.0),
            "an overlay shows them too"
        );

        // Off by default, and not doubled up with an overlay.
        let plain = vec![Plot::Box(make())];
        let svg = SvgBackend.render_scene(&render_multiple(
            plain,
            Layout::auto_from_plots(&[Plot::Box(make())]),
        ));
        assert!(open_circles(&svg, "#336699").is_empty());
        let both = make().with_show_outliers(true).with_strip(0.2);
        let plots = vec![Plot::Box(both)];
        let layout = Layout::auto_from_plots(&plots);
        let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
        assert!(open_circles(&svg, "#336699").is_empty());
    }
}

/// Widths of the rects filled with `fill`, in document order.
fn rect_widths(svg: &str, fill: &str) -> Vec<f64> {
    svg.split("<rect ")
        .skip(1)
        .map(|r| r.split("/>").next().unwrap_or(""))
        .filter(|r| r.contains(&format!("fill=\"{fill}\"")))
        .filter_map(|r| r.split("width=\"").nth(1)?.split('"').next()?.parse().ok())
        .collect()
}

/// Set A: `with_var_width` scales box width with sqrt(n): 25 values against 400
/// draw a box a quarter as wide. NaNs don't count.
#[test]
fn box_var_width_follows_sqrt_n() {
    let mut small: Vec<f64> = (0..25).map(|i| (i % 5) as f64).collect();
    small.extend([f64::NAN; 75]);
    let make = |var: bool| {
        BoxPlot::new()
            .with_group(
                "large",
                (0..400).map(|i| (i % 17) as f64).collect::<Vec<_>>(),
            )
            .with_group("small", small.clone())
            .with_color("#336699")
            .with_var_width(var)
    };
    assert_eq!(make(true).width_factors(), vec![1.0, 0.25]);
    assert_eq!(make(false).width_factors(), vec![1.0, 1.0]);

    let widths = |var: bool| {
        let plots = vec![Plot::Box(make(var))];
        let layout = Layout::auto_from_plots(&plots);
        let svg = SvgBackend::new()
            .with_rect_batching(false)
            .render_scene(&render_multiple(plots, layout));
        if var {
            common::write_test_output("test_outputs/boxplot_var_width.svg", &svg).unwrap();
        }
        rect_widths(&svg, "#336699")
    };
    let w = widths(true);
    assert_eq!(w.len(), 2, "{w:?}");
    assert!((w[1] / w[0] - 0.25).abs() < 0.01, "{w:?}");
    let same = widths(false);
    assert!((same[1] - same[0]).abs() < 1e-9, "{same:?}");
}
