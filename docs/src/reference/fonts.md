# Fonts

kuva draws text in DejaVu Sans unless you choose another font. Every label, tick, legend entry
and title is measured with the font's real character widths, so margins, legend boxes and label
gutters fit the text exactly.

With the `custom_fonts` feature (part of `full`) you can load your own font files and use them
by family name. A loaded font is measured, drawn and embedded exactly: the spacing in the SVG,
PNG and PDF output all comes from that font, not from DejaVu Sans.

## Loading a font

Load each font file once, before rendering, then select its family:

```rust,no_run
use kuva::fonts;
use kuva::render::layout::Layout;
# use kuva::render::plots::Plot;
# fn main() -> Result<(), kuva::fonts::FontError> {
# let plots: Vec<Plot> = vec![];

fonts::register_font_file("fonts/Inter-Regular.ttf")?;
fonts::register_font_file("fonts/Inter-Bold.ttf")?;

let layout = Layout::auto_from_plots(&plots).with_font_family("Inter, sans-serif");
# Ok(())
# }
```

On the CLI, `--font-file` loads a file. Without `--font`, the family of the first file becomes
the font for all text:

```bash
kuva bar data.tsv --label-col gene --value-col count \
    --font-file fonts/Inter-Regular.ttf --font-file fonts/Inter-Bold.ttf
```

| Library | CLI | Loads |
|---|---|---|
| `fonts::register_font_file(path)` | `--font-file PATH` (repeatable) | One file: TTF, OTF, or every face in a TTC/OTC collection |
| `fonts::register_fonts_dir(dir)` | `--font-dir DIR` (repeatable) | Every font file in a directory and its subdirectories |
| `fonts::register_font_bytes(bytes)` | | Font data already in memory, for example fetched by a web page |

Each call returns what it loaded (`FontInfo`: family, weight, italic, width, monospace,
variable, and whether its licence restricts embedding). A directory skips files it can't read
and lists them in `DirReport::skipped`; it is an error only when nothing in it loads. On the
CLI a bad file inside a directory is a warning, and a missing `--font-file` is an error.

Registering a file reads only its name and style tables. The rest is read the first time one of
its faces is used, and only if the file is unchanged: the same length, modification time and (on
Unix) inode, with the same faces when parsed in full. A file that was replaced in between is not
used; kuva prints a warning and its faces draw as DejaVu Sans. Only regular files are read: a
FIFO, a device or a directory fails to register, and one swapped in later counts as a replaced
file. On Unix the file is opened with `O_NONBLOCK`, so a FIFO doesn't make the open wait.

Loaded fonts belong to the whole process and are never removed. Loading a file with the same
family, weight, style and width again replaces the earlier one. `fonts::registered_fonts()`
lists what is loaded.

The family name is read from the font file, so `Inter-Bold.ttf` joins the `Inter` family rather
than becoming a family called "Inter Bold".

## Choosing families

| Layout | CLI | Sets the font for |
|---|---|---|
| `with_font_family(list)` | `--font FAMILY` | All text |
| `with_tick_font_family(list)` | `--tick-font FAMILY` | Axis tick labels only |
| `with_mono_font_family(list)` | `--mono-font FAMILY` | `code` spans (backtick text), default DejaVu Sans Mono |

Each takes a CSS `font-family` list such as `"Inter, Helvetica, sans-serif"`. kuva uses the
**first** family: that is the one it measures and draws. The rest are fallbacks for SVG viewers
that don't have the first one.

A family that isn't loaded still works the way it always has: SVG names it, and the viewer uses
it if it is installed. kuva can't measure a font it hasn't loaded, though, so the text is spaced
as DejaVu Sans, and PNG output draws DejaVu Sans. The CLI warns when `--font` names a family that
isn't loaded (generic names such as `serif` and `monospace`, and DejaVu Sans itself, don't warn).

## Bold, italic and weights

kuva uses up to four styles of a family (regular, bold, italic and bold italic) and picks a face
for each with the CSS font-matching rules, the same ones browsers and the PDF backend use:

- **Width first.** A normal-width face is preferred, then the nearest narrower, then the nearest
  wider, so a Condensed file never replaces the regular face.
- **Then style.** Italic text uses an italic (or oblique) face if the family has one.
- **Then weight.** Regular text asks for weight 400, bold for 700, and each takes the nearest
  weight the family has. A family with only Light and Black faces uses Light for normal text
  and Black for bold.

**A missing style is never faked.** If a family has no bold face, bold text uses its nearest face
(usually the regular one) in every output. Browsers would normally draw a fake bold, so SVG output
that uses a loaded font sets `font-synthesis: none` to stop them. That keeps the SVG, PNG and PDF
the same, and matching the layout's measurements. The cost is lost emphasis, so check what a
family is missing:

```rust,no_run
# use kuva::fonts;
if let Some(styles) = fonts::family_styles("Inter") {
    for style in styles.missing() {
        eprintln!("Inter has no {style} face");
    }
}
```

