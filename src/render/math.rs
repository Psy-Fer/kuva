//! Math notation for `$...$` regions in labels.
//!
//! [`to_unicode`] rewrites a label's `$...$` regions (LaTeX-ish syntax) to
//! inline Unicode text: Greek letters (`\sigma`→σ), operators (`\leq`→≤),
//! super/subscripts (`x^2`→x², all-or-nothing with a clean `x^(2q)` fallback),
//! `\frac{a}{b}`→`a/b`, `\sqrt{x}`→`√x`. It never emits a stray `\` or `$`.
//!
//! This is a pure lookup/flattening pass — always compiled, zero dependencies,
//! deliberately **inline only** (no stacked fractions or other 2-D layout, so
//! it works everywhere a plain string does, including the terminal backend's
//! character grid and markdown body text). Literal dollars are written `\$`.
//!
//! # Typst tier (feature `typst-math`)
//!
//! With the `math` feature, backends upgrade `$...$` labels to real 2-D
//! typography: the **whole label** (text + math) is compiled with the Typst
//! typesetter into an SVG fragment ([`render_label_svg`]) or pixmap
//! ([`render_label_pixmap`]) that the SVG/PNG/PDF backends embed — math
//! italic, stacked fractions, radicals with vinculum, large operators. The
//! terminal backend always stays on the lookup tier (character grid).
//!
//! Typst math is **not** LaTeX: a multi-letter run like `mc` is one
//! identifier (`E = mc^2` fails — write `E = m c^2`). On a typst-tier compile
//! failure the backend falls back to the lookup tier and warns once per
//! distinct label.

use std::ops::Range;
#[cfg(feature = "typst-math")]
use std::sync::{Mutex, OnceLock};

// ─────────────────────────── detection ─────────────────────────────────────

/// One segment of a label string: literal text or a math region (the body of
/// a `$...$`, without the dollar signs).
pub(crate) enum Segment<'a> {
    Text(&'a str),
    Math(&'a str),
}

/// Does the label need rewriting before display? True when it contains a
/// `$...$` math region or an escaped `\$` (which must render as a literal
/// `$`). Backends gate on this to skip the rewrite cost for plain labels.
pub fn needs_rewrite(s: &str) -> bool {
    contains_math(s) || s.contains("\\$")
}

/// Cheap pre-check: does the string contain at least one `$...$` region?
/// Requires two unescaped `$`. Avoids the segment-split cost for plain labels.
pub(crate) fn contains_math(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut count = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1] == b'$' {
            i += 2;
            continue;
        }
        if bytes[i] == b'$' {
            count += 1;
            if count >= 2 {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Split a label on `$...$` regions, honoring `\$` as a literal dollar.
/// An unclosed `$` makes the remainder a literal text segment.
pub(crate) fn split_segments(s: &str) -> Vec<Segment<'_>> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1] == b'$' {
            i += 2;
            continue;
        }
        if bytes[i] == b'$' {
            if cursor < i {
                out.push(Segment::Text(&s[cursor..i]));
            }
            let math_start = i + 1;
            let mut j = math_start;
            while j < bytes.len() {
                if bytes[j] == b'\\' && j + 1 < bytes.len() {
                    j += 2;
                    continue;
                }
                if bytes[j] == b'$' {
                    break;
                }
                j += 1;
            }
            if j < bytes.len() {
                out.push(Segment::Math(&s[math_start..j]));
                i = j + 1;
                cursor = i;
            } else {
                out.push(Segment::Text(&s[i..]));
                cursor = bytes.len();
                break;
            }
        } else {
            i += 1;
        }
    }
    if cursor < bytes.len() {
        out.push(Segment::Text(&s[cursor..]));
    }
    out
}

/// Map a LaTeX-style command name (no leading `\`) to a single Unicode symbol.
/// For multi-character operator names (`\log`, `\sin`, …) see [`command_to_str`].
pub(crate) fn command_to_unicode(name: &str) -> Option<char> {
    Some(match name {
        // Greek lowercase
        "alpha" => 'α',
        "beta" => 'β',
        "gamma" => 'γ',
        "delta" => 'δ',
        "epsilon" | "varepsilon" => 'ε',
        "zeta" => 'ζ',
        "eta" => 'η',
        "theta" => 'θ',
        "iota" => 'ι',
        "kappa" => 'κ',
        "lambda" => 'λ',
        "mu" => 'μ',
        "nu" => 'ν',
        "xi" => 'ξ',
        "pi" => 'π',
        "rho" => 'ρ',
        "sigma" => 'σ',
        "tau" => 'τ',
        "upsilon" => 'υ',
        "phi" | "varphi" => 'φ',
        "chi" => 'χ',
        "psi" => 'ψ',
        "omega" => 'ω',
        // Greek uppercase
        "Gamma" => 'Γ',
        "Delta" => 'Δ',
        "Theta" => 'Θ',
        "Lambda" => 'Λ',
        "Xi" => 'Ξ',
        "Pi" => 'Π',
        "Sigma" => 'Σ',
        "Phi" => 'Φ',
        "Psi" => 'Ψ',
        "Omega" => 'Ω',
        // Operators / relations
        "cdot" => '·',
        "circ" => '∘',
        "times" => '×',
        "div" => '÷',
        "pm" => '±',
        "mp" => '∓',
        "leq" | "le" => '≤',
        "geq" | "ge" => '≥',
        "neq" | "ne" => '≠',
        "approx" => '≈',
        "equiv" => '≡',
        "sim" => '∼',
        "propto" => '∝',
        "ll" => '≪',
        "gg" => '≫',
        // Symbols
        "infty" => '∞',
        "partial" => '∂',
        "nabla" => '∇',
        "degree" => '°',
        "angle" => '∠',
        "forall" => '∀',
        "exists" => '∃',
        "in" => '∈',
        "notin" => '∉',
        "subset" => '⊂',
        "cup" => '∪',
        "cap" => '∩',
        "ldots" => '…',
        "cdots" => '⋯',
        // Large operators
        "sum" => '∑',
        "prod" => '∏',
        "int" => '∫',
        // Arrows
        "to" | "rightarrow" => '→',
        "leftarrow" => '←',
        "Rightarrow" => '⇒',
        "Leftarrow" => '⇐',
        "leftrightarrow" => '↔',
        _ => return None,
    })
}

/// Map a LaTeX-style operator name to its plain-text form.
/// These are the standard LaTeX "operator names" that render as upright roman
/// text. Returning a `&str` lets us handle multi-character names (`log`, `sin`)
/// without needing a separate Unicode character.
pub(crate) fn command_to_str(name: &str) -> Option<&'static str> {
    Some(match name {
        // Trigonometric
        "sin" => "sin",
        "cos" => "cos",
        "tan" => "tan",
        "cot" => "cot",
        "sec" => "sec",
        "csc" => "csc",
        "arcsin" => "arcsin",
        "arccos" => "arccos",
        "arctan" => "arctan",
        // Exponential / logarithm
        "exp" => "exp",
        "log" => "log",
        "ln" => "ln",
        "lg" => "lg",
        // Limits / extrema
        "lim" => "lim",
        "limsup" => "lim sup",
        "liminf" => "lim inf",
        "min" => "min",
        "max" => "max",
        "sup" => "sup",
        "inf" => "inf",
        // Algebra / analysis
        "arg" => "arg",
        "det" => "det",
        "dim" => "dim",
        "ker" => "ker",
        "gcd" => "gcd",
        "lcm" => "lcm",
        "Pr" => "Pr",
        "hom" => "hom",
        "deg" => "deg",
        _ => return None,
    })
}

// ─────────────────────────── unicode lowering ──────────────────────────────

/// Rewrite a label's `$...$` math regions to inline Unicode text, leaving
/// surrounding text untouched. The result is plain text every backend can
/// render directly. See the module docs for the supported set.
///
/// Guarantees: the output never contains a `\` introduced by a math command
/// or a `$` math delimiter.
pub fn to_unicode(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    for seg in split_segments(label) {
        match seg {
            // `\$` in text renders as a literal `$` — drop the escape.
            Segment::Text(t) => out.push_str(&t.replace("\\$", "$")),
            Segment::Math(body) => clean_math(body, &mut out),
        }
    }
    out
}

/// Lower a single `$...$` body to inline Unicode, appending to `out`.
fn clean_math(body: &str, out: &mut String) {
    let src = MathSrc::new(body);
    clean_math_range(&src, 0..body.len(), 0, out);
}

/// Lower `range` of a math body. `depth` counts the groups, fractions and
/// roots around it; at [`MAX_MATH_DEPTH`] the structure is no longer lowered
/// (see there).
fn clean_math_range(src: &MathSrc, range: Range<usize>, depth: usize, out: &mut String) {
    let body = &src.s[..range.end];
    let end = range.end;
    let bytes = body.as_bytes();
    let nest = depth < MAX_MATH_DEPTH;
    let lower = |r: Range<usize>| {
        let mut s = String::new();
        clean_math_range(src, r, depth + 1, &mut s);
        s
    };
    let mut i = range.start;
    while i < end {
        let c = bytes[i] as char;
        if c == '\\' {
            let (name, next) = read_command(body, i + 1);
            match name {
                "frac" if nest => {
                    if let Some((n, d, after)) = src.two_groups(next, end) {
                        wrap_inline(&lower(n), out);
                        out.push('/');
                        wrap_inline(&lower(d), out);
                        i = after;
                        continue;
                    }
                }
                "sqrt" if nest => {
                    let (index, after_idx) = src.bracket(next, end);
                    if let Some((arg, after)) = src.group(after_idx, end) {
                        if let Some(idx) = index {
                            // Index as superscript before the radical, if it
                            // maps cleanly; else fall back to inline form.
                            // Clean it first so a command index (`\sqrt[\alpha]`)
                            // can't leak a backslash through the fallback.
                            let cleaned = lower(idx);
                            if let Some(sup) = all_super(&cleaned) {
                                out.push_str(&sup);
                            } else {
                                out.push_str(&cleaned);
                            }
                        }
                        out.push('√');
                        wrap_inline(&lower(arg), out);
                        i = after;
                        continue;
                    }
                }
                _ => {
                    if let Some(u) = command_to_unicode(name) {
                        out.push(u);
                        i = next;
                        continue;
                    }
                    if let Some(s) = command_to_str(name) {
                        out.push_str(s);
                        i = next;
                        continue;
                    }
                    // Unknown command (or `\frac`/`\sqrt` past the depth
                    // limit): drop it. Its `{arg}` is emitted by the brace
                    // rules below as cleaned content.
                    if !name.is_empty() {
                        i = next;
                        continue;
                    }
                }
            }
            // Stray backslash (e.g. before a non-letter) — drop it.
            i += 1;
            continue;
        }
        if nest && (c == '^' || c == '_') {
            if let Some((grp, after)) = src.script(i + 1, end) {
                // Recurse so structure inside the group lowers correctly:
                // `x^{\frac{1}{2}}` must become `x^(1/2)` via the fallback,
                // not a silently corrupted x¹².
                let sub = lower(grp);
                let mapped = if c == '^' {
                    all_super(&sub)
                } else {
                    all_sub(&sub)
                };
                match mapped {
                    Some(uni) => out.push_str(&uni),
                    None => {
                        // All-or-nothing: keep a clean caret/underscore form.
                        out.push(c);
                        out.push('(');
                        out.push_str(&sub);
                        out.push(')');
                    }
                }
                i = after;
                continue;
            }
        }
        if c == '{' || c == '}' {
            // Stray grouping braces — strip.
            i += 1;
            continue;
        }
        // Copy the whole character: `c` is only its first byte.
        let ch = body[i..].chars().next().unwrap_or(c);
        out.push(ch);
        i += ch.len_utf8();
    }
}

