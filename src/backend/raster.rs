//! Direct raster backend: Scene primitives → RGBA pixel buffer → PNG bytes.
//!
//! No SVG serialization round-trip. Geometry is rasterized directly:
//!   - Thin lines (≤1.5 px) via Xiaolin Wu's AA algorithm
//!   - Thick polylines via per-segment stadium (capsule) fill — each segment
//!     is the exact set of pixels within hw of that segment; adjacent stadiums
//!     overlap at joins to form correct round joins with no join geometry
//!   - Filled polygons via AET scanline fill (nonzero winding rule)
//!   - Circles via signed-distance-field coverage (1px AA ramp)
//!   - CircleBatch via precomputed per-radius mask (hot path for scatter)
//!   - Paths via SVG parser → adaptive bezier tessellation → AET scanline fill
//!   - SVG arcs converted to cubic beziers (SVG 1.1 spec, Appendix F)
//!   - Text via fontdue with glyph caching; rotated text via offscreen blit
//!   - Clip rects and translate transforms fully respected

use crate::render::render_utils::NanCmp;
use std::collections::HashMap;

use fontdue::{Font, FontSettings, Metrics};
use std::sync::OnceLock;

use crate::plot::FillPattern;
use crate::render::axis::tick_group_family;
use crate::render::color::Color as KColor;
use crate::render::render::{Primitive, Scene, TextAnchor, TextSpan};
use crate::render::text_metrics::{FaceSource, FontSet, FontStyle, ResolvedFace};

// ── RGBA ──────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
struct Rgba {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

impl Rgba {
    #[inline]
    fn opaque(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
    #[inline]
    fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }
}

// ── Clip rect (half-open [x0,x1) × [y0,y1) in integer pixel space) ───────────

#[derive(Clone, Copy, Debug)]
struct Clip {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Clip {
    fn full(w: u32, h: u32) -> Self {
        Self {
            x0: 0,
            y0: 0,
            x1: w as i32,
            y1: h as i32,
        }
    }

    fn intersect(self, other: Clip) -> Self {
        Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }
}

// ── Canvas ────────────────────────────────────────────────────────────────────

struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<u8>, // RGBA row-major
}

/// What [`Canvas::clip_to_margin`] left of a segment.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Clipped {
    /// The whole segment is inside the margin box.
    Inside,
    /// The ends of the part inside it.
    Cut((f32, f32), (f32, f32)),
}

impl Canvas {
    fn new(w: u32, h: u32) -> Self {
        Self {
            width: w,
            height: h,
            pixels: vec![0u8; w as usize * h as usize * 4],
        }
    }

    /// The canvas plus a margin of its width plus height on every side, in
    /// pixels. Lines and curves are cut to this box before any loop that
    /// steps along them. Anything inside it is drawn exactly as given.
    fn margin_box(&self) -> ((f64, f64), (f64, f64)) {
        let (w, h) = (self.width as f64, self.height as f64);
        let m = w + h;
        ((-m, -m), (w + m, h + m))
    }

    /// The part of `p0 -> p1` inside [`Canvas::margin_box`], as its two ends,
    /// or `None` when it misses the box (or isn't finite); see
    /// [`crate::backend::clip_segment`]. A segment already inside comes back
    /// as `Inside`, to be drawn from its own f32 ends unchanged.
    fn clip_to_margin(&self, p0: (f32, f32), p1: (f32, f32)) -> Option<Clipped> {
        let (lo, hi) = self.margin_box();
        let f = |p: (f32, f32)| (f64::from(p.0), f64::from(p.1));
        let (a, b) = crate::backend::clip_segment(f(p0), f(p1), lo, hi)?;
        Some(if (a, b) == (f(p0), f(p1)) {
            Clipped::Inside
        } else {
            // Inside the margin box, so well within f32.
            let g = |p: (f64, f64)| (p.0 as f32, p.1 as f32);
            Clipped::Cut(g(a), g(b))
        })
    }

    fn fill_background(&mut self, c: Rgba) {
        for p in self.pixels.chunks_exact_mut(4) {
            p[0] = c.r;
            p[1] = c.g;
            p[2] = c.b;
            p[3] = c.a;
        }
    }

    /// Alpha-blend a premultiplied-RGBA pixmap (as produced by typst-render)
    /// into the canvas with its top-left corner at device pixel (dx, dy),
    /// clipped to `clip`. Used by the math feature to composite rendered
    /// `$...$` regions.
    #[cfg(feature = "typst-math")]
    fn blit_pixmap(&mut self, src: &crate::render::math::MathPixmap, dx: i32, dy: i32, clip: Clip) {
        let sw = i64::from(src.width_px);
        let sh = i64::from(src.height_px);
        let (dx, dy) = (i64::from(dx), i64::from(dy));
        let rows = (i64::from(clip.y0) - dy).max(0)..(i64::from(clip.y1) - dy).min(sh);
        let cols = (i64::from(clip.x0) - dx).max(0)..(i64::from(clip.x1) - dx).min(sw);
        for row in rows {
            let py = (dy + row) as i32;
            for col in cols.clone() {
                let px = (dx + col) as i32;
                let si = ((row * sw + col) * 4) as usize;
                let a = src.rgba[si + 3];
                if a == 0 {
                    continue;
                }
                // typst-render outputs premultiplied RGBA; un-premultiply to
                // straight color for blend() (which expects straight rgb +
                // coverage). For fully/partly transparent black math this
                // keeps edges anti-aliased correctly.
                let (r, g, b) = unpremultiply(src.rgba[si], src.rgba[si + 1], src.rgba[si + 2], a);
                self.blend(px, py, Rgba { r, g, b, a: 255 }, a as f32 * (1.0 / 255.0));
            }
        }
    }

    /// Composite `color` at `cov` coverage over the pixel at (x, y).
    /// The background is always opaque after `fill_background`, so dst_a == 255
    /// always, collapsing the Porter-Duff "src over" formula to:
    ///   out_rgb = src_rgb * eff_a + dst_rgb * (1 - eff_a)
    #[inline(always)]
    fn blend(&mut self, x: i32, y: i32, c: Rgba, cov: f32) {
        if (x as u32) >= self.width || (y as u32) >= self.height {
            return;
        }
        let eff = (cov * c.a as f32 + 0.5) as u32;
        if eff == 0 {
            return;
        }
        let eff = eff.min(255);
        let idx = (y as usize * self.width as usize + x as usize) * 4;
        let p = &mut self.pixels[idx..idx + 4];
        if eff == 255 {
            p[0] = c.r;
            p[1] = c.g;
            p[2] = c.b;
            p[3] = 255;
        } else {
            let inv = 255 - eff;
            p[0] = ((c.r as u32 * eff + p[0] as u32 * inv) / 255) as u8;
            p[1] = ((c.g as u32 * eff + p[1] as u32 * inv) / 255) as u8;
            p[2] = ((c.b as u32 * eff + p[2] as u32 * inv) / 255) as u8;
            p[3] = 255;
        }
    }

    #[inline(always)]
    fn blend_c(&mut self, x: i32, y: i32, c: Rgba, cov: f32, clip: Clip) {
        if x >= clip.x0 && x < clip.x1 && y >= clip.y0 && y < clip.y1 {
            self.blend(x, y, c, cov);
        }
    }

