mod common;
use kuva::backend::svg::SvgBackend;
use kuva::plot::{ColorMap, Heatmap, PhyloTree, ValueFormat};
use kuva::render::figure::Figure;
use kuva::render::layout::Layout;
use kuva::render::plots::Plot;
use kuva::render::render::render_multiple;

#[test]
fn test_heatmap_colorbar_values() {
    let data = vec![
        vec![10.0, 20.0, 30.0],
        vec![4.0, 50.0, 6.0],
        vec![7.0, 8.0, 90.0],
    ];

    let heatmap = Heatmap::new()
        .with_data(data)
        .with_values()
        // .with_color_map(ColorMap::Grayscale);
        .with_color_map(ColorMap::Viridis);
    // .with_color_map(ColorMap::Inferno);

    let plots = vec![Plot::Heatmap(heatmap)];

    let layout = Layout::auto_from_plots(&plots).with_title("Heatmap");
    // .with_x_categories(x_labels);

    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/heatmap_values.svg", svg.clone()).unwrap();

    // Basic sanity assertion
    assert!(svg.contains("<svg"));
}

/// In-cell value labels shrink to fit short cells, and drop out entirely once even
/// the shrunk size would fall below the readable floor — so dense heatmaps never
/// overflow labels into neighbouring cells.
#[test]
fn heatmap_value_labels_shrink_to_fit_cells() {
    // Font size of the <text> whose content is exactly `value` — a distinctive,
    // non-round number that appears only as an in-cell label, never as a tick.
    fn value_font_size(svg: &str, value: &str) -> Option<u32> {
        let end = svg.find(&format!(">{value}</text>"))?;
        let head = &svg[..end];
        let tag = &head[head.rfind("<text")?..];
        let fs = &tag[tag.find("font-size=\"")? + "font-size=\"".len()..];
        fs[..fs.find('"')?].parse().ok()
    }

    let marker = "87.31";
    // A heatmap with `rows` rows (its first cell is the marker) on a fixed 300px canvas,
    // so more rows means shorter cells.
    let render = |rows: usize| -> String {
        let mut data = vec![vec![87.31, 20.0, 30.0]];
        for i in 1..rows {
            data.push(vec![i as f64, (i * 2) as f64, (i * 3) as f64]);
        }
        let hm = Heatmap::new()
            .with_data(data)
            .with_values()
            .with_color_map(ColorMap::Viridis);
        let plots = vec![Plot::Heatmap(hm)];
        let layout = Layout::auto_from_plots(&plots).with_height(300.0);
        SvgBackend.render_scene(&render_multiple(plots, layout))
    };

    let roomy = value_font_size(&render(3), marker).expect("roomy grid draws the value");
    let dense = value_font_size(&render(30), marker).expect("dense grid draws a shrunken value");
    assert!(
        dense < roomy,
        "value must shrink in shorter cells ({dense} !< {roomy})"
    );
    assert!(
        value_font_size(&render(70), marker).is_none(),
        "sub-floor cells must drop the value labels rather than overflow"
    );
}

#[test]
fn heatmap_wide_outlier_does_not_blank_every_value() {
    // Count the <text> elements whose content is exactly `value`.
    fn count(svg: &str, value: &str) -> usize {
        svg.matches(&format!(">{value}</text>")).count()
    }

    // One 10-cell row of "0.50", optionally with a single large-magnitude outlier that
    // formats far wider ("1000000.00"). The outlier must not shrink the whole grid below
    // the legibility floor and suppress every label.
    let render = |outlier: bool| -> String {
        let mut row = vec![0.50_f64; 10];
        if outlier {
            row[5] = 1_000_000.0;
        }
        let hm = Heatmap::new()
            .with_data(vec![row])
            .with_values()
            .with_value_format(ValueFormat::Fixed(2))
            .with_color_map(ColorMap::Viridis);
        let plots = vec![Plot::Heatmap(hm)];
        let layout = Layout::auto_from_plots(&plots)
            .with_width(420.0)
            .with_height(140.0);
        SvgBackend.render_scene(&render_multiple(plots, layout))
    };

    let baseline = count(&render(false), "0.50");
    assert!(
        baseline >= 9,
        "sanity: short values draw without an outlier (got {baseline})"
    );

    let with = render(true);
    assert!(
        count(&with, "0.50") >= baseline - 1,
        "a wide outlier must drop only itself, not blank the grid: {} of {} short labels survived",
        count(&with, "0.50"),
        baseline
    );
    assert_eq!(
        count(&with, "1000000.00"),
        0,
        "the un-fittable outlier value is dropped, not overflowed"
    );
}

