pub use crate::plot::colormap::ColorMap;
use crate::plot::value_format::ValueFormat;

/// Cells drawn smaller than this many pixels, in width or height, are drawn
/// flush unless [`Heatmap::with_cell_size`] was called.
pub const AUTO_FLUSH_BELOW_PX: f64 = 8.0;

/// Builder for a heatmap.
///
/// Renders a two-dimensional grid of colored cells. Cell color encodes the
/// numeric value — each cell is mapped through a [`ColorMap`] after
/// normalizing values to `[0.0, 1.0]` relative to the data range. A colorbar
/// is always shown in the right margin.
///
/// ## Axis labels
///
/// To display axis tick labels, pass them to
/// [`Layout::with_x_categories`](crate::render::layout::Layout::with_x_categories)
/// (column labels) and
/// [`Layout::with_y_categories`](crate::render::layout::Layout::with_y_categories)
/// (row labels).
///
/// ## Row / column reordering (e.g. phylogenetic alignment)
///
/// Call [`with_labels`](Heatmap::with_labels) first to associate each row and
/// column with a name. Then call [`with_y_categories`](Heatmap::with_y_categories)
/// or [`with_x_categories`](Heatmap::with_x_categories) with the desired order
/// to **reorder the data matrix in-place** and update the stored labels.
///
/// ```rust,no_run
/// use kuva::plot::{Heatmap, PhyloTree};
/// use kuva::render::layout::Layout;
/// use kuva::render::plots::Plot;
///
/// let labels: Vec<String> = ["A","B","C","D","E"].iter().map(|s| s.to_string()).collect();
/// let data = vec![
///     vec![0.0, 1.0, 1.0, 1.0, 1.0],
///     vec![1.0, 0.0, 0.4, 1.0, 1.0],
///     vec![1.0, 0.4, 0.0, 1.0, 1.0],
///     vec![1.0, 1.0, 1.0, 0.0, 1.0],
///     vec![1.0, 1.0, 1.0, 1.0, 0.0],
/// ];
///
/// let label_refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
/// let tree = PhyloTree::from_distance_matrix(&label_refs, &data);
/// let leaf_order = tree.leaf_labels_top_to_bottom();
///
/// let heatmap = Heatmap::new()
///     .with_data(data)
///     .with_labels(labels, vec![])    // record original row order
///     .with_y_categories(leaf_order); // first leaf → top of heatmap
///
/// // row_labels is stored bottom-to-top — pass to Layout directly
/// let layout_cats = heatmap.row_labels.clone().unwrap();
/// let plots: Vec<Plot> = vec![Plot::PhyloTree(tree), Plot::Heatmap(heatmap)];
/// let layout = Layout::auto_from_plots(&plots)
///     .with_y_categories(layout_cats); // axis tick labels in matching order
/// ```
///
/// # Example
///
/// ```rust,no_run
/// use kuva::plot::{Heatmap, ColorMap};
/// use kuva::backend::svg::SvgBackend;
/// use kuva::render::render::render_multiple;
/// use kuva::render::layout::Layout;
/// use kuva::render::plots::Plot;
///
/// let data = vec![
///     vec![0.8, 0.3, 0.9],
///     vec![0.4, 0.7, 0.1],
///     vec![0.5, 0.9, 0.4],
/// ];
///
/// let heatmap = Heatmap::new()
///     .with_data(data)
///     .with_color_map(ColorMap::Viridis);
///
/// let plots = vec![Plot::Heatmap(heatmap)];
/// let layout = Layout::auto_from_plots(&plots)
///     .with_title("Heatmap")
///     .with_x_categories(vec!["A".into(), "B".into(), "C".into()])
///     .with_y_categories(vec!["X".into(), "Y".into(), "Z".into()]);
///
/// let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
/// std::fs::write("heatmap.svg", svg).unwrap();
/// ```
#[derive(Clone)]
pub struct Heatmap {
    /// Rows × columns grid of values. All rows must have the same length.
    pub data: Vec<Vec<f64>>,
    /// Optional row labels — stored in the struct but rendered via
    /// `Layout::with_y_categories`.
    pub row_labels: Option<Vec<String>>,
    /// Optional column labels — stored in the struct but rendered via
    /// `Layout::with_x_categories`.
    pub col_labels: Option<Vec<String>>,
    /// Color map applied after normalizing values to `[0.0, 1.0]`.
    /// Defaults to [`ColorMap::Viridis`].
    pub color_map: ColorMap,
    /// When `true`, each cell displays its raw numeric value as text.
    pub show_values: bool,
    /// How cell values are written in the cells and tooltips. Default
    /// [`ValueFormat::Auto`].
    pub value_format: ValueFormat,
    /// Colour bar title, set by [`Heatmap::with_legend`].
    pub legend_label: Option<String>,
    pub show_tooltips: bool,
    pub tooltip_labels: Option<Vec<String>>,
    /// Custom x-axis range `(x_min, x_max)`. When set, cell columns are
    /// spread evenly across this range (evenly in log units on a log axis)
    /// instead of the default `[0.5, cols+0.5]`.
    pub x_range: Option<(f64, f64)>,
    /// Custom y-axis range `(y_min, y_max)`. When set, cell rows are
    /// spread evenly across this range (evenly in log units on a log axis)
    /// instead of the default `[0.5, rows+0.5]`.
    pub y_range: Option<(f64, f64)>,
    /// Explicit column edges (`cols + 1` values); see [`Heatmap::with_x_edges`].
    pub x_edges: Option<Vec<f64>>,
    /// Explicit row edges (`rows + 1` values); see [`Heatmap::with_y_edges`].
    pub y_edges: Option<Vec<f64>>,
    /// Fraction of each cell's natural size used when drawing the cell rect,
    /// from `0.5` to `1.0`; see [`Heatmap::with_cell_size`]. `None` (default)
    /// picks one from the drawn cell size: flush cells when the smallest cell
    /// is under [`AUTO_FLUSH_BELOW_PX`] pixels wide or tall, `0.99` otherwise.
    pub cell_size: Option<f64>,
}

