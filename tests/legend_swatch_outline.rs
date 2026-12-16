//! Set H: a legend swatch close to the colour it is drawn on (a white line in a
//! white legend box) gets a thin grey outline so it stays visible. Swatches
//! that stand out already are drawn as before.

mod common;
use kuva::backend::svg::SvgBackend;
use kuva::plot::legend::{LegendEntry, LegendShape};
use kuva::plot::{LinePlot, MarkerShape};
use kuva::render::layout::Layout;
use kuva::render::plots::Plot;
use kuva::render::render::render_multiple;
use kuva::render::theme::Theme;

/// Outline grey on the light theme: black text mixed half and half with white.
const LIGHT_OUTLINE: &str = "#808080";
/// On the dark theme: text #e0e0e0 mixed with the legend box #2d2d2d.
const DARK_OUTLINE: &str = "#878787";

fn entry(color: &str, shape: LegendShape) -> LegendEntry {
    LegendEntry {
        label: "Series".into(),
        color: color.into(),
        shape,
        dasharray: None,
    }
}

fn render(entries: Vec<LegendEntry>, theme: Theme, bw: bool) -> String {
    let line = LinePlot::new().with_data(vec![(0.0_f64, 0.0), (5.0, 5.0)]);
    let plots = vec![Plot::Line(line)];
    let mut layout = Layout::auto_from_plots(&plots)
        .with_theme(theme)
        .with_legend_entries(entries);
    if bw {
        layout = layout.with_bw_mode();
    }
    SvgBackend.render_scene(&render_multiple(plots, layout))
}

fn outlines(svg: &str, grey: &str) -> usize {
    svg.matches(grey).count()
}

#[test]
fn light_swatches_get_an_outline_on_the_light_theme() {
    let shapes = [
        ("line", LegendShape::Line),
        ("rect", LegendShape::Rect),
        ("circle", LegendShape::Circle),
        ("marker", LegendShape::Marker(MarkerShape::Square)),
        ("size", LegendShape::CircleSize(4.0)),
    ];
    for (name, shape) in shapes {
        let faint = render(vec![entry("white", shape)], Theme::light(), false);
        assert_eq!(outlines(&faint, LIGHT_OUTLINE), 1, "white {name}");
        let yellow = render(vec![entry("#ffff00", shape)], Theme::light(), false);
        assert_eq!(outlines(&yellow, LIGHT_OUTLINE), 1, "yellow {name}");
        let normal = render(vec![entry("steelblue", shape)], Theme::light(), false);
        assert_eq!(outlines(&normal, LIGHT_OUTLINE), 0, "steelblue {name}");
    }

    let all = render(
        vec![
            entry("white", LegendShape::Line),
            entry("#ffff00", LegendShape::Rect),
            entry("#dddddd", LegendShape::Marker(MarkerShape::Triangle)),
            entry("steelblue", LegendShape::Line),
        ],
        Theme::light(),
        false,
    );
    common::write_test_output("test_outputs/legend_swatch_outline_light.svg", &all).unwrap();
}

/// A white line's outline is a wider grey line drawn first, under the swatch.
#[test]
fn line_outline_is_drawn_underneath() {
    let svg = render(
        vec![entry("white", LegendShape::Line)],
        Theme::light(),
        false,
    );
    let halo = svg.find(LIGHT_OUTLINE).expect("outline");
    let line = svg
        .find("stroke=\"#ffffff\"")
        .or(svg.find("stroke=\"white\""))
        .expect("white line");
    assert!(
        line > halo,
        "the white line should come after its outline: {svg}"
    );
}

#[test]
fn dark_swatches_get_an_outline_on_the_dark_theme() {
    let near_black = render(
        vec![entry("#222222", LegendShape::Rect)],
        Theme::dark(),
        false,
    );
    common::write_test_output("test_outputs/legend_swatch_outline_dark.svg", &near_black).unwrap();
    assert_eq!(outlines(&near_black, DARK_OUTLINE), 1);
    let white = render(
        vec![entry("white", LegendShape::Rect)],
        Theme::dark(),
        false,
    );
    assert_eq!(outlines(&white, DARK_OUTLINE), 0);
}

/// In bw mode the check uses the grey actually drawn: the first bw fill is
/// #f0f0f0, which needs the outline whatever the entry's own colour.
#[test]
fn bw_mode_checks_the_drawn_grey() {
    let svg = render(
        vec![entry("#000080", LegendShape::Rect)],
        Theme::light(),
        true,
    );
    assert_eq!(outlines(&svg, LIGHT_OUTLINE), 1, "{svg}");
}
