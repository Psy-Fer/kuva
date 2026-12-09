//! Caller strings written into the Typst document must not be able to add
//! Typst code of their own (Claude Security finding 01FKACP8). The `.typ` file
//! is compiled by whoever opens it, so a colour, font family or dash pattern
//! taken from a data file must stay inside its literal or be dropped.

#![cfg(feature = "typst")]

use kuva::backend::typst::TypstBackend;
use kuva::plot::density::DensityPlot;
use kuva::plot::scatter::ScatterPlot;
use kuva::render::layout::Layout;
use kuva::render::plots::Plot;
use kuva::render::render::render_multiple;

/// Code each payload tries to add. None of it may reach the document.
const MARKER: &str = "panic(";

fn typst_of(plots: Vec<Plot>, layout: Layout) -> String {
    TypstBackend::default().render_scene(&render_multiple(plots, layout))
}

fn scatter() -> ScatterPlot {
    ScatterPlot::new().with_data(vec![(1.0_f64, 1.0), (2.0, 4.0), (3.0, 9.0)])
}

#[test]
fn colour_strings_cannot_close_the_rgb_literal() {
    for bad in [
        "#fff\"), size: 99pt) #panic(\"x\") #text(\"",
        "#ff0000\")\npanic(\"x\")",
        "#abc\\\") panic(\"x\") (\"",
    ] {
        let doc = typst_of(
            vec![Plot::Scatter(scatter().with_color(bad))],
            Layout::new((0.0, 4.0), (0.0, 10.0)),
        );
        assert!(!doc.contains(MARKER), "colour {bad:?} reached the document");
        assert!(!doc.contains(bad));
    }
    // A plain hex colour is still written as given.
    let doc = typst_of(
        vec![Plot::Scatter(scatter().with_color("#a1b2c3"))],
        Layout::new((0.0, 4.0), (0.0, 10.0)),
    );
    assert!(doc.contains("rgb(\"#a1b2c3\")"));
}

#[test]
fn font_family_is_escaped_inside_its_string() {
    let doc = typst_of(
        vec![Plot::Scatter(scatter())],
        Layout::new((0.0, 4.0), (0.0, 10.0))
            .with_font_family("Evil\" + panic(\"x\") + \"\\, Arial"),
    );
    let line = doc
        .lines()
        .find(|l| l.starts_with("#set text(font:"))
        .expect("font line");
    assert_eq!(
        line,
        "#set text(font: \"Evil\\\" + panic(\\\"x\\\") + \\\"\\\\\")"
    );
}

#[test]
fn control_characters_in_the_font_family_are_escaped() {
    let doc = typst_of(
        vec![Plot::Scatter(scatter())],
        Layout::new((0.0, 4.0), (0.0, 10.0)).with_font_family("A\nB\u{1b}C"),
    );
    assert!(doc.contains("#set text(font: \"A\\u{a}B\\u{1b}C\")"));
}

#[test]
fn dash_patterns_must_be_numbers() {
    let data: Vec<f64> = (0..40).map(|i| (i as f64 * 0.37).sin()).collect();
    for bad in [
        "4 3) ; panic(\"x\") ; (1",
        "4, panic(\"x\")",
        "inf 3",
        "4 -3",
        "NaN",
    ] {
        let doc = typst_of(
            vec![Plot::Density(
                DensityPlot::new()
                    .with_data(data.clone())
                    .with_line_dash(bad),
            )],
            Layout::new((-2.0, 2.0), (0.0, 1.0)),
        );
        assert!(!doc.contains(MARKER), "dash {bad:?} reached the document");
        // The curve is drawn solid instead.
        assert!(!doc.contains("dash: ("), "dash {bad:?} was written");
    }
    let doc = typst_of(
        vec![Plot::Density(
            DensityPlot::new()
                .with_data(data.clone())
                .with_line_dash("4,2.5"),
        )],
        Layout::new((-2.0, 2.0), (0.0, 1.0)),
    );
    assert!(doc.contains("dash: (4pt, 2.5pt)"));
}
