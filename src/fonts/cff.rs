//! A work check for CFF (Type 2) charstrings in registered fonts.
//!
//! The PNG rasteriser (fontdue, through ttf-parser) outlines every glyph of a
//! font when it loads it, and the PDF backend outlines the glyphs it draws
//! (skrifa, through read-fonts) and walks their charstrings again when it
//! subsets the font (krilla's subsetter). None of them limit the total work:
//! a subroutine that calls the next one several times, ten levels deep, is
//! exponential in a few hundred bytes. This module runs every glyph's
//! charstring the way those interpreters do, counting each operand, operator
//! and call against the font file's step budget, and refuses what it can't
//! follow exactly.
//!
//! It follows read-fonts' control flow, which runs everything ttf-parser runs
//! and more: read-fonts carries on past unknown operators and after an
//! `endchar` inside a subroutine, where ttf-parser stops. The two count stems
//! the same way (`len / 2` at every stem and mask operator), so hint masks
//! have the same length. krilla's subsetter fixes the mask length at the first
//! hint mask and leaves the stack alone at later ones, so a glyph whose later
//! masks differ is run again with its rules. Limits on nesting depth and stack
//! size are those of the most permissive interpreter, so the check never stops
//! a glyph earlier than they would.
//!
//! Refused (the face draws as DejaVu Sans): CFF2 tables; a malformed header,
//! INDEX, DICT (or one that repeats an operator, as parsers keep different
//! copies) or FDSelect; `seac` (accented letters drawn from two other glyphs,
//! deprecated and not used by current fonts); a subroutine number that isn't
//! a plain integer operand; and the Type 1 operators read-fonts runs in CFF
//! (`callothersubr`, `setcurrentpoint`).

/// Deepest subroutine nesting followed. krilla's subsetter allows 64 levels,
/// ttf-parser and read-fonts 10.
const MAX_DEPTH: u32 = 64;

/// Most steps one glyph may take, in each reading. The largest glyph in the
/// Noto CJK fonts takes about 2,400. krilla's subsetter builds the glyph's
/// whole expanded program in memory, so this also bounds that.
pub const MAX_CHARSTRING_STEPS: u64 = 1 << 16;

/// Largest operand stack followed (CFF2's limit; CFF's is 48).
const MAX_STACK: usize = 513;

/// Why a face is refused, worded to follow "font family X".
pub(super) type Refusal = String;

/// Check every glyph of the CFF table `cff`, taking one step from `steps` per
/// operand, operator and subroutine call executed. `too_slow` gives the
/// refusal for an exhausted budget.
pub(super) fn charstrings_ok(
    cff: &[u8],
    steps: &mut u64,
    too_slow: &dyn Fn() -> Refusal,
) -> Result<(), Refusal> {
    let font =
        Font::parse(cff).map_err(|why| format!("has a CFF table kuva can't check ({why})"))?;
    let glyphs = font.char_strings.len();
    for g in 0..glyphs {
        let local = font.local_subrs(g);
        let cs = font.char_strings.get(g).unwrap_or(&[]);
        let mut run = Run::new(&font, local, steps, Dialect::Standard);
        run.exec(cs, 0).map_err(|e| e.refusal(too_slow))?;
        if run.subsetter_differs {
            let mut run = Run::new(&font, local, steps, Dialect::Subsetter);
            run.exec(cs, 0).map_err(|e| e.refusal(too_slow))?;
        }
    }
    Ok(())
}

/// A CFF INDEX: its elements' byte ranges within the table.
struct Index<'a> {
    data: &'a [u8],
    /// Element `i` is `data[offsets[i]..offsets[i + 1]]`.
    offsets: Vec<usize>,
}

impl<'a> Index<'a> {
    fn empty() -> Self {
        Index {
            data: &[],
            offsets: vec![0],
        }
    }

    fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    fn get(&self, i: usize) -> Option<&'a [u8]> {
        let (a, b) = (*self.offsets.get(i)?, *self.offsets.get(i + 1)?);
        self.data.get(a..b)
    }

    /// The INDEX at `at` in `table` (16-bit count, as in CFF), and where it
    /// ends. Refused unless the offset size is 1 to 4 and the offsets start at
    /// 1, never decrease and stay inside the table.
    fn parse(table: &'a [u8], at: usize) -> Result<(Self, usize), &'static str> {
        let count = usize::from(be16(table, at).ok_or("an INDEX past the end")?);
        if count == 0 {
            return Ok((Index::empty(), at + 2));
        }
        let off_size = usize::from(*table.get(at + 2).ok_or("an INDEX past the end")?);
        if !(1..=4).contains(&off_size) {
            return Err("an INDEX offset size outside 1 to 4");
        }
        let offs_at = at + 3;
        let data_at = offs_at + (count + 1) * off_size;
        let mut offsets = Vec::with_capacity(count + 1);
        for i in 0..=count {
            let o = offs_at + i * off_size;
            let bytes = table.get(o..o + off_size).ok_or("an INDEX past the end")?;
            let v = bytes
                .iter()
                .fold(0usize, |acc, &b| (acc << 8) | usize::from(b));
            if v == 0 || offsets.last().is_some_and(|&last| v - 1 < last) {
                return Err("INDEX offsets out of order");
            }
            offsets.push(v - 1);
        }
        let end = data_at + offsets[count];
        let data = table.get(data_at..end).ok_or("an INDEX past the end")?;
        if offsets[0] != 0 {
            return Err("an INDEX whose first offset isn't 1");
        }
        Ok((Index { data, offsets }, end))
    }
}

fn be16(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|x| u16::from_be_bytes([x[0], x[1]]))
}

/// The operators of a DICT that this check reads, each with its operands.
/// Refused if an operator appears twice: ttf-parser keeps the last copy of
/// most top DICT entries but the first `Private` in a font DICT.
fn parse_dict(data: &[u8]) -> Result<Vec<(u16, Vec<f64>)>, &'static str> {
    let mut out: Vec<(u16, Vec<f64>)> = Vec::new();
    let mut operands = Vec::new();
    let mut i = 0;
    let byte = |i: usize| data.get(i).copied().ok_or("a DICT past its end");
    while i < data.len() {
        let b0 = data[i];
        i += 1;
        match b0 {
            0..=21 => {
                let op = if b0 == 12 {
                    let b1 = byte(i)?;
                    i += 1;
                    1200 + u16::from(b1)
                } else {
                    u16::from(b0)
                };
                if out.iter().any(|(o, _)| *o == op) {
                    return Err("a DICT that repeats an operator");
                }
                out.push((op, std::mem::take(&mut operands)));
            }
            28 => {
                let v = i16::from_be_bytes([byte(i)?, byte(i + 1)?]);
                i += 2;
                operands.push(f64::from(v));
            }
            29 => {
                let v = i32::from_be_bytes([byte(i)?, byte(i + 1)?, byte(i + 2)?, byte(i + 3)?]);
                i += 4;
                operands.push(f64::from(v));
            }
            30 => {
                // A real number: nibbles up to an 0xF nibble. Its value isn't
                // needed (no offset is a real), only where it ends.
                loop {
                    let b = byte(i)?;
                    i += 1;
                    if b >> 4 == 0xF || b & 0xF == 0xF {
                        break;
                    }
                }
                operands.push(f64::NAN);
            }
            32..=246 => operands.push(f64::from(i32::from(b0) - 139)),
            247..=250 => {
                let v = (i32::from(b0) - 247) * 256 + i32::from(byte(i)?) + 108;
                i += 1;
                operands.push(f64::from(v));
            }
            251..=254 => {
                let v = -(i32::from(b0) - 251) * 256 - i32::from(byte(i)?) - 108;
                i += 1;
                operands.push(f64::from(v));
            }
            _ => return Err("a reserved byte in a DICT"),
        }
        if operands.len() > 48 {
            return Err("a DICT entry with more than 48 operands");
        }
    }
    Ok(out)
}

/// The operands of `op` in `dict`, if present.
fn entry(dict: &[(u16, Vec<f64>)], op: u16) -> Option<&[f64]> {
    dict.iter().find(|(o, _)| *o == op).map(|(_, v)| &v[..])
}

/// A non-negative integer offset or size.
fn offset(v: f64) -> Result<usize, &'static str> {
    if v.is_finite() && v >= 0.0 && v.fract() == 0.0 && v <= f64::from(u32::MAX) {
        Ok(v as usize)
    } else {
        Err("a DICT offset that isn't a non-negative integer")
    }
}

