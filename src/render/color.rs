/// Compact color representation that avoids heap-allocating a `String` per
/// primitive.  The common case in data-heavy plots — hex colors from
/// colormaps, `"none"`, and well-known named colors — is stored inline
/// with zero heap allocation.
#[derive(Debug, Clone)]
pub enum Color {
    /// Packed RGB — no heap allocation.  Covers hex colors (#rrggbb),
    /// `rgb(r,g,b)` from colormaps, and named colors resolved at
    /// construction time.
    Rgb(u8, u8, u8),
    /// Transparent / no-paint.  Equivalent to SVG `fill="none"`.
    None,
    /// Arbitrary CSS color string for anything not covered above.
    Css(Box<str>),
}

impl Color {
    /// Write the SVG representation into `buf`.
    #[inline]
    pub fn write_svg(&self, buf: &mut String) {
        match self {
            Color::Rgb(r, g, b) => {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                let bytes = [
                    b'#',
                    HEX[(*r >> 4) as usize],
                    HEX[(*r & 0xf) as usize],
                    HEX[(*g >> 4) as usize],
                    HEX[(*g & 0xf) as usize],
                    HEX[(*b >> 4) as usize],
                    HEX[(*b & 0xf) as usize],
                ];
                // SAFETY: all bytes are ASCII
                buf.push_str(unsafe { std::str::from_utf8_unchecked(&bytes) });
            }
            Color::None => buf.push_str("none"),
            // `Css` is a catch-all for anything not recognized as hex/rgb()/a
            // named color, so it may hold arbitrary data-derived text (e.g. an
            // unrecognized `--color-by` value). Escape it so it can't break out
            // of the surrounding `fill="..."`/`stroke="..."` attribute.
            Color::Css(s) => buf.push_str(&crate::render::render_utils::escape_attr(s)),
        }
    }

    /// Return the SVG string representation.  Prefer `write_svg` in
    /// loops to avoid per-call allocation.
    pub fn to_svg_string(&self) -> String {
        let mut s = String::with_capacity(7);
        self.write_svg(&mut s);
        s
    }