impl Default for Heatmap {
    fn default() -> Self {
        Self::new()
    }
}

impl Heatmap {
    /// Create a heatmap with default settings.
    ///
    /// Defaults: Viridis color map, no value overlay, no labels.
    pub fn new() -> Self {
        Self {
            data: vec![],
            row_labels: None,
            col_labels: None,
            color_map: ColorMap::Viridis,
            show_values: false,
            value_format: ValueFormat::Auto,
            legend_label: None,
            show_tooltips: false,
            tooltip_labels: None,
            x_range: None,
            y_range: None,
            x_edges: None,
            y_edges: None,
            cell_size: None,
        }
    }

    /// Set the grid data.
    ///
    /// Accepts any iterable of iterables of numeric values. The outer iterator
    /// produces rows, the first drawn at the bottom (at the low end of the y
    /// range); the inner iterator produces columns (left to right). All rows
    /// must have the same number of columns. [`Heatmap::with_y_categories`]
    /// orders the rows by label instead.
    ///
    /// ```rust,no_run
    /// # use kuva::plot::Heatmap;
    /// let heatmap = Heatmap::new().with_data(vec![
    ///     vec![1.0, 2.0, 3.0],
    ///     vec![4.0, 5.0, 6.0],
    /// ]);
    /// ```
    // accept data of any numerical type and push it to f64
    pub fn with_data<U, T, I>(mut self, data: I) -> Self
    where
        I: IntoIterator<Item = T>,
        T: IntoIterator<Item = U>,
        U: Into<f64>,
    {
        let mut a: Vec<f64> = vec![];
        for d in data.into_iter() {
            for v in d {
                a.push(v.into())
            }
            self.data.push(a);
            a = vec![];
        }
        self
    }

    /// Store row and column label strings in the struct.
    ///
    /// These labels are used for tooltip text and as the reference mapping for
    /// [`with_y_categories`](Heatmap::with_y_categories) /
    /// [`with_x_categories`](Heatmap::with_x_categories) row/column reordering.
    /// To display them as axis tick labels, also pass them to
    /// [`Layout::with_y_categories`](crate::render::layout::Layout::with_y_categories)
    /// and [`Layout::with_x_categories`](crate::render::layout::Layout::with_x_categories).
    pub fn with_labels(mut self, rows: Vec<String>, cols: Vec<String>) -> Self {
        self.row_labels = Some(rows);
        self.col_labels = Some(cols);
        self
    }