#[test]
fn test_heatmap_colorbar() {
    let data = vec![
        vec![10.0, 20.0, 30.0],
        vec![4.0, 50.0, 6.0],
        vec![7.0, 8.0, 90.0],
    ];

    let heatmap = Heatmap::new()
        .with_data(data)
        .with_color_map(ColorMap::Viridis);

    let plots = vec![Plot::Heatmap(heatmap)];

    let layout = Layout::auto_from_plots(&plots).with_title("Heatmap with Colorbar");

    let scene = render_multiple(plots, layout);
    let svg = SvgBackend.render_scene(&scene);
    common::write_test_output("test_outputs/heatmap_colorbar.svg", svg.clone()).unwrap();

    assert!(svg.contains("<svg"));
    assert!(svg.contains("<rect")); // colorbar rects
}

/// Verify that `with_y_categories` reorders data rows such that desired_order[0]
/// lands at the TOP of the rendered heatmap (= last data row, bottom-to-top convention).
/// Desired order [C, B, A] → top-to-bottom → stored internally as [A, B, C] (bottom-to-top).
#[test]
fn test_heatmap_with_y_categories_reorders_data() {
    // Row labels in original order: A, B, C
    // Row A is distinctive: first column value is 99.0
    let data = vec![
        vec![99.0, 1.0, 2.0], // row A
        vec![3.0, 4.0, 5.0],  // row B
        vec![6.0, 7.0, 8.0],  // row C
    ];
    let row_labels: Vec<String> = ["A", "B", "C"].iter().map(|s| s.to_string()).collect();
    let col_labels: Vec<String> = ["x", "y", "z"].iter().map(|s| s.to_string()).collect();

    // Desired top-to-bottom order: C (top), B (mid), A (bottom)
    let desired_top_to_bottom: Vec<String> =
        ["C", "B", "A"].iter().map(|s| s.to_string()).collect();

    let heatmap = Heatmap::new()
        .with_data(data)
        .with_labels(row_labels, col_labels)
        .with_y_categories(desired_top_to_bottom);

    // Internally stored bottom-to-top: row 0 = A (bottom), row 1 = B, row 2 = C (top)
    assert_eq!(heatmap.data[0][0], 99.0, "data row 0 (bottom) should be A");
    assert_eq!(heatmap.data[1][0], 3.0, "data row 1 should be B");
    assert_eq!(heatmap.data[2][0], 6.0, "data row 2 (top) should be C");

    // row_labels is bottom-to-top — can be passed directly to Layout::with_y_categories
    let expected_row_labels: &[String] = &["A", "B", "C"]
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    assert_eq!(heatmap.row_labels.as_deref(), Some(expected_row_labels));

    // Render to SVG for visual inspection (C at top, A at bottom)
    let layout_cats = heatmap.row_labels.clone().unwrap();
    let plots = vec![Plot::Heatmap(heatmap)];
    let layout = Layout::auto_from_plots(&plots)
        .with_title("Heatmap — C top, B mid, A bottom")
        .with_y_categories(layout_cats);
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    common::write_test_output("test_outputs/heatmap_y_categories.svg", svg.clone()).unwrap();
    assert!(svg.contains("<svg"));
}