/// Append `s`, wrapping in parens when it's more than one grapheme so inline
/// fractions/radicals stay unambiguous (`1/2` but `(a+b)/c`, `√(x+y)`).
fn wrap_inline(s: &str, out: &mut String) {
    if s.chars().count() <= 1 {
        out.push_str(s);
    } else {
        out.push('(');
        out.push_str(s);
        out.push(')');
    }
}

/// Map every char of `s` to its Unicode superscript, or `None` if any lacks
/// one (all-or-nothing).
fn all_super(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        out.push(super_char(c)?);
    }
    Some(out)
}

fn all_sub(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        out.push(sub_char(c)?);
    }
    Some(out)
}

fn super_char(c: char) -> Option<char> {
    Some(match c {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '-' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'a' => 'ᵃ',
        'b' => 'ᵇ',
        'c' => 'ᶜ',
        'd' => 'ᵈ',
        'e' => 'ᵉ',
        'f' => 'ᶠ',
        'g' => 'ᵍ',
        'h' => 'ʰ',
        'i' => 'ⁱ',
        'j' => 'ʲ',
        'k' => 'ᵏ',
        'l' => 'ˡ',
        'm' => 'ᵐ',
        'n' => 'ⁿ',
        'o' => 'ᵒ',
        'p' => 'ᵖ',
        'r' => 'ʳ',
        's' => 'ˢ',
        't' => 'ᵗ',
        'u' => 'ᵘ',
        'v' => 'ᵛ',
        'w' => 'ʷ',
        'x' => 'ˣ',
        'y' => 'ʸ',
        'z' => 'ᶻ',
        _ => return None,
    })
}

fn sub_char(c: char) -> Option<char> {
    Some(match c {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '-' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'h' => 'ₕ',
        'i' => 'ᵢ',
        'j' => 'ⱼ',
        'k' => 'ₖ',
        'l' => 'ₗ',
        'm' => 'ₘ',
        'n' => 'ₙ',
        'o' => 'ₒ',
        'p' => 'ₚ',
        'r' => 'ᵣ',
        's' => 'ₛ',
        't' => 'ₜ',
        'u' => 'ᵤ',
        'v' => 'ᵥ',
        'x' => 'ₓ',
        _ => return None,
    })
}

// ── small parsing helpers ──

/// Deepest nesting of `^`/`_` groups, `\frac` and `\sqrt` that is lowered as
/// structure. Each level is one recursive call, so without a limit a label
/// with thousands of nested groups overflows the stack. Past the limit the
/// commands are dropped and the braces handled as plain text, so
/// `\frac{a}{b}` becomes `ab`. Real labels nest a few levels at most.
const MAX_MATH_DEPTH: usize = 32;

/// A math body with its brackets matched in one pass, so finding the end of a
/// group is a lookup. Scanning for it each time costs time quadratic in the
/// body length when the closers are missing (`{{{{...`).
struct MathSrc<'a> {
    s: &'a str,
    /// At a `{`, the index of its matching `}`; at a `[`, the index of the
    /// next `]`. `usize::MAX` elsewhere or when there is none.
    close: Vec<usize>,
}

impl<'a> MathSrc<'a> {
    fn new(s: &'a str) -> Self {
        let b = s.as_bytes();
        let mut close = vec![usize::MAX; b.len()];
        let mut open = Vec::new();
        for (i, &c) in b.iter().enumerate() {
            match c {
                b'{' => open.push(i),
                b'}' => {
                    if let Some(o) = open.pop() {
                        close[o] = i;
                    }
                }
                _ => {}
            }
        }
        let mut next_rbracket = usize::MAX;
        for i in (0..b.len()).rev() {
            match b[i] {
                b']' => next_rbracket = i,
                b'[' => close[i] = next_rbracket,
                _ => {}
            }
        }
        MathSrc { s, close }
    }

    /// If `pos` is at a `{` closed before `end`, the range inside the group
    /// and the index past its `}`.
    fn group(&self, pos: usize, end: usize) -> Option<(Range<usize>, usize)> {
        if pos >= end || self.s.as_bytes()[pos] != b'{' {
            return None;
        }
        let c = self.close[pos];
        (c < end).then(|| (pos + 1..c, c + 1))
    }

    /// Two consecutive `{..}{..}` groups.
    fn two_groups(&self, pos: usize, end: usize) -> Option<(Range<usize>, Range<usize>, usize)> {
        let (a, after_a) = self.group(pos, end)?;
        let (b, after_b) = self.group(after_a, end)?;
        Some((a, b, after_b))
    }

    /// If `pos` is at a `[` closed before `end`, (inner range, index past `]`);
    /// otherwise (None, `pos`).
    fn bracket(&self, pos: usize, end: usize) -> (Option<Range<usize>>, usize) {
        if pos < end && self.s.as_bytes()[pos] == b'[' {
            let c = self.close[pos];
            if c < end {
                return (Some(pos + 1..c), c + 1);
            }
        }
        (None, pos)
    }

    /// A `^`/`_` operand: a `{group}`, a braceless `\command`, or a single
    /// following char.
    fn script(&self, pos: usize, end: usize) -> Option<(Range<usize>, usize)> {
        let bytes = self.s.as_bytes();
        if pos >= end {
            return None;
        }
        if bytes[pos] == b'{' {
            return self.group(pos, end);
        }
        // Braceless command operand, e.g. `x^\alpha`: grab the whole `\name` so
        // it isn't truncated to a lone `\` (which would leave `alpha` as text).
        if bytes[pos] == b'\\' {
            let (name, after) = read_command(&self.s[..end], pos + 1);
            if !name.is_empty() {
                return Some((pos..after, after));
            }
        }
        // Single char (one UTF-8 scalar).
        let ch_len = self.s[pos..end].chars().next()?.len_utf8();
        Some((pos..pos + ch_len, pos + ch_len))
    }
}

/// Read an alphabetic command name starting at `start`; returns (name, index
/// just past it). Empty name if `start` isn't a letter.
fn read_command(s: &str, start: usize) -> (&str, usize) {
    let bytes = s.as_bytes();
    let mut end = start;
    while end < bytes.len() && (bytes[end] as char).is_ascii_alphabetic() {
        end += 1;
    }
    (&s[start..end], end)
}

#[cfg(feature = "typst-math")]
mod typst_tier {
    use super::*;
    use crate::render::color::Color;
    use typst::diag::{FileError, FileResult, Warned};
    use typst::foundations::{Bytes, Datetime};
    use typst::syntax::{FileId, Source};
    use typst::text::{Font, FontBook};
    use typst::utils::LazyHash;
    use typst::{Library, LibraryExt, World};
    use typst_library::layout::{Frame, FrameItem, PagedDocument};

    /// Find the topmost baseline in the fragment's frame tree, in pt.
    ///
    /// `page.frame.baseline()` on a page frame defaults to the frame *height*
    /// (its `size.y`) because pages don't set an explicit baseline — using it
    /// as-is places the fragment's bottom at the surrounding text baseline,
    /// making the math sit above the line. The paragraph-line frame nested
    /// inside the page carries the real baseline (`has_baseline() == true`);
    /// we walk to it and add up the y offsets on the way.
    fn first_baseline_pt(frame: &Frame) -> Option<f64> {
        fn walk(frame: &Frame, y_off: f64, best: &mut Option<f64>) {
            if frame.has_baseline() {
                let cand = y_off + frame.baseline().to_pt();
                *best = Some(best.map_or(cand, |b: f64| b.min(cand)));
            }
            for (pos, item) in frame.items() {
                if let FrameItem::Group(g) = item {
                    walk(&g.frame, y_off + pos.y.to_pt(), best);
                }
            }
        }
        let mut best = None;
        walk(frame, 0.0, &mut best);
        best
    }

    /// A whole label rendered to an SVG fragment for embedding.
    #[derive(Debug, Clone)]
    pub struct MathSvg {
        /// Inner SVG markup (between the outer `<svg>…</svg>`), with
        /// `xlink:href` rewritten to `href`.
        pub inner_svg: String,
        pub width_pt: f64,
        pub height_pt: f64,
        /// Top-of-bbox → baseline, in pt, for vertical alignment.
        pub baseline_offset_pt: f64,
    }

    /// A whole label rendered to an RGBA pixmap for the raster backend.
    #[derive(Debug, Clone)]
    pub struct MathPixmap {
        pub rgba: Vec<u8>,
        pub width_px: u32,
        pub height_px: u32,
        pub baseline_offset_px: f64,
    }

