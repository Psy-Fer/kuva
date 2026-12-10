//! The process-wide registry of fonts loaded at runtime (feature `custom_fonts`).
//!
//! Registering a face reads its family, weight and style from the font's own
//! tables; for a font file, only those few tables are read. The whole file is
//! read, and the face's text metrics measured into a [`FontMetrics`] that layout
//! then only looks up, the first time the face is used, so registering a
//! directory of hundreds of fonts stays cheap. Faces are matched to a requested
//! style with the CSS font-matching rules, the same rules browsers and fontdb use,
//! so every backend lands on the face layout measured.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use crate::render::text_metrics::{FontMetrics, FontStyle};

/// What kuva read from a registered font face.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct FontInfo {
    /// Family name, the name to pass to `with_font_family`. Read from the
    /// typographic family name when the font has one, so `Inter-Bold.ttf` is
    /// family `Inter`, not `Inter Bold`.
    pub family: String,
    /// Weight class, 100 (thin) to 900 (black). Regular is 400, bold 700.
    pub weight: u16,
    /// Italic or oblique.
    pub italic: bool,
    /// Width class, 1 (ultra-condensed) to 9 (ultra-expanded). Normal is 5.
    pub stretch: u16,
    /// Every glyph has the same advance.
    pub monospace: bool,
    /// A variable font. Only its default instance is used: other weights in the
    /// same file are not available, so register the static files instead.
    pub variable: bool,
    /// The font's licence flags forbid embedding it in documents (OS/2 `fsType`
    /// "restricted license"). Embedding it in SVG or PDF output may break its licence.
    pub restricted_embedding: bool,
}

/// A registered font file's data. A font registered from a path is read in full
/// only when one of its faces is first measured, drawn or embedded.
pub(crate) struct FontFile {
    disk: Option<OnDisk>,
    bytes: OnceLock<Option<Arc<[u8]>>>,
    /// The outline checks' budget and results for this file, shared by the
    /// faces of a collection.
    check: std::sync::Mutex<OutlineCheck>,
}

/// What [`tables_ok`] has spent and found for one font file. The step
/// budget is shared by all faces, so a collection can't multiply the work,
/// and each table's result is kept, so faces that share a table (as the
/// faces of a CJK collection share one `CFF` table) check it once.
struct OutlineCheck {
    steps: u64,
    done: Vec<(TableKey, Result<(), String>)>,
}

impl OutlineCheck {
    fn new() -> std::sync::Mutex<Self> {
        std::sync::Mutex::new(OutlineCheck {
            steps: MAX_GLYPH_CHECK_STEPS,
            done: Vec::new(),
        })
    }
}

/// The tables a check result depends on, as byte ranges of the file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TableKey {
    /// `glyf` and `loca` ranges, long `loca` offsets, glyph count.
    Glyf((usize, usize), (usize, usize), bool, u16),
    Cff((usize, usize)),
    Cmap((usize, usize)),
    Kern((usize, usize)),
}

/// What registration saw of a font file, checked again when it is read in full.
struct OnDisk {
    path: PathBuf,
    stamp: FileStamp,
    /// The faces registered from the file, in file order.
    infos: Vec<FontInfo>,
}

/// Identifies one version of a file: its length and modification time, and on
/// Unix its device and inode. Taken from the open file handle, so a symlink
/// pointed elsewhere, or a file renamed over the original, gives a different
/// stamp. On other platforms only the length and time are compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: Option<std::time::SystemTime>,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
}

impl FileStamp {
    fn of(meta: &std::fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        FileStamp {
            len: meta.len(),
            modified: meta.modified().ok(),
            #[cfg(unix)]
            dev: meta.dev(),
            #[cfg(unix)]
            ino: meta.ino(),
        }
    }
}

impl FontFile {
    fn in_memory(bytes: Arc<[u8]>) -> Self {
        FontFile {
            disk: None,
            bytes: OnceLock::from(Some(bytes)),
            check: OutlineCheck::new(),
        }
    }

    fn on_disk(path: PathBuf, stamp: FileStamp, infos: Vec<FontInfo>) -> Self {
        FontFile {
            disk: Some(OnDisk { path, stamp, infos }),
            bytes: OnceLock::new(),
            check: OutlineCheck::new(),
        }
    }

    /// The file's bytes, read on first use. `None` when the file can no longer be
    /// read (moved or deleted since it was registered), or is no longer the file
    /// that was registered; its faces then draw as the bundled DejaVu Sans.
    fn bytes(&self) -> Option<&Arc<[u8]>> {
        self.bytes
            .get_or_init(|| {
                let disk = self.disk.as_ref()?;
                match disk.read() {
                    Ok(bytes) => Some(bytes.into()),
                    Err(reason) => {
                        eprintln!(
                            "kuva: warning: registered font {:?} {reason}; \
                             its text is drawn in DejaVu Sans",
                            disk.path
                        );
                        None
                    }
                }
            })
            .as_ref()
    }
}

impl OnDisk {
    /// Read the whole file, but only if it is still the file that was
    /// registered: the same [`FileStamp`] on the opened handle, exactly that
    /// many bytes, and the same faces when parsed in full. Otherwise the path
    /// could now name any file the process can read (and SVG embedding would
    /// copy it into the output), or a file far larger than the one checked.
    fn read(&self) -> Result<Vec<u8>, String> {
        use std::io::Read;
        let changed = || "changed after it was registered".to_string();
        let file = open_nonblocking(&self.path).map_err(|e| format!("could not be read ({e})"))?;
        let meta = file
            .metadata()
            .map_err(|e| format!("could not be read ({e})"))?;
        if !meta.is_file() || FileStamp::of(&meta) != self.stamp {
            return Err(changed());
        }
        // The length was checked against MAX_FONT_FILE_BYTES at registration.
        let mut bytes = Vec::with_capacity(self.stamp.len as usize);
        file.take(self.stamp.len)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("could not be read ({e})"))?;
        if bytes.len() as u64 != self.stamp.len {
            return Err(changed());
        }
        match parse_faces(&bytes, "") {
            Ok(infos) if infos == self.infos => Ok(bytes),
            _ => Err(changed()),
        }
    }
}

/// Open `path` for reading. On Unix the open uses `O_NONBLOCK`, so a path that
/// names a FIFO with no writer returns at once instead of waiting for one
/// (reads from a regular file ignore the flag). Callers check that the opened
/// handle is a regular file before reading it.
fn open_nonblocking(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    options.open(path)
}

/// [`open_nonblocking`], refusing anything but a regular file (a FIFO, a
/// device such as `/dev/zero`, a directory).
fn open_regular_file(path: &Path) -> std::io::Result<std::fs::File> {
    let file = open_nonblocking(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    Ok(file)
}

/// A registered face: what it is, its file (for the PNG and PDF backends and SVG
/// embedding) and its measured metrics.
pub(crate) struct Face {
    pub(crate) info: FontInfo,
    file: Arc<FontFile>,
    #[allow(dead_code)]
    pub(crate) index: u32,
    /// Measured on first use, not at registration: building the advance table
    /// walks the whole cmap, which made registering a directory of hundreds of
    /// faces take a second when most of them are never drawn.
    metrics: OnceLock<Arc<FontMetrics>>,
    /// Whether the face passed [`tables_ok`], checked on first use.
    tables_ok: OnceLock<bool>,
    /// The face parsed for the PNG rasteriser, built on first use. `None` when
    /// fontdue cannot read a face ttf-parser could (it then draws as DejaVu).
    #[cfg(feature = "png")]
    raster: OnceLock<Option<fontdue::Font>>,
    /// The `@font-face` rule embedding this face in SVG output, built on first use.
    #[cfg(feature = "embed_font")]
    css: OnceLock<Option<String>>,
}

impl fmt::Debug for Face {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Face")
            .field("info", &self.info)
            .field("index", &self.index)
            .field("path", &self.file.disk.as_ref().map(|d| &d.path))
            .finish_non_exhaustive()
    }
}

impl Face {
    /// The font file's bytes, read on first use (see [`FontFile::bytes`]), or
    /// `None` when this face fails [`tables_ok`]. The PNG rasteriser outlines
    /// every glyph the `cmap` maps and reads `cmap` and `kern` in full when it
    /// loads a font, and the PDF backend and browsers outline the glyphs they
    /// draw, so such a face is not handed to any of them: it draws as the
    /// bundled DejaVu Sans, with a warning.
    fn bytes(&self) -> Option<&Arc<[u8]>> {
        let bytes = self.file.bytes()?;
        let ok = *self.tables_ok.get_or_init(|| {
            let Ok(face) = ttf_parser::Face::parse(bytes, self.index) else {
                return true;
            };
            // The checks below look tables up by binary search, while
            // ttf-parser's `Face::parse` (used by the PNG rasteriser and the
            // PDF backend's font database) keeps the last record for each tag.
            // They find the same tables only in a sorted directory.
            let refusal = if !directory_sorted(face.raw_face()) {
                Some("has a table directory that is not sorted by tag".to_string())
            } else {
                let mut check = self
                    .file
                    .check
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                tables_ok(&face, bytes, &mut check).err()
            };
            if let Some(reason) = refusal {
                eprintln!(
                    "kuva: warning: font family {:?} {reason}; its text is drawn in DejaVu Sans",
                    self.info.family
                );
                return false;
            }
            true
        });
        ok.then_some(bytes)
    }

    /// This face's text metrics, measured once on first use. A face whose file
    /// can no longer be read or parsed measures as the bundled DejaVu Sans, which
    /// is what it then draws as.
    pub(crate) fn metrics(&self) -> &Arc<FontMetrics> {
        self.metrics.get_or_init(|| {
            self.bytes()
                .and_then(|bytes| ttf_parser::Face::parse(bytes, self.index).ok())
                .map(|face| Arc::new(FontMetrics::from_face(&face)))
                .unwrap_or_else(|| Arc::clone(FontMetrics::builtin(FontStyle::Regular)))
        })
    }

    /// The `@font-face` rule that embeds this face in an SVG (base64 data URL),
    /// built once. `None` for a face inside a collection (TTC/OTC): a web font
    /// cannot pick one face out of a collection file.
    #[cfg(feature = "embed_font")]
    pub(crate) fn font_face_css(&self) -> Option<&str> {
        self.css
            .get_or_init(|| {
                let bytes = self.bytes()?;
                if ttf_parser::fonts_in_collection(bytes).is_some() {
                    return None;
                }
                let (mime, format) = if bytes.starts_with(b"OTTO") {
                    ("font/otf", "opentype")
                } else {
                    ("font/ttf", "truetype")
                };
                let stretch = match self.info.stretch {
                    1 => "50%",
                    2 => "62.5%",
                    3 => "75%",
                    4 => "87.5%",
                    6 => "112.5%",
                    7 => "125%",
                    8 => "150%",
                    9 => "200%",
                    _ => "100%",
                };
                Some(format!(
                    "@font-face{{font-family:'{family}';src:url('data:{mime};base64,{data}') \
                     format('{format}');font-weight:{weight};font-style:{style};\
                     font-stretch:{stretch};}}",
                    family = css_string(&self.info.family),
                    data = crate::encoding::base64_encode(bytes),
                    weight = self.info.weight,
                    style = if self.info.italic { "italic" } else { "normal" },
                ))
            })
            .as_deref()
    }

    /// The face as a fontdue font for the PNG backend, parsed once. GSUB
    /// glyphs are not loaded: kuva draws only the glyphs the `cmap` maps, and
    /// fontdue's GSUB pass walks coverage ranges the glyph check doesn't count.
    #[cfg(feature = "png")]
    pub(crate) fn raster_font(&self) -> Option<&fontdue::Font> {
        self.raster
            .get_or_init(|| {
                fontdue::Font::from_bytes(
                    &self.bytes()?[..],
                    fontdue::FontSettings {
                        collection_index: self.index,
                        load_substitutions: false,
                        ..fontdue::FontSettings::default()
                    },
                )
                .ok()
            })
            .as_ref()
    }
}