    /// Reorder heatmap rows so that `desired_order[0]` appears at the **top** of
    /// the rendered heatmap and `desired_order[N-1]` at the bottom.
    ///
    /// `desired_order` is interpreted as **top-to-bottom** — matching the convention
    /// of [`PhyloTree::leaf_labels_top_to_bottom`](crate::plot::PhyloTree::leaf_labels_top_to_bottom)
    /// so that passing its result here aligns heatmap rows with tree leaves.
    ///
    /// If row labels have already been set via [`with_labels`](Heatmap::with_labels),
    /// the data matrix rows are permuted accordingly. Any labels in `desired_order`
    /// not found in the current label set, or whose row is past the end of the
    /// data, are silently skipped.
    ///
    /// After calling this method, pass `heatmap.row_labels.clone().unwrap()` (which
    /// is stored in **bottom-to-top** order to match the y-axis convention) to
    /// [`Layout::with_y_categories`](crate::render::layout::Layout::with_y_categories)
    /// to display the axis tick labels in the correct order.
    ///
    /// ```rust,no_run
    /// # use kuva::plot::{Heatmap, PhyloTree};
    /// # use kuva::render::layout::Layout;
    /// # use kuva::render::plots::Plot;
    /// let labels = ["A", "B", "C"];
    /// let tree = PhyloTree::from_newick("((A:1,B:2):1,C:3);");
    /// let leaf_order = tree.leaf_labels_top_to_bottom(); // top-to-bottom
    ///
    /// let heatmap = Heatmap::new()
    ///     .with_data(vec![vec![1.0,2.0,3.0], vec![4.0,5.0,6.0], vec![7.0,8.0,9.0]])
    ///     .with_labels(labels.iter().map(|s| s.to_string()).collect(), vec![])
    ///     .with_y_categories(leaf_order); // first label → top row
    ///
    /// // row_labels is bottom-to-top — pass directly to Layout
    /// let layout_cats = heatmap.row_labels.clone().unwrap();
    /// let plots: Vec<Plot> = vec![Plot::Heatmap(heatmap)];
    /// let layout = Layout::auto_from_plots(&plots).with_y_categories(layout_cats);
    /// ```
    pub fn with_y_categories(
        mut self,
        desired_order: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        let order: Vec<String> = desired_order.into_iter().map(|s| s.into()).collect();
        if let Some(ref current_labels) = self.row_labels.clone() {
            let label_to_idx: std::collections::HashMap<&str, usize> = current_labels
                .iter()
                .enumerate()
                .map(|(i, s)| (s.as_str(), i))
                .collect();
            // Build rows in desired order, then reverse so index 0 = bottom (matching
            // the heatmap renderer's convention) and the last row = top.
            let mut new_data: Vec<Vec<f64>> = order
                .iter()
                // A label past the last row is skipped, like one not found.
                .filter_map(|label| {
                    label_to_idx
                        .get(label.as_str())
                        .and_then(|&i| self.data.get(i).cloned())
                })
                .collect();
            new_data.reverse();
            self.data = new_data;
        }
        // Store labels in bottom-to-top order so they can be passed directly
        // to Layout::with_y_categories (which also uses bottom-to-top / index-0-at-bottom).
        let mut bottom_to_top = order;
        bottom_to_top.reverse();
        self.row_labels = Some(bottom_to_top);
        self
    }

    /// Reorder heatmap columns to match `desired_order` and store the new column labels.
    ///
    /// If column labels have already been set via [`with_labels`](Heatmap::with_labels),
    /// the data matrix columns are permuted so that each column's label matches the
    /// corresponding position in `desired_order`. Any labels in `desired_order`
    /// that are not found in the current label set are silently skipped. A row
    /// shorter than a chosen column stops there, leaving its later cells empty.
    ///
    /// If no column labels have been set, the provided order is stored as-is (the
    /// caller is responsible for ensuring the data is already in this order).
    ///
    /// After calling this method, pass the same order to
    /// [`Layout::with_x_categories`](crate::render::layout::Layout::with_x_categories)
    /// to display the labels as axis tick marks.
    pub fn with_x_categories(
        mut self,
        desired_order: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        let order: Vec<String> = desired_order.into_iter().map(|s| s.into()).collect();
        if let Some(ref current_labels) = self.col_labels.clone() {
            let label_to_idx: std::collections::HashMap<&str, usize> = current_labels
                .iter()
                .enumerate()
                .map(|(i, s)| (s.as_str(), i))
                .collect();
            self.data = self
                .data
                .iter()
                .map(|row| {
                    // Unknown labels are skipped. A row stops at the first
                    // column it doesn't have, so its later cells are empty, as
                    // for a short row, instead of shifting left.
                    order
                        .iter()
                        .filter_map(|label| label_to_idx.get(label.as_str()))
                        .map_while(|&j| row.get(j).copied())
                        .collect()
                })
                .collect();
        }
        self.col_labels = Some(order);
        self
    }