    /// Most entries each math cache keeps. Past this, or past its byte
    /// budget, the oldest entries are dropped.
    pub const MAX_MATH_CACHE_ENTRIES: usize = 4096;
    /// Bytes of SVG markup and keys the SVG math cache keeps.
    pub const MAX_MATH_SVG_CACHE_BYTES: usize = 16 << 20;
    /// Bytes of RGBA pixels and keys the PNG math cache keeps. One label's
    /// image can be up to 64 MiB ([`MAX_MATH_PIXMAP_PIXELS`]), so a single
    /// large label can fill it.
    pub const MAX_MATH_PIXMAP_CACHE_BYTES: usize = 64 << 20;
    /// Distinct refused or failing labels remembered so each warns once.
    /// When the set is full it is emptied, and those labels can warn again.
    pub const MAX_WARNED_LABELS: usize = 4096;

    /// A memo with a cap on entries and on bytes. When either is passed the
    /// oldest entries are dropped first, in insertion order. An entry larger
    /// than the whole byte budget is not stored.
    struct Memo<K, V> {
        map: std::collections::HashMap<K, (V, usize)>,
        order: std::collections::VecDeque<K>,
        bytes: usize,
        max_entries: usize,
        max_bytes: usize,
    }

    impl<K: std::hash::Hash + Eq + Clone, V: Clone> Memo<K, V> {
        fn new(max_entries: usize, max_bytes: usize) -> Self {
            Memo {
                map: std::collections::HashMap::new(),
                order: std::collections::VecDeque::new(),
                bytes: 0,
                max_entries,
                max_bytes,
            }
        }

        fn get(&self, key: &K) -> Option<V> {
            self.map.get(key).map(|(v, _)| v.clone())
        }

        fn insert(&mut self, key: K, value: V, bytes: usize) {
            if bytes > self.max_bytes || self.map.contains_key(&key) {
                return;
            }
            while self.map.len() >= self.max_entries || self.bytes + bytes > self.max_bytes {
                let Some(old) = self.order.pop_front() else {
                    break;
                };
                if let Some((_, b)) = self.map.remove(&old) {
                    self.bytes -= b;
                }
            }
            self.order.push_back(key.clone());
            self.map.insert(key, (value, bytes));
            self.bytes += bytes;
        }
    }

    type SvgKey = (String, u64, Option<String>);
    type PixmapKey = (String, u64, Option<String>, u32);