/// Verify that `with_x_categories` reorders data columns to match the given label order.
#[test]
fn test_heatmap_with_x_categories_reorders_data() {
    // Column labels in original order: x, y, z
    // Column z (index 2) has distinctive values: 10, 20, 30
    let data = vec![
        vec![1.0, 2.0, 10.0],
        vec![3.0, 4.0, 20.0],
        vec![5.0, 6.0, 30.0],
    ];
    let row_labels: Vec<String> = ["A", "B", "C"].iter().map(|s| s.to_string()).collect();
    let col_labels: Vec<String> = ["x", "y", "z"].iter().map(|s| s.to_string()).collect();

    // Desired column order: z, x, y
    let desired: Vec<String> = ["z", "x", "y"].iter().map(|s| s.to_string()).collect();

    let heatmap = Heatmap::new()
        .with_data(data)
        .with_labels(row_labels, col_labels)
        .with_x_categories(desired.clone());

    // After reordering, column 0 should be z (10, 20, 30)
    assert_eq!(
        heatmap.data[0][0], 10.0,
        "col 0 row 0 should be z-value for A"
    );
    assert_eq!(
        heatmap.data[1][0], 20.0,
        "col 0 row 1 should be z-value for B"
    );
    assert_eq!(
        heatmap.data[2][0], 30.0,
        "col 0 row 2 should be z-value for C"
    );
    assert_eq!(heatmap.col_labels.as_deref(), Some(desired.as_slice()));

    let plots = vec![Plot::Heatmap(heatmap)];
    let layout = Layout::auto_from_plots(&plots)
        .with_title("Heatmap — cols reordered z, x, y")
        .with_x_categories(desired);
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    common::write_test_output("test_outputs/heatmap_x_categories.svg", svg.clone()).unwrap();
    assert!(svg.contains("<svg"));
}

/// Full phylo+heatmap alignment workflow: build a tree from a distance matrix,
/// get leaf order, reorder heatmap rows to match, and render both side by side
/// using Figure so the tree and heatmap appear in adjacent cells.
#[test]
fn test_phylo_heatmap_alignment() {
    let labels_str = ["Wolf", "Cat", "Whale", "Human"];
    let labels: Vec<String> = labels_str.iter().map(|s| s.to_string()).collect();

    // Pairwise distance matrix — Wolf/Cat close, Whale/Human close
    let dist = vec![
        vec![0.0, 0.5, 0.9, 0.8],
        vec![0.5, 0.0, 0.9, 0.8],
        vec![0.9, 0.9, 0.0, 0.7],
        vec![0.8, 0.8, 0.7, 0.0],
    ];

    let tree = PhyloTree::from_distance_matrix(&labels_str, &dist).with_phylogram();
    let leaf_order = tree.leaf_labels_top_to_bottom(); // top-to-bottom tree order

    // Build a heatmap using the same distance matrix, rows reordered to match tree.
    // with_y_categories takes top-to-bottom order; first leaf ends up at the top of
    // the heatmap. row_labels is stored bottom-to-top for Layout::with_y_categories.
    let heatmap = Heatmap::new()
        .with_data(dist)
        .with_labels(labels, vec![])
        .with_y_categories(leaf_order.clone());

    // The last leaf (bottom of tree) should be in data row 0 (bottom of heatmap).
    let last_leaf = leaf_order.last().unwrap().as_str();
    let last_leaf_idx_in_original = labels_str.iter().position(|&s| s == last_leaf).unwrap();
    assert_eq!(
        heatmap.data[0][last_leaf_idx_in_original], 0.0,
        "diagonal must be 0.0: bottom-of-tree leaf should be in data row 0"
    );

    // row_labels is bottom-to-top — pass directly to Layout::with_y_categories
    let layout_cats = heatmap.row_labels.clone().unwrap();

    let tree_plots = vec![Plot::PhyloTree(tree)];
    let heatmap_plots = vec![Plot::Heatmap(heatmap)];

    let tree_layout = Layout::auto_from_plots(&tree_plots).with_title("UPGMA Tree");
    let heatmap_layout = Layout::auto_from_plots(&heatmap_plots)
        .with_title("Distance Matrix")
        .with_y_categories(layout_cats);

    // 1 row × 2 cols: tree on left, heatmap on right
    let figure = Figure::new(1, 2)
        .with_plots(vec![tree_plots, heatmap_plots])
        .with_layouts(vec![tree_layout, heatmap_layout])
        .with_title("Phylo + Heatmap — aligned leaf order");

    let svg = SvgBackend.render_scene(&figure.render());
    common::write_test_output("test_outputs/heatmap_phylo_alignment.svg", svg.clone()).unwrap();
    assert!(svg.contains("<svg"));
}