const CHAR_STRINGS: u16 = 17;
const PRIVATE: u16 = 18;
const SUBRS: u16 = 19;
const CHARSTRING_TYPE: u16 = 1206;
const ROS: u16 = 1230;
const FD_ARRAY: u16 = 1236;
const FD_SELECT: u16 = 1237;

struct Font<'a> {
    global_subrs: Index<'a>,
    char_strings: Index<'a>,
    /// One per font DICT (one for a name-keyed font); `None` without Subrs.
    local_subrs: Vec<Option<Index<'a>>>,
    /// The font DICT of each glyph (all 0 for a name-keyed font).
    fd_of_glyph: Vec<u8>,
}

impl<'a> Font<'a> {
    fn parse(t: &'a [u8]) -> Result<Self, &'static str> {
        let major = *t.first().ok_or("a short header")?;
        if major != 1 {
            return Err("not CFF version 1");
        }
        let header_size = usize::from(*t.get(2).ok_or("a short header")?);
        if header_size < 4 {
            return Err("a short header");
        }
        let (_names, at) = Index::parse(t, header_size)?;
        let (top_dicts, at) = Index::parse(t, at)?;
        let (_strings, at) = Index::parse(t, at)?;
        let (global_subrs, _) = Index::parse(t, at)?;
        if top_dicts.len() != 1 {
            return Err("not exactly one font");
        }
        let top = parse_dict(top_dicts.get(0).ok_or("no top DICT")?)?;
        if let Some(kind) = entry(&top, CHARSTRING_TYPE) {
            if kind != [2.0] {
                return Err("charstrings that aren't Type 2");
            }
        }
        let cs_at = offset(
            *entry(&top, CHAR_STRINGS)
                .and_then(|v| v.last())
                .ok_or("no CharStrings")?,
        )?;
        let (char_strings, _) = Index::parse(t, cs_at)?;
        let glyphs = char_strings.len();
        if glyphs == 0 || glyphs > usize::from(u16::MAX) {
            return Err("no glyphs, or more than 65,535");
        }
        let private_subrs = |dict: &[(u16, Vec<f64>)]| -> Result<Option<Index<'a>>, &'static str> {
            let Some(p) = entry(dict, PRIVATE) else {
                return Ok(None);
            };
            let [size, at] = p else {
                return Err("a Private entry without a size and offset");
            };
            let (size, at) = (offset(*size)?, offset(*at)?);
            let private = t.get(at..at + size).ok_or("a Private DICT past the end")?;
            let private = parse_dict(private)?;
            match entry(&private, SUBRS) {
                Some([rel]) => Ok(Some(Index::parse(t, at + offset(*rel)?)?.0)),
                Some(_) => Err("a Subrs entry without one offset"),
                None => Ok(None),
            }
        };
        let (local_subrs, fd_of_glyph) = if entry(&top, ROS).is_some() {
            let fd_at = offset(
                *entry(&top, FD_ARRAY)
                    .and_then(|v| v.last())
                    .ok_or("no FDArray")?,
            )?;
            let sel_at = offset(
                *entry(&top, FD_SELECT)
                    .and_then(|v| v.last())
                    .ok_or("no FDSelect")?,
            )?;
            let (fds, _) = Index::parse(t, fd_at)?;
            if fds.len() == 0 || fds.len() > 256 {
                return Err("an FDArray with no font DICTs, or more than 256");
            }
            let mut subrs = Vec::with_capacity(fds.len());
            for i in 0..fds.len() {
                subrs.push(private_subrs(&parse_dict(fds.get(i).unwrap_or(&[]))?)?);
            }
            (subrs, fd_select(t, sel_at, glyphs, fds.len())?)
        } else {
            (vec![private_subrs(&top)?], vec![0; glyphs])
        };
        Ok(Font {
            global_subrs,
            char_strings,
            local_subrs,
            fd_of_glyph,
        })
    }

    fn local_subrs(&self, glyph: usize) -> Option<&Index<'a>> {
        let fd = usize::from(*self.fd_of_glyph.get(glyph)?);
        self.local_subrs.get(fd)?.as_ref()
    }
}