The CLI warns once per run, for example "DejaVu Serif has no italic or bold italic face". Load the
missing font files to fix it.

**Variable fonts** (one file with a weight axis) load only their default style. Use the static
files for other weights; most font downloads include them, often in a `static/` folder. The CLI
warns when it loads a variable font.

## What each output does

| Output | Loaded fonts |
|---|---|
| SVG | Names the family. With embedding on, includes the font files the figure uses (see below) |
| PNG | Draws the loaded font itself |
| PDF | Embeds the loaded font (krilla subsets it, so only the characters used are stored) |
| Terminal | Text is drawn in terminal characters; fonts don't apply |

The PDF backend also loads the system's fonts, so a family that is installed but not loaded
still renders in a PDF, but it is spaced as DejaVu Sans. A loaded font always wins over an
installed font of the same name.

## Embedding fonts in SVG

An SVG normally names its fonts and relies on the viewer to have them. To make a self-contained
file, turn on embedding:

```rust,no_run
use kuva::backend::svg::SvgBackend;
# let scene = kuva::render::render::Scene::new(100.0, 100.0);

let svg = SvgBackend::new().with_embedded_font(true).render_scene(&scene);
```

On the CLI, pass `--embed-font`. This always embeds DejaVu Sans (about 1 MB). Each loaded font
the figure actually draws is added as well: a figure with no bold text embeds only the regular
face. Faces inside a TTC/OTC collection are not embedded, because a web font can't pick one face
out of a collection file; load the single-face files if you need them embedded.

**Licences.** Embedding a font (in SVG or PDF) passes a copy of it on to whoever gets the file.
Make sure the font's licence allows that. Some fonts mark themselves as not embeddable; the CLI
warns when it is about to embed one (with `--embed-font`, or for PDF output), and library users
can check `FontInfo::restricted_embedding`.

## Limits

- **No text shaping.** kuva adds up character widths. Kerning, ligatures and scripts that need
  shaping (Arabic, Devanagari and others) are not handled. Browsers apply kerning, so SVG text can
  come out slightly narrower than the space kept for it.
- **Characters a font doesn't have** keep one em of space. SVG viewers draw them with a fallback
  font; PNG draws the font's placeholder glyph (usually a box). There is no automatic fallback to
  a second font.
- **Character widths cover the Basic Multilingual Plane** (U+0000 to U+FFFF), read from at most the
  first 32 Unicode `cmap` subtables of the font. Ordinary fonts have a handful; the limit keeps a
  damaged or crafted font from making the measurement slow. Format 13 subtables are not read:
  ttf-parser looks a character up in one by scanning all its groups. They are used by "last
  resort" fonts that draw one placeholder glyph for a whole Unicode block, and characters only
  they map are measured as missing.
- **A font's `cmap` may claim at most 4,194,304 codepoint lookups** (`kuva::fonts::MAX_CMAP_LOOKUPS`).
  PNG output loads a face with fontdue, which visits every codepoint each subtable claims,
  through every encoding record, and a lookup in a format 13 subtable counts once per group. A
  format 2 subtable (old double-byte encodings) is counted from each subheader's entry count.
  A pan-Unicode font needs a few hundred thousand; one range can claim all 2^32 codes. A face
  over the limit draws as DejaVu Sans in every backend, with a warning.
- **A TrueType glyph may expand to at most 65,536 outline points, and all the glyphs of a face
  to at most 16,777,216** (`kuva::fonts::MAX_GLYPH_POINTS`, `MAX_FACE_POINTS`). Points are
  counted as each simple glyph declares them, once for every use through composite glyphs,
  and once for every glyph number even when `loca` gives several the same data. PNG output
  outlines every glyph the `cmap` maps when it loads a face and keeps the outlines, about 40
  bytes per point, so this limits that time and memory. DejaVu Sans has about 200,000 points;
  the largest TrueType CJK font tested (AR PL UMing, 27,000 glyphs) has 6.6 million and takes
  about 270 MB. A larger TrueType font could pass every other check and still be refused. A
  face over either limit draws as DejaVu Sans, with a warning.
- **A `kern` table may give at most 4,194,304 kerning pairs** (`kuva::fonts::MAX_KERN_PAIRS`).
  kuva doesn't kern, but fontdue reads the table when PNG output loads a face. A format 3
  subtable (used by some old Apple fonts) gives a value to every pair of glyphs, so this
  allows at most 2,048 glyphs in one. A face over the limit draws as DejaVu Sans, with a
  warning. fontdue's pass that adds glyphs reachable through GSUB substitutions is turned off,
  since kuva draws only glyphs the `cmap` maps.
- **Collections (TTC/OTC) may hold at most 1,024 faces**, each listed once, and a family name
  may be at most 256 characters (`kuva::fonts::MAX_COLLECTION_FACES`, `MAX_FAMILY_NAME_CHARS`).
  A collection over the limit, or listing one face twice, fails to register with an error; a
  longer name record is ignored.