/// Refactor regression: ensure `colorbar_linear` produces the same colorbar
/// output for Heatmap as the pre-refactor inlined closure. Pins a few
/// characteristic bytes from the gradient so that silent normalization drift
/// would be caught.
#[test]
fn test_heatmap_colorbar_regression() {
    let data = vec![vec![0.0, 50.0, 100.0], vec![25.0, 75.0, 50.0]];
    let heatmap = Heatmap::new()
        .with_data(data)
        .with_color_map(ColorMap::Viridis);
    let plots = vec![Plot::Heatmap(heatmap)];
    let layout = Layout::auto_from_plots(&plots).with_title("Colorbar regression");
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));

    // The colorbar tick axis should show the full data range — min 0, max 100.
    assert!(
        svg.contains(">0<") || svg.contains(">0.0"),
        "colorbar min tick (0) should appear"
    );
    assert!(
        svg.contains(">100<") || svg.contains(">100.0"),
        "colorbar max tick (100) should appear"
    );
    // Viridis endpoints — first stop should be dark-purple-ish, last should be
    // yellow-ish. The SVG gradient inlines stops as hex colors.
    // Viridis(0.0) = #440154, Viridis(1.0) = #fde725 (colorous crate).
    assert!(
        svg.contains("#440154") || svg.contains("#450154"),
        "Viridis gradient should start near #440154"
    );
    assert!(
        svg.contains("#fde725") || svg.contains("#fdea10"),
        "Viridis gradient should end near #fde725"
    );
}

#[test]
fn test_heatmap_x_range() {
    let data = vec![vec![1.0, 2.0, 3.0], vec![4.0, 5.0, 6.0]];
    let hm = Heatmap::new().with_data(data).with_x_range(-10.0, 10.0);
    let plots = vec![Plot::Heatmap(hm)];
    let layout = Layout::auto_from_plots(&plots).with_x_label("X");
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    assert!(svg.contains("<svg"));
    // x-axis should reflect the custom range
    assert!(svg.contains("-10") || svg.contains("10"));
}

#[test]
fn test_heatmap_y_range() {
    let data = vec![vec![1.0, 2.0], vec![3.0, 4.0], vec![5.0, 6.0]];
    let hm = Heatmap::new().with_data(data).with_y_range(-4.0, 4.0);
    let plots = vec![Plot::Heatmap(hm)];
    let layout = Layout::auto_from_plots(&plots).with_y_label("Y");
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    assert!(svg.contains("<svg"));
    assert!(svg.contains("-4") || svg.contains("4"));
}

#[test]
fn test_heatmap_xy_range() {
    let data = vec![
        vec![10.0, 20.0, 30.0, 40.0],
        vec![50.0, 60.0, 70.0, 80.0],
        vec![90.0, 80.0, 70.0, 60.0],
        vec![50.0, 40.0, 30.0, 20.0],
    ];
    let hm = Heatmap::new()
        .with_data(data)
        .with_x_range(-10.0, 10.0)
        .with_y_range(-4.0, 4.0);
    let plots = vec![Plot::Heatmap(hm)];
    let layout = Layout::auto_from_plots(&plots)
        .with_title("Scalar Field")
        .with_x_label("X (m)")
        .with_y_label("Y (m)");
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    std::fs::create_dir_all("test_outputs").unwrap();
    common::write_test_output("test_outputs/heatmap_xy_range.svg", &svg).unwrap();
    assert!(svg.contains("<svg"));
}

#[test]
fn test_heatmap_default_range_unchanged() {
    // Verify default behaviour is identical to before: bounds are 0.5..cols+0.5
    let data = vec![vec![1.0, 2.0], vec![3.0, 4.0]];
    let hm = Heatmap::new().with_data(data);
    let plots = [Plot::Heatmap(hm)];
    let b = plots[0].bounds().unwrap();
    assert_eq!(b, ((0.5, 2.5), (0.5, 2.5)));
}

#[test]
fn test_heatmap_custom_range_bounds() {
    let data = vec![vec![1.0, 2.0, 3.0], vec![4.0, 5.0, 6.0]];
    let hm = Heatmap::new()
        .with_data(data)
        .with_x_range(-10.0, 10.0)
        .with_y_range(-4.0, 4.0);
    let plots = [Plot::Heatmap(hm)];
    let b = plots[0].bounds().unwrap();
    assert_eq!(b, ((-10.0, 10.0), (-4.0, 4.0)));
}

