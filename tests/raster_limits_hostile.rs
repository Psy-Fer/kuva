//! Sizes that made the PNG and terminal backends allocate by the size asked
//! for (Claude Security findings 01X6YFvV, 018DfPsd and 0162Yhtg): a huge
//! scatter marker radius, a huge font size, and a huge terminal.
#![cfg(feature = "png")]

mod hostile;

use kuva::backend::raster::RasterBackend;
use kuva::backend::terminal::{TerminalBackend, MAX_TERM_COLS, MAX_TERM_ROWS};
use kuva::plot::ScatterPlot;
use kuva::render::render::{render_multiple, Scene};
use kuva::render::{layout::Layout, plots::Plot};

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().expect("valid PNG");
    let mut buf = vec![0; reader.output_buffer_size().expect("known PNG size")];
    let info = reader.next_frame(&mut buf).expect("decodable PNG frame");
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

/// Pure red pixels in an RGBA buffer.
fn red_pixels(rgba: &[u8]) -> usize {
    rgba.chunks_exact(4)
        .filter(|p| p[0] > 200 && p[1] < 60 && p[2] < 60)
        .count()
}

/// One red marker of `size` in the middle of a `side` x `side` plot.
fn marker_scene(size: f64, side: f64) -> Scene {
    let plots = vec![Plot::Scatter(
        ScatterPlot::new()
            .with_data(vec![(0.5_f64, 0.5)])
            .with_color("#ff0000")
            .with_size(size),
    )];
    let layout = Layout::new((0.0, 1.0), (0.0, 1.0))
        .with_width(side)
        .with_height(side);
    render_multiple(plots, layout)
}

fn png_at_scale_1(scene: Scene) -> Vec<u8> {
    hostile::bounded(8 << 20, move || {
        RasterBackend::new().with_scale(1.0).render_scene(&scene)
    })
    .unwrap()
}

#[test]
fn a_huge_marker_radius_fills_the_plot_without_a_huge_mask() {
    // The mask for this radius would be (2 x 10^6)^2 bytes; the side
    // overflowed i32 and panicked.
    let (w, h, rgba) = decode_png(&png_at_scale_1(marker_scene(1e6, 400.0)));
    // The marker covers the whole plot area, which is most of the canvas.
    let red = red_pixels(&rgba);
    assert!(red > (w * h) as usize / 3, "{red} of {} pixels red", w * h);
}

#[test]
fn markers_just_over_the_mask_limit_look_like_those_under_it() {
    // At scale 1 the device radius is the size: 1,000 uses a precomputed mask,
    // 1,030 fills each circle directly. The areas scale with r^2.
    let under = red_pixels(&decode_png(&png_at_scale_1(marker_scene(1000.0, 2600.0))).2);
    let over = red_pixels(&decode_png(&png_at_scale_1(marker_scene(1030.0, 2600.0))).2);
    let expected = under as f64 * (1030.0f64 / 1000.0).powi(2);
    assert!(
        (over as f64 - expected).abs() < expected * 0.01,
        "under {under}, over {over}, expected about {expected}"
    );
}

#[test]
fn non_finite_marker_sizes_draw_nothing() {
    for size in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let (_, _, rgba) = decode_png(&png_at_scale_1(marker_scene(size, 300.0)));
        assert_eq!(red_pixels(&rgba), 0, "size {size}");
    }
}

#[test]
fn a_huge_title_size_does_not_rasterise_huge_glyphs() {
    // At 200,000 px a glyph is a bitmap of about 4 * 10^10 bytes. It is now
    // left out, like a glyph bigger than the canvas would be anyway.
    let plots = vec![Plot::Scatter(
        ScatterPlot::new().with_data(vec![(0.5_f64, 0.5)]),
    )];
    let layout = Layout::new((0.0, 1.0), (0.0, 1.0))
        .with_width(400.0)
        .with_height(300.0)
        .with_title("Huge")
        .with_title_size(200_000);
    let scene = render_multiple(plots, layout);
    let png = png_at_scale_1(scene);
    assert!(png.starts_with(b"\x89PNG"));
}

#[test]
fn the_terminal_grid_is_capped() {
    let plots = vec![Plot::Scatter(
        ScatterPlot::new().with_data(vec![(0.0_f64, 0.0), (1.0, 1.0)]),
    )];
    let layout = Layout::auto_from_plots(&plots).with_term_rows(u32::MAX);
    assert_eq!(layout.term_rows, Some(MAX_TERM_ROWS as u32));
    let scene = render_multiple(plots, layout);
    // usize::MAX x usize::MAX cells used to be allocated up front.
    let out = hostile::bounded(8 << 20, move || {
        TerminalBackend::new(usize::MAX, usize::MAX).render_scene(&scene)
    });
    // One newline per row (a colour reset follows the last).
    assert_eq!(out.matches('\n').count(), MAX_TERM_ROWS);
    let widest = out
        .lines()
        .map(|l| strip_ansi(l).chars().count())
        .max()
        .unwrap();
    assert_eq!(widest, MAX_TERM_COLS);
}

/// Remove `ESC [ ... m` colour sequences.
fn strip_ansi(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(feature = "cli")]
mod cli {
    use super::*;
    use std::process::Command;

    fn kuva(args: &[&str], env: &[(&str, &str)]) -> std::process::Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_kuva"));
        cmd.args(args);
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    }

    const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/data/scatter.tsv");

    #[test]
    fn term_size_flags_over_the_cap_are_rejected() {
        for (flag, max) in [
            ("--term-width", MAX_TERM_COLS),
            ("--term-height", MAX_TERM_ROWS),
        ] {
            let over = (max + 1).to_string();
            let out = kuva(
                &[
                    "scatter",
                    DATA,
                    "--x",
                    "x",
                    "--y",
                    "y",
                    "--terminal",
                    flag,
                    &over,
                ],
                &[],
            );
            assert_eq!(out.status.code(), Some(2), "{flag} {over}");
            let ok = kuva(
                &[
                    "scatter",
                    DATA,
                    "--x",
                    "x",
                    "--y",
                    "y",
                    "--terminal",
                    flag,
                    &max.to_string(),
                ],
                &[],
            );
            assert!(ok.status.success(), "{flag} {max}: {:?}", ok);
        }
    }

    #[test]
    fn huge_columns_and_lines_are_capped() {
        let out = kuva(
            &["scatter", DATA, "--x", "x", "--y", "y", "--terminal"],
            &[("COLUMNS", "100000000"), ("LINES", "100000000")],
        );
        assert!(out.status.success(), "{out:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert_eq!(text.matches('\n').count(), MAX_TERM_ROWS);
    }
}
