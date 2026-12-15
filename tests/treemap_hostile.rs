//! Treemaps and sunbursts with many tiles or a very deep hierarchy must lay
//! out, render, clone and drop without deep recursion.

mod hostile;

use hostile::{bounded, render};
use kuva::backend::svg::SvgBackend;
use kuva::plot::sunburst::{SunburstColorMode, SunburstPlot};
use kuva::plot::treemap::{ColorMap, TreemapColorMode, TreemapLayout, TreemapNode, TreemapPlot};
use kuva::render::plots::Plot;
use kuva::render::{layout::Layout, render::render_multiple};

fn one_big_many_small(n: usize) -> TreemapPlot {
    let mut tm = TreemapPlot::new().with_node(TreemapNode::leaf("big", 1e7));
    for i in 0..n {
        tm = tm.with_node(TreemapNode::leaf(format!("t{i}"), 1.0));
    }
    tm.with_show_labels(false)
}

#[test]
fn many_small_tiles_beside_a_big_one_lay_out_on_a_small_stack() {
    // The big tile leaves a thin strip, so each small tile takes a strip of its
    // own. Squarify used to recurse once per strip.
    let svg = bounded(256 * 1024, || {
        render(Plot::Treemap(one_big_many_small(50_000)))
    });
    assert!(svg.contains("<svg"));
}

#[test]
fn many_equal_tiles_lay_out_with_every_algorithm() {
    for algo in [
        TreemapLayout::Squarify,
        TreemapLayout::SliceDice,
        TreemapLayout::Binary,
    ] {
        let svg = bounded(8 << 20, move || {
            let mut tm = TreemapPlot::new().with_layout(algo);
            for i in 0..20_000 {
                tm = tm.with_node(TreemapNode::leaf(format!("t{i}"), 1.0));
            }
            render(Plot::Treemap(tm.with_show_labels(false)))
        });
        assert!(svg.contains("<svg"));
    }
}

const DEEP: usize = 100_000;
const SMALL_STACK: usize = 256 * 1024;

/// A single-child chain `depth` levels deep, built bottom-up without
/// recursion. Inner nodes take their value from the leaf.
fn chain(depth: usize) -> TreemapNode {
    let mut node = TreemapNode::leaf_colored("leaf", 3.0, "#336699");
    for i in 0..depth {
        node = TreemapNode::new(format!("n{i}"), vec![node]);
    }
    node
}

#[test]
fn deep_chain_treemap_renders_in_every_mode() {
    // Value resolution, leaf collection, tile collection and the drop at the
    // end of render_multiple all used to recurse once per level.
    for algo in 0..3 {
        for color in 0..3 {
            for max_depth in [None, Some(0), Some(50)] {
                let svg = bounded(SMALL_STACK, move || {
                    let layout = match algo {
                        0 => TreemapLayout::Squarify,
                        1 => TreemapLayout::SliceDice,
                        _ => TreemapLayout::Binary,
                    };
                    let mode = match color {
                        0 => TreemapColorMode::ByParent,
                        1 => TreemapColorMode::ByValue(ColorMap::Viridis),
                        _ => TreemapColorMode::Explicit,
                    };
                    let mut tm = TreemapPlot::new()
                        .with_node(chain(DEEP))
                        .with_layout(layout)
                        .with_color_mode(mode)
                        .with_tooltips(true);
                    if let Some(md) = max_depth {
                        tm = tm.with_max_depth(md);
                    }
                    render(Plot::Treemap(tm))
                });
                assert!(svg.contains("<rect"), "{algo} {color} {max_depth:?}");
            }
        }
    }
}