#[test]
fn test_heatmap_cell_size_default() {
    let hm = Heatmap::new().with_data(vec![vec![1.0, 2.0], vec![3.0, 4.0]]);
    assert_eq!(hm.cell_size, None, "default cell_size should be automatic");
    // Automatic: flush below 8 px, a 1% gap from 8 px up.
    assert_eq!(hm.effective_cell_size(7.9), 1.0);
    assert_eq!(hm.effective_cell_size(8.0), 0.99);
    assert_eq!(hm.effective_cell_size(f64::INFINITY), 0.99);
    // A value set by the user wins at any size.
    let gapped = hm.with_cell_size(0.9);
    assert_eq!(gapped.effective_cell_size(2.0), 0.9);
}

/// Parse all (x, width) pairs from SVG `<rect>` elements.
fn parse_rect_xw(svg: &str) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for chunk in svg.split("<rect ") {
        let x = chunk
            .split("x=\"")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .and_then(|s| s.parse::<f64>().ok());
        let w = chunk
            .split("width=\"")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .and_then(|s| s.parse::<f64>().ok());
        if let (Some(x), Some(w)) = (x, w) {
            out.push((x, w));
        }
    }
    out
}

/// Find the first run of exactly `n` consecutive rects that all have the same width
/// (within 1px). This isolates the heatmap cell batch from the colorbar (50 slices)
/// and background/legend rects (different widths).
fn extract_cell_rects_n(rects: &[(f64, f64)], n: usize) -> Vec<(f64, f64)> {
    let mut i = 0;
    while i + n <= rects.len() {
        let w0 = rects[i].1;
        let run: Vec<_> = rects[i..]
            .iter()
            .take_while(|&&(_, w)| (w - w0).abs() < 1.0)
            .copied()
            .collect();
        if run.len() == n {
            return run;
        }
        i += run.len().max(1);
    }
    vec![]
}

#[test]
fn test_heatmap_cell_size_gap_default() {
    // Default cell_size=0.99: each rendered rect width should be < the natural step width.
    // Use a 1-row × 4-col grid on a fixed-width canvas to make the step predictable.
    let data = vec![vec![1.0, 2.0, 3.0, 4.0]];
    let hm = Heatmap::new().with_data(data);
    let plots = vec![Plot::Heatmap(hm)];
    let layout = Layout::auto_from_plots(&plots).with_width(500.0);
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    std::fs::create_dir_all("test_outputs").unwrap();
    common::write_test_output("test_outputs/heatmap_cell_size_gap.svg", &svg).unwrap();

    let all_rects = parse_rect_xw(&svg);
    let cells = extract_cell_rects_n(&all_rects, 4);
    assert_eq!(cells.len(), 4, "expected 4 cell rects");

    // Adjacent cells must have a gap: right edge of cell[j] < left edge of cell[j+1].
    let mut sorted = cells.clone();
    sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    for w in sorted.windows(2) {
        let right = w[0].0 + w[0].1;
        let next_left = w[1].0;
        assert!(
            right < next_left + 1e-3,
            "default cell_size=0.99: right edge {right:.3} should be < next left {next_left:.3}"
        );
    }
}

#[test]
fn test_heatmap_cell_size_flush() {
    // cell_size=1.0: cells must overlap (right edge of cell[j] > left edge of cell[j+1])
    // so SVG anti-aliasing hairlines are covered.
    let data = vec![vec![1.0, 2.0, 3.0, 4.0]];
    let hm = Heatmap::new().with_data(data).with_cell_size(1.0);
    assert_eq!(hm.cell_size, Some(1.0));
    let plots = vec![Plot::Heatmap(hm)];
    let layout = Layout::auto_from_plots(&plots).with_width(500.0);
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    common::write_test_output("test_outputs/heatmap_flush.svg", &svg).unwrap();

    let all_rects = parse_rect_xw(&svg);
    let cells = extract_cell_rects_n(&all_rects, 4);
    assert_eq!(cells.len(), 4, "expected 4 cell rects");

    // Adjacent cells must overlap: right edge of cell[j] > left edge of cell[j+1].
    let mut sorted = cells.clone();
    sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    for w in sorted.windows(2) {
        let right = w[0].0 + w[0].1;
        let next_left = w[1].0;
        assert!(
            right > next_left,
            "cell_size=1.0: right edge {right:.3} should overlap next left {next_left:.3}"
        );
    }
}

