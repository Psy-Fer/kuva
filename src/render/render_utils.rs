// Lives in the plot layer (plot modules sort with it too, and plot must not
// import from render); re-exported so render code can keep this path.
pub(crate) use crate::plot::nan_cmp::NanCmp;

/// XML/attribute-escape a data-derived string before it is interpolated into
/// a raw SVG attribute string (e.g. `data-group="{value}"`).
///
/// Values reaching these call sites (group names, legend labels, category
/// labels) originate from user data files, not from code, so they must never
/// be trusted to be free of `"`, `<`, `>`, or `&`. Control characters are
/// replaced with U+FFFD (see [`is_unsafe_text_char`]).
pub(crate) fn escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if is_unsafe_text_char(c) => out.push('\u{FFFD}'),
            _ => out.push(c),
        }
    }
    out
}

/// Characters that must not reach SVG output: control characters other than
/// tab, newline and carriage return (C0, DEL and C1), and the XML
/// non-characters U+FFFE and U+FFFF. Most are illegal in XML 1.0, and all of
/// them act as terminal escape sequences when the CLI prints SVG to stdout.
#[inline]
pub(crate) fn is_unsafe_text_char(c: char) -> bool {
    (c.is_control() && !matches!(c, '\t' | '\n' | '\r')) || matches!(c, '\u{FFFE}' | '\u{FFFF}')
}

/// Build an SVG path string for a filled arrow-head triangle.
///
/// Tip sits at `(tip_x, tip_y)` and the head points along the unit vector
/// `(ux, uy)`. `length` is the head's extent along the shaft; `half_width`
/// is the perpendicular distance from the shaft axis to each base corner.
///
/// The caller is responsible for wrapping the returned string in a
/// `Primitive::Path` with appropriate fill/stroke.
pub fn arrow_head_path(
    tip_x: f64,
    tip_y: f64,
    ux: f64,
    uy: f64,
    length: f64,
    half_width: f64,
) -> String {
    let base_x = tip_x - ux * length;
    let base_y = tip_y - uy * length;
    // Perpendicular to the shaft direction.
    let px = -uy;
    let py = ux;
    format!(
        "M {:.2} {:.2} L {:.2} {:.2} L {:.2} {:.2} Z",
        tip_x,
        tip_y,
        base_x + px * half_width,
        base_y + py * half_width,
        base_x - px * half_width,
        base_y - py * half_width,
    )
}

/// compute ticks so things look nice
/// compute_tick_step(min, max, target_ticks)
pub fn compute_tick_step(min: f64, max: f64, target_ticks: usize) -> f64 {
    let raw_step = (max - min) / target_ticks as f64;
    // A nonzero subnormal range can underflow when divided by the tick count.
    let raw_step = if raw_step == 0.0 && max > min {
        f64::from_bits(1)
    } else {
        raw_step
    };
    let magnitude = 10f64.powf(raw_step.abs().log10().floor());
    let magnitude = if magnitude == 0.0 && raw_step > 0.0 {
        f64::from_bits(1)
    } else {
        magnitude
    };
    let residual = raw_step / magnitude;

    // handle between 1 and 10
    let nice_residual = if residual < 1.5 {
        1.0
    } else if residual < 2.25 {
        2.0
    } else if residual < 3.5 {
        2.5
    } else if residual < 7.5 {
        5.0
    } else {
        10.0
    };
    // now multiply the nice value by the mag to get the nice tick
    let step = nice_residual * magnitude;
    if step.is_infinite() && raw_step.is_finite() {
        raw_step
    } else {
        step
    }
}

/// Generate nice ticks for an axis.
/// Returns no ticks for non-finite/reversed bounds or an unrepresentable grid count.
/// Dense grids retain distinct floats even when the virtual index count overflows,
/// up to `MAX_LINEAR_TICKS` positions; beyond that the axis is degenerate and
/// returns no ticks.
pub fn generate_ticks(min: f64, max: f64, target_ticks: usize) -> Vec<f64> {
    let step = compute_tick_step(min, max, target_ticks);
    let mut last_exponent = i32::MIN;
    let mut last_factor = 1.0;
    linear_ticks(min, max, step, |value| {
        let factor = if value == 0.0 {
            1.0
        } else {
            let d = value.abs().log10().floor() as i32;
            if d != last_exponent {
                last_factor = 10f64.powi(6 - d);
                last_exponent = d;
            }
            last_factor
        };
        round_tick(value, step, factor, min, max)
    })
}

// Suppress float noise without erasing the spacing or leaving the axis range.
// Decimal scaling can overflow, underflow, or lose low bits at large offsets.
fn round_tick(value: f64, step: f64, factor: f64, min: f64, max: f64) -> f64 {
    let scaled = value * factor;
    // If rounding changes nothing, dividing back can only introduce noise.
    if !scaled.is_finite() || scaled.fract() == 0.0 {
        return value;
    }
    let rounded = scaled.round() / factor;
    if rounded.is_finite()
        && rounded >= min
        && rounded <= max
        && (rounded - value).abs() <= step.abs() * 1e-6
    {
        rounded
    } else {
        value
    }
}

// Retain the grid phase when adding a small displacement to a large minimum.
// Each sum's error and the product's FMA residual correct double rounding.
fn shifted_tick(min: f64, index: f64, step: f64, offset: f64) -> f64 {
    let product = index * step;
    let product_error = index.mul_add(step, -product);
    let distance = product + offset;
    let part = distance - product;
    let distance_error = (product - (distance - part)) + (offset - part);
    let value = min + distance;
    if !value.is_finite() {
        return value;
    }
    let part = value - min;
    let value_error = (min - (value - part)) + (distance - part);
    value + (value_error + distance_error + product_error)
}

// Find the first index whose monotone position exceeds value, or end if none does.
fn next_distinct_index(
    mut first: usize,
    mut end: usize,
    value: f64,
    position: impl Fn(usize) -> f64,
) -> usize {
    while first < end {
        let middle = first + (end - first) / 2;
        if position(middle) > value {
            end = middle;
        } else {
            first = middle + 1;
        }
    }
    first
}

/// Upper bound on the positions one linear axis may produce. An axis is a few
/// hundred pixels wide, so any request beyond this is degenerate rather than
/// dense: a step far below the data's own resolution, or a range spanning more
/// floats than could ever be drawn. Exceeding it yields no ticks, matching the
/// other unrepresentable-grid guards, rather than a truncated axis that would
/// silently label only its leading fraction.
const MAX_LINEAR_TICKS: usize = 100_000;

/// Map a finite float onto the unsigned total order, so the number of
/// representable values between two floats is their difference. Negative
/// patterns are inverted; non-negative ones get the sign bit set.
fn ordered_bits(value: f64) -> u64 {
    let bits = value.to_bits();
    if bits & (1 << 63) != 0 {
        !bits
    } else {
        bits | (1 << 63)
    }
}

fn linear_ticks(min: f64, max: f64, step: f64, mut round: impl FnMut(f64) -> f64) -> Vec<f64> {
    if !min.is_finite() || !max.is_finite() || max < min || !step.is_finite() || step <= 0.0 {
        return Vec::new();
    }
    let low = min / step;
    let high = max / step;
    // At these indices every integer and its neighbors are representable.
    // Check the rounded grid positions, so e.g. 5 * 0.2 still reaches tick 1.
    let (first, offset, count) =
        if low.abs() <= (1u64 << 52) as f64 && high.abs() <= (1u64 << 52) as f64 {
            let first = low.floor();
            let first = if first * step < min {
                first + 1.0
            } else {
                first
            };
            let last = high.ceil();
            let last = if last * step > max { last - 1.0 } else { last };
            (Some(first), 0.0, last - first)
        } else {
            // Remainders retain the grid phase when division overflows or cannot
            // distinguish consecutive indices. Keep the offset separate from min.
            let offset = -(min % step);
            // Start one grid point before the truncating remainder's anchor.
            // Check positions against max instead of trusting a rounded last index.
            let count = ((max - min) / step).ceil().next_up() + 3.0;
            (None, offset, count)
        };
    if !count.is_finite() || count >= usize::MAX as f64 {
        let closest = if min >= 0.0 {
            min
        } else if max <= 0.0 {
            -max
        } else {
            0.0
        };
        let gap = (closest.next_up() - closest).min(closest - closest.next_down());
        // Each float's rounding interval is wider than this step, so every
        // float in the same-sign range has at least one grid point rounding to it.
        if step <= gap * 0.5 {
            // The walk visits every float in the range, so count them first:
            // the total order makes that exact without iterating.
            let span = ordered_bits(max) - ordered_bits(min);
            if span >= MAX_LINEAR_TICKS as u64 {
                return Vec::new();
            }
            let mut ticks = Vec::with_capacity(span as usize + 1);
            let mut value = min;
            loop {
                ticks.push(value);
                let next = value.next_up();
                if next > max {
                    break;
                }
                value = next;
            }
            return ticks;
        }
        return Vec::new();
    }
    if count < 0.0 {
        return Vec::new();
    }
    let position = |index: usize| match first {
        Some(first) => (first + index as f64) * step,
        None => shifted_tick(min, index as f64 - 1.0, step, offset),
    };
    let last = count as usize;
    let mut ticks = Vec::new();
    let mut index = 0usize;
    while index <= last {
        let value = position(index);
        if value < min {
            let Some(next_index) = index.checked_add(1) else {
                break;
            };
            index = next_index;
            continue;
        }
        if !value.is_finite() || value > max {
            break;
        }
        let rounded = round(value);
        if rounded >= min
            && rounded <= max
            && ticks.last().is_none_or(|&previous| rounded > previous)
        {
            ticks.push(rounded);
            // A step far below the axis's own resolution can still name more
            // positions than any axis could draw, even once duplicates are
            // dropped. Bail rather than return an unusable list.
            if ticks.len() >= MAX_LINEAR_TICKS {
                return Vec::new();
            }
        }
        let Some(next_index) = index.checked_add(1) else {
            break;
        };
        if next_index > last {
            break;
        }
        // A tiny step at a large offset can map many indices to the same float.
        // Jump to the next representable position instead of scanning those indices.
        // Only the shifted path can repeat a position, so the extra evaluation
        // here is skipped entirely on the common indexed path.
        if first.is_none() && position(next_index) <= value {
            // Aim at the next rounding midpoint, not its full float value:
            // a larger jump can skip a distinct position when step is near one ULP.
            let half_gap = (value.next_up() - value) * 0.5;
            let next = ((((value - min) - offset) + half_gap) / step)
                .next_down()
                .next_down()
                .floor()
                + 1.0;
            if !next.is_finite() || next >= usize::MAX as f64 {
                break;
            }
            index = (next as usize).max(next_index);
        } else {
            index = next_index;
        }
    }
    ticks
}

/// Generate x-axis ticks for a histogram so every tick falls exactly on a bin
/// boundary.
///
/// Finds the smallest integer multiplier `n` such that `n` divides `total_bins`
/// evenly and the resulting tick count stays within `target_ticks`. The tick
/// step is then `n * bin_width`, guaranteeing alignment with bar edges.
/// Returns no ticks for non-finite bounds/width or an unrepresentable bin count/step.
pub fn generate_ticks_bin_aligned(
    x_min: f64,
    x_max: f64,
    bin_width: f64,
    target_ticks: usize,
) -> Vec<f64> {
    if !x_min.is_finite() || !x_max.is_finite() || !bin_width.is_finite() {
        return Vec::new();
    }
    if bin_width <= 0.0 || x_max <= x_min {
        return generate_ticks(x_min, x_max, target_ticks);
    }
    let count = ((x_max - x_min) / bin_width).round();
    if !count.is_finite() || count >= usize::MAX as f64 {
        return Vec::new();
    }
    let total_bins = count as usize;
    if total_bins == 0 {
        return vec![x_min, x_max];
    }
    // Maximum number of tick intervals that keeps labels readable.
    let target_intervals = target_ticks.saturating_sub(1).max(2).min(total_bins);
    // The largest permitted interval count gives the smallest bin multiplier.
    // Check requested counts alongside factor pairs through sqrt(total_bins).
    // Small requests finish quickly; large requests avoid a long descending scan.
    let mut intervals = target_intervals;
    let mut factor = 1usize;
    let mut best = 1usize;
    let num_steps = loop {
        if total_bins.is_multiple_of(intervals) {
            break intervals;
        }
        let complement = total_bins / factor;
        if factor > complement {
            break best;
        }
        if total_bins.is_multiple_of(factor) {
            // Increasing factors give decreasing complements. The first
            // permitted complement is the largest possible interval count.
            if complement <= target_intervals {
                break complement;
            }
            if factor <= target_intervals {
                best = factor;
            }
        }
        intervals -= 1;
        factor += 1;
    };
    let n = total_bins / num_steps;
    let step = n as f64 * bin_width;
    if !step.is_finite() {
        return Vec::new();
    }
    let position = |k: usize| {
        // Form the bin index first; k * n <= total_bins for every checked index.
        let bin = k * n;
        // Match the renderer's separate multiplication and addition at bar edges.
        x_min + bin as f64 * bin_width
    };
    // The guarded bin count leaves room for this exclusive end index.
    let end = num_steps + 1;
    let mut ticks = Vec::new();
    let mut k = 0usize;
    let mut value = position(k);
    while k < end {
        let rounded = round_tick(value, step, 1e9, x_min, x_max);
        if rounded.is_finite()
            && rounded >= x_min
            && rounded <= x_max
            && ticks.last().is_none_or(|&previous| rounded > previous)
        {
            ticks.push(rounded);
        }
        let next = k + 1;
        if next == end {
            break;
        }
        let next_value = position(next);
        if next_value <= value {
            k = next_distinct_index(next, end, value, position);
            if k == end {
                break;
            }
            value = position(k);
        } else {
            k = next;
            value = next_value;
        }
    }
    ticks
}

/// Generate ticks at multiples of `step` within [min, max].
/// Duplicate rounded positions are omitted. Finite nonpositive steps use automatic ticks;
/// non-finite bounds/steps or an unrepresentable grid count return no ticks.
/// Dense grids retain distinct floats even when the virtual index count overflows,
/// up to `MAX_LINEAR_TICKS` positions; beyond that the axis is degenerate and
/// returns no ticks.
pub fn generate_ticks_with_step(min: f64, max: f64, step: f64) -> Vec<f64> {
    if !step.is_finite() {
        return Vec::new();
    }
    if step <= 0.0 {
        return generate_ticks(min, max, 5);
    }
    linear_ticks(min, max, step, |value| {
        round_tick(value, step, 1e9, min, max)
    })
}

