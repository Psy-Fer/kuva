use crate::plot::axis_break::AxisBreak;
use crate::render::color::Color;
use crate::render::datetime::DateTimeAxis;
use crate::render::layout::{
    AxisLabelOverlap, AxisLine, ComputedLayout, Layout, TickAlign, TickFormat, TickPos,
    SUBTITLE_MUTE,
};
use crate::render::render::{Primitive, Scene, TextAnchor};
use crate::render::render_utils::{self, escape_attr};
use crate::render::text_metrics::{FontSet, FontStyle};

/// Opens a group that applies the tick-label font family, when one is set, to
/// the tick labels drawn before the matching [`end_tick_font`].
pub(crate) fn start_tick_font(scene: &mut Scene, computed: &ComputedLayout) {
    start_tick_font_family(scene, computed.tick_font_family.as_deref());
}

/// Closes the group opened by [`start_tick_font`].
pub(crate) fn end_tick_font(scene: &mut Scene, computed: &ComputedLayout) {
    end_tick_font_family(scene, computed.tick_font_family.as_deref());
}

/// [`start_tick_font`] for the composites that carry a tick family without a
/// `ComputedLayout` to read it from (the `TrackStack` genomic axis).
pub(crate) fn start_tick_font_family(scene: &mut Scene, family: Option<&str>) {
    if let Some(family) = family {
        scene.add(Primitive::GroupStart {
            transform: None,
            title: None,
            extra_attrs: Some(format!(r#"font-family="{}""#, escape_attr(family))),
        });
    }
}

/// The tick family a group opened by [`start_tick_font_family`] sets on its text
/// (its `font-family` attribute, unescaped), for backends that draw or embed
/// fonts themselves.
#[cfg_attr(not(any(feature = "png", feature = "custom_fonts")), allow(dead_code))]
pub(crate) fn tick_group_family(extra_attrs: Option<&str>) -> Option<String> {
    let attrs = extra_attrs?;
    let start = attrs.find("font-family=\"")? + "font-family=\"".len();
    let len = attrs[start..].find('"')?;
    let value = attrs[start..start + len]
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    Some(value)
}

/// Closes the group opened by [`start_tick_font_family`].
pub(crate) fn end_tick_font_family(scene: &mut Scene, family: Option<&str>) {
    if family.is_some() {
        scene.add(Primitive::GroupEnd);
    }
}

fn draw_x_tick(
    scene: &mut Scene,
    layout: &Layout,
    computed: &ComputedLayout,
    theme: &crate::render::theme::Theme,
    x: f64,
    is_minor: bool,
) {
    let tick_len = if is_minor {
        computed.tick_mark_minor
    } else {
        computed.tick_mark_major
    };
    let y_base = computed.height - computed.margin_bottom;
    let (y1, y2) = match layout.tick_align {
        TickAlign::Inside => (y_base - tick_len, y_base),
        TickAlign::Outside => (y_base, y_base + tick_len),
        TickAlign::Center => (y_base - tick_len * 0.5, y_base + tick_len * 0.5),
    };
    scene.add(Primitive::Line {
        x1: x,
        y1,
        x2: x,
        y2,
        stroke: Color::from(&theme.tick_color),
        stroke_width: computed.tick_stroke_width,
        stroke_dasharray: None,
    });
    if layout.tick_pos == TickPos::Both {
        let y_top = computed.margin_top;
        let (ty1, ty2) = match layout.tick_align {
            TickAlign::Inside => (y_top, y_top + tick_len),
            TickAlign::Outside => (y_top - tick_len, y_top),
            TickAlign::Center => (y_top - tick_len * 0.5, y_top + tick_len * 0.5),
        };
        scene.add(Primitive::Line {
            x1: x,
            y1: ty1,
            x2: x,
            y2: ty2,
            stroke: Color::from(&theme.tick_color),
            stroke_width: computed.tick_stroke_width,
            stroke_dasharray: None,
        });
    }
}

fn draw_y_tick(
    scene: &mut Scene,
    layout: &Layout,
    computed: &ComputedLayout,
    theme: &crate::render::theme::Theme,
    y: f64,
    is_minor: bool,
) {
    let tick_len = if is_minor {
        computed.tick_mark_minor
    } else {
        computed.tick_mark_major
    };
    let x_base = computed.margin_left;
    let (x1, x2) = match layout.tick_align {
        TickAlign::Inside => (x_base, x_base + tick_len),
        TickAlign::Outside => (x_base - tick_len, x_base),
        TickAlign::Center => (x_base - tick_len * 0.5, x_base + tick_len * 0.5),
    };
    scene.add(Primitive::Line {
        x1,
        y1: y,
        x2,
        y2: y,
        stroke: Color::from(&theme.tick_color),
        stroke_width: computed.tick_stroke_width,
        stroke_dasharray: None,
    });
    if layout.tick_pos == TickPos::Both && layout.y2_range.is_none() {
        let x_right = computed.width - computed.margin_right;
        let (tx1, tx2) = match layout.tick_align {
            TickAlign::Inside => (x_right - tick_len, x_right),
            TickAlign::Outside => (x_right, x_right + tick_len),
            TickAlign::Center => (x_right - tick_len * 0.5, x_right + tick_len * 0.5),
        };
        scene.add(Primitive::Line {
            x1: tx1,
            y1: y,
            x2: tx2,
            y2: y,
            stroke: Color::from(&theme.tick_color),
            stroke_width: computed.tick_stroke_width,
            stroke_dasharray: None,
        });
    }
}

/// Tracks state for x-axis label overlap handling across a tick loop.
pub(crate) struct XLabelPlacer {
    strategy: AxisLabelOverlap,
    tick_size: f64,
    /// Face the labels render in — thinning compares measured footprints, so a
    /// monospace tick family must be measured as one or labels are thinned
    /// against widths they do not have.
    style: FontStyle,
    /// The layout's fonts, which `style` is looked up in.
    fonts: FontSet,
    rotate: Option<f64>,
    last_right: f64,
    row_right: [f64; 2],
}

impl XLabelPlacer {
    pub(crate) fn new(
        strategy: AxisLabelOverlap,
        tick_size: f64,
        style: FontStyle,
        fonts: &FontSet,
        rotate: Option<f64>,
    ) -> Self {
        Self {
            strategy,
            tick_size,
            style,
            fonts: fonts.clone(),
            rotate,
            last_right: f64::NEG_INFINITY,
            row_right: [f64::NEG_INFINITY; 2],
        }
    }

    fn footprint(&self, x: f64, label: &str, anchor: &TextAnchor) -> (f64, f64) {
        let text_w = self
            .fonts
            .measure_text_width(label, self.tick_size, self.style);
        let h_extent = match self.rotate {
            Some(angle) => text_w * angle.to_radians().cos().abs(),
            None => text_w,
        };
        match anchor {
            TextAnchor::End => (x - h_extent, x),
            TextAnchor::Start => (x, x + h_extent),
            TextAnchor::Middle => (x - h_extent / 2.0, x + h_extent / 2.0),
        }
    }

    /// Returns `Some(y_offset)` to draw the label at `base_y + y_offset`, or `None` to skip it.
    pub(crate) fn place(&mut self, x: f64, label: &str, anchor: &TextAnchor) -> Option<f64> {
        const GAP: f64 = 2.0;
        match &self.strategy {
            AxisLabelOverlap::Allow => Some(0.0),
            AxisLabelOverlap::Thin => {
                let (left, right) = self.footprint(x, label, anchor);
                if left < self.last_right + GAP {
                    None
                } else {
                    self.last_right = right;
                    Some(0.0)
                }
            }
            AxisLabelOverlap::Stagger => {
                let (left, right) = self.footprint(x, label, anchor);
                // Second row sits one real line height below the first; layout.rs
                // reserves the same so the lower row never clips the axis title.
                let row_h = self.fonts.line_height(self.tick_size, FontStyle::Regular);
                for row in 0..2usize {
                    if left >= self.row_right[row] + GAP {
                        self.row_right[row] = right;
                        return Some(row as f64 * row_h);
                    }
                }
                // Both rows occupied — still draw in row 0 to never drop labels.
                self.row_right[0] = right;
                Some(0.0)
            }
        }
    }
}

/// How a major-tick list was generated — determines how to find the tick
/// that would exist one step beyond each end, for [`extend_with_phantom_ticks`].
enum TickSpacing<'a> {
    /// Additive spacing used to extrapolate linear or bin-aligned ticks.
    /// Rounding and omitted duplicate positions can change the retained gaps.
    Arithmetic(f64),
    /// Log-scale ticks following the `[1, 2, 5] × 10^n` (or pure `10^n`)
    /// pattern selected by [`render_utils::log_multipliers`] for this span.
    Log { min: f64, max: f64 },
    /// Calendar-based ticks (one per day/week/month/... via [`DateTimeAxis`]).
    Calendar(&'a DateTimeAxis),
}

/// Extend a major-tick list with the tick that would exist one step beyond
/// each end, so [`render_utils::generate_minor_ticks`] also fills the
/// leading/trailing partial interval when the axis range doesn't stop on a
/// major tick. Ticks beyond the axis range are dropped by the caller after
/// minor generation.
///
/// Rather than extrapolating from the ratio/step of the outermost tick pair
/// (which breaks for log's non-constant `1,2,5` decade pattern and for
/// calendar units with irregular month/year lengths), this asks the same
/// rule that generated `ticks` for its actual next/previous value.
fn extend_with_phantom_ticks(ticks: &[f64], spacing: &TickSpacing) -> Vec<f64> {
    let (Some(&first), Some(&last)) = (ticks.first(), ticks.last()) else {
        return ticks.to_vec();
    };
    let (lo, hi) = match spacing {
        TickSpacing::Arithmetic(step) => (first - step, last + step),
        TickSpacing::Log { min, max } => {
            let multipliers = render_utils::log_multipliers(*min, *max);
            (
                render_utils::log_tick_before(first, multipliers),
                render_utils::log_tick_after(last, multipliers),
            )
        }
        TickSpacing::Calendar(dt) => (dt.tick_before(first), dt.tick_after(last)),
    };
    let mut out = Vec::with_capacity(ticks.len() + 2);
    out.push(lo);
    out.extend_from_slice(ticks);
    out.push(hi);
    out
}

/// Generate the minor-tick positions for one axis: extend `ticks` with the
/// phantom ends described by `spacing`, subdivide, then drop anything outside
/// the real axis `range`. Shared by both the x-axis and y-axis call sites so
/// they can't drift apart the way `resolve_axis_range` had to fix separately
/// for the x/y/y2 range-selection chains.
fn compute_minor_ticks(
    ticks: &[f64],
    spacing: &TickSpacing,
    range: (f64, f64),
    subdivisions: u32,
) -> Vec<f64> {
    // Aligned endpoints have no partial interval that needs a phantom tick.
    let extended;
    let majors = if ticks.first() == Some(&range.0) && ticks.last() == Some(&range.1) {
        ticks
    } else {
        extended = extend_with_phantom_ticks(ticks, spacing);
        &extended
    };
    render_utils::generate_minor_ticks(majors, subdivisions)
        .into_iter()
        .filter(|t| *t >= range.0 && *t <= range.1)
        .collect()
}

/// The sub-interval count nearest `n` that splits a major step into whole
/// numbers: the step's divisors are the candidate counts, and a tie goes to the
/// finer one. `None` (no minor ticks) when the step isn't a whole number of at
/// least 2, or is too large to factor quickly.
fn integer_subdivisions(step: f64, n: u32) -> Option<u32> {
    let rounded = step.round();
    if !(2.0..=1e12).contains(&rounded) || (step - rounded).abs() > 1e-9 * rounded {
        return None;
    }
    let s = rounded as u64;
    let target = n as u64;
    let mut best: Option<u64> = None;
    let mut consider = |c: u64| {
        if c < 2 || c > u32::MAX as u64 {
            return;
        }
        let better = match best {
            None => true,
            Some(b) => {
                let (dc, db) = (c.abs_diff(target), b.abs_diff(target));
                dc < db || (dc == db && c > b)
            }
        };
        if better {
            best = Some(c);
        }
    };
    let mut d = 1u64;
    while d * d <= s {
        if s.is_multiple_of(d) {
            consider(d);
            consider(s / d);
        }
        d += 1;
    }
    best.map(|c| c as u32)
}

/// Minor ticks for a log axis whose major ticks were given by hand: `n`
/// subdivisions of each decade (`9` marks 2 to 9 times each power of ten),
/// leaving out any that sit on a major tick.
fn decade_minor_ticks(range: (f64, f64), majors: &[f64], n: u32) -> Vec<f64> {
    let (lo, hi) = (range.0.min(range.1), range.0.max(range.1));
    if !(lo > 0.0 && hi.is_finite()) {
        return Vec::new();
    }
    let (lo_e, hi_e) = (lo.log10().floor() as i32, hi.log10().ceil() as i32);
    // f64 spans about 630 decades; anything wider is not a real axis.
    if hi_e.saturating_sub(lo_e) > 700 {
        return Vec::new();
    }
    let decades: Vec<f64> = (lo_e..=hi_e).map(|e| 10f64.powi(e)).collect();
    let on_major = |v: f64| majors.iter().any(|m| (m - v).abs() <= m.abs() * 1e-9);
    compute_minor_ticks(&decades, &TickSpacing::Log { min: lo, max: hi }, range, n)
        .into_iter()
        .filter(|v| !on_major(*v))
        .collect()
}

/// Estimate arithmetic spacing from the first two distinct tick positions,
/// falling back to `fallback` when there aren't enough ticks. Rounding and
/// omitted unrepresentable positions can change the observed spacing.
fn arithmetic_step(ticks: &[f64], fallback: impl FnOnce() -> f64) -> f64 {
    if ticks.len() >= 2 {
        ticks[1] - ticks[0]
    } else {
        fallback()
    }
}

/// Resolve one axis's major-tick list, tagged with how it was generated
/// (`TickSpacing`) so minor-tick extrapolation can later ask the same rule
/// for the tick that would exist just past each end. Shared by the x-axis
/// and y-axis call sites in `add_axes_and_grid` so they can't independently
/// drift out of sync — `bin_width` is `None` for y, which has no histogram
/// binning concept.
#[allow(clippy::too_many_arguments)]
fn resolve_axis_ticks<'a>(
    range: (f64, f64),
    tick_values: Option<&[f64]>,
    tick_step: Option<f64>,
    bin_width: Option<f64>,
    datetime: Option<&'a DateTimeAxis>,
    log: bool,
    target_ticks: usize,
) -> (Vec<f64>, TickSpacing<'a>) {
    if let Some(values) = tick_values {
        // Explicit positions. Minor ticks subdivide the gaps between them; the
        // spacing only matters past an end that isn't on a given tick.
        let ticks = render_utils::explicit_ticks(values, range, log);
        let spacing = if log {
            TickSpacing::Log {
                min: range.0,
                max: range.1,
            }
        } else {
            TickSpacing::Arithmetic(arithmetic_step(&ticks, || {
                render_utils::compute_tick_step(range.0, range.1, target_ticks)
            }))
        };
        (ticks, spacing)
    } else if let Some(step) = tick_step {
        (
            render_utils::generate_ticks_with_step(range.0, range.1, step),
            TickSpacing::Arithmetic(step),
        )
    } else if let Some(bw) = bin_width {
        let ticks = render_utils::generate_ticks_bin_aligned(range.0, range.1, bw, target_ticks);
        let step = arithmetic_step(&ticks, || bw);
        (ticks, TickSpacing::Arithmetic(step))
    } else if let Some(dt) = datetime {
        (
            dt.generate_ticks(range.0, range.1),
            TickSpacing::Calendar(dt),
        )
    } else if log {
        (
            render_utils::generate_ticks_log(range.0, range.1),
            TickSpacing::Log {
                min: range.0,
                max: range.1,
            },
        )
    } else {
        let ticks = render_utils::generate_ticks(range.0, range.1, target_ticks);
        let step = arithmetic_step(&ticks, || {
            render_utils::compute_tick_step(range.0, range.1, target_ticks)
        });
        (ticks, TickSpacing::Arithmetic(step))
    }
}

pub fn add_axes_and_grid(scene: &mut Scene, computed: &ComputedLayout, layout: &Layout) {
    let map_x = |x| computed.map_x(x);
    let map_y = |y| computed.map_y(y);

    let theme = &computed.theme;

    // Always compute tick positions for grid lines, tagged with how they were
    // generated so minor-tick extrapolation below can ask the same rule for
    // the tick that would exist just past each end (see `TickSpacing`).
    let (x_ticks, x_spacing) = resolve_axis_ticks(
        computed.x_range,
        computed.x_tick_values.as_deref(),
        computed.x_tick_step,
        computed.x_bin_width,
        layout.x_datetime.as_ref(),
        layout.log_x,
        computed.x_ticks,
    );
    let (y_ticks, y_spacing) = resolve_axis_ticks(
        computed.y_range,
        computed.y_tick_values.as_deref(),
        computed.y_tick_step,
        None,
        layout.y_datetime.as_ref(),
        layout.log_y,
        computed.y_ticks,
    );
    // A broken axis gets its own ticks per segment (so a short segment is
    // not left with a single tick), or just drops the ticks inside the gap
    // when the ticks came from an explicit step, a calendar or a log rule.
    let (mut x_ticks, x_spacing, x_broken) = break_ticks(
        x_ticks,
        x_spacing,
        computed.x_break,
        computed.x_range,
        computed.x_tick_step.is_none()
            && computed.x_tick_values.is_none()
            && computed.x_bin_width.is_none()
            && layout.x_datetime.is_none()
            && !layout.log_x,
        computed.x_ticks,
    );
    let (mut y_ticks, y_spacing, y_broken) = break_ticks(
        y_ticks,
        y_spacing,
        computed.y_break,
        computed.y_range,
        computed.y_tick_step.is_none()
            && computed.y_tick_values.is_none()
            && layout.y_datetime.is_none()
            && !layout.log_y,
        computed.y_ticks,
    );
    // A tick label right at a gap edge would sit under the break mark.
    let edge_px = computed.tick_size as f64 * 0.6;
    if let Some(b) = computed.x_break_px {
        x_ticks.retain(|t| {
            let px = map_x(*t);
            (px - b.lo_px).abs() > edge_px && (px - b.hi_px).abs() > edge_px
        });
    }
    if let Some(b) = computed.y_break_px {
        y_ticks.retain(|t| {
            let py = map_y(*t);
            (py - b.lo_px).abs() > edge_px && (py - b.hi_px).abs() > edge_px
        });
    }
    // Labels per axis at once, so `Auto` can size decimals to the tick spacing.
    let x_tick_labels = computed.x_tick_format.format_ticks(&x_ticks);
    let y_tick_labels = computed.y_tick_format.format_ticks(&y_ticks);

    // Generate minors as if one more major existed just beyond each end so the
    // bands past the outer majors get filled, then drop any that fall outside the
    // axis range. The filtered lists feed both the gridlines and the tick marks.
    // On a broken axis each segment extrapolates with its own step.
    // A log axis with hand-picked ticks (20, 50, 100, ...) takes its minors from
    // the decades instead, so `9` still marks 2 to 9 in each decade.
    // `x_integer_minor_ticks` changes the count so minors land on whole numbers,
    // from the main tick step (a broken axis uses it for both segments).
    let x_minor_n = match (computed.x_minor_ticks, &x_spacing) {
        (Some(n), TickSpacing::Arithmetic(step))
            if layout.x_integer_minor_ticks && !layout.log_x && layout.x_datetime.is_none() =>
        {
            integer_subdivisions(*step, n)
        }
        (n, _) => n,
    };
    let x_minor = if layout.x_categories.is_none() {
        x_minor_n.map(|n| {
            if layout.log_x && computed.x_tick_values.is_some() {
                decade_minor_ticks(computed.x_range, &x_ticks, n)
            } else {
                minor_ticks_for(
                    &x_ticks,
                    &x_spacing,
                    x_broken.as_ref(),
                    computed.x_break,
                    computed.x_range,
                    n,
                )
            }
        })
    } else {
        None
    };
    let y_minor = if layout.y_categories.is_none() {
        computed.y_minor_ticks.map(|n| {
            if layout.log_y && computed.y_tick_values.is_some() {
                decade_minor_ticks(computed.y_range, &y_ticks, n)
            } else {
                minor_ticks_for(
                    &y_ticks,
                    &y_spacing,
                    y_broken.as_ref(),
                    computed.y_break,
                    computed.y_range,
                    n,
                )
            }
        })
    } else {
        None
    };

    // Draw minor gridlines (before major so major renders on top).
    // Minor ticks leave out the major positions. When the major grid is off
    // (`with_show_grid(false)`, or plots that turn it off such as brick and
    // horizon), draw minor lines there too, so the minor grid has no hole at
    // each major tick. The line on the axis itself is skipped, as for major lines.
    if computed.show_minor_grid {
        let fill_majors = !layout.show_grid;
        if let Some(ref mx) = x_minor {
            let x_axis_edge = computed.margin_left;
            let majors = x_ticks.iter().filter(|&&tx| {
                fill_majors
                    && (layout.log_x
                        || layout.x_datetime.is_some()
                        || (map_x(tx) - x_axis_edge).abs() >= 1.0)
            });
            for tx in mx.iter().chain(majors) {
                let x = map_x(*tx);
                scene.add(Primitive::Line {
                    x1: x,
                    y1: computed.margin_top,
                    x2: x,
                    y2: computed.height - computed.margin_bottom,
                    stroke: Color::from(&theme.grid_color),
                    stroke_width: computed.grid_stroke_width * 0.5,
                    stroke_dasharray: None,
                });
            }
        }
        if let Some(ref my) = y_minor {
            let y_axis_edge = computed.height - computed.margin_bottom;
            let majors = y_ticks.iter().filter(|&&ty| {
                fill_majors
                    && (layout.log_y
                        || layout.y_datetime.is_some()
                        || (map_y(ty) - y_axis_edge).abs() >= 1.0)
            });
            for ty in my.iter().chain(majors) {
                let y = map_y(*ty);
                scene.add(Primitive::Line {
                    x1: computed.margin_left,
                    y1: y,
                    x2: computed.width - computed.margin_right,
                    y2: y,
                    stroke: Color::from(&theme.grid_color),
                    stroke_width: computed.grid_stroke_width * 0.5,
                    stroke_dasharray: None,
                });
            }
        }
    }

    // Draw grid lines (always, regardless of suppress flags)
    if layout.show_grid {
        // Vertical grid lines (skip for category x-axes like boxplot, bar, violin)
        if layout.x_categories.is_none() {
            let x_axis_edge = computed.margin_left;
            for tx in x_ticks.iter() {
                // Skip gridlines that land on (or within 1 px of) the y-axis line —
                // they would be invisible under the axis stroke.  Use pixel proximity
                // instead of `i == 0` so that equal_aspect-expanded ranges still draw
                // all interior ticks correctly.
                if !layout.log_x
                    && layout.x_datetime.is_none()
                    && (map_x(*tx) - x_axis_edge).abs() < 1.0
                {
                    continue;
                }
                let x = map_x(*tx);
                scene.add(Primitive::Line {
                    x1: x,
                    y1: computed.margin_top,
                    x2: x,
                    y2: computed.height - computed.margin_bottom,
                    stroke: Color::from(&theme.grid_color),
                    stroke_width: computed.grid_stroke_width,
                    stroke_dasharray: None,
                });
            }
        }
        // Horizontal grid lines (draw when y-axis is numeric)
        if layout.y_categories.is_none() {
            let y_axis_edge = computed.height - computed.margin_bottom;
            for ty in y_ticks.iter() {
                // Same proximity check for the x-axis edge.
                if !layout.log_y
                    && layout.y_datetime.is_none()
                    && (map_y(*ty) - y_axis_edge).abs() < 1.0
                {
                    continue;
                }
                let y = map_y(*ty);
                scene.add(Primitive::Line {
                    x1: computed.margin_left,
                    y1: y,
                    x2: computed.width - computed.margin_right,
                    y2: y,
                    stroke: Color::from(&theme.grid_color),
                    stroke_width: computed.grid_stroke_width,
                    stroke_dasharray: None,
                });
            }
        }
    }

    // Draw axes on top of grid lines so grid never bleeds over the axis borders.
    // A broken axis is drawn in two segments with slanted marks at the gap.
    add_x_axis_line(scene, computed, computed.height - computed.margin_bottom);
    add_y_axis_line(scene, computed, computed.margin_left);

    // Draw tick marks and labels
    start_tick_font(scene, computed);
    if let Some(categories) = &layout.y_categories {
        if !layout.suppress_y_ticks {
            for (i, label) in categories.iter().enumerate() {
                // Explicit positions win: brick rows with CIGAR bars are not
                // on a uniform pitch, so `i + 1.0` would drift from the rows.
                let y_val = layout
                    .y_category_positions
                    .as_ref()
                    .and_then(|p| p.get(i).copied())
                    .unwrap_or(i as f64 + 1.0);
                let y_pos = computed.map_y(y_val);

                scene.add(Primitive::Text {
                    x: computed.margin_left - computed.tick_label_margin,
                    y: y_pos
                        + computed
                            .fonts
                            .center_offset(computed.tick_size as f64, FontStyle::Regular),
                    content: label.clone(),
                    size: computed.tick_size,
                    anchor: TextAnchor::End,
                    rotate: None,
                    bold: false,
                    color: None,
                });

                draw_y_tick(scene, layout, computed, theme, y_pos, false);
            }
        }
        if !layout.suppress_x_ticks {
            if let Some(x_cats) = &layout.x_categories {
                // Both x and y are category axes (e.g. DotPlot): draw x category labels
                let mut placer = XLabelPlacer::new(
                    computed.x_label_overlap.clone(),
                    computed.tick_size as f64,
                    FontStyle::Tick,
                    &computed.fonts,
                    layout.x_tick_rotate,
                );
                for (i, label) in x_cats.iter().enumerate() {
                    let x_val = i as f64 + 1.0;
                    let x_pos = computed.map_x(x_val);
                    let (anchor, rotate) = match layout.x_tick_rotate {
                        Some(angle) if angle < 0.0 => (TextAnchor::End, Some(angle)),
                        Some(angle) => (TextAnchor::Start, Some(angle)),
                        None => (TextAnchor::Middle, None),
                    };
                    let base_y = computed.height - computed.margin_bottom
                        + computed.tick_mark_major
                        + computed
                            .fonts
                            .ascent(computed.tick_size as f64, FontStyle::Regular);
                    if let Some(y_off) = placer.place(x_pos, label, &anchor) {
                        scene.add(Primitive::Text {
                            x: x_pos,
                            y: base_y + y_off,
                            content: label.clone(),
                            size: computed.tick_size,
                            anchor,
                            rotate,
                            bold: false,
                            color: None,
                        });
                    }

                    draw_x_tick(scene, layout, computed, theme, x_pos, false);
                }
            } else {
                let mut placer = XLabelPlacer::new(
                    computed.x_label_overlap.clone(),
                    computed.tick_size as f64,
                    FontStyle::Tick,
                    &computed.fonts,
                    layout.x_tick_rotate,
                );
                for (tx, auto_label) in x_ticks.iter().zip(&x_tick_labels) {
                    let x = map_x(*tx);

                    draw_x_tick(scene, layout, computed, theme, x, false);

                    let label = if let Some(ref dt) = layout.x_datetime {
                        dt.format_tick(*tx)
                    } else if layout.log_x && matches!(computed.x_tick_format, TickFormat::Auto) {
                        render_utils::format_log_tick(*tx)
                    } else {
                        auto_label.clone()
                    };
                    let (anchor, rotate) = match layout.x_tick_rotate {
                        Some(angle) => (TextAnchor::End, Some(angle)),
                        None => (TextAnchor::Middle, None),
                    };
                    let base_y = computed.height - computed.margin_bottom
                        + computed.tick_mark_major
                        + computed
                            .fonts
                            .ascent(computed.tick_size as f64, FontStyle::Regular);
                    if let Some(y_off) = placer.place(x, &label, &anchor) {
                        scene.add(Primitive::Text {
                            x,
                            y: base_y + y_off,
                            content: label,
                            size: computed.tick_size,
                            anchor,
                            rotate,
                            bold: false,
                            color: None,
                        });
                    }
                }
            }
        }
    } else if let Some(categories) = &layout.x_categories {
        if !layout.suppress_x_ticks {
            let mut placer = XLabelPlacer::new(
                computed.x_label_overlap.clone(),
                computed.tick_size as f64,
                FontStyle::Tick,
                &computed.fonts,
                layout.x_tick_rotate,
            );
            for (i, label) in categories.iter().enumerate() {
                let x_val = i as f64 + 1.0;
                let x_pos = computed.map_x(x_val);
                let (anchor, rotate) = match layout.x_tick_rotate {
                    Some(angle) if angle < 0.0 => (TextAnchor::End, Some(angle)),
                    Some(angle) => (TextAnchor::Start, Some(angle)),
                    None => (TextAnchor::Middle, None),
                };
                let base_y = computed.height - computed.margin_bottom
                    + computed.tick_mark_major
                    + computed
                        .fonts
                        .ascent(computed.tick_size as f64, FontStyle::Regular);
                if let Some(y_off) = placer.place(x_pos, label, &anchor) {
                    scene.add(Primitive::Text {
                        x: x_pos,
                        y: base_y + y_off,
                        content: label.clone(),
                        size: computed.tick_size,
                        anchor,
                        rotate,
                        bold: false,
                        color: None,
                    });
                }

                draw_x_tick(scene, layout, computed, theme, x_pos, false);
            }
        }

        if !layout.suppress_y_ticks {
            for (ty, auto_label) in y_ticks.iter().zip(&y_tick_labels) {
                let y = map_y(*ty);
                draw_y_tick(scene, layout, computed, theme, y, false);

                let label = if let Some(ref dt) = layout.y_datetime {
                    dt.format_tick(*ty)
                } else if layout.log_y && matches!(computed.y_tick_format, TickFormat::Auto) {
                    render_utils::format_log_tick(*ty)
                } else {
                    auto_label.clone()
                };
                scene.add(Primitive::Text {
                    x: computed.margin_left - computed.tick_label_margin,
                    y: y + computed
                        .fonts
                        .center_offset(computed.tick_size as f64, FontStyle::Regular),
                    content: label,
                    size: computed.tick_size,
                    anchor: TextAnchor::End,
                    rotate: None,
                    bold: false,
                    color: None,
                });
            }
        }
    }
    // regular axes
    else {
        if !layout.suppress_x_ticks {
            let mut placer = XLabelPlacer::new(
                computed.x_label_overlap.clone(),
                computed.tick_size as f64,
                FontStyle::Tick,
                &computed.fonts,
                layout.x_tick_rotate,
            );
            for (tx, auto_label) in x_ticks.iter().zip(&x_tick_labels) {
                let x = map_x(*tx);

                draw_x_tick(scene, layout, computed, theme, x, false);

                let label = if let Some(ref dt) = layout.x_datetime {
                    dt.format_tick(*tx)
                } else if layout.log_x && matches!(computed.x_tick_format, TickFormat::Auto) {
                    render_utils::format_log_tick(*tx)
                } else {
                    auto_label.clone()
                };
                let (anchor, rotate) = match layout.x_tick_rotate {
                    Some(angle) if angle < 0.0 => (TextAnchor::End, Some(angle)),
                    Some(angle) => (TextAnchor::Start, Some(angle)),
                    None => (TextAnchor::Middle, None),
                };
                let base_y = computed.height - computed.margin_bottom
                    + computed.tick_mark_major
                    + computed
                        .fonts
                        .ascent(computed.tick_size as f64, FontStyle::Regular);
                if let Some(y_off) = placer.place(x, &label, &anchor) {
                    scene.add(Primitive::Text {
                        x,
                        y: base_y + y_off,
                        content: label,
                        size: computed.tick_size,
                        anchor,
                        rotate,
                        bold: false,
                        color: None,
                    });
                }
            }
        }

        if !layout.suppress_y_ticks {
            for (ty, auto_label) in y_ticks.iter().zip(&y_tick_labels) {
                let y = map_y(*ty);

                draw_y_tick(scene, layout, computed, theme, y, false);

                let label = if let Some(ref dt) = layout.y_datetime {
                    dt.format_tick(*ty)
                } else if layout.log_y && matches!(computed.y_tick_format, TickFormat::Auto) {
                    render_utils::format_log_tick(*ty)
                } else {
                    auto_label.clone()
                };
                scene.add(Primitive::Text {
                    x: computed.margin_left - computed.tick_label_margin,
                    y: y + computed
                        .fonts
                        .center_offset(computed.tick_size as f64, FontStyle::Regular),
                    content: label,
                    size: computed.tick_size,
                    anchor: TextAnchor::End,
                    rotate: None,
                    bold: false,
                    color: None,
                });
            }
        }
    }

    // Minor tick marks (no label) for any numeric axis, including the value axis
    // of categorical plots.
    if !layout.suppress_x_ticks {
        if let Some(ref mx) = x_minor {
            for tx in mx {
                let x = map_x(*tx);
                draw_x_tick(scene, layout, computed, theme, x, true);
            }
        }
    }
    if !layout.suppress_y_ticks {
        if let Some(ref my) = y_minor {
            for ty in my {
                let y = map_y(*ty);
                draw_y_tick(scene, layout, computed, theme, y, true);
            }
        }
    }
    end_tick_font(scene, computed);

    if layout.axis_line == AxisLine::Box || layout.tick_pos == TickPos::Both {
        // Top axis
        add_x_axis_line(scene, computed, computed.margin_top);

        // Right axis (drawn here only if y2 axis is NOT present)
        if layout.y2_range.is_none() {
            add_y_axis_line(scene, computed, computed.width - computed.margin_right);
        }
    }
}

/// Per-segment tick data for a broken axis with automatic ticks, kept so
/// minor ticks can extrapolate each segment with its own step.
struct BrokenTicks {
    lower: Vec<f64>,
    lower_step: f64,
    upper: Vec<f64>,
    upper_step: f64,
}

/// Ticks for a possibly broken axis. With `auto` ticks each segment gets its
/// own clean step, budgeted by its pixel share (at least two ticks each);
/// otherwise the given ticks are kept minus those inside the gap.
fn break_ticks<'a>(
    ticks: Vec<f64>,
    spacing: TickSpacing<'a>,
    brk: Option<AxisBreak>,
    range: (f64, f64),
    auto: bool,
    target: usize,
) -> (Vec<f64>, TickSpacing<'a>, Option<BrokenTicks>) {
    let Some(b) = brk else {
        return (ticks, spacing, None);
    };
    if !auto {
        return (
            ticks.into_iter().filter(|t| !b.contains(*t)).collect(),
            spacing,
            None,
        );
    }
    let before = b.share_before(range);
    let budget = |frac: f64| ((target as f64 * frac).round() as usize).max(2);
    let (n_lo, n_hi) = (budget(before), budget(1.0 - before));
    let lower = render_utils::generate_ticks(range.0, b.lo, n_lo);
    let upper = render_utils::generate_ticks(b.hi, range.1, n_hi);
    let lower_step = arithmetic_step(&lower, || {
        render_utils::compute_tick_step(range.0, b.lo, n_lo)
    });
    let upper_step = arithmetic_step(&upper, || {
        render_utils::compute_tick_step(b.hi, range.1, n_hi)
    });
    let mut all = lower.clone();
    all.extend(upper.iter().copied());
    all.retain(|t| !b.contains(*t));
    (
        all,
        TickSpacing::Arithmetic(lower_step),
        Some(BrokenTicks {
            lower,
            lower_step,
            upper,
            upper_step,
        }),
    )
}