#[test]
fn test_heatmap_cell_size_clamp() {
    let hm = Heatmap::new()
        .with_data(vec![vec![1.0]])
        .with_cell_size(2.0);
    assert_eq!(
        hm.cell_size,
        Some(1.0),
        "cell_size should be clamped to 1.0"
    );
    let hm2 = Heatmap::new()
        .with_data(vec![vec![1.0]])
        .with_cell_size(0.1);
    assert_eq!(
        hm2.cell_size,
        Some(0.5),
        "cell_size should be clamped to 0.5"
    );
    let hm3 = Heatmap::new()
        .with_data(vec![vec![1.0]])
        .with_cell_size(f64::NAN);
    assert_eq!(hm3.cell_size, None, "a NaN cell size should be ignored");
}

/// Widths of the cells of a 1-row heatmap with `cols` columns drawn 500 px wide,
/// sorted left to right, plus the output SVG.
fn one_row_cells(hm: Heatmap, cols: usize) -> (Vec<(f64, f64)>, String) {
    let plots = vec![Plot::Heatmap(hm)];
    let layout = Layout::auto_from_plots(&plots).with_width(500.0);
    let svg = SvgBackend::new()
        .with_rect_batching(false)
        .render_scene(&render_multiple(plots, layout));
    let mut cells = extract_cell_rects_n(&parse_rect_xw(&svg), cols);
    assert_eq!(cells.len(), cols, "expected {cols} cell rects");
    cells.sort_by(|a, b| a.0.total_cmp(&b.0));
    (cells, svg)
}

/// Set H: on a dense grid even the 1% gap renders as a visible grid, so cells
/// under 8 px are drawn flush by default. Setting a cell size keeps the gaps.
#[test]
fn test_heatmap_dense_grid_goes_flush_by_default() {
    let data = vec![(0..120).map(|v| v as f64).collect::<Vec<_>>()];
    let (cells, svg) = one_row_cells(Heatmap::new().with_data(data.clone()), 120);
    common::write_test_output("test_outputs/heatmap_dense_auto_flush.svg", &svg).unwrap();
    assert!(
        cells[0].1 < 8.0,
        "cells should be under 8 px: {}",
        cells[0].1
    );
    for w in cells.windows(2) {
        assert!(
            w[0].0 + w[0].1 > w[1].0,
            "dense cells should overlap their neighbour: {:?} {:?}",
            w[0],
            w[1]
        );
    }

    let (cells, _) = one_row_cells(Heatmap::new().with_data(data).with_cell_size(0.99), 120);
    for w in cells.windows(2) {
        assert!(
            w[0].0 + w[0].1 < w[1].0 + 1e-3,
            "an explicit 0.99 should keep the gaps: {:?} {:?}",
            w[0],
            w[1]
        );
    }
}

/// Flush cells overlap their neighbours, but they are one `RectBatch`, so the
/// SVG still writes them as one path per colour (a two-colour 60 x 60 grid).
#[test]
fn test_heatmap_flush_cells_still_batch() {
    let data: Vec<Vec<f64>> = (0..60)
        .map(|i| (0..60).map(|j| ((i + j) % 2) as f64).collect())
        .collect();
    let plots = vec![Plot::Heatmap(Heatmap::new().with_data(data))];
    let layout = Layout::auto_from_plots(&plots)
        .with_width(500.0)
        .with_height(500.0);
    let svg = SvgBackend::new().render_scene(&render_multiple(plots, layout));
    common::write_test_output("test_outputs/heatmap_flush_batched.svg", &svg).unwrap();
    assert!(
        svg.matches("<rect").count() < 100,
        "3,600 flush cells should not be written as separate rects"
    );
    // One path per colour, each holding 1,800 cells.
    assert!(
        svg.matches("zm").count() >= 2 * 1799,
        "cells should be batched"
    );
}

/// #140: `with_legend` titles the colour bar (it used to be dropped).
#[test]
fn test_heatmap_colorbar_title() {
    let grid: Vec<Vec<f64>> = (0..10)
        .map(|r| (0..20).map(|c| (r * c) as f64).collect())
        .collect();
    let plots = vec![Plot::Heatmap(
        Heatmap::new().with_data(grid).with_legend("dB"),
    )];
    let layout = Layout::auto_from_plots(&plots);
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    common::write_test_output("test_outputs/heatmap_colorbar_title.svg", svg.clone()).unwrap();
    assert!(svg.contains(">dB<"), "colour bar title missing");
}