    fn svg_cache() -> &'static Mutex<Memo<SvgKey, Option<MathSvg>>> {
        static CACHE: OnceLock<Mutex<Memo<SvgKey, Option<MathSvg>>>> = OnceLock::new();
        CACHE
            .get_or_init(|| Mutex::new(Memo::new(MAX_MATH_CACHE_ENTRIES, MAX_MATH_SVG_CACHE_BYTES)))
    }

    fn pixmap_cache() -> &'static Mutex<Memo<PixmapKey, Option<MathPixmap>>> {
        static CACHE: OnceLock<Mutex<Memo<PixmapKey, Option<MathPixmap>>>> = OnceLock::new();
        CACHE.get_or_init(|| {
            Mutex::new(Memo::new(
                MAX_MATH_CACHE_ENTRIES,
                MAX_MATH_PIXMAP_CACHE_BYTES,
            ))
        })
    }

    fn warned() -> &'static Mutex<std::collections::HashSet<u64>> {
        static SEEN: OnceLock<Mutex<std::collections::HashSet<u64>>> = OnceLock::new();
        SEEN.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
    }

    /// Bytes a cache entry is counted as: the label, the colour, and the
    /// value's own heap data, plus a fixed allowance for the rest.
    fn entry_bytes(label: &str, color: &Option<String>, value_heap: usize) -> usize {
        label.len() + color.as_ref().map_or(0, String::len) + value_heap + 128
    }

    /// Render the whole label (text + `$...$`) to an SVG fragment. `None` on
    /// compile failure (caller falls back to the lookup tier + warns).
    ///
    /// Results are memoized per process: TextPlot body splicing needs each
    /// fragment twice (once for wrapping metrics, once for drawing), and
    /// axis labels repeat across re-renders. The memo is capped at
    /// [`MAX_MATH_CACHE_ENTRIES`] entries and [`MAX_MATH_SVG_CACHE_BYTES`]
    /// bytes, so a long-running program that draws many distinct labels
    /// keeps a bounded amount. Labels refused by [`typst_math_allowed`] are
    /// not stored at all.
    pub fn render_label_svg(label: &str, size_pt: f64, color: Option<&Color>) -> Option<MathSvg> {
        if refused(label) {
            return None;
        }
        let key: SvgKey = (
            label.to_string(),
            size_pt.to_bits(),
            color.map(|c| c.to_svg_string()),
        );
        let cache = svg_cache();
        if let Ok(map) = cache.lock() {
            if let Some(hit) = map.get(&key) {
                return hit;
            }
        }
        let result = (|| {
            let doc = compile(label, size_pt, color)?;
            let page = doc.pages.first()?;
            let height_pt = page.frame.height().to_pt();
            Some(MathSvg {
                inner_svg: extract_inner(&typst_svg::svg(page)),
                width_pt: page.frame.width().to_pt(),
                height_pt,
                baseline_offset_pt: first_baseline_pt(&page.frame).unwrap_or(height_pt),
            })
        })();
        if let Ok(mut map) = cache.lock() {
            let heap = result.as_ref().map_or(0, |m| m.inner_svg.len());
            let bytes = entry_bytes(label, &key.2, heap);
            map.insert(key, result.clone(), bytes);
        }
        result
    }

    /// Render the whole label to an RGBA pixmap at `pixels_per_pt`.
    ///
    /// Memoized on the same terms as [`render_label_svg`], with
    /// `pixels_per_pt` added to the key since it changes the rasterisation.
    /// The raster backend compiles a label once per `DrawText` primitive, so
    /// a label repeated across panels of a `Figure`, across the pages of a
    /// multi-page PDF, or simply twice in one scene would otherwise pay a
    /// full Typst compile each time. Entries hold the decoded RGBA buffer,
    /// so this memo has its own budget, [`MAX_MATH_PIXMAP_CACHE_BYTES`], as
    /// well as [`MAX_MATH_CACHE_ENTRIES`].
    pub fn render_label_pixmap(
        label: &str,
        size_pt: f64,
        color: Option<&Color>,
        pixels_per_pt: f32,
    ) -> Option<MathPixmap> {
        if refused(label) {
            return None;
        }
        let key: PixmapKey = (
            label.to_string(),
            size_pt.to_bits(),
            color.map(|c| c.to_svg_string()),
            pixels_per_pt.to_bits(),
        );
        let cache = pixmap_cache();
        if let Ok(map) = cache.lock() {
            if let Some(hit) = map.get(&key) {
                return hit;
            }
        }
        let result = (|| {
            let doc = compile(label, size_pt, color)?;
            let page = doc.pages.first()?;
            // The em limits in `compile` grow with the font size, and the scale
            // multiplies both sides again, so the pixmap gets its own limit.
            let ppp = f64::from(pixels_per_pt);
            let w_px = (page.frame.width().to_pt() * ppp).ceil();
            let h_px = (page.frame.height().to_pt() * ppp).ceil();
            let pixels = w_px * h_px;
            if pixels.is_nan() || pixels > MAX_MATH_PIXMAP_PIXELS as f64 {
                if warn_once(label) {
                    eprintln!(
                        "kuva: typeset math in label {label:?} would be a {w_px} x {h_px} pixel \
                         image, more than the {MAX_MATH_PIXMAP_PIXELS} pixels allowed. \
                         Falling back to plain Unicode."
                    );
                }
                return None;
            }
            let baseline_pt =
                first_baseline_pt(&page.frame).unwrap_or_else(|| page.frame.height().to_pt());
            let pixmap = typst_render::render(page, pixels_per_pt);
            Some(MathPixmap {
                width_px: pixmap.width(),
                height_px: pixmap.height(),
                rgba: pixmap.data().to_vec(),
                baseline_offset_px: baseline_pt * pixels_per_pt as f64,
            })
        })();
        if let Ok(mut map) = cache.lock() {
            let heap = result.as_ref().map_or(0, |m| m.rgba.len());
            let bytes = entry_bytes(label, &key.2, heap);
            map.insert(key, result.clone(), bytes);
        }
        result
    }

    /// Most pixels one math label's PNG image may have (2^24, a 64 MiB RGBA
    /// buffer): for example 8,192 x 2,048. A title at 18 pt at scale 2 is a
    /// few hundred pixels tall; past this the label is drawn as plain
    /// Unicode text instead.
    pub const MAX_MATH_PIXMAP_PIXELS: u64 = 1 << 24;

    /// Largest fragment accepted, in em of the label's font size. A label
    /// passing [`typst_math_allowed`] stays far inside this; it is a backstop
    /// so nothing hands the raster backend a page-sized pixmap.
    const MAX_FRAGMENT_WIDTH_EM: f64 = 400.0;
    const MAX_FRAGMENT_HEIGHT_EM: f64 = 40.0;

    /// Stack size for the thread a label is compiled on. Typst recurses once per
    /// nesting level, and [`typst_math_allowed`] admits at most
    /// [`MAX_TYPST_MATH_GROUPS`] levels, which fits in 2 MB; this leaves room to
    /// spare.
    const COMPILE_STACK_BYTES: usize = 16 << 20;

    /// Compile a Typst source on a thread with a [`COMPILE_STACK_BYTES`] stack,
    /// so the nesting a label may have is safe whatever the caller's stack size
    /// (1 MB on the Windows main thread, less in some embedders). Where threads
    /// can't be spawned (wasm32 without threads) it compiles on the caller's
    /// thread instead.
    fn compile_on_own_stack(source: String) -> typst::diag::SourceResult<PagedDocument> {
        let run = |source: String| {
            let world = KuvaWorld::new(source);
            let Warned { output, .. } = typst::compile::<PagedDocument>(&world);
            output
        };
        std::thread::scope(|scope| {
            let spawned = std::thread::Builder::new()
                .name("kuva-typst-math".into())
                .stack_size(COMPILE_STACK_BYTES)
                .spawn_scoped(scope, {
                    let source = source.clone();
                    move || run(source)
                });
            match spawned {
                // A panic inside Typst is passed on as it would be inline.
                Ok(handle) => handle
                    .join()
                    .unwrap_or_else(|e| std::panic::resume_unwind(e)),
                Err(_) => run(source),
            }
        })
    }

    /// Is the label refused by [`typst_math_allowed`]? Warns the first time.
    /// Checked before a cache key is built, so refused labels are never
    /// stored.
    fn refused(label: &str) -> bool {
        if typst_math_allowed(label) {
            return false;
        }
        if warn_once(label) {
            eprintln!(
                "kuva: not typesetting math in label {label:?}: labels may not use \
                 Typst code (`#`), `std`, named arguments or comments, or be longer \
                 than {MAX_TYPST_LABEL_BYTES} bytes. Falling back to plain Unicode."
            );
        }
        true
    }

    /// Compile a label that [`refused`] has already passed.
    fn compile(label: &str, size_pt: f64, color: Option<&Color>) -> Option<PagedDocument> {
        let source = build_source(label, size_pt, color);
        match compile_on_own_stack(source) {
            Ok(doc) => {
                let size = doc.pages.first()?.frame.size();
                let em = size_pt.max(1.0);
                if size.x.to_pt() > MAX_FRAGMENT_WIDTH_EM * em
                    || size.y.to_pt() > MAX_FRAGMENT_HEIGHT_EM * em
                {
                    if warn_once(label) {
                        eprintln!(
                            "kuva: typeset math in label {label:?} is too large to draw. \
                             Falling back to plain Unicode."
                        );
                    }
                    return None;
                }
                Some(doc)
            }
            Err(errs) => {
                if warn_once(label) {
                    let detail = errs
                        .first()
                        .map(|d| {
                            let mut s = d.message.to_string();
                            if let Some(h) = d.hints.first() {
                                s.push_str(" (");
                                s.push_str(h);
                                s.push(')');
                            }
                            s
                        })
                        .unwrap_or_else(|| "unknown error".into());
                    // Typst can quote the label back, so keep control characters off stderr.
                    let detail: String = detail
                        .chars()
                        .map(|c| if c.is_control() { '\u{FFFD}' } else { c })
                        .collect();
                    eprintln!(
                        "kuva: could not typeset math in label {label:?}: {detail}. \
                         Note: this is Typst math syntax, not LaTeX — \
                         falling back to plain Unicode."
                    );
                }
                None
            }
        }
    }

    /// Build a minimal Typst document for the whole label: text segments are
    /// escaped markup, math segments become native Typst `$...$`.
    fn build_source(label: &str, size_pt: f64, color: Option<&Color>) -> String {
        let mut markup = String::with_capacity(label.len() + 16);
        for seg in split_segments(label) {
            match seg {
                Segment::Text(t) => super::escape_typst_markup(t, &mut markup),
                Segment::Math(body) => {
                    markup.push('$');
                    markup.push_str(&to_typst_math(body));
                    markup.push('$');
                }
            }
        }
        let fill = color.and_then(typst_fill).unwrap_or_default();
        // A small margin: `height: auto` sizes the page to the text's logical
        // box, which can exclude descenders and italic overhang — with `0pt`
        // margin those glyph edges get clipped at the pixmap boundary. `0.3em`
        // (relative to the font) leaves room without visible padding, and the
        // reported baseline/width include it so positioning stays correct.
        format!(
            "#set page(width: auto, height: auto, margin: {FRAGMENT_MARGIN_EM}em, fill: none)\n\
             #set text(font: \"DejaVu Sans\", size: {size_pt}pt{fill})\n\
             {markup}"
        )
    }

    /// `Some(", fill: rgb(\"#rrggbb\")")` for a concrete color, else `None`
    /// (default black).
    ///
    /// The colour lands inside Typst code, so a `Css` string is only used
    /// when it is a plain hex colour (`#` then 3, 4, 6 or 8 hex digits).
    /// Anything else falls back to the default colour.
    fn typst_fill(c: &Color) -> Option<String> {
        match c {
            Color::Rgb(..) => Some(format!(", fill: rgb(\"{}\")", c.to_svg_string())),
            Color::Css(s) if super::is_hex_color(s) => Some(format!(", fill: rgb(\"{s}\")")),
            _ => None,
        }
    }

    /// Extract the inner SVG and rewrite `xlink:href`→`href` so usvg (PDF) and
    /// strict viewers accept the fragment without an `xmlns:xlink` decl.
    ///
    /// Finds the end of the opening `<svg …>` tag via the first `>`. This is
    /// safe for `typst-svg` output (its `<svg>` attribute values never contain
    /// a literal `>`), but is not a general SVG parser.
    fn extract_inner(full: &str) -> String {
        let open_end = match full.find('>') {
            Some(i) => i + 1,
            None => return String::new(),
        };
        let close = full.rfind("</svg>").unwrap_or(full.len());
        full[open_end..close].replace("xlink:href", "href")
    }

    /// Returns `true` the first time a given label is seen, so each distinct
    /// failing label warns once. Only a 64-bit hash of the label is kept, and
    /// at most [`MAX_WARNED_LABELS`] of them: when the set is full it is
    /// emptied, so a label seen before can warn again. A hash collision
    /// means a label doesn't warn.
    fn warn_once(label: &str) -> bool {
        use std::hash::{Hash, Hasher};
        let seen = warned();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        label.hash(&mut h);
        match seen.lock() {
            Ok(mut set) => {
                if set.len() >= MAX_WARNED_LABELS {
                    set.clear();
                }
                set.insert(h.finish())
            }
            Err(_) => true,
        }
    }

    // ── fonts / World ──

    fn fonts() -> &'static Vec<Font> {
        static FONTS: OnceLock<Vec<Font>> = OnceLock::new();
        FONTS.get_or_init(|| {
            let mut v = Vec::new();
            for bytes in [crate::fonts::dejavu_sans(), crate::fonts::newcm_math()] {
                for f in Font::iter(Bytes::new(bytes)) {
                    v.push(f);
                }
            }
            v
        })
    }

    fn library() -> &'static LazyHash<Library> {
        static LIB: OnceLock<LazyHash<Library>> = OnceLock::new();
        LIB.get_or_init(|| LazyHash::new(Library::default()))
    }

    fn font_book() -> &'static LazyHash<FontBook> {
        static BOOK: OnceLock<LazyHash<FontBook>> = OnceLock::new();
        BOOK.get_or_init(|| {
            let mut book = FontBook::new();
            for f in fonts() {
                book.push(f.info().clone());
            }
            LazyHash::new(book)
        })
    }

    struct KuvaWorld {
        main: FileId,
        source: Source,
    }

    impl KuvaWorld {
        fn new(src: String) -> Self {
            let main = FileId::new_fake(typst::syntax::VirtualPath::new("/main.typ"));
            Self {
                main,
                source: Source::new(main, src),
            }
        }
    }

    impl World for KuvaWorld {
        fn library(&self) -> &LazyHash<Library> {
            library()
        }
        fn book(&self) -> &LazyHash<FontBook> {
            font_book()
        }
        fn main(&self) -> FileId {
            self.main
        }
        fn source(&self, id: FileId) -> FileResult<Source> {
            if id == self.main {
                Ok(self.source.clone())
            } else {
                Err(FileError::NotFound(id.vpath().as_rooted_path().into()))
            }
        }
        fn file(&self, id: FileId) -> FileResult<Bytes> {
            Err(FileError::NotFound(id.vpath().as_rooted_path().into()))
        }
        fn font(&self, index: usize) -> Option<Font> {
            fonts().get(index).cloned()
        }
        fn today(&self, _offset: Option<i64>) -> Option<Datetime> {
            Datetime::from_ymd(2024, 1, 1)
        }
    }

    #[cfg(test)]
    mod fill_tests {
        use super::*;

        const HOSTILE: &[&str] = &[
            "#fff\"), size: 99pt) #for i in range(9) { } #text(\"",
            "#ff0000\")\n#loop",
            "#12(34)",
            "#abc\\",
            "#abcdef\r\n",
            "#",
            "#abcde",
        ];

        fn set_text_line(src: &str) -> &str {
            src.lines().nth(1).unwrap()
        }

        #[test]
        fn only_hex_colours_reach_the_typst_source() {
            for good in ["#abc", "#abcd", "#a1b2c3", "#A1B2C3ff"] {
                let src = build_source("$x$", 10.0, Some(&Color::Css(good.into())));
                assert_eq!(
                    set_text_line(&src),
                    format!("#set text(font: \"DejaVu Sans\", size: 10pt, fill: rgb(\"{good}\"))")
                );
            }
            let plain = build_source("$x$", 10.0, None);
            for bad in HOSTILE {
                let src = build_source("$x$", 10.0, Some(&Color::Css((*bad).into())));
                assert_eq!(src, plain, "colour {bad:?} changed the Typst source");
            }
        }

        /// With the old whole-word check this label passed the gate, and Typst
        /// ran `std.eval` (with `1/0` as the argument it reported "cannot divide
        /// by zero"). Now it is refused before Typst sees it.
        /// Finding 01P2QY7N: U+0600 joins the quote after it into one text
        /// token for Typst, so the byte check skipped ` std.panic(1) ` as a
        /// string while Typst evaluated it ("panicked with: [1]"). Before the
        /// closing `$` it kept Typst in math past the region's end.
        #[test]
        fn prepend_characters_cannot_hide_code_from_the_gate() {
            for label in [
                "$\u{600}\"x + std.panic(1) \u{600}\"$",
                "$x\u{600}$ + std.panic(1) $y$",
            ] {
                assert!(!typst_math_allowed(label), "{label:?}");
                assert!(render_label_svg(label, 12.0, None).is_none());
                assert!(render_label_pixmap(label, 12.0, None, 1.0).is_none());
            }
        }

        /// Labels built from pieces that matter to Typst, with Prepend
        /// characters and combining marks mixed in. Every label the gate
        /// accepts is parsed with Typst's own parser, as `build_source`
        /// writes it: it must have one equation per math region, and no code,
        /// named argument or `std` anywhere.
        #[test]
        fn accepted_labels_parse_as_kuva_splits_them() {
            use typst::syntax::{parse, SyntaxKind};
            const PIECES: &[&str] = &[
                "$",
                "\"",
                "#",
                "\\",
                "\u{600}",
                "\u{6dd}",
                "\u{110bd}",
                "\u{301}",
                "std",
                ".",
                "(",
                ")",
                ":",
                "x",
                " ",
                "a",
                "/",
                "*",
                "_",
                "^",
                "\r\n",
                "eval",
                "panic(1)",
                "α",
                "\\$",
                "//",
                "[",
                "]",
            ];
            let mut seed = 0x2545_f491_4f6c_dd1du64;
            let mut rnd = |m: usize| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                (seed % m as u64) as usize
            };
            let mut accepted = 0;
            for _ in 0..20_000 {
                let label: String = (0..1 + rnd(12))
                    .map(|_| PIECES[rnd(PIECES.len())])
                    .collect();
                if !typst_math_allowed(&label) {
                    continue;
                }
                accepted += 1;
                let src = build_source(&label, 12.0, None);
                let markup = src.lines().skip(2).collect::<Vec<_>>().join("\n");
                let regions = split_segments(&label)
                    .iter()
                    .filter(|s| matches!(s, Segment::Math(_)))
                    .count();
                let root = parse(&markup);
                let mut equations = 0;
                let mut stack = vec![&root];
                while let Some(node) = stack.pop() {
                    match node.kind() {
                        SyntaxKind::Equation => equations += 1,
                        SyntaxKind::Hash | SyntaxKind::Named => {
                            panic!("{label:?} gave {:?} in {markup:?}", node.kind())
                        }
                        SyntaxKind::Ident | SyntaxKind::MathIdent => {
                            assert_ne!(node.text(), "std", "{label:?} in {markup:?}")
                        }
                        _ => {}
                    }
                    stack.extend(node.children());
                }
                assert_eq!(equations, regions, "{label:?} as {markup:?}");
            }
            // Enough of them pass for the check to mean something.
            assert!(accepted > 1_000, "{accepted}");
        }

        #[test]
        fn std_after_a_format_character_is_not_evaluated() {
            let label = "$\u{600}astd.eval(\"1\")$";
            assert!(!typst_math_allowed(label));
            assert!(render_label_svg(label, 12.0, None).is_none());
            assert!(render_label_pixmap(label, 12.0, None, 1.0).is_none());
        }

        /// Finding 018DfPsd: the em limits grow with the font size, so a big
        /// enough size gave a pixmap of gigabytes. `$x$` at 2,000 pt is
        /// 2,344 x 2,566 px (measured, margin included), so at 4,000 pt it is
        /// about 24 million pixels, over the 2^24 limit; old code allocated
        /// about 100 MB for it, so the test stays cheap.
        #[test]
        fn math_pixmaps_over_the_pixel_limit_are_refused() {
            let big = render_label_pixmap("$x$", 4000.0, None, 1.0);
            assert!(big.is_none());
            let ok = render_label_pixmap("$x$", 2000.0, None, 1.0).expect("under the limit");
            let px = u64::from(ok.width_px) * u64::from(ok.height_px);
            assert!(px > MAX_MATH_PIXMAP_PIXELS / 8, "{px}");
            // The SVG fragment has no pixel buffer and is still typeset.
            assert!(render_label_svg("$x$", 4000.0, None).is_some());
        }

        /// Finding 01YSrmKk: a `//` at the end of a text segment commented out
        /// the next `$` up to a newline inside the math region, so Typst read
        /// the following text segment (`std.panic(1)` here) as math, outside
        /// the checks `typst_math_allowed` makes. The source failed to compile
        /// (the call ran, or the shifted `$` left an equation open) and the
        /// label fell back to plain text. With `/` escaped the slashes are
        /// literal text and the label typesets.
        #[test]
        fn comment_openers_in_text_stay_text() {
            let label = "a //$x\u{2028}y$ std.panic(1) $z$ /* b //";
            assert!(typst_math_allowed(label));
            let src = build_source(label, 12.0, None);
            let markup = src.lines().skip(2).collect::<Vec<_>>().join("\n");
            assert!(
                !markup.replace("\\/", "").contains('/'),
                "unescaped slash in {markup:?}"
            );
            assert!(compile(label, 12.0, None).is_some());
        }

        /// Finding 01BnZ5dx: the compile runs on a stack of its own, so a
        /// label at the nesting limit typesets from a caller with a small
        /// stack. 64 nested `x/` chains need more than this thread's 256 KB
        /// when Typst compiles inline (in a debug build). Turning the compiled
        /// fragment into SVG or pixels fits in it.
        #[test]
        fn labels_at_the_nesting_limit_compile_on_a_small_stack() {
            let label = format!("${}x$", "x/".repeat(MAX_TYPST_MATH_GROUPS));
            assert!(typst_math_allowed(&label));
            let ok = std::thread::Builder::new()
                .stack_size(256 << 10)
                .spawn(move || {
                    // A size no other test uses, so neither cache has the label.
                    render_label_svg(&label, 12.25, None).is_some()
                        && render_label_pixmap(&label, 12.25, None, 1.0).is_some()
                })
                .unwrap()
                .join()
                .unwrap();
            assert!(ok);
        }

        #[test]
        fn hostile_colours_still_render_with_the_default_fill() {
            for bad in HOSTILE {
                let c = Color::Css((*bad).into());
                assert!(render_label_svg("$x^2$", 12.0, Some(&c)).is_some());
                assert!(render_label_pixmap("$x^2$", 12.0, Some(&c), 1.0).is_some());
            }
        }
    }

    /// Finding 01FuLd6v: the math caches and the warned-label set stay within
    /// fixed budgets however many distinct labels a process draws, and
    /// refused labels are not stored.
    #[cfg(test)]
    mod cache_tests {
        use super::*;

        #[test]
        fn the_memo_drops_its_oldest_entries_past_the_entry_cap() {
            let mut m = Memo::new(3, 1000);
            for i in 0..5 {
                m.insert(i, i * 10, 1);
            }
            assert_eq!(m.map.len(), 3);
            assert_eq!(m.get(&0), None);
            assert_eq!(m.get(&1), None);
            assert_eq!(m.get(&2), Some(20));
            assert_eq!(m.get(&4), Some(40));
            assert_eq!(m.bytes, 3);
        }

        #[test]
        fn the_memo_drops_its_oldest_entries_past_the_byte_cap() {
            let mut m = Memo::new(100, 10);
            m.insert("a", 1, 4);
            m.insert("b", 2, 4);
            m.insert("c", 3, 4);
            assert_eq!(m.get(&"a"), None);
            assert_eq!(m.get(&"b"), Some(2));
            assert_eq!(m.get(&"c"), Some(3));
            assert_eq!(m.bytes, 8);
            // Larger than the whole budget: not stored, nothing dropped.
            m.insert("d", 4, 11);
            assert_eq!(m.get(&"d"), None);
            assert_eq!(m.bytes, 8);
            // Repeating a key keeps the first value and the byte count.
            m.insert("c", 9, 4);
            assert_eq!(m.get(&"c"), Some(3));
            assert_eq!(m.bytes, 8);
            assert_eq!(m.order.len(), m.map.len());
        }

        #[test]
        fn refused_labels_are_not_cached() {
            let long = format!("${}$", "x".repeat(4 * MAX_TYPST_LABEL_BYTES));
            for label in [long.as_str(), "$#panic()$ refused-label-cache-test"] {
                assert!(!typst_math_allowed(label));
                assert!(render_label_svg(label, 12.0, None).is_none());
                assert!(render_label_pixmap(label, 12.0, None, 1.0).is_none());
                let svg = svg_cache().lock().unwrap();
                assert!(svg.map.keys().all(|k| k.0 != label));
                drop(svg);
                let png = pixmap_cache().lock().unwrap();
                assert!(png.map.keys().all(|k| k.0 != label));
            }
        }

        /// Draws more distinct labels than the entry cap, and checks both
        /// caches stay within their caps, along with the newest label.
        #[test]
        fn many_distinct_labels_stay_within_the_cache_budgets() {
            let n = MAX_MATH_CACHE_ENTRIES + 50;
            for i in 0..n {
                // A size no other test uses, so these keys are this test's own.
                let label = format!("${i}$ cache-budget-test");
                assert!(render_label_svg(&label, 12.75, None).is_some());
            }
            let svg = svg_cache().lock().unwrap();
            assert!(svg.map.len() <= MAX_MATH_CACHE_ENTRIES);
            assert!(svg.bytes <= MAX_MATH_SVG_CACHE_BYTES);
            assert_eq!(svg.order.len(), svg.map.len());
            let newest = (
                format!("${}$ cache-budget-test", n - 1),
                12.75f64.to_bits(),
                None,
            );
            let oldest = (
                "$0$ cache-budget-test".to_string(),
                12.75f64.to_bits(),
                None,
            );
            assert!(svg.map.contains_key(&newest));
            assert!(!svg.map.contains_key(&oldest));
            drop(svg);
            let png = pixmap_cache().lock().unwrap();
            assert!(png.map.len() <= MAX_MATH_CACHE_ENTRIES);
            assert!(png.bytes <= MAX_MATH_PIXMAP_CACHE_BYTES);
        }

        #[test]
        fn the_warned_set_keeps_hashes_and_stays_within_its_cap() {
            let first = format!("warn-cap-test {}", "y".repeat(100_000));
            assert!(warn_once(&first));
            assert!(!warn_once(&first));
            for i in 0..MAX_WARNED_LABELS + 10 {
                warn_once(&format!("warn-cap-test {i}"));
                assert!(warned().lock().unwrap().len() <= MAX_WARNED_LABELS);
            }
        }
    }
}