#[test]
fn deep_chain_sunburst_renders_in_every_mode() {
    for color in 0..3 {
        for max_depth in [None, Some(0), Some(50)] {
            let svg = bounded(SMALL_STACK, move || {
                let mode = match color {
                    0 => SunburstColorMode::ByParent,
                    1 => SunburstColorMode::ByValue(ColorMap::Viridis),
                    _ => SunburstColorMode::Explicit,
                };
                let mut sb = SunburstPlot::new()
                    .with_node(chain(DEEP))
                    .with_color_mode(mode)
                    .with_tooltips(true);
                if let Some(md) = max_depth {
                    sb = sb.with_max_depth(md);
                }
                render(Plot::Sunburst(sb))
            });
            assert!(svg.contains("<path"), "{color} {max_depth:?}");
        }
    }
}

#[test]
fn deep_chain_clones_and_drops() {
    bounded(SMALL_STACK, || {
        let tm = TreemapPlot::new().with_node(chain(DEEP));
        let sb = SunburstPlot::new().with_node(chain(DEEP));
        let (tm2, sb2) = (tm.clone(), sb.clone());
        drop((tm, sb));
        drop((tm2, sb2));
    });
}

#[test]
fn clone_keeps_the_tree() {
    let mut a = TreemapNode::leaf("a", 1.0);
    a.color = Some("red".into());
    let tree = TreemapNode::new(
        "root",
        vec![
            TreemapNode::with_value("x", 7.0, vec![a, TreemapNode::leaf("b", 2.0)]),
            TreemapNode::leaf("y", 3.0),
            TreemapNode::new(
                "z",
                vec![TreemapNode::new("z1", vec![TreemapNode::leaf("z2", 4.0)])],
            ),
        ],
    );
    assert_eq!(format!("{:?}", tree.clone()), format!("{tree:?}"));
    let leaf = TreemapNode::leaf_colored("only", 5.0, "blue");
    assert_eq!(format!("{:?}", leaf.clone()), format!("{leaf:?}"));
}

#[test]
fn deep_chain_on_a_large_canvas_renders() {
    // Each level pads its children by at least 1 px (and parent labels take
    // more), so the canvas size limits how many levels get tiles. A 5,000 px
    // canvas without parent labels gives about 2,500 levels, which the
    // recursive tile collection couldn't fit on this stack.
    let svg = bounded(SMALL_STACK, || {
        let plots = vec![Plot::Treemap(
            TreemapPlot::new()
                .with_node(chain(DEEP))
                .with_show_labels(false)
                .with_show_parent_labels(false),
        )];
        let layout = Layout::auto_from_plots(&plots)
            .with_width(5000.0)
            .with_height(5000.0);
        SvgBackend.render_scene(&render_multiple(plots, layout))
    });
    let n = svg.matches("<rect").count();
    assert!(n > 2_000, "{n}");
}

#[test]
fn a_long_parent_label_is_not_copied_into_every_tile() {
    // Every tile's breadcrumb and tooltip copied the whole path, so a 100 KB
    // parent label over 20,000 children was about 6 GB of strings.
    let long = "x".repeat(100_000);
    for tooltips in [true, false] {
        let long = long.clone();
        let svg = bounded(64 << 20, move || {
            let children = (0..20_000)
                .map(|i| TreemapNode::leaf(format!("c{i}"), 1.0))
                .collect();
            render(Plot::Treemap(
                TreemapPlot::new()
                    .with_children(long, children)
                    .with_show_labels(false)
                    .with_tooltips(tooltips),
            ))
        });
        assert!(svg.len() < 40 << 20, "{} bytes", svg.len());
        if tooltips {
            // The root keeps the end of its own label; a child's breadcrumb
            // ends in its own label after the cut.
            let cut = format!("<title>…{} &gt; c7\n1.0000</title>", "x".repeat(994));
            assert!(svg.contains(&cut));
        }
    }

    // Short paths are unchanged.
    let svg = render(Plot::Treemap(TreemapPlot::new().with_children(
        "root",
        vec![TreemapNode::new(
            "mid",
            vec![TreemapNode::leaf("leaf", 2.0)],
        )],
    )));
    assert!(
        svg.contains("<title>root &gt; mid &gt; leaf\n2.0000</title>"),
        "{svg}"
    );
}