    // ── Rectangle fill ────────────────────────────────────────────────────────

    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgba, clip: Clip) {
        let x0 = (x.floor() as i32).max(clip.x0);
        let y0 = (y.floor() as i32).max(clip.y0);
        let x1 = ((x + w).ceil() as i32).min(clip.x1);
        let y1 = ((y + h).ceil() as i32).min(clip.y1);
        for py in y0..y1 {
            let yc = partial_cov(y, y + h, py);
            if yc <= 0.0 {
                continue;
            }
            for px in x0..x1 {
                let xc = partial_cov(x, x + w, px);
                if xc > 0.0 {
                    self.blend(px, py, c, xc * yc);
                }
            }
        }
    }

    /// Like [`Canvas::fill_rect`], but rasterizes a BW-mode hatch pattern
    /// instead of a flat color. `x, y, w, h` are screen-space (already scaled
    /// and translated); `tx, ty, s` invert that transform per-pixel so the
    /// pattern is sampled in the same local coordinate space the SVG backend's
    /// `patternUnits="userSpaceOnUse"` tile would use.
    #[allow(clippy::too_many_arguments)]
    fn fill_rect_patterned(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tx: f32,
        ty: f32,
        s: f32,
        pattern: FillPattern,
        clip: Clip,
    ) {
        let x0 = (x.floor() as i32).max(clip.x0);
        let y0 = (y.floor() as i32).max(clip.y0);
        let x1 = ((x + w).ceil() as i32).min(clip.x1);
        let y1 = ((y + h).ceil() as i32).min(clip.y1);
        let black = Rgba::opaque(0, 0, 0);
        for py in y0..y1 {
            let yc = partial_cov(y, y + h, py);
            if yc <= 0.0 {
                continue;
            }
            let local_y = py as f32 / s - ty;
            for px in x0..x1 {
                let xc = partial_cov(x, x + w, px);
                if xc <= 0.0 {
                    continue;
                }
                let local_x = px as f32 / s - tx;
                let hatch = pattern.hatch_coverage(local_x, local_y);
                if hatch > 0.0 {
                    self.blend(px, py, black, xc * yc * hatch);
                }
            }
        }
    }

    // ── Xiaolin Wu anti-aliased thin line ─────────────────────────────────────
    //
    // For width ≤ 1.5px. Produces two blended pixels per step along the major
    // axis; coverage is the fractional distance from each pixel's integer boundary.

    fn draw_line_wu(
        &mut self,
        mut x0: f32,
        mut y0: f32,
        mut x1: f32,
        mut y1: f32,
        c: Rgba,
        clip: Clip,
    ) {
        // The interior loop steps once per pixel column between the ends, so
        // cut a line that reaches far off the canvas (or isn't finite) first.
        match self.clip_to_margin((x0, y0), (x1, y1)) {
            None => return,
            Some(Clipped::Inside) => {}
            Some(Clipped::Cut(a, b)) => ((x0, y0), (x1, y1)) = (a, b),
        }
        if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
            return;
        }
        let steep = (y1 - y0).abs() > (x1 - x0).abs();
        if steep {
            std::mem::swap(&mut x0, &mut y0);
            std::mem::swap(&mut x1, &mut y1);
        }
        if x0 > x1 {
            std::mem::swap(&mut x0, &mut x1);
            std::mem::swap(&mut y0, &mut y1);
        }

        let dx = x1 - x0;
        let dy = y1 - y0;
        let grad = if dx.abs() < 1e-6 { 1.0f32 } else { dy / dx };

        // First endpoint
        let xend = x0.round();
        let yend = y0 + grad * (xend - x0);
        let xgap = 1.0 - (x0 + 0.5).fract();
        let ix0 = xend as i32;
        let iy0 = yend.floor() as i32;
        let frac = yend.fract();
        if steep {
            self.blend_c(iy0, ix0, c, (1.0 - frac) * xgap, clip);
            self.blend_c(iy0 + 1, ix0, c, frac * xgap, clip);
        } else {
            self.blend_c(ix0, iy0, c, (1.0 - frac) * xgap, clip);
            self.blend_c(ix0, iy0 + 1, c, frac * xgap, clip);
        }
        let mut intery = yend + grad;

        // Second endpoint
        let xend2 = x1.round();
        let yend2 = y1 + grad * (xend2 - x1);
        let xgap2 = (x1 + 0.5).fract();
        let ix1 = xend2 as i32;
        let iy1 = yend2.floor() as i32;
        let frac2 = yend2.fract();
        if steep {
            self.blend_c(iy1, ix1, c, (1.0 - frac2) * xgap2, clip);
            self.blend_c(iy1 + 1, ix1, c, frac2 * xgap2, clip);
        } else {
            self.blend_c(ix1, iy1, c, (1.0 - frac2) * xgap2, clip);
            self.blend_c(ix1, iy1 + 1, c, frac2 * xgap2, clip);
        }

        // Interior. The ends lie in the margin box, so this is at most a few
        // canvas widths; the saturating add only guards the bound itself.
        for ix in ix0.saturating_add(1)..ix1 {
            let iy = intery.floor() as i32;
            let f = intery.fract();
            if steep {
                self.blend_c(iy, ix, c, 1.0 - f, clip);
                self.blend_c(iy + 1, ix, c, f, clip);
            } else {
                self.blend_c(ix, iy, c, 1.0 - f, clip);
                self.blend_c(ix, iy + 1, c, f, clip);
            }
            intery += grad;
        }
    }

    // ── Thick line via parallelogram + round caps ─────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn draw_line_thick(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        c: Rgba,
        width: f32,
        clip: Clip,
    ) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.01 {
            self.fill_circle_aa(x0, y0, width * 0.5, c, clip);
            return;
        }
        let hw = width * 0.5;
        let px = -dy / len * hw;
        let py = dx / len * hw;
        self.fill_polygon(
            &[
                (x0 + px, y0 + py),
                (x0 - px, y0 - py),
                (x1 - px, y1 - py),
                (x1 + px, y1 + py),
            ],
            c,
            clip,
        );
        self.fill_circle_aa(x0, y0, hw, c, clip);
        self.fill_circle_aa(x1, y1, hw, c, clip);
    }

    // ── Line dispatcher ───────────────────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn draw_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        c: Rgba,
        width: f32,
        dasharray: Option<&str>,
        clip: Clip,
    ) {
        if let Some(dash) = dasharray.filter(|s| !s.is_empty()) {
            self.draw_dashed_line(x0, y0, x1, y1, c, width, dash, clip);
        } else if width <= 1.5 {
            self.draw_line_wu(x0, y0, x1, y1, c, clip);
        } else {
            self.draw_line_thick(x0, y0, x1, y1, c, width, clip);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_dashed_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        c: Rgba,
        width: f32,
        dasharray: &str,
        clip: Clip,
    ) {
        let dashes = parse_dasharray(dasharray);
        if dashes.is_empty() {
            self.draw_line(x0, y0, x1, y1, c, width, None, clip);
            return;
        }
        // Only the part of the line near the canvas is walked. The dashes start
        // at the last whole repeat of the pattern before that part, so they
        // keep the phase they would have had from the start of the line. An
        // odd-length list repeats twice per cycle (dash and gap swap).
        let cycle_len = if dashes.len() % 2 == 1 { 2 } else { 1 } * dashes.len();
        let period: f32 = dashes.iter().sum::<f32>() * (cycle_len / dashes.len()) as f32;
        let (origin, start, stop, ux, uy) = match self.clip_to_margin((x0, y0), (x1, y1)) {
            None => return,
            Some(Clipped::Inside) => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let total = (dx * dx + dy * dy).sqrt();
                if total < 0.01 {
                    return;
                }
                ((x0, y0), 0.0, total, dx / total, dy / total)
            }
            Some(Clipped::Cut(a, b)) => {
                // Walk the cut part from its first end. Its distance from
                // the line's start (in f64: `x1 - x0` can overflow f32) sets
                // the phase.
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let len = (dx * dx + dy * dy).sqrt();
                if len < 0.01 {
                    return;
                }
                let skipped =
                    (f64::from(a.0) - f64::from(x0)).hypot(f64::from(a.1) - f64::from(y0));
                let phase = if period > 0.0 {
                    skipped.rem_euclid(f64::from(period)) as f32
                } else {
                    0.0
                };
                // Positions are measured from `phase` before the cut end, where
                // a repeat of the pattern starts; the walk begins at the end.
                let (ux, uy) = (dx / len, dy / len);
                let origin = (a.0 - ux * phase, a.1 - uy * phase);
                (origin, phase, phase + len, ux, uy)
            }
        };
        let (x0, y0) = origin;
        // A pattern repeating within half a pixel can't be seen, and stepping
        // through it could take millions of passes.
        if period < 0.5 {
            let (sx, sy, ex, ey) = (
                x0 + ux * start,
                y0 + uy * start,
                x0 + ux * stop,
                y0 + uy * stop,
            );
            self.draw_line(sx, sy, ex, ey, c, width, None, clip);
            return;
        }
        let mut pos = (start / period).floor() * period;
        let mut di = 0usize;
        let mut drawing = true;
        // Dashes too short to move `pos` in f32 are skipped. If a whole cycle
        // goes by without moving, stop.
        let mut stuck = 0usize;
        while pos < stop {
            let seg = dashes[di % dashes.len()];
            let end = (pos + seg).min(stop);
            if end <= pos {
                stuck += 1;
                if stuck >= cycle_len {
                    break;
                }
                di += 1;
                drawing = !drawing;
                continue;
            }
            stuck = 0;
            let from = pos.max(start);
            if drawing && end > from {
                let sx = x0 + ux * from;
                let sy = y0 + uy * from;
                let ex = x0 + ux * end;
                let ey = y0 + uy * end;
                if width <= 1.5 {
                    self.draw_line_wu(sx, sy, ex, ey, c, clip);
                } else {
                    self.draw_line_thick(sx, sy, ex, ey, c, width, clip);
                }
            }
            pos = end;
            di += 1;
            drawing = !drawing;
        }
    }

    // ── Stadium (capsule) fill ────────────────────────────────────────────────
    //
    // Fills the set of all pixels within `hw` of the line segment p0→p1.
    // This is the exact shape of a thick stroke segment: a rectangle body
    // with semicircular caps at each end.
    //
    // For each scanline, the x span is computed analytically as the union of:
    //   1. The semicircle cap at p0: x ∈ [x0 ± sqrt(hw² - (fy-y0)²)]
    //   2. The semicircle cap at p1: x ∈ [x1 ± sqrt(hw² - (fy-y1)²)]
    //   3. The rectangle body: where the perpendicular distance to the segment
    //      line is ≤ hw AND the foot-of-perpendicular falls within [p0, p1].
    //
    // The stadium is always convex, so there are no self-intersection issues.
    // When successive stadiums are rendered for a polyline, their caps overlap
    // at each vertex and naturally form correct round joins without any join
    // geometry construction.
    fn fill_stadium(&mut self, p0: (f32, f32), p1: (f32, f32), hw: f32, c: Rgba, clip: Clip) {
        let (x0, y0) = p0;
        let (x1, y1) = p1;
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len_sq = dx * dx + dy * dy;

        if len_sq < 0.01 {
            self.fill_circle_aa(x0, y0, hw, c, clip);
            return;
        }

        let len = len_sq.sqrt();
        let hw_sq = hw * hw;

        let y_lo = y0.min(y1) - hw;
        let y_hi = y0.max(y1) + hw;
        let py_start = (y_lo.floor() as i32).max(clip.y0);
        let py_end = (y_hi.ceil() as i32).min(clip.y1 - 1);

        for py in py_start..=py_end {
            let fy = py as f32 + 0.5;

            let mut x_lo = f32::INFINITY;
            let mut x_hi = f32::NEG_INFINITY;

            // Cap at p0
            let dy0 = fy - y0;
            let rem0 = hw_sq - dy0 * dy0;
            if rem0 >= 0.0 {
                let r0 = rem0.sqrt();
                x_lo = x_lo.min(x0 - r0);
                x_hi = x_hi.max(x0 + r0);
            }

            // Cap at p1
            let dy1 = fy - y1;
            let rem1 = hw_sq - dy1 * dy1;
            if rem1 >= 0.0 {
                let r1 = rem1.sqrt();
                x_lo = x_lo.min(x1 - r1);
                x_hi = x_hi.max(x1 + r1);
            }

            // Body rectangle: perpendicular distance to segment line ≤ hw,
            // intersected with the projection band t ∈ [0, 1].
            if dy.abs() > 1e-6 {
                // Perpendicular condition: |P(x)| ≤ hw*len where P(x) = -dy*(x-x0) + dx*(fy-y0)
                let base = dx * (fy - y0);
                let a = x0 + (base - hw * len) / dy;
                let b = x0 + (base + hw * len) / dy;
                let (perp_lo, perp_hi) = if a <= b { (a, b) } else { (b, a) };

                // Projection condition: t = (dx*(x-x0) + dy*(fy-y0)) / len_sq ∈ [0, 1]
                let proj_off = -dy * (fy - y0); // = dx*(x-x0) at t=0
                let (proj_lo, proj_hi) = if dx > 1e-6 {
                    (x0 + proj_off / dx, x0 + (proj_off + len_sq) / dx)
                } else if dx < -1e-6 {
                    (x0 + (proj_off + len_sq) / dx, x0 + proj_off / dx)
                } else {
                    // Vertical: t depends only on y; x is unconstrained within segment
                    let t = (fy - y0) / dy;
                    if (0.0..=1.0).contains(&t) {
                        (f32::NEG_INFINITY, f32::INFINITY)
                    } else {
                        (f32::INFINITY, f32::NEG_INFINITY)
                    }
                };

                let body_lo = perp_lo.max(proj_lo);
                let body_hi = perp_hi.min(proj_hi);
                if body_lo < body_hi {
                    x_lo = x_lo.min(body_lo);
                    x_hi = x_hi.max(body_hi);
                }
            } else {
                // Near-horizontal: perpendicular distance ≈ |fy - y0|, x unconstrained
                if (fy - y0).abs() <= hw {
                    x_lo = x_lo.min(x0.min(x1));
                    x_hi = x_hi.max(x0.max(x1));
                }
            }

            if x_lo < x_hi {
                self.fill_span_aa(x_lo, x_hi, py, c, clip);
            }
        }
    }

    // ── AA circle fill — SDF coverage ─────────────────────────────────────────
    //
    // For each pixel, coverage = clamp(r_outer - dist_to_center, 0, 1) where
    // r_outer = r + 0.5. This gives a 1-pixel-wide AA fringe. Pixels fully
    // inside r - 0.5 receive coverage = 1 without a sqrt call.

    fn fill_circle_aa(&mut self, cx: f32, cy: f32, r: f32, c: Rgba, clip: Clip) {
        let r_outer = r + 0.5;
        let r_inner = (r - 0.5).max(0.0);
        let r_outer2 = r_outer * r_outer;
        let r_inner2 = r_inner * r_inner;

        let x0 = ((cx - r_outer).floor() as i32).max(clip.x0);
        let x1 = ((cx + r_outer).ceil() as i32).min(clip.x1 - 1);
        let y0 = ((cy - r_outer).floor() as i32).max(clip.y0);
        let y1 = ((cy + r_outer).ceil() as i32).min(clip.y1 - 1);

        for py in y0..=y1 {
            let dy = py as f32 + 0.5 - cy;
            let dy2 = dy * dy;
            if dy2 >= r_outer2 {
                continue;
            }
            for px in x0..=x1 {
                let dx = px as f32 + 0.5 - cx;
                let d2 = dx * dx + dy2;
                let cov = if d2 <= r_inner2 {
                    1.0
                } else if d2 >= r_outer2 {
                    continue;
                } else {
                    r_outer - d2.sqrt()
                };
                self.blend(px, py, c, cov);
            }
        }
    }

    /// Annular stroke for a circle. Each pixel's coverage is the minimum of
    /// its inward and outward distances to the band edges, giving smooth AA on
    /// both the inner and outer boundaries.
    fn stroke_circle_aa(&mut self, cx: f32, cy: f32, r: f32, c: Rgba, sw: f32, clip: Clip) {
        let hw = sw * 0.5;
        let r_outer = r + hw + 0.5;
        let r_inner = (r - hw - 0.5).max(0.0);
        let outer2 = r_outer * r_outer;
        let inner2 = r_inner * r_inner;
        let band_outer = r + hw; // nominal outer edge
        let band_inner = (r - hw).max(0.0); // nominal inner edge

        let x0 = ((cx - r_outer).floor() as i32).max(clip.x0);
        let x1 = ((cx + r_outer).ceil() as i32).min(clip.x1 - 1);
        let y0 = ((cy - r_outer).floor() as i32).max(clip.y0);
        let y1 = ((cy + r_outer).ceil() as i32).min(clip.y1 - 1);

        for py in y0..=y1 {
            let dy = py as f32 + 0.5 - cy;
            let dy2 = dy * dy;
            if dy2 >= outer2 {
                continue;
            }
            for px in x0..=x1 {
                let dx = px as f32 + 0.5 - cx;
                let d2 = dx * dx + dy2;
                if d2 < inner2 || d2 > outer2 {
                    continue;
                }
                let d = d2.sqrt();
                let out_cov = ((band_outer + 0.5) - d).clamp(0.0, 1.0);
                let in_cov = (d - (band_inner - 0.5)).clamp(0.0, 1.0);
                let cov = out_cov.min(in_cov);
                if cov > 0.0 {
                    self.blend(px, py, c, cov);
                }
            }
        }
    }

    // ── Precomputed circle mask ────────────────────────────────────────────────
    //
    // Coverage values stored as u8 (0-255). The mask is (2*half+1)² pixels,
    // centered at (half + 0.5, half + 0.5). Built once per unique radius and
    // stamped per point in CircleBatch — avoids sqrt per point per pixel.

    fn make_circle_mask(r: f32) -> (i32, Vec<u8>) {
        // Callers pass 0..=MAX_CIRCLE_MASK_RADIUS; the clamp keeps `size * size`
        // small for any other value (a negative radius overflowed it).
        let r = r.clamp(0.0, MAX_CIRCLE_MASK_RADIUS);
        let half = (r + 1.5).ceil() as i32;
        let size = half * 2 + 1;
        let center = half as f32 + 0.5;
        let r_outer = r + 0.5;
        let r_inner = (r - 0.5).max(0.0);
        let r_outer2 = r_outer * r_outer;
        let r_inner2 = r_inner * r_inner;

        let mut mask = vec![0u8; (size * size) as usize];
        for my in 0..size {
            let dy = my as f32 + 0.5 - center;
            let dy2 = dy * dy;
            for mx in 0..size {
                let dx = mx as f32 + 0.5 - center;
                let d2 = dx * dx + dy2;
                let cov: f32 = if d2 <= r_inner2 {
                    1.0
                } else if d2 >= r_outer2 {
                    0.0
                } else {
                    r_outer - d2.sqrt()
                };
                mask[(my * size + mx) as usize] = (cov * 255.0 + 0.5) as u8;
            }
        }
        (half, mask)
    }

    /// Stamp a mask from [`Canvas::make_circle_mask`] centred on (ix, iy). Only
    /// the part of the mask inside `clip` is visited.
    fn blit_circle_mask(&mut self, ix: i32, iy: i32, half: i32, mask: &[u8], c: Rgba, clip: Clip) {
        let size = i64::from(half) * 2 + 1;
        let ox = i64::from(ix) - i64::from(half);
        let oy = i64::from(iy) - i64::from(half);
        let my0 = (i64::from(clip.y0) - oy).max(0);
        let my1 = (i64::from(clip.y1) - oy).min(size);
        let mx0 = (i64::from(clip.x0) - ox).max(0);
        let mx1 = (i64::from(clip.x1) - ox).min(size);
        for my in my0..my1 {
            let py = (oy + my) as i32;
            let row = (my * size) as usize;
            for mx in mx0..mx1 {
                let px = (ox + mx) as i32;
                let byte = mask[row + mx as usize];
                if byte > 0 {
                    self.blend(px, py, c, byte as f32 * (1.0 / 255.0));
                }
            }
        }
    }

    // ── Scanline polygon fill — AET + nonzero winding rule ────────────────────
    //
    // Edges are bucketed by first active scanline (AET) so each scanline only
    // processes currently-crossing edges (~4 for a stroke polygon, not 2n).
    //
    // Nonzero winding fill (not even-odd): for a consistently-wound stroke
    // polygon, self-intersecting regions caused by miter overreach on real-world
    // data wind in the same direction as the rest of the interior (winding stays
    // nonzero) and are therefore filled rather than left as transparent holes.
    // For simple non-self-intersecting polygons the result is identical to
    // even-odd fill.

    fn fill_polygon(&mut self, pts: &[(f32, f32)], c: Rgba, clip: Clip) {
        self.fill_contours(&[pts], c, clip);
    }

    /// Fill a set of closed contours as a single shape under one nonzero-winding
    /// pass.
    ///
    /// Filling contours one at a time cannot produce holes: an inner contour
    /// filled on its own is just another solid polygon in the same color, so
    /// glyph counters (the bowl of a D, the hole in an A) paint shut. Feeding
    /// every contour into one edge table lets an oppositely-wound inner contour
    /// cancel the outer one's winding and leave a hole.
    ///
    /// A single contour behaves exactly as before.
    fn fill_contours(&mut self, contours: &[&[(f32, f32)]], c: Rgba, clip: Clip) {
        Self::polygon_spans(contours, clip, |span_start, span_end, py| {
            self.fill_span_aa(span_start, span_end, py, c, clip);
        });
    }

    /// Like [`Canvas::fill_contours`], but rasterizes a BW-mode hatch pattern
    /// instead of a flat color. `tx, ty, s` invert the screen-space transform
    /// per-pixel so the pattern samples in the same local coordinate space an
    /// SVG `patternUnits="userSpaceOnUse"` tile would use.
    fn fill_contours_patterned(
        &mut self,
        contours: &[&[(f32, f32)]],
        tx: f32,
        ty: f32,
        s: f32,
        pattern: FillPattern,
        clip: Clip,
    ) {
        Self::polygon_spans(contours, clip, |span_start, span_end, py| {
            self.fill_span_aa_patterned(span_start, span_end, py, tx, ty, s, pattern, clip);
        });
    }

    /// AET scanline fill (nonzero winding rule): calls `span` with each filled
    /// `(span_start, span_end, row)` span of the contours in `contours`, row by
    /// row, so callers can fill them with either a flat color or a pattern.
    /// All contours share one edge table (see [`Canvas::fill_contours`]).
    ///
    /// Spans are handed over as they are found, not collected first: a long
    /// series whose edges each cross most rows has about rows x edges / 2 spans,
    /// gigabytes for a million points, while the edge table stays one entry
    /// per edge. The time is still proportional to rows x edges crossing them.
    fn polygon_spans(contours: &[&[(f32, f32)]], clip: Clip, mut span: impl FnMut(f32, f32, i32)) {
        if contours.iter().all(|pts| pts.len() < 3) {
            return;
        }

        let mut y_lo = f32::INFINITY;
        let mut y_hi = f32::NEG_INFINITY;
        for pts in contours {
            for p in pts.iter() {
                y_lo = y_lo.min(p.1);
                y_hi = y_hi.max(p.1);
            }
        }
        if !y_lo.is_finite() || !y_hi.is_finite() {
            return;
        }
        let scan_y0 = (y_lo.floor() as i32).max(clip.y0);
        let scan_y1 = (y_hi.ceil() as i32).min(clip.y1 - 1);
        if scan_y0 > scan_y1 {
            return;
        }

        struct AetEdge {
            y_max: i32,
            x: f32,
            inv_slope: f32,
            // +1 for edges going down in screen y (ay < by), -1 for upward (ay > by).
            winding: i32,
        }

        let height = (scan_y1 - scan_y0 + 1) as usize;
        let mut et: Vec<Vec<AetEdge>> = (0..height).map(|_| Vec::new()).collect();

        for pts in contours {
            if pts.len() < 3 {
                continue;
            }
            let n = pts.len();
            for i in 0..n {
                let (ax, ay) = pts[i];
                // Each contour closes on itself — never bridge to the next one.
                let (bx, by) = pts[(i + 1) % n];
                if (ay - by).abs() < 1e-6 {
                    continue;
                }
                // Canonical orientation: ay_c < by_c (going down in screen y).
                // Downward edges contribute +1 winding; upward (flipped) contribute -1.
                let (ax_c, ay_c, bx_c, by_c, winding) = if ay < by {
                    (ax, ay, bx, by, 1i32)
                } else {
                    (bx, by, ax, ay, -1i32)
                };

                // Active for scanlines where ay_c <= py+0.5 < by_c.
                let py_start = (ay_c - 0.5).ceil() as i32;
                let py_end = (by_c - 0.5).ceil() as i32;
                if py_start >= py_end {
                    continue;
                }

                let inv_slope = (bx_c - ax_c) / (by_c - ay_c);
                let eff_start = py_start.max(scan_y0);
                let eff_end = py_end.min(scan_y1 + 1);
                if eff_start >= eff_end {
                    continue;
                }

                let x_eff = ax_c + (eff_start as f32 + 0.5 - ay_c) * inv_slope;
                et[(eff_start - scan_y0) as usize].push(AetEdge {
                    y_max: eff_end,
                    x: x_eff,
                    inv_slope,
                    winding,
                });
            }
        }

        let mut aet: Vec<AetEdge> = Vec::with_capacity(8);
        let mut xs: Vec<(f32, i32)> = Vec::with_capacity(8);

        for py in scan_y0..=scan_y1 {
            let bucket = (py - scan_y0) as usize;
            aet.append(&mut et[bucket]);
            aet.retain(|e| e.y_max > py);

            if !aet.is_empty() {
                xs.clear();
                xs.extend(aet.iter().map(|e| (e.x, e.winding)));
                xs.sort_unstable_by(|a, b| a.0.nan_cmp(&b.0));

                // Nonzero winding: fill while cumulative winding != 0.
                let mut winding = 0i32;
                let mut span_start = 0.0f32;
                for &(x, w) in &xs {
                    let was_inside = winding != 0;
                    winding += w;
                    let is_inside = winding != 0;
                    if !was_inside && is_inside {
                        span_start = x;
                    } else if was_inside && !is_inside {
                        span(span_start, x, py);
                    }
                }
            }

            for e in aet.iter_mut() {
                e.x += e.inv_slope;
            }
        }
    }

    /// Fill the horizontal span [x_lo, x_hi] at scanline row `py`.
    /// Left and right edge pixels receive exact fractional coverage.
    #[inline]
    fn fill_span_aa(&mut self, x_lo: f32, x_hi: f32, py: i32, c: Rgba, clip: Clip) {
        if x_hi <= x_lo {
            return;
        }

        let ix_lo = x_lo.floor() as i32;
        let ix_hi = x_hi.floor() as i32;

        if ix_lo == ix_hi {
            let cov = (x_hi - x_lo).min(1.0);
            self.blend_c(ix_lo, py, c, cov, clip);
            return;
        }

        // Left partial pixel: how much of [ix_lo, ix_lo+1) is right of x_lo
        let left_cov = (ix_lo + 1) as f32 - x_lo;
        self.blend_c(ix_lo, py, c, left_cov.min(1.0), clip);

        // Interior: fully covered
        let int_lo = (ix_lo + 1).max(clip.x0);
        let int_hi = ix_hi.min(clip.x1);
        for px in int_lo..int_hi {
            self.blend(px, py, c, 1.0);
        }

        // Right partial pixel: how much of [ix_hi, ix_hi+1) is left of x_hi
        let right_cov = x_hi - ix_hi as f32;
        if right_cov > 0.0 {
            self.blend_c(ix_hi, py, c, right_cov.min(1.0), clip);
        }
    }

    /// Like [`Canvas::fill_span_aa`], but samples a BW-mode hatch pattern per
    /// pixel instead of blending a flat color. See [`Canvas::fill_rect_patterned`]
    /// for the `tx, ty, s` local-coordinate inversion.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn fill_span_aa_patterned(
        &mut self,
        x_lo: f32,
        x_hi: f32,
        py: i32,
        tx: f32,
        ty: f32,
        s: f32,
        pattern: FillPattern,
        clip: Clip,
    ) {
        if x_hi <= x_lo {
            return;
        }
        let black = Rgba::opaque(0, 0, 0);
        let local_y = py as f32 / s - ty;

        let ix_lo = x_lo.floor() as i32;
        let ix_hi = x_hi.floor() as i32;
        let blend_hatch = |canvas: &mut Self, px: i32, edge_cov: f32| {
            let local_x = px as f32 / s - tx;
            let hatch = pattern.hatch_coverage(local_x, local_y);
            if hatch > 0.0 {
                canvas.blend_c(px, py, black, edge_cov * hatch, clip);
            }
        };

        if ix_lo == ix_hi {
            let cov = (x_hi - x_lo).min(1.0);
            blend_hatch(self, ix_lo, cov);
            return;
        }

        // Left partial pixel: how much of [ix_lo, ix_lo+1) is right of x_lo
        let left_cov = ((ix_lo + 1) as f32 - x_lo).min(1.0);
        blend_hatch(self, ix_lo, left_cov);

        // Interior
        let int_lo = (ix_lo + 1).max(clip.x0);
        let int_hi = ix_hi.min(clip.x1);
        for px in int_lo..int_hi {
            blend_hatch(self, px, 1.0);
        }

        // Right partial pixel: how much of [ix_hi, ix_hi+1) is left of x_hi
        let right_cov = x_hi - ix_hi as f32;
        if right_cov > 0.0 {
            blend_hatch(self, ix_hi, right_cov.min(1.0));
        }
    }

    // ── Text rendering ────────────────────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        size: f32,
        c: Rgba,
        anchor: TextAnchor,
        rotate: Option<f32>,
        font: &Font,
        cache: &mut GlyphCache,
        clip: Clip,
    ) {
        if text.is_empty() {
            return;
        }
        if let Some(angle) = rotate {
            self.draw_text_rotated(x, y, text, size, c, anchor, angle, font, cache, clip);
        } else {
            let pen_x = anchor_pen_x(x, text, size, anchor, font, cache);
            self.rasterize_glyphs(pen_x, y, text, size, c, font, cache, clip);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rasterize_glyphs(
        &mut self,
        pen_x: f32,
        baseline_y: f32,
        text: &str,
        size: f32,
        c: Rgba,
        font: &Font,
        cache: &mut GlyphCache,
        clip: Clip,
    ) {
        let mut px = pen_x;
        for ch in text.chars() {
            let index = font.lookup_glyph_index(ch);
            let key = glyph_key(index, size);
            if !cache.glyphs.contains_key(&key) {
                // Size the glyph from its metrics before rasterizing it.
                let m = font.metrics_indexed(index, size);
                let max = (size * MAX_GLYPH_EM).max(1.0);
                // Also bound the bitmap by the canvas: at a huge font size an
                // ordinary glyph is a bitmap of gigabytes, and nothing that big
                // fits on the canvas anyway.
                let canvas_px = f64::from(self.width) * f64::from(self.height);
                if m.width as f32 > max
                    || m.height as f32 > max
                    || m.width as f64 * m.height as f64 > (4.0 * canvas_px).max(1e6)
                {
                    px += m.advance_width;
                    continue;
                }
                cache.insert(key, font.rasterize_indexed(index, size));
            }
            let (metrics, bitmap) = &cache.glyphs[&key];
            let gx = (px + metrics.xmin as f32).round() as i32;
            // fontdue ymin: pixels above baseline the bottom of the bitmap sits.
            // Positive = above baseline (ascenders). Negative = below (descenders).
            // In screen coords (y down): bitmap_top = baseline - ymin - height
            let gy = (baseline_y as i32) - metrics.ymin - metrics.height as i32;
            let mw = metrics.width;
            let adv = metrics.advance_width;
            for row in 0..metrics.height {
                let sy = gy + row as i32;
                if sy < clip.y0 || sy >= clip.y1 {
                    continue;
                }
                let row_off = row * mw;
                for col in 0..mw {
                    let sx = gx + col as i32;
                    if sx < clip.x0 || sx >= clip.x1 {
                        continue;
                    }
                    let byte = bitmap[row_off + col];
                    if byte > 0 {
                        self.blend(sx, sy, c, byte as f32 * (1.0 / 255.0));
                    }
                }
            }
            px += adv;
        }
    }

    /// Render text unrotated into a small offscreen canvas, then rotate-blit
    /// it into the main canvas using bilinear sampling. Rotation is around
    /// the anchor point (x, y) — matching SVG's `transform="rotate(a,x,y)"`.
    #[allow(clippy::too_many_arguments)]
    fn draw_text_rotated(
        &mut self,
        anchor_x: f32,
        anchor_y: f32,
        text: &str,
        size: f32,
        c: Rgba,
        anchor: TextAnchor,
        angle_deg: f32,
        font: &Font,
        cache: &mut GlyphCache,
        clip: Clip,
    ) {
        let text_w = measure_text(text, size, font, cache);
        // Offscreen buffer height for rotated text. 1.5em deliberately over-provisions
        // the real line box (ascent+descent ≈ 1.16em for the bundled font) so tall
        // accented caps never clip; the 0.3em baseline-from-bottom below likewise
        // exceeds the real descent (≈0.24em). Safe bounds, not exact metrics.
        let text_h = size * 1.5;
        let pad = 2.0f32;

        // The offscreen buffer follows the text, so bound it by the canvas:
        // rotated text bigger than the whole canvas several times over is
        // not drawn.
        let buf_w_f = (text_w + pad * 2.0).ceil() + 4.0;
        let buf_h_f = (text_h + pad * 2.0).ceil() + 4.0;
        let canvas_px = f64::from(self.width) * f64::from(self.height);
        if !(buf_w_f.is_finite() && buf_h_f.is_finite())
            || f64::from(buf_w_f) * f64::from(buf_h_f) > (4.0 * canvas_px).max(1e6)
        {
            return;
        }
        let buf_w = buf_w_f as u32;
        let buf_h = buf_h_f as u32;

        // In the offscreen buffer the anchor point is at (off_ax, off_ay).
        // off_ay is the baseline; off_ax depends on text anchor.
        let off_ax = match anchor {
            TextAnchor::Start => pad,
            TextAnchor::Middle => pad + text_w * 0.5,
            TextAnchor::End => pad + text_w,
        };
        let off_ay = buf_h as f32 - pad - size * 0.3; // baseline near bottom

        let mut offscreen = Canvas::new(buf_w, buf_h);
        // Transparent bg — pixels start at 0,0,0,0
        let off_pen_x = match anchor {
            TextAnchor::Start => pad,
            TextAnchor::Middle => pad,
            TextAnchor::End => pad,
        };
        offscreen.rasterize_glyphs(
            off_pen_x,
            off_ay,
            text,
            size,
            c,
            font,
            cache,
            Clip::full(buf_w, buf_h),
        );

        // Inverse-rotate each destination pixel to find its source in offscreen.
        // SVG rotate(θ) is CW in screen coords (y-down), matching positive θ here.
        let rad = angle_deg * std::f32::consts::PI / 180.0;
        let cos_a = rad.cos();
        let sin_a = rad.sin();

        // Bounding box of the rotated offscreen rectangle in canvas space
        let corners = [
            (0.0f32, 0.0f32),
            (buf_w as f32, 0.0f32),
            (buf_w as f32, buf_h as f32),
            (0.0f32, buf_h as f32),
        ];
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for (cx, cy) in &corners {
            let dx = cx - off_ax;
            let dy = cy - off_ay;
            let wx = anchor_x + cos_a * dx - sin_a * dy;
            let wy = anchor_y + sin_a * dx + cos_a * dy;
            min_x = min_x.min(wx);
            max_x = max_x.max(wx);
            min_y = min_y.min(wy);
            max_y = max_y.max(wy);
        }

        let dx0 = (min_x.floor() as i32).max(clip.x0);
        let dx1 = (max_x.ceil() as i32).min(clip.x1 - 1);
        let dy0 = (min_y.floor() as i32).max(clip.y0);
        let dy1 = (max_y.ceil() as i32).min(clip.y1 - 1);

        for dy in dy0..=dy1 {
            for dx in dx0..=dx1 {
                // Inverse rotation: canvas (dx, dy) → offscreen (src_x, src_y)
                let dxw = dx as f32 + 0.5 - anchor_x;
                let dyw = dy as f32 + 0.5 - anchor_y;
                let src_x = off_ax + cos_a * dxw + sin_a * dyw;
                let src_y = off_ay - sin_a * dxw + cos_a * dyw;
                let sample =
                    bilinear_rgba(&offscreen.pixels, buf_w, buf_h, src_x - 0.5, src_y - 0.5);
                if sample.a > 0 {
                    self.blend(dx, dy, sample, sample.a as f32 * (1.0 / 255.0));
                }
            }
        }
    }

    /// Blit a whole-label math pixmap at an arbitrary rotation.
    ///
    /// The pixmap (premultiplied RGBA from typst-render) already *is* the
    /// rendered label, so we treat it as the source buffer directly:
    /// inverse-rotation bilinear-sample it into the canvas around the anchor
    /// point `(anchor_x, anchor_y)`. The pixmap's anchor is at
    /// `(off_ax, baseline_offset_px)`, where `off_ax` depends on text anchor.
    #[cfg(feature = "typst-math")]
    fn blit_pixmap_rotated(
        &mut self,
        pm: &crate::render::math::MathPixmap,
        anchor_x: f32,
        anchor_y: f32,
        anchor: TextAnchor,
        angle_deg: f32,
        clip: Clip,
    ) {
        let w = pm.width_px as f32;
        let h = pm.height_px as f32;
        let off_ax = match anchor {
            TextAnchor::Start => 0.0,
            TextAnchor::Middle => w * 0.5,
            TextAnchor::End => w,
        };
        let off_ay = pm.baseline_offset_px as f32;

        let rad = angle_deg * std::f32::consts::PI / 180.0;
        let cos_a = rad.cos();
        let sin_a = rad.sin();

        // Bounding box of the rotated pixmap in canvas space.
        let corners = [(0.0f32, 0.0f32), (w, 0.0f32), (w, h), (0.0f32, h)];
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for (cx, cy) in &corners {
            let dx = cx - off_ax;
            let dy = cy - off_ay;
            let wx = anchor_x + cos_a * dx - sin_a * dy;
            let wy = anchor_y + sin_a * dx + cos_a * dy;
            min_x = min_x.min(wx);
            max_x = max_x.max(wx);
            min_y = min_y.min(wy);
            max_y = max_y.max(wy);
        }

        // Keep the rotated label inside the clip. A tall math label (e.g. a
        // rotated y-axis title with a superscript) can have a cross-extent
        // wider than the reserved margin and would otherwise clip glyphs at
        // the canvas edge — nudge it inward instead.
        let shift_x = (clip.x0 as f32 - min_x).max(0.0);
        let shift_y = (clip.y0 as f32 - min_y).max(0.0);
        let anchor_x = anchor_x + shift_x;
        let anchor_y = anchor_y + shift_y;
        min_x += shift_x;
        max_x += shift_x;
        min_y += shift_y;
        max_y += shift_y;

        let dx0 = (min_x.floor() as i32).max(clip.x0);
        let dx1 = (max_x.ceil() as i32).min(clip.x1 - 1);
        let dy0 = (min_y.floor() as i32).max(clip.y0);
        let dy1 = (max_y.ceil() as i32).min(clip.y1 - 1);

        for dy in dy0..=dy1 {
            for dx in dx0..=dx1 {
                let dxw = dx as f32 + 0.5 - anchor_x;
                let dyw = dy as f32 + 0.5 - anchor_y;
                let src_x = off_ax + cos_a * dxw + sin_a * dyw;
                let src_y = off_ay - sin_a * dxw + cos_a * dyw;
                // Bilinear over premultiplied RGBA, then un-premultiply for blend.
                let s = bilinear_rgba(
                    &pm.rgba,
                    pm.width_px,
                    pm.height_px,
                    src_x - 0.5,
                    src_y - 0.5,
                );
                if s.a == 0 {
                    continue;
                }
                let (r, g, b) = unpremultiply(s.r, s.g, s.b, s.a);
                self.blend(dx, dy, Rgba { r, g, b, a: 255 }, s.a as f32 * (1.0 / 255.0));
            }
        }
    }

    // ── PNG encode ────────────────────────────────────────────────────────────

    fn encode_png(self) -> Result<Vec<u8>, String> {
        let mut buf = Vec::with_capacity(self.pixels.len() / 4);
        let mut enc = png::Encoder::new(std::io::Cursor::new(&mut buf), self.width, self.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        // Standard "Software" text chunk recording the kuva version (best-effort).
        let _ = enc.add_text_chunk("Software".to_string(), format!("kuva {}", crate::VERSION));
        enc.write_header()
            .and_then(|mut w| w.write_image_data(&self.pixels))
            .map_err(|e| e.to_string())?;
        Ok(buf)
    }
}

// ── Glyph cache ───────────────────────────────────────────────────────────────

/// Most bytes of glyph bitmaps one [`GlyphCache`] keeps. A scene's text uses a
/// few hundred glyphs of a few hundred bytes each; a label of tens of thousands
/// of distinct characters at a large size could otherwise keep gigabytes.
const MAX_GLYPH_CACHE_BYTES: usize = 64 << 20;

/// Rasterized glyphs for one font, keyed by glyph index and size, so characters
/// that share a glyph share one bitmap. When adding a bitmap would take the
/// total past [`MAX_GLYPH_CACHE_BYTES`] the cache is emptied first, so it holds
/// at most that much (or one glyph, if a single glyph is larger).
struct GlyphCache {
    glyphs: HashMap<(u16, u32), (Metrics, Vec<u8>)>,
    bytes: usize,
}

impl GlyphCache {
    fn new() -> Self {
        Self {
            glyphs: HashMap::new(),
            bytes: 0,
        }
    }

    fn insert(&mut self, key: (u16, u32), glyph: (Metrics, Vec<u8>)) {
        let n = glyph.1.len();
        if self.bytes.saturating_add(n) > MAX_GLYPH_CACHE_BYTES {
            self.glyphs.clear();
            self.bytes = 0;
        }
        self.bytes += n;
        self.glyphs.insert(key, glyph);
    }
}

/// Cache key: glyph index + size in thousandths of a pixel (avoids f32 as
/// HashMap key).
#[inline]
fn glyph_key(index: u16, size: f32) -> (u16, u32) {
    (index, (size * 1000.0).round() as u32)
}

/// Width of `text`, from cached glyphs or the font's metrics. Measuring
/// never rasterizes: fontdue's `metrics` gives the same advance.
fn measure_text(text: &str, size: f32, font: &Font, cache: &mut GlyphCache) -> f32 {
    text.chars()
        .map(|ch| {
            match cache
                .glyphs
                .get(&glyph_key(font.lookup_glyph_index(ch), size))
            {
                Some((m, _)) => m.advance_width,
                None => font.metrics(ch, size).advance_width,
            }
        })
        .sum()
}

/// Measure text width using font metrics only (no rasterization, no cache).
fn measure_text_direct(text: &str, size: f32, font: &Font) -> f32 {
    text.chars()
        .map(|ch| font.metrics(ch, size).advance_width)
        .sum()
}

fn anchor_pen_x(
    x: f32,
    text: &str,
    size: f32,
    anchor: TextAnchor,
    font: &Font,
    cache: &mut GlyphCache,
) -> f32 {
    match anchor {
        TextAnchor::Start => x,
        TextAnchor::Middle => x - measure_text(text, size, font, cache) * 0.5,
        TextAnchor::End => x - measure_text(text, size, font, cache),
    }
}

// ── Shared font ───────────────────────────────────────────────────────────────

fn shared_font() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| {
        Font::from_bytes(crate::fonts::dejavu_sans(), FontSettings::default())
            .expect("bundled DejaVu Sans TTF is valid")
    })
}