/// Why a font could not be registered.
#[derive(Debug)]
#[non_exhaustive]
pub enum FontError {
    /// The file or directory could not be read.
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The data is not a font kuva can read (TTF, OTF, TTC and OTC are supported).
    Parse { origin: String, reason: String },
    /// The font has no family name, so it could never be selected.
    NoFamilyName { origin: String },
    /// A directory held no font that could be registered. `skipped` lists the font
    /// files that failed and why.
    NoFonts {
        path: PathBuf,
        skipped: Vec<(PathBuf, FontError)>,
    },
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FontError::Io { path, source } => {
                write!(f, "cannot read font {}: {source}", path.display())
            }
            FontError::Parse { origin, reason } => {
                write!(f, "{origin} is not a font kuva can read: {reason}")
            }
            FontError::NoFamilyName { origin } => {
                write!(f, "{origin} has no family name, so it cannot be selected")
            }
            FontError::NoFonts { path, skipped } => {
                write!(f, "no usable fonts in {}", path.display())?;
                if !skipped.is_empty() {
                    write!(f, " ({} font file(s) could not be read)", skipped.len())?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for FontError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            FontError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// The result of [`register_fonts_dir`]: the faces registered, and the font files
/// that were skipped because they could not be read.
#[derive(Debug)]
#[non_exhaustive]
pub struct DirReport {
    pub registered: Vec<FontInfo>,
    pub skipped: Vec<(PathBuf, FontError)>,
}

/// The face each style of a family resolves to. See [`family_styles`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct FamilyStyles {
    pub regular: FontInfo,
    pub bold: FontInfo,
    pub italic: FontInfo,
    pub bold_italic: FontInfo,
}

impl FamilyStyles {
    /// The styles this family has no real face for, by name (`"regular"`, `"bold"`,
    /// `"italic"`, `"bold italic"`). kuva never synthesises a missing style: text in
    /// it uses the nearest face instead (usually the regular one), in every backend.
    pub fn missing(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.regular.italic || self.regular.weight >= BOLD_THRESHOLD {
            out.push("regular");
        }
        if self.bold.weight < BOLD_THRESHOLD {
            out.push("bold");
        }
        if !self.italic.italic {
            out.push("italic");
        }
        if self.bold_italic.weight < BOLD_THRESHOLD || !self.bold_italic.italic {
            out.push("bold italic");
        }
        out
    }
}

/// Weight at and above which a face counts as bold.
const BOLD_THRESHOLD: u16 = 600;
const REGULAR_WEIGHT: u16 = 400;
const BOLD_WEIGHT: u16 = 700;

/// Bumped on every registration, so a backend can cache what it built from the
/// registry (the PDF font database) until the registry changes.
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The registry's current generation (see [`GENERATION`]).
#[cfg_attr(not(feature = "pdf"), allow(dead_code))]
pub(crate) fn generation() -> u64 {
    GENERATION.load(std::sync::atomic::Ordering::Acquire)
}

fn registry() -> &'static RwLock<Vec<Arc<Face>>> {
    static REGISTRY: OnceLock<RwLock<Vec<Arc<Face>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| RwLock::new(Vec::new()))
}

/// Register every face in a font file (TTF, OTF, or a TTC/OTC collection).
/// Returns what was registered.
///
/// A collection may hold at most [`MAX_COLLECTION_FACES`] faces, each listed
/// once; otherwise nothing is registered and the error says why. A family
/// name record longer than [`MAX_FAMILY_NAME_CHARS`] is not used, and a file
/// larger than [`MAX_FONT_FILE_BYTES`] is refused.
///
/// Usually only the tables registration needs are read here, and the rest of
/// the file the first time one of its faces is used. If by then the file has
/// changed (a different length, modification time or, on Unix, inode, or
/// different faces when parsed in full), it is not used: a warning is printed
/// and its faces draw as the bundled DejaVu Sans.
pub fn register_font_file(path: impl AsRef<Path>) -> Result<Vec<FontInfo>, FontError> {
    let path = path.as_ref();
    let io_err = |source| FontError::Io {
        path: path.to_path_buf(),
        source,
    };
    let file = open_regular_file(path).map_err(io_err)?;
    let meta = file.metadata().map_err(io_err)?;
    if meta.len() > MAX_FONT_FILE_BYTES {
        return Err(FontError::Parse {
            origin: path.display().to_string(),
            reason: format!(
                "the file is {} bytes, more than the {MAX_FONT_FILE_BYTES} kuva reads",
                meta.len()
            ),
        });
    }
    let stamp = FileStamp::of(&meta);
    // Read only the tables registration needs; the rest of the file is read the
    // first time a face is used.
    if let Some(infos) = read_face_infos(file, path) {
        return Ok(insert(
            Arc::new(FontFile::on_disk(path.to_path_buf(), stamp, infos.clone())),
            infos,
        ));
    }
    // Anything unusual: read and parse the whole file, which also gives the
    // proper error. Read from the path again, but no more than the limit.
    let mut bytes = Vec::new();
    {
        use std::io::Read;
        open_regular_file(path)
            .and_then(|f| f.take(MAX_FONT_FILE_BYTES + 1).read_to_end(&mut bytes))
            .map_err(io_err)?;
    }
    if bytes.len() as u64 > MAX_FONT_FILE_BYTES {
        return Err(FontError::Parse {
            origin: path.display().to_string(),
            reason: format!("the file is more than the {MAX_FONT_FILE_BYTES} bytes kuva reads"),
        });
    }
    register(bytes.into(), &path.display().to_string())
}

/// Register every face in font data already in memory (for example a font
/// fetched by a web page). The same limits as [`register_font_file`] apply.
pub fn register_font_bytes(bytes: Vec<u8>) -> Result<Vec<FontInfo>, FontError> {
    register(bytes.into(), "font data")
}

/// Register every font file (`.ttf`, `.otf`, `.ttc`, `.otc`) in a directory and its
/// subdirectories, in path order. Symlinked directories are not followed.
///
/// A file that fails to parse is skipped and listed in [`DirReport::skipped`]. It is
/// an error only when the directory cannot be read or nothing in it registered.
pub fn register_fonts_dir(path: impl AsRef<Path>) -> Result<DirReport, FontError> {
    let path = path.as_ref();
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    collect_font_files(path, &mut files, &mut skipped).map_err(|source| FontError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    files.sort();

    let mut registered = Vec::new();
    for file in files {
        match register_font_file(&file) {
            Ok(infos) => registered.extend(infos),
            Err(e) => skipped.push((file, e)),
        }
    }
    if registered.is_empty() {
        return Err(FontError::NoFonts {
            path: path.to_path_buf(),
            skipped,
        });
    }
    Ok(DirReport {
        registered,
        skipped,
    })
}

/// Everything registered so far, in registration order (replaced faces excluded).
pub fn registered_fonts() -> Vec<FontInfo> {
    read_registry().iter().map(|f| f.info.clone()).collect()
}

/// Every registered font file's data, once each, with the face indices still
/// registered from it (a face replaced by a later registration is left out).
/// For backends that load fonts into their own database (PDF).
///
/// A file registered from a path is read here through [`FontFile::bytes`], with
/// the same checks as any first use, so the backend never opens the path
/// itself. A file that fails them is left out. This reads every registered
/// file the first time a PDF is made, where letting fontdb open the paths read
/// only the faces it used.
#[cfg_attr(not(feature = "pdf"), allow(dead_code))]
pub(crate) fn registered_sources() -> Vec<(Arc<[u8]>, Vec<u32>)> {
    let mut files: Vec<(Arc<FontFile>, Vec<u32>)> = Vec::new();
    for face in read_registry().iter() {
        // Also reads and checks the file.
        if face.bytes().is_none() {
            continue;
        }
        match files
            .iter_mut()
            .find(|(file, _)| Arc::ptr_eq(file, &face.file))
        {
            Some((_, indices)) => indices.push(face.index),
            None => files.push((Arc::clone(&face.file), vec![face.index])),
        }
    }
    files
        .into_iter()
        .filter_map(|(file, indices)| Some((Arc::clone(file.bytes()?), indices)))
        .collect()
}

/// The face each of kuva's four text styles resolves to in a registered family
/// (matched case-insensitively), or `None` when no face of that family is
/// registered. Use [`FamilyStyles::missing`] to warn about styles the family lacks.
pub fn family_styles(family: &str) -> Option<FamilyStyles> {
    let pick = |weight, italic| match_face(family, weight, italic).map(|f| f.info.clone());
    Some(FamilyStyles {
        regular: pick(REGULAR_WEIGHT, false)?,
        bold: pick(BOLD_WEIGHT, false)?,
        italic: pick(REGULAR_WEIGHT, true)?,
        bold_italic: pick(BOLD_WEIGHT, true)?,
    })
}

/// The registered face of `family` that CSS font matching picks for `weight` and
/// `italic`, or `None` when the family is not registered.
///
/// The CSS order, the same one fontdb (the PDF backend) applies: width first (kuva
/// always asks for normal width), then style (faces with the requested italic
/// flag, or the others when there are none; italic and oblique count as one), then
/// weight by CSS's nearest-weight rule.
pub(crate) fn match_face(family: &str, weight: u16, italic: bool) -> Option<Arc<Face>> {
    let reg = read_registry();
    let in_family: Vec<&Arc<Face>> = reg
        .iter()
        .filter(|f| same_family(&f.info.family, family))
        .collect();
    let width = closest_stretch(in_family.iter().map(|f| f.info.stretch))?;
    let in_family: Vec<&Arc<Face>> = in_family
        .into_iter()
        .filter(|f| f.info.stretch == width)
        .collect();
    let styled: Vec<&Arc<Face>> = in_family
        .iter()
        .copied()
        .filter(|f| f.info.italic == italic)
        .collect();
    let pool = if styled.is_empty() { in_family } else { styled };
    let best = closest_weight(pool.iter().map(|f| f.info.weight), weight)?;
    Some(Arc::clone(pool[best]))
}

/// Index of the weight CSS font matching picks for `desired`
/// (CSS Fonts 4, "font-weight" step of the matching algorithm):
/// - desired 400 to 500: weights from desired up to 500, then lighter (nearest
///   first), then heavier than 500 (nearest first);
/// - desired below 400: lighter or equal (nearest first), then heavier;
/// - desired above 500: heavier or equal (nearest first), then lighter.
fn closest_weight(weights: impl Iterator<Item = u16>, desired: u16) -> Option<usize> {
    let rank = |w: u16| -> (u8, u16) {
        if (400..=500).contains(&desired) {
            if (desired..=500).contains(&w) {
                (0, w - desired)
            } else if w < desired {
                (1, desired - w)
            } else {
                (2, w - desired)
            }
        } else if desired < 400 {
            if w <= desired {
                (0, desired - w)
            } else {
                (1, w - desired)
            }
        } else if w >= desired {
            (0, w - desired)
        } else {
            (1, desired - w)
        }
    };
    weights
        .enumerate()
        .min_by_key(|&(i, w)| (rank(w), i))
        .map(|(i, _)| i)
}

/// The width CSS font matching picks for a normal-width request: normal (5) when
/// present, else the nearest narrower, else the nearest wider.
fn closest_stretch(widths: impl Iterator<Item = u16>) -> Option<u16> {
    const NORMAL: u16 = 5;
    let widths: Vec<u16> = widths.collect();
    if widths.contains(&NORMAL) {
        return Some(NORMAL);
    }
    widths
        .iter()
        .copied()
        .filter(|&w| w < NORMAL)
        .max()
        .or_else(|| widths.iter().copied().filter(|&w| w > NORMAL).min())
}

/// A font family name made safe inside a single-quoted CSS string in an SVG
/// `<style>` block. The name comes from the font file, so anything beyond
/// letters, digits, space, `-`, `_` and `.` is written as a CSS hex escape: no
/// quote, backslash, `<` or `&` reaches the output.
#[cfg(feature = "embed_font")]
fn css_string(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
            out.push(c);
        } else {
            out.push_str(&format!("\\{:x} ", c as u32));
        }
    }
    out
}

fn same_family(a: &str, b: &str) -> bool {
    // Registration runs this against every face already registered, so ASCII
    // names (nearly all of them) compare without allocating.
    let lower = |s: &str| {
        s.trim()
            .chars()
            .flat_map(char::to_lowercase)
            .collect::<Vec<_>>()
    };
    if a.is_ascii() && b.is_ascii() {
        a.trim().eq_ignore_ascii_case(b.trim())
    } else {
        lower(a) == lower(b)
    }
}