/// Minor ticks for an axis that may be broken: per segment with that
/// segment's own step when the majors were generated per segment, otherwise
/// over the whole range minus the gap.
fn minor_ticks_for(
    ticks: &[f64],
    spacing: &TickSpacing,
    broken: Option<&BrokenTicks>,
    brk: Option<AxisBreak>,
    range: (f64, f64),
    n: u32,
) -> Vec<f64> {
    match (broken, brk) {
        (Some(bt), Some(b)) => {
            let mut m = compute_minor_ticks(
                &bt.lower,
                &TickSpacing::Arithmetic(bt.lower_step),
                (range.0, b.lo),
                n,
            );
            m.extend(compute_minor_ticks(
                &bt.upper,
                &TickSpacing::Arithmetic(bt.upper_step),
                (b.hi, range.1),
                n,
            ));
            m
        }
        (None, Some(b)) => {
            let mut m = compute_minor_ticks(ticks, spacing, range, n);
            m.retain(|t| !b.contains(*t));
            m
        }
        (_, None) => compute_minor_ticks(ticks, spacing, range, n),
    }
}

fn axis_segment(scene: &mut Scene, computed: &ComputedLayout, x1: f64, y1: f64, x2: f64, y2: f64) {
    scene.add(Primitive::Line {
        x1,
        y1,
        x2,
        y2,
        stroke: Color::from(&computed.theme.axis_color),
        stroke_width: computed.axis_line_width,
        stroke_dasharray: None,
    });
}

