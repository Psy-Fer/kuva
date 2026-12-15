//! Legend collection and sizing must not panic on a bar plot whose legend
//! labels don't pair up with its bars, or on a tree whose clade colour names
//! a node that doesn't exist.

use kuva::backend::svg::SvgBackend;
use kuva::plot::{BarPlot, PhyloTree};
use kuva::render::render::{collect_legend_entries, render_multiple, Scene};
use kuva::render::{layout::Layout, plots::Plot};

fn render(plot: Plot) -> Scene {
    let plots = vec![plot];
    let layout = Layout::auto_from_plots(&plots);
    render_multiple(plots, layout)
}

fn mismatch_warnings(scene: &Scene) -> Vec<String> {
    scene
        .warnings
        .iter()
        .filter(|w| w.code == "bar.legend_mismatch")
        .map(|w| w.message.clone())
        .collect()
}

fn grouped(bars_per_group: usize) -> BarPlot {
    let colors = ["red", "green", "blue", "black"];
    let mut bp = BarPlot::new();
    for g in ["g1", "g2"] {
        bp = bp.with_group(
            g,
            (0..bars_per_group)
                .map(|i| (i as f64 + 1.0, colors[i]))
                .collect::<Vec<_>>(),
        );
    }
    bp
}

fn legend_labels(plot: Plot) -> Vec<String> {
    collect_legend_entries(&[plot])
        .into_iter()
        .map(|e| e.label)
        .collect()
}

#[test]
fn bar_legend_without_groups_renders() {
    // The CLI builds this from a table with a header and no usable rows.
    let bp = || BarPlot::new().with_legend(vec!["a", "b"]);
    assert!(legend_labels(Plot::Bar(bp())).is_empty());
    let scene = render(Plot::Bar(bp()));
    let w = mismatch_warnings(&scene);
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains("2 legend labels but no bars"), "{}", w[0]);
    assert!(SvgBackend.render_scene(&scene).contains("<svg"));
}

#[test]
fn bar_legend_with_too_few_or_too_many_labels_renders() {
    for (bars, labels) in [
        (3, vec!["a"]),
        (3, vec!["a", "b"]),
        (1, vec!["a", "b", "c"]),
    ] {
        let n = labels.len();
        let entries = legend_labels(Plot::Bar(grouped(bars).with_legend(labels.clone())));
        assert_eq!(entries, labels[..n.min(bars)], "{bars} bars, {n} labels");
        let scene = render(Plot::Bar(grouped(bars).with_legend(labels)));
        let w = mismatch_warnings(&scene);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            w[0].contains(&format!("{n} legend labels for {bars} bars")),
            "{}",
            w[0]
        );
    }
}

#[test]
fn matching_bar_legend_has_no_warning() {
    let bp = || grouped(3).with_legend(vec!["a", "b", "c"]);
    assert_eq!(legend_labels(Plot::Bar(bp())), ["a", "b", "c"]);
    let scene = render(Plot::Bar(bp()));
    assert!(mismatch_warnings(&scene).is_empty(), "{:?}", scene.warnings);
}

#[test]
fn clade_colour_outside_the_tree_renders() {
    // Node 1 is leaf A. Ids 99 and usize::MAX don't exist.
    let tree = || {
        PhyloTree::from_newick("(A,B);")
            .with_clade_color(99, "red")
            .with_clade_color(1, "blue")
            .with_clade_color(usize::MAX, "green")
            .with_legend("Clades")
    };
    assert_eq!(legend_labels(Plot::PhyloTree(tree())), ["A"]);
    let scene = render(Plot::PhyloTree(tree()));
    assert!(SvgBackend.render_scene(&scene).contains("<svg"));
}

#[cfg(feature = "cli")]
#[test]
fn cli_bar_with_several_series_and_no_rows_does_not_panic() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    for input in ["label\ta\tb\n", "label\ta\tb\nx\tNA\t1\n"] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_kuva"))
            .args(["bar", "--y", "a", "--y", "b"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!err.contains("panicked"), "{input:?}: {err}");
        // Either a clean error or a chart; a panic exits with 101.
        assert_ne!(out.status.code(), Some(101), "{input:?}: {err}");
    }
}