    /// Resolve the color to `(r, g, b)` bytes when possible (`Color::Rgb`, or
    /// `rgba(r, g, b, a)` stored in `Color::Css`). Returns `None` for
    /// `Color::None` or non-RGB CSS values such as `url(#...)` gradients.
    #[inline]
    pub fn to_rgb(&self) -> Option<(u8, u8, u8)> {
        match self {
            Color::Rgb(r, g, b) => Some((*r, *g, *b)),
            Color::None => None,
            Color::Css(s) => {
                if let Some(hex) = s.strip_prefix('#').filter(|h| h.len() == 4 || h.len() == 8) {
                    let w = hex.len() / 4;
                    let ch = |i: usize| {
                        hex_byte(hex, i * w..(i + 1) * w).map(|v| if w == 1 { v * 17 } else { v })
                    };
                    return Some((ch(0)?, ch(1)?, ch(2)?));
                }
                if let Some(inner) = s.strip_prefix("rgba(").and_then(|t| t.strip_suffix(')')) {
                    let mut parts = inner.split(',');
                    let (r, g, b, _a) =
                        (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
                    if parts.next().is_some() {
                        return None;
                    }
                    if let (Ok(r), Ok(g), Ok(b)) = (
                        r.trim().parse::<f64>(),
                        g.trim().parse::<f64>(),
                        b.trim().parse::<f64>(),
                    ) {
                        if r.is_finite() && g.is_finite() && b.is_finite() {
                            return Some((
                                r.clamp(0.0, 255.0).round() as u8,
                                g.clamp(0.0, 255.0).round() as u8,
                                b.clamp(0.0, 255.0).round() as u8,
                            ));
                        }
                    }
                }
                None
            }
        }
    }

    /// Alpha-composite a foreground sRGB color over an opaque background at
    /// `alpha` (clamped to `0.0..=1.0`).
    #[inline]
    pub fn composite_over(fg: (u8, u8, u8), bg: (u8, u8, u8), alpha: f64) -> (u8, u8, u8) {
        let a = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let inv = 1.0 - a;
        let mix = |f: u8, b: u8| (f as f64 * a + b as f64 * inv).round().clamp(0.0, 255.0) as u8;
        (mix(fg.0, bg.0), mix(fg.1, bg.1), mix(fg.2, bg.2))
    }

    /// WCAG 2.1 relative luminance in `[0.0, 1.0]` for an sRGB triple.
    /// Uses a precomputed 256-entry lookup table to avoid `powf` in hot loops.
    #[inline]
    pub fn relative_luminance((r, g, b): (u8, u8, u8)) -> f64 {
        0.2126 * SRGB_TO_LINEAR[r as usize]
            + 0.7152 * SRGB_TO_LINEAR[g as usize]
            + 0.0722 * SRGB_TO_LINEAR[b as usize]
    }

    /// WCAG 2.1 contrast ratio in `[1.0, 21.0]` between two relative luminances.
    #[inline]
    pub fn contrast_ratio(l1: f64, l2: f64) -> f64 {
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// Choose `#000000` or `#ffffff` for maximum WCAG 2.1 contrast against
    /// `bg_rgb` (guarantees at least `4.58:1` on every RGB color).
    #[inline]
    pub fn contrasting_text_color(bg_rgb: (u8, u8, u8)) -> Color {
        // Exact crossover where contrast(L, 0.0) == contrast(L, 1.0):
        // (L + 0.05) / 0.05 == 1.05 / (L + 0.05) => L = sqrt(0.0525) - 0.05.
        const WCAG_CROSSOVER: f64 = 0.179_128_784_747_792_04;
        if Self::relative_luminance(bg_rgb) >= WCAG_CROSSOVER {
            Color::Rgb(0, 0, 0)
        } else {
            Color::Rgb(255, 255, 255)
        }
    }
}

/// Precomputed WCAG 2.1 sRGB-to-linear transfer values for `0..=255`,
/// initialized once on first use to avoid `powf` calls in hot render loops.
static SRGB_TO_LINEAR: std::sync::LazyLock<[f64; 256]> = std::sync::LazyLock::new(|| {
    std::array::from_fn(|i| {
        let s = i as f64 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    })
});

// ── From impls ──────────────────────────────────────────────────────────────
// These let all existing `.into()` call sites work transparently.

impl From<&str> for Color {
    #[inline]
    fn from(s: &str) -> Self {
        parse_color_str(s)
    }
}

impl From<String> for Color {
    #[inline]
    fn from(s: String) -> Self {
        parse_color_str(&s)
    }
}

impl From<&String> for Color {
    #[inline]
    fn from(s: &String) -> Self {
        parse_color_str(s.as_str())
    }
}

/// Parse `s[range]` as a hex byte. `None` when the range is out of bounds,
/// splits a multi-byte character, or isn't hex. Colour strings come from data
/// files, so slicing them with `&s[range]` could panic.
pub(crate) fn hex_byte(s: &str, range: std::ops::Range<usize>) -> Option<u8> {
    s.get(range).and_then(|h| u8::from_str_radix(h, 16).ok())
}

fn parse_color_str(s: &str) -> Color {
    if s.is_empty() || s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("transparent") {
        return Color::None;
    }

    // #RRGGBB
    if s.len() == 7 && s.as_bytes()[0] == b'#' {
        if let (Some(r), Some(g), Some(b)) =
            (hex_byte(s, 1..3), hex_byte(s, 3..5), hex_byte(s, 5..7))
        {
            return Color::Rgb(r, g, b);
        }
    }

    // #RGB shorthand
    if s.len() == 4 && s.as_bytes()[0] == b'#' {
        if let (Some(r), Some(g), Some(b)) =
            (hex_byte(s, 1..2), hex_byte(s, 2..3), hex_byte(s, 3..4))
        {
            return Color::Rgb(r * 17, g * 17, b * 17);
        }
    }

    // rgb(r, g, b)
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|t| t.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 3 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                parts[0].trim().parse::<f64>(),
                parts[1].trim().parse::<f64>(),
                parts[2].trim().parse::<f64>(),
            ) {
                return Color::Rgb(r.round() as u8, g.round() as u8, b.round() as u8);
            }
        }
    }

    // Common named CSS colors → inline Rgb
    match s.to_ascii_lowercase().as_str() {
        "black" => Color::Rgb(0, 0, 0),
        "white" => Color::Rgb(255, 255, 255),
        "red" => Color::Rgb(255, 0, 0),
        "green" => Color::Rgb(0, 128, 0),
        "blue" => Color::Rgb(0, 0, 255),
        "steelblue" => Color::Rgb(70, 130, 180),
        "gray" | "grey" => Color::Rgb(128, 128, 128),
        "lightgray" | "lightgrey" => Color::Rgb(211, 211, 211),
        "darkgray" | "darkgrey" => Color::Rgb(169, 169, 169),
        "orange" => Color::Rgb(255, 165, 0),
        "yellow" => Color::Rgb(255, 255, 0),
        "purple" => Color::Rgb(128, 0, 128),
        "pink" => Color::Rgb(255, 192, 203),
        "brown" => Color::Rgb(165, 42, 42),
        "cyan" => Color::Rgb(0, 255, 255),
        "magenta" => Color::Rgb(255, 0, 255),
        "coral" => Color::Rgb(255, 127, 80),
        "salmon" => Color::Rgb(250, 128, 114),
        "navy" => Color::Rgb(0, 0, 128),
        "teal" => Color::Rgb(0, 128, 128),
        "olive" => Color::Rgb(128, 128, 0),
        "maroon" => Color::Rgb(128, 0, 0),
        "gold" => Color::Rgb(255, 215, 0),
        "tomato" => Color::Rgb(255, 99, 71),
        "crimson" => Color::Rgb(220, 20, 60),
        "dodgerblue" => Color::Rgb(30, 144, 255),
        "limegreen" => Color::Rgb(50, 205, 50),
        "orangered" => Color::Rgb(255, 69, 0),
        "darkred" => Color::Rgb(139, 0, 0),
        "darkblue" => Color::Rgb(0, 0, 139),
        "darkgreen" => Color::Rgb(0, 100, 0),
        "firebrick" => Color::Rgb(178, 34, 34),
        "royalblue" => Color::Rgb(65, 105, 225),
        "indianred" => Color::Rgb(205, 92, 92),
        "forestgreen" => Color::Rgb(34, 139, 34),
        "sienna" => Color::Rgb(160, 82, 45),
        "chocolate" => Color::Rgb(210, 105, 30),
        "peru" => Color::Rgb(205, 133, 63),
        "violet" => Color::Rgb(238, 130, 238),
        "turquoise" => Color::Rgb(64, 224, 208),
        "cornflowerblue" => Color::Rgb(100, 149, 237),
        "darkorange" => Color::Rgb(255, 140, 0),
        "deeppink" => Color::Rgb(255, 20, 147),
        "hotpink" => Color::Rgb(255, 105, 180),
        "silver" => Color::Rgb(192, 192, 192),
        "seagreen" => Color::Rgb(46, 139, 87),
        "mediumseagreen" => Color::Rgb(60, 179, 113),
        "goldenrod" => Color::Rgb(218, 165, 32),
        "darkgoldenrod" => Color::Rgb(184, 134, 11),
        "mediumpurple" => Color::Rgb(147, 112, 219),
        "orchid" => Color::Rgb(218, 112, 214),
        "mediumorchid" => Color::Rgb(186, 85, 211),
        "lightslategray" | "lightslategrey" => Color::Rgb(119, 136, 153),
        "slategray" | "slategrey" => Color::Rgb(112, 128, 144),
        "darkslategray" | "darkslategrey" => Color::Rgb(47, 79, 79),
        "cadetblue" => Color::Rgb(95, 158, 160),
        "mediumturquoise" => Color::Rgb(72, 209, 204),
        "lightseagreen" => Color::Rgb(32, 178, 170),
        "slateblue" => Color::Rgb(106, 90, 205),
        "mediumslateblue" => Color::Rgb(123, 104, 238),
        "darkviolet" => Color::Rgb(148, 0, 211),
        "blueviolet" => Color::Rgb(138, 43, 226),
        "indigo" => Color::Rgb(75, 0, 130),
        "tan" => Color::Rgb(210, 180, 140),
        "khaki" => Color::Rgb(240, 230, 140),
        "darkkhaki" => Color::Rgb(189, 183, 107),
        "saddlebrown" => Color::Rgb(139, 69, 19),
        "rosybrown" => Color::Rgb(188, 143, 143),
        "lightcoral" => Color::Rgb(240, 128, 128),
        "lightsalmon" => Color::Rgb(255, 160, 122),
        "darksalmon" => Color::Rgb(233, 150, 122),
        "lightyellow" => Color::Rgb(255, 255, 224),
        "lemonchiffon" => Color::Rgb(255, 250, 205),
        "lightblue" => Color::Rgb(173, 216, 230),
        "skyblue" => Color::Rgb(135, 206, 235),
        "lightskyblue" => Color::Rgb(135, 206, 250),
        "powderblue" => Color::Rgb(176, 224, 230),
        "palevioletred" => Color::Rgb(219, 112, 147),
        "mediumvioletred" => Color::Rgb(199, 21, 133),
        "plum" => Color::Rgb(221, 160, 221),
        "thistle" => Color::Rgb(216, 191, 216),
        "lavender" => Color::Rgb(230, 230, 250),
        "mistyrose" => Color::Rgb(255, 228, 225),
        "honeydew" => Color::Rgb(240, 255, 240),
        "mintcream" => Color::Rgb(245, 255, 250),
        "aliceblue" => Color::Rgb(240, 248, 255),
        "ghostwhite" => Color::Rgb(248, 248, 255),
        "whitesmoke" => Color::Rgb(245, 245, 245),
        "snow" => Color::Rgb(255, 250, 250),
        "beige" => Color::Rgb(245, 245, 220),
        "bisque" => Color::Rgb(255, 228, 196),
        "moccasin" => Color::Rgb(255, 228, 181),
        "wheat" => Color::Rgb(245, 222, 179),
        "burlywood" => Color::Rgb(222, 184, 135),
        "antiquewhite" => Color::Rgb(250, 235, 215),
        "papayawhip" => Color::Rgb(255, 239, 213),
        "blanchedalmond" => Color::Rgb(255, 235, 205),
        "navajowhite" => Color::Rgb(255, 222, 173),
        "peachpuff" => Color::Rgb(255, 218, 185),
        "lime" => Color::Rgb(0, 255, 0),
        "aqua" => Color::Rgb(0, 255, 255),
        "fuchsia" => Color::Rgb(255, 0, 255),
        "darkturquoise" => Color::Rgb(0, 206, 209),
        "dimgray" | "dimgrey" => Color::Rgb(105, 105, 105),
        "gainsboro" => Color::Rgb(220, 220, 220),
        "ivory" => Color::Rgb(255, 255, 240),
        "linen" => Color::Rgb(250, 240, 230),
        "oldlace" => Color::Rgb(253, 245, 230),
        "seashell" => Color::Rgb(255, 245, 238),
        "cornsilk" => Color::Rgb(255, 248, 220),
        "floralwhite" => Color::Rgb(255, 250, 240),
        "lavenderblush" => Color::Rgb(255, 240, 245),
        "lightcyan" => Color::Rgb(224, 255, 255),
        "lightgoldenrodyellow" => Color::Rgb(250, 250, 210),
        "lightgreen" => Color::Rgb(144, 238, 144),
        "lightpink" => Color::Rgb(255, 182, 193),
        "palegoldenrod" => Color::Rgb(238, 232, 170),
        "palegreen" => Color::Rgb(152, 251, 152),
        "paleturquoise" => Color::Rgb(175, 238, 238),
        "springgreen" => Color::Rgb(0, 255, 127),
        "yellowgreen" => Color::Rgb(154, 205, 50),
        "aquamarine" => Color::Rgb(127, 255, 212),
        "chartreuse" => Color::Rgb(127, 255, 0),
        "darkcyan" => Color::Rgb(0, 139, 139),
        "darkmagenta" => Color::Rgb(139, 0, 139),
        "darkolivegreen" => Color::Rgb(85, 107, 47),
        "darkorchid" => Color::Rgb(153, 50, 204),
        "darkseagreen" => Color::Rgb(143, 188, 143),
        "darkslateblue" => Color::Rgb(72, 61, 139),
        "deepskyblue" => Color::Rgb(0, 191, 255),
        "greenyellow" => Color::Rgb(173, 255, 47),
        "lawngreen" => Color::Rgb(124, 252, 0),
        "lightsteelblue" => Color::Rgb(176, 196, 222),
        "mediumaquamarine" => Color::Rgb(102, 205, 170),
        "mediumblue" => Color::Rgb(0, 0, 205),
        "mediumspringgreen" => Color::Rgb(0, 250, 154),
        "midnightblue" => Color::Rgb(25, 25, 112),
        "rebeccapurple" => Color::Rgb(102, 51, 153),
        "sandybrown" => Color::Rgb(244, 164, 96),
        _ => Color::Css(s.into()),
    }
}

