use crate::plot::annotations::{stack_levels, BracketAnchor, SignificanceBracket};
use crate::plot::axis_break::AxisBreak;
use crate::plot::hexbin::{HexbinPlot, ZReduce};
use crate::plot::legend::{LegendEntry, LegendGroup, LegendPosition, LegendShape};
use crate::plot::pareto::ParetoBar;
use crate::render::annotations::{ReferenceLine, ShadedRegion, TextAnnotation};
use crate::render::datetime::DateTimeAxis;
use crate::render::palette::Palette;
use crate::render::plots::Plot;
use crate::render::render::{
    compute_sunburst_value_range, compute_treemap_value_range, waffle_legend_label,
};
use crate::render::render_utils;
use crate::render::text_metrics::{FontSet, FontStyle};
use crate::render::theme::Theme;
use std::sync::Arc;

/// Default font-family stack applied when the user has not specified a font
/// and no theme font is set.  Prefers DejaVu Sans (pre-installed on most Linux
/// systems including HPC clusters), falls back through common sans-serif fonts.
pub(crate) const DEFAULT_FONT_FAMILY: &str =
    "DejaVu Sans, Verdana, Liberation Sans, Arial, sans-serif";

/// Controls how overlapping x-axis tick labels are handled.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum AxisLabelOverlap {
    /// Draw every label regardless of overlap (default).
    #[default]
    Allow,
    /// Skip labels that would overlap the previously drawn one (greedy left-to-right).
    /// Good for dense numeric axes and chromosome labels on Manhattan plots.
    Thin,
    /// Stagger labels into two alternating rows when they would otherwise collide.
    /// Labels are placed collision-aware: row 0 first, row 1 only when needed.
    /// The bottom margin is automatically expanded to accommodate the second row.
    Stagger,
}

/// Default subtitle font size as a fraction of the title size, used when the
/// caller does not set one explicitly via `Layout::with_subtitle_size`.
pub(crate) const SUBTITLE_SIZE_RATIO: f64 = 0.7;
/// How far the subtitle colour is blended from the title colour toward the
/// background (0 = title colour, 1 = background), muting it in both light and
/// dark themes. 0.4 reproduces the familiar grey for black text on white.
pub(crate) const SUBTITLE_MUTE: f64 = 0.4;

/// Largest number of decimal places [`TickFormat::Fixed`] and
/// [`ValueFormat::Fixed`](crate::plot::ValueFormat::Fixed) write (defined
/// with `ValueFormat`, which the plot layer owns).
pub use crate::plot::value_format::MAX_FIXED_DECIMALS;

/// Controls how tick labels are formatted on an axis.
pub enum TickFormat {
    /// Smart default: integers as "5", minimal decimals, scientific notation for extremes.
    Auto,
    /// Exactly n decimal places: `Fixed(2)` → `"3.14"`. At most
    /// [`MAX_FIXED_DECIMALS`] are written.
    Fixed(usize),
    /// Round to nearest integer: `"5"`.
    Integer,
    /// ASCII scientific notation: `"1.23e4"`, `"3.5e-2"`.
    Sci,
    /// Multiply by 100 and append `%`: `0.45` → `"45.0%"`.
    Percent,
    /// Theta degree for polar plots: `0.0` → `"0°"`, `90.0` → `"90°"`.
    Degree,
    /// Custom formatter function.
    Custom(Arc<dyn Fn(f64) -> String + Send + Sync>),
}

impl std::fmt::Debug for TickFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Auto => write!(f, "TickFormat::Auto"),
            Self::Fixed(n) => write!(f, "TickFormat::Fixed({n})"),
            Self::Integer => write!(f, "TickFormat::Integer"),
            Self::Sci => write!(f, "TickFormat::Sci"),
            Self::Percent => write!(f, "TickFormat::Percent"),
            Self::Degree => write!(f, "TickFormat::Degree"),
            Self::Custom(_) => write!(f, "TickFormat::Custom(<fn>)"),
        }
    }
}

impl Clone for TickFormat {
    fn clone(&self) -> Self {
        match self {
            Self::Auto => Self::Auto,
            Self::Fixed(n) => Self::Fixed(*n),
            Self::Integer => Self::Integer,
            Self::Sci => Self::Sci,
            Self::Percent => Self::Percent,
            Self::Degree => Self::Degree,
            Self::Custom(f) => Self::Custom(Arc::clone(f)),
        }
    }
}

impl TickFormat {
    pub fn format(&self, v: f64) -> String {
        // IEEE 754 negative zero (-0.0 == 0.0 but formats as "-0"). Normalise
        // it to positive zero so no formatter can produce "-0" on a tick label.
        let v = if v == 0.0 { 0.0 } else { v };
        match self {
            Self::Auto => tick_format_auto(v),
            Self::Fixed(n) => format!("{:.*}", (*n).min(MAX_FIXED_DECIMALS), v),
            Self::Integer => format!("{:.0}", v),
            Self::Sci => tick_format_sci(v),
            Self::Percent => format!("{:.1}%", v * 100.0),
            Self::Degree => tick_format_degree(v),
            Self::Custom(f) => f(v),
        }
    }

    /// Format every tick of one axis. Same as [`TickFormat::format`] on each
    /// value, except that `Auto` keeps enough decimals to write every tick
    /// exactly: a narrow range such as `3.141..3.142` (ticks every `0.0002`)
    /// gets `3.1412, 3.1414, ...` instead of collapsing into duplicate
    /// 3-decimal labels. Ticks that sit on data values rather than nice
    /// numbers (histogram bin edges) keep the usual 3 decimals.
    pub fn format_ticks(&self, ticks: &[f64]) -> Vec<String> {
        match self {
            Self::Auto => {
                let decimals = auto_tick_decimals(ticks);
                ticks
                    .iter()
                    .map(|&v| tick_format_auto_with(if v == 0.0 { 0.0 } else { v }, decimals))
                    .collect()
            }
            _ => ticks.iter().map(|&v| self.format(v)).collect(),
        }
    }
}

/// Decimals `Auto` uses for the fixed-point labels of one axis: the fewest
/// (at least 3, at most 12) that write every tick to within 0.1% of the
/// smallest tick spacing.
fn auto_tick_decimals(ticks: &[f64]) -> usize {
    const MIN: usize = 3;
    const MAX: usize = 12;
    let mut sorted: Vec<f64> = ticks.iter().copied().filter(|v| v.is_finite()).collect();
    sorted.sort_by(f64::total_cmp);
    let step = sorted
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|d| *d > 0.0)
        .fold(f64::INFINITY, f64::min);
    if !step.is_finite() {
        return MIN;
    }
    let tol = step * 1e-3;
    let int_snap = tol.min(1e-9);
    // Only the ticks that `tick_format_auto_with` writes in fixed point.
    let fixed: Vec<f64> = sorted
        .into_iter()
        .filter(|v| {
            let a = v.abs();
            (0.01..10_000.0).contains(&a) && !(a >= 1.0 && (v - v.round()).abs() < int_snap)
        })
        .collect();
    (MIN..=MAX)
        .find(|&d| {
            let p = 10f64.powi(d as i32);
            fixed
                .iter()
                .all(|&v| ((v * p).round() / p - v).abs() <= tol)
        })
        .unwrap_or(MAX)
}

fn tick_format_degree(v: f64) -> String {
    if v == 0.0 {
        "0°".to_string()
    } else {
        format!("{}°", v as i64)
    }
}

fn tick_format_auto(v: f64) -> String {
    tick_format_auto_with(v, 3)
}

fn tick_format_auto_with(v: f64, decimals: usize) -> String {
    if !v.is_finite() {
        return v.to_string();
    }
    if v == 0.0 {
        return "0".to_string();
    }
    let int_snap = (0.5 * 10f64.powi(-(decimals as i32))).min(1e-9);
    if v.abs() >= 1.0 && (v - v.round()).abs() < int_snap {
        format!("{:.0}", v)
    } else if v.abs() >= 10_000.0 || v.abs() < 0.01 {
        tick_format_sci(v)
    } else {
        let s = format!("{:.*}", decimals, v);
        let s = s.trim_end_matches('0');
        let s = s.trim_end_matches('.');
        s.to_string()
    }
}

fn tick_format_sci(v: f64) -> String {
    let raw = format!("{:e}", v);
    // raw looks like "1.23e4" or "1e0" or "3.5e-3"
    if let Some(e_pos) = raw.find('e') {
        let mantissa = &raw[..e_pos];
        let exponent = &raw[e_pos + 1..];
        // Strip trailing zeros from mantissa
        let mantissa = if mantissa.contains('.') {
            let m = mantissa.trim_end_matches('0').trim_end_matches('.');
            m
        } else {
            mantissa
        };
        if exponent == "0" {
            mantissa.to_string()
        } else {
            format!("{}e{}", mantissa, exponent)
        }
    } else {
        raw
    }
}

/// Controls which axis border lines are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisLine {
    /// Draw only the primary bottom and left axes (default).
    Open,
    /// Draw a full box around the plot area.
    Box,
}

/// Records a candidate legend label for auto-sizing. Updates both the longest
/// character count (used for column-count layout) and the widest *measured*
/// width (used for the width reservation). `bonus_chars` is non-text width —
/// markers, swatches, suffixes — expressed in character units; it is kept as a
/// mean-width estimate since there is no glyph to measure. Measured at the
/// default body size (12) the legend renders at.
fn note_legend_label(
    max_chars: &mut usize,
    needs: &mut Vec<WidthNeed>,
    label: &str,
    bonus_chars: usize,
) {
    const BODY: f64 = 12.0;
    *max_chars = (*max_chars).max(label.chars().count() + bonus_chars);
    needs.push(WidthNeed::Text {
        text: label.to_string(),
        size: BODY,
        style: FontStyle::Regular,
        bonus_chars,
        pad: 0.0,
    });
}

/// One thing a reserved width (the legend box, the Gantt label margin) must fit.
/// Recorded by the builders and measured only when the width is needed, with the
/// fonts in force then, so a font family set (or a font registered) after
/// `auto_from_plots` / `with_legend_*` still sizes it correctly.
#[derive(Clone, Debug)]
pub(crate) enum WidthNeed {
    /// `text` measured at `size` in `style`, plus `bonus_chars` mean character
    /// widths of non-text content (markers, swatches), plus `pad` px.
    Text {
        text: String,
        size: f64,
        style: FontStyle,
        bonus_chars: usize,
        pad: f64,
    },
    /// A fixed width in px.
    Fixed(f64),
}

impl WidthNeed {
    fn width(&self, fonts: &FontSet) -> f64 {
        match self {
            WidthNeed::Text {
                text,
                size,
                style,
                bonus_chars,
                pad,
            } => {
                fonts.measure_text_width(text, *size, *style)
                    + *bonus_chars as f64 * fonts.mean_char_width(*size)
                    + pad
            }
            WidthNeed::Fixed(px) => *px,
        }
    }
}

impl From<&str> for AxisLine {
    fn from(value: &str) -> Self {
        match value.to_ascii_lowercase().replace('_', "-").as_str() {
            "open" | "left" | "primary" => Self::Open,
            "box" | "frame" | "enclosed" => Self::Box,
            other => panic!("invalid axis line '{other}'; expected open or box"),
        }
    }
}

impl From<String> for AxisLine {
    fn from(value: String) -> Self {
        Self::from(value.as_str())
    }
}

/// Controls whether tick marks point inside, outside, or across axis lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickAlign {
    /// Ticks extend inward into the plot area (publication / pgfplots style).
    Inside,
    /// Ticks extend outward from the plot area (default).
    Outside,
    /// Ticks straddle the axis line equally on both sides.
    Center,
}

impl From<&str> for TickAlign {
    fn from(value: &str) -> Self {
        match value.to_ascii_lowercase().replace('_', "-").as_str() {
            "inside" | "in" => Self::Inside,
            "outside" | "out" => Self::Outside,
            "center" | "centre" | "middle" => Self::Center,
            other => {
                panic!("invalid tick alignment '{other}'; expected inside, outside, or center")
            }
        }
    }
}

impl From<String> for TickAlign {
    fn from(value: String) -> Self {
        Self::from(value.as_str())
    }
}

/// Controls whether tick marks appear only on the primary axes or on all four sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickPos {
    /// Ticks on the primary bottom and left axes only (default).
    Primary,
    /// Ticks mirrored onto the top and right axes as well. Automatically
    /// promotes `axis_line` to [`AxisLine::Box`].
    Both,
}

impl From<&str> for TickPos {
    fn from(value: &str) -> Self {
        match value.to_ascii_lowercase().replace('_', "-").as_str() {
            "primary" | "left" | "bottom" | "lower" => Self::Primary,
            "both" | "mirror" | "mirrored" => Self::Both,
            other => panic!("invalid tick position '{other}'; expected primary or both"),
        }
    }
}

impl From<String> for TickPos {
    fn from(value: String) -> Self {
        Self::from(value.as_str())
    }
}

/// Defines the layout of the plot
pub struct Layout {
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub x_range: (f64, f64),
    pub y_range: (f64, f64),
    /// Raw data range before padding (used by log scale to avoid pad_min issues)
    pub data_x_range: Option<(f64, f64)>,
    pub data_y_range: Option<(f64, f64)>,
    pub ticks: usize,
    pub show_grid: bool,
    pub axis_line: AxisLine,
    pub tick_align: TickAlign,
    pub tick_pos: TickPos,
    pub x_label: Option<String>,
    pub y_label: Option<String>,
    pub title: Option<String>,
    /// Optional secondary line rendered centred under the title at a smaller, muted size.
    /// Use it for a one-line data summary.
    pub subtitle: Option<String>,
    /// Explicit subtitle font size in px. When `None`, defaults to
    /// `round(SUBTITLE_SIZE_RATIO × title_size)`.
    pub subtitle_size: Option<u32>,
    /// Word-wrap width for the subtitle, in characters. Independent of `title_wrap`
    /// since the subtitle renders at a different size.
    pub subtitle_wrap: Option<usize>,
    pub x_categories: Option<Vec<String>>,
    pub y_categories: Option<Vec<String>>,
    /// Explicit data-space y for each entry in `y_categories`.
    ///
    /// Category labels are normally placed on a uniform pitch (`i + 1.0`),
    /// which assumes every row is the same height. `BrickPlot` breaks that
    /// when CIGAR bars are enabled: a row that draws a bar is taller than one
    /// that does not. When this is set, each label is placed at its own
    /// position instead, so labels track rows that are neither evenly spaced
    /// nor in their original order.
    pub y_category_positions: Option<Vec<f64>>,
    pub show_legend: bool,
    pub show_colorbar: bool,
    pub legend_position: LegendPosition,
    /// Legend width in px. Always re-derived (via `refresh_legend_width`) from
    /// `legend_needs` and `legend_width_override`, so it is independent of the
    /// order in which the `with_legend_*` builders are called. Measured with the
    /// fonts known when the last builder ran; layout itself re-measures with the
    /// final fonts (`legend_width_with`).
    pub legend_width: f64,
    /// Everything the legend box must fit (entries, group titles/entries,
    /// secondary-axis labels, auto-collected labels), measured on demand. The
    /// width is the widest of them, so call order does not matter.
    pub(crate) legend_needs: Vec<WidthNeed>,
    /// Explicit width from `with_legend_width`; wins over `legend_needs`.
    pub(crate) legend_width_override: Option<f64>,
    /// Manual legend entries. When `Some`, replaces auto-collection from plot data.
    pub legend_entries: Option<Vec<LegendEntry>>,
    /// Optional title rendered as a bold header above legend entries.
    pub legend_title: Option<String>,
    /// Grouped legend sections. When `Some`, takes priority over `legend_entries`.
    pub legend_groups: Option<Vec<LegendGroup>>,
    /// Draw background + border rects around the legend. Default: true.
    pub legend_box: bool,
    /// Override the computed legend height. When `None`, height is auto-computed from
    /// the number of entries/groups. Set explicitly via `with_legend_height(px)`.
    pub legend_height: Option<f64>,
    /// Total number of flat legend entries expected (set by `auto_from_plots`).
    /// Used by `from_layout` to size bottom-column legends.
    pub(crate) legend_entry_count: usize,
    /// Labels of the auto-collected flat legend (set by `auto_from_plots`). Lets
    /// `from_layout` work out how many columns a legend too tall for the canvas
    /// reflows into, and reserve their width. Ignored when `legend_entries` is set.
    pub(crate) legend_auto_labels: Vec<String>,
    /// Longest legend label character count — set by `auto_from_plots` for column layout.
    pub(crate) legend_max_label_chars: usize,
    /// Maximum number of columns for `OutsideBottomColumns` layout.
    /// `0` means no limit (columns fill available width). Override with `with_legend_col_limit`.
    pub legend_col_limit: usize,
    /// Lay a flat legend out in this many columns (`0` = one column, reflowing
    /// only when it would run off the canvas). See [`Layout::with_legend_columns`].
    pub legend_columns: usize,
    /// Maximum number of entries shown in an `OutsideBottomColumns` legend.
    /// Entries beyond this are replaced with a "… (+N more)" line.
    /// `0` means unlimited. Defaults to 20 for BrickPlot via `auto_from_plots`.
    pub legend_entry_limit: usize,
    // Stats box
    /// Pre-formatted text lines to display in a stats box (e.g. "R² = 0.847").
    pub stats_entries: Vec<String>,
    /// Optional bold title rendered above stats entries.
    pub stats_title: Option<String>,
    /// Position of the stats box on the canvas. Default: `InsideTopLeft`.
    pub stats_position: LegendPosition,
    /// Draw background + border rects around the stats box. Default: true.
    pub stats_box: bool,
    pub log_x: bool,
    pub log_y: bool,
    /// Gap in the x axis that skips a stretch of values (see [`AxisBreak`]).
    pub x_break: Option<AxisBreak>,
    /// Gap in the y axis that skips a stretch of values (see [`AxisBreak`]).
    pub y_break: Option<AxisBreak>,
    /// Canvas background colour (CSS). `None` uses the theme's background.
    /// Set it here rather than on the finished `Scene` so that anything drawn
    /// in the background colour during rendering (the axis-break cover)
    /// matches.
    pub background: Option<String>,
    pub annotations: Vec<TextAnnotation>,
    pub reference_lines: Vec<ReferenceLine>,
    pub shaded_regions: Vec<ShadedRegion>,
    /// Significance brackets between categorical groups (see
    /// [`SignificanceBracket`]). Auto-positioned brackets stack above the
    /// data and grow the value axis to fit.
    pub brackets: Vec<SignificanceBracket>,
    pub suppress_x_ticks: bool,
    pub suppress_y_ticks: bool,
    pub font_family: Option<String>,
    /// Font family for axis tick labels. `None` uses `font_family`.
    pub tick_font_family: Option<String>,
    /// Font family for code spans (backtick text in rich labels). `None` uses
    /// DejaVu Sans Mono.
    pub mono_font_family: Option<String>,
    pub title_size: u32,
    pub label_size: u32,
    pub tick_size: u32,
    pub body_size: u32,
    /// Override axis line stroke width (px at scale=1). `None` = use scale default (1.0).
    pub axis_line_width: Option<f64>,
    /// Override tick mark stroke width (px at scale=1). `None` = use scale default (1.0).
    pub tick_width: Option<f64>,
    /// Override major tick mark length (px at scale=1). `None` = use scale default (5.0).
    /// Minor tick length scales proportionally (60% of major).
    pub tick_length: Option<f64>,
    /// Override grid line stroke width (px at scale=1). `None` = use scale default (1.0).
    pub grid_line_width: Option<f64>,
    pub theme: Theme,
    pub palette: Option<Palette>,
    pub x_tick_format: TickFormat,
    pub y_tick_format: TickFormat,
    pub colorbar_tick_format: TickFormat,
    /// Numeric tick values that a colorbar will display, collected from the plots by
    /// [`Layout::auto_from_plots`]. Used by `ComputedLayout::from_layout` to size the
    /// right margin / colorbar inset to the widest label *after* applying
    /// `colorbar_tick_format` (which the user may set after `auto_from_plots`). `None`
    /// when no colorbar is present or the layout was built by hand.
    pub(crate) colorbar_tick_values: Option<Vec<f64>>,
    /// Plot-area size (width, height) used instead of the default 600 x 450 when the canvas
    /// size isn't set. Set by [`Layout::with_plot_size`], and by `auto_from_plots` for a
    /// `Clustermap` with a fixed cell size, so the canvas is the margins (resolved at render
    /// time, after any title or legend added later) plus exactly the room the plot needs.
    pub(crate) auto_plot_size: (Option<f64>, Option<f64>),
    pub y2_range: Option<(f64, f64)>,
    pub data_y2_range: Option<(f64, f64)>,
    pub y2_label: Option<String>,
    pub log_y2: bool,
    pub y2_tick_format: TickFormat,
    pub suppress_y2_ticks: bool,
    /// Secondary X-axis (drawn on top, mirroring the secondary Y-axis on the
    /// right) — used by horizontal `ParetoPlot` for its cumulative-% line, since
    /// horizontal mode puts categories on Y and values on X, so the cumulative
    /// line needs its own X-axis rather than the Y-based `y2` system.
    pub x2_range: Option<(f64, f64)>,
    pub data_x2_range: Option<(f64, f64)>,
    pub x2_label: Option<String>,
    pub log_x2: bool,
    pub x2_tick_format: TickFormat,
    pub suppress_x2_ticks: bool,
    pub x2_label_offset: (f64, f64),
    pub x2_label_wrap: Option<usize>,
    pub x_datetime: Option<DateTimeAxis>,
    pub y_datetime: Option<DateTimeAxis>,
    pub x_tick_rotate: Option<f64>,
    /// How to handle x-axis tick labels that would overlap each other.
    pub x_label_overlap: AxisLabelOverlap,
    /// When true, the computed axis range snaps to the tick boundary that just
    /// contains the data — no extra breathing-room step is added.  Useful for
    /// cases like `TickFormat::Percent` where you want the axis to stop exactly
    /// at 100 % rather than extending to 110 % or 120 %.
    pub clamp_axis: bool,
    /// Like `clamp_axis` but only for the y-axis.  Set automatically by
    /// `auto_from_plots` when all histograms in the plot list are normalized
    /// (so that the y-axis tops out at exactly 1.0, not 1.1).
    pub clamp_y_axis: bool,
    /// Bin width detected from histogram data by `auto_from_plots`.  When set,
    /// the x-axis range is taken from the raw data range (no rounding outward)
    /// and ticks are generated as integer multiples of this width so they fall
    /// exactly on bar edges.  `None` when no histograms are present or when
    /// multiple overlapping histograms have differing bin widths.
    pub x_bin_width: Option<f64>,
    /// Number of character rows in the terminal target.  When set, legend
    /// `line_height` is quantised to an integer multiple of the cell height so
    /// that every legend entry lands on its own terminal row with no gaps.
    pub term_rows: Option<u32>,
    /// Override the lower bound of the x-axis after auto-ranging.
    pub x_axis_min: Option<f64>,
    /// Override the upper bound of the x-axis after auto-ranging.
    pub x_axis_max: Option<f64>,
    /// Override the lower bound of the y-axis after auto-ranging.
    pub y_axis_min: Option<f64>,
    /// Override the upper bound of the y-axis after auto-ranging.
    pub y_axis_max: Option<f64>,
    /// Override the lower bound of the secondary (twin-Y) y-axis after
    /// auto-ranging — mirrors `y_axis_min` for the y2 axis. Unlike
    /// `with_y2_range` (which still gets nice-rounded and capped near the
    /// underlying data via the same path as the auto-computed range), this
    /// is an unconditional override, exactly like `y_axis_min`/`y_axis_max`.
    pub y2_axis_min: Option<f64>,
    /// Override the upper bound of the secondary (twin-Y) y-axis after
    /// auto-ranging. See `y2_axis_min`.
    pub y2_axis_max: Option<f64>,
    /// Force `ComputedLayout::margin_left` to an exact pixel value, bypassing the
    /// auto-computation from y-tick-label width. Used by `TrackStack` to give every
    /// stacked panel an identical left margin so their x-axes pixel-align regardless
    /// of differing y-tick-label widths. `None` = auto (the normal path).
    pub force_margin_left: Option<f64>,
    /// Force `ComputedLayout::margin_right` to an exact pixel value. See `force_margin_left`.
    pub force_margin_right: Option<f64>,
    /// Force `ComputedLayout::margin_top` to an exact pixel value, bypassing the
    /// auto-computation from title/subtitle/notation height. The vertical mirror of
    /// `force_margin_left`, used by row-aligned composites (e.g. `BrickPopPlot`) to pin an
    /// embedded plot's row band to a known pixel span so per-row decorations align.
    /// `None` = auto (the normal path).
    pub force_margin_top: Option<f64>,
    /// Force `ComputedLayout::margin_bottom` to an exact pixel value. See `force_margin_top`.
    pub force_margin_bottom: Option<f64>,
    /// Number of group rows for a survival "number at risk" table drawn below the plot.
    /// Set by `auto_from_plots` when a `SurvivalPlot` has `risk_table` enabled; reserves
    /// extra `margin_bottom`. `None` = no table.
    pub risk_table_rows: Option<usize>,
    /// Number of annotation rows a plot draws itself between the x tick labels and
    /// the x-axis title (the sequence-logo consensus row). Set by `auto_from_plots`;
    /// each row reserves one tick-size line of `margin_bottom`, so the title is
    /// pushed down rather than overprinted. `0` = none.
    pub below_ticks_rows: usize,
    /// Explicit major tick step for the x-axis.  Skips auto computation when set.
    pub x_tick_step: Option<f64>,
    /// Explicit major tick step for the y-axis.  Skips auto computation when set.
    pub y_tick_step: Option<f64>,
    /// Explicit major tick positions for the x-axis; see [`Layout::with_x_tick_values`].
    pub x_tick_values: Option<Vec<f64>>,
    /// Explicit major tick positions for the y-axis; see [`Layout::with_y_tick_values`].
    pub y_tick_values: Option<Vec<f64>>,
    /// Sub-intervals between major ticks (e.g. 5 → 4 minor marks per gap), on
    /// both axes unless an axis sets its own.
    pub minor_ticks: Option<u32>,
    /// Minor tick sub-intervals for the x-axis only; overrides `minor_ticks`.
    pub x_minor_ticks: Option<u32>,
    /// Minor tick sub-intervals for the y-axis only; overrides `minor_ticks`.
    pub y_minor_ticks: Option<u32>,
    /// Keep x-axis minor ticks on whole numbers, for axes of discrete positions
    /// such as nucleotides; see [`Layout::with_x_integer_minor_ticks`].
    pub x_integer_minor_ticks: bool,
    /// Draw faint gridlines at minor tick positions, on each axis that has
    /// minor ticks.
    pub show_minor_grid: bool,
    /// Pixel offset applied to the x-axis label after auto-positioning: `(dx, dy)`.
    /// Positive dx shifts right; positive dy shifts down.
    pub x_label_offset: (f64, f64),
    /// Pixel offset applied to the y-axis label after auto-positioning: `(dx, dy)`.
    /// Positive dx shifts right (away from the left edge); positive dy shifts down.
    pub y_label_offset: (f64, f64),
    /// Pixel offset applied to the y2-axis label after auto-positioning: `(dx, dy)`.
    /// Positive dx shifts right (further from the right axis); positive dy shifts down.
    pub y2_label_offset: (f64, f64),
    /// Uniform scale factor for all plot chrome (font sizes, margins, tick marks,
    /// legend geometry, arrow sizes). Canvas `width`/`height` are not affected.
    /// Default: 1.0. Set via `with_scale(f)`.
    pub scale: f64,
    /// Angular position (in degrees) at which r-axis (ring) labels are drawn on
    /// polar plots. Default: midpoint between the 0° spoke and the first clockwise
    /// spoke (`360 / (theta_divisions * 2)`). Override to avoid overlap with
    /// custom theta tick labels.
    pub polar_r_label_angle: Option<f64>,
    /// When `true`, the SVG backend injects interactive CSS, JavaScript, and
    /// `data-*` attributes so the chart responds to hover, click, and search.
    pub interactive: bool,
    /// When `true`, enforce equal scaling on both axes so that one data unit
    /// spans the same number of pixels horizontally and vertically.  Circles
    /// rendered with equal aspect look circular; without it they look like
    /// ellipses whenever the x and y data ranges differ.
    pub equal_aspect: bool,
    /// When `true` (default), the y-axis lower bound is clamped to 0 when all
    /// data values are non-negative.  Set to `false` for plot types where zero
    /// has no special meaning (line, scatter, box, etc.) so the axis fits the
    /// data range instead.  Set automatically by `auto_from_plots`; can also be
    /// overridden manually.
    pub anchor_y_zero: bool,
    /// Number of vertical stagger tiers reserved above a BrickPlot notation track.
    /// Set automatically by `auto_from_plots` when a `BrickPlot` with `notations`
    /// is present, then trimmed by `resolve_brick_notation_tiers` to the tiers
    /// the labels really use.  `0` = no extra space.
    pub brick_notation_tiers: usize,
    /// Word-wrap the plot title at this many characters; `None` disables wrapping.
    pub title_wrap: Option<usize>,
    /// Word-wrap the x-axis label at this many characters; `None` disables wrapping.
    pub x_label_wrap: Option<usize>,
    /// Word-wrap the y-axis label at this many characters; `None` disables wrapping.
    pub y_label_wrap: Option<usize>,
    /// Word-wrap the secondary y-axis label at this many characters; `None` disables wrapping.
    pub y2_label_wrap: Option<usize>,
    /// Word-wrap legend labels and titles at this many characters; `None` disables wrapping.
    pub legend_wrap: Option<usize>,
    /// Extra right-margin pixels reserved for HorizonPlot row annotations
    /// (value labels and sign-color indicators).  Set automatically by
    /// `auto_from_plots`; zero when no annotations are requested.
    pub horizon_right_annot_px: f64,
    /// Extra right-margin pixels reserved for GanttPlot milestone/outside-bar
    /// labels drawn post-clip.  Set automatically by `auto_from_plots`.
    pub gantt_right_annot_px: f64,
    /// The Gantt labels behind `gantt_right_annot_px`, re-measured with the final
    /// fonts in `from_layout`.
    pub(crate) gantt_right_annot_needs: Vec<WidthNeed>,
    /// When `true`, all renderers replace palette colours with grey shades and
    /// hatch patterns, dash-cycle line plots, and shape-cycle scatter points.
    /// Produces output that is legible when printed in greyscale and meets
    /// common journal accessibility requirements.
    pub bw_mode: bool,
    /// Draw a semi-opaque background rect behind in-fill value labels (Bar,
    /// Treemap, Sunburst, Waffle, Mosaic, Funnel, Gantt) for readability over
    /// busy fills or hatch patterns. `None` (the default) follows `bw_mode` —
    /// on automatically in BW mode, off otherwise; `Some(_)` overrides that.
    pub label_background: Option<bool>,
}