- **Name records are limited.** A font file's family, style, full and PostScript name records
  (name IDs 1, 2, 4, 6, 16 and 17) may number at most 65,536 and hold at most 4 MiB, counted
  once per face (`kuva::fonts::MAX_NAME_RECORDS`, `MAX_NAME_RECORD_BYTES`). Registration and the
  PDF backend's font database decode them once per face, so a collection whose faces share one
  large `name` table counts it for every face. Real fonts have tens to a few hundred per face. A
  file over either limit fails to register with an error.
- **A TrueType glyph may expand to at most 1,024 outlines** through composite glyphs
  (`kuva::fonts::MAX_GLYPH_COMPONENTS`). Accented letters are built from two to five. A glyph
  whose parts each use the next level several times grows exponentially, and outlining it would
  never finish. The check runs the first time the face is used; a face with such a glyph, or one
  that uses itself, is not handed to PNG, PDF or SVG embedding and draws as DejaVu Sans, with a
  warning. Layout never outlines glyphs: cap and x heights come from the bounding boxes stored
  in the `glyf` table, or from the OS/2 table.
- **The glyph check reads composite glyphs as both parsers do.** ttf-parser (PNG, and the PDF
  backend's font database) and read-fonts (the PDF backend's outlines) split some component
  records differently: ones without x/y offsets (flag 0x0002 clear) and ones with more than one
  transform flag. The parts either parser would draw are all counted. A face whose table
  directory isn't sorted by tag, or lists a table twice, draws as DejaVu Sans, with a warning:
  the parsers look tables up in different ways and could pick different `glyf` tables. The
  OpenType spec requires a sorted directory, and real fonts have one.
- **A glyph may have at most 1,024 component records, and the table checks at most
  67,108,864 steps per font file** (`kuva::fonts::MAX_GLYPH_CHECK_STEPS`): one per glyph and
  one per component record for TrueType outlines, one per charstring operand, operator and
  subroutine call for CFF outlines, one per encoding record, segment and group for `cmap`, and
  one per subtable for `kern`, counted over all faces of a collection. A large TrueType font
  takes a few hundred thousand; the Noto CJK collections (65,535 CFF glyphs) take 15 to 33
  million. Faces of a collection that share a table check it once. The limits stop a `loca`
  table that points many glyphs at the same long run of component records, `cmap` records
  that point into the same long run of groups, or many glyphs that are each slow to draw,
  from making the check slow. A face over either limit draws as
  DejaVu Sans, with a warning, and so do the faces of a collection checked after the file's
  budget ran out.
- **CFF outlines are checked by running every glyph.** OpenType fonts with CFF outlines
  (`.otf` files starting with `OTTO`) draw a glyph by running a small program (a charstring)
  that can call subroutines, and a subroutine that calls the next one several times, ten
  levels deep, takes exponential time. PNG output loads every glyph of a font with fontdue
  (ttf-parser), and PDF output outlines the glyphs it draws with skrifa and walks their
  charstrings again when it embeds a subset of the font. The first time a CFF face is used,
  kuva runs every glyph's charstring the way those three read it, counting the steps, and a
  glyph may take at most 65,536 (`kuva::fonts::MAX_CHARSTRING_STEPS`); the largest glyph in the
  Noto CJK fonts takes about 2,400. This takes about 0.15 seconds for a CJK collection in a
  release build. A face is refused (it draws as DejaVu Sans, with a warning) when its CFF
  table is malformed or repeats a DICT entry, when a glyph uses `seac` (an accented letter
  drawn from two other glyphs, deprecated and not used by current fonts), or when a glyph
  calls a subroutine by a computed number. Fonts made by current tools do none of these.
- **CFF2 outlines are not supported.** Variable OpenType fonts with CFF2 outlines draw as
  DejaVu Sans, with a warning. Their `blend` operator changes the charstring's operand stack by
  an amount stored in the font's variation store, which the check doesn't read yet. Variable
  fonts with TrueType outlines (most of them) are not affected.
- **A font file may be at most 512 MiB** (`kuva::fonts::MAX_FONT_FILE_BYTES`). The largest
  common fonts, CJK collections, are a few hundred MiB at most. A larger file fails to register
  with an error.
- **Font metrics are capped at 4 em.** A character's advance, and the ascent, descent, line gap,
  cap height and x height, are clamped to 4 em when a font is loaded, and PNG output does not draw
  a glyph whose outline is more than 8 em on a side. Real fonts are well inside both; the limits
  keep a broken or crafted font from making the canvas or a glyph bitmap enormous. PNG output
  keeps rasterized glyphs per glyph and size (characters that share a glyph share one bitmap) and
  holds at most 64 MiB of them per font, emptying the cache when it is full.
- **Installed fonts aren't looked up by name.** Load the font file with `register_font_file` or
  `--font-file`.
- Two sizes are decided before a font family can be set, so they are always measured with DejaVu
  Sans: the extra x-axis room for bump-chart series labels, and the frame around a `Clustermap`
  drawn with `with_cell_size`. With another font they can be off by a few pixels.
