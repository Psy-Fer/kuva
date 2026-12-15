# Limits and Warnings

Rendering in kuva never fails: every call to `render_multiple` returns a `Scene`. When rendering has to change or leave out something the plots asked for, it records a warning on the scene instead of stopping. Examples are an axis break that can't apply to the axis it was set on, or a size limit that makes a plot use a cheaper method.

## Reading warnings

**Library.** `Scene::warnings` is a list of `RenderWarning`, each with a short stable `code` and a `message` for people:

```rust,no_run
use kuva::prelude::*;
use kuva::render::render::render_multiple;

let bar = BarPlot::new().with_bar("a", 1.0).with_bar("b", 2.0);
let plots = vec![Plot::Bar(bar)];
let layout = Layout::auto_from_plots(&plots).with_y_break(5.0, 50.0);
let scene = render_multiple(plots, layout);
for w in &scene.warnings {
    eprintln!("{}: {}", w.code, w.message);
}
let svg = SvgBackend::new().render_scene(&scene);
```

Match on `code` if your program needs to react to a particular warning; the message wording may change between releases, the codes will not. The same warning from several panels of a `Figure` is listed once.

A message can quote text from the plot, such as a calendar period label. Control characters in it (newlines, escape sequences) are written as `\u{..}` escapes, so printing a warning can't start a new line or change the terminal.

The one-call helpers (`render_to_svg`, `render_to_png`, `render_to_raster`, `render_to_pdf`, `render_to_pdf_multi`) return only the output, so they print the warnings on stderr, prefixed with `kuva: warning:`. Use `render_multiple` when you want them as data.

**CLI.** Every subcommand prints the scene's warnings on stderr as `warning: <message>`. They never go to stdout, so an SVG piped from stdout stays clean. The exit status is still 0: the figure was written.

## Warnings