fn shared_font_bold() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| {
        Font::from_bytes(crate::fonts::dejavu_sans_bold(), FontSettings::default())
            .expect("bundled DejaVu Sans Bold TTF is valid")
    })
}

fn shared_font_oblique() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| {
        Font::from_bytes(crate::fonts::dejavu_sans_oblique(), FontSettings::default())
            .expect("bundled DejaVu Sans Oblique TTF is valid")
    })
}

fn shared_font_mono() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| {
        Font::from_bytes(crate::fonts::dejavu_sans_mono(), FontSettings::default())
            .expect("bundled DejaVu Sans Mono TTF is valid")
    })
}

/// The bundled DejaVu font a built-in face's metrics were taken from. There is no
/// bold-oblique file, so bold italic draws (and is measured) as bold.
fn builtin_raster_font(style: FontStyle) -> &'static Font {
    match style {
        FontStyle::Regular | FontStyle::Tick => shared_font(),
        FontStyle::Bold | FontStyle::BoldItalic => shared_font_bold(),
        FontStyle::Italic => shared_font_oblique(),
        FontStyle::Mono => shared_font_mono(),
    }
}

/// The font to draw a resolved face with: exactly the face layout measured. A
/// registered face fontdue cannot parse falls back to the DejaVu face for `style`.
#[cfg_attr(not(feature = "custom_fonts"), allow(unused_variables))]
fn raster_font(face: &ResolvedFace, style: FontStyle) -> &Font {
    match &face.source {
        FaceSource::Builtin(builtin) => builtin_raster_font(*builtin),
        #[cfg(feature = "custom_fonts")]
        FaceSource::Registered(registered) => registered
            .raster_font()
            .unwrap_or_else(|| builtin_raster_font(style)),
    }
}