/// Slanted break mark across an axis line at one gap edge: a short `/`
/// centred on the line, the usual broken-axis glyph.
fn break_mark(scene: &mut Scene, computed: &ComputedLayout, x: f64, y: f64, vertical_axis: bool) {
    let m = computed.tick_mark_major.max(4.0);
    let (x1, y1, x2, y2) = if vertical_axis {
        (x - m, y + m * 0.5, x + m, y - m * 0.5)
    } else {
        (x - m * 0.5, y + m, x + m * 0.5, y - m)
    };
    scene.add(Primitive::Line {
        x1,
        y1,
        x2,
        y2,
        stroke: Color::from(&computed.theme.axis_color),
        stroke_width: computed.axis_line_width,
        stroke_dasharray: None,
    });
}

/// Horizontal axis line at pixel `y`, split around an x break.
fn add_x_axis_line(scene: &mut Scene, computed: &ComputedLayout, y: f64) {
    let (left, right) = (computed.margin_left, computed.width - computed.margin_right);
    match computed.x_break_px {
        Some(b) => {
            axis_segment(scene, computed, left, y, b.lo_px, y);
            axis_segment(scene, computed, b.hi_px, y, right, y);
            if computed.x_break.is_some_and(|xb| xb.marks) {
                break_mark(scene, computed, b.lo_px, y, false);
                break_mark(scene, computed, b.hi_px, y, false);
            }
        }
        None => axis_segment(scene, computed, left, y, right, y),
    }
}

