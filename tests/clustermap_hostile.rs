//! Clustermaps with many rows or columns. UPGMA clustering builds a
//! (2n - 1) x (2n - 1) distance table and takes time growing with n^3, so a
//! two-column table of 50,000 rows asked for 80 GB. Above
//! `MAX_CLUSTER_LEAVES` an axis is now kept in data order and reported.

mod hostile;

use kuva::plot::clustermap::MAX_CLUSTER_LEAVES;
use kuva::plot::Clustermap;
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