/// Generate minor tick positions between each pair of consecutive major ticks.
/// `subdivisions` is the total number of sub-intervals (e.g. 5 -> 4 minor marks per gap).
/// Non-finite/reversed gaps and duplicate or endpoint-rounded positions are omitted.
/// If the positions to visit across all gaps pass `MAX_LINEAR_TICKS` (100,000),
/// no minor ticks are returned, as with major ticks. Repeated floats are skipped
/// without being counted, so a huge `subdivisions` over a gap only a few floats
/// wide still works.
pub fn generate_minor_ticks(major_ticks: &[f64], subdivisions: u32) -> Vec<f64> {
    if major_ticks.len() < 2 || subdivisions < 2 {
        return Vec::new();
    }
    let mut minor = Vec::new();
    let mut visited = 0usize;
    for pair in major_ticks.windows(2) {
        let lo = pair[0];
        let hi = pair[1];
        if !lo.is_finite() || !hi.is_finite() || lo.next_up() >= hi {
            continue;
        }
        let n = subdivisions as f64;
        // Opposite signs need endpoint weights to preserve exact cancellation.
        let opposite = lo < 0.0 && hi > 0.0;
        let delta = hi - lo;
        // Powers of two retain the endpoint bits while bounding u32-weighted products.
        let scale = if opposite && lo.abs().max(hi.abs()) > f64::MAX / n * 0.5 {
            (1u64 << 32) as f64
        } else {
            1.0
        };
        let a = lo / scale;
        let b = hi / scale;
        let step = if opposite {
            (b - a) / n * scale
        } else {
            delta / n
        };
        let position = |k: u32| {
            if !opposite {
                return if step.is_normal() {
                    (k as f64).mul_add(step, lo)
                } else {
                    (k as f64 / n).mul_add(delta, lo)
                };
            }
            // Evaluate ((n-k)*lo + k*hi)/n with product, sum, and division residuals.
            let left = (subdivisions - k) as f64 * a;
            let right = k as f64 * b;
            let errors =
                ((subdivisions - k) as f64).mul_add(a, -left) + (k as f64).mul_add(b, -right);
            let sum = left + right;
            let part = sum - left;
            let error = (left - (sum - part)) + (right - part) + errors;
            let value = sum / n;
            let remainder = (-value).mul_add(n, sum) + error;
            (value + remainder / n) * scale
        };
        let mut k = 1u32;
        let mut value = position(k);
        while k < subdivisions {
            if value >= hi {
                break;
            }
            // Each pass visits a distinct position. Without this bound,
            // u32::MAX subdivisions of an ordinary gap would visit and keep
            // about four billion of them.
            visited += 1;
            if visited > MAX_LINEAR_TICKS {
                return Vec::new();
            }
            let rounded = round_tick(value, step, 1e9, lo, hi);
            if rounded.is_finite()
                && rounded > lo
                && rounded < hi
                && minor.last().is_none_or(|&previous| rounded > previous)
            {
                minor.push(rounded);
            }
            let next = k + 1;
            if next >= subdivisions {
                break;
            }
            let next_value = position(next);
            // Find the first different float instead of scanning repeated positions.
            if next_value <= value {
                k = next_distinct_index(next as usize, subdivisions as usize, value, |index| {
                    position(index as u32)
                }) as u32;
                value = position(k);
            } else {
                k = next;
                value = next_value;
            }
        }
    }
    minor
}

/// Estimate a good number of ticks based on axis pixel size
pub fn auto_tick_count(axis_pixels: f64) -> usize {
    let spacing = 40.0; // pixels between ticks
    let count = (axis_pixels / spacing).round() as usize;
    count.clamp(2, 10) // lock into appropriate size
}

/// Compute a nice range that fully includes the data,
pub fn auto_nice_range(data_min: f64, data_max: f64, target_ticks: usize) -> (f64, f64) {
    if data_min == data_max {
        // gotta have some range on the data
        let delta = if data_min.abs() > 1.0 { 1.0 } else { 0.1 };
        return (data_min - delta, data_max + delta);
    }

    let step = compute_tick_step(data_min, data_max, target_ticks);
    let nice_min = (data_min / step).floor() * step;
    let nice_max = (data_max / step).ceil() * step;
    (nice_min, nice_max)
}

/// Like [`auto_nice_range`], but avoids rounding a whole extra major tick
/// onto the axis just because a small breathing-room pad (added by the
/// caller so a data point at the exact boundary doesn't render flush
/// against the plot edge) tipped `ceil`/`floor` over a step boundary the
/// *raw* data didn't actually need.
///
/// `padded_min`/`padded_max` are the caller's already-padded range (used,
/// same as `auto_nice_range`, to pick the tick step and as the normal
/// rounding input); `raw_min`/`raw_max` are the unpadded data extent. When
/// rounding the padded value lands on a *different* (larger) multiple than
/// rounding the raw value would have, that extra step exists purely because
/// of the padding — for an axis with few, large-value ticks this can
/// otherwise inflate the range by 15-25%+ for data that already fits
/// snugly. In that case the margin is capped at `min(step / 2, 5% of the
/// raw span)` instead, and the resulting boundary may not itself land on a
/// tick — ticks are generated separately and simply stop at the boundary.
pub fn auto_nice_range_capped(
    padded_min: f64,
    padded_max: f64,
    raw_min: f64,
    raw_max: f64,
    target_ticks: usize,
) -> (f64, f64) {
    if padded_min == padded_max {
        let delta = if padded_min.abs() > 1.0 { 1.0 } else { 0.1 };
        return (padded_min - delta, padded_max + delta);
    }

    let step = compute_tick_step(padded_min, padded_max, target_ticks);
    let raw_span = (raw_max - raw_min).max(f64::EPSILON);
    let tol = step * 1e-9;

    let nice_max_padded = (padded_max / step).ceil() * step;
    let nice_max_raw = (raw_max / step).ceil() * step;
    let nice_max = if nice_max_padded > nice_max_raw + tol {
        (raw_max + (step * 0.5).min(raw_span * 0.05)).max(nice_max_raw)
    } else {
        nice_max_padded
    };

    let nice_min_padded = (padded_min / step).floor() * step;
    let nice_min_raw = (raw_min / step).floor() * step;
    let nice_min = if nice_min_padded < nice_min_raw - tol {
        (raw_min - (step * 0.5).min(raw_span * 0.05)).min(nice_min_raw)
    } else {
        nice_min_padded
    };

    (nice_min, nice_max)
}

/// Compute a nice log-scale range that fully includes the data.
///
/// The bounds always land on a generated tick. A wide range (more than three decades, where only
/// powers of ten are ticked) rounds out to powers of ten. A narrow range, which is ticked at
/// `1, 2, 5 × 10^n`, rounds out only to the nearest of those ticks, so data just past a power of
/// ten (say a maximum of `1.05`) gets an axis ending at `2`, not a whole extra decade at `10`
/// (#136). The data is never snapped: every value stays inside the returned range.
///
/// The bounds are capped at `f64::MAX`: a maximum above `1e308` would round up to
/// `1e309`, which is infinite, so the axis ends at `f64::MAX` instead, off its
/// last tick.
pub fn auto_nice_range_log(data_min: f64, data_max: f64) -> (f64, f64) {
    let (lo, hi) = nice_range_log(data_min, data_max);
    (cap_at_f64_max(lo), cap_at_f64_max(hi))
}

/// `v`, or `f64::MAX` when `v` is above it. A NaN stays NaN (`f64::min` would
/// turn it into `f64::MAX`), so the caller can still see it.
fn cap_at_f64_max(v: f64) -> f64 {
    if v > f64::MAX {
        f64::MAX
    } else {
        v
    }
}

fn nice_range_log(data_min: f64, data_max: f64) -> (f64, f64) {
    let clamped_max = if data_max <= 0.0 {
        eprintln!(
            "warning: log scale data_max ({}) <= 0, clamping to 1.0",
            data_max
        );
        1.0
    } else {
        data_max
    };
    let clamped_min = if data_min <= 0.0 {
        // Use a reasonable lower bound relative to max (~7 decades spread)
        // This handles the common case where pad_min() zeroed out a small positive value
        clamped_max * 1e-7
    } else {
        data_min
    };

    // The decades around the data. `log10` can round a value just past a power of
    // ten down onto it (`log10(1000.0.next_up()) == 3.0`), which would put the
    // bound inside the data, so search for the decade rather than trusting
    // `floor`/`ceil` (edge case found by PR #145). Non-finite input keeps the
    // plain formula.
    let (nice_min, nice_max) = if clamped_min.is_finite() && clamped_max.is_finite() {
        (
            log_tick_at_or_below(clamped_min, &[1.0]),
            log_tick_at_or_above(clamped_max, &[1.0]),
        )
    } else {
        (
            10f64.powf(clamped_min.log10().floor()),
            10f64.powf(clamped_max.log10().ceil()),
        )
    };

    // Ensure at least one decade of range
    if (nice_max / nice_min - 1.0).abs() < 1e-8 {
        return (nice_min / 10.0, nice_max * 10.0);
    }

    // Narrow range: tighten each decade bound to the nearest 1-2-5 tick that still contains the
    // data. Tightening can only shrink the decade span, so the axis keeps the 1-2-5 tick pattern.
    let multipliers = log_multipliers(nice_min, nice_max);
    if multipliers.len() > 1 {
        let lo = log_tick_at_or_below(clamped_min, multipliers);
        let hi = log_tick_at_or_above(clamped_max, multipliers);
        if lo < hi {
            return (lo, hi);
        }
    }
    (nice_min, nice_max)
}

/// Re-widen auto-chosen log-axis bounds once the final range is known. [`auto_nice_range_log`]
/// may tighten a narrow range to `1, 2, 5 × 10^n` ticks, but a later step can stretch the axis
/// past three decades (room for significance brackets, or an explicit override on the other end),
/// and such an axis is ticked at powers of ten only. A tightened bound would then sit between
/// ticks, so each bound the caller marks as `auto` is widened out to its power of ten. Bounds
/// that are explicit, or that the axis is still ticked at, are returned unchanged. A widened max
/// is capped at `f64::MAX`.
pub(crate) fn widen_log_bounds_to_ticks(
    (min, max): (f64, f64),
    (auto_min, auto_max): (bool, bool),
) -> (f64, f64) {
    if min <= 0.0 || max <= min || log_multipliers(min, max).len() > 1 {
        return (min, max);
    }
    let min = if auto_min {
        10f64.powf(min.log10().floor())
    } else {
        min
    };
    let max = if auto_max {
        cap_at_f64_max(10f64.powf(max.log10().ceil()))
    } else {
        max
    };
    (min, max)
}

/// The decade of `v`: `floor(log10 v)`, or `ceil` when `up` is set. Clamped to
/// -400..=400, a little past the exponents of finite doubles (about -324 to 308),
/// so an infinite, zero or NaN `v` can't give `i32::MAX` or `i32::MIN` and the
/// callers' `exp + 2` and `log_max - log_min` can't overflow. NaN gives 0.
fn log_decade(v: f64, up: bool) -> i32 {
    let l = v.log10();
    let l = if up { l.ceil() } else { l.floor() };
    (l as i32).clamp(-400, 400)
}

/// `mult × 10^exp`, computed by dividing for negative exponents so ticks like `0.2` or `0.05`
/// come out as the same doubles as the literals (`0.1 * 5.0` is fine, but `0.01` from
/// `10f64.powi(-2)` is not exactly `0.01`).
fn log_tick_value(mult: f64, exp: i32) -> f64 {
    if exp < 0 {
        mult / 10f64.powi(-exp)
    } else {
        mult * 10f64.powi(exp)
    }
}

/// The smallest tick in the `multipliers × 10^n` pattern that is `>= v`. Exact comparison, no
/// tolerance: a value a hair past a tick moves on to the next one, so it is never left outside
/// the axis.
fn log_tick_at_or_above(v: f64, multipliers: &[f64]) -> f64 {
    let exp = log_decade(v, false);
    for e in exp - 1..=exp + 1 {
        for &mult in multipliers {
            let candidate = log_tick_value(mult, e);
            if candidate >= v {
                return candidate;
            }
        }
    }
    log_tick_value(1.0, exp + 2)
}

/// The largest tick in the `multipliers × 10^n` pattern that is `<= v`. See
/// [`log_tick_at_or_above`].
fn log_tick_at_or_below(v: f64, multipliers: &[f64]) -> f64 {
    let exp = log_decade(v, false);
    for e in (exp - 1..=exp + 1).rev() {
        for &mult in multipliers.iter().rev() {
            let candidate = log_tick_value(mult, e);
            if candidate <= v {
                return candidate;
            }
        }
    }
    log_tick_value(1.0, exp - 1)
}

/// Selects the log-tick multiplier set for a given axis span: `[1, 2, 5]` per
/// decade for narrow ranges, or pure powers of ten for wide ones. Shared by
/// [`generate_ticks_log`] and [`log_tick_after`]/[`log_tick_before`] so both
/// agree on which pattern a given axis range actually uses.
pub(crate) fn log_multipliers(min: f64, max: f64) -> &'static [f64] {
    let log_min = log_decade(min.max(1e-10), false);
    let log_max = log_decade(max, true);
    let decades = (log_max - log_min).max(0) as usize;
    if decades <= 3 {
        &[1.0, 2.0, 5.0]
    } else {
        &[1.0]
    }
}

/// Generate tick marks for a log-scale axis.
/// For narrow ranges (≤ 3 decades), include 2x and 5x sub-ticks.
/// For wider ranges, only powers of 10.
///
/// The decades are limited to those of finite doubles (up to `1e308`), so an
/// infinite `max` gives at most a few hundred ticks instead of looping, and a
/// NaN `max` gives none.
pub fn generate_ticks_log(min: f64, max: f64) -> Vec<f64> {
    let log_min = log_decade(min.max(1e-10), false);
    let log_max = log_decade(max, true).min(308);
    let multipliers = log_multipliers(min, max);

    let mut ticks = Vec::new();
    for exp in log_min..=log_max {
        let base = 10f64.powi(exp);
        for &mult in multipliers {
            let tick = base * mult;
            if tick.is_finite() && tick >= min * (1.0 - 1e-8) && tick <= max * (1.0 + 1e-8) {
                ticks.push(tick);
            }
        }
    }
    ticks
}

/// The powers of ten `1, 10, 100, ...` that are `<= span`, for count colour
/// bars on a log scale. Stops at `1e308`, the largest finite power of ten, so
/// an infinite `span` gives 309 values and a NaN `span` gives none.
pub(crate) fn decades_up_to(span: f64) -> impl Iterator<Item = f64> {
    (0..=308)
        .map(|k| 10_f64.powi(k))
        .take_while(move |&d| d <= span)
}