/// Vertical axis line at pixel `x`, split around a y break.
fn add_y_axis_line(scene: &mut Scene, computed: &ComputedLayout, x: f64) {
    let (top, bottom) = (
        computed.margin_top,
        computed.height - computed.margin_bottom,
    );
    match computed.y_break_px {
        Some(b) => {
            axis_segment(scene, computed, x, bottom, x, b.lo_px);
            axis_segment(scene, computed, x, b.hi_px, x, top);
            if computed.y_break.is_some_and(|yb| yb.marks) {
                break_mark(scene, computed, x, b.lo_px, true);
                break_mark(scene, computed, x, b.hi_px, true);
            }
        }
        None => axis_segment(scene, computed, x, top, x, bottom),
    }
}

/// Hide whatever crosses an axis gap: a band in the canvas background colour
/// over the plot area between the gap edges, drawn after the data and
/// annotations. On a transparent canvas (`background_color == None`) there
/// is nothing to paint with, so the gap is left unmasked.
pub fn add_axis_break_cover(scene: &mut Scene, computed: &ComputedLayout) {
    if computed.x_break_px.is_none() && computed.y_break_px.is_none() {
        return;
    }
    let Some(fill) = scene.background_color.clone() else {
        return;
    };
    let (left, right) = (computed.margin_left, computed.width - computed.margin_right);
    let (top, bottom) = (
        computed.margin_top,
        computed.height - computed.margin_bottom,
    );
    if let Some(b) = computed.y_break_px {
        scene.add(Primitive::Rect {
            x: left,
            y: b.hi_px,
            width: right - left,
            height: b.lo_px - b.hi_px,
            fill: Color::from(&fill),
            stroke: None,
            stroke_width: None,
            opacity: None,
        });
    }
    if let Some(b) = computed.x_break_px {
        scene.add(Primitive::Rect {
            x: b.lo_px,
            y: top,
            width: b.hi_px - b.lo_px,
            height: bottom - top,
            fill: Color::from(&fill),
            stroke: None,
            stroke_width: None,
            opacity: None,
        });
    }
}

