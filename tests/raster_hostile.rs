//! Lines and curves at huge, infinite or NaN coordinates must not hang the PNG
//! or terminal backends. Each used to step once per pixel (or braille dot)
//! between the endpoints, a dash pattern finer than f32 can resolve never
//! advanced, and curve tessellation recursed without end on non-finite points.

#![cfg(feature = "png")]

mod hostile;

use hostile::bounded;
use kuva::backend::png::PngBackend;
use kuva::backend::terminal::TerminalBackend;
use kuva::render::render::{PathData, Primitive, Scene};

const FAR: [f64; 6] = [1e9, -1e9, 1e30, f64::MAX, f64::INFINITY, f64::NAN];

fn line(x1: f64, y1: f64, x2: f64, y2: f64, width: f64, dash: Option<&str>) -> Primitive {
    Primitive::Line {
        x1,
        y1,
        x2,
        y2,
        stroke: "black".into(),
        stroke_width: width,
        stroke_dasharray: dash.map(str::to_string),
    }
}

fn path(d: String, fill: bool, dash: Option<&str>) -> Primitive {
    Primitive::Path(Box::new(PathData {
        d,
        fill: fill.then(|| "steelblue".into()),
        stroke: "black".into(),
        stroke_width: 1.0,
        opacity: None,
        stroke_dasharray: dash.map(str::to_string),
    }))
}

/// Render `prims` on a 200x150 scene with both backends, on a small stack.
fn render_both(prims: Vec<Primitive>) {
    bounded(1 << 20, move || {
        let mut scene = Scene::new(200.0, 150.0);
        for p in prims {
            scene.add(p);
        }
        let png = PngBackend::new().render_scene(&scene).unwrap();
        assert!(!png.is_empty());
        let term = TerminalBackend::new(80, 24).render_scene(&scene);
        assert!(!term.is_empty());
    });
}

#[test]
fn lines_to_far_off_coordinates_render() {
    for v in FAR {
        for (width, dash) in [
            (1.0, None),
            (3.0, None),
            (1.0, Some("4 2")),
            (3.0, Some("4 2 1")),
        ] {
            render_both(vec![
                line(10.0, 10.0, v, 100.0, width, dash),
                line(10.0, 10.0, 100.0, v, width, dash),
                line(-v, -v, v, v, width, dash),
                line(0.0, 75.0, v, 75.0, width, dash),
                line(100.0, 0.0, 100.0, v, width, dash),
            ]);
        }
    }
}

#[test]
fn dash_patterns_finer_than_f32_can_step_render() {
    for dash in ["1e-30", "1e-30 1e-30", "0.0001", "1e-9 5"] {
        render_both(vec![
            line(10.0, 10.0, 190.0, 140.0, 1.0, Some(dash)),
            line(10.0, 10.0, 190.0, 140.0, 3.0, Some(dash)),
            path("M 10 10 L 190 140 L 10 140".to_string(), false, Some(dash)),
        ]);
    }
}

#[test]
fn curves_with_far_off_or_non_finite_control_points_render() {
    for v in FAR {
        for fill in [false, true] {
            render_both(vec![
                path(format!("M 10 10 C {v} 10 10 {v} 190 140"), fill, None),
                path(format!("M 10 10 C 50 50 100 100 {v} {v} Z"), fill, None),
                path(
                    format!("M {v} 10 C 10 10 10 10 100 100 L 10 140 Z"),
                    fill,
                    None,
                ),
                path(
                    format!("M 10 10 C {v} {v} {v} {v} 190 140"),
                    fill,
                    Some("4 2"),
                ),
            ]);
        }
    }
}

/// Finding 01SexyGa: the thin-line clip was applied in f32, where the
/// difference of two finite ends near +-f32::MAX overflows, so the clipped ends
/// became infinite and the step loop ran about 2^32 times. These magnitudes are
/// finite as f32, unlike `FAR`'s f64::MAX, which the clip refuses.
#[test]
fn thin_lines_between_ends_near_f32_max_render() {
    // `PngBackend` draws at scale 2: these become +-3.2e38, still finite as
    // f32 (3e38 would become infinite and be refused by the clip).
    let m = 1.6e38;
    let mut prims = Vec::new();
    for (width, dash) in [(0.5, None), (0.5, Some("4 2")), (3.0, None)] {
        prims.extend([
            line(-m, 75.0, m, 75.0, width, dash),
            line(100.0, -m, 100.0, m, width, dash),
            line(-m, -m, m, m, width, dash),
            line(-m, m, m, -m, width, dash),
            line(-m, 70.0, m, 80.0, width, dash),
        ]);
    }
    let d = format!("M {} 75 L {m} 76 L 100 {m} L -{m} -{m}", -m);
    prims.push(path(d, false, None));
    render_both(prims);
}