#[cfg(feature = "typst-math")]
pub use typst_tier::{
    render_label_pixmap, render_label_svg, MathPixmap, MathSvg, MAX_MATH_CACHE_ENTRIES,
    MAX_MATH_PIXMAP_CACHE_BYTES, MAX_MATH_PIXMAP_PIXELS, MAX_MATH_SVG_CACHE_BYTES,
    MAX_WARNED_LABELS,
};

/// Margin baked into every typeset fragment, in em (× the label's font
/// size). Needed so `height: auto` pages don't clip descenders and italic
/// overhang. Inline splicing (TextPlot bodies) subtracts it again so the
/// fragment advances like a word rather than a padded box.
#[cfg(feature = "typst-math")]
pub(crate) const FRAGMENT_MARGIN_EM: f64 = 0.3;

/// Typeset dimensions of a label: `(width_pt, height_pt, baseline_offset_pt)`.
/// Used by the render layer to wrap TextPlot lines around math fragments and
/// grow line leading for tall ones. `None` when the label fails to compile
/// (callers fall back to lookup-tier text metrics).
#[cfg(feature = "typst-math")]
pub(crate) fn fragment_size(label: &str, size_pt: f64) -> Option<(f64, f64, f64)> {
    render_label_svg(label, size_pt, None).map(|m| (m.width_pt, m.height_pt, m.baseline_offset_pt))
}