    /// Set the color map used to encode cell values (default [`ColorMap::Viridis`]).
    ///
    /// ```rust,no_run
    /// # use kuva::plot::{Heatmap, ColorMap};
    /// let heatmap = Heatmap::new()
    ///     .with_data(vec![vec![1.0, 2.0], vec![3.0, 4.0]])
    ///     .with_color_map(ColorMap::Inferno);
    /// ```
    pub fn with_color_map(mut self, map: ColorMap) -> Self {
        self.color_map = map;
        self
    }

    /// Overlay numeric values inside each cell.
    ///
    /// Values are centred in the cell and written with the
    /// [`value format`](Self::with_value_format), by default whole numbers as
    /// `3` and others with up to two decimals (`0.25`). The text is sized to
    /// fit the cells and left out when the cells are too small to hold it.
    pub fn with_values(mut self) -> Self {
        self.show_values = true;
        self
    }

    /// How cell values are written, in the cells (with
    /// [`with_values`](Self::with_values)) and in tooltips. Default
    /// [`ValueFormat::Auto`]; `ValueFormat::Fixed(2)` gives the two decimals
    /// heatmaps printed before 0.7.
    ///
    /// ```rust,no_run
    /// # use kuva::plot::{Heatmap, ValueFormat};
    /// let heatmap = Heatmap::new()
    ///     .with_data(vec![vec![1.0, 2.0], vec![3.0, 4.0]])
    ///     .with_values()
    ///     .with_value_format(ValueFormat::Integer);
    /// ```
    pub fn with_value_format(mut self, format: ValueFormat) -> Self {
        self.value_format = format;
        self
    }

    /// Title the colour bar, typically with the unit of the values (`"dB"`).
    pub fn with_legend<S: Into<String>>(mut self, label: S) -> Self {
        self.legend_label = Some(label.into());
        self
    }

    pub fn with_tooltips(mut self) -> Self {
        self.show_tooltips = true;
        self
    }

    pub fn with_tooltip_labels(
        mut self,
        labels: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.tooltip_labels = Some(labels.into_iter().map(|s| s.into()).collect());
        self
    }

    /// Set the x-axis range `(x_min, x_max)` for the heatmap.
    ///
    /// By default columns are mapped to `[0.5, cols + 0.5]` so that integer
    /// tick positions land on cell centres. Use this when the heatmap represents
    /// a scalar field over a physical domain (e.g. `-10.0..10.0`). The columns
    /// are spread evenly across the range, in log units on a log x axis, so
    /// every column has the same width on screen. For uneven columns give the
    /// edges with [`Heatmap::with_x_edges`].
    pub fn with_x_range(mut self, x_min: impl Into<f64>, x_max: impl Into<f64>) -> Self {
        self.x_range = Some((x_min.into(), x_max.into()));
        self
    }

    /// Set the y-axis range `(y_min, y_max)` for the heatmap.
    ///
    /// By default rows are mapped to `[0.5, rows + 0.5]`. Use this when the
    /// heatmap represents a scalar field over a physical domain. The rows are
    /// spread evenly across the range, in log units on a log y axis (a
    /// spectrogram with log-spaced frequency rows), so every row has the same
    /// height on screen. For uneven rows, such as linear frequency bins on a log
    /// axis, give the edges with [`Heatmap::with_y_edges`].
    pub fn with_y_range(mut self, y_min: impl Into<f64>, y_max: impl Into<f64>) -> Self {
        self.y_range = Some((y_min.into(), y_max.into()));
        self
    }

