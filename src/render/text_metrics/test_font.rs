//! Builds minimal TrueType fonts for tests: just the tables ttf-parser and
//! the font registry need, with a caller-supplied `cmap`.
#![allow(dead_code)]

fn be16(v: u16) -> [u8; 2] {
    v.to_be_bytes()
}
fn be32(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}

/// A minimal TrueType font: `head`, `hhea`, `maxp`, `hmtx`, `name` (family
/// `family`) and the given `cmap`. Two glyphs, both 500 units wide.
pub fn font(family: &str, cmap: Vec<u8>) -> Vec<u8> {
    font_with_advances(family, cmap, &[500, 500])
}

/// [`font`] with one glyph per entry of `advances`, in font units.
pub fn font_with_advances(family: &str, cmap: Vec<u8>, advances: &[u16]) -> Vec<u8> {
    font_parts(family, cmap, advances, 0)
}

/// [`font`] whose `name` table is followed by `name_padding` zero bytes, so
/// reading it costs that much more.
pub fn font_with_name_padding(family: &str, name_padding: usize) -> Vec<u8> {
    font_parts(
        family,
        cmap(1, format12(&[(0x41, 0x5A, 1)])),
        &[500, 500],
        name_padding,
    )
}

fn font_parts(family: &str, cmap: Vec<u8>, advances: &[u16], name_padding: usize) -> Vec<u8> {
    font_spec(
        family,
        cmap,
        &Spec {
            advances: advances.to_vec(),
            name_padding,
            ..Spec::default()
        },
    )
}

/// What [`font_spec`] builds beyond the family name and `cmap`.
pub struct Spec {
    pub units_per_em: u16,
    /// Ascender, descender and line gap in `hhea`.
    pub vmetrics: (i16, i16, i16),
    /// One glyph per entry, in font units.
    pub advances: Vec<u16>,
    pub name_padding: usize,
    /// When set, adds `glyf` and `loca` tables in which glyph 1 is a square
    /// of this many font units (glyph 0 stays empty).
    pub square: Option<i16>,
    /// Points the square glyph declares (at least 4). Points after the four
    /// corners repeat the last corner, with no coordinate bytes.
    pub square_points: u16,
    /// With `square`: composite glyphs numbered from 2, each listing the glyphs
    /// it is built from. `advances` must have an entry for each.
    pub composites: Vec<Vec<u16>>,
    /// Writes one component record of a composite glyph: the part's glyph id
    /// and whether it is the glyph's last part. Must write an even number of
    /// bytes (the short `loca` stores offsets / 2).
    pub component_record: fn(part: u16, last: bool) -> Vec<u8>,
    /// Copies of the family-name record added to the `name` table, all
    /// pointing at the same string.
    pub extra_family_records: u16,
    /// Extra tables (such as a `CFF ` table from [`cff_table`]), added in tag
    /// order. A `CFF ` table makes the font an `OTTO` (CFF-flavoured) font;
    /// leave `square` unset then.
    pub extra_tables: Vec<([u8; 4], Vec<u8>)>,
}

impl Default for Spec {
    fn default() -> Self {
        Spec {
            units_per_em: 1000,
            vmetrics: (800, -200, 0),
            advances: vec![500, 500],
            name_padding: 0,
            square: None,
            square_points: 4,
            composites: Vec::new(),
            component_record: xy_offset_record,
            extra_family_records: 0,
            extra_tables: Vec::new(),
        }
    }
}

/// The usual component record: byte x/y offsets of zero, more components
/// unless last.
pub fn xy_offset_record(part: u16, last: bool) -> Vec<u8> {
    let more = if last { 0 } else { 0x0020 };
    let mut r = Vec::new();
    r.extend(be16(0x0002 | more));
    r.extend(be16(part));
    r.extend([0, 0]); // x and y offsets
    r
}

