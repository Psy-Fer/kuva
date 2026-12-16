//! Number formatting for value labels printed on a plot (heatmap cells, slope
//! chart dots).

/// Largest number of decimal places [`ValueFormat::Fixed`] and
/// [`TickFormat::Fixed`](crate::render::layout::TickFormat::Fixed) write. A
/// larger precision is treated as this one: an `f64` has at most 17
/// significant digits, and formatting panics above `u16::MAX` places.
pub const MAX_FIXED_DECIMALS: usize = 30;

/// How value labels are written.
///
/// ```
/// use kuva::plot::ValueFormat;
/// assert_eq!(ValueFormat::Auto.format(3.0), "3");
/// assert_eq!(ValueFormat::Auto.format(0.25), "0.25");
/// assert_eq!(ValueFormat::Auto.format(1.0 / 3.0), "0.33");
/// assert_eq!(ValueFormat::Fixed(2).format(3.0), "3.00");
/// assert_eq!(ValueFormat::Integer.format(2.6), "3");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ValueFormat {
    /// Whole numbers without decimals (`3`), anything else rounded to two
    /// decimals with trailing zeros dropped (`0.25`, `0.5`). Values below
    /// 0.005 in size print as `0`, so use [`Fixed`](Self::Fixed) for small
    /// values.
    #[default]
    Auto,
    /// Exactly `n` decimal places, at most [`MAX_FIXED_DECIMALS`].
    Fixed(usize),
    /// Rounded to the nearest whole number.
    Integer,
}

impl ValueFormat {
    /// Format `v`. NaN and infinite values print as `NaN`, `inf` and `-inf`
    /// in every format, and a value that rounds to zero prints without a
    /// minus sign.
    pub fn format(&self, v: f64) -> String {
        if !v.is_finite() {
            return format!("{v}");
        }
        let s = match self {
            ValueFormat::Auto => {
                if v.fract().abs() < 1e-9 {
                    format!("{v:.0}")
                } else {
                    let s = format!("{v:.2}");
                    s.trim_end_matches('0').trim_end_matches('.').to_string()
                }
            }
            ValueFormat::Fixed(n) => format!("{:.*}", (*n).min(MAX_FIXED_DECIMALS), v),
            ValueFormat::Integer => format!("{v:.0}"),
        };
        // `-0.001` rounds to "-0" or "-0.00"; drop the sign when every digit is 0.
        match s.strip_prefix('-') {
            Some(rest) if rest.bytes().all(|b| b == b'0' || b == b'.') => rest.to_string(),
            _ => s,
        }
    }
}
