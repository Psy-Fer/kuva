//! A huge minor-tick count must not hang or exhaust memory. The generator
//! visited every subdivision of every major gap, so u32::MAX subdivisions
//! meant about four billion minor ticks per gap.

mod hostile;

use hostile::bounded;
use kuva::backend::svg::SvgBackend;
use kuva::plot::ScatterPlot;
use kuva::render::{layout::Layout, plots::Plot, render::render_multiple};

fn render_with(layout: impl FnOnce(Layout) -> Layout + Send + 'static) -> String {
    bounded(64 << 20, move || {
        let plots = vec![Plot::Scatter(ScatterPlot::new().with_data(vec![
            (1.0, 1.0),
            (50.0, 2.0),
            (1000.0, 30.0),
        ]))];
        let l = layout(Layout::auto_from_plots(&plots));
        SvgBackend.render_scene(&render_multiple(plots, l))
    })
}

type Setup = fn(Layout) -> Layout;

/// Each kind of axis that generates minor ticks its own way.
const AXES: [(&str, Setup); 5] = [
    ("linear", |l| l),
    ("log", |l| l.with_log_x()),
    ("log with given ticks", |l| {
        l.with_log_x().with_x_tick_values([2.0, 20.0, 200.0])
    }),
    ("broken", |l| l.with_x_break(200.0, 800.0)),
    ("fine tick step", |l| l.with_x_tick_step(0.1)),
];

#[test]
fn huge_minor_tick_counts_render() {
    for (name, setup) in AXES {
        for n in [u32::MAX, 1_000_000_000, 1_000_000] {
            let svg = render_with(move |l| setup(l).with_show_minor_grid(true).with_minor_ticks(n));
            assert!(svg.contains("<svg"), "{name}, {n}");
        }
    }
}

#[test]
fn per_axis_minor_tick_counts_render() {
    let svg = render_with(|l| l.with_x_minor_ticks(u32::MAX).with_y_minor_ticks(u32::MAX));
    assert!(svg.contains("<svg"));
}