/// Translate a `$...$` body from LaTeX-ish syntax to Typst math syntax:
/// commands → Unicode symbols (Typst renders them natively), `\frac{a}{b}` →
/// `frac(a, b)`, `\sqrt{x}` → `sqrt(x)` / `\sqrt[n]{x}` → `root(n, x)`,
/// `^{…}`/`_{…}` → `^(…)`/`_(…)`. Available without the `math` feature so it
/// can be unit-tested deterministically.
///
/// Structure nested deeper than 32 levels is not translated: the commands
/// keep their names without the backslash and braces become parentheses.
pub fn to_typst_math(body: &str) -> String {
    let src = MathSrc::new(body);
    let mut out = String::with_capacity(body.len());
    typst_math_range(&src, 0..body.len(), 0, &mut out);
    out
}

fn typst_math_range(src: &MathSrc, range: Range<usize>, depth: usize, out: &mut String) {
    let body = &src.s[..range.end];
    let end = range.end;
    let bytes = body.as_bytes();
    let nest = depth < MAX_MATH_DEPTH;
    let inner = |r: Range<usize>, out: &mut String| typst_math_range(src, r, depth + 1, out);
    let mut i = range.start;
    while i < end {
        let c = bytes[i] as char;
        if c == '\\' {
            let (name, next) = read_command(body, i + 1);
            match name {
                "frac" if nest => {
                    if let Some((n, d, after)) = src.two_groups(next, end) {
                        out.push_str("frac(");
                        inner(n, out);
                        out.push_str(", ");
                        inner(d, out);
                        out.push(')');
                        i = after;
                        continue;
                    }
                }
                "sqrt" if nest => {
                    let (index, after_idx) = src.bracket(next, end);
                    if let Some((arg, after)) = src.group(after_idx, end) {
                        match index {
                            Some(idx) => {
                                out.push_str("root(");
                                inner(idx, out);
                                out.push_str(", ");
                                inner(arg, out);
                                out.push(')');
                            }
                            None => {
                                out.push_str("sqrt(");
                                inner(arg, out);
                                out.push(')');
                            }
                        }
                        i = after;
                        continue;
                    }
                }
                _ => {
                    if let Some(u) = command_to_unicode(name) {
                        out.push(u);
                        i = next;
                        continue;
                    }
                    if !name.is_empty() {
                        // Unknown command: drop the backslash, keep the name so
                        // Typst can resolve it if it happens to be valid there.
                        out.push_str(name);
                        i = next;
                        continue;
                    }
                }
            }
            i += 1;
            continue;
        }
        if nest && (c == '^' || c == '_') {
            if let Some((grp, after)) = src.script(i + 1, end) {
                out.push(c);
                out.push('(');
                inner(grp, out);
                out.push(')');
                i = after;
                continue;
            }
        }
        if c == '{' {
            out.push('(');
            i += 1;
            continue;
        }
        if c == '}' {
            out.push(')');
            i += 1;
            continue;
        }
        // Copy the whole character: `c` is only its first byte, and `i` is
        // always on a character boundary here.
        let ch = body[i..].chars().next().unwrap_or(c);
        out.push(ch);
        i += ch.len_utf8();
    }
}

/// Longest label, in bytes, handed to Typst as math. Plot labels are a line or
/// a few words; this bounds how much work one label can cause.
#[cfg(any(feature = "typst-math", feature = "typst"))]
pub(crate) const MAX_TYPST_LABEL_BYTES: usize = 1024;

/// Most nesting structures one `$...$` region may contain once translated.
/// Typst recurses once per level of an opening bracket, `/`, `^`, `_`, a root
/// sign, a postfix `!` and a `.` in a field chain (`a.b.c`), and a chain of a
/// few hundred (`x/x/x/...`) overflows a 2 MB thread stack. Typst treats every
/// character of Unicode math class Opening as a bracket (`⟨`, `⌈` and many
/// more), so every non-ASCII character counts as one, as do `(`, `[`, `{`,
/// `/`, `^`, `_`, `!` and `.`. Counting them all, rather than tracking depth,
/// needs no knowledge of how Typst pairs mismatched delimiters such as
/// `[0, 1)`, and a character the check doesn't know still costs a level.
#[cfg(any(feature = "typst-math", feature = "typst"))]
const MAX_TYPST_MATH_GROUPS: usize = 64;

/// May this label's `$...$` regions be handed to Typst as math?
///
/// Labels often come from data files, so their math must not be able to run
/// Typst code. Typst math reaches code mode only through `#`, the rest of the
/// standard library only through the `std` identifier, and the size knobs of
/// math functions (`gap:`, `size:`, `length:` ...) only through named
/// arguments. A region is refused when its translated form contains:
///
/// - `#`, `$` or `\` (code mode, closing the equation early, escapes; the
///   translation never produces `\` itself),
/// - a comment (`//` or `/*`), which could hide the rest from this check,
/// - `std`, even inside a longer word,
/// - a `:` after any `(` (a named argument needs a call's parentheses; the
///   check doesn't try to pair brackets, so it can't be fooled by them),
/// - more than [`MAX_TYPST_MATH_GROUPS`] nesting structures (brackets,
///   fractions, scripts, roots, `!`, `.` and non-ASCII characters),
///
/// or the label is longer than [`MAX_TYPST_LABEL_BYTES`]. Strings (`"..."`)
/// are inert text in math and are skipped.
///
/// These checks read bytes, but Typst's math lexer keeps a grapheme cluster
/// together as text, so a character that joins the one after it (Unicode
/// Prepend class, such as U+0600) would hide a following `"` or the closing
/// `$` from Typst while this check still saw it. So a region is also refused
/// when any ASCII character in it, or its closing `$`, is not the first
/// character of its grapheme cluster ([`ascii_starts_every_cluster`]). With
/// the `typst-math` feature, a region that passes is then parsed with Typst's
/// own parser and refused if it is not one well-formed equation or contains
/// code (`#`), a named argument or the identifier `std`
/// ([`typst_parse_allowed`]).
///
/// A refused label is shown through the lookup tier instead, like one that
/// fails to compile.
#[cfg(any(feature = "typst-math", feature = "typst"))]
pub(crate) fn typst_math_allowed(label: &str) -> bool {
    label.len() <= MAX_TYPST_LABEL_BYTES
        && split_segments(label).iter().all(|seg| match seg {
            Segment::Text(_) => true,
            Segment::Math(body) => {
                let src = to_typst_math(body);
                // The byte scan first: it bounds the nesting, so the parser
                // below can't recurse deeply.
                typst_math_body_allowed(&src)
                    && ascii_starts_every_cluster(&src)
                    && typst_parse_allowed(&src)
            }
        })
}

/// Is every ASCII character of `src`, and of the `$` that closes it, the first
/// character of its grapheme cluster? Typst's math lexer reads an unknown
/// character together with the rest of its cluster as one text token, so an
/// ASCII character inside a cluster (after U+0600 and the other Prepend
/// characters, or the LF of a CRLF) has no syntax meaning to Typst, though
/// the byte checks treat it as `"`, `$` and so on. Markup is lexed one
/// character at a time, so the text segments around the math need no such
/// check. Uses the `unicode-segmentation` version Typst's lexer uses.
#[cfg(any(feature = "typst-math", feature = "typst"))]
fn ascii_starts_every_cluster(src: &str) -> bool {
    use unicode_segmentation::UnicodeSegmentation;
    let mut closed = String::with_capacity(src.len() + 1);
    closed.push_str(src);
    closed.push('$');
    closed
        .graphemes(true)
        .all(|g| g.chars().skip(1).all(|c| !c.is_ascii()))
}

/// Parse `$src$` with Typst's own parser and check that it is a single
/// equation with no syntax errors and no code (`#`), named arguments or `std`
/// identifier anywhere in it. This repeats what the byte checks enforce, as
/// Typst itself reads the source, so a gap in those checks doesn't reach the
/// compiler.
#[cfg(feature = "typst-math")]
fn typst_parse_allowed(src: &str) -> bool {
    use typst::syntax::{parse, SyntaxKind};
    let root = parse(&format!("${src}$"));
    let mut top = root.children();
    let (Some(eq), None) = (top.next(), top.next()) else {
        return false;
    };
    if eq.kind() != SyntaxKind::Equation || root.erroneous() {
        return false;
    }
    let mut stack = vec![eq];
    while let Some(node) = stack.pop() {
        match node.kind() {
            SyntaxKind::Hash | SyntaxKind::Named | SyntaxKind::Error => return false,
            SyntaxKind::Ident | SyntaxKind::MathIdent if node.text() == "std" => return false,
            _ => {}
        }
        stack.extend(node.children());
    }
    true
}

/// The `typst` backend alone has no Typst parser to ask; the byte and
/// grapheme checks stand.
#[cfg(all(feature = "typst", not(feature = "typst-math")))]
fn typst_parse_allowed(_src: &str) -> bool {
    true
}