/// A component record with ARGS_ARE_XY_VALUES (0x0002) clear and no argument
/// bytes: 4 bytes, as ttf-parser reads it. read-fonts reads two argument
/// bytes after the glyph id, which here are the next record's flags, so it
/// reads the next record's glyph id as flags and its flags as a glyph id.
pub fn point_match_record(part: u16, last: bool) -> Vec<u8> {
    let more = if last { 0 } else { 0x0020 };
    let mut r = Vec::new();
    r.extend(be16(more));
    r.extend(be16(part));
    r
}

/// A component record with ARGS_ARE_XY_VALUES (0x0002) clear and two zero
/// argument bytes: 6 bytes, as read-fonts reads it. ttf-parser reads no
/// argument bytes, so it takes the zeros as flags with no more components,
/// and the next record's flags as a glyph id.
pub fn point_args_record(part: u16, last: bool) -> Vec<u8> {
    let mut r = point_match_record(part, last);
    r.extend([0, 0]);
    r
}

/// A component record with the scale (0x0008) and 2x2 (0x0080) flags both
/// set, 14 bytes as ttf-parser reads it (2x2 first). read-fonts tests the
/// scale flag first and reads 8 bytes, then takes the 2x2's second value
/// (zero: no more components) as flags and its third (255) as a glyph id.
pub fn two_scale_record(part: u16, last: bool) -> Vec<u8> {
    let more = if last { 0 } else { 0x0020 };
    let mut r = Vec::new();
    r.extend(be16(0x0002 | 0x0008 | 0x0080 | more));
    r.extend(be16(part));
    r.extend([0, 0]); // x and y offsets
    for v in [0x4000, 0, 0x00FF, 0x4000] {
        r.extend(be16(v)); // 2x2 transform, F2Dot14
    }
    r
}

/// A component record pointing at glyph 0xFFFF, which no font has (the
/// glyph count is 16 bits, so the last id is at most 0xFFFE): it adds
/// nothing to the outline.
pub fn out_of_range_record(_part: u16, last: bool) -> Vec<u8> {
    xy_offset_record(0xFFFF, last)
}

/// The table records of a font's directory: (record offset, tag).
pub fn table_records(font: &[u8]) -> Vec<(usize, [u8; 4])> {
    let n = usize::from(u16::from_be_bytes([font[4], font[5]]));
    (0..n)
        .map(|i| {
            let at = 12 + 16 * i;
            (at, font[at..at + 4].try_into().unwrap())
        })
        .collect()
}

/// `font` with the record for `tag` moved to the end of the table
/// directory, so the directory is no longer sorted by tag. The tables stay
/// where they are.
pub fn move_record_to_end(font: &[u8], tag: &[u8; 4]) -> Vec<u8> {
    let records = table_records(font);
    let (at, _) = *records.iter().find(|(_, t)| t == tag).expect("tag");
    let end = 12 + 16 * records.len();
    let mut out = font.to_vec();
    let record = font[at..at + 16].to_vec();
    out.copy_within(at + 16..end, at);
    out[end - 16..end].copy_from_slice(&record);
    out
}

/// Where the table `tag` starts in `font`.
pub fn table_offset(font: &[u8], tag: &[u8; 4]) -> usize {
    let (at, _) = *table_records(font)
        .iter()
        .find(|(_, t)| t == tag)
        .expect("tag");
    u32::from_be_bytes(font[at + 8..at + 12].try_into().unwrap()) as usize
}

/// `font` (from [`font_spec`], short `loca`, composite glyph 2) with every
/// even glyph from 2 up pointing at glyph 2's data, and every odd one empty
/// (its range runs backwards). The glyph ranges overlap, which the OpenType
/// spec forbids but parsers accept.
pub fn overlap_glyph_2(font: &[u8]) -> Vec<u8> {
    overlap_glyph(font, 2)
}

