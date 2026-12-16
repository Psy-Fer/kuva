use crate::plot::strip::StripStyle;

/// Builder for a box plot (box-and-whisker plot).
///
/// Displays the five-number summary for one or more groups of values.
/// Whiskers use the Tukey 1.5×IQR rule; values outside the whiskers
/// are not drawn automatically (use an overlay to show individual
/// points). Groups are rendered side-by-side in the order they are
/// added.
///
/// # Example
///
/// ```rust,no_run
/// use kuva::plot::BoxPlot;
/// use kuva::backend::svg::SvgBackend;
/// use kuva::render::render::render_multiple;
/// use kuva::render::layout::Layout;
/// use kuva::render::plots::Plot;
///
/// let plot = BoxPlot::new()
///     .with_group("Control",   vec![4.1, 5.0, 5.3, 5.8, 6.2, 7.0])
///     .with_group("Treated",   vec![5.5, 6.1, 6.4, 7.2, 7.8, 8.5])
///     .with_color("steelblue");
///
/// let plots = vec![Plot::Box(plot)];
/// let layout = Layout::auto_from_plots(&plots)
///     .with_title("Control vs. Treated")
///     .with_x_label("Group")
///     .with_y_label("Value");
///
/// let svg = SvgBackend.render_scene(&render_multiple(plots, layout));
/// std::fs::write("boxplot.svg", svg).unwrap();
/// ```
pub struct BoxPlot {
    pub groups: Vec<BoxGroup>,
    pub color: String,
    pub width: f64,
    pub legend_label: Option<String>,
    pub group_colors: Option<Vec<String>>,
    pub overlay: Option<StripStyle>,
    pub overlay_color: String,
    pub overlay_size: f64,
    pub overlay_seed: u64,
    pub horizontal: bool,
    /// Draw a notch around the median indicating the approximate 95% CI on
    /// the median (McGill et al. formula: `1.58 * IQR / sqrt(n)`).
    pub notch: bool,
    /// How far the notch cuts inward from each side edge toward the box's
    /// center, as a fraction of the half box width (default `0.3`). `1.0`
    /// cuts all the way to the center (a full bowtie); `0.0` disables the
    /// inward cut entirely (a flat-sided notch).
    pub notch_depth: f64,
    /// Scale factor applied to the statistical notch half-width formula
    /// (`1.58 * IQR / sqrt(n)`), controlling how far the notch extends above
    /// and below the median (default `0.4`). `1.0` uses the McGill et al.
    /// formula unscaled.
    pub notch_width: f64,
    /// Draw a diamond at the mean of each group; see [`BoxPlot::with_show_mean`].
    pub show_mean: bool,
    /// Draw values beyond the whiskers as open circles; see [`BoxPlot::with_show_outliers`].
    pub show_outliers: bool,
    /// Radius of the outlier circles in pixels (default `3.0`).
    pub outlier_size: f64,
    /// Scale each box's width with the square root of its group size; see
    /// [`BoxPlot::with_var_width`].
    pub var_width: bool,
}

/// A single group (one box) with a category label and raw values.
pub struct BoxGroup {
    pub label: String,
    pub values: Vec<f64>,
}

impl BoxGroup {
    /// The group's finite values, sorted. NaN and infinite values are left out of
    /// the box statistics.
    pub fn sorted_finite(&self) -> Vec<f64> {
        let mut v: Vec<f64> = self
            .values
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .collect();
        v.sort_by(f64::total_cmp);
        v
    }

    /// Mean of the group's finite values, or `None` if it has none.
    pub fn mean(&self) -> Option<f64> {
        let (sum, n) = self
            .values
            .iter()
            .filter(|v| v.is_finite())
            .fold((0.0, 0usize), |(s, n), v| (s + v, n + 1));
        (n > 0).then(|| sum / n as f64)
    }
}

impl Default for BoxPlot {
    fn default() -> Self {
        Self::new()
    }
}

impl BoxPlot {
    /// Create a box plot with default settings.
    ///
    /// Defaults: color `"black"`, box width `0.8`,
    /// overlay color `"rgba(0,0,0,0.45)"`, overlay point size `3.0`.
    pub fn new() -> Self {
        Self {
            groups: vec![],
            color: "black".into(),
            width: 0.8,
            legend_label: None,
            group_colors: None,
            overlay: None,
            overlay_color: "rgba(0,0,0,0.45)".into(),
            overlay_size: 3.0,
            overlay_seed: 42,
            horizontal: false,
            notch: false,
            notch_depth: 0.3,
            notch_width: 0.4,
            show_mean: false,
            show_outliers: false,
            outlier_size: 3.0,
            var_width: false,
        }
    }