pub fn add_y2_axis(scene: &mut Scene, computed: &ComputedLayout, layout: &Layout) {
    let Some((y2_min, y2_max)) = computed.y2_range else {
        return;
    };
    let theme = &computed.theme;
    let axis_x = computed.width - computed.margin_right;

    // Right y-axis line
    scene.add(Primitive::Line {
        x1: axis_x,
        y1: computed.margin_top,
        x2: axis_x,
        y2: computed.height - computed.margin_bottom,
        stroke: Color::from(&theme.axis_color),
        stroke_width: computed.axis_line_width,
        stroke_dasharray: None,
    });

    if layout.suppress_y2_ticks {
        return;
    }

    let y2_ticks = if layout.log_y2 {
        render_utils::generate_ticks_log(y2_min, y2_max)
    } else {
        render_utils::generate_ticks(y2_min, y2_max, computed.y_ticks)
    };

    let y2_tick_labels = computed.y2_tick_format.format_ticks(&y2_ticks);
    start_tick_font(scene, computed);
    for (ty, auto_label) in y2_ticks.iter().zip(&y2_tick_labels) {
        let y = computed.map_y2(*ty);

        let (tx1, tx2) = match layout.tick_align {
            TickAlign::Inside => (axis_x - computed.tick_mark_major, axis_x),
            TickAlign::Outside => (axis_x, axis_x + computed.tick_mark_major),
            TickAlign::Center => (
                axis_x - computed.tick_mark_major * 0.5,
                axis_x + computed.tick_mark_major * 0.5,
            ),
        };

        scene.add(Primitive::Line {
            x1: tx1,
            y1: y,
            x2: tx2,
            y2: y,
            stroke: Color::from(&theme.tick_color),
            stroke_width: computed.tick_stroke_width,
            stroke_dasharray: None,
        });

        let label = if layout.log_y2 && matches!(computed.y2_tick_format, TickFormat::Auto) {
            render_utils::format_log_tick(*ty)
        } else {
            auto_label.clone()
        };
        scene.add(Primitive::Text {
            x: axis_x + computed.tick_label_margin,
            y: y + computed
                .fonts
                .center_offset(computed.tick_size as f64, FontStyle::Regular),
            content: label,
            size: computed.tick_size,
            anchor: TextAnchor::Start,
            rotate: None,
            bold: false,
            color: None,
        });
    }
    end_tick_font(scene, computed);

    if let Some(ref label) = layout.y2_label {
        let lines = render_utils::wrap_or_single(label, computed.y2_label_wrap);
        let ls = computed.label_size as f64;
        let lh = computed.fonts.line_height(ls, FontStyle::Regular);
        let (dx, dy) = layout.y2_label_offset;
        // Base x for the rightmost (first) line; additional lines shift left.
        let base_x = axis_x + computed.y2_axis_width - ls * 0.5 + dx;
        let base_y = computed.margin_top + computed.plot_height() / 2.0 + dy;
        for (i, line) in lines.iter().enumerate() {
            scene.add(Primitive::Text {
                x: base_x - i as f64 * lh,
                y: base_y,
                content: line.clone(),
                size: computed.label_size,
                anchor: TextAnchor::Middle,
                rotate: Some(90.0),
                bold: false,
                color: None,
            });
        }
    }
}

