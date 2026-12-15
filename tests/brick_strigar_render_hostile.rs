//! A STRIGAR run count such as `100000A` is a few bytes of input and that many
//! bricks, and each brick is one to three scene elements when drawn. The plot
//! limit (`MAX_STRIGAR_PLOT_BRICKS`) was 20,000,000 bricks, so a plot that
//! passed validation could take 8 to 24 GB to render. It is now 500,000.
//!
//! This binary holds one test so that `peak_extra_bytes` sees only its
//! allocations. The test allocator also refuses to go past 2 GB in total.

mod hostile;

use kuva::backend::svg::SvgBackend;
use kuva::plot::brick::{MAX_STRIGAR_PLOT_BRICKS, MAX_STRIGAR_ROW_BRICKS};
use kuva::plot::BrickPlot;
use kuva::render::brick_pop::BrickPopPlot;
use kuva::render::render::render_multiple;
use kuva::render::{layout::Layout, plots::Plot};

/// Rows at the row limit that together reach the plot limit, all accepted.
fn plot_at_the_limits() -> BrickPlot {
    let per_row = MAX_STRIGAR_ROW_BRICKS;
    let rows: Vec<(String, String)> = (0..MAX_STRIGAR_PLOT_BRICKS / per_row)
        .map(|_| {
            (
                "CAG:A,CCG:B".to_string(),
                format!("{}A", per_row / 2) + &format!("{}B", per_row / 2),
            )
        })
        .collect();
    let plot = BrickPlot::new().with_strigars(rows);
    assert!(
        plot.strigar_issues().is_empty(),
        "{:?}",
        plot.strigar_issues()
    );
    plot
}

#[test]
fn a_plot_at_the_strigar_limits_renders_in_bounded_memory() {
    // Black-and-white mode adds a pattern rect per brick and `with_values` a
    // text element, which is the most a brick costs.
    let (peak, (elements, svg_len)) = hostile::peak_extra_bytes(|| {
        let plots = vec![Plot::Brick(plot_at_the_limits().with_values())];
        let layout = Layout::auto_from_plots(&plots).with_bw_mode();
        let scene = render_multiple(plots, layout);
        let svg = SvgBackend.render_scene(&scene);
        (scene.elements.len(), svg.len())
    });
    assert!(elements >= 3 * MAX_STRIGAR_PLOT_BRICKS, "{elements}");
    assert!(svg_len > 0);
    assert!(peak < 1 << 30, "bw mode with values peaked at {peak} bytes");

    let (peak, svg_len) = hostile::peak_extra_bytes(|| {
        let scene = BrickPopPlot::new(plot_at_the_limits()).render(900.0);
        SvgBackend.render_scene(&scene).len()
    });
    assert!(svg_len > 0);
    assert!(peak < 1 << 30, "BrickPopPlot peaked at {peak} bytes");
}