| Code | When |
|------|------|
| `axis_break.ignored` | An x or y axis break was requested but can't apply: it needs `lo < hi` strictly inside the range of a linear axis, and isn't supported on log, categorical, equal-aspect, twin-y or candlestick axes. The plot is drawn without the break. See [Axis Breaks](./axis_break.md). |
| `axis_break.points_in_gap` | Some scatter points or line vertices fall inside an axis break. They are drawn as crosses in the gap; the message gives the count. |
| `bar.legend_mismatch` | A `BarPlot` legend has a different number of labels from the bars in its first group, or the plot has no bars. The legend lists one entry per label that has a bar, and none when there are no bars. The `kuva bar` CLI with several `--y` columns hits the empty case when no row is left after NA handling. |
| `brackets.overflow` | An explicit axis max leaves too little room for the significance brackets, so the top ones are drawn outside the plot. See [Significance Brackets](./significance.md). |
| `brick.strigar_rejected` | Some `BrickPlot` STRIGAR rows were rejected (old `\|`/`@` format, an unreadable character, over a brick limit, a k-mer longer than 10,000 characters or more than 100,000 runs) and are drawn empty. The message gives the number of rows and the first; `BrickPlot::strigar_issues` has the details. See [Brick Plot](../plots/brick.md). |
| `calendar.period_skipped` | A calendar period has a start or end that is not a valid `YYYY-MM-DD` date, or ends before it starts. The period is not drawn; the others are. One warning per period for the first 10 (`kuva::plot::calendar::MAX_PERIOD_WARNINGS`), then one warning that counts the rest. See [Calendar Heatmap](../plots/calendar.md). |
| `calendar.too_many_days` | The calendar periods cover more than `kuva::plot::calendar::MAX_CALENDAR_DAYS` (36,600, about 100 years) days in total. The first 36,600 days are drawn and the rest are left out. `CalendarPlot::check_periods` returns this as an error, and the CLI refuses such input. See [Calendar Heatmap](../plots/calendar.md). |
| `chord.not_square` | A chord matrix has a row whose length differs from the number of rows. The chord diagram is not drawn. See [Chord Diagram](../plots/chord.md). |
| `clustermap.not_clustered` | A clustermap axis asked for clustering has more than `MAX_CLUSTER_LEAVES` (2,000) rows or columns. That axis keeps its data order with no dendrogram. See [Clustermap](../plots/clustermap.md). |
| `clustermap.duplicate_labels` | Two or more rows (or columns) of a clustermap share a label. All of them are kept and drawn; a supplied tree's leaves with that label take them in data order. See [Clustermap](../plots/clustermap.md). |
| `clustermap.tree_mismatch` | A tree given with `with_row_tree` or `with_col_tree` has leaves that match no row (or column) label, or more leaves with a label than rows (or columns) that have it. Each matched row or column is drawn once and that dendrogram is not drawn. See [Clustermap](../plots/clustermap.md). |
| `count.capped` | A count given to a plot is over its limit, and the limit is drawn instead. The limit is `MAX_COUNT_OPTION` (1,000) for polar `theta_divisions` and `r_grid_lines`, the `grid_lines` of radar, rose, ternary and 3D plots, contour `n_levels` and horizon `n_bands`, `MAX_BINS` (10,000) for histogram and joint-plot bins, 1,000 bearing bins for `RosePlot::with_bearing_data`, and `MAX_KDE_SAMPLES` (10,000) for the `kde_samples` of histogram, density, violin, ridgeline and raincloud plots and ECDF `smooth_samples`. The message names the count. |
| `hexbin.z_mismatch` | A `HexbinPlot` reducing `z` (any `ZReduce` but `Count`) has a different number of `z` values from points. Points past the end of `z` are left out of the hexagons and the colour bar; extra `z` values are ignored. |
| `labels.repel_skipped` | More than `MAX_REPEL_LABELS` (1,000) labels asked for repulsion (scatter, volcano or Manhattan `LabelStyle::Repel`, or network `with_repel_labels`). The labels are drawn without repulsion. See [Scatter Plot](../plots/scatter.md). |
| `logo.rows_capped` | A wrapped sequence logo needs more than `kuva::render::logo_render::MAX_LOGO_ROWS` (200) rows. The first 200 rows are drawn and the rest are left out. See [Sequence Logo](../plots/logo.md). |
| `network.layout_fallback` | A network using the Kamada-Kawai layout has a connected component of more than `MAX_KAMADA_KAWAI_NODES` (1,000) nodes. That component is laid out with the force-directed layout. See [Network Plot](../plots/network.md). |
| `sankey.columns_compacted` | A Sankey node's explicit column is at or past the node count, so most columns would be empty. The columns that are used are numbered in order from 0 instead, which removes the empty ones; the left-to-right order is kept. Diagrams whose columns are all below the node count are drawn as given, gaps included. |
| `sankey.order_partial` | Sankey crossing reduction on an alluvial diagram would have to score more alluvium-axis cells than its work budget (2,000,000) to try every rotation of the node cycle, so it scored only some evenly spaced rotations. The order may have more crossings than a full search would find. See [Sankey Diagram](../plots/sankey.md#limits). |
| `sankey.order_skipped` | Sankey crossing reduction was asked for, but the diagram has more than `MAX_CROSSING_REDUCTION_NODES` (500) nodes, or an alluvial diagram has more than `MAX_CROSSING_REDUCTION_CELLS` (2,000,000) axes times alluvia. Nodes keep input order. See [Sankey Diagram](../plots/sankey.md#limits). |
| `streamgraph.too_many_cells` | A streamgraph has more than `MAX_STREAM_CELLS` (2,000,000) cells (series times `x` values). It is not drawn. `kuva streamgraph` exits with an error instead. See [Streamgraph](../plots/streamgraph.md#limits). |
| `swarm.budget` | A beeswarm (strip plot `with_swarm`, or a box or violin swarm overlay) tried `MAX_SWARM_CANDIDATE_CHECKS` (20,000,000) positions in one group and stopped. The remaining points are drawn on the centre line. See [Strip Plot](../plots/strip.md). |
| `waffle.too_many_cells` | A waffle grid has more than `MAX_WAFFLE_CELLS` (1,000,000) cells (`rows` times `cols`). The grid is not drawn; the legend still lists the categories, with zero cells each. See [Waffle Chart](../plots/waffle.md). |

## Limits that are errors

A few inputs are refused outright rather than drawn differently:

- **PNG size.** The PNG backend draws at most `MAX_RASTER_PIXELS` (2^28, about 16,384 x 16,384) pixels after scaling. A larger image is an `Err` from `RasterBackend::render_scene` and the one-call PNG helpers, and an error message from the CLI. Use a smaller `--width`/`--height` or `--scale`, or SVG output.
- **CLI matrices.** A heatmap or clustermap input, and the matrix pivoted from long-format input (`heatmap --long-format`, `rose --group-by`, `surface3d`, and `bar --color-by` when it draws a grouped chart), may have at most 1,000,000 cells.
- **CLI column globs.** The globs given to one multi-column argument may make at most 2^25 comparisons against header names in total. See [Ranges and globs](../cli/index.md#ranges-and-globs-multi-column-arguments).
- **CLI parquet input.** A parquet file may give at most 100,000,000 cells (rows times selected columns) and 2 GiB of cell text, and one decoded batch of 8,192 rows may hold at most 1 GiB. Columns kuva can't show as text (binary, nested, timestamp and decimal types) are not decoded. A parquet file declares its own row count, and its encodings can describe millions of rows in a few bytes, so a small file can expand to far more data than its size suggests. See [Parquet input](../cli/index.md#parquet-input).
- **Fonts.** Collections over 1,024 faces, or listing a face twice, fail to register, and so do files over 512 MiB or with more name records than the limits allow. See [Fonts](./fonts.md#limits).
- **CLI terminal size.** `--term-width` may be at most 2000 and `--term-height` at most 1000.
- **CLI counts.** `histogram --bins` may be at most 10,000. `hist2d --bins-x` and `--bins-y` must be at least 1, and their product at most 1,000,000. `contour --levels`, `horizon --n-bands`, `polar --theta-divisions` and the `--grid-lines` of `radar`, `rose`, `ternary`, `scatter3d`, `surface3d` and `quiver3d` may be at most 1,000; `--levels` and `--n-bands` must be at least 1. `waffle --rows` times `--cols` may be at most 1,000,000.

## Size limits that change the output

These print nothing to `Scene::warnings`; the output just leaves the oversized part out or draws it more simply.

- **PNG text.** A glyph bitmap with more pixels than four times the canvas (or 1,000,000 on a small canvas) is not drawn. Only a font size far beyond the canvas reaches it.
- **PNG math** (`typst-math`). A typeset `$...$` label whose image would have more than `MAX_MATH_PIXMAP_PIXELS` (2^24, for example 8,192 x 2,048) pixels is drawn as plain Unicode text instead, with a one-time message on stderr. SVG and PDF output are not limited this way.
- **2D histogram grid.** `Histogram2D::with_data` makes at most `histogram2d::MAX_CELLS` (1,000,000) bins: `bins_x` is limited to that, then `bins_y` to `MAX_CELLS / bins_x`. A bin count of 0 is used as 1.
- **Axis ranges.** Every resolved axis range is finite. A linear axis end is kept within `±f64::MAX / 2`, so the span of the axis stays finite. A log axis end is kept within `f64::MAX`: data above `1e308` would round up to `1e309`, which is infinite, so the axis ends at `f64::MAX` instead, off its last tick. An infinite or NaN limit passed to `with_x_axis_max` and the like is handled the same way, with NaN treated as the end of an empty axis. Data past a clamped end is drawn outside the axis, as with any explicit limit.
- **Terminal size.** `TerminalBackend` draws at most `MAX_TERM_COLS` x `MAX_TERM_ROWS` (2000 x 1000) cells, and `Layout::with_term_rows` keeps at most 1000; larger sizes are drawn at the limit.
- **Fonts.** A registered TrueType face with a glyph built from more than 1,024 outlines draws as DejaVu Sans. See [Fonts](./fonts.md#limits).

Some older checks still print straight to stderr instead of recording a warning: heatmap bin edges that don't fit the data, sequence logo input problems, `$...$` labels the math typesetter refuses, and a log axis with no positive data. They will move to `Scene::warnings` over time.