    /// Set the column edges: `cols + 1` increasing (or decreasing) values, column
    /// `j` spanning `edges[j]..edges[j + 1]`, like matplotlib's `pcolormesh`.
    /// Takes precedence over [`Heatmap::with_x_range`]. Edges that don't match
    /// the column count, aren't finite and strictly ordered, or aren't positive
    /// on a log axis are ignored, with a warning.
    pub fn with_x_edges(mut self, edges: impl IntoIterator<Item = f64>) -> Self {
        self.x_edges = Some(edges.into_iter().collect());
        self
    }

    /// Set the row edges: `rows + 1` values, row `i` spanning
    /// `edges[i]..edges[i + 1]`. Lets each row cover its own band, for example
    /// the linear frequency bins of an FFT drawn on a log frequency axis. See
    /// [`Heatmap::with_x_edges`].
    pub fn with_y_edges(mut self, edges: impl IntoIterator<Item = f64>) -> Self {
        self.y_edges = Some(edges.into_iter().collect());
        self
    }

    /// The `n + 1` cell edges along one axis: the given edges when usable, else
    /// `n` equal cells across the range (equal in log units on a log axis).
    pub(crate) fn cell_edges(
        edges: Option<&[f64]>,
        range: Option<(f64, f64)>,
        n: usize,
        log: bool,
        axis: &str,
    ) -> Vec<f64> {
        if let Some(e) = edges {
            let finite = e.iter().all(|v| v.is_finite() && (!log || *v > 0.0));
            let ordered = e.windows(2).all(|w| w[0] < w[1]) || e.windows(2).all(|w| w[0] > w[1]);
            if e.len() == n + 1 && finite && ordered {
                return e.to_vec();
            }
            eprintln!(
                "kuva: warning: heatmap {axis} edges ignored: need {} finite, strictly \
                 ordered{} values, got {}",
                n + 1,
                if log { ", positive" } else { "" },
                e.len()
            );
        }
        let (lo, hi) = range.unwrap_or((0.5, n as f64 + 0.5));
        if log && lo > 0.0 && hi > 0.0 {
            let ratio = hi / lo;
            (0..=n)
                .map(|k| lo * ratio.powf(k as f64 / n as f64))
                .collect()
        } else {
            let step = (hi - lo) / n as f64;
            (0..=n).map(|k| lo + k as f64 * step).collect()
        }
    }

    /// Set the cell size as a fraction of each cell's natural width and height.
    ///
    /// Below `1.0` cells are drawn smaller than their slot, leaving a gap that
    /// shows the cell boundaries. `1.0` draws cells flush: each cell overlaps
    /// its neighbours by 0.5 px so anti-aliasing does not leave faint seams
    /// between them.
    ///
    /// Without this call the size depends on how big the cells are drawn. Cells
    /// at least [`AUTO_FLUSH_BELOW_PX`] pixels in both directions get `0.99`, a
    /// thin gap. Smaller cells are drawn flush, because on a dense grid even a
    /// sub-pixel gap renders as a visible grid pattern. Call this to fix the
    /// look either way, e.g. `0.99` to keep the gaps on a dense grid.
    ///
    /// Values are clamped to `[0.5, 1.0]`; a non-finite value is ignored.
    ///
    /// ```rust,no_run
    /// use kuva::plot::Heatmap;
    ///
    /// let data = vec![vec![1.0, 2.0], vec![3.0, 4.0]];
    /// // Flush cells at any size.
    /// let heatmap = Heatmap::new().with_data(data).with_cell_size(1.0);
    /// ```
    pub fn with_cell_size(mut self, factor: impl Into<f64>) -> Self {
        let f = factor.into();
        if f.is_finite() {
            self.cell_size = Some(f.clamp(0.5, 1.0));
        }
        self
    }

    /// The cell size fraction used for cells whose smallest drawn side is
    /// `min_cell_px` pixels: the value set by [`Heatmap::with_cell_size`], or
    /// the automatic choice described there.
    pub fn effective_cell_size(&self, min_cell_px: f64) -> f64 {
        match self.cell_size {
            Some(f) => f,
            None if min_cell_px < AUTO_FLUSH_BELOW_PX => 1.0,
            None => 0.99,
        }
    }
}
