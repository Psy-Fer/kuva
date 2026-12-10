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

/// Finding 01YSrmKk: a `//` in a label commented out the rest of its line in
/// the `.typ` file, including the closing `]` and `)` of the `content(...)`
/// call, so the document no longer compiled. Every `/` from a label is now
/// written as `\/`, in plain text, around math, and in rich-text spans.
#[test]
fn comment_openers_in_labels_are_escaped() {
    use kuva::render::render::{Primitive, Scene, TextAnchor, TextSpan};
    let mut scene = Scene::new(200.0, 100.0);
    for content in ["plain // label /* x", "math // $x^2$ /* y //"] {
        scene.add(Primitive::Text {
            x: 10.0,
            y: 20.0,
            content: content.into(),
            size: 12,
            anchor: TextAnchor::Start,
            rotate: None,
            bold: false,
            color: None,
        });
    }
    scene.add(Primitive::RichText {
        x: 10.0,
        y: 40.0,
        spans: vec![TextSpan::plain("rich // span /* z")],
        size: 12,
        anchor: TextAnchor::Start,
        color: None,
    });
    let doc = TypstBackend::default().render_scene(&scene);
    let lines: Vec<&str> = doc
        .lines()
        .filter(|l| l.contains("label") || l.contains("math") || l.contains("span"))
        .filter(|l| l.trim_start().starts_with("content("))
        .collect();
    assert_eq!(lines.len(), 3, "{doc}");
    for line in lines {
        assert!(
            !line.replace("\\/", "").contains('/'),
            "unescaped slash in {line:?}"
        );
        assert!(line.ends_with(')'), "{line:?}");
    }
}

/// Finding 01P2QY7N: U+0600 joins the character after it into one grapheme
/// cluster, which Typst's math lexer reads as plain text. Before a quote it
/// hid the quote from the math check, which then skipped the ` std.panic(1) `
/// after it as if it were a string, and before the closing `$` it kept Typst
/// in math mode past the region. Such a label is now written as plain text,
/// with no `$` region.
#[test]
fn prepend_characters_cannot_open_math_for_code() {
    use kuva::render::render::{Primitive, Scene, TextAnchor};
    let labels = [
        "$\u{600}\"x + std.panic(1) \u{600}\"$",
        "$x\u{600}$ + std.panic(1) $y$",
    ];
    for content in labels {
        let mut scene = Scene::new(200.0, 100.0);
        scene.add(Primitive::Text {
            x: 10.0,
            y: 20.0,
            content: content.into(),
            size: 12,
            anchor: TextAnchor::Start,
            rotate: None,
            bold: false,
            color: None,
        });
        let doc = TypstBackend::default().render_scene(&scene);
        let line = doc
            .lines()
            .find(|l| l.contains("std"))
            .unwrap_or_else(|| panic!("label missing from {doc}"));
        // Every `$` left is escaped, so no equation starts.
        assert!(
            !line.replace("\\$", "").contains('$'),
            "math region in {line:?}"
        );
    }
    // An ordinary math label is still written as math.
    let mut scene = Scene::new(200.0, 100.0);
    scene.add(Primitive::Text {
        x: 10.0,
        y: 20.0,
        content: "mass $\\mu$g".into(),
        size: 12,
        anchor: TextAnchor::Start,
        rotate: None,
        bold: false,
        color: None,
    });
    let doc = TypstBackend::default().render_scene(&scene);
    assert!(doc.contains("$μ$"), "{doc}");
}
