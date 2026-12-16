use std::sync::Arc;

use crate::plot::scatter::MarkerShape;

#[derive(Clone)]
pub struct LegendEntry {
    pub label: String,
    pub color: String,
    pub shape: LegendShape, // useful for scatter vs line
    pub dasharray: Option<String>,
    /// Outline drawn around a `Line` swatch: colour and width added on each side, as
    /// set by [`LinePlot::with_outline`](crate::plot::LinePlot::with_outline).
    /// `None` for no outline.
    pub outline: Option<(String, f64)>,
}

impl LegendEntry {
    /// An entry with a label, a colour and a swatch shape, no dash pattern and no outline.
    ///
    /// ```rust,no_run
    /// use kuva::plot::legend::{LegendEntry, LegendShape};
    ///
    /// let entries = vec![
    ///     LegendEntry::new("Control", "steelblue", LegendShape::Rect),
    ///     LegendEntry::new("Fit", "black", LegendShape::Line).with_dasharray("4 2"),
    /// ];
    /// ```
    pub fn new(label: impl Into<String>, color: impl Into<String>, shape: LegendShape) -> Self {
        Self {
            label: label.into(),
            color: color.into(),
            shape,
            dasharray: None,
            outline: None,
        }
    }

    /// Dash pattern for a `Line` swatch, in SVG `stroke-dasharray` form (`"4 2"`).
    pub fn with_dasharray(mut self, dasharray: impl Into<String>) -> Self {
        self.dasharray = Some(dasharray.into());
        self
    }

    /// Outline around a `Line` swatch: `color`, sticking out `width` pixels on each side,
    /// matching [`LinePlot::with_outline`](crate::plot::LinePlot::with_outline). A `width`
    /// that isn't positive and finite removes the outline.
    pub fn with_outline(mut self, color: impl Into<String>, width: f64) -> Self {
        self.outline = (width.is_finite() && width > 0.0).then(|| (color.into(), width));
        self
    }
}

#[derive(Clone, Copy)]
pub enum LegendShape {
    Rect,
    Line,
    Circle,
    Marker(MarkerShape),
    CircleSize(f64), // circle with explicit pixel radius; used by the size legend
}

#[derive(Clone)]
pub struct LegendGroup {
    pub title: String,
    pub entries: Vec<LegendEntry>,
}

pub struct Legend {
    pub title: Option<String>,
    pub entries: Vec<LegendEntry>,
    pub groups: Option<Vec<LegendGroup>>,
    pub position: LegendPosition,
    pub show_box: bool,
}

impl Default for Legend {
    fn default() -> Self {
        Self {
            title: None,
            entries: Vec::new(),
            groups: None,
            position: LegendPosition::default(),
            show_box: true,
        }
    }
}

#[derive(Default, Clone, Copy)]
pub enum LegendPosition {
    // Inside the plot axes area (overlay, ~8px inset from axis edges)
    InsideTopRight,
    InsideTopLeft,
    InsideBottomRight,
    InsideBottomLeft,
    InsideTopCenter,
    InsideBottomCenter,
    // Outside — right margin (default)
    #[default]
    OutsideRightTop,
    OutsideRightMiddle,
    OutsideRightBottom,
    // Outside — left margin
    OutsideLeftTop,
    OutsideLeftMiddle,
    OutsideLeftBottom,
    // Outside — top margin
    OutsideTopLeft,
    OutsideTopCenter,
    OutsideTopRight,
    // Outside — bottom margin
    OutsideBottomLeft,
    OutsideBottomCenter,
    OutsideBottomRight,
    /// Below the plot in auto-computed columns. Canvas height is extended to fit all entries.
    OutsideBottomColumns,
    // Absolute SVG canvas pixel coordinate
    Custom(f64, f64),
    // Data-space coordinate — mapped through map_x/map_y at render time
    DataCoords(f64, f64),
}

pub struct ColorBarInfo {
    pub map_fn: Arc<dyn Fn(f64) -> String + Send + Sync>,
    pub min_value: f64,
    pub max_value: f64,
    pub label: Option<String>,
    /// When set, overrides auto-generated ticks. Each entry is `(position, label)` where
    /// `position` is in `[min_value, max_value]` space.
    pub tick_labels: Option<Vec<(f64, String)>>,
    /// When set, overrides auto-generated ticks *and* `tick_labels`. Each entry is
    /// `(position, value)` where `position` is in `[min_value, max_value]` space and
    /// `value` is the data value to display; the value is formatted through the
    /// layout's colorbar tick format at render time. Use this (rather than
    /// `tick_labels`) when ticks should honour `Layout::with_colorbar_tick_format`,
    /// e.g. log/count colorbars where positions live in log space but labels are raw
    /// counts.
    pub tick_values: Option<Vec<(f64, f64)>>,
}