/// The next tick strictly greater than `v` in the `[1, 2, 5] × 10^n` (or pure
/// `10^n`) pattern described by `multipliers` (see [`log_multipliers`]).
/// Used to find the real tick that would exist just past the last major on a
/// log axis, instead of guessing it from the ratio of the outermost pair —
/// which is wrong whenever that pair straddles a `2x`/`5x` sub-tick rather
/// than a power-of-ten boundary.
pub(crate) fn log_tick_after(v: f64, multipliers: &[f64]) -> f64 {
    let exp = log_decade(v, false);
    for e in exp..=exp + 2 {
        let base = 10f64.powi(e);
        for &mult in multipliers {
            let candidate = base * mult;
            if candidate > v * (1.0 + 1e-9) {
                return candidate;
            }
        }
    }
    v * 10.0 // unreachable given a finite multiplier set; keeps the axis usable
}

/// The previous tick strictly less than `v` — see [`log_tick_after`].
pub(crate) fn log_tick_before(v: f64, multipliers: &[f64]) -> f64 {
    let exp = log_decade(v, true);
    for e in (exp - 2..=exp).rev() {
        let base = 10f64.powi(e);
        for &mult in multipliers.iter().rev() {
            let candidate = base * mult;
            if candidate < v * (1.0 - 1e-9) {
                return candidate;
            }
        }
    }
    v / 10.0 // unreachable given a finite multiplier set; keeps the axis usable
}

/// Format a tick value for display on a log-scale axis
/// Explicit tick positions (`Layout::with_x_tick_values`) for an axis over
/// `range`: the finite values inside the range (positive ones on a log axis),
/// sorted, without duplicates.
pub(crate) fn explicit_ticks(values: &[f64], range: (f64, f64), log: bool) -> Vec<f64> {
    let (lo, hi) = (range.0.min(range.1), range.0.max(range.1));
    // A value a rounding step outside the range (an end of the axis given by
    // hand) still counts.
    let slack = (hi - lo).abs() * 1e-9;
    let mut ticks: Vec<f64> = values
        .iter()
        .copied()
        .filter(|v| v.is_finite() && (!log || *v > 0.0))
        .filter(|v| *v >= lo - slack && *v <= hi + slack)
        .collect();
    ticks.sort_by(f64::total_cmp);
    ticks.dedup();
    ticks
}

pub fn format_log_tick(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    let log_val = value.abs().log10();
    // Check if it's an exact power of 10
    if (log_val - log_val.round()).abs() < 1e-8 {
        let exp = log_val.round() as i32;
        if (0..=6).contains(&exp) {
            format!("{}", 10f64.powi(exp) as u64)
        } else {
            format!("1e{}", exp)
        }
    } else if value >= 1.0 {
        format!("{:.0}", value)
    } else {
        // For small values, use enough precision
        let digits = (-log_val.floor() as i32 + 1).max(1) as usize;
        format!("{:.*}", digits, value)
    }
}

// TODO: move helper
pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    let rank = p / 100.0 * (sorted.len() - 1) as f64;
    let low = rank.floor() as usize;
    let high = rank.ceil() as usize;
    let weight = rank - low as f64;
    sorted[low] * (1.0 - weight) + sorted[high] * weight
}

/// Tukey box-plot statistics of one group.
pub struct BoxStats {
    pub q1: f64,
    pub median: f64,
    pub q3: f64,
    /// Smallest value at or above `q1 - 1.5 * IQR` (the lower whisker end).
    pub low: f64,
    /// Largest value at or below `q3 + 1.5 * IQR` (the upper whisker end).
    pub high: f64,
    /// Values beyond the whiskers, in ascending order.
    pub outliers: Vec<f64>,
}

/// Box statistics of `sorted` (ascending, finite), or `None` when it is empty.
pub fn box_stats(sorted: &[f64]) -> Option<BoxStats> {
    if sorted.is_empty() {
        return None;
    }
    let q1 = percentile(sorted, 25.0);
    let median = percentile(sorted, 50.0);
    let q3 = percentile(sorted, 75.0);
    let iqr = q3 - q1;
    let (lo_fence, hi_fence) = (q1 - 1.5 * iqr, q3 + 1.5 * iqr);
    let inside = || {
        sorted
            .iter()
            .copied()
            .filter(|v| *v >= lo_fence && *v <= hi_fence)
    };
    // Q1 and Q3 lie between the data's min and max, so at least one value is inside.
    let low = inside().fold(f64::INFINITY, f64::min);
    let high = inside().fold(f64::NEG_INFINITY, f64::max);
    let outliers = sorted
        .iter()
        .copied()
        .filter(|v| *v < lo_fence || *v > hi_fence)
        .collect();
    Some(BoxStats {
        q1,
        median,
        q3,
        low,
        high,
        outliers,
    })
}

/// Silverman's rule of thumb for automatic KDE bandwidth selection.
/// h = 0.9 * A * n^(-1/5), where A = min(σ, IQR/1.34)
///
/// Always finite and above zero. Fewer than two values, identical values,
/// and data whose spread is not finite (NaN or infinite values with a zero
/// IQR, or finite values so far apart that the variance overflows) give 1.0.
pub fn silverman_bandwidth(values: &[f64]) -> f64 {
    let n = values.len();
    if n < 2 {
        return 1.0;
    }

    let mean = values.iter().sum::<f64>() / n as f64;
    let std_dev = (values.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt();

    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.nan_cmp(b));
    let iqr = percentile(&sorted, 75.0) - percentile(&sorted, 25.0);

    let a = if iqr > 0.0 {
        std_dev.min(iqr / 1.34)
    } else {
        std_dev
    };
    let h = 0.9 * a * (n as f64).powf(-0.2);
    if h.is_finite() && h > 0.0 {
        h
    } else {
        // all identical values, or a spread that isn't finite
        1.0
    }
}

/// A caller-given KDE bandwidth, or `None` when it is not finite and above
/// zero, so the caller falls back to the automatic bandwidth. A negative
/// bandwidth used to invert the kernel window and panic on the slice.
pub(crate) fn usable_bandwidth(bandwidth: Option<f64>) -> Option<f64> {
    bandwidth.filter(|b| b.is_finite() && *b > 0.0)
}

/// Gaussian kernel density estimate.
/// Returns no points when `bandwidth` is not finite and above zero.
/// Extends the evaluation range by 3*bandwidth on each side so Gaussian tails
/// taper smoothly rather than terminating sharply at the data extremes.
///
/// Uses a truncated kernel: for each evaluation point only the sorted values
/// within 4*bandwidth contribute (Gaussian contribution beyond that is < 0.003%).
/// This gives O(window × samples) instead of O(n × samples).
///
/// At most [`MAX_KDE_SAMPLES`](crate::plot::MAX_KDE_SAMPLES) points are
/// evaluated, whatever `samples` asks for.
pub fn simple_kde(values: &[f64], bandwidth: f64, samples: usize) -> Vec<(f64, f64)> {
    if values.is_empty() || samples == 0 || !(bandwidth.is_finite() && bandwidth > 0.0) {
        return Vec::new();
    }
    let samples = samples.min(crate::plot::MAX_KDE_SAMPLES);

    let mut sorted = values.to_vec();
    sorted.sort_unstable_by(|a, b| a.nan_cmp(b));

    let lo = sorted[0] - 3.0 * bandwidth;
    let hi = sorted[sorted.len() - 1] + 3.0 * bandwidth;
    let step = (hi - lo) / (samples - 1).max(1) as f64;
    let cutoff = 4.0 * bandwidth;

    (0..samples)
        .map(|i| {
            let x = lo + i as f64 * step;
            let lo_idx = sorted.partition_point(|v| *v < x - cutoff);
            let hi_idx = sorted.partition_point(|v| *v <= x + cutoff);
            let y: f64 = sorted[lo_idx..hi_idx]
                .iter()
                .map(|v| {
                    let u = (x - v) / bandwidth;
                    (-0.5 * u * u).exp()
                })
                .sum();
            (x, y)
        })
        .collect()
}

/// Gaussian KDE with boundary reflection for bounded domains.
///
/// Uses the reflection method (same approach as ggplot2 `geom_density(bounds=)`)
/// to correct the boundary bias that arises when a standard Gaussian kernel
/// places probability mass outside the valid domain.
///
/// For each data point within 3×bandwidth of an active boundary, a ghost point
/// is mirrored across that boundary. The KDE is then evaluated only within
/// `[lo, hi]` using the augmented dataset. Normalising by the original `n`
/// (not the reflected count) preserves the density integral over the bounded
/// domain — so the curve integrates to 1 over `[lo, hi]` and terminates
/// smoothly rather than terminating abruptly mid-peak.
///
/// `reflect_lo` / `reflect_hi` control whether reflection is applied at each
/// boundary; setting both to `false` with custom `lo`/`hi` gives a simple
/// truncated evaluation range without reflection.
///
/// At most [`MAX_KDE_SAMPLES`](crate::plot::MAX_KDE_SAMPLES) points are
/// evaluated, whatever `samples` asks for.
pub fn simple_kde_reflect(
    values: &[f64],
    bandwidth: f64,
    samples: usize,
    lo: f64,
    hi: f64,
    reflect_lo: bool,
    reflect_hi: bool,
) -> Vec<(f64, f64)> {
    if values.is_empty() || samples == 0 || lo >= hi || !(bandwidth.is_finite() && bandwidth > 0.0)
    {
        return Vec::new();
    }
    let samples = samples.min(crate::plot::MAX_KDE_SAMPLES);

    let reflect_threshold = 3.0 * bandwidth;
    let mut aug: Vec<f64> = Vec::with_capacity(values.len() * 3);
    aug.extend_from_slice(values);
    for &v in values {
        if reflect_lo && (v - lo) < reflect_threshold {
            aug.push(2.0 * lo - v);
        }
        if reflect_hi && (hi - v) < reflect_threshold {
            aug.push(2.0 * hi - v);
        }
    }
    aug.sort_unstable_by(|a, b| a.nan_cmp(b));

    let step = (hi - lo) / (samples - 1).max(1) as f64;
    let cutoff = 4.0 * bandwidth;

    (0..samples)
        .map(|i| {
            let x = lo + i as f64 * step;
            let lo_idx = aug.partition_point(|v| *v < x - cutoff);
            let hi_idx = aug.partition_point(|v| *v <= x + cutoff);
            let y: f64 = aug[lo_idx..hi_idx]
                .iter()
                .map(|v| {
                    let u = (x - v) / bandwidth;
                    (-0.5 * u * u).exp()
                })
                .sum();
            (x, y)
        })
        .collect()
}

/// Unweighted ordinary least-squares fit, returning `(slope, intercept, r)`.
///
/// Returns `None` for fewer than two points, non-finite coordinates, constant
/// x or y, or results that cannot be represented as finite `f64` values. This
/// includes spreads too large or too small to square in `f64`, roughly beyond
/// `1e150` or below `1e-150`. Pearson's signed `r` is undefined for constant
/// coordinates.
pub fn linear_regression<I>(points: I) -> Option<(f64, f64, f64)>
where
    I: IntoIterator,
    I::Item: Into<(f64, f64)>,
{
    // The public iterator need not be repeatable; collect it once for the passes.
    let vals: Vec<_> = points.into_iter().map(Into::into).collect();
    let fit = linear_fit(vals.iter().copied())?;
    // The public tuple has nowhere to report an undefined r, so keep the
    // historical behaviour of no fit at all when y is constant.
    Some((fit.slope, fit.intercept, fit.r?))
}

struct CenteredSums {
    mean: (f64, f64),
    offset: (f64, f64),
    xx: f64,
    xy: f64,
    yy: f64,
}

impl CenteredSums {
    fn new<I>(points: I) -> Option<Self>
    where
        I: Iterator<Item = (f64, f64)> + Clone,
    {
        let (x0, _) = points.clone().next()?;
        let (mut n, mut sum_x, mut sum_y) = (0usize, 0.0, 0.0);
        let mut x_varies = false;
        for (x, y) in points.clone() {
            n += 1;
            sum_x += x;
            sum_y += y;
            x_varies |= x != x0;
        }
        let mean_x = sum_x / n as f64;
        let mean_y = sum_y / n as f64;
        // Constant y keeps a well-defined least-squares line (a flat one); only its
        // correlation is undefined, which `correlation` reports separately. A
        // non-finite mean also covers any NaN or infinite coordinate.
        if !x_varies || !mean_x.is_finite() || !mean_y.is_finite() {
            return None;
        }
        let (mut sum_dx, mut sum_dy) = (0.0, 0.0);
        let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
        for (x, y) in points {
            let dx = x - mean_x;
            let dy = y - mean_y;
            sum_dx += dx;
            sum_dy += dy;
            xx += dx * dx;
            xy += dx * dy;
            yy += dy * dy;
        }
        let offset_x = sum_dx / n as f64;
        let offset_y = sum_dy / n as f64;
        let xx = xx - offset_x * sum_dx;
        let xy = xy - offset_x * sum_dy;
        let yy = yy - offset_y * sum_dy;
        // `yy == 0` is the constant-y case, kept for the flat line. Any other
        // non-normal spread is outside the range this fit can represent.
        let yy_usable = yy == 0.0 || (yy.is_normal() && yy > 0.0);
        (xx.is_normal() && xx > 0.0 && yy_usable).then_some(Self {
            mean: (mean_x, mean_y),
            offset: (offset_x, offset_y),
            xx,
            xy,
            yy,
        })
    }

    /// `None` when y is constant: the coefficient is `0/0` there, not zero.
    fn correlation(&self) -> Option<f64> {
        (self.yy > 0.0).then(|| (self.xy / (self.xx.sqrt() * self.yy.sqrt())).clamp(-1.0, 1.0))
    }
}

pub(crate) struct LinearFit {
    sums: CenteredSums,
    pub slope: f64,
    pub intercept: f64,
    /// `None` when y is constant, where the coefficient is undefined.
    pub r: Option<f64>,
}

impl LinearFit {
    pub fn predict(&self, x: f64) -> Option<f64> {
        let (mean_x, mean_y) = self.sums.mean;
        let (offset_x, offset_y) = self.sums.offset;
        let y = mean_y + (offset_y + self.slope * ((x - mean_x) - offset_x));
        y.is_finite().then_some(y)
    }
}

pub(crate) fn linear_fit<I>(points: I) -> Option<LinearFit>
where
    I: IntoIterator,
    I::IntoIter: Clone,
    I::Item: Into<(f64, f64)>,
{
    let sums = CenteredSums::new(points.into_iter().map(Into::into))?;
    let (mean_x, mean_y) = sums.mean;
    let (offset_x, offset_y) = sums.offset;
    let slope = sums.xy / sums.xx;
    let intercept = (mean_y + (offset_y - slope * offset_x)) - slope * mean_x;
    if !slope.is_finite() || !intercept.is_finite() {
        return None;
    }
    let r = sums.correlation();
    Some(LinearFit {
        sums,
        slope,
        intercept,
        r,
    })
}