fn read_registry() -> std::sync::RwLockReadGuard<'static, Vec<Arc<Face>>> {
    registry().read().unwrap_or_else(PoisonError::into_inner)
}

fn register(data: Arc<[u8]>, origin: &str) -> Result<Vec<FontInfo>, FontError> {
    // Parse every face before touching the registry, so a collection with one bad
    // face registers nothing.
    let infos = parse_faces(&data, origin)?;
    Ok(insert(Arc::new(FontFile::in_memory(data)), infos))
}

/// Add the faces of one file (face `i` of the file is `infos[i]`), replacing any
/// registered face with the same family, weight, style and stretch.
fn insert(file: Arc<FontFile>, infos: Vec<FontInfo>) -> Vec<FontInfo> {
    let mut reg = registry().write().unwrap_or_else(PoisonError::into_inner);
    for (index, info) in (0u32..).zip(&infos) {
        reg.retain(|old| {
            !(same_family(&old.info.family, &info.family)
                && old.info.weight == info.weight
                && old.info.italic == info.italic
                && old.info.stretch == info.stretch)
        });
        reg.push(Arc::new(Face {
            info: info.clone(),
            file: Arc::clone(&file),
            index,
            metrics: OnceLock::new(),
            tables_ok: OnceLock::new(),
            #[cfg(feature = "png")]
            raster: OnceLock::new(),
            #[cfg(feature = "embed_font")]
            css: OnceLock::new(),
        }));
    }
    // Still under the write lock, so a reader that sees the new generation
    // also sees the new faces.
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Release);
    infos
}

fn parse_faces(data: &[u8], origin: &str) -> Result<Vec<FontInfo>, FontError> {
    let parse_err = |reason: String| FontError::Parse {
        origin: origin.to_string(),
        reason,
    };
    let count = ttf_parser::fonts_in_collection(data).unwrap_or(1);
    if count == 0 {
        return Err(parse_err("the font collection is empty".into()));
    }
    // The count comes from the file, and each face needs a 4-byte offset after
    // the 12-byte header: a tiny file claiming billions of faces would otherwise
    // reserve memory for all of them (and trips a debug assertion in ttf-parser).
    if u64::from(count) > (data.len().saturating_sub(12) / 4) as u64 {
        return Err(parse_err(
            "the collection header claims more faces than the file holds".into(),
        ));
    }
    if data.starts_with(b"ttcf") {
        let offsets: Vec<u32> = (0..count as usize)
            .map(|i| {
                let at = 12 + 4 * i;
                u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
            })
            .collect();
        check_collection(&offsets).map_err(parse_err)?;
    }
    let mut infos = Vec::with_capacity(count as usize);
    let mut names = NameBudget::new();
    for index in 0..count {
        let face = ttf_parser::Face::parse(data, index).map_err(|e| parse_err(e.to_string()))?;
        infos.push(face_info(&face, origin, &mut names)?);
    }
    Ok(infos)
}

/// What is left of a font file's name-record allowance (see
/// [`MAX_NAME_RECORDS`]), shared by all its faces.
struct NameBudget {
    records: usize,
    bytes: usize,
}

impl NameBudget {
    fn new() -> Self {
        NameBudget {
            records: MAX_NAME_RECORDS,
            bytes: MAX_NAME_RECORD_BYTES,
        }
    }

    /// Take this face's name records from the allowance, or say why it is spent.
    fn take(&mut self, face: &ttf_parser::Face) -> Result<(), String> {
        use ttf_parser::name_id;
        for name in face.names() {
            if !matches!(
                name.name_id,
                name_id::FAMILY
                    | name_id::SUBFAMILY
                    | name_id::FULL_NAME
                    | name_id::POST_SCRIPT_NAME
                    | name_id::TYPOGRAPHIC_FAMILY
                    | name_id::TYPOGRAPHIC_SUBFAMILY
            ) {
                continue;
            }
            self.records = self.records.checked_sub(1).ok_or_else(|| {
                format!(
                    "its faces have more than {MAX_NAME_RECORDS} family, style and \
                     full-name records"
                )
            })?;
            self.bytes = self.bytes.checked_sub(name.name.len()).ok_or_else(|| {
                format!(
                    "its faces' family, style and full-name records add up to more than \
                     {MAX_NAME_RECORD_BYTES} bytes"
                )
            })?;
        }
        Ok(())
    }
}

fn face_info(
    face: &ttf_parser::Face,
    origin: &str,
    names: &mut NameBudget,
) -> Result<FontInfo, FontError> {
    names.take(face).map_err(|reason| FontError::Parse {
        origin: origin.to_string(),
        reason,
    })?;
    let family = family_name(face).ok_or_else(|| FontError::NoFamilyName {
        origin: origin.to_string(),
    })?;
    Ok(FontInfo {
        family,
        weight: face.weight().to_number(),
        italic: face.is_italic() || face.is_oblique() || face.italic_angle() != 0.0,
        stretch: face.width().to_number(),
        monospace: face.is_monospaced(),
        variable: face.is_variable(),
        restricted_embedding: matches!(
            face.permissions(),
            Some(ttf_parser::Permissions::Restricted)
        ),
    })
}

/// Largest single table [`read_face_infos`] reads; past it, the whole-file path
/// takes over.
const MAX_HEADER_TABLE_BYTES: u64 = 16 << 20;

/// Most table bytes [`read_face_infos`] reads for one file, across all its
/// faces; past it, the whole-file path takes over.
const MAX_HEADER_FILE_BYTES: u64 = 64 << 20;

/// Largest font file [`register_font_file`] reads, 512 MiB. The largest
/// common fonts, CJK collections, are a few hundred MiB at most.
pub const MAX_FONT_FILE_BYTES: u64 = 512 << 20;

/// Most family, style, full-name and PostScript-name records (name IDs 1, 2,
/// 4, 6, 16 and 17) a font file may have, over all its faces. These are the
/// records registration and the PDF backend's font database decode, once per
/// face, so a collection whose faces share one large `name` table counts it
/// once per face. Real fonts have tens to a few hundred per face.
pub const MAX_NAME_RECORDS: usize = 65_536;

/// Most bytes those records ([`MAX_NAME_RECORDS`]) may hold, over all faces of
/// a font file: 4 MiB. Real fonts have a few KiB per face.
pub const MAX_NAME_RECORD_BYTES: usize = 4 << 20;

/// Most glyph outlines one TrueType glyph may expand to through composite
/// glyphs (a glyph built from other glyphs, which may be composites too).
/// Accented letters use two to five; a glyph whose parts each use the next
/// level several times expands exponentially. A face with a glyph over this,
/// or one that uses itself, draws as the bundled DejaVu Sans.
pub const MAX_GLYPH_COMPONENTS: u64 = 1024;

/// Most outline points one TrueType glyph may expand to: the points its
/// simple glyphs declare, counted once per use through composite glyphs. A
/// simple glyph can declare up to 65,536; real glyphs have tens to a few
/// thousand. A face with a glyph over this draws as the bundled DejaVu Sans.
pub const MAX_GLYPH_POINTS: u64 = 1 << 16;

/// Most outline points all the glyphs of one TrueType face may expand to
/// together, counted as for [`MAX_GLYPH_POINTS`]. The PNG rasteriser outlines
/// every glyph the `cmap` maps when it loads a face and keeps the outlines,
/// about 40 bytes per point, so this bounds that work and memory. `loca` can
/// give many glyph ids the same bytes, and each id is counted. DejaVu Sans
/// has about 200,000 and the largest TrueType CJK font tested (AR PL UMing,
/// 27,000 glyphs) 6.6 million. A face over this draws as the bundled DejaVu
/// Sans.
pub const MAX_FACE_POINTS: u64 = 1 << 24;

/// Most steps the table checks may take for one font file, counted across
/// every face of a collection: one per glyph and per component record for
/// the composite glyph check ([`MAX_GLYPH_COMPONENTS`]), one per charstring
/// operand, operator and call for CFF outlines, one per encoding record,
/// segment and group for `cmap`, and one per subtable and kerning pair for
/// `kern`. A large font takes a few hundred thousand, a CJK collection with
/// CFF outlines tens of millions. A file over this (a `loca` table can point
/// tens of thousands of glyphs at the same run of component records) draws as
/// the bundled DejaVu Sans, and so do the faces of a collection checked after
/// the budget ran out.
pub const MAX_GLYPH_CHECK_STEPS: u64 = 1 << 26;

/// Most kerning pairs the PNG rasteriser may build from a face's `kern`
/// table when it loads it. A format 3 subtable (AAT) gives every pair of
/// glyphs a value, so it builds glyph count squared pairs: at most 2,048
/// glyphs. kuva doesn't apply kerning, but fontdue reads the table anyway. A
/// face over this draws as the bundled DejaVu Sans.
pub const MAX_KERN_PAIRS: u64 = 1 << 22;

/// Most codepoint lookups a registered face's `cmap` may ask for when the PNG
/// backend loads it. fontdue visits every codepoint each subtable claims,
/// through every encoding record, and looks each one up; a lookup in a format
/// 13 subtable scans all its groups, so those count once per group. A pan-
/// Unicode font with a few subtables needs a few hundred thousand. A face over
/// this (a single range can claim all 2^32 codes) draws as the bundled DejaVu
/// Sans.
pub const MAX_CMAP_LOOKUPS: u64 = 1 << 22;

/// Most faces a font collection (TTC/OTC) may hold. Large collections have
/// tens to a few hundred.
pub const MAX_COLLECTION_FACES: u32 = 1024;

/// Longest family name, in characters, that registration accepts. A longer
/// name record is skipped.
pub const MAX_FAMILY_NAME_CHARS: usize = 256;

/// Check a collection's face count and offsets before any per-face work: at
/// most [`MAX_COLLECTION_FACES`] faces, each at its own offset. Real
/// collections share tables between faces but never repeat a face, while a
/// crafted file can repeat one offset to claim thousands of faces.
fn check_collection(offsets: &[u32]) -> Result<(), String> {
    if offsets.len() > MAX_COLLECTION_FACES as usize {
        return Err(format!(
            "the collection has {} faces, more than the {MAX_COLLECTION_FACES} kuva reads",
            offsets.len()
        ));
    }
    let mut sorted = offsets.to_vec();
    sorted.sort_unstable();
    if sorted.windows(2).any(|w| w[0] == w[1]) {
        return Err("the collection lists the same face more than once".into());
    }
    Ok(())
}

/// The [`FontInfo`] of every face in a font file, read from the table directory
/// and the few tables it needs (`head`, `hhea`, `maxp`, `name`, `OS/2`, `post`,
/// `fvar`) without reading glyph data. `None` when anything is unusual (a short
/// or malformed directory, an oversized table, no family name); the caller then
/// reads and parses the whole file, which also gives the proper error.
fn read_face_infos(mut file: std::fs::File, path: &Path) -> Option<Vec<FontInfo>> {
    use std::io::{Read, Seek, SeekFrom};
    let len = file.metadata().ok()?.len();
    let mut budget = MAX_HEADER_FILE_BYTES;
    let mut read_at = |offset: u64, n: u64| -> Option<Vec<u8>> {
        if n > MAX_HEADER_TABLE_BYTES || n > budget || offset.checked_add(n)? > len {
            return None;
        }
        budget -= n;
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut buf = vec![0; n as usize];
        file.read_exact(&mut buf).ok()?;
        Some(buf)
    };
    let be_u32 = |b: &[u8], at: usize| u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);

    let header = read_at(0, 12)?;
    let face_offsets: Vec<u64> = if &header[..4] == b"ttcf" {
        // Each face needs a 4-byte offset, so the file bounds the count.
        let count = u64::from(be_u32(&header, 8));
        if count == 0 || count > (len - 12) / 4 {
            return None;
        }
        let raw = read_at(12, count * 4)?;
        let offsets: Vec<u32> = raw.chunks_exact(4).map(|o| be_u32(o, 0)).collect();
        // The whole-file path reports the problem.
        check_collection(&offsets).ok()?;
        offsets.into_iter().map(u64::from).collect()
    } else {
        vec![0]
    };

    let origin = path.display().to_string();
    let mut infos = Vec::with_capacity(face_offsets.len());
    let mut names = NameBudget::new();
    for offset in face_offsets {
        let dir = read_at(offset, 12)?;
        let num_tables = u64::from(u16::from_be_bytes([dir[4], dir[5]]));
        let records = read_at(offset + 12, num_tables * 16)?;
        // Outer `None`: unreadable, give up. Inner `None`: the table is absent.
        let mut table = |tag: &[u8; 4]| -> Option<Option<Vec<u8>>> {
            match records.chunks_exact(16).find(|r| &r[..4] == tag) {
                Some(r) => read_at(u64::from(be_u32(r, 8)), u64::from(be_u32(r, 12))).map(Some),
                None => Some(None),
            }
        };
        let head = table(b"head")??;
        let hhea = table(b"hhea")??;
        let maxp = table(b"maxp")??;
        let name = table(b"name")?;
        let os2 = table(b"OS/2")?;
        let post = table(b"post")?;
        let fvar = table(b"fvar")?;
        let face = ttf_parser::Face::from_raw_tables(ttf_parser::RawFaceTables {
            head: &head,
            hhea: &hhea,
            maxp: &maxp,
            name: name.as_deref(),
            os2: os2.as_deref(),
            post: post.as_deref(),
            fvar: fvar.as_deref(),
            ..Default::default()
        })
        .ok()?;
        infos.push(face_info(&face, &origin, &mut names).ok()?);
    }
    Some(infos)
}