/// The font DICT of each glyph from the FDSelect at `at` (format 0 or 3).
/// Refused unless format 3's ranges start at glyph 0, increase, and end at
/// the glyph count, and every font DICT number exists.
fn fd_select(t: &[u8], at: usize, glyphs: usize, fds: usize) -> Result<Vec<u8>, &'static str> {
    let short = "an FDSelect past the end";
    let format = *t.get(at).ok_or(short)?;
    let out: Vec<u8> = match format {
        0 => t.get(at + 1..at + 1 + glyphs).ok_or(short)?.to_vec(),
        3 => {
            let n = usize::from(be16(t, at + 1).ok_or(short)?);
            let mut out = Vec::with_capacity(glyphs);
            let first = |i: usize| be16(t, at + 3 + 3 * i).map(usize::from).ok_or(short);
            if n == 0 || first(0)? != 0 {
                return Err("FDSelect ranges that don't start at glyph 0");
            }
            for i in 0..n {
                let (start, end) = (first(i)?, first(i + 1)?);
                let fd = *t.get(at + 3 + 3 * i + 2).ok_or(short)?;
                if end <= start || end > glyphs {
                    return Err("FDSelect ranges out of order");
                }
                out.resize(end, fd);
            }
            if out.len() != glyphs {
                return Err("FDSelect ranges that don't cover every glyph");
            }
            out
        }
        _ => return Err("an FDSelect format other than 0 or 3"),
    };
    if out.iter().any(|&fd| usize::from(fd) >= fds) {
        return Err("an FDSelect entry past the FDArray");
    }
    Ok(out)
}