/// LOESS / LOWESS: locally-weighted linear regression smoother.
///
/// For each of `n_out` query points evenly spaced across the data's x-range, fits
/// a degree-1 weighted least-squares line to the `span` fraction of nearest points
/// (weighted by the tricube kernel of scaled distance) and evaluates it there.
/// Distance weights do not include residual-based outlier reweighting.
/// Returns `(x, y_smoothed)` pairs sorted by x. `span` is clamped to `[0.05, 1.0]`;
/// returns an empty vec if there are fewer than 3 points, fewer than 2 requested
/// outputs, non-finite observations, a NaN span, or a degenerate/non-finite x-range.
/// A neighborhood with no weighted x variation uses its weighted mean. Queries
/// with no positive weights or an unrepresentable prediction are omitted.
pub fn loess<I>(points: I, span: f64, n_out: usize) -> Vec<(f64, f64)>
where
    I: IntoIterator,
    I::Item: Into<(f64, f64)>,
{
    let mut pts: Vec<(f64, f64)> = points.into_iter().map(Into::into).collect();
    if pts.len() < 3
        || n_out < 2
        || span.is_nan()
        || pts.iter().any(|&(x, y)| !x.is_finite() || !y.is_finite())
    {
        return Vec::new();
    }
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let n = pts.len();
    let x_min = pts[0].0;
    let x_max = pts[n - 1].0;
    if !(x_max - x_min).is_finite() || x_max <= x_min {
        return Vec::new();
    }
    let span = span.clamp(0.05, 1.0);
    let k = ((span * n as f64).ceil() as usize).clamp(2, n);

    let tricube = |u: f64| {
        let a = (1.0 - u.abs().powi(3)).max(0.0);
        a * a * a
    };

    let mut out = Vec::with_capacity(n_out);
    let mut local = Vec::with_capacity(k);
    let mut nearest = Vec::with_capacity(k);
    for i in 0..n_out {
        let t = i as f64 / (n_out - 1) as f64;
        let x0 = x_min + t * (x_max - x_min);

        // The k nearest neighbours by |x - x0| set the local bandwidth.
        loess_neighbors(&pts, x0, k, &mut nearest);
        let d_max = nearest[k - 1].1;

        local.clear();
        for &(j, distance) in &nearest {
            let (x, y) = pts[j];
            // Coincident selected points have equal distance weights.
            let w = if d_max == 0.0 {
                1.0
            } else {
                tricube(distance / d_max)
            };
            local.push((x, y, w));
        }
        if let Some(y0) = loess_fit(&mut local, x0) {
            out.push((x0, y0));
        }
    }
    out
}

fn loess_neighbors(pts: &[(f64, f64)], x0: f64, k: usize, nearest: &mut Vec<(usize, f64)>) {
    // Sorted x values give two runs of increasing distance from the query.
    // Merge their first k observations in the same order as a stable distance sort.
    let split = pts.partition_point(|p| p.0 < x0);
    let distance = |i: usize| (pts[i].0 - x0).abs();
    let (mut left_start, mut left_end, mut left) = (split, split, split);
    let mut right = split;
    let mut left_distance = 0.0;
    let mut right_distance = if right < pts.len() {
        distance(right)
    } else {
        0.0
    };
    nearest.clear();
    while nearest.len() < k {
        if left == left_end && left_start > 0 {
            left_end = left_start;
            left_start -= 1;
            left_distance = distance(left_start);
            // Different x values can have equal rounded distances. Visit a left
            // tie group in increasing index order, matching the original sort.
            while left_start > 0 && distance(left_start - 1) == left_distance {
                left_start -= 1;
            }
            left = left_start;
        }
        if left < left_end && (right == pts.len() || left_distance <= right_distance) {
            nearest.push((left, left_distance));
            left += 1;
        } else {
            nearest.push((right, right_distance));
            right += 1;
            if right < pts.len() {
                right_distance = distance(right);
            }
        }
    }
}

fn loess_fit(local: &mut [(f64, f64, f64)], x0: f64) -> Option<f64> {
    let &(x_ref, y_ref, max_weight) = local.first()?;
    if max_weight == 0.0 {
        return None;
    }

    // Anchor at the nearest observation, not a possibly distant query. Scaling
    // keeps the moments bounded without an epsilon tied to the units of x.
    let (x_scale, y_scale) = local
        .iter()
        .filter(|p| p.2 > 0.0)
        .fold((0.0_f64, 0.0_f64), |(xs, ys), &(x, y, _)| {
            (xs.max((x - x_ref).abs()), ys.max(y.abs()))
        });
    let (mut sw, mut sx, mut sy) = (0.0, 0.0, 0.0);
    for (x, y, w) in local.iter_mut().filter(|p| p.2 > 0.0) {
        *x = if x_scale == 0.0 {
            0.0
        } else {
            (*x - x_ref) / x_scale
        };
        let difference = *y - y_ref;
        *y = if y_scale == 0.0 {
            0.0
        } else if difference.is_finite() {
            difference / y_scale
        } else {
            // Opposite-sign finite y values can overflow before division.
            *y / y_scale - y_ref / y_scale
        };
        *w /= max_weight;
        sw += *w;
        sx += *w * *x;
        sy += *w * *y;
    }
    let mean_x = sx / sw;
    let mean_y = sy / sw;
    let (mut variance, mut covariance) = (0.0, 0.0);
    for &(x, y, w) in local.iter().filter(|p| p.2 > 0.0) {
        let dx = x - mean_x;
        variance += w * dx * dx;
        covariance += w * dx * (y - mean_y);
    }
    let prediction = if variance == 0.0 {
        mean_y
    } else {
        let query_x = (x0 - x_ref) / x_scale;
        (covariance / variance).mul_add(query_x - mean_x, mean_y)
    };
    // Fusing restoration also avoids an overflowing product when y_ref cancels it.
    let y0 = prediction.mul_add(y_scale, y_ref);
    y0.is_finite().then_some(y0)
}

/// `v.clamp(lo, hi)` that can't panic. `f64::clamp` panics when `lo > hi` or
/// either bound is NaN, and bounds built from label sizes or data can be
/// either: a label wider than the plot, or a span outside it. Inverted bounds
/// give their midpoint (an oversized label is centred), and a NaN bound leaves
/// `v` as it is. Otherwise the result is exactly `v.clamp(lo, hi)`.
pub(crate) fn clamp_fit(v: f64, lo: f64, hi: f64) -> f64 {
    if lo <= hi {
        v.clamp(lo, hi)
    } else if lo.is_nan() || hi.is_nan() {
        v
    } else {
        (lo + hi) / 2.0
    }
}

/// Most labels [`repel_labels`] will lay out. Beyond it the labels keep their
/// starting positions (just above each point in the kuva renderers).
pub const MAX_REPEL_LABELS: usize = 1_000;

/// One label for the force-directed [`repel_labels`] layout. `pos` is the label
/// box centre (mutated in place); `anchor` is the fixed data point it belongs to;
/// `half_w`/`half_h` are half the label's bounding-box width/height in pixels.
#[derive(Debug, Clone, Copy)]
pub struct RepelItem {
    pub anchor: (f64, f64),
    pub half_w: f64,
    pub half_h: f64,
    pub pos: (f64, f64),
}

/// Force-directed label placement (ggrepel / adjustText style).
///
/// Iteratively pushes label boxes off each other and off every anchor point,
/// with a weak spring pulling each label back toward its own anchor, then clamps
/// each into `bounds` = `(x_min, y_min, x_max, y_max)`. Mutates `items[*].pos`.
/// O(iterations · n²); intended for the small top-N label set, not every point.
///
/// More than [`MAX_REPEL_LABELS`] items are left where they are: when that
/// many labels crowd together they keep overlapping, so every iteration costs
/// about n² checks whatever the layout does. The kuva renderers report this
/// with a `labels.repel_skipped` warning.
pub fn repel_labels(items: &mut [RepelItem], bounds: (f64, f64, f64, f64), iterations: usize) {
    let n = items.len();
    if n == 0 || n > MAX_REPEL_LABELS {
        return;
    }
    let (xmin, ymin, xmax, ymax) = bounds;
    let pad = 2.0;
    let spring = 0.02;
    let step = 0.6;

    for _ in 0..iterations {
        let mut force = vec![(0.0_f64, 0.0_f64); n];

        // Label vs label: resolve AABB overlap along the axis of least penetration.
        for i in 0..n {
            for j in (i + 1)..n {
                let dx = items[i].pos.0 - items[j].pos.0;
                let dy = items[i].pos.1 - items[j].pos.1;
                let ox = (items[i].half_w + items[j].half_w + pad) - dx.abs();
                let oy = (items[i].half_h + items[j].half_h + pad) - dy.abs();
                if ox > 0.0 && oy > 0.0 {
                    if ox <= oy {
                        let s = if dx == 0.0 { 1.0 } else { dx.signum() };
                        force[i].0 += ox * 0.5 * s;
                        force[j].0 -= ox * 0.5 * s;
                    } else {
                        let s = if dy == 0.0 { 1.0 } else { dy.signum() };
                        force[i].1 += oy * 0.5 * s;
                        force[j].1 -= oy * 0.5 * s;
                    }
                }
            }
        }

        // Label vs every anchor point: push the label box off overlapping points.
        for i in 0..n {
            for k in 0..n {
                let (ax, ay) = items[k].anchor;
                let dx = items[i].pos.0 - ax;
                let dy = items[i].pos.1 - ay;
                let ox = (items[i].half_w + pad) - dx.abs();
                let oy = (items[i].half_h + pad) - dy.abs();
                if ox > 0.0 && oy > 0.0 {
                    if ox <= oy {
                        let s = if dx == 0.0 { 1.0 } else { dx.signum() };
                        force[i].0 += ox * s;
                    } else {
                        // Prefer pushing labels upward when directly over their point.
                        let s = if dy == 0.0 { -1.0 } else { dy.signum() };
                        force[i].1 += oy * s;
                    }
                }
            }
        }

        // Weak spring back to the anchor, then integrate and clamp into bounds.
        for i in 0..n {
            force[i].0 += spring * (items[i].anchor.0 - items[i].pos.0);
            force[i].1 += spring * (items[i].anchor.1 - items[i].pos.1);
            items[i].pos.0 += force[i].0 * step;
            items[i].pos.1 += force[i].1 * step;
            // A label larger than the bounds is centred in them.
            let it = &mut items[i];
            it.pos.0 = clamp_fit(it.pos.0, xmin + it.half_w, xmax - it.half_w);
            it.pos.1 = clamp_fit(it.pos.1, ymin + it.half_h, ymax - it.half_h);
        }
    }
}

/// Most candidate offsets tried for one point (offset 0, then +-1 to +-1000
/// steps).
const SWARM_CANDIDATES: usize = 2001;

/// Largest point radius, in pixels, that [`beeswarm_positions`] lays out. Past
/// it each point covers far more than any canvas, and the offsets would be too
/// big to square, so every point is drawn on the centre line.
pub const MAX_SWARM_RADIUS: f64 = 1e100;

/// Most candidate offsets [`beeswarm_positions`] tries in one call, across all
/// points. Ordinary data, even 10,000 densely packed points, stays well under
/// it. Past it, the remaining points get offset 0.
pub const MAX_SWARM_CANDIDATE_CHECKS: usize = 20_000_000;

/// Greedy beeswarm layout: returns x pixel offsets from group center for each
/// point such that no two points overlap (Euclidean distance ≥ 2*point_r).
/// Placement tries x=0, then ±step, ±2×step, … (step = point_r), up to ±1000
/// steps; a point with no free offset in that range gets 0 and overlaps.
/// A non-finite position also gets 0, and so does every point when the radius
/// is non-finite or over [`MAX_SWARM_RADIUS`].
///
/// Points are placed in order of position, and each candidate is checked only
/// against the latest point placed in the five offset columns around it, so the
/// cost is about linear in the number of points. In total at most
/// [`MAX_SWARM_CANDIDATE_CHECKS`] candidates are tried; the points left after
/// that get offset 0. Rendering reports this with a `swarm.budget` warning.
pub fn beeswarm_positions(y_screen: &[f64], point_r: f64) -> Vec<f64> {
    beeswarm_layout(y_screen, point_r, MAX_SWARM_CANDIDATE_CHECKS).0
}

/// [`beeswarm_positions`] with an explicit budget; the flag is true when the
/// budget ran out and some points were given offset 0 without being placed.
pub(crate) fn beeswarm_layout(y_screen: &[f64], point_r: f64, budget: usize) -> (Vec<f64>, bool) {
    let n = y_screen.len();
    if n == 0 {
        return (vec![], false);
    }
    // The column argument below needs offsets that stay finite when squared.
    // A radius past that is far bigger than any canvas, so every point covers
    // all of it and there is nothing to spread: all offsets are 0, in O(n).
    if !point_r.is_finite() || point_r.abs() > MAX_SWARM_RADIUS {
        return (vec![0.0; n], false);
    }

    let mut result = vec![0.0f64; n];
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| y_screen[a].nan_cmp(&y_screen[b]));

    let min_dist_sq = (2.0 * point_r) * (2.0 * point_r);
    let step = point_r;
    const HALF: i64 = (SWARM_CANDIDATES as i64 - 1) / 2;
    // Candidate k maps to column m: 0, +1, -1, +2, -2, ...
    let column = |k: usize| -> i64 {
        if k == 0 {
            0
        } else if k % 2 == 1 {
            k.div_ceil(2) as i64
        } else {
            -(k.div_ceil(2) as i64)
        }
    };
    // The same arithmetic as the candidate offsets, so a column's x is
    // bit-identical to the offset the point in it was given.
    let column_x = |m: i64| -> f64 {
        let magnitude = m.unsigned_abs() as f64 * step;
        if m >= 0 {
            if m == 0 {
                0.0
            } else {
                magnitude
            }
        } else {
            -magnitude
        }
    };
    // Position of the latest point placed in each column. Points are placed in
    // increasing order, so it is the closest one below the current point, and
    // the distance check is monotone in that gap: if the latest point in a
    // column is far enough away, every earlier one is too.
    let mut latest: Vec<Option<f64>> = vec![None; SWARM_CANDIDATES];
    // Each column's x, computed once (`col_x[c + HALF]`).
    let col_x: Vec<f64> = (-HALF..=HALF).map(column_x).collect();
    // A repeated position with nothing changed since gets the same offset.
    let mut memo: Option<(f64, f64)> = None;
    let mut checks = 0usize;
    let mut exhausted = false;

    for &idx in &order {
        let y = y_screen[idx];
        // Non-finite positions: NaN fails every distance check, and an infinite
        // one only meets itself, so all of them end at 0 and none of them blocks
        // a finite point.
        if !y.is_finite() {
            continue;
        }
        if let Some((my, mx)) = memo {
            if my == y {
                result[idx] = mx;
                continue;
            }
        }
        if checks >= budget {
            exhausted = true;
            continue;
        }

        let mut chosen = 0.0;
        let mut chosen_col = 0i64;
        for k in 0..SWARM_CANDIDATES {
            checks += 1;
            let m = column(k);
            let x_try = col_x[(m + HALF) as usize];
            // Columns three or more steps away are at least 3 * point_r off
            // horizontally, so they can never be too close.
            let lo = (m - 2).max(-HALF);
            let hi = (m + 2).min(HALF);
            let mut ok = true;
            for c in lo..=hi {
                let i = (c + HALF) as usize;
                if let Some(py) = latest[i] {
                    let dx = x_try - col_x[i];
                    let dy = y - py;
                    // Too close, or NaN: the old `>=` check failed for both.
                    if matches!(
                        (dx * dx + dy * dy).partial_cmp(&min_dist_sq),
                        None | Some(std::cmp::Ordering::Less)
                    ) {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                chosen = x_try;
                chosen_col = m;
                break;
            }
        }
        let slot = &mut latest[(chosen_col + HALF) as usize];
        if *slot == Some(y) {
            // Nothing changed, so the same position would get the same offset.
            memo = Some((y, chosen));
        } else {
            *slot = Some(y);
            memo = None;
        }
        result[idx] = chosen;
    }

    (result, exhausted)
}

/// The original all-pairs layout, kept as the reference in tests. It has no
/// work limit.
#[cfg(test)]
pub(crate) fn beeswarm_reference(y_screen: &[f64], point_r: f64) -> Vec<f64> {
    let n = y_screen.len();
    if n == 0 {
        return vec![];
    }

    let mut result = vec![0.0f64; n];
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| y_screen[a].nan_cmp(&y_screen[b]));

    let mut placed: Vec<(f64, f64)> = Vec::with_capacity(n);
    let min_dist_sq = (2.0 * point_r) * (2.0 * point_r);
    let step = point_r;

    for &idx in &order {
        let y = y_screen[idx];
        let mut chosen_x = 0.0;

        // k=0 → x=0; k=1 → +step; k=2 → -step; k=3 → +2*step; k=4 → -2*step; …
        for k in 0usize..SWARM_CANDIDATES {
            let x_try = if k == 0 {
                0.0
            } else {
                let magnitude = k.div_ceil(2) as f64 * step;
                if k % 2 == 1 {
                    magnitude
                } else {
                    -magnitude
                }
            };
            let ok = placed.iter().all(|&(px, py)| {
                let dx = x_try - px;
                let dy = y - py;
                dx * dx + dy * dy >= min_dist_sq
            });
            if ok {
                chosen_x = x_try;
                break;
            }
        }

        placed.push((chosen_x, y));
        result[idx] = chosen_x;
    }

    result
}