/// The typographic family name (name ID 16), else the family name (ID 1),
/// preferring the US English record.
fn family_name(face: &ttf_parser::Face) -> Option<String> {
    use ttf_parser::name_id;
    for id in [name_id::TYPOGRAPHIC_FAMILY, name_id::FAMILY] {
        let mut first = None;
        for name in face.names() {
            if name.name_id != id {
                continue;
            }
            // UTF-16 or Mac Roman: at most 4 bytes per character. Checked
            // before decoding, so a huge record is not copied.
            if name.name.len() > 4 * MAX_FAMILY_NAME_CHARS {
                continue;
            }
            let Some(text) = name.to_string() else {
                continue;
            };
            let text = text.trim().to_string();
            if text.is_empty() || text.chars().count() > MAX_FAMILY_NAME_CHARS {
                continue;
            }
            if name.language() == ttf_parser::Language::English_UnitedStates {
                return Some(text);
            }
            first.get_or_insert(text);
        }
        if first.is_some() {
            return first;
        }
    }
    None
}

/// The codepoint lookups fontdue makes when it loads a face with this raw
/// `cmap` table: for each encoding record, the codes ttf-parser's `codepoints`
/// visits in its subtable, times the groups scanned per lookup for format 13.
/// Saturates, and stops once the count is over [`MAX_CMAP_LOOKUPS`] (the
/// result is then some value over it). Each distinct subtable is counted once
/// however many records point at it, and every record, segment and group read
/// is taken from `steps`, as subtables at different offsets can overlap. A
/// subtable that can't be read counts as 0, as fontdue skips it too.
fn cmap_lookups(cmap: &[u8], steps: &mut u64) -> Result<u64, String> {
    let u16_at = |o: usize| cmap.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    let u32_at = |o: usize| {
        cmap.get(o..o + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    fn take(steps: &mut u64, k: u64) -> Result<(), String> {
        *steps = steps.checked_sub(k).ok_or_else(too_slow)?;
        Ok(())
    }
    // Codes claimed by the subtable at `off`, times the cost of a lookup.
    let subtable = |off: usize, steps: &mut u64| -> Result<u64, String> {
        Ok(match u16_at(off) {
            Some(0) => 256,
            Some(2) => {
                // ttf-parser visits, for each high byte, one code when it
                // uses subheader 0 and `entryCount` codes from `firstCode`
                // otherwise, and stops at the first code past 0xFFFF.
                take(steps, 256)?;
                let keys = off + 6;
                let headers = keys + 512;
                let mut codes = 0u64;
                for high in 0u16..256 {
                    let Some(key) = u16_at(keys + 2 * usize::from(high)) else {
                        break;
                    };
                    let i = usize::from(key / 8);
                    let (Some(first), Some(count)) =
                        (u16_at(headers + 8 * i), u16_at(headers + 8 * i + 2))
                    else {
                        break;
                    };
                    if i == 0 {
                        codes += 1;
                        continue;
                    }
                    let Some(base) = first.checked_add(high << 8) else {
                        break;
                    };
                    codes += u64::from(count).min(0x1_0000 - u64::from(base));
                }
                codes
            }
            Some(4) => {
                let segs = usize::from(u16_at(off + 6).unwrap_or(0) / 2);
                let (ends, starts) = (off + 14, off + 16 + 2 * segs);
                let mut codes = 0u64;
                for i in 0..segs {
                    take(steps, 1)?;
                    let (Some(start), Some(end)) = (u16_at(starts + 2 * i), u16_at(ends + 2 * i))
                    else {
                        break;
                    };
                    if start == 0xFFFF && end == 0xFFFF {
                        break;
                    }
                    codes += u64::from(end.saturating_sub(start)) + 1;
                }
                codes
            }
            Some(6) => u64::from(u16_at(off + 8).unwrap_or(0)),
            Some(10) => u64::from(u32_at(off + 16).unwrap_or(0)),
            Some(f @ (12 | 13)) => {
                let groups = u64::from(u32_at(off + 12).unwrap_or(0));
                let mut codes = 0u64;
                for i in 0..groups as usize {
                    take(steps, 1)?;
                    let g = off + 16 + 12 * i;
                    let (Some(start), Some(end)) = (u32_at(g), u32_at(g + 4)) else {
                        break;
                    };
                    if end >= start {
                        codes = codes.saturating_add(u64::from(end - start) + 1);
                    }
                    if codes > MAX_CMAP_LOOKUPS {
                        break;
                    }
                }
                if f == 13 {
                    codes.saturating_mul(groups)
                } else {
                    codes
                }
            }
            _ => 0,
        })
    };
    let records = usize::from(u16_at(2).unwrap_or(0));
    // Only looked up, never iterated, so its order doesn't matter.
    let mut seen: std::collections::HashMap<usize, u64> = std::collections::HashMap::new();
    let mut total = 0u64;
    for r in 0..records {
        take(steps, 1)?;
        let Some(off) = u32_at(4 + 8 * r + 4) else {
            break;
        };
        let off = off as usize;
        let n = match seen.get(&off) {
            Some(&n) => n,
            None => {
                let n = subtable(off, steps)?;
                seen.insert(off, n);
                n
            }
        };
        total = total.saturating_add(n);
        if total > MAX_CMAP_LOOKUPS {
            break;
        }
    }
    Ok(total)
}

/// The kerning pairs fontdue builds from a `kern` table, read the way its
/// `TableKern::new` reads it: subtables in order until the first horizontal
/// format 0 (one pair per record) or format 3 (glyph count squared) one.
/// fontdue moves past a subtable by its stated length, which can be 0, so
/// each subtable visited takes a step from `steps`.
fn kern_pairs(kern: &[u8], steps: &mut u64) -> Result<u64, String> {
    let u8_at = |o: usize| kern.get(o).copied();
    let u16_at = |o: usize| kern.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    let u32_at = |o: usize| {
        kern.get(o..o + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (apple, subtables, mut at) = match u16_at(0) {
        Some(0) => (false, u16_at(2).map(u32::from), 4),
        Some(1) => (true, u32_at(4), 8),
        _ => return Ok(0),
    };
    for _ in 0..subtables.unwrap_or(0) {
        *steps = steps.checked_sub(1).ok_or_else(too_slow)?;
        let start = at;
        // (length, format, horizontal, header size)
        let header = if apple {
            (|| {
                let length = u32_at(start)? as usize;
                let cov = u8_at(start + 4)?;
                Some((length, u8_at(start + 5)?, cov & 0x80 == 0, 8))
            })()
        } else {
            (|| {
                let length = usize::from(u16_at(start + 2)?);
                let format = u8_at(start + 4)?;
                Some((length, format, u8_at(start + 5)? & 1 == 1, 6))
            })()
        };
        let Some((length, format, horizontal, size)) = header else {
            return Ok(0);
        };
        match format {
            0 | 3 if horizontal => {
                let n = u64::from(u16_at(start + size).unwrap_or(0));
                return Ok(if format == 0 { n } else { n * n });
            }
            0 | 3 => at = start + size,
            _ => at = start + length,
        }
    }
    Ok(0)
}

/// The refusal for a file whose table checks ran out of steps.
fn too_slow() -> String {
    format!(
        "has tables that take more than {MAX_GLYPH_CHECK_STEPS} steps to check \
         (counted over all faces of a collection)"
    )
}

/// Run the checks a face needs before its bytes go to an outliner or the PNG
/// rasteriser's loader: [`glyph_components_ok`] for a `glyf` table,
/// [`super::cff::charstrings_ok`] for a `CFF` table, [`cmap_lookups`] for
/// `cmap` and [`kern_pairs`] for `kern`, each once per table of the file and
/// all from the file's one step budget. A `CFF2` table (variable OpenType
/// outlines) is refused: its `blend` operator changes the operand stack by an
/// amount set in the variation store, which the charstring check doesn't read
/// yet.
fn tables_ok(face: &ttf_parser::Face, file: &[u8], check: &mut OutlineCheck) -> Result<(), String> {
    use ttf_parser::{head::IndexToLocationFormat, Tag};
    let raw = face.raw_face();
    if raw.table(Tag::from_bytes(b"CFF2")).is_some() {
        return Err(
            "has CFF2 outlines (variable OpenType), which kuva doesn't check yet".to_string(),
        );
    }
    // A table's place in the file: its slice always points into `file`.
    let range = |t: &[u8]| (t.as_ptr() as usize - file.as_ptr() as usize, t.len());
    let mut run = |key: TableKey, f: &dyn Fn(&mut u64) -> Result<(), String>| {
        if let Some((_, result)) = check.done.iter().find(|(k, _)| *k == key) {
            return result.clone();
        }
        let result = f(&mut check.steps);
        check.done.push((key, result.clone()));
        result
    };
    if let (Some(glyf), Some(loca)) = (
        raw.table(Tag::from_bytes(b"glyf")),
        raw.table(Tag::from_bytes(b"loca")),
    ) {
        let long = face.tables().head.index_to_location_format == IndexToLocationFormat::Long;
        let key = TableKey::Glyf(range(glyf), range(loca), long, face.number_of_glyphs());
        run(key, &|steps| glyph_components_ok(face, steps))?;
    }
    if let Some(cff) = raw.table(Tag::from_bytes(b"CFF ")) {
        run(TableKey::Cff(range(cff)), &|steps| {
            super::cff::charstrings_ok(cff, steps, &too_slow)
        })?;
    }
    if let Some(cmap) = raw.table(Tag::from_bytes(b"cmap")) {
        run(TableKey::Cmap(range(cmap)), &|steps| {
            if cmap_lookups(cmap, steps)? > MAX_CMAP_LOOKUPS {
                return Err(format!(
                    "has a cmap that claims more than {MAX_CMAP_LOOKUPS} codepoint lookups"
                ));
            }
            Ok(())
        })?;
    }
    if let Some(kern) = raw.table(Tag::from_bytes(b"kern")) {
        run(TableKey::Kern(range(kern)), &|steps| {
            if kern_pairs(kern, steps)? > MAX_KERN_PAIRS {
                return Err(format!(
                    "has a kern table with more than {MAX_KERN_PAIRS} kerning pairs"
                ));
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Does every glyph of a TrueType face expand to at most
/// [`MAX_GLYPH_COMPONENTS`] outlines and [`MAX_GLYPH_POINTS`] points, with no
/// glyph using itself, and do all its glyphs together expand to at most
/// [`MAX_FACE_POINTS`] points? Each glyph's expansion is counted once from its
/// parts' counts, and each glyph may have at most [`MAX_GLYPH_COMPONENTS`]
/// component records, so the work is linear in the number of glyphs however
/// they nest. It is also taken from `steps`, the file's
/// [`MAX_GLYPH_CHECK_STEPS`] budget, because `loca` can point many glyphs at
/// the same records and a collection's faces can share one `glyf`. The error
/// is the reason, worded to follow "font family X". Faces without a `glyf`
/// table (CFF outlines) pass.
fn glyph_components_ok(face: &ttf_parser::Face, steps: &mut u64) -> Result<(), String> {
    use ttf_parser::{head::IndexToLocationFormat, Tag};
    let too_many = || {
        format!(
            "has a glyph built from more than {MAX_GLYPH_COMPONENTS} component outlines \
             (or one that uses itself)"
        )
    };
    let raw = face.raw_face();
    let (Some(glyf), Some(loca)) = (
        raw.table(Tag::from_bytes(b"glyf")),
        raw.table(Tag::from_bytes(b"loca")),
    ) else {
        return Ok(());
    };
    let long = face.tables().head.index_to_location_format == IndexToLocationFormat::Long;
    let n = usize::from(face.number_of_glyphs());
    let offset = |i: usize| -> Option<usize> {
        if long {
            let b = loca.get(i * 4..i * 4 + 4)?;
            Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
        } else {
            let b = loca.get(i * 2..i * 2 + 2)?;
            Some(usize::from(u16::from_be_bytes([b[0], b[1]])) * 2)
        }
    };
    // Take `k` steps from the budget, or fail when it has run out.
    let mut take = |k: u64| -> Result<(), String> {
        *steps = steps.checked_sub(k).ok_or_else(too_slow)?;
        Ok(())
    };
    // The glyph ids in a composite glyph's component records, read with one
    // of the two record layouts in use. ttf-parser (the PNG rasteriser and the
    // PDF backend's font database) reads argument bytes only when
    // ARGS_ARE_XY_VALUES (0x0002) is set and tests the 2x2 transform flag
    // first; read-fonts (the PDF backend's outlines) always reads them and
    // tests the single scale flag first. They agree on every record with
    // 0x0002 set and at most one of the three transform flags. Ids that are
    // out of range are kept, so they count toward the per-glyph cap.
    let records = |data: &[u8], ttf_parser_layout: bool| -> Result<Vec<usize>, ()> {
        let mut out = Vec::new();
        let mut at = 10;
        while let Some(b) = data.get(at..at + 4) {
            if out.len() as u64 >= MAX_GLYPH_COMPONENTS {
                return Err(());
            }
            let flags = u16::from_be_bytes([b[0], b[1]]);
            out.push(usize::from(u16::from_be_bytes([b[2], b[3]])));
            at += 4;
            let args = if flags & 0x0001 != 0 { 4 } else { 2 };
            if ttf_parser_layout {
                at += if flags & 0x0002 != 0 { args } else { 0 };
                at += if flags & 0x0080 != 0 {
                    8
                } else if flags & 0x0040 != 0 {
                    4
                } else if flags & 0x0008 != 0 {
                    2
                } else {
                    0
                };
            } else {
                at += args;
                at += if flags & 0x0008 != 0 {
                    2
                } else if flags & 0x0040 != 0 {
                    4
                } else if flags & 0x0080 != 0 {
                    8
                } else {
                    0
                };
            }
            if flags & 0x0020 == 0 {
                break;
            }
        }
        Ok(out)
    };
    // The glyphs a composite glyph is built from, under either layout (both
    // lists when they differ, so the count covers what either parser draws),
    // and the points a simple glyph declares: the last contour's end point
    // plus one, which is how many points both parsers step through. No parts
    // and no points for a glyph that can't be read.
    let mut parts = |g: usize| -> Result<(Vec<usize>, u64), String> {
        take(1)?;
        let (Some(start), Some(end)) = (offset(g), offset(g + 1)) else {
            return Ok((Vec::new(), 0));
        };
        let Some(data) = glyf.get(start..end) else {
            return Ok((Vec::new(), 0));
        };
        if data.len() < 10 {
            return Ok((Vec::new(), 0));
        }
        let contours = i16::from_be_bytes([data[0], data[1]]);
        if contours >= 0 {
            let last = 10 + 2 * usize::from(contours.unsigned_abs());
            let points = match data.get(last.saturating_sub(2)..last) {
                Some(b) if contours > 0 => u64::from(u16::from_be_bytes([b[0], b[1]])) + 1,
                _ => 0,
            };
            return Ok((Vec::new(), points));
        }
        let a = records(data, true).map_err(|()| too_many())?;
        let b = records(data, false).map_err(|()| too_many())?;
        take((a.len() + b.len()) as u64)?;
        Ok((if a == b { a } else { [a, b].concat() }, 0))
    };

    const NEW: u64 = 0;
    const ON_STACK: u64 = u64::MAX;
    // Expanded outline count per glyph, NEW until visited, and expanded
    // points per glyph once its count is known.
    let mut count = vec![NEW; n];
    let mut points = vec![0u64; n];
    let mut face_points = 0u64;
    for root in 0..n {
        if count[root] != NEW {
            continue;
        }
        // Depth-first with an explicit stack: (glyph, its parts, its own
        // points, next part).
        count[root] = ON_STACK;
        let (ps, own) = parts(root)?;
        let mut stack = vec![(root, ps, own, 0usize)];
        while let Some((g, ps, own, next)) = stack.last_mut() {
            if let Some(&p) = ps.get(*next) {
                *next += 1;
                if p >= n {
                    continue;
                }
                match count[p] {
                    ON_STACK => return Err(too_many()), // uses itself
                    NEW => {
                        count[p] = ON_STACK;
                        let (pp, pown) = parts(p)?;
                        stack.push((p, pp, pown, 0));
                    }
                    _ => {}
                }
                continue;
            }
            let g = *g;
            let total = ps
                .iter()
                .filter(|&&p| p < n)
                .fold(1u64, |acc, &p| acc.saturating_add(count[p]));
            if total > MAX_GLYPH_COMPONENTS {
                return Err(too_many());
            }
            let pts = ps
                .iter()
                .filter(|&&p| p < n)
                .fold(*own, |acc, &p| acc.saturating_add(points[p]));
            if pts > MAX_GLYPH_POINTS {
                return Err(format!(
                    "has a glyph with more than {MAX_GLYPH_POINTS} outline points"
                ));
            }
            count[g] = total;
            points[g] = pts;
            // Every glyph id is counted, even ids `loca` gives the same bytes:
            // the rasteriser outlines each id it loads.
            face_points += pts;
            if face_points > MAX_FACE_POINTS {
                return Err(format!(
                    "has glyphs with more than {MAX_FACE_POINTS} outline points in all"
                ));
            }
            stack.pop();
        }
    }
    Ok(())
}

/// Is the face's table directory sorted by tag, with no tag twice? The
/// OpenType spec requires it. Lookups by binary search (ttf-parser's
/// `RawFace::table`, read-fonts) and by a scan that keeps the last match
/// (ttf-parser's `Face::parse`) find the same tables only then.
fn directory_sorted(raw: &ttf_parser::RawFace) -> bool {
    let mut last: Option<u32> = None;
    for record in raw.table_records {
        if last.is_some_and(|t| t >= record.tag.0) {
            return false;
        }
        last = Some(record.tag.0);
    }
    true
}

fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "ttf" | "otf" | "ttc" | "otc"
            )
        })
        .unwrap_or(false)
}

/// Collect font files under `dir`. An unreadable subdirectory is recorded in
/// `skipped`; only an unreadable `dir` itself is an error.
fn collect_font_files(
    dir: &Path,
    files: &mut Vec<PathBuf>,
    skipped: &mut Vec<(PathBuf, FontError)>,
) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            if let Err(source) = collect_font_files(&path, files, skipped) {
                skipped.push((
                    path.clone(),
                    FontError::Io {
                        path: path.clone(),
                        source,
                    },
                ));
            }
        } else if (file_type.is_file() || (file_type.is_symlink() && path.is_file()))
            && is_font_file(&path)
        {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw_cmap(bytes: &[u8]) -> &[u8] {
        ttf_parser::Face::parse(bytes, 0)
            .unwrap()
            .raw_face()
            .table(ttf_parser::Tag::from_bytes(b"cmap"))
            .unwrap()
    }

    /// The bundled faces are far under the limit, so ordinary fonts load.
    #[cfg(feature = "png")]
    #[test]
    fn real_fonts_are_far_under_the_cmap_limit() {
        for bytes in [
            crate::fonts::dejavu_sans(),
            crate::fonts::dejavu_sans_bold(),
            crate::fonts::dejavu_sans_mono(),
        ] {
            let n = cmap_lookups(raw_cmap(bytes), &mut MAX_GLYPH_CHECK_STEPS.clone()).unwrap();
            assert!((1_000..MAX_CMAP_LOOKUPS / 10).contains(&n), "{n}");
        }
    }

    #[test]
    fn crafted_cmaps_count_every_claimed_code() {
        use crate::render::text_metrics::test_font::{cmap, font, format12, format13};
        let lookups = |c: Vec<u8>| {
            cmap_lookups(raw_cmap(&font("Kuva Cmap Count", c)), &mut u64::MAX.clone()).unwrap()
        };
        // One group: its codes. Format 13 also pays for scanning its groups.
        assert_eq!(lookups(cmap(1, format12(&[(0x20, 0x7E, 1)]))), 95);
        let two = [(0x20, 0x7E, 1), (0x100, 0x100, 1)];
        assert_eq!(lookups(cmap(1, format13(&two))), 96 * 2);
        // Each encoding record pays again, and the sum saturates.
        assert_eq!(lookups(cmap(3, format12(&[(0x20, 0x7E, 1)]))), 3 * 95);
        assert_eq!(lookups(cmap(1, format12(&[(0, u32::MAX, 1)]))), 1u64 << 32);
        assert!(lookups(cmap(1, format12(&[(0, u32::MAX, 1)]))) > MAX_CMAP_LOOKUPS);
    }

    /// Reading the header tables of a collection stops at
    /// `MAX_HEADER_FILE_BYTES` for the whole file, even when every face shares
    /// one large table; registration then reads the whole file instead.
    #[test]
    fn header_reads_stop_at_the_file_budget() {
        use crate::render::text_metrics::test_font::{
            collection_sharing_tables, font_with_name_padding,
        };
        let face = font_with_name_padding("Kuva Big Name", 9 << 20);
        let path = std::env::temp_dir().join(format!("kuva-budget-{}.ttc", std::process::id()));
        // 8 faces x 9 MiB of name table: over the 64 MiB budget.
        std::fs::write(&path, collection_sharing_tables(&face, 8)).unwrap();
        assert!(read_face_infos(std::fs::File::open(&path).unwrap(), &path).is_none());
        let infos = register_font_file(&path).unwrap();
        assert_eq!(infos.len(), 8);
        assert!(infos.iter().all(|i| i.family == "Kuva Big Name"));

        // 6 faces (54 MiB) stay within it.
        std::fs::write(&path, collection_sharing_tables(&face, 6)).unwrap();
        assert_eq!(
            read_face_infos(std::fs::File::open(&path).unwrap(), &path).map(|v| v.len()),
            Some(6)
        );
        std::fs::remove_file(&path).ok();
    }

    /// The registered face of `family` (one face per test family).
    fn face_of(family: &str) -> Arc<Face> {
        read_registry()
            .iter()
            .find(|f| f.info.family == family)
            .cloned()
            .expect("registered")
    }

    /// What `register_font_file` keeps for `path`, without adding it to the
    /// registry. A test that swaps the file before its first read uses this:
    /// another test that reads every registered file (any PDF render does)
    /// could otherwise read it before the swap.
    fn on_disk(path: &Path) -> FontFile {
        let file = open_regular_file(path).unwrap();
        let stamp = FileStamp::of(&file.metadata().unwrap());
        let infos = read_face_infos(file, path).expect("header read");
        FontFile::on_disk(path.to_path_buf(), stamp, infos)
    }

    fn temp_font_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("kuva-swap-{tag}-{}.ttf", std::process::id()))
    }

    /// Finding 01Jy4zch: registration reads a few tables and keeps the path, and
    /// the whole file is read on first use. A file swapped in between must not
    /// be used, or SVG embedding would copy whatever it now is into the output.
    #[test]
    fn an_unchanged_file_is_read_on_first_use() {
        use crate::render::text_metrics::test_font::font_with_name_padding;
        let font = font_with_name_padding("Kuva Swap Same", 0);
        let path = temp_font_path("same");
        std::fs::write(&path, &font).unwrap();
        register_font_file(&path).unwrap();
        let face = face_of("Kuva Swap Same");
        assert_eq!(face.bytes().map(|b| b.to_vec()), Some(font));
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_file_renamed_over_the_registered_one_is_not_read() {
        use crate::render::text_metrics::test_font::font_with_name_padding;
        let path = temp_font_path("renamed");
        let other = temp_font_path("renamed-new");
        std::fs::write(&path, font_with_name_padding("Kuva Swap Rnmd", 0)).unwrap();
        let file = on_disk(&path);
        // Same length, a valid font, but a different file.
        std::fs::write(&other, font_with_name_padding("Kuva Swap Othr", 0)).unwrap();
        std::fs::rename(&other, &path).unwrap();
        assert!(file.bytes().is_none());
        std::fs::remove_file(&path).ok();
    }

    /// The same font with other bytes in its padding parses to the same faces,
    /// so here only the stamp (a new inode from the rename) catches the swap.
    #[test]
    fn a_swapped_file_with_the_same_faces_is_not_read() {
        use crate::render::text_metrics::test_font::font_with_name_padding;
        let font = font_with_name_padding("Kuva Swap Padd", 4096);
        let at = font
            .windows(4096)
            .position(|w| w.iter().all(|&b| b == 0))
            .expect("padding");
        let mut secret = font.clone();
        secret[at..at + 4096].fill(b's');
        assert_eq!(
            parse_faces(&secret, "").unwrap(),
            parse_faces(&font, "").unwrap(),
            "the swap should parse the same, so only the stamp is tested"
        );
        let path = temp_font_path("padd");
        let other = temp_font_path("padd-new");
        std::fs::write(&path, &font).unwrap();
        let file = on_disk(&path);
        std::fs::write(&other, &secret).unwrap();
        std::fs::rename(&other, &path).unwrap();
        assert!(file.bytes().is_none());
        std::fs::remove_file(&path).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_retargeted_symlink_is_not_read() {
        use crate::render::text_metrics::test_font::font_with_name_padding;
        let target = temp_font_path("link-target");
        let secret = temp_font_path("link-secret");
        let link = temp_font_path("link");
        let font = font_with_name_padding("Kuva Swap Link", 0);
        std::fs::write(&target, &font).unwrap();
        std::fs::write(&secret, vec![b's'; font.len()]).unwrap();
        std::fs::remove_file(&link).ok();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let file = on_disk(&link);
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        assert!(file.bytes().is_none());
        for p in [&target, &secret, &link] {
            std::fs::remove_file(p).ok();
        }
    }

    /// Rewritten in place with the same length and the modification time put
    /// back, the stamp matches; parsing the file in full still catches it.
    #[test]
    fn a_file_rewritten_in_place_with_its_old_stamp_is_not_read() {
        use crate::render::text_metrics::test_font::font_with_name_padding;
        // Family names of one length, so every font here has the same size.
        for (family, replacement) in [
            (
                "Kuva Swap Fnt1",
                font_with_name_padding("Kuva Swap Fnt2", 0),
            ),
            (
                "Kuva Swap Txt1",
                vec![b's'; font_with_name_padding("Kuva Swap Txt1", 0).len()],
            ),
        ] {
            let path = temp_font_path(family.rsplit(' ').next().unwrap());
            let font = font_with_name_padding(family, 0);
            assert_eq!(replacement.len(), font.len());
            std::fs::write(&path, &font).unwrap();
            let file = on_disk(&path);
            let mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
            let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
            {
                use std::io::Write;
                (&f).write_all(&replacement).unwrap();
            }
            f.set_modified(mtime).unwrap();
            drop(f);
            assert_eq!(
                FileStamp::of(&std::fs::metadata(&path).unwrap()),
                file.disk.as_ref().unwrap().stamp,
                "the stamp should match, so only the parse check is tested"
            );
            assert!(file.bytes().is_none(), "{family}");
            std::fs::remove_file(&path).ok();
        }
    }

    #[test]
    fn a_file_over_the_size_limit_is_refused() {
        let path = temp_font_path("huge");
        // Sparse: no disk space is used, and nothing is read past the length.
        let f = std::fs::File::create(&path).unwrap();
        f.set_len(MAX_FONT_FILE_BYTES + 1).unwrap();
        drop(f);
        match register_font_file(&path) {
            Err(FontError::Parse { reason, .. }) => {
                // The size check before any reading, not the cap on the fallback
                // read (which only matters if the file grows between the two).
                assert!(
                    reason.contains("is 536870913 bytes, more than the 536870912"),
                    "{reason}"
                )
            }
            other => panic!("{other:?}"),
        }
        std::fs::remove_file(&path).ok();
    }

    /// A font whose glyphs from 2 on are the given composites (glyph 1 is a
    /// square), checked with [`glyph_components_ok`].
    fn components_ok(composites: Vec<Vec<u16>>) -> bool {
        use crate::render::text_metrics::test_font::{cmap, font_spec, format12, Spec};
        let n = 2 + composites.len();
        let bytes = font_spec(
            "Kuva Components",
            cmap(1, format12(&[(0x41, 0x5A, 1)])),
            &Spec {
                advances: vec![500; n],
                square: Some(500),
                composites,
                ..Spec::default()
            },
        );
        let face = ttf_parser::Face::parse(&bytes, 0).unwrap();
        assert_eq!(usize::from(face.number_of_glyphs()), n);
        glyph_components_ok(&face, &mut MAX_GLYPH_CHECK_STEPS.clone()).is_ok()
    }

    #[test]
    fn ordinary_composites_pass_the_component_check() {
        // An accent stack two levels deep, and no composites at all.
        assert!(components_ok(vec![vec![1, 1], vec![2, 1, 1]]));
        assert!(components_ok(vec![]));
        // Parts that don't exist are drawn as nothing and count as nothing.
        assert!(components_ok(vec![vec![1, 900]]));
    }

    #[test]
    fn the_component_limit_counts_every_outline_once_per_use() {
        // A glyph of k parts expands to k + 1 outlines (itself and its parts).
        let k = (MAX_GLYPH_COMPONENTS - 1) as usize;
        assert!(components_ok(vec![vec![1; k]]));
        assert!(!components_ok(vec![vec![1; k + 1]]));
        // Nested: 4 levels of 6 copies is 1 + 6 + 36 + 216 + 1296 = 1555.
        let nested: Vec<Vec<u16>> = (1..=4).map(|prev| vec![prev; 6]).collect();
        assert!(!components_ok(nested));
        // 3 levels of 6 is 259.
        let nested: Vec<Vec<u16>> = (1..=3).map(|prev| vec![prev; 6]).collect();
        assert!(components_ok(nested));
    }

    #[test]
    fn glyphs_that_use_themselves_fail_the_component_check() {
        assert!(!components_ok(vec![vec![2]]));
        // 2 -> 3 -> 2
        assert!(!components_ok(vec![vec![3], vec![1, 2]]));
    }

    /// The header-only reading at registration and the full parse at first use
    /// must agree on an untouched file, or every on-disk font would be refused.
    #[test]
    fn header_and_full_parse_agree_on_the_test_fonts() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/fonts");
        let mut n = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if !is_font_file(&path) {
                continue;
            }
            let header =
                read_face_infos(std::fs::File::open(&path).unwrap(), &path).expect("header read");
            let full = parse_faces(&std::fs::read(&path).unwrap(), "").unwrap();
            assert_eq!(header, full, "{}", path.display());
            n += 1;
        }
        assert!(n >= 2, "{n} test fonts");
    }

    fn pick(weights: &[u16], desired: u16) -> u16 {
        weights[closest_weight(weights.iter().copied(), desired).unwrap()]
    }

    #[test]
    fn regular_prefers_400_to_500_then_lighter_then_heavier() {
        assert_eq!(pick(&[300, 400, 700], 400), 400);
        assert_eq!(pick(&[300, 500, 700], 400), 500);
        assert_eq!(pick(&[200, 300, 700], 400), 300);
        assert_eq!(pick(&[600, 900], 400), 600);
    }

    #[test]
    fn bold_prefers_heavier_then_lighter() {
        assert_eq!(pick(&[400, 700, 900], 700), 700);
        assert_eq!(pick(&[400, 800, 900], 700), 800);
        assert_eq!(pick(&[300, 400, 600], 700), 600);
        assert_eq!(pick(&[400], 700), 400);
    }

    #[test]
    fn light_and_black_only_family() {
        // Regular text gets Light, bold gets Black: the case from the design notes.
        assert_eq!(pick(&[300, 900], 400), 300);
        assert_eq!(pick(&[300, 900], 700), 900);
    }

    #[test]
    fn light_request_prefers_lighter() {
        assert_eq!(pick(&[100, 400], 300), 100);
        assert_eq!(pick(&[400, 500], 300), 400);
    }

    #[test]
    fn empty_pool_has_no_match() {
        assert_eq!(closest_weight(std::iter::empty(), 400), None);
    }

    #[test]
    fn normal_width_wins_then_narrower_then_wider() {
        assert_eq!(closest_stretch([3, 5, 7].into_iter()), Some(5));
        assert_eq!(closest_stretch([2, 3, 7].into_iter()), Some(3));
        assert_eq!(closest_stretch([6, 8].into_iter()), Some(6));
        assert_eq!(closest_stretch(std::iter::empty()), None);
    }

    #[cfg(feature = "embed_font")]
    #[test]
    fn css_string_escapes_everything_that_could_break_out() {
        assert_eq!(css_string("DejaVu Serif"), "DejaVu Serif");
        let nasty = css_string("x'</style><script>&\\");
        for bad in ['\'', '<', '>', '&'] {
            assert!(!nasty.contains(bad), "{nasty}");
        }
        assert!(nasty.starts_with("x\\27 "), "{nasty}");
    }

    #[test]
    fn family_names_compare_case_insensitively() {
        assert!(same_family("DejaVu Serif", " dejavu serif "));
        assert!(!same_family("DejaVu Serif", "DejaVu Sans"));
    }

    #[test]
    fn font_file_extensions() {
        assert!(is_font_file(Path::new("a/Inter-Bold.TTF")));
        assert!(is_font_file(Path::new("x.otc")));
        assert!(!is_font_file(Path::new("LICENSE")));
        assert!(!is_font_file(Path::new("font.woff2")));
    }

    #[test]
    fn missing_lists_styles_without_a_real_face() {
        let face = |weight, italic| FontInfo {
            family: "X".into(),
            weight,
            italic,
            stretch: 5,
            monospace: false,
            variable: false,
            restricted_embedding: false,
        };
        let only_regular = FamilyStyles {
            regular: face(400, false),
            bold: face(400, false),
            italic: face(400, false),
            bold_italic: face(400, false),
        };
        assert_eq!(only_regular.missing(), ["bold", "italic", "bold italic"]);
        let full = FamilyStyles {
            regular: face(400, false),
            bold: face(700, false),
            italic: face(400, true),
            bold_italic: face(700, true),
        };
        assert!(full.missing().is_empty());
    }

    /// Steps the glyph check takes on `bytes` (face 0), or its refusal.
    fn check(bytes: &[u8]) -> Result<u64, String> {
        let face = ttf_parser::Face::parse(bytes, 0).unwrap();
        let mut steps = MAX_GLYPH_CHECK_STEPS;
        glyph_components_ok(&face, &mut steps)?;
        Ok(MAX_GLYPH_CHECK_STEPS - steps)
    }

    /// A font whose glyph 31 is built from four copies of glyph 30, and so on
    /// down to the square glyph 1, with component records from `record`.
    fn nested_font(family: &str, record: fn(u16, bool) -> Vec<u8>) -> Vec<u8> {
        use crate::render::text_metrics::test_font::{cmap, font_spec, format12, Spec};
        font_spec(
            family,
            cmap(1, format12(&[(0x41, 0x41, 1)])),
            &Spec {
                advances: vec![600; 32],
                square: Some(700),
                composites: (1..=30).map(|prev| vec![prev; 4]).collect(),
                component_record: record,
                ..Spec::default()
            },
        )
    }

    /// Real fonts (DejaVu has thousands of composite glyphs) have sorted
    /// directories and pass the glyph check far inside the step budget.
    #[cfg(feature = "png")]
    #[test]
    fn real_fonts_pass_the_glyph_check() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/fonts");
        let serif = std::fs::read(dir.join("DejaVuSerif.ttf")).unwrap();
        for bytes in [
            crate::fonts::dejavu_sans(),
            crate::fonts::dejavu_sans_bold(),
            crate::fonts::dejavu_sans_mono(),
            &serif[..],
        ] {
            let face = ttf_parser::Face::parse(bytes, 0).unwrap();
            assert!(directory_sorted(face.raw_face()));
            let steps = check(bytes).unwrap();
            assert!(
                (1_000..MAX_GLYPH_CHECK_STEPS / 100).contains(&steps),
                "{steps}"
            );
        }
    }

    /// Finding 01ASEDnm: the check looks tables up by binary search, and
    /// ttf-parser's `Face::parse` keeps the last record for a tag, so they can
    /// disagree unless the directory is sorted with no tag twice.
    #[test]
    fn unsorted_or_repeated_directories_are_refused() {
        use crate::render::text_metrics::test_font::{move_record_to_end, table_records};
        let font = nested_font(
            "Kuva Dir",
            crate::render::text_metrics::test_font::xy_offset_record,
        );
        let sorted = |b: &[u8]| directory_sorted(ttf_parser::Face::parse(b, 0).unwrap().raw_face());
        assert!(sorted(&font));
        let moved = move_record_to_end(&font, b"glyf");
        assert!(!sorted(&moved));
        // The glyf table can't be found by binary search, so the glyph check
        // alone would pass the face that ttf-parser outlines without end.
        assert!(check(&moved).is_ok());
        assert!(check(&font).is_err());
        // A second `cmap` record in place of the `glyf` one: sorted otherwise.
        let mut repeated = font.clone();
        let records = table_records(&font);
        let (cmap_at, _) = records[0];
        let (glyf_at, tag) = records[1];
        assert_eq!(&tag, b"glyf");
        repeated.copy_within(cmap_at..cmap_at + 16, glyf_at);
        assert!(!sorted(&repeated));
    }

    /// Contours ttf-parser draws for glyph `g`.
    fn contours(face: &ttf_parser::Face, g: u16) -> usize {
        struct Count(usize);
        impl ttf_parser::OutlineBuilder for Count {
            fn move_to(&mut self, _: f32, _: f32) {
                self.0 += 1;
            }
            fn line_to(&mut self, _: f32, _: f32) {}
            fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
            fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
            fn close(&mut self) {}
        }
        let mut count = Count(0);
        face.outline_glyph(ttf_parser::GlyphId(g), &mut count);
        count.0
    }

    /// Finding 01ASEDnm: ttf-parser and read-fonts split some component
    /// records differently; the check counts the parts both see.
    #[test]
    fn components_are_counted_as_either_parser_reads_them() {
        use crate::render::text_metrics::test_font::{
            point_args_record, point_match_record, two_scale_record, xy_offset_record,
        };
        for (name, record) in [
            ("xy", xy_offset_record as fn(u16, bool) -> Vec<u8>),
            ("point", point_match_record),
            ("two scales", two_scale_record),
        ] {
            let font = nested_font("Kuva Records", record);
            let face = ttf_parser::Face::parse(&font, 0).unwrap();
            // ttf-parser sees four parts in each glyph: glyph 3 is four copies
            // of glyph 2, which is four squares. That is 4^30 outlines at 31.
            assert_eq!(contours(&face, 3), 16, "{name}");
            assert!(
                check(&font).unwrap_err().contains("component outlines"),
                "{name}"
            );
        }
        // Here ttf-parser sees one part per glyph (and an id past the last
        // glyph), and read-fonts, which the PDF backend outlines with, four.
        {
            let name = "point with arguments";
            let font = nested_font("Kuva Records", point_args_record);
            let face = ttf_parser::Face::parse(&font, 0).unwrap();
            assert_eq!(contours(&face, 3), 1, "{name}");
            assert!(
                check(&font).unwrap_err().contains("component outlines"),
                "{name}"
            );
        }
    }

    /// Finding 013aa5y4: a glyph may have at most MAX_GLYPH_COMPONENTS
    /// component records, counting ones that point past the last glyph.
    #[test]
    fn a_glyph_with_too_many_component_records_is_refused() {
        use crate::render::text_metrics::test_font::{
            cmap, font_spec, format12, out_of_range_record, Spec,
        };
        let font = |records: usize| {
            font_spec(
                "Kuva Many Parts",
                cmap(1, format12(&[(0x41, 0x41, 1)])),
                &Spec {
                    advances: vec![600; 3],
                    square: Some(700),
                    composites: vec![vec![0; records]],
                    component_record: out_of_range_record,
                    ..Spec::default()
                },
            )
        };
        let limit = MAX_GLYPH_COMPONENTS as usize;
        assert!(check(&font(limit)).is_ok());
        assert!(check(&font(limit + 1)).is_err());
    }

    /// Finding 013aa5y4: `loca` can point many glyphs at the same records.
    /// Each scan is charged to the budget, so the work stays bounded however
    /// the ranges overlap.
    #[test]
    fn overlapping_glyph_ranges_are_charged_to_the_step_budget() {
        use crate::render::text_metrics::test_font::{
            cmap, font_spec, format12, out_of_range_record, overlap_glyph_2, Spec,
        };
        let font = font_spec(
            "Kuva Overlap",
            cmap(1, format12(&[(0x41, 0x41, 1)])),
            &Spec {
                advances: vec![600; 2000],
                square: Some(700),
                composites: vec![vec![0; 1000]],
                component_record: out_of_range_record,
                ..Spec::default()
            },
        );
        let disjoint = check(&font).unwrap();
        let overlapping = check(&overlap_glyph_2(&font)).unwrap();
        // One step per glyph, and 1000 records read with both layouts for
        // glyph 2 alone, or for each of the 999 even glyphs from 2 to 1998.
        assert_eq!(disjoint, 2000 + 2000);
        assert_eq!(overlapping, 2000 + 999 * 2000);
        let face_bytes = overlap_glyph_2(&font);
        let face = ttf_parser::Face::parse(&face_bytes, 0).unwrap();
        let mut steps = overlapping - 1;
        let err = glyph_components_ok(&face, &mut steps).unwrap_err();
        assert!(err.contains("steps to check"), "{err}");
    }

    /// Finding 013aa5y4: the budget is per file, so the faces of a collection
    /// (which may share one `glyf` table) don't each get a full one.
    #[test]
    fn collection_faces_share_one_step_budget() {
        use crate::render::text_metrics::test_font::{
            cmap, collection, font_spec, format12, out_of_range_record, Spec,
        };
        let font = |family: &str| {
            font_spec(
                family,
                cmap(1, format12(&[(0x41, 0x41, 1)])),
                &Spec {
                    advances: vec![600; 3],
                    square: Some(700),
                    composites: vec![vec![0; 100]],
                    component_record: out_of_range_record,
                    ..Spec::default()
                },
            )
        };
        let families = ["Kuva Budget A", "Kuva Budget B", "Kuva Budget C"];
        let fonts: Vec<Vec<u8>> = families.iter().map(|f| font(f)).collect();
        // Steps all of one face's table checks take.
        let one_face = {
            let face = ttf_parser::Face::parse(&fonts[0], 0).unwrap();
            let mut check = OutlineCheck::new().into_inner().unwrap();
            tables_ok(&face, &fonts[0], &mut check).unwrap();
            MAX_GLYPH_CHECK_STEPS - check.steps
        };
        register_font_bytes(collection(&fonts)).unwrap();
        let faces: Vec<Arc<Face>> = families.iter().map(|f| face_of(f)).collect();
        assert!(Arc::ptr_eq(&faces[0].file, &faces[2].file));
        // Room for two faces' checks.
        faces[0].file.check.lock().unwrap().steps = 2 * one_face;
        assert!(faces[0].bytes().is_some());
        assert!(faces[1].bytes().is_some());
        assert!(faces[2].bytes().is_none());
        assert_eq!(faces[0].file.check.lock().unwrap().steps, 0);
    }

    /// A font whose glyph 1 is a square declaring `points` points, with the
    /// given composites from glyph 2 and `glyphs` glyphs in all.
    fn points_font(points: u16, composites: Vec<Vec<u16>>, glyphs: usize) -> Vec<u8> {
        use crate::render::text_metrics::test_font::{cmap, font_spec, format12, Spec};
        font_spec(
            "Kuva Points",
            cmap(1, format12(&[(0x41, 0x41, 1)])),
            &Spec {
                advances: vec![500; glyphs],
                square: Some(500),
                square_points: points,
                composites,
                ..Spec::default()
            },
        )
    }

    /// Points ttf-parser steps through when it outlines glyph `g`: one
    /// builder call per point, plus the line closing each contour.
    fn outlined_points(bytes: &[u8], g: u16) -> usize {
        struct Count(usize);
        impl ttf_parser::OutlineBuilder for Count {
            fn move_to(&mut self, _: f32, _: f32) {
                self.0 += 1;
            }
            fn line_to(&mut self, _: f32, _: f32) {
                self.0 += 1;
            }
            fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
                self.0 += 1;
            }
            fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
                self.0 += 1;
            }
            fn close(&mut self) {
                self.0 -= 1;
            }
        }
        let face = ttf_parser::Face::parse(bytes, 0).unwrap();
        let mut count = Count(0);
        face.outline_glyph(ttf_parser::GlyphId(g), &mut count);
        count.0
    }

    /// Finding 01Tpht7j: the glyph check counted outlines, not the points in
    /// them, so one composite of 1,000 copies of a 65,535-point glyph passed.
    #[test]
    fn outline_points_are_counted_through_composite_glyphs() {
        // The test font's square really is outlined with the points it declares.
        let big = points_font(60_000, vec![], 2);
        assert_eq!(outlined_points(&big, 1), 60_000);
        assert!(check(&big).is_ok());
        // Four uses of a 16,384-point glyph are at the per-glyph limit, and
        // four of a 16,385-point one are over it.
        const { assert!(4 * 16_384 == MAX_GLYPH_POINTS) };
        assert!(check(&points_font(16_384, vec![vec![1; 4]], 3)).is_ok());
        let over = points_font(16_385, vec![vec![1; 4]], 3);
        assert_eq!(outlined_points(&over, 2), 4 * 16_385);
        let err = check(&over).unwrap_err();
        assert!(
            err.contains("a glyph with more than 65536 outline points"),
            "{err}"
        );
        // Through two levels: 2 x 2 x 16,385.
        let nested = points_font(16_385, vec![vec![1, 1], vec![2, 2]], 4);
        assert!(check(&nested).unwrap_err().contains("outline points"));
    }

    /// Finding 01Tpht7j: `loca` can point many glyph ids at one large glyph,
    /// and the PNG rasteriser outlines each id it loads, so every id counts
    /// toward the face's points.
    #[test]
    fn glyph_ids_sharing_one_glyph_each_count_toward_the_face_points() {
        use crate::render::text_metrics::test_font::overlap_glyph;
        // Glyphs 1, 3, 5, ... all use the 60,000-point square: 279 of them
        // in 558 glyphs are within 2^24 points, 280 in 560 are over.
        const { assert!(279 * 60_000 <= MAX_FACE_POINTS && 280 * 60_000 > MAX_FACE_POINTS) };
        let within = overlap_glyph(&points_font(60_000, vec![], 558), 1);
        assert_eq!(outlined_points(&within, 557), 60_000);
        assert!(check(&within).is_ok());
        let over = overlap_glyph(&points_font(60_000, vec![], 560), 1);
        let err = check(&over).unwrap_err();
        assert!(
            err.contains("more than 16777216 outline points in all"),
            "{err}"
        );
    }

    /// Finding 01KgN9BU: a format 2 subtable was charged a constant 65,792
    /// codes, while ttf-parser visits `entryCount` codes for each high byte.
    /// The count now matches what it visits, or exceeds it.
    #[test]
    fn format2_subtables_are_counted_from_their_entry_counts() {
        use crate::render::text_metrics::test_font::{cmap, font, format2};
        let visited = |bytes: &[u8]| {
            let face = ttf_parser::Face::parse(bytes, 0).unwrap();
            let mut n = 0u64;
            for sub in face.tables().cmap.unwrap().subtables {
                sub.codepoints(|_| n += 1);
            }
            n
        };
        let lookups = |bytes: &[u8]| cmap_lookups(raw_cmap(bytes), &mut u64::MAX.clone()).unwrap();
        // 256 codes for each high byte, as in a real double-byte font.
        let ordinary = font("Kuva Format 2", cmap(1, format2(|_| 256)));
        assert_eq!(visited(&ordinary), 1 + 255 * 256);
        assert_eq!(lookups(&ordinary), visited(&ordinary));
        // Each high byte claims every code up to 0xFFFF: 8,355,841 in all.
        let widest = font("Kuva Format 2", cmap(1, format2(|h| 0xFFFF - (h << 8) + 1)));
        assert_eq!(visited(&widest), 8_355_841);
        assert_eq!(lookups(&widest), 8_355_841);
        // ttf-parser stops at the first code past 0xFFFF; the count is still
        // an upper bound.
        let past = font("Kuva Format 2", cmap(1, format2(|_| 0xFFFF)));
        assert!(lookups(&past) >= visited(&past));
    }

    /// Finding 01EELMLX: encoding records at different offsets into one long
    /// group array each scanned it to the end, with no limit on the work.
    #[test]
    fn overlapping_cmap_subtables_are_charged_to_the_step_budget() {
        use crate::render::text_metrics::test_font::{cmap_overlapping, font};
        let bytes = font("Kuva Cmap Overlap", cmap_overlapping(1_000, 2_000));
        let table = raw_cmap(&bytes);
        let mut steps = u64::MAX;
        assert_eq!(cmap_lookups(table, &mut steps), Ok(0));
        // One per record, and record r reads groups until the table ends:
        // 2,000 - r steps.
        let spent = u64::MAX - steps;
        assert_eq!(spent, 1_000 + (0..1_000).map(|r| 2_000 - r).sum::<u64>());
        let mut steps = spent - 1;
        let err = cmap_lookups(table, &mut steps).unwrap_err();
        assert!(err.contains("steps to check"), "{err}");
    }

    /// Records that point at subtables which take no steps to count (format
    /// 0 here) still take one each, and the count stops once it is over the
    /// limit.
    #[test]
    fn the_cmap_count_stops_once_over_the_limit() {
        use crate::render::text_metrics::test_font::{cmap, font, format12};
        let wide = font(
            "Kuva Cmap Wide",
            cmap(5_000, format12(&[(0, 0x1F_FFFF, 1)])),
        );
        let mut steps = u64::MAX;
        assert!(cmap_lookups(raw_cmap(&wide), &mut steps).unwrap() > MAX_CMAP_LOOKUPS);
        // 2^21 codes per record: over 2^22 at the third record.
        assert_eq!(u64::MAX - steps, 3 + 1);
    }

    /// Finding 01EELMLX: the faces of a collection that share a `cmap` check
    /// it once, from the file's one budget.
    #[test]
    fn faces_sharing_a_cmap_check_it_once() {
        use crate::render::text_metrics::test_font::{
            cmap_overlapping, collection_sharing_tables, font,
        };
        let file =
            collection_sharing_tables(&font("Kuva Cmap Shared", cmap_overlapping(100, 200)), 3);
        let mut check = OutlineCheck::new().into_inner().unwrap();
        let face = |i| ttf_parser::Face::parse(&file, i).unwrap();
        tables_ok(&face(0), &file, &mut check).unwrap();
        let once = MAX_GLYPH_CHECK_STEPS - check.steps;
        assert!(once > 10_000, "{once}");
        tables_ok(&face(1), &file, &mut check).unwrap();
        tables_ok(&face(2), &file, &mut check).unwrap();
        assert_eq!(MAX_GLYPH_CHECK_STEPS - check.steps, once);
    }

    /// Finding 01Tpht7j (the loader's other passes): fontdue reads `kern` in
    /// full when it loads a face, and a format 3 subtable makes it build a
    /// value for every pair of glyphs. kuva doesn't kern, so these are only
    /// counted.
    #[test]
    fn kern_tables_are_counted_the_way_fontdue_reads_them() {
        use crate::render::text_metrics::test_font::{kern_table, kern_zero_length};
        let pairs = |t: Vec<u8>| kern_pairs(&t, &mut u64::MAX.clone());
        assert_eq!(pairs(kern_table(0, 500)), Ok(500));
        assert_eq!(pairs(kern_table(3, 2_048)), Ok(2_048 * 2_048));
        assert_eq!(pairs(kern_table(3, 2_049)), Ok(2_049 * 2_049));
        const { assert!(2_048 * 2_048 <= MAX_KERN_PAIRS && 2_049 * 2_049 > MAX_KERN_PAIRS) };
        // A vertical subtable is skipped by its header only, as fontdue does.
        let mut vertical = kern_table(3, 4_000);
        vertical[9] = 0;
        assert_eq!(pairs(vertical), Ok(0));
        // A subtable of length 0 is read again for every subtable claimed.
        let mut steps = 1_000;
        let err = kern_pairs(&kern_zero_length(u32::MAX), &mut steps).unwrap_err();
        assert!(err.contains("steps to check"), "{err}");
        assert_eq!(kern_pairs(&kern_zero_length(999), &mut 1_000), Ok(0));
    }

    /// A face whose `kern` table is over the limit is refused by the checks
    /// `Face::bytes` runs.
    #[test]
    fn a_face_over_the_kern_limit_is_refused() {
        use crate::render::text_metrics::test_font::{cmap, font_spec, format12, kern_table, Spec};
        let checked = |glyphs: u16| {
            let bytes = font_spec(
                "Kuva Kern",
                cmap(1, format12(&[(0x41, 0x41, 1)])),
                &Spec {
                    extra_tables: vec![(*b"kern", kern_table(3, glyphs))],
                    ..Spec::default()
                },
            );
            let face = ttf_parser::Face::parse(&bytes, 0).unwrap();
            let mut check = OutlineCheck::new().into_inner().unwrap();
            tables_ok(&face, &bytes, &mut check)
        };
        assert!(checked(2_048).is_ok());
        let err = checked(2_049).unwrap_err();
        assert!(err.contains("kern table with more than 4194304"), "{err}");
    }

    /// The bundled faces and DejaVu Serif pass every table check: real kern
    /// tables and cmaps are far under the limits.
    #[cfg(feature = "png")]
    #[test]
    fn real_fonts_pass_the_table_checks() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/fonts");
        let serif = std::fs::read(dir.join("DejaVuSerif.ttf")).unwrap();
        for bytes in [
            crate::fonts::dejavu_sans(),
            crate::fonts::dejavu_sans_bold(),
            crate::fonts::dejavu_sans_mono(),
            &serif[..],
        ] {
            let face = ttf_parser::Face::parse(bytes, 0).unwrap();
            let mut check = OutlineCheck::new().into_inner().unwrap();
            tables_ok(&face, bytes, &mut check).unwrap();
            if let Some(kern) = face.raw_face().table(ttf_parser::Tag::from_bytes(b"kern")) {
                let n = kern_pairs(kern, &mut u64::MAX.clone()).unwrap();
                assert!(n < MAX_KERN_PAIRS / 100, "{n}");
            }
        }
    }

    /// A CFF face whose glyph 1 calls a nine-level chain of global
    /// subroutines, each calling the next twice.
    fn small_cff_font(family: &str) -> Vec<u8> {
        use crate::render::text_metrics::test_font::{cff_font, cs_call, cs_square};
        let mut subrs = vec![{
            let mut s = cs_square(300);
            s.pop();
            s.push(11);
            s
        }];
        for level in 1..10 {
            let mut s = cs_call(level - 1, 10, 29);
            s.extend(cs_call(level - 1, 10, 29));
            s.push(11);
            subrs.push(s);
        }
        let mut g = cs_call(9, 10, 29);
        g.push(14);
        cff_font(family, &[vec![14], g], &subrs, &[])
    }

    /// Finding 018AZmvj: CFF faces are checked too, and ordinary ones pass.
    #[test]
    fn an_ordinary_cff_face_passes_the_outline_check() {
        register_font_bytes(small_cff_font("Kuva Cff Plain")).unwrap();
        assert!(face_of("Kuva Cff Plain").bytes().is_some());
    }

    /// The faces of a collection that share one `CFF` table (as CJK
    /// collections do) spend steps on it once.
    #[test]
    fn faces_sharing_a_cff_table_check_it_once() {
        use crate::render::text_metrics::test_font::collection_sharing_tables;
        let file = collection_sharing_tables(&small_cff_font("Kuva Cff Shared"), 3);
        let faces: Vec<ttf_parser::Face> = (0..3)
            .map(|i| ttf_parser::Face::parse(&file, i).unwrap())
            .collect();
        let mut check = OutlineCheck::new().into_inner().unwrap();
        tables_ok(&faces[0], &file, &mut check).unwrap();
        let once = MAX_GLYPH_CHECK_STEPS - check.steps;
        assert!(once > 1000, "{once}");
        for face in &faces[1..] {
            tables_ok(face, &file, &mut check).unwrap();
        }
        assert_eq!(MAX_GLYPH_CHECK_STEPS - check.steps, once);
        // The CFF and cmap tables.
        assert_eq!(check.done.len(), 2);
    }

    /// CFF2 (variable OpenType outlines) isn't checked yet, so it is refused.
    #[test]
    fn a_cff2_face_is_refused() {
        use crate::render::text_metrics::test_font::{cmap, font_spec, format12, Spec};
        let font = font_spec(
            "Kuva Cff2",
            cmap(1, format12(&[(0x41, 0x41, 1)])),
            &Spec {
                extra_tables: vec![(*b"CFF2", vec![2, 0, 5, 0, 0])],
                ..Spec::default()
            },
        );
        let face = ttf_parser::Face::parse(&font, 0).unwrap();
        let mut check = OutlineCheck::new().into_inner().unwrap();
        let err = tables_ok(&face, &font, &mut check).unwrap_err();
        assert!(err.contains("CFF2"), "{err}");
    }

    /// Run `f` on another thread and wait at most 10 seconds for it.
    #[cfg(unix)]
    fn within_10s<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(f()));
        rx.recv_timeout(std::time::Duration::from_secs(10))
            .expect("blocked for 10 seconds")
    }

    #[cfg(unix)]
    fn mkfifo(path: &Path) {
        use std::os::unix::ffi::OsStrExt;
        std::fs::remove_file(path).ok();
        let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    }

    /// Finding 015ayRrf: a FIFO with no writer, renamed over a registered
    /// font, made the first-use open wait for a writer forever.
    #[cfg(unix)]
    #[test]
    fn a_fifo_renamed_over_a_registered_font_is_not_waited_on() {
        use crate::render::text_metrics::test_font::font_with_name_padding;
        let path = temp_font_path("fifo");
        let fifo = temp_font_path("fifo-new");
        std::fs::write(&path, font_with_name_padding("Kuva Swap Fifo", 0)).unwrap();
        let file = on_disk(&path);
        mkfifo(&fifo);
        std::fs::rename(&fifo, &path).unwrap();
        assert!(within_10s(move || file.bytes().is_none()));
        std::fs::remove_file(&path).ok();
    }

    /// Registering a FIFO, or a device like /dev/zero (which used to be read
    /// up to the 512 MiB limit), fails at once.
    #[cfg(unix)]
    #[test]
    fn registering_a_fifo_or_device_fails_at_once() {
        let fifo = temp_font_path("fifo-reg");
        mkfifo(&fifo);
        let p = fifo.clone();
        let fifo_err = within_10s(move || register_font_file(&p).err().map(|e| e.to_string()));
        assert!(fifo_err.unwrap().contains("not a regular file"));
        let zero_err = within_10s(|| register_font_file("/dev/zero").err().map(|e| e.to_string()));
        assert!(zero_err.unwrap().contains("not a regular file"));
        std::fs::remove_file(&fifo).ok();
    }
}