/// `font` (from [`font_spec`], short `loca`) with every glyph from `g` up
/// whose number has the same parity as `g` pointing at glyph `g`'s data, and
/// the others empty, as in [`overlap_glyph_2`].
pub fn overlap_glyph(font: &[u8], g: usize) -> Vec<u8> {
    let loca = table_offset(font, b"loca");
    let n = usize::from(u16::from_be_bytes(
        font[table_offset(font, b"maxp") + 4..][..2]
            .try_into()
            .unwrap(),
    ));
    let entry = |out: &[u8], i: usize| [out[loca + 2 * i], out[loca + 2 * i + 1]];
    let mut out = font.to_vec();
    let (start, end) = (entry(&out, g), entry(&out, g + 1));
    for i in g + 2..=n {
        let v = if i % 2 == g % 2 { start } else { end };
        out[loca + 2 * i..loca + 2 * i + 2].copy_from_slice(&v);
    }
    out
}

/// A Type 2 charstring number.
pub fn cs_int(v: i32) -> Vec<u8> {
    match v {
        -107..=107 => vec![(v + 139) as u8],
        108..=1131 => {
            let w = v - 108;
            vec![(w / 256 + 247) as u8, (w % 256) as u8]
        }
        -1131..=-108 => {
            let w = -v - 108;
            vec![(w / 256 + 251) as u8, (w % 256) as u8]
        }
        _ => {
            let mut out = vec![28];
            out.extend((v as i16).to_be_bytes());
            out
        }
    }
}

/// The charstring bytes that call subroutine `index` of an INDEX of `count`
/// subroutines (`op` 10 for a local one, 29 for a global one).
pub fn cs_call(index: usize, count: usize, op: u8) -> Vec<u8> {
    let bias = if count < 1240 {
        107
    } else if count < 33900 {
        1131
    } else {
        32768
    };
    let mut out = cs_int(index as i32 - bias);
    out.push(op);
    out
}

/// A charstring drawing a square of `side` units, back to where it started
/// (so repeated squares stay in place), then `endchar`.
pub fn cs_square(side: i32) -> Vec<u8> {
    let mut out = Vec::new();
    for (args, op) in [
        (vec![0, 0], 21u8), // rmoveto
        (vec![side], 6),    // hlineto
        (vec![side], 7),    // vlineto
        (vec![-side], 6),   // hlineto
        (vec![-side], 7),   // vlineto
    ] {
        for a in args {
            out.extend(cs_int(a));
        }
        out.push(op);
    }
    out.push(14); // endchar
    out
}

/// A CFF INDEX of `items` (offset size 4).
pub fn cff_index(items: &[Vec<u8>]) -> Vec<u8> {
    let mut out = be16(items.len() as u16).to_vec();
    if items.is_empty() {
        return out;
    }
    out.push(4);
    let mut offset = 1u32;
    out.extend(be32(offset));
    for item in items {
        offset += item.len() as u32;
        out.extend(be32(offset));
    }
    for item in items {
        out.extend(item);
    }
    out
}

/// A DICT integer in the 5-byte form, so a DICT's size doesn't depend on the
/// offsets in it.
fn dict_int(v: i32) -> Vec<u8> {
    let mut out = vec![29];
    out.extend(v.to_be_bytes());
    out
}

/// A name-keyed CFF table: glyph `i` is `glyphs[i]`, with the given global
/// and local subroutines. `top_extra` is appended to the top DICT (for
/// example a second `CharStrings` entry).
pub fn cff_table(
    glyphs: &[Vec<u8>],
    global_subrs: &[Vec<u8>],
    local_subrs: &[Vec<u8>],
    top_extra: &[u8],
) -> Vec<u8> {
    let header = [1u8, 0, 4, 4];
    let names = cff_index(&[b"KuvaCff".to_vec()]);
    let strings = cff_index(&[]);
    let gsubrs = cff_index(global_subrs);
    let top_len = 6 + 11 + top_extra.len();
    let top_index_len = 2 + 1 + 8 + top_len;
    let char_strings_at = header.len() + names.len() + top_index_len + strings.len() + gsubrs.len();
    let char_strings = cff_index(glyphs);
    let private_at = char_strings_at + char_strings.len();
    let mut private = Vec::new();
    if !local_subrs.is_empty() {
        private.extend(dict_int(6));
        private.push(19); // Subrs, right after this 6-byte DICT
    }
    let mut top = dict_int(char_strings_at as i32);
    top.push(17); // CharStrings
    top.extend(dict_int(private.len() as i32));
    top.extend(dict_int(private_at as i32));
    top.push(18); // Private
    top.extend(top_extra);
    assert_eq!(top.len(), top_len);
    let mut out = header.to_vec();
    out.extend(names);
    out.extend(cff_index(&[top]));
    out.extend(strings);
    out.extend(gsubrs);
    out.extend(char_strings);
    out.extend(private);
    if !local_subrs.is_empty() {
        out.extend(cff_index(local_subrs));
    }
    out
}