/// Draws the secondary X-axis on top of the plot, mirroring [`add_y2_axis`] (which
/// draws the secondary Y-axis on the right) — used by horizontal `ParetoPlot` for
/// its cumulative-% line, since horizontal mode puts categories on Y and values on
/// X, so the cumulative line needs its own X-axis rather than the Y-based `y2`.
pub fn add_x2_axis(scene: &mut Scene, computed: &ComputedLayout, layout: &Layout) {
    let Some((x2_min, x2_max)) = computed.x2_range else {
        return;
    };
    let theme = &computed.theme;
    let axis_y = computed.margin_top;

    // Top x-axis line
    scene.add(Primitive::Line {
        x1: computed.margin_left,
        y1: axis_y,
        x2: computed.width - computed.margin_right,
        y2: axis_y,
        stroke: Color::from(&theme.axis_color),
        stroke_width: computed.axis_line_width,
        stroke_dasharray: None,
    });

    if layout.suppress_x2_ticks {
        return;
    }

    let x2_ticks = if layout.log_x2 {
        render_utils::generate_ticks_log(x2_min, x2_max)
    } else {
        render_utils::generate_ticks(x2_min, x2_max, computed.x_ticks)
    };

    let x2_tick_labels = computed.x2_tick_format.format_ticks(&x2_ticks);
    start_tick_font(scene, computed);
    for (tx, auto_label) in x2_ticks.iter().zip(&x2_tick_labels) {
        let x = computed.map_x2(*tx);

        let (ty1, ty2) = match layout.tick_align {
            TickAlign::Inside => (axis_y, axis_y + computed.tick_mark_major),
            TickAlign::Outside => (axis_y - computed.tick_mark_major, axis_y),
            TickAlign::Center => (
                axis_y - computed.tick_mark_major * 0.5,
                axis_y + computed.tick_mark_major * 0.5,
            ),
        };

        scene.add(Primitive::Line {
            x1: x,
            y1: ty1,
            x2: x,
            y2: ty2,
            stroke: Color::from(&theme.tick_color),
            stroke_width: computed.tick_stroke_width,
            stroke_dasharray: None,
        });

        let label = if layout.log_x2 && matches!(computed.x2_tick_format, TickFormat::Auto) {
            render_utils::format_log_tick(*tx)
        } else {
            auto_label.clone()
        };
        scene.add(Primitive::Text {
            x,
            y: axis_y - computed.tick_label_margin,
            content: label,
            size: computed.tick_size,
            anchor: TextAnchor::Middle,
            rotate: None,
            bold: false,
            color: None,
        });
    }
    end_tick_font(scene, computed);

    if let Some(ref label) = layout.x2_label {
        let lines = render_utils::wrap_or_single(label, computed.x2_label_wrap);
        let ls = computed.label_size as f64;
        let lh = computed.fonts.line_height(ls, FontStyle::Regular);
        let (dx, dy) = layout.x2_label_offset;
        let base_x = computed.margin_left + computed.plot_width() / 2.0 + dx;
        let base_y = axis_y - computed.x2_axis_height + ls * 0.5 + dy;
        for (i, line) in lines.iter().enumerate() {
            scene.add(Primitive::Text {
                x: base_x,
                y: base_y + i as f64 * lh,
                content: line.clone(),
                size: computed.label_size,
                anchor: TextAnchor::Middle,
                rotate: None,
                bold: false,
                color: None,
            });
        }
    }
}