/// The clipped part of such a line is drawn, not skipped: a thin line between
/// such ends changes the PNG.
#[test]
fn thin_lines_between_ends_near_f32_max_are_drawn() {
    // `PngBackend` draws at scale 2: these become +-3.2e38, still finite as
    // f32 (3e38 would become infinite and be refused by the clip).
    let m = 1.6e38;
    let png = |prims: Vec<Primitive>| {
        let mut scene = Scene::new(200.0, 150.0);
        for p in prims {
            scene.add(p);
        }
        PngBackend::new().render_scene(&scene).unwrap()
    };
    for l in [
        line(-m, 75.0, m, 75.0, 0.5, None),
        line(-m, -m, m, m, 0.5, None),
    ] {
        assert_ne!(png(vec![l]), png(vec![]));
    }
}

#[test]
fn many_thin_lines_to_far_off_coordinates_render() {
    // Thin lines used to take one step per pixel column out to the far end,
    // about 2e9 steps each here. Forty of them in one scene takes minutes
    // without clipping and milliseconds with it. `PngBackend` draws at scale 2,
    // so a 0.5 wide line is 1 px, which is drawn as a thin (Wu) line.
    let mut prims = Vec::new();
    for i in 0..20 {
        let y = i as f64 * 7.0;
        prims.push(line(10.0, y, 1e9, y + 3.0, 0.5, None));
        prims.push(line(10.0, y, 1e9, y, 0.5, None));
    }
    render_both(prims);
}

#[test]
fn closepath_followed_by_a_number_renders() {
    // The terminal path parser reran closepath forever when a number followed
    // it, pushing a command each time until memory ran out.
    let mut prims = Vec::new();
    for z in ["Z", "z"] {
        for tail in ["5", " 5", " 5 6", " 1 2 3 4 5 6 7"] {
            for fill in [false, true] {
                prims.push(path(
                    format!("M 10 10 L 100 10 L 100 80 {z}{tail}"),
                    fill,
                    None,
                ));
            }
        }
    }
    render_both(prims);
}

/// PNG bytes for `prims` on a 200x150 scene.
fn png_of(prims: Vec<Primitive>) -> Vec<u8> {
    let mut scene = Scene::new(200.0, 150.0);
    for p in prims {
        scene.add(p);
    }
    PngBackend::new().render_scene(&scene).unwrap()
}

/// Finding 01SexyGa (again): the clip parameters were rounded to f32, which
/// is too coarse for a line about 4e38 long whose ends are not symmetric about
/// the canvas. The clipped ends then lay far outside the canvas and the step
/// loop ran about 2^32 times. At scale 2 these ends are -3.2e38 and 7e37.
#[test]
fn thin_lines_with_asymmetric_ends_near_f32_max_render() {
    let (a, b) = (-1.6e38, 3.5e37);
    let mut prims = Vec::new();
    for dash in [None, Some("4 2")] {
        prims.extend([
            line(a, 75.0, b, 75.0, 0.5, dash),
            line(b, 75.0, a, 75.0, 0.5, dash),
            line(100.0, a, 100.0, b, 0.5, dash),
            line(a, a, b, b, 0.5, dash),
            line(a, b, b, a, 0.5, dash),
            line(a, 70.0, b, 80.0, 0.5, dash),
        ]);
    }
    render_both(prims);
}

/// The canvas part of such a line is drawn exactly like a short line across
/// the canvas: its clipped ends lie in the margin box, off the canvas.
#[test]
fn thin_lines_with_asymmetric_ends_draw_like_lines_across_the_canvas() {
    let (a, b) = (-1.6e38, 3.5e37);
    bounded(1 << 20, move || {
        let pairs = [
            (
                line(a, 75.0, b, 75.0, 0.5, None),
                line(-10.0, 75.0, 210.0, 75.0, 0.5, None),
            ),
            (
                line(b, 40.0, a, 40.0, 0.5, None),
                line(210.0, 40.0, -10.0, 40.0, 0.5, None),
            ),
            (
                line(100.0, a, 100.0, b, 0.5, None),
                line(100.0, -10.0, 100.0, 160.0, 0.5, None),
            ),
        ];
        for (far, near) in pairs {
            assert_eq!(png_of(vec![far]), png_of(vec![near]));
        }
    });
}