impl Layout {
    pub fn new(x_range: (f64, f64), y_range: (f64, f64)) -> Self {
        Self {
            width: None,
            height: None,
            x_range,
            y_range,
            data_x_range: None,
            data_y_range: None,
            ticks: 5,
            show_grid: true,
            axis_line: AxisLine::Open,
            tick_align: TickAlign::Outside,
            tick_pos: TickPos::Primary,
            x_label: None,
            y_label: None,
            title: None,
            subtitle: None,
            subtitle_size: None,
            subtitle_wrap: None,
            x_categories: None,
            y_categories: None,
            y_category_positions: None,
            show_legend: false,
            show_colorbar: false,
            legend_position: LegendPosition::OutsideRightTop,
            legend_width: 120.0,
            legend_needs: Vec::new(),
            legend_width_override: None,
            legend_entries: None,
            legend_title: None,
            legend_groups: None,
            legend_box: true,
            legend_height: None,
            legend_entry_count: 0,
            legend_auto_labels: Vec::new(),
            legend_max_label_chars: 0,
            legend_col_limit: 0,
            legend_columns: 0,
            legend_entry_limit: 0,
            stats_entries: Vec::new(),
            stats_title: None,
            stats_position: LegendPosition::InsideTopLeft,
            stats_box: true,
            log_x: false,
            log_y: false,
            x_break: None,
            y_break: None,
            background: None,
            annotations: Vec::new(),
            reference_lines: Vec::new(),
            shaded_regions: Vec::new(),
            brackets: Vec::new(),
            suppress_x_ticks: false,
            suppress_y_ticks: false,
            font_family: None,
            tick_font_family: None,
            mono_font_family: None,
            title_size: 18,
            label_size: 14,
            tick_size: 12,
            body_size: 12,
            axis_line_width: None,
            tick_width: None,
            tick_length: None,
            grid_line_width: None,
            theme: Theme::default(),
            palette: None,
            x_tick_format: TickFormat::Auto,
            y_tick_format: TickFormat::Auto,
            colorbar_tick_format: TickFormat::Auto,
            colorbar_tick_values: None,
            auto_plot_size: (None, None),
            y2_range: None,
            data_y2_range: None,
            y2_label: None,
            log_y2: false,
            y2_tick_format: TickFormat::Auto,
            suppress_y2_ticks: false,
            x2_range: None,
            data_x2_range: None,
            x2_label: None,
            log_x2: false,
            x2_tick_format: TickFormat::Auto,
            suppress_x2_ticks: false,
            x2_label_offset: (0.0, 0.0),
            x2_label_wrap: None,
            x_datetime: None,
            y_datetime: None,
            x_tick_rotate: None,
            x_label_overlap: AxisLabelOverlap::Allow,
            clamp_axis: false,
            clamp_y_axis: false,
            x_bin_width: None,
            term_rows: None,
            x_axis_min: None,
            x_axis_max: None,
            y_axis_min: None,
            y_axis_max: None,
            y2_axis_min: None,
            y2_axis_max: None,
            force_margin_left: None,
            force_margin_right: None,
            force_margin_top: None,
            force_margin_bottom: None,
            risk_table_rows: None,
            below_ticks_rows: 0,
            x_tick_step: None,
            y_tick_step: None,
            x_tick_values: None,
            y_tick_values: None,
            minor_ticks: None,
            x_minor_ticks: None,
            y_minor_ticks: None,
            x_integer_minor_ticks: false,
            show_minor_grid: false,
            x_label_offset: (0.0, 0.0),
            y_label_offset: (0.0, 0.0),
            y2_label_offset: (0.0, 0.0),
            scale: 1.0,
            polar_r_label_angle: None,
            interactive: false,
            equal_aspect: false,
            anchor_y_zero: true,
            brick_notation_tiers: 0,
            title_wrap: None,
            x_label_wrap: None,
            y_label_wrap: None,
            y2_label_wrap: None,
            legend_wrap: None,
            horizon_right_annot_px: 0.0,
            gantt_right_annot_px: 0.0,
            gantt_right_annot_needs: Vec::new(),
            bw_mode: false,
            label_background: None,
        }
    }

    pub fn auto_from_data(data: &[f64], x_range: std::ops::Range<f64>) -> Self {
        let y_min = 0.0;
        let y_max = data.iter().cloned().fold(0.0, f64::max);

        Layout::new((x_range.start, x_range.end), (y_min, y_max * 1.05))
    }