    /// Add a group (one box) with a label and raw values.
    ///
    /// Groups are rendered left-to-right in the order they are added.
    /// The renderer computes Q1, median, Q3, and Tukey 1.5×IQR whiskers
    /// from the supplied values.
    ///
    /// ```rust,no_run
    /// # use kuva::plot::BoxPlot;
    /// let plot = BoxPlot::new()
    ///     .with_group("A", vec![1.0, 2.5, 3.0, 3.5, 4.0, 5.0])
    ///     .with_group("B", vec![2.0, 3.0, 3.8, 4.2, 4.8, 6.0]);
    /// ```
    pub fn with_group<T, U, I>(mut self, label: T, values: I) -> Self
    where
        T: Into<String>,
        I: IntoIterator<Item = U>,
        U: Into<f64>,
    {
        self.groups.push(BoxGroup {
            label: label.into(),
            values: values.into_iter().map(Into::into).collect(),
        });
        self
    }

    /// Set the box fill color (CSS color string, e.g. `"steelblue"`).
    ///
    /// This color is applied to all boxes. Use the same color for all
    /// groups and distinguish them by position, or layer multiple
    /// `BoxPlot` instances in a `Vec<Plot>` with different colors.
    pub fn with_color<S: Into<String>>(mut self, color: S) -> Self {
        self.color = color.into();
        self
    }

    /// Set per-group fill colors.
    ///
    /// Colors are matched to groups by position. If the list is shorter than
    /// the number of groups, the uniform color from [`with_color`](Self::with_color)
    /// is used as a fallback.
    pub fn with_group_colors<S, I>(mut self, colors: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.group_colors = Some(colors.into_iter().map(|s| s.into()).collect());
        self
    }

    /// Set the box width as a fraction of the category slot (default `0.8`).
    /// Complement of [`with_gap`](Self::with_gap): `width = 1.0 - gap`.
    pub fn with_width(mut self, width: f64) -> Self {
        self.width = width;
        self
    }

    /// Set the gap between boxes as a fraction of the category slot (default `0.2`).
    ///
    /// Complement of [`with_width`](Self::with_width): `gap = 1.0 - width`.
    pub fn with_gap(mut self, gap: f64) -> Self {
        self.width = (1.0 - gap).clamp(0.0, 1.0);
        self
    }

    /// Attach a legend label to this box plot.
    pub fn with_legend<S: Into<String>>(mut self, label: S) -> Self {
        self.legend_label = Some(label.into());
        self
    }

    /// Overlay individual data points as a jittered strip.
    ///
    /// `jitter` controls the horizontal spread of the points (in data
    /// units). A value of `0.2` is a reasonable default. Points are
    /// placed on top of the box — use a semi-transparent
    /// [`with_overlay_color`](Self::with_overlay_color) so the box
    /// remains visible underneath.
    pub fn with_strip(mut self, jitter: f64) -> Self {
        self.overlay = Some(StripStyle::Strip { jitter });
        self
    }

    /// Overlay individual data points as a beeswarm.
    ///
    /// Points are spread horizontally to avoid overlap, giving a clearer
    /// view of the data density than a jittered strip. Useful for smaller
    /// datasets (N < ~200 per group) where individual points are
    /// meaningful.
    ///
    /// A point with no free spot within 1000 point radii of the centre is
    /// drawn on the centre line, overlapping. Layout tries at most
    /// [`MAX_SWARM_CANDIDATE_CHECKS`](crate::render::render_utils::MAX_SWARM_CANDIDATE_CHECKS)
    /// (20,000,000) positions per group, which
    /// ordinary data, even 10,000 densely packed points, stays well under;
    /// the points left after that are drawn on the centre line too, and
    /// rendering adds a `swarm.budget` warning.
    pub fn with_swarm_overlay(mut self) -> Self {
        self.overlay = Some(StripStyle::Swarm);
        self
    }

    /// Set the fill color for overlay points (default `"rgba(0,0,0,0.45)"`).
    ///
    /// A semi-transparent color is recommended so the box underneath
    /// remains visible.
    pub fn with_overlay_color<S: Into<String>>(mut self, color: S) -> Self {
        self.overlay_color = color.into();
        self
    }

    /// Set the radius of overlay points in pixels (default `3.0`).
    pub fn with_overlay_size(mut self, size: f64) -> Self {
        self.overlay_size = size;
        self
    }

    /// Render groups along the Y-axis and data values along the X-axis (default `false`).
    pub fn with_horizontal(mut self, h: bool) -> Self {
        self.horizontal = h;
        self
    }