pub fn add_labels_and_title(scene: &mut Scene, computed: &ComputedLayout, layout: &Layout) {
    let ls = computed.label_size as f64;
    // Real line height for stacking wrapped label lines (1.0em let them overlap).
    let lh = computed.fonts.line_height(ls, FontStyle::Regular);

    // X-axis title. Drawn whenever an x_label is set, even when the numeric ticks are
    // suppressed — Manhattan draws its own chromosome labels but still wants the
    // "Chromosome" title. Every branch that can reach here reserves a line for it in the
    // bottom margin (layout.rs), including the suppressed-tick + no-rotation case, so it
    // clears those labels rather than overprinting them. Figure subplots that hide their
    // x-axis clear x_label, so they render nothing here.
    if let Some(label) = &layout.x_label {
        let lines = render_utils::wrap_or_single(label, computed.x_label_wrap);
        let (dx, dy) = layout.x_label_offset;
        let default_x = computed.margin_left + computed.plot_width() / 2.0;
        // Subtract legend_bottom_extra and risk_table_extra so the x-label stays in the
        // axis area rather than drifting into the OutsideBottom legend or the survival
        // number-at-risk table band below it.
        // x_label_math_extra lifts the baseline when the label is a typeset
        // math fragment whose descent (a fraction denominator, a radical)
        // reaches further below the baseline than the `ls * 0.5` gap allows;
        // layout.rs reserved the matching space in margin_bottom.
        let default_y = computed.height
            - computed.legend_bottom_extra
            - computed.risk_table_extra
            - computed.x_label_math_extra
            - ls * 0.5
            - (lines.len() as f64 - 1.0) * lh;
        let (lx, ly) = computed.dice_x_label_pos.unwrap_or((default_x, default_y));
        for (i, line) in lines.iter().enumerate() {
            scene.add(Primitive::Text {
                x: lx + dx,
                y: ly + dy + i as f64 * lh,
                content: line.clone(),
                size: computed.label_size,
                anchor: TextAnchor::Middle,
                rotate: None,
                bold: false,
                color: None,
            });
        }
    }

    // Y Axis Label (rotated -90°; wrapped lines stack horizontally in unrotated space)
    if !layout.suppress_y_ticks {
        if let Some(label) = &layout.y_label {
            let lines = render_utils::wrap_or_single(label, computed.y_label_wrap);
            let (dx, dy) = layout.y_label_offset;
            // Base x for the leftmost (first) line; subsequent lines step right by `ls`.
            // The .max() floor keeps all lines on-canvas for very narrow plots, but on
            // plots that are too narrow for many wrapped lines the lines will overlap.
            let default_x = (computed.margin_left
                - 8.0
                - computed.y_tick_label_px
                - 5.0
                - ls * 0.5
                - (lines.len() as f64 - 1.0) * lh)
                .max(ls * 0.5 + 8.0);
            let default_y = computed.margin_top + computed.plot_height() / 2.0;
            let (lx, ly) = computed.dice_y_label_pos.unwrap_or((default_x, default_y));
            for (i, line) in lines.iter().enumerate() {
                scene.add(Primitive::Text {
                    x: lx + dx + i as f64 * lh,
                    y: ly + dy,
                    content: line.clone(),
                    size: computed.label_size,
                    anchor: TextAnchor::Middle,
                    rotate: Some(-90.0),
                    bold: false,
                    color: None,
                });
            }
        }
    }

    // Title
    if let Some(title) = &layout.title {
        let lines = render_utils::wrap_or_single(title, computed.title_wrap);
        let ts = computed.title_size as f64;
        // Stack wrapped title lines by the real line height (was 1.0em, which let
        // adjacent lines' ascenders/descenders touch) and drop the first baseline by
        // the real ascent.
        let tlh = computed.fonts.line_height(ts, FontStyle::Regular);
        let total_height = lines.len() as f64 * tlh;
        let cx = computed.margin_left + computed.plot_width() / 2.0;
        // Use title_y (derived from base margin before notation tiers) so that
        // BrickPlot notation labels don't push the title into the annotation zone.
        let start_y =
            computed.title_y - total_height / 2.0 + computed.fonts.ascent(ts, FontStyle::Regular);
        for (i, line) in lines.iter().enumerate() {
            scene.add(Primitive::Text {
                x: cx,
                y: start_y + i as f64 * tlh,
                content: line.clone(),
                size: computed.title_size,
                anchor: TextAnchor::Middle,
                rotate: None,
                bold: false,
                color: None,
            });
        }
    }

    // Subtitle: a smaller, muted line (or lines) just below the title block.
    // Positioned with the same real DejaVu metrics as the title above (line
    // height + ascent); the height reserved in `ComputedLayout::from_layout`
    // uses the same line height, so the plot is pushed down, not overlapped.
    if let Some(subtitle) = &layout.subtitle {
        let lines = render_utils::wrap_or_single(subtitle, computed.subtitle_wrap);
        let ts = computed.title_size as f64;
        let sts = computed.subtitle_size as f64;
        let slh = computed.fonts.line_height(sts, FontStyle::Regular);
        let cx = computed.margin_left + computed.plot_width() / 2.0;
        // The title occupies `title_lines · line_height(ts)` centred on `title_y`,
        // so its bottom edge is `title_y + that / 2`. Drop the first subtitle
        // baseline by its ascent so the line clears the title. `title_lines` is
        // computed once in `from_layout` and reused here to stay in lockstep with
        // the height it reserved.
        let title_block_h =
            computed.title_lines as f64 * computed.fonts.line_height(ts, FontStyle::Regular);
        let start_y =
            computed.title_y + title_block_h / 2.0 + computed.fonts.ascent(sts, FontStyle::Regular);
        let color = muted_subtitle_color(scene, &computed.theme.background);
        for (i, line) in lines.iter().enumerate() {
            scene.add(Primitive::Text {
                x: cx,
                y: start_y + i as f64 * slh,
                content: line.clone(),
                size: sts as u32,
                anchor: TextAnchor::Middle,
                rotate: None,
                bold: false,
                color: Some(color.clone()),
            });
        }
    }
}