/// The first `n` filled rects (the cells, drawn before the colour bar) as
/// (y, height), row by row, bottom row first.
fn cell_rects(svg: &str, n: usize) -> Vec<(f64, f64)> {
    let attr = |tag: &str, name: &str| -> f64 {
        let key = format!(" {name}=\"");
        let start = tag.find(&key).unwrap() + key.len();
        tag[start..].split('"').next().unwrap().parse().unwrap()
    };
    svg.split("<rect")
        .skip(1)
        .map(|t| t.split('>').next().unwrap())
        .filter(|t| t.contains("fill=\"#"))
        .take(n)
        .map(|t| (attr(t, "y"), attr(t, "height")))
        .collect()
}

/// #141: on a log y axis, rows given a range are spread evenly in log units,
/// so each row has the same height and the axis stays on the data.
#[test]
fn test_heatmap_rows_follow_a_log_y_axis() {
    use kuva::render::layout::ComputedLayout;
    let grid: Vec<Vec<f64>> = (0..10)
        .map(|r| (0..20).map(|c| (r * c) as f64).collect())
        .collect();
    let plots = vec![Plot::Heatmap(
        Heatmap::new()
            .with_data(grid)
            .with_x_range(0.0, 10.0)
            .with_y_range(50.0, 10000.0)
            .with_tooltips(), // keeps each cell its own <rect>
    )];
    let layout = Layout::auto_from_plots(&plots).with_log_y();
    let computed = ComputedLayout::from_layout(&layout);
    assert_eq!(computed.y_range, (50.0, 10000.0), "axis stays on the data");
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    common::write_test_output("test_outputs/heatmap_log_y.svg", svg.clone()).unwrap();
    let rows: Vec<(f64, f64)> = cell_rects(&svg, 200).into_iter().step_by(20).collect();
    assert_eq!(rows.len(), 10);
    let h0 = rows[0].1;
    assert!(
        rows.iter().all(|(_, h)| (h - h0).abs() < 0.01),
        "equal row heights: {rows:?}"
    );
}

/// Explicit edges place each row on its own band: linear 1 kHz bins on a log
/// axis get taller towards the bottom.
#[test]
fn test_heatmap_explicit_row_edges() {
    use kuva::render::layout::ComputedLayout;
    let grid: Vec<Vec<f64>> = (0..4).map(|r| vec![r as f64; 3]).collect();
    let edges = [100.0, 1100.0, 2100.0, 3100.0, 4100.0];
    let plots = vec![Plot::Heatmap(
        Heatmap::new()
            .with_data(grid)
            .with_y_edges(edges)
            .with_tooltips(),
    )];
    let layout = Layout::auto_from_plots(&plots).with_log_y();
    let computed = ComputedLayout::from_layout(&layout);
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    let rows: Vec<(f64, f64)> = cell_rects(&svg, 12).into_iter().step_by(3).collect();
    for (i, (y, h)) in rows.iter().enumerate() {
        let (top, bottom) = (computed.map_y(edges[i + 1]), computed.map_y(edges[i]));
        assert!((y - top).abs() < 0.01, "row {i} top");
        // The default cell size draws each cell at 99% of its band.
        assert!((h - 0.99 * (bottom - top)).abs() < 0.01, "row {i} height");
    }
    assert!(
        rows[0].1 > rows[3].1,
        "lowest linear bin is tallest on a log axis"
    );
}

/// Edges that don't match the row count are ignored (with a warning) and the
/// rows fall back to the default spacing.
#[test]
fn test_heatmap_bad_edges_fall_back() {
    let grid: Vec<Vec<f64>> = (0..4).map(|r| vec![r as f64; 3]).collect();
    let plain = vec![Plot::Heatmap(Heatmap::new().with_data(grid.clone()))];
    let bad = vec![Plot::Heatmap(
        Heatmap::new().with_data(grid).with_y_edges([0.0, 1.0, 2.0]),
    )];
    let render = |plots: Vec<Plot>| {
        let layout = Layout::auto_from_plots(&plots);
        SvgBackend.render_scene(&render_multiple(plots, layout))
    };
    assert_eq!(render(bad), render(plain));
}