    /// Build a `Layout` whose axis ranges are derived automatically from the
    /// bounding boxes of all plots.
    ///
    /// **y-axis zero anchor** — for plots where zero is a meaningful baseline
    /// (bar, histogram, stacked area, waterfall, lollipop, density, ridgeline,
    /// ECDF, survival, ROC, PR, funnel, streamgraph) the y-axis is anchored at
    /// 0 when all data is non-negative.  For all other plot types (line, scatter,
    /// box, violin, etc.) the axis fits the data range with a small breathing
    /// margin.  The computed [`Layout::anchor_y_zero`] field records which
    /// behaviour was chosen and can be overridden after the fact.
    pub fn auto_from_plots(plots: &[Plot]) -> Self {
        let mut x_min = f64::INFINITY;
        let mut x_max = f64::NEG_INFINITY;
        let mut y_min = f64::INFINITY;
        let mut y_max = f64::NEG_INFINITY;

        let mut x_labels = None;
        let mut y_labels = None;
        let mut y_label_positions: Option<Vec<f64>> = None;

        let mut has_legend: bool = false;
        let mut has_colorbar: bool = false;
        let mut has_manhattan: bool = false;
        let mut risk_table_rows: Option<usize> = None;
        let mut has_polar: bool = false;
        // Tracks whether any plot type requires the y-axis to be anchored at 0
        // (bar, histogram, stacked-area, etc.).  When false, the axis fits the data.
        let mut anchor_y_zero: bool = false;
        let mut max_label_len: usize = 0;
        let mut label_needs: Vec<WidthNeed> = Vec::new();
        let mut legend_entry_count: usize = 0;
        let mut brick_has_notations: bool = false;
        let mut has_brick: bool = false;
        let mut pyramid_normalize: Option<bool> = None;
        let mut horizon_right_annot_px: f64 = 0.0;
        let mut gantt_right_annot_px: f64 = 0.0;
        let mut gantt_right_annot_needs: Vec<WidthNeed> = Vec::new();
        // Measured now, before any font family is set: the bump-chart label padding
        // below widens the x data range at build time, so it uses the bundled faces.
        let build_fonts = FontSet::default();
        let mut bump_series_label_px: f64 = 0.0;
        let mut bump_n_time: usize = 0;
        let mut has_pareto: bool = false;
        let mut pareto_horizontal: bool = false;
        let mut bar_y_baseline_min: Option<f64> = None;
        let mut bar_y_baseline_max: Option<f64> = None;
        let mut bar_x_baseline_min: Option<f64> = None;
        let mut bar_x_baseline_max: Option<f64> = None;

        for plot in plots {
            if let Some(((xmin, xmax), (ymin, ymax))) = plot.bounds() {
                x_min = x_min.min(xmin);
                x_max = x_max.max(xmax);
                y_min = y_min.min(ymin);
                y_max = y_max.max(ymax);
            }

            if let Plot::Bar(bp) = plot {
                if bp.baseline == 0.0 {
                    anchor_y_zero = true;
                } else if bp.baseline.is_finite() {
                    if bp.horizontal {
                        bar_x_baseline_min =
                            Some(bar_x_baseline_min.map_or(bp.baseline, |v| v.min(bp.baseline)));
                        bar_x_baseline_max =
                            Some(bar_x_baseline_max.map_or(bp.baseline, |v| v.max(bp.baseline)));
                    } else {
                        bar_y_baseline_min =
                            Some(bar_y_baseline_min.map_or(bp.baseline, |v| v.min(bp.baseline)));
                        bar_y_baseline_max =
                            Some(bar_y_baseline_max.map_or(bp.baseline, |v| v.max(bp.baseline)));
                    }
                }
            } else if matches!(
                plot,
                Plot::Histogram(_)
                    | Plot::StackedArea(_)
                    | Plot::Waterfall(_)
                    | Plot::Lollipop(_)
                    | Plot::Ridgeline(_)
                    | Plot::Ecdf(_)
                    | Plot::Survival(_)
                    | Plot::Roc(_)
                    | Plot::Pr(_)
                    | Plot::Funnel(_)
                    | Plot::Streamgraph(_)
                    | Plot::Pareto(_)
            ) {
                anchor_y_zero = true;
            }
            if let Plot::Density(dp) = plot {
                if !dp.fit_y {
                    anchor_y_zero = true;
                }
            }

            if let Plot::SequenceLogo(sl) = plot {
                let groups = sl.legend_groups();
                if !groups.is_empty() {
                    has_legend = true;
                    legend_entry_count += groups.len();
                    // Measure the labels (not just count characters) so the
                    // legend box fits wide glyphs like `W`.
                    for (label, _) in &groups {
                        note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                    }
                }
            }

            if let Plot::Strip(sp) = plot {
                let labels = sp.groups.iter().map(|g| g.label.clone()).collect();
                if sp.horizontal {
                    y_labels = Some(labels);
                } else {
                    x_labels = Some(labels);
                }
                if let Some(ref label) = sp.legend_label {
                    has_legend = true;
                    if sp.group_colors.is_some() {
                        // Legend entries are the per-group labels (see collect_legend_entries)
                        for g in &sp.groups {
                            note_legend_label(&mut max_label_len, &mut label_needs, &g.label, 0);
                        }
                    } else {
                        note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                    }
                }
            }

            if let Plot::Box(bp) = plot {
                let labels = bp
                    .groups
                    .iter()
                    .map(|g| g.label.clone())
                    .collect::<Vec<_>>();
                if bp.horizontal {
                    y_labels = Some(labels);
                } else {
                    x_labels = Some(labels);
                }
            }

            if let Plot::Violin(vp) = plot {
                let labels = vp
                    .groups
                    .iter()
                    .map(|g| g.label.clone())
                    .collect::<Vec<_>>();
                if vp.horizontal {
                    y_labels = Some(labels);
                } else {
                    x_labels = Some(labels);
                }
                if let Some(ref label) = vp.legend_label {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
                if let Some(ref label) = vp.split_legend_label {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
            }

            if let Plot::Raincloud(rp) = plot {
                let labels = rp
                    .groups
                    .iter()
                    .map(|g| g.label.clone())
                    .collect::<Vec<_>>();
                if rp.horizontal {
                    y_labels = Some(labels);
                } else {
                    x_labels = Some(labels);
                }
                if rp.legend_label.is_some() {
                    has_legend = true;
                    for g in &rp.groups {
                        note_legend_label(&mut max_label_len, &mut label_needs, &g.label, 0);
                    }
                }
            }

            if let Plot::Waterfall(wp) = plot {
                let labels = wp.bars.iter().map(|b| b.label.clone()).collect::<Vec<_>>();
                x_labels = Some(labels);
            }

            if let Plot::Bar(bp) = plot {
                let labels = bp
                    .groups
                    .iter()
                    .map(|g| g.label.clone())
                    .collect::<Vec<_>>();
                if bp.horizontal {
                    y_labels = Some(labels);
                } else {
                    x_labels = Some(labels);
                }
                if let Some(ref ll) = bp.legend_label {
                    has_legend = true;
                    for l in ll {
                        note_legend_label(&mut max_label_len, &mut label_needs, l, 0);
                    }
                }
            }

            if let Plot::Pareto(pp) = plot {
                has_pareto = true;
                pareto_horizontal = pp.horizontal;
                // Must match the render order in `add_pareto` (sorted descending by
                // value unless `.with_sorted(false)`, then bucketed per
                // `max_categories`), or tick labels won't line up with the bars
                // they're supposed to label.
                let bars = pp.render_bars();
                let labels: Vec<String> = bars.iter().map(|b| b.label().to_string()).collect();
                if pp.horizontal {
                    y_labels = Some(labels);
                } else {
                    x_labels = Some(labels);
                }
                if pp.show_legend {
                    if let Some(ref l) = pp.bar_legend_label {
                        has_legend = true;
                        note_legend_label(&mut max_label_len, &mut label_needs, l, 0);
                    }
                    if let Some(ref l) = pp.line_legend_label {
                        has_legend = true;
                        note_legend_label(&mut max_label_len, &mut label_needs, l, 0);
                    }
                    // Bucketed "Other" segments each get their own legend entry
                    // (decoding the stack), same as the bar/line labels above.
                    for bar in &bars {
                        if let ParetoBar::Bucketed { segments, .. } = bar {
                            for seg in segments {
                                has_legend = true;
                                note_legend_label(
                                    &mut max_label_len,
                                    &mut label_needs,
                                    &seg.label,
                                    0,
                                );
                            }
                        }
                    }
                }
            }

            if let Plot::Scatter(sp) = plot {
                if let Some(ref label) = sp.legend_label {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
            }

            if let Plot::Line(lp) = plot {
                if let Some(ref label) = lp.legend_label {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
            }

            if let Plot::Series(sp) = plot {
                if let Some(ref label) = sp.legend_label {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
            }
            if let Plot::Brick(bp) = plot {
                has_brick = true;
                // Labels follow the *display* order, which `sort` may have
                // changed: display position 0 is the top row. The default
                // category axis places label `i` at y = i + 1, counting from
                // the bottom, so the two only line up if the positions are
                // given explicitly. They always are: deriving them from the
                // same `cigar_layout` the bricks use keeps the labels on their
                // rows whether or not CIGAR bars make the pitch uneven.
                let cl = bp.cigar_layout();
                let labels: Vec<String> = cl
                    .order
                    .iter()
                    .map(|&i| bp.names.get(i).cloned().unwrap_or_default())
                    .collect();
                y_label_positions = Some(
                    (0..cl.order.len())
                        .map(|pos| cl.total_units - cl.row_top_units[pos])
                        .collect(),
                );
                y_labels = Some(labels);
                has_legend = true;
                if let Some(ref template) = bp.template {
                    legend_entry_count += template.len();
                }
                if let Some(ref motifs) = bp.motifs {
                    // +1 when mark_primary is set: the primary entry gets a trailing '*'
                    let mark_bonus = if bp.mark_primary { 1 } else { 0 };
                    for v in motifs.values() {
                        note_legend_label(&mut max_label_len, &mut label_needs, v, mark_bonus);
                    }
                }
                // CIGAR operation entries are appended to the legend by
                // `collect_legend_entries`, so they must be measured here too or
                // the box is sized to the motif labels alone and a longer op
                // label ("insertion") is drawn outside it. Same list, via the
                // shared `cigar_legend_ops`, so the two cannot drift apart.
                for op in bp.cigar_legend_ops() {
                    legend_entry_count += 1;
                    note_legend_label(&mut max_label_len, &mut label_needs, op.label(), 0);
                }
                // Reserve vertical space for per-block notation labels when enabled.
                if bp
                    .notations
                    .as_ref()
                    .is_some_and(|n| n.iter().any(|o| o.is_some()))
                {
                    brick_has_notations = true;
                }
            }

            if let Plot::Pie(pp) = plot {
                if let Some(ref _label) = pp.legend_label {
                    has_legend = true;
                    let total = pp.total();
                    for slice in &pp.slices {
                        let entry_label = if let (true, Some(total)) = (pp.show_percent, total) {
                            let pct = slice.value / total * 100.0;
                            format!("{} ({:.1}%)", slice.label, pct)
                        } else {
                            slice.label.clone()
                        };
                        note_legend_label(&mut max_label_len, &mut label_needs, &entry_label, 0);
                    }
                }
            }

            if matches!(plot, Plot::Heatmap(_) | Plot::Histogram2d(_))
                || matches!(plot, Plot::Clustermap(cm) if cm.uses_colorbar())
                || matches!(plot, Plot::Hexbin(hb) if hb.show_colorbar)
                || matches!(plot, Plot::Treemap(tm) if matches!(tm.color_mode, crate::plot::treemap::TreemapColorMode::ByValue(_)) && tm.show_colorbar)
                || matches!(plot, Plot::Sunburst(sb) if matches!(sb.color_mode, crate::plot::sunburst::SunburstColorMode::ByValue(_)) && sb.show_colorbar)
                || matches!(plot, Plot::Quiver(q) if q.color_map.is_some())
            {
                has_colorbar = true;
            }

            if let Plot::Volcano(vp) = plot {
                if vp.legend_label.is_some() {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, "Down", 0);
                }
            }

            if let Plot::Manhattan(mp) = plot {
                if mp.legend_label.is_some() {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, "Genome-wide", 0);
                }
                has_manhattan = true;
            }

            if let Plot::DotPlot(dp) = plot {
                x_labels = Some(dp.x_categories.clone());
                // Reverse so y_cat[0] appears at the TOP (map_y maps larger values to top)
                y_labels = Some(dp.y_categories.iter().rev().cloned().collect());
                let dot_has_both = dp.size_label.is_some() && dp.color_legend_label.is_some();
                // Colorbar handled by stacked renderer when both are present
                if dp.color_legend_label.is_some() && !dot_has_both {
                    has_colorbar = true;
                }
                if dp.size_label.is_some() {
                    has_legend = true;
                    // Entry labels are short numbers like "100.0" (5 chars)
                    note_legend_label(&mut max_label_len, &mut label_needs, "", 5);
                }
            }

            if let Plot::StackedArea(sa) = plot {
                for label in sa.labels.iter().flatten() {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
            }

            if let Plot::Streamgraph(sg) = plot {
                if sg.legend_label.is_some() {
                    for label in sg.labels.iter().flatten() {
                        has_legend = true;
                        note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                    }
                }
            }

            if let Plot::Histogram(h) = plot {
                // Primary series label plus any stacked/overlaid group labels (kept in sync
                // with collect_legend_entries).
                if let Some(ref label) = h.legend_label {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
                for label in h.groups.iter().filter_map(|g| g.label.as_ref()) {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
            }

            if let Plot::DicePlot(dp) = plot {
                x_labels = Some(dp.x_categories.clone());
                // Reverse so y_cat[0] appears at the TOP
                y_labels = Some(dp.y_categories.iter().rev().cloned().collect());
                if dp.fill_legend_label.is_some() {
                    has_colorbar = true;
                }
                if !dp.dot_legend.is_empty() {
                    has_legend = true;
                    for (label, _) in &dp.dot_legend {
                        note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                    }
                }
                if let Some(ref title) = dp.position_legend_label {
                    has_legend = true;
                    // Title is centre-anchored — needs same headroom as entry labels.
                    note_legend_label(&mut max_label_len, &mut label_needs, title, 0);
                    for label in &dp.category_labels {
                        note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                    }
                }
                if let Some(ref title) = dp.size_legend_label {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, title, 0);
                    note_legend_label(&mut max_label_len, &mut label_needs, "", 5);
                }
                for label in &dp.y_categories {
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
            }

            if let Plot::Candlestick(cp) = plot {
                let continuous = cp.candles.iter().any(|c| c.x.is_some());
                if !continuous {
                    let labels = cp.candles.iter().map(|c| c.label.clone()).collect();
                    x_labels = Some(labels);
                }
                if let Some(ref label) = cp.legend_label {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
            }

            if let Plot::Contour(cp) = plot {
                if cp.filled {
                    has_colorbar = true;
                }
                if let Some(ref label) = cp.legend_label {
                    if !cp.filled {
                        has_legend = true;
                        note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                    }
                }
            }

            if let Plot::Chord(cp) = plot {
                if cp.legend_label.is_some() {
                    has_legend = true;
                    for label in &cp.labels {
                        note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                    }
                }
            }

            if let Plot::Sankey(sp) = plot {
                if sp.legend_label.is_some() {
                    has_legend = true;
                    for node in &sp.nodes {
                        note_legend_label(&mut max_label_len, &mut label_needs, &node.label, 0);
                    }
                }
            }

            if let Plot::Radar(rp) = plot {
                if rp.show_legend {
                    has_legend = true;
                    for s in &rp.series {
                        if let Some(ref lbl) = s.label {
                            note_legend_label(&mut max_label_len, &mut label_needs, lbl, 0);
                        }
                    }
                    for r in &rp.references {
                        if let Some(ref lbl) = r.label {
                            note_legend_label(&mut max_label_len, &mut label_needs, lbl, 0);
                        }
                    }
                }
            }

            if let Plot::Network(net) = plot {
                if net.legend_label.is_some() {
                    has_legend = true;
                    // Measure group labels, or node labels if no groups.
                    let mut seen_groups: std::collections::HashSet<&str> =
                        std::collections::HashSet::new();
                    for node in &net.nodes {
                        if let Some(ref g) = node.group {
                            if seen_groups.insert(g.as_str()) {
                                note_legend_label(&mut max_label_len, &mut label_needs, g, 0);
                            }
                        }
                    }
                    if seen_groups.is_empty() {
                        for node in &net.nodes {
                            note_legend_label(&mut max_label_len, &mut label_needs, &node.label, 0);
                        }
                    }
                }
            }

            if let Plot::PhyloTree(t) = plot {
                if t.legend_label.is_some() {
                    has_legend = true;
                    // Ids outside `nodes` get no legend entry.
                    for node in t.clade_colors.iter().filter_map(|(id, _)| t.nodes.get(*id)) {
                        let lbl = node.label.as_deref().unwrap_or("");
                        note_legend_label(&mut max_label_len, &mut label_needs, lbl, 0);
                    }
                }
            }

            if let Plot::Synteny(sp) = plot {
                if sp.legend_label.is_some() {
                    has_legend = true;
                    for seq in &sp.sequences {
                        note_legend_label(&mut max_label_len, &mut label_needs, &seq.label, 0);
                    }
                }
            }

            if let Plot::Density(dp) = plot {
                if let Some(ref label) = dp.legend_label {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
            }

            if let Plot::Lollipop(lp) = plot {
                if let Some(ref label) = lp.legend_label {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
            }

            if let Plot::Quiver(q) = plot {
                if let Some(ref label) = q.legend_label {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
            }

            if let Plot::Survival(sp) = plot {
                if sp.legend_label.is_some() {
                    has_legend = true;
                    for g in &sp.groups {
                        note_legend_label(&mut max_label_len, &mut label_needs, &g.label, 0);
                    }
                }
                if sp.risk_table && !sp.groups.is_empty() {
                    risk_table_rows = Some(sp.groups.len());
                }
            }

            if let Plot::Roc(roc) = plot {
                if roc.legend_label.is_some() {
                    has_legend = true;
                    for g in &roc.groups {
                        // Measure the label plus the fixed "  (AUC = x.xxx)" suffix that
                        // is appended at render time (digits are tabular, so the actual
                        // value doesn't change the width) rather than estimating its
                        // character count.
                        let full = format!("{}  (AUC = 0.000)", g.label);
                        note_legend_label(&mut max_label_len, &mut label_needs, &full, 0);
                    }
                }
            }

            if let Plot::Pr(pr) = plot {
                if pr.legend_label.is_some() {
                    has_legend = true;
                    for g in &pr.groups {
                        // Measure the label plus the fixed "  (AUC-PR = x.xxx)" suffix
                        // appended at render time, rather than estimating its char count.
                        let full = format!("{}  (AUC-PR = 0.000)", g.label);
                        note_legend_label(&mut max_label_len, &mut label_needs, &full, 0);
                    }
                }
            }

            if let Plot::Slope(sp) = plot {
                // Reversed: points[0] at top; y=n is the largest y value (maps to top)
                y_labels = Some(sp.points.iter().rev().map(|p| p.label.clone()).collect());
                if sp.legend_label.is_some() {
                    has_legend = true;
                    if sp.color_by_direction {
                        // "Decrease" is the longest direction label (8 chars)
                        note_legend_label(&mut max_label_len, &mut label_needs, "", 8);
                    } else if let Some(ref gc) = sp.group_colors {
                        // Per-group: use point labels
                        let _ = gc;
                        for p in &sp.points {
                            note_legend_label(&mut max_label_len, &mut label_needs, &p.label, 0);
                        }
                    } else {
                        note_legend_label(&mut max_label_len, &mut label_needs, "", 5);
                    }
                }
            }

            if let Plot::Forest(fp) = plot {
                // Reversed: row[0] at top, map_y maps larger values to top
                y_labels = Some(fp.rows.iter().rev().map(|r| r.label.clone()).collect());
                if let Some(ref label) = fp.legend_label {
                    has_legend = true;
                    note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
                }
            }

            if let Plot::Ridgeline(rp) = plot {
                // Reversed: group[0] at top, map_y maps larger values to top
                y_labels = Some(rp.groups.iter().rev().map(|g| g.label.clone()).collect());
                if rp.show_legend {
                    has_legend = true;
                    for g in &rp.groups {
                        note_legend_label(&mut max_label_len, &mut label_needs, &g.label, 0);
                    }
                }
            }

            if let Plot::Bump(bp) = plot {
                let n = bp.total_series_count();
                let n_time = bp.n_time_points();
                // x_categories: one per time point (labels or "1", "2", ...)
                let x_cats: Vec<String> = if !bp.x_labels.is_empty() {
                    bp.x_labels.clone()
                } else {
                    (1..=n_time).map(|i| i.to_string()).collect()
                };
                x_labels = Some(x_cats);
                // y_categories: rank labels with rank-1 at top.
                // axis.rs draws y_categories[i] at y_val=i+1; rank r is plotted at y_data=n+1-r.
                // So y_categories[i] at y_val=i+1 corresponds to rank n-i → label "n-i".
                y_labels = Some((1..=n).rev().map(|r| r.to_string()).collect());
                if bp.legend {
                    has_legend = true;
                    let series = bp.resolved_series();
                    for s in &series {
                        note_legend_label(&mut max_label_len, &mut label_needs, &s.name, 0);
                    }
                }
                if bp.show_series_labels {
                    let series = bp.resolved_series();
                    let widest = build_fonts.widest_text_width(
                        series.iter().map(|s| s.name.as_str()),
                        12.0,
                        FontStyle::Regular,
                    );
                    let label_px = widest + bp.dot_radius + 10.0;
                    bump_series_label_px = bump_series_label_px.max(label_px);
                    bump_n_time = bump_n_time.max(n_time);
                }
            }

            if let Plot::Polar(pp) = plot {
                has_polar = true;
                if pp.show_legend {
                    has_legend = true;
                    for s in &pp.series {
                        if let Some(ref lbl) = s.label {
                            note_legend_label(&mut max_label_len, &mut label_needs, lbl, 0);
                        }
                    }
                }
            }

            if let Plot::Ternary(tp) = plot {
                if tp.show_legend {
                    has_legend = true;
                    for g in tp.unique_groups() {
                        note_legend_label(&mut max_label_len, &mut label_needs, &g, 0);
                    }
                }
            }

            if let Plot::Venn(vp) = plot {
                if vp.legend_label.is_some() {
                    has_legend = true;
                    for s in &vp.sets {
                        note_legend_label(&mut max_label_len, &mut label_needs, &s.label, 0);
                    }
                }
            }

            if let Plot::Parallel(pp) = plot {
                if pp.legend_label.is_some() {
                    has_legend = true;
                    for g in pp.groups() {
                        note_legend_label(&mut max_label_len, &mut label_needs, &g, 0);
                    }
                }
            }

            if let Plot::Mosaic(mp) = plot {
                if mp.legend_label.is_some() {
                    has_legend = true;
                    for row in mp.effective_row_order() {
                        note_legend_label(&mut max_label_len, &mut label_needs, &row, 0);
                    }
                }
            }

            if let Plot::Ecdf(ep) = plot {
                if ep.legend_label.is_some() {
                    has_legend = true;
                    for g in &ep.groups {
                        note_legend_label(&mut max_label_len, &mut label_needs, &g.label, 0);
                    }
                }
            }

            if let Plot::QQ(qp) = plot {
                if qp.legend_label.is_some() {
                    has_legend = true;
                    for g in &qp.groups {
                        note_legend_label(&mut max_label_len, &mut label_needs, &g.label, 0);
                    }
                }
            }

            // 3D plot types: check for legend label and z-colormap
            let (legend_3d, cmap_3d) = match plot {
                Plot::Scatter3D(sp) => (sp.legend_label.as_deref(), sp.z_colormap.is_some()),
                Plot::Surface3D(sp) => (sp.legend_label.as_deref(), sp.z_colormap.is_some()),
                Plot::Quiver3D(qp) => (qp.legend_label.as_deref(), qp.color_map.is_some()),
                _ => (None, false),
            };
            if let Some(label) = legend_3d {
                has_legend = true;
                note_legend_label(&mut max_label_len, &mut label_needs, label, 0);
            }
            if cmap_3d {
                has_colorbar = true;
            }

            if let Plot::Funnel(fp) = plot {
                if fp.legend_label.is_some() {
                    has_legend = true;
                    for s in &fp.stages {
                        note_legend_label(&mut max_label_len, &mut label_needs, &s.label, 0);
                    }
                }
            }

            if let Plot::Rose(rp) = plot {
                if rp.legend_label.is_some() {
                    has_legend = true;
                    for s in &rp.series {
                        note_legend_label(&mut max_label_len, &mut label_needs, &s.name, 0);
                    }
                }
            }

            if let Plot::Calendar(cp) = plot {
                if cp.show_legend {
                    has_legend = true;
                }
            }

            if let Plot::Pyramid(pp) = plot {
                // y-categories: age groups, bottom (index 0) → top (last)
                y_labels = Some(pp.age_labels());
                // Record normalization flag for post-loop tick format setup
                pyramid_normalize = Some(pp.normalize);
                if pp.show_legend {
                    has_legend = true;
                    if pp.series.len() <= 1 {
                        // Single-series pyramids legend the two side labels. Measure both
                        // so the box hugs their real width; a bare char count left
                        // the legend width at its minimum and clipped labels like "Female".
                        note_legend_label(&mut max_label_len, &mut label_needs, &pp.left_label, 0);
                        note_legend_label(&mut max_label_len, &mut label_needs, &pp.right_label, 0);
                    } else {
                        for s in &pp.series {
                            note_legend_label(&mut max_label_len, &mut label_needs, &s.label, 0);
                        }
                    }
                }
            }

            if let Plot::Horizon(hp) = plot {
                if !hp.series.is_empty() {
                    // y_categories: series[0] at top → reversed list
                    y_labels = Some(hp.series.iter().rev().map(|s| s.label.clone()).collect());
                    if hp.show_legend {
                        has_legend = true;
                        for s in &hp.series {
                            note_legend_label(&mut max_label_len, &mut label_needs, &s.label, 0);
                        }
                    }
                    if hp.show_value_labels || hp.show_sign_colors {
                        // Reserve right-margin space for per-row annotations.
                        // Estimate: sign char ("+"/"-") + up to 7-digit value, at tick_size width.
                        // We don't know tick_size here yet (it's scale-dependent), so use a
                        // pixel constant; the ComputedLayout scale factor is applied later.
                        horizon_right_annot_px = 68.0;
                    }
                }
            }

            if let Plot::Gantt(gp) = plot {
                if !gp.tasks.is_empty() {
                    // y_categories: row[0] at top → reversed list (bottom-to-top)
                    let labels_top_to_bottom = gp.row_labels();
                    y_labels = Some(labels_top_to_bottom.into_iter().rev().collect());
                    for label in gp.row_labels() {
                        note_legend_label(&mut max_label_len, &mut label_needs, &label, 0);
                    }
                    if let Some(ref lbl) = gp.legend_label {
                        has_legend = true;
                        note_legend_label(&mut max_label_len, &mut label_needs, lbl, 0);
                    }
                    // Reserve right margin for milestone labels and outside-bar labels
                    // drawn post-clip at font_size≈11, plus gap+diamond.
                    if gp.show_labels {
                        let pad = gp.milestone_size + 14.0;
                        let needs: Vec<WidthNeed> = gp
                            .tasks
                            .iter()
                            .map(|t| WidthNeed::Text {
                                text: t.label.clone(),
                                size: 11.0,
                                style: FontStyle::Regular,
                                bonus_chars: 0,
                                pad,
                            })
                            .collect();
                        let widest = needs
                            .iter()
                            .map(|n| n.width(&build_fonts))
                            .fold(0.0, f64::max);
                        // `widest + pad` with pad 0 for an empty task list, as before.
                        gantt_right_annot_px = gantt_right_annot_px.max(widest.max(pad));
                        gantt_right_annot_needs.push(WidthNeed::Fixed(pad));
                        gantt_right_annot_needs.extend(needs);
                    }
                }
            }

            if let Plot::Waffle(wp) = plot {
                if wp.legend_label.is_some() {
                    has_legend = true;
                    let total: f64 = wp.categories.iter().map(|c| c.value).sum();
                    let n_cells = wp.drawable_cells().unwrap_or(0);
                    // Use largest-remainder counts to compute annotated label lengths
                    let counts = crate::render::render::waffle_largest_remainder(
                        &wp.categories.iter().map(|c| c.value).collect::<Vec<_>>(),
                        n_cells,
                    );
                    for (i, cat) in wp.categories.iter().enumerate() {
                        let label = waffle_legend_label(cat, i, total, &counts, wp);
                        note_legend_label(&mut max_label_len, &mut label_needs, &label, 0);
                    }
                }
            }
        }

        // Extend x bounds for BumpPlot endpoint series labels so they render inside
        // the clip zone.  Uses the default auto plot_width (600 px from from_layout)
        // to compute the needed data-unit padding p on each side, solving:
        //   (0.5 + p) / (n + 2p) * 600 >= label_px
        // → p = (label_px * n − 300) / (600 − 2 * label_px)
        if bump_series_label_px > 0.0 && bump_n_time > 0 {
            let l = bump_series_label_px;
            let n = bump_n_time as f64;
            let auto_w = 600.0_f64;
            let denom = auto_w - 2.0 * l;
            let p = if denom > 0.0 {
                ((l * n - 0.5 * auto_w) / denom).max(0.0)
            } else {
                n * 0.5 // label wider than half the plot — fallback
            };
            if p > 0.0 {
                x_min = x_min.min(0.5 - p);
                x_max = x_max.max(bump_n_time as f64 + 0.5 + p);
            }
        }

        // Save raw data range before padding (log scale needs it)
        let raw_x = (x_min, x_max);
        let raw_y = (y_min, y_max);

        // Add a small margin so data points don't land exactly on axis edges.
        // Category-based plots (bar, box, violin, brick) already have built-in
        // padding in their bounds(), so only pad continuous-axis plots.
        // Grid-based plots (heatmap, histogram2d) also skip padding.
        //
        // Strategy: add 1% of the data span to max (and symmetrically to negative
        // min). This is just enough to push an exact tick-boundary value above the
        // boundary so that auto_nice_range's ceil moves it up by exactly one step,
        // avoiding the old flat "+1" which could expand a 0-1 range to 0-2.
        let has_x_cats = x_labels.is_some();
        let has_y_cats = y_labels.is_some();
        if !has_x_cats && !has_colorbar && x_max > x_min {
            let x_span = x_max - x_min;
            if x_min > 0.0 && x_min > x_span {
                // Large positive offset (e.g. years, genomic positions): padding
                // relative to the absolute value would push the axis to start at 0.
                // Instead pad by a fraction of the data range.
                let pad = x_span * 0.05;
                x_min -= pad;
                x_max += pad;
            } else {
                x_max += x_span * 0.01;
                if x_min >= 0.0 {
                    x_min = 0.0;
                } else {
                    x_min -= x_span * 0.01;
                }
            }
        }
        if !has_y_cats && !has_colorbar && y_max > y_min {
            let y_span = y_max - y_min;
            y_max += y_span * 0.01;
            if y_min >= 0.0 && anchor_y_zero {
                y_min = 0.0;
            } else if y_min >= 0.0 {
                // Fit-to-data: add breathing room but don't cross into negative territory.
                y_min = (y_min - y_span * 0.01).max(0.0);
            } else {
                y_min -= y_span * 0.01;
            }
        }

        let mut layout = Self::new((x_min, x_max), (y_min, y_max));
        layout.anchor_y_zero = anchor_y_zero;
        layout.data_x_range = Some(raw_x);
        layout.data_y_range = Some(raw_y);
        if raw_y.1 > raw_y.0 {
            if let Some(b) = bar_y_baseline_min {
                if raw_y.0 == b {
                    layout.y_range.0 = b;
                    layout.y_axis_min = Some(b);
                }
            }
            if let Some(b) = bar_y_baseline_max {
                if raw_y.1 == b {
                    layout.y_range.1 = b;
                    layout.y_axis_max = Some(b);
                }
            }
        }
        if raw_x.1 > raw_x.0 {
            if let Some(b) = bar_x_baseline_min {
                if raw_x.0 == b {
                    layout.x_range.0 = b;
                    layout.x_axis_min = Some(b);
                }
            }
            if let Some(b) = bar_x_baseline_max {
                if raw_x.1 == b {
                    layout.x_range.1 = b;
                    layout.x_axis_max = Some(b);
                }
            }
        }
        if has_pareto {
            // Cumulative percentage's true extent is (0, 100), always — but feeding
            // that as *both* the padded and raw range left `resolve_axis_range`'s
            // #98 capping check with nothing to cap (nice_max_padded == nice_max_raw,
            // both exactly 100), so the axis topped out with zero headroom: the
            // guaranteed-100% final point (and its label, if shown) sat flush
            // against the plot's top edge and got clipped. Pad the *padded* input by
            // the same 1% breathing room every other axis gets (see the y_max
            // adjustment above) so the capping logic has genuine slack to work
            // with — it then supplies its own small (~5%) headroom, same as it
            // would for any other axis whose raw max lands exactly on a tick.
            //
            // `TickFormat::Percent` multiplies by 100 before appending "%" (it's
            // designed for fractional 0..1 inputs) — cumulative values are already
            // stored as 0..100, so that would double-multiply. A plain "%" suffix
            // makes the axis unambiguous without relying on the axis title, same
            // fix as the threshold-line label.
            //
            // Horizontal mode puts values on the X-axis, so the cumulative line
            // pairs with a secondary X-axis (drawn on top) instead of Y (right).
            if pareto_horizontal {
                layout.x2_range = Some((0.0, 101.0));
                layout.data_x2_range = Some((0.0, 100.0));
                if layout.x2_label.is_none() {
                    layout.x2_label = Some("Cumulative %".to_string());
                }
                if matches!(layout.x2_tick_format, TickFormat::Auto) {
                    layout.x2_tick_format =
                        TickFormat::Custom(Arc::new(|v: f64| format!("{v:.0}%")));
                }
            } else {
                layout.y2_range = Some((0.0, 101.0));
                layout.data_y2_range = Some((0.0, 100.0));
                if layout.y2_label.is_none() {
                    layout.y2_label = Some("Cumulative %".to_string());
                }
                if matches!(layout.y2_tick_format, TickFormat::Auto) {
                    layout.y2_tick_format =
                        TickFormat::Custom(Arc::new(|v: f64| format!("{v:.0}%")));
                }
                // Pareto's x-axis is always categorical text labels, and Pareto data
                // often has many categories (unlike a typical hand-built bar chart) —
                // default to rotated + collision-thinned labels so a many-category
                // chart is readable out of the box (not needed in horizontal mode,
                // where categories move to the Y-axis and read fine unrotated). The
                // CLI already applied rotation on top of `Layout::auto_from_plots`;
                // moving the default here means library (non-CLI) callers get the
                // same behavior without having to know to set it themselves. Both
                // can still be overridden afterward by chaining
                // `.with_x_tick_rotate()` / `.with_x_label_overlap()`.
                if layout.x_tick_rotate.is_none() {
                    layout.x_tick_rotate = Some(-45.0);
                }
                if matches!(layout.x_label_overlap, AxisLabelOverlap::Allow) {
                    layout.x_label_overlap = AxisLabelOverlap::Thin;
                }
            }
        }
        layout.horizon_right_annot_px = horizon_right_annot_px;
        layout.gantt_right_annot_px = gantt_right_annot_px;
        layout.gantt_right_annot_needs = gantt_right_annot_needs;
        if brick_has_notations {
            layout.brick_notation_tiers = crate::plot::brick::BRICK_NOTATION_TIERS;
        }
        if let Some(labels) = x_labels {
            layout = layout.with_x_categories(labels);
        }

        if let Some(labels) = y_labels {
            layout = layout.with_y_categories(labels);
        }
        if let Some(pos) = y_label_positions {
            layout.y_category_positions = Some(pos);
        }

        // DotPlot with both size legend + colorbar uses a single stacked column
        let has_dot_stacked = plots.iter().any(|p| {
            if let Plot::DotPlot(dp) = p {
                dp.size_label.is_some() && dp.color_legend_label.is_some()
            } else {
                false
            }
        });

        layout.risk_table_rows = risk_table_rows;

        if has_legend {
            layout = layout.with_show_legend();
            layout.legend_entry_count = legend_entry_count;
            layout.legend_max_label_chars = max_label_len;
            // Fit the widest entry label plus swatch + gap + padding (40 px even
            // when no label was recorded).
            layout.legend_needs.push(WidthNeed::Fixed(40.0));
            layout
                .legend_needs
                .extend(label_needs.into_iter().map(|mut need| {
                    if let WidthNeed::Text { pad, .. } = &mut need {
                        *pad = 40.0;
                    }
                    need
                }));
            layout.refresh_legend_width();
            if has_brick {
                layout.legend_entry_limit = 20;
            }

            // Record the auto-collected labels so `from_layout` can size the
            // columns a too-tall flat legend reflows into. Taken from
            // `collect_legend_entries` (what the renderer draws) rather than the
            // `legend_entry_count` tally, which only some plot types maintain.
            // The width is reserved in `from_layout`, not here, so later
            // `with_legend_*` calls and the final canvas height are respected.
            layout.legend_auto_labels = crate::render::render::collect_legend_entries(plots)
                .into_iter()
                .map(|e| e.label)
                .collect();

            // Position legend die face needs 3 cells wide — ensure legend_width fits.
            for plot in plots.iter() {
                if let crate::render::plots::Plot::DicePlot(dp) = plot {
                    if dp.position_legend_label.is_some() {
                        let max_cat = dp
                            .category_labels
                            .iter()
                            .map(|l| l.len())
                            .max()
                            .unwrap_or(3);
                        let die_cell_w = (max_cat as f64 * 5.5 + 10.0).max(24.0);
                        layout
                            .legend_needs
                            .push(WidthNeed::Fixed(3.0 * die_cell_w + 20.0));
                        layout.refresh_legend_width();
                    }
                }
            }
        }

        if has_dot_stacked {
            // Single column sized exactly for the stacked colorbar + size-legend; a firm
            // override so content sizing can't widen it.
            layout.legend_width_override = Some(75.0);
            layout.refresh_legend_width();
        }

        if has_colorbar {
            layout.show_colorbar = true;
            // Collect the values every colorbar will label so `from_layout` can size the
            // right margin / colorbar inset to the widest label once the (possibly
            // user-overridden) colorbar tick format is known.
            let cb_values: Vec<f64> = plots
                .iter()
                .filter_map(colorbar_tick_values_for)
                .flatten()
                .collect();
            if !cb_values.is_empty() {
                layout.colorbar_tick_values = Some(cb_values);
            }
        }

        if has_manhattan {
            // Suppress numeric x tick labels and tick marks; chromosome names are drawn by add_manhattan.
            layout.x_tick_format = TickFormat::Custom(Arc::new(|_| String::new()));
            layout.suppress_x_ticks = true;
            // Disable horizontal grid lines so threshold lines pop out clearly.
            layout.show_grid = false;
        }

        if has_polar {
            // Use degrees as default tick format for polar plots.
            layout.x_tick_format = TickFormat::Degree;
        }

        // UpSet plots manage their own axes; disable the standard grid.
        if plots.iter().any(|p| matches!(p, Plot::UpSet(_))) {
            layout.show_grid = false;
        }

        // Brick positions are whole nucleotides, so a minor tick at 1.25 means nothing.
        if plots.iter().any(|p| matches!(p, Plot::Brick(_))) {
            layout.x_integer_minor_ticks = true;
        }

        // Brick rows and horizon bands fill the plot area: gridlines would show
        // through translucent horizon bands and leave a stray line past the
        // bricks. `with_show_grid(true)` afterwards turns them back on.
        if plots
            .iter()
            .any(|p| matches!(p, Plot::Brick(_) | Plot::Horizon(_)))
        {
            layout.show_grid = false;
        }

        // Sequence logos want integer positions on the x-axis and no grid —
        // gridlines fight with per-position letter columns, and fractional
        // ticks like "2.5" are nonsense for base positions.  Pin the exact
        // axis span so `auto_nice_range` doesn't pad the first / last column
        // away from the y-axis.
        if let Some(sl) = plots.iter().find_map(|p| match p {
            Plot::SequenceLogo(sl) => Some(sl),
            _ => None,
        }) {
            layout.show_grid = false;
            if sl.title.is_some() {
                layout.title = sl.title.clone();
            }
            // The consensus row is drawn one line below the tick labels (see
            // `logo_render::add_consensus_row`); reserve that line so the
            // x-axis title moves down instead of being overprinted.
            if sl.show_consensus {
                layout.below_ticks_rows = 1;
            }
            let n = sl.n_positions();
            if n > 0 {
                let labels: Vec<String> =
                    (0..n).map(|i| format!("{}", sl.start + i as i64)).collect();
                layout = layout.with_x_categories(labels);
                let (x_lo, x_hi) = sl.x_span();
                layout.x_axis_min = Some(x_lo);
                layout.x_axis_max = Some(x_hi);
            }
            // Canvas width (auto-widen, or wrapping onto rows) is decided at
            // render time in `logo_render::prepare_logo`, so a width set after
            // this call still counts as explicit.
            // Pin the y-axis to the theoretical ceiling — log₂(alphabet size)
            // in bits, 1.0 in probability.  Letting `auto_nice_range` round
            // outward would top a protein logo at 5 bits when the maximum
            // achievable information content is log₂(20) ≈ 4.32, understating
            // how conserved a fully-conserved column actually is.  Frequency
            // mode has no theoretical ceiling, so it keeps auto-ranging.
            if !matches!(sl.units, crate::plot::logo::LogoUnits::Frequency) {
                layout.y_axis_min = Some(0.0);
                layout.y_axis_max = Some(sl.y_max());
            }
        }

        // Population pyramid: absolute-value x-tick format
        if let Some(is_pct) = pyramid_normalize {
            layout.x_tick_format = TickFormat::Custom(Arc::new(move |v| {
                let a = v.abs();
                if is_pct {
                    if a == 0.0 {
                        "0%".to_string()
                    } else if a >= 10.0 {
                        format!("{:.0}%", a)
                    } else {
                        format!("{:.1}%", a)
                    }
                } else if a == 0.0 {
                    "0".to_string()
                } else if a >= 1_000_000.0 {
                    format!("{:.1}M", a / 1_000_000.0)
                } else if a >= 1_000.0 {
                    format!("{:.1}k", a / 1_000.0)
                } else if a >= 10.0 {
                    format!("{:.0}", a)
                } else {
                    format!("{:.1}", a)
                }
            }));
        }

        // For normalized histograms the y range is always [0, 1].  Clamp the
        // y-axis so it stops at exactly 1.0 rather than rounding up to 1.1.
        // Only activate when every histogram in the list is normalized (mixing
        // normalized with un-normalized histograms produces a y_max that is a
        // count, not 1.0, so clamping is unnecessary there).
        let any_hist = plots.iter().any(|p| matches!(p, Plot::Histogram(_)));
        let all_normalized = plots.iter().all(|p| match p {
            Plot::Histogram(h) => h.normalize && !h.density,
            _ => true, // non-histogram plots don't vote
        });
        if any_hist && all_normalized {
            layout.clamp_y_axis = true;
        }

        // Collect bin widths from all histograms.  When every histogram shares
        // the same bin width (the common case, including overlapping histograms
        // with a shared range), store it so the axis code can generate ticks
        // that fall exactly on bar edges.
        if any_hist {
            let bin_widths: Vec<f64> = plots
                .iter()
                .filter_map(|p| {
                    if let Plot::Histogram(h) = p {
                        if let Some((edges, _)) = &h.precomputed {
                            if edges.len() >= 2 {
                                let bw = edges[1] - edges[0];
                                let uniform = edges
                                    .windows(2)
                                    .all(|w| (w[1] - w[0] - bw).abs() < 1e-9 * bw.abs().max(1e-10));
                                if uniform {
                                    return Some(bw);
                                }
                            }
                            return None;
                        }
                        h.range.map(|r| (r.1 - r.0) / h.bins as f64)
                    } else {
                        None
                    }
                })
                .collect();
            if !bin_widths.is_empty() {
                let first = bin_widths[0];
                if bin_widths
                    .iter()
                    .all(|&bw| (bw - first).abs() < 1e-9 * first.abs().max(1e-10))
                {
                    layout.x_bin_width = Some(first);
                }
            }
        }

        // BrickPlot::with_row_height — auto-size canvas height so each row is
        // exactly `row_height_px` pixels tall.  We compute the real margin
        // overhead from ComputedLayout (margins do not depend on canvas size)
        // rather than using a fixed estimate, so the result is exact.
        // Only the first BrickPlot with `row_height_px` takes effect.
        for plot in plots.iter() {
            if let Plot::Brick(bp) = plot {
                if let Some(rh) = bp.row_height_px {
                    let n = bp.num_rows();
                    if n > 0 {
                        let cl = ComputedLayout::from_layout(&layout);
                        let overhead = cl.margin_top + cl.margin_bottom;
                        // Size from the y extent, not the row count: a CIGAR
                        // bar adds height to the rows that draw one, so using
                        // `n` here would squash every brick row below
                        // `row_height_px`.
                        let units = bp.cigar_layout().total_units.max(n as f64);
                        layout.height = Some(rh * units + overhead);
                        break;
                    }
                }
            }
        }

        // WafflePlot — auto-size canvas height to keep cells square.
        // For wide grids (cols >> rows) the default 450px plot height would leave
        // a large blank gap above and below the grid; here we shrink the canvas to
        // match the height that the width-constrained cell size implies.
        // Only applied when the user has not already set an explicit height.
        if layout.height.is_none() {
            for plot in plots.iter() {
                if let Plot::Waffle(wp) = plot {
                    if wp.rows > 0 && wp.cols > 0 {
                        let cl = ComputedLayout::from_layout(&layout);
                        let plot_w = cl.plot_width();
                        // Cell size is constrained by width when cols > rows*(plot_w/plot_h)
                        let cell_px = plot_w / wp.cols as f64;
                        let natural_grid_h = cell_px * wp.rows as f64;
                        let default_plot_h = cl.plot_height();
                        // Only shrink — never expand beyond the default canvas height
                        if natural_grid_h < default_plot_h {
                            let overhead = cl.margin_top + cl.margin_bottom;
                            // Add a modest bottom padding so the unit label (if any)
                            // and the grid itself aren't flush against the canvas edge.
                            let bottom_pad = if wp.unit_label.is_some() { 28.0 } else { 12.0 };
                            layout.height = Some(natural_grid_h + overhead + bottom_pad);
                        }
                        break; // only the first WafflePlot drives the sizing
                    }
                }
            }
        }

        // HorizonPlot — auto-size canvas height when row_height is set.
        if layout.height.is_none() {
            for plot in plots.iter() {
                if let Plot::Horizon(hp) = plot {
                    if let Some(rh) = hp.row_height {
                        let n = hp.series.len();
                        if n > 0 {
                            let cl = ComputedLayout::from_layout(&layout);
                            let overhead = cl.margin_top + cl.margin_bottom;
                            layout.height = Some(rh * n as f64 + overhead);
                            break;
                        }
                    }
                }
            }
        }

        // Clustermap categorical annotation tracks: one titled legend group per track, laid
        // out by the grouped-legend path (which also widens the legend to fit).
        for plot in plots.iter() {
            if let Plot::Clustermap(cm) = plot {
                // The cells' own swatch legend (categorical / binned) first, then one group
                // per categorical annotation track.
                for (title, entries) in cm
                    .cell_legend_group()
                    .into_iter()
                    .chain(cm.annotation_legend_groups())
                {
                    let entries = entries
                        .into_iter()
                        .map(|e| LegendEntry {
                            label: e.label,
                            color: e.color,
                            shape: LegendShape::Rect,
                            dasharray: None,
                            outline: None,
                        })
                        .collect();
                    layout = layout.with_legend_group(title, entries);
                }
            }
        }

        // Clustermap with a fixed cell size: ask for exactly the plot area the table needs.
        // The canvas is that plus the margins, which are resolved at render time, so a title
        // or legend added after this still leaves the cells at the requested size.
        for plot in plots.iter() {
            if let Plot::Clustermap(cm) = plot {
                let Some((cw, ch)) = cm.cell_size else {
                    continue;
                };
                let (rows, cols) = cm.dims();
                if rows == 0 || cols == 0 {
                    continue;
                }
                let body_size = layout.body_size as f64 * layout.scale.max(0.1);
                // Sized at build time, before any font family is set: the bundled faces.
                let f = crate::render::render::clustermap_frame(cm, body_size, &FontSet::default());
                layout.auto_plot_size = (
                    Some(f.left() + cols as f64 * cw + f.right()),
                    Some(f.top() + rows as f64 * ch + f.bottom()),
                );
                break;
            }
        }

        layout
    }

    pub fn with_x_categories(mut self, labels: Vec<String>) -> Self {
        self.x_categories = Some(labels);
        self
    }

    pub fn with_y_categories(mut self, labels: Vec<String>) -> Self {
        self.y_categories = Some(labels);
        self
    }

    pub fn with_width(mut self, width: f64) -> Self {
        self.width = Some(width);
        self
    }

    pub fn with_height(mut self, height: f64) -> Self {
        self.height = Some(height);
        self
    }

    /// Size the plot area (the region inside the axes) instead of the whole canvas.
    ///
    /// Margins for the title, axis labels, ticks and legend are worked out as usual, and the
    /// canvas becomes the plot area plus those margins. Use it when the data area has to be
    /// an exact size, e.g. so each heatmap cell is a whole number of pixels, or so several
    /// figures line up. The default plot area is 600 x 450.
    ///
    /// [`Layout::with_width`] and [`Layout::with_height`] fix the canvas instead and take
    /// precedence on their axis. A size that isn't positive and finite is ignored. Plots that
    /// lay themselves out inside the canvas without axes (pie, chord, treemap and the like)
    /// get the extra room but don't fill it exactly.
    ///
    /// ```rust,no_run
    /// use kuva::prelude::*;
    ///
    /// let data = vec![vec![1.0, 2.0, 3.0], vec![4.0, 5.0, 6.0]];
    /// let plots = vec![Plot::Heatmap(Heatmap::new().with_data(data))];
    /// // 3 x 2 cells of 40 px each, whatever the margins turn out to be.
    /// let layout = Layout::auto_from_plots(&plots).with_plot_size(120.0, 80.0);
    /// ```
    pub fn with_plot_size(mut self, width: f64, height: f64) -> Self {
        let ok = |v: f64| (v.is_finite() && v > 0.0).then_some(v);
        if let Some(w) = ok(width) {
            self.auto_plot_size.0 = Some(w);
        }
        if let Some(h) = ok(height) {
            self.auto_plot_size.1 = Some(h);
        }
        self
    }

    pub fn with_title<S: Into<String>>(mut self, title: S) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Set a subtitle rendered centred under the title in a muted colour (the title
    /// colour blended toward the background). Sized at `round(0.7 × title_size)` unless
    /// overridden with [`with_subtitle_size`](Self::with_subtitle_size). Handy for a
    /// one-line data summary. Like the title, it is a single line unless a wrap width is
    /// set (via [`with_subtitle_wrap`](Self::with_subtitle_wrap) or the global wrap).
    pub fn with_subtitle<S: Into<String>>(mut self, subtitle: S) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Set an explicit subtitle font size in px, overriding the default
    /// `round(0.7 × title_size)`.
    pub fn with_subtitle_size(mut self, size: u32) -> Self {
        self.subtitle_size = Some(size);
        self
    }

    /// Word-wrap the subtitle at `max_chars` characters, independently of the title
    /// (the subtitle renders at a smaller size, so it fits more characters per line).
    pub fn with_subtitle_wrap(mut self, max_chars: usize) -> Self {
        self.subtitle_wrap = if max_chars > 0 { Some(max_chars) } else { None };
        self
    }

    pub fn with_x_label<S: Into<String>>(mut self, label: S) -> Self {
        self.x_label = Some(label.into());
        self
    }

    pub fn with_y_label<S: Into<String>>(mut self, label: S) -> Self {
        self.y_label = Some(label.into());
        self
    }

    /// Shift the x-axis label by `(dx, dy)` pixels from its auto-computed position.
    /// Positive `dx` moves right; positive `dy` moves down.
    pub fn with_x_label_offset(mut self, dx: f64, dy: f64) -> Self {
        self.x_label_offset = (dx, dy);
        self
    }

    /// Shift the y-axis label by `(dx, dy)` pixels from its auto-computed position.
    /// Positive `dx` moves right (away from the left edge); positive `dy` moves down.
    pub fn with_y_label_offset(mut self, dx: f64, dy: f64) -> Self {
        self.y_label_offset = (dx, dy);
        self
    }

    pub fn with_ticks(mut self, ticks: usize) -> Self {
        self.ticks = ticks;
        self
    }

    pub fn with_show_grid(mut self, show: bool) -> Self {
        self.show_grid = show;
        self
    }

    /// Set which axis border lines are drawn around the plot area.
    ///
    /// - [`AxisLine::Open`] *(default)* — bottom and left axes only.
    /// - [`AxisLine::Box`] — all four sides (publication / pgfplots style).
    ///
    /// See also [`with_box_axes`](Self::with_box_axes) as a shorthand for `AxisLine::Box`.
    /// Accepts `AxisLine` or `&str` / `String` (`"open"`, `"box"`, `"frame"`, `"enclosed"`).
    pub fn with_axis_line<L: Into<AxisLine>>(mut self, line: L) -> Self {
        self.axis_line = line.into();
        self
    }

    /// Shorthand for `.with_axis_line(AxisLine::Box)` — draws all four axis borders.
    pub fn with_box_axes(self) -> Self {
        self.with_axis_line(AxisLine::Box)
    }

    /// Set the direction tick marks extend relative to the axis line.
    ///
    /// - [`TickAlign::Outside`] *(default)* — ticks extend outward from the plot area.
    /// - [`TickAlign::Inside`] — ticks extend inward into the plot area (publication style).
    /// - [`TickAlign::Center`] — ticks straddle the axis line equally on both sides.
    ///
    /// Accepts `TickAlign` or `&str` / `String` (`"inside"`, `"outside"`, `"center"`).
    pub fn with_tick_align<A: Into<TickAlign>>(mut self, align: A) -> Self {
        self.tick_align = align.into();
        self
    }

    /// Set whether tick marks appear on the primary axes only or on all four sides.
    ///
    /// - [`TickPos::Primary`] *(default)* — ticks on bottom and left axes only.
    /// - [`TickPos::Both`] — ticks mirrored onto the top and right axes as well.
    ///   Automatically promotes `axis_line` to [`AxisLine::Box`] so the border
    ///   lines appear alongside the mirrored ticks.
    ///
    /// Accepts `TickPos` or `&str` / `String` (`"primary"`, `"both"`, `"mirror"`).
    pub fn with_tick_pos<P: Into<TickPos>>(mut self, pos: P) -> Self {
        self.tick_pos = pos.into();
        if self.tick_pos == TickPos::Both {
            self.axis_line = AxisLine::Box;
        }
        self
    }

    fn with_show_legend(mut self) -> Self {
        self.show_legend = true;
        self
    }

    pub fn with_legend_position(mut self, pos: LegendPosition) -> Self {
        self.legend_position = pos;
        self
    }

    /// Re-derives `legend_width` from the order-independent content accumulator and any
    /// explicit override. An override always wins; otherwise the widest content seen so
    /// far is used, falling back to the default when no content has been measured.
    fn refresh_legend_width(&mut self) {
        self.legend_width = self.legend_width_with(&self.fonts());
    }

    /// The legend width measured with `fonts`: an explicit override, else the widest
    /// recorded content, else the 120 px default. `from_layout` and the renderers
    /// call this with the final fonts, so the `legend_width` field (kept current
    /// for the fonts known when each builder ran) is never relied on for layout.
    pub(crate) fn legend_width_with(&self, fonts: &FontSet) -> f64 {
        if let Some(px) = self.legend_width_override {
            return px;
        }
        let auto = self
            .legend_needs
            .iter()
            .map(|need| need.width(fonts))
            .fold(0.0, f64::max);
        if auto > 0.0 {
            auto
        } else {
            120.0
        }
    }

    /// The Gantt label margin measured with `fonts`. Falls back to the
    /// `gantt_right_annot_px` field when no labels were recorded (it is public and
    /// may have been set directly).
    pub(crate) fn gantt_right_annot_width(&self, fonts: &FontSet) -> f64 {
        if self.gantt_right_annot_needs.is_empty() {
            return self.gantt_right_annot_px;
        }
        self.gantt_right_annot_needs
            .iter()
            .map(|need| need.width(fonts))
            .fold(0.0, f64::max)
    }

    /// The fonts this layout measures with, resolved from its current font
    /// families (explicit, then theme; tick labels from the tick family).
    pub(crate) fn fonts(&self) -> FontSet {
        FontSet::resolve(
            self.font_family
                .as_deref()
                .or(self.theme.font_family.as_deref()),
            self.tick_font_family.as_deref(),
        )
        .with_mono(self.mono_font_family.as_deref())
    }

    /// Records the needs for a set of entry labels: swatch + gap + text, with no
    /// minimum (the box hugs its content; `with_legend_width` can widen it). An
    /// empty set still reserves the swatch.
    fn note_entry_labels<'a>(&mut self, labels: impl IntoIterator<Item = &'a str>) {
        const ENTRY_PAD: f64 = 41.0;
        self.legend_needs.push(WidthNeed::Fixed(ENTRY_PAD));
        let size = self.body_size as f64;
        for label in labels {
            self.legend_needs.push(WidthNeed::Text {
                text: label.to_string(),
                size,
                style: FontStyle::Regular,
                bonus_chars: 0,
                pad: ENTRY_PAD,
            });
        }
    }

    /// Records a bold legend title that needs `title_px + 10` to fit.
    fn note_legend_title(&mut self, title: &str) {
        self.legend_needs.push(WidthNeed::Text {
            text: title.to_string(),
            size: self.body_size as f64,
            style: FontStyle::Bold,
            bonus_chars: 0,
            pad: 10.0,
        });
    }

    /// Supply `Vec<LegendEntry>` directly, bypassing auto-collection from plot data.
    /// Contributes the widest entry to the order-independent legend width.
    pub fn with_legend_entries(mut self, entries: Vec<LegendEntry>) -> Self {
        self.note_entry_labels(entries.iter().map(|e| e.label.as_str()));
        self.refresh_legend_width();
        self.show_legend = true;
        self.legend_entries = Some(entries);
        self
    }

    /// Place legend at absolute SVG canvas pixel coordinates; no right-margin reserved.
    pub fn with_legend_at(mut self, x: f64, y: f64) -> Self {
        self.legend_position = LegendPosition::Custom(x, y);
        self.show_legend = true;
        self
    }

    /// Place the legend at data-space coordinates, mapped through `map_x`/`map_y` at render time.
    pub fn with_legend_at_data(mut self, x: f64, y: f64) -> Self {
        self.legend_position = LegendPosition::DataCoords(x, y);
        self.show_legend = true;
        self
    }

    /// Show or hide the legend background and border box (default: `true`).
    pub fn with_legend_box(mut self, show: bool) -> Self {
        self.legend_box = show;
        self
    }

    /// Set a bold title row above legend entries. Contributes the title width to the
    /// order-independent legend width, so the title fits regardless of when it is set.
    pub fn with_legend_title<S: Into<String>>(mut self, title: S) -> Self {
        let t = title.into();
        // Title is centre-anchored; needs legend_width >= title_px + 10 to stay inside the box.
        self.note_legend_title(&t);
        self.refresh_legend_width();
        self.legend_title = Some(t);
        self
    }

    /// Add a labelled group of legend entries. Multiple calls stack; takes priority over
    /// `with_legend_entries`.
    /// Also widens `legend_width` to accommodate the group title and entry labels.
    pub fn with_legend_group<S: Into<String>>(
        mut self,
        title: S,
        entries: Vec<LegendEntry>,
    ) -> Self {
        let t = title.into();
        // Group title is start-anchored at legend_x+5; needs legend_width >= title_px + 10.
        self.note_legend_title(&t);
        // Entry labels start at legend_x+25 (after swatch); same basis as with_legend_entries.
        self.note_entry_labels(entries.iter().map(|e| e.label.as_str()));
        self.refresh_legend_width();
        self.legend_groups
            .get_or_insert_with(Vec::new)
            .push(LegendGroup { title: t, entries });
        self.show_legend = true;
        self
    }

    /// Override the auto-computed legend width. Wins over content-derived sizing
    /// regardless of when it is called relative to the other `with_legend_*` builders.
    pub fn with_legend_width(mut self, px: f64) -> Self {
        self.legend_width_override = Some(px);
        self.refresh_legend_width();
        self
    }

    /// Cap the number of columns for `OutsideBottomColumns` legend layout.
    /// `0` means no limit (auto from available width).
    pub fn with_legend_col_limit(mut self, n: usize) -> Self {
        self.legend_col_limit = n;
        self
    }

    /// Lay the legend out in `n` columns, filled top to bottom (like matplotlib's
    /// `ncol`). With `n` at least the number of entries the legend is a single
    /// row, which suits the `OutsideTop*` and `OutsideBottom*` positions: three
    /// series above the plot take one line instead of three. Works at every
    /// position; the margin the legend reserves follows its real size.
    ///
    /// Applies to flat legends (not `with_legend_group`) and not to
    /// `OutsideBottomColumns`, which sizes its own columns
    /// ([`Layout::with_legend_col_limit`]). `0` (the default) keeps one column.
    pub fn with_legend_columns(mut self, n: usize) -> Self {
        self.legend_columns = n;
        self
    }

    /// Cap the number of entries shown in an `OutsideBottomColumns` legend.
    /// Entries beyond this are replaced with a "… (+N more)" line.
    /// `0` means unlimited. Defaults to 20 for BrickPlot.
    pub fn with_legend_entry_limit(mut self, n: usize) -> Self {
        self.legend_entry_limit = n;
        self
    }

    /// Override the auto-computed legend height. Use when content overflows the default box.
    pub fn with_legend_height(mut self, px: f64) -> Self {
        self.legend_height = Some(px);
        self
    }

    /// Add multiple pre-formatted lines to the stats box (e.g. `"R² = 0.847"`).
    ///
    /// Replaces any previously set entries.  Position defaults to `InsideTopLeft`.
    pub fn with_stats_box(mut self, entries: Vec<impl Into<String>>) -> Self {
        self.stats_entries = entries.into_iter().map(|s| s.into()).collect();
        self
    }

    /// Append a single line to the stats box.
    pub fn with_stats_entry(mut self, entry: impl Into<String>) -> Self {
        self.stats_entries.push(entry.into());
        self
    }

    /// Set the stats box position and entries in one call.
    pub fn with_stats_box_at(
        mut self,
        position: LegendPosition,
        entries: Vec<impl Into<String>>,
    ) -> Self {
        self.stats_position = position;
        self.stats_entries = entries.into_iter().map(|s| s.into()).collect();
        self
    }

    /// Add a bold title rendered above the stats box entries.
    pub fn with_stats_title(mut self, title: impl Into<String>) -> Self {
        self.stats_title = Some(title.into());
        self
    }

    /// Show or hide the background + border box around the stats entries. Default: `true`.
    pub fn with_stats_box_border(mut self, show: bool) -> Self {
        self.stats_box = show;
        self
    }

    /// Set a uniform scale factor for all plot chrome.
    ///
    /// Multiplies font sizes, margins, tick mark lengths, legend padding and swatch
    /// geometry, and annotation arrow sizes.  Canvas `width`/`height` are **not**
    /// scaled — the user controls those independently (or relies on auto-sizing).
    ///
    /// Useful for producing large SVG exports without manually adjusting every size
    /// parameter.  For raster PNG output at higher DPI, use `PngBackend`'s DPI scale
    /// instead.
    ///
    /// `TextAnnotation::font_size` and `ReferenceLine::stroke_width` are user-set
    /// and are **not** auto-scaled; set them explicitly if needed.
    ///
    /// Clamped to a minimum of 0.1 to prevent degenerate sub-pixel rendering.
    pub fn with_scale(mut self, f: f64) -> Self {
        self.scale = f.max(0.1);
        self
    }

    /// Override the angle (degrees) at which r-axis labels are drawn on polar plots.
    ///
    /// By default, labels sit at the midpoint between the 0° spoke and the first
    /// clockwise spoke (`360 / (theta_divisions * 2)`). Use this to nudge them when
    /// a custom theta tick label would overlap.
    ///
    /// ```rust,no_run
    /// use kuva::render::layout::Layout;
    /// use kuva::plot::polar::{PolarPlot, PolarMode};
    /// use kuva::render::plots::Plot;
    ///
    /// let plot = PolarPlot::new().with_series(vec![1.0_f64], vec![0.0_f64]);
    /// let plots = vec![Plot::Polar(plot)];
    /// let layout = Layout::auto_from_plots(&plots)
    ///     .with_polar_r_label_angle(30.0); // labels at 30° from north
    /// ```
    pub fn with_polar_r_label_angle(mut self, deg: f64) -> Self {
        self.polar_r_label_angle = Some(deg);
        self
    }

    /// Enable black-and-white accessibility mode.
    ///
    /// When active, all renderers replace palette colours with grey shades and
    /// hatch-pattern overlays, line plots cycle through dash patterns, and
    /// scatter plots cycle through marker shapes.  The resulting output is
    /// legible when printed in greyscale and satisfies the accessibility
    /// requirements of most scientific journals.
    pub fn with_bw_mode(mut self) -> Self {
        self.bw_mode = true;
        self
    }

    /// Explicitly force in-fill value labels' background rect on (`true`) or
    /// off (`false`), overriding the `bw_mode`-linked default. Applies to
    /// Bar, Treemap, Sunburst, Waffle, Mosaic, Funnel, and Gantt.
    pub fn with_label_background(mut self, enabled: bool) -> Self {
        self.label_background = Some(enabled);
        self
    }

    /// Enable SVG interactivity: hover highlighting, click-to-pin, search box,
    /// coordinate readout, and legend-driven dim/highlight.
    pub fn with_interactive(mut self) -> Self {
        self.interactive = true;
        self
    }

    /// Enforce equal x/y scaling so that one data unit spans the same number of
    /// pixels on both axes.  Circles look circular; squares look square.  The
    /// axis with the smaller data-to-pixel ratio is expanded symmetrically around
    /// its midpoint until both ratios match.  Has no effect on log-scale axes.
    pub fn with_equal_aspect(mut self) -> Self {
        self.equal_aspect = true;
        self
    }

    /// Word-wrap all text elements (title, subtitle, axis labels, legend) at
    /// `max_chars` characters.  Acts as a fallback: per-element overrides
    /// (`with_title_wrap`, `with_subtitle_wrap`, `with_legend_wrap`, etc.) always
    /// take precedence regardless of call order.
    pub fn with_wrap(mut self, max_chars: usize) -> Self {
        let v = if max_chars > 0 { Some(max_chars) } else { None };
        if self.title_wrap.is_none() {
            self.title_wrap = v;
        }
        if self.x_label_wrap.is_none() {
            self.x_label_wrap = v;
        }
        if self.y_label_wrap.is_none() {
            self.y_label_wrap = v;
        }
        if self.y2_label_wrap.is_none() {
            self.y2_label_wrap = v;
        }
        if self.legend_wrap.is_none() {
            self.legend_wrap = v;
        }
        if self.subtitle_wrap.is_none() {
            self.subtitle_wrap = v;
        }
        self
    }

    /// Word-wrap the plot title at `max_chars` characters.
    pub fn with_title_wrap(mut self, max_chars: usize) -> Self {
        self.title_wrap = if max_chars > 0 { Some(max_chars) } else { None };
        self
    }

    /// Word-wrap the x-axis label at `max_chars` characters.
    pub fn with_x_label_wrap(mut self, max_chars: usize) -> Self {
        self.x_label_wrap = if max_chars > 0 { Some(max_chars) } else { None };
        self
    }

    /// Word-wrap the y-axis label at `max_chars` characters.
    pub fn with_y_label_wrap(mut self, max_chars: usize) -> Self {
        self.y_label_wrap = if max_chars > 0 { Some(max_chars) } else { None };
        self
    }

    /// Word-wrap the secondary y-axis label at `max_chars` characters.
    pub fn with_y2_label_wrap(mut self, max_chars: usize) -> Self {
        self.y2_label_wrap = if max_chars > 0 { Some(max_chars) } else { None };
        self
    }

    /// Word-wrap legend labels and titles at `max_chars` characters.
    pub fn with_legend_wrap(mut self, max_chars: usize) -> Self {
        self.legend_wrap = if max_chars > 0 { Some(max_chars) } else { None };
        self
    }

    pub fn with_log_x(mut self) -> Self {
        self.log_x = true;
        self
    }

    pub fn with_log_y(mut self) -> Self {
        self.log_y = true;
        self
    }

    pub fn with_log_scale(mut self) -> Self {
        self.log_x = true;
        self.log_y = true;
        self
    }

    /// Break the y axis between `lo` and `hi`: values up to `lo` and from
    /// `hi` on are drawn to scale either side of a short gap, and the stretch
    /// between them is skipped. Use it when one group dwarfs the rest.
    ///
    /// Linear numeric axes only; ignored on log or categorical axes, with
    /// `equal_aspect`, or when the break is not strictly inside the axis range.
    ///
    /// ```
    /// use kuva::render::layout::Layout;
    /// let layout = Layout::new((0.0, 4.0), (0.0, 1000.0)).with_y_break(12.0, 940.0);
    /// assert_eq!(layout.y_break.unwrap().lo, 12.0);
    /// ```
    pub fn with_y_break(self, lo: f64, hi: f64) -> Self {
        self.with_y_break_config(AxisBreak::new(lo, hi))
    }

    /// Break the y axis with a fully configured [`AxisBreak`] (gap width,
    /// marks).
    pub fn with_y_break_config(mut self, brk: AxisBreak) -> Self {
        self.y_break = Some(brk);
        self
    }

    /// Canvas background colour (any CSS colour string; `"none"` or
    /// `"transparent"` for an unfilled canvas). Overrides the theme's
    /// background; prefer this over setting `Scene::background_color` after
    /// rendering so anything drawn in the background colour, such as the
    /// axis-break cover, matches.
    pub fn with_background(mut self, color: impl Into<String>) -> Self {
        self.background = Some(color.into());
        self
    }

    /// Break the x axis between `lo` and `hi`; see [`Self::with_y_break`].
    pub fn with_x_break(self, lo: f64, hi: f64) -> Self {
        self.with_x_break_config(AxisBreak::new(lo, hi))
    }

    /// Break the x axis with a fully configured [`AxisBreak`].
    pub fn with_x_break_config(mut self, brk: AxisBreak) -> Self {
        self.x_break = Some(brk);
        self
    }

    pub fn with_annotation(mut self, annotation: TextAnnotation) -> Self {
        self.annotations.push(annotation);
        self
    }

    pub fn with_reference_line(mut self, line: ReferenceLine) -> Self {
        self.reference_lines.push(line);
        self
    }

    pub fn with_shaded_region(mut self, region: ShadedRegion) -> Self {
        self.shaded_regions.push(region);
        self
    }

    /// Add a significance bracket between two categorical groups. See
    /// [`SignificanceBracket`] for anchors, label formats and positioning.
    pub fn with_bracket(mut self, bracket: SignificanceBracket) -> Self {
        self.brackets.push(bracket);
        self
    }

    /// Shortcut for a star-labelled bracket between groups `a` and `b` with
    /// p-value `p`, auto-stacked above the data. Anchors may be category
    /// labels (`&str`), zero-based indices (`usize`) or axis values (`f64`).
    ///
    /// ```
    /// use kuva::render::layout::Layout;
    /// let layout = Layout::new((0.5, 2.5), (0.0, 1.0))
    ///     .with_x_categories(vec!["ctrl".into(), "drug".into()])
    ///     .with_significance("ctrl", "drug", 0.004);
    /// assert_eq!(layout.brackets[0].label(), "**");
    /// ```
    pub fn with_significance(
        self,
        a: impl Into<BracketAnchor>,
        b: impl Into<BracketAnchor>,
        p: f64,
    ) -> Self {
        self.with_bracket(SignificanceBracket::new(a, b, p))
    }

    /// Set the font family (a CSS `font-family` list) for all text. The first
    /// family is the one layout measures: a font registered with
    /// `kuva::fonts::register_font_file` (feature `custom_fonts`) is measured with
    /// its own metrics, anything else as the bundled DejaVu Sans.
    pub fn with_font_family<S: Into<String>>(mut self, family: S) -> Self {
        self.font_family = Some(family.into());
        self.refresh_legend_width();
        self
    }

    /// Set the font family of the axis tick labels only, e.g. `"monospace"` for
    /// fixed-width category labels such as sequence contexts. Titles, axis labels,
    /// and legends keep [`with_font_family`](Self::with_font_family)'s family.
    /// Layout measures tick labels in this family: a registered custom font with its
    /// own metrics, a monospace family as DejaVu Sans Mono, anything else as DejaVu
    /// Sans.
    pub fn with_tick_font_family<S: Into<String>>(mut self, family: S) -> Self {
        self.tick_font_family = Some(family.into());
        self
    }

    /// Set the font family for code spans (backtick text in rich-text labels),
    /// which otherwise use DejaVu Sans Mono. A font registered with
    /// `kuva::fonts::register_font_file` (feature `custom_fonts`) is measured
    /// with its own metrics; any other family is measured as DejaVu Sans Mono.
    pub fn with_mono_font_family<S: Into<String>>(mut self, family: S) -> Self {
        self.mono_font_family = Some(family.into());
        self
    }

    pub fn with_title_size(mut self, size: u32) -> Self {
        self.title_size = size;
        self
    }

    pub fn with_label_size(mut self, size: u32) -> Self {
        self.label_size = size;
        self
    }

    pub fn with_tick_size(mut self, size: u32) -> Self {
        self.tick_size = size;
        self
    }

    pub fn with_body_size(mut self, size: u32) -> Self {
        self.body_size = size;
        self
    }

    /// Set the axis line stroke width in logical pixels (at scale 1.0).
    /// Affects the X and Y axis border lines only, not ticks or grid.
    pub fn with_axis_line_width(mut self, width: f64) -> Self {
        self.axis_line_width = Some(width);
        self
    }

    /// Set the tick mark stroke width in logical pixels (at scale 1.0).
    pub fn with_tick_width(mut self, width: f64) -> Self {
        self.tick_width = Some(width);
        self
    }

    /// Set the major tick mark length in logical pixels (at scale 1.0).
    /// Minor tick length is scaled proportionally (60% of major).
    pub fn with_tick_length(mut self, length: f64) -> Self {
        self.tick_length = Some(length);
        self
    }

    /// Set the grid line stroke width in logical pixels (at scale 1.0).
    pub fn with_grid_line_width(mut self, width: f64) -> Self {
        self.grid_line_width = Some(width);
        self
    }

    pub fn with_theme(mut self, theme: Theme) -> Self {
        self.show_grid = theme.show_grid;
        if let Some(ref font) = theme.font_family {
            self.font_family = Some(font.clone());
        }
        self.theme = theme;
        self.refresh_legend_width();
        self
    }

    pub fn with_palette(mut self, palette: Palette) -> Self {
        self.palette = Some(palette);
        self
    }

    /// Set the same tick format for both axes.
    pub fn with_tick_format(mut self, fmt: TickFormat) -> Self {
        self.x_tick_format = fmt.clone();
        self.y_tick_format = fmt;
        self
    }

    /// Set the tick format for the x-axis only.
    pub fn with_x_tick_format(mut self, fmt: TickFormat) -> Self {
        self.x_tick_format = fmt;
        self
    }

    /// Set the tick format for the y-axis only.
    pub fn with_y_tick_format(mut self, fmt: TickFormat) -> Self {
        self.y_tick_format = fmt;
        self
    }

    /// Set the tick format for colorbar labels. Default: [`TickFormat::Auto`]
    /// (switches to scientific notation for values ≥ 10 000 or ≤ 0.01).
    pub fn with_colorbar_tick_format(mut self, fmt: TickFormat) -> Self {
        self.colorbar_tick_format = fmt;
        self
    }

    pub fn with_y2_range(mut self, min: f64, max: f64) -> Self {
        self.y2_range = Some((min, max));
        self
    }

    pub fn with_y2_label<S: Into<String>>(mut self, label: S) -> Self {
        self.y2_label = Some(label.into());
        self
    }

    /// Shift the y2-axis label by `(dx, dy)` pixels from its auto-computed position.
    /// Positive `dx` moves right (further from the right axis); positive `dy` moves down.
    pub fn with_y2_label_offset(mut self, dx: f64, dy: f64) -> Self {
        self.y2_label_offset = (dx, dy);
        self
    }

    pub fn with_log_y2(mut self) -> Self {
        self.log_y2 = true;
        self
    }

    pub fn with_y2_tick_format(mut self, fmt: TickFormat) -> Self {
        self.y2_tick_format = fmt;
        self
    }

    /// Set the secondary X-axis range (drawn on top, mirroring the secondary
    /// Y-axis on the right). Used by horizontal `ParetoPlot`.
    pub fn with_x2_range(mut self, min: f64, max: f64) -> Self {
        self.x2_range = Some((min, max));
        self
    }

    pub fn with_x2_label<S: Into<String>>(mut self, label: S) -> Self {
        self.x2_label = Some(label.into());
        self
    }

    /// Shift the x2-axis label by `(dx, dy)` pixels from its auto-computed position.
    /// Positive `dx` moves right; positive `dy` moves down (closer to the plot).
    pub fn with_x2_label_offset(mut self, dx: f64, dy: f64) -> Self {
        self.x2_label_offset = (dx, dy);
        self
    }

    pub fn with_x2_label_wrap(mut self, max_chars: usize) -> Self {
        self.x2_label_wrap = if max_chars > 0 { Some(max_chars) } else { None };
        self
    }

    pub fn with_log_x2(mut self) -> Self {
        self.log_x2 = true;
        self
    }

    pub fn with_x2_tick_format(mut self, fmt: TickFormat) -> Self {
        self.x2_tick_format = fmt;
        self
    }

    pub fn with_x_datetime(mut self, axis: DateTimeAxis) -> Self {
        self.x_datetime = Some(axis);
        self
    }

    pub fn with_y_datetime(mut self, axis: DateTimeAxis) -> Self {
        self.y_datetime = Some(axis);
        self
    }

    pub fn with_x_tick_rotate(mut self, angle: f64) -> Self {
        self.x_tick_rotate = Some(angle);
        self
    }

    /// Set the strategy for handling overlapping x-axis tick labels.
    ///
    /// - [`AxisLabelOverlap::Allow`] — draw every label (default).
    /// - [`AxisLabelOverlap::Thin`] — skip labels that would overlap the previous one.
    /// - [`AxisLabelOverlap::Stagger`] — place colliding labels in an alternating second row.
    pub fn with_x_label_overlap(mut self, overlap: AxisLabelOverlap) -> Self {
        self.x_label_overlap = overlap;
        self
    }

    /// Snap both axes to the tick boundary that just contains the data,
    /// with no extra breathing-room step.  Useful for `TickFormat::Percent`
    /// (so the axis stops at 100 % instead of 110 %) or any domain where the
    /// data naturally fills the full scale.
    pub fn with_clamp_axis(mut self) -> Self {
        self.clamp_axis = true;
        self
    }

    /// Like `with_clamp_axis` but only for the y-axis.  Set automatically by
    /// `auto_from_plots` for normalized histograms; can also be used manually.
    pub fn with_clamp_y_axis(mut self) -> Self {
        self.clamp_y_axis = true;
        self
    }

    /// Auto-compute y2_range from secondary plots, also expanding x_range to cover them.
    pub fn with_y2_auto(mut self, secondary: &[Plot]) -> Self {
        let mut x_min = self.x_range.0;
        let mut x_max = self.x_range.1;
        // Raw (unpadded) x extent, unioned across primary + secondary. `resolve_axis_range`
        // compares this against the padded `x_range` to decide whether to cap the axis-range
        // margin (see `auto_nice_range_capped`); `data_x_range` was set from primary alone by
        // `auto_from_plots`, so without this a secondary series extending further than primary
        // gets the capping decision made from primary's raw extent — potentially rounding the
        // x-axis max down below secondary's actual data.
        let (mut raw_x_min, mut raw_x_max) = self.data_x_range.unwrap_or((x_min, x_max));
        let mut y2_min = f64::INFINITY;
        let mut y2_max = f64::NEG_INFINITY;
        let mut secondary_labels: Vec<String> = Vec::new();
        for plot in secondary {
            if let Some(((xlo, xhi), (ylo, yhi))) = plot.bounds() {
                x_min = x_min.min(xlo);
                x_max = x_max.max(xhi);
                raw_x_min = raw_x_min.min(xlo);
                raw_x_max = raw_x_max.max(xhi);
                y2_min = y2_min.min(ylo);
                y2_max = y2_max.max(yhi);
            }
            // Collect legend label lengths so legend_width covers secondary labels too.
            #[allow(clippy::collapsible_match)]
            match plot {
                Plot::Scatter(p) => {
                    if let Some(l) = &p.legend_label {
                        secondary_labels.push(l.to_string());
                    }
                }
                Plot::Line(p) => {
                    if let Some(l) = &p.legend_label {
                        secondary_labels.push(l.to_string());
                    }
                }
                Plot::Series(p) => {
                    if let Some(l) = &p.legend_label {
                        secondary_labels.push(l.to_string());
                    }
                }
                Plot::Band(p) => {
                    if let Some(l) = &p.legend_label {
                        secondary_labels.push(l.to_string());
                    }
                }
                Plot::Histogram(p) => {
                    if let Some(l) = &p.legend_label {
                        secondary_labels.push(l.to_string());
                    }
                }
                Plot::Box(p) => {
                    if let Some(l) = &p.legend_label {
                        secondary_labels.push(l.to_string());
                    }
                }
                Plot::Violin(p) => {
                    if let Some(l) = &p.legend_label {
                        secondary_labels.push(l.to_string());
                    }
                }
                Plot::Strip(p) => {
                    if p.legend_label.is_some() {
                        if p.group_colors.is_some() {
                            for g in &p.groups {
                                secondary_labels.push(g.label.clone());
                            }
                        } else if let Some(l) = &p.legend_label {
                            secondary_labels.push(l.to_string());
                        }
                    }
                }
                Plot::Waterfall(p) => {
                    if let Some(l) = &p.legend_label {
                        secondary_labels.push(l.to_string());
                    }
                }
                Plot::Candlestick(p) => {
                    if let Some(l) = &p.legend_label {
                        secondary_labels.push(l.to_string());
                    }
                }
                Plot::StackedArea(p) => {
                    for l in p.labels.iter().flatten() {
                        secondary_labels.push(l.to_string());
                    }
                }
                Plot::Streamgraph(p) => {
                    for l in p.labels.iter().flatten() {
                        secondary_labels.push(l.to_string());
                    }
                }
                Plot::Bar(p) => {
                    if let Some(ll) = &p.legend_label {
                        for l in ll {
                            secondary_labels.push(l.to_string());
                        }
                    }
                }
                _ => {}
            }
        }
        let fonts = self.fonts();
        let label_size = self.label_size as f64;
        let max_secondary_label_w = fonts.widest_text_width(
            secondary_labels.iter().map(String::as_str),
            label_size,
            FontStyle::Regular,
        );
        if max_secondary_label_w > 0.0 {
            let needed = max_secondary_label_w + 35.0;
            // Preserve the original visibility trigger (only show when the secondary
            // labels actually need more room than already reserved).
            if needed > self.legend_width {
                self.show_legend = true;
            }
            self.legend_needs
                .extend(secondary_labels.into_iter().map(|text| WidthNeed::Text {
                    text,
                    size: label_size,
                    style: FontStyle::Regular,
                    bonus_chars: 0,
                    pad: 35.0,
                }));
            self.refresh_legend_width();
        }
        self.x_range = (x_min, x_max);
        self.data_x_range = Some((raw_x_min, raw_x_max));
        let raw = (y2_min, y2_max);
        self.data_y2_range = Some(raw);
        if y2_max > y2_min {
            let y2_span = y2_max - y2_min;
            y2_max += y2_span * 0.01;
            if y2_min >= 0.0 {
                y2_min = 0.0;
            } else {
                y2_min -= y2_span * 0.01;
            }
        }
        self.y2_range = Some((y2_min, y2_max));
        self
    }

    /// The terminal height in rows, for layout that targets the terminal
    /// backend. Capped at [`MAX_TERM_ROWS`](crate::backend::terminal::MAX_TERM_ROWS),
    /// the most rows that backend draws.
    pub fn with_term_rows(mut self, rows: u32) -> Self {
        self.term_rows = Some(rows.min(crate::backend::terminal::MAX_TERM_ROWS as u32));
        self
    }

    /// Force the left/right margins to exact pixel values (bypassing auto-computation).
    /// Used by `TrackStack` to pixel-align stacked panels' x-axes. See `force_margin_left`.
    pub fn with_force_margins(mut self, left: f64, right: f64) -> Self {
        self.force_margin_left = Some(left);
        self.force_margin_right = Some(right);
        self
    }

    /// Force the top/bottom margins to exact pixel values (bypassing auto-computation).
    /// The vertical mirror of `with_force_margins`, used by row-aligned composites to
    /// pin an embedded plot's row band. See `force_margin_top`.
    pub fn with_force_margins_y(mut self, top: f64, bottom: f64) -> Self {
        self.force_margin_top = Some(top);
        self.force_margin_bottom = Some(bottom);
        self
    }

    pub fn with_x_axis_min(mut self, v: f64) -> Self {
        self.x_axis_min = Some(v);
        self
    }
    pub fn with_x_axis_max(mut self, v: f64) -> Self {
        self.x_axis_max = Some(v);
        self
    }
    pub fn with_y_axis_min(mut self, v: f64) -> Self {
        self.y_axis_min = Some(v);
        self
    }
    pub fn with_y_axis_max(mut self, v: f64) -> Self {
        self.y_axis_max = Some(v);
        self
    }

    /// Unconditionally override the secondary (twin-Y) y-axis lower bound
    /// after auto-ranging — the y2 counterpart to `with_y_axis_min`. Prefer
    /// this over `with_y2_range` when the requested bound is far from the
    /// secondary plots' own data range: `with_y2_range` still gets nice-
    /// rounded and capped near the data (the same path the auto-computed
    /// range takes), so a far-off request there can end up largely ignored.
    pub fn with_y2_axis_min(mut self, v: f64) -> Self {
        self.y2_axis_min = Some(v);
        self
    }
    /// Unconditionally override the secondary (twin-Y) y-axis upper bound
    /// after auto-ranging. See `with_y2_axis_min`.
    pub fn with_y2_axis_max(mut self, v: f64) -> Self {
        self.y2_axis_max = Some(v);
        self
    }
    pub fn with_x_tick_step(mut self, s: f64) -> Self {
        self.x_tick_step = Some(s);
        self
    }
    pub fn with_y_tick_step(mut self, s: f64) -> Self {
        self.y_tick_step = Some(s);
        self
    }
    /// Put the x-axis major ticks exactly at `values` (like matplotlib's
    /// `set_xticks`), instead of choosing them automatically. Values outside the
    /// axis range (or not positive, on a log axis) are skipped. Takes precedence
    /// over [`Layout::with_x_tick_step`].
    ///
    /// Useful where the usual ticks don't suit the data, for example an audio
    /// spectrum on a log axis labelled 20, 50, 100, 200, ... 20000 (a log axis
    /// past three decades otherwise ticks at powers of ten only). Pair it with
    /// a [`TickFormat::Custom`] to write `"1k"` for 1000.
    pub fn with_x_tick_values(mut self, values: impl IntoIterator<Item = f64>) -> Self {
        self.x_tick_values = Some(values.into_iter().collect());
        self
    }
    /// Put the y-axis major ticks exactly at `values`. See
    /// [`Layout::with_x_tick_values`].
    pub fn with_y_tick_values(mut self, values: impl IntoIterator<Item = f64>) -> Self {
        self.y_tick_values = Some(values.into_iter().collect());
        self
    }
    /// Minor ticks on both axes: `n` sub-intervals between major ticks (5 draws
    /// 4 minor marks per gap). An axis given its own count with
    /// [`Layout::with_x_minor_ticks`] / [`Layout::with_y_minor_ticks`] uses that.
    /// An axis that would get more than 100,000 minor ticks gets none, the same
    /// limit as for major ticks.
    pub fn with_minor_ticks(mut self, n: u32) -> Self {
        self.minor_ticks = Some(n);
        self
    }
    /// Minor ticks on the x-axis only (`n` sub-intervals between major ticks).
    /// With [`Layout::with_show_minor_grid`], only this axis gets minor grid lines.
    pub fn with_x_minor_ticks(mut self, n: u32) -> Self {
        self.x_minor_ticks = Some(n);
        self
    }
    /// Minor ticks on the y-axis only (`n` sub-intervals between major ticks).
    /// With [`Layout::with_show_minor_grid`], only this axis gets minor grid lines.
    pub fn with_y_minor_ticks(mut self, n: u32) -> Self {
        self.y_minor_ticks = Some(n);
        self
    }
    /// Keep x-axis minor ticks on whole numbers, for axes of discrete positions
    /// such as nucleotides. The requested sub-interval count is changed to the
    /// nearest count that divides the major step into whole numbers: a step of 5
    /// gets a minor tick at every position, a step of 10 gets one every 2 (5
    /// sub-intervals), a step of 50 one every 10. A major step under 2, or one
    /// that isn't a whole number, gets no minor ticks. Ignored on log and date
    /// axes. [`Layout::auto_from_plots`] turns this on for brick plots.
    pub fn with_x_integer_minor_ticks(mut self, v: bool) -> Self {
        self.x_integer_minor_ticks = v;
        self
    }
    pub fn with_show_minor_grid(mut self, v: bool) -> Self {
        self.show_minor_grid = v;
        self
    }

    /// Convenience: auto-range both axes from separate plot lists.
    pub fn auto_from_twin_y_plots(primary: &[Plot], secondary: &[Plot]) -> Self {
        Layout::auto_from_plots(primary).with_y2_auto(secondary)
    }
}

/// `#[non_exhaustive]` because this struct gains a field nearly every time a
/// layout knob is added (`risk_table_extra`, `legend_bottom_extra`,
/// `x_label_math_extra`, ...), and each addition would otherwise be a
/// semver-breaking change for any downstream crate building it by struct
/// literal. Construct it with [`ComputedLayout::from_layout`]; reading and
/// mutating the public fields is unaffected.
#[derive(Clone)]
#[non_exhaustive]
pub struct ComputedLayout {
    pub width: f64,
    pub height: f64,
    pub margin_top: f64,
    pub margin_bottom: f64,
    pub margin_left: f64,
    pub margin_right: f64,

    pub x_range: (f64, f64),
    pub y_range: (f64, f64),
    pub x_ticks: usize,
    pub y_ticks: usize,
    pub legend_position: LegendPosition,
    pub stats_position: LegendPosition,
    pub legend_width: f64,
    /// Optional explicit legend height override from `Layout::with_legend_height`.
    pub legend_height_override: Option<f64>,
    /// Stacking level of each `Layout::brackets` entry (same order); `None`
    /// for brackets pinned with an explicit position or with an anchor that
    /// did not resolve.
    pub bracket_levels: Vec<Option<usize>>,
    /// Resolved `(lo, hi)` span of each bracket on its category axis, in data
    /// units; `None` when an anchor did not resolve (nothing is drawn).
    pub bracket_spans: Vec<Option<(f64, f64)>>,
    /// Effective orientation of each bracket: `true` when its categories run
    /// along y (inferred from the layout, or forced by `with_horizontal`).
    pub bracket_horizontal: Vec<bool>,
    /// Height of one terminal row in scene pixels when rendering to the
    /// terminal (`Layout::term_rows`), so bracket labels can clear the bar by
    /// a whole row; `None` for pixel backends.
    pub bracket_cell_h: Option<f64>,
    /// Auto-stack geometry for horizontal brackets (value axis = x).
    pub bracket_stack_x: BracketStack,
    /// Auto-stack geometry for vertical brackets (value axis = y).
    pub bracket_stack_y: BracketStack,
    /// An explicit axis max leaves too little room for the auto-stacked
    /// brackets, even at the tightest pitch; the top ones run off the plot.
    pub bracket_overflow: bool,
    /// Validated x-axis break (`None` when absent or not applicable).
    pub x_break: Option<AxisBreak>,
    /// Validated y-axis break (`None` when absent or not applicable).
    pub y_break: Option<AxisBreak>,
    /// Pixel geometry of the x break, set by `recompute_transforms`.
    pub x_break_px: Option<BreakPx>,
    /// Pixel geometry of the y break, set by `recompute_transforms`.
    pub y_break_px: Option<BreakPx>,
    /// Pixel width of the widest y-axis tick label, computed from actual tick strings.
    /// Used in `axis.rs` to position the Y axis label flush with the tick labels.
    pub y_tick_label_px: f64,
    pub log_x: bool,
    pub log_y: bool,
    pub font_family: Option<String>,
    /// Font family for axis tick labels. `None` inherits `font_family`.
    pub tick_font_family: Option<String>,
    /// Font family for code spans. `None` means DejaVu Sans Mono.
    pub mono_font_family: Option<String>,
    /// The faces all text is measured with, resolved once from the font families.
    pub(crate) fonts: FontSet,
    pub title_size: u32,
    /// Scaled, rounded subtitle font size in px (explicit override or `0.7 × title_size`).
    pub subtitle_size: u32,
    pub label_size: u32,
    pub tick_size: u32,
    pub body_size: u32,
    pub theme: Theme,
    pub x_tick_format: TickFormat,
    pub y_tick_format: TickFormat,
    pub colorbar_tick_format: TickFormat,
    pub y2_range: Option<(f64, f64)>,
    pub log_y2: bool,
    pub y2_tick_format: TickFormat,
    /// Pixel width consumed by the y2 axis (ticks + labels). 0.0 when no y2 axis.
    pub y2_axis_width: f64,
    pub x2_range: Option<(f64, f64)>,
    pub log_x2: bool,
    pub x2_tick_format: TickFormat,
    /// Pixel height consumed by the x2 axis (ticks + labels), drawn on top.
    /// 0.0 when no x2 axis.
    pub x2_axis_height: f64,
    /// Rotation angle for x-axis tick labels (degrees, typically -45.0). None = no rotation.
    pub x_tick_rotate: Option<f64>,
    /// Strategy for handling overlapping x-axis tick labels.
    pub x_label_overlap: AxisLabelOverlap,
    /// Pixel spacing between legend entries, quantised to a whole terminal-row
    /// multiple when `term_rows` is set.  Always >= 18.0 (the SVG default).
    pub legend_line_height: f64,
    /// Width of one column of a flat legend. Equals `legend_width` unless the
    /// legend reflows into columns, when `legend_width` spans all of them.
    pub legend_col_width: f64,
    /// Text lines one column of a flat legend may hold (after the title) before
    /// the entries reflow into another column. Decided in `from_layout` so the
    /// renderer and the reserved margin agree. `usize::MAX` when there is no legend.
    pub legend_line_budget: usize,
    /// Explicit major tick step for the x-axis (None = auto).
    pub x_tick_step: Option<f64>,
    /// Explicit major tick step for the y-axis (None = auto).
    pub y_tick_step: Option<f64>,
    /// Explicit major tick positions for the x-axis (None = auto).
    pub x_tick_values: Option<Vec<f64>>,
    /// Explicit major tick positions for the y-axis (None = auto).
    pub y_tick_values: Option<Vec<f64>>,
    /// Sub-intervals between major ticks for minor tick marks (both axes).
    pub minor_ticks: Option<u32>,
    /// Minor tick sub-intervals on the x-axis: `Layout::x_minor_ticks`, else
    /// `minor_ticks`.
    pub x_minor_ticks: Option<u32>,
    /// Minor tick sub-intervals on the y-axis: `Layout::y_minor_ticks`, else
    /// `minor_ticks`.
    pub y_minor_ticks: Option<u32>,
    /// Draw faint gridlines at minor tick positions.
    pub show_minor_grid: bool,
    /// Common bin width when all histograms share the same bin size.
    /// When set, x-axis ticks are generated to fall exactly on bin edges.
    pub x_bin_width: Option<f64>,
    /// Angular position (degrees) at which r-axis labels are drawn on polar plots.
    /// `None` means auto (midpoint between 0° spoke and first clockwise spoke).
    pub polar_r_label_angle: Option<f64>,
    /// Scaled pixel constants for rendering, derived from `layout.scale`.
    /// Avoids threading the scale factor through every render function.
    pub tick_mark_major: f64, // 5.0 * scale (or layout.tick_length * scale)
    pub tick_mark_minor: f64,         // 3.0 * scale (60% of major)
    pub tick_label_margin: f64,       // 8.0 * scale — gap from axis line to tick label text
    pub axis_stroke_width: f64,       // 1.0 * scale — base stroke width (annotations, plot shapes)
    pub axis_line_width: f64, // axis border lines (overridable via Layout::with_axis_line_width)
    pub tick_stroke_width: f64, // tick mark strokes (overridable via Layout::with_tick_width)
    pub grid_stroke_width: f64, // grid line strokes (overridable via Layout::with_grid_line_width)
    pub legend_padding: f64,  // 10.0 * scale — legend box internal padding
    pub legend_inset: f64,    // 8.0 * scale — Inside legend inset from plot edge
    pub legend_swatch_size: f64, // 12.0 * scale — Rect/Line swatch length and height
    pub legend_swatch_x: f64, // 5.0 * scale — swatch left inset within legend box
    pub legend_text_x: f64,   // 25.0 * scale — label text left inset within legend box
    pub legend_swatch_r: f64, // 5.0 * scale — Circle swatch radius
    pub legend_swatch_half: f64, // 8.0 * scale — CircleSize cap radius
    pub annotation_arrow_len: f64, // 8.0 * scale — annotation arrowhead length
    pub annotation_arrow_half_w: f64, // 4.0 * scale — annotation arrowhead half-width
    pub colorbar_bar_width: f64, // 20.0 * scale — colorbar bar rect width
    /// Colorbar bar position from the canvas right edge; sized to fit the widest tick label.
    pub colorbar_x_inset: f64,

    // Pre-computed linear transform coefficients for map_x / map_y.
    // map_x(x) = x_offset + x * x_scale  (linear)
    // map_x(x) = x_offset + log10(x) * x_scale  (log)
    x_scale: f64,
    x_offset: f64,
    y_scale: f64,
    y_offset: f64,
    /// Mirror of `Layout::interactive` — propagated so renderers can access it.
    pub interactive: bool,
    /// Mirror of `Layout::equal_aspect` — read by `recompute_transforms`.
    pub equal_aspect: bool,
    /// Override x-axis label position (x_centre, y) used by DicePlot to place
    /// the label relative to the actual grid rather than the canvas margin.
    pub dice_x_label_pos: Option<(f64, f64)>,
    /// Override y-axis label position (x, y_centre, rotated) for DicePlot.
    pub dice_y_label_pos: Option<(f64, f64)>,
    /// Y position for the plot title, computed from the pre-notation base margin so that
    /// BrickPlot notation tiers don't push the title into the middle of the annotation zone.
    pub title_y: f64,
    /// Propagated from `Layout::title_wrap`.
    pub title_wrap: Option<usize>,
    /// Number of wrapped title lines, computed once in `from_layout` so the
    /// subtitle-positioning logic in `axis.rs` reuses it instead of re-wrapping
    /// the title a second time (keeping reservation and rendering in lockstep).
    pub title_lines: usize,
    /// Propagated from `Layout::subtitle_wrap`.
    pub subtitle_wrap: Option<usize>,
    /// Propagated from `Layout::x_label_wrap`.
    pub x_label_wrap: Option<usize>,
    /// Propagated from `Layout::y_label_wrap`.
    pub y_label_wrap: Option<usize>,
    /// Propagated from `Layout::y2_label_wrap`.
    pub y2_label_wrap: Option<usize>,
    /// Propagated from `Layout::x2_label_wrap`.
    pub x2_label_wrap: Option<usize>,
    /// Propagated from `Layout::legend_wrap`.
    pub legend_wrap: Option<usize>,
    /// Extra pixels added to `margin_bottom` for an OutsideBottom legend.
    /// The x-axis label must be offset upward by this amount so it stays
    /// above the legend rather than landing inside it.
    pub legend_bottom_extra: f64,
    /// Pixels reserved at the bottom for a survival "number at risk" table (0 = none).
    pub risk_table_extra: f64,
    /// Pixels reserved between the x tick labels and the x-axis title for plot-drawn
    /// annotation rows (`Layout::below_ticks_rows`; the sequence-logo consensus row).
    /// 0 = none.
    pub below_ticks_extra: f64,
    /// Pixels the x-axis label's baseline must be lifted so a typeset math
    /// fragment's descent clears the canvas bottom (0 = none).
    ///
    /// The bottom margin reserves one nominal text line (`label_size`) for the
    /// x-axis title and pins its baseline `label_size * 0.5` above the canvas
    /// edge, which suits an ordinary descender. A typst-tier fragment for
    /// something like `$\frac{-b \pm \sqrt{b^2-4ac}}{2a}$` descends much
    /// further: the denominator falls off the canvas. `from_layout` measures
    /// the fragment and records how far past that half-line the descent
    /// reaches; `axis.rs` subtracts it from the label's `y`, and the same
    /// measurement widens `margin_bottom` so the plot area yields the space
    /// rather than the label overprinting the tick labels above it.
    ///
    /// Always 0 without the `typst-math` feature, where `$...$` lowers to
    /// single-line inline Unicode that the nominal reservation already fits.
    pub x_label_math_extra: f64,
    /// Number of columns for `OutsideBottomColumns` legend layout; 0 for all other positions.
    pub legend_col_count: usize,
    /// Entry limit carried through from `Layout::legend_entry_limit`; 0 means unlimited.
    pub legend_entry_limit: usize,
    /// Propagated from `Layout::bw_mode`.
    pub bw_mode: bool,
    /// Resolved from `Layout::label_background`, defaulting to `Layout::bw_mode`
    /// when unset.
    pub label_background: bool,
}

/// Geometry of the auto-stacked significance brackets on one value axis.
///
/// `base` is the data value the stack starts from (the top of the data);
/// level `k` sits `pitch_px * (k + 0.5)` pixels beyond it. The pitch is kept
/// in pixels rather than data units so the levels stay evenly spaced on any
/// axis: linear, log, or broken, where a data-space step would change size
/// across the gap.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BracketStack {
    pub base: f64,
    pub pitch_px: f64,
}

impl BracketStack {
    /// Pixel offset of stacking level `level` beyond `base`.
    pub fn offset_px(&self, level: usize) -> f64 {
        self.pitch_px * (level as f64 + 0.5)
    }
}

/// Where a bracket anchor lands on its category axis, in data units.
/// Categories sit at `i + 1`; an unknown label, or an index past the last
/// category, resolves to `None`.
pub fn resolve_bracket_anchor(
    anchor: &BracketAnchor,
    categories: Option<&[String]>,
) -> Option<f64> {
    match anchor {
        BracketAnchor::Index(i) => {
            if categories.is_some_and(|c| *i >= c.len()) {
                None
            } else {
                Some(*i as f64 + 1.0)
            }
        }
        BracketAnchor::Value(v) => Some(*v),
        BracketAnchor::Label(l) => categories?
            .iter()
            .position(|c| c == l)
            .map(|i| i as f64 + 1.0),
    }
}

/// Everything `from_layout` resolves about the layout's brackets.
struct ResolvedBrackets {
    levels: Vec<Option<usize>>,
    spans: Vec<Option<(f64, f64)>>,
    horizontal: Vec<bool>,
    stack_x: BracketStack,
    stack_y: BracketStack,
    x_max: f64,
    y_max: f64,
    /// A pinned axis max left too little room for the stack.
    overflow: bool,
}

/// Re-round the auto-ranged ends of a broken axis with each segment's own
/// tick step (the same step `break_ticks` in `axis.rs` uses for that
/// segment), so a short segment is not padded out by the coarse step of the
/// whole axis. `padded` is the layout's padded data range; `auto` says which
/// ends may move. An end only ever moves inward, and never across the gap.
fn refine_broken_range(
    resolved: (f64, f64),
    padded: (f64, f64),
    brk: Option<AxisBreak>,
    ticks: usize,
    auto: (bool, bool),
) -> (f64, f64) {
    let Some(b) = brk else {
        return resolved;
    };
    let (mut lo, mut hi) = resolved;
    let before = b.share_before(resolved);
    let budget = |frac: f64| ((ticks as f64 * frac).round() as usize).max(2);
    if auto.0 && padded.0 < b.lo {
        let step = render_utils::compute_tick_step(padded.0, b.lo, budget(before));
        let v = (padded.0 / step).floor() * step;
        if step > 0.0 && v.is_finite() && v > lo && v < b.lo {
            lo = v;
        }
    }
    if auto.1 && padded.1 > b.hi {
        let step = render_utils::compute_tick_step(b.hi, padded.1, budget(1.0 - before));
        let v = (padded.1 / step).ceil() * step;
        if step > 0.0 && v.is_finite() && v < hi && v > b.hi {
            hi = v;
        }
    }
    (lo, hi)
}

/// Pixel distance from the start of an axis spanning `(lo, max)` to `v`, for
/// a `plot_px`-long axis that is linear, log10, or broken by `brk`. Mirrors
/// `ComputedLayout::recompute_transforms`.
fn axis_px(v: f64, lo: f64, max: f64, log: bool, brk: Option<AxisBreak>, plot_px: f64) -> f64 {
    if log {
        let (l, h) = (lo.max(1e-10).log10(), max.max(1e-10).log10());
        return (v.max(1e-10).log10() - l) / (h - l).max(f64::EPSILON) * plot_px;
    }
    if let Some(b) = brk {
        let gap_px = b.gap * plot_px;
        let avail = (plot_px - gap_px).max(0.0);
        let px_before = avail * b.share_before((lo, max));
        return if v <= b.lo {
            (v - lo) * px_before / (b.lo - lo).max(f64::EPSILON)
        } else if v >= b.hi {
            px_before + gap_px + (v - b.hi) * (avail - px_before) / (max - b.hi).max(f64::EPSILON)
        } else {
            px_before + gap_px * (v - b.lo) / (b.hi - b.lo)
        };
    }
    (v - lo) / (max - lo).max(f64::EPSILON) * plot_px
}

/// Stack geometry for one value axis, and the axis max after making room.
///
/// `plot_px` is the axis length in pixels, `pitch_px` the level pitch and
/// `head_px` the room the top label needs beyond the top bar; `n_levels` is
/// the number of occupied levels (`None` when nothing auto-stacks here). The
/// base is the data maximum the plot reports, so the first bracket clears
/// every box, bar and whisker.
///
/// The stack needs `H = pitch * (n - 0.5) + head` pixels above the base. The
/// axis grows to the smallest max that leaves that much room (never more
/// than 90% of the axis, so the data is not squashed into nothing). Growing
/// an axis shrinks its pixels per data unit, so the room is measured on the
/// final mapping, including the piecewise scale of an axis break. When the
/// max is `pinned` by an explicit override it is left alone and the pitch
/// shrinks to fit the room there is, down to `min_pitch_px`; a stack that
/// still does not fit is reported in the returned flag.
#[allow(clippy::too_many_arguments)]
fn stack_axis(
    data_range: Option<(f64, f64)>,
    range: (f64, f64),
    log: bool,
    brk: Option<AxisBreak>,
    pinned: bool,
    n_levels: Option<usize>,
    plot_px: f64,
    pitch_px: f64,
    min_pitch_px: f64,
    head_px: f64,
) -> (BracketStack, f64, bool) {
    let (lo, hi) = range;
    let base = data_range.map(|r| r.1).unwrap_or(hi).min(hi);
    let plot_px = plot_px.max(1.0);
    let room = |max: f64| plot_px - axis_px(base, lo, max, log, brk, plot_px);
    let stack = |n: usize, pitch: f64| pitch * (n as f64 - 0.5) + head_px;

    let Some(n) = n_levels else {
        return (BracketStack { base, pitch_px }, hi, false);
    };
    if pinned {
        // Squeeze the levels into the room under the pinned max.
        let fit = (room(hi) - head_px) / (n as f64 - 0.5);
        let pitch = pitch_px.min(fit).max(min_pitch_px);
        let overflow = stack(n, pitch) > room(hi) + 0.5;
        return (
            BracketStack {
                base,
                pitch_px: pitch,
            },
            hi,
            overflow,
        );
    }
    let need = stack(n, pitch_px).min(plot_px * 0.9);
    if room(hi) >= need {
        return (BracketStack { base, pitch_px }, hi, false);
    }
    // Room grows monotonically with the max: bisect for the smallest max
    // that fits, within a bound that keeps a pathological stack finite.
    let span = if log {
        (hi / lo.max(1e-10)).max(10.0)
    } else {
        (hi - lo).max(f64::EPSILON)
    };
    // The seed is capped so a very wide range (about 28 decades on a log axis)
    // can't overflow it to infinity.
    let mut top = if log {
        (hi * span.powi(10)).min(f64::MAX)
    } else {
        (hi + span * 100.0).min(MAX_LINEAR_AXIS_END)
    };
    let need = need.min(room(top));
    let mut bottom = hi;
    for _ in 0..80 {
        // The geometric mean is taken as sqrt * sqrt because the product
        // overflows when `top` is near f64::MAX.
        let mid = if log {
            bottom.sqrt() * top.sqrt()
        } else {
            (bottom + top) / 2.0
        };
        if room(mid) >= need {
            top = mid;
        } else {
            bottom = mid;
        }
    }
    (BracketStack { base, pitch_px }, top, false)
}

/// The largest magnitude a linear axis end can have: half of `f64::MAX`, so the
/// span `hi - lo` of any range made of two such ends is still finite.
pub(crate) const MAX_LINEAR_AXIS_END: f64 = f64::MAX / 2.0;

/// Largest pixel coordinate, either side of zero, that the `map_*` functions
/// return. A value far outside the axis range (an arrow tip a million plot
/// widths away, or data near `f64::MAX` past a clamped axis end) would
/// otherwise map to an infinite coordinate, and lines or paths through it come
/// out as `inf` and `NaN`. 1e9 is far off any canvas and still fits in an
/// `i32`, which some rasterisers convert to. A line to a clamped point keeps
/// its start, but its direction can change when only one coordinate is
/// clamped; only points at least this far off the canvas are affected.
pub const MAX_PIXEL_COORD: f64 = 1e9;

#[inline(always)]
fn clamp_px(v: f64) -> f64 {
    v.clamp(-MAX_PIXEL_COORD, MAX_PIXEL_COORD)
}

/// Make a resolved axis range finite. Data, padding, nice rounding or bracket
/// growth near `f64::MAX`, or an infinite value passed through the library API,
/// can leave an end at infinity, and the tick, mapping and stacking code
/// downstream assumes finite ends. A log axis end is clamped to `±f64::MAX`
/// (only the ratio of the ends matters there), a linear one to
/// `±MAX_LINEAR_AXIS_END` so the span stays finite. A NaN end becomes the
/// default end of an empty axis (0 and 1, or 1 and 10 on a log axis). Data
/// beyond the clamped range is drawn outside the axis like any other value
/// past an explicit limit.
pub(crate) fn finite_axis_range((lo, hi): (f64, f64), log: bool) -> (f64, f64) {
    let (top, lo_nan, hi_nan) = if log {
        (f64::MAX, 1.0, 10.0)
    } else {
        (MAX_LINEAR_AXIS_END, 0.0, 1.0)
    };
    let fix = |v: f64, nan: f64| if v.is_nan() { nan } else { v.clamp(-top, top) };
    (fix(lo, lo_nan), fix(hi, hi_nan))
}

/// Resolve every bracket's orientation and span, assign stacking levels per
/// orientation, and grow whichever value axes need it. `plot_px` is the plot
/// area `(width, height)` in pixels, `body_px` the default label size, and
/// `cell_h` the height of one terminal row when rendering to the terminal.
#[allow(clippy::too_many_arguments)]
fn resolve_brackets(
    layout: &Layout,
    x: (f64, f64),
    y: (f64, f64),
    breaks: (Option<AxisBreak>, Option<AxisBreak>),
    plot_px: (f64, f64),
    body_px: f64,
    cell_h: Option<f64>,
    fonts: &FontSet,
) -> ResolvedBrackets {
    let n = layout.brackets.len();
    let mut out = ResolvedBrackets {
        levels: Vec::new(),
        spans: Vec::new(),
        horizontal: Vec::new(),
        stack_x: BracketStack::default(),
        stack_y: BracketStack::default(),
        x_max: x.1,
        y_max: y.1,
        overflow: false,
    };
    if n == 0 {
        return out;
    }
    // A plot whose categories sit on y (and not x) is horizontal; a bracket
    // can also force it.
    let inferred = layout.y_categories.is_some() && layout.x_categories.is_none();
    out.horizontal = layout
        .brackets
        .iter()
        .map(|b| b.horizontal || inferred)
        .collect();
    out.spans = layout
        .brackets
        .iter()
        .zip(&out.horizontal)
        .map(|(b, &h)| {
            let cats = if h {
                layout.y_categories.as_deref()
            } else {
                layout.x_categories.as_deref()
            };
            let a = resolve_bracket_anchor(&b.a, cats)?;
            let c = resolve_bracket_anchor(&b.b, cats)?;
            Some((a.min(c), a.max(c)))
        })
        .collect();

    // Only brackets without an explicit position take part in stacking.
    let stackable = |want_h: bool| -> Vec<Option<(f64, f64)>> {
        layout
            .brackets
            .iter()
            .zip(&out.horizontal)
            .zip(&out.spans)
            .map(|((b, &h), span)| {
                if h == want_h && b.position.is_none() {
                    *span
                } else {
                    None
                }
            })
            .collect()
    };
    let v_levels = stack_levels(&stackable(false));
    let h_levels = stack_levels(&stackable(true));
    let count = |levels: &[Option<usize>]| levels.iter().flatten().max().map(|m| m + 1);

    // Pitch and headroom follow the labels' pixel size, so a short canvas or
    // a large font never puts a label on the bar above it; 7% of the axis is
    // the floor so sparse stacks keep a readable gap.
    let font_px = |b: &SignificanceBracket| b.font_size.map(|f| f as f64).unwrap_or(body_px);
    let label_px = |want_h: bool, measure: &dyn Fn(&SignificanceBracket, f64) -> f64| {
        let mut pitch: f64 = 0.0;
        let mut head: f64 = 0.0;
        for (b, &h) in layout.brackets.iter().zip(&out.horizontal) {
            if h != want_h || b.position.is_some() {
                continue;
            }
            let f = font_px(b);
            let extent = measure(b, f);
            // A horizontal label runs sideways across the next level, so
            // that pitch must clear the whole label plus a gap on each side.
            pitch = pitch
                .max(f * 2.2)
                .max(if want_h { extent + f } else { 0.0 });
            head = head.max(extent + f * 0.5);
        }
        (pitch, head)
    };
    let text_w = |b: &SignificanceBracket, f: f64| {
        fonts.measure_text_width(
            &b.label(),
            f,
            crate::render::text_metrics::FontStyle::Regular,
        )
    };
    let text_h = |_b: &SignificanceBracket, f: f64| f * 1.1;

    let (mut pitch_v, mut head_v) = label_px(false, &text_h);
    let (mut pitch_h, mut head_h) = label_px(true, &text_w);
    // Terminal: a row is the smallest step a label can take. Keep a bar, its
    // label and a blank row per level, and one column beside a horizontal
    // bracket (a cell is about half as wide as it is tall).
    if let Some(ch) = cell_h {
        let cw = ch * 0.5;
        pitch_v = pitch_v.max(3.0 * ch);
        head_v = head_v.max(2.0 * ch);
        head_h += cw;
        pitch_h = pitch_h.max(head_h + cw);
    }

    // Under a pinned max the pitch may shrink, but never so far that a
    // label runs into the bar above it.
    let min_v = (pitch_v * 0.65).max(cell_h.map_or(0.0, |ch| 2.0 * ch));
    let min_h = head_h;
    let (stack_y, y_max, over_y) = stack_axis(
        layout.data_y_range,
        y,
        layout.log_y,
        breaks.1,
        layout.y_axis_max.is_some(),
        count(&v_levels),
        plot_px.1,
        (plot_px.1 * 0.07).max(pitch_v),
        min_v,
        head_v,
    );
    let (stack_x, x_max, over_x) = stack_axis(
        layout.data_x_range,
        x,
        layout.log_x,
        breaks.0,
        layout.x_axis_max.is_some(),
        count(&h_levels),
        plot_px.0,
        (plot_px.0 * 0.07).max(pitch_h),
        min_h,
        head_h,
    );
    out.overflow = over_x || over_y;
    out.levels = v_levels
        .iter()
        .zip(&h_levels)
        .map(|(v, h)| v.or(*h))
        .collect();
    out.stack_x = stack_x;
    out.stack_y = stack_y;
    out.x_max = x_max;
    out.y_max = y_max;
    out
}

/// Pixel geometry of an axis break: the data edges of the gap and where they
/// land on the canvas. Values inside the gap are interpolated across it so a
/// line through the break stays continuous (the cover hides that stretch).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BreakPx {
    pub lo: f64,
    pub hi: f64,
    pub lo_px: f64,
    pub hi_px: f64,
    /// Pixels per data unit after the break (the segment before it uses the
    /// layout's regular `x_scale` / `y_scale`).
    pub scale_after: f64,
}

/// Resolves one axis's final `(min, max)` from its padded `range`, its raw
/// `data_range` (used by the modes that need the unpadded extent), and the
/// axis-mode flags, in precedence order: log > categorical > clamp >
/// exact-bin-width > nice-rounded default.
///
/// Categorical axes are checked before `clamp`/`bin_width` because their
/// extent (exactly `[0.5, n+0.5]`) is already correct by construction and
/// must never be nice-rounded outward — even when `clamp_axis`/`clamp_y_axis`
/// happens to also be set (e.g. a normalized histogram sharing a panel with
/// a horizontal bar chart sets `clamp_y_axis`, which must not override the
/// bar chart's own categorical y-axis).
fn resolve_axis_range(
    range: (f64, f64),
    data_range: Option<(f64, f64)>,
    ticks: usize,
    log: bool,
    has_categories: bool,
    clamp: bool,
    exact_bin_width: bool,
) -> (f64, f64) {
    if log {
        let (lo, hi) = data_range.unwrap_or(range);
        render_utils::auto_nice_range_log(lo, hi)
    } else if has_categories {
        range
    } else if clamp {
        let (lo, hi) = data_range.unwrap_or(range);
        render_utils::auto_nice_range(lo, hi, ticks)
    } else if exact_bin_width {
        // Histogram: use the exact data range so ticks start and end on bin
        // boundaries rather than being rounded outward by auto_nice_range.
        data_range.unwrap_or(range)
    } else if let Some((raw_lo, raw_hi)) = data_range {
        render_utils::auto_nice_range_capped(range.0, range.1, raw_lo, raw_hi, ticks)
    } else {
        render_utils::auto_nice_range(range.0, range.1, ticks)
    }
}

/// How much taller a typeset math x-axis label is than the single nominal
/// text line the bottom margin reserves for it.
#[derive(Default)]
struct XLabelMathOvershoot {
    /// Extra pixels to add to `margin_bottom`, so the plot area (not the tick
    /// labels above) gives up the space the taller fragment needs.
    reserve: f64,
    /// Extra pixels to lift the label baseline, so the fragment's descent
    /// clears the canvas bottom.
    baseline_lift: f64,
}

/// Measure a math x-axis label against the space a plain one would occupy.
///
/// Returns zeroes for a label with no `$...$`, for a fragment Typst fails to
/// compile (the caller falls back to lookup-tier text, which fits the nominal
/// reservation), and for every build without the `typst-math` feature.
#[cfg_attr(not(feature = "typst-math"), allow(unused_variables))]
fn x_label_math_overshoot(
    x_label: &Option<String>,
    label_size: f64,
    fonts: &FontSet,
) -> XLabelMathOvershoot {
    #[cfg(feature = "typst-math")]
    {
        let Some(label) = x_label else {
            return XLabelMathOvershoot::default();
        };
        if !crate::render::math::contains_math(label) {
            return XLabelMathOvershoot::default();
        }
        // Measured at the size the backend will typeset it at, and memoized
        // there, so this costs one compile per distinct label per process.
        let Some(m) = crate::render::math::render_label_svg(label, label_size, None) else {
            return XLabelMathOvershoot::default();
        };
        // axis.rs pins the baseline `label_size * 0.5` above the canvas edge,
        // which leaves an ordinary label a gap of `label_size * 0.5 - descent`
        // between its lowest ink and the edge. Lifting the baseline by however
        // much the fragment out-descends a normal descender reproduces exactly
        // that gap for math, rather than merely scraping the edge.
        let text_descent = fonts.descent(label_size, FontStyle::Regular);
        let frag_descent = m.height_pt - m.baseline_offset_pt;
        XLabelMathOvershoot {
            reserve: (m.height_pt - label_size).max(0.0),
            baseline_lift: (frag_descent - text_descent).max(0.0),
        }
    }
    #[cfg(not(feature = "typst-math"))]
    {
        let _ = (x_label, label_size);
        XLabelMathOvershoot::default()
    }
}

impl ComputedLayout {
    pub fn from_layout(layout: &Layout) -> Self {
        let s = layout.scale.max(0.1);
        let title_size = layout.title_size as f64 * s;
        let label_size = layout.label_size as f64 * s;
        let tick_size = layout.tick_size as f64 * s;
        // Tick labels are reserved from the face they will render in: a
        // monospace tick family is far wider than sans for thin glyphs ('.',
        // '1', 'i'), so measuring it with sans metrics under-reserves and clips.
        // Resolved once; every measurement below and in the renderers uses it.
        let fonts = layout.fonts();
        let tick_style = FontStyle::Tick;
        let legend_width = layout.legend_width_with(&fonts);
        // Height of one legend row. A legend is a list, so it wants comfortable
        // leading (~1.5em — the long-standing look) rather than the tight single-
        // spaced line height, but it must scale with body_size (the old fixed 18px
        // overflowed once body_size was raised). Never below the swatch. Entries are
        // centred within the row (render_legend_entry), so the taller row keeps equal
        // padding above and below the content.
        let legend_row_h = (layout.body_size as f64 * s * 1.5).max(12.0 * s);
        // Compute tick mark length early — needed for margin_left and tick_label_margin.
        let tick_mark_major_px = layout.tick_length.map(|l| l * s).unwrap_or(5.0 * s);

        // Top: title height + padding, or small padding if no title.
        // Compute the base margin first (title + padding only), then add notation tiers on top.
        // title_y uses the base margin so that notation tiers don't push the title downward
        // into the middle of the per-block label zone.
        let title_lines =
            if let (Some(ref title), Some(max_chars)) = (&layout.title, layout.title_wrap) {
                render_utils::wrap_text(title, max_chars).len()
            } else if layout.title.is_some() {
                1
            } else {
                0
            };
        let base_margin_top = if title_lines > 0 {
            fonts.line_height(title_size, FontStyle::Regular) * title_lines as f64
                + label_size
                + 12.0 * s
        } else {
            10.0 * s
        };
        // Subtitle: a smaller, muted line below the title. Reserve its height on top of
        // the title block (without moving the title) so the plot starts below it. Must
        // match the rendering in `add_labels_and_title`.
        // Explicit override (scaled to the canvas) or the 0.7× default; rounded so the
        // reservation matches the size `add_labels_and_title` actually renders.
        let subtitle_size = match layout.subtitle_size {
            Some(px) => (px as f64 * s).round().max(1.0),
            None => (title_size * SUBTITLE_SIZE_RATIO).round().max(1.0),
        };
        let subtitle_lines = match &layout.subtitle {
            Some(sub) => render_utils::wrap_or_single(sub, layout.subtitle_wrap).len(),
            None => 0,
        };
        let subtitle_h =
            subtitle_lines as f64 * fonts.line_height(subtitle_size, FontStyle::Regular);
        let mut title_y = base_margin_top / 2.0;
        let mut margin_top = base_margin_top + subtitle_h;
        // BrickPlot per-block notation labels are drawn above the top row.
        if layout.brick_notation_tiers > 0 {
            let body = layout.body_size as f64 * s;
            margin_top += (layout.brick_notation_tiers as f64 + 0.5) * body * 1.1 + 4.0 * s;
        }
        // Bottom: tick_mark + gap(5) + tick_label + gap(5) + axis_label + padding(10)
        // When ticks are suppressed AND no rotation is requested (e.g. pure numeric axes),
        // keep only minimal space. When rotation IS set (e.g. Manhattan chromosome labels drawn
        // by the renderer itself), compute space for the rotated custom labels.
        let mut margin_bottom = if layout.suppress_x_ticks && layout.x_tick_rotate.is_none() {
            // Ticks are suppressed but the renderer may still draw its own labels just
            // below the plot (e.g. Manhattan chromosome names). The x-axis title is drawn
            // unconditionally when set (axis.rs), so reserve a line for it here too —
            // otherwise it overprints those labels. Wrapped title lines beyond the first
            // are added further down.
            let title_extra = if layout.x_label.is_some() {
                label_size + 6.0 * s
            } else {
                0.0
            };
            tick_size + 15.0 * s + title_extra
        } else if let Some(angle) = layout.x_tick_rotate {
            // Rotated labels extend below their anchor point by label_px * sin(|angle|).
            let label_px = match layout.x_categories.as_ref() {
                Some(cats) if !cats.is_empty() => {
                    fonts.widest_text_width(cats.iter().map(|s| s.as_str()), tick_size, tick_style)
                }
                // No categories: assume ~10 average characters.
                _ => 10.0 * fonts.mean_char_width(tick_size),
            };
            let angle_rad = angle.abs() * std::f64::consts::PI / 180.0;
            // Below the axis a rotated label extends by its length projected down
            // (label_px*sin) plus a constant part the drawing places below the tick:
            // the baseline anchor sits `tick_size` below the tick mark (axis.rs), and
            // the label's descender projects a further `descent*cos` down. (The ascent
            // projects UP toward the axis, so it needs no bottom room.) A flat
            // `tick_size` ignored the descender; `text_height*cos` dropped the anchor
            // and clipped at steep angles — this matches the draw at every angle.
            let perp = tick_size + fonts.descent(tick_size, tick_style) * angle_rad.cos();
            // The x-axis title (if present) is drawn below the rotated tick labels, so
            // reserve a line for it. The dominant `label_px * sin` term would otherwise
            // crowd it out: the `.max()` floor below includes `label_size`, but only wins
            // for short labels, leaving long-label plots with no room for the title (it
            // then overlaps the lowest tick label). Wrapped title lines beyond the first
            // are added separately further down.
            let title_extra = if layout.x_label.is_some() {
                label_size + 6.0 * s
            } else {
                0.0
            };
            let needed =
                label_px * angle_rad.sin() + perp + tick_mark_major_px + 10.0 * s + title_extra;
            needed.max(tick_size + label_size + tick_mark_major_px + 20.0 * s)
        } else {
            tick_size + label_size + tick_mark_major_px + 20.0 * s
        };
        // Stagger adds a second row of tick labels below the first.
        // Also applies when suppress_x_ticks is true (e.g. Manhattan, which
        // draws its own chromosome labels via add_manhattan_chr_labels).
        if matches!(layout.x_label_overlap, AxisLabelOverlap::Stagger) {
            // The second staggered row sits a full line height below the first (the
            // pitch used in axis.rs); reserve that, not a bare tick_size, so the
            // lower row's descenders clear the axis title.
            margin_bottom += fonts.line_height(tick_size, tick_style);
        }
        // Plot-drawn rows below the x tick labels (sequence-logo consensus row):
        // one tick-size line each, so the x-axis title moves down by that much.
        let below_ticks_extra =
            layout.below_ticks_rows as f64 * fonts.line_height(tick_size, tick_style);
        margin_bottom += below_ticks_extra;
        // Extra bottom margin for wrapped x-axis label.
        if let (Some(ref xlabel), Some(max_chars)) = (&layout.x_label, layout.x_label_wrap) {
            let x_label_lines = render_utils::wrap_text(xlabel, max_chars).len();
            if x_label_lines > 1 {
                margin_bottom +=
                    (x_label_lines - 1) as f64 * fonts.line_height(label_size, FontStyle::Regular);
            }
        }
        // Reserve space below the axis for a survival "number at risk" table: a title
        // row plus one row per group.
        let risk_table_extra = if let Some(rows) = layout.risk_table_rows {
            let rh = fonts.line_height(tick_size, tick_style);
            rh * (rows as f64 + 1.0) + 14.0 * s
        } else {
            0.0
        };
        margin_bottom += risk_table_extra;
        // A typeset math x-axis label has real vertical extent (stacked
        // fractions, radicals) rather than the single nominal line the margin
        // above reserves. Grow the margin by the overshoot and record how far
        // the baseline must lift so the descent clears the canvas bottom.
        let x_label_math_extra = x_label_math_overshoot(&layout.x_label, label_size, &fonts);
        margin_bottom += x_label_math_extra.reserve;
        let x_label_math_extra = x_label_math_extra.baseline_lift;
        // Left: axis label + y tick label text width + gaps.
        // Compute the actual maximum tick label pixel width from real tick strings so the
        // left margin is exactly as wide as needed and the Y axis label snugs up against
        // the tick labels rather than sitting at a fixed canvas-edge offset.
        //
        // Layout (left→right):  [3px edge] [Y-label] [5px gap] [tick labels] [8px gap] [axis]
        //   → margin_left = label_size + y_tick_label_px + 16
        let y_tick_label_px: f64 = if layout.suppress_y_ticks {
            0.0
        } else if let Some(ref cats) = layout.y_categories {
            fonts
                .widest_text_width(cats.iter().map(|s| s.as_str()), tick_size, tick_style)
                .max(tick_size * 2.0)
        } else if layout.log_y {
            let tick_vals = if let Some(ref values) = layout.y_tick_values {
                let auto = render_utils::auto_nice_range_log(
                    layout.y_range.0.max(1e-300),
                    layout.y_range.1.max(1e-300),
                );
                let y_lo = layout.y_axis_min.unwrap_or(auto.0);
                let y_hi = layout.y_axis_max.unwrap_or(auto.1);
                render_utils::explicit_ticks(values, (y_lo, y_hi), true)
            } else {
                render_utils::generate_ticks_log(
                    layout.y_range.0.max(1e-300),
                    layout.y_range.1.max(1e-300),
                )
            };
            let labels: Vec<String> = if matches!(layout.y_tick_format, TickFormat::Auto) {
                tick_vals
                    .iter()
                    .map(|&v| render_utils::format_log_tick(v))
                    .collect()
            } else {
                layout.y_tick_format.format_ticks(&tick_vals)
            };
            fonts
                .widest_text_width(labels.iter().map(|s| s.as_str()), tick_size, tick_style)
                .max(tick_size * 2.0)
        } else if let Some(ref dt) = layout.y_datetime {
            // Generate the actual datetime tick labels and measure the widest, so the
            // left margin fits long formats (e.g. "2026-01-15 12:00") rather than a flat
            // ~5 char-width guess that clipped them.
            let labels: Vec<String> = dt
                .generate_ticks(layout.y_range.0, layout.y_range.1)
                .iter()
                .map(|&v| dt.format_tick(v))
                .collect();
            fonts
                .widest_text_width(labels.iter().map(|s| s.as_str()), tick_size, tick_style)
                .max(tick_size * 2.0)
        } else {
            // Generate a preliminary set of tick values from the raw y_range (no auto-ranging
            // yet) and format them to find the widest label string.  Using layout.y_range
            // rather than the final auto-ranged range is fine here — the formatted width
            // changes very little after nice-rounding.
            let n = if layout.ticks > 0 { layout.ticks } else { 5 };
            let tick_vals = if let Some(ref values) = layout.y_tick_values {
                let y_lo = layout.y_axis_min.unwrap_or(layout.y_range.0);
                let y_hi = layout.y_axis_max.unwrap_or(layout.y_range.1);
                render_utils::explicit_ticks(values, (y_lo, y_hi), layout.log_y)
            } else if let Some(step) = layout.y_tick_step {
                render_utils::generate_ticks_with_step(layout.y_range.0, layout.y_range.1, step)
            } else {
                render_utils::generate_ticks(layout.y_range.0, layout.y_range.1, n)
            };
            let labels: Vec<String> = layout.y_tick_format.format_ticks(&tick_vals);
            fonts
                .widest_text_width(labels.iter().map(|s| s.as_str()), tick_size, tick_style)
                .max(tick_size * 2.0)
        };
        let y_label_lines =
            if let (Some(ref ylabel), Some(max_chars)) = (&layout.y_label, layout.y_label_wrap) {
                render_utils::wrap_text(ylabel, max_chars).len()
            } else {
                1
            };
        let mut margin_left = if layout.suppress_y_ticks {
            10.0 * s
        } else {
            // 16px = 3 edge + 5 label-to-ticklabels gap + 8 tick_label_margin base;
            // tick_mark_major_px is added separately so the margin grows with tick length.
            // Extra label_size per wrapped line beyond the first.
            fonts.line_height(label_size, FontStyle::Regular) * y_label_lines as f64
                + y_tick_label_px
                + 16.0 * s
                + tick_mark_major_px
        };
        // Estimate the overhang of the rightmost numeric x-tick label.
        // Tick labels are centred on their tick position (TextAnchor::Middle), so the
        // last tick (at x_max) extends half its pixel width to the right of the plot edge.
        // Without this, labels like "15000" or "100.5" clip against the SVG boundary.
        // Uses layout.x_range.1 / x_axis_max as a proxy — nice-rounding rarely changes
        // the label length, mirroring how y_tick_label_px uses layout.y_range before
        // auto-ranging (lines ~1174-1187 above).
        let x_last_tick_half_w: f64 = if layout.suppress_x_ticks
            || layout.x_categories.is_some()
            || layout.x_tick_rotate.is_some()
        {
            0.0 // handled elsewhere or not applicable
        } else if let Some(ref values) = layout.x_tick_values {
            let (auto_lo, auto_hi) = if layout.log_x {
                render_utils::auto_nice_range_log(
                    layout.x_range.0.max(1e-300),
                    layout.x_range.1.max(1e-300),
                )
            } else {
                layout.x_range
            };
            let x_lo = layout.x_axis_min.unwrap_or(auto_lo);
            let x_hi = layout.x_axis_max.unwrap_or(auto_hi);
            let ticks = render_utils::explicit_ticks(values, (x_lo, x_hi), layout.log_x);
            if let Some(&last) = ticks.last() {
                let label = if layout.log_x && matches!(layout.x_tick_format, TickFormat::Auto) {
                    render_utils::format_log_tick(last)
                } else {
                    layout
                        .x_tick_format
                        .format_ticks(&ticks)
                        .pop()
                        .unwrap_or_default()
                };
                fonts.measure_text_width(&label, tick_size, tick_style) * 0.5
            } else {
                0.0
            }
        } else if layout.log_x {
            // A log axis ends on a tick (the nice bound, or the one given) and
            // writes it with `format_log_tick` unless a format is set.
            let val = layout.x_axis_max.unwrap_or_else(|| {
                render_utils::auto_nice_range_log(
                    layout.x_range.0.max(1e-300),
                    layout.x_range.1.max(1e-300),
                )
                .1
            });
            let label = if matches!(layout.x_tick_format, TickFormat::Auto) {
                render_utils::format_log_tick(val)
            } else {
                layout.x_tick_format.format(val)
            };
            fonts.measure_text_width(&label, tick_size, tick_style) * 0.5
        } else {
            let val = layout.x_axis_max.unwrap_or(layout.x_range.1);
            let label = layout.x_tick_format.format(val);
            fonts.measure_text_width(&label, tick_size, tick_style) * 0.5
        };
        let mut margin_right = label_size.max(x_last_tick_half_w)
            + layout.horizon_right_annot_px
            + layout.gantt_right_annot_width(&fonts);

        // For rotated x-axis category labels the text extends horizontally from its anchor.
        // Negative angle → TextAnchor::End → extends left  → first label can clip left edge.
        // Positive angle → TextAnchor::Start → extends right → last label can clip right edge.
        if let Some(angle) = layout.x_tick_rotate {
            if !layout.suppress_x_ticks {
                if let Some(ref cats) = layout.x_categories {
                    let angle_rad = angle.abs() * std::f64::consts::PI / 180.0;
                    let cos_a = angle_rad.cos();
                    if angle < 0.0 {
                        if let Some(first) = cats.first() {
                            let needed =
                                fonts.measure_text_width(first, tick_size, tick_style) * cos_a;
                            if needed > margin_left {
                                margin_left = needed;
                            }
                        }
                    } else if let Some(last) = cats.last() {
                        let needed = fonts.measure_text_width(last, tick_size, tick_style) * cos_a;
                        if needed > margin_right {
                            margin_right = needed;
                        }
                    }
                }
            }
        }

        let y2_label_lines = if let (Some(ref y2label), Some(max_chars)) =
            (&layout.y2_label, layout.y2_label_wrap)
        {
            render_utils::wrap_text(y2label, max_chars).len()
        } else {
            1
        };
        let y2_axis_width =
            if let (Some((y2_min, y2_max)), false) = (layout.y2_range, layout.suppress_y2_ticks) {
                // Measure the actual secondary-axis tick labels rather than assuming a flat
                // ~3 char-widths, which clipped wide right-axis numbers.
                let y2_lo = layout.y2_axis_min.unwrap_or(y2_min);
                let y2_hi = layout.y2_axis_max.unwrap_or(y2_max);
                let labels: Vec<String> = if layout.log_y2 {
                    let tick_vals =
                        render_utils::generate_ticks_log(y2_lo.max(1e-300), y2_hi.max(1e-300));
                    if matches!(layout.y2_tick_format, TickFormat::Auto) {
                        tick_vals
                            .iter()
                            .map(|&v| render_utils::format_log_tick(v))
                            .collect()
                    } else {
                        layout.y2_tick_format.format_ticks(&tick_vals)
                    }
                } else {
                    let n = if layout.ticks > 0 { layout.ticks } else { 5 };
                    layout
                        .y2_tick_format
                        .format_ticks(&render_utils::generate_ticks(y2_lo, y2_hi, n))
                };
                let y2_tick_label_px = fonts
                    .widest_text_width(labels.iter().map(|s| s.as_str()), tick_size, tick_style)
                    .max(tick_size * 2.0);
                fonts.line_height(label_size, FontStyle::Regular) * y2_label_lines as f64
                    + y2_tick_label_px
                    + 15.0 * s
            } else {
                0.0
            };
        margin_right += y2_axis_width;

        let x2_label_lines = if let (Some(ref x2label), Some(max_chars)) =
            (&layout.x2_label, layout.x2_label_wrap)
        {
            render_utils::wrap_text(x2label, max_chars).len()
        } else {
            1
        };
        let x2_axis_height = if let (Some(_), false) = (layout.x2_range, layout.suppress_x2_ticks) {
            // Mirrors `y2_axis_width`'s shape, but for a horizontal axis: reserve
            // the tick label's line height instead of measuring label text width.
            fonts.line_height(label_size, FontStyle::Regular) * x2_label_lines as f64
                + fonts.line_height(tick_size, tick_style)
                + 15.0 * s
        } else {
            0.0
        };
        margin_top += x2_axis_height;

        // Effective legend width: capped when legend_wrap is set.
        let mut effective_legend_width = if let Some(max_chars) = layout.legend_wrap {
            let cap =
                max_chars as f64 * fonts.mean_char_width(layout.body_size as f64) * s + 41.0 * s;
            (legend_width * s).min(cap)
        } else {
            legend_width * s
        };

        // A flat legend with more lines than fit below the plot top reflows into
        // columns (`add_legend_with_offset`). Decide the per-column line budget and
        // the column count here, from the final entries, wrap setting, title and
        // canvas height, and hand both to the renderer, so the reserved margin and
        // the drawn legend can't disagree. One column = `effective_legend_width`
        // (already capped by `legend_wrap`); a reflowed legend reserves one per column.
        let legend_col_width = effective_legend_width;
        let mut legend_line_budget = usize::MAX;
        let mut legend_reflow_lines: Option<usize> = None;
        if layout.show_legend
            && layout.legend_groups.is_none()
            && !matches!(layout.legend_position, LegendPosition::OutsideBottomColumns)
        {
            let wrap_lines = |text: &str| -> usize {
                layout
                    .legend_wrap
                    .map_or(1, |mc| render_utils::wrap_text(text, mc).len())
            };
            let lines: Vec<usize> = match layout.legend_entries {
                Some(ref entries) => entries.iter().map(|e| wrap_lines(&e.label)).collect(),
                None if !layout.legend_auto_labels.is_empty() => layout
                    .legend_auto_labels
                    .iter()
                    .map(|l| wrap_lines(l))
                    .collect(),
                None => vec![1; layout.legend_entry_count],
            };
            let title_lines = layout.legend_title.as_deref().map_or(0, wrap_lines);
            let canvas_h_est = layout
                .height
                .unwrap_or(margin_top + layout.auto_plot_size.1.unwrap_or(450.0) + margin_bottom);
            let avail_h = (canvas_h_est - margin_top - 20.0 * s).max(legend_row_h);
            // At least 10 rows before reflowing, as with the old truncation cap.
            let budget_total = ((avail_h / legend_row_h).floor() as usize).max(10);
            legend_line_budget = budget_total.saturating_sub(title_lines).max(1);
            if layout.legend_columns > 0 && !lines.is_empty() {
                // An explicit column count: the smallest line budget that fits the
                // entries into at most that many columns (one line each when the
                // count covers every entry, so the legend is a single row).
                let want = layout.legend_columns.min(lines.len());
                let total = lines.iter().fold(0usize, |a, &l| a.saturating_add(l));
                let tallest = lines.iter().copied().max().unwrap_or(1);
                let lo = total.div_ceil(want).max(tallest);
                // Binary search: a larger budget never needs more columns, and `total`
                // lines always fit in one.
                legend_line_budget = render_utils::smallest_cap(lo, lo.max(total), |b| {
                    render_utils::legend_column_count(&lines, b) <= want
                })
                .unwrap_or(lo);
            }
            let cols = render_utils::legend_columns(&lines, legend_line_budget);
            if cols.len() > 1 {
                effective_legend_width =
                    effective_legend_width.max(legend_col_width * cols.len() as f64);
                let tallest = cols
                    .iter()
                    .map(|r| lines[r.clone()].iter().sum::<usize>())
                    .max()
                    .unwrap_or(0);
                legend_reflow_lines = Some(tallest + title_lines);
            }
        }

        let mut legend_bottom_extra = 0.0_f64;
        let mut legend_col_count: usize = 0;
        if layout.show_legend {
            // Estimate legend height for OutsideTop/Bottom margin adjustments.
            let legend_line_h = legend_row_h;
            let wrap_line_count = |text: &str| -> usize {
                if let Some(mc) = layout.legend_wrap {
                    render_utils::wrap_text(text, mc).len()
                } else {
                    1
                }
            };
            let legend_h_estimate = if let Some(n) = legend_reflow_lines {
                n as f64 * legend_line_h + 20.0 * s
            } else if let Some(ref groups) = layout.legend_groups {
                let n: usize = groups
                    .iter()
                    .map(|g| {
                        wrap_line_count(&g.title)
                            + g.entries
                                .iter()
                                .map(|e| wrap_line_count(&e.label))
                                .sum::<usize>()
                    })
                    .sum();
                n as f64 * legend_line_h + 20.0 * s
            } else if let Some(ref entries) = layout.legend_entries {
                let n: usize = entries.iter().map(|e| wrap_line_count(&e.label)).sum();
                n as f64 * legend_line_h + 20.0 * s
            } else {
                80.0 * s // conservative default for auto-collected entries
            };
            match layout.legend_position {
                LegendPosition::OutsideRightTop
                | LegendPosition::OutsideRightMiddle
                | LegendPosition::OutsideRightBottom => {
                    margin_right += effective_legend_width;
                }
                LegendPosition::OutsideLeftTop
                | LegendPosition::OutsideLeftMiddle
                | LegendPosition::OutsideLeftBottom => {
                    margin_left += effective_legend_width;
                }
                LegendPosition::OutsideTopLeft
                | LegendPosition::OutsideTopCenter
                | LegendPosition::OutsideTopRight => {
                    margin_top += legend_h_estimate;
                    // Push title_y down so the title stays below the legend band.
                    title_y += legend_h_estimate;
                }
                LegendPosition::OutsideBottomLeft
                | LegendPosition::OutsideBottomCenter
                | LegendPosition::OutsideBottomRight => {
                    let extra = legend_h_estimate + 10.0 * s;
                    margin_bottom += extra;
                    // Track how much the bottom margin grew due to the legend so that
                    // the x-axis label can be positioned relative to the axis area,
                    // not the canvas bottom.
                    legend_bottom_extra = extra;
                }
                LegendPosition::OutsideBottomColumns => {
                    // Available width = canvas minus side margins (no right margin added for this position)
                    let avail_w = layout
                        .width
                        .map(|w| w - margin_left - margin_right)
                        .unwrap_or(600.0 * s);
                    // Column entry width: swatch+gap (18px) + measured label text + inter-col gap (20px).
                    let label_w = if let Some(ref entries) = layout.legend_entries {
                        fonts.widest_text_width(
                            entries.iter().map(|e| e.label.as_str()),
                            tick_size,
                            FontStyle::Regular,
                        )
                    } else {
                        layout.legend_max_label_chars.max(8) as f64
                            * fonts.mean_char_width(tick_size)
                    };
                    let col_w = 18.0 * s + label_w + 20.0 * s;
                    let n_cols_uncapped = ((avail_w / col_w).floor() as usize).max(1);
                    let n_cols = if layout.legend_col_limit > 0 {
                        n_cols_uncapped.min(layout.legend_col_limit)
                    } else {
                        n_cols_uncapped
                    };
                    let n_entries_raw = if let Some(ref entries) = layout.legend_entries {
                        entries.len()
                    } else {
                        layout.legend_entry_count.max(1)
                    };
                    // Cap entries for margin computation: when clipping, we show
                    // (limit-1) real entries + 1 overflow row = limit slots total.
                    let n_entries = if layout.legend_entry_limit > 0 {
                        n_entries_raw.min(layout.legend_entry_limit)
                    } else {
                        n_entries_raw
                    };
                    let n_rows = n_entries.div_ceil(n_cols);
                    let legend_h = n_rows as f64 * legend_line_h + 20.0 * s;
                    let extra = legend_h + 10.0 * s;
                    margin_bottom += extra;
                    legend_bottom_extra = extra;
                    legend_col_count = n_cols;
                }
                // Inside*, Custom, DataCoords: overlay or user controls — no margin change
                _ => {}
            }
        }
        // Width-aware colorbar geometry. Tick labels sit in a fixed band to the right of
        // the bar (governed by `colorbar_x_inset`), so the inset — not just the right
        // margin — must grow with the widest label or 6-digit labels clip at the canvas
        // edge. Measure the widest label *after* applying the colorbar tick format, at the
        // size it renders (`tick_size`), and let `add_colorbar_at` shrink the font if a
        // label still overruns. `colorbar_tick_values` is `None` for hand-built layouts;
        // there we keep the legacy fixed reservation.
        let colorbar_label_px = match &layout.colorbar_tick_values {
            Some(values) => layout
                .colorbar_tick_format
                .format_ticks(values)
                .iter()
                .map(|label| fonts.measure_text_width(label, tick_size, tick_style))
                // Floor at ~2 char-widths like the axis-tick reservations, so a 1-2 char
                // colorbar still gets a sane label band.
                .fold(tick_size * 2.0, f64::max),
            None => 30.0 * s, // legacy ~5-char allotment
        };
        // bar (20) + tick mark + edge gap (10) + labels; equals the legacy 65*s inset
        // when colorbar_label_px == 30*s and tick_mark_major_px == 5*s. Use the actual
        // tick-mark width so a custom tick_length keeps the label band consistent with
        // where add_colorbar_at anchors the labels.
        let mut colorbar_x_inset = (20.0 + 10.0) * s + tick_mark_major_px + colorbar_label_px;
        if layout.show_colorbar {
            // rotated colorbar title left of the bar (25*s) + the bar/tick/label band.
            margin_right += 25.0 * s + colorbar_x_inset;
        }

        // If the user fixed the canvas width, ensure the legend doesn't crush the plot.
        // Guarantee at least 150 px of plot area (or 30% of canvas, whichever is larger).
        if let Some(fixed_w) = layout.width {
            let min_plot_px = (fixed_w * 0.30).max(150.0);
            let max_margin_right = (fixed_w - margin_left - min_plot_px).max(0.0);
            if margin_right > max_margin_right {
                // Trim the colorbar inset by the same amount we trim from the margin so
                // the bar + labels stay inside the (reduced) right margin; the renderer
                // then shrinks the label font to fit the narrower band rather than clip.
                let trim = margin_right - max_margin_right;
                // Floor: bar + tick mark + a sliver for the label. add_colorbar_at then
                // shrinks the label font to fit; at pathologically narrow fixed widths the
                // 6px font floor there can still overrun, so no-clip is best-effort below
                // roughly a `2.5 * colorbar_x_inset`-wide canvas.
                let min_inset = 20.0 * s + tick_mark_major_px + 5.0 * s;
                colorbar_x_inset = (colorbar_x_inset - trim).max(min_inset);
                margin_right = max_margin_right;
            }
        }

        let plot_width = layout.auto_plot_size.0.unwrap_or(600.0);
        let plot_height = layout.auto_plot_size.1.unwrap_or(450.0);

        // Reserve space below the plot for the interactive UI strip.
        // Only applies when height is auto-computed; user-fixed heights are left unchanged.
        if layout.interactive && layout.height.is_none() {
            margin_bottom += 32.0;
        }

        let width = layout
            .width
            .unwrap_or(margin_left + plot_width + margin_right);
        let height = layout
            .height
            .unwrap_or(margin_top + plot_height + margin_bottom);

        let x_ticks = if layout.ticks > 0 {
            layout.ticks
        } else {
            render_utils::auto_tick_count(width)
        };
        let y_ticks = if layout.ticks > 0 {
            layout.ticks
        } else {
            render_utils::auto_tick_count(height)
        };

        // For log scale, prefer the raw data range (before proportional padding).
        // For clamp_axis, also use the raw range so the boundary lands on the
        // tick that just contains the data with no extra step.
        let (x_min, x_max) = resolve_axis_range(
            layout.x_range,
            layout.data_x_range,
            x_ticks,
            layout.log_x,
            layout.x_categories.is_some(),
            layout.clamp_axis,
            layout.x_bin_width.is_some(),
        );
        let (y_min, y_max) = resolve_axis_range(
            layout.y_range,
            layout.data_y_range,
            y_ticks,
            layout.log_y,
            layout.y_categories.is_some(),
            layout.clamp_axis || layout.clamp_y_axis,
            false,
        );

        // Apply explicit axis-range overrides (after auto-ranging), then make
        // the ranges finite before breaks and brackets use them.
        let (x_min, x_max) = finite_axis_range(
            (
                layout.x_axis_min.unwrap_or(x_min),
                layout.x_axis_max.unwrap_or(x_max),
            ),
            layout.log_x,
        );
        let (y_min, y_max) = finite_axis_range(
            (
                layout.y_axis_min.unwrap_or(y_min),
                layout.y_axis_max.unwrap_or(y_max),
            ),
            layout.log_y,
        );

        // Axis breaks apply to linear, numeric axes without equal-aspect and
        // must lie strictly inside the resolved range (before any growth for
        // significance brackets, which only ever extends it); anything else is
        // ignored so a stale break never produces a broken figure.
        let x_break = layout.x_break.filter(|b| {
            b.is_valid()
                && !layout.log_x
                && !layout.equal_aspect
                && layout.x_categories.is_none()
                && b.lo > x_min
                && b.hi < x_max
        });
        let y_break = layout.y_break.filter(|b| {
            b.is_valid()
                && !layout.log_y
                && !layout.equal_aspect
                && layout.y_categories.is_none()
                // The secondary axis shares the plot height on a plain scale,
                // so a primary break would slice its series.
                && layout.y2_range.is_none()
                && b.lo > y_min
                && b.hi < y_max
        });

        // On a broken axis the outer ends were nice-rounded with the step of
        // the whole axis, which can pad a short segment far past its data
        // (a min of -100 under data in 1..8) and squash it. Round each
        // auto-ranged end with its own segment's tick step instead.
        let clamp_y = layout.clamp_axis || layout.clamp_y_axis;
        let (x_min, x_max) = refine_broken_range(
            (x_min, x_max),
            layout.x_range,
            x_break,
            x_ticks,
            (
                layout.x_axis_min.is_none() && !layout.clamp_axis,
                layout.x_axis_max.is_none() && !layout.clamp_axis,
            ),
        );
        let (y_min, y_max) = refine_broken_range(
            (y_min, y_max),
            layout.y_range,
            y_break,
            y_ticks,
            (
                layout.y_axis_min.is_none() && !clamp_y,
                layout.y_axis_max.is_none() && !clamp_y,
            ),
        );

        // Significance brackets: resolve each bracket's span on its category
        // axis, stack the auto-positioned ones so none overlap, and grow the
        // value axis so the stack and its labels fit inside the plot area. An
        // explicit axis-max override is left alone (the user asked for it) and
        // the stack is squeezed into the room below it instead.
        let resolve = |xr: (f64, f64), yr: (f64, f64)| {
            resolve_brackets(
                layout,
                xr,
                yr,
                (x_break, y_break),
                (
                    width - margin_left - margin_right,
                    height - margin_top - margin_bottom,
                ),
                layout.body_size as f64 * s,
                layout.term_rows.map(|r| height / r as f64),
                &fonts,
            )
        };
        // A log bound tightened to a 1-2-5 tick goes back to a power of ten if the final axis is
        // too wide to draw those ticks (#136). The max is only auto when brackets left it alone:
        // a bracket-grown max is deliberately off-tick headroom.
        let widen =
            |log: bool, (lo, hi): (f64, f64), grown_hi: f64, min_set: bool, max_set: bool| {
                if !log {
                    return (lo, grown_hi);
                }
                render_utils::widen_log_bounds_to_ticks(
                    (lo, grown_hi),
                    (!min_set, !max_set && grown_hi == hi),
                )
            };
        let mut brackets = resolve((x_min, x_max), (y_min, y_max));
        let mut wx = widen(
            layout.log_x,
            (x_min, x_max),
            brackets.x_max,
            layout.x_axis_min.is_some(),
            layout.x_axis_max.is_some(),
        );
        let mut wy = widen(
            layout.log_y,
            (y_min, y_max),
            brackets.y_max,
            layout.y_axis_min.is_some(),
            layout.y_axis_max.is_some(),
        );
        // Lowering a min changes the pixels per data unit, so the bracket stack is sized again
        // against the widened min (its max growth is measured on the final mapping).
        if !layout.brackets.is_empty() && (wx.0 != x_min || wy.0 != y_min) {
            brackets = resolve((wx.0, x_max), (wy.0, y_max));
            wx = widen(
                layout.log_x,
                (wx.0, x_max),
                brackets.x_max,
                layout.x_axis_min.is_some(),
                layout.x_axis_max.is_some(),
            );
            wy = widen(
                layout.log_y,
                (wy.0, y_max),
                brackets.y_max,
                layout.y_axis_min.is_some(),
                layout.y_axis_max.is_some(),
            );
        }
        let (x_min, x_max) = finite_axis_range(wx, layout.log_x);
        let (y_min, y_max) = finite_axis_range(wy, layout.log_y);
        let y2_range = layout.y2_range.map(|range| {
            resolve_axis_range(
                range,
                layout.data_y2_range,
                y_ticks,
                layout.log_y2,
                false,
                layout.clamp_axis,
                false,
            )
        });
        // Apply explicit y2-axis-range overrides (after auto-ranging/capping),
        // exactly like x_axis_min/x_axis_max and y_axis_min/y_axis_max above.
        let y2_range = if layout.y2_axis_min.is_some() || layout.y2_axis_max.is_some() {
            let (auto_min, auto_max) = y2_range.unwrap_or((0.0, 1.0));
            let range = (
                layout.y2_axis_min.unwrap_or(auto_min),
                layout.y2_axis_max.unwrap_or(auto_max),
            );
            Some(if layout.log_y2 {
                render_utils::widen_log_bounds_to_ticks(
                    range,
                    (layout.y2_axis_min.is_none(), layout.y2_axis_max.is_none()),
                )
            } else {
                range
            })
        } else {
            y2_range
        };
        let y2_range = y2_range.map(|r| finite_axis_range(r, layout.log_y2));

        let x2_range = layout
            .x2_range
            .map(|range| {
                resolve_axis_range(
                    range,
                    layout.data_x2_range,
                    x_ticks,
                    layout.log_x2,
                    false,
                    layout.clamp_axis,
                    false,
                )
            })
            .map(|r| finite_axis_range(r, layout.log_x2));

        // Quantise legend line-height to a whole number of terminal rows so that
        // every legend entry maps to a distinct row without gaps.
        let legend_line_height = if let Some(tr) = layout.term_rows {
            let cell_h = height / tr as f64;
            let rows_per_entry = (legend_row_h / cell_h).round().max(1.0);
            rows_per_entry * cell_h
        } else {
            legend_row_h
        };

        let mut s = Self {
            width,
            height,
            margin_top,
            margin_bottom,
            margin_left,
            margin_right,
            x_range: (x_min, x_max),
            y_range: (y_min, y_max),
            x_ticks,
            y_ticks,
            legend_position: layout.legend_position,
            stats_position: layout.stats_position,
            legend_width: effective_legend_width,
            legend_col_width,
            legend_line_budget,
            legend_height_override: layout.legend_height.map(|h| h * s),
            bracket_levels: brackets.levels,
            bracket_spans: brackets.spans,
            bracket_horizontal: brackets.horizontal,
            bracket_cell_h: layout.term_rows.map(|r| height / r as f64),
            bracket_stack_x: brackets.stack_x,
            bracket_stack_y: brackets.stack_y,
            bracket_overflow: brackets.overflow,
            x_break,
            y_break,
            x_break_px: None,
            y_break_px: None,
            y_tick_label_px,
            log_x: layout.log_x,
            log_y: layout.log_y,
            font_family: layout
                .font_family
                .clone()
                .or(layout.theme.font_family.clone())
                .or(Some(DEFAULT_FONT_FAMILY.to_string())),
            tick_font_family: layout.tick_font_family.clone(),
            mono_font_family: layout.mono_font_family.clone(),
            fonts: fonts.clone(),
            title_size: (layout.title_size as f64 * s).round().max(1.0) as u32,
            subtitle_size: subtitle_size as u32,
            label_size: (layout.label_size as f64 * s).round().max(1.0) as u32,
            tick_size: (layout.tick_size as f64 * s).round().max(1.0) as u32,
            body_size: (layout.body_size as f64 * s).round().max(1.0) as u32,
            theme: layout.theme.clone(),
            x_tick_format: layout.x_tick_format.clone(),
            y_tick_format: layout.y_tick_format.clone(),
            colorbar_tick_format: layout.colorbar_tick_format.clone(),
            y2_range,
            log_y2: layout.log_y2,
            y2_tick_format: layout.y2_tick_format.clone(),
            y2_axis_width,
            x2_range,
            log_x2: layout.log_x2,
            x2_tick_format: layout.x2_tick_format.clone(),
            x2_axis_height,
            x_tick_rotate: layout.x_tick_rotate,
            x_label_overlap: layout.x_label_overlap.clone(),
            legend_line_height,
            x_tick_step: layout.x_tick_step,
            y_tick_step: layout.y_tick_step,
            x_tick_values: layout.x_tick_values.clone(),
            y_tick_values: layout.y_tick_values.clone(),
            minor_ticks: layout.minor_ticks,
            x_minor_ticks: layout.x_minor_ticks.or(layout.minor_ticks),
            y_minor_ticks: layout.y_minor_ticks.or(layout.minor_ticks),
            show_minor_grid: layout.show_minor_grid,
            x_bin_width: layout.x_bin_width,
            polar_r_label_angle: layout.polar_r_label_angle,
            tick_mark_major: tick_mark_major_px,
            tick_mark_minor: layout.tick_length.map(|l| l * s * 0.6).unwrap_or(3.0 * s),
            tick_label_margin: tick_mark_major_px + 3.0 * s,
            axis_stroke_width: s,
            axis_line_width: layout.axis_line_width.map(|w| w * s).unwrap_or(s),
            tick_stroke_width: layout.tick_width.map(|w| w * s).unwrap_or(s),
            grid_stroke_width: layout.grid_line_width.map(|w| w * s).unwrap_or(s),
            legend_padding: 10.0 * s,
            legend_inset: 8.0 * s,
            legend_swatch_size: 12.0 * s,
            legend_swatch_x: 5.0 * s,
            legend_text_x: 25.0 * s,
            legend_swatch_r: 5.0 * s,
            legend_swatch_half: 8.0 * s,
            annotation_arrow_len: 8.0 * s,
            annotation_arrow_half_w: 4.0 * s,
            colorbar_bar_width: 20.0 * s,
            colorbar_x_inset,
            x_scale: 0.0,
            x_offset: 0.0,
            y_scale: 0.0,
            y_offset: 0.0,
            interactive: layout.interactive,
            equal_aspect: layout.equal_aspect,
            dice_x_label_pos: None,
            dice_y_label_pos: None,
            title_y,
            title_wrap: layout.title_wrap,
            title_lines,
            subtitle_wrap: layout.subtitle_wrap,
            x_label_wrap: layout.x_label_wrap,
            y_label_wrap: layout.y_label_wrap,
            y2_label_wrap: layout.y2_label_wrap,
            x2_label_wrap: layout.x2_label_wrap,
            legend_wrap: layout.legend_wrap,
            legend_bottom_extra,
            risk_table_extra,
            below_ticks_extra,
            x_label_math_extra,
            legend_col_count,
            legend_entry_limit: layout.legend_entry_limit,
            bw_mode: layout.bw_mode,
            label_background: layout.label_background.unwrap_or(layout.bw_mode),
        };
        // Forced margins (TrackStack shared-x alignment) override the auto-computed
        // values, applied after the struct is built so recompute_transforms picks them up.
        if let Some(l) = layout.force_margin_left {
            s.margin_left = l;
        }
        if let Some(r) = layout.force_margin_right {
            s.margin_right = r;
        }
        if let Some(t) = layout.force_margin_top {
            s.margin_top = t;
        }
        if let Some(b) = layout.force_margin_bottom {
            s.margin_bottom = b;
        }
        s.recompute_transforms();
        s
    }

    /// Recompute cached linear-transform coefficients after changing
    /// width, height, margins, or axis ranges.
    pub fn recompute_transforms(&mut self) {
        let pw = self.plot_width();
        let ph = self.plot_height();
        // Only the break arms below set these.
        self.x_break_px = None;
        self.y_break_px = None;
        if self.log_x {
            let log_min = self.x_range.0.max(1e-10).log10();
            let log_max = self.x_range.1.max(1e-10).log10();
            let span = log_max - log_min;
            self.x_scale = if span.abs() > f64::EPSILON {
                pw / span
            } else {
                0.0
            };
            self.x_offset = self.margin_left - log_min * self.x_scale;
        } else if let Some(b) = self.x_break {
            // Piecewise: the skipped stretch gives its pixels to the gap and
            // each segment gets a share of what is left, so a short segment
            // next to a long one stays readable.
            let gap_px = b.gap * pw;
            let avail = (pw - gap_px).max(0.0);
            let before = (b.lo - self.x_range.0).max(f64::EPSILON);
            let after = (self.x_range.1 - b.hi).max(f64::EPSILON);
            let px_before = avail * b.share_before(self.x_range);
            self.x_scale = px_before / before;
            self.x_offset = self.margin_left - self.x_range.0 * self.x_scale;
            let lo_px = self.margin_left + px_before;
            self.x_break_px = Some(BreakPx {
                lo: b.lo,
                hi: b.hi,
                lo_px,
                hi_px: lo_px + gap_px,
                scale_after: (avail - px_before) / after,
            });
        } else {
            let span = self.x_range.1 - self.x_range.0;
            self.x_scale = if span.abs() > f64::EPSILON {
                pw / span
            } else {
                0.0
            };
            self.x_offset = self.margin_left - self.x_range.0 * self.x_scale;
        }
        if self.log_y {
            let log_min = self.y_range.0.max(1e-10).log10();
            let log_max = self.y_range.1.max(1e-10).log10();
            let span = log_max - log_min;
            self.y_scale = if span.abs() > f64::EPSILON {
                ph / span
            } else {
                0.0
            };
            self.y_offset = self.height - self.margin_bottom + log_min * self.y_scale;
        } else if let Some(b) = self.y_break {
            let gap_px = b.gap * ph;
            let avail = (ph - gap_px).max(0.0);
            let before = (b.lo - self.y_range.0).max(f64::EPSILON);
            let after = (self.y_range.1 - b.hi).max(f64::EPSILON);
            let px_before = avail * b.share_before(self.y_range);
            self.y_scale = px_before / before;
            self.y_offset = self.height - self.margin_bottom + self.y_range.0 * self.y_scale;
            let lo_px = self.height - self.margin_bottom - px_before;
            self.y_break_px = Some(BreakPx {
                lo: b.lo,
                hi: b.hi,
                lo_px,
                hi_px: lo_px - gap_px,
                scale_after: (avail - px_before) / after,
            });
        } else {
            let span = self.y_range.1 - self.y_range.0;
            self.y_scale = if span.abs() > f64::EPSILON {
                ph / span
            } else {
                0.0
            };
            self.y_offset = self.height - self.margin_bottom + self.y_range.0 * self.y_scale;
        }

        // Equal-aspect: expand the tighter axis so 1 data unit = same pixels on both axes.
        // Only applies to linear (non-log) axes; ignored when either scale is zero.
        if self.equal_aspect
            && !self.log_x
            && !self.log_y
            && self.x_scale > f64::EPSILON
            && self.y_scale > f64::EPSILON
        {
            let s = self.x_scale.min(self.y_scale);
            if self.x_scale > s {
                // x is more zoomed in — expand x range to match y scale
                let x_mid = (self.x_range.0 + self.x_range.1) / 2.0;
                let new_half = self.plot_width() / (2.0 * s);
                self.x_range = (x_mid - new_half, x_mid + new_half);
                self.x_scale = s;
                self.x_offset = self.margin_left - self.x_range.0 * self.x_scale;
            } else {
                // y is more zoomed in — expand y range to match x scale
                let y_mid = (self.y_range.0 + self.y_range.1) / 2.0;
                let new_half = self.plot_height() / (2.0 * s);
                self.y_range = (y_mid - new_half, y_mid + new_half);
                self.y_scale = s;
                self.y_offset = self.height - self.margin_bottom + self.y_range.0 * self.y_scale;
            }
        }
    }

    pub fn plot_width(&self) -> f64 {
        self.width - self.margin_left - self.margin_right
    }

    pub fn plot_height(&self) -> f64 {
        self.height - self.margin_top - self.margin_bottom
    }

    /// Map a data-space polyline to screen space, splitting every segment that
    /// crosses an axis break at the break's `lo` and `hi` edges.
    ///
    /// The piecewise `map_x`/`map_y` give each side of a break its own scale, so a
    /// straight screen-space line between two mapped endpoints has the wrong slope
    /// on both sides of the gap. Inserting the exact crossing points makes each
    /// visible piece follow its own segment's scale and meet the gap at the right
    /// place; the sub-segment inside the gap is hidden by the break cover.
    /// Without a break this is a plain per-point map.
    pub fn map_polyline(&self, pts: impl IntoIterator<Item = (f64, f64)>) -> Vec<(f64, f64)> {
        self.map_polyline_runs(pts).into_iter().flatten().collect()
    }

    /// Like [`map_polyline`](Self::map_polyline), but drops the pieces that lie
    /// inside a break, returning one screen-space run per visible stretch.
    ///
    /// Stroking each run on its own ends the line squarely at the gap edges; a
    /// single stroked polyline would turn a corner at each edge, and the stroke
    /// join pokes a thin spike past the break cover. Without a break this is a
    /// single run holding the plain per-point map.
    pub fn map_polyline_runs(
        &self,
        pts: impl IntoIterator<Item = (f64, f64)>,
    ) -> Vec<Vec<(f64, f64)>> {
        let pts: Vec<(f64, f64)> = pts.into_iter().collect();
        if self.x_break_px.is_none() && self.y_break_px.is_none() {
            return vec![pts
                .into_iter()
                .map(|(x, y)| (self.map_x(x), self.map_y(y)))
                .collect()];
        }
        // Data-space points with the break crossings inserted.
        let mut out = Vec::with_capacity(pts.len() + 4);
        let mut ts: Vec<f64> = Vec::with_capacity(4);
        for (i, &(x, y)) in pts.iter().enumerate() {
            if i > 0 {
                let (x0, y0) = pts[i - 1];
                ts.clear();
                // Parameter t in (0, 1) where the segment crosses `edge` on one axis.
                let mut crossings = |a: f64, b: f64, brk: Option<BreakPx>| {
                    if let Some(b_) = brk {
                        for edge in [b_.lo, b_.hi] {
                            if (a - edge) * (b - edge) < 0.0 {
                                ts.push((edge - a) / (b - a));
                            }
                        }
                    }
                };
                crossings(x0, x, self.x_break_px);
                crossings(y0, y, self.y_break_px);
                ts.sort_by(f64::total_cmp);
                for &t in &ts {
                    out.push((x0 + (x - x0) * t, y0 + (y - y0) * t));
                }
            }
            out.push((x, y));
        }
        let inside = |v: f64, brk: Option<BreakPx>| brk.is_some_and(|b| v > b.lo && v < b.hi);
        let in_gap = |(x, y): (f64, f64)| inside(x, self.x_break_px) || inside(y, self.y_break_px);
        let map = |(x, y): (f64, f64)| (self.map_x(x), self.map_y(y));
        if out.len() == 1 {
            return vec![vec![map(out[0])]];
        }
        let mut runs: Vec<Vec<(f64, f64)>> = Vec::new();
        let mut run: Vec<(f64, f64)> = Vec::new();
        for w in out.windows(2) {
            let (q, p) = (w[0], w[1]);
            // Every piece between consecutive points lies wholly on one side of
            // each break edge, so its midpoint says whether it is in the gap.
            if in_gap(((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0)) {
                if !run.is_empty() {
                    runs.push(std::mem::take(&mut run));
                }
                continue;
            }
            if run.is_empty() {
                run.push(map(q));
            }
            run.push(map(p));
        }
        if !run.is_empty() {
            runs.push(run);
        }
        runs
    }

    #[inline(always)]
    pub fn map_x(&self, x: f64) -> f64 {
        clamp_px(self.map_x_unclamped(x))
    }

    #[inline(always)]
    fn map_x_unclamped(&self, x: f64) -> f64 {
        if self.log_x {
            self.x_offset + x.max(1e-10).log10() * self.x_scale
        } else if let Some(b) = self.x_break_px {
            if x <= b.lo {
                self.x_offset + x * self.x_scale
            } else if x >= b.hi {
                b.hi_px + (x - b.hi) * b.scale_after
            } else {
                b.lo_px + (b.hi_px - b.lo_px) * (x - b.lo) / (b.hi - b.lo)
            }
        } else {
            self.x_offset + x * self.x_scale
        }
    }

    #[inline(always)]
    pub fn map_y(&self, y: f64) -> f64 {
        clamp_px(self.map_y_unclamped(y))
    }

    #[inline(always)]
    fn map_y_unclamped(&self, y: f64) -> f64 {
        if self.log_y {
            self.y_offset - y.max(1e-10).log10() * self.y_scale
        } else if let Some(b) = self.y_break_px {
            if y <= b.lo {
                self.y_offset - y * self.y_scale
            } else if y >= b.hi {
                b.hi_px - (y - b.hi) * b.scale_after
            } else {
                b.lo_px + (b.hi_px - b.lo_px) * (y - b.lo) / (b.hi - b.lo)
            }
        } else {
            self.y_offset - y * self.y_scale
        }
    }

    pub fn map_y2(&self, y: f64) -> f64 {
        clamp_px(self.map_y2_unclamped(y))
    }

    fn map_y2_unclamped(&self, y: f64) -> f64 {
        if let Some((y2_min, y2_max)) = self.y2_range {
            let ph = self.plot_height();
            if self.log_y2 {
                let y = y.max(1e-10);
                let log_min = y2_min.log10();
                let log_max = y2_max.log10();
                self.height - self.margin_bottom - (y.log10() - log_min) / (log_max - log_min) * ph
            } else {
                self.height - self.margin_bottom - (y - y2_min) / (y2_max - y2_min) * ph
            }
        } else {
            self.map_y(y)
        }
    }

    /// Map a value on the secondary X-axis (drawn on top) to a pixel X coordinate.
    pub fn map_x2(&self, x: f64) -> f64 {
        clamp_px(self.map_x2_unclamped(x))
    }

    fn map_x2_unclamped(&self, x: f64) -> f64 {
        if let Some((x2_min, x2_max)) = self.x2_range {
            let pw = self.plot_width();
            if self.log_x2 {
                let x = x.max(1e-10);
                let log_min = x2_min.log10();
                let log_max = x2_max.log10();
                self.margin_left + (x.log10() - log_min) / (log_max - log_min) * pw
            } else {
                self.margin_left + (x - x2_min) / (x2_max - x2_min) * pw
            }
        } else {
            self.map_x(x)
        }
    }

    /// Clone self with y_range = y2_range, log_y = log_y2, y_tick_format = y2_tick_format.
    /// Used to render secondary-axis plots through existing add_* functions unchanged.
    pub fn for_y2(&self) -> ComputedLayout {
        let mut c = self.clone();
        if let Some(y2) = self.y2_range {
            c.y_range = y2;
        }
        c.log_y = self.log_y2;
        c.y_break = None;
        c.y_break_px = None;
        c.y_tick_format = self.y2_tick_format.clone();
        c.recompute_transforms();
        c
    }
}

/// The numeric values a plot's colorbar will label. Used only to size the colorbar's
/// label reservation; the actual labels are formatted at render time. Returns `None`
/// for plots without a colorbar.
fn colorbar_tick_values_for(plot: &Plot) -> Option<Vec<f64>> {
    match plot {
        Plot::Hexbin(hb) if hb.show_colorbar => {
            let (lo, hi) = hexbin_color_extent_estimate(hb);
            Some(count_or_linear_tick_values(lo, hi, hb.log_color))
        }
        Plot::Histogram2d(h2d) => {
            let max = h2d.bins.iter().flatten().copied().max().unwrap_or(1) as f64;
            Some(count_or_linear_tick_values(0.0, max, h2d.log_count))
        }
        Plot::Treemap(tm)
            if matches!(
                tm.color_mode,
                crate::plot::treemap::TreemapColorMode::ByValue(_)
            ) && tm.show_colorbar =>
        {
            let (lo, hi) = compute_treemap_value_range(tm);
            Some(render_utils::generate_ticks(lo, hi, 5))
        }
        Plot::Sunburst(sb)
            if matches!(
                sb.color_mode,
                crate::plot::sunburst::SunburstColorMode::ByValue(_)
            ) && sb.show_colorbar =>
        {
            let (lo, hi) = compute_sunburst_value_range(sb);
            Some(render_utils::generate_ticks(lo, hi, 5))
        }
        other => {
            // bw_mode doesn't affect min/max, only which colors label them —
            // fine to pass false here since this fn only reads tick values.
            let info = other.colorbar_info(false)?;
            Some(render_utils::generate_ticks(
                info.min_value,
                info.max_value,
                5,
            ))
        }
    }
}

/// Power-of-ten count values (`0, 1, 10, … , data-max`) for a log colorbar, or nice
/// linear ticks otherwise. Mirrors the values the count/log colorbar actually labels.
fn count_or_linear_tick_values(lo: f64, hi: f64, log: bool) -> Vec<f64> {
    if log {
        let span = (hi - lo).max(0.0);
        let mut values = vec![0.0];
        values.extend(render_utils::decades_up_to(span));
        // Skip the data-max push when it coincides with the last decade (exact power of ten).
        if values.last() != Some(&span) {
            values.push(span);
        }
        values
    } else {
        render_utils::generate_ticks(lo, hi, 5)
    }
}

/// Estimate the `(min, max)` of a hexbin's colour values *without binning* (which would
/// be circular with the margins we are computing). The exact per-hex maximum is unknown
/// here, so we use a data-derived bound; the render-time shrink-to-fit guarantees labels
/// never clip even when this under- or over-estimates.
fn hexbin_color_extent_estimate(hb: &HexbinPlot) -> (f64, f64) {
    if let Some(range) = hb.color_range {
        return range;
    }
    let n = (hb.x.len() as f64).max(1.0);
    match hb.z_reduce {
        ZReduce::Count if hb.normalize => (0.0, 1.0),
        ZReduce::Count => (1.0, n),
        // Mean/Sum/Min/Max/Median are bounded by the z extent (Sum can exceed it per
        // hex, but the exact per-hex value needs binning; the z extent is a fine width
        // proxy and shrink-to-fit covers any shortfall).
        _ => match &hb.z {
            Some(z) => {
                let lo = z.iter().cloned().fold(f64::INFINITY, f64::min);
                let hi = z.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                if lo.is_finite() && hi.is_finite() {
                    (lo, hi)
                } else {
                    (1.0, n)
                }
            }
            None => (1.0, n),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::Layout;
    use crate::plot::StripPlot;
    use crate::render::plots::Plot;
    use crate::render::text_metrics::{measure_text_width, FontStyle};

    /// Auto-collected legend width must be sized from the real measured width of the
    /// widest entry label — not its character count, and not a different (shorter)
    /// string. Regression for an auto legend (e.g. group-coloured strip) reserving
    /// too little for a label with above-average-width glyphs.
    #[test]
    fn auto_legend_width_fits_widest_measured_label() {
        let long = "A Much Longer Category Label";
        let strip = StripPlot::new()
            .with_group("Short", vec![1.0, 2.0, 3.0])
            .with_group(long, vec![1.5, 2.5, 3.5])
            .with_group("Medium Label", vec![2.0, 3.0, 4.0])
            .with_group_colors(vec!["steelblue", "tomato", "seagreen"])
            .with_legend("groups");
        let layout = Layout::auto_from_plots(&[Plot::Strip(strip)]);

        // The legend renders at the default body size (12); the box must hold the
        // widest group label plus the swatch + gap offset (legend_text_x = 25px).
        let widest = measure_text_width(long, 12.0, FontStyle::Regular);
        assert!(
            layout.legend_width >= widest + 25.0,
            "legend_width {:.1} must fit the widest group label (needs >= {:.1})",
            layout.legend_width,
            widest + 25.0
        );
        // ...and be driven by that label, not the short legend label "groups".
        let short = measure_text_width("groups", 12.0, FontStyle::Regular);
        assert!(
            layout.legend_width > short + 25.0,
            "legend_width must track the group labels, not the legend label"
        );
    }

    /// Legend row height must track `body_size`: at a large size each row needs at
    /// least the real font line height, or entries overprint. Regression for the
    /// old fixed 18px row pitch that overflowed once body_size exceeded ~13.
    #[test]
    fn legend_row_height_tracks_large_body_size() {
        use super::ComputedLayout;
        use crate::render::text_metrics::line_height;

        let strip = StripPlot::new()
            .with_group("Alpha", vec![1.0, 2.0])
            .with_group("Beta", vec![1.5, 2.5])
            .with_group_colors(vec!["steelblue", "tomato"])
            .with_legend("groups");
        let layout = Layout::auto_from_plots(&[Plot::Strip(strip)]).with_body_size(28);
        let computed = ComputedLayout::from_layout(&layout);

        let needed = line_height(28.0, FontStyle::Regular);
        assert!(
            computed.legend_line_height >= needed,
            "legend row {:.1}px must hold a {:.1}px line at body_size 28",
            computed.legend_line_height,
            needed
        );
    }

    /// Legend rows use comfortable list leading (taller than the tight single-spaced
    /// line height) so entries aren't cramped — while still scaling with body_size
    /// (see legend_row_height_tracks_large_body_size).
    #[test]
    fn legend_row_height_has_comfortable_leading() {
        use crate::render::text_metrics::line_height;
        let layout = Layout::new((0.0, 1.0), (0.0, 1.0));
        let computed = super::ComputedLayout::from_layout(&layout);
        let single_spaced = line_height(computed.body_size as f64, FontStyle::Regular);
        assert!(
            computed.legend_line_height > single_spaced,
            "legend row {:.1}px should have leading beyond single-spaced {:.1}px",
            computed.legend_line_height,
            single_spaced
        );
    }

    /// A steeply-rotated x-tick label must stay within the canvas: the bottom margin
    /// has to cover the label's full drawn extent (the baseline anchor sits tick_size
    /// below the axis, plus the label projects down by length·sin + descent·cos), not
    /// the `text_height·cos` term that vanishes as the angle approaches vertical.
    /// Regression for the steep-angle clip.
    #[test]
    fn steep_rotated_x_labels_stay_within_canvas() {
        use super::ComputedLayout;
        use crate::render::text_metrics::descent;

        let longest = "a rather long category label";
        let mut layout = Layout::new((0.0, 5.0), (0.0, 10.0));
        layout.x_categories = Some(vec![longest.to_string(); 5]);
        let layout = layout.with_x_tick_rotate(90.0); // vertical labels, no x-axis title
        let c = ComputedLayout::from_layout(&layout);

        let ts = c.tick_size as f64;
        let a = 90.0_f64.to_radians();
        // Lowest pixel of the rotated label below the axis, matching the draw in
        // axis.rs: anchor at (tick_mark + tick_size), then length·sin + descent·cos.
        let drawn = c.tick_mark_major
            + ts
            + measure_text_width(longest, ts, FontStyle::Regular) * a.sin()
            + descent(ts, FontStyle::Regular) * a.cos();
        assert!(
            c.margin_bottom >= drawn,
            "margin_bottom {:.1} must cover the vertical label's drawn extent {:.1}",
            c.margin_bottom,
            drawn
        );
    }

    /// At an intermediate angle the rotated label's descender projects `descent·cos`
    /// below its baseline anchor. The 90° test can't see that term (cos 90° = 0), so pin
    /// the reservation tightly at 45°: the bottom margin equals the label's lowest drawn
    /// pixel plus the fixed `10·s` breathing room. Dropping the `descent·cos` term (~2px
    /// here) breaks the equality — a loose `>=` check cannot, the 10·s pad swamps it.
    #[test]
    fn rotated_x_label_margin_hugs_the_drawn_descender_at_45_degrees() {
        use super::ComputedLayout;
        use crate::render::text_metrics::descent;

        // A long label so the length term dominates the `.max()` floor (margin == needed),
        // and no x_label so there is no title reservation added on top.
        let longest = "a rather long category label";
        let mut layout = Layout::new((0.0, 5.0), (0.0, 10.0));
        layout.x_categories = Some(vec![longest.to_string(); 5]);
        let layout = layout.with_x_tick_rotate(45.0);
        let c = ComputedLayout::from_layout(&layout);

        let s = layout.scale.max(0.1);
        let ts = c.tick_size as f64;
        let a = 45.0_f64.to_radians();
        // Same construction as the 90° test: anchor at (tick_mark + tick_size), then
        // length·sin + descender·cos.
        let drawn = c.tick_mark_major
            + ts
            + measure_text_width(longest, ts, FontStyle::Regular) * a.sin()
            + descent(ts, FontStyle::Regular) * a.cos();
        assert!(
            (c.margin_bottom - drawn - 10.0 * s).abs() < 0.5,
            "margin_bottom {:.2} should hug the drawn extent {:.2} plus 10·s ({:.1}); a \
             {:.2}px mismatch means the descender projection was mis-reserved",
            c.margin_bottom,
            drawn,
            10.0 * s,
            c.margin_bottom - drawn - 10.0 * s
        );
    }

    /// The x-axis title gets a reserved line in the bottom margin even when numeric
    /// ticks are suppressed and no rotation is set (the Manhattan library path), so it
    /// cannot overprint the renderer's own chromosome labels drawn just below the plot.
    #[test]
    fn suppressed_ticks_reserve_a_line_for_the_x_title() {
        use super::ComputedLayout;

        let untitled = {
            let mut l = Layout::new((0.0, 5.0), (0.0, 10.0));
            l.suppress_x_ticks = true;
            ComputedLayout::from_layout(&l)
        };
        let titled = {
            let mut l = Layout::new((0.0, 5.0), (0.0, 10.0)).with_x_label("Chromosome");
            l.suppress_x_ticks = true;
            ComputedLayout::from_layout(&l)
        };

        // Setting the title must widen the bottom margin by at least a full label line;
        // before the fix both cases took the bare `tick_size + 15` path and the title
        // overprinted the suppressed axis's own labels.
        let ls = titled.label_size as f64;
        assert!(
            titled.margin_bottom >= untitled.margin_bottom + ls,
            "suppressed-tick x-title must add >= one label line ({:.1}) to margin_bottom; \
             got titled {:.1} vs untitled {:.1}",
            ls,
            titled.margin_bottom,
            untitled.margin_bottom
        );
    }

    /// Staggering reserves a full real line height for the second row of x-tick
    /// labels — matching the pitch axis.rs draws them at — not a bare tick_size,
    /// so the lower row's descenders don't crowd the x-axis title.
    #[test]
    fn stagger_reserves_one_line_height_for_second_row() {
        use super::{AxisLabelOverlap, ComputedLayout};
        use crate::render::text_metrics::line_height;

        let plain = ComputedLayout::from_layout(&Layout::new((0.0, 5.0), (0.0, 10.0)));
        let staggered = ComputedLayout::from_layout(
            &Layout::new((0.0, 5.0), (0.0, 10.0)).with_x_label_overlap(AxisLabelOverlap::Stagger),
        );
        let expected = line_height(plain.tick_size as f64, FontStyle::Regular);
        let delta = staggered.margin_bottom - plain.margin_bottom;
        assert!(
            (delta - expected).abs() < 0.01,
            "stagger must reserve one line height ({expected:.2}), reserved {delta:.2}"
        );
    }

    /// Colorbar tick-label band width must come from real per-label measurement
    /// (`measure_text_width`), not the old `max_chars * tick_size * 0.6` proxy —
    /// the proxy under-reserved by a couple of px for 6-digit labels since DejaVu's
    /// digit advance (0.636 em) is wider than the 0.6 factor assumed.
    #[test]
    fn colorbar_label_reservation_uses_real_measurement_not_char_count_factor() {
        use super::ComputedLayout;
        use crate::render::text_metrics::measure_text_width;

        let mut layout = Layout::new((0.0, 1.0), (0.0, 1.0));
        layout.colorbar_tick_values = Some(vec![800000.0]);
        let computed = ComputedLayout::from_layout(&layout);

        let tick_size = computed.tick_size as f64;
        let label = computed.colorbar_tick_format.format(800000.0);
        let real_width = measure_text_width(&label, tick_size, FontStyle::Regular);
        let old_estimate = label.chars().count() as f64 * tick_size * 0.6;
        // Sanity: the two proxies must actually diverge for this label, or the test
        // can't distinguish which one is in use.
        assert!(
            (real_width - old_estimate).abs() > 1.0,
            "test label must have real vs. old-estimate widths that meaningfully differ"
        );

        // colorbar_x_inset = 30*s + tick_mark_major_px + colorbar_label_px; back out
        // colorbar_label_px and confirm it matches real measurement, not the old proxy.
        let tick_mark_major_px = computed.tick_mark_major;
        let colorbar_label_px = computed.colorbar_x_inset - 30.0 - tick_mark_major_px;
        assert!(
            (colorbar_label_px - real_width).abs() < 0.01,
            "colorbar label reservation ({colorbar_label_px:.2}) must match real \
             measurement ({real_width:.2}), not the old char-count estimate ({old_estimate:.2})"
        );
    }
}