/// Equality is by visual equivalence: two Colors that produce the same SVG
/// attribute value are equal.  This is only used for deduplication, not for
/// the hot path.
impl PartialEq for Color {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => r1 == r2 && g1 == g2 && b1 == b2,
            (Color::None, Color::None) => true,
            (Color::Css(a), Color::Css(b)) => a == b,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrasting_text_color_picks_wcag_maximum() {
        // Dark Viridis purple -> white
        assert_eq!(
            Color::contrasting_text_color((68, 1, 84)),
            Color::Rgb(255, 255, 255)
        );
        // Bright Viridis yellow -> black
        assert_eq!(
            Color::contrasting_text_color((253, 231, 37)),
            Color::Rgb(0, 0, 0)
        );
        // Light grey parent tile (#e0e0e0) -> black
        assert_eq!(
            Color::contrasting_text_color((224, 224, 224)),
            Color::Rgb(0, 0, 0)
        );
        // Navy -> white
        assert_eq!(
            Color::contrasting_text_color((0, 0, 128)),
            Color::Rgb(255, 255, 255)
        );
        // Every RGB gray level achieves >= 4.5:1 (WCAG AA)
        for v in 0..=255u8 {
            let fg = Color::contrasting_text_color((v, v, v)).to_rgb().unwrap();
            let ratio = Color::contrast_ratio(
                Color::relative_luminance((v, v, v)),
                Color::relative_luminance(fg),
            );
            assert!(ratio >= 4.5, "gray {v} achieved contrast {ratio:.2} < 4.5");
        }
    }