/// The subroutine bias for an INDEX of `n` subroutines.
fn bias(n: usize) -> i64 {
    if n < 1240 {
        107
    } else if n < 33900 {
        1131
    } else {
        32768
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dialect {
    /// read-fonts, which also covers ttf-parser.
    Standard,
    /// krilla's subsetter.
    Subsetter,
}

/// An operand: an integer from the charstring, or anything else (a 16.16
/// number or a computed value), which can't be a subroutine number.
#[derive(Clone, Copy)]
enum Val {
    Int(i64),
    Other,
}

/// How executing a charstring ended, other than by an error.
enum Flow {
    /// Back to the caller, which carries on.
    Return,
    /// The glyph is finished (the subsetter's `endchar`).
    End,
}

enum Stop {
    /// An interpreter would stop here too; the glyph is done.
    Glyph,
    Refuse(Refusal),
    Budget,
}

impl Stop {
    fn refusal(self, too_slow: &dyn Fn() -> Refusal) -> Refusal {
        match self {
            Stop::Glyph => unreachable!("handled in exec"),
            Stop::Refuse(r) => r,
            Stop::Budget => too_slow(),
        }
    }
}

struct Run<'f, 'a, 's> {
    font: &'f Font<'a>,
    local: Option<&'f Index<'a>>,
    steps: &'s mut u64,
    dialect: Dialect,
    stack: Vec<Val>,
    /// Steps this glyph may still take ([`MAX_CHARSTRING_STEPS`]).
    glyph_steps: u64,
    stems: usize,
    /// The subsetter's mask length, set at the first hint mask.
    mask_bytes: Option<usize>,
    /// Standard run only: a later hint mask had a different length or found
    /// operands on the stack, so the subsetter would read the glyph
    /// differently.
    subsetter_differs: bool,
}

impl<'f, 'a, 's> Run<'f, 'a, 's> {
    fn new(
        font: &'f Font<'a>,
        local: Option<&'f Index<'a>>,
        steps: &'s mut u64,
        dialect: Dialect,
    ) -> Self {
        Run {
            font,
            local,
            steps,
            dialect,
            stack: Vec::new(),
            glyph_steps: MAX_CHARSTRING_STEPS,
            stems: 0,
            mask_bytes: None,
            subsetter_differs: false,
        }
    }

    /// Run a glyph's charstring. An error that ends the glyph in the
    /// interpreters too is not a refusal.
    fn exec(&mut self, cs: &[u8], depth: u32) -> Result<(), Stop> {
        match self.charstring(cs, depth) {
            Ok(_) | Err(Stop::Glyph) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Take one step from the file's budget and the glyph's.
    fn step(&mut self) -> Result<(), Stop> {
        *self.steps = self.steps.checked_sub(1).ok_or(Stop::Budget)?;
        self.glyph_steps = self.glyph_steps.checked_sub(1).ok_or_else(|| {
            Stop::Refuse(format!(
                "has a CFF glyph that takes more than {MAX_CHARSTRING_STEPS} steps to draw"
            ))
        })?;
        Ok(())
    }

    fn push(&mut self, v: Val) -> Result<(), Stop> {
        if self.stack.len() >= MAX_STACK {
            return Err(Stop::Glyph);
        }
        self.stack.push(v);
        Ok(())
    }

    fn charstring(&mut self, cs: &[u8], depth: u32) -> Result<Flow, Stop> {
        let standard = self.dialect == Dialect::Standard;
        let mut i = 0;
        let byte = |i: usize| cs.get(i).copied().ok_or(Stop::Glyph);
        while i < cs.len() {
            self.step()?;
            let b0 = cs[i];
            i += 1;
            match b0 {
                28 => {
                    let v = i16::from_be_bytes([byte(i)?, byte(i + 1)?]);
                    i += 2;
                    self.push(Val::Int(i64::from(v)))?;
                }
                32..=246 => self.push(Val::Int(i64::from(b0) - 139))?,
                247..=250 => {
                    let v = (i64::from(b0) - 247) * 256 + i64::from(byte(i)?) + 108;
                    i += 1;
                    self.push(Val::Int(v))?;
                }
                251..=254 => {
                    let v = -(i64::from(b0) - 251) * 256 - i64::from(byte(i)?) - 108;
                    i += 1;
                    self.push(Val::Int(v))?;
                }
                255 => {
                    if cs.len() < i + 4 {
                        return Err(Stop::Glyph);
                    }
                    i += 4;
                    self.push(Val::Other)?;
                }
                // Stem hints.
                1 | 3 | 18 | 23 => {
                    self.stems += self.stack.len() / 2;
                    self.stack.clear();
                }
                // Hint and counter masks.
                19 | 20 => {
                    let n = match (self.dialect, self.mask_bytes) {
                        (Dialect::Subsetter, Some(n)) => n,
                        _ => {
                            let had_args = !self.stack.is_empty();
                            self.stems += self.stack.len() / 2;
                            self.stack.clear();
                            let n = self.stems.div_ceil(8);
                            match self.mask_bytes {
                                None => self.mask_bytes = Some(n),
                                Some(first) if first != n || had_args => {
                                    self.subsetter_differs = true
                                }
                                Some(_) => {}
                            }
                            n
                        }
                    };
                    if cs.len() < i + n {
                        // ttf-parser skips past the end and returns to the
                        // caller; read-fonts and the subsetter stop.
                        return Ok(Flow::Return);
                    }
                    i += n;
                }
                // Subroutine calls.
                10 | 29 => {
                    let subrs = if b0 == 10 {
                        self.local.ok_or(Stop::Glyph)?
                    } else {
                        &self.font.global_subrs
                    };
                    let index = match self.stack.pop().ok_or(Stop::Glyph)? {
                        Val::Int(v) => v + bias(subrs.len()),
                        Val::Other => {
                            return Err(Stop::Refuse(
                                "has CFF glyphs that call a subroutine by a computed number".into(),
                            ))
                        }
                    };
                    let sub = usize::try_from(index)
                        .ok()
                        .and_then(|i| subrs.get(i))
                        .ok_or(Stop::Glyph)?;
                    if depth >= MAX_DEPTH {
                        return Err(Stop::Glyph);
                    }
                    self.step()?;
                    if let Flow::End = self.charstring(sub, depth + 1)? {
                        return Ok(Flow::End);
                    }
                }
                11 => return Ok(Flow::Return),
                14 => {
                    // endchar. With four operands (five with a width) it is
                    // seac to ttf-parser, and read-fonts treats two or more
                    // as seac. The subsetter stops at four or more.
                    if standard {
                        if self.stack.len() >= 2 {
                            return Err(Stop::Refuse(seac()));
                        }
                        // read-fonts returns to the caller, which carries on.
                        self.stack.clear();
                        return Ok(Flow::Return);
                    }
                    if self.stack.len() >= 4 {
                        return Err(Stop::Glyph);
                    }
                    return Ok(Flow::End);
                }
                12 => {
                    let b1 = byte(i)?;
                    i += 1;
                    match b1 {
                        // Flex.
                        34..=37 => self.stack.clear(),
                        _ if !standard => return Err(Stop::Glyph),
                        // dotsection, pop: nothing.
                        0 | 17 => {}
                        // hstem3, vstem3.
                        1 | 2 => self.stack.clear(),
                        6 => return Err(Stop::Refuse(seac())),
                        // sbw: Type 1 only.
                        7 => {}
                        // div.
                        12 => {
                            if self.stack.len() < 2 {
                                return Err(Stop::Glyph);
                            }
                            self.stack.truncate(self.stack.len() - 2);
                            self.push(Val::Other)?;
                        }
                        16 | 33 => {
                            return Err(Stop::Refuse(
                                "has CFF glyphs with Type 1 operators kuva doesn't check".into(),
                            ))
                        }
                        // Unknown: read-fonts clears the stack and carries on.
                        _ => self.stack.clear(),
                    }
                }
                // Path operators.
                4..=8 | 21 | 22 | 24..=27 | 30 | 31 => self.stack.clear(),
                // hsbw: Type 1 only.
                13 if standard => {}
                // vsindex, blend: CFF2 only; both interpreters stop in CFF.
                15 | 16 => return Err(Stop::Glyph),
                _ if !standard => return Err(Stop::Glyph),
                // Unknown: read-fonts clears the stack and carries on.
                _ => self.stack.clear(),
            }
        }
        Ok(Flow::Return)
    }
}

fn seac() -> Refusal {
    "has CFF glyphs built with seac (an accented letter drawn from two other glyphs), \
     which kuva doesn't check"
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::text_metrics::test_font::{cff_font, cff_table, cs_call, cs_int, cs_square};

    /// Check `table` with a budget of 2^20 steps (the crafted fonts here
    /// need billions), returning the steps taken or the refusal.
    fn check(table: &[u8]) -> Result<u64, Refusal> {
        let mut steps = 1u64 << 20;
        charstrings_ok(table, &mut steps, &|| "too slow".into())?;
        Ok((1 << 20) - steps)
    }

    /// The refusal for a glyph over [`MAX_CHARSTRING_STEPS`].
    fn assert_too_big(result: Result<u64, Refusal>) {
        let err = result.unwrap_err();
        assert!(err.contains("steps to draw"), "{err}");
    }

    /// The `CFF ` table of a font from [`cff_font`], as ttf-parser finds it.
    fn table_of(font: &[u8]) -> Vec<u8> {
        let face = ttf_parser::Face::parse(font, 0).unwrap();
        face.raw_face()
            .table(ttf_parser::Tag::from_bytes(b"CFF "))
            .unwrap()
            .to_vec()
    }

    /// Ten levels of subroutines, each calling the next `fan_out` times.
    /// Subroutine 0 draws a square without `endchar`.
    fn nested_subrs(fan_out: usize, op: u8) -> Vec<Vec<u8>> {
        let mut subrs = vec![{
            let mut s = cs_square(300);
            s.pop(); // no endchar
            s.push(11); // return
            s
        }];
        for level in 1..=9 {
            let mut s = Vec::new();
            for _ in 0..fan_out {
                s.extend(cs_call(level - 1, 10, op));
            }
            s.push(11);
            subrs.push(s);
        }
        subrs
    }

    fn calling(index: usize, count: usize, op: u8) -> Vec<u8> {
        let mut g = cs_call(index, count, op);
        g.push(14);
        g
    }

    #[test]
    fn ordinary_charstrings_pass_and_ttf_parser_draws_them() {
        let subrs = nested_subrs(2, 29);
        let font = cff_font("Kuva Cff Ok", &[vec![14], calling(9, 10, 29)], &subrs, &[]);
        let face = ttf_parser::Face::parse(&font, 0).unwrap();
        assert!(face
            .outline_glyph(ttf_parser::GlyphId(1), &mut Nothing)
            .is_some());
        // 2^9 squares of 10 tokens, plus the calls.
        let steps = check(&table_of(&font)).unwrap();
        assert!((512 * 10..512 * 20).contains(&steps), "{steps}");
    }

    struct Nothing;
    impl ttf_parser::OutlineBuilder for Nothing {
        fn move_to(&mut self, _: f32, _: f32) {}
        fn line_to(&mut self, _: f32, _: f32) {}
        fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
        fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
        fn close(&mut self) {}
    }

    /// Finding 018AZmvj: 16 calls per level over ten levels is 16^9 squares,
    /// which ttf-parser's nesting limit allows.
    #[test]
    fn exponential_subroutines_run_out_of_steps() {
        for op in [29, 10] {
            let subrs = nested_subrs(16, op);
            let (global, local) = if op == 29 {
                (&subrs[..], &[][..])
            } else {
                (&[][..], &subrs[..])
            };
            let table = cff_table(&[vec![14], calling(9, 10, op)], global, local, &[]);
            assert_too_big(check(&table));
        }
    }

    /// Glyphs under the per-glyph limit still share the file's budget: 80
    /// glyphs of 4^5 squares (about 16,000 steps each) need more than the
    /// 2^20 the tests allow.
    #[test]
    fn many_glyphs_under_the_glyph_limit_share_the_file_budget() {
        let subrs = nested_subrs(4, 29);
        let glyph = calling(5, 10, 29);
        let one = check(&cff_table(&[vec![14], glyph.clone()], &subrs, &[], &[])).unwrap();
        assert!((12_000..20_000).contains(&one), "{one}");
        let mut glyphs = vec![vec![14]];
        glyphs.extend(std::iter::repeat_n(glyph, 80));
        assert_eq!(
            check(&cff_table(&glyphs, &subrs, &[], &[])).unwrap_err(),
            "too slow"
        );
    }

    /// A subroutine number made by `div` (read-fonts runs it) is refused.
    #[test]
    fn computed_subroutine_numbers_are_refused() {
        let subrs = nested_subrs(2, 29);
        let mut g = cs_int(-200);
        g.extend(cs_int(2));
        g.extend([12, 12, 29, 14]); // div callgsubr endchar
        let err = check(&cff_table(&[vec![14], g], &subrs, &[], &[])).unwrap_err();
        assert!(err.contains("computed number"), "{err}");
    }

    #[test]
    fn seac_is_refused() {
        let mut g = Vec::new();
        for v in [0, 0, 65, 66] {
            g.extend(cs_int(v));
        }
        g.push(14);
        let err = check(&cff_table(&[vec![14], g], &[], &[], &[])).unwrap_err();
        assert!(err.contains("seac"), "{err}");
    }

    /// Nine stems make a two-byte hint mask. The mask bytes here are a call
    /// to the exponential subroutine, so reading one byte too few runs it.
    #[test]
    fn hint_mask_bytes_are_skipped_by_the_stem_count() {
        let subrs = nested_subrs(16, 29);
        let call = cs_call(9, 10, 29);
        assert_eq!(call.len(), 2);
        let mut g = Vec::new();
        for i in 0..18 {
            g.extend(cs_int(10 + i));
        }
        g.push(1); // hstem: 9 stems
        g.push(19); // hintmask
        g.push(0xFF); // first mask byte
        g.extend(&call); // second mask byte, then callgsubr
                         // The callgsubr finds an empty stack, which stops the glyph.
        check(&cff_table(&[vec![14], g.clone()], &subrs, &[], &[])).unwrap();
        // With eight stems the mask is one byte and the call runs.
        g.drain(0..2);
        assert_too_big(check(&cff_table(&[vec![14], g], &subrs, &[], &[])));
    }

    /// krilla's subsetter fixes the mask length at the first hint mask and
    /// leaves the stack alone at later ones. Here the second mask adds eight
    /// implicit stems (two bytes to read-fonts, one to the subsetter), and its
    /// second byte is `callgsubr`, which the subsetter runs with the last
    /// stem operand as the subroutine number.
    #[test]
    fn later_hint_masks_are_read_as_the_subsetter_reads_them() {
        let subrs = nested_subrs(16, 29);
        let mut g = Vec::new();
        for i in 0..16 {
            g.extend(cs_int(10 + i));
        }
        g.push(1); // hstem: 8 stems
        g.extend([19, 0xFF]); // hintmask, one byte
        for _ in 0..15 {
            g.extend(cs_int(5));
        }
        g.extend(cs_int(9 - 107)); // the exponential subroutine's number
        g.extend([19, 0xFF, 29]); // hintmask: 16 stems, two bytes to read-fonts
        g.extend(cs_square(200));
        assert_too_big(check(&cff_table(&[vec![14], g], &subrs, &[], &[])));
    }

    /// read-fonts returns from a subroutine's `endchar` to the caller, which
    /// carries on (ttf-parser stops), so what follows is checked.
    #[test]
    fn code_after_an_endchar_in_a_subroutine_is_checked() {
        let mut subrs = nested_subrs(16, 29);
        subrs.push(vec![14]); // subroutine 10: endchar
        let mut g = cs_call(10, 11, 29);
        g.extend(cs_call(9, 11, 29));
        g.push(14);
        assert_too_big(check(&cff_table(&[vec![14], g], &subrs, &[], &[])));
    }

    /// read-fonts clears the stack at an unknown operator and carries on
    /// (ttf-parser stops), so what follows is checked.
    #[test]
    fn code_after_an_unknown_operator_is_checked() {
        let subrs = nested_subrs(16, 29);
        let mut g = vec![0]; // reserved operator
        g.extend(cs_call(9, 10, 29));
        g.push(14);
        assert_too_big(check(&cff_table(&[vec![14], g], &subrs, &[], &[])));
    }

    /// krilla's subsetter follows 64 levels of subroutines (ttf-parser and
    /// read-fonts 10): 30 levels of two calls each is 2^30 for it alone.
    #[test]
    fn nesting_past_ten_levels_is_followed() {
        let count = 31;
        let mut subrs = vec![{
            let mut s = cs_square(300);
            s.pop();
            s.push(11);
            s
        }];
        for level in 1..count {
            let mut s = cs_call(level - 1, count, 29);
            s.extend(cs_call(level - 1, count, 29));
            s.push(11);
            subrs.push(s);
        }
        let mut g = cs_call(count - 1, count, 29);
        g.push(14);
        assert_too_big(check(&cff_table(&[vec![14], g], &subrs, &[], &[])));
    }

    #[test]
    fn a_repeated_top_dict_operator_is_refused() {
        let mut extra = vec![29];
        extra.extend(0i32.to_be_bytes());
        extra.push(17); // a second CharStrings
        let err = check(&cff_table(&[vec![14], cs_square(100)], &[], &[], &extra)).unwrap_err();
        assert!(err.contains("repeats an operator"), "{err}");
    }

    #[test]
    fn indexes_with_offsets_out_of_order_are_refused() {
        // count 2, offset size 1, offsets 1, 3, 2.
        let t = [0, 2, 1, 1, 3, 2, 0, 0];
        assert!(Index::parse(&t, 0).is_err());
        let t = [0, 2, 1, 1, 2, 3, 0, 0];
        assert_eq!(Index::parse(&t, 0).unwrap().0.len(), 2);
        // Offset size 5, and a first offset of 2.
        assert!(Index::parse(&[0, 1, 5, 0, 0, 0, 0, 1], 0).is_err());
        assert!(Index::parse(&[0, 1, 1, 2, 3, 0, 0], 0).is_err());
    }

    #[test]
    fn fd_select_must_cover_every_glyph_once() {
        // Format 3, 5 glyphs: [0, 2) -> 0, [2, 5) -> 1.
        let ok = [3, 0, 2, 0, 0, 0, 0, 2, 1, 0, 5];
        assert_eq!(fd_select(&ok, 0, 5, 2).unwrap(), vec![0, 0, 1, 1, 1]);
        let mut bad = ok;
        bad[4] = 1; // first range starts at 1
        assert!(fd_select(&bad, 0, 5, 2).is_err());
        let mut bad = ok;
        bad[10] = 4; // sentinel short of the glyph count
        assert!(fd_select(&bad, 0, 5, 2).is_err());
        let mut bad = ok;
        bad[7] = 0; // second range at glyph 0 again
        assert!(fd_select(&bad, 0, 5, 2).is_err());
        assert!(fd_select(&ok, 0, 5, 1).is_err(), "font DICT 1 of 1");
        assert_eq!(fd_select(&[0, 1, 0, 1], 0, 3, 2).unwrap(), vec![1, 0, 1]);
    }
}
