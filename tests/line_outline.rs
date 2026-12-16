//! Set H: `LinePlot::with_outline(color, width)` draws a wider line underneath
//! (a halo) so a path stays readable over busy content, and the legend swatch
//! shows the same outline.

mod common;
use kuva::backend::svg::SvgBackend;
use kuva::plot::legend::{LegendEntry, LegendShape};
use kuva::plot::{Heatmap, LinePlot};
use kuva::render::layout::Layout;
use kuva::render::plots::Plot;
use kuva::render::render::render_multiple;

fn render(plots: Vec<Plot>, bw: bool) -> String {
    let mut layout = Layout::auto_from_plots(&plots);
    if bw {
        layout = layout.with_bw_mode();
    }
    SvgBackend.render_scene(&render_multiple(plots, layout))
}

/// `(stroke, stroke-width, has dasharray)` of every `<path ... fill="none">` stroke, in order.
fn strokes(svg: &str) -> Vec<(String, f64, bool)> {
    svg.split("<path ")
        .skip(1)
        .filter(|p| p.contains("fill=\"none\""))
        .filter_map(|p| {
            let attr = |n: &str| p.split(&format!(" {n}=\"")).nth(1)?.split('"').next();
            Some((
                attr("stroke")?.to_string(),
                attr("stroke-width")?.parse().ok()?,
                p.contains("stroke-dasharray"),
            ))
        })
        .collect()
}

fn line() -> LinePlot {
    LinePlot::new()
        .with_data(vec![(0.0_f64, 0.0), (1.0, 2.0), (2.0, 1.0)])
        .with_color("#000000")
        .with_stroke_width(2.0)
}

#[test]
fn outline_is_a_wider_line_drawn_first() {
    let svg = render(vec![Plot::Line(line().with_outline("#ffffff", 1.5))], false);
    let s = strokes(&svg);
    let halo = s.iter().position(|(c, w, _)| c == "#ffffff" && *w == 5.0);
    let main = s.iter().position(|(c, w, _)| c == "#000000" && *w == 2.0);
    assert!(
        matches!((halo, main), (Some(h), Some(m)) if h < m),
        "halo (2 + 2 x 1.5 = 5 px) should come before the line: {s:?}"
    );

    // Without an outline only the line is drawn.
    let plain = strokes(&render(vec![Plot::Line(line())], false));
    assert!(plain.iter().all(|(c, _, _)| c != "#ffffff"), "{plain:?}");

    // A bad width removes the outline.
    for bad in [0.0, -1.0, f64::NAN] {
        let p = line().with_outline("#ffffff", bad);
        assert!(p.outline.is_none(), "{bad}");
    }
}

#[test]
fn dashed_line_outline_follows_the_dashes() {
    let svg = render(
        vec![Plot::Line(
            line().with_dashed().with_outline("#ffffff", 1.0),
        )],
        false,
    );
    let s = strokes(&svg);
    let halo = s.iter().find(|(c, _, _)| c == "#ffffff").expect("halo");
    assert!(halo.2, "the outline should be dashed too: {s:?}");
}

/// In bw mode the outline turns grey: #ff0000 has luminance 0.2126, sRGB grey 127.
#[test]
fn bw_mode_outline_is_grey() {
    let svg = render(vec![Plot::Line(line().with_outline("#ff0000", 1.0))], true);
    let s = strokes(&svg);
    assert!(
        s.iter().any(|(c, w, _)| c == "#7f7f7f" && *w == 4.0),
        "{s:?}"
    );
    assert!(!svg.contains("#ff0000"), "no colour in bw mode");
}

/// The legend swatch gets the series' outline, drawn under the swatch line.
#[test]
fn legend_swatch_shows_the_outline() {
    let plots = vec![Plot::Line(
        line().with_outline("#00ff00", 1.0).with_legend("path"),
    )];
    let svg = render(plots, false);
    // One halo for the line, one for the swatch.
    assert_eq!(svg.matches("#00ff00").count(), 2, "{svg}");
    let swatch_halo = svg.rfind("stroke=\"#00ff00\"").unwrap();
    assert!(
        svg[swatch_halo..].contains("stroke=\"#000000\""),
        "the swatch line should follow its outline"
    );
}

/// The edkit case: a path over a heatmap with its values printed.
#[test]
fn path_over_heatmap_values() {
    let data: Vec<Vec<f64>> = (0..8)
        .map(|i| (0..8).map(|j| (i as f64 - j as f64).abs()).collect())
        .collect();
    let path: Vec<(f64, f64)> = (1..=8).map(|k| (k as f64, k as f64)).collect();
    let plots = vec![
        Plot::Heatmap(Heatmap::new().with_data(data).with_values()),
        Plot::Line(
            LinePlot::new()
                .with_data(path)
                .with_color("#d62728")
                .with_outline("white", 1.5)
                .with_legend("alignment"),
        ),
    ];
    let svg = render(plots, false);
    common::write_test_output("test_outputs/line_outline_over_heatmap.svg", &svg).unwrap();
    assert!(svg.contains("stroke=\"white\"") || svg.contains("stroke=\"#ffffff\""));
}

#[test]
fn legend_entry_builders() {
    let e = LegendEntry::new("Fit", String::from("black"), LegendShape::Line)
        .with_dasharray("4 2")
        .with_outline("white", 1.0);
    assert_eq!(e.label, "Fit");
    assert_eq!(e.color, "black");
    assert!(matches!(e.shape, LegendShape::Line));
    assert_eq!(e.dasharray.as_deref(), Some("4 2"));
    assert_eq!(e.outline, Some(("white".to_string(), 1.0)));
    let plain = LegendEntry::new("a", "red", LegendShape::Rect);
    assert!(plain.dasharray.is_none() && plain.outline.is_none());
    assert!(plain.with_outline("white", f64::INFINITY).outline.is_none());
}