/// A CFF-flavoured font with one glyph per entry of `glyphs` (glyph 0 is
/// usually `endchar` alone), printable ASCII mapped to glyph 1.
pub fn cff_font(
    family: &str,
    glyphs: &[Vec<u8>],
    global_subrs: &[Vec<u8>],
    local_subrs: &[Vec<u8>],
) -> Vec<u8> {
    let groups: Vec<(u32, u32, u32)> = (0x20..=0x7E).map(|c| (c, c, 1)).collect();
    font_spec(
        family,
        cmap(1, format12(&groups)),
        &Spec {
            advances: vec![600; glyphs.len()],
            extra_tables: vec![(*b"CFF ", cff_table(glyphs, global_subrs, local_subrs, &[]))],
            ..Spec::default()
        },
    )
}

/// A font built from `spec`.
pub fn font_spec(family: &str, cmap: Vec<u8>, spec: &Spec) -> Vec<u8> {
    let advances = &spec.advances[..];
    let name_padding = spec.name_padding;
    let mut head = Vec::new();
    head.extend(be32(0x0001_0000)); // version
    head.extend(be32(0x0001_0000)); // revision
    head.extend(be32(0)); // checksum adjustment
    head.extend(be32(0x5F0F_3CF5)); // magic
    head.extend(be16(0)); // flags
    head.extend(be16(spec.units_per_em)); // units per em
    head.extend([0; 16]); // created, modified
    for v in [0i16, -200, 500, 800] {
        head.extend(v.to_be_bytes()); // bounding box
    }
    head.extend([0; 6]); // mac style, lowest ppem, direction hint
    head.extend(be16(0)); // index to loc format
    head.extend(be16(0)); // glyph data format

    let mut hhea = Vec::new();
    hhea.extend(be32(0x0001_0000));
    let (asc, desc, gap) = spec.vmetrics;
    for v in [asc, desc, gap] {
        hhea.extend(v.to_be_bytes()); // ascender, descender, line gap
    }
    hhea.extend([0; 24]);
    hhea.extend(be16(advances.len() as u16)); // number of h metrics

    let mut maxp = Vec::new();
    maxp.extend(be32(0x0000_5000));
    maxp.extend(be16(advances.len() as u16));

    let mut hmtx = Vec::new();
    for &a in advances {
        hmtx.extend(be16(a));
        hmtx.extend(be16(0));
    }

    let utf16: Vec<u8> = family
        .encode_utf16()
        .flat_map(|u| u.to_be_bytes())
        .collect();
    // The family records, then a PostScript name record with the same string
    // (fontdb, which the PDF backend uses, skips a face without one).
    let records = 1 + spec.extra_family_records;
    let mut name = Vec::new();
    name.extend(be16(0)); // format
    name.extend(be16(records + 1)); // count
    let storage = 6 + 12 * (u32::from(records) + 1);
    // The string offset is 16 bits: at most 5,459 records in this layout.
    name.extend(be16(u16::try_from(storage).expect("too many name records"))); // string offset
    for i in 0..=records {
        name.extend(be16(3)); // platform: Windows
        name.extend(be16(1)); // encoding: Unicode BMP
                              // language: en-US for the first, French (Canada) for the copies
        name.extend(be16(if i == 0 || i == records {
            0x0409
        } else {
            0x0C0C
        }));
        name.extend(be16(if i == records { 6 } else { 1 })); // name id: family, PostScript
        name.extend(be16(utf16.len() as u16));
        name.extend(be16(0));
    }
    name.extend(utf16);
    name.resize(name.len() + name_padding, 0);

    let mut tables: Vec<(&[u8; 4], Vec<u8>)> = vec![(b"cmap", cmap)];
    if let Some(side) = spec.square {
        // One contour, four on-curve points: (0,0) (side,0) (side,side) (0,side).
        let mut glyph = Vec::new();
        glyph.extend(be16(1)); // number of contours
        for v in [0, 0, side, side] {
            glyph.extend(v.to_be_bytes()); // bounding box
        }
        let points = spec.square_points.max(4);
        glyph.extend(be16(points - 1)); // last point of the contour
        glyph.extend(be16(0)); // no instructions
        glyph.extend([0x01; 4]); // on curve, 16-bit coordinates
                                 // On curve, x and y the same as the point before.
        glyph.extend(std::iter::repeat_n(0x31, usize::from(points - 4)));
        for v in [0, side, 0, -side] {
            glyph.extend(v.to_be_bytes()); // x deltas
        }
        for v in [0, 0, side, 0] {
            glyph.extend(v.to_be_bytes()); // y deltas
        }
        glyph.resize(glyph.len().div_ceil(2) * 2, 0); // short loca needs even offsets
                                                      // Short loca: offsets / 2, glyph 0 empty, glyph 1 the square, then
                                                      // the composites, the rest empty after them.
        let mut loca = Vec::new();
        loca.extend(be16(0));
        loca.extend(be16(0));
        loca.extend(be16((glyph.len() / 2) as u16));
        for parts in &spec.composites {
            glyph.extend(be16(u16::MAX)); // -1 contours: composite
            for v in [0, 0, side, side] {
                glyph.extend(v.to_be_bytes()); // bounding box
            }
            for (i, &part) in parts.iter().enumerate() {
                glyph.extend((spec.component_record)(part, i + 1 == parts.len()));
            }
            loca.extend(be16((glyph.len() / 2) as u16));
        }
        let end = (glyph.len() / 2) as u16;
        for _ in (2 + spec.composites.len())..advances.len() {
            loca.extend(be16(end));
        }
        tables.push((b"glyf", glyph));
        tables.push((b"head", head));
        tables.push((b"hhea", hhea));
        tables.push((b"hmtx", hmtx));
        tables.push((b"loca", loca));
    } else {
        tables.push((b"head", head));
        tables.push((b"hhea", hhea));
        tables.push((b"hmtx", hmtx));
    }
    tables.push((b"maxp", maxp));
    tables.push((b"name", name));
    for (tag, data) in &spec.extra_tables {
        tables.push((tag, data.clone()));
    }
    tables.sort_by_key(|(tag, _)| **tag);
    let is_cff = spec.extra_tables.iter().any(|(tag, _)| tag == b"CFF ");
    let mut out = Vec::new();
    out.extend(be32(if is_cff { 0x4F54_544F } else { 0x0001_0000 })); // OTTO or 1.0
    out.extend(be16(tables.len() as u16));
    out.extend([0; 6]); // search range, entry selector, range shift
    let mut offset = 12 + 16 * tables.len();
    let mut body = Vec::new();
    for (tag, data) in &tables {
        out.extend(*tag);
        out.extend(be32(0)); // checksum
        out.extend(be32(offset as u32));
        out.extend(be32(data.len() as u32));
        let mut padded = data.clone();
        padded.resize(data.len().div_ceil(4) * 4, 0);
        offset += padded.len();
        body.extend(padded);
    }
    out.extend(body);
    out
}