#[cfg(any(feature = "typst-math", feature = "typst"))]
fn typst_math_body_allowed(src: &str) -> bool {
    let b = src.as_bytes();
    let mut seen_paren = false;
    let mut groups = 0usize;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            // A string runs to the next quote: with no `\` there are no escapes.
            b'"' => match b[i + 1..].iter().position(|&c| c == b'"') {
                Some(len) => {
                    i += len + 2;
                    continue;
                }
                None => return false,
            },
            b'#' | b'$' | b'\\' => return false,
            b'/' if matches!(b.get(i + 1), Some(b'/' | b'*')) => return false,
            // Any byte from 0xC0 up starts a non-ASCII character (the
            // continuation bytes are 0x80..=0xBF), so each character counts once.
            c @ (b'(' | b'[' | b'{' | b'/' | b'^' | b'_' | b'!' | b'.' | 0xC0..) => {
                seen_paren |= c == b'(';
                groups += 1;
                if groups > MAX_TYPST_MATH_GROUPS {
                    return false;
                }
            }
            b':' if seen_paren => return false,
            // `std` anywhere outside a string. Checking only whole words isn't
            // enough: Typst groups math text by grapheme cluster, so a format
            // character such as U+0600 joins the letter after it into one
            // cluster and an identifier can then start at the next letter
            // (`\u{600}astd` reads as `\u{600}a` then `std`). A longer word
            // containing `std` is an unknown variable to Typst anyway, so
            // refusing it changes nothing that would have typeset.
            b's' if b[i..].starts_with(b"std") => return false,
            _ => {}
        }
        i += 1;
    }
    true
}

/// Is `s` a plain hex colour (`#` then 3, 4, 6 or 8 hex digits)? Only these are
/// written into Typst code as `rgb("...")`, so a colour string can't close the
/// string literal and add code of its own.
#[cfg(any(feature = "typst-math", feature = "typst"))]
pub(crate) fn is_hex_color(s: &str) -> bool {
    match s.strip_prefix('#') {
        Some(hex) => {
            matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
        }
        None => false,
    }
}