/// Pearson's signed correlation coefficient, computed from all supplied points.
///
/// Returns `None` for fewer than two points, non-finite coordinates, constant
/// x or y, or spreads too large or too small to square in `f64`, roughly beyond
/// `1e150` or below `1e-150`.
pub fn pearson_corr(data: &[(f64, f64)]) -> Option<f64> {
    CenteredSums::new(data.iter().copied())?.correlation()
}

// ── Phylogenetic tree helpers ─────────────────────────────────────────────────

/// UPGMA hierarchical clustering. Returns `(nodes, root_id)`.
///
/// `labels` should have the same length as `dist` (square symmetric matrix).
/// Every label becomes a leaf. A distance missing because `dist` is smaller
/// than that, or ragged, counts as the largest distance given, so those pairs
/// are joined last.
pub fn upgma(labels: &[&str], dist: &[Vec<f64>]) -> (Vec<crate::plot::phylo::PhyloNode>, usize) {
    use crate::plot::phylo::PhyloNode;

    let n = labels.len();
    assert!(n >= 1, "UPGMA requires at least one label");

    // Create leaf nodes
    let mut nodes: Vec<PhyloNode> = (0..n)
        .map(|i| PhyloNode {
            id: i,
            label: Some(labels[i].to_string()),
            parent: None,
            children: Vec::new(),
            branch_length: 0.0,
            support: None,
        })
        .collect();

    if n == 1 {
        return (nodes, 0);
    }

    // Working distance matrix (extended to hold internal nodes)
    let given = |i: usize, j: usize| dist.get(i).and_then(|r| r.get(j)).copied();
    let missing = (0..n)
        .flat_map(|i| (0..n).filter_map(move |j| given(i, j)))
        .filter(|d| d.is_finite())
        .fold(0.0_f64, f64::max);
    let total = 2 * n - 1;
    let mut dm = vec![vec![0.0f64; total]; total];
    for (i, row) in dm.iter_mut().take(n).enumerate() {
        for (j, d) in row.iter_mut().take(n).enumerate() {
            *d = given(i, j).filter(|v| v.is_finite()).unwrap_or(missing);
        }
    }

    let mut active: Vec<usize> = (0..n).collect();
    let mut size: Vec<usize> = vec![1; total];
    let mut height: Vec<f64> = vec![0.0; total];
    let mut next_id = n;

    while active.len() > 1 {
        // Find the pair with minimum distance
        let mut min_d = f64::INFINITY;
        let mut best = (0usize, 1usize); // indices into `active`
        for ai in 0..active.len() {
            for aj in (ai + 1)..active.len() {
                let d = dm[active[ai]][active[aj]];
                if d < min_d {
                    min_d = d;
                    best = (ai, aj);
                }
            }
        }
        let (ai, aj) = best;
        let ci = active[ai];
        let cj = active[aj];

        let h_new = min_d / 2.0;
        let bl_i = (h_new - height[ci]).max(0.0);
        let bl_j = (h_new - height[cj]).max(0.0);

        nodes[ci].branch_length = bl_i;
        nodes[cj].branch_length = bl_j;

        let new_id = next_id;
        let new_size = size[ci] + size[cj];
        next_id += 1;

        nodes.push(PhyloNode {
            id: new_id,
            label: None,
            parent: None,
            children: vec![ci, cj],
            branch_length: 0.0,
            support: None,
        });
        nodes[ci].parent = Some(new_id);
        nodes[cj].parent = Some(new_id);

        size[new_id] = new_size;
        height[new_id] = h_new;

        // Update distances for the new cluster
        for &ck in &active {
            if ck == ci || ck == cj {
                continue;
            }
            let d_new =
                (dm[ck][ci] * size[ci] as f64 + dm[ck][cj] * size[cj] as f64) / new_size as f64;
            dm[ck][new_id] = d_new;
            dm[new_id][ck] = d_new;
        }

        // Remove ci and cj (remove larger index first to keep smaller valid)
        if ai < aj {
            active.remove(aj);
            active.remove(ai);
        } else {
            active.remove(ai);
            active.remove(aj);
        }
        active.push(new_id);
    }

    let root = active[0];
    // Ensure all node ids are consistent
    for (i, node) in nodes.iter_mut().enumerate() {
        node.id = i;
    }
    (nodes, root)
}

/// Convert a scipy / R linkage matrix into a `PhyloNode` tree.
///
/// Each row is `[left_idx, right_idx, distance, n_leaves]`.
/// Original leaf indices are `0..n`; internal nodes get indices `n..`.
pub fn linkage_to_nodes(
    labels: &[&str],
    linkage: &[[f64; 4]],
) -> (Vec<crate::plot::phylo::PhyloNode>, usize) {
    use crate::plot::phylo::PhyloNode;

    let n = labels.len();

    let mut nodes: Vec<PhyloNode> = (0..n)
        .map(|i| PhyloNode {
            id: i,
            label: Some(labels[i].to_string()),
            parent: None,
            children: Vec::new(),
            branch_length: 0.0,
            support: None,
        })
        .collect();

    // Rows come from outside (a scipy or R linkage), so a row may name a node
    // that doesn't exist yet, or one that already has a parent. Such children
    // are dropped, which keeps the result a tree.
    for (row_idx, row) in linkage.iter().enumerate() {
        let new_id = n + row_idx;
        let dist = row[2];
        let h_new = dist / 2.0;
        let mut children = Vec::with_capacity(2);
        for idx in [row[0], row[1]] {
            if !(idx >= 0.0 && idx < new_id as f64) {
                continue;
            }
            let c = idx as usize;
            if nodes[c].parent.is_some() || children.contains(&c) {
                continue;
            }
            // Height of a cluster = half its merge distance
            let height = if c < n { 0.0 } else { linkage[c - n][2] / 2.0 };
            nodes[c].branch_length = (h_new - height).max(0.0);
            nodes[c].parent = Some(new_id);
            children.push(c);
        }

        nodes.push(PhyloNode {
            id: new_id,
            label: None,
            parent: None,
            children,
            branch_length: 0.0,
            support: None,
        });
    }

    let root = nodes.len().saturating_sub(1);
    (nodes, root)
}

// ── Legend columns ───────────────────────────────────────────────────────────

/// Split a flat legend into columns, filled top to bottom and then left to right.
///
/// `lines[i]` is the number of text lines entry `i` occupies (a wrapped label
/// takes more than one). A column holds at most `budget` lines; an entry taller
/// than the budget gets a column to itself. When more than one column is needed
/// the columns are balanced: the per-column cap is lowered to the smallest value
/// that still needs no extra column, so the last column is not left nearly empty.
///
/// Returns one entry-index range per column. A list that fits returns a single
/// range, so callers can treat `len() > 1` as "reflowed". Shared by the margin
/// reservation (`ComputedLayout::from_layout`) and the legend renderer so the two
/// always agree on the column count.
pub(crate) fn legend_columns(lines: &[usize], budget: usize) -> Vec<std::ops::Range<usize>> {
    let budget = budget.max(1);
    let base = legend_greedy(lines, budget);
    if base.len() <= 1 {
        return base;
    }
    let k = base.len();
    let total = lines.iter().fold(0usize, |a, &l| a.saturating_add(l));
    let tallest = lines.iter().copied().max().unwrap_or(1);
    let cap = total.div_ceil(k).max(tallest);
    // The smallest cap below the budget that needs no more than `k` columns. Raising the
    // cap never adds a column, so this is a binary search; stepping the cap up one line at
    // a time took as many steps as the tallest column has lines.
    match smallest_cap(cap, budget.saturating_sub(1), |c| {
        legend_column_count(lines, c) <= k
    }) {
        Some(c) => legend_greedy(lines, c),
        None => base,
    }
}

/// Columns of at most `cap` lines, filled greedily in order.
fn legend_greedy(lines: &[usize], cap: usize) -> Vec<std::ops::Range<usize>> {
    let mut cols = Vec::new();
    let (mut start, mut used) = (0usize, 0usize);
    for (i, &l) in lines.iter().enumerate() {
        if used > 0 && used.saturating_add(l) > cap {
            cols.push(start..i);
            start = i;
            used = 0;
        }
        used = used.saturating_add(l);
    }
    cols.push(start..lines.len());
    cols
}

/// Number of columns [`legend_columns`] gives for `lines` and `budget`. Balancing never
/// changes the column count, so this is the count of the greedy fill. It never grows as
/// `budget` grows.
pub(crate) fn legend_column_count(lines: &[usize], budget: usize) -> usize {
    let cap = budget.max(1);
    let mut cols = 1;
    let mut used = 0usize;
    for &l in lines {
        if used > 0 && used.saturating_add(l) > cap {
            cols += 1;
            used = 0;
        }
        used = used.saturating_add(l);
    }
    cols
}

/// Smallest `c` in `lo..=hi` for which `ok(c)` holds, where `ok` is false up to some point
/// and true from there on. `None` when it holds for none of them.
pub(crate) fn smallest_cap(lo: usize, hi: usize, ok: impl Fn(usize) -> bool) -> Option<usize> {
    if lo > hi || !ok(hi) {
        return None;
    }
    let (mut lo, mut hi) = (lo, hi);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if ok(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    Some(lo)
}

// ── Text utilities ───────────────────────────────────────────────────────────

/// Wrap `text` if `max_chars` is `Some`, otherwise return the text as a single-element vec.
///
/// Convenience wrapper around [`wrap_text`] for call sites that hold an
/// `Option<usize>` wrap setting.
pub fn wrap_or_single(text: &str, max_chars: Option<usize>) -> Vec<String> {
    match max_chars {
        Some(mc) => wrap_text(text, mc),
        None => vec![text.to_string()],
    }
}

/// Word-wrap `text` so that no line exceeds `max_chars` characters.
///
/// - Splits on existing `\n` first (preserving intentional line breaks).
/// - Within each segment, breaks at whitespace boundaries.
/// - A single word longer than `max_chars` is hard-broken at the limit.
/// - Returns `vec![text.to_string()]` when wrapping is unnecessary or disabled
///   (`max_chars == 0`).
pub fn wrap_text(text: &str, max_chars: usize) -> Vec<String> {
    if max_chars == 0 || (text.chars().count() <= max_chars && !text.contains('\n')) {
        return vec![text.to_string()];
    }

    let mut result = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            result.push(String::new());
            continue;
        }
        let words: Vec<&str> = paragraph.split_whitespace().collect();
        if words.is_empty() {
            result.push(String::new());
            continue;
        }
        let mut line = String::new();
        let mut line_chars: usize = 0;
        for word in words {
            let word_chars = word.chars().count();
            if word_chars > max_chars {
                // Flush current line if non-empty.
                if !line.is_empty() {
                    result.push(std::mem::take(&mut line));
                }
                // Hard-break the long word.
                let mut chunk = String::new();
                let mut chunk_len = 0;
                for c in word.chars() {
                    chunk.push(c);
                    chunk_len += 1;
                    if chunk_len == max_chars {
                        result.push(chunk);
                        chunk = String::new();
                        chunk_len = 0;
                    }
                }
                // Leftover becomes the start of the next line.
                line = chunk;
                line_chars = chunk_len;
            } else if line.is_empty() {
                line = word.to_string();
                line_chars = word_chars;
            } else if line_chars + 1 + word_chars <= max_chars {
                line.push(' ');
                line.push_str(word);
                line_chars += 1 + word_chars;
            } else {
                result.push(line);
                line = word.to_string();
                line_chars = word_chars;
            }
        }
        if !line.is_empty() {
            result.push(line);
        }
    }
    if result.is_empty() {
        result.push(String::new());
    }
    result
}