#[test]
fn tiny_span_heatmap_cells_reach_the_colour_bar_top() {
    let top = ColorMap::Viridis.map(1.0);
    let heatmap = Heatmap::new()
        .with_data(vec![vec![1e-16, 2e-16], vec![2e-16, 2e-16]])
        .with_color_map(ColorMap::Viridis);
    let plots = vec![Plot::Heatmap(heatmap)];
    let layout = Layout::auto_from_plots(&plots);
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    let n = svg.matches(&format!("fill=\"{top}\"")).count();
    assert!(
        n >= 2,
        "the max cells should use the colour bar's top colour, not only the bar itself"
    );
}

#[test]
fn heatmap_infinite_cell_does_not_flatten_the_other_colours() {
    // The colour range included the infinite cell, so every finite cell got
    // the bottom colour and the colour bar was left out. Now the range is
    // taken from the finite cells and the infinite one gets the top colour.
    let heatmap = Heatmap::new()
        .with_data(vec![vec![1.0, 2.0], vec![3.0, f64::INFINITY]])
        .with_color_map(ColorMap::Viridis)
        .with_legend("dB");
    let plots = vec![Plot::Heatmap(heatmap)];
    let layout = Layout::auto_from_plots(&plots);
    let svg = SvgBackend::new()
        .with_rect_batching(false)
        .render_scene(&render_multiple(plots, layout));
    common::write_test_output("test_outputs/heatmap_infinite_cell.svg", svg.clone()).unwrap();
    // Cells are the wide rects; the colour bar's are narrow.
    let cells: Vec<&str> = svg
        .split("<rect")
        .skip(1)
        .filter(|r| {
            r.split("width=\"")
                .nth(1)
                .and_then(|w| w[..w.find('"')?].parse::<f64>().ok())
                .is_some_and(|w| w > 50.0 && w < 400.0)
        })
        .collect();
    assert_eq!(cells.len(), 4, "{cells:?}");
    let count = |t: f64| {
        let c = format!("fill=\"{}\"", ColorMap::Viridis.map(t));
        cells.iter().filter(|r| r.contains(&c)).count()
    };
    assert_eq!(count(0.0), 1, "{cells:?}");
    assert_eq!(count(0.5), 1, "{cells:?}");
    assert_eq!(count(1.0), 2, "{cells:?}");
    assert!(svg.contains(">dB</text>"), "colour bar missing");
}

fn cell_texts(hm: Heatmap) -> Vec<String> {
    let plots = vec![Plot::Heatmap(hm)];
    let layout = Layout::auto_from_plots(&plots);
    render_multiple(plots, layout)
        .elements
        .iter()
        .filter_map(|p| match p {
            kuva::render::render::Primitive::Text { content, .. } => Some(content.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn heatmap_value_format_writes_cells_and_tooltips() {
    use kuva::plot::ValueFormat;
    // Integer data (an edit-distance matrix) printed as 3.00 before the
    // format was configurable. The default now drops the decimals.
    let data = || vec![vec![0.0, 1.0, 2.0], vec![3.0, 0.25, -0.001]];
    let t = cell_texts(Heatmap::new().with_data(data()).with_values());
    for v in ["0", "1", "2", "3", "0.25"] {
        assert!(t.iter().any(|x| x == v), "{v} missing: {t:?}");
    }
    assert!(!t.iter().any(|x| x == "3.00" || x == "-0"), "{t:?}");

    let t = cell_texts(
        Heatmap::new()
            .with_data(data())
            .with_values()
            .with_value_format(ValueFormat::Fixed(2)),
    );
    for v in ["3.00", "0.25", "0.00"] {
        assert!(t.iter().any(|x| x == v), "{v} missing: {t:?}");
    }
    assert!(!t.iter().any(|x| x == "-0.00"), "{t:?}");

    let t = cell_texts(
        Heatmap::new()
            .with_data(data())
            .with_values()
            .with_value_format(ValueFormat::Integer),
    );
    assert!(
        t.iter().any(|x| x == "3") && !t.iter().any(|x| x == "0.25"),
        "{t:?}"
    );

    // Tooltips use the same format.
    let plots = vec![Plot::Heatmap(
        Heatmap::new()
            .with_data(data())
            .with_labels(
                vec!["r1".into(), "r2".into()],
                vec!["a".into(), "b".into(), "c".into()],
            )
            .with_tooltips()
            .with_value_format(ValueFormat::Fixed(1)),
    )];
    let layout = Layout::auto_from_plots(&plots);
    let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
    assert!(svg.contains("<title>r2, a: 3.0</title>"), "{svg}");
}