/// A format-12 subtable with the given `(start, end, start_glyph)` groups.
pub fn format12(groups: &[(u32, u32, u32)]) -> Vec<u8> {
    let mut t = Vec::new();
    t.extend(be16(12));
    t.extend(be16(0));
    t.extend(be32(16 + 12 * groups.len() as u32));
    t.extend(be32(0)); // language
    t.extend(be32(groups.len() as u32));
    for &(start, end, glyph) in groups {
        t.extend(be32(start));
        t.extend(be32(end));
        t.extend(be32(glyph));
    }
    t
}

/// A format-13 (many-to-one) subtable with the given `(start, end, glyph)`
/// groups.
pub fn format13(groups: &[(u32, u32, u32)]) -> Vec<u8> {
    let mut t = format12(groups);
    t[..2].copy_from_slice(&be16(13));
    t
}

/// A format-2 (high-byte mapping) subtable in which high byte 0 uses
/// subheader 0 and each high byte `h` from 1 uses its own subheader with
/// `entry_count(h)` codes from low byte 0. Every glyph index is 1.
pub fn format2(entry_count: impl Fn(u16) -> u16) -> Vec<u8> {
    let mut t = Vec::new();
    t.extend(be16(2));
    t.extend(be16(0)); // length (not read)
    t.extend(be16(0)); // language
    for h in 0..256u16 {
        t.extend(be16(h * 8)); // subheader index * 8
    }
    // Subheader h's idRangeOffset points at a shared glyph array after the
    // subheaders: (256 - h) * 8 - 2 bytes from its own idRangeOffset field.
    for h in 0..256u16 {
        t.extend(be16(0)); // first code
        t.extend(be16(if h == 0 { 256 } else { entry_count(h) }));
        t.extend(be16(0)); // id delta
        t.extend(be16((256 - h) * 8 - 6));
    }
    let longest = (0..256u16)
        .map(|h| if h == 0 { 256 } else { entry_count(h) })
        .max()
        .unwrap_or(0);
    for _ in 0..longest {
        t.extend(be16(1));
    }
    t
}