    #[test]
    fn composite_over_blends_semi_transparent_fills() {
        // 25% black over white -> light grey (191, 191, 191) -> black text
        let eff = Color::composite_over((0, 0, 0), (255, 255, 255), 0.25);
        assert_eq!(eff, (191, 191, 191));
        assert_eq!(Color::contrasting_text_color(eff), Color::Rgb(0, 0, 0));
        // 25% white over dark theme #1e1e1e -> dark grey -> white text
        let eff_dark = Color::composite_over((255, 255, 255), (30, 30, 30), 0.25);
        assert_eq!(
            Color::contrasting_text_color(eff_dark),
            Color::Rgb(255, 255, 255)
        );
    }

    #[test]
    fn to_rgb_resolves_named_hex_and_rgba() {
        assert_eq!(Color::from("lime").to_rgb(), Some((0, 255, 0)));
        assert_eq!(Color::from("#e0e0e0").to_rgb(), Some((224, 224, 224)));
        assert_eq!(
            Color::from("rgba(10, 20, 30, 0.5)").to_rgb(),
            Some((10, 20, 30))
        );
        assert_eq!(Color::from("#44015480").to_rgb(), Some((68, 1, 84)));
        assert_eq!(Color::from("#4f08").to_rgb(), Some((68, 255, 0)));
        assert_eq!(Color::from("#zz015480").to_rgb(), None);
        assert_eq!(Color::from("url(#grad)").to_rgb(), None);
        assert_eq!(Color::None.to_rgb(), None);
    }
}