/// Escape Typst markup specials in literal label text so it renders verbatim.
/// Shared by the `math` tier (whole-label source) and the `typst` markup
/// backend. Covers the markup-significant characters: `#`, `$`, `*`, `_`,
/// `` ` ``, `<`, `>`, `@`, `\`, `"`, the content-block delimiters `[` `]`
/// (a label like `signal [dB]` would otherwise lose its brackets), and `/`.
/// An unescaped `//` or `/*` starts a Typst comment, which would hide the rest
/// of the line from Typst: a `$` there, so Typst and [`split_segments`] would
/// disagree about which parts are math, or the closing brackets of the
/// `content(...)` call the `typst` backend writes around the label.
#[cfg(any(feature = "typst-math", feature = "typst"))]
pub(crate) fn escape_typst_markup(s: &str, out: &mut String) {
    for c in s.chars() {
        if matches!(
            c,
            '#' | '$' | '*' | '_' | '`' | '<' | '>' | '@' | '\\' | '"' | '[' | ']' | '/'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_math() {
        assert!(contains_math("a $x$ b"));
        assert!(!contains_math("a $ b"));
        assert!(!contains_math("price \\$5"));
    }

    #[test]
    fn greek_and_operators() {
        assert_eq!(to_unicode("$\\sigma$"), "σ");
        assert_eq!(to_unicode("$\\alpha + \\beta$"), "α + β");
        assert_eq!(to_unicode("$a \\leq b \\cdot c$"), "a ≤ b · c");
        assert_eq!(to_unicode("$\\Omega$"), "Ω");
        assert_eq!(to_unicode("$\\infty$"), "∞");
    }

    #[test]
    fn superscripts_and_subscripts() {
        assert_eq!(to_unicode("$x^2$"), "x²");
        assert_eq!(to_unicode("$x_i$"), "xᵢ");
        assert_eq!(to_unicode("$x^{2n}$"), "x²ⁿ");
        assert_eq!(to_unicode("$x_{i+1}$"), "xᵢ₊₁");
    }

    #[test]
    fn superscript_all_or_nothing_fallback() {
        // 'q' has no Unicode superscript, so the whole group falls back.
        assert_eq!(to_unicode("$x^{2q}$"), "x^(2q)");
        // Uppercase generally has none either.
        assert_eq!(to_unicode("$x^{A}$"), "x^(A)");
    }

    #[test]
    fn fractions_inline() {
        assert_eq!(to_unicode("$\\frac{1}{2}$"), "1/2");
        assert_eq!(to_unicode("$\\frac{a+b}{c}$"), "(a+b)/c");
        assert_eq!(to_unicode("$\\frac{\\sqrt{a}}{b}$"), "(√a)/b");
    }

    #[test]
    fn sqrt_inline() {
        assert_eq!(to_unicode("$\\sqrt{x}$"), "√x");
        assert_eq!(to_unicode("$\\sqrt{x+y}$"), "√(x+y)");
        assert_eq!(to_unicode("$\\sqrt{x^2+y^2}$"), "√(x²+y²)");
    }

    #[test]
    fn nested_chain_stays_linear() {
        assert_eq!(
            to_unicode("$\\frac{\\sqrt{a}}{b^2} + \\sum_{i=1}^{n} x_i$"),
            "(√a)/(b²) + ∑ᵢ₌₁ⁿ xᵢ"
        );
    }

    #[test]
    fn no_backslash_or_dollar_in_output() {
        let out = to_unicode("$\\frac{\\unknown{a}}{\\sqrt{b}}$");
        assert!(!out.contains('\\'), "got {out}");
        assert!(!out.contains('$'), "got {out}");
    }

    #[test]
    fn text_around_math_preserved() {
        assert_eq!(
            to_unicode("Variance, $\\sigma^2$ (units)"),
            "Variance, σ² (units)"
        );
    }

    #[test]
    fn non_ascii_inside_math_preserved() {
        // These used to be copied one byte at a time, giving `Âµ` for `µ`.
        assert_eq!(to_unicode("$µ + α_µ$ (µm)"), "µ + α_(µ) (µm)");
        assert_eq!(to_unicode("$\\frac{µ}{σ}$"), "µ/σ");
    }

    #[test]
    fn escaped_dollar_is_literal() {
        // `\$` marks a literal dollar; the escape is dropped on output.
        assert_eq!(to_unicode("price \\$5 each"), "price $5 each");
        assert!(!contains_math("price \\$5 each"));
        assert!(needs_rewrite("price \\$5 each"));
        assert!(!needs_rewrite("no dollars at all"));
    }

    // ── detection / segmentation edge cases ──

    #[test]
    fn detection_edges() {
        assert!(contains_math("$$")); // two dollars, even if empty
        assert!(contains_math("a $x$ b $y$ c"));
        assert!(!contains_math("")); // empty
        assert!(!contains_math("no math here"));
        assert!(!contains_math("\\$5 and \\$6")); // both escaped
    }

    #[test]
    fn empty_and_unclosed_math() {
        assert_eq!(to_unicode("$$"), ""); // empty region
        assert_eq!(to_unicode("a $ b"), "a $ b"); // unclosed → literal
        assert_eq!(to_unicode("$\\alpha"), "$\\alpha"); // unclosed → literal
    }

    #[test]
    fn multiple_regions() {
        assert_eq!(to_unicode("$\\alpha$ and $\\beta$"), "α and β");
        assert_eq!(to_unicode("$x^2$ vs $y_1$"), "x² vs y₁");
    }

    #[test]
    fn full_greek_sample() {
        assert_eq!(to_unicode("$\\theta$"), "θ");
        assert_eq!(to_unicode("$\\lambda$"), "λ");
        assert_eq!(to_unicode("$\\mu$"), "μ");
        assert_eq!(to_unicode("$\\varphi$"), "φ");
        assert_eq!(to_unicode("$\\Delta$"), "Δ");
        assert_eq!(to_unicode("$\\Sigma$"), "Σ");
        assert_eq!(to_unicode("$\\Psi$"), "Ψ");
    }

    #[test]
    fn operator_sample() {
        assert_eq!(to_unicode("$a \\times b$"), "a × b");
        assert_eq!(to_unicode("$a \\div b$"), "a ÷ b");
        assert_eq!(to_unicode("$x \\neq y$"), "x ≠ y");
        assert_eq!(to_unicode("$x \\approx y$"), "x ≈ y");
        assert_eq!(to_unicode("$x \\to \\infty$"), "x → ∞");
        assert_eq!(to_unicode("$\\partial f$"), "∂ f");
        assert_eq!(to_unicode("$x \\in S$"), "x ∈ S");
        assert_eq!(to_unicode("$90\\degree$"), "90°");
    }

    #[test]
    fn unknown_command_and_stray_braces() {
        assert_eq!(to_unicode("$\\foo{x}$"), "x"); // drop cmd, keep cleaned arg
        assert_eq!(to_unicode("$\\foo$"), ""); // bare unknown dropped
        assert_eq!(to_unicode("${x}$"), "x"); // stray braces stripped
    }

    #[test]
    fn subscript_then_superscript() {
        assert_eq!(to_unicode("$x_i^2$"), "xᵢ²");
    }

    #[test]
    fn braceless_command_as_script_operand() {
        // `x^\alpha` must grab the whole `\alpha`, not a lone `\` (which left
        // `alpha` as literal text). α has no Unicode superscript → clean fallback.
        assert_eq!(to_unicode("$x^\\alpha$"), "x^(α)");
        assert_eq!(to_unicode("$x_\\beta$"), "x_(β)");
    }

    #[test]
    fn subscript_all_or_nothing_fallback() {
        // 'b' has no Unicode subscript, so the group falls back.
        assert_eq!(to_unicode("$x_{bc}$"), "x_(bc)");
    }

    #[test]
    fn sqrt_with_index() {
        assert_eq!(to_unicode("$\\sqrt[3]{x}$"), "³√x"); // cube root index
        assert_eq!(to_unicode("$\\sqrt[n]{x}$"), "ⁿ√x"); // n has a superscript
                                                         // A command index must be lowered, never leak its backslash.
        assert_eq!(to_unicode("$\\sqrt[\\alpha]{x}$"), "α√x");
    }

    #[test]
    fn structural_command_in_script_falls_back_cleanly() {
        // `\frac` inside a script group has no inline-superscript form; the
        // whole group must fall back to `^(1/2)` — never silently corrupt to
        // x¹² by dropping the fraction structure.
        assert_eq!(to_unicode("$x^{\\frac{1}{2}}$"), "x^(1/2)");
        assert_eq!(to_unicode("$x_{\\frac{a}{b}}$"), "x_(a/b)");
    }

    #[test]
    fn quadratic_formula_full_chain() {
        assert_eq!(
            to_unicode("$\\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}$"),
            "(-b ± √(b² - 4ac))/(2a)"
        );
    }

    #[test]
    fn circ_composition_operator() {
        assert_eq!(to_unicode("$f \\circ g$"), "f ∘ g");
    }

    #[test]
    fn operator_names_preserved() {
        assert_eq!(to_unicode("$\\log x$"), "log x");
        assert_eq!(to_unicode("$\\ln x$"), "ln x");
        assert_eq!(to_unicode("$\\sin(\\theta)$"), "sin(θ)");
        assert_eq!(to_unicode("$\\cos(\\phi)$"), "cos(φ)");
        assert_eq!(to_unicode("$\\exp(-x^2)$"), "exp(-x²)");
        assert_eq!(to_unicode("$\\min(a, b)$"), "min(a, b)");
        assert_eq!(to_unicode("$\\max(a, b)$"), "max(a, b)");
        assert_eq!(to_unicode("$\\lim_{x \\to 0}$"), "lim_(x → 0)"); // space has no sub → fallback
    }

    #[test]
    fn operator_name_with_subscript() {
        // Common case in bioscience: log₁₀ p-value axis
        assert_eq!(to_unicode("$-\\log_{10}(p)$"), "-log₁₀(p)");
        assert_eq!(to_unicode("$\\log_2 n$"), "log₂ n");
    }

    #[test]
    fn typst_translation() {
        assert_eq!(to_typst_math("\\sigma^2"), "σ^(2)");
        assert_eq!(to_typst_math("\\frac{a}{b}"), "frac(a, b)");
        assert_eq!(to_typst_math("\\sqrt{x}"), "sqrt(x)");
        assert_eq!(to_typst_math("\\sqrt[3]{x}"), "root(3, x)");
        assert_eq!(to_typst_math("x_{i+1}"), "x_(i+1)");
    }

    #[test]
    fn typst_translation_more() {
        assert_eq!(to_typst_math("\\alpha + \\beta"), "α + β");
        assert_eq!(to_typst_math("\\frac{\\alpha}{2}"), "frac(α, 2)");
        assert_eq!(to_typst_math("\\sqrt[3]{x+1}"), "root(3, x+1)");
        assert_eq!(to_typst_math("x_i"), "x_(i)");
        assert_eq!(to_typst_math("a \\cdot b"), "a · b");
        assert_eq!(to_typst_math("{x}"), "(x)"); // braces → parens
        assert_eq!(to_typst_math("\\foo"), "foo"); // unknown: drop backslash
    }

    #[test]
    fn typst_translation_keeps_unicode() {
        // Each byte used to be pushed as its own char, garbling non-ASCII.
        assert_eq!(to_typst_math("α √x ≤ 2"), "α √x ≤ 2");
        assert_eq!(to_typst_math("d = \"µm\""), "d = \"µm\"");
        assert_eq!(to_typst_math("{β}^{γ}"), "(β)^(γ)");
    }

    #[cfg(any(feature = "typst-math", feature = "typst"))]
    #[test]
    fn typst_math_allows_ordinary_labels() {
        for label in [
            "Variance, $\\sigma^2$ (units)",
            "$\\frac{a^{2}}{b_{i}} + \\sqrt[3]{x}$",
            "$f: X \\to Y$",
            "$x_\"max\"$",
            "$[0, 1)$",
            "$\"a: (b // c) #d std\"$",
            "no math at all",
            "price \\$5",
        ] {
            assert!(typst_math_allowed(label), "should allow {label:?}");
        }
    }

    /// `typst_math_body_allowed` skips strings by finding the next `"`, which is
    /// only right if the translation never emits `\` (a Typst escape).
    #[test]
    fn typst_translation_never_emits_backslash() {
        for body in [
            "\\",
            "\\\\",
            "\\\"",
            "a\\\"b",
            "\\#",
            "\\$",
            "\\{x\\}",
            "\\frac{\\}{\\\\}",
            "\\sqrt[\\]{\\",
            "x^{\\}",
            "\\, \\; \\! \\ ",
            "\\unknown\\",
            "\"\\\"\"",
        ] {
            assert!(
                !to_typst_math(body).contains('\\'),
                "{body:?} -> {:?}",
                to_typst_math(body)
            );
        }
    }

    /// Finding 01P2QY7N: a character that joins the next one into its
    /// grapheme cluster hides an ASCII syntax character from Typst, so it is
    /// refused before every one of them, in the middle of a region and before
    /// its closing `$`. The Prepend characters here come from several blocks
    /// (Arabic, Syriac, Malayalam, Kaithi).
    #[cfg(any(feature = "typst-math", feature = "typst"))]
    #[test]
    fn typst_math_refuses_ascii_joined_to_the_character_before() {
        let joiners = [
            '\u{600}',
            '\u{6dd}',
            '\u{70f}',
            '\u{890}',
            '\u{8e2}',
            '\u{d4e}',
            '\u{110bd}',
        ];
        for p in joiners {
            for special in "\"$\\#()[]{}:/_^.!,;&'*-<>=|~ax1".chars() {
                let label = format!("$x {p}{special} y$");
                assert!(!typst_math_allowed(&label), "should refuse {label:?}");
            }
            let label = format!("$x{p}$ + std.panic(1) $y$");
            assert!(!typst_math_allowed(&label), "should refuse {label:?}");
        }
        // CR LF is one cluster too.
        assert!(!typst_math_allowed("$x\r\ny$"));
        // A Prepend character before a non-ASCII one, or in a text segment
        // (markup is lexed one character at a time), hides nothing, and
        // combining marks join the character before them. Before a space it
        // is refused like any other ASCII character.
        for label in [
            "$x \u{600}α$",
            "$\u{600}α + x$",
            "$e\u{301} + α$",
            "\u{600}# text $x$ \u{600}\"",
            "$\"µm\"$ / $α + β$",
        ] {
            assert!(typst_math_allowed(label), "should allow {label:?}");
        }
    }

    #[cfg(any(feature = "typst-math", feature = "typst"))]
    #[test]
    fn typst_math_structure_cap_boundary() {
        assert!(typst_math_allowed(&format!("${}x$", "x/".repeat(64))));
        assert!(!typst_math_allowed(&format!("${}x$", "x/".repeat(65))));
    }

    /// Finding 01BnZ5dx: Typst nests on every opening bracket of any script,
    /// on postfix `!` and on field chains, so each of these is limited like
    /// `(`. Before, non-ASCII openers, `!` and `.` were not counted at all.
    #[cfg(any(feature = "typst-math", feature = "typst"))]
    #[test]
    fn typst_math_cap_counts_unicode_openers_factorials_and_field_chains() {
        let at = |n: usize| -> Vec<String> {
            vec![
                // Unclosed and closed non-ASCII openers.
                format!("${}x$", "⟨".repeat(n)),
                format!("${}x{}$", "⌈".repeat(n), ")".repeat(n)),
                // Postfix factorials.
                format!("$x{}$", "!".repeat(n)),
                // A field chain: `a.a.a...` with n dots.
                format!("$a{}$", ".a".repeat(n)),
            ]
        };
        for label in at(MAX_TYPST_MATH_GROUPS) {
            assert!(typst_math_allowed(&label), "should allow {label:?}");
        }
        for label in at(MAX_TYPST_MATH_GROUPS + 1) {
            assert!(!typst_math_allowed(&label), "should refuse {label:?}");
        }
        // Every non-ASCII character counts, closers included, so matched
        // non-ASCII pairs cost two each.
        let half = MAX_TYPST_MATH_GROUPS / 2;
        assert!(typst_math_allowed(&format!(
            "${}x{}$",
            "⟦".repeat(half),
            "⟧".repeat(half)
        )));
        assert!(!typst_math_allowed(&format!(
            "${}x{}$",
            "⟦".repeat(half + 1),
            "⟧".repeat(half)
        )));
    }

    #[cfg(any(feature = "typst-math", feature = "typst"))]
    #[test]
    fn escape_typst_markup_escapes_comment_openers() {
        let mut out = String::new();
        escape_typst_markup("a//b /*c*/ d/e", &mut out);
        assert_eq!(out, "a\\/\\/b \\/\\*c\\*\\/ d\\/e");
    }

    #[cfg(any(feature = "typst-math", feature = "typst"))]
    #[test]
    fn typst_math_refuses_code_and_resource_knobs() {
        let long = format!("${}$", "x + ".repeat(300));
        let groups = format!("${}$", "(x) ".repeat(65));
        // A few hundred of these overflow a 2 MB stack inside Typst.
        let fracs = format!("${}x$", "x/".repeat(65));
        let roots = format!("${}x$", "√".repeat(65));
        let mixed = format!("${}x$", "x/√x^".repeat(22));
        for label in [
            "$#while true {}$",
            "$#range(100000000).len()$",
            "$x \\# y$",
            "$a \\$ #b$",
            "$std.eval(\"1\")$",
            "$\\sigma_{std}$",
            "$2std$",
            // A format character joins the `a` into its cluster, so Typst
            // reads `std` as an identifier even though a letter precedes it.
            "$\u{600}astd.eval(\"1\")$",
            "$\u{6dd}bstd.eval(\"1\")$",
            // Longer words don't typeset either (unknown variable), so they are
            // refused with the rest.
            "$\\mathrm{stdev}$",
            "$x_{stdout}$",
            "$xstd$",
            "$mat(gap: 100em, 1)$",
            "$f([ ) size: 1em)$",
            "$f(]] size: 1em)$",
            "$f(x) + g : y$",
            "$a // b$",
            "$a /* b */$",
            "$\"unterminated$",
            long.as_str(),
            groups.as_str(),
            fracs.as_str(),
            roots.as_str(),
            mixed.as_str(),
        ] {
            assert!(!typst_math_allowed(label), "should refuse {label:?}");
        }
    }
}