/// A cmap whose `records` encoding records point at different 12-byte
/// steps of one long run of `groups` groups. Each group reads as a format-12
/// header that claims 0xC_0000 groups, so a scan from any record walks to
/// the end of the table. No group claims a code, read from where it starts
/// or 4 bytes on (where a scan from a record reads it): each ends before it
/// starts.
pub fn cmap_overlapping(records: u16, groups: u32) -> Vec<u8> {
    let mut t = Vec::new();
    t.extend(be16(0));
    t.extend(be16(records));
    let base = 4 + 8 * u32::from(records);
    for r in 0..u32::from(records) {
        t.extend(be16(3));
        t.extend(be16(10));
        t.extend(be32(base + 12 * r));
    }
    for _ in 0..groups {
        t.extend(be32(0x000C_0000)); // start: reads as format 12
        t.extend(be32(1)); // end, before start
        t.extend(be32(0)); // glyph, before 1
    }
    t
}

/// A version 0 `kern` table with one horizontal subtable of `format` (0 or
/// 3) for `count` pairs (format 0) or glyphs (format 3, every pair of which
/// gets a value). The pair and class data is all zeros.
pub fn kern_table(format: u8, count: u16) -> Vec<u8> {
    let body: Vec<u8> = if format == 0 {
        let mut b = Vec::new();
        b.extend(be16(count));
        b.extend([0; 6]);
        b.resize(b.len() + 6 * usize::from(count), 0);
        b
    } else {
        let mut b = Vec::new();
        b.extend(be16(count)); // glyph count
        b.extend([1, 1, 1, 0]); // values, left classes, right classes, flags
        b.extend([0; 2]); // one kerning value
        b.resize(b.len() + 2 * usize::from(count) + 1, 0); // classes, one index
        b
    };
    let mut t = Vec::new();
    t.extend(be16(0)); // version
    t.extend(be16(1)); // subtables
    t.extend(be16(0)); // subtable version
    t.extend(be16(u16::try_from(6 + body.len()).unwrap_or(u16::MAX)));
    t.extend([format, 1]); // format, coverage: horizontal
    t.extend(body);
    t
}

