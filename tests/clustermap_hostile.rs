//! Clustermaps with many rows or columns. UPGMA clustering builds a
//! (2n - 1) x (2n - 1) distance table and takes time growing with n^3, so a
//! two-column table of 50,000 rows asked for 80 GB. Above
//! `MAX_CLUSTER_LEAVES` an axis is now kept in data order and reported.
//!
//! Row and column trees given by the caller are trimmed to a proper tree
//! before use, so cycles, shared children and ids outside `nodes` render.

mod hostile;

use kuva::plot::clustermap::MAX_CLUSTER_LEAVES;
use kuva::plot::{Clustermap, PhyloNode, PhyloTree};
use kuva::render::render::{render_multiple, Scene};
use kuva::render::{layout::Layout, plots::Plot};

fn render(cm: Clustermap) -> Scene {
    let plots = vec![Plot::Clustermap(cm)];
    let layout = Layout::auto_from_plots(&plots);
    render_multiple(plots, layout)
}

fn not_clustered(scene: &Scene) -> Vec<String> {
    scene
        .warnings
        .iter()
        .filter(|w| w.code == "clustermap.not_clustered")
        .map(|w| w.message.clone())
        .collect()
}

#[test]
fn a_tall_table_is_not_clustered_by_row() {
    let scene = hostile::bounded(64 << 20, || {
        render(
            Clustermap::new()
                .with_data((0..50_000).map(|r| vec![(r % 97) as f64, (r % 89) as f64])),
        )
    });
    let msgs = not_clustered(&scene);
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert!(msgs[0].contains("50000 rows"), "{}", msgs[0]);
    assert!(msgs[0].contains(&MAX_CLUSTER_LEAVES.to_string()));
}

#[test]
fn a_wide_table_is_not_clustered_by_column() {
    let scene = hostile::bounded(64 << 20, || {
        render(
            Clustermap::new()
                .with_data((0..2).map(|r| (0..50_000).map(move |c| ((r + c) % 31) as f64))),
        )
    });
    let msgs = not_clustered(&scene);
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert!(msgs[0].contains("50000 columns"), "{}", msgs[0]);
}

#[test]
fn a_small_table_is_clustered_without_a_warning() {
    let cm = || {
        Clustermap::new()
            .with_data((0..40).map(|r| (0..6).map(move |c| ((r * 7 + c * 3) % 11) as f64)))
    };
    let clustered = render(cm());
    assert!(clustered.warnings.is_empty(), "{:?}", clustered.warnings);
    // Clustering draws dendrograms: more elements than without it.
    let plain = render(cm().with_cluster_rows(false).with_cluster_cols(false));
    assert!(clustered.elements.len() > plain.elements.len());
}

#[cfg(feature = "cli")]
#[test]
fn cli_reports_an_unclustered_axis() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut t = String::from("id\ta\tb\n");
    for r in 0..3_000 {
        t.push_str(&format!("r{r}\t{}\t{}\n", r % 7, r % 5));
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_kuva"))
        .arg("clustermap")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(t.as_bytes()));
    let out = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{err}");
    assert!(
        err.contains("warning: clustermap has 3000 rows, more than the 2000"),
        "{err}"
    );
}

fn node(id: usize, label: Option<&str>, children: Vec<usize>) -> PhyloNode {
    PhyloNode {
        id,
        label: label.map(str::to_string),
        parent: None,
        children,
        branch_length: 1.0,
        support: None,
    }
}

fn tree_from(nodes: Vec<PhyloNode>, root: usize) -> PhyloTree {
    let mut tree = PhyloTree::from_newick("(A,B);");
    tree.nodes = nodes;
    tree.root = root;
    tree
}

/// Text elements in drawing order.
fn texts(scene: &Scene) -> Vec<String> {
    scene
        .elements
        .iter()
        .filter_map(|p| match p {
            kuva::render::render::Primitive::Text { content, .. } => Some(content.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn hand_built_cyclic_trees_render() {
    // The tree from phylo_hostile.rs: 0 -> 1, 2, 2; 1 -> 0 (back edge), 2;
    // 2 -> 2 (self), 99 (out of range). The dendrogram walk looped on the
    // back edge and indexed with the out-of-range id.
    let cyclic = || {
        tree_from(
            vec![
                node(0, Some("root"), vec![1, 2, 2]),
                node(1, Some("A"), vec![0, 2]),
                node(2, Some("B"), vec![2, 99]),
            ],
            0,
        )
    };
    let scene = hostile::bounded(8 << 20, move || {
        render(
            Clustermap::new()
                .with_data(vec![vec![1.0, 2.0], vec![3.0, 4.0]])
                .with_row_labels(["B", "A"])
                .with_col_labels(["B", "A"])
                .with_row_tree(cyclic())
                .with_col_tree(cyclic()),
        )
    });
    // Trimmed, A and B are leaves under the root, so A comes first on both
    // axes even though it is the second row and column of the data.
    let t = texts(&scene);
    let a = t.iter().position(|s| s == "A").expect("A drawn");
    let b = t.iter().position(|s| s == "B").expect("B drawn");
    assert!(a < b, "{t:?}");
}

#[test]
fn malformed_trees_render() {
    // Random child lists with cycles, self edges, repeats, shared children
    // and out-of-range ids, and roots inside and outside `nodes`.
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..300 {
        let n = 1 + (next() % 12) as usize;
        let mut nodes = Vec::new();
        for i in 0..n {
            let kids = (0..next() % 4)
                .map(|_| (next() % (n as u64 + 3)) as usize)
                .collect();
            let label = format!("r{}", next() % 6);
            nodes.push(node(i, (next() % 5 != 0).then_some(label.as_str()), kids));
        }
        let root = (next() % (n as u64 + 2)) as usize;
        let tree = tree_from(nodes, root);
        let col = tree.clone();
        hostile::bounded(8 << 20, move || {
            render(
                Clustermap::new()
                    .with_data((0..6).map(|r| (0..6).map(|c| (r * c) as f64).collect::<Vec<_>>()))
                    .with_row_labels((0..6).map(|i| format!("r{i}")))
                    .with_col_labels((0..6).map(|i| format!("r{i}")))
                    .with_row_tree(tree)
                    .with_col_tree(col),
            )
        });
    }
}

#[test]
fn a_large_supplied_tree_renders_in_linear_time() {
    // A caterpillar tree: each internal node has one leaf and the next
    // internal node, so every internal node is at its own distance. Finding
    // each node's rank among those distances used a linear search, which
    // made the dendrogram quadratic in the node count.
    const LEAVES: usize = 30_000;
    let scene = hostile::bounded(64 << 20, || {
        let mut nodes = Vec::new();
        for i in 0..LEAVES - 1 {
            // Internal node 2i has leaf 2i + 1 and node 2i + 2, which is the
            // next internal node, or the last leaf.
            nodes.push(node(2 * i, None, vec![2 * i + 1, 2 * i + 2]));
            nodes.push(node(2 * i + 1, Some(&format!("r{i}")), vec![]));
        }
        nodes.push(node(
            2 * (LEAVES - 1),
            Some(&format!("r{}", LEAVES - 1)),
            vec![],
        ));
        render(
            Clustermap::new()
                .with_data((0..LEAVES).map(|r| vec![r as f64]))
                .with_row_labels((0..LEAVES).map(|i| format!("r{i}")))
                .with_row_tree(tree_from(nodes, 0)),
        )
    });
    assert!(scene.elements.len() > 2 * LEAVES);
}