/// The fonts for text under the current tick-label family (`None` outside a
/// tick-label group), resolved once per family per scene.
fn font_set<'a>(
    sets: &'a mut HashMap<Option<String>, FontSet>,
    scene: &Scene,
    tick: &Option<String>,
) -> &'a FontSet {
    sets.entry(tick.clone()).or_insert_with(|| {
        FontSet::resolve(scene.font_family.as_deref(), tick.as_deref())
            .with_mono(scene.mono_font_family.as_deref())
    })
}

/// The glyph cache for one font. Fonts are keyed by address: every font drawn in
/// a scene lives for the whole render (statics, or faces held by `font_set`).
fn glyph_cache_for<'a>(
    caches: &'a mut HashMap<usize, GlyphCache>,
    font: &Font,
) -> &'a mut GlyphCache {
    caches
        .entry(font as *const Font as usize)
        .or_insert_with(GlyphCache::new)
}

// ── SVG path parsing ──────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
enum PathCmd {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    /// Cubic bezier: cp1x cp1y cp2x cp2y ex ey
    CubicTo(f32, f32, f32, f32, f32, f32),
    ClosePath,
}

fn parse_svg_path(d: &str) -> Vec<PathCmd> {
    let mut out = Vec::new();
    let b = d.as_bytes();
    let mut i = 0;
    let mut cx = 0.0f32;
    let mut cy = 0.0f32;
    let mut sub_start = (0.0f32, 0.0f32);

    fn skip(b: &[u8], i: &mut usize) {
        while *i < b.len() && matches!(b[*i], b' ' | b',' | b'\n' | b'\r' | b'\t') {
            *i += 1;
        }
    }

    fn num(b: &[u8], i: &mut usize) -> Option<f32> {
        skip(b, i);
        let s = *i;
        if *i < b.len() && matches!(b[*i], b'-' | b'+') {
            *i += 1;
        }
        let mut dot = false;
        while *i < b.len() && (b[*i].is_ascii_digit() || (b[*i] == b'.' && !dot)) {
            if b[*i] == b'.' {
                dot = true;
            }
            *i += 1;
        }
        if *i < b.len() && matches!(b[*i], b'e' | b'E') {
            *i += 1;
            if *i < b.len() && matches!(b[*i], b'-' | b'+') {
                *i += 1;
            }
            while *i < b.len() && b[*i].is_ascii_digit() {
                *i += 1;
            }
        }
        if s == *i {
            return None;
        }
        std::str::from_utf8(&b[s..*i]).ok()?.parse().ok()
    }

    fn flag(b: &[u8], i: &mut usize) -> Option<u8> {
        skip(b, i);
        if *i < b.len() && matches!(b[*i], b'0' | b'1') {
            let v = b[*i] - b'0';
            *i += 1;
            Some(v)
        } else {
            None
        }
    }

    while i < b.len() {
        skip(b, &mut i);
        if i >= b.len() {
            break;
        }
        let cmd = b[i];
        if cmd.is_ascii_alphabetic() {
            i += 1;
        }
        let rel = cmd.is_ascii_lowercase() && !matches!(cmd, b'z' | b'Z');

        match cmd | 0x20 {
            // to lowercase
            b'm' => {
                while let Some(x) = num(b, &mut i) {
                    let Some(y) = num(b, &mut i) else { break };
                    let (ax, ay) = if rel { (cx + x, cy + y) } else { (x, y) };
                    cx = ax;
                    cy = ay;
                    sub_start = (ax, ay);
                    out.push(PathCmd::MoveTo(ax, ay));
                    skip(b, &mut i);
                    if i >= b.len() || b[i].is_ascii_alphabetic() {
                        break;
                    }
                    // Implicit L after M
                    let Some(x2) = num(b, &mut i) else { break };
                    let Some(y2) = num(b, &mut i) else { break };
                    let (bx2, by2) = if rel { (cx + x2, cy + y2) } else { (x2, y2) };
                    cx = bx2;
                    cy = by2;
                    out.push(PathCmd::LineTo(bx2, by2));
                    skip(b, &mut i);
                    if i >= b.len() || b[i].is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            b'l' => {
                while let Some(x) = num(b, &mut i) {
                    let Some(y) = num(b, &mut i) else { break };
                    let (ax, ay) = if rel { (cx + x, cy + y) } else { (x, y) };
                    cx = ax;
                    cy = ay;
                    out.push(PathCmd::LineTo(ax, ay));
                    skip(b, &mut i);
                    if i >= b.len() || b[i].is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            b'h' => {
                while let Some(x) = num(b, &mut i) {
                    cx = if rel { cx + x } else { x };
                    out.push(PathCmd::LineTo(cx, cy));
                    skip(b, &mut i);
                    if i >= b.len() || b[i].is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            b'v' => {
                while let Some(y) = num(b, &mut i) {
                    cy = if rel { cy + y } else { y };
                    out.push(PathCmd::LineTo(cx, cy));
                    skip(b, &mut i);
                    if i >= b.len() || b[i].is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            b'c' => {
                while let Some(x1) = num(b, &mut i) {
                    let Some(y1) = num(b, &mut i) else { break };
                    let Some(x2) = num(b, &mut i) else { break };
                    let Some(y2) = num(b, &mut i) else { break };
                    let Some(x) = num(b, &mut i) else { break };
                    let Some(y) = num(b, &mut i) else { break };
                    let base = if rel { (cx, cy) } else { (0.0, 0.0) };
                    let (ax1, ay1) = (base.0 + x1, base.1 + y1);
                    let (ax2, ay2) = (base.0 + x2, base.1 + y2);
                    let (ax, ay) = (base.0 + x, base.1 + y);
                    cx = ax;
                    cy = ay;
                    out.push(PathCmd::CubicTo(ax1, ay1, ax2, ay2, ax, ay));
                    skip(b, &mut i);
                    if i >= b.len() || b[i].is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            b'a' => {
                while let Some(rx) = num(b, &mut i) {
                    let Some(ry) = num(b, &mut i) else { break };
                    let Some(xrot) = num(b, &mut i) else { break };
                    let Some(la) = flag(b, &mut i) else { break };
                    let Some(sw) = flag(b, &mut i) else { break };
                    let Some(x) = num(b, &mut i) else { break };
                    let Some(y) = num(b, &mut i) else { break };
                    let (ex, ey) = if rel { (cx + x, cy + y) } else { (x, y) };
                    svg_arc_to_cubics(cx, cy, rx, ry, xrot, la != 0, sw != 0, ex, ey, &mut out);
                    cx = ex;
                    cy = ey;
                    skip(b, &mut i);
                    if i >= b.len() || b[i].is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            b'z' => {
                out.push(PathCmd::ClosePath);
                cx = sub_start.0;
                cy = sub_start.1;
            }
            _ => {
                i += 1;
            }
        }
    }
    out
}

// ── SVG arc → cubic beziers ───────────────────────────────────────────────────
//
// Implements SVG 1.1 spec Appendix F endpoint-to-center parameterization,
// then splits into ≤90° segments and approximates each with a cubic bezier
// using the standard Riškus/Maisonobe α formula.

#[allow(clippy::too_many_arguments)]
fn svg_arc_to_cubics(
    x1: f32,
    y1: f32,
    mut rx: f32,
    mut ry: f32,
    x_rot_deg: f32,
    large_arc: bool,
    sweep: bool,
    x2: f32,
    y2: f32,
    out: &mut Vec<PathCmd>,
) {
    if (x1 - x2).abs() < 1e-5 && (y1 - y2).abs() < 1e-5 {
        return;
    }
    rx = rx.abs();
    ry = ry.abs();
    if rx < 1e-5 || ry < 1e-5 {
        out.push(PathCmd::LineTo(x2, y2));
        return;
    }

    let phi = x_rot_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();

    // Midpoint in rotated frame (SVG spec F.6.5.1)
    let dx2 = (x1 - x2) * 0.5;
    let dy2 = (y1 - y2) * 0.5;
    let x1p = cos_phi * dx2 + sin_phi * dy2;
    let y1p = -sin_phi * dx2 + cos_phi * dy2;

    // Ensure radii are large enough (spec F.6.6.3)
    let lambda = (x1p / rx) * (x1p / rx) + (y1p / ry) * (y1p / ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }

    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let x1p2 = x1p * x1p;
    let y1p2 = y1p * y1p;

    // Center in rotated frame (spec F.6.5.2)
    let num = (rx2 * ry2 - rx2 * y1p2 - ry2 * x1p2).max(0.0);
    let den = rx2 * y1p2 + ry2 * x1p2;
    let sq = if den.abs() < 1e-10 {
        0.0
    } else {
        (num / den).sqrt()
    };
    let sign = if large_arc == sweep { -1.0f32 } else { 1.0f32 };
    let cxp = sign * sq * (rx * y1p / ry);
    let cyp = -sign * sq * (ry * x1p / rx);

    // Center in original frame (spec F.6.5.3)
    let cx = cos_phi * cxp - sin_phi * cyp + (x1 + x2) * 0.5;
    let cy = sin_phi * cxp + cos_phi * cyp + (y1 + y2) * 0.5;

    // Angles (spec F.6.5.5–6)
    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;

    let theta1 = vec2_angle(1.0, 0.0, ux, uy);
    let mut d_theta = vec2_angle(ux, uy, vx, vy);
    if !sweep && d_theta > 0.0 {
        d_theta -= std::f32::consts::TAU;
    }
    if sweep && d_theta < 0.0 {
        d_theta += std::f32::consts::TAU;
    }

    // Split into ≤90° segments
    let n = (d_theta.abs() / (std::f32::consts::PI * 0.5)).ceil() as i32;
    let n = n.max(1);
    let seg = d_theta / n as f32;
    let mut theta = theta1;
    for _ in 0..n {
        arc_seg_cubic(cx, cy, rx, ry, cos_phi, sin_phi, theta, seg, out);
        theta += seg;
    }
}

fn vec2_angle(ux: f32, uy: f32, vx: f32, vy: f32) -> f32 {
    let dot = (ux * vx + uy * vy).clamp(-1.0, 1.0)
        / ((ux * ux + uy * uy) * (vx * vx + vy * vy))
            .sqrt()
            .max(1e-10);
    let a = dot.acos();
    if ux * vy - uy * vx < 0.0 {
        -a
    } else {
        a
    }
}

/// Convert a single arc segment (angle `theta` to `theta + d_theta`, guaranteed
/// ≤90°) to a cubic bezier via the standard α = (4/3)·tan(dθ/4) formula.
#[allow(clippy::too_many_arguments)]
fn arc_seg_cubic(
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    cos_phi: f32,
    sin_phi: f32,
    theta: f32,
    d_theta: f32,
    out: &mut Vec<PathCmd>,
) {
    let alpha = (4.0 / 3.0) * (d_theta * 0.25).tan();
    let (sin_t, cos_t) = theta.sin_cos();
    let (sin_t2, cos_t2) = (theta + d_theta).sin_cos();

    // Points and tangent derivatives on the (centered, axis-aligned) ellipse
    let (ex1, ey1) = (rx * cos_t, ry * sin_t);
    let (ex2, ey2) = (rx * cos_t2, ry * sin_t2);
    let (dx1, dy1) = (-rx * sin_t, ry * cos_t); // tangent at start
    let (dx2, dy2) = (-rx * sin_t2, ry * cos_t2); // tangent at end

    // Control points in the rotated+translated frame
    let cp1 = ellipse_to_canvas(
        ex1 + alpha * dx1,
        ey1 + alpha * dy1,
        cx,
        cy,
        cos_phi,
        sin_phi,
    );
    let cp2 = ellipse_to_canvas(
        ex2 - alpha * dx2,
        ey2 - alpha * dy2,
        cx,
        cy,
        cos_phi,
        sin_phi,
    );
    let p2 = ellipse_to_canvas(ex2, ey2, cx, cy, cos_phi, sin_phi);

    out.push(PathCmd::CubicTo(cp1.0, cp1.1, cp2.0, cp2.1, p2.0, p2.1));
}

#[inline]
fn ellipse_to_canvas(ex: f32, ey: f32, cx: f32, cy: f32, cos_phi: f32, sin_phi: f32) -> (f32, f32) {
    (
        cos_phi * ex - sin_phi * ey + cx,
        sin_phi * ex + cos_phi * ey + cy,
    )
}

// ── Adaptive bezier tessellation (de Casteljau) ───────────────────────────────
//
// Recursion stops when the midpoint of the bezier deviates from the chord by
// less than `tol` pixels. This concentrates segments where the curve bends.

/// Deepest split of one cubic. A curve flattens 4x per level, so this is far
/// past what any real curve needs, and caps one curve at 65536 points.
const MAX_CUBIC_DEPTH: u32 = 16;

/// The box (min, max) that tessellation cares about, in path coordinates.
type CullBox = ((f32, f32), (f32, f32));

#[allow(clippy::too_many_arguments)]
fn tessellate_cubic(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    tol: f32,
    cull: CullBox,
    depth: u32,
    out: &mut Vec<(f32, f32)>,
) {
    let pts = [p0, p1, p2, p3];
    // A curve whose control points all lie past one edge of the box stays
    // there, and so does its chord, so the chord is drawn and filled the same.
    // Non-finite points can't be split meaningfully either.
    let (lo, hi) = cull;
    let outside = pts.iter().all(|p| p.0 < lo.0)
        || pts.iter().all(|p| p.0 > hi.0)
        || pts.iter().all(|p| p.1 < lo.1)
        || pts.iter().all(|p| p.1 > hi.1);
    let finite = pts.iter().all(|p| p.0.is_finite() && p.1.is_finite());
    if outside || !finite || depth >= MAX_CUBIC_DEPTH {
        out.push(p3);
        return;
    }
    // Midpoint of the bezier vs midpoint of the chord
    let mid = (
        0.125 * (p0.0 + 3.0 * p1.0 + 3.0 * p2.0 + p3.0),
        0.125 * (p0.1 + 3.0 * p1.1 + 3.0 * p2.1 + p3.1),
    );
    let lin = ((p0.0 + p3.0) * 0.5, (p0.1 + p3.1) * 0.5);
    let dx = mid.0 - lin.0;
    let dy = mid.1 - lin.1;
    if dx * dx + dy * dy < tol * tol {
        out.push(p3);
        return;
    }
    // De Casteljau split at t = 0.5
    let q0 = mid2(p0, p1);
    let q1 = mid2(p1, p2);
    let q2 = mid2(p2, p3);
    let r0 = mid2(q0, q1);
    let r1 = mid2(q1, q2);
    let s = mid2(r0, r1);
    tessellate_cubic(p0, q0, r0, s, tol, cull, depth + 1, out);
    tessellate_cubic(s, r1, q2, p3, tol, cull, depth + 1, out);
}

#[inline]
fn mid2(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
}

/// Tessellate a list of path commands into sub-paths of (f32,f32) vertices.
fn tessellate_path(cmds: &[PathCmd], tol: f32, cull: CullBox) -> Vec<Vec<(f32, f32)>> {
    let mut paths: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut cur: Vec<(f32, f32)> = Vec::new();
    let mut pen = (0.0f32, 0.0f32);
    let mut sub_start = (0.0f32, 0.0f32);

    for &cmd in cmds {
        match cmd {
            PathCmd::MoveTo(x, y) => {
                if cur.len() > 1 {
                    paths.push(std::mem::take(&mut cur));
                } else {
                    cur.clear();
                }
                cur.push((x, y));
                pen = (x, y);
                sub_start = (x, y);
            }
            PathCmd::LineTo(x, y) => {
                cur.push((x, y));
                pen = (x, y);
            }
            PathCmd::CubicTo(x1, y1, x2, y2, x, y) => {
                tessellate_cubic(pen, (x1, y1), (x2, y2), (x, y), tol, cull, 0, &mut cur);
                pen = (x, y);
            }
            PathCmd::ClosePath => {
                if (pen.0 - sub_start.0).abs() > 0.01 || (pen.1 - sub_start.1).abs() > 0.01 {
                    cur.push(sub_start);
                }
                if cur.len() > 1 {
                    paths.push(std::mem::take(&mut cur));
                } else {
                    cur.clear();
                }
                pen = sub_start;
            }
        }
    }
    if cur.len() > 1 {
        paths.push(cur);
    }
    paths
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// Coverage of pixel column/row `px` under a 1D interval [lo, hi].
/// Computes the overlap of [lo, hi] with the pixel interval [px, px+1).
#[inline]
fn partial_cov(lo: f32, hi: f32, px: i32) -> f32 {
    let p0 = px as f32;
    (hi.min(p0 + 1.0) - lo.max(p0)).clamp(0.0, 1.0)
}

fn parse_dasharray(s: &str) -> Vec<f32> {
    s.split([' ', ','])
        .filter_map(|t| t.trim().parse::<f32>().ok())
        .filter(|&v| v > 0.0)
        .collect()
}

/// Bilinear RGBA sample from a pixel buffer. Returns (0,0,0,0) for out-of-bounds.
/// Un-premultiply a premultiplied-alpha pixel to straight RGB. typst-render
/// outputs premultiplied RGBA; `blend()` expects straight color + coverage.
/// Callers must ensure `a > 0`.
#[cfg(feature = "typst-math")]
#[inline]
fn unpremultiply(r: u8, g: u8, b: u8, a: u8) -> (u8, u8, u8) {
    if a == 255 {
        (r, g, b)
    } else {
        let af = a as u32;
        (
            (r as u32 * 255 / af).min(255) as u8,
            (g as u32 * 255 / af).min(255) as u8,
            (b as u32 * 255 / af).min(255) as u8,
        )
    }
}

fn bilinear_rgba(pixels: &[u8], w: u32, h: u32, x: f32, y: f32) -> Rgba {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x.floor();
    let fy = y - y.floor();

    let get = |xi: i32, yi: i32| -> [f32; 4] {
        if xi < 0 || yi < 0 || xi >= w as i32 || yi >= h as i32 {
            return [0.0; 4];
        }
        let idx = (yi as usize * w as usize + xi as usize) * 4;
        [
            pixels[idx] as f32,
            pixels[idx + 1] as f32,
            pixels[idx + 2] as f32,
            pixels[idx + 3] as f32,
        ]
    };

    let [r00, g00, b00, a00] = get(x0, y0);
    let [r10, g10, b10, a10] = get(x0 + 1, y0);
    let [r01, g01, b01, a01] = get(x0, y0 + 1);
    let [r11, g11, b11, a11] = get(x0 + 1, y0 + 1);

    let lerp = |a: f32, b: f32, c: f32, d: f32| -> u8 {
        ((a + (b - a) * fx) + ((c + (d - c) * fx) - (a + (b - a) * fx)) * fy) as u8
    };

    Rgba {
        r: lerp(r00, r10, r01, r11),
        g: lerp(g00, g10, g01, g11),
        b: lerp(b00, b10, b01, b11),
        a: lerp(a00, a10, a01, a11),
    }
}

// ── Color conversion ──────────────────────────────────────────────────────────

fn kcolor_to_rgba(c: &KColor) -> Option<Rgba> {
    match c {
        KColor::Rgb(r, g, b) => Some(Rgba::opaque(*r, *g, *b)),
        KColor::None => None,
        // Reuse the existing parser in color.rs which covers all CSS names used
        // in kuva. Any color it returns as Css(_) is genuinely unknown; skip it.
        KColor::Css(s) => match KColor::from(s.as_ref()) {
            KColor::Rgb(r, g, b) => Some(Rgba::opaque(r, g, b)),
            _ => None,
        },
    }
}

fn css_to_rgba(s: &str) -> Option<Rgba> {
    kcolor_to_rgba(&KColor::from(s))
}

/// If `c` is a `fill="url(#kuva-fp-...)"` reference to one of `bw.rs`'s hatch
/// patterns, returns the pattern. The raster backend can't resolve an SVG
/// `<pattern>` paint server, so BW-mode pattern overlays are rasterized
/// directly via [`FillPattern::hatch_coverage`] instead.
fn pattern_from_fill(c: &KColor) -> Option<FillPattern> {
    match c {
        KColor::Css(s) => {
            let id = s.strip_prefix("url(#")?.strip_suffix(')')?;
            FillPattern::from_id(id)
        }
        _ => None,
    }
}

// ── Transform stack helper ────────────────────────────────────────────────────

fn parse_translate(t: &str) -> (f32, f32) {
    let t = t.trim();
    if let Some(inner) = t
        .strip_prefix("translate(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let mut parts = inner.split(',');
        let x = parts
            .next()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0.0);
        let y = parts
            .next()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0.0);
        return (x, y);
    }
    (0.0, 0.0)
}

// ── Public backend ────────────────────────────────────────────────────────────

/// Most pixels [`RasterBackend::render_scene`] draws (2^28, a 1 GiB RGBA
/// buffer): for example 16,384 x 16,384. A larger canvas is an error.
pub const MAX_RASTER_PIXELS: u64 = 1 << 28;

/// Largest marker radius, in device pixels, drawn from a precomputed coverage
/// mask (a (2r + 3)^2 byte buffer, about 4 MB at this radius). A larger
/// `CircleBatch` radius fills each circle directly instead.
const MAX_CIRCLE_MASK_RADIUS: f32 = 1024.0;

/// Largest glyph bitmap drawn, in em on each side. A glyph whose outline is
/// bigger (only a broken or crafted font has one) is not drawn.
const MAX_GLYPH_EM: f32 = 8.0;

pub struct RasterBackend {
    pub scale: f32,
}

impl Default for RasterBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl RasterBackend {
    pub fn new() -> Self {
        Self { scale: 2.0 }
    }

    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Rasterize `scene` and encode it as PNG.
    ///
    /// Fails without allocating when the scaled canvas would have more than
    /// [`MAX_RASTER_PIXELS`] pixels, or a zero or non-finite size.
    pub fn render_scene(&self, scene: &Scene) -> Result<Vec<u8>, String> {
        let (w_f, h_f) = (
            (scene.width * f64::from(self.scale)).ceil(),
            (scene.height * f64::from(self.scale)).ceil(),
        );
        if !(w_f.is_finite() && h_f.is_finite()) {
            return Err(format!(
                "scene size {} x {} at scale {} is not finite",
                scene.width, scene.height, self.scale
            ));
        }
        if w_f * h_f > MAX_RASTER_PIXELS as f64 {
            return Err(format!(
                "a {w_f} x {h_f} pixel image is more than the {MAX_RASTER_PIXELS} pixels \
                 the PNG backend draws; use a smaller size or scale, or SVG output"
            ));
        }
        let w = (scene.width as f32 * self.scale).ceil() as u32;
        let h = (scene.height as f32 * self.scale).ceil() as u32;
        if w == 0 || h == 0 {
            return Err("scene has zero dimensions".into());
        }

        let mut canvas = Canvas::new(w, h);
        let bg = scene
            .background_color
            .as_deref()
            .and_then(css_to_rgba)
            .unwrap_or(Rgba::opaque(255, 255, 255));
        canvas.fill_background(bg);

        // Text is drawn in the faces layout measured: the scene's family, and
        // inside a tick-label group (a `font-family` attribute) that group's family
        // as the tick font.
        let mut font_sets: HashMap<Option<String>, FontSet> = HashMap::new();
        let mut font_groups: Vec<Option<String>> = Vec::new();
        let mut tick_family: Option<String> = None;
        let mut glyph_caches: HashMap<usize, GlyphCache> = HashMap::new();
        let s = self.scale;

        let default_text = scene
            .text_color
            .as_deref()
            .and_then(css_to_rgba)
            .unwrap_or(Rgba::opaque(0, 0, 0));

        let mut tx_stack: Vec<(f32, f32)> = vec![(0.0, 0.0)];
        let mut clip_stack: Vec<Clip> = vec![Clip::full(w, h)];

        // Precomputed circle masks: key = radius in 16ths of a scaled pixel
        let mut mask_cache: HashMap<u32, (i32, Vec<u8>)> = HashMap::new();

        for elem in &scene.elements {
            let (tx, ty) = *tx_stack.last().unwrap();
            let clip = *clip_stack.last().unwrap();

            // Helper: apply scale + translate to a scene coordinate
            macro_rules! sx {
                ($v:expr) => {
                    ($v as f32 + tx) * s
                };
            }
            macro_rules! sy {
                ($v:expr) => {
                    ($v as f32 + ty) * s
                };
            }

            match elem {
                Primitive::GroupStart {
                    transform,
                    extra_attrs,
                    ..
                } => {
                    let (dx, dy) = transform
                        .as_deref()
                        .map(parse_translate)
                        .unwrap_or((0.0, 0.0));
                    tx_stack.push((tx + dx, ty + dy));
                    clip_stack.push(clip);
                    font_groups.push(tick_group_family(extra_attrs.as_deref()));
                    tick_family = font_groups.iter().rev().find_map(Clone::clone);
                }
                Primitive::GroupEnd => {
                    if tx_stack.len() > 1 {
                        tx_stack.pop();
                    }
                    if clip_stack.len() > 1 {
                        clip_stack.pop();
                    }
                    font_groups.pop();
                    tick_family = font_groups.iter().rev().find_map(Clone::clone);
                }
                Primitive::ClipStart {
                    x,
                    y,
                    width,
                    height,
                    ..
                } => {
                    let new_clip = Clip {
                        x0: sx!(*x).floor() as i32,
                        y0: sy!(*y).floor() as i32,
                        x1: sx!(*x + *width).ceil() as i32,
                        y1: sy!(*y + *height).ceil() as i32,
                    };
                    clip_stack.push(clip.intersect(new_clip));
                }
                Primitive::ClipEnd => {
                    if clip_stack.len() > 1 {
                        clip_stack.pop();
                    }
                }

                Primitive::Rect {
                    x,
                    y,
                    width,
                    height,
                    fill,
                    stroke,
                    stroke_width,
                    opacity,
                } => {
                    let (fx, fy, fw, fh) =
                        (sx!(*x), sy!(*y), *width as f32 * s, *height as f32 * s);
                    if let Some(rgba) = kcolor_to_rgba(fill) {
                        let rgba = if let Some(op) = opacity {
                            rgba.with_alpha((op.clamp(0.0, 1.0) * rgba.a as f64) as u8)
                        } else {
                            rgba
                        };
                        canvas.fill_rect(fx, fy, fw, fh, rgba, clip);
                    } else if let Some(pattern) = pattern_from_fill(fill) {
                        canvas.fill_rect_patterned(fx, fy, fw, fh, tx, ty, s, pattern, clip);
                    }
                    if let Some(sc) = stroke {
                        if let Some(sc_rgba) = kcolor_to_rgba(sc) {
                            let sw = stroke_width.unwrap_or(1.0) as f32 * s;
                            let pts = [
                                (fx, fy),
                                (fx + fw, fy),
                                (fx + fw, fy + fh),
                                (fx, fy + fh),
                                (fx, fy),
                            ];
                            for i in 0..4 {
                                canvas.draw_line(
                                    pts[i].0,
                                    pts[i].1,
                                    pts[i + 1].0,
                                    pts[i + 1].1,
                                    sc_rgba,
                                    sw,
                                    None,
                                    clip,
                                );
                            }
                        }
                    }
                }

                Primitive::RectBatch {
                    x,
                    y,
                    w: ws,
                    h: hs,
                    fills,
                } => {
                    for i in 0..x.len() {
                        if let Some(rgba) = kcolor_to_rgba(&fills[i]) {
                            canvas.fill_rect(
                                sx!(x[i]),
                                sy!(y[i]),
                                ws[i] as f32 * s,
                                hs[i] as f32 * s,
                                rgba,
                                clip,
                            );
                        }
                    }
                }

                Primitive::Line {
                    x1,
                    y1,
                    x2,
                    y2,
                    stroke,
                    stroke_width,
                    stroke_dasharray,
                } => {
                    if let Some(rgba) = kcolor_to_rgba(stroke) {
                        canvas.draw_line(
                            sx!(*x1),
                            sy!(*y1),
                            sx!(*x2),
                            sy!(*y2),
                            rgba,
                            *stroke_width as f32 * s,
                            stroke_dasharray.as_deref(),
                            clip,
                        );
                    }
                }

                Primitive::Circle {
                    cx,
                    cy,
                    r,
                    fill,
                    fill_opacity,
                    stroke,
                    stroke_width,
                } => {
                    let (fcx, fcy, fr) = (sx!(*cx), sy!(*cy), *r as f32 * s);
                    // A negative (or NaN) radius draws nothing, as in SVG.
                    let drawn = fr >= 0.0;
                    if let (Some(rgba), true) = (kcolor_to_rgba(fill), drawn) {
                        let rgba = fill_opacity
                            .map(|op| rgba.with_alpha((op.clamp(0.0, 1.0) * 255.0) as u8))
                            .unwrap_or(rgba);
                        canvas.fill_circle_aa(fcx, fcy, fr, rgba, clip);
                    }
                    if let (Some(sc), true) = (stroke, drawn) {
                        if let Some(sc_rgba) = kcolor_to_rgba(sc) {
                            canvas.stroke_circle_aa(
                                fcx,
                                fcy,
                                fr,
                                sc_rgba,
                                stroke_width.unwrap_or(1.0) as f32 * s,
                                clip,
                            );
                        }
                    }
                }

                Primitive::CircleBatch {
                    cx,
                    cy,
                    r,
                    fill,
                    fill_opacity,
                    stroke,
                    stroke_width,
                } => {
                    if let Some(rgba) = kcolor_to_rgba(fill) {
                        let rgba = fill_opacity
                            .map(|op| rgba.with_alpha((op.clamp(0.0, 1.0) * 255.0) as u8))
                            .unwrap_or(rgba);
                        let fr = *r as f32 * s;
                        if !fr.is_finite() || fr < 0.0 {
                            // No circle to draw: SVG viewers draw none for a
                            // non-finite or negative radius either.
                        } else if fr <= MAX_CIRCLE_MASK_RADIUS {
                            let key = (fr * 16.0).round() as u32;
                            let entry = mask_cache
                                .entry(key)
                                .or_insert_with(|| Canvas::make_circle_mask(fr));
                            let half = entry.0;
                            let mask = &entry.1 as *const Vec<u8>; // raw ptr to avoid borrow split

                            for i in 0..cx.len() {
                                let ix = sx!(cx[i]).round() as i32;
                                let iy = sy!(cy[i]).round() as i32;
                                // SAFETY: mask_cache is not mutated in this loop
                                canvas.blit_circle_mask(
                                    ix,
                                    iy,
                                    half,
                                    unsafe { &*mask },
                                    rgba,
                                    clip,
                                );
                            }
                        } else {
                            // Too big to precompute: each circle is filled
                            // directly, visiting only the pixels inside `clip`.
                            for i in 0..cx.len() {
                                canvas.fill_circle_aa(sx!(cx[i]), sy!(cy[i]), fr, rgba, clip);
                            }
                        }

                        if let (Some(sc), true) = (stroke, fr >= 0.0) {
                            if let Some(sc_rgba) = kcolor_to_rgba(sc) {
                                let sw = stroke_width.unwrap_or(1.0) as f32 * s;
                                for i in 0..cx.len() {
                                    canvas.stroke_circle_aa(
                                        sx!(cx[i]),
                                        sy!(cy[i]),
                                        fr,
                                        sc_rgba,
                                        sw,
                                        clip,
                                    );
                                }
                            }
                        }
                    }
                }

                Primitive::Path(pd) => {
                    let cmds = parse_svg_path(&pd.d);
                    // The canvas margin box, taken back to path coordinates.
                    let ((lx, ly), (hx, hy)) = canvas.margin_box();
                    let to_path = |px: f64, t: f32| (px / s as f64) as f32 - t;
                    let cull = (
                        (to_path(lx, tx), to_path(ly, ty)),
                        (to_path(hx, tx), to_path(hy, ty)),
                    );
                    let subs = tessellate_path(&cmds, 0.25, cull);

                    // Apply scale + translate to tessellated points
                    let transform_pts = |sub: &Vec<(f32, f32)>| -> Vec<(f32, f32)> {
                        sub.iter()
                            .map(|&(x, y)| ((x + tx) * s, (y + ty) * s))
                            .collect()
                    };

                    if let Some(ref fc) = pd.fill {
                        // All contours must go through one winding pass, or
                        // inner contours paint their holes shut.
                        let owned: Vec<Vec<(f32, f32)>> = subs.iter().map(transform_pts).collect();
                        let refs: Vec<&[(f32, f32)]> = owned.iter().map(|v| v.as_slice()).collect();
                        if let Some(mut rgba) = kcolor_to_rgba(fc) {
                            if let Some(op) = pd.opacity {
                                rgba = rgba.with_alpha((op.clamp(0.0, 1.0) * 255.0) as u8);
                            }
                            canvas.fill_contours(&refs, rgba, clip);
                        } else if let Some(pattern) = pattern_from_fill(fc) {
                            canvas.fill_contours_patterned(&refs, tx, ty, s, pattern, clip);
                        }
                    }

                    if !matches!(pd.stroke, KColor::None) {
                        if let Some(rgba) = kcolor_to_rgba(&pd.stroke) {
                            let sw = pd.stroke_width as f32 * s;
                            let dash = pd.stroke_dasharray.as_deref();
                            for sub in &subs {
                                let pts = transform_pts(sub);
                                for j in 0..pts.len().saturating_sub(1) {
                                    canvas.draw_line(
                                        pts[j].0,
                                        pts[j].1,
                                        pts[j + 1].0,
                                        pts[j + 1].1,
                                        rgba,
                                        sw,
                                        dash,
                                        clip,
                                    );
                                }
                            }
                        }
                    }
                }

                Primitive::PolyLine {
                    points,
                    stroke,
                    stroke_width,
                    stroke_dasharray,
                } => {
                    if let Some(rgba) = kcolor_to_rgba(stroke) {
                        let sw = *stroke_width as f32 * s;
                        let n = points.len();
                        if n < 2 {
                            // nothing
                        } else if let Some(dash_str) = stroke_dasharray.as_deref() {
                            // Dashed: per-segment (correctness over speed)
                            for w in points.windows(2) {
                                canvas.draw_line(
                                    sx!(w[0].0),
                                    sy!(w[0].1),
                                    sx!(w[1].0),
                                    sy!(w[1].1),
                                    rgba,
                                    sw,
                                    Some(dash_str),
                                    clip,
                                );
                            }
                        } else if sw <= 1.5 {
                            // Thin: single Wu row per segment
                            for w in points.windows(2) {
                                canvas.draw_line_wu(
                                    sx!(w[0].0),
                                    sy!(w[0].1),
                                    sx!(w[1].0),
                                    sy!(w[1].1),
                                    rgba,
                                    clip,
                                );
                            }
                        } else {
                            // Thick: per-segment stadium (capsule) fill.
                            // Each segment is filled as the set of all pixels within hw of
                            // that segment. Adjacent stadiums overlap at joins, naturally
                            // producing round joins without any join geometry construction.
                            // This is convex-per-segment so there are no self-intersections,
                            // no below-baseline arc artifacts, and no polygon construction cost.
                            let hw = sw * 0.5;
                            let pts_s: Vec<(f32, f32)> =
                                points.iter().map(|&(x, y)| (sx!(x), sy!(y))).collect();
                            for w in pts_s.windows(2) {
                                canvas.fill_stadium(w[0], w[1], hw, rgba, clip);
                            }
                        }
                    }
                }

                Primitive::Text {
                    x,
                    y,
                    content,
                    size,
                    anchor,
                    rotate,
                    bold,
                    color,
                } => {
                    let rgba = color
                        .as_ref()
                        .and_then(kcolor_to_rgba)
                        .unwrap_or(default_text);
                    // Math routing: typst tier (feature `typst-math`) renders the
                    // whole label to a pixmap and composites it; otherwise the
                    // always-on lookup tier lowers `$...$` to inline Unicode
                    // text drawn through the normal glyph path.
                    #[cfg(feature = "typst-math")]
                    if crate::render::math::contains_math(content) {
                        if let Some(pm) = crate::render::math::render_label_pixmap(
                            content,
                            *size as f64,
                            color.as_ref(),
                            s,
                        ) {
                            if let Some(angle) = rotate {
                                canvas.blit_pixmap_rotated(
                                    &pm,
                                    sx!(*x),
                                    sy!(*y),
                                    *anchor,
                                    *angle as f32,
                                    clip,
                                );
                            } else {
                                // Anchor horizontally by pixmap width; align
                                // baseline to the label's y.
                                let shift = match anchor {
                                    TextAnchor::Start => 0.0,
                                    TextAnchor::Middle => -(pm.width_px as f32) * 0.5,
                                    TextAnchor::End => -(pm.width_px as f32),
                                };
                                let dx = (sx!(*x) + shift).round() as i32;
                                let dy = (sy!(*y) - pm.baseline_offset_px as f32).round() as i32;
                                // Nudge inward if the label would overflow the
                                // top/left clip edge, matching the rotated and
                                // SVG paths (otherwise a wide label near the
                                // edge clips instead of shifting).
                                let dx = dx.max(clip.x0);
                                let dy = dy.max(clip.y0);
                                canvas.blit_pixmap(&pm, dx, dy, clip);
                            }
                            continue;
                        }
                        // Compile failed — fall through to the lookup tier.
                    }

                    // Lookup tier (or plain text); needs_rewrite also catches
                    // escaped `\$`.
                    let lowered;
                    let content: &str = if crate::render::math::needs_rewrite(content) {
                        lowered = crate::render::math::to_unicode(content);
                        &lowered
                    } else {
                        content
                    };
                    let style = if *bold {
                        FontStyle::Bold
                    } else if tick_family.is_some() {
                        FontStyle::Tick
                    } else {
                        FontStyle::Regular
                    };
                    let fonts = font_set(&mut font_sets, scene, &tick_family);
                    let font = raster_font(fonts.resolved(style), style);
                    canvas.draw_text(
                        sx!(*x),
                        sy!(*y),
                        content,
                        *size as f32 * s,
                        rgba,
                        *anchor,
                        rotate.map(|r| r as f32),
                        font,
                        glyph_cache_for(&mut glyph_caches, font),
                        clip,
                    );
                }

                Primitive::RichText {
                    x,
                    y,
                    spans,
                    size,
                    anchor,
                    color,
                } => {
                    let rgba = color
                        .as_ref()
                        .and_then(kcolor_to_rgba)
                        .unwrap_or(default_text);
                    let sz = *size as f32 * s;

                    // Typeset math spans up front (typst tier): the pixmap
                    // width feeds anchor alignment, and the same pixmap is
                    // blitted in the pen loop. A failed compile leaves None
                    // and the span degrades to lookup-tier text below.
                    #[cfg(feature = "typst-math")]
                    let math_frags: Vec<
                        Option<crate::render::math::MathPixmap>,
                    > = spans
                        .iter()
                        .map(|sp| {
                            if sp.math {
                                crate::render::math::render_label_pixmap(
                                    &format!("${}$", sp.text),
                                    *size as f64,
                                    color.as_ref(),
                                    s,
                                )
                            } else {
                                None
                            }
                        })
                        .collect();
                    // Lookup-tier text for math spans whose fragment is
                    // unavailable (compile failure, or no `typst-math` feature —
                    // in which case spans never carry math anyway).
                    let lowered_math = |sp: &crate::render::render::TextSpan| {
                        crate::render::math::to_unicode(&format!("${}$", sp.text))
                    };
                    let fonts = font_set(&mut font_sets, scene, &tick_family);
                    let in_tick_group = tick_family.is_some();
                    let span_font = |sp: &TextSpan| {
                        let style = FontStyle::for_span(sp, in_tick_group);
                        raster_font(fonts.resolved(style), style)
                    };
                    let math_font =
                        raster_font(fonts.resolved(FontStyle::Regular), FontStyle::Regular);

                    // Compute total width for anchor alignment using metrics (no cache needed).
                    // (the index is only read when `typst-math` is compiled in)
                    #[allow(clippy::unused_enumerate_index)]
                    let total_w: f32 = spans
                        .iter()
                        .enumerate()
                        .map(|(_i, sp)| {
                            if sp.math {
                                #[cfg(feature = "typst-math")]
                                if let Some(pm) = &math_frags[_i] {
                                    // Advance minus the fragment's baked-in
                                    // margin (see math::FRAGMENT_MARGIN_EM).
                                    let margin = (crate::render::math::FRAGMENT_MARGIN_EM
                                        * *size as f64)
                                        as f32
                                        * s;
                                    return (pm.width_px as f32 - 2.0 * margin).max(1.0);
                                }
                                return measure_text_direct(&lowered_math(sp), sz, math_font);
                            }
                            measure_text_direct(&sp.text, sz, span_font(sp))
                        })
                        .sum();

                    let start_x = match anchor {
                        TextAnchor::Start => sx!(*x),
                        TextAnchor::Middle => sx!(*x) - total_w * 0.5,
                        TextAnchor::End => sx!(*x) - total_w,
                    };

                    let mut pen_x = start_x;
                    #[allow(clippy::unused_enumerate_index)]
                    for (_i, sp) in spans.iter().enumerate() {
                        if sp.math {
                            #[cfg(feature = "typst-math")]
                            if let Some(pm) = &math_frags[_i] {
                                // Blit at the shared baseline, shifted a
                                // margin early; advance minus both margins so
                                // the fragment spaces like a word.
                                let margin =
                                    (crate::render::math::FRAGMENT_MARGIN_EM * *size as f64) as f32
                                        * s;
                                let dx = (pen_x - margin).round() as i32;
                                let dy = (sy!(*y) - pm.baseline_offset_px as f32).round() as i32;
                                let dx = dx.max(clip.x0);
                                let dy = dy.max(clip.y0);
                                canvas.blit_pixmap(pm, dx, dy, clip);
                                pen_x += (pm.width_px as f32 - 2.0 * margin).max(1.0);
                                continue;
                            }
                            // Fallback: draw the lookup-tier form as text.
                            let lowered = lowered_math(sp);
                            let w = measure_text_direct(&lowered, sz, math_font);
                            canvas.draw_text(
                                pen_x,
                                sy!(*y),
                                &lowered,
                                sz,
                                rgba,
                                TextAnchor::Start,
                                None,
                                math_font,
                                glyph_cache_for(&mut glyph_caches, math_font),
                                clip,
                            );
                            pen_x += w;
                            continue;
                        }
                        // Draw in the span's face; advance the pen by its width.
                        let f = span_font(sp);
                        let w = measure_text_direct(&sp.text, sz, f);
                        canvas.draw_text(
                            pen_x,
                            sy!(*y),
                            &sp.text,
                            sz,
                            rgba,
                            TextAnchor::Start,
                            None,
                            f,
                            glyph_cache_for(&mut glyph_caches, f),
                            clip,
                        );
                        pen_x += w;
                    }
                }
            }
        }

        canvas.encode_png()
    }
}

#[cfg(test)]
mod font_tests {
    use super::*;

    fn span(bold: bool, italic: bool, code: bool) -> TextSpan {
        TextSpan {
            text: "x".into(),
            bold,
            italic,
            code,
            underline: false,
            math: false,
        }
    }

    #[test]
    fn group_font_family_reads_the_escaped_attribute() {
        assert_eq!(
            tick_group_family(Some(r#"font-family="DejaVu Sans Mono""#)).as_deref(),
            Some("DejaVu Sans Mono")
        );
        assert_eq!(
            tick_group_family(Some(r#"font-family="&quot;Fira Code&quot;, monospace""#)).as_deref(),
            Some("\"Fira Code\", monospace")
        );
        assert_eq!(tick_group_family(Some(r#"class="x""#)), None);
        assert_eq!(tick_group_family(None), None);
    }

    #[test]
    fn span_styles_follow_bold_then_code_then_italic() {
        assert_eq!(
            FontStyle::for_span(&span(true, true, false), false),
            FontStyle::BoldItalic
        );
        assert_eq!(
            FontStyle::for_span(&span(true, false, true), false),
            FontStyle::Bold
        );
        assert_eq!(
            FontStyle::for_span(&span(false, true, true), false),
            FontStyle::Mono
        );
        assert_eq!(
            FontStyle::for_span(&span(false, true, false), false),
            FontStyle::Italic
        );
        assert_eq!(
            FontStyle::for_span(&span(false, false, false), true),
            FontStyle::Tick
        );
        assert_eq!(
            FontStyle::for_span(&span(false, false, false), false),
            FontStyle::Regular
        );
    }

    #[test]
    fn builtin_faces_draw_the_dejavu_file_their_metrics_came_from() {
        let fonts = FontSet::default();
        let same = |style| {
            std::ptr::eq(
                raster_font(fonts.resolved(style), style),
                builtin_raster_font(style),
            )
        };
        for style in [
            FontStyle::Regular,
            FontStyle::Bold,
            FontStyle::Italic,
            FontStyle::BoldItalic,
            FontStyle::Mono,
            FontStyle::Tick,
        ] {
            assert!(same(style), "{style:?}");
        }
        assert!(std::ptr::eq(
            builtin_raster_font(FontStyle::BoldItalic),
            shared_font_bold()
        ));
        // A monospace tick family draws its labels in DejaVu Sans Mono.
        let mono_ticks = FontSet::resolve(None, Some("monospace"));
        assert!(std::ptr::eq(
            raster_font(mono_ticks.resolved(FontStyle::Tick), FontStyle::Tick),
            shared_font_mono()
        ));
    }
}