    /// Draw a notch around the median (default `false`).
    ///
    /// The notch half-width is `1.58 * IQR / sqrt(n)`, an approximate 95%
    /// confidence interval on the median (McGill, Tukey & Larsen 1978),
    /// scaled down by [`.with_notch_width()`](Self::with_notch_width) and
    /// clamped so it never crosses the opposite hinge. The inward cut depth
    /// is controlled separately by
    /// [`.with_notch_depth()`](Self::with_notch_depth) — by default the
    /// notch does not reach the box's center.
    /// Non-overlapping notches between two boxes are a visual heuristic for
    /// "medians likely differ"; overlapping notches don't rule it out.
    pub fn with_notch(mut self, notch: bool) -> Self {
        self.notch = notch;
        self
    }

    /// Set how far the notch cuts inward from each side edge, as a fraction
    /// of the half box width (default `0.3`). `1.0` cuts all the way to the
    /// center (a full bowtie shape); `0.0` disables the inward cut.
    pub fn with_notch_depth(mut self, frac: f64) -> Self {
        self.notch_depth = frac.clamp(0.0, 1.0);
        self
    }

    /// Set a scale factor on the statistical notch half-width formula
    /// (`1.58 * IQR / sqrt(n)`), controlling how far the notch extends above
    /// and below the median (default `0.4`). `1.0` uses the McGill et al.
    /// formula unscaled — often close to or past the opposite hinge for
    /// small `n`, since the clamp only guarantees it won't cross it.
    pub fn with_notch_width(mut self, scale: f64) -> Self {
        self.notch_width = scale.max(0.0);
        self
    }

    /// Mark the mean of each group with a diamond (default `false`).
    ///
    /// The mean is taken over the group's finite values. The diamond is drawn in
    /// the median line's colour with an edge in the box colour, so it shows both
    /// inside the box and outside it (with skewed data the mean can fall outside
    /// the box).
    ///
    /// ```rust,no_run
    /// # use kuva::plot::BoxPlot;
    /// let plot = BoxPlot::new()
    ///     .with_group("A", vec![1.0, 2.0, 2.5, 3.0, 9.0])
    ///     .with_show_mean(true);
    /// ```
    pub fn with_show_mean(mut self, show: bool) -> Self {
        self.show_mean = show;
        self
    }

    /// Draw values beyond the whiskers (outside `Q1 - 1.5 IQR` to `Q3 + 1.5 IQR`) as
    /// open circles in the box colour (default `false`).
    ///
    /// Nothing extra is drawn when a strip or swarm overlay is on, since the overlay
    /// already shows every point. The axis range covers the outliers.
    ///
    /// ```rust,no_run
    /// # use kuva::plot::BoxPlot;
    /// let plot = BoxPlot::new()
    ///     .with_group("A", vec![1.0, 2.0, 2.5, 3.0, 3.5, 30.0])
    ///     .with_show_outliers(true);
    /// ```
    pub fn with_show_outliers(mut self, show: bool) -> Self {
        self.show_outliers = show;
        self
    }

    /// Scale each box's width with the square root of its group's size (default
    /// `false`).
    ///
    /// The group with the most values keeps the full width set by
    /// [`BoxPlot::with_width`]; a group with a quarter as many values is half as
    /// wide. Only finite values are counted. Whisker caps, the notch and the mean
    /// marker scale with the box.
    ///
    /// ```rust,no_run
    /// # use kuva::plot::BoxPlot;
    /// let plot = BoxPlot::new()
    ///     .with_group("Large", (0..400).map(|i| (i % 17) as f64))
    ///     .with_group("Small", (0..25).map(|i| (i % 5) as f64))
    ///     .with_var_width(true);
    /// ```
    pub fn with_var_width(mut self, on: bool) -> Self {
        self.var_width = on;
        self
    }

    /// The share of the full box width each group is drawn at, in group order: all
    /// `1.0`, or with [`BoxPlot::with_var_width`] the square root of the group's
    /// finite value count over the largest group's.
    pub fn width_factors(&self) -> Vec<f64> {
        if !self.var_width {
            return vec![1.0; self.groups.len()];
        }
        let counts: Vec<usize> = self
            .groups
            .iter()
            .map(|g| g.values.iter().filter(|v| v.is_finite()).count())
            .collect();
        let max = counts.iter().copied().max().unwrap_or(0).max(1);
        counts
            .iter()
            .map(|&n| (n as f64 / max as f64).sqrt())
            .collect()
    }

    /// Radius of the outlier circles in pixels (default `3.0`). Values that aren't
    /// positive and finite are ignored.
    pub fn with_outlier_size(mut self, r: f64) -> Self {
        if r.is_finite() && r > 0.0 {
            self.outlier_size = r;
        }
        self
    }
}