/// The subtitle colour: the effective title colour (the scene's text colour, or
/// black) blended `SUBTITLE_MUTE` of the way toward the theme background, so it reads as a muted version of the title in both
/// light and dark themes rather than a fixed grey.
///
/// Muting needs both colours as solid RGB. If either is a CSS colour kuva can't
/// resolve (e.g. an `hsl()`/functional-notation theme), fall back to the title's
/// own colour un-muted — correct hue and readable, just not dimmed — rather than
/// fabricating a wrong grey.
///
/// It deliberately ignores `scene.background_color`: a `Layout::with_background`
/// override (including `"none"`, which clears it) must not change the subtitle colour.
pub(crate) fn muted_subtitle_color(scene: &Scene, theme_background: &str) -> Color {
    let title_color = scene
        .text_color
        .as_deref()
        .map(Color::from)
        .unwrap_or(Color::Rgb(0, 0, 0));
    let background = Color::from(theme_background);
    match (&title_color, &background) {
        (Color::Rgb(tr, tg, tb), Color::Rgb(br, bg, bb)) => {
            let mix = |from: u8, to: u8| {
                (from as f64 * (1.0 - SUBTITLE_MUTE) + to as f64 * SUBTITLE_MUTE).round() as u8
            };
            Color::Rgb(mix(*tr, *br), mix(*tg, *bg), mix(*tb, *bb))
        }
        _ => title_color,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Regression (PR #101 follow-up): `extend_with_phantom_ticks` used to be
    // handed a bare `bool` (`layout.log_x`) that could disagree with which
    // generator actually produced the tick list — e.g. an explicit
    // `x_tick_step` on a log-scale layout produces a *linear* tick list, but
    // the old code still applied geometric (ratio-based) extrapolation to it
    // because `layout.log_x` was `true`. `TickSpacing` is now set from the
    // branch that actually generated the ticks, so this can't happen: an
    // explicit step always carries `TickSpacing::Arithmetic`, regardless of
    // whether logging is also enabled elsewhere on the layout.
    #[test]
    fn arithmetic_ticks_extrapolate_by_the_real_step_not_a_guessed_ratio() {
        let ticks = vec![5.0, 10.0, 15.0, 20.0]; // from an explicit --x-tick-step 5
        let extended = extend_with_phantom_ticks(&ticks, &TickSpacing::Arithmetic(5.0));
        assert_eq!(extended, vec![0.0, 5.0, 10.0, 15.0, 20.0, 25.0]);
    }

    // Regression: `resolve_axis_ticks` must resolve `TickSpacing::Arithmetic`
    // — not `TickSpacing::Log` — when `--log-x`/`--log-y` is combined with an
    // explicit `--x-tick-step`/`--y-tick-step`, since the explicit step takes
    // precedence over log-scale tick generation and produces a linear list.
    #[test]
    fn log_axis_with_explicit_tick_step_resolves_to_arithmetic_spacing() {
        let (ticks, spacing) = resolve_axis_ticks(
            (1.0, 20.0),
            None,      // no explicit tick values
            Some(5.0), // explicit tick step
            None,
            None,
            true, // log_x also enabled
            5,
        );
        assert_eq!(ticks, vec![5.0, 10.0, 15.0, 20.0]);
        assert!(
            matches!(spacing, TickSpacing::Arithmetic(step) if step == 5.0),
            "explicit tick step must win over log-scale extrapolation"
        );
    }

    #[test]
    fn log_ticks_extrapolate_past_a_5x_multiplier_to_the_next_decade() {
        let ticks = vec![1.0, 2.0, 5.0, 10.0, 20.0]; // decades<=3 → [1,2,5] pattern
        let extended = extend_with_phantom_ticks(
            &ticks,
            &TickSpacing::Log {
                min: 1.0,
                max: 35.0,
            },
        );
        // Naive ratio extrapolation (20/10=2x) would wrongly give 40.0 here;
        // the real next tick in the 1-2-5 pattern is 50.0.
        assert_eq!(extended, vec![0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0]);
    }

    #[test]
    fn calendar_ticks_extrapolate_by_calendar_month_not_a_fixed_delta() {
        use crate::render::datetime::ymd;
        let dt = DateTimeAxis::months("%Y-%m-%d");
        let ticks = vec![ymd(2024, 12, 1), ymd(2025, 1, 1), ymd(2025, 2, 1)];
        let extended = extend_with_phantom_ticks(&ticks, &TickSpacing::Calendar(&dt));
        // A fixed 31-day step from Feb 1 would overshoot Mar 1; the calendar
        // step lands exactly on it.
        assert_eq!(extended[0], ymd(2024, 11, 1));
        assert_eq!(*extended.last().unwrap(), ymd(2025, 3, 1));
    }

    #[test]
    fn phantom_ticks_generate_minors_covering_the_leading_and_trailing_bands() {
        // End-to-end sanity: a scatter-style linear axis range that doesn't
        // land on a major tick (e.g. an explicit x_axis_min/max) must get
        // minors both before the first major and after the last one.
        let ticks = vec![10.0, 20.0, 30.0];
        let minors = compute_minor_ticks(&ticks, &TickSpacing::Arithmetic(10.0), (3.0, 34.0), 5);
        assert!(
            minors.iter().any(|&m| m < 10.0),
            "expected a minor tick in the leading band below 10.0, got {minors:?}"
        );
        assert!(
            minors.iter().any(|&m| m > 30.0),
            "expected a minor tick in the trailing band above 30.0, got {minors:?}"
        );
        assert!(
            minors.iter().all(|&m| (3.0..=34.0).contains(&m)),
            "no minor tick should fall outside the axis range, got {minors:?}"
        );
    }
}