/// Inverse normal CDF (probit function) — Acklam's rational approximation.
/// Accurate to ~9 significant digits for p ∈ (0, 1).
pub fn probit(p: f64) -> f64 {
    if p <= 0.0 {
        return f64::NEG_INFINITY;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }

    #[allow(clippy::excessive_precision)]
    const A: [f64; 6] = [
        -3.969683028665376e+01,
        2.209460984245205e+02,
        -2.759285104469687e+02,
        1.38357751867269e+02,
        -3.066479806614716e+01,
        2.506628277459239e+00,
    ];
    #[allow(clippy::excessive_precision)]
    const B: [f64; 5] = [
        -5.447609879822406e+01,
        1.615858368580409e+02,
        -1.556989798598866e+02,
        6.680131188771972e+01,
        -1.328068155288572e+01,
    ];
    #[allow(clippy::excessive_precision)]
    const C: [f64; 6] = [
        -7.784894002430293e-03,
        -3.223964580411365e-01,
        -2.400758277161838e+00,
        -2.549732539343734e+00,
        4.374664141464968e+00,
        2.938163982698783e+00,
    ];
    #[allow(clippy::excessive_precision)]
    const D: [f64; 4] = [
        7.784695709041462e-03,
        3.224671290700398e-01,
        2.445134137142996e+00,
        3.754408661907416e+00,
    ];

    const P_LOW: f64 = 0.02425;
    const P_HIGH: f64 = 1.0 - P_LOW;

    if p < P_LOW {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= P_HIGH {
        let q = p - 0.5;
        let r = q * q;
        q * (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5])
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    }
}

/// Spread labels along one line so none overlap, moving each as little as possible.
///
/// `items` are `(ideal_centre, width)` pairs. Labels keep their left-to-right
/// order and end at least `gap` apart, inside `[lo, hi]`. Labels that would
/// overlap form a group, centred on the mean of its members' ideal positions
/// (the least-squares placement), so close neighbours push apart symmetrically.
/// Returns each label's centre and the index of the group it ended up in.
///
/// Runs in O(n log n): a group is a contiguous run of the x-sorted labels, so it
/// only needs its range, total width and a running sum, and each merge is O(1).
pub(crate) fn spread_labels(
    items: &[(f64, f64)],
    gap: f64,
    lo: f64,
    hi: f64,
) -> (Vec<f64>, Vec<usize>) {
    struct Group {
        /// Index into `order` of the group's first label.
        first: usize,
        len: usize,
        /// Sum over members of (ideal centre - centre relative to the group's
        /// left edge): `sum / len` is the least-squares left edge.
        sum: f64,
        start: f64,
        width: f64,
    }
    let place = |g: &mut Group| {
        let ideal = g.sum / g.len as f64;
        g.start = if g.width >= hi - lo {
            lo + (hi - lo - g.width) / 2.0
        } else {
            ideal.clamp(lo, hi - g.width)
        };
    };

    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| items[a].0.total_cmp(&items[b].0));
    let mut groups: Vec<Group> = Vec::new();
    for (pos, &idx) in order.iter().enumerate() {
        let (x, w) = items[idx];
        let mut g = Group {
            first: pos,
            len: 1,
            sum: x - w / 2.0,
            start: 0.0,
            width: w,
        };
        place(&mut g);
        groups.push(g);
        while groups.len() >= 2 {
            let last = groups.len() - 1;
            let (prev, cur) = (&groups[last - 1], &groups[last]);
            if prev.start + prev.width + gap <= cur.start {
                break;
            }
            let cur = groups.pop().expect("two groups");
            let prev = groups.last_mut().expect("two groups");
            // Every member of `cur` now sits `shift` further from the left edge.
            let shift = prev.width + gap;
            prev.sum += cur.sum - cur.len as f64 * shift;
            prev.len += cur.len;
            prev.width += gap + cur.width;
            place(prev);
        }
    }

    let mut centres = vec![0.0; items.len()];
    let mut group_of = vec![0; items.len()];
    for (gi, g) in groups.iter().enumerate() {
        let mut left = g.start;
        for &m in &order[g.first..g.first + g.len] {
            let w = items[m].1;
            centres[m] = left + w / 2.0;
            group_of[m] = gi;
            left += w + gap;
        }
    }
    (centres, group_of)
}

#[cfg(test)]
mod tests {

    use super::{beeswarm_layout, beeswarm_reference, MAX_SWARM_RADIUS};
    use super::{legend_column_count, legend_columns, legend_greedy, smallest_cap};

    /// `legend_columns` as it was, stepping the cap up one line at a time.
    fn legend_columns_reference(lines: &[usize], budget: usize) -> Vec<std::ops::Range<usize>> {
        let budget = budget.max(1);
        let base = legend_greedy(lines, budget);
        if base.len() <= 1 {
            return base;
        }
        let k = base.len();
        let total: usize = lines.iter().sum();
        let tallest = lines.iter().copied().max().unwrap_or(1);
        let mut cap = total.div_ceil(k).max(tallest);
        while cap < budget {
            let cols = legend_greedy(lines, cap);
            if cols.len() <= k {
                return cols;
            }
            cap += 1;
        }
        base
    }

