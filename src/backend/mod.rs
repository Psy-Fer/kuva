pub mod interactive_js;
pub mod svg;
#[cfg(feature = "typst-math")]
pub mod svg_math;
pub mod terminal;

#[cfg(feature = "png")]
pub mod png;

#[cfg(feature = "png")]
pub mod raster;

#[cfg(feature = "pdf")]
pub mod pdf;

#[cfg(feature = "typst")]
pub mod typst;

/// The part of the segment `p0 -> p1` inside the box `lo..=hi`, as its two
/// ends. `None` when the segment misses the box or a coordinate is not
/// finite.
///
/// A segment that lies inside the box comes back with exactly `p0` and `p1`,
/// so callers can tell it apart and draw it unchanged. The raster and
/// terminal backends clip lines to the canvas plus a wide margin with this,
/// so a line to a far-off or huge coordinate doesn't step through every
/// pixel on the way.
///
/// Ends outside the box are moved to where the line crosses an edge
/// (Cohen-Sutherland). Each crossing is found from the original ends, as
/// `y = (y0 x1 - x0 y1 + X (y1 - y0)) / (x1 - x0)` for an edge at `x = X`
/// (and the same with x and y swapped). A line about 1e38 long whose ends
/// are both far off the canvas can't be clipped by its parameter `t`: the
/// part inside the box is a range of `t` far below f64's resolution, so the
/// ends collapsed to one point. Here the products of the ends' coordinates
/// (which come from f32 values in the raster backend) are exact in f64, and
/// the rounding that is left is small next to the answer.
pub(crate) fn clip_segment(
    p0: (f64, f64),
    p1: (f64, f64),
    lo: (f64, f64),
    hi: (f64, f64),
) -> Option<((f64, f64), (f64, f64))> {
    if ![p0.0, p0.1, p1.0, p1.1].iter().all(|v| v.is_finite()) {
        return None;
    }
    // Which sides of the box a point is past: left, right, above, below.
    let outside = |p: (f64, f64)| -> u8 {
        u8::from(p.0 < lo.0)
            | u8::from(p.0 > hi.0) << 1
            | u8::from(p.1 < lo.1) << 2
            | u8::from(p.1 > hi.1) << 3
    };
    let ((x0, y0), (x1, y1)) = (p0, p1);
    let det = y0 * x1 - x0 * y1;
    let (dx, dy) = (x1 - x0, y1 - y0);
    let cross_x = |x: f64| (x, (det + x * dy) / dx);
    let cross_y = |y: f64| ((y * dx - det) / dy, y);
    let (mut a, mut b) = (p0, p1);
    // Each pass moves one end onto an edge it was past. Rounding can leave
    // a moved end a hair past another edge, so allow a few extra passes and
    // then clamp.
    for _ in 0..8 {
        let (ca, cb) = (outside(a), outside(b));
        if ca | cb == 0 {
            return Some((a, b));
        }
        if ca & cb != 0 {
            return None;
        }
        let code = if ca != 0 { ca } else { cb };
        let p = if code & 1 != 0 {
            cross_x(lo.0)
        } else if code & 2 != 0 {
            cross_x(hi.0)
        } else if code & 4 != 0 {
            cross_y(lo.1)
        } else {
            cross_y(hi.1)
        };
        if !(p.0.is_finite() && p.1.is_finite()) {
            return None;
        }
        if ca != 0 {
            a = p;
        } else {
            b = p;
        }
    }
    let clamp = |p: (f64, f64)| (p.0.clamp(lo.0, hi.0), p.1.clamp(lo.1, hi.1));
    Some((clamp(a), clamp(b)))
}

#[cfg(test)]
mod tests {
    use super::clip_segment;

    #[test]
    fn clip_segment_keeps_inside_segments_exact_and_cuts_outside_ones() {
        let (lo, hi) = ((0.0, 0.0), (10.0, 10.0));
        let inside = ((1.0, 1.0), (9.0, 3.0));
        assert_eq!(clip_segment(inside.0, inside.1, lo, hi), Some(inside));
        assert_eq!(
            clip_segment((-10.0, 5.0), (20.0, 5.0), lo, hi),
            Some(((0.0, 5.0), (10.0, 5.0)))
        );
        assert_eq!(
            clip_segment((-5.0, -5.0), (15.0, 15.0), lo, hi),
            Some(((0.0, 0.0), (10.0, 10.0)))
        );
        assert_eq!(clip_segment((-5.0, -5.0), (-1.0, 20.0), lo, hi), None);
        // Passes by the corner without touching the box.
        assert_eq!(clip_segment((-1.0, 9.0), (1.0, 12.0), lo, hi), None);
        assert_eq!(clip_segment((5.0, 5.0), (f64::INFINITY, 5.0), lo, hi), None);
        assert_eq!(clip_segment((f64::NAN, 5.0), (5.0, 5.0), lo, hi), None);
        assert_eq!(
            clip_segment((5.0, 5.0), (1e300, 5.0), lo, hi),
            Some(((5.0, 5.0), (10.0, 5.0)))
        );
    }

    /// Finding 01SexyGa: ends about 4e38 apart, neither near the box. The
    /// crossing points are exact here, where clipping by `t` (even in f64)
    /// put both ends at one point.
    #[test]
    fn clip_segment_is_exact_for_lines_about_1e38_long() {
        let (lo, hi) = ((-700.0, -700.0), (1100.0, 1000.0));
        let (a, b) = (f64::from(-3.2e38f32), f64::from(7e37f32));
        let cases = [
            ((a, 150.0), (b, 150.0), ((-700.0, 150.0), (1100.0, 150.0))),
            ((b, 150.0), (a, 150.0), ((1100.0, 150.0), (-700.0, 150.0))),
            ((200.0, a), (200.0, b), ((200.0, -700.0), (200.0, 1000.0))),
            ((a, a), (b, b), ((-700.0, -700.0), (1000.0, 1000.0))),
            ((a, -a), (-a, a), ((-700.0, 700.0), (700.0, -700.0))),
        ];
        for (p0, p1, want) in cases {
            assert_eq!(clip_segment(p0, p1, lo, hi), Some(want), "{p0:?} {p1:?}");
        }
        // A shallow slope: y goes from 140 to 160 over the whole line.
        let ((x0, y0), (x1, y1)) = clip_segment((a, 140.0), (b, 160.0), lo, hi).unwrap();
        assert_eq!((x0, x1), (-700.0, 1100.0));
        let y_at = |x: f64| 140.0 + 20.0 * ((x - a) / (b - a));
        assert!((y0 - y_at(-700.0)).abs() < 1e-9 && (y1 - y_at(1100.0)).abs() < 1e-9);
    }
}