/// A version 1 (AAT) `kern` table claiming `subtables` subtables, with one
/// of length 0 in an unsupported format: a reader that moves past each
/// subtable by its length reads that one again and again.
pub fn kern_zero_length(subtables: u32) -> Vec<u8> {
    let mut t = Vec::new();
    t.extend(be16(1));
    t.extend(be16(0));
    t.extend(be32(subtables));
    t.extend(be32(0)); // length
    t.extend([0, 2]); // coverage, format 2 (not read by fontdue)
    t.extend(be16(0)); // tuple index
    t
}

/// A cmap with `records` Windows/UCS-4 encoding records, all pointing at the
/// one `subtable`.
pub fn cmap(records: u16, subtable: Vec<u8>) -> Vec<u8> {
    let mut t = Vec::new();
    t.extend(be16(0));
    t.extend(be16(records));
    let offset = 4 + 8 * u32::from(records);
    for _ in 0..records {
        t.extend(be16(3)); // Windows
        t.extend(be16(10)); // UCS-4
        t.extend(be32(offset));
    }
    t.extend(subtable);
    t
}

/// A cmap with one Windows/UCS-4 record per subtable, in order.
pub fn cmap_of(subtables: &[Vec<u8>]) -> Vec<u8> {
    let mut t = Vec::new();
    t.extend(be16(0));
    t.extend(be16(subtables.len() as u16));
    let mut offset = 4 + 8 * subtables.len() as u32;
    for s in subtables {
        t.extend(be16(3));
        t.extend(be16(10));
        t.extend(be32(offset));
        offset += s.len() as u32;
    }
    for s in subtables {
        t.extend(s);
    }
    t
}

/// `font` with every table offset moved by `base`, for placing it inside a
/// collection.
fn rebase(font: &[u8], base: u32) -> Vec<u8> {
    let mut out = font.to_vec();
    let num_tables = u16::from_be_bytes([font[4], font[5]]) as usize;
    for i in 0..num_tables {
        let at = 12 + 16 * i + 8;
        let offset = u32::from_be_bytes([out[at], out[at + 1], out[at + 2], out[at + 3]]);
        out[at..at + 4].copy_from_slice(&(offset + base).to_be_bytes());
    }
    out
}

fn collection_header(offsets: &[u32]) -> Vec<u8> {
    let mut t = Vec::new();
    t.extend(*b"ttcf");
    t.extend(be32(0x0001_0000));
    t.extend(be32(offsets.len() as u32));
    for &o in offsets {
        t.extend(be32(o));
    }
    t
}

/// A TrueType collection holding `fonts`, one after another.
pub fn collection(fonts: &[Vec<u8>]) -> Vec<u8> {
    let mut base = 12 + 4 * fonts.len() as u32;
    let mut offsets = Vec::new();
    let mut body = Vec::new();
    for f in fonts {
        offsets.push(base);
        let mut placed = rebase(f, base);
        placed.resize(placed.len().div_ceil(4) * 4, 0);
        base += placed.len() as u32;
        body.extend(placed);
    }
    let mut out = collection_header(&offsets);
    out.extend(body);
    out
}

/// A collection claiming `count` faces that all point at the one `font`.
pub fn collection_repeating(font: &[u8], count: u32) -> Vec<u8> {
    let base = 12 + 4 * count;
    let mut out = collection_header(&vec![base; count as usize]);
    out.extend(rebase(font, base));
    out
}

/// A collection of `count` faces, each with its own table directory, all
/// pointing at the one set of tables from `font`.
pub fn collection_sharing_tables(font: &[u8], count: u32) -> Vec<u8> {
    let num_tables = u16::from_be_bytes([font[4], font[5]]) as u32;
    let dir_len = 12 + 16 * num_tables;
    let header = 12 + 4 * count;
    let tables_at = header + count * dir_len;
    let dir = rebase(&font[..dir_len as usize], tables_at - dir_len);
    let offsets: Vec<u32> = (0..count).map(|i| header + i * dir_len).collect();
    let mut out = collection_header(&offsets);
    for _ in 0..count {
        out.extend(&dir);
    }
    out.extend(&font[dir_len as usize..]);
    out
}