    #[test]
    fn legend_columns_match_the_stepped_search() {
        let mut state: u64 = 12345;
        let mut rnd = |n: u64| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 33) % n) as usize
        };
        for _ in 0..5000 {
            let n = 1 + rnd(12);
            let lines: Vec<usize> = (0..n).map(|_| 1 + rnd(6)).collect();
            let budget = rnd(25);
            assert_eq!(
                legend_columns(&lines, budget),
                legend_columns_reference(&lines, budget),
                "{lines:?} {budget}"
            );
            // The budget an explicit column count picks: the stepped search.
            let want = 1 + rnd(n as u64);
            let total: usize = lines.iter().sum();
            let lo = total.div_ceil(want).max(*lines.iter().max().unwrap());
            let mut stepped = lo;
            while legend_columns_reference(&lines, stepped).len() > want {
                stepped += 1;
            }
            let found = smallest_cap(lo, lo.max(total), |b| {
                legend_column_count(&lines, b) <= want
            });
            assert_eq!(found, Some(stepped), "{lines:?} want {want}");
        }
    }

    #[test]
    fn legend_columns_with_very_tall_entries_finish_quickly() {
        // Two columns of [200M, 400M] and [200M] lines: balancing starts the search at
        // 400M (half the total) and the answer is 600M, so stepping one line at a time
        // would take 2 x 10^8 steps.
        let lines = vec![200_000_000, 400_000_000, 200_000_000];
        let start = std::time::Instant::now();
        let cols = legend_columns(&lines, 700_000_000);
        assert_eq!(cols, vec![0..2, 2..3]);
        let b = smallest_cap(400_000_000, 800_000_000, |b| {
            legend_column_count(&lines, b) <= 2
        });
        assert_eq!(b, Some(600_000_000));
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn beeswarm_matches_the_all_pairs_layout() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let specials = [
            f64::NAN,
            -f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            0.0,
            -0.0,
            1e300,
            -1e300,
            5e-324,
        ];
        let radii = [
            3.0,
            0.5,
            1.0,
            7.25,
            0.0,
            -2.0,
            1e-160,
            5e-324,
            1e90,
            1e120,
            f64::NAN,
        ];
        for case in 0..250 {
            let n = (next() % 300) as usize;
            let r = radii[case % radii.len()];
            let scale = [1.0, 10.0, 100.0, 1e-3][(next() % 4) as usize];
            let ys: Vec<f64> = (0..n)
                .map(|_| match next() % 10 {
                    // Heavy ties, so columns fill and points run out of room.
                    0..=3 => (next() % 4) as f64 * scale,
                    4 => specials[(next() % specials.len() as u64) as usize],
                    _ => (next() % 1_000_000) as f64 / 1_000_000.0 * 50.0 * scale,
                })
                .collect();
            let (got, exhausted) = beeswarm_layout(&ys, r, usize::MAX);
            // Radii the layout doesn't spread give every point offset 0.
            let want = if r.is_finite() && r.abs() <= MAX_SWARM_RADIUS {
                beeswarm_reference(&ys, r)
            } else {
                vec![0.0; ys.len()]
            };
            assert!(!exhausted);
            let gb: Vec<u64> = got.iter().map(|v| v.to_bits()).collect();
            let wb: Vec<u64> = want.iter().map(|v| v.to_bits()).collect();
            assert_eq!(gb, wb, "case {case}, r {r}, ys {ys:?}");
        }
    }

    #[test]
    fn beeswarm_saturates_like_the_all_pairs_layout() {
        // 1,100 equal values: 1,001 fit side by side (every other column),
        // the rest overlap at 0. Plus a second, slightly higher cluster.
        let mut ys = vec![10.0; 1_100];
        ys.extend((0..300).map(|i| 10.5 + i as f64 * 1e-9));
        let (got, _) = beeswarm_layout(&ys, 3.0, usize::MAX);
        assert_eq!(got, beeswarm_reference(&ys, 3.0));
        assert!(got.iter().filter(|&&x| x == 0.0).count() > 99);
    }

    /// Finding 01RjBVQx: a radius over the limit fell back to the all-pairs
    /// layout, which has no budget, so 100,000 points took minutes. They now
    /// all get offset 0 at once. The time limit is far above the O(n) cost.
    #[test]
    fn beeswarm_with_a_huge_radius_is_linear() {
        let ys: Vec<f64> = (0..100_000).map(|i| (i % 500) as f64 * 0.1).collect();
        for r in [1e101, 1e200, f64::INFINITY, f64::NAN, -1e300] {
            let t = std::time::Instant::now();
            let (got, exhausted) = beeswarm_layout(&ys, r, super::MAX_SWARM_CANDIDATE_CHECKS);
            assert!(t.elapsed().as_secs_f64() < 2.0, "r {r}: {:?}", t.elapsed());
            assert!(!exhausted);
            assert!(got.iter().all(|&x| x == 0.0), "r {r}");
        }
    }

    #[test]
    fn beeswarm_budget_gives_the_rest_offset_zero() {
        let ys: Vec<f64> = (0..50).map(|i| i as f64 * 1e-6).collect();
        let full = beeswarm_reference(&ys, 3.0);
        // Each point tries one more candidate than the last: 1 + 3 + 5 + ...
        let (got, exhausted) = beeswarm_layout(&ys, 3.0, 100);
        assert!(exhausted);
        let placed = got.iter().zip(&full).take_while(|(a, b)| a == b).count();
        assert!((5..50).contains(&placed), "placed {placed}");
        assert!(got[placed..].iter().all(|&x| x == 0.0));
        assert!(!beeswarm_layout(&ys, 3.0, usize::MAX).1);
    }

    #[test]
    fn log_range_contains_data_just_past_a_power_of_ten() {
        // `log10(1000.0.next_up())` rounds to exactly 3.0; the axis must still
        // reach past the data (case from PR #145).
        let hi = 1000.0_f64.next_up();
        assert_eq!(auto_nice_range_log(0.001, hi), (0.001, 10_000.0));
        let (lo, top) = auto_nice_range_log(0.1, 1.0 + f64::EPSILON);
        assert_eq!((lo, top), (0.1, 2.0));
        let lo = 0.001_f64.next_down();
        let (min, _) = auto_nice_range_log(lo, 10.0);
        assert!(min <= lo, "axis min {min} must not exceed data min {lo}");
    }
    use super::spread_labels;

    #[test]
    fn spread_labels_leaves_separate_labels_alone() {
        let (c, g) = spread_labels(&[(10.0, 6.0), (50.0, 6.0)], 2.0, 0.0, 100.0);
        assert_eq!(c, vec![10.0, 50.0]);
        assert_ne!(g[0], g[1]);
    }

    #[test]
    fn spread_labels_pushes_close_labels_apart_symmetrically() {
        // Ideal centres 2 apart, each 10 wide with a 2 px gap: they end 12 apart,
        // centred on their mean.
        let (c, g) = spread_labels(&[(52.0, 10.0), (50.0, 10.0)], 2.0, 0.0, 100.0);
        assert!(
            (c[1] - 45.0).abs() < 1e-9 && (c[0] - 57.0).abs() < 1e-9,
            "{c:?}"
        );
        assert_eq!(g[0], g[1]);
    }

    #[test]
    fn spread_labels_keeps_order_and_chains_groups() {
        let (c, _) = spread_labels(&[(10.0, 8.0), (12.0, 8.0), (14.0, 8.0)], 1.0, -100.0, 100.0);
        assert!(c[0] < c[1] && c[1] < c[2]);
        assert!(c[1] - c[0] >= 9.0 - 1e-9 && c[2] - c[1] >= 9.0 - 1e-9);
        assert!((c[1] - 12.0).abs() < 1e-9, "middle stays put: {c:?}");
    }

    #[test]
    fn spread_labels_is_fast_and_centred_when_all_labels_collide() {
        // Used to re-sum every member on each merge (quadratic). 200,000 labels
        // at one point form one group centred on that point.
        let n = 200_000;
        let items = vec![(0.0, 1.0); n];
        let start = std::time::Instant::now();
        let (c, g) = spread_labels(&items, 1.0, -1e9, 1e9);
        assert!(start.elapsed().as_secs() < 5, "took {:?}", start.elapsed());
        assert!(g.iter().all(|&gi| gi == 0));
        let mean = c.iter().sum::<f64>() / n as f64;
        assert!(mean.abs() < 1e-3, "centred: {mean}");
        assert!(c.windows(2).all(|w| (w[1] - w[0] - 2.0).abs() < 1e-6));
    }

    #[test]
    fn spread_labels_stays_inside_the_bounds() {
        let (c, _) = spread_labels(&[(1.0, 10.0), (99.0, 10.0)], 2.0, 0.0, 100.0);
        assert!(
            (c[0] - 5.0).abs() < 1e-9 && (c[1] - 95.0).abs() < 1e-9,
            "{c:?}"
        );
    }

    use super::*;

    #[test]
    fn linear_fit_keeps_representable_extrapolation() {
        let fit = linear_fit([(-1e-3, -1e-3), (1e-3, 1e-3)]).unwrap();
        assert_eq!(fit.predict(-1e308), Some(-1e308));
        assert_eq!(fit.predict(1e308), Some(1e308));
        assert_eq!(fit.predict(f64::NAN), None);
        assert_eq!(fit.predict(f64::INFINITY), None);
        let fit = linear_fit([(0.0, 0.0), (1.0, 2.0)]).unwrap();
        assert_eq!(fit.predict(f64::MAX), None);
    }

    #[test]
    fn linear_ticks_preserve_tiny_and_subnormal_steps() {
        for step in [1e-12, 1e-310] {
            let ticks = generate_ticks_with_step(0.0, 4.0 * step, step);
            assert_eq!(ticks, (0..=4).map(|k| k as f64 * step).collect::<Vec<_>>());
        }
        let smallest = f64::from_bits(1);
        assert_eq!(generate_ticks(0.0, smallest, 5), [0.0, smallest]);
        let ticks = generate_ticks(0.0, 1e-310, 5);
        assert_eq!(ticks.len(), 6);
        assert!(ticks
            .iter()
            .all(|v| v.is_finite() && (0.0..=1e-310).contains(v)));
        assert!(ticks.windows(2).all(|p| p[0] < p[1]));
    }

    #[test]
    fn linear_ticks_skip_unrepresentable_positions() {
        for lo in [-1e20_f64, 1e20] {
            let hi = lo.next_up();
            for step in [2500.0, 1e-9, 1e-20, 1e-320] {
                assert_eq!(generate_ticks_with_step(lo, hi, step), [lo, hi]);
            }
            assert_eq!(generate_ticks(lo, hi, 6), [lo, hi]);
        }
        for (lo, hi) in [
            (-f64::MAX, (-f64::MAX).next_up()),
            (f64::MAX.next_down(), f64::MAX),
        ] {
            assert_eq!(generate_ticks_with_step(lo, hi, 2e292), [lo, hi]);
            assert_eq!(generate_ticks(lo, hi, 1), [lo, hi]);
        }
    }

    #[test]
    fn linear_ticks_keep_spacing_at_large_offsets() {
        let min = 43481.24576689991_f64;
        let max = 43481.24576689998;
        let expected = std::iter::successors(Some(min), |&value| Some(value.next_up()))
            .take(10)
            .collect::<Vec<_>>();
        assert_eq!(generate_ticks(min, max, 9), expected);
        assert_eq!(generate_ticks_with_step(min, max, 5e-12), expected);
        let ticks = generate_ticks(1e9, 1e9 + 1.0, 5);
        assert!(ticks.len() >= 5);
        assert!(ticks.windows(2).all(|p| p[0] < p[1]));
        assert!(ticks.iter().all(|v| (1e9..=1e9 + 1.0).contains(v)));
        // Decimal-looking endpoints need not be exact multiples of a binary step.
        assert_eq!(
            generate_ticks_with_step(-0.3, 0.3, 0.1),
            [-0.2, -0.1, 0.0, 0.1, 0.2]
        );
    }

    #[test]
    fn bin_ticks_preserve_representable_boundaries() {
        for (lo, width) in [(0.0, 1e-12), (0.0, 1e-310), (1e20, 16384.0)] {
            for bins in [4, 30] {
                let hi = lo + bins as f64 * width;
                let multiplier = if bins == 4 { 1 } else { 6 };
                assert_eq!(
                    generate_ticks_bin_aligned(lo, hi, width, 6),
                    (0..=bins / multiplier)
                        .map(|k| lo + (k * multiplier) as f64 * width)
                        .collect::<Vec<_>>()
                );
            }
        }
        let lo = -3.1611038473044104;
        let hi = 89.87440451078888;
        let width = (hi - lo) / 403.0;
        let ticks = generate_ticks_bin_aligned(lo, hi, width, 9);
        assert_eq!(ticks.len(), 2);
        assert_eq!(ticks[1], hi);
        for lo in [-1e20_f64, 1e20] {
            let hi = lo.next_up();
            let width = (hi - lo) / 1_000_000_000.0;
            assert_eq!(
                generate_ticks_bin_aligned(lo, hi, width, 1_000_000_001),
                [lo, hi]
            );
        }
    }

    #[test]
    fn bin_ticks_handle_a_large_prime_count() {
        for target in [6, 1_000_000_006] {
            assert_eq!(
                generate_ticks_bin_aligned(0.0, 1_000_000_007.0, 1.0, target),
                [0.0, 1_000_000_007.0]
            );
        }
    }

    #[test]
    fn minor_ticks_preserve_representable_subdivisions() {
        let ticks = generate_minor_ticks(&[0.0, 1e-12, 2e-12], 5);
        assert_eq!(ticks.len(), 8);
        assert!(ticks.windows(2).all(|p| p[0] < p[1]));
        for (actual, expected) in ticks.iter().zip([
            2e-13, 4e-13, 6e-13, 8e-13, 1.2e-12, 1.4e-12, 1.6e-12, 1.8e-12,
        ]) {
            assert!((actual - expected).abs() <= 4.0 * f64::EPSILON * expected);
        }
        let smallest = f64::from_bits(1);
        assert_eq!(generate_minor_ticks(&[0.0, 2.0 * smallest], 5), [smallest]);
        assert_eq!(
            generate_minor_ticks(&[0.0, 5.0 * smallest], 3),
            [2.0 * smallest, 3.0 * smallest]
        );
        assert!(generate_minor_ticks(&[1e20, 1e20_f64.next_up()], 5).is_empty());
        assert!(generate_minor_ticks(&[1e20, 1e20_f64.next_up()], u32::MAX).is_empty());
        let middle = 1e20_f64.next_up();
        assert_eq!(
            generate_minor_ticks(&[1e20, middle.next_up()], u32::MAX),
            [middle]
        );
        for endpoint in [1e8, 1e20, 1e308] {
            let ticks = generate_minor_ticks(&[-endpoint, endpoint], 6);
            assert_eq!(ticks.len(), 5);
            assert_eq!(ticks[2], 0.0);
            assert_eq!(ticks[0], -ticks[4]);
            assert_eq!(ticks[1], -ticks[3]);
        }
        assert_eq!(
            generate_minor_ticks(&[-5.406240039962616e-308, -5.406240039962612e-308], 6).len(),
            3
        );
        assert_eq!(generate_minor_ticks(&[-1e20, 2e20], 3), [0.0, 1e20]);
        let ticks = generate_minor_ticks(&[-1e308, 1e308], 5);
        for (actual, expected) in ticks.iter().zip([-6e307, -2e307, 2e307, 6e307]) {
            assert!(actual.is_finite());
            assert!((actual - expected).abs() <= 4.0 * f64::EPSILON * expected.abs());
        }
        assert_eq!(ticks.len(), 4);
    }

    #[test]
    fn minor_ticks_refuse_to_outgrow_the_axis() {
        // Used to visit and keep about four billion positions.
        assert!(generate_minor_ticks(&[0.0, 1.0], u32::MAX).is_empty());
        assert!(generate_minor_ticks(&[0.0, 1.0], 1_000_000).is_empty());
        // The limit covers all gaps together.
        let majors: Vec<f64> = (0..=1_000).map(f64::from).collect();
        assert!(generate_minor_ticks(&majors, 1_000).is_empty());
        // Up to the limit, every position is kept.
        let at_limit = MAX_LINEAR_TICKS as u32 + 1;
        assert_eq!(
            generate_minor_ticks(&[0.0, 1.0], at_limit).len(),
            MAX_LINEAR_TICKS
        );
        assert!(generate_minor_ticks(&[0.0, 1.0], at_limit + 1).is_empty());
        assert_eq!(generate_minor_ticks(&majors, 100).len(), 1_000 * 99);
    }

    #[test]
    fn tick_generators_omit_non_finite_grids() {
        for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(generate_ticks(invalid, 1.0, 5).is_empty());
            assert!(generate_ticks_with_step(0.0, invalid, 0.25).is_empty());
            assert!(generate_ticks_with_step(0.0, 1.0, invalid).is_empty());
            assert!(generate_ticks_bin_aligned(0.0, 1.0, invalid, 5).is_empty());
            assert!(generate_minor_ticks(&[0.0, invalid], 5).is_empty());
        }
    }

    #[test]
    fn linear_ticks_refuse_to_outgrow_the_axis() {
        // A step below half an ULP sends the float walk across the whole range.
        // [1, 2] holds 2^52 floats, so the count has to be rejected outright
        // rather than walked.
        assert!(generate_ticks_with_step(1.0, 2.0, f64::from_bits(1)).is_empty());
        assert!(generate_ticks_with_step(0.0, 1.0, f64::from_bits(1)).is_empty());
        // The indexed path overruns without ever losing finiteness: these counts
        // are representable, just far past anything an axis could draw.
        assert!(generate_ticks_with_step(0.0, 1.0, 1e-16).is_empty());
        assert!(generate_ticks_with_step(0.0, 1.0, 1e-9).is_empty());
        // Ordinary dense requests are untouched on both sides of the bound.
        let dense = generate_ticks_with_step(0.0, 1.0, 1e-4);
        assert!(dense.len() > 9_000 && dense.len() < MAX_LINEAR_TICKS);
        assert!(dense.windows(2).all(|p| p[0] < p[1]));
        assert_eq!(generate_ticks_with_step(0.0, 1.0, 0.1).len(), 11);
        // A short walk still returns every float it finds.
        for lo in [-1e20_f64, 1e20] {
            assert_eq!(generate_ticks_with_step(lo, lo.next_up(), 2500.0).len(), 2);
        }
    }

    #[test]
    fn ordered_bits_counts_representable_values() {
        // Adjacent floats differ by one in the total order, including across zero.
        for value in [-1e20_f64, -1.0, -f64::MIN_POSITIVE, 0.0, 1.0, 1e20] {
            assert_eq!(ordered_bits(value.next_up()) - ordered_bits(value), 1);
        }
        assert_eq!(ordered_bits(0.0) - ordered_bits(-0.0), 1);
        assert_eq!(ordered_bits(2.0) - ordered_bits(1.0), 1u64 << 52);
        // Monotone across the whole finite range, so the subtraction never wraps.
        assert!(ordered_bits(f64::MAX) > ordered_bits(-f64::MAX));
    }

    // ── repel_labels ─────────────────────────────────────────────────────

    #[test]
    fn repel_separates_overlapping_labels() {
        // Three identical boxes stacked on the same spot must end up non-overlapping.
        let mk = |x: f64, y: f64| RepelItem {
            anchor: (x, y),
            half_w: 20.0,
            half_h: 6.0,
            pos: (x, y),
        };
        let mut items = vec![mk(100.0, 100.0), mk(100.0, 100.0), mk(100.0, 100.0)];
        repel_labels(&mut items, (0.0, 0.0, 400.0, 400.0), 300);
        // Force-directed layout minimizes but does not guarantee zero overlap; allow a
        // small tolerance (roughly the internal padding). The key property is that the
        // stacked boxes are pushed clearly apart rather than staying coincident.
        let tol = 3.0;
        for i in 0..items.len() {
            for j in (i + 1)..items.len() {
                let dx = (items[i].pos.0 - items[j].pos.0).abs();
                let dy = (items[i].pos.1 - items[j].pos.1).abs();
                let overlap = dx < items[i].half_w + items[j].half_w - tol
                    && dy < items[i].half_h + items[j].half_h - tol;
                assert!(
                    !overlap,
                    "labels {i} and {j} still overlap: dx={dx}, dy={dy}"
                );
            }
        }
    }

    #[test]
    fn repel_keeps_labels_within_bounds() {
        let mut items: Vec<RepelItem> = (0..8)
            .map(|_| RepelItem {
                anchor: (200.0, 200.0),
                half_w: 15.0,
                half_h: 6.0,
                pos: (200.0, 200.0),
            })
            .collect();
        let bounds = (10.0, 10.0, 390.0, 390.0);
        repel_labels(&mut items, bounds, 200);
        for it in &items {
            assert!(
                it.pos.0 >= bounds.0 + it.half_w - 1e-6 && it.pos.0 <= bounds.2 - it.half_w + 1e-6
            );
            assert!(
                it.pos.1 >= bounds.1 + it.half_h - 1e-6 && it.pos.1 <= bounds.3 - it.half_h + 1e-6
            );
        }
    }

    // ── loess ────────────────────────────────────────────────────────────

    #[test]
    fn loess_recovers_a_linear_relationship() {
        // Changing the origin or units should preserve the same weighted line.
        for (offset, scale) in [
            (0.0, 1.0),
            (1e9, 1.0),
            (-1e9, 1.0),
            (1e12, 1.0),
            (-1e12, 1.0),
            (0.0, 1e-150),
            (0.0, 1e-7),
            (0.0, 1e150),
        ] {
            let data: Vec<(f64, f64)> = (0..40)
                .map(|i| (offset + scale * i as f64, 2.0 * i as f64 + 1.0))
                .collect();
            for span in [0.25, 0.5, 1.0] {
                let curve = loess(data.iter().copied(), span, 50);
                assert_eq!(curve.len(), 50);
                for &(x, y) in &curve {
                    assert!(
                        (y - (2.0 * ((x - offset) / scale) + 1.0)).abs() < 1e-6,
                        "loess off at offset={offset}, scale={scale}, span={span}, x={x}: y={y}"
                    );
                }
                // Endpoints span the data range.
                assert_eq!(curve.first().unwrap().0, offset);
                assert_eq!(curve.last().unwrap().0, offset + scale * 39.0);
            }
        }
    }

    #[test]
    fn loess_preserves_constants_in_sparse_neighborhoods() {
        for value in [7.0, 1e-300, 1e16, 1e308] {
            for xs in [
                vec![0.0, 1000.0, 2000.0],
                (0..11).map(f64::from).chain([1000.0]).collect(),
            ] {
                for span in [0.5, 0.8, 1.0] {
                    let curve = loess(xs.iter().map(|&x| (x, value)), span, 100);
                    assert_eq!(curve.len(), 100);
                    for &(x, y) in &curve {
                        assert!(
                            (y - value).abs() <= 4.0 * f64::EPSILON * value.abs(),
                            "constant changed at x={x}, span={span}: y={y}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn loess_recovers_a_line_across_a_sparse_gap() {
        for gap in [1e8, 1e12] {
            let data = (0..11)
                .map(f64::from)
                .chain([gap])
                .map(|x| (x, 3.0 + 2.0 * x));
            let curve = loess(data, 0.8, 21);
            assert_eq!(curve.len(), 21);
            for &(x, y) in &curve {
                let expected = 3.0 + 2.0 * x;
                assert!(
                    (y - expected).abs() <= 1e-12 * expected,
                    "gap={gap}, x={x}, y={y}"
                );
            }
        }
    }

    #[test]
    fn loess_keeps_duplicate_neighbors_in_input_order() {
        let mut data = [
            (0.0, 1.0),
            (0.0, 10.0),
            (0.0, 100.0),
            (0.0, 1000.0),
            (1.0, 5.0),
            (2.0, 7.0),
        ];
        // Only three of the four coincident observations are selected.
        assert!((loess(data.iter().copied(), 0.5, 3)[0].1 - 37.0).abs() < 1e-12);
        data.reverse();
        assert!((loess(data.iter().copied(), 0.5, 3)[0].1 - 370.0).abs() < 1e-12);
    }

    #[test]
    fn loess_neighbors_preserve_rounded_distance_ties() {
        let data = [(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (1e20, 3.0), (2e20, 4.0)];
        // Three different left coordinates and the right coordinate all round
        // to distance 1e20. The earlier indices must be selected first.
        let mut nearest = Vec::new();
        loess_neighbors(&data, 1e20, 4, &mut nearest);
        assert_eq!(nearest, [(3, 0.0), (0, 1e20), (1, 1e20), (2, 1e20)]);
    }

    #[test]
    fn loess_handles_opposite_sign_y_without_overflow() {
        let data = [(0.0, -1e308), (1.0, 1e308), (2.0, 0.0)];
        for (span, count, expected) in [
            (0.5, 3, vec![-1e308, 1e308, 0.0]),
            (1.0, 5, vec![-1e308, 0.0, 1e308, 5e307, 0.0]),
        ] {
            let curve = loess(data, span, count);
            assert_eq!(curve.len(), expected.len());
            for ((x, y), expected) in curve.into_iter().zip(expected) {
                assert!(y.is_finite());
                assert!(
                    (y - expected).abs() <= 8.0 * f64::EPSILON * 1e308,
                    "x={x}, y={y}"
                );
            }
        }
    }

    #[test]
    fn loess_smooths_noise_within_data_range() {
        // Noisy sine: the smoothed curve must stay within the data's y-range (no blow-up)
        // and be smoother than the raw data (small point-to-point deltas).
        let data: Vec<(f64, f64)> = (0..120)
            .map(|i| {
                let x = i as f64 / 120.0 * 10.0;
                let noise = ((i as f64 * 12.9898).sin() * 43758.5453).fract() - 0.5;
                (x, x.sin() + 0.6 * noise)
            })
            .collect();
        let (dmin, dmax) = data
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |a, &(_, y)| {
                (a.0.min(y), a.1.max(y))
            });
        let curve = loess(data.iter().copied(), 0.4, 60);
        assert!(!curve.is_empty());
        for &(_, y) in &curve {
            assert!(
                y >= dmin - 1e-9 && y <= dmax + 1e-9,
                "loess left data range: {y}"
            );
        }
        let max_step = curve
            .windows(2)
            .map(|w| (w[1].1 - w[0].1).abs())
            .fold(0.0_f64, f64::max);
        assert!(
            max_step < 0.5,
            "smoothed curve should have small steps, got {max_step}"
        );
    }

    #[test]
    fn loess_degenerate_inputs_return_empty() {
        assert!(loess([(0.0, 1.0), (1.0, 2.0)], 0.5, 10).is_empty()); // < 3 points
                                                                      // All same x -> degenerate range.
        assert!(loess([(1.0, 1.0), (1.0, 2.0), (1.0, 3.0)], 0.5, 10).is_empty());
        let data = [(0.0, 1.0), (1.0, 2.0), (2.0, 3.0)];
        assert!(loess(data, 0.5, 0).is_empty());
        assert!(loess(data, 0.5, 1).is_empty());
        assert!(loess(data, f64::NAN, 10).is_empty());
        for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(loess([(0.0, invalid), (1.0, 2.0), (2.0, 3.0)], 1.0, 10).is_empty());
            assert!(loess([(invalid, 1.0), (1.0, 2.0), (2.0, 3.0)], 1.0, 10).is_empty());
        }
    }

    // ── wrap_text ────────────────────────────────────────────────────────

    #[test]
    fn wrap_no_op_when_short() {
        assert_eq!(wrap_text("short", 20), vec!["short"]);
    }

    #[test]
    fn wrap_disabled_when_zero() {
        assert_eq!(wrap_text("hello world", 0), vec!["hello world"]);
    }

    #[test]
    fn wrap_empty_string() {
        assert_eq!(wrap_text("", 10), vec![""]);
    }

    #[test]
    fn wrap_basic_word_boundary() {
        assert_eq!(wrap_text("hello world foo", 11), vec!["hello world", "foo"]);
    }

    #[test]
    fn wrap_multiple_lines() {
        assert_eq!(
            wrap_text("one two three four five", 10),
            vec!["one two", "three four", "five"]
        );
    }

    #[test]
    fn wrap_exact_fit() {
        // "hello" is exactly 5 chars with max_chars=5 → no wrap
        assert_eq!(wrap_text("hello", 5), vec!["hello"]);
    }

    #[test]
    fn wrap_one_char_over() {
        assert_eq!(wrap_text("hello world", 10), vec!["hello", "world"]);
    }

    #[test]
    fn wrap_long_word_hard_break() {
        assert_eq!(wrap_text("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
    }

    #[test]
    fn wrap_long_word_mixed() {
        assert_eq!(
            wrap_text("hi abcdefghij bye", 5),
            vec!["hi", "abcde", "fghij", "bye"]
        );
    }

    #[test]
    fn wrap_preserves_newlines() {
        assert_eq!(
            wrap_text("line one\nline two", 20),
            vec!["line one", "line two"]
        );
    }

    #[test]
    fn wrap_newline_plus_wrapping() {
        assert_eq!(
            wrap_text("hello world\nfoo bar baz", 8),
            vec!["hello", "world", "foo bar", "baz"]
        );
    }

    #[test]
    fn wrap_max_chars_one() {
        assert_eq!(wrap_text("ab cd", 1), vec!["a", "b", "c", "d"]);
    }

    #[test]
    fn wrap_consecutive_newlines() {
        assert_eq!(wrap_text("a\n\nb", 10), vec!["a", "", "b"]);
    }

    // ── log_tick_after / log_tick_before ────────────────────────────────

    // Regression (PR #101 follow-up): the phantom-tick extrapolation used to
    // guess the next/previous major from the ratio of the outermost real
    // tick pair, which is wrong for the `[1,2,5]` per-decade pattern (ratios
    // alternate 2x/2.5x, not constant). `log_tick_after`/`log_tick_before`
    // must instead walk the actual pattern.

    /// #136: data a hair past a power of ten must not add a whole decade to a narrow log axis.
    #[test]
    fn log_range_narrow_rounds_to_1_2_5_ticks() {
        assert_eq!(auto_nice_range_log(0.1, 1.0), (0.1, 1.0));
        assert_eq!(auto_nice_range_log(0.1, 1.0 + f64::EPSILON), (0.1, 2.0));
        assert_eq!(auto_nice_range_log(0.1, 1.05), (0.1, 2.0));
        assert_eq!(auto_nice_range_log(0.1, 3.0), (0.1, 5.0));
        assert_eq!(auto_nice_range_log(0.1, 6.0), (0.1, 10.0));
        assert_eq!(auto_nice_range_log(0.3, 40.0), (0.2, 50.0));
        assert_eq!(auto_nice_range_log(0.012, 0.9), (0.01, 1.0));
        assert_eq!(auto_nice_range_log(0.05, 0.2), (0.05, 0.2));
        // A single value tightens to the ticks either side of it.
        assert_eq!(auto_nice_range_log(3.0, 3.0), (2.0, 5.0));
    }

    /// Never snaps: the data always stays inside the range, including values one ulp past a tick.
    #[test]
    fn log_range_always_contains_the_data() {
        for &(lo, hi) in &[
            (0.1, 1.0 + f64::EPSILON),
            (0.2 - 1e-17, 5.0 + 1e-15),
            (0.013, 0.0499),
            (1.5, 1.8),
            (3.0, 4.0),
            (7.0, 700.0),
            (0.5, 2.0e6),
        ] {
            let (a, b) = auto_nice_range_log(lo, hi);
            assert!(a <= lo && b >= hi, "({lo}, {hi}) -> ({a}, {b})");
            // Both bounds sit on a tick the axis will actually draw.
            let ticks = generate_ticks_log(a, b);
            assert_eq!(ticks.first().copied(), Some(a), "({lo}, {hi})");
            assert_eq!(ticks.last().copied(), Some(b), "({lo}, {hi})");
        }
    }

    /// A tightened bound goes back to its power of ten once the final axis is too wide for 1-2-5
    /// ticks; explicit bounds, and axes still ticked at 1-2-5, are left alone.
    #[test]
    fn widen_log_bounds_only_when_ticks_are_decades() {
        // 20..20000 spans four decades: powers of ten only, so the auto 20 widens to 10.
        assert_eq!(
            widen_log_bounds_to_ticks((20.0, 20000.0), (true, false)),
            (10.0, 20000.0)
        );
        assert_eq!(
            widen_log_bounds_to_ticks((20.0, 20000.0), (true, true)),
            (10.0, 100000.0)
        );
        // Explicit bounds are never moved.
        assert_eq!(
            widen_log_bounds_to_ticks((20.0, 20000.0), (false, false)),
            (20.0, 20000.0)
        );
        // Narrow axis: 20 is a drawn 1-2-5 tick, nothing changes.
        assert_eq!(
            widen_log_bounds_to_ticks((20.0, 500.0), (true, true)),
            (20.0, 500.0)
        );
    }

    /// Wide ranges (ticked at powers of ten only) still round out to whole decades.
    #[test]
    fn log_range_wide_keeps_decades() {
        assert_eq!(auto_nice_range_log(0.5, 2.0e6), (0.1, 1.0e7));
        // A value on an exact power of ten still gets a decade either side.
        assert_eq!(auto_nice_range_log(10.0, 10.0), (1.0, 100.0));
    }

    #[test]
    fn log_tick_after_crosses_a_5x_to_next_decade_1x() {
        let m = log_multipliers(1.0, 35.0); // decades<=3 → [1,2,5]
        assert_eq!(log_tick_after(20.0, m), 50.0, "next after 20 is 50, not 40");
    }

    #[test]
    fn log_tick_after_within_same_decade() {
        let m = log_multipliers(1.0, 35.0);
        assert_eq!(log_tick_after(2.0, m), 5.0);
        assert_eq!(log_tick_after(5.0, m), 10.0);
    }

    #[test]
    fn log_tick_before_crosses_a_1x_to_previous_decade_5x() {
        let m = log_multipliers(1.0, 35.0);
        assert_eq!(
            log_tick_before(20.0, m),
            10.0,
            "previous before 20 is 10, matching the pattern"
        );
        assert_eq!(
            log_tick_before(10.0, m),
            5.0,
            "previous before 10 is 5, not some fraction of a constant ratio"
        );
    }

    #[test]
    fn log_tick_pure_power_of_ten_pattern_unaffected() {
        // >3 decades → multiplier set collapses to [1.0]; ratio is always 10.
        let m = log_multipliers(1.0, 30_000.0);
        assert_eq!(log_tick_after(1000.0, m), 10_000.0);
        assert_eq!(log_tick_before(1000.0, m), 100.0);
    }

    /// Values that used to give `i32::MAX` or `i32::MIN` decades (or wrap the
    /// decade difference) in the log tick helpers.
    const HOSTILE_LOG_VALUES: [f64; 12] = [
        0.0,
        -1.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MIN_POSITIVE,
        5e-324,
        1e-300,
        1.0,
        1e308,
        1.5e308,
        f64::MAX,
    ];

    #[test]
    fn log_tick_helpers_do_not_overflow_on_hostile_values() {
        // Tests run with overflow checks, so an i32 overflow panics here.
        for &a in &HOSTILE_LOG_VALUES {
            for &b in &HOSTILE_LOG_VALUES {
                let _ = log_multipliers(a, b);
            }
            for m in [&[1.0][..], &[1.0, 2.0, 5.0][..]] {
                let _ = log_tick_at_or_above(a, m);
                let _ = log_tick_at_or_below(a, m);
                let _ = log_tick_after(a, m);
                let _ = log_tick_before(a, m);
            }
        }
        // An infinite max with a min below 1 is the case that wrapped: it must
        // pick the powers-of-ten set like any other wide range.
        assert_eq!(log_multipliers(1e-300, f64::INFINITY), &[1.0]);
        assert_eq!(log_multipliers(0.5, f64::INFINITY), &[1.0]);
    }

    #[test]
    fn log_ticks_are_bounded_and_finite_for_hostile_ranges() {
        for &a in &HOSTILE_LOG_VALUES {
            for &b in &HOSTILE_LOG_VALUES {
                let ticks = generate_ticks_log(a, b);
                // From 1e-10 to 1e308 is 319 decades.
                assert!(ticks.len() <= 3 * 320, "({a}, {b}): {} ticks", ticks.len());
                assert!(ticks.iter().all(|t| t.is_finite()), "({a}, {b})");
            }
        }
        assert!(generate_ticks_log(1.0, f64::INFINITY).len() <= 309);
        assert!(generate_ticks_log(1e-300, f64::INFINITY).len() <= 319);
    }

    #[test]
    fn nice_log_range_of_data_past_1e308_is_finite() {
        for max in [1e308, 1.5e308, f64::MAX] {
            let (lo, hi) = auto_nice_range_log(1.0, max);
            assert!(lo.is_finite() && hi.is_finite(), "max {max}: ({lo}, {hi})");
            assert!(hi >= max, "max {max}: the data stays inside");
        }
        // Narrow ranges near the top take the 1-2-5 path.
        let (_, hi) = auto_nice_range_log(2e307, 1.5e308);
        assert_eq!(hi, f64::MAX);
        // A NaN max is not turned into f64::MAX by the cap.
        let (lo, hi) = auto_nice_range_log(1.0, f64::NAN);
        assert!(lo.is_finite() && hi < 1e3, "({lo}, {hi})");
        let (_, hi) = widen_log_bounds_to_ticks((1.0, 1.5e308), (true, true));
        assert_eq!(hi, f64::MAX);
        assert!(cap_at_f64_max(f64::NAN).is_nan());
        assert_eq!(cap_at_f64_max(f64::INFINITY), f64::MAX);
    }

    // ── auto_nice_range_capped (issue #98) ──────────────────────────────

    #[test]
    fn capped_range_caps_expansion_when_raw_max_lands_exactly_on_a_tick() {
        // Raw data 0..20 lands exactly on a tick once rounded; the caller's
        // 1% breathing-room pad (0..20.2) alone would push `ceil` up a full
        // extra step to 25 — a 25% expansion for data that already fits
        // snugly. Capped: extend by at most 5% of the raw span instead.
        let (lo, hi) = auto_nice_range_capped(0.0, 20.2, 0.0, 20.0, 5);
        assert_eq!(lo, 0.0);
        assert_eq!(
            hi, 21.0,
            "expected data_max + 5% of span (20 + 1.0), not a full tick step to 25"
        );
    }

    #[test]
    fn capped_range_leaves_natural_overshoot_untouched() {
        // Raw max 17 does NOT land on the step-2.5 grid, so ordinary
        // nice-rounding already gives natural headroom (17.5) — the pad
        // doesn't cross an extra boundary the raw data didn't already need,
        // so the result must be identical to plain auto_nice_range.
        let padded = auto_nice_range(0.0, 17.17, 5);
        let capped = auto_nice_range_capped(0.0, 17.17, 0.0, 17.0, 5);
        assert_eq!(capped, padded);
    }

    #[test]
    fn capped_range_handles_symmetric_negative_case() {
        // Raw range exactly (-20, 20), both ends on the tick grid; old
        // behavior would round out to (-30, 30) (a 50% larger span).
        let (lo, hi) = auto_nice_range_capped(-20.2, 20.2, -20.0, 20.0, 5);
        assert_eq!(lo, -22.0);
        assert_eq!(hi, 22.0);
    }

    #[test]
    fn capped_range_never_drops_below_the_raw_nice_rounding() {
        // Degenerate case: raw span is tiny relative to the step, so 5% of
        // it is smaller than f64::EPSILON's effect — the result must still
        // be at least as large as rounding the raw value alone would give.
        let (_, hi) = auto_nice_range_capped(1.0, 1.0001, 1.0, 1.0, 5);
        assert!(hi >= 1.0);
    }
}