fn circles(r: f64, stroke: bool) -> Primitive {
    Primitive::CircleBatch {
        cx: vec![50.0, 100.0, 150.0],
        cy: vec![75.0, 75.0, 75.0],
        r,
        fill: "steelblue".into(),
        fill_opacity: None,
        stroke: stroke.then(|| "black".into()),
        stroke_width: Some(4.0),
    }
}

fn circle(r: f64) -> Primitive {
    Primitive::Circle {
        cx: 100.0,
        cy: 75.0,
        r,
        fill: "steelblue".into(),
        fill_opacity: None,
        stroke: Some("black".into()),
        stroke_width: Some(40.0),
    }
}

/// Finding 01X6YFvV: a negative `CircleBatch` radius reached the coverage
/// mask, whose size overflowed i32 from about -23,170 px down (a panic in
/// debug, a capacity overflow in release). A negative radius now draws
/// nothing, as in SVG, for fill and stroke, and for single circles too.
#[test]
fn negative_circle_radii_draw_nothing() {
    bounded(1 << 20, || {
        let empty = png_of(vec![]);
        for r in [-0.25, -1.0, -1e4, -3e4, -1e9, f64::MIN] {
            for stroke in [false, true] {
                assert_eq!(png_of(vec![circles(r, stroke)]), empty, "r = {r}");
            }
            assert_eq!(png_of(vec![circle(r)]), empty, "r = {r}");
        }
        // A positive radius still draws.
        assert_ne!(png_of(vec![circles(5.0, true)]), empty);
        assert_ne!(png_of(vec![circle(5.0)]), empty);
    });
}

/// The same through a plot: a negative scatter marker size (`kuva scatter
/// --size -1e9`) renders to PNG with no markers.
#[test]
fn a_scatter_plot_with_a_negative_marker_size_renders() {
    use kuva::plot::ScatterPlot;
    use kuva::render::{layout::Layout, plots::Plot, render::render_multiple};
    bounded(1 << 20, || {
        let png = |size: f64| {
            let plots = vec![Plot::Scatter(
                ScatterPlot::new()
                    .with_data(vec![(1.0, 2.0), (2.0, 3.0), (3.0, 1.0)])
                    .with_size(size),
            )];
            let layout = Layout::auto_from_plots(&plots);
            PngBackend::new()
                .render_scene(&render_multiple(plots, layout))
                .unwrap()
        };
        let none = png(-1e9);
        assert_eq!(none, png(-1.0));
        assert_ne!(none, png(5.0));
    });
}

/// A dashed line that the margin clip cuts keeps the dash phase it has from
/// its start: here it matches the same line started 1,800 units (3,600 px at
/// scale 2, a whole number of 7 + 5 repeats either way) closer, which isn't
/// cut. The cut is 3,306 px from the start, not a whole number of repeats.
#[test]
fn a_cut_dashed_line_keeps_its_dash_phase() {
    bounded(1 << 20, || {
        let far = line(-2003.0, 75.0, 210.0, 75.0, 0.5, Some("7 5"));
        let near = line(-203.0, 75.0, 210.0, 75.0, 0.5, Some("7 5"));
        assert_eq!(png_of(vec![far]), png_of(vec![near]));
    });
}

/// Dashes are drawn on lines about 1e38 long, not skipped.
#[test]
fn dashed_lines_with_asymmetric_ends_near_f32_max_are_drawn() {
    let (a, b) = (-1.6e38, 3.5e37);
    bounded(1 << 20, move || {
        let empty = png_of(vec![]);
        for (x0, y0, x1, y1) in [(a, 75.0, b, 75.0), (a, a, b, b), (100.0, a, 100.0, b)] {
            let dashed = png_of(vec![line(x0, y0, x1, y1, 0.5, Some("4 2"))]);
            let solid = png_of(vec![line(x0, y0, x1, y1, 0.5, None)]);
            assert_ne!(dashed, empty);
            assert_ne!(dashed, solid);
        }
    });
}
